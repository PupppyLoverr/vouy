use super::clip::Clip;
use super::scene::{Overlay, Palette, label_style};
use super::view::CanvasView;
use super::words::{self, Part, Slot, Style};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::Id;
use core_model::canvas::{Board, Kind, Limits, Node, TextAlign, mind, route, svg};
use eframe::egui;
use egui::text::{CCursor, CCursorRange, CharIndex};
use egui::{Align, EventFilter, Frame, Key, Margin, Modifiers, TextEdit, Ui, UiBuilder, vec2};
use geometry::Rect;

/// A new text without a width of its own gets as wide as this.
const WIDEST: f64 = 560.0;
/// Below this size the canvas comes closer before a text is typed.
const SMALLEST: f64 = 9.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Start {
    All,
    End,
    At((f64, f64)),
}

/// The text that is being typed on the canvas.
pub struct Typing {
    pub id: Id,
    pub part: Part,
    text: String,
    /// What the board has, as far as this editor knows.
    known: String,
    /// The person wrote something, and that counts more than what others write.
    touched: bool,
    /// The object does not get lower than it was.
    least: f64,
    /// The object was made for this text, by this step.
    made: Option<Id>,
    /// The width follows the words.
    auto: bool,
    start: Option<Start>,
}

fn field(id: &Id, part: Part) -> egui::Id {
    egui::Id::unique(("canvas text", id.as_str(), part))
}

/// The text of an object that a click at `at` means.
pub fn natural_part(ctx: &egui::Context, node: &Node, at: Option<(f64, f64)>, level: usize) -> Part {
    match &node.kind {
        Kind::Group { .. } | Kind::Link { .. } => Part::Title,
        Kind::Card { title, text } => {
            let has_title = !title.trim().is_empty();
            if !has_title {
                return if text.trim().is_empty() { Part::Title } else { Part::Text };
            }
            let body = words::slot(ctx, node, Part::Text, level).map_or(0.0, |s| s.y);
            if at.is_some_and(|(_, y)| y > node.y + body - 3.0) { Part::Text } else { Part::Title }
        }
        _ => Part::Text,
    }
}

fn natural_size(ctx: &egui::Context, text: &str, style: &Style, most: f64) -> (f64, f64) {
    let width = (words::width(ctx, text, style).ceil() + 2.0).clamp(24.0, most);
    (width, words::height(ctx, text, style, width))
}

/// Changes the size of a plain text. The side its lines stand on stays in place.
fn resize_plain(node: &mut Node, (w, h): (f64, f64)) {
    let part = match node.text_align() {
        TextAlign::Left => 0.0,
        TextAlign::Center => 0.5,
        TextAlign::Right => 1.0,
    };
    node.x -= (w - node.w) * part;
    (node.w, node.h) = (w, h);
}

/// Gives a plain text its height again, and its width when it followed the words.
pub fn fit_plain(ctx: &egui::Context, node: &mut Node, grow: f64) {
    let Some(slot) = words::slot(ctx, node, Part::Text, 0) else { return };
    let text = node.kind.text().unwrap_or("").to_string();
    let small = Style { font: slot.style.font / grow, ..slot.style };
    if (words::width(ctx, &text, &small) - node.w).abs() < 4.0 {
        resize_plain(node, natural_size(ctx, &text, &slot.style, 4_000.0));
    } else {
        let width = (node.w * grow).max(24.0);
        resize_plain(node, (width, words::height(ctx, &text, &slot.style, width)));
    }
}

fn read(node: &Node, part: Part) -> &str {
    match (&node.kind, part) {
        (Kind::Card { title, .. }, Part::Title) => title,
        (kind, _) => kind.text().unwrap_or(""),
    }
}

fn write(node: &mut Node, part: Part, text: &str) {
    match (&mut node.kind, part) {
        (Kind::Card { title, .. }, Part::Title) => *title = text.to_string(),
        (kind, _) => {
            if let Some(old) = kind.text_mut() {
                *old = text.to_string();
            }
        }
    }
}

