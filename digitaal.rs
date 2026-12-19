//! Digital photos (camera raws) in black and white. A photo is read as linear camera RGB, white balanced as the camera had it and turned
//! upright; when it is cut out it becomes a negative: its grey (from the eye's mix, a panchromatic mix or one colour of the Bayer pattern,
//! with the colour filter sliders) is given the density a softly developed film would have for it. From there it goes through the same
//! conversion as a scan of film: Multigrade, the sliders, the zones, burn and dodge.
//!
//! A digital raw has about one and a half times the range of a negative (measured: 1.9 to 2.9 against 1.2 to 2.1), which is why the
//! "development" compresses it, as a film is developed N-1 for a subject with much contrast. The print is exposed for the camera's
//! middle grey, whatever the rest of the picture is, and prints it in zone V. Where that grey lies in the raw differs more than a stop
//! from camera to camera, so it is looked up per camera (see [`middle_of`]).

use crate::{Scan, Settings};
use lightcraft_color::{Xy, cct};
use lightcraft_raw::{ColorData, Orientation, color, demosaic::Method};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

/// What a raw says about its colours, kept with the scan so that white balance can still be chosen after reading it.
pub struct Source {
    color: ColorData,
    as_shot: Xy,
    /// The camera's white balance multipliers, already on the pixels (smallest is 1).
    wb: [f32; 3],
    /// The value of a clipped neutral in the pixels (1, or more with a DNG's baseline exposure).
    clip: f32,
    /// The light in the pixels that is this camera's middle grey (see [`middle_of`]).
    middle: f32,
}

/// The white balance of a digital photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhiteBalance {
    #[default]
    Camera,
    Daylight,
    Cloudy,
    Shade,
    Tungsten,
    Fluorescent,
    /// By temperature and tint, set by hand or measured on something grey.
    Custom,
}

impl WhiteBalance {
    pub const ALL: [WhiteBalance; 7] = [Self::Camera, Self::Daylight, Self::Cloudy, Self::Shade, Self::Tungsten, Self::Fluorescent, Self::Custom];
    pub fn label(self) -> &'static str {
        match self {
            Self::Camera => tr!("Zoals de camera stond", "As the camera was set"),
            Self::Daylight => tr!("Daglicht (5500 K)", "Daylight (5500 K)"),
            Self::Cloudy => tr!("Bewolkt (6500 K)", "Cloudy (6500 K)"),
            Self::Shade => tr!("Schaduw (7500 K)", "Shade (7500 K)"),
            Self::Tungsten => tr!("Gloeilamp (2850 K)", "Tungsten (2850 K)"),
            Self::Fluorescent => tr!("Tl-licht (3800 K)", "Fluorescent (3800 K)"),
            Self::Custom => tr!("Zelf instellen of gemeten", "Set by hand or measured"),
        }
    }
}

/// What the grey of a digital photo is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GreyFrom {
    /// The lightness the eye sees: mostly green, some red, little blue.
    #[default]
    Eye,
    /// The three colours alike, about what panchromatic film does: for a real filter in front of the lens.
    Pan,
    /// Only the red, green or blue pixels of the Bayer pattern.
    Red,
    Green,
    Blue,
}

impl GreyFrom {
    pub const ALL: [GreyFrom; 5] = [Self::Eye, Self::Pan, Self::Red, Self::Green, Self::Blue];
    pub fn label(self) -> &'static str {
        match self {
            Self::Eye => tr!("Zoals het oog", "As the eye sees it"),
            Self::Pan => tr!("Zoals panchromatische film", "As panchromatic film"),
            Self::Red => tr!("Alleen de rode pixels", "Only the red pixels"),
            Self::Green => tr!("Alleen de groene pixels", "Only the green pixels"),
            Self::Blue => tr!("Alleen de blauwe pixels", "Only the blue pixels"),
        }
    }
    fn channel(self) -> Option<usize> { match self { Self::Red => Some(0), Self::Green => Some(1), Self::Blue => Some(2), _ => None } }
}

/// The settings a digital photo starts with.
pub fn default_settings() -> Settings {
    Settings { digital: true, flip: false, mono: false, edge: 0.0, ..Settings::default() }
}

/// The light (1 = a clipped neutral) that the development takes for middle grey: it prints in zone V. The light of a photo is first
/// brought to this from where its camera puts middle grey.
pub const MIDDLE: f32 = 0.085;

/// Where middle grey (18%) lies in the pixels of a photo, per camera: cameras keep very different room above it for the highlights.
/// Measured on a photographer's own raws from over the years, lens correction on: the light at the place in the histogram where the
/// camera's own JPEG has 18% grey (118). A DNG carries a baseline exposure that has already evened most of it out.
fn middle_of(model: Option<&str>, dng: bool) -> f32 {
    match (model.unwrap_or("").trim(), dng) {
        ("X-Pro2" | "X-E2", false) => 0.175,
        ("X-Pro2" | "X-E2", true) => 0.115,
        (_, true) => 0.103,
        ("Canon EOS 10D", _) => 0.134,
        ("PENTAX 645Z", _) => 0.125,
        ("NIKON Z 7_2", _) => 0.080,
        ("ILCE-7CR", _) => 0.078,
        ("Canon EOS 500D" | "DC-S1R", _) => 0.077,
        ("NIKON D810", _) => 0.072,
        _ => MIDDLE,
    }
}
/// The "film base" of the made negative, as a scan value.
pub const BASE: f32 = 0.8;
/// How far below middle grey the made negative reaches the film base, in log10 of light (about 7.6 stops).
const FOOT: f32 = 2.3;
/// Above middle grey by this much (log10 of light) the highlights start to be held back, over a density of [`SHOULDER`].
const KNEE: f32 = 0.55;
const SHOULDER: f32 = 0.35;

/// The gamma of the development with the slider at 0: about N-1 against a normal film (0.60), for the longer range of a raw.
const GAMMA: f32 = 0.47;
/// What Darks of a digital photo stands at when its slider is at 0: zones II to IV a little open, so dark grey keeps its texture.
const DARKS: f32 = 5.0;

/// The gamma of the development for the slider (-100..100).
pub fn gamma_of(develop: f32) -> f32 {
    let d = if develop.is_finite() { develop.clamp(-100.0, 100.0) } else { 0.0 };
    GAMMA * (d / 100.0).exp2()
}

/// The value the camera's middle grey prints at.
pub fn middle_value() -> f32 {
    let r = crate::paper::iso_range(crate::DEFAULT_GRADE);
    let zone_v = crate::paper::exposure_for(crate::zones::mid_grey(), r, 0.0);
    crate::paper::print_value(crate::paper::print_density_soft(zone_v, r, 0.0))
}

/// The Darks a conversion on paper works with: the slider, and for a digital photo [`DARKS`] on top of that.
pub fn darks_of(s: &Settings) -> f32 {
    if s.digital && crate::paper_grade_of(s).is_some() { s.darks + DARKS } else { s.darks }
}

/// The density above the film base that `light` (1 = a clipped neutral) gets.
pub fn density_of(light: f32, gamma: f32) -> f32 {
    let e = (light.max(1e-7) / MIDDLE).log10();
    let mid = 0.05 + gamma * FOOT;
    let mut y = mid + gamma * e;
    let knee = mid + gamma * KNEE;
    if y > knee { y = knee + SHOULDER * ((y - knee) / SHOULDER).tanh(); }
    // the foot runs out softly into the film base instead of hitting it
    let t = 0.04;
    let z = (y - 0.02) / t;
    0.02 + t * if z > 20.0 { z } else { z.exp().ln_1p() }
}

/// The density (as [`crate::paper`] counts it, from a scan value of 1) of the camera's middle grey in the made negative: what the print
/// is exposed for.
pub fn middle_density(s: &Settings) -> f32 { -BASE.log10() + density_of(MIDDLE, gamma_of(s.develop)) }

