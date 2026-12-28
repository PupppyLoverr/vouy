use super::act::{self, Asked};
use super::group::Put;
use super::matrix::SQUARES;
use crate::kit::drag::{self, Dragged};
use crate::kit::{Plan, drop_letter, focused_by_key, length_text, plan_menu, ring};
use crate::parts::{day_in_text, named, toggle_done};
use crate::shell::{Cmd, Shell};
use crate::views::details::act::plan_text;
use core_model::tasks::{Priority, State, Task, TaskView};
use core_model::workspace::Stored;
use core_model::{Id, Ref, RefKind, time};
use eframe::egui;
use egui::style::ScrollAnimation;
use egui::{EventFilter, FocusDirection, InputState, Key, Modifiers, Popup, Rect, Response, Ui};
use jiff::Timestamp;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Seconds that a completed task stays where it was.
pub const STAY: f64 = 2.0;
const PAGE: isize = 12;

/// What the person is on and what is picked, in whatever way the tasks are laid
/// out: the list is one lane, a board has several side by side.
pub struct Picks {
    lanes: Vec<Vec<Id>>,
    /// The control of a task.
    control: fn(&Id) -> egui::Id,
    pub cursor: Option<Id>,
    anchor: Option<Id>,
    pub picked: HashSet<Id>,
    /// A task had the keyboard when they were last drawn.
    pub active: bool,
    /// The cursor was moved with the keyboard, so it is drawn.
    by_key: bool,
    pub reveal: Option<Id>,
    /// What a key asked for, on the row of the cursor.
    pub asked: Option<Asked>,
    /// Where the row of the cursor is.
    pub at: Option<Rect>,
    /// Tasks that were ticked a moment ago, and when they were done before.
    pub held: HashMap<Id, Option<Timestamp>>,
    held_until: f64,
    /// The cursor moved by a key, and its column may be out of view.
    came: bool,
    /// Grows with every change of `held`.
    pub turn: u64,
}

impl Default for Picks {
    fn default() -> Self {
        Self {
            lanes: Vec::new(),
            control: row_id,
            cursor: None,
            anchor: None,
            picked: HashSet::new(),
            active: false,
            by_key: false,
            reveal: None,
            asked: None,
            at: None,
            held: HashMap::new(),
            held_until: 0.0,
            came: false,
            turn: 0,
        }
    }
}

/// What several tasks share. A field is set when all of them have that value.
pub struct Common {
    pub done: bool,
    pub someday: bool,
    pub plan: Plan,
    pub minutes: Option<Option<u32>>,
    pub priority: Option<Priority>,
    pub state: Option<State>,
    pub project: Option<Option<Id>>,
}

/// What a key asked of the layout.
#[derive(Default)]
pub struct Wants {
    /// The field for a new task.
    pub field: bool,
    /// The targets go to the lane at this place.
    pub lane: Option<usize>,
}

pub fn task_ref(id: &Id) -> Ref {
    Ref::new(RefKind::Task, id.clone())
}

pub fn row_id(id: &Id) -> egui::Id {
    crate::kit::Row::new(("task", id.as_str()), "").id()
}

/// What was done to the row or the card of a task.
pub struct Touched {
    pub response: Response,
    pub toggled: bool,
    pub plan: Option<Response>,
    pub start: bool,
    pub more: Option<Response>,
}

impl Touched {
    pub fn new(response: Response, toggled: bool) -> Self {
        Self { response, toggled, plan: None, start: false, more: None }
    }
}

