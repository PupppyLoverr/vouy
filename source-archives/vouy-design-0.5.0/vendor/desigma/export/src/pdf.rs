//! PDF export with one page for each frame.
//!
//! Shapes, strokes, linear and radial gradients, clips, masks and opacity are PDF objects. Text is
//! text of embedded fonts with every glyph where the app draws it. What PDF has no words for, such
//! as shadows and glass, is a picture of just that part, and [`Pdf::notes`] says which layers have
//! one. Each design pixel is 0.75 points.

mod file;
mod font;

use file::{num, pack, text, Content, File, Kind};
use font::Fonts;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use tiny_skia as sk;
use vds_doc::{
    resolve_node, shown_effects, Action, BlendMode, Brush, Document, Effect, GradientStop, ImageScaleMode, Node, NodeId, NodeKind, Paint, PaintKind, PathCmd,
    StrokeAlign, StrokeCap, Trigger,
};
use vds_render::{board, vectorops, EffectPart, PlacedGlyph, PlacedText};

const MAX_PAGES: usize = 500;
const MAX_SIDE: f32 = 19_200.0;
const POINTS: f32 = 0.75;
/// Pixels of a picture for each design pixel.
const SCALE: f32 = 2.0;
const MAX_PICTURE_SIDE: f32 = 8192.0;
const MAX_PICTURE_PIXELS: f32 = 16e6;
const MAX_TILES: f32 = 2000.0;
const MAX_LINKS: usize = 5000;
const MAX_URL: usize = 2000;

type Paths = Vec<(sk::Path, sk::FillRule)>;
/// Left, top, right and bottom, in design pixels of the page.
type Area = (f32, f32, f32, f32);

pub struct Pdf {
    pub bytes: Vec<u8>,
    /// What became a picture, in plain sentences.
    pub notes: Vec<String>,
}

/// Exports one PDF page for each frame, in this order. Empty lists, other layers, sizes that do not
/// fit a page and files that get too large are errors.
pub fn export_pdf(doc: &Document, frames: &[NodeId]) -> Result<Pdf, String> {
    if frames.is_empty() {
        return Err("There are no frames to export.".into());
    }
    if frames.len() > MAX_PAGES {
        return Err(format!("Export at most {MAX_PAGES} frames at a time."));
    }
    for id in frames {
        let node = doc.get(*id).ok_or_else(|| format!("Frame {} no longer exists.", id.0))?;
        if !matches!(node.kind, NodeKind::Frame(_)) {
            return Err(format!("{} is not a frame.", node.name));
        }
        if !(1.0..=MAX_SIDE).contains(&node.size.x) || !(1.0..=MAX_SIDE).contains(&node.size.y) {
            return Err("The sides of a frame must be from 1 to 19200 pixels.".into());
        }
    }
    // Layers in layers in layers need more stack than a thread has by default.
    std::thread::scope(|s| {
        let work = std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, || Painter::new(doc, frames).run());
        work.map_err(|e| e.to_string())?.join().unwrap_or_else(|_| Err("The PDF could not be made.".into()))
    })
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Note {
    Shadow,
    Glass,
    Grain,
    Texture,
    Blur,
    Gradient,
    Picture,
    Tape,
    Page,
    Font,
}

impl Note {
    fn says(self) -> &'static str {
        match self {
            Self::Shadow => "Shadows are pictures in the PDF",
            Self::Glass => "Glass and background blur are pictures in the PDF",
            Self::Grain => "Noise is a picture in the PDF",
            Self::Texture => "Layers with a texture are pictures in the PDF. Their text can still be selected",
            Self::Blur => "Blurred layers are pictures in the PDF and their text cannot be selected",
            Self::Gradient => "Angular and diamond gradients are pictures in the PDF",
            Self::Picture => "Some picture fills were drawn again as pictures in the PDF",
            Self::Tape => "Tape is a picture in the PDF",
            Self::Page => "PDF has no linear burn and linear dodge, so these pages are pictures. Their text can still be selected",
            Self::Font => "Some fonts do not allow embedding, so their letters are shapes in the PDF. The text can still be selected",
        }
    }
}

struct Picture {
    number: usize,
    size: (u32, u32),
}

struct Link {
    area: Area,
    action: String,
}

struct Painter<'a> {
    doc: &'a Document,
    frames: &'a [NodeId],
    file: File,
    fonts: Fonts,
    /// Pictures of the document by their name and colour changes.
    pictures: HashMap<(String, [u32; 7]), Option<Picture>>,
    /// Drawn pictures by their content.
    drawn: HashMap<(u64, u64), usize>,
    states: HashMap<String, usize>,
    notes: BTreeMap<Note, Vec<String>>,
    pages: Vec<usize>,
    links: Vec<Link>,
    /// Only text that is not seen is written, because a picture shows the rest.
    hidden: bool,
    in_mask: bool,
    frame: NodeId,
}

fn matrix(t: &sk::Transform) -> String {
    [t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].map(|v| num(v, 6)).join(" ")
}

fn to_sk(a: &vds_doc::Affine) -> sk::Transform {
    sk::Transform::from_row(a.a, a.b, a.c, a.d, a.tx, a.ty)
}

fn both(a: Area, b: Area) -> Area {
    (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3))
}

fn is_empty(a: Area) -> bool {
    !(a.2 > a.0 && a.3 > a.1)
}

fn area_of(ts: &sk::Transform, x0: f32, y0: f32, x1: f32, y1: f32) -> Area {
    let mut p = [sk::Point::from_xy(x0, y0), sk::Point::from_xy(x1, y0), sk::Point::from_xy(x1, y1), sk::Point::from_xy(x0, y1)];
    ts.map_points(&mut p);
    let least = |f: fn(&sk::Point) -> f32| p.iter().map(f).fold(f32::MAX, f32::min);
    let most = |f: fn(&sk::Point) -> f32| p.iter().map(f).fold(f32::MIN, f32::max);
    (least(|p| p.x), least(|p| p.y), most(|p| p.x), most(|p| p.y))
}

fn outline(path: &sk::Path) -> String {
    let mut out = String::new();
    let mut add = |points: &[sk::Point], op: &str| {
        for p in points {
            out.push_str(&num(p.x, 4));
            out.push(' ');
            out.push_str(&num(p.y, 4));
            out.push(' ');
        }
        out.push_str(op);
        out.push('\n');
    };
    let mut last = sk::Point::zero();
    let part = |a: sk::Point, b: sk::Point| sk::Point::from_xy(a.x + (b.x - a.x) * 2.0 / 3.0, a.y + (b.y - a.y) * 2.0 / 3.0);
    for s in path.segments() {
        match s {
            sk::PathSegment::MoveTo(p) => {
                add(&[p], "m");
                last = p;
            }
            sk::PathSegment::LineTo(p) => {
                add(&[p], "l");
                last = p;
            }
            sk::PathSegment::QuadTo(c, p) => {
                add(&[part(last, c), part(p, c), p], "c");
                last = p;
            }
            sk::PathSegment::CubicTo(a, b, p) => {
                add(&[a, b, p], "c");
                last = p;
            }
            sk::PathSegment::Close => add(&[], "h"),
        }
    }
    out
}

