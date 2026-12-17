// Controle van de trapeziumcorrectie op een echte opname van het licht: de randen van het venster voor en na.
// Gebruik: keystonecheck OPNAME.dng LICHTVELDNAAM [SCAN.dng]
use negconvert::{apply_lens, flatfield, load, Settings};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut scan = load(std::path::Path::new(&a[0])).expect("opname");
    let before = flatfield::make_from(&scan.data, scan.w, scan.h, &scan.meta, "v", "x", flatfield::SMOOTH_DEFAULT).expect("veld");
    let g0 = before.info.measure.geometry.clone().expect("geometrie");
    let s = Settings { flat: Some(a[1].clone()), keystone: true, lens_on: false, lens_ca: false, ..Settings::default() };
    let t = std::time::Instant::now();
    apply_lens(&mut scan, &s);
    println!("apply_lens: {:.1} s; {}", t.elapsed().as_secs_f32(), scan.lens_note);
    let after = flatfield::make_from(&scan.data, scan.w, scan.h, &scan.meta, "n", "x", flatfield::SMOOTH_DEFAULT).expect("veld");
    let g1 = after.info.measure.geometry.clone().expect("geometrie");
    println!("voor: hoeken {:?} gedraaid {:+.3} convergentie {:?} buiging {:?}", g0.angle, g0.rotation(), g0.convergence(), g0.bow);
    println!("na:   hoeken {:?} gedraaid {:+.3} convergentie {:?} buiging {:?}", g1.angle, g1.rotation(), g1.convergence(), g1.bow);
    println!("venster voor {:?} na {:?}", before.info.measure.window, after.info.measure.window);
    if let Some(scan) = a.get(2) { scan_check(scan, &a[1]); }
}

/// Met een scan als derde argument: dezelfde controle van de rand van het filmbeeld, op de scan zoals hij is en op de rechtgezette scan.
/// Beide moeten dezelfde getallen geven (het oordeel hangt niet af van of er al is rechtgezet).
#[allow(dead_code)]
fn scan_check(path: &str, field: &str) {
    use negconvert::{cutout, framecheck, load_with};
    for keystone in [false, true] {
        let s = Settings { flat: Some(field.to_string()), keystone, ..Settings::default() };
        let scan = load_with(std::path::Path::new(path), &s).expect("scan");
        let cut = cutout(&scan, &s).expect("uitsnede");
        match framecheck::check(&cut, (scan.w, scan.h), &s, scan.keystone.is_some()) {
            Some(c) => println!("rechtgezet: {keystone:5}  zonder {:?}  met {:?}  oordeel {:?}", c.without(), c.with(), c.effect()),
            None => println!("rechtgezet: {keystone:5}  niet te meten"),
        }
    }
}
