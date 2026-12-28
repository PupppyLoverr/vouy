use super::actions;
use super::buffer::{Change, Kind as Undo, Sel};
use super::doc::Doc;
use super::highlight::{Kind, Look};
use super::images::{Images, Place};
use super::layout::{self, Column, Laid, Paper, Seen, Shape};
use crate::kit::start_over;
use crate::theme::theme;
use core_model::history;
use core_model::projects::Tint;
use eframe::egui;
use egui::text::{CCursor, CharIndex, LayoutJob};
use egui::{
    ColorImage, Event, EventFilter, Galley, Id, ImeEvent, Key, Modifiers, PointerButton, Pos2, Rect, Response, Sense,
    Ui, Vec2, pos2, vec2,
};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long one frame may spend on lines that cannot be seen.
const SPARE: Duration = Duration::from_millis(3);

/// Text that an input method is still working on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composing {
    pub text: String,
    /// The part that is being chosen, in characters.
    pub active: Option<Range<usize>>,
}

/// Where a click on a link leads.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    pub look: Look,
    pub to: String,
}

/// What happened in one frame.
#[derive(Default)]
pub struct Happened {
    pub changed: bool,
    /// Something was typed, which may open a menu.
    pub typed: bool,
    /// How far the text moved because the height of lines above became known.
    pub shift: f32,
    pub goal: Option<Goal>,
    pub picture: Option<Arc<ColorImage>>,
    /// Undo was asked for, or redo when it is true.
    pub undo: Option<bool>,
    /// The cursor went up from the first row.
    pub above: bool,
    /// The arrow went down at the end of the text.
    pub below: bool,
}

/// The room for a text that has something else right under it.
pub const TIGHT: f32 = 60.0;

/// What the editor needs from the page around it.
pub struct Around<'a> {
    pub images: &'a mut Images,
    pub place: &'a Place,
    pub found: &'a [Range<usize>],
    pub found_at: Option<usize>,
    /// The height of the window that is left for the text.
    pub room: f32,
}

/// Edits one page. Draws only the lines that can be seen.
pub struct Editor {
    pub doc: Doc,
    pub id: Id,
    pub(super) paper: Paper,
    pub(super) tops: Vec<f32>,
    /// The end and the columns of the tables by their first line, and the text
    /// and width this is for.
    tables: BTreeMap<usize, (usize, Vec<Column>)>,
    tables_of: (u64, f32),
    pub(super) visible: Range<usize>,
    /// The first line that is in the window as a whole.
    first: usize,
    /// The next line whose height is still a guess.
    next: usize,
    wish: Option<f32>,
    /// The cursor is at the end of a wrapped row, not at the start of the next.
    pub(super) row_end: bool,
    pub(super) composing: Option<Composing>,
    /// Where the marks were shown when the pointer went down, so that nothing
    /// moves under it.
    held: Option<Vec<usize>>,
    on_link: Option<Goal>,
    follow: bool,
    seek: Option<usize>,
    clicked: bool,
    pub(super) focused: bool,
    /// Where the cursor was drawn, on the screen.
    pub caret: Option<Rect>,
    /// The part of the selection that can be seen.
    pub marked: Option<Rect>,
    /// This is an earlier text, which can only be read.
    pub(super) earlier: Option<Earlier>,
    /// Words that were selected for the person, to type over them.
    pub(super) offered: Option<Sel>,
    /// Where the text started on the screen.
    pub(super) origin: Pos2,
}

