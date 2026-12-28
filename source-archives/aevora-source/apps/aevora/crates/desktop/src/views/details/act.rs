//! What can be done with one task or with several at once.

use crate::kit::{Item, Plan, length_text, menu_line, menu_title, submenu};
use crate::parts::{day_in_text, named, new_event, priority_items, project_items, toggle_done};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::calendar::{Event, When};
use core_model::history::Author;
use core_model::pages::Shelf;
use core_model::projects::Tint;
use core_model::tasks::{Priority, State, Task, as_text};
use core_model::workspace::Stored;
use core_model::{Id, Ref, RefKind, time};
use eframe::egui::{Context, Id as Name, Ui};
use jiff::Span;

fn task_ref(id: &Id) -> Ref {
    Ref::new(RefKind::Task, id.clone())
}

pub fn tasks<'a>(shell: &'a Shell, ids: &'a [Id]) -> impl Iterator<Item = &'a Task> {
    ids.iter().filter_map(|id| shell.ws.tasks.get(id))
}

/// What all tasks have in common, or nothing.
pub fn same<T: PartialEq>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

/// Changes tasks in one step that can be undone. Returns how many changed.
pub fn change(shell: &mut Shell, ids: &[Id], label: &str, change: impl Fn(&mut Task)) -> usize {
    let changed = tasks(shell, ids).filter_map(|old| {
        let mut task = old.clone();
        change(&mut task);
        (task != *old).then(|| task.wrap())
    });
    let items: Vec<_> = changed.collect();
    let count = items.len();
    let label = if count > 1 { format!("{label} for {count} tasks") } else { label.to_string() };
    if count > 0 && shell.ws.put_all(&label, items) { count } else { 0 }
}

/// "Task moved to Friday" or "3 tasks moved to Friday".
pub fn say(shell: &mut Shell, count: usize, what: &str) {
    match count {
        0 => {}
        1 => shell.offer_undo(format!("Task {what}")),
        n => shell.offer_undo(format!("{n} tasks {what}")),
    }
}

/// Completes tasks, or opens them again when all are done.
pub fn toggle(shell: &mut Shell, ids: &[Id]) {
    if let [id] = ids {
        return toggle_done(shell, id);
    }
    if tasks(shell, ids).all(Task::is_done) {
        change(shell, ids, "Reopen", |t| t.done = None);
    } else {
        let now = time::now();
        let count = change(shell, ids, "Complete", |t| t.done = t.done.or(Some(now)));
        say(shell, count, "completed");
    }
}

pub fn plan_of(task: &Task) -> Plan {
    Plan {
        day: task.start,
        time: task.at(),
        minutes: task.minutes(),
        evening: task.evening.get() == Some(&true) && task.start.is_some(),
        someday: task.is_someday(),
    }
}

/// The plan that tasks share, for the menu about all of them.
pub fn common_plan(shell: &Shell, ids: &[Id]) -> Plan {
    match ids {
        [id] => shell.ws.tasks.get(id).map(plan_of).unwrap_or_default(),
        _ => Plan { day: same(tasks(shell, ids).map(|t| t.start)).flatten(), ..Plan::default() },
    }
}

/// Several tasks that get a day keep their own hours.
pub fn set_plan(task: &mut Task, plan: Plan, keep_hour: bool) {
    match plan.day {
        _ if plan.someday => task.set_someday(true),
        Some(day) if plan.evening && plan.time.is_none() => task.plan_evening(day),
        Some(day) => task.plan(Some(day), plan.time.or(task.at().filter(|_| keep_hour))),
        None => {
            task.set_someday(false);
            task.plan(None, None);
        }
    }
    if plan.minutes.is_some() {
        task.set_minutes(plan.minutes);
    }
}

pub fn plan(shell: &mut Shell, ids: &[Id], plan: Plan) -> usize {
    let label = if plan.day.is_none() && !plan.someday { "Take off the plan" } else { "Plan" };
    change(shell, ids, label, |t| set_plan(t, plan, ids.len() > 1))
}

