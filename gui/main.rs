//! negconvert-gui: open a folder with scanned negatives, look at each converted result, adjust it (also the picture
//! area, by hand), and convert one negative or the whole film to PSD. All the work is done by the `negconvert` library.
use eframe::egui;
use negconvert::{tr, trf, decimals, Language, load_sections, save_sections, COPY_GROUPS, copy_settings, standard_copy_groups, ClipField, clip_field, clip_field_from_flags, ZoneField, ZONE_COLORS, ZONE_ROMAN, ZONES, zone_field, zone_grid, zone_lightness, Region, Overlay, FilmInfo, GearHistory, load_film_info, save_film_info, load_history, remember_gear, add_spots, ensure_thumb, read_thumb, shrink_rgb, write_thumb, THUMB_EDGE, Crop, Measured, Settings, Spot, convert_file, convert_file_version, free_version, versioned, GRADES, DEFAULT_GRADE, advised_grade, grade_index, grade_name, parse_grade, outputs_of, cutout, cutout_to_preview, cutout_to_scan, auto_border, film_files, find_dust, load_settings, load_with, lens_names, overview, preview_to_cutout, psd_path, measure_cut, render_with, save_settings, scan_to_cutout, tone_names};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;

const PREVIEW_EDGE: usize = 3000;
/// The long edge of the quick preview shown while a tone slider is dragged: a fraction of the work of the full one, so that the
/// picture follows the slider; the full one is asked for when the slider is let go.
const DRAFT_EDGE: usize = 1200;
/// A slider that changes the tone of the picture was being dragged in this frame (read, and cleared, at the end of the frame).
static SLIDER_HELD: AtomicBool = AtomicBool::new(false);
/// The sliders being drawn are about detail (haze, texture, clarity, sharpening): a reduced picture shows them wrongly, so they get no
/// quick preview.
static FINE_SECTION: AtomicBool = AtomicBool::new(false);
/// A slider about detail was being dragged in this frame (read, and cleared, at the end of the frame): with the loupe on, the loupe follows it
/// and the whole picture waits until it is let go.
static FINE_HELD: AtomicBool = AtomicBool::new(false);
/// The size of the loupe in pixels: a piece of the picture at full size (one pixel of the scan is one pixel of the screen).
const LOUPE_SIZE: (usize, usize) = (480, 320);
const OVERVIEW_EDGE: usize = 1700;
const HANDLE_PX: f32 = 12.0;
const ACCENT: egui::Color32 = egui::Color32::from_rgb(240, 170, 30);

#[derive(Clone, Copy, PartialEq)]
enum View { Result, Scan }

/// A small log of what the window does with previews and picked spots (`~/.cache/negconvert/log.txt`, the last half megabyte):
/// when something goes wrong, what happened and in which order can be read back.
fn dlog(msg: &str) {
    use std::io::Write;
    static LOG: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> = std::sync::OnceLock::new();
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(std::time::Instant::now);
    let log = LOG.get_or_init(|| {
        let dir = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache").join("negconvert"))?;
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join("log.txt");
        if std::fs::metadata(&path).map(|m| m.len() > 500_000).unwrap_or(false) { let _ = std::fs::remove_file(&path); }
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).ok()?;
        let _ = writeln!(f, "--- gestart ---");
        Some(std::sync::Mutex::new(f))
    });
    if let Some(Ok(mut f)) = log.as_ref().map(|m| m.lock()) { let _ = writeln!(f, "[{:8.3}] {msg}", start.elapsed().as_secs_f32()); }
}

/// How the last preview job got its cut-out: 0 = kept, 1 = only new spots added, 2 = made again.
static CUT_KIND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// How the zones of the picture are shown over it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ZoneMode { Off, Color, Gray, Grid }

/// The pages of the window, in the order a negative is worked on: what is known about the film, the frame, the conversion, the light
/// (tone and all that follows it), retouch, burn and dodge, copying the settings to the other negatives, what is written, and the settings
/// of the window.
#[derive(Clone, Copy, PartialEq)]
enum Tab { Film, Frame, Conversion, Light, Retouch, BurnDodge, Copy, Export, Settings }

impl Tab {
    /// The tabs in the order of the bar.
    const ALL: [Tab; 9] = [Tab::Film, Tab::Frame, Tab::Conversion, Tab::Light, Tab::Retouch, Tab::BurnDodge, Tab::Copy, Tab::Export, Tab::Settings];

    /// The name on the tab, in Dutch or English.
    fn label_in(self, english: bool) -> &'static str {
        let (nl, en) = match self {
            Tab::Film => ("Film", "Film"), Tab::Frame => ("Kader", "Frame"), Tab::Conversion => ("Conversie", "Conversion"), Tab::Light => ("Adjust", "Adjust"),
            Tab::Retouch => ("Retouch", "Retouch"), Tab::BurnDodge => ("Burn & Dodge", "Burn & Dodge"), Tab::Copy => ("Kopiëren", "Copy"),
            Tab::Export => ("Export", "Export"), Tab::Settings => ("Instellingen", "Settings"),
        };
        if english { en } else { nl }
    }

    fn label(self) -> &'static str { self.label_in(negconvert::english()) }

    /// The name of the help page about this tab (a file in `help/nl` and `help/en`, without `.html`).
    fn help_page(self) -> &'static str {
        match self {
            Tab::Film => "film", Tab::Frame => "frame", Tab::Conversion => "conversion", Tab::Light => "light", Tab::Retouch => "retouch",
            Tab::BurnDodge => "burn-dodge", Tab::Copy => "copy", Tab::Export => "export", Tab::Settings => "settings",
        }
    }
}

// ---- the help: web pages that are built in and shown in the browser

macro_rules! help_files {
    ($($path:literal),* $(,)?) => { &[$(($path, include_str!(concat!("../help/", $path)))),*] };
}

/// The help pages: file name and content. They are made from the text in `help/bouw_help.py` (run it after changing the text) and built in.
const HELP_FILES: &[(&str, &str)] = help_files!(
    "stijl.css",
    "nl/index.html", "nl/general.html", "nl/film.html", "nl/frame.html", "nl/conversion.html", "nl/light.html", "nl/retouch.html", "nl/burn-dodge.html", "nl/copy.html", "nl/export.html", "nl/settings.html",
    "en/index.html", "en/general.html", "en/film.html", "en/frame.html", "en/conversion.html", "en/light.html", "en/retouch.html", "en/burn-dodge.html", "en/copy.html", "en/export.html", "en/settings.html",
);

/// Opens the page and says in the status line what happened.
fn help_status(page: &str) -> String {
    match open_help(negconvert::english(), page) { Ok(file) => trf!("Help geopend: {}", "Help opened: {}", file.display()), Err(e) => e }
}

/// Where the help pages are written to be opened (`~/.cache/negconvert/help`).
fn help_folder() -> Option<PathBuf> { std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache").join("negconvert").join("help")) }

/// Writes the help pages in `dir` (a page that is there already and the same is left alone) and gives the file to open: the page `page` in the language.
fn write_help(dir: &Path, english: bool, page: &str) -> Result<PathBuf, String> {
    for (name, content) in HELP_FILES {
        let file = dir.join(name);
        if std::fs::read_to_string(&file).is_ok_and(|now| now == *content) { continue; }
        if let Some(parent) = file.parent() { std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?; }
        std::fs::write(&file, content).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(dir.join(if english { "en" } else { "nl" }).join(format!("{page}.html")))
}

/// Opens a page of the help in the browser, in the language of the window: `index` is the start page, and a tab has its own page
/// ([`Tab::help_page`]). Gives the file that was opened.
fn open_help(english: bool, page: &str) -> Result<PathBuf, String> {
    let dir = help_folder().ok_or_else(|| tr!("Geen thuismap gevonden om de help in te zetten.", "No home folder found to put the help in.").to_string())?;
    let start = write_help(&dir, english, page)?;
    let mut child = std::process::Command::new("xdg-open").arg(&start)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .spawn().map_err(|e| trf!("De browser kon niet geopend worden ({e}). De help staat in {}", "The browser could not be opened ({e}). The help is in {}", start.display()))?;
    // wait for it in the background, so that it does not stay behind as a dead process
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(start)
}

/// Work for the preview thread: the converted result, or the whole scan to draw the picture area on.
struct PreviewJob { seq: u64, path: PathBuf, settings: Settings, view: View, suggest: Option<f32>, slim: bool, quiet: bool, pick: Option<(f32, f32, f32, f32)>, sky: bool, /** A place of a digital photo (scan pixels) to measure the white balance on. */ white: Option<(f32, f32)>, /** A place of a digital photo (scan pixels) where a colour is picked up to drag. */ colour: Option<(f32, f32)>, /** A quick look at DRAFT_EDGE, while a slider is dragged. */ fast: bool, /** A piece at full size to make as well (the loupe). */ loupe: Option<LoupeAsk>, /** Only that piece: nothing else is made or answered. */ loupe_only: bool }

/// The piece of the picture the loupe shows: its middle in the cut-out, its size, and the grade's middle of the whole picture; `seq` numbers the questions.
#[derive(Clone, Copy)]
struct LoupeAsk { at: (f32, f32), size: (usize, usize), middle: Option<f32>, seq: u64 }

/// What the window tells about a scan next to the picture: how well it was exposed, and what straightening the trapezium would do to its film frame.
#[derive(Clone, Copy, Default)]
struct Checks { scan: Option<negconvert::ScanCheck>, /** Whether the scan is in focus. */ focus: Option<negconvert::focus::FocusCheck>, keystone: Option<negconvert::framecheck::KeystoneCheck>, fit: Option<negconvert::fieldfit::FieldFit>, /** The white balance a digital photo was taken with. */ as_shot: Option<(f32, f32)> }

/// What a result preview was made from: needed to turn a click on it into a place on the cut-out and the scan.
#[derive(Clone, Copy)]
struct ResultInfo { w: usize, h: usize, st: usize, cw: usize, ch: usize, geom: Option<Crop>, rot: usize, flip: bool, framed: bool, base: Option<[f32; 3]>, density_range: f32, clip_ends: (f32, f32), grade_middle: Option<f32>, /** What the picture area was found with; None for the quick first look, whose area is only rough. */ frame: Option<u64>, /** How well the scan was exposed, and what straightening the trapezium would do to the film frame; empty for the quick first look. */ check: Checks }

enum Out {
    Result { w: usize, h: usize, rgb: Vec<u8>, note: String, info: ResultInfo, overlays: Vec<Overlay>, zones: ZoneField, clip: ClipField, conv_clip: ClipField, hist: Vec<u32> },
    Suggest(Vec<Spot>),
    /// The sky found for a selection: its outlines and holes (in scan pixels) and its share of the picture; None when there is none.
    Sky(Option<(Vec<Vec<[f32; 2]>>, Vec<Vec<[f32; 2]>>, f32)>),
    /// The film base measured at the place picked on the scan.
    Base([f32; 3]),
    /// Which colours a photo has where it was picked up to drag.
    Colour(Result<[f32; 8], String>),
    /// The white balance measured at the place picked on a digital photo (temperature and tint), or why it could not be.
    White(Result<(f32, f32), String>),
    Scan { w: usize, h: usize, step: usize, rgb: Vec<u8>, geom: Option<Crop>, scan: (usize, usize), frame: u64, /** Why no frame was found, when it was not. */ problem: Option<String> },
}

/// What the worker threads tell the window.
enum Msg {
    Folder(PathBuf),
    /// A light field was made from a photo and kept under this name; or why not (empty: the file dialog was cancelled).
    Flat(Result<String, String>),
    /// `draft`: a first look, shown while the dust and hair repair of the same request is still going on.
    Preview { seq: u64, result: Result<Out, String>, draft: bool, path: PathBuf },
    /// The loupe's piece (`seq` is that of the question).
    Loupe { seq: u64, path: PathBuf, result: Result<negconvert::Loupe, String> },
    Thumb(PathBuf, usize, usize, Vec<u8>, bool),
    Progress { done: usize, name: String, error: Option<String> },
    Finished,
    /// What a digital photo says about how it was taken.
    Shot(u64, PathBuf, negconvert::digitaal::Shot),
    /// How far the contact sheet is.
    Sheet { done: usize, total: usize },
    /// The contact sheet is written (with a line per picture that could not be made), or why not.
    SheetDone(Result<(PathBuf, Vec<String>), String>),
    /// One negative of the film measured for the levels of its film.
    Film { run: u64, done: usize, total: usize, name: String, result: Result<negconvert::FrameLevels, String> },
    /// The spots of the negative that is open, looked for in one other negative of the film: the places they were found at.
    Follow { run: u64, done: usize, total: usize, path: PathBuf, result: Result<Vec<Option<Spot>>, String> },
    /// What one negative of the film measures for the choice of its paper (see [`negconvert::measure_paper`]).
    Range { run: u64, done: usize, total: usize, path: PathBuf, result: Result<negconvert::PaperMeasure, String> },
}

/// What is to be cleared (after the question): the settings of one negative, or those of the whole film.
#[derive(Clone, PartialEq)]
enum Wipe { Photo(PathBuf), Film }

/// The negatives that are converted when the whole film is: all of the folder but those that are left out.
fn chosen_for_export<'a>(files: &'a [PathBuf], skip: &HashSet<PathBuf>) -> Vec<&'a PathBuf> { files.iter().filter(|p| !skip.contains(*p)).collect() }

/// What clearing took away, to put back: the settings the negatives had (None: they had none) and, for a whole film, its film base.
struct WipeUndo { settings: Vec<(PathBuf, Option<Settings>)>, film_base: Option<Option<[f32; 3]>> }

/// Makes a copy of the two files a film keeps (its settings and its film information) next to them, before a film is cleared; an earlier
/// copy is replaced. Nothing is done for a file that is not there.
fn back_up_film_files(dir: &Path) {
    for (from, to) in [(negconvert::settings_file(dir), "negconvert-instellingen-voor-wissen.json"), (negconvert::film_info_file(dir), "film-info-voor-wissen.json")] {
        if from.exists() { let _ = std::fs::copy(&from, dir.join(to)); }
    }
}

/// Puts back what [`WipeUndo`] holds of the negatives.
fn put_back(settings: &mut HashMap<PathBuf, Settings>, old: Vec<(PathBuf, Option<Settings>)>) {
    for (path, s) in old { match s { Some(s) => { settings.insert(path, s); } None => { settings.remove(&path); } } }
}

/// The paper of a negative on Multigrade: its grade, its Brightness, and whether black and white are fixed.
#[derive(Clone, Copy, PartialEq, Debug)]
struct PaperLook { grade: f32, brightness: f32, fixed: bool }

impl PaperLook {
    fn of(s: &Settings) -> PaperLook { PaperLook { grade: s.grade, brightness: s.brightness, fixed: s.fixed_ends } }
    fn put_on(&self, s: &mut Settings) { (s.grade, s.brightness, s.fixed_ends) = (self.grade, self.brightness, self.fixed); }
}

/// What measuring the whole film proposes for the paper of each negative: per negative (what it has, what it gets) for those that
/// get something else, and how many were left as they are (already so, blank, not on Multigrade, or not measured).
#[derive(Default, Clone)]
struct GradeProposal { changes: Vec<(PathBuf, PaperLook, PaperLook)>, right: usize, blank: usize, other_tone: usize, failed: usize, sky: usize }

/// The paper the measurements of a film call for (see [`negconvert::auto_paper`]): only negatives on Multigrade, and not a blank one, get
/// a grade and a Brightness, and have black and white fixed. `measures` are what [`negconvert::measure_paper`] gave per negative.
fn grade_proposal(measures: &[(PathBuf, Result<negconvert::PaperMeasure, String>)], settings: &HashMap<PathBuf, Settings>) -> GradeProposal {
    let mut p = GradeProposal::default();
    for (path, measure) in measures {
        let s = settings.get(path).cloned().unwrap_or_default();
        match measure {
            Err(_) => p.failed += 1,
            Ok(_) if negconvert::paper_grade_of(&s).is_none() => p.other_tone += 1,
            Ok(m) => match negconvert::auto_paper(m) {
                None => p.blank += 1,
                Some((grade, brightness)) => {
                    if m.sky > 0.0 { p.sky += 1; }
                    let (old, new) = (PaperLook::of(&s), PaperLook { grade, brightness, fixed: true });
                    if old == new { p.right += 1; } else { p.changes.push((path.clone(), old, new)); }
                }
            },
        }
    }
    p
}

struct Batch { total: usize, done: usize, current: String, errors: Vec<String>, cancel: Arc<AtomicBool>, folders: String }

struct ScanView { tex: egui::TextureHandle, w: usize, h: usize, step: usize, geom: Option<Crop>, scan: (usize, usize), /** The negative it is the scan of, what its picture area was found with, and why none was found. */ path: PathBuf, frame: u64, problem: Option<String> }

/// What decides where the picture area is found (see [`frame_key`]): an area found with other settings is not the area of now.
fn frame_key(s: &Settings) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // whether there is a hand-made area counts too: what was found while there was one is that area, not an automatic one
    (s.crop.is_some(), s.right, s.edge.to_bits(), s.format_ratio.map(f32::to_bits), lens_key(s)).hash(&mut h);
    h.finish()
}

/// The picture area in force for the negative on screen: the hand-made one (`manual`), else the one found with the settings of now
/// (`now`, see [`frame_key`]), by the last preview or on the scan view, else, on the scan view, most of the scan. `preview` and
/// `scan` are of this negative only: what they were found with, the area, and for the scan its size. None while the area is not
/// known, so that nothing is ever shown, or made hand-made, from another negative or from other settings.
fn area_in_force(manual: Option<Crop>, now: u64, preview: Option<(Option<u64>, Option<Crop>)>, scan: Option<(u64, Option<Crop>, (usize, usize))>) -> Option<Crop> {
    if manual.is_some() { return manual; }
    if let Some((found_with, Some(area))) = preview { if found_with == Some(now) { return Some(area); } }
    let (_, found, (w, h)) = scan.filter(|s| s.0 == now)?;
    Some(found.unwrap_or(Crop { cx: w as f32 / 2.0, cy: h as f32 / 2.0, cw: w as f32 * 0.8, ch: h as f32 * 0.8, theta: 0.0 }))
}

/// What a drag on the picture area moves: the whole area, or some edges (a corner is two).
#[derive(Clone, Copy)]
enum Grip { Move, Edges { l: bool, r: bool, t: bool, b: bool } }

/// The brush stroke on the screen while it is being made: how much of every cell of a grid over the picture the tip has covered so far.
/// Made as the selection is made later (see `dodge::StrokeAccum`), only coarser, so that what is seen is what comes.
struct LiveStroke {
    acc: negconvert::StrokeAccum,
    gw: usize,
    gh: usize,
    /// Screen pixels per cell, and the picture and the part of it that were on the screen when the stroke began.
    cs: f32,
    rect: egui::Rect,
    uv: egui::Rect,
    /// The number of points of the stroke that are in `cov`.
    done: usize,
    add: bool,
    tex: Option<egui::TextureHandle>,
    /// Set when the stroke has ended: the number of the newest picture asked for then and the moment, until a newer one is shown.
    ended: Option<(u64, std::time::Instant)>,
}

struct App {
    folder: Option<PathBuf>,
    tab: Tab,
    zone_mode: ZoneMode,
    zone_field: Option<Arc<ZoneField>>,
    zone_id: u64,
    zone_tex: Option<((u64, ZoneMode, Option<u8>), egui::TextureHandle)>,
    /// The zone of the legend cell the pointer is on, and the zone of the picture under the pointer.
    zone_hover: Option<u8>,
    /// The zone whose slider the pointer is on: the picture shows that zone alone, even when the overlay is off.
    zone_focus: Option<u8>,
    /// How sharp each scan of the folder is (the focus check): measured once, kept next to the negatives, and shown wherever it is useful.
    focus_kept: std::collections::HashMap<PathBuf, negconvert::focus::FocusCheck>,
    // test aid for real mouse clicks (NEGCONVERT_REALCLICKS=N): events handed to egui in the next frames, and where the picture is
    injected: std::collections::VecDeque<Vec<egui::Event>>,
    canvas_geo: Option<(egui::Rect, egui::Rect, egui::Vec2)>,
    rc_targets: Vec<egui::Pos2>,
    rc_phase: u32,
    rc_idx: usize,
    rc_at: Option<std::time::Instant>,
    rc_pan: Option<egui::Vec2>,
    log_spots: Option<(PathBuf, usize)>,
    /// The clipping indicator: pure white marked red and pure black marked blue, each on or off.
    clip_hi: bool,
    clip_lo: bool,
    clip_field: Option<Arc<ClipField>>,
    /// What the conversion itself clips (beyond its white and black point), the other way to measure it.
    conv_clip_field: Option<Arc<ClipField>>,
    /// True: the indicator shows the conversion's clipping; false: pure white and pure black in the picture.
    clip_conv: bool,
    clip_tex: Option<((u64, bool, bool, bool, u8, u8), egui::TextureHandle)>,
    /// Paper shows the darkest tones as one black and the lightest as one white, far sooner than a monitor: the picture's
    /// levels (0..255) up to `clip_black` count as black and from `clip_white` up as white in the clipping indicator.
    clip_black: u8,
    clip_white: u8,
    /// The spread of the light over the converted picture (256 steps), drawn behind the tone curve.
    hist: Option<Arc<Vec<u32>>>,
    zone_under: Option<u8>,
    dodge_sel: usize,
    /// The tool of the selections: the brush (true) or lines that enclose an area, and the brush radius in scan pixels.
    dodge_paint: bool,
    dodge_radius: f32,
    /// What a stroke of the brush gives where its tip is solid, and how much of the tip is solid, both in per cent.
    dodge_opacity: f32,
    dodge_hardness: f32,
    /// The stroke being painted (and, for a moment after it, until the real selection has been made): shown at once, soft and see-through.
    live: Option<LiveStroke>,
    /// The number of the newest preview that has been shown.
    shown_seq: u64,
    /// Since when a selection has been drawn but its mask has not shown up (the warning waits a moment before it appears).
    warn_since: Option<std::time::Instant>,
    drawing: Vec<[f32; 2]>,
    /// The mode of the burn & dodge pen: false adds to the selection, true takes away from it.
    dodge_cut: bool,
    drawing_cut: bool,
    dodge_tex: HashMap<usize, egui::TextureHandle>,
    show_selection: bool,
    film: FilmInfo,
    history: GearHistory,
    files: Vec<PathBuf>,
    selected: usize,
    settings: HashMap<PathBuf, Settings>,
    thumbs: HashMap<PathBuf, egui::TextureHandle>,
    thumb_edited: HashSet<PathBuf>,
    finished_psd: HashSet<PathBuf>,
    view: View,
    preview: Option<egui::TextureHandle>,
    preview_note: String,
    preview_error: Option<String>,
    result_info: Option<ResultInfo>,
    dust_mode: bool,
    dust_radius: f32,
    suggest_sens: f32,
    /// Proposals made by the learned judge (also on grey parts of the scan) instead of the plain dust finder.
    slim_suggest: bool,
    /// With slim proposals: only on quiet film (a sky).
    quiet_suggest: bool,
    show_measure: bool,
    lens_list: Option<Arc<Vec<String>>>,
    lens_filter: String,
    /// The light fields (flat fields) that are kept, the one of the negative on screen as the panel shows it, the name typed for a new one,
    /// whether one is being made, and what happened last.
    flat_names: Vec<String>,
    flat_shown: Option<FlatShown>,
    flat_new_name: String,
    flat_busy: bool,
    flat_status: String,
    flat_delete_ask: bool,
    suggestions: Vec<Spot>,
    /// the hand-picked spots of one negative that the 'wissen' button took away, so they can be put back
    spots_undo: Option<(PathBuf, Vec<Spot>)>,
    /// Where the last spot of the line being drawn lies (scan pixels), and how many spots that line has so far / the last action added.
    spot_stroke: Option<(f32, f32)>,
    stroke_n: usize,
    last_added: usize,
    play_idx: usize,
    /// Measuring the levels of the whole film: (negatives done, total), what came in, and the outcome waiting to be used.
    film_measure: Option<(usize, usize)>,
    /// Looking for the spots of this negative in the others: (negatives done, total), the run it belongs to (an answer of an earlier run
    /// is ignored), a way to stop it, the spots that are looked for and where they were found so far (they are added when all are in, after
    /// the strays are taken out), the spots that were added (to take away again), and the negatives that could not be read.
    follow: Option<(usize, usize)>,
    follow_run: u64,
    follow_stop: Arc<AtomicBool>,
    follow_source: Vec<Spot>,
    follow_rows: Vec<(PathBuf, Vec<Option<Spot>>)>,
    follow_added: Vec<(PathBuf, Vec<Spot>)>,
    follow_failed: usize,
    /// Choosing the grade of every negative of the film: (negatives done, total), the run it belongs to, a way to stop it, the ranges that
    /// came in, the proposal that comes out (waiting to be taken or thrown away), and the grades it replaced (to put back).
    grade_progress: Option<(usize, usize)>,
    grade_run: u64,
    grade_stop: Arc<AtomicBool>,
    grade_rows: Vec<(PathBuf, Result<negconvert::PaperMeasure, String>)>,
    grade_proposed: Option<GradeProposal>,
    grade_undo: Vec<(PathBuf, PaperLook)>,
    /// Clearing the settings of a negative or of the whole film: what is asked (and waits for a yes), and what the last clearing took away.
    wipe_ask: Option<Wipe>,
    wipe_undo: Option<WipeUndo>,
    /// Counts the measurements of a film: an answer of an earlier one (of a film no longer open) is ignored.
    film_run: u64,
    film_frames: Vec<negconvert::FrameLevels>,
    film_levels: Option<negconvert::FilmLevels>,
    /// The scan is shown to click on the clear film (the film base) instead of drawing the picture area.
    pick_base: bool,
    /// Digital: the next click on the picture measures the white balance there.
    pick_white: bool,
    /// Dragging in the photo makes the colour under the mouse lighter or darker.
    pick_colour: bool,
    colour_drag: Option<ColourDrag>,
    /// The contact sheet: what it is to look like, how far it is while it is being made, and the last one that was made.
    sheet: negconvert::contactvel::SheetOptions,
    sheet_progress: Option<(usize, usize)>,
    sheet_done: Option<PathBuf>,
    sheet_stop: Arc<AtomicBool>,
    /// What the digital photos of the folder say about how they were taken, as far as they have been read; the number counts the folders.
    shots: HashMap<PathBuf, negconvert::digitaal::Shot>,
    shots_run: Arc<std::sync::atomic::AtomicU64>,
    /// The hand-made picture area of a negative that the 'opnieuw automatisch' button took away, so it can be put back.
    crop_undo: Option<(PathBuf, Crop)>,
    /// Where a frame is being dragged over the scan to pick the film base from (the screen place the drag began).
    pick_from: Option<egui::Pos2>,
    /// A film base just picked, shown in the preview while it is decided whether it is for the whole film or for this negative only.
    pending_base: Option<[f32; 3]>,
    /// What a conversion writes: chosen here (all off at the start) and asked for when converting a whole film.
    export_psd: bool,
    export_tiff: bool,
    /// Also write a linear DNG, to go on with in darktable or LightCraft.
    export_dng: bool,
    export_tiff_gray: bool,
    export_packing: negconvert::TiffPacking,
    export_jpg: bool,
    /// The quality of the JPEG in per cent.
    export_jpg_quality: u8,
    /// The question what to write is open: Some(true) for the one negative on screen, Some(false) for the whole film.
    export_dialog: Option<bool>,
    /// The negatives of the folder that are left out when the whole film is converted (none: all are converted).
    export_skip: HashSet<PathBuf>,
    /// Which sections of the settings panel are open (true) or folded (false); kept in a file, so the window opens as it was left.
    sections: std::collections::BTreeMap<String, bool>,
    /// The colour settings under "Film" are shown (see the tab "Settings").
    /// The window that copies settings to other negatives: open, which groups are ticked, and to which negative (None: all the others).
    copy_on: Vec<bool>,
    copy_to: Option<usize>,
    /// The negative the picture in `preview` belongs to.
    preview_of: Option<PathBuf>,
    /// The small picture of the negative that was just chosen, enlarged and blurry, until its own preview is there.
    placeholder: Option<(PathBuf, egui::TextureHandle)>,
    /// How a new spot is repaired and how big and soft it is (the retouch tab); the size is `dust_radius`, in scan pixels.
    brush: negconvert::Mode,
    brush_feather: f32,
    brush_opacity: f32,
    show_spots: bool,
    /// The spot whose source (heal, clone) is shown and can be dragged.
    sel_spot: Option<usize>,
    src_drag: bool,
    /// Where the source handle of the selected spot was on screen: centre and radius.
    handle_at: Option<(egui::Pos2, f32)>,
    /// The preview in grey, for finding a source for heal and clone.
    preview_luma: Option<(usize, usize, Arc<Vec<u8>>)>,
    play_at: Option<std::time::Instant>,
    zoom: f32,
    pan: egui::Vec2,
    scan_view: Option<ScanView>,
    grip: Option<Grip>,
    busy: bool,
    seq: u64,
    /// What is on the screen is a quick preview (made while a slider was dragged): the full one is asked for when it is let go.
    fast_pending: bool,
    overwrite: bool,
    status: String,
    frames: u64,
    shot_asked: bool,
    dirty: bool,
    last_change: std::time::Instant,
    asked_at: std::time::Instant,
    bench_n: u32,
    simdrag_n: u32,
    /// The loupe: on or off, where it looks (in the cut-out), what it last showed (texture, size, middle as used), and the number of the last question and answer.
    loupe_on: bool,
    loupe_at: Option<(f32, f32)>,
    loupe_tex: Option<(egui::TextureHandle, [usize; 2], (f32, f32))>,
    loupe_seq: u64,
    loupe_shown: u64,
    /// Where the loupe's panel was put by hand (from the top left of the picture area); None = in the corner the frame leaves free.
    loupe_panel: Option<egui::Vec2>,
    /// Where the loupe's panel was drawn last (for the test aid).
    loupe_panel_at: Option<egui::Rect>,
    /// The loupe followed a slider and the whole picture still has to be made.
    loupe_pending: bool,
    simdrag_moved: bool,
    sim_n: u32,
    sim_at: Option<std::time::Instant>,
    bench_next_at: Option<std::time::Instant>,
    batch: Option<Batch>,
    preview_tx: Sender<PreviewJob>,
    prefetch_tx: Sender<(PathBuf, Settings)>,
    last_prefetch: Option<PathBuf>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

fn preview_thread(rx: Receiver<PreviewJob>, tx: Sender<Msg>, ctx: egui::Context, ahead: Prefetch) {
    let mut scan: Option<(PathBuf, LensKey, negconvert::Scan)> = None;
    let mut cache: Option<Cached> = None;
    while let Ok(mut job) = rx.recv() {
        // only the latest request matters; a question for the loupe alone does not take a waiting preview's place, it joins it
        while let Ok(newer) = rx.try_recv() { if newer.loupe_only && !job.loupe_only { job.loupe = newer.loupe; } else { job = newer; } }
        if job.loupe_only { send_loupe(&cache, &job, &tx, &ctx); continue; }
        let result = work(&job, &mut scan, &mut cache, &ahead, &mut |out| { let _ = tx.send(Msg::Preview { seq: job.seq, result: out, draft: true, path: job.path.clone() }); ctx.request_repaint(); });
        dlog(&format!("klaar #{} plekjes {} snede {} ({})", job.seq, job.settings.spots.len(), match CUT_KIND.load(std::sync::atomic::Ordering::Relaxed) { 0 => "hergebruikt", 1 => "alleen nieuwe plekjes", 3 => "plekjes opnieuw op de schone uitsnede", _ => "opnieuw gemaakt" }, if result.is_ok() { "ok" } else { "fout" }));
        if std::env::var("NEGDEBUG_CLICKS").is_ok() { eprintln!("[worker] klaar seq {} met {} plekjes (suggest {:?})", job.seq, job.settings.spots.len(), job.suggest.is_some()); }
        let _ = tx.send(Msg::Preview { seq: job.seq, result, draft: false, path: job.path.clone() });
        ctx.request_repaint();
        send_loupe(&cache, &job, &tx, &ctx);
    }
}

/// The loupe's piece, from the cut-out the preview thread holds (when it holds one for this negative's settings).
fn send_loupe(cache: &Option<Cached>, job: &PreviewJob, tx: &Sender<Msg>, ctx: &egui::Context) {
    let Some(l) = job.loupe else { return };
    let Some(c) = cache.as_ref().filter(|c| c.path == job.path && same_clean(&c.settings, &job.settings)) else { return };
    let s = &job.settings;
    let Some((key, measured)) = c.measured else { return };
    if key != (s.border, s.white_clip, s.black_clip, s.film_base, s.fixed_ends) { return; }
    let result = negconvert::render_loupe(&c.cut, &job.settings, &measured, l.middle, l.at, l.size);
    let _ = tx.send(Msg::Loupe { seq: l.seq, path: job.path.clone(), result });
    ctx.request_repaint();
}

/// The lens settings a loaded scan depends on (the scanning lens' corrections are made on the whole scan).
/// The light field counts too: its name and when it was last made, so a field made again under the same name is read again.
type LensKey = (bool, Option<String>, bool, Option<(String, u128)>, bool, bool);
fn lens_key(s: &Settings) -> LensKey {
    let flat = s.flat.clone().filter(|n| !n.trim().is_empty()).map(|n| { let stamp = negconvert::flatfield::stamp(&n); (n, stamp) });
    (s.lens_on, s.lens.clone(), s.lens_ca, flat, s.keystone, s.digital)
}

/// A light field as the settings panel shows it.
#[derive(Clone)]
struct FlatShown { name: String, english: bool, body: Result<FlatBody, String> }
#[derive(Clone)]
struct FlatBody { title: String, verdict: String, report: String, tex: egui::TextureHandle, size: [usize; 2] }

/// The next negative, read ahead in the background: the one finished scan, and the one being read.
#[derive(Default)]
struct PrefetchState { slot: Option<(PathBuf, LensKey, negconvert::Scan)>, loading: Option<PathBuf> }
type Prefetch = Arc<(std::sync::Mutex<PrefetchState>, std::sync::Condvar)>;

/// Takes the scan of `path` if it was read ahead (waiting for it when it is being read right now).
fn take_prefetched(p: &Prefetch, path: &Path, key: &LensKey) -> Option<negconvert::Scan> {
    let (lock, cv) = &**p;
    let mut st = lock.lock().ok()?;
    while st.loading.as_deref() == Some(path) { st = cv.wait(st).ok()?; }
    match st.slot.take() {
        Some((pp, k, sc)) if pp == path && k == *key => Some(sc),
        other => { st.slot = other; None }
    }
}

fn prefetch_thread(rx: Receiver<(PathBuf, Settings)>, p: Prefetch) {
    while let Ok((mut path, mut settings)) = rx.recv() {
        while let Ok((newer, s)) = rx.try_recv() { path = newer; settings = s; }
        let (lock, cv) = &*p;
        {
            let Ok(mut st) = lock.lock() else { return };
            if st.loading.as_deref() == Some(&path) || st.slot.as_ref().is_some_and(|(pp, k, _)| *pp == path && *k == lens_key(&settings)) { continue; }
            st.loading = Some(path.clone());
        }
        let key = lens_key(&settings);
        let scan = load_with(&path, &settings).ok();
        let Ok(mut st) = lock.lock() else { return };
        st.loading = None;
        if let Some(sc) = scan { st.slot = Some((path, key, sc)); }
        cv.notify_all();
    }
}

/// The cut-out of the last request and what was measured on it, kept so a change of tone or light costs only the
/// conversion itself (the measuring depends on the border margin and clips alone).
/// `clean` is the cut-out with the automatic dust and hair repair but without the hand-picked spots, and `cut` that with the
/// spots of `settings` on it: moving a spot or taking one away then costs a copy and the spots, not the whole repair again.
struct Cached { path: PathBuf, settings: Settings, clean: negconvert::Cutout<'static>, cut: negconvert::Cutout<'static>, check: Checks, measured: Option<((Option<f32>, f32, f32, Option<[f32; 3]>, bool), Measured)> }

/// A drag on a colour in the photo: the colour sliders as they were, which colours are under the mouse (once measured) and how far it went.
struct ColourDrag { before: [f32; 8], colours: Option<[f32; 8]>, by: f32 }

/// "Strip of two: right-hand negative" holds for the whole film: every negative of the folder gets it. Nothing else of their
/// settings changes, so frames drawn by hand stay.
fn set_right_for_film(settings: &mut std::collections::HashMap<PathBuf, Settings>, files: &[PathBuf], right: bool) {
    for p in files { settings.entry(p.clone()).or_default().right = right; }
}

/// Two settings give the same clean cut-out when nothing that shapes the picture area or the automatic repairs differs.
fn same_clean(a: &Settings, b: &Settings) -> bool { a.digital == b.digital && (!a.digital || (a.develop, a.wb_mode, a.wb_kelvin, a.wb_tint, a.grey_from, a.filter_hue, a.filter_strength, a.filter_light, a.mix) == (b.develop, b.wb_mode, b.wb_kelvin, b.wb_tint, b.grey_from, b.filter_hue, b.filter_strength, b.filter_light, b.mix)) && a.mono == b.mono && (!a.mono || a.film_base == b.film_base) && a.right == b.right && a.crop == b.crop && a.dust == b.dust && a.hair == b.hair && a.edge == b.edge && a.format_ratio == b.format_ratio }

/// A quick first picture of a scan just read: the scan made several times smaller, cut out and converted with the
/// settings (without the lens correction, the repairs and the burn & dodge), shown at once. Its geometry is given in scan
/// pixels, like the real preview's, so a click on it already lands in the right place.
fn quick_look(scan: &negconvert::Scan, s: &Settings, early: &mut dyn FnMut(Result<Out, String>)) {
    let f = scan.w.max(scan.h).div_ceil(2400).max(2);
    let small = negconvert::shrink_scan(scan, f);
    let mut d = s.clone();
    (d.spots, d.dust, d.hair, d.dodge) = (Vec::new(), None, None, Vec::new());
    let fl = f as f32;
    d.crop = d.crop.map(|c| Crop { cx: c.cx / fl, cy: c.cy / fl, cw: c.cw / fl, ch: c.ch / fl, theta: c.theta });
    let Ok(cut) = cutout(&small, &d) else { return };
    let Ok(m) = measure_cut(&cut, &d) else { return };
    let mut out = result_out(&cut, &d, m, Checks::default(), PREVIEW_EDGE);
    if let Ok(Out::Result { info, note, .. }) = &mut out {
        info.st *= f;
        info.cw *= f;
        info.ch *= f;
        info.geom = info.geom.map(|c| Crop { cx: c.cx * fl, cy: c.cy * fl, cw: c.cw * fl, ch: c.ch * fl, theta: c.theta });
        // found on the reduced copy without the lens correction: good enough to look at, not to make hand-made
        info.frame = None;
        *note = trf!("eerste blik op lage resolutie; {note}; het scherpe beeld volgt...", "first look at low resolution; {note}; the sharp picture follows...");
    }
    early(out);
}

fn work(job: &PreviewJob, scan: &mut Option<(PathBuf, LensKey, negconvert::Scan)>, cache: &mut Option<Cached>, ahead: &Prefetch, early: &mut dyn FnMut(Result<Out, String>)) -> Result<Out, String> {
    let s = &job.settings;
    let key = lens_key(s);
    CUT_KIND.store(0, std::sync::atomic::Ordering::Relaxed);
    // the notes of a scan and a cut-out are written in the language of when they are made: after a change both are made again
    static WRITTEN_IN_ENGLISH: AtomicBool = AtomicBool::new(false);
    if WRITTEN_IN_ENGLISH.swap(negconvert::english(), Ordering::Relaxed) != negconvert::english() {
        *scan = None;
        *cache = None;
        if let Ok(mut ahead) = ahead.0.lock() { ahead.slot = None; }
    }
    if !matches!(scan, Some((p, k, _)) if *p == job.path && *k == key) {
        *cache = None;
        *scan = None;
        let loaded = match take_prefetched(ahead, &job.path, &key) {
            Some(sc) => sc,
            None => {
                let mut sc = if s.digital { negconvert::digitaal::load(&job.path)? } else { negconvert::load(&job.path)? };
                // the first look comes from a reduced copy, before the scanning lens' correction and the rest
                if job.view == View::Result && job.suggest.is_none() { quick_look(&sc, s, early); }
                negconvert::apply_lens(&mut sc, s);
                negconvert::apply_flat(&mut sc, s);
                sc
            }
        };
        *scan = Some((job.path.clone(), key, loaded));
    }
    let Some((_, _, sc)) = scan.as_ref() else { return Err(tr!("geen scan", "no scan").into()) };
    if let Some((xa, ya, xb, yb)) = job.pick {
        return negconvert::sample_film_base_area(sc, xa, ya, xb, yb).map(Out::Base).ok_or_else(|| tr!("daar is geen scan (kies binnen het beeld)", "there is no scan there (pick inside the picture)").to_string());
    }
    if let Some((x, y)) = job.white { return Ok(Out::White(negconvert::digitaal::measure_white(sc, x, y))); }
    if let Some((x, y)) = job.colour { return Ok(Out::Colour(negconvert::digitaal::colours_at(sc, s, x, y))); }
    if job.sky {
        // the sky is looked for on a cut-out of its own (as it lies in the scan), and handed back in scan pixels
        let cut = cutout(sc, s)?;
        let to_scan = |l: Vec<[f32; 2]>| -> Vec<[f32; 2]> { l.into_iter().map(|p| { let (x, y) = cut.geom.map(|g| cutout_to_scan(&g, p[0], p[1])).unwrap_or((p[0], p[1])); [x, y] }).collect() };
        // the picture's top is the cut-out's top row, left column, bottom row or right column, as it is turned
        let found = negconvert::sky::find_sky(&cut.buf, cut.cw, cut.ch, s.rot % 4).map(|sky| { let (a, b) = negconvert::sky::outlines(&sky, cut.cw, cut.ch); (a.into_iter().map(&to_scan).collect(), b.into_iter().map(&to_scan).collect(), sky.share) });
        return Ok(Out::Sky(found));
    }
    if let Some(sens) = job.suggest {
        // proposals are looked for on a cut-out of their own (without the automatic repair), so the one kept for the preview stays
        let cut = cutout(sc, s)?;
        // suggestions in scan pixels, so they stay valid when the picture area changes
        let found = if job.slim { negconvert::find_dust_ranked(&cut.buf, cut.cw, cut.ch, sens, job.quiet) } else { find_dust(&cut.buf, cut.cw, cut.ch, sens) };
        return Ok(Out::Suggest(found.into_iter().map(|p| { let (x, y) = cut.geom.map(|g| cutout_to_scan(&g, p.x, p.y)).unwrap_or((p.x, p.y)); Spot { x, y, ..p } }).collect()));
    }
    if job.view == View::Scan {
        // the scan shows whatever becomes of the frame: one that is not found can be drawn by hand. Where the area lies does not
        // depend on the repair of dust and hairs, so none is done for it
        let found = match cache.as_ref().filter(|c| c.path == job.path && same_clean(&c.settings, s)) {
            Some(c) => Ok(c.cut.geom),
            None => { let mut bare = s.clone(); (bare.dust, bare.hair) = (None, None); bare.spots.clear(); cutout(sc, &bare).map(|c| c.geom) }
        };
        let (geom, problem) = match found { Ok(g) => (g, None), Err(e) => (None, Some(e)) };
        let (w, h, step, g) = overview(sc, OVERVIEW_EDGE);
        return Ok(Out::Scan { w, h, step, rgb: g.iter().flat_map(|v| [*v, *v, *v]).collect(), geom, scan: (sc.w, sc.h), frame: frame_key(s), problem });
    }
    if let Some(c) = cache.as_mut().filter(|c| c.path == job.path && same_clean(&c.settings, s)) {
        if c.settings.spots != s.spots {
            if s.spots.len() > c.settings.spots.len() && s.spots.starts_with(&c.settings.spots) {
                // spots picked one after the other: only the new ones are repaired, on the cut-out already made
                add_spots(&mut c.cut, &s.spots[c.settings.spots.len()..]);
                CUT_KIND.store(1, std::sync::atomic::Ordering::Relaxed);
            } else {
                // a spot moved, changed or taken away: the spots again, on the clean cut-out
                c.cut = c.clean.clone();
                add_spots(&mut c.cut, &s.spots);
                CUT_KIND.store(3, std::sync::atomic::Ordering::Relaxed);
            }
            c.settings.spots = s.spots.clone();
            c.measured = None;
        }
    } else {
        *cache = None;
        // with dust or hair repair on, the cut-out is shown first as it is, and the repair follows
        let want_draft = job.view == View::Result;
        let mut bare = s.clone();
        bare.spots.clear();
        let clean = negconvert::cutout_early(sc, &bare, &mut |c| {
            if !want_draft { return; }
            if let Ok(m) = measure_cut(c, s) {
                let mut out = result_out(c, s, m, Checks::default(), PREVIEW_EDGE);
                if let Ok(Out::Result { note, .. }) = &mut out { *note += tr!("; stof en haren worden nog verwijderd...", "; dust and hairs are still being removed..."); }
                early(out);
            }
        })?.into_owned();
        let mut cut = clean.clone();
        add_spots(&mut cut, &s.spots);
        let check = if s.digital { Checks { as_shot: negconvert::digitaal::as_shot(sc), ..Checks::default() } } else { Checks { scan: negconvert::scancheck::check(sc, &clean, s), focus: negconvert::focus::check(sc, &clean, s), keystone: negconvert::framecheck::check(&clean, (sc.w, sc.h), s, sc.keystone.is_some()), fit: sc.flat_fit, as_shot: None } };
        *cache = Some(Cached { path: job.path.clone(), settings: s.clone(), clean, cut, measured: None, check });
        CUT_KIND.store(2, std::sync::atomic::Ordering::Relaxed);
    }
    let Some(cached) = cache.as_mut() else { return Err(tr!("geen uitsnede", "no cut-out").into()) };
    // the measurement is redone only when the picture, the border margin, the clips or the film base changed (a negative with nothing
    // on it is measured against the film base)
    let key = (s.border, s.white_clip, s.black_clip, s.film_base, s.fixed_ends);
    if cached.measured.map(|(k, _)| k) != Some(key) { cached.measured = Some((key, measure_cut(&cached.cut, s)?)); }
    let (cut, measured) = (&cached.cut, cached.measured.map(|(_, m)| m));
    let Some(measured) = measured else { return Err(tr!("geen meting", "no measurement").into()) };
    let mut out = result_out(cut, s, measured, cached.check, if job.fast { DRAFT_EDGE } else { PREVIEW_EDGE });
    if job.fast { if let Ok(Out::Result { note, .. }) = &mut out { *note += tr!("; snel voorbeeld, het volle komt als je loslaat", "; quick preview, the full one comes when you let go"); } }
    out
}

/// The converted preview of a cut-out, with what the window shows next to it (zones, clipping, the light's spread).
fn result_out(cut: &negconvert::Cutout, s: &Settings, measured: Measured, check: Checks, edge: usize) -> Result<Out, String> {
    // the preview uses the film tool's lookup tables: several times faster, differences far below what shows
    let pos = render_with(cut, s, Some(edge), &measured, true)?;
    let overlays = if s.dodge.is_empty() { Vec::new() } else { negconvert::mask_overlays(cut, s, pos.w, pos.h, pos.step) };
    let rgb: Vec<u8> = if pos.gray { pos.px.iter().flat_map(|p| { let v = (p[0] >> 8) as u8; [v, v, v] }).collect() } else { pos.px.iter().flat_map(|p| [(p[0] >> 8) as u8, (p[1] >> 8) as u8, (p[2] >> 8) as u8]).collect() };
    // the black film edge that is part of the cut-out is not clipping in the picture: just what the cut-out really holds of it
    // (the growing stops at the holder's opening, so on a side it may be less than the setting, or nothing)
    let margin = cut.film_edge_for(s.rot);
    // the four measurements of the finished picture do not depend on one another: they run side by side, each on a core of its own (on one
    // core they took 60, 60, 40 and 30 ms of every preview, one after the other)
    let (zones, clip, mut conv_clip, hist) = std::thread::scope(|sc| {
        let zones = sc.spawn(|| zone_field(&rgb, pos.w, pos.h, 768));
        let clip = sc.spawn(|| clip_field(&rgb, pos.w, pos.h, 1536, margin));
        let conv_clip = sc.spawn(|| clip_field_from_flags(&pos.clip, pos.w, pos.h, 1536, margin));
        // how the light is spread over the picture: 256 steps of its lightness (a grey picture has it in every channel: no sum needed)
        let hist = sc.spawn(|| {
            let mut hist = vec![0u32; 256];
            if pos.gray { for p in rgb.chunks_exact(3) { hist[p[0] as usize] += 1; } }
            else { for p in rgb.chunks_exact(3) { hist[((0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32 + 0.5) as usize).min(255)] += 1; } }
            hist
        });
        (zones.join().expect("zones"), clip.join().expect("clip"), conv_clip.join().expect("clip of the conversion"), hist.join().expect("histogram"))
    });
    // the hints about the measurement are about what the conversion cuts off, whatever burn and dodge did to the marks after it
    if !pos.clip_plain.is_empty() { conv_clip.set_plain_shares(&pos.clip_plain, pos.w, pos.h, margin); }
    Ok(Out::Result { w: pos.w, h: pos.h, rgb, note: cut.note.clone(), overlays, zones, clip, conv_clip, hist, info: ResultInfo { w: pos.w, h: pos.h, st: pos.step, cw: cut.cw, ch: cut.ch, geom: cut.geom, rot: s.rot % 4, flip: s.flip, framed: cut.framed, base: cut.base, density_range: measured.density_range(), clip_ends: measured.clip_ends(), grade_middle: pos.grade_middle, frame: Some(frame_key(s)), check } })
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, start: Option<PathBuf>) -> Self {
        let (tx, rx) = channel();
        let (preview_tx, preview_rx) = channel();
        let (t, c) = (tx.clone(), cc.egui_ctx.clone());
        let ahead: Prefetch = Arc::new((std::sync::Mutex::new(PrefetchState::default()), std::sync::Condvar::new()));
        let (prefetch_tx, prefetch_rx) = channel();
        let a2 = ahead.clone();
        std::thread::spawn(move || prefetch_thread(prefetch_rx, a2));
        std::thread::spawn(move || preview_thread(preview_rx, t, c, ahead));
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let mut app = Self {
            folder: None, zone_mode: match std::env::var("NEGCONVERT_SHOT_ZONES").as_deref() { Ok("kleur") => ZoneMode::Color, Ok("grijs") => ZoneMode::Gray, Ok("raster") => ZoneMode::Grid, _ => ZoneMode::Off }, zone_field: None, zone_id: 0, zone_tex: None, zone_hover: None, zone_focus: None, focus_kept: std::collections::HashMap::new(), injected: Default::default(), canvas_geo: None, rc_targets: Vec::new(), rc_phase: 0, rc_idx: 0, rc_at: None, rc_pan: None, log_spots: None, clip_hi: std::env::var("NEGCONVERT_SHOT_CLIP").is_ok(), clip_lo: std::env::var("NEGCONVERT_SHOT_CLIP").is_ok(), clip_field: None, conv_clip_field: None, clip_conv: std::env::var("NEGCONVERT_SHOT_CLIP").as_deref() != Ok("beeld"), clip_tex: None, clip_black: std::env::var("NEGCONVERT_CLIP_BLACK").ok().and_then(|v| v.parse().ok()).unwrap_or(negconvert::zone0_max()), clip_white: std::env::var("NEGCONVERT_CLIP_WHITE").ok().and_then(|v| v.parse().ok()).unwrap_or(negconvert::zone10_min()), hist: None, zone_under: None, dodge_sel: 0, dodge_paint: false, dodge_radius: 150.0, dodge_opacity: 100.0, dodge_hardness: 50.0, live: None, shown_seq: 0, warn_since: None, drawing: Vec::new(), dodge_cut: false, drawing_cut: false, dodge_tex: HashMap::new(), show_selection: std::env::var("NEGCONVERT_HIDESEL").is_err(), tab: match std::env::var("NEGCONVERT_SHOT_TAB").as_deref() { Ok("film") => Tab::Film, Ok("kader") => Tab::Frame, Ok("conversie") => Tab::Conversion, Ok("export") => Tab::Export, Ok("instellingen") => Tab::Settings, Ok("burn") => Tab::BurnDodge, Ok("retouch") => Tab::Retouch, Ok("kopieer") => Tab::Copy, Ok("licht") => Tab::Light, _ => Tab::Film }, film: FilmInfo::default(), history: load_history(), files: vec![], selected: 0, settings: HashMap::new(), thumbs: HashMap::new(), thumb_edited: HashSet::new(), finished_psd: HashSet::new(),
            view: View::Result, preview: None, preview_note: String::new(), preview_error: None, result_info: None, dust_mode: false, dust_radius: 40.0, suggest_sens: 70.0, slim_suggest: std::env::var("NEGCONVERT_SLIM").is_ok(), quiet_suggest: std::env::var("NEGCONVERT_QUIET").is_ok(), show_measure: false, lens_list: None, lens_filter: String::new(), flat_names: negconvert::flatfield::names(), flat_shown: None, flat_new_name: String::new(), flat_busy: false, flat_status: String::new(), flat_delete_ask: false,
            pick_colour: false, colour_drag: None, suggestions: Vec::new(), spots_undo: None, spot_stroke: None, stroke_n: 0, last_added: 0, play_idx: 0, play_at: None, film_measure: None, follow: None, follow_run: 0, follow_stop: Arc::new(AtomicBool::new(false)), follow_source: Vec::new(), follow_rows: Vec::new(), follow_added: Vec::new(), follow_failed: 0, grade_progress: None, grade_run: 0, grade_stop: Arc::new(AtomicBool::new(false)), grade_rows: Vec::new(), grade_proposed: None, grade_undo: Vec::new(), wipe_ask: None, wipe_undo: None, film_run: 0, film_frames: Vec::new(), film_levels: None, pick_base: false, pick_white: false, sheet: Default::default(), sheet_progress: None, sheet_done: None, sheet_stop: Arc::new(AtomicBool::new(false)), shots: HashMap::new(), shots_run: Default::default(), crop_undo: None, pick_from: None, pending_base: None, export_psd: false, export_tiff: false, export_dng: false, export_tiff_gray: false, export_packing: negconvert::TiffPacking::Zip, export_jpg: false, export_jpg_quality: negconvert::DEFAULT_JPG_QUALITY, export_dialog: None, export_skip: HashSet::new(), sections: { let mut s = load_sections(); s.entry("export_kies".to_string()).or_insert(false); s }, copy_on: standard_copy_groups(), copy_to: None, preview_of: None, placeholder: None, brush: negconvert::Mode::Remove, brush_feather: 50.0, brush_opacity: 100.0, show_spots: true, sel_spot: None, src_drag: false, handle_at: None, preview_luma: None, zoom: 1.0, pan: egui::vec2(0.5, 0.5), scan_view: None, grip: None,
            busy: false, fast_pending: false, seq: 0, overwrite: false, status: tr!("Kies een map met gescande negatieven of digitale foto's (camera-raw).", "Choose a folder with scanned negatives or digital photos (camera raws).").into(),
            batch: None, frames: 0, shot_asked: false, dirty: false, last_change: std::time::Instant::now(), asked_at: std::time::Instant::now(), bench_n: 0, simdrag_n: 0, loupe_on: false, loupe_at: None, loupe_tex: None, loupe_seq: 0, loupe_shown: 0, loupe_panel: None, loupe_panel_at: None, loupe_pending: false, simdrag_moved: false, sim_n: 0, sim_at: None, bench_next_at: None, preview_tx, prefetch_tx, last_prefetch: None, tx, rx,
        };
        if let Some(p) = start { app.open_folder(&cc.egui_ctx, p); }
        if std::env::var("NEGCONVERT_SHOT_MEASURE").is_ok() { app.tab = Tab::Conversion; app.show_measure = true; if let Some(st) = app.settings_of() { st.border = Some(8.0); } }
        if std::env::var("NEGCONVERT_SHOT_LENS").is_ok() { if let Some(st) = app.settings_of() { st.lens_on = true; st.lens_ca = true; } app.request_preview(); }
        // test aid: NEGCONVERT_SHOT_RIGHT=1 starts with "rechter negatief" on for the first negative
        if std::env::var("NEGCONVERT_SHOT_RIGHT").is_ok() {
            if let Some(st) = app.settings_of() { st.right = true; }
            app.request_preview();
        }
        app
    }

    fn open_folder(&mut self, ctx: &egui::Context, dir: PathBuf) {
        self.files = film_files(&dir);
        self.status = if self.files.is_empty() { trf!("Geen camera-raws in {}", "No camera raws in {}", dir.display()) } else if load_film_info(&dir).digitaal { trf!("{} foto's in {}", "{} photos in {}", self.files.len(), dir.display()) } else { trf!("{} negatieven in {}", "{} negatives in {}", self.files.len(), dir.display()) };
        self.folder = Some(dir.clone());
        // the light fields of this film lie with it (the folder `lichtveld` next to the negatives)
        negconvert::flatfield::set_film_dir(Some(&dir));
        self.flat_names = negconvert::flatfield::names();
        self.film = load_film_info(&dir);
        self.selected = 0;
        // what was set for these negatives last time (picked dust, picture areas, rotation...)
        self.settings = load_settings(&dir).into_iter().map(|(n, s)| (dir.join(n), s)).filter(|(p, _)| self.files.contains(p)).collect();
        if !self.settings.is_empty() { self.status += &trf!(" ({} met bewaarde instellingen)", " ({} with saved settings)", self.settings.len()); }
        // how sharp the scans were found to be last time
        self.focus_kept = negconvert::focus::load_kept(&dir).into_iter().map(|(n, c)| (dir.join(n), c)).filter(|(p, _)| self.files.contains(p)).collect();
        self.fill_digital();
        self.thumbs.clear();
        self.thumb_edited.clear();
        self.forget_picture();
        // what was picked or measured for the film that was open says nothing about this one (a measurement still running is ignored)
        self.pending_base = None;
        self.pick_base = false;
        self.film_run += 1;
        self.film_measure = None;
        self.film_frames.clear();
        self.film_levels = None;
        // ... nor does a search for spots in the film that was open
        self.follow_stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.follow_run += 1;
        self.follow = None;
        self.follow_rows.clear();
        self.follow_added.clear();
        // ... nor does a choice of grades
        self.grade_stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.grade_run += 1;
        self.grade_progress = None;
        self.grade_rows.clear();
        self.grade_proposed = None;
        self.grade_undo.clear();
        self.wipe_ask = None;
        self.wipe_undo = None;
        self.export_skip.clear();
        self.view = View::Result;
        self.refresh_done();
        // the small pictures come from the folder `thumbnails` when they are there, else they are made (a few at a time)
        // and saved for the next time
        let files = Arc::new(self.files.clone());
        let next = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 4);
        for _ in 0..workers {
            let (files, next, tx, c) = (files.clone(), next.clone(), self.tx.clone(), ctx.clone());
            std::thread::spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(f) = files.get(i) else { break };
                if let Ok(th) = ensure_thumb(f) { let _ = tx.send(Msg::Thumb(f.clone(), th.w, th.h, th.rgb, th.edited)); c.request_repaint(); }
            });
        }
        self.read_shots(ctx);
        self.set_placeholder(ctx);
        self.request_preview();
    }

    /// Asks every photo of a digital folder with what and when it was taken. Reading for a folder that was left stops.
    fn read_shots(&mut self, ctx: &egui::Context) {
        self.shots.clear();
        let run = self.shots_run.fetch_add(1, Ordering::Relaxed) + 1;
        if !self.film.digitaal { return; }
        let (files, now, tx, c) = (self.files.clone(), self.shots_run.clone(), self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            for f in files {
                if now.load(Ordering::Relaxed) != run { break; }
                let shot = negconvert::digitaal::shot_of(&f);
                if tx.send(Msg::Shot(run, f, shot)).is_err() { break; }
                c.request_repaint();
            }
        });
    }

    /// Under the name of a digital photo: when and how it was taken, and with what.
    fn shot_label(&self, ui: &mut egui::Ui) {
        let Some(shot) = self.current().and_then(|p| self.shots.get(p)) else { return };
        let join = |parts: [String; 2]| parts.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  ·  ");
        for line in [join([shot.when(), shot.how()]), join([shot.camera.clone(), shot.lens.clone()])] {
            if !line.is_empty() { ui.label(egui::RichText::new(line).weak()); }
        }
    }

    /// Writes the settings of all negatives next to them, so a later session can carry on (more dust, say).
    /// In a folder of digital photos every photo starts from the settings of a digital photo (not mirrored, no film edge).
    fn fill_digital(&mut self) {
        if !self.film.digitaal { return; }
        for p in &self.files { self.settings.entry(p.clone()).or_insert_with(negconvert::digital_settings); }
    }

    /// The folder is film from now on, or digital photos. What was set for the look stays; what only belongs to the one kind changes.
    fn set_digital(&mut self, ctx: &egui::Context, on: bool) {
        let Some(dir) = self.folder.clone() else { return };
        if self.batch.is_some() { self.status = tr!("Wacht tot het omzetten klaar is.", "Wait until converting is done.").into(); return; }
        self.stop_film_jobs();
        self.film.digitaal = on;
        if let Err(e) = save_film_info(&dir, &self.film) { self.status = e; self.film.digitaal = !on; return; }
        let film = Settings::default();
        for st in self.settings.values_mut() {
            st.digital = on;
            if on { (st.flip, st.mono, st.edge, st.film_base, st.right) = (false, false, 0.0, None, false); }
            else { (st.flip, st.mono, st.edge) = (film.flip, film.mono, film.edge); }
        }
        self.save_now();
        self.wipe_undo = None;
        self.grade_undo.clear();
        self.open_folder(ctx, dir);
    }

    /// Keeps what the focus check found for a scan: the sharpness is a property of the scan, so it is shown on every tab and kept in the folder.
    fn keep_focus(&mut self, path: PathBuf, f: negconvert::focus::FocusCheck) {
        if self.focus_kept.get(&path) == Some(&f) { return; }
        self.focus_kept.insert(path, f);
        let Some(dir) = self.folder.clone() else { return };
        let by_name: std::collections::HashMap<String, negconvert::focus::FocusCheck> = self.focus_kept.iter().filter_map(|(p, c)| p.file_name().and_then(|n| n.to_str()).map(|n| (n.to_string(), *c))).collect();
        // a folder that can not be written to just does not keep it
        let _ = negconvert::focus::save_kept(&dir, &by_name);
    }

    fn save_now(&mut self) {
        self.dirty = false;
        let Some(dir) = self.folder.clone() else { return };
        let by_name: std::collections::HashMap<String, Settings> = self.settings.iter().filter_map(|(p, s)| p.file_name().and_then(|n| n.to_str()).map(|n| (n.to_string(), s.clone()))).collect();
        if let Err(e) = save_settings(&dir, &by_name) { self.status = e; }
        // the light fields in use go with the film: one that lies only in the library of this login is copied next to the negatives
        let mut used: Vec<String> = by_name.values().filter_map(|s| s.flat.clone()).filter(|n| !n.trim().is_empty()).collect();
        used.sort();
        used.dedup();
        for n in used {
            match negconvert::flatfield::copy_to_film(&n) { Ok(Some(_)) => self.flat_names = negconvert::flatfield::names(), Ok(None) => {}, Err(e) => self.status = e }
        }
    }

    /// Takes all hand-picked spots of the current negative away, keeping them so they can be put back.
    fn wipe_spots(&mut self) -> bool {
        let cur = self.files.get(self.selected).cloned();
        let (Some(cur), Some(st)) = (cur, self.settings_of()) else { return false };
        let old = std::mem::take(&mut st.spots);
        if old.is_empty() { return false; }
        self.sel_spot = None;
        dlog(&format!("knop: alle {} plekjes gewist (terugzetten kan)", old.len()));
        self.spots_undo = Some((cur, old));
        true
    }

    /// Puts back what [`wipe_spots`] took away.
    fn restore_spots(&mut self) -> bool {
        let Some((p, old)) = self.spots_undo.take() else { return false };
        let Some(st) = self.settings.get_mut(&p) else { return false };
        dlog(&format!("knop: {} plekjes teruggezet", old.len()));
        st.spots = old;
        self.sel_spot = None;
        true
    }

    fn touched(&mut self) { self.dirty = true; self.last_change = std::time::Instant::now(); }

    /// Keeps `flat_shown` the light field of the negative on screen (read again when it is another one, or the language changed).
    fn sync_flat(&mut self, ctx: &egui::Context) {
        let want = self.current().and_then(|p| self.settings.get(p)).and_then(|s| s.flat.clone()).filter(|n| !n.trim().is_empty());
        let english = negconvert::english();
        let fresh = match (&want, &self.flat_shown) { (None, None) => true, (Some(w), Some(sh)) => sh.name == *w && sh.english == english, _ => false };
        if fresh { return; }
        self.flat_shown = want.map(|name| {
            let body = negconvert::flatfield::load(&name).map(|f| {
                let (w, h, rgb) = f.heatmap(0.4, 2);
                let m = &f.info.measure;
                FlatBody {
                    title: f.info.title(),
                    verdict: trf!("Lichtafval: {} ({:.2} stop op het slechtste punt)", "Light falloff: {} ({:.2} stop at the worst place)", m.verdict(), m.worst()),
                    report: m.report(),
                    tex: ctx.load_texture(format!("lichtveld-{name}"), egui::ColorImage::from_rgb([w, h], &rgb), egui::TextureOptions::LINEAR),
                    size: [w, h],
                }
            });
            FlatShown { name, english, body }
        });
    }

    /// Asks for a photo of the light and makes a light field of it, in a thread of its own (reading the photo takes a few seconds); the answer
    /// comes as [`Msg::Flat`].
    fn start_flat_new(&mut self, ctx: &egui::Context) {
        if self.flat_busy { return; }
        self.flat_busy = true;
        self.flat_status.clear();
        let (tx, c, name) = (self.tx.clone(), ctx.clone(), self.flat_new_name.clone());
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new().set_title(tr!("Foto van het licht (de filmhouder zonder film)", "Photo of the light (the film holder without film)")).add_filter("RAW", &["dng", "DNG", "arw", "ARW", "rw2", "RW2"]).pick_file();
            let answer = match picked {
                None => Err(String::new()),
                Some(p) => negconvert::flatfield::make_from_file(&p, &name, negconvert::flatfield::SMOOTH_DEFAULT).and_then(|f| negconvert::flatfield::save(&f).map(|_| f.info.name.clone())),
            };
            let _ = tx.send(Msg::Flat(answer));
            c.request_repaint();
        });
    }

    /// Reads the next negative ahead in the background (called once the current one is on screen, so the two don't compete).
    fn prefetch_next(&mut self) {
        if std::env::var("NEGCONVERT_NOPREFETCH").is_ok() { return; }
        let Some(next) = self.files.get(self.selected + 1).cloned() else { return };
        if self.last_prefetch.as_ref() != Some(&next) {
            self.last_prefetch = Some(next.clone());
            let settings = self.settings.get(&next).or_else(|| self.files.get(self.selected).and_then(|p| self.settings.get(p))).cloned().unwrap_or_default();
            let _ = self.prefetch_tx.send((next, settings));
        }
    }

    /// The bar under the picture: how the zones are shown, and their key (a cell per zone, with its share of the picture).
    fn zone_bar(&mut self, ui: &mut egui::Ui) {
        // on black, so what stands in it stays readable whatever the picture above it looks like
        egui::Panel::bottom("zones").frame(egui::Frame::new().fill(egui::Color32::BLACK).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            // what is known of this scan: how sharp it is (the same on every tab: it is the scan's), and what was found and done to it
            let focus = self.current().and_then(|p| self.focus_kept.get(p)).copied();
            let note = if self.view == View::Result && !self.busy && !self.preview_note.is_empty() { Some(self.preview_note.clone()) } else { None };
            if focus.is_some() || note.is_some() {
                ui.horizontal(|ui| {
                    if let Some(f) = focus {
                        let tone = match f.verdict() {
                            negconvert::focus::Verdict::Sharp => egui::Color32::from_rgb(120, 190, 120),
                            negconvert::focus::Verdict::Doubtful => egui::Color32::from_rgb(235, 190, 90),
                            negconvert::focus::Verdict::Soft => egui::Color32::from_rgb(235, 120, 100),
                        };
                        ui.colored_label(tone, f.short()).on_hover_text(format!("{}\n\n{}", f.summary(), f.advice()));
                        if note.is_some() { ui.separator(); }
                    }
                    if let Some(n) = &note { ui.add(egui::Label::new(egui::RichText::new(n).size(13.0).color(egui::Color32::from_gray(190))).truncate()).on_hover_text(n); }
                });
            }
            ui.horizontal(|ui| {
                ui.label(tr!("Zones:", "Zones:"));
                for (mode, label) in [(ZoneMode::Off, tr!("Uit", "Off")), (ZoneMode::Color, tr!("Kleur", "Color")), (ZoneMode::Gray, tr!("Grijs", "Grey")), (ZoneMode::Grid, tr!("Raster", "Grid"))] {
                    if ui.selectable_label(self.zone_mode == mode, label).clicked() { self.zone_mode = mode; }
                }
                self.zone_hover = None;
                if self.zone_mode == ZoneMode::Off { return; }
                ui.separator();
                let shares = self.zone_field.as_ref().map(|f| f.shares).unwrap_or([0.0; ZONES]);
                for z in 0..ZONES {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(34.0, 24.0), egui::Sense::hover());
                    let c = ZONE_COLORS[z];
                    let painter = ui.painter();
                    painter.rect_filled(rect, 3.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
                    let light = (c[0] as u32 + c[1] as u32 + c[2] as u32) > 380;
                    painter.text(rect.center(), egui::Align2::CENTER_CENTER, ZONE_ROMAN[z], egui::FontId::proportional(13.0), if light { egui::Color32::BLACK } else { egui::Color32::WHITE });
                    if resp.hovered() { painter.rect_stroke(rect.expand(1.0), 3.0, egui::Stroke::new(2.0, egui::Color32::WHITE), egui::StrokeKind::Outside); self.zone_hover = Some(z as u8); }
                    resp.on_hover_text(trf!("Zone {}: {:.0}% van het beeld", "Zone {}: {:.0}% of the picture", ZONE_ROMAN[z], shares[z] * 100.0));
                }
                ui.separator();
                match (self.zone_hover, self.zone_under) {
                    (Some(z), _) => { ui.label(trf!("Zone {} · {:.0}% van het beeld", "Zone {} · {:.0}% of the picture", ZONE_ROMAN[z as usize], shares[z as usize] * 100.0)); }
                    (None, Some(z)) => { ui.label(trf!("Onder de muis: zone {}", "Under the pointer: zone {}", ZONE_ROMAN[z as usize])); }
                    _ => {}
                }
            });
            ui.horizontal(|ui| {
                ui.label(tr!("Clipping:", "Clipping:"));
                // on paper (Multigrade) the conversion does not cut at a white and black point: the paper runs into its own white and black
                let on_paper = self.current().and_then(|p| self.settings.get(p)).is_some_and(|s| negconvert::paper_grade_of(s).is_some());
                if ui.selectable_label(self.clip_conv, tr!("Conversie", "Conversion")).on_hover_text(if on_paper { tr!("Wat op het papier zuiver wit of zuiver zwart wordt (gradatie, belichting, witten en zwarten en de toonkromme tellen mee). De blanke film telt niet mee in de oranje waarschuwing, maar kleurt wel blauw als ze in zone 0 valt.", "What becomes pure white or pure black on the paper (grade, exposure, whites and blacks and the tone curve count). Clear film does not count for the orange warning, but it does turn blue when it falls in zone 0.") } else { tr!("Wat de conversie zelf afknipt: delen van het negatief voorbij de wit- of zwartpunt. Dit is wat verloren gaat bij het omzetten.", "What the conversion itself cuts off: parts of the negative beyond the white or black point. This is what is lost in converting.") }).clicked() { self.clip_conv = true; }
                if ui.selectable_label(!self.clip_conv, tr!("Beeld", "Picture")).on_hover_text(tr!("Wat in het voorbeeld zuiver wit of zuiver zwart is, na alle correcties (tooncurve, zones, Burn & Dodge).", "What is pure white or pure black in the preview, after all corrections (tone curve, zones, Burn & Dodge).")).clicked() { self.clip_conv = false; }
                ui.separator();
                let field = if self.clip_conv { &self.conv_clip_field } else { &self.clip_field };
                let shares = field.as_ref().map(|c| if self.clip_conv { (c.highlights, c.shadows) } else { c.shares_at(self.clip_black, self.clip_white) });
                let (hi, lo) = (shares.map(|s| s.0), shares.map(|s| s.1));
                // a dash while this negative has not been measured
                let pct = |v: Option<f32>| match v { None => "– ".to_string(), Some(v) if v > 0.0 && v < 0.0005 => decimals("<0.1".to_string()), Some(v) => decimals(format!("{:.1}", v * 100.0)) };
                let (tip_hi, tip_lo) = if self.clip_conv && on_paper {
                    (tr!("Rood op het beeld: wat op het papier zuiver wit wordt, en alles wat in zone X valt: wit zonder tekening. Burn & Dodge telt mee: waar je de lichten donkerder maakt, verdwijnt de waarschuwing.", "Red on the picture: what becomes pure white on the paper, and everything that falls in zone X: white without detail. Burn & Dodge counts: where you darken the highlights the warning disappears."), tr!("Blauw op het beeld: wat op het papier zuiver zwart wordt, en alles wat in zone 0 valt: zwart zonder tekening.", "Blue on the picture: what becomes pure black on the paper, and everything that falls in zone 0: black without detail."))
                } else if self.clip_conv {
                    (tr!("Rood op het beeld: wat de conversie op de witpunt afknipt (te dicht in het negatief) en alles wat na de conversie in zone X valt: wit zonder tekening, ook al is zone X voor de computer geen enkele waarde. Waar je met Burn & Dodge de lichten donkerder maakt verdwijnt die waarschuwing; wat de conversie op de witpunt afknipt blijft gemarkeerd tot de lichten echt omlaag zijn; wat daarna nog in zone X valt, blijft rood.", "Red on the picture: what the conversion cuts off at the white point (too dense in the negative) and everything that falls in zone X after the conversion: white without detail, even though zone X is not a single value to the computer. Where you darken the highlights with Burn & Dodge that warning disappears; what the conversion cuts off at the white point stays marked until the highlights really come down; what still falls in zone X after that stays red."), tr!("Blauw op het beeld: wat de conversie op de zwartpunt afknipt (te dun in het negatief) en alles wat na de conversie in zone 0 valt: zwart zonder tekening, ook al is zone 0 voor de computer geen enkele waarde Waar je met Burn & Dodge de schaduwen opheldert verdwijnt die waarschuwing; wat de conversie op de zwartpunt afknipt is nul en blijft gemarkeerd, tenzij Zwartclip boven 0 of een selectie de zwarten echt optilt; wat daarna nog in zone 0 valt, blijft blauw (Zwartclip +5 tilt zwart er helemaal uit).", "Blue on the picture: what the conversion cuts off at the black point (too thin in the negative) and everything that falls in zone 0 after the conversion: black without detail, even though zone 0 is not a single value to the computer. Where you lighten the shadows with Burn & Dodge that warning disappears; what the conversion cuts off at the black point is zero and stays marked, unless Black clip above 0 or a selection really lifts the blacks; what still falls in zone 0 after that stays blue (Black clip +5 lifts black out of it completely)."))
                } else {
                    (tr!("Rood op het beeld: alles wat zo licht is dat het op papier als wit afdrukt (alle kanalen op of boven de witgrens hiernaast)", "Red on the picture: everything so light that it prints as white on paper (all channels at or above the white limit shown here)"), tr!("Blauw op het beeld: alles wat zo donker is dat het op papier als zwart afdrukt (alle kanalen op of onder de zwartgrens hiernaast)", "Blue on the picture: everything so dark that it prints as black on paper (all channels at or below the black limit shown here)"))
                };
                // what a lot of red in the highlights says about the negative, and what can still be done about it
                let tip_hi = format!("{tip_hi}\n\n{}", tr!(
                    "Veel rood in de lichten? Wit zonder tekening is in het negatief de dichtste plek, en daar valt niets meer uit terug te halen. Meestal is het negatief te lang ontwikkeld of te ruim belicht, of had het onderwerp meer contrast dan de film aankan (een te donker belichte scan kan het ook geven). Op een spiegeling of een lichtbron is het normaal. Doordrukken (Burn & Dodge) haalt de markering weg, maar brengt geen tekening terug in lichten die al dichtgelopen waren; het werkt wel bij een vlak negatief waar de tekening nog in zit.",
                    "A lot of red in the highlights? White without detail is the densest part of a negative, and nothing can be brought back from it. Usually the negative was developed too long or exposed too much, or the subject had more contrast than the film can hold (a scan that is exposed too dark can do it too). On a specular reflection or a light source it is normal. Burning in (Burn & Dodge) removes the marking, but does not bring detail back in highlights that had already blocked up; it does work on a flat negative that still holds the detail."));
                if ui.selectable_label(self.clip_hi, egui::RichText::new(trf!("Hoge lichten (wit) {}%", "Highlights (white) {}%", pct(hi))).color(egui::Color32::from_rgb(255, 90, 90))).on_hover_text(tip_hi).clicked() { self.clip_hi = !self.clip_hi; }
                if ui.selectable_label(self.clip_lo, egui::RichText::new(trf!("Schaduwen (zwart) {}%", "Shadows (black) {}%", pct(lo))).color(egui::Color32::from_rgb(110, 170, 255))).on_hover_text(tip_lo).clicked() { self.clip_lo = !self.clip_lo; }
                if !self.clip_conv {
                    ui.separator();
                    ui.label(tr!("Papier:", "Paper:"));
                    let zone_of = |v: u8| negconvert::zone_of(v as f32 / 255.0);
                    ui.add(egui::DragValue::new(&mut self.clip_black).range(0..=60).prefix(tr!("zwart tot ", "black up to "))).on_hover_text(trf!("Zone 0 is zwart zonder tekening, en voor de computer is dat geen enkele waarde maar een heel bereik: alles tot en met {} (0-255, minder dan een halve zone) is clipping. Nu ingesteld op zone {:.1} en lager. Zet 1 voor alleen zuiver zwart.", "Zone 0 is black without detail, and to the computer that is not a single value but a whole range: everything up to {} (0-255, less than half a zone) is clipping. Now set to zone {:.1} and lower. Set 1 for pure black only.", negconvert::zone0_max(), zone_of(self.clip_black)));
                    ui.add(egui::DragValue::new(&mut self.clip_white).range(200..=255).prefix(tr!("wit vanaf ", "white from "))).on_hover_text(trf!("Zone X is wit zonder tekening, en voor de computer is dat geen enkele waarde maar een heel bereik: alles vanaf {} (0-255, minder dan een halve zone onder zuiver wit) is clipping. Nu ingesteld op zone {:.1} en hoger. Zet 254 voor alleen zuiver wit.", "Zone X is white without detail, and to the computer that is not a single value but a whole range: everything from {} (0-255, less than half a zone below pure white) is clipping. Now set to zone {:.1} and higher. Set 254 for pure white only.", negconvert::zone10_min(), zone_of(self.clip_white)));
                }
            });
            // hints: more cut off than was asked for, and a flat picture
            ui.horizontal_wrapped(|ui| {
                let amber = egui::Color32::from_rgb(235, 190, 90);
                if let Some(c) = self.conv_clip_field.as_ref().filter(|c| c.w > 0 && self.clip_conv) {
                    let (set_hi, set_lo) = self.current().and_then(|p| self.settings.get(p)).map(|s| (negconvert::white_clip_fraction(s.white_clip) * 100.0, negconvert::black_clip_fraction(s.black_clip) * 100.0)).unwrap_or((0.3, 0.3));
                    let (hi, lo) = (c.plain_highlights * 100.0, c.plain_point_shadows * 100.0);
                    let paper = self.current().and_then(|p| self.settings.get(p)).is_some_and(|s| negconvert::paper_grade_of(s).is_some());
                    // on paper this is the choice of grade and exposure, not a matter of the measuring area: what is left after Burn &
                    // Dodge, of this negative (not of the one before while its preview is on its way). Black is not reported when
                    // Zwartclip above 0 or the black level lift it off pure black afterwards
                    if paper && self.preview_of.as_ref() == self.current() {
                        let lifted = self.current().and_then(|p| self.settings.get(p)).is_some_and(|s| s.black_clip > 0.0 || s.black_level >= 0.5);
                        let (hi, lo) = (c.point_highlights * 100.0, if lifted { 0.0 } else { c.point_shadows * 100.0 });
                        let share = |v: f32| decimals(format!("{v:.1}"));
                        if hi > set_hi + 0.4 { ui.label(egui::RichText::new(trf!("{} % van het beeld wordt zuiver papierwit: kies een zachtere gradatie, zet Belichting lager of houd de lichten vast met Witclip boven 0.", "{} % of the picture becomes pure paper white: choose a softer grade, lower the Exposure or hold the highlights with White clip above 0.", share(hi))).color(amber)); }
                        if lo > set_lo + 0.4 { ui.label(egui::RichText::new(trf!("{} % van het beeld wordt zuiver zwart: kies een zachtere gradatie of zet Belichting hoger.", "{} % of the picture becomes pure black: choose a softer grade or raise the Exposure.", share(lo))).color(amber)); }
                    }
                    if !paper && hi > set_hi + 0.4 { ui.label(egui::RichText::new(trf!("De conversie knipt {} % van het beeld wit af, ingesteld is {} %: delen buiten het meetgebied zijn lichter dan de meting. Verklein de Randmarge (tabblad Conversie) of schuif de Witclip omhoog.", "The conversion clips {} % of the picture to white, {} % is set: parts outside the measured area are lighter than the measurement. Make the Border buffer smaller (Conversion tab) or move the White clip up.", decimals(format!("{hi:.1}")), decimals(format!("{set_hi:.1}")))).color(amber)); }
                    if !paper && lo > set_lo + 0.4 { ui.label(egui::RichText::new(trf!("De conversie knipt {} % van het beeld zwart af, ingesteld is {} %: delen buiten het meetgebied zijn dunner dan de meting. Verklein de Randmarge (tabblad Conversie).", "The conversion clips {} % of the picture to black, {} % is set: parts outside the measured area are thinner than the measurement. Make the Border buffer smaller (Conversion tab).", decimals(format!("{lo:.1}")), decimals(format!("{set_lo:.1}")))).color(amber)); }
                }
                // a picture with nothing at pure white or pure black is flat: it has not been given its full range
                if let Some(c) = self.clip_field.as_ref().filter(|c| c.w > 0) {
                    // the darkest tones lie at the black level, not at 0: "real black" is what lies there
                    let floor = self.current().and_then(|p| self.settings.get(p)).map(|s| s.black_level).unwrap_or(negconvert::DEFAULT_BLACK_LEVEL).round().clamp(0.0, 80.0) as u8;
                    let (hi_share, lo_share) = c.shares_at(floor.saturating_add(1), 254);
                    // with Witclip / Zwartclip above 0 the lightest tones are bent down and the darkest lifted on purpose, and on paper (Multigrade)
                    // the toe and the shoulder keep them off pure white / black: not flat
                    let (recovering_hi, recovering_lo) = self.current().and_then(|p| self.settings.get(p)).map(|s| { let paper = negconvert::paper_grade_of(s).is_some(); (paper || negconvert::highlight_knee_stops(s.white_clip) > 0.0, paper || negconvert::shadow_knee(s.black_clip) > 0.0) }).unwrap_or((false, false));
                    let hint = match (hi_share < 0.0002 && !recovering_hi, lo_share < 0.0002 && !recovering_lo) {
                        (true, true) => Some(tr!("Niets zuiver wit of zwart in het beeld: het is waarschijnlijk flets", "Nothing pure white or black in the picture: it is probably flat")),
                        (true, false) => Some(tr!("Geen echt wit in het beeld: de lichten zijn waarschijnlijk flets", "No real white in the picture: the highlights are probably flat")),
                        (false, true) => Some(tr!("Geen echt zwart in het beeld: de schaduwen zijn waarschijnlijk flets", "No real black in the picture: the shadows are probably flat")),
                        (false, false) => None,
                    };
                    if let Some(h) = hint { ui.label(egui::RichText::new(h).color(amber)); }
                }
            });
        });
    }

    /// The Burn & Dodge page: the selections drawn on the picture, and what is done to each of them.
    fn dodge_panel(&mut self, ui: &mut egui::Ui, changed: &mut bool) {
        let mut focus: Option<u8> = None;
        egui::Panel::right("dodge").default_size(460.0).size_range(340.0..=900.0).resizable(true).show(ui, |ui| {
            let mut area = right_scroll(ui);
            if let Some(v) = std::env::var("NEGCONVERT_SHOT_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) { area = area.vertical_scroll_offset(v); }
            area.show(ui, |ui| {
                let Some(name) = self.current().and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(str::to_string) else { ui.label(tr!("Geen negatief gekozen.", "No negative selected.")); return; };
                ui.heading(tr!("Burn & Dodge", "Burn & Dodge"));
                ui.label(name);
                ui.add_space(4.0);
                let mut regions = self.settings_of().map(|s| s.dodge.clone()).unwrap_or_default();
                // the grade of the picture, when it is printed on Multigrade paper (a selection can be printed on another grade then)
                let paper = self.settings_of().and_then(|s| negconvert::paper_grade_of(s));
                let mut sel = self.dodge_sel.min(regions.len().saturating_sub(1));
                let (mut dirty, mut remove, mut want_sky) = (false, false, false);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new(tr!("Lucht automatisch selecteren", "Select the sky automatically"))).on_hover_text(tr!("Zoekt het gladde gebied dat aan de bovenkant van het beeld hangt (lucht en wolken, niet de gebouwen, bomen of de zwarte rand) en maakt er een selectie van, die je daarna met de pennen kunt bijwerken.", "Finds the smooth area hanging from the top of the picture (sky and clouds, not the buildings, trees or the black edge) and makes a selection of it, which you can then touch up with the pens.")).clicked() { want_sky = true; }
                    if ui.selectable_label(self.show_selection, tr!("Selectie tonen (M)", "Show selection (M)")).on_hover_text(tr!("Zet de oranje vlek en de lijnen van de selecties op het beeld aan of uit, om te zien wat je wijzigingen doen. Sneltoets: M.", "Turns the orange tint and the lines of the selections on the picture on or off, to see what your changes do. Shortcut: M.")).clicked() { self.show_selection = !self.show_selection; }
                });
                ui.horizontal_wrapped(|ui| {
                    for (i, r) in regions.iter().enumerate() {
                        let label = if r.name.is_empty() { trf!("Selectie {}", "Selection {}", i + 1) } else { r.name.clone() };
                        if ui.selectable_label(sel == i, label).clicked() { sel = i; }
                    }
                    if ui.button(tr!("+ Nieuwe selectie", "+ New selection")).clicked() { regions.push(Region::default()); sel = regions.len() - 1; dirty = true; }
                });
                let drawn = regions.get(sel).map(|r| r.has_shape()).unwrap_or(false);
                let has_mask = self.dodge_tex.contains_key(&sel);
                if regions.is_empty() { ui.add_space(6.0); ui.label(tr!("Teken op het beeld om te beginnen.", "Draw on the picture to start.")); }
                if let Some(r) = regions.get_mut(sel) {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(tr!("Pen:", "Pen:"));
                        if ui.selectable_label(!self.dodge_cut, egui::RichText::new(tr!("+ Toevoegen", "+ Add")).color(egui::Color32::from_rgb(255, 150, 30))).clicked() { self.dodge_cut = false; }
                        if ui.selectable_label(self.dodge_cut, egui::RichText::new(tr!("- Verwijderen", "- Remove")).color(egui::Color32::from_rgb(40, 210, 255))).clicked() { self.dodge_cut = true; }
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr!("Gereedschap:", "Tool:"));
                        if ui.selectable_label(!self.dodge_paint, tr!("Lijn (omsluiten)", "Line (enclose)")).on_hover_text(tr!("Teken een lijn die een gebied omsluit.", "Draw a line that encloses an area.")).clicked() { self.dodge_paint = false; }
                        if ui.selectable_label(self.dodge_paint, tr!("Kwast (verven)", "Brush (paint)")).on_hover_text(tr!("Verf over het beeld om delen aan de selectie toe te voegen of eruit te halen. Werkt in elke selectie, ook in een automatisch gevonden lucht.", "Paint over the picture to add parts to the selection or take them out. Works in every selection, also in a sky found automatically.")).clicked() { self.dodge_paint = true; }
                    });
                    if self.dodge_paint {
                        slider_d(ui, tr!("Kwastgrootte (pixels van de scan) — [ en ]", "Brush size (pixels of the scan) — [ and ]"), &mut self.dodge_radius, 10.0..=1000.0, 150.0);
                        slider_d(ui, tr!("Hardheid (%) — hoeveel van de kwast vol is; daarbuiten loopt hij zacht uit", "Hardness (%) — how much of the brush is solid; outside it fades out"), &mut self.dodge_hardness, 0.0..=100.0, 50.0);
                        slider_d(ui, tr!("Dekking (%) — wat één keer over een plek geeft; elke keer erbij bouwt op (toets 1-0)", "Opacity (%) — what one pass over a spot gives; every pass builds up (keys 1-0)"), &mut self.dodge_opacity, 1.0..=100.0, 100.0);
                    }
                    ui.horizontal(|ui| {
                        ui.label(tr!("Naam", "Name"));
                        dirty |= ui.add(egui::TextEdit::singleline(&mut r.name).hint_text(trf!("Selectie {}", "Selection {}", sel + 1)).desired_width(220.0)).changed();
                        dirty |= ui.checkbox(&mut r.on, tr!("Aan", "On")).changed();
                    });
                    // the warning has a place of its own (two lines high) so the page below does not jump when it comes and goes, and it
                    // only comes when the lines still enclose nothing after a moment: not while a picture is being made
                    let missing = drawn && !has_mask && !self.busy;
                    if missing { self.warn_since.get_or_insert_with(std::time::Instant::now); } else { self.warn_since = None; }
                    let show_warning = self.warn_since.is_some_and(|t| t.elapsed().as_secs_f32() > 1.5);
                    if missing && !show_warning { ui.ctx().request_repaint_after(std::time::Duration::from_millis(400)); }
                    ui.allocate_ui(egui::vec2(ui.available_width(), 38.0), |ui| {
                        ui.set_min_height(38.0);
                        if show_warning { ui.colored_label(egui::Color32::from_rgb(230, 170, 90), tr!("De lijnen sluiten nog niet: laat een lijn een andere kruisen, kom dichter bij het begin, of verhoog 'Gaten dichten'.", "The lines do not close yet: let a line cross another, come closer to the start, or raise 'Close gaps'.")); }
                    });
                    ui.separator();
                    ui.strong(tr!("Wat er met de selectie gebeurt", "What happens to the selection"));
                    dirty |= slider(ui, tr!("Lichter (+) of donkerder (−), in stops", "Lighter (+) or darker (−), in stops"), &mut r.ev, -3.0..=3.0);
                    dirty |= ui.checkbox(&mut r.before_curve, tr!("Licht v\u{f3}\u{f3}r de toonkromme (houdt tekening in lichten)", "Light before the tone curve (keeps detail in highlights)")).on_hover_text(tr!("Het licht gaat naar het negatief, v\u{f3}\u{f3}r de toonkromme, zoals onder een vergroter. Wat in de lichten (een heldere lucht) is afgeknepen, komt zo terug. Uit: het licht gaat naar het klare beeld, en wat wit is geworden wordt alleen grijs en vlak, zonder korrel.", "The light goes to the negative, before the tone curve, as under an enlarger. What was squeezed in the highlights (a bright sky) comes back this way. Off: the light goes to the finished picture, and what has become white only turns grey and flat, without grain.")).changed();
                    // Multigrade as under the enlarger: this part of the print on a softer or a harder paper
                    ui.add_space(4.0);
                    ui.add_enabled_ui(paper.is_some(), |ui| {
                        let mut own = r.grade.is_some();
                        if ui.checkbox(&mut own, tr!("Andere papiergraad voor deze selectie (Multigrade)", "Another paper grade for this selection (Multigrade)")).on_hover_text(tr!("Dit deel van de afdruk op zachter of harder papier, zoals in de doka met een ander filter. Het negatief wordt voor dit deel opnieuw op het papier gezet: de middentoon blijft staan, het contrast wordt zachter (00) of harder (5). Gaat voor de hele foto de gradatie omhoog of omlaag, dan blijft dit deel op zijn eigen gradatie.", "This part of the print on a softer or a harder paper, as in the darkroom with another filter. The negative is put on the paper again for this part: the middle tone stays, the contrast gets softer (00) or harder (5). When the grade of the whole picture goes up or down, this part keeps its own grade.")).changed() {
                            r.grade = if own { paper.or(Some(DEFAULT_GRADE)) } else { None };
                            dirty = true;
                        }
                        if let Some(g) = r.grade.as_mut() { dirty |= grade_slider(ui, tr!("Gradatie van deze selectie (00 = zacht, 5 = hard)", "Grade of this selection (00 = soft, 5 = hard)"), g); }
                    });
                    if paper.is_none() { ui.label(egui::RichText::new(tr!("Multigrade werkt bij zwart-wit met het tooncurveprofiel Multigrade.", "Multigrade works for black and white with the Multigrade tone profile.")).small().weak()); }
                    ui.add_space(4.0);
                    dirty |= slider(ui, tr!("Contrast (rekt de tonen, geen papier)", "Contrast (stretches the tones, no paper)"), &mut r.contrast, -100.0..=100.0);
                    dirty |= ui.checkbox(&mut r.invert, tr!("Omkeren: alles behalve de selectie", "Invert: everything but the selection")).changed();
                    ui.separator();
                    ui.strong(tr!("Zones in deze selectie", "Zones in this selection"));
                    dirty |= zone_sliders(ui, &mut r.zones, &mut focus);
                    dirty |= slider_d(ui, tr!("Veer naar de volgende zones (%)", "Feather to the next zones (%)"), &mut r.zone_feather, 0.0..=100.0, 70.0);
                    if r.zones.iter().any(|v| *v != 0.0) && ui.button(tr!("Zones terug op 0", "Zones back to 0")).clicked() { r.zones = [0.0; 11]; dirty = true; }
                    ui.separator();
                    ui.strong(tr!("De selectie zelf", "The selection itself"));
                    dirty |= slider_d(ui, tr!("Gladstrijken", "Smooth"), &mut r.smooth, 0.0..=100.0, 25.0);
                    dirty |= slider_d(ui, tr!("Zachte rand (veer)", "Soft edge (feather)"), &mut r.feather, 0.0..=100.0, 25.0);
                    dirty |= slider_d(ui, tr!("Gaten dichten", "Close gaps"), &mut r.gap, 0.0..=100.0, 15.0);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let any = r.has_shape() || !r.cuts.is_empty();
                        if ui.add_enabled(any, egui::Button::new(tr!("Laatste streek ongedaan", "Undo last stroke"))).clicked() { r.undo_stroke(); dirty = true; }
                        if ui.add_enabled(any, egui::Button::new(tr!("Selectie leegmaken", "Clear selection"))).clicked() { r.clear_strokes(); dirty = true; }
                        if ui.button(tr!("Selectie verwijderen", "Delete selection")).clicked() { remove = true; }
                    });
                }
                ui.separator();
                ui.checkbox(&mut self.show_selection, tr!("Selectie tonen op het beeld (M)", "Show selection on the picture (M)"));
                if remove && sel < regions.len() { regions.remove(sel); sel = sel.saturating_sub(1); dirty = true; }
                self.dodge_sel = sel;
                if dirty { if let Some(s) = self.settings_of() { s.dodge = regions; } *changed = true; }
                if want_sky { self.request_sky(); }
            });
        });
        self.zone_focus = focus;
    }

    /// The page with what is known about the whole film: shot with what, developed how. Saved in the folder at once.
    fn film_page(&mut self, ui: &mut egui::Ui) {
        let Some(folder) = self.folder.clone() else { ui.label(tr!("Open eerst een map met negatieven.", "Open a folder with negatives first.")); return; };
        let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or("film").to_string();
        let mut film = self.film.clone();
        let history = self.history.clone();
        let (mut changed, mut remember) = (false, false);
        let mut kind: Option<bool> = None;
        let found = negconvert::digitaal::together(self.files.iter().filter_map(|p| self.shots.get(p)));
        let (read, total) = (self.shots.len(), self.files.len());
        right_scroll(ui).show(ui, |ui| {
            ui.set_max_width(820.0);
            ui.heading(if film.digitaal { trf!("Foto's: {name}", "Photos: {name}") } else { trf!("Film: {name}", "Film: {name}") });
            ui.add_space(8.0);
            ui.strong(tr!("Wat staat er in deze map?", "What is in this folder?"));
            ui.horizontal(|ui| {
                if ui.selectable_label(!film.digitaal, tr!("Film (gescande negatieven)", "Film (scanned negatives)")).clicked() { kind = Some(false); }
                if ui.selectable_label(film.digitaal, tr!("Digitaal (foto's uit de camera)", "Digital (photos from the camera)")).clicked() { kind = Some(true); }
            });
            ui.label(egui::RichText::new(tr!("Dit geldt voor de hele map en wordt bij de map bewaard.", "This holds for the whole folder and is kept with the folder.")).small().weak());
            ui.add_space(12.0);
            ui.separator();
            if film.digitaal {
                ui.strong(tr!("Uit de foto's", "From the photos"));
                if read < total { ui.label(egui::RichText::new(trf!("lezen… {read} van de {total}", "reading… {read} of {total}")).small().weak()); }
                egui::Grid::new("uit_de_fotos").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                    for (label, value) in [(tr!("Camera", "Camera"), &found.camera), (tr!("Lens", "Lens"), &found.lens), (tr!("Datum", "Date"), &found.date)] {
                        ui.label(label);
                        if !value.is_empty() { ui.strong(value.as_str()); }
                        else if read < total { ui.label("…"); }
                        else { ui.label(egui::RichText::new(tr!("staat niet in de foto's", "not in the photos")).weak()); }
                        ui.end_row();
                    }
                });
                ui.add_space(12.0);
                ui.separator();
                ui.strong(tr!("Zelf invullen", "Fill in yourself"));
                ui.label(egui::RichText::new(tr!("Alleen als er iets anders moet staan, bijvoorbeeld als de klok van de camera verkeerd stond. Leeg is: zoals in de foto's.", "Only if it should say something else, for example when the camera's clock was wrong. Empty means: as in the photos.")).small().weak());
            } else {
                ui.strong(tr!("Opname", "Shooting"));
            }
            let camera_hint = match (film.digitaal, found.camera.is_empty()) {
                (true, false) => found.camera.clone(),
                (true, true) => tr!("bijvoorbeeld Sony A7R IV", "for example Sony A7R IV").to_string(),
                _ => tr!("bijvoorbeeld Mamiya RB67", "for example Mamiya RB67").to_string(),
            };
            { let (c, r) = gear_field(ui, &history, tr!("Camera", "Camera"), "camera", &mut film.camera, &camera_hint, &[]); changed |= c; remember |= r; }
            if !film.digitaal {
                { let (c, r) = gear_field(ui, &history, tr!("Film", "Film"), "film", &mut film.film, tr!("bijvoorbeeld Ilford HP5+ 400", "for example Ilford HP5+ 400"), &[]); changed |= c; remember |= r; }
                { let (c, r) = gear_field(ui, &history, tr!("Filmformaat", "Film format"), "formaat", &mut film.formaat, "135, 120 6x7, 4x5…", &["135", "120 6x4,5", "120 6x6", "120 6x7", "120 6x9", "4x5 inch", "5x7 inch", "8x10 inch"]); changed |= c; remember |= r; }
            }
            ui.label(if film.digitaal { tr!("Datum", "Date") } else { tr!("Datum (meestal jaar en maand)", "Date (usually year and month)") });
            let date_hint = if film.digitaal && !found.date.is_empty() { found.date.clone() } else { tr!("JJJJ, JJJJ-MM of JJJJ-MM-DD", "YYYY, YYYY-MM or YYYY-MM-DD").to_string() };
            changed |= ui.add(egui::TextEdit::singleline(&mut film.datum).hint_text(date_hint).desired_width(220.0)).changed();
            if !film.digitaal {
                ui.add_space(12.0);
                ui.separator();
                ui.strong(tr!("Ontwikkeling", "Development"));
                ui.label(tr!("Methode", "Method"));
                ui.horizontal(|ui| {
                    for m in ["Hand", "Jobo"] {
                        if ui.selectable_label(film.methode == m, m).clicked() { film.methode = if film.methode == m { String::new() } else { m.to_string() }; changed = true; }
                    }
                });
                { let (c, r) = gear_field(ui, &history, tr!("Ontwikkelaar", "Developer"), "ontwikkelaar", &mut film.ontwikkelaar, tr!("bijvoorbeeld D-76, Rodinal, HC-110", "for example D-76, Rodinal, HC-110"), &[]); changed |= c; remember |= r; }
                { let (c, r) = gear_field(ui, &history, tr!("Verdunning", "Dilution"), "verdunning", &mut film.verdunning, tr!("bijvoorbeeld 1+1", "for example 1+1"), &["stock", "1+1", "1+3", "1+25", "1+50", "1+100"]); changed |= c; remember |= r; }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| { ui.label(tr!("Temperatuur (°C)", "Temperature (°C)")); changed |= ui.add(egui::TextEdit::singleline(&mut film.temperatuur).hint_text("20").desired_width(120.0)).changed(); });
                    ui.add_space(16.0);
                    ui.vertical(|ui| { ui.label(tr!("Tijd (minuten of m:ss)", "Time (minutes or m:ss)")); changed |= ui.add(egui::TextEdit::singleline(&mut film.tijd).hint_text("9:30").desired_width(120.0)).changed(); });
                });
            }
            ui.add_space(8.0);
            ui.label(tr!("Opmerkingen", "Notes"));
            changed |= ui.add(egui::TextEdit::multiline(&mut film.opmerkingen).desired_rows(4).desired_width(f32::INFINITY)).changed();
        });
        if changed {
            // the format shapes the frame
            let reshaped = negconvert::format_ratio(&film.formaat) != negconvert::format_ratio(&self.film.formaat);
            self.film = film;
            if let Err(e) = save_film_info(&folder, &self.film) { self.status = e; }
            if reshaped { self.request_preview(); }
        }
        if remember { self.history = remember_gear(&self.film); }
        if let Some(on) = kind.filter(|on| *on != self.film.digitaal) { let c = ui.ctx().clone(); self.set_digital(&c, on); }
    }

    /// The settings of the window itself: the language.
    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let before = negconvert::language();
        let mut chosen = before;
        right_scroll(ui).show(ui, |ui| {
            ui.set_max_width(820.0);
            ui.heading(tr!("Instellingen", "Settings"));
            ui.add_space(8.0);
            ui.strong("Taal / Language");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut chosen, Language::Dutch, "Nederlands");
                ui.selectable_value(&mut chosen, Language::English, "English");
            });
        });
        if chosen != before { self.change_language(chosen); }
    }

    fn change_language(&mut self, language: Language) {
        negconvert::set_language(language);
        self.status = match negconvert::save_language(language) {
            Ok(()) => String::new(),
            Err(e) => trf!("de taal bewaren is mislukt: {e}", "saving the language failed: {e}"),
        };
        // the notes under the picture come from the library: made again in the new language
        self.preview_note.clear();
        if !self.files.is_empty() { self.request_preview(); }
    }

    fn set_thumb(&mut self, ctx: &egui::Context, p: PathBuf, w: usize, h: usize, rgb: &[u8], edited: bool) {
        self.thumbs.insert(p.clone(), ctx.load_texture(format!("t-{}", p.display()), egui::ColorImage::from_rgb([w, h], rgb), egui::TextureOptions::LINEAR));
        if edited { self.thumb_edited.insert(p); } else { self.thumb_edited.remove(&p); }
    }

    /// Makes the placeholder of the current negative from its saved small picture: the converted look when there is one,
    /// else the plain scan turned into a rough positive (so the first thing on screen is never a negative).
    /// Drops everything that was shown or measured of the negative on screen: the picture, the scan with its picture area, the
    /// histogram, the clipping and zone figures, the measured film base. Nothing of it may show up with, or end up in the
    /// settings of, another negative.
    fn forget_picture(&mut self) {
        self.preview = None;
        self.preview_of = None;
        self.preview_note.clear();
        self.preview_error = None;
        self.preview_luma = None;
        self.result_info = None;
        self.scan_view = None;
        self.grip = None;
        self.pick_from = None;
        (self.pick_colour, self.colour_drag) = (false, None);
        self.pick_white = false;
        self.hist = None;
        self.clip_field = None;
        self.conv_clip_field = None;
        self.zone_field = None;
        self.zone_under = None;
        self.dodge_tex.clear();
        self.live = None;
        // proposals, the chosen spot, what Ctrl + Z would take away and a line being drawn belong to that negative as well
        self.suggestions.clear();
        self.sel_spot = None;
        self.src_drag = false;
        self.handle_at = None;
        self.last_added = 0;
        self.spot_stroke = None;
        self.stroke_n = 0;
        self.drawing.clear();
        self.drawing_cut = false;
        self.zoom = 1.0;
        self.pan = egui::vec2(0.5, 0.5);
    }

    /// Puts another negative of the film on screen.
    fn select_negative(&mut self, ctx: &egui::Context, i: usize) {
        if i == self.selected { return; }
        self.selected = i;
        self.wipe_ask = None;
        self.forget_picture();
        self.set_placeholder(ctx);
        self.request_preview();
    }

    /// The scan on screen, when it is that of the negative on screen.
    fn scan_here(&self) -> Option<&ScanView> { self.scan_view.as_ref().filter(|sv| Some(&sv.path) == self.current()) }

    /// Whether the scan view lacks the picture area of now: there is no hand-made one, and the scan there is was found with other
    /// settings (or is not there).
    fn scan_area_outdated(&self) -> bool {
        let Some(path) = self.current() else { return false };
        let s = self.settings.get(path).cloned().unwrap_or_default();
        if s.crop.is_some() { return false; }
        let now = frame_key(&self.job_settings(s));
        !self.scan_here().is_some_and(|sv| sv.frame == now)
    }

    fn set_placeholder(&mut self, ctx: &egui::Context) {
        self.placeholder = None;
        let Some(p) = self.current().cloned() else { return };
        let Some(th) = read_thumb(&p) else { return };
        let flip = self.settings.get(&p).map(|s| s.flip).unwrap_or(true);
        let rgb = if th.edited || self.film.digitaal { th.rgb } else { rough_positive(&th.rgb, th.w, th.h, flip) };
        self.placeholder = Some((p, ctx.load_texture("placeholder", egui::ColorImage::from_rgb([th.w, th.h], &rgb), egui::TextureOptions::LINEAR)));
    }

    /// The negatives that have a PSD, TIFF, DNG or JPG already.
    fn refresh_done(&mut self) {
        self.finished_psd = self.files.iter().filter(|f| psd_path(f, None).exists() || negconvert::tiff_path(f, None).exists() || negconvert::dng_path(f, None).exists() || negconvert::jpg_path(f, None).exists()).cloned().collect();
    }

    /// The settings of a negative with what is to be written put in.
    fn export_settings(&self, mut s: Settings) -> Settings {
        (s.psd, s.tiff, s.tiff_gray, s.tiff_packing, s.dng) = (self.export_psd, self.export_tiff, self.export_tiff_gray, self.export_packing, self.export_dng);
        (s.jpg, s.jpg_quality) = (self.export_jpg, self.export_jpg_quality);
        self.film_settings(s)
    }

    /// Whether at least one kind of file is ticked.
    fn any_output(&self) -> bool { self.export_psd || self.export_tiff || self.export_dng || self.export_jpg }

    /// The boxes for what a conversion writes (in the side panel and in the question).
    fn export_options(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.export_psd, tr!("PSD: 16-bit, met lagen voor retouch en burn & dodge", "PSD: 16-bit, with layers for retouch and burn & dodge"));
        ui.checkbox(&mut self.export_tiff, tr!("TIFF: 16-bit, vlak (zonder lagen)", "TIFF: 16-bit, flat (no layers)"));
        if self.export_tiff {
            ui.horizontal(|ui| {
                ui.label(tr!("      Kanalen", "      Channels"));
                ui.selectable_value(&mut self.export_tiff_gray, false, "RGB");
                ui.selectable_value(&mut self.export_tiff_gray, true, tr!("Grijs (bij zwart-wit)", "Grey (for black and white)"));
            });
            ui.horizontal(|ui| {
                ui.label(tr!("      Compressie", "      Compression"));
                for p in [negconvert::TiffPacking::Zip, negconvert::TiffPacking::Lzw, negconvert::TiffPacking::Geen] { ui.selectable_value(&mut self.export_packing, p, p.label()); }
            });
        }
        ui.checkbox(&mut self.export_dng, tr!("DNG: lineair, 16-bit float, om verder te werken in darktable of LightCraft", "DNG: linear, 16-bit float, to go on with in darktable or LightCraft")).on_hover_text(tr!("Het eindbeeld als lineaire DNG (sRGB, neutraal wit, een rechte tooncurve), zoals de gerenderde DNG van LightCraft. Wil je de tonen liever in darktable of LightCraft doen, zet dan hier de Tooncurve op Linear en laat contrast en zones op 0. Met LightCraft is het gecontroleerd. Darktable legt bij raw-bestanden standaard zelf belichting en filmic over het beeld (lichter, hoge lichten ingedrukt): zet in darktable bij Voorkeuren, processing, auto-apply pixel workflow defaults op none, dan komt het beeld overeen met de TIFF.", "The finished picture as a linear DNG (sRGB, neutral white, a straight tone curve), like the rendered DNG of LightCraft. If you would rather do the tones in darktable or LightCraft, set the Tone curve here to Linear and leave contrast and zones at 0. Checked with LightCraft. For raw files darktable adds its own exposure and filmic by default (lighter, highlights pressed): in darktable set Preferences, processing, auto-apply pixel workflow defaults to none, and the picture matches the TIFF."));
        ui.checkbox(&mut self.export_jpg, tr!("JPG: 8-bit, klein bestand om te delen of te versturen", "JPG: 8-bit, small file to share or send"));
        if self.export_jpg {
            ui.horizontal(|ui| {
                ui.label(tr!("      Kwaliteit", "      Quality"));
                ui.add(egui::Slider::new(&mut self.export_jpg_quality, 1..=100).suffix(" %")).on_hover_text(tr!("Hoger: meer detail en korrel blijven behouden, maar het bestand wordt groter. Boven 90 % groeit het bestand snel met weinig zichtbaar verschil.", "Higher keeps more detail and grain, but the file gets bigger. Above 90 % the file grows fast with little visible difference."));
            });
        }
        ui.checkbox(&mut self.overwrite, tr!("Bestaande bestanden overschrijven", "Overwrite existing files")).on_hover_text(tr!("Aan: een bestand dat er al is wordt vervangen.\nUit: een bestand dat er al is blijft staan en het nieuwe krijgt een versienummer achter de naam (film_01-1.psd, film_01-2.psd, enzovoort). PSD, TIFF, DNG en JPG van één negatief krijgen hetzelfde nummer.", "On: a file that is already there is replaced.\nOff: a file that is already there stays and the new one gets a version number after its name (film_01-1.psd, film_01-2.psd, and so on). The PSD, TIFF, DNG and JPG of one negative get the same number."));
    }

    fn current(&self) -> Option<&PathBuf> { self.files.get(self.selected) }

    fn start_sheet(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.folder.clone() else { return };
        let items: Vec<(PathBuf, Settings)> = chosen_for_export(&self.files, &self.export_skip).into_iter().map(|p| (p.clone(), self.film_settings(self.settings.get(p).cloned().unwrap_or_default()))).collect();
        if items.is_empty() || self.sheet_progress.is_some() { return; }
        let o = self.sheet;
        let out = negconvert::contactvel::sheet_path(&dir, o.paper);
        let stop = Arc::new(AtomicBool::new(false));
        self.sheet_stop = stop.clone();
        self.sheet_progress = Some((0, items.len()));
        self.sheet_done = None;
        let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let tell = std::sync::Mutex::new((tx.clone(), c.clone()));
            let result = negconvert::contactvel::make(&dir, &items, &o, &out, &stop, &|done, total| {
                if let Ok(t) = tell.lock() { let _ = t.0.send(Msg::Sheet { done, total }); t.1.request_repaint(); }
            });
            let _ = tx.send(Msg::SheetDone(result.map(|errors| (out, errors))));
            c.request_repaint();
        });
    }

    /// The contact sheet, on the Export tab.
    fn sheet_options(&mut self, ui: &mut egui::Ui) {
        use negconvert::contactvel::SheetPaper;
        ui.label(tr!("De foto's die hierboven zijn gekozen, elk met zijn eigen instellingen, klein naast elkaar op een vel om te printen. Het wordt een PDF (300 dpi) in de map 'contactvel'.", "The pictures chosen above, each with its own settings, small and side by side on a sheet to print. It becomes a PDF (300 dpi) in the folder 'contactsheet'."));
        let idle = self.sheet_progress.is_none();
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr!("Papier", "Paper"));
                for p in SheetPaper::ALL { ui.selectable_value(&mut self.sheet.paper, p, p.label()); }
            });
            ui.horizontal(|ui| {
                ui.label(tr!("Naast elkaar", "Side by side"));
                ui.add(egui::Slider::new(&mut self.sheet.columns, 3..=10));
            });
            ui.checkbox(&mut self.sheet.names, tr!("Bestandsnamen eronder", "File names below"));
        });
        match self.sheet_progress {
            Some((done, total)) => {
                ui.horizontal(|ui| {
                    ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32).desired_width(220.0).text(format!("{done}/{total}")));
                    if ui.button(tr!("Stoppen", "Stop")).clicked() { self.sheet_stop.store(true, Ordering::Relaxed); }
                });
            }
            None => {
                let n = chosen_for_export(&self.files, &self.export_skip).len();
                if ui.add_enabled(n > 0 && self.batch.is_none(), egui::Button::new(trf!("Contactvel maken ({n})", "Make contact sheet ({n})"))).clicked() { let c = ui.ctx().clone(); self.start_sheet(&c); }
            }
        }
        if let Some(path) = self.sheet_done.clone() {
            ui.label(trf!("Gemaakt: {}", "Made: {}", path.display()));
            if ui.button(tr!("Openen om te printen", "Open to print")).clicked() {
                match std::process::Command::new("xdg-open").arg(&path).spawn() {
                    Ok(mut child) => { std::thread::spawn(move || { let _ = child.wait(); }); }
                    Err(e) => self.status = e.to_string(),
                }
            }
        }
    }

    fn settings_of(&mut self) -> Option<&mut Settings> {
        let p = self.files.get(self.selected)?.clone();
        Some(self.settings.entry(p).or_default())
    }

    /// Asks the preview thread for what the current view shows.
    fn request_preview(&mut self) { self.request_preview_as(false); }

    /// What the picture does after a frame in which `changed` (something that changes the conversion) and `crop_changed` (the picture
    /// area) say what happened, and `held` that a tone slider was being dragged: the converted result follows every change, as a quick
    /// preview while the slider is held (not zoomed in, where it would look soft) and in full otherwise, and the full one is asked for
    /// as soon as the slider is let go.
    fn follow_change(&mut self, changed: bool, crop_changed: bool, held: bool, fine_held: bool) {
        let held = held && self.tab == Tab::Light && self.zoom <= 1.05;
        // a detail slider is dragged with the loupe on: only the loupe follows it (a piece at full size, a fraction of the work), and the
        // whole picture is made when the slider is let go
        let fine = fine_held && self.tab == Tab::Light && self.loupe_on && self.view == View::Result && self.loupe_ask_possible();
        if fine {
            if changed && !crop_changed { self.request_loupe_only(); self.loupe_pending = true; }
        } else if self.loupe_pending && !fine_held && self.view == View::Result {
            self.request_preview();
        } else if self.view == View::Result && changed && !crop_changed && held {
            self.request_preview_as(true);
        } else if (changed && self.view == View::Result) || (crop_changed && self.view == View::Result) {
            self.request_preview();
        } else if self.fast_pending && !held && self.view == View::Result {
            self.request_preview();
        }
    }

    /// Where the loupe looks before it has been put somewhere: in the cut-out, a third across and two fifths down.
    fn loupe_default(&self, info: &ResultInfo) -> (f32, f32) { (info.cw as f32 * 0.33, info.ch as f32 * 0.4) }

    /// Whether a loupe can be asked for now: a preview of this negative is there to tell the size of the cut-out.
    fn loupe_ask_possible(&self) -> bool { self.result_info.is_some() && self.preview_of.as_ref() == self.current() }

    /// The question for the loupe, when it is on (and in the tab where it is shown).
    fn loupe_ask(&mut self) -> Option<LoupeAsk> {
        if !self.loupe_on || self.tab != Tab::Light || self.view != View::Result { return None; }
        let info = self.result_info?;
        let at = self.loupe_at.unwrap_or_else(|| self.loupe_default(&info));
        self.loupe_seq += 1;
        Some(LoupeAsk { at, size: LOUPE_SIZE, middle: info.grade_middle, seq: self.loupe_seq })
    }

    /// Asks the preview thread for the loupe's piece alone, with the settings as they are now.
    fn request_loupe_only(&mut self) {
        let Some(path) = self.current().cloned() else { return };
        let Some(ask) = self.loupe_ask() else { return };
        let settings = self.job_settings(self.settings.get(&path).cloned().unwrap_or_default());
        let _ = self.preview_tx.send(PreviewJob { seq: self.seq, path, settings, view: View::Result, suggest: None, slim: false, quiet: false, pick: None, sky: false, white: None, colour: None, fast: false, loupe: Some(ask), loupe_only: true });
    }

    /// [`request_preview`], as a quick preview (`fast`: a reduced picture, for while a slider is dragged).
    fn request_preview_as(&mut self, fast: bool) {
        let Some(path) = self.current().cloned() else { return };
        self.fast_pending = fast;
        self.loupe_pending = false;
        let settings = self.job_settings(self.settings.get(&path).cloned().unwrap_or_default());
        self.seq += 1;
        self.busy = true;
        self.preview_error = None;
        self.asked_at = std::time::Instant::now();
        dlog(&format!("voorbeeld gevraagd #{} {} plekjes {} stof {:?} haren {:?}", self.seq, path.file_name().and_then(|n| n.to_str()).unwrap_or("?"), settings.spots.len(), settings.dust, settings.hair));
        let loupe = self.loupe_ask();
        let _ = self.preview_tx.send(PreviewJob { seq: self.seq, path, settings, view: self.view, suggest: None, slim: false, quiet: false, pick: None, sky: false, white: None, colour: None, fast, loupe, loupe_only: false });
    }

    /// Asks for dust spots to propose (found on the cut-out, in scan pixels).
    fn request_suggestions(&mut self, sensitivity: f32) {
        let Some(path) = self.current().cloned() else { return };
        let mut settings = self.settings.get(&path).cloned().unwrap_or_default();
        settings.dust = None; // propose what the detector finds, not what it already removes
        settings.hair = None;
        self.seq += 1;
        self.busy = true;
        dlog(&format!("voorstellen gevraagd #{} plekjes {}", self.seq, settings.spots.len()));
        let _ = self.preview_tx.send(PreviewJob { seq: self.seq, path, settings, view: View::Result, suggest: Some(sensitivity), slim: self.slim_suggest, quiet: self.quiet_suggest, pick: None, sky: false, white: None, colour: None, fast: false, loupe: None, loupe_only: false });
    }

    /// Asks for the sky of the current negative (found on the cut-out) to become a burn and dodge selection.
    fn request_sky(&mut self) {
        let Some(path) = self.current().cloned() else { return };
        let mut settings = self.settings.get(&path).cloned().unwrap_or_default();
        settings.dust = None;
        settings.hair = None;
        settings.spots.clear();
        self.seq += 1;
        self.busy = true;
        self.status = tr!("De lucht wordt gezocht...", "Looking for the sky...").into();
        dlog(&format!("lucht gevraagd #{}", self.seq));
        let _ = self.preview_tx.send(PreviewJob { seq: self.seq, path, settings, view: View::Result, suggest: None, slim: false, quiet: false, pick: None, sky: true, white: None, colour: None, fast: false, loupe: None, loupe_only: false });
    }

    fn set_view(&mut self, v: View) {
        if v != View::Scan { self.pick_base = false; }
        if self.view != v { self.view = v; self.request_preview(); }
    }

    /// Measures every negative of the film for its lightest (film base, zone 0) and densest (white, zone X) value, one after the other
    /// in the background; the outcome waits in `film_levels` until it is used.
    fn start_film_measure(&mut self, ctx: &egui::Context) {
        if self.film_measure.is_some() || self.files.is_empty() { return; }
        let jobs: Vec<(PathBuf, Settings)> = self.files.iter().map(|p| (p.clone(), self.film_settings(self.settings.get(p).cloned().unwrap_or_default()))).collect();
        let total = jobs.len();
        self.film_measure = Some((0, total));
        self.film_frames.clear();
        self.film_levels = None;
        self.film_run += 1;
        let run = self.film_run;
        let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            for (i, (path, s)) in jobs.into_iter().enumerate() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                let result = negconvert::measure_frame(&path, &s);
                let _ = tx.send(Msg::Film { run, done: i + 1, total, name, result });
                c.request_repaint();
            }
        });
    }

    /// Looks for the spots of the negative that is open in all the other negatives of the film, one after the other in the background
    /// (dust on the sensor sits in every scan at nearly the same place): what is found is added to those negatives when all are done.
    fn start_follow(&mut self, ctx: &egui::Context) {
        let Some(source) = self.current().cloned() else { return };
        let spots: Vec<Spot> = self.settings.get(&source).map(|s| s.spots.clone()).unwrap_or_default();
        if self.follow.is_some() || spots.is_empty() { return; }
        let own = self.film_settings(self.settings.get(&source).cloned().unwrap_or_default());
        let jobs: Vec<(PathBuf, Settings)> = self.files.iter().filter(|p| **p != source).map(|p| (p.clone(), self.film_settings(self.settings.get(p).cloned().unwrap_or_default()))).collect();
        if jobs.is_empty() { return; }
        let total = jobs.len();
        self.follow = Some((0, total));
        self.follow_run += 1;
        self.follow_added.clear();
        self.follow_rows.clear();
        self.follow_failed = 0;
        self.follow_source = spots.clone();
        self.follow_stop = Arc::new(AtomicBool::new(false));
        let (run, stop, tx, c) = (self.follow_run, self.follow_stop.clone(), self.tx.clone(), ctx.clone());
        dlog(&format!("plekjes zoeken: {} plekjes van {} in {total} negatieven", spots.len(), source.file_name().and_then(|n| n.to_str()).unwrap_or("?")));
        std::thread::spawn(move || {
            let shadows = match negconvert::log_picture(&source, &own) {
                Ok(pic) => negconvert::spot_shadows(&pic, &spots),
                Err(e) => { let _ = tx.send(Msg::Follow { run, done: total, total, path: source, result: Err(e) }); c.request_repaint(); return; }
            };
            for (i, (path, s)) in jobs.into_iter().enumerate() {
                if stop.load(std::sync::atomic::Ordering::Relaxed) { return; }
                let result = negconvert::log_picture(&path, &s).map(|pic| shadows.iter().map(|sh| sh.as_ref().and_then(|sh| negconvert::follow_spot(sh, &pic))).collect::<Vec<Option<Spot>>>());
                let _ = tx.send(Msg::Follow { run, done: i + 1, total, path, result });
                c.request_repaint();
            }
        });
    }

    /// Measures every negative of the film, one after the other in the background, to propose its grade and Brightness (see
    /// [`grade_proposal`]). The film base of the film is used: it is black, and a blank negative is known.
    fn start_grades(&mut self, ctx: &egui::Context) {
        if self.grade_progress.is_some() || self.files.is_empty() { return; }
        let jobs: Vec<(PathBuf, Settings)> = self.files.iter().map(|p| (p.clone(), self.film_settings(self.settings.get(p).cloned().unwrap_or_default()))).collect();
        let total = jobs.len();
        self.grade_progress = Some((0, total));
        self.grade_run += 1;
        self.grade_rows.clear();
        self.grade_proposed = None;
        self.grade_stop = Arc::new(AtomicBool::new(false));
        let (run, stop, tx, c) = (self.grade_run, self.grade_stop.clone(), self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            for (i, (path, s)) in jobs.into_iter().enumerate() {
                if stop.load(std::sync::atomic::Ordering::Relaxed) { return; }
                let result = negconvert::measure_paper(&path, &s);
                let _ = tx.send(Msg::Range { run, done: i + 1, total, path, result });
                c.request_repaint();
            }
        });
    }

    /// Gives the negatives the paper of the proposal, keeping what they had (to put back).
    fn take_grades(&mut self) {
        let Some(p) = self.grade_proposed.take() else { return };
        self.grade_undo.clear();
        for (path, old, new) in &p.changes {
            new.put_on(self.settings.entry(path.clone()).or_default());
            self.grade_undo.push((path.clone(), *old));
        }
        if !p.changes.is_empty() { self.touched(); }
        self.status = trf!("Gradatie en helderheid gezet bij {} negatieven, met zwart en wit vast (terugzetten kan).", "Grade and brightness set for {} negatives, with black and white fixed (they can be put back).", p.changes.len());
    }

    /// Stops what runs in the background for the film (measuring, looking for spots, choosing the paper) and forgets what it found, and what
    /// waits to be taken: a film that is cleared is not given any of it afterwards.
    fn stop_film_jobs(&mut self) {
        self.film_run += 1;
        self.film_measure = None;
        self.film_frames.clear();
        self.film_levels = None;
        self.pending_base = None;
        self.follow_stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.follow_run += 1;
        self.follow = None;
        self.follow_rows.clear();
        self.follow_added.clear();
        self.grade_stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.grade_run += 1;
        self.grade_progress = None;
        self.grade_rows.clear();
        self.grade_proposed = None;
        self.grade_undo.clear();
    }

    /// Clears the settings of a negative or of the whole film: everything back to its beginning values (the middle, 0), and for a film the film
    /// base of the film taken away. What the film is (camera, film, developer...) stays. Before a film is cleared, a copy of the files it
    /// keeps is made next to them (`negconvert-instellingen-voor-wissen.json` and `film-info-voor-wissen.json`), and the clearing can be undone as long as
    /// the folder is open.
    fn wipe(&mut self, what: Wipe) {
        let Some(dir) = self.folder.clone() else { return };
        match what {
            Wipe::Photo(path) => {
                let old = self.settings.get(&path).cloned();
                let new = if self.film.digitaal { negconvert::digital_settings() } else { Settings::default() };
                dlog(&format!("knop: instellingen van {} gewist", path.file_name().and_then(|n| n.to_str()).unwrap_or("?")));
                self.settings.insert(path.clone(), new);
                self.wipe_undo = Some(WipeUndo { settings: vec![(path, old)], film_base: None });
                self.status = tr!("De instellingen van deze foto zijn gewist (ongedaan maken kan).", "The settings of this picture are cleared (they can be put back).").into();
            }
            Wipe::Film => {
                back_up_film_files(&dir);
                let old: Vec<(PathBuf, Option<Settings>)> = self.settings.drain().map(|(p, s)| (p, Some(s))).collect();
                let n = self.files.len();
                let film_base = self.film.film_base.take();
                self.fill_digital();
                let _ = save_film_info(&dir, &self.film);
                self.stop_film_jobs();
                dlog(&format!("knop: instellingen van de hele film gewist ({} negatieven)", old.len()));
                self.wipe_undo = Some(WipeUndo { settings: old, film_base: Some(film_base) });
                self.status = trf!("De instellingen van de hele film ({n} negatieven) en de filmbasis zijn gewist (ongedaan maken kan; een kopie van de vorige bestanden staat in de map).", "The settings of the whole film ({n} negatives) and the film base are cleared (they can be put back; a copy of the earlier files is in the folder).");
            }
        }
        self.sel_spot = None;
        self.suggestions.clear();
        self.spots_undo = None;
        self.crop_undo = None;
        self.scan_view = None;
        self.last_prefetch = None;
        self.touched();
        self.request_preview();
    }

    /// Puts back what the last clearing took away.
    fn undo_wipe(&mut self) {
        let Some(undo) = self.wipe_undo.take() else { return };
        put_back(&mut self.settings, undo.settings);
        if let Some(base) = undo.film_base {
            self.film.film_base = base;
            if let Some(dir) = self.folder.clone() { let _ = save_film_info(&dir, &self.film); }
            self.stop_film_jobs();
        }
        self.sel_spot = None;
        self.scan_view = None;
        self.last_prefetch = None;
        self.touched();
        self.request_preview();
        self.status = tr!("Het wissen is ongedaan gemaakt.", "The clearing is undone.").into();
    }

    /// The search is done: the strays are taken out (see [`negconvert::drop_strays`]) and the spots that remain are added to their negatives.
    fn finish_follow(&mut self) {
        self.follow = None;
        let originals = std::mem::take(&mut self.follow_source);
        let mut rows = std::mem::take(&mut self.follow_rows);
        let mut places: Vec<Vec<Option<Spot>>> = rows.iter().map(|(_, r)| r.clone()).collect();
        negconvert::drop_strays(&originals, &mut places);
        let (mut added, mut in_n, mut none) = (0, 0, 0);
        for ((path, _), row) in rows.drain(..).zip(places) {
            // what is already there (a spot placed by hand, or an earlier search) is not added a second time
            let have = self.settings.get(&path).map(|s| s.spots.clone()).unwrap_or_default();
            let new: Vec<Spot> = row.into_iter().flatten().filter(|sp| !have.iter().any(|h| (h.x - sp.x).hypot(h.y - sp.y) < 0.5 * sp.r)).collect();
            if new.is_empty() { none += 1; continue; }
            added += new.len();
            in_n += 1;
            self.settings.entry(path.clone()).or_default().spots.extend(new.iter().copied());
            self.follow_added.push((path, new));
        }
        if added > 0 { self.touched(); }
        let failed = self.follow_failed;
        self.status = trf!("Plekjes in de film gezocht: {added} toegevoegd in {in_n} negatieven, in {none} niet gevonden (daar verbergt het beeld ze){}.", "Spots looked for in the film: {added} added in {in_n} negatives, not found in {none} (the picture hides them there){}.", if failed > 0 { trf!(", {failed} negatieven konden niet gelezen worden", ", {failed} negatives could not be read") } else { String::new() });
    }

    /// Takes the spots the search added to the other negatives away again (those that were not changed since).
    fn undo_follow(&mut self) -> usize {
        let mut removed = 0;
        for (path, added) in std::mem::take(&mut self.follow_added) {
            if let Some(st) = self.settings.get_mut(&path) {
                let before = st.spots.len();
                st.spots.retain(|sp| !added.contains(sp));
                removed += before - st.spots.len();
            }
        }
        if removed > 0 { self.touched(); }
        removed
    }

    /// Takes the hand-made picture area of the negative away (keeping it, to put back), so the frame is found again. True when
    /// something changed that needs a new preview.
    fn redo_frame(&mut self) -> bool {
        let cur = self.current().cloned();
        let old = self.settings_of().and_then(|s| s.crop.take());
        if let (Some(c), Some(p)) = (old, cur) { self.crop_undo = Some((p, c)); }
        self.scan_view = None;
        if self.view == View::Scan { self.request_preview(); }
        self.status = tr!("Kader opnieuw bepaald.", "Frame found again.").into();
        true
    }

    /// Puts back the hand-made area [`redo_frame`] took away.
    fn restore_crop(&mut self) -> bool {
        let Some((p, c)) = self.crop_undo.take() else { return false };
        if self.current() != Some(&p) { return false; }
        if let Some(st) = self.settings_of() { st.crop = Some(c); }
        self.scan_view = None;
        if self.view == View::Scan { self.request_preview(); }
        true
    }

    /// Asks the preview thread for the film base over a piece of the scan (corners in scan pixels).
    fn request_pick(&mut self, xa: f32, ya: f32, xb: f32, yb: f32) {
        let Some(path) = self.current().cloned() else { return };
        let settings = self.job_settings(self.settings.get(&path).cloned().unwrap_or_default());
        self.seq += 1;
        self.busy = true;
        dlog(&format!("filmbasis gekozen op ({xa:.0},{ya:.0})-({xb:.0},{yb:.0}) van {}", path.file_name().and_then(|n| n.to_str()).unwrap_or("?")));
        let _ = self.preview_tx.send(PreviewJob { seq: self.seq, path, settings, view: View::Scan, suggest: None, slim: false, quiet: false, pick: Some((xa, ya, xb, yb)), sky: false, white: None, colour: None, fast: false, loupe: None, loupe_only: false });
    }

    /// The settings of a negative with what holds for the film put in: its film base (the one picked for this negative alone, else the film's).
    fn film_settings(&self, mut s: Settings) -> Settings {
        if s.digital { (s.film_base, s.format_ratio) = (None, None); return s; }
        s.film_base = s.film_base.or(self.film.film_base);
        s.format_ratio = negconvert::format_ratio(&self.film.formaat);
        s
    }

    /// [`film_settings`] for the preview: a film base just picked also counts, before it is given to the film or to this negative.
    fn job_settings(&self, s: Settings) -> Settings {
        let mut s = self.film_settings(s);
        if let Some(b) = self.pending_base.filter(|_| !s.digital) { s.film_base = Some(b); }
        s
    }

    fn request_colour(&mut self, x: f32, y: f32) {
        let (Some(path), Some(settings)) = (self.current().cloned(), self.settings_of().map(|s| s.clone())) else { return };
        self.seq += 1;
        let _ = self.preview_tx.send(PreviewJob { seq: self.seq, path, settings, view: View::Result, suggest: None, slim: false, quiet: false, pick: None, sky: false, white: None, colour: Some((x, y)), fast: false, loupe: None, loupe_only: false });
    }
    fn request_white(&mut self, x: f32, y: f32) {
        let Some(path) = self.current().cloned() else { return };
        let settings = self.job_settings(self.settings.get(&path).cloned().unwrap_or_default());
        self.seq += 1;
        self.busy = true;
        let _ = self.preview_tx.send(PreviewJob { seq: self.seq, path, settings, view: View::Result, suggest: None, slim: false, quiet: false, pick: None, sky: false, white: Some((x, y)), colour: None, fast: false, loupe: None, loupe_only: false });
    }

    fn start_batch(&mut self, ctx: &egui::Context, only_current: bool) {
        if self.batch.is_some() { return; }
        let jobs: Vec<(PathBuf, Settings)> = if only_current {
            self.current().cloned().map(|p| { let s = self.export_settings(self.settings.get(&p).cloned().unwrap_or_default()); (p, s) }).into_iter().collect()
        } else {
            chosen_for_export(&self.files, &self.export_skip).into_iter().map(|p| (p.clone(), self.export_settings(self.settings.get(p).cloned().unwrap_or_default()))).collect()
        };
        if jobs.is_empty() { return; }
        let cancel = Arc::new(AtomicBool::new(false));
        let folders = [(self.export_psd, "psd/"), (self.export_tiff, "tiff/"), (self.export_dng, "dng/"), (self.export_jpg, "jpg/")].iter().filter(|(on, _)| *on).map(|(_, f)| *f).collect::<Vec<_>>().join(", ");
        self.batch = Some(Batch { total: jobs.len(), done: 0, current: String::new(), errors: vec![], cancel: cancel.clone(), folders });
        // with "overwrite" ticked the files of an earlier conversion are replaced; without it they stay and the new ones get the next
        // free version number (film_01-1.psd, film_01-2.psd, ...), for one negative as well as for a whole film
        let (tx, c, overwrite) = (self.tx.clone(), ctx.clone(), self.overwrite);
        std::thread::spawn(move || {
            for (i, (path, s)) in jobs.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) { break; }
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                let error = if overwrite { convert_file(&path, None, &s, true).err() } else { convert_file_version(&path, None, &s, false, free_version(&outputs_of(&path, None, &s))).err() };
                let _ = tx.send(Msg::Progress { done: i + 1, name, error });
                c.request_repaint();
            }
            let _ = tx.send(Msg::Finished);
            c.request_repaint();
        });
    }

    fn pump(&mut self, ctx: &egui::Context) {
        self.sync_flat(ctx);
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Folder(p) => self.open_folder(ctx, p),
                Msg::Flat(r) => {
                    self.flat_busy = false;
                    match r {
                        Ok(name) => {
                            // a new recording is made for the film that is open: it is the light field of the whole film at once
                            self.flat_names = negconvert::flatfield::names();
                            self.flat_shown = None;
                            self.flat_new_name.clear();
                            for p in self.files.clone() { self.settings.entry(p).or_default().flat = Some(name.clone()); }
                            self.flat_status = trf!("Lichtveld '{name}' gemaakt en gekozen voor de hele film.", "Light field '{name}' made and chosen for the whole film.");
                            self.last_prefetch = None;
                            self.touched();
                            self.request_preview();
                        }
                        Err(e) if e.is_empty() => {}
                        Err(e) => self.flat_status = e,
                    }
                }
                // the newest answer, or one that is older but newer than what is shown (and for the same negative): while a slider is held
                // every move asks again, and an answer is always out of date by the time it is there; showing them as they come lets the
                // picture follow the slider instead of waiting for it to stop
                Msg::Loupe { seq, path, result } => {
                    if self.current() == Some(&path) && seq >= self.loupe_shown {
                        match result {
                            Ok(l) => {
                                self.loupe_shown = seq;
                                let rgb: Vec<u8> = if l.gray { l.px.iter().flat_map(|p| { let v = (p[0] >> 8) as u8; [v, v, v] }).collect() } else { l.px.iter().flat_map(|p| [(p[0] >> 8) as u8, (p[1] >> 8) as u8, (p[2] >> 8) as u8]).collect() };
                                if std::env::var("NEGTIME").is_ok() { eprintln!("vergrootglas #{seq} getoond: {}x{}, {:.0} ms na de vraag", l.w, l.h, self.asked_at.elapsed().as_secs_f32() * 1000.0); }
                                self.loupe_tex = Some((ctx.load_texture("loupe", egui::ColorImage::from_rgb([l.w, l.h], &rgb), egui::TextureOptions::NEAREST), [l.w, l.h], l.at));
                            }
                            Err(e) => dlog(&format!("vergrootglas: {e}")),
                        }
                    }
                }
                Msg::Preview { seq, result, draft, path } if seq == self.seq || (seq > self.shown_seq && seq < self.seq && !draft && matches!(result, Ok(Out::Result { .. })) && self.current() == Some(&path)) => {
                    let latest = seq == self.seq && !draft;
                    self.shown_seq = self.shown_seq.max(seq);
                    if latest { self.busy = false; }
                    let repaired = match &result { Ok(Out::Result { note, .. }) => note.split("; ").find(|p| p.starts_with("stof:") || p.starts_with("dust:")).unwrap_or("").to_string(), _ => String::new() };
                    dlog(&format!("voorbeeld #{seq} getoond{}{}, plekjes in de instellingen {}", if draft { " (eerste versie)" } else { "" }, if repaired.is_empty() { String::new() } else { format!(" [{repaired}]") }, self.settings_of().map(|s| s.spots.len()).unwrap_or(0)));
                    if std::env::var("NEGDEBUG_CLICKS").is_ok() { eprintln!("[gui] resultaat {seq} getoond, plekjes in instellingen: {}", self.settings_of().map(|s| s.spots.len()).unwrap_or(0)); }
                    if std::env::var("NEGTIME").is_ok() { eprintln!("voorbeeld klaar {:.0} ms na de vraag", self.asked_at.elapsed().as_secs_f32() * 1000.0); }
                    match result {
                        Ok(Out::Result { w, h, rgb, note, info, overlays, zones, clip, conv_clip, hist }) => {
                            if std::env::var("NEGTIME").is_ok() { eprintln!("voorbeeld #{seq} getoond: {w}x{h} ({})", if note.contains("snel voorbeeld") || note.contains("quick preview") { "snel" } else { "vol" }); }
                            self.clip_field = Some(Arc::new(clip));
                            self.conv_clip_field = Some(Arc::new(conv_clip));
                            self.hist = Some(Arc::new(hist));
                            self.zone_field = Some(Arc::new(zones));
                            self.zone_id += 1;
                            self.dodge_tex.clear();
                            if self.live.as_ref().and_then(|l| l.ended).is_some_and(|(s, _)| seq > s) { self.live = None; }
                            for o in overlays {
                                let rgba: Vec<u8> = o.a.iter().flat_map(|a| [255, 255, 255, *a]).collect();
                                self.dodge_tex.insert(o.region, ctx.load_texture(format!("sel-{}", o.region), egui::ColorImage::from_rgba_unmultiplied([o.w, o.h], &rgba), egui::TextureOptions::LINEAR));
                            }
                            // the picture in grey, to look for a place to heal or clone from
                            self.preview_luma = Some((w, h, Arc::new(rgb.chunks_exact(3).map(|p| ((p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) >> 8) as u8).collect())));
                            self.preview = Some(ctx.load_texture("preview", egui::ColorImage::from_rgb([w, h], &rgb), egui::TextureOptions::LINEAR));
                            // the strip shows the converted look, and keeps it in the folder for the next time
                            if let (true, Some(path)) = (latest, self.current().cloned()) {
                                let (tw, th, small) = shrink_rgb(w, h, &rgb, THUMB_EDGE);
                                let _ = write_thumb(&path, tw, th, &small, true);
                                self.set_thumb(ctx, path, tw, th, &small, true);
                            }
                            self.preview_note = note;
                            self.preview_of = self.current().cloned();
                            let found = info.check.focus;
                            self.result_info = Some(info);
                            if let (true, Some(path), Some(f)) = (latest, self.current().cloned(), found) { self.keep_focus(path, f); }
                            if latest { self.prefetch_next(); }
                        }
                        Ok(Out::Base(rgb)) => {
                            // the clear film picked: shown in the preview, and then given to the whole film or to this negative alone
                            self.pending_base = Some(rgb);
                            self.pick_base = false;
                            self.status = decimals(trf!("Blanke film gekozen: {:.3} {:.3} {:.3}. Kies onder Filmbasis of ze voor de hele film is of alleen voor dit negatief.", "Clear film picked: {:.3} {:.3} {:.3}. Choose under Film base whether it is for the whole film or for this negative only.", rgb[0], rgb[1], rgb[2]));
                            self.view = View::Result;
                            self.request_preview();
                        }
                        Ok(Out::White(found)) => {
                            match found {
                                Ok((k, tint)) => {
                                    self.pick_white = false;
                                    if let Some(st) = self.settings_of() { (st.wb_mode, st.wb_kelvin, st.wb_tint) = (negconvert::WhiteBalance::Custom, k.round(), tint.round()); }
                                    self.status = trf!("Witbalans gemeten: {:.0} K, tint {:.0}.", "White balance measured: {:.0} K, tint {:.0}.", k, tint);
                                    self.touched();
                                }
                                Err(e) => self.status = e,
                            }
                            self.request_preview();
                        }
                        Ok(Out::Colour(found)) => {
                            match found {
                                Ok(colours) => { if let Some(drag) = self.colour_drag.as_mut() { drag.colours = Some(colours); } }
                                Err(e) => { self.colour_drag = None; self.status = e; }
                            }
                            // a preview that was on its way when the colour was asked for has been overtaken
                            self.request_preview();
                        }
                        Ok(Out::Sky(found)) => {
                            match found {
                                None => self.status = tr!("Geen lucht gevonden: er hangt geen groot, glad gebied aan de bovenkant. Teken de selectie met de muis.", "No sky found: no large smooth area hangs from the top. Draw the selection with the mouse.").into(),
                                Some((strokes, cuts, share)) => {
                                    let i = self.dodge_sel;
                                    if let Some(st) = self.settings_of() {
                                        // an empty selection that is open is filled; otherwise the sky becomes a selection of its own
                                        let empty = st.dodge.get(i).is_some_and(|r| !r.has_shape() && r.cuts.is_empty());
                                        let mut r = Region::sky(strokes, cuts);
                                        let slot = if empty { r.name = st.dodge[i].name.clone().is_empty().then(|| tr!("Lucht", "Sky").to_string()).unwrap_or_else(|| st.dodge[i].name.clone()); st.dodge[i] = r; i } else { st.dodge.push(r); st.dodge.len() - 1 };
                                        self.dodge_sel = slot;
                                    }
                                    self.status = decimals(trf!("Lucht geselecteerd: {:.0} % van het beeld. Zet 'Lichter (+) of donkerder (−)' op bijvoorbeeld −1 om de lucht te laten terugkomen; verbeter de rand met de pennen.", "Sky selected: {:.0} % of the picture. Set 'Lighter (+) or darker (−)' to, say, −1 to bring the sky back; improve the edge with the pens.", share * 100.0));
                                    self.request_preview();
                                }
                            }
                        }
                        Ok(Out::Suggest(spots)) => {
                            self.status = trf!("{} stofplekjes voorgesteld (oranje = jouw keuze, blauw = voorstel).", "{} dust spots proposed (orange = your choice, blue = proposal).", spots.len());
                            self.suggestions = spots;
                            if self.view == View::Result { self.request_preview(); } // a pending preview may have been replaced
                        }
                        Ok(Out::Scan { w, h, step, rgb, geom, scan, frame, problem }) => {
                            let tex = ctx.load_texture("scan", egui::ColorImage::from_rgb([w, h], &rgb), egui::TextureOptions::LINEAR);
                            self.scan_view = Some(ScanView { tex, w, h, step, geom, scan, path: path.clone(), frame, problem });
                        }
                        Err(e) => { self.preview = None; self.preview_error = Some(e); }
                    }
                }
                Msg::Preview { seq, .. } => { dlog(&format!("voorbeeld #{seq} weggegooid (nu #{})", self.seq)); if std::env::var("NEGDEBUG_CLICKS").is_ok() { eprintln!("[gui] resultaat {seq} weggegooid (nu {})", self.seq); } }
                Msg::Thumb(p, w, h, rgb, edited) => {
                    // a picture read from disk must not replace a newer one made while it was being read
                    if !(self.thumb_edited.contains(&p) && !edited) { self.set_thumb(ctx, p, w, h, &rgb, edited); }
                }
                Msg::Progress { done, name, error } => {
                    if error.is_none() {
                        if let Some(f) = self.files.iter().find(|f| f.file_name().and_then(|n| n.to_str()) == Some(name.as_str())).cloned() {
                            if let Some(th) = read_thumb(&f) { self.set_thumb(ctx, f, th.w, th.h, &th.rgb, th.edited); }
                        }
                    }
                    if let Some(b) = &mut self.batch {
                        b.done = done;
                        b.current = name.clone();
                        if let Some(e) = error { b.errors.push(format!("{name}: {e}")); }
                    }
                    self.refresh_done();
                }
                Msg::Range { run, .. } if run != self.grade_run => {}
                Msg::Range { done, total, path, result, .. } => {
                    if let Err(e) = &result { dlog(&format!("gradatie meten: {} mislukt: {e}", path.display())); }
                    self.grade_rows.push((path, result));
                    self.grade_progress = Some((done, total));
                    if done == total {
                        self.grade_progress = None;
                        self.grade_proposed = Some(grade_proposal(&std::mem::take(&mut self.grade_rows), &self.settings));
                    }
                }
                Msg::Follow { run, .. } if run != self.follow_run => {}
                Msg::Follow { done, total, path, result, .. } => {
                    match result {
                        Ok(row) => { dlog(&format!("plekjes zoeken: {} gevonden in {}", row.iter().flatten().count(), path.file_name().and_then(|n| n.to_str()).unwrap_or("?"))); self.follow_rows.push((path, row)); }
                        Err(e) => { self.follow_failed += 1; dlog(&format!("plekjes zoeken: {} mislukt: {e}", path.display())); }
                    }
                    self.follow = Some((done, total));
                    if done == total { self.finish_follow(); }
                }
                Msg::Film { run, .. } if run != self.film_run => {}
                Msg::Film { done, total, name, result, .. } => {
                    match result {
                        Ok(l) => { dlog(&format!("film gemeten: {name} lichtste {:.4} donkerste {:.4}", l.base[1], l.white[1])); self.film_frames.push(l); }
                        Err(e) => dlog(&format!("film gemeten: {name} mislukt: {e}")),
                    }
                    self.film_measure = Some((done, total));
                    if done == total {
                        self.film_measure = None;
                        self.film_levels = negconvert::combine_levels(std::mem::take(&mut self.film_frames));
                        self.status = match &self.film_levels { Some(_) => tr!("Film gemeten: zie de uitkomst op het tabblad Conversie, onder Voor de conversie (meting).", "Film measured: see the result on the Conversion tab, under Before the conversion (measuring).").to_string(), None => tr!("Film meten mislukt: geen enkel negatief was te meten.", "Measuring the film failed: not one negative could be measured.").to_string() };
                    }
                }
                Msg::Shot(run, path, shot) => { if run == self.shots_run.load(Ordering::Relaxed) { self.shots.insert(path, shot); } }
                Msg::Sheet { done, total } => { if self.sheet_progress.is_some() { self.sheet_progress = Some((done, total)); } }
                Msg::SheetDone(result) => {
                    self.sheet_progress = None;
                    match result {
                        Ok((path, errors)) => {
                            self.status = if errors.is_empty() { trf!("Contactvel klaar: {}", "Contact sheet done: {}", path.display()) } else { trf!("Contactvel klaar, maar {} niet gelukt: {}", "Contact sheet done, but {} failed: {}", errors.len(), errors.join("; ")) };
                            self.sheet_done = Some(path);
                        }
                        Err(e) => self.status = e,
                    }
                }
                Msg::Finished => {
                    if let Some(b) = self.batch.take() {
                        self.status = if b.errors.is_empty() { trf!("Klaar: {} negatieven verwerkt (in {})", "Done: {} negatives processed (in {})", b.done, b.folders) } else { trf!("Klaar met {} fout(en): {}", "Done with {} error(s): {}", b.errors.len(), b.errors.join("; ")) };
                    }
                    self.refresh_done();
                }
            }
        }
    }

    /// The picture area now in force for the current negative (see [`area_in_force`]).
    fn effective_crop(&self) -> Option<Crop> {
        let path = self.current()?;
        let s = self.settings.get(path).cloned().unwrap_or_default();
        let (manual, s_digital) = (s.crop, s.digital);
        let now = frame_key(&self.job_settings(s));
        let preview = self.result_info.filter(|_| self.preview_of.as_ref() == Some(path)).map(|i| (i.frame, i.geom));
        let scan = self.scan_here().map(|sv| (sv.frame, sv.geom, sv.scan));
        if s_digital && manual.is_none() {
            let (_, _, (w, h)) = scan?;
            return Some(Crop { cx: w as f32 / 2.0, cy: h as f32 / 2.0, cw: w as f32, ch: h as f32, theta: 0.0 });
        }
        area_in_force(manual, now, preview, scan)
    }

    /// The converted result, zoomable (wheel) and pannable (drag). In dust mode a click on a speck picks it, a click on a
    /// proposed spot accepts it, and a right click takes a picked spot away again. Spots live in scan pixels.
    fn result_canvas(&mut self, ui: &mut egui::Ui, changed: &mut bool) {
        let (Some(tex), Some(info)) = (self.preview.clone(), self.result_info) else { return };
        let ctx = ui.ctx().clone();
        let avail = ui.available_rect_before_wrap();
        let ts = tex.size_vec2();
        let k = (avail.width() / ts.x).min(avail.height() / ts.y);
        let rect = egui::Rect::from_center_size(avail.center(), ts * k);
        let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let retouch = self.retouching();
        let ctrl = ui.input(|i| i.modifiers.ctrl);
        // retouch: a drag that starts on the source handle of the chosen spot moves the source instead of the picture
        if retouch && resp.drag_started_by(egui::PointerButton::Primary) {
            if let (Some((c, r)), Some(o)) = (self.handle_at, ui.input(|i| i.pointer.press_origin())) { self.src_drag = c.distance(o) <= r.max(10.0); }
        }
        // wheel: zoom around the pointer; in retouch the wheel sizes the brush, Ctrl + wheel (or a pinch) zooms
        if let Some(p) = resp.hover_pos() {
            let (scroll, gesture) = ctx.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if retouch && !ctrl && scroll != 0.0 {
                self.dust_radius = (self.dust_radius * (scroll * 0.003).exp()).clamp(3.0, 300.0);
                ctx.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            } else if scroll != 0.0 || gesture != 1.0 {
                let factor = if scroll != 0.0 { 1.0 + scroll * 0.004 } else { gesture };
                let frac = egui::vec2((p.x - rect.min.x) / rect.width(), (p.y - rect.min.y) / rect.height());
                let h = 0.5 / self.zoom;
                let before = self.pan + (frac - egui::vec2(0.5, 0.5)) * (2.0 * h);
                self.zoom = (self.zoom * factor).clamp(1.0, 24.0);
                let h = 0.5 / self.zoom;
                self.pan = before - (frac - egui::vec2(0.5, 0.5)) * (2.0 * h);
                ctx.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
        }
        // drag: pan (in burn & dodge and in retouch the primary button draws; the right button, middle button or Ctrl pans)
        if resp.dragged() && !self.src_drag && (!(self.tab == Tab::BurnDodge || retouch || (self.pick_colour && self.tab == Tab::Light)) || resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) || ctrl) {
            let h = 0.5 / self.zoom;
            let d = resp.drag_delta();
            self.pan -= egui::vec2(d.x / rect.width(), d.y / rect.height()) * (2.0 * h);
        }
        let h = 0.5 / self.zoom;
        self.pan = egui::vec2(self.pan.x.clamp(h, 1.0 - h), self.pan.y.clamp(h, 1.0 - h));
        let uv = egui::Rect::from_min_max(egui::pos2(self.pan.x - h, self.pan.y - h), egui::pos2(self.pan.x + h, self.pan.y + h));
        ui.painter().with_clip_rect(rect).image(tex.id(), rect, uv, egui::Color32::WHITE);

        self.canvas_geo = Some((rect, uv, ts));
        if self.pick_white && self.tab == Tab::Light {
            if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::Crosshair); }
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let (px, py) = ((uv.min.x + (pos.x - rect.min.x) / rect.width() * uv.width()) * ts.x, (uv.min.y + (pos.y - rect.min.y) / rect.height() * uv.height()) * ts.y);
                    if let Some((x, y)) = self.scan_of_preview(px, py) { self.request_white(x, y); }
                }
            }
        }
        if self.pick_colour && self.tab == Tab::Light {
            if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical); }
            if resp.drag_started_by(egui::PointerButton::Primary) && !ctrl {
                if let Some(pos) = ctx.input(|i| i.pointer.press_origin()) {
                    let (px, py) = ((uv.min.x + (pos.x - rect.min.x) / rect.width() * uv.width()) * ts.x, (uv.min.y + (pos.y - rect.min.y) / rect.height() * uv.height()) * ts.y);
                    if let (Some((x, y)), Some(before)) = (self.scan_of_preview(px, py), self.settings_of().map(|s| s.mix)) {
                        self.colour_drag = Some(ColourDrag { before, colours: None, by: 0.0 });
                        self.request_colour(x, y);
                    }
                }
            }
            if let Some(drag) = self.colour_drag.as_mut() {
                let held = ctx.input(|i| i.pointer.primary_down());
                if held { drag.by -= ctx.input(|i| i.pointer.delta().y) * 0.4; }
                let measured = drag.colours.is_some();
                if let Some(mix) = drag.colours.map(|c| negconvert::digitaal::dragged_mix(drag.before, c, drag.by)) {
                    if self.settings_of().is_some_and(|s| s.mix != mix) {
                        if let Some(s) = self.settings_of() { s.mix = mix; }
                        let names = negconvert::digitaal::colour_names();
                        if let Some(i) = (0..8).max_by(|a, b| { let c = self.colour_drag.as_ref().and_then(|d| d.colours).unwrap_or_default(); c[*a].total_cmp(&c[*b]) }) { self.status = format!("{} {:+.0}", names[i], mix[i]); }
                        self.touched();
                        self.request_preview();
                    }
                }
                if !held && measured { self.colour_drag = None; }
            }
        }
        let to_screen = |px: f32, py: f32| egui::pos2(rect.min.x + (px / ts.x - uv.min.x) / uv.width() * rect.width(), rect.min.y + (py / ts.y - uv.min.y) / uv.height() * rect.height());
        let to_preview = |p: egui::Pos2| ((uv.min.x + (p.x - rect.min.x) / rect.width() * uv.width()) * ts.x, (uv.min.y + (p.y - rect.min.y) / rect.height() * uv.height()) * ts.y);
        let screen_per_preview = rect.width() / ts.x / uv.width();
        // the loupe: its frame lies on the picture and the piece itself in a panel. Both can be dragged where you want them (the frame
        // to look somewhere else, the panel out of the way; a double click on the panel puts it back in its corner), and a click on the
        // picture puts the frame there
        if self.loupe_on && self.tab == Tab::Light && !self.pick_colour {
            if let Some(info) = self.result_info {
                let (wcw, wch) = if info.rot % 2 == 1 { (LOUPE_SIZE.1 as f32, LOUPE_SIZE.0 as f32) } else { (LOUPE_SIZE.0 as f32, LOUPE_SIZE.1 as f32) };
                let to_cutout = |p: egui::Pos2| { let (px, py) = to_preview(p); negconvert::preview_to_cutout(px.clamp(0.0, ts.x), py.clamp(0.0, ts.y), info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip) };
                if resp.clicked_by(egui::PointerButton::Primary) && !ctrl {
                    if let Some(pos) = resp.interact_pointer_pos().filter(|p| rect.contains(*p)) {
                        self.loupe_at = Some(to_cutout(pos));
                        self.request_loupe_only();
                    }
                }
                // where the frame lies: the middle asked for, moved to lie inside the picture as the piece itself will be
                let (mx, my) = self.loupe_at.unwrap_or_else(|| self.loupe_default(&info));
                let at = (mx.clamp(wcw.min(info.cw as f32) / 2.0, (info.cw as f32 - wcw / 2.0).max(wcw.min(info.cw as f32) / 2.0)), my.clamp(wch.min(info.ch as f32) / 2.0, (info.ch as f32 - wch / 2.0).max(wch.min(info.ch as f32) / 2.0)));
                let corner = |dx: f32, dy: f32| { let (x, y) = negconvert::cutout_to_preview(at.0 + dx * wcw / 2.0, at.1 + dy * wch / 2.0, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip); to_screen(x, y) };
                let frame = egui::Rect::from_two_pos(corner(-1.0, -1.0), corner(1.0, 1.0));
                // (a frame too small to take hold of can be grabbed by the area round it)
                let grab = egui::Rect::from_center_size(frame.center(), frame.size().max(egui::Vec2::splat(28.0)));
                let on_frame = ui.interact(grab, ui.id().with("loupe-frame"), egui::Sense::click_and_drag());
                if on_frame.hovered() || on_frame.dragged() { ctx.set_cursor_icon(if on_frame.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab }); }
                if on_frame.dragged() {
                    self.loupe_at = Some(to_cutout(frame.center() + on_frame.drag_delta()));
                    self.request_loupe_only();
                }
                let over = ui.painter_at(rect);
                over.rect_stroke(frame.expand(1.0), 0.0, egui::Stroke::new(2.0, egui::Color32::BLACK), egui::StrokeKind::Outside);
                over.rect_stroke(frame, 0.0, egui::Stroke::new(1.5, ACCENT), egui::StrokeKind::Outside);
                if let Some((tex, size)) = self.loupe_tex.as_ref().map(|(t, s, _)| (t.clone(), *s)) {
                    // the piece itself, one pixel of the scan to one pixel of the screen (in a small window only the middle of it fits: at most
                    // 62 % of the picture's width and height)
                    let full_size = egui::vec2(size[0] as f32, size[1] as f32) / ctx.pixels_per_point();
                    let panel_size = full_size.min(egui::vec2(rect.width() * 0.62, rect.height() * 0.62));
                    let cut_off = (egui::Vec2::splat(1.0) - panel_size / full_size) / 2.0;
                    let inside = |min: egui::Pos2| egui::pos2(min.x.clamp(rect.min.x, (rect.max.x - panel_size.x).max(rect.min.x)), min.y.clamp(rect.min.y, (rect.max.y - panel_size.y).max(rect.min.y)));
                    // where it lies when it has not been moved: the corner the frame covers least (the bottom right when it is not in the way there)
                    let corners = [(false, false), (true, false), (false, true), (true, true)].map(|(left, top)| egui::Rect::from_min_size(egui::pos2(if left { rect.min.x + 12.0 } else { rect.max.x - 12.0 - panel_size.x }, if top { rect.min.y + 12.0 } else { rect.max.y - 12.0 - panel_size.y }), panel_size));
                    let covered = |r: &egui::Rect| { let i = r.expand(8.0).intersect(frame); if i.is_positive() { i.width() * i.height() } else { 0.0 } };
                    let auto = corners.iter().copied().min_by(|a, b| covered(a).total_cmp(&covered(b))).unwrap_or(corners[0]);
                    let mut panel = match self.loupe_panel { Some(off) => egui::Rect::from_min_size(inside(rect.min + off), panel_size), None => auto };
                    self.loupe_panel_at = Some(panel);
                    let on_panel = ui.interact(panel, ui.id().with("loupe-panel"), egui::Sense::click_and_drag());
                    if on_panel.hovered() || on_panel.dragged() { ctx.set_cursor_icon(if on_panel.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab }); }
                    if on_panel.dragged() {
                        panel = egui::Rect::from_min_size(inside(panel.min + on_panel.drag_delta()), panel_size);
                        self.loupe_panel = Some(panel.min - rect.min);
                    }
                    if on_panel.double_clicked() { self.loupe_panel = None; }
                    over.rect_filled(panel.expand(3.0), 2.0, egui::Color32::BLACK);
                    over.image(tex.id(), panel, egui::Rect::from_min_max(egui::pos2(cut_off.x, cut_off.y), egui::pos2(1.0 - cut_off.x, 1.0 - cut_off.y)), egui::Color32::WHITE);
                    over.rect_stroke(panel.expand(3.0), 2.0, egui::Stroke::new(1.5, ACCENT), egui::StrokeKind::Outside);
                    over.text(panel.left_top() + egui::vec2(6.0, 4.0), egui::Align2::LEFT_TOP, tr!("100 %  (sleep het venster of het kader)", "100 %  (drag this window or the frame)"), egui::FontId::proportional(12.0), egui::Color32::from_gray(230));
                }
            }
        }
        // the zones of the picture over it, and the zone under the pointer
        self.zone_under = None;
        let (focus, mode) = (self.zone_focus, if self.zone_mode == ZoneMode::Off && self.zone_focus.is_some() { ZoneMode::Color } else { self.zone_mode });
        if let Some(field) = self.zone_field.clone().filter(|f| f.w > 0 && mode != ZoneMode::Off) {
            let painter = ui.painter().with_clip_rect(rect);
            if let Some(pos) = resp.hover_pos() {
                let (px, py) = to_preview(pos);
                self.zone_under = field.at(px / ts.x, py / ts.y);
            }
            let hover = self.zone_hover.or(focus);
            match mode {
                ZoneMode::Color | ZoneMode::Gray => {
                    let key = (self.zone_id, mode, hover);
                    if self.zone_tex.as_ref().map(|(k, _)| *k) != Some(key) {
                        let img = zone_image(&field, mode, hover);
                        self.zone_tex = Some((key, ctx.load_texture("zones", img, egui::TextureOptions::LINEAR)));
                    }
                    if let Some((_, tex)) = &self.zone_tex { painter.image(tex.id(), rect, uv, egui::Color32::WHITE); }
                    // the numerals on the biggest patches
                    for l in field.labels.iter().filter(|l| l.area >= 0.01 && hover.is_none_or(|h| h == l.zone)) {
                        let at = to_screen(l.x * ts.x, l.y * ts.y);
                        if rect.contains(at) { zone_numeral(&painter, at, ZONE_ROMAN[l.zone as usize], 15.0); }
                    }
                }
                ZoneMode::Grid => {
                    let (gw, gh, cells) = zone_grid(&field, 24);
                    let st = field.w.max(field.h).div_ceil(24).max(1);
                    for gy in 0..gh { for gx in 0..gw {
                        let z = cells[gy * gw + gx];
                        let (u0, v0) = ((gx * st) as f32 / field.w as f32, (gy * st) as f32 / field.h as f32);
                        let (u1, v1) = ((((gx + 1) * st).min(field.w)) as f32 / field.w as f32, (((gy + 1) * st).min(field.h)) as f32 / field.h as f32);
                        let cell = egui::Rect::from_min_max(to_screen(u0 * ts.x, v0 * ts.y), to_screen(u1 * ts.x, v1 * ts.y));
                        if !cell.intersects(rect) { continue; }
                        let c = ZONE_COLORS[z as usize];
                        let alpha = match hover { Some(h) if h == z => 215, Some(_) => 40, None => 150 };
                        painter.rect_filled(cell.shrink(0.5), 0.0, egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], alpha));
                        if cell.width().min(cell.height()) > 16.0 && hover.is_none_or(|h| h == z) { zone_numeral(&painter, cell.center(), ZONE_ROMAN[z as usize], (cell.width() * 0.45).clamp(9.0, 16.0)); }
                    } }
                }
                ZoneMode::Off => {}
            }
        }
        // the clipping indicator: pure white in red, pure black in blue
        if self.clip_hi || self.clip_lo {
            if let Some(cf) = (if self.clip_conv { self.conv_clip_field.clone() } else { self.clip_field.clone() }).filter(|c| c.w > 0) {
                let key = (self.zone_id, self.clip_hi, self.clip_lo, self.clip_conv, self.clip_black, self.clip_white);
                if self.clip_tex.as_ref().map(|(k, _)| *k) != Some(key) {
                    let (hi, lo) = (self.clip_hi, self.clip_lo);
                    let (black, white) = (self.clip_black, self.clip_white);
                    let px: Vec<egui::Color32> = (0..cf.flags.len()).map(|i| {
                        let f = cf.flag_at(i, black, white);
                        if f & 1 != 0 && hi { egui::Color32::from_rgba_unmultiplied(255, 40, 40, 235) }
                        else if f & 2 != 0 && lo { egui::Color32::from_rgba_unmultiplied(40, 130, 255, 235) }
                        else { egui::Color32::TRANSPARENT }
                    }).collect();
                    self.clip_tex = Some((key, ctx.load_texture("clip", egui::ColorImage::new([cf.w, cf.h], px), egui::TextureOptions::NEAREST)));
                }
                if let Some((_, tex)) = &self.clip_tex { ui.painter().with_clip_rect(rect).image(tex.id(), rect, uv, egui::Color32::WHITE); }
            }
        }
        let geom = info.geom;
        // a spot (scan pixels) on the screen: centre and radius
        let on_screen = |sp: &Spot| {
            let (cx, cy) = geom.map(|g| scan_to_cutout(&g, sp.x, sp.y)).unwrap_or((sp.x, sp.y));
            let (px, py) = cutout_to_preview(cx, cy, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
            (to_screen(px, py), sp.r / info.st as f32 * screen_per_preview)
        };
        // the area measuring uses: the picture minus the border margin (Negative Lab Pro's "Border Buffer")
        if self.show_measure && self.tab == Tab::Conversion {
            let border = self.files.get(self.selected).and_then(|p| self.settings.get(p)).and_then(|s| s.border).unwrap_or(auto_border(info.framed)).clamp(0.0, 45.0) / 100.0;
            let (a, b) = (to_screen(ts.x * border, ts.y * border), to_screen(ts.x * (1.0 - border), ts.y * (1.0 - border)));
            let r = egui::Rect::from_min_max(a, b);
            let shade = egui::Color32::from_black_alpha(120);
            let painter = ui.painter().with_clip_rect(rect);
            for part in [egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, r.min.y)), egui::Rect::from_min_max(egui::pos2(rect.min.x, r.max.y), rect.max), egui::Rect::from_min_max(egui::pos2(rect.min.x, r.min.y), egui::pos2(r.min.x, r.max.y)), egui::Rect::from_min_max(egui::pos2(r.max.x, r.min.y), egui::pos2(rect.max.x, r.max.y))] {
                painter.rect_filled(part, 0.0, shade);
            }
            painter.rect_stroke(r, 0.0, egui::Stroke::new(1.5, egui::Color32::from_rgb(120, 220, 140)), egui::StrokeKind::Inside);
        }
        if self.tab == Tab::BurnDodge {
            let ctrl = ui.input(|i| i.modifiers.ctrl);
            let painter = ui.painter().with_clip_rect(rect);
            let regions: Vec<Region> = self.files.get(self.selected).and_then(|p| self.settings.get(p)).map(|s| s.dodge.clone()).unwrap_or_default();
            let orange = egui::Color32::from_rgb(255, 150, 30);
            let blue = egui::Color32::from_rgb(90, 170, 255);
            // what is selected, tinted
            if self.show_selection {
                for (idx, tex) in &self.dodge_tex {
                    let tint = if *idx == self.dodge_sel { egui::Color32::from_rgba_unmultiplied(255, 140, 20, 110) } else { egui::Color32::from_rgba_unmultiplied(90, 160, 255, 60) };
                    painter.image(tex.id(), rect, uv, tint);
                }
            }
            let to_screen_pt = |p: &[f32; 2]| {
                let (cx, cy) = geom.map(|g| scan_to_cutout(&g, p[0], p[1])).unwrap_or((p[0], p[1]));
                let (px, py) = cutout_to_preview(cx, cy, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
                to_screen(px, py)
            };
            // the lines as drawn (hidden together with the tint)
            for (i, r) in regions.iter().enumerate().filter(|_| self.show_selection) {
                let (color, width) = if i == self.dodge_sel { (orange, 1.6) } else { (blue, 1.0) };
                for stroke in &r.strokes {
                    let pts: Vec<egui::Pos2> = stroke.iter().map(to_screen_pt).collect();
                    painter.add(egui::Shape::line(pts, egui::Stroke::new(width, color)));
                }
                // lines that take away from the selection
                let cut_color = if i == self.dodge_sel { egui::Color32::from_rgb(40, 210, 255) } else { egui::Color32::from_rgb(90, 130, 170) };
                for stroke in &r.cuts {
                    let pts: Vec<egui::Pos2> = stroke.iter().map(to_screen_pt).collect();
                    painter.add(egui::Shape::line(pts, egui::Stroke::new(width, cut_color)));
                }
            }
            if !self.dodge_paint && self.drawing.len() >= 2 {
                let pts: Vec<egui::Pos2> = self.drawing.iter().map(to_screen_pt).collect();
                painter.add(egui::Shape::line(pts, egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 40, 40))));
            }
            if resp.hovered() && !ctrl { ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair); }
            // the screen size of the brush: scan pixels to screen pixels, from two points of the scan
            let k = to_screen_pt(&[0.0, 0.0]).distance(to_screen_pt(&[1000.0, 0.0])) / 1000.0;
            let to_scan_pt = |pos: egui::Pos2| -> [f32; 2] {
                let (px, py) = to_preview(pos);
                let (cx, cy) = preview_to_cutout(px, py, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
                let (x, y) = geom.map(|g| cutout_to_scan(&g, cx, cy)).unwrap_or((cx, cy));
                [x, y]
            };
            let shift = ui.input(|i| i.modifiers.shift);
            let pen_cut = self.dodge_cut != shift;
            let pen_color = if pen_cut { egui::Color32::from_rgb(40, 210, 255) } else { orange };
            // keys: [ and ] size the brush, X turns the pen round (add / take away), 1 to 0 give the opacity (10 % to 100 %)
            if self.dodge_paint && !ui.ctx().egui_wants_keyboard_input() && !ctrl {
                let (smaller, bigger, turn, digit) = ui.input(|i| (
                    i.key_pressed(egui::Key::OpenBracket), i.key_pressed(egui::Key::CloseBracket), i.key_pressed(egui::Key::X),
                    [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9, egui::Key::Num0].iter().position(|k| i.key_pressed(*k)),
                ));
                if smaller { self.dodge_radius = (self.dodge_radius / 1.15).clamp(10.0, 1000.0); }
                if bigger { self.dodge_radius = (self.dodge_radius * 1.15).clamp(10.0, 1000.0); }
                if turn { self.dodge_cut = !self.dodge_cut; }
                if let Some(d) = digit { self.dodge_opacity = (d as f32 + 1.0) * 10.0; }
            }
            let (opacity, hardness) = (self.dodge_opacity.clamp(1.0, 100.0) / 100.0, self.dodge_hardness.clamp(0.0, 100.0) / 100.0);
            let rs = (self.dodge_radius * k).max(2.0);
            if self.dodge_paint {
                // the stroke on the screen as it is made: the same soft tip and the same opacity as the selection it becomes (a coarse grid over
                // the picture), so that what is seen while painting is what comes, without lines or outlines
                if let Some(l) = &self.live {
                    if l.rect != rect || l.uv != uv || l.ended.is_some_and(|(_, t)| t.elapsed().as_secs_f32() > 8.0) || (l.ended.is_none() && self.drawing.is_empty()) { self.live = None; }
                }
                if !self.drawing.is_empty() {
                    if self.live.as_ref().is_none_or(|l| l.ended.is_some()) {
                        let cs = (rect.width().max(rect.height()) / 640.0).max(1.0);
                        let (gw, gh) = ((rect.width() / cs).ceil() as usize + 1, (rect.height() / cs).ceil() as usize + 1);
                        self.live = Some(LiveStroke { acc: negconvert::StrokeAccum::new((gw, gh), rs / cs, hardness, opacity), gw, gh, cs, rect, uv, done: 0, add: !self.drawing_cut, tex: None, ended: None });
                    }
                    if let Some(l) = self.live.as_mut().filter(|l| self.drawing.len() > l.done) {
                        for p in &self.drawing[l.done..] { let q = to_screen_pt(p); l.acc.push(((q.x - rect.min.x) / l.cs, (q.y - rect.min.y) / l.cs)); }
                        l.done = self.drawing.len();
                        let rgba: Vec<u8> = l.acc.alphas().flat_map(|c| [255, 255, 255, (c * 255.0).round().clamp(0.0, 255.0) as u8]).collect();
                        let img = egui::ColorImage::from_rgba_unmultiplied([l.gw, l.gh], &rgba);
                        match &mut l.tex { Some(t) => t.set(img, egui::TextureOptions::LINEAR), None => l.tex = Some(ui.ctx().load_texture("live-stroke", img, egui::TextureOptions::LINEAR)) }
                    }
                }
                if let Some(l) = &self.live {
                    if let Some(t) = &l.tex {
                        let tint = if l.add { egui::Color32::from_rgba_unmultiplied(255, 140, 20, 110) } else { egui::Color32::from_rgba_unmultiplied(40, 210, 255, 110) };
                        let cells = egui::Rect::from_min_size(l.rect.min, egui::vec2(l.gw as f32 * l.cs, l.gh as f32 * l.cs));
                        painter.image(t.id(), cells, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
                    }
                }
            }
            if self.dodge_paint && !ctrl {
                // the tip follows the pointer: a circle as far as the brush reaches and, when it has a soft rim, one where the solid part ends
                if let Some(pos) = resp.hover_pos().or_else(|| resp.interact_pointer_pos()).filter(|p| rect.contains(*p)) {
                    painter.circle_stroke(pos, rs, egui::Stroke::new(1.5, pen_color));
                    painter.circle_stroke(pos, rs + 1.0, egui::Stroke::new(1.0, egui::Color32::from_black_alpha(160)));
                    if hardness < 0.97 && rs * hardness > 3.0 { painter.circle_stroke(pos, rs * hardness, egui::Stroke::new(1.0, pen_color.gamma_multiply(0.55))); }
                }
            }
            // drawing: every move of the pointer is taken, not only where the mouse is once per frame
            if resp.drag_started_by(egui::PointerButton::Primary) && !ctrl {
                self.drawing.clear();
                self.live = None;
                // Shift turns the pen round for one line: adding becomes taking away and the other way round
                self.drawing_cut = self.dodge_cut != ui.input(|i| i.modifiers.shift);
                // the brush paints from where the button went down (the drag only starts a few pixels later), and what it paints is seen
                if self.dodge_paint {
                    self.show_selection = true;
                    if let Some(o) = ui.input(|i| i.pointer.press_origin()).filter(|p| rect.contains(*p)) { self.drawing.push(to_scan_pt(o)); }
                }
            }
            if resp.dragged_by(egui::PointerButton::Primary) && !ctrl {
                let mut moves: Vec<egui::Pos2> = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::PointerMoved(p) = e { Some(*p) } else { None }).collect());
                if let Some(p) = resp.interact_pointer_pos() { moves.push(p); }
                for pos in moves {
                    if !rect.contains(pos) { continue; }
                    let at = to_scan_pt(pos);
                    if self.drawing.last().is_none_or(|l| to_screen_pt(l).distance(pos) >= 1.5) { self.drawing.push(at); }
                }
                ui.ctx().request_repaint();
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) && !self.drawing.is_empty() {
                let stroke = std::mem::take(&mut self.drawing);
                let (sel, cut, paint, radius) = (self.dodge_sel, self.drawing_cut, self.dodge_paint, self.dodge_radius);
                if paint {
                    // until the picture with the new selection is there, the stroke stays on the screen as it was painted
                    let seq = self.seq;
                    if let Some(l) = &mut self.live { l.ended = Some((seq, std::time::Instant::now())); }
                } else { self.live = None; }
                if paint {
                    // a brush stroke keeps a point for every sixth of the tip's radius: enough to follow the stroke closely, little to store
                    let gap = (radius / 6.0).max(1.0);
                    let mut kept: Vec<[f32; 2]> = Vec::new();
                    for p in &stroke { if kept.last().is_none_or(|l| (l[0] - p[0]).hypot(l[1] - p[1]) >= gap) { kept.push(*p); } }
                    if let (Some(last), Some(k)) = (stroke.last(), kept.last()) { if k != last { kept.push(*last); } }
                    let mut used = 0;
                    if let Some(st) = self.settings_of() {
                        if st.dodge.is_empty() { st.dodge.push(Region::default()); }
                        used = sel.min(st.dodge.len() - 1);
                        st.dodge[used].add_paint(!cut, radius, opacity, hardness, kept);
                    }
                    self.dodge_sel = used;
                    *changed = true;
                } else if stroke.len() >= 2 {
                    let mut used = 0;
                    if let Some(st) = self.settings_of() {
                        if st.dodge.is_empty() { st.dodge.push(Region::default()); }
                        used = sel.min(st.dodge.len() - 1);
                        st.dodge[used].add_stroke(stroke, cut);
                    }
                    self.dodge_sel = used;
                    *changed = true;
                }
            }
            // one click with the brush is a round dot
            if self.dodge_paint && !ctrl && resp.clicked_by(egui::PointerButton::Primary) {
                if let Some(pos) = resp.interact_pointer_pos().filter(|p| rect.contains(*p)) {
                    let (sel, radius, at) = (self.dodge_sel, self.dodge_radius, to_scan_pt(pos));
                    let mut used = 0;
                    if let Some(st) = self.settings_of() {
                        if st.dodge.is_empty() { st.dodge.push(Region::default()); }
                        used = sel.min(st.dodge.len() - 1);
                        st.dodge[used].add_paint(!pen_cut, radius, opacity, hardness, vec![at]);
                    }
                    self.dodge_sel = used;
                    *changed = true;
                }
            }
            return;
        }
        if !retouch { return; }
        use negconvert::Mode;
        self.handle_at = None;
        let manual: Vec<Spot> = self.files.get(self.selected).and_then(|p| self.settings.get(p)).map(|s| s.spots.clone()).unwrap_or_default();
        let painter = ui.painter().with_clip_rect(rect);
        // a source (heal, clone) on the screen: centre and radius
        let src_screen = |sp: &Spot| -> Option<(egui::Pos2, f32)> {
            let (sx, sy) = sp.src?;
            let (cx, cy) = geom.map(|g| scan_to_cutout(&g, sx, sy)).unwrap_or((sx, sy));
            let (px, py) = cutout_to_preview(cx, cy, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
            Some((to_screen(px, py), sp.r / info.st as f32 * screen_per_preview))
        };
        let cyan = egui::Color32::from_rgb(80, 220, 230);
        if self.show_spots {
            for (i, sp) in manual.iter().enumerate() {
                let (c, r) = on_screen(sp);
                let chosen = self.sel_spot == Some(i);
                painter.circle_stroke(c, r.max(4.0), egui::Stroke::new(if chosen { 3.0 } else { 2.0 }, ACCENT));
                if sp.mode != Mode::Remove {
                    if let Some((sc, sr)) = src_screen(sp) {
                        let col = if chosen { cyan } else { cyan.gamma_multiply(0.5) };
                        painter.circle_stroke(sc, sr.max(4.0), egui::Stroke::new(if chosen { 2.5 } else { 1.2 }, col));
                        painter.line_segment([c, sc], egui::Stroke::new(1.0, col));
                    }
                }
            }
        }
        // the source of the chosen spot can be dragged (its handle is shown even when the other spots are hidden)
        if let Some(sp) = self.sel_spot.and_then(|i| manual.get(i)).filter(|sp| sp.mode != Mode::Remove) {
            self.handle_at = src_screen(sp);
            if let (Some((sc, sr)), false) = (self.handle_at, self.show_spots) { painter.circle_stroke(sc, sr.max(4.0), egui::Stroke::new(2.5, cyan)); }
        }
        let blue = egui::Color32::from_rgb(90, 190, 255);
        for sp in &self.suggestions { let (c, r) = on_screen(sp); painter.circle_stroke(c, r.max(5.0), egui::Stroke::new(1.5, blue)); }
        if self.src_drag {
            if resp.dragged_by(egui::PointerButton::Primary) {
                if let (Some(pos), Some(i)) = (ui.input(|i| i.pointer.interact_pos()), self.sel_spot) {
                    let (px, py) = to_preview(pos);
                    if let Some((x, y)) = self.scan_of_preview(px, py) {
                        if let Some(sp) = self.settings_of().and_then(|s| s.spots.get_mut(i)) { sp.src = Some((x, y)); }
                    }
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    ui.ctx().request_repaint();
                }
            } else {
                // let go: the repair is made again with the moved source
                self.src_drag = false;
                *changed = true;
            }
        }
        // the brush: its size on the picture instead of the pointer
        let over_handle = self.handle_at.zip(resp.hover_pos()).is_some_and(|((c, r), p)| c.distance(p) <= r.max(10.0));
        if resp.hovered() && !self.src_drag {
            if over_handle { ui.ctx().set_cursor_icon(egui::CursorIcon::Grab); }
            else if let Some(p) = resp.hover_pos() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                let r = (self.dust_radius / info.st as f32 * screen_per_preview).max(3.0);
                let soft = r * (1.0 + self.brush_feather / 100.0);
                painter.circle_stroke(p, soft, egui::Stroke::new(1.0, egui::Color32::from_white_alpha(90)));
                painter.circle_stroke(p, r, egui::Stroke::new(3.0, egui::Color32::from_black_alpha(170)));
                painter.circle_stroke(p, r, egui::Stroke::new(1.5, egui::Color32::WHITE));
                painter.circle_filled(p, 1.5, egui::Color32::WHITE);
            }
        }
        // keys over the picture: [ and ] size the brush, Delete takes the chosen spot away, Escape lets it go
        if resp.hovered() && !ui.ctx().egui_wants_keyboard_input() {
            let (del, esc, smaller, bigger) = ui.input(|i| (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace), i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::OpenBracket), i.key_pressed(egui::Key::CloseBracket)));
            if smaller { self.dust_radius = (self.dust_radius / 1.15).clamp(3.0, 300.0); }
            if bigger { self.dust_radius = (self.dust_radius * 1.15).clamp(3.0, 300.0); }
            if esc { self.sel_spot = None; }
            // Ctrl + Z takes away what the last click or line added
            if ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) && self.last_added > 0 {
                let n = self.last_added;
                if let Some(st) = self.settings_of() { let keep = st.spots.len().saturating_sub(n); st.spots.truncate(keep); *changed = true; }
                self.last_added = 0;
                self.sel_spot = None;
            }
            if let (true, Some(i)) = (del, self.sel_spot) {
                if let Some(st) = self.settings_of() { if i < st.spots.len() { st.spots.remove(i); *changed = true; } }
                self.sel_spot = None;
            }
        }
        // a drag draws a line of spots (a hair, a scratch): one every step along the path, in the mode, size and softness chosen
        if !self.src_drag && !ctrl {
            if resp.drag_started_by(egui::PointerButton::Primary) { self.spot_stroke = None; self.stroke_n = 0; }
            if resp.dragged_by(egui::PointerButton::Primary) {
                let mut moves: Vec<egui::Pos2> = Vec::new();
                if self.spot_stroke.is_none() { if let Some(o) = ui.input(|i| i.pointer.press_origin()) { moves.push(o); } }
                moves.extend(ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::PointerMoved(p) = e { Some(*p) } else { None }).collect::<Vec<_>>()));
                if let Some(p) = resp.interact_pointer_pos() { moves.push(p); }
                let step = (self.dust_radius * 1.2).max(4.0);
                let mut made: Vec<Spot> = Vec::new();
                let mut last = self.spot_stroke;
                for pos in moves {
                    if !rect.contains(pos) { continue; }
                    let (px, py) = to_preview(pos);
                    let Some(to) = self.scan_of_preview(px, py) else { continue };
                    let (pts, end) = stroke_points(last, to, step);
                    last = end;
                    for (x, y) in pts { made.push(self.new_spot(x, y, self.dust_radius)); }
                }
                self.spot_stroke = last;
                if !made.is_empty() {
                    self.stroke_n += made.len();
                    if let Some(st) = self.settings_of() { st.spots.extend(made); self.sel_spot = Some(st.spots.len() - 1); }
                }
                ui.ctx().request_repaint();
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) && self.stroke_n > 0 {
                // the repair is made once, when the line is done
                dlog(&format!("lijn getrokken met {} plekjes", self.stroke_n));
                self.last_added = self.stroke_n;
                self.stroke_n = 0;
                self.spot_stroke = None;
                *changed = true;
            }
        }
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let hit = self.suggestions.iter().position(|sp| { let (c, r) = on_screen(sp); c.distance(pos) <= r.max(9.0) });
                // a click on a spot already picked chooses it (its source can then be moved); rightclick takes it away
                let picked = manual.iter().position(|sp| { let (c, r) = on_screen(sp); c.distance(pos) <= r.max(9.0) });
                let (px, py) = to_preview(pos);
                let at = self.scan_of_preview(px, py);
                let (new, what) = match (hit, picked) {
                    (Some(i), _) => { let p = self.suggestions.remove(i); (Some(self.new_spot(p.x, p.y, p.r)), format!("voorstel aangenomen (scan {:.0},{:.0} r {:.0})", p.x, p.y, p.r)) }
                    (None, Some(i)) => { self.sel_spot = Some(i); (None, format!("plekje {} gekozen", i + 1)) }
                    (None, None) => match at {
                        Some((x, y)) => (Some(self.new_spot(x, y, self.dust_radius)), format!("nieuw plekje (scan {x:.0},{y:.0} r {:.0}, {:?})", self.dust_radius, self.brush)),
                        None => (None, "niets".to_string()),
                    },
                };
                dlog(&format!("klik op ({:.0},{:.0}): {what}", pos.x, pos.y));
                if let Some(new) = new {
                    let idx = self.settings_of().map(|st| { st.spots.push(new); st.spots.len() - 1 });
                    if idx.is_some() { self.sel_spot = idx; self.last_added = 1; *changed = true; }
                }
            }
        }
        if resp.secondary_clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if let Some(i) = manual.iter().position(|sp| { let (c, r) = on_screen(sp); c.distance(pos) <= r.max(9.0) }) {
                    if let Some(st) = self.settings_of() { st.spots.remove(i); *changed = true; }
                    self.sel_spot = None;
                }
            }
        }
    }

    /// True while the retouch tab is open (the old test aids switch the same mode on with `dust_mode`).
    fn retouching(&self) -> bool { self.tab == Tab::Retouch || self.dust_mode }

    /// A place of the preview (its pixels) as a place of the scan, and back.
    fn scan_of_preview(&self, px: f32, py: f32) -> Option<(f32, f32)> {
        let info = self.result_info?;
        let (cx, cy) = preview_to_cutout(px, py, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
        Some(info.geom.map(|g| cutout_to_scan(&g, cx, cy)).unwrap_or((cx, cy)))
    }
    fn preview_of_scan(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let info = self.result_info?;
        let (cx, cy) = info.geom.map(|g| scan_to_cutout(&g, x, y)).unwrap_or((x, y));
        Some(cutout_to_preview(cx, cy, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip))
    }

    /// A good place (in scan pixels) to heal or clone a spot at (`x`, `y`) with radius `r` from, found on the preview.
    fn auto_source(&self, x: f32, y: f32, r: f32) -> Option<(f32, f32)> {
        let (lw, lh, luma) = self.preview_luma.as_ref()?;
        let info = self.result_info?;
        let (px, py) = self.preview_of_scan(x, y)?;
        let (sx, sy) = negconvert::pick_source(luma, *lw, *lh, px, py, r / info.st as f32)?;
        self.scan_of_preview(sx, sy)
    }

    /// A new spot at (`x`, `y`) with what the retouch tab has set; a heal or clone gets a source found for it.
    fn new_spot(&self, x: f32, y: f32, r: f32) -> Spot {
        let mut sp = Spot::new(x, y, r, 1.0);
        sp.mode = self.brush;
        sp.feather = self.brush_feather;
        sp.opacity = self.brush_opacity;
        if sp.mode != negconvert::Mode::Remove { sp.src = self.auto_source(x, y, r); }
        sp
    }

    /// The retouch tab: how a spot is repaired, the brush, the proposals and the automatic repair.
    /// The tab Copy: which groups of the settings of the open negative go to the whole film or to one other negative.
    fn copy_panel(&mut self, ui: &mut egui::Ui) {
        let mut do_copy = false;
        let names: Vec<String> = self.files.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().trim().to_string()).unwrap_or_default()).collect();
        let selected = self.selected;
        let others: Vec<usize> = (0..names.len()).filter(|i| *i != selected).collect();
        if self.copy_on.len() != COPY_GROUPS.len() { self.copy_on = standard_copy_groups(); }
        if self.copy_to.is_some_and(|i| i == selected || i >= names.len()) { self.copy_to = None; }
        egui::Panel::right("copy").default_size(460.0).size_range(340.0..=900.0).resizable(true).show(ui, |ui| {
            right_scroll(ui).show(ui, |ui| {
                ui.heading(tr!("Instellingen kopiëren", "Copy settings"));
                ui.add_space(4.0);
                ui.label(trf!("Van: {}", "From: {}", names.get(selected).cloned().unwrap_or_default()));
                ui.add_space(4.0);
                ui.label(tr!("Naar:", "To:"));
                if ui.radio(self.copy_to.is_none(), trf!("alle andere negatieven van de film ({})", "all other negatives of the film ({})", others.len())).clicked() { self.copy_to = None; }
                ui.horizontal(|ui| {
                    if ui.radio(self.copy_to.is_some(), tr!("één negatief:", "one negative:")).clicked() && self.copy_to.is_none() { self.copy_to = others.first().copied(); }
                    let shown = self.copy_to.and_then(|i| names.get(i).cloned()).unwrap_or_else(|| tr!("kies…", "choose…").into());
                    egui::ComboBox::from_id_salt("copy_to").selected_text(shown).show_ui(ui, |ui| {
                        for &i in &others { if ui.selectable_label(self.copy_to == Some(i), names[i].clone()).clicked() { self.copy_to = Some(i); } }
                    });
                });
                ui.add_space(6.0);
                ui.label(tr!("Wat:", "What:"));
                for (g, on) in COPY_GROUPS.iter().zip(self.copy_on.iter_mut()) { ui.checkbox(on, g.title()).on_hover_text(g.explain()); }
                ui.horizontal(|ui| {
                    if ui.small_button(tr!("Alles", "All")).clicked() { self.copy_on.iter_mut().for_each(|b| *b = true); }
                    if ui.small_button(tr!("Niets", "None")).clicked() { self.copy_on.iter_mut().for_each(|b| *b = false); }
                    if ui.small_button(tr!("Standaard", "Default")).on_hover_text(tr!("Alles behalve het kader, de handmatige plekjes en de selecties van Burn & Dodge: die horen bij één foto.", "Everything except the frame, the hand-picked spots and the Burn & Dodge selections: those belong to one picture.")).clicked() { self.copy_on = standard_copy_groups(); }
                });
                ui.add_space(6.0);
                if others.is_empty() { ui.label(tr!("Er is maar één negatief in deze map.", "There is only one negative in this folder.")); }
                let ready = self.copy_on.iter().any(|b| *b) && !others.is_empty();
                if ui.add_enabled(ready, egui::Button::new(tr!("Kopiëren", "Copy"))).clicked() { do_copy = true; }
            });
        });
        if do_copy {
            let cur = self.files.get(selected).map(|p| self.settings.get(p).cloned().unwrap_or_default());
            if let Some(cur) = cur {
                let targets: Vec<PathBuf> = match self.copy_to { Some(i) => self.files.get(i).cloned().into_iter().collect(), None => others.iter().filter_map(|i| self.files.get(*i).cloned()).collect() };
                let on = self.copy_on.clone();
                let mut differed = 0;
                for p in &targets { let st = self.settings.entry(p.clone()).or_default(); differed += copy_settings(&cur, st, &on); }
                self.last_prefetch = None;
                let n = format!("{} {}", targets.len(), if targets.len() == 1 { tr!("negatief", "negative") } else { tr!("negatieven", "negatives") });
                if differed > 0 { self.touched(); self.status = trf!("Instellingen gekopieerd naar {n} ({differed} instellingen veranderd).", "Settings copied to {n} ({differed} settings changed)."); }
                else { self.status = trf!("Niets veranderd: {n} had de gekozen instellingen al.", "Nothing changed: {n} already had the chosen settings."); }
            }
        }
    }

    fn retouch_panel(&mut self, ui: &mut egui::Ui, changed: &mut bool) {
        use negconvert::Mode;
        egui::Panel::right("retouch").default_size(460.0).size_range(340.0..=900.0).resizable(true).show(ui, |ui| {
            right_scroll(ui).show(ui, |ui| {
                let Some(name) = self.current().and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(str::to_string) else {
                    ui.label(tr!("Geen negatief gekozen.", "No negative selected."));
                    return;
                };
                ui.heading(name);
                self.shot_label(ui);
                let (mut mode, mut radius, mut feather, mut opacity, mut sens, mut slim, mut quiet) = (self.brush, self.dust_radius, self.brush_feather, self.brush_opacity, self.suggest_sens, self.slim_suggest, self.quiet_suggest);
                let mut show_spots = self.show_spots;
                let (n_sug, zoomed) = (self.suggestions.len(), self.zoom > 1.01);
                let n_undo = match (&self.spots_undo, self.files.get(self.selected)) { (Some((p, v)), Some(cur)) if p == cur => v.len(), _ => 0 };
                let (mut want_suggest, mut take_all, mut clear_suggestions, mut reset_zoom, mut clear_spots, mut restore_spots) = (false, false, false, false, false, false);
                let (mut want_follow, mut stop_follow, mut undo_follow) = (false, false, false);
                let (n_files, follow, n_followed) = (self.files.len(), self.follow, self.follow_added.iter().map(|(_, v)| v.len()).sum::<usize>());
                ui.strong(tr!("Plekjes met de hand", "Spots by hand"));
                ui.horizontal_wrapped(|ui| {
                    for (m, label) in [(Mode::Remove, tr!("Verwijderen", "Remove")), (Mode::Heal, tr!("Heal", "Heal")), (Mode::Clone, tr!("Clone", "Clone"))] {
                        if ui.selectable_label(mode == m, egui::RichText::new(label).size(15.0)).clicked() { mode = m; }
                    }
                });
                let n_spots = self.files.get(self.selected).and_then(|p| self.settings.get(p)).map(|s| s.spots.len()).unwrap_or(0);
                ui.label(trf!("{n_spots} plekje(s) op deze foto", "{n_spots} spot(s) on this picture"));
                let _ = slider_d(ui, tr!("Grootte (px)", "Size (px)"), &mut radius, 3.0..=300.0, 40.0);
                let _ = slider_d(ui, tr!("Rand (feather)", "Edge (feather)"), &mut feather, 0.0..=100.0, 50.0);
                let _ = slider_d(ui, tr!("Dekking (opacity)", "Opacity"), &mut opacity, 0.0..=100.0, 100.0);
                ui.checkbox(&mut show_spots, tr!("Toon de plekjes", "Show the spots"));
                if ui.button(tr!("Zoek stof (voorstel)", "Find dust (proposal)")).clicked() { want_suggest = true; }
                ui.checkbox(&mut slim, tr!("Slim zoeken: elk plekje beoordeeld, ook op grijs (best eerst)", "Smart search: every spot judged, also on grey (best first)")).on_hover_text(tr!("Zoekt ook op middengrijze delen van de scan en beoordeelt elk plekje met een model dat van jouw handplekken en van beoordeelde voorbeelden heeft geleerd. De gevoeligheid bepaalt dan hoe zeker het model moet zijn. Uit: de gewone stofzoeker.", "Also searches mid-grey parts of the scan and judges every spot with a model that learned from your hand-picked spots and from judged examples. The sensitivity then sets how sure the model must be. Off: the ordinary dust finder."));
                ui.add_enabled(slim, egui::Checkbox::new(&mut quiet, tr!("Alleen rustige delen (lucht)", "Quiet parts only (sky)"))).on_hover_text(tr!("Alleen plekjes op een vlak deel van de foto, zoals een lucht: daar zie je stof meteen en is het model het zekerst. Werkt met Slim zoeken.", "Only spots on a flat part of the picture, such as a sky: dust shows there at once and the model is surest. Works with Smart search."));
                let _ = slider_d(ui, tr!("Gevoeligheid voorstel", "Sensitivity of the proposal"), &mut sens, 0.0..=100.0, 70.0);
                // the buttons that come and go (the proposals) stay below the ones that stay, so a button never slides under the pointer
                if n_spots > 0 && ui.button(trf!("Mijn {n_spots} plekjes wissen", "Clear my {n_spots} spots")).clicked() { clear_spots = true; }
                if n_undo > 0 && n_spots == 0 && ui.button(trf!("Mijn {n_undo} plekjes terugzetten", "Put back my {n_undo} spots")).clicked() { restore_spots = true; }
                match follow {
                    Some((d, t)) => { ui.horizontal(|ui| { ui.add(egui::ProgressBar::new(d as f32 / t.max(1) as f32).desired_width(200.0).text(trf!("{d}/{t} negatieven", "{d}/{t} negatives"))); if ui.button(tr!("Stoppen", "Stop")).clicked() { stop_follow = true; } }); }
                    None => if n_spots > 0 && n_files > 1 && ui.button(tr!("Deze plekjes in de hele film zoeken", "Find these spots in the whole film")).on_hover_text(tr!("Zoekt elk plekje van dit negatief in de andere negatieven, op en vlak bij dezelfde plek (stof op de sensor zit in elke scan bijna op dezelfde plaats), en voegt het daar toe. Waar het beeld het plekje verbergt, wordt niets toegevoegd. Het duurt een paar minuten; aan het eind komen de plekjes erbij, en die kun je dan weer weghalen.", "Looks for each spot of this negative in the other negatives, on and close to the same place (dust on the sensor sits in every scan at nearly the same place), and adds it there. Where the picture hides the spot, nothing is added. It takes a few minutes; the spots are added at the end, and can be taken away again then.")).clicked() { want_follow = true; },
                }
                if follow.is_none() && n_followed > 0 && ui.button(trf!("De {n_followed} gezochte plekjes weer weghalen", "Remove the {n_followed} spots that were found")).clicked() { undo_follow = true; }
                if n_sug > 0 {
                    ui.horizontal(|ui| {
                        if ui.button(trf!("Alle {n_sug} voorstellen overnemen", "Take all {n_sug} proposals")).clicked() { take_all = true; }
                        if ui.button(tr!("Voorstellen wissen", "Clear proposals")).clicked() { clear_suggestions = true; }
                    });
                }
                if zoomed && ui.button(tr!("Zoom: hele beeld", "Zoom: whole picture")).clicked() { reset_zoom = true; }
                ui.separator();
                ui.strong(tr!("Automatisch (voor de conversie)", "Automatic (before the conversion)"));
                if let Some(s) = self.settings_of() {
                    let mut dust_on = s.dust.is_some();
                    if ui.checkbox(&mut dust_on, tr!("Stof verwijderen", "Remove dust")).changed() { s.dust = if dust_on { Some(60.0) } else { None }; *changed = true; }
                    if let Some(d) = &mut s.dust { *changed |= slider_d(ui, tr!("Gevoeligheid stof", "Dust sensitivity"), d, 0.0..=100.0, 60.0); }
                    let mut hair_on = s.hair.is_some();
                    if ui.checkbox(&mut hair_on, tr!("Haren en krassen verwijderen", "Remove hairs and scratches")).changed() { s.hair = if hair_on { Some(60.0) } else { None }; *changed = true; }
                    if let Some(hr) = &mut s.hair { *changed |= slider_d(ui, tr!("Gevoeligheid haren", "Hair sensitivity"), hr, 0.0..=100.0, 60.0); }
                    *changed |= ui.checkbox(&mut s.dodge_layers, tr!("PSD met lagen: retouch en burn & dodge elk als laag met laagmasker", "Layered PSD: retouch and burn & dodge each as a layer with a layer mask")).changed();
                }
                // what changed in the brush also goes to the spot that is chosen
                let edited = (mode != self.brush, radius != self.dust_radius, feather != self.brush_feather, opacity != self.brush_opacity);
                let (old_brush, old_radius) = (self.brush, self.dust_radius);
                (self.brush, self.dust_radius, self.brush_feather, self.brush_opacity, self.suggest_sens, self.show_spots, self.slim_suggest, self.quiet_suggest) = (mode, radius, feather, opacity, sens, show_spots, slim, quiet);
                if let Some(i) = self.sel_spot {
                    let src_for = if edited.0 && mode != Mode::Remove { self.settings.get(&self.files[self.selected]).and_then(|s| s.spots.get(i)).and_then(|sp| if sp.src.is_none() { self.auto_source(sp.x, sp.y, sp.r) } else { None }) } else { None };
                    if let Some(sp) = self.settings_of().and_then(|s| s.spots.get_mut(i)) {
                        if edited.0 { sp.mode = mode; if sp.src.is_none() { sp.src = src_for; } }
                        if edited.1 { sp.r = radius; }
                        if edited.2 { sp.feather = feather; }
                        if edited.3 { sp.opacity = opacity; }
                        if edited.0 || edited.1 || edited.2 || edited.3 { *changed = true; }
                    }
                }
                let _ = (old_brush, old_radius);
                if reset_zoom { self.zoom = 1.0; self.pan = egui::vec2(0.5, 0.5); }
                if clear_suggestions { self.suggestions.clear(); }
                if take_all {
                    let sug = std::mem::take(&mut self.suggestions);
                    dlog(&format!("knop: alle {} voorstellen overgenomen", sug.len()));
                    let sug: Vec<Spot> = sug.into_iter().map(|p| { let mut sp = self.new_spot(p.x, p.y, p.r); sp.strength = p.strength; sp }).collect();
                    if let Some(st) = self.settings_of() { st.spots.extend(sug); *changed = true; }
                }
                if clear_spots && self.wipe_spots() { *changed = true; }
                if restore_spots && self.restore_spots() { *changed = true; }
                if want_suggest { self.request_suggestions(sens); }
                if want_follow { let ctx = ui.ctx().clone(); self.start_follow(&ctx); }
                if stop_follow { self.follow_stop.store(true, std::sync::atomic::Ordering::Relaxed); self.follow_run += 1; self.follow = None; self.follow_rows.clear(); self.status = tr!("Zoeken gestopt: er is niets toegevoegd.", "Search stopped: nothing was added.").into(); }
                if undo_follow { let n = Self::undo_follow(self); self.status = trf!("{n} gezochte plekjes weggehaald.", "{n} spots that were found are removed."); }
            });
        });
    }

    /// The scan with the picture area on it, which can be dragged: inside to move it, an edge or corner to resize it.
    fn scan_editor(&mut self, ui: &mut egui::Ui) {
        let area = self.effective_crop();
        let Some(sv) = self.scan_here() else { return };
        let problem = sv.problem.clone();
        let (tex, step, (iw, ih)) = (sv.tex.clone(), sv.step as f32, (sv.w as f32, sv.h as f32));
        let avail = ui.available_rect_before_wrap();
        let k = (avail.width() / iw).min(avail.height() / ih);
        let rect = egui::Rect::from_center_size(avail.center(), egui::vec2(iw, ih) * k);
        let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        let scale = k / step; // screen pixels per scan pixel
        // picking the film base: a piece of clear film (between two frames, along the edge) dragged over, or a click on it
        if self.pick_base {
            if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair); }
            let banner = egui::Rect::from_min_size(rect.left_top() + egui::vec2(10.0, 10.0), egui::vec2(rect.width().min(680.0) - 20.0, 44.0));
            ui.painter().rect_filled(banner, 4.0, egui::Color32::from_black_alpha(190));
            ui.painter().text(banner.left_center() + egui::vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, tr!("Sleep een kader over blanke film (of klik erop): tussen twee foto's of langs de rand, waar geen beeld is.\nDaarna kies je of het zwart voor de hele film is of voor alleen dit negatief.", "Drag a box over clear film (or click it): between two pictures or along the edge, where there is no image.\nThen choose whether this black is for the whole film or for this negative only."), egui::FontId::proportional(14.0), ACCENT);
            let to_scan = |p: egui::Pos2| ((p.x - rect.min.x) / scale, (p.y - rect.min.y) / scale);
            if resp.drag_started() { self.pick_from = ui.input(|i| i.pointer.press_origin()); }
            if let (Some(a), Some(b)) = (self.pick_from, ui.input(|i| i.pointer.interact_pos())) {
                if resp.dragged() {
                    let r = egui::Rect::from_two_pos(a, b);
                    ui.painter().rect_filled(r, 0.0, egui::Color32::from_rgba_unmultiplied(255, 190, 60, 50));
                    ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Inside);
                }
            }
            if resp.drag_stopped() {
                if let (Some(a), Some(b)) = (self.pick_from.take(), ui.input(|i| i.pointer.interact_pos())) {
                    let (pa, pb) = (to_scan(a), to_scan(b));
                    // a drag too small to be a piece counts as a click
                    if a.distance(b) >= 6.0 { self.request_pick(pa.0, pa.1, pb.0, pb.1); } else { self.request_pick(pb.0 - 20.0, pb.1 - 20.0, pb.0 + 20.0, pb.1 + 20.0); }
                }
            } else if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() { let p = to_scan(pos); self.request_pick(p.0 - 20.0, p.1 - 20.0, p.0 + 20.0, p.1 + 20.0); }
            }
            return;
        }
        // why there is no frame of its own, over the scan; the area drawn then can be dragged into place
        if let Some(why) = &problem {
            let banner = egui::Rect::from_min_size(rect.left_bottom() + egui::vec2(10.0, -40.0), egui::vec2(rect.width() - 20.0, 30.0));
            ui.painter().rect_filled(banner, 4.0, egui::Color32::from_black_alpha(190));
            ui.painter().text(banner.left_center() + egui::vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, trf!("Geen kader gevonden ({why}). Sleep het zelf op zijn plaats.", "No frame found ({why}). Drag it into place yourself."), egui::FontId::proportional(13.0), egui::Color32::from_rgb(230, 140, 110));
        }
        // while the area is being found again only the scan shows
        let Some(crop) = area else { return };
        let (s, c) = crop.theta.sin_cos();
        let to_screen = |x: f32, y: f32| rect.min + egui::vec2(x * scale, y * scale);
        let corner = |u: f32, v: f32| to_screen(crop.cx + u * c - v * s, crop.cy + u * s + v * c);
        let (hw, hh) = (crop.cw / 2.0, crop.ch / 2.0);
        let pts = [corner(-hw, -hh), corner(hw, -hh), corner(hw, hh), corner(-hw, hh)];
        ui.painter().add(egui::Shape::closed_line(pts.to_vec(), egui::Stroke::new(2.0, ACCENT)));
        for (u, v) in [(-hw, -hh), (0.0, -hh), (hw, -hh), (hw, 0.0), (hw, hh), (0.0, hh), (-hw, hh), (-hw, 0.0)] {
            ui.painter().rect_filled(egui::Rect::from_center_size(corner(u, v), egui::vec2(8.0, 8.0)), 1.0, ACCENT);
        }
        // pointer in the area's own frame (rotated back), in scan pixels
        let local = |p: egui::Pos2| { let d = (p - rect.min) / scale - egui::vec2(crop.cx, crop.cy); (d.x * c + d.y * s, -d.x * s + d.y * c) };
        if resp.drag_started() {
            self.grip = ui.input(|i| i.pointer.press_origin()).and_then(|p| {
                let (u, v) = local(p);
                let tol = HANDLE_PX / scale;
                let (in_u, in_v) = (u.abs() <= hw + tol, v.abs() <= hh + tol);
                let (l, r, t, b) = (in_v && (u + hw).abs() < tol, in_v && (u - hw).abs() < tol, in_u && (v + hh).abs() < tol, in_u && (v - hh).abs() < tol);
                if l || r || t || b { Some(Grip::Edges { l, r, t, b }) } else if u.abs() < hw && v.abs() < hh { Some(Grip::Move) } else { None }
            });
        }
        if resp.dragged() {
            if let (Some(grip), Some(pos)) = (self.grip, ui.input(|i| i.pointer.interact_pos())) {
                let mut n = crop;
                match grip {
                    Grip::Move => { let d = resp.drag_delta() / scale; n.cx += d.x; n.cy += d.y; }
                    Grip::Edges { l, r, t, b } => {
                        let (u, v) = local(pos);
                        let (mut ul, mut ur, mut vt, mut vb) = (-hw, hw, -hh, hh);
                        if l { ul = u.min(ur - 40.0); }
                        if r { ur = u.max(ul + 40.0); }
                        if t { vt = v.min(vb - 40.0); }
                        if b { vb = v.max(vt + 40.0); }
                        let (su, sv2) = ((ul + ur) / 2.0, (vt + vb) / 2.0);
                        n.cw = ur - ul;
                        n.ch = vb - vt;
                        n.cx += su * c - sv2 * s;
                        n.cy += su * s + sv2 * c;
                    }
                }
                if let Some(st) = self.settings_of() { st.crop = Some(n); }
                self.touched();
            }
        }
        if resp.drag_stopped() { self.grip = None; }
        ui.painter().text(rect.left_top() + egui::vec2(10.0, 8.0), egui::Align2::LEFT_TOP,
            trf!("kader {:.0} x {:.0} px, kanteling {:.2}°  (sleep binnenin = verplaatsen, rand of hoek = grootte)", "frame {:.0} x {:.0} px, tilt {:.2}°  (drag inside = move, edge or corner = size)", crop.cw, crop.ch, crop.theta.to_degrees()),
            egui::FontId::proportional(13.0), egui::Color32::from_rgb(255, 220, 150));
    }
}

/// "lab_highlight_soft" -> "Lab highlight soft".
/// "lab_highlight_soft" → "Lab · Highlight Soft"
fn tone_title(name: &str) -> String {
    if name == "linear_gamma" { return "Linear + Gamma".into(); }
    let words: Vec<String> = name.split('_').map(pretty).collect();
    match words.split_first() { Some((f, rest)) if !rest.is_empty() => format!("{f} · {}", rest.join(" ")), _ => words.join(" ") }
}

/// A small graph of the tone curve: input along the bottom, output up the side, with the straight line for reference.
fn curve_plot(ui: &mut egui::Ui, pts: &[f32], hist: Option<&[u32]>, black_max: u8, white_min: u8) {
    if pts.len() < 2 { return; }
    let side = ui.available_width().min(260.0);
    let (whole, _) = ui.allocate_exact_size(egui::vec2(side, side + 14.0), egui::Sense::hover());
    let rect = egui::Rect::from_min_size(whole.min, egui::vec2(side, side));
    let p = ui.painter_at(whole);
    p.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    // how the light is spread over the picture, behind the curve: the bars rise with the square root of the number of pixels,
    // so a few big peaks do not flatten the rest. What the clipping indicator counts as black (up to the Papier level: zone 0, black
    // without detail) is blue, what it counts as white red. A bar that rises out of the plot ends in a white cap, and the shares
    // that are clipped are written in the corners.
    if let Some(h) = hist.filter(|h| h.len() == 256) {
        // the scale: the biggest bar among the tones that are not clipped
        let top = h[(black_max as usize + 1).min(254)..(white_min as usize).clamp(1, 255)].iter().copied().max().unwrap_or(1).max(1) as f32;
        let blue = egui::Color32::from_rgba_unmultiplied(80, 150, 255, 210);
        let red = egui::Color32::from_rgba_unmultiplied(255, 70, 70, 210);
        for (i, n) in h.iter().enumerate() {
            if *n == 0 { continue; }
            let raw = (*n as f32 / top).sqrt();
            let v = raw.min(1.0);
            let (x0, x1) = (rect.left() + i as f32 / 256.0 * rect.width(), rect.left() + (i + 1) as f32 / 256.0 * rect.width());
            let color = if i <= black_max as usize { blue } else if i >= white_min as usize { red } else { egui::Color32::from_white_alpha(70) };
            let y = rect.bottom() - v * rect.height() * 0.95;
            p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, y), egui::pos2(x1.max(x0 + 1.0), rect.bottom())), 0.0, color);
            if raw > 1.0 { p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, y - 3.0), egui::pos2(x1.max(x0 + 1.0), y)), 0.0, egui::Color32::WHITE); }
        }
        let total: u64 = h.iter().map(|n| *n as u64).sum();
        if total > 0 {
            let lo: u64 = h[..=black_max as usize].iter().map(|n| *n as u64).sum();
            let hi: u64 = h[white_min as usize..].iter().map(|n| *n as u64).sum();
            let pct = |n: u64| { let v = n as f32 / total as f32 * 100.0; if v > 0.0 && v < 0.05 { decimals("<0.1".to_string()) } else { decimals(format!("{v:.1}")) } };
            let font = egui::FontId::proportional(11.0);
            if lo > 0 { p.text(rect.left_top() + egui::vec2(5.0, 4.0), egui::Align2::LEFT_TOP, trf!("zwart {} %", "black {} %", pct(lo)), font.clone(), egui::Color32::from_rgb(120, 175, 255)); }
            if hi > 0 { p.text(rect.right_top() + egui::vec2(-5.0, 4.0), egui::Align2::RIGHT_TOP, trf!("wit {} %", "white {} %", pct(hi)), font, egui::Color32::from_rgb(255, 110, 110)); }
        }
    }
    p.rect_stroke(rect, 2.0, ui.visuals().widgets.noninteractive.bg_stroke, egui::StrokeKind::Inside);
    let at = |x: f32, y: f32| egui::pos2(rect.left() + x * rect.width(), rect.bottom() - y * rect.height());
    let faint = egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color.gamma_multiply(0.6));
    for q in [0.25, 0.5, 0.75] { p.line_segment([at(q, 0.0), at(q, 1.0)], faint); p.line_segment([at(0.0, q), at(1.0, q)], faint); }
    p.line_segment([at(0.0, 0.0), at(1.0, 1.0)], egui::Stroke::new(1.0, egui::Color32::GRAY));
    let n = pts.len() - 1;
    let line: Vec<egui::Pos2> = pts.iter().enumerate().map(|(i, y)| at(i as f32 / n as f32, y.clamp(0.0, 1.0))).collect();
    p.add(egui::Shape::line(line, egui::Stroke::new(2.0, ui.visuals().selection.bg_fill)));
    // under it the zones, over the same lightness axis
    for z in 0..ZONES {
        let (a, b) = (zone_lightness(z as f32 - 0.5), zone_lightness(z as f32 + 0.5));
        let c = ZONE_COLORS[z];
        p.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left() + a * rect.width(), rect.bottom() + 4.0), egui::pos2(rect.left() + b * rect.width(), rect.bottom() + 12.0)), 0.0, egui::Color32::from_rgb(c[0].max(25), c[1].max(25), c[2].max(25)));
    }
}

fn pretty(name: &str) -> String {
    let spaced = name.replace('_', " ");
    let mut c = spaced.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The overlay picture of the zones: colours over the photo, or the photo posterised to the grey of its zones. With a
/// zone given, only that zone stands out (the rest is dimmed, or grey).
fn zone_image(f: &ZoneField, mode: ZoneMode, only: Option<u8>) -> egui::ColorImage {
    let px: Vec<egui::Color32> = f.zone.iter().map(|&z| {
        let c = ZONE_COLORS[z as usize];
        match (mode, only) {
            (ZoneMode::Gray, None) => { let g = (zone_lightness(z as f32) * 255.0) as u8; egui::Color32::from_gray(g) }
            (ZoneMode::Gray, Some(h)) => if h == z { egui::Color32::from_rgb(c[0], c[1], c[2]) } else { let g = (zone_lightness(z as f32) * 255.0) as u8; egui::Color32::from_gray(g) },
            (_, None) => egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 150),
            (_, Some(h)) => if h == z { egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 215) } else { egui::Color32::from_rgba_unmultiplied(0, 0, 0, 120) },
        }
    }).collect();
    egui::ColorImage::new([f.w, f.h], px)
}

/// A numeral on the picture, with a dark halo so it reads on any colour.
fn zone_numeral(painter: &egui::Painter, at: egui::Pos2, text: &str, size: f32) {
    let font = egui::FontId::proportional(size);
    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        painter.text(at + egui::vec2(dx, dy), egui::Align2::CENTER_CENTER, text, font.clone(), egui::Color32::from_black_alpha(220));
    }
    painter.text(at, egui::Align2::CENTER_CENTER, text, font, egui::Color32::WHITE);
}

/// Eleven vertical sliders, one per zone: each moves its zone lighter (up) or darker (down) by up to one zone (about a stop,
/// so that tone ends up in the next zone).
/// How wide the scroll bar at the right edge of the window is, in points.
const SCROLL_BAR_WIDTH: f32 = 14.0;

/// The scroll area of what stands at the right edge of the window (the panels and the film page): a wide bar that is always
/// there (egui's own is thin and only shows under the pointer), at the very edge even when the content is narrow.
fn right_scroll(ui: &mut egui::Ui) -> egui::ScrollArea {
    ui.spacing_mut().scroll = egui::style::ScrollStyle { bar_width: SCROLL_BAR_WIDTH, ..egui::style::ScrollStyle::solid() };
    egui::ScrollArea::vertical().auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
}

/// The scroll area of the strip of pictures at the bottom: the wheel scrolls it sideways, without Shift (turned down it goes to the right,
/// to the later pictures, turned up to the left).
fn strip_scroll(ui: &mut egui::Ui) -> egui::ScrollArea {
    ui.style_mut().always_scroll_the_only_direction = true;
    egui::ScrollArea::horizontal()
}

/// The picture shows the zone of the slider the pointer is on (`focus`). True when something changed.
fn zone_sliders(ui: &mut egui::Ui, zones: &mut [f32; 11], focus: &mut Option<u8>) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = 260.0;
        for z in 0..ZONES {
            ui.vertical(|ui| {
                let c = ZONE_COLORS[z];
                let r = ui.add(egui::Slider::new(&mut zones[z], -1.0..=1.0).vertical().show_value(false).step_by(0.01));
                if r.dragged() { SLIDER_HELD.store(true, Ordering::Relaxed); }
                if r.changed() { changed = true; }
                if r.hovered() && ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)) && zones[z] != 0.0 { zones[z] = 0.0; changed = true; }
                if r.hovered() {
                    // the wheel moves it too, two hundredths of a zone a notch
                    let notches = ui.input(|i| i.smooth_scroll_delta.y) / 40.0;
                    if notches != 0.0 { zones[z] = (((zones[z] + notches * 0.02) * 100.0).round() / 100.0).clamp(-1.0, 1.0); changed = true; ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO); }
                }
                ui.label(egui::RichText::new(format!("{:+.2}", zones[z])).small());
                ui.label(egui::RichText::new(ZONE_ROMAN[z]).strong().color(egui::Color32::from_rgb(c[0].max(70), c[1].max(70), c[2].max(110))));
            });
        }
    });
    changed
}

/// A line of text with a small menu of earlier answers (and fixed suggestions): returns (changed, finished typing).
fn gear_field(ui: &mut egui::Ui, history: &GearHistory, label: &str, key: &str, value: &mut String, hint: &str, extra: &[&str]) -> (bool, bool) {
    let (mut changed, mut finished) = (false, false);
    ui.label(label);
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(ui.available_width() - 70.0));
        if r.changed() { changed = true; }
        if r.lost_focus() { finished = true; }
        let mut options: Vec<String> = extra.iter().map(|s| s.to_string()).collect();
        for v in history.get(key).into_iter().flatten() { if !options.contains(v) { options.push(v.clone()); } }
        ui.menu_button(tr!("Kies", "Choose"), |ui| {
            if options.is_empty() { ui.label(tr!("Nog niets eerder ingevuld.", "Nothing entered before.")); }
            for o in &options { if ui.button(o).clicked() { *value = o.clone(); changed = true; finished = true; ui.close(); } }
        });
    });
    (changed, finished)
}

/// A label and a large slider as wide as the panel (easy to grab), with its value box at the right. With the mouse on
/// it, the wheel changes the value: one notch is 1 % of the range, 0.2 % with Shift held.
/// A plain scan's small picture as a rough positive: grey, inverted, stretched between its 0.5 % and 99.5 % levels, and
/// mirrored when the settings mirror the negative.
fn rough_positive(rgb: &[u8], w: usize, h: usize, flip: bool) -> Vec<u8> {
    let grey: Vec<f32> = rgb.chunks_exact(3).map(|p| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32).collect();
    let mut sorted = grey.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let (lo, hi) = (sorted[sorted.len() / 200], sorted[sorted.len() - 1 - sorted.len() / 200]);
    let span = (hi - lo).max(1.0);
    let mut out = Vec::with_capacity(grey.len() * 3);
    for y in 0..h {
        for x in 0..w {
            let v = grey[y * w + if flip { w - 1 - x } else { x }];
            let g = ((1.0 - (v - lo) / span).clamp(0.0, 1.0) * 255.0) as u8;
            out.extend_from_slice(&[g, g, g]);
        }
    }
    out
}

/// The grade of the paper: a large slider over the filters 00 to 5. A right click sets it back to grade 2; with the mouse on it, a
/// notch of the wheel is half a grade.
fn grade_slider(ui: &mut egui::Ui, label: &str, grade: &mut f32) -> bool {
    let own = own_id(ui, label);
    ui.label(label);
    ui.scope_builder(own, |ui| {
        let width = (ui.available_width() - 90.0).max(160.0);
        let sp = ui.spacing_mut();
        sp.slider_width = width;
        sp.slider_rail_height = 10.0;
        sp.interact_size.y = 30.0;
        let last = GRADES.len() - 1;
        let before = grade_index(*grade);
        let mut at = before;
        let r = ui.add(egui::Slider::new(&mut at, 0..=last)
            .custom_formatter(move |v, _| GRADES[(v.round().max(0.0) as usize).min(last)].1.to_string())
            .custom_parser(|t| parse_grade(t).map(|g| grade_index(g) as f64)));
        if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.button_down(egui::PointerButton::Secondary)) { at = before; }
        if r.hovered() && ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)) { at = grade_index(DEFAULT_GRADE); }
        if r.hovered() {
            // egui hands a notch of the wheel over in parts, over a few frames: they are collected until they make one
            let id = r.id.with("wiel");
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let turned = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0) + scroll / 40.0;
                let whole = (turned + 0.05 * turned.signum()).trunc();
                ui.data_mut(|d| d.insert_temp(id, turned - whole));
                at = (at as f32 + whole).clamp(0.0, last as f32) as usize;
                // the wheel belongs to the slider now: the panel must not scroll as well
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
        }
        if at != before { *grade = GRADES[at].0; }
        at != before
    }).inner
}

/// An id of its own for the slider with this label, whatever stands above it: egui otherwise numbers widgets in the order they
/// come, and a drag then stops, or moves on to another slider, when a line appears above it while the pointer is down.
fn own_id(ui: &egui::Ui, label: &str) -> egui::UiBuilder { egui::UiBuilder::new().scope_id(ui.scope_id().with(("schuif", label))) }

/// The colour of a hue (degrees) at full saturation, as the wheel and the tracks of its sliders show it.
fn hue_colour(deg: f32) -> egui::Color32 {
    let part = |n: f32| { let k = (n + deg / 60.0) % 6.0; (255.0 * (1.0 - k.min(4.0 - k).clamp(0.0, 1.0))).round() as u8 };
    egui::Color32::from_rgb(part(5.0), part(3.0), part(1.0))
}

/// A slider on a track that shows what it does, running through `track` from one end to the other. A double or a right click sets it
/// back to 0; the mouse wheel changes it, Shift for finer steps.
fn colour_slider(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, track: &[egui::Color32]) -> bool {
    let own = own_id(ui, label);
    ui.scope_builder(own, |ui| {
        let (low, high) = (*range.start(), *range.end());
        let before = *v;
        let width = (ui.available_width() - 14.0).max(160.0);
        ui.allocate_ui_with_layout(egui::vec2(width, 22.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::DragValue::new(v).range(low..=high).fixed_decimals(0));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.label(label));
        });
        let (area, r) = ui.allocate_exact_size(egui::vec2(width, 26.0), egui::Sense::click_and_drag());
        let rail = egui::Rect::from_center_size(area.center(), egui::vec2(width - 22.0, 8.0));
        if r.double_clicked() || r.secondary_clicked() {
            *v = 0.0;
        } else if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
            if let Some(at) = r.interact_pointer_pos() { *v = (low + ((at.x - rail.min.x) / rail.width()).clamp(0.0, 1.0) * (high - low)).round(); }
        }
        if r.hovered() {
            let notches = ui.input(|i| i.smooth_scroll_delta.y) / 40.0;
            if notches != 0.0 {
                let step = (high - low) * if ui.input(|i| i.modifiers.shift) { 0.002 } else { 0.01 };
                *v = (((*v + notches * step) * 1000.0).round() / 1000.0).clamp(low, high);
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
        }
        let painter = ui.painter();
        let mut mesh = egui::Mesh::default();
        let last = track.len() - 1;
        for (i, colour) in track.iter().enumerate() {
            let x = rail.min.x + rail.width() * i as f32 / last as f32;
            mesh.colored_vertex(egui::pos2(x, rail.min.y), *colour);
            mesh.colored_vertex(egui::pos2(x, rail.max.y), *colour);
            if i > 0 { let k = 2 * i as u32; mesh.add_triangle(k - 2, k - 1, k); mesh.add_triangle(k - 1, k, k + 1); }
        }
        painter.circle_filled(rail.left_center(), 4.0, track[0]);
        painter.circle_filled(rail.right_center(), 4.0, track[last]);
        painter.add(egui::Shape::mesh(mesh));
        let knob = egui::pos2(rail.min.x + rail.width() * ((*v - low) / (high - low)).clamp(0.0, 1.0), rail.center().y);
        painter.circle(knob, 10.0, egui::Color32::WHITE, egui::Stroke::new(1.0, egui::Color32::from_black_alpha(150)));
        ui.add_space(4.0);
        *v != before
    }).inner
}

/// The colour filter on a colour wheel: the direction is the colour of the filter (red to the right, green at the top, blue below), the
/// distance from the middle how strong it is. A double click or a right click takes the filter off.
fn filter_wheel(ui: &mut egui::Ui, hue: &mut f32, strength: &mut f32, light: &mut f32) -> bool {
    let size = (ui.available_width() - 40.0).clamp(140.0, 230.0);
    let (area, resp) = ui.vertical_centered(|ui| ui.allocate_exact_size(egui::Vec2::splat(size + 24.0), egui::Sense::click_and_drag())).inner;
    let (middle, radius) = (area.center(), size / 2.0);
    let before = (*hue, *strength, *light);
    let (at, from, held) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.press_origin(), i.pointer.primary_down()));
    if resp.double_clicked() || resp.secondary_clicked() {
        (*strength, *light) = (0.0, 0.0);
    } else if resp.is_pointer_button_down_on() && held {
        if let (Some(at), Some(_)) = (at, from.filter(|p| p.distance(middle) <= radius + 12.0)) {
            (*hue, *strength) = wheel_at(at - middle, radius, *hue);
        }
    }
    let painter = ui.painter();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(middle, egui::Color32::from_gray(225));
    const STEPS: u32 = 120;
    for i in 0..=STEPS {
        let deg = i as f32 * 360.0 / STEPS as f32;
        let (sin, cos) = deg.to_radians().sin_cos();
        mesh.colored_vertex(middle + radius * egui::vec2(cos, -sin), hue_colour(deg));
        if i > 0 { mesh.add_triangle(0, i, i + 1); }
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.circle_stroke(middle, radius, egui::Stroke::new(1.0, egui::Color32::from_gray(60)));
    let (sin, cos) = hue.to_radians().sin_cos();
    let knob = middle + radius * (strength.clamp(0.0, 100.0) / 100.0) * egui::vec2(cos, -sin);
    painter.circle_stroke(knob, 10.0, egui::Stroke::new(1.0, egui::Color32::from_black_alpha(150)));
    painter.circle_stroke(knob, 8.5, egui::Stroke::new(2.0, egui::Color32::WHITE));
    if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair); }
    (*hue, *strength, *light) != before
}

/// A slider with a label that sets back to 0 (or the nearest end of its range) on a right click.
fn slider(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>) -> bool { slider_d(ui, label, v, range, 0.0) }

/// The hue and strength of the place `d` on the wheel (from its middle, y downwards). In the middle there is no filter and the hue stays.
fn wheel_at(d: egui::Vec2, radius: f32, hue: f32) -> (f32, f32) {
    let r = d.length();
    if r < 6.0 { return (hue, 0.0); }
    ((-d.y).atan2(d.x).to_degrees().round().rem_euclid(360.0), ((r / radius).min(1.0) * 100.0).round())
}

/// [`slider`] that a right click sets back to `default`; the mouse wheel changes it, Shift for finer steps.
fn slider_d(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, default: f32) -> bool {
    let own = own_id(ui, label);
    ui.label(label);
    ui.scope_builder(own, |ui| {
        let width = (ui.available_width() - 90.0).max(160.0);
        let sp = ui.spacing_mut();
        sp.slider_width = width;
        sp.slider_rail_height = 10.0;
        sp.interact_size.y = 30.0;
        let before = *v;
        // a saved value beyond the slider's range stays as it is until the slider is moved: showing it must not change it
        let r = ui.add(egui::Slider::new(v, range.clone()).clamping(egui::SliderClamping::Edits).fixed_decimals(2));
        if r.dragged() { if FINE_SECTION.load(Ordering::Relaxed) { FINE_HELD.store(true, Ordering::Relaxed); } else { SLIDER_HELD.store(true, Ordering::Relaxed); } }
        let mut changed = r.changed();
        // a slider only senses dragging, so a right click is read from the pointer; the right button does not move the slider
        if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.button_down(egui::PointerButton::Secondary)) { *v = before; changed = false; }
        if r.hovered() && ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)) {
            let back = default.clamp(*range.start(), *range.end());
            if *v != back { *v = back; changed = true; }
        }
        if r.hovered() {
            // egui hands the wheel over as smoothed points over a few frames; about 40 points are one notch
            let notches = ui.input(|i| i.smooth_scroll_delta.y) / 40.0;
            if notches != 0.0 {
                let fine = ui.input(|i| i.modifiers.shift);
                let step = (range.end() - range.start()) * if fine { 0.002 } else { 0.01 };
                *v = (((*v + notches * step) * 1000.0).round() / 1000.0).clamp(*range.start(), *range.end());
                changed = true;
                // the wheel belongs to the slider now: the panel must not scroll as well
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
        }
        changed
    }).inner
}

impl eframe::App for App {
    /// Test aid: events for the next frame (see NEGCONVERT_REALCLICKS).
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(events) = self.injected.pop_front() { raw.events.extend(events); }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.pump(&ctx);
        // the log notes when the spots of the negative on screen change in number, whatever the reason
        if let Some(p) = self.current().cloned() {
            let n = self.settings.get(&p).map(|s| s.spots.len()).unwrap_or(0);
            match &self.log_spots {
                Some((lp, ln)) if *lp == p && *ln != n => dlog(&format!("plekjes van {}: {} -> {}", p.file_name().and_then(|f| f.to_str()).unwrap_or("?"), ln, n)),
                None => dlog(&format!("negatief {} gekozen met {} plekjes", p.file_name().and_then(|f| f.to_str()).unwrap_or("?"), n)),
                Some((lp, _)) if *lp != p => dlog(&format!("negatief {} gekozen met {} plekjes", p.file_name().and_then(|f| f.to_str()).unwrap_or("?"), n)),
                _ => {}
            }
            // another negative: the piece of the old one and the place asked for in it do not apply
            if self.log_spots.as_ref().is_some_and(|(lp, _)| *lp != p) { self.loupe_tex = None; self.loupe_at = None; }
            self.log_spots = Some((p, n));
        }
        // M shows or hides the selections on the picture (burn and dodge)
        if self.tab == Tab::BurnDodge && !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::M)) { self.show_selection = !self.show_selection; }
        // J switches both clipping indicators on, or off when both are on (as in Lightroom)
        if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::J)) { let on = !(self.clip_hi && self.clip_lo); self.clip_hi = on; self.clip_lo = on; }
        // (the whole scan is for the frame, and for picking the film base on the conversion tab)
        if matches!(self.tab, Tab::Light | Tab::Retouch | Tab::BurnDodge | Tab::Copy | Tab::Export) && self.view == View::Scan { self.set_view(View::Result); }
        self.frames += 1;
        // test aid: NEGCONVERT_SKY=<stops> selects the sky of the first negative (as the button does) and gives it that light (default 0)
        if std::env::var("NEGCONVERT_SKY").is_ok() && self.tab == Tab::BurnDodge && self.sim_n == 0 && !self.busy && self.preview.is_some() && self.frames > 30 {
            self.sim_n = 1;
            self.request_sky();
        }
        if let Ok(ev) = std::env::var("NEGCONVERT_SKY").map(|v| v.parse::<f32>().unwrap_or(0.0)) {
            if ev != 0.0 && self.sim_n == 1 && !self.busy {
                let mut hit = false;
                if let Some(st) = self.settings_of() { for r in st.dodge.iter_mut().filter(|r| (r.name == "Lucht" || r.name == "Sky") && r.ev == 0.0) { r.ev = ev; hit = true; } }
                if hit { self.sim_n = 2; self.request_preview(); }
            }
        }
        // test aid: NEGCONVERT_DRAW=1 draws a loop with a tail on the first negative (as a pointer would), for a screenshot
        if std::env::var("NEGCONVERT_DRAW").is_ok() && self.tab == Tab::BurnDodge && self.sim_n == 0 && !self.busy && self.preview.is_some() && self.frames > 30 {
            if let Some(info) = self.result_info {
                let (cw, ch) = (info.cw as f32, info.ch as f32);
                let (cx, cy, r) = (cw * 0.5, ch * 0.55, cw.min(ch) * 0.28);
                let mut pts: Vec<[f32; 2]> = (0..=40).map(|i| [cx - r * 1.6 + i as f32 * (r * 0.025), cy + r * 0.8]).collect();
                pts.extend((0..=360).map(|i| { let a = std::f32::consts::FRAC_PI_2 + i as f32 / 360.0 * std::f32::consts::TAU * 1.05; [cx + r * 1.2 * a.cos() + 8.0 * (i as f32 * 0.7).sin(), cy + r * a.sin()] }));
                let stroke: Vec<[f32; 2]> = pts.iter().map(|p| info.geom.map(|g| cutout_to_scan(&g, p[0], p[1])).map(|(x, y)| [x, y]).unwrap_or(*p)).collect();
                let hole: Vec<[f32; 2]> = (0..=120).map(|i| { let a = i as f32 / 120.0 * std::f32::consts::TAU; let p = [cx + r * 0.35 * a.cos(), cy + r * 0.35 * a.sin()]; info.geom.map(|g| cutout_to_scan(&g, p[0], p[1])).map(|(x, y)| [x, y]).unwrap_or(p) }).collect();
                if let Some(st) = self.settings_of() {
                    let mut reg = Region { ev: -1.0, contrast: 20.0, ..Region::default() };
                    // NEGCONVERT_DRAW=zones: no light or contrast, but zones III..VI one zone darker inside the loop
                    if std::env::var("NEGCONVERT_DRAW").is_ok_and(|v| v == "zones") { reg.ev = 0.0; reg.contrast = 0.0; for z in 3..=6 { reg.zones[z] = -1.0; } }
                    // NEGCONVERT_DRAW=grade: no light or contrast, but the loop printed on grade 5
                    if std::env::var("NEGCONVERT_DRAW").is_ok_and(|v| v == "grade") { reg.ev = 0.0; reg.contrast = 0.0; reg.grade = Some(5.0); }
                    reg.add_stroke(stroke, false);
                    reg.add_stroke(hole, true);
                    st.dodge = vec![reg];
                }
                self.sim_n = 1;
                self.request_preview();
            }
        }
        // test aid: NEGCONVERT_REALCLICKS=N presses the mouse N times on the first N proposed spots, through egui's own event path
        // (a click on the screen, mapped back to the scan), then zooms in on the first one. NEGCONVERT_REALCLICKS_NOCLICK=1 only zooms.
        if let Some(n) = std::env::var("NEGCONVERT_REALCLICKS").ok().and_then(|v| v.parse::<usize>().ok()) {
            if self.preview.is_some() && !self.busy && self.frames > 30 && self.injected.is_empty() {
                match self.rc_phase {
                    0 => { self.dust_mode = true; self.request_suggestions(70.0); self.rc_phase = 1; }
                    1 if !self.suggestions.is_empty() => {
                        if let (Some((rect, uv, ts)), Some(info)) = (self.canvas_geo, self.result_info) {
                            let at = |sp: &Spot| {
                                let (cx, cy) = info.geom.map(|g| scan_to_cutout(&g, sp.x, sp.y)).unwrap_or((sp.x, sp.y));
                                let (px, py) = cutout_to_preview(cx, cy, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
                                egui::pos2(rect.min.x + (px / ts.x - uv.min.x) / uv.width() * rect.width(), rect.min.y + (py / ts.y - uv.min.y) / uv.height() * rect.height())
                            };
                            self.rc_targets = self.suggestions.iter().take(n.max(1)).map(at).collect();
                            if let Some(sp) = self.suggestions.first() {
                                let (cx, cy) = info.geom.map(|g| scan_to_cutout(&g, sp.x, sp.y)).unwrap_or((sp.x, sp.y));
                                let (px, py) = cutout_to_preview(cx, cy, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
                                self.rc_pan = Some(egui::vec2(px / info.w as f32, py / info.h as f32));
                            }
                            eprintln!("[echt] doelen op het scherm: {:?}", self.rc_targets);
                            self.suggestions.clear();
                            self.rc_phase = 2;
                        }
                    }
                    // NEGCONVERT_REALCLICKS_ZOOM=1: like a person: point at the first spot, scroll to zoom in, click, scroll back out
                    2 if std::env::var("NEGCONVERT_REALCLICKS_ZOOM").is_ok() && self.rc_idx == 0 && !self.rc_targets.is_empty() => {
                        let p = self.rc_targets[0];
                        let mods = if std::env::var("NEGCONVERT_REALCLICKS_CTRL").is_ok() { egui::Modifiers::CTRL } else { egui::Modifiers::NONE };
                        let wheel = |d: f32| egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, d), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: mods };
                        self.injected.push_back(vec![egui::Event::PointerMoved(p)]);
                        self.injected.push_back(vec![egui::Event::PointerMoved(p)]);
                        for _ in 0..10 { self.injected.push_back(vec![wheel(60.0)]); }
                        for _ in 0..8 { self.injected.push_back(vec![]); }
                        self.injected.push_back(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: mods }]);
                        self.injected.push_back(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: mods }]);
                        for _ in 0..25 { self.injected.push_back(vec![]); }
                        if std::env::var("NEGCONVERT_REALCLICKS_CTRL").is_err() { for _ in 0..12 { self.injected.push_back(vec![wheel(-60.0)]); } }
                        self.rc_idx = 1;
                        self.rc_at = Some(std::time::Instant::now());
                        eprintln!("[echt] inzoomen, klikken en uitzoomen op {:?}", p);
                    }
                    2 => {
                        let clicking = std::env::var("NEGCONVERT_REALCLICKS_NOCLICK").is_err();
                        if clicking && self.rc_idx < n.min(self.rc_targets.len()) && self.rc_at.is_none_or(|t| t.elapsed().as_secs_f32() > 1.2) {
                            let p = self.rc_targets[self.rc_idx];
                            let mods = egui::Modifiers::NONE;
                            self.injected.push_back(vec![egui::Event::PointerMoved(p)]);
                            self.injected.push_back(vec![egui::Event::PointerMoved(p)]);
                            self.injected.push_back(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: mods }]);
                            self.injected.push_back(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: mods }]);
                            self.rc_idx += 1;
                            self.rc_at = Some(std::time::Instant::now());
                            eprintln!("[echt] klik {} op {:?}", self.rc_idx, p);
                        } else if (!clicking || self.rc_idx >= n.min(self.rc_targets.len())) && self.rc_at.is_none_or(|t| t.elapsed().as_secs_f32() > 4.0) {
                            self.rc_phase = 3;
                            // zoom in on the first spot, whatever the result
                            if std::env::var("NEGCONVERT_REALCLICKS_ZOOM").is_err() { if let Some(pan) = self.rc_pan { self.zoom = 6.0; self.pan = pan; } }
                            eprintln!("[echt] klaar; plekjes in de instellingen: {}", self.settings_of().map(|s| s.spots.len()).unwrap_or(0));
                        }
                    }
                    _ => {}
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        // test aid: NEGCONVERT_REALDRAG=1 draws a line with the mouse (press, move, let go) across the picture, through egui's own event path
        if std::env::var("NEGCONVERT_REALDRAG").is_ok() {
            if self.preview.is_some() && !self.busy && self.frames > 30 && self.injected.is_empty() {
                match self.rc_phase {
                    0 => if let Some((rect, _, _)) = self.canvas_geo {
                        self.dust_mode = true;
                        let (a, b) = (egui::pos2(rect.center().x - rect.width() * 0.3, rect.center().y), egui::pos2(rect.center().x + rect.width() * 0.3, rect.center().y - rect.height() * 0.1));
                        self.injected.push_back(vec![egui::Event::PointerMoved(a)]);
                        self.injected.push_back(vec![egui::Event::PointerMoved(a)]);
                        self.injected.push_back(vec![egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }]);
                        for k in 1..=40 { let t = k as f32 / 40.0; self.injected.push_back(vec![egui::Event::PointerMoved(a + (b - a) * t)]); }
                        self.injected.push_back(vec![egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }]);
                        self.rc_phase = 1;
                        self.rc_at = Some(std::time::Instant::now());
                        eprintln!("[echt] lijn van {a:?} naar {b:?}");
                    },
                    1 if self.rc_at.is_some_and(|t| t.elapsed().as_secs_f32() > 5.0) => {
                        self.rc_phase = 3;
                        eprintln!("[echt] lijn klaar; plekjes in de instellingen: {}", self.settings_of().map(|s| s.spots.len()).unwrap_or(0));
                    }
                    _ => {}
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        // test aid: NEGCONVERT_LOUPEDRAG=1 turns the loupe on, clicks the picture, drags the frame and drags the panel, with the mouse (press, move,
        // let go) through egui's own event path, and logs where the loupe ends up each time
        if std::env::var("NEGCONVERT_LOUPEDRAG").is_ok() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
            let moves = |a: egui::Pos2, b: egui::Pos2| -> Vec<Vec<egui::Event>> {
                let mut v = vec![vec![egui::Event::PointerMoved(a)], vec![egui::Event::PointerMoved(a)], vec![egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }]];
                for k in 1..=8 { v.push(vec![egui::Event::PointerMoved(a + (b - a) * (k as f32 / 8.0))]); }
                v.push(vec![egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }]);
                v.push(vec![]);
                v
            };
            if self.preview.is_some() && !self.busy && self.frames > 30 && self.injected.is_empty() {
                let here = |s: &Self| s.loupe_at.map(|(x, y)| format!("({x:.0}, {y:.0})")).unwrap_or("-".into());
                match (self.simdrag_n, self.canvas_geo, self.result_info) {
                    (0, _, Some(_)) => { self.tab = Tab::Light; self.loupe_on = true; self.request_loupe_only(); self.simdrag_n = 1; }
                    (1, Some((rect, uv, ts)), Some(info)) if self.loupe_tex.is_some() => {
                        // a click on the picture
                        let p = rect.center() + egui::vec2(rect.width() * 0.2, rect.height() * 0.1);
                        let (px, py) = ((uv.min.x + (p.x - rect.min.x) / rect.width() * uv.width()) * ts.x, (uv.min.y + (p.y - rect.min.y) / rect.height() * uv.height()) * ts.y);
                        eprintln!("[loupe] voor de klik: {}; klik op {p:?} in {rect:?}, verwacht {:?}", here(self), preview_to_cutout(px, py, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip));
                        self.injected.extend(moves(p, p));
                        self.simdrag_n = 2;
                    }
                    (2, Some((rect, uv, ts)), Some(info)) => {
                        eprintln!("[loupe] na de klik: {} (rechthoek nu {rect:?})", here(self));
                        // the frame is dragged from its middle to another place
                        let (wcw, wch) = (LOUPE_SIZE.0 as f32, LOUPE_SIZE.1 as f32);
                        let at = self.loupe_at.unwrap_or_default();
                        let (px, py) = cutout_to_preview(at.0, at.1, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
                        let _ = (wcw, wch);
                        let a = egui::pos2(rect.min.x + (px / ts.x - uv.min.x) / uv.width() * rect.width(), rect.min.y + (py / ts.y - uv.min.y) / uv.height() * rect.height());
                        let b = a + egui::vec2(-rect.width() * 0.25, rect.height() * 0.15);
                        let (qx, qy) = ((uv.min.x + (b.x - rect.min.x) / rect.width() * uv.width()) * ts.x, (uv.min.y + (b.y - rect.min.y) / rect.height() * uv.height()) * ts.y);
                        eprintln!("[loupe] kader slepen van {a:?} naar {b:?} (rechthoek {rect:?}), verwacht {:?}", preview_to_cutout(qx, qy, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip));
                        self.injected.extend(moves(a, b));
                        self.simdrag_n = 4;
                        self.rc_at = Some(std::time::Instant::now());
                    }
                    (4, Some((rect, uv, ts)), Some(info)) if self.rc_at.is_some_and(|t| t.elapsed().as_secs_f32() > 3.0) => {
                        let _ = (uv, ts, info);
                        eprintln!("[loupe] na het slepen van het kader: {} (rechthoek nu {rect:?})", here(self));
                        // the panel is dragged up and to the left
                        if let Some(panel) = self.loupe_panel_at {
                            let a = panel.center();
                            let b = a + egui::vec2(-panel.width() * 0.4, -rect.height() * 0.3);
                            eprintln!("[loupe] venster slepen van {a:?} naar {b:?}; was {:?}", self.loupe_panel);
                            self.injected.extend(moves(a, b));
                        }
                        self.simdrag_n = 5;
                        self.rc_at = Some(std::time::Instant::now());
                    }
                    (5, _, _) if self.rc_at.is_some_and(|t| t.elapsed().as_secs_f32() > 3.0) => {
                        eprintln!("[loupe] na het slepen van het venster: {:?} (rechthoek {:?})", self.loupe_panel, self.loupe_panel_at);
                        self.simdrag_n = 6; self.rc_phase = 3;
                    }
                    _ => {}
                }
            }
        }
        // test aid: NEGCONVERT_BRUSHDRAG=add|remove (with the burn tab) paints one stroke with the brush on the selection, with the mouse
        // (press, move, let go), across the middle of the picture; NEGCONVERT_BRUSHSIZE sets the tip (scan pixels), NEGCONVERT_BRUSHOPACITY
        // and NEGCONVERT_BRUSHHARDNESS (per cent) the opacity and hardness, NEGCONVERT_BRUSHPASSES how many strokes go over the same line,
        // NEGCONVERT_BRUSHSCRUB=n goes back and forth n times in each stroke without letting go, NEGCONVERT_BRUSHHOLD keeps the last stroke going (the button is not let go), to see the stroke as it is made
        if let Ok(mode) = std::env::var("NEGCONVERT_BRUSHDRAG") {
            if self.tab == Tab::BurnDodge && self.preview.is_some() && !self.busy && self.frames > 30 && self.injected.is_empty() {
                match self.rc_phase {
                    0 => if let Some((rect, _, _)) = self.canvas_geo {
                        self.dodge_paint = true;
                        self.dodge_cut = mode == "remove";
                        self.dodge_radius = std::env::var("NEGCONVERT_BRUSHSIZE").ok().and_then(|v| v.parse().ok()).unwrap_or(150.0);
                        self.dodge_opacity = std::env::var("NEGCONVERT_BRUSHOPACITY").ok().and_then(|v| v.parse().ok()).unwrap_or(100.0);
                        self.dodge_hardness = std::env::var("NEGCONVERT_BRUSHHARDNESS").ok().and_then(|v| v.parse().ok()).unwrap_or(50.0);
                        let passes: usize = std::env::var("NEGCONVERT_BRUSHPASSES").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
                        let (a, b) = (egui::pos2(rect.center().x - rect.width() * 0.3, rect.min.y + rect.height() * 0.25), egui::pos2(rect.center().x + rect.width() * 0.3, rect.min.y + rect.height() * 0.2));
                        for _ in 0..passes {
                            self.injected.push_back(vec![egui::Event::PointerMoved(a)]);
                            self.injected.push_back(vec![egui::Event::PointerMoved(a)]);
                            self.injected.push_back(vec![egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }]);
                            let legs: usize = std::env::var("NEGCONVERT_BRUSHSCRUB").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
                            let mut end = a;
                            for leg in 0..legs {
                                let (from, to) = if leg % 2 == 0 { (a, b) } else { (b, a) };
                                for k in 1..=40 { let t = k as f32 / 40.0; self.injected.push_back(vec![egui::Event::PointerMoved(from + (to - from) * t)]); }
                                end = to;
                            }
                            if std::env::var("NEGCONVERT_BRUSHHOLD").is_err() { self.injected.push_back(vec![egui::Event::PointerButton { pos: end, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }]); }
                        }
                        self.rc_phase = 1;
                        self.rc_at = Some(std::time::Instant::now());
                        eprintln!("[echt] kwast {mode} van {a:?} naar {b:?}");
                    },
                    1 if self.rc_at.is_some_and(|t| t.elapsed().as_secs_f32() > 4.0) => {
                        self.rc_phase = 3;
                        let n = self.settings_of().map(|s| s.dodge.iter().map(|r| r.paint.len()).sum::<usize>()).unwrap_or(0);
                        eprintln!("[echt] kwast klaar; streken in de instellingen: {n}");
                    }
                    _ => {}
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        // test aid: NEGCONVERT_HEAL="x,y,r,heal|clone|remove" adds one such spot (scan pixels), as a click would (the source is
        // found for it), and zooms in on it
        if let Ok(v) = std::env::var("NEGCONVERT_HEAL") {
            if !self.busy && self.preview.is_some() && self.frames > 30 && self.sim_n == 0 {
                let n: Vec<&str> = v.split(',').collect();
                let num = |i: usize| n.get(i).and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
                self.brush = match n.get(3).copied() { Some("heal") => negconvert::Mode::Heal, Some("clone") => negconvert::Mode::Clone, _ => negconvert::Mode::Remove };
                let sp = self.new_spot(num(0), num(1), num(2));
                eprintln!("[gui] spot {:?}", sp);
                if let Some(st) = self.settings_of() { st.spots.push(sp); }
                self.sel_spot = Some(0);
                self.sim_n = 1;
                if let Some((px, py)) = self.preview_of_scan(num(0), num(1)) {
                    if let Some(info) = self.result_info { self.zoom = 6.0; self.pan = egui::vec2(px / info.w as f32, py / info.h as f32); }
                }
                self.request_preview();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // test aid: NEGCONVERT_MEASUREFILM=1 measures the whole film once the first picture is there
        if std::env::var("NEGCONVERT_MEASUREFILM").is_ok() {
            if !self.busy && self.preview.is_some() && self.frames > 30 && self.sim_n == 0 { self.sim_n = 1; self.start_film_measure(&ctx); }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // test aid: NEGCONVERT_REDOFRAME=1 presses the 'kader opnieuw automatisch bepalen' button once the first picture is there
        if std::env::var("NEGCONVERT_REDOFRAME").is_ok() {
            if !self.busy && self.preview.is_some() && self.frames > 30 && self.sim_n == 0 { self.sim_n = 1; if self.redo_frame() { self.request_preview(); } }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // test aid: NEGCONVERT_PICKBASE=x,y picks the film base at that place of the scan, as a click in the scan view would
        if let Ok(v) = std::env::var("NEGCONVERT_PICKBASE") {
            if !self.busy && self.preview.is_some() && self.frames > 30 && self.sim_n == 0 {
                let n: Vec<f32> = v.split(',').filter_map(|t| t.parse().ok()).collect();
                if let [x, y] = n[..] { self.sim_n = 1; self.request_pick(x - 20.0, y - 20.0, x + 20.0, y + 20.0); }
                else if let [xa, ya, xb, yb] = n[..] { self.sim_n = 1; self.request_pick(xa, ya, xb, yb); }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // test aid: NEGCONVERT_ASK=film|een opens the question what to write, for a screenshot
        if let Ok(v) = std::env::var("NEGCONVERT_ASK") { if self.frames == 2 { self.export_dialog = Some(v == "een"); } }
        // test aid: NEGCONVERT_PLAY="wis:0.5,terug:0.2,wis:3" presses the wipe and restore buttons for the spots one after the
        // other, waiting the given seconds after each press; it logs what comes out and quits (unless NEGCONVERT_SHOT is set)
        if let Ok(plan) = std::env::var("NEGCONVERT_PLAY") {
            let steps: Vec<(&str, f32)> = plan.split(',').filter_map(|p| { let (a, w) = p.split_once(':')?; Some((a, w.parse().ok()?)) }).collect();
            if self.preview.is_some() && self.frames > 30 && (self.play_idx > 0 || !self.busy) {
                if self.play_idx < steps.len() {
                    let wait = if self.play_idx == 0 { 0.0 } else { steps[self.play_idx - 1].1 };
                    if self.play_at.is_none_or(|t| t.elapsed().as_secs_f32() >= wait) {
                        let (action, _) = steps[self.play_idx];
                        let changed = match action { "wis" => self.wipe_spots(), "terug" => self.restore_spots(), _ => false };
                        if changed { self.touched(); self.request_preview(); }
                        eprintln!("[gui] speelstap {} {action}", self.play_idx + 1);
                        self.play_idx += 1;
                        self.play_at = Some(std::time::Instant::now());
                    }
                } else if !self.busy && self.play_at.is_some_and(|t| t.elapsed().as_secs_f32() >= steps.last().map(|s| s.1).unwrap_or(0.0) + 1.0) {
                    let n = self.settings_of().map(|s| s.spots.len()).unwrap_or(0);
                    eprintln!("[gui] speelplan klaar: {n} plekjes, voorbeeld: {}", self.preview_note);
                    if std::env::var("NEGCONVERT_SHOT").is_err() { std::process::exit(0); }
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        // test aid: NEGCONVERT_CLICKS=N takes the first proposed spot every 1.2 s, N times, as a click would
        if let Ok(n) = std::env::var("NEGCONVERT_CLICKS") {
            let n: u32 = n.parse().unwrap_or(5);
            if (!self.busy || self.sim_n > 0) && self.preview.is_some() && self.frames > 30 && self.sim_n <= n {
                if self.sim_n == 0 && self.suggestions.is_empty() && self.sim_at.is_none() { self.dust_mode = true; self.request_suggestions(70.0); self.sim_at = Some(std::time::Instant::now()); }
                else if !self.suggestions.is_empty() && self.sim_at.is_some_and(|t| t.elapsed().as_secs_f32() > std::env::var("NEGCONVERT_GAP").ok().and_then(|v| v.parse().ok()).unwrap_or(1.2)) && self.sim_n < n {
                    let sp = self.suggestions.remove(0);
                    if let Some(st) = self.settings_of() { st.spots.push(sp); }
                    self.sim_n += 1;
                    eprintln!("[gui] klik {}", self.sim_n);
                    self.request_preview();
                    self.sim_at = Some(std::time::Instant::now());
                } else if self.sim_n >= n && self.sim_at.is_some_and(|t| t.elapsed().as_secs_f32() > 4.0) {
                    if std::env::var("NEGCONVERT_SHOT").is_err() { std::process::exit(0); }
                    // zoom in on the first picked spot for the screenshot
                    if self.zoom <= 1.01 {
                        let first = self.settings_of().and_then(|s| s.spots.first().copied());
                        if let (Some(info), Some(sp)) = (self.result_info, first) {
                            let (cx, cy) = info.geom.map(|g| scan_to_cutout(&g, sp.x, sp.y)).unwrap_or((sp.x, sp.y));
                            let (px, py) = cutout_to_preview(cx, cy, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
                            self.zoom = 6.0;
                            self.pan = egui::vec2(px / info.w as f32, py / info.h as f32);
                        }
                    }
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // test aid: NEGCONVERT_SHOT_BUSY=/pad/naar/beeld.ppm writes a screenshot while the first preview is still being made
        if let Ok(path) = std::env::var("NEGCONVERT_SHOT_BUSY") {
            // with NEGCONVERT_SHOT_BUSY_DRAFT=1 the shot waits for the first (quick) picture instead
            let first_look = std::env::var("NEGCONVERT_SHOT_BUSY_DRAFT").is_ok();
            if self.busy && self.preview.is_some() == first_look && self.placeholder.is_some() && self.frames > 12 && !self.shot_asked {
                self.shot_asked = true;
                let c = ctx.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let mut out = format!("P6\n{} {}\n255\n", img.width(), img.height()).into_bytes();
                    for p in &img.pixels { out.extend_from_slice(&[p.r(), p.g(), p.b()]); }
                    let _ = std::fs::write(&path, out);
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                    c.request_repaint();
                })));
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        // test aid: NEGCONVERT_SHOT=/pad/naar/beeld.ppm writes a screenshot of the window once everything is loaded
        if let Ok(path) = std::env::var("NEGCONVERT_SHOT") {
            let rc_done = (std::env::var("NEGCONVERT_REALCLICKS").is_err() && std::env::var("NEGCONVERT_REALDRAG").is_err() && std::env::var("NEGCONVERT_BRUSHDRAG").is_err() && std::env::var("NEGCONVERT_LOUPEDRAG").is_err()) || self.rc_phase >= 3;
            let sky_need = if std::env::var("NEGCONVERT_SKY").ok().and_then(|v| v.parse::<f32>().ok()).is_some_and(|v| v != 0.0) { 2 } else { 1 };
            let sim_done = rc_done && (std::env::var("NEGCONVERT_SIMDRAG").is_err() || self.simdrag_n > 12) && (std::env::var("NEGCONVERT_SKY").is_err() || self.sim_n >= sky_need) && std::env::var("NEGCONVERT_CLICKS").ok().and_then(|v| v.parse::<u32>().ok()).is_none_or(|n| self.sim_n >= n && self.zoom > 1.01) && (std::env::var("NEGCONVERT_DRAW").is_err() || (self.sim_n >= 1 && !self.dodge_tex.is_empty()));
            // with NEGCONVERT_MEASUREFILM the shot waits for the outcome of measuring the whole film
            let film_done = std::env::var("NEGCONVERT_MEASUREFILM").is_err() || (self.sim_n >= 1 && self.film_measure.is_none() && self.film_levels.is_some());
            if sim_done && film_done && !self.shot_asked && !self.busy && self.preview.is_some() && self.thumbs.len() == self.files.len() && self.frames > 30 {
                if std::env::var("NEGCONVERT_SHOT_DUST").is_ok() && !self.dust_mode {
                    self.dust_mode = true;
                    let sens = std::env::var("NEGCONVERT_SHOT_DUST").ok().and_then(|v| v.parse().ok()).unwrap_or(40.0);
                    self.request_suggestions(sens);
                } else if std::env::var("NEGCONVERT_SHOT_DUST").is_ok() && std::env::var("NEGCONVERT_SHOT_ZOOM").is_ok() && self.zoom <= 1.01 && !self.suggestions.is_empty() {
                    // zoom in on the first proposal
                    if let (Some(info), Some(sp)) = (self.result_info, self.suggestions.first().copied()) {
                        let (cx, cy) = info.geom.map(|g| scan_to_cutout(&g, sp.x, sp.y)).unwrap_or((sp.x, sp.y));
                        let (px, py) = cutout_to_preview(cx, cy, info.w, info.h, info.st, info.cw, info.ch, info.rot, info.flip);
                        self.zoom = 5.0;
                        self.pan = egui::vec2(px / info.w as f32, py / info.h as f32);
                    }
                } else if std::env::var("NEGCONVERT_SHOT_VIEW").is_ok_and(|v| v == "scan") && self.view != View::Scan && self.frames < 400 {
                    self.tab = Tab::Frame;
                    self.set_view(View::Scan);
                } else if self.view == View::Result || self.scan_view.is_some() {
                    self.shot_asked = true;
                    let c = ctx.clone();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                        let mut out = format!("P6\n{} {}\n255\n", img.width(), img.height()).into_bytes();
                        for p in &img.pixels { out.extend_from_slice(&[p.r(), p.g(), p.b()]); }
                        let _ = std::fs::write(&path, out);
                        c.send_viewport_cmd(egui::ViewportCommand::Close);
                        c.request_repaint();
                    })));
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // test aid: NEGCONVERT_BENCH_NEXT=1 waits, then moves on to the next negative and logs how long its preview takes (NEGTIME=1)
        if std::env::var("NEGCONVERT_BENCH_NEXT").is_ok() && !self.busy && self.preview.is_some() {
            let since = *self.bench_next_at.get_or_insert_with(std::time::Instant::now);
            if self.bench_n == 0 && since.elapsed().as_secs_f32() > 14.0 {
                self.bench_n = 1;
                self.selected = 1;
                self.request_preview();
            } else if self.bench_n == 1 { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // test aid: NEGCONVERT_BENCH=1 changes the brightness a few times and logs how long each preview takes (NEGTIME=1)
        if std::env::var("NEGCONVERT_BENCH").is_ok() && !self.busy && self.preview.is_some() && self.frames > 60 {
            if self.bench_n < 8 {
                self.bench_n += 1;
                let v = self.bench_n as f32 * 4.0;
                if let Some(st) = self.settings_of() { st.brightness = v; }
                self.request_preview();
            } else { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // test aid: NEGCONVERT_SIMDRAG=1 does what a dragged tone slider does: ten moves (each asks for a quick preview), then the slider is
        // let go (which asks for the full one); with NEGTIME=1 it logs what is shown and how big it is
        if std::env::var("NEGCONVERT_SIMDRAG").is_ok() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            if !(self.preview.is_some() && self.frames > 20 && (self.simdrag_n > 0 || !self.busy)) {
            } else if self.simdrag_n < 10 {
                self.simdrag_n += 1;
                self.tab = Tab::Light;
                let (v, fine) = (self.simdrag_n as f32, std::env::var("NEGCONVERT_SIMDRAG").is_ok_and(|v| v == "fine"));
                // as a slider that is dragged does it: the value changed, and the slider is held (both are read at the end of the frame)
                self.simdrag_moved = true;
                if fine {
                    // NEGCONVERT_SIMDRAG=fine: the sharpening slider, with the loupe on
                    if !self.loupe_on { self.loupe_on = true; self.request_loupe_only(); }
                    if let Some(st) = self.settings_of() { (st.sharpen, st.sharpen_radius) = (v * 25.0, 1.4); }
                    FINE_HELD.store(true, Ordering::Relaxed);
                } else {
                    if let Some(st) = self.settings_of() { st.brightness = v * 3.0; }
                    SLIDER_HELD.store(true, Ordering::Relaxed);
                }
            } else if self.simdrag_n == 10 {
                self.simdrag_n += 1;
            } else if !self.busy && !self.fast_pending {
                self.simdrag_n += 1;
                if self.simdrag_n > 20 && std::env::var("NEGCONVERT_SHOT").is_err() { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
            }
        }
        let mut changed = false;
        let mut zone_focus_new: Option<u8> = None;
        let hist_for_plot = self.hist.clone();
        let (plot_black, plot_white) = (self.clip_black, self.clip_white);
        let mut crop_changed = false;
        let mut select = None;
        let mut pick_folder = false;
        let mut run_all = false;
        let mut run_one = false;
        let mut new_view = None;

        // keys: left / right move through the film
        ctx.input(|i| {
            if i.key_pressed(egui::Key::ArrowRight) && self.selected + 1 < self.files.len() { select = Some(self.selected + 1); }
            if i.key_pressed(egui::Key::ArrowLeft) && self.selected > 0 { select = Some(self.selected - 1); }
        });
        // F1: the explanation of the tab you are on
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) { self.status = help_status(self.tab.help_page()); }

        egui::Panel::top("top").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(tr!("Map openen…", "Open folder…")).clicked() { pick_folder = true; }
                ui.separator();
                for tab in Tab::ALL {
                    if ui.selectable_label(self.tab == tab, egui::RichText::new(tab.label()).size(15.0)).clicked() { self.tab = tab; }
                }
                ui.separator();
                // the folder, cut off at the end when the window is narrow, so that what is on the right stays whole
                let room = (ui.available_width() - if self.batch.is_some() { 540.0 } else { 100.0 }).max(80.0);
                ui.scope(|ui| { ui.set_max_width(room); ui.add(egui::Label::new(self.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default()).truncate()); });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Help is a link to the web pages, not a tab: it opens the start page, which leads to the page of every tab
                    let help = ui.link(egui::RichText::new(tr!("Help", "Help")).size(15.0)).on_hover_text(tr!("Opent de uitleg van elk tabblad in je browser. F1 opent de uitleg van het tabblad waar je bent.", "Opens the explanation of every tab in your browser. F1 opens the explanation of the tab you are on."));
                    if help.clicked() { self.status = help_status("index"); }
                    if let Some(b) = &self.batch {
                        if ui.button(tr!("Stop", "Stop")).clicked() { b.cancel.store(true, Ordering::Relaxed); }
                        ui.add(egui::ProgressBar::new(b.done as f32 / b.total.max(1) as f32).text(format!("{}/{} {}", b.done, b.total, b.current)).desired_width(300.0));
                    }
                });
            });
        });

        if !matches!(self.tab, Tab::Film | Tab::Settings) {
        egui::Panel::bottom("strip").resizable(false).show(ui, |ui| {
            ui.add_space(4.0);
            strip_scroll(ui).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, f) in self.files.iter().enumerate() {
                        let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                        let done = self.finished_psd.contains(f);
                        let hand = self.settings.get(f).is_some_and(|s| s.crop.is_some());
                        ui.vertical(|ui| {
                            let size = egui::vec2(150.0, 100.0);
                            let resp = match self.thumbs.get(f) {
                                Some(t) => {
                                    let ar = t.size_vec2().x / t.size_vec2().y;
                                    let fit = if ar > size.x / size.y { egui::vec2(size.x, size.x / ar) } else { egui::vec2(size.y * ar, size.y) };
                                    ui.add(egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), fit)).sense(egui::Sense::click()))
                                }
                                None => ui.add_sized(size, egui::Button::new("…")),
                            };
                            if resp.clicked() { select = Some(i); }
                            if i == self.selected { ui.painter().rect_stroke(resp.rect.expand(2.0), 2.0, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Outside); }
                            ui.horizontal(|ui| {
                                ui.small(stem);
                                if hand { ui.small(egui::RichText::new(tr!("kader", "frame")).color(ACCENT)); }
                                let n_spots = self.settings.get(f).map(|s| s.spots.len()).unwrap_or(0);
                                if n_spots > 0 { ui.small(egui::RichText::new(trf!("stof {n_spots}", "dust {n_spots}")).color(egui::Color32::from_rgb(90, 190, 255))); }
                                if done { ui.small(egui::RichText::new(tr!("klaar", "done")).color(egui::Color32::from_rgb(110, 200, 120))); }
                                // a scan that is not (certainly) in focus: to be seen at a glance, so it can be scanned again
                                if let Some(c) = self.focus_kept.get(f) {
                                    let (word, tone) = match c.verdict() {
                                        negconvert::focus::Verdict::Sharp => ("", egui::Color32::TRANSPARENT),
                                        negconvert::focus::Verdict::Doubtful => (tr!("scherpte?", "focus?"), egui::Color32::from_rgb(235, 190, 90)),
                                        negconvert::focus::Verdict::Soft => (tr!("onscherp", "soft"), egui::Color32::from_rgb(235, 120, 100)),
                                    };
                                    if !word.is_empty() { ui.small(egui::RichText::new(word).color(tone)).on_hover_text(c.short()); }
                                }
                            });
                        });
                        ui.add_space(6.0);
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(&self.status);
        });

        }

        if matches!(self.tab, Tab::Light | Tab::Frame | Tab::Conversion | Tab::Export) {
        // one panel, four tabs: the frame, the picture and the scanning lens on "Kader", the measuring and the settings of the whole film on
        // "Conversie", tone and all that follows it on "Licht", what is written on "Export"
        let (on_frame, on_conv, on_tone, on_export) = (self.tab == Tab::Frame, self.tab == Tab::Conversion, self.tab == Tab::Light, self.tab == Tab::Export);
        egui::Panel::right("tools").default_size(640.0).size_range(380.0..=1000.0).resizable(true).show(ui, |ui| {
            // test aid: NEGCONVERT_SHOT_SCROLL=pixels starts with the panel scrolled that far
            let mut area = right_scroll(ui).id_salt(("instellingen", on_frame, on_conv, on_export));
            if let Some(v) = std::env::var("NEGCONVERT_SHOT_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) { area = area.vertical_scroll_offset(v); }
            area.show(ui, |ui| {
                let Some(name) = self.current().and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(str::to_string) else {
                    ui.label(tr!("Geen negatief gekozen.", "No negative selected."));
                    return;
                };
                ui.heading(name);
                self.shot_label(ui);
                let tones = tone_names();
                let digital = self.film.digitaal;
                let (picking_white, mut want_white) = (self.pick_white, None::<bool>);
                let (picking_colour, mut want_colour) = (self.pick_colour, None::<bool>);
                let (loupe_on, mut want_loupe) = (self.loupe_on, None::<bool>);
                let n_files = self.files.len();
                let mut show_measure = self.show_measure;
                // only from a preview of this negative: not from the one before while the new one is on its way
                let measured_here = self.result_info.filter(|_| self.preview_of.as_ref() == self.current());
                let (film_base, auto_base, measured) = (self.film.film_base, measured_here.and_then(|i| i.base), measured_here.is_some());
                let scan_check = measured_here.and_then(|i| i.check.scan);
                let focus_check = measured_here.and_then(|i| i.check.focus).or_else(|| self.current().and_then(|p| self.focus_kept.get(p)).copied());
                let as_shot = measured_here.and_then(|i| i.check.as_shot);
                let keystone_check = measured_here.and_then(|i| i.check.keystone);
                let field_fit = measured_here.and_then(|i| i.check.fit);
                let (density_range, grade_middle, clip_ends) = (measured_here.map(|i| i.density_range), measured_here.and_then(|i| i.grade_middle), measured_here.map(|i| i.clip_ends));
                let (mut want_pick, mut clear_base, mut want_measure, mut use_levels, mut drop_levels) = (false, false, false, false, false);
                let (mut pend_film, mut pend_here, mut pend_drop, mut clear_own) = (false, false, false, false);
                let pending_base = self.pending_base;
                let film_measure = self.film_measure;
                let (grade_progress, n_old_grades) = (self.grade_progress, self.grade_undo.len());
                let grade_proposed = self.grade_proposed.clone();
                let (mut want_grades, mut stop_grades, mut take_grades, mut drop_grades, mut undo_grades) = (false, false, false, false, false);
                let (wipe_ask, can_undo_wipe) = (self.wipe_ask.clone(), self.wipe_undo.is_some());
                let (mut ask_photo, mut ask_film, mut do_wipe, mut cancel_wipe, mut undo_wipe) = (false, false, false, false, false);
                // what measuring the whole film gave, as text: the black of the film, and what every frame reached
                let levels_info = self.film_levels.as_ref().map(|l| {
                    let one = |v: f32| decimals(format!("{v:.1}"));
                    let nums = |b: [f32; 3]| decimals(format!("{:.4} {:.4} {:.4}", b[0], b[1], b[2]));
                    let text = trf!("Zwart van de film (de filmbasis, het lichtste van alle negatieven, zone 0): {} uit {}.", "Black of the film (the film base, the lightest of all negatives, zone 0): {} from {}.", nums(l.base), l.base_from);
                    let per_frame = l.frames.iter().map(|f| format!("{} {}", f.name.trim_end_matches(".dng").trim_end_matches(".DNG").trim_end_matches(".arw").trim_end_matches(".ARW").trim_end_matches(".rw2").trim_end_matches(".RW2"), one(f.stops()))).collect::<Vec<_>>().join(" · ");
                    (text, l.base_outlier_stops() > 1.0, per_frame)
                });
                let mut lens_filter = self.lens_filter.clone();
                let lens_list = self.lens_list.clone();
                let (mut want_lens_list, mut lens_dirty) = (false, false);
                let (flat_names, flat_shown, flat_busy, flat_status) = (self.flat_names.clone(), self.flat_shown.clone(), self.flat_busy, self.flat_status.clone());
                let mut flat_new_name = self.flat_new_name.clone();
                let mut flat_delete_ask = self.flat_delete_ask;
                let (mut flat_dirty, mut want_flat_new, mut want_flat_delete) = (false, false, false);
                // what the last preview says about the light field
                let flat_note: String = self.preview_note.split("; ").filter(|p| p.starts_with("lichtveld") || p.starts_with("light field")).collect::<Vec<_>>().join("; ");
                // "strip of two" was changed: the frame of this negative that was drawn by hand, if it had one
                let mut right_dirty: Option<Option<Crop>> = None;
                // what the last preview says about the scanning lens
                let lens_status: String = self.preview_note.split("; ").filter(|p| p.starts_with("lens") || p.starts_with("kleurfout") || p.starts_with("color fringing")).collect::<Vec<_>>().join("; ");
                let zoomed = self.zoom > 1.01;
                let editor_crop = self.effective_crop();
                let no_frame = self.scan_here().is_some_and(|sv| sv.problem.is_some());
                let self_busy = self.busy;
                let in_scan = self.view == View::Scan;
                let mut sections = self.sections.clone();
                let kader_open = on_frame && section_header(ui, &mut sections, "kader", if digital { tr!("Uitsnede", "Crop") } else { tr!("Kader", "Frame") });
                // the view switch stays in sight, folded or not (on the conversion tab for picking the film base on the scan)
                if on_frame || on_conv {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(!in_scan, tr!("Uitsnede", "Crop")).clicked() { new_view = Some(View::Result); }
                        if ui.selectable_label(in_scan, if digital { tr!("Hele foto (uitsnede aanpassen)", "Whole photo (adjust crop)") } else { tr!("Hele scan (kader aanpassen)", "Whole scan (adjust frame)") }).clicked() { new_view = Some(View::Scan); }
                    });
                }
                let (mut redo_frame, mut restore_crop) = (false, false);
                if kader_open && digital {
                    let n_crop = self.files.get(self.selected).and_then(|p| self.settings.get(p)).map(|s| s.crop.is_some()).unwrap_or(false);
                    let can_restore = matches!((&self.crop_undo, self.files.get(self.selected)), (Some((p, _)), Some(cur)) if p == cur) && !n_crop;
                    ui.horizontal(|ui| {
                        if ui.add_enabled(n_crop, egui::Button::new(tr!("Terug naar de hele foto", "Back to the whole photo"))).clicked() { redo_frame = true; }
                        if can_restore && ui.button(tr!("Mijn uitsnede terugzetten", "Put my crop back")).clicked() { restore_crop = true; }
                    });
                    ui.label(if n_crop { tr!("Deze foto heeft een uitsnede die je zelf hebt gemaakt.", "This photo has a crop you made yourself.") } else { tr!("De hele foto. Sleep op 'Hele foto' de randen naar binnen voor een uitsnede.", "The whole photo. On 'Whole photo', drag the edges inwards for a crop.") });
                }
                if kader_open && !digital {
                // the film's format: its shape helps the automatic frame where one side is clear and the other is not
                ui.horizontal(|ui| {
                    ui.label(tr!("Formaat", "Format"));
                    let known = negconvert::FORMATS.iter().find(|(name, _, _)| self.film.formaat.trim() == *name).map(|(_, _, label)| label.to_string());
                    let shown = if self.film.formaat.trim().is_empty() { tr!("automatisch", "automatic").to_string() } else { known.unwrap_or_else(|| self.film.formaat.clone()) };
                    let before = self.film.formaat.clone();
                    egui::ComboBox::from_id_salt("formaat").selected_text(shown).show_ui(ui, |ui| {
                        if ui.selectable_label(self.film.formaat.trim().is_empty(), tr!("automatisch (de verhouding wordt niet gebruikt)", "automatic (the shape is not used)")).clicked() { self.film.formaat.clear(); }
                        for (name, _, label) in negconvert::FORMATS.iter() { if ui.selectable_label(self.film.formaat.trim() == *name, *label).clicked() { self.film.formaat = name.to_string(); } }
                    });
                    if self.film.formaat != before {
                        if let Some(dir) = self.folder.clone() { let _ = save_film_info(&dir, &self.film); }
                        changed = true;
                    }
                    if let Some(r) = negconvert::format_ratio(&self.film.formaat) { ui.label(trf!("vorm {}", "shape {}", negconvert::ratio_text(r))); }
                });
                // no format chosen: what the shape of the frame found looks like
                ui.scope(|ui| {
                    if negconvert::format_ratio(&self.film.formaat).is_none() {
                        if let Some(info) = self.result_info.filter(|i| i.cw > 0 && i.ch > 0) {
                            let shape = info.cw.max(info.ch) as f32 / info.cw.min(info.ch) as f32;
                            if let Some((_, r, label)) = negconvert::FORMATS.iter().filter(|(_, r, _)| (shape / r).ln().abs() < 0.08).min_by(|a, b| (shape / a.1).ln().abs().total_cmp(&(shape / b.1).ln().abs())) {
                                ui.label(trf!("Het gevonden kader heeft verhouding {} en lijkt op {label}.", "The frame found has the shape {} and looks like {label}.", decimals(format!("{shape:.2}"))));
                                let _ = r;
                            }
                        }
                    }
                });
                // the frame found again, whatever it was made into: a hand-made area goes (and can be put back)
                let n_crop = self.files.get(self.selected).and_then(|p| self.settings.get(p)).map(|s| s.crop.is_some()).unwrap_or(false);
                let can_restore = matches!((&self.crop_undo, self.files.get(self.selected)), (Some((p, _)), Some(cur)) if p == cur) && !n_crop;
                ui.horizontal(|ui| {
                    if ui.button(tr!("Kader opnieuw automatisch bepalen", "Find the frame again automatically")).on_hover_text(tr!("Zoekt het kader van dit negatief opnieuw, met het formaat en de zwarte filmrand van nu. Een kader dat je met de hand hebt gemaakt gaat daarbij weg (en is terug te zetten).", "Finds the frame of this negative again, with the format and black film edge of now. A hand-made frame goes (and can be put back).")).clicked() { redo_frame = true; }
                    if can_restore && ui.button(tr!("Mijn kader terugzetten", "Put my frame back")).clicked() { restore_crop = true; }
                });
                ui.scope(|ui| {
                    if n_crop { ui.label(tr!("Dit negatief heeft een kader dat je zelf hebt gemaakt.", "This negative has a frame you made yourself.")); }
                });
                }
                if let Some(s) = self.settings_of() {
                    if kader_open {
                    ui.scope(|ui| {
                        match (&mut s.crop, editor_crop) {
                            (Some(c), _) => {
                                let mut deg = c.theta.to_degrees();
                                if slider(ui, tr!("Kanteling (graden)", "Tilt (degrees)"), &mut deg, -8.0..=8.0) { c.theta = deg.to_radians(); crop_changed = true; }
                            }
                            (None, Some(auto)) => {
                                let (mut deg, before) = (auto.theta.to_degrees(), auto.theta.to_degrees());
                                // the slider rounds its value: only a real move makes the area hand-made
                                if slider(ui, tr!("Kanteling (graden)", "Tilt (degrees)"), &mut deg, -8.0..=8.0) && (deg - before).abs() > 0.05 { s.crop = Some(Crop { theta: deg.to_radians(), ..auto }); crop_changed = true; }
                                if !digital { ui.label(if no_frame { tr!("Geen kader gevonden: sleep het op de hele scan op zijn plaats.", "No frame found: drag it into place on the whole scan.") } else { tr!("Automatisch gevonden.", "Found automatically.") }); }
                            }
                            (None, None) => {
                                ui.add_enabled_ui(false, |ui| slider(ui, tr!("Kanteling (graden)", "Tilt (degrees)"), &mut 0.0, -8.0..=8.0));
                                if !digital { ui.label(if in_scan && self_busy { tr!("Het kader wordt gezocht…", "Looking for the frame…") } else { tr!("Open 'Hele scan' om het kader te zien.", "Open 'Whole scan' to see the frame.") }); }
                            }
                        }
                    });
                    ui.scope(|ui| {
                        if s.crop.is_none() && !digital {
                            changed |= slider_d(ui, tr!("Zwarte filmrand rondom (%)", "Black film edge around (%)"), &mut s.edge, 0.0..=8.0, 3.0);
                        }
                    });
                    }
                    if on_frame && section_header(ui, &mut sections, "beeld", tr!("Beeld", "Picture")) {
                    changed |= ui.checkbox(&mut s.flip, tr!("Horizontaal spiegelen", "Mirror horizontally")).changed();
                    // one choice for the whole film. A hand-made frame of this negative makes way for the other half (it can be put
                    // back); those of the other negatives stay
                    let right_before = s.right;
                    if !digital && ui.checkbox(&mut s.right, tr!("Strook van twee: rechter negatief (hele film)", "Strip of two: right-hand negative (whole film)")).changed() { changed = true; }
                    if s.right != right_before { right_dirty = Some(s.crop.take()); crop_changed = true; }
                    ui.horizontal(|ui| {
                        ui.label(tr!("Draaien", "Rotate"));
                        for (r, t) in [(0, "0°"), (1, "90°"), (2, "180°"), (3, "270°")] { changed |= ui.selectable_value(&mut s.rot, r, t).changed(); }
                    });
                    }
                    if on_frame && section_header(ui, &mut sections, "lens", if digital { tr!("Lens van de camera", "Camera lens") } else { tr!("Lens van de scan", "Scanning lens") }) {
                    let lens_before = (s.lens_on, s.lens.clone(), s.lens_ca);
                    ui.checkbox(&mut s.lens_on, tr!("Lenscorrectie aan (vervorming en vignettering)", "Lens correction on (distortion and vignetting)"));
                    ui.checkbox(&mut s.lens_ca, tr!("Kleurfout verwijderen", "Remove color fringing"));
                    ui.horizontal(|ui| {
                        ui.label(tr!("Lens:", "Lens:"));
                        ui.label(s.lens.clone().unwrap_or_else(|| tr!("automatisch, uit het bestand", "automatic, from the file").into()));
                        if s.lens.is_some() && ui.small_button(tr!("automatisch", "automatic")).clicked() { s.lens = None; }
                    });
                    ui.add(egui::TextEdit::singleline(&mut lens_filter).hint_text(tr!("zoek een andere lens…", "search for another lens…")).desired_width(f32::INFINITY));
                    ui.scope(|ui| {
                        if !lens_filter.trim().is_empty() {
                            match &lens_list {
                                Some(list) => {
                                    let f = lens_filter.to_lowercase();
                                    for n in list.iter().filter(|n| n.to_lowercase().contains(&f)).take(10) {
                                        if ui.selectable_label(s.lens.as_deref() == Some(n.as_str()), n).clicked() { s.lens = Some(n.clone()); s.lens_on = true; lens_filter.clear(); }
                                    }
                                }
                                None => want_lens_list = true,
                            }
                        }
                    });
                    ui.scope(|ui| {
                        if !lens_status.is_empty() { ui.label(&lens_status); }
                    });
                    if (s.lens_on, s.lens.clone(), s.lens_ca) != lens_before { lens_dirty = true; changed = true; }
                    }
                    if on_frame && !digital && section_header(ui, &mut sections, "lichtveld", tr!("Lichtveld (flatfield)", "Light field (flat field)")) {
                    let flat_before = (s.flat.clone(), s.keystone);
                    ui.label(egui::RichText::new(tr!("Haalt de ongelijkmatigheid van het licht en de vignettering weg met een foto van het licht alleen (de filmhouder zonder film), met dezelfde camera, lens, diafragma en hetzelfde licht als de negatieven. Eén keuze voor de hele film.", "Removes the unevenness of the light and the vignetting with a photo of the light alone (the film holder without film), made with the same camera, lens, aperture and light as the negatives. One choice for the whole film.")).small().weak());
                    ui.horizontal(|ui| {
                        ui.label(tr!("Lichtveld:", "Light field:"));
                        egui::ComboBox::from_id_salt("lichtveld-keuze").selected_text(s.flat.clone().unwrap_or_else(|| tr!("geen", "none").into())).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.flat, None, tr!("geen", "none"));
                            for n in &flat_names { ui.selectable_value(&mut s.flat, Some(n.clone()), n.as_str()); }
                        });
                    });
                    if let Some(name) = s.flat.as_deref().filter(|n| !n.trim().is_empty()) {
                        // the field belongs to the film: it lies in the folder `lichtveld` next to the negatives, whoever is logged in
                        let with_film = negconvert::flatfield::in_film(name);
                        let (text, tone) = if with_film { (tr!("Dit lichtveld wordt bij de film bewaard (map lichtveld naast de negatieven).", "This light field is kept with the film (folder lichtveld next to the negatives)."), None) }
                            else { (tr!("Dit lichtveld staat alleen bij deze gebruiker; het gaat bij de film zodra de instellingen worden bewaard.", "This light field is only kept for this login; it goes with the film as soon as the settings are saved."), Some(egui::Color32::from_rgb(235, 190, 90))) };
                        match tone { Some(c) => { ui.colored_label(c, egui::RichText::new(text).size(12.0)); } None => { ui.label(egui::RichText::new(text).size(12.0).weak()); } }
                    }
                    if s.flat.is_some() {
                        if let Some(f) = field_fit {
                            match f.warning() {
                                Some(w) => { ui.colored_label(egui::Color32::from_rgb(235, 190, 90), egui::RichText::new(w).size(12.0)); }
                                None => { ui.label(egui::RichText::new(f.fine()).size(12.0).weak()); }
                            }
                        }
                        if let Some(k) = keystone_check {
                            let tone = match k.effect() { negconvert::framecheck::Effect::Helps => egui::Color32::from_rgb(120, 190, 120), negconvert::framecheck::Effect::Harms => egui::Color32::from_rgb(235, 190, 90), negconvert::framecheck::Effect::NoDifference => ui.visuals().text_color() };
                            ui.colored_label(tone, egui::RichText::new(k.text()).size(12.0));
                        }
                        ui.checkbox(&mut s.keystone, tr!("Trapezium rechtzetten met het lichtveld", "Straighten the trapezium with the light field"))
                            .on_hover_text(tr!("De randen van het venster in de opname van het licht lopen soms niet evenwijdig. Dat is de camera die niet haaks op de houder staat, of de opening van de houder zelf die niet exact rechthoekig is. Zet dit alleen aan als de rand van het filmbeeld op de scan net zo convergeert: anders maakt het het beeld scheef. De scan wordt één keer opnieuw bemonsterd, in dezelfde stap als de lenscorrectie, dus zonder extra tijd.", "The edges of the window in the recording of the light do not always run parallel. That is the camera not standing square to the holder, or the holder's opening itself not being an exact rectangle. Only turn this on if the edge of the film frame on the scan converges the same way: otherwise it makes the picture crooked. The scan is resampled once (in the pass of the lens correction, at no extra time)."));
                    }
                    if let Some(sh) = &flat_shown {
                        match &sh.body {
                            Ok(b) => {
                                ui.label(&b.title);
                                ui.label(egui::RichText::new(&b.verdict).strong());
                                egui::CollapsingHeader::new(tr!("Meting van het licht (lichtafval, vervorming)", "Measurement of the light (falloff, distortion)")).id_salt("lichtveld-meting").show(ui, |ui| {
                                    ui.label(egui::RichText::new(&b.report).size(12.0));
                                    let w = ui.available_width().min(380.0);
                                    ui.add(egui::Image::from_texture(egui::load::SizedTexture::new(b.tex.id(), egui::vec2(w, w * b.size[1] as f32 / b.size[0] as f32))));
                                    ui.label(egui::RichText::new(tr!("Kaart: blauw = donkerder dan het midden, rood = lichter (tot 0,4 stop); grijs = niet verlicht (de houder).", "Map: blue = darker than the middle, red = lighter (up to 0.4 stop); grey = not lit (the holder).")).small().weak());
                                });
                            }
                            Err(e) => { ui.colored_label(egui::Color32::from_rgb(220, 120, 80), e); }
                        }
                    }
                    if !flat_note.is_empty() { ui.label(&flat_note); }
                    ui.add_space(4.0);
                    ui.label(tr!("Een nieuwe foto van het licht gebruiken:", "Use a new photo of the light:"));
                    ui.horizontal(|ui| {
                        ui.label(tr!("Naam", "Name"));
                        ui.add(egui::TextEdit::singleline(&mut flat_new_name).hint_text(tr!("leeg = naam van de foto", "empty = name of the photo")).desired_width(150.0));
                    });
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!flat_busy, egui::Button::new(tr!("Nieuw lichtveld van een foto…", "New light field from a photo…"))).clicked() { want_flat_new = true; }
                        if flat_busy { ui.spinner(); ui.label(tr!("foto lezen en meten…", "reading and measuring…")); }
                    });
                    if !flat_status.is_empty() { ui.label(&flat_status); }
                    if s.flat.is_some() {
                        if flat_delete_ask {
                            ui.horizontal(|ui| {
                                ui.label(tr!("Dit lichtveld voorgoed wissen?", "Delete this light field for good?"));
                                if ui.button(tr!("Ja, wissen", "Yes, delete")).clicked() { want_flat_delete = true; flat_delete_ask = false; }
                                if ui.button(tr!("Nee", "No")).clicked() { flat_delete_ask = false; }
                            });
                        } else if ui.small_button(tr!("Dit lichtveld wissen…", "Delete this light field…")).clicked() { flat_delete_ask = true; }
                    }
                    if (s.flat.clone(), s.keystone) != flat_before { flat_dirty = true; changed = true; }
                    }
                    if on_conv && section_header(ui, &mut sections, "meting", if digital { tr!("Meting", "Measuring") } else { tr!("Voor de conversie (meting)", "Before the conversion (measuring)") }) {
                    let mut border = s.border.unwrap_or(auto_border(true));
                    if slider_d(ui, tr!("Randmarge (%) (Border Buffer)", "Border buffer (%)"), &mut border, 0.0..=45.0, 10.0) { s.border = Some(border); changed = true; }
                    ui.checkbox(&mut show_measure, tr!("Toon het meetgebied in het voorbeeld", "Show the measured area in the preview"));
                    if digital {
                        ui.add_space(4.0);
                        ui.label(tr!("Een digitale foto heeft geen filmbasis en hoeft niet per film gemeten te worden: de belichting komt uit de camera. Wat de camera als middengrijs mat, komt in zone V. Lichter of donkerder zet je met Belichting op het tabblad Adjust.", "A digital photo has no film base and need not be measured per film: the exposure comes from the camera. What the camera measured as middle grey comes out in zone V. Lighter or darker is set with Exposure on the Adjust tab."));
                    } else {
                    changed |= ui.checkbox(&mut s.mono, tr!("Zwart-wit film: kanalen gelijktrekken op de filmbasis", "Black-and-white film: make the channels agree on the film base"))
                        .on_hover_text(tr!("Zilver is grijs: na aftrek van de filmbasis laten rood, groen en blauw hetzelfde beeld zien. Gelijktrekken maakt het beeld ook in kleur zuiver neutraal (er hoeft geen kleurtemperatuur gekozen te worden) en rustiger (minder ruis van de sensor). Zet het uit voor kleurenfilm.", "Silver is grey: once the film base is taken away, red, green and blue show the same picture. Making them agree makes the picture exactly neutral in colour too (no colour temperature to choose) and quieter (less sensor noise). Turn it off for colour film."))
                        .changed();
                    changed |= ui.checkbox(&mut s.detail_middle, tr!("Helderheid voorstellen alleen uit delen met detail", "Propose the brightness from parts with detail only"))
                        .on_hover_text(tr!("Bij het voorstel voor de helderheid van de hele film tellen vlakke delen (een heldere lucht, een muur, een zwarte achtergrond) dan niet mee, zoals de lucht al niet meetelt. Op tien negatieven verschoof het voorstel gemiddeld 0,02 D (een kwart stop), hooguit 0,06 D.", "When the brightness for the whole film is proposed, flat parts (a clear sky, a wall, a black background) then do not count, as the sky already does not. On ten negatives the proposal moved 0.02 D on average (a quarter of a stop), 0.06 D at most."))
                        .changed();
                    ui.add_space(4.0);
                    ui.label(tr!("Filmbasis (blanke negatief, de zwartpunt)", "Film base (clear negative, the black point)"));
                    let show = |b: [f32; 3]| decimals(format!("{:.3} {:.3} {:.3}", b[0], b[1], b[2]));
                    let own_base = s.film_base;
                    match (own_base, film_base, auto_base) {
                        (Some(b), _, _) => { ui.label(trf!("Met de hand gekozen voor alleen dit negatief: {}", "Picked by hand for this negative only: {}", show(b))); }
                        (None, Some(b), _) => { ui.label(trf!("Met de hand gekozen, dezelfde voor de hele film: {}", "Picked by hand, the same for the whole film: {}", show(b))); }
                        (None, None, Some(b)) => { ui.label(trf!("Gemeten in de blanke film rond dit negatief: {}", "Measured in the clear film around this negative: {}", show(b))); }
                        (None, None, None) if !measured => { ui.label(tr!("Nog niet gemeten: dat gebeurt zodra de uitsnede van dit negatief gemaakt is.", "Not measured yet: that happens as soon as the crop of this negative has been made.")); }
                        (None, None, None) => { ui.colored_label(egui::Color32::from_rgb(235, 190, 90), tr!("Geen blanke film gevonden: de zwartpunt komt uit het beeld zelf (het dunste 0,3 %) en is niet de filmbasis. Kies hem met de hand.", "No clear film found: the black point comes from the picture itself (the thinnest 0.3 %) and is not the film base. Pick it by hand.")); }
                    }
                    if let Some(c) = scan_check {
                        ui.label(c.summary());
                        let tone = if c.verdict() == negconvert::scancheck::Verdict::Good { egui::Color32::from_rgb(120, 190, 120) } else { egui::Color32::from_rgb(235, 190, 90) };
                        ui.colored_label(tone, c.advice());
                    }
                    if let Some(f) = focus_check {
                        ui.label(f.summary());
                        let tone = if f.verdict() == negconvert::focus::Verdict::Sharp { egui::Color32::from_rgb(120, 190, 120) } else { egui::Color32::from_rgb(235, 190, 90) };
                        ui.colored_label(tone, f.advice());
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Kies filmbasis in de scan", "Pick the film base on the scan")).clicked() { want_pick = true; }
                        if own_base.is_some() && ui.button(tr!("Dit negatief terug naar de film", "Back to the film's for this negative")).clicked() { clear_own = true; }
                        if film_base.is_some() && ui.button(tr!("Filmbasis van de film wissen", "Clear the film's base")).clicked() { clear_base = true; }
                    });
                    ui.add_space(2.0);
                    ui.label(tr!("Hele film meten", "Measure the whole film"));
                    if let Some((d, t)) = film_measure { ui.add(egui::ProgressBar::new(d as f32 / t.max(1) as f32).text(trf!("{d}/{t} negatieven", "{d}/{t} negatives"))); }
                    else if ui.button(tr!("Meet de hele film", "Measure the whole film")).clicked() { want_measure = true; }
                    ui.scope(|ui| {
                        if let Some((text, warn, frames)) = &levels_info {
                            ui.label(text);
                            if *warn { ui.colored_label(egui::Color32::from_rgb(235, 190, 90), tr!("Eén negatief toont iets veel lichters dan alle andere: dat is waarschijnlijk geen blanke film (een lichte plek in de houder, bijvoorbeeld). Kies de filmbasis liever met de hand.", "One negative shows something much lighter than all others: that is probably not clear film (a bright patch of the holder, say). Better pick the film base by hand.")); }
                            ui.label(trf!("Bereik per negatief in stops (laag = de hoge lichten zijn niet gehaald): {frames}", "Range per negative in stops (low = the highlights were not reached): {frames}"));
                            ui.horizontal(|ui| {
                                if ui.button(tr!("Gebruik dit zwart voor de hele film", "Use this black for the whole film")).clicked() { use_levels = true; }
                                if ui.button(tr!("Verwerpen", "Discard")).clicked() { drop_levels = true; }
                            });
                        }
                    });
                    // the grade of every negative of the film, once the film base is the film's (a blank negative is then known)
                    if film_base.is_some() {
                        ui.add_space(2.0);
                        ui.label(tr!("Gradatie en helderheid voor de hele film", "Grade and brightness for the whole film"));
                        match (grade_progress, &grade_proposed) {
                            (Some((d, t)), _) => { ui.horizontal(|ui| { ui.add(egui::ProgressBar::new(d as f32 / t.max(1) as f32).desired_width(200.0).text(trf!("{d}/{t} negatieven", "{d}/{t} negatives"))); if ui.button(tr!("Stoppen", "Stop")).clicked() { stop_grades = true; } }); }
                            (None, Some(p)) => {
                                let mut counts: Vec<(f32, usize)> = Vec::new();
                                for (_, _, new) in &p.changes { match counts.iter_mut().find(|(g, _)| *g == new.grade) { Some(c) => c.1 += 1, None => counts.push((new.grade, 1)) } }
                                counts.sort_by(|a, b| a.0.total_cmp(&b.0));
                                let list = counts.iter().map(|(g, n)| format!("{} × {n}", grade_name(*g))).collect::<Vec<_>>().join(", ");
                                let rest = [(p.right, tr!("al goed", "already right")), (p.blank, tr!("leeg", "blank")), (p.other_tone, tr!("niet op Multigrade", "not on Multigrade")), (p.failed, tr!("niet te lezen", "not readable"))].iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!("{n} {what}")).collect::<Vec<_>>().join(", ");
                                let unit = if p.changes.len() == 1 { tr!("negatief", "negative") } else { tr!("negatieven", "negatives") };
                                let sky = if p.sky > 0 { trf!(" De lucht telt niet mee voor de helderheid bij {}.", " The sky does not count for the brightness in {}.", p.sky) } else { String::new() };
                                ui.label(trf!("Voorstel: gradatie en helderheid voor {} {unit}, met zwart en wit vast (gradatie {list}). Niet veranderd: {rest}.{sky}", "Proposal: grade and brightness for {} {unit}, with black and white fixed (grade {list}). Not changed: {rest}.{sky}", p.changes.len()));
                                ui.horizontal(|ui| {
                                    if !p.changes.is_empty() && ui.button(tr!("Gradaties overnemen", "Take the grades")).clicked() { take_grades = true; }
                                    if ui.button(tr!("Verwerpen", "Discard")).clicked() { drop_grades = true; }
                                });
                            }
                            (None, None) => if ui.button(tr!("Hele film instellen: gradatie en helderheid", "Set the whole film: grade and brightness")).on_hover_text(tr!("Meet elk negatief en stelt voor: de gradatie die past bij zijn dichtheidsbereik (de regel van Ilford), en een Helderheid die de middentoon op middengrijs zet (lichter maken tot hooguit +20, anders worden de schaduwen te ver opgetild). Zwart (de filmbasis, of bij een plat negatief een stapje onder het dunste deel van het beeld) en wit (het dichtste deel) liggen daarna vast; de Helderheid verschuift alleen de tonen ertussen, de Belichting maakt alles lichter of donkerder. Alleen negatieven op Multigrade; een leeg negatief blijft zoals het is. Er verandert niets voordat je het voorstel overneemt.", "Measures every negative and proposes: the grade that suits its density range (Ilford's rule), and a Brightness that puts the middle tone at middle grey (lightening by +20 at most, or the shadows are lifted too far). Black (the film base, or for a flat negative a step below the thinnest part of the picture) and white (the densest part) are then fixed; Brightness moves only the tones between them, Exposure makes everything lighter or darker. Only negatives on Multigrade; a blank negative stays as it is. Nothing changes until you take the proposal.")).clicked() { want_grades = true; },
                        }
                        if grade_progress.is_none() && grade_proposed.is_none() && n_old_grades > 0 && ui.button(trf!("Gradatie en helderheid van {n_old_grades} negatieven terugzetten", "Put back grade and brightness of {n_old_grades} negatives")).clicked() { undo_grades = true; }
                    }
                    }
                    }
                    // just picked: the preview already shows it, so the choice whose it is stays in sight, folded section or not
                    ui.scope(|ui| {
                        if let Some(b) = pending_base {
                            ui.separator();
                            ui.colored_label(ACCENT, decimals(trf!("Filmbasis gekozen: {:.3} {:.3} {:.3}. Het voorbeeld laat het al zien.", "Film base picked: {:.3} {:.3} {:.3}. The preview already shows it.", b[0], b[1], b[2])));
                            ui.horizontal(|ui| {
                                if ui.button(tr!("Voor de hele film", "For the whole film")).clicked() { pend_film = true; }
                                if ui.button(tr!("Alleen dit negatief", "This negative only")).clicked() { pend_here = true; }
                                if ui.button(tr!("Verwerpen", "Discard")).clicked() { pend_drop = true; }
                            });
                        }
                    });
                    if on_tone && digital && section_header(ui, &mut sections, "digitaal", tr!("Digitale foto: ontwikkeling, witbalans en filters", "Digital photo: development, white balance and filters")) {
                        changed |= slider(ui, tr!("Ontwikkeling (− zachter, + harder)", "Development (− softer, + harder)"), &mut s.develop, -100.0..=100.0);
                        ui.label(egui::RichText::new(tr!("Hoe hard het 'negatief' van deze foto is: naar rechts meer contrast, naar links vlakker. Het papier (Multigrade, gradatie) kies je hieronder, net als bij film.", "How hard the 'negative' of this photo is: to the right more contrast, to the left flatter. The paper (Multigrade, grade) is chosen below, as with film.")).small().weak());
                        ui.add_space(8.0);
                        ui.strong(tr!("Grijs maken uit", "Make the grey from"));
                        egui::ComboBox::from_id_salt("grijs-uit").width(ui.available_width() - 20.0).selected_text(s.grey_from.label()).show_ui(ui, |ui| {
                            for g in negconvert::GreyFrom::ALL { changed |= ui.selectable_value(&mut s.grey_from, g, g.label()).changed(); }
                        });
                        use negconvert::GreyFrom as G;
                        ui.label(egui::RichText::new(match s.grey_from {
                            G::Eye => tr!("Elke kleur wordt zo licht als het oog hem ziet: vooral groen, wat rood, weinig blauw. De gewone keuze.", "Every colour becomes as light as the eye sees it: mostly green, some red, little blue. The usual choice."),
                            G::Pan => tr!("Rood, groen en blauw tellen even zwaar, ongeveer zoals zwart-witfilm kijkt. Ook de keuze met een echt geel of oranje filter voor de lens.", "Red, green and blue count alike, about the way black-and-white film looks. Also the choice with a real yellow or orange filter on the lens."),
                            G::Red => tr!("Alleen de rode pixels van de Bayer-sensor (één op de vier). Voor een echt, sterk rood filter voor de lens. Witbalans en filterschuiven doen hier niets.", "Only the red pixels of the Bayer sensor (one in four). For a real, strong red filter on the lens. White balance and filter sliders do nothing here."),
                            G::Green => tr!("Alleen de groene pixels van de Bayer-sensor (twee op de vier, de scherpste). Voor een echt groen filter. Witbalans en filterschuiven doen hier niets.", "Only the green pixels of the Bayer sensor (two in four, the sharpest). For a real green filter. White balance and filter sliders do nothing here."),
                            G::Blue => tr!("Alleen de blauwe pixels van de Bayer-sensor (één op de vier). Voor een echt blauw filter, of de look van oude orthochromatische film. Witbalans en filterschuiven doen hier niets.", "Only the blue pixels of the Bayer sensor (one in four). For a real blue filter, or the look of old orthochromatic film. White balance and filter sliders do nothing here."),
                        }).small().weak());
                        let mixed = matches!(s.grey_from, G::Eye | G::Pan);
                        let unknown = measured && as_shot.is_none();
                        ui.add_enabled_ui(mixed && !unknown, |ui| {
                            ui.add_space(8.0);
                            ui.strong(tr!("Witbalans", "White balance"));
                            if unknown { ui.label(tr!("Van deze camera kent het programma de kleuren niet goed genoeg: de witbalans blijft zoals de camera stond.", "The program does not know the colours of this camera well enough: the white balance stays as the camera was set.")); }
                            use negconvert::WhiteBalance as W;
                            let before = s.wb_mode;
                            egui::ComboBox::from_id_salt("witbalans-foto").width(ui.available_width() - 20.0).selected_text(s.wb_mode.label()).show_ui(ui, |ui| {
                                for w in W::ALL { changed |= ui.selectable_value(&mut s.wb_mode, w, w.label()).changed(); }
                            });
                            // setting it by hand starts from what the camera had
                            if s.wb_mode == W::Custom && before == W::Camera { if let Some((k, t)) = as_shot { (s.wb_kelvin, s.wb_tint) = (k.round(), t.round()); } }
                            if let Some((k, t)) = as_shot { ui.label(trf!("De camera stond op {:.0} K, tint {:.0}.", "The camera was set to {:.0} K, tint {:.0}.", k, t)); }
                            if s.wb_mode == W::Custom {
                                changed |= slider_d(ui, tr!("Kleurtemperatuur (K)", "Color temperature (K)"), &mut s.wb_kelvin, 2000.0..=15000.0, 5500.0);
                                changed |= slider(ui, tr!("Tint (− groen, + magenta)", "Tint (− green, + magenta)"), &mut s.wb_tint, -150.0..=150.0);
                            }
                            if picking_white {
                                ui.colored_label(ACCENT, tr!("Klik in de foto op iets dat grijs hoort te zijn: een stoep, beton, een grijze muur. Niet iets overbelichts.", "Click in the photo on something that should be grey: a pavement, concrete, a grey wall. Not something overexposed."));
                                if ui.button(tr!("Niet meten", "Do not measure")).clicked() { want_white = Some(false); }
                            } else if ui.button(tr!("Meet op iets grijs in de foto", "Measure on something grey in the photo")).clicked() { want_white = Some(true); }
                        });
                        ui.add_enabled_ui(mixed, |ui| {
                            ui.add_space(8.0);
                            ui.strong(tr!("Kleurfilter", "Color filter"));
                            ui.label(egui::RichText::new(tr!("Als een filter voor de lens: de eigen kleur wordt lichter, de tegenovergestelde donkerder. Rood geeft een donkere lucht. Grijs blijft grijs.", "Like a filter on the lens: its own colour gets lighter, the opposite darker. Red gives a dark sky. Grey stays grey.")).small().weak());
                            ui.horizontal_wrapped(|ui| {
                                let off = s.filter_strength <= 0.0;
                                if ui.selectable_label(off, tr!("Geen", "None")).clicked() && (!off || s.filter_light != 0.0) { (s.filter_strength, s.filter_light) = (0.0, 0.0); changed = true; }
                                for (name, hue) in negconvert::digitaal::filters() {
                                    let on = !off && s.filter_hue == hue;
                                    if ui.selectable_label(on, name).clicked() && !on { (s.filter_hue, s.filter_strength, s.filter_light) = (hue, 100.0, 0.0); changed = true; }
                                }
                            });
                            changed |= filter_wheel(ui, &mut s.filter_hue, &mut s.filter_strength, &mut s.filter_light);
                            ui.label(egui::RichText::new(tr!("Kies een kleur op het wiel. Verder van het midden is een sterker filter, dubbelklik is geen filter.", "Pick a colour on the wheel. Further from the middle is a stronger filter, a double click is no filter.")).small().weak());
                            let round: Vec<egui::Color32> = (0..=6).map(|i| hue_colour(i as f32 * 60.0)).collect();
                            changed |= colour_slider(ui, tr!("Kleurtoon", "Hue"), &mut s.filter_hue, 0.0..=360.0, &round);
                            let own = hue_colour(s.filter_hue);
                            changed |= colour_slider(ui, tr!("Verzadiging", "Saturation"), &mut s.filter_strength, 0.0..=100.0, &[egui::Color32::from_gray(160), own]);
                            changed |= colour_slider(ui, tr!("Luminantie", "Luminance"), &mut s.filter_light, -100.0..=100.0, &[egui::Color32::BLACK, own, egui::Color32::WHITE]);
                            ui.add_space(8.0);
                            ui.strong(tr!("Per kleur lichter of donkerder", "Each colour lighter or darker"));
                            if picking_colour {
                                ui.colored_label(ACCENT, tr!("Houd de muisknop in op een kleur in de foto en sleep: omhoog wordt die kleur lichter, omlaag donkerder.", "Hold the mouse button on a colour in the photo and drag: up makes that colour lighter, down darker."));
                                if ui.button(tr!("Klaar", "Done")).clicked() { want_colour = Some(false); }
                            } else if ui.button(tr!("Sleep in de foto", "Drag in the photo")).clicked() { want_colour = Some(true); }
                            for (i, name) in negconvert::digitaal::colour_names().into_iter().enumerate() {
                                changed |= slider(ui, name, &mut s.mix[i], -100.0..=100.0);
                            }
                            if s.mix != [0.0; 8] && ui.button(tr!("Kleuren terug op 0", "Colours back to 0")).clicked() { s.mix = [0.0; 8]; changed = true; }
                        });
                    }
                    if on_tone && section_header(ui, &mut sections, "toon", tr!("Toon en licht", "Tone and light")) {
                    // the looks of three photographers, one at a time: a click on another one turns the first off, a click on the one that is on turns it off
                    let looks = [s.salgado > 0.0, s.mccullin > 0.0, s.adams > 0.0];
                    ui.horizontal(|ui| {
                        for (i, name) in ["Salgado", "McCullin", "Adams"].into_iter().enumerate() {
                            if ui.add(egui::Button::new(name).selected(looks[i]).min_size(egui::vec2(110.0, 32.0))).clicked() {
                                (s.salgado, s.mccullin, s.adams) = (0.0, 0.0, 0.0);
                                if !looks[i] { match i { 0 => s.salgado = 100.0, 1 => s.mccullin = 100.0, _ => s.adams = 100.0 } }
                                changed = true;
                            }
                        }
                    });
                    ui.label(egui::RichText::new(match looks {
                        [true, ..] => tr!("Salgado: schaduwen en middentonen zo donker als in Amazônia van Sebastião Salgado. De lichten blijven staan.", "Salgado: shadows and midtones as dark as in Sebastião Salgado's Amazônia. The highlights stay as they are."),
                        [_, true, _] => tr!("McCullin: het hele beeld veel donkerder, zoals in The Landscape van Don McCullin: zware schaduwen en middentonen, en alleen de kleine lichten blijven helder.", "McCullin: the whole picture much darker, as in Don McCullin's The Landscape: heavy shadows and midtones, and only the small lights stay bright."),
                        [_, _, true] => tr!("Adams: de afdruk van Ansel Adams, met zijn doka-werk: zachte S-curve, schaduwen open (dodge), grote lichte vlakken vastgehouden en de lucht en de randen ingebrand (burn), meer lokaal contrast. Het brandt de lucht in van de bovenkant van het beeld af.", "Adams: Ansel Adams' print with his darkroom work: a gentle S-curve, the shadows opened (dodge), large light areas held back and the sky and the edges burnt in (burn), more local contrast. The sky is burnt in from the top of the picture."),
                        _ => tr!("Kies een look: Salgado, McCullin (veel donkerder) of Adams (veel dodge en burn).", "Pick a look: Salgado, McCullin (much darker) or Adams (a lot of dodging and burning)."),
                    }).small().weak());
                    // (not down to 0: the slider would be gone while it is dragged)
                    if looks[0] { changed |= slider_d(ui, tr!("Sterkte van Salgado (%)", "Strength of Salgado (%)"), &mut s.salgado, 5.0..=100.0, 100.0); }
                    if looks[1] { changed |= slider_d(ui, tr!("Sterkte van McCullin (%)", "Strength of McCullin (%)"), &mut s.mccullin, 5.0..=100.0, 100.0); }
                    if looks[2] { changed |= slider_d(ui, tr!("Sterkte van Adams (%)", "Strength of Adams (%)"), &mut s.adams, 5.0..=100.0, 100.0); }
                    ui.add_space(8.0);
                    ui.label(tr!("Tooncurve (Tone Profile)", "Tone curve (Tone Profile)"));
                    // without a profile (saved before Multigrade was the start) it is Linear + Gamma
                    let current = tone_title(s.tone.as_deref().unwrap_or("linear_gamma"));
                    egui::ComboBox::from_id_salt("tooncurve").width(ui.available_width() - 20.0).selected_text(current).show_ui(ui, |ui| {
                        let mut family = "";
                        for n in &tones {
                            let fam = n.split('_').next().unwrap_or("");
                            if fam != family {
                                family = fam;
                                ui.separator();
                                ui.strong(match fam { "multigrade" => tr!("Multigrade: zwart-wit op fotopapier, met gradatie", "Multigrade: black and white on photo paper, with grade"), "linear" => tr!("Linear: vlak, neutraal beginpunt (zwart-wit)", "Linear: flat, neutral starting point (black and white)"), "cinematic" => tr!("Cinematic: zacht, veel highlight-scheiding", "Cinematic: soft, plenty of highlight separation"), "lab" => tr!("Lab: punchy, zoals een labscanner", "Lab: punchy, like a lab scanner"), _ => fam });
                            }
                            let chosen = s.tone.as_deref() == Some(n) || (s.gray && s.tone.is_none() && *n == "linear_gamma");
                            let title = if *n == negconvert::DEFAULT_TONE { trf!("{} (standaard)", "{} (default)", tone_title(n)) } else { tone_title(n) };
                            if ui.selectable_label(chosen, title).clicked() { s.tone = Some(n.to_string()); changed = true; }
                        }
                    });
                    ui.scope(|ui| {
                        if negconvert::paper_grade_of(s).is_some() {
                            changed |= grade_slider(ui, tr!("Gradatie (00 = zacht, 5 = hard)", "Grade (00 = soft, 5 = hard)"), &mut s.grade);
                            changed |= slider_d(ui, tr!("Zachte aanloop in de lichten (0 = zoals voorheen)", "Soft toe in the highlights (0 = as before)"), &mut s.paper_soft, 0.0..=1.0, 0.0);
                            ui.label(tr!("Echt papier loopt langzamer op uit papierwit dan het diept in het zwart. Meer geeft zachtere lichten. Zonder zwart en wit vast worden ook de schaduwen dieper en blijft de middentoon ongeveer staan; met zwart en wit vast wordt de middentoon iets lichter.", "Real paper climbs from paper white more slowly than it closes into the black. More gives gentler highlights. Without black and white fixed the shadows get deeper too and the middle tone stays about where it is; with black and white fixed the middle tone gets a little lighter."));
                            match density_range {
                                Some(range) if range > 0.0 => { ui.label(trf!("Dichtheidsbereik van dit negatief: {}. Volgens de Ilford-regel past gradatie {}.", "Density range of this negative: {}. By Ilford's rule grade {} fits.", decimals(format!("{range:.2}")), grade_name(advised_grade(range)))); }
                                Some(_) => { ui.label(tr!("Leeg negatief (geen beeld): het wordt afgedrukt als een gewoon negatief van deze film, dus zwart, zoals de filmrand.", "Blank negative (no picture): it is printed as a normal negative of this film, so black, like the film edge.")); }
                                None => {}
                            }
                        }
                    });
                    ui.scope(|ui| {
                        if negconvert::paper_gamma_of(s).is_some() { changed |= slider_d(ui, tr!("Papiergamma (1,0 = geen)", "Paper gamma (1.0 = none)"), &mut s.paper_gamma, 1.0..=2.0, 1.15); }
                        if negconvert::gamma_grade_of(s).is_some() {
                            changed |= grade_slider(ui, tr!("Gradatie (2 = zoals het is; lager zachter, hoger harder)", "Grade (2 = as it is; lower softer, higher harder)"), &mut s.gamma_grade);
                        }
                    });
                    curve_plot(ui, &negconvert::tone_curve(s, 65, density_range, grade_middle, clip_ends), hist_for_plot.as_deref().map(|v| &v[..]), plot_black, plot_white);
                    changed |= slider(ui, tr!("Belichting (Exposure)", "Exposure"), &mut s.exposure, -1.5..=1.5);
                    // (the paper takes twice as much brightness as the engine's own profiles)
                    let most = if negconvert::paper_grade_of(s).is_some() { negconvert::MAX_BRIGHTNESS } else { 50.0 };
                    changed |= slider(ui, tr!("Helderheid (Brightness)", "Brightness"), &mut s.brightness, -most..=most);
                    changed |= slider(ui, tr!("Contrast", "Contrast"), &mut s.contrast, -100.0..=100.0);
                    changed |= slider(ui, tr!("Schaduwen (Darks)", "Darks"), &mut s.darks, -50.0..=50.0);
                    // black and white: how much of the picture may clip decides the tonal range, like a darkroom print
                    changed |= slider(ui, tr!("Witclip: lichten herstellen (+) of meer afknippen (−)", "White clip: recover highlights (+) or clip more (−)"), &mut s.white_clip, -5.0..=5.0);
                    changed |= slider(ui, tr!("Zwartclip: donkerste tonen oplichten (+) of meer afknippen (−)", "Black clip: lift the darkest tones (+) or clip more (−)"), &mut s.black_clip, -5.0..=5.0);
                    changed |= slider_d(ui, tr!("Zwartniveau voor de printer (donkerste waarde, 0-255)", "Black level for the printer (darkest value, 0-255)"), &mut s.black_level, 0.0..=40.0, negconvert::DEFAULT_BLACK_LEVEL);
                    egui::CollapsingHeader::new(tr!("Meer toon-instellingen", "More tone settings")).id_salt("meer").default_open(false).show(ui, |ui| {
                            changed |= slider(ui, tr!("Lichten (Lights)", "Lights"), &mut s.lights, -50.0..=50.0);
                            changed |= slider(ui, tr!("Witten (Whites)", "Whites"), &mut s.whites, -50.0..=50.0);
                            changed |= slider(ui, tr!("Zwarten (Blacks)", "Blacks"), &mut s.blacks, -50.0..=50.0);
                            changed |= slider(ui, tr!("Lab Glow", "Lab Glow"), &mut s.glow, -100.0..=100.0);
                            changed |= slider(ui, tr!("Lab Fade", "Lab Fade"), &mut s.fade, -100.0..=100.0);
                            changed |= slider(ui, tr!("Soft Highs", "Soft Highs"), &mut s.soft_highs, 0.0..=100.0);
                            changed |= slider(ui, tr!("Soft Lows", "Soft Lows"), &mut s.soft_lows, 0.0..=100.0);
                            });
                    }
                    if on_tone && section_header(ui, &mut sections, "zones", tr!("Zones: elke zone lichter of donkerder", "Zones: each zone lighter or darker")) {
                    changed |= zone_sliders(ui, &mut s.zones, &mut zone_focus_new);
                    changed |= slider_d(ui, tr!("Veer naar de volgende zones (%)", "Feather to the next zones (%)"), &mut s.zone_feather, 0.0..=100.0, 70.0);
                    if s.zones.iter().any(|v| *v != 0.0) && ui.button(tr!("Zones terug op 0", "Zones back to 0")).clicked() { s.zones = [0.0; 11]; changed = true; }
                    }
                    if on_tone && section_header(ui, &mut sections, "effecten", tr!("Haze, texture en clarity", "Haze, texture and clarity")) {
                    { let mut on = loupe_on; if ui.checkbox(&mut on, tr!("Vergrootglas op 100 % (sleep het kader of het venster)", "Loupe at 100 % (drag the frame or the window)")).on_hover_text(tr!("Laat een stukje van het beeld op ware grootte zien (een pixel van de scan is een pixel van het scherm) en werkt het bij terwijl je een schuif van detail sleept: alleen dat stukje wordt berekend, het hele beeld volgt als je loslaat. Het stukje laat haze, de inbranding van Adams en burn & dodge weg.", "Shows a piece of the picture at full size (one pixel of the scan is one pixel of the screen) and updates it while you drag a detail slider: only that piece is worked out, the whole picture follows when you let go. The piece leaves out haze, the burning-in of Adams and burn & dodge.")).changed() { want_loupe = Some(on); } }
                    FINE_SECTION.store(true, Ordering::Relaxed);
                    changed |= slider(ui, tr!("Haze (+ haalt nevel weg, − voegt toe)", "Haze (+ removes haze, − adds it)"), &mut s.haze, -100.0..=100.0);
                    changed |= slider(ui, tr!("Texture (+ fijn detail, − gladder)", "Texture (+ fine detail, − smoother)"), &mut s.texture, -100.0..=100.0);
                    changed |= slider(ui, tr!("Clarity (+ lokaal contrast, − zachter)", "Clarity (+ local contrast, − softer)"), &mut s.clarity, -100.0..=100.0);
                    changed |= slider_d(ui, tr!("Korrel sparen bij texture en clarity (%)", "Spare grain with texture and clarity (%)"), &mut s.grain_spare, 0.0..=100.0, 0.0);
                    FINE_SECTION.store(false, Ordering::Relaxed);
                    }
                    if on_tone && section_header(ui, &mut sections, "detail", tr!("Detail: lokaal contrast en verscherpen", "Detail: local contrast and sharpening")) {
                    { let mut on = loupe_on; if ui.checkbox(&mut on, tr!("Vergrootglas op 100 % (sleep het kader of het venster)", "Loupe at 100 % (drag the frame or the window)")).on_hover_text(tr!("Laat een stukje van het beeld op ware grootte zien (een pixel van de scan is een pixel van het scherm) en werkt het bij terwijl je een schuif van detail sleept: alleen dat stukje wordt berekend, het hele beeld volgt als je loslaat. Het stukje laat haze, de inbranding van Adams en burn & dodge weg.", "Shows a piece of the picture at full size (one pixel of the scan is one pixel of the screen) and updates it while you drag a detail slider: only that piece is worked out, the whole picture follows when you let go. The piece leaves out haze, the burning-in of Adams and burn & dodge.")).changed() { want_loupe = Some(on); } }
                    FINE_SECTION.store(true, Ordering::Relaxed);
                    changed |= slider(ui, tr!("Lokaal contrast (min = zachter)", "Local contrast (minus = softer)"), &mut s.local_contrast, -100.0..=100.0);
                    changed |= slider_d(ui, tr!("Straal lokaal contrast (% van de lange zijde)", "Radius of local contrast (% of the long side)"), &mut s.local_radius, 0.1..=10.0, 1.0);
                    changed |= slider(ui, tr!("Verscherpen (%)", "Sharpening (%)"), &mut s.sharpen, 0.0..=300.0);
                    changed |= slider_d(ui, tr!("Straal verscherpen (pixels van het volle formaat)", "Sharpening radius (pixels at full size)"), &mut s.sharpen_radius, 0.3..=5.0, 1.0);
                    changed |= slider_d(ui, tr!("Detail (laag = geen halo's langs harde randen)", "Detail (low = no halos along hard edges)"), &mut s.sharpen_detail, 0.0..=100.0, 25.0);
                    changed |= slider_d(ui, tr!("Masker (vlakke delen en korrel sparen)", "Masking (spare flat areas and grain)"), &mut s.sharpen_masking, 0.0..=100.0, 0.0);
                    FINE_SECTION.store(false, Ordering::Relaxed);
                    }
                    // back to the beginning: this picture, or the whole film (asked first, and it can be undone)
                    if on_frame || on_conv {
                        ui.add_space(8.0);
                        ui.separator();
                        match &wipe_ask {
                            Some(w) => {
                                ui.label(match w {
                                    Wipe::Photo(_) => tr!("Alle instellingen van deze foto wissen? Alles gaat terug naar de beginwaarden: alle schuiven in het midden, op 0 (ook Strook van twee gaat uit).", "Clear all settings of this picture? Everything goes back to its beginning values: all sliders in the middle, at 0 (Strip of two goes off too).").to_string(),
                                    Wipe::Film => trf!("Alle instellingen van alle {n_files} negatieven en de filmbasis van deze film wissen? Alles gaat terug naar de beginwaarden: alle schuiven in het midden, op 0. Wat de film is (camera, film, ontwikkelaar, formaat...) blijft. Er komt een kopie van de bestanden in de map.", "Clear all settings of all {n_files} negatives and the film base of this film? Everything goes back to its beginning values: all sliders in the middle, at 0. What the film is (camera, film, developer...) stays. A copy of the files is made in the folder."),
                                });
                                ui.horizontal(|ui| {
                                    if ui.button(tr!("Ja, wissen", "Yes, clear")).clicked() { do_wipe = true; }
                                    if ui.button(tr!("Annuleren", "Cancel")).clicked() { cancel_wipe = true; }
                                });
                            }
                            None => {
                                ui.horizontal(|ui| {
                                    if ui.button(tr!("Instellingen van deze foto wissen", "Clear the settings of this picture")).clicked() { ask_photo = true; }
                                    if ui.button(tr!("Instellingen van de hele film wissen", "Clear the settings of the whole film")).clicked() { ask_film = true; }
                                });
                                if can_undo_wipe && ui.button(tr!("Het wissen ongedaan maken", "Undo the clearing")).clicked() { undo_wipe = true; }
                            }
                        }

                    }
                }
                if let Some(on) = want_white { self.pick_white = on; if on { (self.pick_colour, self.colour_drag) = (false, None); new_view = Some(View::Result); } }
                if let Some(on) = want_colour { (self.pick_colour, self.colour_drag) = (on, None); if on { self.pick_white = false; new_view = Some(View::Result); } }
                if let Some(on) = want_loupe { self.loupe_on = on; self.loupe_tex = None; if on { self.request_loupe_only(); } }
                self.lens_filter = lens_filter;
                self.flat_new_name = flat_new_name;
                self.flat_delete_ask = flat_delete_ask;
                if flat_dirty {
                    // one light field for the whole film, like the lens: the choice goes to every negative of the folder
                    let cur = self.settings_of().map(|s| s.flat.clone());
                    if let Some(flat) = cur { for p in self.files.clone() { self.settings.entry(p).or_default().flat = flat.clone(); } }
                    self.flat_status.clear();
                    self.last_prefetch = None;
                }
                if want_flat_delete {
                    if let Some(name) = self.settings_of().and_then(|s| s.flat.clone()) {
                        match negconvert::flatfield::delete(&name) {
                            Ok(()) => {
                                for st in self.settings.values_mut() { if st.flat.as_deref() == Some(name.as_str()) { st.flat = None; } }
                                self.flat_names = negconvert::flatfield::names();
                                self.flat_shown = None;
                                self.flat_status = trf!("Lichtveld '{name}' gewist.", "Light field '{name}' deleted.");
                                self.last_prefetch = None;
                                changed = true;
                            }
                            Err(e) => self.flat_status = e,
                        }
                    }
                }
                if want_flat_new { let c = ui.ctx().clone(); self.start_flat_new(&c); }
                if want_lens_list && self.lens_list.is_none() { self.lens_list = Some(Arc::new(lens_names())); }
                if lens_dirty {
                    // one scanning lens for the whole film: the lens settings go to every negative of the folder
                    let cur = self.settings_of().map(|s| (s.lens_on, s.lens.clone(), s.lens_ca));
                    if let Some((on, lens, ca)) = cur {
                        for p in self.files.clone() { let st = self.settings.entry(p).or_default(); st.lens_on = on; st.lens = lens.clone(); st.lens_ca = ca; }
                    }
                    self.last_prefetch = None;
                }
                if let Some(hand) = right_dirty {
                    let right = self.settings_of().is_some_and(|s| s.right);
                    set_right_for_film(&mut self.settings, &self.files, right);
                    if let (Some(c), Some(p)) = (hand, self.current().cloned()) { self.crop_undo = Some((p, c)); }
                    let n = self.files.len();
                    self.status = if right { trf!("Rechter negatief staat aan voor alle {n} negatieven van deze film.", "Right-hand negative is on for all {n} negatives of this film.") } else { trf!("Rechter negatief staat uit voor alle {n} negatieven van deze film.", "Right-hand negative is off for all {n} negatives of this film.") };
                    self.last_prefetch = None;
                }
                self.show_measure = show_measure;
                if redo_frame && self.redo_frame() { crop_changed = true; }
                if restore_crop && self.restore_crop() { crop_changed = true; }
                if want_pick { self.pick_base = true; new_view = Some(View::Scan); }
                if pend_film {
                    if let Some(b) = self.pending_base.take() {
                        self.film.film_base = Some(b);
                        if let Some(dir) = self.folder.clone() { let _ = save_film_info(&dir, &self.film); }
                        self.status = tr!("Filmbasis gekozen voor de hele film.", "Film base chosen for the whole film.").into();
                        changed = true;
                    }
                }
                if pend_here {
                    if let Some(b) = self.pending_base.take() {
                        if let Some(st) = self.settings_of() { st.film_base = Some(b); }
                        self.status = tr!("Filmbasis gekozen voor alleen dit negatief.", "Film base chosen for this negative only.").into();
                        changed = true;
                    }
                }
                if pend_drop { self.pending_base = None; changed = true; }
                if clear_own { if let Some(st) = self.settings_of() { st.film_base = None; } changed = true; }
                if want_measure { self.start_film_measure(&ctx); }
                if want_grades { self.start_grades(&ctx); }
                if ask_photo { if let Some(p) = self.current().cloned() { self.wipe_ask = Some(Wipe::Photo(p)); } }
                if ask_film { self.wipe_ask = Some(Wipe::Film); }
                if cancel_wipe { self.wipe_ask = None; }
                if do_wipe {
                    if let Some(w) = self.wipe_ask.take() {
                        // (a question about a picture that is no longer the open one is dropped)
                        if match &w { Wipe::Photo(p) => self.current() == Some(p), Wipe::Film => true } { self.wipe(w); }
                    }
                }
                if undo_wipe { self.undo_wipe(); }
                if stop_grades { self.grade_stop.store(true, std::sync::atomic::Ordering::Relaxed); self.grade_run += 1; self.grade_progress = None; self.grade_rows.clear(); self.status = tr!("Meten gestopt: er is niets veranderd.", "Measuring stopped: nothing was changed.").into(); }
                if take_grades { Self::take_grades(self); }
                if drop_grades { self.grade_proposed = None; }
                if undo_grades {
                    let n = self.grade_undo.len();
                    for (path, old) in std::mem::take(&mut self.grade_undo) { if let Some(st) = self.settings.get_mut(&path) { old.put_on(st); } }
                    self.touched();
                    self.status = trf!("Gradatie en helderheid van {n} negatieven zijn teruggezet.", "Grade and brightness of {n} negatives are put back.");
                }
                if drop_levels { self.film_levels = None; }
                if use_levels {
                    if let Some(l) = self.film_levels.take() {
                        self.film.film_base = Some(l.base);
                        if let Some(dir) = self.folder.clone() { let _ = save_film_info(&dir, &self.film); }
                        self.status = trf!("Zwart van de hele film gebruikt (uit {}).", "Black of the whole film used (from {}).", l.base_from);
                        changed = true;
                    }
                }
                if clear_base {
                    self.film.film_base = None;
                    if let Some(dir) = self.folder.clone() { let _ = save_film_info(&dir, &self.film); }
                    changed = true;
                }
                if on_export {
                ui.separator();
                self.export_options(ui);
                ui.add_space(4.0);
                if ui.add_enabled(self.batch.is_none(), egui::Button::new(if digital { tr!("Deze foto omzetten", "Convert this photo") } else { tr!("Dit negatief omzetten", "Convert this negative") })).clicked() {
                    if self.any_output() { run_one = true; } else { self.export_dialog = Some(true); }
                }
                if let Some(p) = self.current().cloned() {
                    let st = self.export_settings(self.settings.get(&p).cloned().unwrap_or_default());
                    // where it goes now: with "overwrite" off, the next free version of the names
                    let wanted = outputs_of(&p, None, &st);
                    let version = if self.overwrite { 0 } else { free_version(&wanted) };
                    for o in wanted { ui.label(trf!("Naar: {}", "To: {}", versioned(&o, version).display())); }
                }
                // the whole film, or the negatives chosen below
                ui.add_space(8.0);
                let total = self.files.len();
                let chosen = chosen_for_export(&self.files, &self.export_skip).len();
                let label = match (chosen == total, digital) {
                    (true, false) => tr!("Hele film omzetten", "Convert whole film").to_string(),
                    (true, true) => tr!("Alle foto's omzetten", "Convert all photos").to_string(),
                    (false, false) => trf!("{chosen} van de {total} negatieven omzetten", "Convert {chosen} of the {total} negatives"),
                    (false, true) => trf!("{chosen} van de {total} foto's omzetten", "Convert {chosen} of the {total} photos"),
                };
                if ui.add_enabled(self.batch.is_none() && chosen > 0, egui::Button::new(label)).clicked() { self.export_dialog = Some(false); }
                if section_header(ui, &mut sections, "export_kies", if digital { tr!("Foto's kiezen voor het omzetten en het contactvel", "Choose the photos to convert and for the contact sheet") } else { tr!("Negatieven kiezen voor het omzetten en het contactvel", "Choose the negatives to convert and for the contact sheet") }) {
                    ui.horizontal(|ui| {
                        if ui.small_button(tr!("Alles", "All")).clicked() { self.export_skip.clear(); }
                        if ui.small_button(tr!("Niets", "None")).clicked() { self.export_skip = self.files.iter().cloned().collect(); }
                        ui.label(trf!("{chosen} van {total}", "{chosen} of {total}"));
                    });
                    let files = self.files.clone();
                    egui::ScrollArea::vertical().max_height(320.0).id_salt("export_kies_lijst").show(ui, |ui| {
                        for p in &files {
                            let mut on = !self.export_skip.contains(p);
                            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                            if ui.checkbox(&mut on, name).changed() { if on { self.export_skip.remove(p); } else { self.export_skip.insert(p.clone()); } }
                        }
                    });
                }
                if section_header(ui, &mut sections, "contactvel", tr!("Contactvel om te printen", "Contact sheet to print")) { self.sheet_options(ui); }
                }
                if sections != self.sections { self.sections = sections; save_sections(&self.sections); }
            });
        });

        }
        self.zone_focus = zone_focus_new;
        if self.tab == Tab::BurnDodge { self.dodge_panel(ui, &mut changed); }
        if self.tab == Tab::Retouch { self.retouch_panel(ui, &mut changed); }
        if self.tab == Tab::Copy { self.copy_panel(ui); }

        if !matches!(self.tab, Tab::Film | Tab::Settings) { self.zone_bar(ui); }

        egui::CentralPanel::default().show(ui, |ui| {
            match self.tab {
                Tab::Film => { self.film_page(ui); return; }
                Tab::Settings => { self.settings_page(ui); return; }
                Tab::BurnDodge | Tab::Retouch | Tab::Light | Tab::Frame | Tab::Conversion | Tab::Copy | Tab::Export => {}
            }
            let avail = ui.available_size();
            if self.view == View::Scan {
                if self.scan_here().is_some() { self.scan_editor(ui); }
                else if let Some(e) = &self.preview_error { ui.centered_and_justified(|ui| { ui.colored_label(egui::Color32::from_rgb(230, 120, 100), e); }); }
            } else if self.preview.is_some() && self.preview_of.as_ref() == self.current() {
                self.result_canvas(ui, &mut changed);
            } else if let Some(e) = &self.preview_error {
                ui.centered_and_justified(|ui| { ui.colored_label(egui::Color32::from_rgb(230, 120, 100), e); });
            } else if let Some((_, tex)) = self.placeholder.as_ref().filter(|(p, _)| Some(p) == self.current()) {
                // the small picture, enlarged: blurry, but there at once while the real preview is being made
                let ts = tex.size_vec2();
                let area = ui.available_rect_before_wrap();
                let k = (area.width() / ts.x).min(area.height() / ts.y);
                let rect = egui::Rect::from_center_size(area.center(), ts * k);
                ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            } else if self.files.is_empty() {
                ui.centered_and_justified(|ui| { ui.label(tr!("Open een map met negatieven.", "Open a folder with negatives.")); });
            }
            if self.busy {
                ui.painter().text(ui.max_rect().left_top() + egui::vec2(12.0, 12.0), egui::Align2::LEFT_TOP, tr!("bezig…", "working…"), egui::FontId::proportional(15.0), ACCENT);
            }
        });

        if pick_folder {
            let (tx, c) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || { if let Some(p) = rfd::FileDialog::new().set_title(tr!("Map met negatieven", "Folder with negatives")).pick_folder() { let _ = tx.send(Msg::Folder(p)); c.request_repaint(); } });
        }
        if let Some(v) = new_view { self.set_view(v); }
        if let Some(i) = select { self.select_negative(&ctx, i); }
        // the converted result follows every change; the scan view only needs a new look when the area is set again
        // while a tone slider is dragged the picture follows it as a quick preview of a fraction of the work (not zoomed in, where it
        // would look soft); when the slider is let go the full one is asked for
        let (held, fine_held) = (SLIDER_HELD.swap(false, Ordering::Relaxed), FINE_HELD.swap(false, Ordering::Relaxed));
        let moved = std::mem::take(&mut self.simdrag_moved);
        self.follow_change(changed || moved, crop_changed, held, fine_held);
        // in the scan view a hand-made area is drawn from the settings; an automatic one is found again when what decides it changed
        // (also when nothing changed here and nothing is on its way: the area is never left unknown for good; not after a failure,
        // which would only be asked for again and again)
        let missing = matches!(self.tab, Tab::Frame | Tab::Conversion) && !self.busy && self.preview_error.is_none();
        if self.view == View::Scan && (changed || crop_changed || missing) && self.scan_area_outdated() { self.request_preview(); }
        if changed || crop_changed { self.touched(); }
        if self.dirty {
            if self.last_change.elapsed().as_secs_f32() > 0.7 { self.save_now(); } else { ctx.request_repaint_after(std::time::Duration::from_millis(300)); }
        }
        // the question what to write: always for a whole film, and for one negative when nothing is ticked
        if let Some(only_current) = self.export_dialog {
            let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            egui::Window::new(if only_current { tr!("Dit negatief omzetten", "Convert this negative") } else { tr!("Hele film omzetten", "Convert whole film") })
                .collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(&ctx, |ui| {
                    ui.label(if only_current { tr!("Wat moet er geschreven worden?", "What should be written?").to_string() } else { trf!("Wat moet er van de {} negatieven geschreven worden?", "What should be written for the {} negatives?", chosen_for_export(&self.files, &self.export_skip).len()) });
                    ui.add_space(4.0);
                    self.export_options(ui);
                    let any = self.any_output();
                    if !any { ui.colored_label(ACCENT, tr!("Kies PSD, TIFF, DNG, JPG of een combinatie.", "Choose PSD, TIFF, DNG, JPG or a combination.")); }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(any && self.batch.is_none(), egui::Button::new(tr!("Omzetten", "Convert"))).clicked() { if only_current { run_one = true; } else { run_all = true; } close = true; }
                        if ui.button(tr!("Annuleren", "Cancel")).clicked() { close = true; }
                    });
                });
            if close { self.export_dialog = None; }
        }
        if run_all { self.start_batch(&ctx, false); }
        if run_one { self.start_batch(&ctx, true); }
    }
}

/// The icon of the window: a Nikon F2 with a DP-12 finder and a 50mm f/1.4 (made by `icon/make_icon.py`), 256 x 256, RGBA.
const ICON_RGBA: &[u8] = include_bytes!("../icon-256.rgba");

fn main() -> eframe::Result {
    let start = std::env::args().nth(1).map(PathBuf::from).filter(|p| Path::new(p).is_dir());
    negconvert::set_language(negconvert::load_language());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("BWConvert").with_inner_size([1500.0, 950.0]).with_app_id("negconvert")
            .with_icon(egui::IconData { rgba: ICON_RGBA.to_vec(), width: 256, height: 256 }),
        ..Default::default()
    };
    eframe::run_native("negconvert", options, Box::new(move |cc| Ok(Box::new(App::new(cc, start.clone())))))
}

/// The header of a section of the settings panel: a line with a triangle that folds the section away or opens it again, as
/// "Meer toon-instellingen" does. `open` holds which sections are open (the ones not in it are); returns whether this one is open now,
/// so that the caller draws its content only then.
fn section_header(ui: &mut egui::Ui, open: &mut std::collections::BTreeMap<String, bool>, id: &str, title: &str) -> bool {
    let is_open = open.get(id).copied().unwrap_or(true);
    ui.separator();
    let response = egui::CollapsingHeader::new(egui::RichText::new(title).strong()).id_salt(("sectie", id)).open(Some(is_open)).show(ui, |_| {});
    if response.header_response.clicked() { open.insert(id.to_string(), !is_open); return !is_open; }
    is_open
}

/// The places for the spots of a line that is drawn: from `last` (where the previous spot lies, None at the start of the line) towards
/// `to`, one every `step`, and where the last of them lies. The first point of a line gets a spot itself.
fn stroke_points(last: Option<(f32, f32)>, to: (f32, f32), step: f32) -> (Vec<(f32, f32)>, Option<(f32, f32)>) {
    let step = step.max(1.0);
    let Some(mut at) = last else { return (vec![to], Some(to)) };
    let mut out = Vec::new();
    loop {
        let (dx, dy) = (to.0 - at.0, to.1 - at.1);
        let d = dx.hypot(dy);
        if d < step { break; }
        at = (at.0 + dx / d * step, at.1 + dy / d * step);
        out.push(at);
    }
    (out, Some(at))
}


#[cfg(test)]
mod wheel_tests {
    #[test]
    fn the_wheel_has_red_to_the_right_green_at_the_top_and_no_filter_in_the_middle() {
        let at = |x: f32, y: f32| super::wheel_at(egui::vec2(x, y), 100.0, 42.0);
        assert_eq!(at(100.0, 0.0), (0.0, 100.0));
        assert_eq!(at(0.0, -50.0), (90.0, 50.0));
        assert_eq!(at(-100.0, 0.0), (180.0, 100.0));
        assert_eq!(at(0.0, 300.0), (270.0, 100.0), "beyond the rim it stays at the rim");
        assert_eq!(at(2.0, 1.0), (42.0, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_area_is_never_taken_from_other_settings_and_a_hand_made_one_comes_first() {
        let at = |cx: f32| Crop { cx, cy: 2.0, cw: 3.0, ch: 4.0, theta: 0.0 };
        let (now, before) = (1u64, 2u64);
        assert_eq!(area_in_force(Some(at(9.0)), now, Some((Some(now), Some(at(1.0)))), Some((now, Some(at(5.0)), (100, 80)))), Some(at(9.0)));
        assert_eq!(area_in_force(None, now, Some((Some(now), Some(at(1.0)))), Some((now, Some(at(5.0)), (100, 80)))), Some(at(1.0)));
        // a preview or a scan found with other settings (the other half of a strip, say) does not count, nor the rough first look
        assert_eq!(area_in_force(None, now, Some((Some(before), Some(at(1.0)))), Some((now, Some(at(5.0)), (100, 80)))), Some(at(5.0)));
        assert_eq!(area_in_force(None, now, Some((None, Some(at(1.0)))), None), None);
        assert_eq!(area_in_force(None, now, Some((Some(before), Some(at(1.0)))), Some((before, Some(at(5.0)), (100, 80)))), None);
        assert_eq!(area_in_force(None, now, None, None), None);
        // no frame found on a scan of now: most of the scan
        assert_eq!(area_in_force(None, now, None, Some((now, None, (100, 80)))), Some(Crop { cx: 50.0, cy: 40.0, cw: 80.0, ch: 64.0, theta: 0.0 }));
    }

    #[test]
    fn the_frame_depends_on_what_shapes_it_and_not_on_tone_or_retouch() {
        let plain = Settings::default();
        for s in [Settings { right: true, ..plain.clone() }, Settings { edge: 5.0, ..plain.clone() }, Settings { format_ratio: Some(1.5), ..plain.clone() }, Settings { lens_on: !plain.lens_on, ..plain.clone() }, Settings { lens_ca: !plain.lens_ca, ..plain.clone() }, Settings { lens: Some("een lens".into()), ..plain.clone() }] {
            assert_ne!(frame_key(&s), frame_key(&plain));
        }
        for s in [Settings { exposure: 1.0, ..plain.clone() }, Settings { gamma_grade: 4.0, ..plain.clone() }, Settings { rot: 1, ..plain.clone() }, Settings { flip: !plain.flip, ..plain.clone() }, Settings { dust: Some(50.0), ..plain.clone() }] {
            assert_eq!(frame_key(&s), frame_key(&plain));
        }
    }

    #[test]
    fn an_area_that_was_hand_made_does_not_come_back_as_an_automatic_one() {
        let hand = Crop { cx: 6.0, cy: 4.0, cw: 5.0, ch: 3.0, theta: 0.0 };
        let (plain, made) = (Settings::default(), Settings { crop: Some(hand), ..Settings::default() });
        // the preview and the scan of the time it was hand-made, after it is taken away
        let then = frame_key(&made);
        assert_eq!(area_in_force(None, frame_key(&plain), Some((Some(then), Some(hand))), Some((then, Some(hand), (100, 80)))), None);
    }

    #[test]
    fn the_paper_proposed_for_a_film_follows_the_measurements_and_leaves_the_rest_alone() {
        let p = |n: &str| PathBuf::from(n);
        let on = |grade: f32| Settings { grade, ..Settings::default() };
        let settings = HashMap::from([(p("a"), on(2.0)), (p("b"), on(2.0)), (p("c"), on(2.0)), (p("d"), on(2.0)), (p("e"), Settings { tone: None, ..on(2.0) }), (p("f"), on(2.0))]);
        let m = |range: f32, median: f32| negconvert::PaperMeasure { range, median, blank: false, sky: 0.0 };
        let measures = vec![(p("a"), Ok(negconvert::PaperMeasure { sky: 0.4, ..m(1.4, 0.7) })), (p("b"), Ok(m(0.62, 0.3))), (p("c"), Ok(negconvert::PaperMeasure { range: 0.0, median: 0.0, blank: true, sky: 0.0 })), (p("d"), Ok(m(1.1, 0.55))), (p("e"), Ok(m(0.9, 0.4))), (p("f"), Err("unreadable".to_string()))];
        let r = grade_proposal(&measures, &settings);
        // a range of 1.4 asks for grade ½ and one of 0.62 for grade 4 (Ilford: R 145 and 60); both get fixed ends and a brightness that brings the
        // middle tone to middle grey; a blank negative, one on Linear + Gamma and one that could not be read keep what they have
        assert_eq!(r.changes.iter().map(|(n, _, new)| (n.clone(), new.grade, new.fixed)).collect::<Vec<_>>(), vec![(p("a"), 0.5, true), (p("b"), 4.0, true), (p("d"), 2.0, true)]);
        assert!(r.changes.iter().all(|(_, old, new)| old.brightness == 0.0 && new.brightness != 0.0 && !old.fixed));
        assert_eq!((r.right, r.blank, r.other_tone, r.failed, r.sky), (0, 1, 1, 1, 1));
        // what a negative gets is put on it, and can be put back
        let mut s = on(2.0);
        let (old, new) = (PaperLook::of(&s), r.changes[0].2);
        new.put_on(&mut s);
        assert_eq!((s.grade, s.fixed_ends, s.brightness), (0.5, true, new.brightness));
        old.put_on(&mut s);
        assert_eq!(s, on(2.0));
        // already so: nothing to propose
        let mut done = on(2.0);
        r.changes[2].2.put_on(&mut done);
        let again = grade_proposal(&[(p("d"), Ok(m(1.1, 0.55)))], &HashMap::from([(p("d"), done)]));
        assert!(again.changes.is_empty() && again.right == 1);
    }

    #[test]
    fn clearing_the_settings_goes_back_to_the_beginning_values_and_can_be_undone() {
        let hand = Crop { cx: 1.0, cy: 2.0, cw: 300.0, ch: 200.0, theta: 0.0 };
        let mut worked = Settings { right: true, crop: Some(hand), tone: None, exposure: 0.4, brightness: 12.0, grade: 3.0, fixed_ends: true, film_base: Some([0.1, 0.2, 0.3]), rot: 2, ..Settings::default() };
        worked.spots.push(Spot::new(10.0, 20.0, 40.0, 1.0));
        // a cleared picture is as a new one: every slider in the middle, nothing kept (also the strip of two, and the film base of the negative)
        let c = Settings::default();
        assert!(c.exposure == 0.0 && c.brightness == 0.0 && c.contrast == 0.0 && c.zones.iter().all(|z| *z == 0.0) && !c.right && !c.fixed_ends && c.crop.is_none() && c.spots.is_empty() && c.film_base.is_none());
        assert_ne!(worked, c);
        // put back: what the negatives had is back as it was, and a negative that had no settings has none again
        let (a, b, new) = (PathBuf::from("a.dng"), PathBuf::from("b.dng"), PathBuf::from("c.dng"));
        let mut settings = HashMap::from([(a.clone(), worked.clone()), (b.clone(), Settings { exposure: -0.3, ..Settings::default() })]);
        let before = settings.clone();
        let old = vec![(a.clone(), settings.get(&a).cloned()), (b.clone(), settings.get(&b).cloned()), (new.clone(), None)];
        settings.clear();
        settings.insert(new.clone(), Settings::default());
        put_back(&mut settings, old);
        assert_eq!(settings, before);
    }

    #[test]
    fn a_film_is_backed_up_before_it_is_cleared() {
        let dir = std::env::temp_dir().join(format!("negconvert-wis-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        back_up_film_files(&dir);
        assert!(!dir.join("negconvert-instellingen-voor-wissen.json").exists(), "nothing to copy");
        std::fs::write(negconvert::settings_file(&dir), b"eerste").expect("write");
        std::fs::write(negconvert::film_info_file(&dir), b"info").expect("write");
        back_up_film_files(&dir);
        assert_eq!(std::fs::read(dir.join("negconvert-instellingen-voor-wissen.json")).expect("copy"), b"eerste");
        assert_eq!(std::fs::read(dir.join("film-info-voor-wissen.json")).expect("copy"), b"info");
        assert_eq!(std::fs::read(negconvert::settings_file(&dir)).expect("original"), b"eerste", "the files themselves stay");
        // the copy is of the last time
        std::fs::write(negconvert::settings_file(&dir), b"tweede").expect("write");
        back_up_film_files(&dir);
        assert_eq!(std::fs::read(dir.join("negconvert-instellingen-voor-wissen.json")).expect("copy"), b"tweede");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_whole_film_is_converted_except_the_negatives_that_are_left_out() {
        let files: Vec<PathBuf> = ["a.dng", "b.dng", "c.dng"].iter().map(PathBuf::from).collect();
        let mut skip = HashSet::new();
        assert_eq!(chosen_for_export(&files, &skip).len(), 3, "none left out: all are converted");
        skip.insert(files[1].clone());
        assert_eq!(chosen_for_export(&files, &skip), vec![&files[0], &files[2]]);
        skip = files.iter().cloned().collect();
        assert!(chosen_for_export(&files, &skip).is_empty());
        // a negative that is not in the folder (any more) in the list changes nothing
        skip = HashSet::from([PathBuf::from("elders.dng")]);
        assert_eq!(chosen_for_export(&files, &skip).len(), 3);
    }

    #[test]
    fn the_right_hand_negative_is_chosen_for_the_whole_film() {
        let files = [PathBuf::from("a.dng"), PathBuf::from("b.dng"), PathBuf::from("c.dng")];
        let hand = Crop { cx: 1.0, cy: 2.0, cw: 300.0, ch: 200.0, theta: 0.0 };
        let before = Settings { crop: Some(hand), tone: None, exposure: 0.4, ..Settings::default() };
        let mut settings = std::collections::HashMap::from([(files[1].clone(), before.clone())]);
        set_right_for_film(&mut settings, &files, true);
        assert!(files.iter().all(|f| settings[f].right));
        assert_eq!(settings[&files[0]], Settings { right: true, ..Settings::default() });
        assert_eq!(settings[&files[1]], Settings { right: true, ..before.clone() }, "the rest of a negative stays as it was");
        set_right_for_film(&mut settings, &files, false);
        assert!(files.iter().all(|f| !settings[f].right));
        assert_eq!(settings[&files[1]], before);
    }

    /// A line that comes above a slider while it is being dragged does not take the drag away from it.
    #[test]
    fn a_drag_stays_on_its_slider_when_lines_appear_above_it() {
        let step = |ctx: &egui::Context, events: Vec<egui::Event>, v: &mut f32, g: &mut f32, lines: bool| {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0)));
            input.events = events;
            input.time = Some(ctx.cumulative_pass_nr() as f64 * 0.016);
            let mut at = (egui::Rect::NOTHING, egui::Rect::NOTHING);
            let _ = ctx.run_ui(input, |ui| { egui::CentralPanel::default().show_inside(ui, |ui| {
                if lines { ui.small("een regel die erbij komt"); ui.small("en nog een"); }
                let top = ui.cursor().min;
                slider_d(ui, "x", v, -10.0..=10.0, 0.0);
                let middle = ui.cursor().min;
                grade_slider(ui, "g", g);
                at = (egui::Rect::from_min_max(top, egui::pos2(900.0, middle.y)), egui::Rect::from_min_max(middle, egui::pos2(900.0, ui.cursor().min.y)));
            }); });
            at
        };
        for which in [0, 1] {
            let ctx = egui::Context::default();
            let (mut v, mut g) = (0.0f32, 2.0f32);
            let at = step(&ctx, vec![], &mut v, &mut g, false);
            let area = if which == 0 { at.0 } else { at.1 };
            let from = egui::pos2(area.min.x + 150.0, area.max.y - 18.0);
            let button = egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
            step(&ctx, vec![egui::Event::PointerMoved(from)], &mut v, &mut g, false);
            step(&ctx, vec![button], &mut v, &mut g, false);
            step(&ctx, vec![egui::Event::PointerMoved(from + egui::vec2(60.0, 0.0))], &mut v, &mut g, false);
            let (before, other) = if which == 0 { (v, g) } else { (g, v) };
            for x in [200.0, 400.0] { step(&ctx, vec![egui::Event::PointerMoved(from + egui::vec2(x, 0.0))], &mut v, &mut g, true); }
            step(&ctx, vec![], &mut v, &mut g, true);
            let (after, other_after) = if which == 0 { (v, g) } else { (g, v) };
            assert!(after > before, "slider {which}: the drag goes on ({before} to {after})");
            assert_eq!(other_after, other, "slider {which}: the other one stays");
        }
    }

    #[test]
    fn a_line_gets_a_spot_every_step_and_carries_on_where_it_stopped() {
        // the start of a line is a spot of its own
        let (first, last) = stroke_points(None, (10.0, 10.0), 12.0);
        assert_eq!(first, vec![(10.0, 10.0)]);
        // 100 pixels further: a spot every 12 pixels, on the line, the last of them where the next stretch starts
        let (pts, last) = stroke_points(last, (110.0, 10.0), 12.0);
        assert_eq!(pts.len(), 8);
        assert!(pts.iter().zip(1..).all(|(p, k)| (p.0 - (10.0 + 12.0 * k as f32)).abs() < 1e-3 && (p.1 - 10.0).abs() < 1e-3));
        // less than a step: no spot yet, and the point where the line was is kept
        let (none, same) = stroke_points(last, (last.map(|l| l.0).unwrap_or(0.0) + 5.0, 10.0), 12.0);
        assert!(none.is_empty() && same == last);
        // the same line in small moves has the same spots as in one move
        let mut at = Some((10.0f32, 10.0f32)); let mut all = Vec::new();
        for x in (20..=110).step_by(10) { let (p, e) = stroke_points(at, (x as f32, 10.0), 12.0); all.extend(p); at = e; }
        assert_eq!(all.len(), 8);
    }

    /// Runs one frame with a slider and the given pointer events; returns where the slider is.
    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, v: &mut f32, default: f32) -> egui::Rect {
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0)));
        input.events = events;
        input.time = Some(ctx.cumulative_pass_nr() as f64 * 0.016); // a click needs a clock: press and release a frame apart
        let mut rect = egui::Rect::NOTHING;
        let _ = ctx.run_ui(input, |ui| { egui::CentralPanel::default().show_inside(ui, |ui| { rect = ui.vertical(|ui| { slider_d(ui, "x", v, -10.0..=10.0, default); }).response.rect; }); });
        rect
    }

    #[test]
    fn showing_a_slider_does_not_change_a_value_beyond_its_range_and_moving_it_brings_it_inside() {
        let ctx = egui::Context::default();
        // (the helper's slider runs from -10 to 10)
        let mut v = 12.5f32;
        let area = frame(&ctx, vec![], &mut v, 0.0);
        frame(&ctx, vec![], &mut v, 0.0);
        assert_eq!(v, 12.5, "only shown");
        let at = egui::pos2(area.min.x + 150.0, area.max.y - 15.0);
        frame(&ctx, vec![egui::Event::PointerMoved(at)], &mut v, 0.0);
        frame(&ctx, vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }], &mut v, 0.0);
        frame(&ctx, vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }], &mut v, 0.0);
        assert!((-10.0..=10.0).contains(&v), "moved: {v}");
    }

    #[test]
    fn a_right_click_sets_a_slider_back_to_its_default_and_a_left_click_does_not() {
        let ctx = egui::Context::default();
        let mut v = 5.0f32;
        let area = frame(&ctx, vec![], &mut v, 0.0);
        // on the slider itself: the lower part of what the label and the slider take up, a little right of the left end
        let at = egui::pos2(area.min.x + 150.0, area.max.y - 15.0);
        // a click as a pointer makes it: arriving, pressing in one frame, letting go in the next
        let click = |ctx: &egui::Context, button: egui::PointerButton, v: &mut f32, default: f32| {
            let ev = |pressed| vec![egui::Event::PointerButton { pos: at, button, pressed, modifiers: egui::Modifiers::NONE }];
            frame(ctx, vec![egui::Event::PointerMoved(at)], v, default);
            frame(ctx, ev(true), v, default);
            frame(ctx, ev(false), v, default);
            frame(ctx, vec![], v, default);
        };
        // a left click is no reset: it puts the slider where it was clicked
        let mut probe = 5.0f32;
        click(&ctx, egui::PointerButton::Primary, &mut probe, 0.0);
        assert!(probe != 5.0 && probe != 0.0, "the click really lands on the slider: {probe}");
        click(&ctx, egui::PointerButton::Secondary, &mut v, 0.0);
        assert_eq!(v, 0.0, "right click: back to the default");
        // holding the right button down does not drag the slider along
        let mut held = 5.0f32;
        frame(&ctx, vec![egui::Event::PointerMoved(at)], &mut held, 0.0);
        frame(&ctx, vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: true, modifiers: egui::Modifiers::NONE }], &mut held, 0.0);
        assert_eq!(held, 5.0, "pressed, not yet released");
        frame(&ctx, vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: false, modifiers: egui::Modifiers::NONE }], &mut held, 0.0);
        // a default outside the range goes to the nearest end
        let mut g = 1.7f32;
        click(&ctx, egui::PointerButton::Secondary, &mut g, 33.0);
        assert_eq!(g, 10.0, "a default beyond the range goes to its end");
        let mut h = -4.0f32;
        click(&ctx, egui::PointerButton::Secondary, &mut h, 3.5);
        assert_eq!(h, 3.5, "a default of 3.5");
    }

    #[test]
    fn a_click_on_the_header_of_a_section_folds_it_and_a_second_one_opens_it_again() {
        let ctx = egui::Context::default();
        let (open, shown) = (std::cell::RefCell::new(std::collections::BTreeMap::new()), std::cell::Cell::new(true));
        let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0)));
        let step = |events: Vec<egui::Event>| {
            let _ = ctx.run_ui(egui::RawInput { events, screen_rect: screen, ..Default::default() }, |ui| { shown.set(section_header(ui, &mut open.borrow_mut(), "voorbeeld", "Titel")); });
        };
        // a click: the pointer moves onto the header and presses, and in the next frame lets go
        let at = egui::pos2(50.0, 22.0);
        let button = |pressed: bool| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let click = || { step(vec![egui::Event::PointerMoved(at)]); step(vec![button(true)]); step(vec![button(false)]); };
        step(vec![]);
        assert!(shown.get() && open.borrow().is_empty(), "open at first, and nothing recorded until it is touched");
        click();
        assert_eq!(open.borrow().get("voorbeeld"), Some(&false), "a click folds the section");
        step(vec![]);
        assert!(!shown.get(), "and its content is not drawn");
        click();
        assert_eq!(open.borrow().get("voorbeeld"), Some(&true), "a second click opens it again");
        step(vec![]);
        assert!(shown.get());
    }

    // ---- the help pages

    fn help_file(name: &str) -> &'static str { HELP_FILES.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("{name} is not built in")).1 }

    /// The addresses in `href="..."` of a page.
    fn links_in(page: &str) -> Vec<String> { page.split("href=\"").skip(1).filter_map(|t| t.split('"').next()).map(str::to_string).collect() }

    /// A link as a file name in the help: relative to the folder of the page it is in, with `..` taken out.
    fn resolved(page: &str, link: &str) -> String {
        let mut parts: Vec<&str> = page.split('/').collect();
        parts.pop();
        for part in link.split('/') { if part == ".." { parts.pop(); } else { parts.push(part); } }
        parts.join("/")
    }

    #[test]
    fn the_help_has_a_start_page_and_a_page_for_every_tab_in_both_languages() {
        for (lang, english) in [("nl", false), ("en", true)] {
            let index = help_file(&format!("{lang}/index.html"));
            assert!(index.contains(&format!("<html lang=\"{lang}\">")));
            assert!(index.contains("href=\"general.html\""), "the start page leads to the general page ({lang})");
            for tab in Tab::ALL {
                let name = format!("{lang}/{}.html", tab.help_page());
                let page = help_file(&name);
                let title = tab.label_in(english).replace('&', "&amp;");
                assert!(page.contains(&format!("<h1>{title}</h1>")), "{name} is about the tab '{title}'");
                assert!(index.contains(&format!("href=\"{}.html\"", tab.help_page())), "the start page of {lang} leads to {name}");
            }
        }
    }

    #[test]
    fn every_link_in_the_help_leads_to_a_page_that_is_built_in_and_no_markup_is_left_over() {
        let names: HashSet<&str> = HELP_FILES.iter().map(|(n, _)| *n).collect();
        assert_eq!(names.len(), HELP_FILES.len(), "a page is built in twice");
        for (name, content) in HELP_FILES {
            assert!(content.len() > 200, "{name} is empty");
            if !name.ends_with(".html") { continue; }
            for link in links_in(content) {
                if link.starts_with("http") || link.starts_with('#') { continue; }
                let target = resolved(name, &link);
                assert!(names.contains(target.as_str()), "{name} links to {link}, which is not there");
            }
            for leftover in ["[[", "]]", "**", "`"] { assert!(!content.contains(leftover), "{name} has '{leftover}' left from the markup"); }
        }
    }

    #[test]
    fn the_help_that_is_built_in_is_all_the_help_there_is_and_both_languages_have_the_same_pages() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("help");
        let mut on_disk: HashSet<String> = HashSet::new();
        for dir in ["nl", "en"] {
            for entry in std::fs::read_dir(root.join(dir)).expect("the folder help/nl and help/en are there").flatten() {
                on_disk.insert(format!("{dir}/{}", entry.file_name().to_string_lossy()));
            }
        }
        on_disk.insert("stijl.css".to_string());
        let built_in: HashSet<String> = HELP_FILES.iter().map(|(n, _)| n.to_string()).collect();
        assert_eq!(on_disk, built_in, "the list HELP_FILES and the files in the folder help differ");
        for (name, content) in HELP_FILES { assert_eq!(std::fs::read_to_string(root.join(name)).unwrap(), *content, "{name}"); }
        for (name, _) in HELP_FILES { if let Some(rest) = name.strip_prefix("nl/") { assert!(built_in.contains(&format!("en/{rest}")), "{rest} is not in English"); } }
    }

    #[test]
    fn the_help_is_written_to_a_folder_and_the_start_page_in_the_language_is_given() {
        let dir = std::env::temp_dir().join(format!("negconvert-help-test-{}", std::process::id()));
        let nl = write_help(&dir, false, "index").unwrap();
        assert_eq!(nl, dir.join("nl").join("index.html"));
        assert_eq!(write_help(&dir, true, "light").unwrap(), dir.join("en").join("light.html"));
        // every tab has a page to open with F1, in both languages
        for tab in Tab::ALL { for english in [false, true] { assert!(write_help(&dir, english, tab.help_page()).unwrap().is_file(), "{}", tab.help_page()); } }
        for (name, content) in HELP_FILES { assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), *content, "{name}"); }
        // a page that was changed or taken away is put back
        std::fs::write(dir.join("nl").join("film.html"), "x").unwrap();
        std::fs::write(dir.join("stijl.css"), "").unwrap();
        write_help(&dir, false, "index").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("nl").join("film.html")).unwrap(), help_file("nl/film.html"));
        assert_eq!(std::fs::read_to_string(dir.join("stijl.css")).unwrap(), help_file("stijl.css"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod strip_tests {
    use super::*;

    /// A strip of 40 pictures of 150 x 100 points in a window of 600 x 200, the pointer on it. Every entry of `wheel` is one frame; a
    /// non-zero entry turns the wheel by that many points in that frame. After the last one, a few quiet frames let egui's smoothing finish.
    /// Gives, for each entry, how far the strip has scrolled to the right (points) once it has come to rest. The pointer is on the pictures
    /// themselves (not on a scroll bar).
    fn offsets(wheel: &[egui::Vec2], with_strip_scroll: bool) -> Vec<f32> {
        let ctx = egui::Context::default();
        let mut offset = 0.0;
        let mut seen = Vec::new();
        let mut t = 0.0;
        let mut frame = |events: Vec<egui::Event>, offset: &mut f32| {
            t += 0.016;
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 200.0))), time: Some(t), events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                let area = if with_strip_scroll { strip_scroll(ui) } else { egui::ScrollArea::horizontal() };
                area.id_salt("strip").show(ui, |ui| {
                    ui.horizontal(|ui| for i in 0..40 { let r = ui.add_sized([150.0, 100.0], egui::Button::new("x")); if i == 0 { *offset = r.rect.min.x; } });
                });
            }).drop_without_applying_deltas();
        };
        frame(vec![egui::Event::PointerMoved(egui::pos2(300.0, 50.0))], &mut offset);
        let start = offset;
        for w in wheel {
            if *w != egui::Vec2::ZERO {
                let e = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: *w, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE };
                frame(vec![e], &mut offset);
            }
            for _ in 0..40 { frame(Vec::new(), &mut offset); }
            seen.push(start - offset); // how far the first picture has gone to the left, so how far the strip has gone to the right
        }
        seen
    }

    #[test]
    fn the_wheel_scrolls_the_strip_sideways() {
        // down: to the right; up: back to the left
        let down = egui::vec2(0.0, -120.0);
        let up = egui::vec2(0.0, 120.0);
        let o = offsets(&[down, down, up], true);
        assert!(o[0] > 0.0, "down should go to the right: {o:?}");
        assert!(o[1] > o[0], "down again should go further: {o:?}");
        assert!(o[2] < o[1], "up should go back to the left: {o:?}");
    }

    #[test]
    fn without_the_setting_the_wheel_does_nothing_here() {
        // why strip_scroll exists: a plain horizontal scroll area only follows the wheel with Shift held
        assert_eq!(offsets(&[egui::vec2(0.0, -120.0)], false)[0], 0.0);
    }

    #[test]
    fn the_strip_does_not_scroll_before_the_wheel_is_turned() {
        let o = offsets(&[egui::Vec2::ZERO], true);
        assert_eq!(o[0], 0.0);
    }
}
