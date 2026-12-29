//! Pictures and code of a page or of layers.

use vds_doc::{Document, ExportConstraint, ExportFileFormat, ExportPreset, Node, NodeId, NodeKind, Paint, Rect};
use vds_engine::util;
use vds_export::{Pdf, SvgOptions, export_jpg, export_pdf, export_png, export_svg, render_bounds};

use super::ToolError;
use crate::editor::Editor;
use crate::ops::{Code, PRESET_SCALES, code_of};

pub const MIN_SCALE: f32 = 0.1;
pub const MAX_SCALE: f32 = 8.;
/// The renderer makes no larger pictures.
const MAX_SIDE: f32 = 16_384.;
const MAX_PDF_SIDE: f32 = 19_200.;
const MAX_PIXELS: f32 = 64e6;
const JPG_QUALITY: u8 = 90;
const PREVIEW_SIDE: f32 = 2048.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Svg,
    Png,
    Jpg,
    Pdf,
    Code(Code),
}

impl Format {
    pub const NAMES: [&str; 12] =
        ["svg", "png", "jpg", "pdf", "css", "html", "tailwind", "react", "react_tailwind", "react_components", "tailwind_components", "swiftui"];

    pub fn named(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "svg" => Self::Svg,
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpg,
            "pdf" => Self::Pdf,
            "css" => Self::Code(Code::Css),
            "html" => Self::Code(Code::Html),
            "tailwind" => Self::Code(Code::Tailwind),
            "react" => Self::Code(Code::React),
            "react_tailwind" => Self::Code(Code::ReactTailwind),
            "react_components" => Self::Code(Code::ReactKit),
            "tailwind_components" => Self::Code(Code::TailwindKit),
            "swiftui" => Self::Code(Code::SwiftUi),
            _ => return None,
        })
    }

    /// The file extensions for this format. Code is not written to files.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Svg => &["svg"],
            Self::Png => &["png"],
            Self::Jpg => &["jpg", "jpeg"],
            Self::Pdf => &["pdf"],
            Self::Code(_) => &[],
        }
    }

    pub fn is_text(self) -> bool {
        matches!(self, Self::Svg | Self::Code(_))
    }
}

/// What to export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Page(NodeId),
    Layers(Vec<NodeId>),
}

/// The file content for a page or for layers. Several layers are drawn together,
/// except that a PDF gets a page for each of them and code comes one after the other.
pub fn render(doc: Document, what: &What, format: Format, scale: f32) -> Result<Vec<u8>, ToolError> {
    render_noted(doc, what, format, scale).map(|(bytes, _)| bytes)
}

/// Like [`render`], with what a PDF could only hold as a picture in plain sentences.
pub fn render_noted(doc: Document, what: &What, format: Format, scale: f32) -> Result<(Vec<u8>, Vec<String>), ToolError> {
    if !(MIN_SCALE..=MAX_SCALE).contains(&scale) {
        return Err(ToolError(format!("The scale must be from {MIN_SCALE} to {MAX_SCALE}.")));
    }
    // Wrapping layers below only changes this copy.
    let mut e = Editor::open(doc);
    let layers = layers(&mut e, what)?;
    let bytes = match format {
        Format::Pdf => return pdf(&mut e, matches!(what, What::Page(_)), layers).map(|p| (p.bytes, p.notes)),
        Format::Code(code) => Ok(code_of(&e.doc, &layers, code).into_bytes()),
        Format::Svg => {
            let target = target(&mut e, what, &layers)?;
            Ok(export_svg(&e.doc, target, &SvgOptions::default()).into_bytes())
        }
        Format::Png | Format::Jpg => {
            let target = target(&mut e, what, &layers)?;
            check_size(&e.doc, target, scale)?;
            drawn(if format == Format::Png { export_png(&e.doc, target, scale) } else { export_jpg(&e.doc, target, scale, JPG_QUALITY) })
        }
    };
    bytes.map(|b| (b, Vec::new()))
}

