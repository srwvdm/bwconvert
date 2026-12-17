//! A contact sheet of a folder to print: every negative or photo as it converts with its own settings (frame, paper, burn and dodge and
//! all), small and side by side on A4 or A3 at 300 dpi, with the file names under them and what is known of the film above. Written as a
//! PDF with one grey JPEG per page.
//!
//! The pictures are made from a scan reduced to about 2400 pixels, which is plenty for a picture a few centimetres wide and several times
//! quicker than a full conversion.

use crate::digitaal::Shots;
use crate::{Crop, FilmInfo, Settings};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SheetPaper {
    #[default]
    A4,
    A3,
}

impl SheetPaper {
    pub const ALL: [SheetPaper; 2] = [Self::A4, Self::A3];
    pub fn label(self) -> &'static str { match self { Self::A4 => "A4", Self::A3 => "A3" } }
    /// The page in pixels at 300 dpi, upright.
    fn pixels(self) -> (usize, usize) { match self { Self::A4 => (2480, 3508), Self::A3 => (3508, 4961) } }
    /// The page in PDF points.
    fn points(self) -> (f32, f32) { match self { Self::A4 => (595.28, 841.89), Self::A3 => (841.89, 1190.55) } }
}

#[derive(Clone, Copy, Debug)]
pub struct SheetOptions {
    pub paper: SheetPaper,
    /// Pictures side by side.
    pub columns: usize,
    /// The file name under every picture.
    pub names: bool,
}

impl Default for SheetOptions {
    fn default() -> Self { Self { paper: SheetPaper::A4, columns: 6, names: true } }
}

/// Where the sheet of a folder goes when nothing else is said: `contactvel/` in the folder, under a name that is still free.
pub fn sheet_path(dir: &Path, paper: SheetPaper) -> PathBuf {
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("film");
    let plain = dir.join(tr!("contactvel", "contactsheet")).join(format!("{name}-{}-{}.pdf", tr!("contactvel", "contactsheet"), paper.label()));
    let version = crate::free_version(std::slice::from_ref(&plain));
    crate::versioned(&plain, version)
}

/// The settings a negative or photo of a folder converts with when nothing is open in a window: what was saved for it, with what holds
/// for its film put in.
pub fn settings_for(path: &Path) -> Settings {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let info = crate::load_film_info(dir);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let mut s = crate::load_settings(dir).remove(name).unwrap_or_else(|| if info.digitaal { crate::digitaal::default_settings() } else { Settings::default() });
    s.digital = info.digitaal;
    if s.digital { (s.film_base, s.format_ratio) = (None, None); } else {
        s.film_base = s.film_base.or(info.film_base);
        s.format_ratio = crate::format_ratio(&info.formaat);
    }
    s
}

/// The settings for a scan made `f` times smaller: everything that is kept in scan pixels shrinks with it, and what works on single
/// pixels (dust, hairs, sharpening) is left out.
fn scaled(s: &Settings, f: f32) -> Settings {
    let k = 1.0 / f;
    let mut d = s.clone();
    d.crop = d.crop.map(|c| Crop { cx: c.cx * k, cy: c.cy * k, cw: c.cw * k, ch: c.ch * k, theta: c.theta });
    d.spots = d.spots.iter().map(|spot| { let mut m = spot.mapped(|x, y| (x * k, y * k)); m.r = spot.r * k; m }).collect();
    for region in &mut d.dodge {
        for line in region.strokes.iter_mut().chain(region.cuts.iter_mut()) { for p in line { *p = [p[0] * k, p[1] * k]; } }
        for stroke in &mut region.paint {
            stroke.r *= k;
            for p in &mut stroke.pts { *p = [p[0] * k, p[1] * k]; }
        }
    }
    (d.dust, d.hair, d.sharpen) = (None, None, 0.0);
    d
}

struct Picture { w: usize, h: usize, grey: Vec<u8> }

/// One negative or photo, converted small and made to fit in `bw` x `bh` pixels.
fn picture(path: &Path, s: &Settings, bw: usize, bh: usize) -> Result<Picture, String> {
    let scan = if s.digital { crate::digitaal::load(path)? } else { crate::load(path)? };
    let f = scan.w.max(scan.h).div_ceil(2400).max(1);
    let mut small = crate::shrink_scan(&scan, f);
    drop(scan);
    crate::apply_lens(&mut small, s);
    crate::apply_flat(&mut small, s);
    let d = scaled(s, f as f32);
    let cut = crate::cutout(&small, &d)?;
    let pos = crate::render(&cut, &d, None)?;
    let grey: Vec<u8> = pos.px.iter().map(|c| ((c[0] as u32 * 54 + c[1] as u32 * 183 + c[2] as u32 * 19) / (256 * 257)) as u8).collect();
    Ok(fit(&grey, pos.w, pos.h, bw, bh))
}

