use super::View;
use super::projects::{known_icon, since};
use crate::icons;
use crate::kit::{
    Btn, Field, IconBtn, Row, Txt, above_empty, checkbox, column, empty, focus, focus_ring, section_with, space, touch,
    warmth,
};
use crate::parts::{hours_in_words, named, project_ring, toggle_done};
use crate::route::icon_of;
use crate::shell::{Cmd, Shell};
use crate::theme::{mix, theme};
use core_model::calendar::{Event, Occurrence, occurrences};
use core_model::pages::Shelf;
use core_model::projects::Tint;
use core_model::search::{self, Hit};
use core_model::{Ref, RefKind, Workspace, time};
use eframe::egui;
use egui::{
    Align, CornerRadius, Key, Layout, Modifiers, Rect, Role, Sense, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use jiff::civil::Date;
use std::collections::HashSet;
use std::time::{Duration, Instant};

const WIDTH: f32 = 760.0;
const ROW: f32 = 40.0;
/// With a line of text under the title.
const TALL: f32 = 56.0;
const HEAD: f32 = 44.0;
/// Where the words of a row begin.
const WORDS: f32 = 37.0;
/// The most results of one kind while all kinds are shown.
const FEW: usize = 5;
/// Rows outside the view that are laid out too, so that Tab can reach them.
const EXTRA: usize = 2;
const PAGE: usize = 8;
/// The most results that are fetched. Nobody reads further, they type more.
const MOST: usize = 200;
/// A search that took longer than this waits for a pause in typing.
const QUICK: Duration = Duration::from_millis(10);
const PAUSE: f64 = 0.12;
/// The most of a search text that a message repeats.
const REPEAT: usize = 60;
/// How many searches are remembered, and what under.
const SEARCHES: usize = 6;
const SAVED: &str = "searches";

const OPERATORS: [&str; 4] = ["type:", "tag:", "project:", "is:"];

const KINDS: [(RefKind, &str, &str); 6] = [
    (RefKind::Task, "Tasks", "type:task"),
    (RefKind::Event, "Events", "type:event"),
    (RefKind::Note, "Notes", "type:note"),
    (RefKind::Document, "Documents", "type:document"),
    (RefKind::Canvas, "Canvases", "type:canvas"),
    (RefKind::Project, "Projects", "type:project"),
];

/// Finds anything in the workspace while a person types.
#[derive(Default)]
pub struct Search {
    text: String,
    kind: Option<RefKind>,
    at: usize,
    lines: Vec<Line>,
    /// How many of each kind there are, in the order of `KINDS`.
    counts: [usize; KINDS.len()],
    /// There are more results than were counted.
    cut: bool,
    made_from: Option<Wanted>,
    typed: f64,
    took: Duration,
    here: bool,
}

/// What the results are for.
#[derive(Clone, PartialEq)]
struct Wanted {
    text: String,
    kind: Option<RefKind>,
    stamp: Stamp,
}

/// Changes whenever something that can be found changed.
type Stamp = (u64, usize, u64);

/// One result with everything its row shows.
struct Line {
    hit: Hit,
    /// The project and the day.
    note: String,
    /// The end of `note` that a narrow row keeps.
    date: String,
    icon: &'static str,
    tint: Option<Tint>,
    done: bool,
    /// The date of a repeating event that opens.
    day: Option<Date>,
}

/// What stands under each other in the list.
#[derive(Clone, Copy)]
enum Part {
    /// The place in `KINDS`.
    Head(usize),
    /// The place in `lines`.
    Row(usize),
}

impl Search {
    pub fn look_for(&mut self, text: String) {
        (self.text, self.kind, self.at, self.here) = (text, None, 0, false);
    }
}

impl View for Search {
    fn draws_bar(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let field =
            Field::new("search everything", "Search everything").icon("search").height(40.0).size(16.0).tail(32.0);
        let id = field.id();
        if !std::mem::replace(&mut self.here, true) {
            focus(ui.ctx(), id, &self.text);
        }
        let keys = if ui.memory(|m| m.has_focus(id)) { Keys::take(ui) } else { Keys::default() };
        let top = if ui.available_width() < 560.0 { 14.0 } else { 46.0 };
        centered(ui, |ui| {
            space(ui, top);
            let response = field.show(ui, &mut self.text);
            let cleared = !self.text.is_empty() && clear(ui, response.rect);
            if response.changed() || cleared {
                (self.at, self.typed) = (0, ui.input(|i| i.time));
            }
            let escaped = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape));
            if cleared || (escaped && !self.text.is_empty()) {
                self.text.clear();
                focus(ui.ctx(), id, "");
            }
            space(ui, 12.0);
        });
        self.refresh(ui, shell, keys.enter);
        let parts = self.parts();
        let rows: Vec<usize> =
            parts.iter().filter_map(|part| if let Part::Row(i) = part { Some(*i) } else { None }).collect();
        self.at = keys.step(self.at, rows.len());
        let mut chosen = keys.enter.then(|| rows.get(self.at).copied()).flatten();
        if !self.is_blank() && self.counts.iter().any(|n| *n > 0) {
            centered(ui, |ui| self.kinds(ui, id));
        }
        column(ui, "search results", WIDTH, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.is_blank() {
                self.searches(ui, shell, id);
            }
            if self.lines.is_empty() {
                self.nothing(ui, shell);
                return;
            }
            if self.is_blank() {
                heading(ui, "Recent", "", |_| {});
            }
            let here = rows.get(self.at).copied();
            let clicked = self.list(ui, shell, &parts, here, keys.moved());
            chosen = chosen.or(clicked);
            if self.is_blank() {
                space(ui, 14.0);
                let help = "Add #tag, type:task, project:name, is:done or -word to narrow a search down.";
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(10.0);
                    Txt::detail(help).lines(3).show(ui);
                });
            }
            space(ui, 40.0);
        });
        if let Some(line) = chosen.and_then(|i| self.lines.get(i)) {
            if !self.is_blank() {
                remember(shell, self.text.trim());
            }
            line.open(shell);
        }
    }

    fn leave(&mut self, _shell: &mut Shell) {
        self.here = false;
    }
}

