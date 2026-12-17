//! Flat field ("lichtveld"): corrects the unevenness of the light a negative is scanned with.
//!
//! The light of a light box is never perfectly even, and the scanning lens lets a little less light through at the edge of the frame than in
//! the middle (vignetting). Both show as a brightness that slowly changes over the picture, which a black and white conversion turns into a
//! tone gradient that is not in the negative (most visible in an even sky). The cure is a recording of the light alone: the film holder
//! without film, shot with the same camera, lens, aperture and light as the negatives. From it a map of gains is made (how much every place
//! must be made brighter or darker to be as bright as the average of the lit area), and every scan is multiplied with it, in linear light,
//! before it is converted.
//!
//! Written for negconvert from that principle only; no code of any other program is used.
//!
//! * [`make_from`] / [`make_from_file`] turn one recording into a [`LightField`] and measure the falloff of the light ([`Measure`]).
//! * A field is kept under a name in `~/.config/negconvert/lichtveld/` ([`save`], [`load`], [`names`], [`delete`]), so a new recording
//!   (another light, another lens, another day) can be made into a new field at any time.
//! * A film chooses one by name ([`crate::Settings::flat`]); the scan is multiplied with it when the picture is cut out.
//!
//! Only the lit part of the recording counts (the opening of the holder; the holder itself is dark): the gain outside of it is the nearest lit
//! value, so it stays smooth and finite. Fine detail in the recording (dust on the sensor, the grain of the diffuser) is smoothed away: the
//! gain follows only the slow change of the light, so it never paints a speck of dust of one day onto the negatives of another.
use crate::decimals;
use lightcraft_geom::Homography;
use lightcraft_meta::Metadata;
use std::path::{Path, PathBuf};

/// The long side of the grid of gains: the falloff is slow, so a coarse grid holds it (and is cheap to keep and to apply).
pub const GRID_EDGE: usize = 256;
/// How far the recording is smoothed (the radius of the blur), in per cent of its long side.
pub const SMOOTH_DEFAULT: f32 = 1.5;
/// A cell is lit when it is brighter than this fraction of the 90th percentile of the brightness: the holder is far darker than the light.
const LIT_FRACTION: f32 = 0.2;
const LIT_PERCENTILE: f32 = 90.0;
/// Below this share of lit cells the recording is taken as dark all over and the whole frame is used.
const MIN_LIT_SHARE: f32 = 0.02;
/// Below this blurred lit weight a cell is too far from the lit area and takes the value of its nearest lit neighbour.
const MIN_WEIGHT: f32 = 0.05;
/// A gain is kept between these, so a nearly black cell can't blow up the picture.
const GAIN_MIN: f32 = 0.25;
const GAIN_MAX: f32 = 4.0;
/// A pixel at or over this level (white = 1) in some channel is clipped.
const CLIP_LEVEL: f32 = 0.98;
const MAGIC: &[u8] = b"NCLV1\n";

fn threads() -> usize { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) }
fn mean3(p: [f32; 3]) -> f32 { (p[0] + p[1] + p[2]) / 3.0 }
fn stops(ratio: f32) -> f32 { if ratio > 1e-9 { ratio.log2() } else { f32::NEG_INFINITY } }

/// What the recording says about the light (all measured inside the lit window, relative to its middle unless said otherwise).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Measure {
    /// The lit window as shares of the frame: left, top, right, bottom; and the share of the frame that is lit.
    pub window: [f32; 4],
    pub lit_share: f32,
    /// The level of the light per colour (the median over the window, linear, white = 1).
    pub level: [f32; 3],
    /// How many stops the brightest 0.01 % of the window is below clipping (the headroom of the exposure), and the share of pixels clipped.
    pub headroom: f32,
    pub clipped: f32,
    /// Brightness of the four corners (top left, top right, bottom left, bottom right) and the four edge middles (top, right, bottom,
    /// left) of the window against its middle, in stops (negative = darker).
    pub corners: [f32; 4],
    pub edges: [f32; 4],
    /// The darkest and the lightest place of the window against its median, in stops.
    pub lowest: f32,
    pub highest: f32,
    /// Left half against right half and top half against bottom half, in per cent.
    pub tilt_lr: f32,
    pub tilt_tb: f32,
    /// The largest deviation of red / green and blue / green over the window, in per cent (colour of the light changing over the frame).
    pub colour: [f32; 2],
    /// Brightness of five rings from the middle to the corners of the window (0 = the middle) against the middle, in stops.
    pub radial: [f32; 5],
    /// What the smoothing leaves: the fine unevenness (dust, the grain of the diffuser, noise) as a root-mean-square, in per cent.
    pub fine: f32,
    /// The 1st and 99th percentile of the brightness over the window against its median, in per cent: before and after the correction.
    pub before: [f32; 2],
    pub after: [f32; 2],
    /// The recording was dark all over (no lit window was found: the whole frame was used).
    pub dark: bool,
    /// What the edges of the window (the film holder's opening, straight in reality) say about the lens and the camera's position; None when
    /// the window has no clear edge on all four sides (the light fills the frame).
    pub geometry: Option<Geometry>,
}

/// What the four edges of the lit window show: the opening of a film holder is straight, so a bow in its edges is the distortion of the
/// lens, and a slope is the camera not standing square to the holder.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Geometry {
    /// How far each edge (top, right, bottom, left) bows outwards from a straight line, in per cent of its length: plus = outwards (barrel
    /// distortion), minus = inwards (pincushion).
    pub bow: [f32; 4],
    /// How much each edge (top, right, bottom, left) is turned clockwise against the sensor, in degrees.
    pub angle: [f32; 4],
}

impl Geometry {
    /// The mean bow of the four edges, in per cent of their length.
    pub fn distortion(&self) -> f32 { self.bow.iter().sum::<f32>() / 4.0 }
    /// How far the window is turned against the sensor (clockwise, degrees).
    pub fn rotation(&self) -> f32 { self.angle.iter().sum::<f32>() / 4.0 }
    /// How much the top and bottom edges (and the left and right ones) are out of parallel: the camera is not square to the holder.
    pub fn convergence(&self) -> [f32; 2] { [(self.angle[0] - self.angle[2]).abs(), (self.angle[1] - self.angle[3]).abs()] }

    /// The perspective that makes the four edges of the window parallel in pairs again (the keystone of a camera that does not stand square to
    /// the holder), as a map from the picture as the camera saw it to the corrected one, in the coordinates a [`lightcraft_pipeline::optics::Warp`]
    /// uses (centred on the picture, in units of half its long side). `window` is the lit window as shares of the frame (left, top, right,
    /// bottom) and `aspect` the width over the height of the frame. None when the edges are parallel to within [`Geometry::CONVERGENCE_FIX`].
    ///
    /// The map is `p -> p / (1 + a u + b v)` about the middle of the window (`u`, `v` the coordinates from there): it keeps the middle of the
    /// window where it is and the scale there, and does not turn anything. A line `v = m u + k` gets the slope `m - k a`, so the top and bottom edges
    /// (k = -Hn/2 and +Hn/2, Hn the height of the window) get the same slope when `a = (m_bottom - m_top) / Hn`, and likewise `b` for left and right.
    /// The turn of the window as a whole is left to the frame finder, which straightens every frame by itself.
    pub fn keystone(&self, window: [f32; 4], aspect: f32) -> Option<Homography> {
        let c = self.convergence();
        if !(c[0].max(c[1]) >= Self::CONVERGENCE_FIX) || !(aspect.is_finite() && aspect > 0.0) { return None; }
        // everything in units of half the long side of the frame; the frame is `aspect` wide and 1 high, or the other way round
        let (fw, fh) = if aspect >= 1.0 { (2.0, 2.0 / aspect as f64) } else { (2.0 * aspect as f64, 2.0) };
        let (l, t, r, b) = (window[0] as f64 * fw, window[1] as f64 * fh, window[2] as f64 * fw, window[3] as f64 * fh);
        let (wn, hn) = (r - l, b - t);
        if !(wn > 0.05 && hn > 0.05) { return None; }
        let (cu, cv) = ((l + r) / 2.0 - fw / 2.0, (t + b) / 2.0 - fh / 2.0);
        let slope = |deg: f32| (deg as f64).to_radians().tan();
        // clockwise angle of a horizontal edge: tan = dv/du; of a vertical edge: tan = -du/dv
        let a = (slope(self.angle[2]) - slope(self.angle[0])) / hn;
        let k = (-slope(self.angle[1]) + slope(self.angle[3])) / wn;
        let to_window = Homography([1.0, 0.0, -cu, 0.0, 1.0, -cv, 0.0, 0.0, 1.0]);
        let back = Homography([1.0, 0.0, cu, 0.0, 1.0, cv, 0.0, 0.0, 1.0]);
        let tilt = Homography([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, a, k, 1.0]);
        Some(back.mul(&tilt).mul(&to_window))
    }

    /// Below this a trapezium is not corrected: the edges differ by less than about three pixels over the width of a 60 megapixel scan.
    pub const CONVERGENCE_FIX: f32 = 0.05;

    /// Below this a turn is not worth the trouble: over the width of a frame it is less than a pixel in ten thousand.
    pub const TURN_OK: f32 = 0.05;
    /// Below this the edges of the window are parallel enough that a trapezium is not seen (0.2 degree is 0.35 % of the width).
    pub const CONVERGENCE_OK: f32 = 0.2;

    /// How far the horizontal edges (top and bottom, on average) and the vertical ones (left and right) are from a right angle, in degrees:
    /// plus when the vertical edges are turned further clockwise than the horizontal ones. A camera that is tilted does not do this (a tilt makes a
    /// trapezium, not a parallelogram); the opening of the holder not being square does.
    pub fn skew(&self) -> f32 { (self.angle[0] + self.angle[2]) / 2.0 - (self.angle[1] + self.angle[3]) / 2.0 }

