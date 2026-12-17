// Compares the scanning-lens correction made with the warp on a coarse grid against the exact one (every pixel), and times both.
// Usage: lenscheck <negative.dng>
use negconvert::{LensOptions, Settings, apply_with_grid, load, WARP_GRID};
use std::time::Instant;

fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).expect("give a negative"));
    let s = Settings::default();
    let o = LensOptions { on: s.lens_on, lens: s.lens.clone(), ca: s.lens_ca, persp: None };
    let mut exact = load(&path).unwrap();
    let mut fast = load(&path).unwrap();
    let t = Instant::now();
    let note = apply_with_grid(&mut exact, &o, 1);
    println!("exact (elke pixel): {:?}  {note}", t.elapsed());
    let t = Instant::now();
    apply_with_grid(&mut fast, &o, WARP_GRID);
    println!("raster van {WARP_GRID} pixels: {:?}", t.elapsed());
    for (naam, on, ca) in [("alleen lensprofiel", true, false), ("alleen kleurfout", false, true)] {
        let mut sc = load(&path).unwrap();
        let t = Instant::now();
        apply_with_grid(&mut sc, &LensOptions { on, lens: None, ca, persp: None }, WARP_GRID);
        println!("{naam}: {:?}", t.elapsed());
    }
    let (mut max, mut sum, mut over) = (0f32, 0f64, 0usize);
    for (a, b) in exact.data.iter().zip(&fast.data) {
        for c in 0..3 {
            let d = (a[c] - b[c]).abs() / a[c].abs().max(0.02);
            max = max.max(d);
            sum += d as f64;
            if d > 0.01 { over += 1; }
        }
    }
    println!("verschil (relatief): gemiddeld {:.5}, grootste {:.4}, meer dan 1 %: {} van {} waarden", sum / (exact.data.len() * 3) as f64, max, over, exact.data.len() * 3);
}
