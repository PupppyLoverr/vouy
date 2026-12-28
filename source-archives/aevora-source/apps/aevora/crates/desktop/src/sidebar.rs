//! The column beside the rail. What stands in it follows the place that is
//! open: the parts of that section, and the things in them.

use crate::chrome;
use crate::commands::keys_for;
use crate::icons;
use crate::kit::{
    Btn, IconBtn, Item, MONTH, SideRow, SmallMonth, Txt, context, drag, fade_ends, focus_ring, icon_menu, menu,
    menu_field, menu_line, side_label, submenu, submitted, tag_tint, touch, walk,
};
use crate::parts::{agenda, last_day, named};
use crate::rail::{follow, follow_thing};
use crate::route::{AgentPlace, Part, Place, Route, Section};
use crate::shell::{Cmd, Shell};
use crate::tabs::{Ring, Sign};
use crate::theme::theme;
use crate::views::calendar::Side;
use core_model::fsx::plain_path;
use core_model::pages::{Page, Shelf};
use core_model::projects::{Project, Tint};
use core_model::tasks::TaskView;
use core_model::{Id as Key, Ref, RefKind, time};
use eframe::egui;
use egui::{
    Align, Align2, CornerRadius, DragAndDrop, Frame, Id, Layout, Popup, Rect, Response, Role, ScrollArea, Sense,
    Stroke, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use jiff::Timestamp;
use jiff::civil::Date;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// The height of the head, which is that of the strip.
pub const TOP: f32 = 40.0;
/// Below this height of the window the small month makes room for the list.
const LOW: f32 = 700.0;
/// How many notes and tags stand here before "all".
const NOTES: usize = 60;
const TAGS: usize = 12;
const RECENT: usize = 5;

/// `saved` says beside the title that something was just saved. Returns the
/// space that the sidebar took.
pub fn show(ui: &mut Ui, shell: &mut Shell, saved: bool) -> Rect {
    let (name, usual, range) = size(shell);
    let shown = egui::Panel::left(Id::unique(name))
        .resizable(true)
        .default_size(usual)
        .size_range(range)
        .show_separator_line(false)
        .frame(Frame::new().fill(theme().sidebar))
        .show(ui, |ui| content(ui, shell, saved));
    crate::kit::edge(ui, name, shown.response.rect, false);
    let width = shown.response.rect.width().round();
    if (width - usual).abs() >= 1.0 && !ui.input(|i| i.pointer.any_down()) {
        if shell.mode == Section::Calendar {
            Side::set_width(shell, width);
        } else {
            shell.config.sidebar_width = width;
            shell.save_config();
        }
    }
    shown.response.rect
}

/// The list beside the calendar is wider and remembers its own width.
fn size(shell: &Shell) -> (&'static str, f32, std::ops::RangeInclusive<f32>) {
    match shell.mode {
        Section::Calendar => ("calendar side", Side::width(shell), Side::LEAST..=Side::MOST),
        _ => ("sidebar", shell.config.sidebar_width, 200.0..=360.0),
    }
}

/// How wide `show` draws it in `ui`.
pub fn width(ui: &Ui, shell: &Shell) -> f32 {
    let (name, usual, _) = size(shell);
    let id = ui.scope_id().with(Id::unique(name));
    egui::PanelState::load(ui.ctx(), id).map_or(usual, |state| state.outer_rect.width())
}

/// The sidebar while it lies over the page: as wide as `ui`.
pub fn over(ui: &mut Ui, shell: &mut Shell, saved: bool) {
    content(ui, shell, saved);
}

fn content(ui: &mut Ui, shell: &mut Shell, saved: bool) {
    ui.take_available_width();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let whole = ui.available_rect_before_wrap();
    head(ui, shell, whole.with_max_y(whole.min.y + TOP), saved);
    if shell.mode == Section::Calendar {
        let mut room = ui.new_child(UiBuilder::new().id_salt("calendar").max_rect(whole.with_min_y(whole.min.y + TOP)));
        Side::show(&mut room, shell);
        ui.advance_cursor_after_rect(whole);
        return;
    }
    let room = Rect::from_min_max(whole.min + vec2(4.0, TOP), whole.max - vec2(8.0, 0.0));
    let facts = facts(ui, shell);
    let ctx = ui.ctx().clone();
    let mut room = room;
    if shell.mode == Section::Home && ctx.content_rect().height() >= LOW {
        let foot = Rect::from_min_max(pos2(room.min.x + 4.0, room.max.y - MONTH - 8.0), room.max - vec2(4.0, 8.0));
        let mut foot = ui.new_child(UiBuilder::new().id_salt("small month").max_rect(foot));
        home_month(&mut foot, shell);
        room.max.y -= MONTH + 16.0;
    }
    let mut list = ui.new_child(UiBuilder::new().id_salt("list").max_rect(room));
    let id = ("sidebar", shell.mode.label());
    let shown = ScrollArea::vertical().id_salt(id).auto_shrink(false).show(&mut list, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_width(room.width());
        walk(&ctx, shell.mode.label(), || rows(ui, shell, &facts));
        ui.add_space(8.0);
    });
    let (gone, seen) = (shown.state.clamped_offset().y, shown.inner_rect);
    fade_ends(ui.painter(), seen, gone, shown.content_size.y - gone - seen.height());
    ui.advance_cursor_after_rect(whole);
}