    /// What the measured position says, in words, and what it does not say: the window is the holder's opening, not the film, and it is not
    /// necessarily a true rectangle. The image of a scene turns the other way than the camera does, so a window that is turned clockwise in the
    /// picture asks for the camera to be turned clockwise (seen from behind it) by that much, if the camera is to stand square to the holder.
    pub fn advice(&self) -> String {
        let (turn, c) = (self.rotation(), self.convergence());
        let mut t = String::new();
        if turn.abs() < Self::TURN_OK {
            t += tr!("  het venster staat recht in beeld (minder dan 0,05° gedraaid)\n", "  the window stands straight in the picture (less than 0.05° turned)\n");
        } else {
            let way = if turn > 0.0 { tr!("kloksgewijs", "clockwise") } else { tr!("tegen de klok in", "anticlockwise") };
            t += &trf!("  wil je de camera recht op de houder zetten, draai hem dan {:.2}° {} (gezien van achteren); het hoeft niet: de film ligt in de houder nooit precies recht en BWConvert zet het kader van elk beeld zelf recht, dat kost niets\n",
                "  to put the camera square to the holder turn it {:.2}° {} (seen from behind it); you need not: the film never lies exactly straight in the holder and BWConvert straightens the frame of every picture itself, at no cost\n", turn.abs(), way);
        }
        let worst = c[0].max(c[1]);
        if worst < Self::CONVERGENCE_OK {
            t += &trf!("  de randen lopen parallel genoeg ({:.2}° scheef)\n", "  the edges are parallel enough ({:.2}° out)\n", worst);
        } else {
            t += &trf!("  de randen lopen {:.2}° uit elkaar (een trapezium: over de breedte wijken ze {:.2} % af); dat is de camera die niet haaks op de houder staat, of de opening van de houder zelf die niet exact rechthoekig is: controleer het met `bwconvert lichtveld controleer NAAM SCAN` (in het venster staat het onder de keuze van het lichtveld): convergeert de rand van het filmbeeld net zo, kantel dan de camera of zet het trapezium recht met --trapezium; zo niet, dan is het de houder en laat je het zo\n",
                "  the edges are {:.2}° out of parallel (a trapezium: over the width they drift {:.2} %); that is the camera not square to the holder, or the holder's opening itself not being an exact rectangle: check it with `bwconvert lichtveld controleer NAME SCAN` (in the window it is under the light field choice): if the edge of the film frame converges the same way, tilt the camera or straighten the trapezium with --trapezium; if not it is the holder and you leave it\n", worst, worst.to_radians().tan() * 100.0);
        }
        if self.skew().abs() >= Self::TURN_OK {
            t += &trf!("  de horizontale en de verticale randen staan {:.2}° uit het haakse; dat doet een kantelende camera niet, het is de opening van de houder; BWConvert laat het zo\n",
                "  the horizontal and the vertical edges are {:.2}° off a right angle; a tilted camera does not do that, the holder's opening does; BWConvert leaves it\n", self.skew().abs());
        }
        t
    }
}

impl Measure {
    /// How far the light falls off at the worst place, in stops (the larger of the darkest and the lightest deviation).
    pub fn worst(&self) -> f32 { (-self.lowest).max(self.highest) }

    /// A one-word verdict on the falloff, for a title line.
    pub fn verdict(&self) -> &'static str {
        match self.worst() {
            w if w < 0.05 => tr!("vrijwel vlak", "practically even"),
            w if w < 0.2 => tr!("klein", "small"),
            w if w < 0.5 => tr!("merkbaar", "noticeable"),
            _ => tr!("sterk", "strong"),
        }
    }

    /// The measurement as text, a few lines, in the language of now.
    pub fn report(&self) -> String {
        let st = |v: f32| format!("{v:+.2}");
        let pc = |v: f32| format!("{v:+.1}");
        let mut t = String::new();
        if self.dark { t += tr!("Let op: de opname is overal donker; er is geen verlicht venster gevonden, het hele beeld is gebruikt.\n", "Note: the recording is dark all over; no lit window was found, the whole frame was used.\n"); }
        t += &trf!("Verlicht venster: {:.0} % x {:.0} % van het beeld ({:.0} % van de pixels)\n", "Lit window: {:.0} % x {:.0} % of the frame ({:.0} % of the pixels)\n",
            (self.window[2] - self.window[0]) * 100.0, (self.window[3] - self.window[1]) * 100.0, self.lit_share * 100.0);
        t += &trf!("Niveau van het licht: rood {:.3}, groen {:.3}, blauw {:.3} (lineair, wit = 1); het helderste punt zit {:.1} stop onder volledig wit{}\n",
            "Level of the light: red {:.3}, green {:.3}, blue {:.3} (linear, white = 1); the brightest point is {:.1} stops below full white{}\n",
            self.level[0], self.level[1], self.level[2], self.headroom, if self.clipped > 0.001 { trf!(" ({:.1} % van de pixels is overbelicht)", " ({:.1} % of the pixels is clipped)", self.clipped * 100.0) } else { String::new() });
        t += &trf!("Lichtafval in het venster (min = donkerder dan het midden), in stops:\n", "Falloff of the light in the window (minus = darker than the middle), in stops:\n");
        t += &trf!("  hoeken (linksboven, rechtsboven, linksonder, rechtsonder): {} {} {} {}\n", "  corners (top left, top right, bottom left, bottom right): {} {} {} {}\n",
            st(self.corners[0]), st(self.corners[1]), st(self.corners[2]), st(self.corners[3]));
        t += &trf!("  randmidden (boven, rechts, onder, links): {} {} {} {}\n", "  edge middles (top, right, bottom, left): {} {} {} {}\n",
            st(self.edges[0]), st(self.edges[1]), st(self.edges[2]), st(self.edges[3]));
        t += &trf!("  van het midden naar de hoek (vijf ringen): {} {} {} {} {}\n", "  from the middle to the corner (five rings): {} {} {} {} {}\n",
            st(self.radial[0]), st(self.radial[1]), st(self.radial[2]), st(self.radial[3]), st(self.radial[4]));
        t += &trf!("  donkerste plek {} stop ({} %), lichtste plek {} stop ({} %); het verschil is {:.2} stop\n", "  darkest place {} stop ({} %), lightest place {} stop ({} %); the difference is {:.2} stop\n",
            st(self.lowest), pc((2f32.powf(self.lowest) - 1.0) * 100.0), st(self.highest), pc((2f32.powf(self.highest) - 1.0) * 100.0), self.highest - self.lowest);
        t += &trf!("  links tegen rechts {} %, boven tegen onder {} %\n", "  left against right {} %, top against bottom {} %\n", pc(self.tilt_lr), pc(self.tilt_tb));
        t += &trf!("  kleur van het licht verandert hooguit: rood/groen {:.1} %, blauw/groen {:.1} %\n", "  the colour of the light changes by at most: red/green {:.1} %, blue/green {:.1} %\n", self.colour[0], self.colour[1]);
        t += &trf!("Fijne onregelmatigheid (stof, korrel van de lichtbak, ruis): {:.1} % (wordt niet gecorrigeerd)\n", "Fine unevenness (dust, grain of the light box, noise): {:.1} % (not corrected)\n", self.fine);
        t += &trf!("Spreiding van de helderheid (1e tot 99e percentiel): {} tot {} % voor de correctie, {} tot {} % erna\n", "Spread of the brightness (1st to 99th percentile): {} to {} % before the correction, {} to {} % after it\n",
            pc(self.before[0]), pc(self.before[1]), pc(self.after[0]), pc(self.after[1]));
        if let Some(g) = &self.geometry {
            t += &trf!("Randen van het venster (de rechte opening van de filmhouder): ze buigen {} {} {} {} % van hun lengte (boven, rechts, onder, links; plus = bol naar buiten)\n",
                "Edges of the window (the straight opening of the film holder): they bow {} {} {} {} % of their length (top, right, bottom, left; plus = bulging outwards)\n",
                pc(g.bow[0]), pc(g.bow[1]), pc(g.bow[2]), pc(g.bow[3]));
            let d = g.distortion();
            t += &trf!("  vervorming van de lens: {} ({} %); het lichtveld corrigeert de helderheid, de vorm doet de lenscorrectie\n", "  distortion of the lens: {} ({} %); the light field corrects the brightness, the lens correction does the shape\n",
                if d.abs() < 0.1 { tr!("vrijwel geen", "practically none") } else if d > 0.0 { tr!("tonvormig (barrel)", "barrel") } else { tr!("kussenvormig (pincushion)", "pincushion") }, pc(d));
            let c = g.convergence();
            t += &trf!("  stand: het venster is {:+.2}° gedraaid (kloksgewijs) tegen de sensor; boven en onder lopen {:.2}° uit elkaar, links en rechts {:.2}°\n",
                "  position: the window is turned {:+.2}° (clockwise) against the sensor; top and bottom are {:.2}° out of parallel, left and right {:.2}°\n", g.rotation(), c[0], c[1]);
        }
        if let Some(g) = &self.geometry { t += &g.advice(); }
        t += &trf!("Oordeel: het lichtafval is {} ({:.2} stop op het slechtste punt)", "Verdict: the falloff is {} ({:.2} stop at the worst place)", self.verdict(), self.worst());
        decimals(t)
    }
}

/// Where a light field comes from and what it measured.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Info {
    pub name: String,
    /// The file of the recording.
    pub source: String,
    /// When it was shot: `2026-12-15 19:37`.
    pub recorded: String,
    /// `SONY ILCE-7CR`, the lens, the aperture.
    pub camera: String,
    pub lens: String,
    pub aperture: Option<f32>,
    /// The size of the recording in pixels: a scan must have its shape.
    pub width: usize,
    pub height: usize,
    /// The size of the grid of gains.
    pub grid: [usize; 2],
    /// The blur that was used, in per cent of the long side.
    pub smooth: f32,
    pub measure: Measure,
}

impl Info {
    /// One line that says what the field is: `koud: SONY ILCE-7CR, FE 90mm F2.8 Macro G OSS, f/8, 2026-12-15 19:37`.
    pub fn title(&self) -> String {
        let mut parts: Vec<String> = vec![self.camera.clone(), self.lens.clone()];
        if let Some(f) = self.aperture { parts.push(format!("f/{f}")); }
        parts.push(self.recorded.clone());
        format!("{}: {}", self.name, parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", "))
    }
}

/// A light field: the gain per colour on a coarse grid over the whole frame of the recording. A scan is multiplied with it.
#[derive(Clone, Debug)]
pub struct LightField {
    pub info: Info,
    pub gw: usize,
    pub gh: usize,
    /// Multiply the (linear) scan with these; 1 = unchanged.
    pub gain: Vec<[f32; 3]>,
    /// Which cells of the grid were lit in the recording (the others carry the nearest lit value).
    pub lit: Vec<bool>,
}

