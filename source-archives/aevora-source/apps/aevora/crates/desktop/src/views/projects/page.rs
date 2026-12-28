use super::activity::{Happened, History, Who};
use super::{Tally, archive, known_icon, project_items, project_ref, set_later, share_bar, since, target_words};
use crate::capture::read_task;
use crate::fonts::REGULAR;
use crate::icons;
use crate::kit::{
    self, Btn, Column, Field, IconBtn, Item, Plan, Property, Row, Txt, above_empty, clock_text, context, date_menu,
    digits, drag, drop_letter, empty, focus, focus_ring, icon_menu, lane, length_text, line, menu, menu_line,
    menu_title, plan_menu, popover, property, right, scroll, section_with, segmented, space, start_over, submitted,
    tab_words, tint_menu, touch, view_bar,
};
use crate::parts::{
    Drafts, InPlace, RowLook, TASK_TEXT, TaskRow, agenda, finder, fit_task, named, open_event, outdent, project_ring,
    project_share, quick_marks, shy, task_height, toggle_done,
};
use crate::route::{ProjectTab, Route, icon_of};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::views::View;
use crate::views::calendar::MonthOf;
use crate::views::details::act::task_menu;
use crate::views::pages::Table;
use crate::views::tasks::Tasks;
use core_model::calendar::Occurrence;
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::tasks::{Task, TaskView};
use core_model::{Actor, Id, Ref, RefKind, time};
use eframe::egui;
use egui::{
    Color32, CornerRadius, Key, Modifiers, Popup, Rect, Response, Role, Sense, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use jiff::Timestamp;
use jiff::civil::Date;
use std::collections::HashMap;

const WIDTH: f32 = 660.0;
/// Below this width of the sheet the tabs are a menu.
const TIGHT: f32 = 560.0;
/// How far a row goes past its words at both sides.
const BLEED: f32 = 10.0;
const TASKS: usize = 6;
const THINGS: usize = 6;
const EVENTS: usize = 3;
const STEPS: usize = 8;
/// How far ahead the next events are looked for.
const DAYS_AHEAD: i64 = 60;
/// Seconds that a completed task stays where it was.
const STAY: f64 = 2.0;
/// Where the values of the facts begin.
const VALUE: f32 = 92.0;

#[derive(Clone, Copy, Debug, PartialEq, Hash)]
enum Part {
    Name,
    Description,
}

/// A page or canvas of the project.
struct Thing {
    target: Ref,
    title: String,
    about: String,
    icon: &'static str,
    tint: Option<Tint>,
    updated: Timestamp,
}

type EventsFor = (u64, Id, Date);

/// One project with everything that belongs to it.
#[derive(Default)]
pub struct ProjectView {
    drafts: Drafts<(Id, Part)>,
    /// The project that was just made and has no name yet.
    unnamed: Option<Id>,
    events: Option<(EventsFor, Vec<Occurrence>)>,
    history: History,
    /// How many steps of the history are shown, and of which project.
    steps: Option<(Id, usize)>,
    /// The project whose things are shown to the end.
    whole: Option<Id>,
    /// Tasks that were just completed, and until when they stay.
    stay: HashMap<Id, f64>,
    /// The other tabs, and the project that they are about.
    parts: Option<(Id, Parts)>,
}

struct Parts {
    tasks: Tasks,
    month: MonthOf,
    shelf: Shelf,
    notes: Table,
    documents: Table,
}

impl Parts {
    fn of(shell: &Shell, project: &Id) -> Self {
        let mut pages = shell.ws.pages.iter().filter(|p| p.project.as_ref() == Some(project)).peekable();
        let only_notes = pages.peek().is_some() && pages.all(|p| p.shelf == Shelf::Notes);
        let table = |shelf| Table::scoped(shelf, Some(project.clone()));
        Self {
            tasks: Tasks::scoped(TaskView::Project(project.clone())),
            month: MonthOf::default(),
            shelf: if only_notes { Shelf::Notes } else { Shelf::Documents },
            notes: table(Shelf::Notes),
            documents: table(Shelf::Documents),
        }
    }
}

fn here(shell: &Shell) -> Option<Project> {
    let Route::Project(id, _) = &shell.route else { return None };
    shell.ws.projects.get(id).cloned()
}

fn tab(shell: &Shell) -> ProjectTab {
    let Route::Project(_, tab) = shell.route else { return ProjectTab::Overview };
    tab
}

fn change(shell: &mut Shell, label: &str, id: &Id, change: impl FnOnce(&mut Project)) {
    shell.ws.change::<Project>(label, id, change);
}

impl View for ProjectView {
    fn draws_bar(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(project) = here(shell) else { return };
        ui.spacing_mut().item_spacing.y = 0.0;
        let fresh = shell.fresh.as_ref() == Some(&project.id);
        if fresh {
            shell.fresh = None;
            self.unnamed = Some(project.id.clone());
        }
        let unnamed = self.unnamed.as_ref();
        let rested = self.drafts.rested(ui.ctx(), |(id, part)| *part != Part::Name || unnamed != Some(id));
        if let Some(((id, part), text)) = rested {
            self.write(shell, &id, part, &text);
        }
        head(ui, shell, &project);
        match tab(shell) {
            ProjectTab::Overview => self.overview(ui, shell, &project),
            tab => self.scoped(ui, shell, &project, tab),
        }
        if fresh {
            focus(ui.ctx(), InPlace::id_of((&project.id, Part::Name)), &project.name);
        }
    }

    fn has_inspector(&self, shell: &Shell) -> bool {
        here(shell).is_some()
    }

    fn inspector_bar(&mut self, ui: &mut Ui, _shell: &mut Shell) {
        Txt::control("Progress").size(13.5).show(ui);
    }

    fn inspector(&mut self, ui: &mut Ui, shell: &mut Shell) {
        if let Some(project) = here(shell) {
            self.progress(ui, shell, &project);
        }
    }

    fn undo(&mut self, shell: &mut Shell, _redo: bool) -> bool {
        self.write_draft(shell);
        false
    }

    fn store(&mut self, shell: &mut Shell) {
        if let Some(((id, part), text)) = self.drafts.unwritten(|_| true) {
            self.write(shell, &id, part, &text);
        }
    }

    fn leave(&mut self, shell: &mut Shell) {
        self.write_draft(shell);
        self.stay.clear();
        let Some(id) = self.unnamed.take() else { return };
        let is_blank = |p: &Project| p.name.trim().is_empty() && p.description.trim().is_empty();
        // When it was undone already, redo must not bring it back either.
        if shell.ws.projects.get(&id).is_none_or(is_blank) && is_unused(shell, &id) {
            shell.ws.discard(&project_ref(&id));
        }
    }
}

/// The tabs and what can be done with the whole project.
fn head(ui: &mut Ui, shell: &mut Shell, project: &Project) {
    let room = ui.available_width();
    let counts = [
        0,
        shell.ws.tasks.items().iter().filter(|t| t.project.as_ref() == Some(&project.id) && !t.is_done()).count(),
        0,
        shell.ws.pages.iter().filter(|p| p.project.as_ref() == Some(&project.id)).count(),
        shell.ws.boards.list().iter().filter(|b| b.info.project.as_ref() == Some(&project.id)).count(),
    ];
    let labels: Vec<String> = ProjectTab::ALL
        .iter()
        .zip(counts)
        .map(|(tab, n)| if n > 0 && room >= 680.0 { format!("{} {n}", tab.label()) } else { tab.label().into() })
        .collect();
    let now = tab(shell);
    let mut next = now;
    let target = project_ref(&project.id);
    let mut cmds = Vec::new();
    let mut star = None;
    view_bar(
        ui,
        |ui| {
            if room >= TIGHT {
                let choices: Vec<(ProjectTab, &str)> =
                    ProjectTab::ALL.into_iter().zip(labels.iter().map(String::as_str)).collect();
                segmented(ui, &mut next, &choices);
                return;
            }
            let opener = Btn::secondary(now.label()).icon("chevron-down").name("Part of the project").show(ui);
            menu(&opener, 180.0, |ui| {
                for (tab, n) in ProjectTab::ALL.into_iter().zip(counts) {
                    let keys = if n > 0 { n.to_string() } else { String::new() };
                    if Item::new(tab.label()).keys(keys).checked(tab == now).show(ui) {
                        next = tab;
                    }
                }
            });
        },
        |ui| {
            let new = crate::views::main_action(ui, "New", if room < TIGHT { 400.0 } else { 0.0 });
            menu(&new, 180.0, |ui| {
                for (icon, label, cmd) in [
                    ("tasks", "Task", Cmd::NewTask),
                    ("calendar", "Event", Cmd::NewEvent(None)),
                    ("notes", "Note", Cmd::NewNote),
                    ("documents", "Document", Cmd::NewDocument),
                    ("canvas", "Canvas", Cmd::NewCanvas),
                ] {
                    if Item::new(label).icon(icon).show(ui) {
                        cmds.push(cmd);
                    }
                }
            });
            let more = IconBtn::new("more", "More").show(ui);
            menu(&more, 210.0, |ui| project_items(ui, shell, project));
            crate::views::inspector_button(ui, shell);
            let kept = shell.is_favorite(&target);
            let label = if kept { "Remove from favorites" } else { "Add to favorites" };
            let button = IconBtn::new("star", label);
            let button = if kept { button.color(Color32::TRANSPARENT) } else { button };
            let button = button.show(ui);
            if kept {
                icons::paint_full(ui.painter(), "star", button.rect.center(), 16.0, theme().text);
            }
            if button.clicked() {
                star = Some(!kept);
            }
        },
    );
    if let Some(on) = star {
        shell.set_favorite(&target, on);
    }
    cmds.into_iter().for_each(|cmd| shell.run(cmd));
    if next != now {
        shell.run(Cmd::Go(Route::Project(project.id.clone(), next)));
    }
}

/// Gives a new project its name. Making the project and naming it are one
/// step, and the sidebar shows the name while it is typed.
fn name_new(shell: &mut Shell, id: &Id, name: &str) {
    if let Some(project) = shell.ws.projects.get(id).cloned() {
        shell.ws.discard(&project_ref(id));
        shell.ws.put("Add project", Project { name: name.into(), ..project });
    }
}

fn is_unused(shell: &Shell, id: &Id) -> bool {
    let ws = &shell.ws;
    let is_here = |project: &Option<Id>| project.as_ref() == Some(id);
    !(ws.tasks.items().iter().any(|t| is_here(&t.project))
        || ws.events.items().iter().any(|e| is_here(&e.project))
        || ws.pages.iter().any(|p| is_here(&p.project))
        || ws.boards.list().iter().any(|b| is_here(&b.info.project)))
}

impl ProjectView {
    // The name and what the project is about

    fn write_draft(&mut self, shell: &mut Shell) {
        if let Some(((id, part), text)) = self.drafts.take() {
            self.write(shell, &id, part, &text);
        }
    }

    fn write(&mut self, shell: &mut Shell, id: &Id, part: Part, text: &str) {
        if part == Part::Description {
            shell.ws.change::<Project>("Describe project", id, |p| p.description = text.into());
            return;
        }
        let name = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return;
        }
        if self.unnamed.as_ref() == Some(id) {
            self.unnamed = None;
            name_new(shell, id, &name);
        } else {
            shell.ws.change::<Project>("Rename project", id, |p| p.name = name);
        }
    }

    fn text(&mut self, ui: &mut Ui, shell: &mut Shell, id: &Id, part: Part, stored: &str, narrow: bool) {
        let key = (id.clone(), part);
        let mut text = self.drafts.text(&key, stored);
        let edit = match part {
            Part::Name => InPlace::new((id, part), "Name", "Name of the project", Txt::title("").narrow(narrow)),
            Part::Description => {
                let look = Txt::new("").size(15.5).line(24.0).soft();
                InPlace::new((id, part), "Description", "Add a description", look).lines(1)
            }
        };
        let edited = edit.show(ui, &mut text);
        if edited.response.changed() && part == Part::Name && self.unnamed.as_ref() == Some(id) {
            name_new(shell, id, text.trim());
        }
        if edited.response.changed()
            && let Some(((id, part), text)) = self.drafts.typed(key, text, ui.input(|i| i.time))
        {
            self.write(shell, &id, part, &text);
        }
        if edited.is_left() {
            self.write_draft(shell);
        }
    }

    /// What another part of the app shows, for this project alone.
    fn scoped(&mut self, ui: &mut Ui, shell: &mut Shell, project: &Project, tab: ProjectTab) {
        if self.parts.as_ref().is_none_or(|(id, _)| *id != project.id) {
            self.parts = Some((project.id.clone(), Parts::of(shell, &project.id)));
        }
        let Some((_, parts)) = &mut self.parts else { return };
        match tab {
            ProjectTab::Tasks => parts.tasks.show_scoped(ui, shell),
            ProjectTab::Calendar => {
                let room = egui::UiBuilder::new().id_salt("month").max_rect(ui.available_rect_before_wrap());
                parts.month.show(&mut ui.new_child(room), shell, &project.id);
            }
            ProjectTab::Pages => {
                let count = |shelf: Shelf| {
                    let pages = shell.ws.pages.iter();
                    pages.filter(|p| p.shelf == shelf && p.project.as_ref() == Some(&project.id)).count()
                };
                let words =
                    [format!("Documents {}", count(Shelf::Documents)), format!("Notes {}", count(Shelf::Notes))];
                let choices = [(Shelf::Documents, words[0].as_str()), (Shelf::Notes, words[1].as_str())];
                let mut shelf = parts.shelf;
                space(ui, 8.0);
                if shelf == Shelf::Notes { &mut parts.notes } else { &mut parts.documents }.show(ui, shell, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    tab_words(ui, &mut shelf, &choices);
                });
                parts.shelf = shelf;
            }
            _ => canvases(ui, shell, project),
        }
    }

    // The overview

    fn overview(&mut self, ui: &mut Ui, shell: &mut Shell, project: &Project) {
        let narrow = ui.available_width() < TIGHT;
        scroll(ui, ("project", project.id.as_str()), |ui| {
            lane(ui, WIDTH, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                space(ui, if narrow { 14.0 } else { 26.0 });
                icon_button(ui, shell, project);
                space(ui, 12.0);
                self.text(ui, shell, &project.id, Part::Name, &project.name, narrow);
                space(ui, 4.0);
                self.text(ui, shell, &project.id, Part::Description, &project.description, narrow);
                if project.archived {
                    space(ui, 12.0);
                    ui.horizontal(|ui| {
                        Txt::new("This project is archived.").soft().show(ui);
                        ui.add_space(6.0);
                        if Btn::secondary("Bring back").small().show(ui).clicked() {
                            archive(shell, &project.id, false);
                        }
                    });
                }
                if !shell.inspector || shell.peek.is_some() {
                    space(ui, 14.0);
                    chips(ui, shell, project);
                }
                space(ui, 24.0);
                self.next(ui, shell, project);
                space(ui, 24.0);
                self.things(ui, shell, project);
                space(ui, 48.0);
            });
        });
    }

    /// The tasks that come next, and a line for a new one.
    fn next(&mut self, ui: &mut Ui, shell: &mut Shell, project: &Project) {
        let now = ui.input(|i| i.time);
        self.stay.retain(|_, until| *until > now);
        let is_here = |t: &&Task| t.project.as_ref() == Some(&project.id);
        let mut list: Vec<Task> = shell.ws.tasks.items().iter().filter(is_here).cloned().collect();
        let open = list.iter().filter(|t| !t.is_done()).count();
        list.retain(|t| !t.is_done() || self.stay.contains_key(&t.id));
        let far = Date::MAX;
        list.sort_by_key(|t| {
            let day = t.day().unwrap_or(far);
            (t.is_someday(), day, t.at(), std::cmp::Reverse(t.priority), t.created, t.id.clone())
        });
        let count = if open > 0 { open.to_string() } else { String::new() };
        head_with(ui, "Next", &count, 8.0, |ui| {
            if Btn::word("All tasks").show(ui).clicked() {
                shell.run(Cmd::Go(Route::Project(project.id.clone(), ProjectTab::Tasks)));
            }
        });
        space(ui, 2.0);
        outdent(ui, BLEED, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            list.truncate(TASKS);
            let no_length = !list.iter().any(|t| t.minutes().is_some());
            for task in &list {
                self.task(ui, shell, task, no_length, now);
            }
            add_field(ui, shell, project);
        });
    }

    fn task(&mut self, ui: &mut Ui, shell: &mut Shell, task: &Task, no_length: bool, now: f64) {
        let target = Ref::new(RefKind::Task, task.id.clone());
        let selected = shell.peek.as_ref() == Some(&target);
        let dragged = matches!(drag::current(ui.ctx()), Some(drag::Dragged::Tasks(ids)) if ids.contains(&task.id));
        let row =
            TaskRow { task, selected, joined: [false; 2], project: false, day: None, height: task_height(ui, shell) };
        // The button that picks a day stands where the tools would be.
        let tools = task.is_done() || task.day().is_some() || task.is_someday();
        let look = RowLook { tools, wide_day: true, pick_day: true, no_length, drag: true, dragged };
        let shown = row.show_as(ui, shell, look);
        drag::begin(ui, &shown.response, drag::Dragged::Tasks(vec![task.id.clone()]), &task.title);
        if shown.toggled {
            if !task.is_done() {
                self.stay.insert(task.id.clone(), now + STAY);
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(STAY));
            }
            toggle_done(shell, &task.id);
        } else if shown.response.clicked() {
            shell.open(&target);
        }
        if shown.start {
            shell.run(shell.timer_button(&task.id).2);
        }
        if let Some(plan) = &shown.plan {
            let was = Plan {
                day: task.day(),
                time: task.at(),
                minutes: task.minutes(),
                evening: shell.today != Date::MAX
                    && task.day().is_some_and(|day| task.at().is_none() && task.is_evening(day)),
                someday: task.is_someday(),
            };
            if let Some(plan) = plan_menu(plan, was, shell.dates(true), shell.config.twelve_hour) {
                shell.ws.change::<Task>("Plan task", &task.id, |task| set_plan(task, plan));
            }
        }
        if let Some(more) = &shown.more {
            menu(more, 210.0, |ui| task_menu(ui, shell, &task.id));
        }
        context(&shown.response, 210.0, |ui| task_menu(ui, shell, &task.id));
    }

    /// Pages and canvases, the last changed first.
    fn things(&mut self, ui: &mut Ui, shell: &mut Shell, project: &Project) {
        let list = things_of(shell, &project.id);
        let count = if list.is_empty() { String::new() } else { list.len().to_string() };
        let mut whole = self.whole.as_ref() == Some(&project.id);
        let mut put_in = None;
        head_with(ui, "Pages and canvases", &count, 6.0, |ui| {
            let plus = IconBtn::new("plus", "Add a page or canvas").small().show(ui);
            put_in = popover(&plus, 250.0, |ui| {
                for (icon, label, cmd) in [
                    ("notes", "New note", Cmd::NewNote),
                    ("documents", "New document", Cmd::NewDocument),
                    ("canvas", "New canvas", Cmd::NewCanvas),
                ] {
                    if Item::new(label).icon(icon).show(ui) {
                        shell.run(cmd);
                    }
                }
                menu_line(ui);
                menu_title(ui, "Or add one that is there");
                finder(ui, shell, "Find a page or canvas", |r| {
                    matches!(r.kind, RefKind::Note | RefKind::Document | RefKind::Canvas)
                        && !list.iter().any(|t| t.target == *r)
                })
            })
            .flatten();
            if list.len() > THINGS {
                let label = if whole { "Show fewer".to_string() } else { format!("Show all {}", list.len()) };
                if Btn::word(&label).show(ui).clicked() {
                    whole = !whole;
                }
            }
        });
        if whole {
            self.whole = Some(project.id.clone());
        } else {
            self.whole = None;
        }
        if let Some(target) = put_in {
            set_project(shell, &target, Some(project.id.clone()));
        }
        space(ui, 2.0);
        if list.is_empty() {
            quiet(ui, "Notes, documents and canvases of this project stand here.");
        }
        outdent(ui, BLEED, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for thing in list.iter().take(if whole { usize::MAX } else { THINGS }) {
                thing_row(ui, shell, thing);
            }
        });
    }

    // The progress

    fn progress(&mut self, ui: &mut Ui, shell: &mut Shell, project: &Project) {
        let t = theme();
        let tally = Tally::all(shell).get(&project.id).copied().unwrap_or_default();
        let all = tally.open + tally.done;
        ui.spacing_mut().item_spacing.y = 0.0;
        scroll(ui, ("progress", project.id.as_str()), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let words = Txt::new("  tasks done").muted().line(30.0);
            Txt::number(format!("{} of {all}", tally.done)).even().then(words).show(ui);
            space(ui, 8.0);
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
            share_bar(ui, bar, tally.share(), t.tint(project.color).solid, t.picked);
            space(ui, 9.0);
            Txt::detail(left_words(shell, project, all)).lines(2).show(ui);
            space(ui, 18.0);
            facts(ui, shell, project);
            divider(ui);
            self.coming(ui, shell, project);
            divider(ui);
            self.happened(ui, shell, project);
            space(ui, 24.0);
        });
    }

    fn coming(&mut self, ui: &mut Ui, shell: &mut Shell, project: &Project) {
        head_with(ui, "Coming up", "", 6.0, |ui| {
            if IconBtn::new("plus", "Add an event").small().show(ui).clicked() {
                shell.run(Cmd::NewEvent(None));
            }
        });
        let key = (shell.ws.generation(), project.id.clone(), shell.today);
        if self.events.as_ref().is_none_or(|(k, _)| *k != key) {
            let until = time::add_days(shell.today, DAYS_AHEAD);
            let mut list = agenda(shell, shell.today, until);
            list.retain(|e| shell.ws.events.get(&e.event).is_some_and(|e| e.project.as_ref() == Some(&project.id)));
            self.events = Some((key, list));
        }
        let list: Vec<Occurrence> = self
            .events
            .iter()
            .flat_map(|(_, list)| list)
            .filter(|e| e.end.timestamp() > shell.now)
            .take(EVENTS)
            .cloned()
            .collect();
        if list.is_empty() {
            quiet(ui, "Nothing in the next two months.");
        }
        outdent(ui, 8.0, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for event in &list {
                event_line(ui, shell, event);
            }
        });
    }

    fn happened(&mut self, ui: &mut Ui, shell: &mut Shell, project: &Project) {
        section_with(ui, "What happened", "", |_| {});
        self.history.refresh(shell, &project.id);
        let list = &self.history.list;
        if list.is_empty() {
            quiet(ui, "Nothing yet.");
            return;
        }
        let steps = self.steps.as_ref().filter(|(id, _)| *id == project.id).map_or(STEPS, |(_, steps)| *steps);
        let last = list.len().min(steps);
        outdent(ui, 8.0, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, one) in list[..last].iter().enumerate() {
                step_line(ui, shell, one, i > 0, i + 1 < last);
            }
        });
        if list.len() > last {
            space(ui, 6.0);
            if Btn::secondary("Show more").small().show(ui).clicked() {
                self.steps = Some((project.id.clone(), steps + STEPS));
            }
        }
    }
}

