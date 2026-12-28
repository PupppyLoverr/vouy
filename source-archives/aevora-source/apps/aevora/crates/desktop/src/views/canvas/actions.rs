use super::clip::{self, Clip, reading_order};
use super::hit::is_frame;
use super::index::Index;
use super::typing::natural_part;
use super::view::{CanvasView, Tool, task_of, title_of};
use super::words::Part;
use crate::files::{Ask as FileAsk, Pick};
use crate::shell::{Cmd, Shell};
use core_model::canvas::layout::{self, Align, Arrange, Axis};
use core_model::canvas::{
    Board, Draft, Edge, End, Info, Kind, Node, Side, TextAlign, TextSize, board::is_web_link, mind, svg, vouyboard,
};
use core_model::pages::Shelf;
use core_model::projects::Tint;
use core_model::{Actor, Id, Ref, RefKind, import};
use eframe::egui;
use geometry::Rect;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Room between a thing and the one that grows out of it.
const GROW: f64 = 80.0;

/// "Move object", "Move 3 objects".
pub fn label(what: &str, n: usize) -> String {
    if n == 1 { format!("{what} object") } else { format!("{what} {n} objects") }
}

/// The innermost frame that holds the middle of `place`.
pub fn frame_at(board: &Board, index: &Index, place: Rect, not: &[Id]) -> Option<Id> {
    let (x, y) = place.center();
    let frames = index.groups.iter().rev().filter_map(|id| board.node(id)).filter(|n| is_frame(n) && !n.locked);
    let fits = |n: &&Node| {
        let rect = n.rect();
        rect.has_point(x, y) && rect.width() * rect.height() > place.width() * place.height() && !not.contains(&n.id)
    };
    frames.into_iter().find(fits).map(|n| n.id.clone())
}

/// Things that were moved into a frame belong to it, and things that were
/// moved out of one do not any more. Nothing new comes into a locked frame.
pub fn settle_in_frames(draft: &mut Draft<'_>, ids: &[Id]) {
    let mut frames: Vec<Node> = draft.nodes().filter(|n| is_frame(n)).cloned().collect();
    frames.sort_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
    for id in ids {
        let Some(node) = draft.node(id).cloned() else { continue };
        let inside_group = node.group.as_ref().and_then(|g| draft.node(g)).is_some_and(|g| !is_frame(g));
        if inside_group || (node.is_topic() && node.topic_parent().is_some()) {
            continue;
        }
        let (x, y) = node.center();
        let mine = |frame: &&Node| {
            if frame.locked && node.group.as_ref() != Some(&frame.id) {
                return false;
            }
            let mut above = Some(frame.id.clone());
            let mut steps = 0;
            while let Some(at) = above.filter(|_| steps < 64) {
                if at == *id {
                    return false;
                }
                (above, steps) = (draft.node(&at).and_then(|n| n.group.clone()), steps + 1);
            }
            frame.rect().has_point(x, y) && frame.w * frame.h > node.w * node.h
        };
        let home = frames.iter().find(mine).map(|f| f.id.clone());
        if home != node.group {
            draft.update(id, |n| n.group = home);
        }
    }
}

/// How large a new object is. A sticky note begins low and gets as high as its
/// words.
pub fn new_size(kind: &Kind) -> (f64, f64) {
    let (w, h) = kind.default_size();
    if matches!(kind, Kind::Sticky { .. }) { (w, 72.0) } else { (w, h) }
}

impl CanvasView {
    pub(super) fn done_with_tool(&mut self) {
        if !self.keep_tool {
            self.tool = Tool::Select;
        }
    }

    pub(super) fn use_tool(&mut self, tool: Tool, keep: bool) {
        (self.tool, self.keep_tool) = (tool, keep);
        if tool != Tool::Select && tool != Tool::Hand {
            self.select(Vec::new());
        }
    }

    // Making things

    pub(super) fn make_with_tool(&mut self, shell: &mut Shell, at: (f64, f64), area: Option<Rect>) {
        let tool = self.tool;
        self.done_with_tool();
        self.make(shell, tool, at, area);
    }

    fn kind_for(&self, tool: Tool) -> Option<(Kind, Tint)> {
        let text = String::new();
        Some(match tool {
            Tool::Card => (Kind::Card { title: String::new(), text }, Tint::Neutral),
            Tool::Sticky => (Kind::Sticky { text }, self.defaults.sticky),
            Tool::Text => (Kind::Text { text, size: TextSize::Medium }, Tint::Neutral),
            Tool::Shape => (Kind::Shape { shape: self.defaults.shape, text, filled: true }, Tint::Neutral),
            Tool::Frame => (Kind::Group { title: "Frame".into() }, Tint::Neutral),
            _ => return None,
        })
    }

