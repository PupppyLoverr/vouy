//! Looks for mistakes that people and agents make, and repairs them. A finding names the layers
//! it is about. When in doubt there is none: a list with noise is not read.

mod tokens;

use std::collections::{BTreeMap, HashMap, HashSet};

use vds_doc::{
    BlendMode, Color, Document, Effect, LayoutDirection, Node, NodeId, NodeKind, Overflow, OverrideField, Paint, PaintKind, Rect, Sizing, Style, StyleProperty,
    TextAutoResize, Trigger, VariableKind, VariableValue,
};
use vds_engine::textmeasure::measure;

use crate::editor::{EditError, EditResult, Editor, node_bounds};
use crate::markup::values::show_number;
use crate::ops::Placement;

const LONGEST_TEXT: usize = 20_000;
pub const MAX_FINDINGS: usize = 200;
const FINGER: f32 = 44.;
const TINY: f32 = 11.;
const NEAR: f32 = 3.;
const MOST_SIZES: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Contrast,
    CutOff,
    TouchTarget,
    SmallText,
    OffScreen,
    Alignment,
    Spacing,
    Color,
    Token,
    TextSizes,
    Copy,
    Empty,
    Hidden,
    Name,
}

impl Kind {
    pub const ALL: [Kind; 14] = [
        Kind::Contrast,
        Kind::CutOff,
        Kind::TouchTarget,
        Kind::SmallText,
        Kind::OffScreen,
        Kind::Alignment,
        Kind::Spacing,
        Kind::Color,
        Kind::Token,
        Kind::TextSizes,
        Kind::Copy,
        Kind::Empty,
        Kind::Hidden,
        Kind::Name,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Contrast => "contrast",
            Kind::CutOff => "cut_off",
            Kind::TouchTarget => "touch_target",
            Kind::SmallText => "small_text",
            Kind::OffScreen => "off_screen",
            Kind::Alignment => "alignment",
            Kind::Spacing => "spacing",
            Kind::Color => "color",
            Kind::Token => "token",
            Kind::TextSizes => "text_sizes",
            Kind::Copy => "copy",
            Kind::Empty => "empty",
            Kind::Hidden => "hidden",
            Kind::Name => "name",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Contrast => "Contrast",
            Kind::CutOff => "Cut off",
            Kind::TouchTarget => "Touch target",
            Kind::SmallText => "Small text",
            Kind::OffScreen => "Off the frame",
            Kind::Alignment => "Alignment",
            Kind::Spacing => "Spacing",
            Kind::Color => "Color",
            Kind::Token => "Variable",
            Kind::TextSizes => "Text sizes",
            Kind::Copy => "Detached copy",
            Kind::Empty => "Empty layer",
            Kind::Hidden => "Hidden layer",
            Kind::Name => "Name",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub kind: Kind,
    pub ids: Vec<NodeId>,
    pub message: String,
    pub fix: Option<Fix>,
}

/// A change that repairs a finding, for all of its layers.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    TextColor(Color),
    /// The text gets the height that it needs.
    GrowText,
    /// The text wraps inside of what is around it.
    WrapText(f32),
    /// The frame gets as high as what is in it.
    FitFrame,
    Scroll,
    /// At least this wide and high.
    AtLeast {
        w: Option<f32>,
        h: Option<f32>,
    },
    TextSize(f32),
    Move {
        dx: f32,
        dy: f32,
    },
    /// Ties a fill, a border or a text color to a variable.
    Follow {
        list: &'static str,
        variable: String,
        name: String,
    },
    /// Ties a number to a variable that has it.
    Bind {
        key: &'static str,
        variable: String,
        name: String,
    },
    Style {
        key: String,
        name: String,
    },
    /// Text sizes and what they become.
    MergeSizes(Vec<(f32, f32)>),
    Link(NodeId),
    Delete,
    Rename(String),
}

impl Fix {
    /// What a button for it says.
    pub fn label(&self) -> String {
        match self {
            Fix::TextColor(c) => format!("Use {}", hex(c)),
            Fix::GrowText => "Fit the height".into(),
            Fix::WrapText(_) => "Wrap the text".into(),
            Fix::FitFrame => "Fit the height".into(),
            Fix::Scroll => "Let it scroll".into(),
            Fix::AtLeast { .. } => format!("Make it {FINGER}"),
            Fix::TextSize(v) => format!("Set {}", show_number(*v)),
            Fix::Move { .. } => "Line up".into(),
            Fix::Follow { name, .. } | Fix::Bind { name, .. } => format!("Follow {name}"),
            Fix::Style { name, .. } => format!("Use {name}"),
            Fix::MergeSizes(_) => "Merge sizes".into(),
            Fix::Link(_) => "Make it an instance".into(),
            Fix::Delete => "Delete".into(),
            Fix::Rename(name) => format!("Name it {name}"),
        }
    }
}

fn hex(c: &Color) -> String {
    crate::tools::look::hex(c, 1.)
}

impl Editor {
    /// What could be wrong on a page or in a layer, the most important first.
    pub fn review(&self, root: NodeId) -> EditResult<Vec<Finding>> {
        let n = self.node(root)?;
        let screens: Vec<NodeId> = if matches!(n.kind, NodeKind::Page { .. }) { screens(&self.doc, n) } else { vec![root] };
        let mut out = Vec::new();
        let shared = Shared::of(self);
        for s in screens {
            Screen::new(self, &shared, s).look(&mut out);
        }
        out.sort_by_key(|f: &Finding| f.kind);
        out.truncate(MAX_FINDINGS);
        Ok(out)
    }

    /// Repairs findings that have a fix, as one undo step. Returns how many were repaired.
    pub fn fix_findings(&mut self, findings: &[Finding]) -> EditResult<usize> {
        // They were found in the resting design.
        self.at_rest(|e| {
            e.one_step(|e| {
                let mut count = 0;
                for f in findings {
                    let Some(fix) = &f.fix else { continue };
                    // An earlier fix can have removed a layer.
                    let ids: Vec<NodeId> = f.ids.iter().copied().filter(|id| e.doc.get(*id).is_some()).collect();
                    if ids.is_empty() {
                        continue;
                    }
                    e.apply_fix(&ids, fix)?;
                    count += 1;
                }
                Ok(count)
            })
        })
    }