/// "8 left, 6 h 10 of them planned."
fn left_words(shell: &Shell, project: &Project, all: usize) -> String {
    let (open, minutes) = open_work(shell, &project.id);
    match (open, minutes) {
        _ if all == 0 => "It has no tasks yet.".into(),
        (0, _) => "Everything is done.".into(),
        (_, 0) => format!("{open} left."),
        _ => format!("{open} left, {} of them planned.", length_text(minutes)),
    }
}

/// How many tasks are open, and the minutes that they are planned to take.
fn open_work(shell: &Shell, project: &Id) -> (usize, u32) {
    let open = shell.ws.tasks.items().iter().filter(|t| t.project.as_ref() == Some(project) && !t.is_done());
    open.fold((0, 0), |(count, sum), task| (count + 1, sum + task.minutes().unwrap_or(0)))
}

fn status_word(project: &Project) -> &'static str {
    match () {
        _ if project.archived => "Archived",
        _ if project.is_later() => "Later",
        _ => "Active",
    }
}

fn status_items(ui: &mut Ui, shell: &mut Shell, project: &Project) {
    let now = status_word(project);
    for (label, later) in [("Active", false), ("Later", true)] {
        if Item::new(label).checked(now == label).show(ui) {
            if project.archived {
                archive(shell, &project.id, false);
            }
            set_later(shell, &project.id, later);
        }
    }
    menu_line(ui);
    if !project.archived && Item::new("Archive").icon("archive").show(ui) {
        archive(shell, &project.id, true);
    }
    if project.archived && Item::new("Bring back").icon("restore").show(ui) {
        archive(shell, &project.id, false);
    }
}

