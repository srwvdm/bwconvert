use negconvert::*;
// usage: contact OUT.ppm FILE... : the cut-outs (default settings) side by side, to look at the edges
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let files: Vec<std::path::PathBuf> = a[2..].iter().map(std::path::PathBuf::from).collect();
    const T: usize = 520;
    let cols = 4usize; let rows = files.len().div_ceil(cols);
    let mut img = vec![40u8; cols * (T + 8) * rows * (T * 2 / 3 + 8) * 3];
    let (cw_, ch_) = (cols * (T + 8), rows * (T * 2 / 3 + 8));
    for (n, f) in files.iter().enumerate() {
        let s = Settings { right: f.to_string_lossy().contains("Blad_53") || f.to_string_lossy().contains("Blad_51"), lens_on: false, lens_ca: false, ..Settings::default() };
        let Ok(scan) = load_with(f, &s) else { continue };
        let Ok(cut) = cutout(&scan, &s) else { continue };
        let Ok(m) = measure_cut(&cut, &s) else { continue };
        let Ok(p) = render_with(&cut, &s, Some(T), &m, true) else { continue };
        println!("{}: {}x{} (bijsnede {})", f.file_name().unwrap().to_string_lossy(), cut.cw, cut.ch, cut.note.chars().take(40).collect::<String>());
        let (ox, oy) = ((n % cols) * (T + 8) + 4, (n / cols) * (T * 2 / 3 + 8) + 4);
        // fit into T x (2T/3)
        let k = (T as f32 / p.w as f32).min((T * 2 / 3) as f32 / p.h as f32);
        let (tw, th) = ((p.w as f32 * k) as usize, (p.h as f32 * k) as usize);
        for y in 0..th { for x in 0..tw {
            let v = (p.px[((y as f32 / k) as usize).min(p.h - 1) * p.w + ((x as f32 / k) as usize).min(p.w - 1)][0] >> 8) as u8;
            let i = ((oy + y) * cw_ + ox + x) * 3; img[i] = v; img[i + 1] = v; img[i + 2] = v;
        } }
    }
    let mut out = format!("P6\n{cw_} {ch_}\n255\n").into_bytes(); out.extend(img);
    std::fs::write(&a[1], out).unwrap();
}
