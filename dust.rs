//! Dust removal on the scan, before the conversion. Dust on a negative blocks light, so in the scan it is a small, soft,
//! round spot darker than its surroundings. The detector is LightCraft's "Find Dust Spots" (a blurred copy gives the
//! surroundings, the darkening must stand out from the local texture, blobs must be small and round), run on the
//! scan's green channel; the repair is LightCraft's content-aware inpainting on a small window around each spot.
use lightcraft_inpaint::{CompleteParams, complete, membrane_fill};
use lightcraft_raster::{Plane, blur::gaussian};

/// How a hand-picked spot is repaired.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    /// Filled in from what lies around it (content-aware), with the grain of the film laid over it.
    #[default]
    Remove,
    /// Texture of another place (the source), with the tone of the surroundings of the spot.
    Heal,
    /// The pixels of another place (the source), as they are.
    Clone,
}

fn default_feather() -> f32 { 50.0 }
fn default_opacity() -> f32 { 100.0 }

/// A spot in scan pixels: centre, radius, and how much darker it is (0..1; 1 for a hand-picked one). A hand-picked spot also
/// says how it is repaired: the `mode`, for heal and clone the centre of the `src` (source) it takes from (a spot of those
/// modes without one is filled in like [`Mode::Remove`]), the softness of its `feather` edge (0..100) and its `opacity` (0..100).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub strength: f32,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub src: Option<(f32, f32)>,
    #[serde(default = "default_feather")]
    pub feather: f32,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
}

impl Spot {
    pub fn new(x: f32, y: f32, r: f32, strength: f32) -> Spot { Spot { x, y, r, strength, mode: Mode::Remove, src: None, feather: 50.0, opacity: 100.0 } }

    /// The same spot with its points (centre and source) moved by `f` (from scan pixels to cut-out pixels and back).
    pub fn mapped(&self, f: impl Fn(f32, f32) -> (f32, f32)) -> Spot {
        let (x, y) = f(self.x, self.y);
        Spot { x, y, src: self.src.map(|(sx, sy)| f(sx, sy)), ..*self }
    }
}

/// Edge sharpness of a spot: how steeply it darkens at its border, in units of its radius (dust has a crisp edge, a
/// highlight or out-of-focus blob a soft one). Filled in by [`find`] for the debug print only.

const MAX_SPOTS: usize = 600;
/// Smallest surrounding brightness (0..1 of the scan's light end) in which small specks are looked for.
const MIN_SURROUND: f32 = 0.78;
/// A lower limit for the proposals of the learned judge: dust also shows on a mid-grey part of the scan (a grey sky), where a crisp dark
/// speck is as clear as on a light one.
pub const GREY_SURROUND: f32 = 0.45;
/// Minimum edge sharpness (see the debug print in [`find_with_surround`]) for spots removed without asking, and for proposals.
const AUTO_MIN_SHARP: f32 = 2.0;
const SUGGEST_MIN_SHARP: f32 = 0.9;

/// A display-like luminance (0..1) of the scan's green channel at reduced size, so the detector's thresholds mean
/// what they do on a rendered picture.
fn luminance(buf: &[[f32; 3]], w: usize, h: usize, f: usize) -> Plane {
    let (pw, ph) = (w / f, h / f);
    let mut sample: Vec<f32> = buf.iter().step_by(97).map(|p| p[1]).collect();
    sample.sort_by(|a, b| a.total_cmp(b));
    let top = sample[sample.len() * 995 / 1000].max(1e-4);
    Plane::from_fn(pw, ph, |x, y| {
        let mut s = 0.0;
        for dy in 0..f { for dx in 0..f { s += buf[(y * f + dy) * w + x * f + dx][1]; } }
        (s / (f * f) as f32 / top).clamp(0.0, 1.0).sqrt()
    })
}

/// `sensitivity` 0..100 (higher finds fainter spots).
/// Dust spots in a scan, looked for in surroundings down to `surround` (0..1 of the scan's light end; normally [`MIN_SURROUND`]).
pub fn find_with_surround(buf: &[[f32; 3]], w: usize, h: usize, sensitivity: f32, min_sharp: f32, surround: f32) -> Vec<Spot> {
    if w < 64 || h < 64 { return Vec::new(); }
    let f = (w.max(h) / 3500).max(1);
    let l = luminance(buf, w, h, f);
    let (pw, ph) = (l.width, l.height);
    let long = pw.max(ph) as f32;
    let around = gaussian(&l, (0.012 * long).max(2.0));
    let detail = Plane::from_fn(pw, ph, |x, y| (l.data[y * pw + x] - around.data[y * pw + x]).abs());
    let texture = gaussian(&detail, (0.02 * long).max(3.0));
    let min_dark = 0.03 - 0.022 * (sensitivity / 100.0).clamp(0.0, 1.0);
    let dark: Vec<f32> = (0..pw * ph).map(|i| (around.data[i] - l.data[i]).max(0.0)).collect();
    // dust only shows against a light part of the scan (a dark part of the picture); a small bright reflection in a
    // light part of the picture looks just like it and is not dust
    let ms = surround;
    let candidate = |i: usize| dark[i] > min_dark && dark[i] > 3.0 * texture.data[i] && l.data[i] > 0.08 && around.data[i] > ms;
    // gradient magnitude of the picture itself (steepness of edges)
    let grad = |x: usize, y: usize| -> f32 {
        let at = |xx: usize, yy: usize| l.data[yy.min(ph - 1) * pw + xx.min(pw - 1)];
        let (gx, gy) = (at(x + 1, y) - at(x.saturating_sub(1), y), at(x, y + 1) - at(x, y.saturating_sub(1)));
        (gx * gx + gy * gy).sqrt() / 2.0
    };
    let mut seen = vec![false; pw * ph];
    let mut out = Vec::new();
    let (rmin, rmax) = (0.0015 * long, 0.02 * long);
    for start in 0..pw * ph {
        if seen[start] || !candidate(start) { continue; }
        let mut stack = vec![start];
        seen[start] = true;
        let (mut n, mut sx, mut sy, mut peak) = (0usize, 0.0f64, 0.0f64, 0.0f32);
        let (mut edge_sum, mut edge_n) = (0.0f32, 0usize);
        let (mut x0, mut x1, mut y0, mut y1) = (pw, 0, ph, 0);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % pw, i / pw);
            n += 1;
            sx += x as f64;
            sy += y as f64;
            peak = peak.max(dark[i]);
            if [i.wrapping_sub(1), i + 1, i.wrapping_sub(pw), i + pw].iter().any(|&j| j >= pw * ph || !candidate(j)) { edge_sum += grad(x, y); edge_n += 1; }
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            if n > (rmax * rmax * 4.0) as usize { break; } // too big to be dust
            for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(pw), i + pw] {
                if j < pw * ph && !seen[j] && (j % pw).abs_diff(x) <= 1 && candidate(j) { seen[j] = true; stack.push(j); }
            }
        }
        let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
        let r = bw.max(bh) / 2.0;
        let round = bw.max(bh) / bw.min(bh) <= 1.8 && n as f32 >= 0.45 * bw * bh;
        let sharp = if edge_n > 0 && peak > 0.0 { edge_sum / edge_n as f32 / peak * r } else { 0.0 };
        if std::env::var("NEGDEBUG_DUST").is_ok() && r >= rmin && r <= rmax && round { eprintln!("spot x {:.0} y {:.0} r {:.0} strength {:.2} sharpness {:.2}", (sx as f32 / n as f32 + 0.5) * f as f32, (sy as f32 / n as f32 + 0.5) * f as f32, r * f as f32, peak, sharp); }
        if r >= rmin && r <= rmax && round && sharp >= min_sharp {
            out.push(Spot::new((sx as f32 / n as f32 + 0.5) * f as f32, (sy as f32 / n as f32 + 0.5) * f as f32, r * f as f32, peak));
        }
    }
    out.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    out.truncate(MAX_SPOTS);
    out
}

/// Small, crisp, nearly opaque specks (a few pixels across) at full resolution: much darker than a small neighbourhood
/// and than the local grain. The larger-blob detector above ignores them.
pub fn find_specks_surround(buf: &[[f32; 3]], w: usize, h: usize, sensitivity: f32, surround: f32) -> Vec<Spot> {
    if w < 64 || h < 64 { return Vec::new(); }
    let l = luminance(buf, w, h, 1);
    let around = gaussian(&l, 6.0);
    let detail = Plane::from_fn(w, h, |x, y| (l.data[y * w + x] - around.data[y * w + x]).abs());
    let texture = gaussian(&detail, 12.0);
    // higher sensitivity: fainter specks (less dark in absolute terms, less dark relative to the surroundings, and
    // standing out less from the grain)
    let q = (sensitivity / 100.0).clamp(0.0, 1.0);
    let (thr, rel, grain) = (0.10 - 0.075 * q, 0.55 + 0.30 * q, 4.0 - 1.6 * q);
    // a speck only shows (and only matters) on a light part of the scan, which is a dark part of the picture; on mid
    // and dark parts of the scan it can't be told from grain and texture
    let ms = surround;
    let candidate = |i: usize| { let (a, v) = (around.data[i], l.data[i]); a > ms && a - v > thr && v < rel * a && a - v > grain * texture.data[i] };
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for start in 0..w * h {
        if seen[start] || !candidate(start) { continue; }
        let mut stack = vec![start];
        seen[start] = true;
        let (mut n, mut sx, mut sy, mut peak) = (0usize, 0.0f64, 0.0f64, 0.0f32);
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
        let mut too_big = false;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            n += 1;
            sx += x as f64;
            sy += y as f64;
            peak = peak.max(around.data[i] - l.data[i]);
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            if n > 600 { too_big = true; break; }
            for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(w), i + w] {
                if j < w * h && !seen[j] && (j % w).abs_diff(x) <= 1 && candidate(j) { seen[j] = true; stack.push(j); }
            }
        }
        let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
        if too_big || bw.max(bh) > 18.0 || n < 2 || bw.max(bh) / bw.min(bh) > 3.0 { continue; }
        out.push(Spot::new(sx as f32 / n as f32 + 0.5, sy as f32 / n as f32 + 0.5, bw.max(bh) / 2.0 + 1.0, peak));
    }
    out.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    out.truncate(MAX_SPOTS);
    out
}

