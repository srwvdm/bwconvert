// What one preview of the window costs, step by step, with the saved settings of a negative and with parts switched off: the
// conversion (with NEGTIME=1 also its phases), the selection overlays, the 8-bit picture, the zones, the clipping fields.
// The window does the same on every move of a slider (see `result_out` in gui/main.rs), at the same size (PREVIEW_EDGE).
// Usage: previewtime FOLDER FILE.dng
use negconvert::*;
use std::time::Instant;

const PREVIEW_EDGE: usize = 3000;

fn ms(t: Instant) -> f32 { t.elapsed().as_secs_f32() * 1000.0 }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(&a[1]);
    let s = load_settings(&dir).get(&a[2]).cloned().expect("no saved settings for that file");
    let t = Instant::now();
    let scan = load_with(&dir.join(&a[2]), &s).unwrap();
    println!("scan lezen + lenscorrectie: {:.0} ms ({}x{})", ms(t), scan.w, scan.h);
    let t = Instant::now();
    let cut = cutout(&scan, &s).unwrap().into_owned();
    println!("uitsnede (met stof/haren als dat aan staat): {:.0} ms ({}x{})", ms(t), cut.cw, cut.ch);
    let t = Instant::now();
    let m = measure_cut(&cut, &s).unwrap();
    println!("meten: {:.0} ms", ms(t));
    println!("instellingen: {} selecties, haze {} texture {} clarity {} paper_gamma {:?}", s.dodge.len(), s.haze, s.texture, s.clarity, s.paper_gamma);

    let run_at = |label: &str, st: &Settings, edge: usize| {
        for round in 0..3 {
            // a slider moves: the brightness changes a little each time, so nothing can be reused
            let mut st = st.clone();
            st.brightness += round as f32 * 0.5;
            let t = Instant::now();
            let pos = render_with(&cut, &st, Some(edge), &m, true).unwrap();
            let t_render = ms(t);
            let t = Instant::now();
            let ov = if st.dodge.is_empty() { Vec::new() } else { mask_overlays(&cut, &st, pos.w, pos.h, pos.step) };
            let t_ov = ms(t);
            let t = Instant::now();
            let rgb: Vec<u8> = if pos.gray { pos.px.iter().flat_map(|p| { let v = (p[0] >> 8) as u8; [v, v, v] }).collect() } else { pos.px.iter().flat_map(|p| [(p[0] >> 8) as u8, (p[1] >> 8) as u8, (p[2] >> 8) as u8]).collect() };
            let t_rgb = ms(t);
            // the four measurements of the picture run side by side, as in the window (each one's own time is what it needs alone)
            let margin = cut.film_edge_for(st.rot);
            let timed = |f: &(dyn Fn() + Sync)| { let t = Instant::now(); f(); ms(t) };
            let t = Instant::now();
            let (c1, c2, z, hist) = (std::sync::Mutex::new(None), std::sync::Mutex::new(None), std::sync::Mutex::new(None), std::sync::Mutex::new(None));
            let each = std::thread::scope(|sc| {
                let a = sc.spawn(|| timed(&|| { *z.lock().unwrap() = Some(zone_field(&rgb, pos.w, pos.h, 768)); }));
                let b = sc.spawn(|| timed(&|| { *c1.lock().unwrap() = Some(clip_field(&rgb, pos.w, pos.h, 1536, margin)); }));
                let c = sc.spawn(|| timed(&|| { *c2.lock().unwrap() = Some(clip_field_from_flags(&pos.clip, pos.w, pos.h, 1536, margin)); }));
                let d = sc.spawn(|| timed(&|| {
                    let mut h = vec![0u32; 256];
                    if pos.gray { for p in rgb.chunks_exact(3) { h[p[0] as usize] += 1; } }
                    else { for p in rgb.chunks_exact(3) { h[((0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32 + 0.5) as usize).min(255)] += 1; } }
                    *hist.lock().unwrap() = Some(h);
                }));
                [a, b, c, d].map(|t| t.join().unwrap())
            });
            let t_meas = ms(t);
            let (t_zone, t_clip1, t_clip2, t_hist) = (each[0], each[1], each[2], each[3]);
            std::hint::black_box((&ov, &z, &c1, &c2, &hist));
            println!("{label:26} ronde {round}: omzetten {t_render:>5.0} | maskers {t_ov:>4.0} | 8-bit {t_rgb:>4.0} | metingen naast elkaar {t_meas:>4.0} (zones {t_zone:.0}, clip {t_clip1:.0}+{t_clip2:.0}, histogram {t_hist:.0}) | samen {:>5.0} ms ({}x{})", t_render + t_ov + t_rgb + t_meas, pos.w, pos.h);
        }
    };
    let run = |label: &str, st: &Settings| run_at(label, st, PREVIEW_EDGE);
    run("bewaard", &s);
    // the quick preview of the window while a slider is dragged (DRAFT_EDGE in gui/main.rs): the same, at a smaller size
    for edge in [1000usize, 1400, 1800] { run_at(&format!("snel voorbeeld rand {edge}"), &s, edge); }
    let mut no_fx = s.clone();
    (no_fx.haze, no_fx.texture, no_fx.clarity) = (0.0, 0.0, 0.0);
    run("zonder haze/texture/clarity", &no_fx);
    let mut no_dodge = s.clone();
    no_dodge.dodge.clear();
    run("zonder burn & dodge", &no_dodge);
    let mut bare = no_fx.clone();
    bare.dodge.clear();
    run("zonder beide", &bare);

    // the loupe of the window: a piece of 480 x 320 at full size, with the settings of the negative and with a detail filter at work
    let at = (cut.cw as f32 * 0.33, cut.ch as f32 * 0.4);
    let variants: Vec<(&str, Settings)> = vec![
        ("vergrootglas, opgeslagen instellingen", s.clone()),
        ("vergrootglas, alleen verscherpen 150", Settings { sharpen: 150.0, sharpen_radius: 1.4, haze: 0.0, texture: 0.0, clarity: 0.0, local_contrast: 0.0, ..s.clone() }),
        ("vergrootglas, texture 60 + clarity 50", Settings { texture: 60.0, clarity: 50.0, haze: 0.0, sharpen: 0.0, local_contrast: 0.0, ..s.clone() }),
        ("vergrootglas, lokaal contrast 60 (1 %)", Settings { local_contrast: 60.0, local_radius: 1.0, haze: 0.0, texture: 0.0, clarity: 0.0, sharpen: 0.0, ..s.clone() }),
    ];
    for (label, st) in &variants {
        for round in 0..3 {
            let t = Instant::now();
            let l = render_loupe(&cut, st, &m, None, at, (480, 320)).unwrap();
            println!("{label:40} ronde {round}: {:>4.0} ms ({}x{})", ms(t), l.w, l.h);
        }
    }
}