/// Reads a camera raw: demosaiced, white balanced as the camera had it, turned upright.
pub fn load(path: &Path) -> Result<Scan, String> {
    let bytes = std::fs::read(path).map_err(|e| trf!("lezen mislukt: {e}", "reading failed: {e}"))?;
    let mut raw = lightcraft_raw::decode(&bytes).map_err(|e| trf!("decoderen mislukt: {e}", "decoding failed: {e}"))?;
    drop(bytes);
    fill_colours(&mut raw);
    let rgb = raw.develop(Method::Ahd).map_err(|e| trf!("ontwikkelen mislukt: {e}", "developing failed: {e}"))?;
    let as_shot = color::as_shot_white_xy(&raw);
    let wb = color::camera_transform(&raw, as_shot).wb;
    let exposure = (raw.color.baseline_exposure as f32).clamp(-3.0, 3.0).exp2();
    let (mut data, w, h) = (rgb.data, rgb.width, rgb.height);
    let gain = wb.map(|v| v * exposure);
    for p in &mut data { for c in 0..3 { p[c] = (p[c] * gain[c]).max(0.0); } }
    let (data, w, h) = upright(data, w, h, raw.orientation);
    let mut meta = raw.metadata.clone();
    meta.orientation = None;
    let dng = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dng"));
    let middle = middle_of(raw.metadata.model.as_deref(), dng);
    let source = Source { color: raw.color.clone(), as_shot, wb, clip: exposure, middle };
    Ok(Scan { data, w, h, meta, lens_note: String::new(), gain: None, flat: None, keystone: None, flat_fit: None, digital: Some(Arc::new(source)) })
}

/// The colour matrices of the cameras BWConvert knows: XYZ to camera under lamplight and under daylight, in ten-thousandths. They are
/// Adobe's, as darktable and RapidRAW use them and as Adobe's DNG converter writes them into a DNG of the same camera (see NOTICE.md).
/// The name is the model as the camera writes it in its files.
const MATRICES: &[(&str, [i16; 9], [i16; 9])] = &[
    ("Canon EOS 10D", [8985, -3002, -447, -5604, 12978, 2940, -1424, 2167, 9412], [8197, -2000, -1118, -6714, 14335, 2592, -2536, 3178, 8266]),
    ("Canon EOS 500D", [5660, -436, -88, -5034, 12093, 3347, -926, 2289, 6588], [4763, 712, -646, -6821, 14399, 2640, -1921, 3276, 6561]),
    ("X-E2", [12670, -6600, 88, -2824, 10665, 2495, -842, 1988, 7109], [8458, -2451, -855, -4597, 12447, 2407, -1475, 2482, 6526]),
    ("X-Pro2", [13390, -7310, 216, -3983, 11994, 2238, -435, 1035, 6328], [11434, -4948, -1210, -3746, 12042, 1903, -666, 1479, 5235]),
    ("NIKON D810", [10354, -4532, 31, -5168, 12906, 2518, -733, 1407, 8361], [9369, -3195, -791, -4488, 12430, 2301, -893, 1796, 6872]),
    ("NIKON Z 7_2", [14496, -8028, 682, -4650, 12681, 2185, -210, 781, 8334], [13705, -6004, -1400, -5464, 13568, 2062, -940, 1706, 7618]),
    ("ILCE-7CR", [9185, -4857, 505, -3651, 11061, 2982, -161, 698, 6769], [8200, -2976, -719, -4296, 12053, 2532, -429, 1282, 5774]),
    ("PENTAX 645Z", [13312, -8246, 496, -3637, 11117, 2897, -141, 750, 7626], [9519, -3591, -664, -4074, 11725, 2671, -624, 1501, 6653]),
    ("DMC-LX3", [9946, -4716, 430, -4440, 11224, 3705, -676, 1538, 6348], [8128, -2668, -655, -6134, 13307, 3161, -1782, 2568, 6083]),
    ("DC-S1R", [14113, -8165, 413, -5716, 15256, 310, -48, 467, 7624], [11822, -5321, -1249, -5958, 15114, 766, -614, 1264, 7043]),
];

fn matrices_of(model: &str) -> Option<[lightcraft_color::Mat3; 2]> {
    let (_, lamp, day) = MATRICES.iter().find(|(m, ..)| *m == model.trim())?;
    Some([lamp, day].map(|v| lightcraft_color::Mat3(std::array::from_fn(|r| std::array::from_fn(|c| f64::from(v[r * 3 + c]) / 10000.0)))))
}

/// A raw that does not say what its colours are (most that are not a DNG) gets the matrices of its camera from [`MATRICES`], or else the
/// measured ones LightCraft has for the camera or for one with the same sensor. Without any there is no white balance by temperature,
/// nothing to measure grey with, and the greys of coloured things are off.
fn fill_colours(raw: &mut lightcraft_raw::RawImage) {
    if color::has_matrix(&raw.color) { return; }
    let Some(model) = raw.metadata.model.as_deref() else { return };
    if let Some(pair) = matrices_of(model) {
        // standard illuminant A and D65
        raw.color.illuminant = [17, 21];
        raw.color.color_matrix = pair.map(Some);
        raw.color.forward_matrix = [None, None];
        return;
    }
    let (make, like) = match model.trim() {
        "ILCE-7C" => (Some("Sony"), "ILCE-7M3"),
        "X-T2" => (Some("Fujifilm"), "X-T3"),
        m => (raw.metadata.make.as_deref(), m),
    };
    if let Some(camera) = lightcraft_raw::spectral::find(make, like) { camera.fill(&mut raw.color); }
}

/// How the camera was held, from the start of the file.
pub(crate) fn orientation_of(path: &Path) -> Orientation {
    use std::io::Read;
    let mut head = Vec::new();
    let read = |limit: u64, head: &mut Vec<u8>| { head.clear(); std::fs::File::open(path).and_then(|f| f.take(limit).read_to_end(head)).is_ok() };
    for limit in [4 << 20, u64::MAX] {
        if read(limit, &mut head) { if let Ok(info) = lightcraft_raw::probe_info(&head) { return info.orientation; } }
    }
    Orientation::Normal
}

/// The picture as it is meant to be looked at.
pub(crate) fn upright<T: Copy>(data: Vec<T>, w: usize, h: usize, o: Orientation) -> (Vec<T>, usize, usize) {
    use Orientation::*;
    let turned = matches!(o, Transpose | Rotate90 | Transverse | Rotate270);
    if matches!(o, Normal) || data.is_empty() { return (data, w, h); }
    let (ow, oh) = if turned { (h, w) } else { (w, h) };
    let mut out = Vec::with_capacity(data.len());
    for y in 0..oh {
        for x in 0..ow {
            let (sx, sy) = match o {
                Normal => (x, y),
                FlipH => (w - 1 - x, y),
                Rotate180 => (w - 1 - x, h - 1 - y),
                FlipV => (x, h - 1 - y),
                Transpose => (y, x),
                Rotate90 => (y, h - 1 - x),
                Transverse => (w - 1 - y, h - 1 - x),
                Rotate270 => (w - 1 - y, x),
            };
            out.push(data[sy * w + sx]);
        }
    }
    (out, ow, oh)
}

/// The white the settings develop the photo for.
fn white_for(src: &Source, s: &Settings) -> Xy {
    let at = |k: f64, tint: f64| cct::temp_tint_to_xy(k, tint);
    match s.wb_mode {
        WhiteBalance::Camera => src.as_shot,
        WhiteBalance::Daylight => at(5500.0, 0.0),
        WhiteBalance::Cloudy => at(6500.0, 0.0),
        WhiteBalance::Shade => at(7500.0, 0.0),
        WhiteBalance::Tungsten => at(2850.0, 0.0),
        WhiteBalance::Fluorescent => at(3800.0, 15.0),
        WhiteBalance::Custom => at((s.wb_kelvin as f64).clamp(2000.0, 15000.0), (s.wb_tint as f64).clamp(-150.0, 150.0)),
    }
}

/// From the pixels as they are stored (camera RGB with the camera's white balance) to linear Rec.2020 developed for `white`.
fn to_rec2020(src: &Source, white: Xy) -> [[f32; 3]; 3] {
    let t = color::camera_transform_of(&src.color, white);
    let mut d = [0, 1, 2].map(|c| t.wb[c] / src.wb[c]);
    let g = d[1];
    for v in &mut d { *v /= g; }
    let mut m = [[0f32; 3]; 3];
    for (r, row) in m.iter_mut().enumerate() {
        for (c, v) in row.iter_mut().enumerate() { *v = t.matrix.0[r][c] as f32 * d[c]; }
    }
    m
}

