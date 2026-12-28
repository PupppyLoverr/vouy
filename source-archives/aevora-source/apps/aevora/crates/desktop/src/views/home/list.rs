//! The groups of a day: what a row does, what the keys do, and the bar for
//! several tasks.

use super::groups::{Group, Kind};
use crate::kit::{
    Btn, IconBtn, Item, Plan, Row, context, digits, drag, drop_letter, length_menu, list_head, menu, menu_line,
    plan_menu,
};
use crate::parts::{RowLook, TaskRow, project_items, task_height};
use crate::shell::Shell;
use crate::theme::{Level, raised, theme};
use crate::views::details::act;
use core_model::tasks::{Priority, Task};
use core_model::{Id, Ref, RefKind};
use drag::Dragged;
use eframe::egui;
use egui::{
    Align, Align2, Area, Context, Key, Layout, Modifiers, Order, Popup, Rect, Role, Sense, Shape, Ui, WidgetInfo, pos2,
    vec2,
};
use jiff::civil::Date;

/// Seconds that a ticked task keeps its place.
const HOLD: f64 = 2.0;
/// How far a row goes past the text of the page.
pub const BLEED: f32 = 10.0;

/// A menu that a key opens.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    Plan,
    Length,
    Project,
    State,
}

const ASKS: [(Key, Ask); 4] =
    [(Key::D, Ask::Plan), (Key::P, Ask::Project), (Key::S, Ask::State), (Key::L, Ask::Length)];

#[derive(Default)]
pub struct List {
    pub picked: Vec<Id>,
    /// Where a range of picked tasks begins.
    anchor: Option<Id>,
    /// The tasks in the order of the last frame.
    rows: Vec<Id>,
    /// Ticked a moment ago, and until when they stay.
    pub held: Vec<Id>,
    until: f64,
    folded: Option<bool>,
    /// No task of the page has a length.
    no_length: bool,
    /// The bar for several tasks can be asked for its menus.
    bar: [Option<egui::Id>; 4],
}

fn row_id(id: &Id) -> egui::Id {
    Row::new(("task", id.as_str()), "").id()
}

/// Gives a row the keyboard. The arrow that led there goes no further.
fn bring(ctx: &Context, id: &Id) {
    crate::kit::bring(ctx, row_id(id));
    ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
}

fn peek_of(shell: &Shell) -> Option<&Id> {
    shell.peek.as_ref().filter(|peek| peek.kind == RefKind::Task).map(|peek| &peek.id)
}

impl List {
    pub fn leave(&mut self) {
        self.picked.clear();
        self.held.clear();
        self.anchor = None;
    }