/// Makes the files that export presets ask for, one after the other.
pub struct Exporter {
    e: Editor,
    /// What PDF files could only hold as pictures.
    pub notes: Vec<String>,
}

impl Exporter {
    pub fn new(doc: Document) -> Self {
        Self { e: Editor::open(doc), notes: Vec::new() }
    }

    /// The content of one file. The width or height of a preset is that of the whole picture with
    /// its shadows. SVG and PDF files keep the size of the design, whatever the preset says.
    pub fn render(&mut self, id: NodeId, preset: &ExportPreset) -> Result<Vec<u8>, ToolError> {
        let shown = self.e.node(id)?.visible;
        let what = What::Layers(vec![id]);
        if preset.format == ExportFileFormat::Pdf {
            // Makes sheets, so it works on a copy.
            let (bytes, notes) = render_noted(self.e.doc.clone(), &what, Format::Pdf, 1.)?;
            notes.into_iter().for_each(|n| {
                if !self.notes.contains(&n) {
                    self.notes.push(n)
                }
            });
            return Ok(bytes);
        }
        layers(&mut self.e, &what)?;
        let out = picture(&self.e.doc, id, preset);
        if let Some(n) = self.e.doc.get_mut(id) {
            n.visible = shown;
        }
        out
    }
}

fn picture(doc: &Document, id: NodeId, preset: &ExportPreset) -> Result<Vec<u8>, ToolError> {
    if preset.format == ExportFileFormat::Svg {
        return Ok(export_svg(doc, id, &SvgOptions::default()).into_bytes());
    }
    let b = render_bounds(doc, id);
    let scale = match preset.constraint {
        ExportConstraint::Scale(s) => s,
        ExportConstraint::Width(w) => w / b.w,
        ExportConstraint::Height(h) => h / b.h,
    };
    if !PRESET_SCALES.contains(&scale) {
        return Err(ToolError(format!(
            "The export settings scale this layer by {scale:.3}, which is not from {} to {}.",
            PRESET_SCALES.start(),
            PRESET_SCALES.end()
        )));
    }
    check_size(doc, id, scale)?;
    drawn(if preset.format == ExportFileFormat::Png { export_png(doc, id, scale) } else { export_jpg(doc, id, scale, JPG_QUALITY) })
}

/// A PNG of at most `limit` bytes that shows all of it, smaller than asked for where needed.
pub fn preview(doc: Document, what: &What, scale: f32, limit: usize) -> Result<Vec<u8>, ToolError> {
    let mut e = Editor::open(doc);
    let layers = layers(&mut e, what)?;
    let target = target(&mut e, what, &layers)?;
    let b = render_bounds(&e.doc, target);
    let mut scale = scale.min(PREVIEW_SIDE / b.w.max(b.h).max(1.));
    loop {
        let png = drawn(export_png(&e.doc, target, scale))?;
        if png.len() <= limit {
            return Ok(png);
        }
        scale *= 0.7;
    }
}

fn drawn(bytes: Vec<u8>) -> Result<Vec<u8>, ToolError> {
    if bytes.is_empty() { Err(ToolError("The picture could not be drawn.".into())) } else { Ok(bytes) }
}

/// The layers to export. Those that were asked for by id show even when they are hidden.
fn layers(e: &mut Editor, what: &What) -> Result<Vec<NodeId>, ToolError> {
    match what {
        What::Page(id) => {
            e.set_page(*id)?;
            let page = e.node(*id)?;
            let shown: Vec<NodeId> = page.children.iter().copied().filter(|c| e.doc.get(*c).is_some_and(|n| n.visible)).collect();
            if shown.is_empty() {
                return Err(ToolError(format!("The page \"{}\" has no visible layers to export.", page.name)));
            }
            Ok(shown)
        }
        What::Layers(ids) => {
            for id in ids {
                if matches!(e.node(*id)?.kind, NodeKind::Page { .. }) {
                    return Err(ToolError(format!("{} is a page, not a layer.", id.0)));
                }
                if let Some(n) = e.doc.get_mut(*id) {
                    n.visible = true;
                }
            }
            Ok(ids.clone())
        }
    }
}

