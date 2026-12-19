// How long the scanning lens' correction (distortion, vignetting, colour fringing) takes on a real scan, and a checksum of the result.
// Run it twice, once as it is and once with NEGCONVERT_LENS_REFERENCE=1 (the first way of sampling): the times differ, the checksums must not.
// Usage: lenstime FILE.dng
use negconvert::{Settings, apply_lens, load_with};
use std::time::Instant;

fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).expect("give a negative"));
    let off = Settings { lens_on: false, lens_ca: false, ..Settings::default() };
    let on = Settings { lens_on: true, lens_ca: true, ..Settings::default() };
    for round in 0..2 {
        let mut scan = load_with(&path, &off).unwrap();
        let t = Instant::now();
        apply_lens(&mut scan, &on);
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        let mut h: u64 = 0xcbf29ce484222325;
        for p in &scan.data { for v in p { h = (h ^ v.to_bits() as u64).wrapping_mul(0x100000001b3); } }
        println!("ronde {round}: apply_lens {ms:.0} ms ({}x{}, {}), checksum {h:016x}", scan.w, scan.h, if std::env::var_os("NEGCONVERT_LENS_REFERENCE").is_some() { "eerste manier" } else { "snelle manier" });
    }
}
