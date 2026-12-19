//! The zone system on a picture: every tone falls in one of eleven zones, 0 (black) to X (white), with V the middle grey
//! (18% reflectance). Here a zone is a step of the picture's own lightness: from black to middle grey in five equal
//! steps, from middle grey to white in five more, so it can be read straight off the print.

/// Number of zones, 0..=X.
pub const ZONES: usize = 11;

/// Roman numerals of the zones (0 for black).
pub const ROMAN: [&str; ZONES] = ["0", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];

/// The colour of every zone in the overlay: black, through blue, teal and green to yellow, orange and pink, to white.
pub const COLORS: [[u8; 3]; ZONES] = [
    [0, 0, 0], [25, 25, 140], [30, 70, 215], [20, 160, 190], [40, 190, 110], [140, 205, 50],
    [235, 220, 40], [245, 185, 40], [245, 140, 50], [240, 120, 165], [255, 255, 255],
];

/// The display-encoded (sRGB) value of middle grey, 18% of the light.
pub(crate) fn mid_grey() -> f32 { lightcraft_film::color::srgb_encode(0.18) }

/// The highest 8-bit value that still lies in zone 0 (black without detail: below half a zone), and the lowest that lies in
/// zone X (white without detail: from nine and a half). Zone 0 and zone X are not one value for the computer but a range, and all
/// of it is clipped, at the black end and at the white end alike.
pub fn zone0_max() -> u8 { (0..=255u8).rev().find(|v| zone_of(*v as f32 / 255.0) < 0.5).unwrap_or(0) }
pub fn zone10_min() -> u8 { (0..=255u8).find(|v| zone_of(*v as f32 / 255.0) >= 9.5).unwrap_or(255) }

/// The zone (0.0..=10.0) of a display-encoded lightness (0..1): V is middle grey.
pub fn zone_of(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    let mid = mid_grey();
    if v <= mid { 5.0 * v / mid } else { 5.0 + 5.0 * (v - mid) / (1.0 - mid) }
}

/// The display-encoded lightness at the centre of a zone (the inverse of [`zone_of`]).
pub fn lightness_of(zone: f32) -> f32 {
    let z = zone.clamp(0.0, 10.0);
    let mid = mid_grey();
    if z <= 5.0 { mid * z / 5.0 } else { mid + (1.0 - mid) * (z - 5.0) / 5.0 }
}

/// A big enough patch of one zone, with the place a numeral is put (0..1 of the picture).
#[derive(Clone, Copy, Debug)]
pub struct ZoneLabel { pub zone: u8, pub x: f32, pub y: f32, pub area: f32 }

/// The zone of every pixel of a picture (reduced to at most `max_edge` along its long side), and what follows from it.
pub struct ZoneField {
    pub w: usize,
    pub h: usize,
    /// The zone of each pixel, 0..=10 (rounded to the nearest).
    pub zone: Vec<u8>,
    /// The share of the picture in each zone (adds up to 1).
    pub shares: [f32; ZONES],
    /// The biggest patches, for the numerals on the picture (largest first).
    pub labels: Vec<ZoneLabel>,
}

impl ZoneField {
    /// The zone at (u, v) in 0..1 of the picture.
    pub fn at(&self, u: f32, v: f32) -> Option<u8> {
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) || self.w == 0 { return None; }
        Some(self.zone[((v * self.h as f32) as usize).min(self.h - 1) * self.w + ((u * self.w as f32) as usize).min(self.w - 1)])
    }
}

/// The zone field of an 8-bit RGB picture (display-encoded), reduced by averaging blocks of pixels.
pub fn zone_field(rgb: &[u8], w: usize, h: usize, max_edge: usize) -> ZoneField {
    if w == 0 || h == 0 || rgb.len() < w * h * 3 { return ZoneField { w: 0, h: 0, zone: Vec::new(), shares: [0.0; ZONES], labels: Vec::new() }; }
    let st = w.max(h).div_ceil(max_edge.max(1)).max(1);
    let (fw, fh) = ((w / st).max(1), (h / st).max(1));
    // the lightness of the reduced picture, a little smoothed so grain does not speckle the zones
    let mut luma = Vec::with_capacity(fw * fh);
    for y in 0..fh { for x in 0..fw {
        let mut sum = 0.0f32;
        for dy in 0..st { for dx in 0..st {
            let i = ((y * st + dy).min(h - 1) * w + (x * st + dx).min(w - 1)) * 3;
            sum += 0.2126 * rgb[i] as f32 + 0.7152 * rgb[i + 1] as f32 + 0.0722 * rgb[i + 2] as f32;
        } }
        luma.push(sum / (st * st) as f32 / 255.0);
    } }
    let plane = lightcraft_raster::Plane::from_fn(fw, fh, |x, y| luma[y * fw + x]);
    let smooth = lightcraft_raster::blur::gaussian(&plane, 2.0);
    let zone: Vec<u8> = smooth.data.iter().map(|&v| zone_of(v).round() as u8).collect();
    let mut counts = [0usize; ZONES];
    for &z in &zone { counts[z as usize] += 1; }
    let mut shares = [0.0; ZONES];
    for (s, c) in shares.iter_mut().zip(counts) { *s = c as f32 / zone.len() as f32; }
    let labels = patches(&zone, fw, fh);
    ZoneField { w: fw, h: fh, zone, shares, labels }
}