    fn apply_fix(&mut self, ids: &[NodeId], fix: &Fix) -> EditResult {
        match fix {
            Fix::TextColor(c) => self.edit_nodes(ids, |n| paint_text(n, *c)).map(|_| ()),
            Fix::GrowText => self.edit_nodes(ids, |n| resize_text(n, TextAutoResize::Height)).map(|_| ()),
            Fix::WrapText(room) => {
                for id in ids {
                    match self.in_layout(*id) {
                        true => self.set_sizing(&[*id], Some(Sizing::Fill), None)?,
                        false => self.place(&[*id], Placement { w: Some(*room), ..Default::default() })?,
                    }
                }
                Ok(())
            }
            Fix::FitFrame => self.set_sizing(ids, None, Some(Sizing::Hug)),
            Fix::Scroll => self.set_overflow(ids, Overflow::Vertical),
            Fix::AtLeast { w, h } => ids.iter().try_for_each(|id| self.enlarge(*id, *w, *h)),
            Fix::TextSize(size) => self.resize_texts(ids, &|_| *size),
            Fix::MergeSizes(list) => self.resize_texts(ids, &|now| list.iter().find(|(from, _)| same(*from, now)).map_or(now, |(_, to)| *to)),
            Fix::Move { dx, dy } => {
                for id in ids {
                    let p = self.position_of(*id)?;
                    let to = Placement { x: p.x.map(|x| x + dx), y: p.y.map(|y| y + dy), ..Default::default() };
                    self.place(&[*id], to)?;
                }
                Ok(())
            }
            Fix::Follow { list, variable, .. } => self.bind(ids, &format!("{list}/0"), variable),
            Fix::Bind { key, variable, .. } => self.bind(ids, key, variable),
            Fix::Style { key, .. } => self.apply_style(ids, key),
            Fix::Link(component) => ids.iter().try_for_each(|id| self.link_copy(*id, *component)),
            Fix::Delete => self.delete(ids),
            Fix::Rename(name) => ids.iter().try_for_each(|id| self.rename(*id, name)),
        }
    }

    fn in_layout(&self, id: NodeId) -> bool {
        self.doc.get(id).is_some_and(|n| crate::markup::attrs::flows(&self.doc, n))
    }

    fn resize_texts(&mut self, ids: &[NodeId], to: &dyn Fn(f32) -> f32) -> EditResult {
        self.edit_nodes(ids, |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.style.font_size = to(t.style.font_size);
                t.runs.iter_mut().for_each(|r| r.style.font_size = to(r.style.font_size));
            }
        })
        .map(|_| ())
    }

    /// Makes a layer larger around its centre.
    fn enlarge(&mut self, id: NodeId, w: Option<f32>, h: Option<f32>) -> EditResult {
        let p = self.position_of(id)?;
        let shift = |at: Option<f32>, now: Option<f32>, to: Option<f32>| Some(at? - (to? - now?) / 2.);
        let to = Placement { x: shift(p.x, p.w, w), y: shift(p.y, p.h, h), w, h, rotation: None };
        self.place(&[id], to)?;
        let hugged = |n: &Node| n.kind.frame_props().and_then(|f| f.auto_layout);
        let Some(al) = self.doc.get(id).and_then(hugged) else { return Ok(()) };
        // What is in the middle now stays there.
        self.edit_nodes(&[id], |n| {
            if let Some(al) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
                let row = al.direction == LayoutDirection::Horizontal;
                if if row { h } else { w }.is_some() {
                    al.counter_align = vds_doc::LayoutAlign::Center;
                }
                if if row { w } else { h }.is_some() && al.primary_align == vds_doc::LayoutAlign::Start {
                    al.primary_align = vds_doc::LayoutAlign::Center;
                }
            }
        })?;
        let _ = al;
        Ok(())
    }

    /// Puts an instance in the place of a frame that looks like its component, and keeps the words.
    fn link_copy(&mut self, id: NodeId, component: NodeId) -> EditResult {
        let old = self.node(id)?.clone();
        let parent = old.parent.ok_or(EditError::NoLayer(id.0))?;
        let index = self.node(parent)?.children.iter().position(|c| *c == id).unwrap_or(0);
        let words = |doc: &Document, root: NodeId| {
            let mut out = Vec::new();
            doc.walk(root, |n, _| {
                if let NodeKind::Text(t) = &n.kind {
                    out.push((n.id, t.content.clone()));
                }
            });
            out
        };
        let said = words(&self.doc, id);
        let at = self.position_of(id)?;
        let new = self.create_instance(component, parent, vds_doc::Vec2::ZERO)?;
        self.move_to(&[new], parent, index)?;
        for ((to, now), (_, text)) in words(&self.doc, new).into_iter().zip(said) {
            if now != text {
                self.set_text(to, &text)?;
            }
        }
        self.delete(&[id])?;
        let (across, down) = (old.layout_child.horizontal, old.layout_child.vertical);
        let fill = |s: Sizing| (s == Sizing::Fill).then_some(s);
        if self.in_layout(new) {
            self.set_sizing(&[new], fill(across), fill(down))?;
        } else {
            self.place(&[new], Placement { x: at.x, y: at.y, ..Default::default() })?;
        }
        Ok(())
    }
}

fn paint_text(n: &mut Node, c: Color) {
    if let NodeKind::Text(t) = &mut n.kind {
        let old = t.style.fills.clone();
        t.style.fills = vec![Paint::solid(c)];
        t.runs.iter_mut().filter(|r| r.style.fills == old).for_each(|r| r.style.fills = vec![Paint::solid(c)]);
    }
}