impl LightField {
    /// The same light field for a scan that was made straight by `persp` (see [`Geometry::keystone`]): every cell takes the gain of the place of the
    /// recording that the corrected picture's cell came from, so a scan and its light field still lie on each other.
    pub fn rectified(&self, persp: &Homography) -> LightField {
        let Some(inv) = persp.inverse() else { return self.clone() };
        let aspect = self.info.width as f32 / self.info.height.max(1) as f32;
        let (fw, fh) = if aspect >= 1.0 { (2.0, 2.0 / aspect as f64) } else { (2.0 * aspect as f64, 2.0) };
        let mut out = self.clone();
        for gy in 0..self.gh {
            for gx in 0..self.gw {
                let (u, v) = ((gx as f64 + 0.5) / self.gw as f64, (gy as f64 + 0.5) / self.gh as f64);
                let (x, y) = inv.apply_real((u - 0.5) * fw, (v - 0.5) * fh);
                out.gain[gy * self.gw + gx] = self.at((x / fw + 0.5) as f32, (y / fh + 0.5) as f32);
            }
        }
        out
    }

    /// The gain at a place of the frame, `u` and `v` from 0 to 1 over the whole width and height (bilinear between the cells).
    pub fn at(&self, u: f32, v: f32) -> [f32; 3] {
        let fx = (u * self.gw as f32 - 0.5).clamp(0.0, (self.gw - 1) as f32);
        let fy = (v * self.gh as f32 - 0.5).clamp(0.0, (self.gh - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.gw - 1), (y0 + 1).min(self.gh - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let g = |x: usize, y: usize| self.gain[y * self.gw + x];
        let (a, b, c, d) = (g(x0, y0), g(x1, y0), g(x0, y1), g(x1, y1));
        std::array::from_fn(|k| (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + d[k] * tx) * ty)
    }

    /// Whether this field fits a scan of `w` x `h` pixels from the camera in `meta`: `Err` with the reason when it does not (another
    /// shape of picture, another camera), `Ok` with a warning when it fits but the recording was made another way (lens, aperture).
    pub fn check(&self, w: usize, h: usize, meta: &Metadata) -> Result<Option<String>, String> {
        let i = &self.info;
        if i.width == 0 || i.height == 0 || w == 0 || h == 0 { return Err(tr!("de afmetingen zijn onbekend", "the sizes are unknown").into()); }
        let (a, b) = (i.width as f32 / i.height as f32, w as f32 / h as f32);
        if (a / b - 1.0).abs() > 0.01 {
            return Err(trf!("de opname is {}x{} px, de scan {w}x{h} px (andere vorm: staand of liggend, of een andere camera)", "the recording is {}x{} px, the scan {w}x{h} px (another shape: portrait or landscape, or another camera)", i.width, i.height));
        }
        let camera = camera_of(meta);
        if !i.camera.is_empty() && !camera.is_empty() && !i.camera.eq_ignore_ascii_case(&camera) {
            return Err(trf!("de opname is met een {} gemaakt, de scan met een {camera}", "the recording was made with a {}, the scan with a {camera}", i.camera));
        }
        let mut warn: Vec<String> = Vec::new();
        let lens = meta.lens_model.clone().unwrap_or_default();
        if !i.lens.is_empty() && !lens.is_empty() && i.lens != lens { warn.push(trf!("andere lens dan de opname: {lens}", "another lens than the recording: {lens}")); }
        if let (Some(fa), Some(fb)) = (i.aperture, meta.f_number.map(|f| f as f32)) {
            if (fa / fb).log2().abs() > 0.2 { warn.push(trf!("opname f/{fa}, scan f/{fb}", "recording f/{fa}, scan f/{fb}")); }
        }
        Ok((!warn.is_empty()).then(|| warn.join(", ")))
    }

    /// A picture of the falloff for looking at: the window in colour (blue = darker than the middle, red = lighter, `range` stops either way)
    /// and everything outside it grey, `scale` pixels per cell. Returns width, height and 8-bit RGB.
    pub fn heatmap(&self, range: f32, scale: usize) -> (usize, usize, Vec<u8>) {
        let s = scale.max(1);
        let (w, h) = (self.gw * s, self.gh * s);
        let mut rgb = vec![0u8; w * h * 3];
        // the brightness of the light itself is the opposite of the gain
        let med = { let mut v: Vec<f32> = (0..self.gw * self.gh).filter(|&i| self.lit[i]).map(|i| stops(1.0 / mean3(self.gain[i]))).collect(); if v.is_empty() { 0.0 } else { crate::median(&mut v) } };
        for y in 0..h {
            for x in 0..w {
                let i = (y / s) * self.gw + x / s;
                let px: [u8; 3] = if !self.lit[i] { [48, 48, 48] } else { colour_of(((stops(1.0 / mean3(self.gain[i])) - med) / range).clamp(-1.0, 1.0)) };
                rgb[(y * w + x) * 3..][..3].copy_from_slice(&px);
            }
        }
        (w, h, rgb)
    }
}

/// Writes [`LightField::heatmap`] as a JPEG (`range` stops either way, `scale` pixels per cell of the grid).
pub fn write_map(f: &LightField, path: &Path, range: f32, scale: usize) -> Result<(), String> {
    let (w, h, rgb) = f.heatmap(range, scale);
    let (Ok(w16), Ok(h16)) = (u16::try_from(w), u16::try_from(h)) else { return Err(tr!("de kaart is te groot", "the map is too large").into()) };
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, 92).encode(&rgb, w16, h16, jpeg_encoder::ColorType::Rgb).map_err(|e| trf!("JPG maken mislukt: {e}", "making the JPG failed: {e}"))?;
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) { std::fs::create_dir_all(d).map_err(|e| trf!("map maken mislukt: {e}", "making the folder failed: {e}"))?; }
    std::fs::write(path, bytes).map_err(|e| trf!("schrijven mislukt: {e}", "writing failed: {e}"))
}

/// -1 (dark blue) through 0 (green) to +1 (red).
fn colour_of(t: f32) -> [u8; 3] {
    let stops_: [(f32, [f32; 3]); 5] = [(-1.0, [30.0, 40.0, 170.0]), (-0.5, [30.0, 170.0, 220.0]), (0.0, [90.0, 200.0, 90.0]), (0.5, [235.0, 215.0, 50.0]), (1.0, [215.0, 40.0, 30.0])];
    for p in stops_.windows(2) {
        if t <= p[1].0 {
            let f = (t - p[0].0) / (p[1].0 - p[0].0);
            return std::array::from_fn(|k| (p[0].1[k] * (1.0 - f) + p[1].1[k] * f).round() as u8);
        }
    }
    [215, 40, 30]
}

/// `SONY ILCE-7CR`: the maker and the model of a file, as the scan names them.
pub fn camera_of(meta: &Metadata) -> String {
    let (make, model) = (meta.make.clone().unwrap_or_default(), meta.model.clone().unwrap_or_default());
    if model.to_lowercase().starts_with(&make.to_lowercase()) { model.trim().to_string() } else { format!("{make} {model}").trim().to_string() }
}

// ---------------------------------------------------------------------------------------------------------------------
// making a field

/// `n` source units averaged into `g` cells: for every cell, the source pixels it covers and how much of each (the shares add up to 1).
fn spans(n: usize, g: usize) -> Vec<Vec<(usize, f32)>> {
    (0..g).map(|i| {
        let (a, b) = (i as f64 * n as f64 / g as f64, (i + 1) as f64 * n as f64 / g as f64);
        (a.floor() as usize..(b.ceil() as usize).min(n)).map(|j| (j, ((b.min((j + 1) as f64) - a.max(j as f64)) / (b - a)) as f32)).collect()
    }).collect()
}

/// `data` (`w` x `h`) averaged down to `gw` x `gh` cells: every cell is the exact average over the area of the picture it covers.
pub fn reduce(data: &[[f32; 3]], w: usize, h: usize, gw: usize, gh: usize) -> Vec<[f32; 3]> {
    let (cols, rows) = (spans(w, gw), spans(h, gh));
    let mut tmp = vec![[0f32; 3]; gw * h];
    let per = h.div_ceil(threads()).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in tmp.chunks_mut(per * gw).enumerate() {
            let cols = &cols;
            sc.spawn(move || for (ri, line) in chunk.chunks_mut(gw).enumerate() {
                let src = &data[(ci * per + ri) * w..][..w];
                for (gx, o) in line.iter_mut().enumerate() {
                    let mut s = [0f64; 3];
                    for &(x, wt) in &cols[gx] { for k in 0..3 { s[k] += src[x][k] as f64 * wt as f64; } }
                    *o = s.map(|v| v as f32);
                }
            });
        }
    });
    let mut out = vec![[0f32; 3]; gw * gh];
    for (gy, line) in out.chunks_mut(gw).enumerate() {
        for (gx, o) in line.iter_mut().enumerate() {
            let mut s = [0f64; 3];
            for &(y, wt) in &rows[gy] { let p = tmp[y * gw + gx]; for k in 0..3 { s[k] += p[k] as f64 * wt as f64; } }
            *o = s.map(|v| v as f32);
        }
    }
    out
}

/// A Gaussian kernel of radius 3 sigma that adds up to 1.
fn kernel(sigma: f32) -> Vec<f32> {
    let r = (sigma * 3.0).ceil().max(1.0) as i32;
    let k: Vec<f32> = (-r..=r).map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = k.iter().sum();
    k.into_iter().map(|v| v / sum).collect()
}

/// `src` (`gw` x `gh`) blurred with the kernel along both axes. The kernel is cut at the edge of the grid and not made up again, so
/// blurring a mask and blurring values times that mask give a ratio that is right to the edge.
fn blur(src: &[f32], gw: usize, gh: usize, k: &[f32]) -> Vec<f32> {
    let r = (k.len() / 2) as isize;
    let mut tmp = vec![0f32; src.len()];
    for y in 0..gh {
        for x in 0..gw {
            let mut s = 0f32;
            for (j, kv) in k.iter().enumerate() {
                let xx = x as isize + j as isize - r;
                if xx >= 0 && (xx as usize) < gw { s += kv * src[y * gw + xx as usize]; }
            }
            tmp[y * gw + x] = s;
        }
    }
    let mut out = vec![0f32; src.len()];
    for y in 0..gh {
        for x in 0..gw {
            let mut s = 0f32;
            for (j, kv) in k.iter().enumerate() {
                let yy = y as isize + j as isize - r;
                if yy >= 0 && (yy as usize) < gh { s += kv * tmp[yy as usize * gw + x]; }
            }
            out[y * gw + x] = s;
        }
    }
    out
}

