//! The language of the window and of the messages that show in it: Dutch (the default) or English. It is chosen on the tab
//! "Instellingen" / "Settings" and kept in `~/.config/negconvert/taal`. The command line stays Dutch.
//!
//! Every text stands twice next to each other where it is used, Dutch first: `tr!("Uit", "Off")` for a fixed text and
//! `trf!("{n} negatieven", "{n} negatives")` for one with values filled in. The compiler checks that both can take the same values.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    Dutch,
    English,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_language(language: Language) { ENGLISH.store(language == Language::English, Ordering::Relaxed); }

/// Whether the texts are English now.
pub fn english() -> bool { ENGLISH.load(Ordering::Relaxed) }

pub fn language() -> Language { if english() { Language::English } else { Language::Dutch } }

/// A text with numbers in it as the language writes them: in Dutch every point becomes a decimal comma.
pub fn decimals(text: String) -> String { if english() { text } else { text.replace('.', ",") } }

fn language_file() -> Option<PathBuf> { std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("negconvert").join("taal")) }

/// The language as it was chosen last; Dutch when nothing was chosen.
pub fn load_language() -> Language {
    match language_file().and_then(|f| std::fs::read_to_string(f).ok()) {
        Some(t) if t.trim() == "en" => Language::English,
        _ => Language::Dutch,
    }
}

/// Keeps the chosen language for the next time the window is opened.
pub fn save_language(language: Language) -> Result<(), String> {
    let Some(file) = language_file() else { return Ok(()) };
    if let Some(dir) = file.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
    std::fs::write(file, if language == Language::English { "en\n" } else { "nl\n" }).map_err(|e| e.to_string())
}

/// A fixed text in the language of now: `tr!("Dutch", "English")`.
#[macro_export]
macro_rules! tr {
    ($nl:literal, $en:literal $(,)?) => {
        if $crate::english() { $en } else { $nl }
    };
}

/// A text with values filled in, as `format!` does it: `trf!("Dutch {x}", "English {x}")`, or with the values after both texts.
#[macro_export]
macro_rules! trf {
    ($nl:literal, $en:literal $($rest:tt)*) => {
        if $crate::english() { format!($en $($rest)*) } else { format!($nl $($rest)*) }
    };
}