impl Search {
    /// Nothing to look for yet, also when an operator or a quote is only begun.
    fn is_blank(&self) -> bool {
        self.text
            .split_whitespace()
            .all(|word| word == "#" || word.chars().all(is_quote) || OPERATORS.contains(&word.to_lowercase().as_str()))
    }

    /// Searches again when the text or the workspace changed. After a slow
    /// search it waits until the person stops typing, unless it is `urgent`.
    fn refresh(&mut self, ui: &Ui, shell: &mut Shell, urgent: bool) {
        let text = if self.is_blank() { "" } else { self.text.trim() };
        let wanted = Wanted { text: text.into(), kind: self.kind, stamp: stamp(&shell.ws) };
        if self.made_from.as_ref() == Some(&wanted) {
            return;
        }
        let typing = self.made_from.as_ref().is_some_and(|made| made.text != wanted.text);
        let waited = ui.input(|i| i.time) - self.typed;
        if typing && !urgent && self.took > QUICK && waited < PAUSE {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(PAUSE - waited));
            return;
        }
        let started = Instant::now();
        let hits = if wanted.text.is_empty() { recent(shell) } else { self.find(shell, &wanted) };
        self.lines = hits.into_iter().map(|hit| Line::new(shell, hit)).collect();
        self.took = started.elapsed();
        self.made_from = Some(wanted);
    }

    fn find(&mut self, shell: &mut Shell, wanted: &Wanted) -> Vec<Hit> {
        let mut hits = search::search(&mut shell.ws, &wanted.text, MOST);
        self.cut = hits.len() == MOST;
        once(&mut hits);
        self.counts = KINDS.map(|(kind, ..)| hits.iter().filter(|h| h.target.kind == kind).count());
        let Some((kind, _, word)) = KINDS.iter().find(|(kind, ..)| wanted.kind == Some(*kind)) else {
            return hits;
        };
        if self.cut {
            hits = search::search(&mut shell.ws, &format!("{word} {}", wanted.text), MOST);
            once(&mut hits);
        }
        hits.retain(|h| h.target.kind == *kind);
        hits
    }

    /// All kinds under their heads, the kind with the best result first, or
    /// one kind to its end.
    fn parts(&self) -> Vec<Part> {
        if self.is_blank() || self.kind.is_some() {
            return (0..self.lines.len()).map(Part::Row).collect();
        }
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
            let kind = KINDS.iter().position(|(kind, ..)| *kind == line.hit.target.kind).unwrap_or(0);
            match groups.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, rows)) if rows.len() < FEW => rows.push(i),
                Some(_) => {}
                None => groups.push((kind, vec![i])),
            }
        }
        let one = |(kind, rows): (usize, Vec<usize>)| {
            std::iter::once(Part::Head(kind)).chain(rows.into_iter().map(Part::Row))
        };
        groups.into_iter().flat_map(one).collect()
    }

    /// The results. Only what is in view is laid out. Returns the one that was
    /// clicked.
    fn list(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        parts: &[Part],
        here: Option<usize>,
        moved: bool,
    ) -> Option<usize> {
        let height = |part: &Part| match part {
            Part::Head(_) => HEAD,
            Part::Row(i) => self.lines[*i].height(),
        };
        let start = ui.cursor().min.y;
        let mut tops = vec![start];
        for part in parts {
            tops.push(tops[tops.len() - 1] + height(part));
        }
        let view = ui.clip_rect();
        let first = tops.partition_point(|y| *y <= view.min.y).saturating_sub(1 + EXTRA).min(parts.len());
        let last = (tops.partition_point(|y| *y < view.max.y) + EXTRA).clamp(first, parts.len());
        if moved && let Some(i) = parts.iter().position(|part| matches!(part, Part::Row(i) if Some(*i) == here)) {
            // The head comes into view with its first row.
            let above = if i > 0 && matches!(parts[i - 1], Part::Head(_)) { i - 1 } else { i };
            let x = ui.cursor().min.x;
            ui.scroll_to_rect(Rect::from_min_max(pos2(x, tops[above]), pos2(x + 1.0, tops[i + 1])), None);
        }
        let (mut clicked, mut only) = (None, None);
        ui.add_space(tops[first] - start);
        for part in &parts[first..last] {
            match part {
                Part::Head(at) => {
                    let (kind, label, _) = KINDS[*at];
                    let all = self.number(self.counts[*at]);
                    space(ui, HEAD - 32.0);
                    heading(ui, label, &all, |ui| {
                        if self.counts[*at] > FEW && Btn::word(&format!("Show all {all}")).show(ui).clicked() {
                            only = Some(kind);
                        }
                    });
                }
                Part::Row(i) => {
                    if self.lines[*i].show(ui, shell, Some(*i) == here) {
                        clicked = Some(*i);
                    }
                }
            }
        }
        ui.add_space(tops[parts.len()] - tops[last]);
        if only.is_some() {
            (self.kind, self.at) = (only, 0);
        }
        clicked
    }

    fn number(&self, count: usize) -> String {
        format!("{count}{}", if self.cut { "+" } else { "" })
    }

    /// The filter by kind.
    fn kinds(&mut self, ui: &mut Ui, field: egui::Id) {
        let all = [(None, "All", self.counts.iter().sum())];
        let kinds = KINDS.iter().zip(self.counts).map(|((kind, label, _), n)| (Some(*kind), *label, n));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            for (kind, label, n) in all.into_iter().chain(kinds) {
                if tab(ui, label, &self.number(n), kind == self.kind, n == 0) {
                    (self.kind, self.at) = (kind, 0);
                    // The arrows go on in the list after a click.
                    if ui.input(|i| i.pointer.any_click()) {
                        ui.memory_mut(|m| m.request_focus(field));
                    }
                }
            }
        });
    }

    /// What was looked for before.
    fn searches(&mut self, ui: &mut Ui, shell: &mut Shell, field: egui::Id) {
        let before = searches(shell);
        if before.is_empty() {
            return;
        }
        let mut gone = false;
        heading(ui, "Recent searches", "", |ui| {
            gone = Btn::word("Clear").name("Clear the recent searches").show(ui).clicked()
        });
        if gone {
            shell.ws.set_state(SAVED, Vec::<String>::new().into());
        }
        space(ui, 4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            ui.add_space(10.0);
            for text in before {
                let short: String = text.chars().take(28).collect();
                let label = if short == text { short } else { format!("{}…", short.trim_end()) };
                let name = format!("Search for {text}");
                if Btn::secondary(&label).name(&name).show(ui).clicked() {
                    (self.text, self.at) = (text, 0);
                    focus(ui.ctx(), field, &self.text);
                }
            }
        });
        space(ui, 12.0);
    }

    fn repeated(&self) -> String {
        let text = self.text.trim();
        match text.char_indices().nth(REPEAT) {
            Some((end, _)) => format!("{}…", text[..end].trim_end()),
            None => text.into(),
        }
    }

    /// The text has more than plain words, so it is no title for a note.
    fn is_narrowed(&self) -> bool {
        let text = self.text.to_lowercase();
        text.contains(is_quote) || text.contains('#') || OPERATORS.iter().any(|operator| text.contains(operator))
    }

    fn nothing(&mut self, ui: &mut Ui, shell: &mut Shell) {
        above_empty(ui);
        if self.is_blank() {
            let text = "Finds the words in all pages, tasks, events and canvases.";
            empty(ui, "search", "Search everything", text, None);
        } else if self.kind.is_some() && self.counts.iter().any(|n| *n > 0) {
            let text = format!("\"{}\" is in other things.", self.repeated());
            if empty(ui, "search", "Nothing of this kind", &text, Some(("filter", "Show everything"))) {
                self.kind = None;
            }
        } else if self.is_narrowed() {
            empty(ui, "search", "Nothing found", &format!("Nothing fits {}.", self.repeated()), None);
        } else {
            let text = format!("Nothing has \"{}\" in it.", self.repeated());
            if empty(ui, "search", "Nothing found", &text, Some(("notes", "Write a note about it"))) {
                let id = shell.ws.pages.create(Shelf::Notes, "", self.text.trim(), "");
                shell.open(&Ref::new(RefKind::Note, id));
            }
        }
    }
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\u{201c}' | '\u{201d}' | '\u{201e}')
}