/// The largest connected patches of one zone, each with a point inside it that lies close to its centre.
fn patches(zone: &[u8], w: usize, h: usize) -> Vec<ZoneLabel> {
    let n = w * h;
    let min_area = (n as f32 * 0.004) as usize;
    let mut seen = vec![false; n];
    let mut out = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut members: Vec<usize> = Vec::new();
    for start in 0..n {
        if seen[start] { continue; }
        let z = zone[start];
        stack.push(start);
        seen[start] = true;
        members.clear();
        while let Some(i) = stack.pop() {
            members.push(i);
            let (x, y) = (i % w, i / w);
            let mut visit = |j: usize| if !seen[j] && zone[j] == z { seen[j] = true; stack.push(j); };
            if x > 0 { visit(i - 1); }
            if x + 1 < w { visit(i + 1); }
            if y > 0 { visit(i - w); }
            if y + 1 < h { visit(i + w); }
        }
        if members.len() < min_area.max(8) { continue; }
        let (mut sx, mut sy) = (0.0f64, 0.0f64);
        for &i in &members { sx += (i % w) as f64; sy += (i / w) as f64; }
        let (cx, cy) = ((sx / members.len() as f64) as f32, (sy / members.len() as f64) as f32);
        // a numeral sits on the patch itself: the member closest to the centre (a ring or a crescent has its centre outside)
        let best = members.iter().copied().min_by(|&a, &b| {
            let da = ((a % w) as f32 - cx).powi(2) + ((a / w) as f32 - cy).powi(2);
            let db = ((b % w) as f32 - cx).powi(2) + ((b / w) as f32 - cy).powi(2);
            da.total_cmp(&db)
        }).unwrap_or(start);
        out.push(ZoneLabel { zone: z, x: ((best % w) as f32 + 0.5) / w as f32, y: ((best / w) as f32 + 0.5) / h as f32, area: members.len() as f32 / n as f32 });
    }
    out.sort_by(|a, b| b.area.total_cmp(&a.area));
    out.truncate(40);
    out
}

/// The picture as coarse cells (`cells` along the long side), each with the zone that most of it is in.
pub fn zone_grid(f: &ZoneField, cells: usize) -> (usize, usize, Vec<u8>) {
    if f.w == 0 { return (0, 0, Vec::new()); }
    let st = f.w.max(f.h).div_ceil(cells.max(1)).max(1);
    let (gw, gh) = (f.w.div_ceil(st), f.h.div_ceil(st));
    let mut out = Vec::with_capacity(gw * gh);
    for gy in 0..gh { for gx in 0..gw {
        let mut counts = [0u32; ZONES];
        for y in gy * st..((gy + 1) * st).min(f.h) { for x in gx * st..((gx + 1) * st).min(f.w) { counts[f.zone[y * f.w + x] as usize] += 1; } }
        out.push(counts.iter().enumerate().max_by_key(|(_, c)| **c).map(|(z, _)| z as u8).unwrap_or(0));
    } }
    (gw, gh, out)
}


/// The change of a zone setting at zone coordinate `z` (0..10): each zone keeps its own value over the middle of its
/// range, and towards the next zone it glides over a band of `feather` (0..1; 1 = from centre to centre).
fn stops_at(adjust: &[f32; ZONES], z: f32, feather: f32) -> f32 {
    let z = z.clamp(0.0, 10.0);
    let n = z.round() as usize;
    let d = z - n as f32;
    let h = (feather.clamp(0.0, 1.0) * 0.5).max(0.02);
    if d.abs() <= 0.5 - h { return adjust[n]; }
    let m = if d > 0.0 { (n + 1).min(ZONES - 1) } else { n.saturating_sub(1) };
    let t = ((d.abs() - (0.5 - h)) / (2.0 * h)).clamp(0.0, 1.0);
    let w = t * t * (3.0 - 2.0 * t);
    adjust[n] * (1.0 - w) + adjust[m] * w
}

/// Every zone moved up or down by a number of zones (1.0 = one zone lighter, as the overlay shows them), as a lookup
/// table over the display-encoded lightness: `lut[i]` is the new lightness for the lightness `i / (len - 1)`. `feather`
/// (0..100) sets how softly one zone's move glides into the next one's: no steps in the picture. None when nothing is moved.
pub fn zone_curve(adjust: &[f32; ZONES], feather: f32) -> Option<Vec<f32>> {
    if adjust.iter().all(|a| a.abs() < 1e-4) { return None; }
    const N: usize = 4096;
    let mut lut = Vec::with_capacity(N);
    let mut highest = 0.0f32;
    for i in 0..N {
        let v = i as f32 / (N - 1) as f32;
        let z = zone_of(v);
        let moved = lightness_of((z + stops_at(adjust, z, feather / 100.0)).clamp(0.0, 10.0));
        // a tone never goes below one that was darker before it
        highest = highest.max(moved);
        lut.push(highest);
    }
    Some(lut)
}

/// The value of a [`zone_curve`] table at `v` (0..1), interpolated.
pub fn curve_at(lut: &[f32], v: f32) -> f32 {
    let x = v.clamp(0.0, 1.0) * (lut.len() - 1) as f32;
    let i = (x.floor() as usize).min(lut.len() - 2);
    let f = x - i as f32;
    lut[i] * (1.0 - f) + lut[i + 1] * f
}


/// Where a picture is clipped: pure white (highlights) or pure black (shadows), at a reduced size.
pub struct ClipField {
    pub w: usize,
    pub h: usize,
    /// Per cell: bit 0 = a clipped highlight lies in it, bit 1 = a clipped shadow does.
    pub flags: Vec<u8>,
    /// The share of the picture's pixels that is clipped at the white end and at the black end (0..1).
    pub highlights: f32,
    pub shadows: f32,
    /// For the conversion's field: the share of the picture that is at its white point alone (`highlights` also holds what ends in
    /// zone X), after burn and dodge. For the picture itself the same as `highlights`.
    pub point_highlights: f32,
    /// For the conversion's field: the share of the picture the conversion cuts off at its black point alone (`shadows` also holds
    /// what ends in zone 0). For the picture itself the same as `shadows`.
    pub point_shadows: f32,
    /// For the conversion's field: the same two shares (white point, black point alone) as they were before burn and dodge, which
    /// the hints about the measurement (Witclip, Zwartclip, Randmarge) are about. Equal to `highlights` and `point_shadows` unless
    /// [`ClipField::set_plain_shares`] was called.
    pub plain_highlights: f32,
    pub plain_point_shadows: f32,
    /// For the picture itself (not for the conversion): per cell the darkest pixel's highest channel and the lightest pixel's
    /// lowest channel (0..255), and the spread of both over all pixels, so the levels that count as white and black can be
    /// chosen afterwards (see [`ClipField::flag_at`] and [`ClipField::shares_at`]). Empty for the conversion's field.
    pub dark: Vec<u8>,
    pub light: Vec<u8>,
    pub dark_hist: Vec<u32>,
    pub light_hist: Vec<u32>,
    pub counted: usize,
}

