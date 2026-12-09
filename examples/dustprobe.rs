// How many of the spots a person picked by hand does the dust finder find, and how many spots does it propose that nobody picked?
// Only negatives that have hand-picked spots are used (they are the labelled data for a better finder). Usage: dustprobe <map>...
// SENS=0..100 sets the finder's sensitivity (default 100: as many candidates as it can make); RANKED=1 uses the learned judge (then SENS
// decides how likely a proposal must be; its own hand-picked spots were part of what it learned from, so the recall is hopeful). Prints per negative and in total.
use negconvert::{Settings, find_dust_ranked, find_dust_surround, apply_lens, cutout, load, load_settings, film_files, scan_to_cutout};

fn main() {
    let sens: f32 = std::env::var("SENS").ok().and_then(|s| s.parse().ok()).unwrap_or(100.0);
    let (mut tu, mut tf, mut tc) = (0usize, 0usize, 0usize);
    for dir in std::env::args().skip(1) {
        let dir = std::path::PathBuf::from(dir);
        let saved = load_settings(&dir);
        for f in film_files(&dir) {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            let Some(own) = saved.get(&name) else { continue };
            if own.spots.is_empty() { continue; }
            let s = Settings { dust: None, hair: None, spots: Vec::new(), ..own.clone() };
            let Ok(mut scan) = load(&f) else { continue };
            apply_lens(&mut scan, &s);
            let Ok(cut) = cutout(&scan, &s) else { continue };
            let Some(g) = cut.geom else { continue };
            let surrounds: Vec<f32> = std::env::var("MS").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_else(|| vec![0.0]);
            for ms in surrounds {
            let found = if std::env::var("RANKED").is_ok() { find_dust_ranked(&cut.buf, cut.cw, cut.ch, sens, std::env::var("QUIET").is_ok()) } else { find_dust_surround(&cut.buf, cut.cw, cut.ch, sens, if ms > 0.0 { ms } else { 0.78 }) };
            let hand: Vec<(f32, f32, f32)> = own.spots.iter().map(|p| { let (x, y) = scan_to_cutout(&g, p.x, p.y); (x, y, p.r) }).collect();
            let inside = |x: f32, y: f32| x >= 0.0 && y >= 0.0 && x < cut.cw as f32 && y < cut.ch as f32;
            let hand: Vec<_> = hand.into_iter().filter(|(x, y, _)| inside(*x, *y)).collect();
            if let Ok(prefix) = std::env::var("DUMP") {
                // a contact sheet of the first hand-picked spots (64 x 64 px around each, enlarged 2x), to see what was picked
                let (cols, tile, zoom) = (8usize, 64usize, 2usize);
                let n = hand.len().min(48);
                let rows = n.div_ceil(cols);
                let (sw, sh) = (cols * tile * zoom, rows * tile * zoom);
                let mut img = vec![0u8; sw * sh];
                let top = { let mut v: Vec<f32> = cut.buf.iter().step_by(101).map(|p| p[1]).collect(); v.sort_by(|a, b| a.total_cmp(b)); v[v.len() * 995 / 1000].max(1e-4) };
                for (k, (hx, hy, _)) in hand.iter().take(n).enumerate() {
                    let (ox, oy) = ((k % cols) * tile * zoom, (k / cols) * tile * zoom);
                    for ty in 0..tile * zoom { for tx in 0..tile * zoom {
                        let (sx, sy) = (hx.round() as i64 + (tx / zoom) as i64 - tile as i64 / 2, hy.round() as i64 + (ty / zoom) as i64 - tile as i64 / 2);
                        let v = if sx >= 0 && sy >= 0 && (sx as usize) < cut.cw && (sy as usize) < cut.ch { cut.buf[sy as usize * cut.cw + sx as usize][1] } else { 0.0 };
                        let centre = (tx / zoom).abs_diff(tile / 2) <= 0 && (ty / zoom).abs_diff(tile / 2) <= 0;
                        img[(oy + ty) * sw + ox + tx] = if centre { 255 } else { ((v / top).clamp(0.0, 1.0).powf(0.5) * 255.0) as u8 };
                    } }
                }
                let out = format!("{prefix}_{}.pgm", name.trim_end_matches(".dng"));
                let mut bytes = format!("P5\n{sw} {sh}\n255\n").into_bytes();
                bytes.extend_from_slice(&img);
                let _ = std::fs::write(&out, bytes);
            }
            let hit = hand.iter().filter(|(x, y, r)| found.iter().any(|c| (c.x - x).hypot(c.y - y) <= r + c.r + 4.0)).count();
            let match_c = found.iter().filter(|c| hand.iter().any(|(x, y, r)| (c.x - x).hypot(c.y - y) <= r + c.r + 4.0)).count();
            println!("MS {ms}: {}/{name}: {} px, met de hand {} (in het kader), gevonden {} kandidaten; daarvan raken {} een handplek; {} handplekken gevonden ({:.0} %)",
                dir.file_name().and_then(|n| n.to_str()).unwrap_or(""), format!("{}x{}", cut.cw, cut.ch), hand.len(), found.len(), match_c, hit, 100.0 * hit as f32 / hand.len().max(1) as f32);
            tu += hand.len(); tf += hit; tc += found.len();
            }
        }
    }
    println!("totaal: {tu} handplekken, {tf} gevonden ({:.0} %), {tc} kandidaten", 100.0 * tf as f32 / tu.max(1) as f32);
}
