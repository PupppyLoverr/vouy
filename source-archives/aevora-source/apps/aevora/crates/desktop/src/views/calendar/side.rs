//! The tasks beside the calendar, by project or by day. They can be pulled to a
//! day or an hour.

use crate::icons;
use crate::kit::{
    Btn, Field, Item, MONTH, SmallMonth, Txt, checkbox_sized, context, digits, drag, fade_ends, focus, focus_ring,
    length_text, menu, menu_line, menu_scroll, menu_title, plan_menu, row_ring, side_label, start_over, submitted,
    touch, walk, walk_sense,
};
use crate::parts::{agenda, fit_task, last_day, named, paint_when, project_ring, quick_marks, task_facts, task_when};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::views::details::act::{self, task_menu};
use crate::{capture, parts};
use core_model::projects::Tint;
use core_model::tasks::{Priority, Task, TaskView};
use core_model::time::{self, add_days};
use core_model::{Id as Key, Ref, RefKind};
use eframe::egui;
use egui::{
    Context, CornerRadius, Id, Modifiers, Popup, Rect, Response, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use jiff::civil::Date;
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const STATE: &str = "calendar.side";
const PAD: f32 = 12.0;
const TAB: f32 = 28.0;
const HEAD: f32 = 42.0;
const ROW: f32 = 34.0;
/// From this height of the window on the small month is open at first.
const HIGH: f32 = 860.0;
/// Below this width a row says either its day or its length.
const SLIM: f32 = 300.0;

/// How the list is shown.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    view: TaskView,
    done: bool,
    by_day: bool,
    sort: Sort,
    folded: Vec<String>,
    /// Nothing until the person opened or folded the small month.
    month: Option<bool>,
    width: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sort {
    #[default]
    Day,
    Priority,
    Name,
}

impl Sort {
    const ALL: [(Sort, &'static str, &'static str); 3] =
        [(Sort::Day, "day", "By day"), (Sort::Priority, "priority", "By priority"), (Sort::Name, "name", "By name")];
}

impl Look {
    fn read(shell: &Shell) -> Self {
        let state = shell.ws.state(STATE);
        let get = |key: &str| state.and_then(|state| state.get(key));
        let text = |key: &str| get(key).and_then(Value::as_str);
        let folded = get("folded").and_then(Value::as_array).into_iter().flatten();
        Self {
            view: match text("show") {
                Some("inbox") => TaskView::Inbox,
                Some("today") => TaskView::Today,
                Some(id) => shell
                    .ws
                    .projects
                    .items()
                    .iter()
                    .find(|p| p.id.as_str() == id && !p.archived)
                    .map_or(TaskView::All, |p| TaskView::Project(p.id.clone())),
                None => TaskView::All,
            },
            done: get("done").and_then(Value::as_bool).unwrap_or(false),
            by_day: text("group") == Some("day"),
            sort: Sort::ALL.iter().find(|(_, name, _)| text("sort") == Some(name)).map_or(Sort::Day, |s| s.0),
            folded: folded.filter_map(|one| Some(one.as_str()?.to_string())).collect(),
            month: get("month").and_then(Value::as_bool),
            width: get("width").and_then(Value::as_f64).map_or(Side::WIDTH, |width| width as f32),
        }
    }

    fn write(&self, shell: &mut Shell) {
        let show = match &self.view {
            TaskView::Inbox => "inbox",
            TaskView::Today => "today",
            TaskView::Project(id) => id.as_str(),
            _ => "all",
        };
        let sort = Sort::ALL.iter().find(|(sort, ..)| *sort == self.sort).map_or("day", |s| s.1);
        let mut state = json!({
            "show": show,
            "done": self.done,
            "group": if self.by_day { "day" } else { "project" },
            "sort": sort,
            "folded": self.folded,
            "width": self.width,
        });
        if let Some(open) = self.month {
            state["month"] = open.into();
        }
        shell.ws.set_state(STATE, state);
    }

    fn turn(&mut self, key: &str) {
        match self.folded.iter().position(|one| one == key) {
            Some(at) => _ = self.folded.remove(at),
            None => self.folded.push(key.into()),
        }
    }
}

/// What a group of rows is about.
#[derive(Clone, Debug, PartialEq)]
enum About {
    Project(Key),
    NoProject,
    Late,
    Day(Date),
    NoDay,
    /// Only one group, which the head has named already.
    Nothing,
}

impl About {
    fn key(&self) -> String {
        match self {
            About::Project(id) => id.as_str().into(),
            About::NoProject => "no project".into(),
            About::Late => "late".into(),
            About::Day(day) => day.to_string(),
            About::NoDay => "no day".into(),
            About::Nothing => String::new(),
        }
    }
}

/// What the list shows. It is worked out again only when something changes.
struct Facts {
    all: usize,
    inbox: usize,
    today: usize,
    projects: HashMap<Key, usize>,
    groups: Vec<(About, Vec<Key>)>,
}

impl Facts {
    fn count(&self, view: &TaskView) -> usize {
        match view {
            TaskView::Inbox => self.inbox,
            TaskView::Today => self.today,
            TaskView::Project(id) => self.projects.get(id).copied().unwrap_or(0),
            _ => self.all,
        }
    }
}

type Known = (u64, Date, TaskView, (bool, bool, Sort));

fn facts(ui: &Ui, shell: &Shell, look: &Look) -> Arc<Facts> {
    let id = Id::unique("what stands beside the calendar");
    let key: Known = (shell.ws.generation(), shell.today, look.view.clone(), (look.done, look.by_day, look.sort));
    if let Some((known, facts)) = ui.data(|d| d.get_temp::<(Known, Arc<Facts>)>(id))
        && known == key
    {
        return facts;
    }
    let facts = Arc::new(work_out(shell, look));
    ui.data_mut(|d| d.insert_temp(id, (key, facts.clone())));
    facts
}

fn work_out(shell: &Shell, look: &Look) -> Facts {
    let (tasks, today) = (shell.ws.tasks.items(), shell.today);
    let of = |view: TaskView| tasks.iter().filter(|t| view.holds(t, today)).count();
    let mut projects: HashMap<Key, usize> = HashMap::new();
    for task in tasks.iter().filter(|t| !t.is_done()) {
        if let Some(id) = &task.project {
            *projects.entry(id.clone()).or_default() += 1;
        }
    }
    let shown = |task: &Task| {
        // What is done is asked as if it were open.
        look.view.holds(task, today)
            || (look.done && task.is_done() && look.view.holds(&Task { done: None, ..task.clone() }, today))
    };
    let mut list: Vec<&Task> = tasks.iter().filter(|t| shown(t)).collect();
    let when = |t: &Task| (t.day().unwrap_or(Date::MAX), t.at().is_none(), t.at());
    match look.sort {
        Sort::Day => list.sort_by_key(|t| (t.is_done(), !is_important(t), when(t), Reverse(t.priority), t.created)),
        Sort::Priority => list.sort_by_key(|t| (t.is_done(), Reverse(t.priority), when(t), t.created)),
        Sort::Name => list.sort_by_cached_key(|t| (t.is_done(), t.title.to_lowercase(), t.created)),
    }
    let groups = match look.view {
        _ if look.by_day => by_day(&list, today),
        TaskView::Project(_) | TaskView::Inbox => vec![(About::Nothing, ids(&list))],
        _ => by_project(shell, &list, look.view == TaskView::All),
    };
    let groups = groups.into_iter().filter(|(about, list)| !list.is_empty() || matches!(about, About::Project(_)));
    Facts {
        all: of(TaskView::All),
        inbox: of(TaskView::Inbox),
        today: of(TaskView::Today),
        projects,
        groups: groups.collect(),
    }
}

/// These carry a mark and stand first.
fn is_important(task: &Task) -> bool {
    task.priority >= Priority::Medium
}

fn ids(list: &[&Task]) -> Vec<Key> {
    list.iter().map(|t| t.id.clone()).collect()
}

/// `all` keeps the projects without a task, so that every project has its place.
fn by_project(shell: &Shell, list: &[&Task], all: bool) -> Vec<(About, Vec<Key>)> {
    let open = shell.ws.projects.items().iter().filter(|p| !p.archived);
    let mut groups: Vec<(About, Vec<Key>)> = open
        .map(|project| {
            let own = list.iter().filter(|t| t.project.as_ref() == Some(&project.id));
            (About::Project(project.id.clone()), own.map(|t| t.id.clone()).collect::<Vec<_>>())
        })
        .filter(|(_, own)| all || !own.is_empty())
        .collect();
    let known = |t: &Task| shell.ws.project(t.project.as_ref()).is_some_and(|p| !p.archived);
    let rest: Vec<&Task> = list.iter().filter(|t| !known(t)).copied().collect();
    let alone = groups.is_empty();
    groups.push((if alone { About::Nothing } else { About::NoProject }, ids(&rest)));
    groups
}

fn by_day(list: &[&Task], today: Date) -> Vec<(About, Vec<Key>)> {
    let (mut late, mut free) = (Vec::new(), Vec::new());
    let mut days: BTreeMap<Date, Vec<Key>> = BTreeMap::new();
    for task in list {
        match task.day() {
            None => free.push(task.id.clone()),
            Some(day) if !task.is_done() && day < today => late.push(task.id.clone()),
            Some(day) => days.entry(day).or_default().push(task.id.clone()),
        }
    }
    let days = days.into_iter().map(|(day, list)| (About::Day(day), list));
    std::iter::once((About::Late, late)).chain(days).chain([(About::NoDay, free)]).collect()
}

// The task that the pointer is on

fn shown() -> Id {
    Id::unique("the list beside the calendar")
}

fn pointed() -> Id {
    Id::unique("lit task")
}

/// Says that the pointer is on a task, in the list or between the hours, so that
/// it stands out in both.
pub fn point_at(ctx: &Context, task: &Key) {
    let pass = ctx.cumulative_pass_nr();
    let before = ctx.data(|d| d.get_temp::<(Key, u64)>(pointed()));
    ctx.data_mut(|d| d.insert_temp(pointed(), (task.clone(), pass)));
    if before.is_none_or(|(known, _)| known != *task) {
        ctx.request_repaint();
    }
}

/// Whether the pointer is on this task, wherever that is.
pub fn is_pointed(ctx: &Context, task: &Key) -> bool {
    let lit = ctx.data(|d| d.get_temp::<(Key, u64)>(pointed()));
    lit.is_some_and(|(known, pass)| known == *task && pass + 1 >= ctx.cumulative_pass_nr())
}

pub struct Side;

impl Side {
    pub const WIDTH: f32 = 320.0;
    pub const LEAST: f32 = 260.0;
    pub const MOST: f32 = 440.0;

    /// How wide the person made the list.
    pub fn width(shell: &Shell) -> f32 {
        Look::read(shell).width.clamp(Self::LEAST, Self::MOST)
    }

    pub fn set_width(shell: &mut Shell, width: f32) {
        let mut look = Look::read(shell);
        look.width = width.clamp(Self::LEAST, Self::MOST);
        look.write(shell);
    }

    /// The field for a new task.
    pub fn field() -> Id {
        Field::new("new task beside the calendar", "").id()
    }

    /// Whether the list was drawn in the frame before this one, or is in this.
    pub fn is_shown(ctx: &Context) -> bool {
        let pass = ctx.cumulative_pass_nr();
        ctx.data(|d| d.get_temp::<u64>(shown())).is_some_and(|at| at + 1 >= pass)
    }

    pub fn show(ui: &mut Ui, shell: &mut Shell) {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(shown(), pass));
        let before = Look::read(shell);
        let mut look = before.clone();
        let facts = facts(ui, shell, &look);
        let area = ui.available_rect_before_wrap();
        let inner = area.shrink2(vec2(PAD, 0.0));
        let mut top = ui.new_child(UiBuilder::new().id_salt("over the list").max_rect(inner));
        top.spacing_mut().item_spacing = Vec2::ZERO;
        tabs(&mut top, shell, &facts, &mut look);
        top.add_space(14.0);
        head(&mut top, &facts, shell, &mut look);
        top.add_space(6.0);
        write(&mut top, shell, &look);
        top.add_space(10.0);
        let y = top.min_rect().max.y;

        let open = look.month.unwrap_or(ui.ctx().content_rect().height() >= HIGH);
        let foot = 42.0 + if open { MONTH + 8.0 } else { 0.0 };
        let foot = Rect::from_min_max(pos2(inner.min.x, area.max.y - foot), inner.max);
        let room = Rect::from_min_max(pos2(area.min.x, y), pos2(area.max.x, foot.min.y));
        if room.height() > 0.0 {
            let mut list = ui.new_child(UiBuilder::new().id_salt("tasks beside the days").max_rect(room));
            rows(&mut list, shell, &facts, &mut look);
        }
        let mut under = ui.new_child(UiBuilder::new().id_salt("month beside the days").max_rect(foot));
        under.spacing_mut().item_spacing = Vec2::ZERO;
        if month(&mut under, shell, open) {
            look.month = Some(!open);
        }
        ui.advance_cursor_after_rect(area);
        if look != before {
            look.write(shell);
            ui.ctx().request_repaint();
        }
    }
}

