use crate::commands;
use crate::icons;
use crate::kit::{
    Field, Txt, appear, ask, clock_text, disappear, keycaps, keys, line, menu_title, paint_keycaps, right,
};
use crate::parts::named;
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use crate::tabs::Sign;
use crate::theme::{Level, raised_frame, theme};
use core_model::pages::Shelf;
use core_model::tasks::parse_quick;
use core_model::{Ref, RefKind, search, time};
use eframe::egui;
use egui::{
    Align, Align2, CornerRadius, Frame, Id, Key, Layout, Margin, Modal, Modifiers, Rect, Role, ScrollArea, Sense,
    Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use std::ops::Range;

const WIDTH: f32 = 680.0;
const FIELD: f32 = 58.0;
const FOOT: f32 = 38.0;
const ROW: f32 = 38.0;
const LIST: f32 = 410.0;

/// Finds things and runs commands from the keyboard.
#[derive(Default)]
pub struct Palette {
    open: bool,
    query: String,
    kind: Option<Kind>,
    at: usize,
    entries: Vec<Entry>,
    stale: bool,
}

/// What Tab narrows the list to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Things(RefKind),
    Commands,
}

impl Kind {
    const ALL: [(Kind, &'static str); 7] = [
        (Kind::Things(RefKind::Task), "Tasks"),
        (Kind::Things(RefKind::Event), "Events"),
        (Kind::Things(RefKind::Note), "Notes"),
        (Kind::Things(RefKind::Document), "Documents"),
        (Kind::Things(RefKind::Canvas), "Canvases"),
        (Kind::Things(RefKind::Project), "Projects"),
        (Kind::Commands, "Commands"),
    ];

    fn label(self) -> &'static str {
        Self::ALL.iter().find(|(kind, _)| *kind == self).map_or("", |(_, label)| label)
    }

    /// The one that a typed word begins the name of, or else the first.
    fn next(now: Option<Kind>, typed: &str) -> (Kind, bool) {
        let typed = typed.trim().to_lowercase();
        let named = Self::ALL.iter().find(|(_, label)| typed.len() > 1 && label.to_lowercase().starts_with(&typed));
        if let (None, Some((kind, _))) = (now, named) {
            return (*kind, true);
        }
        let at = now.and_then(|now| Self::ALL.iter().position(|(kind, _)| *kind == now)).map_or(0, |at| at + 1);
        (Self::ALL[at % Self::ALL.len()].0, false)
    }
}

/// The parts of the list, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Open,
    Do,
    Add,
}

impl Part {
    fn of(cmd: &Cmd) -> Self {
        if matches!(cmd, Cmd::Go(_)) { Part::Open } else { Part::Do }
    }

    fn label(self) -> &'static str {
        match self {
            Part::Open => "Open",
            Part::Do => "Do",
            Part::Add => "Add",
        }
    }

    fn most(self) -> usize {
        match self {
            Part::Open => 8,
            Part::Do => 5,
            Part::Add => 3,
        }
    }
}

struct Entry {
    part: Part,
    sign: Sign,
    title: String,
    marks: Vec<Range<usize>>,
    /// The words after the title: a kind, a project or a date.
    note: String,
    /// The keys at the right.
    keys: String,
    act: Act,
}

#[derive(Clone)]
enum Act {
    Run(Cmd),
    Open(Ref),
    /// It is open in another tab.
    Tab(usize),
    MakeTask(String),
    MakeNote(String),
    MakeEvent(String),
}

/// How a row was chosen.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Here,
    NewTab,
}