impl Picks {
    /// Says what is shown now. Tasks that are gone are no longer picked, and the
    /// cursor goes to a neighbor.
    pub fn set(&mut self, ui: &Ui, control: fn(&Id) -> egui::Id, lanes: Vec<Vec<Id>>) {
        let before = std::mem::replace(&mut self.lanes, lanes);
        self.control = control;
        let there: HashSet<&Id> = self.lanes.iter().flatten().collect();
        self.picked.retain(|id| there.contains(id));
        if self.anchor.as_ref().is_some_and(|id| !there.contains(id)) {
            self.anchor = None;
        }
        let Some(cursor) = self.cursor.as_ref().filter(|id| !there.contains(id)) else { return };
        let lane = before.iter().find_map(|lane| Some((lane, lane.iter().position(|id| id == cursor)?)));
        let next = lane.and_then(|(lane, at)| {
            let (above, below) = lane.split_at(at);
            below.iter().chain(above.iter().rev()).find(|id| there.contains(id)).cloned()
        });
        if let Some(id) = next.as_ref().filter(|_| self.active) {
            ui.memory_mut(|m| m.request_focus(control(id)));
        }
        self.cursor = next;
    }

    pub fn all(&self) -> impl Iterator<Item = &Id> {
        self.lanes.iter().flatten()
    }

    pub fn is_picked(&self, id: &Id) -> bool {
        self.picked.contains(id)
    }

    /// Whether its row is drawn as chosen.
    pub fn is_on(&self, shell: &Shell, id: &Id) -> bool {
        if self.picked.is_empty() { shell.peek.as_ref() == Some(&task_ref(id)) } else { self.is_picked(id) }
    }

    pub fn is_dragged(&self, ui: &Ui, id: &Id) -> bool {
        matches!(drag::current(ui.ctx()), Some(Dragged::Tasks(ids)) if ids.contains(id))
    }

    pub fn pick_all(&mut self) {
        self.picked = self.lanes.iter().flatten().cloned().collect();
    }

    fn put_cursor(&mut self, id: &Id) {
        (self.cursor, self.anchor) = (Some(id.clone()), Some(id.clone()));
    }

    /// What a change of this task is for: all that are picked when it is one of
    /// them.
    fn with(&self, id: &Id) -> Vec<Id> {
        if self.is_picked(id) { self.targets() } else { vec![id.clone()] }
    }

    /// Answers to what was done to the row or the card of a task.
    pub fn touched(&mut self, ui: &Ui, shell: &mut Shell, view: &TaskView, id: &Id, touched: Touched, radius: u8) {
        let Touched { response, toggled, plan, start, more } = touched;
        if response.gained_focus() && focused_by_key(&response) {
            self.put_cursor(id);
            self.came = true;
            ui.scroll_to_rect_animation(response.rect.expand(8.0), None, ScrollAnimation::none());
        }
        if response.has_focus() && self.by_key && !focused_by_key(&response) {
            ring(ui, response.rect, radius);
        }
        if self.cursor.as_ref() == Some(id) {
            self.at = Some(response.rect);
        }
        if toggled {
            self.by_key = ui.input(|i| !i.pointer.any_released());
            self.put_cursor(id);
            self.hold(ui, shell, std::slice::from_ref(id));
            toggle_done(shell, id);
            response.request_focus();
        } else if start {
            super::press_timer(shell, id);
        } else if response.clicked() {
            let keys = ui.input(|i| i.modifiers);
            self.by_key = false;
            self.click(shell, id, keys);
            response.request_focus();
        } else if response.secondary_clicked() {
            if !self.is_picked(id) {
                self.picked.clear();
            }
            self.by_key = false;
            self.put_cursor(id);
        }
        if response.drag_started() {
            let title = shell.ws.tasks.get(id).map(|t| t.title.clone()).unwrap_or_default();
            drag::begin(ui, &response, Dragged::Tasks(self.with(id)), &title);
        }
        if let Some(opener) = plan
            && let Some(task) = shell.ws.tasks.get(id)
            && let Some(plan) = plan_menu(&opener, plan_of(task), shell.dates(true), shell.config.twelve_hour)
        {
            let ids = self.with(id);
            self.plan(shell, view, &ids, &plan);
        }
        if let Some(more) = more {
            if more.clicked() && !self.is_picked(id) {
                self.picked.clear();
                self.put_cursor(id);
            }
            act::more_menu(&more, shell, self, view);
        }
        act::row_menu(&response, shell, self, view);
    }