// The filters

fn tab(ui: &mut Ui, id: Id, at: egui::Pos2, name: &str, count: usize, on: bool) -> Response {
    let (words, number) = tab_words(ui, name, count, on);
    let size = vec2(words.size().x + number.size().x + 21.0, TAB);
    let rect = Rect::from_min_size(at, size);
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, format!("{name}, {count}")));
    let t = theme();
    let fill = if on { t.selected } else { touch(&response) };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    let y = |high: f32| rect.center().y - high / 2.0;
    let x = rect.min.x + 8.0;
    let ink = if on { t.text } else { t.muted };
    let end = x + words.size().x + 5.0;
    ui.painter().galley(pos2(x, y(words.size().y)), words, ink);
    ui.painter().galley(pos2(end, y(number.size().y)), number, t.faint);
    focus_ring(ui, &response, rect, 7);
    response
}

fn tab_words(ui: &Ui, name: &str, count: usize, on: bool) -> (Arc<egui::Galley>, Arc<egui::Galley>) {
    let t = theme();
    let words = Txt::control(name).color(if on { t.text } else { t.muted }).one_line();
    let words = if on { words.medium() } else { words };
    (words.galley(ui, 120.0), digits(count.to_string(), 12.0, crate::fonts::REGULAR).faint().galley(ui, 60.0))
}

