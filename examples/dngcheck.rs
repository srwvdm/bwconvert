use lightcraft_film::color::srgb_encode;
// usage: dngcheck POSITIEF.dng PLAT.tif : reads the DNG with LightCraft's own raw reader, develops it, and compares it with the flat
// TIFF of the same export (display values): the largest and the mean difference in 16-bit steps, and the DNG's tags.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dng, tif) = (&args[0], &args[1]);
    let raw = lightcraft_raw::decode(&std::fs::read(dng).expect("dng")).expect("LightCraft opens the DNG");
    println!("{}x{} cpp {} cfa {:?} bits {} black {:?} white {:?}", raw.width, raw.height, raw.cpp, raw.cfa.is_some(), raw.bits, raw.black, raw.white);
    println!("make {:?} model {:?} lens {:?} software {:?}", raw.metadata.make, raw.metadata.model, raw.metadata.lens_model, raw.metadata.software);
    println!("as shot neutral {:?} illuminant {:?}", raw.color.as_shot_neutral, raw.color.illuminant);
    let dev = raw.develop(lightcraft_raw::Method::Bilinear).expect("developed");
    let t = lightcraft_codecs::decode(&std::fs::read(tif).expect("tif"), lightcraft_codecs::DecodeOptions::default()).expect("tif decoded");
    assert_eq!((t.image.width, t.image.height), (dev.width, dev.height));
    // the TIFF reader hands out linear light (it decodes the display values), as the DNG does: compare in display values again
    for (label, encode) in [("both read as they come", false), ("both encoded to display values", true)] {
        let (mut max, mut sum, mut n) = (0f64, 0f64, 0f64);
        for (a, b) in dev.data.iter().zip(&t.image.data) {
            for k in 0..3 {
                let (x, y) = if encode { (srgb_encode(a[k].clamp(0.0, 1.0)), srgb_encode(b[k].clamp(0.0, 1.0))) } else { (a[k], b[k]) };
                let d = ((x - y).abs() * 65535.0) as f64;
                max = max.max(d); sum += d; n += 1.0;
            }
        }
        println!("against the TIFF, {label}: largest difference {max:.0}, mean {:.2} (16-bit steps)", sum / n);
    }
    println!("first pixels: dng {:?} tif {:?}", &dev.data[1000..1003], &t.image.data[1000..1003]);
}
