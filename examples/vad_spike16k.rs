use tract_onnx::prelude::*;
fn main() -> TractResult<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "models/silero_vad_16k.onnx".to_string());
    let mut model = tract_onnx::onnx().model_for_path(&path)?;
    eprintln!("[ok] parsed; {} inputs", model.inputs.len());
    model.set_input_fact(0, f32::fact([1, 512]).into())?;
    model.set_input_fact(1, f32::fact([2, 1, 128]).into())?;
    let plan = model.into_optimized()?.into_runnable()?;
    eprintln!("[ok] optimized+runnable");
    let input = Tensor::zero::<f32>(&[1, 512])?;
    let state = Tensor::zero::<f32>(&[2, 1, 128])?;
    let out = plan.run(tvec!(input.into(), state.into()))?;
    eprintln!("[ok] RAN; {} outputs; out0 shape {:?}", out.len(), out[0].shape());
    Ok(())
}
