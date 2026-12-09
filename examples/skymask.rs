use negconvert::*;
// usage: skymask FOLDER FILE : the selection masks of the saved settings at preview size (how much of the picture each covers)
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(&a[1]);
    let mut s = load_settings(&dir).get(&a[2]).cloned().unwrap();
    // RATIO=1.25: the frame is given that shape (the film format of the folder), as the window does
    if let Some(v) = std::env::var("RATIO").ok().and_then(|v| v.parse::<f32>().ok()) { s.format_ratio = Some(v); }
    let scan = load_with(&dir.join(&a[2]), &s).unwrap();
    let cut = cutout(&scan, &s).unwrap().into_owned();
    println!("uitsnede {}x{}, geom {:?}", cut.cw, cut.ch, cut.geom.map(|g| (g.cx, g.cy, g.cw, g.ch, g.theta)));
    for (i, r) in s.dodge.iter().enumerate() {
        println!("selectie {i} {:?}: {} lijnen, {} sneden, ev {} voor-kromme {} contrast {} veer {} glad {} gat {}", r.name, r.strokes.len(), r.cuts.len(), r.ev, r.before_curve, r.contrast, r.feather, r.smooth, r.gap);
        for l in &r.strokes { println!("   lijn: {} punten, eerste {:?}, laatste {:?}", l.len(), l.first(), l.last()); }
    }
    let t = std::time::Instant::now();
    let st = cut.cw.max(cut.ch).div_ceil(1500);
    let ov = mask_overlays(&cut, &s, cut.cw / st, cut.ch / st, st);
    println!("overlays: {} in {:?}", ov.len(), t.elapsed());
    for o in &ov { println!("  selectie {}: {}x{}, bedekt {:.1} %", o.region, o.w, o.h, 100.0 * o.a.iter().filter(|v| **v > 127).count() as f32 / o.a.len() as f32); }
}