fn target_menu(opener: &Response, shell: &mut Shell, project: &Project) {
    let day = project.target();
    if let Some(day) = date_menu(opener, day, day.is_some(), shell.dates(true)) {
        change(shell, "Set the target", &project.id, |p| p.target.set(day));
    }
}

/// The facts as chips, for when the progress is not beside the page.
fn chips(ui: &mut Ui, shell: &mut Shell, project: &Project) {
    let color = theme().tint(project.color).solid;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        let share = project_share(shell, &project.id).unwrap_or(0.0);
        let (status, _) = property(ui, Property::Ring(color, share), "Status", Some(status_word(project)), false);
        menu(&status, 180.0, |ui| status_items(ui, shell, project));
        let words = project.target().map(|day| target_words(day, shell, false));
        let (target, cleared) = property(ui, Property::Icon("flag"), "Target", words.as_deref(), false);
        target_menu(&target, shell, project);
        if cleared {
            change(shell, "Set the target", &project.id, |p| p.target.set(None));
        }
        let (_, minutes) = open_work(shell, &project.id);
        if minutes > 0 {
            let words = format!("{} left", length_text(minutes));
            if property(ui, Property::Icon("clock"), "Planned", Some(&words), false).0.clicked() {
                shell.run(Cmd::Go(Route::Project(project.id.clone(), ProjectTab::Tasks)));
            }
        }
    });
}