impl Palette {
    pub fn open(&mut self) {
        *self = Self { open: true, stale: true, ..Self::default() };
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn find(&mut self, shell: &Shell) {
        self.entries.clear();
        let query = self.query.trim();
        let mut best: Option<(i32, String)> = None;
        let mut things: Vec<(i32, Entry)> = Vec::new();
        let mut commands: Vec<(i32, Entry)> = Vec::new();
        let of_kind = |target: &Ref| self.kind.is_none_or(|kind| kind == Kind::Things(target.kind));
        if query.is_empty() && self.kind.is_none() {
            for target in shell.recent() {
                let title = shell.name_of(&target).unwrap_or_default();
                things.push((0, thing(shell, target, title, Vec::new())));
            }
        } else if self.kind != Some(Kind::Commands) {
            let most = if self.kind.is_some() { 200 } else { 20 };
            for hit in search::titles(&shell.ws, query, most).into_iter().filter(|hit| of_kind(&hit.target)) {
                let (title, marks) = shell.shown(&hit);
                things.push((hit.score, thing(shell, hit.target, title, marks)));
            }
        }
        if self.kind.is_none_or(|kind| kind == Kind::Commands) {
            for command in commands::all() {
                let part = Part::of(&command.cmd);
                let found = if query.is_empty() { Some((0, Vec::new())) } else { search::fuzzy(query, command.label) };
                let Some((score, marks)) = found.filter(|_| can_run(shell, &command.cmd)) else { continue };
                let entry = Entry {
                    part,
                    sign: Sign { icon: command.icon, tint: None, ring: None },
                    title: command.label.into(),
                    marks,
                    note: String::new(),
                    keys: command.keys.as_ref().map(keys).unwrap_or_default(),
                    act: Act::Run(command.cmd),
                };
                let list = if part == Part::Open { &mut things } else { &mut commands };
                list.push((score, entry));
            }
        }
        if !query.is_empty() {
            things.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
            commands.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
            let first = [things.first(), commands.first()].into_iter().flatten().max_by_key(|(score, _)| *score);
            best = first.map(|(score, entry)| (*score, entry.title.clone()));
        } else if self.kind.is_none() {
            commands.sort_by_key(|(_, entry)| !of_page(&shell.route, &entry.act));
        }
        if self.kind.is_none() {
            let first = things.first().map(|(_, entry)| entry.act.clone()).filter(|_| !query.is_empty());
            if let Some(Act::Open(target)) = first
                && let Some(entry) = favorite(shell, &target)
            {
                commands.insert(commands.len().min(2), (0, entry));
            }
            things.truncate(Part::Open.most());
            commands.truncate(Part::Do.most());
        }
        self.entries.extend(things.into_iter().chain(commands).map(|(_, entry)| entry));
        if !query.is_empty() && self.kind.is_none() {
            self.entries.extend(additions(shell, query));
        }
        // What fits best is chosen, wherever it stands.
        let is_best = |e: &Entry| best.as_ref().is_some_and(|(_, title)| *title == e.title) && !e.marks.is_empty();
        self.at = self.entries.iter().position(is_best).unwrap_or(0);
        self.stale = false;
    }

    pub fn show(&mut self, shell: &mut Shell) {
        if !self.open {
            return;
        }
        let ctx = shell.ctx.clone();
        self.narrow(&ctx);
        if self.stale {
            self.find(shell);
        }
        let shift_enter = ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Enter));
        let (down, up, words, tab, enter) = ctx.input_mut(|i| {
            (
                i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown),
                i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::ALT, Key::Enter),
                i.consume_key(Modifiers::COMMAND, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        let count = self.entries.len().max(1);
        self.at = (self.at + down + count - up % count) % count;
        let mut show_chosen = down + up > 0;
        let mut clicked = None;
        let mut search = words;

        ask(&ctx);
        let (id, window) = (Id::unique(("dialog", egui::util::hash("palette"))), ctx.content_rect().size());
        let above = (window.y * 0.12).clamp(16.0, 120.0).round();
        let area = Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, above));
        let modal = Modal::new(id).area(area).frame(Frame::NONE).backdrop_color(theme().scrim);
        let shown = modal.show(&ctx, |ui| {
            appear(ui, id);
            raised_frame(ui, Margin::ZERO, 14, Level::Three, |ui| {
                ui.set_width(WIDTH.min(window.x - 32.0));
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                if self.field(ui) {
                    self.find(shell);
                    show_chosen = true;
                }
                line(ui);
                let foot = if window.y < 480.0 { 0.0 } else { FOOT };
                let height = (window.y - above - FIELD - foot - 18.0).clamp(80.0, LIST);
                let (body, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                clicked = self.list(&mut ui.new_child(UiBuilder::new().max_rect(body)), show_chosen);
                if foot > 0.0 {
                    search |= foot_row(ui, shell.config.show_tabs);
                }
            });
        });
        let query = self.query.trim().to_string();
        let how = if tab && shell.config.show_tabs { How::NewTab } else { How::Here };
        let chosen = clicked.or((enter || tab).then_some((self.at, how)));
        if shift_enter && !query.is_empty() {
            self.open = false;
            act(shell, Act::MakeTask(query), How::Here);
        } else if search {
            self.open = false;
            shell.run(if query.is_empty() { Cmd::Go(Route::Search) } else { Cmd::Search(query) });
        } else if let Some((at, how)) = chosen.filter(|(at, _)| *at < self.entries.len()) {
            self.open = false;
            act(shell, self.entries.swap_remove(at).act, how);
        }
        if shown.should_close() {
            self.open = false;
        }
        if !self.open {
            disappear(&ctx, id);
        }
    }