impl ClipField {
    pub fn empty() -> ClipField { ClipField { w: 0, h: 0, flags: Vec::new(), highlights: 0.0, shadows: 0.0, point_highlights: 0.0, point_shadows: 0.0, plain_highlights: 0.0, plain_point_shadows: 0.0, dark: Vec::new(), light: Vec::new(), dark_hist: Vec::new(), light_hist: Vec::new(), counted: 0 } }

    /// The flags of cell `i` when every pixel with all channels up to `black` counts as black and every pixel with all channels
    /// from `white` up as white. A field of the conversion has its own flags.
    pub fn flag_at(&self, i: usize, black: u8, white: u8) -> u8 {
        if self.dark.is_empty() { return self.flags[i]; }
        (self.light[i] >= white) as u8 | (((self.dark[i] <= black) as u8) << 1)
    }

    /// Takes the shares of the conversion's own cut-off (white point, black point) from `plain`, the flags as they were before burn
    /// and dodge, with the same size and margin as the flags this field was made from.
    pub fn set_plain_shares(&mut self, plain: &[u8], w: usize, h: usize, margin: (f32, f32)) {
        if w == 0 || h == 0 || plain.len() < w * h { return; }
        let (mx, my) = ((w as f32 * margin.0.clamp(0.0, 0.4)) as usize, (h as f32 * margin.1.clamp(0.0, 0.4)) as usize);
        let (mut hi, mut point, mut counted) = (0usize, 0usize, 0usize);
        for y in my..h - my { for x in mx..w - mx {
            counted += 1;
            let f = plain[y * w + x];
            if f & 1 != 0 { hi += 1; }
            if f & 2 != 0 { point += 1; }
        } }
        let n = counted.max(1) as f32;
        (self.plain_highlights, self.plain_point_shadows) = (hi as f32 / n, point as f32 / n);
    }

    /// The share of the picture that is white and black with those levels (0..1): (highlights, shadows).
    pub fn shares_at(&self, black: u8, white: u8) -> (f32, f32) {
        if self.dark_hist.is_empty() || self.counted == 0 { return (self.highlights, self.shadows); }
        let n = self.counted as f32;
        let lo: u32 = self.dark_hist[..=black as usize].iter().sum();
        let hi: u32 = self.light_hist[white as usize..].iter().sum();
        (hi as f32 / n, lo as f32 / n)
    }
}

/// The clipping of an 8-bit RGB picture. A pixel is a clipped highlight when all its channels are at least 254 and a clipped
/// shadow when all are at most 1 (the 8-bit picture is the 16-bit result shifted down, so these are what reaches the
/// ends). The field shows a cell as clipped when any pixel in it is, so a single clipped pixel does not disappear when the
/// picture is reduced. A band of `margin` along the edges is left out, for the black edge of the film that is deliberately part of
/// the cut-out: (the share of the width on each side, the share of the height on each side).
pub fn clip_field(rgb: &[u8], w: usize, h: usize, max_edge: usize, margin: (f32, f32)) -> ClipField {
    if w == 0 || h == 0 || rgb.len() < w * h * 3 { return ClipField::empty(); }
    let st = w.max(h).div_ceil(max_edge.max(1)).max(1);
    let (fw, fh) = (w.div_ceil(st), h.div_ceil(st));
    let mut flags = vec![0u8; fw * fh];
    let (mut dark, mut light) = (vec![255u8; fw * fh], vec![0u8; fw * fh]);
    let (mut dark_hist, mut light_hist) = (vec![0u32; 256], vec![0u32; 256]);
    let (mut hi, mut lo, mut counted) = (0usize, 0usize, 0usize);
    let (mx, my) = ((w as f32 * margin.0.clamp(0.0, 0.4)) as usize, (h as f32 * margin.1.clamp(0.0, 0.4)) as usize);
    for y in my..h - my { for x in mx..w - mx {
        counted += 1;
        let i = (y * w + x) * 3;
        let (a, b, c) = (rgb[i], rgb[i + 1], rgb[i + 2]);
        let f = if a >= 254 && b >= 254 && c >= 254 { hi += 1; 1 } else if a <= 1 && b <= 1 && c <= 1 { lo += 1; 2 } else { 0 };
        let cell = (y / st) * fw + x / st;
        flags[cell] |= f;
        let (top, bottom) = (a.max(b).max(c), a.min(b).min(c));
        dark[cell] = dark[cell].min(top);
        light[cell] = light[cell].max(bottom);
        dark_hist[top as usize] += 1;
        light_hist[bottom as usize] += 1;
    } }
    let n = counted.max(1) as f32;
    ClipField { w: fw, h: fh, flags, highlights: hi as f32 / n, shadows: lo as f32 / n, point_highlights: hi as f32 / n, point_shadows: lo as f32 / n, plain_highlights: hi as f32 / n, plain_point_shadows: lo as f32 / n, dark, light, dark_hist, light_hist, counted }
}


/// The clipping of the conversion itself, from the flags it made per pixel (bit 0 = at its white point, bit 1 = at its black
/// point, bit 2 = ends in zone 0, black without detail, bit 3 = lifted clear of black by the Zwartclip lift: then bit 1 is no
/// warning, bit 4 = ends in zone X, white without detail; see `Positive::clip`), at a reduced size, with the same margin as [`clip_field`]. The share cut off at the black point
/// alone (`point_shadows`) counts bit 1 whatever bit 3 says: it is about the measurement.
pub fn clip_field_from_flags(flags: &[u8], w: usize, h: usize, max_edge: usize, margin: (f32, f32)) -> ClipField {
    if w == 0 || h == 0 || flags.len() < w * h { return ClipField::empty(); }
    let st = w.max(h).div_ceil(max_edge.max(1)).max(1);
    let (fw, fh) = (w.div_ceil(st), h.div_ceil(st));
    let mut cells = vec![0u8; fw * fh];
    let (mut hi, mut white_point, mut lo, mut point, mut counted) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let (mx, my) = ((w as f32 * margin.0.clamp(0.0, 0.4)) as usize, (h as f32 * margin.1.clamp(0.0, 0.4)) as usize);
    for y in my..h - my { for x in mx..w - mx {
        counted += 1;
        let f = flags[y * w + x];
        // white: cut off at the white point or ends in zone X, like black with zone 0
        let white = f & (1 | 16) != 0;
        if white { hi += 1; }
        if f & 1 != 0 { white_point += 1; }
        if f & 2 != 0 { point += 1; }
        // black: cut off at the black point (unless the Zwartclip lift has taken it well clear of black, bit 3) or ends in zone 0
        let black = (f & 2 != 0 && f & 8 == 0) || f & 4 != 0;
        if black { lo += 1; }
        // a cell shows black when something in it is
        cells[(y / st) * fw + x / st] |= (white as u8) | ((black as u8) << 1);
    } }
    let n = counted.max(1) as f32;
    ClipField { highlights: hi as f32 / n, point_highlights: white_point as f32 / n, shadows: lo as f32 / n, point_shadows: point as f32 / n, plain_highlights: white_point as f32 / n, plain_point_shadows: point as f32 / n, w: fw, h: fh, flags: cells, ..ClipField::empty() }
}


