//! Was the negative scanned with the right exposure? The camera is a light meter for the film: the clear film base is the lightest
//! thing of the picture, and every denser tone is a fraction of its light. A base far under the sensor's limit wastes the sensor: the
//! dense parts of the negative (the lights of the positive) then lie in the dark of the raw file, where its noise is. A base at the limit,
//! or a picture with pixels over it, loses what was beyond it for good, and nothing in the program can bring it back.
//!
//! The check reads the raw scan (before anything is done to it): the film base's level in its brightest channel (a share of the sensor's
//! full scale), and how much of the picture itself is full. The film's black edge and the bare light around it do not count: the bare
//! light is brighter than the base and is full in every well-exposed scan.
//!
//! The advice aims at [`TARGET`]: bright enough for the least noise, far enough from the limit that the base and the grain on it stay
//! clear of it. Doubling the light halves the noise's square (shot noise), so `s` stops more light is `1 - 2^(-s/2)` less noise.
use crate::{Cutout, Scan, Settings};

/// The level the film base is best exposed to, as a share of the sensor's full scale (the brightest channel).
pub const TARGET: f32 = 0.85;
/// A base over this is too near the limit (grain on it is cut off); a base under [`DARK`] wastes the sensor.
pub const NEAR_LIMIT: f32 = 0.95;
pub const DARK: f32 = 0.60;
/// Pixels of the picture at or over this (in any channel) are full.
pub const FULL: f32 = 0.99;
/// This share of the picture may be full before it is a warning (a speck or a lamp in the picture can be).
pub const CLIPPED_WARN: f32 = 0.0005;

/// What the check found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScanCheck {
    /// The film base in the raw scan, per channel, as a share of the full scale.
    pub base: [f32; 3],
    /// The share of the picture with a full pixel in any channel.
    pub clipped: f32,
    /// The exposure time of the scan, in seconds, when the file says.
    pub exposure: Option<f64>,
}

/// How well the scan is exposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Full pixels in the picture, or a base against the limit: shorter.
    TooBright,
    /// Between [`DARK`] and [`NEAR_LIMIT`]: fine.
    Good,
    /// Under [`DARK`]: there is room for more light.
    RoomLeft,
}

impl ScanCheck {
    /// The film base's level: its brightest channel.
    pub fn level(&self) -> f32 { self.base.iter().cloned().fold(0.0, f32::max) }

    /// The stops of light the base has left before the sensor is full.
    pub fn headroom(&self) -> f32 { -self.level().max(1e-6).log2() }

    pub fn verdict(&self) -> Verdict {
        if self.clipped > CLIPPED_WARN || self.level() > NEAR_LIMIT { Verdict::TooBright }
        else if self.level() < DARK { Verdict::RoomLeft }
        else { Verdict::Good }
    }

    /// The change of the exposure that brings the base to [`TARGET`], in stops, rounded to a third (plus: longer); 0 when it is near enough.
    pub fn change(&self) -> f32 {
        let mut stops = (TARGET / self.level().max(1e-6)).log2();
        // full pixels in the picture: at least a third of a stop shorter, whatever the base says
        if self.clipped > CLIPPED_WARN { stops = stops.min(-1.0 / 3.0); }
        let thirds = (stops * 3.0).round() / 3.0;
        if thirds.abs() < 0.3 { 0.0 } else { thirds }
    }

    /// How much less noise the change gives: nothing for a shorter exposure.
    pub fn quieter(&self) -> f32 { 1.0 - (-self.change().max(0.0) / 2.0).exp2() }

    /// A time of `seconds` as a camera shows it: 1/30 s, 0.8 s, 2 s.
    pub fn time_text(seconds: f64) -> String {
        if !(seconds.is_finite() && seconds > 0.0) { return String::new(); }
        if seconds < 0.4 { format!("1/{} s", (1.0 / seconds).round() as u32) }
        else if (seconds - seconds.round()).abs() < 0.05 { format!("{} s", seconds.round() as u32) }
        else { format!("{seconds:.1} s") }
    }

    /// The exposure time that gives [`change`](Self::change), when the scan's is known, as the camera has it (steps of a third of a stop).
    pub fn advised_time(&self) -> Option<f64> { self.exposure.map(|t| Self::camera_step(t * f64::from(self.change()).exp2())) }

