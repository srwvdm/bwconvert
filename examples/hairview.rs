use negconvert::*;
// usage: hairview FILE OUT_PREFIX [right] [sens]
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let path = std::path::PathBuf::from(&a[1]);
    let out = &a[2];
    let right = a.get(3).is_some_and(|v| v == "right");
    let sens: f32 = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(60.0);
    let s = Settings { right, ..Settings::default() };
    let scan = load_with(&path, &s).unwrap();
    let cut = cutout(&scan, &s).unwrap();
    let t = std::time::Instant::now();
    let hairs = find_hairs(&cut.buf, cut.cw, cut.ch, sens);
    println!("{}: {} haren gevonden in {:?} ({}x{})", path.display(), hairs.len(), t.elapsed(), cut.cw, cut.ch);
    for (i, hr) in hairs.iter().take(12).enumerate() {
        let (mut x0, mut x1, mut y0, mut y1) = (u32::MAX, 0, u32::MAX, 0);
        for &(x, y) in &hr.px { (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y)); }
        println!("  {i}: {} px, bbox {}..{} x {}..{}, sterkte {:.2}", hr.px.len(), x0, x1, y0, y1, hr.strength);
    }
    // overview: the whole cut-out at 1/4 (inverted so it looks like a picture), detections in red
    {
        let f = 4usize; let (ow, oh) = (cut.cw / f, cut.ch / f);
        let mut img = vec![0u8; ow * oh * 3];
        let mut top: Vec<f32> = cut.buf.iter().step_by(101).map(|p| p[1]).collect(); top.sort_by(|a, b| a.total_cmp(b)); let top = top[top.len() * 995 / 1000].max(1e-4);
        for y in 0..oh { for x in 0..ow { let v = 1.0 - (cut.buf[(y * f) * cut.cw + x * f][1] / top).clamp(0.0, 1.0).sqrt(); for k in 0..3 { img[(y * ow + x) * 3 + k] = (v * 255.0) as u8; } } }
        for hr in &hairs { for &(x, y) in &hr.px { let (ox, oy) = (x as usize / f, y as usize / f); for dy in 0..2usize { for dx in 0..2usize { let (px, py) = ((ox + dx).min(ow - 1), (oy + dy).min(oh - 1)); img[(py * ow + px) * 3] = 255; img[(py * ow + px) * 3 + 1] = 0; img[(py * ow + px) * 3 + 2] = 0; } } } }
        let mut f2 = format!("P6\n{ow} {oh}\n255\n").into_bytes(); f2.extend(img);
        std::fs::write(format!("{out}_overzicht.ppm"), f2).unwrap();
    }
    let mut fixed = cut.buf.to_vec();
    let t = std::time::Instant::now();
    remove_hairs(&mut fixed, cut.cw, cut.ch, &hairs);
    println!("  herstel: {:?}", t.elapsed());
    // crops (before | after) around the 6 strongest hairs, 3x zoom, the hair's pixels marked in the left one
    let lum = |p: &[f32; 3]| (p[1] * 4.0).clamp(0.0, 1.0).sqrt();
    let mut tiles: Vec<Vec<u8>> = vec![];
    const T: usize = 200;
    for hr in hairs.iter().take(6) {
        let (mut sx, mut sy) = (0u64, 0u64);
        for &(x, y) in &hr.px { sx += x as u64; sy += y as u64; }
        let (cx, cy) = ((sx / hr.px.len() as u64) as usize, (sy / hr.px.len() as u64) as usize);
        let (x0, y0) = (cx.saturating_sub(T / 2).min(cut.cw - T), cy.saturating_sub(T / 2).min(cut.ch - T));
        let mut tile = vec![0u8; T * 2 * 3 * T + 0];
        let mark: std::collections::HashSet<(u32, u32)> = hr.px.iter().copied().collect();
        for y in 0..T { for x in 0..T {
            let i = (y0 + y) * cut.cw + x0 + x;
            let (b, f) = (lum(&cut.buf[i]), lum(&fixed[i]));
            let m = mark.contains(&((x0 + x) as u32, (y0 + y) as u32));
            let mut put = |col: usize, rgb: [f32; 3]| for k in 0..3 { tile[(y * T * 2 + col + x) * 3 + k] = (rgb[k] * 255.0) as u8; };
            put(0, if m { [1.0, 0.2 * b, 0.2 * b] } else { [b, b, b] });
            put(T, [f, f, f]);
        } }
        tiles.push(tile);
    }
    let cols = 2; let rows = tiles.len().div_ceil(cols);
    let (w, h) = (cols * T * 2, rows * T);
    let mut img = vec![0u8; w * h * 3];
    for (n, tile) in tiles.iter().enumerate() {
        let (c, r) = (n % cols, n / cols);
        for y in 0..T { let dst = ((r * T + y) * w + c * T * 2) * 3; img[dst..dst + T * 2 * 3].copy_from_slice(&tile[y * T * 2 * 3..(y + 1) * T * 2 * 3]); }
    }
    let mut f = format!("P6\n{w} {h}\n255\n").into_bytes(); f.extend(img);
    std::fs::write(format!("{out}.ppm"), f).unwrap();
}
