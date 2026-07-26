use tract_onnx::prelude::*;
use std::io::Read;
fn main() -> TractResult<()> {
    let model_path = std::env::args().nth(1).unwrap();
    let raw_path = std::env::args().nth(2).unwrap();
    let mut model = tract_onnx::onnx().model_for_path(&model_path)?;
    model.set_input_fact(0, f32::fact([1,512]).into())?;
    model.set_input_fact(1, f32::fact([2,1,128]).into())?;
    let plan = model.into_optimized()?.into_runnable()?;

    let mut buf = Vec::new();
    std::fs::File::open(&raw_path)?.read_to_end(&mut buf)?;
    let m16: Vec<f32> = buf.chunks_exact(4).map(|b| f32::from_le_bytes([b[0],b[1],b[2],b[3]])).collect();

    let mut state = Tensor::zero::<f32>(&[2,1,128])?;
    let mut probs = Vec::new();
    let w = 512;
    let mut o = 0;
    while o + w <= m16.len() {
        let arr = tract_ndarray::Array::from_shape_vec((1usize, w), m16[o..o+w].to_vec()).unwrap();
        let input: Tensor = arr.into();
        let out = plan.run(tvec!(input.into(), state.clone().into()))?;
        let out0: &Tensor = &out[0];
        let v = out0.to_plain_array_view::<f32>()?;
        probs.push(*v.iter().next().unwrap());
        state = out[1].clone().into_tensor();
        o += w;
    }
    let mx = probs.iter().cloned().fold(0f32, f32::max);
    let cnt = probs.iter().filter(|&&p| p >= 0.5).count();
    eprintln!("windows {} max {:.3} >0.5 {}", probs.len(), mx, cnt);
    Ok(())
}
