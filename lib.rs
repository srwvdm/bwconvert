//! negconvert core: scanned negative (DNG / ARW) -> straightened, cut-out, mirrored positive, using the lightcraft-film
//! conversion. Shared by the command line (`negconvert`) and the window (`negconvert-gui`).
use lightcraft_film::{Converter, Encoding, Look, MeasureOptions, Preset, Sliders, Tone, WbPreset, color::luminance, measure::measure};
use lightcraft_raw::demosaic::Method;
#[macro_use]
mod lang;
pub use lang::{Language, decimals, english, language, load_language, save_language, set_language};
mod dodge;
mod copy;
mod detail;
mod effects;
mod recovery;
mod zones;
mod dust;
pub mod dustclass;
pub mod sky;
mod lens;
pub mod flatfield;
pub mod mono;
pub mod scancheck;
pub mod focus;
pub mod framecheck;
pub mod fieldfit;
mod icc;
mod tiffpar;
pub mod digitaal;
pub mod contactvel;
pub use digitaal::{GreyFrom, WhiteBalance, default_settings as digital_settings};
pub use scancheck::ScanCheck;
mod paper;
pub use paper::{MAX_BRIGHTNESS, GRADES, DEFAULT_GRADE, advised_grade, grade_index, grade_name, iso_range, parse_grade};
pub use lens::{LensOptions, apply_with_grid, lens_names, profile_for, WARP_GRID};

pub use dodge::{Mask, Region, StrokeAccum};
pub use copy::{copy_settings, standard_groups as standard_copy_groups, Group as CopyGroup, GROUPS as COPY_GROUPS};
pub use zones::{zone0_max, zone10_min, compose_curves, contrast_curve, gamma_curve, ClipField, clip_field, clip_field_from_flags, curve_at as zone_curve_at, zone_curve, COLORS as ZONE_COLORS, ROMAN as ZONE_ROMAN, ZONES, ZoneField, ZoneLabel, lightness_of as zone_lightness, zone_field, zone_grid, zone_of};
pub use dust::{Hair, Mode, Spot, find as find_dust, find_surround as find_dust_surround, find_ranked as find_dust_ranked, find_hairs, pick_source, remove_hairs, LogPicture, SpotShadow, spot_shadows, follow_spot, drop_strays, FOLLOW_SCALE};
use std::borrow::Cow;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(crate) fn median(v: &mut [f32]) -> f32 { v.sort_by(|a, b| a.total_cmp(b)); v[v.len() / 2] }

/// Least-squares line y = a + b x with one outlier-rejection pass.
fn fit(pts: &[(f32, f32)]) -> Option<(f32, f32)> {
    let ls = |p: &[(f32, f32)]| -> Option<(f32, f32)> {
        let n = p.len() as f32; if n < 8.0 { return None; }
        let (sx, sy) = p.iter().fold((0.0, 0.0), |a, q| (a.0 + q.0, a.1 + q.1));
        let (mx, my) = (sx / n, sy / n);
        let (mut sxx, mut sxy) = (0.0, 0.0);
        for q in p { sxx += (q.0 - mx) * (q.0 - mx); sxy += (q.0 - mx) * (q.1 - my); }
        if sxx == 0.0 { return None; }
        let b = sxy / sxx; Some((my - b * mx, b))
    };
    // robust: refit on the points closest to the line, twice
    let (mut a, mut b) = ls(pts)?;
    for _ in 0..2 {
        let mut res: Vec<f32> = pts.iter().map(|q| (q.1 - (a + b * q.0)).abs()).collect();
        res.sort_by(|x, y| x.total_cmp(y));
        let tol = (res[res.len() / 2] * 3.0).max(2.0);
        let keep: Vec<_> = pts.iter().copied().filter(|q| (q.1 - (a + b * q.0)).abs() <= tol).collect();
        (a, b) = ls(&keep)?;
    }
    Some((a, b))
}

/// Largest spread ((p90 - p10) / median down a column) of a column that still counts as rebate.
const REBATE_SPREAD: f32 = 0.5;

#[derive(Clone, Copy)]
struct Frame { cx: f32, cy: f32, cw: usize, ch: usize, theta: f32, base: [f32; 3] }

/// The picture area made larger by `edge` (a fraction of its size) on every side, to take a strip of the black film edge
/// along, as far as that stays inside the scan and inside the lit opening of the holder (so no holder gets in).
fn grow_frame(f: Frame, edge: f32, w: usize, h: usize, window: Option<(f32, f32, f32, f32, f32)>) -> Frame {
    if edge <= 0.0 { return f; }
    let (mut x0, mut x1, mut y0, mut y1) = (2.0f32, w as f32 - 3.0, 2.0f32, h as f32 - 3.0);
    if let Some((xl, xr, yt, yb, _)) = window {
        let step = 5.0;
        let (mx, my) = ((xr - xl) * step * 0.01, (yb - yt) * step * 0.01);
        (x0, x1, y0, y1) = (x0.max(xl * step + mx), x1.min(xr * step - mx), y0.max(yt * step + my), y1.min(yb * step - my));
    }
    let (s, c) = f.theta.sin_cos();
    // grown by kx (width) and ky (height) times the edge on every side
    let fits = |kx: f32, ky: f32| -> bool {
        let (cw, ch) = (f.cw as f32 * (1.0 + 2.0 * edge * kx), f.ch as f32 * (1.0 + 2.0 * edge * ky));
        [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().all(|(sx, sy)| {
            let (du, dv) = (sx * cw / 2.0, sy * ch / 2.0);
            let (x, y) = (f.cx + du * c - dv * s, f.cy + du * s + dv * c);
            x >= x0 && x <= x1 && y >= y0 && y <= y1
        })
    };
    if std::env::var("NEGDEBUG_EDGE").is_ok() { eprintln!("rand: kader {}x{} bij ({:.0},{:.0}), toegestaan x {x0:.0}..{x1:.0} y {y0:.0}..{y1:.0}, past: {}", f.cw, f.ch, f.cx, f.cy, fits(0.0, 0.0)); }
    if !fits(0.0, 0.0) { return f; }
    // each direction as far as it goes, up to the full edge
    let reach = |along_width: bool| -> f32 {
        let ok = |k: f32| if along_width { fits(k, 0.0) } else { fits(0.0, k) };
        if ok(1.0) { return 1.0; }
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..14 { let mid = (lo + hi) / 2.0; if ok(mid) { lo = mid; } else { hi = mid; } }
        lo
    };
    let (kx, ky) = (reach(true), reach(false));
    Frame { cw: (f.cw as f32 * (1.0 + 2.0 * edge * kx)).round() as usize, ch: (f.ch as f32 * (1.0 + 2.0 * edge * ky)).round() as usize, ..f }
}

/// The share of the grown picture area's width and height that is film edge, on each side, given its size before and after growing.
fn film_edge_of(before: (usize, usize), after: (usize, usize)) -> (f32, f32) {
    let side = |b: usize, a: usize| a.saturating_sub(b) as f32 / 2.0 / a.max(1) as f32;
    (side(before.0, after.0), side(before.1, after.1))
}

/// The film formats the frame finder knows: a name the window offers, the shape (long side / short side) and what to call it. The
/// frame of 6 x 4,5 is 3:4 (a frame that stands upright in the holder), a 6 x 7 is about 4:5, a 135 frame is 24 x 36 mm, 2:3.
pub const FORMATS: [(&str, f32, &str); 6] = [
    ("135", 1.5, "135 (24 x 36 mm, 2:3)"),
    ("6x4,5", 4.0 / 3.0, "6 x 4,5 (3:4)"),
    ("6x6", 1.0, "6 x 6 (1:1)"),
    ("6x7", 1.25, "6 x 7 (4:5)"),
    ("6x9", 1.5, "6 x 9 (2:3)"),
    ("4x5", 1.25, "4 x 5 (4:5)"),
];

/// The shape (long side / short side) of the frame of a film format as typed in the Film tab (`135`, `kleinbeeld`, `120 6x7`, `6x4,5`, `4x5`...);
/// None when the text is empty or not one the finder knows.
pub fn format_ratio(text: &str) -> Option<f32> {
    let t: String = text.to_lowercase().chars().filter(|c| !c.is_whitespace()).map(|c| match c { '×' | '*' => 'x', '.' => ',', c => c }).collect();
    let has = |names: &[&str]| names.iter().any(|n| t.contains(n));
    if has(&["6x4,5", "4,5x6", "645", "6x4"]) { Some(4.0 / 3.0) }
    else if has(&["6x12"]) { Some(2.0) }
    else if has(&["6x9"]) { Some(1.5) }
    else if has(&["6x7"]) { Some(1.25) }
    else if has(&["6x6"]) { Some(1.0) }
    else if has(&["4x5", "5x4"]) { Some(1.25) }
    else if has(&["135", "35mm", "kleinbeeld", "24x36", "36x24"]) { Some(1.5) }
    else { None }
}

/// A shape as the usual ratio ("2:3"), or the number.
pub fn ratio_text(ratio: f32) -> String {
    match FORMATS.iter().find(|(_, r, _)| (r - ratio).abs() < 0.005) {
        Some((_, r, _)) if (r - 1.0).abs() < 0.005 => "1:1".to_string(),
        Some((_, r, _)) => { let (a, b) = if (r - 1.5).abs() < 0.005 { (2, 3) } else if (r - 4.0 / 3.0).abs() < 0.005 { (3, 4) } else { (4, 5) }; format!("{a}:{b}") }
        None => decimals(format!("{ratio:.2}")),
    }
}

/// How clearly the four edges of a frame stand out in the scan: for each, the difference between the light just outside and just
/// inside it over a stretch of the middle of the edge (as a share of the lighter), added up. A real frame lies on steps (the rebate
/// or the holder against the picture); a frame whose edge lies in the middle of a picture does not.
fn edge_strength(data: &[[f32; 3]], w: usize, h: usize, f: &Frame) -> f32 {
    let at = |x: f32, y: f32| -> f32 { data[(y.round().clamp(0.0, h as f32 - 1.0) as usize) * w + x.round().clamp(0.0, w as f32 - 1.0) as usize][1] };
    let (hw, hh) = (f.cw as f32 / 2.0, f.ch as f32 / 2.0);
    // the distances are those of a full scan (9500 px along the long side), so a reduced scan gives the same answer
    let unit = w.max(h) as f32 / 9500.0;
    // across the edge at `edge` (x for a vertical one, y for a horizontal one), along it from `a` to `b`; `out` is -1 or 1: where outside lies
    let step = |vertical: bool, edge: f32, a: f32, b: f32, out: f32| -> f32 {
        let (mut o, mut i, mut n) = (0.0f32, 0.0f32, 0.0f32);
        for k in 0..16 {
            let t = a + (b - a) * k as f32 / 15.0;
            for d in 0..4 {
                let off = (30.0 + 30.0 * d as f32) * unit;
                let (po, pi) = (edge + out * off, edge - out * off);
                let (vo, vi) = if vertical { (at(po, t), at(pi, t)) } else { (at(t, po), at(t, pi)) };
                o += vo; i += vi; n += 1.0;
            }
        }
        let (o, i) = (o / n, i / n);
        (o - i).abs() / o.max(i).max(1e-4)
    };
    let (cx, cy) = (f.cx, f.cy);
    step(true, cx - hw, cy - hh * 0.4, cy + hh * 0.4, -1.0) + step(true, cx + hw, cy - hh * 0.4, cy + hh * 0.4, 1.0)
        + step(false, cy - hh, cx - hw * 0.4, cx + hw * 0.4, -1.0) + step(false, cy + hh, cx - hw * 0.4, cx + hw * 0.4, 1.0)
}

/// Gives a found frame the shape of its film format when it lies 3 to 45 % off (the format lies either way round, landscape or
/// portrait: the nearer one counts). One of its sides was measured badly, and either can be. A frame found by its rebate edges
/// keeps its longer side and follows the shape in the other. A frame taken from the holder's opening (`from_opening`), whose sides are all
/// rough, is tried every way that keeps one direction and fits in the opening (`limits`: x0, x1, y0, y1 in scan pixels): the width kept
/// and the height following from the shape, or the other way round, each fixed at one edge or in the middle; the one whose four edges lie
/// on the clearest steps in the scan (`strength`) wins, the bigger one when they tie. That is how one clear side is enough: the frame
/// that has the clear edges where the shape puts them is the right one. None when it needs no change, is too far off to be this
/// format, or does not fit.
fn fit_ratio(f: Frame, ratio: f32, limits: (f32, f32, f32, f32), from_opening: bool, strength: &dyn Fn(&Frame) -> f32) -> Option<Frame> {
    let (cw, ch) = (f.cw as f32, f.ch as f32);
    if cw < 16.0 || ch < 16.0 || !(ratio >= 1.0) { return None; }
    let a = cw / ch;
    let e = if (a.ln() - ratio.ln()).abs() <= (a.ln() + ratio.ln()).abs() { ratio } else { 1.0 / ratio };
    let dev = (a / e).ln();
    if dev.abs() < 0.03 || dev.abs() > 0.45 { return None; }
    let (s, c) = f.theta.sin_cos();
    let place = |cx: f32, cy: f32, w: f32, h: f32| -> Option<Frame> {
        let (ex, ey) = ((w * c.abs() + h * s.abs()) / 2.0, (w * s.abs() + h * c.abs()) / 2.0);
        let (x0, x1, y0, y1) = limits;
        if x1 - x0 < 2.0 * ex || y1 - y0 < 2.0 * ey { return None; }
        Some(Frame { cx: cx.clamp(x0 + ex, x1 - ex), cy: cy.clamp(y0 + ey, y1 - ey), cw: w.round() as usize, ch: h.round() as usize, ..f })
    };
    let (kw_w, kw_h, kh_w, kh_h) = (cw, cw / e, ch * e, ch);
    if !from_opening {
        let (keep_w, keep_h) = (place(f.cx, f.cy, kw_w, kw_h), place(f.cx, f.cy, kh_w, kh_h));
        return if cw >= ch { keep_w.or(keep_h) } else { keep_h.or(keep_w) };
    }
    let mut candidates: Vec<Frame> = Vec::new();
    // the width kept: the height follows, fixed at the top, in the middle or at the bottom
    for cy in [f.cy - ch / 2.0 + kw_h / 2.0, f.cy, f.cy + ch / 2.0 - kw_h / 2.0] { candidates.extend(place(f.cx, cy, kw_w, kw_h)); }
    // the height kept: the width follows, fixed at the left, in the middle or at the right
    for cx in [f.cx - cw / 2.0 + kh_w / 2.0, f.cx, f.cx + cw / 2.0 - kh_w / 2.0] { candidates.extend(place(cx, f.cy, kh_w, kh_h)); }
    // the frame fills the holder's opening along its height (the format and the holder belong together): its size follows from
    // that and the shape, fixed at the left, in the middle or at the right of the frame found
    if cw >= ch && e >= 1.0 {
        let hh = (limits.3 - limits.2) * 0.96;
        for cx in [f.cx - cw / 2.0 + hh * e / 2.0, f.cx, f.cx + cw / 2.0 - hh * e / 2.0] { candidates.extend(place(cx, (limits.2 + limits.3) / 2.0, hh * e, hh)); }
    }
    let score = |g: &Frame| strength(g) + 1e-6 * (g.cw * g.ch) as f32 / 1e6;
    if std::env::var("NEGDEBUG_FIT").is_ok() { for g in &candidates { eprintln!("vorm: kandidaat midden ({:.0},{:.0}) {}x{} sterkte {:.3}", g.cx, g.cy, g.cw, g.ch, strength(g)); } eprintln!("vorm: gevonden midden ({:.0},{:.0}) {}x{} grenzen {:?}", f.cx, f.cy, f.cw, f.ch, limits); }
    candidates.into_iter().fold(None, |best: Option<(f32, Frame)>, g| { let sc = score(&g); if best.as_ref().is_none_or(|(b, _)| sc > *b + 1e-6) { Some((sc, g)) } else { best } }).map(|(_, g)| g)
}

/// Finds a single film frame (bright rebate around a darker picture, dark surround). None for a bare sheet.
fn find_frame(data: &[[f32; 3]], w: usize, h: usize) -> Option<Frame> {
    let step = 5usize;
    let (ow, oh) = (w / step, h / step);
    let g = |x: usize, y: usize| data[(y * step) * w + x * step][1];
    let mut mid: Vec<f32> = (oh * 4 / 10..oh * 6 / 10).step_by(3).flat_map(|y| (ow * 4 / 10..ow * 6 / 10).step_by(3).map(move |x| (x, y))).map(|(x, y)| g(x, y)).collect();
    let md = median(&mut mid);
    let mut all: Vec<f32> = (0..oh).step_by(4).flat_map(|y| (0..ow).step_by(4).map(move |x| (x, y))).map(|(x, y)| g(x, y)).collect();
    all.sort_by(|a, b| a.total_cmp(b));
    let p99 = all[all.len() * 99 / 100];
    // between the picture and the bright rebate; a thin (light) negative has a picture close to the rebate
    let thr = (md * 5.0).min(md + 0.5 * (p99 - md)).max(0.08);
    if std::env::var("NEGDEBUG").is_ok() { eprintln!("median {md:.3} p99 {p99:.3}"); }
    let (cx, cy) = (ow / 2, oh / 2);
    if std::env::var("NEGDEBUG").is_ok() { eprintln!("thr {thr:.3} centre {:.3}", g(cx, cy)); }
    if g(cx, cy) >= thr { return None; }
    let scan = |x0: usize, y0: usize, dx: isize, dy: isize| -> Option<usize> {
        let (mut x, mut y) = (x0 as isize, y0 as isize);
        loop {
            x += dx; y += dy;
            if x < 0 || y < 0 || x >= ow as isize || y >= oh as isize { return None; }
            let (px, py) = (((x - dx * 3).max(0) as usize).min(ow - 1), ((y - dy * 3).max(0) as usize).min(oh - 1));
            if g(x as usize, y as usize) > thr && g(px, py) < thr { return Some(if dx != 0 { x as usize } else { y as usize }); }
        }
    };
    let (mut l, mut r, mut t, mut b) = (vec![], vec![], vec![], vec![]);
    for y in (oh * 3 / 10)..(oh * 7 / 10) {
        if let Some(x) = scan(cx, y, -1, 0) { l.push((y as f32, x as f32)); }
        if let Some(x) = scan(cx, y, 1, 0) { r.push((y as f32, x as f32)); }
    }
    // the picture's lower edge can look like the rebate (light water): find the rebate's outer edge from outside
    // and take the top rebate's width for the bottom one
    let out_thr = 0.2f32;
    let from_out = |x: usize, down: bool| -> Option<usize> {
        let ys: Box<dyn Iterator<Item = usize>> = if down { Box::new(0..oh) } else { Box::new((0..oh).rev()) };
        for y in ys { if g(x, y) > out_thr && g(x, if down { (y + 3).min(oh - 1) } else { y.saturating_sub(3) }) > out_thr { return Some(y); } }
        None
    };
    let mut wtop = vec![];
    for x in (ow * 3 / 10)..(ow * 7 / 10) {
        if let Some(y) = scan(x, cy, 0, -1) { t.push((x as f32, y as f32)); if let Some(yo) = from_out(x, true) { wtop.push(y as f32 - yo as f32); } }
    }
    if std::env::var("NEGDEBUG").is_ok() { eprintln!("edges l{} r{} t{} wtop{}", l.len(), r.len(), t.len(), wtop.len()); }
    if wtop.is_empty() { return None; }
    let wtop = median(&mut wtop);
    for x in (ow * 3 / 10)..(ow * 7 / 10) { if let Some(yo) = from_out(x, false) { b.push((x as f32, yo as f32 - wtop)); } }
    if std::env::var("NEGDEBUG").is_ok() { eprintln!("b{} fits l{:?} r{:?} t{:?} b{:?}", b.len(), fit(&l), fit(&r), fit(&t), fit(&b)); }
    let (fl, fr, ft, fb) = (fit(&l)?, fit(&r)?, fit(&t)?, fit(&b)?);
    let theta = ((ft.1.atan() + fb.1.atan()) / 2.0 + (-fl.1.atan() - fr.1.atan()) / 2.0) / 2.0;
    let (xl, xr, yt, yb) = (fl.0 + fl.1 * cy as f32, fr.0 + fr.1 * cy as f32, ft.0 + ft.1 * cx as f32, fb.0 + fb.1 * cx as f32);
    let (cw, ch) = (((xr - xl) * step as f32 * 0.996) as usize, ((yb - yt) * step as f32 * 0.996) as usize);
    // a frame must be a believable part of the scan
    if std::env::var("NEGDEBUG").is_ok() { eprintln!("cw {cw} ch {ch} theta {theta}"); }
    if cw < w / 3 || ch < h / 3 || cw > w || ch > h || theta.abs() > 0.2 { return None; }
    // film base: the clear rebate just outside the left edge
    let mut base = [vec![], vec![], vec![]];
    for y in (oh * 3 / 10)..(oh * 7 / 10) { for x in (xl as usize).saturating_sub(40)..(xl as usize).saturating_sub(12) {
        let p = data[(y * step) * w + x * step]; for k in 0..3 { base[k].push(p[k]); } } }
    if base[0].is_empty() { return None; }
    let base = [median(&mut base[0]), median(&mut base[1]), median(&mut base[2])];
    Some(Frame { cx: (xl + xr) / 2.0 * step as f32, cy: (yt + yb) / 2.0 * step as f32, cw, ch, theta, base })
}

/// The lit opening of the (opaque) holder in preview pixels (step 5): xl, xr, yt, yb and the tilt.
fn window_rect(data: &[[f32; 3]], w: usize, h: usize) -> Option<(f32, f32, f32, f32, f32)> {
    // a holder is rigid: a large estimated tilt is noise on the edges, not a tilted film
    window_rect_raw(data, w, h).map(|(l, r, t, b, theta)| (l, r, t, b, if theta.abs() > 0.012 { 0.0 } else { theta }))
}

/// [`window_rect`] with the tilt as it was measured (radians, clockwise), however large.
pub(crate) fn window_rect_raw(data: &[[f32; 3]], w: usize, h: usize) -> Option<(f32, f32, f32, f32, f32)> {
    window_edges(data, w, h).map(|e| (e.rect[0], e.rect[1], e.rect[2], e.rect[3], e.theta))
}

/// The opening of the holder as [`window_rect`] finds it, with what each of the four edges says about the turn.
pub(crate) struct WindowEdges {
    /// xl, xr, yt, yb in preview pixels (step 5).
    pub rect: [f32; 4],
    /// The tilt as [`window_rect_raw`] gives it (radians, clockwise).
    pub theta: f32,
    /// The turn each edge says (radians, clockwise): top, right, bottom, left; None where the edge was hidden by a dark picture edge, so its
    /// slope is not known.
    pub turn: [Option<f32>; 4],
}

pub(crate) fn window_edges(data: &[[f32; 3]], w: usize, h: usize) -> Option<WindowEdges> {
    let step = 5usize;
    let (ow, oh) = (w / step, h / step);
    let g = |x: usize, y: usize| data[(y * step) * w + x * step][1];
    let mut all: Vec<f32> = (0..oh).step_by(4).flat_map(|y| (0..ow).step_by(4).map(move |x| (x, y))).map(|(x, y)| g(x, y)).collect();
    all.sort_by(|a, b| a.total_cmp(b));
    // low: only the opaque holder is darker than any film, even a dense picture
    let thr = (all[all.len() * 99 / 100] * 0.15).max(0.025);
    let first = |pts: &mut dyn Iterator<Item = (usize, usize)>, k: usize| -> Option<usize> {
        let v: Vec<(usize, usize)> = pts.collect();
        v.windows(4).find(|win| win.iter().all(|&(x, y)| g(x, y) > thr)).map(|win| if k == 0 { win[0].0 } else { win[0].1 })
    };
    let (mut l, mut r, mut t, mut b) = (vec![], vec![], vec![], vec![]);
    for y in (oh * 2 / 10)..(oh * 8 / 10) {
        if let Some(x) = first(&mut (0..ow).map(|x| (x, y)), 0) { l.push((y as f32, x as f32)); }
        if let Some(x) = first(&mut (0..ow).rev().map(|x| (x, y)), 0) { r.push((y as f32, x as f32)); }
    }
    for x in (ow * 2 / 10)..(ow * 8 / 10) {
        if let Some(y) = first(&mut (0..oh).map(|y| (x, y)), 1) { t.push((x as f32, y as f32)); }
        if let Some(y) = first(&mut (0..oh).rev().map(|y| (x, y)), 1) { b.push((x as f32, y as f32)); }
    }
    if std::env::var("NEGDEBUG").is_ok() { eprintln!("holder thr {thr:.3} points l{} r{} t{} b{}", l.len(), r.len(), t.len(), b.len()); }
    let (mut fl, mut fr, mut ft, mut fb) = (fit(&l)?, fit(&r)?, fit(&t)?, fit(&b)?);
    // a dark picture edge can hide the holder's edge for part of its length (detection only ever finds it too late):
    // when most points sit further out than the fitted line, take that outer level (and ignore tilt on that side)
    let outer = |pts: &[(f32, f32)], line: (f32, f32), low: bool| -> ((f32, f32), bool) {
        let mut v: Vec<f32> = pts.iter().map(|q| q.1).collect();
        v.sort_by(|a, b| a.total_cmp(b));
        let e = if low { v[v.len() / 10] } else { v[v.len() * 9 / 10] };
        let mid = pts.iter().map(|q| q.0).sum::<f32>() / pts.len() as f32;
        let fitted = line.0 + line.1 * mid;
        if (fitted - e).abs() > 12.0 { ((e, 0.0), false) } else { (line, true) }
    };
    let (mut tl, mut tr_, mut tt, mut tb) = (true, true, true, true);
    (fl, tl) = outer(&l, fl, true); (fr, tr_) = outer(&r, fr, false); (ft, tt) = outer(&t, ft, true); (fb, tb) = outer(&b, fb, false);
    let theta = ((ft.1.atan() + fb.1.atan()) / 2.0 + (-fl.1.atan() - fr.1.atan()) / 2.0) / 2.0;
    let (cx, cy) = (ow as f32 / 2.0, oh as f32 / 2.0);
    let turn = [tt.then(|| ft.1.atan()), tr_.then(|| -fr.1.atan()), tb.then(|| fb.1.atan()), tl.then(|| -fl.1.atan())];
    Some(WindowEdges { rect: [fl.0 + fl.1 * cy, fr.0 + fr.1 * cy, ft.0 + ft.1 * cx, fb.0 + fb.1 * cx], theta, turn })
}

/// Fallback when the frame's own edge can't be told from its picture (thin negatives): the holder's opening, trimmed by
/// the film's clear rebate, which is measured against the film base.
fn find_window(data: &[[f32; 3]], w: usize, h: usize) -> Option<Frame> {
    let step = 5usize;
    let oh = h / step;
    let (xl, xr, yt, yb, theta) = window_rect(data, w, h)?;
    let (ww, hh) = (xr - xl, yb - yt);
    if ww * step as f32 <= w as f32 / 3.0 || hh * step as f32 <= h as f32 / 3.0 { return None; }
    // film base: the clear rebate just inside the opening: the brightest part of a strip next to the left edge
    let mut strip: Vec<[f32; 3]> = Vec::new();
    for y in (oh * 3 / 10)..(oh * 7 / 10) { for x in (xl + ww * 0.005) as usize..(xl + ww * 0.08) as usize {
        strip.push(data[(y * step) * w + x * step]); } }
    if strip.is_empty() { return None; }
    strip.sort_by(|a, b| b[1].total_cmp(&a[1]));
    strip.truncate((strip.len() * 3 / 10).max(1));
    let mut c0: Vec<f32> = strip.iter().map(|p| p[0]).collect();
    let mut c1: Vec<f32> = strip.iter().map(|p| p[1]).collect();
    let mut c2: Vec<f32> = strip.iter().map(|p| p[2]).collect();
    let base = [median(&mut c0), median(&mut c1), median(&mut c2)];
    // The rebate is as bright as the base all along its length; a picture, even a thin one, is not (its median across the
    // frame lies clearly below). The median ignores the edge lettering that sits in the rebate.
    let g = |x: f32, y: f32| data[(y as usize * step) * w + x as usize * step][1];
    let col_med = |x: f32| { let mut v: Vec<f32> = (0..).map(|i| yt + hh * 0.25 + i as f32 * 2.0).take_while(|&y| y < yt + hh * 0.75).map(|y| g(x, y)).collect(); median(&mut v) };
    let col_spread = |x: f32| { let mut v: Vec<f32> = (0..).map(|i| yt + hh * 0.25 + i as f32 * 2.0).take_while(|&y| y < yt + hh * 0.75).map(|y| g(x, y)).collect(); v.sort_by(|a, b| a.total_cmp(b)); let m = v[v.len() / 2].max(1e-6); (v[v.len() * 9 / 10] - v[v.len() / 10]) / m };
    // along a row: the rebate along the top and the bottom is as even as the one at the sides; a bright foreground that runs to the holder's edge is not
    let row_spread = |y: f32| { let mut v: Vec<f32> = (0..).map(|i| xl + ww * 0.25 + i as f32 * 2.0).take_while(|&x| x < xl + ww * 0.75).map(|x| g(x, y)).collect(); v.sort_by(|a, b| a.total_cmp(b)); let m = v[v.len() / 2].max(1e-6); (v[v.len() * 9 / 10] - v[v.len() / 10]) / m };
    let row_med = |y: f32| { let mut v: Vec<f32> = (0..).map(|i| xl + ww * 0.25 + i as f32 * 2.0).take_while(|&x| x < xl + ww * 0.75).map(|x| g(x, y)).collect(); median(&mut v) };
    // Where the rebate ends on each side: the limit lies halfway between the rebate's own level (the plateau just inside the
    // edge) and the picture's level (the middle of the frame). A fixed fraction of the base is no good: in a thin negative
    // the rebate and the picture differ by only a few percent, and the result then depended on noise.
    let level = |f: &dyn Fn(f32) -> f32, from: f32, to: f32, pct: usize| -> f32 {
        let mut v: Vec<f32> = (0..24).map(|i| f(from + (to - from) * i as f32 / 23.0)).collect();
        v.sort_by(|a, b| a.total_cmp(b));
        v[(v.len() - 1) * pct / 100]
    };
    let limit = |rebate: f32, picture: f32| if rebate > picture * 1.04 { picture + 0.5 * (rebate - picture) } else { base[1] * 0.93 };
    let (pic_x, pic_y) = (level(&col_med, xl + ww * 0.3, xl + ww * 0.7, 50), level(&row_med, yt + hh * 0.3, yt + hh * 0.7, 50));
    let lim_l = limit(level(&col_med, xl + ww * 0.005, xl + ww * 0.08, 80), pic_x);
    let lim_r = limit(level(&col_med, xr - ww * 0.08, xr - ww * 0.005, 80), pic_x);
    let lim_t = limit(level(&row_med, yt + hh * 0.005, yt + hh * 0.08, 80), pic_y);
    let lim_b = limit(level(&row_med, yb - hh * 0.08, yb - hh * 0.005, 80), pic_y);
    if std::env::var("NEGDEBUG_PROFILE").is_ok() { let l: Vec<String> = (0..16).map(|i| format!("{:.2}", col_spread(xl + 1.0 + i as f32 * 10.0))).collect(); eprintln!("spreiding links: {}", l.join(" ")); let l: Vec<String> = (0..16).map(|i| format!("{:.2}", col_spread(xr - 1.0 - i as f32 * 10.0))).collect(); eprintln!("spreiding rechts: {}", l.join(" ")); }
    if std::env::var("NEGDEBUG_PROFILE").is_ok() { let l: Vec<String> = (0..22).map(|i| format!("{:.2}", col_med(xr - 1.0 - i as f32 * 10.0))).collect(); eprintln!("rechts naar binnen (elke 10 px): {} | lim_r {lim_r:.3} lim_l {lim_l:.3} pic {pic_x:.3}", l.join(" ")); let l2: Vec<String> = (0..22).map(|i| format!("{:.2}", col_med(xl + 1.0 + i as f32 * 10.0))).collect(); eprintln!("links naar binnen: {}", l2.join(" ")); }
    // How far the rebate reaches from a start point (`step` +1 inward from the left / top, -1 from the right / bottom): first
    // past a dark sliver at the very edge (the holder's fringe, up to 4 % of the length), then through the rebate, which is
    // brighter than `limit`. No rebate behind the sliver: 0.
    let reach = |f: &dyn Fn(f32) -> f32, even: Option<&dyn Fn(f32) -> f32>, from: f32, step: f32, limit: f32, length: f32| -> f32 {
        let (sliver, extent) = (length * 0.04, length * 0.12);
        // rebate is even along its length; a bright tree or cloud at the edge of the picture is not
        let is_rebate = |x: f32| f(x) > limit && even.is_none_or(|e| e(x) < REBATE_SPREAD);
        let mut d = 0.0f32;
        // whatever is not rebate yet at the very edge (the holder's fringe, a sliver of the next frame) is skipped
        while d < sliver && !is_rebate(from + step * d) { d += 1.0; }
        if d >= sliver { return 0.0; }
        while d < extent && is_rebate(from + step * d) { d += 1.0; }
        d
    };
    let (sl, sr, st, sb) = (xl + ww * 0.01, xr - ww * 0.01, yt + hh * 0.01, yb - hh * 0.01);
    let (left, right, top, bottom) = (sl + reach(&col_med, Some(&col_spread), sl, 1.0, lim_l, ww), sr - reach(&col_med, Some(&col_spread), sr, -1.0, lim_r, ww), st + reach(&row_med, Some(&row_spread), st, 1.0, lim_t, hh), sb - reach(&row_med, Some(&row_spread), sb, -1.0, lim_b, hh));
    if std::env::var("NEGDEBUG").is_ok() { eprintln!("rebate trimmed: left {:.1} right {:.1} top {:.1} bottom {:.1} (preview px)", left - xl, xr - right, top - yt, yb - bottom); }
    let (x0, x1, y0, y1) = (left + ww * 0.012, right - ww * 0.012, top + hh * 0.008, bottom - hh * 0.008);
    let (cw, ch) = (((x1 - x0) * step as f32) as usize, ((y1 - y0) * step as f32) as usize);
    if cw < w / 3 || ch < h / 3 || cw > w || ch > h { return None; }
    Some(Frame { cx: (x0 + x1) / 2.0 * step as f32, cy: (y0 + y1) / 2.0 * step as f32, cw, ch, theta, base })
}

/// The right-hand negative of a strip of two (the complete one): between the clear film gap and the holder's right edge.
fn find_right(data: &[[f32; 3]], w: usize, h: usize) -> Option<Frame> {
    let step = 5usize;
    let (ow, oh) = (w / step, h / step);
    let (xl, xr, yt, yb, theta) = window_rect(data, w, h)?;
    if (xr - xl) < ow as f32 * 0.6 || (yb - yt) < oh as f32 * 0.6 { return None; }
    let (x_lo, x_hi, y_lo, y_hi) = (xl as usize + 2, xr as usize - 2, yt as usize + (yb - yt) as usize * 3 / 10, yt as usize + (yb - yt) as usize * 7 / 10);
    // columns of clear film (the gap, or an unexposed frame) are uniform from top to bottom; a picture is not.
    // The right-hand negative starts where the last such uniform stretch ends.
    let (cstd, cmed): (Vec<f32>, Vec<f32>) = (x_lo..x_hi).map(|x| {
        let v: Vec<f32> = (y_lo..y_hi).step_by(2).map(|y| data[(y * step) * w + x * step][1]).collect();
        let m = v.iter().sum::<f32>() / v.len() as f32;
        ((v.iter().map(|q| (q - m) * (q - m)).sum::<f32>() / v.len() as f32).sqrt() / m.max(1e-4), m)
    }).unzip();
    let ww = xr - xl;
    let mut refv: Vec<f32> = cstd[((ww * 0.75) as usize).min(cstd.len() - 1)..cstd.len().saturating_sub((ww * 0.03) as usize).max(1)].to_vec();
    if refv.is_empty() { return None; }
    let refm = median(&mut refv);
    let minw = ((ww * 0.02) as usize).max(2);
    // strict first; a slightly tilted or dusty gap needs a looser limit
    let (mut found, mut uthr) = (None, refm * 0.3);
    for k in [0.3f32, 0.45, 0.6] {
        uthr = refm * k;
        let mut x = cstd.len();
        while x > 0 && found.is_none() {
            x -= 1;
            if cstd[x] < uthr {
                let end = x;
                while x > 0 && cstd[x - 1] < uthr { x -= 1; }
                if end + 1 - x >= minw && ((x_lo + end) as f32) > xl + ww * 0.3 && ((x_lo + end) as f32) < xl + ww * 0.75 { found = Some((x_lo + x, x_lo + end)); }
            }
        }
        if found.is_some() { break; }
    }
    if found.is_none() && std::env::var("NEGDEBUG").is_ok() { eprintln!("geen egale strook: window x {xl:.0}..{xr:.0} y {yt:.0}..{yb:.0} thr {uthr:.3} min std {:.3}", cstd.iter().cloned().fold(9.0, f32::min)); }
    let (ga, gb) = found?;
    let _ = &cmed;
    if std::env::var("NEGDEBUG").is_ok() { eprintln!("window x {xl:.0}..{xr:.0} y {yt:.0}..{yb:.0}; uniform {ga}..{gb} (thr {uthr:.3})"); }
    let hh = yb - yt;
    let (fx0, fx1) = (gb as f32 + 0.02 * (xr - xl), xr - 0.012 * (xr - xl));
    let (fy0, fy1) = (yt + 0.02 * hh, yb - 0.04 * hh);
    let (cw, ch) = (((fx1 - fx0) * step as f32) as usize, ((fy1 - fy0) * step as f32) as usize);
    if cw < w / 6 || ch < h / 3 { return None; }
    // film base: the clear film of the gap
    let mut base = [vec![], vec![], vec![]];
    for y in (oh * 3 / 10)..(oh * 7 / 10) { for x in gb.saturating_sub((ww * 0.015) as usize).max(ga)..=gb {
        let p = data[(y * step) * w + x * step]; for k in 0..3 { base[k].push(p[k]); } } }
    let _ = ow;
    let base = [median(&mut base[0]), median(&mut base[1]), median(&mut base[2])];
    Some(Frame { cx: (fx0 + fx1) / 2.0 * step as f32, cy: (fy0 + fy1) / 2.0 * step as f32, cw, ch, theta, base })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_of_odd_and_unsorted() { assert_eq!(median(&mut [3.0, 1.0, 2.0]), 2.0); }

    #[test]
    fn fit_recovers_a_slanted_line_and_ignores_outliers() {
        let mut pts: Vec<(f32, f32)> = (0..100).map(|i| (i as f32, 10.0 + 0.05 * i as f32)).collect();
        pts[10].1 += 40.0; pts[50].1 -= 30.0; pts[70].1 += 25.0;
        let (a, b) = fit(&pts).expect("fit");
        assert!((a - 10.0).abs() < 0.2 && (b - 0.05).abs() < 0.005, "a={a} b={b}");
    }

    #[test]
    fn fit_needs_enough_points() { assert!(fit(&[(0.0, 0.0), (1.0, 1.0)]).is_none()); }

    /// A synthetic scan: dark holder, bright rebate ring, a dark picture inside; the frame is found and sized right.
    #[test]
    fn finds_a_frame_in_a_synthetic_scan() {
        let (w, h) = (2000usize, 1400usize);
        let mut d = vec![[0.002f32; 3]; w * h];
        for y in 200..1200 { for x in 250..1750 { d[y * w + x] = [0.5; 3]; } }          // rebate (clear film)
        for y in 260..1140 { for x in 310..1690 { d[y * w + x] = [0.04; 3]; } }          // picture
        let f = find_frame(&d, w, h).expect("frame");
        assert!((f.cw as i32 - 1380).abs() < 80 && (f.ch as i32 - 880).abs() < 80, "{}x{}", f.cw, f.ch);
        assert!(f.theta.abs() < 0.01);
    }
}


// ---------------------------------------------------------------------------------------------------------------------
// public API

/// A picture area in scan pixels: centre, size, and tilt in radians (rotation of the area; 0 = upright).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Crop { pub cx: f32, pub cy: f32, pub cw: f32, pub ch: f32, pub theta: f32 }

/// Everything the user can set for one negative.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A hand-made picture area; otherwise it is found automatically.
    pub crop: Option<Crop>,
    /// Remove dust before converting, with this sensitivity (0..100); None leaves the scan as it is.
    pub dust: Option<f32>,
    /// Remove hairs and scratches before converting, with this sensitivity (0..100); None leaves them.
    pub hair: Option<f32>,
    /// Burn and dodge: selections drawn on the picture with their own light and contrast (see [`Region`]).
    pub dodge: Vec<Region>,
    /// Every zone (0..X) moved lighter (+) or darker (-) by this many zones (one zone is one step of the zone overlay):
    /// a global correction on the converted picture, before burn and dodge.
    pub zones: [f32; 11],
    /// How softly a zone's change glides into the next zone's, 0..100.
    pub zone_feather: f32,
    /// The gamma of the paper for the tone profile "linear_gamma" (the default for a grey result): 1.0 = none.
    pub paper_gamma: f32,
    /// How soft the toe of the Multigrade paper is, 0..1 (see [`paper::print_density_soft`]): 0 is the symmetric curve this program started with (with ends fixed the middle tone of the print moves a little with it); more
    /// makes the way up from paper white longer and gentler, as on a real paper, with the range of the grade and the middle tone where they were.
    pub paper_soft: f32,
    /// The middle tone for the proposed Brightness is taken from the parts of the picture with detail only, not from flat ones too (see [`detail_mask`]).
    /// Off: every part counts, except the sky (as it always was).
    pub detail_middle: bool,
    /// The grade of the paper of the tone profile "multigrade": -1 for 00, else 0 to 5 in halves (see [`GRADES`]).
    pub grade: f32,
    /// Multigrade with the ends fixed (see [`paper::Print::new`]): the film base (the film's own, so it must be known) is black and the
    /// densest part of the picture white, whatever the grade; Brightness then moves only the tones in between. Set for a negative by
    /// the choice of the grade of the whole film ([`auto_paper`]).
    pub fixed_ends: bool,
    /// The grade on top of Linear + Gamma (the same values): harder or softer around the middle of the picture, 2 leaves it as
    /// it is. A setting of its own: the grade chosen for the paper says something else (it suits the negative's density range).
    pub gamma_grade: f32,
    /// A strip of the black film edge round the picture that is included in the cut-out, in % of the picture's size on
    /// every side (only for an automatically found picture area; a hand-made area is exactly what was drawn).
    pub edge: f32,
    /// Write the retouch (dust, hairs) and burn and dodge into the PSD as separate layers with a layer mask each (instead
    /// of one flat picture).
    pub dodge_layers: bool,
    /// Write the PSD (on by default).
    pub psd: bool,
    /// Also (or, with `psd` off, only) write a flat TIFF: the finished picture without layers, 16-bit, grey for black and
    /// white, in the folder `tiff` next to the negatives (not compressed unless `tiff_packing` says so).
    pub tiff: bool,
    /// How the TIFF is compressed (ZIP unless a program that reads it can't).
    pub tiff_packing: TiffPacking,
    /// Also write the finished picture as a linear DNG (16-bit float, RGB, sRGB primaries, a neutral white and an identity tone curve, as
    /// LightCraft's own "Rendered DNG"), in the folder `dng` next to the negatives, to go on with in darktable or LightCraft.
    pub dng: bool,
    /// Also write the finished picture as a JPEG (8-bit, grey for black and white), in the folder `jpg` next to the negatives.
    pub jpg: bool,
    /// The quality of the JPEG in per cent, 1..=100 (see [`DEFAULT_JPG_QUALITY`]).
    pub jpg_quality: u8,
    /// A black and white picture as one grey channel in the TIFF. Off: three equal channels (RGB), which a print program
    /// that doesn't read a 16-bit grey TIFF does read.
    pub tiff_gray: bool,
    /// Dust spots picked by hand, in scan pixels (so they stay put when the picture area changes).
    pub spots: Vec<Spot>,
    /// Mirror horizontally (a film scanned emulsion side up).
    pub flip: bool,
    /// Clockwise quarter turns before mirroring, 0..=3.
    pub rot: usize,
    /// Grey PSD (otherwise RGB).
    pub gray: bool,
    /// The right-hand negative of a strip of two.
    pub right: bool,
    pub preset: String,
    pub exposure: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub darks: f32,
    /// Tone profile by name (see [`tone_names`]), [`DEFAULT_TONE`] at first; None = "Linear + Gamma" for a grey result (what a
    /// negative started with before settings version 6), else the preset's own.
    pub tone: Option<String>,
    pub lights: f32,
    pub whites: f32,
    pub blacks: f32,
    /// Shadows and midtones as dark as in Salgado's Amazônia, 0..100 (0 = off); see [`zones::salgado_curve`].
    pub salgado: f32,
    /// Shadows, midtones and lights much darker, as in Don McCullin's *The Landscape*, 0..100 (0 = off); see [`zones::mccullin_curve`].
    pub mccullin: f32,
    /// Ansel Adams' print, 0..100 (0 = off): a gentle S as a curve ([`zones::adams_curve`]) and, on the finished picture, what he did with
    /// dodging and burning all over the print: the shadows opened, large light areas held back, the sky burnt in from the top, the edges
    /// burnt in and more local contrast (`effects::adams_delta`).
    pub adams: f32,
    /// Lab Fade / Lab Glow, -100..100.
    pub fade: f32,
    pub glow: f32,
    /// Tonal roll-off into white / black, 0..100.
    pub soft_highs: f32,
    pub soft_lows: f32,
    /// Share of the picture allowed beyond the white / black point, in percent (default 0.3).
    /// The clip sliders (-5..5, 0 = as it is): negative values cut off more (1 % more for every step down); above 0 the highlights
    /// (white clip) are recovered with a soft shoulder that bends only the lightest tones down, and the shadows (black clip) are
    /// eased up with a soft lift of only the darkest tones, leaving the rest of the picture as it was, while the white and black
    /// points stay where they were measured. See [`white_clip_fraction`], [`highlight_knee_stops`], [`black_clip_fraction`],
    /// [`shadow_knee`] and `recovery`.
    pub white_clip: f32,
    pub black_clip: f32,
    /// The darkest value of the finished picture (0..255, after the conversion, the zones and burn & dodge): paper and printer
    /// show the darkest tones as one black, so everything is lifted a little (every tone keeps its place and its steps) and
    /// nothing is pure black. 0 leaves the picture as it is.
    pub black_level: f32,
    /// The film base (the clear, unexposed film, between two frames) picked by hand, in scan values (linear light). It is the
    /// zero of the conversion: black. None: taken from the clear film round the picture when that is found, else from the
    /// thinnest part of the picture itself. The window sets it for every negative of a film (it is the same for the whole film).
    pub film_base: Option<[f32; 3]>,
    /// The shape of the film's frame, long side / short side (1,5 for 135, see [`format_ratio`]): a frame found on the scan that is a few
    /// percent off it is given that shape. The window sets it from the film's format. None: the frame is taken as it is found.
    pub format_ratio: Option<f32>,
    /// White balance preset by name (see [`wb_names`]) and manual temperature / tint, -50..50.
    pub wb: String,
    /// Balance the channels so the picture averages out neutral (colour output only).
    pub auto_neutral: bool,
    pub temp: f32,
    pub tint: f32,
    pub saturation: f32,
    /// Colour model by name (see [`look_names`]); None = the preset's own.
    pub look: Option<String>,
    /// The margin left out of the measuring of black and white points, as a percentage of each edge (Negative Lab
    /// Pro's "Border Buffer"); None = automatic (3 %, 2 % for a whole sheet).
    pub border: Option<f32>,
    /// Saturation before the tone curve, 1..5; None = the preset's own (3).
    pub presat: Option<f32>,
    /// The scanning lens' own errors: correct distortion and vignetting with its profile (see [`LensOptions`]).
    pub lens_on: bool,
    /// The scanning lens' profile by name; None = the lens named in the scan's file.
    pub lens: Option<String>,
    /// Remove lateral colour fringing of the scanning lens.
    pub lens_ca: bool,
    /// The light field (flat field) of the scan: the name of a recording of the light alone, made into a map of gains with
    /// [`flatfield::make_from_file`] and kept in `~/.config/negconvert/lichtveld`. The scan is multiplied with it, in linear light, so the
    /// unevenness of the light box and the lens' vignetting are gone before the conversion. None = off. Like the lens it is one choice for
    /// the whole film. With a light field the lens profile's vignetting correction is left out (the recording holds it already).
    pub flat: Option<String>,
    /// With a light field: make the scan straight in perspective as well. The opening of a film holder is a rectangle, so when its edges do not
    /// run parallel in the recording of the light, the camera does not stand square to the holder; the scan is then put right with the same
    /// perspective (see [`flatfield::Geometry::keystone`]), in the pass of the lens correction. Off by default: it trusts the window to be a true
    /// rectangle, and it resamples the scan.
    pub keystone: bool,
    /// Black-and-white film: the three channels of the scan show one silver image, so they are made to agree on the film base (see [`mono`]):
    /// the picture is neutral in colour too, whatever the light, and the mix of the channels is quieter. Off for colour film.
    pub mono: bool,
    /// Colour balance (red, green, blue; -50..50) of the mid-tones, highlights and shadows, and how far the last two reach.
    pub mids: [f32; 3],
    pub highs: [f32; 3],
    pub highs_range: f32,
    pub lows: [f32; 3],
    pub lows_range: f32,
    /// Local contrast of the finished picture, -100..100 (0 = off; minus softens), at a radius of `local_radius` per cent of the
    /// picture's long side (0.1..10; 1 is about 75 pixels on a scan of 7500). See [`detail::apply`].
    pub local_contrast: f32,
    pub local_radius: f32,
    /// Sharpening of the finished picture, 0..300 per cent (0 = off), at `sharpen_radius` pixels (0.3..5) of the full-size
    /// picture; `sharpen_detail` (0..100) is how much of a strong edge's overshoot is allowed (low: no halos) and `sharpen_masking`
    /// (0..100) how much flat areas (grain) are spared. Both come after the tone curve and before burn and dodge.
    pub sharpen: f32,
    pub sharpen_radius: f32,
    pub sharpen_detail: f32,
    pub sharpen_masking: f32,
    /// Haze (LightCraft's Dehaze), Texture and Clarity, -100..100 each, on the finished picture before the detail module:
    /// Haze takes the veil off (+) or adds it (-), Texture works on the fine detail, Clarity on the mid-scale local contrast
    /// without a halo at strong edges. 0 = off. See [`effects::apply`].
    pub haze: f32,
    pub texture: f32,
    pub clarity: f32,
    /// Korrel sparen, 0..100: takes part of the effect of Texture and Clarity off detail as small as film grain (not in LightCraft).
    /// 0 = off, the result is LightCraft's.
    pub grain_spare: f32,
    /// A digital photo (a camera raw) instead of a scan of a negative: it is made into a negative when it is cut out (see [`digitaal`]).
    /// The folder says which of the two it holds ([`FilmInfo::digitaal`]).
    pub digital: bool,
    /// How a digital photo is "developed", -100..100: 0 is a softly developed film, +38 about a normal one, +100 hard.
    pub develop: f32,
    /// The white balance of a digital photo, and the temperature (K) and tint of [`WhiteBalance::Custom`].
    pub wb_mode: WhiteBalance,
    pub wb_kelvin: f32,
    pub wb_tint: f32,
    /// What the grey of a digital photo is made from.
    pub grey_from: GreyFrom,
    /// The colour filter of a digital photo: its hue in degrees (0 = red) and how strong it is, 0..100 (0 = no filter).
    pub filter_hue: f32,
    pub filter_strength: f32,
    /// How much lighter (+) or darker (-) the colour at `filter_hue` becomes as grey, -100..100.
    pub filter_light: f32,
    /// How much lighter (+) or darker (-) each of eight colours of a digital photo becomes as grey, -100..100; see [`digitaal::colour_names`].
    pub mix: [f32; 8],
    /// The three filter sliders of earlier versions, as a saved file has them; [`load_settings`] turns them into the filter above.
    #[serde(rename = "filter", skip_serializing)]
    pub old_filter: [f32; 3],
}

