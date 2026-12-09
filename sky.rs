//! Finds the sky in a negative, for a burn and dodge selection: the smooth area that hangs from the top of the picture.
//!
//! The scan is reduced (blocks averaged, so the grain is gone), turned into density (the negative's sky is dense), and the
//! places where the density changes slowly are the candidates: sky and clouds change slowly, a skyline, a branch or a
//! building does not. What is connected to the top edge through such places is the sky; clouds with a sharp edge inside it
//! are filled in again (what is enclosed by sky and does not touch the edge of the picture cannot be land); a dark, flat
//! area (a window frame, black film) is not sky. The result is a set of outlines in the same form as lines drawn by hand,
//! so it can be corrected with the pens afterwards.
use lightcraft_raster::{Plane, blur::gaussian};

/// Long edge, in pixels, of the size the sky is looked for at (the size selections are made at).
const WORK_EDGE: usize = 1280;

/// Density change per working pixel (in stops) below which the picture counts as smooth.
const SMOOTH: f32 = 0.055;

/// How many cells the sky is grown into the land, so that the soft edge of a selection (a few cells wide) lies on the land side.
const EDGE_CELLS: usize = 6;

/// The sky at the working size: `mask` is `w` x `h` cells of `s` pixels of the cut-out.
pub struct Sky { pub w: usize, pub h: usize, pub s: usize, pub mask: Vec<bool>, pub share: f32 }

fn percentile(v: &[f32], p: f32) -> f32 {
    let mut s: Vec<f32> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if s.is_empty() { return 0.0; }
    let k = ((s.len() - 1) as f32 * p.clamp(0.0, 1.0)) as usize;
    let (_, m, _) = s.select_nth_unstable_by(k, |a, b| a.total_cmp(b));
    *m
}

/// The density (stops, higher = lighter in the positive) of blocks of the cut-out's green channel, at the working size.
fn density(buf: &[[f32; 3]], cw: usize, ch: usize, s: usize) -> (usize, usize, Vec<f32>) {
    let (w, h) = ((cw / s).max(1), (ch / s).max(1));
    let mut out = vec![0f32; w * h];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in out.chunks_mut(rows * w).enumerate() {
            sc.spawn(move || {
                for (i, o) in chunk.iter_mut().enumerate() {
                    let (x, y) = (i % w, ci * rows + i / w);
                    let (mut sum, mut n) = (0.0f32, 0u32);
                    for yy in (y * s)..((y + 1) * s).min(ch) { for xx in (x * s)..((x + 1) * s).min(cw) { sum += buf[yy * cw + xx][1]; n += 1; } }
                    *o = -(sum / n.max(1) as f32).max(1e-5).log2();
                }
            });
        }
    });
    (w, h, out)
}

/// Where the picture changes slowly: the density gradient (stops per working pixel) after a little smoothing.
fn gradient(d: &[f32], w: usize, h: usize) -> Vec<f32> {
    let sm = gaussian(&Plane::from_fn(w, h, |x, y| d[y * w + x]), 1.0);
    let at = |x: usize, y: usize| sm.data[y * w + x];
    let mut g = vec![0f32; w * h];
    for y in 1..h.saturating_sub(1) { for x in 1..w.saturating_sub(1) {
        let gx = (at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1) - at(x - 1, y - 1) - 2.0 * at(x - 1, y) - at(x - 1, y + 1)) / 8.0;
        let gy = (at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1) - at(x - 1, y - 1) - 2.0 * at(x, y - 1) - at(x + 1, y - 1)) / 8.0;
        g[y * w + x] = gx.hypot(gy);
    } }
    g
}

/// The cells connected to `seeds` through cells where `ok` holds (four neighbours).
fn grow(ok: &[bool], w: usize, h: usize, seeds: &[usize]) -> Vec<bool> {
    let mut seen = vec![false; w * h];
    let mut stack: Vec<usize> = seeds.iter().copied().filter(|&i| ok[i]).collect();
    while let Some(i) = stack.pop() {
        if seen[i] || !ok[i] { continue; }
        seen[i] = true;
        let (x, y) = (i % w, i / w);
        if x > 0 { stack.push(i - 1); }
        if x + 1 < w { stack.push(i + 1); }
        if y > 0 { stack.push(i - w); }
        if y + 1 < h { stack.push(i + w); }
    }
    seen
}

