use super::camera::Lens;
use super::hit::is_frame;
use super::index::Index;
use super::live::{Live, Lives};
use super::pen::{LINE, Look, Pen};
use super::pictures::{Picture, Pictures};
use super::words::{self, PAD, Part, Slot, Words};
use crate::fonts::{MEDIUM, REGULAR};
use crate::theme::{Theme, Tinted, theme};
use core_model::Id;
use core_model::canvas::mind::{RULE, branch};
use core_model::canvas::{Board, Edge, End, Kind, Node, ShapeKind, TreeDirection, route, svg};
use core_model::projects::Tint;
use eframe::egui;
use egui::{Color32, Pos2, Stroke, pos2, vec2};
use geometry::Rect;
use std::collections::{HashMap, HashSet};

/// Text smaller than this many points is painted as bars.
const READABLE: f64 = 4.6;

/// Objects as they look while something is being dragged. Nothing here is on
/// the board yet.
#[derive(Default)]
pub struct Overlay {
    pub nodes: HashMap<Id, Node>,
    pub edges: HashMap<Id, Edge>,
    /// Connectors on the board that touch something in `nodes`.
    pub touching: HashSet<Id>,
    /// About to be erased.
    pub gone: HashSet<Id>,
}

impl Overlay {
    /// Finds the connectors that have to follow the objects in here.
    pub fn attach(&mut self, board: &Board) {
        let touches = |end: &core_model::canvas::End| end.node().is_some_and(|id| self.nodes.contains_key(id));
        self.touching = board.edges().filter(|e| touches(&e.from) || touches(&e.to)).map(|e| e.id.clone()).collect();
    }

    pub fn node<'a>(&'a self, board: &'a Board, id: &Id) -> Option<&'a Node> {
        self.nodes.get(id).or_else(|| board.node(id))
    }

    pub fn edge<'a>(&'a self, board: &'a Board, id: &Id) -> Option<&'a Edge> {
        self.edges.get(id).or_else(|| board.edge(id))
    }
}

/// The objects in `view`, from back to front, as they look now.
pub fn in_view<'a>(board: &'a Board, index: &Index, overlay: &'a Overlay, view: Rect) -> Vec<&'a Node> {
    let mut scratch = Vec::new();
    let mut found = board.in_view(view, &mut scratch);
    found.retain(|n| !index.hidden.contains(&n.id) && !overlay.nodes.contains_key(&n.id));
    let moved = overlay.nodes.values().filter(|n| !index.hidden.contains(&n.id) && n.rect().touches(view));
    let before = found.len();
    found.extend(moved);
    if found.len() > before {
        found.sort_by(|a, b| a.z.total_cmp(&b.z).then_with(|| a.id.cmp(&b.id)));
    }
    found
}

/// How a connector stands out from the others.
#[derive(Clone, Copy, Debug)]
pub struct Lit {
    pub color: Color32,
    /// 1.0 is all of the color.
    pub strength: f32,
    pub wider: f32,
}

/// What agents did a moment ago.
#[derive(Default)]
pub struct News {
    /// When each step was seen first. Steps from before have no time.
    seen: HashMap<Id, Option<f64>>,
    now: f64,
    still: bool,
    /// The last thing each agent touched.
    last: HashMap<String, Id>,
}

impl News {
    const HOLD: f64 = 1.0;
    const FADE: f64 = 4.0;

    /// Hears of the steps that left a mark. `first` is the first look at this
    /// canvas. Says how long it stays as it is, when it does not stay for good.
    pub fn hear(&mut self, board: &Board, marked: &[Id], now: f64, still: bool, first: bool) -> Option<f64> {
        (self.now, self.still) = (now, still);
        self.last.clear();
        let mut newest: HashMap<&str, (u64, &Id)> = HashMap::new();
        let mut wait: Option<f64> = None;
        for node in marked.iter().filter_map(|id| board.node(id)) {
            let Some(mark) = &node.mark else { continue };
            let seen = *self.seen.entry(mark.tx.clone()).or_insert((!first).then_some(now));
            let Some(seen) = seen.filter(|seen| now < seen + Self::HOLD + Self::FADE) else { continue };
            let left = if still { seen + Self::HOLD + Self::FADE - now } else { (seen + Self::HOLD - now).max(0.0) };
            wait = Some(wait.map_or(left, |w| w.min(left)));
            let last = newest.entry(&mark.agent).or_insert((node.rev, &node.id));
            if node.rev >= last.0 {
                *last = (node.rev, &node.id);
            }
        }
        self.last = newest.into_iter().map(|(agent, (_, id))| (agent.to_string(), id.clone())).collect();
        wait
    }

    /// 1.0 for what was just done, and 0.0 for what is a while ago.
    fn light(&self, step: &Id) -> f32 {
        let Some(Some(seen)) = self.seen.get(step) else { return 0.0 };
        let gone = self.now - seen - Self::HOLD;
        let left = (1.0 - gone.max(0.0) / Self::FADE).max(0.0) as f32;
        if self.still && left > 0.0 { 1.0 } else { left }
    }

