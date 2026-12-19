//! Copying the settings of one negative to others: to the whole film or to one picture, a group of settings at a time (so that, say,
//! only "Horizontaal spiegelen" and "Draaien" go along, or the whole look of a negative but not its picture area).
//!
//! A group is a list of the names the settings have in the settings file (the JSON keys of [`crate::Settings`]); copying goes through
//! that, so a new setting only has to be named in a group below, and a test makes sure that none is forgotten.
use crate::Settings;

/// A group of settings that go together when copying.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: &'static str,
    /// What is in it, for the window.
    pub about: &'static str,
    /// The same two in English.
    pub name_en: &'static str,
    pub about_en: &'static str,
    /// The settings file names of what belongs to it.
    pub keys: &'static [&'static str],
    /// Whether the window has it ticked at first. What belongs to one picture (the picture area, the repaired spots, the selections of
    /// burn and dodge) is not.
    pub standard: bool,
}

impl Group {
    /// The name and the explanation in the language of now.
    pub fn title(&self) -> &'static str { if crate::english() { self.name_en } else { self.name } }
    pub fn explain(&self) -> &'static str { if crate::english() { self.about_en } else { self.about } }
}

/// The groups, in the order of the window.
pub const GROUPS: [Group; 12] = [
    Group { name: "Spiegelen en draaien", about: "Horizontaal spiegelen en draaien", name_en: "Mirror and rotate", about_en: "Mirror horizontally and rotate", keys: &["flip", "rot"], standard: true },
    Group { name: "Lenscorrectie", about: "Lens van de scan, kleurfout", name_en: "Lens correction", about_en: "Scanning lens, color fringing", keys: &["lens_on", "lens", "lens_ca"], standard: true },
    Group { name: "Lichtveld", about: "Het lichtveld (flatfield) van de film", name_en: "Light field", about_en: "The film's light field (flat field)", keys: &["flat", "keystone"], standard: true },
    Group { name: "Film en uitvoer", about: "Preset, tooncurve, gradatie (ook of zwart en wit vastliggen), zwartclip en witclip, meetrand, filmbasis, en of de PSD met lagen wordt geschreven", name_en: "Film and output", about_en: "Preset, tone curve, grade (and whether black and white are fixed), black and white clip, measuring border, film base, and whether the PSD gets layers", keys: &["preset", "gray", "tone", "paper_gamma", "paper_soft", "detail_middle", "grade", "fixed_ends", "gamma_grade", "white_clip", "black_clip", "border", "film_base", "mono", "format_ratio", "dodge_layers"], standard: true },
    Group { name: "Licht en toon", about: "Belichting, helderheid, contrast, schaduwen, lichten, witten, zwarten, fade, glow, soft highs en lows, zwartniveau, Salgado, McCullin, Adams", name_en: "Light and tone", about_en: "Exposure, brightness, contrast, darks, lights, whites, blacks, fade, glow, soft highs and lows, black level, Salgado, McCullin, Adams", keys: &["exposure", "brightness", "contrast", "darks", "lights", "whites", "blacks", "salgado", "mccullin", "adams", "fade", "glow", "soft_highs", "soft_lows", "black_level"], standard: true },
    Group { name: "Zones", about: "De zonesschuiven en hun veer", name_en: "Zones", about_en: "The zone sliders and their feather", keys: &["zones", "zone_feather"], standard: true },
    Group { name: "Digitale foto", about: "Ontwikkeling, witbalans, waar het grijs uit komt en de kleurfilters", name_en: "Digital photo", about_en: "Development, white balance, what the grey is made from and the color filters", keys: &["develop", "wb_mode", "wb_kelvin", "wb_tint", "grey_from", "filter_hue", "filter_strength", "filter_light", "mix", "wb", "auto_neutral", "temp", "tint", "saturation", "look", "presat", "mids", "highs", "highs_range", "lows", "lows_range"], standard: true },
    Group { name: "Haze, texture en clarity", about: "Haze, texture, clarity en korrel sparen", name_en: "Haze, texture and clarity", about_en: "Haze, texture, clarity and sparing grain", keys: &["haze", "texture", "clarity", "grain_spare"], standard: true },
    Group { name: "Detail", about: "Lokaal contrast en verscherpen", name_en: "Detail", about_en: "Local contrast and sharpening", keys: &["local_contrast", "local_radius", "sharpen", "sharpen_radius", "sharpen_detail", "sharpen_masking"], standard: true },
    Group { name: "Stof en haren (automatisch)", about: "De gevoeligheid van de automatische stof- en haarverwijdering", name_en: "Dust and hairs (automatic)", about_en: "The sensitivity of the automatic removal of dust and hairs", keys: &["dust", "hair"], standard: true },
    Group { name: "Kader", about: "Het kader (de uitsnede), de zwarte filmrand en strook van twee: bij een ander negatief meestal onjuist", name_en: "Frame", about_en: "The frame (the crop), the black film edge and strip of two: mostly wrong on another negative", keys: &["crop", "edge", "right"], standard: false },
    Group { name: "Plekjes en selecties", about: "De handmatig herstelde plekjes en de selecties van Burn & Dodge: ze horen bij één foto", name_en: "Spots and selections", about_en: "The hand-repaired spots and the Burn & Dodge selections: they belong to one picture", keys: &["spots", "dodge"], standard: false },
];

/// Settings that are not copied at all: what to write is not kept per negative (the export asks for it). Named here so that the
/// test that every setting is in a group or in this list can tell them from a forgotten one.
#[cfg(test)]
pub const NOT_COPIED: [&str; 8] = ["digital", "psd", "tiff", "tiff_packing", "tiff_gray", "dng", "jpg", "jpg_quality"];