    /// The shutter time a camera has nearest to `seconds` (on a logarithmic scale).
    pub fn camera_step(seconds: f64) -> f64 {
        const STEPS: [f64; 40] = [1.0 / 250.0, 1.0 / 200.0, 1.0 / 160.0, 1.0 / 125.0, 1.0 / 100.0, 1.0 / 80.0, 1.0 / 60.0, 1.0 / 50.0, 1.0 / 40.0, 1.0 / 30.0, 1.0 / 25.0, 1.0 / 20.0,
            1.0 / 15.0, 1.0 / 13.0, 1.0 / 10.0, 1.0 / 8.0, 1.0 / 6.0, 1.0 / 5.0, 1.0 / 4.0, 0.3, 0.4, 0.5, 0.6, 0.8, 1.0, 1.3, 1.6, 2.0, 2.5, 3.2, 4.0, 5.0, 6.0, 8.0, 10.0, 13.0, 15.0, 20.0, 25.0, 30.0];
        STEPS.iter().cloned().min_by(|a, b| (a / seconds).ln().abs().total_cmp(&(b / seconds).ln().abs())).unwrap_or(seconds)
    }

    /// A number as the language writes it, with `digits` after the point.
    fn num(x: f32, digits: usize) -> String { crate::decimals(format!("{x:.digits$}")) }

    /// One line for the window and the command line.
    pub fn summary(&self) -> String {
        let (level, head) = (Self::num(100.0 * self.level(), 0), Self::num(self.headroom(), 1));
        let mut text = crate::trf!("Filmbasis op {level} % van de volle schaal ({head} stop onder vol)", "Film base at {level} % of the full scale ({head} stops under full)");
        if self.clipped > CLIPPED_WARN { let share = Self::num(100.0 * self.clipped, 2); text += &crate::trf!("; {share} % van het beeld is vol", "; {share} % of the picture is full"); }
        text
    }

    /// What to do about it, in a sentence.
    pub fn advice(&self) -> String {
        let change = self.change();
        let how = match self.advised_time() {
            Some(t) if change != 0.0 => crate::decimals(format!(" ({} → {})", Self::time_text(self.exposure.unwrap_or(0.0)), Self::time_text(t))),
            _ => String::new(),
        };
        match self.verdict() {
            Verdict::TooBright if self.clipped > CLIPPED_WARN => {
                let stops = Self::num(-change, 1);
                crate::trf!("Vol in het beeld: wat daar voorbij de sensor lag is verloren. Belicht {stops} stop korter{how} of sluit het diafragma.", "Full pixels in the picture: what lay beyond the sensor there is lost. Expose {stops} stops shorter{how} or close the aperture.")
            }
            Verdict::TooBright => {
                let stops = Self::num(-change, 1);
                crate::trf!("De basis zit tegen de grens van de sensor: belicht {stops} stop korter{how}.", "The base is against the sensor's limit: expose {stops} stops shorter{how}.")
            }
            Verdict::RoomLeft if change > 0.0 => {
                let (stops, quieter) = (Self::num(change, 1), Self::num(100.0 * self.quieter(), 0));
                crate::trf!("Er is ruimte: {stops} stop langer belichten{how} geeft ongeveer {quieter} % minder ruis in alle tonen.", "There is room: exposing {stops} stops longer{how} gives about {quieter} % less noise in all tones.")
            }
            _ => crate::tr!("De belichting van de scan is goed.", "The exposure of the scan is good.").to_string(),
        }
    }
}

/// The picture area of a scan (the film's black edge on its border stays out), as the axis-aligned box (x0, x1, y0, y1) of the frame, a little smaller.
pub(crate) fn picture_box(scan: &Scan, cut: &Cutout<'_>) -> (usize, usize, usize, usize) {
    match cut.geom {
        Some(g) => {
            let (hw, hh) = (g.cw * 0.5 * 0.96, g.ch * 0.5 * 0.96);
            let (ex, ey) = (hw * g.theta.cos().abs() + hh * g.theta.sin().abs(), hw * g.theta.sin().abs() + hh * g.theta.cos().abs());
            (((g.cx - ex).max(0.0)) as usize, ((g.cx + ex).min(scan.w as f32 - 1.0)) as usize, ((g.cy - ey).max(0.0)) as usize, ((g.cy + ey).min(scan.h as f32 - 1.0)) as usize)
        }
        None => (0, scan.w.saturating_sub(1), 0, scan.h.saturating_sub(1)),
    }
}

