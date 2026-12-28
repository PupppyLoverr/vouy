mod act;
mod add;
mod board;
#[cfg(test)]
mod cases;
mod group;
mod list;
mod matrix;
mod picks;
mod setup;
mod week;

pub use act::BAR;
pub use add::AddField;
#[cfg(test)]
pub use cases::cases;
pub use group::Sort;
pub use list::{BLEED, TaskList};
pub use picks::copy_of;

use super::View;
use crate::files::{Ask as FileAsk, Pick};
use crate::kit::paint_bands;
use crate::kit::{
    Answer, Btn, Field, IconBtn, Item, Txt, above_empty, confirm, empty, focus, focus_ring, list_bar, menu, menu_line,
    menu_title, right, segments, space, tooltip,
};
use crate::parts::{agenda, named, outdent};
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use crate::theme::{Level, raise, theme};
use board::Board;
use core_model::calendar::Occurrence;
use core_model::tasks::{Task, TaskView, as_text};
use core_model::{Id, Ref, RefKind, time};
use eframe::egui;
use egui::{
    Align, Color32, CornerRadius, Key, Modifiers, Rect, Role, ScrollArea, Sense, Ui, UiBuilder, WidgetInfo, vec2,
};
use group::Ask;
use jiff::civil::Date;
use matrix::Matrix;
use setup::{Filter, Layout, Setup};
use std::sync::Arc;
use week::Week;

const FIELD: &str = "add task";
/// A list is not wider than this.
const COLUMN: f32 = 1100.0;
/// Under this width the layouts are icons without words.
const SHORT: f32 = 700.0;

/// Lets what scrolls fade out at the top of `room`. `gone` is how much of it
/// is out of view.
pub fn fade_over(ui: &Ui, room: Rect, gone: f32) {
    if gone > 0.0 {
        let color = theme().canvas.gamma_multiply((gone / 16.0).min(1.0));
        let fade = Rect::from_min_size(room.min, vec2(room.width() - 10.0, 18.0_f32.min(room.height())));
        paint_bands(ui.painter(), fade, &[(0.0, color), (1.0, Color32::TRANSPARENT)]);
    }
}

fn press_timer(shell: &mut Shell, id: &Id) {
    shell.run(shell.timer_button(id).2);
}

/// How many tasks fit the filter, and how many there are.
type Counted = (u64, TaskView, Date, Filter, [usize; 2]);

/// Tasks as a list, a board, a week or a matrix.
#[derive(Default)]
pub struct Tasks {
    /// What it shows, when that is not up to the place that is open.
    scope: Option<TaskView>,
    add: AddField,
    list: TaskList,
    board: Board,
    week: Week,
    matrix: Matrix,
    /// What was drawn last.
    now: Option<(TaskView, Layout)>,
    /// The words that are looked for, while the field for them is open.
    words: Option<String>,
    counted: Option<Counted>,
    events: Option<(u64, Date, Arc<Vec<Occurrence>>)>,
    /// The question whether to delete all completed tasks is open.
    asking: bool,
}

impl View for Tasks {
    fn draws_bar(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let view = match (&self.scope, &shell.route) {
            (Some(scope), _) => scope.clone(),
            (None, Route::Tasks(view)) => view.clone(),
            _ => return,
        };
        self.draw(ui, shell, &view);
    }

    fn leave(&mut self, _: &mut Shell) {
        self.asking = false;
        self.words = None;
    }
}

fn title_of(shell: &Shell, view: &TaskView) -> String {
    match view {
        TaskView::Today => "Today".into(),
        TaskView::Inbox => "Inbox".into(),
        TaskView::Upcoming => "Upcoming".into(),
        TaskView::Someday => "Someday".into(),
        TaskView::Completed => "Completed".into(),
        TaskView::All => "All tasks".into(),
        TaskView::Project(id) => shell.ws.projects.get(id).map_or("Deleted project", |p| named(&p.name)).into(),
        TaskView::Tag(tag) => format!("#{tag}"),
    }
}

