//! Burn and dodge: parts of the picture that get more or less light, or another paper grade, while the negative is
//! converted (so it works on the raw scan, not on the finished picture).
//!
//! A part is selected by drawing on the picture. Every line follows the pointer; wherever lines cross (or come close
//! enough to each other, or to their own start) the area they enclose is selected. Afterwards the selection can be
//! smoothed, feathered and its gaps closed with sliders, so nothing has to be drawn exactly.
use lightcraft_raster::{Plane, blur::gaussian};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

/// Long edge, in pixels, of the working size a selection is made at (sampled smoothly when it is used).
const MASK_EDGE: usize = 1280;

/// A stroke of the brush, as in the mask of Photoshop or GIMP: a line (in scan pixels) followed by a round tip of radius `r` (scan
/// pixels) that adds to the selection or, with `add` off, takes away from it. `at` is the number of lines that were drawn before
/// it (for taking things back in the order they were done).
///
/// The tip has a solid middle and a rim that fades out (`hardness`). One pass of the stroke over a spot gives `opacity`; where the stroke
/// comes back over the spot (or a next stroke does) it goes on from what is there: at 10 % opacity the first pass makes 10 %, the
/// second 19 % (see [`StrokeAccum`]).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Paint {
    pub add: bool,
    pub r: f32,
    pub pts: Vec<[f32; 2]>,
    pub at: usize,
    /// What one stroke gives where the tip is solid, 0..1.
    #[serde(default = "full_opacity")]
    pub opacity: f32,
    /// The part of the tip's radius that is solid, 0..1: from there to the rim the tip fades out (1 is a sharp edge).
    #[serde(default = "default_hardness")]
    pub hardness: f32,
}

fn full_opacity() -> f32 { 1.0 }

/// The hardness of the brush when nothing else is chosen, and of strokes made before the hardness was kept.
pub const DEFAULT_HARDNESS: f32 = 0.5;

fn default_hardness() -> f32 { DEFAULT_HARDNESS }

/// A selection saved before the light could go before the tone curve, or without a choice, keeps the way it was made: after it.
fn after_the_curve() -> bool { false }

/// One selection with what is done to it. The lines are in scan pixels, so they stay put when the picture area changes.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Region {
    pub name: String,
    pub on: bool,
    /// Lines drawn with the pointer that add to the selection, each a list of points (x, y).
    pub strokes: Vec<Vec<[f32; 2]>>,
    /// Lines that take what they enclose out of the selection again.
    pub cuts: Vec<Vec<[f32; 2]>>,
    /// The order the lines were drawn in (true = a cutting line), so the last one can be undone.
    pub log: Vec<bool>,
    /// Strokes of the brush, which come after the lines: what they add is selected, what they take away is not.
    pub paint: Vec<Paint>,
    /// Stops of light: positive dodges (lighter), negative burns (darker).
    pub ev: f32,
    /// The light is given to the negative before the tone curve (as under an enlarger) instead of to the finished picture: what
    /// a bright sky has left in its highlights comes back when it is burnt, instead of turning grey and flat. On for a new selection
    /// (the grain of the film is what tells a negative from a digital photo, and it only comes back this way); a saved selection
    /// without the choice stays as it was made (`after_the_curve`).
    #[serde(default = "after_the_curve")]
    pub before_curve: bool,
    /// Contrast of the selection, -100..100: the tones spread (+) or squeeze (-) round the average tone of the selection. A plain
    /// stretch of the finished picture, not a paper: for that see `grade`.
    pub contrast: f32,
    /// The selection printed on another grade of the Multigrade paper (a value of [`crate::GRADES`]), as under the enlarger with
    /// another filter: the same negative, the whole print model again, so the tones fall as they do on a softer or harder paper.
    /// None: the grade of the picture. Only on the profile Multigrade with a grey result (there is no other paper).
    pub grade: Option<f32>,
    /// Soft edge, 0..100.
    pub feather: f32,
    /// Smoothing of the outline, 0..100.
    pub smooth: f32,
    /// How far apart line ends may be and still close the selection, 0..100.
    pub gap: f32,
    /// Everything except the selection.
    pub invert: bool,
    /// Inside the selection every zone (0..X) moved lighter (+) or darker (-) by this many zones, as the global zone
    /// correction does for the whole picture.
    pub zones: [f32; 11],
    /// How softly one zone's move glides into the next one's, 0..100.
    pub zone_feather: f32,
}

impl Default for Region {
    fn default() -> Self {
        Self { name: String::new(), on: true, strokes: Vec::new(), cuts: Vec::new(), log: Vec::new(), paint: Vec::new(), ev: 0.0, before_curve: true, contrast: 0.0, grade: None, feather: 25.0, smooth: 25.0, gap: 15.0, invert: false, zones: [0.0; 11], zone_feather: 70.0 }
    }
}

impl Region {
    /// A selection of the sky as [`crate::sky`] found it: its outlines, and the light given before the tone curve. The edge is soft,
    /// and the outline lies a little over the land (see `EDGE_CELLS` there), so the soft part of the edge falls on the buildings
    /// and trees and not on the sky: no light glow along the skyline.
    pub fn sky(strokes: Vec<Vec<[f32; 2]>>, cuts: Vec<Vec<[f32; 2]>>) -> Self {
        let log: Vec<bool> = strokes.iter().map(|_| false).chain(cuts.iter().map(|_| true)).collect();
        Self { name: tr!("Lucht", "Sky").into(), before_curve: true, feather: 10.0, smooth: 6.0, gap: 3.0, strokes, cuts, log, ..Self::default() }
    }

    /// Adds a line to the selection, or (`cut`) to what is taken out of it.
    pub fn add_stroke(&mut self, stroke: Vec<[f32; 2]>, cut: bool) {
        if cut { self.cuts.push(stroke); } else { self.strokes.push(stroke); }
        self.log.push(cut);
    }

    /// Adds a stroke of the brush (`add`: to the selection, otherwise taken away from it) with the opacity and hardness it was made with.
    pub fn add_paint(&mut self, add: bool, r: f32, opacity: f32, hardness: f32, pts: Vec<[f32; 2]>) {
        self.paint.push(Paint { add, r, pts, at: self.log.len(), opacity: opacity.clamp(0.0, 1.0), hardness: hardness.clamp(0.0, 1.0) });
    }

    /// Whether anything is selected by hand or by a search: lines or brush strokes.
    pub fn has_shape(&self) -> bool { !self.strokes.is_empty() || !self.paint.is_empty() }

    /// Takes back the last line or brush stroke drawn.
    pub fn undo_stroke(&mut self) {
        // a brush stroke made after the last line is the last thing done
        if self.paint.last().is_some_and(|p| p.at >= self.log.len()) { self.paint.pop(); return; }
        match self.log.pop() {
            Some(true) => { self.cuts.pop(); }
            Some(false) => { self.strokes.pop(); }
            // a selection saved before the order was kept: lines to add first
            None => { if self.strokes.pop().is_none() { self.cuts.pop(); } }
        }
    }

    pub fn clear_strokes(&mut self) { self.strokes.clear(); self.cuts.clear(); self.log.clear(); self.paint.clear(); }
}

/// The soft selection of a region: 0 outside, 1 inside, at a working size.
pub struct Mask { pub w: usize, pub h: usize, pub a: Vec<f32> }

impl Mask {
    fn empty(w: usize, h: usize) -> Self { Self { w, h, a: vec![0.0; w * h] } }

    pub fn is_empty(&self) -> bool { !self.a.iter().any(|v| *v > 0.002) }

    /// Bilinear value at (u, v) in 0..1 of the picture.
    pub fn sample(&self, u: f32, v: f32) -> f32 {
        let (x, y) = ((u * self.w as f32 - 0.5).clamp(0.0, (self.w - 1) as f32), (v * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32));
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |xx: usize, yy: usize| self.a[yy * self.w + xx];
        (at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx) * (1.0 - fy) + (at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx) * fy
    }
}

