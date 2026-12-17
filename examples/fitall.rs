// Meting over veel negatieven: past het lichtveld op de plaats van de houder op elke scan?  Alleen lezen.
// Gebruik: fitall LICHTVELDNAAM LIJST   (LIJST: een bestand met een pad per regel)
use negconvert::{fieldfit, flatfield, load};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let field = flatfield::load(&a[0]).expect("lichtveld");
    let list = std::fs::read_to_string(&a[1]).expect("lijst");
    for line in list.lines().filter(|l| !l.trim().is_empty()) {
        let t = std::time::Instant::now();
        let p = std::path::Path::new(line);
        let r = std::panic::catch_unwind(|| {
            let scan = match load(p) { Ok(s) => s, Err(e) => return format!("LEESFOUT {e}") };
            let shape = field.check(scan.w, scan.h, &scan.meta);
            let shape = match shape { Ok(Some(w)) => format!("waarschuwing[{}]", w.chars().take(70).collect::<String>()), Ok(None) => "zelfde-opstelling".to_string(), Err(e) => format!("fout[{}]", e.chars().take(70).collect::<String>()) };
            let win = fieldfit::holder_window(&scan.data, scan.w, scan.h);
            let fit = fieldfit::check(&scan.data, scan.w, scan.h, &field);
            let turn = win.as_ref().map(|(_, t)| t.map(|v| format!("{v:+.2}")).unwrap_or("-".into())).unwrap_or_default();
            let shape = format!("{shape} horizontaal[{turn}]");
            match (win, fit) {
                (Some((r, turn)), Some(f)) => format!("{}x{} {shape} venster l{:.0} r{:.0} t{:.0} b{:.0} draai{:.2} | midden dx{:.0} dy{:.0} ({:.2} %) draai{} maat{:+.1}/{:+.1} => {}", scan.w, scan.h, r[0], r[1], r[2], r[3], turn.unwrap_or(f32::NAN), f.shift[0], f.shift[1], f.shift_share(), f.turn.map(|t| format!("{t:+.2}")).unwrap_or("-".into()), f.size[0], f.size[1], if f.is_off() { "WAARSCHUWING" } else { "ok" }),
                (Some((r, turn)), None) => format!("{}x{} {shape} venster l{:.0} r{:.0} t{:.0} b{:.0} draai{:.2} | niet te vergelijken", scan.w, scan.h, r[0], r[1], r[2], r[3], turn.unwrap_or(f32::NAN)),
                (None, _) => format!("{}x{} {shape} geen venster gevonden", scan.w, scan.h),
            }
        });
        let out = r.unwrap_or_else(|_| "PANIEK".to_string());
        println!("{}\t{}\t{:.1}s", line, out, t.elapsed().as_secs_f32());
        use std::io::Write; let _ = std::io::stdout().flush();
    }
}
