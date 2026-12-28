use super::actions::{self, Block};
use super::buffer::{Change, Sel};
use super::common::folder_name;
use super::editor::Editor;
use super::highlight::{Kind, Look};
use crate::icons;
use crate::kit::{Btn, ICONS, IconBtn, Item, Txt, menu, menu_line};
use crate::parts::named;
use crate::route::icon_of;
use crate::shell::Shell;
use crate::theme::{Level, raised_frame, theme};
use core_model::pages::Page;
use core_model::projects::Tint;
use core_model::{RefKind, search};
use eframe::egui;
use egui::{
    Area, CornerRadius, Id, Key, Margin, Modifiers, Order, Rect, Response, Role, Sense, Stroke, Ui, WidgetInfo,
};
use egui::{pos2, vec2};
use std::ops::Range;

/// What a person chose from a menu or the bar over a selection.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Block(Block),
    Image,
    Date,
    Look(Look),
    Link,
    Heading(u8),
    List,
    Numbers,
    Checklist,
    Quote,
    Code,
    Tasks,
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Put(Choice),
    /// Ends a link that was started with `[[`.
    Page(String),
}

struct Entry {
    icon: &'static str,
    tint: Option<Tint>,
    label: String,
    /// The letters of `label` that were typed.
    marks: Vec<Range<usize>>,
    note: String,
    /// The part of the menu it is in, while nothing is typed.
    group: &'static str,
    act: Act,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Blocks,
    Pages,
}

struct Open {
    what: What,
    /// Where the `/` or the words after `[[` start.
    from: usize,
    at: usize,
    query: String,
    entries: Vec<Entry>,
    /// Where it stands from left to right, while the cursor moves on.
    left: Option<f32>,
}

/// The menus that open while typing: blocks after `/`, pages after `[[`.
#[derive(Default)]
pub struct Menus {
    open: Option<Open>,
    /// Closed with Escape. Stays closed until something else is typed.
    dismissed: Option<usize>,
}

fn blocks(query: &str) -> Vec<Entry> {
    let block = Choice::Block;
    let all = [
        ("Text", "Heading 1", "The name of a large part", "title h1", block(Block::Heading(1))),
        ("Text", "Heading 2", "The name of a part", "title h2", block(Block::Heading(2))),
        ("Text", "Heading 3", "The name of a small part", "title h3", block(Block::Heading(3))),
        ("Text", "Quote", "Words of someone else", "citation", block(Block::Quote)),
        ("Lists", "List", "Lines with a dot", "bullet points", block(Block::Bullet)),
        ("Lists", "Numbered list", "Lines in their order", "ordered", block(Block::Number)),
        ("Lists", "Checklist", "Lines you can tick", "todo to-do task box", block(Block::Todo)),
        ("More", "Table", "Rows and columns", "columns rows grid", block(Block::Table)),
        ("More", "Code", "Lines that keep their form", "program source", block(Block::Code)),
        ("More", "Divider", "A line between two parts", "line rule", block(Block::Rule)),
        ("Insert", "Image", "A picture from this computer", "picture photo file", Choice::Image),
        ("Insert", "Date", "The day today", "today now", Choice::Date),
    ];
    let query = query.to_lowercase();
    let fits = |text: &str| text.to_lowercase().split(' ').any(|word| word.starts_with(&query));
    let (named, other): (Vec<_>, Vec<_>) = all
        .into_iter()
        .filter(|(_, label, _, more, _)| query.is_empty() || fits(label) || fits(more))
        .partition(|(_, label, ..)| query.is_empty() || fits(label));
    named
        .into_iter()
        .chain(other)
        .map(|(group, label, note, _, choice)| Entry {
            icon: "",
            tint: None,
            label: label.into(),
            marks: Vec::new(),
            note: note.into(),
            group: if query.is_empty() { group } else { "" },
            act: Act::Put(choice),
        })
        .collect()
}