    /// Makes a new thing in the middle of `at` or as large as `area`, and
    /// starts typing in it.
    pub(super) fn make(&mut self, shell: &mut Shell, tool: Tool, at: (f64, f64), area: Option<Rect>) {
        if tool == Tool::Mind {
            return self.make_map(shell, at);
        }
        let Some((kind, tint)) = self.kind_for(tool) else { return };
        let (w, h) = new_size(&kind);
        let mut place = match area {
            Some(area) => {
                let least = if tool == Tool::Text { (40.0, 20.0) } else { (40.0, 40.0) };
                Rect::new(area.x0, area.y0, area.x1.max(area.x0 + least.0), area.y1.max(area.y0 + least.1))
            }
            None if tool == Tool::Text => Rect::new(at.0, at.1 - h / 2.0, at.0 + w, at.1 + h / 2.0),
            None => Rect::new(at.0 - w / 2.0, at.1 - h / 2.0, at.0 + w / 2.0, at.1 + h / 2.0),
        };
        if shell.config.canvas_grid && tool != Tool::Text {
            let (x, y) = (super::dragged::to_grid(place.x0), super::dragged::to_grid(place.y0));
            place = place.moved(x - place.x0, y - place.y0);
        }
        let name = format!("Add {}", super::view::kind_label(&kind).to_lowercase());
        let node = Node::new(kind, place.x0, place.y0).sized(place.width(), place.height()).tinted(tint);
        let id = self.add(shell, &name, node, None);
        if let Some(id) = id {
            self.type_in_new(shell, &id, area.is_none());
        }
    }

    /// Adds one thing, with a connector to it, and chooses it.
    pub(super) fn add(&mut self, shell: &mut Shell, label: &str, node: Node, edge: Option<Edge>) -> Option<Id> {
        let area = node.rect();
        let entered = self.entered.clone();
        let id = self.edit(shell, label, |d| {
            let is_frame = is_frame(&node);
            let id = d.put(node);
            if let Some(mut edge) = edge {
                edge.to = End::on(id.clone());
                d.put_edge(edge);
            }
            if is_frame {
                // What is already there moves into the new frame.
                let inside: Vec<Id> = d
                    .nodes()
                    .filter(|n| n.id != id && n.group.is_none() && !n.is_topic() && area.contains(n.rect()))
                    .map(|n| n.id.clone())
                    .collect();
                for member in inside {
                    d.update(&member, |n| n.group = Some(id.clone()));
                }
            }
            settle_in_frames(d, std::slice::from_ref(&id));
            if let Some(group) = entered.filter(|_| d.node(&id).is_some_and(|n| n.group.is_none())) {
                d.update(&id, |n| n.group = Some(group));
            }
            id
        })?;
        self.sync(shell);
        self.select(vec![id.clone()]);
        Some(id)
    }

    /// A new card on one side of a thing, connected to it.
    pub(super) fn grow_from(&mut self, shell: &mut Shell, from: &Id, side: Side) {
        let Some(node) = self.board(shell).and_then(|b| b.node(from)).cloned() else { return };
        let (kind, tint) = match &node.kind {
            Kind::Sticky { .. } => (Kind::Sticky { text: String::new() }, node.tint),
            Kind::Shape { shape, filled, .. } => {
                (Kind::Shape { shape: *shape, text: String::new(), filled: *filled }, node.tint)
            }
            _ => (Kind::Card { title: String::new(), text: String::new() }, Tint::Neutral),
        };
        let same = std::mem::discriminant(&kind) == std::mem::discriminant(&node.kind);
        let (w, h) = if same { (node.w, node.h) } else { new_size(&kind) };
        let (cx, cy) = node.center();
        let (x, y) = match side {
            Side::Left => (node.x - GROW - w, cy - h / 2.0),
            Side::Top => (cx - w / 2.0, node.y - GROW - h),
            Side::Bottom => (cx - w / 2.0, node.y + node.h + GROW),
            Side::Auto | Side::Right => (node.x + node.w + GROW, cy - h / 2.0),
        };
        let Some(board) = self.board_mut(shell) else { return };
        let place = layout::free_place(&board.edit(Actor::Human, ""), Rect::new(x, y, x + w, y + h), 24.0);
        let new = Node::new(kind, place.x0, place.y0).sized(w, h).tinted(tint);
        let edge = Edge::new(End::on(from.clone()), End::on(new.id.clone()));
        if let Some(id) = self.add(shell, "Add connected card", new, Some(edge)) {
            self.type_in_new(shell, &id, false);
            self.bring_into_view(shell, place);
        }
    }

    /// Makes what the tool makes without a pointer to say where.
    pub(super) fn make_in_view(&mut self, shell: &mut Shell) -> bool {
        let tool = self.tool;
        let size = if tool == Tool::Mind { Some((140.0, 40.0)) } else { None };
        let size = size.or_else(|| self.kind_for(tool).map(|(kind, _)| new_size(&kind)));
        let Some((w, h)) = size else { return false };
        let (x, y) = self.free_spot(shell, w, h);
        self.done_with_tool();
        self.make(shell, tool, (if tool == Tool::Text { x } else { x + w / 2.0 }, y + h / 2.0), None);
        self.bring_into_view(shell, Rect::new(x, y, x + w, y + h));
        true
    }