fn tabs(ui: &mut Ui, shell: &Shell, facts: &Facts, look: &mut Look) {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), TAB));
    let views = [("All", TaskView::All), ("Inbox", TaskView::Inbox), ("Today", TaskView::Today)];
    let mut views: Vec<(String, TaskView)> = views.map(|(name, view)| (name.to_string(), view)).to_vec();
    let projects = shell.ws.projects.items().iter().filter(|p| !p.archived);
    views.extend(projects.map(|p| (named(&p.name).to_string(), TaskView::Project(p.id.clone()))));
    let widths: Vec<f32> = views
        .iter()
        .map(|(name, view)| {
            let (words, number) = tab_words(ui, name, facts.count(view), true);
            words.size().x + number.size().x + 23.0
        })
        .collect();
    let more = 30.0;
    let room = rect.width() + 8.0;
    let fits = |least: f32| {
        let mut used = 0.0;
        widths
            .iter()
            .take_while(|width| {
                used += **width;
                used <= room - least
            })
            .count()
    };
    let mut shown = if fits(0.0) == views.len() { views.len() } else { fits(more).max(1) };
    // The chosen one is never only behind "More".
    let chosen = views.iter().position(|(_, view)| *view == look.view).unwrap_or(0);
    let mut order: Vec<usize> = (0..shown).collect();
    if chosen >= shown {
        let wide = |order: &[usize]| order.iter().map(|i| widths[*i]).sum::<f32>();
        while order.len() > 1 && wide(&order) + widths[chosen] > room - more {
            order.pop();
        }
        order.push(chosen);
        shown = order.len();
    }
    // The words begin at the edge of what is under them.
    let mut at = rect.min - vec2(8.0, 0.0);
    for i in &order {
        let (name, view) = &views[*i];
        let id = Id::unique(("filter beside the calendar", name, *i));
        if tab(ui, id, at, name, facts.count(view), *view == look.view).clicked() {
            look.view = view.clone();
        }
        at.x += widths[*i];
    }
    if shown == views.len() {
        return;
    }
    let place = Rect::from_min_size(pos2(at.x, rect.min.y), vec2(more, TAB));
    let mut own = ui.new_child(UiBuilder::new().id_salt("more filters").max_rect(place));
    let opener = crate::kit::IconBtn::new("more", "More filters").small().show(&mut own);
    menu(&opener, 230.0, |ui| {
        menu_scroll(ui, 360.0, |ui| {
            for (i, (name, view)) in views.iter().enumerate().filter(|(i, _)| !order.contains(i)) {
                let color = match view {
                    TaskView::Project(id) => shell.ws.project(Some(id)).map(|p| theme().tint(p.color).solid),
                    _ => None,
                };
                let count = facts.count(view).to_string();
                let item = Item::new(name).keys(count);
                let item = match color {
                    Some(color) => item.dot(color),
                    None => item.icon(if i == 1 { "inbox" } else { "today" }),
                };
                if item.show(ui) {
                    look.view = view.clone();
                }
            }
        });
    });
}