fn icon_button(ui: &mut Ui, shell: &mut Shell, project: &Project) {
    let look = theme().tint(project.color);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
    let label = if project.icon().is_some() { "Change the icon" } else { "Add an icon" };
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    ui.painter().rect_filled(rect, CornerRadius::same(10), look.paper);
    ui.painter().rect_filled(rect, CornerRadius::same(10), touch(&response));
    let icon = project.icon().and_then(known_icon).unwrap_or("projects");
    icons::paint(ui.painter(), icon, rect.center(), 21.0, look.text, false);
    focus_ring(ui, &response, rect, 10);
    let chosen = menu(&response, 260.0, |ui| icon_menu(ui, project.icon(), Some(project.color))).flatten();
    if let Some((icon, tint)) = chosen {
        change(shell, "Set the icon", &project.id, |p| {
            p.icon.set(icon.map(String::from));
            p.color = tint.unwrap_or(p.color);
        });
    }
    response.on_hover_text(label);
}

/// The line under the tasks, which makes a new one.
fn add_field(ui: &mut Ui, shell: &mut Shell, project: &Project) {
    let id = project.id.as_str();
    let t = theme();
    let mut text = shell.ws.typed(id).to_string();
    let hint = format!("Add a task to {}", named(&project.name));
    let (rect, around) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::CLICK);
    let field = Field::new(id, &hint).name("Add a task").bare().marks(quick_marks(shell, &text));
    let field_id = field.id();
    let focused = ui.memory(|m| m.has_focus(field_id));
    let fill = if focused { t.field } else { touch(&around) };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    icons::paint(ui.painter(), "plus", pos2(rect.min.x + 18.5, rect.center().y), 17.0, t.faint, false);
    let height = ui.fonts_mut(|f| f.row_height(&REGULAR.at(13.5)));
    let mut end = rect.max.x - 10.0;
    if rect.width() >= 480.0 {
        end = kit::paint_keycaps(ui, pos2(end, rect.center().y), if focused { "Enter" } else { "N" }) - 8.0;
    }
    let top = (rect.center().y - height / 2.0).round();
    let place = Rect::from_min_max(pos2(rect.min.x + TASK_TEXT, top), pos2(end, top + height));
    let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("new task").max_rect(place));
    let response = field.show(&mut inner, &mut text);
    let free = !shell.busy && !Popup::is_any_open(ui.ctx());
    if around.clicked() || (free && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::N))) {
        drop_letter(ui.ctx());
        focus(ui.ctx(), field_id, &text);
        response.scroll_to_me(None);
    }
    if submitted(ui, &response) && !text.trim().is_empty() {
        let mut task = read_task(shell, &std::mem::take(&mut text), None);
        fit_task(&mut task, &TaskView::Project(project.id.clone()), shell.today);
        shell.ws.put("Add task", task);
        start_over(ui.ctx(), response.id);
        response.request_focus();
    }
    shell.ws.set_typed(id, &text);
}