    /// Tab narrows the list to a kind, Backspace in an empty field takes that
    /// back.
    fn narrow(&mut self, ctx: &egui::Context) {
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::Tab) {
            let (kind, typed) = Kind::next(self.kind, &self.query);
            self.kind = Some(kind);
            if typed {
                self.query.clear();
            }
            self.stale = true;
        }
        if self.kind.is_some() && self.query.is_empty() && pressed(Key::Backspace) {
            (self.kind, self.stale) = (None, true);
        }
    }

    /// Returns true when something was typed.
    fn field(&mut self, ui: &mut Ui) -> bool {
        let t = theme();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), FIELD), Sense::hover());
        let middle = rect.center().y;
        icons::paint(ui.painter(), "search", pos2(rect.min.x + 27.0, middle), 20.0, t.muted, false);
        let end = paint_keycaps(ui, pos2(rect.max.x - 18.0, middle), "Esc") - 14.0;
        let mut left = rect.min.x + 50.0;
        if let Some(kind) = self.kind {
            let words = Txt::detail(kind.label()).medium().color(t.text).galley(ui, 160.0);
            let chip = Rect::from_min_size(pos2(left, middle - 12.0), vec2(words.size().x + 16.0, 24.0));
            let response = ui.interact(chip, Id::unique("palette kind"), Sense::hover());
            response.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("Only {}", kind.label())));
            ui.painter().rect_filled(chip, CornerRadius::same(5), t.chosen);
            ui.painter().galley(chip.center() - words.size() / 2.0, words, t.text);
            left = chip.max.x + 10.0;
        }
        let font = crate::fonts::REGULAR.at(18.0);
        let half = ui.fonts_mut(|f| f.row_height(&font)) / 2.0;
        let room = Rect::from_min_max(pos2(left, middle - half), pos2(end, middle + half));
        let mut inside = ui.new_child(UiBuilder::new().max_rect(room));
        let field = Field::new("palette query", "Search or run a command").bare().font(font).width(room.width());
        let response = field.show(&mut inside, &mut self.query);
        response.request_focus();
        response.changed()
    }

    /// Returns what was clicked.
    fn list(&mut self, ui: &mut Ui, show_chosen: bool) -> Option<(usize, How)> {
        let mut clicked = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(4.0);
            let mut part = None;
            for i in 0..self.entries.len() {
                let entry = &self.entries[i];
                if part != Some(entry.part) {
                    if part.is_some() {
                        ui.add_space(4.0);
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.vertical(|ui| menu_title(ui, entry.part.label()));
                    });
                    part = Some(entry.part);
                }
                let response = row(ui, entry, i == self.at);
                if show_chosen && i == self.at {
                    // The first row brings the head over it along.
                    let above = if i == 0 { 40.0 } else { 6.0 };
                    let rect = response.rect;
                    ui.scroll_to_rect(Rect::from_min_max(rect.min - vec2(0.0, above), rect.max + vec2(0.0, 6.0)), None);
                }
                if response.hovered() && ui.input(|i| i.pointer.is_moving()) {
                    self.at = i;
                }
                if response.clicked() {
                    let new = ui.input(|i| i.modifiers.command);
                    clicked = Some((i, if new { How::NewTab } else { How::Here }));
                }
            }
            if self.entries.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    Txt::new("Nothing has these words.").muted().show(ui);
                });
            }
            ui.add_space(8.0);
        });
        clicked
    }
}

