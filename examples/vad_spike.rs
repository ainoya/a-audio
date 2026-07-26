//! Feasibility spike: can tract (pure-Rust ONNX) load and run the Silero VAD model?
//! Reports which stage (parse / optimize / run) succeeds — the `If`/LSTM ops are the risk.
//!
//!   cargo run --example vad_spike -- models/silero_vad.onnx

use tract_onnx::prelude::*;

fn main() -> TractResult<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "models/silero_vad.onnx".to_string());
    eprintln!("loading {path}");

    let mut model = tract_onnx::onnx().model_for_path(&path)?;
    eprintln!("[ok] parsed graph; {} inputs", model.inputs.len());

    model.set_input_fact(0, f32::fact([1, 512]).into())?;
    model.set_input_fact(1, f32::fact([2, 1, 128]).into())?;
    model.set_input_fact(2, i64::fact([0usize; 0]).into())?;
    eprintln!("[ok] input facts set");

    let optimized = model.into_optimized()?;
    eprintln!("[ok] optimized");

    let plan = optimized.into_runnable()?;
    eprintln!("[ok] runnable");

    let input = Tensor::zero::<f32>(&[1, 512])?;
    let state = Tensor::zero::<f32>(&[2, 1, 128])?;
    let sr = tensor0(16000i64);
    let out = plan.run(tvec!(input.into(), state.into(), sr.into()))?;
    eprintln!("[ok] RAN; {} outputs", out.len());
    for (i, t) in out.iter().enumerate() {
        eprintln!("   out[{i}] shape {:?}", t.shape());
    }
    Ok(())
}
