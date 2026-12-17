//! Does the trapezium the light field's window shows belong to the camera or to the holder?
//!
//! The recording of the light shows the opening of the film holder; when its edges are not parallel it is either the camera that does not stand
//! square to the holder (then the film frame on a scan is a trapezium in the same way, and straightening the scan puts it right) or the
//! opening itself that is not an exact rectangle (then the film frame is fine, and straightening the scan makes it worse). The scan itself says
//! which: the edges of the film frame are in it. This measures them and says what straightening would do to them.
//!
//! The edge of a film frame is where the clear film round it (the lightest thing on a negative) goes over into the picture, which is never lighter
//! than the film base. That transition is looked for, to a fraction of a pixel, in nine strips along each edge, on a reduced copy of the cut-out.
use crate::{decimals, flatfield::LightField, Cutout, Settings};

/// How many places along an edge it is measured.
const STRIPS: usize = 9;
/// The cut-out is reduced to about this many pixels along its long side first.
const LONG_SIDE: usize = 1600;
/// Below this (degrees) a trapezium is not corrected, so there is nothing to check.
const MIN_WINDOW: f32 = crate::flatfield::Geometry::CONVERGENCE_FIX;
/// A change of the film frame's convergence smaller than this (degrees, summed over the two pairs of edges) is not worth speaking of.
const MIN_EFFECT: f32 = 0.04;

/// A line through `pts` (position `t`, place `p`), by least squares, with the worst outliers dropped (the picture has edges of its own near the
/// film edge): the slope and the root-mean-square distance of what is left. None when too few points are left.
fn fit(mut pts: Vec<(f32, f32)>) -> Option<(f32, f32)> {
    let line = |pts: &[(f32, f32)]| {
        let n = pts.len() as f32;
        let (mt, mp) = (pts.iter().map(|p| p.0).sum::<f32>() / n, pts.iter().map(|p| p.1).sum::<f32>() / n);
        let (stt, stp) = pts.iter().fold((0f32, 0f32), |a, p| (a.0 + (p.0 - mt) * (p.0 - mt), a.1 + (p.0 - mt) * (p.1 - mp)));
        let slope = if stt > 0.0 { stp / stt } else { 0.0 };
        let rms = (pts.iter().map(|p| { let r = p.1 - (mp + slope * (p.0 - mt)); r * r }).sum::<f32>() / n).sqrt();
        (slope, mp - slope * mt, rms)
    };
    for _ in 0..3 {
        if pts.len() < 6 { return None; }
        let (slope, icpt, rms) = line(&pts);
        if rms <= 0.6 { return Some((slope, rms)); }
        // drop the point furthest from the line, and go on
        let worst = (0..pts.len()).max_by(|&a, &b| (pts[a].1 - icpt - slope * pts[a].0).abs().total_cmp(&(pts[b].1 - icpt - slope * pts[b].0).abs()))?;
        pts.remove(worst);
    }
    if pts.len() < 6 { return None; }
    let (slope, _, rms) = line(&pts);
    (rms <= 1.2).then_some((slope, rms))
}

/// The place of the edge in a profile that runs from the outside inwards: the steepest drop in brightness inside `band`, to a fraction of a
/// sample (the clear film outside is lighter than the picture inside).
fn drop_in(profile: &[f32], band: std::ops::Range<usize>) -> Option<f32> {
    let n = profile.len();
    if n < 8 { return None; }
    let sm = |i: usize| { let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1)); (profile[a] + profile[i] + profile[b]) / 3.0 };
    let g = |i: usize| (sm((i + 1).min(n - 1)) - sm(i.saturating_sub(1))) / 2.0;
    let (lo, hi) = (band.start.max(2), band.end.min(n - 2));
    if lo + 3 >= hi { return None; }
    let best = (lo..hi).min_by(|&a, &b| g(a).total_cmp(&g(b)))?;
    // the drop must stand out of the noise a little: at least a fiftieth of the film's own brightness
    let level = profile[..best.max(1)].iter().cloned().fold(0f32, f32::max).max(1e-6);
    if -g(best) < level / 50.0 { return None; }
    let (a, b, c) = (g(best.saturating_sub(1)), g(best), g(best + 1));
    let denom = a - 2.0 * b + c;
    let shift = if denom.abs() > 1e-12 { (0.5 * (a - c) / denom).clamp(-0.5, 0.5) } else { 0.0 };
    Some(best as f32 + shift + 0.5)
}

