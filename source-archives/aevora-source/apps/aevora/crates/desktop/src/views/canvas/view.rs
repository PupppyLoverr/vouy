use super::camera::{Camera, Glide, Lens};
use super::clip::Clip;
use super::dialogs::Ask;
use super::drag::Gesture;
use super::dragged::Hint;
use super::hit::Hit;
use super::index::Index;
use super::live::Lives;
use super::marks::Glow;
use super::minimap::Minimap;
use super::names::Names;
use super::pen::Pen;
use super::pictures::Pictures;
use super::scene::{self, News, Overlay, Palette, Scene, in_view};
use super::search::Search;
use super::typing::Typing;
use super::words::Words;
use crate::fonts::{MEDIUM, Weight};
use crate::kit::{Field, IconBtn, Txt, empty, menu, right};
use crate::route::Route;
use crate::shell::{Cmd, Focus, Shell};
use crate::theme::theme;
use crate::views::{View, inspector_button};
use core_model::canvas::{Board, Change, Draft, Edge, Info, Kind, Node, ShapeKind, Tx};
use core_model::projects::Tint;
use core_model::{Actor, Id, Ref, RefKind};
use eframe::egui;
use egui::{Role, Sense, Stroke, Ui, WidgetInfo, vec2};
use geometry::Rect;

/// The keyboard belongs to the canvas while this has the focus.
pub const DESK: &str = "canvas desk";
/// After this many seconds without zooming, texts are laid out sharp again.
const SETTLE: f64 = 0.12;
const MOST_OPEN: usize = 8;

/// What the pointer does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Hand,
    Card,
    Sticky,
    Text,
    Shape,
    Connector,
    Pen,
    Eraser,
    Frame,
    Mind,
}

/// The look that new things get. It follows what was chosen last.
#[derive(Clone, Copy, Debug)]
pub struct Defaults {
    pub shape: ShapeKind,
    pub sticky: Tint,
    pub pen: Tint,
    pub width: f32,
}

impl Default for Defaults {
    fn default() -> Self {
        Self { shape: ShapeKind::Rounded, sticky: Tint::Yellow, pen: Tint::Neutral, width: 3.0 }
    }
}

/// One board on the screen. The same view shows every board, one at a time,
/// so that things can be copied from one to another.
#[derive(Default)]
pub struct CanvasView {
    pub(super) id: Option<Id>,
    /// The last step of the workspace that is older than this visit.
    since: u64,
    problem: Option<String>,
    pub(super) camera: Camera,
    glide: Option<Glide>,
    pub(super) lens: Option<Lens>,
    pub(super) index: Index,
    pub(super) overlay: Overlay,
    pub(super) lives: Lives,
    pub(super) words: Words,
    news: News,
    /// The canvas was drawn since it was opened.
    has_looked: bool,
    names: Names,
    pub(super) pictures: Pictures,
    text_zoom: f64,
    zoomed: f64,
    /// Chosen objects and connectors.
    pub(super) selected: Vec<Id>,
    pub(super) wires: Vec<Id>,
    /// The group whose members can be chosen one by one.
    pub(super) entered: Option<Id>,
    pub(super) hover: Option<Hit>,
    pub(super) tool: Tool,
    /// The tool stays after it was used.
    pub(super) keep_tool: bool,
    pub(super) defaults: Defaults,
    pub(super) gesture: Gesture,
    /// The button that started the gesture. The others do nothing until it is over.
    pub(super) held: Option<egui::PointerButton>,
    pub(super) hints: Vec<Hint>,
    pub(super) typing: Option<Typing>,
    pub(super) clip: Clip,
    pub(super) search: Option<Search>,
    pub(super) ask: Option<Ask>,
    /// The canvas position of the last right click.
    pub(super) menu_at: (f64, f64),
    /// Something that was brought into view and lights up once.
    pub(super) glow: Option<(Id, Glow)>,
    pub(super) minimap: bool,
    /// There are objects, but none where the view is.
    pub(super) lost: bool,
    /// Areas over the canvas that belong to bars.
    pub(super) floating: Vec<egui::Rect>,
    /// How large the bar over the selection was in the last frame.
    pub(super) bar_size: Option<egui::Vec2>,
    /// The title in the bar while it is typed.
    title: Option<String>,
    /// Boards from the one opened last to the one opened first.
    opened: Vec<Id>,
    pub(super) map: Minimap,
    /// Whether the pointer is over the canvas and not over a bar.
    over: bool,
    /// A field outside of the canvas had the keyboard in the last frame. The
    /// window takes it away with Escape before the canvas hears about the key.
    pub(super) field_had_keyboard: bool,
    /// Steps that made a text nobody wrote anything in. They are not done again.
    pub(super) empty_steps: Vec<Id>,
    /// Where the next paste goes when it was asked for in a menu.
    pub(super) paste_at: Option<(f64, f64)>,
    // Fields of the inspector while they are typed in.
    /// The object, which of its four numbers, and the text.
    pub(super) number: Option<(Id, usize, String)>,
    pub(super) address: Option<(Id, String)>,
    pub(super) tag: String,
}