/// The tone profile a negative starts with: black and white on the model of Multigrade paper (colour output: the preset's own).
pub const DEFAULT_TONE: &str = "multigrade";

/// The JPEG quality that is chosen at first, in per cent.
pub const DEFAULT_JPG_QUALITY: u8 = 90;

impl Default for Settings {
    fn default() -> Self {
        Self { paper_soft: 0.0, detail_middle: false, crop: None, dust: None, hair: None, dodge: Vec::new(), zones: [0.0; 11], zone_feather: 70.0, paper_gamma: 1.15, grade: DEFAULT_GRADE, fixed_ends: false, gamma_grade: DEFAULT_GRADE, edge: 3.0, dodge_layers: true, psd: true, tiff: false, tiff_packing: TiffPacking::Zip, tiff_gray: false, dng: false, jpg: false, jpg_quality: DEFAULT_JPG_QUALITY, spots: Vec::new(), flip: true, rot: 0, gray: true, right: false, preset: "Standard".into(), exposure: 0.0, brightness: 0.0, contrast: 0.0, darks: 0.0,
            tone: Some(DEFAULT_TONE.into()), lights: 0.0, whites: 0.0, blacks: 0.0, salgado: 0.0, mccullin: 0.0, adams: 0.0, fade: 0.0, glow: 0.0, soft_highs: 0.0, soft_lows: 0.0, white_clip: 0.0, black_clip: 0.0, black_level: DEFAULT_BLACK_LEVEL, film_base: None, format_ratio: None,
            wb: "as_is".into(), auto_neutral: true, temp: 0.0, tint: 0.0, saturation: 0.0, look: None, border: None, presat: None, lens_on: true, lens: None, lens_ca: true, flat: None, keystone: false, mono: true,
            mids: [0.0; 3], highs: [0.0; 3], highs_range: 30.0, lows: [0.0; 3], lows_range: 30.0,
            local_contrast: 0.0, local_radius: 1.0, sharpen: 0.0, sharpen_radius: 1.0, sharpen_detail: 25.0, sharpen_masking: 0.0, haze: 0.0, texture: 0.0, clarity: 0.0, grain_spare: 0.0,
            digital: false, develop: 0.0, wb_mode: WhiteBalance::Camera, wb_kelvin: 5500.0, wb_tint: 0.0, grey_from: GreyFrom::Eye, filter_hue: 0.0, filter_strength: 0.0, filter_light: 0.0, mix: [0.0; 8], old_filter: [0.0; 3] }
    }
}

/// Names of the film presets.
pub fn preset_names() -> Vec<&'static str> { lightcraft_film::PRESETS.iter().map(|p| p.name).collect() }

/// Names of the tone profiles, white balance presets and colour models, as the settings take them.
/// The tone profile a conversion uses: the chosen one; without a choice Linear for a grey result (the neutral start for
/// black and white) and the preset's own for colour.
pub fn tone_of(s: &Settings) -> Option<Tone> {
    match s.tone.as_deref() {
        // "Linear + Gamma" is the engine's Linear with the paper's gamma on top (see [`paper_gamma_of`])
        Some("linear_gamma") => Some(Tone::Linear),
        // "Multigrade" too: the paper takes the place of the levels, contrast and the other tone settings come on top (see paper.rs).
        // There is no colour on this paper: colour output has the preset's own profile
        Some("multigrade") => s.gray.then_some(Tone::Linear),
        Some(name) => Tone::parse(name).or(if s.gray { Some(Tone::Linear) } else { None }),
        None => if s.gray { Some(Tone::Linear) } else { None },
    }
}

/// The gamma of the paper the conversion adds: for the profile "Linear + Gamma", which is also what a grey result gets when no
/// profile is chosen (see [`Settings::tone`]).
pub fn paper_gamma_of(s: &Settings) -> Option<f32> {
    (s.tone.as_deref() == Some("linear_gamma") || (s.tone.is_none() && s.gray)).then_some(s.paper_gamma)
}

/// The tone profiles to choose from: "multigrade" (black and white on a model of variable-contrast paper), the engine's, and
/// "linear_gamma" (Linear with the gamma of photographic paper) next to Linear.
pub fn tone_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = Tone::ALL.iter().map(|(_, n)| *n).collect();
    let at = names.iter().position(|n| *n == "linear").map_or(0, |i| i + 1);
    names.insert(at, "linear_gamma");
    names.insert(0, "multigrade");
    names
}
pub fn wb_names() -> Vec<&'static str> { WbPreset::ALL.iter().map(|(_, n)| *n).collect() }
pub fn look_names() -> Vec<&'static str> { Look::ALL.iter().map(|(_, n)| *n).collect() }

/// The camera raws that are read, as film scans and as digital photos.
pub const RAW_TYPES: [&str; 8] = ["dng", "arw", "rw2", "nef", "raf", "cr2", "crw", "pef"];

pub fn is_negative_file(p: &Path) -> bool {
    // a DNG that negconvert wrote itself (`-positief` after the name, see [`dng_path`]) is a positive: when the output folder is the
    // folder of the scans it must not be taken for a negative on the next run
    let own_output = p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.to_lowercase().ends_with("-positief"));
    !own_output && p.extension().and_then(|e| e.to_str()).is_some_and(|e| RAW_TYPES.iter().any(|t| e.eq_ignore_ascii_case(t)))
}

/// The camera raws of a folder, sorted by name.
pub fn film_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && is_negative_file(p)).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Where the PSD of `input` goes: `out_dir`, or `psd/` next to the file.
pub fn psd_path(input: &Path, out_dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("negatief");
    let dir = out_dir.map(Path::to_path_buf).unwrap_or_else(|| input.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.join("psd")).unwrap_or_else(|| PathBuf::from("psd")));
    dir.join(format!("{stem}.psd"))
}

/// Where the flat TIFF of `input` goes: `out_dir`, or `tiff/` next to the file.
pub fn tiff_path(input: &Path, out_dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("negatief");
    let dir = out_dir.map(Path::to_path_buf).unwrap_or_else(|| input.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.join("tiff")).unwrap_or_else(|| PathBuf::from("tiff")));
    dir.join(format!("{stem}.tif"))
}

/// Where the DNG of `input` goes: `out_dir`, or `dng/` next to the file, with `-positief` after the name (the negative itself may be
/// a DNG, and the folder may be the same one: the scan is never overwritten).
pub fn dng_path(input: &Path, out_dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("negatief");
    let dir = out_dir.map(Path::to_path_buf).unwrap_or_else(|| input.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.join("dng")).unwrap_or_else(|| PathBuf::from("dng")));
    dir.join(format!("{stem}-positief.dng"))
}

/// Where the JPEG of `input` goes: `out_dir`, or `jpg/` next to the file.
pub fn jpg_path(input: &Path, out_dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("negatief");
    let dir = out_dir.map(Path::to_path_buf).unwrap_or_else(|| input.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.join("jpg")).unwrap_or_else(|| PathBuf::from("jpg")));
    dir.join(format!("{stem}.jpg"))
}

/// The files the settings ask for (the PSD, the TIFF, the DNG and/or the JPEG).
pub fn outputs_of(input: &Path, out_dir: Option<&Path>, s: &Settings) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if s.psd { v.push(psd_path(input, out_dir)); }
    if s.tiff { v.push(tiff_path(input, out_dir)); }
    if s.dng { v.push(dng_path(input, out_dir)); }
    if s.jpg { v.push(jpg_path(input, out_dir)); }
    v
}

/// `path` as version `n`: the number goes after the name, before the extension (`neg_01.psd` becomes `neg_01-1.psd`). Version 0 is the path itself.
pub fn versioned(path: &Path, n: u32) -> PathBuf {
    if n == 0 { return path.to_path_buf(); }
    let mut name = path.file_stem().unwrap_or_default().to_os_string();
    name.push(format!("-{n}"));
    if let Some(e) = path.extension() { name.push("."); name.push(e); }
    path.with_file_name(name)
}

/// The lowest version at which none of `paths` exists yet: 0 when nothing is there (the plain names), else 1, 2, and so on. The files of
/// one negative (PSD, TIFF, DNG and JPEG) share the number, so that `neg_01-2.psd` and `neg_01-2.tif` belong together.
pub fn free_version(paths: &[PathBuf]) -> u32 {
    (0u32..).find(|&n| paths.iter().all(|p| !versioned(p, n).exists())).unwrap_or(0)
}

/// Where the settings of a folder of negatives are kept: one small file next to the negatives.
pub fn settings_file(dir: &Path) -> PathBuf { dir.join("negconvert-instellingen.json") }

/// The saved settings of a folder, by file name (empty when there are none, or the file can't be read). Files of version 1 held
/// the clips as the percentage of pixels that may be cut off; they are turned into the slider values of today (see
/// [`clip_fraction`]), so the picture stays as it was. Before version 6 a negative without a tone profile in the file had
/// "Linear + Gamma"; it keeps that, while [`DEFAULT_TONE`] is for negatives without saved settings.
pub fn load_settings(dir: &Path) -> std::collections::HashMap<String, Settings> {
    let mut all = read_settings(dir);
    // the folder says whether it holds scans of film or digital photos; and the result is always black and white (settings saved when
    // there still was colour output get it too)
    let digital = load_film_info(dir).digitaal;
    for s in all.values_mut() {
        s.digital = digital;
        s.gray = true;
        if let Some((hue, strength)) = digitaal::filter_from_old(std::mem::take(&mut s.old_filter)).filter(|_| s.filter_strength == 0.0) { (s.filter_hue, s.filter_strength) = (hue, strength); }
    }
    all
}

fn read_settings(dir: &Path) -> std::collections::HashMap<String, Settings> {
    let Some(mut file) = std::fs::read(settings_file(dir)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return Default::default() };
    // version 5: what is written (PSD, TIFF and how) is chosen in the window when converting and no longer kept per negative; what
    // earlier versions saved of it was only a default or a test, so it is dropped
    if file.get("versie").and_then(|v| v.as_u64()).unwrap_or(1) < 5 {
        if let Some(negs) = file.get_mut("negatieven").and_then(|n| n.as_object_mut()) {
            for neg in negs.values_mut() {
                if let Some(o) = neg.as_object_mut() { for key in ["psd", "tiff", "tiff_packing", "tiff_gray"] { o.remove(key); } }
            }
        }
    }
    if file.get("versie").and_then(|v| v.as_u64()).unwrap_or(1) < 2 {
        let migrate = |p: f64| if p <= 0.3 { 1.0 - p / 0.3 } else { -(p - 0.3) };
        if let Some(negs) = file.get_mut("negatieven").and_then(|n| n.as_object_mut()) {
            for neg in negs.values_mut() {
                for key in ["white_clip", "black_clip"] {
                    if let Some(old) = neg.get(key).and_then(|v| v.as_f64()) { neg[key] = serde_json::json!(migrate(old)); }
                }
            }
        }
    }
    // version 6: Multigrade became the profile a negative starts with; what was saved before stays what it was
    if file.get("versie").and_then(|v| v.as_u64()).unwrap_or(1) < 6 {
        if let Some(negs) = file.get_mut("negatieven").and_then(|n| n.as_object_mut()) {
            for neg in negs.values_mut() {
                if let Some(o) = neg.as_object_mut() { o.entry("tone").or_insert(serde_json::Value::Null); }
            }
        }
    }
    file.get("negatieven").cloned().and_then(|n| serde_json::from_value(n).ok()).unwrap_or_default()
}

/// Saves the settings of a folder (only negatives that differ from the defaults), safely: a new file is written and then
/// moved over the old one, so an interruption never leaves half a file.
pub fn save_settings(dir: &Path, all: &std::collections::HashMap<String, Settings>) -> Result<(), String> {
    #[derive(serde::Serialize)]
    struct File<'a> { versie: u32, negatieven: std::collections::BTreeMap<&'a String, &'a Settings> }
    let default = Settings::default();
    let photo = digitaal::default_settings();
    let negatieven: std::collections::BTreeMap<&String, &Settings> = all.iter().filter(|(_, s)| **s != default && **s != photo).collect();
    let target = settings_file(dir);
    if negatieven.is_empty() && !target.exists() { return Ok(()); }
    let json = serde_json::to_vec_pretty(&File { versie: 6, negatieven }).map_err(|e| trf!("instellingen opslaan mislukt: {e}", "saving the settings failed: {e}"))?;
    let tmp = dir.join("negconvert-instellingen.json.tmp");
    std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, &target)).map_err(|e| trf!("instellingen opslaan mislukt: {e}", "saving the settings failed: {e}"))
}

/// The stars and the hidden negatives of a film, kept next to the negatives (`negconvert-beoordeling.json`), by file name.
pub mod ratings {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    /// The most stars a negative can get; 0 is none.
    pub const MAX_STARS: u8 = 9;

    /// What was said about one negative: its stars (0 to 9) and whether it is hidden from the strip.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    #[serde(default)]
    pub struct Mark {
        #[serde(rename = "sterren")]
        pub stars: u8,
        #[serde(rename = "verborgen")]
        pub hidden: bool,
    }

    impl Mark {
        /// No stars and not hidden: nothing is kept of it.
        pub fn is_plain(&self) -> bool { self.stars == 0 && !self.hidden }
    }

    pub fn file(dir: &Path) -> PathBuf { dir.join("negconvert-beoordeling.json") }

    /// The marks in the text of a file; what is not understood is left out, and stars above the most are brought back to it.
    pub fn from_json(bytes: &[u8]) -> BTreeMap<String, Mark> {
        let Some(all) = serde_json::from_slice::<serde_json::Value>(bytes).ok().and_then(|v| v.get("negatieven").cloned()) else { return BTreeMap::new() };
        let all: BTreeMap<String, Mark> = serde_json::from_value(all).unwrap_or_default();
        all.into_iter().map(|(n, m)| (n, Mark { stars: m.stars.min(MAX_STARS), ..m })).filter(|(_, m)| !m.is_plain()).collect()
    }

    pub fn to_json(all: &BTreeMap<String, Mark>) -> Result<Vec<u8>, String> {
        #[derive(serde::Serialize)]
        struct File<'a> { versie: u32, negatieven: BTreeMap<&'a String, &'a Mark> }
        let negatieven: BTreeMap<&String, &Mark> = all.iter().filter(|(_, m)| !m.is_plain()).collect();
        serde_json::to_vec_pretty(&File { versie: 1, negatieven }).map_err(|e| crate::trf!("beoordeling opslaan mislukt: {e}", "saving the ratings failed: {e}"))
    }

    /// The marks of a folder (none when there are none, or the file can't be read).
    pub fn load(dir: &Path) -> BTreeMap<String, Mark> { std::fs::read(file(dir)).map(|b| from_json(&b)).unwrap_or_default() }

    /// Keeps the marks of a folder, safely (a new file is written and then moved over the old one). Nothing is written for a folder without any.
    pub fn save(dir: &Path, all: &BTreeMap<String, Mark>) -> Result<(), String> {
        let target = file(dir);
        if all.values().all(Mark::is_plain) && !target.exists() { return Ok(()); }
        let json = to_json(all)?;
        let tmp = dir.join("negconvert-beoordeling.json.tmp");
        std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, &target)).map_err(|e| crate::trf!("beoordeling opslaan mislukt: {e}", "saving the ratings failed: {e}"))
    }
}

/// Deletes a negative from the disk for good (no waste bin), with the small pictures that were made of it and the `.xmp` file next to it
/// (`neg_01.dng.xmp`, which other programs keep beside a scan). What was made of it (PSD, TIFF) stays.
pub fn remove_negative(src: &Path) -> Result<(), String> {
    std::fs::remove_file(src).map_err(|e| trf!("{} wissen mislukt: {e}", "deleting {} failed: {e}", src.display()))?;
    let (edited, scan) = thumb_names(src);
    let mut xmp = src.as_os_str().to_owned();
    xmp.push(".xmp");
    for small in [edited, scan, PathBuf::from(xmp)] { let _ = std::fs::remove_file(small); }
    Ok(())
}

/// What is known about a whole film (a folder of negatives), not about single pictures: how it was shot and developed.
/// All text, so anything can be typed (`1998-07`, `9:30`, `20,5`); empty means not filled in.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FilmInfo {
    pub camera: String,
    pub film: String,
    /// 135, 120 (6x4,5, 6x7...), 4x5...
    pub formaat: String,
    /// Mostly year and month: `1998` or `1998-07`.
    pub datum: String,
    pub ontwikkelaar: String,
    /// For example `1+1`.
    pub verdunning: String,
    /// Degrees Celsius.
    pub temperatuur: String,
    /// Minutes, or `9:30`.
    pub tijd: String,
    /// `Hand` or `Jobo`.
    pub methode: String,
    pub opmerkingen: String,
    /// The film base picked by hand for the whole film (scan values, linear light); see [`Settings::film_base`].
    pub film_base: Option<[f32; 3]>,
    /// This folder holds digital photos, not scans of negatives.
    pub digitaal: bool,
}

pub fn film_info_file(dir: &Path) -> PathBuf { dir.join("film-info.json") }

/// The saved information of a film (empty when there is none, or the file can't be read).
pub fn load_film_info(dir: &Path) -> FilmInfo {
    std::fs::read(film_info_file(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Saves the information of a film next to its negatives, safely (new file, then moved over the old one). An empty
/// form writes nothing when there is no file yet.
pub fn save_film_info(dir: &Path, info: &FilmInfo) -> Result<(), String> {
    let target = film_info_file(dir);
    if *info == FilmInfo::default() && !target.exists() { return Ok(()); }
    let json = serde_json::to_vec_pretty(info).map_err(|e| trf!("filminfo opslaan mislukt: {e}", "saving the film information failed: {e}"))?;
    let tmp = dir.join("film-info.json.tmp");
    std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, &target)).map_err(|e| trf!("filminfo opslaan mislukt: {e}", "saving the film information failed: {e}"))
}

/// Earlier answers per field (`camera`, `film`, `formaat`, `ontwikkelaar`, `verdunning`), newest first, for picking
/// from a list. Kept in one small file of the user, over all films.
pub type GearHistory = std::collections::BTreeMap<String, Vec<String>>;

fn history_file() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("negconvert").join("geschiedenis.json"))
}

fn sections_file() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("negconvert").join("secties.json"))
}

/// Which sections of the settings panel are open or folded (by their name; the ones not in it are open), as the window left them.
pub fn load_sections() -> std::collections::BTreeMap<String, bool> {
    sections_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Keeps which sections are open or folded, for the next time the window is opened.
pub fn save_sections(open: &std::collections::BTreeMap<String, bool>) {
    let Some(file) = sections_file() else { return };
    if let Some(dir) = file.parent() { let _ = std::fs::create_dir_all(dir); }
    if let Ok(bytes) = serde_json::to_vec_pretty(open) { let _ = std::fs::write(file, bytes); }
}

fn show_color_file() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("negconvert").join("kleur"))
}

/// Whether the window shows the colour settings under "Film" (off unless switched on; kept in `~/.config/negconvert/kleur`).
pub fn load_show_color() -> bool { show_color_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| t.trim() == "aan") }

/// Keeps that choice for the next time the window is opened.
pub fn save_show_color(on: bool) -> Result<(), String> {
    let Some(file) = show_color_file() else { return Ok(()) };
    if let Some(dir) = file.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
    std::fs::write(file, if on { "aan\n" } else { "uit\n" }).map_err(|e| e.to_string())
}