/// Whether nobody can see this, because it has no words.
pub fn is_blank(node: &Node) -> bool {
    let needs_words = matches!(node.kind, Kind::Text { .. } | Kind::Topic { .. });
    needs_words && node.kind.text().is_none_or(|t| t.trim().is_empty())
}

/// Makes room for the words of `node`.
pub fn grow(ctx: &egui::Context, node: &mut Node, least: f64, auto: bool) {
    // An object that can get taller never has its words closer together.
    let grows = matches!(node.kind, Kind::Card { .. } | Kind::Sticky { .. });
    let tall = grows.then(|| Node { h: Limits::SIZE, ..node.clone() });
    let Some(slot) = words::slot(ctx, tall.as_ref().unwrap_or(node), Part::Text, 0) else { return };
    let text = node.kind.text().unwrap_or("").to_string();
    let needed = words::height(ctx, &text, &slot.style, slot.width);
    match &node.kind {
        Kind::Card { .. } if text.trim().is_empty() => node.h = least.max(slot.y + 4.0),
        Kind::Card { .. } => node.h = least.max((slot.y + needed + words::PAD.1).ceil()),
        Kind::Sticky { .. } => node.h = least.max((needed + 2.0 * slot.y).ceil()),
        Kind::Text { .. } if auto => resize_plain(node, natural_size(ctx, &text, &slot.style, WIDEST)),
        Kind::Text { .. } => node.h = needed,
        Kind::Shape { shape, .. } => {
            let (shape, step) = (*shape, slot.style.line);
            let margins = svg::shape_margins(node.text_align());
            node.h = least;
            for _ in 0..200 {
                let most = ((node.h - 6.0) / step).floor().max(1.0);
                let width = (route::room(shape, node.w, node.h, most * step) - margins).max(8.0);
                if words::height(ctx, &text, &slot.style, width) <= most * step + 0.5 {
                    break;
                }
                node.h += step;
            }
        }
        _ => {}
    }
    node.h = node.h.min(Limits::SIZE);
}

fn is_exact(m: &Modifiers, shift: bool, command: bool) -> bool {
    m.shift == shift && m.command == command && !m.alt
}

/// Whether this key was pressed with exactly these modifiers. Takes it away then.
fn pressed(ui: &Ui, key: Key, shift: bool, command: bool) -> bool {
    ui.input_mut(|i| {
        let count = i.events.len();
        i.events.retain(|e| {
            !matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. }
                if *k == key && is_exact(modifiers, shift, command))
        });
        i.events.len() < count
    })
}

/// What a key means for the text as a whole.
#[derive(Clone, Copy, PartialEq)]
enum Leave {
    Done,
    /// On to the text of a card, or back to its title.
    Other(Part),
    Child,
}

impl CanvasView {
    /// Starts typing in a text that exists.
    pub(super) fn type_in(&mut self, shell: &mut Shell, id: &Id, part: Part, all: bool) {
        self.begin_typing(shell, id, part, if all { Start::All } else { Start::End }, None);
    }

    pub(super) fn type_at(&mut self, shell: &mut Shell, id: &Id, part: Part, at: (f64, f64)) {
        self.begin_typing(shell, id, part, Start::At(at), None);
    }

    /// Starts typing in something that was just made. A text or a topic that
    /// stays empty is taken away again.
    pub(super) fn type_in_new(&mut self, shell: &mut Shell, id: &Id, auto: bool) {
        let Some(board) = self.board(shell) else { return };
        let Some(node) = board.node(id) else { return };
        let part = natural_part(&shell.ctx, node, None, self.index.level(id));
        let made = board.next_undo().map(|tx| tx.id.clone());
        self.begin_typing(shell, id, part, Start::All, made);
        if let Some(typing) = &mut self.typing {
            typing.auto = auto;
        }
    }

