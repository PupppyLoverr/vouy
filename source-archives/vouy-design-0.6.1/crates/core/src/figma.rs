//! Figma files as documents of this app: `.fig`, the JSON of Figma's REST API,
//! and layers copied in Figma. Nothing is sent anywhere, and the source is
//! never written to. What cannot be kept is left out and said in plain words.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Cursor;
use std::path::Path as FilePath;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::{ImageFormat, ImageReader};
use vds_doc::{
    Affine, Color, ComponentLink, Document, DocumentKind, Effect, FrameProps, LayoutGrid, LineHeight, MAX_BLUR, Node, NodeId, NodeKind, Paint, PaintKind, Path,
    ProgressiveBlur, PropValue, Rect, SectionProps, ShapeKind, Style, TextAutoResize, TextProps, Vec2,
};
use vds_fig::{FigError, Report};

use crate::editor::Editor;
use crate::file::{self, FileError, MAX_DEPTH, MAX_FILE_BYTES, MAX_POINTS};
use crate::ops::prototype::check_limits;
use crate::ops::{check_image, each_paints};

/// File name endings [`load`] reads.
pub const EXTENSIONS: [&str; 2] = ["fig", "json"];

/// JSON takes many times its size once it is read.
const MAX_JSON_BYTES: usize = 100 << 20;
/// The same limit that pasted layers have.
const MAX_NUMBER: f64 = 1e9;
/// Pixels of the GIF and WebP images that are converted, all together.
const MAX_CONVERTED_PIXELS: u64 = 1 << 28;
/// Pictures are kept as base64, so this leaves room for the layers in a file of the largest size.
const MAX_PICTURE_BYTES: usize = 160 << 20;
const STACK: usize = 64 << 20;

pub struct Imported {
    /// Passes the checks of a design file.
    pub doc: Document,
    /// What is missing or different, one sentence each.
    pub notes: Vec<String>,
    /// Font families that the texts use and that are not installed here.
    pub missing_fonts: Vec<String>,
}

