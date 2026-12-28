//! Web pages as designs: a local `.html` file and the style sheets and pictures next to it become frames,
//! texts and pictures. No script runs and nothing is loaded from the network. What is left out is counted
//! and said in plain words.

mod build;
mod css;
mod dom;
mod style;
mod tailwind;
mod values;

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use vds_doc::{ImageBytes, Vec2};

use crate::figma::{Imported, converted, missing_families};
use crate::file::{self, FileError};
use crate::ops::{MAX_SVG_BYTES, check_image};

/// File name endings [`load`] reads.
pub const EXTENSIONS: [&str; 2] = ["html", "htm"];
pub const WIDTH: f32 = 1440.;
pub const MIN_WIDTH: f32 = 200.;
pub const MAX_WIDTH: f32 = 4000.;

const MAX_HTML: u64 = 8 << 20;
const MAX_CSS: u64 = 8 << 20;
const MAX_ELEMENTS: usize = 20_000;
const MAX_LAYERS: usize = 30_000;
const MAX_DEPTH: usize = 60;
const MAX_RULES: usize = 60_000;
const MAX_FILES: usize = 2000;
const MAX_PICTURES: usize = 160 << 20;
const STACK: usize = 128 << 20;

#[derive(Debug, thiserror::Error)]
pub enum HtmlError {
    #[error("That page is larger than 8 MB.")]
    TooLarge,
    #[error("There is nothing on that page that can be shown.")]
    Empty,
    #[error("That page cannot be read: {0}.")]
    Damaged(String),
    #[error(transparent)]
    File(#[from] FileError),
}

/// Whether [`load`] is meant for this file, by its ending.
pub fn is_html(path: &Path) -> bool {
    path.extension().is_some_and(|x| EXTENSIONS.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// Reads a page as it looks in a window of this width. The document is named after the file.
/// Takes up to seconds, so call it away from the window's thread.
pub fn load(path: &Path, width: f32) -> Result<Imported, HtmlError> {
    let info = std::fs::metadata(path).map_err(FileError::read)?;
    if !info.is_file() {
        return Err(FileError::NotAFile.into());
    }
    if info.len() > MAX_HTML {
        return Err(HtmlError::TooLarge);
    }
    let bytes = std::fs::read(path).map_err(FileError::read)?;
    let real = path.canonicalize().map_err(FileError::read)?;
    let folder = real.parent().map(Path::to_path_buf);
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    import(&bytes, &name, folder, width)
}

/// Turns the text of a page into a document. Files are only read inside `folder`, and none without one.
pub fn import(html: &[u8], name: &str, folder: Option<PathBuf>, width: f32) -> Result<Imported, HtmlError> {
    if html.len() as u64 > MAX_HTML {
        return Err(HtmlError::TooLarge);
    }
    let html = text_of(html);
    let width = if width.is_finite() { width.clamp(MIN_WIDTH, MAX_WIDTH) } else { WIDTH };
    let work = || read(&html, name, folder, width);
    // Boxes in boxes are calls in calls, and a stray panic must not end the app.
    std::thread::scope(|s| {
        let thread = std::thread::Builder::new().name("html import".into()).stack_size(STACK).spawn_scoped(s, work);
        thread.ok().and_then(|t| t.join().ok()).unwrap_or_else(|| Err(HtmlError::Damaged("its content is not understood".into())))
    })
}

fn text_of(bytes: &[u8]) -> String {
    let utf16 = |big: bool| {
        let unit = |c: &[u8; 2]| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) };
        String::from_utf16_lossy(&bytes[2..].as_chunks::<2>().0.iter().map(unit).collect::<Vec<_>>())
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)).into_owned(),
    }
}

