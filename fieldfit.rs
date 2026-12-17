//! Does the light field belong to this scan?
//!
//! A light field is the recording of the light with the holder in it, and the holder is put back a little differently every time it is taken
//! out: it stands somewhat to one side, or turned. A field from another placement then lies beside the scan, most of all along the edge of the
//! window. The scan shows the opening of the holder round the film (the dark holder is the only thing darker than any film), so it can be
//! compared with the opening in the recording: where its middle lies, how big it is, how far it is turned.
//!
//! The middle of the window is compared, not its edges: the field's window is found on a coarse grid and lies a little inside the true edge on
//! every side, which leaves the middle where it is.
use crate::{decimals, flatfield::LightField};

/// How far the middle of the window may lie from where the field has it, as a share of the long side of the picture (1 % is about a millimetre
/// on a holder of 88 mm). Measured on 214 negatives of 9 films: the middle found for the frames of one film differs 0.3 to 0.85 % from that film's
/// median (a dark picture edge can hide the holder's left or right edge for a part), so the limit lies above that; the holder put back for another
/// film lay 2 to 3 % off.
pub const SHIFT_LIMIT: f32 = 1.5;
/// How far the window may be turned against the field's, in degrees. Only the top and bottom edges count: those of one film differ 0.01° in
/// turn from frame to frame (the left and right edges 0.1 to 0.4°, a dark picture edge hides them), and the holder put back for another film
/// stood 0.3 to 0.9° otherwise.
pub const TURN_LIMIT: f32 = 0.3;
/// How much bigger or smaller (share of the long side) the window may be than the field's. Putting the holder back does not change its size; the
/// coarse grid the field's window is found on makes it about 1.5 % smaller than the scan's (measured on the same placement), so this only catches
/// another holder, or another mask in it.
pub const SIZE_LIMIT: f32 = 3.0;

/// The window of the holder on a scan against the one in a light field (scan minus field).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldFit {
    /// The middle of the window, to the right and downwards, in pixels of the scan.
    pub shift: [f32; 2],
    /// How much wider and higher the window is, as shares of the long side of the picture (per cent).
    pub size: [f32; 2],
    /// How far the window is turned (degrees, clockwise); None when the scan does not show its top and bottom edges well enough to tell.
    pub turn: Option<f32>,
    /// The long side of the scan in pixels, to put the shift in shares.
    pub long: usize,
}

impl FieldFit {
    /// The shift of the middle as a share of the long side (per cent).
    pub fn shift_share(&self) -> f32 { self.shift[0].hypot(self.shift[1]) / self.long.max(1) as f32 * 100.0 }

    /// Whether the scan lies where the field does.
    pub fn is_off(&self) -> bool {
        self.shift_share() > SHIFT_LIMIT || self.turn.is_some_and(|t| t.abs() > TURN_LIMIT) || self.size[0].abs().max(self.size[1].abs()) > SIZE_LIMIT
    }

    fn number(v: f32, digits: usize) -> String { decimals(format!("{v:.digits$}")) }

    /// What differs by more than it may, in words, one part for each thing.
    fn parts(&self) -> Vec<String> {
        let n = |v: f32, d: usize| Self::number(v, d);
        let mut parts = Vec::new();
        if self.shift_share() > SHIFT_LIMIT {
            let (dx, dy) = (n(self.shift[0].abs(), 0), n(self.shift[1].abs(), 0));
            let right = if self.shift[0] >= 0.0 { tr!("naar rechts", "to the right") } else { tr!("naar links", "to the left") };
            let down = if self.shift[1] >= 0.0 { tr!("naar beneden", "downwards") } else { tr!("naar boven", "upwards") };
            parts.push(trf!("het midden ligt {dx} px {right} en {dy} px {down}", "the middle lies {dx} px {right} and {dy} px {down}"));
        }
        if let Some(t) = self.turn.filter(|t| t.abs() > TURN_LIMIT) {
            let (turn, way) = (n(t.abs(), 2), if t >= 0.0 { tr!("kloksgewijs", "clockwise") } else { tr!("tegen de klok in", "anticlockwise") });
            parts.push(trf!("het is {turn}° {way} gedraaid", "it is turned {turn}° {way}"));
        }
        if self.size[0].abs().max(self.size[1].abs()) > SIZE_LIMIT {
            let (sw, sh) = (n(self.size[0], 1), n(self.size[1], 1));
            parts.push(trf!("het is {sw} % in de breedte en {sh} % in de hoogte (van de lange zijde) anders van maat: een andere houder of een ander masker", "it differs {sw} % in width and {sh} % in height (of the long side) in size: another holder or another mask"));
        }
        parts
    }