fn resize_text(n: &mut Node, mode: TextAutoResize) {
    if let NodeKind::Text(t) = &mut n.kind {
        (t.auto_resize, t.max_lines) = (mode, None);
        n.layout_child.vertical = Sizing::Hug;
    }
}

fn same(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

/// The frames that lie on a page, also inside of sections.
fn screens(doc: &Document, n: &Node) -> Vec<NodeId> {
    let mut out = Vec::new();
    for c in n.children.iter().filter_map(|c| doc.get(*c)) {
        match c.kind {
            NodeKind::Section | NodeKind::ComponentSet(_) => out.extend(screens(doc, c)),
            _ => out.push(c.id),
        }
    }
    out
}

fn luminance(c: &Color) -> f32 {
    let part = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
}

/// The contrast of two opaque colours by WCAG 2, from 1 to 21.
pub fn contrast(a: &Color, b: &Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn over(top: &Color, alpha: f32, below: &Color) -> Color {
    let mix = |t: f32, b: f32| t * alpha + b * (1. - alpha);
    Color { r: mix(top.r, below.r), g: mix(top.g, below.g), b: mix(top.b, below.b), a: 1. }
}

/// The nearest colour with the same hue that has enough contrast on `back`.
fn readable(c: &Color, back: &Color, needed: f32) -> Option<Color> {
    let toward =
        |to: f32| (1..=50).map(|i| over(&Color { r: to, g: to, b: to, a: 1. }, i as f32 / 50., c)).map(|c| rounded(&c)).find(|c| contrast(c, back) >= needed);
    let dark = luminance(back) > 0.18;
    let (first, second) = if dark { (0., 1.) } else { (1., 0.) };
    toward(first).or_else(|| toward(second))
}

fn rounded(c: &Color) -> Color {
    let r = |v: f32| (v * 255.).round() / 255.;
    Color { r: r(c.r), g: r(c.g), b: r(c.b), a: c.a }
}

/// How far two colours are apart, in steps of 255 in the channel that differs most.
fn apart(a: &Color, b: &Color) -> f32 {
    [a.r - b.r, a.g - b.g, a.b - b.b].iter().fold(0f32, |m, d| m.max(d.abs())) * 255.
}

fn solid(p: &[Paint]) -> Option<(Color, f32)> {
    let mut shown = p.iter().filter(|p| p.visible && p.opacity > 0.);
    match (shown.next()?, shown.next()) {
        (Paint { kind: PaintKind::Solid(color), opacity, .. }, None) => Some((*color, opacity * color.a)),
        _ => None,
    }
}

/// What all screens need, read once.
struct Shared {
    /// Name of a component, its id and its outline.
    components: Vec<(String, NodeId, String)>,
    styles: Vec<(String, String, Color)>,
    colors: Vec<(String, String)>,
    linked: HashSet<NodeId>,
}

impl Shared {
    fn of(e: &Editor) -> Self {
        let doc = &e.doc;
        let mains = doc.nodes.values().filter(|n| matches!(n.kind, NodeKind::Component(_)) && !n.children.is_empty());
        let mut styles = Vec::new();
        for s in e.styles().into_iter().filter(|s| s.property == StyleProperty::Fill) {
            if let Some((c, _)) = doc
                .styles
                .get(&s.key)
                .and_then(|v| match v {
                    Style::Fill(fills) => solid(fills),
                    _ => None,
                })
                .filter(|(_, a)| *a == 1.)
            {
                styles.push((s.key, s.name, c));
            }
        }
        let mut colors: Vec<(String, String)> =
            doc.variables.values().filter(|v| v.kind == VariableKind::Color).map(|v| (v.id.clone(), v.name.clone())).collect();
        colors.sort_by(|a, b| a.1.cmp(&b.1));
        let mut linked = HashSet::new();
        for n in doc.nodes.values() {
            for r in &n.prototype.reactions {
                crate::ops::prototype::each_action(&r.actions, &mut |a| linked.extend(crate::ops::prototype::target_of(a)));
            }
        }
        Self { components: mains.map(|n| (n.name.clone(), n.id, outline(doc, n.id))).collect(), styles, colors, linked }
    }
}

/// Kinds and names of the layers below `id`.
fn outline(doc: &Document, id: NodeId) -> String {
    let mut out = String::new();
    doc.walk(id, |n, _| {
        if n.id != id {
            out.push_str(n.kind.default_name());
            out.push_str(if matches!(n.kind, NodeKind::Text(_)) { "" } else { &n.name });
            out.push('\n');
        }
    });
    out
}

/// One layer as it is seen, back to front.
struct Seen {
    id: NodeId,
    bounds: Rect,
    /// Opacity with that of the layers around it.
    alpha: f32,
    in_instance: bool,
}

struct Screen<'a> {
    e: &'a Editor,
    shared: &'a Shared,
    root: NodeId,
    area: Rect,
    all: Vec<Seen>,
}

impl<'a> Screen<'a> {
    fn new(e: &'a Editor, shared: &'a Shared, root: NodeId) -> Self {
        let mut all = Vec::new();
        see(&e.doc, root, 1., false, &mut all);
        Self { e, shared, root, area: e.bounds(root).unwrap_or_default(), all }
    }

    fn doc(&self) -> &'a Document {
        &self.e.doc
    }

    fn node(&self, id: NodeId) -> &'a Node {
        &self.e.doc.nodes[&id]
    }

    fn is_frame(&self) -> bool {
        matches!(self.node(self.root).kind, NodeKind::Frame(_))
    }

    fn is_phone(&self) -> bool {
        self.is_frame() && (320. ..=480.).contains(&self.area.w) && self.area.h >= 560.
    }

    fn look(&self, out: &mut Vec<Finding>) {
        self.contrast(out);
        self.cut_off(out);
        if self.is_phone() {
            self.touch_targets(out);
        }
        self.small_text(out);
        if self.is_frame() {
            self.off_screen(out);
            self.text_sizes(out);
            self.name(out);
        }
        self.lines(out);
        self.colors(out);
        self.tokens(out);
        self.copies(out);
        self.leftovers(out);
    }

    fn contrast(&self, out: &mut Vec<Finding>) {
        type Pair = (String, String, bool, bool);
        let mut found: BTreeMap<Pair, (Vec<NodeId>, f32)> = BTreeMap::new();
        for (i, s) in self.all.iter().enumerate() {
            let n = self.node(s.id);
            let NodeKind::Text(t) = &n.kind else { continue };
            // Very faint text is meant to be faint, such as what is switched off.
            if t.content.trim().is_empty() || s.alpha < 0.45 {
                continue;
            }
            let (Some((color, alpha)), Some(back)) = (solid(&t.style.fills), self.behind(i)) else { continue };
            let large = t.style.font_size >= 24. || (t.style.font_size >= 18.5 && t.style.font_weight >= 700);
            let ratio = contrast(&over(&color, alpha * s.alpha, &back), &back);
            if ratio < if large { 3. } else { 4.5 } - 0.005 {
                let bound = n.variables.bindings.contains_key("fills/0");
                let entry = found.entry((hex(&over(&color, alpha * s.alpha, &back)), hex(&back), large, bound)).or_insert((Vec::new(), ratio));
                entry.0.push(s.id);
            }
        }
        for ((text, back, large, bound), (ids, ratio)) in found {
            let needed = if large { 3. } else { 4.5 };
            let (Some(from), Some(on)) = (Color::from_hex(&text[1..]), Color::from_hex(&back[1..])) else { continue };
            let better = readable(&from, &on, needed);
            let what = if ids.len() == 1 { self.quoted(ids[0]) } else { format!("{} texts", ids.len()) };
            let variable = if bound { self.node(ids[0]).variables.bindings.get("fills/0").and_then(|v| self.doc().variables.get(v)) } else { None };
            let follows = variable
                .map(|v| {
                    format!(" {} the variable {}, so a better value there helps everywhere.", if ids.len() == 1 { "It follows" } else { "They follow" }, v.name)
                })
                .unwrap_or_default();
            let message = format!("{what}: {text} on {back} has a contrast of {:.1}. It needs {needed}.{follows}", (ratio * 10.).floor() / 10.);
            out.push(Finding { kind: Kind::Contrast, ids, message, fix: better.map(Fix::TextColor) });
        }
    }

    /// The colour under the middle of a text, `None` when it is a picture or a gradient.
    fn behind(&self, at: usize) -> Option<Color> {
        let b = self.all[at].bounds;
        let (x, y) = (b.x + b.w / 2., b.y + b.h / 2.);
        let mut layers: Vec<(Color, f32)> = Vec::new();
        for s in self.all[..at].iter().rev() {
            let r = s.bounds;
            if x < r.x || y < r.y || x > r.x + r.w || y > r.y + r.h {
                continue;
            }
            let n = self.node(s.id);
            if matches!(n.kind, NodeKind::Text(_)) {
                continue;
            }
            if n.effects.iter().any(|e| e.visible() && matches!(e, Effect::Glass(_) | Effect::BackgroundBlur { .. })) || n.is_mask {
                return None;
            }
            let shown: Vec<&Paint> = n.fills.iter().filter(|p| p.visible && p.opacity > 0.).collect();
            if shown.is_empty() {
                continue;
            }
            if !matches!(n.blend, BlendMode::PassThrough | BlendMode::Normal)
                || !matches!(n.kind, NodeKind::Frame(_) | NodeKind::Component(_) | NodeKind::Instance { .. } | NodeKind::Rectangle)
            {
                return None;
            }
            let (color, alpha) = solid(&n.fills)?;
            layers.push((color, alpha * s.alpha));
            if alpha * s.alpha > 0.995 {
                return Some(settle(&layers, &layers[layers.len() - 1].0));
            }
        }
        let page = self.doc().page_of(self.root).and_then(|p| self.doc().get(p));
        match page.map(|p| &p.kind) {
            Some(NodeKind::Page { background, .. }) => Some(settle(&layers, background)),
            _ => None,
        }
    }

    fn cut_off(&self, out: &mut Vec<Finding>) {
        for s in self.all.iter().filter(|s| !s.in_instance) {
            let n = self.node(s.id);
            let NodeKind::Text(t) = &n.kind else { continue };
            if t.content.trim().is_empty() {
                continue;
            }
            // Only a box of a fixed size can be too small. Measuring a very long text takes too long.
            let needs = (t.auto_resize == TextAutoResize::None && t.content.len() <= LONGEST_TEXT).then(|| measure(t, Some(n.size.x.max(1.))).y);
            if let Some(wanted) = needs.filter(|h| *h > n.size.y + t.style.font_size * 0.35) {
                let message = format!("{} needs a height of {} and has {}.", self.quoted(s.id), wanted.ceil(), show_number(n.size.y.round()));
                out.push(Finding { kind: Kind::CutOff, ids: vec![s.id], message, fix: Some(Fix::GrowText) });
                continue;
            }
            let hidden = self.clip_around(s.id);
            let Some(edge) = self.box_around(s.id, hidden).or(hidden) else { continue };
            let past = s.bounds.x + s.bounds.w - (edge.x + edge.w);
            if past > 1. && s.bounds.x < edge.x + edge.w && upright(n) {
                let room = edge.x + edge.w - s.bounds.x;
                let parent = n.parent.and_then(|p| self.e.bounds(p)).unwrap_or(edge);
                let room = room.min(parent.x + parent.w - s.bounds.x).max(t.style.font_size * 2.);
                let message = format!("{} runs {} past the edge.", self.quoted(s.id), past.ceil());
                out.push(Finding { kind: Kind::CutOff, ids: vec![s.id], message, fix: Some(Fix::WrapText(room.floor())) });
            } else if let Some((id, over)) = self.above_or_below(s) {
                let layout = self.node(id).kind.frame_props().is_some_and(|f| f.auto_layout.is_some());
                let message = format!("{} runs {} past the edge of {}.", self.quoted(s.id), over.ceil(), self.node(id).name);
                out.push(Finding { kind: Kind::CutOff, ids: vec![id], message, fix: layout.then_some(Fix::FitFrame) });
            }
        }
        self.too_long(out);
    }

    /// A screen whose content goes on below its edge without being able to scroll.
    fn too_long(&self, out: &mut Vec<Finding>) {
        let n = self.node(self.root);
        let scrolls = n.prototype.overflow != Overflow::None;
        if !self.is_frame() || scrolls || !n.kind.frame_props().is_some_and(|f| f.clips_content) {
            return;
        }
        let bottom = self.area.y + self.area.h;
        let low = |c: &&NodeId| self.e.bounds(**c).is_some_and(|b| b.y < bottom && b.y + b.h > bottom + 1.);
        let content = n.children.iter().filter(|c| self.doc().get(**c).is_some_and(|c| c.visible && !is_picture(c) && has_text(self.doc(), c.id)));
        let end = content.filter(low).filter_map(|c| self.e.bounds(*c)).map(|b| b.y + b.h).fold(bottom, f32::max);
        if end > bottom + 1. {
            let message = format!("{} is {} high, and what is in it goes on to {}.", n.name, show_number(self.area.h), (end - self.area.y).ceil());
            out.push(Finding { kind: Kind::CutOff, ids: vec![self.root], message, fix: Some(Fix::Scroll) });
        }
    }

    /// The frame around a text that people see as its box, such as a card or a button, when that lies within `hidden`.
    fn seen_box(&self, id: NodeId) -> Option<NodeId> {
        let mut at = self.node(id).parent.filter(|_| id != self.root);
        while let Some(p) = at.filter(|p| *p != self.root).and_then(|p| self.doc().get(p)) {
            let f = p.kind.frame_props()?;
            if p.prototype.overflow != Overflow::None {
                return None;
            }
            let seen = |list: &[Paint]| list.iter().any(|p| p.visible && p.opacity > 0.);
            if seen(&p.fills) || seen(&p.stroke.paints) || f.clips_content {
                return Some(p.id);
            }
            at = p.parent;
        }
        None
    }

    fn box_around(&self, id: NodeId, hidden: Option<Rect>) -> Option<Rect> {
        let b = self.e.bounds(self.seen_box(id).filter(|_| self.e.in_layout(id))?)?;
        hidden.is_none_or(|h| b.x + b.w <= h.x + h.w).then_some(b)
    }

    /// The box that a text leaves at the top or the bottom, and by how much. Text placed freely over an edge is meant.
    fn above_or_below(&self, s: &Seen) -> Option<(NodeId, f32)> {
        let n = self.node(s.id);
        if n.layout_child.absolute || !self.e.in_layout(s.id) || !upright(n) {
            return None;
        }
        let id = self.seen_box(s.id)?;
        let b = self.e.bounds(id)?;
        let over = (b.y - s.bounds.y).max(s.bounds.y + s.bounds.h - b.y - b.h);
        (over > 2. && s.bounds.y < b.y + b.h && b.y < s.bounds.y + s.bounds.h).then_some((id, over))
    }

    /// The nearest box around a layer that hides what sticks out.
    fn clip_around(&self, id: NodeId) -> Option<Rect> {
        let mut at = self.node(id).parent;
        while let Some(p) = at.and_then(|p| self.doc().get(p)) {
            if let Some(f) = p.kind.frame_props() {
                if p.prototype.overflow != Overflow::None {
                    return None;
                }
                if f.clips_content {
                    return self.e.bounds(p.id);
                }
            }
            at = p.parent.filter(|_| p.id != self.root);
        }
        None
    }

    fn touch_targets(&self, out: &mut Vec<Finding>) {
        let mut inside: HashSet<NodeId> = HashSet::new();
        for s in &self.all {
            let n = self.node(s.id);
            if n.parent.is_some_and(|p| inside.contains(&p)) {
                inside.insert(s.id);
                continue;
            }
            if s.id == self.root || !is_pressed(n) {
                continue;
            }
            inside.insert(s.id);
            let short = |v: f32| (v < FINGER - 0.5).then_some(FINGER);
            let (w, h) = (short(s.bounds.w), short(s.bounds.h));
            if s.in_instance || (w.is_none() && h.is_none()) || matches!(n.kind, NodeKind::Text(_)) {
                continue;
            }
            // A switch in a row that is high enough can be hit.
            let row = n.parent.and_then(|p| self.e.bounds(p)).is_some_and(|p| (FINGER - 0.5..=100.).contains(&p.h));
            let small = ["switch", "toggle", "checkbox"].iter().any(|w| n.name.to_lowercase().contains(w));
            if small && row {
                continue;
            }
            let message = format!("{} is {} × {}. A finger needs {FINGER} × {FINGER}.", n.name, s.bounds.w.round(), s.bounds.h.round());
            // A larger icon would only be a larger picture. It needs a frame around it.
            let room = n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some()) || !is_picture(n);
            out.push(Finding { kind: Kind::TouchTarget, ids: vec![s.id], message, fix: room.then_some(Fix::AtLeast { w, h }) });
        }
    }

    fn small_text(&self, out: &mut Vec<Finding>) {
        let tiny = |s: &&Seen| matches!(&self.node(s.id).kind, NodeKind::Text(t) if t.style.font_size < TINY - 0.01 && !t.content.trim().is_empty());
        let ids: Vec<NodeId> = self.all.iter().filter(|s| !s.in_instance).filter(tiny).map(|s| s.id).collect();
        let Some(first) = ids.first() else { return };
        let what = if ids.len() == 1 { self.quoted(*first) } else { format!("{} texts", ids.len()) };
        let message = format!("{what} in {}: smaller than {TINY} is hard to read.", self.node(self.root).name);
        out.push(Finding { kind: Kind::SmallText, ids, message, fix: Some(Fix::TextSize(TINY)) });
    }

    fn off_screen(&self, out: &mut Vec<Finding>) {
        let n = self.node(self.root);
        let still = n.prototype.overflow == Overflow::None && n.kind.frame_props().is_some_and(|f| f.clips_content);
        for id in n.children.iter().filter(|_| still) {
            let (Some(c), Some(b)) = (self.doc().get(*id), self.e.bounds(*id)) else { continue };
            let a = self.area;
            let gone = b.x + b.w <= a.x || b.y + b.h <= a.y || b.x >= a.x + a.w || b.y >= a.y + a.h;
            if !c.visible || !gone || self.shared.linked.contains(id) || b.w == 0. {
                continue;
            }
            let inside = |at: f32, len: f32, from: f32, room: f32| {
                if at + len <= from || at < from {
                    from - at
                } else if at + len > from + room {
                    (from + room - len).max(from) - at
                } else {
                    0.
                }
            };
            let fix = Fix::Move { dx: inside(b.x, b.w, a.x, a.w), dy: inside(b.y, b.h, a.y, a.h) };
            let message = format!("{} is outside of {}, so nobody sees it.", c.name, n.name);
            out.push(Finding { kind: Kind::OffScreen, ids: vec![*id], message, fix: (!self.e.in_layout(*id)).then_some(fix) });
        }
    }

    /// Layers that are almost, but not quite, in line with others or in the same rhythm.
    fn lines(&self, out: &mut Vec<Finding>) {
        for s in self.all.iter().filter(|s| !s.in_instance) {
            let n = self.node(s.id);
            let free =
                n.kind.frame_props().is_some_and(|f| f.auto_layout.is_none()) && !matches!(n.kind, NodeKind::ComponentSet(_) | NodeKind::Instance { .. });
            if !free {
                continue;
            }
            let kids: Vec<(NodeId, Rect)> = n
                .children
                .iter()
                .filter(|c| self.doc().get(**c).is_some_and(|c| c.visible && upright(c)))
                .filter_map(|c| Some((*c, self.e.bounds(*c)?)))
                .collect();
            if !(3..=200).contains(&kids.len()) {
                continue;
            }
            let mut moved = HashSet::new();
            for across in [true, false] {
                self.alignment(&kids, across, &mut moved, out);
                self.spacing(&kids, across, &mut moved, out);
            }
        }
    }

    fn alignment(&self, kids: &[(NodeId, Rect)], across: bool, moved: &mut HashSet<NodeId>, out: &mut Vec<Finding>) {
        let span = |r: &Rect| if across { (r.x, r.w) } else { (r.y, r.h) };
        let places = |r: &Rect| {
            let (at, len) = span(r);
            [at, at + len / 2., at + len]
        };
        for (id, r) in kids {
            let own = places(r);
            let others: Vec<[f32; 3]> = kids.iter().filter(|k| k.0 != *id).map(|k| places(&k.1)).collect();
            if others.iter().any(|o| (0..3).any(|i| (o[i] - own[i]).abs() < 0.1)) || moved.contains(id) {
                continue;
            }
            let hit = [0, 2, 1].into_iter().find_map(|i| {
                let near: Vec<f32> = others.iter().map(|o| o[i]).filter(|v| (v - own[i]).abs() <= NEAR).collect();
                let line = near.iter().copied().find(|v| near.iter().filter(|w| (*w - v).abs() < 0.1).count() >= 2)?;
                Some((i, line - own[i]))
            });
            let Some((i, off)) = hit else { continue };
            let side = match (across, i) {
                (true, 0) => "left edge",
                (true, 1) => "middle",
                (true, _) => "right edge",
                (false, 0) => "top",
                (false, 1) => "middle",
                (false, _) => "bottom",
            };
            moved.insert(*id);
            let message =
                format!("The {side} of {} is {} away from the line that others share.", self.node(*id).name, show_number((off.abs() * 10.).round() / 10.));
            let fix = if across { Fix::Move { dx: off, dy: 0. } } else { Fix::Move { dx: 0., dy: off } };
            out.push(Finding { kind: Kind::Alignment, ids: vec![*id], message, fix: Some(fix) });
        }
    }

    /// In a stack of layers with the same gap, one that is a little off.
    fn spacing(&self, kids: &[(NodeId, Rect)], across: bool, moved: &mut HashSet<NodeId>, out: &mut Vec<Finding>) {
        let span = |r: &Rect| if across { (r.x, r.w) } else { (r.y, r.h) };
        let side = |r: &Rect| if across { (r.y, r.h) } else { (r.x, r.w) };
        // Layers in one line: those that share their other edge.
        let mut lines: HashMap<i64, Vec<(NodeId, Rect)>> = HashMap::new();
        for k in kids {
            lines.entry((side(&k.1).0 * 2.).round() as i64).or_default().push(*k);
        }
        let mut lines: Vec<_> = lines.into_values().filter(|l| l.len() >= 4).collect();
        lines.sort_by_key(|l| l[0].0);
        for mut line in lines {
            line.sort_by(|a, b| span(&a.1).0.total_cmp(&span(&b.1).0));
            let gaps: Vec<f32> = line.windows(2).map(|w| span(&w[1].1).0 - span(&w[0].1).0 - span(&w[0].1).1).collect();
            if gaps.iter().any(|g| *g < 0.) {
                continue;
            }
            let usual = gaps.iter().copied().find(|g| gaps.iter().filter(|o| (*o - g).abs() < 0.1).count() * 2 >= gaps.len());
            let Some(usual) = usual else { continue };
            // A layer between two gaps that are off by the same amount moves alone.
            for i in 1..line.len() - 1 {
                let (before, after) = (gaps[i - 1] - usual, gaps[i] - usual);
                if before.abs() < 0.1 || before.abs() > NEAR || (before + after).abs() > 0.1 || !moved.insert(line[i].0) {
                    continue;
                }
                let fix = if across { Fix::Move { dx: -before, dy: 0. } } else { Fix::Move { dx: 0., dy: -before } };
                let message = format!(
                    "The gaps around {} are {} and {}. The others are {}.",
                    self.node(line[i].0).name,
                    show_number(gaps[i - 1]),
                    show_number(gaps[i]),
                    show_number(usual)
                );
                out.push(Finding { kind: Kind::Spacing, ids: vec![line[i].0], message, fix: Some(fix) });
            }
        }
    }

    fn colors(&self, out: &mut Vec<Finding>) {
        type Key = (&'static str, String, Option<String>, String);
        let mut found: BTreeMap<Key, Vec<NodeId>> = BTreeMap::new();
        for s in self.all.iter().filter(|s| !s.in_instance) {
            let n = self.node(s.id);
            let fills: &[Paint] = match &n.kind {
                NodeKind::Text(t) if t.runs.is_empty() => &t.style.fills,
                NodeKind::Text(_) => continue,
                NodeKind::Vector { .. } | NodeKind::BooleanOp(_) => &[],
                _ => &n.fills,
            };
            for (list, paints, slot) in [("fills", fills, "fill"), ("strokes", &n.stroke.paints[..], "stroke")] {
                let [Paint { kind: PaintKind::Solid(color), opacity, visible: true, .. }] = paints else { continue };
                let free = !n.variables.bindings.contains_key(&format!("{list}/0")) && !n.style_refs.keys().any(|k| k.contains(slot));
                if !free || *opacity < 1. || color.a < 1. {
                    continue;
                }
                let plain = [Color::WHITE, Color::BLACK].iter().any(|c| apart(c, color) < 0.5);
                let near = |d: f32| d <= 6. && !(plain && d < 0.5);
                let variable = |(id, name): &(String, String)| match self.doc().resolve_variable(s.id, id) {
                    Some(VariableValue::Color(c)) if c.a == 1. => Some((apart(&c, color), Some(id.clone()), name.clone(), id.clone())),
                    _ => None,
                };
                let styles = self.shared.styles.iter().filter(|_| list == "fills").map(|(key, name, c)| (apart(c, color), None, name.clone(), key.clone()));
                let all = self.shared.colors.iter().filter_map(variable).chain(styles).filter(|v| near(v.0));
                if let Some((_, variable, name, key)) = all.min_by(|a, b| a.0.total_cmp(&b.0)) {
                    let key = if variable.is_some() { name } else { format!("{name}\n{key}") };
                    found.entry((list, hex(color), variable, key)).or_default().push(s.id);
                }
            }
        }
        for ((list, color, variable, name), ids) in found {
            let (name, key) = name.split_once('\n').map_or((name.as_str(), ""), |(n, k)| (n, k));
            let kind = if variable.is_some() { "variable" } else { "style" };
            let what = if ids.len() == 1 { self.node(ids[0]).name.clone() } else { format!("{} layers", ids.len()) };
            let verb = if ids.len() == 1 { "has" } else { "have" };
            let message = format!("{what} {verb} the color {color}, which is the {kind} {name} or almost.");
            let fix = match variable {
                Some(variable) => Fix::Follow { list, variable, name: name.into() },
                None => Fix::Style { key: key.into(), name: name.into() },
            };
            out.push(Finding { kind: Kind::Color, ids, message, fix: Some(fix) });
        }
    }

    fn text_sizes(&self, out: &mut Vec<Finding>) {
        let mut sizes: BTreeMap<i64, Vec<NodeId>> = BTreeMap::new();
        for s in &self.all {
            if let NodeKind::Text(t) = &self.node(s.id).kind {
                sizes.entry((t.style.font_size * 100.).round() as i64).or_default().push(s.id);
            }
        }
        // A long page with many sections needs a few more.
        if sizes.len() <= if self.is_phone() || self.area.h < 1600. { MOST_SIZES } else { MOST_SIZES + 2 } {
            return;
        }
        let list: Vec<(f32, usize)> = sizes.iter().map(|(k, v)| (*k as f32 / 100., v.len())).collect();
        // The sizes that are used most stay. The others go to one of those that is at most a tenth away.
        let mut order = list.clone();
        order.sort_by(|a, b| (b.1, b.0).partial_cmp(&(a.1, a.0)).unwrap_or(std::cmp::Ordering::Equal));
        let mut kept: Vec<f32> = Vec::new();
        let mut merge: Vec<(f32, f32)> = Vec::new();
        for (size, _) in order {
            let near = kept.iter().copied().filter(|k| (k - size).abs() <= (size * 0.1).max(1.));
            match near.min_by(|a, b| (a - size).abs().total_cmp(&(b - size).abs())) {
                Some(to) => merge.push((size, to)),
                None => kept.push(size),
            }
        }
        let all = list.iter().map(|(s, _)| show_number(*s)).collect::<Vec<_>>().join(", ");
        let changed = |size: &i64| merge.iter().any(|m| same(m.0, *size as f32 / 100.));
        let own = |id: &NodeId| !self.all.iter().any(|s| s.id == *id && s.in_instance);
        let mut ids: Vec<NodeId> = sizes.iter().filter(|(s, _)| changed(s)).flat_map(|(_, v)| v.iter().copied()).filter(own).collect();
        let fix = (!ids.is_empty()).then_some(Fix::MergeSizes(merge));
        if ids.is_empty() {
            ids = vec![self.root];
        }
        let message = format!("{} has {} text sizes: {all}. Five or six are enough.", self.node(self.root).name, list.len());
        out.push(Finding { kind: Kind::TextSizes, ids, message, fix });
    }

    fn copies(&self, out: &mut Vec<Finding>) {
        for s in self.all.iter().filter(|s| !s.in_instance) {
            let n = self.node(s.id);
            if !matches!(n.kind, NodeKind::Frame(_)) || n.children.is_empty() {
                continue;
            }
            let mut mains = self.shared.components.iter().filter(|c| c.0 == n.name).peekable();
            if mains.peek().is_none() {
                continue;
            }
            let own = outline(self.doc(), s.id);
            if let Some((name, main, _)) = mains.find(|c| c.2 == own) {
                let message = format!("{name} is a copy that does not follow the component {name}.");
                out.push(Finding { kind: Kind::Copy, ids: vec![s.id], message, fix: Some(Fix::Link(*main)) });
            }
        }
    }

    fn leftovers(&self, out: &mut Vec<Finding>) {
        let doc = self.doc();
        for s in self.all.iter().filter(|s| !s.in_instance) {
            let n = self.node(s.id);
            let blank =
                n.fills.is_empty() && n.stroke.paints.is_empty() && n.effects.is_empty() && n.prototype.is_empty() && !self.shared.linked.contains(&s.id);
            let why = match &n.kind {
                NodeKind::Text(t) if t.content.trim().is_empty() && !n.component.bindings.contains_key(&OverrideField::Characters) => "has no words",
                NodeKind::Frame(f) if n.children.is_empty() && blank && f.grids.is_empty() && !self.e.in_layout(s.id) => "is empty and draws nothing",
                NodeKind::Group if n.children.is_empty() => "is empty",
                _ => continue,
            };
            out.push(Finding { kind: Kind::Empty, ids: vec![s.id], message: format!("{} {why}.", n.name), fix: Some(Fix::Delete) });
        }
        let mut hidden = Vec::new();
        doc.walk(self.root, |n, _| {
            let used = n.variables.bindings.contains_key("visible")
                || n.component.bindings.contains_key(&OverrideField::Visible)
                || self.shared.linked.contains(&n.id);
            let parent = n.parent.filter(|_| n.id != self.root).and_then(|p| doc.get(p));
            let around = |mut p: Option<&'a Node>| {
                while let Some(n) = p {
                    if !n.visible || matches!(n.kind, NodeKind::Instance { .. } | NodeKind::Component(_)) {
                        return true;
                    }
                    p = n.parent.and_then(|p| doc.get(p));
                }
                false
            };
            if !n.visible && !used && !around(parent) && !crate::ops::original::is_original(n) {
                hidden.push(n.id);
            }
        });
        if let Some(first) = hidden.first() {
            let name = &self.node(self.root).name;
            let message = match hidden.len() {
                1 => format!("{} in {name} is hidden.", self.node(*first).name),
                n => format!("{n} layers in {name} are hidden."),
            };
            out.push(Finding { kind: Kind::Hidden, ids: hidden, message, fix: Some(Fix::Delete) });
        }
    }

    /// Screens that nobody named are hard to find and to link.
    fn name(&self, out: &mut Vec<Finding>) {
        let n = self.node(self.root);
        let on_page = n.parent.and_then(|p| self.doc().get(p)).is_some_and(|p| matches!(p.kind, NodeKind::Page { .. }));
        let plain = n.name.strip_prefix("Frame").is_some_and(|r| r.trim().bytes().all(|b| b.is_ascii_digit()));
        if !on_page || !plain || n.children.is_empty() {
            return;
        }
        let mut title: Option<(f32, String)> = None;
        for s in &self.all {
            if let NodeKind::Text(t) = &self.node(s.id).kind
                && let Some(line) = t.content.lines().map(str::trim).find(|l| l.len() > 1)
                && title.as_ref().is_none_or(|b| t.style.font_size > b.0)
            {
                title = Some((t.style.font_size, line.chars().take(32).collect::<String>().trim().into()));
            }
        }
        let message = format!("{} has no name of its own.", n.name);
        out.push(Finding { kind: Kind::Name, ids: vec![self.root], message, fix: title.map(|t| Fix::Rename(t.1)) });
    }

    /// A text in quotes, short.
    fn quoted(&self, id: NodeId) -> String {
        let n = self.node(id);
        let NodeKind::Text(t) = &n.kind else { return n.name.clone() };
        let line = t.content.trim().lines().next().unwrap_or_default();
        let short: String = line.chars().take(28).collect();
        if short.len() < line.len() { format!("\"{}...\"", short.trim_end()) } else { format!("\"{short}\"") }
    }
}

