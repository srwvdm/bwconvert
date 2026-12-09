// usage: psdhide IN.psd OUT.psd LAYERINDEX : the same file with that layer hidden
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    let mut f = craft_psd::file::PsdFile::from_bytes(&bytes).unwrap();
    let i: usize = a[3].parse().unwrap();
    f.layers_mut()[i].flags.set_hidden(true);
    std::fs::write(&a[2], f.to_bytes().unwrap()).unwrap();
}