fn star(rule: sk::FillRule) -> &'static str {
    if rule == sk::FillRule::EvenOdd { "*" } else { "" }
}

fn from_doc(paths: &[vds_doc::Path]) -> Paths {
    let made = paths.iter().filter_map(|p| {
        let mut pb = sk::PathBuilder::new();
        for c in &p.cmds {
            match *c {
                PathCmd::MoveTo(v) => pb.move_to(v.x, v.y),
                PathCmd::LineTo(v) => pb.line_to(v.x, v.y),
                PathCmd::QuadTo(a, v) => pb.quad_to(a.x, a.y, v.x, v.y),
                PathCmd::CubicTo(a, b, v) => pb.cubic_to(a.x, a.y, b.x, b.y, v.x, v.y),
                PathCmd::Close => pb.close(),
            }
        }
        let rule = if p.fill_rule == vds_doc::FillRule::EvenOdd { sk::FillRule::EvenOdd } else { sk::FillRule::Winding };
        Some((pb.finish()?, rule))
    });
    made.collect()
}

/// The name of a blend mode in PDF, or nothing for the two it does not have.
fn blend_name(b: BlendMode) -> Option<&'static str> {
    Some(match b {
        BlendMode::Normal | BlendMode::PassThrough => "Normal",
        BlendMode::Darken => "Darken",
        BlendMode::Multiply => "Multiply",
        BlendMode::ColorBurn => "ColorBurn",
        BlendMode::Lighten => "Lighten",
        BlendMode::Screen => "Screen",
        BlendMode::ColorDodge => "ColorDodge",
        BlendMode::Overlay => "Overlay",
        BlendMode::SoftLight => "SoftLight",
        BlendMode::HardLight => "HardLight",
        BlendMode::Difference => "Difference",
        BlendMode::Exclusion => "Exclusion",
        BlendMode::Hue => "Hue",
        BlendMode::Saturation => "Saturation",
        BlendMode::Color => "Color",
        BlendMode::Luminosity => "Luminosity",
        BlendMode::LinearBurn | BlendMode::LinearDodge => return None,
    })
}

/// The size of a JPEG that a PDF can hold as it is, and whether it is grey.
fn plain_jpeg(data: &[u8]) -> Option<(u32, u32, bool)> {
    let mut at = 2;
    if data.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    loop {
        if *data.get(at)? != 0xFF {
            return None;
        }
        let kind = *data.get(at + 1)?;
        if kind == 0xFF {
            at += 1;
            continue;
        }
        let word = |i: usize| Some(u16::from_be_bytes([*data.get(i)?, *data.get(i + 1)?]) as usize);
        let len = word(at + 2)?;
        match kind {
            0xC0..=0xC2 => {
                let (bits, h, w, parts) = (*data.get(at + 4)?, word(at + 5)?, word(at + 7)?, *data.get(at + 9)?);
                return (bits == 8 && w > 0 && h > 0 && matches!(parts, 1 | 3)).then_some((w as u32, h as u32, parts == 1));
            }
            0x01 | 0xC3 | 0xC5..=0xCF | 0xD0..=0xDA if kind != 0xC4 => return None,
            _ => at += 2 + len.max(2),
        }
    }
}

/// The part of a picture that is not empty, with a pixel around it, and where it starts.
fn trimmed(pm: sk::Pixmap) -> Option<(u32, u32, sk::Pixmap)> {
    let (w, h) = (pm.width(), pm.height());
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (y, row) in (0..h).zip(pm.pixels().chunks_exact(w as usize)) {
        let Some(first) = row.iter().position(|p| p.alpha() > 0) else { continue };
        let last = row.iter().rposition(|p| p.alpha() > 0).unwrap_or(first);
        (x0, x1) = (x0.min(first as u32), x1.max(last as u32 + 1));
        (y0, y1) = (y0.min(y), y + 1);
    }
    if x1 == 0 {
        return None;
    }
    let (x0, y0, x1, y1) = (x0.saturating_sub(1), y0.saturating_sub(1), (x1 + 1).min(w), (y1 + 1).min(h));
    if (x0, y0, x1, y1) == (0, 0, w, h) {
        return Some((0, 0, pm));
    }
    let part = pm.clone_rect(sk::IntRect::from_ltrb(x0 as i32, y0 as i32, x1 as i32, y1 as i32)?)?;
    Some((x0, y0, part))
}

/// A web, mail or phone address that is safe to put into a file, with other characters escaped.
fn address(url: &str) -> Option<String> {
    let url = url.trim();
    let scheme = url.split(':').next()?.to_ascii_lowercase();
    let known = matches!(scheme.as_str(), "http" | "https" | "mailto" | "tel") && url.len() > scheme.len() + 1;
    if !known || url.len() > MAX_URL || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let plain = |b: u8| b.is_ascii_graphic() && !b"()<>\\\"".contains(&b);
    Some(url.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect())
}

fn draws_children(n: &Node) -> bool {
    !n.children.is_empty() && !matches!(n.kind, NodeKind::BooleanOp(_))
}

fn clips(n: &Node) -> bool {
    n.kind.frame_props().is_some_and(|f| f.clips_content)
}

fn strokes(n: &Node) -> Vec<Paint> {
    if !(n.stroke.weight > 0.0 && n.stroke.weight.is_finite()) && n.stroke.side_weights.is_none() {
        return Vec::new();
    }
    n.stroke.paints.iter().filter(|p| p.visible).cloned().collect()
}

impl<'a> Painter<'a> {
    fn new(doc: &'a Document, frames: &'a [NodeId]) -> Self {
        let mut file = File::new();
        let pages = frames.iter().map(|_| file.alloc()).collect();
        Self {
            doc,
            frames,
            file,
            fonts: Fonts::default(),
            pictures: HashMap::new(),
            drawn: HashMap::new(),
            states: HashMap::new(),
            notes: BTreeMap::new(),
            pages,
            links: Vec::new(),
            hidden: false,
            in_mask: false,
            frame: frames[0],
        }
    }