fn name_of(shell: &Shell, view: &TaskView) -> String {
    match view {
        TaskView::Inbox => "Inbox".into(),
        TaskView::Today => "Today".into(),
        TaskView::Project(id) => named(shell.ws.project(Some(id)).map_or("", |p| &p.name)).into(),
        _ => "All".into(),
    }
}

fn head(ui: &mut Ui, facts: &Facts, shell: &Shell, look: &mut Look) {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 32.0));
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut tools = ui.new_child(UiBuilder::new().id_salt("display").max_rect(rect).layout(layout));
    let opener = Btn::plain("Display").icon("sliders").small().show(&mut tools);
    menu(&opener, 200.0, |ui| {
        if Item::new("Show done tasks").checked(look.done).show(ui) {
            look.done = !look.done;
        }
        menu_line(ui);
        menu_title(ui, "Group");
        for (name, by_day) in [("By project", false), ("By day", true)] {
            if Item::new(name).checked(look.by_day == by_day).show(ui) {
                look.by_day = by_day;
            }
        }
        menu_line(ui);
        menu_title(ui, "Sort");
        for (sort, _, name) in Sort::ALL {
            // "By day" would be there twice.
            let name = if sort == Sort::Day { "By date and hour" } else { name };
            if Item::new(name).checked(look.sort == sort).show(ui) {
                look.sort = sort;
            }
        }
    });
    let t = theme();
    let (name, count) = (name_of(shell, &look.view), facts.count(&look.view).to_string());
    let number = digits(count, 18.0, crate::fonts::REGULAR).line(24.0).faint().galley(ui, 80.0);
    let room = opener.rect.min.x - rect.min.x - number.size().x - 16.0;
    let words = Txt::view(name).size(18.0).line(24.0).semibold().one_line().galley(ui, room.max(20.0));
    let y = rect.center().y - 12.0;
    let end = rect.min.x + words.size().x + 8.0;
    ui.painter().galley(pos2(rect.min.x, y), words, t.text);
    ui.painter().galley(pos2(end, y), number, t.faint);
}

