//! Removing the scanning lens' own errors (distortion, vignetting, lateral colour fringing) from a scan, before anything
//! else is done with it. A negative scanned with a lens carries two sets of errors: the taking lens' (part of the picture)
//! and the scanning lens' (not). This removes the second. The profiles come from LightCraft's lens database (lensfun
//! files the user already has for LightCraft), found for the lens named in the scan's own file, or chosen by hand.
use crate::Scan;
use lightcraft_develop::{DevelopSettings, EmbeddedLens};
use lightcraft_geom::{Homography, Point};
use lightcraft_lensdb::{LensDb, Shot};
use lightcraft_pipeline::optics::{Warp, estimate_lateral_ca};
use lightcraft_raster::Rgb32f;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// What to do about the scanning lens.
#[derive(Clone, Debug, PartialEq)]
pub struct LensOptions {
    /// Correct distortion and vignetting with the lens profile.
    pub on: bool,
    /// The lens profile by name; None = the lens named in the scan's file.
    pub lens: Option<String>,
    /// Remove lateral colour fringing (estimated from the picture).
    pub ca: bool,
    /// A perspective that makes the scan straight (the camera was not square to the holder), in the coordinates of [`Warp`]: from the
    /// scan to the corrected picture. Done in the same pass as the lens, so the scan is resampled once.
    pub persp: Option<Homography>,
}

/// Where lens profile files are looked for: `NEGCONVERT_LENSFUN_DIR`, the folder LightCraft keeps its downloaded
/// profiles in (Flatpak or not), and `LIGHTCRAFT_LENSFUN_DIR`.
pub fn lens_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ["NEGCONVERT_LENSFUN_DIR", "LIGHTCRAFT_LENSFUN_DIR"].iter().filter_map(|k| std::env::var_os(k)).map(PathBuf::from).collect();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        v.push(home.join(".var/app/ai.storyteller.lightcraft/config/lightcraft/lensfun"));
        v.push(home.join(".config/lightcraft/lensfun"));
    }
    v
}

/// The lens database (read once), or None when no folder with profiles was found.
pub fn database() -> Option<Arc<LensDb>> {
    static DB: OnceLock<Option<Arc<LensDb>>> = OnceLock::new();
    DB.get_or_init(|| lens_dirs().into_iter().filter(|d| d.is_dir()).find_map(|d| LensDb::load_dir(&d).ok().map(|(db, _)| db).filter(|db| !db.lenses.is_empty()).map(Arc::new))).clone()
}

/// The name a profile goes by: "Sony FE 90mm f/2.8 Macro G OSS".
fn display_name(p: &lightcraft_lensdb::Profile) -> Option<String> {
    let model = p.models.first()?;
    Some(if p.maker.is_empty() || model.to_lowercase().starts_with(&p.maker.to_lowercase()) { model.clone() } else { format!("{} {model}", p.maker) })
}

/// Names of all lens profiles, sorted, for choosing one.
pub fn lens_names() -> Vec<String> {
    let mut v: Vec<String> = database().map(|db| db.lenses.iter().filter_map(display_name).collect()).unwrap_or_default();
    v.sort_by_key(|n| n.to_lowercase());
    v.dedup();
    v
}

/// The crop factor of the recorded frame (scales the profile's radii): the body's, else what the 35 mm equivalent says.
fn frame_crop_factor(camera: Option<f64>, focal: f64, focal_35mm: Option<f64>) -> Option<f64> {
    let frame = focal_35mm.map(|f35| f35 / focal).filter(|c| c.is_finite() && (0.1..=20.0).contains(c));
    match (camera, frame) {
        (Some(body), Some(frame)) if frame > body * 1.1 => Some(frame),
        (body, frame) => body.or(frame),
    }
}

/// The profile for a scan (its file's lens, or `chosen`) as a correction for its `w x h` pixels, and the profile's name.
pub fn profile_for(meta: &lightcraft_meta::Metadata, w: f64, h: f64, chosen: Option<&str>) -> Result<(EmbeddedLens, String), String> {
    let db = database().ok_or(tr!("geen lensdatabase gevonden (de lensfun-bestanden van LightCraft)", "no lens database found (the lensfun files of LightCraft)"))?;
    let camera = db.find_camera(meta.make.as_deref().unwrap_or_default(), meta.model.as_deref().unwrap_or_default());
    let lens = match (chosen, meta.lens_model.as_deref()) {
        (Some(name), _) => db.find_lens(None, name, camera).ok_or_else(|| trf!("lensprofiel '{name}' niet gevonden", "lens profile '{name}' not found"))?,
        (None, Some(model)) => db.find_lens(meta.lens_make.as_deref(), model, camera).ok_or_else(|| trf!("geen lensprofiel voor '{model}' in de database", "no lens profile for '{model}' in the database"))?,
        (None, None) => return Err(tr!("het bestand noemt geen lens: kies er een", "the file names no lens: choose one").into()),
    };
    let focal = meta.focal_length.filter(|f| f.is_finite() && *f > 0.0).ok_or(tr!("het bestand noemt geen brandpuntsafstand", "the file names no focal length"))?;
    let crop = frame_crop_factor(camera.and_then(|c| c.crop_factor), focal, meta.focal_length_35mm);
    let shot = Shot { focal, aperture: meta.f_number, distance: None, crop_factor: crop, width: w, height: h };
    let corr = lens.correction(&shot).ok_or(tr!("het lensprofiel heeft geen gegevens voor deze brandpuntsafstand", "the lens profile has no data for this focal length"))?;
    Ok((corr, display_name(lens).unwrap_or_default()))
}

