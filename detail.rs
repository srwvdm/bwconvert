//! Detail: local contrast and sharpening of the finished picture, on its lightness (the 16-bit result after the tone curve).
//! Both are "the picture minus a blurred copy of itself, added back": local contrast with a wide blur (the tones of whole
//! areas move apart, as in a darkroom print made with a contrast mask), sharpening with a narrow one (edges and fine texture).
//! A flat area is changed by neither. The change is made on the lightness only and added to every colour channel alike, so
//! the colours keep their balance.
use crate::Settings;
use lightcraft_film::color::luminance;

/// The most one pixel's difference from its surroundings may count for in local contrast (0..1 of the tonal range): beyond that
/// it is cut off softly, so a strong edge (a window against the sky) does not get a halo.
const LOCAL_LIMIT: f32 = 0.2;
/// The difference from the blurred picture (0..1) at which sharpening with masking is at full strength: smaller differences
/// (grain, noise in a flat area) are sharpened less, edges fully.
const MASK_EDGE: f32 = 0.03;

/// Whether the settings ask for any detail work at all (a picture without is left exactly as it is).
pub fn is_on(s: &Settings) -> bool { s.local_contrast != 0.0 || s.sharpen > 0.0 }

/// Runs `f(row_index, row)` over the rows of a `w`-wide plane, spread over the threads.
fn par_rows(data: &mut [f32], w: usize, f: impl Fn(usize, &mut [f32]) + Sync) {
    let h = data.len() / w.max(1);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in data.chunks_mut(rows * w).enumerate() {
            let f = &f;
            sc.spawn(move || for (i, row) in chunk.chunks_mut(w).enumerate() { f(ci * rows + i, row) });
        }
    });
}

/// `a[i] = f(a[i], b[i])` for every pixel, spread over the threads.
fn par_zip(a: &mut [f32], b: &[f32], f: impl Fn(f32, f32) -> f32 + Sync) {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let n = a.len().div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in a.chunks_mut(n).enumerate() {
            let (f, b) = (&f, &b[ci * n..]);
            sc.spawn(move || for (v, bv) in chunk.iter_mut().zip(b) { *v = f(*v, *bv) });
        }
    });
}

/// A Gaussian blur of `sigma` pixels, calculated exactly (for a narrow one); the edge pixel is repeated beyond the edge.
fn gauss(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let r = (sigma * 3.0).ceil().max(1.0) as usize;
    let mut k: Vec<f32> = (0..=2 * r).map(|i| { let d = i as f32 - r as f32; (-d * d / (2.0 * sigma * sigma)).exp() }).collect();
    let sum: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= sum);
    let mut tmp = vec![0f32; w * h];
    par_rows(&mut tmp, w, |y, row| {
        let line = &src[y * w..][..w];
        for (x, o) in row.iter_mut().enumerate() {
            *o = k.iter().enumerate().map(|(j, kv)| kv * line[(x + j).saturating_sub(r).min(w - 1)]).sum();
        }
    });
    let mut out = vec![0f32; w * h];
    par_rows(&mut out, w, |y, row| {
        for (j, kv) in k.iter().enumerate() {
            let line = &tmp[(y + j).saturating_sub(r).min(h - 1) * w..][..w];
            for (o, v) in row.iter_mut().zip(line) { *o += kv * v; }
        }
    });
    out
}

/// The plane with every `f` x `f` block averaged to one pixel (`sw` x `sh` of them; blocks at the edge are smaller).
fn shrink(src: &[f32], w: usize, h: usize, f: usize, sw: usize, sh: usize) -> Vec<f32> {
    let mut out = vec![0f32; sw * sh];
    par_rows(&mut out, sw, |sy, row| {
        for (sx, o) in row.iter_mut().enumerate() {
            let (x0, y0) = (sx * f, sy * f);
            let (x1, y1) = ((x0 + f).min(w), (y0 + f).min(h));
            let mut sum = 0f32;
            for y in y0..y1 { for v in &src[y * w + x0..y * w + x1] { sum += v; } }
            *o = sum / ((x1 - x0) * (y1 - y0)) as f32;
        }
    });
    out
}