    fn click(&mut self, shell: &mut Shell, id: &Id, keys: Modifiers) {
        if keys.shift {
            let from = self.anchor.clone().or_else(|| self.cursor.clone()).unwrap_or_else(|| id.clone());
            if !keys.command {
                self.picked.clear();
            }
            self.pick_range(&from, id);
            self.anchor = Some(from);
        } else if keys.command {
            // The task that is open already counts as the first of several.
            if self.picked.is_empty()
                && let Some(open) = self.cursor.clone().filter(|c| c != id && shell.peek == Some(task_ref(c)))
            {
                self.picked.insert(open);
            }
            if !self.picked.remove(id) {
                self.picked.insert(id.clone());
            }
            self.anchor = Some(id.clone());
        } else {
            self.picked.clear();
            self.anchor = Some(id.clone());
            shell.open(&task_ref(id));
        }
        self.cursor = Some(id.clone());
    }

    fn pick_range(&mut self, from: &Id, to: &Id) {
        let all: Vec<&Id> = self.lanes.iter().flatten().collect();
        let place = |id: &Id| all.iter().position(|other| *other == id);
        match (place(from), place(to)) {
            (Some(a), Some(b)) => self.picked.extend(all[a.min(b)..=a.max(b)].iter().map(|id| (*id).clone())),
            _ => _ = self.picked.insert(to.clone()),
        }
    }

    // Ticked tasks stay for a moment

    fn hold(&mut self, ui: &Ui, shell: &Shell, ids: &[Id]) {
        for task in ids.iter().filter_map(|id| shell.ws.tasks.get(id)) {
            self.held.entry(task.id.clone()).or_insert(task.done);
        }
        self.held_until = ui.input(|i| i.time) + STAY;
        self.turn += 1;
    }