/// Returns true when a person wants to search the words inside.
fn foot_row(ui: &mut Ui, tabs: bool) -> bool {
    let t = theme();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), FOOT), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.min.y, Stroke::new(1.0, t.line));
    let layout = Layout::left_to_right(Align::Center);
    let mut foot = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(18.0, 0.0))).layout(layout));
    let wide = rect.width() > 560.0;
    for (keys, word, on) in [("Tab", "Narrow to a kind", true), ("Ctrl Enter", "Open in a new tab", tabs && wide)] {
        if on {
            keycaps(&mut foot, keys);
            foot.add_space(7.0);
            let used = Txt::detail(word).muted().paint_in(&foot, foot.available_rect_before_wrap());
            foot.add_space(used + 16.0);
        }
    }
    right(&mut foot, |ui| {
        let words = Txt::detail("Search the words inside").muted().galley(ui, 200.0);
        let (area, response) = ui.allocate_exact_size(vec2(words.size().x + 26.0, 26.0), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Search the words inside"));
        let color = if response.hovered() { t.text } else { t.muted };
        ui.painter().galley_with_override_text_color(
            pos2(area.min.x, area.center().y - words.size().y / 2.0),
            words,
            color,
        );
        icons::paint(ui.painter(), "arrow-right", pos2(area.max.x - 7.0, area.center().y), 14.0, color, false);
        crate::kit::tooltip(response, "Search the words inside", "Alt Enter").clicked()
    })
}

fn act(shell: &mut Shell, act: Act, how: How) {
    let new = how == How::NewTab;
    match act {
        Act::Run(Cmd::Go(route)) if new => shell.run(Cmd::OpenTab(route)),
        Act::Run(cmd) => shell.run(cmd),
        Act::Open(target) => match shell.route_to(&target).filter(|_| new) {
            Some(route) => shell.run(Cmd::OpenTab(route)),
            None => shell.open(&target),
        },
        Act::Tab(at) => shell.run(Cmd::ShowTab(at)),
        Act::MakeTask(text) => crate::capture::add_task(shell, &text, None),
        Act::MakeNote(title) => {
            let id = shell.ws.pages.create(Shelf::Notes, "", &title, "");
            shell.open(&Ref::new(RefKind::Note, id));
        }
        Act::MakeEvent(text) => crate::capture::add_event(shell, &text),
    }
}

fn thing(shell: &Shell, target: Ref, title: String, marks: Vec<Range<usize>>) -> Entry {
    let tab = shell.route_to(&target).filter(|_| shell.config.show_tabs).and_then(|route| shell.tab_of(&route));
    Entry {
        part: Part::Open,
        sign: shell.sign(&target),
        title: named(&title).into(),
        marks,
        note: if tab.is_some() { "Open now".into() } else { about(shell, &target) },
        keys: String::new(),
        act: tab.map_or(Act::Open(target), Act::Tab),
    }
}