/// The angles (degrees, clockwise) of the four edges of the film frame in a cut-out (top, right, bottom, left): how far each is turned against
/// the cut-out's own sides. `edge` is the share of the width and of the height of film edge on each side (see [`Cutout::film_edge`]), which says where the
/// edge is to be looked for. None when the edges cannot be measured (no film edge in the cut-out, or no clear edge on a side).
pub fn frame_edges(buf: &[[f32; 3]], cw: usize, ch: usize, edge: (f32, f32)) -> Option<[f32; 4]> {
    let k = cw.max(ch).div_ceil(LONG_SIDE).max(1);
    let (rw, rh) = (cw / k, ch / k);
    let (ex, ey) = (edge.0 * cw as f32 / k as f32, edge.1 * ch as f32 / k as f32);
    if rw < 64 || rh < 64 || ex < 4.0 || ey < 4.0 { return None; }
    // the brightness of the reduced cut-out
    let mut lum = vec![0f32; rw * rh];
    for y in 0..rh { for x in 0..rw {
        let mut sum = 0f32;
        for dy in 0..k { for dx in 0..k { let p = buf[(y * k + dy) * cw + x * k + dx]; sum += p[0] + p[1] + p[2]; } }
        lum[y * rw + x] = sum / (3 * k * k) as f32;
    } }
    let at = |x: usize, y: usize| lum[y * rw + x];
    let band = |e: f32, len: usize| { let m = (0.7 * e).max(4.0); ((e - m).max(0.0) as usize)..((e + m) as usize).min(len) };
    let half = ((0.02 * rw.max(rh) as f32) as usize).max(2);
    // an edge along x (top or bottom): positions x, the place of the edge y; `from_end` looks from the other side
    let along_x = |from_end: bool| {
        let pts: Vec<(f32, f32)> = (0..STRIPS).filter_map(|i| {
            let x = ((0.12 + 0.76 * i as f32 / (STRIPS - 1) as f32) * rw as f32) as usize;
            let profile: Vec<f32> = (0..rh).map(|j| { let y = if from_end { rh - 1 - j } else { j }; (x - half.min(x)..(x + half).min(rw)).map(|xx| at(xx, y)).sum::<f32>() / ((x + half).min(rw) - (x - half.min(x))) as f32 }).collect();
            drop_in(&profile, band(ey, rh)).map(|p| (x as f32, if from_end { rh as f32 - p } else { p }))
        }).collect();
        fit(pts).map(|f| f.0.atan().to_degrees())
    };
    let along_y = |from_end: bool| {
        let pts: Vec<(f32, f32)> = (0..STRIPS).filter_map(|i| {
            let y = ((0.15 + 0.70 * i as f32 / (STRIPS - 1) as f32) * rh as f32) as usize;
            let profile: Vec<f32> = (0..rw).map(|j| { let x = if from_end { rw - 1 - j } else { j }; (y - half.min(y)..(y + half).min(rh)).map(|yy| at(x, yy)).sum::<f32>() / ((y + half).min(rh) - (y - half.min(y))) as f32 }).collect();
            drop_in(&profile, band(ex, rw)).map(|p| (y as f32, if from_end { rw as f32 - p } else { p }))
        }).collect();
        // a vertical edge turned clockwise moves left as it goes down
        fit(pts).map(|f| -f.0.atan().to_degrees())
    };
    Some([along_x(false)?, along_y(true)?, along_x(true)?, along_y(false)?])
}

/// What straightening the scan with the light field's keystone would do to the film frame of a scan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeystoneCheck {
    /// How far the edges of the window in the recording are out of parallel, signed: top minus bottom and right minus left, degrees clockwise.
    pub window: [f32; 2],
    /// The same for the film frame on this scan as it is.
    pub frame: [f32; 2],
    /// The size of the film frame against the size of the window across each pair of edges (height for top/bottom, width for left/right):
    /// the same perspective changes a pair of edges by its share of the way across.
    pub ratio: [f32; 2],
    /// The scan was made straight already: `frame` is what is left after it.
    pub rectified: bool,
}