    /// The warning for a scan that does not lie on its light field; None when it does.
    pub fn warning(&self) -> Option<String> {
        let parts = self.parts();
        (!parts.is_empty()).then(|| trf!("let op, het lichtveld past niet bij deze scan: het venster van de houder ligt anders dan in de opname van het licht ({}); maak een nieuw lichtveld voor deze film (is de houder opnieuw geplaatst?)",
            "attention, the light field does not fit this scan: the window of the holder lies differently than in the recording of the light ({}); make a new light field for this film (was the holder put back?)", parts.join(", ")))
    }

    /// What is said when all is well.
    pub fn fine(&self) -> String {
        let off = Self::number(self.shift[0].hypot(self.shift[1]), 0);
        match self.turn {
            Some(t) => trf!("Het venster van de houder op deze scan ligt op dat van het lichtveld: het midden {} px ver, {}° gedraaid.", "The window of the holder on this scan lies on the light field's: the middle {} px off, turned {}°.", off, Self::number(t.abs(), 2)),
            None => trf!("Het venster van de houder op deze scan ligt op dat van het lichtveld: het midden {} px ver.", "The window of the holder on this scan lies on the light field's: the middle {} px off.", off),
        }
    }
}

/// The window of the holder in the scan data `w` x `h`, as (left, right, top, bottom) in pixels and the turn in degrees (clockwise, from the top
/// and bottom edges: the left and right ones are too often hidden by a dark picture edge); None when the holder's opening is not found (a scan
/// with no dark holder in it). The turn is None when neither the top nor the bottom edge could be followed.
pub fn holder_window(data: &[[f32; 3]], w: usize, h: usize) -> Option<([f32; 4], Option<f32>)> {
    let e = crate::window_edges(data, w, h)?;
    let horizontal: Vec<f32> = [e.turn[0], e.turn[2]].into_iter().flatten().collect();
    let turn = (!horizontal.is_empty()).then(|| (horizontal.iter().sum::<f32>() / horizontal.len() as f32).to_degrees());
    // preview pixels (a fifth) to pixels
    Some(([e.rect[0] * 5.0, e.rect[1] * 5.0, e.rect[2] * 5.0, e.rect[3] * 5.0], turn))
}