    fn names(&self, agent: &str, id: &Id) -> bool {
        self.last.get(agent) == Some(id)
    }
}

pub struct Scene<'a> {
    pub board: &'a Board,
    pub index: &'a Index,
    pub overlay: &'a Overlay,
    pub lens: &'a Lens,
    pub lives: &'a Lives,
    pub words: &'a mut Words,
    pub pictures: &'a mut Pictures,
    /// The zoom that texts are laid out for. It lags behind while zooming.
    pub text_zoom: f64,
    /// The text that is being typed, which the editor draws itself.
    pub open: Option<(Id, Part)>,
    /// The chosen connectors.
    pub chosen: HashSet<&'a Id>,
    /// Connectors that stand out, with the color of the light along them.
    pub lit: HashMap<Id, Lit>,
    pub news: &'a News,
    pub theme: Palette,
}

/// The dots of the ground. They go out while the view gets far away.
pub fn dots(pen: &mut Pen<'_>, camera: super::camera::Camera) {
    const STEP: f64 = 20.0;
    /// Closer than this they would be a grey ground, so half of them go.
    const CLOSE: f64 = 14.0;
    let shown = ((camera.zoom - 0.25) / 0.25).clamp(0.0, 1.0) as f32;
    if shown <= 0.0 {
        return;
    }
    let t = theme();
    let mut step = STEP;
    while step * camera.zoom < CLOSE {
        step *= 2.0;
    }
    // The finer half of the dots fades in before the step changes.
    let fade = (((step * camera.zoom) - CLOSE) / 4.0).clamp(0.0, 1.0) as f32;
    let view = pen.lens.visible();
    let pixels = pen.painter.ctx().pixels_per_point();
    let snap = |v: f32| (v * pixels).round() / pixels;
    let size = snap((camera.zoom.sqrt() as f32 * 1.5).clamp(1.0, 2.5)).max(1.0 / pixels);
    let (strong, faint) = (t.dots.gamma_multiply(shown), t.dots.gamma_multiply(shown * fade));
    let (first_x, first_y) = ((view.x0 / step).floor() as i64, (view.y0 / step).floor() as i64);
    let across = ((view.width() / step).ceil() as i64 + 2).min(400);
    let down = ((view.height() / step).ceil() as i64 + 2).min(400);
    for i in first_y..first_y + down {
        for j in first_x..first_x + across {
            let coarse = i % 2 == 0 && j % 2 == 0;
            let at = pen.lens.at(j as f64 * step, i as f64 * step) - vec2(size, size) / 2.0;
            let rect = egui::Rect::from_min_size(pos2(snap(at.x), snap(at.y)), vec2(size, size));
            pen.plain(rect, if coarse { strong } else { faint });
        }
    }
    pen.finish();
}

/// Where the fold button of a topic is.
pub fn fold_spot(node: &Node, direction: TreeDirection, level: usize) -> (f64, f64) {
    let (x, middle) = node.center();
    let left = matches!(node.kind, Kind::Topic { left: true, .. });
    let y = if level > 1 { node.y + node.h - RULE } else { middle };
    match direction {
        TreeDirection::Down => (x, node.y + node.h + 14.0),
        TreeDirection::Both if left => (node.x - 14.0, y),
        TreeDirection::Both | TreeDirection::Right => (node.x + node.w + 14.0, y),
    }
}

/// The chip with the name of a frame, and how far it is over the frame.
pub const CHIP: f64 = 22.0;
pub const CHIP_UP: f64 = 8.0;

/// A task on one line.
const FLAT: f64 = 64.0;

/// Where the checkbox of a task is.
pub fn check_spot(node: &Node) -> (f64, f64) {
    (node.x + PAD.0 + 8.0, node.y + node.h / 2.0)
}

/// The corners of an object. `level` is the place of a topic in its map.
pub fn corner(node: &Node, level: usize) -> f64 {
    let most = node.w.min(node.h) / 2.0;
    match (&node.kind, level) {
        (Kind::Topic { .. }, 0) => most.min(32.0),
        (Kind::Topic { .. }, 1) => most.min(20.0),
        (Kind::Topic { .. }, _) => most.min(6.0),
        _ => route::corner(node),
    }
}

/// How wide the line to a topic at `level` is where it starts and where it ends.
fn branch_widths(level: usize) -> [f64; 2] {
    match level {
        0 | 1 => [6.0, 3.0],
        2 => [3.0, 2.0],
        _ => [2.0, 2.0],
    }
}

/// The theme together with all tints, which take a while to work out.
#[derive(Clone, Copy)]
pub struct Palette {
    theme: Theme,
    tints: [Tinted; Tint::ALL.len()],
}

impl Palette {
    pub fn now() -> Self {
        let theme = theme();
        Self { theme, tints: Tint::ALL.map(|tint| theme.tint(tint)) }
    }

    fn tint(&self, tint: Tint) -> Tinted {
        let at = Tint::ALL.iter().position(|t| *t == tint).unwrap_or(0);
        self.tints[at]
    }
}

impl std::ops::Deref for Palette {
    type Target = Theme;

    fn deref(&self) -> &Theme {
        &self.theme
    }
}