/// Layers copied in Figma.
pub struct Copied {
    /// Give this to [`Editor::paste`].
    pub clip: String,
    pub notes: Vec<String>,
    pub missing_fonts: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum FigmaError {
    #[error("That is not a Figma file.")]
    NotFigma,
    #[error("That Figma file is damaged or of an unknown version: {0}.")]
    Damaged(String),
    #[error("That Figma file is too large.")]
    TooLarge,
    #[error("That Figma file has no pages.")]
    Empty,
    #[error("The copied layers cannot be used here.")]
    NothingToPaste,
    #[error(transparent)]
    File(#[from] FileError),
}

/// Whether [`load`] is meant for this file, by its ending.
pub fn is_figma(path: &FilePath) -> bool {
    path.extension().is_some_and(|x| EXTENSIONS.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// Reads a `.fig` or REST `.json` file. The document is named after the file.
/// Takes seconds for a large file, so call it away from the window's thread.
pub fn load(path: &FilePath) -> Result<Imported, FigmaError> {
    let (bytes, _) = file::read(path)?;
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    import(&bytes, &name)
}

/// Turns the content of a `.fig` file, or of a REST `GET /v1/files/:key`
/// answer, into a document. With an empty `name` the file's own is used.
pub fn import(bytes: &[u8], name: &str) -> Result<Imported, FigmaError> {
    let read = || {
        let (doc, report) = read(bytes)?;
        let mut out = settle(doc, report)?;
        let own = out.doc.name.trim();
        let name = if name.trim().is_empty() { own } else { name.trim() };
        out.doc.name = if name.is_empty() { "Untitled".into() } else { short(name) };
        out.missing_fonts = missing_families(out.doc.nodes.values());
        Ok(out)
    };
    // The readers call themselves once per level, and a stray panic must not end the app.
    std::thread::scope(|s| {
        let thread = std::thread::Builder::new().name("figma import".into()).stack_size(STACK).spawn_scoped(s, read);
        thread.ok().and_then(|t| t.join().ok()).unwrap_or_else(|| Err(FigmaError::Damaged("it cannot be read".into())))
    })
}

fn read(bytes: &[u8]) -> Result<(Document, Report), FigmaError> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(FigmaError::TooLarge);
    }
    let failed = |e: FigError| match e {
        FigError::Json(e) => FigmaError::Damaged(e.to_string()),
        FigError::Format(e) | FigError::Unsupported(e) => FigmaError::Damaged(e),
    };
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes).trim_ascii_start();
    if text.starts_with(b"{") {
        if text.len() > MAX_JSON_BYTES {
            return Err(FigmaError::TooLarge);
        }
        let text = std::str::from_utf8(text).map_err(|_| FigmaError::NotFigma)?;
        return vds_fig::import_rest_json_report(text).map_err(|e| match e {
            FigError::Format(_) => FigmaError::NotFigma,
            e => failed(e),
        });
    }
    if !(bytes.starts_with(b"PK") || bytes.starts_with(vds_fig::container::MAGIC_KIWI) || bytes.starts_with(vds_fig::container::MAGIC_JAM)) {
        return Err(FigmaError::NotFigma);
    }
    vds_fig::import_fig_report(bytes).map_err(failed)
}

/// The document in the form that Figma's REST API answers with. It holds no pictures.
pub fn rest_json(doc: &Document) -> Vec<u8> {
    vds_fig::export_rest_json(doc).to_string().into_bytes()
}

/// The layers in the `text/html` that Figma puts on the clipboard, or `None`
/// for any other HTML. Figma does not copy the bytes of images.
pub fn from_clipboard_html(html: &str) -> Option<Result<Copied, FigmaError>> {
    let data = copied_file(html)?;
    Some(data.and_then(|bytes| {
        let Imported { doc, notes, missing_fonts } = import(&bytes, "")?;
        let editor = Editor::open(doc);
        let clip = editor.doc.pages.iter().find_map(|p| editor.copy(&editor.doc.get(*p)?.children)).ok_or(FigmaError::NothingToPaste)?;
        Ok(Copied { clip, notes, missing_fonts })
    }))
}

/// File name endings of pages that can hold copied layers.
pub const HTML: [&str; 2] = ["html", "htm"];
/// The largest page that is looked at.
pub const MAX_HTML_BYTES: u64 = MAX_FILE_BYTES / 3 * 4 + (1 << 20);

/// Whether this is the `text/html` of layers copied in Figma. Reads none of them.
pub fn is_clipboard_html(html: &str) -> bool {
    copied_text(html).is_some()
}

/// Like [`from_clipboard_html`], as a document of its own.
pub fn import_clipboard_html(html: &str, name: &str) -> Option<Result<Imported, FigmaError>> {
    Some(copied_file(html)?.and_then(|bytes| {
        let out = import(&bytes, name)?;
        let any = out.doc.pages.iter().filter_map(|p| out.doc.get(*p)).any(|p| !p.children.is_empty());
        if any { Ok(out) } else { Err(FigmaError::NothingToPaste) }
    }))
}

fn copied_text(html: &str) -> Option<&str> {
    let rest = html[html.find("data-buffer=")? + "data-buffer=".len()..].trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let value = rest[1..].split(quote).next()?;
    let (_, value) = value.split_once("(figma)")?;
    value.split("(/figma)").next()
}

fn copied_file(html: &str) -> Option<Result<Vec<u8>, FigmaError>> {
    let value = copied_text(html)?;
    if value.len() as u64 > MAX_FILE_BYTES / 3 * 4 {
        return Some(Err(FigmaError::TooLarge));
    }
    let plain: Vec<u8> = value.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    Some(STANDARD.decode(plain).map_err(|_| FigmaError::Damaged("the copied data is cut off".into())))
}

/// Font families that texts among `nodes` use and that are not installed, sorted.
pub(crate) fn missing_families<'a>(nodes: impl Iterator<Item = &'a Node>) -> Vec<String> {
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for text in nodes.filter_map(|n| n.kind.any_text()).filter(|t| !t.content.is_empty()) {
        used.insert(&text.style.font_family);
        used.extend(text.runs.iter().map(|r| r.style.font_family.as_str()));
    }
    if used.is_empty() {
        return Vec::new();
    }
    let there = vds_render::available_families();
    used.into_iter().filter(|f| !there.iter().any(|t| t.eq_ignore_ascii_case(f))).map(String::from).collect()
}