/// The filters of the buttons in the window, each with the hue (degrees) it has.
pub fn filters() -> [(&'static str, f32); 5] {
    [(tr!("Geel", "Yellow"), 58.0), (tr!("Oranje", "Orange"), 30.0), (tr!("Rood", "Red"), 0.0), (tr!("Groen", "Green"), 120.0), (tr!("Blauw", "Blue"), 225.0)]
}

/// The filter that the three sliders of earlier versions stood for, when they were on one of the buttons: its hue and strength.
/// Anything set by hand with those sliders has no counterpart.
pub(crate) fn filter_from_old(old: [f32; 3]) -> Option<(f32, f32)> {
    let buttons: [([f32; 3], f32); 5] = [([0.0, 0.0, -60.0], 58.0), ([55.0, 0.0, -75.0], 30.0), ([100.0, 0.0, -60.0], 0.0), ([0.0, -70.0, 0.0], 120.0), ([0.0, 0.0, 80.0], 225.0)];
    buttons.iter().find(|(v, _)| *v == old).map(|(_, hue)| (*hue, 100.0))
}

/// How much red, green and blue (linear sRGB) count in the grey behind a full filter of this hue. The three add up to 1, so a grey stays
/// as light as it was; a part below 0 is what makes a red filter take a blue sky further down than the red pixels alone would. From
/// one filter to the next it glides.
fn filter_shares(hue: f32) -> [f32; 3] {
    const FILTERS: [(f32, [f32; 3]); 8] = [
        (0.0, [1.15, 0.0, -0.15]),   // red (25)
        (30.0, [0.70, 0.30, 0.0]),   // orange (21)
        (58.0, [0.42, 0.58, 0.0]),   // yellow (8)
        (120.0, [0.05, 1.0, -0.05]), // green (58)
        (180.0, [-0.10, 0.60, 0.50]),
        (225.0, [0.0, 0.15, 0.85]),  // blue (47)
        (300.0, [0.55, -0.10, 0.55]),
        (360.0, [1.15, 0.0, -0.15]),
    ];
    let hue = if hue.is_finite() { hue.rem_euclid(360.0) } else { 0.0 };
    let i = FILTERS.windows(2).position(|p| hue <= p[1].0).unwrap_or(6);
    let ((a, from), (b, to)) = (FILTERS[i], FILTERS[i + 1]);
    let t = (hue - a) / (b - a);
    std::array::from_fn(|c| from[c] + t * (to[c] - from[c]))
}

/// From the linear Rec.2020 the pixels are worked in to linear sRGB.
const TO_SRGB: [[f32; 3]; 3] = [[1.6605, -0.5876, -0.0728], [-0.1246, 1.1329, -0.0083], [-0.0182, -0.1006, 1.1187]];

/// The eight colours that can be made lighter or darker one by one, and the hue (degrees) each of them sits at.
const COLOUR_HUES: [f32; 8] = [0.0, 25.0, 55.0, 100.0, 175.0, 215.0, 270.0, 315.0];

pub fn colour_names() -> [&'static str; 8] {
    [tr!("Rood", "Red"), tr!("Oranje", "Orange"), tr!("Geel", "Yellow"), tr!("Groen", "Green"), tr!("Aqua", "Aqua"), tr!("Blauw", "Blue"), tr!("Paars", "Purple"), tr!("Magenta", "Magenta")]
}

/// How far a colour slider goes at 100, in stops.
const MIX_STOPS: f32 = 1.5;

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The hue (degrees) of a pixel (linear Rec.2020) and how much it is a colour at all, 0..1: what is nearly grey or nearly black is none,
/// so noise is not sorted into colours.
fn hue_of(rgb: [f32; 3]) -> Option<(f32, f32)> {
    let v: [f32; 3] = std::array::from_fn(|r| (TO_SRGB[r][0] * rgb[0] + TO_SRGB[r][1] * rgb[1] + TO_SRGB[r][2] * rgb[2]).max(0.0).powf(1.0 / 2.2));
    let (top, low) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
    let span = top - low;
    if !(span > 1e-6) { return None; }
    let much = smooth(0.06, 0.30, span / top) * smooth(0.03, 0.12, top);
    if much <= 0.0 { return None; }
    Some((60.0 * if top == v[0] { ((v[1] - v[2]) / span).rem_euclid(6.0) } else if top == v[1] { (v[2] - v[0]) / span + 2.0 } else { (v[0] - v[1]) / span + 4.0 }, much))
}

/// How much a pixel is of the one colour at `hue`: all of it close by, gliding to nothing further round the wheel.
fn of_hue(rgb: [f32; 3], hue: f32) -> f32 {
    let Some((own, much)) = hue_of(rgb) else { return 0.0 };
    let away = (own - hue).rem_euclid(360.0);
    much * (1.0 - smooth(15.0, 65.0, away.min(360.0 - away)))
}

/// How much a pixel (linear Rec.2020) is of each of the eight colours. The two colours its hue lies between share it.
fn colours_of(rgb: [f32; 3]) -> [f32; 8] {
    let mut out = [0.0; 8];
    let Some((hue, much)) = hue_of(rgb) else { return out };
    let i = COLOUR_HUES.iter().rposition(|h| *h <= hue).unwrap_or(7);
    let j = (i + 1) % 8;
    let to = if j == 0 { 360.0 } else { COLOUR_HUES[j] };
    let t = smooth(COLOUR_HUES[i], to, hue);
    out[i] = (1.0 - t) * much;
    out[j] += t * much;
    out
}

/// The colour sliders after a drag of `by` on a place that is `colours` (see [`colours_at`]): the colour there is most of moves by
/// `by`, its neighbour by its share.
pub fn dragged_mix(before: [f32; 8], colours: [f32; 8], by: f32) -> [f32; 8] {
    let top = colours.iter().fold(0.0f32, |a, b| a.max(*b));
    if top <= 0.0 { return before; }
    std::array::from_fn(|i| if colours[i] > 0.0 { (before[i] + by * colours[i] / top).round().clamp(-100.0, 100.0) } else { before[i] })
}

/// The filter and the colour sliders of a photo, ready to be used on its pixels.
#[derive(Clone, Copy)]
struct Filtering {
    /// The filter's shares, for Rec.2020 pixels, and how much of it there is (0..1).
    shares: [f32; 3],
    strength: f32,
    /// The filter's hue and how much lighter or darker that colour becomes, in stops.
    hue: f32,
    stops: f32,
    mix: Option<[f32; 8]>,
}

impl Filtering {
    fn of(s: &Settings) -> Option<Filtering> {
        let strength = if s.filter_strength.is_finite() { s.filter_strength.clamp(0.0, 100.0) / 100.0 } else { 0.0 };
        let mix = s.mix.map(|v| if v.is_finite() { v.clamp(-100.0, 100.0) } else { 0.0 });
        let mix = (mix != [0.0; 8]).then_some(mix);
        let stops = if s.filter_light.is_finite() { s.filter_light.clamp(-100.0, 100.0) / 100.0 * MIX_STOPS } else { 0.0 };
        if strength == 0.0 && stops == 0.0 && mix.is_none() { return None; }
        let w = filter_shares(s.filter_hue);
        Some(Filtering { shares: std::array::from_fn(|c| w[0] * TO_SRGB[0][c] + w[1] * TO_SRGB[1][c] + w[2] * TO_SRGB[2][c]), strength, hue: s.filter_hue, stops, mix })
    }

    /// The light of one pixel (linear Rec.2020) with the filter and the colour sliders, when `grey` is its light without them.
    fn light(&self, rgb: [f32; 3], grey: f32) -> f32 {
        let behind = self.shares[0] * rgb[0] + self.shares[1] * rgb[1] + self.shares[2] * rgb[2];
        let mut light = ((1.0 - self.strength) * grey + self.strength * behind).max(0.0);
        if self.stops != 0.0 { light *= (of_hue(rgb, self.hue) * self.stops).exp2(); }
        let Some(mix) = self.mix else { return light };
        let colours = colours_of(rgb);
        let stops: f32 = (0..8).map(|i| colours[i] * mix[i]).sum::<f32>() / 100.0 * MIX_STOPS;
        light * stops.exp2()
    }
}

/// Makes the pixels of a digital photo (as [`load`] gives them) into the pixels of a negative.
pub(crate) fn to_negative(buf: &mut [[f32; 3]], src: &Source, s: &Settings) {
    let m = to_rec2020(src, white_for(src, s));
    let gamma = gamma_of(s.develop);
    let to_middle = MIDDLE / src.middle;
    let weights: [f32; 3] = if s.grey_from == GreyFrom::Pan { [1.0 / 3.0; 3] } else { [0.2627, 0.6780, 0.0593] };
    let filtering = Filtering::of(s);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let chunk = buf.len().div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for part in buf.chunks_mut(chunk) {
            sc.spawn(move || for px in part {
                let light = match s.grey_from.channel() {
                    // one colour of the sensor as it is: behind a strong filter that is where all the light went
                    Some(c) => px[c],
                    None => {
                        // the eye's grey clips as a neutral (a highlight with one colour clipped must not take a tint); behind a real
                        // filter one colour goes far above that, so the panchromatic grey does not
                        let cam = if s.grey_from == GreyFrom::Pan { *px } else { px.map(|v| v.min(src.clip)) };
                        let rgb = [0, 1, 2].map(|r| (m[r][0] * cam[0] + m[r][1] * cam[1] + m[r][2] * cam[2]).max(0.0));
                        let grey = weights[0] * rgb[0] + weights[1] * rgb[1] + weights[2] * rgb[2];
                        match &filtering { Some(f) => f.light(rgb, grey), None => grey }
                    }
                };
                *px = [BASE * 10f32.powf(-density_of(light * to_middle, gamma)); 3];
            });
        }
    });
}