/// What it does to the film frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect { Helps, Harms, NoDifference }

impl KeystoneCheck {
    fn shift(&self) -> [f32; 2] { [self.window[0] * self.ratio[0], self.window[1] * self.ratio[1]] }
    /// How far the edges of the film frame are out of parallel without straightening, per pair, as an amount.
    pub fn without(&self) -> [f32; 2] { let s = self.shift(); std::array::from_fn(|i| if self.rectified { (self.frame[i] + s[i]).abs() } else { self.frame[i].abs() }) }
    /// And with it.
    pub fn with(&self) -> [f32; 2] { let s = self.shift(); std::array::from_fn(|i| if self.rectified { self.frame[i].abs() } else { (self.frame[i] - s[i]).abs() }) }

    pub fn effect(&self) -> Effect {
        let (a, b) = (self.without(), self.with());
        let change: f32 = (0..2).map(|i| b[i] - a[i]).sum();
        if change < -MIN_EFFECT { Effect::Helps } else if change > MIN_EFFECT { Effect::Harms } else { Effect::NoDifference }
    }

    /// In words, with the verdict.
    pub fn text(&self) -> String {
        let (a, b) = (self.without(), self.with());
        let n = |v: f32| decimals(format!("{v:.2}"));
        let (wh, wv) = (n(self.window[0].abs()), n(self.window[1].abs()));
        let (ah, av, bh, bv) = (n(a[0]), n(a[1]), n(b[0]), n(b[1]));
        let verdict = match self.effect() {
            Effect::Helps => tr!("Rechtzetten helpt: de camera staat niet haaks op de houder. Zet het trapezium rechtzetten aan.", "Straightening helps: the camera is not square to the holder. Turn on straightening the trapezium."),
            Effect::Harms => tr!("Rechtzetten maakt het slechter: het trapezium is de opening van de houder, niet de camera. Laat het uit.", "Straightening makes it worse: the trapezium is the holder's opening, not the camera. Leave it off."),
            Effect::NoDifference => tr!("Rechtzetten maakt hier geen merkbaar verschil.", "Straightening makes no noticeable difference here."),
        };
        trf!("Rand van het filmbeeld op deze scan: zonder rechtzetten lopen boven en onder {ah}° en links en rechts {av}° uit elkaar, met rechtzetten {bh}° en {bv}° (het venster in het lichtveld: {wh}° en {wv}°). {verdict}",
            "Edge of the film frame on this scan: without straightening top and bottom are {ah}° and left and right {av}° out of parallel, with it {bh}° and {bv}° (the window in the light field: {wh}° and {wv}°). {verdict}")
    }
}

/// Checks a cut-out against the light field the settings name; `rectified` says whether the scan was made straight already. None when there is
/// nothing to check: no light field, no geometry in it, a window whose edges are parallel, or edges of the film frame that cannot be measured.
pub fn check(cut: &Cutout<'_>, scan: (usize, usize), s: &Settings, rectified: bool) -> Option<KeystoneCheck> {
    if !cut.framed { return None; }
    let field = crate::flatfield::load(s.flat.as_deref().filter(|n| !n.trim().is_empty())?).ok()?;
    check_with(cut, scan, &field, rectified)
}