fn set_plan(task: &mut Task, plan: Plan) {
    task.set_someday(plan.someday);
    match plan.day {
        _ if plan.someday => {}
        Some(day) if plan.evening => task.plan_evening(day),
        day => task.plan(day, plan.time),
    }
    task.set_minutes(plan.minutes);
}

fn thing_row(ui: &mut Ui, shell: &mut Shell, thing: &Thing) {
    let t = theme();
    let title = named(&thing.title);
    let row = Row::new(("project thing", thing.target.id.as_str()), title).height(34.0);
    let mut out = false;
    let response = row.show(ui, |ui, over| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (sign, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        let ink = thing.tint.map_or(t.muted, |tint| t.tint(tint).solid);
        icons::paint(ui.painter(), thing.icon, sign.center(), 16.0, ink, false);
        right(ui, |ui| {
            let when = since(thing.updated, shell);
            digits(when, 12.0, REGULAR).line(16.0).faint().show(ui);
            out = shy(ui, over, IconBtn::new("close", "Take out of the project").small()).clicked();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                Txt::new(title).medium().one_line().show(ui);
                if ui.available_width() > 60.0 {
                    Txt::detail(thing.about.as_str()).show(ui);
                }
            });
        });
    });
    if out {
        set_project(shell, &thing.target, None);
    } else if response.clicked() {
        shell.open(&thing.target);
    }
    thing_menu(&response, shell, thing);
}