/// Counts what a note will tell, by its words for one and for several.
#[derive(Default)]
struct Tally(BTreeMap<(&'static str, &'static str), usize>);

impl Tally {
    fn add(&mut self, one: &'static str, many: &'static str, count: usize) {
        if count > 0 {
            *self.0.entry((one, many)).or_default() += count;
        }
    }

    fn sentences(&self, notes: &mut Vec<String>) {
        notes.extend(self.0.iter().map(|((one, many), n)| if *n == 1 { format!("1 {one}.") } else { format!("{n} {many}.") }));
    }
}

/// Makes the document pass the checks of a design file.
fn settle(mut doc: Document, report: Report) -> Result<Imported, FigmaError> {
    if doc.pages.is_empty() {
        return Err(FigmaError::Empty);
    }
    let mut tally = Tally::default();
    doc.kind = DocumentKind::Design;
    settle_tree(&mut doc, &mut tally);
    drop_unused_library(&mut doc);
    settle_links(&mut doc);
    settle_pictures(&mut doc, report.images_left_out, &mut tally);
    let bent = doc.nodes.values_mut().filter_map(|n| settle_node(n).then_some(())).count();
    settle_shared(&mut doc);

    let m = report.misses;
    tally.add("video was left out", "videos were left out", m.videos);
    tally.add("fill of a kind this app does not have was left out", "fills of a kind this app does not have were left out", m.paints);
    tally.add("effect of a kind this app does not have was left out", "effects of a kind this app does not have were left out", m.effects);
    tally.add("line lost its arrowhead or end marker", "lines lost their arrowheads or end markers", m.line_ends);
    tally.add("picture lost its turn or mirroring", "pictures lost their turn or mirroring", m.picture_places);
    tally.add("layer had values out of range, which were changed", "layers had values out of range, which were changed", bent);
    let mut notes = Vec::new();
    if report.cut {
        notes.push("The file is larger than this app can hold, so some layers or parts of layers are missing.".into());
    }
    tally.sentences(&mut notes);

    file::repair(&mut doc).map_err(FigmaError::Damaged)?;
    file::validate(&doc).map_err(FigmaError::Damaged)?;
    Ok(Imported { doc, notes, missing_fonts: Vec::new() })
}

/// What becomes of a layer.
enum Fate {
    Keep,
    /// Left out, with the words for one and for several.
    Drop(&'static str, &'static str),
}

fn fate(n: &mut Node, tally: &mut Tally) -> Fate {
    let name = match &n.kind {
        NodeKind::Page { .. } => return Fate::Drop("page inside a layer was left out", "pages inside layers were left out"),
        NodeKind::Connector(_) => return Fate::Drop("connector was left out", "connectors were left out"),
        NodeKind::Stamp { .. } => return Fate::Drop("stamp was left out", "stamps were left out"),
        NodeKind::Unknown { type_name } => type_name.as_str(),
        _ => return Fate::Keep,
    };
    match name {
        "WIDGET" | "CODE_COMPONENT" | "CODE_INSTANCE" => return Fate::Drop("plugin widget was left out", "plugin widgets were left out"),
        "SLICE" => return Fate::Drop("slice was left out", "slices were left out"),
        "EMBED" | "LINK_UNFURL" => return Fate::Drop("embedded link was left out", "embedded links were left out"),
        "MEDIA" => return Fate::Drop("video was left out", "videos were left out"),
        "CODE_BLOCK" => return Fate::Drop("code block was left out", "code blocks were left out"),
        _ => {}
    }
    // Text on a path, tape and the like: the file still has their outline.
    match n.fill_geometry.take().filter(|g| g.iter().any(|p| !p.cmds.is_empty())) {
        Some(paths) => {
            n.kind = NodeKind::Vector { paths, network: None };
            tally.add("layer became a plain outline", "layers became plain outlines", 1);
            Fate::Keep
        }
        None => Fate::Drop("layer of a kind this app does not have was left out", "layers of a kind this app does not have were left out"),
    }
}

