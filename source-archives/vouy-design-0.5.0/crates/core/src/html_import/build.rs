//! Elements with their styles to layers. Boxes become frames with auto layout. Sizes that depend on the
//! result, such as wrapped rows and shares, are taken from the round before.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use vds_doc::{
    Affine, AutoLayout, Color, Constraint, Document, Effect, FrameProps, ImageScaleMode, LayoutAlign, LayoutDirection, LineHeight, Node, NodeId, NodeKind,
    Paint, PaintKind, SiteProps, SiteTag, Sizing, StrokeAlign, TextAlignH, TextAutoResize, TextCase, TextDecoration, TextProps, TextRun, TextStyle, Vec2,
};
use vds_engine::edit::Edit;

use super::css::{Part, Screen, Sheet};
use super::dom::{Child, Dom, Element};
use super::style::Style;
use super::values::{self, Ctx, Len, split};
use super::{MAX_LAYERS, Report, Source, tailwind};

/// An element, and which of its loose texts or lines is meant. 0 is the element.
type Key = (usize, usize);

const ROUNDS: usize = 6;
/// Rows inside rows are laid out again and again, so there is a last one.
const MAX_ROWS: usize = 14;
const MAX_TRACKS: usize = 100;

#[derive(Clone, Copy, PartialEq)]
enum Flow {
    Block,
    Row,
    Column,
    Grid,
}

/// The room a box is put into.
#[derive(Clone, Copy)]
struct Room {
    /// Width of the content, as far as it is known.
    w: f32,
    /// Whether the width comes from outside and not from the content.
    fixed: bool,
    h: Option<f32>,
    flow: Flow,
    stretch: bool,
}

struct Made {
    id: NodeId,
    key: Key,
    /// Top, right, bottom, left. None is `auto`.
    margin: [Option<f32>; 4],
    align: Option<LayoutAlign>,
    /// Takes the whole width or height across the direction when nothing else is said.
    stretch: bool,
    grow: f32,
    shrinks: bool,
    order: f32,
}

struct Line {
    frame: NodeId,
    row: bool,
    /// Whether the width comes from outside.
    fixed: bool,
    wraps: bool,
    items: Vec<(NodeId, Key, bool, bool, f32)>,
}

struct Loose {
    id: NodeId,
    el: usize,
    around: NodeId,
}

pub struct Builder<'a> {
    pub dom: Dom,
    pub sheet: &'a Sheet,
    pub screen: Screen,
    pub source: &'a mut Source,
    pub report: &'a mut Report,
    pub families: Vec<String>,
    pub symbols: HashMap<String, String>,
    styles: Vec<Rc<Style>>,
    root_font: f32,
    doc: Document,
    known: HashMap<usize, Vec2>,
    forced: HashMap<Key, f32>,
    lines: Vec<Line>,
    loose: Vec<Loose>,
    late: HashMap<NodeId, Vec<(i32, NodeId)>>,
    around: Vec<(NodeId, usize)>,
    painted: Vec<(NodeId, usize, bool)>,
    boxes: Vec<(usize, NodeId)>,
    rows: usize,
    /// Boxes in a line with a space before them.
    spaced: HashSet<usize>,
    drawings: HashMap<String, Option<vds_svg::SvgNodes>>,
}

struct Piece {
    text: String,
    el: usize,
}

enum Item {
    Words(Vec<Piece>),
    Box(usize),
}

impl<'a> Builder<'a> {
    pub fn new(dom: Dom, sheet: &'a Sheet, screen: Screen, source: &'a mut Source, report: &'a mut Report) -> Self {
        Self {
            dom,
            sheet,
            screen,
            source,
            report,
            families: vds_render::available_families(),
            symbols: HashMap::new(),
            styles: Vec::new(),
            root_font: 16.,
            doc: Document::new(""),
            known: HashMap::new(),
            forced: HashMap::new(),
            lines: Vec::new(),
            loose: Vec::new(),
            late: HashMap::new(),
            around: Vec::new(),
            painted: Vec::new(),
            boxes: Vec::new(),
            rows: 0,
            spaced: HashSet::new(),
            drawings: HashMap::new(),
        }
    }

    pub fn build(mut self, name: &str) -> Document {
        self.style_all();
        self.report.rules += usize::from(self.sheet.tired());
        let start = self.report.clone();
        let mut frame = NodeId(0);
        for round in 0..ROUNDS {
            *self.report = start.clone();
            self.doc = Document::new(name);
            let page = self.doc.add_page("Page 1");
            for list in [&mut self.lines as &mut dyn Clear, &mut self.loose, &mut self.painted, &mut self.boxes, &mut self.around] {
                list.empty();
            }
            self.late.clear();
            self.rows = 0;
            frame = self.page(page, name);
            self.lay_out(frame);
            let again = self.widen();
            self.known = self.boxes.iter().filter_map(|(e, id)| Some((*e, self.doc.get(*id)?.size))).collect();
            if !again && round > 1 {
                break;
            }
        }
        self.settle_heights(frame);
        self.place_loose();
        self.lay_out(frame);
        self.paint();
        self.doc
    }

    // Styles

    fn style_all(&mut self) {
        let count = self.dom.all.len();
        let mut made: Vec<Rc<Style>> = Vec::with_capacity(count);
        let mut added = Vec::new();
        for e in 0..count {
            let parent = self.dom.all[e].parent.map(|p| made[p].clone()).unwrap_or_default();
            let decls = self.presentation(e, &parent);
            let (browser, own) = self.sheet.matching(&self.dom, e, Part::Itself);
            let mut decls: Vec<_> = browser.into_iter().chain(decls).collect();
            if self.dom.tailwind {
                let made = tailwind::of(&self.dom.all[e].classes, self.screen, |c| self.sheet.knows_class(c));
                self.report.utilities += usize::from(!made.is_empty());
                decls.extend(made);
            }
            decls.extend(own);
            decls.sort_by_key(|d| d.important);
            if let Some(own) = self.dom.all[e].attr("style") {
                let own = super::css::declarations(own);
                // Rules that are marked as important win over the element itself.
                let at = decls.iter().position(|d| d.important).unwrap_or(decls.len());
                let (strong, weak): (Vec<_>, Vec<_>) = own.into_iter().partition(|d| d.important);
                decls.splice(at..at, weak);
                decls.extend(strong);
            }
            let root = if e == 0 { None } else { Some(self.root_font) };
            let style = Style::compute(&decls, &parent, root, self.screen);
            if e == 0 {
                self.root_font = style.font;
            }
            for part in [Part::Before, Part::After] {
                let (mut own, more) = self.sheet.matching(&self.dom, e, part);
                own.extend(more);
                if own.iter().any(|d| &*d.name == "content") {
                    let s = Style::compute(&own, &style, root, self.screen);
                    let text = s.get("content").trim().to_string();
                    if !matches!(text.as_str(), "" | "none" | "normal") && s.get("display") != "none" {
                        added.push((e, part, s, text));
                    }
                }
            }
            made.push(Rc::new(style));
        }
        for (e, part, style, content) in added {
            if self.dom.all.len() >= super::MAX_ELEMENTS {
                break;
            }
            let text = match content.chars().next() {
                Some(q @ ('"' | '\'')) => content[1..].split(q).next().unwrap_or("").to_string(),
                _ if content.starts_with("attr(") => self.dom.all[e].attr(content[5..].trim_end_matches(')').trim()).unwrap_or_default().to_string(),
                _ => String::new(),
            };
            let children = if text.is_empty() { Vec::new() } else { vec![Child::Text(unescape(&text))] };
            let id = self.dom.push(e, Element { tag: if part == Part::Before { "::before" } else { "::after" }.into(), children, ..Default::default() });
            if part == Part::Before {
                let list = &mut self.dom.all[e].children;
                list.rotate_right(1);
            }
            debug_assert_eq!(id, made.len());
            made.push(Rc::new(style));
        }
        self.styles = made;
    }

    /// Attributes that say how something looks.
    fn presentation(&self, e: usize, parent: &Style) -> Vec<super::css::Decl> {
        let el = &self.dom.all[e];
        let mut css = String::new();
        // Browsers show type of fixed width smaller, unless the page has a size of its own.
        if matches!(el.tag.as_str(), "code" | "pre" | "kbd" | "samp") && parent.font == 16. {
            css += "font-size:13px;";
        }
        let sized = matches!(el.tag.as_str(), "img" | "svg" | "video" | "canvas" | "iframe" | "table" | "td" | "th");
        for (name, value) in &el.attrs {
            let value = value.trim();
            match name.as_str() {
                "width" | "height" if sized => match values::number(value) {
                    Some(v) => css += &format!("{name}:{v}px;"),
                    None if value.len() < 20 => css += &format!("{name}:{value};"),
                    None => {}
                },
                "bgcolor" if value.len() < 40 => css += &format!("background-color:{value};"),
                "align" if matches!(value, "left" | "center" | "right") => css += &format!("text-align:{value};"),
                _ => {}
            }
        }
        super::css::declarations(&css)
    }

    fn style(&self, e: usize) -> Rc<Style> {
        self.styles[e].clone()
    }

    fn ctx(&self, s: &Style) -> Ctx {
        Ctx { font: s.font, root: self.root_font, screen: self.screen }
    }

    fn len(&self, s: &Style, name: &str) -> Option<Len> {
        values::length(s.get(name), &self.ctx(s))
    }

    fn px(&self, s: &Style, name: &str, side: f32) -> f32 {
        self.len(s, name).map_or(0., |l| l.of(side))
    }

    fn display(&self, e: usize) -> &str {
        self.styles[e].get("display")
    }

    fn is_hidden(&self, e: usize) -> bool {
        self.display(e) == "none"
    }

    fn is_loose(&self, e: usize) -> bool {
        matches!(self.styles[e].get("position"), "absolute" | "fixed")
    }

    // Boxes