/// The contrast of the slider beyond the engine's ±50, as a curve of its own (a lookup table over the display-encoded
/// lightness, like [`zone_curve`]): `extra` is what lies beyond ±50 (so 50 at a slider value of 100). It is the same S-curve
/// the engine's slider makes, with the steepness that `extra` adds; below 0 the same pull towards flat. None for no extra.
pub fn contrast_curve(extra: f32) -> Option<Vec<f32>> {
    if !extra.is_finite() || extra.abs() < 1e-4 { return None; }
    const N: usize = 4096;
    const MAX_STEEPNESS: f32 = 10.0;
    let k = extra.clamp(-100.0, 100.0) / 50.0 * 4.0;
    let sigmoid = |x: f32| 1.0 / (1.0 + (-x).exp());
    Some((0..N).map(|i| {
        let y = i as f32 / (N - 1) as f32;
        if k > 0.0 { let half = sigmoid(k * 0.5) - 0.5; (0.5 + 0.5 * (sigmoid(k * (y - 0.5)) - 0.5) / half).clamp(0.0, 1.0) } else { y + (0.5 - y) * (-k / MAX_STEEPNESS) }
    }).collect())
}

/// Shadows and midtones as dark as in Sebastião Salgado's *Amazônia*, with the highlights where they were, as a curve over the
/// display-encoded lightness (a lookup table, like [`zone_curve`]). `strength` is 0..100; None for 0. The points come from laying how the
/// tones of photos from the book are spread next to those of digital photos converted here: the lights of the two are as light, the
/// lower half of his lies about a zone deeper.
pub fn salgado_curve(strength: f32) -> Option<Vec<f32>> {
    // where a lightness (of 255) goes at full strength; from 205 up nothing changes
    const TO: [(f32, f32); 10] = [(0.0, 0.0), (23.0, 15.0), (44.0, 29.0), (65.0, 42.0), (106.0, 82.0), (140.0, 119.0), (162.0, 148.0), (188.0, 186.0), (205.0, 205.0), (255.0, 255.0)];
    look_curve(strength, &TO, true)
}

/// Don McCullin's landscapes (*The Landscape*): a good deal darker than Salgado's, through the whole range. Thirty-odd thumbnails of
/// the book's pictures were measured: the median grey lies near 65 of 255 (a plain conversion here: 120 to 126), the lower quarter near
/// 25 to 50, the deepest shadows are heavy but not shut (the first percentile 5 to 25), and the lights are few and small (water, a
/// path, a break in the clouds): even the 98th percentile mostly lies at 160 to 230. So the whole picture sinks, middle grey 120 goes to
/// about 66 (Salgado: 98), and what is light keeps its place at the top, in a steep rise, so the small lights still shine. The very
/// top is not touched: the white of the paper stays. `strength` is 0..100; None for 0.
pub fn mccullin_curve(strength: f32) -> Option<Vec<f32>> {
    const TO: [(f32, f32); 11] = [(0.0, 0.0), (23.0, 10.0), (44.0, 19.0), (65.0, 29.0), (106.0, 55.0), (140.0, 82.0), (162.0, 106.0), (188.0, 142.0), (205.0, 164.0), (230.0, 208.0), (255.0, 255.0)];
    look_curve(strength, &TO, false)
}

/// The global half of Ansel Adams' print: a gentle S, with deep blacks below the middle and luminous whites above it, and the very top
/// kept clean. The other half (the dodging and burning he did all over the picture) cannot be a curve: see `effects::adams_delta`.
/// `strength` is 0..100; None for 0.
pub fn adams_curve(strength: f32) -> Option<Vec<f32>> {
    const TO: [(f32, f32); 11] = [(0.0, 0.0), (23.0, 17.0), (44.0, 36.0), (65.0, 55.0), (106.0, 98.0), (140.0, 138.0), (162.0, 164.0), (188.0, 198.0), (205.0, 217.0), (230.0, 241.0), (255.0, 255.0)];
    look_curve(strength, &TO, false)
}