/// Keeps every layer that hangs on a page exactly once, at a depth the file can have.
fn settle_tree(doc: &mut Document, tally: &mut Tally) {
    let mut left = std::mem::take(&mut doc.nodes);
    let mut kept = vds_doc::Nodes::new();
    let mut pages = Vec::new();
    let mut stack = Vec::new();
    for (id, listed) in doc.pages.iter().map(|p| (*p, true)).chain(doc.library_page.map(|p| (p, false))) {
        let is_page = left.get(&id).is_some_and(|n| matches!(n.kind, NodeKind::Page { .. }));
        if let Some(mut n) = is_page.then(|| left.remove(&id)).flatten() {
            n.id = id;
            n.parent = None;
            if listed {
                pages.push(id);
            }
            stack.push((n, 0));
        }
    }
    let mut boards = 0;
    while let Some((mut n, depth)) = stack.pop() {
        let mut children = std::mem::take(&mut n.children);
        children.retain(|c| {
            let Some(mut child) = left.remove(c) else { return false };
            if depth >= MAX_DEPTH {
                tally.add("layer was nested too deeply and was left out", "layers were nested too deeply and were left out", 1);
                return false;
            }
            match fate(&mut child, tally) {
                Fate::Keep => {
                    child.id = *c;
                    child.parent = Some(n.id);
                    stack.push((child, depth + 1));
                    true
                }
                Fate::Drop(one, many) => {
                    tally.add(one, many, 1);
                    false
                }
            }
        });
        n.children = children;
        if n.kind.is_board_item() {
            boards += 1;
            if let Some(text) = plain_layer(&mut n).filter(|_| depth < MAX_DEPTH) {
                let mut label = Node::text(doc.alloc_id(), inside(n.size), String::new(), Default::default());
                label.name = "Text".into();
                label.kind = NodeKind::Text(TextProps { auto_resize: TextAutoResize::None, ..text });
                label.parent = Some(n.id);
                n.children.push(label.id);
                kept.insert(label.id, label);
            }
        }
        kept.insert(n.id, n);
    }
    tally.add("FigJam item became a plain layer", "FigJam items became plain layers", boards);
    doc.nodes = kept;
    doc.pages = pages;
    doc.library_page = doc.library_page.filter(|p| doc.nodes.contains_key(p));
}

fn inside(size: Vec2) -> Rect {
    let pad = 12_f32.min(size.x / 8.).min(size.y / 8.).max(0.);
    Rect::new(pad, pad, (size.x - pad * 2.).max(1.), (size.y - pad * 2.).max(1.))
}

/// Turns a board item into the frame or section it looks like. Returns its text.
fn plain_layer(n: &mut Node) -> Option<TextProps> {
    let round = n.size.x.min(n.size.y) / 2.;
    let mut text = None;
    let mut set = |t: TextProps| text = Some(t).filter(|t| !t.content.is_empty());
    let mut kind = NodeKind::Frame(FrameProps::default());
    match std::mem::replace(&mut n.kind, NodeKind::Group) {
        NodeKind::Sticky(s) => {
            n.fills = vec![Paint::solid(s.color)];
            set(s.text);
        }
        NodeKind::ShapeWithText(s) => {
            match s.shape {
                ShapeKind::Ellipse => n.corner_radii = [round; 4],
                ShapeKind::RoundedRect => n.corner_radii = [round.min(12.); 4],
                _ => {}
            }
            set(s.text);
        }
        NodeKind::TableCell(c) => {
            n.fills = vec![Paint::solid(c.fill.unwrap_or(Color::WHITE))];
            n.stroke.paints = vec![Paint::solid(Color::rgb(0xCC, 0xCC, 0xCC))];
            n.stroke.weight = 1.;
            set(c.text);
        }
        NodeKind::BoardSection(SectionProps { color, .. }) => {
            n.fills = vec![Paint::solid(color.color())];
            kind = NodeKind::Section;
        }
        NodeKind::CodeBlock(c) => set(c.text),
        _ => {}
    }
    n.kind = kind;
    text
}