    /// A click into the object that is being typed in, next to the field.
    pub(super) fn type_elsewhere(&mut self, shell: &mut Shell, pos: egui::Pos2) -> bool {
        let (Some(typing), Some(lens), Some(board)) = (&self.typing, self.lens, self.board(shell)) else {
            return false;
        };
        let Some(node) = self.overlay.node(board, &typing.id).filter(|n| lens.rect(n.rect()).contains(pos)) else {
            return false;
        };
        let (id, at) = (node.id.clone(), lens.world(pos));
        let is_card = matches!(node.kind, Kind::Card { .. });
        let body = words::slot(&shell.ctx, node, Part::Text, 0).map_or(0.0, |s| s.y);
        let part = match typing.part {
            _ if is_card && at.1 > node.y + body - 3.0 => Part::Text,
            _ if is_card => Part::Title,
            part => part,
        };
        if part == typing.part {
            // The field keeps the keyboard, and the cursor goes where the click was.
            let field = field(&id, part);
            shell.ctx.memory_mut(|m| m.request_focus(field));
            if let Some(typing) = &mut self.typing {
                typing.start = Some(Start::At(at));
            }
        } else {
            self.begin_typing(shell, &id, part, Start::At(at), None);
        }
        true
    }

    fn begin_typing(&mut self, shell: &mut Shell, id: &Id, part: Part, start: Start, made: Option<Id>) {
        self.finish_typing(shell);
        let Some(board) = self.board(shell) else { return };
        let (text, area, auto) = match (board.node(id), board.edge(id)) {
            (Some(node), _) if node.locked => return,
            (Some(node), _) => {
                let text = read(node, part).to_string();
                let slot = words::slot(&shell.ctx, node, part, self.index.level(id));
                let natural = slot.map_or(0.0, |s| words::width(&shell.ctx, &text, &s.style));
                let auto = matches!(node.kind, Kind::Text { .. }) && (natural + 2.0 - node.w).abs() < 4.0;
                (text, node.rect(), auto)
            }
            (_, Some(edge)) => {
                let Some(path) = self.index.line(edge, |id| board.node(id)) else { return };
                let (x, y) = path.midpoint();
                (edge.label.clone(), Rect::new(x - 60.0, y - 12.0, x + 60.0, y + 12.0), false)
            }
            _ => return,
        };
        self.select(Vec::new());
        if board.node(id).is_some() { &mut self.selected } else { &mut self.wires }.push(id.clone());
        let typing = Typing {
            id: id.clone(),
            part,
            known: text.clone(),
            touched: false,
            text,
            least: area.height(),
            made,
            auto,
            start: Some(start),
        };
        let font = self.text_slot(shell, &typing).map_or(14.0, |s| s.1.style.font);
        self.typing = Some(typing);
        self.overlay = Overlay::default();
        shell.ctx.memory_mut(|m| m.request_focus(field(id, part)));
        if font * self.bound_for().zoom < SMALLEST {
            let (x, y) = area.center();
            self.go_to(shell, super::camera::Camera { x, y, zoom: (14.0 / font).clamp(0.5, 1.0) });
        }
    }

    /// The upper left corner of the object and the place of the text in it.
    fn text_slot(&self, shell: &Shell, typing: &Typing) -> Option<((f64, f64), Slot)> {
        let board = self.board(shell)?;
        if let Some(node) = self.overlay.node(board, &typing.id) {
            let slot = words::slot(&shell.ctx, node, typing.part, self.index.level(&typing.id))?;
            return Some(((node.x, node.y), slot));
        }
        let edge = board.edge(&typing.id)?;
        let path = self.index.line(edge, |id| self.overlay.node(board, id))?;
        let (x, y) = path.midpoint();
        let style = label_style(&Palette::now(), edge.tint);
        let height = words::height(&shell.ctx, &typing.text, &style, svg::LABEL_WIDTH);
        let width = svg::LABEL_WIDTH;
        Some(((x - width / 2.0, y - height / 2.0), Slot { x: 0.0, y: 0.0, width, height, style }))
    }