/// The shrunk plane enlarged again to `w` x `h`, smoothly (bilinear between the block centres).
fn enlarge(small: &[f32], sw: usize, sh: usize, f: usize, w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0f32; w * h];
    let inv = 1.0 / f as f32;
    par_rows(&mut out, w, |y, row| {
        let v = ((y as f32 + 0.5) * inv - 0.5).clamp(0.0, (sh - 1) as f32);
        let (y0, ty) = (v.floor() as usize, v.fract());
        let y1 = (y0 + 1).min(sh - 1);
        let (a, b) = (&small[y0 * sw..][..sw], &small[y1 * sw..][..sw]);
        for (x, o) in row.iter_mut().enumerate() {
            let u = ((x as f32 + 0.5) * inv - 0.5).clamp(0.0, (sw - 1) as f32);
            let (x0, tx) = (u.floor() as usize, u.fract());
            let x1 = (x0 + 1).min(sw - 1);
            *o = (a[x0] * (1.0 - tx) + a[x1] * tx) * (1.0 - ty) + (b[x0] * (1.0 - tx) + b[x1] * tx) * ty;
        }
    });
    out
}

/// A Gaussian blur of `sigma` pixels. A narrow one is calculated exactly; a wide one is smooth, so it is calculated on a copy
/// shrunk by whole blocks (a fraction of the work) and enlarged again.
fn blur(plane: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    if sigma <= 6.0 { return gauss(plane, w, h, sigma); }
    let f = (sigma / 3.0).floor() as usize;
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    enlarge(&gauss(&shrink(plane, w, h, f, sw, sh), sw, sh, sigma / f as f32), sw, sh, f, w, h)
}

/// `limit` x tanh(d / limit): d itself for a small d, never more than `limit` for a large one.
fn soft(d: f32, limit: f32) -> f32 { limit * (d / limit).tanh() }