/// Drops the parts of libraries that no layer on a page uses. The file holds
/// them out of sight, where nobody could find or remove them.
fn drop_unused_library(doc: &mut Document) {
    let Some(page) = doc.library_page else { return };
    let mut top: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    for root in doc.get(page).map(|n| n.children.clone()).unwrap_or_default() {
        let mut stack = vec![root];
        while let Some(n) = stack.pop().and_then(|id| doc.get(id)) {
            top.insert(n.id, root);
            stack.extend(&n.children);
        }
    }
    let mut used: BTreeSet<NodeId> = BTreeSet::new();
    let mut open: Vec<NodeId> = doc.nodes.keys().copied().filter(|id| *id != page && !top.contains_key(id)).collect();
    while let Some(n) = open.pop().and_then(|id| doc.get(id)) {
        let main = if let NodeKind::Instance { component, .. } = &n.kind { *component } else { None };
        let values = n.component.values.values().chain(n.component.props.iter().map(|p| &p.default));
        let swaps = values.filter_map(|v| if let PropValue::Instance(id) = v { Some(*id) } else { None });
        for id in main.into_iter().chain(n.component.source).chain(swaps) {
            if let Some(root) = top.get(&id)
                && used.insert(*root)
            {
                open.push(*root);
            }
        }
        if top.contains_key(&n.id) {
            open.extend(&n.children);
        }
    }
    doc.nodes.retain(|id, _| top.get(id).is_none_or(|root| used.contains(root)));
    if used.is_empty() {
        doc.nodes.remove(&page);
        doc.library_page = None;
    } else if let Some(n) = doc.get_mut(page) {
        n.children.retain(|id| used.contains(id));
    }
}

/// Removes links to what is not there.
fn settle_links(doc: &mut Document) {
    let ids: HashSet<NodeId> = doc.nodes.keys().copied().collect();
    let mains: HashSet<NodeId> = doc.nodes.values().filter(|n| matches!(n.kind, NodeKind::Component(_))).map(|n| n.id).collect();
    let styles: BTreeSet<String> = doc.styles.keys().cloned().collect();
    for n in doc.nodes.values_mut() {
        n.component.source = n.component.source.filter(|s| ids.contains(s));
        n.component.values.retain(|_, v| !matches!(v, PropValue::Instance(id) if !ids.contains(id)));
        n.prototype.fixed_children.retain(|id| ids.contains(id));
        n.prototype.sticky_children.retain(|id| ids.contains(id));
        n.style_refs.retain(|_, s| styles.contains(s));
        if let NodeKind::Instance { component, frame, .. } = &mut n.kind
            && component.is_none_or(|c| !mains.contains(&c))
        {
            n.kind = NodeKind::Frame(std::mem::take(frame));
            n.component = ComponentLink { source: n.component.source, ..Default::default() }.into();
        }
    }
    doc.flows.retain(|f| ids.contains(&f.page) && ids.contains(&f.start));
    doc.guides.retain(|p, _| ids.contains(p));
    doc.timelines.retain(|p, _| ids.contains(p));
    doc.library.external.retain(|_, a| a.node.is_none_or(|n| ids.contains(&n)));
    doc.style_meta.retain(|s, _| styles.contains(s));
}

