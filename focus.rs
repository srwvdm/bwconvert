//! Was the negative scanned in focus? The grain and every edge of the picture lie in the film's plane, so when the camera is focused
//! beside it, all of them get wider. The check measures that width on the scan as it is read (with the lens correction the settings ask for), on the sharpest edges
//! of the picture: where it goes over from light to dark, how many pixels the going over takes.
//!
//! The picture is cut into blocks. In each block that holds only film (no black film edge or holder, no bare light) the steepest pixels are
//! the edges; across each of them the brightness is read along the direction of the steepest slope, and the width is the step in brightness
//! divided by the steepest slope in it (for a blurred step that is its 10 to 90 % rise). The sharpest quarter of the edges of a block is
//! its width, the middle of all blocks is the scan's. Edges that do not stand out of the noise by [`SNR`] times are not counted.
//!
//! A picture has depth: a sharp subject before a soft background is soft in most blocks, whatever the focus of the scan. So the sharpest fifth
//! of the blocks is looked at too: when the scan is in focus, some part of the picture is as sharp as a scan gets; when it is not, no part is.
//!
//! Measured on 247 negatives of the author's own scans (a 61 megapixel pixel-shift camera at about 0.4x to 0.55x for 6x4.5 to 6x9,
//! f/5.6 and f/8): in scans in focus the middle of the blocks is 1.3 to 2.0 pixels wide and the sharpest fifth 1.0 to 1.8; a whole film out of
//! focus (16 negatives) gave 2.8 to 3.4 and 1.5 to 2.8. A picture without a sharp edge
//! (a plain sky, fog, a blur on purpose) can not be judged; the check then says nothing.
use crate::{Cutout, Scan, Settings};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The blocks the picture is cut into, in pixels along a side.
const BLOCK: usize = 256;
/// At most this many blocks are measured, spread evenly over the picture (more does not make it better).
const MAX_BLOCKS: usize = 240;
/// Fewer blocks with a measurable edge than this: there is nothing sharp in the picture to judge by.
const MIN_BLOCKS: usize = 8;
/// The steepest share of the pixels of a block that are taken as edge.
const EDGE_SHARE: f32 = 0.015;
/// How far the brightness is read to each side of an edge pixel, in pixels.
const REACH: usize = 8;
/// An edge counts only when its step is this many times the noise.
const SNR: f32 = 12.0;
/// ... and at least this share of the film base's light (a dense, dark part of the negative lets little through, and its edges are small steps).
const MIN_STEP: f32 = 0.015;
/// A block with a pixel under this share of the film base's light (black film edge, holder) is left out, ...
const DARK: f32 = 0.03;
/// ... and one with a pixel over this share (bare light, which is brighter than the film base) too: its edge is not the picture's. Shadows of
/// the picture, thin film as light as the base, stay in.
const BRIGHT: f32 = 1.01;
/// An edge needs at least this many measured pixels in a block for the block to count.
const MIN_EDGES: usize = 8;
/// A step can not be sharper than one pixel: a profile whose steepest step is more than the whole step (the ringing that resampling leaves
/// beside a sharp edge, a thin line) is no edge, and is not counted. This is the steepest step's share of the whole step that is still allowed.
const MAX_STEEPNESS: f32 = 1.0 / 0.95;

/// A scan whose sharpest fifth of blocks has edges this wide (pixels) or narrower is in focus: some part of the picture is as sharp as it gets, ...
pub const SHARP_SPOTS: f32 = 1.8;
/// ... and so is one whose middle of the blocks is this wide or narrower.
pub const SHARP: f32 = 2.3;
/// A scan is out of focus when the middle is wider than this ...
pub const SOFT: f32 = 2.8;
/// ... and the sharpest fifth too is wider than this. In between it may be a picture without a really sharp edge, or one a little soft.
pub const SOFT_SPOTS: f32 = 2.0;

/// What the check found.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FocusCheck {
    /// The width of the sharpest edges of the picture, in scan pixels: the middle of all the blocks.
    pub width: f32,
    /// The same for the sharpest fifth of the blocks: how sharp the sharpest part of the picture is.
    pub sharpest: f32,
    /// The number of blocks it was measured in.
    pub blocks: usize,
}