fn to_16(v: f32) -> u16 { (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16 }

/// Local contrast and sharpening of a converted picture `w` x `h` (`step` = cut-out pixels per picture pixel: 1 at full size,
/// more for a reduced preview). Does nothing when the settings ask for neither.
///
/// * Local contrast: `local_contrast` (-100..100) at a radius of `local_radius` per cent of the picture's long side; the
///   radius is relative, so a preview shows what the full size will. It works most on the mid-tones.
/// * Sharpening: `sharpen` (0..300 %) at `sharpen_radius` pixels of the full-size picture; `sharpen_detail` (0..100) is how
///   much of a strong edge's overshoot is allowed (low = no halos), `sharpen_masking` (0..100) how much flat areas are spared.
///   Sharpening is judged at full size: on a reduced preview a radius under 0.4 pixel is left out.
pub fn apply(px: &mut [[u16; 3]], w: usize, h: usize, step: usize, gray: bool, s: &Settings) { apply_long(px, w, h, step, gray, s, w.max(h)) }

/// [`apply`] for a piece of a bigger picture: `long` is the long side of that whole picture, in pixels of `px` (the local contrast's radius is a share of it).
pub fn apply_long(px: &mut [[u16; 3]], w: usize, h: usize, step: usize, gray: bool, s: &Settings, long: usize) {
    if w == 0 || h == 0 || px.len() != w * h || !is_on(s) { return; }
    let light = |p: &[u16; 3]| if gray { p[0] as f32 / 65535.0 } else { luminance(p.map(|v| v as f32 / 65535.0)) };
    let before: Vec<f32> = px.iter().map(light).collect();
    let mut y = before.clone();
    if s.local_contrast != 0.0 {
        let sigma = (s.local_radius.clamp(0.1, 10.0) / 100.0 * long as f32).max(2.0);
        let amount = s.local_contrast.clamp(-100.0, 100.0) / 100.0;
        let wide = blur(&y, w, h, sigma);
        // the mid-tones count in full, deep shadows and bright highlights for less
        par_zip(&mut y, &wide, |v, b| v + amount * (0.3 + 0.7 * 4.0 * v.clamp(0.0, 1.0) * (1.0 - v.clamp(0.0, 1.0))) * soft(v - b, LOCAL_LIMIT));
    }
    let sigma = s.sharpen_radius.clamp(0.3, 5.0) / step.max(1) as f32;
    if s.sharpen > 0.0 && sigma >= 0.4 {
        let amount = s.sharpen.clamp(0.0, 300.0) / 100.0;
        let detail = (s.sharpen_detail.clamp(0.0, 100.0) / 100.0).powi(2);
        let limit = 0.04 + 0.96 * detail;
        let masking = s.sharpen_masking.clamp(0.0, 100.0) / 100.0;
        let narrow = blur(&y, w, h, sigma);
        par_zip(&mut y, &narrow, |v, b| {
            let d = v - b;
            let edge = (d.abs() / MASK_EDGE).min(1.0);
            let weight = 1.0 - masking + masking * edge * edge * (3.0 - 2.0 * edge);
            v + amount * weight * soft(d, limit)
        });
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let n = px.len().div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in px.chunks_mut(n).enumerate() {
            let (before, y) = (&before[ci * n..], &y[ci * n..]);
            sc.spawn(move || for (i, p) in chunk.iter_mut().enumerate() {
                if gray { let v = to_16(y[i]); *p = [v, v, v]; } else { let dy = y[i] - before[i]; *p = p.map(|c| to_16(c as f32 / 65535.0 + dy)); }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(local: f32, sharpen: f32) -> Settings { Settings { local_contrast: local, sharpen, ..Settings::default() } }

    /// A grey picture whose lightness is `f(x, y)` (0..1).
    fn grey(w: usize, h: usize, f: impl Fn(usize, usize) -> f32) -> Vec<[u16; 3]> {
        (0..w * h).map(|i| { let v = to_16(f(i % w, i / w)); [v, v, v] }).collect()
    }
    fn rms(a: &[[u16; 3]], b: &[[u16; 3]]) -> f64 { (a.iter().zip(b).map(|(p, q)| (p[0] as f64 - q[0] as f64).powi(2)).sum::<f64>() / a.len() as f64).sqrt() }

    #[test]
    fn nothing_asked_nothing_changed() {
        let (w, h) = (40, 30);
        let mut px = grey(w, h, |x, y| (x + y) as f32 / 80.0);
        let was = px.clone();
        apply(&mut px, w, h, 1, true, &Settings::default());
        assert_eq!(px, was);
    }

    #[test]
    fn a_flat_picture_stays_flat() {
        let (w, h) = (64, 48);
        for s in [settings(80.0, 0.0), settings(0.0, 150.0), settings(-60.0, 100.0)] {
            let mut px = grey(w, h, |_, _| 0.4);
            let was = px.clone();
            apply(&mut px, w, h, 1, true, &s);
            assert!(rms(&px, &was) < 2.0, "{s:?}");
        }
    }

    #[test]
    fn sharpening_makes_an_edge_steeper_and_leaves_the_far_sides() {
        let (w, h) = (64, 16);
        let mut px = grey(w, h, |x, _| 0.3 + 0.4 * (((x as f32 - 31.5) / 3.0).tanh() * 0.5 + 0.5));
        let was = px.clone();
        apply(&mut px, w, h, 1, true, &Settings { sharpen: 100.0, sharpen_radius: 1.5, sharpen_detail: 100.0, ..Settings::default() });
        let row = |p: &[[u16; 3]], x: usize| p[8 * w + x][0] as i32;
        // the steepest step across the edge became larger, the flat sides did not move
        let steep = |p: &[[u16; 3]]| (28..36).map(|x| (row(p, x + 1) - row(p, x)).abs()).max().unwrap();
        assert!(steep(&px) > steep(&was) + 600, "{} against {}", steep(&px), steep(&was));
        assert!((row(&px, 4) - row(&was, 4)).abs() < 40 && (row(&px, 59) - row(&was, 59)).abs() < 40);
    }

    #[test]
    fn low_detail_keeps_an_edge_from_overshooting() {
        let (w, h) = (64, 16);
        let step = |x: usize, _| if x < 32 { 0.2 } else { 0.8 };
        let top = |detail: f32| {
            let mut px = grey(w, h, step);
            apply(&mut px, w, h, 1, true, &Settings { sharpen: 150.0, sharpen_radius: 1.5, sharpen_detail: detail, ..Settings::default() });
            (32..40).map(|x| px[8 * w + x][0]).max().unwrap() as i32 - to_16(0.8) as i32
        };
        assert!(top(0.0) < top(100.0), "{} against {}", top(0.0), top(100.0));
        // the overshoot can not be more than the amount (1.5) times the lowest limit (0.04 of the tonal range)
        assert!(top(0.0) <= (1.5 * 0.04 * 65535.0) as i32 + 2, "overshoot {}", top(0.0));
    }

    #[test]
    fn masking_spares_fine_grain_in_a_flat_area() {
        let (w, h) = (64, 64);
        let grain = |x: usize, y: usize| 0.5 + 0.004 * (((x * 7 + y * 13) % 5) as f32 - 2.0);
        let spread = |masking: f32| {
            let mut px = grey(w, h, grain);
            let was = px.clone();
            apply(&mut px, w, h, 1, true, &Settings { sharpen: 200.0, sharpen_radius: 1.0, sharpen_detail: 100.0, sharpen_masking: masking, ..Settings::default() });
            rms(&px, &was)
        };
        assert!(spread(100.0) < spread(0.0) * 0.6, "{} against {}", spread(100.0), spread(0.0));
    }

    #[test]
    fn local_contrast_moves_the_mid_tones_of_two_areas_apart() {
        let (w, h) = (200, 100);
        let mut px = grey(w, h, |x, _| if x < 100 { 0.42 } else { 0.58 });
        apply(&mut px, w, h, 1, true, &Settings { local_contrast: 80.0, local_radius: 3.0, ..Settings::default() });
        // near the seam (within the blur's reach: sigma is 6 pixels) the two sides lie further apart than they did; far from it
        // nothing changes
        let (dark, light) = (px[50 * w + 96][0] as i32, px[50 * w + 104][0] as i32);
        assert!(light - dark > to_16(0.58) as i32 - to_16(0.42) as i32 + 1000, "{dark} {light}");
        assert_eq!(px[50 * w + 20][0], to_16(0.42));
    }

    #[test]
    fn colour_keeps_its_balance_and_only_its_lightness_moves() {
        let (w, h) = (40, 40);
        let mut px: Vec<[u16; 3]> = (0..w * h).map(|i| { let v = if (i % w) < 20 { 0.3 } else { 0.7 }; [to_16(v), to_16(v * 0.8), to_16(v * 0.6)] }).collect();
        let was = px.clone();
        apply(&mut px, w, h, 1, false, &Settings { sharpen: 100.0, sharpen_radius: 1.0, ..Settings::default() });
        let i = 20 * w + 19;
        let (a, b) = (px[i], was[i]);
        let moved = [a[0] as i32 - b[0] as i32, a[1] as i32 - b[1] as i32, a[2] as i32 - b[2] as i32];
        assert!(moved.iter().all(|m| (m - moved[0]).abs() < 4), "{moved:?}");
    }

    #[test]
    fn a_reduced_preview_leaves_out_a_radius_it_can_not_show() {
        let (w, h) = (32, 32);
        let mut px = grey(w, h, |x, _| if x < 16 { 0.3 } else { 0.7 });
        let was = px.clone();
        apply(&mut px, w, h, 4, true, &Settings { sharpen: 100.0, sharpen_radius: 1.0, ..Settings::default() });
        assert_eq!(px, was);
    }
}