/// The one thing to draw.
fn target(e: &mut Editor, what: &What, layers: &[NodeId]) -> Result<NodeId, ToolError> {
    match (what, layers) {
        (What::Page(page), _) => Ok(*page),
        (_, [only]) => Ok(*only),
        _ => Ok(e.group(layers)?),
    }
}

fn check_size(doc: &Document, target: NodeId, scale: f32) -> Result<(), ToolError> {
    let b = render_bounds(doc, target);
    let (w, h) = (b.w * scale, b.h * scale);
    if w <= MAX_SIDE && h <= MAX_SIDE && w * h <= MAX_PIXELS {
        return Ok(());
    }
    let fits = (MAX_SIDE / b.w.max(b.h)).min((MAX_PIXELS / (b.w * b.h)).sqrt());
    let hint = if fits >= MIN_SCALE { format!("Use a scale of {:.2} or less.", (fits * 100.).floor() / 100.) } else { "Export single layers instead.".into() };
    Err(ToolError(format!("The picture would have {w:.0} by {h:.0} pixels, which is too large. {hint}")))
}

/// One PDF page for each frame. Whatever is not in a frame is put on a sheet first: one for each of
/// the asked layers, and one after the frames for a whole page. A board is one drawing.
fn pdf(e: &mut Editor, whole_page: bool, layers: Vec<NodeId>) -> Result<Pdf, ToolError> {
    let is_frame = |e: &Editor, id: NodeId| e.doc.get(id).is_some_and(|n| matches!(n.kind, NodeKind::Frame(_)));
    let shown = |e: &Editor, id: NodeId| {
        let world = e.doc.world_transform(id);
        util::aabb_of(&util::rect_corners(&render_bounds(&e.doc, id)).map(|p| world.apply(p)))
    };
    let mut frames = Vec::new();
    if whole_page {
        let is_board = e.doc.kind == vds_doc::DocumentKind::Board;
        let (own, loose): (Vec<NodeId>, Vec<NodeId>) = layers.into_iter().partition(|id| !is_board && is_frame(e, *id));
        frames = own;
        if let Some(area) = loose.iter().map(|id| shown(e, *id)).reduce(|a, b| a.union(&b)) {
            let name = e.page_node().name.clone();
            frames.push(sheet(e, &loose, area, name)?);
        }
    } else {
        for id in layers {
            let (area, name) = (shown(e, id), e.node(id)?.name.clone());
            frames.push(if is_frame(e, id) { id } else { sheet(e, &[id], area, name)? });
        }
    }
    let fits = |n: &Node| (1. ..=MAX_PDF_SIDE).contains(&n.size.x) && (1. ..=MAX_PDF_SIDE).contains(&n.size.y);
    if let Some(n) = frames.iter().filter_map(|id| e.doc.get(*id)).find(|n| !fits(n)) {
        return Err(ToolError(format!("\"{}\" is {:.0} by {:.0}. PDF pages must be from 1 to {MAX_PDF_SIDE} on each side.", n.name, n.size.x, n.size.y)));
    }
    export_pdf(&e.doc, &frames).map_err(ToolError)
}