fn blend(a: Color32, b: Color32, part: f32) -> Color32 {
    let mix = |x: u8, y: u8| (f32::from(x) * (1.0 - part) + f32::from(y) * part).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// The line around an object with this tint.
fn edge_of(t: &Palette, tint: Tint) -> Color32 {
    if tint == Tint::Neutral { t.line_strong } else { blend(t.board, t.tint(tint).solid, 0.45) }
}

fn fill_of(t: &Palette, tint: Tint) -> Color32 {
    if tint == Tint::Neutral { t.card } else { t.tint(tint).wash }
}

/// What cards lie on.
fn paper_of(t: &Palette, tint: Tint) -> Color32 {
    if tint == Tint::Neutral { t.menu } else { t.tint(tint).wash }
}

fn ink_of(t: &Palette, tint: Tint) -> Color32 {
    if tint == Tint::Neutral { t.soft } else { t.tint(tint).solid }
}

pub fn wire_color(t: &Palette, tint: Tint) -> Color32 {
    if tint == Tint::Neutral { t.box_line } else { t.tint(tint).solid }
}

/// The part of the canvas that a frame covers, with the chip of its name.
pub fn whole(node: &Node) -> Rect {
    let rect = node.rect();
    if is_frame(node) { Rect { y0: rect.y0 - CHIP_UP - CHIP, ..rect } } else { rect }
}

impl Scene<'_> {
    fn line_width(&self, width: f64) -> f32 {
        self.lens.size(width).clamp(1.0, 24.0)
    }

    /// Everything below the objects: groups, branches and connectors.
    pub fn back(&mut self, pen: &mut Pen<'_>, view: Rect, nodes: &[&Node]) {
        let index = self.index;
        let groups = index.groups.iter().filter_map(|id| self.overlay.node(self.board, id));
        let groups: Vec<&Node> = groups.filter(|n| whole(n).touches(view)).collect();
        for group in &groups {
            self.group(pen, group);
        }
        for node in nodes.iter().filter(|n| matches!(n.kind, Kind::Text { .. })) {
            self.clearing(pen, node);
        }
        let moved = |id: &Id| self.overlay.nodes.contains_key(id);
        let still = self.overlay.nodes.is_empty();
        for line in self.index.branches_in(view) {
            if still || !(moved(&line.child) || moved(&line.parent)) {
                self.branch(pen, &line.child, line.level, &line.path);
            }
        }
        if !still {
            for line in self.index.branches.iter().filter(|b| moved(&b.child) || moved(&b.parent)) {
                let ends = (self.overlay.node(self.board, &line.parent), self.overlay.node(self.board, &line.child));
                let (Some(parent), Some(child)) = ends else { continue };
                let path = branch(parent.rect(), child.rect(), line.level, self.index.direction(&line.child));
                self.branch(pen, &line.child, line.level, &path);
            }
        }
        let live = |id: &Id| self.overlay.edges.contains_key(id) || self.overlay.touching.contains(id);
        for wire in self.index.wires_in(view).filter(|w| !live(&w.edge)) {
            if let Some(edge) = self.board.edge(&wire.edge) {
                self.connector(pen, edge, &wire.path);
            }
        }
        let known = self.overlay.touching.iter().filter(|id| !self.overlay.edges.contains_key(*id));
        let known = known.filter_map(|id| self.board.edge(id));
        let changed: Vec<&Edge> = known.chain(self.overlay.edges.values()).collect();
        for edge in changed {
            if let Some(path) = self.path_of(edge) {
                self.connector(pen, edge, &path);
            }
        }
        for group in groups.into_iter().filter(|n| is_frame(n)) {
            self.name(pen, group);
        }
    }

    /// The way of a connector between its ends as they are shown now.
    pub fn path_of(&self, edge: &Edge) -> Option<route::Path> {
        self.index.line(edge, |id| self.overlay.node(self.board, id))
    }

    pub fn front(&mut self, pen: &mut Pen<'_>, nodes: &[&Node]) {
        for node in nodes.iter().filter(|n| !n.is_group()) {
            self.node(pen, node);
        }
    }

    fn fade(&self, id: &Id) -> f32 {
        if self.overlay.gone.contains(id) { 0.25 } else { 1.0 }
    }

    fn is_open(&self, id: &Id, part: Part) -> bool {
        self.open.as_ref().is_some_and(|(open, at)| open == id && *at == part)
    }

    /// Paints the texts of an object, or bars where they are too small to read.
    fn texts(&mut self, pen: &mut Pen<'_>, node: &Node, salt: u64, texts: &[(&str, Part, Slot)]) {
        let corner = self.lens.at(node.x, node.y);
        let largest = texts.iter().map(|(.., slot)| slot.style.font).fold(0.0, f64::max);
        if largest * self.lens.zoom < READABLE {
            for (text, _, slot) in texts {
                pen.bars(corner, slot, text, slot.style.color.gamma_multiply(0.38));
            }
            return;
        }
        let ctx = pen.painter.ctx().clone();
        let open = texts.iter().position(|(_, part, _)| self.is_open(&node.id, *part));
        let key = egui::util::hash((
            node.rev,
            node.w.to_bits(),
            node.h.to_bits(),
            self.text_zoom.to_bits(),
            (self.theme.dark, open, salt),
        ));
        let zoom = self.text_zoom;
        let blocks = self.words.get(&node.id, key, || {
            let shown: Vec<(&str, Slot)> =
                texts.iter().enumerate().filter(|(i, _)| Some(*i) != open).map(|(_, (t, _, s))| (*t, *s)).collect();
            words::blocks(&ctx, &shown, zoom)
        });
        pen.words(corner, blocks, zoom);
    }

    /// The line around what an agent changed. It is strong at first, with the
    /// name of the agent on the last thing it touched.
    fn mark(&mut self, pen: &mut Pen<'_>, node: &Node, rect: egui::Rect) {
        let Some(mark) = &node.mark else { return };
        let t = self.theme;
        let light = self.news.light(&mark.tx);
        let radius = (corner(node, self.index.level(&node.id)) * self.lens.zoom + 1.0).min(120.0) as u8;
        let stroke = Stroke::new(1.25 + 0.75 * light, t.agent.gamma_multiply(0.6 + 0.4 * light));
        pen.add(egui::epaint::RectShape::stroke(rect.expand(1.0), radius, stroke, egui::StrokeKind::Middle));
        if light > 0.0 && self.news.names(&mark.agent, &node.id) {
            let name: String = mark.agent.chars().take(32).collect();
            let galley = pen.painter.layout_no_wrap(name, MEDIUM.at(12.0), t.canvas);
            let up = if is_frame(node) { self.lens.size(CHIP + CHIP_UP) } else { 0.0 };
            let size = vec2(galley.size().x + 14.0, 20.0);
            let chip = egui::Rect::from_min_size(rect.min - vec2(0.0, up + size.y + 5.0), size);
            pen.add(egui::epaint::RectShape::filled(chip, 5, t.agent.gamma_multiply(light)));
            pen.add(
                egui::epaint::TextShape::new(chip.center() - galley.size() / 2.0, galley, t.canvas)
                    .with_opacity_factor(light),
            );
        }
    }

    /// The ground under a text, so that no dots run through its letters.
    fn clearing(&self, pen: &mut Pen<'_>, node: &Node) {
        let rect = self.lens.rect(node.rect().grow(4.0));
        if rect.height() > 8.0 {
            let (x, y) = node.center();
            pen.plain(rect, self.ground(x, y));
        }
    }

    /// The color behind the connectors at this place.
    fn ground(&self, x: f64, y: f64) -> Color32 {
        let groups = self.index.groups.iter().rev().filter_map(|id| self.overlay.node(self.board, id));
        let around = groups.into_iter().find(|g| g.rect().has_point(x, y));
        around.map_or(self.theme.board, |group| self.theme.tint(group.tint).wash)
    }

    fn group(&mut self, pen: &mut Pen<'_>, node: &Node) {
        let t = self.theme;
        let rect = self.lens.rect(node.rect());
        let (fade, look) = (self.fade(&node.id), t.tint(node.tint));
        let line = Stroke::new(1.0, edge_of(&t, node.tint).gamma_multiply(fade));
        pen.boxed(rect, route::corner(node), look.wash.gamma_multiply(fade), line);
        self.mark(pen, node, rect);
    }

    /// The name that stands over a frame.
    fn name(&mut self, pen: &mut Pen<'_>, node: &Node) {
        let Kind::Group { title } = &node.kind else { return };
        let (fade, look) = (self.fade(&node.id), self.theme.tint(node.tint));
        let ctx = pen.painter.ctx().clone();
        if let [Some(slot), _] = self.words.slots(&ctx, node, 0) {
            let chip = Rect::new(node.x, node.y - CHIP_UP - CHIP, node.x + slot.width + 2.0 * slot.x, node.y - CHIP_UP);
            pen.boxed(self.lens.rect(chip), 5.0, look.paper.gamma_multiply(fade), Stroke::NONE);
            self.texts(pen, node, 0, &[(title, Part::Title, slot)]);
        }
    }

    fn branch(&self, pen: &mut Pen<'_>, child: &Id, level: usize, path: &route::Path) {
        let t = &self.theme;
        let tint = self.overlay.node(self.board, child).map_or(Tint::Neutral, |n| n.tint);
        let widths = branch_widths(level).map(|w| self.line_width(w));
        pen.taper(path, widths, t.tint(tint).solid.gamma_multiply(self.fade(child)));
    }

    /// The paper of a card.
    fn paper(&self, pen: &mut Pen<'_>, node: &Node, rect: egui::Rect, tint: Tint) {
        let (t, fade) = (&self.theme, self.fade(&node.id));
        let line = Stroke::new(1.0, edge_of(t, tint).gamma_multiply(fade));
        pen.boxed(rect, route::corner(node), paper_of(t, tint).gamma_multiply(fade), line);
    }

    /// A sticky note on a frame of its own color would not be seen without this.
    fn sticky_edge(&self, node: &Node) -> Stroke {
        let frame = node.group.as_ref().and_then(|id| self.overlay.node(self.board, id));
        if frame.is_none_or(|f| f.tint != node.tint) {
            return Stroke::NONE;
        }
        let look = self.theme.tint(node.tint);
        Stroke::new(1.0, blend(look.paper, look.solid, 0.35))
    }

    fn connector(&mut self, pen: &mut Pen<'_>, edge: &Edge, path: &route::Path) {
        let t = self.theme;
        let fade = self.fade(&edge.id);
        let chosen = self.chosen.contains(&edge.id);
        let color = match edge.mark {
            _ if chosen => t.accent,
            Some(_) => t.agent,
            None => wire_color(&t, edge.tint),
        };
        let mut color = color.gamma_multiply(fade);
        let gap = |end: &End| if end.node().is_some() { 2.0 } else { 0.0 };
        let mut width = self.line_width(LINE) + if chosen { 0.75 } else { 0.0 };
        if let Some(lit) = self.lit.get(&edge.id) {
            color = blend(color, lit.color, lit.strength);
            width = width.max(self.line_width(LINE) + lit.wider * lit.strength);
        }
        pen.line(
            path,
            &Look {
                color,
                width,
                dashed: edge.dashed,
                start: edge.start,
                end: edge.end,
                gaps: [gap(&edge.from), gap(&edge.to)],
            },
        );
        if edge.label.trim().is_empty() || self.is_open(&edge.id, Part::Label) {
            return;
        }
        let (x, y) = path.midpoint();
        if svg::LABEL_FONT * self.lens.zoom < READABLE {
            let at = self.lens.at(x, y);
            let wide = self.lens.size((edge.label.chars().count() as f64 * 7.0).min(svg::LABEL_WIDTH));
            return pen.plain(egui::Rect::from_center_size(at, vec2(wide, self.lens.size(7.0))), color);
        }
        let ctx = pen.painter.ctx().clone();
        let ground = self.ground(x, y);
        let key = egui::util::hash((edge.rev, self.text_zoom.to_bits(), t.dark, "label"));
        let zoom = self.text_zoom;
        let blocks = self.words.get(&edge.id, key, || {
            let style = label_style(&t, edge.tint);
            vec![words::lay(&ctx, edge.label.trim(), &style, svg::LABEL_WIDTH, 4, zoom)]
        });
        let Some(size) = blocks.first().map(|b| b.galley.size()) else { return };
        let scale = (self.lens.zoom / zoom) as f32;
        let middle = self.lens.at(x, y);
        let size = size * scale;
        let pad = vec2(self.lens.size(6.0), self.lens.size(2.0));
        let back = egui::Rect::from_center_size(middle, size + pad * 2.0);
        pen.add(egui::epaint::RectShape::filled(back, self.lens.size(6.0) as u8, ground));
        pen.words(middle - vec2(0.0, size.y / 2.0), blocks, zoom);
    }

    fn node(&mut self, pen: &mut Pen<'_>, node: &Node) {
        let t = self.theme;
        let rect = self.lens.rect(node.rect());
        let fade = self.fade(&node.id);
        let ctx = pen.painter.ctx().clone();
        let level = self.index.level(&node.id);
        let radius = corner(node, level);
        let slots = self.words.slots(&ctx, node, level);
        match &node.kind {
            Kind::Card { title, text } => {
                self.paper(pen, node, rect, node.tint);
                if rect.height() < 7.0 {
                    return;
                }
                let [Some(head), Some(mut body)] = slots else { return };
                if title.trim().is_empty() && self.is_open(&node.id, Part::Title) {
                    // Room for the title that is being typed.
                    body.y += head.style.line + words::UNDER;
                }
                self.texts(pen, node, 0, &[(title, Part::Title, head), (text, Part::Text, body)]);
            }
            Kind::Sticky { text } => {
                pen.boxed(rect, radius, t.tint(node.tint).paper.gamma_multiply(fade), self.sticky_edge(node));
                if let Some(slot) = slots[1].filter(|_| rect.height() > 7.0) {
                    self.texts(pen, node, 0, &[(text, Part::Text, slot)]);
                }
            }
            Kind::Text { text, .. } => {
                if let Some(slot) = slots[1].filter(|_| rect.height() > 2.0) {
                    self.texts(pen, node, 0, &[(text, Part::Text, slot)]);
                }
            }
            Kind::Shape { shape, text, filled } => {
                self.shape(pen, node, *shape, *filled, rect);
                if let Some(slot) = slots[1].filter(|_| !text.is_empty() && rect.height() > 7.0) {
                    self.texts(pen, node, 0, &[(text, Part::Text, slot)]);
                }
            }
            Kind::Image { file, alt } => self.image(pen, node, file, alt, rect),
            Kind::Link { url, title } => self.link(pen, node, url, title, rect),
            Kind::Item { target, title } => self.item(pen, node, target, title, rect),
            Kind::Topic { text, .. } => {
                let tint = t.tint(node.tint);
                match level {
                    0 => {
                        let fill = if node.tint == Tint::Neutral { t.text } else { tint.solid };
                        pen.boxed(rect, radius, fill.gamma_multiply(fade), Stroke::NONE);
                    }
                    1 => pen.boxed(rect, radius, tint.paper.gamma_multiply(fade), Stroke::NONE),
                    _ => self.rule(pen, node, tint.solid.gamma_multiply(fade)),
                }
                if let Some(slot) = slots[1].filter(|_| rect.height() > 5.0) {
                    self.texts(pen, node, level as u64, &[(text, Part::Text, slot)]);
                }
                self.folded(pen, node);
            }
            Kind::Ink { points, width } => self.ink(pen, node, points, f64::from(*width), fade),
            Kind::Group { .. } => {}
        }
        self.mark(pen, node, rect);
        if node.locked && rect.width() > 60.0 {
            pen.icon("lock", rect.right_top() + vec2(-14.0, 14.0), 13.0, t.faint);
        }
    }

    /// The line that a topic without a box stands on.
    fn rule(&self, pen: &mut Pen<'_>, node: &Node, color: Color32) {
        let down = self.index.direction(&node.id) == TreeDirection::Down;
        let y = if down { node.y + RULE } else { node.y + node.h - RULE };
        let (from, to) = (self.lens.at(node.x, y), self.lens.at(node.x + node.w, y));
        pen.rule(from, to, self.line_width(2.0), color);
    }

    fn shape(&self, pen: &mut Pen<'_>, node: &Node, shape: ShapeKind, filled: bool, rect: egui::Rect) {
        let t = &self.theme;
        let fade = self.fade(&node.id);
        let fill = if filled { fill_of(t, node.tint).gamma_multiply(fade) } else { Color32::TRANSPARENT };
        // Outlines get quieter as they come to be most of what is seen.
        let small = rect.width().min(rect.height());
        let ink = ink_of(t, node.tint).gamma_multiply(fade * (small / 36.0).clamp(0.3, 1.0));
        let stroke = Stroke::new(self.line_width(1.5), ink);
        if small < 7.0 {
            return pen.plain(rect, if filled { fill } else { ink });
        }
        let middle = rect.center();
        match shape {
            ShapeKind::Rectangle | ShapeKind::Rounded => pen.boxed(rect, route::corner(node), fill, stroke),
            ShapeKind::Ellipse => pen.ellipse(rect.shrink(stroke.width / 2.0), fill, stroke),
            ShapeKind::Diamond => {
                let points = vec![
                    pos2(middle.x, rect.min.y),
                    pos2(rect.max.x, middle.y),
                    pos2(middle.x, rect.max.y),
                    pos2(rect.min.x, middle.y),
                ];
                pen.polygon(points, fill, stroke);
            }
            ShapeKind::Hexagon => {
                let inset = self.lens.size(route::hexagon_inset(node.w, node.h));
                let points = vec![
                    pos2(rect.min.x + inset, rect.min.y),
                    pos2(rect.max.x - inset, rect.min.y),
                    pos2(rect.max.x, middle.y),
                    pos2(rect.max.x - inset, rect.max.y),
                    pos2(rect.min.x + inset, rect.max.y),
                    pos2(rect.min.x, middle.y),
                ];
                pen.polygon(points, fill, stroke);
            }
        }
    }

    fn image(&mut self, pen: &mut Pen<'_>, node: &Node, file: &str, alt: &str, rect: egui::Rect) {
        let t = self.theme;
        let radius = route::corner(node);
        if rect.width().min(rect.height()) < 3.0 {
            return pen.plain(rect, t.field);
        }
        let side = rect.width().max(rect.height()) * pen.painter.ctx().pixels_per_point();
        match self.pictures.get(file, side) {
            Picture::Ready { texture, size } => pen.picture(rect, radius, texture, size),
            other => {
                pen.boxed(rect, radius, t.field, Stroke::new(1.0, t.line));
                let size = self.lens.size(26.0).min(rect.height() * 0.5).min(48.0);
                let up = if other == Picture::Broken { size * 0.4 } else { 0.0 };
                pen.icon("image", rect.center() - vec2(0.0, up), size, t.faint);
                if other == Picture::Broken && self.lens.zoom * 13.0 > READABLE {
                    let style = words::Style { align: egui::Align::Center, ..words::style(13.0, REGULAR, t.faint) };
                    let name = if alt.trim().is_empty() { "The image is missing" } else { alt };
                    let slot = Slot { x: 12.0, y: node.h / 2.0 + 12.0, width: node.w - 24.0, height: 18.0, style };
                    self.texts(pen, node, 1, &[(name, Part::Text, slot)]);
                }
            }
        }
    }

    /// The second line of a link or a task.
    fn under(&self, node: &Node) -> Slot {
        let style = words::style(13.0, REGULAR, self.theme.muted);
        Slot { x: words::ASIDE, y: node.h / 2.0 + 1.0, ..words::beside(node, style) }
    }

    /// The color of the sign on a card: that of the card, or of what it shows.
    fn sign(&self, node: &Node, live: Option<Color32>) -> Color32 {
        let t = &self.theme;
        if node.tint == Tint::Neutral { live.unwrap_or(t.muted) } else { t.tint(node.tint).solid }
    }

    fn link(&mut self, pen: &mut Pen<'_>, node: &Node, url: &str, title: &str, rect: egui::Rect) {
        self.paper(pen, node, rect, Tint::Neutral);
        if rect.height() < 7.0 {
            return;
        }
        let (x, y) = check_spot(node);
        let y = if node.h < 44.0 { y } else { y - 10.0 };
        pen.icon("link", self.lens.at(x, y), self.lens.size(16.0), self.sign(node, None));
        let ctx = pen.painter.ctx().clone();
        let [Some(head), _] = self.words.slots(&ctx, node, 0) else { return };
        let host = host_of(url);
        let title = if title.trim().is_empty() { host.as_str() } else { title };
        let below = if title == host { url } else { &host };
        self.texts(pen, node, 0, &[(title, Part::Title, head), (below, Part::Text, self.under(node))]);
    }

    fn item(&mut self, pen: &mut Pen<'_>, node: &Node, target: &core_model::Ref, last: &str, rect: egui::Rect) {
        let t = self.theme;
        let live = self.lives.get(target).cloned().unwrap_or_default();
        if live.missing {
            pen.boxed(rect, route::corner(node), t.board, Stroke::new(1.0, t.line_strong));
        } else {
            self.paper(pen, node, rect, Tint::Neutral);
        }
        if rect.height() < 7.0 {
            return;
        }
        let title = if live.title.is_empty() { last } else { &live.title };
        match live.done.filter(|_| !live.missing) {
            Some(done) => self.task(pen, node, title, &live, done),
            None => self.thing(pen, node, title, &live),
        }
    }

    /// A task looks as it does in a list. Where there is room its project and
    /// its steps stand under it.
    fn task(&mut self, pen: &mut Pen<'_>, node: &Node, title: &str, live: &Live, done: bool) {
        let t = self.theme;
        let ctx = pen.painter.ctx().clone();
        let (x, y) = check_spot(node);
        let y = if node.h < FLAT { y } else { y - 10.0 };
        self.checkbox(pen, self.lens.at(x, y), done);
        let quiet = if live.late { t.danger } else { t.muted };
        let salt = egui::util::hash((title, &live.line, &live.date, done, live.late));
        let head = words::Style { strike: done, ..words::style(14.0, MEDIUM, if done { t.faint } else { t.text }) };
        if node.h >= FLAT {
            let slot = Slot { y: node.h / 2.0 - 20.0, ..words::beside(node, head) };
            let mut under = self.under(node);
            under.style.color = quiet;
            return self.texts(pen, node, salt, &[(title, Part::Title, slot), (&live.line, Part::Text, under)]);
        }
        let date = words::Style { align: egui::Align::RIGHT, ..words::style(12.0, REGULAR, quiet) };
        let wide = if live.date.is_empty() { 0.0 } else { words::width(&ctx, &live.date, &date).ceil() + 2.0 };
        let room = node.w - words::ASIDE - PAD.0;
        let wide = if wide > room * 0.5 { 0.0 } else { wide };
        let line = |x: f64, width: f64, style: words::Style| Slot {
            x,
            y: (node.h - style.line) / 2.0,
            width,
            height: style.line,
            style,
        };
        let left = (room - if wide > 0.0 { wide + 10.0 } else { 0.0 }).max(8.0);
        let title = (title, Part::Title, line(words::ASIDE, left, head));
        let date = (live.date.as_str(), Part::Text, line(node.w - PAD.0 - wide, wide, date));
        let all = [title, date];
        self.texts(pen, node, salt, if wide > 0.0 { &all } else { &all[..1] });
    }

    /// A page, a project, an event or a canvas: its sign and title, how it
    /// begins and what it is.
    fn thing(&mut self, pen: &mut Pen<'_>, node: &Node, title: &str, live: &Live) {
        let t = self.theme;
        let ink = |color: Color32| if live.missing { t.faint } else { color };
        let salt = egui::util::hash((title, &live.line, &live.foot, live.missing));
        let flat = node.h < 60.0;
        let head = words::Style { line: words::HEAD, ..words::style(14.0, MEDIUM, ink(t.text)) };
        let y = if flat { (node.h - head.line) / 2.0 } else { PAD.1 };
        let at = self.lens.at(node.x + PAD.0 + 8.0, node.y + y + head.line / 2.0);
        pen.icon(live.icon, at, self.lens.size(16.0), ink(self.sign(node, live.color)));
        let top = Slot { y, ..words::beside(node, head) };
        if flat {
            return self.texts(pen, node, salt, &[(title, Part::Title, top)]);
        }
        let foot = words::style(12.0, REGULAR, t.faint);
        let body = words::Style { line: words::BODY, ..words::style(13.0, REGULAR, ink(t.soft)) };
        let (x, width) = (PAD.0, (node.w - 2.0 * PAD.0).max(8.0));
        let from = y + head.line + words::UNDER;
        let low = Slot { x, y: node.h - 11.0 - foot.line, width, height: foot.line, style: foot };
        // The foot goes first when there is no room for it under a line of text.
        let whole = !live.foot.is_empty() && low.y >= from + body.line + 4.0;
        let end = if whole { low.y - 4.0 } else { node.h - 10.0 };
        let text = Slot { x, y: from, width, height: (end - from).max(body.line), style: body };
        let line = if live.line.is_empty() && !whole { &live.foot } else { &live.line };
        let all =
            [(title, Part::Title, top), (line.as_str(), Part::Text, text), (live.foot.as_str(), Part::Label, low)];
        self.texts(pen, node, salt, if whole { &all } else { &all[..2] });
    }

    fn checkbox(&self, pen: &mut Pen<'_>, at: Pos2, done: bool) {
        let side = self.lens.size(16.0);
        pen.todo(egui::Rect::from_center_size(at, vec2(side, side)), done);
    }

    fn ink(&self, pen: &mut Pen<'_>, node: &Node, points: &[[f32; 2]], width: f64, fade: f32) {
        let color = ink_of(&self.theme, node.tint).gamma_multiply(fade);
        let line = ink_points(node, points, self.lens);
        pen.add(egui::Shape::line(line, Stroke::new(self.line_width(if width > 0.0 { width } else { 2.0 }), color)));
    }

    /// The number of topics below a folded one, on the line that leaves it.
    fn folded(&mut self, pen: &mut Pen<'_>, node: &Node) {
        if !matches!(node.kind, Kind::Topic { collapsed: true, .. }) || self.lens.zoom < 0.2 {
            return;
        }
        let below = self.index.branch_of(&node.id).len().saturating_sub(1);
        if below == 0 {
            return;
        }
        let t = self.theme;
        let spot = fold_spot(node, self.index.direction(&node.id), self.index.level(&node.id));
        let at = self.lens.at(spot.0, spot.1);
        let color = t.tint(node.tint).solid;
        pen.add(egui::Shape::circle_filled(at, self.lens.size(11.0), color));
        if self.lens.zoom * 11.0 < READABLE {
            return;
        }
        let ctx = pen.painter.ctx().clone();
        let style = words::Style { align: egui::Align::Center, ..words::style(11.0, MEDIUM, t.board) };
        let zoom = self.text_zoom;
        let block = words::lay(&ctx, &below.to_string(), &style, 40.0, 1, zoom);
        let height = block.galley.size().y * (self.lens.zoom / zoom) as f32;
        pen.words(at - vec2(0.0, height / 2.0), &[block], zoom);
    }
}