fn stamp(ws: &Workspace) -> Stamp {
    let (mut open, mut steps) = (0, 0);
    for board in ws.boards.open_boards() {
        (open, steps) = (open + 1, steps + board.seq());
    }
    (ws.generation(), open, steps)
}

/// Keeps the best place that was found in each canvas.
fn once(hits: &mut Vec<Hit>) {
    let mut seen = HashSet::new();
    hits.retain(|hit| hit.target.kind != RefKind::Canvas || seen.insert(hit.target.id.clone()));
}

fn recent(shell: &Shell) -> Vec<Hit> {
    let hit = |target: Ref| Hit {
        title: shell.name_of(&target).unwrap_or_default(),
        target,
        node: None,
        title_marks: Vec::new(),
        snippet: String::new(),
        snippet_marks: Vec::new(),
        score: 0,
    };
    shell.recent().into_iter().map(hit).collect()
}

impl Line {
    fn new(shell: &Shell, mut hit: Hit) -> Self {
        let ws = &shell.ws;
        let (mut project, mut date, mut day, mut about) = (None, String::new(), None, String::new());
        let (mut icon, mut tint, mut done) = (icon_of(hit.target.kind), None, false);
        let id = &hit.target.id;
        match hit.target.kind {
            RefKind::Note | RefKind::Document => {
                if let Some(page) = ws.pages.get(id) {
                    (project, date, about) = (page.project.as_ref(), since(page.updated, shell), page.excerpt.clone());
                    if let Some((name, color)) = page.icon() {
                        icon = known_icon(name).unwrap_or(icon);
                        tint = color;
                    }
                }
            }
            RefKind::Task => {
                if let Some(task) = ws.tasks.get(id) {
                    (project, done) = (task.project.as_ref(), task.is_done());
                    date = match task.day() {
                        Some(day) => time::friendly_date(day, shell.today),
                        None if task.is_someday() => "Someday".into(),
                        None => String::new(),
                    };
                    about = task.description.lines().next().unwrap_or_default().into();
                }
            }
            RefKind::Event => {
                if let Some(event) = ws.events.get(id) {
                    (project, tint) = (event.project.as_ref(), Some(event.color));
                    let next = next_time(event, shell.today);
                    let first = next.as_ref().map_or_else(|| event.when.first_date(), |o| o.start.date());
                    date = time::friendly_date(first, shell.today);
                    if let Some(next) = &next {
                        date += &format!(", {}", hours_in_words(next, first, shell.config.twelve_hour));
                    }
                    about = event.location.clone();
                    day = next.map(|o| o.key);
                }
            }
            RefKind::Project => {
                if let Some(found) = ws.projects.get(id) {
                    (date, about) = (since(found.updated, shell), found.description.clone());
                }
            }
            RefKind::Canvas => {
                if let Some(board) = ws.boards.summary(id) {
                    (project, date) = (board.info.project.as_ref(), since(board.info.updated, shell));
                    about = board.info.description.clone();
                    if about.is_empty() && board.objects > 0 {
                        about = count(board.objects, "object");
                    }
                }
            }
        }
        if hit.snippet.is_empty() {
            hit.snippet = about.trim().into();
        }
        (hit.title, hit.title_marks) = shell.shown(&hit);
        if hit.title.is_empty() {
            hit.title = "Untitled".into();
        }
        let project = ws.project(project).map(|p| named(&p.name).to_string());
        let note: Vec<String> = project.into_iter().chain((!date.is_empty()).then(|| date.clone())).collect();
        Self { hit, note: note.join(", "), date, icon, tint, done, day }
    }