    /// Draws connectors from each chosen object to the next one.
    pub(super) fn connect_chosen(&mut self, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let known: HashSet<[&Id; 2]> = board
            .edges()
            .filter_map(|e| Some([e.from.node()?, e.to.node()?]))
            .flat_map(|[a, b]| [[a, b], [b, a]])
            .collect();
        let pairs = self.selected.windows(2).filter(|pair| !known.contains(&[&pair[0], &pair[1]]));
        let new: Vec<Edge> = pairs.map(|pair| Edge::new(End::on(pair[0].clone()), End::on(pair[1].clone()))).collect();
        if new.is_empty() {
            return shell.toasts.info("These are connected already.");
        }
        let made = new.iter().map(|e| e.id.clone()).collect();
        let done = self.edit(shell, "Connect", |d| new.into_iter().for_each(|edge| drop(d.put_edge(edge))));
        if done.is_some() {
            (self.selected, self.wires) = (Vec::new(), made);
        }
    }

    /// Where something without a place of its own goes: the middle of the
    /// view, or the nearest free spot.
    pub(super) fn free_spot(&mut self, shell: &mut Shell, w: f64, h: f64) -> (f64, f64) {
        let (x, y) = (self.bound_for().x, self.bound_for().y);
        let near = Rect::new(x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0);
        let Some(board) = self.board_mut(shell) else { return (near.x0, near.y0) };
        // Far enough from its neighbour that a connector between them is seen.
        let place = layout::free_place(&board.edit(Actor::Human, ""), near, 48.0);
        (place.x0, place.y0)
    }

    pub(super) fn add_link(&mut self, shell: &mut Shell, url: &str, at: Option<(f64, f64)>) -> bool {
        let Some(url) = web_address(url) else { return false };
        let kind = Kind::Link { url, title: String::new() };
        let (w, h) = kind.default_size();
        let (x, y) = at.unwrap_or_else(|| self.free_spot(shell, w, h));
        self.add(shell, "Add link", Node::new(kind, x, y), None).is_some()
    }

    pub(super) fn add_reference(&mut self, shell: &mut Shell, target: Ref, title: String, at: Option<(f64, f64)>) {
        let (w, h) = match target.kind {
            RefKind::Task => (252.0, 42.0),
            RefKind::Note | RefKind::Document => (252.0, 120.0),
            _ => (252.0, 84.0),
        };
        let kind = Kind::Item { target, title };
        let (x, y) = at.unwrap_or_else(|| self.free_spot(shell, w, h));
        self.add(shell, "Add reference", Node::new(kind, x, y).sized(w, h), None);
    }

    pub(super) fn ask_images(&mut self, shell: &mut Shell, at: Option<(f64, f64)>) {
        let Some(canvas) = self.id.clone() else { return };
        let at = at.unwrap_or((self.bound_for().x, self.bound_for().y));
        let ctx = shell.ctx.clone();
        let ask = FileAsk {
            pick: Pick::Files,
            title: "Add images".into(),
            types: Some(("Images", &["png", "jpg", "jpeg", "gif", "webp", "svg"])),
            name: String::new(),
        };
        shell.files.ask(&ctx, ask, move |shell, paths| add_files(shell, &canvas, &paths, at));
    }

    // Changing things

    /// Chosen things that are not locked. Says so when all of them are.
    pub(super) fn unlocked(&self, shell: &mut Shell) -> Vec<Id> {
        let Some(board) = self.board(shell) else { return Vec::new() };
        let (free, locked): (Vec<&Node>, Vec<&Node>) = self.chosen(board).partition(|n| !n.locked);
        let ids: Vec<Id> = free.iter().map(|n| n.id.clone()).collect();
        if ids.is_empty() && !locked.is_empty() {
            shell.toasts.info("This is locked. Unlock it to change it.");
        }
        ids
    }

    pub(super) fn update_nodes(&mut self, shell: &mut Shell, what: &str, change: impl Fn(&mut Node)) {
        let ids = self.unlocked(shell);
        if ids.is_empty() {
            return;
        }
        self.edit(shell, &label(what, ids.len()), |d| {
            for id in &ids {
                d.update(id, &change);
            }
        });
    }

    pub(super) fn update_wires(&mut self, shell: &mut Shell, change: impl Fn(&mut Edge)) {
        let wires = self.wires.clone();
        self.edit(shell, "Change connector", |d| {
            for id in &wires {
                d.update_edge(id, &change);
            }
        });
    }

