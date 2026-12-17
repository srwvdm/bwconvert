//! The colour profile that goes into the files: sRGB, for a picture of three channels, and a grey profile with the same tone curve for a
//! picture of one. The values negconvert writes are display values on the sRGB curve (see `Print::value`); a file with no profile leaves a
//! program to guess, and a program that guesses a grey profile of its own (a dot gain curve, say) shows the tones of a one-channel
//! file differently. With the profile in the file every program shows the same.
//!
//! Written for negconvert from the ICC specification (version 2.1, the one every program reads): a matrix/TRC profile for RGB, a `kTRC`
//! profile for grey. The colorants are those of the sRGB primaries (IEC 61966-2-1) adapted to the profile connection space's white
//! (D50) by the Bradford method, as the specification of the sRGB profile asks; the curve is the sRGB curve as a table of 1024 entries.
use lightcraft_film::color::srgb_decode;

/// The sRGB primaries seen from D50 (Bradford): the columns of the matrix from linear sRGB to XYZ (PCS).
const RED: [f64; 3] = [0.436_074_7, 0.222_504_5, 0.013_932_2];
const GREEN: [f64; 3] = [0.385_064_9, 0.716_878_6, 0.097_104_5];
const BLUE: [f64; 3] = [0.143_080_4, 0.060_616_9, 0.714_173_3];
/// D50, the white of the profile connection space.
const WHITE: [f64; 3] = [0.9642, 1.0, 0.8249];

/// A number as the specification stores it: signed 15.16 fixed point.
fn fixed(v: f64) -> [u8; 4] { ((v * 65536.0).round() as i32).to_be_bytes() }

fn xyz_tag(v: [f64; 3]) -> Vec<u8> {
    let mut t = b"XYZ \0\0\0\0".to_vec();
    for c in v { t.extend_from_slice(&fixed(c)); }
    t
}

/// The sRGB curve, from the value in the file to light, as 1024 steps.
fn curve_tag() -> Vec<u8> {
    let mut t = b"curv\0\0\0\0".to_vec();
    t.extend_from_slice(&1024u32.to_be_bytes());
    for i in 0..1024 { t.extend_from_slice(&((srgb_decode(i as f32 / 1023.0) as f64 * 65535.0).round() as u16).to_be_bytes()); }
    t
}

/// A text as version 2 stores a description: ASCII, an empty Unicode part and an empty Macintosh part.
fn desc_tag(text: &str) -> Vec<u8> {
    let mut t = b"desc\0\0\0\0".to_vec();
    t.extend_from_slice(&(text.len() as u32 + 1).to_be_bytes());
    t.extend_from_slice(text.as_bytes());
    t.push(0);
    t.extend_from_slice(&[0u8; 4 + 4 + 2 + 1 + 67]);
    t
}

fn text_tag(text: &str) -> Vec<u8> {
    let mut t = b"text\0\0\0\0".to_vec();
    t.extend_from_slice(text.as_bytes());
    t.push(0);
    t
}