    fn height(&self) -> f32 {
        if self.hit.snippet.is_empty() { ROW } else { TALL }
    }

    fn open(&self, shell: &mut Shell) {
        match &self.hit.node {
            Some(node) => shell.run(Cmd::OpenNode(self.hit.target.id.clone(), node.clone())),
            None => {
                if self.hit.target.kind == RefKind::Event {
                    shell.peek_day = self.day;
                }
                shell.open(&self.hit.target);
            }
        }
    }

    /// Returns whether it was clicked.
    fn show(&self, ui: &mut Ui, shell: &mut Shell, selected: bool) -> bool {
        let t = theme();
        let hit = &self.hit;
        let id = ("found", hit.target.id.as_str(), hit.node.as_ref().map(|n| n.as_str()));
        let row = Row::new(id, &hit.title).height(self.height()).selected(selected);
        let mut toggled = false;
        let response = row.show(ui, |ui, _| {
            let room = ui.max_rect();
            let line = |y: f32, from: f32, to: f32| {
                Rect::from_min_max(pos2(from, room.min.y + y - 10.0), pos2(to.max(from + 1.0), room.min.y + y + 10.0))
            };
            let first = if hit.snippet.is_empty() { 20.0 } else { 18.0 };
            let is_task = hit.target.kind == RefKind::Task;
            let sign = pos2(room.min.x + 8.0, room.min.y + first);
            match hit.target.kind {
                RefKind::Task => {
                    let place = Rect::from_center_size(sign + vec2(0.5, 0.0), Vec2::splat(24.0));
                    let layout = Layout::centered_and_justified(egui::Direction::LeftToRight);
                    let mut box_ui = ui.new_child(UiBuilder::new().id_salt("done").max_rect(place).layout(layout));
                    let label = format!("Done: {}", hit.title);
                    toggled = checkbox(&mut box_ui, self.done, &label, t.good).clicked();
                }
                RefKind::Project => project_ring(ui, shell, &hit.target.id, sign, 14.0),
                _ => {
                    let ink = self.tint.map_or(t.muted, |tint| t.tint(tint).solid);
                    icons::paint(ui.painter(), self.icon, sign, 16.0, ink, false);
                }
            }
            let left = room.min.x + WORDS - 10.0;
            let note = if room.width() < 520.0 { &self.date } else { &self.note };
            let note = Txt::detail(note.as_str()).galley(ui, room.width() * 0.4);
            let end = room.max.x - note.size().x;
            let at = pos2(end, room.min.y + first - note.size().y / 2.0 - 0.5);
            ui.painter().galley(at, note, t.faint);
            let mut title = Txt::new(hit.title.as_str()).marks(&hit.title_marks);
            if !is_task {
                title = title.medium();
            } else if self.done {
                title = title.faint().strike(true);
            }
            title.paint_in(ui, line(first, left, end - 14.0));
            if !hit.snippet.is_empty() {
                let text = Txt::new(hit.snippet.as_str()).size(13.0).muted().marks(&hit.snippet_marks).lit();
                text.paint_in(ui, line(37.0, left, room.max.x));
            }
        });
        if toggled {
            toggle_done(shell, &hit.target.id);
        }
        response.clicked() && !toggled
    }
}

/// The searches that led somewhere, the last one first.
fn searches(shell: &Shell) -> Vec<String> {
    let saved = shell.ws.state(SAVED).cloned().unwrap_or_default();
    serde_json::from_value(saved).unwrap_or_default()
}

