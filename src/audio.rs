//! PCM helpers for the VAD pipeline (ported from the former `js/audio.mjs`, so the
//! large intermediate buffers stay in wasm linear memory instead of the Node heap).
//! All interleaved PCM is f32.

/// Average channels down to mono.
pub fn downmix_mono(interleaved: &[f32], channels: u16) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    let ch = channels as usize;
    let frames = interleaved.len() / ch;
    let mut mono = Vec::with_capacity(frames);
    for f in 0..frames {
        let sum: f32 = interleaved[f * ch..f * ch + ch].iter().sum();
        mono.push(sum / ch as f32);
    }
    mono
}

/// Linear resample a mono signal. Adequate for feeding the VAD.
pub fn resample_linear(mono: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if src_rate == dst_rate || mono.is_empty() {
        return mono.to_vec();
    }
    let ratio = dst_rate as f64 / src_rate as f64;
    let out_len = (mono.len() as f64 * ratio) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 / ratio;
        let i0 = src_pos.floor() as usize;
        let i1 = (i0 + 1).min(mono.len() - 1);
        let frac = (src_pos - i0 as f64) as f32;
        out.push(mono[i0] * (1.0 - frac) + mono[i1] * frac);
    }
    out
}

/// Concatenate the given second-ranges out of an interleaved buffer.
pub fn splice_segments(
    interleaved: &[f32],
    channels: u16,
    sample_rate: u32,
    segments_sec: &[(f32, f32)],
) -> Vec<f32> {
    let ch = channels.max(1) as usize;
    let total_frames = interleaved.len() / ch;
    let clamp = |f: i64| f.clamp(0, total_frames as i64) as usize;

    let mut out = Vec::new();
    for &(start, end) in segments_sec {
        let s = clamp((start * sample_rate as f32).round() as i64);
        let e = clamp((end * sample_rate as f32).round() as i64);
        if e > s {
            out.extend_from_slice(&interleaved[s * ch..e * ch]);
        }
    }
    out
}