/// A cell stays set when every cell within `r` of it (inside the grid) is set.
fn erode(mask: &[bool], gw: usize, gh: usize, r: usize) -> Vec<bool> {
    let mut tmp = vec![false; mask.len()];
    for y in 0..gh {
        for x in 0..gw {
            let (a, b) = (x.saturating_sub(r), (x + r).min(gw - 1));
            tmp[y * gw + x] = (a..=b).all(|xx| mask[y * gw + xx]);
        }
    }
    let mut out = vec![false; mask.len()];
    for y in 0..gh {
        let (a, b) = (y.saturating_sub(r), (y + r).min(gh - 1));
        for x in 0..gw { out[y * gw + x] = (a..=b).all(|yy| tmp[yy * gw + x]); }
    }
    out
}

/// The lit cells of a recording: clearly brighter than the holder round it, and two cells in from the soft edge. None when almost nothing is lit.
fn lit_cells(lum: &[f32], gw: usize, gh: usize) -> Option<Vec<bool>> {
    let mut sorted: Vec<f32> = lum.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() { return None; }
    sorted.sort_by(|a, b| a.total_cmp(b));
    let bar = LIT_FRACTION * sorted[((sorted.len() - 1) as f32 * LIT_PERCENTILE / 100.0) as usize];
    let lit = erode(&lum.iter().map(|&v| v > bar && bar > 0.0).collect::<Vec<_>>(), gw, gh, 2);
    (lit.iter().filter(|&&l| l).count() as f32 >= MIN_LIT_SHARE * lum.len() as f32).then_some(lit)
}

/// Every cell that is not valid takes the mean of its valid neighbours, ring by ring, until there is none left.
fn fill_invalid(v: &mut [[f32; 3]], valid: &mut [bool], gw: usize, gh: usize) {
    if !valid.iter().any(|&b| b) { return; }
    while valid.iter().any(|&b| !b) {
        let mut add: Vec<(usize, [f32; 3])> = Vec::new();
        for y in 0..gh {
            for x in 0..gw {
                let i = y * gw + x;
                if valid[i] { continue; }
                let (mut s, mut n) = ([0f32; 3], 0);
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                        if (dx, dy) == (0, 0) || xx < 0 || yy < 0 || xx >= gw as i32 || yy >= gh as i32 { continue; }
                        let j = yy as usize * gw + xx as usize;
                        if valid[j] { for k in 0..3 { s[k] += v[j][k]; } n += 1; }
                    }
                }
                if n > 0 { add.push((i, s.map(|a| a / n as f32))); }
            }
        }
        if add.is_empty() { break; }
        for (i, p) in add { v[i] = p; valid[i] = true; }
    }
}

fn percentile(v: &mut [f32], p: f32) -> f32 {
    if v.is_empty() { return 0.0; }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f32 * p / 100.0).round() as usize]
}

/// Over the pixels of the lit window: the share that is clipped, and the brightest 0.01 % (the highest channel of each pixel). Counted on the
/// real pixels: the average of a cell would take an isolated clipped pixel away.
fn pixel_levels(data: &[[f32; 3]], w: usize, h: usize, lit: &[bool], gw: usize, gh: usize) -> (f32, f32) {
    const BINS: usize = 4096;
    const TOP: f32 = 2.0;
    let per = h.div_ceil(threads()).max(1);
    let parts: Vec<(Vec<u64>, u64, u64)> = std::thread::scope(|sc| {
        let jobs: Vec<_> = (0..h.div_ceil(per)).map(|ci| sc.spawn(move || {
            let (mut hist, mut n, mut clipped) = (vec![0u64; BINS], 0u64, 0u64);
            for y in ci * per..((ci + 1) * per).min(h) {
                let cells = &lit[(y * gh / h) * gw..][..gw];
                for x in 0..w {
                    if !cells[x * gw / w] { continue; }
                    let p = data[y * w + x];
                    let m = p[0].max(p[1]).max(p[2]);
                    n += 1;
                    if m >= CLIP_LEVEL { clipped += 1; }
                    hist[((m.max(0.0) / TOP * BINS as f32) as usize).min(BINS - 1)] += 1;
                }
            }
            (hist, n, clipped)
        })).collect();
        jobs.into_iter().map(|j| j.join().expect("pixel levels")).collect()
    });
    let (mut hist, mut n, mut clipped) = (vec![0u64; BINS], 0u64, 0u64);
    for (h, a, b) in parts { for (t, v) in hist.iter_mut().zip(h) { *t += v; } n += a; clipped += b; }
    if n == 0 { return (0.0, 0.0); }
    let target = (n as f64 * 0.9999).ceil() as u64;
    let (mut acc, mut bin) = (0u64, BINS - 1);
    for (i, &c) in hist.iter().enumerate() { acc += c; if acc >= target { bin = i; break; } }
    (clipped as f32 / n as f32, (bin + 1) as f32 / BINS as f32 * TOP)
}

/// Makes a light field from a recording of the light (`w` x `h` pixels of linear light, as a scan is read), measures the falloff and keeps what
/// came with the file. `smooth` is the radius of the blur in per cent of the long side ([`SMOOTH_DEFAULT`]).
pub fn make_from(data: &[[f32; 3]], w: usize, h: usize, meta: &Metadata, name: &str, source: &str, smooth: f32) -> Result<LightField, String> {
    if w < 64 || h < 64 || data.len() != w * h { return Err(tr!("de opname is te klein of onvolledig", "the recording is too small or incomplete").into()); }
    let (gw, gh) = if w >= h { (GRID_EDGE, (GRID_EDGE * h / w).max(8)) } else { ((GRID_EDGE * w / h).max(8), GRID_EDGE) };
    let n = gw * gh;
    let cells = reduce(data, w, h, gw, gh);
    let lum: Vec<f32> = cells.iter().map(|&p| mean3(p)).collect();
    let found = lit_cells(&lum, gw, gh);
    let dark = found.is_none();
    let lit = found.unwrap_or_else(|| vec![true; n]);

    // the smooth light: a blur over the lit cells only, so the dark holder does not pull the edge of the window down
    let sigma = (smooth.clamp(0.2, 10.0) / 100.0 * gw.max(gh) as f32).max(0.8);
    let k = kernel(sigma);
    let mask: Vec<f32> = lit.iter().map(|&l| l as u8 as f32).collect();
    let den = blur(&mask, gw, gh, &k);
    let mut valid: Vec<bool> = den.iter().map(|&d| d >= MIN_WEIGHT).collect();
    let mut sm = vec![[0f32; 3]; n];
    for c in 0..3 {
        let plane: Vec<f32> = (0..n).map(|i| cells[i][c] * mask[i]).collect();
        let num = blur(&plane, gw, gh, &k);
        for i in 0..n { if valid[i] { sm[i][c] = num[i] / den[i]; } }
    }
    fill_invalid(&mut sm, &mut valid, gw, gh);

    // the gain brings every place to the average of the lit area
    let lit_idx: Vec<usize> = (0..n).filter(|&i| lit[i]).collect();
    let mut target = [0f64; 3];
    for &i in &lit_idx { for c in 0..3 { target[c] += sm[i][c] as f64; } }
    let target = target.map(|t| (t / lit_idx.len() as f64) as f32);
    if target.iter().any(|t| !(*t > 1e-6)) { return Err(tr!("de opname is zwart", "the recording is black").into()); }
    let gain: Vec<[f32; 3]> = sm.iter().map(|p| std::array::from_fn(|c| if p[c] > 1e-9 { (target[c] / p[c]).clamp(GAIN_MIN, GAIN_MAX) } else { GAIN_MAX })).collect();

    let measure = measure(data, w, h, &cells, &lum, &sm, &gain, &lit, gw, gh, dark);
    let info = Info {
        name: sanitize(name), source: source.to_string(),
        recorded: meta.capture_time.as_ref().map(|t| format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute)).unwrap_or_default(),
        camera: camera_of(meta), lens: meta.lens_model.clone().unwrap_or_default(), aperture: meta.f_number.map(|f| f as f32),
        width: w, height: h, grid: [gw, gh], smooth, measure,
    };
    Ok(LightField { info, gw, gh, gain, lit })
}

/// [`make_from`] for a recording in a file (DNG, ARW or RW2), read the way a scan is read.
pub fn make_from_file(path: &Path, name: &str, smooth: f32) -> Result<LightField, String> {
    let scan = crate::load(path)?;
    let source = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let name = if name.trim().is_empty() { path.file_stem().and_then(|n| n.to_str()).unwrap_or("lichtveld") } else { name };
    make_from(&scan.data, scan.w, scan.h, &scan.meta, name, source, smooth)
}

/// A parabola `y = c0 + c1 t + c2 t^2` through the points `(t, y)`, by least squares.
fn parabola(pts: &[(f64, f64)]) -> Option<[f64; 3]> {
    if pts.len() < 8 { return None; }
    let mut a = [[0f64; 4]; 3];
    for &(t, y) in pts {
        let row = [1.0, t, t * t];
        for i in 0..3 { for j in 0..3 { a[i][j] += row[i] * row[j]; } a[i][3] += row[i] * y; }
    }
    for i in 0..3 {
        let p = (i..3).max_by(|&x, &y| a[x][i].abs().total_cmp(&a[y][i].abs()))?;
        a.swap(i, p);
        if a[i][i].abs() < 1e-12 { return None; }
        for r in 0..3 { if r != i { let f = a[r][i] / a[i][i]; for c in i..4 { a[r][c] -= f * a[i][c]; } } }
    }
    Some([a[0][3] / a[0][0], a[1][3] / a[1][1], a[2][3] / a[2][2]])
}

/// The place (in cells, from the start of the line) where a brightness profile first rises through `half`, interpolated; None when it
/// starts above it (no dark holder to see) or never gets there.
fn rising_edge(line: impl Iterator<Item = f32>, half: f32) -> Option<f32> {
    let mut prev: Option<f32> = None;
    for (i, v) in line.enumerate() {
        match prev {
            None if v >= half => return None,
            Some(p) if p < half && v >= half => return Some(i as f32 - 1.0 + (half - p) / (v - p) + 0.5),
            _ => {}
        }
        prev = Some(v);
    }
    None
}

