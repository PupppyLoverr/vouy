mod activity;
#[cfg(test)]
mod cases;
mod page;

#[cfg(test)]
pub use cases::cases;

pub use page::ProjectView;

use super::View;
use crate::fonts::REGULAR;
use crate::icons;
use crate::kit::{
    Column, Field, ICONS, IconBtn, Item, Table, Txt, above_empty, clock_text, context, digits, empty, focus,
    focus_ring, list_bar, menu, menu_line, menu_title, scroll, space, touch,
};
use crate::parts::{named, project_ring};
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::projects::Project;
use core_model::{Id, Ref, RefKind, time};
use eframe::egui;
use egui::{CornerRadius, Key, Margin, Rect, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2};
use jiff::Timestamp;
use std::collections::HashMap;

const ROW: f32 = 44.0;
const NARROW: f32 = 760.0;
const PERCENT: f32 = 34.0;

/// What a project holds, in numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub open: usize,
    pub done: usize,
    /// Pages and canvases.
    pub things: usize,
    pub changed: Timestamp,
}

impl Tally {
    /// Of all projects at once, so that a long list needs one pass.
    pub fn all(shell: &Shell) -> HashMap<Id, Tally> {
        let ws = &shell.ws;
        let mut all: HashMap<Id, Tally> = ws
            .projects
            .items()
            .iter()
            .map(|p| (p.id.clone(), Tally { changed: p.updated, ..Tally::default() }))
            .collect();
        let mut add = |project: Option<&Id>, at: Timestamp, count: &dyn Fn(&mut Tally)| {
            if let Some(tally) = project.and_then(|id| all.get_mut(id)) {
                tally.changed = tally.changed.max(at);
                count(tally);
            }
        };
        for task in ws.tasks.items() {
            add(task.project.as_ref(), task.updated, &|t| if task.is_done() { t.done += 1 } else { t.open += 1 });
        }
        for page in ws.pages.iter() {
            add(page.project.as_ref(), page.updated, &|t| t.things += 1);
        }
        for board in ws.boards.list() {
            add(board.info.project.as_ref(), board.info.updated, &|t| t.things += 1);
        }
        for event in ws.events.items() {
            add(event.project.as_ref(), event.updated, &|_| {});
        }
        all
    }

    /// How much of its tasks is done, from 0 to 1.
    pub fn share(self) -> f32 {
        self.done as f32 / (self.open + self.done).max(1) as f32
    }
}

pub fn archive(shell: &mut Shell, id: &Id, archived: bool) {
    let label = if archived { "Archive project" } else { "Bring back project" };
    if shell.ws.change::<Project>(label, id, |p| p.archived = archived) && archived {
        shell.offer_undo("Project archived");
    }
}

pub fn set_later(shell: &mut Shell, id: &Id, later: bool) {
    let label = if later { "Set project aside" } else { "Make project active" };
    shell.ws.change::<Project>(label, id, |p| p.set_later(later));
}

/// When something changed, in the words of a narrow column.
pub fn since(at: Timestamp, shell: &Shell) -> String {
    let then = time::local(at);
    let date = then.date();
    match date.until(shell.today).map_or(i32::MAX, |span| span.get_days()) {
        ..=0 => clock_text(then.time(), shell.config.twelve_hour),
        1 => "Yesterday".into(),
        2..=6 => date.strftime("%a").to_string(),
        _ if date.year() == shell.today.year() => date.strftime("%-d %b").to_string(),
        _ => date.strftime("%-d %b %Y").to_string(),
    }
}

/// An icon that a person chose, when this version can draw it.
pub fn known_icon(name: &str) -> Option<&'static str> {
    ICONS.into_iter().find(|known| *known == name)
}

fn project_ref(id: &Id) -> Ref {
    Ref::new(RefKind::Project, id.clone())
}

#[derive(Clone, Copy, PartialEq)]
enum By {
    Name,
    Done,
    Target,
    Open,
    Changed,
}