    pub fn let_go(&mut self, ui: &Ui) {
        if self.held.is_empty() {
            return;
        }
        let left = self.held_until - ui.input(|i| i.time);
        if left <= 0.0 {
            self.held.clear();
            self.turn += 1;
        } else {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(left.max(0.01)));
        }
    }

    // The keyboard

    pub fn keys(&mut self, ui: &Ui, shell: &mut Shell, view: &TaskView) -> Wants {
        let ctx = ui.ctx().clone();
        let focused = ctx.memory(|m| m.focused());
        let on_row = focused.is_some() && focused == self.cursor.as_ref().map(self.control);
        self.active = on_row;
        let mut wants = Wants::default();
        if Popup::is_any_open(&ctx) || !ui.memory(|m| m.allows_interaction(ui.layer_id())) {
            return wants;
        }
        if focused.is_some() && !on_row {
            return wants;
        }
        let sideways = self.lanes.len() > 1;
        if on_row && let Some(id) = focused {
            let filter = EventFilter { vertical_arrows: true, horizontal_arrows: sideways, ..EventFilter::default() };
            ctx.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        }
        if ctx.input(|i| i.events.is_empty()) {
            return wants;
        }
        if sideways {
            wants.lane = self.across(ui, shell);
        }
        self.walk(ui, shell);
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
            self.pick_all();
        }
        if !shell.busy && ctx.input(|i| i.key_pressed(Key::Escape)) && self.step_back(ui, shell) {
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
        if on_row || self.has_open_cursor(shell) || !self.picked.is_empty() {
            self.act_on_keys(ui, shell, view);
        }
        wants.field = ctx.input_mut(|i| plain(i, Key::N));
        if wants.field {
            drop_letter(&ctx);
        }
        wants
    }

    fn has_open_cursor(&self, shell: &Shell) -> bool {
        self.cursor.as_ref().is_some_and(|id| shell.peek == Some(task_ref(id)))
    }

    /// Escape drops what is picked, then closes the inspector. Returns whether
    /// there was one of them.
    fn step_back(&mut self, ui: &Ui, shell: &mut Shell) -> bool {
        if !self.picked.is_empty() {
            self.picked.clear();
        } else if shell.peek.is_some() {
            shell.run(Cmd::CloseInspector);
        } else {
            return false;
        }
        if let Some(id) = &self.cursor {
            ui.memory_mut(|m| m.request_focus((self.control)(id)));
        }
        true
    }

    fn walk(&mut self, ui: &Ui, shell: &mut Shell) {
        let moves = [
            (Key::ArrowDown, 1),
            (Key::ArrowUp, -1),
            (Key::PageDown, PAGE),
            (Key::PageUp, -PAGE),
            (Key::Home, isize::MIN),
            (Key::End, isize::MAX),
        ];
        for (key, by) in moves {
            let (extend, go) = ui.input_mut(|i| {
                let extend = i.consume_key(Modifiers::SHIFT, key);
                (extend, extend || plain(i, key))
            });
            if go {
                ui.memory_mut(|m| m.move_focus(FocusDirection::None));
                self.step(ui, shell, by, extend);
            }
        }
    }

    /// The lane of a task and its place in there.
    pub fn place(&self, id: &Id) -> Option<(usize, usize)> {
        self.lanes.iter().enumerate().find_map(|(lane, ids)| Some((lane, ids.iter().position(|other| other == id)?)))
    }

    /// Left and Right go to the next lane that has tasks. With Ctrl they take
    /// the task along: then the result is the lane it goes to.
    fn across(&mut self, ui: &Ui, shell: &mut Shell) -> Option<usize> {
        let (lane, at) = self.cursor.as_ref().and_then(|id| self.place(id))?;
        for (key, by) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
            if self.active && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, key)) {
                ui.memory_mut(|m| m.move_focus(FocusDirection::None));
                return lane.checked_add_signed(by).filter(|to| *to < self.lanes.len());
            }
            if ui.input_mut(|i| plain(i, key)) {
                ui.memory_mut(|m| m.move_focus(FocusDirection::None));
                let next = std::iter::successors(lane.checked_add_signed(by), |lane| lane.checked_add_signed(by));
                let mut next = next.take_while(|to| *to < self.lanes.len());
                if let Some(ids) = next.find_map(|to| self.lanes.get(to).filter(|ids| !ids.is_empty())) {
                    let id = ids[at.min(ids.len() - 1)].clone();
                    self.go(ui, shell, id, false);
                }
            }
        }
        None
    }

    fn step(&mut self, ui: &Ui, shell: &mut Shell, by: isize, extend: bool) {
        let place = self.cursor.as_ref().and_then(|id| self.place(id));
        let first = self.lanes.iter().position(|ids| !ids.is_empty());
        let Some(ids) = place.map(|p| p.0).or(first).and_then(|lane| self.lanes.get(lane)) else { return };
        let last = ids.len() - 1;
        let to = match place {
            Some((_, at)) => at.saturating_add_signed(by).min(last),
            None if by < 0 && by != isize::MIN => last,
            None if by == isize::MAX => last,
            None => 0,
        };
        let id = ids[to].clone();
        self.go(ui, shell, id, extend);
    }

    fn go(&mut self, ui: &Ui, shell: &mut Shell, id: Id, extend: bool) {
        if extend {
            let from = self.anchor.clone().or_else(|| self.cursor.clone()).unwrap_or_else(|| id.clone());
            self.picked.clear();
            self.pick_range(&from, &id);
            self.anchor = Some(from);
        } else {
            self.picked.clear();
            self.anchor = Some(id.clone());
            if shell.peek.as_ref().is_some_and(|p| p.kind == RefKind::Task && self.place(&p.id).is_some()) {
                shell.open(&task_ref(&id));
            }
        }
        ui.memory_mut(|m| m.request_focus((self.control)(&id)));
        (self.active, self.by_key) = (true, true);
        self.reveal = Some(id.clone());
        self.came = true;
        self.cursor = Some(id);
    }

    fn act_on_keys(&mut self, ui: &Ui, shell: &mut Shell, view: &TaskView) {
        let pressed = |key: Key| ui.input_mut(|i| plain(i, key));
        if pressed(Key::Enter)
            && let Some(id) = &self.cursor
        {
            shell.open(&task_ref(id));
        }
        if pressed(Key::Space) {
            self.toggle(ui, shell);
        }
        for (key, priority) in [
            (Key::Num1, Priority::High),
            (Key::Num2, Priority::Medium),
            (Key::Num3, Priority::Low),
            (Key::Num0, Priority::None),
        ] {
            if pressed(key) {
                self.put(shell, view, &Put::Priority(priority));
            }
        }
        if pressed(Key::T) {
            let ids = self.targets();
            self.plan(shell, view, &ids, &Plan::on(shell.today));
        }
        if pressed(Key::E) {
            let ids = self.targets();
            self.plan(shell, view, &ids, &Plan { evening: true, ..Plan::on(shell.today) });
        }
        for (key, what) in Asked::KEYS {
            if pressed(key) {
                drop_letter(ui.ctx());
                self.asked = Some(Asked::new(what));
            }
        }
        if pressed(Key::Delete) || (cfg!(target_os = "macos") && pressed(Key::Backspace)) {
            self.delete(shell);
        }
    }

    // What can be done with the picked tasks, or the one under the cursor

    /// In the order they are shown.
    /// Brings the column with the cursor into view, once a key moved it there.
    /// An area that scrolls down keeps this from the one around it.
    pub fn follow(&mut self, ui: &Ui, lanes: &[usize], column: Rect) {
        let on = self.cursor.as_ref().and_then(|id| self.place(id));
        if self.came && on.is_some_and(|(lane, _)| lanes.contains(&lane)) {
            self.came = false;
            ui.scroll_to_rect_animation(column, None, ScrollAnimation::none());
        }
    }

    pub fn targets(&self) -> Vec<Id> {
        if self.picked.is_empty() {
            return self.cursor.iter().cloned().collect();
        }
        self.all().filter(|id| self.is_picked(id)).cloned().collect()
    }

    /// What the targets have in common.
    pub fn common(&self, shell: &Shell) -> Common {
        let ids = self.targets();
        let tasks: Vec<&Task> = ids.iter().filter_map(|id| shell.ws.tasks.get(id)).collect();
        fn same<T: PartialEq>(tasks: &[&Task], value: impl Fn(&Task) -> T) -> Option<T> {
            let first = value(tasks.first()?);
            tasks.iter().all(|t| value(t) == first).then_some(first)
        }
        Common {
            done: tasks.iter().all(|t| t.is_done()),
            someday: tasks.iter().all(|t| t.is_someday()),
            plan: same(&tasks, plan_of).unwrap_or_default(),
            minutes: same(&tasks, Task::minutes),
            priority: same(&tasks, |t| t.priority),
            state: same(&tasks, Task::state),
            project: same(&tasks, |t| t.project.clone()),
        }
    }

    /// Completes the targets, or opens them again when all are completed.
    pub fn toggle(&mut self, ui: &Ui, shell: &mut Shell) {
        let ids = self.targets();
        self.hold(ui, shell, &ids);
        let reopen = ids.iter().filter_map(|id| shell.ws.tasks.get(id)).all(Task::is_done);
        if reopen {
            change(shell, &ids, "Reopen", |t| t.done = None);
        } else {
            self.finish(shell, &ids);
        }
        self.picked.clear();
    }

    fn finish(&mut self, shell: &mut Shell, ids: &[Id]) {
        let now = time::now();
        match change(shell, ids, "Complete", |t| t.done = t.done.or(Some(now))) {
            0 => {}
            1 => shell.offer_undo("Task completed"),
            n => shell.offer_undo(format!("{n} tasks completed")),
        }
    }

    /// Gives the targets what `put` says.
    pub fn put(&mut self, shell: &mut Shell, view: &TaskView, put: &Put) {
        let ids = self.targets();
        self.put_all(shell, view, &ids, put);
    }

    /// Gives tasks what the group has that they were dropped on.
    pub fn put_all(&mut self, shell: &mut Shell, view: &TaskView, ids: &[Id], put: &Put) {
        let today = shell.today;
        if *put == Put::Done {
            return self.finish(shell, ids);
        }
        let high = |shell: &Shell| ids.iter().filter(|id| is_high(shell, id)).count();
        let before = high(shell);
        let count = change(shell, ids, put.label(), |t| put.apply(t, today));
        let place = match put {
            Put::Day(day) => day.map_or("no day".into(), |day| day_in_text(day, today)),
            Put::Someday => "Someday".into(),
            Put::Project(project) => {
                shell.ws.project(project.as_ref()).map_or("no project", |p| named(&p.name)).to_string()
            }
            Put::Square { soon: false, .. } => return still_soon(shell, ids, count, before != high(shell)),
            _ => return,
        };
        say_if_gone(shell, view, ids, count, &place);
    }

    pub fn plan(&mut self, shell: &mut Shell, view: &TaskView, ids: &[Id], plan: &Plan) {
        let several = ids.len() > 1;
        let count = change(shell, ids, "Plan", |task| {
            // Each of several keeps its own hour.
            let at = plan.time.or(task.at().filter(|_| several && !plan.evening));
            match plan.day {
                _ if plan.someday => task.set_someday(true),
                Some(day) if plan.evening && at.is_none() => task.plan_evening(day),
                day => task.plan(day, at),
            }
            if plan.day.is_none() && !plan.someday {
                task.set_someday(false);
            }
            if plan.minutes.is_some() {
                task.set_minutes(plan.minutes);
            }
        });
        let place = match plan.day {
            _ if plan.someday => "Someday".into(),
            Some(_) if plan.evening => "this evening".into(),
            Some(day) => day_in_text(day, shell.today),
            None => "no day".into(),
        };
        say_if_gone(shell, view, ids, count, &place);
    }

    pub fn set_minutes(&mut self, shell: &mut Shell, minutes: Option<u32>) {
        let label = minutes.map_or("Remove the length".into(), |m| format!("Set the length to {}", length_text(m)));
        change(shell, &self.targets(), &label, |t| t.set_minutes(minutes));
    }

    pub fn rename(&mut self, shell: &mut Shell, title: &str) {
        let title = title.trim();
        if let Some(id) = self.cursor.clone().filter(|_| !title.is_empty()) {
            change(shell, &[id], "Rename", |t| t.title = title.into());
        }
    }

    pub fn delete(&mut self, shell: &mut Shell) {
        let targets: Vec<Ref> = self.targets().iter().map(task_ref).collect();
        if !targets.is_empty() {
            shell.run(Cmd::Delete(targets));
        }
    }

    /// Keeps the rows that were ticked in a menu, and says where the others went.
    pub fn after_menu(&mut self, ui: &Ui, shell: &mut Shell, view: &TaskView, before: &[Task], plan: Option<Plan>) {
        let now = before.iter().filter_map(|old| Some((old, shell.ws.tasks.get(&old.id)?)));
        let changed: Vec<(&Task, &Task)> = now.filter(|(old, new)| old != new).collect();
        let Some((old, new)) = changed.first() else { return };
        if old.done != new.done {
            self.held.extend(changed.iter().map(|(old, _)| (old.id.clone(), old.done)));
            self.held_until = ui.input(|i| i.time) + STAY;
            self.turn += 1;
            self.picked.clear();
            return;
        }
        let place = match plan {
            Some(plan) => plan_text(plan, shell),
            None if old.project != new.project => {
                shell.ws.project(new.project.as_ref()).map_or("no project", |p| named(&p.name)).to_string()
            }
            None => return,
        };
        let (count, ids) = (changed.len(), before.iter().map(|t| t.id.clone()).collect::<Vec<_>>());
        say_if_gone(shell, view, &ids, count, &place);
    }
}

