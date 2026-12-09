use std::io::Read;
fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let t = std::time::Instant::now();
    let (w, h, g) = negconvert::thumbnail(&path, 260).unwrap();
    println!("huidig (heel bestand + verkleind decoderen): {:?}  {w}x{h}", t.elapsed());
    let mut f = vec![b'P', b'5', b'\n']; f.extend(format!("{w} {h}\n255\n").bytes()); f.extend(&g);
    std::fs::write("/tmp/claude-1000/-home-sven-Claude-Craft/9f352fd5-a8f8-40da-b283-4db2f4ccd8d4/scratchpad/cur.pgm", f).unwrap();

    let t = std::time::Instant::now();
    let mut buf = Vec::new();
    std::fs::File::open(&path).unwrap().take(32 << 20).read_to_end(&mut buf).unwrap();
    let t_read = t.elapsed();
    let jpeg = lightcraft_raw::embedded_preview(&buf);
    println!("lezen 32 MB: {:?}; voorbeeld gevonden: {:?}", t_read, jpeg.as_ref().map(|j| j.len()));
    let Some(jpeg) = jpeg else { return };
    let t = std::time::Instant::now();
    let mut d = zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&jpeg));
    let px = d.decode().unwrap();
    let info = d.info().unwrap();
    println!("jpeg decoderen: {:?} {}x{}", t.elapsed(), info.width, info.height);
    let t = std::time::Instant::now();
    let (sw, sh, small) = negconvert::shrink_rgb(info.width as usize, info.height as usize, &px, 260);
    println!("verkleinen: {:?} {sw}x{sh}", t.elapsed());
    let mut f = vec![b'P', b'6', b'\n']; f.extend(format!("{sw} {sh}\n255\n").bytes()); f.extend(&small);
    std::fs::write("/tmp/claude-1000/-home-sven-Claude-Craft/9f352fd5-a8f8-40da-b283-4db2f4ccd8d4/scratchpad/emb.ppm", f).unwrap();
}