/// Spots to propose: the blobs and the small specks, minus specks that lie inside a blob.
pub fn find(buf: &[[f32; 3]], w: usize, h: usize, sensitivity: f32) -> Vec<Spot> { combine(buf, w, h, sensitivity, SUGGEST_MIN_SHARP) }

/// Spots to propose, looked for in surroundings down to the given brightness (see [`GREY_SURROUND`]).
pub fn find_surround(buf: &[[f32; 3]], w: usize, h: usize, sensitivity: f32, surround: f32) -> Vec<Spot> { combine_surround(buf, w, h, sensitivity, SUGGEST_MIN_SHARP, surround) }

/// Proposals judged by the learned model ([`crate::dustclass`]): every spot the finders can make, also in the grey parts of the scan,
/// is looked at in its surroundings and kept when the model finds it likely enough to be dust. A higher `sensitivity` (0..100) lets less
/// likely ones through. `quiet_only` keeps only spots on quiet film (a smooth sky, where dust shows at once and where the judge is most
/// sure). The `strength` of a spot is the model's score, and the best come first.
pub fn find_ranked(buf: &[[f32; 3]], w: usize, h: usize, sensitivity: f32, quiet_only: bool) -> Vec<Spot> {
    let mut cands = combine_surround(buf, w, h, 100.0, SUGGEST_MIN_SHARP, GREY_SURROUND);
    let at: Vec<(f32, f32)> = cands.iter().map(|s| (s.x, s.y)).collect();
    let judged = crate::dustclass::judge(buf, w, h, &at);
    let keep = 0.95 - 0.75 * (sensitivity / 100.0).clamp(0.0, 1.0);
    let mut it = judged.into_iter();
    cands.retain_mut(|s| { let (score, rough) = it.next().unwrap_or((0.0, f32::MAX)); s.strength = score; score >= keep && (!quiet_only || rough < crate::dustclass::QUIET) });
    cands.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    cands
}

/// Spots that can be removed without asking: only crisp ones (a highlight or an out-of-focus blob is soft).
pub fn find_sure(buf: &[[f32; 3]], w: usize, h: usize, sensitivity: f32) -> Vec<Spot> { combine(buf, w, h, sensitivity, AUTO_MIN_SHARP) }

fn combine(buf: &[[f32; 3]], w: usize, h: usize, sensitivity: f32, min_sharp: f32) -> Vec<Spot> { combine_surround(buf, w, h, sensitivity, min_sharp, MIN_SURROUND) }

/// The blobs and the small specks, minus specks that lie inside a blob, looked for down to the given surrounding brightness.
pub fn combine_surround(buf: &[[f32; 3]], w: usize, h: usize, sensitivity: f32, min_sharp: f32, surround: f32) -> Vec<Spot> {
    let mut out = find_with_surround(buf, w, h, sensitivity, min_sharp, surround);
    let blobs = out.clone();
    for sp in find_specks_surround(buf, w, h, sensitivity, surround) {
        if !blobs.iter().any(|b| (b.x - sp.x).hypot(b.y - sp.y) < b.r + sp.r) { out.push(sp); }
    }
    out.truncate(MAX_SPOTS);
    out
}

/// The part of a spot the repair works on: the brush radius plus what its feather adds.
fn hole_radius(s: &Spot) -> f32 { s.r * (1.0 + s.feather.clamp(0.0, 100.0) / 100.0) + 2.0 }

/// The repaired pixels of one spot: a window around it is inpainted (content-aware, with a smooth fill as fallback), or,
/// for heal and clone with a source, taken from the source.
fn patch(buf: &[[f32; 3]], w: usize, h: usize, s: &Spot) -> Vec<(usize, [f32; 3])> {
    let hole_r = hole_radius(s);
    let m = reach(s) as usize;
    let (cx, cy) = (s.x as isize, s.y as isize);
    let x0 = (cx - m as isize).clamp(0, w as isize - 1) as usize;
    let y0 = (cy - m as isize).clamp(0, h as isize - 1) as usize;
    let x1 = ((cx + m as isize) as usize).min(w - 1);
    let y1 = ((cy + m as isize) as usize).min(h - 1);
    let (ww, wh) = (x1 - x0 + 1, y1 - y0 + 1);
    if ww < 8 || wh < 8 { return Vec::new(); }
    let img: Vec<f32> = (0..wh).flat_map(|y| (0..ww).flat_map(move |x| buf[(y0 + y) * w + x0 + x])).collect();
    let hole: Vec<bool> = (0..wh).flat_map(|y| (0..ww).map(move |x| {
        let (dx, dy) = ((x0 + x) as f32 - s.x, (y0 + y) as f32 - s.y);
        dx * dx + dy * dy <= hole_r * hole_r
    })).collect();
    let filled = match (s.mode, s.src) {
        (Mode::Heal | Mode::Clone, Some((sx, sy))) => {
            let (dx, dy) = ((sx - s.x).round() as i32, (sy - s.y).round() as i32);
            let src = from_source(buf, w, h, (x0, y0), (ww, wh), (dx, dy));
            if s.mode == Mode::Heal { heal_fill(&img, &src, ww, wh, &hole) } else { src }
        }
        _ => {
            let mut filled = complete(ww, wh, 3, &img, &hole, &CompleteParams::default()).unwrap_or_else(|| membrane_fill(ww, wh, 3, &img, &hole));
            add_grain(&img, ww, wh, &hole, &mut filled);
            filled
        }
    };
    // the repair fades out over the outer part of the hole, so no ring shows where it meets the original
    let core = (s.r + 1.0).min(hole_r - 0.5);
    let opacity = (s.opacity / 100.0).clamp(0.0, 1.0);
    (0..ww * wh).filter(|&i| hole[i]).map(|i| {
        let (px, py) = (x0 + i % ww, y0 + i / ww);
        let d = (((px as f32 - s.x).powi(2) + (py as f32 - s.y).powi(2))).sqrt();
        let t = ((hole_r - d) / (hole_r - core).max(1.0)).clamp(0.0, 1.0);
        let a = t * t * (3.0 - 2.0 * t) * opacity;
        let old = buf[py * w + px];
        (py * w + px, [0, 1, 2].map(|k| old[k] * (1.0 - a) + filled[i * 3 + k] * a))
    }).collect()
}

/// The pixels of a window (`at` = its corner, `size`) as they are `offset` further on in the picture; outside it the edge
/// is repeated.
fn from_source(buf: &[[f32; 3]], w: usize, h: usize, at: (usize, usize), size: (usize, usize), offset: (i32, i32)) -> Vec<f32> {
    (0..size.1).flat_map(|y| (0..size.0).flat_map(move |x| {
        let sx = ((at.0 + x) as i32 + offset.0).clamp(0, w as i32 - 1) as usize;
        let sy = ((at.1 + y) as i32 + offset.1).clamp(0, h as i32 - 1) as usize;
        buf[sy * w + sx]
    })).collect()
}

/// The mean of the values (per channel) over a (2 `rad` + 1) square, counting only the pixels `valid` marks.
fn masked_mean(data: &[f32], valid: &[bool], ww: usize, wh: usize, rad: usize) -> Vec<f32> {
    let n = ww * wh;
    let (mut sum, mut cnt) = (vec![0f32; n * 3], vec![0f32; n]);
    // along x, then along y
    let (mut tmp, mut tcnt) = (vec![0f32; n * 3], vec![0f32; n]);
    for y in 0..wh { for x in 0..ww {
        for xx in x.saturating_sub(rad)..=(x + rad).min(ww - 1) {
            let j = y * ww + xx;
            if valid[j] { tcnt[y * ww + x] += 1.0; for k in 0..3 { tmp[(y * ww + x) * 3 + k] += data[j * 3 + k]; } }
        }
    } }
    for y in 0..wh { for x in 0..ww {
        for yy in y.saturating_sub(rad)..=(y + rad).min(wh - 1) {
            let j = yy * ww + x;
            cnt[y * ww + x] += tcnt[j];
            for k in 0..3 { sum[(y * ww + x) * 3 + k] += tmp[j * 3 + k]; }
        }
    } }
    (0..n * 3).map(|i| if cnt[i / 3] > 0.0 { sum[i] / cnt[i / 3] } else { 0.0 }).collect()
}

