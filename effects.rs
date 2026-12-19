//! Haze, Texture and Clarity: LightCraft's Dehaze, Texture and Clarity effects on the finished picture, with the same maths.
//!
//! LightCraft runs them in scene-linear light, in front of its tone map; for a picture that is already a finished, display-referred
//! one (a JPEG or TIFF) it decodes the picture to linear light first, which is what this does with the 16-bit result: every
//! consumer of that result (the zones, the preview, the files) reads it as display values, so the values are decoded with the sRGB
//! curve, worked on, and encoded again.
//!
//! * **Haze** (Dehaze): the airlight is read from the lightest of a blurred "darkest channel" plane (2 % of the long edge), and each
//!   pixel gets a veil weight `v` from how close its own darkest channel and that of its surroundings are to it. Positive: the haze
//!   model is inverted, `t = 1 - 0.95 d v` (at least 0.12), `c' = (c - A (1 - t)) / t`. Negative: every pixel is blended towards
//!   0.9 A, up to 70 %, more where the veil is strong.
//! * **Clarity**: the log luminance minus its edge-aware (guided filter, 1.2 % of the long edge) smoothing, weighted to the mid-tones,
//!   added back as a gain: strong edges get almost no boost, so almost no halo.
//! * **Texture**: the same at a fine scale (a Gaussian of 0.18 % of the long edge), with the strong edges tamed.
//!
//! * **Adams** (`adams_delta`, not in LightCraft): the dodging and burning Ansel Adams did on nearly every print, done by the picture's own
//!   tones: the shadows are opened (dodged), large light areas held back (burnt), the sky burnt in from the top, the edges burnt in and the
//!   detail round every area given more contrast. The areas are an edge-aware smoothing of the log luminance (4 % of the long edge, the
//!   fast guided filter that LightCraft uses for its Highlights/Shadows base), so the shifts follow the shapes in the picture and do not
//!   glow along an edge. His gentle S-curve is the other half of the look (`zones::adams_curve`).
//!
//! **Korrel sparen** (`grain_spare`, not in LightCraft): film grain is fine detail like any other, so Texture and Clarity raise it
//! with the rest. This takes part of their effect away where a pixel's detail is no bigger than the grain of its tone (measured on
//! the picture itself: the spread of the fine detail per tone, which is a lot in the shadows and little in a clear sky, so no fixed
//! size would do), and leaves it where it stands well out of it, at the edges and the real structure; at 0 nothing changes and the
//! result is LightCraft's.
//!
//! Clarity and Texture are summed in stops and applied as one gain on all three channels, so only the luminance changes and the colour
//! ratios stay. The pieces (the filters, the airlight, the gamut map) are LightCraft's own functions; the per-pixel formulas are
//! LightCraft's private ones (`finish.rs`, `adjust_scene_pixel` and `local_tone_delta`), copied here with their constants.
use crate::Settings;
use lightcraft_film::color::{srgb_decode, srgb_encode};
use lightcraft_pipeline::finish::gamut_map;
use lightcraft_pipeline::local::{BASE_EPS, CLARITY_EPS, airlight, dark_of, guided_fast};
use lightcraft_raster::{Plane, blur::gaussian};

/// Middle grey in linear light: the zero of the log luminance (`lightcraft_pipeline::tone::GREY`).
const GREY: f32 = 0.18;
/// The lowest luminance the log is taken of. LightCraft uses 1e-7 for scene-linear light; a finished picture has its black at 0 and
/// nothing is tone-compressed after this, so the floor is higher, or the grain in the deepest blacks would count for several stops.
const LUMA_FLOOR: f32 = 1.0 / 4096.0;
/// The Rec.709 / sRGB luminance weights (the picture is decoded to linear sRGB, not LightCraft's linear Rec.2020).
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// Whether the settings ask for any of the three (a picture without is left exactly as it is).
pub fn is_on(s: &Settings) -> bool { s.haze != 0.0 || s.texture != 0.0 || s.clarity != 0.0 || s.adams >= 0.5 }

