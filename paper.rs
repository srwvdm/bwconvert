//! The grades 00 to 5 of variable-contrast ("multigrade") photographic paper, used in two ways: on top of Linear + Gamma as a
//! curve that makes the picture harder or softer around middle grey ([`grade_curve`]), and in the tone profile "multigrade",
//! a model of how a negative prints on such paper ([`Print`]). The rest of this text is about that model.
//!
//! The density of the negative (from the scan) decides the light the paper gets: the denser the negative, the less light, the
//! lighter the print. The print density follows an S-shaped curve, with a soft toe and a soft shoulder, from paper white to a
//! deepest black of [`D_MAX`]. The grade decides how much negative density fits between those two: the ISO range R (ISO 6846)
//! is 100 times the log exposure between the print densities 0.04 and 90 % of the deepest black. The R values of the whole grades
//! are Ilford's for MULTIGRADE IV RC; the half grades lie between their neighbours. The shape of the curve, [`D_MAX`] and
//! [`ANCHOR_DENSITY`] are negconvert's own choices, not measurements of a paper.
//!
//! The exposure is set per negative: the middle of its density range prints at [`ANCHOR_DENSITY`] on every grade, so another grade
//! changes the contrast and leaves the middle tone where it is. The Exposure slider moves it, in stops (plus is lighter).
//!
//! With the ends fixed (see [`Print::new`], `pin`) the print reaches paper black and paper white exactly, whatever the grade: black is the
//! film base (the clear film prints as the deepest black) as long as the picture has its shadows near it, white the densest part of the
//! picture, where the negative no longer tells tones apart. A flat negative, whose picture lies well above the film base, is not
//! printed grey: its black lies a step ([`SHADOW_STEP`], zone I) below the thinnest part of the picture, the film base beyond it
//! (see [`black_density`]). The Brightness curve then moves only the tones in between.
//!
//! Witclip above 0 presses the densest tones of the negative together, so that the print holds them below paper white. What the paper gives then goes on like the result of the
//! engine's own conversion: Witclip and Zwartclip below 0, Whites and Blacks, Brightness, the tone curve (contrast, darks,
//! lights, fade, glow, soft ends) and toning act on it in the same way. The colour settings (white balance, temperature, tint,
//! saturation, colour model) have no place here: the paper sees the brightness of the scan only.
use lightcraft_film::color::{luminance, srgb_decode, srgb_encode};
use lightcraft_film::look::Toning;
use lightcraft_film::tone::Curve;
use lightcraft_film::Params;

/// The most Brightness the paper takes, either way: 100 (the power the picture is raised to goes from 4 to 1/4; the engine's own profiles take 50).
pub const MAX_BRIGHTNESS: f32 = 100.0;

/// The deepest black of the paper, as a print density (a glossy paper reaches about this).
pub const D_MAX: f32 = 2.1;

/// The print density that stays where it is when the grade changes: that of the middle of the negative's density range.
pub const ANCHOR_DENSITY: f32 = 0.6;

/// The grades: (value kept in the settings, name, ISO range R). Grade 00 is kept as -1.
pub const GRADES: [(f32, &str, f32); 12] = [
    (-1.0, "00", 180.0), (0.0, "0", 160.0), (0.5, "½", 145.0), (1.0, "1", 130.0), (1.5, "1½", 120.0), (2.0, "2", 110.0),
    (2.5, "2½", 100.0), (3.0, "3", 90.0), (3.5, "3½", 75.0), (4.0, "4", 60.0), (4.5, "4½", 50.0), (5.0, "5", 40.0),
];

/// The grade chosen at first.
pub const DEFAULT_GRADE: f32 = 2.0;

/// The density range a curve is drawn for while no negative is measured: that of a negative for grade 2.
pub const REFERENCE_RANGE: f32 = 1.1;

/// Zone I lies this far (in density) above the film base and fog: the thinnest part of a picture prints one such step above the black
/// of the paper.
pub const SHADOW_STEP: f32 = 0.1;

/// The density that prints as black on the paper with its ends fixed: the film base, unless the thinnest part of the picture `thin`
/// lies more than a step above it (a flat negative, which would come out grey), then a step below `thin`.
pub fn black_density(film: f32, thin: f32) -> f32 { film.max(thin - SHADOW_STEP) }

/// A negative with nothing on it (clear film, a frame with the lens cap on) has no picture to centre the print on: the middle of its
/// "range", which is grain, would come out as middle grey. It counts as blank when the density range of its picture (the usual
/// 0.3 % left out at either end) is under [`BLANK_RANGE`] and its thinnest part lies within [`BLANK_NEAR_BASE`] of the film base, the
/// base being known (a clear frame is then the film base itself).
pub const BLANK_RANGE: f32 = 0.15;
pub const BLANK_NEAR_BASE: f32 = 0.15;
/// A blank negative is printed as a normal negative of the film would be: the thinnest part of such a picture lies about
/// [`TYPICAL_ABOVE_BASE`] above the film base and its range is [`TYPICAL_RANGE`] (what a roll of Kentmere 400 gave: 0.08 and 1.4).
/// The clear film then prints as the film edge of any picture does: black, zone 0.
pub const TYPICAL_ABOVE_BASE: f32 = 0.08;
pub const TYPICAL_RANGE: f32 = 1.4;

/// The scan values a blank negative is measured as, in place of its own (all grain): the thinnest and the densest part of a normal
/// negative on this `base`.
pub fn typical_ends(base: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let scaled = |d: f32| base.map(|b| b * 10f32.powf(-d));
    (scaled(TYPICAL_ABOVE_BASE), scaled(TYPICAL_ABOVE_BASE + TYPICAL_RANGE))
}