/// Makes a grey picture smaller until it fits in `bw` x `bh`, averaging the pixels that come together.
fn fit(grey: &[u8], w: usize, h: usize, bw: usize, bh: usize) -> Picture {
    let k = (bw as f64 / w as f64).min(bh as f64 / h as f64).min(1.0);
    let (ow, oh) = (((w as f64 * k) as usize).max(1), ((h as f64 * k) as usize).max(1));
    let mut out = Vec::with_capacity(ow * oh);
    for y in 0..oh {
        let (y0, y1) = (y * h / oh, ((y + 1) * h / oh).max(y * h / oh + 1));
        for x in 0..ow {
            let (x0, x1) = (x * w / ow, ((x + 1) * w / ow).max(x * w / ow + 1));
            let mut sum = 0u32;
            for yy in y0..y1 { for xx in x0..x1 { sum += grey[yy * w + xx] as u32; } }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            out.push(((sum + n / 2) / n) as u8);
        }
    }
    Picture { w: ow, h: oh, grey: out }
}

/// Where everything goes on a page, in pixels.
#[derive(Debug)]
struct Layout { page_w: usize, page_h: usize, margin: usize, top: usize, gap: usize, columns: usize, rows: usize, box_w: usize, box_h: usize, caption: usize }

fn layout(o: &SheetOptions) -> Layout {
    let (page_w, page_h) = o.paper.pixels();
    let (margin, gap, header) = (118, 24, 136);
    let columns = o.columns.clamp(2, 12);
    let box_w = (page_w - 2 * margin - (columns - 1) * gap) / columns;
    let box_h = box_w * 84 / 100;
    let caption = if o.names { 40 } else { 8 };
    let top = margin + header;
    let rows = ((page_h - top - margin + gap) / (box_h + caption + gap)).max(1);
    Layout { page_w, page_h, margin, top, gap, columns, rows, box_w, box_h, caption }
}

struct Page { w: usize, h: usize, grey: Vec<u8> }

impl Page {
    fn text_width(font: &FontRef, size: f32, text: &str) -> f32 {
        let f = font.as_scaled(PxScale::from(size));
        let (mut x, mut last) = (0.0, None);
        for c in text.chars() {
            let id = f.glyph_id(c);
            if let Some(prev) = last { x += f.kern(prev, id); }
            x += f.h_advance(id);
            last = Some(id);
        }
        x
    }

    /// Black text with its top left corner at (x, y).
    fn text(&mut self, font: &FontRef, size: f32, x: f32, y: f32, text: &str, ink: u8) {
        let f = font.as_scaled(PxScale::from(size));
        let (mut at, mut last) = (x, None);
        for c in text.chars() {
            let mut g = f.scaled_glyph(c);
            if let Some(prev) = last { at += f.kern(prev, g.id); }
            g.position = ab_glyph::point(at, y + f.ascent());
            at += f.h_advance(g.id);
            last = Some(g.id);
            let Some(outline) = font.outline_glyph(g) else { continue };
            let b = outline.px_bounds();
            outline.draw(|gx, gy, cover| {
                let (px, py) = (b.min.x as i64 + gx as i64, b.min.y as i64 + gy as i64);
                if px < 0 || py < 0 || px >= self.w as i64 || py >= self.h as i64 { return; }
                let p = &mut self.grey[py as usize * self.w + px as usize];
                let a = cover.clamp(0.0, 1.0);
                *p = (*p as f32 * (1.0 - a) + ink as f32 * a).round() as u8;
            });
        }
    }

    fn put(&mut self, pic: &Picture, x: usize, y: usize) {
        for row in 0..pic.h { self.grey[(y + row) * self.w + x..(y + row) * self.w + x + pic.w].copy_from_slice(&pic.grey[row * pic.w..(row + 1) * pic.w]); }
    }