/// How sharp the scan is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The sharpest fifth is under [`SHARP_SPOTS`] or the middle under [`SHARP`]: in focus.
    Sharp,
    /// In between: look at a sharp edge at 100 %.
    Doubtful,
    /// The middle is over [`SOFT`] and the sharpest fifth over [`SOFT_SPOTS`]: out of focus.
    Soft,
}

impl FocusCheck {
    pub fn verdict(&self) -> Verdict {
        if self.sharpest <= SHARP_SPOTS || self.width <= SHARP { Verdict::Sharp } else if self.width > SOFT && self.sharpest > SOFT_SPOTS { Verdict::Soft } else { Verdict::Doubtful }
    }

    /// One line for the window and the command line.
    pub fn summary(&self) -> String {
        let (width, sharpest, blocks) = (crate::decimals(format!("{:.1}", self.width)), crate::decimals(format!("{:.1}", self.sharpest)), self.blocks);
        crate::trf!("Scherpte: de randen zijn {width} pixels breed over het beeld en {sharpest} op de scherpste plekken (gemeten op {blocks} plekken)", "Sharpness: the edges are {width} pixels wide over the picture and {sharpest} in its sharpest places (measured in {blocks} places)")
    }

    /// The shortest form, for the bar under the picture: `Scherpte 1,9 / 1,6 px: scherp` (the middle of the blocks, the sharpest fifth).
    pub fn short(&self) -> String {
        let (w, sharpest) = (crate::decimals(format!("{:.1}", self.width)), crate::decimals(format!("{:.1}", self.sharpest)));
        let word = match self.verdict() { Verdict::Sharp => crate::tr!("scherp", "in focus"), Verdict::Doubtful => crate::tr!("twijfel", "doubtful"), Verdict::Soft => crate::tr!("onscherp", "out of focus") };
        crate::trf!("Scherpte {w} / {sharpest} px: {word}", "Sharpness {w} / {sharpest} px: {word}")
    }

    /// What to do about it, in a sentence.
    pub fn advice(&self) -> String {
        match self.verdict() {
            Verdict::Sharp => crate::tr!("De scan is scherp.", "The scan is in focus.").to_string(),
            Verdict::Doubtful => crate::tr!(
                "Misschien iets onscherp. Kijk op 100 % naar een scherpe rand: is het beeld zelf zacht (vlakke lucht, mist, een onscherp onderwerp) dan klopt dit, anders opnieuw scherpstellen en scannen.",
                "Perhaps a little soft. Look at a sharp edge at 100 %: if the picture itself is soft (a plain sky, fog, an out-of-focus subject) this is right, otherwise focus again and rescan."
            ).to_string(),
            Verdict::Soft => crate::tr!(
                "Onscherp: nergens in het beeld zijn de randen zo smal als bij een scherpe scan (1,0 tot 1,8 pixels op de scherpste plekken). Stel opnieuw scherp op de film (op de korrel, in live view op de grootste vergroting) en scan opnieuw.",
                "Out of focus: nowhere in the picture are the edges as narrow as in a scan in focus (1.0 to 1.8 pixels in the sharpest places). Focus on the film again (on the grain, in live view at the greatest magnification) and rescan."
            ).to_string(),
        }
    }
}

/// Where the measurements of a folder of negatives are kept: one small file next to the negatives and their settings. The sharpness is a property
/// of the scan, so it is measured once and then shown wherever the window needs it, also the next time the folder is opened.
pub fn kept_file(dir: &Path) -> PathBuf { dir.join("negconvert-scherpte.json") }

/// A measurement with the scan it was made of: when the file is another one (a rescan under the same name) the measurement is no longer true.
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept { check: FocusCheck, bytes: u64, modified: u64 }

/// The size and the time of the last change (in seconds) of a file.
fn stamp(path: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs()))
}

/// The kept measurements of a folder, by file name: only of scans that are still the file that was measured (the same size and time of last change).
pub fn load_kept(dir: &Path) -> HashMap<String, FocusCheck> {
    let Some(file) = std::fs::read(kept_file(dir)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return HashMap::new() };
    let all: HashMap<String, Kept> = file.get("scans").cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    all.into_iter().filter(|(name, k)| stamp(&dir.join(name)) == Some((k.bytes, k.modified))).map(|(name, k)| (name, k.check)).collect()
}