fn rows(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    match shell.mode {
        Section::Tasks => tasks(ui, shell, facts),
        Section::Notes => notes(ui, shell, facts),
        Section::Documents => documents(ui, shell, facts),
        Section::Canvas => canvases(ui, shell),
        Section::Projects => all_projects(ui, shell, facts),
        Section::Settings => settings(ui, shell),
        Section::Agents => agents(ui, shell),
        _ => home(ui, shell, facts),
    }
}

// The head

fn head(ui: &mut Ui, shell: &mut Shell, rect: Rect, saved: bool) {
    chrome::drag_area(ui, rect, "sidebar top");
    // The buttons of a window on macOS begin over the rail.
    let lead = if cfg!(target_os = "macos") && !shell.config.system_frame { 34.0 } else { 12.0 };
    let inner = Rect::from_min_max(rect.min + vec2(lead, 0.0), rect.max - vec2(8.0, 0.0));
    let layout = Layout::right_to_left(Align::Center);
    let mut bar = ui.new_child(UiBuilder::new().id_salt("head").max_rect(inner).layout(layout));
    let keys = keys_for(&Cmd::ToggleSidebar);
    if IconBtn::new("sidebar", "Hide the sidebar").keys(keys).show(&mut bar).clicked() {
        shell.run(Cmd::ToggleSidebar);
    }
    let new = match shell.mode {
        Section::Notes => Some(("New note", Cmd::NewNote)),
        Section::Documents => Some(("New document", Cmd::NewDocument)),
        Section::Canvas => Some(("New canvas", Cmd::NewCanvas)),
        Section::Projects => Some(("New project", Cmd::NewProject)),
        _ => None,
    };
    if let Some((label, cmd)) = new
        && IconBtn::new("plus", label).keys(keys_for(&cmd)).show(&mut bar).clicked()
    {
        shell.run(cmd);
    }
    bar.with_layout(Layout::left_to_right(Align::Center), |ui| {
        if shell.mode == Section::Home {
            workspace(ui, shell);
        } else {
            title(shell.mode.label()).show(ui);
        }
        if saved {
            saved_note(ui);
        }
    });
}

fn title(text: &str) -> Txt {
    Txt::new(text).size(14.0).line(20.0).semibold().one_line()
}