    pub(super) fn paint(&mut self, shell: &mut Shell, tint: Tint) {
        let (ids, wires) = (self.unlocked(shell), self.wires.clone());
        if ids.is_empty() && wires.is_empty() {
            return;
        }
        let Some(board) = self.board(shell) else { return };
        // A color given to a topic goes down its branch.
        let all: Vec<Id> = ids.iter().flat_map(|id| self.index.branch_of(id)).collect();
        if board.node(ids.first().unwrap_or(&Id::new("k"))).is_some_and(|n| matches!(n.kind, Kind::Sticky { .. })) {
            self.defaults.sticky = tint;
        }
        self.edit(shell, "Change color", |d| {
            for id in &all {
                d.update(id, |n| n.tint = tint);
            }
            for id in &wires {
                d.update_edge(id, |e| e.tint = tint);
            }
        });
    }

    pub(super) fn set_text_size(&mut self, shell: &mut Shell, size: TextSize) {
        let ids = self.unlocked(shell);
        let ctx = shell.ctx.clone();
        self.edit(shell, "Change text size", |d| {
            for id in &ids {
                d.update(id, |n| {
                    if let Kind::Text { size: old, .. } = &mut n.kind {
                        let grow = size.points() / old.points();
                        *old = size;
                        super::typing::fit_plain(&ctx, n, grow);
                    }
                });
            }
        });
    }

    pub(super) fn set_text_align(&mut self, shell: &mut Shell, align: TextAlign) {
        let ids = self.unlocked(shell);
        self.edit(shell, "Align text", |d| {
            for id in &ids {
                d.update(id, |n| {
                    if can_align_text(&n.kind) {
                        // What is usual for the object is not written down.
                        n.align = None;
                        n.align = Some(align).filter(|a| *a != n.text_align());
                    }
                });
            }
        });
    }

    pub(super) fn nudge(&mut self, shell: &mut Shell, dx: f64, dy: f64) {
        let Some(board) = self.board(shell) else { return };
        let (ids, edges) = (self.movable(board), self.loose_wires(board));
        if ids.is_empty() && edges.is_empty() {
            drop(self.unlocked(shell));
            return;
        }
        let name = label("Move", self.selected.len() + edges.len());
        let chosen = self.selected.clone();
        self.edit_joined(shell, &name, Some("nudge"), |d| {
            super::tree::keep_places(d, &ids);
            layout::translate(d, &ids, dx, dy);
            settle_in_frames(d, &chosen);
            for edge in &edges {
                d.put_edge(super::drag::moved_edge(edge, (dx, dy)));
            }
        });
    }

    pub(super) fn remove_chosen(&mut self, shell: &mut Shell) {
        let nodes = if self.selected.is_empty() { Vec::new() } else { self.unlocked(shell) };
        let ids: Vec<Id> = nodes.into_iter().chain(self.wires.clone()).collect();
        self.remove(shell, &ids, "Delete");
    }

    /// Removes objects and connectors in one step. A removed topic leaves the
    /// topic above it chosen, so that the keyboard can go on from there.
    pub(super) fn remove(&mut self, shell: &mut Shell, ids: &[Id], what: &str) {
        if ids.is_empty() {
            return;
        }
        let up = self.board(shell).and_then(|board| match ids {
            [id] => board.node(id)?.topic_parent().cloned(),
            _ => None,
        });
        let wires = ids.iter().filter(|id| self.board(shell).is_some_and(|b| b.edge(id).is_some())).count();
        let name = if wires == ids.len() { "Delete connector".to_string() } else { label(what, ids.len()) };
        self.edit(shell, &name, |d| {
            let (nodes, edges): (Vec<Id>, Vec<Id>) = ids.iter().cloned().partition(|id| d.node(id).is_some());
            let mut maps: Vec<Id> = nodes.iter().filter_map(|id| mind::root_of(d, id)).collect();
            maps.sort();
            maps.dedup();
            d.remove_all(&nodes);
            edges.iter().for_each(|id| d.remove_edge(id));
            for map in &maps {
                mind::refresh(d, map);
            }
        });
        self.select(up.into_iter().collect());
        self.sync(shell);
    }