/// What an earlier version changed, and the tint of who wrote it.
pub struct Earlier {
    pub changes: Vec<(Range<usize>, history::Change)>,
    pub tint: Tint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Go {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    Home,
    End,
    Top,
    Bottom,
    PageUp,
    PageDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Go(Go, bool),
    Backspace(bool),
    Delete(bool),
    Enter,
    SoftEnter,
    Tick,
    Indent,
    Outdent,
    All,
    Look(Look),
    Link,
    Heading(u8),
    Undo(bool),
    Drop,
}

fn act_of(key: Key, m: Modifiers) -> Option<Act> {
    let mac = cfg!(target_os = "macos");
    let word = if mac { m.alt } else { m.ctrl };
    let line = mac && m.command;
    let go = |go| Some(Act::Go(go, m.shift));
    if m.command && m.alt {
        return match key {
            Key::Num1 => Some(Act::Heading(1)),
            Key::Num2 => Some(Act::Heading(2)),
            Key::Num3 => Some(Act::Heading(3)),
            _ => None,
        };
    }
    if m.alt && !mac {
        return None;
    }
    match key {
        Key::ArrowLeft if line => go(Go::Home),
        Key::ArrowRight if line => go(Go::End),
        Key::ArrowUp if line => go(Go::Top),
        Key::ArrowDown if line => go(Go::Bottom),
        Key::ArrowLeft => go(if word { Go::WordLeft } else { Go::Left }),
        Key::ArrowRight => go(if word { Go::WordRight } else { Go::Right }),
        Key::ArrowUp => go(Go::Up),
        Key::ArrowDown => go(Go::Down),
        Key::Home => go(if m.command { Go::Top } else { Go::Home }),
        Key::End => go(if m.command { Go::Bottom } else { Go::End }),
        Key::PageUp => go(Go::PageUp),
        Key::PageDown => go(Go::PageDown),
        Key::Backspace => Some(Act::Backspace(word)),
        Key::Delete if !m.shift => Some(Act::Delete(word)),
        Key::Enter if m.command => Some(Act::Tick),
        Key::Enter if m.shift => Some(Act::SoftEnter),
        Key::Enter => Some(Act::Enter),
        Key::Tab if m.command => None,
        Key::Tab => Some(if m.shift { Act::Outdent } else { Act::Indent }),
        Key::Escape => Some(Act::Drop),
        Key::A if m.command && !m.shift => Some(Act::All),
        Key::Z if m.command => Some(Act::Undo(m.shift)),
        Key::Y if m.command => Some(Act::Undo(true)),
        Key::B if m.command && !m.shift => Some(Act::Look(Look::Strong)),
        Key::I if m.command && !m.shift => Some(Act::Look(Look::Emphasis)),
        Key::X if m.command && m.shift => Some(Act::Look(Look::Strike)),
        Key::K if m.command && m.shift => Some(Act::Link),
        Key::Backtick if m.command => Some(Act::Look(Look::Code)),
        _ => None,
    }
}

/// Whether the editor takes an event from the rest of the app.
pub(super) fn takes(event: &Event) -> bool {
    match event {
        Event::Text(text) => !text.is_empty() && !matches!(text.as_str(), "\n" | "\r"),
        Event::Copy | Event::Cut | Event::Paste(_) | Event::PasteImage(_) | Event::Ime(_) => true,
        Event::Key { key, pressed: true, modifiers, .. } => act_of(*key, *modifiers).is_some(),
        _ => false,
    }
}

/// Splits off what was typed after the keys of one frame that a menu may want,
/// so that the menu sees them after the letters before them.
pub fn split_typing(events: &mut Vec<Event>) -> Vec<Event> {
    let is_key = |event: &Event| {
        matches!(event, Event::Key { key, pressed: true, modifiers, .. }
        if act_of(*key, *modifiers).is_some())
    };
    let letters = events.iter().position(|event| matches!(event, Event::Text(_)));
    let key = letters.and_then(|from| events[from..].iter().position(is_key).map(|at| from + at));
    key.map_or_else(Vec::new, |at| {
        let (later, now) = events.split_off(at).into_iter().partition(takes);
        events.extend::<Vec<Event>>(now);
        later
    })
}

impl Editor {
    pub fn new(id: Id, text: &str) -> Self {
        let paper = Paper { width: 0.0, hang: 0.0, theme: theme(), points: 0.0 };
        Self {
            doc: Doc::new(text),
            id,
            paper,
            tops: Vec::new(),
            tables: BTreeMap::new(),
            tables_of: (0, 0.0),
            visible: 0..0,
            first: 0,
            next: 0,
            wish: None,
            row_end: false,
            composing: None,
            held: None,
            on_link: None,
            follow: false,
            seek: None,
            clicked: false,
            focused: false,
            caret: None,
            marked: None,
            earlier: None,
            offered: None,
            origin: Pos2::ZERO,
        }
    }

