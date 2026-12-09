// What the frame finder makes of every negative of a folder, on the reduced scan and without the black film edge: its size, its
// shape (long side / short side) and how it was found; FORMAT=135 (or 6x7...) applies the shape of that format. Usage: framecheck <map>...
use negconvert::{Settings, cutout, film_files, load, load_settings, shrink_scan};
fn main() {
    for dir in std::env::args().skip(1) {
        let dir = std::path::PathBuf::from(dir);
        let saved = load_settings(&dir);
        println!("{}", dir.display());
        for f in film_files(&dir) {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            let own = saved.get(&name);
            let format = std::env::var("FORMAT").ok().and_then(|t| negconvert::format_ratio(&t));
            let mut s = Settings { dust: None, hair: None, edge: 0.0, crop: None, format_ratio: format, ..own.cloned().unwrap_or_default() };
            s.spots.clear();
            let Ok(scan) = load(&f) else { continue };
            let fct = scan.w.max(scan.h).div_ceil(2000).max(2);
            let small = shrink_scan(&scan, fct);
            match cutout(&small, &s) {
                Ok(c) => {
                    let (long, short) = (c.cw.max(c.ch) as f32, c.cw.min(c.ch) as f32);
                    let how = if c.note.contains("houderopening") { "opening" } else if c.framed { "kader" } else { "geen" };
                    let how = if c.note.contains("vorm van") { format!("{how}, vorm toegepast") } else { how.to_string() };
                    let mid = c.geom.map(|g| format!("midden ({:5.0},{:5.0})", g.cx * fct as f32, g.cy * fct as f32)).unwrap_or_default();
                    println!("{name:16} {:5} x {:5}  {mid}  {}  verhouding {:.3}  ({how}{})", c.cw * fct, c.ch * fct, if c.cw >= c.ch { "liggend" } else { "staand " }, long / short, if own.is_some_and(|o| o.crop.is_some()) { ", met de hand" } else { "" });
                }
                Err(e) => println!("{name:16} {e}"),
            }
        }
    }
}