    pub(super) fn order(&mut self, shell: &mut Shell, front: bool) {
        let Some(board) = self.board(shell) else { return };
        let all = clip::whole(board, &self.index, &self.unlocked_quietly(board));
        let mut nodes: Vec<(Id, bool, f64)> =
            all.iter().filter_map(|id| board.node(id)).map(|n| (n.id.clone(), n.is_group(), n.z)).collect();
        // Groups stay below their members, so they go first in either direction.
        nodes.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)));
        let name = if front { "Bring to front" } else { "Send to back" };
        self.edit(shell, name, |d| {
            let start = if front { d.top() + 1.0 } else { d.bottom() - nodes.len() as f64 };
            for (at, (id, ..)) in nodes.iter().enumerate() {
                d.update(id, |n| n.z = start + at as f64);
            }
        });
    }

    fn unlocked_quietly(&self, board: &Board) -> Vec<Id> {
        self.chosen(board).filter(|n| !n.locked).map(|n| n.id.clone()).collect()
    }

    pub(super) fn group(&mut self, shell: &mut Shell) {
        let ids = self.unlocked(shell);
        if ids.len() < 2 {
            return;
        }
        let made = self.edit(shell, "Group", |d| layout::group(d, &ids, "")).flatten();
        if let Some(id) = made {
            self.select(vec![id]);
        }
    }

    pub(super) fn ungroup(&mut self, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let groups: Vec<Id> = self.chosen(board).filter(|n| n.is_group() && !n.locked).map(|n| n.id.clone()).collect();
        let members: Vec<Id> = groups.iter().flat_map(|g| board.members(g)).map(|n| n.id.clone()).collect();
        if groups.is_empty() {
            return;
        }
        self.edit(shell, "Ungroup", |d| groups.iter().for_each(|g| d.ungroup(g)));
        self.select(members);
    }

    pub(super) fn lock(&mut self, shell: &mut Shell, on: bool) {
        let ids = self.selected.clone();
        self.edit(shell, if on { "Lock" } else { "Unlock" }, |d| {
            for id in &ids {
                d.update(id, |n| n.locked = on);
            }
        });
    }

    pub(super) fn align(&mut self, shell: &mut Shell, to: Align) {
        let ids = self.unlocked(shell);
        self.edit(shell, "Align", |d| layout::align(d, &ids, to));
    }

    pub(super) fn distribute(&mut self, shell: &mut Shell, axis: Axis) {
        let ids = self.unlocked(shell);
        self.edit(shell, "Distribute", |d| layout::distribute(d, &ids, axis));
    }

    pub(super) fn arrange(&mut self, shell: &mut Shell, how: Arrange) {
        let ids = self.unlocked(shell);
        self.edit(shell, "Tidy up", |d| layout::arrange(d, &ids, how));
    }

    pub(super) fn duplicate(&mut self, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let clip = clip::take(board, &self.index, &self.selected, &self.wires);
        if clip.is_empty() {
            return;
        }
        let (nodes, edges) = clip.fresh(24.0, 24.0, Some(board));
        self.put_copies(shell, "Duplicate", nodes, edges);
    }

    /// Puts copies on the board and chooses them.
    pub(super) fn put_copies(&mut self, shell: &mut Shell, what: &str, nodes: Vec<Node>, edges: Vec<Edge>) {
        let on_nothing = |e: &&Edge| e.from.node().is_none() || e.to.node().is_none();
        let wires = edges.iter().filter(on_nothing).map(|e| e.id.clone()).collect();
        let name = label(what, nodes.len().max(1));
        if let Some(made) = self.edit(shell, &name, |d| clip::insert(d, nodes, edges)) {
            (self.selected, self.wires) = (made, wires);
        }
    }

    pub(super) fn select_all(&mut self, shell: &Shell) {
        let Some(board) = self.board(shell) else { return };
        let inside = |n: &&Node| match &self.entered {
            Some(group) => n.group.as_ref() == Some(group),
            None => n.group.as_ref().and_then(|g| board.node(g)).is_none_or(is_frame),
        };
        let fits = |n: &&Node| !self.index.hidden.contains(&n.id) && !n.locked;
        let ids = board.nodes().filter(fits).filter(inside).map(|n| n.id.clone()).collect();
        // Other connectors belong to the objects at their ends.
        let loose = board.edges().filter(|e| e.from.node().is_none() && e.to.node().is_none());
        let loose = loose.filter(|_| self.entered.is_none()).map(|e| e.id.clone()).collect();
        (self.selected, self.wires) = (ids, loose);
    }

    // Opening things

    /// Opens what an object stands for, or starts typing in it.
    pub(super) fn open_thing(&mut self, shell: &mut Shell, id: &Id, at: Option<(f64, f64)>) {
        let Some(board) = self.board(shell) else { return };
        if board.edge(id).is_some() {
            return self.type_in(shell, id, Part::Label, true);
        }
        let Some(node) = board.node(id).cloned() else { return };
        match &node.kind {
            Kind::Item { target, .. } => shell.open(target),
            Kind::Link { url, .. } if is_web_link(url) => shell.ctx.open_url(egui::OpenUrl::new_tab(url)),
            Kind::Image { .. } => self.fit(shell, Some(node.rect())),
            Kind::Ink { .. } => {}
            _ if node.locked => shell.toasts.info("This is locked. Unlock it to change it."),
            _ => {
                let level = self.index.level(&node.id);
                let part = natural_part(&shell.ctx, &node, at, level);
                match at {
                    Some(at) => self.type_at(shell, id, part, at),
                    None => self.type_in(shell, id, part, true),
                }
            }
        }
    }

    pub(super) fn check(&mut self, shell: &mut Shell, id: &Id) {
        let task = self.board(shell).and_then(|b| b.node(id)).and_then(task_of);
        if let Some(task) = task {
            crate::parts::toggle_done(shell, &task);
        }
    }

    // Leaving the canvas

    pub(super) fn make_tasks(&mut self, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let mut ids: Vec<Id> = Vec::new();
        for node in self.chosen(board) {
            let group = node.is_group();
            ids.extend(if group { board.members_deep(&node.id) } else { vec![node.id.clone()] });
        }
        let ids = reading_order(board, &ids);
        let Some(canvas) = self.id.clone() else { return };
        match shell.ws.tasks_from_nodes(&canvas, &ids, Actor::Human) {
            Ok(made) if made.is_empty() => shell.toasts.info("These already have tasks."),
            Ok(made) => {
                shell.inspector = true;
                let text = if made.len() == 1 { "Made a task".into() } else { format!("Made {} tasks", made.len()) };
                shell.offer_undo(text);
            }
            Err(problem) => shell.toasts.error(problem),
        }
    }

    pub(super) fn make_note(&mut self, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let ids = if self.is_choosing_nothing() { top_things(board) } else { self.selected.clone() };
        let (title, body) = as_note(board, &self.index, &ids);
        let project = board.info().project.clone();
        let id = shell.ws.pages.create(Shelf::Notes, "", &title, &body);
        shell.ws.pages.edit(&id, |p| p.project = project);
        let target = Ref::new(RefKind::Note, id);
        shell.toasts.offer(format!("Made the note \"{title}\""), "Open", Cmd::Open(target));
    }

    pub(super) fn copy(&mut self, shell: &mut Shell) {
        self.take_copy(shell);
    }

    /// False when nothing of what is chosen can be copied.
    fn take_copy(&mut self, shell: &mut Shell) -> bool {
        let Some(board) = self.board(shell) else { return false };
        let mut clip = clip::take(board, &self.index, &self.selected, &self.wires);
        if clip.is_empty() {
            if !self.wires.is_empty() {
                shell.toasts.info("A connector is copied together with the objects at its ends.");
            }
            return false;
        }
        if clip.text.is_empty() {
            clip.text = label("Copied", clip.nodes.len().max(1));
        }
        shell.ctx.copy_text(clip.text.clone());
        self.clip = clip;
        true
    }

    pub(super) fn copy_text(&mut self, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let ids = if self.selected.is_empty() { top_things(board) } else { self.selected.clone() };
        let text = clip::as_text(board, &self.index, &ids);
        if text.is_empty() {
            return shell.toasts.info("There is no text to copy.");
        }
        shell.ctx.copy_text(text);
        self.clip = Clip::default();
        shell.toasts.info("Copied as text.");
    }

    pub(super) fn cut(&mut self, shell: &mut Shell) {
        if self.take_copy(shell) {
            self.remove_chosen(shell);
        }
    }

    pub(super) fn export_svg(&mut self, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let only = (!self.selected.is_empty()).then_some(self.selected.as_slice());
        let picture = svg::draw(board, &svg::Options { dark: false, only, max_side: 8_192.0 });
        let name = format!("{}.svg", core_model::fsx::file_stem(&title_of(board.info())));
        save_as(shell, "Export as SVG", ("SVG picture", &["svg"]), name, picture.into_bytes());
    }

    /// The chosen objects as a canvas of their own.
    pub(super) fn export_chosen(&mut self, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let (nodes, edges) = clip::take(board, &self.index, &self.selected, &self.wires).fresh(0.0, 0.0, None);
        let title = title_of(board.info());
        let mut part = Board::new(Info::new(title.as_str()));
        let mut draft = part.edit(Actor::Human, "Export");
        clip::insert(&mut draft, nodes, edges);
        if draft.commit().is_err() {
            return shell.toasts.error("These objects could not be exported.");
        }
        let bytes = vouyboard::export(&part, &picture_in(shell.ws.attachments()));
        save_canvas(shell, &format!("{title}, part"), bytes);
    }

    pub(super) fn export_board(&mut self, shell: &mut Shell) {
        if let Some(id) = self.id.clone() {
            export_board(shell, &id);
        }
    }
}