/// A look as a curve: the lightness `x` of 255 goes to `y` at the points `to` (in rising order of x, from (0, 0) to (255, 255)), and
/// `strength` (0..100) takes that part of the way from the plain picture; `flat_top`: the last two points lie on the plain line and
/// join it smoothly. A lookup table like [`zone_curve`]; None for no strength.
fn look_curve(strength: f32, to: &[(f32, f32)], flat_top: bool) -> Option<Vec<f32>> {
    if !strength.is_finite() || strength < 0.5 { return None; }
    let k = strength.min(100.0) / 100.0;
    // a monotone cubic through the points (Fritsch and Carlson): no corners, and no tone turns back
    let n = to.len();
    let step: Vec<f32> = to.windows(2).map(|p| (p[1].1 - p[0].1) / (p[1].0 - p[0].0)).collect();
    let mut slope = vec![step[0]; n];
    for i in 1..n - 1 {
        let (before, after) = (to[i].0 - to[i - 1].0, to[i + 1].0 - to[i].0);
        let (a, b) = (2.0 * after + before, after + 2.0 * before);
        slope[i] = (a + b) / (a / step[i - 1] + b / step[i]);
    }
    // Salgado leaves everything from 205 up as it was: the last two points join the plain line (slope 1); a look that moves the top
    // as well keeps the slope its points give and only runs out along the last step
    if flat_top { (slope[n - 2], slope[n - 1]) = (1.0, 1.0); } else { slope[n - 1] = step[n - 2]; }
    const N: usize = 4096;
    Some((0..N).map(|i| {
        let v = i as f32 / (N - 1) as f32;
        let x = v * 255.0;
        let s = to.windows(2).position(|p| x <= p[1].0).unwrap_or(n - 2);
        let ((x0, y0), (x1, y1)) = (to[s], to[s + 1]);
        let (h, t) = (x1 - x0, (x - x0) / (x1 - x0));
        let y = (2.0 * t * t * t - 3.0 * t * t + 1.0) * y0 + (t * t * t - 2.0 * t * t + t) * h * slope[s] + (3.0 * t * t - 2.0 * t * t * t) * y1 + (t * t * t - t * t) * h * slope[s + 1];
        v + k * (y / 255.0 - v)
    }).collect())
}

/// Two lookup tables one after the other (`first`, then `then`) as one; either may be absent.
pub fn compose_curves(first: Option<Vec<f32>>, then: Option<Vec<f32>>) -> Option<Vec<f32>> {
    match (first, then) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) => Some(a.iter().map(|&v| curve_at(&b, v)).collect()),
    }
}