fn pages(shell: &Shell, here: &core_model::Id, query: &str) -> Vec<Entry> {
    let is_page = |kind| matches!(kind, RefKind::Note | RefKind::Document);
    let mut out: Vec<Entry> = search::titles(&shell.ws, query, 60)
        .into_iter()
        .filter(|hit| is_page(hit.target.kind) && hit.target.id != *here)
        .filter(|hit| !hit.title.contains(['[', ']', '|', '#']))
        .take(8)
        .map(|hit| {
            let page = shell.ws.pages.get(&hit.target.id);
            let (own, tint) = page.and_then(Page::icon).unwrap_or(("", None));
            let own = ICONS.into_iter().find(|name| *name == own);
            let (label, marks) = shell.shown(&hit);
            let project = page.and_then(|page| shell.ws.project(page.project.as_ref()));
            let folder = page.map_or(String::new(), |p| folder_name(p.shelf, &p.folder));
            Entry {
                icon: own.unwrap_or(icon_of(hit.target.kind)),
                tint,
                label,
                marks,
                note: project.map_or(folder, |project| named(&project.name).to_string()),
                group: "",
                act: Act::Page(hit.title),
            }
        })
        .collect();
    let query = query.trim();
    if !query.is_empty() && shell.ws.pages.find_title(query).is_none() {
        out.push(Entry {
            icon: MAKE,
            tint: None,
            label: format!("Make the note: {query}"),
            marks: Vec::new(),
            note: String::new(),
            group: "",
            act: Act::Page(query.into()),
        });
    }
    out
}

