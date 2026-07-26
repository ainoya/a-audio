//! Silero VAD embedded via tract (pure-Rust ONNX inference) — no external runtime.
//!
//! The model is `models/silero_vad_16k.onnx`, a control-flow-free 16 kHz-only export
//! produced by `native/fold_silero.py` (the stock model's `If` sample-rate branch is
//! not analysable by tract; see CLAUDE.md). It is embedded into the wasm binary.
//!
//! Segmentation mirrors Silero's reference `get_speech_timestamps` hysteresis.

use std::cell::RefCell;

use tract_onnx::prelude::*;

use crate::error::{AudioError, Result};

const MODEL: &[u8] = include_bytes!("../models/silero_vad_16k.onnx");
const SR: usize = 16_000;
const WINDOW: usize = 512;

thread_local! {
    // The optimized model is cached (that pass is the expensive part); a runnable plan
    // is built per call (cheap). `TypedModel` avoids naming the plan's generic type.
    static MODEL_OPT: RefCell<Option<TypedModel>> = const { RefCell::new(None) };
}

fn optimized_model() -> TractResult<TypedModel> {
    let mut model = tract_onnx::onnx().model_for_read(&mut std::io::Cursor::new(MODEL))?;
    model.set_input_fact(0, f32::fact([1, WINDOW]).into())?;
    model.set_input_fact(1, f32::fact([2, 1, 128]).into())?;
    model.into_optimized()
}

/// Per-window (512 samples @16k) speech probabilities, threading the LSTM state.
fn probabilities(mono16k: &[f32]) -> Result<Vec<f32>> {
    MODEL_OPT.with(|cell| {
        if cell.borrow().is_none() {
            let opt = optimized_model().map_err(|e| AudioError::Codec(format!("vad init: {e}")))?;
            *cell.borrow_mut() = Some(opt);
        }
        let plan = cell
            .borrow()
            .as_ref()
            .unwrap()
            .clone()
            .into_runnable()
            .map_err(|e| AudioError::Codec(format!("vad plan: {e}")))?;

        let mut state = Tensor::zero::<f32>(&[2, 1, 128])
            .map_err(|e| AudioError::Codec(format!("vad state: {e}")))?;
        let mut probs = Vec::new();
        let mut off = 0;
        while off + WINDOW <= mono16k.len() {
            let arr =
                tract_ndarray::Array::from_shape_vec((1usize, WINDOW), mono16k[off..off + WINDOW].to_vec())
                    .map_err(|e| AudioError::Codec(format!("vad input: {e}")))?;
            let input: Tensor = arr.into();
            let out = plan
                .run(tvec!(input.into(), state.clone().into()))
                .map_err(|e| AudioError::Codec(format!("vad run: {e}")))?;
            let out0: &Tensor = &out[0];
            let p = *out0
                .to_plain_array_view::<f32>()
                .map_err(|e| AudioError::Codec(format!("vad out: {e}")))?
                .iter()
                .next()
                .unwrap();
            probs.push(p);
            state = out[1].clone().into_tensor();
            off += WINDOW;
        }
        Ok(probs)
    })
}

/// Tunable segmentation parameters (defaults match Silero's reference).
pub struct VadOptions {
    pub threshold: f32,
    pub min_speech_ms: f32,
    pub min_silence_ms: f32,
    pub speech_pad_ms: f32,
}

impl Default for VadOptions {
    fn default() -> Self {
        Self { threshold: 0.5, min_speech_ms: 250.0, min_silence_ms: 100.0, speech_pad_ms: 30.0 }
    }
}

/// Detect speech ranges (seconds) in 16 kHz mono PCM.
pub fn speech_segments(mono16k: &[f32], opts: &VadOptions) -> Result<Vec<(f32, f32)>> {
    let probs = probabilities(mono16k)?;
    let win_sec = WINDOW as f32 / SR as f32;
    let neg = opts.threshold - 0.15;
    let min_speech = (opts.min_speech_ms / 1000.0) / win_sec;
    let min_silence = (opts.min_silence_ms / 1000.0) / win_sec;

    // Hysteresis over window indices.
    let mut raw: Vec<(usize, usize)> = Vec::new();
    let mut triggered = false;
    let mut start = 0usize;
    let mut temp_end = 0usize;
    for (i, &p) in probs.iter().enumerate() {
        if p >= opts.threshold && temp_end != 0 {
            temp_end = 0;
        }
        if p >= opts.threshold && !triggered {
            triggered = true;
            start = i;
        } else if p < neg && triggered {
            if temp_end == 0 {
                temp_end = i;
            }
            if (i - temp_end) as f32 >= min_silence {
                if (temp_end - start) as f32 >= min_speech {
                    raw.push((start, temp_end));
                }
                triggered = false;
                temp_end = 0;
            }
        }
    }
    if triggered && (probs.len() - start) as f32 >= min_speech {
        raw.push((start, probs.len()));
    }

    // Window indices -> padded seconds, clamped and merged.
    let total_sec = probs.len() as f32 * win_sec;
    let pad = opts.speech_pad_ms / 1000.0;
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (s, e) in raw {
        let seg = ((s as f32 * win_sec - pad).max(0.0), (e as f32 * win_sec + pad).min(total_sec));
        match merged.last_mut() {
            Some(last) if seg.0 <= last.1 => last.1 = last.1.max(seg.1),
            _ => merged.push(seg),
        }
    }
    Ok(merged)
}

/// Sample rate the VAD expects.
pub const VAD_RATE: u32 = SR as u32;
