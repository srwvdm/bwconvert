use negconvert::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let path = std::path::PathBuf::from(&a[1]);
    let mut s = Settings { right: true, rot: 1, ..Settings::default() };
    let scan = load_with(&path, &s).unwrap();
    let cut = cutout(&scan, &s).unwrap();
    let m = measure_cut(&cut, &s).unwrap();
    let before = render_with(&cut, &s, Some(900), &m, true).unwrap();
    // a loop drawn with a tail (scan pixels), around the middle of the picture
    let g = cut.geom.unwrap();
    let (cx, cy, r) = (cut.cw as f32 * 0.5, cut.ch as f32 * 0.62, cut.cw as f32 * 0.22);
    let mut pts: Vec<[f32; 2]> = (0..=30).map(|i| [cx - r - 400.0 + i as f32 * 14.0, cy + r]).collect();
    pts.extend((0..=300).map(|i| { let t = std::f32::consts::FRAC_PI_2 + i as f32 / 300.0 * std::f32::consts::TAU * 1.04; [cx + r * 1.3 * t.cos() * 1.0, cy + r * t.sin()] }));
    let strokes = vec![pts.iter().map(|p| { let (x, y) = cutout_to_scan(&g, p[0], p[1]); [x, y] }).collect::<Vec<_>>()];
    s.dodge = vec![Region { strokes, ev: -1.2, contrast: 25.0, feather: 40.0, smooth: 40.0, ..Region::default() }];
    let t = std::time::Instant::now();
    let after = render_with(&cut, &s, Some(900), &m, true).unwrap();
    println!("met selectie: {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let _ = render_with(&cut, &s, Some(900), &m, true).unwrap();
    println!("opnieuw (masker onthouden): {:?}", t.elapsed());
    let ov = mask_overlays(&cut, &s, after.w, after.h, after.step);
    println!("overlays: {} ({}x{})", ov.len(), ov.first().map(|o| o.w).unwrap_or(0), ov.first().map(|o| o.h).unwrap_or(0));
    let (w, h) = (before.w, before.h);
    let mut img = vec![0u8; w * 2 * h * 3 + 0];
    for y in 0..h { for x in 0..w { for (col, p) in [(0, &before), (w, &after)] { let v = (p.px[y * w + x][0] >> 8) as u8; for k in 0..3 { img[(y * w * 2 + col + x) * 3 + k] = v; } } } }
    let mut f = format!("P6\n{} {}\n255\n", w * 2, h).into_bytes(); f.extend(img);
    std::fs::write(&a[2], f).unwrap();
}