/// The bow and the slope of the four edges of the lit window, measured on a reduced copy (about 1200 pixels along the long side) where an
/// edge is found to a tenth of a pixel. `window` is the lit window as shares of the frame (left, top, right, bottom), from the coarse grid.
fn window_geometry(data: &[[f32; 3]], w: usize, h: usize, window: [f32; 4], coarse_cell: f32) -> Option<Geometry> {
    let (mw, mh) = if w >= h { (w.min(1200), (w.min(1200) * h / w).max(8)) } else { ((h.min(1200) * w / h).max(8), h.min(1200)) };
    let cells = reduce(data, w, h, mw, mh);
    let lum: Vec<f32> = cells.iter().map(|&p| mean3(p)).collect();
    let (x0, y0, x1, y1) = (window[0] * mw as f32, window[1] * mh as f32, window[2] * mw as f32, window[3] * mh as f32);
    if x1 - x0 < 40.0 || y1 - y0 < 40.0 { return None; }
    // the light level on the plateau: the median of the middle of the window
    let mut mid: Vec<f32> = (y0 as usize + (y1 - y0) as usize / 4..y0 as usize + 3 * (y1 - y0) as usize / 4).flat_map(|y| (x0 as usize + (x1 - x0) as usize / 4..x0 as usize + 3 * (x1 - x0) as usize / 4).map(move |x| (x, y))).map(|(x, y)| lum[y * mw + x]).collect();
    let half = 0.5 * crate::median(&mut mid);
    if !(half > 0.0) { return None; }
    // the window found on the coarse grid lies a little inside its true edge: look from well outside to a little inside it
    let (out, inn) = ((6.0 * coarse_cell) as isize, (2.0 * coarse_cell) as isize);
    let at = |x: isize, y: isize| lum[(y.clamp(0, mh as isize - 1) as usize) * mw + x.clamp(0, mw as isize - 1) as usize];
    let trim = |a: f32, b: f32| ((a + 0.12 * (b - a)) as isize, (b - 0.12 * (b - a)) as isize);
    let (cx0, cx1) = trim(x0, x1);
    let (cy0, cy1) = trim(y0, y1);
    let (xm, ym, ww, wh) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, x1 - x0, y1 - y0);
    // an edge as points (t, position): t from -1 to 1 along the whole edge of the window, position across it in cells
    let top: Vec<(f64, f64)> = (cx0..cx1).filter_map(|x| { let s = y0 as isize - out; rising_edge((s..y0 as isize + inn).map(|y| at(x, y)), half).map(|e| ((x as f32 + 0.5 - xm) as f64 / (ww / 2.0) as f64, (s as f32 + e) as f64)) }).collect();
    let bottom: Vec<(f64, f64)> = (cx0..cx1).filter_map(|x| { let s = y1 as isize + out; rising_edge((y1 as isize - inn..=s).rev().map(|y| at(x, y)), half).map(|e| ((x as f32 + 0.5 - xm) as f64 / (ww / 2.0) as f64, (s as f32 + 1.0 - e) as f64)) }).collect();
    let left: Vec<(f64, f64)> = (cy0..cy1).filter_map(|y| { let s = x0 as isize - out; rising_edge((s..x0 as isize + inn).map(|x| at(x, y)), half).map(|e| ((y as f32 + 0.5 - ym) as f64 / (wh / 2.0) as f64, (s as f32 + e) as f64)) }).collect();
    let right: Vec<(f64, f64)> = (cy0..cy1).filter_map(|y| { let s = x1 as isize + out; rising_edge((x1 as isize - inn..=s).rev().map(|x| at(x, y)), half).map(|e| ((y as f32 + 0.5 - ym) as f64 / (wh / 2.0) as f64, (s as f32 + 1.0 - e) as f64)) }).collect();
    let fit = |pts: &[(f64, f64)], length: f32, outward: f64, along_x: bool| -> Option<(f32, f32)> {
        let c = parabola(pts)?;
        // `outward` is +1 when outwards is towards larger positions (bottom, right), -1 otherwise; the middle of the edge against the chord
        // through its two ends is -c2 in position, so the bow outwards is -c2 * outward
        let bow = (-c[2] * outward) as f32 / length * 100.0;
        // the slope of the edge in cells per cell: c1 per half length; clockwise is plus for the horizontal edges and minus for the vertical ones
        let slope = (c[1] / (length as f64 / 2.0)) as f32;
        Some((bow, (if along_x { slope } else { -slope }).atan().to_degrees()))
    };
    let (t, r, b, l) = (fit(&top, ww, -1.0, true)?, fit(&right, wh, 1.0, false)?, fit(&bottom, ww, 1.0, true)?, fit(&left, wh, -1.0, false)?);
    Some(Geometry { bow: [t.0, r.0, b.0, l.0], angle: [t.1, r.1, b.1, l.1] })
}

/// The numbers of [`Measure`], from the cells of the recording and the smooth light.
#[allow(clippy::too_many_arguments)]
fn measure(data: &[[f32; 3]], w: usize, h: usize, cells: &[[f32; 3]], lum: &[f32], sm: &[[f32; 3]], gain: &[[f32; 3]], lit: &[bool], gw: usize, gh: usize, dark: bool) -> Measure {
    let n = gw * gh;
    let (mut x0, mut x1, mut y0, mut y1) = (gw, 0, gh, 0);
    for i in (0..n).filter(|&i| lit[i]) { let (x, y) = (i % gw, i / gw); x0 = x0.min(x); x1 = x1.max(x); y0 = y0.min(y); y1 = y1.max(y); }
    let (ww, wh) = ((x1 + 1 - x0) as f32, (y1 + 1 - y0) as f32);
    let ls: Vec<f32> = sm.iter().map(|&p| mean3(p)).collect();
    // `inner`: lit cells three cells in from the edge of the window, where the smoothing is not influenced by it
    let inner = erode(lit, gw, gh, 3);
    let inner = if inner.iter().any(|&b| b) { inner } else { lit.to_vec() };
    let inner_idx: Vec<usize> = (0..n).filter(|&i| inner[i]).collect();
    let med = { let mut v: Vec<f32> = inner_idx.iter().map(|&i| ls[i]).collect(); crate::median(&mut v).max(1e-9) };
    let (clipped, peak) = pixel_levels(data, w, h, lit, gw, gh);
    let level = std::array::from_fn(|c| { let mut v: Vec<f32> = (0..n).filter(|&i| lit[i]).map(|i| cells[i][c]).collect(); crate::median(&mut v) });
    let (cx, cy) = (x0 as f32 + ww / 2.0, y0 as f32 + wh / 2.0);
    // the mean smooth brightness over a box (fractions of the window), over the lit cells in it
    let boxed = |fx: f32, fy: f32| -> f32 {
        let (bx, by) = (x0 as f32 + fx * ww, y0 as f32 + fy * wh);
        let (rx, ry) = (0.06 * ww, 0.06 * wh);
        let v: Vec<f32> = (0..n).filter(|&i| lit[i] && ((i % gw) as f32 + 0.5 - bx).abs() <= rx && ((i / gw) as f32 + 0.5 - by).abs() <= ry).map(|i| ls[i]).collect();
        if v.is_empty() { med } else { v.iter().sum::<f32>() / v.len() as f32 }
    };
    let centre = boxed(0.5, 0.5);
    let rel = |fx: f32, fy: f32| stops(boxed(fx, fy) / centre);
    let corners = [rel(0.1, 0.1), rel(0.9, 0.1), rel(0.1, 0.9), rel(0.9, 0.9)];
    let edges = [rel(0.5, 0.1), rel(0.9, 0.5), rel(0.5, 0.9), rel(0.1, 0.5)];
    let (mut lowest, mut highest) = (f32::MAX, f32::MIN);
    for &i in &inner_idx { let s = stops(ls[i] / med); lowest = lowest.min(s); highest = highest.max(s); }
    let half = |pick: &dyn Fn(usize) -> bool| -> f32 { let v: Vec<f32> = (0..n).filter(|&i| lit[i] && pick(i)).map(|i| ls[i]).collect(); if v.is_empty() { med } else { v.iter().sum::<f32>() / v.len() as f32 } };
    let tilt_lr = (half(&|i| ((i % gw) as f32 + 0.5) < cx) / half(&|i| ((i % gw) as f32 + 0.5) >= cx) - 1.0) * 100.0;
    let tilt_tb = (half(&|i| ((i / gw) as f32 + 0.5) < cy) / half(&|i| ((i / gw) as f32 + 0.5) >= cy) - 1.0) * 100.0;
    // colour: how much red / green and blue / green change over the window
    let ratios = |a: usize, b: usize| -> f32 {
        let r: Vec<f32> = inner_idx.iter().map(|&i| sm[i][a] / sm[i][b].max(1e-9)).collect();
        let m = { let mut t = r.clone(); crate::median(&mut t).max(1e-9) };
        r.iter().map(|v| (v / m - 1.0).abs()).fold(0.0, f32::max) * 100.0
    };
    let colour = [ratios(0, 1), ratios(2, 1)];
    // rings from the middle to the corner of the window
    let mut ring: [(f32, u32); 5] = [(0.0, 0); 5];
    for i in (0..n).filter(|&i| lit[i]) {
        let (dx, dy) = (((i % gw) as f32 + 0.5 - cx) / (ww / 2.0), ((i / gw) as f32 + 0.5 - cy) / (wh / 2.0));
        let r = (dx * dx + dy * dy).sqrt() / std::f32::consts::SQRT_2;
        let b = ((r * 5.0) as usize).min(4);
        ring[b].0 += ls[i]; ring[b].1 += 1;
    }
    let ring_mean = |b: usize| if ring[b].1 > 0 { ring[b].0 / ring[b].1 as f32 } else { f32::NAN };
    let first = if ring[0].1 > 0 { ring_mean(0) } else { centre };
    let radial = std::array::from_fn(|b| { let m = ring_mean(b); if m.is_nan() { 0.0 } else { stops(m / first) } });
    // what the smoothing leaves
    let fine = {
        let r: Vec<f32> = inner_idx.iter().map(|&i| lum[i] / ls[i].max(1e-9) - 1.0).collect();
        let mean = r.iter().sum::<f32>() / r.len() as f32;
        (r.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / r.len() as f32).sqrt() * 100.0
    };
    let spread = |v: Vec<f32>| -> [f32; 2] {
        let mut s = v;
        let m = { let mut t = s.clone(); crate::median(&mut t).max(1e-9) };
        for x in s.iter_mut() { *x = (*x / m - 1.0) * 100.0; }
        [percentile(&mut s, 1.0), percentile(&mut s, 99.0)]
    };
    let before = spread(inner_idx.iter().map(|&i| lum[i]).collect());
    let after = spread(inner_idx.iter().map(|&i| mean3(std::array::from_fn(|c| cells[i][c] * gain[i][c]))).collect());
    Measure {
        window: [x0 as f32 / gw as f32, y0 as f32 / gh as f32, (x1 + 1) as f32 / gw as f32, (y1 + 1) as f32 / gh as f32],
        lit_share: lit.iter().filter(|&&l| l).count() as f32 / n as f32,
        level, headroom: -stops(peak.max(1e-6)), clipped, corners, edges, lowest, highest, tilt_lr, tilt_tb, colour, radial, fine, before, after, dark,
        geometry: if dark { None } else { window_geometry(data, w, h, [x0 as f32 / gw as f32, y0 as f32 / gh as f32, (x1 + 1) as f32 / gw as f32, (y1 + 1) as f32 / gh as f32], 1200.0f32.min(w.max(h) as f32) / gw.max(gh) as f32) },
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// keeping fields

/// A name that is safe as a file name: letters, digits, space, `-`, `_`, `.` and `+`; anything else becomes `_`; no leading dot.
pub fn sanitize(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || " -_.+".contains(c) { c } else { '_' }).collect();
    s.trim_start_matches('.').trim().to_string()
}

/// The folder the fields are kept in: `NEGCONVERT_LICHTVELD_DIR`, else `~/.config/negconvert/lichtveld`.
pub fn dir() -> Option<PathBuf> {
    std::env::var_os("NEGCONVERT_LICHTVELD_DIR").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("negconvert").join("lichtveld")))
}

