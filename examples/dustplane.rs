// The picture area of negatives that have hand-picked spots, as the finders see it (green channel, square root of the brightness
// over the scan's light end, 16 bits), with the spots picked by hand in the pixels of that area: the data to learn a pixel-wise
// dust finder from. Usage: dustplane <uitmap> <map>...   writes <uitmap>/<map>_<negatief>.u16 (little endian, w*h) and .json.
use negconvert::{Settings, apply_lens, cutout, dustclass::light_end, film_files, load, load_settings, scan_to_cutout};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("uitmap"));
    std::fs::create_dir_all(&out).ok();
    let all = std::env::var("ALL").is_ok();
    for dir in args {
        let dir = std::path::PathBuf::from(dir);
        let film = dir.file_name().and_then(|n| n.to_str()).unwrap_or("film").to_string();
        let saved = load_settings(&dir);
        for f in film_files(&dir) {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").trim_end_matches(".dng").to_string();
            let tag = format!("{film}_{name}");
            let own = saved.get(&format!("{name}.dng")).cloned().unwrap_or_default();
            if (own.spots.is_empty() && !all) || out.join(format!("{tag}.json")).exists() { continue; }
            let s = Settings { dust: None, hair: None, spots: Vec::new(), ..own.clone() };
            let Ok(mut scan) = load(&f) else { continue };
            apply_lens(&mut scan, &s);
            let Ok(cut) = cutout(&scan, &s) else { continue };
            let Some(g) = cut.geom else { continue };
            let top = light_end(&cut.buf);
            let mut bytes: Vec<u8> = Vec::with_capacity(cut.buf.len() * 2);
            for p in cut.buf.iter() { let v = ((p[1] / top).clamp(0.0, 1.0).sqrt() * 65535.0 + 0.5) as u16; bytes.extend_from_slice(&v.to_le_bytes()); }
            let spots: Vec<String> = own.spots.iter().filter_map(|p| {
                let (x, y) = scan_to_cutout(&g, p.x, p.y);
                (x >= 0.0 && y >= 0.0 && x < cut.cw as f32 && y < cut.ch as f32).then(|| format!("{{\"x\":{x:.1},\"y\":{y:.1},\"r\":{:.1}}}", p.r))
            }).collect();
            std::fs::write(out.join(format!("{tag}.u16")), bytes).ok();
            std::fs::write(out.join(format!("{tag}.json")), format!("{{\"w\":{},\"h\":{},\"spots\":[{}]}}", cut.cw, cut.ch, spots.join(","))).ok();
            println!("{tag}: {}x{}, {} handplekken", cut.cw, cut.ch, spots.len());
        }
    }
}