    /// A thin line around a picture, so that a light sky does not run into the paper.
    fn border(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let ink = 170;
        for t in 1..=2usize {
            let (x0, y0, x1, y1) = (x - t, y - t, x + w + t - 1, y + h + t - 1);
            for xx in x0..=x1 { self.grey[y0 * self.w + xx] = ink; self.grey[y1 * self.w + xx] = ink; }
            for yy in y0..=y1 { self.grey[yy * self.w + x0] = ink; self.grey[yy * self.w + x1] = ink; }
        }
    }
}

/// `text`, shortened at the front until it fits in `width` (the end of a file name is what tells them apart).
fn shortened(font: &FontRef, size: f32, text: &str, width: f32) -> String {
    if Page::text_width(font, size, text) <= width { return text.to_string(); }
    let chars: Vec<char> = text.chars().collect();
    for skip in 1..chars.len() {
        let t: String = std::iter::once('…').chain(chars[skip..].iter().copied()).collect();
        if Page::text_width(font, size, &t) <= width { return t; }
    }
    String::new()
}

/// What stands above the pictures: the folder, and what is known about the film. For digital photos that is what the photos say
/// themselves (`shots`), unless something else was filled in.
fn heading(dir: &Path, info: &FilmInfo, shots: &Shots) -> (String, String) {
    let part = |p: Option<&Path>| p.and_then(|p| p.file_name()).and_then(|n| n.to_str()).unwrap_or("").to_string();
    let (parent, name) = (part(dir.parent()), part(Some(dir)));
    let title = if parent.is_empty() { name } else { format!("{parent}  /  {name}") };
    let join = |a: &str, b: &str| [a.trim(), b.trim()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
    let mut parts: Vec<String> = if info.digitaal {
        let or = |own: &str, read: &str| if own.trim().is_empty() { read.to_string() } else { own.to_string() };
        vec![or(&info.camera, &shots.camera), shots.lens.clone(), or(&info.datum, &shots.date)]
    } else {
        let temp = if info.temperatuur.trim().is_empty() { String::new() } else { format!("{} °C", info.temperatuur.trim()) };
        let time = if info.tijd.trim().is_empty() { String::new() } else { format!("{} min", info.tijd.trim()) };
        vec![info.camera.clone(), info.film.clone(), info.formaat.clone(), info.datum.clone(), join(&info.ontwikkelaar, &info.verdunning), temp, time, info.methode.clone()]
    };
    parts.retain(|p| !p.trim().is_empty());
    (title, parts.iter().map(|p| p.trim()).collect::<Vec<_>>().join("  ·  "))
}

/// Makes the contact sheet of `items` (file and the settings it converts with) and writes it as a PDF to `out`. `progress` hears how many
/// pictures are done. Returns a line per picture that could not be made (its place stays empty).
pub fn make(dir: &Path, items: &[(PathBuf, Settings)], o: &SheetOptions, out: &Path, stop: &AtomicBool, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<Vec<String>, String> {
    if items.is_empty() { return Err(tr!("er is niets om op het contactvel te zetten", "there is nothing to put on the contact sheet").into()); }
    let font = FontRef::try_from_slice(include_bytes!("contactvel-letter.ttf")).map_err(|e| e.to_string())?;
    let l = layout(o);
    let info = crate::load_film_info(dir);
    let pictures: Mutex<Vec<Option<Result<Picture, String>>>> = Mutex::new(items.iter().map(|_| None).collect());
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    // two at a time: reading a raw is partly one thread's work, and more would ask for a lot of memory
    std::thread::scope(|sc| {
        for _ in 0..2.min(items.len()) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() || stop.load(Ordering::Relaxed) { break; }
                let (path, s) = &items[i];
                let made = std::panic::catch_unwind(|| {
                    crate::flatfield::set_film_dir(path.parent());
                    picture(path, s, l.box_w - 4, l.box_h - 4)
                }).unwrap_or_else(|_| Err(tr!("onverwachte fout", "unexpected error").into()));
                if let Ok(mut all) = pictures.lock() { all[i] = Some(made); }
                progress(done.fetch_add(1, Ordering::Relaxed) + 1, items.len());
            });
        }
    });
    if stop.load(Ordering::Relaxed) { return Err(tr!("gestopt: er is geen contactvel geschreven", "stopped: no contact sheet was written").into()); }
    let pictures = pictures.into_inner().map_err(|e| e.to_string())?;
    let per_page = l.columns * l.rows;
    let n_pages = items.len().div_ceil(per_page);
    let shots = if info.digitaal { let read: Vec<_> = items.iter().map(|(p, _)| crate::digitaal::shot_of(p)).collect(); crate::digitaal::together(&read) } else { Shots::default() };
    let (title, about) = heading(dir, &info, &shots);
    let mut errors = Vec::new();
    let mut pages: Vec<Vec<u8>> = Vec::new();
    for (p, chunk) in pictures.chunks(per_page).enumerate() {
        let mut page = Page { w: l.page_w, h: l.page_h, grey: vec![255; l.page_w * l.page_h] };
        let room = (l.page_w - 2 * l.margin) as f32;
        let count = if info.digitaal { trf!("{} foto's", "{} photos", items.len()) } else { trf!("{} negatieven", "{} negatives", items.len()) };
        let right = if n_pages > 1 { format!("{count}  ·  {} / {n_pages}", p + 1) } else { count };
        let right_w = Page::text_width(&font, 30.0, &right);
        page.text(&font, 30.0, l.margin as f32 + room - right_w, l.margin as f32 + 18.0, &right, 90);
        page.text(&font, 50.0, l.margin as f32, l.margin as f32, &shortened(&font, 50.0, &title, room - right_w - 40.0), 0);
        if !about.is_empty() { page.text(&font, 32.0, l.margin as f32, l.margin as f32 + 70.0, &shortened(&font, 32.0, &about, room), 60); }
        for (slot, made) in chunk.iter().enumerate() {
            let index = p * per_page + slot;
            let (col, row) = (slot % l.columns, slot / l.columns);
            let (x, y) = (l.margin + col * (l.box_w + l.gap), l.top + row * (l.box_h + l.caption + l.gap));
            let name = items[index].0.file_stem().and_then(|n| n.to_str()).unwrap_or("?").to_string();
            match made {
                Some(Ok(pic)) => {
                    let (px, py) = (x + (l.box_w - pic.w) / 2, y + (l.box_h - pic.h) / 2);
                    page.put(pic, px, py);
                    page.border(px, py, pic.w, pic.h);
                }
                Some(Err(e)) => errors.push(format!("{name}: {e}")),
                None => errors.push(name.clone()),
            }
            if o.names {
                let t = shortened(&font, 26.0, &name, l.box_w as f32);
                let tw = Page::text_width(&font, 26.0, &t);
                page.text(&font, 26.0, x as f32 + (l.box_w as f32 - tw) / 2.0, (y + l.box_h + 4) as f32, &t, 40);
            }
        }
        let mut jpeg = Vec::new();
        jpeg_encoder::Encoder::new(&mut jpeg, 92).encode(&page.grey, l.page_w as u16, l.page_h as u16, jpeg_encoder::ColorType::Luma).map_err(|e| trf!("jpeg schrijven mislukt: {e}", "writing the jpeg failed: {e}"))?;
        pages.push(jpeg);
    }
    if errors.len() == items.len() { return Err(errors.join("\n")); }
    let bytes = pdf(&pages, o.paper.pixels(), o.paper.points());
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) { std::fs::create_dir_all(parent).map_err(|e| trf!("map {} maken mislukt: {e}", "making the folder {} failed: {e}", parent.display()))?; }
    let tmp = out.with_extension("pdf.tmp");
    std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, out)).map_err(|e| trf!("contactvel schrijven mislukt: {e}", "writing the contact sheet failed: {e}"))?;
    Ok(errors)
}