/// The name of the workspace, with what can be done with it.
fn workspace(ui: &mut Ui, shell: &mut Shell) {
    let name = shell.ws.root().file_name().map(|name| name.to_string_lossy().into_owned());
    let name = name.unwrap_or_else(|| core_model::brand::NAME.into());
    let words = title(&name).galley(ui, ui.available_width());
    let (rect, _) = ui.allocate_exact_size(vec2(words.size().x, 24.0), Sense::hover());
    let place = rect.expand2(vec2(6.0, 0.0));
    let response = ui.interact(place, Id::unique("workspace"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Workspace, {name}")));
    ui.painter().rect_filled(place, CornerRadius::same(6), touch(&response));
    ui.painter().galley(pos2(rect.min.x, rect.center().y - words.size().y / 2.0), words, theme().text);
    focus_ring(ui, &response, place, 6);
    menu(&response, 220.0, |ui| {
        if Item::new("Open another folder").icon("folder").show(ui) {
            let ctx = shell.ctx.clone();
            shell.files.ask(&ctx, crate::welcome::ask_folder("Open a workspace"), |shell, paths| {
                if let Some(folder) = paths.into_iter().next() {
                    shell.run(Cmd::Switch(folder));
                }
            });
        }
        if Item::new("Show the folder").icon("external").show(ui)
            && open::that_detached(plain_path(shell.ws.root())).is_err()
        {
            shell.toasts.error("No program on this computer could open the folder.");
        }
        menu_line(ui);
        let settings = Cmd::Go(Section::Settings.route());
        if Item::new("Settings").icon("settings").keys(keys_for(&settings)).show(ui) {
            shell.run(settings);
        }
    });
}

/// Takes no room, so that nothing moves when it comes and goes.
fn saved_note(ui: &Ui) {
    let text = Txt::detail("Saved").galley(ui, f32::INFINITY);
    let room = ui.available_rect_before_wrap().translate(vec2(8.0, 0.0));
    if room.width() < text.size().x + 16.0 {
        return;
    }
    let rect = Align2::LEFT_CENTER.anchor_size(room.left_center(), text.size());
    ui.painter().galley(rect.min, text, theme().faint);
    let note = ui.interact(rect, Id::unique("saved"), Sense::hover());
    note.widget_info(|| WidgetInfo::labeled(Role::Label, true, "Saved"));
}

// What is counted

/// What the rows say about the workspace, counted once after every change.
struct Facts {
    inbox: usize,
    today: usize,
    upcoming: usize,
    someday: usize,
    open: usize,
    projects: HashMap<Key, Work>,
    tags: Vec<(String, usize)>,
    /// How many pages each shelf has, and how many of them are pinned.
    notes: (usize, usize),
    documents: (usize, usize),
    journal: usize,
    /// The notes that changed last, the newest first.
    latest: Vec<Row>,
    recent: Vec<Row>,
    /// The documents of each folder, by name.
    folders: Vec<Folder>,
}

#[derive(Clone, Copy, Default)]
struct Work {
    open: usize,
    all: usize,
}

struct Row {
    id: Key,
    title: String,
    updated: Timestamp,
}

struct Folder {
    path: String,
    pages: Vec<Row>,
}

fn row_of(page: &Page) -> Row {
    Row { id: page.id.clone(), title: named(&page.title).into(), updated: page.updated }
}

fn facts(ui: &Ui, shell: &Shell) -> Arc<Facts> {
    let id = Id::unique("what the sidebar counts");
    let key = (shell.ws.generation(), shell.today);
    type Known = ((u64, Date), Arc<Facts>);
    if let Some((known, facts)) = ui.data(|d| d.get_temp::<Known>(id))
        && known == key
    {
        return facts;
    }
    let facts = Arc::new(count(shell));
    ui.data_mut(|d| d.insert_temp(id, (key, facts.clone())));
    facts
}

fn count(shell: &Shell) -> Facts {
    let today = shell.today;
    let tasks = shell.ws.tasks.items();
    let of = |view: TaskView| tasks.iter().filter(|task| view.holds(task, today)).count();
    let mut projects: HashMap<Key, Work> = HashMap::new();
    for task in tasks {
        if let Some(project) = &task.project {
            let work = projects.entry(project.clone()).or_default();
            work.all += 1;
            work.open += usize::from(!task.is_done());
        }
    }
    let mut tags = crate::parts::task_tags(shell);
    tags.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let shelf = |shelf: Shelf| {
        let mut pages: Vec<&Page> = shell.ws.pages.iter().filter(|page| page.shelf == shelf).collect();
        pages.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        pages
    };
    let pinned = |pages: &[&Page]| pages.iter().filter(|page| page.pinned).count();
    let (notes, documents) = (shelf(Shelf::Notes), shelf(Shelf::Documents));
    let mut folders: Vec<Folder> = shell.ws.pages.folders(Shelf::Documents).into_iter().map(folder).collect();
    // What is in a folder comes before a folder whose name only begins like it.
    folders.sort_by_key(|folder| folder.path.to_lowercase().replace('/', "\0"));
    for page in &documents {
        if let Some(folder) = folders.iter_mut().find(|folder| folder.path == page.folder) {
            folder.pages.push(row_of(page));
        }
    }
    folders.iter_mut().for_each(|folder| folder.pages.sort_by_key(|page| page.title.to_lowercase()));
    Facts {
        inbox: of(TaskView::Inbox),
        today: of(TaskView::Today),
        upcoming: of(TaskView::Upcoming),
        someday: of(TaskView::Someday),
        open: of(TaskView::All),
        projects,
        tags,
        notes: (notes.len(), pinned(&notes)),
        documents: (documents.len(), pinned(&documents)),
        journal: notes.iter().filter(|page| page.journal.is_some()).count(),
        latest: notes.iter().filter(|page| page.journal.is_none()).take(NOTES).map(|page| row_of(page)).collect(),
        recent: documents.iter().take(RECENT).map(|page| row_of(page)).collect(),
        folders,
    }
}

fn folder(path: String) -> Folder {
    Folder { path, pages: Vec::new() }
}

// Folding

/// Groups are open and folders are closed until the person says otherwise. The
/// state keeps what is the other way round.
fn is_turned(shell: &Shell, key: &str) -> bool {
    let turned = shell.ws.state("sidebar.folded").and_then(Value::as_array);
    turned.is_some_and(|list| list.iter().any(|one| one.as_str() == Some(key)))
}

fn turn(shell: &mut Shell, key: &str) {
    let list = shell.ws.state("sidebar.folded").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut list: Vec<Value> = list.into_iter().filter(Value::is_string).collect();
    match list.iter().position(|one| one.as_str() == Some(key)) {
        Some(at) => _ = list.remove(at),
        None => list.push(key.into()),
    }
    shell.ws.set_state("sidebar.folded", list.into());
}

/// The head of a group. Returns whether the group is open.
fn group(ui: &mut Ui, shell: &mut Shell, label: &str, tools: impl FnOnce(&mut Ui, &mut Shell)) -> bool {
    let key = format!("{}/{label}", shell.mode.label());
    let folded = is_turned(shell, &key);
    if side_label(ui, label, folded, |ui| tools(ui, shell)).clicked() {
        turn(shell, &key);
    }
    !folded
}

// Rows

/// A place of a section.
fn place(ui: &mut Ui, shell: &mut Shell, icon: &str, label: &str, route: Route, count: usize) -> Response {
    let on = shell.route == route;
    let row = SideRow::new(("place", label), icon, label).count(count).selected(on);
    let response = row.show(ui, |_| {});
    follow(shell, &response, &route);
    response
}

fn signed<'a>(row: SideRow<'a>, sign: Sign) -> SideRow<'a> {
    match (sign.ring, sign.color()) {
        (Some(Ring::Share(share)), Some(color)) => row.ring(color, share),
        (Some(Ring::Dotted), Some(color)) => row.dotted(color),
        (_, Some(color)) => row.tinted(color),
        _ => row,
    }
}