pub fn load_history() -> GearHistory {
    history_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Adds what is filled in to the history (once, at the front) and saves it; returns the new history.
pub fn remember_gear(info: &FilmInfo) -> GearHistory {
    let mut h = load_history();
    for (key, value) in [("camera", &info.camera), ("film", &info.film), ("formaat", &info.formaat), ("ontwikkelaar", &info.ontwikkelaar), ("verdunning", &info.verdunning)] {
        let value = value.trim();
        if value.is_empty() { continue; }
        let list = h.entry(key.to_string()).or_default();
        list.retain(|v| v != value);
        list.insert(0, value.to_string());
        list.truncate(40);
    }
    if let Some(f) = history_file() {
        if let Some(dir) = f.parent() { let _ = std::fs::create_dir_all(dir); }
        if let Ok(json) = serde_json::to_vec_pretty(&h) { let _ = std::fs::write(f, json); }
    }
    h
}

/// The lens settings of a negative, as [`LensOptions`].
pub fn lens_options(s: &Settings) -> LensOptions { LensOptions { on: s.lens_on, lens: s.lens.clone(), ca: s.lens_ca, persp: None } }

/// A developed scan: linear camera RGB.
pub struct Scan {
    pub data: Vec<[f32; 3]>,
    pub w: usize,
    pub h: usize,
    /// What the file says about camera and lens (for the lens profile).
    pub meta: lightcraft_meta::Metadata,
    /// What was done about the scanning lens ("" when nothing was asked).
    pub lens_note: String,
    /// The lens' vignetting correction, applied when the picture is cut out (see `lens::apply`).
    pub gain: Option<std::sync::Arc<lightcraft_pipeline::optics::Warp>>,
    /// The light field (see [`Settings::flat`]), applied when the picture is cut out, like the vignetting above (the frame is searched on the
    /// scan as it is). Its gains are shares of the frame, so it fits a scan of any size of the same shape.
    pub flat: Option<std::sync::Arc<flatfield::LightField>>,
    /// The perspective the scan was made straight with (see [`Settings::keystone`]): the light field is then laid over it the same way.
    pub keystone: Option<lightcraft_geom::Homography>,
    /// How the window of the holder on this scan lies against the one in the light field (see [`fieldfit`]); None without a light field, or when the
    /// holder's opening is not found on the scan.
    pub flat_fit: Option<fieldfit::FieldFit>,
    /// A digital photo, with what is needed to make a negative of it (see [`digitaal`]); None for a scan of film.
    pub digital: Option<std::sync::Arc<digitaal::Source>>,
}

/// What one negative of a film measures at the two ends of its range (scan values, linear light): the lightest part of its picture, the
/// clear or nearly clear film (black), and the densest part (white).
#[derive(Clone, Debug)]
pub struct FrameLevels { pub name: String, pub base: [f32; 3], pub white: [f32; 3] }

impl FrameLevels {
    /// The range this frame reached, in stops (green): how much more light its lightest part lets through than its densest. A flat
    /// frame, whose highlights were not reached, is a stop or two short of a full one.
    pub fn stops(&self) -> f32 { (self.base[1] / self.white[1].max(1e-9)).log2() }
}

/// What a whole film gives for its black: the lightest value of any of its pictures (or of the clear film round them), the film base. Black is
/// one value for the whole film (the clear film is the same everywhere); the white differs per picture (exposure and development), so it
/// is not here.
#[derive(Clone, Debug)]
pub struct FilmLevels { pub base: [f32; 3], pub base_from: String, pub frames: Vec<FrameLevels> }

impl FilmLevels {
    /// How many stops the lightest frame lies above the next lightest one: a big step means one picture shows something much lighter
    /// than the rest (a bright patch of the holder, say) that is not clear film.
    pub fn base_outlier_stops(&self) -> f32 {
        let mut v: Vec<f32> = self.frames.iter().map(|f| f.base[1]).collect();
        v.sort_by(|a, b| b.total_cmp(a));
        match (v.first(), v.get(1)) { (Some(a), Some(b)) if *b > 0.0 => (a / b).log2(), _ => 0.0 }
    }
}

/// Measures one negative for the levels of its film: the scan reduced and cut out (its own picture area), measured with its border and
/// clips. The lightest value is the higher of what the picture shows and the clear film the frame finder saw round it.
pub fn measure_frame(path: &Path, s: &Settings) -> Result<FrameLevels, String> {
    let mut scan = load(path)?;
    apply_flat(&mut scan, s);
    let f = scan.w.max(scan.h).div_ceil(1600).max(2);
    let small = shrink_scan(&scan, f);
    drop(scan);
    let fl = f as f32;
    let mut d = s.clone();
    (d.spots, d.dust, d.hair, d.dodge, d.film_base) = (Vec::new(), None, None, Vec::new(), None);
    d.crop = d.crop.map(|c| Crop { cx: c.cx / fl, cy: c.cy / fl, cw: c.cw / fl, ch: c.ch / fl, theta: c.theta });
    let cut = cutout(&small, &d)?;
    let m = measure_cut(&cut, &d)?.0;
    let base = [0, 1, 2].map(|k| m.base[k].max(cut.base.map(|b| b[k]).unwrap_or(0.0)));
    Ok(FrameLevels { name: path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string(), base, white: m.white })
}

/// What the choice of the paper of a whole film needs of one negative: the density range from black (the film base, or a step below the
/// thinnest part of a flat picture, see [`paper::black_density`]) to the densest part of the picture (where the negative no longer tells
/// tones apart), the density of the middle tone of the picture above that black, and whether the negative is blank. `sky` is the share of
/// the measured picture that is sky and was left out of the middle tone (0: none), see [`middle_density`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaperMeasure { pub range: f32, pub median: f32, pub blank: bool, pub sky: f32 }

/// The sky is left out of the middle tone when it is at least this share of the picture (a little sky changes nothing), and when at least
/// [`SKY_LAND_MIN`] of it is land (a picture that is all sky has no land to set the middle by).
const SKY_MIN: f32 = 0.05;
const SKY_LAND_MIN: f32 = 0.08;

/// Parts of a picture count as having detail when the four quarters of a [`DETAIL_SECTOR`] square differ by more than this (log density);
/// grain, averaged over the blocks the middle tone is measured on, stays well under it.
pub const DETAIL_SPAN: f32 = 0.05;
/// The side of the squares the detail is judged on, in samples (of the reduced picture the middle tone is measured on).
pub const DETAIL_SECTOR: usize = 16;
/// With less than this share of the squares having detail (a foggy or empty picture) every part counts.
const DETAIL_MIN_SHARE: f32 = 0.10;

/// For every sample of a `w` x `h` grid of densities: whether it lies in a square with detail (see [`DETAIL_SPAN`]). A flat wall, a clear
/// sky or a black background says nothing about the tones of the picture; counted in, it pulls the middle tone towards itself. `None` when
/// hardly any part has detail: then there is nothing to choose from.
pub fn detail_mask(d: &[f32], w: usize, h: usize) -> Option<Vec<bool>> {
    let q = DETAIL_SECTOR / 2;
    let mut mask = vec![false; w * h];
    let (mut passing, mut total) = (0usize, 0usize);
    for sy in 0..h / DETAIL_SECTOR {
        for sx in 0..w / DETAIL_SECTOR {
            let mean = |qx: usize, qy: usize| {
                let (mut sum, mut n) = (0f32, 0usize);
                for y in 0..q { for x in 0..q { let v = d[(sy * DETAIL_SECTOR + qy * q + y) * w + sx * DETAIL_SECTOR + qx * q + x]; if v.is_finite() { sum += v; n += 1; } } }
                (n > 0).then(|| sum / n as f32)
            };
            let parts: Vec<f32> = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().filter_map(|(qx, qy)| mean(*qx, *qy)).collect();
            total += 1;
            if parts.len() == 4 && parts.iter().cloned().fold(f32::MIN, f32::max) - parts.iter().cloned().fold(f32::MAX, f32::min) > DETAIL_SPAN {
                passing += 1;
                for y in 0..DETAIL_SECTOR { for x in 0..DETAIL_SECTOR { mask[(sy * DETAIL_SECTOR + y) * w + sx * DETAIL_SECTOR + x] = true; } }
            }
        }
    }
    (total > 0 && passing as f32 >= DETAIL_MIN_SHARE * total as f32).then_some(mask)
}

/// The middle tone of a picture: the median of the densities of `samples` (density, whether it lies in the sky). A picture with much sky
/// is the picture of the land under it: the sky is the lightest part of the positive and the densest of the negative, and counted in, the
/// middle tone of a picture of mostly sky is a light one that a Brightness for middle grey would darken, the sky with it. So what lies in
/// the sky is left out. Also gives the share of the samples that was left out (0 when the sky counted).
pub fn middle_density(samples: &[(f32, bool)]) -> (f32, f32) {
    let median = |mut v: Vec<f32>| if v.is_empty() { 0.0 } else { let mid = v.len() / 2; *v.select_nth_unstable_by(mid, |a, b| a.total_cmp(b)).1 };
    let total = samples.len().max(1) as f32;
    let sky = samples.iter().filter(|(_, in_sky)| *in_sky).count() as f32 / total;
    if sky >= SKY_MIN && 1.0 - sky >= SKY_LAND_MIN {
        (median(samples.iter().filter(|(_, in_sky)| !*in_sky).map(|(d, _)| *d).collect()), sky)
    } else {
        (median(samples.iter().map(|(d, _)| *d).collect()), 0.0)
    }
}

/// Measures a negative for [`auto_paper`], as the window measures: the scan at full size, cut out (its own picture area, with the spots
/// repaired) and measured with its border and clips, against the film base of the film (in `s`, or the clear film round the picture).
pub fn measure_paper(path: &Path, s: &Settings) -> Result<PaperMeasure, String> {
    let scan = load_with(path, s)?;
    let mut d = s.clone();
    (d.dust, d.hair, d.dodge, d.fixed_ends) = (None, None, Vec::new(), true);
    let cut = cutout(&scan, &d)?;
    let m = measure_cut(&cut, &d)?;
    let base = d.film_base.or(cut.base).ok_or_else(|| tr!("de filmbasis is niet bekend: kies hem eerst voor de hele film", "the film base is not known: pick it for the whole film first").to_string())?;
    if !m.has_fixed_ends() && !m.is_blank() { return Err(tr!("geen bruikbaar bereik tussen de filmbasis en het dichtste deel", "no usable range between the film base and the densest part").into()); }
    // the middle tone: the median density of the picture (the area that is measured, without the border or the black film edge), taken on the
    // area reduced to about two million pixels (blocks averaged, so the grain is gone)
    let border = d.border.map(|b| (b / 100.0).clamp(0.0, 0.45)).unwrap_or(if cut.framed { 0.03 } else { 0.02 });
    let inside = |edge: f32| border.max(edge).clamp(0.0, 0.45);
    let (bx, by) = ((cut.cw as f32 * inside(cut.film_edge.0)) as usize, (cut.ch as f32 * inside(cut.film_edge.1)) as usize);
    let (w, h) = (cut.cw.saturating_sub(2 * bx), cut.ch.saturating_sub(2 * by));
    let f = (((w * h) as f64 / 2_000_000.0).sqrt().ceil() as usize).max(1);
    let (sw, sh) = (w / f, h / f);
    let reduced: Vec<[f32; 3]> = (0..sh).flat_map(|y| (0..sw).map(move |x| (x, y))).map(|(x, y)| {
        let mut sum = [0f32; 3];
        for yy in 0..f { for xx in 0..f { let p = cut.buf[(by + y * f + yy) * cut.cw + bx + x * f + xx]; for k in 0..3 { sum[k] += p[k]; } } }
        sum.map(|v| v / (f * f) as f32)
    }).collect();
    // the sky (the smooth area that hangs from the top of the picture, found on the picture itself: the black film edge along the top would
    // hide it) is not counted in it
    let sky = sky::find_sky(&reduced, sw, sh, d.rot % 4);
    let in_sky = |x: usize, y: usize| sky.as_ref().is_some_and(|k| k.mask[((y / k.s).min(k.h - 1)) * k.w + (x / k.s).min(k.w - 1)]);
    // (with `detail_middle` the flat parts are left out the way the sky is: they do not say what the tones of the picture are)
    let dens: Vec<f32> = reduced.iter().map(|p| paper::density(*p)).collect();
    let detailed = if s.detail_middle { detail_mask(&dens, sw, sh) } else { None };
    let samples: Vec<(f32, bool)> = (0..sh).flat_map(|y| (0..sw).map(move |x| (x, y))).map(|(x, y)| (dens[y * sw + x], in_sky(x, y) || detailed.as_ref().is_some_and(|m| !m[y * sw + x]))).filter(|(v, _)| v.is_finite()).collect();
    let (median, sky_share) = middle_density(&samples);
    let black = m.black_density().unwrap_or_else(|| paper::density(base));
    Ok(PaperMeasure { range: m.density_range(), median: (median - black).max(0.0), blank: m.is_blank(), sky: sky_share })
}

/// The most the proposed Brightness lightens a picture. A dark picture would ask for far more to get its middle tone to middle grey, and that
/// lifts the shadows until a print on a soft grade looks flat. Darkening has no such limit, and by hand the slider goes further.
pub const AUTO_BRIGHTNESS_MAX: f32 = 20.0;

/// The grade and the Brightness that suit a negative on the paper with its ends fixed: the grade by the rule of Ilford for the range from
/// the film base to the densest part (as [`advised_grade`]), and the Brightness that brings the middle tone of the picture to middle grey,
/// zone V, or as near as [`AUTO_BRIGHTNESS_MAX`] allows. Brightness is a curve with black and white where they are, so it moves the tones in
/// between. None for a blank negative.
pub fn auto_paper(m: &PaperMeasure) -> Option<(f32, f32)> {
    if m.blank || !(m.range > 0.0) { return None; }
    let grade = paper::advised_grade(m.range);
    let p = Preset::parse("Standard")?;
    let mut params = p.params(&Sliders { exposure: 0.0, brightness: 0.0, contrast: 0.0, temp: 0.0, tint: 0.0, saturation: 0.0 });
    params.tone = Tone::Linear;
    let print = paper::Print::new(grade, &paper::Densities::of_range(m.range), 0.0, 0.0, &params, [1.0; 3], true);
    let at = print.at(m.median.clamp(0.0, m.range)).clamp(0.001, 0.999);
    // brightness is the power the picture value is raised to: 2^(-brightness / 50)
    let power = zones::mid_grey().ln() / at.ln();
    Some((grade, ((-50.0 * power.log2()).clamp(-paper::MAX_BRIGHTNESS, AUTO_BRIGHTNESS_MAX) * 10.0).round() / 10.0))
}

/// The black of a whole film from its frames: the lightest base of any of them, per channel. None without frames.
pub fn combine_levels(frames: Vec<FrameLevels>) -> Option<FilmLevels> {
    let first = frames.first()?;
    let mut base = first.base;
    for fr in &frames { for k in 0..3 { base[k] = base[k].max(fr.base[k]); } }
    let base_from = frames.iter().min_by(|a, b| (a.base[1] - base[1]).abs().total_cmp(&(b.base[1] - base[1]).abs())).map(|f| f.name.clone()).unwrap_or_default();
    Some(FilmLevels { base, base_from, frames })
}

/// The film base at (`x`, `y`) of a scan: the median of every channel over a 41 x 41 square (a speck of dust in it doesn't count). The
/// place should be clear film, between two frames or along the edge; None when it lies outside the scan.
pub fn sample_film_base(scan: &Scan, x: f32, y: f32) -> Option<[f32; 3]> {
    if x < 0.0 || y < 0.0 || x >= scan.w as f32 || y >= scan.h as f32 { return None; }
    sample_film_base_area(scan, x - 20.0, y - 20.0, x + 20.0, y + 20.0)
}

/// The film base over a piece of the scan, a rectangle (corners in scan pixels, in any order): the median of every channel, from at
/// most about 40 000 pixels spread evenly over it, so a big piece is as quick as a small one and a speck of dust doesn't count. The
/// rectangle is cut to the scan; None when nothing of it lies inside.
pub fn sample_film_base_area(scan: &Scan, xa: f32, ya: f32, xb: f32, yb: f32) -> Option<[f32; 3]> {
    let (x0, x1) = (xa.min(xb).max(0.0).round() as usize, (xa.max(xb).round().max(0.0) as usize).min(scan.w.saturating_sub(1)));
    let (y0, y1) = (ya.min(yb).max(0.0).round() as usize, (ya.max(yb).round().max(0.0) as usize).min(scan.h.saturating_sub(1)));
    if scan.w == 0 || scan.h == 0 || x0 > x1 || y0 > y1 || xa.max(xb) < 0.0 || ya.max(yb) < 0.0 || xa.min(xb) >= scan.w as f32 || ya.min(yb) >= scan.h as f32 { return None; }
    let step = ((((x1 - x0 + 1) * (y1 - y0 + 1)) as f64 / 40_000.0).sqrt().ceil() as usize).max(1);
    let mut out = [0f32; 3];
    for (ch, o) in out.iter_mut().enumerate() {
        let mut v: Vec<f32> = (y0..=y1).step_by(step).flat_map(|yy| (x0..=x1).step_by(step).map(move |xx| (xx, yy))).map(|(xx, yy)| scan.data[yy * scan.w + xx][ch] * scan.flat.as_deref().map_or(1.0, |f| f.at((xx as f32 + 0.5) / scan.w as f32, (yy as f32 + 0.5) / scan.h as f32)[ch])).collect();
        v.sort_by(|a, b| a.total_cmp(b));
        *o = v[v.len() / 2];
    }
    (out.iter().all(|v| v.is_finite() && *v > 0.0)).then_some(out)
}

/// The normal resolution of the Panasonic (47 megapixel). An RW2 picture of many more pixels than that, a pixel-shift scan of 165 megapixel
/// say (16 shots in one, four times the pixels of a normal one), is scaled back to about this size when it is opened: it takes a lot of
/// memory and time for nothing. DNG and ARW files are never reduced.
pub const TARGET_PIXELS: f64 = 47e6;

/// The size a picture of `w` x `h` pixels is scaled to when it is opened (same shape, about [`TARGET_PIXELS`]), or None when it is not more
/// than 1.4 times that (a normal one stays as it is). Only RW2 files are scaled: see [`load`].
pub fn reduced_size(w: usize, h: usize) -> Option<(usize, usize)> {
    let px = (w * h) as f64;
    if px <= 1.4 * TARGET_PIXELS { return None; }
    let f = (TARGET_PIXELS / px).sqrt();
    Some((((w as f64 * f).round() as usize).max(1), ((h as f64 * f).round() as usize).max(1)))
}

pub fn load(path: &Path) -> Result<Scan, String> {
    if !is_negative_file(path) { return Err(tr!("alleen camera-raw wordt ondersteund (DNG, ARW, RW2, NEF, RAF, CR2, CRW, PEF)", "only camera raws are supported (DNG, ARW, RW2, NEF, RAF, CR2, CRW, PEF)").into()); }
    let bytes = std::fs::read(path).map_err(|e| trf!("lezen mislukt: {e}", "reading failed: {e}"))?;
    let raw = lightcraft_raw::decode(&bytes).map_err(|e| trf!("decoderen mislukt: {e}", "decoding failed: {e}"))?;
    drop(bytes);
    let rgb = raw.develop(Method::Bilinear).map_err(|e| trf!("ontwikkelen mislukt: {e}", "developing failed: {e}"))?;
    let is_rw2 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rw2"));
    if let Some((nw, nh)) = is_rw2.then(|| reduced_size(rgb.width, rgb.height)).flatten() {
        let small = lightcraft_raster::resample::resize(&rgb, nw, nh, lightcraft_raster::resample::Filter::Lanczos3);
        drop(rgb);
        return Ok(Scan { w: small.width, h: small.height, data: small.data, meta: raw.metadata.clone(), lens_note: String::new(), gain: None, flat: None, keystone: None, flat_fit: None, digital: None });
    }
    Ok(Scan { w: rgb.width, h: rgb.height, data: rgb.data, meta: raw.metadata.clone(), lens_note: String::new(), gain: None, flat: None, keystone: None, flat_fit: None, digital: None })
}

/// [`load`], then the scanning lens' errors removed as the settings ask.
pub fn load_with(path: &Path, s: &Settings) -> Result<Scan, String> {
    let mut scan = if s.digital { digitaal::load(path)? } else { load(path)? };
    apply_lens(&mut scan, s);
    apply_flat(&mut scan, s);
    Ok(scan)
}

/// Puts the light field the settings ask for on a scan (the third part of [`load_with`]); says what was done in the scan's note. The field is
/// refused, with the reason in the note, when it does not fit the scan (another camera, another shape); it is applied with a warning when
/// the scan was made another way (another lens or aperture than the recording). The lens' vignetting correction makes way for it.
pub fn apply_flat(scan: &mut Scan, s: &Settings) {
    scan.flat = None;
    scan.flat_fit = None;
    if scan.digital.is_some() { return; }
    let Some(name) = s.flat.as_deref().filter(|n| !n.trim().is_empty()) else { return };
    let note = match flatfield::load(name).and_then(|f| f.check(scan.w, scan.h, &scan.meta).map(|warn| (f, warn))) {
        Ok((field, warn)) => {
            scan.gain = None;
            // does the holder lie where it did when the light was recorded?
            let fit = fieldfit::check(&scan.data, scan.w, scan.h, &field);
            let warn = [warn, fit.and_then(|f| f.warning())].into_iter().flatten().reduce(|a, b| format!("{a}; {b}"));
            scan.flat_fit = fit;
            // a scan made straight in perspective takes the light field straight with it
            let field = match scan.keystone { Some(k) => field.rectified(&k), None => field };
            scan.flat = Some(std::sync::Arc::new(field));
            trf!("lichtveld: {name} (de vignettering van de lens is er al in verwerkt)", "light field: {name} (the lens' vignetting is in it already)") + &warn.map(|w| format!(" ({w})")).unwrap_or_default()
        }
        Err(e) => trf!("lichtveld niet toegepast: {e}", "light field not applied: {e}"),
    };
    if !scan.lens_note.is_empty() { scan.lens_note += "; "; }
    scan.lens_note += &note;
}

/// The scan of a negative as the logarithm of its lightness, [`FOLLOW_SCALE`] times smaller: what spots picked by hand are found again in
/// (see [`spot_shadows`] and [`follow_spot`]). Reads the whole scan, which takes a few seconds.
pub fn log_picture(path: &Path, s: &Settings) -> Result<LogPicture, String> {
    let scan = load_with(path, s)?;
    let small = shrink_scan(&scan, FOLLOW_SCALE);
    Ok(LogPicture::new(&small.data, small.w, small.h))
}

/// Removes the scanning lens' errors from a scan as the settings ask (the second half of [`load_with`]).
pub fn apply_lens(scan: &mut Scan, s: &Settings) {
    let key = keystone_for(scan, s);
    let mut o = lens_options(s);
    o.persp = key.as_ref().map(|k| k.0);
    scan.keystone = key.as_ref().map(|k| k.0);
    scan.lens_note = lens::apply(scan, &o);
    if let Some((_, text)) = key { if !scan.lens_note.is_empty() { scan.lens_note += "; "; } scan.lens_note += &text; }
}

/// The perspective that makes this scan straight, with what to say about it: when the settings ask for it, a light field is chosen and fits the scan,
/// and the edges of its window are not parallel (see [`flatfield::Geometry::keystone`]).
fn keystone_for(scan: &Scan, s: &Settings) -> Option<(lightcraft_geom::Homography, String)> {
    if !s.keystone { return None; }
    let field = flatfield::load(s.flat.as_deref().filter(|n| !n.trim().is_empty())?).ok()?;
    field.check(scan.w, scan.h, &scan.meta).ok()?;
    let g = field.info.measure.geometry.as_ref()?;
    let p = g.keystone(field.info.measure.window, scan.w as f32 / scan.h as f32)?;
    let c = g.convergence();
    Some((p, trf!("trapezium rechtgezet (randen {:.2}° boven/onder en {:.2}° links/rechts uit elkaar)", "keystone straightened (edges {:.2}° top/bottom and {:.2}° left/right out of parallel)", c[0], c[1])))
}

/// A copy of the scan `factor` times smaller (every pixel the average of a `factor` x `factor` block), for a first quick look:
/// it has the metadata but no lens correction.
pub fn shrink_scan(scan: &Scan, factor: usize) -> Scan {
    let f = factor.max(1);
    let (w, h) = (scan.w / f, scan.h / f);
    let mut data = vec![[0f32; 3]; w * h];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in data.chunks_mut(rows * w).enumerate() {
            sc.spawn(move || for (i, o) in chunk.iter_mut().enumerate() {
                let (x, y) = (i % w, ci * rows + i / w);
                let mut sum = [0f32; 3];
                for dy in 0..f { for dx in 0..f { let p = scan.data[(y * f + dy) * scan.w + x * f + dx]; for k in 0..3 { sum[k] += p[k]; } } }
                *o = sum.map(|v| v / (f * f) as f32);
            });
        }
    });
    Scan { data, w, h, meta: scan.meta.clone(), lens_note: String::new(), gain: None, flat: scan.flat.clone(), keystone: None, flat_fit: None, digital: scan.digital.clone() }
}

/// The picture area of a scan, straightened and cut out (or the whole scan when no frame is found).
#[derive(Clone)]
pub struct Cutout<'a> {
    pub buf: Cow<'a, [[f32; 3]]>,
    pub cw: usize,
    pub ch: usize,
    /// Film base from the clear rebate or gap, when one was found.
    pub base: Option<[f32; 3]>,
    pub framed: bool,
    /// The picture area in scan pixels (found, or the hand-made one); None for the whole scan.
    pub geom: Option<Crop>,
    /// What was found, for the user.
    pub note: String,
    /// How much of the black film edge the cut-out really holds on each side: (share of the width, share of the height), 0 when it
    /// holds none (a hand-made area, the whole scan, or a frame that could not be grown: the lit opening of the holder stops it).
    pub film_edge: (f32, f32),
}

impl Cutout<'_> {
    /// The film edge on each side as a share of the width and of the height of a result turned by `rot` quarter turns: with an odd
    /// number of them the result's width is the cut-out's height, so the two swap (a flip changes nothing, the edge is on all sides).
    pub fn film_edge_for(&self, rot: usize) -> (f32, f32) {
        if rot % 2 == 1 { (self.film_edge.1, self.film_edge.0) } else { self.film_edge }
    }

    /// A copy that owns its pixels (to keep after the scan is gone).
    pub fn into_owned(self) -> Cutout<'static> {
        Cutout { buf: Cow::Owned(self.buf.into_owned()), cw: self.cw, ch: self.ch, base: self.base, framed: self.framed, geom: self.geom, note: self.note, film_edge: self.film_edge }
    }
}

/// A quick look at the negative itself (not converted), about `long_edge` pixels along the long side, 8-bit grey.
pub fn thumbnail(path: &Path, long_edge: usize) -> Result<(usize, usize, Vec<u8>), String> {
    let bytes = std::fs::read(path).map_err(|e| trf!("lezen mislukt: {e}", "reading failed: {e}"))?;
    let raw = match lightcraft_raw::decode_reduced(&bytes, long_edge * 2) {
        Ok(Some(r)) => r,
        _ => lightcraft_raw::decode(&bytes).map_err(|e| trf!("decoderen mislukt: {e}", "decoding failed: {e}"))?,
    };
    drop(bytes);
    let rgb = raw.develop(Method::Bilinear).map_err(|e| trf!("ontwikkelen mislukt: {e}", "developing failed: {e}"))?;
    let st = rgb.width.max(rgb.height).div_ceil(long_edge).max(1);
    let (w, h) = (rgb.width / st, rgb.height / st);
    Ok((w, h, stretch((0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| rgb.data[y * st * rgb.width + x * st][1]).collect())))
}

/// Small pictures of the negatives, kept as JPEG files in the folder `thumbnails` next to them, so opening a film again
/// is quick and nothing is packed away. `<naam>.jpg` is the converted look, `<naam>.scan.jpg` the plain scan that is
/// made first; a picture is used only while it is newer than the negative.
pub const THUMB_DIR: &str = "thumbnails";
pub const THUMB_EDGE: usize = 260;

pub struct Thumb { pub w: usize, pub h: usize, pub rgb: Vec<u8>, pub edited: bool }

fn in_digital_folder(src: &Path) -> bool {
    src.parent().is_some_and(|d| load_film_info(if d.as_os_str().is_empty() { Path::new(".") } else { d }).digitaal)
}

fn thumb_names(src: &Path) -> (PathBuf, PathBuf) {
    let dir = src.parent().unwrap_or(Path::new(".")).join(THUMB_DIR);
    let name = src.file_name().and_then(|n| n.to_str()).unwrap_or("negatief");
    // a folder that changes between film and digital keeps both sets of small pictures apart
    let name = if in_digital_folder(src) { format!("{name}.foto") } else { name.to_string() };
    (dir.join(format!("{name}.jpg")), dir.join(format!("{name}.scan.jpg")))
}

fn newer_than(file: &Path, src: &Path) -> bool {
    match (std::fs::metadata(file).and_then(|m| m.modified()), std::fs::metadata(src).and_then(|m| m.modified())) {
        (Ok(a), Ok(b)) => a >= b,
        _ => false,
    }
}

fn read_jpeg(path: &Path) -> Option<(usize, usize, Vec<u8>)> {
    let bytes = std::fs::read(path).ok()?;
    let mut d = zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
    let px = d.decode().ok()?;
    let info = d.info()?;
    let (w, h) = (info.width as usize, info.height as usize);
    (px.len() == w * h * 3).then_some((w, h, px))
}

/// The saved small picture of a negative, when there is a current one (the converted look first).
pub fn read_thumb(src: &Path) -> Option<Thumb> {
    let (edited, scan) = thumb_names(src);
    for (path, is_edited) in [(edited, true), (scan, false)] {
        if newer_than(&path, src) {
            if let Some((w, h, rgb)) = read_jpeg(&path) { return Some(Thumb { w, h, rgb, edited: is_edited }); }
        }
    }
    None
}

/// Saves a small picture; `edited` marks the converted look (it replaces the plain scan one).
pub fn write_thumb(src: &Path, w: usize, h: usize, rgb: &[u8], edited: bool) -> Result<(), String> {
    let (done, scan) = thumb_names(src);
    let path = if edited { &done } else { &scan };
    if let Some(dir) = path.parent() { std::fs::create_dir_all(dir).map_err(|e| trf!("map {} maken mislukt: {e}", "making the folder {} failed: {e}", dir.display()))?; }
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 85).encode(rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).map_err(|e| trf!("jpeg schrijven mislukt: {e}", "writing the jpeg failed: {e}"))?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, out).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| trf!("{} schrijven mislukt: {e}", "writing {} failed: {e}", path.display()))?;
    if edited { let _ = std::fs::remove_file(&scan); }
    Ok(())
}

/// A small picture of the plain scan, quickly: from the JPEG preview the camera put in the file (only the start of the
/// file is read, not the 300 MB of pixels). None when the file has no usable preview.
fn preview_thumb(src: &Path) -> Option<(usize, usize, Vec<u8>)> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(src).ok()?.take(32 << 20).read_to_end(&mut head).ok()?;
    let jpeg = lightcraft_raw::embedded_preview(&head)?;
    drop(head);
    let mut d = zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&jpeg));
    let px = d.decode().ok()?;
    let info = d.info()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let rgb: Vec<u8> = if px.len() == w * h * 3 { px } else if px.len() == w * h { px.iter().flat_map(|v| [*v; 3]).collect() } else { return None };
    if w < 64 || h < 64 { return None; }
    Some(shrink_rgb(w, h, &rgb, THUMB_EDGE))
}

/// The saved picture, or the scan read quickly and saved (so the next time it is there).
pub fn ensure_thumb(src: &Path) -> Result<Thumb, String> {
    if let Some(t) = read_thumb(src) { return Ok(t); }
    if in_digital_folder(src) {
        // the camera's own preview, in grey and upright
        let (w, h, rgb) = match preview_thumb(src) {
            Some(t) => t,
            None => { let (w, h, g) = thumbnail(src, THUMB_EDGE)?; (w, h, g.iter().flat_map(|v| [*v; 3]).collect()) }
        };
        let grey: Vec<[u8; 3]> = rgb.chunks_exact(3).map(|c| [((c[0] as u32 * 54 + c[1] as u32 * 183 + c[2] as u32 * 19) >> 8) as u8; 3]).collect();
        let (px, w, h) = digitaal::upright(grey, w, h, digitaal::orientation_of(src));
        let rgb: Vec<u8> = px.into_iter().flatten().collect();
        let _ = write_thumb(src, w, h, &rgb, false);
        return Ok(Thumb { w, h, rgb, edited: false });
    }
    // inverted, so the plain scan already looks like a picture until the converted look replaces it
    let (w, h, rgb) = match preview_thumb(src) {
        Some((w, h, rgb)) => (w, h, rgb.iter().map(|v| 255 - *v).collect::<Vec<u8>>()),
        None => {
            let (w, h, g) = thumbnail(src, THUMB_EDGE)?;
            (w, h, g.iter().flat_map(|v| [255 - *v; 3]).collect())
        }
    };
    let _ = write_thumb(src, w, h, &rgb, false);
    Ok(Thumb { w, h, rgb, edited: false })
}

/// Shrinks an 8-bit RGB picture to about `edge` pixels along the long side, averaging blocks of pixels.
pub fn shrink_rgb(w: usize, h: usize, rgb: &[u8], edge: usize) -> (usize, usize, Vec<u8>) {
    let st = w.max(h).div_ceil(edge).max(1);
    let (ow, oh) = ((w / st).max(1), (h / st).max(1));
    let mut out = Vec::with_capacity(ow * oh * 3);
    for y in 0..oh { for x in 0..ow {
        let mut sum = [0u32; 3];
        for yy in 0..st { for xx in 0..st { let i = ((y * st + yy).min(h - 1) * w + (x * st + xx).min(w - 1)) * 3; for k in 0..3 { sum[k] += rgb[i + k] as u32; } } }
        let n = (st * st) as u32;
        out.extend(sum.map(|s| (s / n) as u8));
    } }
    (ow, oh, out)
}

/// Saves the converted look of a negative as its small picture.
pub fn write_result_thumb(src: &Path, pos: &Positive) -> Result<(), String> {
    let rgb: Vec<u8> = pos.px.iter().flat_map(|p| if pos.gray { let v = (p[0] >> 8) as u8; [v, v, v] } else { [(p[0] >> 8) as u8, (p[1] >> 8) as u8, (p[2] >> 8) as u8] }).collect();
    let (w, h, small) = shrink_rgb(pos.w, pos.h, &rgb, THUMB_EDGE);
    write_thumb(src, w, h, &small, true)
}

/// The film base a cut-out is made to agree on (see [`mono`]): the picked one, else the one `found` in the frame. None when the film is not
/// black and white, or no usable film base is known. [`cutout_early`] and [`measure_cut`] both ask this, so they agree on whether it was done.
fn mono_base(s: &Settings, found: Option<[f32; 3]>) -> Option<[f32; 3]> {
    (s.mono && !s.digital).then(|| s.film_base.or(found)).flatten().filter(|b| b.iter().all(|v| v.is_finite() && *v > 0.0))
}

/// After the channels were made to agree on `base`, what was measured in each of them is one measurement: the same transmittance, in the
/// channel's own scale. (Measured one by one on their raw scales, the channels would differ by the fineness of the histogram.)
fn unify_channels(m: &mut lightcraft_film::Measurement, base: [f32; 3]) {
    for v in [&mut m.base, &mut m.black, &mut m.white] { let t = v[1] / base[1]; *v = base.map(|b| b * t); }
    m.balance = [1.0; 3];
}

/// What the note of a cut-out says about the channels made to agree (see [`mono`]).
fn mono_text(a: [f32; 3]) -> String { trf!("; kanalen gelijkgetrokken (rood {:.3}, blauw {:.3} x groen)", "; channels equalised (red {:.3}, blue {:.3} x green)", a[0], a[2]) }

pub fn cutout<'a>(scan: &'a Scan, cfg: &Settings) -> Result<Cutout<'a>, String> { cutout_early(scan, cfg, &mut |_| {}) }