pub fn plan_of(task: &Task) -> Plan {
    Plan {
        day: task.start,
        time: task.at(),
        minutes: task.minutes(),
        evening: task.at().is_none() && task.start.is_some_and(|day| task.is_evening(day)),
        someday: task.is_someday(),
    }
}

/// Changes tasks in one step that can be undone. Returns how many changed.
pub fn change(shell: &mut Shell, ids: &[Id], label: &str, change: impl Fn(&mut Task)) -> usize {
    let tasks = ids.iter().filter_map(|id| shell.ws.tasks.get(id));
    let items: Vec<_> = tasks
        .filter_map(|old| {
            let mut task = old.clone();
            change(&mut task);
            (task != *old).then(|| task.wrap())
        })
        .collect();
    let count = items.len();
    let label = if count == 1 { label.to_string() } else { format!("{label} for {count} tasks") };
    if count > 0 && shell.ws.put_all(&label, items) { count } else { 0 }
}

/// Plans late tasks for today, and leaves the last day as it is.
pub fn move_to_today(shell: &mut Shell, ids: &[Id]) {
    let today = shell.today;
    match change(shell, ids, "Move to today", |t| t.plan(Some(today), t.at())) {
        0 => {}
        1 => shell.offer_undo("Task moved to today"),
        n => shell.offer_undo(format!("{n} tasks moved to today")),
    }
}