struct Thing<'a> {
    target: Ref,
    title: &'a str,
    count: usize,
    inset: f32,
    /// The things of one group can also stand in another one.
    group: &'a str,
}

impl<'a> Thing<'a> {
    fn new(group: &'a str, kind: RefKind, id: &Key, title: &'a str) -> Self {
        Self { target: Ref::new(kind, id.clone()), title, count: 0, inset: 0.0, group }
    }

    /// A row with the menu of the thing. A click opens it.
    fn show(self, ui: &mut Ui, shell: &mut Shell) -> Response {
        let Thing { target, title, count, inset, group } = self;
        let here = match shell.route_to(&target) {
            Some(Route::Project(id, _)) => match &shell.route {
                Route::Project(open, _) | Route::Tasks(TaskView::Project(open)) => id == *open,
                _ => false,
            },
            Some(route) => shell.route == route,
            None => shell.peek.as_ref() == Some(&target),
        };
        let sign = shell.sign(&target);
        let row = SideRow::new((group, target.id.as_str()), sign.icon, title).count(count).selected(here);
        let mut more = false;
        let response = signed(row, sign).inset(inset).drag().show(ui, |ui| {
            more = IconBtn::new("more", "More").small().show(ui).clicked();
        });
        if more {
            Popup::open_id(ui.ctx(), Popup::default_response_id(&response));
        }
        context(&response, 230.0, |ui| thing_menu(ui, shell, &target));
        // In the sidebar of the tasks a project is a list of them.
        if shell.mode == Section::Tasks && target.kind == RefKind::Project {
            follow(shell, &response, &Route::Tasks(TaskView::Project(target.id.clone())));
        } else {
            follow_thing(shell, &response, &target);
        }
        response
    }
}

fn thing_menu(ui: &mut Ui, shell: &mut Shell, target: &Ref) {
    let route = shell.route_to(target);
    if Item::new("Open").icon(crate::route::icon_of(target.kind)).show(ui) {
        shell.open(target);
    }
    if let Some(route) = route.filter(|_| shell.config.show_tabs)
        && Item::new("Open in a new tab").icon("plus").show(ui)
    {
        shell.run(Cmd::OpenTab(route));
    }
    menu_line(ui);
    let kept = shell.is_favorite(target);
    let label = if kept { "Remove from favorites" } else { "Add to favorites" };
    if Item::new(label).icon(if kept { "pin-off" } else { "pin" }).show(ui) {
        shell.set_favorite(target, !kept);
    }
    if matches!(target.kind, RefKind::Note | RefKind::Document | RefKind::Project) {
        if Item::new("Rename").icon("edit").show(ui) {
            shell.fresh = Some(target.id.clone());
            shell.open(target);
        }
        submenu(ui, Item::new("Icon").icon("image"), 276.0, |ui| icon_of_thing(ui, shell, target));
    }
    if target.kind == RefKind::Project {
        project_items(ui, shell, &target.id);
    }
    menu_line(ui);
    if Item::new("Move to the trash").icon("trash").danger().show(ui) {
        shell.run(Cmd::Delete(vec![target.clone()]));
    }
}

