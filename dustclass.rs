//! A learned judge of dust candidates. The finders in `dust.rs` propose every spot and hair that could be dust; most of what they
//! propose in a busy picture (twigs, foliage, grass) is picture. This looks at a 160 x 160 patch around a candidate and says how
//! likely it is dust, a hair or a fibre on the film. It is a small forest of decision trees on a few dozen numbers taken from
//! the patch (how deep and sharp the mark is, what shape, how busy its surroundings are), learned from marks that were told
//! apart by looking at them and from spots picked by hand (`stof-test/train.py` makes `dustmodel.json`).
use std::sync::OnceLock;

/// Side of the patch around a candidate, in pixels.
pub const PATCH: usize = 160;
const NF: usize = 17;

/// The patch around (x, y): the brightness of the green channel as the finders see it (`top` is the scan's light end, square root, in
/// steps of 1/255), edge pixels repeated at the border of the picture.
pub fn patch_at(buf: &[[f32; 3]], w: usize, h: usize, top: f32, x: f32, y: f32) -> Vec<f32> {
    let (cx, cy) = (x.round() as i64, y.round() as i64);
    let mut p = Vec::with_capacity(PATCH * PATCH);
    for ty in 0..PATCH as i64 {
        for tx in 0..PATCH as i64 {
            let (sx, sy) = ((cx + tx - PATCH as i64 / 2).clamp(0, w as i64 - 1) as usize, (cy + ty - PATCH as i64 / 2).clamp(0, h as i64 - 1) as usize);
            let v = (buf[sy * w + sx][1] / top).clamp(0.0, 1.0).sqrt();
            p.push((v * 255.0 + 0.5).floor() / 255.0);
        }
    }
    p
}

/// The scan's light end as the finders use it: the brightness 99.5 % of the pixels stay under.
pub fn light_end(buf: &[[f32; 3]]) -> f32 {
    let mut v: Vec<f32> = buf.iter().step_by(97).map(|p| p[1]).collect();
    if v.is_empty() { return 1.0; }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() * 995 / 1000].max(1e-4)
}

/// Gaussian blur with reflected edges, the kernel as `scipy.ndimage.gaussian_filter` makes it (radius 4 sigma, rounded).
fn gaussian(src: &[f32], sigma: f32) -> Vec<f32> {
    let n = PATCH as i64;
    let radius = (4.0 * sigma + 0.5) as i64;
    let mut k: Vec<f32> = (-radius..=radius).map(|i| (-0.5 * (i * i) as f32 / (sigma * sigma)).exp()).collect();
    let s: f32 = k.iter().sum();
    for v in k.iter_mut() { *v /= s; }
    // reflect: d c b a | a b c d | d c b a
    let refl = |i: i64| -> usize { let m = 2 * n; let j = i.rem_euclid(m); (if j < n { j } else { m - 1 - j }) as usize };
    let mut tmp = vec![0f32; PATCH * PATCH];
    for y in 0..PATCH {
        for x in 0..PATCH {
            let mut a = 0.0;
            for (t, kv) in k.iter().enumerate() { a += kv * src[y * PATCH + refl(x as i64 + t as i64 - radius)]; }
            tmp[y * PATCH + x] = a;
        }
    }
    let mut out = vec![0f32; PATCH * PATCH];
    for y in 0..PATCH {
        for x in 0..PATCH {
            let mut a = 0.0;
            for (t, kv) in k.iter().enumerate() { a += kv * tmp[refl(y as i64 + t as i64 - radius) * PATCH + x]; }
            out[y * PATCH + x] = a;
        }
    }
    out
}

fn std_of(v: &[f32]) -> f32 {
    if v.is_empty() { return 0.0; }
    let m = v.iter().sum::<f32>() / v.len() as f32;
    (v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32).sqrt()
}

fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() { return 0.0; }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// The numbers the trees look at, from a patch (see [`patch_at`]).
pub fn features(p: &[f32]) -> [f32; NF] {
    let n = PATCH;
    let dist = |x: usize, y: usize| -> f32 { (y as f32 - n as f32 / 2.0 + 0.5).hypot(x as f32 - n as f32 / 2.0 + 0.5) };
    let mut ring: Vec<f32> = Vec::new();
    for y in 0..n { for x in 0..n { let d = dist(x, y); if (14.0..24.0).contains(&d) { ring.push(p[y * n + x]); } } }
    let rstd = std_of(&ring);
    let rmed = median(&mut ring);
    // the darkest pixel within 4 pixels of the middle
    let c = n / 2;
    let mut core = f32::MAX;
    for y in c - 4..=c + 4 { for x in c - 4..=c + 4 { core = core.min(p[y * n + x]); } }
    let depth = (rmed - core).max(1e-3);
    let thr = rmed - 0.5 * depth;
    // the dark region at the middle (4-connected), the one with most pixels in the 9 x 9 around the middle
    let mut label = vec![0u32; n * n];
    let mut sizes: Vec<usize> = vec![0];
    for start in 0..n * n {
        if label[start] != 0 || !(p[start] < thr) { continue; }
        let id = sizes.len() as u32;
        sizes.push(0);
        let mut stack = vec![start];
        label[start] = id;
        while let Some(i) = stack.pop() {
            sizes[id as usize] += 1;
            let (x, y) = (i % n, i / n);
            let mut push = |j: usize| { if label[j] == 0 && p[j] < thr { label[j] = id; stack.push(j); } };
            if x > 0 { push(i - 1); }
            if x + 1 < n { push(i + 1); }
            if y > 0 { push(i - n); }
            if y + 1 < n { push(i + n); }
        }
    }
    let mut votes = vec![0usize; sizes.len()];
    for y in c - 4..=c + 4 { for x in c - 4..=c + 4 { let l = label[y * n + x] as usize; if l > 0 { votes[l] += 1; } } }
    let best = (1..votes.len()).max_by_key(|&i| (votes[i], std::cmp::Reverse(i))).filter(|&i| votes[i] > 0);
    // gradient of the lightly blurred patch (central differences, one-sided at the edge, as numpy does)
    let sm = gaussian(p, 0.7);
    let grad = |x: usize, y: usize| -> f32 {
        let gx = if x == 0 { sm[y * n + 1] - sm[y * n] } else if x == n - 1 { sm[y * n + n - 1] - sm[y * n + n - 2] } else { (sm[y * n + x + 1] - sm[y * n + x - 1]) / 2.0 };
        let gy = if y == 0 { sm[n + x] - sm[x] } else if y == n - 1 { sm[(n - 1) * n + x] - sm[(n - 2) * n + x] } else { (sm[(y + 1) * n + x] - sm[(y - 1) * n + x]) / 2.0 };
        gx.hypot(gy)
    };
    let (mut area, mut ext, mut elong, mut sharp, mut touches) = (0usize, 0usize, 1.0f32, 0.0f32, 0.0f32);
    if let Some(k) = best {
        let k = k as u32;
        let (mut x0, mut x1, mut y0, mut y1) = (n, 0, n, 0);
        let (mut sx, mut sy) = (0.0f64, 0.0f64);
        for y in 0..n { for x in 0..n { if label[y * n + x] == k { area += 1; sx += x as f64; sy += y as f64; x0 = x0.min(x); x1 = x1.max(x); y0 = y0.min(y); y1 = y1.max(y); } } }
        ext = (y1 - y0).max(x1 - x0) + 1;
        if area > 2 {
            let (mx, my) = (sx / area as f64, sy / area as f64);
            let (mut sxx, mut syy, mut sxy) = (0.0f64, 0.0f64, 0.0f64);
            for y in 0..n { for x in 0..n { if label[y * n + x] == k { let (dx, dy) = (x as f64 - mx, y as f64 - my); sxx += dx * dx; syy += dy * dy; sxy += dx * dy; } } }
            let dn = (area - 1) as f64;
            let (a, b, cc) = (sxx / dn, syy / dn, sxy / dn);
            let tr = a + b;
            let disc = ((a - b) * (a - b) / 4.0 + cc * cc).sqrt();
            let (e0, e1) = (tr / 2.0 + disc, tr / 2.0 - disc);
            elong = (e0 / e1.max(1e-3)).sqrt() as f32;
        } else { elong = (0.1f32 / 0.1).sqrt(); }
        // the border: region pixels with a 4-neighbour outside the region (outside the patch counts as outside)
        let inside = |x: i64, y: i64| -> bool { x >= 0 && y >= 0 && x < n as i64 && y < n as i64 && label[y as usize * n + x as usize] == k };
        let (mut gsum, mut gn) = (0.0f32, 0usize);
        for y in 0..n { for x in 0..n {
            if label[y * n + x] != k { continue; }
            let (xi, yi) = (x as i64, y as i64);
            if !(inside(xi - 1, yi) && inside(xi + 1, yi) && inside(xi, yi - 1) && inside(xi, yi + 1)) { gsum += grad(x, y); gn += 1; }
        } }
        sharp = if gn > 0 { gsum / gn as f32 / depth } else { 0.0 };
        touches = if y0 == 0 || x0 == 0 || y1 == n - 1 || x1 == n - 1 { 1.0 } else { 0.0 };
    }
    let blur3 = gaussian(p, 3.0);
    let (mut hp_far, mut hp_near, mut p_far, mut g_far_edge, mut g_far_n, mut dark_far) = (Vec::new(), Vec::new(), Vec::new(), 0usize, 0usize, 0usize);
    for y in 0..n { for x in 0..n {
        let d = dist(x, y);
        let hp = p[y * n + x] - blur3[y * n + x];
        if d >= 24.0 {
            hp_far.push(hp); p_far.push(p[y * n + x]);
            g_far_n += 1;
            if grad(x, y) > 0.04 { g_far_edge += 1; }
            if p[y * n + x] < thr { dark_far += 1; }
        }
        if (10.0..40.0).contains(&d) { hp_near.push(hp); }
    } }
    let texture = std_of(&hp_far);
    let texnear = std_of(&hp_near);
    let edgefrac = g_far_edge as f32 / g_far_n.max(1) as f32;
    let darkfrac = dark_far as f32 / g_far_n.max(1) as f32;
    let pm = p_far.iter().sum::<f32>() / p_far.len().max(1) as f32;
    [depth, depth / (rmed + 0.05), rmed, rstd, (area as f32).ln_1p(), ext as f32, elong, sharp, touches, texture, edgefrac, darkfrac, texnear,
     pm, std_of(&p_far), depth / (rstd + 0.01), depth / (texnear + 0.01)]
}