/// Keeps the measurements of a folder, safely (a new file is written and then moved over the old one). Nothing is written for a folder without any.
pub fn save_kept(dir: &Path, all: &HashMap<String, FocusCheck>) -> Result<(), String> {
    #[derive(serde::Serialize)]
    struct File<'a> { versie: u32, scans: BTreeMap<&'a String, Kept> }
    let scans: BTreeMap<&String, Kept> = all.iter().filter_map(|(n, c)| stamp(&dir.join(n)).map(|(bytes, modified)| (n, Kept { check: *c, bytes, modified }))).collect();
    let target = kept_file(dir);
    if scans.is_empty() && !target.exists() { return Ok(()); }
    let json = serde_json::to_vec_pretty(&File { versie: 1, scans }).map_err(|e| crate::trf!("scherpte opslaan mislukt: {e}", "saving the sharpness failed: {e}"))?;
    let tmp = dir.join("negconvert-scherpte.json.tmp");
    std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, &target)).map_err(|e| crate::trf!("scherpte opslaan mislukt: {e}", "saving the sharpness failed: {e}"))
}

/// Checks the sharpness of a scan, with the cut-out made of it (the film base in it, and where the picture lies). `None` when the picture has
/// no sharp edge to judge by.
pub fn check(scan: &Scan, cut: &Cutout<'_>, s: &Settings) -> Option<FocusCheck> {
    let area = crate::scancheck::picture_box(scan, cut);
    let clear = s.film_base.or(cut.base).map(|b| b[1]).filter(|v| v.is_finite() && *v > 0.0).or_else(|| brightest(scan, area))?;
    measure(&scan.data, scan.w, scan.h, area, clear)
}

/// The lightest of the picture's green, as the film base is when none is known: the 99.7th percentile of a sample of the area.
fn brightest(scan: &Scan, (x0, x1, y0, y1): (usize, usize, usize, usize)) -> Option<f32> {
    let mut v: Vec<f32> = Vec::new();
    for y in (y0..=y1).step_by(8) { for x in (x0..=x1).step_by(8) { if let Some(p) = scan.data.get(y * scan.w + x) { v.push(p[1]); } } }
    if v.is_empty() { return None; }
    v.sort_by(|a, b| a.total_cmp(b));
    Some(v[((v.len() - 1) as f32 * 0.997) as usize]).filter(|c| c.is_finite() && *c > 0.0)
}

/// The width of the sharpest edges of the part `area` (x0, x1, y0, y1, all inside) of an RGB image `data` of `w` by `h` pixels (green is
/// measured), `clear` being the light of the clear film. `None` when too few blocks have an edge.
pub fn measure(data: &[[f32; 3]], w: usize, h: usize, area: (usize, usize, usize, usize), clear: f32) -> Option<FocusCheck> {
    if data.len() < w * h || !(clear > 0.0) { return None; }
    let margin = REACH + 2;
    let (xs, ys) = (area.0.max(margin), area.2.max(margin));
    let (xe, ye) = (area.1.min(w.checked_sub(1 + margin)?), area.3.min(h.checked_sub(1 + margin)?));
    if xe + 1 < xs + BLOCK || ye + 1 < ys + BLOCK { return None; }
    let (nx, ny) = ((xe + 1 - xs) / BLOCK, (ye + 1 - ys) / BLOCK);
    let (ox, oy) = (xs + ((xe + 1 - xs) % BLOCK) / 2, ys + ((ye + 1 - ys) % BLOCK) / 2);
    let all: Vec<(usize, usize)> = (0..ny).flat_map(|j| (0..nx).map(move |i| (ox + i * BLOCK, oy + j * BLOCK))).collect();
    let stride = all.len().div_ceil(MAX_BLOCKS).max(1);
    let mut widths: Vec<f32> = all.iter().step_by(stride).filter_map(|&(bx, by)| block_width(data, w, bx, by, clear)).collect();
    if widths.len() < MIN_BLOCKS { return None; }
    widths.sort_by(|a, b| a.total_cmp(b));
    let n = widths.len();
    let width = if n % 2 == 1 { widths[n / 2] } else { 0.5 * (widths[n / 2 - 1] + widths[n / 2]) };
    Some(FocusCheck { width, sharpest: widths[n / 5], blocks: n })
}

