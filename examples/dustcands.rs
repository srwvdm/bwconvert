// Candidates for dust, hairs and fibres in every negative of some folders, for labelling and for training a better finder.
// Every candidate is a spot or a hair the finders propose (as many as they can make), or a spot a person picked by hand; of each
// one a 160 x 160 patch of the picture around it is saved (the scan's brightness as the finder sees it: green channel, square root, 8 bits).
// Per negative at most NB spots and NH hairs are kept (spread over their strengths), and the spots picked by hand (at most 60).
// Usage: dustcands <uitmap> <map>...   writes <uitmap>/<map>_<negatief>.json (the candidates) and .f32 (the patches, 160*160 bytes each).
use negconvert::dustclass::{features, light_end, patch_at};
use negconvert::{Settings, apply_lens, cutout, find_dust_ranked, find_dust_surround, find_hairs, film_files, load, load_settings, scan_to_cutout};

const P: usize = 160;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("uitmap"));
    std::fs::create_dir_all(&out).ok();
    let surround: f32 = std::env::var("MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0.78);
    for dir in args {
        let dir = std::path::PathBuf::from(dir);
        let film = dir.file_name().and_then(|n| n.to_str()).unwrap_or("film").to_string();
        let saved = load_settings(&dir);
        for f in film_files(&dir) {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").trim_end_matches(".dng").trim_end_matches(".DNG").trim_end_matches(".RW2").trim_end_matches(".rw2").to_string();
            let tag = format!("{film}_{name}");
            if out.join(format!("{tag}.json")).exists() { continue; }
            let own = saved.get(&format!("{name}.dng")).cloned().unwrap_or_default();
            let s = Settings { dust: None, hair: None, spots: Vec::new(), ..own.clone() };
            let mut scan = match load(&f) { Ok(s) => s, Err(e) => { eprintln!("{tag}: {e}"); continue } };
            apply_lens(&mut scan, &s);
            let Ok(cut) = cutout(&scan, &s) else { continue };
            let Some(g) = cut.geom else { eprintln!("{tag}: geen kader"); continue };
            let (w, h) = (cut.cw, cut.ch);
            let top = { let mut v: Vec<f32> = cut.buf.iter().step_by(97).map(|p| p[1]).collect(); v.sort_by(|a, b| a.total_cmp(b)); v[v.len() * 995 / 1000].max(1e-4) };
            let mut cands: Vec<(u8, f32, f32, f32, f32, f32)> = Vec::new(); // kind, x, y, r, strength, length
            if let Ok(sens) = std::env::var("RANKED").map(|v| v.parse::<f32>().unwrap_or(50.0)) {
                // what the learned judge proposes (RANKED=sensitivity; with QUIET set only on quiet film), as the program would show it
                for sp in find_dust_ranked(&cut.buf, w, h, sens, std::env::var("QUIET").is_ok()) { cands.push((0, sp.x, sp.y, sp.r, sp.strength, 0.0)); }
            } else {
                for sp in find_dust_surround(&cut.buf, w, h, 100.0, surround) { cands.push((0, sp.x, sp.y, sp.r, sp.strength, 0.0)); }
            }
            for hr in find_hairs(&cut.buf, w, h, 70.0) {
                if hr.px.is_empty() { continue; }
                let n = hr.px.len() as f32;
                let (cx, cy) = (hr.px.iter().map(|p| p.0 as f32).sum::<f32>() / n, hr.px.iter().map(|p| p.1 as f32).sum::<f32>() / n);
                // the hair's pixel nearest to its centroid (a curved hair has its centroid beside it)
                let m = hr.px.iter().min_by(|a, b| ((a.0 as f32 - cx).hypot(a.1 as f32 - cy)).total_cmp(&((b.0 as f32 - cx).hypot(b.1 as f32 - cy)))).copied().unwrap_or((cx as u32, cy as u32));
                cands.push((1, m.0 as f32, m.1 as f32, 0.0, hr.strength, n));
            }
            for p in &own.spots {
                let (x, y) = scan_to_cutout(&g, p.x, p.y);
                if x >= 0.0 && y >= 0.0 && x < w as f32 && y < h as f32 { cands.push((2, x, y, p.r, p.strength, 0.0)); }
            }
            // QUIET=0.012: only spots on quiet film (how rough the surroundings are, the 13th number of the judge), where dust shows
            if let Some(q) = std::env::var("QUIET").ok().and_then(|v| v.parse::<f32>().ok()) {
                let top = light_end(&cut.buf);
                cands.retain(|c| c.0 != 0 || features(&patch_at(&cut.buf, w, h, top, c.1, c.2))[12] < q);
            }
            let (nb, nh) = (std::env::var("NB").ok().and_then(|v| v.parse().ok()).unwrap_or(40usize), std::env::var("NH").ok().and_then(|v| v.parse().ok()).unwrap_or(15usize));
            let spread = |kind: u8, keep: usize, c: &[(u8, f32, f32, f32, f32, f32)]| -> Vec<(u8, f32, f32, f32, f32, f32)> {
                let mut v: Vec<_> = c.iter().filter(|x| x.0 == kind).copied().collect();
                v.sort_by(|a, b| b.4.total_cmp(&a.4));
                if v.len() <= keep { return v; }
                (0..keep).map(|i| v[i * v.len() / keep]).collect()
            };
            let mut hand: Vec<_> = cands.iter().filter(|c| c.0 == 2).copied().collect();
            hand.truncate(60);
            let cands: Vec<_> = spread(0, nb, &cands).into_iter().chain(spread(1, nh, &cands)).chain(hand).collect();
            let mut json = String::from("[");
            let mut data: Vec<u8> = Vec::with_capacity(cands.len() * P * P);
            for (i, (kind, x, y, r, st, len)) in cands.iter().enumerate() {
                if i > 0 { json.push(','); }
                json.push_str(&format!("{{\"kind\":{kind},\"x\":{x:.1},\"y\":{y:.1},\"r\":{r:.1},\"strength\":{st:.3},\"len\":{len:.0}}}"));
                let (cx, cy) = (x.round() as i64, y.round() as i64);
                for ty in 0..P as i64 {
                    for tx in 0..P as i64 {
                        let (sx, sy) = ((cx + tx - P as i64 / 2).clamp(0, w as i64 - 1) as usize, (cy + ty - P as i64 / 2).clamp(0, h as i64 - 1) as usize);
                        let v = (cut.buf[sy * w + sx][1] / top).clamp(0.0, 1.0).sqrt();
                        data.push((v * 255.0 + 0.5) as u8);
                    }
                }
            }
            json.push(']');
            std::fs::write(out.join(format!("{tag}.f32")), &data).ok();
            std::fs::write(out.join(format!("{tag}.json")), json).ok();
            let (b, hh, hand) = (cands.iter().filter(|c| c.0 == 0).count(), cands.iter().filter(|c| c.0 == 1).count(), cands.iter().filter(|c| c.0 == 2).count());
            println!("{tag}: {w}x{h}, {b} vlekken, {hh} haren, {hand} handplekken");
        }
    }
}