impl Tasks {
    /// Always shows `scope`, for a page that has a bar of its own.
    pub fn scoped(scope: TaskView) -> Self {
        Self { scope: Some(scope), ..Self::default() }
    }

    pub fn show_scoped(&mut self, ui: &mut Ui, shell: &mut Shell) {
        self.show(ui, shell);
    }

    fn draw(&mut self, ui: &mut Ui, shell: &mut Shell, view: &TaskView) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let page = ui.available_rect_before_wrap();
        let mut setup = Setup::load(&shell.ws, view);
        let before = setup.clone();
        if self.now.as_ref().is_none_or(|(old, _)| old != view) {
            (self.words, self.asking) = (None, false);
        }
        if self.now.as_ref() != Some(&(view.clone(), setup.layout)) {
            self.list.reset();
            self.board.forget();
            self.week.forget();
            self.matrix.forget();
            self.now = Some((view.clone(), setup.layout));
        }
        setup.filter.words = self.words.as_deref().unwrap_or("").trim().to_lowercase();
        if setup.layout == Layout::Week {
            let ask = ask(shell, view, &setup, setup.lanes);
            self.week.refresh(ui, shell, &mut self.list.picks, &ask);
        }
        if self.scope.is_none() {
            self.title(ui, shell, view, &mut setup);
        }
        space(ui, 8.0);
        let side = crate::kit::side(page.width());
        self.row(ui, shell, view, &mut setup, side);
        if !setup.filter.wishes.is_empty() {
            space(ui, 10.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| setup.filter_chips(ui, shell));
            });
        }
        space(ui, 16.0);
        self.content(ui, shell, view, &mut setup, side);
        if setup != before {
            setup.save(&mut shell.ws, view);
            ui.ctx().request_repaint();
        }
        let mut whole = ui.new_child(UiBuilder::new().id_salt("whole").max_rect(page));
        act::bar(&whole, shell, &mut self.list.picks, view);
        self.question(&mut whole, shell);
    }

    fn title(&mut self, ui: &mut Ui, shell: &mut Shell, view: &TaskView, setup: &mut Setup) {
        let [shown, all] = self.count(shell, view, &setup.filter);
        let count = match setup.layout {
            Layout::Week => self.week.title(shell),
            _ if all == 0 => String::new(),
            _ if setup.filter.is_empty() => all.to_string(),
            _ => format!("{shown} of {all}"),
        };
        let narrow = ui.available_width() < 560.0;
        list_bar(ui, &title_of(shell, view), &count, |ui| {
            let new = "New task";
            let new = if narrow {
                IconBtn::new("plus", new).primary().show(ui)
            } else {
                Btn::primary(new).icon("plus").show(ui)
            };
            if new.clicked() {
                self.new_task(shell, view);
            }
            self.more(ui, shell, view, setup);
            self.search(ui, narrow);
        });
    }

    fn new_task(&mut self, shell: &mut Shell, view: &TaskView) {
        // A task that is done has no use as a new one.
        if *view == TaskView::Completed {
            shell.run(Cmd::Go(Route::Tasks(TaskView::All)));
        }
        shell.run(Cmd::NewTask);
    }

    fn search(&mut self, ui: &mut Ui, narrow: bool) {
        let field = Field::new("find tasks", "Find in this list").icon("search");
        let id = field.id();
        let Some(words) = &mut self.words else {
            if IconBtn::new("search", "Find in this list").show(ui).clicked() {
                self.words = Some(String::new());
                focus(ui.ctx(), id, "");
            }
            return;
        };
        let has_keyboard = ui.memory(|m| m.has_focus(id));
        if has_keyboard && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.words = None;
            return;
        }
        let response = field.width(if narrow { 130.0 } else { 200.0 }).show(ui, words);
        if response.lost_focus() && words.trim().is_empty() {
            self.words = None;
        }
    }

    fn more(&mut self, ui: &mut Ui, shell: &mut Shell, view: &TaskView, setup: &mut Setup) {
        let opener = IconBtn::new("more", "List options").show(ui);
        menu(&opener, 210.0, |ui| {
            if setup.layout == Layout::List && !matches!(view, TaskView::Completed) {
                menu_title(ui, "Show");
                if Item::new("Done tasks").icon("check").checked(setup.done).show(ui) {
                    setup.done = !setup.done;
                }
                if *view == TaskView::Upcoming && Item::new("Events").icon("calendar").checked(setup.events).show(ui) {
                    setup.events = !setup.events;
                }
                menu_line(ui);
            }
            let any = self.list.picks.all().next().is_some();
            if Item::new("Select all").icon("select").keys("Ctrl+A").enabled(any).show(ui) {
                self.list.picks.pick_all();
            }
            if Item::new("Export").icon("export").enabled(any).show(ui) {
                self.export(shell, &title_of(shell, view));
            }
        });
    }

    fn export(&self, shell: &mut Shell, name: &str) {
        let tasks: Vec<&Task> = self.list.picks.all().filter_map(|id| shell.ws.tasks.get(id)).collect();
        let text = as_text(&tasks);
        let ask = FileAsk {
            pick: Pick::Save,
            title: "Export tasks".into(),
            types: Some(("Text", &["md", "txt"])),
            name: format!("{}.md", core_model::fsx::file_stem(name.trim_start_matches('#'))),
        };
        let ctx = shell.ctx.clone();
        shell.files.ask(&ctx, ask, move |shell, paths| {
            let Some(path) = paths.first() else { return };
            match core_model::fsx::write_atomic(path, text.as_bytes()) {
                Ok(()) => shell.toasts.info("Tasks exported"),
                Err(error) => shell.toasts.error(format!("The tasks could not be saved: {error}")),
            }
        });
    }

    /// The layouts, and what narrows and groups them.
    fn row(&mut self, ui: &mut Ui, shell: &Shell, view: &TaskView, setup: &mut Setup, side: f32) {
        let page = ui.available_width();
        let (_, rect) = ui.allocate_space(vec2(page, 28.0));
        let rect = rect.shrink2(vec2(side, 0.0));
        let inner = Rect::from_min_max(rect.min, rect.max + vec2(8.0, 0.0));
        let layout = egui::Layout::left_to_right(Align::Center);
        let mut ui = ui.new_child(UiBuilder::new().id_salt("layouts").max_rect(inner).layout(layout));
        ui.spacing_mut().item_spacing.x = 4.0;
        let choices: Vec<_> = Layout::ALL.into_iter().filter(|l| l.0.is_offered(view)).collect();
        if choices.len() > 1 && page >= SHORT {
            segments(&mut ui, &mut setup.layout, &choices);
        } else if choices.len() > 1 {
            icons(&mut ui, &mut setup.layout, &choices);
        }
        if setup.layout == Layout::Week {
            ui.add_space(8.0);
            self.week.steps(&mut ui, shell);
        }
        right(&mut ui, |ui| {
            if matches!(setup.layout, Layout::List | Layout::Board) {
                setup.group_button(ui, view, page < 560.0);
            }
            setup.filter_button(ui, shell, view);
            if *view == TaskView::Completed && self.list.picks.all().next().is_some() {
                self.asking |= Btn::plain("Delete all").icon("trash").show(ui).clicked();
            }
            if setup.layout == Layout::Week && page >= 860.0 {
                ui.add_space(8.0);
                Txt::detail(self.week.sum()).muted().one_line().show(ui);
            }
        });
    }

    fn content(&mut self, ui: &mut Ui, shell: &mut Shell, view: &TaskView, setup: &mut Setup, side: f32) {
        if !setup.filter.is_empty() && setup.layout != Layout::List && self.count(shell, view, &setup.filter)[0] == 0 {
            self.nothing(ui, shell, view, setup);
            return;
        }
        let ask = ask(shell, view, setup, setup.lanes);
        match setup.layout {
            Layout::List => self.rows(ui, shell, view, setup, side),
            Layout::Board => self.board.show(ui, shell, &mut self.list.picks, &ask, side),
            Layout::Week => self.week.show(ui, shell, &mut self.list.picks, &ask, side),
            Layout::Matrix => self.matrix.show(ui, shell, &mut self.list.picks, &ask, side),
        }
    }

    fn rows(&mut self, ui: &mut Ui, shell: &mut Shell, view: &TaskView, setup: &mut Setup, side: f32) {
        let page = ui.available_rect_before_wrap();
        let width = (page.width() - 2.0 * side).min(COLUMN);
        let main = Rect::from_min_size(page.min + vec2(side, 0.0), vec2(width, page.height()));
        let mut ui = ui.new_child(UiBuilder::new().id_salt("list").max_rect(main));
        ui.spacing_mut().item_spacing.y = 0.0;
        self.list.filter = setup.filter.clone();
        self.list.finished = setup.done;
        self.list.events = self.coming(shell, view, setup.events);
        self.list.prepare(&ui, shell, view, setup.sort);
        if *view != TaskView::Completed {
            let added = outdent(&mut ui, BLEED, |ui| self.add.show(ui, shell, FIELD, view));
            if let Some(id) = added {
                self.list.reveal(id);
            }
        }
        // The scroll bar is at the side of the page, so that no row lies under it.
        let from = main.min.x - BLEED;
        let rows = (width + 2.0 * BLEED).min(page.max.x - from - ui.spacing().scroll.bar_width);
        let whole = ui.available_rect_before_wrap().with_min_x(from).with_max_x(page.max.x);
        let shown = {
            let mut ui = ui.new_child(UiBuilder::new().id_salt("rows").max_rect(whole));
            ScrollArea::vertical().id_salt("tasks").auto_shrink(false).show(&mut ui, |ui| {
                ui.set_max_width(rows);
                space(ui, 8.0);
                if self.list.is_empty() {
                    self.nothing(ui, shell, view, setup);
                    space(ui, 40.0);
                }
                if self.list.show(ui, shell, view, setup.sort) && *view != TaskView::Completed {
                    self.add.focus(ui, FIELD);
                }
                space(ui, BAR + 24.0);
            })
        };
        setup.done = self.list.finished;
        fade_over(&ui, shown.inner_rect, shown.state.clamped_offset().y);
    }

    /// The events of the next days, for the heads of "Upcoming".
    fn coming(&mut self, shell: &Shell, view: &TaskView, wanted: bool) -> Arc<Vec<Occurrence>> {
        if *view != TaskView::Upcoming || !wanted {
            return Arc::default();
        }
        let (generation, today) = (shell.ws.generation(), shell.today);
        if let Some((g, day, events)) = &self.events
            && (*g, *day) == (generation, today)
        {
            return events.clone();
        }
        let events = Arc::new(agenda(shell, time::add_days(today, 1), time::add_days(today, 7)));
        self.events = Some((generation, today, events.clone()));
        events
    }

    fn count(&mut self, shell: &Shell, view: &TaskView, filter: &Filter) -> [usize; 2] {
        let (generation, today) = (shell.ws.generation(), shell.today);
        if let Some((g, v, day, f, count)) = &self.counted
            && (*g, *day) == (generation, today)
            && (v, f) == (view, filter)
        {
            return *count;
        }
        let tasks = shell.ws.tasks.items().iter().filter(|t| view.holds(t, today));
        let count = tasks.fold([0, 0], |[shown, all], task| [shown + usize::from(filter.holds(task)), all + 1]);
        self.counted = Some((generation, view.clone(), today, filter.clone(), count));
        count
    }

    fn question(&mut self, ui: &mut Ui, shell: &mut Shell) {
        if !self.asking {
            return;
        }
        let done: Vec<Id> = self.list.picks.all().cloned().collect();
        let count = done.len();
        let title = if count == 1 { "Delete the completed task?" } else { "Delete all completed tasks?" };
        let what = if count == 1 { "1 task moves".into() } else { format!("{count} tasks move") };
        let days = core_model::trash::KEEP_DAYS;
        let text = format!("{what} to the trash and can be restored for {days} days.");
        match confirm(ui.ctx(), "delete completed", title, &text, "Delete", true) {
            Answer::Waiting => {}
            Answer::No => self.asking = false,
            Answer::Yes => {
                self.asking = false;
                shell.run(Cmd::Delete(done.into_iter().map(|id| Ref::new(RefKind::Task, id)).collect()));
            }
        }
    }

    fn nothing(&mut self, ui: &mut Ui, shell: &mut Shell, view: &TaskView, setup: &mut Setup) {
        above_empty(ui);
        if !setup.filter.is_empty() {
            let text = "Other tasks are here, but not with all of this.";
            if empty(ui, "filter", "Nothing fits these filters", text, Some(("close", "Clear the filters"))) {
                (setup.filter.wishes, self.words) = (Vec::new(), None);
                ui.ctx().request_repaint();
            }
            return;
        }
        let (icon, title, text) = match view {
            TaskView::Today => ("today", "Nothing for today", "Tasks that are due or planned today show up here."),
            TaskView::Inbox => ("inbox", "The inbox is empty", "Tasks without a day and a project wait here."),
            TaskView::Upcoming => ("upcoming", "Nothing is planned", "Tasks for the coming days show up here."),
            TaskView::Someday => ("someday", "Nothing for someday", "Tasks without a hurry are kept here."),
            TaskView::Completed => ("check", "Nothing is completed yet", "Tasks that are done are kept here."),
            TaskView::All => ("tasks", "No open tasks", "Everything there is to do shows up here."),
            TaskView::Project(_) => ("projects", "No open tasks", "Tasks of this project show up here."),
            TaskView::Tag(_) => ("tag", "No open tasks", "Tasks with this tag show up here."),
        };
        if *view == TaskView::Completed {
            if empty(ui, icon, title, text, Some(("tasks", "Show open tasks"))) {
                shell.run(Cmd::Go(Route::Tasks(TaskView::All)));
            }
        } else if empty(ui, icon, title, text, Some(("plus", "Add a task"))) {
            self.add.focus(ui, FIELD);
        }
    }
}