const BY: [(By, &str); 5] = [
    (By::Changed, "Changed"),
    (By::Name, "Name"),
    (By::Done, "Done"),
    (By::Target, "Target"),
    (By::Open, "Open tasks"),
];

const GROUPS: [&str; 3] = ["Active", "Later", "Archived"];

/// All projects.
pub struct Projects {
    folded: [bool; 3],
    sort: (By, bool),
    filter: Option<String>,
    /// The field to look for a project was just opened.
    opened: bool,
}

impl Default for Projects {
    fn default() -> Self {
        Self { folded: [false, false, true], sort: (By::Changed, false), filter: None, opened: false }
    }
}

impl View for Projects {
    fn draws_bar(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let tallies = Tally::all(shell);
        let open = shell.ws.projects.items().iter().filter(|p| !p.archived).count();
        self.head(ui, shell, open);
        let mut list: Vec<(Project, Tally)> = shell
            .ws
            .projects
            .items()
            .iter()
            .map(|p| (p.clone(), tallies.get(&p.id).copied().unwrap_or_default()))
            .collect();
        let none = list.is_empty();
        let wanted = self.filter.as_deref().unwrap_or_default().trim().to_lowercase();
        list.retain(|(p, _)| format!("{} {}", p.name, p.description).to_lowercase().contains(&wanted));
        self.sort(&mut list);
        if none || (list.is_empty() && !wanted.is_empty()) {
            above_empty(ui);
            if none {
                let text = "Tasks, pages, canvases and events that belong together.";
                if empty(ui, "projects", "No projects yet", text, Some(("plus", "New project"))) {
                    shell.run(Cmd::NewProject);
                }
            } else if empty(ui, "search", "No project matches", "Try a part of the name.", Some(("close", "Show all")))
            {
                self.filter = None;
            }
            return;
        }
        let side = crate::kit::side(ui.available_width()) as i8;
        scroll(ui, "projects", |ui| {
            egui::Frame::new().inner_margin(Margin { left: side, right: side, top: 8, bottom: 40 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                self.table(ui, shell, &list);
            });
        });
    }

    fn leave(&mut self, _shell: &mut Shell) {
        self.filter = None;
    }
}