impl Menus {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Takes the keys that move in the menu before the text gets them.
    pub fn keys(&mut self, ui: &mut Ui, editor: &mut Editor) -> Option<(Choice, Range<usize>)> {
        // The text may have changed outside since the menu opened.
        self.open.take_if(|open| started(editor) != Some((open.what, open.from)));
        let open = self.open.as_mut()?;
        let count = open.entries.len();
        let (down, up, enter, escape) = ui.input_mut(|i| {
            (
                i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown),
                i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if escape {
            self.dismissed = Some(open.from);
            self.open = None;
            return None;
        }
        open.at = (open.at + down + count * up - up) % count.max(1);
        if enter { self.accept(ui, editor) } else { None }
    }

    fn accept(&mut self, ui: &Ui, editor: &mut Editor) -> Option<(Choice, Range<usize>)> {
        let open = self.open.take()?;
        let typed = open.from..editor.doc.sel.head;
        match open.entries.get(open.at)?.act.clone() {
            Act::Put(choice) => Some((choice, typed)),
            Act::Page(title) => {
                let closed = editor.doc.text()[typed.end..].starts_with("]]");
                let at = typed.start + title.len() + 2;
                let text = if closed { title } else { format!("{title}]]") };
                editor.apply(&Change::one(typed, text, Sel::at(at)), ui.input(|i| i.time));
                None
            }
        }
    }

    /// Opens, narrows down or closes the menu after the text changed.
    pub fn update(&mut self, shell: &Shell, page: &core_model::Id, editor: &Editor, typed: bool) {
        if !editor.is_focused() || editor.is_composing() || !editor.doc.sel.is_empty() {
            self.open = None;
            return;
        }
        let Some((what, from)) = started(editor) else {
            (self.open, self.dismissed) = (None, None);
            return;
        };
        if self.dismissed == Some(from) || (self.open.is_none() && !typed) {
            return;
        }
        let query = &editor.doc.text()[from + usize::from(what == What::Blocks)..editor.doc.sel.head];
        let before = self.open.as_ref().filter(|open| open.what == what && open.from == from);
        if before.is_some_and(|open| open.query == query) {
            return;
        }
        let left = before.and_then(|open| open.left);
        let entries = if what == What::Blocks { blocks(query) } else { pages(shell, page, query) };
        self.open = (!entries.is_empty()).then(|| Open { what, from, at: 0, query: query.into(), entries, left });
    }

    pub fn show(&mut self, ui: &Ui, editor: &mut Editor) -> Option<(Choice, Range<usize>)> {
        let caret = editor.caret?;
        let open = self.open.as_mut()?;
        let id = editor.id.with("typed menu");
        let room = ui.ctx().content_rect();
        let row = if open.what == What::Blocks { BLOCK } else { PAGE };
        let is_first = |i: usize| i == 0 || open.entries[i].group != open.entries[i - 1].group;
        let titles = (0..open.entries.len()).filter(|i| !open.entries[*i].group.is_empty() && is_first(*i)).count();
        let all = open.entries.len() as f32 * row + titles as f32 * TITLE;
        let below = caret.max.y + 6.0;
        let (under, over) = (room.max.y - 18.0 - below, caret.min.y - 26.0 - room.min.y);
        let is_below = all <= under || under >= over.min(row * 4.5);
        // A row that is cut in half shows that there are more.
        let space = if is_below { under } else { over }.min(MOST);
        let height = if all <= space { all } else { ((space / row - 0.5).floor() + 0.5).max(1.5) * row };
        let top = if is_below { below } else { caret.min.y - 18.0 - height };
        let left = *open.left.get_or_insert(caret.min.x - 8.0);
        let last = open.entries.len().checked_sub(1).filter(|last| all > space && open.entries[*last].icon == MAKE);
        let height_of_list = if last.is_some() { height - row } else { height };
        let mut chosen = None;
        Area::new(id).order(Order::Foreground).fixed_pos(pos2(left, top)).constrain(true).show(ui.ctx(), |ui| {
            crate::kit::appear(ui, id);
            raised_frame(ui, Margin::same(PAD as i8), 10, Level::Two, |ui| {
                ui.set_width(WIDTH.min(room.width() - 24.0) - PAD * 2.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical().max_height(height_of_list).show(ui, |ui| {
                    for (i, entry) in open.entries.iter().enumerate().filter(|(i, _)| Some(*i) != last) {
                        if !entry.group.is_empty() && is_first(i) {
                            let size = vec2(ui.available_width(), TITLE);
                            let (line, _) = ui.allocate_exact_size(size, Sense::hover());
                            Txt::detail(entry.group).paint_in(ui, line.with_min_x(line.min.x + 8.0));
                        }
                        let clicked = match open.what {
                            What::Blocks => block_row(ui, entry, open.at == i),
                            What::Pages => page_row(ui, entry, open.at == i),
                        };
                        if clicked {
                            chosen = Some(i);
                        }
                    }
                });
                if let Some(i) = last
                    && page_row(ui, &open.entries[i], open.at == i)
                {
                    chosen = Some(i);
                }
            });
        });
        if let Some(i) = chosen {
            open.at = i;
            editor.focus(ui.ctx());
            return self.accept(ui, editor);
        }
        None
    }
}

/// The menu that the text before the cursor asks for.
fn started(editor: &Editor) -> Option<(What, usize)> {
    let doc = &editor.doc;
    let at = doc.sel.head;
    let line = doc.buffer().line_at(at);
    let words = doc.words(line);
    if doc.line(line).kind.is_code() || at < words {
        return None;
    }
    let before = &doc.text()[words..at];
    if let Some(query) = before.strip_prefix('/')
        && !matches!(doc.line(line).kind, Kind::Row | Kind::RowRule)
        && query.len() <= 20
        && query.chars().all(|c| c.is_alphanumeric() || c == ' ')
        && !query.starts_with(' ')
    {
        return Some((What::Blocks, words));
    }
    let start = before.rfind("[[")? + 2;
    let query = &before[start..];
    (!query.contains([']', '|', '#']) && query.len() <= 80).then_some((What::Pages, words + start))
}

/// The icon of the row that makes a new note. It stays in view under the others.
const MAKE: &str = "plus";
const WIDTH: f32 = 300.0;
const PAD: f32 = 5.0;
const TITLE: f32 = 26.0;
const BLOCK: f32 = 46.0;
const PAGE: f32 = 30.0;
/// The most room that the rows take.
const MOST: f32 = 340.0;

fn entry_row(ui: &mut Ui, label: &str, height: f32, on: bool) -> Response {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::MenuItem, true, on, label));
    if on || response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), if on { t.chosen } else { t.hover });
    }
    if on {
        ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
    }
    response
}