fn ask(shell: &Shell, view: &TaskView, setup: &Setup, sort: Sort) -> Ask {
    Ask {
        view: view.clone(),
        sort,
        filter: setup.filter.clone(),
        today: shell.today,
        first: shell.config.first_weekday(),
        finished: true,
        plain: false,
        events: Arc::default(),
    }
}

/// The layouts in a narrow window, where their names have no room.
fn icons(ui: &mut Ui, layout: &mut Layout, choices: &[(Layout, &str, &str)]) {
    let t = theme();
    let (track, own) = ui.allocate_exact_size(vec2(30.0 * choices.len() as f32 + 4.0, 28.0), Sense::hover());
    ui.painter().rect_filled(track, CornerRadius::same(7), t.track);
    let now = *layout;
    for (i, (choice, icon, name)) in choices.iter().enumerate() {
        let place = Rect::from_min_size(track.min + vec2(2.0 + 30.0 * i as f32, 2.0), vec2(30.0, 24.0));
        let response = ui.interact(place, own.id.with(i), Sense::click());
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, now == *choice, *name));
        if now == *choice {
            raise(ui.painter(), place, 5, t.seg_on, Level::One);
        }
        let ink = if now == *choice || response.hovered() { t.text } else { t.muted };
        crate::icons::paint(ui.painter(), icon, place.center(), 15.0, ink, false);
        focus_ring(ui, &response, place, 5);
        if tooltip(response, name, "").clicked() {
            *layout = *choice;
        }
    }
}

#[cfg(test)]
pub mod tests;