    fn run(mut self) -> Result<Pdf, String> {
        let tree = self.file.alloc();
        for (i, id) in self.frames.iter().enumerate() {
            self.page(tree, i, *id);
            if self.file.full {
                break;
            }
        }
        let kids: String = self.pages.iter().map(|p| format!("{p} 0 R ")).collect();
        self.file.put(tree, format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", self.pages.len()).as_bytes());
        std::mem::take(&mut self.fonts).write(&mut self.file);
        let outlines = self.bookmarks();
        let catalog = self.file.add(&format!("<< /Type /Catalog /Pages {tree} 0 R{outlines} /ViewerPreferences << /DisplayDocTitle true >> >>"));
        let title = match self.frames {
            [only] => self.doc.get(*only).map(|n| n.name.as_str()).filter(|n| !n.trim().is_empty()).unwrap_or(&self.doc.name),
            _ => &self.doc.name,
        };
        let title: String = title.chars().take(500).collect();
        let info = self.file.add(&format!("<< /Title {} /Creator {} /Producer {} >>", text(&title), text("vo.uy Design"), text("vo.uy Design")));
        let notes = self.notes.iter().map(|(kind, names)| {
            let shown: Vec<String> = names.iter().take(3).map(|n| format!("\"{n}\"")).collect();
            let more = names.len().saturating_sub(3);
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            format!("{}: {}{more}.", kind.says(), shown.join(", "))
        });
        let notes = notes.collect();
        Ok(Pdf { bytes: self.file.finish(catalog, info)?, notes })
    }

    /// The names of the frames as a table of contents.
    fn bookmarks(&mut self) -> String {
        if self.frames.len() < 2 {
            return String::new();
        }
        let root = self.file.alloc();
        let items: Vec<usize> = self.frames.iter().map(|_| self.file.alloc()).collect();
        for (i, id) in self.frames.iter().enumerate() {
            let name: String = self.doc.get(*id).map(|n| n.name.chars().take(200).collect()).unwrap_or_default();
            let mut body = format!("<< /Title {} /Parent {root} 0 R /Dest [{} 0 R /Fit]", text(&name), self.pages[i]);
            if i > 0 {
                body += &format!(" /Prev {} 0 R", items[i - 1]);
            }
            if let Some(next) = items.get(i + 1) {
                body += &format!(" /Next {next} 0 R");
            }
            self.file.put(items[i], (body + " >>").as_bytes());
        }
        let body = format!("<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>", items[0], items[items.len() - 1], items.len());
        self.file.put(root, body.as_bytes());
        format!(" /Outlines {root} 0 R")
    }

    fn page(&mut self, tree: usize, index: usize, id: NodeId) {
        let Some(node) = self.doc.get(id) else { return };
        let node = resolve_node(self.doc, node).into_owned();
        self.frame = id;
        let (w, h) = (node.size.x, node.size.y);
        let whole = (0.0, 0.0, w, h);
        let mut c = Content::default();
        c.push(&format!("{POINTS} 0 0 -{POINTS} 0 {} cm", num(h * POINTS, 4)));
        // The frame is drawn as if its corner were that of the page.
        if self.has_linear_blend(&node) {
            self.note(Note::Page, &node.name);
            let doc = self.doc;
            self.picture(&mut c, whole, "", |ts, pm| {
                if let Some(all) = vds_render::render_node(doc, id, ts.sx) {
                    pm.draw_pixmap(0, 0, all.as_ref(), &sk::PixmapPaint::default(), sk::Transform::identity(), None);
                }
            });
            self.hidden = true;
        }
        self.node(&mut c, &node, sk::Transform::identity(), whole);
        self.hidden = false;
        let code = self.file.packed("", c.code.as_bytes());
        let links: Vec<String> = std::mem::take(&mut self.links)
            .iter()
            .map(|l| {
                let (x0, y0, x1, y1) = l.area;
                let rect = [x0, h - y1, x1, h - y0].map(|v| num(v * POINTS, 3)).join(" ");
                format!("<< /Type /Annot /Subtype /Link /Rect [{rect}] /Border [0 0 0] /F 4 {} >>", l.action)
            })
            .collect();
        let links = if links.is_empty() { String::new() } else { format!(" /Annots [{}]", links.join(" ")) };
        let size = format!("[0 0 {} {}]", num(w * POINTS, 4), num(h * POINTS, 4));
        let body = format!(
            "<< /Type /Page /Parent {tree} 0 R /MediaBox {size} /CropBox {size} /TrimBox {size} /Group << /S /Transparency /CS /DeviceRGB /I true >> /Resources {} /Contents {code} 0 R{links} >>",
            c.resources()
        );
        self.file.put(self.pages[index], body.as_bytes());
    }

    fn note(&mut self, kind: Note, name: &str) {
        let short: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
        let names = self.notes.entry(kind).or_default();
        if !names.contains(&short) {
            names.push(short);
        }
    }

    fn has_linear_blend(&self, n: &Node) -> bool {
        let odd = |b: BlendMode| blend_name(b).is_none();
        let paint = |list: &[Paint]| list.iter().any(|p| p.visible && odd(p.blend));
        let in_text = match &n.kind {
            NodeKind::Text(t) => paint(&t.style.fills) || t.runs.iter().any(|r| paint(&r.style.fills)),
            _ => false,
        };
        let noise = shown_effects(&n.effects).any(|e| matches!(e, Effect::Noise(e) if odd(e.blend)));
        n.visible
            && (odd(n.blend)
                || paint(&n.fills)
                || paint(&n.stroke.paints)
                || in_text
                || noise
                || (draws_children(n) && n.children.iter().any(|c| self.doc.get(*c).is_some_and(|c| self.has_linear_blend(c)))))
    }

    // ----- objects --------------------------------------------------------

    fn state(&mut self, c: &mut Content, body: &str) {
        let number = match self.states.get(body) {
            Some(number) => *number,
            None => {
                let number = self.file.add(&format!("<< /Type /ExtGState {body} >>"));
                self.states.insert(body.into(), number);
                number
            }
        };
        let name = c.name(Kind::State, number);
        c.push(&format!("{name} gs"));
    }

    fn look(&mut self, c: &mut Content, alpha: f32, blend: BlendMode) {
        let mut body = String::new();
        if alpha < 1.0 {
            let a = num(alpha.clamp(0.0, 1.0), 4);
            body = format!("/ca {a} /CA {a}");
        }
        let blend = blend_name(blend).unwrap_or("Normal");
        if blend != "Normal" {
            body += &format!(" /BM /{blend}");
        }
        if !body.is_empty() {
            self.state(c, &body);
        }
    }

    fn form(&mut self, c: Content, area: Area, grey: bool) -> usize {
        self.group(c, area, if grey { "DeviceGray" } else { "DeviceRGB" }, true)
    }

    fn group(&mut self, c: Content, area: Area, space: &str, alone: bool) -> usize {
        let dictionary = format!(
            "/Type /XObject /Subtype /Form /BBox [{} {} {} {}] /Group << /S /Transparency /CS /{space} /I {alone} >> /Resources {}",
            num(area.0, 3),
            num(area.1, 3),
            num(area.2, 3),
            num(area.3, 3),
            c.resources()
        );
        self.file.packed(&dictionary, c.code.as_bytes())
    }

    fn show(&mut self, c: &mut Content, object: usize) {
        let name = c.name(Kind::XObject, object);
        c.push(&format!("{name} Do"));
    }

    /// What follows shows only where the mask is opaque, or bright when it is grey.
    fn mask(&mut self, c: &mut Content, mask: Content, area: Area, grey: bool) {
        let form = self.form(mask, area, grey);
        let kind = if grey { "Luminosity" } else { "Alpha" };
        self.state(c, &format!("/SMask << /Type /Mask /S /{kind} /G {form} 0 R >>"));
    }

    fn clip(&mut self, c: &mut Content, paths: &[(sk::Path, sk::FillRule)], ts: sk::Transform) {
        let mut code = String::new();
        for (p, _) in paths {
            code += &p.clone().transform(ts).map(|p| outline(&p)).unwrap_or_default();
        }
        if code.is_empty() {
            code = "0 0 m\n".into();
        }
        let rule = paths.first().map_or(sk::FillRule::Winding, |p| p.1);
        c.push(&format!("{code}W{} n", star(rule)));
    }

    /// Shows `inner` only inside or only outside of a shape.
    fn limit(&mut self, c: &mut Content, inner: Content, paths: &[(sk::Path, sk::FillRule)], ts: sk::Transform, area: Area, inside: bool) {
        if inside && (paths.len() == 1 || paths.iter().all(|p| p.1 == sk::FillRule::Winding)) {
            self.clip(c, paths, ts);
            return c.append(inner);
        }
        // One mask takes the place of another, so what is masked is a group. It still blends with what is below.
        let form = self.group(inner, area, "DeviceRGB", false);
        let mut m = Content::default();
        let (back, front) = if inside { ("0", "1") } else { ("1", "0") };
        m.push(&format!("{back} g {} {} {} {} re f {front} g", num(area.0, 3), num(area.1, 3), num(area.2 - area.0, 3), num(area.3 - area.1, 3)));
        for (p, rule) in paths {
            if let Some(p) = p.clone().transform(ts) {
                m.push(&format!("{}f{}", outline(&p), star(*rule)));
            }
        }
        self.mask(c, m, area, true);
        self.show(c, form);
    }

    // ----- pictures -------------------------------------------------------

    /// Puts pixels into the page that `draw` makes for `area`. It gets the transform from the page to the pixels.
    fn picture(&mut self, c: &mut Content, area: Area, before: &str, draw: impl FnOnce(sk::Transform, &mut sk::Pixmap)) {
        if self.hidden || is_empty(area) || self.file.full {
            return;
        }
        let (w, h) = (area.2 - area.0, area.3 - area.1);
        let s = SCALE.min(MAX_PICTURE_SIDE / (w.max(h) + 2.0)).min((MAX_PICTURE_PIXELS / (w * h)).sqrt());
        let (x0, y0) = ((area.0 * s).floor(), (area.1 * s).floor());
        let (pw, ph) = ((area.2 * s).ceil() - x0, (area.3 * s).ceil() - y0);
        let Some(mut pm) = sk::Pixmap::new(pw.max(1.0) as u32, ph.max(1.0) as u32) else { return };
        draw(sk::Transform::from_row(s, 0.0, 0.0, s, -x0, -y0), &mut pm);
        let Some((left, top, pm)) = trimmed(pm) else { return };
        let (x0, y0) = (x0 + left as f32, y0 + top as f32);
        let Some(number) = self.pixels(&pm) else { return };
        let name = c.name(Kind::XObject, number);
        let (w, h) = (pm.width() as f32 / s, pm.height() as f32 / s);
        c.push(&format!("q {before} {} 0 0 {} {} {} cm {name} Do Q", num(w, 4), num(-h, 4), num(x0 / s, 4), num(y0 / s + h, 4)));
    }

    /// The object for these pixels, or nothing when none of them shows.
    fn pixels(&mut self, pm: &sk::Pixmap) -> Option<usize> {
        if pm.pixels().iter().all(|p| p.alpha() == 0) {
            return None;
        }
        let hash = |seed: u64| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (seed, pm.width(), pm.height(), pm.data()).hash(&mut h);
            h.finish()
        };
        let key = (hash(1), hash(2));
        if let Some(number) = self.drawn.get(&key) {
            return Some(*number);
        }
        let mut rgb = Vec::with_capacity(pm.pixels().len() * 3);
        let mut alpha = Vec::with_capacity(pm.pixels().len());
        for p in pm.pixels() {
            let p = p.demultiply();
            rgb.extend([p.red(), p.green(), p.blue()]);
            alpha.push(p.alpha());
        }
        let size = format!("/Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent 8 /Interpolate true", pm.width(), pm.height());
        let mask = alpha.iter().any(|a| *a < 255).then(|| self.file.stream(&format!("{size} /ColorSpace /DeviceGray /Filter /FlateDecode"), &pack(&alpha)));
        let mask = mask.map(|m| format!(" /SMask {m} 0 R")).unwrap_or_default();
        let number = self.file.stream(&format!("{size} /ColorSpace /DeviceRGB{mask} /Filter /FlateDecode"), &pack(&rgb));
        self.drawn.insert(key, number);
        Some(number)
    }