/// Whether a picture whose thinnest part has the scan values `black` and the densest `white` is blank on this film `base` (see [`BLANK_RANGE`]).
pub fn is_blank(black: [f32; 3], white: [f32; 3], base: [f32; 3]) -> bool {
    let (thin, dense, film) = (density(black), density(white), density(base));
    thin.is_finite() && dense.is_finite() && film.is_finite() && (dense - thin) < BLANK_RANGE && (thin - film).abs() < BLANK_NEAR_BASE
}

/// The place of `grade` in [`GRADES`] (the nearest one).
pub fn grade_index(grade: f32) -> usize {
    let grade = if grade.is_finite() { grade } else { DEFAULT_GRADE };
    (0..GRADES.len()).min_by(|a, b| (GRADES[*a].0 - grade).abs().total_cmp(&(GRADES[*b].0 - grade).abs())).unwrap_or(0)
}

pub fn grade_name(grade: f32) -> &'static str { GRADES[grade_index(grade)].1 }

pub fn iso_range(grade: f32) -> f32 { GRADES[grade_index(grade)].2 }

/// The grade whose ISO range lies nearest to 100 times the negative's density range (the rule Ilford gives).
pub fn advised_grade(density_range: f32) -> f32 {
    let r = 100.0 * density_range;
    GRADES.iter().min_by(|a, b| (a.2 - r).abs().total_cmp(&(b.2 - r).abs())).map_or(DEFAULT_GRADE, |g| g.0)
}

/// A grade as it is typed: "00", "0", "2", "2.5", "2,5" or "2½". None for anything that is not one of [`GRADES`].
pub fn parse_grade(text: &str) -> Option<f32> {
    let text = text.trim();
    if let Some(g) = GRADES.iter().find(|g| g.1 == text) { return Some(g.0); }
    // "00" is a name, not the number 0
    if text.starts_with("00") { return None; }
    let v: f32 = text.replace(',', ".").parse().ok()?;
    GRADES.iter().skip(1).find(|g| (g.0 - v).abs() < 1e-3).map(|g| g.0)
}

/// How steep a grade is against grade 2, from the ISO ranges: harder paper fits less of the negative between white and black.
pub fn grade_slope(grade: f32) -> f32 { iso_range(DEFAULT_GRADE) / iso_range(grade) }

/// The grade on top of Linear + Gamma: a curve over the display-encoded lightness (a lookup table, like the zone curve) that
/// leaves `middle`, black and white where they are and is [`grade_slope`] times as steep at the middle. Harder (above grade 2)
/// takes the darker tones down and the lighter tones up, softer brings both towards the middle. Each side is one smooth bend
/// with the slope k at the middle and 1/k at the end, so nothing is cut off. None for grade 2: the picture stays as it is.
pub fn grade_curve(grade: f32, middle: f32) -> Option<Vec<f32>> {
    let k = grade_slope(grade);
    if (k - 1.0).abs() < 1e-4 { return None; }
    const N: usize = 4096;
    // one side of the curve, from the end (0) to the middle (1)
    let side = |t: f32| t / (k + (1.0 - k) * t);
    Some((0..N).map(|i| {
        let x = i as f32 / (N - 1) as f32;
        if x <= middle { middle * side(x / middle) } else { 1.0 - (1.0 - middle) * side((1.0 - x) / (1.0 - middle)) }
    }).collect())
}

/// The density of a scan pixel (linear light). Only differences between densities count, so there is no zero point.
pub fn density(px: [f32; 3]) -> f32 {
    let t = luminance(px);
    -(if t.is_finite() { t.max(1e-6) } else { 1.0 }).log10()
}

/// The densities of a negative that its print is made from: the thinnest and the densest part of the picture (the usual 0.3 % left
/// out at either end), and the same ends with what Witclip and Zwartclip below 0 cut off more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Densities { pub thin: f32, pub dense: f32, pub thin_clip: f32, pub dense_clip: f32, /** A density and the value it prints at whatever the grade (the middle grey of a digital photo); None: the print is exposed for the middle of the range. */ pub anchor: Option<(f32, f32)> }

impl Densities {
    /// A negative with this density range and nothing more cut off.
    pub fn of_range(range: f32) -> Densities { Densities { thin: 0.0, dense: range, thin_clip: 0.0, dense_clip: range, anchor: None } }
    pub fn range(&self) -> f32 { (self.dense - self.thin).max(0.0) }
    pub fn middle(&self) -> f32 { 0.5 * (self.thin + self.dense) }
}


/// How far the toe of the paper (the way up from paper white) can be made longer and softer, as the exponent below: with `soft` 1 the curve is
/// `D_MAX * (1 + e^-x)^-0.6`, which rises like `e^(0.6 x)` from paper white and still closes like `e^-x` against black.
pub const MAX_SOFT: f32 = 0.4;

/// The exponent of the paper's curve for a softness of the toe `soft` (0..1): 1 is the symmetric logistic curve, below 1 the way up from
/// paper white is longer and gentler than the way into the black, as it is on a real paper.
fn curve_exponent(soft: f32) -> f32 { 1.0 - MAX_SOFT * if soft.is_finite() { soft.clamp(0.0, 1.0) } else { 0.0 } }

/// The place on the curve `D_MAX * (1 + e^-x)^-nu` where the print density is the share `f` of [`D_MAX`]: the way back from the curve.
/// For `nu` 1 this is the logit.
fn place_of(f: f32, nu: f32) -> f32 { -(f.powf(-1.0 / nu) - 1.0).ln() }

/// The print density on paper of ISO range `r` for a log exposure `h`, counted from the exposure that gives [`ANCHOR_DENSITY`].
pub fn print_density(h: f32, r: f32) -> f32 { print_density_soft(h, r, 0.0) }

/// [`print_density`] for paper with a softer toe (see [`curve_exponent`]). The curve is stretched so that the range R and the anchor are the
/// same as without it: the grades stay the grades, only the shape of the ends changes.
pub fn print_density_soft(h: f32, r: f32, soft: f32) -> f32 {
    let nu = curve_exponent(soft);
    let (low, high, anchor) = (place_of(0.04 / D_MAX, nu), place_of(0.9, nu), place_of(ANCHOR_DENSITY / D_MAX, nu));
    let width = r / 100.0 / (high - low);
    D_MAX * (1.0 + (-(h / width + anchor)).exp()).powf(-nu)
}