/// [`cutout`] that first shows `early` the picture area as it is cut out, before the (slow) dust and hair repair is made
/// on it; called only when such a repair is asked for. A window can show that first look while the repair goes on.
pub fn cutout_early<'a>(scan: &'a Scan, cfg: &Settings, early: &mut dyn FnMut(&Cutout<'_>)) -> Result<Cutout<'a>, String> {
    let (right, manual, dust) = (cfg.right, cfg.crop.as_ref(), cfg.dust);
    let (data, w, h) = (&scan.data[..], scan.w, scan.h);
    let mut window = false;
    let digital = scan.digital.as_deref();
    let (right, dust) = (right && digital.is_none(), dust);
    let auto = if digital.is_some() {
        None
    } else if right {
        find_right(data, w, h)
    } else {
        let fits_holder = |f: &Frame| match window_rect(data, w, h) {
            Some((xl, xr, yt, yb, _)) => f.cw as f32 >= (xr - xl) * 5.0 * 0.9 && f.ch as f32 >= (yb - yt) * 5.0 * 0.9,
            None => true,
        };
        find_frame(data, w, h).filter(|f| fits_holder(f)).or_else(|| { let f = find_window(data, w, h); window = f.is_some(); f })
    };
    if right && auto.is_none() && manual.is_none() { return Err(tr!("rechter negatief niet gevonden (geen strook met twee negatieven?)", "right-hand negative not found (not a strip of two negatives?)").into()); }
    // the film's format gives the frame its shape when the finder was a few percent off (one side clear, the other not)
    let mut shaped: Option<f32> = None;
    let auto = match (cfg.format_ratio, manual) {
        (Some(r), None) => auto.map(|f| {
            let limits = window_rect(data, w, h).map(|(xl, xr, yt, yb, _)| (xl * 5.0, xr * 5.0, yt * 5.0, yb * 5.0)).unwrap_or((2.0, w as f32 - 3.0, 2.0, h as f32 - 3.0));
            match fit_ratio(f, r, limits, window, &|fr| edge_strength(data, w, h, fr)) { Some(g) => { shaped = Some(r); g } None => f }
        }),
        _ => auto,
    };
    // a hand-made area replaces the geometry; the film base still comes from the automatic search when it found one
    let frame = match manual {
        Some(m) => Some(Frame { cx: m.cx, cy: m.cy, cw: (m.cw.round() as usize).max(16), ch: (m.ch.round() as usize).max(16), theta: m.theta, base: auto.as_ref().map(|f| f.base).unwrap_or([f32::NAN; 3]) }),
        None => auto,
    };
    // a strip of the black film edge along with the picture (an area drawn by hand is taken exactly as drawn)
    let before_growing = frame.as_ref().map(|f| (f.cw, f.ch));
    let frame = frame.map(|f| if manual.is_none() { grow_frame(f, cfg.edge / 100.0, w, h, window_rect(data, w, h)) } else { f });
    // what the growing really added on each side (it stops at the scan and at the holder's opening, so often it is less than `edge`)
    let film_edge = match (before_growing, frame.as_ref()) { (Some(before), Some(f)) => film_edge_of(before, (f.cw, f.ch)), _ => (0.0, 0.0) };
    let Some(f) = frame else {
        let mut note = if digital.is_some() { trf!("digitale foto: {w}x{h} px", "digital photo: {w}x{h} px") } else { trf!("geen filmrand gevonden: heel beeld ({w}x{h} px)", "no film edge found: whole picture ({w}x{h} px)") };
        if !scan.lens_note.is_empty() { note += &format!("; {}", scan.lens_note); }
        let mono_base = mono_base(cfg, None);
        let base = digital.map(|_| [digitaal::BASE; 3]);
        let buf = if dust.is_some() || cfg.hair.is_some() || !cfg.spots.is_empty() || scan.gain.is_some() || scan.flat.is_some() || mono_base.is_some() || digital.is_some() {
            let mut b = data.to_vec();
            if let Some(g) = scan.gain.as_deref() {
                for (i, px) in b.iter_mut().enumerate() {
                    let gn = g.gain(lightcraft_geom::Point::new((i % w) as f64 + 0.5, (i / w) as f64 + 0.5));
                    for v in px.iter_mut() { *v *= gn; }
                }
            }
            if let Some(f) = scan.flat.as_deref() {
                for (i, px) in b.iter_mut().enumerate() {
                    let gn = f.at(((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32);
                    for k in 0..3 { px[k] *= gn[k]; }
                }
            }
            if let Some(src) = digital { digitaal::to_negative(&mut b, src, cfg); }
            if let Some(base) = mono_base { if let Some(a) = mono::equalise(&mut b, w, h, base) { note += &mono_text(a); } }
            if dust.is_some() || cfg.hair.is_some() { early(&Cutout { buf: Cow::Borrowed(&b[..]), cw: w, ch: h, base, framed: false, geom: None, note: note.clone(), film_edge: (0.0, 0.0) }); }
            let n = dust.map(|sens| dust::remove(&mut b, w, h, sens)).unwrap_or(0);
            let hairs = cfg.hair.map(|sens| dust::remove_hairs_auto(&mut b, w, h, sens)).unwrap_or(0);
            let n = n + dust::remove_spots(&mut b, w, h, &cfg.spots);
            if digital.is_none() || n > 0 { note += &trf!("; stof: {n} plekjes hersteld", "; dust: {n} spots repaired"); }
            if cfg.hair.is_some() { note += &trf!("; haren: {hairs} hersteld", "; hairs: {hairs} repaired"); }
            Cow::Owned(b)
        } else { Cow::Borrowed(data) };
        return Ok(Cutout { buf, cw: w, ch: h, base, framed: false, geom: None, note, film_edge: (0.0, 0.0) });
    };
    let base = if digital.is_some() { Some([digitaal::BASE; 3]) } else if f.base[0].is_nan() { None } else { Some(f.base) };
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let (s, c) = (f.theta.sin(), f.theta.cos());
    let vignette = scan.gain.as_deref();
    let flat = scan.flat.as_deref();
    let mut buf = vec![[0f32; 3]; f.cw * f.ch];
    let rows = f.ch.div_ceil(threads);
    std::thread::scope(|sc| {
        for (ci, chunk) in buf.chunks_mut(rows * f.cw).enumerate() {
            let f = &f;
            sc.spawn(move || for (i, o) in chunk.iter_mut().enumerate() {
                let idx = ci * rows * f.cw + i;
                let (u, v) = ((idx % f.cw) as f32, (idx / f.cw) as f32);
                let (du, dv) = (u - f.cw as f32 / 2.0, v - f.ch as f32 / 2.0);
                let (sx, sy) = (f.cx + du * c - dv * s, f.cy + du * s + dv * c);
                let (x0, y0) = (sx.floor().clamp(0.0, (w - 2) as f32) as usize, sy.floor().clamp(0.0, (h - 2) as f32) as usize);
                let (fx, fy) = ((sx - x0 as f32).clamp(0.0, 1.0), (sy - y0 as f32).clamp(0.0, 1.0));
                let (p00, p10, p01, p11) = (data[y0 * w + x0], data[y0 * w + x0 + 1], data[(y0 + 1) * w + x0], data[(y0 + 1) * w + x0 + 1]);
                for k in 0..3 { o[k] = (p00[k] * (1.0 - fx) + p10[k] * fx) * (1.0 - fy) + (p01[k] * (1.0 - fx) + p11[k] * fx) * fy; }
                if let Some(g) = vignette {
                    let gn = g.gain(lightcraft_geom::Point::new(sx as f64 + 0.5, sy as f64 + 0.5));
                    for v in o.iter_mut() { *v *= gn; }
                }
                if let Some(fl) = flat {
                    let gn = fl.at((sx + 0.5) / w as f32, (sy + 0.5) / h as f32);
                    for k in 0..3 { o[k] *= gn[k]; }
                }
            });
        }
    });
    if let Some(src) = digital { digitaal::to_negative(&mut buf, src, cfg); }
    // black-and-white film: the three channels made to agree on the film base (the picked one, else the one found), before anything looks at them
    let mut mono_note = String::new();
    if let Some(b) = mono_base(cfg, base) { if let Some(a) = mono::equalise(&mut buf, f.cw, f.ch, b) { mono_note = mono_text(a); } }
    // dust: found by the detector and/or picked by hand (scan pixels -> pixels of this cut-out)
    let geom = Crop { cx: f.cx, cy: f.cy, cw: f.cw as f32, ch: f.ch as f32, theta: f.theta };
    let by_hand: Vec<Spot> = cfg.spots.iter().map(|p| p.mapped(|x, y| scan_to_cutout(&geom, x, y))).collect();
    let what = if manual.is_some() { tr!("kader met de hand", "hand-made frame").to_string() } else if right { tr!("rechter negatief gevonden", "right-hand negative found").to_string() } else if window { tr!("houderopening gevonden (filmrand niet te onderscheiden, uitsnede ruw)", "holder opening found (film edge not distinct, rough crop)").to_string() } else { tr!("kader gevonden", "frame found").to_string() } + &shaped.map(|r| trf!(", vorm van het filmformaat ({}) toegepast", ", shape of the film format ({}) applied", ratio_text(r))).unwrap_or_default();
    if dust.is_some() || cfg.hair.is_some() {
        let note = trf!("{what}: {}x{} px, kanteling {:.2} graden", "{what}: {}x{} px, tilt {:.2} degrees", f.cw, f.ch, f.theta.to_degrees()) + &mono_note + &(if scan.lens_note.is_empty() { String::new() } else { format!("; {}", scan.lens_note) });
        early(&Cutout { buf: Cow::Borrowed(&buf[..]), cw: f.cw, ch: f.ch, base, framed: true, geom: Some(geom), note, film_edge });
    }
    let mut hairs_removed = 0;
    let removed = if dust.is_some() || cfg.hair.is_some() || !by_hand.is_empty() {
        let auto = dust.map(|sens| dust::remove(&mut buf, f.cw, f.ch, sens)).unwrap_or(0);
        hairs_removed = cfg.hair.map(|sens| dust::remove_hairs_auto(&mut buf, f.cw, f.ch, sens)).unwrap_or(0);
        Some(auto + dust::remove_spots(&mut buf, f.cw, f.ch, &by_hand))
    } else { None };
    Ok(Cutout {
        note: trf!("{what}: {}x{} px, kanteling {:.2} graden{}", "{what}: {}x{} px, tilt {:.2} degrees{}", f.cw, f.ch, f.theta.to_degrees(), removed.map(|n| trf!("; stof: {n} plekjes hersteld", "; dust: {n} spots repaired")).unwrap_or_default() + &(if cfg.hair.is_some() { trf!("; haren: {hairs_removed} hersteld", "; hairs: {hairs_removed} repaired") } else { String::new() })) + &mono_note + &(if scan.lens_note.is_empty() { String::new() } else { format!("; {}", scan.lens_note) }),
        cw: f.cw, ch: f.ch, base, framed: true,
        geom: Some(geom),
        buf: Cow::Owned(buf),
        film_edge,
    })
}

/// Repairs more hand-picked spots (scan pixels) in a cut-out made earlier with the same settings, instead of cutting out
/// and repairing everything again. The spots come after the ones already repaired, exactly as in a full run, so the
/// result is the same as [`cutout`] with the longer list.
pub fn add_spots(cut: &mut Cutout<'_>, spots: &[Spot]) {
    if spots.is_empty() { return; }
    let by_hand: Vec<Spot> = spots.iter().map(|p| match &cut.geom { Some(g) => p.mapped(|x, y| scan_to_cutout(g, x, y)), None => *p }).collect();
    let n = dust::remove_spots(cut.buf.to_mut(), cut.cw, cut.ch, &by_hand);
    // keep the count in the note right
    let key = tr!("stof: ", "dust: ");
    if let Some(i) = cut.note.find(key) {
        let at = i + key.len();
        let digits: String = cut.note[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(old) = digits.parse::<usize>() { cut.note.replace_range(at..at + digits.len(), &(old + n).to_string()); return; }
    }
    cut.note += &trf!("; stof: {n} plekjes hersteld", "; dust: {n} spots repaired");
}

/// The whole scan as a small 8-bit grey picture of the negative (about `long_edge` pixels along the long side), for
/// drawing a picture area on. Returns width, height, the step in scan pixels per picture pixel, and the pixels.
pub fn overview(scan: &Scan, long_edge: usize) -> (usize, usize, usize, Vec<u8>) {
    let st = scan.w.max(scan.h).div_ceil(long_edge).max(1);
    let (w, h) = (scan.w / st, scan.h / st);
    (w, h, st, stretch((0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| scan.data[y * st * scan.w + x * st][1]).collect()))
}

/// Maps values to 8-bit grey with the brightest 0.5 % at white and a display gamma.
fn stretch(g: Vec<f32>) -> Vec<u8> {
    let mut sorted = g.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let top = sorted[sorted.len() * 995 / 1000].max(1e-4);
    g.iter().map(|v| ((v / top).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8).collect()
}

/// A point of the cut-out (pixels) in scan pixels, and back.
pub fn cutout_to_scan(g: &Crop, x: f32, y: f32) -> (f32, f32) {
    let (s, c) = g.theta.sin_cos();
    let (du, dv) = (x - g.cw / 2.0, y - g.ch / 2.0);
    (g.cx + du * c - dv * s, g.cy + du * s + dv * c)
}
pub fn scan_to_cutout(g: &Crop, x: f32, y: f32) -> (f32, f32) {
    let (s, c) = g.theta.sin_cos();
    let (dx, dy) = (x - g.cx, y - g.cy);
    (dx * c + dy * s + g.cw / 2.0, -dx * s + dy * c + g.ch / 2.0)
}

/// Where a point of a preview (a `Positive` of size `ow` x `oh` made with step `st` from a cut-out of `cw` x `ch`, with
/// the settings' rotation and mirroring) lies in the cut-out, and back. Continuous coordinates (a pixel spans i..i+1).
pub fn preview_to_cutout(x: f32, y: f32, ow: usize, oh: usize, st: usize, cw: usize, ch: usize, rot: usize, flip: bool) -> (f32, f32) {
    let (sw, sh) = ((cw / st) as f32, (ch / st) as f32);
    let _ = oh;
    let fx = if flip { ow as f32 - x } else { x };
    let (sx, sy) = match rot % 4 { 1 => (y, sh - fx), 2 => (sw - fx, sh - y), 3 => (sw - y, fx), _ => (fx, y) };
    (sx * st as f32, sy * st as f32)
}
pub fn cutout_to_preview(x: f32, y: f32, ow: usize, oh: usize, st: usize, cw: usize, ch: usize, rot: usize, flip: bool) -> (f32, f32) {
    let (sw, sh) = ((cw / st) as f32, (ch / st) as f32);
    let _ = oh;
    let (sx, sy) = (x / st as f32, y / st as f32);
    let (fx, py) = match rot % 4 { 1 => (sh - sy, sx), 2 => (sw - sx, sh - sy), 3 => (sy, sw - sx), _ => (sx, sy) };
    (if flip { ow as f32 - fx } else { fx }, py)
}

/// The margin (percent of each edge) measuring leaves out when none is set: 3 for a found picture area, 2 for a whole sheet.
pub fn auto_border(framed: bool) -> f32 { if framed { 10.0 } else { 2.0 } }

/// A converted positive, 16 bits per channel, interleaved.
/// `step` is the number of cut-out pixels per picture pixel (1 at full resolution).
/// `clip` (previews only): per pixel bit 0 = the conversion clips it at its white point, bit 1 = at its black point, bit 2 = the
/// result ends in zone 0 (black without detail), bit 3 = the Zwartclip lift took it well clear of black (bit 1 is then no warning,
/// though the measurement still counts it), bit 4 = the result ends in zone X (white without detail). Witclip above 0 leaves nothing at the white point: its marks are made after the
/// shoulder. Burn and dodge is taken into account: a mark is gone where it has burnt a highlight down or dodged a shadow up (see
/// `rework_clip_marks`); it never adds one. `clip_plain` holds the marks as they were
/// before burn and dodge, and is empty when there are none to rework (then it is the same as `clip`).
pub struct Positive { pub w: usize, pub h: usize, pub px: Vec<[u16; 3]>, pub gray: bool, pub step: usize, pub clip: Vec<u8>, pub clip_plain: Vec<u8>, /** The middle the grade of Linear + Gamma turned round, when it has one other than 2. */ pub grade_middle: Option<f32> }

/// What measuring a cut-out gives (black and white points, the film base): it depends on the picture, the border margin
/// and the clips, but not on tone, light or colour settings, so a window can keep it while those change.
#[derive(Clone, Copy)]
pub struct Measured(lightcraft_film::Measurement, paper::Densities, bool, bool);

impl Measured {
    /// The density range of the picture, from its thinnest to its densest part: what the grade of a paper is chosen by. 0 for a
    /// negative with nothing on it (see [`paper::BLANK_RANGE`]): there is no picture to choose a grade by.
    pub fn density_range(&self) -> f32 { if self.2 { 0.0 } else { self.1.range() } }

    /// Whether the ends are fixed: the film base is black and the densest part of the picture white ([`Settings::fixed_ends`]; the film
    /// base has to be known, and the picture to have something between it and its densest part).
    pub fn has_fixed_ends(&self) -> bool { self.3 }

    /// The density that prints as black when the ends are fixed (see [`paper::black_density`]); None when they are not.
    pub fn black_density(&self) -> Option<f32> { self.3.then_some(self.1.thin) }

    /// Whether the negative has nothing on it: clear film. It is printed as a normal negative of its film would be, so that it comes
    /// out black (zone 0) like the film edge, instead of middle grey on paper or a picture of stretched grain.
    pub fn is_blank(&self) -> bool { self.2 }

    /// Where the points that Witclip and Zwartclip below 0 cut off more lie on the density scale of the picture, from its black (the
    /// thinnest end, or the film base when the ends are fixed): what the graph of the tone curve needs of the measuring.
    pub fn clip_ends(&self) -> (f32, f32) { (self.1.thin_clip - self.1.thin, self.1.dense_clip - self.1.thin) }
}

/// The share of the pixels that may be cut off at one end of the conversion for a clip slider value `c` (-5..5): 0.3 % at
/// 0 (the usual normalisation), none at +1, more than that below 0 (1 % more for every step down).
pub fn clip_fraction(c: f32) -> f32 {
    let c = if c.is_finite() { c.clamp(-5.0, 5.0) } else { 0.0 };
    if c >= 0.0 { 0.003 * (1.0 - c.min(1.0)) } else { 0.003 + (-c) * 0.01 }
}

/// The share of the pixels the white point may cut off for the Witclip value `c`: 0.3 % from 0 upwards (the highlights beyond it
/// are not saved by moving the white point, which would darken and flatten the whole picture, but by a soft shoulder, see
/// [`highlight_knee_stops`]), more below 0 (1 % more for every step down).
pub fn white_clip_fraction(c: f32) -> f32 { if c.is_finite() && c < 0.0 { clip_fraction(c) } else { clip_fraction(0.0) } }

/// The same for the black point and the Zwartclip value `c`: 0.3 % from 0 upwards (the darkest tones are then eased up by a soft
/// lift, see [`shadow_knee`], not by moving the black point), more below 0.
pub fn black_clip_fraction(c: f32) -> f32 { white_clip_fraction(c) }

/// How far below white the shoulder that recovers the highlights begins, in display stops, for the Witclip value `c`: none at 0 and
/// below (then there is no shoulder), a quarter stop for every step above 0 (up to 1.25 stops at +5). Only the lightest tones are
/// pushed down: the converter shows 3 stops between black and white.
pub fn highlight_knee_stops(c: f32) -> f32 { if c.is_finite() && c > 0.0 { c.min(5.0) * 0.25 } else { 0.0 } }

/// How far up the soft lift of the darkest tones reaches, on the 0..1 scale of the result (255 levels of the 8-bit picture), for the
/// Zwartclip value `c`: none at 0 and below (then there is no lift), 0.03 (8 levels) for every step above 0, up to 0.15 (38 levels)
/// at +5. Black comes up to a third of that, zone I a little; from the knee up nothing changes. There is nothing to recover below
/// the black point, a negative holds no information there: the lift only makes the darkest tones lighter.
pub fn shadow_knee(c: f32) -> f32 { if c.is_finite() && c > 0.0 { c.min(5.0) * 0.03 } else { 0.0 } }

/// Measures a cut-out with the border margin and clips of `s`.
pub fn measure_cut(cut: &Cutout, s: &Settings) -> Result<Measured, String> {
    let (buf, cw, ch) = (&cut.buf[..], cut.cw, cut.ch);
    let ms = (((cw * ch) as f32 / 1_500_000.0).sqrt().ceil() as usize).max(1);
    let small: Vec<[f32; 3]> = (0..ch / ms).flat_map(|y| (0..cw / ms).map(move |x| (x, y))).map(|(x, y)| buf[y * ms * cw + x * ms]).collect();
    let measured_with = |black_clip: f32, white_clip: f32| measure(&small, cw / ms, ch / ms, &MeasureOptions { border: s.border.map(|b| (b / 100.0).clamp(0.0, 0.45)).unwrap_or(if cut.framed { 0.03 } else { 0.02 }), black_clip, white_clip, ..MeasureOptions::default() })
        .map_err(|e| trf!("meten mislukt: {e}", "measuring failed: {e}"));
    let (black, white) = (black_clip_fraction(s.black_clip), white_clip_fraction(s.white_clip));
    let mut m = measured_with(black, white)?;
    if std::env::var("NEGDEBUG").is_ok() { eprintln!("base {:?} / measured base {:?} white {:?}", cut.base, m.base, m.white); }
    // Multigrade exposes its paper on the picture without what Witclip and Zwartclip below 0 cut off more: that comes after
    let usual = clip_fraction(0.0);
    let mut plain = if black == usual && white == usual { m } else { measured_with(usual, usual)? };
    if let Some(base) = mono_base(s, cut.base) { unify_channels(&mut m, base); unify_channels(&mut plain, base); }
    // nothing on the negative (clear film, on a film base that is known): what it measures is grain, so it takes the ends of a normal
    // negative of this film: Multigrade then centres the print on that, and the other tone curves do not stretch the grain over the whole
    // picture; the clear film comes out black, like the film edge
    let blank = s.film_base.or(cut.base).filter(|base| !s.digital && paper::is_blank(plain.black, plain.white, *base));
    if let Some(base) = blank {
        let (thin, dense) = paper::typical_ends(base);
        for each in [&mut m, &mut plain] { each.black = thin; each.white = dense; }
    }
    let mut densities = paper::Densities { thin: paper::density(plain.black), dense: paper::density(plain.white), thin_clip: paper::density(m.black), dense_clip: paper::density(m.white), anchor: s.digital.then(|| (digitaal::middle_density(s), digitaal::middle_value())) };
    // the ends fixed: black is the film base itself, not the thinnest part of the picture (which lies a little above it), unless the picture
    // lies well above the film base (a flat negative, which would come out grey): then a step below its thinnest part
    let film = s.film_base.or(cut.base).map(paper::density).filter(|d| d.is_finite());
    let black = film.map(|f| paper::black_density(f, densities.thin));
    let fixed = s.fixed_ends && !s.digital && black.is_some_and(|b| densities.dense - b > 0.2);
    if let (true, Some(black)) = (fixed, black) { densities.thin = black; densities.thin_clip = densities.thin_clip.max(black); }
    Ok(Measured(m, densities, blank.is_some(), fixed))
}

/// The paper grade of a conversion: for the profile "multigrade" with a grey result (there is no colour on this paper).
pub fn paper_grade_of(s: &Settings) -> Option<f32> {
    (s.tone.as_deref() == Some("multigrade") && s.gray).then_some(s.grade)
}

/// The grade a burn and dodge selection is printed on, when that is another one than the picture's: only on Multigrade paper (a grey
/// result with that profile), the grade being one of [`GRADES`].
pub fn region_grade(s: &Settings, r: &Region) -> Option<f32> {
    let picture = paper_grade_of(s)?;
    r.grade.filter(|g| g.is_finite() && paper::grade_index(*g) != paper::grade_index(picture)).map(|g| GRADES[paper::grade_index(g)].0)
}

/// Whether a selection needs the picture converted again for it: its light given before the tone curve, or another paper grade.
fn own_pass(s: &Settings, r: &Region) -> bool { (r.before_curve && r.ev != 0.0) || region_grade(s, r).is_some() }

/// The grade on top of Linear + Gamma (see [`paper_gamma_of`]) for a grey result: harder or softer around the middle of the
/// picture, 2 as it is.
pub fn gamma_grade_of(s: &Settings) -> Option<f32> {
    (s.gray && paper_gamma_of(s).is_some()).then_some(s.gamma_grade)
}

/// The curves of the looks (Salgado, McCullin and Adams) as one lookup table. Each is a curve of its own; the window lets one look be on
/// at a time, but from the command line more than one can be asked for, and then they follow one another.
fn look_curve_of(s: &Settings) -> Option<Vec<f32>> {
    compose_curves(compose_curves(zones::salgado_curve(s.salgado), zones::mccullin_curve(s.mccullin)), zones::adams_curve(s.adams))
}

/// The curve of negconvert's own that stands for the paper of Linear + Gamma: its gamma, then its grade around `middle` (see
/// [`picture_middle`]).
fn gamma_paper_curve(s: &Settings, middle: f32) -> Option<Vec<f32>> {
    compose_curves(paper_gamma_of(s).and_then(gamma_curve), gamma_grade_of(s).and_then(|g| paper::grade_curve(g, middle)))
}

/// The middle of a picture as Linear + Gamma shows it before its grade: the median of its values, which the grade leaves where it
/// is. Taken from the area that is measured (without the border, nor the black film edge when that is wider), at the same places
/// whatever size is rendered, so that a preview and the full picture agree. Kept a little away from pure black and white, where a curve cannot turn round it.
fn picture_middle(cut: &Cutout, s: &Settings, conv: &Converter, shoulder: Option<&recovery::Shoulder>) -> f32 {
    let (buf, cw, ch) = (&cut.buf[..], cut.cw, cut.ch);
    let border = s.border.map(|b| (b / 100.0).clamp(0.0, 0.45)).unwrap_or(if cut.framed { 0.03 } else { 0.02 });
    let inside = |edge: f32| border.max(edge).clamp(0.0, 0.45);
    let (bx, by) = ((cw as f32 * inside(cut.film_edge.0)) as usize, (ch as f32 * inside(cut.film_edge.1)) as usize);
    let (w, h) = (cw.saturating_sub(2 * bx), ch.saturating_sub(2 * by));
    let step = (((w * h) as f64 / 100_000.0).sqrt().ceil() as usize).max(1);
    let gamma = paper_gamma_of(s).and_then(gamma_curve);
    let mut values: Vec<f32> = (by..by + h).step_by(step).flat_map(|y| (bx..bx + w).step_by(step).map(move |x| (x, y))).map(|(x, y)| {
        let px = buf[y * cw + x];
        let v = luminance(conv.convert(shoulder.map_or(px, |sh| sh.apply(px)))).clamp(0.0, 1.0);
        gamma.as_deref().map_or(v, |lut| zone_curve_at(lut, v))
    }).collect();
    if values.is_empty() { return zones::mid_grey(); }
    let half = values.len() / 2;
    let (_, middle, _) = values.select_nth_unstable_by(half, |a, b| a.total_cmp(b));
    middle.clamp(0.02, 0.98)
}

/// The black level of a conversion unless told otherwise: none (0). A level of about 14 (on the 0..255 scale) keeps the darkest tones
/// just off pure black, for a printer that shows them as one black.
pub const DEFAULT_BLACK_LEVEL: f32 = 0.0;

/// Lifts the darkest tones of a finished picture to `level` (0..255): every value v (16 bits) becomes floor + v (65535 - floor) / 65535,
/// so black lies at the floor, white stays white and the steps in between stay (a little closer).
pub fn lift_black(px: &mut [[u16; 3]], level: f32) {
    let floor = (level.clamp(0.0, 80.0) / 255.0 * 65535.0).round() as u32;
    if floor == 0 { return; }
    for p in px.iter_mut() { for c in p.iter_mut() { *c = (floor + (*c as u32 * (65535 - floor) + 32767) / 65535) as u16; } }
}

/// Converts a cut-out. With `long_edge` the result is a reduced preview (nearest-neighbour), otherwise full resolution.
/// The tone curve the settings produce, as the picture gets it: `n` points of the output for inputs 0..1, to draw it. Everything that acts
/// on the tone of the picture as a curve is in it: exposure and brightness, whites and blacks, the tone profile with contrast, darks, lights,
/// fade, glow and the soft ends, the paper gamma and grade, the zones, Zwartclip above 0 (the lift) and the black level. What
/// depends on the place in the picture (burn and dodge, haze, texture, clarity, local contrast and sharpening) cannot be in a curve. For
/// the profile "multigrade" the input is the negative, from its black (the thinnest part, or the film base when the ends are fixed: 0) to its
/// densest part (1) over `density_range` (None: a negative that suits grade 2), and Witclip and Zwartclip below 0 come in with the points
/// they cut off at, `clip_ends` (see [`Measured::clip_ends`]; None: none). For the other profiles it is the lightness of the converted
/// picture before them. `middle` is the middle of the picture that the grade of Linear + Gamma turns round (see
/// [`Positive::grade_middle`]; None: middle grey, while no picture is there).
pub fn tone_curve(s: &Settings, n: usize, density_range: Option<f32>, middle: Option<f32>, clip_ends: Option<(f32, f32)>) -> Vec<f32> {
    use lightcraft_film::color::{encode_pow_knee, srgb_decode, srgb_encode_pow};
    let Some(p) = Preset::parse(&s.preset) else { return Vec::new() };
    let mut params = p.params(&Sliders { exposure: s.exposure, brightness: s.brightness, contrast: s.contrast.clamp(-50.0, 50.0), temp: 0.0, tint: 0.0, saturation: 0.0 });
    (params.darks, params.lights, params.whites, params.blacks, params.fade, params.glow, params.soft_highs, params.soft_lows) = (digitaal::darks_of(s), s.lights, s.whites, s.blacks, s.fade, s.glow, s.soft_highs, s.soft_lows);
    if let Some(t) = tone_of(s) { params.tone = t; }
    let c = lightcraft_film::tone::Curve::new(&params);
    // after the conversion: the paper gamma and grade, contrast beyond the engine's ±50 (a curve of our own), the zones, the lift of Zwartclip
    // above 0 and the black level, in the order the conversion does them
    let after = compose_curves(compose_curves(compose_curves(gamma_paper_curve(s, middle.unwrap_or_else(zones::mid_grey)), contrast_curve(s.contrast - s.contrast.clamp(-50.0, 50.0))), look_curve_of(s)), zone_curve(&s.zones, s.zone_feather));
    let lift = recovery::ShadowLift::new(shadow_knee(s.black_clip));
    let floor = s.black_level.clamp(0.0, 80.0) / 255.0;
    let finish = |y: f32| {
        let y = after.as_deref().map_or(y, |lut| zone_curve_at(lut, y));
        let y = lift.as_ref().map_or(y, |l| l.apply([y; 3])[0]);
        floor + y.clamp(0.0, 1.0) * (1.0 - floor)
    };
    let last = (n - 1).max(1) as f32;
    if let Some(grade) = paper_grade_of(s) {
        let range = density_range.filter(|r| r.is_finite() && *r > 0.0).unwrap_or(paper::REFERENCE_RANGE);
        let (thin_clip, dense_clip) = clip_ends.filter(|_| density_range.is_some_and(|r| r > 0.0)).unwrap_or((0.0, range));
        let densities = paper::Densities { thin: 0.0, dense: range, thin_clip, dense_clip, anchor: None };
        // (a table of 1200 steps, a hundredth of a stop of exposure each: the graph is made at once, and the picture does not see the difference)
        let print = paper::Print::with_steps_soft(grade, &densities, s.white_clip, s.black_clip, &params, [1.0; 3], s.fixed_ends, 1200, s.paper_soft);
        return (0..n).map(|i| finish(print.at(range * i as f32 / last))).collect();
    }
    // the engine's profiles: exposure is a gain on the linear positive, then the white and black points, then brightness and the profile's
    // gamma as a power, and the tone curve on the encoded result
    let gain = finite_or(params.exposure, 0.0).clamp(-10.0, 10.0).exp2();
    let white_gain = (finite_or(params.whites, 0.0).clamp(-50.0, 50.0) / 100.0).exp2();
    let black_point = finite_or(params.blacks, 0.0).clamp(-50.0, 50.0) / 100.0 * 0.2;
    let power = (-finite_or(params.brightness, 0.0).clamp(-50.0, 50.0) / 50.0).exp2() * params.tone.gamma();
    let knee = encode_pow_knee(power);
    let points = |v: f32| {
        let mut x = v * white_gain;
        if black_point > 0.0 { x = black_point + x * (1.0 - black_point); } else if black_point < 0.0 { x = (x + black_point) / (1.0 + black_point); }
        x.clamp(0.0, 1.0)
    };
    (0..n).map(|i| finish(c.apply(srgb_encode_pow(points(srgb_decode(i as f32 / last) * gain), power, knee)))).collect()
}

fn finite_or(v: f32, default: f32) -> f32 { if v.is_finite() { v } else { default } }

pub fn render(cut: &Cutout, s: &Settings, long_edge: Option<usize>) -> Result<Positive, String> {
    render_with(cut, s, long_edge, &measure_cut(cut, s)?, false)
}

fn geom_key(g: Option<Crop>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    match g { Some(g) => (1u8, g.cx.to_bits(), g.cy.to_bits(), g.cw.to_bits(), g.ch.to_bits(), g.theta.to_bits()).hash(&mut h), None => 0u8.hash(&mut h) }
    h.finish()
}

/// Where a pixel of the result lies in the cut-out, in 0..1 (the same walk as in [`render_with`]).
fn result_to_cut_uv(ox: usize, oy: usize, ow: usize, sw: usize, sh: usize, st: usize, rot: usize, flip: bool, cw: usize, ch: usize) -> (f32, f32) {
    let fx = if flip { ow - 1 - ox } else { ox };
    let (sx, sy) = match rot % 4 { 1 => (oy, sh - 1 - fx), 2 => (sw - 1 - fx, sh - 1 - oy), 3 => (sw - 1 - oy, fx), _ => (fx, oy) };
    (((sx * st + st / 2) as f32) / cw as f32, ((sy * st + st / 2) as f32) / ch as f32)
}

/// A selection as a small picture in the orientation of the result (0..255 per pixel), to show it over the preview.
pub struct Overlay { pub region: usize, pub w: usize, pub h: usize, pub a: Vec<u8> }

/// The selections that enclose something, as small pictures for the preview of `ow` x `oh` pixels (`st` = step of the
/// preview in cut-out pixels).
pub fn mask_overlays(cut: &Cutout, s: &Settings, ow: usize, oh: usize, st: usize) -> Vec<Overlay> {
    let (cw, ch) = (cut.cw, cut.ch);
    let (sw, sh) = ((cw / st).max(1), (ch / st).max(1));
    let area = geom_key(cut.geom);
    let to_cut = |x: f32, y: f32| match cut.geom { Some(g) => scan_to_cutout(&g, x, y), None => (x, y) };
    let k = ow.max(oh).div_ceil(400).max(1);
    let (gw, gh) = ((ow / k).max(1), (oh / k).max(1));
    s.dodge.iter().enumerate().filter(|(_, r)| r.has_shape()).filter_map(|(i, r)| {
        let mask = dodge::mask_for(r, cw, ch, area, &to_cut);
        if mask.is_empty() { return None; }
        let mut a = Vec::with_capacity(gw * gh);
        for gy in 0..gh { for gx in 0..gw {
            let (ox, oy) = ((gx * k + k / 2).min(ow - 1), (gy * k + k / 2).min(oh - 1));
            let (u, v) = result_to_cut_uv(ox, oy, ow, sw, sh, st, s.rot, s.flip, cw, ch);
            let m = mask.sample(u, v);
            let m = if r.invert { 1.0 - m } else { m };
            a.push((m * 255.0 + 0.5) as u8);
        } }
        Some(Overlay { region: i, w: gw, h: gh, a })
    }).collect()
}

/// A piece of the picture at full size (one pixel of the cut-out is one pixel of the piece), as the window's loupe shows it.
pub struct Loupe {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u16; 3]>,
    pub gray: bool,
    /// The middle of the piece in the cut-out, as it was used (the piece is moved to lie inside the picture).
    pub at: (f32, f32),
}

/// What a loupe leaves out, because it depends on the picture as a whole and a piece of it cannot know: Dehaze (the airlight is that of the
/// whole picture), the burning-in of the Adams look (it goes by the place in the picture) and burn & dodge (its masks are drawn on the picture).
pub fn loupe_settings(s: &Settings) -> Settings { Settings { haze: 0.0, adams: 0.0, dodge: Vec::new(), ..s.clone() } }

/// The pixels round a piece that its effects look at: three times the largest radius of the filters that are on (sharpening up to 5 pixels,
/// texture, clarity and local contrast as a share of the long side), at least 24 and at most 480.
fn loupe_margin(s: &Settings, long: usize) -> usize {
    let long = long as f32;
    let mut sigma = if s.sharpen > 0.0 { s.sharpen_radius.clamp(0.3, 5.0) } else { 0.0 };
    if s.texture != 0.0 { sigma = sigma.max((0.0018 * long).max(0.6)); }
    if s.clarity != 0.0 { sigma = sigma.max((0.012 * long).max(1.0)); }
    if s.local_contrast != 0.0 { sigma = sigma.max((s.local_radius.clamp(0.1, 10.0) / 100.0 * long).max(2.0)); }
    ((3.0 * sigma).ceil() as usize).clamp(24, 480)
}

/// A piece of `size` (width, height as the result shows it) of the converted picture at full size, round the cut-out position `at`:
/// the filters of Light and tone and Detail (texture, clarity, local contrast, sharpening) on real pixels, which the reduced
/// preview cannot show (it leaves sharpening out below 0.4 pixel). Only the piece and the margin its filters need is converted, so it is
/// fast; what it leaves out is in [`loupe_settings`]. `middle` is the grade's middle of the whole picture (`Positive::grade_middle`).
pub fn render_loupe(cut: &Cutout, s: &Settings, measured: &Measured, middle: Option<f32>, at: (f32, f32), size: (usize, usize)) -> Result<Loupe, String> {
    let (cw, ch) = (cut.cw, cut.ch);
    let odd = s.rot % 2 == 1;
    let (wcw, wch) = if odd { (size.1, size.0) } else { size };
    let (wcw, wch) = (wcw.clamp(1, cw), wch.clamp(1, ch));
    let x0 = ((at.0 - wcw as f32 / 2.0).round().max(0.0) as usize).min(cw - wcw);
    let y0 = ((at.1 - wch as f32 / 2.0).round().max(0.0) as usize).min(ch - wch);
    let long = cw.max(ch);
    let ls = loupe_settings(s);
    let m = loupe_margin(&ls, long);
    let (rx0, ry0) = (x0.saturating_sub(m), y0.saturating_sub(m));
    let (rx1, ry1) = ((x0 + wcw + m).min(cw), (y0 + wch + m).min(ch));
    let (rw, rh) = (rx1 - rx0, ry1 - ry0);
    let mut buf: Vec<[f32; 3]> = Vec::with_capacity(rw * rh);
    for y in ry0..ry1 { buf.extend_from_slice(&cut.buf[y * cw + rx0..y * cw + rx1]); }
    let sub = Cutout { buf: Cow::Owned(buf), cw: rw, ch: rh, base: cut.base, framed: cut.framed, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
    let (pos, _) = render_round(&sub, &ls, None, measured, true, false, middle, Some(long))?;
    // the piece inside the result (turned and mirrored as the settings say): the two corners of the window, found in it
    let (ax, ay) = cutout_to_preview((x0 - rx0) as f32, (y0 - ry0) as f32, pos.w, pos.h, 1, rw, rh, s.rot, s.flip);
    let (bx, by) = cutout_to_preview((x0 - rx0 + wcw) as f32, (y0 - ry0 + wch) as f32, pos.w, pos.h, 1, rw, rh, s.rot, s.flip);
    let (px0, py0) = (ax.min(bx).round() as usize, ay.min(by).round() as usize);
    let (w, h) = if odd { (wch, wcw) } else { (wcw, wch) };
    if px0 + w > pos.w || py0 + h > pos.h { return Err(tr!("het vergrootglas ligt buiten het beeld", "the loupe lies outside the picture").into()); }
    let mut px = Vec::with_capacity(w * h);
    for y in py0..py0 + h { px.extend_from_slice(&pos.px[y * pos.w + px0..y * pos.w + px0 + w]); }
    Ok(Loupe { w, h, px, gray: pos.gray, at: (x0 as f32 + wcw as f32 / 2.0, y0 as f32 + wch as f32 / 2.0) })
}

/// [`render`] with a measurement made earlier. With `quick` the film-tool's lookup tables replace the exact maths
/// (several times faster, tiny differences: for previews, not for the PSD).
pub fn render_with(cut: &Cutout, s: &Settings, long_edge: Option<usize>, measured: &Measured, quick: bool) -> Result<Positive, String> {
    render_full(cut, s, long_edge, measured, quick, false).map(|(p, _)| p)
}

/// How a converted picture is laid out: which cut-out pixel every pixel of the result comes from.
struct PassGeometry<'a> { paper: Option<&'a paper::Print>, buf: &'a [[f32; 3]], cw: usize, st: usize, sw: usize, sh: usize, ow: usize, oh: usize, rot: usize, flip: bool, gray: bool, quick: bool, shoulder: Option<&'a recovery::Shoulder>, lift: Option<&'a recovery::ShadowLift> }

/// The whole picture converted once more with `conv` (as the main pass does, without its clipping marks): what a selection
/// that gets its light before the tone curve is made from.
fn convert_pass(g: &PassGeometry, conv: &Converter, tables: &lightcraft_film::Tables, zone_lut: Option<&[f32]>, wanted: &(dyn Fn(usize, usize) -> bool + Sync)) -> Vec<[u16; 3]> {
    let mut out = vec![[0u16; 3]; g.ow * g.oh];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let rows = g.oh.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in out.chunks_mut(rows * g.ow).enumerate() {
            sc.spawn(move || for (i, o) in chunk.iter_mut().enumerate() {
                let idx = ci * rows * g.ow + i;
                let (ox, oy) = (idx % g.ow, idx / g.ow);
                // only where the selection takes its pixels from here (nothing is read from the rest)
                if !wanted(ox, oy) { continue; }
                let fx = if g.flip { g.ow - 1 - ox } else { ox };
                let (sx, sy) = match g.rot { 1 => (oy, g.sh - 1 - fx), 2 => (g.sw - 1 - fx, g.sh - 1 - oy), 3 => (g.sw - 1 - oy, fx), _ => (fx, oy) };
                let px = g.buf[sy * g.st * g.cw + sx * g.st];
                let px = g.shoulder.map_or(px, |sh| sh.apply(px));
                let c = match g.paper {
                    Some(print) => [print.value(px).0; 3],
                    None => if g.quick { conv.convert_with(tables, px) } else { conv.convert(px) },
                };
                let c = if g.gray { let y = luminance(c); [y, y, y] } else { c };
                let c = match zone_lut {
                    None => c,
                    Some(lut) if g.gray => { let y = zone_curve_at(lut, c[0]); [y, y, y] }
                    Some(lut) => { let y = luminance(c); if y > 1e-5 { let k = zone_curve_at(lut, y) / y; [c[0] * k, c[1] * k, c[2] * k] } else { c } }
                };
                let c = g.lift.map_or(c, |l| l.apply(c));
                *o = [(c[0].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16, (c[1].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16, (c[2].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16];
            });
        }
    });
    out
}

/// How much lighter or darker burn and dodge must make a pixel (a share of full scale, in its lightest or darkest channel) before the
/// clipping mark that the conversion put on it goes: a tenth of a stop is more than this, so any burn that shows takes the warning away.
const CLIP_RELEASE: f32 = 0.02;

/// The clipping marks of the conversion (bits as in `Positive::clip`) after burn and dodge: `before` and `after` are the picture
/// on either side of it. Burn and dodge only takes marks away, it never adds any (the marks say what the conversion cut off; what a
/// burn makes black shows in the picture itself, see the Beeld indicator). A highlight cut off at white goes when the lightest
/// channel of the pixel is burnt down, a shadow cut off at black when its darkest channel is dodged up, "ends in zone 0" when
/// the pixel was in zone 0 and has left it, and "ends in zone X" when the pixel was in zone X and has left it. Pixels that burn and
/// dodge did not touch keep their marks.
fn rework_clip_marks(flags: &mut [u8], before: &[[u16; 3]], after: &[[u16; 3]]) {
    let (step, zone0_top, zone10_bottom) = (CLIP_RELEASE * 65535.0, zones::zone0_max(), zones::zone10_min());
    let top = |p: &[u16; 3]| p[0].max(p[1]).max(p[2]) as f32;
    let bottom = |p: &[u16; 3]| p[0].min(p[1]).min(p[2]) as f32;
    let in_zone0 = |p: &[u16; 3]| p.iter().all(|v| (*v >> 8) as u8 <= zone0_top);
    let in_zone10 = |p: &[u16; 3]| p.iter().all(|v| (*v >> 8) as u8 >= zone10_bottom);
    for ((f, b), a) in flags.iter_mut().zip(before).zip(after) {
        if *f == 0 { continue; }
        if top(a) - top(b) <= -step { *f &= !1; }
        if bottom(a) - bottom(b) >= step { *f &= !2; }
        if *f & 4 != 0 && in_zone0(b) && !in_zone0(a) { *f &= !4; }
        if *f & 16 != 0 && in_zone10(b) && !in_zone10(a) { *f &= !16; }
    }
}

/// The picture before burn and dodge, and one layer (with its mask) per selection: what a layered file is made of.
pub struct DodgeExport { pub base: Vec<[u16; 3]>, pub layers: Vec<(String, dodge::Stage)> }

/// [`render_with`], and with `want_layers` also what it takes to write burn and dodge as layers.
pub fn render_full(cut: &Cutout, s: &Settings, long_edge: Option<usize>, measured: &Measured, quick: bool, want_layers: bool) -> Result<(Positive, Option<DodgeExport>), String> {
    render_round(cut, s, long_edge, measured, quick, want_layers, None, None)
}

/// [`render_full`], with the grade of Linear + Gamma turned round `middle` instead of the middle of this cut-out: for a second
/// picture that must match a first one wherever the two negatives are the same (the one without retouch, under the retouch layer).
/// `long_ref`: the long side, in pixels of this result, of the whole picture it is a piece of (a loupe); None when it is the whole picture.
fn render_round(cut: &Cutout, s: &Settings, long_edge: Option<usize>, measured: &Measured, quick: bool, want_layers: bool, middle: Option<f32>, long_ref: Option<usize>) -> Result<(Positive, Option<DodgeExport>), String> {
    let t0 = std::time::Instant::now();
    let (buf, cw, ch) = (&cut.buf[..], cut.cw, cut.ch);
    let p = Preset::parse(&s.preset).ok_or_else(|| trf!("onbekende preset '{}'", "unknown preset '{}'", s.preset))?;
    let m = measured.0;
    let t_measured = t0.elapsed();
    let analysis = m.analysis(s.film_base.or(cut.base)).ok_or(tr!("geen bruikbaar bereik tussen zwart en wit in deze scan", "no usable range between black and white in this scan"))?;
    let mut params = p.params(&Sliders { exposure: s.exposure, brightness: s.brightness, contrast: s.contrast.clamp(-50.0, 50.0), temp: s.temp, tint: s.tint, saturation: s.saturation });
    params.darks = digitaal::darks_of(s);
    params.lights = s.lights;
    params.whites = s.whites;
    params.blacks = s.blacks;
    params.fade = s.fade;
    params.glow = s.glow;
    params.soft_highs = s.soft_highs;
    params.soft_lows = s.soft_lows;
    if let Some(t) = tone_of(s) { params.tone = t; }
    if let Some(l) = s.look.as_deref().and_then(Look::parse) { params.look = l; }
    if let Some(w) = WbPreset::parse(&s.wb) { params.wb = w; }
    if let Some(p) = s.presat { params.presat = p.clamp(1.0, 5.0); }
    // the preset's own toning stays; the user's balance comes on top
    (params.mids_red, params.mids_green, params.mids_blue) = (s.mids[0], s.mids[1], s.mids[2]);
    params.highs_red += s.highs[0]; params.highs_green += s.highs[1]; params.highs_blue += s.highs[2]; params.highs_range = s.highs_range;
    params.lows_red += s.lows[0]; params.lows_green += s.lows[1]; params.lows_blue += s.lows[2]; params.lows_range = s.lows_range;
    // Auto-Neutral: colour output only (a grey result is the luminance, and keeps its tones as before)
    if !s.gray && s.auto_neutral { params.balance = m.balance; }
    let conv = Converter::new(&analysis, &params, Encoding::Linear, None);
    // Witclip above 0: the lightest tones bent down before the conversion, instead of cut off at white. Zwartclip above 0: the darkest
    // tones of what the conversion makes lifted a little
    let knee_hi = highlight_knee_stops(s.white_clip);
    // Multigrade: the negative printed on paper, in place of the engine's levels and curve; its other settings act on the print
    // (the paper has its own shoulder for Witclip above 0, so the engine's is left out there)
    let paper_print_on = |g: f32, p: &lightcraft_film::Params| paper::Print::new_soft(g, &measured.1, s.white_clip, s.black_clip, p, analysis.base, measured.3, s.paper_soft);
    let paper_print = |p: &lightcraft_film::Params| paper_grade_of(s).map(|g| paper_print_on(g, p));
    let printed = paper_print(&params);
    let shoulder = if printed.is_some() { None } else { recovery::Shoulder::new(&analysis, &params, knee_hi) };
    let lift = recovery::ShadowLift::new(shadow_knee(s.black_clip));
    let lift_ref = lift.as_ref();
    let mut tables = Box::new(lightcraft_film::Tables::default());
    if quick { conv.tables(&mut tables); }
    // the middle of the picture, for the grade of Linear + Gamma (grade 2 changes nothing and needs none)
    let grade_middle = gamma_grade_of(s).filter(|g| paper::grade_curve(*g, 0.5).is_some()).map(|_| middle.unwrap_or_else(|| picture_middle(cut, s, &conv, shoulder.as_ref())));
    // the zones made lighter or darker: part of the global corrections
    // the gamma and grade of the paper (Linear + Gamma), contrast beyond the engine's ±50, then the zones moved: one lookup table on
    // the converted lightness
    let zone_lut = compose_curves(compose_curves(compose_curves(gamma_paper_curve(s, grade_middle.unwrap_or_else(zones::mid_grey)), contrast_curve(s.contrast - s.contrast.clamp(-50.0, 50.0))), look_curve_of(s)), zone_curve(&s.zones, s.zone_feather));
    let st = long_edge.map(|l| cw.max(ch).div_ceil(l.max(1)).max(1)).unwrap_or(1);
    let (sw, sh) = (cw / st, ch / st);
    let (ow, oh) = if s.rot % 2 == 1 { (sh, sw) } else { (sw, sh) };
    let (rot, flip, gray) = (s.rot % 4, s.flip, s.gray);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let mut out = vec![[0u16; 3]; ow * oh];
    // where the conversion itself clips (previews): a pixel whose exposure lies at or beyond the white or the black point
    let mut conv_clip = vec![0u8; if quick { ow * oh } else { 0 }];
    let rows = oh.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        let mut clip_chunks = if quick { conv_clip.chunks_mut(rows * ow).map(Some).collect::<Vec<_>>() } else { Vec::new() }.into_iter();
        for (ci, chunk) in out.chunks_mut(rows * ow).enumerate() {
            let (conv, tables, zone_lut_ref, an, shoulder, lift) = (&conv, &*tables, zone_lut.as_deref(), &analysis, shoulder.as_ref(), lift_ref);
            let (zone0_top, zone10_bottom) = (zones::zone0_max(), zones::zone10_min());
            let printed = printed.as_ref();
            let mut clip_chunk: Option<&mut [u8]> = clip_chunks.next().flatten();
            sc.spawn(move || for (i, o) in chunk.iter_mut().enumerate() {
                let idx = ci * rows * ow + i;
                let (ox, oy) = (idx % ow, idx / ow);
                let fx = if flip { ow - 1 - ox } else { ox };
                let (sx, sy) = match rot { 1 => (oy, sh - 1 - fx), 2 => (sw - 1 - fx, sh - 1 - oy), 3 => (sw - 1 - oy, fx), _ => (fx, oy) };
                let px = buf[sy * st * cw + sx * st];
                let px = shoulder.map_or(px, |sh| sh.apply(px));
                let mut f = 0u8;
                let c = if let Some(print) = printed {
                    let (v, marks) = print.value(px);
                    if clip_chunk.is_some() { f |= marks; }
                    [v; 3]
                } else {
                    if clip_chunk.is_some() {
                        for ch in 0..3 {
                            let e = lightcraft_film::film::exposure(px[ch], an.base[ch]);
                            if e >= an.white[ch] { f |= 1; }
                            // unexposed film (at the film base, exposure 1) is black without losing anything: not clipping
                            if e > 1.0001 && e <= an.black[ch] { f |= 2; }
                        }
                    }
                    if quick { conv.convert_with(tables, px) } else { conv.convert(px) }
                };
                let c = if gray { let y = luminance(c); [y, y, y] } else { c };
                let c = match zone_lut_ref {
                    None => c,
                    Some(lut) if gray => { let y = zone_curve_at(lut, c[0]); [y, y, y] }
                    Some(lut) => { let y = luminance(c); if y > 1e-5 { let k = zone_curve_at(lut, y) / y; [c[0] * k, c[1] * k, c[2] * k] } else { c } }
                };
                // Zwartclip above 0: the darkest tones of the result a little lighter; what that lifted well clear of black is marked as
                // such (bit 3): it is no warning any more, but the measurement still sees what was cut off
                let lifted = lift.map_or(c, |l| l.apply(c));
                if lift.is_some() && clip_chunk.is_some() && (0..3).map(|k| lifted[k] - c[k]).fold(0.0f32, f32::max) >= CLIP_RELEASE { f |= 8; }
                let c = lifted;
                *o = [(c[0].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16, (c[1].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16, (c[2].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16];
                // what ends in zone 0 (every channel of the 8-bit result up to the top of zone 0) is black without detail: clipped, too
                if let Some(cc) = clip_chunk.as_deref_mut() {
                    if o.iter().all(|v| (*v >> 8) as u8 <= zone0_top) { f |= 4; }
                    // and what ends in zone X (every channel from the bottom of zone X) is white without detail: clipped, too
                    if o.iter().all(|v| (*v >> 8) as u8 >= zone10_bottom) { f |= 16; }
                    cc[i] = f;
                }
            });
        }
    });
    let t_converted = t0.elapsed();
    // haze, texture and clarity, then local contrast and sharpening: on the finished picture, before burn and dodge (so the layers of a layered file are made
    // from the same picture). A selection that gets its light before the tone curve is converted once more below: it gets them too,
    // and for that the picture as it was is kept.
    let detail_on = detail::is_on(s) || effects::is_on(s);
    let plain = (detail_on && s.dodge.iter().any(|r| r.on && own_pass(s, r))).then(|| out.clone());
    // the black film edge the cut-out holds is no picture: the effects' planes must not measure it (in pixels of this result)
    let fe = cut.film_edge_for(s.rot);
    let edge = ((ow as f32 * fe.0) as usize, (oh as f32 * fe.1) as usize);
    let long = long_ref.unwrap_or(ow.max(oh));
    if detail_on { effects::apply_long(&mut out, ow, oh, gray, edge, s, long); detail::apply_long(&mut out, ow, oh, st, gray, s, long); }
    let t_effects = t0.elapsed();
    // burn and dodge comes last, on the finished picture: after every global correction
    let (mut t_layers, mut t_dodged) = (t_effects, t_effects);
    let mut export = None;
    let mut clip_plain = Vec::new();
    {
        let area = geom_key(cut.geom);
        let to_cut = |x: f32, y: f32| match cut.geom { Some(g) => scan_to_cutout(&g, x, y), None => (x, y) };
        let mut names = Vec::new();
        let layers: Vec<dodge::Layer> = s.dodge.iter().enumerate().filter(|(_, r)| r.on && (r.ev != 0.0 || r.contrast != 0.0 || region_grade(s, r).is_some() || r.zones.iter().any(|z| *z != 0.0)) && r.has_shape()).filter_map(|(i, r)| {
            let mask = dodge::mask_for(r, cw, ch, area, &to_cut);
            if mask.is_empty() { return None; }
            let label = if r.name.trim().is_empty() { trf!("Selectie {}", "Selection {}", i + 1) } else { r.name.trim().to_string() };
            let mut what = Vec::new();
            if r.zones.iter().any(|z| *z != 0.0) { what.push("zones".to_string()); }
            if r.ev != 0.0 { what.push(format!("{:+.1} stop", r.ev)); }
            if let Some(g) = region_grade(s, r) { what.push(format!("{} {}", tr!("gradatie", "grade"), paper::grade_name(g))); }
            if r.contrast != 0.0 { what.push(format!("contrast {:+.0}", r.contrast)); }
            names.push(format!("Burn & Dodge: {label} ({})", what.join(", ")));
            // the light before the tone curve: the whole picture converted again with the exposure moved by the selection's stops
            let alt = own_pass(s, r).then(|| {
                let mut moved = params;
                if r.before_curve { moved.exposure = (moved.exposure + r.ev).clamp(-10.0, 10.0); }
                let conv = Converter::new(&analysis, &moved, Encoding::Linear, None);
                let mut t = Box::new(lightcraft_film::Tables::default());
                if quick { conv.tables(&mut t); }
                let wanted = |ox: usize, oy: usize| { let (u, v) = result_to_cut_uv(ox, oy, ow, sw, sh, st, rot, flip, cw, ch); let m = mask.sample(u, v); (if r.invert { 1.0 - m } else { m }) > 0.003 };
                // the shoulder follows the moved exposure: the light is moved before the conversion clips
                let moved_print = region_grade(s, r).map(|g| paper_print_on(g, &moved)).or_else(|| paper_print(&moved));
                let shoulder = if moved_print.is_some() { None } else { recovery::Shoulder::new(&analysis, &moved, knee_hi) };
                let mut alt = convert_pass(&PassGeometry { paper: moved_print.as_ref(), buf, cw, st, sw, sh, ow, oh, rot, flip, gray, quick, shoulder: shoulder.as_ref(), lift: lift_ref }, &conv, &t, zone_lut.as_deref(), &wanted);
                if let Some(plain) = plain.as_deref() {
                    // nothing was converted outside the selection: the picture itself is taken there, so the filters have real
                    // surroundings at the selection's edge
                    for (i, p) in alt.iter_mut().enumerate() { if !wanted(i % ow, i / ow) { *p = plain[i]; } }
                    effects::apply_long(&mut alt, ow, oh, gray, edge, s, long);
                    detail::apply_long(&mut alt, ow, oh, st, gray, s, long);
                }
                alt
            });
            Some(dodge::Layer { mask, invert: r.invert, ev: if alt.is_some() && r.before_curve { 0.0 } else { r.ev }, contrast: r.contrast, zones: zone_curve(&r.zones, r.zone_feather), alt })
        }).collect();
        t_layers = t0.elapsed();
        if !layers.is_empty() {
            let (rot, flip) = (s.rot % 4, s.flip);
            let base = want_layers.then(|| out.clone());
            // the clipping marks of a preview follow burn and dodge: what it burns down or dodges up is no longer a warning
            let marked = (!conv_clip.is_empty()).then(|| out.clone());
            let stages = dodge::apply(&mut out, ow, oh, &layers, &|ox, oy| result_to_cut_uv(ox, oy, ow, sw, sh, st, rot, flip, cw, ch), want_layers);
            if let Some(before) = marked.as_deref() { clip_plain = conv_clip.clone(); rework_clip_marks(&mut conv_clip, before, &out); }
            t_dodged = t0.elapsed();
            if let Some(base) = base {
                let layers: Vec<(String, dodge::Stage)> = names.into_iter().zip(stages).filter_map(|(n, s)| s.map(|s| (n, s))).collect();
                if !layers.is_empty() { export = Some(DodgeExport { base, layers }); }
            }
        }
    }
    // last of all, for the printer: the darkest tones lifted off pure black, in the picture and in every layer alike (a linear change,
    // so the layers still add up to the picture)
    lift_black(&mut out, s.black_level);
    if let Some(e) = export.as_mut() {
        lift_black(&mut e.base, s.black_level);
        for (_, st) in e.layers.iter_mut() { lift_black(&mut st.pixels, s.black_level); }
    }
    if std::env::var("NEGTIME").is_ok() { eprintln!("render {ow}x{oh}: meten {:.0} ms, omzetten tot {:.0} ms, effecten tot {:.0} ms, selecties+maskers tot {:.0} ms, burn & dodge tot {:.0} ms, totaal {:.0} ms", t_measured.as_secs_f32() * 1000.0, t_converted.as_secs_f32() * 1000.0, t_effects.as_secs_f32() * 1000.0, t_layers.as_secs_f32() * 1000.0, t_dodged.as_secs_f32() * 1000.0, t0.elapsed().as_secs_f32() * 1000.0); }
    Ok((Positive { w: ow, h: oh, px: out, gray, step: st, clip: conv_clip, clip_plain, grade_middle }, export))
}

/// Writes the finished picture as a linear DNG, the kind LightCraft calls a rendered DNG: 16-bit float RGB (`LinearRaw`), the colour
/// tags of sRGB (`ColorMatrix1`, `ForwardMatrix1`), a neutral white and an identity tone curve, so that a raw converter does not put
/// its own curve on the finished edit. The 16-bit result is read as display values everywhere in negconvert (the zones, the preview,
/// the TIFF), so it is decoded with the sRGB curve to linear light first. A grey picture is three equal channels. The scanning camera
/// and lens are left out of what the file says about itself: the lens is already corrected, and a converter must not do it again.
pub fn write_dng(p: &Positive, meta: &lightcraft_meta::Metadata, path: &Path) -> Result<(), String> {
    use lightcraft_film::color::srgb_decode;
    let table: Vec<f32> = (0..=65535u32).map(|v| srgb_decode(v as f32 / 65535.0)).collect();
    let mut rgb: Vec<f32> = Vec::with_capacity(p.px.len() * 3);
    for c in &p.px {
        if p.gray { let v = table[c[0] as usize]; rgb.extend_from_slice(&[v, v, v]); } else { rgb.extend_from_slice(&[table[c[0] as usize], table[c[1] as usize], table[c[2] as usize]]); }
    }
    let kept = lightcraft_meta::Metadata {
        capture_time: meta.capture_time.clone(),
        artist: meta.artist.clone(),
        copyright: meta.copyright.clone(),
        copyright_marked: meta.copyright_marked,
        usage_terms: meta.usage_terms.clone(),
        copyright_url: meta.copyright_url.clone(),
        title: meta.title.clone(),
        caption: meta.caption.clone(),
        keywords: meta.keywords.clone(),
        software: Some("BWConvert".into()),
        ..Default::default()
    };
    let bytes = lightcraft_raw::write_rendered_dng(p.w, p.h, &rgb, &lightcraft_color::SRGB, &kept, None).map_err(|e| trf!("DNG maken mislukt: {e}", "making the DNG failed: {e}"))?;
    drop(rgb);
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| trf!("map maken mislukt: {e}", "making the folder failed: {e}"))?; }
    // written next to its place first: an interrupted write never leaves half a file under the real name
    let tmp = path.with_extension("dng.deel");
    let written = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, path));
    // a failed write (disk full) or rename leaves no half file behind
    if written.is_err() { let _ = std::fs::remove_file(&tmp); }
    written.map_err(|e| trf!("schrijven mislukt: {e}", "writing failed: {e}"))
}

/// Writes a 16-bit PSD (grey or RGB, uncompressed).
pub fn write_psd(p: &Positive, path: &Path) -> Result<(), String> {
    let planes = if p.gray { 1 } else { 3 };
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| trf!("map maken mislukt: {e}", "making the folder failed: {e}"))?; }
    let f = std::fs::File::create(path).map_err(|e| trf!("schrijven mislukt: {e}", "writing failed: {e}"))?;
    let mut f = std::io::BufWriter::with_capacity(1 << 20, f);
    let mut head = Vec::new();
    head.extend_from_slice(b"8BPS\0\x01\0\0\0\0\0\0");
    head.extend_from_slice(&(planes as u16).to_be_bytes());
    head.extend_from_slice(&(p.h as u32).to_be_bytes()); head.extend_from_slice(&(p.w as u32).to_be_bytes());
    head.extend_from_slice(&16u16.to_be_bytes());
    head.extend_from_slice(&(if p.gray { 1u16 } else { 3u16 }).to_be_bytes());
    // no colour mode data; one image resource, the colour profile (1039); no layers; the pixels uncompressed
    let profile = icc::srgb(p.gray);
    let mut resources = b"8BIM".to_vec();
    resources.extend_from_slice(&1039u16.to_be_bytes());
    resources.extend_from_slice(&[0, 0]);
    resources.extend_from_slice(&(profile.len() as u32).to_be_bytes());
    resources.extend_from_slice(&profile);
    if resources.len() % 2 == 1 { resources.push(0); }
    head.extend_from_slice(&0u32.to_be_bytes());
    head.extend_from_slice(&(resources.len() as u32).to_be_bytes());
    head.extend_from_slice(&resources);
    head.extend_from_slice(&0u32.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes());
    f.write_all(&head).and_then(|_| {
        for k in 0..planes { for px in &p.px { f.write_all(&px[k].to_be_bytes())?; } }
        f.flush()
    }).map_err(|e| trf!("schrijven mislukt: {e}", "writing failed: {e}"))
}

/// How a TIFF is compressed (all three lose nothing).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TiffPacking {
    /// ZIP (Adobe Deflate): the smallest.
    #[default]
    Zip,
    /// LZW: older, read by many programs, but on grainy 16-bit pictures bigger than no compression.
    Lzw,
    /// None: the biggest, read by every program.
    Geen,
}