fn read(html: &str, name: &str, folder: Option<PathBuf>, width: f32) -> Result<Imported, HtmlError> {
    let mut report = Report::default();
    let mut source =
        Source { folder, files: 0, css_left: MAX_CSS, bytes_left: MAX_PICTURES, pixels_left: 1 << 28, pictures: HashMap::new(), drawings: HashMap::new() };
    let dom = dom::parse(html);
    report.scripts = dom.scripts;
    report.cut = dom.cut;
    let screen = css::Screen { width, height: if width < 700. { 844. } else { 900. } };
    let mut sheet = css::Sheet::new(screen);
    sheet.read(&format!("@layer browser{{{}}}", style::BROWSER), &mut Report::default());
    if dom.tailwind {
        sheet.read(&format!("@layer browser{{{}}}", tailwind::RESET), &mut Report::default());
    }
    let mut symbols = HashMap::new();
    for e in &dom.all {
        let wanted = |media: Option<&str>| media.is_none_or(|m| css::media(m, screen));
        if e.tag == "style" && wanted(e.attr("media")) {
            source.sheet(&e.raw, "", &mut sheet, &mut report, 0);
        } else if e.tag == "link" && e.attr("rel").is_some_and(|r| r.eq_ignore_ascii_case("stylesheet")) && wanted(e.attr("media")) {
            source.linked(e.attr("href").unwrap_or_default(), "", &mut sheet, &mut report, 0);
        } else if e.tag == "svg" {
            symbols_in(&e.raw, &mut symbols);
        }
    }
    let title = dom.all.iter().find(|e| e.tag == "title").and_then(|e| match e.children.first() {
        Some(dom::Child::Text(t)) => Some(t.split_whitespace().collect::<Vec<_>>().join(" ")),
        _ => None,
    });
    let clean = |t: &str| t.trim().chars().filter(|c| !c.is_control()).take(200).collect::<String>();
    let title = title.map(|t| clean(&t)).filter(|t| !t.is_empty());
    let name = Some(clean(name)).filter(|n| !n.is_empty()).or(title.clone()).unwrap_or_else(|| "Untitled".into());
    let mut builder = build::Builder::new(dom, &sheet, screen, &mut source, &mut report);
    builder.symbols = symbols;
    let mut doc = builder.build(title.as_deref().unwrap_or(&name));
    doc.name = name;
    if doc.nodes.len() < 3 {
        return Err(HtmlError::Empty);
    }
    let used: std::collections::BTreeSet<String> = doc.nodes.values().flat_map(pictures_of).collect();
    doc.images.retain(|k, _| used.contains(k));
    file::repair(&mut doc).map_err(HtmlError::Damaged)?;
    file::validate(&doc).map_err(HtmlError::Damaged)?;
    let missing_fonts = missing_families(doc.nodes.values());
    Ok(Imported { doc, notes: report.sentences(), missing_fonts })
}

fn pictures_of(n: &vds_doc::Node) -> Vec<String> {
    let texts = n.kind.any_text().into_iter().flat_map(|t| t.style.fills.iter().chain(t.runs.iter().flat_map(|r| &r.style.fills)));
    let all = n.fills.iter().chain(&n.stroke.paints).chain(texts);
    all.filter_map(|p| if let vds_doc::PaintKind::Image { image_ref, .. } = &p.kind { Some(image_ref.clone()) } else { None }).collect()
}

/// Shapes with a name that other drawings on the page use.
fn symbols_in(svg: &str, out: &mut HashMap<String, String>) {
    let mut rest = svg;
    while let Some(at) = rest.find("<symbol") {
        let Some(end) = rest[at..].find("</symbol>") else { return };
        let one = &rest[at..at + end + 9];
        let (attrs, _, _) = dom::attributes(&one[7..]);
        if let Some((_, id)) = attrs.iter().find(|(n, _)| n == "id") {
            out.entry(id.clone()).or_insert_with(|| one.to_string());
        }
        rest = &rest[at + end + 9..];
    }
}

/// The files that belong to a page. Only what lies in its folder is read.
pub(crate) struct Source {
    folder: Option<PathBuf>,
    files: usize,
    css_left: u64,
    bytes_left: usize,
    pixels_left: u64,
    pictures: HashMap<String, Option<(String, ImageBytes, Vec2)>>,
    drawings: HashMap<String, Option<String>>,
}

enum Miss {
    Web,
    Gone,
}

fn unescape(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    out
}

