use negconvert::*;
// usage: skycurve FOLDER FILE : the tone curve of the saved settings (output 0..255 for inputs 0..1 in steps), and with the
// default tone settings (same exposure, brightness), to see how much of the top end is squeezed into the last few levels
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(&a[1]);
    let s = load_settings(&dir).get(&a[2]).cloned().unwrap();
    let mut d = Settings::default();
    d.gray = s.gray;
    for (name, st) in [("bewaard", &s), ("standaard", &d)] {
        let c = tone_curve(st, 101, None, None, None);
        print!("{name:10}");
        for i in (50..=100).step_by(5) { print!(" {:.0}:{:.1}", i as f32, c[i] * 255.0); }
        println!();
        // the input range (of 0..1) that ends in the top 8 levels
        let top = c.iter().position(|v| *v * 255.0 >= 247.0).unwrap_or(100);
        println!("           de laatste 8 niveaus (>=247) beginnen bij invoer {top} % van het bereik; contrast {} paper_gamma {} soft_highs {} zones {:?}", st.contrast, st.paper_gamma, st.soft_highs, st.zones);
    }
}