fn dilate(m: &[bool], w: usize, h: usize) -> Vec<bool> {
    (0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        m[i] || (x > 0 && m[i - 1]) || (x + 1 < w && m[i + 1]) || (y > 0 && m[i - w]) || (y + 1 < h && m[i + w])
    }).collect()
}

fn erode(m: &[bool], w: usize, h: usize) -> Vec<bool> {
    (0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        m[i] && (x == 0 || m[i - 1]) && (x + 1 >= w || m[i + 1]) && (y == 0 || m[i - w]) && (y + 1 >= h || m[i + w])
    }).collect()
}

/// The cells of `m` set, with what is not set but enclosed (not connected to the edge of the picture) set as well.
fn fill_holes(m: &[bool], w: usize, h: usize) -> Vec<bool> {
    let free: Vec<bool> = m.iter().map(|v| !v).collect();
    let mut edge = Vec::new();
    for x in 0..w { edge.push(x); edge.push((h - 1) * w + x); }
    for y in 0..h { edge.push(y * w); edge.push(y * w + w - 1); }
    let outside = grow(&free, w, h, &edge);
    (0..w * h).map(|i| !outside[i]).collect()
}

/// The sky of a cut-out (`cw` x `ch`, as the scan lies), when the top of the picture is the `up` edge: 0 the top row, 1 the
/// left column, 2 the bottom row, 3 the right column (the picture turned by `rot` quarter turns, see `cutout_to_preview`).
/// None when no area worth a selection hangs from that edge.
pub fn find_sky(buf: &[[f32; 3]], cw: usize, ch: usize, up: usize) -> Option<Sky> {
    if cw < 16 || ch < 16 || buf.len() < cw * ch { return None; }
    let s = cw.max(ch).div_ceil(WORK_EDGE).max(1);
    let (w, h, d) = density(buf, cw, ch, s);
    if w < 8 || h < 8 { return None; }
    let g = gradient(&d, w, h);
    // how light a cell is in the picture, 0 (the darkest 2 %) to 1 (the lightest 2 %): flat black is not sky
    let (lo, hi) = (percentile(&d, 0.02), percentile(&d, 0.98));
    let lightness = |v: f32| if hi > lo { (v - lo) / (hi - lo) } else { 0.5 };
    let ok: Vec<bool> = (0..w * h).map(|i| g[i] < SMOOTH && lightness(d[i]) > 0.12).collect();
    // seeds: the cells of the top rows
    let band = 3;
    let mut seeds = Vec::new();
    for k in 0..band { for t in 0..(if up % 2 == 0 { w } else { h }) {
        seeds.push(match up % 4 { 0 => k * w + t, 1 => t * w + k, 2 => (h - 1 - k) * w + t, _ => t * w + (w - 1 - k) });
    } }
    let mut sky = grow(&ok, w, h, &seeds);
    // thin leaks (a smooth wall seen through one cell) are cut off by an opening; the dents it makes are filled again
    sky = dilate(&erode(&sky, w, h), w, h);
    sky = grow(&sky, w, h, &seeds);
    sky = fill_holes(&sky, w, h);
    // the edge band between sky and land belongs to neither: take it in, and more, so that the soft edge of the selection lies
    // over the land and not over the sky (a light glow along the skyline otherwise)
    for _ in 0..EDGE_CELLS { sky = dilate(&sky, w, h); }
    let n = sky.iter().filter(|v| **v).count();
    let share = n as f32 / (w * h) as f32;
    if share < 0.05 { return None; }
    // sky hangs from the top and has land below it: a smooth area that also fills the bottom (fog, snow, a dark room, a flat
    // wall) is not what a person means by the sky
    let (along, depth) = if up % 2 == 0 { (w, (h / 10).max(1)) } else { (h, (w / 10).max(1)) };
    let land_cell = |t: usize, k: usize| match up % 4 { 0 => (h - 1 - k) * w + t, 1 => t * w + (w - 1 - k), 2 => k * w + t, _ => t * w + k };
    let reach = (0..along).filter(|&t| (0..depth).any(|k| sky[land_cell(t, k)])).count();
    if reach * 4 > along { return None; }
    Some(Sky { w, h, s, mask: sky, share })
}