impl Source {
    /// The path of `address` below the folder, seen from `from`, with every `..` taken away.
    fn local(address: &str, from: &str) -> Result<String, Miss> {
        let address = address.trim();
        let plain = address.split(['?', '#']).next().unwrap_or_default();
        if address.starts_with("//") || plain.split('/').next().is_some_and(|p| p.contains(':')) {
            return Err(if address.to_ascii_lowercase().starts_with("http") || address.starts_with("//") { Miss::Web } else { Miss::Gone });
        }
        let path = String::from_utf8(unescape(plain)).map_err(|_| Miss::Gone)?;
        if path.is_empty() || path.contains(['\0', '\\', ':']) {
            return Err(Miss::Gone);
        }
        let mut parts: Vec<&str> = if path.starts_with('/') { Vec::new() } else { from.split('/').filter(|p| !p.is_empty()).collect() };
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => drop(parts.pop().ok_or(Miss::Gone)?),
                p => parts.push(p),
            }
        }
        Ok(parts.join("/"))
    }

    fn file(&mut self, path: &str, endings: &[&str], limit: u64) -> Option<Vec<u8>> {
        let folder = self.folder.as_ref()?;
        let below = Path::new(path);
        if !below.components().all(|c| matches!(c, Component::Normal(_)))
            || !below.extension().is_some_and(|x| endings.iter().any(|e| x.eq_ignore_ascii_case(e)))
        {
            return None;
        }
        if self.files >= MAX_FILES {
            return None;
        }
        self.files += 1;
        // Links are followed, and then the file must still be in the folder.
        let real = folder.join(below).canonicalize().ok().filter(|p| p.starts_with(folder))?;
        std::fs::metadata(&real).ok().filter(|i| i.is_file() && i.len() <= limit)?;
        std::fs::read(&real).ok()
    }

    fn linked(&mut self, address: &str, from: &str, sheet: &mut css::Sheet, report: &mut Report, depth: usize) {
        match Self::local(address, from) {
            Err(Miss::Web) => report.web_sheets += 1,
            Err(Miss::Gone) => report.lost_sheets += 1,
            Ok(path) => match self.file(&path, &["css"], self.css_left) {
                Some(bytes) => {
                    self.css_left -= (bytes.len() as u64).min(self.css_left);
                    let folder = path.rsplit_once('/').map_or("", |(f, _)| f).to_string();
                    self.sheet(&text_of(&bytes), &folder, sheet, report, depth);
                }
                None => report.lost_sheets += 1,
            },
        }
    }

    fn sheet(&mut self, text: &str, from: &str, sheet: &mut css::Sheet, report: &mut Report, depth: usize) {
        for address in css::imports(text) {
            if address.starts_with("tailwindcss") {
                continue;
            }
            if depth < 8 {
                self.linked(&address, from, sheet, report, depth + 1);
            } else {
                report.lost_sheets += 1;
            }
        }
        if from.is_empty() {
            return sheet.read(text, report);
        }
        // Addresses in a style sheet start at its own folder.
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find("url(") {
            out.push_str(&rest[..at]);
            let end = rest[at..].find(')').map_or(rest.len(), |e| at + e + 1);
            let whole = &rest[at..end];
            match values::url(whole).map(|u| Self::local(&u, from)) {
                Some(Ok(path)) if !path.contains(['"', '\n']) => out.push_str(&format!("url(\"/{}\")", path.replace('%', "%25"))),
                _ => out.push_str(whole),
            }
            rest = &rest[end..];
        }
        out.push_str(rest);
        sheet.read(&out, report);
    }

    fn data(address: &str) -> Option<(String, Vec<u8>)> {
        let rest = address.trim().get(5..).filter(|_| address.trim().get(..5).is_some_and(|s| s.eq_ignore_ascii_case("data:")))?;
        let (head, body) = rest.split_once(',')?;
        let bytes = if head.ends_with("base64") {
            let plain: Vec<u8> = unescape(body).into_iter().filter(|b| !b.is_ascii_whitespace()).collect();
            STANDARD.decode(&plain).ok()?
        } else {
            unescape(body)
        };
        Some((head.to_ascii_lowercase(), bytes))
    }

    /// The text of an SVG picture.
    fn drawing(&mut self, address: &str, _: &mut Report) -> Option<String> {
        let ends = address.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase().ends_with(".svg");
        if !ends && !address.trim_start().get(..14).is_some_and(|s| s.eq_ignore_ascii_case("data:image/svg")) {
            return None;
        }
        if let Some(known) = self.drawings.get(address) {
            return known.clone();
        }
        let bytes = match Self::data(address) {
            Some((_, bytes)) => Some(bytes),
            None => Self::local(address, "").ok().and_then(|p| self.file(&p, &["svg"], MAX_SVG_BYTES as u64)),
        };
        let text = bytes.and_then(|b| String::from_utf8(b).ok()).and_then(|t| t.find("<svg").map(|i| t[i..].to_string()));
        self.drawings.insert(address.into(), text.clone());
        text
    }

    /// A picture by its address: its key, its bytes and its size.
    fn picture(&mut self, address: &str, report: &mut Report) -> Option<(String, ImageBytes, Vec2)> {
        let data = Self::data(address);
        let place = if data.is_some() { Ok(String::new()) } else { Self::local(address, "") };
        if let Err(Miss::Web) = place {
            report.web_pictures += 1;
            return None;
        }
        if !self.pictures.contains_key(address) {
            let bytes = match data {
                Some((_, bytes)) => Some(bytes),
                None => place.ok().and_then(|p| self.file(&p, &["png", "jpg", "jpeg", "gif", "webp"], crate::ops::MAX_IMAGE_BYTES as u64)),
            };
            let made = bytes.and_then(|b| if check_image(&b).is_ok() { Some(b) } else { converted(&b, &mut self.pixels_left) });
            let made = made.filter(|b| b.len() <= self.bytes_left).and_then(|b| {
                let info = check_image(&b).ok()?;
                self.bytes_left -= b.len();
                Some((info.hash, Arc::new(b), info.size))
            });
            self.pictures.insert(address.into(), made);
        }
        let found = self.pictures.get(address).cloned().flatten();
        if found.is_none() {
            report.lost_pictures += 1;
        }
        found
    }
}