/// Which of the eight colours the photo has at (`x`, `y`), for dragging on it. An error says why there is nothing to drag.
pub fn colours_at(scan: &Scan, s: &Settings, x: f32, y: f32) -> Result<[f32; 8], String> {
    let src = scan.digital.as_ref().ok_or(tr!("dit is geen digitale foto", "this is not a digital photo"))?;
    let r = (scan.w.max(scan.h) / 500).max(2) as isize;
    let (cx, cy) = (x.round() as isize, y.round() as isize);
    let (mut sum, mut n) = ([0f64; 3], 0usize);
    for py in (cy - r).max(0)..(cy + r + 1).min(scan.h as isize) {
        for px in (cx - r).max(0)..(cx + r + 1).min(scan.w as isize) {
            let p = scan.data[py as usize * scan.w + px as usize];
            for c in 0..3 { sum[c] += p[c].min(src.clip) as f64; }
            n += 1;
        }
    }
    if n == 0 { return Err(tr!("dat punt ligt buiten de foto", "that spot is outside the photo").into()); }
    let mean = sum.map(|v| (v / n as f64) as f32);
    let m = to_rec2020(src, white_for(src, s));
    let colours = colours_of([0, 1, 2].map(|i| (m[i][0] * mean[0] + m[i][1] * mean[1] + m[i][2] * mean[2]).max(0.0)));
    if colours.iter().sum::<f32>() < 0.05 { return Err(tr!("daar zit bijna geen kleur: probeer iets dat meer kleur heeft", "there is hardly any colour there: try something with more colour").into()); }
    Ok(colours)
}

/// The white balance of the photo as the camera had it, as temperature (K) and tint.
pub fn as_shot(scan: &Scan) -> Option<(f32, f32)> {
    let src = scan.digital.as_ref()?;
    if !color::has_matrix(&src.color) { return None; }
    let (k, tint) = cct::xy_to_temp_tint(src.as_shot);
    Some((k as f32, tint as f32))
}