/// The flags of the groups that are ticked at first.
pub fn standard_groups() -> Vec<bool> { GROUPS.iter().map(|g| g.standard).collect() }

/// Copies the groups of `from` that are `on` (as many flags as [`GROUPS`]) into `to`; the rest of `to` stays as it is. Returns how
/// many settings differ afterwards, 0 when `to` already had them.
pub fn copy_settings(from: &Settings, to: &mut Settings, on: &[bool]) -> usize {
    let (Ok(serde_json::Value::Object(src)), Ok(serde_json::Value::Object(mut dst))) = (serde_json::to_value(from), serde_json::to_value(&*to)) else { return 0 };
    let mut changed = 0;
    for (group, _) in GROUPS.iter().zip(on).filter(|(_, on)| **on) {
        for key in group.keys {
            let Some(value) = src.get(*key) else { continue };
            if dst.get(*key) != Some(value) { changed += 1; }
            dst.insert((*key).to_string(), value.clone());
        }
    }
    if let Ok(copied) = serde_json::from_value::<Settings>(serde_json::Value::Object(dst)) { *to = copied; } else { return 0; }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_group_has_its_name_and_explanation_in_both_languages() {
        for g in GROUPS { assert!(!g.name.is_empty() && !g.about.is_empty() && !g.name_en.is_empty() && !g.about_en.is_empty(), "{}", g.name); }
        // the language of a test run is the default: Dutch, as the command line has it
        assert_eq!((GROUPS[0].title(), GROUPS[0].explain()), (GROUPS[0].name, GROUPS[0].about));
        assert_eq!(crate::decimals("1.5".into()), "1,5");
        assert_eq!((crate::tr!("Uit", "Off"), crate::trf!("{} van {n}", "{} of {n}", 1, n = 2)), ("Uit", "1 van 2".to_string()));
    }

    #[test]
    fn every_setting_is_in_a_group_or_is_named_as_not_copied_and_none_twice() {
        let all: std::collections::BTreeSet<String> = match serde_json::to_value(Settings::default()) { Ok(serde_json::Value::Object(m)) => m.keys().cloned().collect(), _ => panic!("settings are an object") };
        let mut seen = std::collections::BTreeMap::new();
        for g in GROUPS { for k in g.keys { assert!(seen.insert(*k, g.name).is_none(), "{k} is in two groups"); } }
        for k in NOT_COPIED { assert!(seen.insert(k, "niet gekopieerd").is_none(), "{k} is in a group and not copied"); }
        for k in &all { assert!(seen.contains_key(k.as_str()), "the setting '{k}' is in no group of copy.rs: put it in one, or name it as not copied"); }
        for k in seen.keys() { assert!(all.contains(*k), "'{k}' is no setting (any more)"); }
    }

    fn picture() -> Settings {
        Settings { flip: false, rot: 1, exposure: 0.7, haze: 30.0, clarity: 25.0, lens_on: false, edge: 5.0, crop: Some(crate::Crop { cx: 10.0, cy: 20.0, cw: 300.0, ch: 200.0, theta: 0.01 }), spots: vec![crate::Spot::new(5.0, 6.0, 3.0, 1.0)], ..Settings::default() }
    }

    #[test]
    fn only_the_ticked_groups_go_along_and_the_rest_of_the_other_negative_stays() {
        let from = picture();
        let mut to = Settings { exposure: -0.3, sharpen: 80.0, ..Settings::default() };
        // only mirror and turn
        let mut on = vec![false; GROUPS.len()];
        on[0] = true;
        let changed = copy_settings(&from, &mut to, &on);
        assert_eq!(changed, 2, "flip and rot differ");
        assert!(!to.flip && to.rot == 1, "mirror and turn are copied");
        assert!(to.exposure == -0.3 && to.sharpen == 80.0 && to.haze == 0.0 && to.crop.is_none(), "nothing else is touched");
        // the same again changes nothing
        assert_eq!(copy_settings(&from, &mut to, &on), 0);
    }

    #[test]
    fn the_standard_groups_leave_the_picture_area_the_spots_and_the_selections_alone() {
        let from = picture();
        let mut to = Settings::default();
        copy_settings(&from, &mut to, &standard_groups());
        assert!(to.exposure == 0.7 && to.haze == 30.0 && to.clarity == 25.0 && !to.lens_on && !to.flip, "the look goes along");
        assert!(to.crop.is_none() && to.spots.is_empty() && to.edge == Settings::default().edge, "what belongs to one picture does not");
        // ticked by hand, they do go
        let mut everything = vec![true; GROUPS.len()];
        let mut other = Settings::default();
        copy_settings(&from, &mut other, &everything);
        assert!(other.crop == from.crop && other.spots == from.spots && other.edge == 5.0);
        // and with nothing ticked nothing happens
        everything.iter_mut().for_each(|b| *b = false);
        let mut untouched = Settings::default();
        assert_eq!(copy_settings(&from, &mut untouched, &everything), 0);
        assert_eq!(untouched, Settings::default());
    }

    #[test]
    fn settings_that_are_not_exported_per_negative_are_never_copied() {
        let from = Settings { psd: false, tiff: true, ..Settings::default() };
        let mut to = Settings::default();
        copy_settings(&from, &mut to, &vec![true; GROUPS.len()]);
        assert!(to.psd && !to.tiff, "the choice of what to write is not part of a copy");
    }
}