/// "Notes, Garden" or "Task, today at 11:30".
fn about(shell: &Shell, target: &Ref) -> String {
    let ws = &shell.ws;
    let on = |day, at: Option<jiff::civil::Time>| {
        let day = crate::parts::day_in_text(day, shell.today);
        at.map_or(day.clone(), |at| format!("{day} at {}", clock_text(at, shell.config.twelve_hour)))
    };
    let place = |kind: &str, project| match ws.project(project) {
        Some(project) => format!("{kind}, {}", named(&project.name)),
        None => kind.into(),
    };
    match target.kind {
        RefKind::Note | RefKind::Document => {
            let kind = if target.kind == RefKind::Note { "Notes" } else { "Documents" };
            place(kind, ws.pages.get(&target.id).and_then(|page| page.project.as_ref()))
        }
        RefKind::Canvas => {
            place("Canvases", ws.boards.summary(&target.id).and_then(|board| board.info.project.as_ref()))
        }
        RefKind::Project => "Projects".into(),
        RefKind::Task => match ws.tasks.get(&target.id) {
            Some(task) if task.is_done() => "Task, done".into(),
            Some(task) => match task.day() {
                Some(day) => format!("Task, {}", on(day, task.at().filter(|_| task.start.is_some()))),
                None => place("Task", task.project.as_ref()),
            },
            None => "Task".into(),
        },
        RefKind::Event => match ws.events.get(&target.id) {
            Some(event) => {
                let span = event.when.span(&time::local_zone()).filter(|_| !event.when.is_all_day());
                let (day, at) =
                    span.map_or((event.when.first_date(), None), |(start, _)| (start.date(), Some(start.time())));
                format!("Event, {}", on(day, at))
            }
            None => "Event".into(),
        },
    }
}

/// Whether a command has anything to do now.
fn can_run(shell: &Shell, cmd: &Cmd) -> bool {
    let tabs = shell.config.show_tabs;
    match cmd {
        Cmd::Palette => false,
        Cmd::Back => shell.can_go_back(),
        Cmd::Forward => shell.can_go_forward(),
        Cmd::OpenTab(_) => tabs,
        Cmd::CloseTab | Cmd::NextTab | Cmd::PrevTab => tabs && shell.tabs.len() > 1,
        Cmd::ReopenTab => tabs && shell.can_reopen_tab(),
        _ => true,
    }
}

/// Commands that belong to the open page come first.
fn of_page(route: &Route, act: &Act) -> bool {
    let Act::Run(cmd) = act else { return false };
    match route {
        Route::Home(_) | Route::Tasks(_) => matches!(cmd, Cmd::NewTask | Cmd::Capture | Cmd::ToggleTimer),
        Route::Calendar => matches!(cmd, Cmd::NewEvent(_) | Cmd::ImportCalendar),
        Route::Shelf(Shelf::Notes, _) | Route::Journal(_) => {
            matches!(cmd, Cmd::NewNote | Cmd::ImportNotes(Shelf::Notes))
        }
        Route::Shelf(..) => matches!(cmd, Cmd::NewDocument | Cmd::ImportNotes(Shelf::Documents)),
        Route::Canvases => matches!(cmd, Cmd::NewCanvas | Cmd::ImportCanvas),
        Route::Projects | Route::Project(..) => matches!(cmd, Cmd::NewProject | Cmd::NewTask),
        Route::Page(_) | Route::Canvas(_) => matches!(cmd, Cmd::ToggleInspector | Cmd::Undo | Cmd::Save),
        _ => false,
    }
}

/// "Garden: add to favorites", for the first thing that was found.
fn favorite(shell: &Shell, target: &Ref) -> Option<Entry> {
    let title = shell.name_of(target)?;
    let kept = shell.is_favorite(target);
    let words = if kept { "remove from favorites" } else { "add to favorites" };
    Some(Entry {
        part: Part::Do,
        sign: Sign { icon: if kept { "pin-off" } else { "pin" }, tint: None, ring: None },
        title: format!("{}: {words}", named(&title)),
        marks: Vec::new(),
        note: String::new(),
        keys: String::new(),
        act: Act::Run(Cmd::Favorite(target.clone(), !kept)),
    })
}

fn additions(shell: &Shell, query: &str) -> Vec<Entry> {
    let entry = |title: String, note: String, keys: &str, act| Entry {
        part: Part::Add,
        sign: Sign { icon: "plus", tint: None, ring: None },
        title,
        marks: Vec::new(),
        note,
        keys: keys.into(),
        act,
    };
    let task = crate::capture::read_task(shell, query, None);
    let place = crate::capture::place_of(shell, &task);
    let mut list = vec![
        entry(format!("Task: {}", task.title), place, "Shift Enter", Act::MakeTask(query.into())),
        entry(format!("Note: {query}"), "Notes".into(), "", Act::MakeNote(query.into())),
    ];
    let quick = parse_quick(query, shell.today.to_datetime(time::local_now().time()));
    if quick.at.is_some() {
        let event = crate::capture::read_event(shell, query);
        let when = event.when.first_date();
        let note = format!(
            "{} at {}",
            crate::parts::day_in_text(when, shell.today),
            quick.at.map(|at| clock_text(at, shell.config.twelve_hour)).unwrap_or_default()
        );
        list.push(entry(format!("Event: {}", event.title), note, "", Act::MakeEvent(query.into())));
    }
    list
}