    /// Call before the groups are made.
    pub fn settle(&mut self, ctx: &Context, shell: &Shell) {
        self.picked.retain(|id| shell.ws.tasks.get(id).is_some());
        if self.held.is_empty() {
            return;
        }
        let left = self.until - ctx.input(|i| i.time);
        if left <= 0.0 {
            self.held.clear();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }

    fn hold(&mut self, ctx: &Context, shell: &Shell, ids: &[Id]) {
        let open = act::tasks(shell, ids).filter(|t| !t.is_done()).map(|t| t.id.clone());
        self.held.extend(open.collect::<Vec<_>>());
        self.until = ctx.input(|i| i.time) + HOLD;
    }

    fn toggle(&mut self, ctx: &Context, shell: &mut Shell, ids: &[Id]) {
        self.hold(ctx, shell, ids);
        act::toggle(shell, ids);
    }

    /// The picked tasks when `id` is one of them, or else only this one.
    fn with(&self, id: &Id) -> Vec<Id> {
        if self.picked.contains(id) { self.picked.clone() } else { vec![id.clone()] }
    }

    fn plan(&mut self, shell: &mut Shell, ids: &[Id], plan: Plan, day: Date) {
        let count = act::plan(shell, ids, plan);
        self.say(shell, count, plan, day);
    }

    /// Says where tasks went that are not on this page any more.
    fn say(&self, shell: &mut Shell, count: usize, plan: Plan, day: Date) {
        if plan.day != Some(day) {
            let place = act::plan_text(plan, shell);
            act::say(shell, count, &format!("moved to {place}"));
        }
    }

    /// The single keys. They act on the picked tasks, or on the row that has
    /// the keyboard, or on the task that is open.
    pub fn keys(&mut self, ui: &Ui, shell: &mut Shell, day: Date) {
        let ctx = ui.ctx().clone();
        if shell.busy || ctx.text_edit_focused() || Popup::is_any_open(&ctx) || drag::current(&ctx).is_some() {
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        let on_row = self.rows.iter().find(|id| Some(row_id(id)) == focused).cloned();
        if focused.is_some() && on_row.is_none() {
            return;
        }
        let here = on_row.clone().or_else(|| peek_of(shell).filter(|id| self.rows.contains(id)).cloned());
        let key = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        for (arrow, by) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1)] {
            if key(Modifiers::SHIFT, arrow) {
                self.reach(&ctx, here.as_ref(), by);
            } else if on_row.is_none() && key(Modifiers::NONE, arrow) {
                self.step(&ctx, here.as_ref(), by);
            }
        }
        if !self.picked.is_empty() && key(Modifiers::NONE, Key::Escape) {
            self.picked.clear();
        }
        if !self.rows.is_empty() && key(Modifiers::COMMAND, Key::A) {
            self.picked = self.rows.clone();
        }
        let ids = if self.picked.is_empty() { here.clone().into_iter().collect() } else { self.picked.clone() };
        let Some(first) = ids.first() else { return };
        if key(Modifiers::NONE, Key::Space) {
            self.toggle(&ctx, shell, &ids);
        }
        if key(Modifiers::NONE, Key::T) {
            self.plan(shell, &ids, Plan { day: Some(shell.today), ..Plan::default() }, day);
        }
        if key(Modifiers::NONE, Key::E) {
            self.plan(shell, &ids, Plan { evening: true, ..Plan::on(shell.today) }, day);
        }
        let levels = [
            (Key::Num1, Priority::High),
            (Key::Num2, Priority::Medium),
            (Key::Num3, Priority::Low),
            (Key::Num0, Priority::None),
        ];
        for (number, priority) in levels {
            if key(Modifiers::NONE, number) {
                act::set_priority(shell, &ids, priority);
            }
        }
        if key(Modifiers::NONE, Key::Delete) {
            act::trash(shell, &ids);
        }
        if key(Modifiers::NONE, Key::F2) {
            act::rename(shell, first);
        }
        for (i, (letter, ask)) in ASKS.into_iter().enumerate() {
            if key(Modifiers::NONE, letter) {
                let opener = self.bar[i].filter(|_| !self.picked.is_empty()).unwrap_or(opener_of(first, ask));
                let popup = opener.with("popup");
                ctx.data_mut(|d| d.remove::<String>(popup.with("typed")));
                Popup::open_id(&ctx, popup);
                drop_letter(&ctx);
            }
        }
    }

    fn step(&self, ctx: &Context, from: Option<&Id>, by: i32) {
        let at = from.and_then(|id| self.rows.iter().position(|row| row == id));
        let last = self.rows.len() as i32 - 1;
        let to = match at {
            Some(at) => (at as i32 + by).clamp(0, last),
            None if by > 0 => 0,
            None => last,
        };
        if let Some(id) = usize::try_from(to).ok().and_then(|to| self.rows.get(to)) {
            bring(ctx, id);
        }
    }

    /// Shift with an arrow picks the next row too.
    fn reach(&mut self, ctx: &Context, from: Option<&Id>, by: i32) {
        let Some(from) = from else { return self.step(ctx, None, by) };
        let Some(at) = self.rows.iter().position(|row| row == from) else { return };
        if self.picked.is_empty() {
            self.anchor = Some(from.clone());
        }
        let to = self.rows[(at as i32 + by).clamp(0, self.rows.len() as i32 - 1) as usize].clone();
        self.range(&to);
        bring(ctx, &to);
    }

    fn range(&mut self, to: &Id) {
        let place = |id: &Id| self.rows.iter().position(|row| row == id);
        let Some(to_at) = place(to) else { return };
        let from = self.anchor.as_ref().and_then(place).unwrap_or(to_at);
        self.picked = self.rows[from.min(to_at)..=from.max(to_at)].to_vec();
    }