/// Every list of paints in the document.
fn paints(doc: &mut Document, mut f: impl FnMut(&mut Vec<Paint>)) {
    doc.nodes.values_mut().for_each(|n| each_paints(n, &mut f));
    for style in doc.styles.values_mut() {
        match style {
            Style::Fill(p) => f(p),
            Style::Text(t) => f(&mut t.fills),
            _ => {}
        }
    }
}

/// Keeps the pictures that are used and can be shown, and removes fills without a picture.
fn settle_pictures(doc: &mut Document, left_out: usize, tally: &mut Tally) {
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    paints(doc, |list| {
        wanted.extend(list.iter().filter_map(|p| if let PaintKind::Image { image_ref, .. } = &p.kind { Some(image_ref.clone()) } else { None }));
    });
    let mut have = std::mem::take(&mut doc.images);
    let mut kept = BTreeMap::new();
    let (mut bad, mut absent) = (left_out, 0);
    let (mut bytes_left, mut pixels_left) = (MAX_PICTURE_BYTES, MAX_CONVERTED_PIXELS);
    for key in wanted {
        let Some(bytes) = have.remove(&key) else {
            absent += 1;
            continue;
        };
        let picture = if check_image(&bytes).is_ok() { Some(bytes) } else { converted(&bytes, &mut pixels_left).map(Arc::new) };
        match picture.filter(|b| b.len() <= bytes_left) {
            Some(b) => {
                bytes_left -= b.len();
                kept.insert(key, b);
            }
            None => bad += 1,
        }
    }
    paints(doc, |list| list.retain(|p| !matches!(&p.kind, PaintKind::Image { image_ref, .. } if !kept.contains_key(image_ref))));
    doc.images = kept;
    // An image left out while unpacking is also one that a fill misses.
    let absent = absent - left_out.min(absent);
    tally.add("picture is not in the file, so its place is empty", "pictures are not in the file, so their places are empty", absent);
    tally.add("picture is too large or cannot be read and was left out", "pictures are too large or cannot be read and were left out", bad);
}

/// A GIF or WebP image as PNG, its first frame only.
pub(crate) fn converted(bytes: &[u8], pixels_left: &mut u64) -> Option<Vec<u8>> {
    let reader =
        || ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok().filter(|r| matches!(r.format(), Some(ImageFormat::Gif | ImageFormat::WebP)));
    let (w, h) = reader()?.into_dimensions().ok()?;
    *pixels_left = pixels_left.checked_sub(u64::from(w) * u64::from(h))?;
    let mut out = Cursor::new(Vec::new());
    reader()?.decode().ok()?.to_rgba8().write_to(&mut out, ImageFormat::Png).ok()?;
    Some(out.into_inner()).filter(|b| check_image(b).is_ok())
}

fn short(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(500).collect()
}

fn sound(part: &(impl serde::Serialize + ?Sized)) -> bool {
    file::is_sound(part, MAX_NUMBER)
}

/// Brings `v` into the range. True when that changed it.
fn clamp(v: &mut f32, min: f32, max: f32, fallback: f32) -> bool {
    let good = if v.is_finite() { v.clamp(min, max) } else { fallback };
    let changed = *v != good;
    *v = good;
    changed
}

fn settle_paints(list: &mut Vec<Paint>) -> bool {
    let mut bent = false;
    for p in list.iter_mut() {
        bent |= clamp(&mut p.opacity, 0., 1., 1.);
    }
    let before = list.len();
    list.retain(sound);
    bent || list.len() != before
}

fn settle_text(t: &mut TextProps) -> bool {
    let mut bent = false;
    for s in std::iter::once(&mut t.style).chain(t.runs.iter_mut().map(|r| &mut r.style)) {
        // A size of zero has no place here; one pixel is as good as unseen.
        bent |= clamp(&mut s.font_size, 1., 10_000., 12.);
        bent |= clamp(&mut s.letter_spacing, -10_000., 10_000., 0.);
        bent |= clamp(&mut s.paragraph_spacing, 0., 100_000., 0.);
        bent |= settle_paints(&mut s.fills);
        if !sound(&s.line_height) {
            s.line_height = LineHeight::Auto;
            bent = true;
        }
    }
    bent
}