/// Paints one over the other, from the last to the first.
fn settle(layers: &[(Color, f32)], ground: &Color) -> Color {
    layers.iter().rev().fold(*ground, |below, (c, alpha)| over(c, *alpha, &below))
}

fn see(doc: &Document, id: NodeId, alpha: f32, in_instance: bool, out: &mut Vec<Seen>) {
    let Some(n) = doc.get(id).filter(|n| n.visible) else { return };
    let Some(bounds) = node_bounds(doc, id) else { return };
    let alpha = alpha * n.opacity;
    out.push(Seen { id, bounds, alpha, in_instance });
    let inside = in_instance || matches!(n.kind, NodeKind::Instance { .. });
    n.children.iter().for_each(|c| see(doc, *c, alpha, inside, out));
}

fn upright(n: &Node) -> bool {
    n.transform.b.abs() < 1e-3 && n.transform.c.abs() < 1e-3
}

fn is_picture(n: &Node) -> bool {
    n.children.is_empty() && !matches!(n.kind, NodeKind::Text(_))
}

fn has_text(doc: &Document, id: NodeId) -> bool {
    let mut found = false;
    doc.walk(id, |n, _| found |= matches!(n.kind, NodeKind::Text(_)));
    found
}

/// Whether people press this layer: it has a click, or its name says so.
fn is_pressed(n: &Node) -> bool {
    let name = n.name.to_lowercase();
    let word = |w: &str| name.split(|c: char| !c.is_alphanumeric()).any(|p| p == w);
    let named = ["button", "btn", "checkbox", "switch", "toggle"].iter().any(|w| word(w));
    let holds = matches!(n.kind, NodeKind::Frame(_) | NodeKind::Instance { .. } | NodeKind::Rectangle | NodeKind::Ellipse(_));
    n.prototype.reactions.iter().any(|r| r.trigger == Trigger::OnClick) || (named && holds)
}