/// The profile as bytes: sRGB for `gray` false, the grey profile on the sRGB curve for `gray` true.
pub fn srgb(gray: bool) -> Vec<u8> {
    let curve = curve_tag();
    let mut tags: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"desc", desc_tag(if gray { "negconvert grey, sRGB curve" } else { "sRGB (negconvert)" })),
        (*b"cprt", text_tag("No copyright, made by negconvert")),
        (*b"wtpt", xyz_tag(WHITE)),
    ];
    if gray {
        tags.push((*b"kTRC", curve));
    } else {
        tags.extend([(*b"rXYZ", xyz_tag(RED)), (*b"gXYZ", xyz_tag(GREEN)), (*b"bXYZ", xyz_tag(BLUE))]);
        // the three curves are one table, the tags point to the same place
        tags.push((*b"rTRC", curve));
    }
    // the tag table: the count, then for every tag its name, where it lies and how long it is; the data follows, each on a 4-byte boundary
    let mut table = Vec::new();
    let mut data = Vec::new();
    let table_len = 4 + 12 * (tags.len() + if gray { 0 } else { 2 });
    let place = |data: &Vec<u8>| (128 + table_len + data.len()) as u32;
    let mut curve_place = None;
    for (name, bytes) in &tags {
        let at = place(&data);
        if name == b"rTRC" { curve_place = Some((at, bytes.len() as u32)); }
        table.extend_from_slice(name); table.extend_from_slice(&at.to_be_bytes()); table.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        data.extend_from_slice(bytes);
        while data.len() % 4 != 0 { data.push(0); }
    }
    if let (false, Some((at, len))) = (gray, curve_place) {
        for name in [b"gTRC", b"bTRC"] { table.extend_from_slice(name); table.extend_from_slice(&at.to_be_bytes()); table.extend_from_slice(&len.to_be_bytes()); }
    }
    let count = (table.len() / 12) as u32;
    let size = (128 + 4 + table.len() + data.len()) as u32;
    let mut p = Vec::with_capacity(size as usize);
    p.extend_from_slice(&size.to_be_bytes());
    p.extend_from_slice(&[0u8; 4]);                       // preferred CMM: none
    p.extend_from_slice(&0x0210_0000u32.to_be_bytes());   // version 2.1
    p.extend_from_slice(b"mntr");                         // a display
    p.extend_from_slice(if gray { b"GRAY" } else { b"RGB " });
    p.extend_from_slice(b"XYZ ");                         // the connection space
    for v in [2024u16, 1, 1, 0, 0, 0] { p.extend_from_slice(&v.to_be_bytes()); } // made on 2024-01-01 00:00:00 (year, month, day, hour, minute, second)
    p.extend_from_slice(b"acsp");
    p.extend_from_slice(&[0u8; 4 + 4 + 4 + 4 + 8]);       // platform, flags, manufacturer, model, attributes: none
    p.extend_from_slice(&0u32.to_be_bytes());             // rendering intent: perceptual
    for c in WHITE { p.extend_from_slice(&fixed(c)); }    // the illuminant of the connection space
    p.extend_from_slice(&[0u8; 4]);                       // creator: none
    p.extend_from_slice(&[0u8; 44]);                      // the profile ID (not calculated) and the reserved bytes
    debug_assert_eq!(p.len(), 128);
    p.extend_from_slice(&count.to_be_bytes());
    p.extend_from_slice(&table);
    p.extend_from_slice(&data);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be32(p: &[u8], at: usize) -> u32 { u32::from_be_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]]) }

    /// The tags of a profile: (name, bytes).
    fn tags(p: &[u8]) -> Vec<(String, Vec<u8>)> {
        (0..be32(p, 128) as usize).map(|i| {
            let e = 132 + 12 * i;
            let (at, len) = (be32(p, e + 4) as usize, be32(p, e + 8) as usize);
            (String::from_utf8_lossy(&p[e..e + 4]).into_owned(), p[at..at + len].to_vec())
        }).collect()
    }

    #[test]
    fn both_profiles_are_well_formed() {
        for gray in [false, true] {
            let p = srgb(gray);
            assert_eq!(be32(&p, 0) as usize, p.len(), "the size in the header is the size of the profile");
            assert_eq!(&p[36..40], b"acsp");
            assert_eq!(&p[16..20], if gray { b"GRAY" } else { b"RGB " });
            let n = be32(&p, 128) as usize;
            for i in 0..n {
                let e = 132 + 12 * i;
                let (at, len) = (be32(&p, e + 4) as usize, be32(&p, e + 8) as usize);
                assert!(at % 4 == 0 && at >= 132 + 12 * n && at + len <= p.len(), "tag {i} lies inside the profile on a 4-byte boundary");
            }
            let names: Vec<String> = tags(&p).into_iter().map(|t| t.0).collect();
            for must in ["desc", "cprt", "wtpt"] { assert!(names.iter().any(|n| n == must), "{must} in {names:?}"); }
            assert!(if gray { names.contains(&"kTRC".to_string()) } else { ["rXYZ", "gXYZ", "bXYZ", "rTRC", "gTRC", "bTRC"].iter().all(|n| names.contains(&n.to_string())) });
        }
    }

    #[test]
    fn the_colorants_add_up_to_the_white_and_the_curve_runs_from_black_to_white() {
        // (the colorants are for D50 to five digits, 0.96422 / 1 / 0.82521; the profile's white is the specification's, to four)
        for i in 0..3 { assert!((RED[i] + GREEN[i] + BLUE[i] - WHITE[i]).abs() < 5e-4, "channel {i}"); }
        let p = srgb(false);
        let curve = tags(&p).into_iter().find(|t| t.0 == "rTRC").expect("curve").1;
        let table: Vec<u16> = curve[12..].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        assert_eq!((table.len(), table[0], table[1023]), (1024, 0, 65535));
        assert!(table.windows(2).all(|w| w[0] <= w[1]));
        // the curve is the sRGB one: a value of a half in the file is a fifth of the light
        assert!((table[512] as f64 / 65535.0 - 0.214).abs() < 0.003);
        // the three curves of the RGB profile are the same table
        let find = |n: &str| tags(&p).into_iter().find(|t| t.0 == n).expect("tag").1;
        assert_eq!(find("gTRC"), find("rTRC"));
        assert_eq!(find("bTRC"), find("rTRC"));
    }
}