    /// The object for a picture of the document. A JPEG keeps its bytes.
    fn image(&mut self, name: &str, adjust: &vds_doc::ImageAdjust) -> Option<(usize, (u32, u32))> {
        let key = (name.to_string(), adjust.values().map(f32::to_bits));
        if !self.pictures.contains_key(&key) {
            let plain = adjust.values().iter().all(|v| *v == 0.0);
            let bytes = self.doc.images.get(name)?;
            // Damaged files do not show in the app, so they have no place here either.
            let shown = if plain { vds_render::decoded_image(self.doc, name) } else { vds_render::adjusted_image(self.doc, name, adjust) };
            let made = shown.and_then(|pm| {
                let size = (pm.width(), pm.height());
                let kept = plain_jpeg(bytes.as_slice()).filter(|(w, h, _)| plain && (*w, *h) == size);
                let number = match kept {
                    Some((w, h, grey)) => self.file.stream(
                        &format!(
                            "/Type /XObject /Subtype /Image /Width {w} /Height {h} /BitsPerComponent 8 /Interpolate true /ColorSpace /Device{} /Filter /DCTDecode",
                            if grey { "Gray" } else { "RGB" }
                        ),
                        bytes.as_slice(),
                    ),
                    None => self.pixels(&pm)?,
                };
                Some(Picture { number, size })
            });
            self.pictures.insert(key.clone(), made);
        }
        self.pictures.get(&key)?.as_ref().map(|p| (p.number, p.size))
    }