impl Projects {
    fn head(&mut self, ui: &mut Ui, shell: &mut Shell, open: usize) {
        let narrow = ui.available_width() < 560.0;
        let count = if open > 0 { open.to_string() } else { String::new() };
        list_bar(ui, "Projects", &count, |ui| {
            if super::main_action(ui, "New project", 260.0).clicked() {
                shell.run(Cmd::NewProject);
            }
            let more = IconBtn::new("more", "More").show(ui);
            menu(&more, 200.0, |ui| {
                menu_title(ui, "Sort by");
                for (by, label) in BY {
                    if Item::new(label).checked(self.sort.0 == by).show(ui) {
                        self.sort_by(by);
                    }
                }
                menu_line(ui);
                let label = if self.folded[2] { "Show the archived" } else { "Hide the archived" };
                if Item::new(label).icon("archive").show(ui) {
                    self.folded[2] = !self.folded[2];
                }
            });
            let field = Field::new("find a project", "Find a project").width(if narrow { 120.0 } else { 200.0 });
            let field = field.height(28.0);
            let id = field.id();
            if IconBtn::new("search", "Search the projects").on(self.filter.is_some()).show(ui).clicked() {
                self.opened = self.filter.is_none();
                self.filter = self.opened.then(String::new);
                // A field gives the keyboard up in the frame of a click beside it.
                ui.ctx().request_repaint();
                return;
            }
            if let Some(text) = &mut self.filter {
                if std::mem::take(&mut self.opened) {
                    focus(ui.ctx(), id, "");
                }
                let response = field.show(ui, text);
                if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.filter = None;
                }
            }
        });
    }

    fn sort_by(&mut self, by: By) {
        let up = matches!(by, By::Name | By::Target);
        self.sort = (by, if self.sort.0 == by { !self.sort.1 } else { up });
    }

    fn sort(&self, list: &mut [(Project, Tally)]) {
        let (by, up) = self.sort;
        list.sort_by(|(a, x), (b, y)| {
            let order = match by {
                By::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                By::Done => x.share().total_cmp(&y.share()),
                // Projects without a day stay at the end.
                By::Target => match (a.target(), b.target()) {
                    (Some(a), Some(b)) => a.cmp(&b),
                    (a, b) if up => b.is_some().cmp(&a.is_some()),
                    (a, b) => a.is_some().cmp(&b.is_some()),
                },
                By::Open => x.open.cmp(&y.open),
                By::Changed => x.changed.cmp(&y.changed),
            };
            if up { order } else { order.reverse() }.then_with(|| a.id.cmp(&b.id))
        });
    }

    fn table(&mut self, ui: &mut Ui, shell: &mut Shell, list: &[(Project, Tally)]) {
        let narrow = ui.available_width() < NARROW - 48.0;
        let sorted = |by| (self.sort.0 == by && self.sort != (By::Changed, false)).then_some(self.sort.1);
        let mut columns = vec![
            (By::Name, Column::new("Name", "text", 0.0)),
            (By::Done, Column::new("Done", "done", if narrow { 116.0 } else { 150.0 })),
        ];
        if !narrow {
            columns.push((By::Target, Column::new("Target", "calendar", 110.0)));
        }
        columns.push((By::Open, Column::new("Open", "", if narrow { 60.0 } else { 70.0 }).right()));
        if !narrow {
            columns.push((By::Changed, Column::new("Changed", "", 90.0).right()));
        }
        let shown: Vec<Column> = columns.iter().map(|(by, column)| column.sorted(sorted(*by))).collect();
        let table = Table::new("projects", &shown).row_height(ROW);
        let mut chosen = None;
        for (i, head) in table.head(ui, None) {
            if head.clicked() {
                chosen = Some(columns[i].0);
            }
        }
        if let Some(by) = chosen {
            self.sort_by(by);
        }
        for (group, label) in GROUPS.into_iter().enumerate() {
            let is_here = |p: &Project| match group {
                0 => !p.archived && !p.is_later(),
                1 => !p.archived && p.is_later(),
                _ => p.archived,
            };
            let rows: Vec<_> = list.iter().filter(|(p, _)| is_here(p)).collect();
            if rows.is_empty() {
                continue;
            }
            if fold(ui, label, rows.len(), !self.folded[group]) {
                self.folded[group] = !self.folded[group];
            }
            if !self.folded[group] {
                for (project, tally) in rows {
                    row(ui, shell, &table, &columns, project, *tally);
                }
            }
        }
    }
}

/// The head of a group, which folds what is under it.
fn fold(ui: &mut Ui, label: &str, count: usize, open: bool) -> bool {
    let t = theme();
    space(ui, 10.0);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, true, format!("{label}, {count}"));
        info.selected = Some(open);
        info
    });
    let icon = if open { "chevron-down" } else { "chevron-right" };
    ui.painter().rect_filled(rect.shrink2(vec2(0.0, 3.0)), CornerRadius::same(7), touch(&response));
    icons::paint(ui.painter(), icon, pos2(rect.min.x + 14.5, rect.center().y), 13.0, t.faint, false);
    let name = if open { Txt::section(label) } else { Txt::new(label).muted() };
    let left = rect.min.x + 28.0;
    let width = name.paint_in(ui, rect.with_min_x(left));
    Txt::detail(count.to_string()).even().paint_in(ui, rect.with_min_x(left + width + 7.0));
    if open {
        ui.painter().hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.line));
    }
    focus_ring(ui, &response, rect.shrink2(vec2(0.0, 3.0)), 7);
    response.clicked()
}