    pub(super) fn typing_field(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(mut typing) = self.typing.take() else { return };
        self.follow_board(shell, &mut typing);
        let (Some(lens), Some((corner, slot))) = (self.lens, self.text_slot(shell, &typing)) else { return };
        let (id, part) = (typing.id.clone(), typing.part);
        let leave = self.leaving(ui, shell, &typing);
        let zoom = lens.zoom;
        let shown = Style { rich: false, ..slot.style };
        let at = lens.at(corner.0 + slot.x, corner.1 + slot.y);
        // One letter of room, so that a line that just fits is not broken.
        let more = if typing.auto { lens.size(shown.font) } else { 0.75 };
        let width = lens.size(slot.width) + more;
        let at = at - vec2(more * shown.align.to_factor(), 0.0);
        let place = egui::Rect::from_min_size(at, vec2(width, lens.size(slot.height.min(20_000.0)).max(8.0)));

        let field = field(&id, part);
        let is_new = typing.start.is_some();
        if let Some(start) = typing.start.take() {
            place_cursor(ui, field, &typing.text, start, &shown, &slot, corner, zoom);
        }
        let wrap = if typing.auto { f32::INFINITY } else { width };
        let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, _: f32| {
            let mut job = words::plain(text.as_str(), &shown, zoom);
            job.wrap.max_width = wrap;
            job.halign = shown.align;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let mut child = ui.new_child(UiBuilder::new().id_salt(field).max_rect(place));
        child.set_clip_rect(lens.area.intersect(ui.clip_rect()));
        child.visuals_mut().text_cursor.stroke.color = shown.color;
        let hint = hint(self.board(shell).and_then(|b| b.node(&id)), part);
        let hint_color = shown.color.gamma_multiply(0.42);
        let hint_font = shown.weight.at((shown.font * zoom) as f32);
        let behind = child.painter().add(egui::Shape::Noop);
        let output = TextEdit::multiline(&mut typing.text)
            .id(field)
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(width)
            .desired_rows(1)
            .align(egui::Align2([shown.align, Align::TOP]))
            .hint_text(egui::RichText::new(hint).font(hint_font).color(hint_color))
            .layouter(&mut layouter)
            .lock_focus(true)
            .show(&mut child);
        if part == Part::Label {
            // The line does not run through the words.
            let words = egui::Rect::from_min_size(output.galley_pos, output.galley.size());
            let back = words.expand2(vec2(lens.size(6.0), lens.size(2.0))).expand(1.0);
            child.painter().set(behind, egui::epaint::RectShape::filled(back, 6, theme().board));
        }
        let response = output.response.response;
        let name = format!("Text of {}", if part == Part::Label { "the connector" } else { "the object" });
        ui.ctx().accesskit_node_builder(field, |node| node.set_label(name));
        let filter = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
        ui.memory_mut(|m| m.set_focus_lock_filter(field, filter));

        if is_new {
            // The click that started this was not on the field, which lets the keyboard go then.
            response.request_focus();
        }
        if response.changed() && typing.text != typing.known {
            typing.touched = true;
            let most = self.room_for(shell, &typing);
            if typing.text.len() > most {
                typing.text.truncate(typing.text.floor_char_boundary(most));
                shell.toasts.info("This text cannot get any longer.");
            }
            self.put_text(shell, &mut typing);
        }
        let lost = !is_new && !response.has_focus() && ui.memory(|m| m.focused()) != Some(field);
        self.typing = Some(typing);
        match leave {
            None if lost => self.finish_typing(shell),
            None => {}
            Some(Leave::Other(part)) => self.begin_typing(shell, &id, part, Start::End, None),
            Some(leave) => {
                self.finish_typing(shell);
                self.take_keyboard(shell);
                if leave == Leave::Child {
                    self.add_topic(shell, &id, false);
                }
            }
        }
    }

    /// How long the text may get, in bytes. Both texts of a card count together.
    fn room_for(&self, shell: &Shell, typing: &Typing) -> usize {
        const LABEL: usize = 2_000;
        let node = self.board(shell).and_then(|b| b.node(&typing.id));
        node.map_or(LABEL, |n| (Limits::TEXT + read(n, typing.part).len()).saturating_sub(n.all_text().len()))
    }

    /// Somebody may have deleted what is being typed in.
    pub(super) fn rescue_words(&mut self, shell: &mut Shell) {
        let Some((typing, board)) = self.typing.as_ref().zip(self.board(shell)) else { return };
        if board.node(&typing.id).is_some() || board.edge(&typing.id).is_some() {
            return;
        }
        let mut message = "The text you were writing was deleted.".to_string();
        if typing.touched && !typing.text.trim().is_empty() {
            shell.ctx.copy_text(typing.text.clone());
            self.clip = Clip::default();
            message.push_str(" Your words are in the clipboard.");
        }
        shell.toasts.offer(message, "Undo", Cmd::Undo);
    }

    pub(super) fn take_keyboard(&self, shell: &Shell) {
        shell.ctx.memory_mut(|m| m.request_focus(super::view::desk()));
    }

    /// Keys that end the text. They are taken before the field sees them.
    fn leaving(&self, ui: &Ui, shell: &Shell, typing: &Typing) -> Option<Leave> {
        let node = self.board(shell).and_then(|b| b.node(&typing.id));
        let is_card = node.is_some_and(|n| matches!(n.kind, Kind::Card { .. }));
        let is_topic = node.is_some_and(Node::is_topic);
        let one_line = typing.part != Part::Text || is_topic;
        let done = if is_card && typing.part == Part::Title { Leave::Other(Part::Text) } else { Leave::Done };
        if pressed(ui, Key::Escape, false, false) || pressed(ui, Key::Enter, false, true) {
            return Some(Leave::Done);
        }
        if one_line && pressed(ui, Key::Enter, false, false) {
            return Some(done);
        }
        if pressed(ui, Key::Tab, false, false) {
            return Some(if is_topic { Leave::Child } else { done });
        }
        if pressed(ui, Key::Tab, true, false) {
            return Some(if is_card { Leave::Other(Part::Title) } else { Leave::Done });
        }
        None
    }

    /// Somebody else may have changed the same text. It is taken over when
    /// nothing was typed here yet, else what the person typed stays.
    fn follow_board(&mut self, shell: &Shell, typing: &mut Typing) {
        let Some(board) = self.board(shell) else { return };
        let now = match (board.node(&typing.id), board.edge(&typing.id)) {
            (Some(node), _) => read(node, typing.part),
            (_, Some(edge)) => &edge.label,
            _ => return,
        };
        if now != typing.known {
            typing.known = now.to_string();
            if !typing.touched {
                typing.text = now.to_string();
            }
        }
    }

    /// Writes what was typed. The words of a topic move its whole map, so they
    /// are only shown until the text is finished.
    fn put_text(&mut self, shell: &mut Shell, typing: &mut Typing) {
        let (id, part, text) = (typing.id.clone(), typing.part, typing.text.clone());
        let ctx = shell.ctx.clone();
        let node = self.board(shell).and_then(|b| b.node(&id)).cloned();
        match node {
            Some(node) if node.is_topic() => {
                let level = self.index.level(&id);
                self.preview(shell, |d| write_topic(&ctx, d, &id, &text, level));
            }
            Some(_) => {
                let (least, auto) = (typing.least, typing.auto);
                self.edit_joined(shell, "Edit text", Some("typing"), |d| {
                    d.update(&id, |n| {
                        write(n, part, &text);
                        grow(&ctx, n, least, auto);
                    });
                });
                typing.known = typing.text.clone();
            }
            None => {
                self.edit_joined(shell, "Edit label", Some("typing"), |d| d.update_edge(&id, |e| e.label = text));
                typing.known = typing.text.clone();
            }
        }
    }

    /// Gives a topic other words from outside the canvas.
    pub(super) fn write_topic(&mut self, shell: &mut Shell, id: &Id, text: &str) {
        let (ctx, level) = (shell.ctx.clone(), self.index.level(id));
        self.edit_joined(shell, "Edit text", Some("typing"), |d| write_topic(&ctx, d, id, text, level));
        self.sync(shell);
    }

    /// Ends typing and keeps the text. An empty text that was just made goes away.
    pub(super) fn finish_typing(&mut self, shell: &mut Shell) {
        let Some(mut typing) = self.typing.take() else { return };
        self.follow_board(shell, &mut typing);
        self.overlay = Overlay::default();
        let (id, ctx) = (typing.id.clone(), shell.ctx.clone());
        ctx.memory_mut(|m| m.surrender_focus(field(&id, typing.part)));
        let Some(node) = self.board(shell).and_then(|b| b.node(&id)).cloned() else {
            if typing.touched && typing.text != typing.known {
                self.put_text(shell, &mut typing);
            }
            return;
        };
        let is_blank = typing.text.trim().is_empty();
        let needs_words = matches!(node.kind, Kind::Text { .. } | Kind::Topic { .. });
        if is_blank && needs_words && typing.made.is_some() {
            let parent = node.topic_parent().cloned();
            if self.board(shell).and_then(Board::next_undo).map(|tx| &tx.id) == typing.made.as_ref() {
                self.board_mut(shell).and_then(Board::undo);
                self.empty_steps.extend(typing.made);
            } else {
                self.remove(shell, std::slice::from_ref(&id), "Delete");
            }
            self.sync(shell);
            return self.select(parent.into_iter().collect());
        }
        if is_blank && typing.touched && matches!(node.kind, Kind::Text { .. }) {
            return self.remove(shell, std::slice::from_ref(&id), "Delete");
        }
        if !typing.touched || typing.text == typing.known {
            return;
        }
        if !node.is_topic() {
            self.put_text(shell, &mut typing);
        } else {
            let (level, text) = (self.index.level(&id), typing.text.trim_end().to_string());
            self.edit(shell, "Edit text", |d| write_topic(&ctx, d, &id, &text, level));
            self.sync(shell);
        }
    }
}

fn write_topic(ctx: &egui::Context, d: &mut core_model::canvas::Draft<'_>, id: &Id, text: &str, level: usize) {
    d.update(id, |n| {
        write(n, Part::Text, text);
        let (w, h) = words::topic_size(ctx, n.kind.text().unwrap_or(""), level);
        let (x, y) = n.center();
        // The side that faces the topic above stays where it is.
        let left = matches!(n.kind, Kind::Topic { left: true, .. });
        n.x = match (n.topic_parent().is_some(), left) {
            (false, _) => x - w / 2.0,
            (true, true) => n.x + n.w - w,
            (true, false) => n.x,
        };
        (n.y, n.w, n.h) = (y - h / 2.0, w, h);
    });
    mind::refresh(d, id);
}

fn hint(node: Option<&Node>, part: Part) -> &'static str {
    match (node.map(|n| &n.kind), part) {
        (Some(Kind::Card { .. }), Part::Title) => "Title",
        (Some(Kind::Group { .. }), _) => "Name",
        (Some(Kind::Topic { .. }), _) => "Topic",
        (Some(Kind::Shape { .. }), _) => "",
        (_, Part::Label) => "Label",
        _ => "Write something",
    }
}

#[expect(clippy::too_many_arguments, reason = "everything that decides where a letter is")]
fn place_cursor(
    ui: &Ui,
    field: egui::Id,
    text: &str,
    start: Start,
    style: &Style,
    slot: &Slot,
    corner: (f64, f64),
    zoom: f64,
) {
    let end = CCursor::new(CharIndex(text.chars().count()));
    let range = match start {
        Start::All => CCursorRange::two(CCursor::new(CharIndex(0)), end),
        Start::End => CCursorRange::one(end),
        Start::At((x, y)) => {
            let block = words::lay(ui.ctx(), text, style, slot.width, usize::MAX, zoom);
            let at = vec2(((x - corner.0 - slot.anchor()) * zoom) as f32, ((y - corner.1 - slot.y) * zoom) as f32);
            CCursorRange::one(block.galley.cursor_from_pos(at))
        }
    };
    let mut state = TextEdit::load_state(ui.ctx(), field).unwrap_or_default();
    state.cursor.set_char_range(Some(range));
    state.store(ui.ctx(), field);
}