/// Distance of every pixel to the nearest set pixel (a two-pass chamfer approximation of the Euclidean distance).
fn distance_to(set: &[bool], w: usize, h: usize) -> Vec<f32> {
    const FAR: f32 = 1.0e9;
    const D: f32 = std::f32::consts::SQRT_2;
    let mut d: Vec<f32> = set.iter().map(|&s| if s { 0.0 } else { FAR }).collect();
    for y in 0..h { for x in 0..w {
        let i = y * w + x;
        let mut m = d[i];
        if x > 0 { m = m.min(d[i - 1] + 1.0); }
        if y > 0 {
            m = m.min(d[i - w] + 1.0);
            if x > 0 { m = m.min(d[i - w - 1] + D); }
            if x + 1 < w { m = m.min(d[i - w + 1] + D); }
        }
        d[i] = m;
    } }
    for y in (0..h).rev() { for x in (0..w).rev() {
        let i = y * w + x;
        let mut m = d[i];
        if x + 1 < w { m = m.min(d[i + 1] + 1.0); }
        if y + 1 < h {
            m = m.min(d[i + w] + 1.0);
            if x + 1 < w { m = m.min(d[i + w + 1] + D); }
            if x > 0 { m = m.min(d[i + w - 1] + D); }
        }
        d[i] = m;
    } }
    d
}

/// The area the lines enclose, as 0/1 at the working size (None when they enclose nothing). A line that runs out of the picture
/// and comes back (a selection that reaches the edge, made for a larger frame than the one in use now) goes on along the
/// edge of the picture, so it still closes.
fn enclosed(strokes: &[Vec<[f32; 2]>], r: &Region, (mw, mh): (usize, usize), sc: f32, to_cut: &dyn Fn(f32, f32) -> (f32, f32)) -> Option<Vec<f32>> {
    let pad = (mw.max(mh) as f32 * MARGIN) as usize;
    let (pw, ph) = (mw + 2 * pad, mh + 2 * pad);
    let n = pw * ph;
    // the lines, a few pixels thick so the fill below cannot slip through a diagonal step
    let mut line = vec![false; n];
    let mut stamp = |x: f32, y: f32| {
        // a point beyond the picture is put on its edge: a line that leaves the picture goes on along the edge, so it stays closed
        let (x, y) = (x.clamp(1.0 - pad as f32, (mw + pad) as f32 - 2.0), y.clamp(1.0 - pad as f32, (mh + pad) as f32 - 2.0));
        let (cx, cy) = (x.round() as i32 + pad as i32, y.round() as i32 + pad as i32);
        for dy in -1..=1 { for dx in -1..=1 {
            let (px, py) = (cx + dx, cy + dy);
            if px >= 0 && py >= 0 && (px as usize) < pw && (py as usize) < ph { line[py as usize * pw + px as usize] = true; }
        } }
    };
    for stroke in strokes {
        let pts: Vec<(f32, f32)> = stroke.iter().map(|p| { let (x, y) = to_cut(p[0], p[1]); (x * sc, y * sc) }).collect();
        if pts.len() == 1 { stamp(pts[0].0, pts[0].1); }
        for pair in pts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let steps = ((b.0 - a.0).hypot(b.1 - a.1) * 2.0).ceil().max(1.0) as usize;
            for k in 0..=steps { let t = k as f32 / steps as f32; stamp(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t); }
        }
    }
    if !line.iter().any(|v| *v) { return None; }
    // lines that end close to each other (or to themselves) count as closed
    let g = r.gap.clamp(0.0, 100.0) * 0.3;
    let barrier: Vec<bool> = if g > 0.5 { distance_to(&line, pw, ph).iter().map(|&d| d <= g).collect() } else { line.clone() };
    // what can be reached from the edge of the canvas without crossing a line is outside
    let mut outside = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    for x in 0..pw { for y in [0, ph - 1] { stack.push(y * pw + x); } }
    for y in 0..ph { for x in [0, pw - 1] { stack.push(y * pw + x); } }
    while let Some(i) = stack.pop() {
        if outside[i] || barrier[i] { continue; }
        outside[i] = true;
        let (x, y) = (i % pw, i / pw);
        if x > 0 { stack.push(i - 1); }
        if x + 1 < pw { stack.push(i + 1); }
        if y > 0 { stack.push(i - pw); }
        if y + 1 < ph { stack.push(i + pw); }
    }
    let core: Vec<bool> = (0..n).map(|i| !outside[i] && !barrier[i]).collect();
    if !core.iter().any(|v| *v) { return None; }
    // give back the band the closing took from the inside
    let region: Vec<f32> = distance_to(&core, pw, ph).iter().map(|&d| if d <= g + 1.5 { 1.0 } else { 0.0 }).collect();
    let sigma_smooth = r.smooth.clamp(0.0, 100.0) * 0.3;
    let region: Vec<f32> = if sigma_smooth > 0.5 {
        gaussian(&Plane::from_fn(pw, ph, |x, y| region[y * pw + x]), sigma_smooth).data.iter().map(|&v| if v >= 0.5 { 1.0 } else { 0.0 }).collect()
    } else { region };
    // only the picture itself is kept
    let picture: Vec<f32> = (0..mw * mh).map(|i| region[(i / mw + pad) * pw + (i % mw + pad)]).collect();
    if !picture.iter().any(|v| *v > 0.5) { return None; }
    Some(picture)
}

/// The margin around the picture (a fraction of its long side) that is added to the canvas the lines are laid on. None is needed:
/// what lies beyond the picture is put on its edge.
const MARGIN: f32 = 0.0;

/// How much of the brush tip covers a spot at distance `d` from its centre: 1 in the solid middle (a share `hardness` of the radius `r`),
/// falling smoothly to 0 at the rim. A hardness of 1 still has an edge about a pixel wide, so that it is not jagged.
pub fn tip(d: f32, r: f32, hardness: f32) -> f32 {
    let w = ((1.0 - hardness.clamp(0.0, 1.0)) * r).max(1.0).min(r.max(1e-3));
    let inner = r - w;
    if d <= inner { 1.0 } else if d >= r { 0.0 } else { let t = (d - inner) / w; 1.0 - t * t * (3.0 - 2.0 * t) }
}

/// A brush stroke laid on a grid of `w` x `h` cells while it is made (or, in [`lay`], all at once).
///
/// The stroke is a path of places of the tip. Every time the path comes over a cell it is a *pass* over it: the cell is under the tip for
/// a stretch of the path, and gets the largest share of the tip it has in that stretch times the `opacity`. When the path has left
/// the cell and comes back, that is a next pass, and it goes on from what the earlier ones made (`1 - (1 - a)(1 - b)...`), as a brush
/// does in the mask of Photoshop or GIMP: at 10 % opacity the first pass makes 10 %, the second 19 %, ten of them 65 %. Along one
/// pass nothing builds up (a straight line is as even as its tip), however many points the mouse gave on the way, and it does not
/// matter whether the button was let go between two passes or not.
pub struct StrokeAccum {
    w: usize,
    h: usize,
    r: f32,
    hardness: f32,
    opacity: f32,
    /// The largest share of the tip the cell has had in the pass it is in now, and the segment of the path that last covered it (0: none yet).
    run: Vec<f32>,
    last: Vec<u32>,
    /// What the earlier passes of the cell leave: the product of `1 - opacity * share`.
    keep: Vec<f32>,
    prev: Option<(f32, f32)>,
    seg: u32,
}

impl StrokeAccum {
    /// A stroke on a grid of `w` x `h` cells with a tip of radius `r` cells.
    pub fn new((w, h): (usize, usize), r: f32, hardness: f32, opacity: f32) -> Self {
        Self { w, h, r: r.max(1e-3), hardness, opacity: opacity.clamp(0.0, 1.0), run: vec![0.0; w * h], last: vec![0; w * h], keep: vec![1.0; w * h], prev: None, seg: 0 }
    }