/// The width of the sharpest quarter of the edges of the block at (`bx`, `by`); `None` when the block holds anything but film or has too few edges.
fn block_width(data: &[[f32; 3]], w: usize, bx: usize, by: usize, clear: f32) -> Option<f32> {
    let g = |x: usize, y: usize| data[y * w + x][1];
    // is it all film? and the noise: the median of the second differences along the rows
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    let mut second = Vec::with_capacity(BLOCK * (BLOCK - 2));
    for y in by..by + BLOCK {
        for x in bx..bx + BLOCK {
            let v = g(x, y);
            lo = lo.min(v); hi = hi.max(v);
            if x > bx && x + 1 < bx + BLOCK { second.push((g(x - 1, y) + g(x + 1, y) - 2.0 * v).abs()); }
        }
    }
    if !(lo > DARK * clear && hi < BRIGHT * clear) { return None; }
    let mid = second.len() / 2;
    let noise = 1.4826 * *second.select_nth_unstable_by(mid, |a, b| a.total_cmp(b)).1 / 6f32.sqrt();
    // the slope of every pixel of the block
    let mut slope = Vec::with_capacity(BLOCK * BLOCK);
    for y in by..by + BLOCK {
        for x in bx..bx + BLOCK {
            let (gx, gy) = (0.5 * (g(x + 1, y) - g(x - 1, y)), 0.5 * (g(x, y + 1) - g(x, y - 1)));
            slope.push((gx, gy, gx.hypot(gy)));
        }
    }
    let mut mags: Vec<f32> = slope.iter().map(|s| s.2).collect();
    let keep = ((mags.len() as f32 * EDGE_SHARE) as usize).max(1);
    let nth = mags.len() - keep;
    let cut = *mags.select_nth_unstable_by(nth, |a, b| a.total_cmp(b)).1;
    let mut widths: Vec<f32> = Vec::new();
    for (i, &(gx, gy, m)) in slope.iter().enumerate() {
        if !(m >= cut && m > 0.0) { continue; }
        let (x, y) = ((bx + i % BLOCK) as f32, (by + i / BLOCK) as f32);
        let (ux, uy) = (gx / m, gy / m);
        let profile: Vec<f32> = (0..=2 * REACH).map(|k| { let t = k as f32 - REACH as f32; bilinear(data, w, x + t * ux, y + t * uy) }).collect();
        let step = (profile[2 * REACH - 2..].iter().sum::<f32>() - profile[..3].iter().sum::<f32>()).abs() / 3.0;
        let steepest = profile.windows(2).map(|p| (p[1] - p[0]).abs()).fold(0.0, f32::max);
        if step > SNR * noise && step > MIN_STEP * clear && steepest > 0.0 && steepest <= MAX_STEEPNESS * step { widths.push(step / steepest); }
    }
    if widths.len() < MIN_EDGES { return None; }
    widths.sort_by(|a, b| a.total_cmp(b));
    Some(widths[widths.len() / 4])
}

