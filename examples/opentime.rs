// Times the steps of opening a negative in the window: reading the scan, cutting out (with and without dust and
// hair repair), measuring, and the preview conversion. Usage: opentime <negative.dng>
use negconvert::{Settings, cutout, load_with, measure_cut, render_with};
use std::time::Instant;

fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).expect("give a negative"));
    let mut s = Settings::default();
    s.right = false;
    for (naam, lens, ca) in [("zonder lenscorrectie", false, false), ("lenscorrectie zonder kleurfout", true, false), ("lenscorrectie met kleurfout", true, true)] {
        let mut s2 = s.clone();
        s2.lens_on = lens;
        s2.lens_ca = ca;
        let t = Instant::now();
        let sc = load_with(&path, &s2).unwrap();
        println!("scan lezen {naam}: {:?} ({}x{})", t.elapsed(), sc.w, sc.h);
    }
    let t = Instant::now();
    let scan = load_with(&path, &s).unwrap();
    println!("scan lezen (decoderen, lenscorrectie {}): {:?}  {}x{}", if s.lens_on { "aan" } else { "uit" }, t.elapsed(), scan.w, scan.h);
    for (naam, dust, hair) in [("zonder stof en haren", None, None), ("met stof", Some(60.0), None), ("met stof en haren", Some(60.0), Some(60.0))] {
        s.dust = dust;
        s.hair = hair;
        let t = Instant::now();
        let cut = cutout(&scan, &s).unwrap().into_owned();
        let t_cut = t.elapsed();
        let t = Instant::now();
        let m = measure_cut(&cut, &s).unwrap();
        let t_meas = t.elapsed();
        let t = Instant::now();
        let _ = render_with(&cut, &s, Some(1536), &m, true).unwrap();
        println!("{naam}: uitsnede {:?} ({}x{}), meten {:?}, voorbeeld {:?}", t_cut, cut.cw, cut.ch, t_meas, t.elapsed());
    }
}