/// The field for a new task, which goes to what the list shows.
fn write(ui: &mut Ui, shell: &mut Shell, look: &Look) {
    let ctx = ui.ctx().clone();
    let kept = Side::field().with("words");
    let mut words = ctx.data(|d| d.get_temp::<String>(kept)).unwrap_or_default();
    let free = !shell.busy && !ctx.text_edit_focused() && !Popup::is_any_open(&ctx);
    if free
        && ctx.memory(|m| m.allows_interaction(ui.layer_id()))
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::N))
    {
        // The letter itself is not meant for the field.
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(text) if text == "n")));
        focus(&ctx, Side::field(), &words);
    }
    let marks = quick_marks(shell, &words);
    let hint = if ui.available_width() < 270.0 { "New task, 14:00 30m" } else { "New task, @project 14:00 30m" };
    let field = Field::new("new task beside the calendar", hint).name("New task").height(38.0).tail(30.0);
    let shown = field.marks(marks).show(ui, &mut words);
    if words.is_empty() && !shown.has_focus() {
        crate::kit::paint_keycaps(ui, pos2(shown.rect.max.x - 9.0, shown.rect.center().y), "N");
    }
    if submitted(ui, &shown) && !words.trim().is_empty() {
        let project = match &look.view {
            TaskView::Project(id) => Some(id.clone()),
            _ => None,
        };
        let mut task = capture::read_task(shell, &std::mem::take(&mut words), project);
        fit_task(&mut task, &look.view, shell.today);
        shell.ws.put("Add task", task);
        start_over(&ctx, shown.id);
        shown.request_focus();
    }
    ctx.data_mut(|d| d.insert_temp(kept, words));
}

// The tasks

fn rows(ui: &mut Ui, shell: &mut Shell, facts: &Facts, look: &mut Look) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let ctx = ui.ctx().clone();
    row_keys(ui, shell);
    let id = ("tasks beside the calendar", name_of(shell, &look.view));
    let shown = ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let none = facts.groups.iter().all(|(_, list)| list.is_empty());
        if none {
            nothing(ui, &look.view);
        }
        walk(&ctx, "tasks beside the calendar", || {
            for (about, list) in &facts.groups {
                let folded = look.folded.contains(&about.key());
                if *about != About::Nothing && group(ui, shell, about, list.len(), folded).clicked() {
                    look.turn(&about.key());
                }
                if folded && *about != About::Nothing {
                    continue;
                }
                for id in list {
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), ROW));
                    if (ui.is_rect_visible(rect.expand(ROW)) || is_focused(ui, id))
                        && let Some(task) = shell.ws.tasks.get(id).cloned()
                    {
                        row(ui, shell, &task, about, rect);
                    } else {
                        _ = walk_sense(ui.ctx(), row_id(id), false);
                    }
                }
                if !list.is_empty() {
                    ui.add_space(6.0);
                }
            }
        });
        ui.add_space(12.0);
    });
    let (gone, seen) = (shown.state.clamped_offset().y, shown.inner_rect);
    fade_ends(ui.painter(), seen, gone, shown.content_size.y - gone - seen.height());
}

fn nothing(ui: &mut Ui, view: &TaskView) {
    let (title, text) = match view {
        TaskView::Inbox => ("The inbox is empty", "Tasks without a project and a day wait here."),
        TaskView::Today => ("Nothing left for today", "Drag a task to an hour of today to plan it."),
        _ => ("No open tasks", "Write one in the field, then drag it to a day or an hour."),
    };
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        crate::kit::in_the_middle(ui, Txt::new(title).medium(), 220.0);
        ui.add_space(3.0);
        crate::kit::in_the_middle(ui, Txt::detail(text).muted(), 220.0);
    });
    ui.add_space(18.0);
}

fn group(ui: &mut Ui, shell: &Shell, about: &About, count: usize, folded: bool) -> Response {
    let t = theme();
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), HEAD));
    let rect = rect.shrink2(vec2(4.0, 3.0));
    let project = match about {
        About::Project(id) => shell.ws.project(Some(id)),
        _ => None,
    };
    let near = |day: Date| time::friendly_date(day, shell.today);
    let name = match about {
        About::Project(_) => named(project.map_or("", |p| &p.name)).to_string(),
        About::NoProject => "No project".into(),
        About::Late => "Late and carried over".into(),
        About::Day(day) => near(*day),
        About::NoDay => "No day yet".into(),
        About::Nothing => String::new(),
    };
    let id = Id::unique(("group beside the calendar", about.key()));
    let response = ui.interact(rect, id, walk_sense(ui.ctx(), id, false));
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, !folded, format!("{name}, {count}")));
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if !ui.is_rect_visible(rect) {
        return response;
    }
    ui.painter().rect_filled(rect, CornerRadius::same(7), touch(&response));
    let y = rect.center().y;
    let fold = if folded { "chevron-right" } else { "chevron-down" };
    icons::paint(ui.painter(), fold, pos2(rect.min.x + 14.0, y), 12.0, t.faint, false);
    let mut x = rect.min.x + 28.0;
    if let Some(project) = project {
        project_ring(ui, shell, &project.id, pos2(x + 8.0, y), 16.0);
        x += 25.0;
    }
    let number = digits(count.to_string(), 13.0, crate::fonts::REGULAR).faint().galley(ui, 60.0);
    let words = Txt::new(name).medium().one_line().galley(ui, rect.max.x - x - number.size().x - 14.0);
    let end = x + words.size().x + 8.0;
    ui.painter().galley(pos2(x, y - words.size().y / 2.0), words, t.text);
    ui.painter().galley(pos2(end, y - number.size().y / 2.0), number, t.faint);
    row_ring(ui, &response, rect, 7);
    response
}