impl CanvasView {
    pub(super) fn board<'a>(&self, shell: &'a Shell) -> Option<&'a Board> {
        shell.ws.boards.get(self.id.as_ref()?)
    }

    pub(super) fn board_mut<'a>(&self, shell: &'a mut Shell) -> Option<&'a mut Board> {
        shell.ws.boards.get_mut(self.id.as_ref()?)
    }

    /// Makes one step of the history. A refused step changes nothing and says why.
    pub(super) fn edit<R>(
        &mut self,
        shell: &mut Shell,
        label: &str,
        change: impl FnOnce(&mut Draft<'_>) -> R,
    ) -> Option<R> {
        self.edit_joined(shell, label, None, change)
    }

    pub(super) fn edit_joined<R>(
        &mut self,
        shell: &mut Shell,
        label: &str,
        join: Option<&'static str>,
        change: impl FnOnce(&mut Draft<'_>) -> R,
    ) -> Option<R> {
        let board = shell.ws.boards.get_mut(self.id.as_ref()?)?;
        let mut draft = board.edit(Actor::Human, label);
        if let Some(key) = join {
            draft = draft.merge_as(key);
        }
        let out = change(&mut draft);
        match draft.commit() {
            Ok(_) => Some(out),
            Err(problem) => {
                shell.toasts.error(refusal(&problem.reason));
                None
            }
        }
    }

    /// Shows what `change` would do, without doing it.
    pub(super) fn preview(&mut self, shell: &mut Shell, change: impl FnOnce(&mut Draft<'_>)) {
        let Some(board) = self.board_mut(shell) else { return };
        let mut draft = board.edit(Actor::Human, "");
        change(&mut draft);
        let moved = |n: &&Node| draft.board().node(&n.id).is_none_or(|old| !old.same_content(n));
        let nodes = draft.nodes().filter(moved).map(|n| (n.id.clone(), n.clone())).collect();
        drop(draft);
        self.overlay = Overlay { nodes, ..Overlay::default() };
        if let Some(board) = self.board(shell) {
            self.overlay.attach(board);
        }
    }

    // Opening

    fn enter(&mut self, shell: &mut Shell, id: &Id) {
        if self.id.as_ref() == Some(id) {
            return;
        }
        *self = Self {
            id: Some(id.clone()),
            since: shell.ws.last_step(),
            clip: std::mem::take(&mut self.clip),
            defaults: self.defaults,
            minimap: shell.ws.state(MINIMAP).is_some_and(|v| v == true),
            pictures: std::mem::take(&mut self.pictures),
            opened: std::mem::take(&mut self.opened),
            empty_steps: std::mem::take(&mut self.empty_steps),
            ..Self::default()
        };
        self.opened.retain(|o| o != id);
        self.opened.insert(0, id.clone());
        for old in self.opened.split_off(MOST_OPEN.min(self.opened.len())) {
            shell.ws.boards.close(&old, &shell.ws.writer);
        }
        if let Err(problem) = shell.ws.boards.open(id, &mut shell.ws.notices) {
            self.problem = Some(problem);
            return;
        }
        if shell.fresh.as_ref() == Some(id) {
            shell.fresh = None;
            self.title = Some(String::new());
            crate::kit::focus(&shell.ctx, title_id(), "");
        } else {
            shell.ctx.memory_mut(|m| m.request_focus(desk()));
        }
    }

    fn place_camera(&mut self, shell: &Shell, area: egui::Rect) {
        let Some(id) = &self.id else { return };
        let saved = shell.ws.state(&camera_key(id)).and_then(Camera::load);
        let content = self.board(shell).and_then(Board::content_bounds);
        self.camera = match (saved, content) {
            (Some(camera), _) => camera,
            (None, Some(all)) => Camera::fit(all, area, 1.0),
            (None, None) => Camera::default(),
        };
        self.text_zoom = self.camera.zoom;
    }

    // The camera

    /// Everything stays where it is when a panel opens or the window grows.
    fn hold_still(&mut self, moved: egui::Vec2) {
        self.camera = self.camera.panned(-moved);
        self.glide = self.glide.map(|glide| glide.panned(-moved));
    }

    pub(super) fn go_to(&mut self, shell: &Shell, camera: Camera) {
        if shell.ctx.global_style().animation_time == 0.0 {
            (self.camera, self.glide) = (camera, None);
        } else {
            let now = shell.ctx.input(|i| i.time);
            self.glide = Some(Glide::new(self.camera, camera, now));
        }
        shell.ctx.request_repaint();
    }

    pub(super) fn stop_glide(&mut self) {
        self.glide = None;
    }

    /// Where the camera is or is going to be.
    pub(super) fn bound_for(&self) -> Camera {
        self.glide.map_or(self.camera, |g| g.target())
    }

    pub(super) fn area(&self) -> egui::Rect {
        self.lens.map_or(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0)), |l| l.area)
    }

    pub(super) fn zoom_to(&mut self, shell: &Shell, zoom: f64) {
        let area = self.area();
        self.go_to(shell, self.bound_for().zoomed(zoom, area.center(), area));
    }

    pub(super) fn fit(&mut self, shell: &Shell, target: Option<Rect>) {
        let target = target.or_else(|| self.board(shell).and_then(Board::content_bounds));
        let camera = target.map_or(Camera::default(), |r| Camera::fit(r, self.area(), 1.0));
        self.go_to(shell, camera);
    }

    /// Moves the view only as much as is needed to see all of `target`.
    pub(super) fn bring_into_view(&mut self, shell: &Shell, target: Rect) {
        let (area, mut camera) = (self.area(), self.bound_for());
        let pad = 48.0 / camera.zoom;
        let view = Lens::new(camera, area.with_max_y(area.max.y - 88.0), 1.0).visible();
        let room = view.grow(-pad);
        if target.width() > room.width() || target.height() > room.height() {
            return self.fit(shell, Some(target));
        }
        let shift = |low: f64, high: f64, from: f64, to: f64| (low - from).min(0.0) + (high - to).max(0.0);
        let dx = shift(target.x0, target.x1, room.x0, room.x1);
        let dy = shift(target.y0, target.y1, room.y0, room.y1);
        if dx != 0.0 || dy != 0.0 {
            (camera.x, camera.y) = (camera.x + dx, camera.y + dy);
            self.go_to(shell, camera);
        }
    }

    /// Goes to an object, chooses it and lets it light up once.
    pub(super) fn reveal(&mut self, shell: &mut Shell, id: &Id) {
        let Some(board) = self.board(shell) else { return };
        let bounds = match (board.node(id), board.edge(id)) {
            (Some(node), _) => Some(node.rect()),
            (_, Some(edge)) => self.index.line(edge, |id| board.node(id)).map(|p| p.bounds()),
            _ => None,
        };
        let Some(bounds) = bounds else {
            return shell.toasts.info("That object does not exist any more.");
        };
        let is_edge = board.edge(id).is_some();
        self.open_up(shell, id);
        (self.selected, self.wires) = if is_edge { (vec![], vec![id.clone()]) } else { (vec![id.clone()], vec![]) };
        let zoom = self.bound_for().zoom.clamp(0.6, 1.5);
        let (x, y) = bounds.center();
        let shown = Lens::new(self.bound_for(), self.area(), 1.0).visible();
        if self.bound_for().zoom < 0.4 || !shown.contains(bounds) {
            self.go_to(shell, Camera { x, y, zoom });
        }
        self.glow = Some((id.clone(), Glow::start(shell.ctx.input(|i| i.time))));
    }

    /// Unfolds the topics above `id`, so that it can be seen.
    fn open_up(&mut self, shell: &mut Shell, id: &Id) {
        let Some(board) = self.board(shell).filter(|b| b.hidden().contains(id)) else { return };
        let above = |n: &Node| n.topic_parent().and_then(|p| board.node(p));
        let closed: Vec<Id> = std::iter::successors(board.node(id).and_then(above), |n| above(n))
            .take(200)
            .filter(|n| matches!(n.kind, Kind::Topic { collapsed: true, .. }))
            .map(|n| n.id.clone())
            .collect();
        self.edit(shell, "Unfold branch", |d| {
            for topic in &closed {
                core_model::canvas::mind::toggle(d, topic);
            }
        });
    }

    /// Drops everything that points at things that are gone.
    pub(super) fn sync(&mut self, shell: &Shell) {
        let Some(board) = self.board(shell) else { return };
        self.index.refresh(board);
        let hidden = &self.index.hidden;
        self.selected.retain(|id| board.node(id).is_some() && !hidden.contains(id));
        self.wires.retain(|id| board.edge(id).is_some());
        self.entered = self.entered.take().filter(|id| board.node(id).is_some());
        if let Some(typing) = &self.typing
            && board.node(&typing.id).is_none()
            && board.edge(&typing.id).is_none()
        {
            self.typing = None;
            self.overlay = Overlay::default();
        }
    }

    pub(super) fn chosen<'a>(&'a self, board: &'a Board) -> impl Iterator<Item = &'a Node> {
        self.selected.iter().filter_map(|id| board.node(id))
    }

    pub(super) fn only_node<'a>(&self, board: &'a Board) -> Option<&'a Node> {
        match (self.selected.as_slice(), self.wires.is_empty()) {
            ([id], true) => board.node(id),
            _ => None,
        }
    }

    pub(super) fn only_edge<'a>(&self, board: &'a Board) -> Option<&'a Edge> {
        match (self.wires.as_slice(), self.selected.is_empty()) {
            ([id], true) => board.edge(id),
            _ => None,
        }
    }

    pub(super) fn select(&mut self, ids: Vec<Id>) {
        (self.selected, self.wires) = (ids, Vec::new());
    }

    pub(super) fn is_over(&self) -> bool {
        self.over
    }

    pub(super) fn set_over(&mut self, over: bool) {
        self.over = over;
    }

    pub(super) fn is_choosing_nothing(&self) -> bool {
        self.selected.is_empty() && self.wires.is_empty()
    }

    // Drawing

    fn begin(&mut self, ui: &Ui, shell: &Shell) {
        let now = ui.input(|i| i.time);
        if let Some(glide) = self.glide {
            let (camera, arrived) = glide.at(now);
            self.camera = camera;
            if arrived {
                self.glide = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        if self.text_zoom != self.camera.zoom {
            let still = ui.style().animation_time == 0.0;
            // While zooming, texts are only laid out anew at every few steps.
            let step = 2.0_f64.powf((self.camera.zoom.log2() * 5.0).round() / 5.0);
            let last = self.lens.map_or(0.0, |l| l.zoom);
            if last != self.camera.zoom {
                self.zoomed = now;
            }
            if still || now - self.zoomed >= SETTLE {
                self.text_zoom = self.camera.zoom;
            } else {
                self.text_zoom = step;
                let wait = SETTLE - (now - self.zoomed) + 0.01;
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
            }
        }
        self.words.begin(ui.ctx());
        self.pictures.begin(ui.ctx(), shell.ws.attachments());
    }

    fn draw(&mut self, ui: &Ui, shell: &Shell) {
        let (Some(lens), Some(board)) = (self.lens, self.board(shell)) else { return };
        let painter = ui.painter().with_clip_rect(lens.area.intersect(ui.clip_rect()));
        painter.rect_filled(lens.area, 0, theme().board);
        painter.hline(lens.area.x_range(), lens.area.min.y + 0.5, Stroke::new(1.0, theme().line));
        let still = ui.style().animation_time == 0.0;
        let first = !std::mem::replace(&mut self.has_looked, true);
        let now = ui.input(|i| i.time);
        if let Some(wait) = self.news.hear(board, &self.index.marked, now, still, first) {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        let mut pen = Pen::new(painter, &lens);
        if shell.config.canvas_grid {
            scene::dots(&mut pen, self.camera);
        }
        let view = lens.visible();
        let nodes = in_view(board, &self.index, &self.overlay, view.grow(8.0 / lens.zoom));
        self.lost = nodes.is_empty() && !board.is_empty();
        let items = nodes.iter().filter_map(|n| match &n.kind {
            Kind::Item { target, title } => Some((target, title.as_str())),
            _ => None,
        });
        self.lives.refresh(shell, items);
        let lit = self.lit_wires(ui.ctx(), board);
        let mut scene = Scene {
            board,
            index: &self.index,
            overlay: &self.overlay,
            lens: &lens,
            lives: &self.lives,
            words: &mut self.words,
            pictures: &mut self.pictures,
            text_zoom: self.text_zoom,
            open: self.typing.as_ref().map(|t| (t.id.clone(), t.part)),
            chosen: self.wires.iter().collect(),
            lit,
            news: &self.news,
            theme: Palette::now(),
        };
        if board.is_empty() && self.typing.is_none() && self.gesture.is_idle() {
            let galley = Txt::new(EMPTY).faint().galley(ui, lens.area.width() - 40.0);
            pen.painter.galley(lens.area.center() - galley.size() / 2.0, galley, theme().faint);
        }
        scene.back(&mut pen, view, &nodes);
        scene.front(&mut pen, &nodes);
        self.pictures.start(ui.ctx());
        self.over(&mut pen, board, shell);
        pen.finish();
        let mut names = std::mem::take(&mut self.names);
        self.describe(ui, board, &nodes, &lens, &mut names);
        self.names = names;
    }

    fn publish(&self, shell: &mut Shell) {
        let typing = self.typing.as_ref().map(|t| vec![t.id.clone()]);
        shell.focus = Focus {
            canvas: self.id.clone(),
            visible: self.lens.map(|l| l.visible()),
            selected: self.selected.iter().chain(&self.wires).cloned().collect(),
            editing: typing.unwrap_or_else(|| self.gesture.holds()),
        };
        if let Some(id) = self.id.as_ref().filter(|_| self.gesture.is_idle() && self.glide.is_none()) {
            shell.ws.set_state(&camera_key(id), self.camera.save());
        }
    }

    // The bar

    fn title_field(&mut self, ui: &mut Ui, shell: &mut Shell, room: f32) {
        let Some(info) = self.board(shell).map(|b| b.info().clone()) else { return };
        let mut text = self.title.clone().unwrap_or_else(|| info.title.clone());
        let width = ui.fonts_mut(|f| {
            let shown = if text.is_empty() { "Untitled canvas".to_string() } else { text.clone() };
            f.layout_no_wrap(shown, TITLE_FONT.at(13.0), theme().text).size().x
        });
        let most = room.max(24.0);
        if width + 6.0 > most && self.title.is_none() {
            return self.short_title(ui, shell, &text, room);
        }
        let field = Field::new(TITLE, "Untitled canvas")
            .name("Title of the canvas")
            .font(TITLE_FONT.at(13.0))
            .width((width + 6.0).clamp(24.0, most))
            .bare();
        let row = ui.fonts_mut(|f| f.row_height(&TITLE_FONT.at(13.0)));
        let (room, _) = ui.allocate_exact_size(vec2((width + 6.0).clamp(24.0, most), 28.0), Sense::hover());
        let place = egui::Rect::from_center_size(room.center() + vec2(0.0, 0.5), vec2(room.width(), row));
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(TITLE).max_rect(place));
        let response = field.show(&mut child, &mut text);
        if response.changed() {
            text.truncate(text.floor_char_boundary(MOST_IN_TITLE));
            self.rename(shell, &text);
        }
        if response.has_focus() {
            self.title = Some(text);
        }
        if response.lost_focus() {
            self.title = None;
            shell.ctx.memory_mut(|m| m.request_focus(desk()));
        }
    }

    /// A title that is longer than its place, until it is clicked.
    fn short_title(&mut self, ui: &mut Ui, shell: &Shell, title: &str, room: f32) {
        if room < 40.0 {
            return;
        }
        let galley = Txt::control(title).galley(ui, room);
        let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 2.0, 28.0), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Title of the canvas, {title}")));
        ui.painter().galley(rect.left_center() - vec2(0.0, galley.size().y / 2.0), galley, theme().text);
        crate::kit::focus_ring(ui, &response, rect, 6);
        if response.on_hover_text(title).on_hover_cursor(egui::CursorIcon::Text).clicked() {
            self.ask_title(shell);
        }
    }

    pub(super) fn ask_title(&mut self, shell: &Shell) {
        let title = self.board(shell).map(|b| b.info().title.clone()).unwrap_or_default();
        crate::kit::focus(&shell.ctx, title_id(), &title);
        self.title = Some(title);
    }

    pub(super) fn rename(&mut self, shell: &mut Shell, title: &str) {
        let title = title.trim().to_string();
        self.edit_joined(shell, "Rename canvas", Some("title"), |d| d.info(|i| i.title = title));
    }

    /// Lets go of whatever the person is in the middle of, and keeps it.
    fn settle(&mut self, shell: &mut Shell) {
        self.finish_typing(shell);
        self.cancel_gesture();
        self.keep_fields(shell, true);
        self.title = None;
    }

    fn page(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Route::Canvas(id) = shell.route.clone() else { return };
        self.enter(shell, &id);
        if let Some(problem) = self.problem.clone() {
            if empty(ui, "warning", "This canvas could not be opened", &problem, Some(("restore", "Try again"))) {
                self.id = None;
            }
            return;
        }
        let area = ui.max_rect();
        match &self.lens {
            None => self.place_camera(shell, area),
            Some(old) if old.area != area => self.hold_still(area.center() - old.area.center()),
            Some(_) => {}
        }
        self.rescue_words(shell);
        self.sync(shell);
        self.keep_fields(shell, false);
        self.begin(ui, shell);
        self.lens = Some(Lens::new(self.camera, area, ui.pixels_per_point()));
        if let Some(target) = shell.reveal.take() {
            self.reveal(shell, &target);
        }
        self.keys(ui, shell);
        let response = ui.interact(area, desk(), Sense::click_and_drag());
        self.hold_keyboard(ui, &response);
        let before = self.selected.clone();
        self.pointer(ui, &response, shell);
        if shell.inspector && !self.selected.is_empty() && self.selected != before {
            // The inspector is about what was chosen last.
            (shell.peek, shell.peek_day) = (None, None);
        }
        self.sync(shell);
        self.lens = Some(Lens::new(self.camera, area, ui.pixels_per_point()));
        self.draw(ui, shell);
        self.typing_field(ui, shell);
        self.bars(ui, shell);
        self.context_menu(&response, shell);
        self.dialogs(shell);
        self.receive(ui, shell);
        self.sync(shell);
        self.publish(shell);
        self.field_had_keyboard = ui.memory(|m| m.focused()).is_some_and(|id| id != desk());
    }

    pub(super) fn can_redo(&self, board: &Board) -> bool {
        board.next_redo().is_some_and(|tx| !self.empty_steps.contains(&tx.id))
    }

    /// Whether the next step back or forward is not on the canvas, but a task
    /// that was changed from here or something that was deleted.
    pub(super) fn is_elsewhere(&self, shell: &Shell, redo: bool) -> bool {
        let Some(board) = self.board(shell) else { return true };
        let step = if redo { shell.ws.redo_step() } else { shell.ws.undo_step() };
        let Some((_, at)) = step.filter(|(number, _)| *number > self.since) else { return false };
        if !redo {
            return board.next_undo().is_none_or(|tx| tx.at <= at);
        }
        let next = board.next_redo().filter(|_| self.can_redo(board));
        next.map_or_else(|| board.next_undo().is_none_or(|tx| tx.at <= at), |tx| at <= tx.at)
    }

    fn step(&self, shell: &mut Shell, redo: bool) -> Option<Tx> {
        if redo && !self.board(shell).is_some_and(|b| self.can_redo(b)) {
            return None;
        }
        let board = self.board_mut(shell)?;
        if redo { board.redo() } else { board.undo() }
    }

    /// Whether `tx` left a text without words behind, which nobody can see, and
    /// the next step is about the same text.
    fn goes_on(&self, shell: &Shell, tx: &Tx, redo: bool) -> bool {
        let Some(board) = self.board(shell) else { return false };
        let next = if redo { board.next_redo() } else { board.next_undo() };
        let is_blank = |id: &&Id| board.node(id).is_some_and(super::typing::is_blank);
        let blank = tx.changes.iter().filter_map(changed_id).find(is_blank);
        blank.zip(next).is_some_and(|(id, next)| next.changes.iter().any(|c| changed_id(c) == Some(id)))
    }

    /// Selects what a step changed and makes sure that it can be seen.
    fn show_changed(&mut self, shell: &Shell, changed: Vec<Id>) {
        let Some(board) = self.board(shell) else { return };
        let (nodes, rest): (Vec<Id>, Vec<Id>) = changed.into_iter().partition(|id| board.node(id).is_some());
        let wires: Vec<Id> = rest.into_iter().filter(|id| board.edge(id).is_some()).collect();
        let area = board.bounds(&nodes);
        if !nodes.is_empty() || !wires.is_empty() {
            (self.selected, self.wires) = (nodes, wires);
        }
        let shown = self.lens.map(|l| l.visible());
        if let (Some(area), Some(shown)) = (area, shown)
            && !area.touches(shown)
        {
            self.bring_into_view(shell, area);
        }
    }
}