/// The gamma of photographic paper as a curve (a lookup table over the display-encoded lightness, like [`zone_curve`]): the
/// light of the positive raised to `gamma`, which keeps black and white where they are. Film has a gamma below 1 and paper
/// well above it; this is the paper's half, applied to the converted negative. None for 1.0 (or less than that, which paper
/// does not do).
pub fn gamma_curve(gamma: f32) -> Option<Vec<f32>> {
    if !gamma.is_finite() || gamma <= 1.0005 { return None; }
    const N: usize = 4096;
    let g = gamma.clamp(1.0, 3.0);
    Some((0..N).map(|i| {
        let y = i as f32 / (N - 1) as f32;
        lightcraft_film::color::srgb_encode(lightcraft_film::color::srgb_decode(y).powf(g))
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salgado_darkens_shadows_and_midtones_and_leaves_the_highlights() {
        assert!(salgado_curve(0.0).is_none());
        let at = |lut: &[f32], v: f32| curve_at(lut, v / 255.0) * 255.0;
        let full = salgado_curve(100.0).unwrap();
        for (from, to) in [(44.0, 29.0), (65.0, 42.0), (106.0, 82.0), (188.0, 186.0)] { assert!((at(&full, from) - to).abs() < 0.5, "{from} becomes {}", at(&full, from)); }
        for v in [0.0, 206.0, 230.0, 255.0] { assert!((at(&full, v) - v).abs() < 0.2, "{v} stays"); }
        assert!(full.windows(2).all(|p| p[1] >= p[0]), "no tone turns back");
        let half = salgado_curve(50.0).unwrap();
        assert!((at(&half, 106.0) - 94.0).abs() < 0.6, "half the strength is halfway");
    }

    #[test]
    fn mccullin_sinks_the_whole_picture_far_below_salgado_and_keeps_the_ends() {
        assert!(mccullin_curve(0.0).is_none());
        let at = |lut: &[f32], v: f32| curve_at(lut, v / 255.0) * 255.0;
        let (m, s) = (mccullin_curve(100.0).unwrap(), salgado_curve(100.0).unwrap());
        for (from, to) in [(65.0, 29.0), (106.0, 55.0), (188.0, 142.0), (230.0, 208.0)] { assert!((at(&m, from) - to).abs() < 0.6, "{from} becomes {}", at(&m, from)); }
        // a plain middle grey of 120 goes to about 66 (Salgado: 98)
        assert!((at(&m, 120.0) - 66.0).abs() < 3.0, "{}", at(&m, 120.0));
        assert!(at(&s, 120.0) - at(&m, 120.0) > 25.0);
        // darker than Salgado from the shadows up to the lights, and darker than the plain picture everywhere inside
        for v in (30..=240).step_by(10) { assert!(at(&m, v as f32) < at(&s, v as f32) - 1.0, "{v}: {} against {}", at(&m, v as f32), at(&s, v as f32)); }
        for v in [0.0, 255.0] { assert!((at(&m, v) - v).abs() < 0.2, "{v} stays"); }
        assert!(m.windows(2).all(|p| p[1] >= p[0]), "no tone turns back");
        // the lights keep rising steeply: the small lights still shine
        assert!(at(&m, 250.0) - at(&m, 230.0) > 20.0);
    }

    #[test]
    fn adams_is_a_gentle_s_with_the_ends_in_place() {
        assert!(adams_curve(0.0).is_none());
        let at = |lut: &[f32], v: f32| curve_at(lut, v / 255.0) * 255.0;
        let full = adams_curve(100.0).unwrap();
        for (from, to) in [(44.0, 36.0), (65.0, 55.0), (188.0, 198.0), (205.0, 217.0)] { assert!((at(&full, from) - to).abs() < 0.6, "{from} becomes {}", at(&full, from)); }
        for v in [0.0, 255.0] { assert!((at(&full, v) - v).abs() < 0.2, "{v} stays"); }
        assert!(at(&full, 100.0) < 100.0 && at(&full, 200.0) > 200.0, "darker below the middle, lighter above");
        assert!(full.windows(2).all(|p| p[1] >= p[0]), "no tone turns back");
        let half = adams_curve(50.0).unwrap();
        assert!((at(&half, 65.0) - 60.0).abs() < 0.6, "half the strength is halfway");
    }

    #[test]
    fn middle_grey_is_zone_five_and_the_ends_are_zero_and_ten() {
        assert!((zone_of(mid_grey()) - 5.0).abs() < 1e-4);
        assert_eq!(zone_of(0.0), 0.0);
        assert_eq!(zone_of(1.0), 10.0);
        // the lightness of 18% reflectance in 8 bits is the familiar 118
        assert!((mid_grey() * 255.0 - 118.0).abs() < 1.0, "{}", mid_grey() * 255.0);
        // it rises with the lightness, and the inverse takes it back
        let mut last = -1.0;
        for i in 0..=100 { let v = i as f32 / 100.0; let z = zone_of(v); assert!(z >= last); last = z; assert!((lightness_of(z) - v).abs() < 1e-4); }
    }

    #[test]
    fn a_picture_in_two_tones_has_two_zones_with_their_shares_and_numerals() {
        // left half dark (zone ~II), right half light (zone ~VIII)
        let (w, h) = (200usize, 100usize);
        let dark = lightness_of(2.0);
        let light = lightness_of(8.0);
        let rgb: Vec<u8> = (0..w * h).flat_map(|i| { let v = (if i % w < w / 2 { dark } else { light }) * 255.0; [v as u8; 3] }).collect();
        let f = zone_field(&rgb, w, h, 100);
        assert_eq!((f.w, f.h), (100, 50));
        // the smoothing leaves a thin band of in-between zones at the edge of the halves
        assert!(f.shares[2] > 0.44 && f.shares[8] > 0.44, "{:?}", f.shares);
        assert!((f.shares.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        // the two big patches come first
        assert_eq!(f.labels.iter().take(2).map(|l| l.zone).collect::<std::collections::BTreeSet<_>>(), [2u8, 8].into_iter().collect());
        let dark_label = f.labels.iter().find(|l| l.zone == 2).unwrap();
        assert!(dark_label.x < 0.5 && f.labels.iter().find(|l| l.zone == 8).unwrap().x > 0.5);
        assert_eq!(f.at(0.1, 0.5), Some(2));
        assert_eq!(f.at(0.9, 0.5), Some(8));
        assert_eq!(f.at(1.5, 0.5), None);
        let (gw, gh, cells) = zone_grid(&f, 10);
        assert_eq!((gw, gh), (10, 5));
        assert_eq!(cells[0], 2);
        assert_eq!(cells[gw - 1], 8);
    }

    #[test]
    fn a_numeral_sits_on_its_patch_even_when_the_patch_is_a_ring() {
        let (w, h) = (120usize, 120usize);
        let ring: Vec<u8> = (0..w * h).flat_map(|i| {
            let (x, y) = ((i % w) as f32 - 60.0, (i / w) as f32 - 60.0);
            let d = (x * x + y * y).sqrt();
            let v = if (30.0..50.0).contains(&d) { lightness_of(8.0) } else { lightness_of(2.0) } * 255.0;
            [v as u8; 3]
        }).collect();
        let f = zone_field(&ring, w, h, 120);
        let l = f.labels.iter().find(|l| l.zone == 8).expect("the ring is a patch");
        assert_eq!(f.at(l.x, l.y), Some(8), "the numeral is on the ring, not in its empty middle");
    }

    /// The zone a tone ends up in after the curve.
    fn moved_zone(lut: &[f32], zone: f32) -> f32 { zone_of(curve_at(lut, lightness_of(zone))) }

    #[test]
    fn a_zone_curve_moves_the_zone_it_is_set_for_and_glides_into_the_next() {
        assert!(zone_curve(&[0.0; ZONES], 70.0).is_none(), "nothing set, nothing to do");
        let mut adjust = [0.0f32; ZONES];
        adjust[7] = -0.5;
        let lut = zone_curve(&adjust, 100.0).unwrap();
        assert!((moved_zone(&lut, 7.0) - 6.5).abs() < 0.03, "zone VII goes half a zone darker: {}", moved_zone(&lut, 7.0));
        assert!((moved_zone(&lut, 3.0) - 3.0).abs() < 0.02 && (moved_zone(&lut, 9.0) - 9.0).abs() < 0.02, "far zones stay");
        let between = moved_zone(&lut, 6.5);
        assert!(between < 6.5 && between > 6.0, "between the zones it glides: {between}");
        assert!(lut.windows(2).all(|p| p[1] >= p[0]), "always rising, no tone is turned round");
        // all zones one zone darker: every tone moves one zone down, and black stays black
        let all = zone_curve(&[-1.0; ZONES], 70.0).unwrap();
        for z in [3.0f32, 5.0, 8.0] { assert!((moved_zone(&all, z) - (z - 1.0)).abs() < 0.03, "{z} -> {}", moved_zone(&all, z)); }
        assert!(moved_zone(&all, 0.0) < 0.05);
        // black can be lifted
        let mut lift = [0.0f32; ZONES];
        lift[0] = 1.0;
        assert!(moved_zone(&zone_curve(&lift, 70.0).unwrap(), 0.0) > 0.9);
    }

    #[test]
    fn the_feather_sets_how_far_a_zones_move_reaches_into_the_next() {
        let mut adjust = [0.0f32; ZONES];
        adjust[7] = -0.5;
        let shift = |feather: f32, zone: f32| moved_zone(&zone_curve(&adjust, feather).unwrap(), zone) - zone;
        // hard: the whole middle of the zone gets the full move, and next to it nothing
        assert!((shift(0.0, 7.4) + 0.5).abs() < 0.03, "{}", shift(0.0, 7.4));
        assert!(shift(0.0, 6.4).abs() < 0.03, "{}", shift(0.0, 6.4));
        // soft: less than the full move already 0.4 of a zone from the centre, and some of it reaches the next zone
        assert!(shift(100.0, 7.4) > -0.4, "{}", shift(100.0, 7.4));
        assert!(shift(100.0, 6.6) < -0.1, "{}", shift(100.0, 6.6));
    }


    #[test]
    fn clipping_marks_pure_white_and_pure_black_and_keeps_single_pixels() {
        let (w, h) = (400usize, 200usize);
        let mut rgb = vec![128u8; w * h * 3];
        // a white patch of 10 x 10, a black patch of 20 x 10, and one single white pixel far away
        for y in 20..30 { for x in 20..30 { rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[255, 255, 255]); } }
        for y in 100..110 { for x in 300..320 { rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[0, 1, 0]); } }
        rgb[(150 * w + 200) * 3..(150 * w + 200) * 3 + 3].copy_from_slice(&[254, 255, 254]);
        // grey 253 and a coloured pixel with one channel at 255 are not clipped
        rgb[(50 * w + 50) * 3..(50 * w + 50) * 3 + 3].copy_from_slice(&[253, 253, 253]);
        rgb[(60 * w + 60) * 3..(60 * w + 60) * 3 + 3].copy_from_slice(&[255, 100, 100]);
        let f = clip_field(&rgb, w, h, 100, (0.0, 0.0));
        assert_eq!((f.w, f.h), (100, 50));
        assert!((f.highlights - 101.0 / (w * h) as f32).abs() < 1e-6 && (f.shadows - 200.0 / (w * h) as f32).abs() < 1e-6, "{} {}", f.highlights, f.shadows);
        let cell = |x: usize, y: usize| f.flags[(y / 4) * f.w + x / 4];
        assert_eq!(cell(25, 25), 1);
        assert_eq!(cell(310, 105), 2);
        assert_eq!(cell(200, 150), 1, "a single clipped pixel still shows when reduced");
        assert_eq!(cell(50, 50) | cell(60, 60), 0);
    }

    #[test]
    fn the_margin_leaves_the_edge_of_the_picture_out_of_the_clipping() {
        // a black frame of 10 % round a grey picture: not counted, not marked
        let (w, h) = (200usize, 100usize);
        let rgb: Vec<u8> = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); let edge = x < 20 || x >= 180 || y < 10 || y >= 90; [if edge { 0u8 } else { 128 }; 3] }).collect();
        let with = clip_field(&rgb, w, h, 100, (0.0, 0.0));
        let without = clip_field(&rgb, w, h, 100, (0.1, 0.1));
        assert!(with.shadows > 0.3, "{}", with.shadows);
        assert_eq!(without.shadows, 0.0);
        assert!(without.flags.iter().all(|f| *f == 0 || *f == 2) && without.flags[(w / 2 / 2) + (h / 2 / 2) * without.w] == 0);
    }

    #[test]
    fn the_shares_before_burn_and_dodge_can_be_kept_next_to_the_marks_after_it() {
        let (w, h) = (100usize, 10usize);
        let plain: Vec<u8> = (0..w * h).map(|i| if i % w >= 80 { 1 } else if i % w < 10 { 2 } else { 0 }).collect();
        // burn and dodge took the highlight marks off the left half of them
        let after: Vec<u8> = plain.iter().enumerate().map(|(i, f)| if i % w >= 80 && i % w < 90 { 0 } else { *f }).collect();
        let mut f = clip_field_from_flags(&after, w, h, 100, (0.0, 0.0));
        assert!((f.highlights - 0.1).abs() < 1e-6 && (f.plain_highlights - 0.1).abs() < 1e-6, "equal until the shares before are set");
        f.set_plain_shares(&plain, w, h, (0.0, 0.0));
        assert!((f.highlights - 0.1).abs() < 1e-6 && (f.plain_highlights - 0.2).abs() < 1e-6 && (f.plain_point_shadows - 0.1).abs() < 1e-6, "{} {} {}", f.highlights, f.plain_highlights, f.plain_point_shadows);
        // the margin is the same one as the field's own
        f.set_plain_shares(&plain, w, h, (0.1, 0.0));
        assert!((f.plain_highlights - 10.0 / 80.0).abs() < 1e-6 && f.plain_point_shadows == 0.0, "{} {}", f.plain_highlights, f.plain_point_shadows);
    }

    #[test]
    fn the_margin_can_differ_per_axis_and_a_picture_without_edge_loses_nothing() {
        // film edge of 10 % on the left and the right only: the white at the top and the bottom is picture, and stays marked
        let (w, h) = (200usize, 100usize);
        let rgb: Vec<u8> = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); [if x < 20 || x >= 180 { 0u8 } else if y < 10 { 255 } else { 128 }; 3] }).collect();
        let f = clip_field(&rgb, w, h, 100, (0.1, 0.0));
        assert_eq!(f.shadows, 0.0, "the film edge at the sides is left out");
        assert!(f.highlights > 0.0 && f.flags[(2 / 2) * f.w + 100 / 2] & 1 != 0, "the clipped sky along the top row is marked, not skipped: {}", f.highlights);
        // the same with the flags of the conversion
        let flags: Vec<u8> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); if x < 20 || x >= 180 { 2 } else if y < 10 { 1 } else { 0 } }).collect();
        let c = clip_field_from_flags(&flags, w, h, 100, (0.1, 0.0));
        assert_eq!(c.shadows, 0.0);
        assert!(c.flags[(2 / 2) * c.w + 100 / 2] & 1 != 0);
        let nothing_left_out = clip_field_from_flags(&flags, w, h, 100, (0.0, 0.0));
        assert!(nothing_left_out.shadows > 0.0);
    }

    #[test]
    fn the_levels_that_count_as_black_and_white_can_be_chosen_afterwards() {
        // a grey ramp of 256 columns, one row high enough to be counted: column x has the value x
        let (w, h) = (256usize, 4usize);
        let rgb: Vec<u8> = (0..w * h).flat_map(|i| { let v = (i % w) as u8; [v, v, v] }).collect();
        let f = clip_field(&rgb, w, h, 256, (0.0, 0.0));
        // as before: only the pure ends
        let (hi, lo) = f.shares_at(1, 254);
        assert!((lo - 2.0 / 256.0).abs() < 1e-6 && (hi - 2.0 / 256.0).abs() < 1e-6, "{hi} {lo}");
        // a higher level for black (paper shows the darkest tones as one black) counts more of the picture, and marks more cells
        let (_, lo12) = f.shares_at(12, 254);
        assert!(lo12 > lo && (lo12 - 13.0 / 256.0).abs() < 1e-6, "{lo12}");
        let marked = |black: u8| (0..f.flags.len()).filter(|&i| f.flag_at(i, black, 254) & 2 != 0).count();
        let (marked_1, marked_12) = (marked(1), marked(12));
        assert!(marked_12 > marked_1);
        // the white end likewise, and a coloured pixel is only black when all its channels are
        let (hi240, _) = f.shares_at(1, 240);
        assert!(hi240 > hi);
        let coloured = vec![10u8, 200, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10];
        let c = clip_field(&coloured, 2, 2, 8, (0.0, 0.0));
        assert_eq!(c.shares_at(12, 254).1, 3.0 / 4.0, "the green pixel is not black");
    }

    #[test]
    fn zone_0_is_a_range_and_all_of_it_counts_as_clipped_black() {
        let top = zone0_max();
        assert!(zone_of(top as f32 / 255.0) < 0.5 && zone_of((top + 1) as f32 / 255.0) >= 0.5, "zone 0 ends where half a zone begins");
        assert!(top > 1, "more than the two darkest values");
        assert!(zone10_min() > 200 && zone10_min() < 255);
        // what the conversion ends in zone 0 (bit 2) is black as well, apart from what it cuts at its black point (bit 1)
        let flags = [2u8, 4, 0, 1];
        let f = clip_field_from_flags(&flags, 4, 1, 4, (0.0, 0.0));
        assert_eq!((f.shadows, f.point_shadows, f.highlights), (0.5, 0.25, 0.25));
        assert_eq!(f.flags, vec![2, 2, 0, 1], "both show as black in the cells");
    }

    #[test]
    fn zone_x_is_a_range_and_all_of_it_counts_as_clipped_white() {
        let bottom = zone10_min();
        assert!(zone_of(bottom as f32 / 255.0) >= 9.5 && zone_of((bottom - 1) as f32 / 255.0) < 9.5, "zone X begins where nine and a half zones do");
        assert!(bottom < 254, "more than the two lightest values");
        // what the conversion ends in zone X (bit 4) is white as well, apart from what it cuts at its white point (bit 0)
        let flags = [1u8, 16, 0, 2];
        let f = clip_field_from_flags(&flags, 4, 1, 4, (0.0, 0.0));
        assert_eq!((f.highlights, f.point_highlights, f.plain_highlights, f.shadows), (0.5, 0.25, 0.25, 0.25));
        assert_eq!(f.flags, vec![1, 1, 0, 2], "both show as white in the cells");
    }

    #[test]
    fn what_the_black_lift_took_clear_of_black_is_no_warning_but_still_counts_for_the_measurement() {
        // bit 3 = lifted clear of black: the cell is not black, the share cut off at the black point still counts it
        let flags = [2u8 | 8, 2, 4, 0];
        let f = clip_field_from_flags(&flags, 4, 1, 4, (0.0, 0.0));
        assert_eq!((f.shadows, f.point_shadows), (0.5, 0.5), "black: the plain cut-off and zone 0; the measurement: both cut-offs");
        assert_eq!(f.flags, vec![0, 2, 2, 0]);
    }

    #[test]
    fn the_clipping_of_the_conversion_is_counted_from_its_flags() {
        let (w, h) = (200usize, 100usize);
        // 10 % of the picture at the white point, 20 % at the black point (some of it in the edge, which is left out)
        let flags: Vec<u8> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); if x >= 180 { 1 } else if y < 20 { 2 } else { 0 } }).collect();
        let all = clip_field_from_flags(&flags, w, h, 100, (0.0, 0.0));
        assert!((all.highlights - 0.1).abs() < 1e-3 && (all.shadows - 0.9 * 0.2).abs() < 1e-3, "{} {}", all.highlights, all.shadows);
        let inner = clip_field_from_flags(&flags, w, h, 100, (0.1, 0.1));
        assert!(inner.highlights < all.highlights && inner.shadows < all.shadows);
        assert_eq!(inner.flags[(40 / 2) * inner.w + 190 / 2 / 1 - 0].min(1), inner.flags[(40 / 2) * inner.w + 190 / 2].min(1));
        assert_eq!((all.w, all.h), (100, 50));
        assert!(all.flags[(10 / 2) * all.w + 50 / 2] & 2 != 0 && all.flags[(60 / 2) * all.w + 190 / 2] & 1 != 0);
    }

    #[test]
    fn contrast_beyond_fifty_steepens_the_middle() {
        assert!(contrast_curve(0.0).is_none());
        let more = contrast_curve(50.0).unwrap();
        let less = contrast_curve(-50.0).unwrap();
        // the ends and the middle stay, the tones round them part
        assert!(curve_at(&more, 0.0).abs() < 1e-3 && (curve_at(&more, 1.0) - 1.0).abs() < 1e-3 && (curve_at(&more, 0.5) - 0.5).abs() < 1e-3);
        // softer pulls everything towards the middle (as the engine's slider does): the ends come in, the middle stays
        assert!(curve_at(&less, 0.0) > 0.05 && curve_at(&less, 1.0) < 0.95 && (curve_at(&less, 0.5) - 0.5).abs() < 1e-3);
        assert!(curve_at(&more, 0.3) < 0.3 && curve_at(&more, 0.7) > 0.7, "harder: darks darker, lights lighter");
        assert!(curve_at(&less, 0.3) > 0.3 && curve_at(&less, 0.7) < 0.7, "softer: the other way");
        assert!(more.windows(2).all(|p| p[1] >= p[0]));
        // two curves in a row
        let both = compose_curves(contrast_curve(50.0), zone_curve(&{ let mut a = [0.0; ZONES]; a[5] = -0.5; a }, 70.0)).unwrap();
        assert!(curve_at(&both, 0.46) < curve_at(&more, 0.46), "the zone move comes on top of the contrast");
        assert!(compose_curves(None, None).is_none());
    }

    #[test]
    fn the_paper_gamma_darkens_the_middle_and_keeps_black_and_white() {
        assert!(gamma_curve(1.0).is_none() && gamma_curve(0.8).is_none() && gamma_curve(f32::NAN).is_none());
        let g = gamma_curve(1.3).unwrap();
        assert!(curve_at(&g, 0.0).abs() < 1e-4 && (curve_at(&g, 1.0) - 1.0).abs() < 1e-4);
        assert!(curve_at(&g, 0.5) < 0.5 && curve_at(&g, 0.8) < 0.8, "light tones are lowered");
        let more = gamma_curve(1.8).unwrap();
        assert!(curve_at(&more, 0.5) < curve_at(&g, 0.5), "a higher gamma lowers them further");
        assert!(g.windows(2).all(|p| p[1] >= p[0]));
    }
}