#[derive(serde::Deserialize)]
struct Tree { left: Vec<i32>, right: Vec<i32>, feature: Vec<i32>, threshold: Vec<f32>, value: Vec<f32> }

/// A forest of decision trees fitted by gradient boosting: the score is the chance (0..1) that a candidate is dust.
#[derive(serde::Deserialize)]
pub struct Forest { init: f32, rate: f32, trees: Vec<Tree> }

impl Forest {
    pub fn score(&self, f: &[f32; NF]) -> f32 {
        let mut raw = self.init;
        for t in &self.trees {
            let mut i = 0usize;
            while t.left[i] >= 0 {
                i = if f[t.feature[i] as usize] <= t.threshold[i] { t.left[i] as usize } else { t.right[i] as usize };
            }
            raw += self.rate * t.value[i];
        }
        1.0 / (1.0 + (-raw).exp())
    }
}

static MODEL: OnceLock<Option<Forest>> = OnceLock::new();

/// The model that was learned (None when the model file is missing or unreadable).
pub fn model() -> Option<&'static Forest> {
    MODEL.get_or_init(|| serde_json::from_str(include_str!("dustmodel.json")).ok()).as_ref()
}

/// Which of the numbers taken from a patch says how rough the surroundings of a candidate are, and the roughness under which film counts as
/// quiet: a smooth sky, say, where dust shows at once (picture detail hides it, and is what the judge has most trouble with).
pub const ROUGH_NEAR: usize = 12;
pub const QUIET: f32 = 0.012;

