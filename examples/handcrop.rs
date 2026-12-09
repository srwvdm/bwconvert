use negconvert::*;
// Registers the LightCraft hand crop (a JPEG of the same scan) against my automatic cut-out, to see how far it reaches round it.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dng, jpg) = (std::path::PathBuf::from(&a[1]), &a[2]);
    let right = a.get(3).is_some_and(|v| v == "right");
    let s = Settings { right, lens_on: false, lens_ca: false, ..Settings::default() };
    let scan = load_with(&dng, &s).unwrap();
    let cut = cutout(&scan, &s).unwrap();
    let m = measure_cut(&cut, &s).unwrap();
    let f = 16usize;
    let mine = render_with(&cut, &s, Some(cut.cw.max(cut.ch).div_ceil(f)), &m, true).unwrap();
    println!("mijn uitsnede {}x{} (stap {}), geometrie {:?}", cut.cw, cut.ch, mine.step, cut.geom);
    let bytes = std::fs::read(jpg).unwrap();
    let mut d = zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
    let px = d.decode().unwrap(); let info = d.info().unwrap(); let (hw, hh) = (info.width as usize, info.height as usize);
    let ch = px.len() / (hw * hh);
    let hand_small = |x: usize, y: usize| -> f32 { let mut sum = 0.0; for dy in 0..f { for dx in 0..f { sum += px[((y * f + dy) * hw + x * f + dx) * ch] as f32; } } sum / (f * f) as f32 };
    let (hsw, hsh) = (hw / f, hh / f);
    let hand: Vec<f32> = (0..hsw * hsh).map(|i| hand_small(i % hsw, i / hsw)).collect();
    // mine at the same scale, flipped as the result is (the preview is already oriented as the result)
    let (mw, mh) = (mine.w, mine.h);
    let me: Vec<f32> = mine.px.iter().map(|p| (p[0] >> 8) as f32).collect();
    println!("hand {hw}x{hh} -> {hsw}x{hsh}; mijn voorbeeld {mw}x{mh}");
    let mut best = (f32::MAX, 0i32, 0i32);
    for dy in -(30i32)..=30 { for dx in -(40i32)..=40 {
        // my picture placed at (dx, dy) in the hand picture; compare the overlap, normalised
        let (mut n, mut sa, mut sb, mut saa, mut sbb, mut sab) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
        for y in (0..mh as i32).step_by(2) { for x in (0..mw as i32).step_by(2) {
            let (hx, hy) = (x + dx, y + dy);
            if hx < 0 || hy < 0 || hx >= hsw as i32 || hy >= hsh as i32 { continue; }
            let (a, b) = (me[y as usize * mw + x as usize] as f64, hand[hy as usize * hsw + hx as usize] as f64);
            n += 1.0; sa += a; sb += b; saa += a * a; sbb += b * b; sab += a * b;
        } }
        if n < 500.0 { continue; }
        let (cov, va, vb) = (sab / n - sa * sb / n / n, saa / n - (sa / n).powi(2), sbb / n - (sb / n).powi(2));
        let ncc = cov / (va * vb).sqrt().max(1e-9);
        let score = (1.0 - ncc) as f32;
        if score < best.0 { best = (score, dx, dy); }
    } }
    let (_, dx, dy) = best;
    println!("beste plaats: mijn uitsnede ligt in de hand-uitsnede op ({} , {}) px (1/{f}) => links {} px, boven {} px (vol. schaal); score {:.3}", dx, dy, dx * f as i32, dy * f as i32, best.0);
    let (right_m, bottom_m) = (hsw as i32 - (dx + mw as i32), hsh as i32 - (dy + mh as i32));
    println!("marges van de hand-uitsnede rond de mijne (px op volle schaal): links {}, rechts {}, boven {}, onder {}", dx * f as i32, right_m * f as i32, dy * f as i32, bottom_m * f as i32);
    println!("als % van mijn uitsnede: links {:.1}%, rechts {:.1}%, boven {:.1}%, onder {:.1}%", 100.0 * (dx * f as i32) as f32 / cut.cw as f32, 100.0 * (right_m * f as i32) as f32 / cut.cw as f32, 100.0 * (dy * f as i32) as f32 / cut.ch as f32, 100.0 * (bottom_m * f as i32) as f32 / cut.ch as f32);
}