/// The outlines of the sky in pixels of the cut-out: (outer outlines, holes). Every outline is closed (its first point is
/// its last) and simplified; where the sky reaches the edge of the picture the outline leaves it.
pub fn outlines(sky: &Sky, cw: usize, ch: usize) -> (Vec<Vec<[f32; 2]>>, Vec<Vec<[f32; 2]>>) {
    let (w, h) = (sky.w, sky.h);
    let inside = |x: i32, y: i32| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && sky.mask[y as usize * w + x as usize];
    // directed edges with the sky on the right: (from, to)
    let mut edges: Vec<((i32, i32), (i32, i32))> = Vec::new();
    for y in 0..h as i32 { for x in 0..w as i32 {
        if !inside(x, y) { continue; }
        if !inside(x, y - 1) { edges.push(((x, y), (x + 1, y))); }
        if !inside(x + 1, y) { edges.push(((x + 1, y), (x + 1, y + 1))); }
        if !inside(x, y + 1) { edges.push(((x + 1, y + 1), (x, y + 1))); }
        if !inside(x - 1, y) { edges.push(((x, y + 1), (x, y))); }
    } }
    let mut out_of: std::collections::HashMap<(i32, i32), Vec<usize>> = std::collections::HashMap::new();
    for (i, e) in edges.iter().enumerate() { out_of.entry(e.0).or_default().push(i); }
    let mut used = vec![false; edges.len()];
    let mut loops: Vec<Vec<(i32, i32)>> = Vec::new();
    for start in 0..edges.len() {
        if used[start] { continue; }
        let mut pts = vec![edges[start].0];
        let mut cur = start;
        loop {
            used[cur] = true;
            let to = edges[cur].1;
            if to == edges[start].0 { break; }
            pts.push(to);
            // at a vertex where two outlines touch, keep to the right (the sky on the right stays one piece)
            let (dx, dy) = (to.0 - edges[cur].0.0, to.1 - edges[cur].0.1);
            let next = out_of.get(&to).and_then(|c| {
                let free: Vec<usize> = c.iter().copied().filter(|&e| !used[e]).collect();
                free.iter().copied().find(|&e| { let (ex, ey) = (edges[e].1.0 - to.0, edges[e].1.1 - to.1); ex * -dy + ey * dx > 0 })
                    .or_else(|| free.first().copied())
            });
            match next { Some(e) => cur = e, None => break }
        }
        if pts.len() >= 4 { loops.push(pts); }
    }
    let area = |p: &[(i32, i32)]| -> f64 { (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); a.0 as f64 * b.1 as f64 - b.0 as f64 * a.1 as f64 }).sum::<f64>() / 2.0 };
    // where the sky meets the edge of the picture the outline goes on outside it, so the selection still closes when the frame is
    // changed afterwards (a smaller or a moved frame); the margin is a quarter of the picture
    let ext = 0.25 * cw.max(ch) as f32;
    let to_cut = |p: &(i32, i32)| -> [f32; 2] {
        let axis = |v: i32, cells: usize, size: usize| if v <= 0 { -ext } else if v as usize >= cells { size as f32 + ext } else { v as f32 * sky.s as f32 };
        [axis(p.0, w, cw), axis(p.1, h, ch)]
    };
    let (mut strokes, mut cuts) = (Vec::new(), Vec::new());
    for l in loops {
        let a = area(&l);
        if a.abs() < 6.0 { continue; }
        let mut pts: Vec<[f32; 2]> = simplify(&l.iter().map(to_cut).collect::<Vec<_>>(), 0.7 * sky.s as f32);
        if pts.len() < 4 { continue; }
        let first = pts[0];
        pts.push(first);
        // with the sky on the right (y down) an outer outline runs clockwise on screen, which has a positive area here
        if a > 0.0 { strokes.push(pts); } else { cuts.push(pts); }
    }
    (strokes, cuts)
}