fn block_row(ui: &mut Ui, entry: &Entry, on: bool) -> bool {
    let response = entry_row(ui, &entry.label, BLOCK, on);
    let rect = response.rect;
    let tile = Rect::from_min_size(pos2(rect.min.x + 6.0, rect.center().y - 17.0), vec2(44.0, 34.0));
    if let Act::Put(choice) = &entry.act {
        preview(ui.painter(), tile, choice);
    }
    let room = rect.with_min_x(tile.max.x + 10.0).with_max_x(rect.max.x - 8.0);
    let middle = rect.center().y + 1.0;
    let name = Txt::new(entry.label.as_str()).size(13.0).line(18.0).medium();
    name.paint_in(ui, Rect::from_min_max(pos2(room.min.x, rect.min.y + 6.0), pos2(room.max.x, middle)));
    let place = Rect::from_min_max(pos2(room.min.x, middle), pos2(room.max.x, rect.max.y - 6.0));
    Txt::detail(entry.note.as_str()).muted().paint_in(ui, place);
    response.clicked()
}

/// What a block looks like, in a few lines.
fn preview(painter: &egui::Painter, tile: Rect, choice: &Choice) {
    let t = theme();
    painter.rect(tile, 5, t.canvas, Stroke::new(1.0, t.line_strong), egui::StrokeKind::Inside);
    let (left, top) = (tile.min.x, tile.min.y);
    let bar = |x: f32, y: f32, width: f32, high: f32, color| {
        painter.rect_filled(Rect::from_min_size(pos2(left + x, top + y), vec2(width, high)), 1, color);
    };
    let rows = |x: f32| {
        for (i, width) in [24.0_f32, 18.0, 21.0].into_iter().enumerate() {
            bar(x, 9.0 + i as f32 * 7.0, width.min(37.0 - x), 2.0, t.line_strong);
        }
    };
    let dots = |filled: bool| {
        for i in 0..3 {
            let at = pos2(left + 9.0, top + 10.0 + i as f32 * 7.0);
            if filled {
                painter.circle_filled(at, 1.5, t.muted);
            } else {
                let sign = Rect::from_center_size(at, vec2(5.0, 5.0));
                painter.rect_stroke(sign, 1, Stroke::new(1.0, t.muted), egui::StrokeKind::Inside);
            }
        }
    };
    match choice {
        Choice::Block(Block::Heading(level)) => {
            let (width, high) = [(26.0, 6.0), (21.0, 5.0), (16.0, 4.0)][usize::from(level.clamp(&1, &3) - 1)];
            bar(7.0, 9.0, width, high, t.text);
            bar(7.0, 19.0, 29.0, 2.0, t.line_strong);
            bar(7.0, 24.0, 22.0, 2.0, t.line_strong);
        }
        Choice::Block(Block::Bullet) => {
            dots(true);
            rows(15.0);
        }
        Choice::Block(Block::Number) => {
            for i in 0..3 {
                let at = pos2(left + 9.0, top + 10.0 + i as f32 * 7.0);
                let font = egui::FontId::proportional(7.0);
                painter.text(at, egui::Align2::CENTER_CENTER, (i + 1).to_string(), font, t.muted);
            }
            rows(15.0);
        }
        Choice::Block(Block::Todo) => {
            dots(false);
            rows(16.0);
        }
        Choice::Block(Block::Quote) => {
            bar(7.0, 8.0, 2.0, 18.0, t.muted);
            rows(13.0);
        }
        Choice::Block(Block::Table) => {
            let line = Stroke::new(1.0, t.line_strong);
            bar(7.0, 8.0, 30.0, 4.0, t.muted);
            for y in [17.0, 22.0, 27.0] {
                painter.hline(left + 7.0..=left + 37.0, top + y, line);
            }
            painter.vline(left + 20.0, top + 8.0..=top + 27.0, line);
        }
        Choice::Block(Block::Code) => {
            let place = Rect::from_min_size(pos2(left + 6.0, top + 7.0), vec2(32.0, 20.0));
            painter.rect_filled(place, 3, t.code);
            for (x, y, width) in [(10.0, 11.0, 12.0), (14.0, 16.0, 16.0), (10.0, 21.0, 8.0)] {
                bar(x, y, width, 2.0, t.muted);
            }
        }
        Choice::Block(Block::Rule) => {
            bar(7.0, 9.0, 24.0, 2.0, t.line_strong);
            bar(7.0, 16.5, 30.0, 1.0, t.text);
            bar(7.0, 23.0, 20.0, 2.0, t.line_strong);
        }
        Choice::Image => {
            let place = Rect::from_min_size(pos2(left + 9.0, top + 7.0), vec2(26.0, 20.0));
            painter.rect_filled(place, 3, t.track);
            painter.circle_filled(pos2(left + 28.0, top + 13.0), 2.0, t.muted);
            let hill =
                vec![pos2(left + 12.0, top + 24.0), pos2(left + 19.0, top + 15.0), pos2(left + 27.0, top + 24.0)];
            painter.add(egui::Shape::convex_polygon(hill, t.muted, Stroke::NONE));
        }
        _ => {
            let place = Rect::from_min_size(pos2(left + 12.0, top + 8.0), vec2(20.0, 19.0));
            painter.rect_stroke(place, 3, Stroke::new(1.0, t.muted), egui::StrokeKind::Inside);
            bar(12.0, 12.0, 20.0, 1.0, t.muted);
            bar(20.0, 18.0, 4.0, 4.0, t.accent);
        }
    }
}