/// Whether a person can choose where the lines of the text stand.
pub fn can_align_text(kind: &Kind) -> bool {
    matches!(kind, Kind::Card { .. } | Kind::Sticky { .. } | Kind::Text { .. } | Kind::Shape { .. })
}

/// Everything that is not inside something else.
fn top_things(board: &Board) -> Vec<Id> {
    board.nodes().filter(|n| n.topic_parent().is_none()).map(|n| n.id.clone()).collect()
}

/// A web address with its scheme, when `text` is one.
pub fn web_address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) || text.len() > 4_000 {
        return None;
    }
    if is_web_link(text) {
        let named = text.split_once(':').is_some_and(|(_, rest)| !rest.trim_matches('/').is_empty());
        return named.then(|| text.to_string());
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or("");
    let plain = host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !text.contains("://");
    let letters = host.chars().all(|c| c.is_alphanumeric() || ".-:".contains(c));
    // "3.14" and "v1.2" are no names of sites.
    let last = host.split(':').next().and_then(|h| h.rsplit('.').next()).unwrap_or("");
    let named = last.chars().count() > 1 && last.chars().all(char::is_alphabetic);
    let with = format!("https://{text}");
    (plain && letters && named && is_web_link(&with)).then_some(with)
}

/// A web address in text from another program. "notes.txt" is none there.
pub fn pasted_address(text: &str) -> Option<String> {
    let sure = |text: &str| text.contains(['/', ':']) || text.trim().starts_with("www.");
    web_address(text).filter(|_| sure(text))
}

