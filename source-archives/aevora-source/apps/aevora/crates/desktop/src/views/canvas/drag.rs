use super::camera::Lens;
use super::dialogs::Ask;
use super::dragged::{self, HANDLES, Handle, Near, resized, scaled, to_grid};
use super::hit::{Ground, Hit, free_dots, owner};
use super::scene::{Overlay, in_view};
use super::view::{CanvasView, Tool};
use super::{clip, words};
use crate::shell::Shell;
use core_model::Id;
use core_model::canvas::{Board, Edge, End, Kind, Limits, Node, Side, layout, mind};
use eframe::egui;
use egui::{CursorIcon, Key, Modifiers, PointerButton, Pos2, Response, Ui, vec2};
use geometry::Rect;
use std::collections::{HashMap, HashSet};

/// The pointer has to go this far before a press becomes a drag.
const START: f32 = 4.0;
const SNAP: f64 = 6.0;
/// Dragging this close to the border moves the canvas.
const BORDER: f32 = 26.0;
const HANDLE_REACH: f32 = 7.0;

/// What a press took hold of.
#[derive(Clone, Debug)]
pub enum Grab {
    Handle(Handle),
    Dot(Id, Side),
    /// An end of a connector: its last one or its first one.
    End(Id, bool),
    Hit(Hit),
    Nothing,
}

#[derive(Default)]
pub enum Gesture {
    #[default]
    Idle,
    Press {
        grab: Grab,
        from: Pos2,
        /// Whether this press chose what it took hold of.
        chose: bool,
    },
    Pan(Pos2),
    Marquee {
        from: (f64, f64),
        to: (f64, f64),
        /// What it adds to.
        before: Vec<Id>,
        /// What was chosen when it started, for when it is given up.
        old: (Vec<Id>, Vec<Id>),
    },
    Move(Moving),
    Resize(Resizing),
    Connect(Connecting),
    /// A new thing, drawn from one corner to the other.
    Frame {
        from: (f64, f64),
        to: (f64, f64),
    },
    Ink(Vec<(f64, f64)>),
    Erase(Pos2),
}

pub struct Moving {
    pub ids: Vec<Id>,
    /// Connectors with an end that is on nothing. Only that end moves.
    edges: Vec<Edge>,
    /// What the board was like when all of this was taken hold of.
    seq: u64,
    from: (f64, f64),
    pub by: (f64, f64),
    bounds: Rect,
    start: HashMap<Id, (f64, f64)>,
    near: Near,
    near_for: Option<super::camera::Camera>,
    pub copies: bool,
    /// The only topic that is moved, which can go below another one.
    topic: Option<Id>,
    pub drop: Option<Drop>,
    pub frame: Option<Id>,
}

/// Where a topic goes when it is let go now.
pub struct Drop {
    pub parent: Id,
    pub index: usize,
    /// The place it gets there.
    pub place: Rect,
}

pub struct Resizing {
    handle: Handle,
    from: (f64, f64),
    start: Rect,
    old: Vec<Node>,
    seq: u64,
    near: Near,
}

pub struct Connecting {
    pub edge: Edge,
    /// Whether the last end is being moved, or the first one.
    last: bool,
    is_new: bool,
    pub target: Option<Id>,
}

impl Gesture {
    pub fn is_idle(&self) -> bool {
        matches!(self, Gesture::Idle)
    }

    /// What is being changed, so that agents leave it alone.
    pub fn holds(&self) -> Vec<Id> {
        match self {
            Gesture::Move(m) => m.ids.iter().chain(m.edges.iter().map(|e| &e.id)).cloned().collect(),
            Gesture::Resize(r) => r.old.iter().map(|n| n.id.clone()).collect(),
            Gesture::Connect(c) if !c.is_new => vec![c.edge.id.clone()],
            _ => Vec::new(),
        }
    }
}

/// The pointer and the keys that go with it in one frame.
struct Mouse {
    pos: Option<Pos2>,
    /// Every place it went through since the last frame.
    trail: Vec<Pos2>,
    pressed: Option<PointerButton>,
    double: bool,
    modifiers: Modifiers,
    space: bool,
}

impl Mouse {
    fn read(ui: &Ui) -> Self {
        ui.input(|i| Self {
            pos: i.pointer.latest_pos(),
            trail: i
                .events
                .iter()
                .filter_map(|e| if let egui::Event::PointerMoved(p) = e { Some(*p) } else { None })
                .collect(),
            pressed: [PointerButton::Primary, PointerButton::Middle, PointerButton::Secondary]
                .into_iter()
                .find(|b| i.pointer.button_pressed(*b)),
            double: i.pointer.button_double_clicked(PointerButton::Primary),
            modifiers: i.modifiers,
            space: i.key_down(Key::Space),
        })
    }
}

/// Whether this button is not held any more.
fn is_let_go(ui: &Ui, button: PointerButton) -> bool {
    ui.input(|i| i.pointer.button_released(button) || !i.pointer.button_down(button))
}