/// The green of the image between its pixels.
fn bilinear(data: &[[f32; 3]], w: usize, x: f32, y: f32) -> f32 {
    let (xf, yf) = (x.floor(), y.floor());
    let (fx, fy) = (x - xf, y - yf);
    let (xi, yi) = (xf as usize, yf as usize);
    let (a, b, c, d) = (data[yi * w + xi][1], data[yi * w + xi + 1][1], data[(yi + 1) * w + xi][1], data[(yi + 1) * w + xi + 1][1]);
    (a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The error function (Abramowitz and Stegun 7.1.26), good to 1.5e-7.
    fn erf(x: f32) -> f32 {
        let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
        let y = 1.0 - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_7) * t - 0.284_496_74) * t + 0.254_829_6) * t * (-x * x).exp();
        if x >= 0.0 { y } else { -y }
    }

    /// Vertical bars of film (light 0.7, dark 0.3 of the clear film's 1.0), their edges blurred as a Gaussian of `sigma` pixels, with a little noise.
    fn bars(w: usize, h: usize, sigma: f32, noise: f32) -> Vec<[f32; 3]> {
        let mut seed = 12345u32;
        let mut rnd = move || { seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5 };
        let edges: Vec<f32> = (0..w / 23 + 2).map(|k| 11.3 + 23.0 * k as f32 + 0.37 * (k % 5) as f32).collect();
        let row: Vec<f32> = (0..w).map(|x| {
            let mut v = 0.7;
            for (k, e) in edges.iter().enumerate() { v += if k % 2 == 0 { -0.4 } else { 0.4 } * 0.5 * (1.0 + erf((x as f32 - e) / (sigma * std::f32::consts::SQRT_2))); }
            v
        }).collect();
        (0..w * h).map(|i| { let v = row[i % w] + noise * rnd(); [v, v, v] }).collect()
    }

    const AREA: (usize, usize, usize, usize) = (0, 1599, 0, 1199);

    #[test]
    fn sharp_edges_are_narrow_and_soft_ones_wide() {
        let sharp = measure(&bars(1600, 1200, 0.6, 0.004), 1600, 1200, AREA, 1.0).expect("edges to measure");
        assert_eq!(sharp.verdict(), Verdict::Sharp, "width {}", sharp.width);
        let soft = measure(&bars(1600, 1200, 1.4, 0.004), 1600, 1200, AREA, 1.0).expect("edges to measure");
        assert_eq!(soft.verdict(), Verdict::Soft, "width {}", soft.width);
    }

    #[test]
    fn the_width_grows_with_the_blur() {
        let widths: Vec<f32> = [0.5f32, 0.7, 0.9, 1.2, 1.6, 2.0].iter().map(|&s| measure(&bars(1600, 1200, s, 0.004), 1600, 1200, AREA, 1.0).unwrap().width).collect();
        assert!(widths.windows(2).all(|p| p[1] > p[0]), "{widths:?}");
    }

    #[test]
    fn the_width_is_about_the_blur_rise() {
        // a Gaussian edge rises from 10 to 90 % over 2.56 sigma; the measure reads at least a pixel and a little more than the rise for narrow edges
        let c = measure(&bars(1600, 1200, 1.0, 0.002), 1600, 1200, AREA, 1.0).unwrap();
        assert!(c.width > 2.2 && c.width < 3.0, "width {}", c.width);
    }

    #[test]
    fn a_plain_picture_has_nothing_to_judge_by() {
        let flat = bars(1600, 1200, 0.6, 0.004).into_iter().map(|_| [0.5f32; 3]).enumerate().map(|(i, p)| { let n = ((i as u32).wrapping_mul(2_654_435_761) >> 20) as f32 / 4096.0 - 0.5; [p[0] + 0.004 * n; 3] }).collect::<Vec<_>>();
        assert_eq!(measure(&flat, 1600, 1200, AREA, 1.0), None);
    }

    #[test]
    fn blocks_with_the_black_film_edge_or_bare_light_are_left_out() {
        // the same bars, with the whole left half turned into black film edge and the right half into bare light (brighter than the film base): nothing is left to measure
        let (w, h) = (1600usize, 1200usize);
        let mut d = bars(w, h, 0.6, 0.004);
        for y in 0..h { for x in 0..w { d[y * w + x] = if x < w / 2 { [0.0; 3] } else { [1.5; 3] }; } }
        assert_eq!(measure(&d, w, h, AREA, 1.0), None);
    }

    #[test]
    fn ringing_beside_an_edge_is_not_an_edge() {
        // every step overshoots: 0.3 .. 0.1, 0.9 .. 0.7 (and back), so the steepest step (0.8) is twice the step the plateaus show (0.4)
        let (w, h) = (1600usize, 1200usize);
        let row: Vec<f32> = (0..w).map(|x| match x % 46 { 0..=19 => 0.3, 20 => 0.1, 21 => 0.9, 22..=42 => 0.7, 43 => 0.9, 44 => 0.1, _ => 0.3 }).collect();
        let d: Vec<[f32; 3]> = (0..w * h).map(|i| [row[i % w]; 3]).collect();
        assert_eq!(measure(&d, w, h, AREA, 1.0), None);
    }

    #[test]
    fn too_small_a_picture_is_not_measured() {
        assert_eq!(measure(&bars(300, 300, 0.6, 0.004), 300, 300, (0, 299, 0, 299), 1.0), None);
    }

    #[test]
    fn the_short_form_names_both_widths_and_the_verdict() {
        let c = FocusCheck { width: 1.9, sharpest: 1.6, blocks: 48 };
        let t = c.short();
        assert!(t.contains("1,9") || t.contains("1.9"), "{t}");
        assert!(t.contains("1,6") || t.contains("1.6"), "{t}");
        assert!(t.contains("scherp") || t.contains("in focus"), "{t}");
        assert!(FocusCheck { width: 3.0, sharpest: 2.5, blocks: 50 }.short().contains("onscherp") || crate::english());
    }

    #[test]
    fn the_measurements_are_kept_with_the_scan_they_were_made_of() {
        let dir = std::env::temp_dir().join(format!("negconvert-scherpte-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("a.dng"), b"scan a").expect("a");
        std::fs::write(dir.join("b.dng"), b"scan b").expect("b");
        assert!(load_kept(&dir).is_empty(), "nothing kept yet");
        let (ca, cb) = (FocusCheck { width: 1.9, sharpest: 1.6, blocks: 48 }, FocusCheck { width: 3.0, sharpest: 2.5, blocks: 20 });
        let mut all = HashMap::new();
        all.insert("a.dng".to_string(), ca);
        all.insert("b.dng".to_string(), cb);
        all.insert("weg.dng".to_string(), ca); // a scan that is not there is not kept
        save_kept(&dir, &all).expect("save");
        let back = load_kept(&dir);
        assert_eq!(back.len(), 2, "{back:?}");
        assert_eq!(back.get("a.dng"), Some(&ca));
        assert_eq!(back.get("b.dng"), Some(&cb));
        // b is scanned again under the same name: its measurement is no longer true
        std::fs::write(dir.join("b.dng"), b"another scan of b, longer").expect("b again");
        let back = load_kept(&dir);
        assert_eq!(back.len(), 1, "{back:?}");
        assert_eq!(back.get("a.dng"), Some(&ca));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn nothing_is_written_for_a_folder_without_measurements() {
        let dir = std::env::temp_dir().join(format!("negconvert-scherpte-leeg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        save_kept(&dir, &HashMap::new()).expect("save");
        assert!(!kept_file(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_verdicts_follow_the_limits() {
        let c = |width, sharpest| FocusCheck { width, sharpest, blocks: 50 };
        // the middle in focus, or some part of the picture as sharp as it gets: in focus
        assert_eq!(c(1.5, 1.2).verdict(), Verdict::Sharp);
        assert_eq!(c(SHARP, 2.2).verdict(), Verdict::Sharp);
        assert_eq!(c(3.4, SHARP_SPOTS).verdict(), Verdict::Sharp);
        // neither, but not bad enough for out of focus
        assert_eq!(c(2.5, 2.2).verdict(), Verdict::Doubtful);
        assert_eq!(c(SOFT, 2.6).verdict(), Verdict::Doubtful);
        assert_eq!(c(3.4, SOFT_SPOTS).verdict(), Verdict::Doubtful);
        // the middle wide and even the sharpest part not sharp: out of focus
        assert_eq!(c(3.4, 2.5).verdict(), Verdict::Soft);
        assert!(c(3.4, 2.5).advice().contains("Onscherp") || crate::english());
    }

    #[test]
    fn a_picture_with_depth_is_in_focus_when_part_of_it_is_sharp() {
        // the left half of the bars sharp, the right half as soft as a picture out of focus: the middle of the blocks is wide, the sharpest fifth is not
        let (w, h) = (1600usize, 1200usize);
        let (sharp, soft) = (bars(w, h, 0.5, 0.004), bars(w, h, 1.6, 0.004));
        let mixed: Vec<[f32; 3]> = (0..w * h).map(|i| if i % w < w / 2 { sharp[i] } else { soft[i] }).collect();
        let c = measure(&mixed, w, h, AREA, 1.0).expect("edges to measure");
        assert!(c.width > SHARP, "middle {}", c.width);
        assert!(c.sharpest <= SHARP_SPOTS, "sharpest {}", c.sharpest);
        assert_eq!(c.verdict(), Verdict::Sharp);
        // all of it soft: out of focus
        assert_eq!(measure(&soft, w, h, AREA, 1.0).unwrap().verdict(), Verdict::Soft);
    }
}
