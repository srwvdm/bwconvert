use negconvert::*;
fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let out = std::env::args().nth(2).unwrap();
    let mut s = Settings { right: true, ..Settings::default() };
    let scan = load_with(&path, &s).unwrap();
    let base = cutout(&scan, &s).unwrap().into_owned();
    let found = find_dust(&base.buf, base.cw, base.ch, 70.0);
    let geom = base.geom.unwrap();
    let spots: Vec<Spot> = found.iter().take(12).map(|p| { let (x, y) = cutout_to_scan(&geom, p.x, p.y); Spot { x, y, ..*p } }).collect();
    let m = measure_cut(&base, &s).unwrap();
    let a = render_with(&base, &s, Some(3000), &m, true).unwrap();
    s.spots = spots.clone();
    let c = cutout(&scan, &s).unwrap().into_owned();
    let b = render_with(&c, &s, Some(3000), &m, true).unwrap();
    println!("preview {}x{} step {} spots {:?}", a.w, a.h, a.step, found.iter().take(3).map(|p| (p.x, p.y, p.r)).collect::<Vec<_>>());
    // side by side crops of the first 4 spots (cut-out pixels -> preview pixels, no rotation info: use render's own mapping)
    let (cw, ch) = (base.cw, base.ch);
    let mut rows = vec![];
    for p in found.iter().take(4) {
        let (px, py) = cutout_to_preview(p.x, p.y, a.w, a.h, a.step, cw, ch, s.rot % 4, s.flip);
        let (x0, y0) = ((px as isize - 60).clamp(0, a.w as isize - 120) as usize, (py as isize - 60).clamp(0, a.h as isize - 120) as usize);
        let mut row = Vec::new();
        for y in 0..120 { for img in [&a, &b] { for x in 0..120 { row.push(img.px[(y0 + y) * a.w + x0 + x][0] >> 8); } for _ in 0..4 { row.push(128); } } }
        rows.push(row);
    }
    let wpx = 2 * 124; let mut data = Vec::new();
    for r in &rows { data.extend_from_slice(r); }
    let h = rows.len() * 120;
    let mut f = format!("P5\n{} {}\n255\n", wpx, h).into_bytes();
    f.extend(data.iter().map(|v| *v as u8));
    std::fs::write(out, f).unwrap();
}