/// Heal: the texture of `src` (the window's pixels taken from the source place) with the tone of the surroundings of the
/// hole. How the surroundings differ from the source is a ratio per channel, measured outside the hole and carried into it
/// as smoothly as possible; multiplying the source by it keeps its grain and makes its edge meet the picture.
fn heal_fill(img: &[f32], src: &[f32], ww: usize, wh: usize, hole: &[bool]) -> Vec<f32> {
    let n = ww * wh;
    let known: Vec<bool> = hole.iter().map(|h| !h).collect();
    let all = vec![true; n];
    let (m_img, m_src) = (masked_mean(img, &known, ww, wh, 3), masked_mean(src, &all, ww, wh, 3));
    let ratio: Vec<f32> = (0..n * 3).map(|i| if hole[i / 3] { 1.0 } else { (m_img[i] / m_src[i].max(1e-4)).clamp(0.25, 4.0) }).collect();
    let smooth = membrane_fill(ww, wh, 3, &ratio, hole);
    (0..n * 3).map(|i| src[i] * smooth[i]).collect()
}

/// A good place to take a heal or clone from for a spot at (`cx`, `cy`) with radius `r`, in the pixels of the grey picture
/// `luma` (`w` x `h`): near it, with about the same brightness and grain around it, and itself clean (no speck, no edge).
/// Returns the centre of that place, or None when nothing fits inside the picture.
pub fn pick_source(luma: &[u8], w: usize, h: usize, cx: f32, cy: f32, r: f32) -> Option<(f32, f32)> {
    if luma.len() != w * h || w < 8 || h < 8 { return None; }
    let r = r.max(2.0);
    let outer = r * 1.5 + 2.0;
    // what a place looks like: the mean and spread of its disc, and its worst speck
    let stats = |x: f32, y: f32, rad: f32, from: f32| -> Option<(f32, f32, f32)> {
        let (x0, x1, y0, y1) = ((x - rad).floor() as i32, (x + rad).ceil() as i32, (y - rad).floor() as i32, (y + rad).ceil() as i32);
        if x0 < 0 || y0 < 0 || x1 >= w as i32 || y1 >= h as i32 { return None; }
        let v: Vec<f32> = (y0..=y1).flat_map(|yy| (x0..=x1).map(move |xx| (xx, yy))).filter(|&(xx, yy)| { let d = ((xx as f32 - x).powi(2) + (yy as f32 - y).powi(2)).sqrt(); d <= rad && d >= from }).map(|(xx, yy)| luma[yy as usize * w + xx as usize] as f32).collect();
        if v.is_empty() { return None; }
        let m = v.iter().sum::<f32>() / v.len() as f32;
        let sd = (v.iter().map(|a| (a - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt();
        let worst = v.iter().map(|a| (a - m).abs()).fold(0.0f32, f32::max);
        Some((m, sd, worst))
    };
    // the surroundings of the spot (a ring just outside it) are what a source has to look like
    let (ring_m, ring_sd, _) = stats(cx, cy, outer + (r * 0.6).max(6.0), outer)?;
    let mut best: Option<(f32, (f32, f32))> = None;
    for scale in [2.6f32, 3.6, 5.0, 7.0, 10.0] {
        let d = r * scale + 10.0;
        for k in 0..16 {
            let a = k as f32 * std::f32::consts::TAU / 16.0 + scale * 0.3;
            let (x, y) = (cx + d * a.cos(), cy + d * a.sin());
            let Some((m, sd, worst)) = stats(x, y, outer, 0.0) else { continue };
            let cost = (m - ring_m).abs() / 255.0 * 3.0 + (sd - ring_sd).abs() / 255.0 * 4.0 + worst / 255.0 * 1.5 + d / (r * 20.0 + 100.0) * 0.1;
            if best.is_none_or(|b| cost < b.0) { best = Some((cost, (x, y))); }
        }
    }
    best.map(|b| b.1)
}

/// Film grain back into a repaired area. The fill (patches voted together) is smooth, and a smooth grey patch in a grainy
/// picture shows at once. So the grain of clean places close by is laid over it: the difference between the pixels there and
/// their local average, as a relative change (grain follows the level). Every pixel of the hole takes it from the nearest place
/// that has no dust or hole in it, and keeps the offset of the pixel next to it as long as that still lands on clean film
/// (neighbours take neighbouring grain, so its clumps stay together); a source that is no grain (an edge, a speck: its change is far above the grain of the film there) is
/// skipped. Taking the offset per pixel instead of one for the whole hole matters for a long hole (a hair, a scratch, a line of
/// spots): no single shift of it lies wholly on clean film, and then the repair had no grain at all.
/// `img` and `filled` are the window's pixels (3 values each), `hole` what was filled.
fn add_grain(img: &[f32], ww: usize, wh: usize, hole: &[bool], filled: &mut [f32]) {
    let n = ww * wh;
    // the local average (a 7 x 7 box) of every channel
    let mut mean = vec![0f32; n * 3];
    for ch in 0..3 {
        let mut tmp = vec![0f32; n];
        for y in 0..wh { for x in 0..ww {
            let (a, b) = (x.saturating_sub(3), (x + 3).min(ww - 1));
            let s: f32 = (a..=b).map(|xx| img[(y * ww + xx) * 3 + ch]).sum();
            tmp[y * ww + x] = s / (b - a + 1) as f32;
        } }
        for y in 0..wh { for x in 0..ww {
            let (a, b) = (y.saturating_sub(3), (y + 3).min(wh - 1));
            let s: f32 = (a..=b).map(|yy| tmp[yy * ww + x]).sum();
            mean[(y * ww + x) * 3 + ch] = s / (b - a + 1) as f32;
        } }
    }
    // where the pixels are not to be taken from: the hole and a margin of 4 pixels round it
    let mut blocked = hole.to_vec();
    for y in 0..wh { for x in 0..ww {
        if !hole[y * ww + x] { continue; }
        for dy in -4i32..=4 { for dx in -4i32..=4 {
            let (nx, ny) = (x as i32 + dx, y as i32 + dy);
            if nx >= 0 && ny >= 0 && (nx as usize) < ww && (ny as usize) < wh { blocked[ny as usize * ww + nx as usize] = true; }
        } }
    } }
    let members: Vec<usize> = (0..n).filter(|&i| hole[i]).collect();
    if members.is_empty() { return; }
    let rel = |i: usize, ch: usize| -> f32 { let m = mean[i * 3 + ch].max(1e-4); ((img[i * 3 + ch] / m) - 1.0).clamp(-0.8, 0.8) };
    // the grain of the film here: the robust spread of the change over the clean pixels (an edge or a speck does not count)
    let clean: Vec<usize> = (0..n).filter(|&i| !blocked[i]).collect();
    if clean.len() < 16 { return; }
    let mut mags: Vec<f32> = clean.iter().map(|&i| rel(i, 1).abs()).collect();
    mags.sort_by(|a, b| a.total_cmp(b));
    let sigma = (mags[mags.len() / 2] * 1.4826).max(1e-4);
    let limit_rel = 3.5 * sigma;
    // the offsets, nearest first (16 directions at growing distances, turned a little at every distance)
    let reach = ww.max(wh) as f32;
    let mut offsets: Vec<(i32, i32)> = Vec::new();
    let (mut d, mut ring) = (6.0f32, 0usize);
    while d <= reach {
        for k in 0..16 {
            let a = k as f32 * std::f32::consts::TAU / 16.0 + ring as f32 * 0.37;
            offsets.push(((d * a.cos()).round() as i32, (d * a.sin()).round() as i32));
        }
        d *= 1.3;
        ring += 1;
    }
    // First, one shift for the whole hole, as long as there is one that lands every pixel on clean film: the grain then comes from one
    // piece of film and is as clumpy as it was (this is what a spot or a short mark gets). The nearest distance with such a shift
    // wins, and of the shifts at that distance the one with the quietest grain.
    {
        let limit = reach / 2.0;
        let mut d = 6.0f32;
        while d <= limit {
            let mut best: Option<(f32, i32, i32)> = None;
            for k in 0..16 {
                let a = k as f32 * std::f32::consts::TAU / 16.0;
                let (dx, dy) = ((d * a.cos()).round() as i32, (d * a.sin()).round() as i32);
                let mut score = 0.0f32;
                let ok = members.iter().all(|&i| {
                    let (sx, sy) = ((i % ww) as i32 + dx, (i / ww) as i32 + dy);
                    if sx < 0 || sy < 0 || sx as usize >= ww || sy as usize >= wh { return false; }
                    let s = sy as usize * ww + sx as usize;
                    score += rel(s, 1).abs();
                    !blocked[s] && rel(s, 1).abs() <= limit_rel
                });
                if ok && best.is_none_or(|b| score < b.0) { best = Some((score, dx, dy)); }
            }
            if let Some((_, dx, dy)) = best {
                for &i in &members {
                    let s = ((i / ww) as i32 + dy) as usize * ww + ((i % ww) as i32 + dx) as usize;
                    for ch in 0..3 { filled[i * 3 + ch] *= 1.0 + rel(s, ch); }
                }
                return;
            }
            d *= 1.3;
        }
    }
    // None: a long hole (a hair, a scratch) has no such shift. Every pixel then takes its own, and `members` runs in raster order: a pixel first tries the offsets of the pixels left of it and above it, so a stretch of the
    // hole takes its grain from one stretch of film (the clumps stay whole); only where that offset no longer lands on usable
    // film, the list is walked again
    let mut offset_of: Vec<Option<(i32, i32)>> = vec![None; n];
    for &i in &members {
        let (x, y) = ((i % ww) as i32, (i / ww) as i32);
        let usable = |(dx, dy): (i32, i32)| -> Option<usize> {
            let (sx, sy) = (x + dx, y + dy);
            if sx < 0 || sy < 0 || sx as usize >= ww || sy as usize >= wh { return None; }
            let s = sy as usize * ww + sx as usize;
            (!blocked[s] && rel(s, 1).abs() <= limit_rel).then_some(s)
        };
        let nearby = [if x > 0 { offset_of[i - 1] } else { None }, if y > 0 { offset_of[i - ww] } else { None }, if y > 0 && x + 1 < ww as i32 { offset_of[i - ww + 1] } else { None }];
        let chosen = nearby.into_iter().flatten().find_map(|o| usable(o).map(|s| (o, s))).or_else(|| offsets.iter().find_map(|&o| usable(o).map(|s| (o, s))));
        // nothing near is usable (a hole that fills the window): any clean pixel of the window, picked by a hash of the position
        let s = match chosen {
            Some((o, s)) => { offset_of[i] = Some(o); s }
            None => clean[(i.wrapping_mul(2654435761)) % clean.len()],
        };
        for ch in 0..3 { filled[i * 3 + ch] *= 1.0 + rel(s, ch); }
    }
}

/// Removes the dust from a scan area in place; returns how many spots were repaired.
pub fn remove(buf: &mut [[f32; 3]], w: usize, h: usize, sensitivity: f32) -> usize {
    let spots = find_sure(buf, w, h, sensitivity);
    remove_spots(buf, w, h, &spots)
}

/// The window a spot's repair reads and writes: half its side, in pixels.
fn reach(s: &Spot) -> f32 { ((hole_radius(s) * 3.0) as usize).max(24) as f32 }

/// Repairs the given spots (centre and radius in pixels of `buf`) in place; returns how many were repaired.
///
/// A repair reads the pixels around its spot, so spots whose windows touch must be repaired one after the other, each on
/// the result of the one before (otherwise the second would copy the first one's dust and write over its repair). Spots
/// that don't touch are independent: they are grouped in waves, and each wave runs on all cores.
pub fn remove_spots(buf: &mut [[f32; 3]], w: usize, h: usize, spots: &[Spot]) -> usize {
    let spots: Vec<Spot> = spots.iter().copied().filter(|s| s.x >= 0.0 && s.y >= 0.0 && s.x < w as f32 && s.y < h as f32 && s.r > 0.5).collect();
    if spots.is_empty() { return 0; }
    // wave of a spot = one more than the latest wave of an earlier spot it touches (order is kept where it matters)
    let mut wave = vec![0usize; spots.len()];
    for i in 0..spots.len() {
        for j in 0..i {
            let m = reach(&spots[i]) + reach(&spots[j]);
            if (spots[i].x - spots[j].x).abs() < m && (spots[i].y - spots[j].y).abs() < m { wave[i] = wave[i].max(wave[j] + 1); }
        }
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    for round in 0..=wave.iter().copied().max().unwrap_or(0) {
        let todo: Vec<&Spot> = spots.iter().zip(&wave).filter(|(_, wv)| **wv == round).map(|(s, _)| s).collect();
        if todo.is_empty() { continue; }
        let per = todo.len().div_ceil(threads.min(todo.len()));
        let read: &[[f32; 3]] = buf;
        let patches: Vec<Vec<(usize, [f32; 3])>> = std::thread::scope(|sc| {
            let jobs: Vec<_> = todo.chunks(per).map(|chunk| sc.spawn(move || chunk.iter().flat_map(|s| patch(read, w, h, s)).collect::<Vec<_>>())).collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).collect()
        });
        for p in patches { for (i, v) in p { buf[i] = v; } }
    }
    spots.len()
}


/// A hair or a scratch: the pixels it covers (x, y) in the pixels of the picture it was found in.
#[derive(Clone, Debug)]
pub struct Hair { pub px: Vec<(u32, u32)>, pub strength: f32 }

const HAIR_WINDOW_PAD: usize = 24;
const HAIR_CHUNK: usize = 96;
const MAX_HAIRS: usize = 150;
/// A hair is at least this long (pixels), and lies on quiet film: busy picture detail around it makes a thin dark line
/// just as likely a twig as a hair.
const HAIR_MIN_LEN: f32 = 36.0;
const HAIR_MAX_TEXTURE: f32 = 0.022;

/// Hairs and scratches: long, thin marks darker than their surroundings (opaque on the film, so dark in the scan).
/// Like the dust detector, a mark must stand out from the local grain and texture; what tells a hair from a speck is its
/// shape: long compared with its width, however it curls. The same sensitivity scale as for dust (0..100).
pub fn find_hairs(buf: &[[f32; 3]], w: usize, h: usize, sensitivity: f32) -> Vec<Hair> {
    if w < 64 || h < 64 { return Vec::new(); }
    let l = luminance(buf, w, h, 1);
    let around = gaussian(&l, 8.0);
    let detail = Plane::from_fn(w, h, |x, y| (l.data[y * w + x] - around.data[y * w + x]).abs());
    let texture = gaussian(&detail, 14.0);
    let q = (sensitivity / 100.0).clamp(0.0, 1.0);
    let (thr, grain) = (0.075 - 0.05 * q, 3.6 - 1.6 * q);
    let dark = |i: usize| around.data[i] - l.data[i];
    let margin = (w.min(h) / 80).max(24);
    let inside = |i: usize| { let (x, y) = (i % w, i / w); x >= margin && y >= margin && x + margin < w && y + margin < h };
    let strong = |i: usize| { let d = dark(i); inside(i) && d > thr && d > grain * texture.data[i] && around.data[i] > 0.30 && l.data[i] > 0.05 };
    let weak = |i: usize| { let d = dark(i); inside(i) && d > 0.5 * thr && d > 0.5 * grain * texture.data[i] && around.data[i] > 0.25 && l.data[i] > 0.04 };
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut members: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if seen[start] || !strong(start) { continue; }
        members.clear();
        stack.clear();
        stack.push(start);
        seen[start] = true;
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
        let (mut n_strong, mut peak, mut tex_sum) = (0usize, 0.0f32, 0.0f64);
        let mut too_big = false;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            members.push(i);
            tex_sum += texture.data[i] as f64;
            if strong(i) { n_strong += 1; }
            peak = peak.max(dark(i));
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            if members.len() > 40_000 { too_big = true; break; }
            for dy in -1i32..=1 { for dx in -1i32..=1 {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 { continue; }
                let j = ny as usize * w + nx as usize;
                if !seen[j] && weak(j) { seen[j] = true; stack.push(j); }
            } }
        }
        if too_big { continue; }
        let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
        let (area, long) = (members.len() as f32, bw.max(bh) as f32);
        // thin and long: a few pixels wide, much longer, and nowhere near filling its bounding box
        let tex = (tex_sum / members.len() as f64) as f32;
        if std::env::var("NEGDEBUG_HAIR").is_ok() && long >= 20.0 && area <= 0.3 * long * long { eprintln!("kandidaat x {x0}..{x1} y {y0}..{y1} lang {long:.0} dik {:.1} textuur {tex:.3} sterkte {peak:.2}", area / long); }
        if n_strong < 6 || long < HAIR_MIN_LEN || area > 0.25 * long * long || area / long > 10.0 || tex > HAIR_MAX_TEXTURE { continue; }
        // a hair lies on film that is the same on both sides of it; the edge of something in the picture is brighter on
        // one side, and so is any thin dark line along such an edge. Compared close by, so a slow change of the
        // background along a long hair does not matter.
        let depth = members.iter().map(|&i| dark(i)).sum::<f32>() / members.len() as f32;
        let mut diffs: Vec<f32> = Vec::new();
        for &i in members.iter().step_by((members.len() / 80).max(1)) {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            for k in 0..4 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                let at = |s: f32| -> Option<f32> {
                    let (nx, ny) = ((x + s * 8.0 * a.cos()).round(), (y + s * 8.0 * a.sin()).round());
                    if nx < 0.0 || ny < 0.0 || nx >= w as f32 || ny >= h as f32 { return None; }
                    let j = ny as usize * w + nx as usize;
                    (!weak(j)).then_some(l.data[j])
                };
                if let (Some(p), Some(q)) = (at(1.0), at(-1.0)) { diffs.push((p - q).abs()); }
            }
        }
        if diffs.len() < 20 { continue; }
        diffs.sort_by(|a, b| a.total_cmp(b));
        let lopsided = diffs[diffs.len() * 3 / 4];
        if std::env::var("NEGDEBUG_HAIR").is_ok() { eprintln!("  -> verschil twee kanten {lopsided:.3}, diepte {depth:.3}"); }
        if lopsided > (0.5 * depth).max(0.03) { continue; }
        out.push(Hair { px: members.iter().map(|&i| ((i % w) as u32, (i / w) as u32)).collect(), strength: peak });
    }
    out.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    out.truncate(MAX_HAIRS);
    out
}