/// A PDF with one full-page grey JPEG per page.
fn pdf(pages: &[Vec<u8>], (w, h): (usize, usize), (pw, ph): (f32, f32)) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    let mut object = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    let stream = |dict: String, data: &[u8]| -> Vec<u8> {
        let mut b = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        b.extend_from_slice(data);
        b.extend_from_slice(b"\nendstream");
        b
    };
    object(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids = (0..pages.len()).map(|i| format!("{} 0 R", 3 + i * 3)).collect::<Vec<_>>().join(" ");
    object(&mut out, format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).as_bytes());
    for (i, jpeg) in pages.iter().enumerate() {
        let first = 3 + i * 3;
        object(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>", first + 2, first + 1).as_bytes());
        object(&mut out, &stream(String::new(), format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /Im0 Do Q").as_bytes()));
        object(&mut out, &stream(format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode"), jpeg));
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets { out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes()); }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_of_36_fits_on_one_a4() {
        let l = layout(&SheetOptions::default());
        assert!(l.columns * l.rows >= 36, "{l:?}");
        let l = layout(&SheetOptions { paper: SheetPaper::A3, ..SheetOptions::default() });
        assert!(l.columns * l.rows >= 36, "{l:?}");
    }

    #[test]
    fn everything_stays_on_the_page() {
        for paper in SheetPaper::ALL {
            for columns in 2..=12 {
                for names in [false, true] {
                    let l = layout(&SheetOptions { paper, columns, names });
                    assert!(l.margin + l.columns * l.box_w + (l.columns - 1) * l.gap <= l.page_w - l.margin);
                    assert!(l.top + l.rows * (l.box_h + l.caption) + (l.rows - 1) * l.gap <= l.page_h - l.margin, "{l:?}");
                }
            }
        }
    }

    #[test]
    fn a_picture_is_fitted_in_its_box_whichever_way_it_stands() {
        for (w, h) in [(600, 400), (400, 600), (500, 500)] {
            let p = fit(&vec![100; w * h], w, h, 300, 250);
            assert!(p.w <= 300 && p.h <= 250 && p.grey.len() == p.w * p.h && p.grey.iter().all(|v| *v == 100));
        }
    }

    #[test]
    fn what_is_kept_in_scan_pixels_shrinks_with_the_scan() {
        let mut region = crate::Region::default();
        region.strokes = vec![vec![[400.0, 200.0]]];
        region.paint = vec![crate::dodge::Paint { add: true, r: 80.0, pts: vec![[40.0, 120.0]], at: 0, opacity: 1.0, hardness: 0.5 }];
        let s = Settings { crop: Some(Crop { cx: 400.0, cy: 800.0, cw: 1200.0, ch: 800.0, theta: 0.1 }), spots: vec![crate::Spot::new(100.0, 200.0, 12.0, 1.0)], dodge: vec![region], dust: Some(40.0), sharpen: 80.0, ..Settings::default() };
        let d = scaled(&s, 4.0);
        assert_eq!(d.crop, Some(Crop { cx: 100.0, cy: 200.0, cw: 300.0, ch: 200.0, theta: 0.1 }));
        assert_eq!((d.spots[0].x, d.spots[0].y, d.spots[0].r), (25.0, 50.0, 3.0));
        assert_eq!((d.dodge[0].strokes[0][0], d.dodge[0].paint[0].r, d.dodge[0].paint[0].pts[0]), ([100.0, 50.0], 20.0, [10.0, 30.0]));
        assert_eq!((d.dust, d.sharpen), (None, 0.0));
    }

    #[test]
    fn the_pdf_points_at_its_own_parts() {
        let bytes = pdf(&[vec![1, 2, 3], vec![4, 5]], (10, 20), (595.28, 841.89));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Count 2") && text.contains("/Kids [3 0 R 6 0 R]") && text.ends_with("%%EOF\n"));
        let xref: usize = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(bytes[xref..].starts_with(b"xref\n0 9\n"));
        let first: usize = String::from_utf8_lossy(&bytes[xref..]).lines().nth(3).unwrap()[..10].parse().unwrap();
        assert!(bytes[first..].starts_with(b"1 0 obj"));
    }

    #[test]
    fn the_heading_says_what_is_known_and_no_more() {
        let info = FilmInfo { camera: "Mamiya RB67".into(), film: "HP5+".into(), ontwikkelaar: "D-76".into(), verdunning: "1+1".into(), tijd: "9:30".into(), ..FilmInfo::default() };
        let none = Shots::default();
        assert_eq!(heading(Path::new("/x/Map_4/Page_1"), &info, &none), ("Map_4  /  Page_1".to_string(), "Mamiya RB67  ·  HP5+  ·  D-76 1+1  ·  9:30 min".to_string()));
        assert_eq!(heading(Path::new("/x/Map_4/Page_1"), &FilmInfo::default(), &none).1, "");
        let read = Shots { camera: "Sony A7CR".into(), lens: "FE 90mm F2.8 Macro G OSS".into(), date: "8 maart 2026".into() };
        let digital = FilmInfo { digitaal: true, ..FilmInfo::default() };
        assert_eq!(heading(Path::new("/x/03/08"), &digital, &read).1, "Sony A7CR  ·  FE 90mm F2.8 Macro G OSS  ·  8 maart 2026");
        assert_eq!(heading(Path::new("/x/03/08"), &FilmInfo { datum: "maart 2026".into(), ..digital }, &read).1, "Sony A7CR  ·  FE 90mm F2.8 Macro G OSS  ·  maart 2026");
    }
}