fn page_row(ui: &mut Ui, entry: &Entry, on: bool) -> bool {
    let t = theme();
    let response = entry_row(ui, &entry.label, PAGE, on);
    let rect = response.rect;
    let ink = entry.tint.map_or(t.muted, |tint| t.tint(tint).solid);
    icons::paint(ui.painter(), entry.icon, pos2(rect.min.x + 16.0, rect.center().y), 16.0, ink, false);
    let note = Txt::detail(entry.note.as_str()).galley(ui, 110.0);
    let right = rect.max.x - 8.0 - note.size().x;
    ui.painter().galley(pos2(right, rect.center().y - note.size().y / 2.0), note, t.faint);
    let name = Txt::new(entry.label.as_str()).size(13.0).line(20.0).one_line().marks(&entry.marks);
    name.paint_in(ui, Rect::from_min_max(pos2(rect.min.x + 32.0, rect.min.y), pos2(right - 8.0, rect.max.y)));
    response.clicked()
}

/// The bar over a selection.
pub fn selection_bar(ui: &Ui, editor: &mut Editor, body: Rect) -> Option<Choice> {
    let id: Id = editor.id.with("selection bar");
    editor.offered.take_if(|sel| *sel != editor.doc.sel);
    let held = egui::Popup::is_any_open(ui.ctx()) && ui.ctx().data(|d| d.get_temp(id).unwrap_or(false));
    let marked = editor.marked.filter(|_| !editor.doc.sel.is_empty() && editor.offered.is_none() && !editor.is_held());
    let Some(marked) = marked.filter(|_| editor.is_focused() || held) else {
        ui.ctx().data_mut(|d| d.remove::<bool>(id));
        return None;
    };
    if !marked.intersects(body) {
        return None;
    }
    let size = vec2(332.0, 36.0);
    let above = marked.min.y - size.y - 8.0;
    let top = if above > body.min.y { above } else { (marked.max.y + 8.0).min(body.max.y - size.y - 8.0) };
    let left = (marked.center().x - size.x / 2.0).clamp(body.min.x + 8.0, (body.max.x - size.x - 8.0).max(body.min.x));
    let marks = actions::marks_of(&editor.doc, editor.doc.buffer().line_at(editor.doc.sel.range().start));
    let range = editor.doc.sel.range();
    let has =
        |look: Look| marks.iter().any(|m| m.look == look && m.whole.start <= range.start && range.end <= m.whole.end);
    let mut chosen = None;
    Area::new(id).order(Order::Middle).fixed_pos(pos2(left, top)).constrain_to(body).show(ui.ctx(), |ui| {
        crate::kit::appear(ui, id);
        raised_frame(ui, Margin::same(4), 10, Level::Two, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (icon, label, keys, choice, on) in [
                    ("bold", "Bold", "Ctrl B", Choice::Look(Look::Strong), has(Look::Strong)),
                    ("italic", "Italic", "Ctrl I", Choice::Look(Look::Emphasis), has(Look::Emphasis)),
                    ("strike", "Strike through", "Ctrl Shift X", Choice::Look(Look::Strike), has(Look::Strike)),
                    ("code", "Code", "Ctrl `", Choice::Look(Look::Code), has(Look::Code)),
                    ("link", "Link", "Ctrl Shift K", Choice::Link, has(Look::Link)),
                ] {
                    if IconBtn::new(icon, label).small().keys(keys).on(on).show(ui).clicked() {
                        chosen = Some(choice);
                    }
                }
                divide(ui);
                let turn = Btn::plain("Turn into").small().show(ui);
                menu(&turn, 200.0, |ui| {
                    for (level, label) in [(1, "Heading 1"), (2, "Heading 2"), (3, "Heading 3")] {
                        if Item::new(label).icon("heading").keys(format!("Ctrl Alt {level}")).show(ui) {
                            chosen = Some(Choice::Heading(level));
                        }
                    }
                    menu_line(ui);
                    for (icon, label, choice) in [
                        ("list", "List", Choice::List),
                        ("numbers", "Numbered list", Choice::Numbers),
                        ("checklist", "Checklist", Choice::Checklist),
                        ("quote", "Quote", Choice::Quote),
                        ("code-block", "Code block", Choice::Code),
                    ] {
                        if Item::new(label).icon(icon).show(ui) {
                            chosen = Some(choice);
                        }
                    }
                });
                divide(ui);
                if IconBtn::new("tasks", "Make tasks").small().show(ui).clicked() {
                    chosen = Some(Choice::Tasks);
                }
            });
        });
    });
    ui.ctx().data_mut(|d| d.insert_temp(id, true));
    if chosen.is_some() {
        editor.focus(ui.ctx());
    }
    chosen
}