fn remember(shell: &mut Shell, text: &str) {
    let mut list = searches(shell);
    list.retain(|one| !one.eq_ignore_ascii_case(text));
    list.insert(0, text.into());
    list.truncate(SEARCHES);
    shell.ws.set_state(SAVED, list.into());
}

fn heading(ui: &mut Ui, title: &str, note: &str, tools: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(10.0);
        ui.allocate_ui(vec2(ui.available_width() - 10.0, 32.0), |ui| section_with(ui, title, note, tools));
    });
}

/// The appearance a person most likely means: the next one, or the first one
/// when it is over.
fn next_time(event: &Event, today: Date) -> Option<Occurrence> {
    let zone = time::local_zone();
    let within = |from, days| occurrences(event, from, time::add_days(from, days), &zone).into_iter().next();
    within(today, 400).or_else(|| within(time::add_days(event.when.first_date(), -1), 400))
}

fn count(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// Which keys that move through a list were pressed.
#[derive(Default)]
struct Keys {
    down: usize,
    up: usize,
    enter: bool,
}

impl Keys {
    fn take(ui: &Ui) -> Self {
        ui.input_mut(|i| {
            let mut count = |key| i.count_and_consume_key(Modifiers::NONE, key);
            let down = count(Key::ArrowDown) + count(Key::PageDown) * PAGE;
            let up = count(Key::ArrowUp) + count(Key::PageUp) * PAGE;
            Self { down, up, enter: count(Key::Enter) > 0 }
        })
    }

    fn moved(&self) -> bool {
        self.down + self.up > 0
    }

    fn step(&self, at: usize, count: usize) -> usize {
        (at + self.down).min(count.saturating_sub(1)).saturating_sub(self.up)
    }
}

/// The same column as the results, but it does not scroll.
fn centered(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    crate::kit::lane(ui, WIDTH, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

fn clear(ui: &mut Ui, field: Rect) -> bool {
    let at = Rect::from_center_size(pos2(field.max.x - 22.0, field.center().y), Vec2::splat(26.0));
    let mut child = ui.new_child(UiBuilder::new().id_salt("clear search").max_rect(at));
    IconBtn::new("close", "Clear").small().show(&mut child).clicked()
}

/// A word with how much there is of it.
fn tab(ui: &mut Ui, label: &str, count: &str, on: bool, none: bool) -> bool {
    let t = theme();
    let clear = egui::Color32::PLACEHOLDER;
    let name = Txt::control(label).color(clear).galley(ui, 200.0);
    let number = Txt::new(count).size(13.0).line(20.0).one_line().color(clear).galley(ui, 80.0);
    let width = name.size().x + number.size().x + 6.0 + 22.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width.round(), 28.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, format!("{label}, {count}")));
    let warm = warmth(ui.ctx(), response.id, response.hovered());
    ui.painter().rect_filled(rect, CornerRadius::same(7), if on { t.picked } else { touch(&response) });
    let ink = match (on, none) {
        (true, _) => t.text,
        (_, true) => mix(t.faint, t.text, warm),
        _ => mix(t.muted, t.text, warm),
    };
    let at = pos2(rect.min.x + 11.0, rect.center().y - 10.0);
    let after = at + vec2(name.size().x + 6.0, 0.0);
    ui.painter().galley_with_override_text_color(at, name, ink);
    ui.painter().galley_with_override_text_color(after, number, t.faint);
    focus_ring(ui, &response, rect, 7);
    response.clicked()
}

/// Rows of one height. Only the ones in view are laid out. `reveal` scrolls to
/// a row. Returns the first answer that `row` gives.
pub fn long_list<R>(
    ui: &mut Ui,
    count: usize,
    height: f32,
    reveal: Option<usize>,
    mut row: impl FnMut(&mut Ui, usize) -> Option<R>,
) -> Option<R> {
    let start = ui.cursor().min;
    if let Some(at) = reveal.filter(|at| *at < count) {
        let top = pos2(start.x, start.y + at as f32 * height);
        ui.scroll_to_rect(Rect::from_min_size(top, vec2(1.0, height)), None);
    }
    let view = ui.clip_rect();
    let at = |y: f32| ((y - start.y) / height).floor().max(0.0) as usize;
    let first = at(view.min.y).saturating_sub(EXTRA).min(count);
    let last = (at(view.max.y) + 1 + EXTRA).clamp(first, count);
    let mut answer = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.add_space(first as f32 * height);
            for i in first..last {
                answer = answer.take().or(row(ui, i));
            }
            ui.add_space((count - last) as f32 * height);
        });
    });
    answer
}

#[cfg(test)]
mod tests {
    use crate::App;
    use crate::route::Route;
    use crate::shell::Cmd;
    use crate::testing::{app_with, open, shot};
    use core_model::calendar::{Event as Appointment, Recurrence, When};
    use core_model::canvas::{Info, Kind, Node};
    use core_model::config::{Config, ThemeChoice};
    use core_model::pages::Shelf;
    use core_model::tasks::Task;
    use core_model::{Actor, Ref, RefKind, Workspace, search, time};
    use eframe::egui::accesskit::Role;
    use eframe::egui::{Event, Key, Modifiers};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    const FIELD: &str = "Search everything";