/// Where a plan leads, inside of a sentence.
pub fn plan_text(plan: Plan, shell: &Shell) -> String {
    match plan.day {
        _ if plan.someday => "Someday".into(),
        Some(day) if plan.evening && day == shell.today => "this evening".into(),
        Some(day) => day_in_text(day, shell.today),
        None => "no day".into(),
    }
}

pub fn state_label(state: Option<State>) -> &'static str {
    state.map_or("Done", State::label)
}

/// The states as lines of a menu. None stands for done.
pub fn state_items(ui: &mut Ui, now: Option<Option<State>>) -> Option<Option<State>> {
    let states = [
        (Some(State::Todo), Tint::Neutral),
        (Some(State::Doing), Tint::Blue),
        (Some(State::Waiting), Tint::Yellow),
        (None, Tint::Green),
    ];
    let mut chosen = None;
    for (state, tint) in states {
        let item = Item::new(state_label(state)).dot(theme().tint(tint).solid).checked(now == Some(state));
        if item.show(ui) {
            chosen = Some(state);
        }
    }
    chosen
}

pub fn state_of(task: &Task) -> Option<State> {
    (!task.is_done()).then(|| task.state())
}

pub fn set_state(shell: &mut Shell, ids: &[Id], state: Option<State>) {
    let now = time::now();
    let Some(state) = state else {
        let count = change(shell, ids, "Complete", |t| t.done = t.done.or(Some(now)));
        return say(shell, count, "completed");
    };
    change(shell, ids, "Set the state", |t| {
        t.done = None;
        t.set_state(state);
    });
}

pub fn set_length(shell: &mut Shell, ids: &[Id], minutes: Option<u32>) {
    change(shell, ids, "Set the length", |t| t.set_minutes(minutes));
}

pub fn set_project(shell: &mut Shell, ids: &[Id], project: Option<Id>) {
    change(shell, ids, "Set the project", |t| t.project.clone_from(&project));
}

pub fn set_priority(shell: &mut Shell, ids: &[Id], priority: Priority) {
    change(shell, ids, "Set the priority", |t| t.priority = priority);
}

fn length_items(ui: &mut Ui, now: Option<Option<u32>>) -> Option<Option<u32>> {
    let mut chosen = None;
    for minutes in [5, 10, 15, 25, 30, 45, 60, 90, 120, 180] {
        if Item::new(&length_text(minutes)).checked(now == Some(Some(minutes))).show(ui) {
            chosen = Some(Some(minutes));
        }
    }
    menu_line(ui);
    if Item::new("No length").icon("close").show(ui) {
        chosen = Some(None);
    }
    chosen
}

pub fn duplicate(shell: &mut Shell, ids: &[Id]) -> Vec<Id> {
    let copies: Vec<Task> = tasks(shell, ids).map(copy_of).collect();
    let made: Vec<Id> = copies.iter().map(|t| t.id.clone()).collect();
    let label = if made.len() == 1 { "Duplicate task" } else { "Duplicate tasks" };
    if !made.is_empty() {
        shell.ws.put_all(label, copies.into_iter().map(Stored::wrap).collect());
    }
    made
}

fn copy_of(task: &Task) -> Task {
    let mut copy = super::super::tasks::copy_of(task);
    copy.at = task.at.clone();
    (copy.minutes, copy.evening) = (task.minutes.clone(), task.evening.clone());
    (copy.someday, copy.state) = (task.someday.clone(), task.state.clone());
    copy
}

pub fn trash(shell: &mut Shell, ids: &[Id]) {
    shell.run(Cmd::Delete(ids.iter().map(task_ref).collect()));
}

