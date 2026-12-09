use negconvert::*;
use std::time::Instant;
// usage: dodgetime FOLDER FILE : how long a preview takes with the saved selections, and without
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(&a[1]);
    let s = load_settings(&dir).get(&a[2]).cloned().unwrap();
    let scan = load_with(&dir.join(&a[2]), &s).unwrap();
    let cut = cutout(&scan, &s).unwrap().into_owned();
    let m = measure_cut(&cut, &s).unwrap();
    let run = |label: &str, st: &Settings| {
        for round in 0..2 {
            let t = Instant::now();
            let p = render_with(&cut, st, Some(1500), &m, true).unwrap();
            let t1 = t.elapsed();
            let t = Instant::now();
            let ov = mask_overlays(&cut, st, p.w, p.h, p.step);
            println!("{label:28} ronde {round}: omzetten {:>5.0} ms, maskers {:>5.0} ms ({} stuks)", t1.as_secs_f32() * 1000.0, t.elapsed().as_secs_f32() * 1000.0, ov.len());
        }
    };
    run("bewaard (voor de kromme)", &s);
    let mut after = s.clone();
    for r in after.dodge.iter_mut() { r.before_curve = false; }
    run("licht na de kromme", &after);
    let mut ev2 = s.clone();
    for r in ev2.dodge.iter_mut() { r.ev -= 0.2; }
    run("ev iets anders", &ev2);
    let mut none = s.clone();
    none.dodge.clear();
    run("zonder selectie", &none);
}