/// Checks a scan, with the cut-out made of it (the film base in it, and where the picture lies). `None` when no film base is known.
pub fn check(scan: &Scan, cut: &Cutout<'_>, s: &Settings) -> Option<ScanCheck> {
    let base = s.film_base.or(cut.base).filter(|b| b.iter().all(|v| v.is_finite() && *v > 0.0))?;
    let (x0, x1, y0, y1) = picture_box(scan, cut);
    let step = (((x1.saturating_sub(x0)) * (y1.saturating_sub(y0))) as f32 / 4_000_000.0).sqrt().ceil().max(1.0) as usize;
    let (mut full, mut n) = (0usize, 0usize);
    for y in (y0..=y1).step_by(step) {
        for x in (x0..=x1).step_by(step) {
            if let Some(p) = scan.data.get(y * scan.w + x) { n += 1; if p.iter().any(|v| *v >= FULL) { full += 1; } }
        }
    }
    Some(ScanCheck { base, clipped: if n == 0 { 0.0 } else { full as f32 / n as f32 }, exposure: scan.meta.exposure_time })
}

/// What to say when no film base is known.
fn no_base() -> String { crate::tr!("de filmbasis is niet bekend: kies hem eerst, of laat het kader met blanke film rond het beeld vinden", "the film base is not known: pick it first, or let the frame with clear film round the picture be found").into() }

/// Reads a file and checks it (as the settings say it is cut out).
pub fn check_file(path: &std::path::Path, s: &Settings) -> Result<ScanCheck, String> {
    let scan = crate::load_with(path, s)?;
    let cut = crate::cutout(&scan, s)?;
    check(&scan, &cut, s).ok_or_else(no_base)
}

/// Reads a file once and checks both how it was exposed and whether it is in focus (the second is `None` when the picture has no sharp edge to judge by).
pub fn check_file_and_focus(path: &std::path::Path, s: &Settings) -> Result<(ScanCheck, Option<crate::focus::FocusCheck>), String> {
    let scan = crate::load_with(path, s)?;
    let cut = crate::cutout(&scan, s)?;
    let exposure = check(&scan, &cut, s).ok_or_else(no_base)?;
    Ok((exposure, crate::focus::check(&scan, &cut, s)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_of(level: f32, clipped: f32, exposure: Option<f64>) -> ScanCheck { ScanCheck { base: [level * 0.3, level, level * 0.85], clipped, exposure } }

    #[test]
    fn a_dark_base_is_told_to_have_more_light_and_a_bright_one_less() {
        let dark = check_of(0.4, 0.0, Some(1.0 / 30.0));
        assert_eq!(dark.verdict(), Verdict::RoomLeft);
        assert!(dark.change() > 0.5 && dark.advised_time().unwrap() > 1.0 / 30.0);
        let tight = check_of(0.97, 0.0, None);
        assert_eq!(tight.verdict(), Verdict::TooBright);
        assert!(tight.change() <= 0.0);
        let good = check_of(0.8, 0.0, Some(0.01));
        assert_eq!(good.verdict(), Verdict::Good);
        assert_eq!(good.change(), 0.0);
    }

    #[test]
    fn full_pixels_in_the_picture_always_mean_shorter_whatever_the_base_says() {
        let c = check_of(0.5, 0.01, Some(0.1));
        assert_eq!(c.verdict(), Verdict::TooBright);
        assert!(c.change() < 0.0 && c.advised_time().unwrap() < 0.1);
    }

    #[test]
    fn the_advice_is_in_thirds_of_a_stop_and_more_light_means_less_noise() {
        let c = check_of(0.5, 0.0, None);
        let thirds = c.change() * 3.0;
        assert!((thirds - thirds.round()).abs() < 1e-4);
        assert!(c.quieter() > 0.0 && c.quieter() < 0.5);
        assert_eq!(check_of(0.97, 0.0, None).quieter(), 0.0);
    }

    #[test]
    fn the_advised_time_is_one_the_camera_has() {
        assert!((ScanCheck::camera_step(1.0 / 19.0) - 1.0 / 20.0).abs() < 1e-9);
        assert!((ScanCheck::camera_step(0.7) - 0.6).abs() < 1e-9 || (ScanCheck::camera_step(0.7) - 0.8).abs() < 1e-9);
        let c = check_of(0.49, 0.0, Some(1.0 / 30.0));
        assert!(c.advised_time().unwrap() > 1.0 / 30.0);
    }

    #[test]
    fn times_read_as_a_camera_shows_them() {
        assert_eq!(ScanCheck::time_text(1.0 / 30.0), "1/30 s");
        assert_eq!(ScanCheck::time_text(2.0), "2 s");
        assert_eq!(ScanCheck::time_text(0.8), "0.8 s");
        assert_eq!(ScanCheck::time_text(f64::NAN), "");
    }
}