fn thing_menu(response: &Response, shell: &mut Shell, thing: &Thing) {
    context(response, 210.0, |ui| {
        if Item::new("Open").icon(thing.icon).show(ui) {
            shell.open(&thing.target);
        }
        if let Some(route) = shell.route_to(&thing.target)
            && Item::new("Open in a new tab").icon("external").show(ui)
        {
            shell.run(Cmd::OpenTab(route));
        }
        menu_line(ui);
        if Item::new("Take out of the project").icon("projects").show(ui) {
            set_project(shell, &thing.target, None);
        }
        if Item::new("Delete").icon("trash").danger().show(ui) {
            shell.run(Cmd::Delete(vec![thing.target.clone()]));
        }
    });
}

/// The canvases of the project as a table.
fn canvases(ui: &mut Ui, shell: &mut Shell, project: &Project) {
    let list: Vec<Thing> =
        things_of(shell, &project.id).into_iter().filter(|t| t.target.kind == RefKind::Canvas).collect();
    if list.is_empty() {
        above_empty(ui);
        let text = "Collect ideas and draw plans for this project.";
        if empty(ui, "canvas", "No canvases yet", text, Some(("plus", "New canvas"))) {
            shell.run(Cmd::NewCanvas);
        }
        return;
    }
    let columns =
        [Column::new("Name", "text", 0.0), Column::new("Inside", "", 110.0), Column::new("Changed", "", 100.0).right()];
    let table = kit::Table::new("canvases of a project", &columns).row_height(40.0);
    let side = crate::kit::side(ui.available_width()) as i8;
    scroll(ui, ("canvases", project.id.as_str()), |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: side, right: side, top: 8, bottom: 40 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            table.head(ui, None);
            for thing in &list {
                let row = table.row(ui, thing.target.id.as_str(), named(&thing.title), false, |ui, i| match i {
                    0 => {
                        ui.spacing_mut().item_spacing.x = 9.0;
                        let (sign, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        icons::paint(ui.painter(), thing.icon, sign.center(), 16.0, theme().muted, false);
                        Txt::new(named(&thing.title)).medium().one_line().show(ui);
                    }
                    1 => _ = digits(thing.about.as_str(), 13.0, REGULAR).muted().show(ui),
                    _ => _ = digits(since(thing.updated, shell), 13.0, REGULAR).muted().show(ui),
                });
                if row.clicked() {
                    shell.open(&thing.target);
                }
                thing_menu(&row, shell, thing);
            }
        });
    });
}