fn divide(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(7.0, 20.0), Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), Stroke::new(1.0, theme().line_strong));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(text: &str) -> Editor {
        let mut editor = Editor::new(Id::NULL, text);
        editor.doc.sel = Sel::at(text.len());
        editor
    }

    #[test]
    fn menus_open_only_where_they_make_sense() {
        let start = |text: &str| started(&editor(text));
        assert_eq!(start("/"), Some((What::Blocks, 0)));
        assert_eq!(start("a\n- /ta"), Some((What::Blocks, 4)));
        assert_eq!(start("and/or"), None);
        assert_eq!(start("/usr/bin"), None);
        assert_eq!(start("```\n/"), None);
        assert_eq!(start("see [[Pl"), Some((What::Pages, 6)));
        assert_eq!(start("see [[Plan]] "), None);
    }

    #[test]
    fn blocks_with_the_typed_name_come_first() {
        let first = |query: &str| blocks(query)[0].label.clone();
        assert_eq!([first("ta"), first("co"), first("li"), first("h")], ["Table", "Code", "List", "Heading 1"]);
        assert_eq!([first("tod"), first("today"), first("da")], ["Checklist", "Date", "Date"]);
        assert_eq!(first(""), "Heading 1");
    }

    #[test]
    fn blocks_are_found_by_what_people_call_them() {
        let labels = |query: &str| blocks(query).into_iter().map(|e| e.label).collect::<Vec<_>>();
        assert_eq!(labels("").len(), 12);
        assert_eq!(labels("todo"), ["Checklist"]);
        assert_eq!(labels("h2"), ["Heading 2"]);
        assert_eq!(labels("pic"), ["Image"]);
        assert!(labels("xyz").is_empty());
    }
}
