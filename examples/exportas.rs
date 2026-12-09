// Converts one negative with the settings saved for it in the window, changed as the options say, to a TIFF.
// Usage: exportas <negative.dng> <map voor de TIFF> [--kleur|--grijs] [--tiffgrijs] [--geen|--lzw|--zip] [--blackclip X] [--whiteclip X]
use negconvert::{Settings, TiffPacking, convert_file, load_settings};

fn main() {
    let mut args = std::env::args().skip(1);
    let input = std::path::PathBuf::from(args.next().expect("give a negative"));
    let out = std::path::PathBuf::from(args.next().expect("give a folder for the TIFF"));
    let dir = input.parent().expect("folder").to_path_buf();
    let name = input.file_name().and_then(|n| n.to_str()).expect("name").to_string();
    let mut s: Settings = load_settings(&dir).remove(&name).unwrap_or_else(|| { eprintln!("(geen bewaarde instellingen: standaard)"); Settings::default() });
    (s.psd, s.tiff, s.tiff_packing) = (false, true, TiffPacking::Zip);
    let mut args = args.peekable();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--blackclip" => s.black_clip = args.next().and_then(|v| v.parse().ok()).expect("--blackclip mist een getal"),
            "--whiteclip" => s.white_clip = args.next().and_then(|v| v.parse().ok()).expect("--whiteclip mist een getal"),
            "--kleur" => s.gray = false,
            "--tiffgrijs" => s.tiff_gray = true,
            "--grijs" => s.gray = true,
            "--lzw" => s.tiff_packing = TiffPacking::Lzw,
            "--zip" => s.tiff_packing = TiffPacking::Zip,
            "--geen" => s.tiff_packing = TiffPacking::Geen,
            x => panic!("onbekende optie {x}"),
        }
    }
    eprintln!("{name}: {} , compressie {}, dust {:?}, haren {:?}, plekjes {}", if s.gray { "grijs" } else { "kleur" }, s.tiff_packing.label(), s.dust, s.hair, s.spots.len());
    match convert_file(&input, Some(&out), &s, true) {
        Ok((path, info)) => eprintln!("{info}\nklaar: {}", path.display()),
        Err(e) => { eprintln!("mislukt: {e}"); std::process::exit(1) }
    }
}