    pub fn is_composing(&self) -> bool {
        self.composing.is_some()
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether a selection is being made with the pointer.
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    /// For a click on something above the text: the text would give the keyboard
    /// away again when it sees that click.
    pub fn focus_after_click(&mut self, ctx: &egui::Context) {
        self.clicked = true;
        ctx.request_repaint();
    }

    pub fn focus(&mut self, ctx: &egui::Context) {
        ctx.memory_mut(|m| m.request_focus(self.id));
    }

    pub fn select(&mut self, sel: Sel) {
        self.doc.pause();
        self.doc.sel = sel;
        self.after_move();
    }

    fn after_move(&mut self) {
        (self.wish, self.row_end, self.follow) = (None, false, true);
    }

    pub fn select_all(&mut self) {
        self.select(Sel { anchor: 0, head: self.doc.buffer().len() });
        self.follow = false;
    }

    /// Brings a place to the top of the window.
    pub fn go_to(&mut self, at: usize) {
        self.seek = Some(at);
    }

    pub fn apply(&mut self, change: &Change, now: f64) {
        self.edit(change, Undo::Other, now);
    }

    fn edit(&mut self, change: &Change, kind: Undo, now: f64) {
        let chosen_here = !change.sel.is_empty() && (self.doc.sel.is_empty() || change.edits.is_empty());
        self.doc.apply(change, kind, now);
        self.offered = chosen_here.then_some(self.doc.sel);
        self.after_move();
    }

    pub fn step(&mut self, redo: bool) -> bool {
        let done = self.doc.step(redo);
        if done {
            self.after_move();
        }
        done
    }

    /// Writes what was typed but is not in the text yet, before the page or the
    /// cursor goes.
    pub fn settle(&mut self, events: Vec<Event>, now: f64) {
        if let Some(composing) = self.composing.take() {
            self.write(&composing.text, Undo::Type, now);
        }
        for event in events {
            match event {
                Event::Text(text) => self.write(&text, Undo::Type, now),
                Event::Paste(text) => self.write(&clean(&text), Undo::Other, now),
                Event::Key { key, modifiers, .. } => {
                    if let Some(change) = act_of(key, modifiers).and_then(|act| self.change_of(act)) {
                        self.edit(&change, Undo::Other, now);
                    }
                }
                _ => {}
            }
        }
    }

    // Layout

    /// The places in a line where marks have to show.
    fn seen(&self, line: usize, columns: &[Column]) -> Seen {
        let (start, end) = (self.doc.buffer().start(line), self.doc.buffer().end(line));
        let here = [self.doc.sel.anchor, self.doc.sel.head];
        let points: &[usize] = match &self.held {
            Some(held) => held,
            None if self.focused => &here,
            None => &[],
        };
        let points = if self.earlier.is_some() { &[] } else { points };
        let points = points.iter().filter(|at| start <= **at && **at <= end).map(|at| at - start).collect();
        let head = self.doc.sel.head;
        let composing = self.composing.as_ref().filter(|_| start <= head && head <= end);
        let composing = composing.map(|c| (head - start, c.text.clone()));
        Seen { points, composing, columns: columns.to_vec() }
    }

    /// Lays a line out when that was not done yet or it shows other marks now.
    fn ensure(&mut self, ui: &Ui, line: usize, columns: &[Column], images: &Images) {
        let seen = self.seen(line, columns);
        if self.doc.shapes[line].measured && self.doc.shapes[line].laid.as_ref().is_some_and(|l| !l.is_stale(&seen)) {
            if let Some(laid) = &mut self.doc.shapes[line].laid {
                laid.seen = seen;
            }
            return;
        }
        let mut laid = layout::lay(&self.doc, line, seen, &self.paper, &|address| images.size(address).is_some());
        if let Some(earlier) = &self.earlier {
            let (t, start, end) = (theme(), self.doc.buffer().start(line), self.doc.buffer().end(line));
            for (range, change) in earlier.changes.iter().filter(|(range, _)| range.start < end && start < range.end) {
                let gone = *change == history::Change::Removed;
                let color = if gone { t.faint } else { t.tint(earlier.tint).text };
                laid.recolor(&(range.start.max(start) - start..range.end.min(end) - start), color, gone);
            }
        }
        let height = self.height_of(ui, line, &laid, images);
        self.doc.shapes[line] = Shape { height, measured: true, laid: Some(Box::new(laid)) };
    }

    fn height_of(&self, ui: &Ui, line: usize, laid: &Laid, images: &Images) -> f32 {
        if self.doc.line(line).kind == Kind::RowRule && laid.seen.points.is_empty() {
            return layout::RULE;
        }
        let high = |part: &Laid| laid.above + galley(ui, &part.job).size().y + laid.below;
        let words = if laid.bare { 0.0 } else { laid.parts().map(high).fold(0.0, f32::max) };
        let picture = laid.image.as_ref().and_then(|mark| images.size(&self.doc.buffer().line(line)[mark.to.clone()]));
        let picture = picture.map_or(0.0, |size| layout::fit(size, self.paper.width - laid.x).y + 16.0);
        words + picture
    }

    pub(super) fn laid(&self, line: usize) -> Option<&Laid> {
        self.doc.shapes.get(line)?.laid.as_deref()
    }

    /// Where the columns of the table are that a line belongs to.
    fn columns(&mut self, ui: &Ui, line: usize) -> Vec<Column> {
        if self.doc.line(line).kind != Kind::Row {
            return Vec::new();
        }
        let now = (self.doc.version, self.paper.width);
        if self.tables_of != now {
            (self.tables_of, self.tables) = (now, BTreeMap::new());
        }
        if let Some((_, (end, columns))) = self.tables.range(..=line).next_back()
            && line < *end
        {
            return columns.clone();
        }
        let table = layout::table_of(&self.doc, line);
        let width = self.paper.width - layout::left_of(self.doc.line(line));
        let measure = |job: &LayoutJob| galley(ui, job).size().x;
        let columns = layout::columns(&self.doc, table.clone(), width, &self.paper.theme, &measure);
        self.tables.insert(table.start, (table.end, columns.clone()));
        columns
    }

    fn ensure_one(&mut self, ui: &Ui, line: usize, images: &Images) {
        let columns = self.columns(ui, line);
        self.ensure(ui, line, &columns, images);
    }

    fn stack(&mut self) {
        self.tops.clear();
        self.tops.push(0.0);
        let mut top = 0.0;
        for i in 0..self.doc.shapes.len() {
            if self.doc.shapes[i].height == 0.0 && !self.doc.shapes[i].measured {
                self.doc.shapes[i].height = layout::guess(&self.doc, i, self.paper.width, &self.paper.theme);
            }
            top += self.doc.shapes[i].height;
            self.tops.push(top);
        }
    }

    pub(super) fn line_at_y(&self, y: f32) -> usize {
        self.tops.partition_point(|top| *top <= y).saturating_sub(1).min(self.doc.lines().len() - 1)
    }

    /// Lays out what can be seen between `from` and `to`, and returns how far
    /// the text has to move so that the line that matters stays in place.
    fn arrange(&mut self, ui: &Ui, from: f32, to: f32, images: &Images) -> f32 {
        self.stack();
        let caret = self.doc.buffer().line_at(self.doc.sel.head);
        let first = self.line_at_y(from);
        let keep = if self.focused && (first..=self.line_at_y(to)).contains(&caret) { caret } else { first };
        let was = self.tops[keep];
        for _ in 0..4 {
            let shift = self.tops[keep] - was;
            let lines = self.line_at_y(from + shift)..self.line_at_y(to + shift) + 1;
            let before = self.tops[lines.end];
            for line in lines.clone() {
                self.ensure_one(ui, line, images);
            }
            self.stack();
            let same = lines == self.visible && self.tops[lines.end] == before;
            self.visible = lines;
            if same {
                break;
            }
        }
        self.measure_some(ui, images);
        for line in 0..self.doc.shapes.len() {
            if !self.visible.contains(&line) && self.doc.shapes[line].laid.is_some() {
                self.doc.shapes[line].laid = None;
            }
        }
        self.stack();
        self.tops[keep] - was
    }

    /// Finds the real height of some lines that cannot be seen.
    fn measure_some(&mut self, ui: &Ui, images: &Images) {
        let start = Instant::now();
        while self.next < self.doc.shapes.len() {
            let line = self.next;
            self.next += 1;
            if self.doc.shapes[line].measured {
                continue;
            }
            self.ensure_one(ui, line, images);
            if !self.visible.contains(&line) {
                self.doc.shapes[line].laid = None;
            }
            if start.elapsed() > SPARE {
                ui.ctx().request_repaint();
                return;
            }
        }
    }

    /// The height of lines with an image is found again.
    pub fn images_changed(&mut self) {
        for line in 0..self.doc.shapes.len() {
            if self.doc.line(line).kind == Kind::Image {
                self.doc.shapes[line].forget();
            }
        }
        self.next = 0;
    }

    /// Where the first line starts that can be seen.
    pub fn first_visible(&self) -> usize {
        self.doc.buffer().start(self.first.min(self.doc.lines().len() - 1))
    }

    /// The middle of the first row of a line, from the top of the text.
    pub fn middle_of(&self, at: usize) -> f32 {
        let line = self.doc.buffer().line_at(at.min(self.doc.buffer().len()));
        let above = self.laid(line).map_or(0.0, |laid| laid.above);
        self.tops.get(line).copied().unwrap_or(0.0) + above + layout::LINE / 2.0
    }

    // Places on the screen

    /// Where a place in the text is, from the top left of the text.
    pub(super) fn rect_of(&mut self, ui: &Ui, at: usize, images: &Images) -> Rect {
        let line = self.doc.buffer().line_at(at);
        if self.laid(line).is_none() {
            self.ensure_one(ui, line, images);
        }
        let top = self.tops.get(line).copied().unwrap_or(0.0);
        let Some(laid) = self.laid(line) else { return Rect::ZERO };
        let at = at - self.doc.buffer().start(line);
        if let Some(x) = beside_cells(laid, at) {
            return Rect::from_min_size(pos2(x, top + laid.above), vec2(0.0, 20.0));
        }
        let laid = laid.part_of(at);
        if at < laid.head_start() && laid.head_start() == self.doc.line(line).prefix {
            let Some(head) = &laid.head else {
                return Rect::from_min_size(pos2(laid.x, top + laid.above), vec2(0.0, layout::LINE));
            };
            let galley = galley(ui, head);
            let chars = self.doc.buffer().line(line)[..at].chars().count();
            let rect = galley.pos_from_cursor(CCursor::new(CharIndex(chars)));
            return rect.translate(vec2(laid.x - galley.size().x, top + laid.above));
        }
        let galley = galley(ui, &laid.job);
        let mut seen = laid.to_seen(at);
        if let Some(composing) = &self.composing {
            let head = self.doc.sel.head - self.doc.buffer().start(line);
            if at == head {
                let chars = composing.active.as_ref().map_or(usize::MAX, |a| a.end);
                seen =
                    laid.job.text[..seen].len() + composing.text.chars().take(chars).map(char::len_utf8).sum::<usize>();
                seen = seen.min(laid.job.text.len());
            }
        }
        let index = CharIndex(laid.job.text.get(..seen).map_or(0, |t| t.chars().count()));
        let rect = galley.pos_from_cursor(CCursor { index, prefer_next_row: !self.row_end });
        rect.translate(vec2(laid.x, top + laid.above))
    }

    /// The place in the text that is nearest to a point, and whether it is at
    /// the end of a wrapped row.
    fn hit(&mut self, ui: &Ui, pos: Vec2, images: &Images) -> (usize, bool) {
        let line = self.line_at_y(pos.y);
        if self.laid(line).is_none() {
            self.ensure_one(ui, line, images);
        }
        let start = self.doc.buffer().start(line);
        let Some(laid) = self.laid(line) else { return (start, false) };
        if laid.bare {
            return (self.doc.buffer().end(line), false);
        }
        let top = self.tops[line] + laid.above;
        if let Some(head) = &laid.head {
            let galley = galley(ui, head);
            let left = laid.x - galley.size().x;
            if pos.x < laid.x - 2.0 && pos.x > left - 6.0 {
                let chars = galley.cursor_from_pos(vec2(pos.x - left, pos.y - top)).index.0;
                let bytes = self.doc.buffer().line(line).chars().take(chars).map(char::len_utf8).sum::<usize>();
                return (self.doc.buffer().snap(start + bytes), false);
            }
        }
        let (laid, places) = laid.part_at(pos.x);
        let galley = galley(ui, &laid.job);
        let cursor = galley.cursor_from_pos(vec2(pos.x - laid.x, pos.y - top));
        let seen: usize = laid.job.text.chars().take(cursor.index.0).map(char::len_utf8).sum();
        let wrapped = !cursor.prefer_next_row && seen < laid.job.text.len();
        (self.doc.buffer().snap(start + laid.to_source(seen).clamp(places.start, places.end)), wrapped)
    }

    /// The link under a point.
    fn link_at(&self, ui: &Ui, pos: Vec2) -> Option<Goal> {
        let line = self.line_at_y(pos.y);
        let laid = self.laid(line)?;
        let text = self.doc.buffer().line(line);
        if laid.bare {
            return None;
        }
        let place = pos - vec2(0.0, self.tops[line] + laid.above);
        laid.parts()
            .flat_map(|part| part.marks.iter().filter(|mark| mark.is_link()))
            .find(|mark| spans(ui, laid, mark.inner.clone(), false).iter().any(|r| r.contains(place.to_pos2())))
            .map(|mark| Goal { look: mark.look, to: text[mark.to.clone()].to_string() })
    }

    /// The image under a point.
    fn picture_at(&self, pos: Vec2, images: &Images) -> Option<Goal> {
        let line = self.line_at_y(pos.y);
        let laid = self.laid(line)?;
        let to = self.doc.buffer().line(line)[laid.image.as_ref()?.to.clone()].to_string();
        let rect = self.picture_rect(line, laid, images)?;
        rect.contains(pos.to_pos2()).then_some(Goal { look: Look::Image, to })
    }

    /// Where the picture under a line stands, once its size is known.
    pub(super) fn picture_rect(&self, line: usize, laid: &Laid, images: &Images) -> Option<Rect> {
        let address = &self.doc.buffer().line(line)[laid.image.as_ref()?.to.clone()];
        let size = layout::fit(images.size(address)?, self.paper.width - laid.x);
        Some(Rect::from_min_size(pos2(laid.x, self.tops[line + 1] - 8.0 - size.y), size))
    }

    // Moving

    fn go(&mut self, ui: &Ui, go: Go, extend: bool, page: f32, images: &Images) {
        let Sel { anchor, head } = self.doc.sel;
        let range = self.doc.sel.range();
        let vertical = matches!(go, Go::Up | Go::Down | Go::PageUp | Go::PageDown);
        let collapse = !extend && !range.is_empty();
        self.doc.pause();
        if !vertical {
            self.wish = None;
        }
        let buffer = self.doc.buffer();
        let mut row_end = false;
        let to = match go {
            Go::Left if collapse => range.start,
            Go::Right if collapse => range.end,
            Go::Left => buffer.left(head),
            Go::Right => buffer.right(head),
            Go::WordLeft => buffer.word_left(head),
            Go::WordRight => buffer.word_right(head),
            Go::Top => 0,
            Go::Bottom => buffer.len(),
            Go::Home => self.row_edge(ui, false, images).0,
            Go::End => {
                let found = self.row_edge(ui, true, images);
                row_end = found.1;
                found.0
            }
            Go::Up | Go::Down | Go::PageUp | Go::PageDown => {
                let found = self.vertical(ui, go, page, images);
                row_end = found.1;
                found.0
            }
        };
        self.doc.sel = Sel { anchor: if extend { anchor } else { to }, head: to };
        self.row_end = row_end;
        self.follow = true;
    }

    /// The start or end of the row that the cursor is in. At the start of the
    /// words Home goes on to the start of the line.
    fn row_edge(&mut self, ui: &Ui, end: bool, images: &Images) -> (usize, bool) {
        let head = self.doc.sel.head;
        let rect = self.rect_of(ui, head, images);
        let line = self.doc.buffer().line_at(head);
        let x = if end { f32::MAX } else { f32::MIN };
        let (found, row_end) = self.hit(ui, vec2(x, rect.center().y), images);
        let words = self.doc.words(line);
        if end || (head != words && head != found) || found > words {
            return (if end { found } else { found.max(words.min(head)) }, row_end);
        }
        (if head == words { self.doc.buffer().start(line) } else { words }, false)
    }

    fn vertical(&mut self, ui: &Ui, go: Go, page: f32, images: &Images) -> (usize, bool) {
        let head = self.doc.sel.head;
        let rect = self.rect_of(ui, head, images);
        let x = *self.wish.get_or_insert(rect.min.x);
        let line = self.doc.buffer().line_at(head);
        let y = match go {
            Go::PageUp => rect.center().y - page,
            Go::PageDown => rect.center().y + page,
            Go::Up => rect.min.y - 3.0,
            _ => rect.max.y + 3.0,
        };
        // The words of a line do not fill all of it, nor do those of a cell its row.
        let own = self.text_rows(ui, line, |laid| laid.part_of(head - self.doc.buffer().start(line)));
        let top = self.tops[line];
        let leaves = match go {
            Go::Up => rect.min.y - 3.0 < top + own.min,
            Go::Down => rect.max.y + 3.0 > top + own.max,
            _ => false,
        };
        let y = match go {
            Go::Up if leaves => top - 1.0,
            Go::Down if leaves => self.tops[line + 1],
            _ => y,
        };
        let bottom = self.tops.last().copied().unwrap_or(0.0);
        if y < 0.0 {
            return (0, false);
        }
        if y >= bottom {
            return (self.doc.buffer().len(), false);
        }
        if leaves {
            let mut step = if go == Go::Up { line - 1 } else { line + 1 };
            // The line under the names of columns is not a place to stop at.
            if self.doc.line(step).kind == Kind::RowRule && step + 1 < self.doc.lines().len() && step > 0 {
                step = if go == Go::Up { step - 1 } else { step + 1 };
            }
            self.ensure_one(ui, step, images);
            self.stack();
            let text = self.text_rows(ui, step, |laid| laid.part_at(x).0);
            let y = if go == Go::Up { text.max - 4.0 } else { text.min + 4.0 };
            return self.hit(ui, vec2(x, self.tops[step] + y), images);
        }
        self.hit(ui, vec2(x, y), images)
    }

    /// Where the words of a line are, or of one cell of it, from its top.
    fn text_rows<'a>(&'a self, ui: &Ui, line: usize, part: impl Fn(&'a Laid) -> &'a Laid) -> egui::Rangef {
        let Some(laid) = self.laid(line).filter(|l| !l.bare) else { return egui::Rangef::new(0.0, 8.0) };
        egui::Rangef::new(laid.above, laid.above + galley(ui, &part(laid).job).size().y)
    }

    // Keys

    /// What a key does to the text, when it is one that changes it.
    fn change_of(&self, act: Act) -> Option<Change> {
        let doc = &self.doc;
        match act {
            Act::Backspace(word) => actions::backspace(doc, word),
            Act::Delete(word) => actions::delete(doc, word),
            Act::Enter => Some(actions::enter(doc)),
            Act::SoftEnter => Some(actions::soft_enter(doc)),
            Act::Tick => Some(actions::tick(doc)),
            Act::Indent => actions::indent(doc, false),
            Act::Outdent => actions::indent(doc, true),
            Act::Look(look) => Some(actions::toggle(doc, look)),
            Act::Link => Some(actions::link(doc)),
            Act::Heading(level) => Some(actions::heading(doc, level)),
            Act::Go(..) | Act::Undo(_) | Act::All | Act::Drop => None,
        }
    }

    fn act(&mut self, ui: &Ui, act: Act, page: f32, images: &Images, out: &mut Happened) {
        match act {
            Act::Go(go, extend) => {
                let before = self.doc.sel;
                self.go(ui, go, extend, page, images);
                let stays = !extend && before == self.doc.sel;
                out.above |= go == Go::Up && stays && before.head == 0;
                out.below |= go == Go::Down && stays && before.head == self.doc.buffer().len();
            }
            Act::Undo(redo) => out.undo = Some(redo),
            Act::All => self.select_all(),
            Act::Drop => {
                if self.doc.sel.is_empty() {
                    ui.memory_mut(|m| m.surrender_focus(self.id));
                }
                self.doc.sel = Sel::at(self.doc.sel.head);
            }
            _ => {
                let Some(change) = self.change_of(act) else { return };
                let is_back = matches!(act, Act::Backspace(_));
                out.changed |= !change.edits.is_empty();
                out.typed |= is_back;
                self.edit(&change, if is_back { Undo::Erase } else { Undo::Other }, ui.input(|i| i.time));
            }
        }
    }

    fn event(&mut self, ui: &Ui, event: Event, page: f32, images: &Images, out: &mut Happened) {
        let now = ui.input(|i| i.time);
        match event {
            Event::Text(text) => {
                self.composing = None;
                self.write(&text, if text.len() <= 8 { Undo::Type } else { Undo::Other }, now);
                (out.changed, out.typed) = (true, true);
            }
            Event::Paste(text) => {
                self.write(&clean(&text), Undo::Other, now);
                out.changed = true;
            }
            Event::PasteImage(image) => out.picture = Some(image),
            Event::Copy => self.copy(ui.ctx()),
            Event::Cut => {
                self.copy(ui.ctx());
                if !self.doc.sel.is_empty() {
                    self.write("", Undo::Other, now);
                    out.changed = true;
                }
            }
            Event::Ime(ime) => self.compose(ime, now, out),
            Event::Key { key, modifiers, .. } => {
                if let Some(act) = act_of(key, modifiers) {
                    self.act(ui, act, page, images, out);
                }
            }
            _ => {}
        }
    }

    pub fn write(&mut self, text: &str, kind: Undo, now: f64) {
        self.edit(&actions::insert(&self.doc, text), kind, now);
    }

    pub fn copy(&self, ctx: &egui::Context) {
        if !self.doc.sel.is_empty() {
            ctx.copy_text(self.doc.selected().to_string());
        }
    }

    fn compose(&mut self, ime: ImeEvent, now: f64, out: &mut Happened) {
        match ime {
            // Some systems send the key that ends the words as a text too.
            ImeEvent::Preedit { text, .. } | ImeEvent::Commit(text) if matches!(text.as_str(), "\n" | "\r") => {}
            ImeEvent::Preedit { text, .. } if text.is_empty() => self.composing = None,
            ImeEvent::Preedit { text, active_range_chars } => {
                if self.composing.is_none() && !self.doc.sel.is_empty() {
                    self.write("", Undo::Other, now);
                }
                self.composing = Some(Composing { text, active: active_range_chars });
                self.follow = true;
            }
            ImeEvent::Commit(text) => {
                self.composing = None;
                if !text.is_empty() {
                    self.write(&text, Undo::Type, now);
                    (out.changed, out.typed) = (true, true);
                }
            }
            ImeEvent::DeleteSurrounding { before_chars, after_chars } => {
                let at = self.doc.sel.head;
                let (before, after) = self.doc.text().split_at(at);
                let from: usize = before.chars().rev().take(before_chars).map(char::len_utf8).sum();
                let to: usize = after.chars().take(after_chars).map(char::len_utf8).sum();
                self.edit(&Change::one(at - from..at + to, "", Sel::at(at - from)), Undo::Other, now);
                out.changed = true;
            }
            _ => {}
        }
    }

    /// An earlier text can be selected and copied, not changed.
    fn keys_to_read(&mut self, ui: &mut Ui) {
        let (copy, all) = ui.input_mut(|i| {
            let copy = i.events.iter().any(|event| matches!(event, Event::Copy | Event::Cut));
            i.events.retain(|event| !matches!(event, Event::Copy | Event::Cut | Event::Text(_) | Event::Paste(_)));
            (copy, i.consume_key(Modifiers::COMMAND, Key::A))
        });
        if all {
            self.select_all();
        }
        if copy {
            self.copy(ui.ctx());
        }
    }

    fn keyboard(&mut self, ui: &mut Ui, page: f32, images: &Images, out: &mut Happened) {
        let filter = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
        ui.memory_mut(|m| m.set_focus_lock_filter(self.id, filter));
        let events: Vec<Event> = ui.input_mut(|i| {
            let (mine, rest) = std::mem::take(&mut i.events).into_iter().partition(takes);
            i.events = rest;
            mine
        });
        for event in events {
            self.event(ui, event, page, images, out);
        }
    }

    // The pointer

    fn pointer(&mut self, ui: &Ui, response: &Response, origin: Pos2, images: &Images, out: &mut Happened) {
        let Some(pos) =
            ui.input(|i| i.pointer.interact_pos()).filter(|_| response.contains_pointer() || self.held.is_some())
        else {
            self.held = None;
            return;
        };
        let place = pos - origin;
        let (pressed, down, open, extend) = ui.input(|i| {
            let m = i.events.iter().find_map(pressed_with).unwrap_or(i.modifiers);
            (i.pointer.button_pressed(PointerButton::Primary), i.pointer.primary_down(), m.command, m.shift)
        });
        let link = if response.hovered() { self.link_at(ui, place) } else { None };
        let reading = open || !self.focused;
        if link.is_some() && reading && self.held.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        if pressed && (response.is_pointer_button_down_on() || response.clicked()) {
            self.on_link = link.filter(|_| reading && !extend);
            if self.on_link.is_none() {
                self.press(ui, place, extend, images);
            }
        }
        if response.dragged_by(PointerButton::Primary) && self.on_link.take_if(|_| response.drag_started()).is_some() {
            self.press(ui, place, false, images);
        }
        if response.clicked()
            && let Some(goal) = self.on_link.take()
        {
            out.goal = Some(goal);
            return;
        }
        if response.dragged_by(PointerButton::Primary) && self.held.is_some() && self.on_link.is_none() {
            let (at, row_end) = self.hit(ui, place, images);
            if at != self.doc.sel.head {
                (self.doc.sel.head, self.row_end) = (at, row_end);
            }
            if !ui.clip_rect().shrink(4.0).y_range().contains(pos.y) {
                self.follow = true;
                ui.ctx().request_repaint();
            }
        }
        if response.triple_clicked() {
            let line = self.doc.buffer().line_at(self.doc.sel.head);
            self.doc.sel = Sel::of(self.doc.words(line)..self.doc.buffer().end(line));
        } else if response.double_clicked() {
            match self.picture_at(place, images) {
                Some(goal) => out.goal = Some(goal),
                None => self.doc.sel = Sel::of(self.doc.buffer().word_at(self.doc.sel.head)),
            }
        }
        if response.secondary_clicked() {
            let (at, _) = self.hit(ui, place, images);
            if !self.doc.sel.range().contains(&at) {
                self.select(Sel::at(at));
            }
            ui.memory_mut(|m| m.request_focus(self.id));
        }
        if !down {
            self.held = None;
        }
    }

    fn press(&mut self, ui: &Ui, place: Vec2, extend: bool, images: &Images) {
        if self.is_composing() {
            self.settle(Vec::new(), ui.input(|i| i.time));
            ui.memory_mut(|m| m.interrupt_ime());
        }
        let held = if self.focused { vec![self.doc.sel.anchor, self.doc.sel.head] } else { Vec::new() };
        let (at, row_end) = self.hit(ui, place, images);
        self.doc.pause();
        self.doc.sel = Sel { anchor: if extend { self.doc.sel.anchor } else { at }, head: at };
        (self.row_end, self.wish) = (row_end, None);
        self.held = Some(held);
        ui.memory_mut(|m| m.request_focus(self.id));
    }

    // One frame

    pub fn show(&mut self, ui: &mut Ui, around: Around<'_>) -> (Response, Happened) {
        let Around { images, place, found, found_at, room } = around;
        let mut out = Happened::default();
        let origin = ui.cursor().min;
        let clip = ui.clip_rect();
        let hang = (origin.x - clip.min.x - 6.0).clamp(0.0, layout::MARGIN).floor();
        let (width, points) = (ui.available_width().floor(), ui.pixels_per_point());
        let paper = Paper { width, hang, theme: theme(), points };
        if paper != self.paper {
            self.paper = paper;
            self.doc.shapes.iter_mut().for_each(Shape::forget);
            self.next = 0;
        }
        let version = self.doc.version;
        self.focused = ui.memory(|m| m.has_focus(self.id));
        if self.tops.is_empty() {
            self.stack();
        }
        if self.focused {
            // Without this egui does not count it as a field where someone writes.
            start_over(ui.ctx(), self.id);
            let page = (clip.height() * 0.85).max(layout::LINE);
            match self.earlier {
                Some(_) => self.keys_to_read(ui),
                None => self.keyboard(ui, page, images, &mut out),
            }
            if out.below && room <= TIGHT {
                ui.memory_mut(|m| m.move_focus(egui::FocusDirection::Next));
            }
        } else {
            self.settle(Vec::new(), ui.input(|i| i.time));
        }
        if self.doc.version != version {
            self.next = self.next.min(self.doc.buffer().line_at(self.doc.sel.head).saturating_sub(40));
        }
        let (from, to) = (clip.min.y - origin.y - 120.0, clip.max.y - origin.y + 120.0);
        out.shift = self.arrange(ui, from, to, images);
        let origin = pos2(origin.x, origin.y - out.shift);
        self.origin = origin;
        self.first = self.line_at_y(clip.min.y - origin.y + 40.0);
        let text = self.tops.last().copied().unwrap_or(0.0);
        // In a long page some room after the end keeps the last lines away
        // from the edge.
        let height = if room <= TIGHT {
            (text + 32.0).max(room)
        } else if text + 60.0 <= room {
            room
        } else {
            text + (room * 0.4).clamp(60.0, 320.0)
        };
        let (rect, _) = ui.allocate_exact_size(vec2(paper.width, height), Sense::hover());
        let response = ui.interact(rect.expand2(vec2(layout::MARGIN, 0.0)), self.id, Sense::click_and_drag());
        if std::mem::take(&mut self.clicked) {
            self.focus(ui.ctx());
        }
        self.pointer(ui, &response, origin, images, &mut out);
        self.paint(ui, origin, images, place, found, found_at);
        self.boxes(ui, origin, &mut out);
        self.scroll(ui, origin, images);
        self.tell(ui, &response, origin);
        (response, out)
    }

    /// Keeps the cursor in the window, or goes to where a link led.
    fn scroll(&mut self, ui: &Ui, origin: Pos2, images: &Images) {
        let none = egui::style::ScrollAnimation::none();
        if let Some(at) = self.seek {
            let line = self.doc.buffer().line_at(at);
            let top = origin.y + self.tops[line];
            let rect = Rect::from_min_size(pos2(origin.x, top - 12.0), vec2(1.0, 1.0));
            let near = (top - 12.0 - ui.clip_rect().min.y).abs() < 2.0;
            ui.scroll_to_rect_animation(rect, Some(egui::Align::Min), none);
            if near || self.next >= self.doc.shapes.len() {
                self.seek = None;
            } else {
                ui.ctx().request_repaint();
            }
        } else if std::mem::take(&mut self.follow) {
            let rect = self.rect_of(ui, self.doc.sel.head, images).translate(origin.to_vec2());
            // At the very top the title belongs to what one wants to see.
            let above = if self.doc.buffer().line_at(self.doc.sel.head) == 0 { 140.0 } else { 36.0 };
            let shown = Rect::from_min_max(pos2(rect.min.x, rect.min.y - above), rect.max + vec2(0.0, 36.0));
            ui.scroll_to_rect_animation(shown, None, none);
            if !ui.clip_rect().intersects(rect) {
                self.follow = self.next < self.doc.shapes.len();
                ui.ctx().request_repaint();
            }
        }
    }

    /// Tells input methods and screen readers where the cursor is.
    fn tell(&mut self, ui: &Ui, response: &Response, origin: Pos2) {
        let line = self.doc.buffer().line_at(self.doc.sel.head);
        response.widget_info(|| {
            let name = if self.earlier.is_some() { "An earlier text of the page" } else { "Text of the page" };
            let mut info = egui::WidgetInfo::labeled(egui::Role::TextInput, self.earlier.is_none(), name);
            info.current_text_value = Some(self.doc.buffer().line(line).to_string());
            info
        });
        ui.ctx().accesskit_node_builder(self.id, |node| node.set_role(egui::accesskit::Role::MultilineTextInput));
        let Some(caret) = self.caret.filter(|_| self.focused) else { return };
        let head = self.doc.sel.head - self.doc.buffer().start(line);
        if let Some(laid) = self.laid(line).map(|laid| laid.part_of(head)) {
            let at = |place: usize| {
                let start = self.doc.buffer().start(line);
                let seen = laid.to_seen(place.clamp(start, self.doc.buffer().end(line)) - start);
                CCursor::new(CharIndex(laid.job.text.get(..seen).map_or(0, |t| t.chars().count())))
            };
            let range = egui::text::CCursorRange::two(at(self.doc.sel.anchor), at(self.doc.sel.head));
            let move_by = egui::emath::TSTransform::from_translation(vec2(
                origin.x + laid.x,
                origin.y + self.tops[line] + laid.above,
            ));
            egui::text_selection::accesskit_text::update_accesskit_for_text_widget(
                ui.ctx(),
                self.id,
                Some(range),
                move_by,
                &galley(ui, &laid.job),
            );
        }
        ui.output_mut(|o| {
            o.mutable_text_under_cursor = true;
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: response.rect.intersect(ui.clip_rect()),
                cursor_rect: caret,
                should_interrupt_composition: false,
            });
        });
    }
}