impl TiffPacking {
    pub fn label(self) -> &'static str { match self { TiffPacking::Zip => "ZIP", TiffPacking::Lzw => "LZW", TiffPacking::Geen => tr!("geen", "none") } }
}

/// Writes a flat 16-bit TIFF of the finished picture (what the PSD shows with all its layers on): RGB (for black and white
/// three equal channels, or one grey channel when `as_gray`), compressed as `packing` says, with the sRGB profile (a grey one for one channel) and no resolution.
pub fn write_tiff(p: &Positive, path: &Path, packing: TiffPacking, as_gray: bool) -> Result<(), String> {
    use lightcraft_codecs::{EncodeImage, EncodeMeta, Samples, TiffCompression, encode_tiff};
    // a grey picture is one channel only when asked for; else the same value three times (RGB)
    let one = p.gray && as_gray;
    // ZIP (the usual one) is made with the strips compressed on all cores; the library writes them one after the other. A picture too big
    // for a classic TIFF, and the other two kinds of packing, go the library's way.
    if packing == TiffPacking::Zip {
        let row = |y: usize, out: &mut Vec<u16>| {
            let r = &p.px[y * p.w..(y + 1) * p.w];
            if one { out.extend(r.iter().map(|c| c[0])); } else if p.gray { for c in r { out.extend_from_slice(&[c[0]; 3]); } } else { for c in r { out.extend_from_slice(c); } }
        };
        if p.px.len() >= p.w * p.h {
            let profile = icc::srgb(one);
            let flat = tiffpar::Flat { w: p.w, h: p.h, channels: if one { 1 } else { 3 }, row: &row, icc: &profile };
            if tiffpar::write_zip(path, &flat, tiffpar::STRIP_BYTES).map_err(|e| trf!("TIFF maken mislukt: {e}", "making the TIFF failed: {e}"))? { return Ok(()); }
        }
    }
    let samples: Vec<u16> = if one { p.px.iter().map(|c| c[0]).collect() } else if p.gray { p.px.iter().flat_map(|c| [c[0]; 3]).collect() } else { p.px.iter().flat_map(|c| *c).collect() };
    let img = EncodeImage::new(p.w as u32, p.h as u32, if one { 1 } else { 3 }, Samples::U16(&samples));
    let compression = match packing { TiffPacking::Zip => TiffCompression::Deflate, TiffPacking::Lzw => TiffCompression::Lzw, TiffPacking::Geen => TiffCompression::None };
    let profile = icc::srgb(one);
    let bytes = encode_tiff(&img, compression, &EncodeMeta { icc: Some(&profile), ..EncodeMeta::default() }).map_err(|e| trf!("TIFF maken mislukt: {e}", "making the TIFF failed: {e}"))?;
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| trf!("map maken mislukt: {e}", "making the folder failed: {e}"))?; }
    std::fs::write(path, bytes).map_err(|e| trf!("schrijven mislukt: {e}", "writing failed: {e}"))
}

/// Writes the finished picture as an 8-bit JPEG at `quality` per cent (1..=100): one grey channel for black and white, else RGB.
/// The values are display values on the sRGB curve, and the file carries the profile that says so (a grey one for one channel), like the PSD and the TIFF.
pub fn write_jpg(p: &Positive, path: &Path, quality: u8) -> Result<(), String> {
    // 16 bit to 8 bit, to the nearest
    let to8 = |v: u16| ((v as u32 * 255 + 32767) / 65535) as u8;
    let (samples, colour): (Vec<u8>, _) = if p.gray { (p.px.iter().map(|c| to8(c[0])).collect(), jpeg_encoder::ColorType::Luma) } else { (p.px.iter().flat_map(|c| c.map(to8)).collect(), jpeg_encoder::ColorType::Rgb) };
    let (Ok(w), Ok(h)) = (u16::try_from(p.w), u16::try_from(p.h)) else { return Err(trf!("JPG maken mislukt: een JPEG kan niet groter zijn dan 65535 pixels ({}x{})", "making the JPG failed: a JPEG cannot be larger than 65535 pixels ({}x{})", p.w, p.h)) };
    let mut bytes = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut bytes, quality.clamp(1, 100));
    encoder.set_optimized_huffman_tables(true);
    encoder.add_icc_profile(&icc::srgb(p.gray)).map_err(|e| trf!("JPG maken mislukt: {e}", "making the JPG failed: {e}"))?;
    encoder.encode(&samples, w, h, colour).map_err(|e| trf!("JPG maken mislukt: {e}", "making the JPG failed: {e}"))?;
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| trf!("map maken mislukt: {e}", "making the folder failed: {e}"))?; }
    // written next to its place first: an interrupted write never leaves half a file under the real name
    let tmp = path.with_extension("jpg.deel");
    let written = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, path));
    if written.is_err() { let _ = std::fs::remove_file(&tmp); }
    written.map_err(|e| trf!("schrijven mislukt: {e}", "writing failed: {e}"))
}

/// Writes a layered 16-bit PSD. Bottom: the picture after the global corrections (without retouch). Above it the
/// retouch (dust, hairs and scratches) as one layer whose mask covers exactly what was repaired, and for every burn and
/// dodge selection a layer with its own layer mask (the selection, feathered). The merged picture is the result with
/// everything applied, so programs that ignore layers show the same. In a program that reads layers, the opacity and the
/// mask of every layer can still be changed: paint a wrongly repaired spot away, or add one.
pub fn write_psd_layers(p: &Positive, base: &[[u16; 3]], retouch: Option<&dodge::Stage>, dodge_layers: &[(String, dodge::Stage)], path: &Path) -> Result<(), String> {
    use craft_psd::{builder::{LayerSpec, MaskSpec, PixelData, PsdBuilder}, compression::Compression, header::ColorMode, layer::Rect};
    let pixels = |px: &[[u16; 3]]| -> PixelData {
        if p.gray { PixelData::GrayA16(px.iter().flat_map(|c| [c[0], 65535]).collect()) }
        else { PixelData::Rgba16(px.iter().flat_map(|c| [c[0], c[1], c[2], 65535]).collect()) }
    };
    let mut b = PsdBuilder::new(p.w as u32, p.h as u32).color_mode(if p.gray { ColorMode::Grayscale } else { ColorMode::Rgb }).depth(16).compression(Compression::ZipPrediction).icc_profile(icc::srgb(p.gray));
    b.push_layer(LayerSpec::new(tr!("Basis (na de globale correcties)", "Base (after the global corrections)"), 0, 0, p.w as u32, p.h as u32, pixels(base)));
    let add = |b: &mut PsdBuilder, name: String, st: &dodge::Stage| {
        let mut layer = LayerSpec::new(name, st.x0 as i32, st.y0 as i32, st.w as u32, st.h as u32, pixels(&st.pixels));
        layer.mask = Some(MaskSpec {
            rect: Rect { top: st.y0 as i32, left: st.x0 as i32, bottom: (st.y0 + st.h) as i32, right: (st.x0 + st.w) as i32 },
            data: st.mask.clone(),
            default_color: 0,
            disabled: false,
        });
        b.push_layer(layer);
    };
    if let Some(r) = retouch { add(&mut b, tr!("Retouch: stof en krassen", "Retouch: dust and scratches").to_string(), r); }
    for (name, st) in dodge_layers { add(&mut b, name.clone(), st); }
    b.composite(pixels(&p.px));
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| trf!("map maken mislukt: {e}", "making the folder failed: {e}"))?; }
    let file = b.build().map_err(|e| trf!("PSD bouwen mislukt: {e}", "building the PSD failed: {e}"))?;
    let f = std::fs::File::create(path).map_err(|e| trf!("schrijven mislukt: {e}", "writing failed: {e}"))?;
    let mut f = std::io::BufWriter::with_capacity(1 << 20, f);
    file.write_to(&mut f).and_then(|_| std::io::Write::flush(&mut f)).map_err(|e| trf!("schrijven mislukt: {e}", "writing failed: {e}"))
}

/// How far (of 65535) a pixel may differ between the retouched and the unretouched picture before it counts as retouched, when
/// filters with a wide reach (Haze, Clarity, Detail) are on: a quarter of a level of 255.
const RETOUCH_TOLERANCE: u16 = 64;

