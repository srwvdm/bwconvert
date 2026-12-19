//! BWConvert (formerly negconvert): black-and-white pictures from scanned negatives and from digital camera raws.
use negconvert::{Settings, convert_file, film_files, is_negative_file, outputs_of};
use std::path::PathBuf;

const USAGE: &str = "bwconvert BESTAND|MAP... [--noflip] [--rotate90|180|270] [--right] [--exposure X] [--brightness X] [--contrast X] [--darks X] [--dust N] [--haren N] [--rand N] [--papiergamma X] [--gradatie G] [--vlak] [--instellingen] [--digitaal] [--out MAP] [--force]
  Meerdere bestanden (bijv. ./*.dng) of een map (alle raw-bestanden erin: DNG, ARW, RW2, NEF, RAF, CR2, CRW, PEF) kan ook; bestaande PSD's worden dan overgeslagen.
  Zet een gescand negatief om naar een positief en schrijft MAP/<naam>.psd (standaard: psd/ naast het bestand).
  Een kader met filmrand wordt zelf gevonden, rechtgezet en uitgesneden; een heel vel (4x5) wordt als geheel omgezet.
  Het beeld wordt standaard horizontaal gespiegeld.
  --noflip     niet spiegelen          --rotate90/180/270  rechtsom draaien (voor het spiegelen)
  --right      rechter negatief van een strook met twee negatieven (het complete)
  --digitaal   het zijn digitale foto's en geen negatieven (een map die in het venster op Digitaal staat heeft dit niet nodig), met:
    --ontwikkeling N  zachter (-) of harder (+) ontwikkeld, -100..100   --grijs-uit oog|pan|rood|groen|blauw  waar het grijs uit komt (rood, groen, blauw: alleen die pixels van de sensor)
    --witbalans camera|daglicht|bewolkt|schaduw|gloeilamp|tl|KELVIN[,TINT]   --filter geel|oranje|rood|groen|blauw|TINT,STERKTE[,LUMINANTIE]  kleurfilter (tint in graden, 0 = rood; sterkte 0..100; luminantie maakt die kleur lichter of donkerder, -100..100)
    --kleuren R,O,G,G,A,B,P,M  rood, oranje, geel, groen, aqua, blauw, paars en magenta lichter (+) of donkerder (-), elk -100..100
  --instellingen  gebruik per negatief de instellingen die in het venster zijn bewaard (negconvert-instellingen.json)
  --gradatie G  zwart-wit harder of zachter: 00, 0, 0.5 ... 5 (standaard 2). Bij Multigrade (de standaard) de gradatie van het papier, bij --tone linear_gamma rond het midden van het beeld
  --tone NAAM  tooncurve (standaard multigrade; ook lab_standard, lab_soft, lab_hard, cinematic, linear, linear_gamma, ...); --papiergamma zonder --tone kiest linear_gamma
  --lenscorrectie  fouten van de scanlens (vervorming, vignettering) verwijderen, lens uit het bestand (standaard aan)   --lens NAAM  een andere lens
  --kleurfout  kleurzomen van de scanlens verwijderen (standaard aan)
  --lichtveld NAAM  de ongelijkmatigheid van het licht (en de vignettering) corrigeren met een bewaard lichtveld (zie hieronder); met --instellingen het lichtveld dat in het venster voor de film is gekozen   --geenlichtveld  uit
  --geenlens / --geenkleurfout  deze correcties uitzetten
  scancontrole BESTAND|MAP...  [--filmbasis R,G,B] [--lichtveld NAAM]: is het negatief goed belicht gescand? Zegt hoe licht de filmbasis is, of er vol is in het beeld, en hoeveel stops langer of korter (en hoeveel minder ruis dat geeft); en of de scan scherp is (hoe breed de randen zijn, over het beeld en op de scherpste plekken: tot 1,8 pixels op de scherpste plekken of tot 2,3 pixels over het beeld is scherp)
  --papierzacht X  zachte aanloop van het papier in de lichten, 0..1 (standaard 0 = de symmetrische curve van voorheen); de gradatie blijft, de middentoon verschuift een beetje (met zwart en wit vast wordt hij iets lichter)
  --trapezium  met een lichtveld (--lichtveld) ook het trapezium rechtzetten dat de randen van het venster in de opname van het licht laten zien (camera niet haaks op de houder); standaard uit; --geentrapezium zet het uit
  --geenmono   de kanalen van de scan NIET gelijktrekken (standaard wel, voor zwart-wit film: dan is het beeld ook in kleur zuiver neutraal en rustiger); --mono zet het weer aan, voor kleurenfilm uitzetten
  --border PROCENT  rand die niet meetelt bij het meten (standaard 3)   --presat 1..5  verzadiging voor de curve
  --filmbasis R,G,B  de blanke film (filmbasis, de zwartpunt) met de hand, lineaire scanwaarden; met --instellingen gebruikt het de filmbasis die in het venster voor de film is gekozen
  --formaat NAAM  het filmformaat (135, 6x4,5, 6x6, 6x7, 6x9, 4x5): een kader dat een paar procent afwijkt krijgt de vorm; met --instellingen het formaat uit het tabblad Film
  --salgado N  schaduwen en middentonen zo donker als in Salgado's Amazônia, de lichten blijven staan, 0..100 (standaard 0 = uit)
  --mccullin N  het hele beeld veel donkerder, zoals in Don McCullins The Landscape (donkerder dan Salgado, de kleine lichten blijven helder), 0..100 (standaard 0 = uit)
  --adams N  de afdruk van Ansel Adams: zachte S-curve, schaduwen open, grote lichte vlakken vastgehouden, lucht en randen ingebrand, meer lokaal contrast, 0..100 (standaard 0 = uit)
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
  --force      bestaand bestand overschrijven

bwconvert contactvel MAP|BESTANDEN...  [--a4|--a3] [--kolommen N] [--zonder-namen] [--out BESTAND.pdf]
  een vel om te printen met alle foto's klein naast elkaar, elk met de instellingen die in het venster zijn bewaard (PDF, 300 dpi, standaard A4 met 6 naast elkaar, in de map contactvel/)

bwconvert lichtveld ...   een lichtveld (flatfield) maken van een opname van het licht alleen (de filmhouder zonder film), en het lichtafval meten:
  lichtveld maak FOTO [--naam NAAM] [--film MAP] [--glad PROCENT] [--kaart UIT.jpg]   maakt van een nieuwe opname (DNG, ARW of RW2) een lichtveld, bewaart het onder NAAM (standaard de bestandsnaam) en toont de meting
  lichtveld meet FOTO [--glad PROCENT] [--kaart UIT.jpg]                  alleen meten: hoeveel het licht afvalt, de vervorming en de stand van de camera, zonder te bewaren
  lichtveld lijst [--film MAP]                                          de bewaarde lichtvelden (die bij de film in MAP/lichtveld en die van deze gebruiker)
  lichtveld toon NAAM [--kaart UIT.jpg]                                 de meting van een bewaard lichtveld (met --kaart een plaatje: blauw = donkerder dan het midden, rood = lichter)
  lichtveld controleer NAAM BESTAND|MAP...                              is het trapezium van het venster de camera of de houder? Meet de randen van het filmbeeld op een scan en zegt wat --trapezium ermee doet; zegt ook of het lichtveld bij de plaats van de houder op de scan past
  lichtveld wis NAAM [--film MAP]                                       een lichtveld wissen
  Een lichtveld hoort bij een film, want de houder staat bij elke film anders: met --film MAP wordt het bewaard in MAP/lichtveld, bij de negatieven, en reist mee als de map wordt gekopieerd; een kopie komt ook in ~/.config/negconvert/lichtveld. Bij het omzetten wordt het veld eerst in de map van het negatief gezocht, dan in ~/.config.
  Elke nieuwe opname kan een nieuw lichtveld worden (ander licht, andere lens of diafragma, andere dag). --glad is hoe ver de opname wordt gladgemaakt (standaard 1,5 % van de lange zijde).";

fn die(msg: &str) -> ! { eprintln!("bwconvert: {msg}"); std::process::exit(1) }


fn number(args: &mut impl Iterator<Item = String>, name: &str) -> f32 {
    args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| die(&format!("{name} mist een getal")))
}

/// `bwconvert lichtveld ...`: light fields (flat fields) made from a recording of the light, and the measurement of its falloff.
fn lichtveld(args: Vec<String>) {
    use negconvert::flatfield;
    let mut it = args.into_iter();
    let Some(cmd) = it.next() else { die("lichtveld: maak, meet, lijst, toon, controleer of wis (zie --help)") };
    let (mut files, mut name, mut smooth, mut map, mut film) = (Vec::<String>::new(), None::<String>, flatfield::SMOOTH_DEFAULT, None::<PathBuf>, None::<PathBuf>);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--naam" => name = Some(it.next().unwrap_or_else(|| die("--naam mist een naam"))),
            "--glad" => smooth = it.next().and_then(|v| v.replace(',', ".").parse().ok()).unwrap_or_else(|| die("--glad mist een getal (procent van de lange zijde)")),
            "--kaart" => map = Some(PathBuf::from(it.next().unwrap_or_else(|| die("--kaart mist een bestandsnaam")))),
            "--film" => film = Some(PathBuf::from(it.next().unwrap_or_else(|| die("--film mist een map (de map met de negatieven van de film)")))),
            x if x.starts_with("--") => die(&format!("lichtveld: onbekende optie {x}")),
            _ => files.push(a),
        }
    }
    if let Some(f) = film.as_deref() { flatfield::set_film_dir(Some(f)); }
    let one = |what: &str| files.first().cloned().unwrap_or_else(|| die(&format!("lichtveld {what}: geef een {}", if what == "maak" || what == "meet" { "foto (DNG, ARW of RW2) van het licht" } else { "naam" })));
    let show = |f: &flatfield::LightField, map: &Option<PathBuf>| {
        println!("{}\n{}", f.info.title(), f.info.measure.report());
        if let Some(m) = map { match flatfield::write_map(f, m, 0.4, 4) { Ok(()) => eprintln!("kaart geschreven: {} (blauw = donkerder dan het midden, rood = lichter, tot 0,4 stop)", m.display()), Err(e) => die(&e) } }
    };
    match cmd.as_str() {
        "maak" | "meet" => {
            let file = one(&cmd);
            let path = PathBuf::from(&file);
            if !is_negative_file(&path) { die(&format!("{file}: alleen camera-raw wordt ondersteund (DNG, ARW, RW2, NEF, RAF, CR2, CRW, PEF)")); }
            eprintln!("opname lezen en meten…");
            let field = flatfield::make_from_file(&path, name.as_deref().unwrap_or(""), smooth).unwrap_or_else(|e| die(&e));
            show(&field, &map);
            if cmd == "maak" {
                let saved = flatfield::save(&field).unwrap_or_else(|e| die(&e));
                eprintln!("lichtveld '{}' bewaard in {}\ngebruik: bwconvert --lichtveld \"{}\" ...   (of kies het in het venster, tabblad Kader)", field.info.name, saved.display(), field.info.name);
                if film.is_none() { eprintln!("let op: dit lichtveld hoort bij niets en staat alleen bij deze gebruiker; maak het met --film MAP (de map met de negatieven) om het bij de film te bewaren"); }
            }
        }
        "lijst" => {
            let names = flatfield::names();
            if names.is_empty() { println!("(geen lichtvelden; maak er een met: bwconvert lichtveld maak FOTO)"); }
            for n in names { match flatfield::load(&n) { Ok(f) => println!("{}  [{}, afval {:.2} stop]", f.info.title(), f.info.measure.verdict(), f.info.measure.worst()), Err(e) => println!("{n}: {e}") } }
        }
        "toon" => { let f = flatfield::load(&one(&cmd)).unwrap_or_else(|e| die(&e)); show(&f, &map); }
        "controleer" => {
            // NAAM BESTAND|MAP...: is het trapezium van het venster de camera of de houder? Zegt wat rechtzetten met de rand van het filmbeeld doet.
            let name = one(&cmd);
            let mut paths: Vec<PathBuf> = Vec::new();
            for a in files.iter().skip(1) { let p = PathBuf::from(a); if p.is_dir() { paths.extend(film_files(&p).into_iter().take(8)); } else { paths.push(p); } }
            if paths.is_empty() { die("lichtveld controleer: geef na de naam een negatief (DNG, ARW of RW2) of een map"); }
            // the field is looked for with the film: the folder of the (first) negative
            if film.is_none() { flatfield::set_film_dir(paths[0].parent()); }
            let field = flatfield::load(&name).unwrap_or_else(|e| die(&e));
            let s = Settings { flat: Some(name.clone()), keystone: false, ..Settings::default() };
            let (mut helps, mut harms, mut equal, mut none) = (0, 0, 0, 0);
            for p in &paths {
                let label = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                eprintln!("{label} lezen…");
                let result = negconvert::load_with(p, &s).and_then(|scan| { let cut = negconvert::cutout(&scan, &s)?; Ok((negconvert::framecheck::check_with(&cut, (scan.w, scan.h), &field, false), scan.flat_fit)) });
                match result {
                    Ok((Some(c), fit)) => {
                        match c.effect() { negconvert::framecheck::Effect::Helps => helps += 1, negconvert::framecheck::Effect::Harms => harms += 1, negconvert::framecheck::Effect::NoDifference => equal += 1 }
                        println!("{label}: {}", c.text());
                        if let Some(f) = fit { println!("    {}", f.warning().unwrap_or_else(|| f.fine())); }
                    }
                    Ok((None, fit)) => {
                        none += 1;
                        println!("{label}: trapezium niet te meten (geen filmrand om het beeld, het lichtveld heeft geen venster of de randen daarvan lopen evenwijdig)");
                        if let Some(f) = fit { println!("    {}", f.warning().unwrap_or_else(|| f.fine())); }
                    }
                    Err(e) => { none += 1; println!("{label}: {e}"); }
                }
            }
            if paths.len() > 1 { println!("{} negatieven: rechtzetten helpt bij {helps}, maakt het slechter bij {harms}, geen verschil bij {equal}, niet te meten bij {none}", paths.len()); }
        }
        "wis" => { let n = one(&cmd); flatfield::delete(&n).unwrap_or_else(|e| die(&e)); eprintln!("lichtveld '{n}' gewist"); }
        other => die(&format!("lichtveld {other}: onbekend; kies maak, meet, lijst, toon, controleer of wis")),
    }
}

/// `negconvert scancontrole BESTAND|MAP... [--filmbasis R,G,B] [--lichtveld NAAM]`: is het negatief goed belicht gescand?
fn scancontrole(args: Vec<String>) {
    let mut s = Settings::default();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--lichtveld" => s.flat = Some(it.next().unwrap_or_else(|| die("--lichtveld mist een naam"))),
            "--filmbasis" => { let v: Vec<f32> = it.next().unwrap_or_else(|| die("--filmbasis mist waarden")).split(',').filter_map(|t| t.trim().replace(',', ".").parse().ok()).collect(); if v.len() != 3 || v.iter().any(|x| !(*x > 0.0)) { die("--filmbasis: geef drie getallen, R,G,B (lineair)") } s.film_base = Some([v[0], v[1], v[2]]) }
            x if x.starts_with("--") => die(&format!("scancontrole: onbekende optie {x}")),
            _ => { let p = PathBuf::from(&a); if p.is_dir() { files.extend(film_files(&p)); } else { files.push(p); } }
        }
    }
    if files.is_empty() { die("scancontrole: geef een negatief (DNG, ARW of RW2) of een map"); }
    let (mut worst, mut soft) = (0usize, 0usize);
    for f in &files {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
        match negconvert::scancheck::check_file_and_focus(f, &s) {
            Ok((c, focus)) => {
                if c.verdict() != negconvert::scancheck::Verdict::Good { worst += 1; }
                println!("{name}: {}\n    {}", c.summary(), c.advice());
                match focus {
                    Some(k) => { if k.verdict() != negconvert::focus::Verdict::Sharp { soft += 1; } println!("    {}\n    {}", k.summary(), k.advice()); }
                    None => println!("    {}", negconvert::tr!("Scherpte: niet te beoordelen (te weinig scherpe randen in het beeld).", "Sharpness: can not be judged (too few sharp edges in the picture).")),
                }
            }
            Err(e) => println!("{name}: {e}"),
        }
    }
    if files.len() > 1 { println!("{} van {} negatieven vragen om een andere belichting, {} zijn niet (zeker) scherp", worst, files.len(), soft); }
}

/// `bwconvert contactvel MAP`: the negatives or photos of a folder, converted with their saved settings, side by side on a PDF to print.
fn contactvel(args: Vec<String>) {
    use negconvert::contactvel as cv;
    let mut it = args.into_iter();
    let (mut o, mut inputs, mut out) = (cv::SheetOptions::default(), Vec::<PathBuf>::new(), None::<PathBuf>);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--a4" => o.paper = cv::SheetPaper::A4,
            "--a3" => o.paper = cv::SheetPaper::A3,
            "--kolommen" => o.columns = it.next().and_then(|v| v.parse().ok()).filter(|n| (2..=12).contains(n)).unwrap_or_else(|| die("--kolommen: een getal van 2 tot 12")),
            "--zonder-namen" => o.names = false,
            "--out" => out = Some(PathBuf::from(it.next().unwrap_or_else(|| die("--out mist een bestandsnaam")))),
            x if x.starts_with("--") => die(&format!("contactvel: onbekende optie {x}")),
            _ => inputs.push(PathBuf::from(a)),
        }
    }
    let Some(first) = inputs.first().cloned() else { die("contactvel: geef een map (of de foto's die erop moeten)") };
    let dir = if first.is_dir() { first } else { first.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from(".")) };
    let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
    let mut files = Vec::new();
    for i in &inputs { if i.is_dir() { files.extend(film_files(i)); } else { files.push(i.clone()); } }
    if files.is_empty() { die("geen camera-raws gevonden (DNG, ARW, RW2, NEF, RAF, CR2, CRW, PEF)"); }
    let items: Vec<_> = files.into_iter().map(|f| { let s = cv::settings_for(&f); (f, s) }).collect();
    let out = out.unwrap_or_else(|| cv::sheet_path(&dir, o.paper));
    match cv::make(&dir, &items, &o, &out, &std::sync::atomic::AtomicBool::new(false), &|done, total| eprintln!("[{done}/{total}]")) {
        Ok(errors) => { for e in &errors { eprintln!("bwconvert: {e}"); } eprintln!("klaar: {}", out.display()); }
        Err(e) => die(&e),
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("contactvel") { contactvel(std::env::args().skip(2).collect()); return; }
    if std::env::args().nth(1).as_deref() == Some("lichtveld") { lichtveld(std::env::args().skip(2).collect()); return; }
    if std::env::args().nth(1).as_deref() == Some("scancontrole") { scancontrole(std::env::args().skip(2).collect()); return; }
    let mut args = std::env::args().skip(1);
    let (mut inputs, mut out_dir, mut force, mut saved) = (Vec::<PathBuf>::new(), None::<PathBuf>, false, false);
    let mut s = Settings::default();
    let (mut tone_given, mut gamma_given, mut digital_given) = (false, false, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--digitaal" => digital_given = true,
            "--ontwikkeling" => s.develop = number(&mut args, "--ontwikkeling").clamp(-100.0, 100.0),
            "--witbalans" => {
                use negconvert::WhiteBalance as W;
                let v = args.next().unwrap_or_else(|| die("--witbalans mist een waarde"));
                s.wb_mode = match v.as_str() {
                    "camera" => W::Camera, "daglicht" => W::Daylight, "bewolkt" => W::Cloudy, "schaduw" => W::Shade, "gloeilamp" => W::Tungsten, "tl" => W::Fluorescent,
                    other => {
                        let mut it = other.split(',').map(|x| x.trim().parse::<f32>().ok());
                        match (it.next().flatten(), it.next()) {
                            (Some(k), None) => { s.wb_kelvin = k; W::Custom }
                            (Some(k), Some(Some(t))) => { (s.wb_kelvin, s.wb_tint) = (k, t); W::Custom }
                            _ => die("--witbalans: camera, daglicht, bewolkt, schaduw, gloeilamp, tl, of KELVIN[,TINT]"),
                        }
                    }
                };
            }
            "--grijs-uit" => {
                use negconvert::GreyFrom as G;
                s.grey_from = match args.next().as_deref() { Some("oog") => G::Eye, Some("pan") => G::Pan, Some("rood") => G::Red, Some("groen") => G::Green, Some("blauw") => G::Blue, _ => die("--grijs-uit: oog, pan, rood, groen of blauw") };
            }
            "--filter" => {
                let v = args.next().unwrap_or_else(|| die("--filter mist een kleur, bijvoorbeeld rood"));
                let named = [("geel", 58.0), ("oranje", 30.0), ("rood", 0.0), ("groen", 120.0), ("blauw", 225.0)].iter().find(|(n, _)| *n == v).map(|(_, hue)| vec![*hue, 100.0]);
                let n = named.unwrap_or_else(|| v.split(',').map(|x| x.trim().parse::<f32>().unwrap_or(f32::NAN)).collect());
                if !(2..=3).contains(&n.len()) || n.iter().any(|x| !x.is_finite()) { die("--filter: geel, oranje, rood, groen, blauw, of TINT,STERKTE[,LUMINANTIE] (bijvoorbeeld 30,70)"); }
                (s.filter_hue, s.filter_strength, s.filter_light) = (n[0].rem_euclid(360.0), n[1].clamp(0.0, 100.0), n.get(2).copied().unwrap_or(0.0).clamp(-100.0, 100.0));
            }
            "--kleuren" => {
                let v = args.next().unwrap_or_else(|| die("--kleuren mist acht getallen"));
                let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                if n.len() != 8 { die("--kleuren: acht getallen van -100 tot 100: rood, oranje, geel, groen, aqua, blauw, paars, magenta"); }
                s.mix = std::array::from_fn(|i| n[i].clamp(-100.0, 100.0));
            }
            "--noflip" => s.flip = false, "--rotate90" => s.rot = 1, "--rotate180" => s.rot = 2, "--rotate270" => s.rot = 3,
            "--gray" => s.gray = true, "--color" => die("kleuruitvoer is eruit: dit programma maakt zwart-wit (voor kleur is er NegPy)"), "--right" => s.right = true, "--force" => force = true, "--instellingen" => saved = true,
            "--darks" => s.darks = number(&mut args, "--darks"),
            "--salgado" => s.salgado = number(&mut args, "--salgado").clamp(0.0, 100.0),
            "--mccullin" => s.mccullin = number(&mut args, "--mccullin").clamp(0.0, 100.0),
            "--adams" => s.adams = number(&mut args, "--adams").clamp(0.0, 100.0),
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
            "--papierzacht" => s.paper_soft = number(&mut args, "--papierzacht").clamp(0.0, 1.0),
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
            "--lichtveld" => s.flat = Some(args.next().unwrap_or_else(|| die("--lichtveld mist een naam"))),
            "--geenlichtveld" => s.flat = None,
            "--mono" => s.mono = true, "--geenmono" => s.mono = false,
            "--trapezium" => s.keystone = true, "--geentrapezium" => s.keystone = false,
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
    if files.is_empty() { die("geen camera-raws gevonden (DNG, ARW, RW2, NEF, RAF, CR2, CRW, PEF)"); }
    if let Some(f) = files.iter().find(|f| !is_negative_file(f)) { die(&format!("{}: alleen camera-raw wordt ondersteund (DNG, ARW, RW2, NEF, RAF, CR2, CRW, PEF)", f.display())); }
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
        // a light field is looked for with the film first: in the folder of the negative
        negconvert::flatfield::set_film_dir(f.parent());
        let mut used = own.unwrap_or_else(|| s.clone());
        // a folder of digital photos says so itself (chosen in the window); --digitaal says it for any file
        let dir = f.parent().map(|d| if d.as_os_str().is_empty() { std::path::Path::new(".") } else { d });
        if digital_given || dir.is_some_and(|d| negconvert::load_film_info(d).digitaal) {
            (used.digital, used.mono, used.film_base, used.format_ratio) = (true, false, None, None);
            if !saved { (used.flip, used.edge) = (false, 0.0); }
        }
        match convert_file(f, out_dir.as_deref(), &used, force) {
            Ok((out, info)) => { eprintln!("{info}\nklaar: {}", out.display()); done += 1 }
            Err(e) => { eprintln!("bwconvert: {e}"); failed += 1 }
        }
    }
    if many { eprintln!("klaar: {done} omgezet, {skipped} overgeslagen, {failed} mislukt"); }
    std::process::exit(if failed > 0 { 1 } else { 0 });
}
