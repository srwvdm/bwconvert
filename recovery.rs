//! Highlight recovery and shadow lift for the Witclip and Zwartclip sliders above 0: a soft shoulder that pushes only the lightest
//! tones down, and a soft lift that raises only the darkest, so that the clipping at both ends is eased and everything between the
//! knees is left exactly as it is.
//!
//! Moving the white or the black point instead (what the sliders used to do) stretches the density range of the whole picture:
//! it darkens or lifts and flattens every tone.
//!
//! * The **shoulder** works on the negative before the conversion, in the converter's own terms: the levelled linear positive of the
//!   pixel (exposure folded in), through the colour stage (white balance, look, saturation) and the Whites gain, which is where the
//!   conversion clips a channel at 1. A pixel whose lightest channel lies more than `knee` stops below that is left alone; above it
//!   its brightness is bent smoothly towards the clip point, never reaching it, and all three channels are scaled by the same factor,
//!   so the colours keep their balance exactly. What lay beyond the white point keeps its differences: that is information.
//! * The **lift** works on what the conversion makes (0..1, the scale of the 8-bit result and its zones): below the knee the darkest
//!   tones are raised, smoothly, so that black is no longer pure black and the lightest of zone 0 and zone I come up a little; above
//!   it nothing changes. It adds no detail, there is none below the black point: it only makes the darkest tones lighter.
use lightcraft_film::color::luminance;
use lightcraft_film::look::Colour;
use lightcraft_film::{Analysis, DISPLAY_STOPS, Encoding, NEGATIVE_GAMMA, Params, RANGE_STOPS, film};

fn finite(v: f32, default: f32) -> f32 { if v.is_finite() { v } else { default } }

/// The converter's levelling of a scan value, as `Converter::new` sets it up: the normalised exposure `n` of a scan value `t` is
/// `factor * t^-exponent` per channel (1 at the black point, 2^S at the white point), and the levelled positive is `(n - 1) * scale`.
#[derive(Clone, Copy)]
struct Levels {
    factor: [f32; 3],
    exponent: [f32; 3],
    scale: f32,
}

impl Levels {
    fn new(a: &Analysis, p: &Params) -> Levels {
        let gain = finite(p.exposure, 0.0).clamp(-10.0, 10.0).exp2();
        let stops = finite(p.range, DISPLAY_STOPS).clamp(1.0, 10.0);
        let scale = gain / (stops.exp2() - 1.0);
        let (mut factor, mut exponent) = ([0.0f32; 3], [0.0f32; 3]);
        for ch in 0..3 {
            let black = if a.black[ch].is_finite() { a.black[ch].max(1.0) } else { 1.0 };
            let white = if a.white[ch].is_finite() { a.white[ch] } else { 0.0 };
            let range = white.log2() - black.log2();
            let range = if range.is_finite() && range > 1e-3 { range } else { RANGE_STOPS };
            let e = stops / (NEGATIVE_GAMMA * range);
            exponent[ch] = e;
            let base = if a.base[ch].is_finite() { a.base[ch].max(film::MIN_TRANSMITTANCE) } else { film::MIN_TRANSMITTANCE };
            factor[ch] = base.powf(e) * black.powf(-stops / range);
        }
        Levels { factor, exponent, scale }
    }

    /// The scan value (linear transmittance) of channel `ch` whose normalised exposure is `n`.
    fn scan_of_n(&self, ch: usize, n: f32) -> f32 { (n / self.factor[ch]).powf(-1.0 / self.exponent[ch]) }

    /// The levelled positive of a scan pixel, before the colour stage (uncapped, floored at black).
    fn level(&self, px: [f32; 3]) -> [f32; 3] {
        let mut p = [0.0f32; 3];
        for ch in 0..3 { p[ch] = (film::exposure_encoded(px[ch], Encoding::Linear, self.factor[ch], self.exponent[ch]) - 1.0) * self.scale; }
        p
    }

    /// The scan value of channel `ch` that gives the levelled positive `level`.
    fn scan_of_level(&self, ch: usize, level: f32) -> f32 { self.scan_of_n(ch, 1.0 + level / self.scale) }
}

