// Measures every negative of a folder: per frame the lightest and the densest part (its range in stops), and for the film the black (the
// lightest of all: the film base, zone 0). The white is per frame: exposure and development decide it. Usage: filmlevels <map>
use negconvert::{combine_levels, film_files, load_settings, measure_frame, Settings};
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("give a folder"));
    let saved = load_settings(&dir);
    let mut frames = Vec::new();
    for f in film_files(&dir) {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let s: Settings = saved.get(&name).cloned().unwrap_or_default();
        let t = std::time::Instant::now();
        match measure_frame(&f, &s) {
            Ok(l) => { println!("{name}: lichtste {:.4} {:.4} {:.4}  donkerste {:.4} {:.4} {:.4}  ({:.1} stops groen, {:?})", l.base[0], l.base[1], l.base[2], l.white[0], l.white[1], l.white[2], (l.base[1] / l.white[1]).log2(), t.elapsed()); frames.push(l); }
            Err(e) => println!("{name}: {e}"),
        }
    }
    if let Some(film) = combine_levels(frames) {
        println!("FILM: zwart (filmbasis, het lichtste van alle negatieven) {:.4} {:.4} {:.4} uit {}; het wit is per negatief (zie het bereik in stops hierboven); de lichtste staat {:.1} stop boven de volgende",
            film.base[0], film.base[1], film.base[2], film.base_from, film.base_outlier_stops());
    }
}