/// One piece of a hair to repair: the window it is inpainted in and what is written back.
struct HairJob { x0: usize, y0: usize, ww: usize, wh: usize, hole: Vec<bool>, write: Vec<(usize, f32)> }

fn hair_jobs(hairs: &[Hair], w: usize, h: usize) -> Vec<HairJob> {
    let mut jobs = Vec::new();
    for hair in hairs {
        let (mut x0, mut x1, mut y0, mut y1) = (u32::MAX, 0u32, u32::MAX, 0u32);
        for &(x, y) in &hair.px { (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y)); }
        let along_x = x1 - x0 >= y1 - y0;
        let mut pieces: std::collections::BTreeMap<usize, Vec<(u32, u32)>> = Default::default();
        for &p in &hair.px {
            let c = if along_x { p.0 - x0 } else { p.1 - y0 } as usize / HAIR_CHUNK;
            pieces.entry(c).or_default().push(p);
        }
        for piece in pieces.into_values() {
            let (mut a0, mut a1, mut b0, mut b1) = (usize::MAX, 0usize, usize::MAX, 0usize);
            for &(x, y) in &piece { (a0, a1, b0, b1) = (a0.min(x as usize), a1.max(x as usize), b0.min(y as usize), b1.max(y as usize)); }
            let wx0 = a0.saturating_sub(HAIR_WINDOW_PAD);
            let wy0 = b0.saturating_sub(HAIR_WINDOW_PAD);
            let wx1 = (a1 + HAIR_WINDOW_PAD).min(w - 1);
            let wy1 = (b1 + HAIR_WINDOW_PAD).min(h - 1);
            let (ww, wh) = (wx1 - wx0 + 1, wy1 - wy0 + 1);
            if ww < 8 || wh < 8 { continue; }
            let mut hole = vec![false; ww * wh];
            let mut alpha = vec![0f32; ww * wh];
            // the whole hair is unknown ground (its other pieces must not be copied from), the piece itself is written
            let mark = |hole: &mut Vec<bool>, alpha: Option<&mut Vec<f32>>, px: &[(u32, u32)]| {
                let mut alpha = alpha;
                for &(x, y) in px {
                    for dy in -3i32..=3 { for dx in -3i32..=3 {
                        let d = dx.abs().max(dy.abs());
                        let (nx, ny) = (x as i32 + dx - wx0 as i32, y as i32 + dy - wy0 as i32);
                        if nx < 0 || ny < 0 || nx >= ww as i32 || ny >= wh as i32 { continue; }
                        let i = ny as usize * ww + nx as usize;
                        hole[i] = true;
                        if let Some(a) = alpha.as_deref_mut() { let v = match d { 0 | 1 => 1.0, 2 => 0.65, _ => 0.3 }; if v > a[i] { a[i] = v; } }
                    } }
                }
            };
            let inside: Vec<(u32, u32)> = hair.px.iter().copied().filter(|&(x, y)| (x as usize) + 3 >= wx0 && (x as usize) <= wx1 + 3 && (y as usize) + 3 >= wy0 && (y as usize) <= wy1 + 3).collect();
            mark(&mut hole, None, &inside);
            mark(&mut hole, Some(&mut alpha), &piece);
            let write: Vec<(usize, f32)> = alpha.iter().enumerate().filter(|(_, a)| **a > 0.0).map(|(i, a)| (i, *a)).collect();
            jobs.push(HairJob { x0: wx0, y0: wy0, ww, wh, hole, write });
        }
    }
    jobs
}