fn project_items(ui: &mut Ui, shell: &mut Shell, id: &Key) {
    let Some((later, archived)) = shell.ws.projects.get(id).map(|p| (p.is_later(), p.archived)) else { return };
    if !archived && Item::new(if later { "Work on it now" } else { "Leave for later" }).icon("someday").show(ui) {
        shell.ws.change::<Project>("Change project", id, |project| project.set_later(!later));
    }
    if Item::new(if archived { "Take out of the archive" } else { "Archive" }).icon("archive").show(ui) {
        let label = if archived { "Restore project" } else { "Archive project" };
        shell.ws.change::<Project>(label, id, |project| project.archived = !archived);
        shell.offer_undo(if archived { "Project is back" } else { "Project archived" });
    }
}

fn icon_of_thing(ui: &mut Ui, shell: &mut Shell, target: &Ref) {
    if target.kind == RefKind::Project {
        let Some(project) = shell.ws.projects.get(&target.id) else { return };
        let (icon, color) = (project.icon().map(String::from), project.color);
        if let Some((icon, tint)) = icon_menu(ui, icon.as_deref(), Some(color)) {
            shell.ws.change::<Project>("Change icon", &target.id, |project| {
                project.icon.set(icon.map(String::from));
                project.color = tint.unwrap_or(color);
            });
        }
        return;
    }
    let Some(page) = shell.ws.pages.get(&target.id) else { return };
    let (icon, tint) = page.icon().map_or((None, None), |(icon, tint)| (Some(icon.to_string()), tint));
    if let Some((icon, tint)) = icon_menu(ui, icon.as_deref(), tint) {
        let plain = crate::route::icon_of(target.kind);
        let words = match (icon, tint) {
            (None, None) => None,
            (icon, Some(tint)) => Some(format!("{} {}", icon.unwrap_or(plain), tint.label().to_lowercase())),
            (Some(icon), None) => Some(icon.to_string()),
        };
        let pinned = page.pinned;
        shell.ws.mark_page("Change icon", &target.id, words, pinned);
    }
}

// Home

fn home(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    place(ui, shell, "today", "Today", Route::Home(None), facts.today);
    place(ui, shell, "inbox", "Inbox", Route::Tasks(TaskView::Inbox), facts.inbox);
    place(ui, shell, "upcoming", "Upcoming", Route::Tasks(TaskView::Upcoming), 0);
    place(ui, shell, "journal", "Journal", Route::Journal(None), 0);
    favorites(ui, shell);
    projects(ui, shell, facts);
}

/// A favorite that is pulled to another place in the list.
struct Pulled(Ref);

fn favorites(ui: &mut Ui, shell: &mut Shell) {
    let list = shell.favorites();
    if list.is_empty() || !group(ui, shell, "Favorites", |_, _| {}) {
        return;
    }
    for target in &list {
        let title = shell.name_of(target).unwrap_or_default();
        let response = Thing::new("favorite", target.kind, &target.id, named(&title)).show(ui, shell);
        if response.drag_started() {
            DragAndDrop::set_payload(ui.ctx(), Pulled(target.clone()));
        }
        let over = |ui: &Ui| ui.rect_contains_pointer(response.rect);
        if let Some(pulled) = DragAndDrop::payload::<Pulled>(ui.ctx()).filter(|_| over(ui)) {
            let from = list.iter().position(|one| *one == pulled.0);
            let to = list.iter().position(|one| one == target);
            let below = from < to;
            let y = if below { response.rect.max.y } else { response.rect.min.y };
            ui.painter().hline(response.rect.x_range().shrink(6.0), y, Stroke::new(2.0, theme().accent));
            if ui.input(|i| i.pointer.any_released()) {
                let next = to.map(|to| to + usize::from(below)).and_then(|at| list.get(at));
                shell.move_favorite(&pulled.0, next);
                DragAndDrop::clear_payload(ui.ctx());
            }
        }
    }
}

fn plus(ui: &mut Ui, label: &str) -> Response {
    IconBtn::new("plus", label).sized(24.0, 14.0).show(ui)
}

fn project_rows(ui: &mut Ui, shell: &mut Shell, facts: &Facts, list: &[(Key, String)]) {
    for (id, name) in list {
        let mut row = Thing::new("project", RefKind::Project, id, named(name));
        row.count = facts.projects.get(id).map_or(0, |work| work.open);
        let response = row.show(ui, shell);
        if let Some(drag::Dragged::Tasks(_)) = drag::hovering(ui, response.rect) {
            drag::paint_place(ui, response.rect, 6);
            if let Some(drag::Dragged::Tasks(tasks)) = drag::take_drop(ui, response.rect) {
                move_tasks(shell, &tasks, id, named(name));
            }
        }
    }
}

