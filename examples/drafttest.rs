// How far does a picture area found on a reduced copy of the scan (the quick first look) lie from the one found on the whole
// scan? Usage: drafttest <negative.dng>...   (prints the offsets in percent of the area's size)
use negconvert::{Settings, apply_lens, cutout, load, shrink_scan};
use std::time::Instant;

fn main() {
    for path in std::env::args().skip(1) {
        let s = Settings { dust: None, hair: None, ..Settings::default() };
        let mut scan = load(std::path::Path::new(&path)).unwrap();
        let f = scan.w.max(scan.h).div_ceil(2400).max(2);
        let t = Instant::now();
        let small = shrink_scan(&scan, f);
        let t_small = t.elapsed();
        let t = Instant::now();
        let quick = cutout(&small, &s).unwrap();
        let t_cut = t.elapsed();
        apply_lens(&mut scan, &s);
        let full = cutout(&scan, &s).unwrap();
        match (quick.geom, full.geom) {
            (Some(q), Some(g)) => {
                let (qx, qy, qw, qh) = (q.cx * f as f32, q.cy * f as f32, q.cw * f as f32, q.ch * f as f32);
                println!("{}: verkleinen {:?}, uitsnede {:?}; midden {:+.2} % / {:+.2} %, breedte {:+.2} %, hoogte {:+.2} %, kanteling {:+.3} graden",
                    std::path::Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or("?"), t_small, t_cut,
                    (qx - g.cx) / g.cw * 100.0, (qy - g.cy) / g.ch * 100.0, (qw - g.cw) / g.cw * 100.0, (qh - g.ch) / g.ch * 100.0, (q.theta - g.theta).to_degrees());
            }
            (q, g) => println!("{path}: kader gevonden snel {} / volledig {}", q.is_some(), g.is_some()),
        }
    }
}