/// A frame with the background of the page that covers `area` and holds `layers`.
fn sheet(e: &mut Editor, layers: &[NodeId], area: Rect, name: String) -> Result<NodeId, ToolError> {
    let page = layers.first().and_then(|id| e.doc.page_of(*id)).unwrap_or(e.page());
    let mut frame = Node::frame(NodeId(0), Rect::new(area.x, area.y, area.w.max(1.), area.h.max(1.)));
    frame.name = name;
    if let NodeKind::Page { background } = &e.node(page)?.kind {
        frame.fills = vec![Paint::solid(*background)];
    }
    let frame = e.insert(frame, page, None)?;
    e.move_to(layers, frame, 0)?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::Color;

    #[test]
    fn a_sheet_shows_what_the_picture_shows() {
        let mut doc = Document::new("t");
        let page = doc.add_page("P");
        let mut line = Node::new(NodeId(0), NodeKind::Line);
        line.size.x = 50.;
        (line.transform.tx, line.transform.ty) = (20., 30.);
        super::super::path::draw_stroke(&mut line);
        line.stroke.weight = 6.;
        let mut e = Editor::open(doc);
        let line = e.insert(line, page, None).unwrap();
        e.set_page_background(page, Color::rgb(1, 2, 3)).unwrap();
        let picture = vds_export::render_export(&e.doc, page, 1.).unwrap();
        let area = render_bounds(&e.doc, page);
        let sheet = sheet(&mut e, &[line], area, String::new()).unwrap();
        let drawn = vds_render::render_node(&e.doc, sheet, 1.).unwrap();
        assert_eq!((drawn.width(), drawn.height()), (picture.width(), picture.height()));
        assert_eq!(drawn.data(), picture.data());
    }

    #[test]
    fn presets_decide_size_and_format() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let mut node = Node::rectangle(NodeId(0), Rect::new(3., 4., 30., 10.));
        node.fills = vec![Paint::solid(Color::rgb(1, 2, 3))];
        node.visible = false;
        let id = e.insert(node, page, None).unwrap();
        let mut x = Exporter::new(e.doc.clone());
        let mut run = |format, constraint| x.render(id, &ExportPreset { format, constraint, suffix: String::new() });
        for (constraint, size) in [
            (ExportConstraint::Scale(1.5), (45, 15)),
            (ExportConstraint::Width(7.), (7, 2)),
            (ExportConstraint::Width(333.), (333, 111)),
            (ExportConstraint::Height(100.), (300, 100)),
        ] {
            for format in [ExportFileFormat::Png, ExportFileFormat::Jpg] {
                let made = image::load_from_memory(&run(format, constraint).unwrap()).unwrap();
                let (w, h) = (made.width(), made.height());
                assert!(w.abs_diff(size.0) == 0 && h.abs_diff(size.1) <= 1, "{constraint:?}: {w} by {h}");
                assert_eq!(made.to_rgba8().get_pixel(0, 0).0[3], 255);
            }
        }
        assert!(run(ExportFileFormat::Svg, ExportConstraint::Scale(2.)).unwrap().starts_with(b"<svg"));
        assert!(run(ExportFileFormat::Pdf, ExportConstraint::Scale(2.)).unwrap().starts_with(b"%PDF"));
        for bad in [ExportConstraint::Width(16_000.), ExportConstraint::Scale(0.), ExportConstraint::Scale(f32::NAN), ExportConstraint::Scale(1e9)] {
            assert!(run(ExportFileFormat::Png, bad).is_err());
        }
        assert!(x.render(page, &ExportPreset::default()).is_err() && x.render(NodeId(999), &ExportPreset::default()).is_err());
        assert_eq!(x.e.doc.get(id), e.doc.get(id));
    }

    #[test]
    fn a_line_and_a_page_can_be_pdf_pages() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let mut line = Node::new(NodeId(0), NodeKind::Line);
        line.size.x = 50.;
        super::super::path::draw_stroke(&mut line);
        let line = e.insert(line, page, None).unwrap();
        for what in [What::Page(page), What::Layers(vec![line])] {
            assert!(render(e.doc.clone(), &what, Format::Pdf, 1.).unwrap().starts_with(b"%PDF"));
        }
        e.edit_nodes(&[line], |n| n.size.x = 30_000.).unwrap();
        let error = render(e.doc.clone(), &What::Page(page), Format::Pdf, 1.).unwrap_err().to_string();
        assert!(error.contains("19200"), "{error}");
    }
}