/// The soft shoulder of the highlights (Witclip above 0).
pub struct Shoulder {
    levels: Levels,
    colour: Colour,
    monochrome: bool,
    /// The Whites slider's gain on the positive: the conversion clips where the positive times it reaches 1.
    white_gain: f32,
    /// The knee: stops below the clip point where the shoulder begins.
    knee: f32,
    /// Per channel the scan value (linear transmittance) below which a pixel can reach the knee, with room to spare for what the
    /// colour stage adds: a pixel with every channel above is left alone without a second look.
    knee_scan: [f32; 3],
}

impl Shoulder {
    /// The shoulder for this conversion, or `None` when it has no knee (nothing to recover: the picture is left alone).
    pub fn new(a: &Analysis, p: &Params, knee: f32) -> Option<Shoulder> {
        if !(knee.is_finite() && knee > 0.0) { return None; }
        let levels = Levels::new(a, p);
        let colour = Colour::new(p, None);
        let white_gain = (finite(p.whites, 0.0).clamp(-50.0, 50.0) / 100.0).exp2();
        // how much larger the colour stage can make a channel than the levelled value that feeds it: probed with a full level in
        // each channel in turn (the stage is a matrix; its mid-tone weights move this a little, hence the margin)
        let identity = colour.gains == [1.0; 3] && colour.matrix == [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] && (colour.presat - 1.0).abs() < 1e-6 && colour.mids == [1.0; 3] && colour.shadow_tint == [1.0; 3];
        let mut reach = [0.0f32; 3];
        for c in 0..3 {
            let mut unit = [0.0f32; 3];
            unit[c] = 1.0;
            for (r, v) in reach.iter_mut().zip(colour.apply(unit)) { *r += v.abs(); }
        }
        let bound = if identity { 1.0 } else { 1.6 * reach.iter().cloned().fold(1.0f32, f32::max) };
        let mut s = Shoulder { levels, colour, monochrome: p.monochrome, white_gain, knee, knee_scan: [0.0; 3] };
        // the lowest level that can matter: (2^-knee) / (white gain * bound), as a scan value per channel
        let level = (-knee).exp2() / (white_gain * bound);
        for ch in 0..3 { s.knee_scan[ch] = s.levels.scan_of_level(ch, level).min(f32::MAX); }
        Some(s)
    }

    /// Where the shoulder takes a pixel that lies `d` stops above the clip point (`d` > -knee): bent smoothly out of the knee with
    /// the slope of 1 it has there, towards the clip point.
    fn bent(&self, d: f32) -> f32 { -self.knee * (-(d + self.knee) / self.knee).exp() }

    /// A scan pixel (linear, as the converter takes it) with its highlights recovered; pixels below the knee come back unchanged.
    pub fn apply(&self, px: [f32; 3]) -> [f32; 3] {
        if (0..3).all(|c| !(px[c] <= self.knee_scan[c])) { return px; }
        self.bend(px)
    }

    /// [`Shoulder::apply`] without the quick look that spares the pixels far below the knee.
    fn bend(&self, px: [f32; 3]) -> [f32; 3] {
        let p = self.levels.level(px);
        let graded = self.colour.apply(p);
        let top = if self.monochrome { luminance(graded) } else { graded[0].max(graded[1]).max(graded[2]) } * self.white_gain;
        if !(top > 0.0 && top.is_finite()) { return px; }
        let d = top.log2();
        if !(d > -self.knee) { return px; }
        let k = (self.bent(d) - d).exp2();
        let mut out = px;
        for ch in 0..3 {
            let t = self.levels.scan_of_level(ch, p[ch] * k);
            // only ever less exposure than the scan has (the arithmetic must not make a pixel denser)
            if t.is_finite() { out[ch] = t.clamp(px[ch].max(film::MIN_TRANSMITTANCE), f32::MAX); }
        }
        out
    }
}

/// The soft lift of the darkest tones (Zwartclip above 0).
pub struct ShadowLift {
    /// The knee, on the 0..1 scale of the result: values from 0 up to here are lifted, above it nothing is touched.
    knee: f32,
}

