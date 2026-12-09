// How long the dust proposals take on one negative: opening it, the cut-out, the plain finder, and Slim zoeken (with and without
// "alleen rustige delen"). Usage: dusttime <negatief>
use negconvert::{Settings, apply_lens, cutout, find_dust, find_dust_ranked, load};
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("negatief");
    let s = Settings { dust: None, hair: None, ..Settings::default() };
    let t = Instant::now();
    let mut scan = load(std::path::Path::new(&path)).expect("laden");
    println!("openen (decoderen en ontwikkelen): {:.1} s  ({}x{} px)", t.elapsed().as_secs_f32(), scan.w, scan.h);
    let t = Instant::now();
    apply_lens(&mut scan, &s);
    println!("lenscorrectie: {:.1} s", t.elapsed().as_secs_f32());
    let t = Instant::now();
    let cut = cutout(&scan, &s).expect("uitsnede");
    println!("uitsnede: {:.1} s  ({}x{} px)", t.elapsed().as_secs_f32(), cut.cw, cut.ch);
    for sens in [70.0f32] {
        let t = Instant::now();
        let n = find_dust(&cut.buf, cut.cw, cut.ch, sens).len();
        println!("gewone stofzoeker (gevoeligheid {sens}): {:.1} s, {n} voorstellen", t.elapsed().as_secs_f32());
        for quiet in [false, true] {
            let t = Instant::now();
            let n = find_dust_ranked(&cut.buf, cut.cw, cut.ch, sens, quiet).len();
            println!("Slim zoeken{} (gevoeligheid {sens}): {:.1} s, {n} voorstellen", if quiet { " + alleen rustige delen" } else { "" }, t.elapsed().as_secs_f32());
        }
    }
}