fn save_as(
    shell: &mut Shell,
    title: &str,
    types: (&'static str, &'static [&'static str]),
    name: String,
    bytes: Vec<u8>,
) {
    let ctx = shell.ctx.clone();
    let ask = FileAsk { pick: Pick::Save, title: title.into(), types: Some(types), name };
    shell.files.ask(&ctx, ask, move |shell, paths| {
        let Some(path) = paths.first() else { return };
        match core_model::fsx::write_atomic(path, &bytes) {
            Ok(()) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                shell.toasts.info(format!("Saved \"{name}\"."));
            }
            Err(problem) => shell.toasts.error(format!("The file could not be saved: {problem}")),
        }
    });
}

fn picture_in(folder: PathBuf) -> impl Fn(&str) -> Option<vouyboard::Picture> {
    move |file| {
        let bytes = std::fs::read(folder.join(file)).ok()?;
        let media_type = import::image_type(&bytes)?.to_string();
        Some(vouyboard::Picture { bytes, media_type })
    }
}

fn save_canvas(shell: &mut Shell, title: &str, bytes: Vec<u8>) {
    let name = format!("{}.vouyboard.json", core_model::fsx::file_stem(title));
    save_as(shell, "Export canvas", ("Canvas", &["json"]), name, bytes);
}

pub fn export_board(shell: &mut Shell, id: &Id) {
    let picture = picture_in(shell.ws.attachments());
    let made = shell.ws.boards.peek(id, |b| (title_of(b.info()), vouyboard::export(b, &picture)));
    match made {
        Ok((title, bytes)) => save_canvas(shell, &title, bytes),
        Err(problem) => shell.toasts.error(problem),
    }
}

/// Puts image files on a board, side by side. Other files are named in a message.
pub fn add_files(shell: &mut Shell, canvas: &Id, paths: &[PathBuf], at: (f64, f64)) {
    let mut images = Vec::new();
    let mut refused = Vec::new();
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !is_image(path) {
            refused.push(name);
            continue;
        }
        match import::attachment(&mut shell.ws, path) {
            Ok(file) => {
                if has_words(path) {
                    shell.toasts.info(format!("The words in \"{name}\" cannot be shown."));
                }
                images.push((file, name));
            }
            Err(problem) => shell.toasts.error(problem),
        }
    }
    if !refused.is_empty() {
        let what =
            if refused.len() == 1 { format!("\"{}\" is", refused[0]) } else { format!("{} files are", refused.len()) };
        shell.toasts.info(format!("{what} not an image that can be shown here."));
    }
    place_images(shell, canvas, images, at);
}

fn is_image(path: &Path) -> bool {
    let mut head = vec![0; 4_096];
    let read = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head));
    read.is_ok_and(|n| import::image_type(&head[..n]).is_some())
}

/// Drawings are shown without their words, because no fonts are read for them.
fn has_words(path: &Path) -> bool {
    let is_drawing = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    is_drawing && std::fs::read(path).is_ok_and(|bytes| bytes.windows(5).any(|w| w == b"<text"))
}

/// Puts files from the attachments on a board and goes there.
pub fn place_images(shell: &mut Shell, canvas: &Id, images: Vec<(String, String)>, at: (f64, f64)) {
    if images.is_empty() {
        return;
    }
    let folder = shell.ws.attachments();
    let mut x = at.0;
    let nodes: Vec<Node> = images
        .into_iter()
        .map(|(file, alt)| {
            let [w, h] = super::pictures::size_of(&folder.join(&file)).unwrap_or([320, 220]).map(f64::from);
            let scale = (480.0 / w.max(h)).min(1.0);
            let (w, h) = ((w * scale).max(16.0), (h * scale).max(16.0));
            let node = Node::new(Kind::Image { file, alt }, x, at.1 - h / 2.0).sized(w, h);
            x += w + 24.0;
            node
        })
        .collect();
    let left = (x - 24.0 - at.0) / 2.0;
    let Some(board) = shell.ws.boards.get_mut(canvas) else { return };
    let name = if nodes.len() == 1 { "Add image" } else { "Add images" };
    let mut draft = board.edit(Actor::Human, name);
    let ids: Vec<Id> = nodes
        .into_iter()
        .map(|mut node| {
            node.x -= left;
            draft.put(node)
        })
        .collect();
    settle_in_frames(&mut draft, &ids);
    match draft.commit() {
        Ok(_) => shell.reveal = ids.into_iter().next(),
        Err(problem) => shell.toasts.error(problem.to_string()),
    }
}