fn refusal(reason: &str) -> String {
    if reason.contains("position") {
        return "That is too far away. Nothing was changed.".into();
    }
    if reason.contains("text is longer") {
        return "This text is too long for one object. Nothing was changed.".into();
    }
    format!("That could not be done: {}.", reason.trim_end_matches('.'))
}

fn changed_id(change: &Change) -> Option<&Id> {
    match change {
        Change::Node { id, .. } | Change::Edge { id, .. } => Some(id),
        Change::Info { .. } => None,
    }
}

#[cfg(test)]
thread_local! {
    /// The time the last frame of the canvas took, in milliseconds.
    pub static OWN_TIME: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

/// How long this thread has worked, in milliseconds. Unlike the clock on the
/// wall it does not count the time in which other programs had the processor.
#[cfg(test)]
fn worked() -> f64 {
    static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    let start = *START;
    // The kernel brings the count up to date when a thread offers to wait.
    std::thread::yield_now();
    let spent = std::fs::read_to_string("/proc/thread-self/schedstat").ok();
    let spent = spent.and_then(|s| s.split(' ').next()?.parse::<f64>().ok());
    spent.map_or_else(|| start.elapsed().as_secs_f64() * 1000.0, |nanos| nanos / 1e6)
}

const TITLE: &str = "canvas title";
const TITLE_FONT: Weight = MEDIUM;
pub const EMPTY: &str = "Double click anywhere to write a card, or choose a tool below.";
/// The longest title a canvas can have, in bytes.
pub const MOST_IN_TITLE: usize = 500;
pub const MINIMAP: &str = "canvas.minimap";

fn title_id() -> egui::Id {
    Field::new(TITLE, "").id()
}

pub fn desk() -> egui::Id {
    egui::Id::unique(DESK)
}

pub fn object_id(id: &Id) -> egui::Id {
    egui::Id::unique(("canvas object", id.as_str()))
}

fn camera_key(id: &Id) -> String {
    format!("canvas.view.{id}")
}

pub fn kind_label(kind: &Kind) -> &'static str {
    match kind {
        Kind::Card { .. } => "Card",
        Kind::Sticky { .. } => "Sticky note",
        Kind::Text { .. } => "Text",
        Kind::Shape { .. } => "Shape",
        Kind::Image { .. } => "Image",
        Kind::Link { .. } => "Link",
        Kind::Item { target, .. } => target.kind.label(),
        Kind::Group { title } if title.trim().is_empty() => "Group",
        Kind::Group { .. } => "Frame",
        Kind::Topic { .. } => "Topic",
        Kind::Ink { .. } => "Drawing",
    }
}