    /// The tip goes on to `p` (in cells): the first call is the place where the stroke starts (one dab), every next one a stretch of the path.
    pub fn push(&mut self, p: (f32, f32)) {
        let a = self.prev.unwrap_or(p);
        self.prev = Some(p);
        self.seg += 1;
        let (w, h, r) = (self.w, self.h, self.r);
        let (lo_x, hi_x) = ((a.0.min(p.0) - r).floor().max(0.0), (a.0.max(p.0) + r).ceil().min(w as f32 - 1.0));
        let (lo_y, hi_y) = ((a.1.min(p.1) - r).floor().max(0.0), (a.1.max(p.1) + r).ceil().min(h as f32 - 1.0));
        if hi_x < lo_x || hi_y < lo_y { return; }
        let (dx, dy) = (p.0 - a.0, p.1 - a.1);
        let len2 = dx * dx + dy * dy;
        for y in lo_y as usize..=hi_y as usize { for x in lo_x as usize..=hi_x as usize {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let t = if len2 > 0.0 { (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let d = (px - a.0 - t * dx).hypot(py - a.1 - t * dy);
            if d >= r { continue; }
            let c = tip(d, r, self.hardness);
            if c <= 0.0 { continue; }
            let i = y * w + x;
            // the same pass goes on when the last stretch covered the cell too and the tip was still over it where that one ended
            // (the corner of the path): otherwise the path went off and came back over it, which is a next pass
            let goes_on = self.last[i] + 1 == self.seg && (px - a.0).hypot(py - a.1) < r;
            if goes_on { if c > self.run[i] { self.run[i] = c; } }
            else { if self.last[i] != 0 { self.keep[i] *= 1.0 - self.opacity * self.run[i]; } self.run[i] = c; }
            self.last[i] = self.seg;
        } }
    }

    /// How much the stroke has made of cell `i` so far, 0..1 (the pass the path is in now included).
    pub fn alpha(&self, i: usize) -> f32 { 1.0 - self.keep[i] * (1.0 - self.opacity * self.run[i]) }

    /// The cells of the grid and what the stroke has made of them, row by row.
    pub fn alphas(&self) -> impl Iterator<Item = f32> + '_ { (0..self.w * self.h).map(|i| self.alpha(i)) }
}

/// One brush stroke on the selection at the working size. The stroke is made as a whole (see [`StrokeAccum`]) and then laid on what is
/// there: adding goes on from the present value (`m + (1 - m) * a`), taking away lowers it (`m * (1 - a)`), as a brush does in the mask
/// of Photoshop or GIMP.
fn lay(sel: &mut [f32], (mw, mh): (usize, usize), p: &Paint, sc: f32, to_cut: &dyn Fn(f32, f32) -> (f32, f32)) {
    let rm = (p.r * sc).max(1.0);
    let pts: Vec<(f32, f32)> = p.pts.iter().map(|q| { let (x, y) = to_cut(q[0], q[1]); (x * sc, y * sc) }).filter(|q| q.0.is_finite() && q.1.is_finite()).collect();
    if pts.is_empty() { return; }
    // only the part of the picture the stroke can reach
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for q in &pts { x0 = x0.min(q.0); y0 = y0.min(q.1); x1 = x1.max(q.0); y1 = y1.max(q.1); }
    let (bx0, by0) = ((x0 - rm - 1.0).floor().max(0.0) as usize, (y0 - rm - 1.0).floor().max(0.0) as usize);
    let (bx1, by1) = (((x1 + rm + 1.0).ceil().min(mw as f32) as usize), ((y1 + rm + 1.0).ceil().min(mh as f32) as usize));
    if bx1 <= bx0 || by1 <= by0 { return; }
    let (bw, bh) = (bx1 - bx0, by1 - by0);
    // A cell of the stroke depends on the path and on that cell alone, so the area is cut into bands of rows and every band gets the
    // whole path on a grid of its own (a stroke of a thousand points over a big brush is a million cell visits per point, and took more
    // than a second on one core). A band reaches only its own rows; what comes out is, cell for cell, what one grid for all of it gives.
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let band = bh.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (i, rows) in sel[by0 * mw..by1 * mw].chunks_mut(band * mw).enumerate() {
            let (pts, y_from) = (&pts, i * band);
            sc.spawn(move || {
                let n = rows.len() / mw;
                let mut stroke = StrokeAccum::new((bw, n), rm, p.hardness, p.opacity);
                for q in pts { stroke.push((q.0 - bx0 as f32, q.1 - by0 as f32 - y_from as f32)); }
                for y in 0..n { for x in 0..bw {
                    let a = stroke.alpha(y * bw + x);
                    if a <= 0.0 { continue; }
                    let m = &mut rows[y * mw + bx0 + x];
                    *m = if p.add { *m + (1.0 - *m) * a } else { *m * (1.0 - a) };
                } }
            });
        }
    });
}

/// Builds the soft selection of a region: what the adding lines enclose, minus what the cutting lines enclose, smoothed
/// and feathered. `to_cut` maps a scan pixel to a pixel of the cut-out (`cw` x `ch`).
fn build(r: &Region, cw: usize, ch: usize, to_cut: &dyn Fn(f32, f32) -> (f32, f32)) -> Mask {
    let sc = MASK_EDGE as f32 / cw.max(ch).max(1) as f32;
    let dims = (((cw as f32 * sc).round() as usize).max(8), ((ch as f32 * sc).round() as usize).max(8));
    let (mw, mh) = dims;
    if !r.has_shape() { return Mask::empty(mw, mh); }
    // the lines: what they enclose, minus what the cutting lines enclose, with the soft edge of the slider
    let mut a: Vec<f32> = if r.strokes.is_empty() && r.cuts.is_empty() { vec![0.0; mw * mh] } else {
        let mut sel = enclosed(&r.strokes, r, dims, sc, to_cut).unwrap_or_else(|| vec![0.0; mw * mh]);
        if let Some(cut) = enclosed(&r.cuts, r, dims, sc, to_cut) {
            for (s, c) in sel.iter_mut().zip(&cut) { if *c > 0.5 { *s = 0.0; } }
        }
        let soft = gaussian(&Plane::from_fn(mw, mh, |x, y| sel[y * mw + x]), (r.feather.clamp(0.0, 100.0) * 1.2).max(1.5));
        soft.data.iter().map(|v| v.clamp(0.0, 1.0)).collect()
    };
    // the brush last, in the order it was used, with the softness and opacity each stroke was made with (the slider's soft edge is not
    // laid over it: the edge of a stroke is the hardness of its tip)
    for p in &r.paint { lay(&mut a, (mw, mh), p, sc, to_cut); }
    Mask { w: mw, h: mh, a }
}

static CACHE: OnceLock<Mutex<HashMap<u64, Arc<Mask>>>> = OnceLock::new();

/// The soft selection of a region, kept for as long as the lines, smoothing, feather, gap and picture area stay the
/// same (changing the light or the contrast does not make it again). `area` identifies the cut-out geometry.
pub fn mask_for(r: &Region, cw: usize, ch: usize, area: u64, to_cut: &dyn Fn(f32, f32) -> (f32, f32)) -> Arc<Mask> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (cw, ch, area, r.feather.to_bits(), r.smooth.to_bits(), r.gap.to_bits()).hash(&mut h);
    for p in &r.paint { (p.add, p.r.to_bits(), p.pts.len(), p.opacity.to_bits(), p.hardness.to_bits()).hash(&mut h); for q in &p.pts { (q[0].to_bits(), q[1].to_bits()).hash(&mut h); } }
    for (tag, set) in [(0u8, &r.strokes), (1u8, &r.cuts)] { tag.hash(&mut h); for s in set { s.len().hash(&mut h); for p in s { (p[0].to_bits(), p[1].to_bits()).hash(&mut h); } } }
    let key = h.finish();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(m) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) { return m; }
    let mask = Arc::new(build(r, cw, ch, to_cut));
    if let Ok(mut c) = cache.lock() {
        if c.len() >= 24 { c.clear(); }
        c.insert(key, mask.clone());
    }
    mask
}


/// A selection with what is done to it.
/// With `alt` the picture as it comes out when the selection's light is given before the tone curve (the same size as the
/// picture): the selection takes its pixels from there, and `ev` is already in them.
pub struct Layer { pub mask: Arc<Mask>, pub invert: bool, pub ev: f32, pub contrast: f32, pub zones: Option<Vec<f32>>, pub alt: Option<Vec<[u16; 3]>> }

fn decode(v: f32) -> f32 { lightcraft_film::color::srgb_decode(v) }
fn encode(v: f32) -> f32 { lightcraft_film::color::srgb_encode(v) }