/// [`check`] against a light field that is at hand.
pub fn check_with(cut: &Cutout<'_>, scan: (usize, usize), field: &LightField, rectified: bool) -> Option<KeystoneCheck> {
    let g = field.info.measure.geometry.as_ref()?;
    let w = g.angle;
    let window = [w[0] - w[2], w[1] - w[3]];
    if window[0].abs().max(window[1].abs()) < MIN_WINDOW { return None; }
    let e = frame_edges(&cut.buf, cut.cw, cut.ch, cut.film_edge)?;
    let m = field.info.measure.window;
    let (ww, wh) = ((m[2] - m[0]) * scan.0 as f32, (m[3] - m[1]) * scan.1 as f32);
    if !(ww > 1.0 && wh > 1.0) { return None; }
    Some(KeystoneCheck { window, frame: [e[0] - e[2], e[1] - e[3]], ratio: [cut.ch as f32 / wh, cut.cw as f32 / ww], rectified })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cut-out of `w` x `h` with clear film (1.0) round a picture (0.35 with some texture) whose top, bottom, left and right edges run as given
    /// (slopes: pixels per pixel; for the vertical edges sideways per pixel down), the film edge 60 px wide; edges blurred over 4 pixels.
    fn frame(w: usize, h: usize, st: f32, sb: f32, sl: f32, sr: f32) -> Vec<[f32; 3]> {
        let ramp = |v: f32| (v / 4.0 + 0.5).clamp(0.0, 1.0);
        (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let (dx, dy) = (x - w as f32 / 2.0, y - h as f32 / 2.0);
            let (top, bottom) = (60.0 + st * dx, h as f32 - 60.0 + sb * dx);
            let (left, right) = (60.0 + sl * dy, w as f32 - 60.0 + sr * dy);
            let inside = ramp(y - top) * ramp(bottom - y) * ramp(x - left) * ramp(right - x);
            let texture = 0.08 * (((i.wrapping_mul(2_654_435_761) >> 9) % 100) as f32 / 100.0 - 0.5);
            let v = 1.0 - inside * (0.65 - texture);
            [v, v * 0.9, v * 0.8]
        }).collect()
    }

    #[test]
    fn the_angles_of_the_edges_of_a_film_frame_are_measured() {
        let (w, h) = (3200usize, 2200usize);
        // the top edge falls 0.004 to the right (0.23 degrees clockwise), the bottom edge rises 0.002 (-0.11), the left edge leans 0.003 (-0.17, a
        // vertical edge turned clockwise moves left as it goes down), the right one -0.001 (+0.06)
        let d = frame(w, h, 0.004, -0.002, 0.003, -0.001);
        let a = frame_edges(&d, w, h, (60.0 / w as f32, 60.0 / h as f32)).expect("edges");
        let want = [0.2292, 0.0573, -0.1146, -0.1719];
        for (i, (got, want)) in a.iter().zip(want).enumerate() { assert!((got - want).abs() < 0.05, "edge {i}: {got} against {want} ({a:?})"); }
    }

    #[test]
    fn a_picture_with_no_film_edge_has_no_measurable_edges() {
        let (w, h) = (3200usize, 2200usize);
        let d = frame(w, h, 0.0, 0.0, 0.0, 0.0);
        assert!(frame_edges(&d, w, h, (0.0, 0.0)).is_none());
    }

    fn check_of(window: [f32; 2], frame: [f32; 2], rectified: bool) -> KeystoneCheck { KeystoneCheck { window, frame, ratio: [0.85, 0.85], rectified } }

    #[test]
    fn straightening_helps_a_frame_that_converges_as_the_window_does_and_harms_one_that_does_not() {
        // the film frame has the window's trapezium: straightening takes it away
        let c = check_of([0.21, 0.08], [0.18, 0.07], false);
        assert_eq!(c.effect(), Effect::Helps, "{c:?}");
        assert!(c.with()[0] < c.without()[0]);
        // the film frame is parallel: straightening puts a trapezium in it (the measured case: the frame 0.06 off, the window 0.21)
        let c = check_of([0.21, 0.08], [-0.06, -0.04], false);
        assert_eq!(c.effect(), Effect::Harms, "{c:?}");
        // a window that is parallel changes nothing
        assert_eq!(check_of([0.0, 0.01], [0.05, 0.02], false).effect(), Effect::NoDifference);
        // the same frame seen on a scan that was straightened already says the same: what is left is the with-number
        let on = check_of([0.21, 0.08], [-0.06 - 0.21 * 0.85, -0.04 - 0.08 * 0.85], true);
        let off = check_of([0.21, 0.08], [-0.06, -0.04], false);
        for i in 0..2 { assert!((on.without()[i] - off.without()[i]).abs() < 1e-5 && (on.with()[i] - off.with()[i]).abs() < 1e-5); }
        assert_eq!(on.effect(), Effect::Harms);
    }
}