/// The keys that were held when the button went down.
fn pressed_with(event: &Event) -> Option<Modifiers> {
    match event {
        Event::PointerButton { button: PointerButton::Primary, pressed: true, modifiers, .. } => Some(*modifiers),
        _ => None,
    }
}

/// Text from the clipboard with the line breaks of the app.
fn clean(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\0', "")
}

pub(super) fn galley(ui: &Ui, job: &LayoutJob) -> Arc<Galley> {
    ui.fonts_mut(|f| f.layout_job(job.clone()))
}

/// Where a place in a row of a table is that is in none of its cells.
fn beside_cells(laid: &Laid, at: usize) -> Option<f32> {
    let (first, last) = (laid.cells.first()?, laid.cells.last()?);
    if at < first.range.start {
        Some(laid.x - 8.0)
    } else if at > last.range.end {
        let end = laid.seen.columns.last().map_or(last.laid.x, |column| laid.x + column.x + column.width);
        Some(end + 8.0)
    } else {
        None
    }
}

/// The parts of a line's rows that a range covers, from the left of the line and
/// the top of its words. `on` adds a bit at the end for the line break.
pub(super) fn spans(ui: &Ui, laid: &Laid, range: Range<usize>, on: bool) -> Vec<Rect> {
    let last = laid.cells.len().saturating_sub(1);
    let of = |(i, part): (usize, &Laid)| {
        let range = match laid.cells.get(i) {
            Some(cell) if range.end < cell.range.start || cell.range.end < range.start => return Vec::new(),
            Some(cell) => range.start.max(cell.range.start)..range.end.min(cell.range.end),
            None => range.clone(),
        };
        let rects = spans_in(ui, part, range, on && i == last);
        rects.into_iter().map(|rect| rect.translate(vec2(part.x, 0.0))).collect()
    };
    laid.parts().enumerate().flat_map(of).collect()
}

fn spans_in(ui: &Ui, laid: &Laid, range: Range<usize>, on: bool) -> Vec<Rect> {
    let galley = galley(ui, &laid.job);
    let chars = |at: usize| laid.job.text.get(..laid.to_seen(at)).map_or(0, |t| t.chars().count());
    let (from, to) = (chars(range.start), chars(range.end));
    let mut out = Vec::new();
    let mut first = 0;
    for (i, row) in galley.rows.iter().enumerate() {
        let count = row.char_count_excluding_newline().0;
        let (a, b) = (from.max(first), to.min(first + count));
        let last = i + 1 == galley.rows.len();
        if a < b || (on && last && from <= first + count) {
            let x = |at: usize| row.pos.x + row.x_offset(CharIndex(at - first));
            let right = x(b.max(a)) + if on && last { 6.0 } else { 0.0 };
            out.push(Rect::from_min_max(pos2(x(a), row.min_y()), pos2(right, row.max_y())));
        }
        first += count;
    }
    out
}