pub fn label_style(t: &Palette, tint: Tint) -> words::Style {
    let color = if tint == Tint::Neutral { t.soft } else { t.tint(tint).text };
    words::Style { align: egui::Align::Center, ..words::style(svg::LABEL_FONT, MEDIUM, color) }
}

/// The points of a drawing in the window, without the ones that share a pixel.
fn ink_points(node: &Node, points: &[[f32; 2]], lens: &Lens) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::with_capacity(points.len());
    for [x, y] in points {
        let at = lens.at(node.x + f64::from(*x) * node.w, node.y + f64::from(*y) * node.h);
        if out.last().is_none_or(|last| last.distance(at) >= 0.8) {
            out.push(at);
        }
    }
    if let [only] = out[..] {
        out.push(only + vec2(0.1, 0.0));
    }
    out
}

/// "example.org" from a web address, or the address itself.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() { url.to_string() } else { host.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_what_a_person_would_call_the_site() {
        assert_eq!(host_of("https://www.example.org/a/b?c"), "example.org");
        assert_eq!(host_of("http://user@site.net:80/x"), "site.net:80");
        assert_eq!(host_of("mailto:a@b.org"), "b.org");
        assert_eq!(host_of(""), "");
    }

    #[test]
    fn what_an_agent_did_shines_and_then_rests_with_one_name() {
        use core_model::Actor;
        use core_model::canvas::Info;
        let mut board = Board::new(Info::new(""));
        let step = |board: &mut Board, y: f64| {
            let mut d = board.edit(Actor::Agent("Writer".into()), "Add");
            let id = d.put(Node::new(Kind::Sticky { text: "New".into() }, 0.0, y));
            d.commit().unwrap();
            id
        };
        let old = step(&mut board, 0.0);
        let mut news = News::default();
        let tx = |board: &Board, id: &Id| board.node(id).unwrap().mark.as_ref().unwrap().tx.clone();
        assert_eq!(news.hear(&board, std::slice::from_ref(&old), 10.0, false, true), None);
        assert_eq!(news.light(&tx(&board, &old)), 0.0, "what was there before is quiet");
        let new = step(&mut board, 300.0);
        let marked = [old.clone(), new.clone()];
        assert_eq!(news.hear(&board, &marked, 20.0, false, false), Some(1.0));
        assert_eq!(news.light(&tx(&board, &new)), 1.0);
        assert!(news.names("Writer", &new) && !news.names("Writer", &old));
        news.hear(&board, &marked, 23.0, false, false);
        assert_eq!(news.light(&tx(&board, &new)), 0.5);
        assert_eq!(news.hear(&board, &marked, 25.5, false, false), None, "nothing is drawn again for it");
        assert_eq!(news.light(&tx(&board, &new)), 0.0);
    }
}