impl CanvasView {
    fn ground<'a>(&'a self, board: &'a Board, lens: &'a Lens) -> Ground<'a> {
        Ground { board, index: &self.index, overlay: &self.overlay, lens, words: &self.words }
    }

    pub(super) fn hit(&self, shell: &Shell, pos: Pos2) -> Option<Hit> {
        let (lens, board) = (self.lens?, self.board(shell)?);
        self.ground(board, &lens).at(pos)
    }

    fn is_free(&self, pos: Pos2) -> bool {
        self.area().contains(pos) && !self.floating.iter().any(|r| r.contains(pos))
    }

    pub(super) fn pointer(&mut self, ui: &Ui, response: &Response, shell: &mut Shell) {
        let mouse = Mouse::read(ui);
        self.wheel(ui, response, &mouse);
        if ui.input(|i| i.events.contains(&egui::Event::WindowFocused(false))) {
            // Nobody knows what happens to the button from here on.
            self.cancel_gesture();
        }
        // A drag goes on while the pointer is outside of the window.
        let last = ui.input(|i| i.pointer.interact_pos()).filter(|_| !self.gesture.is_idle());
        let Some(pos) = mouse.pos.or(last) else {
            self.hover = None;
            self.set_over(false);
            return;
        };
        if let Some(button) = mouse.pressed.filter(|_| self.gesture.is_idle())
            // Also true when the button went down and up within one frame.
            && response.interact_pointer_pos().is_some()
            && self.is_free(pos)
        {
            if button == PointerButton::Primary && self.type_elsewhere(shell, pos) {
                return;
            }
            ui.ctx().memory_mut(|m| m.request_focus(super::view::desk()));
            self.finish_typing(shell);
            self.drop_offer();
            self.held = Some(button);
            self.press(shell, button, pos, &mouse);
        }
        if !self.gesture.is_idle() {
            self.follow(ui, shell, pos, &mouse);
            if self.held.is_none_or(|b| is_let_go(ui, b)) {
                self.release(shell, pos, &mouse);
            }
        }
        let over = response.contains_pointer() && self.is_free(pos);
        self.set_over(over);
        self.hover = if over && self.gesture.is_idle() { self.hover_at(shell, pos) } else { None };
        if let Some(icon) = self.cursor(shell, pos, over, &mouse) {
            ui.ctx().set_cursor_icon(icon);
        }
    }

    /// What the pointer is over. An object stays the one until the pointer is
    /// past its dots, so that they can be reached.
    fn hover_at(&self, shell: &Shell, pos: Pos2) -> Option<Hit> {
        let hit = self.hit(shell, pos);
        if !matches!(hit, None | Some(Hit::Inside(_))) {
            return hit;
        }
        let near = |id: &Id| {
            let rect = self.board(shell)?.node(id)?.rect();
            Some(self.lens?.rect(rect).expand(super::hit::DOT_GAP + 9.0).contains(pos))
        };
        match &self.hover {
            Some(Hit::Node(id)) if near(id) == Some(true) => Some(Hit::Node(id.clone())),
            _ => hit,
        }
    }

    fn wheel(&mut self, ui: &Ui, response: &Response, mouse: &Mouse) {
        let Some(pos) = mouse.pos.filter(|p| response.contains_pointer() && self.area().contains(*p)) else { return };
        let (zoom, scroll) = ui.input(|i| (f64::from(i.zoom_delta()), i.smooth_scroll_delta()));
        if zoom != 1.0 {
            self.stop_glide();
            self.camera = self.camera.zoomed(self.camera.zoom * zoom, pos, self.area());
        } else if scroll != egui::Vec2::ZERO {
            self.stop_glide();
            self.camera = self.camera.panned(scroll);
        }
        if (zoom != 1.0 || scroll != egui::Vec2::ZERO)
            && let Some(lens) = &mut self.lens
        {
            *lens = Lens::new(self.camera, lens.area, ui.pixels_per_point());
        }
    }

    fn cursor(&self, shell: &Shell, pos: Pos2, over: bool, mouse: &Mouse) -> Option<CursorIcon> {
        match &self.gesture {
            Gesture::Pan(_) => return Some(CursorIcon::Grabbing),
            Gesture::Move(m) => return Some(if m.copies { CursorIcon::Copy } else { CursorIcon::Grabbing }),
            Gesture::Resize(r) => return Some(resize_cursor(r.handle)),
            Gesture::Connect(_) => return Some(CursorIcon::Crosshair),
            _ if !over => return None,
            _ => {}
        }
        if mouse.space || self.tool == Tool::Hand {
            return Some(CursorIcon::Grab);
        }
        if self.tool != Tool::Select {
            return Some(if self.tool == Tool::Text { CursorIcon::Text } else { CursorIcon::Crosshair });
        }
        match self.grab_at(shell, pos)? {
            Grab::Handle(handle) => Some(resize_cursor(handle)),
            Grab::Dot(..) => Some(CursorIcon::Crosshair),
            Grab::End(..) => Some(CursorIcon::Grab),
            Grab::Hit(Hit::Fold(_) | Hit::Check(_)) => Some(CursorIcon::PointingHand),
            _ => None,
        }
    }

    // What is under the pointer besides the objects

    /// The box around everything that can be resized together.
    pub(super) fn handle_box(&self, shell: &Shell) -> Option<Rect> {
        let board = self.board(shell)?;
        if !self.wires.is_empty() || self.typing.is_some() {
            return None;
        }
        let nodes: Vec<&Node> = self.chosen(board).collect();
        if nodes.iter().any(|n| n.locked || n.is_topic()) {
            return None;
        }
        nodes.iter().map(|n| self.overlay.nodes.get(&n.id).unwrap_or(n).rect()).reduce(Rect::union)
    }

    pub(super) fn handle_spots(&self, shell: &Shell) -> Vec<(Handle, egui::Rect)> {
        let (Some(lens), Some(area)) = (self.lens, self.handle_box(shell)) else { return Vec::new() };
        let rect = lens.rect(area).expand(1.0);
        let only_text =
            self.board(shell).and_then(|b| self.only_node(b)).is_some_and(|n| matches!(n.kind, Kind::Text { .. }));
        let fits = |handle: &Handle| match handle {
            (0, _) => rect.width() > 44.0 && !only_text,
            (_, 0) => rect.height() > 44.0 || only_text,
            _ => !only_text,
        };
        let spot = |(x, y): Handle| {
            let at = |low: f32, high: f32, side: i8| match side {
                -1 => low,
                1 => high,
                _ => (low + high) / 2.0,
            };
            let center = Pos2::new(at(rect.min.x, rect.max.x, x), at(rect.min.y, rect.max.y, y));
            egui::Rect::from_center_size(center, vec2(8.0, 8.0))
        };
        HANDLES.into_iter().filter(fits).map(|h| (h, spot(h))).collect()
    }

    /// The object whose dots for new connectors are shown.
    pub(super) fn dotted<'a>(&self, board: &'a Board, pos: Pos2) -> Option<&'a Node> {
        let lens = self.lens?;
        let idle = matches!(self.gesture, Gesture::Idle | Gesture::Press { .. });
        // With several objects chosen the dots would only stand among the handles.
        let several = self.selected.len() > 1 && self.tool == Tool::Select;
        let connects = matches!(self.tool, Tool::Select | Tool::Connector) && !several;
        if !idle || !connects || lens.zoom < 0.25 || self.typing.is_some() {
            return None;
        }
        let fits = |n: &&Node| !n.is_group() && !matches!(n.kind, Kind::Ink { .. });
        let near = |n: &&Node| lens.rect(n.rect()).expand(super::hit::DOT_GAP + 9.0).contains(pos);
        let under = self.hover.as_ref().and_then(Hit::node).and_then(|id| board.node(id)).filter(fits);
        under.or_else(|| self.only_node(board).filter(fits).filter(near)).filter(|n| lens.rect(n.rect()).width() > 24.0)
    }

    pub(super) fn dots_of(&self, board: &Board, lens: &Lens, node: &Node) -> Vec<(Side, Pos2)> {
        let folds = node.is_topic() && self.index.children.get(&node.id).is_some_and(|c| !c.is_empty());
        let mut dots =
            free_dots(lens, node, folds.then(|| (self.index.direction(&node.id), self.index.level(&node.id))));
        // The button that adds a topic is in the place of the dot under it.
        let taken = self.plus_place(board).filter(|(id, _)| **id == node.id).map(|(_, place)| place);
        // The bar at what is chosen lies over the one next to it.
        let bars = taken.iter().chain(&self.floating);
        let covered: Vec<egui::Rect> = bars.map(|place| place.expand(8.0)).collect();
        dots.retain(|(_, at)| !covered.iter().any(|place| place.contains(*at)));
        dots
    }

    fn grab_at(&self, shell: &Shell, pos: Pos2) -> Option<Grab> {
        let (lens, board) = (self.lens?, self.board(shell)?);
        let over = |(_, spot): &(Handle, egui::Rect)| spot.expand(HANDLE_REACH - 4.0).contains(pos);
        if let Some((handle, _)) = self.handle_spots(shell).into_iter().find(over) {
            return Some(Grab::Handle(handle));
        }
        if let Some((edge, last)) = self.end_at(board, &lens, pos) {
            return Some(Grab::End(edge, last));
        }
        if let Some(node) = self.dotted(board, pos)
            && let Some((side, _)) = self.dots_of(board, &lens, node).into_iter().find(|(_, at)| at.distance(pos) < 9.0)
        {
            return Some(Grab::Dot(node.id.clone(), side));
        }
        self.ground(board, &lens).at(pos).map(Grab::Hit)
    }

    fn end_at(&self, board: &Board, lens: &Lens, pos: Pos2) -> Option<(Id, bool)> {
        let edge = self.only_edge(board)?;
        let path = self.index.line(edge, |id| self.overlay.node(board, id))?;
        let near = |(x, y): (f64, f64)| lens.at(x, y).distance(pos) < 9.0;
        if near(path.end()) {
            return Some((edge.id.clone(), true));
        }
        near(path.start()).then(|| (edge.id.clone(), false))
    }

    // Press

    fn press(&mut self, shell: &mut Shell, button: PointerButton, pos: Pos2, mouse: &Mouse) {
        self.stop_glide();
        let world = self.lens.map_or((0.0, 0.0), |l| l.world(pos));
        if button == PointerButton::Secondary {
            self.menu_at = world;
            if let Some(Grab::Hit(hit)) = self.grab_at(shell, pos)
                && !matches!(hit, Hit::Inside(_))
            {
                self.choose(shell, &hit, false);
            } else {
                self.select(Vec::new());
            }
            return;
        }
        if button == PointerButton::Middle || mouse.space || self.tool == Tool::Hand {
            self.gesture = Gesture::Pan(pos);
            return;
        }
        let add = mouse.modifiers.shift || mouse.modifiers.command;
        match self.tool {
            Tool::Pen => self.gesture = Gesture::Ink(vec![world]),
            Tool::Eraser => {
                self.gesture = Gesture::Erase(pos);
                self.erase_at(shell, pos, pos);
            }
            Tool::Connector => self.press_connector(shell, pos, world),
            Tool::Select => {
                let grab = self.grab_at(shell, pos).unwrap_or(Grab::Nothing);
                let chose = match &grab {
                    Grab::Hit(hit @ (Hit::Node(_) | Hit::Edge(_) | Hit::Check(_))) if !add => {
                        !self.has_chosen(shell, hit) && self.choose(shell, hit, false)
                    }
                    Grab::Hit(hit @ Hit::Inside(id)) if !add && !self.is_named(shell, id) => {
                        !self.has_chosen(shell, hit) && self.choose(shell, hit, false)
                    }
                    _ => false,
                };
                self.gesture = Gesture::Press { grab, from: pos, chose };
            }
            _ => self.gesture = Gesture::Press { grab: Grab::Nothing, from: pos, chose: false },
        }
    }

    fn is_named(&self, shell: &Shell, id: &Id) -> bool {
        self.board(shell).and_then(|b| b.node(id)).is_some_and(super::hit::is_frame)
    }

    fn press_connector(&mut self, shell: &Shell, pos: Pos2, world: (f64, f64)) {
        let (Some(lens), Some(board)) = (self.lens, self.board(shell)) else { return };
        let from = match self.ground(board, &lens).target_at(pos, None) {
            Some(id) => End::on(id),
            None => End::Point { x: world.0, y: world.1 },
        };
        let edge = Edge::new(from, End::Point { x: world.0, y: world.1 });
        self.gesture = Gesture::Connect(Connecting { edge, last: true, is_new: true, target: None });
    }

    fn picked(&self, shell: &Shell, hit: &Hit) -> Option<Id> {
        let board = self.board(shell)?;
        match hit {
            Hit::Edge(id) => Some(id.clone()),
            other => other.node().map(|id| owner(board, id, self.entered.as_ref())),
        }
    }

    fn has_chosen(&self, shell: &Shell, hit: &Hit) -> bool {
        self.picked(shell, hit).is_some_and(|id| self.selected.contains(&id) || self.wires.contains(&id))
    }

    /// Chooses what was hit, alone or together with what was chosen before.
    fn choose(&mut self, shell: &mut Shell, hit: &Hit, toggle: bool) -> bool {
        let Some(id) = self.picked(shell, hit) else { return false };
        let is_edge = matches!(hit, Hit::Edge(_));
        if !toggle {
            if !self.has_chosen(shell, hit) {
                (self.selected, self.wires) = (Vec::new(), Vec::new());
                if is_edge { &mut self.wires } else { &mut self.selected }.push(id.clone());
                self.leave_group(shell, &id);
            }
        } else {
            let list = if is_edge { &mut self.wires } else { &mut self.selected };
            match list.iter().position(|other| *other == id) {
                Some(at) => drop(list.remove(at)),
                None => list.push(id.clone()),
            }
        }
        self.note_seen(shell, &id);
        true
    }

    fn leave_group(&mut self, shell: &Shell, chosen: &Id) {
        let Some((board, group)) = self.board(shell).zip(self.entered.clone()) else { return };
        if !board.members_deep(&group).contains(chosen) {
            self.entered = None;
        }
    }

    // Drag

    fn follow(&mut self, ui: &Ui, shell: &mut Shell, pos: Pos2, mouse: &Mouse) {
        if let Gesture::Press { grab, from, .. } = &self.gesture
            && from.distance(pos) > START
        {
            let (grab, from) = (grab.clone(), *from);
            self.start(shell, grab, from, mouse);
        }
        self.push_border(ui, pos);
        let Some(lens) = self.lens else { return };
        let world = lens.world(pos);
        let mut gesture = std::mem::take(&mut self.gesture);
        let mut goes_on = true;
        match &mut gesture {
            Gesture::Idle | Gesture::Press { .. } => {}
            Gesture::Pan(last) => {
                self.camera = self.camera.panned(pos - *last);
                *last = pos;
            }
            Gesture::Marquee { from, to, before, .. } => {
                *to = world;
                self.marquee(shell, Rect::between(*from, world), before);
            }
            Gesture::Move(moving) => goes_on = self.follow_move(shell, moving, pos, world, mouse),
            Gesture::Resize(resizing) => goes_on = self.follow_resize(shell, resizing, world, mouse),
            Gesture::Connect(connecting) => goes_on = self.follow_connect(shell, connecting, pos, world),
            Gesture::Frame { from, to } => {
                *to = if mouse.modifiers.shift { square(*from, world) } else { world };
            }
            Gesture::Ink(points) => {
                let fresh = mouse.trail.iter().map(|p| lens.world(*p));
                points.extend(fresh);
            }
            Gesture::Erase(last) => {
                self.erase_at(shell, *last, pos);
                *last = pos;
            }
        }
        if goes_on { self.gesture = gesture } else { self.cancel_gesture() }
    }

    /// Moves the canvas while something is dragged along its border.
    fn push_border(&mut self, ui: &Ui, pos: Pos2) {
        let pushes = matches!(
            self.gesture,
            Gesture::Move(_)
                | Gesture::Resize(_)
                | Gesture::Connect(_)
                | Gesture::Marquee { .. }
                | Gesture::Frame { .. }
        );
        if !pushes {
            return;
        }
        let area = self.area();
        let push = |low: f32, high: f32| ((BORDER - low).max(0.0) - (BORDER - high).max(0.0)).clamp(-BORDER, BORDER);
        let by = vec2(push(pos.x - area.min.x, area.max.x - pos.x), push(pos.y - area.min.y, area.max.y - pos.y));
        if by == egui::Vec2::ZERO {
            return;
        }
        let time = ui.input(|i| i.stable_dt).min(0.05);
        self.camera = self.camera.panned(by * time * 24.0);
        if let Some(lens) = &mut self.lens {
            *lens = Lens::new(self.camera, lens.area, ui.pixels_per_point());
        }
        ui.ctx().request_repaint();
    }

    fn start(&mut self, shell: &mut Shell, grab: Grab, from: Pos2, mouse: &Mouse) {
        let Some(lens) = self.lens else { return };
        let world = lens.world(from);
        if self.tool != Tool::Select {
            self.gesture = Gesture::Frame { from: world, to: world };
            return;
        }
        let marquee = |view: &Self| Gesture::Marquee {
            from: world,
            to: world,
            before: if mouse.modifiers.shift { view.selected.clone() } else { Vec::new() },
            old: (view.selected.clone(), view.wires.clone()),
        };
        self.gesture = match grab {
            Grab::Handle(handle) => self.start_resize(shell, handle, world),
            Grab::Dot(id, _) => {
                let edge = Edge::new(End::on(id), End::Point { x: world.0, y: world.1 });
                Gesture::Connect(Connecting { edge, last: true, is_new: true, target: None })
            }
            Grab::End(id, last) => match self.board(shell).and_then(|b| b.edge(&id)).cloned() {
                Some(edge) => Gesture::Connect(Connecting { edge, last, is_new: false, target: None }),
                None => Gesture::Idle,
            },
            Grab::Hit(Hit::Inside(id)) if !self.selected.contains(&id) && self.is_named(shell, &id) => marquee(self),
            Grab::Hit(hit) => {
                if !self.has_chosen(shell, &hit) {
                    self.choose(shell, &hit, mouse.modifiers.shift);
                }
                self.start_move(shell, world, mouse.modifiers.alt)
            }
            Grab::Nothing => marquee(self),
        };
        if let Gesture::Marquee { before, .. } = &self.gesture {
            (self.selected, self.wires) = (before.clone(), Vec::new());
        }
    }

    fn marquee(&mut self, shell: &Shell, area: Rect, before: &[Id]) {
        let Some(board) = self.board(shell) else { return };
        let mut chosen = before.to_vec();
        let mut seen: HashSet<Id> = chosen.iter().cloned().collect();
        for node in in_view(board, &self.index, &self.overlay, area) {
            // A frame has to be inside, or it would be chosen with everything in it.
            if node.is_group() && !area.contains(node.rect()) {
                continue;
            }
            let id = owner(board, &node.id, self.entered.as_ref());
            if !board.node(&id).is_some_and(|n| n.locked) && seen.insert(id.clone()) {
                chosen.push(id);
            }
        }
        let ends = |e: &Edge| {
            [&e.from, &e.to].into_iter().all(|end| match end {
                End::Node { node, .. } => seen.contains(node),
                End::Point { x, y } => area.has_point(*x, *y),
            })
        };
        let free = |e: &Edge| e.from.node().is_none() || e.to.node().is_none();
        let wires = self.index.wires_in(area).filter_map(|w| board.edge(&w.edge)).filter(|e| free(e) && ends(e));
        let wires = wires.map(|e| e.id.clone()).collect();
        (self.selected, self.wires) = (chosen, wires);
    }

    // Moving

    /// What moves when the chosen things are moved: the branch of a topic
    /// comes along, locked things stay.
    pub(super) fn movable(&self, board: &Board) -> Vec<Id> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for node in self.chosen(board).filter(|n| !n.locked) {
            let all = if node.is_topic() { self.index.branch_of(&node.id) } else { vec![node.id.clone()] };
            out.extend(all.into_iter().filter(|id| seen.insert(id.clone())));
        }
        out
    }

    fn start_move(&mut self, shell: &mut Shell, from: (f64, f64), copies: bool) -> Gesture {
        let mut moving = Moving {
            ids: Vec::new(),
            edges: Vec::new(),
            seq: 0,
            from,
            by: (0.0, 0.0),
            bounds: Rect::default(),
            start: HashMap::new(),
            near: Near::default(),
            near_for: None,
            copies,
            topic: None,
            drop: None,
            frame: None,
        };
        if self.lift(shell, &mut moving) { Gesture::Move(moving) } else { Gesture::Idle }
    }

    /// Takes hold of what is chosen, as it is on the board now, and puts it or
    /// copies of it into the overlay. False when nothing in it can move.
    fn lift(&mut self, shell: &mut Shell, moving: &mut Moving) -> bool {
        self.overlay = Overlay::default();
        let Some(board) = self.board(shell) else { return false };
        (moving.seq, moving.near_for) = (board.seq(), None);
        (moving.ids, moving.edges) = (self.movable(board), self.loose_wires(board));
        moving.topic = self.only_node(board).filter(|n| n.is_topic()).map(|n| n.id.clone());
        let free = self.chosen(board).filter(|n| !n.locked).map(Node::rect);
        let Some(bounds) = free.chain(moving.edges.iter().flat_map(loose_ends)).reduce(Rect::union) else {
            return false;
        };
        moving.bounds = bounds;
        if moving.copies {
            let clip = clip::take(board, &self.index, &self.selected, &self.wires);
            let (nodes, edges) = clip.fresh(0.0, 0.0, Some(board));
            self.overlay.nodes = nodes.into_iter().map(|n| (n.id.clone(), n)).collect();
            moving.edges = edges;
            let top = board.nodes().next_back().map_or(0.0, |n| n.z) + 1.0;
            self.overlay.nodes.values_mut().for_each(|n| n.z += top);
        } else {
            let ids = &moving.ids;
            self.preview(shell, |d| {
                layout::translate(d, ids, 1.0, 0.0);
            });
            self.overlay.nodes.values_mut().for_each(|n| n.x -= 1.0);
            if moving.topic.is_some()
                && let Some(top) = self.board(shell).and_then(|b| b.nodes().next_back()).map(|n| n.z)
            {
                // The branch is over the topic that it may go below.
                self.overlay.nodes.values_mut().for_each(|n| n.z += top + 1.0);
            }
        }
        moving.start = self.overlay.nodes.iter().map(|(id, n)| (id.clone(), (n.x, n.y))).collect();
        true
    }

    /// The chosen connectors that can be moved, which are those with a loose end.
    pub(super) fn loose_wires(&self, board: &Board) -> Vec<Edge> {
        let edges = self.wires.iter().filter_map(|id| board.edge(id));
        edges.filter(|e| loose_ends(e).next().is_some()).cloned().collect()
    }

    fn neighbours(&self, board: &Board, without: impl Fn(&Node) -> bool) -> Near {
        let Some(lens) = self.lens else { return Near::default() };
        let still = Overlay::default();
        let nodes = in_view(board, &self.index, &still, lens.visible());
        let rects = nodes.into_iter().filter(|n| !matches!(n.kind, Kind::Ink { .. }) && !without(n)).map(Node::rect);
        Near::new(rects.take(1_500).collect())
    }

    /// False when there is nothing left to move.
    fn follow_move(
        &mut self,
        shell: &mut Shell,
        moving: &mut Moving,
        pos: Pos2,
        world: (f64, f64),
        mouse: &Mouse,
    ) -> bool {
        let seq = self.board(shell).map_or(0, Board::seq);
        if moving.copies != mouse.modifiers.alt || moving.seq != seq {
            moving.copies = mouse.modifiers.alt;
            if !self.lift(shell, moving) {
                return false;
            }
        }
        let mut by = (world.0 - moving.from.0, world.1 - moving.from.1);
        let mut fixed = (false, false);
        if mouse.modifiers.shift {
            fixed = (by.0.abs() < by.1.abs(), by.0.abs() >= by.1.abs());
            by = (if fixed.0 { 0.0 } else { by.0 }, if fixed.1 { 0.0 } else { by.1 });
        }
        if moving.near_for != Some(self.camera)
            && let Some(board) = self.board(shell)
        {
            let ours: HashSet<&Id> = moving.start.keys().collect();
            let around: HashSet<Id> = moving.ids.iter().filter_map(|id| board.node(id)?.group.clone()).collect();
            let skip = |n: &Node| (!moving.copies && ours.contains(&n.id)) || around.contains(&n.id);
            moving.near = self.neighbours(board, skip);
            moving.near_for = Some(self.camera);
        }
        let zoom = self.camera.zoom;
        let free = mouse.modifiers.command;
        let (guides, grid) = (shell.config.canvas_snap && !free, shell.config.canvas_grid && !free);
        let snap = moving.near.snap(moving.bounds.moved(by.0, by.1), SNAP / zoom, guides, grid);
        by = (if fixed.0 { 0.0 } else { by.0 + snap.dx }, if fixed.1 { 0.0 } else { by.1 + snap.dy });
        moving.by = by;
        self.hints = snap.hints;

        self.find_drop(shell, moving, pos);
        if moving.drop.is_some() {
            self.hints.clear();
            by = (world.0 - moving.from.0, world.1 - moving.from.1);
        }
        for (id, node) in &mut self.overlay.nodes {
            if let Some((x, y)) = moving.start.get(id) {
                (node.x, node.y) = (x + by.0, y + by.1);
            }
        }
        self.overlay.edges = moving.edges.iter().map(|e| (e.id.clone(), moved_edge(e, by))).collect();
        let landing = self.board(shell).and_then(|board| {
            let node = moving.ids.first().and_then(|id| board.node(id))?;
            let place = node.rect().moved(moving.by.0, moving.by.1);
            let frame = super::actions::frame_at(board, &self.index, place, &moving.ids)?;
            (node.group.as_ref() != Some(&frame)).then_some(frame)
        });
        moving.frame = landing.filter(|_| moving.drop.is_none());
        true
    }

    /// Finds the topic that a dragged topic would go below.
    fn find_drop(&mut self, shell: &mut Shell, moving: &mut Moving, pos: Pos2) {
        let Some(topic) = moving.topic.clone().filter(|_| !moving.copies) else { return };
        let (Some(lens), Some(board)) = (self.lens, self.board(shell)) else { return };
        let (x, y) = lens.world(pos);
        let still = Overlay::default();
        let near = in_view(board, &self.index, &still, Rect::new(x, y, x, y).grow(6.0 / lens.zoom));
        let parent = near.iter().rev().find(|n| n.is_topic() && !moving.ids.contains(&n.id)).map(|n| n.id.clone());
        let Some(parent) = parent else {
            moving.drop = None;
            return;
        };
        let Some(board) = self.board_mut(shell) else { return };
        let mut trial = board.edit(core_model::Actor::Human, "");
        let index = mind::index_at(&trial, &parent, &topic, x, y);
        if moving.drop.as_ref().is_some_and(|d| d.parent == parent && d.index == index) {
            return;
        }
        let fits = mind::connect(&mut trial, &topic, Some(&parent), Some(index));
        let place = trial.node(&topic).map(Node::rect).filter(|_| fits);
        moving.drop = place.map(|place| Drop { parent, index, place });
    }

    fn drop_moved(&mut self, shell: &mut Shell, moving: Moving) {
        if let Some((topic, drop)) = moving.topic.as_ref().zip(moving.drop.as_ref()) {
            let label = "Move branch";
            self.edit(shell, label, |d| mind::connect(d, topic, Some(&drop.parent), Some(drop.index)));
            return;
        }
        let (dx, dy) = moving.by;
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        if moving.copies {
            let nodes: Vec<Node> = sorted(std::mem::take(&mut self.overlay.nodes));
            let edges = std::mem::take(&mut self.overlay.edges).into_values().collect();
            self.put_copies(shell, "Duplicate", nodes, edges);
            return;
        }
        let label = super::actions::label("Move", self.selected.len() + moving.edges.len());
        let (ids, chosen) = (moving.ids, self.selected.clone());
        self.edit(shell, &label, |d| {
            super::tree::keep_places(d, &ids);
            layout::translate(d, &ids, dx, dy);
            super::actions::settle_in_frames(d, &chosen);
            for edge in &moving.edges {
                d.put_edge(moved_edge(edge, (dx, dy)));
            }
        });
    }

    // Resizing

    fn start_resize(&mut self, shell: &Shell, handle: Handle, from: (f64, f64)) -> Gesture {
        let (Some(board), Some(start)) = (self.board(shell), self.handle_box(shell)) else { return Gesture::Idle };
        let old: Vec<Node> = self.chosen(board).cloned().collect();
        let near = self.neighbours(board, |n| old.iter().any(|o| o.id == n.id));
        self.overlay = Overlay { nodes: old.iter().map(|n| (n.id.clone(), n.clone())).collect(), ..Default::default() };
        self.overlay.attach(board);
        Gesture::Resize(Resizing { handle, from, start, old, seq: board.seq(), near })
    }

    /// False when there is nothing left to resize.
    fn follow_resize(&mut self, shell: &Shell, resizing: &mut Resizing, world: (f64, f64), mouse: &Mouse) -> bool {
        if let Some(board) = self.board(shell).filter(|b| b.seq() != resizing.seq) {
            resizing.seq = board.seq();
            resizing.old.retain(|n| board.node(&n.id).is_some());
            self.overlay.nodes.retain(|id, _| board.node(id).is_some());
            self.overlay.attach(board);
        }
        let Resizing { handle, from, start, old, near, .. } = &*resizing;
        if old.is_empty() {
            return false;
        }
        let (dx, dy) = (world.0 - from.0, world.1 - from.1);
        let is_corner = handle.0 != 0 && handle.1 != 0;
        let pictures = old.iter().any(|n| matches!(n.kind, Kind::Image { .. }));
        let ratio = is_corner && (mouse.modifiers.shift != (pictures && old.len() == 1) || old.len() > 1);
        let middle = mouse.modifiers.alt;
        let least = if old.len() == 1 { 16.0 } else { 40.0 };
        let mut to = resized(*start, *handle, dx, dy, ratio, middle, least);
        self.hints.clear();
        if !ratio && !mouse.modifiers.command {
            let x = if handle.0 > 0 { to.x1 } else { to.x0 };
            let y = if handle.1 > 0 { to.y1 } else { to.y0 };
            let reach = SNAP / self.camera.zoom;
            let grid = |v: f64| if shell.config.canvas_grid { to_grid(v) - v } else { 0.0 };
            let snapped = |on: bool, edge: Rect| if on { near.snap_edge(edge, reach) } else { Default::default() };
            let across = snapped(shell.config.canvas_snap && handle.0 != 0, Rect::new(x, to.y0, x, to.y1));
            let down = snapped(shell.config.canvas_snap && handle.1 != 0, Rect::new(to.x0, y, to.x1, y));
            let lines_x: Vec<_> = across.hints.into_iter().filter(|h| h.from.0 == h.to.0).collect();
            let lines_y: Vec<_> = down.hints.into_iter().filter(|h| h.from.1 == h.to.1).collect();
            let more_x = if lines_x.is_empty() { grid(x) } else { across.dx };
            let more_y = if lines_y.is_empty() { grid(y) } else { down.dy };
            to = resized(*start, *handle, dx + more_x, dy + more_y, false, middle, least);
            self.hints = lines_x.into_iter().chain(lines_y).collect();
        }
        for node in old {
            let place = if old.len() == 1 { to } else { scaled(node.rect(), *start, to) };
            let mut new = node.clone();
            (new.x, new.y, new.w, new.h) = (place.x0, place.y0, place.width().max(8.0), place.height().max(8.0));
            if let Kind::Text { text, .. } = &node.kind {
                let slot = words::slot(&shell.ctx, &new, words::Part::Text, 0);
                new.h = slot.map_or(node.h, |s| words::height(&shell.ctx, text, &s.style, new.w));
                new.y = if old.len() == 1 { node.y } else { new.y };
            }
            self.overlay.nodes.insert(node.id.clone(), new);
        }
        true
    }

    fn drop_resized(&mut self, shell: &mut Shell, resizing: &Resizing) {
        let new = std::mem::take(&mut self.overlay.nodes);
        let label = super::actions::label("Resize", resizing.old.len());
        self.edit(shell, &label, |d| {
            for (id, to) in &new {
                d.update(id, |n| (n.x, n.y, n.w, n.h) = (to.x, to.y, to.w, to.h));
            }
            let frames: Vec<&Node> = new.values().filter(|n| super::hit::is_frame(n)).collect();
            let is_near = |n: &&Node| {
                let (x, y) = n.center();
                let by = |f: &&Node| n.group.as_ref() == Some(&f.id) || f.rect().has_point(x, y);
                new.contains_key(&n.id) || frames.iter().any(by)
            };
            let near: Vec<Id> = d.nodes().filter(is_near).map(|n| n.id.clone()).collect();
            super::actions::settle_in_frames(d, &near);
        });
    }

    // Connecting

    /// False when what the connector starts at, or the connector, is gone.
    fn follow_connect(&mut self, shell: &Shell, connecting: &mut Connecting, pos: Pos2, world: (f64, f64)) -> bool {
        let (Some(lens), Some(board)) = (self.lens, self.board(shell)) else { return false };
        let other = if connecting.last { &connecting.edge.from } else { &connecting.edge.to };
        let is_there = connecting.is_new || board.edge(&connecting.edge.id).is_some();
        if !is_there || other.node().is_some_and(|id| board.node(id).is_none()) {
            return false;
        }
        let target = self.ground(board, &lens).target_at(pos, other.node());
        let end = match &target {
            Some(id) => End::on(id.clone()),
            None => End::Point { x: world.0, y: world.1 },
        };
        if connecting.last {
            connecting.edge.to = end
        } else {
            connecting.edge.from = end
        }
        connecting.target = target;
        self.overlay.edges = HashMap::from([(connecting.edge.id.clone(), connecting.edge.clone())]);
        true
    }

    fn drop_connected(&mut self, shell: &mut Shell, connecting: Connecting, pos: Pos2) {
        let Connecting { edge, is_new, target, .. } = connecting;
        let id = edge.id.clone();
        if !is_new {
            let ends = (edge.from, edge.to);
            self.edit(shell, "Move connector", |d| d.update_edge(&id, |e| (e.from, e.to) = ends));
            return;
        }
        let length = self.lens.zip(self.index.line(&edge, |id| self.board(shell)?.node(id))).map(|(lens, path)| {
            let ((ax, ay), (bx, by)) = (path.start(), path.end());
            (ax - bx).hypot(ay - by) * lens.zoom
        });
        if target.is_none() && length.is_none_or(|l| l < 24.0) {
            return;
        }
        if target.is_some() || edge.from.node().is_none() {
            self.edit(shell, "Connect", |d| d.put_edge(edge));
            (self.selected, self.wires) = (Vec::new(), vec![id]);
            self.done_with_tool();
            return;
        }
        // The end is on nothing: offer to make something there.
        self.overlay.edges = HashMap::from([(id, edge.clone())]);
        self.ask = Some(Ask::Connected { edge: Box::new(edge), at: pos });
        self.done_with_tool();
    }

    // Erasing

    fn erase_at(&mut self, shell: &Shell, from: Pos2, to: Pos2) {
        let steps = (from.distance(to) / 5.0).ceil().max(1.0) as usize;
        for step in 0..=steps {
            let at = from.lerp(to, step as f32 / steps as f32);
            let hit = self.hit(shell, at);
            let id = match &hit {
                Some(Hit::Inside(_)) | None => continue,
                Some(hit) => match self.picked(shell, hit) {
                    Some(id) => id,
                    None => continue,
                },
            };
            let Some(board) = self.board(shell) else { return };
            if board.node(&id).is_some_and(|n| n.locked) {
                continue;
            }
            let all = clip::whole(board, &self.index, std::slice::from_ref(&id));
            self.overlay.gone.extend(all.into_iter().chain([id]));
        }
    }

    // Release

    fn release(&mut self, shell: &mut Shell, pos: Pos2, mouse: &Mouse) {
        let gesture = std::mem::take(&mut self.gesture);
        self.hints.clear();
        let keep_line = matches!(gesture, Gesture::Connect(_));
        match gesture {
            Gesture::Idle | Gesture::Pan(_) | Gesture::Marquee { .. } => {}
            Gesture::Press { grab, chose, .. } => self.click(shell, grab, chose, pos, mouse),
            Gesture::Move(moving) => self.drop_moved(shell, moving),
            Gesture::Resize(resizing) => self.drop_resized(shell, &resizing),
            Gesture::Connect(connecting) => {
                self.overlay.edges.clear();
                self.drop_connected(shell, connecting, pos);
            }
            Gesture::Frame { from, to } => {
                let zoom = self.camera.zoom;
                let area = Rect::between(from, to);
                let is_small = area.width() * zoom < 12.0 && area.height() * zoom < 12.0;
                self.make_with_tool(shell, from, (!is_small).then_some(area));
            }
            Gesture::Ink(points) => self.make_ink(shell, &points),
            Gesture::Erase(_) => self.erase(shell),
        }
        if !keep_line {
            self.overlay = Overlay::default();
        }
    }

    fn erase(&mut self, shell: &mut Shell) {
        let gone: Vec<Id> = std::mem::take(&mut self.overlay.gone).into_iter().collect();
        self.remove(shell, &gone, "Erase");
    }

    pub(super) fn cancel_gesture(&mut self) {
        if let Gesture::Marquee { old, .. } = std::mem::take(&mut self.gesture) {
            (self.selected, self.wires) = old;
        }
        self.overlay = Overlay::default();
        self.hints.clear();
    }

    fn click(&mut self, shell: &mut Shell, grab: Grab, chose: bool, pos: Pos2, mouse: &Mouse) {
        let world = self.lens.map_or((0.0, 0.0), |l| l.world(pos));
        if self.tool != Tool::Select {
            return self.make_with_tool(shell, world, None);
        }
        let add = mouse.modifiers.shift || mouse.modifiers.command;
        match grab {
            Grab::Handle(_) | Grab::End(..) => {}
            Grab::Dot(id, side) => self.grow_from(shell, &id, side),
            Grab::Hit(Hit::Fold(id)) => self.fold(shell, &id),
            Grab::Hit(Hit::Check(id)) if !add => self.check(shell, &id),
            Grab::Hit(hit) if mouse.double && !add => self.open_hit(shell, &hit, world),
            Grab::Hit(hit) if add => drop(self.choose(shell, &hit, true)),
            Grab::Hit(hit) if !chose => {
                if let Some(id) = self.picked(shell, &hit) {
                    let is_edge = matches!(hit, Hit::Edge(_));
                    (self.selected, self.wires) = if is_edge { (vec![], vec![id]) } else { (vec![id], vec![]) };
                }
            }
            Grab::Hit(_) => {}
            Grab::Nothing if mouse.double => self.make(shell, Tool::Card, world, None),
            Grab::Nothing if !add => {
                self.select(Vec::new());
                self.entered = None;
            }
            Grab::Nothing => {}
        }
    }

    /// A double click: enters a group, opens what stands for something else,
    /// or starts typing.
    fn open_hit(&mut self, shell: &mut Shell, hit: &Hit, world: (f64, f64)) {
        let (Some(board), Some(chosen)) = (self.board(shell), self.picked(shell, hit)) else { return };
        if let Hit::Inside(id) = hit
            && self.is_named(shell, id)
        {
            return self.make(shell, Tool::Card, world, None);
        }
        let under = hit.node().cloned();
        let is_group = board.node(&chosen).is_some_and(|n| n.is_group());
        if let Some(under) = under.filter(|under| is_group && *under != chosen) {
            let inner = owner(board, &under, Some(&chosen));
            self.entered = Some(chosen);
            return self.select(vec![inner]);
        }
        self.open_thing(shell, &chosen, Some(world));
    }
}