/// The value of the picture (0 black to 1 white, as displayed) for a print density: paper white is 1, the deepest black 0.
pub fn print_value(density: f32) -> f32 {
    let black = 10f32.powf(-D_MAX);
    srgb_encode(((10f32.powf(-density) - black) / (1.0 - black)).clamp(0.0, 1.0))
}

/// The log exposure (as [`print_density`] counts it) at which paper of ISO range `r` gives the picture value `value` (between 0
/// and 1): the way back from [`print_value`] and [`print_density`].
pub(crate) fn exposure_for(value: f32, r: f32, soft: f32) -> f32 {
    let nu = curve_exponent(soft);
    let black = 10f32.powf(-D_MAX);
    let density = (-(srgb_decode(value) * (1.0 - black) + black).log10()).clamp(1e-4, D_MAX - 1e-4);
    let (low, high, anchor) = (place_of(0.04 / D_MAX, nu), place_of(0.9, nu), place_of(ANCHOR_DENSITY / D_MAX, nu));
    (place_of(density / D_MAX, nu) - anchor) * r / 100.0 / (high - low)
}

/// Witclip above 0: from `knee` on, the densities are pressed together, so that the densest part of the negative (`knee + span`)
/// prints where the density `knee + room` would. Logarithmic, with the slope 1 at the knee, so that the tones stay apart up to
/// the end; `mix` (0..1) brings it in over the first step of the slider.
#[derive(Clone, Copy)]
struct Shoulder { knee: f32, room: f32, span: f32, a: f32, mix: f32 }

impl Shoulder {
    /// None when there is nothing to press together (the densest part already prints below the ceiling).
    fn new(knee: f32, room: f32, span: f32, mix: f32) -> Option<Shoulder> {
        if !(room > 1e-4 && span > room * 1.001) { return None; }
        // the curve ln(1 + a t) / ln(1 + a) starts with the slope a / ln(1 + a): that must be span / room
        let (target, mut low, mut high) = (span / room, 1e-4f32, 1e7f32);
        for _ in 0..80 { let a = (low * high).sqrt(); if a / a.ln_1p() < target { low = a } else { high = a } }
        Some(Shoulder { knee, room, span, a: low, mix })
    }
    fn apply(&self, density: f32) -> f32 {
        if density <= self.knee { return density; }
        let t = (density - self.knee) / self.span;
        let pressed = self.knee + self.room * (self.a * t).ln_1p() / self.a.ln_1p();
        density - self.mix * (density - pressed)
    }
}

/// One side of the stretch for Witclip and Zwartclip below 0, from the fixed value (0) to the point that goes to the end (1):
/// 0 and 1 stay, and it starts with the slope `start` (up to 1: with 1 it is a straight line), so that the picture keeps its
/// slope where the two sides meet.
fn stretch(u: f32, start: f32) -> f32 { let u = u.clamp(0.0, 1.0); start * u + (1.0 - start) * u * u }

fn finite(v: f32, default: f32) -> f32 { if v.is_finite() { v } else { default } }

/// The range and fineness of the table of [`Print`], in density.
const LOW: f32 = -1.0;
const HIGH: f32 = 5.0;
const STEPS: usize = 12000;

/// One negative printed with the settings of a conversion: the picture value for every density, as a table.
pub struct Print {
    table: Vec<f32>,
    /// The number of steps the table has between [`LOW`] and [`HIGH`].
    steps: usize,
    /// The density of the unexposed film: black there loses nothing, it is not marked as clipped.
    film: f32,
}

impl Print {
    /// `params` are the engine's settings of the conversion (exposure, brightness, whites, blacks, the tone curve, toning);
    /// `white_clip` and `black_clip` the sliders; `film` the scan value of the unexposed film. With `pin` the ends of `d` are fixed:
    /// `d.thin` (the film base) prints as black and `d.dense` as white, whatever the grade (the paper is stretched a little to reach
    /// them); exposure and Witclip above 0 still move the print against them, Brightness curves the tones in between.
    pub fn new(grade: f32, d: &Densities, white_clip: f32, black_clip: f32, params: &Params, film: [f32; 3], pin: bool) -> Print {
        Print::new_soft(grade, d, white_clip, black_clip, params, film, pin, 0.0)
    }

    /// [`Print::new`] on paper whose toe is `soft` (0..1) softer: the way up from paper white is longer and gentler (see [`curve_exponent`]).
    #[allow(clippy::too_many_arguments)]
    pub fn new_soft(grade: f32, d: &Densities, white_clip: f32, black_clip: f32, params: &Params, film: [f32; 3], pin: bool, soft: f32) -> Print {
        Print::with_steps_soft(grade, d, white_clip, black_clip, params, film, pin, STEPS, soft)
    }

    /// [`Print::new`] with a table of `steps` steps (the conversion uses [`STEPS`]; a graph needs far fewer, and is made much sooner).
    pub fn with_steps(grade: f32, d: &Densities, white_clip: f32, black_clip: f32, params: &Params, film: [f32; 3], pin: bool, steps: usize) -> Print {
        Print::with_steps_soft(grade, d, white_clip, black_clip, params, film, pin, steps, 0.0)
    }