/// The white balance that makes the spot at (`x`, `y`) of the photo grey, as temperature (K) and tint. An error says why it cannot be measured.
pub fn measure_white(scan: &Scan, x: f32, y: f32) -> Result<(f32, f32), String> {
    let src = scan.digital.as_ref().ok_or(tr!("dit is geen digitale foto", "this is not a digital photo"))?;
    let r = (scan.w.max(scan.h) / 500).max(2) as isize;
    let (cx, cy) = (x.round() as isize, y.round() as isize);
    let (mut sum, mut n) = ([0f64; 3], 0usize);
    for py in (cy - r).max(0)..(cy + r + 1).min(scan.h as isize) {
        for px in (cx - r).max(0)..(cx + r + 1).min(scan.w as isize) {
            let p = scan.data[py as usize * scan.w + px as usize];
            for c in 0..3 { sum[c] += p[c] as f64; }
            n += 1;
        }
    }
    if n == 0 { return Err(tr!("dat punt ligt buiten de foto", "that spot is outside the photo").into()); }
    let mean = sum.map(|v| (v / n as f64) as f32);
    if (0..3).any(|c| mean[c] >= 0.97 * src.wb[c] * src.clip) { return Err(tr!("dat punt is overbelicht: kies iets grijs dat minder licht is", "that spot is overexposed: pick something grey that is less light").into()); }
    if mean.iter().any(|v| *v < 0.003) { return Err(tr!("dat punt is te donker om te meten: kies iets grijs dat lichter is", "that spot is too dark to measure: pick something grey that is lighter").into()); }
    let m = to_rec2020(src, src.as_shot);
    let rgb = [0, 1, 2].map(|i| (m[i][0] * mean[0] + m[i][1] * mean[1] + m[i][2] * mean[2]) as f64);
    let white = color::neutral_white(&src.color, src.as_shot, rgb).ok_or(tr!("dit bestand zegt niet genoeg over zijn kleuren om te meten", "this file does not say enough about its colours to measure"))?;
    let (k, tint) = cct::xy_to_temp_tint(white);
    Ok(((k as f32).clamp(2000.0, 15000.0), (tint as f32).clamp(-150.0, 150.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan_of(data: Vec<[f32; 3]>, w: usize, h: usize) -> Scan {
        let source = Source { color: ColorData::default(), as_shot: lightcraft_color::D65, wb: [1.0; 3], clip: 1.0, middle: MIDDLE };
        Scan { data, w, h, meta: Default::default(), lens_note: String::new(), gain: None, flat: None, keystone: None, flat_fit: None, digital: Some(Arc::new(source)) }
    }
    fn grey_of(rgb: [f32; 3], s: &Settings) -> f32 {
        let scan = scan_of(vec![rgb], 1, 1);
        let mut buf = scan.data.clone();
        to_negative(&mut buf, scan.digital.as_ref().unwrap(), s);
        // the density: more light, denser
        -buf[0][0].log10()
    }

    #[test]
    fn more_light_is_always_a_denser_negative() {
        for develop in [-100.0, 0.0, 38.0, 100.0] {
            let g = gamma_of(develop);
            let mut last = 0.0;
            for i in 0..400 {
                let d = density_of(10f32.powf(-4.0 + i as f32 * 0.0105), g);
                assert!(d.is_finite() && d >= last, "develop {develop}, step {i}: {d} after {last}");
                last = d;
            }
        }
        assert!((gamma_of(0.0) - 0.47).abs() < 0.001 && (gamma_of(100.0) - 2.0 * gamma_of(0.0)).abs() < 0.001);
    }

    #[test]
    fn middle_grey_prints_at_the_same_value_whatever_the_grade_and_the_rest_of_the_picture() {
        assert!((middle_value() - crate::zones::mid_grey()).abs() < 0.01, "zone V");
        for grade in [0.0f32, 2.0, 4.0] {
            for develop in [-40.0f32, 0.0, 38.0] {
                for bright in [0.2f32, 0.9] {
                    let (w, h) = (240usize, 160usize);
                    // a middle grey picture with a strip of something else along the top
                    let data: Vec<[f32; 3]> = (0..w * h).map(|i| [if i / w < 30 { bright } else if i / w > 150 { 0.01 } else { MIDDLE }; 3]).collect();
                    let scan = scan_of(data, w, h);
                    // (with the slider against what a digital photo gets on Darks, so that only the exposure is looked at)
                    let s = Settings { grade, develop, black_level: 0.0, darks: -DARKS, ..default_settings() };
                    let cut = crate::cutout(&scan, &s).unwrap();
                    let pos = crate::render(&cut, &s, None).unwrap();
                    let v = (pos.px[90 * w + 120][0] >> 8) as i32;
                    let wanted = (middle_value() * 255.0).round() as i32;
                    assert!((v - wanted).abs() <= 4, "grade {grade}, develop {develop}, top {bright}: {v} against {wanted}");
                }
            }
        }
    }

    #[test]
    fn every_camera_prints_its_own_middle_grey_in_zone_v() {
        let cameras = [("X-Pro2", false), ("X-E2", false), ("ILCE-7CR", false), ("NIKON D810", false), ("NIKON Z 7_2", false), ("PENTAX 645Z", false), ("DC-S1R", false), ("DMC-LX3", false), ("Canon EOS 10D", false), ("Canon EOS 500D", false), ("X-Pro2", true), ("A camera that does not exist", false)];
        for (model, dng) in cameras {
            let middle = middle_of(Some(model), dng);
            let (w, h) = (240usize, 160usize);
            let data: Vec<[f32; 3]> = (0..w * h).map(|i| [if i / w < 30 { middle * 4.0 } else if i / w > 150 { middle / 8.0 } else { middle }; 3]).collect();
            let mut scan = scan_of(data, w, h);
            scan.digital = Some(Arc::new(Source { color: ColorData::default(), as_shot: lightcraft_color::D65, wb: [1.0; 3], clip: 1.0, middle }));
            // a grey card as the photo opens: every slider at 0
            let s = default_settings();
            let cut = crate::cutout(&scan, &s).unwrap();
            let pos = crate::render(&cut, &s, None).unwrap();
            let v = (pos.px[90 * w + 120][0] >> 8) as i32;
            assert!((v - 120).abs() <= 5, "{model} (dng: {dng}): the grey card prints at {v}");
        }
    }

    #[test]
    fn a_harder_development_gives_more_contrast() {
        let spread = |develop: f32| {
            let s = Settings { develop, ..default_settings() };
            grey_of([0.3; 3], &s) - grey_of([0.02; 3], &s)
        };
        assert!(spread(38.0) > spread(0.0) + 0.05 && spread(0.0) > spread(-50.0) + 0.05);
    }

    // a few colours as they lie in linear Rec.2020
    const SKIN: [f32; 3] = [0.42, 0.28, 0.20];
    const LEAVES: [f32; 3] = [0.10, 0.17, 0.05];
    const SKY: [f32; 3] = [0.25, 0.38, 0.65];
    const BERRIES: [f32; 3] = [0.21, 0.063, 0.038];

    /// How many stops lighter these settings make a colour.
    fn stops(rgb: [f32; 3], s: &Settings) -> f32 {
        let grey = 0.2627 * rgb[0] + 0.6780 * rgb[1] + 0.0593 * rgb[2];
        Filtering::of(s).map(|f| (f.light(rgb, grey).max(1e-6) / grey).log2()).unwrap_or(0.0)
    }
    fn behind(hue: f32) -> Settings { Settings { filter_hue: hue, filter_strength: 100.0, ..default_settings() } }

    #[test]
    fn a_red_filter_lightens_berries_and_darkens_their_leaves_and_the_sky() {
        let red = behind(0.0);
        assert!(stops(BERRIES, &red) > 0.8, "berries lighter");
        assert!(stops(LEAVES, &red) < -0.5, "leaves darker");
        assert!(stops(SKY, &red) < -1.5, "sky much darker");
        let skin = stops(SKIN, &red);
        assert!(skin > 0.3 && skin < 1.2, "skin lighter, but not blown out: {skin}");
    }

    #[test]
    fn the_other_filters_do_what_the_glass_does() {
        let (yellow, orange, green, blue) = (behind(58.0), behind(30.0), behind(120.0), behind(225.0));
        assert!(stops(SKY, &yellow) < -0.15);
        assert!(stops(SKY, &orange) < stops(SKY, &yellow) - 0.2 && stops(SKY, &behind(0.0)) < stops(SKY, &orange) - 0.5, "yellow, orange, red: each a darker sky");
        assert!(stops(LEAVES, &green) > 0.15 && stops(BERRIES, &green) < -0.4);
        assert!(stops(SKY, &blue) > 0.5 && stops(SKIN, &blue) < -0.3);
    }

    #[test]
    fn grey_stays_grey_behind_every_filter_and_with_every_colour_slider() {
        for hue in [0.0, 17.0, 58.0, 120.0, 200.0, 280.0, 359.0] {
            let s = Settings { mix: [100.0, -100.0, 60.0, -30.0, 90.0, -80.0, 40.0, -20.0], ..behind(hue) };
            assert!(stops([0.2; 3], &s).abs() < 2e-3, "hue {hue}");
        }
    }

    #[test]
    fn half_a_filter_is_halfway_and_no_filter_is_nothing() {
        let grey = 0.2627 * SKY[0] + 0.6780 * SKY[1] + 0.0593 * SKY[2];
        let at = |strength: f32| Filtering::of(&Settings { filter_strength: strength, ..behind(30.0) }).map(|f| f.light(SKY, grey)).unwrap_or(grey);
        assert!((at(50.0) - 0.5 * (at(0.0) + at(100.0))).abs() < 1e-5);
        assert!(Filtering::of(&default_settings()).is_none());
    }

    #[test]
    fn a_colour_slider_moves_its_own_colour_and_leaves_the_others() {
        let slider = |i: usize, v: f32| { let mut s = default_settings(); s.mix[i] = v; s };
        assert!(stops(SKY, &slider(5, -100.0)) < -0.9, "blue down: a dark sky");
        for rgb in [SKIN, LEAVES, BERRIES] { assert!(stops(rgb, &slider(5, -100.0)).abs() < 0.1); }
        assert!(stops(SKIN, &slider(1, 100.0)) > 0.6, "orange up: a lighter face");
        assert!(stops(SKY, &slider(1, 100.0)).abs() < 0.05 && stops(LEAVES, &slider(1, 100.0)).abs() < 0.05);
        assert!(stops(LEAVES, &slider(3, 100.0)) > 0.9, "green up: lighter leaves");
    }

    #[test]
    fn luminance_moves_the_colour_picked_on_the_wheel_and_no_other() {
        let at = |v: f32| Settings { filter_hue: 215.0, filter_light: v, ..default_settings() };
        assert!(stops(SKY, &at(-100.0)) < -1.3 && stops(SKY, &at(100.0)) > 1.3);
        for rgb in [SKIN, LEAVES, BERRIES, [0.2; 3]] { assert!(stops(rgb, &at(-100.0)).abs() < 0.05); }
    }

    #[test]
    fn one_colour_glides_into_the_next() {
        let at = |deg: f32| {
            // a fully coloured pixel of this hue, in Rec.2020
            let k = |n: f32| { let p = (n + deg / 60.0) % 6.0; 0.85 - 0.70 * p.min(4.0 - p).clamp(0.0, 1.0) };
            let lin = [k(5.0), k(3.0), k(1.0)].map(|v: f32| v.powf(2.2));
            let to2020 = [[0.6274f32, 0.3293, 0.0433], [0.0691, 0.9195, 0.0114], [0.0164, 0.0880, 0.8956]];
            colours_of(std::array::from_fn(|r| to2020[r][0] * lin[0] + to2020[r][1] * lin[1] + to2020[r][2] * lin[2]))
        };
        let mut last = at(0.0);
        for step in 1..=720 {
            let now = at(step as f32 * 0.5);
            assert!(now.iter().sum::<f32>() > 0.95, "all of it is some colour at {}", step as f32 * 0.5);
            for i in 0..8 { assert!((now[i] - last[i]).abs() < 0.06, "a jump at {} degrees", step as f32 * 0.5); }
            last = now;
        }
    }

    #[test]
    fn dragging_on_a_colour_moves_that_colour_and_its_neighbour_by_its_share() {
        let mut here = [0.0; 8];
        (here[0], here[1]) = (0.25, 0.75);
        let before = [10.0, 0.0, 5.0, 0.0, 0.0, -40.0, 0.0, 0.0];
        assert_eq!(dragged_mix(before, here, 30.0), [20.0, 30.0, 5.0, 0.0, 0.0, -40.0, 0.0, 0.0]);
        assert_eq!(dragged_mix(before, here, -500.0)[1], -100.0);
        assert_eq!(dragged_mix(before, [0.0; 8], 30.0), before);
    }

    #[test]
    fn a_photo_saved_with_an_old_filter_button_keeps_that_filter() {
        let dir = std::env::temp_dir().join(format!("bwconvert-oud-filter-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(crate::settings_file(&dir), r#"{"versie": 99, "negatieven": {"rood.RAF": {"filter": [100.0, 0.0, -60.0]}, "hand.RAF": {"filter": [6.0, 6.0, 5.5]}}}"#).unwrap();
        let all = crate::load_settings(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        let of = |name: &str| all.iter().find(|(k, _)| k.ends_with(name)).map(|(_, s)| (s.filter_hue, s.filter_strength, s.old_filter)).unwrap();
        assert_eq!(of("rood.RAF"), (0.0, 100.0, [0.0; 3]));
        assert_eq!(of("hand.RAF"), (0.0, 0.0, [0.0; 3]));
    }

    #[test]
    fn one_colour_of_the_sensor_is_only_that_colour() {
        for (from, c) in [(GreyFrom::Red, 0), (GreyFrom::Green, 1), (GreyFrom::Blue, 2)] {
            let s = Settings { grey_from: from, ..default_settings() };
            let mut a = [0.01f32; 3];
            a[c] = 0.3;
            let mut b = [0.6f32; 3];
            b[c] = 0.3;
            assert!((grey_of(a, &s) - grey_of(b, &s)).abs() < 1e-5);
            assert!((grey_of(a, &s) - grey_of([0.3; 3], &s)).abs() < 1e-5);
        }
    }

    #[test]
    fn behind_a_red_filter_the_panchromatic_grey_keeps_what_is_above_a_clipped_neutral() {
        let s = Settings { grey_from: GreyFrom::Pan, ..default_settings() };
        assert!(grey_of([1.9, 0.05, 0.03], &s) > grey_of([1.2, 0.05, 0.03], &s) + 0.02);
    }

    #[test]
    fn a_photo_is_turned_upright() {
        // a b c / d e f
        let t = |o| upright(vec!['a', 'b', 'c', 'd', 'e', 'f'], 3, 2, o);
        assert_eq!(t(Orientation::Normal), (vec!['a', 'b', 'c', 'd', 'e', 'f'], 3, 2));
        assert_eq!(t(Orientation::Rotate90), (vec!['d', 'a', 'e', 'b', 'f', 'c'], 2, 3));
        assert_eq!(t(Orientation::Rotate270), (vec!['c', 'f', 'b', 'e', 'a', 'd'], 2, 3));
        assert_eq!(t(Orientation::Rotate180), (vec!['f', 'e', 'd', 'c', 'b', 'a'], 3, 2));
        assert_eq!(t(Orientation::FlipH), (vec!['c', 'b', 'a', 'f', 'e', 'd'], 3, 2));
        assert_eq!(t(Orientation::FlipV), (vec!['d', 'e', 'f', 'a', 'b', 'c'], 3, 2));
        assert_eq!(t(Orientation::Transpose), (vec!['a', 'd', 'b', 'e', 'c', 'f'], 2, 3));
        assert_eq!(t(Orientation::Transverse), (vec!['f', 'c', 'e', 'b', 'd', 'a'], 2, 3));
    }

    #[test]
    fn every_known_camera_has_colours_that_hold_together() {
        for (model, ..) in MATRICES {
            let color = ColorData { illuminant: [17, 21], color_matrix: matrices_of(model).unwrap().map(Some), ..ColorData::default() };
            for kelvin in [2850.0, 5500.0, 7500.0] {
                let white = cct::temp_tint_to_xy(kelvin, 0.0);
                // under any ordinary light a grey gives the green pixels the most
                let n = color::camera_neutral(&color, white);
                assert!(n[1] > 0.999 && n[0] > 0.1 && n[2] > 0.1, "{model} at {kelvin} K: {n:?}");
                // and the grey as the camera sees it leads back to the light it was under
                let back = cct::xy_to_temp_tint(color::neutral_to_xy(&color, n)).0;
                assert!((back / kelvin - 1.0).abs() < 0.03, "{model}: {kelvin} K comes back as {back}");
            }
        }
        assert!(matrices_of("A camera that does not exist").is_none());
    }

    #[test]
    fn measuring_white_refuses_what_is_clipped_or_black() {
        let scan = scan_of(vec![[1.0; 3]; 400], 20, 20);
        assert!(measure_white(&scan, 10.0, 10.0).is_err());
        let scan = scan_of(vec![[0.0005; 3]; 400], 20, 20);
        assert!(measure_white(&scan, 10.0, 10.0).is_err());
    }
}

/// What a photo says about itself: with what and when it was taken, as far as the raw says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shot {
    pub camera: String,
    pub lens: String,
    /// Year, month, day.
    pub date: Option<(u16, u8, u8)>,
    /// Hour and minute, by the camera's clock.
    pub time: Option<(u8, u8)>,
    /// Seconds.
    pub exposure: Option<f64>,
    pub f_number: Option<f64>,
    pub iso: Option<u32>,
    /// Millimetres.
    pub focal: Option<f64>,
}

/// The camera as one would say it: the maker once, and Sony's type numbers as the name on the box.
fn camera_name(make: Option<&str>, model: Option<&str>) -> String {
    let tidy = |v: Option<&str>| v.unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    let (make, mut model) = (tidy(make), tidy(model));
    let both = format!("{make} {model}").to_lowercase();
    let brands = [("pentax", "Pentax"), ("sony", "Sony"), ("nikon", "Nikon"), ("canon", "Canon"), ("fuji", "Fujifilm"), ("panasonic", "Panasonic"), ("leica", "Leica"), ("olympus", "Olympus"), ("hasselblad", "Hasselblad"), ("epson", "Epson"), ("sigma", "Sigma"), ("ricoh", "Ricoh")];
    let brand = brands.iter().find(|(key, _)| both.contains(key)).map(|(_, name)| name.to_string()).unwrap_or(make);
    if model.is_empty() { return brand; }
    if !brand.is_empty() && model.to_lowercase().starts_with(&format!("{} ", brand.to_lowercase())) { model = model[brand.len() + 1..].to_string(); }
    if brand == "Sony" {
        if let Some(rest) = model.strip_prefix("ILCE-").filter(|r| r.starts_with(|c: char| c.is_ascii_digit())) {
            let plain = rest.strip_suffix('A').filter(|r| r.ends_with(|c: char| c.is_ascii_digit())).unwrap_or(rest);
            let mark = plain.rsplit_once('M').and_then(|(base, n)| { let roman = match n { "2" => "II", "3" => "III", "4" => "IV", "5" => "V", "6" => "VI", "7" => "VII", _ => return None }; Some(format!("A{base} {roman}")) });
            model = mark.unwrap_or_else(|| format!("A{rest}"));
        }
    }
    if brand.is_empty() { model } else { format!("{brand} {model}") }
}

impl Shot {
    fn from_metadata(m: &lightcraft_meta::Metadata) -> Shot {
        let lens = m.lens_model.as_deref().unwrap_or("").trim();
        let number = |v: Option<f64>, least: f64| v.filter(|v| v.is_finite() && *v > least);
        let taken = m.capture_time.as_ref().filter(|t| t.year >= 1990 && (1..=12).contains(&t.month) && (1..=31).contains(&t.day));
        Shot {
            camera: camera_name(m.make.as_deref(), m.model.as_deref()),
            // a lens without contacts is written down as dashes, or not at all
            lens: if lens.chars().any(|c| c.is_alphanumeric()) && !lens.starts_with("0.0 mm") { lens.to_string() } else { String::new() },
            date: taken.map(|t| (t.year, t.month, t.day)),
            time: taken.map(|t| (t.hour, t.minute)),
            exposure: number(m.exposure_time, 0.0),
            f_number: number(m.f_number, 0.5),
            iso: m.iso.filter(|v| *v > 0),
            focal: number(m.focal_length, 0.5),
        }
    }

    /// `8 maart 2026, 10:42`, or nothing when the photo has no date.
    pub fn when(&self) -> String {
        match (self.date, self.time) {
            (Some(d), Some((h, m))) => format!("{}, {h:02}:{m:02}", date_text(d)),
            (Some(d), None) => date_text(d),
            _ => String::new(),
        }
    }

    /// `75 mm  ·  f/5,6  ·  1/250 s  ·  ISO 100`, as far as it is known.
    pub fn how(&self) -> String {
        let short = |v: f64| { let t = format!("{v:.1}"); crate::decimals(t.strip_suffix(".0").map(str::to_string).unwrap_or(t)) };
        let mut parts = Vec::new();
        if let Some(f) = self.focal { parts.push(format!("{} mm", short(f))); }
        if let Some(f) = self.f_number { parts.push(format!("f/{}", short(f))); }
        if let Some(t) = self.exposure { parts.push(if t < 0.4 { format!("1/{:.0} s", 1.0 / t) } else { format!("{} s", short(t)) }); }
        if let Some(i) = self.iso { parts.push(format!("ISO {i}")); }
        parts.join("  ·  ")
    }
}

/// What a raw says about how it was taken. Most say it in their first megabyte; the others are read whole.
pub fn shot_of(path: &Path) -> Shot {
    use std::io::Read;
    let mut bytes = Vec::new();
    let mut found = Shot::default();
    for limit in [1u64 << 20, u64::MAX] {
        bytes.clear();
        if std::fs::File::open(path).and_then(|f| f.take(limit).read_to_end(&mut bytes)).is_err() { break; }
        if let Ok(info) = lightcraft_raw::probe_info(&bytes) {
            found = Shot::from_metadata(&info.metadata);
            if !found.camera.is_empty() && found.date.is_some() { break; }
        }
        if (bytes.len() as u64) < limit { break; }
    }
    if !found.complete() {
        exiv2::read(path, |tag| found.fill(tag));
    }
    found
}

/// Where the lens can be written, the most telling first: the standard tag, then each maker's own notes.
const LENS_TAGS: &[&str] = &[
    "Exif.Photo.LensModel", "Exif.Canon.LensModel", "Exif.Panasonic.LensType", "Exif.Pentax.LensType",
    "Exif.NikonLd4.LensIDNumber", "Exif.NikonLd3.LensIDNumber", "Exif.NikonLd2.LensIDNumber", "Exif.NikonLd1.LensIDNumber", "Exif.Nikon3.Lens",
    "Exif.OlympusEq.LensType", "Exif.CanonCs.LensType", "Exif.CanonCs.Lens",
];

/// A lens as Exiv2 says it, or nothing where that is one of its ways of saying it does not know.
fn lens_name(said: &str) -> Option<String> {
    let v = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let low = v.to_lowercase();
    if !v.chars().any(|c| c.is_alphabetic()) || ["n/a", "no-lens", "none"].contains(&low.as_str()) || low.starts_with("manual lens") || low.starts_with("unknown") || low.starts_with("0.0 mm") || (v.starts_with('(') && v.ends_with(')')) {
        return None;
    }
    // only the focal lengths, from an old Canon: "18.0 - 50.0 mm"
    if let Some(range) = v.strip_suffix(" mm").and_then(|r| r.split_once(" - ")) {
        if let (Ok(a), Ok(b)) = (range.0.parse::<f64>(), range.1.parse::<f64>()) {
            return (a > 0.0).then(|| if a == b { format!("{a} mm") } else { format!("{a}-{b} mm") });
        }
    }
    Some(v)
}

/// The first number in a tag: `1/160`, `28/10`, `800`, `21.0 mm`.
fn number_in(said: &str) -> Option<f64> {
    let word = said.split_whitespace().next()?;
    let v = match word.split_once('/') {
        Some((a, b)) => a.parse::<f64>().ok()? / b.parse::<f64>().ok()?,
        None => word.parse().ok()?,
    };
    v.is_finite().then_some(v)
}

/// `2025:06:08 18:41:08` as date and time.
fn taken_at(said: &str) -> Option<((u16, u8, u8), (u8, u8))> {
    let n: Vec<u16> = said.split(|c: char| !c.is_ascii_digit()).filter(|w| !w.is_empty()).map_while(|w| w.parse().ok()).collect();
    let [y, mo, d, h, mi, ..] = n[..] else { return None };
    (y >= 1990 && (1..=12).contains(&mo) && (1..=31).contains(&d) && h < 24 && mi < 60).then_some(((y, mo as u8, d as u8), (h as u8, mi as u8)))
}

impl Shot {
    fn complete(&self) -> bool {
        !self.camera.is_empty() && !self.lens.is_empty() && self.date.is_some() && self.exposure.is_some() && self.f_number.is_some() && self.iso.is_some() && self.focal.is_some()
    }

    /// Adds what is not known yet from the tags of the file: `tag(name, true)` is a tag as Exiv2 prints it, `tag(name, false)` as it is stored.
    fn fill(&mut self, tag: &dyn Fn(&str, bool) -> Option<String>) {
        let first = |names: &[&str], printed: bool, least: f64| names.iter().filter_map(|n| number_in(&tag(n, printed)?)).find(|v| *v > least);
        if self.camera.is_empty() { self.camera = camera_name(tag("Exif.Image.Make", false).as_deref(), tag("Exif.Image.Model", false).as_deref()); }
        if self.lens.is_empty() { self.lens = LENS_TAGS.iter().find_map(|n| lens_name(&tag(n, true)?)).unwrap_or_default(); }
        if self.date.is_none() {
            if let Some((d, t)) = ["Exif.Photo.DateTimeOriginal", "Exif.Image.DateTimeOriginal"].iter().find_map(|n| taken_at(&tag(n, false)?)) { (self.date, self.time) = (Some(d), Some(t)); }
        }
        self.exposure = self.exposure.or_else(|| first(&["Exif.Photo.ExposureTime"], false, 0.0));
        self.f_number = self.f_number.or_else(|| first(&["Exif.Photo.FNumber"], false, 0.5));
        self.iso = self.iso.or_else(|| first(&["Exif.Photo.ISOSpeedRatings", "Exif.PanasonicRaw.ISOSpeed"], false, 0.0).or_else(|| first(&["Exif.CanonSi.ISOSpeed"], true, 0.0)).map(|v| v.round() as u32));
        self.focal = self.focal.or_else(|| first(&["Exif.Photo.FocalLength"], false, 0.5).or_else(|| first(&["Exif.Canon.FocalLength"], true, 0.5)));
    }
}

/// Exiv2, where the computer has it (through gexiv2, looked for the first time it is needed). It knows the makers' own notes: the lens of
/// a Pentax or a Nikon, the exposure of a Panasonic or of an old Canon. Without it a photo says what LightCraft can read, and no more.
#[cfg(target_os = "linux")]
mod exiv2 {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::{Mutex, OnceLock};

    unsafe extern "C" {
        fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    type New = unsafe extern "C" fn() -> *mut c_void;
    type Open = unsafe extern "C" fn(*mut c_void, *const c_char, *mut *mut c_void) -> c_int;
    type Get = unsafe extern "C" fn(*mut c_void, *const c_char, *mut *mut c_void) -> *mut c_char;
    type Free = unsafe extern "C" fn(*mut c_void);

    struct Library { new: New, open: Open, stored: Get, printed: Get, unref: Free, free: Free, free_error: Free }

    fn library() -> Option<&'static Library> {
        static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
        LIBRARY.get_or_init(|| {
            // SAFETY: the library stays loaded for as long as the program runs, and the types are those of gexiv2's and GLib's headers.
            unsafe {
                let handle = dlopen(c"libgexiv2.so.2".as_ptr(), 2);
                if handle.is_null() { return None; }
                let find = |name: &CStr| { let p = dlsym(handle, name.as_ptr()); (!p.is_null()).then_some(p) };
                let start = std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> c_int>(find(c"gexiv2_initialize")?);
                let log_level = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(c_int)>(find(c"gexiv2_log_set_level")?);
                let library = Library {
                    new: std::mem::transmute::<*mut c_void, New>(find(c"gexiv2_metadata_new")?),
                    open: std::mem::transmute::<*mut c_void, Open>(find(c"gexiv2_metadata_open_path")?),
                    stored: std::mem::transmute::<*mut c_void, Get>(find(c"gexiv2_metadata_try_get_tag_string")?),
                    printed: std::mem::transmute::<*mut c_void, Get>(find(c"gexiv2_metadata_try_get_tag_interpreted_string")?),
                    unref: std::mem::transmute::<*mut c_void, Free>(find(c"g_object_unref")?),
                    free: std::mem::transmute::<*mut c_void, Free>(find(c"g_free")?),
                    free_error: std::mem::transmute::<*mut c_void, Free>(find(c"g_error_free")?),
                };
                if start() == 0 { return None; }
                // no remarks about the files in the terminal
                log_level(4);
                Some(library)
            }
        }).as_ref()
    }

    /// Opens `path` and hands `use_tags` a way to ask for its tags. Nothing happens without Exiv2, or with a file it cannot read.
    pub fn read(path: &Path, use_tags: impl FnOnce(&dyn Fn(&str, bool) -> Option<String>)) {
        // Exiv2 is not made for two files at once
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let Some(lib) = library() else { return };
        let Ok(name) = CString::new(path.as_os_str().as_bytes()) else { return };
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the object is used only between `new` and `unref`, and every string and error that comes back is freed once.
        unsafe {
            let file = (lib.new)();
            if file.is_null() { return; }
            let mut error = std::ptr::null_mut();
            if (lib.open)(file, name.as_ptr(), &mut error) != 0 {
                use_tags(&|tag, printed| {
                    let tag = CString::new(tag).ok()?;
                    let mut error = std::ptr::null_mut();
                    let value = (if printed { lib.printed } else { lib.stored })(file, tag.as_ptr(), &mut error);
                    if !error.is_null() { (lib.free_error)(error); }
                    if value.is_null() { return None; }
                    let text = CStr::from_ptr(value).to_string_lossy().into_owned();
                    (lib.free)(value.cast());
                    Some(text)
                });
            }
            if !error.is_null() { (lib.free_error)(error); }
            (lib.unref)(file);
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod exiv2 {
    pub fn read(_: &std::path::Path, _: impl FnOnce(&dyn Fn(&str, bool) -> Option<String>)) {}
}

fn month_name(month: u8) -> &'static str {
    match month {
        1 => tr!("januari", "January"), 2 => tr!("februari", "February"), 3 => tr!("maart", "March"), 4 => tr!("april", "April"),
        5 => tr!("mei", "May"), 6 => tr!("juni", "June"), 7 => tr!("juli", "July"), 8 => tr!("augustus", "August"),
        9 => tr!("september", "September"), 10 => tr!("oktober", "October"), 11 => tr!("november", "November"), _ => tr!("december", "December"),
    }
}

fn date_text((year, month, day): (u16, u8, u8)) -> String { format!("{day} {} {year}", month_name(month)) }

/// From the first day to the last, without saying a month or a year twice.
fn date_range(a: (u16, u8, u8), b: (u16, u8, u8)) -> String {
    if a == b { date_text(a) }
    else if (a.0, a.1) == (b.0, b.1) { format!("{} – {}", a.2, date_text(b)) }
    else if a.0 == b.0 { format!("{} {} – {}", a.2, month_name(a.1), date_text(b)) }
    else { format!("{} – {}", date_text(a), date_text(b)) }
}

/// What the photos of a folder say together: the cameras and lenses in it (the most used first) and from when to when.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shots {
    pub camera: String,
    pub lens: String,
    pub date: String,
}

pub fn together<'a>(shots: impl IntoIterator<Item = &'a Shot>) -> Shots {
    let (mut cameras, mut lenses): (Vec<(&str, usize)>, Vec<(&str, usize)>) = (Vec::new(), Vec::new());
    let mut span: Option<((u16, u8, u8), (u16, u8, u8))> = None;
    let count = |list: &mut Vec<(&'a str, usize)>, name: &'a str| {
        if name.is_empty() { return; }
        match list.iter_mut().find(|(n, _)| *n == name) { Some((_, k)) => *k += 1, None => list.push((name, 1)) }
    };
    for s in shots {
        count(&mut cameras, &s.camera);
        count(&mut lenses, &s.lens);
        if let Some(d) = s.date { span = Some(span.map_or((d, d), |(a, b)| (a.min(d), b.max(d)))); }
    }
    let say = |mut list: Vec<(&str, usize)>| {
        list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let names: Vec<&str> = list.iter().map(|(n, _)| *n).collect();
        if names.len() <= 3 { names.join(", ") } else { trf!("{} en nog {}", "{} and {} more", names[..2].join(", "), names.len() - 2) }
    };
    Shots { camera: say(cameras), lens: say(lenses), date: span.map(|(a, b)| date_range(a, b)).unwrap_or_default() }
}

#[cfg(test)]
mod shot_tests {
    use super::*;

    #[test]
    fn a_camera_is_called_what_one_would_call_it() {
        for (make, model, name) in [("SONY", "ILCE-7CR", "Sony A7CR"), ("SONY", "ILCE-7RM4", "Sony A7R IV"), ("SONY", "ILCE-7RM4A", "Sony A7R IV"), ("SONY", "ILCE-7M3", "Sony A7 III"), ("SONY", "ILCE-6400", "Sony A6400"),
            ("NIKON CORPORATION", "NIKON D810", "Nikon D810"), ("Canon", "Canon EOS 10D", "Canon EOS 10D"), ("FUJIFILM", "X-Pro2", "Fujifilm X-Pro2"), ("RICOH IMAGING COMPANY, LTD.", "PENTAX 645Z", "Pentax 645Z"),
            ("Panasonic", "DC-S1R", "Panasonic DC-S1R"), ("Leica Camera AG", "LEICA M10", "Leica M10"), ("", "", "")] {
            assert_eq!(camera_name(Some(make), Some(model)), name);
        }
        assert_eq!(camera_name(None, None), "");
    }

    #[test]
    fn only_what_the_photo_says_is_said() {
        let full = Shot { date: Some((2026, 3, 8)), time: Some((10, 4)), exposure: Some(0.004), f_number: Some(5.6), iso: Some(100), focal: Some(75.0), ..Shot::default() };
        assert_eq!(full.when(), "8 maart 2026, 10:04");
        assert_eq!(full.how(), "75 mm  ·  f/5,6  ·  1/250 s  ·  ISO 100");
        assert_eq!(Shot { exposure: Some(2.5), f_number: Some(8.0), ..Shot::default() }.how(), "f/8  ·  2,5 s");
        assert_eq!((Shot::default().when(), Shot::default().how()), (String::new(), String::new()));
    }

    #[test]
    fn a_lens_without_contacts_has_no_name() {
        let m = |lens: &str| lightcraft_meta::Metadata { lens_model: Some(lens.into()), f_number: Some(0.0), focal_length: Some(0.0), ..Default::default() };
        assert_eq!(Shot::from_metadata(&m("----")), Shot::default());
        assert_eq!(Shot::from_metadata(&m("FE 90mm F2.8 Macro G OSS")).lens, "FE 90mm F2.8 Macro G OSS");
    }

    #[test]
    fn exiv2_fills_in_only_what_was_not_known() {
        let tags = |name: &str, printed: bool| -> Option<String> {
            Some(match (name, printed) {
                ("Exif.Panasonic.LensType", true) => "105mm F2.8 DG DN MACRO | Art 020      ",
                ("Exif.Photo.FNumber", false) => "28/10",
                ("Exif.Photo.ExposureTime", false) => "1/80",
                ("Exif.PanasonicRaw.ISOSpeed", false) => "640",
                ("Exif.Photo.FocalLength", false) => "1050/10",
                ("Exif.Photo.DateTimeOriginal", false) => "2025:06:08 18:41:08",
                _ => return None,
            }.to_string())
        };
        let mut shot = Shot { camera: "Panasonic DC-S1R".into(), exposure: Some(0.01), ..Shot::default() };
        shot.fill(&tags);
        assert_eq!(shot, Shot { camera: "Panasonic DC-S1R".into(), lens: "105mm F2.8 DG DN MACRO | Art 020".into(), date: Some((2025, 6, 8)), time: Some((18, 41)), exposure: Some(0.01), f_number: Some(2.8), iso: Some(640), focal: Some(105.0) });
    }

    #[test]
    fn what_exiv2_does_not_know_is_not_a_lens() {
        for no in ["", "n/a", "(0)", "NO-LENS", "Manual lens", "Manual Lens No CPU", "Unknown (61 182)", "61 182", "0.0 mm"] { assert_eq!(lens_name(no), None, "{no}"); }
        assert_eq!(lens_name("18.0 - 50.0 mm").as_deref(), Some("18-50 mm"));
        assert_eq!(lens_name("smc PENTAX-FA 645 Macro 120mm F4").as_deref(), Some("smc PENTAX-FA 645 Macro 120mm F4"));
        assert_eq!(number_in("21.0 mm"), Some(21.0));
        assert_eq!(number_in("1/0"), None);
        assert_eq!(taken_at("0000:00:00 00:00:00"), None);
    }

    #[test]
    fn a_folder_runs_from_its_first_day_to_its_last() {
        let at = |camera: &str, lens: &str, date| Shot { camera: camera.into(), lens: lens.into(), date: Some(date), ..Shot::default() };
        let t = together(&[at("Sony A7CR", "75mm", (2026, 5, 30)), at("Nikon D810", "", (2026, 3, 8)), at("Sony A7CR", "75mm", (2026, 4, 4))]);
        assert_eq!(t, Shots { camera: "Sony A7CR, Nikon D810".into(), lens: "75mm".into(), date: "8 maart – 30 mei 2026".into() });
        assert_eq!(date_range((2026, 3, 8), (2026, 3, 8)), "8 maart 2026");
        assert_eq!(date_range((2026, 3, 8), (2026, 3, 14)), "8 – 14 maart 2026");
        assert_eq!(date_range((2006, 11, 17), (2026, 5, 30)), "17 november 2006 – 30 mei 2026");
        let many: Vec<Shot> = ["A", "B", "C", "D", "D"].iter().map(|c| at(c, "", (2026, 1, 1))).collect();
        assert_eq!(together(&many).camera, "D, A en nog 2");
        assert_eq!(together(&Vec::<Shot>::new()), Shots::default());
    }
}