fn settle_frame(f: &mut FrameProps) -> bool {
    let mut bent = false;
    f.grids.retain(sound);
    for g in &mut f.grids {
        match g {
            LayoutGrid::Grid { size, .. } => bent |= clamp(size, 1., 1e6, 10.),
            LayoutGrid::Columns { count, .. } | LayoutGrid::Rows { count, .. } => *count = (*count).clamp(1, MAX_POINTS),
        }
    }
    if !sound(&f.auto_layout) {
        f.auto_layout = None;
        bent = true;
    }
    bent
}

/// Drops the outlines Figma worked out for a layer, which would hide every later change of its
/// size, corners or stroke. What cannot be worked out again becomes the shape itself.
fn settle_outlines(n: &mut Node) {
    let given = |g: Option<Vec<Path>>| g.filter(|g| g.iter().any(|p| !p.cmds.is_empty()));
    let (fill, stroke) = (given(n.fill_geometry.take()), given(n.stroke_geometry.take()));
    if matches!(n.kind, NodeKind::BooleanOp(_)) && n.children.is_empty() {
        n.kind = NodeKind::Vector { paths: fill.clone().unwrap_or_default(), network: None };
    }
    let NodeKind::Vector { paths, network } = &mut n.kind else { return };
    let drawn = network.as_ref().filter(|w| w.is_valid()).map(|w| w.to_paths()).filter(|p| !p.is_empty());
    match (drawn.or(fill), stroke) {
        (Some(p), _) => *paths = p,
        // An open line whose points are not in the file: its stroke is all there is.
        (None, Some(outline)) => {
            *paths = outline;
            *network = None;
            n.fills = std::mem::take(&mut n.stroke.paints);
            (n.stroke.start, n.stroke.end) = Default::default();
        }
        (None, None) => {}
    }
}

/// Puts every value of a layer in the range the file check and the clipboard accept.
fn settle_node(n: &mut Node) -> bool {
    settle_outlines(n);
    if n.name.len() > 500 || n.name.contains(char::is_control) {
        n.name = short(&n.name);
    }
    settle_values(n)
}

/// Brings the numbers of a layer into the range that can be drawn. True when that changed one.
pub(crate) fn settle_values(n: &mut Node) -> bool {
    let mut bent = clamp(&mut n.size.x, 0., 1e8, 0.) | clamp(&mut n.size.y, 0., 1e8, 0.);
    bent |= clamp(&mut n.opacity, 0., 1., 1.) | clamp(&mut n.corner_smoothing, 0., 1., 0.);
    for r in &mut n.corner_radii {
        bent |= clamp(r, 0., 1e8, 0.);
    }
    if !sound(&n.transform) {
        n.transform = Affine::IDENTITY;
        bent = true;
    }
    bent |= settle_paints(&mut n.fills) | settle_paints(&mut n.stroke.paints);
    bent |= clamp(&mut n.stroke.weight, 0., 1e6, 1.) | clamp(&mut n.stroke.miter_limit, 0., 1e6, 4.);
    for w in n.stroke.side_weights.iter_mut().flatten() {
        bent |= clamp(w, 0., 1e6, 0.);
    }
    let dashes = &mut n.stroke.dashes;
    if dashes.len() > 1000 || dashes.iter().any(|d| !(0. ..=1e6).contains(d)) || (!dashes.is_empty() && dashes.iter().all(|d| *d < 0.01)) {
        dashes.clear();
        bent = true;
    }
    for e in &mut n.effects {
        bent |= match e {
            Effect::DropShadow { radius, .. } | Effect::InnerShadow { radius, .. } => clamp(radius, 0., MAX_BLUR, 0.),
            Effect::LayerBlur { radius, progressive, .. } | Effect::BackgroundBlur { radius, progressive, .. } => {
                let good = progressive.map(ProgressiveBlur::clamped);
                let moved = *progressive != good;
                *progressive = good;
                clamp(radius, 0., MAX_BLUR, 0.) | moved
            }
            Effect::Noise(e) => clamp(&mut e.size, 0.1, 1000., 1.),
            Effect::Texture(e) => clamp(&mut e.size, 0.1, 1000., 1.) | clamp(&mut e.radius, 0., 1000., 0.),
            Effect::Glass(e) => {
                clamp(&mut e.depth, 0., 1000., 10.) | clamp(&mut e.frost, 0., 1000., 4.) | clamp(&mut e.splay, 0., 1., 0.) | {
                    let turned = e.light_angle.rem_euclid(360.);
                    e.light_angle = if turned.is_finite() { turned } else { 315. };
                    false
                }
            }
        };
    }
    let before = n.effects.len();
    n.effects.retain(sound);
    bent |= n.effects.len() != before;
    if check_limits(&n.prototype).is_err() {
        n.prototype = Default::default();
        bent = true;
    }
    bent |= match &mut n.kind {
        NodeKind::Text(t) => settle_text(t),
        NodeKind::Polygon { count } => {
            *count = (*count).clamp(3, MAX_POINTS);
            false
        }
        NodeKind::Star { count, inner_ratio } => {
            *count = (*count).clamp(3, MAX_POINTS);
            clamp(inner_ratio, 0., 1., 0.382)
        }
        k => k.frame_props_mut().is_some_and(settle_frame),
    };
    if sound(n) {
        return bent;
    }
    settle_rest(n);
    true
}