fn row_id(task: &Key) -> Id {
    Id::unique(("task beside the calendar", task.as_str()))
}

fn is_focused(ui: &Ui, task: &Key) -> bool {
    ui.memory(|m| m.has_focus(row_id(task)))
}

fn row(ui: &mut Ui, shell: &mut Shell, task: &Task, about: &About, rect: Rect) {
    let t = theme();
    let rect = rect.shrink2(vec2(4.0, 0.0));
    let target = Ref::new(RefKind::Task, task.id.clone());
    let on = shell.peek.as_ref() == Some(&target);
    let id = row_id(&task.id);
    let response = ui.interact(rect, id, walk_sense(ui.ctx(), id, on) | Sense::DRAG);
    let tools = Tools::of(ui, &response, task, on, rect);
    let name = named(&task.title);
    let facts = task_facts(shell, task);
    response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, on, format!("{name}, {facts}")));
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if ui.rect_contains_pointer(rect) {
        point_at(ui.ctx(), &task.id);
    }
    let held = matches!(drag::current(ui.ctx()), Some(drag::Dragged::Tasks(list)) if list.contains(&task.id));
    let y = rect.center().y;
    ui.scope(|ui| {
        if held {
            crate::kit::dashed(ui.painter(), rect.shrink(1.5), 7.0, Stroke::new(1.0, t.line_strong), 3.0);
            ui.set_opacity(drag::LEFT);
        } else {
            let lit = is_pointed(ui.ctx(), &task.id) && !response.hovered();
            let fill = if on {
                t.selected
            } else if lit {
                t.hover
            } else {
                touch(&response)
            };
            ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
        }
        let mark = Rect::from_center_size(pos2(rect.min.x + 36.0, y), Vec2::splat(22.0));
        let mut mark = ui.new_child(UiBuilder::new().id_salt(("mark", id)).max_rect(mark));
        if checkbox_sized(&mut mark, task.is_done(), &format!("Done: {name}"), t.muted, 17.0).clicked() {
            parts::toggle_done(shell, &task.id);
        }
        let end = match &tools {
            Some(tools) => tools.place.min.x,
            None => side_words(ui, shell, task, about, rect),
        };
        let room = Rect::from_min_max(pos2(rect.min.x + 53.0, rect.min.y), pos2(end - 8.0, rect.max.y));
        let title = Txt::new(name).one_line().strike(task.is_done());
        let title = if task.is_done() || task.title.trim().is_empty() { title.faint() } else { title };
        title.paint_in(ui, room);
    });
    if let Some(tools) = tools {
        tools.show(ui, shell, task);
    }
    row_ring(ui, &response, rect, 7);
    let tint = shell.ws.project(task.project.as_ref()).map_or(Tint::Neutral, |p| p.color);
    drag::begin(ui, &response, drag::Dragged::Tasks(vec![task.id.clone()]), name);
    drag::tinted(ui, &response, tint);
    context(&response, 210.0, |ui| task_menu(ui, shell, &task.id));
    if response.clicked() {
        shell.open(&target);
    }
    if super::pressed_delete(ui, &response) {
        shell.run(Cmd::Delete(vec![target]));
    }
}

/// The mark of an important task, the day or the hour, and the length, at the end
/// of a row. Returns where they begin.
fn side_words(ui: &Ui, shell: &Shell, task: &Task, about: &About, rect: Rect) -> f32 {
    let t = theme();
    let mut end = rect.max.x - 8.0;
    let slim = rect.width() < SLIM - 10.0;
    let over = match about {
        About::Day(day) => Some(*day),
        _ => None,
    };
    let today = task.day() == Some(shell.today) && over.is_none();
    let twelve = shell.config.twelve_hour;
    let (when, late) = match task.at() {
        Some(at) if today => (crate::kit::clock_text(at, twelve), task.is_late(shell.today)),
        _ => task_when(task, shell.today, over, twelve, !slim),
    };
    if let Some(minutes) = task.minutes().filter(|_| !slim || when.is_empty()) {
        let words = digits(length_text(minutes), 12.0, crate::fonts::REGULAR).faint().galley(ui, 80.0);
        ui.painter().galley(pos2(end - words.size().x, rect.center().y - words.size().y / 2.0), words.clone(), t.faint);
        end -= words.size().x + 8.0;
    }
    let late = late && !task.is_done();
    if !when.is_empty() {
        end = paint_when(ui, rect.with_max_x(end), &when, late, today && !late) - 6.0;
    }
    if is_important(task) && !task.is_done() {
        parts::flag(ui.painter(), pos2(end - 6.0, rect.center().y), task.priority, 12.0);
        end -= 14.0;
    }
    end
}

// What a row can do, over its right end

