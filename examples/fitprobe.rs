// Meting: ligt het venster van de houder op een scan op dat van een lichtveld?  Gebruik: fitprobe SCAN LICHTVELDNAAM [DX DY]
// Met DX DY (pixels) wordt de scan eerst zo verschoven: een houder die anders is teruggezet.
use negconvert::{fieldfit, flatfield, load};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut scan = load(std::path::Path::new(&a[0])).expect("scan");
    if let (Some(dx), Some(dy)) = (a.get(2).and_then(|v| v.parse::<isize>().ok()), a.get(3).and_then(|v| v.parse::<isize>().ok())) {
        let (w, h) = (scan.w as isize, scan.h as isize);
        let old = std::mem::take(&mut scan.data);
        scan.data = (0..w * h).map(|i| { let (x, y) = ((i % w - dx).clamp(0, w - 1), (i / w - dy).clamp(0, h - 1)); old[(y * w + x) as usize] }).collect();
    }
    let field = flatfield::load(&a[1]).expect("lichtveld");
    let hw = fieldfit::holder_window(&scan.data, scan.w, scan.h);
    println!("venster in de scan (l r t b px, draaiing graden): {hw:?}");
    println!("venster in het lichtveld (aandelen): {:?}, draaiing boven/onder {:?}", field.info.measure.window, field.info.measure.geometry.as_ref().map(|g| (g.angle[0] + g.angle[2]) / 2.0));
    match fieldfit::check(&scan.data, scan.w, scan.h, &field) {
        Some(f) => println!("{f:?}  verschuiving {:.2} %  afwijkend: {}\n{}", f.shift_share(), f.is_off(), f.warning().unwrap_or_else(|| f.fine())),
        None => println!("niet te vergelijken"),
    }
}