    // ----- paint ----------------------------------------------------------

    /// Fills paths. `margin` is how far they may reach past the layer.
    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, c: &mut Content, n: &Node, paths: &[(sk::Path, sk::FillRule)], ts: sk::Transform, paint: &Paint, alpha: f32, margin: f32, area: Area) {
        if self.hidden || !paint.visible || paint.opacity <= 0.0 {
            return;
        }
        let a = (alpha * paint.opacity).clamp(0.0, 1.0);
        for (path, rule) in paths {
            let Some(at) = path.clone().transform(ts) else { continue };
            let b = at.bounds();
            let seen = both(area, (b.left() - 1.0, b.top() - 1.0, b.right() + 1.0, b.bottom() + 1.0));
            if is_empty(seen) {
                continue;
            }
            c.push("q");
            if let PaintKind::Solid(color) = &paint.kind {
                self.look(c, a * color.a, paint.blend);
                c.push(&format!("{} rg\n{}f{}", rgb(color), outline(&at), star(*rule)));
            } else {
                self.look(c, if matches!(paint.kind, PaintKind::Image { .. }) { a } else { 1.0 }, paint.blend);
                self.clip(c, &[(path.clone(), *rule)], ts);
                self.cover(c, n, ts, paint, a, margin, seen);
            }
            c.push("Q");
        }
    }

    /// Covers the clipped area with a gradient or a picture.
    #[allow(clippy::too_many_arguments)]
    fn cover(&mut self, c: &mut Content, n: &Node, ts: sk::Transform, paint: &Paint, alpha: f32, margin: f32, seen: Area) {
        match &paint.kind {
            PaintKind::LinearGradient { handles, stops } | PaintKind::RadialGradient { handles, stops } => {
                let [h0, h1, h2] = *handles;
                let unit = sk::Transform::from_row(h1.x - h0.x, h1.y - h0.y, h2.x - h0.x, h2.y - h0.y, h0.x, h0.y);
                let at = ts.pre_scale(n.size.x, n.size.y).pre_concat(unit);
                if at.invert().is_none() || stops.is_empty() {
                    return;
                }
                let form = if matches!(paint.kind, PaintKind::RadialGradient { .. }) { "/ShadingType 3 /Coords [0 0 0 0 0 1]" } else { "/ShadingType 2 /Coords [0 0 1 0]" };
                let first = stops[0].color.a;
                if stops.iter().all(|s| s.color.a == first) {
                    self.look(c, first * alpha, BlendMode::Normal);
                } else {
                    let mut m = Content::default();
                    let shade = self.shading(form, "DeviceGray", stops, |s| num((s.color.a * alpha).clamp(0.0, 1.0), 4));
                    let name = m.name(Kind::Shading, shade);
                    m.push(&format!("{} cm {name} sh", matrix(&at)));
                    self.mask(c, m, seen, true);
                }
                let shade = self.shading(form, "DeviceRGB", stops, |s| rgb(&s.color));
                let name = c.name(Kind::Shading, shade);
                c.push(&format!("{} cm {name} sh", matrix(&at)));
            }
            PaintKind::Image { image_ref, scale_mode, props } => {
                let Some((number, (w, h))) = self.image(image_ref, &props.adjust) else { return };
                let (w, h) = (w as f32, h as f32);
                let Some(place) = props.placement(*scale_mode, n.size, w, h) else { return };
                let place = ts.pre_concat(to_sk(&place));
                let Some(back) = place.invert() else { return };
                let mut tiles = (0.0, 0.0, 0.0, 0.0);
                if *scale_mode == ImageScaleMode::Tile {
                    let b = area_of(&back, seen.0, seen.1, seen.2, seen.3);
                    tiles = ((b.0 / w).floor(), (b.1 / h).floor(), (b.2 / w).ceil() - 1.0, (b.3 / h).ceil() - 1.0);
                }
                let count = (tiles.2 - tiles.0 + 1.0) * (tiles.3 - tiles.1 + 1.0);
                if count > MAX_TILES || (margin > 0.0 && *scale_mode != ImageScaleMode::Tile) {
                    self.note(Note::Picture, &n.name);
                    return self.painted(c, n, ts, paint, margin, seen);
                }
                let name = c.name(Kind::XObject, number);
                let (mut y, last) = (tiles.1, tiles.3);
                while y <= last {
                    let mut x = tiles.0;
                    while x <= tiles.2 {
                        let at = place.pre_translate(x * w, y * h).pre_concat(sk::Transform::from_row(w, 0.0, 0.0, -h, 0.0, h));
                        c.push(&format!("q {} cm {name} Do Q", matrix(&at)));
                        x += 1.0;
                    }
                    y += 1.0;
                }
            }
            PaintKind::AngularGradient { .. } | PaintKind::DiamondGradient { .. } => {
                self.note(Note::Gradient, &n.name);
                self.look(c, alpha, BlendMode::Normal);
                self.painted(c, n, ts, paint, margin, seen);
            }
            PaintKind::Solid(_) => {}
        }
    }

    /// A paint as pixels. Its opacity is set outside.
    fn painted(&mut self, c: &mut Content, n: &Node, ts: sk::Transform, paint: &Paint, margin: f32, seen: Area) {
        let paint = Paint { opacity: 1.0, ..paint.clone() };
        let doc = self.doc;
        self.picture(c, seen, "", |to, pm| vds_render::render_paint(doc, &paint, n.size, to.pre_concat(ts), 1.0, margin, pm));
    }

    fn shading(&mut self, form: &str, space: &str, stops: &[GradientStop], value: impl Fn(&GradientStop) -> String) -> usize {
        let mut all: Vec<GradientStop> = stops.iter().map(|s| GradientStop { pos: if s.pos > 0.0 { s.pos.min(1.0) } else { 0.0 }, ..*s }).collect();
        all.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        all.insert(0, GradientStop { pos: 0.0, ..all[0] });
        all.push(GradientStop { pos: 1.0, ..all[all.len() - 1] });
        // Two stops in one place make a hard edge and need no part of their own.
        let parts: Vec<_> = all.windows(2).filter(|w| w[1].pos - w[0].pos > 1e-5).collect();
        let functions: String =
            parts.iter().map(|w| format!("<< /FunctionType 2 /Domain [0 1] /C0 [{}] /C1 [{}] /N 1 >> ", value(&w[0]), value(&w[1]))).collect();
        let bounds: String = parts.iter().skip(1).map(|w| num(w[0].pos, 6) + " ").collect();
        let encode = "0 1 ".repeat(parts.len());
        let function = format!("<< /FunctionType 3 /Domain [0 1] /Functions [{functions}] /Bounds [{bounds}] /Encode [{encode}] >>");
        self.file.add(&format!("<< {form} /ColorSpace /{space} /Extend [true true] /Function {function} >>"))
    }

    // ----- layers ---------------------------------------------------------

    fn children(&mut self, c: &mut Content, list: &[NodeId], parent: sk::Transform, area: Area) {
        let doc = self.doc;
        for (i, id) in list.iter().enumerate() {
            let Some(child) = board::get(doc, *id) else { continue };
            let child = &*resolve_node(doc, &child);
            let ts = parent.pre_concat(to_sk(&child.transform));
            if !child.is_mask {
                self.node(c, child, ts, area);
                continue;
            }
            if !child.visible {
                continue;
            }
            // A mask is for the layers above it in the same parent.
            if self.hidden {
                return self.children(c, &list[i + 1..], parent, area);
            }
            let mut layer = Content::default();
            self.children(&mut layer, &list[i + 1..], parent, area);
            let mut shape = child.clone();
            shape.blend = BlendMode::Normal;
            shape.effects.clear();
            shape.stroke.paints.clear();
            if !matches!(shape.kind, NodeKind::Text(_) | NodeKind::Group) && !shape.fills.iter().any(|p| p.visible) {
                shape.fills = vec![Paint::solid(vds_doc::Color::BLACK)];
            }
            let mut m = Content::default();
            let outer = std::mem::replace(&mut self.in_mask, true);
            self.node(&mut m, &shape, ts, area);
            self.in_mask = outer;
            let layer = self.form(layer, area, false);
            c.push("q");
            self.mask(c, m, area, false);
            self.show(c, layer);
            c.push("Q");
            return;
        }
    }

    fn node(&mut self, c: &mut Content, n: &Node, ts: sk::Transform, area: Area) {
        if !n.visible || matches!(n.kind, NodeKind::Unknown { .. } | NodeKind::Page { .. }) || self.file.full || is_empty(area) {
            return;
        }
        if board::lowers(self.doc, n) {
            if let Some(body) = board::lower(self.doc, n) {
                self.node(c, &body, ts, area);
            }
            return;
        }
        let has_kids = draws_children(n);
        let m = vds_render::node_margin(n);
        let bb = area_of(&ts, -m, -m, n.size.x + m, n.size.y + m);
        let near = both(area, (bb.0 - 1.0, bb.1 - 1.0, bb.2 + 1.0, bb.3 + 1.0));
        if (!has_kids || clips(n)) && is_empty(near) && !matches!(n.kind, NodeKind::Text(_)) {
            return;
        }
        self.link(n, &ts, area);
        let shown = |test: fn(&Effect) -> bool| shown_effects(&n.effects).any(test);
        let blurred = shown(|e| matches!(e, Effect::LayerBlur { .. }) && e.blur_radius() > 0.0);
        let textured = shown(|e| matches!(e, Effect::Texture(t) if t.radius > 0.0));
        let taped = matches!(n.brush, Some(Brush::Washi(_)));
        let opacity = n.opacity.clamp(0.0, 1.0);
        let blends = !matches!(n.blend, BlendMode::Normal | BlendMode::PassThrough);
        if opacity <= 0.0 {
            return;
        }
        if blurred || textured || taped {
            if self.hidden && blurred {
                return;
            }
            if !self.hidden {
                self.note(if blurred { Note::Blur } else if textured { Note::Texture } else { Note::Tape }, &n.name);
                let doc = self.doc;
                let part = if has_kids && !clips(n) { area } else { near };
                let Some(back) = to_sk(&n.transform).invert() else { return };
                let parent = ts.pre_concat(back);
                c.push("q");
                self.look(c, 1.0, n.blend);
                self.picture(c, part, "", |to, pm| {
                    let grid = sk::Transform::from_scale(to.sx, to.sy);
                    vds_render::render_node_into(doc, n.id, to.pre_concat(parent), grid, pm);
                });
                c.push("Q");
            }
            if !blurred {
                let outer = std::mem::replace(&mut self.hidden, true);
                self.body(c, n, ts, 1.0, area);
                self.hidden = outer;
            }
            return;
        }
        let fills = match &n.kind {
            NodeKind::Text(t) => t.style.fills.iter().filter(|p| p.visible).count(),
            _ => n.fills.iter().filter(|p| p.visible).count(),
        };
        let parts = fills + strokes(n).len();
        let texts = matches!(&n.kind, NodeKind::Text(t) if !t.runs.is_empty() || t.style.decoration != vds_doc::TextDecoration::None);
        let layer = blends || (opacity < 1.0 && (has_kids || parts > 1 || texts || shown(|_| true)));
        if !layer || self.hidden {
            return self.body(c, n, ts, opacity, area);
        }
        let mut inner = Content::default();
        self.body(&mut inner, n, ts, 1.0, area);
        let form = self.form(inner, area, false);
        c.push("q");
        self.look(c, opacity, n.blend);
        self.show(c, form);
        c.push("Q");
    }

    fn body(&mut self, c: &mut Content, n: &Node, ts: sk::Transform, alpha: f32, area: Area) {
        let doc = self.doc;
        let shape = vds_render::outline_of(doc, n, 0.02);
        let m = vds_render::node_margin(n);
        let bb = area_of(&ts, -m, -m, n.size.x + m, n.size.y + m);
        let near = both(area, bb);
        let shows = |test: fn(&Effect) -> bool| shown_effects(&n.effects).any(test);
        if !self.hidden {
            if shows(|e| matches!(e, Effect::DropShadow { .. } | Effect::InnerShadow { .. })) {
                self.note(Note::Shadow, &n.name);
            }
            if shows(|e| matches!(e, Effect::DropShadow { show_behind: true, .. })) {
                self.effect(c, n, ts, EffectPart::ShadowsUnder, near);
            }
            if shows(|e| matches!(e, Effect::BackgroundBlur { .. } | Effect::Glass(_))) && !self.in_mask {
                self.note(Note::Glass, &n.name);
                self.behind(c, n, &ts, shape.as_ref());
            }
            if shows(|e| matches!(e, Effect::DropShadow { show_behind: false, .. })) {
                self.effect(c, n, ts, EffectPart::ShadowsAround, near);
            }
        }
        if let NodeKind::Text(t) = &n.kind {
            let placed = vds_render::placed_text(t, n.size);
            self.text(c, n, &placed, ts, alpha, area);
        } else if let Some(sh) = shape.as_ref().filter(|s| s.fillable) {
            for p in n.fills.iter().filter(|p| p.visible) {
                self.fill(c, n, sh.fill_paths(), ts, p, alpha, 0.0, area);
            }
        }
        if !self.hidden {
            if shows(|e| matches!(e, Effect::InnerShadow { .. })) {
                self.effect(c, n, ts, EffectPart::InnerShadows, near);
            }
            for e in shown_effects(&n.effects) {
                if let Effect::Noise(noise) = e {
                    self.note(Note::Grain, &n.name);
                    c.push("q");
                    self.look(c, 1.0, noise.blend);
                    let plain = vds_doc::NoiseEffect { blend: BlendMode::Normal, ..noise.clone() };
                    self.effect(c, n, ts, EffectPart::Noise(&plain), near);
                    c.push("Q");
                }
            }
            if let Some(sh) = &shape {
                self.stroke(c, n, sh, ts, alpha, area);
            }
        }
        if draws_children(n) {
            if !clips(n) {
                return self.children(c, &n.children, ts, area);
            }
            let Some(sh) = &shape else { return };
            let inside = sh.paths.iter().filter_map(|(p, _)| p.clone().transform(ts)).map(|p| p.bounds()).reduce(|a, b| a.join(&b).unwrap_or(a));
            let Some(b) = inside else { return };
            c.push("q");
            self.clip(c, &sh.paths, ts);
            self.children(c, &n.children, ts, both(area, (b.left(), b.top(), b.right(), b.bottom())));
            c.push("Q");
        }
    }

    fn effect(&mut self, c: &mut Content, n: &Node, ts: sk::Transform, part: EffectPart, area: Area) {
        let doc = self.doc;
        self.picture(c, area, "", |to, pm| {
            let grid = sk::Transform::from_scale(to.sx, to.sy);
            vds_render::render_effect(doc, n, to.pre_concat(ts), grid, part, pm);
        });
    }

    /// What glass and background blur make of the layers below.
    fn behind(&mut self, c: &mut Content, n: &Node, ts: &sk::Transform, shape: Option<&vds_render::NodeShape>) {
        let b = area_of(ts, 0.0, 0.0, n.size.x, n.size.y);
        let side = (b.2 - b.0).max(b.3 - b.1).max(1.0);
        let s = SCALE.min(4000.0 / side);
        let Some(made) = vds_render::render_backdrop(self.doc, self.frame, n.id, s, if shape.is_some() { 2 } else { 0 }) else { return };
        let Some(number) = self.pixels(&made.pixmap) else { return };
        c.push("q");
        if let Some(sh) = shape.filter(|s| s.fillable) {
            self.clip(c, sh.fill_paths(), *ts);
        }
        let name = c.name(Kind::XObject, number);
        let (w, h) = (made.pixmap.width() as f32 / s, made.pixmap.height() as f32 / s);
        c.push(&format!("{} 0 0 {} {} {} cm {name} Do", num(w, 4), num(-h, 4), num(made.origin.0 as f32 / s, 4), num(made.origin.1 as f32 / s + h, 4)));
        c.push("Q");
    }

    fn stroke(&mut self, c: &mut Content, n: &Node, sh: &vds_render::NodeShape, ts: sk::Transform, alpha: f32, area: Area) {
        let paints = strokes(n);
        if paints.is_empty() {
            return;
        }
        let m = vds_render::node_margin(n).max(1.0);
        let sides = n.stroke.side_weights.is_some() && sh.is_rect;
        if sh.stroke_paths.is_some() || sides {
            let Some(plan) = vds_render::stroke_plan(n, sh, 8.0) else { return };
            let mut inner = Content::default();
            for p in &paints {
                self.fill(&mut inner, n, &plan.outline, ts, p, alpha, m, area);
            }
            c.push("q");
            if plan.clip == vds_render::StrokeClip::Inside {
                self.limit(c, inner, sh.fill_paths(), ts, area, true);
            } else {
                c.append(inner);
            }
            c.push("Q");
            return;
        }
        if !(n.stroke.weight > 0.0 && n.stroke.weight.is_finite()) {
            return;
        }
        let caps = vectorops::vertex_caps(n);
        if caps.is_some() || (!sh.closed && vectorops::has_end_marks(n)) {
            let paths: Vec<_> = sh.paths.iter().map(|(p, _)| vectorops::sk_to_doc(p, vds_doc::FillRule::NonZero)).collect();
            let all = from_doc(&vectorops::marked_outline(&paths, &n.stroke, caps.as_deref()));
            for p in &paints {
                self.fill(c, n, &all, ts, p, alpha, m, area);
            }
            return;
        }
        let align = if sh.closed { n.stroke.align } else { StrokeAlign::Center };
        let width = if align == StrokeAlign::Center { n.stroke.weight } else { n.stroke.weight * 2.0 };
        let mut inner = Content::default();
        for p in &paints {
            self.line(&mut inner, n, &sh.paths, width, ts, p, alpha, m, area);
        }
        c.push("q");
        match align {
            StrokeAlign::Center => c.append(inner),
            a => self.limit(c, inner, sh.fill_paths(), ts, area, a == StrokeAlign::Inside),
        }
        c.push("Q");
    }

    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, c: &mut Content, n: &Node, paths: &[(sk::Path, sk::FillRule)], width: f32, ts: sk::Transform, p: &Paint, alpha: f32, margin: f32, area: Area) {
        let mut style = vds_render::node_stroke_style(n, width);
        if vectorops::vertex_caps(n).is_some() {
            style.line_cap = sk::LineCap::Butt;
        }
        let PaintKind::Solid(color) = &p.kind else {
            let all: Paths = paths.iter().filter_map(|(p, _)| Some((vds_render::stroke_outline(p, &style, 8.0)?, sk::FillRule::Winding))).collect();
            return self.fill(c, n, &all, ts, p, alpha, margin, area);
        };
        if p.opacity <= 0.0 {
            return;
        }
        c.push("q");
        self.look(c, alpha * p.opacity * color.a, p.blend);
        let cap = match n.stroke.cap {
            _ if style.line_cap == sk::LineCap::Butt => 0,
            StrokeCap::Round => 1,
            _ => 2,
        };
        let join = match style.line_join {
            sk::LineJoin::Round => 1,
            sk::LineJoin::Bevel => 2,
            _ => 0,
        };
        let limit = num(style.miter_limit.max(1.0), 3);
        c.push(&format!("{} RG {} w {cap} J {join} j {limit} M {} cm", rgb(color), num(width, 4), matrix(&ts)));
        if style.dash.is_some() {
            let twice = if n.stroke.dashes.len() % 2 == 1 { 2 } else { 1 };
            let list: Vec<String> = n.stroke.dashes.repeat(twice).iter().map(|d| num(*d, 4)).collect();
            c.push(&format!("[{}] 0 d", list.join(" ")));
        }
        for (path, _) in paths {
            c.push(&format!("{}S", outline(path)));
        }
        c.push("Q");
    }

    // ----- text -----------------------------------------------------------

    fn text(&mut self, c: &mut Content, n: &Node, t: &PlacedText, ts: sk::Transform, alpha: f32, area: Area) {
        let lines = strokes(n);
        // How the glyphs of each style are written: in a colour, unseen over their outlines, or not at all.
        let mut looks = Vec::new();
        for (i, style) in t.styles.iter().enumerate() {
            let fills: Vec<&Paint> = style.fills.iter().filter(|p| p.visible && p.opacity > 0.0).collect();
            if fills.is_empty() && lines.is_empty() {
                looks.push(None);
                continue;
            }
            let mut may_embed = true;
            let mut faces: Vec<_> = t.glyphs.iter().filter(|g| g.style == i).map(|g| g.face).collect();
            faces.dedup();
            for face in faces {
                let info = self.fonts.info(face);
                if !info.embeddable && !self.hidden {
                    may_embed = false;
                    self.note(Note::Font, &info.family);
                }
            }
            if let ([Paint { kind: PaintKind::Solid(color), opacity, blend, .. }], true) = (&fills[..], may_embed && !self.hidden) {
                looks.push(Some(Some((*color, alpha * opacity * color.a, *blend))));
                continue;
            }
            looks.push((!self.in_mask).then_some(None));
            if let Some(all) = &t.outlines[i] {
                for p in fills {
                    self.fill(c, n, &[(all.clone(), sk::FillRule::Winding)], ts, p, alpha, 0.0, area);
                }
            }
        }
        // In the order of the text, which is the order in which it is copied.
        for run in t.glyphs.chunk_by(|a, b| a.style == b.style) {
            match looks[run[0].style] {
                Some(Some((color, alpha, blend))) => {
                    c.push("q");
                    self.look(c, alpha, blend);
                    c.push(&format!("{} rg", rgb(&color)));
                    self.glyphs(c, run, ts, false);
                    c.push("Q");
                }
                Some(None) => self.glyphs(c, run, ts, true),
                None => {}
            }
        }
        for (style, shape) in &t.shapes {
            if let (Some(Some((color, alpha, blend))), Some(shape)) = (looks[*style], shape.clone().transform(ts)) {
                c.push("q");
                self.look(c, alpha, blend);
                c.push(&format!("{} rg\n{}f\nQ", rgb(&color), outline(&shape)));
            }
        }
        if self.hidden {
            return;
        }
        for all in t.outlines.iter().flatten() {
            for p in &lines {
                self.line(c, n, &[(all.clone(), sk::FillRule::Winding)], n.stroke.weight, ts, p, alpha, n.stroke.weight, area);
            }
        }
    }

    /// Writes glyphs one after the other. `hollow` text can be selected but is not seen.
    fn glyphs(&mut self, c: &mut Content, list: &[PlacedGlyph], ts: sk::Transform, hollow: bool) {
        let mut code = String::from("BT\n");
        if hollow {
            code += "3 Tr\n";
        }
        let mut now: Option<(usize, f32, f32, f32)> = None;
        let mut open = false;
        for g in list {
            if !(g.x.is_finite() && g.y.is_finite() && g.size > 0.0) {
                continue;
            }
            let (font, glyph, width) = self.fonts.code(&mut self.file, g, hollow);
            let run = now.filter(|(f, size, y, x)| *f == font && *size == g.size && *y == g.y && (g.x - x).abs() < g.size * 20.0);
            let mut pen = match run {
                Some((.., x)) => x,
                None => {
                    if open {
                        code += "] TJ\n";
                    }
                    let at = ts.pre_concat(sk::Transform::from_row(1.0, 0.0, 0.0, -1.0, g.x, g.y));
                    code += &format!("{} {} Tf {} Tm\n[", c.name(Kind::Font, font), num(g.size, 4), matrix(&at));
                    open = true;
                    g.x
                }
            };
            let off = ((g.x - pen) / g.size * -1000.0 * 100.0).round() / 100.0;
            if off.abs() >= 0.1 {
                code += &num(off, 2);
                pen -= off / 1000.0 * g.size;
            }
            code += &format!("<{glyph:04X}>");
            now = Some((font, g.size, g.y, pen + width / 1000.0 * g.size));
        }
        if open {
            // Unseen text stays unseen until the state is put back.
            let (before, after) = if hollow { ("q\n", "\nQ") } else { ("", "") };
            c.push(&format!("{before}{code}] TJ\nET{after}"));
        }
    }

    fn link(&mut self, n: &Node, ts: &sk::Transform, area: Area) {
        if self.in_mask || self.links.len() >= MAX_LINKS {
            return;
        }
        let clicks = n.prototype.reactions.iter().filter(|r| matches!(r.trigger, Trigger::OnClick));
        let mut action = clicks.flat_map(|r| &r.actions).find_map(|a| match a {
            Action::OpenUrl { url, .. } => Some(format!("/A << /S /URI /URI ({}) >>", address(url)?)),
            Action::Navigate { dest, .. } => {
                let page = self.frames.iter().position(|f| f == dest)?;
                Some(format!("/Dest [{} 0 R /Fit]", self.pages[page]))
            }
            _ => None,
        });
        if action.is_none() {
            let contact = n.site.as_ref().map(|s| s.contact.as_str()).unwrap_or_default();
            action = address(contact).map(|url| format!("/A << /S /URI /URI ({url}) >>"));
        }
        let seen = both(area, area_of(ts, 0.0, 0.0, n.size.x, n.size.y));
        if let (Some(action), false) = (action, is_empty(seen)) {
            self.links.push(Link { area: seen, action });
        }
    }
}

fn rgb(c: &vds_doc::Color) -> String {
    [c.r, c.g, c.b].map(|v| num(v.clamp(0.0, 1.0), 4)).join(" ")
}

#[cfg(test)]
#[path = "pdf/tests.rs"]
mod tests;