fn row(ui: &mut Ui, shell: &mut Shell, table: &Table, columns: &[(By, Column)], project: &Project, tally: Tally) {
    let t = theme();
    let quiet = |text: String| digits(text, 13.0, REGULAR).muted();
    let response = table.row(ui, project.id.as_str(), named(&project.name), false, |ui, i| match columns[i].0 {
        By::Name => {
            ui.spacing_mut().item_spacing.x = 9.0;
            let (sign, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
            project_ring(ui, shell, &project.id, sign.center(), 14.0);
            let name = Txt::new(named(&project.name)).medium().one_line();
            if project.archived { name.muted() } else { name }.show(ui);
            let about = project.description.lines().next().unwrap_or_default();
            if ui.available_width() > 80.0 && !about.trim().is_empty() {
                Txt::detail(about).show(ui);
            }
        }
        By::Done => {
            let room = ui.available_rect_before_wrap();
            let width = room.width().min(120.0) - PERCENT - 8.0;
            let bar = Rect::from_min_size(pos2(room.min.x, room.center().y - 2.0), vec2(width, 4.0));
            let color = if project.archived { t.faint } else { t.tint(project.color).solid };
            share_bar(ui, bar, tally.share(), color, t.selected);
            let words = format!("{} %", (tally.share() * 100.0).round());
            let galley = digits(&words, 12.0, REGULAR).muted().galley(ui, 60.0);
            let at = pos2(bar.max.x + 8.0 + PERCENT - galley.size().x, room.center().y - galley.size().y / 2.0);
            ui.painter().galley(at, galley, t.muted);
        }
        By::Target => {
            if let Some(day) = project.target() {
                quiet(target_words(day, shell, false)).show(ui);
            }
        }
        By::Open => _ = quiet(tally.open.to_string()).show(ui),
        By::Changed => _ = quiet(since(tally.changed, shell)).show(ui),
    });
    let facts = format!("{} of {} tasks done", tally.done, tally.open + tally.done);
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(facts));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let target = project_ref(&project.id);
    if response.clicked() {
        shell.open(&target);
    }
    context(&response, 210.0, |ui| {
        if Item::new("Open").icon("projects").show(ui) {
            shell.open(&target);
        }
        if Item::new("Open in a new tab").icon("external").show(ui) {
            shell.run(Cmd::OpenTab(Route::Project(project.id.clone(), Default::default())));
        }
        project_items(ui, shell, project);
    });
}

/// How much of something is done, as a line.
fn share_bar(ui: &Ui, rect: Rect, share: f32, color: egui::Color32, track: egui::Color32) {
    let round = CornerRadius::same((rect.height() / 2.0) as u8);
    ui.painter().rect_filled(rect, round, track);
    if share > 0.0 {
        let width = (rect.width() * share.min(1.0)).max(rect.height());
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(width, rect.height())), round, color);
    }
}

/// "1 Dec", or "1 Mar 2027" in another year.
fn target_words(day: jiff::civil::Date, shell: &Shell, long: bool) -> String {
    let same = day.year() == shell.today.year();
    day.strftime(match (long, same) {
        (true, true) => "%-d %B",
        (true, false) => "%-d %B %Y",
        (false, true) => "%-d %b",
        (false, false) => "%-d %b %Y",
    })
    .to_string()
}

/// The menu of a project: keep it at hand, set it aside, put it away, bring it
/// back or delete it.
pub fn project_items(ui: &mut Ui, shell: &mut Shell, project: &Project) {
    let target = project_ref(&project.id);
    let kept = shell.is_favorite(&target);
    let label = if kept { "Remove from favorites" } else { "Add to favorites" };
    if Item::new(label).icon("star").show(ui) {
        shell.set_favorite(&target, !kept);
    }
    menu_line(ui);
    if !project.archived {
        let later = project.is_later();
        let label = if later { "Make it active" } else { "Set aside for later" };
        if Item::new(label).icon(if later { "play" } else { "someday" }).show(ui) {
            set_later(shell, &project.id, !later);
        }
    }
    let label = if project.archived { "Bring back" } else { "Archive" };
    if Item::new(label).icon(if project.archived { "restore" } else { "archive" }).show(ui) {
        archive(shell, &project.id, !project.archived);
    }
    menu_line(ui);
    if Item::new("Delete").icon("trash").danger().show(ui) {
        shell.run(Cmd::Delete(vec![target]));
    }
}

#[cfg(test)]
mod tests;