    fn page(&mut self, page: NodeId, name: &str) -> NodeId {
        let body = self.dom.all.iter().position(|e| e.tag == "body").unwrap_or(0);
        let width = self.screen.width;
        let room = Room { w: width, fixed: true, h: Some(self.screen.height), flow: Flow::Block, stretch: true };
        let made = self.boxed(body, room);
        let id = match &made {
            Some(m) => m.id,
            None => self.frame("Page", LayoutDirection::Vertical),
        };
        let margin = made.as_ref().map_or([0.; 4], |m| m.margin.map(|v| v.unwrap_or(0.).max(0.)));
        let html = self.style(0);
        let backdrop = values::color(html.get("background-color"), html.color).filter(|c| c.a > 0.);
        if let Some(n) = self.doc.get_mut(id) {
            n.name = name.to_string();
            n.parent = Some(page);
            n.size.x = width;
            n.layout_child = Default::default();
            if let Some(al) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
                for (p, m) in al.padding.iter_mut().zip(margin) {
                    *p += m;
                }
                *if al.direction == LayoutDirection::Horizontal { &mut al.primary_sizing } else { &mut al.counter_sizing } = Sizing::Fixed;
            }
        }
        self.painted.push((id, usize::MAX, false));
        if let Some(c) = backdrop
            && let Some(n) = self.doc.get_mut(id)
        {
            n.fills = vec![Paint::solid(c)];
        }
        if let Some(p) = self.doc.get_mut(page) {
            p.children.push(id);
        }
        id
    }

    fn frame(&mut self, name: &str, direction: LayoutDirection) -> NodeId {
        let id = self.doc.alloc_id();
        let auto = AutoLayout { direction, primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, ..Default::default() };
        let mut n = Node::new(id, NodeKind::Frame(FrameProps { auto_layout: Some(auto), ..Default::default() }));
        n.name = name.into();
        (n.layout_child.horizontal, n.layout_child.vertical) = (Sizing::Hug, Sizing::Hug);
        self.doc.nodes.insert(id, n);
        id
    }

    fn hang(&mut self, parent: NodeId, children: Vec<NodeId>) {
        for c in &children {
            if let Some(n) = self.doc.get_mut(*c) {
                n.parent = Some(parent);
            }
        }
        if let Some(n) = self.doc.get_mut(parent) {
            n.children = children;
        }
    }

    /// Sets one side of a layer. `size` is a first guess when the side fills.
    fn side(&mut self, id: NodeId, across: bool, mode: Sizing, size: f32) {
        let Some(n) = self.doc.get_mut(id) else { return };
        *if across { &mut n.layout_child.horizontal } else { &mut n.layout_child.vertical } = mode;
        if mode != Sizing::Hug {
            *if across { &mut n.size.x } else { &mut n.size.y } = size.clamp(0., 1e6);
        }
        if let Some(al) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
            let slot = if (al.direction == LayoutDirection::Horizontal) == across { &mut al.primary_sizing } else { &mut al.counter_sizing };
            *slot = if mode == Sizing::Hug { Sizing::Hug } else { Sizing::Fixed };
        }
    }

    fn mode(&self, id: NodeId, across: bool) -> Sizing {
        self.doc.get(id).map_or(Sizing::Hug, |n| if across { n.layout_child.horizontal } else { n.layout_child.vertical })
    }

    fn boxed(&mut self, e: usize, room: Room) -> Option<Made> {
        if self.doc.nodes.len() > MAX_LAYERS {
            self.report.cut += 1;
            return None;
        }
        let s = self.style(e);
        let ctx = self.ctx(&s);
        let row = room.flow == Flow::Row;
        let mut margin = ["top", "right", "bottom", "left"].map(|side| match s.get(&format!("margin-{side}")) {
            "auto" => None,
            v => Some(values::length(v, &ctx).map_or(0., |l| l.of(room.w))),
        });
        let around: [f32; 4] = ["top", "right", "bottom", "left"].map(|side| self.px(&s, &format!("padding-{side}"), room.w).max(0.) + self.edge(&s, side));
        let (pad_x, pad_y) = (around[1] + around[3], around[0] + around[2]);
        let inner_box = s.get("box-sizing") != "border-box";
        let (add_x, add_y) = if inner_box { (pad_x, pad_y) } else { (0., 0.) };
        let outer = room.w - margin[1].unwrap_or(0.) - margin[3].unwrap_or(0.);
        let limit = |b: &Self, name: &str, side: Option<f32>, add: f32| {
            let l = b.len(&s, name)?;
            if l.share != 0. && side.is_none() { None } else { Some((l.of(side.unwrap_or(0.)) + add).max(0.)) }
        };
        let max_w = limit(self, "max-width", Some(room.w), add_x).filter(|v| *v < outer - 0.5 || !room.fixed);
        let min_w = limit(self, "min-width", Some(room.w), add_x).filter(|v| *v > 0.);
        let max_h = limit(self, "max-height", room.h, add_y);
        let min_h = limit(self, "min-height", room.h, add_y).filter(|v| *v > 0.);
        let level = matches!(self.display(e), "" | "inline" | "inline-block" | "inline-flex" | "inline-grid" | "inline-table") && room.flow == Flow::Block;
        let known = self.known.get(&e).copied();

        let tag = self.dom.all[e].tag.clone();
        let picture = self.picture(e, &tag, &s, room, outer);
        let natural = picture.as_ref().map(|p| p.1).filter(|v| v.x > 0. && v.y > 0.);

        // How wide: a fixed number, all there is, or as wide as the content.
        let grow = if row || room.flow == Flow::Column { values::plain(s.get("flex-grow"), &ctx).unwrap_or(0.).max(0.) } else { 0. };
        let basis = if row || room.flow == Flow::Column { self.len(&s, "flex-basis").filter(|l| *l != Len::default()) } else { None };
        let width = basis.filter(|_| row).or(self.len(&s, "width"));
        let ratio = ratio(s.get("aspect-ratio"), &ctx).or(natural.map(|n| n.x / n.y));
        let css_h = basis.filter(|_| room.flow == Flow::Column).or(self.len(&s, "height"));
        let height = css_h.and_then(|l| if l.share != 0. { room.h.map(|h| l.of(h)) } else { Some(l.px) }).map(|h| h + add_y);
        let forced = self.forced.get(&(e, 0)).copied();
        let cap = |w: f32| w.min(max_w.unwrap_or(f32::INFINITY)).max(min_w.unwrap_or(0.));
        let (mut mode, mut w) = match width {
            Some(l) if l.share >= 0.999 && l.px.abs() < 0.5 => (Sizing::Fill, outer),
            Some(l) => (Sizing::Fixed, (l.of(room.w) + add_x).max(0.)),
            None if matches!(s.get("width"), "fit-content" | "max-content" | "min-content") => (Sizing::Hug, 0.),
            None if picture.is_some() => match (height, ratio) {
                (Some(h), Some(r)) => (Sizing::Fixed, h * r),
                _ => (Sizing::Fixed, natural.map_or(300., |n| n.x)),
            },
            None if room.flow == Flow::Block && !level => (Sizing::Fill, outer),
            None if matches!(room.flow, Flow::Column) && self.stretches(&s, room) && margin[1].is_some() && margin[3].is_some() => (Sizing::Fill, outer),
            None => (Sizing::Hug, 0.),
        };
        let stretch_w = mode == Sizing::Fill;
        if mode == Sizing::Fixed && room.fixed && w >= room.w - 0.5 && self.len(&s, "max-width").is_some_and(|l| l.share >= 0.999) {
            (mode, w) = (Sizing::Fill, outer);
        }
        let mut weight = 0.;
        if row && room.fixed && grow > 0. {
            (mode, weight) = (Sizing::Fill, grow);
            w = known.map_or(outer / 2., |k| k.x);
        }
        if let Some(v) = forced {
            mode = Sizing::Fill;
            weight = if row { v } else { 0. };
            w = known.map_or(v.min(outer), |k| k.x.min(outer));
        }
        if mode == Sizing::Fill && !room.fixed {
            mode = Sizing::Hug;
        }
        if mode == Sizing::Fixed {
            w = cap(w);
        }
        let shown_w = match (mode, known) {
            (Sizing::Fixed, _) => w,
            (_, Some(k)) => k.x,
            (Sizing::Fill, _) => cap(w),
            _ => outer.min(max_w.unwrap_or(f32::INFINITY)),
        };

        // How high.
        let (mut mode_h, mut h) = match height {
            Some(h) => (Sizing::Fixed, h.min(max_h.unwrap_or(f32::INFINITY)).max(min_h.unwrap_or(0.))),
            None => match ratio {
                Some(r) if r > 0. && (picture.is_some() || !s.get("aspect-ratio").is_empty()) => (Sizing::Fixed, shown_w / r),
                _ => (Sizing::Hug, 0.),
            },
        };
        if picture.is_some() && css_h.is_some_and(|l| l.share >= 0.999) && height.is_none() {
            h = natural.map_or(150., |n| n.y);
            mode_h = Sizing::Fixed;
        }

        let id = match picture {
            Some((id, _)) => id,
            None => {
                let inner = Room {
                    w: (shown_w - pad_x).max(0.),
                    fixed: mode != Sizing::Hug,
                    h: if mode_h == Sizing::Fixed { Some((h - pad_y).max(0.)) } else { min_h.filter(|_| e == 0 || self.dom.all[e].tag == "body") },
                    flow: Flow::Block,
                    stretch: true,
                };
                self.holder(e, &tag, &s, around, inner)
            }
        };
        self.side(id, true, mode, w);
        self.side(id, false, mode_h, h);
        if let Some(n) = self.doc.get_mut(id) {
            n.layout_child.grow = weight;
            let l = &mut n.layout_child;
            (l.max_w, l.min_w) = (max_w.filter(|_| mode != Sizing::Fixed), min_w.filter(|_| mode != Sizing::Fixed));
            if mode_h != Sizing::Fixed {
                (l.min_h, l.max_h) = (min_h, max_h);
            }
        }
        self.look(e, id, &s, Vec2::new(shown_w, h));
        let id = self.only_text(id).unwrap_or(id);
        self.boxes.push((e, id));

        if room.flow == Flow::Block && level {
            margin = margin.map(|m| m.or(Some(0.)));
        }
        let own = match s.get(if row {
            "align-self"
        } else if room.flow == Flow::Grid {
            "justify-self"
        } else {
            "align-self"
        }) {
            "center" => Some(LayoutAlign::Center),
            "flex-start" | "start" | "self-start" => Some(LayoutAlign::Start),
            "flex-end" | "end" | "self-end" => Some(LayoutAlign::End),
            "baseline" => Some(LayoutAlign::Baseline),
            _ => None,
        };
        let stretch = if row { height.is_none() && ratio.is_none() && self.stretches(&s, room) } else { stretch_w };
        if s.get("transform").len() > 4 && s.get("transform") != "none" && !self.is_loose(e) || !matches!(s.get("rotate"), "" | "none") {
            self.report.transforms += 1;
        }
        if s.get("position") == "relative" && ["top", "left", "right", "bottom"].iter().any(|n| self.len(&s, n).is_some_and(|l| l != Len::default())) {
            self.report.moved += 1;
        }
        Some(Made {
            id,
            key: (e, 0),
            margin,
            align: own,
            stretch,
            grow: if row { 0. } else { grow },
            shrinks: values::plain(s.get("flex-shrink"), &ctx) != Some(0.) && (mode == Sizing::Fixed && natural.is_none() || self.wraps(e)),
            order: values::plain(s.get("order"), &ctx).unwrap_or(0.),
        })
    }

    /// Takes a frame away that does nothing but hold one text. The text gets its size.
    fn only_text(&mut self, id: NodeId) -> Option<NodeId> {
        let n = self.doc.get(id)?;
        let [child] = n.children[..] else { return None };
        let al = n.kind.frame_props()?.auto_layout?;
        let plain = al.padding == [0.; 4] && n.fills.is_empty() && n.stroke.paints.is_empty() && n.effects.is_empty() && n.visible;
        let own = n.layout_child;
        let free = own.vertical == Sizing::Hug && own.min_h.is_none() && own.max_h.is_none() && !self.painted.iter().any(|p| p.0 == id);
        let text = self.doc.get(child)?;
        if !plain || !free || al.primary_align != LayoutAlign::Start || text.layout_child.absolute || self.loose.iter().any(|l| l.around == id) {
            return None;
        }
        let NodeKind::Text(t) = &text.kind else { return None };
        if own.horizontal == Sizing::Hug && t.auto_resize != TextAutoResize::WidthAndHeight {
            return None;
        }
        let (opacity, blend, width) = (n.opacity, n.blend, n.size.x);
        self.doc.nodes.remove(&id);
        self.lines.retain(|l| l.frame != id);
        let n = self.doc.get_mut(child)?;
        (n.parent, n.opacity, n.blend) = (None, n.opacity * opacity, blend);
        n.layout_child = own;
        if own.horizontal != Sizing::Hug {
            n.size.x = width;
            if let NodeKind::Text(t) = &mut n.kind {
                t.auto_resize = TextAutoResize::Height;
                n.size = vds_engine::layout::fit_text(t, n.size);
            }
        }
        Some(child)
    }

    fn stretches(&self, s: &Style, room: Room) -> bool {
        match s.get("align-self") {
            "" | "auto" | "normal" => room.stretch,
            v => v == "stretch",
        }
    }

    /// Whether there is text inside that can take more than one line.
    fn wraps(&self, e: usize) -> bool {
        if self.is_hidden(e) || self.is_loose(e) {
            return false;
        }
        let nowrap = matches!(self.styles[e].get("white-space"), "nowrap" | "pre");
        self.dom.all[e].children.iter().any(|c| match c {
            Child::Text(t) => !nowrap && t.trim().contains(char::is_whitespace),
            Child::Element(c) => self.wraps(*c),
        })
    }

    fn edge(&self, s: &Style, side: &str) -> f32 {
        if matches!(s.get(&format!("border-{side}-style")), "" | "none" | "hidden") {
            return 0.;
        }
        match s.get(&format!("border-{side}-width")) {
            "thin" => 1.,
            "medium" | "" => 3.,
            "thick" => 5.,
            v => values::length(v, &self.ctx(s)).map_or(0., |l| l.px.max(0.)),
        }
    }

    /// The frame of an element with everything in it.
    fn holder(&mut self, e: usize, tag: &str, s: &Style, padding: [f32; 4], mut room: Room) -> NodeId {
        let display = s.get("display");
        let mut flow = match display {
            "flex" | "inline-flex" if s.get("flex-direction").starts_with("column") => Flow::Column,
            "flex" | "inline-flex" | "table-row" => Flow::Row,
            "grid" | "inline-grid" => Flow::Grid,
            _ => Flow::Block,
        };
        let deep = self.rows >= MAX_ROWS;
        if deep && matches!(flow, Flow::Row | Flow::Grid) {
            self.report.deep += 1;
            flow = Flow::Column;
        }
        let name = self.name(e, tag);
        let id = self.frame(&name, if flow == Flow::Row { LayoutDirection::Horizontal } else { LayoutDirection::Vertical });
        let holds_loose = !matches!(s.get("position"), "" | "static") || s.get("transform").len() > 4 || tag == "body" || e == 0;
        if holds_loose {
            self.around.push((id, e));
        }
        if let Some(al) = self.auto(id) {
            al.padding = padding;
        }
        let ctx = self.ctx(s);
        let gap = |name: &str| values::length(s.get(name), &ctx).map_or(0., |l| l.of(room.w).max(0.));
        let (gap_x, gap_y) = (gap("column-gap"), gap("row-gap"));
        let align = |v: &str| match v {
            "center" | "safe center" => Some(LayoutAlign::Center),
            "flex-end" | "end" | "right" => Some(LayoutAlign::End),
            "flex-start" | "start" | "left" | "self-start" => Some(LayoutAlign::Start),
            "baseline" | "first baseline" | "last baseline" => Some(LayoutAlign::Baseline),
            "space-between" | "space-around" | "space-evenly" => Some(LayoutAlign::SpaceBetween),
            _ => None,
        };
        let across = align(s.get("align-items"));
        let along = align(s.get("justify-content")).filter(|a| *a != LayoutAlign::Baseline);
        if matches!(s.get("justify-content"), "space-around" | "space-evenly") {
            self.report.spread += 1;
        }
        room.flow = flow;
        room.stretch = across.is_none() || display == "table-row";
        if flow == Flow::Row {
            self.rows += 1;
        }
        let items = self.items(e, flow);
        match flow {
            Flow::Block => self.block(e, id, items, room, s),
            Flow::Grid => self.grid(e, id, items, room, s, (gap_x, gap_y)),
            _ => {
                let row = flow == Flow::Row;
                let mut made = self.make(e, items, room);
                if display == "table-row" {
                    for m in &mut made {
                        if self.mode(m.id, true) == Sizing::Hug && room.fixed {
                            self.side(m.id, true, Sizing::Fill, room.w / 4.);
                        }
                    }
                }
                made.sort_by(|a, b| a.order.total_cmp(&b.order));
                if s.get("flex-direction").ends_with("reverse") {
                    made.reverse();
                }
                let wraps = row && s.get("flex-wrap").starts_with("wrap") && room.fixed;
                if wraps && made.iter().any(|m| self.mode(m.id, true) == Sizing::Fill) {
                    self.wrapped(id, made, room, (gap_x, gap_y), s);
                } else {
                    if let Some(al) = self.auto(id) {
                        (al.wrap, al.item_spacing, al.counter_spacing) = (wraps, if row { gap_x } else { gap_y }, gap_y);
                        al.primary_align = along.unwrap_or(LayoutAlign::Start);
                    }
                    self.join(id, made, row, room, across.unwrap_or(LayoutAlign::Start));
                }
            }
        }
        if flow == Flow::Row {
            self.rows -= 1;
        }
        if holds_loose {
            self.around.pop();
        }
        // What stands above or below the rest.
        if let Some(mut late) = self.late.remove(&id) {
            late.sort_by_key(|(z, _)| *z);
            let mut all: Vec<NodeId> = late.iter().filter(|(z, _)| *z < 0).map(|(_, i)| *i).collect();
            all.extend(self.doc.get(id).map(|n| n.children.clone()).unwrap_or_default());
            all.extend(late.iter().filter(|(z, _)| *z >= 0).map(|(_, i)| *i));
            self.hang(id, all);
        }
        id
    }

    fn auto(&mut self, id: NodeId) -> Option<&mut AutoLayout> {
        self.doc.get_mut(id)?.kind.frame_props_mut()?.auto_layout.as_mut()
    }

    /// Whether an element is nothing but words in a line.
    fn is_words(&self, e: usize) -> bool {
        let el = &self.dom.all[e];
        if matches!(el.tag.as_str(), "br" | "wbr") {
            return true;
        }
        let s = &self.styles[e];
        let plain = matches!(s.get("display"), "" | "inline")
            && !self.is_loose(e)
            && !matches!(el.tag.as_str(), "img" | "svg" | "input" | "button" | "select" | "textarea" | "video" | "canvas" | "iframe" | "object" | "embed")
            && ["left", "right"].iter().all(|side| {
                let zero = |n: String| self.len(s, &n).is_none_or(|l| l == Len::default());
                zero(format!("padding-{side}")) && self.edge(s, side) == 0.
            })
            && self.edge(s, "bottom") == 0.
            && (matches!(s.get("background-image"), "" | "none") || s.get("background-clip") == "text")
            && values::color(s.get("background-color"), s.color).is_none_or(|c| c.a == 0.);
        plain && (el.children.iter().all(|c| matches!(c, Child::Text(_))) || el.elements().all(|c| self.is_hidden(c) || self.is_words(c)))
    }

    fn words(&self, e: usize, out: &mut Vec<Piece>) {
        if self.dom.all[e].tag == "br" {
            out.push(Piece { text: "\u{b}".into(), el: e });
            return;
        }
        for c in &self.dom.all[e].children {
            match c {
                Child::Text(t) => out.push(Piece { text: t.clone(), el: e }),
                Child::Element(c) if self.is_hidden(*c) => {}
                Child::Element(c) => self.words(*c, out),
            }
        }
    }

    /// What stands in an element, with loose layers taken out.
    fn items(&mut self, e: usize, flow: Flow) -> Vec<Item> {
        let mut out = Vec::new();
        self.collect(e, flow, &mut out);
        let mut space = false;
        out.retain(|i| match i {
            Item::Words(w) => {
                let keep = w.iter().any(|p| !p.text.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\u{b}').is_empty());
                space = !keep;
                keep
            }
            Item::Box(c) => {
                if std::mem::take(&mut space) {
                    self.spaced.insert(*c);
                }
                true
            }
        });
        if self.styles[e].get("display") == "list-item" && !self.styles[e].get("list-style-type").starts_with("none") {
            let mark = match self.styles[e].get("list-style-type") {
                "decimal" => format!("{}. ", self.dom.all[e].index_of_type + 1),
                _ => "•  ".into(),
            };
            if let Some(Item::Words(w)) = out.first_mut() {
                if let Some(p) = w.first_mut() {
                    p.text = p.text.trim_start().into();
                }
                w.insert(0, Piece { text: mark.replace(' ', "\u{a0}"), el: e });
            }
        }
        out
    }

    fn collect(&mut self, e: usize, flow: Flow, out: &mut Vec<Item>) {
        let children = std::mem::take(&mut self.dom.all[e].children);
        for c in &children {
            match c {
                Child::Text(t) => {
                    let piece = Piece { text: t.clone(), el: e };
                    match out.last_mut() {
                        Some(Item::Words(w)) => w.push(piece),
                        _ => out.push(Item::Words(vec![piece])),
                    }
                }
                Child::Element(c) => {
                    let c = *c;
                    if self.is_hidden(c) {
                        if !matches!(
                            self.dom.all[c].tag.as_str(),
                            "head" | "style" | "link" | "meta" | "title" | "template" | "noscript" | "base" | "source" | "track" | "script"
                        ) {
                            self.report.hidden += 1;
                        }
                    } else if self.display(c) == "contents" || self.dom.all[c].tag == "picture" {
                        self.collect(c, flow, out);
                    } else if self.is_loose(c) {
                        self.loosen(c);
                    } else if flow == Flow::Block && self.is_words(c) {
                        let mut words = Vec::new();
                        self.words(c, &mut words);
                        match out.last_mut() {
                            Some(Item::Words(w)) => w.extend(words),
                            _ => out.push(Item::Words(words)),
                        }
                    } else {
                        out.push(Item::Box(c));
                    }
                }
            }
        }
        // Pseudo elements that were added meanwhile do not exist: they are made before the layers are.
        self.dom.all[e].children = children;
    }

    fn loosen(&mut self, e: usize) {
        let at = if self.styles[e].get("position") == "fixed" { self.around.first() } else { self.around.last() };
        let Some((around, holder)) = at.copied() else { return };
        let s = self.style(e);
        let size = self.known.get(&holder).copied().unwrap_or(Vec2::new(self.screen.width, self.screen.height));
        let mut room = Room { w: size.x, fixed: true, h: Some(size.y), flow: Flow::Block, stretch: false };
        let sides =
            [("left", "right", size.x), ("top", "bottom", size.y)].map(|(a, b, side)| Some(side - self.len(&s, a)?.of(side) - self.len(&s, b)?.of(side)));
        let wide = sides[0].filter(|_| self.len(&s, "width").is_none() && !matches!(self.dom.all[e].tag.as_str(), "img" | "svg"));
        if let Some(w) = wide {
            room.w = w.max(0.);
        } else if self.len(&s, "width").is_none() {
            // As wide as its content.
            room.flow = Flow::Grid;
        }
        let saved = std::mem::take(&mut self.rows);
        let made = self.boxed(e, room);
        self.rows = saved;
        let Some(made) = made else { return };
        if let Some(w) = wide {
            self.side(made.id, true, Sizing::Fixed, w);
        }
        if let (Some(h), None) = (sides[1], self.len(&s, "height")) {
            self.side(made.id, false, Sizing::Fixed, h);
        }
        if let Some(n) = self.doc.get_mut(made.id) {
            n.layout_child.absolute = true;
        }
        let z = values::number(s.get("z-index")).unwrap_or(0.) as i32;
        self.late.entry(around).or_default().push((z, made.id));
        self.loose.push(Loose { id: made.id, el: e, around });
    }

    fn make(&mut self, e: usize, items: Vec<Item>, room: Room) -> Vec<Made> {
        let mut out = Vec::new();
        for (i, item) in items.into_iter().enumerate() {
            match item {
                Item::Words(w) => out.extend(self.text(e, i + 1, w, room)),
                Item::Box(c) => out.extend(self.boxed(c, room)),
            }
        }
        out
    }

    /// Blocks below each other, and lines of words and small boxes between them.
    fn block(&mut self, e: usize, id: NodeId, items: Vec<Item>, room: Room, s: &Style) {
        let inline = |b: &Self, i: &Item| match i {
            Item::Words(_) => true,
            Item::Box(c) => matches!(b.display(*c), "" | "inline" | "inline-block" | "inline-flex" | "inline-grid" | "inline-table"),
        };
        let side = match s.get("text-align") {
            "center" | "-webkit-center" => LayoutAlign::Center,
            "right" | "end" => LayoutAlign::End,
            _ => LayoutAlign::Start,
        };
        let mut groups: Vec<(bool, Vec<Item>)> = Vec::new();
        for item in items {
            let line = inline(self, &item);
            match groups.last_mut() {
                Some((true, g)) if line => g.push(item),
                _ => groups.push((line, vec![item])),
            }
        }
        let single = groups.len() == 1;
        let button = matches!(self.dom.all[e].tag.as_str(), "button" | "input");
        let mut made = Vec::new();
        for (at, (line, items)) in groups.into_iter().enumerate() {
            let words = items.len() == 1 && matches!(items[0], Item::Words(_));
            if !line || words {
                for item in items {
                    match item {
                        Item::Words(w) => made.extend(self.text(e, at + 1, w, room)),
                        Item::Box(c) => made.extend(self.boxed(c, room)),
                    }
                }
                continue;
            }
            // A line with boxes in it is a row.
            let texts = items.iter().any(|i| matches!(i, Item::Words(_)));
            let last = items.len() - 1;
            let spaced = items.iter().enumerate().any(|(i, item)| match item {
                Item::Box(c) => i > 0 && self.spaced.contains(c),
                Item::Words(w) => {
                    let blank = |c: char| c.is_ascii_whitespace();
                    i > 0 && w.first().is_some_and(|p| p.text.starts_with(blank)) || i < last && w.last().is_some_and(|p| p.text.ends_with(blank))
                }
            });
            let within = Room { flow: Flow::Row, stretch: false, ..room };
            let row = if single { id } else { self.frame("Line", LayoutDirection::Horizontal) };
            let mut parts = Vec::new();
            for (i, item) in items.into_iter().enumerate() {
                match item {
                    Item::Words(w) => parts.extend(self.text(e, 1000 * (at + 1) + i, w, within)),
                    Item::Box(c) => parts.extend(self.boxed(c, within)),
                }
            }
            if let Some(al) = self.auto(row) {
                al.direction = LayoutDirection::Horizontal;
                al.primary_align = side;
                al.wrap = !texts && room.fixed && parts.len() > 1;
                al.item_spacing = if spaced { (s.font * 0.28).round() } else { 0. };
            }
            self.join(row, parts, true, within, LayoutAlign::Center);
            if single {
                return;
            }
            self.side(row, true, if room.fixed { Sizing::Fill } else { Sizing::Hug }, room.w);
            made.push(Made { id: row, key: (e, 900 + at), margin: [Some(0.); 4], align: None, stretch: true, grow: 0., shrinks: false, order: 0. });
        }
        if button && let Some(al) = self.auto(id) {
            al.primary_align = LayoutAlign::Center;
        }
        // Outer margins of the first and the last block stand outside of a box without edges, which auto layout
        // cannot do. Inside looks the same as long as nothing is painted there.
        collapse(&mut made);
        self.join(id, made, false, room, if room.fixed { LayoutAlign::Start } else { side });
    }

    /// Puts layers into a frame and gives each its margins and its place across.
    fn join(&mut self, id: NodeId, mut made: Vec<Made>, row: bool, room: Room, usual: LayoutAlign) {
        let (before, after, start, end) = if row { (3, 1, 0, 2) } else { (0, 2, 3, 1) };
        let place = |m: &Made| match (m.margin[start], m.margin[end]) {
            (None, None) => Some(LayoutAlign::Center),
            (None, Some(_)) => Some(LayoutAlign::End),
            (Some(_), None) => Some(LayoutAlign::Start),
            _ => m.align,
        };
        // Across: the frame has one place for all, and those that want another one get a frame of their own.
        let full = |b: &Self, m: &Made| {
            let n = b.doc.get(m.id);
            let mode = b.mode(m.id, !row);
            mode == Sizing::Fill && n.is_some_and(|n| if row { n.layout_child.max_h } else { n.layout_child.max_w }.is_none())
        };
        let wishes: Vec<LayoutAlign> = made.iter().filter(|m| !full(self, m)).map(|m| place(m).unwrap_or(usual)).collect();
        let common = match wishes.first() {
            Some(a) if wishes.iter().all(|w| w == a) => *a,
            _ => usual,
        };
        let mut gap = 0.;
        if let Some(al) = self.auto(id) {
            al.counter_align = common;
            gap = al.item_spacing;
        }
        // Along: what all gaps have in common belongs to the frame.
        let spare: Vec<f32> = made.windows(2).map(|w| w[0].margin[after].unwrap_or(0.) + w[1].margin[before].unwrap_or(0.)).collect();
        let autos = made.iter().any(|m| m.margin[before].is_none() || m.margin[after].is_none());
        let shared = if autos || made.len() < 2 { 0. } else { spare.iter().copied().fold(f32::INFINITY, f32::min).max(0.) };
        let wraps = self.auto(id).is_some_and(|al| al.wrap);
        let shared = if wraps { 0. } else { shared };
        if let Some(al) = self.auto(id) {
            al.item_spacing = gap + shared;
        }
        let last = made.len().saturating_sub(1);
        let mut children = Vec::new();
        let mut items = Vec::new();
        let mut shared_left = 0.;
        for (i, m) in made.iter_mut().enumerate() {
            let wish = place(m).unwrap_or(usual);
            // The shared part is taken from the end of this one, and what is missing from the start of the next.
            let mut lead = m.margin[before].map(|v| v - shared_left);
            let mut trail = m.margin[after];
            if i < last
                && let Some(t) = trail
            {
                let take = t.min(shared).max(0.);
                trail = Some(t - take);
                shared_left = shared - take;
            }
            if i == 0 {
                lead = m.margin[before];
            }
            let mut pad = [0.; 4];
            pad[before] = lead.unwrap_or(0.);
            pad[after] = trail.unwrap_or(0.);
            pad[start] = m.margin[start].unwrap_or(0.);
            pad[end] = m.margin[end].unwrap_or(0.);
            if pad.iter().any(|p| *p < -0.5) {
                self.report.overlaps += 1;
            }
            let pad = pad.map(|p| if p > 0.01 { p } else { 0. });
            let turned = wish != common && !full(self, m) && !(row && usual == LayoutAlign::Baseline);
            let mut outer = m.id;
            if pad != [0.; 4] || turned {
                outer = self.pad(m.id, pad, row, wish, turned, room);
            }
            if lead.is_none() {
                children.push(self.space(row));
            }
            children.push(outer);
            if trail.is_none() && m.margin[after].is_none() {
                children.push(self.space(row));
            }
            items.push((outer, m.key, m.stretch, m.shrinks, m.grow));
        }
        self.hang(id, children);
        self.lines.push(Line { frame: id, row, fixed: room.fixed, wraps, items });
    }

    /// Gives a layer room around it: as padding of its own when nothing shows its edge, and else in a frame around it.
    fn pad(&mut self, id: NodeId, pad: [f32; 4], row: bool, wish: LayoutAlign, turned: bool, room: Room) -> NodeId {
        let Some(n) = self.doc.get(id) else { return id };
        let own = n.layout_child;
        let (w, h) = (own.horizontal, own.vertical);
        let bare = |n: &Node| n.fills.is_empty() && n.stroke.paints.is_empty() && n.effects.is_empty() && n.corner_radii == [0.; 4];
        let free = !turned && bare(n) && !self.painted.iter().any(|(p, _, _)| *p == id) && w != Sizing::Fixed && h != Sizing::Fixed;
        let free = free && own.max_w.is_none() && own.min_w.is_none() && own.min_h.is_none() && own.max_h.is_none();
        let free = free && !n.children.iter().any(|c| self.doc.get(*c).is_some_and(|c| c.layout_child.absolute));
        if free && let Some(al) = self.auto(id) {
            for (a, b) in al.padding.iter_mut().zip(pad) {
                *a += b;
            }
            return id;
        }
        let name = self.doc.get(id).map(|n| n.name.clone()).unwrap_or_default();
        let outer = self.frame(&format!("{name} box"), if row { LayoutDirection::Horizontal } else { LayoutDirection::Vertical });
        if let Some(al) = self.auto(outer) {
            al.padding = pad;
            al.counter_align = wish;
        }
        let width = self.doc.get(id).map_or(0., |n| n.size.x);
        let across_w = if (turned && !row && room.fixed) || w == Sizing::Fill { Sizing::Fill } else { Sizing::Hug };
        self.side(outer, true, across_w, if across_w == Sizing::Fill && !row { room.w } else { width + pad[1] + pad[3] });
        if let Some(n) = self.doc.get_mut(outer) {
            n.layout_child.grow = own.grow;
        }
        if row && let Some(n) = self.doc.get_mut(id) {
            n.layout_child.grow = 0.;
        }
        self.hang(outer, vec![id]);
        outer
    }

    /// An empty frame that takes the room that is left.
    fn space(&mut self, row: bool) -> NodeId {
        let id = self.frame("Space", LayoutDirection::Horizontal);
        self.side(id, true, if row { Sizing::Fill } else { Sizing::Fixed }, 0.);
        self.side(id, false, if row { Sizing::Fixed } else { Sizing::Fill }, 0.);
        id
    }

    /// Rows for boxes that wrap and share what is left, which one frame cannot do.
    fn wrapped(&mut self, id: NodeId, made: Vec<Made>, room: Room, (gap_x, gap_y): (f32, f32), s: &Style) {
        let mut rows: Vec<Vec<Made>> = vec![Vec::new()];
        let mut used = 0.;
        for m in made {
            let style = self.style(m.key.0);
            let basis = if m.key.1 > 0 { None } else { self.len(&style, "flex-basis").or(self.len(&style, "width")) };
            let least = if m.key.1 > 0 { 0. } else { self.px(&style, "min-width", room.w) };
            let size = basis.map_or(least, |l| l.of(room.w)).max(least).min(room.w);
            let size = size + m.margin[1].unwrap_or(0.) + m.margin[3].unwrap_or(0.);
            let row = rows.last().map_or(0, Vec::len);
            if row > 0 && used + gap_x + size > room.w + 0.5 {
                rows.push(Vec::new());
                used = 0.;
            }
            used += size + if row > 0 { gap_x } else { 0. };
            if let Some(r) = rows.last_mut() {
                r.push(m);
            }
        }
        let align = match s.get("align-items") {
            "center" => LayoutAlign::Center,
            "flex-end" | "end" => LayoutAlign::End,
            _ => LayoutAlign::Start,
        };
        self.stack(id, rows, room, (gap_x, gap_y), align);
    }

    fn stack(&mut self, id: NodeId, mut rows: Vec<Vec<Made>>, room: Room, (gap_x, gap_y): (f32, f32), align: LayoutAlign) {
        rows.retain(|r| !r.is_empty());
        if rows.len() == 1 {
            if let Some(al) = self.auto(id) {
                (al.direction, al.item_spacing) = (LayoutDirection::Horizontal, gap_x);
            }
            let row = rows.pop().unwrap_or_default();
            return self.join(id, row, true, room, align);
        }
        if let Some(al) = self.auto(id) {
            (al.direction, al.item_spacing) = (LayoutDirection::Vertical, gap_y);
        }
        let single = rows.iter().all(|r| r.len() == 1);
        let mut made = Vec::new();
        for (i, row) in rows.into_iter().enumerate() {
            if single {
                made.extend(row);
                continue;
            }
            let key = (row[0].key.0, 5000 + i);
            let frame = self.frame("Row", LayoutDirection::Horizontal);
            if let Some(al) = self.auto(frame) {
                al.item_spacing = gap_x;
            }
            self.join(frame, row, true, room, align);
            self.side(frame, true, if room.fixed { Sizing::Fill } else { Sizing::Hug }, room.w);
            made.push(Made { id: frame, key, margin: [Some(0.); 4], align: None, stretch: true, grow: 0., shrinks: false, order: 0. });
        }
        self.join(id, made, false, room, LayoutAlign::Start);
    }

    fn grid(&mut self, e: usize, id: NodeId, items: Vec<Item>, room: Room, s: &Style, (gap_x, gap_y): (f32, f32)) {
        let ctx = self.ctx(s);
        let tracks = tracks(s.get("grid-template-columns"), &ctx, room.w, gap_x, items.len());
        let align = |v: &str| match v {
            "center" => LayoutAlign::Center,
            "end" | "flex-end" => LayoutAlign::End,
            _ => LayoutAlign::Start,
        };
        let (across, along) = (align(s.get("align-items")), s.get("justify-items"));
        let stretch = matches!(s.get("align-items"), "" | "normal" | "stretch");
        if !s.get("grid-template-areas").is_empty() && s.get("grid-template-areas") != "none" {
            self.report.areas += 1;
        }
        if tracks.len() <= 1 {
            let justify = if along.is_empty() || along == "normal" { s.get("justify-content") } else { along };
            let within = Room { flow: Flow::Column, stretch: matches!(justify, "" | "normal" | "stretch"), ..room };
            let made = self.make(e, items, within);
            if let Some(al) = self.auto(id) {
                (al.item_spacing, al.primary_align) = (gap_y, align(if stretch { s.get("align-content") } else { s.get("align-items") }));
            }
            return self.join(id, made, false, within, align(justify));
        }
        // Widths of the tracks, as far as they can be told before.
        let fixed: f32 = tracks.iter().map(|t| if let Track::Px(v) = t { *v } else { 0. }).sum();
        let shares: f32 = tracks.iter().map(|t| if let Track::Share(v) = t { *v } else { 0. }).sum();
        let left = (room.w - fixed - gap_x * (tracks.len() - 1) as f32).max(0.);
        let widths: Vec<Option<f32>> = tracks
            .iter()
            .map(|t| match t {
                Track::Px(v) => Some(*v),
                Track::Share(v) if shares > 0. => Some(left * v / shares),
                _ => None,
            })
            .collect();
        let hugs = tracks.iter().any(|t| matches!(t, Track::Content));
        self.rows += 1;
        let count = tracks.len();
        let mut rows: Vec<Vec<Made>> = vec![Vec::new()];
        let mut at = 0;
        let mut sorted: Vec<(f32, usize, Item)> = Vec::new();
        for (i, item) in items.into_iter().enumerate() {
            let order = if let Item::Box(c) = &item { values::number(self.styles[*c].get("order")).unwrap_or(0.) } else { 0. };
            sorted.push((order, i, item));
        }
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, i, item) in sorted {
            let (mut start, mut span) = (None, 1);
            if let Item::Box(c) = &item {
                let cs = &self.styles[*c];
                let line = |v: &str| values::number(v).map(|v| v as i32).map(|v| if v < 0 { count as i32 + 2 + v } else { v }).filter(|v| *v > 0);
                let spans = |v: &str| v.strip_prefix("span ").and_then(values::number).map(|v| v as usize);
                let (a, b) = (cs.get("grid-column-start"), cs.get("grid-column-end"));
                start = line(a).map(|v| (v as usize - 1).min(count - 1));
                span = spans(a).or(spans(b)).unwrap_or(1);
                if let (Some(a), Some(b)) = (line(a), line(b)) {
                    span = (b - a).unsigned_abs() as usize;
                }
                if spans(cs.get("grid-row-start")).or(spans(cs.get("grid-row-end"))).is_some_and(|v| v > 1) {
                    self.report.row_spans += 1;
                }
            }
            let span = span.clamp(1, count - start.unwrap_or(0));
            if at + span > count || start.is_some_and(|s| s < at) {
                self.fill_up(&mut rows, at, &widths, gap_x, hugs);
                rows.push(Vec::new());
                at = 0;
            }
            if let Some(s) = start.filter(|s| *s > at) {
                self.empty_cell(&mut rows, at..s, &widths, gap_x);
                at = s;
            }
            let part = at..at + span;
            let width: Option<f32> = widths[part.clone()].iter().copied().sum::<Option<f32>>().map(|w| w + gap_x * (span - 1) as f32);
            let all_px = tracks[part.clone()].iter().all(|t| matches!(t, Track::Px(_)));
            at += span;
            let cell = Room { w: width.unwrap_or(room.w / count as f32), fixed: width.is_some(), flow: Flow::Block, stretch, h: None };
            let made = match item {
                Item::Words(w) => self.text(e, i + 1, w, cell),
                Item::Box(c) => {
                    let level = self.display(c).to_string();
                    // A cell is a block, whatever it would be in a line.
                    let within = if matches!(level.as_str(), "" | "inline" | "inline-block" | "inline-flex" | "inline-grid")
                        && along_stretches(along, &self.styles[c])
                    {
                        Room { flow: Flow::Column, stretch: true, ..cell }
                    } else if along_stretches(along, &self.styles[c]) {
                        cell
                    } else {
                        Room { flow: Flow::Grid, ..cell }
                    };
                    self.boxed(c, within)
                }
            };
            let Some(mut m) = made else { continue };
            if let Some(w) = width {
                let own = self.mode(m.id, true);
                let plain = own == Sizing::Fill && self.doc.get(m.id).is_some_and(|n| n.layout_child.max_w.is_none());
                let mode = if all_px || !room.fixed { Sizing::Fixed } else { Sizing::Fill };
                let sideways = m.margin[1].is_none() || m.margin[3].is_none() || m.margin[1] != Some(0.) || m.margin[3] != Some(0.);
                if !plain || sideways {
                    // Smaller than its cell, so the cell is a frame of its own.
                    let wish = match (m.margin[3], m.margin[1]) {
                        (None, None) => LayoutAlign::Center,
                        (None, _) => LayoutAlign::End,
                        _ => m.align.unwrap_or(align(along)),
                    };
                    let outer = self.frame("Cell", LayoutDirection::Vertical);
                    let key = (m.key.0, 6000);
                    let own_across = if self.styles[m.key.0].get("align-self").is_empty() { None } else { m.align };
                    m.align = None;
                    m.stretch = false;
                    self.join(outer, vec![m], false, cell, wish);
                    m = Made { id: outer, key, margin: [Some(0.); 4], align: own_across, stretch: false, grow: 0., shrinks: false, order: 0. };
                }
                self.side(m.id, true, mode, w);
                if let Some(n) = self.doc.get_mut(m.id) {
                    n.layout_child.grow = if mode == Sizing::Fill { w.max(0.01) } else { 0. };
                }
            }
            // `boxed` was told that the cell is a block, so what it does upwards is decided here.
            m.stretch = stretch && m.key.1 < 6000 && self.mode(m.id, false) == Sizing::Hug;
            m.align = match m.key.1 {
                0 => match self.styles[m.key.0].get("align-self") {
                    "center" => Some(LayoutAlign::Center),
                    "end" | "flex-end" => Some(LayoutAlign::End),
                    "start" | "flex-start" => Some(LayoutAlign::Start),
                    _ => None,
                },
                _ => m.align,
            };
            m.shrinks = false;
            m.order = 0.;
            if let Some(r) = rows.last_mut() {
                r.push(m);
            }
        }
        if rows.len() > 1 || at < count {
            self.fill_up(&mut rows, at, &widths, gap_x, hugs);
        }
        self.rows -= 1;
        self.stack(id, rows, room, (gap_x, gap_y), across);
    }

    fn fill_up(&mut self, rows: &mut [Vec<Made>], at: usize, widths: &[Option<f32>], gap: f32, hugs: bool) {
        if at < widths.len() && at > 0 && !hugs {
            self.empty_cell(rows, at..widths.len(), widths, gap);
        }
    }

    fn empty_cell(&mut self, rows: &mut [Vec<Made>], part: std::ops::Range<usize>, widths: &[Option<f32>], gap: f32) {
        let Some(w) = widths[part.clone()].iter().copied().sum::<Option<f32>>() else { return };
        let w = w + gap * (part.len() - 1) as f32;
        let id = self.space(true);
        if let Some(n) = self.doc.get_mut(id) {
            n.layout_child.grow = w.max(0.01);
        }
        if let Some(r) = rows.last_mut() {
            r.push(Made { id, key: (0, 7000), margin: [Some(0.); 4], align: None, stretch: false, grow: 0., shrinks: false, order: 0. });
        }
    }

    // Text

    fn text_style(&self, s: &Style) -> TextStyle {
        let ctx = self.ctx(s);
        let families = split(s.get("font-family"), ',');
        let clean = |f: &str| f.trim().trim_matches(['"', '\'']).to_string();
        let real = |f: &str| self.families.iter().find(|x| x.eq_ignore_ascii_case(f)).cloned();
        let mut family = None;
        for f in &families {
            let f = clean(f);
            let generic = match f.to_ascii_lowercase().as_str() {
                "monospace" | "ui-monospace" => ["Geist Mono", "DejaVu Sans Mono", "Menlo", "Consolas", "Courier New"].iter().find_map(|f| real(f)),
                "serif" | "ui-serif" => ["Georgia", "Times New Roman", "DejaVu Serif", "Liberation Serif"].iter().find_map(|f| real(f)),
                "sans-serif" | "system-ui" | "ui-sans-serif" | "-apple-system" | "blinkmacsystemfont" => real("Inter"),
                _ => None,
            };
            family = real(&f).or(generic);
            if family.is_some() {
                break;
            }
        }
        let first = families.first().map(|f| clean(f)).filter(|f| !f.is_empty() && f.len() < 100);
        let fallback = if families.is_empty() { real("Times New Roman").or(real("Georgia")) } else { None };
        let line = s.get("line-height");
        let color = match s.get("text-fill") {
            "" => s.color,
            v => values::color(v, s.color).unwrap_or(s.color),
        };
        TextStyle {
            font_family: family.or(first).or(fallback).unwrap_or_else(|| "Inter".into()),
            font_weight: match s.get("font-weight") {
                "bold" | "bolder" => 700,
                "lighter" => 300,
                v => values::number(v).map_or(400, |v| v.clamp(1., 1000.) as u16),
            },
            italic: matches!(s.get("font-style"), "italic" | "oblique"),
            font_size: s.font.max(0.1),
            line_height: match values::plain(line, &ctx) {
                Some(v) => LineHeight::Percent(v.clamp(0., 100.) * 100.),
                None => values::length(line, &ctx).map_or(LineHeight::Auto, |l| LineHeight::Pixels(l.px.max(0.))),
            },
            letter_spacing: self.px(s, "letter-spacing", 0.),
            align_h: match s.get("text-align") {
                "center" | "-webkit-center" => TextAlignH::Center,
                "right" | "end" => TextAlignH::Right,
                "justify" => TextAlignH::Justified,
                _ => TextAlignH::Left,
            },
            case: match s.get("text-transform") {
                "uppercase" => TextCase::Upper,
                "lowercase" => TextCase::Lower,
                "capitalize" => TextCase::Title,
                _ => TextCase::Original,
            },
            decoration: match s.get("text-decoration-line") {
                "underline" => TextDecoration::Underline,
                "line-through" => TextDecoration::Strikethrough,
                _ => TextDecoration::None,
            },
            features: if s.get("font-variant-numeric").contains("tabular-nums") { vec![("tnum".into(), 1)] } else { Vec::new() },
            fills: vec![Paint::solid(color)],
            ..Default::default()
        }
    }

    fn text(&mut self, e: usize, at: usize, words: Vec<Piece>, room: Room) -> Option<Made> {
        let mut content = String::new();
        let mut runs: Vec<TextRun> = Vec::new();
        let mut inked = Vec::new();
        for p in words {
            let s = &self.styles[p.el];
            if matches!(s.get("visibility"), "hidden" | "collapse") {
                continue;
            }
            let keep = s.get("white-space").starts_with("pre");
            let start = content.len();
            for c in p.text.chars() {
                match c {
                    '\u{b}' => {
                        while content.ends_with(' ') {
                            content.pop();
                        }
                        content.push('\n');
                    }
                    '\n' if s.get("white-space") == "pre-line" || keep => content.push('\n'),
                    '\r' => {}
                    c if c.is_ascii_whitespace() && !keep => {
                        if !content.is_empty() && !content.ends_with([' ', '\n']) {
                            content.push(' ');
                        }
                    }
                    c if c.is_control() && c != '\t' => {}
                    c => content.push(c),
                }
            }
            if content.len() > start {
                let style = self.text_style(s);
                if p.el != e && s.get("background-clip") == "text" {
                    inked.push(p.el);
                }
                match runs.last_mut() {
                    Some(r) if r.style == style => r.end = content.len(),
                    _ => runs.push(TextRun { start, end: content.len(), style }),
                }
            }
        }
        let end = content.trim_end_matches([' ', '\n']).len();
        content.truncate(end);
        runs.retain_mut(|r| {
            r.start = r.start.min(end);
            r.end = r.end.min(end);
            r.start < r.end
        });
        if content.is_empty() || self.doc.nodes.len() > MAX_LAYERS {
            return None;
        }
        let s = self.style(e);
        let mut base = self.text_style(&s);
        if let [one] = runs.as_slice() {
            base = TextStyle { align_h: base.align_h, ..one.style.clone() };
            runs.clear();
        }
        let nowrap = matches!(s.get("white-space"), "nowrap" | "pre");
        let id = self.doc.alloc_id();
        let first: String = content.chars().take(40).map(|c| if c == '\n' { ' ' } else { c }).collect();
        let mut n = Node::new(id, NodeKind::Text(TextProps { content, style: base, runs, ..Default::default() }));
        n.name = first;
        let forced = self.forced.get(&(e, at)).copied();
        if forced.is_some()
            && let NodeKind::Text(t) = &n.kind
        {
            // Words are not broken to make room.
            let word = t.content.split_whitespace().max_by_key(|w| w.len()).unwrap_or("").to_string();
            let one = TextProps { content: word, style: t.style.clone(), auto_resize: TextAutoResize::WidthAndHeight, ..Default::default() };
            n.layout_child.min_w = Some(vds_engine::layout::fit_text(&one, Vec2::ZERO).x.min(room.w));
        }
        let fills = room.fixed
            && (forced.is_some() || room.flow != Flow::Row && (room.flow != Flow::Column || room.stretch) && !(nowrap && s.get("text-align").is_empty()));
        if let NodeKind::Text(t) = &mut n.kind {
            t.auto_resize = if fills { TextAutoResize::Height } else { TextAutoResize::WidthAndHeight };
            n.size = vds_engine::layout::fit_text(t, Vec2::new(room.w, 0.));
        }
        (n.layout_child.horizontal, n.layout_child.vertical) = (if fills { Sizing::Fill } else { Sizing::Hug }, Sizing::Hug);
        n.layout_child.grow = forced.filter(|_| room.flow == Flow::Row).unwrap_or(0.);
        n.effects = values::shadows(s.get("text-shadow"), &self.ctx(&s), s.color);
        let wraps = !nowrap && n.kind.any_text().is_some_and(|t| t.content.contains(' '));
        n.site = tag_of(&self.dom.all[e].tag, true).map(|tag| Box::new(SiteProps { tag, ..Default::default() }));
        self.doc.nodes.insert(id, n);
        if s.get("background-clip") == "text" {
            inked.push(e);
        }
        self.painted.extend(inked.into_iter().map(|e| (id, e, true)));
        Some(Made { id, key: (e, at), margin: [Some(0.); 4], align: None, stretch: room.flow != Flow::Row, grow: 0., shrinks: wraps, order: 0. })
    }

    // Looks

    fn name(&self, e: usize, tag: &str) -> String {
        let el = &self.dom.all[e];
        let tidy = |t: &str| {
            let words: Vec<&str> = t.split(['-', '_', ' ']).filter(|w| !w.is_empty()).collect();
            let mut out = words.join(" ");
            if let Some(c) = out.chars().next() {
                out.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
            }
            out.chars().filter(|c| !c.is_control()).take(60).collect::<String>()
        };
        let good = |t: &&str| {
            t.len() > 2 && t.len() < 40 && t.chars().all(|c| c.is_ascii_alphabetic() || matches!(c, '-' | '_')) && !tailwind::is_utility(t, self.screen)
        };
        let class = el.classes.iter().map(String::as_str).find(good);
        let plain = match tag {
            "header" => "Header",
            "nav" => "Navigation",
            "main" => "Main",
            "footer" => "Footer",
            "section" => "Section",
            "button" => "Button",
            "ul" | "ol" => "List",
            "li" => "Item",
            "form" => "Form",
            "input" | "textarea" | "select" => "Field",
            "table" => "Table",
            "tr" => "Row",
            "td" | "th" => "Cell",
            "a" => "Link",
            "h1" | "h2" | "h3" | "h4" => "Heading",
            "p" => "Paragraph",
            "img" => "Picture",
            "svg" => "Icon",
            "article" => "Article",
            "aside" => "Aside",
            _ => "Frame",
        };
        let alt = el.attr("alt").filter(|a| !a.trim().is_empty());
        let label =
            el.attr("aria-label").or(alt).filter(|a| !a.trim().is_empty()).map(|a| a.trim().chars().filter(|c| !c.is_control()).take(60).collect::<String>());
        label.or(class.map(tidy)).or(Some(el.id.as_str()).filter(good).map(tidy)).unwrap_or_else(|| plain.into())
    }

    fn look(&mut self, e: usize, id: NodeId, s: &Style, size: Vec2) {
        let ctx = self.ctx(s);
        let widths = ["top", "right", "bottom", "left"].map(|side| self.edge(s, side));
        let is_text = s.get("background-clip") == "text";
        let has_picture = !matches!(s.get("background-image"), "" | "none") && !is_text;
        let back = values::color(s.get("background-color"), s.color).filter(|c| c.a > 0. && !is_text);
        let side = size.x.min(if size.y > 0. { size.y } else { size.x });
        let radii = ["top-left", "top-right", "bottom-right", "bottom-left"]
            .map(|c| self.len(s, &format!("border-{c}-radius")).map_or(0., |l| if l.share > 0. { l.px + l.share * side } else { l.px }).clamp(0., 1e5));
        let mut effects = values::shadows(s.get("box-shadow"), &ctx, s.color);
        let blur = |name: &str| {
            let v = s.get(name);
            let inside = v.split("blur(").nth(1)?.split(')').next()?;
            values::length(inside, &ctx).map(|l| l.px).filter(|v| *v > 0.)
        };
        if let Some(radius) = blur("filter") {
            effects.push(Effect::LayerBlur { radius, visible: true, progressive: None });
        }
        if let Some(radius) = blur("backdrop-filter") {
            effects.push(Effect::BackgroundBlur { radius, visible: true, progressive: None });
        }
        let opacity = match s.get("opacity") {
            "" => 1.,
            v => v.strip_suffix('%').and_then(values::number).map(|v| v / 100.).or(values::plain(v, &ctx)).unwrap_or(1.).clamp(0., 1.),
        };
        if opacity == 0. {
            self.report.clear += 1;
        }
        let edge = (0..4).find(|i| widths[*i] > 0.);
        let el = &self.dom.all[e];
        let tag = tag_of(&el.tag, false);
        let alt = if el.tag == "img" { el.attr("alt").map(|a| a.chars().take(500).collect::<String>()) } else { None };
        if el.tag == "a" && el.attr("href").is_some() {
            self.report.links += 1;
        }
        let Some(n) = self.doc.get_mut(id) else { return };
        n.opacity = opacity;
        n.visible = !matches!(s.get("visibility"), "hidden" | "collapse");
        n.corner_radii = radii;
        n.effects.extend(effects);
        if let Some(c) = back {
            n.fills.insert(0, Paint::solid(c));
        }
        if let Some(i) = edge {
            let name = ["top", "right", "bottom", "left"][i];
            let color = values::color(s.get(&format!("border-{name}-color")), s.color).unwrap_or(s.color);
            if color.a > 0. {
                n.stroke.paints = vec![Paint::solid(color)];
                n.stroke.align = StrokeAlign::Inside;
                n.stroke.weight = widths[i];
                if widths != [widths[i]; 4] {
                    n.stroke.side_weights = Some(widths);
                }
                match s.get(&format!("border-{name}-style")) {
                    "dashed" => n.stroke.dashes = vec![widths[i] * 3., widths[i] * 2.],
                    "dotted" => n.stroke.dashes = vec![widths[i], widths[i]],
                    _ => {}
                }
            }
        }
        if let NodeKind::Frame(f) = &mut n.kind {
            f.clips_content = [s.get("overflow-x"), s.get("overflow-y")].iter().any(|v| matches!(*v, "hidden" | "clip" | "auto" | "scroll"));
        }
        let props = SiteProps { tag: tag.unwrap_or_default(), alt, ..Default::default() };
        if !props.is_empty() {
            n.site = Some(Box::new(props));
        }
        if has_picture {
            self.painted.push((id, e, false));
        }
    }

    /// A picture, a drawing or the box of something that plays, with the size it has by itself.
    fn picture(&mut self, e: usize, tag: &str, s: &Style, room: Room, outer: f32) -> Option<(NodeId, Vec2)> {
        match tag {
            "img" => {
                let mut src = self.dom.all[e].attr("src").unwrap_or_default().to_string();
                if src.is_empty() {
                    src = self.dom.all[e].attr("srcset").and_then(|s| s.split_whitespace().next()).unwrap_or_default().to_string();
                }
                if let Some(svg) = self.source.drawing(&src, self.report) {
                    let size = drawing_size(&svg);
                    return Some((self.drawing(e, &svg, s, room, size), size));
                }
                let found = self.source.picture(&src, self.report);
                let id = self.doc.alloc_id();
                let mut n = Node::new(id, NodeKind::Rectangle);
                n.name = self.name(e, tag);
                let mut size = Vec2::new(24., 24.);
                match found {
                    Some((key, bytes, natural)) => {
                        size = natural;
                        let scale_mode = if matches!(s.get("object-fit"), "contain" | "scale-down") { ImageScaleMode::Fit } else { ImageScaleMode::Fill };
                        n.fills = vec![Paint {
                            kind: PaintKind::Image { image_ref: key.clone(), scale_mode, props: Default::default() },
                            ..Paint::solid(Color::BLACK)
                        }];
                        self.doc.images.entry(key).or_insert(bytes);
                    }
                    None => n.fills = vec![Paint::solid(Color::rgb(0xD9, 0xD9, 0xD9))],
                }
                self.doc.nodes.insert(id, n);
                Some((id, size))
            }
            "svg" => {
                let raw = self.dom.all[e].raw.clone();
                let size = drawing_size(&raw);
                Some((self.drawing(e, &raw, s, room, size), size))
            }
            "video" | "iframe" | "canvas" | "object" | "embed" | "audio" => {
                self.report.players += 1;
                let id = self.doc.alloc_id();
                let mut n = Node::new(id, NodeKind::Rectangle);
                n.name = tag.into();
                n.fills = vec![Paint::solid(Color::rgb(0xD9, 0xD9, 0xD9))];
                let poster = self.dom.all[e].attr("poster").map(String::from).and_then(|p| self.source.picture(&p, self.report));
                if let Some((key, bytes, _)) = poster {
                    n.fills = vec![Paint {
                        kind: PaintKind::Image { image_ref: key.clone(), scale_mode: ImageScaleMode::Fill, props: Default::default() },
                        ..Paint::solid(Color::BLACK)
                    }];
                    self.doc.images.entry(key).or_insert(bytes);
                }
                self.doc.nodes.insert(id, n);
                Some((id, Vec2::new(300f32.min(outer.max(1.)), 150.)))
            }
            _ => None,
        }
    }

    fn drawing(&mut self, e: usize, svg: &str, s: &Style, room: Room, natural: Vec2) -> NodeId {
        let side =
            |name: &str, all: Option<f32>| self.len(s, name).and_then(|l| if l.share != 0. { all.map(|a| l.of(a)) } else { Some(l.px) }).filter(|v| *v > 0.);
        let (w, h) = (side("width", Some(room.w)), side("height", room.h));
        let ratio = natural.x / natural.y.max(0.01);
        let size = match (w, h) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w / ratio),
            (None, Some(h)) => (h * ratio, h),
            _ => (natural.x, natural.y),
        };
        let c = s.color;
        let color = format!("#{}", c.to_hex());
        let mut extra = format!(" width=\"{}\" height=\"{}\"", size.0.min(1e4), size.1.min(1e4));
        for name in ["fill", "stroke", "stroke-width"] {
            let v = s.get(name);
            if v.is_empty() || v.contains(['"', '<', '&']) {
                continue;
            }
            let v = values::color(v, s.color).map_or(v.to_string(), |c| if c.a == 0. { "none".into() } else { format!("#{}", c.to_hex()) });
            extra += &format!(" {name}=\"{v}\"");
        }
        let end = svg.find('>').unwrap_or(0);
        let head = svg.get(4..end).unwrap_or("");
        let (attrs, _, _) = super::dom::attributes(&format!("{head}>"));
        let mut open = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"".to_string();
        for (n, v) in &attrs {
            let ours = extra.contains(&format!(" {n}=\""));
            if ours || n.starts_with("xmlns") || matches!(n.as_str(), "class" | "style") || !n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                continue;
            }
            let n = match n.as_str() {
                "viewbox" => "viewBox",
                "preserveaspectratio" => "preserveAspectRatio",
                n => n,
            };
            open += &format!(" {n}=\"{}\"", v.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;"));
        }
        if !attrs.iter().any(|(n, _)| n == "viewbox") {
            open += &format!(" viewBox=\"0 0 {} {}\"", natural.x, natural.y);
        }
        let closed = if head.trim_end().ends_with('/') { "</svg>" } else { "" };
        let mut shared = String::new();
        for part in svg.split("<use").skip(1).take(50) {
            let id = part.split('#').nth(1).and_then(|p| p.split(['"', '\'']).next()).unwrap_or("");
            if let Some(symbol) = self.symbols.get(id).filter(|s| !svg.contains(s.as_str()) && !shared.contains(s.as_str())) {
                shared += symbol;
            }
        }
        let body = svg.get(end + 1..).unwrap_or("").replace("currentColor", &color).replace("currentcolor", &color);
        let whole = format!("{open}{extra}>{shared}{body}{closed}").replace("currentColor", &color);
        let name = self.name(e, "svg");
        if !self.drawings.contains_key(&whole) {
            let mut scratch = Document::new("");
            let made = if self.drawings.len() < 3000 { crate::ops::read_svg(&mut scratch, &whole, &name).ok() } else { None };
            self.drawings.insert(whole.clone(), made);
        }
        let room_left = MAX_LAYERS.saturating_sub(self.doc.nodes.len());
        let Some(Some(made)) = self.drawings.get(&whole).map(|d| d.as_ref().filter(|d| d.nodes.len() < room_left)) else {
            self.report.drawings += 1;
            let id = self.doc.alloc_id();
            self.doc.nodes.insert(id, Node::new(id, NodeKind::Rectangle));
            return id;
        };
        let ids: HashMap<NodeId, NodeId> = made.nodes.iter().map(|n| (n.id, self.doc.alloc_id())).collect();
        let to = |id: &NodeId| ids.get(id).copied().unwrap_or(*id);
        for n in &made.nodes {
            let mut n = n.clone();
            n.id = to(&n.id);
            n.parent = n.parent.map(|p| to(&p));
            n.children = n.children.iter().map(to).collect();
            self.doc.nodes.insert(n.id, n);
        }
        for (key, bytes) in &made.images {
            self.doc.images.entry(key.clone()).or_insert_with(|| bytes.clone());
        }
        let root = to(&made.nodes[0].id);
        // A frame keeps the empty edge around the drawing and the size it has on the page.
        let id = self.doc.alloc_id();
        let mut n = Node::new(id, NodeKind::Frame(FrameProps::default()));
        n.name = name;
        n.size = Vec2::new(size.0, size.1);
        self.doc.nodes.insert(id, n);
        self.hang(id, vec![root]);
        id
    }

    // After the layout

    fn lay_out(&mut self, frame: NodeId) {
        let mut ed = Edit::new();
        vds_engine::layout::layout_node(&mut self.doc, &mut ed, frame);
        for l in &self.loose {
            vds_engine::layout::layout_node(&mut self.doc, &mut ed, l.id);
        }
    }

    /// Finds rows and columns whose content is wider than they are, and lets it wrap in the next round.
    fn widen(&mut self) -> bool {
        let mut again = false;
        for l in self.lines.iter().filter(|l| l.fixed && !l.wraps) {
            let Some(f) = self.doc.get(l.frame) else { continue };
            let Some(al) = f.kind.frame_props().and_then(|f| f.auto_layout) else { continue };
            let inner = f.size.x - al.padding[1] - al.padding[3];
            let width = |id: NodeId| self.doc.get(id).map_or(0., |n| n.size.x);
            if l.row {
                let kids: Vec<NodeId> = f.children.iter().copied().filter(|c| self.doc.get(*c).is_some_and(|n| !n.layout_child.absolute)).collect();
                let total: f32 = kids.iter().map(|c| width(*c)).sum::<f32>() + al.item_spacing * kids.len().saturating_sub(1) as f32;
                if total <= inner + 0.5 {
                    continue;
                }
                for (id, key, _, shrinks, _) in &l.items {
                    if *shrinks && self.mode(*id, true) != Sizing::Fill && !self.forced.contains_key(key) {
                        self.forced.insert(*key, width(*id).max(1.));
                        again = true;
                    }
                }
            } else {
                for (id, key, _, shrinks, _) in &l.items {
                    if *shrinks && self.mode(*id, true) == Sizing::Hug && width(*id) > inner + 0.5 && !self.forced.contains_key(key) {
                        self.forced.insert(*key, 1.);
                        again = true;
                    }
                }
            }
        }
        again
    }

    /// Boxes in a row become as high as the row, and those that grow downwards take the room that is left.
    fn settle_heights(&mut self, frame: NodeId) {
        let mut lines = std::mem::take(&mut self.lines);
        lines.sort_by_key(|l| l.frame);
        let mut done: HashSet<NodeId> = HashSet::new();
        for _ in 0..4 {
            let mut changed = false;
            for l in &lines {
                let Some(f) = self.doc.get(l.frame) else { continue };
                let Some(al) = f.kind.frame_props().and_then(|f| f.auto_layout) else { continue };
                let inner = f.size.y - al.padding[0] - al.padding[2];
                let given = self.mode(l.frame, false) != Sizing::Hug || f.layout_child.min_h.is_some_and(|m| f.size.y <= m + 0.5);
                let height = |id: NodeId| self.doc.get(id).map_or(0., |n| n.size.y);
                if l.row && !l.wraps {
                    let tallest = l.items.iter().map(|i| height(i.0)).fold(0., f32::max);
                    let room = if given { inner.max(0.) } else { tallest };
                    let wish: Vec<NodeId> = l.items.iter().filter(|i| i.2).map(|i| i.0).collect();
                    for id in wish {
                        let is_frame = self.doc.get(id).is_some_and(|n| matches!(n.kind, NodeKind::Frame(_)));
                        if is_frame && height_of(&self.doc, id) < room - 0.5 && done.insert(id) {
                            self.side(id, false, Sizing::Fill, room);
                            changed = true;
                        }
                    }
                } else if !l.row && given {
                    let wish: Vec<(NodeId, f32)> = l.items.iter().filter(|i| i.4 > 0.).map(|i| (i.0, i.4)).collect();
                    for (id, grow) in wish {
                        if done.insert(id) {
                            let now = height_of(&self.doc, id);
                            self.side(id, false, Sizing::Fill, now);
                            if let Some(n) = self.doc.get_mut(id) {
                                n.layout_child.grow = grow;
                                n.layout_child.min_h.get_or_insert(now);
                            }
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
            self.lay_out(frame);
        }
        self.lines = lines;
    }

    fn place_loose(&mut self) {
        for l in std::mem::take(&mut self.loose) {
            let Some(size) = self.doc.get(l.around).map(|n| n.size) else { continue };
            let s = self.style(l.el);
            let Some(own) = self.doc.get(l.id).map(|n| n.size) else { continue };
            let margin = |side: &str| self.px(&s, &format!("margin-{side}"), size.x);
            let axis = |a: &str, b: &str, side: f32, own: f32| {
                let (from, to) = (self.len(&s, a).map(|l| l.of(side)), self.len(&s, b).map(|l| l.of(side)));
                let free = s.get(&format!("margin-{a}")) == "auto" && s.get(&format!("margin-{b}")) == "auto";
                match (from, to) {
                    (Some(f), Some(t)) if free => (f + (side - f - t - own) / 2., Constraint::Center),
                    (Some(f), Some(t)) if (side - f - t - own).abs() < 1. => (f + margin(a), Constraint::Stretch),
                    (Some(f), _) => (f + margin(a), if f > side * 0.4 && f < side * 0.6 { Constraint::Center } else { Constraint::Min }),
                    (None, Some(t)) => (side - t - own - margin(b), Constraint::Max),
                    _ => (margin(a), Constraint::Min),
                }
            };
            let (mut x, h) = axis("left", "right", size.x, own.x);
            let (mut y, v) = axis("top", "bottom", size.y, own.y);
            let ctx = self.ctx(&s);
            let moves = format!("{} translate({})", s.get("transform"), split(s.get("translate"), ' ').join(","));
            let mut turn = values::angle(s.get("rotate")).unwrap_or(0.);
            for part in split(&moves, ' ') {
                let Some((name, inside)) = part.strip_suffix(')').and_then(|p| p.split_once('(')) else { continue };
                let v = split(inside, ',');
                let len = |i: usize, side: f32| v.get(i).and_then(|t| values::length(t, &ctx)).map_or(0., |l| l.of(side));
                match name {
                    "translate" | "translate3d" => {
                        x += len(0, own.x);
                        y += len(1, own.y);
                    }
                    "translateX" => x += len(0, own.x),
                    "translateY" => y += len(0, own.y),
                    "rotate" => turn += v.first().and_then(|t| values::angle(t)).unwrap_or(0.),
                    _ => self.report.transforms += 1,
                }
            }
            if let Some(n) = self.doc.get_mut(l.id) {
                let half = Vec2::new(own.x / 2., own.y / 2.);
                let turned = Affine::rotate(turn.to_radians()) * Affine::translate(-half.x, -half.y);
                n.transform = if turn == 0. { Affine::translate(x, y) } else { Affine::translate(x + half.x, y + half.y) * turned };
                (n.constraints.horizontal, n.constraints.vertical) = (h, v);
                (n.layout_child.horizontal, n.layout_child.vertical) = (keep(n.layout_child.horizontal), keep(n.layout_child.vertical));
            }
        }
    }

    /// Gradients and background pictures, which need the final size.
    fn paint(&mut self) {
        for (id, e, is_text) in std::mem::take(&mut self.painted) {
            let e = if e == usize::MAX { 0 } else { e };
            let s = self.style(e);
            let Some(size) = self.doc.get(id).map(|n| n.size) else { continue };
            let ctx = self.ctx(&s);
            let layers = split(s.get("background-image"), ',');
            let (sizes, repeats) = (split(s.get("background-size"), ','), split(s.get("background-repeat"), ','));
            let mut paints = Vec::new();
            for (i, layer) in layers.iter().enumerate().take(16) {
                let of = |l: &[&str]| if l.is_empty() { String::new() } else { l[i % l.len()].to_string() };
                if layer.contains("gradient(") {
                    if !matches!(of(&sizes).as_str(), "" | "auto" | "cover" | "contain" | "100% 100%" | "100%") {
                        self.report.patterns += 1;
                        continue;
                    }
                    match values::gradient(layer, size, &ctx, s.color) {
                        Some(p) => paints.push(p),
                        None => self.report.patterns += 1,
                    }
                } else if let Some(url) = values::url(layer) {
                    let Some((key, bytes, natural)) = self.source.picture(&url, self.report) else { continue };
                    self.doc.images.entry(key.clone()).or_insert(bytes);
                    let fit = of(&sizes);
                    let whole = of(&repeats) == "no-repeat";
                    let scale_mode = match fit.as_str() {
                        "cover" => ImageScaleMode::Fill,
                        "contain" => ImageScaleMode::Fit,
                        _ if whole => ImageScaleMode::Fit,
                        _ => ImageScaleMode::Tile,
                    };
                    let mut props = vds_doc::ImageProps::default();
                    if scale_mode == ImageScaleMode::Tile
                        && let Some(l) = values::length(fit.split(' ').next().unwrap_or(""), &ctx)
                    {
                        props.tile_scale = (l.of(size.x) / natural.x.max(1.)).clamp(0.01, 100.);
                    }
                    paints.push(Paint { kind: PaintKind::Image { image_ref: key, scale_mode, props }, ..Paint::solid(Color::BLACK) });
                }
            }
            paints.reverse();
            let Some(n) = self.doc.get_mut(id) else { continue };
            if is_text {
                if let NodeKind::Text(t) = &mut n.kind
                    && !paints.is_empty()
                {
                    let clear = |s: &TextStyle| s.fills.iter().all(|p| matches!(p.kind, PaintKind::Solid(c) if c.a == 0.));
                    if clear(&t.style) {
                        t.style.fills.clone_from(&paints);
                    }
                    t.runs.iter_mut().filter(|r| clear(&r.style)).for_each(|r| r.style.fills.clone_from(&paints));
                }
            } else {
                if e == 0 && n.fills.is_empty() && paints.is_empty() {
                    n.fills.push(Paint::solid(Color::WHITE));
                }
                n.fills.extend(paints);
            }
        }
    }
}

fn keep(s: Sizing) -> Sizing {
    if s == Sizing::Fill { Sizing::Fixed } else { s }
}

fn height_of(doc: &Document, id: NodeId) -> f32 {
    doc.get(id).map_or(0., |n| n.size.y)
}

trait Clear {
    fn empty(&mut self);
}

impl<T> Clear for Vec<T> {
    fn empty(&mut self) {
        self.clear();
    }
}

fn along_stretches(items: &str, s: &Style) -> bool {
    let own = s.get("justify-self");
    matches!(if own.is_empty() || own == "auto" { items } else { own }, "" | "normal" | "stretch")
}

/// Margins of blocks that touch count once: the larger one.
fn collapse(made: &mut [Made]) {
    for i in 1..made.len() {
        let (a, b) = (made[i - 1].margin[2].unwrap_or(0.), made[i].margin[0].unwrap_or(0.));
        let both = if a >= 0. && b >= 0. { a.max(b) } else { a + b };
        (made[i - 1].margin[2], made[i].margin[0]) = (Some(both.max(0.)), Some(both.min(0.)));
    }
    if let Some(first) = made.first_mut() {
        first.margin[0].get_or_insert(0.);
    }
    if let Some(last) = made.last_mut() {
        last.margin[2].get_or_insert(0.);
    }
}

fn tag_of(tag: &str, text: bool) -> Option<SiteTag> {
    Some(match (tag, text) {
        ("h1", true) => SiteTag::H1,
        ("h2", true) => SiteTag::H2,
        ("h3", true) => SiteTag::H3,
        ("p", true) => SiteTag::P,
        ("header", false) => SiteTag::Header,
        ("nav", false) => SiteTag::Nav,
        ("section", false) => SiteTag::Section,
        ("article", false) => SiteTag::Article,
        ("aside", false) => SiteTag::Aside,
        ("footer", false) => SiteTag::Footer,
        ("ul" | "ol", false) => SiteTag::List,
        ("button", false) => SiteTag::Button,
        _ => return None,
    })
}

fn ratio(text: &str, ctx: &Ctx) -> Option<f32> {
    let text = text.strip_prefix("auto").unwrap_or(text);
    let v = match text.split_once('/') {
        Some((a, b)) => values::plain(a, ctx)? / values::plain(b, ctx)?,
        None => values::plain(text, ctx)?,
    };
    (v.is_finite() && v > 0.).then_some(v)
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let hex = rest.bytes().take(6).take_while(u8::is_ascii_hexdigit).count();
        if hex > 0 {
            out.extend(u32::from_str_radix(&rest[..hex], 16).ok().and_then(char::from_u32));
            rest = &rest[hex..];
            rest = rest.strip_prefix(' ').unwrap_or(rest);
        }
    }
    out + rest
}

/// The size an SVG has by itself.
fn drawing_size(svg: &str) -> Vec2 {
    let Some(at) = svg.find("<svg") else { return Vec2::new(24., 24.) };
    let (attrs, _, _) = super::dom::attributes(&svg[at + 4..]);
    let get = |n: &str| attrs.iter().find(|(a, _)| a == n).map(|(_, v)| v.trim());
    let px = |n: &str| get(n).and_then(|v| values::number(v.strip_suffix("px").unwrap_or(v))).filter(|v| *v > 0.);
    let view: Vec<f32> = get("viewbox").map(|v| v.split([' ', ',']).filter_map(values::number).collect()).unwrap_or_default();
    let view = if let [_, _, w, h] = view[..] { Some((w, h)).filter(|(w, h)| *w > 0. && *h > 0.) } else { None };
    let (w, h) = match (px("width"), px("height"), view) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some(v)) => (w, w * v.1 / v.0),
        (None, Some(h), Some(v)) => (h * v.0 / v.1, h),
        (_, _, Some(v)) => v,
        _ => (300., 150.),
    };
    Vec2::new(w.min(1e4), h.min(1e4))
}

