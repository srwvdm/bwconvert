use negconvert::*;
// usage: histo FILE... : the share of the converted preview that is close to white and to black (default settings)
fn main() {
    let border: Option<f32> = std::env::var("BORDER").ok().and_then(|v| v.parse().ok());
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    let (white, black) = (env("WHITE"), env("BLACK"));
    let tone = std::env::var("TONE").ok();
    let gamma = std::env::var("GAMMA").ok().and_then(|v| v.parse::<f32>().ok());
    for a in std::env::args().skip(1) {
        let f = std::path::PathBuf::from(&a);
        let film_base = std::env::var("FILMBASE").ok().and_then(|v| { let n: Vec<f32> = v.split(',').filter_map(|t| t.parse().ok()).collect(); (n.len() == 3).then(|| [n[0], n[1], n[2]]) });
        let s = Settings { film_base, right: a.contains("Blad_53") || a.contains("Blad_51"), lens_on: false, lens_ca: false, border, white_clip: white, black_clip: black, tone: tone.clone(), paper_gamma: gamma.unwrap_or(Settings::default().paper_gamma), ..Settings::default() };
        let Ok(scan) = load_with(&f, &s) else { continue };
        let Ok(cut) = cutout(&scan, &s) else { continue };
        let Ok(m) = measure_cut(&cut, &s) else { continue };
        let Ok(p) = render_with(&cut, &s, Some(1200), &m, true) else { continue };
        let v: Vec<u8> = p.px.iter().map(|q| (q[0] >> 8) as u8).collect();
        let n = v.len() as f32;
        let share = |f: &dyn Fn(u8) -> bool| 100.0 * v.iter().filter(|x| f(**x)).count() as f32 / n;
        let mut sorted = v.clone(); sorted.sort();
        let cc = clip_field_from_flags(&p.clip, p.w, p.h, 100, (env("MARGIN"), env("MARGIN")));
        println!("{:<14} conversie knipt: wit {:.2}% zwart {:.2}% | wit: >=254 {:.2}%  >=250 {:.2}%  >=245 {:.2}%  >=235 {:.2}% | zwart: <=1 {:.2}%  <=5 {:.2}%  <=12 {:.2}% | p1 {} p50 {} p99 {} max {}",
            f.file_name().unwrap().to_string_lossy(), cc.highlights * 100.0, cc.shadows * 100.0, share(&|x| x >= 254), share(&|x| x >= 250), share(&|x| x >= 245), share(&|x| x >= 235),
            share(&|x| x <= 1), share(&|x| x <= 5), share(&|x| x <= 12), sorted[sorted.len() / 100], sorted[sorted.len() / 2], sorted[sorted.len() * 99 / 100], sorted[sorted.len() - 1]);
    }
}