/// Tasks that leave the list after a change would seem lost otherwise.
fn say_if_gone(shell: &mut Shell, view: &TaskView, ids: &[Id], changed: usize, place: &str) {
    let mut tasks = ids.iter().filter_map(|id| shell.ws.tasks.get(id));
    if changed > 0 && tasks.any(|t| !t.is_done() && !view.holds(t, shell.today)) {
        let what = if changed == 1 { "Task".into() } else { format!("{changed} tasks") };
        shell.offer_undo(format!("{what} moved to {place}"));
    }
}

fn is_high(shell: &Shell, id: &Id) -> bool {
    shell.ws.tasks.get(id).is_some_and(|t| t.priority == Priority::High)
}

/// Says why a task did not leave the part of the matrix that is soon. It can
/// have gone to the other square of that part.
fn still_soon(shell: &mut Shell, ids: &[Id], changed: usize, moved: bool) {
    let mut due = ids.iter().filter_map(|id| shell.ws.tasks.get(id));
    let Some(task) = due.find(|t| super::group::is_due_soon(t, shell.today)) else { return };
    let Some(day) = task.due else { return };
    let square = SQUARES[if task.priority == Priority::High { 0 } else { 2 }].0;
    let what = if moved { format!("Moved to {square}") } else { "It stays here".into() };
    let name = day_in_text(day, shell.today);
    let text = match shell.today.until(day).map_or(0, |span| span.get_days()) {
        ..0 => format!("{what}: it was due on {}", day.strftime("%-d %B")),
        0 | 1 => format!("{what}: it is due {name}"),
        _ => format!("{what}: it is due on {name}"),
    };
    if changed > 0 {
        shell.offer_undo(text);
    } else {
        shell.toasts.info(text);
    }
}

/// A new open task with the same content.
pub fn copy_of(task: &Task) -> Task {
    let mut copy = Task { extra: task.extra.clone(), ..Task::new(task.title.as_str()) };
    copy.description = task.description.clone();
    (copy.priority, copy.due) = (task.priority, task.due);
    copy.set_someday(task.is_someday());
    match task.start {
        Some(day) if plan_of(task).evening => copy.plan_evening(day),
        Some(day) => copy.plan(Some(day), task.at()),
        None => {}
    }
    copy.set_minutes(task.minutes());
    copy.set_state(task.state());
    (copy.tags, copy.project, copy.links) = (task.tags.clone(), task.project.clone(), task.links.clone());
    copy.subtasks = task.subtasks.iter().map(|s| core_model::tasks::Subtask::new(s.title.as_str())).collect();
    copy
}

/// A key without Ctrl, Alt or Shift.
pub fn plain(input: &mut InputState, key: Key) -> bool {
    input.modifiers.is_none() && input.consume_key(Modifiers::NONE, key)
}