fn sorted(nodes: HashMap<Id, Node>) -> Vec<Node> {
    let mut nodes: Vec<Node> = nodes.into_values().collect();
    nodes.sort_by(|a, b| a.z.total_cmp(&b.z).then_with(|| a.id.cmp(&b.id)));
    nodes
}

fn loose_ends(edge: &Edge) -> impl Iterator<Item = Rect> {
    [&edge.from, &edge.to].into_iter().filter_map(|end| match end {
        End::Point { x, y } => Some(Rect::new(*x, *y, *x, *y)),
        End::Node { .. } => None,
    })
}

/// The connector with its loose ends moved.
pub fn moved_edge(edge: &Edge, (dx, dy): (f64, f64)) -> Edge {
    let moved = |end: &End| match end {
        End::Point { x, y } => End::Point { x: x + dx, y: y + dy },
        on => on.clone(),
    };
    Edge { from: moved(&edge.from), to: moved(&edge.to), ..edge.clone() }
}

fn square(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let side = dx.abs().max(dy.abs());
    (from.0 + side.copysign(dx), from.1 + side.copysign(dy))
}

fn resize_cursor(handle: Handle) -> CursorIcon {
    match handle {
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (x, y) if x == y => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}

/// The box of a new drawing and its points from 0 to 1 across that box.
pub fn ink_node(points: &[(f64, f64)], width: f32) -> Option<Node> {
    let first = points.first()?;
    let spot = Rect::new(first.0, first.1, first.0, first.1);
    let mut area = points.iter().fold(spot, |r, p| r.union(Rect::new(p.0, p.1, p.0, p.1)));
    let grow = |low: &mut f64, high: &mut f64| {
        if *high - *low < Limits::MIN_SIZE {
            let middle = (*low + *high) / 2.0;
            (*low, *high) = (middle - Limits::MIN_SIZE / 2.0, middle + Limits::MIN_SIZE / 2.0);
        }
    };
    grow(&mut area.x0, &mut area.x1);
    grow(&mut area.y0, &mut area.y1);
    let part = |v: f64, low: f64, size: f64| ((v - low) / size).clamp(0.0, 1.0) as f32;
    let points = points.iter().map(|p| [part(p.0, area.x0, area.width()), part(p.1, area.y0, area.height())]).collect();
    // The difference of two numbers can be a little too small.
    let (w, h) = (area.width().max(Limits::MIN_SIZE), area.height().max(Limits::MIN_SIZE));
    Some(Node::new(Kind::Ink { points, width }, area.x0, area.y0).sized(w, h))
}

impl CanvasView {
    fn make_ink(&mut self, shell: &mut Shell, points: &[(f64, f64)]) {
        let points = dragged::smooth(points, 0.35 / self.camera.zoom);
        let most = Limits::INK_POINTS;
        let points = points.get(..most.min(points.len())).unwrap_or(&points);
        if let Some(node) = ink_node(points, self.defaults.width) {
            let node = node.tinted(self.defaults.pen);
            self.edit(shell, "Draw", |d| d.put(node));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_keeps_its_place_and_size() {
        let node = ink_node(&[(10.0, 20.0), (110.0, 20.0), (110.0, 70.0)], 3.0).unwrap();
        assert_eq!(node.rect(), Rect::new(10.0, 20.0, 110.0, 70.0));
        assert!(matches!(&node.kind, Kind::Ink { points, .. } if points[2] == [1.0, 1.0]));
        let dot = ink_node(&[(5.0, 5.0)], 3.0).unwrap();
        assert_eq!(dot.rect(), Rect::new(3.0, 3.0, 7.0, 7.0));
        for n in 0..500 {
            let dot = ink_node(&[(f64::from(n) * 0.7 - 170.3, f64::from(n) / 3.0)], 3.0).unwrap();
            assert!(dot.w >= Limits::MIN_SIZE && dot.h >= Limits::MIN_SIZE, "{} {}", dot.w, dot.h);
        }
        assert!(ink_node(&[], 3.0).is_none());
    }

    #[test]
    fn shift_draws_squares_in_every_direction() {
        assert_eq!(square((0.0, 0.0), (30.0, -10.0)), (30.0, -30.0));
        assert_eq!(square((0.0, 0.0), (-5.0, 40.0)), (-40.0, 40.0));
    }
}
