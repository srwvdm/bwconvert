//! A flat 16-bit TIFF with ZIP (Adobe Deflate) compression, written with the strips compressed on all cores at once.
//!
//! The TIFF writer of the codec library compresses strip after strip on one core: for a picture of 37 megapixels that was 6 of the
//! 15 seconds an export took. A strip of a TIFF stands on its own (its own zlib stream, its own start of the predictor), so they can be
//! made in any order, on any core, and put behind one another afterwards. What is written is plain classic TIFF, little-endian,
//! 16 bits per sample, grey or RGB, with the horizontal predictor and the ICC profile; no resolution, nothing else.
use std::io::Write;
use std::path::Path;

/// About how many bytes of a strip, before it is compressed. A strip has to be long enough to compress well (the window of Deflate is
/// 32 kB, and a strip starts afresh) and short enough that every core has strips to make: 256 kB loses nothing worth speaking of
/// and gives some hundreds of strips for a large picture.
pub const STRIP_BYTES: usize = 256 * 1024;

/// The deflate level (6 is what the library's own writer uses, "balanced").
const LEVEL: u8 = 6;

/// A picture to write: `row(y, out)` has to fill `out` with the samples of row `y`, pixel after pixel, `channels` per pixel.
pub struct Flat<'a> {
    pub w: usize,
    pub h: usize,
    pub channels: usize,
    pub row: &'a (dyn Fn(usize, &mut Vec<u16>) + Sync),
    pub icc: &'a [u8],
}

/// One strip: rows `y0..y1` with the predictor applied, compressed.
fn strip(img: &Flat, y0: usize, y1: usize) -> Vec<u8> {
    let (w, c) = (img.w, img.channels);
    let mut samples: Vec<u16> = Vec::with_capacity(w * c);
    let mut bytes: Vec<u8> = Vec::with_capacity((y1 - y0) * w * c * 2);
    for y in y0..y1 {
        samples.clear();
        (img.row)(y, &mut samples);
        debug_assert_eq!(samples.len(), w * c);
        // horizontal predictor: every sample minus the same channel of the pixel before it, wrapping (from the end, so that what is
        // subtracted is still what the picture holds)
        for i in (c..samples.len()).rev() { samples[i] = samples[i].wrapping_sub(samples[i - c]); }
        for v in &samples { bytes.extend_from_slice(&v.to_le_bytes()); }
    }
    miniz_oxide::deflate::compress_to_vec_zlib(&bytes, LEVEL)
}

