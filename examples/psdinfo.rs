fn main() {
    let path = std::env::args().nth(1).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let f = craft_psd::file::PsdFile::from_bytes(&bytes).unwrap();
    println!("{} bytes; {}x{}; {} lagen", bytes.len(), f.header.width, f.header.height, f.layers().len());
    println!("  diepte {} kleurmodus {:?}", f.header.depth, f.header.color_mode);
    for l in f.layers() {
        let mask = match &l.mask { craft_psd::layer::MaskData::Mask(m) => format!("{:?}", m), _ => "geen".to_string() };
        println!("  {:<44} {}x{} bij ({},{}) dekking {} zichtbaar-verborgen {:?} masker: {}", l.name(), l.rect.right - l.rect.left, l.rect.bottom - l.rect.top, l.rect.left, l.rect.top, l.opacity, l.flags, mask.chars().take(220).collect::<String>());
    }
}