fn move_tasks(shell: &mut Shell, tasks: &[Key], project: &Key, name: &str) {
    let mut moved = Vec::new();
    for task in tasks.iter().filter_map(|id| shell.ws.tasks.get(id)) {
        if task.project.as_ref() != Some(project) {
            let mut task = task.clone();
            task.project = Some(project.clone());
            moved.push(task);
        }
    }
    let count = moved.len();
    if count > 0 && shell.ws.put_all("Move tasks", moved.into_iter().map(core_model::workspace::Stored::wrap).collect())
    {
        let s = if count == 1 { "" } else { "s" };
        shell.offer_undo(format!("{count} task{s} moved to {name}"));
    }
}

fn list_of_projects(shell: &Shell, fits: impl Fn(&Project) -> bool) -> Vec<(Key, String)> {
    let all = shell.ws.projects.items().iter().filter(|project| fits(project));
    all.map(|project| (project.id.clone(), project.name.clone())).collect()
}

fn projects(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    let new = |ui: &mut Ui, shell: &mut Shell| {
        if plus(ui, "New project").clicked() {
            shell.run(Cmd::NewProject);
        }
    };
    if !group(ui, shell, "Projects", new) {
        return;
    }
    let list = list_of_projects(shell, |project| !project.archived && !project.is_later());
    if list.is_empty() {
        hint(ui, "Projects bring tasks, pages and canvases together.");
    }
    project_rows(ui, shell, facts, &list);
}

fn hint(ui: &mut Ui, words: &str) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        Txt::detail(words).line(17.0).show(ui);
    });
}

type Days = Arc<HashMap<Date, (Vec<Tint>, usize)>>;

/// The colors of the events of each day that the small month shows.
fn busy(ui: &Ui, shell: &Shell, month: Date) -> Days {
    let id = Id::unique("days with events");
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
            if tints.len() < 3 && !tints.contains(&event.color) {
                tints.push(event.color);
            }
            day = time::add_days(day, 1);
        }
    }
    let days = Arc::new(days);
    ui.data_mut(|d| d.insert_temp(id, (key, days.clone())));
    days
}

fn small_month(ui: &mut Ui, shell: &Shell, selected: Option<Date>, seen: Option<(Date, Date)>) -> Option<Date> {
    let id = Id::unique("small month");
    let days = busy(ui, shell, SmallMonth::shown(ui, id, shell.today));
    let events = |day: Date| days.get(&day).cloned().unwrap_or_default();
    let month = SmallMonth { choice: shell.dates(false), selected, events: &events };
    match seen {
        Some(seen) => month.show_range(ui, id, seen),
        None => month.show(ui, id),
    }
}

fn home_month(ui: &mut Ui, shell: &mut Shell) {
    let selected = match shell.route {
        Route::Home(day) | Route::Journal(day) => day,
        _ => None,
    };
    if let Some(day) = small_month(ui, shell, selected, None) {
        shell.run(Cmd::Go(Route::Home((day != shell.today).then_some(day))));
    }
}

// Tasks

fn tasks(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    place(ui, shell, "today", "Today", Route::Home(None), facts.today);
    for (icon, label, view, count) in [
        ("inbox", "Inbox", TaskView::Inbox, facts.inbox),
        ("upcoming", "Upcoming", TaskView::Upcoming, facts.upcoming),
        ("someday", "Someday", TaskView::Someday, facts.someday),
        ("tasks", "All tasks", TaskView::All, facts.open),
        ("done", "Completed", TaskView::Completed, 0),
    ] {
        place(ui, shell, icon, label, Route::Tasks(view), count);
    }
    projects(ui, shell, facts);
    if facts.tags.is_empty() || !group(ui, shell, "Tags", |_, _| {}) {
        return;
    }
    let id = Id::unique("all tags");
    let all = facts.tags.len() <= TAGS || ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    for (tag, count) in facts.tags.iter().take(if all { usize::MAX } else { TAGS }) {
        let route = Route::Tasks(TaskView::Tag(tag.clone()));
        let row = SideRow::new(("tag", tag), "tag", tag).count(*count).selected(shell.route == route);
        let response = row.show(ui, |_| {});
        follow(shell, &response, &route);
    }
    if !all && SideRow::new("all tags", "more", "All tags").count(facts.tags.len()).show(ui, |_| {}).clicked() {
        ui.data_mut(|d| d.insert_temp(id, true));
    }
}

// Pages

