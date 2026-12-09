use negconvert::*;
use std::io::Write;
// usage: skybands FOLDER FILE OUT.pgm : the saved settings of a negative, full resolution, the result as 16-bit grey (P5) and
// the cut-out buffer's own green plane (as f32 little endian, OUT.raw) to see where steps in smooth skies come from
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(&a[1]);
    let all = load_settings(&dir);
    let mut s = all.get(&a[2]).cloned().unwrap_or_default();
    // tests: NOZONES=1, CONTRAST=, SOFTH=, EXPOSURE=, BRIGHT=, GAMMA=, LONG= (reduced picture)
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f32>().ok());
    if std::env::var("NODODGE").is_ok() { s.dodge.clear(); }
    if std::env::var("NOZONES").is_ok() { s.zones = Default::default(); }
    if let Some(v) = env("CONTRAST") { s.contrast = v; }
    if let Some(v) = env("SOFTH") { s.soft_highs = v; }
    if let Some(v) = env("EXPOSURE") { s.exposure = v; }
    if let Some(v) = env("BRIGHT") { s.brightness = v; }
    if let Some(v) = env("GAMMA") { s.paper_gamma = v; }
    let long = env("LONG").map(|v| v as usize);
    let scan = load_with(&dir.join(&a[2]), &s).unwrap();
    let cut = cutout(&scan, &s).unwrap().into_owned();
    // SKY=<stops>: the sky found automatically becomes a selection with that light (BEFORE=0: on the finished picture, not before the tone curve)
    if let Some(ev) = env("SKY") {
        let sky = negconvert::sky::find_sky(&cut.buf, cut.cw, cut.ch, s.rot % 4).expect("a sky");
        let (strokes, cuts) = negconvert::sky::outlines(&sky, cut.cw, cut.ch);
        let to_scan = |l: Vec<[f32; 2]>| -> Vec<[f32; 2]> { l.into_iter().map(|p| { let (x, y) = cut.geom.map(|g| cutout_to_scan(&g, p[0], p[1])).unwrap_or((p[0], p[1])); [x, y] }).collect() };
        let mut r = Region::sky(strokes.into_iter().map(&to_scan).collect(), cuts.into_iter().map(&to_scan).collect());
        r.ev = ev;
        r.before_curve = env("BEFORE").is_none_or(|v| v != 0.0);
        s.dodge.push(r);
    }
    let m = measure_cut(&cut, &s).unwrap();
    let pos = render_with(&cut, &s, long, &m, false).unwrap();
    println!("{}x{} cut-out {}x{} gray {}", pos.w, pos.h, cut.cw, cut.ch, pos.gray);
    let mut f = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
    write!(f, "P5\n{} {}\n65535\n", pos.w, pos.h).unwrap();
    for p in &pos.px { f.write_all(&p[0].to_be_bytes()).unwrap(); }
    drop(f);
    let mut g = std::io::BufWriter::new(std::fs::File::create(format!("{}.raw", a[3])).unwrap());
    for p in cut.buf.iter() { g.write_all(&p[1].to_le_bytes()).unwrap(); }
    println!("cut-out buf {} x {}", cut.cw, cut.ch);
}