fn hair_patch(buf: &[[f32; 3]], w: usize, j: &HairJob) -> Vec<(usize, [f32; 3])> {
    let img: Vec<f32> = (0..j.wh).flat_map(|y| (0..j.ww).flat_map(move |x| buf[(j.y0 + y) * w + j.x0 + x])).collect();
    let mut filled = complete(j.ww, j.wh, 3, &img, &j.hole, &CompleteParams::default()).unwrap_or_else(|| membrane_fill(j.ww, j.wh, 3, &img, &j.hole));
    add_grain(&img, j.ww, j.wh, &j.hole, &mut filled);
    j.write.iter().map(|&(i, a)| {
        let (px, py) = (j.x0 + i % j.ww, j.y0 + i / j.ww);
        let old = buf[py * w + px];
        (py * w + px, [0, 1, 2].map(|k| old[k] * (1.0 - a) + filled[i * 3 + k] * a))
    }).collect()
}

/// Repairs hairs in place (each piece inpainted in a small window; windows that touch are done one after the other,
/// the rest in parallel). Returns how many hairs were repaired.
pub fn remove_hairs(buf: &mut [[f32; 3]], w: usize, h: usize, hairs: &[Hair]) -> usize {
    let jobs = hair_jobs(hairs, w, h);
    if jobs.is_empty() { return 0; }
    let mut wave = vec![0usize; jobs.len()];
    for i in 0..jobs.len() {
        for k in 0..i {
            let (a, b) = (&jobs[i], &jobs[k]);
            if a.x0 < b.x0 + b.ww && b.x0 < a.x0 + a.ww && a.y0 < b.y0 + b.wh && b.y0 < a.y0 + a.wh { wave[i] = wave[i].max(wave[k] + 1); }
        }
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    for round in 0..=wave.iter().copied().max().unwrap_or(0) {
        let todo: Vec<&HairJob> = jobs.iter().zip(&wave).filter(|(_, wv)| **wv == round).map(|(j, _)| j).collect();
        if todo.is_empty() { continue; }
        let per = todo.len().div_ceil(threads.min(todo.len()));
        let read: &[[f32; 3]] = buf;
        let patches: Vec<Vec<(usize, [f32; 3])>> = std::thread::scope(|sc| {
            let handles: Vec<_> = todo.chunks(per).map(|chunk| sc.spawn(move || chunk.iter().flat_map(|j| hair_patch(read, w, j)).collect::<Vec<_>>())).collect();
            handles.into_iter().filter_map(|j| j.join().ok()).collect()
        });
        for p in patches { for (i, v) in p { buf[i] = v; } }
    }
    hairs.len()
}

/// Finds and repairs the hairs of a picture; returns how many.
pub fn remove_hairs_auto(buf: &mut [[f32; 3]], w: usize, h: usize, sensitivity: f32) -> usize {
    let hairs = find_hairs(buf, w, h, sensitivity);
    remove_hairs(buf, w, h, &hairs)
}

// ---- spots found again in the other scans of a film ---------------------------------------------------------------------------------
//
// Dust on the sensor sits at the same place in every scan of a session (give or take a few pixels), so a spot picked by hand in one
// negative (best one with nothing on it: a clear frame) can be looked for in the others. What is looked for is the shadow of the dust
// itself: the picture of the spot minus the surroundings. In another negative the same shadow is there, dimming whatever lies below
// it by the same share, so the picture is taken as the logarithm of its lightness, where that is the same step everywhere. A spot is
// taken as found only when it lies close to where it was and looks like it: a picture that has a lot going on there hides a spot, and
// a repair there would do more harm than good.

/// How much smaller the scan is made for the search: a spot is found to a few pixels, and the search is quick.
pub const FOLLOW_SCALE: usize = 4;
/// How many pixels (of the reduced scan) from its own place a spot is looked for.
const FOLLOW_STEPS: i64 = 5;
/// A spot counts as found when it correlates at least this well with the shadow looked for, ...
const FOLLOW_MIN_CORRELATION: f32 = 0.45;
/// ... its depth is between these shares of the depth of the original, ...
const FOLLOW_DEPTH: (f32, f32) = (0.55, 1.5);
/// ... and it is not on the edge of the area looked at (then it is a place further away that happens to look like it).

/// How far (scan pixels) a spot may lie from where most of its kind lie in the film before it counts as a stray, see [`drop_strays`].
const FOLLOW_STRAY: f32 = 8.0;

/// A scan as the logarithm of its lightness, reduced [`FOLLOW_SCALE`] times.
pub struct LogPicture { pub w: usize, pub h: usize, pub v: Vec<f32> }

impl LogPicture {
    /// From the scan values (linear light), `FOLLOW_SCALE` times smaller already (see `shrink_scan`).
    pub fn new(px: &[[f32; 3]], w: usize, h: usize) -> LogPicture {
        LogPicture { w, h, v: px.iter().map(|p| (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).max(1e-6).ln()).collect() }
    }
    fn at(&self, x: i64, y: i64) -> f32 { self.v[y as usize * self.w + x as usize] }
}

/// The shadow of one spot: its picture without the surroundings, in the window `half` pixels (reduced) around its place.
pub struct SpotShadow { spot: Spot, cx: i64, cy: i64, half: i64, t: Vec<f32>, energy: f32 }

fn follow_weight(dx: i64, dy: i64, half: i64) -> f32 {
    let r = ((dx * dx + dy * dy) as f32).sqrt() / half as f32;
    if r >= 1.0 { 0.0 } else { 0.5 + 0.5 * (std::f32::consts::PI * r).cos() }
}

/// The shadow of each of `spots` (scan pixels) in the picture they were picked on; None for one too near the edge of the scan, or
/// without anything to tell from its surroundings.
pub fn spot_shadows(pic: &LogPicture, spots: &[Spot]) -> Vec<Option<SpotShadow>> {
    let f = FOLLOW_SCALE as f32;
    spots.iter().map(|spot| {
        let half = ((spot.r * 2.5 / f).round() as i64).clamp(12, 40);
        let (cx, cy) = ((spot.x / f).round() as i64, (spot.y / f).round() as i64);
        let reach = half + FOLLOW_STEPS;
        if cx - reach < 0 || cy - reach < 0 || cx + reach >= pic.w as i64 || cy + reach >= pic.h as i64 { return None; }
        // the surroundings: a plane through the ring around the spot (the ring is symmetric, so the mean and the two slopes come apart)
        let (mut n, mut sum, mut sx, mut sy, mut sxx, mut syy) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
        for dy in -half..=half { for dx in -half..=half {
            let r = ((dx * dx + dy * dy) as f32).sqrt() / half as f32;
            if !(0.7..0.92).contains(&r) { continue; }
            let v = pic.at(cx + dx, cy + dy);
            n += 1.0; sum += v; sx += v * dx as f32; sy += v * dy as f32; sxx += (dx * dx) as f32; syy += (dy * dy) as f32;
        } }
        if n < 8.0 || sxx <= 0.0 || syy <= 0.0 { return None; }
        let (a, b, c) = (sum / n, sx / sxx, sy / syy);
        let side = (2 * half + 1) as usize;
        let mut t = vec![0f32; side * side];
        let (mut sw, mut st) = (0f32, 0f32);
        for dy in -half..=half { for dx in -half..=half {
            let w = follow_weight(dx, dy, half);
            let v = pic.at(cx + dx, cy + dy) - (a + b * dx as f32 + c * dy as f32);
            t[(dy + half) as usize * side + (dx + half) as usize] = v;
            sw += w; st += w * v;
        } }
        let mean = st / sw;
        let mut energy = 0f32;
        for dy in -half..=half { for dx in -half..=half {
            let i = (dy + half) as usize * side + (dx + half) as usize;
            t[i] -= mean;
            energy += follow_weight(dx, dy, half) * t[i] * t[i];
        } }
        (energy > 0.0).then_some(SpotShadow { spot: *spot, cx, cy, half, t, energy })
    }).collect()
}

/// Where in `pic` the spot of `shadow` is found again: the spot with its place moved to it (and the place it is repaired from, when
/// it has one, the same way), None when it is not there. The place is found to a fraction of a pixel of the reduced picture.
pub fn follow_spot(shadow: &SpotShadow, pic: &LogPicture) -> Option<Spot> {
    let (half, side) = (shadow.half, (2 * shadow.half + 1) as usize);
    let reach = half + FOLLOW_STEPS;
    if shadow.cx - reach < 0 || shadow.cy - reach < 0 || shadow.cx + reach >= pic.w as i64 || shadow.cy + reach >= pic.h as i64 { return None; }
    let n = (2 * FOLLOW_STEPS + 1) as usize;
    let mut ncc = vec![f32::NEG_INFINITY; n * n];
    let mut depth = vec![0f32; n * n];
    for oy in -FOLLOW_STEPS..=FOLLOW_STEPS { for ox in -FOLLOW_STEPS..=FOLLOW_STEPS {
        let (px, py) = (shadow.cx + ox, shadow.cy + oy);
        let (mut sw, mut sl) = (0f32, 0f32);
        for dy in -half..=half { for dx in -half..=half { let w = follow_weight(dx, dy, half); if w > 0.0 { sw += w; sl += w * pic.at(px + dx, py + dy); } } }
        let ml = sl / sw;
        let (mut num, mut den) = (0f32, 0f32);
        for dy in -half..=half { for dx in -half..=half {
            let w = follow_weight(dx, dy, half);
            if w > 0.0 { let v = pic.at(px + dx, py + dy) - ml; num += w * shadow.t[(dy + half) as usize * side + (dx + half) as usize] * v; den += w * v * v; }
        } }
        let i = (oy + FOLLOW_STEPS) as usize * n + (ox + FOLLOW_STEPS) as usize;
        ncc[i] = num / (shadow.energy * den).sqrt().max(1e-9);
        depth[i] = num / shadow.energy;
    } }
    let best = (0..n * n).max_by(|a, b| ncc[*a].total_cmp(&ncc[*b]))?;
    let (bx, by) = ((best % n) as i64, (best / n) as i64);
    // the best place on the edge of the area looked at is probably a place further away that looks like it
    if bx == 0 || by == 0 || bx == n as i64 - 1 || by == n as i64 - 1 { return None; }
    if ncc[best] < FOLLOW_MIN_CORRELATION || !(FOLLOW_DEPTH.0..=FOLLOW_DEPTH.1).contains(&depth[best]) { return None; }
    // a parabola through the best place and its neighbours gives the place to a fraction of a pixel
    let peak = |lo: f32, mid: f32, hi: f32| { let d = lo - 2.0 * mid + hi; if d < -1e-9 { (0.5 * (lo - hi) / d).clamp(-0.5, 0.5) } else { 0.0 } };
    let c = |x: i64, y: i64| ncc[y as usize * n + x as usize];
    let (dx, dy) = (peak(c(bx - 1, by), c(bx, by), c(bx + 1, by)), peak(c(bx, by - 1), c(bx, by), c(bx, by + 1)));
    let shift = ((bx - FOLLOW_STEPS) as f32 + dx, (by - FOLLOW_STEPS) as f32 + dy);
    let f = FOLLOW_SCALE as f32;
    let (mx, my) = (shift.0 * f, shift.1 * f);
    Some(Spot { x: shadow.spot.x + mx, y: shadow.spot.y + my, src: shadow.spot.src.map(|(sx, sy)| (sx + mx, sy + my)), ..shadow.spot })
}

/// Dust on the sensor does not wander: the places a spot was found at, in the negatives of a film, lie close together. One that lies
/// further from where most of them lie is a place that happens to look like the spot: it is taken out of `found` (one row per negative,
/// one place per spot of `originals`). Needs three places to tell.
pub fn drop_strays(originals: &[Spot], found: &mut [Vec<Option<Spot>>]) {
    let median = |mut v: Vec<f32>| { v.sort_by(|a, b| a.total_cmp(b)); v[v.len() / 2] };
    for (i, orig) in originals.iter().enumerate() {
        let shifts: Vec<(f32, f32)> = found.iter().filter_map(|row| row.get(i).copied().flatten()).map(|s| (s.x - orig.x, s.y - orig.y)).collect();
        if shifts.len() < 3 { continue; }
        let (mx, my) = (median(shifts.iter().map(|s| s.0).collect()), median(shifts.iter().map(|s| s.1).collect()));
        for slot in found.iter_mut().filter_map(|row| row.get_mut(i)) {
            if slot.is_some_and(|s| (s.x - orig.x - mx).hypot(s.y - orig.y - my) > FOLLOW_STRAY) { *slot = None; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_far_from_where_the_others_lie_is_dropped() {
        let orig = [Spot::new(1000.0, 1000.0, 45.0, 1.0)];
        let at = |dx: f32, dy: f32| vec![Some(Spot { x: 1000.0 + dx, y: 1000.0 + dy, ..orig[0] })];
        let mut found = vec![at(2.0, 1.0), at(3.0, 0.0), at(1.0, 2.0), at(2.0, 2.0), at(15.0, -12.0), vec![None]];
        drop_strays(&orig, &mut found);
        assert!(found[..4].iter().all(|r| r[0].is_some()) && found[4][0].is_none() && found[5][0].is_none());
        // two places are too few to tell which is the stray
        let mut two = vec![at(2.0, 1.0), at(20.0, 20.0)];
        drop_strays(&orig, &mut two);
        assert!(two.iter().all(|r| r[0].is_some()));
    }

    /// A picture with a smooth slope, grain, optional structure, and the soft shadows of dust at the given places.
    fn dusty(w: usize, h: usize, shadows: &[(f32, f32)], structure: f32, seed: u64) -> LogPicture {
        let v = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let r = ((i as u64 ^ seed).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 40) as f32 / (1u64 << 24) as f32;
            let mut v = -1.1 + 0.0004 * x + 0.0003 * y + 0.02 * (r - 0.5) + structure * ((x / 9.0).sin() * (y / 7.0).cos() + (x / 23.0 + y / 17.0).sin());
            for (cx, cy) in shadows { v -= 0.14 * (-((x - cx).powi(2) + (y - cy).powi(2)) / (2.0 * 8.0 * 8.0)).exp(); }
            v
        }).collect();
        LogPicture { w, h, v }
    }

    #[test]
    fn a_spot_is_found_again_where_the_dust_has_moved_a_few_pixels_and_not_where_there_is_none() {
        let (w, h) = (500usize, 400usize);
        let f = FOLLOW_SCALE as f32;
        // picked by hand on a clear frame, at scan pixels (about 100 x 100 of the reduced picture)
        let pick = Spot::new(100.0 * f, 100.0 * f, 45.0, 1.0);
        let shadows = spot_shadows(&dusty(w, h, &[(100.0, 100.0)], 0.0, 1), &[pick, Spot::new(2.0, 2.0, 45.0, 1.0)]);
        assert!(shadows[0].is_some() && shadows[1].is_none(), "one too near the edge has no shadow");
        let shadow = shadows[0].as_ref().unwrap();
        // the same dust, 3 pixels to the right and 2 up, on another picture that has a gentle structure of its own
        let moved = follow_spot(shadow, &dusty(w, h, &[(103.0, 98.0)], 0.01, 2)).expect("found");
        assert!((moved.x - (pick.x + 3.0 * f)).abs() < 1.6 * f && (moved.y - (pick.y - 2.0 * f)).abs() < 1.6 * f, "found at {} {}", moved.x - pick.x, moved.y - pick.y);
        assert_eq!((moved.r, moved.mode, moved.feather, moved.opacity), (pick.r, pick.mode, pick.feather, pick.opacity), "it is repaired as the original");
        // the same place without dust: nothing to find
        assert!(follow_spot(shadow, &dusty(w, h, &[], 0.0, 3)).is_none());
        // a busy picture hides it: structure many times stronger than the shadow, so nothing is added there
        assert!(follow_spot(shadow, &dusty(w, h, &[(100.0, 100.0)], 0.5, 4)).is_none());
        // dust that lies further away than it looks for is not the spot
        assert!(follow_spot(shadow, &dusty(w, h, &[(120.0, 100.0)], 0.0, 5)).is_none());
        // a heal or clone spot takes its source along
        let heal = Spot { mode: Mode::Heal, src: Some((pick.x + 300.0, pick.y)), feather: 20.0, opacity: 80.0, ..pick };
        let moved = follow_spot(spot_shadows(&dusty(w, h, &[(100.0, 100.0)], 0.0, 1), &[heal])[0].as_ref().unwrap(), &dusty(w, h, &[(102.0, 100.0)], 0.0, 6)).expect("found");
        assert!((moved.src.unwrap().0 - moved.x - 300.0).abs() < 1e-3 && moved.mode == Mode::Heal && moved.feather == 20.0 && moved.opacity == 80.0);
    }

    /// A smooth gradient with soft dark spots: they are found, and repaired back to the gradient.
    #[test]
    fn finds_and_repairs_spots_on_a_smooth_area() {
        let (w, h) = (900usize, 600usize);
        let spots = [(200.0f32, 150.0f32, 5.0f32), (600.0, 300.0, 7.0), (750.0, 480.0, 4.0)];
        let clean = |x: f32, y: f32| 0.35 + 0.25 * (y / h as f32) + 0.05 * (x / w as f32);
        let mut buf: Vec<[f32; 3]> = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let mut v = clean(x, y);
            for (cx, cy, r) in spots { v -= 0.12 * (-((x - cx).powi(2) + (y - cy).powi(2)) / (2.0 * r * r)).exp(); }
            [v, v, v]
        }).collect();
        let found = find_with_surround(&buf, w, h, 50.0, 0.0, MIN_SURROUND);
        assert_eq!(found.len(), 3, "{found:?}");
        assert_eq!(remove_spots(&mut buf, w, h, &found), 3);
        for (cx, cy, _) in spots {
            let (x, y) = (cx as usize, cy as usize);
            assert!((buf[y * w + x][1] - clean(cx, cy)).abs() < 0.03, "{cx},{cy}: {} vs {}", buf[y * w + x][1], clean(cx, cy));
        }
    }

    /// Spots that overlap (two clicks on the same dust, or neighbours) must not undo each other's repair.
    #[test]
    fn overlapping_spots_do_not_undo_each_other() {
        let (w, h) = (700usize, 500usize);
        let clean = |x: f32, y: f32| 0.35 + 0.25 * (y / h as f32) + 0.05 * (x / w as f32);
        let dusty: Vec<[f32; 3]> = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            // a dust speck of radius ~8, much darker than its surroundings
            let v = if (x - 300.0).powi(2) + (y - 200.0).powi(2) <= 64.0 { 0.05 } else { clean(x, y) };
            [v, v, v]
        }).collect();
        // the same speck picked three times, slightly apart, in the order a user might click
        let spots = [Spot::new(300.0, 200.0, 8.0, 1.0), Spot::new(304.0, 201.0, 8.0, 1.0), Spot::new(297.0, 199.0, 8.0, 1.0)];
        let mut buf = dusty.clone();
        assert_eq!(remove_spots(&mut buf, w, h, &spots), 3);
        let worst = (0..w * h).filter(|i| { let (x, y) = ((i % w) as f32, (i / w) as f32); (x - 300.0).powi(2) + (y - 200.0).powi(2) <= 64.0 }).map(|i| (buf[i][1] - clean((i % w) as f32, (i / w) as f32)).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.05, "dust came back: worst error {worst}");
    }

    #[test]
    fn nothing_found_on_a_clean_gradient() {
        let (w, h) = (600usize, 400usize);
        let buf: Vec<[f32; 3]> = (0..w * h).map(|i| { let v = 0.3 + 0.3 * ((i / w) as f32 / h as f32); [v, v, v] }).collect();
        assert!(find(&buf, w, h, 80.0).is_empty());
    }

    /// A thin dark curved hair on smooth film is found and repaired; the edge of a bright area (a thin dark band along
    /// it) and a round speck are not taken for a hair.
    #[test]
    fn hairs_are_repaired_but_edges_are_left_alone() {
        let (w, h) = (900usize, 700usize);
        let clean = |x: f32, y: f32| 0.55 + 0.20 * (y / h as f32) + 0.05 * (x / w as f32);
        let hair = |x: f32, y: f32| { let cy = 300.0 + 40.0 * ((x - 200.0) / 250.0 * std::f32::consts::PI).sin(); (200.0..=450.0).contains(&x) && (y - cy).abs() < 1.6 };
        let edge_x = 700.0f32;
        let mut buf: Vec<[f32; 3]> = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let mut v = clean(x, y);
            if x > edge_x { v += 0.18; }
            if (x - edge_x).abs() < 2.5 && y > 100.0 && y < 600.0 { v -= 0.12; }
            if hair(x, y) { v -= 0.2; }
            [v, v, v]
        }).collect();
        let before = buf.clone();
        let found = find_hairs(&buf, w, h, 60.0);
        assert_eq!(found.len(), 1, "{} found", found.len());
        assert!(found[0].px.iter().all(|&(x, _)| x < 460), "the edge was taken for a hair");
        assert_eq!(remove_hairs(&mut buf, w, h, &found), 1);
        for x in (210..440).step_by(10) {
            let cy = 300.0 + 40.0 * ((x as f32 - 200.0) / 250.0 * std::f32::consts::PI).sin();
            let i = cy.round() as usize * w + x;
            assert!((buf[i][1] - clean(x as f32, cy)).abs() < 0.04, "x {x}: {} vs {}", buf[i][1], clean(x as f32, cy));
        }
        // far from the hair nothing changed
        assert_eq!(buf[600 * w + 100], before[600 * w + 100]);
    }

    /// A repaired spot in grainy film keeps grain: its texture is about as lively as the film around it, not a smooth patch.
    #[test]
    fn a_repaired_spot_has_the_grain_of_its_surroundings() {
        let (w, h) = (500usize, 400usize);
        // film with grain: a smooth level times a deterministic pseudo-random wobble of about 8 %
        let mut state = 12345u32;
        let mut noise = || { state = state.wrapping_mul(1664525).wrapping_add(1013904223); ((state >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.28 };
        let mut buf: Vec<[f32; 3]> = (0..w * h).map(|i| { let v = (0.5 + 0.1 * ((i / w) as f32 / h as f32)) * (1.0 + noise()); [v; 3] }).collect();
        // a dark speck
        for y in 190..210 { for x in 240..260 { if ((x as f32 - 250.0).powi(2) + (y as f32 - 200.0).powi(2)).sqrt() < 9.0 { buf[y * w + x] = [0.1; 3]; } } }
        let spread = |b: &[[f32; 3]], cx: usize, cy: usize, r: i32| -> f32 {
            let v: Vec<f32> = (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).filter(|(dx, dy)| dx * dx + dy * dy <= r * r).map(|(dx, dy)| b[(cy as i32 + dy) as usize * w + (cx as i32 + dx) as usize][1]).collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt() / m
        };
        let around = spread(&buf, 120, 200, 14);
        assert_eq!(remove_spots(&mut buf, w, h, &[Spot::new(250.0, 200.0, 11.0, 1.0)]), 1);
        let inside = spread(&buf, 250, 200, 7);
        assert!(inside > 0.6 * around, "grain {inside} against {around} around it");
        assert!(inside < 1.6 * around, "not more than the film itself: {inside} against {around}");
        // and the speck is gone
        let mean: f32 = (-3i32..=3).map(|d| buf[(200 + d) as usize * w + 250][1]).sum::<f32>() / 7.0;
        assert!(mean > 0.4, "{mean}");
    }

    /// A grainy test picture: a brightness `base` (with a slope across it) times film grain, and a dark speck at (300, 200).
    fn grainy(w: usize, h: usize, base: impl Fn(f32, f32) -> f32) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
        let mut state = 777u32;
        let mut noise = || { state = state.wrapping_mul(1664525).wrapping_add(1013904223); ((state >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.2 };
        let clean: Vec<[f32; 3]> = (0..w * h).map(|i| { let v = base((i % w) as f32, (i / w) as f32) * (1.0 + noise()); [v; 3] }).collect();
        let dusty = clean.iter().enumerate().map(|(i, p)| { let (x, y) = ((i % w) as f32, (i / w) as f32); if (x - 300.0).powi(2) + (y - 200.0).powi(2) <= 64.0 { [0.05; 3] } else { *p } }).collect();
        (clean, dusty)
    }

    fn disc_mean_and_spread(b: &[[f32; 3]], w: usize, cx: f32, cy: f32, r: f32) -> (f32, f32) {
        let v: Vec<f32> = (0..b.len()).filter(|i| { let (x, y) = ((i % w) as f32, (i / w) as f32); (x - cx).powi(2) + (y - cy).powi(2) <= r * r }).map(|i| b[i][1]).collect();
        let m = v.iter().sum::<f32>() / v.len() as f32;
        (m, (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt())
    }

    #[test]
    fn heal_brings_the_texture_of_the_source_in_the_tone_of_the_surroundings() {
        let (w, h) = (700usize, 500usize);
        // the source place is brighter than the surroundings of the speck
        let (_, dusty) = grainy(w, h, |x, y| if y > 260.0 { 0.62 } else { 0.40 + 0.0002 * x });
        let surround = 0.40 + 0.0002 * 300.0; // the film around the speck at its own place
        let mut healed = dusty.clone();
        let mut spot = Spot::new(300.0, 200.0, 8.0, 1.0);
        spot.mode = Mode::Heal;
        spot.src = Some((300.0, 330.0));
        assert_eq!(remove_spots(&mut healed, w, h, &[spot]), 1);
        let mut cloned = dusty.clone();
        spot.mode = Mode::Clone;
        remove_spots(&mut cloned, w, h, &[spot]);
        let (mh, sh) = disc_mean_and_spread(&healed, w, 300.0, 200.0, 6.0);
        let (mc, _) = disc_mean_and_spread(&cloned, w, 300.0, 200.0, 6.0);
        // heal meets the surroundings, clone brings the source's brightness along
        assert!((mh - surround).abs() < 0.04, "healed {mh}, surroundings {surround}");
        assert!(mc > mh + 0.1, "cloned {mc} against healed {mh}");
        // and the repair has grain, not a smooth patch
        assert!(sh > 0.2 * 0.04, "grain {sh}");
    }

    #[test]
    fn a_spot_without_opacity_changes_nothing_and_the_edge_is_soft() {
        let (w, h) = (700usize, 500usize);
        let (_, dusty) = grainy(w, h, |_, _| 0.5);
        let mut spot = Spot::new(300.0, 200.0, 8.0, 1.0);
        spot.opacity = 0.0;
        let mut out = dusty.clone();
        remove_spots(&mut out, w, h, &[spot]);
        assert_eq!(out, dusty);
        spot.opacity = 50.0;
        remove_spots(&mut out, w, h, &[spot]);
        let (m, _) = disc_mean_and_spread(&out, w, 300.0, 200.0, 4.0);
        assert!(m > 0.05 + 0.1 && m < 0.5 - 0.05, "half repaired: {m}");
    }

    #[test]
    fn a_picked_source_is_near_clean_and_like_the_surroundings() {
        let (w, h) = (400usize, 300usize);
        // brightness 120 with a bright speck at (200, 150) and another thing (a bright band) to the right
        let mut luma = vec![120u8; w * h];
        for y in 0..h { for x in 0..w { if (x as f32 - 200.0).hypot(y as f32 - 150.0) < 6.0 { luma[y * w + x] = 250; } if x > 235 && x < 260 { luma[y * w + x] = 30; } } }
        let (sx, sy) = pick_source(&luma, w, h, 200.0, 150.0, 6.0).expect("a source");
        assert!((sx - 200.0).hypot(sy - 150.0) > 2.0 * 6.0, "away from the speck: {sx},{sy}");
        assert!((sx - 200.0).hypot(sy - 150.0) < 120.0, "near it: {sx},{sy}");
        let v = luma[sy as usize * w + sx as usize];
        assert_eq!(v, 120, "on plain film, not on the speck or the band");
        assert!(pick_source(&luma, w, h, 3.0, 3.0, 6.0).is_some() || pick_source(&luma[..10], w, h, 3.0, 3.0, 6.0).is_none());
    }

    #[test]
    fn spots_saved_before_modes_existed_still_load() {
        let old = r#"{"x":12.5,"y":7.0,"r":9.0,"strength":1.0}"#;
        let s: Spot = serde_json::from_str(old).expect("old spot");
        assert_eq!((s.mode, s.src, s.feather, s.opacity), (Mode::Remove, None, 50.0, 100.0));
        let mut healing = Spot::new(1.0, 2.0, 3.0, 1.0);
        healing.mode = Mode::Heal;
        healing.src = Some((10.0, 20.0));
        let back: Spot = serde_json::from_str(&serde_json::to_string(&healing).expect("json")).expect("back");
        assert_eq!(back, healing);
    }

    /// A grainy flat scan (film grain: correlated noise, a few percent of the level) for the repair tests.
    fn film_grain(w: usize, h: usize) -> Vec<[f32; 3]> {
        let mut seed = 99u32;
        let mut next = move || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); ((seed >> 8) as f32 / (1u32 << 24) as f32) - 0.5 };
        let white: Vec<f32> = (0..w * h).map(|_| next()).collect();
        let at = |x: isize, y: isize| white[(y.clamp(0, h as isize - 1) as usize) * w + x.clamp(0, w as isize - 1) as usize];
        (0..w * h).map(|i| {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            // a 2 x 2 box smoothing: grain of about two pixels
            let g = (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) / 4.0;
            let v = 0.55 * (1.0 + 0.14 * g * 2.0);
            [v, v * 0.95, v * 0.9]
        }).collect()
    }

    /// The relative spread (std / mean) of the green channel over the given pixels.
    fn spread(buf: &[[f32; 3]], w: usize, px: &[(usize, usize)]) -> f32 {
        let v: Vec<f32> = px.iter().map(|&(x, y)| buf[y * w + x][1]).collect();
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        (v.iter().map(|a| (a - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt() / mean
    }

    /// The correlation of horizontally adjacent pixels' green values over the given pixels (both inside the set): film grain is clumpy,
    /// a few pixels wide, so neighbours are alike; white noise has none.
    fn neighbour_correlation(buf: &[[f32; 3]], w: usize, px: &[(usize, usize)]) -> f32 {
        let set: std::collections::BTreeSet<(usize, usize)> = px.iter().copied().collect();
        let pairs: Vec<(f32, f32)> = px.iter().filter(|(x, y)| set.contains(&(x + 1, *y))).map(|&(x, y)| (buf[y * w + x][1], buf[y * w + x + 1][1])).collect();
        let n = pairs.len() as f32;
        let (ma, mb) = (pairs.iter().map(|p| p.0).sum::<f32>() / n, pairs.iter().map(|p| p.1).sum::<f32>() / n);
        let cov = pairs.iter().map(|p| (p.0 - ma) * (p.1 - mb)).sum::<f32>() / n;
        let (va, vb) = (pairs.iter().map(|p| (p.0 - ma).powi(2)).sum::<f32>() / n, pairs.iter().map(|p| (p.1 - mb).powi(2)).sum::<f32>() / n);
        cov / (va * vb).sqrt().max(1e-9)
    }

    #[test]
    fn repairs_keep_the_grain_of_the_film() {
        let (w, h) = (600usize, 400usize);
        // the path of a V in the sky: two straight strokes
        let stroke = |a: (f32, f32), b: (f32, f32)| -> Vec<(f32, f32)> {
            let n = ((b.0 - a.0).hypot(b.1 - a.1)).ceil() as usize;
            (0..=n).map(|k| { let t = k as f32 / n as f32; (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t) }).collect()
        };
        let mut path = stroke((150.0, 100.0), (260.0, 300.0));
        path.extend(stroke((260.0, 300.0), (380.0, 110.0)));
        let around = |r: usize| -> Vec<(usize, usize)> {
            let mut set = std::collections::BTreeSet::new();
            for &(x, y) in &path { for dy in -(r as i32)..=r as i32 { for dx in -(r as i32)..=r as i32 { set.insert(((x as i32 + dx) as usize, (y as i32 + dy) as usize)); } } }
            set.into_iter().collect()
        };
        let band = around(2);
        let near: std::collections::BTreeSet<(usize, usize)> = around(30).into_iter().collect();
        let background: Vec<(usize, usize)> = (20..w - 20).step_by(3).flat_map(|x| (20..h - 20).step_by(3).map(move |y| (x, y))).filter(|p| !near.contains(p)).collect();

        // a dark line (a hair) lying on the film along the V
        let clean = film_grain(w, h);
        let mut dirty = clean.clone();
        for &(x, y) in &path { for dy in -1i32..=1 { for dx in -1i32..=1 { let i = ((y as i32 + dy) as usize) * w + (x as i32 + dx) as usize; dirty[i] = dirty[i].map(|v| v * 0.55); } } }
        let reference = spread(&clean, w, &background);
        let clumps = neighbour_correlation(&clean, w, &background.iter().flat_map(|&(x, y)| [(x, y), (x + 1, y)]).collect::<Vec<_>>());

        // 1. a line of spots, as drawn in the retouch tab (a spot every few pixels), with a small brush and with big ones
        for (radius, step) in [(4.0f32, 6usize), (9.0, 12), (16.0, 20)] {
            let mut spots = dirty.clone();
            let list: Vec<Spot> = path.iter().step_by(step).map(|&(x, y)| Spot::new(x, y, radius, 1.0)).collect();
            remove_spots(&mut spots, w, h, &list);
            let line = spread(&spots, w, &band);
            assert!(line > 0.75 * reference && line < 1.4 * reference, "a line of spots (brush {radius}, a spot every {step}): {line} against the film's {reference}");
            // the grain is clumpy like the film's, not pixel-fine noise: neighbouring pixels of the repair are alike
            let together = neighbour_correlation(&spots, w, &band);
            assert!(together > 0.6 * clumps, "a line of spots (brush {radius}): neighbours correlate {together} against the film's {clumps}");
        }
        let mut spots = dirty.clone();
        let list: Vec<Spot> = path.iter().step_by(6).map(|&(x, y)| Spot::new(x, y, 4.0, 1.0)).collect();
        remove_spots(&mut spots, w, h, &list);
        let line = spread(&spots, w, &band);
        // 2. the same V as a hair
        let mut hair = dirty.clone();
        let px: Vec<(u32, u32)> = path.iter().map(|&(x, y)| (x as u32, y as u32)).collect();
        remove_hairs(&mut hair, w, h, &[Hair { px, strength: 1.0 }]);
        let hairy = spread(&hair, w, &band);
        assert!(line > 0.75 * reference && line < 1.4 * reference, "a line of spots: {line} against the film's {reference}");
        assert!(hairy > 0.75 * reference && hairy < 1.4 * reference, "a hair: {hairy} against the film's {reference}");
        let together = neighbour_correlation(&hair, w, &band);
        assert!(together > 0.6 * clumps, "a hair: neighbours correlate {together} against the film's {clumps}");
    }
}