/// The retouch as a layer: the retouched picture `after`, cut to the area where it differs from `before` (the same
/// picture without retouch), and as mask what was repaired (every changed pixel in full, a few pixels around it softly).
pub fn retouch_layer(before: &[[u16; 3]], after: &[[u16; 3]], w: usize, h: usize, tolerance: u16) -> Option<dodge::Stage> {
    // `tolerance`: a difference up to this (of 65535) does not count. Filters that read wide neighbourhoods (Haze, Clarity, Detail)
    // change pixels far from a repaired spot by a few steps; those are the picture's own doing, not the repair's
    let changed = |i: usize| before[i].iter().zip(&after[i]).any(|(a, b)| a.abs_diff(*b) > tolerance);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for y in 0..h { for x in 0..w { if changed(y * w + x) { (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y)); } } }
    if x1 < x0 { return None; }
    // a margin round it, for the soft edge of the mask
    let m = 8usize;
    let (x0, y0, x1, y1) = (x0.saturating_sub(m), y0.saturating_sub(m), (x1 + m).min(w - 1), (y1 + m).min(h - 1));
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
    let core: Vec<f32> = (0..cw * ch).map(|i| if changed((y0 + i / cw) * w + x0 + i % cw) { 1.0 } else { 0.0 }).collect();
    let plane = lightcraft_raster::Plane::from_fn(cw, ch, |x, y| core[y * cw + x]);
    let wide = lightcraft_raster::blur::gaussian(&plane, 2.0);
    let grown = lightcraft_raster::Plane::from_fn(cw, ch, |x, y| if wide.data[y * cw + x] > 0.04 { 1.0 } else { 0.0 });
    let soft = lightcraft_raster::blur::gaussian(&grown, 1.5);
    let mask: Vec<u8> = (0..cw * ch).map(|i| (soft.data[i].max(core[i]).clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
    let pixels: Vec<[u16; 3]> = (0..cw * ch).map(|i| after[(y0 + i / cw) * w + x0 + i % cw]).collect();
    Some(dodge::Stage { x0, y0, w: cw, h: ch, pixels, mask })
}

/// The whole job for one file: develop, cut out, convert, write the PSD. Returns the PSD's path and what was found.
pub fn convert_file(input: &Path, out_dir: Option<&Path>, s: &Settings, force: bool) -> Result<(PathBuf, String), String> {
    convert_file_version(input, out_dir, s, force, 0)
}

/// [`convert_file`], writing the files as version `version` of their names (see [`versioned`]; 0 is the plain names). With `force` off
/// a file that is already there is an error, so a version that turns out to be taken (by someone else, a moment ago) is never overwritten.
pub fn convert_file_version(input: &Path, out_dir: Option<&Path>, s: &Settings, force: bool, version: u32) -> Result<(PathBuf, String), String> {
    let wanted: Vec<PathBuf> = outputs_of(input, out_dir, s).into_iter().map(|p| versioned(&p, version)).collect();
    if wanted.is_empty() { return Err(tr!("niets om te schrijven: zet PSD, TIFF, DNG en/of JPG aan", "nothing to write: tick PSD, TIFF, DNG and/or JPG").into()); }
    if !force { if let Some(e) = wanted.iter().find(|p| p.exists()) { return Err(trf!("{} bestaat al (gebruik --force om te overschrijven)", "{} already exists (use --force to overwrite)", e.display())); } }
    let want_layers = s.psd && s.dodge_layers;
    // NEGTIME=1: how long each part of a conversion takes, on stderr
    let (timing, t0) = (std::env::var_os("NEGTIME").is_some(), std::time::Instant::now());
    let lap = |what: &str| if timing { eprintln!("omzetting {what}: tot {:.0} ms", t0.elapsed().as_secs_f32() * 1000.0); };
    let scan = load_with(input, s)?;
    lap("scan gelezen");
    let cut = cutout(&scan, s)?;
    lap("uitsnede");
    let note = cut.note.clone();
    let measured = measure_cut(&cut, s)?;
    lap("gemeten");
    let (pos, export) = render_full(&cut, s, None, &measured, false, want_layers)?;
    lap("gerenderd");
    // the retouch as a layer: the same picture without retouch (measured the same way), and where the two differ
    let mut retouch = None;
    let mut unretouched: Option<Vec<[u16; 3]>> = None;
    if want_layers && (s.dust.is_some() || s.hair.is_some() || !s.spots.is_empty()) {
        let clean = Settings { dust: None, hair: None, spots: Vec::new(), dodge: Vec::new(), ..s.clone() };
        let clean_cut = cutout(&scan, &clean)?;
        if (clean_cut.cw, clean_cut.ch) == (cut.cw, cut.ch) {
            let (a, _) = render_round(&clean_cut, &clean, None, &measured, false, false, pos.grade_middle, None)?;
            let b: &[[u16; 3]] = export.as_ref().map(|e| &e.base[..]).unwrap_or(&pos.px[..]);
            retouch = retouch_layer(&a.px, b, pos.w, pos.h, if effects::is_on(s) || detail::is_on(s) { RETOUCH_TOLERANCE } else { 0 });
            if retouch.is_some() { unretouched = Some(a.px); }
        }
    }
    let n_dodge = export.as_ref().map(|e| e.layers.len()).unwrap_or(0);
    let layered = s.psd && (retouch.is_some() || export.is_some());
    if !s.psd {
        // no PSD asked for
    } else if layered {
        let base: &[[u16; 3]] = unretouched.as_deref().or(export.as_ref().map(|e| &e.base[..])).unwrap_or(&pos.px[..]);
        let dodge_layers: &[(String, dodge::Stage)] = export.as_ref().map(|e| &e.layers[..]).unwrap_or(&[]);
        write_psd_layers(&pos, base, retouch.as_ref(), dodge_layers, &versioned(&psd_path(input, out_dir), version))?;
    } else {
        write_psd(&pos, &versioned(&psd_path(input, out_dir), version))?;
    }
    lap("lagen klaar");
    if s.tiff { write_tiff(&pos, &versioned(&tiff_path(input, out_dir), version), s.tiff_packing, s.tiff_gray)?; }
    lap("TIFF geschreven");
    if s.dng { write_dng(&pos, &scan.meta, &versioned(&dng_path(input, out_dir), version))?; }
    if s.jpg { write_jpg(&pos, &versioned(&jpg_path(input, out_dir), version), s.jpg_quality)?; }
    lap("DNG/JPG geschreven");
    let _ = write_result_thumb(input, &pos);
    lap("voorbeeldje geschreven");
    let mut layer_note = String::new();
    if layered {
        let mut parts = Vec::new();
        if retouch.is_some() { parts.push("retouch".to_string()); }
        if n_dodge > 0 { parts.push(format!("{n_dodge}x burn & dodge")); }
        layer_note = trf!(", lagen met masker: {}", ", layers with a mask: {}", parts.join(tr!(" en ", " and ")));
    }
    let dng_note = if s.dng { tr!(", DNG lineair (16-bit float, sRGB)", ", DNG linear (16-bit float, sRGB)") } else { "" };
    let tiff_note = if s.tiff { trf!(", TIFF vlak, {}, {}", ", TIFF flat, {}, {}", if pos.gray && s.tiff_gray { tr!("grijs", "grey") } else { "RGB" }, s.tiff_packing.label()) } else { String::new() };
    let jpg_note = if s.jpg { trf!(", JPG 8-bit, kwaliteit {}%", ", JPG 8-bit, quality {}%", s.jpg_quality.clamp(1, 100)) } else { String::new() };
    Ok((wanted[0].clone(), format!("{note}; {}x{} px, 16-bit {}{layer_note}{tiff_note}{dng_note}{jpg_note}", pos.w, pos.h, if pos.gray { tr!("grijs", "grey") } else { "RGB" })))
}

#[cfg(test)]
mod geometry_tests {
    use super::*;

    #[test]
    fn preview_and_cutout_coordinates_are_inverse_for_every_rotation_and_mirror() {
        let (cw, ch, st) = (4000usize, 2600usize, 4usize);
        for rot in 0..4 { for flip in [false, true] {
            let (sw, sh) = (cw / st, ch / st);
            let (ow, oh) = if rot % 2 == 1 { (sh, sw) } else { (sw, sh) };
            for (x, y) in [(10.0f32, 20.0f32), (300.5, 120.25)] {
                let (px, py) = cutout_to_preview(x, y, ow, oh, st, cw, ch, rot, flip);
                let (bx, by) = preview_to_cutout(px, py, ow, oh, st, cw, ch, rot, flip);
                assert!((bx - x).abs() < 1e-3 && (by - y).abs() < 1e-3, "rot {rot} flip {flip}: {x},{y} -> {bx},{by}");
            }
        } }
    }

    #[test]
    fn cutout_and_scan_coordinates_are_inverse() {
        let g = Crop { cx: 3000.0, cy: 2000.0, cw: 4000.0, ch: 2500.0, theta: 0.01 };
        let (sx, sy) = cutout_to_scan(&g, 123.0, 456.0);
        let (x, y) = scan_to_cutout(&g, sx, sy);
        assert!((x - 123.0).abs() < 1e-2 && (y - 456.0).abs() < 1e-2);
    }
    #[test]
    fn the_picture_area_grows_by_the_edge_but_stays_inside_the_opening() {
        let f = Frame { cx: 500.0, cy: 400.0, cw: 600, ch: 400, theta: 0.0, base: [0.0; 3] };
        // plenty of room: 3 % on every side
        let g = grow_frame(f, 0.03, 1000, 800, None);
        assert_eq!((g.cw, g.ch), (636, 424));
        assert_eq!((g.cx, g.cy), (500.0, 400.0));
        // the holder opening (in steps of 5 px) leaves only a little room: it stops there
        let window = Some((50.0, 150.0, 40.0, 120.0, 0.0)); // 250..750 x 200..600 in pixels
        let narrow = Frame { cx: 500.0, cy: 400.0, cw: 480, ch: 380, theta: 0.0, base: [0.0; 3] };
        let g = grow_frame(narrow, 0.05, 1000, 800, window);
        assert!(g.cw as f32 <= 500.0 - 2.0 * 0.01 * 500.0 + 1.0 && g.cw > 480, "{}", g.cw);
        assert!(g.ch > 380 && g.ch <= 400 - 8 + 1, "{}", g.ch);
        // a frame that is not inside the opening to begin with stays as it is
        let out = Frame { cx: 500.0, cy: 400.0, cw: 700, ch: 380, theta: 0.0, base: [0.0; 3] };
        assert_eq!(grow_frame(out, 0.05, 1000, 800, window).cw, 700);
        // no edge, no change
        assert_eq!(grow_frame(f, 0.0, 1000, 800, None).cw, 600);
    }

}

#[cfg(test)]
mod store_tests {
    use super::*;

    #[test]
    fn settings_survive_a_save_and_load_including_spots_and_crop() {
        let dir = std::env::temp_dir().join(format!("negconvert-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let mut s = Settings { right: true, rot: 2, dust: Some(60.0), exposure: 0.5, ..Settings::default() };
        s.spots.push(Spot::new(123.5, 456.25, 9.0, 1.0));
        s.crop = Some(Crop { cx: 1.0, cy: 2.0, cw: 3.0, ch: 4.0, theta: 0.01 });
        let mut all = std::collections::HashMap::new();
        all.insert("neg_01.dng".to_string(), s.clone());
        all.insert("neg_02.dng".to_string(), Settings::default()); // defaults are not stored
        save_settings(&dir, &all).expect("save");
        let back = load_settings(&dir);
        assert_eq!(back.get("neg_01.dng"), Some(&s));
        assert!(!back.contains_key("neg_02.dng"));
        // a file from an older version (fewer fields) still loads
        std::fs::write(settings_file(&dir), br#"{"versie":1,"negatieven":{"a.dng":{"right":true}}}"#).expect("write");
        assert!(load_settings(&dir)["a.dng"].right);
        std::fs::remove_dir_all(&dir).ok();
    }
    #[test]
    fn negatives_saved_before_multigrade_was_the_start_keep_linear_plus_gamma() {
        let dir = std::env::temp_dir().join(format!("negconvert-tone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        // saved before version 6: without a profile (written as null, or not at all in older files) stays so; a chosen one too
        std::fs::write(settings_file(&dir), br#"{"versie":5,"negatieven":{"a.dng":{"rot":1,"tone":null},"b.dng":{"rot":1},"c.dng":{"tone":"multigrade","grade":3.0},"d.dng":{"tone":"lab_soft"}}}"#).expect("write");
        let old = load_settings(&dir);
        assert_eq!((old["a.dng"].tone.as_deref(), old["b.dng"].tone.as_deref(), old["c.dng"].tone.as_deref(), old["d.dng"].tone.as_deref()), (None, None, Some("multigrade"), Some("lab_soft")));
        assert!(paper_gamma_of(&old["a.dng"]).is_some() && paper_gamma_of(&old["b.dng"]).is_some() && paper_grade_of(&old["a.dng"]).is_none());
        // saved again (now version 6) and read back: the same; what is only the start is not kept
        let mut all = old.clone();
        all.insert("e.dng".to_string(), Settings::default());
        all.insert("f.dng".to_string(), Settings { tone: None, ..Settings::default() });
        save_settings(&dir, &all).expect("save");
        let written: serde_json::Value = serde_json::from_slice(&std::fs::read(settings_file(&dir)).expect("read")).expect("json");
        assert_eq!(written["versie"], 6);
        let back = load_settings(&dir);
        assert!(!back.contains_key("e.dng") && back["f.dng"].tone.is_none());
        assert!(old.iter().all(|(name, s)| back.get(name) == Some(s)));
        // a negative without saved settings starts on Multigrade
        assert_eq!(Settings::default().tone.as_deref(), Some(DEFAULT_TONE));
        std::fs::remove_dir_all(&dir).ok();
    }
    #[test]
    fn film_info_survives_a_save_and_load() {
        let dir = std::env::temp_dir().join(format!("negconvert-film-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load_film_info(&dir), FilmInfo::default());
        save_film_info(&dir, &FilmInfo::default()).unwrap();
        assert!(!film_info_file(&dir).exists(), "an empty form writes no file");
        let info = FilmInfo { camera: "Mamiya RB67".into(), film: "Ilford HP5+".into(), formaat: "120 6x7".into(), datum: "2026-05".into(), ontwikkelaar: "D-76".into(), temperatuur: "20".into(), tijd: "9:30".into(), methode: "Jobo".into(), ..FilmInfo::default() };
        save_film_info(&dir, &info).unwrap();
        assert_eq!(load_film_info(&dir), info);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_filter_that_reads_far_does_not_make_the_retouch_layer_as_big_as_the_picture() {
        let (w, h) = (96usize, 64usize);
        let before: Vec<[u16; 3]> = (0..w * h).map(|i| { let v = (10000 + (i % w) * 300) as u16; [v; 3] }).collect();
        // a repaired spot, and a few steps of difference all over the picture (what a wide filter does to what lies far from the repair)
        let mut after: Vec<[u16; 3]> = before.iter().enumerate().map(|(i, p)| { let d = if i % 3 == 0 { 20 } else { 0 }; [p[0] + d; 3] }).collect();
        for y in 20..24 { for x in 30..36 { after[y * w + x] = [40000; 3]; } }
        let strict = retouch_layer(&before, &after, w, h, 0).expect("a layer");
        let tolerant = retouch_layer(&before, &after, w, h, RETOUCH_TOLERANCE).expect("a layer");
        assert!(strict.w == w && strict.h == h, "every step counts without a tolerance: {}x{}", strict.w, strict.h);
        assert!(tolerant.w < 30 && tolerant.h < 30 && tolerant.x0 <= 30 && tolerant.x0 + tolerant.w >= 36, "with it the layer is the repair: {}x{}", tolerant.w, tolerant.h);
    }

    #[test]
    fn the_retouch_layer_covers_what_was_repaired_and_a_layered_psd_reads_back() {
        let (w, h) = (96usize, 64usize);
        let before: Vec<[u16; 3]> = (0..w * h).map(|i| { let v = (10000 + (i % w) * 300) as u16; [v; 3] }).collect();
        let mut after = before.clone();
        for y in 20..24 { for x in 30..36 { after[y * w + x] = [40000; 3]; } }
        let layer = retouch_layer(&before, &after, w, h, 0).expect("something was repaired");
        assert!(layer.x0 <= 30 && layer.y0 <= 20 && layer.x0 + layer.w >= 36 && layer.y0 + layer.h >= 24 && layer.w < w, "cut to the repaired area");
        let at = |x: usize, y: usize| layer.mask[(y - layer.y0) * layer.w + (x - layer.x0)];
        assert_eq!(at(32, 21), 255, "every changed pixel is in the mask in full");
        assert!(at(layer.x0 + 1, layer.y0 + 1) < 5, "far from it, the mask is empty");
        assert!(retouch_layer(&before, &before, w, h, 0).is_none(), "nothing repaired, no layer");

        // write a layered file with the retouch and a burn & dodge layer, and read it back
        let pos = Positive { w, h, px: after.clone(), gray: true, step: 1, clip: Vec::new(), clip_plain: Vec::new(), grade_middle: None };
        let dodge = dodge::Stage { x0: 10, y0: 10, w: 20, h: 15, pixels: vec![[5000; 3]; 300], mask: vec![200; 300] };
        let path = std::env::temp_dir().join(format!("negconvert-layers-{}.psd", std::process::id()));
        write_psd_layers(&pos, &before, Some(&layer), &[("Burn & Dodge: Test".to_string(), dodge)], &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        let file = craft_psd::file::PsdFile::from_bytes(&bytes).unwrap();
        let names: Vec<String> = file.layers().iter().map(|l| l.name()).collect();
        assert_eq!(names, ["Basis (na de globale correcties)", "Retouch: stof en krassen", "Burn & Dodge: Test"]);
        assert!(file.layers().iter().skip(1).all(|l| matches!(l.mask, craft_psd::layer::MaskData::Mask(_))), "the retouch and the burn & dodge layer each have a mask");
    }

    #[test]
    fn the_clip_sliders_protect_when_raised_and_cut_more_when_lowered() {
        // up: fewer pixels cut off, none at +1, and then room beyond the end
        assert!(clip_fraction(0.5) < clip_fraction(0.0) && clip_fraction(1.0) == 0.0 && clip_fraction(3.0) == 0.0);
        // above 0 the points keep their 0.3 % and the shoulder (white) recovers the rest and the lift (black) only eases up the darkest tones; the knees grow with the slider
        assert!(white_clip_fraction(3.0) == white_clip_fraction(0.0) && black_clip_fraction(3.0) == black_clip_fraction(0.0) && white_clip_fraction(-2.0) > white_clip_fraction(0.0));
        assert!(highlight_knee_stops(0.0) == 0.0 && highlight_knee_stops(-3.0) == 0.0 && highlight_knee_stops(f32::NAN) == 0.0 && highlight_knee_stops(2.0) > highlight_knee_stops(1.0) && highlight_knee_stops(9.0) == highlight_knee_stops(5.0));
        assert!(shadow_knee(0.0) == 0.0 && shadow_knee(-3.0) == 0.0 && shadow_knee(f32::NAN) == 0.0 && shadow_knee(2.0) > shadow_knee(1.0) && shadow_knee(9.0) == shadow_knee(5.0));
        // down: more cut off
        assert!(clip_fraction(-1.0) > clip_fraction(0.0) && clip_fraction(-3.0) > clip_fraction(-1.0));
        assert!(clip_fraction(f32::NAN) == clip_fraction(0.0));
    }

    #[test]
    fn settings_of_version_one_keep_their_picture_when_the_clips_change_meaning() {
        let dir = std::env::temp_dir().join(format!("negconvert-clips-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 0.3 % (the old default) is 0 now, 0 % is "nothing cut off", 2.3 % cut off more is -2
        std::fs::write(settings_file(&dir), br#"{"versie":1,"negatieven":{"a.dng":{"white_clip":0.3,"black_clip":0.0},"b.dng":{"white_clip":2.3,"black_clip":0.3}}}"#).unwrap();
        let s = load_settings(&dir);
        assert_eq!((s["a.dng"].white_clip, s["a.dng"].black_clip), (0.0, 1.0));
        assert!((s["b.dng"].white_clip + 2.0).abs() < 1e-5 && s["b.dng"].black_clip == 0.0);
        for (_, v) in &s { assert!((clip_fraction(v.white_clip) - clip_fraction(v.white_clip)).abs() < 1e-9); }
        // the cut-off share is what it was: 2.3 % then, 0.3 % + 2 x 1 % now
        assert!((clip_fraction(s["b.dng"].white_clip) - 0.023).abs() < 1e-5);
        assert!(clip_fraction(s["a.dng"].black_clip) == 0.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn linear_plus_gamma_is_a_tone_profile_that_is_linear_with_the_gamma_of_paper() {
        assert!(tone_names().contains(&"linear_gamma") && tone_names().iter().position(|n| *n == "linear_gamma") == tone_names().iter().position(|n| *n == "linear").map(|i| i + 1));
        let chosen = Settings { tone: Some("linear_gamma".into()), gray: false, ..Settings::default() };
        assert_eq!(tone_of(&chosen), Some(Tone::Linear));
        assert_eq!(paper_gamma_of(&chosen), Some(chosen.paper_gamma));
        // grey without a profile is the same; colour keeps the preset's profile and no paper gamma
        let grey = Settings { gray: true, tone: None, ..Settings::default() };
        assert_eq!((tone_of(&grey), paper_gamma_of(&grey)), (Some(Tone::Linear), Some(grey.paper_gamma)));
        let colour = Settings { gray: false, tone: None, ..Settings::default() };
        assert_eq!((tone_of(&colour), paper_gamma_of(&colour)), (None, None));
        // a negative starts on Multigrade paper; in colour, where there is no such paper, with the preset's profile
        let start = Settings::default();
        assert_eq!((start.tone.as_deref(), tone_of(&start), paper_gamma_of(&start), paper_grade_of(&start)), (Some("multigrade"), Some(Tone::Linear), None, Some(DEFAULT_GRADE)));
        let colour = Settings { gray: false, ..start };
        assert_eq!((tone_of(&colour), paper_gamma_of(&colour), paper_grade_of(&colour)), (None, None, None));
        // plain Linear, chosen on purpose, has no paper gamma
        let plain = Settings { tone: Some("linear".into()), gray: true, ..Settings::default() };
        assert_eq!(paper_gamma_of(&plain), None);
        // and the curve in the window shows it: darker in the middle than plain linear
        let (a, b) = (tone_curve(&chosen, 5, None, None, None)[2], tone_curve(&plain, 5, None, None, None)[2]);
        assert!(a < b, "{a} vs {b}");
    }

}

#[cfg(test)]
mod tiff_tests {
    #[test]
    fn only_pictures_of_many_more_pixels_than_normal_are_scaled_back() {
        assert_eq!(reduced_size(8368, 5584), None, "47 megapixel: normal");
        assert_eq!(reduced_size(9504, 6336), None, "61 megapixel: not more than 1.4 times");
        for (w, h) in [(15556usize, 10602usize), (19000, 12600), (24000, 16000)] {
            let (nw, nh) = reduced_size(w, h).expect("scaled");
            assert!(((nw * nh) as f64 / TARGET_PIXELS - 1.0).abs() < 0.01, "{w}x{h} -> {nw}x{nh}");
            assert!(((nw as f64 / nh as f64) / (w as f64 / h as f64) - 1.0).abs() < 0.001, "the shape stays");
        }
    }

    #[test]
    fn dng_arw_and_rw2_are_negatives_converted_files_are_not() {
        for ok in ["a.dng", "b.DNG", "c.arw", "d.ARW", "e.rw2", "f.RW2"] { assert!(is_negative_file(Path::new(ok)), "{ok}"); }
        for no in ["a.tif", "b.tiff", "c.jpg", "d.psd", "e.rw2.xmp", "f"] { assert!(!is_negative_file(Path::new(no)), "{no}"); }
    }

    use super::*;

    fn film_scan(w: usize, h: usize, base: [f32; 3], first_stop: f32) -> Scan {
        // exposures from `first_stop` to 7 stops across: the clear film is the brightest, every stop halves the light
        let data = (0..w * h).map(|i| { let e = first_stop + (7.0 - first_stop) * (i % w) as f32 / (w - 1) as f32; base.map(|b| b * 2f32.powf(-e)) }).collect();
        Scan { data, w, h, meta: lightcraft_meta::Metadata::default(), lens_note: String::new(), gain: None, flat: None, keystone: None, flat_fit: None, digital: None }
    }

    #[test]
    fn only_squares_with_detail_count_for_the_middle_tone() {
        let (w, h) = (96usize, 64usize);
        // the left half is flat (a clear sky), the right half has two tones in blocks of 8 samples (the size of the quarters detail is judged on)
        let d: Vec<f32> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); if x < w / 2 { 0.3 } else if (x / 8 + y / 8) % 2 == 0 { 0.5 } else { 0.9 } }).collect();
        let mask = detail_mask(&d, w, h).expect("detail");
        assert!(mask[10 * w + 80] && !mask[10 * w + 10]);
        // nothing but flat: no choice to make
        assert!(detail_mask(&vec![0.4; w * h], w, h).is_none());
        // the flat half left out, the middle is that of the other half
        let samples: Vec<(f32, bool)> = d.iter().zip(&mask).map(|(v, m)| (*v, !*m)).collect();
        let (median, _) = middle_density(&samples);
        let all: Vec<(f32, bool)> = d.iter().map(|v| (*v, false)).collect();
        assert!(median > middle_density(&all).0, "{median} against {}", middle_density(&all).0);
    }

    #[test]
    fn the_film_base_is_measured_in_the_middle_of_clear_film_and_ignores_a_speck() {
        let base = [0.6f32, 0.35, 0.15];
        let mut scan = film_scan(200, 200, base, 0.0);
        for p in scan.data.iter_mut() { *p = base; } // all clear film
        for y in 95..100 { for x in 95..100 { scan.data[y * 200 + x] = [0.05; 3]; } } // a speck of dust
        let got = sample_film_base(&scan, 100.0, 100.0).expect("a base");
        for ch in 0..3 { assert!((got[ch] - base[ch]).abs() < 1e-6, "channel {ch}: {} against {}", got[ch], base[ch]); }
        assert!(sample_film_base(&scan, -5.0, 10.0).is_none() && sample_film_base(&scan, 10.0, 500.0).is_none());
        // a whole piece: any corner first, cut to the scan, and a big one is sampled sparsely
        let piece = sample_film_base_area(&scan, 190.0, 150.0, 20.0, 10.0).expect("a piece");
        for ch in 0..3 { assert!((piece[ch] - base[ch]).abs() < 1e-6); }
        assert!(sample_film_base_area(&scan, -50.0, -50.0, 60.0, 60.0).is_some() && sample_film_base_area(&scan, 300.0, 10.0, 400.0, 50.0).is_none());
    }

    #[test]
    fn a_film_has_one_black_the_lightest_of_all_its_frames_and_the_white_stays_per_frame() {
        let frame = |name: &str, base: f32, white: f32| FrameLevels { name: name.into(), base: [base; 3], white: [white; 3] };
        let film = combine_levels(vec![frame("a", 0.30, 0.020), frame("b", 0.33, 0.004), frame("c", 0.28, 0.010)]).expect("levels");
        assert_eq!((film.base[1], film.base_from.as_str()), (0.33, "b"));
        // what each frame reached is its own: the range in stops per frame
        let stops: Vec<f32> = film.frames.iter().map(|f| f.stops()).collect();
        assert!(stops[1] > stops[2] && stops[2] > stops[0], "{stops:?}");
        // a frame far lighter than all others is suspect (not clear film)
        assert!(film.base_outlier_stops() < 0.2);
        let odd = combine_levels(vec![frame("a", 0.10, 0.01), frame("b", 0.40, 0.01), frame("c", 0.11, 0.01)]).expect("levels");
        assert!((odd.base_outlier_stops() - (0.40f32 / 0.11).log2()).abs() < 1e-4);
        assert!(combine_levels(Vec::new()).is_none());
    }

    fn frame(cx: f32, cy: f32, cw: usize, ch: usize) -> Frame { Frame { cx, cy, cw, ch, theta: 0.0, base: [0.1; 3] } }

    #[test]
    fn the_film_formats_have_the_shapes_they_have() {
        // 135 is 2:3, 6 x 4,5 is 3:4, 6 x 7 is 4:5 like the 4 x 5, 6 x 6 is square
        assert_eq!(format_ratio("135"), Some(1.5));
        assert_eq!(format_ratio("Kleinbeeld 35 mm"), Some(1.5));
        assert_eq!(format_ratio("120 (6x4,5)"), Some(4.0 / 3.0));
        assert_eq!(format_ratio("6 x 4.5"), Some(4.0 / 3.0));
        assert_eq!(format_ratio("120 6x7"), Some(1.25));
        assert_eq!(format_ratio("4x5"), Some(1.25));
        assert_eq!(format_ratio("6x6"), Some(1.0));
        assert_eq!((format_ratio(""), format_ratio("Polaroid")), (None, None));
        assert!(FORMATS.iter().all(|(name, r, _)| format_ratio(name) == Some(*r)), "every name the window offers is understood");
        assert_eq!((ratio_text(1.5), ratio_text(4.0 / 3.0), ratio_text(1.25), ratio_text(1.0)), ("2:3".to_string(), "3:4".to_string(), "4:5".to_string(), "1:1".to_string()));
    }

    #[test]
    fn a_frame_that_is_a_few_percent_off_gets_the_shape_of_its_format() {
        let open = (0.0, 9000.0, 0.0, 6000.0);
        let shape = |f: &Frame| f.cw as f32 / f.ch as f32;
        // right already (or nearly): left alone
        assert!(fit_ratio(frame(4500.0, 3000.0, 7500, 5000), 1.5, open, false, &|_| 0.0).is_none());
        assert!(fit_ratio(frame(4500.0, 3000.0, 7500, 5100), 1.5, open, false, &|_| 0.0).is_none(), "2 % off is measuring noise");
        // too short for 135 (a clear long side, an unclear short one): the long side stays
        let g = fit_ratio(frame(4500.0, 3000.0, 7500, 4400), 1.5, open, false, &|_| 0.0).expect("fitted");
        assert_eq!(g.cw, 7500);
        assert!((shape(&g) - 1.5).abs() < 0.01, "{}", shape(&g));
        // the format lies either way round: a frame that stands upright keeps standing (6 x 4,5 is 3:4)
        let g = fit_ratio(frame(3000.0, 4500.0, 4800, 5600), 4.0 / 3.0, open, false, &|_| 0.0).expect("fitted");
        assert_eq!(g.ch, 5600);
        assert!((g.ch as f32 / g.cw as f32 - 4.0 / 3.0).abs() < 0.01);
        // taken from the holder's opening, whose sides are all rough: the biggest shape that fits in the opening
        let g = fit_ratio(frame(4500.0, 3000.0, 7020, 5495), 1.5, (300.0, 8700.0, 100.0, 5900.0), true, &|_| 0.0).expect("fitted");
        assert!(g.cw > 7020 && (shape(&g) - 1.5).abs() < 0.01, "{}x{}", g.cw, g.ch);
        assert!(g.cx - g.cw as f32 / 2.0 >= 300.0 - 1.0 && g.cx + g.cw as f32 / 2.0 <= 8700.0 + 1.0, "inside the opening");
        // one clear side is enough: the frame whose edges lie on the clearest steps wins. Here the right edge and the top and the bottom are
        // where they were found, and only the left edge was wrong: the strength is highest for the height kept and the width fixed at the right
        let steps = |g: &Frame| -> f32 { let right = g.cx + g.cw as f32 / 2.0; if (right - (4000.0 + 7930.0 / 2.0)).abs() < 2.0 && g.ch == 5575 { 3.0 } else { 0.0 } };
        let g = fit_ratio(frame(4000.0, 3000.0, 7930, 5575), 1.25, open, true, &steps).expect("fitted");
        assert_eq!(g.ch, 5575);
        assert!((g.cw as f32 / g.ch as f32 - 1.25).abs() < 0.01);
        assert!((g.cx + g.cw as f32 / 2.0 - (4000.0 + 7930.0 / 2.0)).abs() < 2.0, "the right edge stays where it was found");
        assert!(g.cx - g.cw as f32 / 2.0 > 4000.0 - 7930.0 / 2.0 + 500.0, "the left edge comes in");
        // both sides of the frame found were measured badly (too wide and too short): the frame that fills the opening's height, with the
        // right edge where it was found, is tried as well, and wins when its edges are the clear ones
        let right_edge = 4500.0 + 7955.0 / 2.0;
        let filled = |g: &Frame| -> f32 { if (g.cx + g.cw as f32 / 2.0 - right_edge).abs() < 2.0 && g.ch > 5400 { 3.0 } else { 0.0 } };
        let g = fit_ratio(frame(4500.0, 3000.0, 7955, 4900), 1.25, (300.0, 8700.0, 150.0, 5980.0), true, &filled).expect("fitted");
        assert!(g.ch > 4900 && g.ch as f32 <= 5980.0 - 150.0, "{}x{}", g.cw, g.ch);
        assert!((g.cw as f32 / g.ch as f32 - 1.25).abs() < 0.01);
        assert!((g.cx + g.cw as f32 / 2.0 - right_edge).abs() < 2.0, "the right edge stays where it was found");
        // far off is not this format (the user set another one, or two frames were taken for one); and what does not fit is left alone
        assert!(fit_ratio(frame(4500.0, 3000.0, 8000, 3000), 1.5, open, false, &|_| 0.0).is_none());
        assert!(fit_ratio(frame(4500.0, 3000.0, 7500, 4400), 1.5, (3000.0, 6000.0, 1000.0, 4000.0), false, &|_| 0.0).is_none());
    }

    /// The loupe is a piece of the picture as the full-size render makes it: the same pixels, for every turn and mirror, with the filters
    /// that look only a few pixels round (sharpening) and, near enough, with the ones that look further (texture, clarity, local contrast).
    #[test]
    fn a_loupe_is_a_piece_of_the_full_size_picture() {
        let base = [0.60f32, 0.35, 0.15];
        let (w, h) = (360usize, 240usize);
        let mut scan = film_scan(w, h, base, 1.0);
        // a busy picture: detail of several sizes on top of the tones
        for (i, p) in scan.data.iter_mut().enumerate() {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let k = 1.0 + 0.10 * (x * 0.9).sin() * (y * 0.7).cos() + 0.05 * (x * 0.21 + y * 0.13).sin();
            *p = p.map(|v| v * k);
        }
        let cut = Cutout { buf: Cow::Owned(scan.data), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        for (rot, flip) in [(0usize, false), (1, false), (2, true), (3, false)] {
            let plain = Settings { flip, rot, lens_on: false, lens_ca: false, border: Some(0.0), tone: None, gray: true, ..Settings::default() };
            let measured = measure_cut(&cut, &plain).expect("measured");
            let size = (96usize, 64usize);
            let at = (200.0f32, 120.0f32);
            let check = |label: &str, s: &Settings, tolerance: f32| {
                let full = render_with(&cut, &loupe_settings(s), None, &measured, true).expect("the whole picture");
                let piece = render_loupe(&cut, s, &measured, None, at, size).expect("the loupe");
                assert_eq!((full.w, full.h), if rot % 2 == 1 { (h, w) } else { (w, h) });
                assert_eq!((piece.w, piece.h), size, "{label}: size of the piece, rot {rot}");
                // where the piece lies in the whole result: from the cut-out position of its corners
                let (ax, ay) = cutout_to_preview(at.0 - if rot % 2 == 1 { 32.0 } else { 48.0 }, at.1 - if rot % 2 == 1 { 48.0 } else { 32.0 }, full.w, full.h, 1, w, h, rot, flip);
                let (bx, by) = cutout_to_preview(at.0 + if rot % 2 == 1 { 32.0 } else { 48.0 }, at.1 + if rot % 2 == 1 { 48.0 } else { 32.0 }, full.w, full.h, 1, w, h, rot, flip);
                let (x0, y0) = (ax.min(bx).round() as usize, ay.min(by).round() as usize);
                let mut worst = 0f32;
                let mut sum = 0f32;
                for y in 0..piece.h { for x in 0..piece.w {
                    let (a, b) = (piece.px[y * piece.w + x][1] as f32, full.px[(y0 + y) * full.w + x0 + x][1] as f32);
                    worst = worst.max((a - b).abs() / 65535.0);
                    sum += (a - b).abs() / 65535.0;
                } }
                let mean = sum / (piece.w * piece.h) as f32;
                assert!(worst <= tolerance, "{label}, rot {rot} flip {flip}: the worst pixel is {worst} off (mean {mean})");
            };
            // sharpening looks a few pixels round only: the piece has to be what the whole picture gives, to the last bit of the 16
            // (and the filters do something on this picture, or the comparison would show nothing)
            let (still, sharp, busy) = (render_with(&cut, &plain, None, &measured, true).unwrap(), render_with(&cut, &Settings { sharpen: 150.0, sharpen_radius: 1.4, ..plain.clone() }, None, &measured, true).unwrap(), render_with(&cut, &Settings { texture: 60.0, clarity: 50.0, local_contrast: 60.0, ..plain.clone() }, None, &measured, true).unwrap());
            let moved = |a: &Positive, b: &Positive| a.px.iter().zip(&b.px).map(|(p, q)| (p[1] as f32 - q[1] as f32).abs()).fold(0f32, f32::max) / 65535.0;
            assert!(moved(&still, &sharp) > 0.02 && moved(&still, &busy) > 0.02, "sharpening moves {}, the others {}", moved(&still, &sharp), moved(&still, &busy));
            check("sharpening", &Settings { sharpen: 150.0, sharpen_radius: 1.4, ..plain.clone() }, 1.5 / 65535.0);
            check("nothing", &plain, 1.5 / 65535.0);
            // the filters that look further have their margin: close, not the same (the whole picture sees more than the margin)
            check("texture and clarity", &Settings { texture: 60.0, clarity: 50.0, ..plain.clone() }, 0.03);
            check("local contrast", &Settings { local_contrast: 60.0, local_radius: 1.0, ..plain.clone() }, 0.03);
        }
        // what a loupe leaves out is left out of the whole picture it is compared with, and the rest of the settings stay
        let s = Settings { haze: 30.0, adams: 40.0, sharpen: 50.0, dodge: vec![Region::default()], ..Settings::default() };
        let l = loupe_settings(&s);
        assert!(l.haze == 0.0 && l.adams == 0.0 && l.dodge.is_empty() && l.sharpen == 50.0);
        // a loupe bigger than the picture is the picture, and one at the edge is moved inside it
        let plain = Settings { lens_on: false, lens_ca: false, border: Some(0.0), tone: None, gray: true, ..Settings::default() };
        let measured = measure_cut(&cut, &plain).expect("measured");
        let big = render_loupe(&cut, &plain, &measured, None, (5.0, 5.0), (1000, 1000)).expect("whole");
        assert_eq!((big.w, big.h), (w, h));
        let corner = render_loupe(&cut, &plain, &measured, None, (0.0, 0.0), (64, 48)).expect("corner");
        assert_eq!((corner.w, corner.h, corner.at), (64, 48, (32.0, 24.0)));
    }

    #[test]
    fn a_picked_film_base_is_the_black_of_the_conversion() {
        let base = [0.60f32, 0.35, 0.15];
        let (w, h) = (400usize, 60usize);
        // no clear film in the picture: its thinnest part lies a stop denser than the film base
        let scan = film_scan(w, h, base, 1.0);
        let cut = Cutout { buf: Cow::Owned(scan.data), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        let plain = Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), tone: None, ..Settings::default() };
        let picked = Settings { film_base: Some(base), ..plain.clone() };
        let (a, b) = (render(&cut, &plain, None).expect("plain"), render(&cut, &picked, None).expect("picked"));
        let at = |p: &Positive, x: usize| p.px[(h / 2) * p.w + x][0];
        // without it the thinnest tones count as black (the black comes from the picture itself); with the true base they are above it
        assert!(at(&b, 20) > at(&a, 20) + 300, "picked {} against measured {}", at(&b, 20), at(&a, 20));
        // and the clear film itself (what the base is) would be black with it: the order of the tones is kept
        assert!(at(&b, 20) < at(&b, 200) && at(&b, 200) < at(&b, 380));
    }

    #[test]
    fn a_burn_before_the_tone_curve_brings_back_the_detail_of_highlights_that_were_cut_off() {
        let base = [0.6f32, 0.35, 0.15];
        let (w, h) = (400usize, 40usize);
        let scan = film_scan(w, h, base, 1.0);
        let cut = Cutout { buf: Cow::Owned(scan.data), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        // exposed two stops up, the densest part of the negative (the lightest of the picture) is beyond white
        let plain = Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), exposure: 2.0, gray: true, tone: None, ..Settings::default() };
        let square = vec![[3.0, 3.0], [w as f32 - 3.0, 3.0], [w as f32 - 3.0, h as f32 - 3.0], [3.0, h as f32 - 3.0], [3.0, 3.0]];
        let burnt = |before_curve: bool| {
            let r = Region { ev: -2.0, before_curve, feather: 0.0, smooth: 0.0, gap: 0.0, strokes: vec![square.clone()], ..Region::default() };
            render(&cut, &Settings { dodge: vec![r], ..plain.clone() }, None).expect("rendered")
        };
        let (after, before) = (burnt(false), burnt(true));
        // two places inside the clipped highlights: how far apart do they come out?
        let apart = |p: &Positive| { let row = (h / 2) * p.w; p.px[row + w * 19 / 20][1] as i32 - p.px[row + w * 4 / 5][1] as i32 };
        assert!(apart(&before) > apart(&after) + 2000, "before the curve {} against after it {}", apart(&before), apart(&after));
    }

    #[test]
    fn the_film_edge_is_what_the_growing_really_added_on_each_side() {
        let f = Frame { cx: 5000.0, cy: 3250.0, cw: 7000, ch: 5500, theta: 0.0, base: [0.5; 3] };
        let edge = |window| { let g = grow_frame(f, 0.03, 10000, 6500, window); film_edge_of((f.cw, f.ch), (g.cw, g.ch)) };
        // nothing in the way: the full 3 % on every side, as a share of the grown size (3 / 106)
        let (x, y) = edge(None);
        assert!((x - 0.03 / 1.06).abs() < 1e-3 && (y - 0.03 / 1.06).abs() < 1e-3, "{x} {y}");
        // the lit opening of the holder leaves little room above and below: the edge is thin there, and full at the sides
        let (x, y) = edge(Some((100.0, 1900.0, 80.0, 1225.0, 0.0)));
        assert!((x - 0.03 / 1.06).abs() < 1e-3, "{x}");
        assert!(y > 0.005 && y < 0.015, "{y}");
        // no room at all: no edge, and nothing is left out of the clipping
        assert_eq!(edge(Some((100.0, 1900.0, 100.0, 1200.0, 0.0))), (0.0, 0.0));
        assert_eq!(film_edge_of((100, 80), (100, 80)), (0.0, 0.0));
        // a result turned a quarter has the cut-out's height for its width: the two edges swap with it
        let cut = Cutout { buf: Cow::Owned(vec![[0.0; 3]; 4]), cw: 2, ch: 2, base: None, framed: true, geom: None, note: String::new(), film_edge: (0.028, 0.007) };
        assert_eq!([0, 1, 2, 3, 4, 5].map(|r| cut.film_edge_for(r)), [(0.028, 0.007), (0.007, 0.028), (0.028, 0.007), (0.007, 0.028), (0.028, 0.007), (0.007, 0.028)]);
    }

    #[test]
    fn burn_and_dodge_take_the_clipping_marks_off_what_they_move_away_from_the_ends() {
        let before = [[65535u16; 3], [65535; 3], [0; 3], [0; 3], [30000; 3], [65535; 3], [20000; 3], [1000, 20000, 40000], [500; 3], [500; 3], [0, 0, 65535], [20000; 3], [0, 20000, 40000]];
        let after = [[50000u16; 3], [65400; 3], [30000; 3], [200; 3], [30000; 3], [65535; 3], [100; 3], [1000, 20000, 40000], [30000; 3], [900; 3], [0, 0, 48000], [20000; 3], [0, 30000, 50000]];
        let mut flags = vec![1u8, 1, 2, 2, 0, 1, 0, 0, 4, 4, 1, 4, 2];
        rework_clip_marks(&mut flags, &before, &after);
        assert_eq!(flags[0], 0, "a highlight that is burnt down is not a warning any more");
        assert_eq!(flags[1], 1, "a hardly visible burn leaves it");
        assert_eq!(flags[2], 0, "a shadow that is dodged up is not a warning any more");
        assert_eq!(flags[3], 2, "hardly moved: still cut off at black");
        assert_eq!(flags[4], 0, "unmarked stays unmarked");
        assert_eq!(flags[5], 1, "untouched stays marked");
        assert_eq!(flags[6], 0, "burnt into zone 0 is not a mark of the conversion: burn and dodge never adds one");
        assert_eq!(flags[7], 0);
        assert_eq!(flags[8], 0, "dodged out of zone 0: the mark goes");
        assert_eq!(flags[9], 4, "dodged a little but still in zone 0: the mark stays");
        assert_eq!(flags[10], 0, "a light that is clipped in blue only goes when its blue is burnt down, however little the lightness shows of it");
        assert_eq!(flags[11], 4, "a pixel that burn and dodge did not touch keeps its mark, also when sharpening had moved it out of zone 0");
        assert_eq!(flags[12], 2, "the channel that is cut off at black stays zero, so the mark stays");
        // a burn does not take a shadow mark off, a dodge does not take a highlight off
        let mut darker_shadow = vec![2u8];
        rework_clip_marks(&mut darker_shadow, &[[3000; 3]], &[[1000; 3]]);
        assert_eq!(darker_shadow[0] & 2, 2);
        let mut lighter_highlight = vec![1u8];
        rework_clip_marks(&mut lighter_highlight, &[[60000; 3]], &[[65535; 3]]);
        assert_eq!(lighter_highlight[0], 1);
    }

    #[test]
    fn burn_takes_the_zone_x_mark_off_what_it_burns_out_of_zone_x() {
        let bottom = zones::zone10_min() as u16;
        let grey = |v: u16| [v << 8; 3];
        let (deep, edge, out) = (grey(bottom + 6), grey(bottom + 3), grey(bottom - 20));
        // in zone X and burnt out of it / burnt down but still in it / not touched / cut off at white and burnt down but still in zone X
        let before = [deep, deep, deep, [65535u16; 3]];
        let after = [out, edge, deep, edge];
        let mut flags = vec![16u8, 16, 16, 1 | 16];
        rework_clip_marks(&mut flags, &before, &after);
        assert_eq!(flags[0], 0, "burnt out of zone X: the mark goes");
        assert_eq!(flags[1], 16, "burnt down a little but still in zone X: the mark stays");
        assert_eq!(flags[2], 16, "not touched: it keeps its mark");
        assert_eq!(flags[3], 16, "the cut-off at the white point goes, what still ends in zone X stays");
        // a dodge never puts a mark on
        let mut lighter = vec![0u8];
        rework_clip_marks(&mut lighter, &[grey(bottom - 20)], &[grey(bottom + 6)]);
        assert_eq!(lighter[0], 0);
    }

    #[test]
    fn the_clipping_of_a_preview_follows_burn_and_dodge() {
        let base = [0.6f32, 0.35, 0.15];
        let (w, h) = (400usize, 40usize);
        let scan = film_scan(w, h, base, 1.0);
        let cut = Cutout { buf: Cow::Owned(scan.data), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        // 5 % of the picture is cut off at each end: the lightest on the right, the thinnest on the left
        let plain = Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: true, tone: None, white_clip: -5.0, black_clip: -5.0, ..Settings::default() };
        let marks = |s: &Settings| { let m = measure_cut(&cut, s).expect("measured"); render_with(&cut, s, None, &m, true).expect("rendered").clip };
        let count = |c: &[u8], bit: u8, from: usize, to: usize| (0..h).flat_map(|y| (from..to).map(move |x| (x, y))).filter(|(x, y)| c[y * w + x] & bit != 0).count();
        let part = |x0: f32, x1: f32, ev: f32| Region { ev, feather: 0.0, smooth: 0.0, gap: 0.0, strokes: vec![vec![[x0, 3.0], [x1, 3.0], [x1, h as f32 - 3.0], [x0, h as f32 - 3.0], [x0, 3.0]]], ..Region::default() };
        let c = marks(&plain);
        let (hi, lo) = (count(&c, 1, 0, w), count(&c, 2, 0, w));
        assert!(hi > 5 * h && lo > 5 * h, "the conversion cuts off the ends: {hi} and {lo}");
        assert_eq!((count(&c, 1, 0, w / 2), count(&c, 2, w / 2, w)), (0, 0), "highlights lie on the right, shadows on the left");
        // the right half burnt down: the highlight warning is gone there, and the shadows on the left are as they were
        let burnt = marks(&Settings { dodge: vec![part(w as f32 / 2.0, w as f32 - 3.0, -1.0)], ..plain.clone() });
        assert!(count(&burnt, 1, 0, w) < hi / 4, "burnt down: {} of {hi}", count(&burnt, 1, 0, w));
        // what the conversion itself cut off stays known next to it (the hints about the measurement are about that)
        let with_burn = { let s = Settings { dodge: vec![part(w as f32 / 2.0, w as f32 - 3.0, -1.0)], ..plain.clone() }; let m = measure_cut(&cut, &s).expect("measured"); render_with(&cut, &s, None, &m, true).expect("rendered") };
        assert_eq!(count(&with_burn.clip_plain, 1, 0, w), hi, "the marks before burn and dodge");
        assert!(count(&with_burn.clip, 1, 0, w) < hi / 4);
        assert!(render_with(&cut, &plain, None, &measure_cut(&cut, &plain).expect("measured"), true).expect("rendered").clip_plain.is_empty(), "nothing to rework without a selection");
        assert_eq!(count(&burnt, 2, 0, w), lo);
        assert!(count(&burnt, 4, 0, w) <= count(&c, 4, 0, w), "a burn adds no marks: {} against {}", count(&burnt, 4, 0, w), count(&c, 4, 0, w));
        // light before the tone curve (the detail is really brought back there): the same
        let mut early = part(w as f32 / 2.0, w as f32 - 3.0, -1.0);
        early.before_curve = true;
        let burnt = marks(&Settings { dodge: vec![early], ..plain.clone() });
        assert!(count(&burnt, 1, 0, w) < hi / 4, "burnt down before the curve: {} of {hi}", count(&burnt, 1, 0, w));
        // the burn on the other half does not touch the highlights
        let elsewhere = marks(&Settings { dodge: vec![part(3.0, w as f32 / 2.0, -1.0)], ..plain.clone() });
        assert_eq!(count(&elsewhere, 1, 0, w), hi);
        // the left half dodged up: what ends in zone 0 and is lifted out of it is no longer marked; what the conversion cut off at the black
        // point is zero, and no dodge makes something of that, so it keeps its mark
        let dodged = marks(&Settings { dodge: vec![part(3.0, w as f32 / 2.0, 1.5)], ..plain.clone() });
        assert!(count(&dodged, 4, 0, w) < count(&c, 4, 0, w) * 3 / 4, "dodged up: {} of {}", count(&dodged, 4, 0, w), count(&c, 4, 0, w));
        assert_eq!(count(&dodged, 2, 0, w), lo);
        assert_eq!(count(&dodged, 1, 0, w), hi);
    }

    #[test]
    fn witclip_above_zero_recovers_the_lights_without_dulling_the_rest() {
        let base = [0.6f32, 0.35, 0.15];
        let (w, h) = (2000usize, 8usize);
        // a long ramp, and at the end a hot tail (1 % of the picture) that reaches beyond the measured white point
        let data = (0..w * h).map(|i| { let x = (i % w) as f32 / (w - 1) as f32; let e = if x < 0.99 { 1.0 + 5.0 * x / 0.99 } else { 6.0 + 3.0 * (x - 0.99) / 0.01 }; base.map(|b| b * 2f32.powf(-e)) }).collect();
        let cut = Cutout { buf: Cow::Owned(data), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        let at = |c: f32| render(&cut, &Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: true, tone: None, white_clip: c, ..Settings::default() }, None).expect("rendered");
        let (plain, recovered) = (at(0.0), at(3.0));
        let row = |p: &Positive, x: usize| p.px[(h / 2) * p.w + x][1];
        // the picture below the shoulder is not touched at all: this is not the old white point that flattened everything
        assert!((0..w * 7 / 10).all(|x| row(&plain, x) == row(&recovered, x)), "the lower part is as it was");
        // the lightest part is pushed down (never lighter), in order
        assert!((w * 7 / 10..w).all(|x| row(&recovered, x) <= row(&plain, x)));
        assert!((w * 7 / 10..w - 1).all(|x| row(&recovered, x + 1) >= row(&recovered, x)), "the order of the tones stays");
        assert!((w * 7 / 10..w).any(|x| row(&recovered, x) + 500 < row(&plain, x)), "something really goes down");
        // what lay beyond the white point was one flat white; now it keeps its steps, and stays below white
        let tail: Vec<u16> = (w - 6..w).map(|x| row(&plain, x)).collect();
        assert!(tail.iter().all(|v| *v == tail[0]), "clipped without recovery: {tail:?}");
        let kept: Vec<u16> = (w - 6..w).map(|x| row(&recovered, x)).collect();
        assert!(kept[5] > kept[0] + 20 && kept[5] < 65000, "with recovery the steps are there and below white: {kept:?}");
        // recovery is for the lights alone: a negative value moves nothing of the recovery, only the clipping
        let harder = at(-3.0);
        assert!(row(&harder, w - 1) >= row(&plain, w - 1));
    }

    #[test]
    fn zwartclip_above_zero_eases_up_only_the_darkest_tones() {
        let base = [0.6f32, 0.35, 0.15];
        let (w, h) = (2000usize, 8usize);
        let ramp = |x: usize| { let x = x as f32 / (w - 1) as f32; let e = 6.0 * x; base.map(|b| b * 2f32.powf(-e)) };
        let cut = Cutout { buf: Cow::Owned((0..w * h).flat_map(|_| 0..w).map(ramp).collect()), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        let settings = |c: f32| Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: true, tone: None, black_clip: c, black_level: 0.0, ..Settings::default() };
        let at = |c: f32| render(&cut, &settings(c), None).expect("rendered");
        let (plain, lifted) = (at(0.0), at(5.0));
        let row = |p: &Positive, x: usize| p.px[(h / 2) * p.w + x][1];
        let level = |p: &Positive, x: usize| (row(p, x) >> 8) as i32;
        // the picture above the knee is not touched at all: this is not the old black point that flattened everything
        let knee_level = (shadow_knee(5.0) * 255.0).ceil() as i32 + 2;
        let first_above = (0..w).find(|x| level(&plain, *x) > knee_level + 5).expect("a tone above the knee");
        assert!((first_above..w).all(|x| row(&plain, x) == row(&lifted, x)), "the upper part is as it was");
        // black is lighter by a few levels and zone I a little, never darker, and the order stays
        assert!(level(&plain, 0) == 0 && level(&lifted, 0) >= 10, "black comes up: {} -> {}", level(&plain, 0), level(&lifted, 0));
        assert!((0..first_above).all(|x| row(&lifted, x) >= row(&plain, x)));
        assert!((0..w - 1).all(|x| row(&lifted, x + 1) >= row(&lifted, x)), "the order of the tones stays");
        let zone_one = (0..w).find(|x| level(&plain, *x) >= 20).expect("zone I");
        assert!(level(&lifted, zone_one) > level(&plain, zone_one) && level(&lifted, zone_one) - level(&plain, zone_one) < 10, "zone I a little: {} -> {}", level(&plain, zone_one), level(&lifted, zone_one));
        // the warning follows: blue where the conversion cuts off at black, gone where the lift has made it clearly lighter
        let marks = |c: f32| { let s = Settings { black_clip: c, ..settings(c) }; let m = measure_cut(&cut, &s).expect("measured"); render_with(&cut, &s, None, &m, true).expect("rendered").clip };
        let count = |c: &[u8], bit: u8| (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|(x, y)| c[y * w + x] & bit != 0).count();
        let (cut_off, eased) = (marks(0.0), marks(5.0));
        let field = |flags: &[u8]| clip_field_from_flags(flags, w, h, w, (0.0, 0.0));
        assert!(count(&cut_off, 2) > 0 && count(&eased, 8) > 0, "cut off at black without the lift, lifted clear of black with it");
        assert!(field(&eased).shadows < field(&cut_off).shadows, "less blue with it: {} against {}", field(&eased).shadows, field(&cut_off).shadows);
        assert_eq!(field(&eased).point_shadows, field(&cut_off).point_shadows, "the measurement still counts what lies at the black point");
        assert_eq!(count(&cut_off, 1), count(&eased, 1), "the white side does not notice");
    }

    #[test]
    fn the_dng_reads_back_as_the_same_picture_in_linear_light_without_the_scanning_camera() {
        use lightcraft_film::color::srgb_decode;
        let (w, h) = (40usize, 24usize);
        let px: Vec<[u16; 3]> = (0..w * h).map(|i| { let x = (i % w) as u16; [x * 1500, 65535 - x * 1200, 20000 + (i / w) as u16 * 700] }).collect();
        let pos = Positive { w, h, px: px.clone(), gray: false, step: 1, clip: Vec::new(), clip_plain: Vec::new(), grade_middle: None };
        let meta = lightcraft_meta::Metadata { make: Some("Sony".into()), model: Some("ILCE-7RM5".into()), lens_model: Some("FE 90mm Macro".into()), focal_length: Some(90.0), title: Some("Hong Kong".into()), ..Default::default() };
        let dir = std::env::temp_dir().join(format!("negconvert-dng-{}", std::process::id()));
        let path = dng_path(&dir.join("scan.dng"), None);
        write_dng(&pos, &meta, &path).expect("written");
        assert!(path.exists() && !path.with_extension("dng.deel").exists(), "written under its own name, no half file left");
        let raw = lightcraft_raw::decode(&std::fs::read(&path).expect("read")).expect("a DNG that LightCraft's own reader opens");
        assert_eq!((raw.width, raw.height, raw.cpp, raw.cfa.is_none()), (w, h, 3, true), "LinearRaw RGB, no mosaic");
        // the scanning camera and lens are not in it (the lens is already corrected); what the user wrote about the picture is
        assert!(raw.metadata.model.as_deref() != Some("ILCE-7RM5") && raw.metadata.make.as_deref() != Some("Sony"), "{:?} {:?}", raw.metadata.make, raw.metadata.model);
        assert!(raw.metadata.lens_model.is_none() && raw.metadata.focal_length.is_none());
        assert_eq!(raw.metadata.title.as_deref(), Some("Hong Kong"));
        // the picture: linear light of the display values, to the precision of a half float
        let dev = raw.develop(lightcraft_raw::Method::Bilinear).expect("developed");
        for (p, q) in px.iter().zip(&dev.data) {
            for k in 0..3 {
                let want = srgb_decode(p[k] as f32 / 65535.0);
                assert!((q[k] - want).abs() <= want * 2e-3 + 2e-4, "{p:?} {q:?}");
            }
        }
        // a grey picture is three equal channels
        let grey = Positive { gray: true, px: px.iter().map(|c| [c[0]; 3]).collect(), ..pos };
        let gpath = dir.join("grijs.dng");
        write_dng(&grey, &meta, &gpath).expect("written");
        let gdev = lightcraft_raw::decode(&std::fs::read(&gpath).expect("read")).expect("decoded").develop(lightcraft_raw::Method::Bilinear).expect("developed");
        assert!(gdev.data.iter().all(|q| (q[0] - q[1]).abs() < 1e-6 && (q[1] - q[2]).abs() < 1e-6));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dng_that_negconvert_wrote_is_not_a_negative_to_convert_again() {
        assert!(is_negative_file(Path::new("/film/DSC0001.dng")) && is_negative_file(Path::new("/film/DSC0001.ARW")));
        assert!(!is_negative_file(Path::new("/film/DSC0001-positief.dng")) && !is_negative_file(Path::new("/film/DSC0001-Positief.DNG")), "its own output");
        // so a folder that holds the scans and the DNGs of an earlier run lists only the scans
        let dir = std::env::temp_dir().join(format!("negconvert-eigen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        for n in ["a.dng", "b.dng", "a-positief.dng"] { std::fs::write(dir.join(n), b"x").expect("file"); }
        let names: Vec<String> = film_files(&dir).iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
        assert_eq!(names, vec!["a.dng".to_string(), "b.dng".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_dng_goes_next_to_the_other_files_and_never_over_the_scan() {
        let scan = Path::new("/film/DSC0001.dng");
        assert_eq!(dng_path(scan, None), Path::new("/film/dng/DSC0001-positief.dng"));
        // even into the folder of the scan itself (an output folder given on the command line) the name differs from the scan's
        assert_ne!(dng_path(scan, Some(Path::new("/film"))), scan);
        let s = Settings { psd: true, tiff: true, dng: true, ..Settings::default() };
        let all = outputs_of(scan, None, &s);
        assert_eq!(all.len(), 3);
        assert!(all.contains(&dng_path(scan, None)));
        assert!(outputs_of(scan, None, &Settings { psd: false, tiff: false, dng: false, ..Settings::default() }).is_empty());
    }

    #[test]
    fn the_black_level_lifts_the_darkest_tones_and_keeps_white_and_the_order() {
        let original = vec![[0u16; 3], [1000, 2000, 3000], [30000; 3], [65535; 3]];
        let mut same = original.clone();
        lift_black(&mut same, 0.0);
        assert_eq!(same, original, "0 leaves the picture as it is");
        let mut lifted = original.clone();
        lift_black(&mut lifted, 14.0);
        let floor = (14.0f32 / 255.0 * 65535.0).round() as u16;
        assert_eq!(lifted[0], [floor; 3], "black lies at the floor");
        assert_eq!(lifted[3], [65535; 3], "white stays white");
        assert!(lifted.windows(2).all(|p| p[0][0] < p[1][0]), "the order of the tones stays");
        assert!(lifted[1][1] - lifted[1][0] > 0 && lifted[2][0] > original[2][0]);
        // nothing is lifted unless asked for
        assert_eq!(Settings::default().black_level, 0.0);
    }

    /// The value of tag `tag` in the first IFD of a TIFF (short or long values stored in the entry itself).
    fn tag(bytes: &[u8], tag: u16) -> Option<u32> {
        let le = &bytes[..2] == b"II";
        let u16_at = |o: usize| if le { u16::from_le_bytes([bytes[o], bytes[o + 1]]) } else { u16::from_be_bytes([bytes[o], bytes[o + 1]]) };
        let u32_at = |o: usize| if le { u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap()) } else { u32::from_be_bytes(bytes[o..o + 4].try_into().unwrap()) };
        let ifd = u32_at(4) as usize;
        (0..u16_at(ifd) as usize).find_map(|i| {
            let e = ifd + 2 + i * 12;
            (u16_at(e) == tag).then(|| if u16_at(e + 2) == 3 { u16_at(e + 8) as u32 } else { u32_at(e + 8) })
        })
    }

    fn ramp(w: usize, h: usize, gray: bool) -> Positive {
        let px = (0..w * h).map(|i| { let v = ((i % w) * 65535 / (w - 1)) as u16; if gray { [v, v, v] } else { [v, 65535 - v, v / 2] } }).collect();
        Positive { w, h, px, gray, step: 1, clip: Vec::new(), clip_plain: Vec::new(), grade_middle: None }
    }

    #[test]
    fn a_flat_tiff_is_16_bit_grey_with_zip_and_keeps_the_picture() {
        let (w, h) = (96usize, 40usize);
        let path = std::env::temp_dir().join(format!("negconvert-tiff-{}.tif", std::process::id()));
        write_tiff(&ramp(w, h, true), &path, TiffPacking::Zip, true).expect("write");
        let bytes = std::fs::read(&path).expect("read");
        let _ = std::fs::remove_file(&path);
        assert_eq!((tag(&bytes, 256), tag(&bytes, 257)), (Some(w as u32), Some(h as u32)), "size");
        assert_eq!(tag(&bytes, 258), Some(16), "bits per sample");
        assert_eq!(tag(&bytes, 277), Some(1), "one grey channel");
        assert_eq!(tag(&bytes, 262), Some(1), "black is zero");
        assert!(matches!(tag(&bytes, 259), Some(8 | 32946)), "ZIP (Deflate) compression: {:?}", tag(&bytes, 259));
        // it reads back as grey with all the steps of the ramp in the right order
        let d = lightcraft_codecs::decode(&bytes, lightcraft_codecs::DecodeOptions::default()).expect("decode");
        assert!(d.grayscale && d.bit_depth == 16);
        let row: Vec<f32> = (0..w).map(|x| d.image.data[x][1]).collect();
        assert!(row.windows(2).all(|p| p[1] > p[0]), "the ramp must stay a ramp");
    }

    #[test]
    fn zip_is_the_default_and_the_export_choice_is_not_kept_per_negative() {
        let d = Settings::default();
        assert_eq!((d.tiff_packing, d.tiff, d.psd, d.tiff_gray), (TiffPacking::Zip, false, true, false));
        let dir = std::env::temp_dir().join(format!("negconvert-pack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        // what earlier versions saved of the export is dropped...
        std::fs::write(settings_file(&dir), br#"{"versie":4,"negatieven":{"a.dng":{"right":true,"psd":false,"tiff":true,"tiff_packing":"Geen"}}}"#).expect("write");
        let a = load_settings(&dir).remove("a.dng").expect("a");
        assert!(a.right && a.psd && !a.tiff && a.tiff_packing == TiffPacking::Zip);
        // ...but from version 5 on it is read as it stands (the library and the command line use it)
        std::fs::write(settings_file(&dir), br#"{"versie":5,"negatieven":{"a.dng":{"tiff":true,"tiff_packing":"Lzw"}}}"#).expect("write");
        let a = load_settings(&dir).remove("a.dng").expect("a");
        assert!(a.tiff && a.tiff_packing == TiffPacking::Lzw);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_black_and_white_picture_is_three_channels_in_a_tiff_unless_grey_is_asked_for() {
        let path = std::env::temp_dir().join(format!("negconvert-tiffrgb-{}.tif", std::process::id()));
        write_tiff(&ramp(48, 20, true), &path, TiffPacking::Zip, false).expect("write");
        let bytes = std::fs::read(&path).expect("read");
        let _ = std::fs::remove_file(&path);
        assert_eq!((tag(&bytes, 277), tag(&bytes, 262)), (Some(3), Some(2)), "RGB");
        let d = lightcraft_codecs::decode(&bytes, lightcraft_codecs::DecodeOptions::default()).expect("decode");
        // the three channels are equal, as in the grey picture
        assert!(d.image.data.iter().take(48).all(|p| (p[0] - p[1]).abs() < 1e-6 && (p[1] - p[2]).abs() < 1e-6));
    }

    #[test]
    fn a_colour_tiff_has_three_channels_and_the_settings_choose_the_files() {
        let path = std::env::temp_dir().join(format!("negconvert-tiff3-{}.tif", std::process::id()));
        write_tiff(&ramp(32, 16, false), &path, TiffPacking::Lzw, false).expect("write");
        let lzw = std::fs::read(&path).expect("read");
        assert_eq!(tag(&lzw, 259), Some(5), "LZW");
        write_tiff(&ramp(32, 16, false), &path, TiffPacking::Geen, false).expect("write");
        assert_eq!(tag(&std::fs::read(&path).expect("read"), 259), Some(1), "no compression");
        let bytes = std::fs::read(&path).expect("read");
        let _ = std::fs::remove_file(&path);
        assert_eq!((tag(&bytes, 277), tag(&bytes, 262)), (Some(3), Some(2)));
        let input = Path::new("/negatieven/film_01.dng");
        let both = Settings { tiff: true, ..Settings::default() };
        let only = Settings { psd: false, tiff: true, ..Settings::default() };
        assert_eq!(outputs_of(input, None, &Settings::default()), [PathBuf::from("/negatieven/psd/film_01.psd")]);
        assert_eq!(outputs_of(input, None, &both), [PathBuf::from("/negatieven/psd/film_01.psd"), PathBuf::from("/negatieven/tiff/film_01.tif")]);
        assert_eq!(outputs_of(input, None, &only), [PathBuf::from("/negatieven/tiff/film_01.tif")]);
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn a_version_goes_before_the_extension_and_zero_is_the_plain_name() {
        assert_eq!(versioned(Path::new("/n/psd/film_01.psd"), 0), PathBuf::from("/n/psd/film_01.psd"));
        assert_eq!(versioned(Path::new("/n/psd/film_01.psd"), 1), PathBuf::from("/n/psd/film_01-1.psd"));
        assert_eq!(versioned(Path::new("/n/dng/film_01-positief.dng"), 12), PathBuf::from("/n/dng/film_01-positief-12.dng"));
        assert_eq!(versioned(Path::new("/n/een.punt.tif"), 2), PathBuf::from("/n/een.punt-2.tif"));
        assert_eq!(versioned(Path::new("naam"), 3), PathBuf::from("naam-3"));
    }

    #[test]
    fn the_free_version_is_the_first_one_where_none_of_the_files_exists() {
        let dir = std::env::temp_dir().join(format!("negconvert-version-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let (psd, tif) = (dir.join("neg.psd"), dir.join("neg.tif"));
        let both = [psd.clone(), tif.clone()];
        assert_eq!(free_version(&both), 0, "nothing there: the plain names");
        std::fs::write(&psd, b"x").expect("write");
        assert_eq!(free_version(&both), 1, "one of the two is there: the pair moves on together");
        std::fs::write(dir.join("neg-1.tif"), b"x").expect("write");
        assert_eq!(free_version(&both), 2, "version 1 is partly taken");
        std::fs::write(dir.join("neg-2.psd"), b"x").expect("write");
        std::fs::write(dir.join("neg-3.tif"), b"x").expect("write");
        assert_eq!(free_version(&both), 4);
        // the lowest free number is taken, so a gap (a version that was deleted) is filled again
        let _ = std::fs::remove_file(dir.join("neg-1.tif"));
        assert_eq!(free_version(&both), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod jpg_tests {
    use super::*;
    use zune_jpeg::{JpegDecoder, zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions}};

    /// A picture that runs from black to white from left to right, with some grain, so that the quality has something to do.
    fn grainy(w: usize, h: usize, gray: bool) -> Positive {
        let px = (0..w * h).map(|i| {
            let grain = (i.wrapping_mul(2_654_435_761) >> 7) % 3000;
            let v = ((i % w) * 62000 / (w - 1) + grain) as u16;
            if gray { [v, v, v] } else { [v, 65535 - v, v / 2] }
        }).collect();
        Positive { w, h, px, gray, step: 1, clip: Vec::new(), clip_plain: Vec::new(), grade_middle: None }
    }

    /// Size, number of channels in the file, and the pixels decoded as `out`.
    fn decode(bytes: &[u8], out: ColorSpace) -> (usize, usize, u8, Vec<u8>) {
        let mut d = JpegDecoder::new_with_options(ZCursor::new(bytes), DecoderOptions::default().jpeg_set_out_colorspace(out));
        let pixels = d.decode().expect("a JPEG");
        let info = d.info().expect("info");
        (info.width as usize, info.height as usize, info.components, pixels)
    }

    /// Whether `needle` is somewhere in `hay`.
    fn has(hay: &[u8], needle: &[u8]) -> bool { hay.windows(needle.len()).any(|w| w == needle) }

    #[test]
    fn every_file_carries_the_profile_that_says_what_its_values_are() {
        let dir = std::env::temp_dir().join(format!("negconvert-icc-{}", std::process::id()));
        for gray in [false, true] {
            let p = grainy(64, 48, gray);
            // the profile of three channels names itself sRGB, the profile of one is the grey one
            let (name, other) = if gray { (&b"negconvert grey, sRGB curve"[..], &b"sRGB (negconvert)"[..]) } else { (&b"sRGB (negconvert)"[..], &b"negconvert grey, sRGB curve"[..]) };
            let jpg = dir.join(format!("a{gray}.jpg"));
            write_jpg(&p, &jpg, 90).expect("jpg");
            let bytes = std::fs::read(&jpg).expect("read");
            assert!(has(&bytes, b"ICC_PROFILE\0") && has(&bytes, name) && !has(&bytes, other), "jpg, gray {gray}");
            let tif = dir.join(format!("a{gray}.tif"));
            write_tiff(&p, &tif, TiffPacking::Geen, gray).expect("tiff");
            let bytes = std::fs::read(&tif).expect("read");
            assert!(has(&bytes, name) && !has(&bytes, other), "tiff, gray {gray}");
            let psd = dir.join(format!("a{gray}.psd"));
            write_psd(&p, &psd).expect("psd");
            let bytes = std::fs::read(&psd).expect("read");
            assert!(has(&bytes, name) && !has(&bytes, other), "psd, gray {gray}");
            let layered = dir.join(format!("l{gray}.psd"));
            write_psd_layers(&p, &p.px, None, &[], &layered).expect("layered psd");
            let bytes = std::fs::read(&layered).expect("read");
            assert!(has(&bytes, name) && !has(&bytes, other), "layered psd, gray {gray}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_jpeg_is_8_bit_grey_for_black_and_white_and_rgb_for_colour() {
        let dir = std::env::temp_dir().join(format!("negconvert-jpg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("jpg").join("neg.jpg");
        let (w, h) = (128usize, 64usize);

        write_jpg(&grainy(w, h, true), &path, 95).expect("write, making the folder");
        let (dw, dh, channels, pixels) = decode(&std::fs::read(&path).expect("read"), ColorSpace::Luma);
        assert_eq!((dw, dh, channels), (w, h, 1));
        // the picture is the same: dark on the left, light on the right, to within the loss
        let source = grainy(w, h, true);
        let mean_error = pixels.iter().zip(&source.px).map(|(a, b)| (*a as f32 - b[0] as f32 / 257.0).abs()).sum::<f32>() / (w * h) as f32;
        assert!(mean_error < 2.0, "mean error {mean_error}");

        write_jpg(&grainy(w, h, false), &path, 95).expect("write over it");
        let (dw, dh, channels, pixels) = decode(&std::fs::read(&path).expect("read"), ColorSpace::RGB);
        assert_eq!((dw, dh, channels), (w, h, 3));
        let right = &pixels[(w - 3) * 3..(w - 3) * 3 + 3];
        assert!(right[0] > 200 && right[1] < 60, "red climbs to the right, green falls: {right:?}");

        assert_eq!(std::fs::read_dir(path.parent().expect("folder")).expect("list").count(), 1, "no half file is left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_higher_quality_gives_a_bigger_file_and_a_value_out_of_range_is_taken_to_the_nearest() {
        let dir = std::env::temp_dir().join(format!("negconvert-jpg-quality-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let picture = grainy(128, 128, true);
        let size = |quality: u8| {
            let path = dir.join(format!("{quality}.jpg"));
            write_jpg(&picture, &path, quality).expect("write");
            std::fs::read(path).expect("read")
        };
        assert!(size(30).len() < size(75).len() && size(75).len() < size(95).len());
        assert_eq!(size(0), size(1));
        assert_eq!(size(255), size(100));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_jpeg_goes_to_its_own_folder_and_counts_for_the_version_number() {
        let input = Path::new("/negatieven/film_01.dng");
        let only = Settings { psd: false, jpg: true, ..Settings::default() };
        assert_eq!(outputs_of(input, None, &only), [PathBuf::from("/negatieven/jpg/film_01.jpg")]);
        assert_eq!(versioned(&jpg_path(input, None), 2), PathBuf::from("/negatieven/jpg/film_01-2.jpg"));
        assert_eq!((Settings::default().jpg, Settings::default().jpg_quality), (false, DEFAULT_JPG_QUALITY));
    }
}

#[cfg(test)]
mod paper_render_tests {
    use super::*;

    #[test]
    fn multigrade_prints_the_negative_by_its_grade_and_the_other_sliders_come_on_top() {
        // a negative that runs from thin (left) to dense (right) over a density range of 1.1
        let (w, h) = (440usize, 40usize);
        let ramp: Vec<[f32; 3]> = (0..w * h).map(|i| [0.3 * 10f32.powf(-((i % w) as f32 / (w - 1) as f32) * 1.1); 3]).collect();
        let cut = Cutout { buf: Cow::Owned(ramp), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        let plain = Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: true, tone: Some("multigrade".into()), ..Settings::default() };
        assert_eq!((plain.grade, paper_grade_of(&plain), paper_gamma_of(&plain)), (DEFAULT_GRADE, Some(2.0), None));
        // the middle row of the print, in 0..255, and the density range that was measured
        let row = |s: &Settings| {
            let m = measure_cut(&cut, s).expect("measured");
            let p = render_with(&cut, s, None, &m, true).expect("rendered");
            (p.px[(h / 2) * w..(h / 2 + 1) * w].iter().map(|v| v[0] as f32 / 257.0).collect::<Vec<f32>>(), m.density_range())
        };
        let (two, range) = row(&plain);
        assert!((range - 1.1).abs() < 0.03, "range {range}");
        assert!((two[w / 2] - 136.0).abs() < 3.0, "middle {}", two[w / 2]);
        assert!(two[2] < 25.0 && two[w - 3] > 238.0, "grade 2 suits this negative: {} to {}", two[2], two[w - 3]);
        let (soft, _) = row(&Settings { grade: -1.0, ..plain.clone() });
        let (hard, _) = row(&Settings { grade: 5.0, ..plain.clone() });
        assert!((soft[w / 2] - two[w / 2]).abs() < 2.0 && (hard[w / 2] - two[w / 2]).abs() < 2.0, "the middle stays");
        assert!(soft[w / 4] > two[w / 4] && two[w / 4] > hard[w / 4], "shadows");
        assert!(soft[3 * w / 4] < two[3 * w / 4] && two[3 * w / 4] < hard[3 * w / 4], "highlights");

        // every other slider still does something
        let changes: [(&str, fn(&mut Settings)); 15] = [
            ("salgado", |s| s.salgado = 100.0), ("mccullin", |s| s.mccullin = 100.0), ("adams", |s| s.adams = 100.0),
            ("exposure", |s| s.exposure = 0.5), ("brightness", |s| s.brightness = 15.0), ("contrast", |s| s.contrast = 30.0), ("darks", |s| s.darks = 25.0),
            ("lights", |s| s.lights = 25.0), ("whites", |s| s.whites = 25.0), ("blacks", |s| s.blacks = 25.0), ("fade", |s| s.fade = 50.0),
            ("white clip below 0", |s| s.white_clip = -4.0), ("black clip below 0", |s| s.black_clip = -4.0), ("black level", |s| s.black_level = 20.0),
            ("zones", |s| s.zones[5] = 0.8),
        ];
        for (name, change) in changes {
            let mut s = Settings { grade: 0.0, ..plain.clone() };
            let before = row(&s).0;
            change(&mut s);
            let after = row(&s).0;
            assert!(before.iter().zip(&after).any(|(a, b)| (a - b).abs() > 2.0), "{name} changes the print");
        }
        let (strong, _) = row(&Settings { contrast: 50.0, ..plain.clone() });
        let (stronger, _) = row(&Settings { contrast: 100.0, ..plain.clone() });
        assert!(strong != stronger, "contrast goes on beyond 50");
        for (name, s) in [("witclip", Settings { white_clip: 4.0, ..plain.clone() }), ("zwartclip", Settings { black_clip: 4.0, ..plain.clone() })] {
            assert!(row(&s).0.iter().zip(&two).any(|(a, b)| (a - b).abs() > 1.0), "{name} above 0 changes the print");
        }

        // light before the tone curve is light on the paper: burning a stop there is printing that part a stop darker
        let (x0, x1, y1) = (w as f32 / 2.0, w as f32 - 3.0, h as f32 - 3.0);
        let part = Region { ev: -1.0, before_curve: true, feather: 0.0, smooth: 0.0, gap: 0.0, strokes: vec![vec![[x0, 3.0], [x1, 3.0], [x1, y1], [x0, y1], [x0, 3.0]]], ..Region::default() };
        let (burnt, _) = row(&Settings { dodge: vec![part.clone()], ..plain.clone() });
        let (darker, _) = row(&Settings { exposure: -1.0, ..plain.clone() });
        assert!((burnt[3 * w / 4] - darker[3 * w / 4]).abs() < 1.0, "{} against {}", burnt[3 * w / 4], darker[3 * w / 4]);
        assert!((burnt[w / 4] - two[w / 4]).abs() < 0.01);

        // another grade for a part is printing that part on that grade: the same as the whole picture on it, in that part only
        let on_grade = |grade: Option<f32>| Region { grade, feather: 0.0, smooth: 0.0, gap: 0.0, strokes: part.strokes.clone(), ..Region::default() };
        let (part_hard, _) = row(&Settings { dodge: vec![on_grade(Some(5.0))], ..plain.clone() });
        for x in [3 * w / 4, w - 20] { assert!((part_hard[x] - hard[x]).abs() < 1.0, "x {x}: {} against {}", part_hard[x], hard[x]); }
        assert!((part_hard[w / 4] - two[w / 4]).abs() < 0.01, "the rest keeps the grade of the picture");
        assert!(part_hard[3 * w / 4] > two[3 * w / 4] + 3.0, "harder paper in the highlights");
        let (part_soft, _) = row(&Settings { dodge: vec![on_grade(Some(-1.0))], ..plain.clone() });
        assert!(part_soft[3 * w / 4] < two[3 * w / 4] - 3.0, "softer paper in the highlights");
        // right at the edge of the selection the grades meet in the middle tone, which stays put on every grade
        assert!((part_hard[w / 2 + 2] - hard[w / 2 + 2]).abs() < 1.5 && (part_hard[w / 2 - 2] - two[w / 2 - 2]).abs() < 0.01, "{} {}", part_hard[w / 2 + 2], hard[w / 2 + 2]);
        // the grade of the picture itself, or none, changes nothing; the light of the selection comes on top of its grade
        for same in [Some(2.0), Some(2.2), None] { assert_eq!(row(&Settings { dodge: vec![on_grade(same)], ..plain.clone() }).0, two, "{same:?}"); }
        let mut hard_and_dark = on_grade(Some(5.0));
        hard_and_dark.ev = -1.0;
        let (both, _) = row(&Settings { dodge: vec![hard_and_dark], ..plain.clone() });
        assert!(both[3 * w / 4] < part_hard[3 * w / 4] - 3.0, "burnt as well as harder: {} against {}", both[3 * w / 4], part_hard[3 * w / 4]);
        // a grade of its own does not exist without the paper: colour output, and Linear + Gamma, print the selection as they do without
        let no_paper = Settings { tone: None, ..plain.clone() };
        assert_eq!(region_grade(&Settings { dodge: vec![on_grade(Some(5.0))], ..no_paper.clone() }, &on_grade(Some(5.0))), None);
        assert_eq!(region_grade(&plain, &on_grade(Some(5.0))), Some(5.0));
        assert_eq!(row(&Settings { dodge: vec![on_grade(Some(5.0))], ..no_paper.clone() }).0, row(&no_paper).0);

        // there is no colour on this paper: colour output is as without a chosen profile (the preset's own), whatever the grade
        let colour = |tone: Option<&str>| row(&Settings { gray: false, tone: tone.map(Into::into), grade: 5.0, ..plain.clone() }).0;
        assert_eq!(colour(Some("multigrade")), colour(None));

        // the graph shows the paper
        let graph = |grade: f32| tone_curve(&Settings { grade, ..plain.clone() }, 11, Some(1.1), None, None);
        let (a, b) = (graph(0.0), graph(4.0));
        assert!(a[1] > b[1] && a[9] < b[9] && (a[5] - b[5]).abs() < 0.005);

        // the grade is kept with the other settings of a negative
        let dir = std::env::temp_dir().join(format!("negconvert-grade-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let kept = Settings { grade: -1.0, ..plain.clone() };
        save_settings(&dir, &std::collections::HashMap::from([("a.dng".to_string(), kept.clone())])).expect("save");
        assert_eq!(load_settings(&dir).remove("a.dng"), Some(kept));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod gamma_grade_tests {
    use super::*;

    #[test]
    fn the_picture_without_retouch_matches_the_retouched_one_wherever_nothing_was_repaired() {
        // two negatives that differ in one block, large enough to move the middle of the picture
        let (w, h) = (300usize, 200usize);
        let ramp: Vec<[f32; 3]> = (0..w * h).map(|i| [0.3 * 10f32.powf(-((i % w) as f32 / (w - 1) as f32) * 1.1); 3]).collect();
        let block = |i: usize| i % w < 60 && i / w < 150;
        let repaired: Vec<[f32; 3]> = ramp.iter().enumerate().map(|(i, p)| if block(i) { [0.03; 3] } else { *p }).collect();
        let cut_of = |buf: Vec<[f32; 3]>| Cutout { buf: Cow::Owned(buf), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        let (with, without) = (cut_of(repaired), cut_of(ramp));
        let s = Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: true, tone: None, gamma_grade: 5.0, ..Settings::default() };
        let measured = measure_cut(&with, &s).expect("measured");
        let (retouched, _) = render_full(&with, &s, None, &measured, false, false).expect("rendered");
        let own = render_full(&without, &s, None, &measured, false, false).expect("rendered").0;
        assert!((own.grade_middle.unwrap() - retouched.grade_middle.unwrap()).abs() > 0.01, "the block moves the middle");
        let (matched, _) = render_round(&without, &s, None, &measured, false, false, retouched.grade_middle, None).expect("rendered");
        assert!((0..w * h).filter(|i| !block(*i)).all(|i| matched.px[i] == retouched.px[i]), "only the repair differs");
        assert!((0..w * h).filter(|i| !block(*i)).any(|i| own.px[i] != retouched.px[i]));
    }

    #[test]
    fn the_black_film_edge_does_not_count_for_the_middle_of_the_picture() {
        let (w, h) = (300usize, 200usize);
        let inner = |i: usize| (30..270).contains(&(i % w)) && (20..180).contains(&(i / w));
        // the picture, with a tenth of black film edge (clear film, thin) on every side
        let buf: Vec<[f32; 3]> = (0..w * h).map(|i| if inner(i) { [0.3 * 10f32.powf(-((i % w) as f32 - 30.0) / 239.0 * 1.1); 3] } else { [0.32; 3] }).collect();
        let cut_with = |edge: f32| Cutout { buf: Cow::Owned(buf.clone()), cw: w, ch: h, base: None, framed: true, geom: None, note: String::new(), film_edge: (edge, edge) };
        let s = Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: true, tone: None, gamma_grade: 4.0, ..Settings::default() };
        let middle = |cut: &Cutout| render_with(cut, &s, None, &measure_cut(cut, &s).expect("measured"), true).expect("rendered").grade_middle.expect("a middle");
        assert!(middle(&cut_with(0.1)) > middle(&cut_with(0.0)) + 0.02, "without the edge the middle is lighter");
    }

    #[test]
    fn the_grade_on_linear_plus_gamma_turns_round_the_middle_of_the_picture_and_grade_2_changes_nothing() {
        // a mostly dark picture: far more thin negative than dense, so the middle of the picture lies well below middle grey
        let (w, h) = (440usize, 200usize);
        let ramp: Vec<[f32; 3]> = (0..w * h).map(|i| [0.3 * 10f32.powf(-((i % w) as f32 / (w - 1) as f32).powi(3) * 1.1); 3]).collect();
        let cut = Cutout { buf: Cow::Owned(ramp), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        // no profile chosen (a grey negative saved before Multigrade was the start) is Linear + Gamma
        let plain = Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: true, tone: None, ..Settings::default() };
        assert_eq!((plain.tone.as_deref(), gamma_grade_of(&plain), paper_grade_of(&plain)), (None, Some(2.0), None));
        let picture = |s: &Settings, edge: Option<usize>| render_with(&cut, s, edge, &measure_cut(&cut, s).expect("measured"), true).expect("rendered");
        let row = |s: &Settings| picture(s, None).px[(h / 2) * w..(h / 2 + 1) * w].iter().map(|v| v[0] as f32 / 65535.0).collect::<Vec<f32>>();
        let two = row(&plain);
        assert_eq!(picture(&plain, None).grade_middle, None);
        let chosen = Settings { tone: Some("linear_gamma".into()), ..plain.clone() };
        assert_eq!(row(&chosen), two);
        // the median of the grade 2 picture (the rows are all alike, so that of one row): the row rises, so it is its middle value
        let median = two[w / 2];
        assert!(median < zones::mid_grey() - 0.15, "a dark picture: {median}");
        for grade in [-1.0, 0.0, 4.0, 5.0] {
            let s = Settings { gamma_grade: grade, ..plain.clone() };
            let middle = picture(&s, None).grade_middle.expect("a middle");
            assert!((middle - median).abs() < 0.006, "the middle of the picture, grade {grade}: {middle} against {median}");
            // a reduced picture turns round the same middle
            assert_eq!(picture(&s, Some(100)).grade_middle, Some(middle));
            let graded = row(&s);
            let curve = paper::grade_curve(grade, middle).expect("a curve");
            assert!(two.iter().zip(&graded).all(|(a, b)| (zone_curve_at(&curve, *a) - b).abs() < 2e-3), "grade {grade}");
            assert!((graded[w / 2] - median).abs() < 0.012, "the middle stays, grade {grade}: {} against {median}", graded[w / 2]);
            let harder = grade > 2.0;
            assert!((graded[w / 8] < two[w / 8]) == harder && (graded[7 * w / 8] > two[7 * w / 8]) == harder, "grade {grade}");
            assert_eq!(row(&Settings { gamma_grade: grade, ..chosen.clone() }), graded);
        }
        // the grade of the Multigrade paper is another setting: a negative saved with one keeps its picture
        assert_eq!(row(&Settings { grade: -1.0, ..plain.clone() }), two);
        let old: Settings = serde_json::from_str(r#"{"grade":-1.0}"#).expect("settings");
        assert_eq!((old.grade, old.gamma_grade), (-1.0, DEFAULT_GRADE));
        // the zones come after the grade
        let mut zones_up = [0.0; ZONES];
        zones_up[3] = 0.8;
        let graded = Settings { gamma_grade: 4.0, ..plain.clone() };
        assert!(row(&Settings { zones: zones_up, ..graded.clone() }) != row(&graded));
        // other profiles and colour output do not know it
        for s in [Settings { tone: Some("linear".into()), ..plain.clone() }, Settings { tone: Some("lab_standard".into()), ..plain.clone() }, Settings { tone: Some("multigrade".into()), ..plain.clone() }, Settings { gray: false, tone: Some("linear_gamma".into()), ..plain.clone() }, Settings { gray: false, ..plain.clone() }] {
            assert_eq!(gamma_grade_of(&s), None);
            assert_eq!(row(&Settings { gamma_grade: 5.0, ..s.clone() }), row(&s), "{:?}, grey {}", s.tone, s.gray);
        }
        // light before the tone curve goes through the same grade (round the middle of the picture as it was before burn and dodge)
        let (x0, x1, y1) = (w as f32 / 2.0, w as f32 - 3.0, h as f32 - 3.0);
        let part = Region { ev: -1.0, before_curve: true, feather: 0.0, smooth: 0.0, gap: 0.0, strokes: vec![vec![[x0, 3.0], [x1, 3.0], [x1, y1], [x0, y1], [x0, 3.0]]], ..Region::default() };
        let burnt = row(&Settings { dodge: vec![part], ..graded.clone() });
        let burnt_two = row(&Settings { dodge: vec![Region { ev: -1.0, before_curve: true, feather: 0.0, smooth: 0.0, gap: 0.0, strokes: vec![vec![[x0, 3.0], [x1, 3.0], [x1, y1], [x0, y1], [x0, 3.0]]], ..Region::default() }], ..plain.clone() });
        let curve = paper::grade_curve(4.0, picture(&graded, None).grade_middle.expect("a middle")).expect("a curve");
        assert!((burnt[3 * w / 4] - zone_curve_at(&curve, burnt_two[3 * w / 4])).abs() < 4e-3);
        // the graph shows it, round the middle it is given
        let graph = |grade: f32, middle: Option<f32>| tone_curve(&Settings { gamma_grade: grade, ..plain.clone() }, 101, None, middle, None);
        assert!(graph(4.0, None)[20] < graph(2.0, None)[20] && graph(4.0, None)[80] > graph(2.0, None)[80] && graph(0.0, None)[20] > graph(2.0, None)[20]);
        assert!(graph(4.0, Some(0.2))[40] > graph(4.0, Some(0.7))[40]);
    }
}

#[cfg(test)]
mod blank_tests {
    use super::*;

    const BASE: [f32; 3] = [0.6, 0.35, 0.15];

    /// A frame of `w` x `h` with one density above the film base everywhere, and grain of about ±6 % on top.
    fn flat_frame(w: usize, h: usize, above_base: f32) -> Vec<[f32; 3]> {
        (0..w * h).map(|i| {
            let r = ((i as u64).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 40) as f32 / (1u64 << 24) as f32;
            let grain = 1.0 + 0.12 * (r - 0.5);
            BASE.map(|b| b * 10f32.powf(-above_base) * grain)
        }).collect()
    }

    fn settings(tone: Option<&str>, film_base: Option<[f32; 3]>) -> Settings {
        Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: true, tone: tone.map(Into::into), film_base, ..Settings::default() }
    }

    fn print(buf: Vec<[f32; 3]>, w: usize, h: usize, s: &Settings) -> (Measured, Vec<u8>) {
        let cut = Cutout { buf: Cow::Owned(buf), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        let m = measure_cut(&cut, s).expect("measured");
        let p = render_with(&cut, s, None, &m, true).expect("rendered");
        (m, p.px.iter().map(|q| (q[0] >> 8) as u8).collect())
    }

    #[test]
    fn a_blank_negative_prints_black_like_the_film_edge_on_every_profile() {
        let (w, h) = (300usize, 200usize);
        let zone0 = zones::zone0_max();
        for tone in [Some("multigrade"), None, Some("linear_gamma"), Some("lab_standard")] {
            let (m, v) = print(flat_frame(w, h, 0.0), w, h, &settings(tone, Some(BASE)));
            assert!(m.is_blank() && m.density_range() == 0.0, "{tone:?}: blank");
            let most = v.iter().filter(|x| **x <= zone0).count() as f32 / v.len() as f32;
            assert!(most > 0.999, "{tone:?}: {:.1} % of the picture is in zone 0 (up to {zone0}), the middle is {}", most * 100.0, { let mut s = v.clone(); s.sort(); s[s.len() / 2] });
        }
    }

    #[test]
    fn a_blank_negative_is_measured_against_the_film_base_so_without_one_it_stays_as_it_was() {
        let (w, h) = (300usize, 200usize);
        // no film base known: nothing says it is clear film, it is printed round its own middle as before (middle grey on Multigrade)
        let (m, v) = print(flat_frame(w, h, 0.0), w, h, &settings(Some("multigrade"), None));
        assert!(!m.is_blank());
        let mut sorted = v.clone();
        sorted.sort();
        assert!((sorted[sorted.len() / 2] as i32 - 136).abs() < 8, "middle {}", sorted[sorted.len() / 2]);
        // film base known, but the frame lies well above it (an evenly lit wall, a grey card): a picture, centred as before
        let (m, v) = print(flat_frame(w, h, 0.8), w, h, &settings(Some("multigrade"), Some(BASE)));
        assert!(!m.is_blank());
        let mut sorted = v.clone();
        sorted.sort();
        assert!((sorted[sorted.len() / 2] as i32 - 136).abs() < 8, "middle {}", sorted[sorted.len() / 2]);
    }

    #[test]
    fn a_picture_is_never_taken_for_a_blank_negative() {
        // a ramp from the thinnest part (clear film) to a density range of 1.1, as the Multigrade tests use
        let (w, h) = (440usize, 40usize);
        let ramp: Vec<[f32; 3]> = (0..w * h).map(|i| BASE.map(|b| b * 10f32.powf(-((i % w) as f32 / (w - 1) as f32) * 1.1))).collect();
        let (m, _) = print(ramp, w, h, &settings(Some("multigrade"), Some(BASE)));
        assert!(!m.is_blank() && (m.density_range() - 1.1).abs() < 0.05, "range {}", m.density_range());
        // the ends of a normal negative and the rule for blank
        let (thin, dense) = paper::typical_ends(BASE);
        assert!((paper::density(dense) - paper::density(thin) - paper::TYPICAL_RANGE).abs() < 1e-4);
        assert!((paper::density(thin) - paper::density(BASE) - paper::TYPICAL_ABOVE_BASE).abs() < 1e-4);
        assert!(!paper::is_blank(thin, dense, BASE));
        assert!(paper::is_blank(BASE, BASE.map(|b| b * 0.9), BASE));
        assert!(!paper::is_blank(BASE.map(|b| b * 0.2), BASE.map(|b| b * 0.19), BASE), "a flat frame far above the base is not clear film");
    }
}

#[cfg(test)]
mod fixed_ends_tests {
    use super::*;

    const BASE: [f32; 3] = [0.6, 0.35, 0.15];

    /// A frame of `w` x `h`: the first tenth is clear film (the film base), then the density rises evenly from `thin` to `dense` above it.
    fn frame_from(w: usize, h: usize, thin: f32, dense: f32) -> Vec<[f32; 3]> {
        (0..w * h).map(|i| {
            let x = (i % w) as f32 / (w - 1) as f32;
            let d = if x < 0.1 { 0.0 } else { thin + (x - 0.1) / 0.9 * (dense - thin) };
            BASE.map(|b| b * 10f32.powf(-d))
        }).collect()
    }

    fn frame(w: usize, h: usize, dense: f32) -> Vec<[f32; 3]> { frame_from(w, h, 0.0, dense) }

    fn settings(fixed: bool, grade: f32, film_base: Option<[f32; 3]>) -> Settings {
        // (the channels of these pictures are the film base's multiples already; this module is about the ends, not about making channels agree)
        Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: true, tone: Some("multigrade".into()), grade, fixed_ends: fixed, film_base, mono: false, ..Settings::default() }
    }

    /// The middle row of the print in 0..255, and whether the measurement has fixed ends.
    fn row(buf: Vec<[f32; 3]>, w: usize, h: usize, s: &Settings) -> (Vec<u8>, bool) {
        let cut = Cutout { buf: Cow::Owned(buf), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        let m = measure_cut(&cut, s).expect("measured");
        let p = render_with(&cut, s, None, &m, true).expect("rendered");
        (p.px[(h / 2) * w..(h / 2 + 1) * w].iter().map(|q| (q[0] >> 8) as u8).collect(), m.has_fixed_ends())
    }

    #[test]
    fn without_the_ends_fixed_brightness_still_leaves_the_ends_of_the_picture_where_they_are() {
        // Multigrade without the fixed ends (the default): the print runs from what the paper gives for the thinnest to what it gives for the densest
        // part, and brightness (a power) used to move both, as exposure does
        let (w, h) = (500usize, 20usize);
        for grade in [0.0f32, 2.0, 3.5] {
            let (plain, fixed) = row(frame(w, h, 1.2), w, h, &settings(false, grade, Some(BASE)));
            assert!(!fixed);
            for brightness in [-30.0f32, 30.0] {
                let (b, _) = row(frame(w, h, 1.2), w, h, &Settings { brightness, ..settings(false, grade, Some(BASE)) });
                // (the clear film is the thinnest end; a little beyond it a power with a bend is steep, as it is on every profile)
                let (thin, dense) = (10usize, w - 1);
                assert!((b[thin] as i32 - plain[thin] as i32).abs() <= 3 && (b[dense] as i32 - plain[dense] as i32).abs() <= 3,
                    "grade {grade}, brightness {brightness}: ends {} {} against {} {}", b[thin], b[dense], plain[thin], plain[dense]);
                let mid = (plain[thin] as i32 + plain[dense] as i32) / 2;
                let at = (60..=dense).min_by_key(|i| (plain[*i] as i32 - mid).abs()).unwrap();
                assert!((b[at] > plain[at]) == (brightness > 0.0) && (b[at] as i32 - plain[at] as i32).abs() > 8, "grade {grade}, brightness {brightness}: {} against {}", b[at], plain[at]);
            }
        }
    }

    #[test]
    fn with_the_ends_fixed_the_film_base_is_black_and_the_densest_part_white_on_every_grade() {
        let (w, h) = (500usize, 20usize);
        for grade in [-1.0f32, 0.0, 2.0, 3.5, 5.0] {
            let (v, fixed) = row(frame(w, h, 1.5), w, h, &settings(true, grade, Some(BASE)));
            assert!(fixed);
            assert_eq!(v[10], 0, "grade {grade}: the clear film is black");
            assert_eq!(*v.last().unwrap(), 255, "grade {grade}: the densest part is white");
            assert!(v.windows(2).all(|p| p[1] >= p[0]), "grade {grade}: the order of the tones stays");
            // brightness curves the tones in between and leaves the ends where they are
            for brightness in [-30.0f32, 30.0] {
                let (b, _) = row(frame(w, h, 1.5), w, h, &Settings { brightness, ..settings(true, grade, Some(BASE)) });
                assert_eq!((b[10], *b.last().unwrap()), (0, 255), "grade {grade}, brightness {brightness}");
                assert!((b[w / 2] > v[w / 2]) == (brightness > 0.0) && (b[w / 2] as i32 - v[w / 2] as i32).abs() > 10, "grade {grade}, brightness {brightness}: {} against {}", b[w / 2], v[w / 2]);
            }
        }
        // without the fixed ends the softest grade falls short of black and white on a range that is more than it holds, and the film base
        // does not play a part in the print
        let (free, fixed) = row(frame(w, h, 1.0), w, h, &settings(false, -1.0, Some(BASE)));
        assert!(!fixed && (free[10] > 3 || *free.last().unwrap() < 252), "{} {}", free[10], free.last().unwrap());
        // exposure still makes everything lighter: the clear film is no longer black
        let (lighter, _) = row(frame(w, h, 1.5), w, h, &Settings { exposure: 1.0, ..settings(true, 2.0, Some(BASE)) });
        assert!(lighter[10] > 3, "{}", lighter[10]);
    }

    #[test]
    fn a_flat_negative_is_not_printed_grey_with_its_black_at_the_film_base() {
        // the picture lies between 0.4 and 1.0 above the film base: all of it is "grey" in the negative, and wants a hard grade
        let (w, h) = (500usize, 20usize);
        let cut = |dense: f32| Cutout { buf: Cow::Owned(frame_from(w, h, 0.4, dense)), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
        // (the clear film is in the border that is left out of the measuring, as the film edge is)
        let s = Settings { border: Some(11.0), ..settings(true, 2.0, Some(BASE)) };
        let m = measure_cut(&cut(1.0), &s).expect("measured");
        // black a step below the thinnest part of the picture; the range is the picture's own, a step more: the grade is a hard one
        assert!((m.density_range() - 0.62).abs() < 0.03, "range {}", m.density_range());
        let grade = advised_grade(m.density_range());
        assert!(grade >= 3.5, "grade {grade}");
        let (v, fixed) = row(frame_from(w, h, 0.4, 1.0), w, h, &Settings { grade, ..s.clone() });
        assert!(fixed);
        assert_eq!(v[10], 0, "the clear film is black");
        assert!(v[(0.1 * w as f32) as usize + 8] < 45, "the shadows of the picture are dark, not grey: {}", v[(0.1 * w as f32) as usize + 8]);
        assert_eq!(*v.last().unwrap(), 255);
        // with black at the film base the same picture is grey
        let (grey, _) = row(frame_from(w, h, 0.4, 1.0), w, h, &Settings { grade, fixed_ends: false, ..s.clone() });
        assert!(grey[(0.1 * w as f32) as usize + 8] > v[(0.1 * w as f32) as usize + 8], "{} against {}", grey[(0.1 * w as f32) as usize + 8], v[(0.1 * w as f32) as usize + 8]);
    }

    #[test]
    fn the_ends_are_fixed_only_when_the_film_base_is_known() {
        let (w, h) = (300usize, 20usize);
        let (_, fixed) = row(frame(w, h, 1.5), w, h, &settings(true, 2.0, None));
        assert!(!fixed, "without a film base there is nothing to fix black to");
        // a negative that is not blank and was never given the setting is as it was
        let (a, _) = row(frame(w, h, 1.5), w, h, &settings(false, 2.0, Some(BASE)));
        let (b, _) = row(frame(w, h, 1.5), w, h, &settings(false, 2.0, None));
        assert_eq!(a, b);
        assert!(!Settings::default().fixed_ends);
        let old: Settings = serde_json::from_str(r#"{"grade":3.0}"#).expect("settings");
        assert!(!old.fixed_ends && old.grade == 3.0);
    }

    /// The graph of the tone curve must show what the conversion does: for a ramp negative, the value the graph gives at the density of a pixel
    /// is the value of that pixel in the print, whatever sliders are touched.
    #[test]
    fn the_tone_curve_in_the_window_shows_what_the_conversion_does() {
        let (w, h) = (500usize, 20usize);
        let buf = frame(w, h, 1.5);
        let cases: Vec<(&str, Settings)> = vec![
            ("plain", settings(true, 2.0, Some(BASE))),
            ("grade 4", settings(true, 4.0, Some(BASE))),
            ("brightness +40", Settings { brightness: 40.0, ..settings(true, 2.0, Some(BASE)) }),
            ("brightness -80 (beyond 50)", Settings { brightness: -80.0, ..settings(true, 1.0, Some(BASE)) }),
            ("brightness +100", Settings { brightness: 100.0, ..settings(true, 0.0, Some(BASE)) }),
            ("exposure +0.6", Settings { exposure: 0.6, ..settings(true, 2.0, Some(BASE)) }),
            ("exposure -0.8", Settings { exposure: -0.8, ..settings(true, 2.0, Some(BASE)) }),
            ("contrast, darks, lights, whites, blacks", Settings { contrast: 30.0, darks: 20.0, lights: -15.0, whites: 15.0, blacks: 20.0, ..settings(true, 2.0, Some(BASE)) }),
            ("contrast beyond 50", Settings { contrast: 80.0, ..settings(true, 2.0, Some(BASE)) }),
            ("fade and glow", Settings { fade: 40.0, glow: 30.0, soft_highs: 30.0, soft_lows: 30.0, ..settings(true, 2.0, Some(BASE)) }),
            ("a zone", Settings { zones: { let mut z = [0.0; ZONES]; z[3] = 0.8; z[7] = -0.6; z }, ..settings(true, 2.0, Some(BASE)) }),
            ("black level", Settings { black_level: 14.0, ..settings(true, 2.0, Some(BASE)) }),
            ("Witclip below 0", Settings { white_clip: -3.0, ..settings(true, 2.0, Some(BASE)) }),
            ("Zwartclip below 0", Settings { black_clip: -3.0, ..settings(true, 2.0, Some(BASE)) }),
            ("Witclip above 0", Settings { white_clip: 3.0, ..settings(true, 2.0, Some(BASE)) }),
            ("Zwartclip above 0", Settings { black_clip: 3.0, ..settings(true, 2.0, Some(BASE)) }),
            ("everything", Settings { brightness: 25.0, exposure: 0.3, contrast: 20.0, black_level: 10.0, black_clip: 2.0, white_clip: 1.0, ..settings(true, 3.0, Some(BASE)) }),
        ];
        for (name, s) in cases {
            let cut = Cutout { buf: Cow::Owned(buf.clone()), cw: w, ch: h, base: None, framed: false, geom: None, note: String::new(), film_edge: (0.0, 0.0) };
            let m = measure_cut(&cut, &s).expect("measured");
            let p = render_with(&cut, &s, None, &m, true).expect("rendered");
            let (range, black) = (m.density_range(), m.black_density().expect("fixed ends"));
            let curve = tone_curve(&s, 801, Some(range), None, Some(m.clip_ends()));
            let at = |x: f32| { let p = x.clamp(0.0, 1.0) * 800.0; let i = (p as usize).min(799); curve[i] + (curve[i + 1] - curve[i]) * (p - i as f32) };
            let worst = (60..w).step_by(7).map(|x| {
                let shown = at((paper::density(buf[(h / 2) * w + x]) - black) / range);
                let made = p.px[(h / 2) * w + x][0] as f32 / 65535.0;
                (shown - made).abs()
            }).fold(0.0f32, f32::max);
            assert!(worst < 0.012, "{name}: the graph is off by {worst} ({:.1} of 255)", worst * 255.0);
        }
        // and what is touched really shows in it (the test above would pass for a graph that ignores the sliders only if the sliders did nothing)
        let graph = |s: &Settings| tone_curve(s, 101, Some(1.4), None, None);
        let plain = graph(&settings(true, 2.0, Some(BASE)));
        assert!(graph(&Settings { brightness: 40.0, ..settings(true, 2.0, Some(BASE)) })[50] > plain[50] + 0.05);
        assert!(graph(&Settings { brightness: -80.0, ..settings(true, 2.0, Some(BASE)) })[50] < plain[50] - 0.1);
        assert!(graph(&Settings { exposure: 0.6, ..settings(true, 2.0, Some(BASE)) })[30] > plain[30] + 0.03);
        assert!(graph(&Settings { black_level: 14.0, ..settings(true, 2.0, Some(BASE)) })[0] > 0.04);
    }

    #[test]
    fn the_sky_does_not_count_for_the_middle_tone_of_a_picture() {
        // land: densities 0.2 to 0.8 (the negative's thin to middle part); sky: dense, 1.4
        let land = |n: usize| (0..n).map(move |i| (0.2 + 0.6 * i as f32 / n as f32, false));
        let sky = |n: usize| (0..n).map(|_| (1.4f32, true));
        // half of it sky: the land alone sets the middle, and the share that was left out is known
        let samples: Vec<(f32, bool)> = land(500).chain(sky(500)).collect();
        let (middle, left_out) = middle_density(&samples);
        assert!((middle - 0.5).abs() < 0.01 && (left_out - 0.5).abs() < 1e-6, "{middle} {left_out}");
        // with the sky counted the middle would be the sky's (and a Brightness for middle grey would darken all of it)
        let all: Vec<f32> = samples.iter().map(|s| s.0).collect();
        let mut sorted = all.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        assert!(sorted[sorted.len() / 2] > 0.75);
        // a little sky (under 5 %) changes nothing, and a picture that is nearly all sky has no land to go by
        let little: Vec<(f32, bool)> = land(970).chain(sky(30)).collect();
        assert_eq!(middle_density(&little).1, 0.0);
        let nearly: Vec<(f32, bool)> = land(40).chain(sky(960)).collect();
        assert_eq!(middle_density(&nearly).1, 0.0);
        // no sky: the median, as before
        let plain: Vec<(f32, bool)> = land(1000).collect();
        assert!((middle_density(&plain).0 - 0.5).abs() < 0.01 && middle_density(&plain).1 == 0.0);
        assert_eq!(middle_density(&[]), (0.0, 0.0));
        // and so the automatic brightness of a sky picture is for the land: the sky stays light
        let m = |median: f32| PaperMeasure { range: 1.4, median, blank: false, sky: 0.0 };
        let (_, with_land) = auto_paper(&m(0.5)).expect("a choice");
        let (_, with_sky) = auto_paper(&m(sorted[sorted.len() / 2])).expect("a choice");
        assert!(with_land > with_sky + 20.0, "land {with_land}, with the sky {with_sky}");
    }

    #[test]
    fn a_blank_negative_with_fixed_ends_is_black() {
        let (w, h) = (300usize, 200usize);
        let clear: Vec<[f32; 3]> = (0..w * h).map(|i| {
            let r = ((i as u64).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 40) as f32 / (1u64 << 24) as f32;
            BASE.map(|b| b * (1.0 + 0.12 * (r - 0.5)))
        }).collect();
        let (v, _) = row(clear, w, h, &settings(true, 2.0, Some(BASE)));
        assert!(v.iter().filter(|x| **x <= 2).count() as f32 / v.len() as f32 > 0.5, "mostly black");
        assert!(v.iter().all(|x| *x <= zones::zone0_max()), "all in zone 0");
    }

    #[test]
    fn the_automatic_grade_and_brightness_bring_the_middle_tone_to_middle_grey_with_black_and_white_fixed() {
        // nothing to choose for a blank negative
        assert_eq!(auto_paper(&PaperMeasure { range: 0.0, median: 0.0, blank: true, sky: 0.0 }), None);
        let (w, h) = (500usize, 20usize);
        for dense in [0.9f32, 1.2, 1.4, 1.8] {
            // a ramp: its middle tone is the middle of the range
            let (probe, _) = row(frame(w, h, dense), w, h, &settings(true, 2.0, Some(BASE)));
            assert_eq!(probe[10], 0);
            let range = dense * 0.997;
            let (grade, brightness) = auto_paper(&PaperMeasure { range, median: 0.1 * dense * 0.0 + (0.1 + 0.9 * 0.5) * 0.0 + dense * 0.55, blank: false, sky: 0.0 }).expect("a choice");
            assert_eq!(grade, advised_grade(range), "the grade is Ilford's for the range");
            let (v, _) = row(frame(w, h, dense), w, h, &Settings { brightness, ..settings(true, grade, Some(BASE)) });
            // the column where the density is 55 % of the range above the film base
            let at = (w as f32 * (0.1 + 0.9 * 0.55)) as usize;
            let grey = (zones::mid_grey() * 255.0).round() as i32;
            if brightness < AUTO_BRIGHTNESS_MAX {
                assert!((v[at] as i32 - grey).abs() <= 4, "dense {dense}: grade {grade}, brightness {brightness}: {} against {grey}", v[at]);
            } else {
                assert!(v[at] as i32 <= grey + 4, "dense {dense}: held at the limit, the middle tone stays under middle grey: {} against {grey}", v[at]);
            }
            assert_eq!((v[10], *v.last().unwrap()), (0, 255), "black and white stay");
            assert!((-paper::MAX_BRIGHTNESS..=AUTO_BRIGHTNESS_MAX).contains(&brightness));
        }
    }

    #[test]
    fn the_proposed_brightness_lightens_no_further_than_its_limit_and_darkens_as_far_as_it_must() {
        let proposed = |median: f32| auto_paper(&PaperMeasure { range: 1.8, median, blank: false, sky: 0.0 }).expect("a choice").1;
        // a dark picture: middle grey would ask for much more
        assert_eq!(proposed(0.2), 20.0);
        // a light picture is darkened by more than that
        assert!(proposed(1.5) < -20.0);
        for i in 0..=36 { assert!(proposed(i as f32 * 0.05) <= 20.0); }
    }
}

#[cfg(test)]
mod mono_render_tests {
    use super::*;

    const BASE: [f32; 3] = [0.14, 0.49, 0.42];

    /// A negative of silver on a tinted film base: the density rises from the base to 1.3 across the picture, the red channel a little
    /// less dense and the blue a little denser than the green one, each channel with its own noise.
    fn silver(w: usize, h: usize) -> Scan {
        let a = [0.99f32, 1.0, 1.015];
        let mut seed = 99u32;
        let mut noise = move || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.03 };
        let data = (0..w * h).map(|i| {
            let d = 1.3 * ((i % w) as f32 / (w - 1) as f32);
            [0, 1, 2].map(|k| BASE[k] * 10f32.powf(-d * a[k]) * (1.0 + noise()))
        }).collect();
        Scan { data, w, h, meta: lightcraft_meta::Metadata::default(), lens_note: String::new(), gain: None, flat: None, keystone: None, flat_fit: None, digital: None }
    }

    /// The largest difference between the channels of the converted picture, in 16-bit steps, for a colour result.
    fn spread(mono: bool) -> u16 {
        let (w, h) = (400usize, 300usize);
        let s = Settings { flip: false, lens_on: false, lens_ca: false, border: Some(0.0), gray: false, film_base: Some(BASE), mono, ..Settings::default() };
        let scan = silver(w, h);
        let cut = cutout(&scan, &s).expect("cut out");
        let m = measure_cut(&cut, &s).expect("measured");
        let pos = render_with(&cut, &s, None, &m, true).expect("rendered");
        pos.px.iter().map(|p| p.iter().max().unwrap() - p.iter().min().unwrap()).max().unwrap_or(0)
    }

    #[test]
    fn silver_film_is_neutral_in_colour_when_its_channels_are_made_to_agree() {
        let (with, without) = (spread(true), spread(false));
        assert!(with <= 256, "{with} 16-bit steps apart (1/255 is 257)");
        assert!(without > 4 * with.max(1), "without it the channels differ more: {without} against {with}");
    }
}

#[cfg(test)]
mod ratings_tests {
    use super::ratings::{self, Mark};
    use super::{remove_negative, thumb_names, write_thumb};
    use std::collections::BTreeMap;

    fn marks() -> BTreeMap<String, Mark> {
        BTreeMap::from([
            ("a.dng".to_string(), Mark { stars: 5, hidden: false }),
            ("b.dng".to_string(), Mark { stars: 0, hidden: true }),
            ("c.dng".to_string(), Mark { stars: 9, hidden: true }),
            ("d.dng".to_string(), Mark::default()),
        ])
    }

    #[test]
    fn stars_and_hidden_survive_the_file_and_a_plain_negative_is_not_kept() {
        let back = ratings::from_json(&ratings::to_json(&marks()).unwrap());
        assert_eq!(back.len(), 3, "{back:?}");
        assert_eq!(back["a.dng"], Mark { stars: 5, hidden: false });
        assert_eq!(back["b.dng"], Mark { stars: 0, hidden: true });
        assert_eq!(back["c.dng"], Mark { stars: 9, hidden: true });
        assert!(!back.contains_key("d.dng"));
    }

    #[test]
    fn a_file_that_is_wrong_gives_nothing_and_too_many_stars_come_back_to_the_most() {
        assert!(ratings::from_json(b"dit is geen json").is_empty());
        assert!(ratings::from_json(br#"{"versie":1}"#).is_empty());
        let back = ratings::from_json(br#"{"versie":1,"negatieven":{"x.dng":{"sterren":200},"y.dng":{"verborgen":true}}}"#);
        assert_eq!((back["x.dng"].stars, back["y.dng"].hidden), (ratings::MAX_STARS, true));
    }

    #[test]
    fn the_marks_are_kept_in_the_folder_and_an_empty_folder_gets_no_file() {
        let dir = std::env::temp_dir().join(format!("negconvert-sterren-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        ratings::save(&dir, &BTreeMap::new()).unwrap();
        assert!(!ratings::file(&dir).exists(), "nothing to keep, no file");
        ratings::save(&dir, &marks()).unwrap();
        assert_eq!(ratings::load(&dir).len(), 3);
        // everything taken back: the file says so (it is not left with what was in it)
        ratings::save(&dir, &BTreeMap::new()).unwrap();
        assert!(ratings::load(&dir).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn deleting_a_negative_takes_the_file_its_small_pictures_and_its_xmp_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("negconvert-wissen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (neg, other) = (dir.join("a.dng"), dir.join("b.dng"));
        std::fs::write(&neg, b"scan").unwrap();
        std::fs::write(&other, b"scan").unwrap();
        write_thumb(&neg, 2, 2, &[128u8; 12], false).unwrap();
        write_thumb(&other, 2, 2, &[128u8; 12], false).unwrap();
        std::fs::write(dir.join("a.dng.xmp"), b"x").unwrap();
        std::fs::write(dir.join("b.dng.xmp"), b"x").unwrap();
        let (_, small) = thumb_names(&neg);
        assert!(small.exists());
        remove_negative(&neg).unwrap();
        assert!(!neg.exists() && !small.exists() && !dir.join("a.dng.xmp").exists());
        assert!(other.exists() && thumb_names(&other).1.exists() && dir.join("b.dng.xmp").exists(), "the other negative keeps its file, its small picture and its xmp");
        assert!(remove_negative(&neg).is_err(), "a file that is not there is an error, not a silent success");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