#[derive(Clone, Debug, PartialEq)]
enum Track {
    Share(f32),
    Px(f32),
    Content,
}

fn tracks(text: &str, ctx: &Ctx, width: f32, gap: f32, items: usize) -> Vec<Track> {
    fn one(t: &str, ctx: &Ctx, width: f32) -> Track {
        if let Some(v) = t.strip_suffix("fr").and_then(values::number) {
            return Track::Share(v.clamp(0., 1e4));
        }
        if let Some(inside) = t.strip_prefix("minmax(").and_then(|t| t.strip_suffix(')')) {
            return one(split(inside, ',').last().copied().unwrap_or("auto"), ctx, width);
        }
        values::length(t, ctx).map_or(Track::Content, |l| Track::Px(l.of(width).max(0.)))
    }
    let mut out = Vec::new();
    if matches!(text, "none" | "subgrid") {
        return out;
    }
    for t in split(text, ' ') {
        if t.starts_with('[') || t.ends_with(']') {
            continue;
        }
        let Some((count, list)) = t.strip_prefix("repeat(").and_then(|t| t.strip_suffix(')')).and_then(|t| t.split_once(',')) else {
            out.push(one(t, ctx, width));
            continue;
        };
        let list: Vec<&str> = split(list, ' ');
        let count = count.trim();
        let times = match values::number(count) {
            Some(v) => v.clamp(1., MAX_TRACKS as f32) as usize,
            None => {
                let least = list.first().map(|t| {
                    let t = t.strip_prefix("minmax(").and_then(|t| t.split(',').next().filter(|_| !t.contains("min("))).unwrap_or_else(|| {
                        t.split("min(").last().unwrap_or("").split([',', ')']).find(|p| p.trim().ends_with("px") || p.trim().ends_with("em")).unwrap_or(t)
                    });
                    values::length(t, ctx).map_or(200., |l| l.of(width))
                });
                let fits = ((width + gap) / (least.unwrap_or(200.).max(1.) + gap)).floor().clamp(1., MAX_TRACKS as f32) as usize;
                if count == "auto-fit" { fits.min(items.max(1)) } else { fits }
            }
        };
        for _ in 0..times {
            out.extend(list.iter().map(|t| one(t, ctx, width)));
        }
    }
    out.truncate(MAX_TRACKS);
    if !out.iter().any(|t| matches!(t, Track::Share(_))) && out.iter().all(|t| *t == Track::Content) {
        out.iter_mut().for_each(|t| *t = Track::Share(1.));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_are_counted() {
        let ctx = Ctx { font: 16., root: 16., screen: Screen { width: 1000., height: 800. } };
        let of = |t: &str| tracks(t, &ctx, 1000., 20., 5);
        assert_eq!(of("repeat(3, minmax(0, 1fr))"), vec![Track::Share(1.); 3]);
        assert_eq!(of("200px 1fr auto"), vec![Track::Px(200.), Track::Share(1.), Track::Content]);
        assert_eq!(of("repeat(auto-fill, minmax(300px, 1fr))").len(), 3);
        assert_eq!(of("repeat(auto-fit, minmax(min(100%, 18rem), 1fr))").len(), 3);
        assert_eq!(of("repeat(99999999, 1fr)").len(), MAX_TRACKS);
        assert!(of("none").is_empty() && of("").is_empty());
    }
}
