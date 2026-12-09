use negconvert::*;
fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let mut s = Settings { right: true, dust: Some(60.0), ..Settings::default() };
    let scan = load_with(&path, &s).unwrap();
    let base = cutout(&scan, &s).unwrap().into_owned();
    let geom = base.geom.unwrap();
    let found = find_dust(&base.buf, base.cw, base.ch, 70.0);
    let spots: Vec<Spot> = found.iter().take(10).map(|p| { let (x, y) = cutout_to_scan(&geom, p.x, p.y); Spot { x, y, ..*p } }).collect();
    s.spots = spots[..5].to_vec();
    let mut inc = cutout(&scan, &s).unwrap().into_owned();
    let t = std::time::Instant::now();
    add_spots(&mut inc, &spots[5..]);
    println!("incrementeel: {:?}", t.elapsed());
    s.spots = spots.clone();
    let t = std::time::Instant::now();
    let full = cutout(&scan, &s).unwrap().into_owned();
    println!("volledig: {:?}", t.elapsed());
    let same = inc.buf.iter().zip(full.buf.iter()).all(|(a, b)| a == b);
    println!("identiek: {same}; nota: {} | {}", inc.note, full.note);
}