/// A title and Markdown made from some objects.
fn as_note(board: &Board, index: &Index, ids: &[Id]) -> (String, String) {
    let mut all: Vec<Id> = Vec::new();
    for id in ids {
        match board.node(id) {
            Some(n) if n.is_group() => all.extend(board.members_deep(id)),
            _ => all.push(id.clone()),
        }
    }
    let below: HashSet<Id> = all
        .iter()
        .flat_map(|id| index.children.get(id).into_iter().flatten())
        .flat_map(|child| index.branch_of(child))
        .collect();
    all.retain(|id| !below.contains(id));
    let order = reading_order(board, &all);
    let title = match order.as_slice() {
        [only] => board.node(only).map(Node::title).filter(|t| !t.is_empty()),
        _ => None,
    };
    let title = title.unwrap_or_else(|| title_of(board.info()));
    let single = order.len() == 1;
    let parts = order.iter().filter_map(|id| board.node(id)).filter_map(|node| {
        let part = match &node.kind {
            Kind::Card { text, .. } if single => text.trim().to_string(),
            Kind::Card { title, text } => match (title.trim(), text.trim()) {
                ("", text) => text.to_string(),
                (title, text) => format!("## {title}\n\n{text}").trim_end().to_string(),
            },
            Kind::Topic { .. } => outline_list(&mind::to_outline(board, &node.id)),
            Kind::Item { target, title } => match target.kind {
                RefKind::Note | RefKind::Document => format!("[[{title}]]"),
                _ => title.clone(),
            },
            Kind::Link { url, title } => format!("[{}]({url})", if title.trim().is_empty() { url } else { title }),
            Kind::Image { file, alt } => format!("![{alt}]({})", import::attachment_link(file)),
            Kind::Ink { .. } | Kind::Group { .. } => String::new(),
            _ => node.all_text().trim().to_string(),
        };
        (!part.is_empty()).then_some(part)
    });
    (title, parts.collect::<Vec<_>>().join("\n\n"))
}

fn outline_list(outline: &str) -> String {
    let mut lines = outline.lines().filter(|l| !l.trim().is_empty());
    let Some(first) = lines.next() else { return String::new() };
    let title = first.trim_start_matches("# ");
    let title = title.strip_suffix(" #").unwrap_or(title);
    std::iter::once(format!("- {title}")).chain(lines.map(|l| format!("  {l}"))).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::canvas::Info;

    #[test]
    fn web_addresses_are_told_from_words() {
        assert_eq!(web_address(" https://a.org/x "), Some("https://a.org/x".into()));
        assert_eq!(web_address("example.org/page?a=1"), Some("https://example.org/page?a=1".into()));
        for text in ["hello", "two words.org", "javascript:alert(1)", "file:///etc", "a..", "", "ftp://x.org"] {
            assert_eq!(web_address(text), None, "{text}");
        }
    }

    #[test]
    fn a_note_from_objects_reads_like_a_page() {
        let mut board = Board::new(Info::new("Garden"));
        let mut d = board.edit(Actor::Human, "Fill");
        let card = |title: &str, text: &str| Kind::Card { title: title.into(), text: text.into() };
        let a = d.put(Node::new(card("Beds", "- four\n- wide"), 0.0, 0.0));
        let b = d.put(Node::new(Kind::Sticky { text: "Buy soil".into() }, 300.0, 0.0));
        let root = mind::create(&mut d, "Plants", 0.0, 600.0);
        mind::add_child(&mut d, &root, "Peas").unwrap();
        d.commit().unwrap();
        let mut index = Index::default();
        index.refresh(&board);
        let (title, body) = as_note(&board, &index, &[root, b, a.clone()]);
        assert_eq!(title, "Garden");
        assert_eq!(body, "## Beds\n\n- four\n- wide\n\nBuy soil\n\n- Plants\n  - Peas");
        assert_eq!(as_note(&board, &index, &[a]), ("Beds".into(), "- four\n- wide".into()));
    }

    #[test]
    fn things_belong_to_the_smallest_frame_around_them() {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let frame = |title: &str| Kind::Group { title: title.into() };
        let outer = d.put(Node::new(frame("Outer"), 0.0, 0.0).sized(1_000.0, 1_000.0));
        let inner = d.put(Node::new(frame("Inner"), 100.0, 100.0).sized(500.0, 500.0));
        let card = d.put(Node::new(Kind::Sticky { text: String::new() }, 200.0, 200.0));
        settle_in_frames(&mut d, &[inner.clone(), card.clone(), outer.clone()]);
        assert_eq!(d.node(&card).unwrap().group.as_ref(), Some(&inner));
        assert_eq!(d.node(&inner).unwrap().group.as_ref(), Some(&outer));
        assert_eq!(d.node(&outer).unwrap().group, None);
        d.update(&card, |n| n.x = 5_000.0);
        settle_in_frames(&mut d, std::slice::from_ref(&card));
        assert_eq!(d.node(&card).unwrap().group, None);
        d.commit().unwrap();
    }
}