/// What a page has that did not become part of the design, counted.
#[derive(Clone, Debug, Default)]
pub(crate) struct Report {
    scripts: usize,
    cut: usize,
    rules: usize,
    selectors: usize,
    animations: usize,
    containers: usize,
    utilities: usize,
    deep: usize,
    spread: usize,
    hidden: usize,
    transforms: usize,
    moved: usize,
    overlaps: usize,
    areas: usize,
    row_spans: usize,
    clear: usize,
    links: usize,
    players: usize,
    drawings: usize,
    patterns: usize,
    web_sheets: usize,
    lost_sheets: usize,
    web_pictures: usize,
    lost_pictures: usize,
}

impl Report {
    fn sentences(&self) -> Vec<String> {
        let all: [(usize, &str, &str); 23] = [
            (self.cut, "element did not fit into the limits and was left out", "elements did not fit into the limits and were left out"),
            (self.web_sheets, "style sheet on the web was not loaded", "style sheets on the web were not loaded"),
            (self.lost_sheets, "style sheet was not found in the folder of the page", "style sheets were not found in the folder of the page"),
            (self.web_pictures, "picture on the web was not loaded", "pictures on the web were not loaded"),
            (
                self.lost_pictures,
                "picture was not found in the folder of the page or cannot be read",
                "pictures were not found in the folder of the page or cannot be read",
            ),
            (self.drawings, "SVG drawing cannot be read and is a plain box", "SVG drawings cannot be read and are plain boxes"),
            (self.scripts, "script was not run, so what it makes is missing", "scripts were not run, so what they make is missing"),
            (self.players, "video, canvas or embedded page became a plain box", "videos, canvases or embedded pages became plain boxes"),
            (self.hidden, "part that the page hides was left out", "parts that the page hides were left out"),
            (self.clear, "layer is fully transparent, as the page starts with it", "layers are fully transparent, as the page starts with them"),
            (self.links, "link has no target here", "links have no target here"),
            (self.animations, "animation was left out", "animations were left out"),
            (self.transforms, "transform was left out", "transforms were left out"),
            (self.moved, "layer stands where it is without its relative offset", "layers stand where they are without their relative offsets"),
            (self.overlaps, "negative margin was left out", "negative margins were left out"),
            (self.patterns, "background pattern was left out", "background patterns were left out"),
            (self.areas, "grid with named areas became plain rows", "grids with named areas became plain rows"),
            (self.row_spans, "grid cell over several rows takes one row", "grid cells over several rows take one row each"),
            (
                self.spread,
                "row or column with room around its layers has it only between them",
                "rows or columns with room around their layers have it only between them",
            ),
            (self.containers, "container query was left out", "container queries were left out"),
            (self.selectors, "selector of a kind that is not known here was left out", "selectors of a kind that is not known here were left out"),
            (self.rules, "part of a style sheet did not fit into the limits", "parts of style sheets did not fit into the limits"),
            (self.deep, "row inside too many rows became a column", "rows inside too many rows became columns"),
        ];
        let mut out: Vec<String> = all.iter().filter(|(n, _, _)| *n > 0).map(|(n, one, many)| format!("{n} {}.", if *n == 1 { one } else { many })).collect();
        if self.utilities > 0 {
            out.push("Tailwind classes were read without its script. Colors and sizes that the page adds to it are missing.".into());
        }
        out
    }
}