    /// [`Print::with_steps`] on paper with a softer toe (see [`Print::new_soft`]).
    #[allow(clippy::too_many_arguments)]
    pub fn with_steps_soft(grade: f32, d: &Densities, white_clip: f32, black_clip: f32, params: &Params, film: [f32; 3], pin: bool, steps: usize, soft: f32) -> Print {
        let steps = steps.max(100);
        let r = iso_range(grade);
        let middle = d.anchor.map_or(d.middle(), |(density, value)| density + exposure_for(value, r, soft));
        let stops = finite(params.exposure, 0.0).clamp(-10.0, 10.0) * std::f32::consts::LOG10_2;
        // the denser the negative, the less light on the paper, the lighter the print
        let paper = |density: f32| print_value(print_density_soft(middle - density, r, soft));
        let anchor = print_value(ANCHOR_DENSITY);
        // Witclip above 0: the densest part of the negative is printed 2.5 % of paper white lower for every step (than it prints
        // without exposure changes), and the tones from a knee below it are pressed together to make room; the knee lies deeper
        // with every step, but stays above the middle tone, so that nothing changes from there down
        let recover = finite(white_clip, 0.0).clamp(0.0, 5.0);
        let shoulder = if recover > 0.0 {
            let steps = recover.max(1.0);
            let ceiling = (paper(d.dense) - 0.025 * steps).max(anchor + 0.1);
            let at = |value: f32| middle - exposure_for(value, r, soft);
            let knee = at((ceiling - 0.22 - 0.03 * (steps - 1.0)).max(anchor + 0.05));
            Shoulder::new(knee, at(ceiling) - knee, d.dense - knee, recover.min(1.0))
        } else {
            None
        };
        // Witclip and Zwartclip below 0: what lies beyond the point that cuts off more goes to paper white or to black (coming in
        // gradually over the first step below 0). Those points are the paper's without any exposure change, so that exposure and
        // burn and dodge still work on what is cut off. Each side is stretched by itself, round the fixed middle tone.
        let more = |c: f32| (-finite(c, 0.0)).clamp(0.0, 1.0);
        // (the point stays some way from the middle tone: a side squeezed into almost nothing would be a hard edge)
        let white = (1.0 - (1.0 - paper(d.dense_clip)) * more(white_clip)).max(anchor + 0.3 * (1.0 - anchor));
        let black = (paper(d.thin_clip) * more(black_clip)).min(0.7 * anchor);
        let cut = move |v: f32| if v < anchor {
            anchor - anchor * stretch((anchor - v) / (anchor - black), (anchor - black) / anchor)
        } else {
            anchor + (1.0 - anchor) * stretch((v - anchor) / (white - anchor), (white - anchor) / (1.0 - anchor))
        };
        // the ends fixed: what the paper gives for the two ends, without exposure, is what becomes black and white
        let ends = pin.then(|| (cut(paper(d.thin)), cut(paper(d.dense)))).filter(|(black, white)| white - black > 0.05);
        // from here on as the engine does it after its levels
        let white_gain = (finite(params.whites, 0.0).clamp(-50.0, 50.0) / 100.0).exp2();
        let black_point = finite(params.blacks, 0.0).clamp(-50.0, 50.0) / 100.0 * 0.2;
        // brightness is a power: 2^(-brightness / 50), and the profile has its own gamma
        let bright = (-finite(params.brightness, 0.0).clamp(-MAX_BRIGHTNESS, MAX_BRIGHTNESS) / 50.0).exp2();
        let tone_gamma = params.tone.gamma();
        let (curve, toning) = (Curve::new(params), Toning::new(params));
        let plain = curve.is_identity() && toning.is_identity;
        // the picture value of a negative density, before brightness (a stop of exposure counts as a stop less density: plus is lighter)
        let before = |x: f32| -> f32 {
            let mut density = x + stops;
            if let Some(s) = shoulder { density = s.apply(density); }
            let printed = cut(paper(density));
            let mut v = ends.map_or(printed, |(black, white)| (printed - black) / (white - black)).clamp(0.0, 1.0) * white_gain;
            if black_point > 0.0 { v = black_point + v * (1.0 - black_point); } else if black_point < 0.0 { v = (v + black_point) / (1.0 + black_point); }
            v.clamp(0.0, 1.0).powf(tone_gamma)
        };
        // With the ends fixed the print runs from black (0) to white (1), and a power leaves those where they are. Without them the print runs from
        // what the paper gives for the thinnest to what it gives for the densest part of the negative (with the exposure that is set), and a power on
        // 0..1 would move both ends, as exposure does: so the power is taken round those two values, and brightness curves the tones in between only.
        let pivot = (!pin).then(|| (before(d.thin), before(d.dense))).filter(|(low, high)| high - low > 0.02);
        let table = (0..=steps).map(|i| {
            let v = before(LOW + (HIGH - LOW) * i as f32 / steps as f32);
            let v = match pivot {
                // (below the thinnest end nothing of the negative is left: the value stays)
                Some((low, high)) => if v > low { low + (high - low) * ((v - low) / (high - low)).powf(bright) } else { v },
                None => v.powf(bright),
            }.clamp(0.0, 1.0);
            if plain { v } else { luminance(toning.apply([curve.apply(srgb_encode(v)); 3]).map(srgb_decode)) }
        }).collect();
        Print { table, steps, film: density(film) }
    }

    /// The picture value for a negative density.
    pub fn at(&self, density: f32) -> f32 {
        let x = ((density - LOW) / (HIGH - LOW)).clamp(0.0, 1.0) * self.steps as f32;
        let i = (x as usize).min(self.steps - 1);
        self.table[i] + (self.table[i + 1] - self.table[i]) * (x - i as f32)
    }