fn row(ui: &mut Ui, entry: &Entry, on: bool) -> egui::Response {
    let t = theme();
    let (outer, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, on, &entry.title));
    if !ui.is_rect_visible(outer) {
        return response;
    }
    let rect = outer.shrink2(vec2(8.0, 0.0));
    if on {
        ui.painter().rect_filled(rect, CornerRadius::same(7), t.chosen);
    }
    let middle = rect.center().y;
    entry.sign.paint(ui.painter(), pos2(rect.min.x + 19.0, middle), 17.0, if on { t.text } else { t.muted });
    let mut end = rect.max.x - 10.0;
    let keys = if on && entry.keys.is_empty() { "Enter" } else { &entry.keys };
    if !keys.is_empty() && rect.width() > 340.0 {
        end = paint_keycaps(ui, pos2(end, middle), keys) - 8.0;
    }
    let room = Rect::from_min_max(pos2(rect.min.x + 38.0, rect.min.y), pos2(end, rect.max.y));
    let note = Txt::detail(entry.note.as_str()).muted().one_line();
    let most = if entry.note.is_empty() { room.width() } else { (room.width() - 90.0).max(room.width() * 0.6) };
    let title = Txt::new(entry.title.as_str()).size(14.0).color(t.text).marks(&entry.marks).one_line();
    let title = if on && entry.marks.is_empty() { title.medium() } else { title };
    let words = title.galley(ui, most);
    let used = words.size().x;
    ui.painter().galley(pos2(room.min.x, middle - words.size().y / 2.0), words, t.text);
    if !entry.note.is_empty() {
        note.paint_in(ui, room.with_min_x(room.min.x + used + 11.0));
    }
    crate::kit::row_ring(ui, &response, rect, 7);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::testing::app_with;
    use core_model::Workspace;
    use core_model::config::Config;
    use core_model::projects::{Project, Tint};
    use core_model::tasks::Task;
    use egui::Event;
    use egui::accesskit::Role as Kind;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    fn fill(ws: &mut Workspace) {
        let project = ws.put("Add", Project::new("Garden plan", Tint::Green));
        ws.put("Add", Task { project: Some(project), ..Task::new("Tidy the garden shed") });
        ws.pages.create(Shelf::Notes, "", "Garden layout", "Three beds along the wall.\n");
    }

    fn typed(name: &str, size: [f32; 2], text: &str) -> Harness<'static, App> {
        let mut harness = app_with(name, size, Config::default(), fill);
        harness.run_steps(3);
        harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
        harness.run_steps(3);
        if !text.is_empty() {
            harness.event(Event::Text(text.into()));
            harness.run_steps(3);
        }
        harness
    }

    /// What is listed, from the top.
    fn listed(harness: &Harness<'static, App>) -> Vec<String> {
        let mut rows: Vec<_> = harness.query_all_by(|n| n.role() == Kind::ListBoxOption).collect();
        rows.sort_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y));
        rows.iter().filter_map(|n| n.accesskit_node().label()).collect()
    }

    #[test]
    fn things_come_before_what_can_be_done_and_places() {
        let harness = typed("palette-groups", [1180.0, 760.0], "garden");
        let rows = listed(&harness);
        let at = |title: &str| rows.iter().position(|r| r == title).unwrap_or_else(|| panic!("{title} in {rows:?}"));
        assert!(at("Garden plan") < 3 && at("Garden layout") < 3 && at("Tidy the garden shed") < 3);
        assert!(at("Tidy the garden shed") < at("Task: garden") && at("Task: garden") < at("Note: garden"));
        let top = |label: &str| harness.get_by_label(label).rect().min.y;
        assert!(top("Open") < top("Do") && top("Do") < top("Add"));
    }

    #[test]
    fn a_place_that_fits_best_is_chosen_under_the_things_to_do() {
        let harness = typed("palette-best", [1180.0, 760.0], "trash");
        let chosen =
            harness.get_by(|n| n.role() == Kind::ListBoxOption && n.toggled() == Some(egui::accesskit::Toggled::True));
        assert_eq!(chosen.accesskit_node().label().as_deref(), Some("Open the trash"));
    }

    #[test]
    fn the_arrows_go_around() {
        let mut harness = typed("palette-around", [1180.0, 760.0], "garden");
        let count = harness.state().shell.ws.tasks.items().len();
        harness.key_press(Key::ArrowUp);
        harness.run_steps(2);
        harness.key_press(Key::ArrowDown);
        harness.run_steps(2);
        let to = listed(&harness).iter().position(|row| row == "Task: garden").unwrap();
        for _ in 0..to {
            harness.key_press(Key::ArrowDown);
            harness.run_steps(2);
        }
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        assert_eq!(harness.state().shell.ws.tasks.items().len(), count + 1);
    }

    #[test]
    fn tab_narrows_to_a_kind_and_backspace_takes_it_back() {
        let mut harness = typed("palette-kind", [1180.0, 760.0], "garden");
        harness.key_press(Key::Tab);
        harness.run_steps(3);
        assert_eq!(listed(&harness), ["Tidy the garden shed"]);
        assert!(harness.query_by_label("Only Tasks").is_some());
        for _ in 0.."garden".len() + 1 {
            harness.key_press(Key::Backspace);
            harness.run_steps(2);
        }
        assert!(harness.query_by_label("Only Tasks").is_none() && listed(&harness).len() > 3);
        harness.event(Event::Text("comm".into()));
        harness.run_steps(2);
        harness.key_press(Key::Tab);
        harness.run_steps(3);
        assert!(harness.query_by_label("Only Commands").is_some());
        assert!(listed(&harness).contains(&"Save now".to_string()));
    }

    #[test]
    fn keys_open_a_tab_add_a_task_or_go_to_the_search() {
        let press = |name: &str, modifiers| {
            let mut harness = typed(name, [1180.0, 760.0], "garden layout");
            harness.key_press_modifiers(modifiers, Key::Enter);
            harness.run_steps(4);
            harness
        };
        let tab = press("palette-tab", Modifiers::COMMAND);
        assert!(matches!(tab.state().shell.route, Route::Page(_)));
        assert_eq!(tab.state().shell.tabs.len(), 2);
        let task = press("palette-task", Modifiers::SHIFT);
        assert!(task.state().shell.ws.tasks.items().iter().any(|t| t.title == "garden layout"));
        let search = press("palette-words", Modifiers::ALT);
        assert_eq!(search.state().shell.route, Route::Search);
    }

    #[test]
    #[ignore = "draws pictures to look at"]
    fn looks_of_the_palette() {
        use core_model::config::ThemeChoice;
        for (theme, look) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            for (name, size, text) in [
                ("wide", [1440.0, 900.0], "garden"),
                ("project", [1440.0, 900.0], "sample garden plan"),
                ("small", [480.0, 800.0], "garden"),
                ("tiny", [320.0, 240.0], ""),
            ] {
                let config = Config { theme, ..Config::default() };
                let mut harness = app_with(&format!("look-pal-{name}-{look}"), size, config, |ws| {
                    fill(ws);
                    crate::samples::add(ws);
                });
                harness.run_steps(3);
                for cmd in [Cmd::Go(Route::Canvases), Cmd::Go(Route::Home(None)), Cmd::Palette] {
                    harness.state_mut().shell.run(cmd);
                    harness.run_steps(4);
                }
                if !text.is_empty() {
                    harness.event(Event::Text(text.into()));
                }
                harness.run_steps(3);
                crate::testing::shot(&mut harness, &format!("palette-{name}-{look}"));
            }
        }
    }
}