/// Compares the window of the holder in a scan (`w` x `h` pixels) with the one in the light field.
pub fn check(data: &[[f32; 3]], w: usize, h: usize, field: &LightField) -> Option<FieldFit> {
    let ([l, r, t, b], turn) = holder_window(data, w, h)?;
    let m = field.info.measure.window;
    let long = w.max(h);
    let (fl, ft, fr, fb) = (m[0] * w as f32, m[1] * h as f32, m[2] * w as f32, m[3] * h as f32);
    if !(fr - fl > 1.0 && fb - ft > 1.0) { return None; }
    Some(FieldFit {
        shift: [(l + r) / 2.0 - (fl + fr) / 2.0, (t + b) / 2.0 - (ft + fb) / 2.0],
        size: [((r - l) - (fr - fl)) / long as f32 * 100.0, ((b - t) - (fb - ft)) / long as f32 * 100.0],
        // the field's own turn from the same two edges
        turn: turn.zip(field.info.measure.geometry.as_ref()).map(|(t, g)| t - (g.angle[0] + g.angle[2]) / 2.0),
        long,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flatfield;

    fn fit(shift: [f32; 2], size: [f32; 2], turn: f32) -> FieldFit { FieldFit { shift, size, turn: Some(turn), long: 9000 } }

    /// A recording or scan: a lit window of `ww` x `wh` pixels (a little texture inside) with its middle at `(cx, cy)`, turned `turn` degrees
    /// clockwise, on the dark holder; the edges blurred over about four pixels.
    fn picture(w: usize, h: usize, cx: f32, cy: f32, ww: f32, wh: f32, turn: f32) -> Vec<[f32; 3]> {
        let (s, c) = (turn.to_radians().sin(), turn.to_radians().cos());
        let ramp = |v: f32| (v / 4.0 + 0.5).clamp(0.0, 1.0);
        (0..w * h).map(|i| {
            let (dx, dy) = ((i % w) as f32 + 0.5 - cx, (i / w) as f32 + 0.5 - cy);
            // into the window's own axes
            let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
            let inside = ramp(ww / 2.0 - u.abs()) * ramp(wh / 2.0 - v.abs());
            let texture = 1.0 + 0.1 * (((i.wrapping_mul(2_654_435_761) >> 9) % 100) as f32 / 100.0 - 0.5);
            let g = 0.004 + 0.166 * inside * texture;
            [g * 0.3, g, g * 0.75]
        }).collect()
    }

    #[test]
    fn a_scan_of_the_same_placement_fits_the_field_and_one_with_the_holder_moved_does_not() {
        use crate::flatfield::make_from;
        let (w, h) = (1500usize, 1000usize);
        let rec = picture(w, h, 750.0, 500.0, 1200.0, 800.0, 0.1);
        let field = make_from(&rec, w, h, &lightcraft_meta::Metadata::default(), "t", "x", flatfield::SMOOTH_DEFAULT).expect("field");
        // the same placement: all is well
        let same = check(&picture(w, h, 750.0, 500.0, 1200.0, 800.0, 0.1), w, h, &field).expect("a fit");
        assert!(!same.is_off(), "{same:?}");
        // the holder put back 45 pixels to the side and 20 down (3.4 % of the long side)
        let moved = check(&picture(w, h, 795.0, 520.0, 1200.0, 800.0, 0.1), w, h, &field).expect("a fit");
        assert!(moved.is_off() && (moved.shift[0] - 45.0).abs() < 8.0 && (moved.shift[1] - 20.0).abs() < 8.0, "{moved:?}");
        // turned 0.7 degree
        let turned = check(&picture(w, h, 750.0, 500.0, 1200.0, 800.0, 0.8), w, h, &field).expect("a fit");
        assert!(turned.is_off() && (turned.turn.expect("a turn") - 0.7).abs() < 0.2, "{turned:?}");
        // another mask in the holder: a window a tenth smaller
        let smaller = check(&picture(w, h, 750.0, 500.0, 1050.0, 700.0, 0.1), w, h, &field).expect("a fit");
        assert!(smaller.is_off(), "{smaller:?}");
        assert!(moved.warning().is_some() && same.warning().is_none());
    }

    #[test]
    fn a_window_where_the_field_has_it_is_fine_and_one_beside_it_is_not() {
        assert!(!fit([20.0, -15.0], [0.5, -0.4], 0.1).is_off());
        assert!(fit([200.0, 0.0], [0.0, 0.0], 0.0).is_off(), "2.2 % to the side");
        assert!(!fit([120.0, 0.0], [0.0, 0.0], 0.0).is_off(), "1.3 % is within what a dark picture edge does to the left and right edges");
        assert!(!FieldFit { shift: [0.0, 0.0], size: [0.0, 0.0], turn: None, long: 9000 }.is_off(), "no turn known, none to complain about");
        assert!(fit([0.0, 0.0], [0.0, 0.0], 0.45).is_off(), "turned 0.45 degree");
        assert!(fit([0.0, 0.0], [4.0, 0.0], 0.0).is_off(), "4 % wider");
        assert!(fit([20.0, 0.0], [0.0, 0.0], 0.1).warning().is_none());
        let w = fit([-200.0, 60.0], [0.0, 0.0], -0.5).warning().expect("a warning");
        assert!(w.contains("200") && w.contains("60"), "{w}");
    }
}