/// Douglas-Peucker on a closed outline (given without its closing point).
fn simplify(p: &[[f32; 2]], eps: f32) -> Vec<[f32; 2]> {
    if p.len() < 5 { return p.to_vec(); }
    // split at the two points farthest apart (along the order) so a closed outline has two chains to simplify
    let far = (1..p.len()).max_by(|&a, &b| dist(p[0], p[a]).total_cmp(&dist(p[0], p[b]))).unwrap_or(1);
    let mut keep = vec![false; p.len()];
    keep[0] = true;
    keep[far] = true;
    rdp(p, 0, far, eps, &mut keep);
    let mut tail: Vec<[f32; 2]> = p[far..].to_vec();
    tail.push(p[0]);
    let mut keep2 = vec![false; tail.len()];
    keep2[0] = true;
    *keep2.last_mut().unwrap_or(&mut false) = true;
    let last = tail.len() - 1;
    rdp(&tail, 0, last, eps, &mut keep2);
    let mut out: Vec<[f32; 2]> = (0..far).filter(|&i| keep[i]).map(|i| p[i]).collect();
    out.extend((0..last).filter(|&i| keep2[i]).map(|i| tail[i]));
    out
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 { (a[0] - b[0]).hypot(a[1] - b[1]) }

fn rdp(p: &[[f32; 2]], a: usize, b: usize, eps: f32, keep: &mut [bool]) {
    if b <= a + 1 { return; }
    let (pa, pb) = (p[a], p[b]);
    let len = dist(pa, pb).max(1e-6);
    let (mut worst, mut at) = (0.0f32, a);
    for i in a + 1..b {
        let d = ((pb[0] - pa[0]) * (pa[1] - p[i][1]) - (pa[0] - p[i][0]) * (pb[1] - pa[1])).abs() / len;
        if d > worst { worst = d; at = i; }
    }
    if worst > eps { keep[at] = true; rdp(p, a, at, eps, keep); rdp(p, at, b, eps, keep); }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A negative of a sky (dense = small values, a slow gradient with a soft cloud), a skyline of buildings with windows,
    /// and a dark flat bar at the left edge.
    fn scene(cw: usize, ch: usize) -> Vec<[f32; 3]> {
        (0..cw * ch).map(|i| {
            let (x, y) = ((i % cw) as f32, (i / cw) as f32);
            let horizon = ch as f32 * 0.55;
            let v = if x < cw as f32 * 0.05 { 0.9 } // clear film at the left edge: black in the positive
            else if y < horizon - 40.0 * ((x * 0.02).sin() > 0.5) as u8 as f32 && !(x > cw as f32 * 0.5 && x < cw as f32 * 0.5 + 200.0 && y > horizon - 150.0) {
                // sky: gets denser towards the top, with a soft cloud
                let cloud = (-(((x - cw as f32 * 0.6).powi(2) + (y - horizon * 0.4).powi(2)) / 90_000.0)).exp();
                0.12 + 0.10 * (y / horizon) - 0.05 * cloud
            } else {
                // buildings and ground: busy
                0.45 + 0.3 * (((x * 0.7).sin() * (y * 0.9).sin()) > 0.0) as u8 as f32
            };
            [v, v, v]
        }).collect()
    }

    #[test]
    fn the_smooth_area_at_the_top_is_the_sky_and_the_buildings_and_the_dark_bar_are_not() {
        let (cw, ch) = (1600usize, 1000usize);
        let sky = find_sky(&scene(cw, ch), cw, ch, 0).expect("a sky");
        let at = |x: usize, y: usize| sky.mask[(y / sky.s) * sky.w + x / sky.s];
        assert!(at(800, 100), "open sky");
        assert!(at(960, 150), "the soft cloud is part of the sky");
        assert!(!at(800, 800), "buildings are not sky");
        assert!(!at(30, 100), "a flat dark bar is not sky");
        assert!(sky.share > 0.3 && sky.share < 0.6);
    }

    #[test]
    fn nothing_is_found_where_the_picture_is_busy_all_over() {
        let (cw, ch) = (800usize, 600usize);
        let busy: Vec<[f32; 3]> = (0..cw * ch).map(|i| { let v = 0.2 + 0.5 * (((i % cw) as f32 * 0.6).sin() * ((i / cw) as f32 * 0.8).sin() > 0.0) as u8 as f32; [v, v, v] }).collect();
        assert!(find_sky(&busy, cw, ch, 0).is_none());
    }

    #[test]
    fn the_up_edge_decides_which_side_the_sky_hangs_from() {
        // the same scene turned a quarter: the sky is now at the left edge, and `up` = 1 finds it
        let (cw, ch) = (1000usize, 1600usize);
        let a = scene(ch, cw);
        let turned: Vec<[f32; 3]> = (0..cw * ch).map(|i| { let (x, y) = (i % cw, i / cw); a[x * ch + (ch - 1 - y)] }).collect();
        let sky = find_sky(&turned, cw, ch, 1).expect("a sky");
        assert!(sky.mask[(100 / sky.s) * sky.w + 100 / sky.s] || sky.mask[(800 / sky.s) * sky.w + 100 / sky.s], "the sky is at the left");
        assert!(find_sky(&turned, cw, ch, 3).is_none() || !find_sky(&turned, cw, ch, 3).map(|s| s.mask[(800 / s.s) * s.w + (cw - 100) / s.s]).unwrap_or(false));
    }

    #[test]
    fn the_outlines_make_a_selection_that_still_closes_when_the_frame_is_changed_afterwards() {
        use crate::dodge::{mask_for, Region};
        let (cw, ch) = (1600usize, 1000usize);
        let sky = find_sky(&scene(cw, ch), cw, ch, 0).expect("a sky");
        let (strokes, cuts) = outlines(&sky, cw, ch);
        assert!(!strokes.is_empty());
        for s in &strokes { assert_eq!(s.first(), s.last(), "closed"); }
        let region = Region::sky(strokes, cuts);
        let at = |m: &crate::dodge::Mask, x: f32, y: f32, w: usize, h: usize| m.sample(x / w as f32, y / h as f32);
        // the frame it was found in
        let m = mask_for(&region, cw, ch, 1, &|x, y| (x, y));
        assert!(at(&m, 800.0, 100.0, cw, ch) > 0.9 && at(&m, 800.0, 800.0, cw, ch) < 0.1, "sky in, buildings out");
        // a smaller frame inside it (100 pixels in from the left and the top, 200 off the right edge): the same picture, cut closer
        let (cw2, ch2) = (cw - 300, ch - 150);
        let m = mask_for(&region, cw2, ch2, 2, &|x, y| (x - 100.0, y - 150.0));
        assert!(at(&m, 700.0, 50.0, cw2, ch2) > 0.9, "the sky at the top of the smaller frame is still selected");
        assert!(at(&m, 700.0, 700.0, cw2, ch2) < 0.1, "and the buildings are not");
        // a larger frame around it: the sky goes on above the old top edge and past the sides
        let (cw3, ch3) = (cw + 200, ch + 100);
        let m = mask_for(&region, cw3, ch3, 3, &|x, y| (x + 100.0, y + 100.0));
        assert!(at(&m, 400.0, 40.0, cw3, ch3) > 0.9, "above the old frame's top edge");
        assert!(at(&m, cw3 as f32 - 60.0, 300.0, cw3, ch3) > 0.9, "past the old frame's right edge");
    }
}