/// Resets the parts of a layer that still hold a number the file cannot, and nothing else.
fn settle_rest(n: &mut Node) {
    macro_rules! reset {
        ($($part:expr),*) => {
            $(if !sound(&$part) {
                $part = Default::default();
            })*
        };
    }
    reset!(
        n.fill_geometry,
        n.stroke_geometry,
        n.layout_child,
        n.motion,
        n.prototype,
        n.export_settings,
        n.dev,
        n.component,
        n.variables,
        n.slide,
        n.ai_versions
    );
    match &mut n.kind {
        NodeKind::Vector { paths, network } => {
            if !sound(network) {
                *network = None;
            }
            paths.retain(sound);
        }
        NodeKind::Text(t) => {
            t.runs.retain(sound);
            reset!(t.paragraph, t.style, t.lists);
        }
        NodeKind::Ellipse(arc) => reset!(*arc),
        // A page has to stay a page, or the document can not be saved.
        NodeKind::Page { background } if !sound(background) => *background = vds_doc::Color::WHITE,
        _ => {}
    }
    if !sound(&n.kind) {
        n.kind = if n.children.is_empty() { NodeKind::Rectangle } else { NodeKind::Frame(Default::default()) };
    }
    if !sound(n) {
        let bare = Node {
            id: n.id,
            name: n.name.clone(),
            parent: n.parent,
            children: std::mem::take(&mut n.children),
            ..Node::new(n.id, if matches!(n.kind, NodeKind::Page { .. }) { n.kind.clone() } else { NodeKind::Group })
        };
        *n = bare;
    }
}

/// Styles, variables and the rest that belongs to no layer.
fn settle_shared(doc: &mut Document) {
    for s in doc.styles.values_mut() {
        match s {
            Style::Fill(p) => {
                settle_paints(p);
            }
            Style::Text(t) => {
                let mut text = TextProps { style: std::mem::take(t), ..Default::default() };
                settle_text(&mut text);
                *t = text.style;
            }
            _ => {}
        }
    }
    doc.styles.retain(|_, s| sound(s));
    doc.variables.retain(|_, v| sound(v));
    let variables = &doc.variables;
    for c in doc.variable_collections.values_mut() {
        c.variables.retain(|v| variables.contains_key(v));
    }
    doc.guides.values_mut().for_each(|g| g.retain(sound));
    doc.timelines.retain(|_, t| sound(t));
    let styles = &doc.styles;
    for n in doc.nodes.values_mut() {
        n.style_refs.retain(|_, s| styles.contains_key(s));
    }
}