/// An event with the title, the day and the length of a task. The task stays
/// and is linked to it.
pub fn make_event(shell: &mut Shell, id: &Id) {
    let Some(task) = shell.ws.tasks.get(id).cloned() else { return };
    let plain = new_event(shell, task.day());
    let when = match (&plain.when, task.start.zip(task.at())) {
        (When::Time { zone, .. }, Some((day, at))) => {
            let start = day.to_datetime(at);
            let length = Span::new().minutes(i64::from(task.minutes().unwrap_or(60)));
            When::Time { start, end: start.checked_add(length).unwrap_or(start), zone: zone.clone() }
        }
        (When::Time { start, zone, .. }, None) if task.minutes().is_some() => {
            let length = Span::new().minutes(i64::from(task.minutes().unwrap_or(60)));
            When::Time { start: *start, end: start.checked_add(length).unwrap_or(*start), zone: zone.clone() }
        }
        (when, _) => when.clone(),
    };
    let color = shell.ws.project(task.project.as_ref()).map_or(Tint::Blue, |p| p.color);
    let links = std::iter::once(task_ref(id)).chain(task.links).collect();
    let event =
        Event { title: task.title, description: task.description, when, color, project: task.project, links, ..plain };
    let made = shell.ws.put("Make an event of a task", event);
    shell.peek_day = None;
    shell.open(&Ref::new(RefKind::Event, made));
}

/// A note with the words and the steps of a task, which goes to the trash.
pub fn make_page(shell: &mut Shell, id: &Id) {
    let Some(task) = shell.ws.tasks.get(id).cloned() else { return };
    let steps = task.subtasks.iter().map(|s| format!("- [{}] {}\n", if s.done { "x" } else { " " }, s.title));
    let steps: String = steps.collect();
    let gap = if task.description.is_empty() || steps.is_empty() { "" } else { "\n\n" };
    let body = format!("{}{gap}{steps}", task.description);
    let page = shell.ws.pages.create(Shelf::Notes, "", named(&task.title), &body);
    shell.ws.pages.made_by(&page, Author::You);
    shell.ws.pages.edit(&page, |p| (p.project, p.tags) = (task.project.clone(), task.tags.clone()));
    shell.run(Cmd::Delete(vec![task_ref(id)]));
    shell.run(Cmd::Open(Ref::new(RefKind::Note, page)));
}

pub fn copy_text(shell: &mut Shell, ids: &[Id]) {
    let list: Vec<&Task> = tasks(shell, ids).collect();
    shell.ctx.copy_text(as_text(&list));
    shell.toasts.info("Copied as text");
}

/// The last lines of each menu about tasks.
pub fn last_items(ui: &mut Ui, shell: &mut Shell, ids: &[Id]) {
    if Item::new("Duplicate").icon("duplicate").show(ui) {
        let made = duplicate(shell, ids);
        if let ([_], [one]) = (ids, &made[..]) {
            shell.open(&task_ref(one));
        }
    }
    if let [id] = ids {
        if Item::new("Make an event of it").icon("calendar").show(ui) {
            make_event(shell, id);
        }
        if Item::new("Turn into a page").icon("notes").show(ui) {
            make_page(shell, id);
        }
    }
    if Item::new("Copy as text").icon("copy").show(ui) {
        copy_text(shell, ids);
    }
    menu_line(ui);
    if Item::new("Move to the trash").icon("trash").keys("Del").danger().show(ui) {
        trash(shell, ids);
    }
}