/// The Lanczos-3 kernel (a sinc windowed by a wider sinc): 1 at 0, 0 at every other whole pixel, and 0 from 3 pixels away.
fn lanczos3(x: f64) -> f64 {
    let x = x.abs();
    if x < 1e-9 { 1.0 } else if x >= 3.0 { 0.0 } else { let p = std::f64::consts::PI * x; 3.0 * p.sin() * (p / 3.0).sin() / (p * p) }
}

/// The kernel as a table, `KERNEL_STEPS` entries per pixel of distance, so that a weight is a look-up and not two sines.
/// The steps are fine enough (a thousandth of a pixel) that the table's rounding is far below what a 16-bit picture shows.
const KERNEL_STEPS: usize = 1024;
fn kernel() -> &'static [f32] {
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    TABLE.get_or_init(|| (0..=3 * KERNEL_STEPS).map(|i| lanczos3(i as f64 / KERNEL_STEPS as f64) as f32).collect())
}

/// Where a sample comes from: the six pixels (columns and rows) around the place, and their weights. The place's weights
/// depend on its position only, so for the three colours of one pixel they are worked out once (when no colour fringing is
/// corrected, the colours are taken from the same place).
#[derive(Clone, Copy)]
struct Taps { cols: [usize; 6], rows: [usize; 6], wx: [f32; 6], wy: [f32; 6] }

/// The six weights for the pixels two before to three after the whole pixel before the place, `t` (0 <= t < 1) from it;
/// they add up to 1, so a flat area stays flat.
fn weights(k: &[f32], t: f32) -> [f32; 6] {
    let mut w = [0f32; 6];
    for (i, v) in w.iter_mut().enumerate() { *v = k[((i as f32 - 2.0 - t).abs() * KERNEL_STEPS as f32 + 0.5) as usize]; }
    let sum: f32 = w.iter().sum();
    w.map(|v| v / sum)
}

/// The taps for pixel position (x, y) of the image `w x h` (pixel centres at +0.5); beyond the edge the edge pixel is repeated.
fn taps(k: &[f32], w: usize, h: usize, x: f64, y: f64) -> Taps {
    let (fx, fy) = ((x - 0.5).clamp(0.0, (w - 1) as f64), (y - 0.5).clamp(0.0, (h - 1) as f64));
    let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
    let (tx, ty) = ((fx - x0 as f64) as f32, (fy - y0 as f64) as f32);
    Taps {
        cols: std::array::from_fn(|i| (x0 + i).saturating_sub(2).min(w - 1)),
        rows: std::array::from_fn(|j| (y0 + j).saturating_sub(2).min(h - 1)),
        wx: weights(k, tx),
        wy: weights(k, ty),
    }
}

/// Lanczos-3 sample of colour plane `c` (image `w` wide). A bilinear sample is a small blur, and the lens correction moves
/// nearly every pixel by a fraction of a pixel, so it took the finest detail (the grain) off the whole scan; this keeps it.
/// The result is not kept between the pixels around the place, because that would cut off exactly the fine peaks that are
/// kept here; only a value below zero (a dark edge's ringing) is not let through, unless the pixels around it are below zero.
fn sample(data: &[[f32; 3]], w: usize, t: &Taps, c: usize) -> f32 {
    let mut sum = 0f32;
    for (j, wy) in t.wy.iter().enumerate() {
        let row = &data[t.rows[j] * w..][..w];
        let mut line = 0f32;
        for (i, wx) in t.wx.iter().enumerate() { line += wx * row[t.cols[i]][c]; }
        sum += wy * line;
    }
    let near = [(2, 2), (2, 3), (3, 2), (3, 3)].map(|(j, i)| data[t.rows[j] * w + t.cols[i]][c]);
    sum.max(near.iter().fold(0f32, |lo, &v| lo.min(v)))
}