fn file_in(dir: &Path, name: &str) -> PathBuf { dir.join(format!("{}.lichtveld", sanitize(name))) }

/// Keeps a field in `dir` under its name (replacing one of the same name), safely: a new file first, then moved over the old one.
pub fn save_in(dir: &Path, f: &LightField) -> Result<PathBuf, String> {
    if sanitize(&f.info.name).is_empty() { return Err(tr!("geef het lichtveld een naam", "give the light field a name").into()); }
    std::fs::create_dir_all(dir).map_err(|e| trf!("map maken mislukt: {e}", "making the folder failed: {e}"))?;
    let json = serde_json::to_vec(&f.info).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(MAGIC.len() + 4 + json.len() + f.gain.len() * 12 + f.lit.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    for p in &f.gain { for v in p { out.extend_from_slice(&v.to_le_bytes()); } }
    out.extend(f.lit.iter().map(|&l| l as u8));
    let target = file_in(dir, &f.info.name);
    let tmp = target.with_extension("lichtveld.tmp");
    std::fs::write(&tmp, out).and_then(|_| std::fs::rename(&tmp, &target)).map_err(|e| trf!("opslaan mislukt: {e}", "saving failed: {e}"))?;
    Ok(target)
}

/// Reads the field `name` from `dir`.
pub fn load_in(dir: &Path, name: &str) -> Result<LightField, String> {
    let file = file_in(dir, name);
    let bytes = std::fs::read(&file).map_err(|_| trf!("lichtveld '{name}' niet gevonden", "light field '{name}' not found"))?;
    let bad = || trf!("lichtveld '{name}' is beschadigd", "light field '{name}' is damaged");
    if !bytes.starts_with(MAGIC) || bytes.len() < MAGIC.len() + 4 { return Err(bad()); }
    let at = MAGIC.len();
    let jl = u32::from_le_bytes(bytes[at..at + 4].try_into().map_err(|_| bad())?) as usize;
    let json = bytes.get(at + 4..at + 4 + jl).ok_or_else(bad)?;
    let info: Info = serde_json::from_slice(json).map_err(|_| bad())?;
    let (gw, gh) = (info.grid[0], info.grid[1]);
    let body = &bytes[at + 4 + jl..];
    if gw == 0 || gh == 0 || body.len() != gw * gh * 12 + gw * gh { return Err(bad()); }
    let floats: Vec<f32> = body[..gw * gh * 12].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if floats.iter().any(|v| !v.is_finite() || *v <= 0.0) { return Err(bad()); }
    let gain = floats.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let lit = body[gw * gh * 12..].iter().map(|&b| b != 0).collect();
    Ok(LightField { info, gw, gh, gain, lit })
}

/// The names of the fields in `dir`, sorted.
pub fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.path().file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".lichtveld")).map(str::to_string)).collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

pub fn delete_in(dir: &Path, name: &str) -> Result<(), String> { std::fs::remove_file(file_in(dir, name)).map_err(|e| trf!("wissen mislukt: {e}", "deleting failed: {e}")) }