/// Everything that can be done with these tasks. Returns the plan when one was
/// chosen, so that a list can say where they went.
pub fn menu_items(ui: &mut Ui, shell: &mut Shell, ids: &[Id]) -> Option<Plan> {
    if ids.len() > 1 {
        menu_title(ui, &format!("{} tasks", ids.len()));
    }
    let done = tasks(shell, ids).all(Task::is_done);
    let (icon, label) = if done { ("restore", "Reopen") } else { ("check", "Done") };
    if Item::new(label).icon(icon).keys("Space").show(ui) {
        toggle(shell, ids);
    }
    if let ([id], false) = (ids, done) {
        let (icon, label, cmd) = shell.timer_button(id);
        if Item::new(label).icon(icon).show(ui) {
            shell.run(cmd);
        }
    }
    menu_line(ui);
    let now = common_plan(shell, ids);
    let week = time::add_days(time::week_start(shell.today, shell.config.first_weekday()), 7);
    let tomorrow = time::add_days(shell.today, 1);
    let on = |day| Plan { day: Some(day), someday: false, evening: false, ..now };
    let evening = Plan { evening: true, ..Plan::on(shell.today) };
    let someday = Plan { someday: true, ..Plan::default() };
    let lines = [
        ("Today", "today", "T", on(shell.today)),
        ("This evening", "evening", "E", evening),
        ("Tomorrow", "arrow-right", "", on(tomorrow)),
        ("Next week", "week", "", on(week)),
        ("Someday", "someday", "", someday),
        ("No day", "close", "", Plan::default()),
    ];
    let mut chosen = None;
    for (name, icon, key, to) in lines {
        let is_there = |plan: Plan| (plan.day, plan.evening, plan.someday) == (to.day, to.evening, to.someday);
        let on = tasks(shell, ids).map(plan_of).all(is_there);
        if Item::new(name).icon(icon).keys(key).checked(on).show(ui) {
            chosen = Some(to);
        }
    }
    if tasks(shell, ids).any(|t| t.at().is_some()) && Item::new("Take the hour away").icon("clock").show(ui) {
        change(shell, ids, "Take the hour away", |t| t.plan(t.start, None));
    }
    menu_line(ui);
    let project = same(tasks(shell, ids).map(|t| t.project.clone()));
    let project = project.as_ref().map(Option::as_ref);
    let picked = submenu(ui, Item::new("Project").icon("projects"), 210.0, |ui| project_items(ui, shell, project));
    if let Some(project) = picked.flatten() {
        set_project(shell, ids, project);
    }
    let state = same(tasks(shell, ids).map(state_of));
    if let Some(state) = submenu(ui, Item::new("State").icon("board"), 170.0, |ui| state_items(ui, state)).flatten() {
        set_state(shell, ids, state);
    }
    let length = same(tasks(shell, ids).map(Task::minutes));
    if let Some(length) = submenu(ui, Item::new("Length").icon("timer"), 150.0, |ui| length_items(ui, length)).flatten()
    {
        set_length(shell, ids, length);
    }
    let priority = same(tasks(shell, ids).map(|t| t.priority));
    let picked = submenu(ui, Item::new("Priority").icon("flag"), 170.0, |ui| priority_items(ui, priority));
    if let Some(priority) = picked.flatten() {
        set_priority(shell, ids, priority);
    }
    menu_line(ui);
    last_items(ui, shell, ids);
    if let Some(to) = chosen {
        plan(shell, ids, to);
    }
    chosen
}

/// The menu of a task where no list of tasks says where it went.
pub fn task_menu(ui: &mut Ui, shell: &mut Shell, id: &Id) {
    if let Some(plan) = menu_items(ui, shell, std::slice::from_ref(id)) {
        say(shell, 1, &format!("moved to {}", plan_text(plan, shell)));
    }
}

/// Tells the details to move the keyboard to the title when they open.
pub fn rename(shell: &mut Shell, id: &Id) {
    shell.ctx.data_mut(|d| d.insert_temp(renaming(), id.clone()));
    shell.open(&task_ref(id));
}

fn renaming() -> Name {
    Name::unique("rename a task")
}

pub(super) fn take_rename(ctx: &Context, id: &Id) -> bool {
    let wanted = ctx.data(|d| d.get_temp::<Id>(renaming())).is_some_and(|wanted| wanted == *id);
    if wanted {
        ctx.data_mut(|d| d.remove::<Id>(renaming()));
    }
    wanted
}