/// One selection as a layer for a layered file: the picture with that selection's correction applied everywhere (as it
/// was just before this selection came), cut to the area the selection covers, and the selection as its mask.
pub struct Stage { pub x0: usize, pub y0: usize, pub w: usize, pub h: usize, pub pixels: Vec<[u16; 3]>, pub mask: Vec<u8> }

/// Applies the selections to the finished picture (after all global corrections), one after the other. `uv` gives the
/// place of a pixel in the picture area, in 0..1. Inside a selection first its zone correction is made (every zone moved
/// lighter or darker, as for the whole picture), then its light, which is added in linear light (a stop is a stop), and its
/// contrast, which turns around the average tone of the selection, so a harder or softer paper changes the spread and not
/// the brightness. With `want_stages` it also returns, per selection, the layer that reproduces its effect (None where a
/// selection covers nothing of the picture).
pub fn apply(out: &mut [[u16; 3]], ow: usize, oh: usize, layers: &[Layer], uv: &(dyn Fn(usize, usize) -> (f32, f32) + Sync), want_stages: bool) -> Vec<Option<Stage>> {
    apply_with(out, ow, oh, layers, uv, want_stages, GREY_TABLE_FROM)
}

/// From this many pixels on, what a selection makes of a grey pixel is worked out once per tone (65 536 of them) and looked up, and not
/// for every pixel: a conversion to black and white is grey everywhere, and for a pixel the work is six powers (the sRGB curve in and out,
/// for every channel). The table holds exactly what the general way gives, so the picture is the same pixel for pixel.
const GREY_TABLE_FROM: usize = 1 << 18;