/// Writes `img` as a TIFF to `path`, strips of about `strip_bytes`. `Ok(false)` when the file would not fit a classic TIFF (4 GiB; it
/// is then not written at all, and the caller has to do it some other way); the size of the picture is checked before anything is made.
pub fn write_zip(path: &Path, img: &Flat, strip_bytes: usize) -> Result<bool, String> {
    let (w, h, c) = (img.w, img.h, img.channels);
    if w == 0 || h == 0 || !(c == 1 || c == 3) || u32::try_from(w).is_err() || u32::try_from(h).is_err() { return Err("a TIFF of this size and kind cannot be written".into()); }
    // Deflate can make data a little bigger than it was (about 0.03 % at worst), and there are the tags
    let raw = (w as u128) * (h as u128) * (c as u128) * 2;
    if raw + raw / 100 + img.icc.len() as u128 + 64 * 1024 > 0xFFFF_0000 { return Ok(false); }

    let rows_per_strip = (strip_bytes / (w * c * 2)).clamp(1, h);
    let n = h.div_ceil(rows_per_strip);
    let threads = std::thread::available_parallelism().map(|t| t.get()).unwrap_or(4).min(n);
    let next = std::sync::atomic::AtomicUsize::new(0);
    // every thread takes the next strip that no one has taken, until there are none
    let mut strips: Vec<Vec<u8>> = vec![Vec::new(); n];
    let made: Vec<Vec<(usize, Vec<u8>)>> = std::thread::scope(|sc| {
        let workers: Vec<_> = (0..threads).map(|_| sc.spawn(|| {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= n { break; }
                mine.push((i, strip(img, i * rows_per_strip, ((i + 1) * rows_per_strip).min(h))));
            }
            mine
        })).collect();
        workers.into_iter().map(|t| t.join().expect("strip thread")).collect()
    });
    for (i, s) in made.into_iter().flatten() { strips[i] = s; }

    // the layout: header, ICC profile, bits per sample, the two lists of strips, the strips, the directory
    let even = |v: usize| v + (v & 1);
    let mut at = 8usize;
    let icc_at = at;
    at += even(img.icc.len());
    let bits_at = at;
    if c == 3 { at += 6; }
    let (offsets_at, counts_at) = (at, at + 4 * n);
    if n > 1 { at += 8 * n; }
    let mut starts = Vec::with_capacity(n);
    for s in &strips { starts.push(at); at += even(s.len()); }
    let ifd_at = at;
    if u32::try_from(ifd_at + 2 + 12 * 12 + 4).is_err() { return Ok(false); }

    let mut ifd: Vec<u8> = Vec::new();
    let mut entry = |tag: u16, kind: u16, count: u32, value: [u8; 4]| {
        ifd.extend_from_slice(&tag.to_le_bytes());
        ifd.extend_from_slice(&kind.to_le_bytes());
        ifd.extend_from_slice(&count.to_le_bytes());
        ifd.extend_from_slice(&value);
    };
    let short = |v: u16| { let b = v.to_le_bytes(); [b[0], b[1], 0, 0] };
    let long = |v: usize| (v as u32).to_le_bytes();
    // (the tags have to be in order)
    entry(256, 4, 1, long(w));
    entry(257, 4, 1, long(h));
    entry(258, 3, c as u32, if c == 3 { long(bits_at) } else { short(16) });
    entry(259, 3, 1, short(8));
    entry(262, 3, 1, short(if c == 3 { 2 } else { 1 }));
    entry(273, 4, n as u32, if n > 1 { long(offsets_at) } else { long(starts[0]) });
    entry(277, 3, 1, short(c as u16));
    entry(278, 4, 1, long(rows_per_strip));
    entry(279, 4, n as u32, if n > 1 { long(counts_at) } else { long(strips[0].len()) });
    entry(284, 3, 1, short(1));
    entry(317, 3, 1, short(2));
    let mut entries = 11u16;
    if !img.icc.is_empty() {
        entry(34675, 7, img.icc.len() as u32, long(icc_at));
        entries += 1;
    }

    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut out = std::io::BufWriter::with_capacity(1 << 20, file);
    let mut put = |b: &[u8]| out.write_all(b).map_err(|e| e.to_string());
    put(b"II")?;
    put(&42u16.to_le_bytes())?;
    put(&(ifd_at as u32).to_le_bytes())?;
    put(img.icc)?;
    if img.icc.len() & 1 == 1 { put(&[0])?; }
    if c == 3 { for _ in 0..3 { put(&16u16.to_le_bytes())?; } }
    if n > 1 {
        for s in &starts { put(&(*s as u32).to_le_bytes())?; }
        for s in &strips { put(&(s.len() as u32).to_le_bytes())?; }
    }
    for s in &strips {
        put(s)?;
        if s.len() & 1 == 1 { put(&[0])?; }
    }
    put(&entries.to_le_bytes())?;
    put(&ifd)?;
    put(&0u32.to_le_bytes())?;
    out.flush().map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A noisy picture, so that nothing is gained from the picture being simple (and the predictor wraps round now and then).
    fn noise(w: usize, h: usize, c: usize) -> Vec<u16> {
        let mut s = 0x9E37_79B9u32;
        (0..w * h * c).map(|i| { s = s.wrapping_mul(1664525).wrapping_add(1013904223); if i % 7 == 0 { (s >> 16) as u16 } else { ((i / c) % w * 40) as u16 ^ (s >> 29) as u16 } }).collect()
    }

    fn write(samples: &[u16], w: usize, h: usize, c: usize, icc: &[u8], strip_bytes: usize) -> Vec<u8> {
        let row = |y: usize, out: &mut Vec<u16>| out.extend_from_slice(&samples[y * w * c..(y + 1) * w * c]);
        let path = std::env::temp_dir().join(format!("negconvert-tiffpar-{}-{w}x{h}x{c}-{strip_bytes}.tif", std::process::id()));
        assert!(write_zip(&path, &Flat { w, h, channels: c, row: &row, icc }, strip_bytes).expect("write"));
        let bytes = std::fs::read(&path).expect("read");
        let _ = std::fs::remove_file(&path);
        bytes
    }

    /// The same picture as the codec library's own writer makes it (one strip after the other, on one core).
    fn library(samples: &[u16], w: usize, h: usize, c: usize, icc: &[u8]) -> Vec<u8> {
        use lightcraft_codecs::{EncodeImage, EncodeMeta, Samples, TiffCompression, encode_tiff};
        let img = EncodeImage::new(w as u32, h as u32, c as _, Samples::U16(samples));
        encode_tiff(&img, TiffCompression::Deflate, &EncodeMeta { icc: Some(icc), ..EncodeMeta::default() }).expect("the library's writer")
    }

    #[test]
    fn what_is_written_reads_back_as_the_library_writer_has_it_in_any_cut_into_strips() {
        // sizes that are not round: a strip count that does not divide the height, one row, one pixel wide, one strip for it all
        for (w, h, c, strip_bytes) in [(37usize, 29usize, 3usize, 700usize), (50, 1, 1, 100), (1, 33, 3, 1), (64, 40, 1, 1 << 20), (200, 150, 3, STRIP_BYTES), (3, 3, 1, 12), (257, 61, 1, 2048)] {
            let (samples, icc) = (noise(w, h, c), crate::icc::srgb(c == 1));
            let (mine, theirs) = (write(&samples, w, h, c, &icc, strip_bytes), library(&samples, w, h, c, &icc));
            let (a, b) = (lightcraft_codecs::decode(&mine, lightcraft_codecs::DecodeOptions::default()), lightcraft_codecs::decode(&theirs, lightcraft_codecs::DecodeOptions::default()));
            let (a, b) = (a.unwrap_or_else(|e| panic!("{w}x{h}x{c}, strips of {strip_bytes}: {e:?}")), b.expect("the library reads its own"));
            assert_eq!((a.bit_depth, a.grayscale, a.has_alpha, a.image.data.len()), (b.bit_depth, b.grayscale, b.has_alpha, b.image.data.len()), "{w}x{h}x{c}");
            assert_eq!(a.bit_depth, 16);
            let differ = a.image.data.iter().zip(&b.image.data).filter(|(p, q)| p.map(f32::to_bits) != q.map(f32::to_bits)).count();
            assert_eq!(differ, 0, "{w}x{h}x{c}, strips of {strip_bytes}: {differ} pixels differ");
            assert_eq!(a.icc, b.icc, "the profile");
            // and the size is about the same as the library's (it is the same compression, in strips)
            assert!(mine.len() < theirs.len() * 12 / 10 + 600, "{w}x{h}x{c}: {} bytes against {}", mine.len(), theirs.len());
        }
    }

    #[test]
    fn the_file_is_what_a_reader_expects_of_a_zip_tiff_with_a_profile() {
        let (w, h) = (40usize, 30usize);
        let icc: Vec<u8> = (0..101u8).collect();
        let bytes = write(&noise(w, h, 3), w, h, 3, &icc, 900);
        let u16_at = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]) as usize;
        let u32_at = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap()) as usize;
        assert_eq!((&bytes[..2], u16_at(2)), (&b"II"[..], 42));
        let ifd = u32_at(4);
        assert_eq!(ifd % 2, 0, "the directory lies on a word");
        let entries: Vec<(usize, usize, usize, usize)> = (0..u16_at(ifd)).map(|i| { let e = ifd + 2 + i * 12; (u16_at(e), u16_at(e + 2), u32_at(e + 4), e + 8) }).collect();
        assert!(entries.windows(2).all(|p| p[0].0 < p[1].0), "the tags are in order");
        let find = |t: usize| entries.iter().find(|e| e.0 == t).copied().unwrap_or_else(|| panic!("tag {t} missing"));
        assert_eq!((u32_at(find(256).3), u32_at(find(257).3)), (w, h));
        assert_eq!((u16_at(find(259).3), u16_at(find(262).3), u16_at(find(277).3), u16_at(find(284).3), u16_at(find(317).3)), (8, 2, 3, 1, 2));
        let bits = find(258);
        assert_eq!((bits.2, (0..3).map(|k| u16_at(u32_at(bits.3) + 2 * k)).collect::<Vec<_>>()), (3, vec![16, 16, 16]));
        let profile = find(34675);
        assert_eq!((profile.1, profile.2), (7, icc.len()));
        assert_eq!(&bytes[u32_at(profile.3)..u32_at(profile.3) + icc.len()], &icc[..], "the profile is in the file as it was given");
        // the strips: as many as the rows say, one after the other, none beyond the end of the file
        let (rows, n) = (u32_at(find(278).3), find(273).2);
        assert_eq!(n, h.div_ceil(rows));
        assert_eq!(find(279).2, n);
        let (offsets, counts) = (u32_at(find(273).3), u32_at(find(279).3));
        for i in 0..n { assert!(u32_at(offsets + 4 * i) + u32_at(counts + 4 * i) <= ifd, "strip {i} lies before the directory"); }
    }

    #[test]
    fn a_picture_too_big_for_a_classic_tiff_is_left_to_the_other_writer() {
        let row = |_: usize, _: &mut Vec<u16>| panic!("nothing is made of it");
        let path = std::env::temp_dir().join(format!("negconvert-tiffpar-big-{}.tif", std::process::id()));
        let big = Flat { w: 40_000, h: 30_000, channels: 3, row: &row, icc: &[] };
        assert_eq!(write_zip(&path, &big, STRIP_BYTES), Ok(false));
        assert!(!path.exists());
    }
}