/// A reduced copy of the scan (about `long_edge` pixels) to estimate the colour fringing on: it is a ratio, so the size
/// does not matter, but the work does.
fn reduced(scan: &Scan, long_edge: usize) -> Rgb32f {
    let st = scan.w.max(scan.h).div_ceil(long_edge).max(1);
    let (w, h) = (scan.w / st, scan.h / st);
    let mut data = vec![[0f32; 3]; w * h];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in data.chunks_mut(rows * w).enumerate() {
            sc.spawn(move || for (i, o) in chunk.iter_mut().enumerate() {
                let (x, y) = (i % w, ci * rows + i / w);
                let mut s = [0.0f32; 3];
                for dy in 0..st { for dx in 0..st { let p = scan.data[(y * st + dy) * scan.w + x * st + dx]; for k in 0..3 { s[k] += p[k]; } } }
                *o = s.map(|v| v / (st * st) as f32);
            });
        }
    });
    Rgb32f { width: w, height: h, data }
}

/// How far apart (in pixels) the points are where the lens warp is calculated exactly; in between, the places the pixels
/// come from are interpolated. The warp is smooth, so this is far below what shows, and it is several times faster.
pub const WARP_GRID: usize = 8;

/// Removes the scanning lens' errors from `scan` in place; returns what was done, for the user ("" when nothing was asked).
pub fn apply(scan: &mut Scan, o: &LensOptions) -> String { apply_with_grid(scan, o, WARP_GRID) }

/// [`apply`] with the warp calculated exactly every `grid` pixels (1 = for every pixel).
pub fn apply_with_grid(scan: &mut Scan, o: &LensOptions, grid: usize) -> String {
    if !o.on && !o.ca && o.persp.is_none() { return String::new(); }
    let (w, h) = (scan.w, scan.h);
    let mut s = DevelopSettings::default();
    s.optics.lens_profile = o.on;
    s.optics.profile_distortion = 100.0;
    s.optics.profile_vignetting = 100.0;
    let (profile, mut note) = if o.on {
        match profile_for(&scan.meta, w as f64, h as f64, o.lens.as_deref()) {
            Ok((p, name)) => (Some(p), trf!("lens: {name} (lensdatabase)", "lens: {name} (lens database)")),
            Err(e) => (None, trf!("lenscorrectie niet toegepast: {e}", "lens correction not applied: {e}")),
        }
    } else { (None, String::new()) };
    let mut warp = Warp::from_settings(w as f64, h as f64, &s, profile.as_ref());
    if o.ca {
        let a = estimate_lateral_ca(&reduced(scan, 3000));
        warp.ca[0] += a[0];
        warp.ca[2] += a[1];
        if !note.is_empty() { note += "; "; }
        note += &trf!("kleurfout verwijderd (rood {:+.3} %, blauw {:+.3} %)", "color fringing removed (red {:+.3} %, blue {:+.3} %)", a[0] * 100.0, a[1] * 100.0);
    }
    if let Some(p) = o.persp.filter(|p| *p != Homography::IDENTITY) {
        if let Some(inv) = p.inverse() { (warp.persp, warp.persp_inv) = (p, inv); }
    }
    if warp.is_identity() { return note; }
    // The brightening of vignetting is not done here but when the picture is cut out: it would make the corners and the
    // holder's edge brighter and upset the search for the frame, which is done on the scan as it is.
    if warp.has_gain() { scan.gain = Some(Arc::new(warp.clone())); }
    if !warp.moves_pixels() && !warp.per_channel() { return note; }
    let src = std::mem::take(&mut scan.data);
    scan.data = resample(&src, w, h, &warp, grid.max(1));
    note
}