/// For each candidate (centre x, y) of a picture: how likely it is dust, a hair or a fibre (0..1) and how rough its surroundings are. Without
/// a model every candidate gets 1.0.
pub fn judge(buf: &[[f32; 3]], w: usize, h: usize, at: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let Some(model) = model() else { return vec![(1.0, 0.0); at.len()] };
    if at.is_empty() { return Vec::new(); }
    let top = light_end(buf);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(at.len());
    let per = at.len().div_ceil(threads);
    let parts: Vec<Vec<(f32, f32)>> = std::thread::scope(|sc| {
        let jobs: Vec<_> = at.chunks(per).map(|chunk| sc.spawn(move || chunk.iter().map(|&(x, y)| { let f = features(&patch_at(buf, w, h, top, x, y)); (model.score(&f), f[ROUGH_NEAR]) }).collect::<Vec<_>>())).collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    });
    parts.into_iter().flatten().collect()
}

/// [`judge`], the scores only.
pub fn score(buf: &[[f32; 3]], w: usize, h: usize, at: &[(f32, f32)]) -> Vec<f32> { judge(buf, w, h, at).into_iter().map(|j| j.0).collect() }

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers taken from four real patches, and what the trees made of them, as computed by the program that learned the trees
    /// (`stof-test/train.py`): the port to Rust has to agree.
    #[test]
    fn features_and_scores_agree_with_the_program_that_learned_them() {
        let bytes = include_bytes!("../testdata/dustmodel_fixture.bin");
        let fix: serde_json::Value = serde_json::from_str(include_str!("../testdata/dustmodel_fixture.json")).expect("fixture json");
        let (feats, scores) = (fix["features"].as_array().expect("features"), fix["scores"].as_array().expect("scores"));
        let model = model().expect("a model");
        assert_eq!(bytes.len(), feats.len() * PATCH * PATCH);
        for (k, (want, score)) in feats.iter().zip(scores).enumerate() {
            let p: Vec<f32> = bytes[k * PATCH * PATCH..(k + 1) * PATCH * PATCH].iter().map(|&b| b as f32 / 255.0).collect();
            let got = features(&p);
            for (i, w) in want.as_array().expect("row").iter().enumerate() {
                let w = w.as_f64().expect("number") as f32;
                assert!((got[i] - w).abs() <= 2e-3 + 2e-3 * w.abs(), "patch {k}, feature {i}: {} against {w}", got[i]);
            }
            let s = model.score(&got);
            let want_s = score.as_f64().expect("score") as f32;
            assert!((s - want_s).abs() < 0.02, "patch {k}: score {s} against {want_s}");
        }
    }

    #[test]
    fn a_crisp_dark_speck_on_quiet_film_scores_higher_than_a_busy_edge() {
        let n = PATCH;
        let noise = |x: usize, y: usize| ((x * 73 + y * 151) % 17) as f32 / 17.0 * 0.01;
        let mut speck = vec![0f32; n * n];
        let mut edge = vec![0f32; n * n];
        for y in 0..n { for x in 0..n {
            speck[y * n + x] = 0.6 + noise(x, y);
            edge[y * n + x] = if x < n / 2 { 0.15 } else { 0.85 } + noise(x, y);
            if (x as f32 - 79.5).hypot(y as f32 - 79.5) < 3.0 { speck[y * n + x] = 0.2; }
        } }
        let m = model().expect("a model");
        assert!(m.score(&features(&speck)) > m.score(&features(&edge)));
    }
}
