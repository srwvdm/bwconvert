use negconvert::*;
fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let mut s = Settings { right: true, dust: Some(60.0), ..Settings::default() };
    let scan = load_with(&path, &s).unwrap();
    let base = cutout(&scan, &s).unwrap().into_owned();
    let found = find_dust(&base.buf, base.cw, base.ch, 70.0);
    println!("{} suggesties", found.len());
    let geom = base.geom.unwrap();
    let spots: Vec<Spot> = found.iter().take(12).map(|p| { let (x, y) = cutout_to_scan(&geom, p.x, p.y); Spot { x, y, ..*p } }).collect();
    let mut prev: Option<Cutout> = None;
    for n in 1..=spots.len() {
        s.spots = spots[..n].to_vec();
        let c = cutout(&scan, &s).unwrap().into_owned();
        // how much did each already-picked spot change vs. the untouched cut-out, and vs. the previous run
        let mut line = String::new();
        for (i, sp) in spots[..n].iter().enumerate() {
            let (cx, cy) = scan_to_cutout(&geom, sp.x, sp.y);
            let at = |b: &Cutout| b.buf[(cy as usize) * b.cw + cx as usize][1];
            let d0 = (at(&c) - at(&base)).abs();
            let dp = prev.as_ref().map(|p| (at(&c) - at(p)).abs()).unwrap_or(0.0);
            if i < n { line += &format!(" [{i}: Δbasis {d0:.3} Δvorige {dp:.3}]"); }
        }
        println!("n={n}:{line}");
        prev = Some(c);
    }
}