/// The group of a thing that changed on `day`.
fn when_changed(day: Date, shell: &Shell) -> String {
    let today = shell.today;
    let week = time::week_start(today, shell.config.first_weekday());
    if day >= today {
        "Today".into()
    } else if day == time::add_days(today, -1) {
        "Yesterday".into()
    } else if day >= week {
        "This week".into()
    } else if day >= time::add_days(week, -7) {
        "Last week".into()
    } else if day.year() == today.year() {
        day.strftime("%B").to_string()
    } else {
        day.strftime("%B %Y").to_string()
    }
}

fn notes(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    place(ui, shell, "notes", "All notes", Section::Notes.route(), facts.notes.0);
    place(ui, shell, "journal", "Journal", Route::Journal(None), facts.journal);
    place(ui, shell, "pin", "Pinned", Route::Shelf(Shelf::Notes, Place::Pinned), facts.notes.1);
    let days: Vec<String> =
        facts.latest.iter().map(|row| when_changed(time::local(row.updated).date(), shell)).collect();
    let mut open = true;
    for (at, row) in facts.latest.iter().enumerate() {
        if at == 0 || days[at] != days[at - 1] {
            open = group(ui, shell, &days[at], |_, _| {});
        }
        if open {
            Thing::new("note", RefKind::Note, &row.id, &row.title).show(ui, shell);
        }
    }
    if facts.notes.0 - facts.journal > NOTES {
        ui.add_space(6.0);
        let row = SideRow::new("more notes", "more", "More notes").count(facts.notes.0);
        if row.show(ui, |_| {}).clicked() {
            shell.run(Cmd::Go(Section::Notes.route()));
        }
    }
}

const CHEVRON: f32 = 21.0;

fn documents(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    place(ui, shell, "documents", "All documents", Section::Documents.route(), facts.documents.0);
    place(ui, shell, "pin", "Pinned", Route::Shelf(Shelf::Documents, Place::Pinned), facts.documents.1);
    if group(ui, shell, "Folders", new_folder) {
        if facts.folders.is_empty() {
            hint(ui, "A folder keeps documents together.");
        }
        let mut closed: Option<String> = None;
        for folder in &facts.folders {
            if closed.as_ref().is_some_and(|closed| folder.path.starts_with(closed.as_str())) {
                continue;
            }
            closed = (!folder_row(ui, shell, facts, folder)).then(|| format!("{}/", folder.path));
        }
    }
    if !facts.recent.is_empty() && group(ui, shell, "Recent", |_, _| {}) {
        for row in &facts.recent {
            let response = Thing::new("recent", RefKind::Document, &row.id, &row.title).show(ui, shell);
            drag::begin(ui, &response, drag::Dragged::Page(row.id.clone()), &row.title);
        }
    }
}

fn new_folder(ui: &mut Ui, shell: &mut Shell) {
    let button = plus(ui, "New folder");
    let id = button.id.with("name");
    menu(&button, 230.0, |ui| {
        let mut name = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
        let field = menu_field(ui, id, "Name of the folder", &mut name);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let make = Btn::word("Make the folder").enabled(!name.trim().is_empty()).show(ui).clicked();
            if (make || submitted(ui, &field)) && !name.trim().is_empty() {
                match shell.ws.pages.create_folder(Shelf::Documents, &std::mem::take(&mut name)) {
                    Ok(folder) => shell.run(Cmd::Go(Route::Shelf(Shelf::Documents, Place::folder(folder)))),
                    Err(problem) => shell.toasts.error(format!("Could not make the folder: {problem}")),
                }
                ui.close();
            }
        });
        ui.data_mut(|d| d.insert_temp(id, name));
    });
}