/// The scan `src` (`w x h`) as the warp sees it: every pixel taken from where the warp says it comes from, per colour.
/// The places are calculated at every `grid`-th pixel and interpolated in between.
pub fn resample(src: &[[f32; 3]], w: usize, h: usize, warp: &Warp, grid: usize) -> Vec<[f32; 3]> {
    let per_channel = warp.per_channel();
    let (gw, gh) = (w.div_ceil(grid) + 2, h.div_ceil(grid) + 2);
    let nodes = |gy: usize| -> Vec<[[f32; 2]; 3]> {
        (0..gw).map(|gx| {
            let p = Point::new((gx * grid) as f64 + 0.5, (gy * grid) as f64 + 0.5);
            let g = warp.to_source(p, 1);
            let at = |c: usize| if c == 1 || !per_channel { g } else { warp.to_source(p, c) };
            [0, 1, 2].map(|c| { let q = at(c); [q.x as f32, q.y as f32] })
        }).collect()
    };
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    // the nodes first (a few hundred thousand points), in rows over the threads
    let mut table: Vec<Vec<[[f32; 2]; 3]>> = vec![Vec::new(); gh];
    let per = gh.div_ceil(threads);
    std::thread::scope(|sc| {
        for (ci, chunk) in table.chunks_mut(per).enumerate() {
            let nodes = &nodes;
            sc.spawn(move || for (i, row) in chunk.iter_mut().enumerate() { *row = nodes(ci * per + i); });
        }
    });
    let mut out = vec![[0f32; 3]; w * h];
    let rows = h.div_ceil(threads);
    let inv = 1.0 / grid as f32;
    let k = kernel();
    std::thread::scope(|sc| {
        for (ci, chunk) in out.chunks_mut(rows * w).enumerate() {
            let table = &table;
            sc.spawn(move || {
                let first = ci * rows;
                for (ri, line) in chunk.chunks_mut(w).enumerate() {
                    let y = first + ri;
                    let (gy, ty) = (y / grid, (y % grid) as f32 * inv);
                    let (top, bottom) = (&table[gy], &table[gy + 1]);
                    for (x, o) in line.iter_mut().enumerate() {
                        let (gx, tx) = (x / grid, (x % grid) as f32 * inv);
                        // the place colour `c` comes from, between the four nodes around this pixel
                        let taps_of = |c: usize| {
                            let lerp = |i: usize| {
                                let (a, b, cc, d) = (top[gx][c][i], top[gx + 1][c][i], bottom[gx][c][i], bottom[gx + 1][c][i]);
                                (a * (1.0 - tx) + b * tx) * (1.0 - ty) + (cc * (1.0 - tx) + d * tx) * ty
                            };
                            taps(k, w, h, lerp(0) as f64, lerp(1) as f64)
                        };
                        // without colour fringing correction the three colours come from the same place
                        let shared = (!per_channel).then(|| taps_of(0));
                        for c in 0..3 { o[c] = sample(src, w, &shared.unwrap_or_else(|| taps_of(c)), c); }
                    }
                }
            });
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test image whose three colours are fixed multiples of `f(x, y)`.
    fn image(w: usize, h: usize, f: impl Fn(usize, usize) -> f32) -> Vec<[f32; 3]> {
        (0..w * h).map(|i| { let v = f(i % w, i / w); [v, v * 0.5, v * 2.0] }).collect()
    }
    fn at(data: &[[f32; 3]], w: usize, h: usize, x: f64, y: f64, c: usize) -> f32 { sample(data, w, &taps(kernel(), w, h, x, y), c) }

    #[test]
    fn the_centre_of_a_pixel_gives_that_pixel() {
        let (w, h) = (16, 12);
        let img = image(w, h, |x, y| ((x * 7 + y * 13) % 11) as f32 / 10.0);
        for (x, y) in [(0, 0), (5, 4), (15, 11), (8, 0), (0, 7)] {
            for c in 0..3 { assert!((at(&img, w, h, x as f64 + 0.5, y as f64 + 0.5, c) - img[y * w + x][c]).abs() < 1e-5, "({x}, {y}) colour {c}"); }
        }
    }

    #[test]
    fn a_flat_area_stays_flat_up_to_and_past_the_edge() {
        let (w, h) = (10, 8);
        let img = image(w, h, |_, _| 0.37);
        for (x, y) in [(0.2, 0.3), (4.5, 3.9), (9.9, 7.9), (-3.0, 2.0), (14.0, 20.0), (0.0, 0.0)] {
            assert!((at(&img, w, h, x, y, 0) - 0.37).abs() < 1e-5, "({x}, {y})");
        }
    }

    #[test]
    fn a_dark_edge_does_not_ring_below_zero() {
        let (w, h) = (24, 8);
        let img = image(w, h, |x, _| if x < 12 { 0.0 } else { 1.0 });
        for i in 0..200 { assert!(at(&img, w, h, 6.0 + i as f64 * 0.1, 4.2, 0) >= 0.0); }
    }

    #[test]
    fn a_half_pixel_shift_keeps_fine_detail_that_bilinear_would_take() {
        // a pattern with a period of 4 pixels, the kind of detail grain has: halfway between two pixels a bilinear sample
        // keeps 71 % of it (cos 45 degrees); Lanczos-3 keeps nearly all
        let (w, h) = (64, 8);
        let wave = |x: f64| 0.5 + 0.4 * (std::f64::consts::TAU * x / 4.0 + 0.5).sin();
        let img = image(w, h, |x, _| wave(x as f64 + 0.5) as f32);
        let (mut peak, mut count) = (0f32, 0);
        for x in 20..44 {
            let v = at(&img, w, h, x as f64 + 1.0, 4.5, 0);
            let truth = wave(x as f64 + 1.0) as f32;
            peak += (v - 0.5).abs() / (truth - 0.5).abs().max(0.05);
            count += 1;
        }
        let kept = peak / count as f32;
        assert!(kept > 0.9, "kept {kept:.3} of the detail");
    }
}
