use negconvert::*;
// usage: skyview FOLDER FILE OUT.ppm [up]: the sky the automatic selection finds, in red over a neutral picture (cut-out orientation)
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(&a[1]);
    let all = load_settings(&dir);
    let mut s = all.get(&a[2]).cloned().unwrap_or_default();
    let up: usize = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(s.rot % 4);
    let scan = load_with(&dir.join(&a[2]), &s).unwrap();
    let cut = cutout(&scan, &s).unwrap().into_owned();
    let t = std::time::Instant::now();
    let sky = negconvert::sky::find_sky(&cut.buf, cut.cw, cut.ch, up);
    println!("zoeken: {:?} ({}x{} px)", t.elapsed(), cut.cw, cut.ch);
    let Some(sky) = sky else { println!("geen lucht gevonden"); return; };
    let (strokes, cuts) = negconvert::sky::outlines(&sky, cut.cw, cut.ch);
    println!("lucht {:.0} % van het beeld; {} omtrek(ken) met {} punten, {} gat(en)", sky.share * 100.0, strokes.len(), strokes.iter().map(|p| p.len()).sum::<usize>(), cuts.len());
    // a neutral picture to look at: default tone, no flip or turn
    let mut n = Settings { gray: s.gray, flip: false, rot: 0, ..Settings::default() };
    n.right = s.right;
    let m = measure_cut(&cut, &n).unwrap();
    let pos = render_with(&cut, &n, Some(sky.w.max(sky.h) * sky.s), &m, false).unwrap();
    let (w, h) = (pos.w, pos.h);
    let mut rgb: Vec<[u8; 3]> = pos.px.iter().map(|p| [(p[0] >> 8) as u8, (p[1] >> 8) as u8, (p[2] >> 8) as u8]).collect();
    for y in 0..h { for x in 0..w {
        let (sx, sy) = (x * pos.step / sky.s, y * pos.step / sky.s);
        if sx < sky.w && sy < sky.h && sky.mask[sy * sky.w + sx] { let p = &mut rgb[y * w + x]; *p = [(p[0] as u32 / 2 + 120) as u8, p[1] / 2, p[2] / 2]; }
    } }
    // the outlines, in green
    for l in strokes.iter().chain(cuts.iter()) { for p in l { let (x, y) = ((p[0] / pos.step as f32) as usize, (p[1] / pos.step as f32) as usize); if x < w && y < h { rgb[y * w + x] = [0, 255, 0]; } } }
    let mut f = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
    use std::io::Write;
    write!(f, "P6\n{w} {h}\n255\n").unwrap();
    for p in rgb { f.write_all(&p).unwrap(); }
    s.flip = false;
}