/// [`apply`], with the size from which the table for grey pixels is used as a parameter (so that a test can have it both ways).
fn apply_with(out: &mut [[u16; 3]], ow: usize, oh: usize, layers: &[Layer], uv: &(dyn Fn(usize, usize) -> (f32, f32) + Sync), want_stages: bool, table_from: usize) -> Vec<Option<Stage>> {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let rows = oh.div_ceil(threads).max(1);
    let mut stages = Vec::new();
    for l in layers {
        // how much of the correction every pixel gets
        let mut alpha = vec![0f32; ow * oh];
        std::thread::scope(|sc| {
            for (ci, chunk) in alpha.chunks_mut(rows * ow).enumerate() {
                sc.spawn(move || for (i, a) in chunk.iter_mut().enumerate() {
                    let idx = ci * rows * ow + i;
                    let (u, v) = uv(idx % ow, idx / ow);
                    let m = l.mask.sample(u, v);
                    *a = if l.invert { 1.0 - m } else { m };
                });
            }
        });
        // what the zone correction makes of a pixel: its lightness moves, its colour stays
        let zoned = move |p: [u16; 3]| -> [f32; 3] {
            let c = p.map(|v| v as f32 / 65535.0);
            match &l.zones {
                None => c,
                Some(lut) => {
                    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    if y < 1e-5 { return c; }
                    let k = crate::zones::curve_at(lut, y) / y;
                    c.map(|v| v * k)
                }
            }
        };
        // the average tone of the selection (after its zone correction), from a sample of the picture
        let (mut sum, mut weight) = (0.0f64, 0.0f64);
        let step = (ow.max(oh) / 400).max(1);
        for oy in (0..oh).step_by(step) { for ox in (0..ow).step_by(step) {
            let a = alpha[oy * ow + ox] as f64;
            if a > 0.003 { sum += a * zoned(l.alt.as_ref().map_or(out[oy * ow + ox], |p| p[oy * ow + ox]))[1] as f64; weight += a; }
        } }
        if weight < 1.0 { if want_stages { stages.push(None); } continue; }
        let pivot = (sum / weight) as f32;
        let gain = 2f32.powf(l.ev);
        let pivot = if l.ev != 0.0 { encode(decode(pivot) * gain) } else { pivot };
        let k = 2f32.powf(l.contrast / 40.0);
        let adjust = move |p: [u16; 3]| -> [f32; 3] {
            zoned(p).map(|v| {
                let v = v.clamp(0.0, 1.0);
                let lighter = if l.ev != 0.0 { encode(decode(v) * gain) } else { v };
                (pivot + (lighter - pivot) * k).clamp(0.0, 1.0)
            })
        };
        let quantize = |v: f32| (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
        if want_stages {
            let (mut x0, mut y0, mut x1, mut y1) = (ow, oh, 0usize, 0usize);
            for oy in 0..oh { for ox in 0..ow { if alpha[oy * ow + ox] > 1.0 / 510.0 { (x0, y0, x1, y1) = (x0.min(ox), y0.min(oy), x1.max(ox), y1.max(oy)); } } }
            if x1 < x0 { stages.push(None); } else {
                let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
                let (mut pixels, mut mask) = (Vec::with_capacity(w * h), Vec::with_capacity(w * h));
                for oy in y0..=y1 { for ox in x0..=x1 {
                    pixels.push(adjust(l.alt.as_ref().map_or(out[oy * ow + ox], |p| p[oy * ow + ox])).map(quantize));
                    mask.push((alpha[oy * ow + ox].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                } }
                stages.push(Some(Stage { x0, y0, w, h, pixels, mask }));
            }
        }
        // what the selection makes of a grey pixel of each of the 65 536 tones (all three channels come out the same)
        let grey: Option<Vec<f32>> = (ow * oh >= table_from).then(|| {
            let mut table = vec![0f32; 65536];
            let per = table.len().div_ceil(threads);
            std::thread::scope(|sc| {
                for (ci, part) in table.chunks_mut(per).enumerate() {
                    let adjust = &adjust;
                    sc.spawn(move || for (i, t) in part.iter_mut().enumerate() { let v = (ci * per + i) as u16; *t = adjust([v, v, v])[0]; });
                }
            });
            table
        });
        std::thread::scope(|sc| {
            for (ci, chunk) in out.chunks_mut(rows * ow).enumerate() {
                let (alpha, adjust, alt, grey) = (&alpha, &adjust, l.alt.as_deref(), grey.as_deref());
                sc.spawn(move || for (i, px) in chunk.iter_mut().enumerate() {
                    let a = alpha[ci * rows * ow + i];
                    if a <= 0.003 { continue; }
                    let from = alt.map_or(*px, |p| p[ci * rows * ow + i]);
                    if let Some(table) = grey && px[0] == px[1] && px[1] == px[2] && from[0] == from[1] && from[1] == from[2] {
                        let (v, n) = (px[0] as f32 / 65535.0, table[from[0] as usize]);
                        let q = quantize(v + a * (n - v));
                        *px = [q, q, q];
                        continue;
                    }
                    let new = adjust(from);
                    for (c, n) in px.iter_mut().zip(new) {
                        let v = *c as f32 / 65535.0;
                        *c = quantize(v + a * (n - v));
                    }
                });
            }
        });
    }
    stages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(x: f32, y: f32) -> (f32, f32) { (x, y) }

    /// What `lay` made before it was cut into bands: one grid for the whole stroke.
    fn lay_on_one_grid(sel: &mut [f32], (mw, mh): (usize, usize), p: &Paint, sc: f32) {
        let rm = (p.r * sc).max(1.0);
        let pts: Vec<(f32, f32)> = p.pts.iter().map(|q| (q[0] * sc, q[1] * sc)).collect();
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for q in &pts { x0 = x0.min(q.0); y0 = y0.min(q.1); x1 = x1.max(q.0); y1 = y1.max(q.1); }
        let (bx0, by0) = ((x0 - rm - 1.0).floor().max(0.0) as usize, (y0 - rm - 1.0).floor().max(0.0) as usize);
        let (bx1, by1) = (((x1 + rm + 1.0).ceil().min(mw as f32) as usize), ((y1 + rm + 1.0).ceil().min(mh as f32) as usize));
        let (bw, bh) = (bx1 - bx0, by1 - by0);
        let mut stroke = StrokeAccum::new((bw, bh), rm, p.hardness, p.opacity);
        for q in &pts { stroke.push((q.0 - bx0 as f32, q.1 - by0 as f32)); }
        for y in 0..bh { for x in 0..bw {
            let a = stroke.alpha(y * bw + x);
            if a <= 0.0 { continue; }
            let m = &mut sel[(by0 + y) * mw + bx0 + x];
            *m = if p.add { *m + (1.0 - *m) * a } else { *m * (1.0 - a) };
        } }
    }

    #[test]
    fn a_stroke_laid_in_bands_is_the_stroke_laid_on_one_grid() {
        let (mw, mh) = (300usize, 200usize);
        // a path that doubles back over itself (a next pass over the cells), partly outside the grid, soft and not fully opaque, then a
        // stroke that takes away
        let wander: Vec<[f32; 2]> = (0..120).map(|i| { let t = i as f32 * 0.21; [150.0 + 160.0 * t.sin() * (1.0 + 0.003 * i as f32), 100.0 + 90.0 * (t * 1.7).cos()] }).collect();
        let strokes = [Paint { add: true, r: 38.0, pts: wander.clone(), at: 0, opacity: 0.45, hardness: 0.4 }, Paint { add: false, r: 21.0, pts: wander.iter().rev().step_by(3).copied().collect(), at: 0, opacity: 0.8, hardness: 0.9 }];
        let (mut banded, mut whole) = (vec![0.0f32; mw * mh], vec![0.0f32; mw * mh]);
        for p in &strokes {
            lay(&mut banded, (mw, mh), p, 1.0, &identity);
            lay_on_one_grid(&mut whole, (mw, mh), p, 1.0);
        }
        assert!(banded.iter().any(|v| *v > 0.5), "the stroke made something");
        assert!(banded == whole, "{} cells differ", banded.iter().zip(&whole).filter(|(a, b)| a != b).count());
    }

    #[test]
    fn the_table_for_grey_pixels_gives_the_same_picture_as_working_every_pixel_out() {
        // a grey picture with every tone in it, and a few pixels that are not grey (the general way takes those)
        let (ow, oh) = (640usize, 420usize);
        let mut picture: Vec<[u16; 3]> = (0..ow * oh).map(|i| { let v = ((i * 40503 + (i / ow) * 977) % 65536) as u16; [v, v, v] }).collect();
        for i in (0..picture.len()).step_by(1013) { picture[i] = [picture[i][0], picture[i][0] / 2, 65535 - picture[i][0]]; }
        let mut mask = Mask::empty(64, 42);
        for (i, a) in mask.a.iter_mut().enumerate() { *a = ((i % 64) as f32 / 63.0).powi(2); }
        let mask = Arc::new(mask);
        let mut zones = [0.0f32; 11];
        (zones[2], zones[5], zones[9]) = (0.4, -0.3, 0.2);
        let alt: Vec<[u16; 3]> = picture.iter().map(|p| p.map(|v| v / 2 + 3000)).collect();
        for (ev, contrast, with_alt) in [(-0.5f32, 11.0f32, false), (0.7, 0.0, false), (-0.2, -20.0, true)] {
            let layer = Layer { mask: mask.clone(), invert: false, ev, contrast, zones: crate::zones::zone_curve(&zones, 60.0), alt: with_alt.then(|| alt.clone()) };
            let uv = |x: usize, y: usize| ((x as f32 + 0.5) / ow as f32, (y as f32 + 0.5) / oh as f32);
            let (mut table, mut each) = (picture.clone(), picture.clone());
            apply_with(&mut table, ow, oh, std::slice::from_ref(&layer), &uv, false, 0);
            apply_with(&mut each, ow, oh, std::slice::from_ref(&layer), &uv, false, usize::MAX);
            assert!(table == each, "ev {ev}, contrast {contrast}, alt {with_alt}: {} pixels differ", table.iter().zip(&each).filter(|(a, b)| a != b).count());
            assert!(table != picture, "the selection did something");
        }
    }

    fn circle(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Vec<[f32; 2]> {
        (0..=200).map(|i| { let a = from + (to - from) * i as f32 / 200.0; [cx + r * a.cos(), cy + r * a.sin()] }).collect()
    }

    fn inside(m: &Mask, cw: usize, ch: usize, x: f32, y: f32) -> f32 { m.sample(x / cw as f32, y / ch as f32) }

    #[test]
    fn a_closed_line_selects_what_it_encloses() {
        let (cw, ch) = (2000usize, 1500usize);
        let r = Region { strokes: vec![circle(1000.0, 700.0, 300.0, 0.0, std::f32::consts::TAU)], ..Region::default() };
        let m = build(&r, cw, ch, &identity);
        assert!(inside(&m, cw, ch, 1000.0, 700.0) > 0.95);
        assert!(inside(&m, cw, ch, 1150.0, 800.0) > 0.95);
        assert!(inside(&m, cw, ch, 200.0, 200.0) < 0.02);
        assert!(inside(&m, cw, ch, 1000.0, 1200.0) < 0.02);
    }

    #[test]
    fn a_line_that_crosses_itself_selects_the_loop_only() {
        // a loop drawn with a tail: out along a straight line, round a circle, and back over the line
        let (cw, ch) = (2000usize, 1500usize);
        let mut s: Vec<[f32; 2]> = (0..=20).map(|i| [200.0 + i as f32 * 40.0, 700.0]).collect();
        s.extend(circle(1000.0, 500.0, 200.0, std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU));
        let m = build(&Region { strokes: vec![s], ..Region::default() }, cw, ch, &identity);
        assert!(inside(&m, cw, ch, 1000.0, 500.0) > 0.95, "the loop is selected");
        assert!(inside(&m, cw, ch, 400.0, 650.0) < 0.05, "the tail is not");
    }

    #[test]
    fn separate_lines_that_cross_enclose_an_area() {
        let (cw, ch) = (2000usize, 1500usize);
        let a: Vec<[f32; 2]> = (0..=40).map(|i| [500.0 + i as f32 * 25.0, 500.0]).collect();
        let b: Vec<[f32; 2]> = (0..=40).map(|i| [500.0 + i as f32 * 25.0, 900.0]).collect();
        let c: Vec<[f32; 2]> = (0..=40).map(|i| [700.0, 300.0 + i as f32 * 25.0]).collect();
        let d: Vec<[f32; 2]> = (0..=40).map(|i| [1200.0, 300.0 + i as f32 * 25.0]).collect();
        let m = build(&Region { strokes: vec![a, b, c, d], ..Region::default() }, cw, ch, &identity);
        assert!(inside(&m, cw, ch, 950.0, 700.0) > 0.95);
        assert!(inside(&m, cw, ch, 300.0, 700.0) < 0.05);
    }

    #[test]
    fn a_small_gap_is_closed_and_a_large_one_is_not() {
        let (cw, ch) = (2000usize, 1500usize);
        let almost = circle(1000.0, 700.0, 300.0, 0.0, std::f32::consts::TAU - 0.12);
        let closed = build(&Region { strokes: vec![almost.clone()], gap: 40.0, ..Region::default() }, cw, ch, &identity);
        assert!(inside(&closed, cw, ch, 1000.0, 700.0) > 0.9, "gap closed");
        let open = build(&Region { strokes: vec![almost], gap: 0.0, ..Region::default() }, cw, ch, &identity);
        assert!(open.is_empty(), "no closing: nothing enclosed");
    }

    #[test]
    fn smoothing_rounds_a_shaky_outline_and_feather_softens_it() {
        let (cw, ch) = (2000usize, 1500usize);
        let shaky: Vec<[f32; 2]> = (0..=400).map(|i| { let a = i as f32 / 400.0 * std::f32::consts::TAU; let r = 300.0 + 12.0 * (a * 23.0).sin(); [1000.0 + r * a.cos(), 700.0 + r * a.sin()] }).collect();
        let hard = build(&Region { strokes: vec![shaky.clone()], smooth: 0.0, feather: 0.0, ..Region::default() }, cw, ch, &identity);
        let smooth = build(&Region { strokes: vec![shaky.clone()], smooth: 60.0, feather: 0.0, ..Region::default() }, cw, ch, &identity);
        // total variation along a ring just inside the outline: the smoothed edge wiggles less
        let wiggle = |m: &Mask| -> f32 { let v: Vec<f32> = (0..720).map(|i| { let a = i as f32 / 720.0 * std::f32::consts::TAU; inside(m, cw, ch, 1000.0 + 302.0 * a.cos(), 700.0 + 302.0 * a.sin()) }).collect(); v.windows(2).map(|p| (p[1] - p[0]).abs()).sum() };
        assert!(wiggle(&smooth) < wiggle(&hard), "{} vs {}", wiggle(&smooth), wiggle(&hard));
        let soft = build(&Region { strokes: vec![shaky], smooth: 60.0, feather: 80.0, ..Region::default() }, cw, ch, &identity);
        let (edge_hard, edge_soft) = (inside(&smooth, cw, ch, 1000.0 + 330.0, 700.0), inside(&soft, cw, ch, 1000.0 + 330.0, 700.0));
        assert!(edge_hard < 0.05 && edge_soft > edge_hard, "feather spreads the edge outwards ({edge_hard} vs {edge_soft})");
    }

    fn picture(w: usize, h: usize) -> Vec<[u16; 3]> {
        (0..w * h).map(|i| { let v = (0.25 + 0.5 * ((i % w) as f32 / w as f32)) * 65535.0; [v as u16; 3] }).collect()
    }

    fn square_mask() -> Arc<Mask> {
        let (w, h) = (100usize, 100usize);
        Arc::new(Mask { w, h, a: (0..w * h).map(|i| { let (x, y) = (i % w, i / w); if (25..75).contains(&x) && (25..75).contains(&y) { 1.0 } else { 0.0 } }).collect() })
    }

    fn uv_of(w: usize, h: usize) -> impl Fn(usize, usize) -> (f32, f32) + Sync { move |x, y| ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32) }

    #[test]
    fn a_layer_with_its_own_pixels_takes_the_selection_from_them_and_leaves_the_rest() {
        let (w, h) = (400usize, 400usize);
        let mut out = picture(w, h);
        let before = out.clone();
        // the picture as it comes out when the light is given before the tone curve: here simply every pixel at 1000
        let alt = vec![[1000u16; 3]; w * h];
        apply(&mut out, w, h, &[Layer { mask: square_mask(), invert: false, ev: 0.0, contrast: 0.0, zones: None, alt: Some(alt) }], &uv_of(w, h), false);
        assert_eq!(out[10 * w + 10], before[10 * w + 10], "outside the selection nothing changes");
        assert_eq!(out[200 * w + 200], [1000; 3], "inside, the pixels of the other conversion");
    }

    #[test]
    fn light_changes_only_the_selection_and_by_whole_stops() {
        let (w, h) = (400usize, 400usize);
        let mut out = picture(w, h);
        let before = out.clone();
        apply(&mut out, w, h, &[Layer { mask: square_mask(), invert: false, ev: -1.0, contrast: 0.0, zones: None, alt: None }], &uv_of(w, h), false);
        // outside: untouched
        assert_eq!(out[10 * w + 10], before[10 * w + 10]);
        // inside: one stop darker in linear light
        let i = 200 * w + 200;
        let (b, a) = (before[i][1] as f32 / 65535.0, out[i][1] as f32 / 65535.0);
        assert!((decode(a) / decode(b) - 0.5).abs() < 0.01, "{} vs {}", decode(a), decode(b));
    }

    #[test]
    fn contrast_spreads_the_tones_of_the_selection_around_its_average() {
        let (w, h) = (400usize, 400usize);
        let mut out = picture(w, h);
        let before = out.clone();
        let inside: Vec<usize> = (100..300).flat_map(|y| (100..300).map(move |x| y * w + x)).collect();
        let mean = |p: &[[u16; 3]]| inside.iter().map(|&i| p[i][1] as f64).sum::<f64>() / inside.len() as f64;
        let spread = |p: &[[u16; 3]]| { let m = mean(p); (inside.iter().map(|&i| (p[i][1] as f64 - m).powi(2)).sum::<f64>() / inside.len() as f64).sqrt() };
        apply(&mut out, w, h, &[Layer { mask: square_mask(), invert: false, ev: 0.0, contrast: 30.0, zones: None, alt: None }], &uv_of(w, h), false);
        assert!(spread(&out) > 1.4 * spread(&before), "{} vs {}", spread(&out), spread(&before));
        assert!((mean(&out) - mean(&before)).abs() < 0.01 * 65535.0, "the average tone stays");
        assert_eq!(out[10 * w + 10], before[10 * w + 10]);
    }

    #[test]
    fn inverted_selection_changes_everything_else() {
        let (w, h) = (400usize, 400usize);
        let mut out = picture(w, h);
        let before = out.clone();
        apply(&mut out, w, h, &[Layer { mask: square_mask(), invert: true, ev: 1.0, contrast: 0.0, zones: None, alt: None }], &uv_of(w, h), false);
        assert!(out[10 * w + 10][1] > before[10 * w + 10][1]);
        assert_eq!(out[200 * w + 200], before[200 * w + 200]);
    }

    #[test]
    fn cutting_lines_take_an_area_out_of_the_selection() {
        let (cw, ch) = (2000usize, 1500usize);
        let big = circle(1000.0, 700.0, 450.0, 0.0, std::f32::consts::TAU);
        let small = circle(1000.0, 700.0, 150.0, 0.0, std::f32::consts::TAU);
        let mut r = Region { strokes: vec![big], ..Region::default() };
        let plain = build(&r, cw, ch, &identity);
        assert!(inside(&plain, cw, ch, 1000.0, 700.0) > 0.95);
        r.add_stroke(small, true);
        let holed = build(&r, cw, ch, &identity);
        assert!(inside(&holed, cw, ch, 1000.0, 700.0) < 0.1, "the cut-out middle is not selected");
        assert!(inside(&holed, cw, ch, 1000.0, 1050.0) > 0.9, "the rest of the ring still is");
        // taking the last line back brings the middle back
        r.undo_stroke();
        assert!(r.cuts.is_empty() && r.strokes.len() == 1);
        assert!(inside(&build(&r, cw, ch, &identity), cw, ch, 1000.0, 700.0) > 0.95);
    }

    #[test]
    fn the_brush_paints_a_selection_from_nothing_and_takes_parts_away_again() {
        let (cw, ch) = (2000usize, 1500usize);
        // a stroke across the picture with a tip of 100 pixels radius selects a band of 200 pixels
        let mut r = Region { feather: 0.0, ..Region::default() };
        r.add_paint(true, 100.0, 1.0, 1.0, vec![[300.0, 700.0], [1700.0, 700.0]]);
        let m = build(&r, cw, ch, &identity);
        assert!(inside(&m, cw, ch, 1000.0, 700.0) > 0.95 && inside(&m, cw, ch, 1000.0, 780.0) > 0.9, "on the stroke");
        assert!(inside(&m, cw, ch, 1000.0, 400.0) < 0.05 && inside(&m, cw, ch, 100.0, 700.0) < 0.05, "off the stroke");
        // one click is a round dot
        let mut dot = Region { feather: 0.0, ..Region::default() };
        dot.add_paint(true, 100.0, 1.0, 1.0, vec![[1000.0, 700.0]]);
        let m = build(&dot, cw, ch, &identity);
        assert!(inside(&m, cw, ch, 1000.0, 700.0) > 0.95 && inside(&m, cw, ch, 1000.0, 900.0) < 0.05);
        // taking away from a selection made with a line, in the middle of it
        let mut ring = Region { feather: 0.0, strokes: vec![circle(1000.0, 700.0, 450.0, 0.0, std::f32::consts::TAU)], ..Region::default() };
        ring.add_paint(false, 60.0, 1.0, 1.0, vec![[900.0, 700.0], [1100.0, 700.0]]);
        let m = build(&ring, cw, ch, &identity);
        assert!(inside(&m, cw, ch, 1000.0, 700.0) < 0.1, "painted away");
        assert!(inside(&m, cw, ch, 1000.0, 1000.0) > 0.9, "the rest stays");
        assert!(ring.has_shape() && !Region::default().has_shape());
    }

    #[test]
    fn the_brush_comes_back_in_the_order_it_was_used() {
        let mut r = Region::default();
        let line = vec![[0.0, 0.0], [10.0, 10.0]];
        r.add_stroke(line.clone(), false);
        r.add_paint(true, 10.0, 1.0, 0.5, line.clone());
        r.add_stroke(line.clone(), true);
        r.add_paint(false, 10.0, 1.0, 0.5, line.clone());
        assert_eq!((r.strokes.len(), r.cuts.len(), r.paint.len()), (1, 1, 2));
        r.undo_stroke(); // the last brush stroke
        assert_eq!((r.strokes.len(), r.cuts.len(), r.paint.len()), (1, 1, 1));
        r.undo_stroke(); // the cutting line, which came after the first brush stroke
        assert_eq!((r.strokes.len(), r.cuts.len(), r.paint.len()), (1, 0, 1));
        r.undo_stroke(); // the first brush stroke
        assert_eq!((r.strokes.len(), r.cuts.len(), r.paint.len()), (1, 0, 0));
        r.add_paint(true, 5.0, 1.0, 0.5, line);
        r.clear_strokes();
        assert!(!r.has_shape() && r.log.is_empty());
    }

    /// A region with one stroke of the brush and nothing else, at a size where one scan pixel is 0.64 of a cell.
    fn painted(strokes: &[(bool, f32, f32, f32, Vec<[f32; 2]>)]) -> Mask {
        let mut r = Region { feather: 100.0, ..Region::default() };
        for (add, radius, opacity, hardness, pts) in strokes { r.add_paint(*add, *radius, *opacity, *hardness, pts.clone()); }
        build(&r, 2000, 1500, &identity)
    }

    #[test]
    fn the_tip_is_solid_in_the_middle_and_fades_out_to_the_rim_as_hard_as_chosen() {
        // soft: one in the middle, half way at half the radius, nothing at the rim
        assert!((tip(0.0, 100.0, 0.0) - 1.0).abs() < 1e-4 && (tip(50.0, 100.0, 0.0) - 0.5).abs() < 0.01 && tip(100.0, 100.0, 0.0) == 0.0);
        // half hard: solid to half the radius, then fading
        assert_eq!(tip(49.0, 100.0, 0.5), 1.0);
        assert!((tip(75.0, 100.0, 0.5) - 0.5).abs() < 0.01 && tip(100.0, 100.0, 0.5) == 0.0);
        // hard: solid up to about a pixel from the rim
        assert_eq!(tip(98.0, 100.0, 1.0), 1.0);
        assert!((tip(99.5, 100.0, 1.0) - 0.5).abs() < 0.01 && tip(100.5, 100.0, 1.0) == 0.0);
        // never more than 1 or less than 0, and a smaller distance never gives less
        for h in [0.0, 0.3, 1.0] { let mut last = 1.0; for k in 0..=120 { let v = tip(k as f32, 100.0, h); assert!((0.0..=1.0).contains(&v) && v <= last + 1e-6); last = v; } }
    }

    #[test]
    fn a_soft_brush_fades_at_its_edge_and_a_hard_one_does_not_and_the_soft_edge_slider_does_not_blur_either() {
        let dot = vec![[1000.0, 700.0]];
        let soft = painted(&[(true, 100.0, 1.0, 0.0, dot.clone())]);
        let (centre, half, rim) = (inside(&soft, 2000, 1500, 1000.0, 700.0), inside(&soft, 2000, 1500, 1050.0, 700.0), inside(&soft, 2000, 1500, 1098.0, 700.0));
        assert!(centre > 0.95 && (0.35..0.65).contains(&half) && rim < 0.1, "{centre} {half} {rim}");
        // hard, with the soft-edge slider of the lines at its widest: the edge of the stroke is still sharp
        let hard = painted(&[(true, 100.0, 1.0, 1.0, dot)]);
        assert!(inside(&hard, 2000, 1500, 1090.0, 700.0) > 0.9 && inside(&hard, 2000, 1500, 1110.0, 700.0) < 0.1);
    }

    #[test]
    fn passes_build_up_like_a_brush_in_photoshop_or_gimp_also_without_letting_go_of_the_button_but_one_pass_does_not() {
        let line = vec![[500.0, 700.0], [1500.0, 700.0]];
        let at = |m: &Mask| inside(m, 2000, 1500, 1000.0, 700.0);
        // 10 % opacity: one stroke gives 10 %, the next goes on from there (19 %), ten of them give 1 - 0.9^10 = 65 %
        assert!((at(&painted(&[(true, 100.0, 0.1, 1.0, line.clone())])) - 0.1).abs() < 0.01);
        assert!((at(&painted(&[(true, 100.0, 0.1, 1.0, line.clone()), (true, 100.0, 0.1, 1.0, line.clone())])) - 0.19).abs() < 0.01);
        let ten: Vec<_> = (0..10).map(|_| (true, 100.0, 0.1, 1.0, line.clone())).collect();
        assert!((at(&painted(&ten)) - (1.0 - 0.9f32.powi(10))).abs() < 0.015);
        // one stroke that goes back and forth over the place, the button held all the time: every pass over it counts, as a stroke of its own
        let back_and_forth = vec![[500.0, 700.0], [1500.0, 700.0], [500.0, 700.0], [1500.0, 700.0], [500.0, 700.0]];
        assert!((at(&painted(&[(true, 100.0, 0.1, 1.0, back_and_forth.clone())])) - (1.0 - 0.9f32.powi(4))).abs() < 0.01, "four passes");
        // the same with a point every few pixels, as a mouse gives them
        let dense: Vec<[f32; 2]> = (0..=400).map(|i| { let t = i as f32 / 100.0; let x = if (t as usize) % 2 == 0 { 500.0 + (t.fract()) * 1000.0 } else { 1500.0 - (t.fract()) * 1000.0 }; [x, 700.0] }).collect();
        assert!((at(&painted(&[(true, 100.0, 0.1, 1.0, dense)])) - (1.0 - 0.9f32.powi(4))).abs() < 0.015, "four passes with many points");
        // a pass that turns round while it is still under the tip is one pass (a small wiggle does not pile up), and so is a standing click
        let wiggle: Vec<[f32; 2]> = (0..=40).map(|i| [950.0 + if i % 2 == 0 { 0.0 } else { 40.0 }, 700.0]).collect();
        assert!((at(&painted(&[(true, 100.0, 0.1, 1.0, wiggle)])) - 0.1).abs() < 0.01, "a wiggle within the tip is one pass");
        // two lines that cross: the crossing has two passes, the rest one
        let across = vec![[1000.0, 400.0], [1000.0, 1000.0]];
        let cross = painted(&[(true, 100.0, 0.1, 1.0, vec![[500.0, 700.0], [1500.0, 700.0], [1500.0, 1000.0], [1000.0, 1000.0], [1000.0, 400.0]])]);
        assert!((at(&cross) - (1.0 - 0.9f32.powi(2))).abs() < 0.01, "the crossing {}", at(&cross));
        assert!((inside(&cross, 2000, 1500, 1300.0, 700.0) - 0.1).abs() < 0.01 && !across.is_empty());
        // taking away works the same way: half of what is there, then half of that
        let full = (true, 100.0, 1.0, 1.0, line.clone());
        assert!((at(&painted(&[full.clone(), (false, 100.0, 0.5, 1.0, line.clone())])) - 0.5).abs() < 0.01);
        assert!((at(&painted(&[full.clone(), (false, 100.0, 0.5, 1.0, line.clone()), (false, 100.0, 0.5, 1.0, line.clone())])) - 0.25).abs() < 0.01);
        // the order matters: taking away from nothing, then adding, leaves what was added
        assert!((at(&painted(&[(false, 100.0, 1.0, 1.0, line.clone()), (true, 100.0, 0.4, 1.0, line)])) - 0.4).abs() < 0.01);
    }

    #[test]
    fn a_stroke_is_even_along_its_length_and_does_not_depend_on_how_many_points_the_mouse_gave() {
        // a straight stroke has the same value everywhere along it, also where the points are far apart
        let straight = painted(&[(true, 60.0, 0.5, 0.5, vec![[300.0, 700.0], [900.0, 700.0], [1700.0, 700.0]])]);
        let values: Vec<f32> = (0..10).map(|i| inside(&straight, 2000, 1500, 400.0 + i as f32 * 130.0, 700.0)).collect();
        let (lo, hi) = values.iter().fold((1.0f32, 0.0f32), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!(hi - lo < 0.02 && (hi - 0.5).abs() < 0.02, "{values:?}");
        // a curve given with 9 points and with 400 points: along the line the stroke is 0.5 in both
        let curve = |a: f32| [600.0 + 800.0 * a, 700.0 + 150.0 * (6.0 * a).sin()];
        let few: Vec<[f32; 2]> = (0..=8).map(|i| curve(i as f32 / 8.0)).collect();
        let many: Vec<[f32; 2]> = (0..=400).map(|i| curve(i as f32 / 400.0)).collect();
        for pts in [few, many] {
            let m = painted(&[(true, 60.0, 0.5, 0.5, pts)]);
            for i in 1..8 { let [x, y] = curve(i as f32 / 8.0); let v = inside(&m, 2000, 1500, x, y); assert!((v - 0.5).abs() < 0.02, "at {x}: {v}"); }
        }
    }

    #[test]
    fn strokes_saved_before_the_opacity_and_hardness_were_kept_are_read_as_full_opacity() {
        let old = r#"{"add":true,"r":100.0,"pts":[[1.0,2.0]],"at":0}"#;
        let p: Paint = serde_json::from_str(old).expect("an old stroke");
        assert_eq!((p.opacity, p.hardness), (1.0, DEFAULT_HARDNESS));
        let kept = serde_json::to_string(&Paint { add: false, r: 5.0, pts: vec![[1.0, 2.0]], at: 3, opacity: 0.25, hardness: 0.75 }).unwrap();
        assert_eq!(serde_json::from_str::<Paint>(&kept).unwrap(), Paint { add: false, r: 5.0, pts: vec![[1.0, 2.0]], at: 3, opacity: 0.25, hardness: 0.75 });
    }

    #[test]
    fn a_new_selection_gives_its_light_before_the_tone_curve_and_a_saved_one_keeps_what_it_had() {
        // the grain of the film only comes back in the highlights when the light goes to the negative: on for a new selection
        assert!(Region::default().before_curve);
        // a selection saved without the choice (from before it existed) was made after the curve and stays that way
        let old: Region = serde_json::from_str(r#"{"name":"oud","ev":-1.0}"#).expect("an old selection");
        assert!(!old.before_curve, "no choice saved: as it was made");
        assert_eq!(old.ev, -1.0);
        // a saved choice is kept, either way
        for choice in [false, true] {
            let kept = serde_json::to_string(&Region { before_curve: choice, ev: -0.5, ..Region::default() }).unwrap();
            assert_eq!(serde_json::from_str::<Region>(&kept).unwrap().before_curve, choice);
        }
    }

    #[test]
    fn the_stored_selection_is_made_again_when_the_opacity_or_the_hardness_of_a_stroke_changes() {
        let region = |opacity: f32, hardness: f32| { let mut r = Region::default(); r.add_paint(true, 80.0, opacity, hardness, vec![[1000.0, 700.0]]); r };
        let (a, b, c) = (mask_for(&region(1.0, 0.5), 2000, 1500, 7, &identity), mask_for(&region(0.3, 0.5), 2000, 1500, 7, &identity), mask_for(&region(1.0, 1.0), 2000, 1500, 7, &identity));
        assert!(inside(&a, 2000, 1500, 1000.0, 700.0) > 0.95 && (inside(&b, 2000, 1500, 1000.0, 700.0) - 0.3).abs() < 0.02);
        assert!(inside(&c, 2000, 1500, 1060.0, 700.0) > inside(&a, 2000, 1500, 1060.0, 700.0) + 0.1, "harder is more solid near the rim");
    }

    #[test]
    fn undo_follows_the_order_the_lines_were_drawn_in() {
        let mut r = Region::default();
        let line = vec![[0.0, 0.0], [10.0, 10.0]];
        r.add_stroke(line.clone(), false);
        r.add_stroke(line.clone(), true);
        r.add_stroke(line.clone(), false);
        r.undo_stroke();
        assert_eq!((r.strokes.len(), r.cuts.len()), (1, 1));
        r.undo_stroke();
        assert_eq!((r.strokes.len(), r.cuts.len()), (1, 0));
        r.undo_stroke();
        r.undo_stroke();
        assert!(r.strokes.is_empty() && r.cuts.is_empty());
    }

    #[test]
    fn the_layers_put_back_on_the_picture_give_the_result() {
        let (w, h) = (400usize, 400usize);
        let base = picture(w, h);
        let mut out = base.clone();
        let layers = [Layer { mask: square_mask(), invert: false, ev: -1.0, contrast: 15.0, zones: None, alt: None }, Layer { mask: square_mask(), invert: true, ev: 0.5, contrast: 0.0, zones: None, alt: None }];
        let stages = apply(&mut out, w, h, &layers, &uv_of(w, h), true);
        assert_eq!(stages.len(), 2);
        // lay the layers over the base picture as a layered file does (normal blend, mask as alpha)
        let mut stacked = base.clone();
        for s in stages.iter().flatten() {
            for y in 0..s.h { for x in 0..s.w {
                let (i, a) = ((s.y0 + y) * w + s.x0 + x, s.mask[y * s.w + x] as f32 / 255.0);
                for c in 0..3 { stacked[i][c] = (stacked[i][c] as f32 + a * (s.pixels[y * s.w + x][c] as f32 - stacked[i][c] as f32)).round() as u16; }
            } }
        }
        let worst = out.iter().zip(&stacked).map(|(a, b)| (a[1] as i32 - b[1] as i32).abs()).max().unwrap();
        assert!(worst < 400, "the layers reproduce the result (largest difference {worst} of 65535)");
        // the first selection covers the square: its layer is cut to that area, not the whole picture
        let first = stages[0].as_ref().unwrap();
        assert!(first.w < w && first.h < h, "{}x{}", first.w, first.h);
    }

    #[test]
    fn the_zones_of_a_selection_move_only_those_tones() {
        // a picture rising from black to white from left to right, all of it selected; only zones VII..IX are moved darker
        let (w, h) = (400usize, 400usize);
        let everything = Arc::new(Mask { w: 8, h: 8, a: vec![1.0; 64] });
        let mut adjust = [0.0f32; 11];
        for z in 7..=9 { adjust[z] = -1.0; }
        let lut = crate::zones::zone_curve(&adjust, 70.0);
        let mut out: Vec<[u16; 3]> = (0..w * h).map(|i| { let v = (i % w) as f32 / (w - 1) as f32 * 65535.0; [v as u16; 3] }).collect();
        let before = out.clone();
        apply(&mut out, w, h, &[Layer { mask: everything, invert: false, ev: 0.0, contrast: 0.0, zones: lut, alt: None }], &uv_of(w, h), false);
        let at = |zone: f32| (crate::zones::lightness_of(zone) * (w - 1) as f32) as usize + 200 * w;
        assert!((out[at(3.0)][1] as i32 - before[at(3.0)][1] as i32).abs() < 120, "a dark tone is left alone");
        assert!((out[at(5.0)][1] as i32 - before[at(5.0)][1] as i32).abs() < 120, "so is the middle grey");
        let moved = crate::zones::zone_of(out[at(8.0)][1] as f32 / 65535.0);
        assert!((moved - 7.0).abs() < 0.1, "zone VIII goes one zone darker: {moved}");
    }

    #[test]
    fn outside_the_selection_the_zones_do_not_change_anything() {
        let (w, h) = (400usize, 400usize);
        let mut out = picture(w, h);
        let before = out.clone();
        let lut = crate::zones::zone_curve(&[-1.0; 11], 70.0);
        apply(&mut out, w, h, &[Layer { mask: square_mask(), invert: false, ev: 0.0, contrast: 0.0, zones: lut, alt: None }], &uv_of(w, h), false);
        assert_eq!(out[10 * w + 10], before[10 * w + 10]);
        assert!(out[200 * w + 200][1] < before[200 * w + 200][1], "inside the selection the picture is darker");
    }
}