/// Runs `f(row_index, row)` over the rows of a `w`-wide buffer, spread over the threads.
fn par_rows<T: Send>(data: &mut [T], w: usize, f: impl Fn(usize, &mut [T]) + Sync) {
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

fn px_at(px: &[[u16; 3]], w: usize, x: usize, y: usize) -> [u16; 3] { px[y * w + x] }

/// The decode table of the 16-bit values to linear light.
fn decode_table() -> Vec<f32> { (0..=65535u32).map(|v| srgb_decode(v as f32 / 65535.0)).collect() }

fn encode(v: f32) -> u16 { (srgb_encode(v.clamp(0.0, 1.0)) * 65535.0 + 0.5) as u16 }

/// The log2 luminance of a linear colour relative to middle grey, as LightCraft's `log_lum` but for linear sRGB and with a floor
/// that suits a finished picture.
fn log_lum(c: [f32; 3]) -> f32 { (luminance_of(c).max(LUMA_FLOOR) / GREY).log2() }

fn luminance_of(c: [f32; 3]) -> f32 { LUMA[0] * c[0] + LUMA[1] * c[1] + LUMA[2] * c[2] }

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The stops Clarity adds to a pixel: `detail` is its log luminance minus the edge-aware smoothing, `base` the log luminance that
/// weights the mid-tones; `c` is the slider (-1..1).
fn clarity_delta(c: f32, detail: f32, base: f32) -> f32 {
    let midtone = (-(base / 3.2).powi(2)).exp();
    c * 0.85 * detail.clamp(-2.5, 2.5) * (0.35 + 0.65 * midtone)
}

/// The stops Texture adds to a pixel: `detail` is its log luminance minus the fine blur; `t` is the slider (-1..1). Strong detail is
/// tamed so edges do not overshoot.
fn texture_delta(t: f32, detail: f32) -> f32 {
    let tame = 1.0 - 0.6 * smooth(0.4, 1.6, detail.abs());
    t * 1.1 * detail.clamp(-1.0, 1.0) * tame
}

/// How much of Texture's and Clarity's effect a pixel keeps under Korrel sparen `spare` (0..1): its detail `detail` (stops) is
/// compared with `grain`, the spread of the grain at its tone ([`grain_by_tone`]). Detail up to about that size is grain and keeps
/// `1 - spare` of the effect; from three times it on, an edge or a real structure, it keeps all of it. Zero `spare` keeps everything.
fn grain_weight(spare: f32, detail: f32, grain: f32) -> f32 {
    let g = grain.max(MIN_GRAIN);
    1.0 - spare * (1.0 - smooth(1.2 * g, 3.0 * g, detail.abs()))
}

/// The smallest grain (stops) assumed at a tone: below it a flat area's last specks would all count as structure.
const MIN_GRAIN: f32 = 0.02;
/// How much bigger Clarity's detail (log luminance minus a smooth plane) is than Texture's (minus a fine blur) for the same grain.
const CLARITY_GRAIN: f32 = 1.4;
/// The tones the grain is measured at: log luminance from `TONE_MIN` to `TONE_MAX` (stops from middle grey) in `TONE_BINS` steps.
const TONE_BINS: usize = 48;
const TONE_MIN: f32 = -9.5;
const TONE_MAX: f32 = 2.5;

/// The spread of the grain at every tone: per bin of log luminance the median of the fine detail (`l` minus its small blur `fine`), as
/// a standard deviation (median * 1.4826). A picture is mostly grain and not structure, so the median holds the grain and not the
/// edges. A bin with too little in it takes its neighbours', the whole is smoothed across the bins.
fn grain_by_tone(l: &Plane, fine: &Plane) -> [f32; TONE_BINS] {
    const LEVELS: usize = 256;
    // |detail| in steps of 1/256 stop up to a stop
    let bin_of = |v: f32| (((v - TONE_MIN) / (TONE_MAX - TONE_MIN)) * TONE_BINS as f32).floor().clamp(0.0, TONE_BINS as f32 - 1.0) as usize;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let rows = l.height.div_ceil(threads).max(1);
    let counts: Vec<Vec<u32>> = std::thread::scope(|sc| {
        let jobs: Vec<_> = (0..l.height).step_by(rows).map(|y0| sc.spawn(move || {
            let mut c = vec![0u32; TONE_BINS * LEVELS];
            for y in y0..(y0 + rows).min(l.height) {
                // every second pixel of every second row is plenty
                if y % 2 != 0 { continue; }
                for x in (0..l.width).step_by(2) {
                    let i = y * l.width + x;
                    let d = ((l.data[i] - fine.data[i]).abs() * LEVELS as f32).min(LEVELS as f32 - 1.0) as usize;
                    c[bin_of(l.data[i]) * LEVELS + d] += 1;
                }
            }
            c
        })).collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    });
    let mut grain = [f32::NAN; TONE_BINS];
    for b in 0..TONE_BINS {
        let mut hist = [0u32; LEVELS];
        for c in &counts { for k in 0..LEVELS { hist[k] += c[b * LEVELS + k]; } }
        let total: u32 = hist.iter().sum();
        if total < 400 { continue; }
        let (mut seen, mut median) = (0u32, 0usize);
        for (k, n) in hist.iter().enumerate() { seen += n; if seen * 2 >= total { median = k; break; } }
        grain[b] = (median as f32 + 0.5) / LEVELS as f32 * 1.4826;
    }
    // bins without enough pixels take the nearest bin that has some (none at all: a typical film grain)
    let known: Vec<usize> = (0..TONE_BINS).filter(|b| grain[*b].is_finite()).collect();
    let filled: Vec<f32> = (0..TONE_BINS).map(|b| known.iter().min_by_key(|k| (**k as isize - b as isize).abs()).map(|k| grain[*k]).unwrap_or(0.1)).collect();
    let mut out = [0f32; TONE_BINS];
    for b in 0..TONE_BINS {
        let (a, c) = (b.saturating_sub(1), (b + 1).min(TONE_BINS - 1));
        out[b] = (filled[a] + 2.0 * filled[b] + filled[c]) / 4.0;
    }
    out
}

/// The grain at log luminance `v`, between the bins.
fn grain_at(table: &[f32; TONE_BINS], v: f32) -> f32 {
    let pos = (((v - TONE_MIN) / (TONE_MAX - TONE_MIN)) * TONE_BINS as f32 - 0.5).clamp(0.0, TONE_BINS as f32 - 1.0);
    let (a, f) = (pos.floor() as usize, pos.fract());
    let b = (a + 1).min(TONE_BINS - 1);
    table[a] * (1.0 - f) + table[b] * f
}
/// How far the tones of the Adams look reach, in stops (a stop is a doubling of the light), at full strength.
const ADAMS_OPEN: f32 = 0.6;
const ADAMS_HOLD: f32 = 0.5;
const ADAMS_SKY: f32 = 0.8;
const ADAMS_EDGE: f32 = 0.35;
const ADAMS_LOCAL: f32 = 0.25;

/// What Ansel Adams' darkroom work does to one pixel, in stops: `k` is the strength (0..1), `l` the pixel's log luminance and `base`
/// that of the area round it (an edge-aware smoothing, see the module), `(u, v)` its place in the picture (0..1 from the top left).
/// The shifts are of the area, not of the pixel, so the detail in them stays: the shadows are dodged (an area darker than about zone
/// III opens up to 0.6 stop, full at zone I), the lights burnt (an area from zone VI upward is held back, up to half a stop), the sky
/// burnt in (where it is light and in the top half, up to 0.8 stop at the very top), the corners burnt in (0.35 stop) and the detail
/// round the area gets a gain (0.25, strongest in the mid-tones).
fn adams_delta(k: f32, l: f32, base: f32, u: f32, v: f32) -> f32 {
    let open = ADAMS_OPEN * smooth(-2.0, -5.0, base);
    let hold = -ADAMS_HOLD * smooth(0.0, 2.2, base);
    let sky = -ADAMS_SKY * smooth(0.5, 0.0, v) * smooth(-0.5, 1.2, base);
    let (dx, dy) = ((u - 0.5) * 2.0, (v - 0.5) * 2.0);
    let edge = -ADAMS_EDGE * smooth(0.55, 1.0, ((dx * dx + dy * dy) * 0.5).sqrt());
    let local = ADAMS_LOCAL * (l - base).clamp(-2.5, 2.5) * (0.35 + 0.65 * (-(base / 3.2).powi(2)).exp());
    k * (open + hold + sky + edge + local)
}

/// Dehaze of one linear colour: `d` is the slider (-1..1), `air` the airlight, `dark` the blurred darkest channel at this pixel.
fn haze_pixel(c: [f32; 3], d: f32, air: f32, dark: f32) -> [f32; 3] {
    // the veil is limited to the pixel's own darkest channel: a dark pixel next to a bright area is not credited with its veil
    let min_channel = c[0].min(c[1]).min(c[2]);
    let veil = (if air > 0.0 { dark / air } else { 0.0 }).min(if air > 0.0 { min_channel / air } else { 0.0 }).clamp(0.0, 1.0);
    if d > 0.0 {
        let transmission = (1.0 - 0.95 * d.min(1.0) * veil).max(0.12);
        c.map(|v| ((v - air * (1.0 - transmission)) / transmission).max(0.0))
    } else {
        let amount = (-d).min(1.0) * 0.7 * (0.35 + 0.65 * veil);
        c.map(|v| v + (air * 0.9 - v) * amount)
    }
}

/// Applies Haze, Texture and Clarity of `s` to a finished picture of `w` x `h` pixels (16-bit, display values). The sizes of the
/// filters are shares of the picture's long edge, so a preview and the full-size picture look alike. A grey picture
/// (`gray`: all three channels equal) is worked on as one channel. `margin` is the strip (pixels left and right, above and below) of
/// black film edge the cut-out holds round the picture: it is no picture, so the planes the effects measure with (the veil, the
/// smoothed luminance) see the nearest picture pixels there instead of black, or a rim of the effect would run along the edge.
pub fn apply(px: &mut [[u16; 3]], w: usize, h: usize, gray: bool, margin: (usize, usize), s: &Settings) { apply_long(px, w, h, gray, margin, s, w.max(h)) }

/// [`apply`] for a piece of a bigger picture: `long` is the long side of that whole picture, in pixels of `px`, which the radii of the effects
/// are a share of (so that a piece at full size gets the same radii as the whole picture at full size).
pub fn apply_long(px: &mut [[u16; 3]], w: usize, h: usize, gray: bool, margin: (usize, usize), s: &Settings, long: usize) {
    if !is_on(s) || w == 0 || h == 0 || px.len() < w * h { return; }
    let px = &mut px[..w * h];
    // a strip that leaves no picture is no strip
    let (mx, my) = (if 2 * margin.0 < w { margin.0 } else { 0 }, if 2 * margin.1 < h { margin.1 } else { 0 });
    let seen = |x: usize, y: usize| px_at(px, w, x.clamp(mx, w - 1 - mx), y.clamp(my, h - 1 - my));
    let (haze, texture, clarity) = ((s.haze / 100.0).clamp(-1.0, 1.0), (s.texture / 100.0).clamp(-1.0, 1.0), (s.clarity / 100.0).clamp(-1.0, 1.0));
    let spare = (s.grain_spare / 100.0).clamp(0.0, 1.0);
    let adams = if s.adams >= 0.5 { (s.adams / 100.0).clamp(0.0, 1.0) } else { 0.0 };
    // the picture itself, without the strip of film edge: where a pixel lies in it, for the sky and the edges
    let (pw, ph) = ((w - 2 * mx).max(1) as f32, (h - 2 * my).max(1) as f32);
    let long = long.max(1) as f32;
    let table = decode_table();
    let dec = |p: [u16; 3]| if gray { let v = table[p[0] as usize]; [v, v, v] } else { [table[p[0] as usize], table[p[1] as usize], table[p[2] as usize]] };

    // the planes, all made from the picture as it is (Dehaze does not change what Clarity and Texture see, as in LightCraft)
    let dark = (haze != 0.0).then(|| {
        let mut m = Plane::new(w, h);
        par_rows(&mut m.data, w, |y, row| for (x, v) in row.iter_mut().enumerate() { *v = dark_of(dec(seen(x, y))); });
        gaussian(&m, (0.02 * long).max(1.0))
    });
    let air = dark.as_ref().map(airlight).unwrap_or(1.0);
    let planes = (clarity != 0.0 || texture != 0.0 || adams > 0.0).then(|| {
        let mut l = Plane::new(w, h);
        par_rows(&mut l.data, w, |y, row| for (x, v) in row.iter_mut().enumerate() { *v = log_lum(dec(seen(x, y))); });
        let q = (clarity != 0.0).then(|| guided_fast(&l, (0.012 * long).max(1.0), CLARITY_EPS));
        let fine = (texture != 0.0 || spare > 0.0).then(|| gaussian(&l, (0.0018 * long).max(0.6)));
        // Korrel sparen compares each pixel's detail with the grain of its tone
        let grain = (spare > 0.0).then(|| fine.as_ref().map(|f| grain_by_tone(&l, f))).flatten();
        // the areas of the Adams look: the same plane, smoothed edge-aware over 4 % of the long edge
        let area = (adams > 0.0).then(|| guided_fast(&l, (0.04 * long).max(1.0), BASE_EPS));
        (l, q, fine, grain, area)
    });

    par_rows(px, w, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let mut c = dec(*p);
            let mut changed = false;
            if let Some(dark) = &dark {
                let hazed = haze_pixel(c, haze, air, dark.data[i]);
                if hazed != c { changed = true; }
                c = hazed;
            }
            if let Some((l, q, fine, grain, area)) = &planes {
                let own = l.data[i];
                // the mid-tone weight sees the log luminance after Dehaze (LightCraft: the base plus the shift Dehaze made)
                let base = if changed { log_lum(c) } else { own };
                let mut delta = 0.0;
                let keep = |d: f32, scale: f32| grain.as_ref().map_or(1.0, |g| grain_weight(spare, d, grain_at(g, own) * scale));
                if let Some(q) = q { let d = own - q.data[i]; delta += clarity_delta(clarity, d, base) * keep(d, CLARITY_GRAIN); }
                if texture != 0.0 && let Some(fine) = fine { let d = own - fine.data[i]; delta += texture_delta(texture, d) * keep(d, 1.0); }
                if let Some(area) = area { delta += adams_delta(adams, own, area.data[i], (x as f32 - mx as f32 + 0.5) / pw, (y as f32 - my as f32 + 0.5) / ph); }
                if delta != 0.0 {
                    let gain = delta.exp2();
                    c = c.map(|v| v * gain);
                    changed = true;
                }
            }
            if !changed { continue; }
            let (mapped, _) = gamut_map(c, LUMA);
            let out = if gray { let e = encode(mapped[1]); [e, e, e] } else { [encode(mapped[0]), encode(mapped[1]), encode(mapped[2])] };
            *p = out;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(haze: f32, texture: f32, clarity: f32) -> Settings { Settings { haze, texture, clarity, ..Settings::default() } }

    /// A grey picture from a function of the position, as display values 0..1.
    fn picture(w: usize, h: usize, f: impl Fn(usize, usize) -> f32) -> Vec<[u16; 3]> {
        (0..w * h).map(|i| { let v = (f(i % w, i / w).clamp(0.0, 1.0) * 65535.0 + 0.5) as u16; [v, v, v] }).collect()
    }

    fn value(p: &[[u16; 3]], w: usize, x: usize, y: usize) -> f32 { p[y * w + x][1] as f32 / 65535.0 }

    /// The mean absolute difference of two pictures, in display values 0..1.
    fn mean_change(a: &[[u16; 3]], b: &[[u16; 3]]) -> f32 { a.iter().zip(b).map(|(p, q)| (p[1] as f32 - q[1] as f32).abs()).sum::<f32>() / (a.len() as f32 * 65535.0) }

    /// The spread of the values of one row segment (a measure of its contrast).
    fn spread(p: &[[u16; 3]], w: usize, y: usize, x0: usize, x1: usize) -> f32 {
        let v: Vec<f32> = (x0..x1).map(|x| value(p, w, x, y)).collect();
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        (v.iter().map(|a| (a - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
    }

    #[test]
    fn nothing_asked_leaves_the_picture_exactly_as_it_is_and_so_does_a_flat_one() {
        let (w, h) = (96usize, 64usize);
        let src = picture(w, h, |x, y| 0.1 + 0.8 * (x as f32 / w as f32) * (0.5 + 0.5 * (y as f32 / h as f32)));
        assert!(!is_on(&settings(0.0, 0.0, 0.0)));
        let mut same = src.clone();
        apply(&mut same, w, h, true, (0, 0), &settings(0.0, 0.0, 0.0));
        assert_eq!(same, src, "no slider, no change");
        // a flat picture has no detail: Clarity and Texture have nothing to work on
        let flat = picture(w, h, |_, _| 0.4);
        let mut f = flat.clone();
        apply(&mut f, w, h, true, (0, 0), &settings(0.0, 100.0, 100.0));
        assert_eq!(f, flat, "no detail, no change");
        let mut f = flat.clone();
        apply(&mut f, w, h, true, (0, 0), &settings(60.0, 0.0, 0.0));
        assert!(mean_change(&f, &flat) < 3e-4, "a flat area is at the airlight, which Dehaze leaves where it is: {}", mean_change(&f, &flat));
    }

    #[test]
    fn adams_burns_the_sky_in_from_the_top_opens_the_shadows_and_burns_the_corners_in() {
        let (w, h) = (240usize, 160usize);
        let adams = |k: f32| Settings { adams: k, ..Settings::default() };
        assert!(is_on(&adams(100.0)) && !is_on(&adams(0.0)) && !is_on(&adams(0.2)));
        // a light sky over a dark land
        let src = picture(w, h, |_, y| if y < 70 { 0.8 } else { 0.04 });
        let mut out = src.clone();
        apply(&mut out, w, h, true, (0, 0), &adams(100.0));
        // the sky is burnt in, and more at the top than lower down
        assert!(value(&out, w, 120, 5) < value(&src, w, 120, 5) - 0.15, "{} -> {}", value(&src, w, 120, 5), value(&out, w, 120, 5));
        assert!(value(&out, w, 120, 5) < value(&out, w, 120, 40) - 0.03, "top {} lower {}", value(&out, w, 120, 5), value(&out, w, 120, 40));
        // the dark land is opened up, in the middle of the picture
        assert!(value(&out, w, 120, 120) > value(&src, w, 120, 120) + 0.01, "{} -> {}", value(&src, w, 120, 120), value(&out, w, 120, 120));
        // and burnt in at the corner: the same land is darker there than in the middle of the lower edge
        assert!(value(&out, w, 5, 150) < value(&out, w, 120, 150) - 0.005, "corner {} middle {}", value(&out, w, 5, 150), value(&out, w, 120, 150));
        // half the strength moves it about half as far
        let mut half = src.clone();
        apply(&mut half, w, h, true, (0, 0), &adams(50.0));
        let (full_drop, half_drop) = (value(&src, w, 120, 5) - value(&out, w, 120, 5), value(&src, w, 120, 5) - value(&half, w, 120, 5));
        assert!(half_drop > 0.3 * full_drop && half_drop < 0.8 * full_drop, "{half_drop} of {full_drop}");
    }

    #[test]
    fn adams_adds_contrast_round_an_area_without_a_halo_at_a_strong_edge() {
        let (w, h) = (400usize, 80usize);
        // gentle stripes of 10 px on mid grey, left; a strong edge at x = 300
        let src = picture(w, h, |x, _| if x >= 300 { 0.85 } else if x < 200 { 0.4 * if (x / 10) % 2 == 0 { 0.94 } else { 1.06 } } else { 0.4 });
        let mut out = src.clone();
        apply(&mut out, w, h, true, (0, 0), &Settings { adams: 100.0, ..Settings::default() });
        let (s0, s1) = (spread(&src, w, 40, 40, 160), spread(&out, w, 40, 40, 160));
        assert!(s1 > s0 * 1.1, "the stripes stand out more: {s0} -> {s1}");
        // the strong edge is still there, and lighter on its light side than on its dark side
        assert!(value(&out, w, 308, 40) - value(&out, w, 292, 40) > 0.15, "the edge stays");
    }

    #[test]
    fn clarity_adds_mid_scale_contrast_without_a_halo_at_a_strong_edge() {
        let (w, h) = (400usize, 80usize);
        // low-contrast stripes of 10 px (a fifth of a stop either way, finer than the filter's window of about 5 px sigma at this
        // size: a plateau wider than the window has nothing to do with it) in the left half, a strong edge (2.4 stops) at x = 300
        let src = picture(w, h, |x, _| if x >= 300 { 0.85 } else if x < 200 { 0.4 * if (x / 10) % 2 == 0 { 0.94 } else { 1.06 } } else { 0.4 });
        let mut up = src.clone();
        apply(&mut up, w, h, true, (0, 0), &settings(0.0, 0.0, 60.0));
        let mut down = src.clone();
        apply(&mut down, w, h, true, (0, 0), &settings(0.0, 0.0, -60.0));
        let (s0, s_up, s_down) = (spread(&src, w, 40, 0, 200), spread(&up, w, 40, 0, 200), spread(&down, w, 40, 0, 200));
        assert!(s_up > s0 * 1.2, "Clarity makes the stripes stand out more: {s0} -> {s_up}");
        assert!(s_down < s0 * 0.8, "negative Clarity softens them: {s0} -> {s_down}");
        // the strong edge itself is hardly touched: no halo on either side
        let step = |p: &[[u16; 3]]| value(p, w, 308, 40) - value(p, w, 292, 40);
        assert!((step(&up) - step(&src)).abs() < 0.12 * step(&src), "the edge keeps its size: {} -> {}", step(&src), step(&up));
    }

    #[test]
    fn texture_adds_fine_contrast_and_tames_strong_edges() {
        let (w, h) = (400usize, 80usize);
        // fine texture of 4 px (a few percent) in the left part, a strong edge at x = 300
        let src = picture(w, h, |x, _| if x >= 300 { 0.9 } else if x < 200 { 0.4 * if (x / 2) % 2 == 0 { 0.96 } else { 1.04 } } else { 0.4 });
        let mut up = src.clone();
        apply(&mut up, w, h, true, (0, 0), &settings(0.0, 80.0, 0.0));
        let mut down = src.clone();
        apply(&mut down, w, h, true, (0, 0), &settings(0.0, -80.0, 0.0));
        let (s0, s_up, s_down) = (spread(&src, w, 40, 20, 180), spread(&up, w, 40, 20, 180), spread(&down, w, 40, 20, 180));
        assert!(s_up > s0 * 1.3, "Texture brings the fine detail out: {s0} -> {s_up}");
        assert!(s_down < s0 * 0.5, "negative Texture smooths it: {s0} -> {s_down}");
        // a strong edge is tamed: it grows far less than the fine detail does
        let step = |p: &[[u16; 3]]| value(p, w, 310, 40) - value(p, w, 290, 40);
        assert!(step(&up) < step(&src) * 1.2, "the strong edge hardly overshoots: {} -> {}", step(&src), step(&up));
    }

    #[test]
    fn haze_takes_the_veil_away_and_negative_haze_adds_it() {
        let (w, h) = (200usize, 100usize);
        // a hazy scene: everything lifted to a light grey veil, the dark objects only down to 0.3, the light ones to 0.75
        let src = picture(w, h, |x, y| if ((x / 20) + (y / 20)) % 2 == 0 { 0.3 } else { 0.75 });
        let mut clear = src.clone();
        apply(&mut clear, w, h, true, (0, 0), &settings(70.0, 0.0, 0.0));
        let mut hazier = src.clone();
        apply(&mut hazier, w, h, true, (0, 0), &settings(-70.0, 0.0, 0.0));
        let (dark, light) = (|p: &[[u16; 3]]| value(p, w, 10, 10), |p: &[[u16; 3]]| value(p, w, 30, 10));
        assert!(dark(&clear) < dark(&src) - 0.05, "the dark parts go deeper: {} -> {}", dark(&src), dark(&clear));
        assert!(light(&clear) >= light(&src) - 0.02, "the lightest parts stay: {} -> {}", light(&src), light(&clear));
        assert!(light(&clear) - dark(&clear) > light(&src) - dark(&src), "more contrast");
        assert!(dark(&hazier) > dark(&src) + 0.03 && light(&hazier) - dark(&hazier) < light(&src) - dark(&src), "negative Haze lifts the blacks and flattens");
    }

    #[test]
    fn the_effects_keep_the_colours_and_a_grey_picture_stays_grey() {
        let (w, h) = (160usize, 80usize);
        let mut coloured: Vec<[u16; 3]> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); let b = 0.25 + 0.2 * (((x / 16) + (y / 16)) % 2) as f32; [(b * 0.9 * 65535.0) as u16, (b * 65535.0) as u16, (b * 0.6 * 65535.0) as u16] }).collect();
        let src = coloured.clone();
        apply(&mut coloured, w, h, false, (0, 0), &settings(0.0, 50.0, 50.0));
        // clarity and texture are one gain on all channels: the ratios stay (up to the 16-bit steps)
        let ratio = |p: [u16; 3]| (decode(p[0]) / decode(p[1]), decode(p[2]) / decode(p[1]));
        let mut moved = 0;
        for (a, b) in src.iter().zip(&coloured) {
            let (ra, rb) = (ratio(*a), ratio(*b));
            assert!((ra.0 - rb.0).abs() < 0.02 && (ra.1 - rb.1).abs() < 0.02, "{a:?} -> {b:?}");
            if a != b { moved += 1; }
        }
        assert!(moved > w * h / 10, "and the picture did change: {moved}");
        // a grey picture is worked on as one channel and comes out with three equal ones
        let mut grey = picture(w, h, |x, y| 0.2 + 0.3 * (((x / 8) + (y / 8)) % 2) as f32);
        apply(&mut grey, w, h, true, (0, 0), &settings(30.0, 40.0, 40.0));
        assert!(grey.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
    }

    fn decode(v: u16) -> f32 { srgb_decode(v as f32 / 65535.0) }

    #[test]
    fn a_preview_and_the_full_picture_get_the_same_effect() {
        // the filters are shares of the long edge: the same scene at half the size changes by about as much
        let scene = |w: usize, h: usize| picture(w, h, |x, y| { let (u, v) = (x as f32 / w as f32, y as f32 / h as f32); 0.15 + 0.5 * u * v + if ((u * 10.0) as usize + (v * 6.0) as usize) % 2 == 0 { 0.06 } else { -0.06 } });
        let change = |w: usize, h: usize| { let src = scene(w, h); let mut out = src.clone(); apply(&mut out, w, h, true, (0, 0), &settings(30.0, 40.0, 60.0)); mean_change(&out, &src) };
        let (full, half) = (change(800, 480), change(400, 240));
        assert!(full > 0.002 && (full - half).abs() < 0.3 * full, "full {full}, half {half}");
    }

    /// A grey scene as display values: a gradient, a hazy lifted area, fine texture, mid-scale stripes and a strong edge.
    fn scene(x: usize, y: usize, w: usize, h: usize) -> f32 {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let mut d = 0.12 + 0.55 * u * (0.6 + 0.4 * v);
        if u > 0.55 && v < 0.55 { d = 0.45 + 0.3 * d; }
        if ((x / 9) + (y / 9)) % 2 == 0 && u < 0.5 { d *= 1.07; }
        if ((x / 2) + (y / 2)) % 2 == 0 && v > 0.55 { d *= 0.95; }
        if u > 0.8 && v > 0.6 { d = 0.9; }
        d.clamp(0.0, 1.0)
    }

    #[test]
    fn it_gives_the_picture_what_lightcrafts_own_pipeline_gives_a_grey_one() {
        use lightcraft_develop::{DevelopSettings, controls};
        use lightcraft_pipeline::{RenderRequest, SourceInfo, render};
        use lightcraft_raster::Rgb32f;
        let (w, h) = (480usize, 320usize);
        // the same picture as LightCraft's scene-linear source (a grey one: the colour primaries do not matter) and as our display values
        let src = Rgb32f::from_fn(w, h, |x, y| { let l = srgb_decode(scene(x, y, w, h)); [l, l, l] });
        let ours_src = picture(w, h, |x, y| scene(x, y, w, h));
        let lightcraft = |set: &[(&str, f64)]| {
            let mut s = DevelopSettings::default();
            for (id, v) in set { controls::set(&mut s, id, *v); }
            render(&src, &SourceInfo::default(), &s, &RenderRequest::fit(w, h)).image
        };
        let ours = |haze: f32, texture: f32, clarity: f32| { let mut p = ours_src.clone(); apply(&mut p, w, h, true, (0, 0), &settings(haze, texture, clarity)); p };
        // how far two renders are apart, in 8-bit codes, away from the picture's edges: (mean, share of pixels more than 3 codes off)
        let compare = |lc: &lightcraft_raster::Rgba8, p: &[[u16; 3]]| {
            let (mut sum, mut far, mut n) = (0.0f64, 0usize, 0usize);
            for y in 24..h - 24 { for x in 24..w - 24 {
                let a = lc.get(x, y)[1] as f64;
                let b = (p[y * w + x][1] as f64 / 257.0).round();
                sum += (a - b).abs(); n += 1;
                if (a - b).abs() > 3.0 { far += 1; }
            } }
            (sum / n as f64, far as f64 / n as f64)
        };
        // the baseline: LightCraft with nothing asked hands the picture back (so what differs below is the effects)
        let base = lightcraft(&[]);
        let (mean, far) = compare(&base, &ours(0.0, 0.0, 0.0));
        assert!(mean < 1.0 && far < 0.01, "LightCraft without effects is the picture: mean {mean}, far {far}");
        for (name, set, (haze, texture, clarity)) in [
            ("clarity", vec![("effects.clarity", 60.0)], (0.0, 0.0, 60.0)),
            ("texture", vec![("effects.texture", 60.0)], (0.0, 60.0, 0.0)),
            ("haze", vec![("effects.dehaze", 50.0)], (50.0, 0.0, 0.0)),
            ("haze negative", vec![("effects.dehaze", -50.0)], (-50.0, 0.0, 0.0)),
            ("all three", vec![("effects.clarity", 40.0), ("effects.texture", 40.0), ("effects.dehaze", 30.0)], (30.0, 40.0, 40.0)),
        ] {
            let lc = lightcraft(&set);
            let (mean, far) = compare(&lc, &ours(haze, texture, clarity));
            let moved = compare(&base, &ours(haze, texture, clarity)).0;
            assert!(mean < 0.8 && far < 0.01, "{name}: mean {mean}, far {far}");
            // and the effect is really there: LightCraft's result is far from the plain picture, ours is as far
            assert!(moved > 0.3, "{name}: the effect changes the picture: {moved}");
        }
    }

    #[test]
    fn the_black_film_edge_is_no_picture_so_no_rim_of_the_effect_runs_along_it() {
        let (w, h) = (400usize, 300usize);
        let (mx, my) = (12usize, 9usize);
        // a grey picture (with a little texture for Texture and Clarity to work on) in a strip of black film edge
        let inside = |x: usize, y: usize| !(x < mx || x >= w - mx || y < my || y >= h - my);
        for (name, set, textured) in [("haze", settings(100.0, 0.0, 0.0), false), ("texture", settings(0.0, 100.0, 0.0), true), ("clarity", settings(0.0, 0.0, 100.0), true)] {
            // (for Haze a bright patch sets the airlight: a uniform picture at the airlight would not change at all)
            let scene = picture(w, h, |x, y| if !inside(x, y) { 0.0 } else if textured { 0.5 + if ((x / 3) + (y / 3)) % 2 == 0 { 0.015 } else { -0.015 } } else if (280..340).contains(&x) && (120..180).contains(&y) { 0.85 } else { 0.4 });
            let at = |margin: (usize, usize)| { let mut p = scene.clone(); apply(&mut p, w, h, true, margin, &set); p };
            let (with, without) = (at((mx, my)), at((0, 0)));
            // the change a few pixels inside the picture, against deep inside it at the same phase of the texture: the same, once the
            // strip is known
            let (x_near, x_deep) = (mx + 4, w / 2 - (w / 2 - (mx + 4)) % 6);
            let change = |p: &[[u16; 3]], x: usize| (value(p, w, x, h / 2) - value(&scene, w, x, h / 2)).abs();
            let (rim_with, rim_without) = ((change(&with, x_near) - change(&with, x_deep)).abs(), (change(&without, x_near) - change(&without, x_deep)).abs());
            assert!(rim_with <= rim_without + 1e-6, "{name}: knowing the strip does not make it worse: {rim_with} against {rim_without}");
            if name == "haze" { assert!(rim_without > 0.01 && rim_with < 0.003, "haze: a rim of {rim_without} without the strip, {rim_with} with it"); }
            // and the strip itself stays black
            assert!(value(&with, w, 3, h / 2) < 0.002, "{name}: the black film edge stays black");
        }
    }

    #[test]
    fn korrel_sparen_takes_the_effect_off_grain_sized_detail_and_leaves_real_structure() {
        // the weight: all of it at an edge, less the nearer the detail is to the typical detail of the place, and nothing taken at 0
        assert_eq!(grain_weight(0.0, 0.01, 0.1), 1.0);
        assert!((grain_weight(1.0, 0.6, 0.1) - 1.0).abs() < 1e-6, "six times the grain is an edge");
        assert!(grain_weight(1.0, 0.1, 0.1) < 0.05, "the grain's own size is grain");
        assert!(grain_weight(1.0, 0.18, 0.1) < grain_weight(1.0, 0.25, 0.1));
        assert!((grain_weight(0.5, 0.0, 0.1) - 0.5).abs() < 1e-6, "half of the sparing: half of the effect");
        // a flat grey picture with grain (about a tenth of a stop), and in its right half bars of 24 px with edges of 1.4 stops
        let (w, h) = (400usize, 200usize);
        let mut seed = 5u32;
        let mut next = move || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5 };
        let grain: Vec<f32> = (0..w * h).map(|_| next()).collect();
        let src = picture(w, h, |x, y| { let g = grain[y * w + x]; let structure = if x >= 200 { if (x / 24) % 2 == 0 { 1.45 } else { 0.55 } } else { 1.0 }; 0.4 * structure * (1.0 + 0.12 * g) });
        let with = |spare: f32| Settings { texture: 80.0, clarity: 60.0, grain_spare: spare, ..settings(0.0, 80.0, 60.0) };
        let run = |spare: f32| { let mut p = src.clone(); apply(&mut p, w, h, true, (0, 0), &with(spare)); p };
        let (plain, spared) = (run(0.0), run(100.0));
        // the grain (left half, away from the edge): how much louder than the source
        let loud = |p: &[[u16; 3]]| spread(p, w, 100, 20, 180) / spread(&src, w, 100, 20, 180);
        assert!(loud(&plain) > 1.2, "without sparing the grain is raised: x{}", loud(&plain));
        assert!(loud(&spared) < 1.0 + 0.4 * (loud(&plain) - 1.0), "with it the grain is hardly raised: x{} against x{}", loud(&spared), loud(&plain));
        // the edges of the bars (at 216, 240, ...): the step across one, a pixel either side of it, is what the effect made of it
        let step = |p: &[[u16; 3]]| (0..8).map(|k| { let rows = 20 + k * 20; (value(p, w, 216, rows) - value(p, w, 215, rows)).abs() }).sum::<f32>() / 8.0;
        let (s0, s_plain, s_spared) = (step(&src), step(&plain), step(&spared));
        let (made, kept) = ((s_plain - s0).abs(), (s_spared - s0).abs());
        assert!(kept > 0.6 * made, "the edges keep most of the effect: {s0} -> {s_spared} against {s_plain}");
    }

    #[test]
    fn the_formulas_are_lightcrafts() {
        // Dehaze: a pixel at the airlight is a fixed point, the transmission has a floor, negative Dehaze pulls towards 0.9 A
        let a = 0.5;
        let same = haze_pixel([a; 3], 1.0, a, a);
        assert!(same.iter().all(|v| (v - a).abs() < 1e-6), "{same:?}");
        let crushed = haze_pixel([0.18; 3], 1.0, a, a);
        assert!(crushed[0] < 0.02, "full Dehaze in a full veil crushes a mid grey: {crushed:?}");
        let floor = haze_pixel([0.8; 3], 1.0, a, a);
        assert!((floor[0] - (0.8 - a * (1.0 - 0.12)) / 0.12).abs() < 1e-4, "the transmission stops at 0.12: {floor:?}");
        let pulled = haze_pixel([0.9; 3], -1.0, a, 0.0);
        assert!(pulled[0] < 0.9 && pulled[0] > 0.9 * a, "{pulled:?}");
        assert!(haze_pixel([0.02; 3], -1.0, a, 0.0)[0] > 0.04, "negative Dehaze lifts even a clear area's blacks");
        // Clarity: nothing without detail, weighted to the mid-tones but never below 0.35 of the weight, detail limited to 2.5 stops
        assert_eq!(clarity_delta(1.0, 0.0, 0.0), 0.0);
        assert!(clarity_delta(1.0, 1.0, 0.0) > clarity_delta(1.0, 1.0, 6.0) && clarity_delta(1.0, 1.0, 9.0) > 0.85 * 0.349);
        assert!((clarity_delta(1.0, 8.0, 0.0) - 0.85 * 2.5).abs() < 1e-5 && clarity_delta(-1.0, 1.0, 0.0) < 0.0);
        // Texture: proportional for small detail, tamed for strong, limited to a stop of detail
        assert_eq!(texture_delta(1.0, 0.0), 0.0);
        assert!((texture_delta(1.0, 0.1) / 0.1 - 1.1).abs() < 1e-5);
        assert!(texture_delta(1.0, 1.0) / 1.0 < texture_delta(1.0, 0.2) / 0.2);
        assert!((texture_delta(1.0, 5.0) - 1.1 * 0.4).abs() < 1e-5, "{}", texture_delta(1.0, 5.0));
    }
}