    fn click(&mut self, shell: &mut Shell, id: &Id, modifiers: Modifiers) {
        if modifiers.command {
            if self.picked.is_empty() {
                // The task that is open is the first of several.
                let open = peek_of(shell).filter(|open| *open != id && self.rows.contains(open)).cloned();
                self.picked.extend(open);
            }
            match self.picked.iter().position(|picked| picked == id) {
                Some(at) => drop(self.picked.remove(at)),
                None => self.picked.push(id.clone()),
            }
            self.anchor = Some(id.clone());
        } else if modifiers.shift {
            if self.anchor.is_none() {
                self.anchor = peek_of(shell).cloned();
            }
            self.range(id);
        } else {
            self.picked.clear();
            self.anchor = Some(id.clone());
            shell.open(&Ref::new(RefKind::Task, id.clone()));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, groups: &[Group], day: Date) {
        let done_folded = self.folded.unwrap_or(day >= shell.today);
        let shown = |group: &&Group| group.kind != Kind::Done || !done_folded;
        self.rows = groups.iter().filter(shown).flat_map(|g| g.tasks.iter().cloned()).collect();
        self.no_length = !act::tasks(shell, &self.rows).any(|t| t.minutes().is_some());
        let dragging = matches!(drag::current(ui.ctx()), Some(Dragged::Tasks(_)));
        let mut places: Vec<Group> = groups.to_vec();
        if dragging && day >= shell.today && !groups.iter().any(|g| matches!(g.kind, Kind::Project(_))) {
            for (kind, after) in [(Kind::Day, Kind::Late), (Kind::Evening, Kind::Day)] {
                if !places.iter().any(|g| g.kind == kind) {
                    let at = places.iter().position(|g| g.kind == after).map_or(0, |at| at + 1);
                    places.insert(at, Group { kind, tasks: Vec::new() });
                }
            }
        }
        let ctx = ui.ctx().clone();
        crate::kit::walk(&ctx, "tasks of a day", || {
            for group in &places {
                self.group(ui, shell, group, day, done_folded);
            }
        });
    }

    fn group(&mut self, ui: &mut Ui, shell: &mut Shell, group: &Group, day: Date, done_folded: bool) {
        let name = name_of(shell, &group.kind, day);
        let place = ui.scope_id().with(("group", &group.kind));
        let takes = !matches!(group.kind, Kind::Late | Kind::Open);
        let before = ui.data(|d| d.get_temp::<Rect>(place));
        if let Some(area) = before.filter(|_| takes)
            && let Some(Dragged::Tasks(_)) = drag::hovering(ui, area)
        {
            drag::paint_place(ui, area, 9);
        }
        let top = ui.cursor().min.y + 14.0;
        let count = if group.tasks.is_empty() { String::new() } else { group.tasks.len().to_string() };
        let folded = (group.kind == Kind::Done).then_some(done_folded);
        let behind = matches!(group.kind, Kind::Late | Kind::Open);
        let clicked = list_head(ui, &name, &count, folded, |ui| {
            if behind && Btn::word("Move to today").show(ui).clicked() {
                let to = Plan { day: Some(shell.today), ..Plan::default() };
                let count = act::change(shell, &group.tasks, "Move to today", |t| act::set_plan(t, to, false));
                act::say(shell, count, "moved to today");
            }
        });
        if clicked {
            self.folded = Some(!done_folded);
        }
        if folded != Some(true) {
            for (i, id) in group.tasks.iter().enumerate() {
                let picked = |at: Option<usize>| {
                    at.and_then(|at| group.tasks.get(at)).is_some_and(|id| self.picked.contains(id))
                };
                let joined = [picked(i.checked_sub(1)), picked(Some(i + 1))];
                self.row(ui, shell, id, day, joined, &group.kind);
            }
        }
        let area = Rect::from_min_max(pos2(ui.max_rect().min.x, top), pos2(ui.max_rect().max.x, ui.cursor().min.y));
        ui.data_mut(|d| d.insert_temp(place, area));
        if takes
            && matches!(drag::hovering(ui, area), Some(Dragged::Tasks(_)))
            && let Some(Dragged::Tasks(ids)) = drag::take_drop(ui, area)
        {
            self.dropped(ui.ctx(), shell, &ids, &group.kind, day);
        }
    }

    fn row(&mut self, ui: &mut Ui, shell: &mut Shell, id: &Id, day: Date, joined: [bool; 2], kind: &Kind) {
        let Some(task) = shell.ws.tasks.get(id).cloned() else { return };
        let picked = self.picked.contains(id);
        let selected = picked || self.picked.is_empty() && peek_of(shell) == Some(id);
        let is_dragged = matches!(drag::current(ui.ctx()), Some(Dragged::Tasks(ids)) if ids.contains(id));
        let look =
            RowLook { tools: true, no_length: self.no_length, drag: true, dragged: is_dragged, ..RowLook::default() };
        let shown = TaskRow {
            task: &task,
            selected,
            joined: joined.map(|next| next && picked),
            project: !matches!(kind, Kind::Project(_)),
            day: Some(day),
            height: task_height(ui, shell),
        }
        .show_as(ui, shell, look);
        let response = shown.response;
        let ids = self.with(id);
        drag::begin(ui, &response, Dragged::Tasks(ids.clone()), &task.title);
        if shown.toggled {
            self.toggle(ui.ctx(), shell, &ids);
        } else if response.clicked() {
            self.click(shell, id, ui.input(|i| i.modifiers));
        }
        if shown.start {
            shell.run(shell.timer_button(id).2);
        }
        let twelve = shell.config.twelve_hour;
        if let Some(plan) = shown.plan
            && let Some(to) = plan_menu(&plan, act::common_plan(shell, &ids), shell.dates(true), twelve)
        {
            self.plan(shell, &ids, to, day);
        }
        let mut to = None;
        if let Some(more) = shown.more {
            to = menu(&more, 210.0, |ui| self.items(ui, shell, &ids)).flatten();
        }
        to = context(&response, 210.0, |ui| self.items(ui, shell, &ids)).flatten().or(to);
        if let Some(to) = to {
            self.say(shell, ids.len(), to, day);
        }
        for (_, ask) in ASKS {
            let opener = opener_of(id, ask);
            if Popup::is_id_open(ui.ctx(), opener.with("popup")) {
                let under =
                    Rect::from_min_max(pos2(response.rect.min.x + 36.0, response.rect.min.y), response.rect.max);
                let opener = ui.interact(under, opener, Sense::hover());
                self.ask(shell, &opener, ask, std::slice::from_ref(id), day);
            }
        }
    }

    /// All that a menu about tasks has. Ticking there holds the rows too.
    fn items(&mut self, ui: &mut Ui, shell: &mut Shell, ids: &[Id]) -> Option<Plan> {
        let open: Vec<Id> = act::tasks(shell, ids).filter(|t| !t.is_done()).map(|t| t.id.clone()).collect();
        let to = act::menu_items(ui, shell, ids);
        if act::tasks(shell, &open).any(Task::is_done) {
            self.held.extend(open);
            self.until = ui.input(|i| i.time) + HOLD;
        }
        to
    }

    fn ask(&mut self, shell: &mut Shell, opener: &egui::Response, ask: Ask, ids: &[Id], day: Date) {
        match ask {
            Ask::Plan => {
                let now = act::common_plan(shell, ids);
                if let Some(to) = plan_menu(opener, now, shell.dates(true), shell.config.twelve_hour) {
                    self.plan(shell, ids, to, day);
                }
            }
            Ask::Length => {
                let now = act::same(act::tasks(shell, ids).map(Task::minutes)).flatten();
                if let Some(minutes) = length_menu(opener, now) {
                    act::set_length(shell, ids, minutes);
                }
            }
            Ask::Project => {
                let now = act::same(act::tasks(shell, ids).map(|t| t.project.clone()));
                let now = now.as_ref().map(Option::as_ref);
                if let Some(project) = menu(opener, 210.0, |ui| project_items(ui, shell, now)).flatten() {
                    act::set_project(shell, ids, project);
                }
            }
            Ask::State => {
                let now = act::same(act::tasks(shell, ids).map(act::state_of));
                if let Some(state) = menu(opener, 170.0, |ui| act::state_items(ui, now)).flatten() {
                    if state.is_none() {
                        self.hold(&opener.ctx, shell, ids);
                    }
                    act::set_state(shell, ids, state);
                }
            }
        }
    }

    fn dropped(&mut self, ctx: &Context, shell: &mut Shell, ids: &[Id], kind: &Kind, day: Date) {
        match kind {
            Kind::Day => {
                act::change(shell, ids, "Plan", |t| {
                    let at = t.at().filter(|_| t.start == Some(day) && !t.is_evening(day));
                    t.evening.clear();
                    t.plan(Some(day), at);
                });
            }
            Kind::Evening => {
                act::change(shell, ids, "Plan", |t| {
                    if !t.is_evening(day) {
                        t.plan_evening(day);
                    }
                });
            }
            Kind::Due => {
                act::change(shell, ids, "Set the last day", |t| {
                    t.plan(None, None);
                    t.due = Some(day);
                });
            }
            Kind::Project(project) => act::set_project(shell, ids, project.clone()),
            Kind::Done if act::tasks(shell, ids).any(|t| !t.is_done()) => self.toggle(ctx, shell, ids),
            Kind::Done | Kind::Late | Kind::Open => {}
        }
    }

    /// The bar over the foot of the page while several tasks are picked.
    pub fn picked_bar(&mut self, ui: &Ui, shell: &mut Shell, page: Rect, day: Date) {
        if self.picked.is_empty() {
            self.bar = [None; 4];
            return;
        }
        let ids = self.picked.clone();
        let small = page.width() < 560.0;
        // What the program has to say stands over the bar.
        shell.toasts.lift = 72.0;
        let area = Area::new(egui::Id::unique("picked tasks")).order(Order::Middle).pivot(Align2::CENTER_BOTTOM);
        area.fixed_pos(pos2(page.center().x.round(), page.max.y - 16.0)).constrain(false).show(ui.ctx(), |ui| {
            let ground = ui.painter().add(Shape::Noop);
            let shown = ui.allocate_ui_with_layout(vec2(0.0, 44.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_height(44.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(16.0);
                let words: String = if ids.len() == 1 { "1 task".into() } else { format!("{} tasks", ids.len()) };
                let galley = digits(words.as_str(), 13.0, crate::fonts::MEDIUM).line(20.0).galley(ui, 120.0);
                let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
                response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &words));
                ui.painter().galley(rect.min, galley, theme().text);
                ui.add_space(8.0);
                let tool = |ui: &mut Ui, icon, label| match small {
                    true => IconBtn::new(icon, label).show(ui),
                    false => Btn::plain(label).icon(icon).show(ui),
                };
                let names = [("calendar", "Plan"), ("projects", "Project"), ("board", "State"), ("timer", "Length")];
                for (i, (icon, label)) in names.into_iter().enumerate() {
                    let opener = tool(ui, icon, label);
                    self.bar[i] = Some(opener.id);
                    self.ask(shell, &opener, ASKS[i].1, &ids, day);
                }
                let done = act::tasks(shell, &ids).all(Task::is_done);
                let (icon, label) = if done { ("restore", "Reopen") } else { ("check", "Done") };
                if tool(ui, icon, label).clicked() {
                    self.toggle(ui.ctx(), shell, &ids);
                    self.picked.clear();
                }
                let more = IconBtn::new("more", "More").show(ui);
                menu(&more, 200.0, |ui| {
                    if Item::new("Select all").keys("Ctrl A").show(ui) {
                        self.picked = self.rows.clone();
                    }
                    menu_line(ui);
                    act::last_items(ui, shell, &ids);
                });
                if IconBtn::new("close", "Clear the selection").show(ui).clicked() {
                    self.picked.clear();
                }
                ui.add_space(8.0);
            });
            ui.painter().set(ground, raised(shown.response.rect, 12, theme().menu, Level::Two));
        });
    }
}

fn opener_of(id: &Id, ask: Ask) -> egui::Id {
    row_id(id).with(ask as u8)
}

fn name_of(shell: &Shell, kind: &Kind, day: Date) -> String {
    let today = day == shell.today;
    match kind {
        Kind::Late => "Late".into(),
        Kind::Day if today => "Today".into(),
        Kind::Day => "Planned".into(),
        Kind::Evening if today => "This evening".into(),
        Kind::Evening => "Evening".into(),
        Kind::Due => "Due".into(),
        Kind::Open => "Left open".into(),
        Kind::Done if today => "Done today".into(),
        Kind::Done => "Done".into(),
        Kind::Project(id) => match shell.ws.project(id.as_ref()) {
            Some(project) => crate::parts::named(&project.name).into(),
            None => "No project".into(),
        },
    }
}