/// The row that the keys are for: the one under the pointer, or else the one
/// that has the keyboard or is open.
#[derive(Clone, Default)]
struct Rows {
    pass: u64,
    over: Option<Key>,
    focused: Option<Key>,
    open: Option<Key>,
    /// Its priority just changed. It may have gone away under the pointer, and
    /// stays the one that is meant until that moves.
    held: Option<Key>,
}

impl Rows {
    fn id() -> Id {
        Id::unique("rows beside the calendar that take keys")
    }

    /// Those of this frame, or of the one before it.
    fn get(ctx: &Context) -> Self {
        let pass = ctx.cumulative_pass_nr();
        ctx.data(|d| d.get_temp::<Self>(Self::id())).filter(|rows| rows.pass + 1 >= pass).unwrap_or_default()
    }

    fn change(ctx: &Context, change: impl FnOnce(&mut Self)) {
        ctx.data_mut(|d| change(d.get_temp_mut_or_default(Self::id())));
    }
}

/// Whether D is for a task of the list now.
pub fn has_chosen(ctx: &Context) -> bool {
    let rows = Rows::get(ctx);
    rows.focused.is_some() || rows.open.is_some()
}

/// P steps the priority, H opens the days and D is for done.
fn row_keys(ui: &Ui, shell: &mut Shell) {
    let ctx = ui.ctx();
    let mut rows = Rows::get(ctx);
    if ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
        rows.held = None;
    }
    let held = rows.held.clone();
    let pass = ctx.cumulative_pass_nr();
    Rows::change(ctx, |next| *next = Rows { pass, held, ..Rows::default() });
    if shell.busy || ctx.text_edit_focused() || Popup::is_any_open(ctx) || crate::kit::is_asking(ctx) {
        return;
    }
    let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let chosen = rows.focused.or(rows.open);
    let meant = rows.held.or(rows.over).or(chosen.clone());
    if let Some(id) = meant {
        if pressed(egui::Key::P) {
            step_priority(shell, &id);
            Rows::change(ctx, |rows| rows.held = Some(id.clone()));
        }
        if pressed(egui::Key::H) {
            Popup::open_id(ctx, plan_id(&id).with("popup"));
        }
    }
    if let Some(id) = chosen
        && pressed(egui::Key::D)
    {
        parts::toggle_done(shell, &id);
    }
}

/// None, then the most important, and down from there.
fn step_priority(shell: &mut Shell, id: &Key) {
    shell.ws.change::<Task>("Set the priority", id, |task| {
        let at = task.priority as usize;
        task.priority = Priority::ALL[(at + Priority::ALL.len() - 1) % Priority::ALL.len()];
    });
}

fn plan_id(task: &Key) -> Id {
    row_id(task).with("plan")
}

struct Tools {
    place: Rect,
    /// There is room for their names beside the title.
    names: bool,
}

const PILL: f32 = 24.0;

impl Tools {
    fn of(ui: &Ui, row: &Response, task: &Task, open: bool, rect: Rect) -> Option<Self> {
        let ctx = ui.ctx();
        let over = ui.rect_contains_pointer(rect) && drag::current(ctx).is_none();
        let focused = row.has_focus();
        Rows::change(ctx, |rows| {
            for (is, slot) in [(over, &mut rows.over), (focused, &mut rows.focused), (open, &mut rows.open)] {
                if is {
                    *slot = Some(task.id.clone());
                }
            }
        });
        let id = row_id(&task.id);
        let menus = ["priority", "plan", "more"].map(|name| id.with(name).with("popup"));
        let busy = menus.into_iter().any(|menu| Popup::is_id_open(ctx, menu));
        let held = Rows::get(ctx).held;
        let shown = busy || if let Some(held) = held { held == task.id } else { over || focused };
        if !shown || drag::current(ctx).is_some() {
            return None;
        }
        let wide = |names: bool| {
            let pills = ["Priority", "Plan"].map(|name| pill_width(ui, names.then_some(name)));
            pills.iter().sum::<f32>() + PILL + 6.0
        };
        let names = rect.width() - 53.0 - wide(true) > 48.0;
        let end = rect.max.x - 4.0;
        let top = rect.center().y - PILL / 2.0;
        let place = Rect::from_min_max(pos2(end - wide(names), top), pos2(end, top + PILL));
        Some(Self { place, names })
    }

