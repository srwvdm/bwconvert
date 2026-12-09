//! negconvert: scanned negatives (DNG / ARW) -> straightened, cut-out, mirrored positives as 16-bit PSD files.
use negconvert::{Settings, convert_file, film_files, is_negative_file, outputs_of};
use std::path::PathBuf;

const USAGE: &str = "negconvert BESTAND|MAP... [--noflip] [--rotate90|180|270] [--right] [--exposure X] [--brightness X] [--contrast X] [--darks X] [--dust N] [--haren N] [--rand N] [--papiergamma X] [--gradatie G] [--vlak] [--instellingen] [--color] [--preset NAAM] [--out MAP] [--force]
  Meerdere bestanden (bijv. ./*.dng) of een map (alle DNG, ARW en RW2 erin) kan ook; bestaande PSD's worden dan overgeslagen.
  Zet een gescand negatief om naar een positief en schrijft MAP/<naam>.psd (standaard: psd/ naast het bestand).
  Een kader met filmrand wordt zelf gevonden, rechtgezet en uitgesneden; een heel vel (4x5) wordt als geheel omgezet.
  Het beeld wordt standaard horizontaal gespiegeld.
  --noflip     niet spiegelen          --rotate90/180/270  rechtsom draaien (voor het spiegelen)
  --right      rechter negatief van een strook met twee negatieven (het complete)
  --color      kleuren-PSD (standaard: grijs)   --preset  filmpreset (standaard: Standard)
  --instellingen  gebruik per negatief de instellingen die in het venster zijn bewaard (negconvert-instellingen.json)
  --gradatie G  zwart-wit harder of zachter: 00, 0, 0.5 ... 5 (standaard 2). Bij Multigrade (de standaard) de gradatie van het papier, bij --tone linear_gamma rond het midden van het beeld
  --tone NAAM  tooncurve (standaard multigrade, bij kleur die van de preset; ook lab_standard, lab_soft, lab_hard, cinematic, linear, linear_gamma, ...); --papiergamma zonder --tone kiest linear_gamma   --look NAAM  kleurmodel   --wb NAAM  witbalans
  --lenscorrectie  fouten van de scanlens (vervorming, vignettering) verwijderen, lens uit het bestand (standaard aan)   --lens NAAM  een andere lens
  --kleurfout  kleurzomen van de scanlens verwijderen (standaard aan)
  --geenlens / --geenkleurfout  deze correcties uitzetten
  --border PROCENT  rand die niet meetelt bij het meten (standaard 3)   --presat 1..5  verzadiging voor de curve
  --filmbasis R,G,B  de blanke film (filmbasis, de zwartpunt) met de hand, lineaire scanwaarden; met --instellingen gebruikt het de filmbasis die in het venster voor de film is gekozen
  --formaat NAAM  het filmformaat (135, 6x4,5, 6x6, 6x7, 6x9, 4x5): een kader dat een paar procent afwijkt krijgt de vorm; met --instellingen het formaat uit het tabblad Film
  --zwartniveau N  het donkerste van het beeld voor de printer, 0-255 (standaard 14; 0 laat zuiver zwart toe)
  --lokaalcontrast N  lokaal contrast van het resultaat, -100..100 (standaard 0 = uit; min maakt zachter)   --lokaalstraal P  straal in % van de lange zijde, 0,1-10 (standaard 1)
  --verscherpen N  verscherpen van het resultaat, 0-300 % (standaard 0 = uit)   --verscherpstraal P  straal in pixels van het volle formaat, 0,3-5 (standaard 1)
  --verscherpdetail N  hoeveel van de overshoot langs een harde rand mag, 0-100 (standaard 25; laag = geen halo's)   --verscherpmasker N  vlakke delen (korrel) sparen, 0-100 (standaard 0)
  --haze N  --texture N  --clarity N  de Dehaze, Texture en Clarity van LightCraft op het resultaat, -100..100 (standaard 0 = uit; haze + haalt nevel weg, - voegt toe)
  --korrelsparen N  neemt een deel van texture en clarity weg waar het detail zo klein is als korrel, 0-100 (standaard 0 = uit, dan is het LightCrafts eigen resultaat)
  --lights --whites --blacks --glow --fade --softhighs --softlows --whiteclip --blackclip --temp --tint --saturation  WAARDE
  --tiff       schrijft ook een vlakke TIFF (16-bit, grijs als het zwart-wit is, ZIP) in tiff/ naast het bestand   --alleen-tiff  alleen de TIFF, geen PSD
  --dng        schrijft ook een lineaire DNG (16-bit float, sRGB, een neutraal wit: om verder te werken in darktable of LightCraft; zet in darktable de werkstroom op none, zie de README) in dng/ naast het bestand, met -positief achter de naam   --alleen-dng  alleen de DNG
  --tiffcompressie zip|lzw|geen  hoe de TIFF wordt ingepakt (standaard zip)   --tiffgrijs  zwart-wit als één grijs kanaal (standaard drie gelijke kanalen: RGB)
  --force      bestaand bestand overschrijven";

fn die(msg: &str) -> ! { eprintln!("negconvert: {msg}"); std::process::exit(1) }


fn number(args: &mut impl Iterator<Item = String>, name: &str) -> f32 {
    args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| die(&format!("{name} mist een getal")))
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut inputs, mut out_dir, mut force, mut saved) = (Vec::<PathBuf>::new(), None::<PathBuf>, false, false);
    let mut s = Settings::default();
    let (mut tone_given, mut gamma_given) = (false, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--noflip" => s.flip = false, "--rotate90" => s.rot = 1, "--rotate180" => s.rot = 2, "--rotate270" => s.rot = 3,
            "--gray" => s.gray = true, "--color" => s.gray = false, "--right" => s.right = true, "--force" => force = true, "--instellingen" => saved = true,
            "--darks" => s.darks = number(&mut args, "--darks"),
            "--dust" => s.dust = Some(number(&mut args, "--dust").clamp(0.0, 100.0)),
            "--vlak" => s.dodge_layers = false,
            "--tiff" => s.tiff = true,
            "--alleen-tiff" => { s.tiff = true; s.psd = false }
            "--dng" => s.dng = true,
            "--alleen-dng" => { s.dng = true; s.psd = false; s.tiff = false }
            "--tiffgrijs" => s.tiff_gray = true,
            "--filmbasis" => { let v: Vec<f32> = args.next().unwrap_or_else(|| die("--filmbasis mist waarden")).split(',').filter_map(|t| t.trim().parse().ok()).collect(); if v.len() != 3 || v.iter().any(|x| !(*x > 0.0)) { die("--filmbasis: geef drie getallen, R,G,B (lineair, bijv. 0.41,0.27,0.14)") } s.film_base = Some([v[0], v[1], v[2]]) }
            "--formaat" => { let t = args.next().unwrap_or_else(|| die("--formaat mist een naam (135, 6x4,5, 6x6, 6x7, 6x9, 4x5)")); s.format_ratio = Some(negconvert::format_ratio(&t).unwrap_or_else(|| die(&format!("onbekend formaat '{t}'; kies uit 135, 6x4,5, 6x6, 6x7, 6x9, 4x5")))) }
            "--zwartniveau" => s.black_level = number(&mut args, "--zwartniveau").clamp(0.0, 80.0),
            "--tiffcompressie" => s.tiff_packing = match args.next().as_deref() { Some("zip") => negconvert::TiffPacking::Zip, Some("lzw") => negconvert::TiffPacking::Lzw, Some("geen") => negconvert::TiffPacking::Geen, _ => die("--tiffcompressie: kies zip, lzw of geen") },
            "--papiergamma" => { gamma_given = true; s.paper_gamma = number(&mut args, "--papiergamma").clamp(1.0, 3.0) }
            "--gradatie" => { let t = args.next().unwrap_or_else(|| die("--gradatie mist een waarde")); let g = negconvert::parse_grade(&t).unwrap_or_else(|| die(&format!("onbekende gradatie '{t}'; kies uit: {}", negconvert::GRADES.iter().map(|g| g.1).collect::<Vec<_>>().join(", ")))); (s.grade, s.gamma_grade) = (g, g) }
            "--lokaalcontrast" => s.local_contrast = number(&mut args, "--lokaalcontrast").clamp(-100.0, 100.0),
            "--lokaalstraal" => s.local_radius = number(&mut args, "--lokaalstraal").clamp(0.1, 10.0),
            "--verscherpen" => s.sharpen = number(&mut args, "--verscherpen").clamp(0.0, 300.0),
            "--verscherpstraal" => s.sharpen_radius = number(&mut args, "--verscherpstraal").clamp(0.3, 5.0),
            "--verscherpdetail" => s.sharpen_detail = number(&mut args, "--verscherpdetail").clamp(0.0, 100.0),
            "--verscherpmasker" => s.sharpen_masking = number(&mut args, "--verscherpmasker").clamp(0.0, 100.0),
            "--haze" => s.haze = number(&mut args, "--haze").clamp(-100.0, 100.0),
            "--texture" => s.texture = number(&mut args, "--texture").clamp(-100.0, 100.0),
            "--clarity" => s.clarity = number(&mut args, "--clarity").clamp(-100.0, 100.0),
            "--korrelsparen" => s.grain_spare = number(&mut args, "--korrelsparen").clamp(0.0, 100.0),
            "--rand" => s.edge = number(&mut args, "--rand").clamp(0.0, 10.0),
            "--haren" => s.hair = Some(number(&mut args, "--haren").clamp(0.0, 100.0)),
            "--exposure" => s.exposure = number(&mut args, "--exposure"),
            "--brightness" => s.brightness = number(&mut args, "--brightness"),
            "--contrast" => s.contrast = number(&mut args, "--contrast"),
            "--lenscorrectie" => s.lens_on = true,
            "--kleurfout" => s.lens_ca = true,
            "--geenlens" => s.lens_on = false,
            "--geenkleurfout" => s.lens_ca = false,
            "--lens" => { s.lens_on = true; s.lens = Some(args.next().unwrap_or_else(|| die("--lens mist een naam"))) }
            "--border" => s.border = Some(number(&mut args, "--border")),
            "--presat" => s.presat = Some(number(&mut args, "--presat")),
            "--lights" => s.lights = number(&mut args, "--lights"),
            "--whites" => s.whites = number(&mut args, "--whites"),
            "--blacks" => s.blacks = number(&mut args, "--blacks"),
            "--glow" => s.glow = number(&mut args, "--glow"),
            "--fade" => s.fade = number(&mut args, "--fade"),
            "--softhighs" => s.soft_highs = number(&mut args, "--softhighs"),
            "--softlows" => s.soft_lows = number(&mut args, "--softlows"),
            "--whiteclip" => s.white_clip = number(&mut args, "--whiteclip"),
            "--blackclip" => s.black_clip = number(&mut args, "--blackclip"),
            "--temp" => s.temp = number(&mut args, "--temp"),
            "--tint" => s.tint = number(&mut args, "--tint"),
            "--saturation" => s.saturation = number(&mut args, "--saturation"),
            "--tone" => { let v = args.next().unwrap_or_else(|| die("--tone mist een naam")); if !negconvert::tone_names().contains(&v.as_str()) { die(&format!("onbekende tone '{v}'; kies uit: {}", negconvert::tone_names().join(", "))); } tone_given = true; s.tone = Some(v) }
            "--look" => { let v = args.next().unwrap_or_else(|| die("--look mist een naam")); if !negconvert::look_names().contains(&v.as_str()) { die(&format!("onbekend kleurmodel '{v}'; kies uit: {}", negconvert::look_names().join(", "))); } s.look = Some(v) }
            "--wb" => { let v = args.next().unwrap_or_else(|| die("--wb mist een naam")); if !negconvert::wb_names().contains(&v.as_str()) { die(&format!("onbekende witbalans '{v}'; kies uit: {}", negconvert::wb_names().join(", "))); } s.wb = v }
            "--preset" => s.preset = args.next().unwrap_or_else(|| die("--preset mist een naam")),
            "--out" => out_dir = Some(PathBuf::from(args.next().unwrap_or_else(|| die("--out mist een map")))),
            "-h" | "--help" => { println!("{USAGE}"); return; }
            x if x.starts_with("--") => die(&format!("onbekende optie {x}\n{USAGE}")),
            _ => inputs.push(PathBuf::from(a)),
        }
    }
    // the paper gamma belongs to Linear + Gamma: asking for one without a profile is asking for that one
    if gamma_given && !tone_given && s.gray { s.tone = Some("linear_gamma".into()); }
    if inputs.is_empty() { die(USAGE); }
    // folders expand to their DNG / ARW files
    let mut files = Vec::new();
    for i in &inputs {
        if i.is_dir() { files.extend(film_files(i)); } else { files.push(i.clone()); }
    }
    if files.is_empty() { die("geen DNG, ARW of RW2 gevonden"); }
    if let Some(f) = files.iter().find(|f| !is_negative_file(f)) { die(&format!("{}: alleen DNG, ARW en RW2 worden ondersteund", f.display())); }
    let many = files.len() > 1 || inputs.iter().any(|i| i.is_dir());
    let (mut done, mut skipped, mut failed) = (0, 0, 0);
    for (n, f) in files.iter().enumerate() {
        if many && !force && outputs_of(f, out_dir.as_deref(), &s).iter().any(|p| p.exists()) { eprintln!("[{}/{}] {} overgeslagen (bestand bestaat al)", n + 1, files.len(), f.display()); skipped += 1; continue; }
        if many { eprintln!("[{}/{}] {}", n + 1, files.len(), f.display()); }
        // with --instellingen each negative uses what was saved for it in the window (negconvert-instellingen.json)
        let own = if saved { f.parent().map(|d| negconvert::load_settings(if d.as_os_str().is_empty() { std::path::Path::new(".") } else { d })).and_then(|mut m| m.remove(f.file_name().and_then(|n| n.to_str()).unwrap_or(""))) } else { None };
        // the film base picked for the whole film in the window goes with the saved settings
        let mut own = own;
        if let (Some(o), Some(d)) = (own.as_mut(), f.parent()) {
            let info = negconvert::load_film_info(if d.as_os_str().is_empty() { std::path::Path::new(".") } else { d });
            if let Some(b) = info.film_base { o.film_base = Some(b); }
            if let Some(r) = negconvert::format_ratio(&info.formaat) { o.format_ratio = Some(r); }
        }
        // what is written is chosen on the command line (the window does not keep it per negative)
        if let Some(o) = own.as_mut() { (o.psd, o.tiff, o.tiff_packing, o.tiff_gray, o.dng) = (s.psd, s.tiff, s.tiff_packing, s.tiff_gray, s.dng); }
        if saved && own.is_none() { eprintln!("(geen bewaarde instellingen voor {}: standaardinstellingen en opties van de opdrachtregel)", f.display()); }
        match convert_file(f, out_dir.as_deref(), own.as_ref().unwrap_or(&s), force) {
            Ok((out, info)) => { eprintln!("{info}\nklaar: {}", out.display()); done += 1 }
            Err(e) => { eprintln!("negconvert: {e}"); failed += 1 }
        }
    }
    if many { eprintln!("klaar: {done} omgezet, {skipped} overgeslagen, {failed} mislukt"); }
    std::process::exit(if failed > 0 { 1 } else { 0 });
}