/// When the field `name` in `dir` was last changed (0 when there is none): a scan that was made with an older version of the field is out of date.
pub fn stamp_in(dir: &Path, name: &str) -> u128 {
    std::fs::metadata(file_in(dir, name)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------------------------------
// with the film
//
// A light field belongs to a film: the holder is put back a little differently every time. So it is kept with the film, in the folder `lichtveld`
// inside the folder of the negatives, and goes with it when the folder is copied, backed up or opened by someone else (it does not depend on who
// logs in). The folder in the home folder (see [`dir`]) stays as a library: a copy of every field made is kept there too, and a field found only
// there is used all the same. The `*_from` functions take both folders; the others use the film in use and the library of this login.

/// The folder inside a film's folder that holds its light fields.
pub const FILM_SUBDIR: &str = "lichtveld";

/// Where the light fields of the film in the folder `folder` are kept.
pub fn film_subdir(folder: &Path) -> PathBuf { if folder.as_os_str().is_empty() { Path::new(".") } else { folder }.join(FILM_SUBDIR) }

static FILM_DIR: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Says which film is in use: the folder of its negatives (None = none). Its fields are looked for first in `FOLDER/lichtveld`, and new ones are kept there.
pub fn set_film_dir(folder: Option<&Path>) { if let Ok(mut d) = FILM_DIR.lock() { *d = folder.map(film_subdir); } }

/// The folder of the fields of the film in use, if there is a film.
pub fn film_dir() -> Option<PathBuf> { FILM_DIR.lock().ok().and_then(|d| d.clone()) }

/// Whether the field `name` lies with the film in use.
pub fn in_film(name: &str) -> bool { film_dir().is_some_and(|d| file_in(&d, name).is_file()) }

/// Keeps a field with the film (`film`: its folder of fields) and in the library; without a film only in the library. Returns where it was kept:
/// with the film if there is one. A library that cannot be written is no trouble when the film's folder could.
pub fn save_to(film: Option<&Path>, library: Option<&Path>, f: &LightField) -> Result<PathBuf, String> {
    let lib = library.map(|l| save_in(l, f));
    match film {
        Some(d) => save_in(d, f),
        None => lib.unwrap_or_else(|| Err(tr!("geen thuismap gevonden", "no home folder found").into())),
    }
}

/// Reads the field `name`: the film's own first, else the library's.
pub fn load_from(film: Option<&Path>, library: Option<&Path>, name: &str) -> Result<LightField, String> {
    if let Some(f) = film.and_then(|d| load_in(d, name).ok()) { return Ok(f); }
    match library {
        Some(l) => load_in(l, name),
        None => Err(trf!("lichtveld '{name}' niet gevonden", "light field '{name}' not found")),
    }
}

/// The names of the fields of the film and of the library, sorted, each once.
pub fn names_from(film: Option<&Path>, library: Option<&Path>) -> Vec<String> {
    let mut v: Vec<String> = [film, library].into_iter().flatten().flat_map(names_in).collect();
    v.sort_by_key(|n| n.to_lowercase());
    v.dedup_by_key(|n| n.to_lowercase());
    v
}

/// Wipes the field `name` from the film and from the library; an error only when it was in neither.
pub fn delete_from(film: Option<&Path>, library: Option<&Path>, name: &str) -> Result<(), String> {
    let results: Vec<Result<(), String>> = [film, library].into_iter().flatten().map(|d| delete_in(d, name)).collect();
    if results.is_empty() || results.iter().any(|r| r.is_ok()) { Ok(()) } else { results.into_iter().next().unwrap_or(Ok(())) }
}

/// When the field `name` last changed (0 when there is none): the film's own if it has it, else the library's.
pub fn stamp_from(film: Option<&Path>, library: Option<&Path>, name: &str) -> u128 {
    film.map(|d| stamp_in(d, name)).filter(|s| *s != 0).or_else(|| library.map(|d| stamp_in(d, name))).unwrap_or(0)
}

/// Puts a field that lies only in the library with the film (nothing happens when it is there already, or when there is no film or no such
/// field). Returns the place when it was copied.
pub fn copy_to_film_from(film: Option<&Path>, library: Option<&Path>, name: &str) -> Result<Option<PathBuf>, String> {
    let (Some(d), Some(l)) = (film, library) else { return Ok(None) };
    if file_in(d, name).is_file() || !file_in(l, name).is_file() { return Ok(None); }
    save_in(d, &load_in(l, name)?).map(Some)
}

pub fn save(f: &LightField) -> Result<PathBuf, String> { save_to(film_dir().as_deref(), dir().as_deref(), f) }
pub fn load(name: &str) -> Result<LightField, String> { load_from(film_dir().as_deref(), dir().as_deref(), name) }
pub fn names() -> Vec<String> { names_from(film_dir().as_deref(), dir().as_deref()) }
pub fn delete(name: &str) -> Result<(), String> { delete_from(film_dir().as_deref(), dir().as_deref(), name) }
pub fn stamp(name: &str) -> u128 { stamp_from(film_dir().as_deref(), dir().as_deref(), name) }
/// Puts the field in use with the film in use (see [`copy_to_film_from`]).
pub fn copy_to_film(name: &str) -> Result<Option<PathBuf>, String> { copy_to_film_from(film_dir().as_deref(), dir().as_deref(), name) }

#[cfg(test)]
mod tests {
    use super::*;

    /// A recording of 600 x 400 pixels: a dark holder round a lit window (x 60..540, y 50..350) whose light falls off towards the corners
    /// by `corner` stops (a cos-like bowl), with a different red / green / blue level.
    fn recording(corner: f32) -> (Vec<[f32; 3]>, usize, usize) {
        let (w, h) = (600usize, 400usize);
        let mut d = vec![[0.004f32; 3]; w * h];
        for y in 50..350 { for x in 60..540 {
            let (dx, dy) = ((x as f32 - 300.0) / 240.0, (y as f32 - 200.0) / 150.0);
            let r2 = (dx * dx + dy * dy) / 2.0;
            let f = 2f32.powf(-corner * r2);
            d[y * w + x] = [0.05 * f, 0.17 * f, 0.13 * f];
        } }
        (d, w, h)
    }

    #[test]
    fn finds_the_window_and_measures_the_falloff() {
        let (d, w, h) = recording(0.6);
        let f = make_from(&d, w, h, &Metadata::default(), "test", "x.dng", SMOOTH_DEFAULT).expect("field");
        let m = &f.info.measure;
        assert!((m.window[0] - 0.1).abs() < 0.03 && (m.window[2] - 0.9).abs() < 0.03 && (m.window[1] - 0.125).abs() < 0.03 && (m.window[3] - 0.875).abs() < 0.03, "{:?}", m.window);
        // the corner of the window is at r2 = 1 (-0.6 stop); the boxes sit at 10 % in from the corner, so a little less
        assert!(m.corners.iter().all(|c| *c < -0.35 && *c > -0.65), "{:?}", m.corners);
        assert!(m.edges.iter().all(|e| *e < 0.0 && *e > -0.3), "{:?}", m.edges);
        assert!(m.worst() > 0.3 && m.worst() < 0.7);
        assert!(m.radial.windows(2).all(|p| p[1] <= p[0] + 0.01), "{:?}", m.radial);
        assert!((m.headroom - (-0.17f32.log2())).abs() < 0.15, "{}", m.headroom);
        assert!(m.clipped == 0.0 && !m.dark);
        // after the correction the window is far more even
        assert!((m.after[1] - m.after[0]) < 0.25 * (m.before[1] - m.before[0]), "{:?} {:?}", m.before, m.after);
    }

    #[test]
    fn the_gain_makes_the_recording_flat() {
        let (d, w, h) = recording(0.8);
        let f = make_from(&d, w, h, &Metadata::default(), "test", "x.dng", SMOOTH_DEFAULT).expect("field");
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for y in 70..330 { for x in 80..520 {
            let g = f.at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            for c in 0..3 { let v = d[y * w + x][c] * g[c]; lo[c] = lo[c].min(v); hi[c] = hi[c].max(v); }
        } }
        for c in 0..3 { assert!(hi[c] / lo[c] < 1.03, "channel {c}: {} .. {}", lo[c], hi[c]); }
        // the colours keep their own levels: the gain only removes the pattern
        assert!(lo[1] > 2.5 * hi[0] && lo[1] > lo[2], "{lo:?} {hi:?}");
        // outside the window the gain stays finite and smooth
        let g = f.at(0.0, 0.0);
        assert!(g.iter().all(|v| v.is_finite() && *v >= GAIN_MIN && *v <= GAIN_MAX), "{g:?}");
    }

    /// A recording whose window edges bow outwards by `bow` pixels in the middle and are turned by `slope` (rise over run), 1200 x 800 pixels.
    fn bowed(bow: f32, slope: f32) -> (Vec<[f32; 3]>, usize, usize) {
        let (w, h) = (1200usize, 800usize);
        let mut d = vec![[0.004f32; 3]; w * h];
        for y in 0..h { for x in 0..w {
            let (tx, ty) = ((x as f32 - 600.0) / 500.0, (y as f32 - 400.0) / 300.0);
            // the edges: x within +-500 and y within +-300 of the middle, each moved by a parabola of its own axis
            let (top, bottom) = (100.0 - bow * (1.0 - tx * tx) + slope * (x as f32 - 600.0), 700.0 + bow * (1.0 - tx * tx) + slope * (x as f32 - 600.0));
            let (left, right) = (100.0 - bow * (1.0 - ty * ty), 1100.0 + bow * (1.0 - ty * ty));
            if (y as f32) >= top && (y as f32) < bottom && (x as f32) >= left && (x as f32) < right { d[y * w + x] = [0.05, 0.17, 0.13]; }
        } }
        (d, w, h)
    }

    #[test]
    fn measures_the_bow_and_the_slope_of_the_window_edges() {
        // barrel: every edge bulges outwards by 6 px in the middle (0.6 % of the 1000 px edge, 1 % of the 600 px edge)
        let (d, w, h) = bowed(6.0, 0.0);
        let g = make_from(&d, w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field").info.measure.geometry.expect("geometry");
        assert!((g.bow[0] - 0.6).abs() < 0.15 && (g.bow[2] - 0.6).abs() < 0.15, "{:?}", g.bow);
        assert!((g.bow[1] - 1.0).abs() < 0.25 && (g.bow[3] - 1.0).abs() < 0.25, "{:?}", g.bow);
        assert!(g.distortion() > 0.5 && g.rotation().abs() < 0.1, "{g:?}");
        // pincushion has the opposite sign
        let (d, w, h) = bowed(-6.0, 0.0);
        let g = make_from(&d, w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field").info.measure.geometry.expect("geometry");
        assert!(g.distortion() < -0.5, "{g:?}");
        // straight edges and a slope of 0.01: both horizontal edges are turned by 0.57 degrees clockwise
        let (d, w, h) = bowed(0.0, 0.01);
        let g = make_from(&d, w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field").info.measure.geometry.expect("geometry");
        assert!(g.distortion().abs() < 0.1, "{g:?}");
        assert!((g.angle[0] - 0.573).abs() < 0.05 && (g.angle[2] - 0.573).abs() < 0.05, "{:?}", g.angle);
        assert!(g.convergence()[0] < 0.05);
    }

    /// A recording whose window is a trapezium: the top and bottom edges have the slopes `st` and `sb` and the left and right ones `sl` and `sr`
    /// (the pixels a vertical edge moves sideways per pixel down), and the light inside it falls off a little to the right.
    fn trapezium(st: f32, sb: f32, sl: f32, sr: f32) -> (Vec<[f32; 3]>, usize, usize) {
        let (w, h) = (1200usize, 800usize);
        let mut d = vec![[0.004f32; 3]; w * h];
        for y in 0..h { for x in 0..w {
            let (dx, dy) = (x as f32 - 600.0, y as f32 - 400.0);
            let (top, bottom) = (100.0 + st * dx, 700.0 + sb * dx);
            let (left, right) = (100.0 + sl * dy, 1100.0 + sr * dy);
            // the edges are blurred over about four pixels, as an edge photographed is, so that it can be found to a fraction of a pixel
            let ramp = |v: f32| (v / 4.0 + 0.5).clamp(0.0, 1.0);
            let cover = ramp(y as f32 + 0.5 - top) * ramp(bottom - y as f32 - 0.5) * ramp(x as f32 + 0.5 - left) * ramp(right - x as f32 - 0.5);
            let g = (1.0 - 0.1 * (x as f32 / w as f32)) * cover;
            d[y * w + x] = [0.004 + 0.046 * g, 0.004 + 0.166 * g, 0.004 + 0.126 * g];
        } }
        (d, w, h)
    }

    /// `data` seen through the perspective `p` (the way the lens pass does it).
    fn warped(data: &[[f32; 3]], w: usize, h: usize, p: Homography) -> Vec<[f32; 3]> {
        let mut warp = lightcraft_pipeline::optics::Warp::identity(w as f64, h as f64);
        (warp.persp, warp.persp_inv) = (p, p.inverse().expect("invertible"));
        crate::lens::resample(data, w, h, &warp, 4)
    }

    #[test]
    fn the_keystone_makes_the_edges_of_the_window_parallel_again() {
        // the top edge falls 0.004 and the bottom edge rises 0.002 per pixel to the right: 0.34 degrees out of parallel; the left and right edges
        // lean 0.003 and -0.001: 0.23 degrees
        let (d, w, h) = trapezium(0.004, -0.002, 0.003, -0.001);
        let f = make_from(&d, w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field");
        let g = f.info.measure.geometry.clone().expect("geometry");
        let c = g.convergence();
        assert!((c[0] - 0.344).abs() < 0.06 && (c[1] - 0.229).abs() < 0.06, "{c:?}");
        let p = g.keystone(f.info.measure.window, w as f32 / h as f32).expect("a keystone");
        let after = warped(&d, w, h, p);
        let g2 = make_from(&after, w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field").info.measure.geometry.expect("geometry");
        let c2 = g2.convergence();
        assert!(c2[0] < 0.06 && c2[1] < 0.06, "after: {c2:?} before {c:?}");
        // it does not turn the window: the mean turn stays where it was
        assert!((g2.rotation() - g.rotation()).abs() < 0.06, "{} against {}", g2.rotation(), g.rotation());
        // the other way round: a wrong sign would double the error instead of removing it
        let (d, w, h) = trapezium(-0.003, 0.003, -0.002, 0.002);
        let f = make_from(&d, w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field");
        let g = f.info.measure.geometry.clone().expect("geometry");
        let p = g.keystone(f.info.measure.window, w as f32 / h as f32).expect("a keystone");
        let g2 = make_from(&warped(&d, w, h, p), w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field").info.measure.geometry.expect("geometry");
        assert!(g2.convergence()[0] < 0.06 && g2.convergence()[1] < 0.06, "{:?} -> {:?}", g.convergence(), g2.convergence());
    }

    #[test]
    fn edges_that_are_parallel_enough_need_no_keystone() {
        let (d, w, h) = trapezium(0.002, 0.002, 0.0, 0.0);
        let f = make_from(&d, w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field");
        let g = f.info.measure.geometry.clone().expect("geometry");
        assert!(g.keystone(f.info.measure.window, w as f32 / h as f32).is_none(), "{:?}", g.convergence());
    }

    #[test]
    fn a_light_field_rectified_with_the_scan_lies_where_the_corrected_light_lies() {
        let (d, w, h) = trapezium(0.004, -0.002, 0.003, -0.001);
        let f = make_from(&d, w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field");
        let p = f.info.measure.geometry.clone().expect("geometry").keystone(f.info.measure.window, w as f32 / h as f32).expect("a keystone");
        let direct = make_from(&warped(&d, w, h, p), w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field");
        let moved = f.rectified(&p);
        // inside the window (away from its edge, where the smoothing makes its own choices) both give the same gain to within half a per cent
        let (gw, gh) = (f.gw, f.gh);
        let mut worst = 0f32;
        for gy in gh / 4..3 * gh / 4 { for gx in gw / 4..3 * gw / 4 { for k in 0..3 {
            worst = worst.max((direct.gain[gy * gw + gx][k] / moved.gain[gy * gw + gx][k] - 1.0).abs());
        } } }
        assert!(worst < 0.005, "{worst}");
    }

    #[test]
    fn a_frame_without_a_holder_has_no_geometry() {
        let (w, h) = (300, 200);
        let f = make_from(&vec![[0.1f32, 0.2, 0.15]; w * h], w, h, &Metadata::default(), "even", "x", SMOOTH_DEFAULT).expect("field");
        assert!(f.info.measure.geometry.is_none());
    }

    #[test]
    fn an_even_recording_gives_a_gain_of_one() {
        let (w, h) = (300, 200);
        let d = vec![[0.1f32, 0.2, 0.15]; w * h];
        let f = make_from(&d, w, h, &Metadata::default(), "even", "x", SMOOTH_DEFAULT).expect("field");
        assert!(f.gain.iter().all(|p| p.iter().all(|v| (v - 1.0).abs() < 1e-3)));
        assert!(f.info.measure.worst() < 0.01 && f.info.measure.verdict() == tr!("vrijwel vlak", "practically even"));
    }

    #[test]
    fn a_dark_recording_uses_the_whole_frame_and_a_black_one_is_refused() {
        let (w, h) = (200, 150);
        let f = make_from(&vec![[0.0f32; 3]; w * h], w, h, &Metadata::default(), "x", "x", SMOOTH_DEFAULT);
        assert!(f.is_err());
        assert!(make_from(&[], 10, 10, &Metadata::default(), "x", "x", 1.5).is_err());
    }

    #[test]
    fn a_fully_lit_strongly_falling_frame_is_corrected_to_the_corners() {
        // no holder at all and a corner 1.5 stops down: the whole frame is lit, nothing may be cut off
        let (w, h) = (600usize, 400usize);
        let d: Vec<[f32; 3]> = (0..w * h).map(|i| { let (dx, dy) = (((i % w) as f32 - 300.0) / 300.0, ((i / w) as f32 - 200.0) / 200.0); let f = 2f32.powf(-1.5 * (dx * dx + dy * dy) / 2.0); [0.1 * f, 0.2 * f, 0.1 * f] }).collect();
        let f = make_from(&d, w, h, &Metadata::default(), "wide", "x", SMOOTH_DEFAULT).expect("field");
        assert!(f.info.measure.lit_share > 0.95, "{}", f.info.measure.lit_share);
        // the gain brings every place to the average, so the corner (1.35 stops down) and the middle end up equal, and the corner is lifted
        let corrected = |u: f32, v: f32| { let (x, y) = ((u * w as f32) as usize, (v * h as f32) as usize); let g = f.at(u, v); d[y * w + x][1] * g[1] };
        let (mid, corner) = (corrected(0.5, 0.5), corrected(0.02, 0.03));
        assert!((corner / mid - 1.0).abs() < 0.05, "middle {mid} corner {corner}");
        assert!(f.at(0.02, 0.03)[1] > 1.5, "the corner must be lifted by more than half a stop: {:?}", f.at(0.02, 0.03));
    }

    #[test]
    fn reduce_averages_exactly() {
        let (w, h) = (7, 5);
        let d: Vec<[f32; 3]> = (0..w * h).map(|i| [i as f32, 1.0, 0.0]).collect();
        let r = reduce(&d, w, h, 7, 5);
        assert_eq!(r, d);
        let r = reduce(&d, w, h, 1, 1);
        assert!((r[0][0] - 17.0).abs() < 1e-4 && (r[0][1] - 1.0).abs() < 1e-6);
        let r = reduce(&d, w, h, 3, 2);
        let total: f32 = r.iter().map(|p| p[0]).sum::<f32>() / 6.0;
        assert!((total - 17.0).abs() < 0.8, "{total}");
    }

    #[test]
    fn a_field_survives_saving_and_loading() {
        let (d, w, h) = recording(0.5);
        let f = make_from(&d, w, h, &Metadata::default(), "koud licht/1", "a.dng", SMOOTH_DEFAULT).expect("field");
        assert_eq!(f.info.name, "koud licht_1");
        let dir = std::env::temp_dir().join(format!("negconvert-lichtveld-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        save_in(&dir, &f).expect("saved");
        assert_eq!(names_in(&dir), vec!["koud licht_1".to_string()]);
        let g = load_in(&dir, "koud licht/1").expect("loaded");
        assert_eq!(g.gain, f.gain);
        assert_eq!(g.lit, f.lit);
        assert_eq!(g.info, f.info);
        assert!(stamp_in(&dir, "koud licht_1") > 0 && stamp_in(&dir, "bestaat niet") == 0);
        // a damaged file is refused, not read
        let file = file_in(&dir, "koud licht_1");
        let mut bytes = std::fs::read(&file).expect("read");
        bytes.truncate(bytes.len() - 7);
        std::fs::write(&file, bytes).expect("write");
        assert!(load_in(&dir, "koud licht_1").is_err());
        delete_in(&dir, "koud licht_1").expect("deleted");
        assert!(names_in(&dir).is_empty() && load_in(&dir, "koud licht_1").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_field_is_kept_with_the_film_and_found_there_whoever_is_logged_in() {
        let (d, w, h) = recording(0.5);
        let f = make_from(&d, w, h, &Metadata::default(), "Film 33 koud", "a.dng", SMOOTH_DEFAULT).expect("field");
        let root = std::env::temp_dir().join(format!("negconvert-filmveld-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (film, library, other_login) = (film_subdir(&root.join("Film_33")), root.join("login-a"), root.join("login-b"));
        assert!(film.ends_with("Film_33/lichtveld"));
        // made while the film is open: it lies with the film and in the library
        let kept = save_to(Some(&film), Some(&library), &f).expect("saved");
        assert!(kept.starts_with(&film) && file_in(&library, "Film 33 koud").is_file());
        // another login (an empty library of its own) finds it with the film
        assert_eq!(names_from(Some(&film), Some(&other_login)), vec!["Film 33 koud".to_string()]);
        assert_eq!(load_from(Some(&film), Some(&other_login), "Film 33 koud").expect("found").gain, f.gain);
        assert!(stamp_from(Some(&film), Some(&other_login), "Film 33 koud") > 0);
        // without the film it is not found there, and a library that cannot be read is no trouble for the film
        assert!(load_from(None, Some(&other_login), "Film 33 koud").is_err());
        assert!(save_to(Some(&film), None, &f).is_ok());
        // the film's own field wins over a library field of the same name
        let (d2, _, _) = recording(0.9);
        let g = make_from(&d2, w, h, &Metadata::default(), "Film 33 koud", "b.dng", SMOOTH_DEFAULT).expect("field");
        save_in(&library, &g).expect("saved");
        assert_eq!(load_from(Some(&film), Some(&library), "Film 33 koud").expect("found").gain, f.gain);
        assert_eq!(load_from(None, Some(&library), "Film 33 koud").expect("found").gain, g.gain);
        // a field that lies only in the library goes to the film when asked, once
        let film2 = film_subdir(&root.join("Film_34"));
        assert_eq!(copy_to_film_from(Some(&film2), Some(&library), "Film 33 koud").expect("copied"), Some(file_in(&film2, "Film 33 koud")));
        assert_eq!(copy_to_film_from(Some(&film2), Some(&library), "Film 33 koud").expect("again"), None);
        assert_eq!(copy_to_film_from(Some(&film2), Some(&library), "bestaat niet").expect("none"), None);
        assert_eq!(copy_to_film_from(None, Some(&library), "Film 33 koud").expect("no film"), None);
        // each name once
        assert_eq!(names_from(Some(&film2), Some(&library)), vec!["Film 33 koud".to_string()]);
        // wiping goes from both; one that is nowhere is an error
        delete_from(Some(&film), Some(&library), "Film 33 koud").expect("deleted");
        assert!(load_from(Some(&film), Some(&library), "Film 33 koud").is_err());
        assert!(delete_from(Some(&film), Some(&library), "Film 33 koud").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn check_refuses_another_shape_and_another_camera() {
        let (d, w, h) = recording(0.4);
        let mut meta = Metadata::default();
        meta.make = Some("SONY".into()); meta.model = Some("ILCE-7CR".into()); meta.lens_model = Some("FE 90mm".into()); meta.f_number = Some(8.0);
        let f = make_from(&d, w, h, &meta, "t", "x", SMOOTH_DEFAULT).expect("field");
        assert_eq!(camera_of(&meta), "SONY ILCE-7CR");
        assert_eq!(f.check(1200, 800, &meta), Ok(None), "the same shape at another size fits");
        assert!(f.check(800, 1200, &meta).is_err(), "portrait against landscape");
        assert!(f.check(1200, 700, &meta).is_err());
        let mut other = meta.clone();
        other.model = Some("DC-S5M2".into()); other.make = Some("Panasonic".into());
        assert!(f.check(1200, 800, &other).is_err(), "another camera");
        let mut stopped = meta.clone();
        stopped.f_number = Some(16.0);
        let warn = f.check(1200, 800, &stopped).expect("fits").expect("warns");
        assert!(warn.contains("f/8") && warn.contains("f/16"), "{warn}");
    }

    #[test]
    fn the_report_and_the_map_are_there() {
        let (d, w, h) = recording(0.6);
        let f = make_from(&d, w, h, &Metadata::default(), "t", "x", SMOOTH_DEFAULT).expect("field");
        let t = f.info.measure.report();
        assert!(t.lines().count() >= 9 && !t.contains("NaN") && !t.contains("inf"), "{t}");
        let (mw, mh, rgb) = f.heatmap(0.4, 2);
        assert_eq!((mw, mh, rgb.len()), (f.gw * 2, f.gh * 2, f.gw * 2 * f.gh * 2 * 3));
        // the middle is greenish, the corner of the window is bluer than the middle
        let px = |x: usize, y: usize| { let i = (y * mw + x) * 3; [rgb[i] as i32, rgb[i + 1] as i32, rgb[i + 2] as i32] };
        let (mid, corner) = (px(mw / 2, mh / 2), px(mw * 12 / 100, mh * 16 / 100));
        assert!(corner[2] > mid[2] && corner[1] < mid[1] + 5, "{mid:?} {corner:?}");
    }
}