    fn garden(ws: &mut Workspace) {
        crate::samples::add(ws);
        ws.pages.create(Shelf::Notes, "", "Compost", "Leaves and grass, no potatoes that were ill.\n");
        ws.put("Add", Task::new("Peel the potatoes"));
    }

    fn at_search(name: &str, size: [f32; 2], config: Config) -> Harness<'static, App> {
        let mut harness = app_with(name, size, config, garden);
        harness.run();
        harness.state_mut().shell.run(Cmd::Go(Route::Search));
        harness.run_steps(4);
        harness
    }

    fn type_in(harness: &mut Harness<'static, App>, text: &str) {
        harness.get_by_role_and_label(Role::TextInput, FIELD).type_text(text);
        harness.run_steps(4);
    }

    fn rows(harness: &Harness<'static, App>) -> Vec<String> {
        let left = harness.get_by_role_and_label(Role::TextInput, FIELD).rect().min.x - 1.0;
        let rows = harness.query_all_by_role(Role::ListItem).filter(|row| row.rect().min.x >= left);
        rows.filter_map(|row| row.accesskit_node().label()).collect()
    }

    #[test]
    fn typing_finds_every_kind_and_chips_narrow_it_down() {
        let mut harness = at_search("search-kinds", [1180.0, 760.0], Config::default());
        assert!(harness.get_by_role_and_label(Role::TextInput, FIELD).is_focused());
        type_in(&mut harness, "potatoes");
        let all = rows(&harness);
        for title in
            ["Order seed potatoes", "Peel the potatoes", "Compost", "Sample: Seed list", "Sample: Planting guide"]
        {
            assert!(all.iter().any(|t| t == title), "{title} is missing in {all:?}");
        }
        shot(&mut harness, "search-dark");
        harness.get_by_label("Tasks, 2").click();
        harness.run_steps(3);
        assert_eq!(rows(&harness).len(), 2);
        harness.get_by_label("All, 6").click();
        harness.run_steps(3);
        assert_eq!(rows(&harness).len(), 6);
    }

    #[test]
    fn arrows_and_enter_work_from_the_field() {
        let mut harness = at_search("search-keys", [1180.0, 760.0], Config::default());
        type_in(&mut harness, "type:note sample");
        assert_eq!(rows(&harness).len(), 3);
        let third = rows(&harness)[2].clone();
        harness.key_press(Key::ArrowDown);
        harness.run_steps(2);
        harness.key_press(Key::ArrowDown);
        harness.run_steps(2);
        assert!(harness.get_by_role_and_label(Role::TextInput, FIELD).is_focused(), "the field keeps the keyboard");
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        let shell = &harness.state().shell;
        // The page of a day opens in the journal.
        let opened = match &shell.route {
            Route::Journal(Some(day)) => shell.ws.pages.journal(*day).map(|page| page.id.clone()),
            Route::Page(id) => Some(id.clone()),
            other => panic!("{other:?}"),
        };
        assert_eq!(shell.name_of(&Ref::new(RefKind::Note, opened.unwrap())), Some(third));
    }

    #[test]
    fn an_object_on_a_canvas_opens_in_view() {
        let mut harness = at_search("search-canvas", [1180.0, 760.0], Config::default());
        type_in(&mut harness, "rain barrel");
        assert_eq!(rows(&harness), ["Sample: Garden map"]);
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        let shell = &harness.state().shell;
        let canvas = shell.ws.boards.list()[0].info.id.clone();
        assert_eq!(shell.route, Route::Canvas(canvas));
    }

    #[test]
    fn a_canvas_stands_there_once_and_hours_are_words() {
        let mut harness = at_search("search-once", [1180.0, 760.0], Config::default());
        let day = time::today();
        let when = When::Time { start: day.at(10, 0, 0, 0), end: day.at(12, 0, 0, 0), zone: "UTC".into() };
        harness.state_mut().shell.ws.put("Add", Appointment::new("Garden walk", when));
        type_in(&mut harness, "garden");
        let maps = rows(&harness).iter().filter(|row| row.contains("Garden map")).count();
        assert_eq!(maps, 1, "{:?}", rows(&harness));
        let texts: Vec<String> = crate::views::tasks::tests::drawn(&harness).into_iter().map(|t| t.0).collect();
        assert!(texts.iter().any(|text| text.contains("10:00 to 12:00")), "{texts:?}");
    }

    #[test]
    fn the_text_is_there_when_coming_back_and_typing_replaces_it() {
        let mut harness = at_search("search-back", [1180.0, 760.0], Config::default());
        type_in(&mut harness, "compost");
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        assert!(matches!(harness.state().shell.route, Route::Page(_)));
        harness.state_mut().shell.run(Cmd::Back);
        harness.run_steps(4);
        assert_eq!(rows(&harness), ["Compost"]);
        type_in(&mut harness, "nursery");
        assert_eq!(rows(&harness), ["Call with the nursery"]);
        harness.key_press(Key::Escape);
        harness.run_steps(4);
        assert!(harness.query_by_label("Recent").is_some(), "Escape clears the text");
        assert!(rows(&harness).contains(&"Compost".to_string()));
    }

    #[test]
    fn results_follow_changes_in_the_workspace() {
        let mut harness = at_search("search-live", [1180.0, 760.0], Config::default());
        type_in(&mut harness, "lighthouse");
        assert!(rows(&harness).is_empty());
        let task = harness.state_mut().shell.ws.put("Add", Task::new("Paint the lighthouse"));
        harness.run_steps(3);
        assert_eq!(rows(&harness), ["Paint the lighthouse"]);
        let info = Info::new("Coast");
        let canvas = harness.state_mut().shell.ws.boards.create(info);
        harness.run_steps(2);
        let ws = &mut harness.state_mut().shell.ws;
        let mut draft = ws.boards.open(&canvas, &mut Vec::new()).unwrap().edit(Actor::Human, "Add");
        draft.put(Node::new(Kind::Sticky { text: "A lighthouse".into() }, 0.0, 0.0));
        draft.commit().unwrap();
        harness.run_steps(3);
        assert_eq!(rows(&harness).len(), 2);
        harness.state_mut().shell.ws.remove(&[core_model::Ref::new(RefKind::Task, task)]);
        harness.run_steps(3);
        assert_eq!(rows(&harness), ["Coast"]);
    }

    #[test]
    fn a_repeating_event_opens_at_its_next_date() {
        let today = time::today();
        let first = time::add_days(today, -21);
        let mut harness = app_with("search-repeat", [1180.0, 760.0], Config::default(), |ws| {
            let mut event = Appointment::new("Choir", When::Day { first, last: first });
            event.repeats = Some(Recurrence::new(core_model::calendar::Frequency::Weekly));
            ws.put("Add", event);
        });
        harness.run();
        harness.state_mut().shell.run(Cmd::Go(Route::Search));
        harness.run_steps(4);
        type_in(&mut harness, "choir");
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        let shell = &harness.state().shell;
        assert_eq!(shell.peek.as_ref().map(|p| p.kind), Some(RefKind::Event));
        assert_eq!(shell.peek_day, Some(today));
    }

    #[test]
    fn nothing_found_offers_a_note() {
        let mut harness = at_search("search-none", [1180.0, 760.0], Config::default());
        type_in(&mut harness, "xylophone");
        shot(&mut harness, "search-nothing");
        harness.get_by_label("Write a note about it").click();
        harness.run_steps(4);
        let ws = &harness.state().shell.ws;
        assert!(ws.pages.iter().any(|p| p.title == "xylophone"));
        assert!(matches!(harness.state().shell.route, Route::Page(_)));
    }

    #[test]
    fn enter_opens_what_fits_the_text_that_was_just_typed() {
        let mut harness = at_search("search-fast", [1180.0, 760.0], Config::default());
        type_in(&mut harness, "compost");
        harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        harness.run_steps(2);
        harness.input_mut().events.push(Event::Text("nursery".into()));
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        let shell = &harness.state().shell;
        assert_eq!(shell.route, Route::Search);
        let peek = shell.peek.as_ref().and_then(|p| shell.ws.title_of(p));
        assert_eq!(peek.as_deref(), Some("Call with the nursery"));
    }

    #[test]
    fn a_begun_operator_or_quote_is_nothing_to_look_for_yet() {
        let mut harness = at_search("search-begun", [1180.0, 760.0], Config::default());
        type_in(&mut harness, "compost");
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        for (i, text) in ["type:", "Tag:", "is:", "project:", "#", "\"", "\"\"", "type: \""].into_iter().enumerate() {
            harness.state_mut().shell.run(Cmd::Go(Route::Search));
            harness.run_steps(3);
            harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
            harness.run_steps(2);
            type_in(&mut harness, text);
            assert_eq!(rows(&harness), ["Compost"], "{text}");
            assert!(harness.query_by_label("Recent").is_some(), "{text}");
            if i == 0 {
                shot(&mut harness, "search-begun");
            }
        }
    }

    #[test]
    fn odd_text_finds_what_it_says_and_offers_no_odd_note() {
        let mut harness = at_search("search-odd", [1180.0, 760.0], Config::default());
        for (text, found) in [
            ("\"seed potatoes\"", Some("Order seed potatoes")),
            ("\"seed potatoes", Some("Order seed potatoes")),
            ("\"potatoes seed\"", None),
            ("project:nothing", None),
            ("type:x", None),
            ("#nothing", None),
            ("a", Some("Compare drip hoses")),
            ("a]z", None),
        ] {
            harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
            harness.run_steps(2);
            type_in(&mut harness, text);
            match found {
                Some(title) => assert!(rows(&harness).iter().any(|t| t == title), "{text}: {:?}", rows(&harness)),
                None => assert!(rows(&harness).is_empty(), "{text}: {:?}", rows(&harness)),
            }
            let plain = !text.contains(['"', '#', ':']);
            assert_eq!(harness.query_by_label("Write a note about it").is_some(), found.is_none() && plain, "{text}");
        }
    }

    #[test]
    fn a_long_text_is_not_repeated_whole() {
        let mut harness = at_search("search-wordy", [1180.0, 760.0], Config::default());
        type_in(&mut harness, &"lighthouse ".repeat(400));
        shot(&mut harness, "search-wordy");
        let said = harness.get_by_label_contains("Nothing has").accesskit_node().value().unwrap();
        assert!(said.chars().count() < 90 && said.contains('…'), "{said}");
    }

    #[test]
    fn a_long_list_lays_out_only_what_is_in_view() {
        let mut harness = app_with("search-long", [1180.0, 760.0], Config::default(), |ws| {
            for i in 0..300 {
                ws.put("Add", Task::new(format!("Stone {i}")));
            }
        });
        harness.run();
        harness.state_mut().shell.run(Cmd::Go(Route::Search));
        harness.run_steps(4);
        type_in(&mut harness, "stone");
        harness.get_by_label("Tasks, 200+").click();
        harness.run_steps(3);
        assert!(rows(&harness).len() > 10);
        assert!(rows(&harness).len() < 24, "{}", rows(&harness).len());
        let last = rows(&harness).len();
        for _ in 0..6 {
            harness.key_press(Key::PageDown);
            harness.run_steps(3);
        }
        assert!(rows(&harness).len() > last / 2);
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        assert!(harness.state().shell.peek.is_some());
    }

    #[test]
    fn a_long_group_is_cut_and_shown_whole() {
        let mut harness = app_with("search-whole", [1180.0, 760.0], Config::default(), |ws| {
            for i in 0..9 {
                ws.put("Add", Task::new(format!("Stone {i}")));
            }
            ws.pages.create(Shelf::Notes, "", "Stone wall", "A wall.\n");
        });
        harness.run();
        harness.state_mut().shell.run(Cmd::Go(Route::Search));
        harness.run_steps(4);
        type_in(&mut harness, "stone");
        assert_eq!(rows(&harness).len(), 6);
        harness.get_by_label("Show all 9").click();
        harness.run_steps(3);
        assert_eq!(rows(&harness).len(), 9);
    }

    #[test]
    fn a_task_is_completed_among_the_results() {
        let mut harness = at_search("search-tick", [1180.0, 760.0], Config::default());
        type_in(&mut harness, "peel");
        harness.get_by_role_and_label(Role::CheckBox, "Done: Peel the potatoes").click();
        harness.run_steps(3);
        let ws = &harness.state().shell.ws;
        assert!(ws.tasks.items().iter().any(|t| t.title == "Peel the potatoes" && t.is_done()));
        assert_eq!(harness.state().shell.route, Route::Search);
        assert!(harness.state().shell.peek.is_none());
    }

    #[test]
    fn what_was_looked_for_is_offered_again() {
        let mut harness = at_search("search-again", [1180.0, 760.0], Config::default());
        type_in(&mut harness, "compost");
        harness.key_press(Key::Enter);
        harness.run_steps(3);
        harness.state_mut().shell.run(Cmd::Go(Route::Search));
        harness.run_steps(3);
        harness.key_press(Key::Escape);
        harness.run_steps(3);
        harness.get_by_label("Search for compost").click();
        harness.run_steps(4);
        assert_eq!(rows(&harness), ["Compost"]);
        harness.key_press(Key::Escape);
        harness.run_steps(3);
        harness.get_by_label("Clear the recent searches").click();
        harness.run_steps(3);
        assert!(harness.query_by_label("Search for compost").is_none());
    }

    #[test]
    fn it_looks_right_in_every_size() {
        let light = Config { theme: ThemeChoice::Light, ..Config::default() };
        let mut harness = at_search("search-light", [1180.0, 760.0], light);
        type_in(&mut harness, "garden");
        shot(&mut harness, "search-light");
        let mut harness = at_search("search-narrow", [480.0, 700.0], Config::default());
        type_in(&mut harness, "garden");
        shot(&mut harness, "search-narrow");
        let mut harness = at_search("search-wide", [1600.0, 900.0], Config { zoom: 1.5, ..Config::default() });
        type_in(&mut harness, "beans");
        shot(&mut harness, "search-zoom");
        let mut harness = at_search("search-recent", [1180.0, 760.0], Config::default());
        for item in ["Compost", "Sample: Garden plan", "Sample: Garden map", "Sample: Planting guide"] {
            harness.state_mut().shell.run(Cmd::Go(Route::Search));
            harness.run_steps(3);
            type_in(&mut harness, item);
            harness.key_press(Key::Enter);
            harness.run_steps(3);
        }
        harness.state_mut().shell.run(Cmd::Go(Route::Search));
        harness.run_steps(3);
        harness.key_press(Key::Backspace);
        harness.run_steps(3);
        shot(&mut harness, "search-recent");
    }

    /// Prints how long searches take. Run it with
    /// `cargo test -p desktop -- --ignored --nocapture measure_search`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure_search_in_a_large_workspace() {
        let folder = std::env::var("SEARCH_WORKSPACE").expect("a folder made with the seed example");
        let mut harness = open(folder.as_ref(), [1180.0, 760.0], Config::default(), |_| {});
        harness.run_steps(2);
        let ws = &mut harness.state_mut().shell.ws;
        println!("{} pages, {} tasks, {} events", ws.pages.len(), ws.tasks.items().len(), ws.events.items().len());
        let time = |what: &str, ws: &mut Workspace, query: &str, limit: usize| {
            let start = std::time::Instant::now();
            let hits = search::search(ws, query, limit).len();
            println!("{what} \"{query}\" limit {limit}: {hits} hits in {:?}", start.elapsed());
        };
        time("first", ws, "copper lantern", super::MOST);
        let start = std::time::Instant::now();
        let mut steps = 1;
        while !search::prepare(ws, std::time::Duration::from_millis(10)) {
            steps += 1;
        }
        println!("reading everything: {steps} steps, {:?}", start.elapsed());
        for query in ["g", "ga", "gar", "garden", "garden h", "garden harvest", "garden harvest 4321", "xyzzy"] {
            for limit in [60, super::MOST] {
                time("then", ws, query, limit);
            }
        }
    }
}