pub fn title_of(info: &Info) -> String {
    if info.title.trim().is_empty() { "Untitled canvas".into() } else { info.title.clone() }
}

impl View for CanvasView {
    fn bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        if let Route::Canvas(id) = shell.route.clone() {
            self.enter(shell, &id);
        }
        let Some((id, objects)) = self.board(shell).map(|b| (b.info().id.clone(), b.len())) else { return };
        let room = ui.available_width();
        let finds = room > 276.0;
        let tools = if finds { 4.0 * 34.0 } else { 2.0 * 34.0 };
        ui.spacing_mut().item_spacing.x = 6.0;
        if room > 420.0 && way_back(ui) {
            shell.run(Cmd::Go(Route::Canvases));
        }
        let left = ui.available_width();
        self.title_field(ui, shell, left - tools - 4.0);
        let count = Txt::detail(super::live::count(objects, "object"));
        if objects > 0 && count.galley(ui, f32::INFINITY).size().x + tools + 20.0 < ui.available_width() {
            ui.add_space(4.0);
            count.show(ui);
        }
        right(ui, |ui| {
            let button = IconBtn::new("more", "More about this canvas").show(ui);
            menu(&button, 226.0, |ui| self.canvas_menu(ui, shell));
            inspector_button(ui, shell);
            if finds {
                if IconBtn::new("search", "Search this canvas").keys("Ctrl+F").show(ui).clicked() {
                    self.open_search(shell);
                }
                let target = Ref::new(RefKind::Canvas, id);
                let kept = shell.is_favorite(&target);
                let label = if kept { "Remove from favorites" } else { "Add to favorites" };
                if IconBtn::new("star", label).on(kept).show(ui).clicked() {
                    shell.set_favorite(&target, !kept);
                }
            }
        });
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        #[cfg(test)]
        let started = worked();
        self.page(ui, shell);
        #[cfg(test)]
        OWN_TIME.set(worked() - started);
    }

    fn come_in(&mut self, shell: &Shell, back: bool) -> bool {
        CanvasView::come_in(self, shell, back);
        true
    }

    fn has_inspector(&self, _shell: &Shell) -> bool {
        self.problem.is_none()
    }

    fn inspector_bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        self.inspect_bar(ui, shell);
    }

    fn inspector(&mut self, ui: &mut Ui, shell: &mut Shell) {
        if let Route::Canvas(id) = shell.route.clone() {
            self.enter(shell, &id);
        }
        self.rescue_words(shell);
        self.sync(shell);
        self.inspect(ui, shell);
    }

    fn undo(&mut self, shell: &mut Shell, redo: bool) -> bool {
        self.finish_typing(shell);
        if !self.gesture.is_idle() {
            // What is not done yet is taken back first.
            self.cancel_gesture();
            return true;
        }
        if self.is_elsewhere(shell, redo) {
            return false;
        }
        let mut changed = Vec::new();
        while let Some(tx) = self.step(shell, redo) {
            changed.extend(tx.changes.iter().filter_map(changed_id).cloned());
            if !self.goes_on(shell, &tx, redo) {
                break;
            }
        }
        if changed.is_empty() {
            shell.toasts.info(format!("There is nothing to {} on this canvas.", if redo { "redo" } else { "undo" }));
        }
        self.sync(shell);
        self.show_changed(shell, changed);
        true
    }

    fn leave(&mut self, shell: &mut Shell) {
        self.settle(shell);
        if let Some(id) = self.id.clone() {
            super::gallery::keep_sketch(shell, &id);
        }
        self.id = None;
        self.overlay = Overlay::default();
    }
}

/// The way to all canvases in front of the title.
fn way_back(ui: &mut Ui) -> bool {
    let words = Txt::control("Canvases").muted().galley(ui, 160.0);
    let (rect, response) = ui.allocate_exact_size(words.size() + vec2(4.0, 4.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, "All canvases"));
    let ink = if response.hovered() { theme().text } else { theme().muted };
    ui.painter().galley_with_override_text_color(rect.min + vec2(2.0, 2.0), words, ink);
    crate::kit::focus_ring(ui, &response, rect, 6);
    Txt::control("/").faint().show(ui);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The task a node stands for.
pub fn task_of(node: &Node) -> Option<Id> {
    match &node.kind {
        Kind::Item { target: Ref { kind: RefKind::Task, id }, .. } => Some(id.clone()),
        _ => None,
    }
}