fn divider(ui: &mut Ui) {
    space(ui, 14.0);
    line(ui);
    space(ui, 9.0);
}

/// One line of the facts. The value is what can be pressed.
fn fact(ui: &mut Ui, name: &str, value: &str, sign: impl FnOnce(&Ui, egui::Pos2) -> bool, sense: Sense) -> Response {
    let t = theme();
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 30.0));
    let y = rect.center().y;
    Txt::new(name).size(13.0).faint().paint_in(ui, rect);
    let left = rect.min.x + VALUE;
    let ink = if value == NOT_SET { t.faint } else { t.text };
    let words = Txt::new(value).color(ink).one_line().galley(ui, (rect.max.x - left - 30.0).max(20.0));
    let id = ui.scope_id().with(("fact", name));
    let sizing = left + words.size().x;
    let probe = Rect::from_min_max(pos2(left - 8.0, rect.min.y + 1.0), pos2(sizing + 28.0, rect.max.y - 1.0));
    let response = ui.interact(probe, id, sense);
    if sense.senses_click() {
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}: {value}")));
        ui.painter().rect_filled(probe, CornerRadius::same(6), touch(&response));
        focus_ring(ui, &response, probe, 6);
    } else {
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{name}: {value}")));
    }
    let lead = if sign(ui, pos2(left + 6.5, y)) { 20.0 } else { 0.0 };
    ui.painter().galley(pos2(left + lead, y - words.size().y / 2.0), words, ink);
    response
}

const NOT_SET: &str = "Not set";

fn facts(ui: &mut Ui, shell: &mut Shell, project: &Project) {
    let color = theme().tint(project.color).solid;
    let ring = |ui: &Ui, at| {
        project_ring(ui, shell, &project.id, at, 14.0);
        true
    };
    let status = fact(ui, "Status", status_word(project), ring, Sense::click());
    menu(&status, 180.0, |ui| status_items(ui, shell, project));
    let words = project.target().map_or_else(|| NOT_SET.to_string(), |day| target_words(day, shell, true));
    let target = fact(ui, "Target", &words, |_, _| false, Sense::click());
    target_menu(&target, shell, project);
    let is_here = |t: &&Task| t.project.as_ref() == Some(&project.id);
    let worked: u32 = shell.ws.tasks.items().iter().filter(is_here).map(Task::spent).sum();
    let words = if worked > 0 { length_text(worked) } else { "Nothing yet".into() };
    fact(ui, "Worked", &words, |_, _| false, Sense::hover()).on_hover_text("What the timer counted for its tasks.");
    let dot = |ui: &Ui, at: egui::Pos2| {
        ui.painter().rect_filled(Rect::from_center_size(at, Vec2::splat(9.0)), CornerRadius::same(3), color);
        true
    };
    let tint = fact(ui, "Color", project.color.label(), dot, Sense::click());
    if let Some(tint) = menu(&tint, 180.0, |ui| tint_menu(ui, Some(project.color))).flatten() {
        change(shell, "Color project", &project.id, |p| p.color = tint);
    }
}