/// A folder and, while it is open, what is in it. Returns whether it is open.
fn folder_row(ui: &mut Ui, shell: &mut Shell, facts: &Facts, folder: &Folder) -> bool {
    let depth = folder.path.matches('/').count();
    let name = folder.path.rsplit('/').next().unwrap_or_default();
    let route = Route::Shelf(Shelf::Documents, Place::folder(folder.path.clone()));
    let key = format!("folder/{}", folder.path);
    let open = is_turned(shell, &key);
    let inset = 16.0 * depth as f32 + CHEVRON;
    let icon = if open { "folder-open" } else { "folder" };
    let below = format!("{}/", folder.path);
    let inside = facts.folders.iter().filter(|other| other.path.starts_with(&below));
    let count = folder.pages.len() + inside.map(|other| other.pages.len()).sum::<usize>();
    let on = shell.route == route;
    let row = SideRow::new(("folder", &folder.path), icon, name).count(count).selected(on).inset(inset);
    let response = row.show(ui, |_| {});
    follow(shell, &response, &route);
    let place =
        Rect::from_center_size(pos2(response.rect.min.x + inset - 6.0, response.rect.center().y), Vec2::splat(22.0));
    let chevron = ui.interact(place, response.id.with("fold"), Sense::CLICK);
    chevron.widget_info(|| {
        WidgetInfo::labeled(Role::Button, true, format!("{} {name}", if open { "Close" } else { "Open" }))
    });
    let shape = if open { "chevron-down" } else { "chevron-right" };
    let ink = if chevron.hovered() { theme().text } else { theme().faint };
    icons::paint(ui.painter(), shape, place.center(), 12.0, ink, false);
    let arrow = |key| response.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
    let by_key = if open { arrow(egui::Key::ArrowLeft) } else { arrow(egui::Key::ArrowRight) };
    if chevron.clicked() || by_key {
        turn(shell, &key);
    }
    if matches!(drag::hovering(ui, response.rect), Some(drag::Dragged::Page(_))) {
        drag::paint_place(ui, response.rect, 6);
        if let Some(drag::Dragged::Page(id)) = drag::take_drop(ui, response.rect) {
            shell.ws.pages.move_to(&id, Shelf::Documents, &folder.path, &shell.ws.writer);
        }
    }
    if open {
        for row in &folder.pages {
            let mut thing = Thing::new("document", RefKind::Document, &row.id, &row.title);
            thing.inset = inset;
            let response = thing.show(ui, shell);
            drag::begin(ui, &response, drag::Dragged::Page(row.id.clone()), &row.title);
        }
    }
    open
}

// Canvases and projects

fn canvases(ui: &mut Ui, shell: &mut Shell) {
    let mut list: Vec<(Key, String, Date, usize, Timestamp)> = shell
        .ws
        .boards
        .list()
        .into_iter()
        .map(|c| {
            (c.info.id.clone(), c.info.title.clone(), time::local(c.info.updated).date(), c.objects, c.info.updated)
        })
        .collect();
    list.sort_by_key(|canvas| std::cmp::Reverse(canvas.4));
    place(ui, shell, "canvas", "All canvases", Route::Canvases, list.len());
    let week = time::add_days(shell.today, -6);
    let today = shell.today;
    let when = |day: Date| match day {
        day if day >= today => "Today",
        day if day >= week => "This week",
        _ => "Earlier",
    };
    for label in ["Today", "This week", "Earlier"] {
        let mut part = list.iter().filter(|canvas| when(canvas.2) == label).peekable();
        if part.peek().is_none() || !group(ui, shell, label, |_, _| {}) {
            continue;
        }
        for (id, title, _, objects, _) in part {
            let mut row = Thing::new("canvas", RefKind::Canvas, id, named(title));
            row.count = *objects;
            row.show(ui, shell);
        }
    }
}

fn all_projects(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    let active = list_of_projects(shell, |project| !project.archived && !project.is_later());
    let later = list_of_projects(shell, |project| !project.archived && project.is_later());
    let archived = list_of_projects(shell, |project| project.archived);
    place(ui, shell, "projects", "All projects", Route::Projects, active.len() + later.len());
    for (label, list) in [("Active", &active), ("Later", &later)] {
        if !list.is_empty() && group(ui, shell, label, |_, _| {}) {
            project_rows(ui, shell, facts, list);
        }
    }
    if archived.is_empty() {
        return;
    }
    // Folded until it is asked for.
    let open = is_turned(shell, "Projects/Archived");
    let count = |ui: &mut Ui| {
        ui.add_space(4.0);
        Txt::detail(archived.len().to_string()).even().show(ui);
    };
    if side_label(ui, "Archived", !open, count).clicked() {
        turn(shell, "Projects/Archived");
    }
    if open {
        project_rows(ui, shell, facts, &archived);
    }
}

// Settings and agents

fn settings(ui: &mut Ui, shell: &mut Shell) {
    for part in Part::ALL {
        place(ui, shell, part.icon(), part.label(), Route::Settings(part), 0);
    }
}

fn agents(ui: &mut Ui, shell: &mut Shell) {
    shell.agents.records.refresh(shell.ws.root());
    let all = shell.agents.records.count(None);
    place(ui, shell, "history", "Everything they did", Route::Agents(AgentPlace::Everything), all);
    place(ui, shell, "plug", "Connect a program", Route::Agents(AgentPlace::Connect), 0);
    let grants = shell.agents.records.grants.clone();
    if grants.is_empty() || !group(ui, shell, "With access", |_, _| {}) {
        return;
    }
    for grant in grants.iter() {
        let route = Route::Agents(AgentPlace::One(grant.name.clone()));
        let count = shell.agents.records.count(Some(&grant.name));
        let row = SideRow::new(("agent", grant.id.as_str()), "agent", &grant.name).letter(tag_tint(&grant.name));
        let response = row.count(count).selected(shell.route == route).show(ui, |_| {});
        follow(shell, &response, &route);
    }
}
