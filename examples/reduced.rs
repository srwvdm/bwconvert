// Does a negative keep a reduced-resolution copy (decode_reduced), and how long do the decodes take? Usage: reduced <negative>
use std::time::Instant;
fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).expect("give a negative"));
    let bytes = std::fs::read(&path).unwrap();
    let t = Instant::now();
    let r = lightcraft_raw::decode_reduced(&bytes, 2400);
    println!("decode_reduced: {:?} -> {}", t.elapsed(), match &r { Ok(Some(x)) => format!("{}x{}", x.width, x.height), Ok(None) => "geen verkleinde kopie".into(), Err(e) => format!("fout {e}") });
    let t = Instant::now();
    let full = lightcraft_raw::decode(&bytes).unwrap();
    println!("decode (heel): {:?} {}x{} cfa {:?}", t.elapsed(), full.width, full.height, full.cfa.as_ref().map(|c| (c.width, c.height)));
    let t = Instant::now();
    let rgb = full.develop(lightcraft_raw::Method::Bilinear).unwrap();
    println!("develop (heel): {:?} {}x{}", t.elapsed(), rgb.width, rgb.height);
}