/// An event with its day and hour at the end of the row.
fn event_line(ui: &mut Ui, shell: &mut Shell, event: &Occurrence) {
    let t = theme();
    let id = ("next event", event.event.as_str(), event.key.to_string());
    let selected = shell.peek.as_ref().is_some_and(|p| p.id == event.event) && shell.peek_day == Some(event.key);
    let title = named(&event.title);
    let response = Row::new(id, title).height(30.0).pad(8.0).selected(selected).show(ui, |ui, _| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (bar, _) = ui.allocate_exact_size(vec2(3.0, 14.0), Sense::hover());
        ui.painter().rect_filled(bar, CornerRadius::same(2), t.tint(event.color).solid);
        right(ui, |ui| {
            let words = event_words(event, shell);
            digits(words, 12.0, REGULAR).line(16.0).faint().show(ui);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                Txt::new(title).one_line().show(ui);
            });
        });
    });
    if response.clicked() {
        open_event(shell, event);
    }
}

/// "Tomorrow, all day" or "Fri 20, 11:00".
fn event_words(event: &Occurrence, shell: &Shell) -> String {
    let start = event.start.date();
    let day = match shell.today.until(start).map_or(i32::MAX, |span| span.get_days()) {
        ..=0 => "Today".into(),
        1 => "Tomorrow".into(),
        2..=20 => start.strftime("%a %-d").to_string(),
        _ => start.strftime("%-d %b").to_string(),
    };
    if event.all_day || start < shell.today {
        format!("{day}, all day")
    } else {
        format!("{day}, {}", clock_text(event.start.time(), shell.config.twelve_hour))
    }
}

/// A step of the history, on the line that goes through all of them.
fn step_line(ui: &mut Ui, shell: &mut Shell, one: &Happened, before: bool, after: bool) {
    let t = theme();
    let id = ("step", one.target.id.as_str(), one.at.as_second());
    let response = Row::new(id, &one.text).height(32.0).pad(8.0).show(ui, |ui, _| {
        let room = ui.max_rect();
        let at = pos2(room.min.x + 8.5, room.center().y);
        let thread = egui::Stroke::new(1.0, t.line_strong);
        if before {
            ui.painter().vline(at.x, room.min.y..=at.y - 7.0, thread);
        }
        if after {
            ui.painter().vline(at.x, at.y + 7.0..=room.max.y, thread);
        }
        let color = match one.who {
            Who::Agent => t.agent,
            Who::Done => t.good,
            Who::You => t.faint,
        };
        ui.painter().circle_filled(at, 3.5, color);
        ui.add_space(24.0);
        right(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            digits(since(one.at, shell), 12.0, REGULAR).line(16.0).faint().show(ui);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                Txt::new(one.text.as_str()).size(13.0).soft().one_line().show(ui);
            });
        });
    });
    if response.clicked() {
        shell.open(&one.target);
    }
}

/// A head whose tools go `past` the right end, so that what is in them ends
/// where the rows do.
fn head_with(ui: &mut Ui, label: &str, note: &str, past: f32, tools: impl FnOnce(&mut Ui)) {
    section_with(ui, label, note, |ui| {
        let room = ui.available_rect_before_wrap();
        let room = egui::UiBuilder::new().max_rect(room.with_max_x(room.max.x + past));
        tools(&mut ui.new_child(room.layout(egui::Layout::right_to_left(egui::Align::Center))));
    });
}

fn quiet(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        Txt::detail(text).lines(2).show(ui);
    });
}

fn things_of(shell: &Shell, project: &Id) -> Vec<Thing> {
    let pages = shell.ws.pages.iter().filter(|p| p.project.as_ref() == Some(project));
    let pages = pages.map(|p| {
        let chosen = p.icon().and_then(|(name, tint)| Some((known_icon(name)?, tint)));
        Thing {
            target: Ref::new(p.shelf.kind(), p.id.clone()),
            title: shell.name_of(&Ref::new(p.shelf.kind(), p.id.clone())).unwrap_or_default(),
            about: p.excerpt.clone(),
            icon: chosen.map_or(icon_of(p.shelf.kind()), |(icon, _)| icon),
            tint: chosen.and_then(|(_, tint)| tint),
            updated: p.updated,
        }
    });
    let boards = shell.ws.boards.list();
    let boards = boards.iter().filter(|b| b.info.project.as_ref() == Some(project)).map(|b| Thing {
        target: Ref::new(RefKind::Canvas, b.info.id.clone()),
        title: b.info.title.clone(),
        about: match b.objects {
            0 => String::new(),
            1 => "1 object".into(),
            n => format!("{n} objects"),
        },
        icon: "canvas",
        tint: Some(Tint::Teal),
        updated: b.info.updated,
    });
    let mut list: Vec<Thing> = pages.chain(boards).collect();
    list.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.target.cmp(&b.target)));
    list
}

/// Puts a page or canvas into a project, or takes it out.
fn set_project(shell: &mut Shell, target: &Ref, project: Option<Id>) {
    if target.kind != RefKind::Canvas {
        shell.ws.pages.edit(&target.id, |p| p.project = project);
        return;
    }
    let done = match shell.ws.boards.open(&target.id, &mut shell.ws.notices) {
        Ok(board) => {
            let mut draft =
                board.edit(Actor::Human, if project.is_some() { "Set the project" } else { "Leave the project" });
            draft.info(|info| info.project = project);
            draft.commit().map(drop).map_err(|e| e.to_string())
        }
        Err(problem) => Err(problem),
    };
    // The list of canvases knows of a change only after a save.
    shell.ws.save();
    if let Err(problem) = done {
        shell.toasts.error(format!("The canvas could not be changed: {problem}"));
    }
}