    /// The picture value for a scan pixel, and its clipping marks (bit 0: paper white, bit 1: black, but not the unexposed film).
    pub fn value(&self, px: [f32; 3]) -> (f32, u8) {
        let d = density(px);
        let v = self.at(d);
        let mut marks = 0;
        if v >= 1.0 - 0.5 / 255.0 { marks |= 1; }
        if v <= 0.5 / 255.0 && d > self.film + 0.001 { marks |= 2; }
        (v, marks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_film::Tone;

    fn params() -> Params { Params { tone: Tone::Linear, ..Params::default() } }

    fn print_with(grade: f32, white_clip: f32, black_clip: f32, p: Params) -> Print {
        // a range of 1.1; clipping more takes a tenth off the end it is on
        let d = Densities { thin: 0.0, dense: 1.1, thin_clip: if black_clip < 0.0 { 0.1 } else { 0.0 }, dense_clip: if white_clip < 0.0 { 1.0 } else { 1.1 }, anchor: None };
        Print::new(grade, &d, white_clip, black_clip, &p, [1.0; 3], false)
    }

    fn print(grade: f32) -> Print { print_with(grade, 0.0, 0.0, params()) }

    #[test]
    fn the_curve_spans_the_iso_range_of_its_grade() {
        for (grade, name, r) in GRADES {
            // the log exposure at which the paper reaches a print density
            let at = |target: f32| {
                let (mut lo, mut hi) = (-10.0f32, 10.0f32);
                for _ in 0..60 { let mid = 0.5 * (lo + hi); if print_density(mid, r) < target { lo = mid } else { hi = mid } }
                lo
            };
            let range = at(0.9 * D_MAX) - at(0.04);
            assert!((range - r / 100.0).abs() < 1e-3, "grade {name}: {range} for R {r}");
            assert!((print_density(0.0, r) - ANCHOR_DENSITY).abs() < 1e-4, "grade {grade}");
        }
    }

    #[test]
    fn a_softer_toe_keeps_the_range_and_the_anchor_and_lengthens_the_way_up_from_paper_white() {
        // the log exposure at which the paper reaches a print density
        let at = |target: f32, r: f32, soft: f32| {
            let (mut lo, mut hi) = (-20.0f32, 20.0f32);
            for _ in 0..80 { let mid = 0.5 * (lo + hi); if print_density_soft(mid, r, soft) < target { lo = mid } else { hi = mid } }
            lo
        };
        for (_, name, r) in GRADES {
            for soft in [0.0, 0.5, 1.0] {
                let range = at(0.9 * D_MAX, r, soft) - at(0.04, r, soft);
                assert!((range - r / 100.0).abs() < 2e-3, "grade {name}, soft {soft}: {range}");
                assert!((print_density_soft(0.0, r, soft) - ANCHOR_DENSITY).abs() < 1e-3, "grade {name}, soft {soft}");
            }
        }
        // from the anchor down to a pale tone it is further with a soft toe; up to a dark tone it is nearer: the toe is longer, the black closes sooner
        let r = 110.0;
        let (pale_plain, pale_soft) = (at(0.15, r, 0.0), at(0.15, r, 1.0));
        let (dark_plain, dark_soft) = (at(1.9, r, 0.0), at(1.9, r, 1.0));
        assert!(pale_soft < pale_plain - 0.02, "{pale_soft} {pale_plain}");
        assert!(dark_soft < dark_plain, "{dark_soft} {dark_plain}");
        // and it is the way back that exposure_for finds
        for soft in [0.0, 0.6] {
            let v = print_value(print_density_soft(0.3, r, soft));
            assert!((exposure_for(v, r, soft) - 0.3).abs() < 2e-3, "soft {soft}");
        }
        // a paper that was never asked for it is the old paper
        assert_eq!(print_density(0.37, 110.0), print_density_soft(0.37, 110.0, 0.0));
    }

    #[test]
    fn a_harder_grade_darkens_the_shadows_and_lightens_the_highlights_around_a_fixed_middle() {
        let middle = print(2.0).at(0.55);
        assert!((middle * 255.0 - 136.0).abs() < 1.5, "{}", middle * 255.0);
        for pair in GRADES.windows(2) {
            let (soft, hard) = (print(pair[0].0), print(pair[1].0));
            assert!((soft.at(0.55) - middle).abs() < 1e-3 && (hard.at(0.55) - middle).abs() < 1e-3, "the middle stays ({} to {})", pair[0].1, pair[1].1);
            // thin negative = shadows, dense negative = highlights
            assert!(hard.at(0.1) < soft.at(0.1), "shadows, {} to {}", pair[0].1, pair[1].1);
            assert!(hard.at(0.9) >= soft.at(0.9), "highlights, {} to {}", pair[0].1, pair[1].1);
        }
        for (grade, ..) in GRADES {
            let p = print(grade);
            let values: Vec<f32> = (0..200).map(|i| p.at(-0.3 + i as f32 * 0.01)).collect();
            assert!(values.windows(2).all(|w| w[1] >= w[0]), "a denser negative never prints darker (grade {grade})");
        }
        // soft paper does not reach black or white on this negative, hard paper does
        assert!(print(-1.0).at(0.0) * 255.0 > 30.0 && print(-1.0).at(1.1) * 255.0 < 235.0);
        assert!(print(5.0).at(0.0) * 255.0 < 1.0 && print(5.0).at(1.1) * 255.0 > 254.0);
    }

    #[test]
    fn the_table_follows_the_formula() {
        for (grade, _, r) in GRADES {
            let p = print(grade);
            for i in 0..500 {
                let d = -0.5 + i as f32 * 0.0041;
                assert!((p.at(d) - print_value(print_density(0.55 - d, r))).abs() < 2e-4, "grade {grade}, density {d}");
            }
        }
    }

    #[test]
    fn the_sliders_act_on_the_print() {
        let plain = print(2.0);
        let with = |change: fn(&mut Params)| { let mut p = params(); change(&mut p); print_with(2.0, 0.0, 0.0, p) };
        assert!(with(|p| p.exposure = 1.0).at(0.55) > plain.at(0.55) + 0.05, "more exposure is lighter, as in the other profiles");
        assert!((with(|p| p.exposure = 1.0).at(0.55) - plain.at(0.55 + std::f32::consts::LOG10_2)).abs() < 1e-3, "a stop is a stop of density");
        assert!(with(|p| p.brightness = 20.0).at(0.55) > plain.at(0.55) + 0.03);
        let contrast = with(|p| p.contrast = 25.0);
        assert!((contrast.at(0.55) - plain.at(0.55)).abs() > 0.01 && contrast.at(1.1) > 0.9);
        assert!(with(|p| p.lights = 30.0).at(0.8) > plain.at(0.8) && with(|p| p.darks = 30.0).at(0.4) > plain.at(0.4));
        assert!(with(|p| p.whites = 30.0).at(0.8) > plain.at(0.8) && with(|p| p.blacks = 30.0).at(0.0) > plain.at(0.0) + 0.02);
        assert!(with(|p| p.fade = 50.0).at(-0.5) > plain.at(-0.5) + 0.005);
    }

    #[test]
    fn clipping_more_takes_the_ends_to_white_and_black_and_zero_changes_nothing() {
        let plain = print(0.0);
        assert!(plain.at(1.0) < 0.97 && plain.at(0.1) > 0.1, "soft paper leaves the ends grey");
        let white = print_with(0.0, -2.0, 0.0, params());
        assert!(white.at(1.0) > 0.999 && white.at(0.8) > plain.at(0.8) && (white.at(0.55) - plain.at(0.55)).abs() < 1e-4 && (white.at(0.3) - plain.at(0.3)).abs() < 1e-4);
        let black = print_with(0.0, 0.0, -2.0, params());
        assert!(black.at(0.1) < 0.001 && black.at(0.3) < plain.at(0.3) && (black.at(0.55) - plain.at(0.55)).abs() < 1e-4 && (black.at(0.8) - plain.at(0.8)).abs() < 1e-4);
        // just below 0 it comes in gradually
        assert!((print_with(0.0, -0.01, -0.01, params()).at(0.55) - plain.at(0.55)).abs() < 0.01);
        // Zwartclip above 0 works elsewhere (a lift on the result)
        let lift = print_with(0.0, 0.0, 3.0, params());
        assert!((0..20).all(|i| (lift.at(i as f32 * 0.06) - plain.at(i as f32 * 0.06)).abs() < 1e-6));
    }

    #[test]
    fn clipping_more_leaves_the_middle_where_it_is_on_every_grade_and_keeps_the_order_of_the_tones() {
        let anchor = print_value(ANCHOR_DENSITY);
        for (grade, name, _) in GRADES {
            for (white, black) in [(-1.0, 0.0), (0.0, -1.0), (-3.0, -3.0), (-0.4, -0.7)] {
                let p = print_with(grade, white, black, params());
                assert!((p.at(0.55) - anchor).abs() < 1e-3, "grade {name}, clips {white} {black}: {}", p.at(0.55));
                let values: Vec<f32> = (0..300).map(|i| p.at(-0.4 + i as f32 * 0.0065)).collect();
                assert!(values.windows(2).all(|w| w[1] >= w[0] - 1e-6), "grade {name}, clips {white} {black}");
                // no kink or jump where the two sides meet
                let (below, above) = (p.at(0.55) - p.at(0.549), p.at(0.551) - p.at(0.55));
                assert!((below - above).abs() < 0.15 * below.max(above) + 1e-4, "grade {name}, clips {white} {black}: {below} {above}");
            }
        }
    }

    #[test]
    fn exposure_still_works_on_what_witclip_and_zwartclip_cut_off() {
        let exposed = |grade: f32, white: f32, black: f32, stops: f32| { let mut p = params(); p.exposure = stops; print_with(grade, white, black, p) };
        for grade in [-1.0, 2.0, 5.0] {
            // darker: the cut off highlights come back
            assert!(exposed(grade, -1.0, 0.0, 0.0).at(1.1) > 0.99 && exposed(grade, -1.0, 0.0, -2.0).at(1.1) < 0.75, "grade {grade}");
            // much lighter never turns the picture black
            for stops in [2.0, 4.0, 6.0] {
                let p = exposed(grade, 0.0, -1.0, stops);
                assert!(p.at(0.55) >= exposed(grade, 0.0, -1.0, 0.0).at(0.55) && p.at(1.1) > 0.9, "grade {grade}, {stops} stops: {} {}", p.at(0.55), p.at(1.1));
            }
        }
    }

    #[test]
    fn witclip_above_0_holds_the_highlights_below_paper_white_and_keeps_them_apart() {
        let anchor = print_value(ANCHOR_DENSITY);
        for (grade, name, _) in GRADES {
            let plain = print(grade);
            let (one, five) = (print_with(grade, 1.0, 0.0, params()), print_with(grade, 5.0, 0.0, params()));
            // the densest part of the negative prints 2.5 % of paper white lower for every step (never down to the middle tone)
            let end = plain.at(1.1);
            for (p, steps) in [(&one, 1.0f32), (&five, 5.0)] {
                let wanted = (end - 0.025 * steps).max(anchor + 0.1).min(end);
                assert!((p.at(1.1) - wanted).abs() < 0.004, "grade {name}, +{steps}: {} wanted {wanted}", p.at(1.1));
            }
            // the highlights stay apart (in levels of 255), also where the paper alone has run them together into white: the top
            // of the range, from 70 % and from 85 % of it to 99 %
            let apart = |p: &Print, from: f32| (p.at(1.089) - p.at(from)) * 255.0;
            assert!(apart(&five, 0.77) > 15.0 && apart(&five, 0.935) > 5.0, "grade {name}: {} {}", apart(&five, 0.77), apart(&five, 0.935));
            assert!(apart(&one, 0.935) >= apart(&plain, 0.935).min(8.0), "grade {name}: {} against {}", apart(&one, 0.935), apart(&plain, 0.935));
            // the middle and the shadows stay, nothing gets lighter, and the order of the tones is kept
            assert!((five.at(0.55) - plain.at(0.55)).abs() < 1e-4 && (five.at(0.2) - plain.at(0.2)).abs() < 1e-4, "grade {name}");
            for p in [&one, &five] {
                let values: Vec<f32> = (0..300).map(|i| p.at(-0.4 + i as f32 * 0.0065)).collect();
                assert!(values.windows(2).all(|w| w[1] >= w[0] - 1e-6), "grade {name}");
                assert!((0..300).all(|i| { let d = -0.4 + i as f32 * 0.0065; p.at(d) <= plain.at(d) + 1e-4 }), "grade {name}");
            }
            // it comes in gradually from 0
            let little = print_with(grade, 0.02, 0.0, params());
            assert!((0..300).all(|i| { let d = -0.4 + i as f32 * 0.0065; (little.at(d) - plain.at(d)).abs() < 0.006 }), "grade {name}");
        }
    }

    #[test]
    fn a_clip_point_beyond_the_middle_makes_no_hard_edge() {
        // a dark negative whose clip point for white lies below the middle, and a light one the other way round
        for (grade, name, _) in GRADES {
            for (white, black) in [(-2.0, 0.0), (-5.0, 0.0), (0.0, -2.0), (0.0, -5.0)] {
                let d = Densities { thin: 0.0, dense: 1.1, thin_clip: if black < 0.0 { 0.7 } else { 0.0 }, dense_clip: if white < 0.0 { 0.4 } else { 1.1 }, anchor: None };
                let (p, plain) = (Print::new(grade, &d, white, black, &params(), [1.0; 3], false), print(grade));
                let step = |p: &Print| (0..400).map(|i| { let x = -0.4 + i as f32 * 0.005; p.at(x + 0.005) - p.at(x) }).fold(0.0f32, f32::max);
                assert!(step(&p) < 6.5 * step(&plain), "grade {name}, clips {white} {black}: {} against {}", step(&p), step(&plain));
            }
        }
    }

    #[test]
    fn brightness_leaves_the_two_ends_of_the_negative_where_they_are_also_without_the_ends_fixed() {
        // without the fixed ends the print runs from what the paper gives for the thinnest to what it gives for the densest part: a power on 0..1 moved both
        // (as exposure does), and brightness has to curve the tones in between only, as it does on the other profiles
        let d = Densities { thin: 0.0, dense: 1.1, thin_clip: 0.0, dense_clip: 1.1, anchor: None };
        for (grade, name, _) in GRADES {
            for exposure in [0.0f32, 1.0, -1.0] {
                let make = |brightness: f32| Print::new(grade, &d, 0.0, 0.0, &Params { exposure, brightness, ..params() }, [1.0; 3], false);
                let plain = make(0.0);
                let (low, high) = (plain.at(d.thin), plain.at(d.dense));
                if high - low < 0.05 { continue; }
                for brightness in [-40.0f32, -15.0, 15.0, 40.0] {
                    let bright = make(brightness);
                    assert!((bright.at(d.thin) - low).abs() < 2e-3 && (bright.at(d.dense) - high).abs() < 2e-3,
                        "grade {name}, exposure {exposure}, brightness {brightness}: ends {} {} against {low} {high}", bright.at(d.thin), bright.at(d.dense));
                    // the tones in between move the way brightness says, and the order stays
                    // (at the density where the plain print is half way between its ends)
                    let middle = (0..=110).map(|i| i as f32 * 0.01).min_by(|a, b| (plain.at(*a) - (low + high) / 2.0).abs().total_cmp(&(plain.at(*b) - (low + high) / 2.0).abs())).unwrap();
                    assert!((bright.at(middle) > plain.at(middle)) == (brightness > 0.0) && (bright.at(middle) - plain.at(middle)).abs() > 0.02 * (high - low),
                        "grade {name}, exposure {exposure}, brightness {brightness}: {} against {}", bright.at(middle), plain.at(middle));
                    let values: Vec<f32> = (0..=110).map(|i| bright.at(i as f32 * 0.01)).collect();
                    assert!(values.windows(2).all(|w| w[1] >= w[0] - 1e-6), "grade {name}, exposure {exposure}, brightness {brightness}");
                }
                // and no brightness is what it always was
                let again = make(0.0);
                assert!((0..=110).all(|i| again.at(i as f32 * 0.01) == plain.at(i as f32 * 0.01)));
            }
        }
    }

    #[test]
    fn fixed_ends_print_the_film_base_as_black_and_the_densest_part_as_white_on_every_grade() {
        // a negative whose film base lies at density 0 and its densest part at 1.5: more than grade 2 holds, less than grade 00
        let d = Densities { thin: 0.0, dense: 1.5, thin_clip: 0.0, dense_clip: 1.5, anchor: None };
        for (grade, name, _) in GRADES {
            let free = Print::new(grade, &d, 0.0, 0.0, &params(), [1.0; 3], false);
            let fixed = Print::new(grade, &d, 0.0, 0.0, &params(), [1.0; 3], true);
            assert!(fixed.at(0.0).abs() < 1e-4 && (fixed.at(1.5) - 1.0).abs() < 1e-4, "grade {name}: {} {}", fixed.at(0.0), fixed.at(1.5));
            assert!(fixed.at(0.0) <= free.at(0.0) + 1e-6 && fixed.at(1.5) >= free.at(1.5) - 1e-6, "stretching only goes outwards, grade {name}");
            // the order of the tones stays, and the middle of the range still lies in the middle of the picture
            let values: Vec<f32> = (0..=150).map(|i| fixed.at(i as f32 * 0.01)).collect();
            assert!(values.windows(2).all(|w| w[1] >= w[0] - 1e-6), "grade {name}");
            // exposure moves the print against the ends: lighter, and the densest part is beyond white
            let lighter = Print::new(grade, &d, 0.0, 0.0, &Params { exposure: 3.0, ..params() }, [1.0; 3], true);
            assert!(lighter.at(1.5) >= 0.999 && lighter.at(0.75) >= fixed.at(0.75) && lighter.at(0.3) > fixed.at(0.3) + 0.02, "grade {name}");
            // brightness curves the middle and leaves the ends where they are
            let bright = Print::new(grade, &d, 0.0, 0.0, &Params { brightness: 30.0, ..params() }, [1.0; 3], true);
            assert!(bright.at(0.0).abs() < 1e-4 && (bright.at(1.5) - 1.0).abs() < 1e-4 && bright.at(0.75) > fixed.at(0.75) + 0.05, "grade {name}");
        }
        // a range the grade holds exactly is hardly stretched
        let fits = Densities { thin: 0.0, dense: 1.1, thin_clip: 0.0, dense_clip: 1.1, anchor: None };
        let (free, fixed) = (Print::new(2.0, &fits, 0.0, 0.0, &params(), [1.0; 3], false), Print::new(2.0, &fits, 0.0, 0.0, &params(), [1.0; 3], true));
        // (paper of grade 2 over its range gives about 17 and 245 of 255; they are stretched to 0 and 255, the middle hardly moves)
        assert!((0..=110).all(|i| (free.at(i as f32 * 0.01) - fixed.at(i as f32 * 0.01)).abs() < 0.08));
        assert!((free.at(0.55) - fixed.at(0.55)).abs() < 0.02);
    }

    #[test]
    fn black_is_the_film_base_unless_the_picture_lies_well_above_it() {
        // a normal negative: the thinnest part is a few hundredths above the film base, which stays black
        assert_eq!(black_density(0.5, 0.58), 0.5);
        assert_eq!(black_density(0.5, 0.5), 0.5);
        assert_eq!(black_density(0.5, 0.45), 0.5, "never thinner than the film base");
        // a flat negative: a step below the thinnest part, the film base lies beyond black
        assert!((black_density(0.5, 0.9) - 0.8).abs() < 1e-6);
    }

    #[test]
    fn marks_show_paper_white_and_black_but_not_the_unexposed_film() {
        let p = Print::new(5.0, &Densities { thin: 0.5, dense: 1.6, thin_clip: 0.5, dense_clip: 1.6, anchor: None }, 0.0, 0.0, &params(), [10f32.powf(-0.3); 3], false);
        let scan = |d: f32| [10f32.powf(-d); 3];
        assert_eq!(p.value(scan(1.8)).1, 1);
        assert_eq!(p.value(scan(1.05)).1, 0);
        assert_eq!(p.value(scan(0.45)).1, 2);
        assert_eq!(p.value(scan(0.3)).1, 0, "clear film is black without losing anything");
    }

    #[test]
    fn the_grade_curve_pivots_on_the_middle_and_keeps_black_and_white() {
        let middle = 0.46;
        assert!(grade_curve(DEFAULT_GRADE, middle).is_none());
        let at = |c: &[f32], x: f32| { let p = x * (c.len() - 1) as f32; let i = (p as usize).min(c.len() - 2); c[i] + (c[i + 1] - c[i]) * (p - i as f32) };
        for (grade, name, r) in GRADES {
            let Some(c) = grade_curve(grade, middle) else { assert_eq!(name, "2"); continue };
            let k = grade_slope(grade);
            assert!((k - 110.0 / r).abs() < 1e-6);
            assert!(at(&c, 0.0).abs() < 1e-6 && (at(&c, 1.0) - 1.0).abs() < 1e-6 && (at(&c, middle) - middle).abs() < 1e-4, "grade {name}");
            assert!(c.windows(2).all(|w| w[1] > w[0]), "rising, grade {name}");
            let slope = |a: f32, b: f32| (at(&c, b) - at(&c, a)) / (b - a);
            assert!((slope(middle - 0.004, middle) / k - 1.0).abs() < 0.03 && (slope(middle, middle + 0.004) / k - 1.0).abs() < 0.03, "slope at the middle, grade {name}");
            assert!((slope(0.0, 0.002) * k - 1.0).abs() < 0.03 && (slope(0.998, 1.0) * k - 1.0).abs() < 0.03, "slope at the ends, grade {name}");
            let (dark, light) = (at(&c, 0.2), at(&c, 0.8));
            if k > 1.0 { assert!(dark < 0.2 && light > 0.8, "harder, grade {name}: {dark} {light}"); } else { assert!(dark > 0.2 && light < 0.8, "softer, grade {name}: {dark} {light}"); }
        }
        // every step up the grades is harder
        for pair in GRADES.windows(2) {
            let value = |g: f32| grade_curve(g, middle).map_or(0.2, |c| at(&c, 0.2));
            assert!(value(pair[1].0) < value(pair[0].0), "{} to {}", pair[0].1, pair[1].1);
        }
    }

    #[test]
    fn grades_have_names_ranges_and_an_advice() {
        assert_eq!((grade_name(-1.0), grade_name(2.0), grade_name(2.5), grade_name(99.0), grade_name(f32::NAN)), ("00", "2", "2½", "5", "2"));
        assert_eq!((iso_range(-1.0), iso_range(2.0), iso_range(5.0)), (180.0, 110.0, 40.0));
        assert_eq!((advised_grade(1.31), advised_grade(1.1), advised_grade(0.76), advised_grade(0.1), advised_grade(3.0)), (1.0, 2.0, 3.5, 5.0, -1.0));
        for (value, name, _) in GRADES { assert_eq!(parse_grade(name), Some(value), "{name}"); }
        assert_eq!((parse_grade("2.5"), parse_grade("2,5"), parse_grade(" 3 "), parse_grade("00")), (Some(2.5), Some(2.5), Some(3.0), Some(-1.0)));
        for no in ["", "6", "-1", "2.2", "000", "hard"] { assert_eq!(parse_grade(no), None, "{no}"); }
        assert!(GRADES.windows(2).all(|w| w[0].0 < w[1].0 && w[0].2 > w[1].2), "harder grades have a smaller range");
    }
}