impl ShadowLift {
    /// The lift with this knee, or `None` when there is none (the picture is left alone).
    pub fn new(knee: f32) -> Option<ShadowLift> { (knee.is_finite() && knee > 0.0).then(|| ShadowLift { knee: knee.min(0.5) }) }

    /// One value of the result: black comes to `knee / e`, the curve runs up smoothly into `knee` with the slope of 1 it has there,
    /// and everything above is as it was. The order of the tones stays, with at least 1/e of the steps in the lifted part.
    fn lift(&self, v: f32) -> f32 {
        if !(v < self.knee) { return v; }
        self.knee * ((v.max(0.0) - self.knee) / self.knee).exp()
    }

    /// The three channels of a converted pixel with the darkest tones lifted.
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] { [self.lift(c[0]), self.lift(c[1]), self.lift(c[2])] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_film::Converter;

    const BASE: [f32; 3] = [0.6, 0.35, 0.15];

    fn analysis(black: f32) -> Analysis {
        // six stops of exposure between black and white: the converter shows them over its 3 display stops
        Analysis { base: BASE, black: [black; 3], white: [64.0 * black; 3] }
    }

    fn params(tweak: impl Fn(&mut Params)) -> Params {
        let mut p = lightcraft_film::Preset::parse("Standard").expect("preset").params(&lightcraft_film::Sliders::default());
        tweak(&mut p);
        p
    }

    fn setup(knee: f32, tweak: impl Fn(&mut Params)) -> (Analysis, Params, Shoulder) {
        let (a, p) = (analysis(1.0), params(tweak));
        let s = Shoulder::new(&a, &p, knee).expect("a shoulder");
        (a, p, s)
    }

    /// A scan pixel whose levelled positive is `levels`.
    fn scan_for(s: &Shoulder, levels: [f32; 3]) -> [f32; 3] { [s.levels.scan_of_level(0, levels[0]), s.levels.scan_of_level(1, levels[1]), s.levels.scan_of_level(2, levels[2])] }

    #[test]
    fn no_knee_no_shoulder() {
        let (a, p, _) = setup(0.5, |_| {});
        assert!(Shoulder::new(&a, &p, 0.0).is_none() && Shoulder::new(&a, &p, -1.0).is_none() && Shoulder::new(&a, &p, f32::NAN).is_none());
    }

    #[test]
    fn the_levelling_here_is_the_converters_own() {
        // the positive the converter makes of a scan pixel with level 1 in every channel is clipped white and a hair below that is not
        let (a, p, s) = setup(0.5, |_| {});
        let conv = Converter::new(&a, &p, Encoding::Linear, None);
        let at = |l: f32| conv.convert(scan_for(&s, [l; 3]))[1];
        assert!(at(0.97) < at(1.0) - 1e-4 && (at(1.0) - at(1.5)).abs() < 1e-4, "the converter clips at level 1: {} {} {}", at(0.97), at(1.0), at(1.5));
        for l in [0.05f32, 0.3, 0.9] { let back = s.levels.level(scan_for(&s, [l; 3])); assert!(back.iter().all(|v| (v - l).abs() < 1e-3 * l.max(1.0)), "{l}: {back:?}"); }
    }

    #[test]
    fn everything_below_the_knee_is_left_exactly_as_it_is() {
        let (_, _, s) = setup(0.8, |_| {});
        // the knee lies 0.8 stop below the clip point: level 2^-0.8 = 0.574
        for i in 0..=60 {
            let l = 0.001 + 0.55 * i as f32 / 60.0;
            let px = scan_for(&s, [l; 3]);
            assert_eq!(s.apply(px), px, "level {l}");
        }
        assert_ne!(s.apply(scan_for(&s, [0.8; 3])), scan_for(&s, [0.8; 3]));
        // and what is not a number is not made one
        assert_eq!(s.apply([f32::NAN, 0.3, 0.2])[1..], [0.3, 0.2]);
        assert!(s.apply([f32::INFINITY, 0.3, 0.2]).iter().all(|v| !v.is_nan()));
    }

    #[test]
    fn the_lightest_tones_are_pushed_down_in_order_and_never_reach_the_clip_point() {
        let (_, _, s) = setup(0.8, |_| {});
        let mut last = 0.0f32;
        for i in 0..=80 {
            let l = 0.2 * (80.0f32 / 0.2).powf(i as f32 / 80.0) / 5.0; // 0.04 .. 16, log spaced
            let after = s.levels.level(s.apply(scan_for(&s, [l; 3])))[1];
            assert!(after >= last - 1e-6, "monotone at level {l}: {after} after {last}");
            assert!(after <= l * 1.001, "never lighter than before");
            assert!(after < 1.0, "never reaches the clip point: {after} at level {l}");
            last = after;
        }
        let at = |l: f32| s.levels.level(s.apply(scan_for(&s, [l; 3])))[1];
        assert!(at(1.0) < 0.9, "the white point itself is pushed down: {}", at(1.0));
        // what lay beyond the white point is no longer one flat white
        assert!(at(8.0) > at(2.0) + 0.002 && at(16.0) >= at(8.0), "the steps beyond white remain: {} {} {}", at(2.0), at(8.0), at(16.0));
    }

    #[test]
    fn a_bigger_knee_pushes_more_of_the_picture_down_and_the_middle_stays() {
        let (_, _, small) = setup(0.3, |_| {});
        let (_, _, big) = setup(1.5, |_| {});
        let mid = scan_for(&small, [0.3; 3]);
        assert_eq!(small.apply(mid), mid, "the middle of the range is not touched by the small knee");
        let near = scan_for(&small, [0.8; 3]);
        assert!(big.levels.level(big.apply(near))[1] < small.levels.level(small.apply(near))[1] - 0.01);
    }

    #[test]
    fn all_channels_are_scaled_by_the_same_factor_so_the_colours_keep_their_balance() {
        let (_, _, s) = setup(1.0, |_| {});
        // a warm highlight: red beyond the clip point, green near it, blue below it
        let levels = [2.0f32, 1.2, 0.7];
        let after = s.levels.level(s.apply(scan_for(&s, levels)));
        let ratios: Vec<f32> = (0..3).map(|c| after[c] / levels[c]).collect();
        assert!(ratios[0] < 0.8, "the highlight is pushed down: {ratios:?}");
        assert!(ratios.iter().all(|r| (r - ratios[0]).abs() < 2e-3), "every channel by the same factor: {ratios:?}");
    }

    #[test]
    fn exposure_moves_where_the_shoulder_begins() {
        let (_, _, normal) = setup(0.6, |_| {});
        let (_, _, brighter) = setup(0.6, |p| p.exposure = 1.0);
        // a tone the normal exposure leaves is one stop closer to clipping with one stop more exposure, and gets bent
        let px = scan_for(&normal, [0.4; 3]);
        assert_eq!(normal.apply(px), px);
        let b = brighter.apply(px);
        assert!(b[0] > px[0] && b[1] > px[1] && b[2] > px[2], "the brighter exposure pushes it down: {px:?} -> {b:?}");
    }

    #[test]
    fn the_quick_look_never_spares_a_pixel_the_shoulder_would_bend() {
        // whatever the colour stage does (gains above 1, saturation, mid-tone weights): a pixel the quick look passes over is one the
        // full calculation leaves alone as well
        let mut seed = 12345u32;
        let mut next = move || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) as f32 / (1u32 << 24) as f32 };
        let variants: [(&str, Box<dyn Fn(&mut Params)>); 6] = [
            ("plain", Box::new(|_| {})),
            ("warm", Box::new(|p| p.temp = 50.0)),
            ("tint", Box::new(|p| { p.tint = -50.0; p.temp = -50.0; })),
            ("saturated", Box::new(|p| p.presat = 5.0)),
            ("mids", Box::new(|p| { p.mids_red = 50.0; p.mids_blue = -50.0; p.presat = 4.0; })),
            ("bright", Box::new(|p| { p.exposure = 1.5; p.whites = 40.0; })),
        ];
        for (name, tweak) in &variants {
            for knee in [0.25f32, 1.25] {
                let (_, _, s) = setup(knee, |p| tweak(p));
                for _ in 0..4000 {
                    // levels from far below to far above the clip point, channels apart from each other
                    let levels = [0, 1, 2].map(|_| 0.02 * 800f32.powf(next()));
                    let px = scan_for(&s, levels);
                    let quick_pass = (0..3).all(|c| !(px[c] <= s.knee_scan[c]));
                    if quick_pass { assert_eq!(s.bend(px), px, "{name}, knee {knee}: skipped a pixel that gets bent, levels {levels:?}"); }
                }
            }
        }
    }

    #[test]
    fn a_warm_balance_clips_early_and_the_shoulder_knows() {
        // Temp +25 gives red a gain of 1.2 in the colour stage: a pixel at 0.9 in red is clipped there although it is below 1 before it
        let (a, p, s) = setup(0.25, |p| p.temp = 25.0);
        let conv = Converter::new(&a, &p, Encoding::Linear, None);
        let px = scan_for(&s, [0.9; 3]);
        let plain = conv.convert(px);
        assert!((plain[0] - conv.convert(scan_for(&s, [3.0; 3]))[0]).abs() < 1e-4, "red is clipped without the shoulder: {plain:?}");
        let recovered = conv.convert(s.apply(px));
        assert!(recovered[0] < plain[0] - 1e-3, "with it red is back under the clip point: {plain:?} -> {recovered:?}");
    }

    // ---- the lift

    #[test]
    fn no_knee_no_lift() {
        assert!(ShadowLift::new(0.0).is_none() && ShadowLift::new(-0.1).is_none() && ShadowLift::new(f32::NAN).is_none());
        assert!(ShadowLift::new(0.1).is_some());
    }

    #[test]
    fn everything_above_the_knee_is_left_exactly_as_it_is() {
        let l = ShadowLift::new(0.1).expect("a lift");
        for i in 0..=100 {
            let v = 0.1 + 0.9 * i as f32 / 100.0;
            assert_eq!(l.apply([v, v, v]), [v, v, v], "value {v}");
        }
        assert!(l.apply([f32::NAN, 0.5, 0.01])[0].is_nan(), "what is not a number stays as it is");
    }

    #[test]
    fn black_comes_up_in_order_with_a_slope_of_one_at_the_knee_and_no_step_lost() {
        let l = ShadowLift::new(0.1).expect("a lift");
        let at = |v: f32| l.apply([v; 3])[0];
        assert!((at(0.0) - 0.1 / std::f32::consts::E).abs() < 1e-6, "black comes to knee / e: {}", at(0.0));
        let mut last = -1.0f32;
        for i in 0..=400 {
            let v = 0.2 * i as f32 / 400.0;
            let out = at(v);
            assert!(out > last, "strictly in order at {v}: {out} after {last}");
            assert!(out >= v - 1e-7, "never darker than before");
            last = out;
        }
        // at least 1/e of every step remains in the lifted part, so a toe never turns tones into one flat value
        assert!((at(0.05) - at(0.04)) >= 0.01 / std::f32::consts::E * 0.99, "{} {}", at(0.04), at(0.05));
        // smooth into the untouched part
        let slope = (at(0.1005) - at(0.0995)) / 0.001;
        assert!((slope - 1.0).abs() < 0.02, "slope at the knee: {slope}");
    }

    #[test]
    fn a_bigger_knee_lifts_more_and_the_zones_follow() {
        let (small, big) = (ShadowLift::new(0.03).expect("small"), ShadowLift::new(0.15).expect("big"));
        // the knees of the sliders (+1 .. +5) in levels of 255: black comes up by a few levels, zone I (about 20) a little
        let levels = |l: &ShadowLift, v: u8| (l.apply([v as f32 / 255.0; 3])[0] * 255.0 - v as f32);
        assert!(levels(&big, 0) > levels(&small, 0) && levels(&big, 20) > levels(&small, 20) && levels(&small, 40) == 0.0);
        assert!(levels(&big, 0) > 10.0 && levels(&big, 0) < 20.0, "black at +5: {}", levels(&big, 0));
        assert!(levels(&big, 20) > 1.0 && levels(&big, 20) < 8.0, "zone I at +5: {}", levels(&big, 20));
        assert!(levels(&big, 60) == 0.0, "the middle stays");
    }
}
