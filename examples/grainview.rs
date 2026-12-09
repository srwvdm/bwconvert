use negconvert::*;
// usage: grainview FILE OUT_PREFIX [right]: dust spots repaired by hand at full resolution, crops 1:1 (x4) before | after
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let path = std::path::PathBuf::from(&a[1]);
    let out = &a[2];
    let right = a.get(3).is_some_and(|v| v == "right");
    let mut s = Settings { right, lens_on: false, lens_ca: false, ..Settings::default() };
    let scan = load_with(&path, &s).unwrap();
    let base = cutout(&scan, &s).unwrap().into_owned();
    let m = measure_cut(&base, &s).unwrap();
    let found = find_dust(&base.buf, base.cw, base.ch, 70.0);
    let geom = base.geom.unwrap();
    let picked: Vec<Spot> = match std::env::var("SPOTS") {
        // SPOTS="x,y,r;x,y,r" in cut-out pixels
        Ok(v) => v.split(';').filter_map(|s| { let n: Vec<f32> = s.split(',').filter_map(|x| x.parse().ok()).collect(); (n.len() == 3).then(|| { let (x, y) = cutout_to_scan(&geom, n[0], n[1]); Spot::new(x, y, n[2], 1.0) }) }).collect(),
        Err(_) => found.iter().filter(|p| p.r < 30.0).take(4).map(|p| { let (x, y) = cutout_to_scan(&geom, p.x, p.y); Spot { x, y, ..*p } }).collect(),
    };
    println!("{} plekjes gekozen: {:?}", picked.len(), picked.iter().map(|p| (p.x as i32, p.y as i32, p.r as i32)).collect::<Vec<_>>());
    let before = render_with(&base, &s, None, &m, true).unwrap();
    s.spots = picked.clone();
    let c = cutout(&scan, &s).unwrap().into_owned();
    let after = render_with(&c, &s, None, &m, true).unwrap();
    let (w, h) = (before.w, before.h);
    const T: usize = 96;
    let mut tiles = vec![];
    for sp in &picked {
        let (cx, cy) = scan_to_cutout(&geom, sp.x, sp.y);
        let (px, py) = cutout_to_preview(cx, cy, w, h, 1, base.cw, base.ch, s.rot % 4, s.flip);
        let (x0, y0) = ((px as isize - T as isize / 2).clamp(0, (w - T) as isize) as usize, (py as isize - T as isize / 2).clamp(0, (h - T) as isize) as usize);
        let mut tile = vec![0u8; T * 2 * T];
        for y in 0..T { for x in 0..T {
            tile[y * T * 2 + x] = (before.px[(y0 + y) * w + x0 + x][0] >> 8) as u8;
            tile[y * T * 2 + T + x] = (after.px[(y0 + y) * w + x0 + x][0] >> 8) as u8;
        } }
        tiles.push(tile);
    }
    let cols = 2; let rows = tiles.len().div_ceil(cols);
    let (iw, ih) = (cols * T * 2, rows * T);
    let mut img = vec![0u8; iw * ih];
    for (n, tile) in tiles.iter().enumerate() { let (c, r) = (n % cols, n / cols); for y in 0..T { let dst = (r * T + y) * iw + c * T * 2; img[dst..dst + T * 2].copy_from_slice(&tile[y * T * 2..(y + 1) * T * 2]); } }
    let mut f = format!("P5\n{iw} {ih}\n255\n").into_bytes(); f.extend(img);
    std::fs::write(format!("{out}.pgm"), f).unwrap();
}