    fn show(self, ui: &mut Ui, shell: &mut Shell, task: &Task) {
        let id = row_id(&task.id);
        let mut x = self.place.min.x;
        let mut pill = |ui: &mut Ui, id: Id, icon: &str, name: &str, key: &str| {
            let shown = self.names.then_some(name).filter(|_| !key.is_empty());
            let wide = if key.is_empty() { PILL } else { pill_width(ui, shown) };
            let rect = Rect::from_min_size(pos2(x, self.place.min.y), vec2(wide, PILL));
            x += wide + 3.0;
            paint_pill(ui, id, rect, icon, name, shown.is_some(), key)
        };
        let priority = pill(ui, id.with("priority"), "flag", "Priority", "P");
        let plan = pill(ui, plan_id(&task.id), "calendar", "Plan", "H");
        let more = pill(ui, id.with("more"), "more", "More", "");
        if [&priority, &plan, &more].into_iter().any(Response::secondary_clicked) {
            Popup::open_id(ui.ctx(), more.id.with("popup"));
        }
        let ids = [task.id.clone()];
        let chosen = menu(&priority, 170.0, |ui| {
            let mut chosen = None;
            for priority in Priority::ALL.into_iter().rev() {
                let item = Item::new(priority.label()).checked(priority == task.priority);
                if item.show(ui) {
                    chosen = Some(priority);
                }
            }
            chosen
        });
        if let Some(priority) = chosen.flatten() {
            act::set_priority(shell, &ids, priority);
        }
        if let Some(to) = plan_menu(&plan, act::plan_of(task), shell.dates(true), shell.config.twelve_hour) {
            act::plan(shell, &ids, to);
        }
        menu(&more, 210.0, |ui| task_menu(ui, shell, &task.id));
    }
}

fn pill_words(ui: &Ui, name: Option<&str>) -> Option<Arc<egui::Galley>> {
    name.map(|name| Txt::new(name).size(12.0).line(16.0).medium().one_line().galley(ui, 100.0))
}

fn pill_width(ui: &Ui, name: Option<&str>) -> f32 {
    pill_words(ui, name).map_or(0.0, |words| words.size().x + 6.0) + 22.0 + 14.0
}

fn paint_pill(ui: &Ui, id: Id, rect: Rect, icon: &str, name: &str, named: bool, key: &str) -> Response {
    let t = theme();
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let painter = ui.painter();
    crate::theme::raise(painter, rect, 6, t.menu, crate::theme::Level::One);
    painter.rect_filled(rect, CornerRadius::same(6), touch(&response));
    let y = rect.center().y;
    if key.is_empty() {
        icons::paint(painter, icon, rect.center(), 14.0, t.muted, false);
    } else {
        icons::paint(painter, icon, pos2(rect.min.x + 12.0, y), 13.0, t.muted, false);
        if let Some(words) = pill_words(ui, named.then_some(name)) {
            painter.galley(pos2(rect.min.x + 22.0, y - words.size().y / 2.0), words, t.text);
        }
        let key = Txt::tick(key).galley(ui, 20.0);
        painter.galley(pos2(rect.max.x - 6.0 - key.size().x, y - key.size().y / 2.0), key, t.faint);
    }
    focus_ring(ui, &response, rect, 6);
    if named { response } else { crate::kit::tooltip(response, name, key) }
}

// The small month

/// Returns whether it was folded or opened.
fn month(ui: &mut Ui, shell: &mut Shell, open: bool) -> bool {
    let width = ui.available_width();
    let top = ui.max_rect().min;
    ui.painter().hline(top.x..=top.x + width, top.y, Stroke::new(1.0, theme().line));
    let turned = side_label(ui, "Month", !open, |_| ()).clicked();
    if !open {
        return turned;
    }
    let state = shell.ws.state("calendar");
    let text = |key: &str| state.and_then(|state| state.get(key)?.as_str());
    let day = text("date").and_then(|day| day.parse::<Date>().ok()).unwrap_or(shell.today);
    let week = time::week_start(day, shell.config.first_weekday());
    let seen = match text("view") {
        Some("Day") => (day, day),
        Some("Month" | "Agenda") => (day.first_of_month(), day.last_of_month()),
        _ => (week, add_days(week, 6)),
    };
    let id = Id::unique("small month beside the calendar");
    let days = busy(ui, shell, SmallMonth::shown(ui, id, shell.today));
    let events = |day: Date| days.get(&day).cloned().unwrap_or_default();
    let small = SmallMonth { choice: shell.dates(false), selected: Some(day), events: &events };
    if let Some(day) = small.show_range(ui, id, seen) {
        shell.seek_day = Some(day);
    }
    turned
}

type Days = Arc<HashMap<Date, (Vec<Tint>, usize)>>;

/// The colors of the events of each day that the small month shows.
fn busy(ui: &Ui, shell: &Shell, month: Date) -> Days {
    let id = Id::unique("days with events beside the calendar");
    let key = (month, shell.config.sunday_first, shell.ws.generation());
    if let Some((known, days)) = ui.data(|d| d.get_temp::<((Date, bool, u64), Days)>(id))
        && known == key
    {
        return days;
    }
    let (first, last) = SmallMonth::days(month, shell.dates(false));
    let mut days: HashMap<Date, (Vec<Tint>, usize)> = HashMap::new();
    for event in agenda(shell, first, last) {
        let mut day = event.start.date().max(first);
        while day <= last_day(&event).min(last) {
            let (tints, count) = days.entry(day).or_default();
            *count += 1;
            if tints.len() < 2 && !tints.contains(&event.color) {
                tints.push(event.color);
            }
            day = add_days(day, 1);
        }
    }
    let days = Arc::new(days);
    ui.data_mut(|d| d.insert_temp(id, (key, days.clone())));
    days
}

#[cfg(test)]
mod tests;
