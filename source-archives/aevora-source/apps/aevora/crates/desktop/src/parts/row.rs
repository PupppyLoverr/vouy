use super::{flag, named, project_share};
use crate::icons;
use crate::kit::{
    Btn, IconBtn, Row, Txt, checkbox, clock_text, digits, length_text, progress_ring, right, row_fill, short_day,
};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::config::RowHeight;
use core_model::tasks::{Priority, Task};
use eframe::egui;
use egui::{Color32, CornerRadius, Popup, Rect, Response, Ui, UiBuilder, Vec2, pos2, vec2};
use jiff::civil::Date;

/// The height of a task in a list, when the setting is left as it is.
pub const TASK: f32 = 34.0;
/// Where the words of a task begin in its row, for what stands under them.
pub const TASK_TEXT: f32 = 37.0;
/// The height of a task in a narrow window, where it has two lines.
pub const TASK_NARROW: f32 = 44.0;

const GAP: f32 = 10.0;
const PROJECT: f32 = 102.0;
const LENGTH: f32 = 50.0;

/// The height of a task in a list, by the setting and the width of the window.
pub fn task_height(ui: &Ui, shell: &Shell) -> f32 {
    if ui.ctx().content_rect().width() < 560.0 {
        return TASK_NARROW;
    }
    match shell.config.row_height {
        RowHeight::Compact => 30.0,
        RowHeight::Normal => TASK,
        RowHeight::Roomy => 40.0,
    }
}

/// How a task looks in a list. What a click does is up to the list. From
/// `TASK_NARROW` on the row has two lines.
pub struct TaskRow<'a> {
    pub task: &'a Task,
    pub selected: bool,
    /// The rows above and below are selected too.
    pub joined: [bool; 2],
    /// Says which project the task is in.
    pub project: bool,
    /// The date that is over the row already.
    pub day: Option<Date>,
    pub height: f32,
}

/// What a list can add to its rows.
#[derive(Clone, Copy, Default)]
pub struct RowLook {
    /// "Plan", "Start the timer" and "More" under the pointer.
    pub tools: bool,
    /// The column of the day has room for "Today, 11:30".
    pub wide_day: bool,
    /// "Pick a day" where a task has none. For `wide_day`.
    pub pick_day: bool,
    /// No task of the list has a length, so the day stands at the end.
    pub no_length: bool,
    /// Can be dragged, with `kit::drag::begin` on the response.
    pub drag: bool,
    /// Is being dragged now.
    pub dragged: bool,
}

pub struct TaskRowShown {
    pub response: Response,
    pub toggled: bool,
    /// "Plan" or "Pick a day", to hang `kit::plan_menu` on.
    pub plan: Option<Response>,
    /// "Start the timer" was pressed.
    pub start: bool,
    /// "More", to hang a menu on.
    pub more: Option<Response>,
}

/// When a task is, in the words of a narrow column, and whether that is late.
/// `over` is the day that stands over the row already: then it is the hour.
pub fn task_when(task: &Task, today: Date, over: Option<Date>, twelve: bool, wide: bool) -> (String, bool) {
    let late = task.is_late(today);
    let day = if late { task.due.or(task.day()) } else { task.day() };
    let hour = task.at().map(|at| clock_text(at, twelve));
    let Some(day) = day else { return (String::new(), false) };
    let text = match hour {
        Some(hour) if !late && (over == Some(day)) => hour,
        None if !late && over == Some(day) => String::new(),
        Some(hour) if wide => format!("{}, {hour}", short_day(day, today)),
        _ => short_day(day, today),
    };
    (text, late)
}

/// Everything a row says besides the title, for a screen reader.
pub fn task_facts(shell: &Shell, task: &Task) -> String {
    let mut out = Vec::new();
    if let Some(project) = shell.ws.project(task.project.as_ref()) {
        out.push(named(&project.name).to_string());
    }
    if let Some(day) = task.day() {
        let day = super::day_in_text(day, shell.today);
        let late = if task.is_late(shell.today) { ", late" } else { "" };
        out.push(match task.at() {
            Some(at) => format!("{day} at {}{late}", clock_text(at, shell.config.twelve_hour)),
            None => format!("{day}{late}"),
        });
    }
    if task.is_someday() {
        out.push("someday".into());
    }
    if let Some(minutes) = task.minutes() {
        out.push(format!("{minutes} minutes"));
    }
    if task.priority != Priority::None {
        out.push(format!("{} priority", task.priority.label().to_lowercase()));
    }
    if !task.subtasks.is_empty() {
        let done = task.subtasks.iter().filter(|s| s.done).count();
        out.push(format!("{done} of {} steps", task.subtasks.len()));
    }
    out.push(if task.is_done() { "done" } else { "not done" }.into());
    out.join(", ")
}

/// The dot of a project and its name, in the room of `rect`. Returns the width.
pub fn project_name(ui: &Ui, rect: Rect, name: &str, color: Color32) -> f32 {
    let dot = Rect::from_center_size(pos2(rect.min.x + 4.0, rect.center().y), Vec2::splat(8.0));
    ui.painter().rect_filled(dot, CornerRadius::same(3), color);
    14.0 + Txt::detail(name).muted().paint_in(ui, rect.with_min_x(rect.min.x + 14.0))
}

/// The ring of a project with what is done of it.
pub fn project_ring(ui: &Ui, shell: &Shell, project: &core_model::Id, center: egui::Pos2, size: f32) {
    let Some(found) = shell.ws.project(Some(project)) else { return };
    let color = theme().tint(found.color).solid;
    if found.is_later() {
        return crate::kit::dotted_ring(ui.painter(), center, size, color);
    }
    progress_ring(ui.painter(), center, size, color, project_share(shell, project).unwrap_or(0.0));
}

/// The day at the right end of `rect`, with a red dot when it is late. Returns
/// where it begins.
pub fn paint_when(ui: &Ui, rect: Rect, text: &str, late: bool, strong: bool) -> f32 {
    if text.is_empty() {
        return rect.max.x;
    }
    let t = theme();
    let (ink, cut) = match () {
        _ if late => (t.danger, crate::fonts::MEDIUM),
        _ if strong => (t.text, crate::fonts::MEDIUM),
        _ => (t.muted, crate::fonts::REGULAR),
    };
    let galley = digits(text, 12.0, cut).line(16.0).color(ink).galley(ui, rect.width().max(20.0));
    let x = rect.max.x - galley.size().x;
    ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
    if !late {
        return x;
    }
    let red = t.tint(core_model::projects::Tint::Red).solid;
    ui.painter().circle_filled(pos2(x - 8.0, rect.center().y), 3.0, red);
    x - 11.0
}

/// The ring and "2/5" of the steps from `x` on. Returns where it ends.
pub fn paint_steps(ui: &Ui, x: f32, y: f32, task: &Task) -> f32 {
    let (done, all) = (task.subtasks.iter().filter(|s| s.done).count(), task.subtasks.len());
    if all == 0 {
        return x;
    }
    let t = theme();
    progress_ring(ui.painter(), pos2(x + 6.0, y), 12.0, t.faint, done as f32 / all as f32);
    let galley = digits(format!("{done}/{all}"), 12.0, crate::fonts::REGULAR).line(16.0).faint().galley(ui, 60.0);
    let end = x + 17.0 + galley.size().x;
    ui.painter().galley(pos2(x + 17.0, y - galley.size().y / 2.0), galley, t.faint);
    end
}

fn title(task: &Task) -> Txt {
    let title = Txt::new(named(&task.title));
    match (task.is_done(), task.title.trim().is_empty()) {
        (true, _) => title.faint().strike(true),
        (_, true) => title.faint(),
        _ => title,
    }
}

impl TaskRow<'_> {
    pub fn show_as(self, ui: &mut Ui, shell: &Shell, look: RowLook) -> TaskRowShown {
        let task = self.task;
        let name = named(&task.title);
        let row = Row::new(("task", task.id.as_str()), name);
        let row = row.height(self.height).selected(self.selected).joined(self.joined);
        let row = if look.drag { row.drag() } else { row };
        let id = row.id();
        let mut shown = (false, Pressed::default());
        let response = row.show(ui, |ui, over| {
            if look.dragged {
                ui.multiply_opacity(crate::kit::drag::LEFT);
            }
            // The box begins where the row does, and takes the pointer a bit further.
            ui.add_space(-2.0);
            shown.0 = checkbox(ui, task.is_done(), &format!("Done: {name}"), theme().muted).clicked();
            let rect = ui.max_rect().with_min_x(ui.max_rect().min.x + TASK_TEXT - GAP);
            shown.1 = if self.height >= TASK_NARROW {
                self.two_lines(ui, shell, rect, look.wide_day);
                Pressed::default()
            } else {
                self.one_line(ui, shell, rect, look, id, over)
            };
        });
        let facts = task_facts(shell, task);
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(facts));
        let (toggled, Pressed { plan, start, more }) = shown;
        TaskRowShown { response, toggled, plan, start, more }
    }

    fn one_line(&self, ui: &mut Ui, shell: &Shell, rect: Rect, look: RowLook, id: egui::Id, over: bool) -> Pressed {
        let t = theme();
        let (task, y, twelve) = (self.task, rect.center().y, shell.config.twelve_hour);
        let mut pressed = Pressed::default();
        let place = |min: f32, max: f32| Rect::from_x_y_ranges(min..=max, rect.y_range());
        // In a narrow list the columns at the right leave one after the other.
        let room = rect.width();
        let mut end = rect.max.x;
        if room > 380.0 && !(look.no_length && task.minutes().is_none()) {
            if let Some(minutes) = task.minutes() {
                let text = digits(length_text(minutes), 12.0, crate::fonts::REGULAR).line(16.0).faint();
                let galley = text.galley(ui, LENGTH + 8.0);
                ui.painter().galley(pos2(end - galley.size().x, y - galley.size().y / 2.0), galley, t.faint);
            }
            end -= LENGTH + GAP;
        }
        let day = match () {
            _ if look.wide_day => 92.0,
            _ if twelve => 64.0,
            _ => 48.0,
        };
        let (when, is_late) = task_when(task, shell.today, self.day, twelve, look.wide_day);
        let column = place(end - day, end);
        if when.is_empty() && look.wide_day && look.pick_day && !task.is_done() && !task.is_someday() {
            let mut child = ui.new_child(UiBuilder::new().id_salt("day").max_rect(column.expand2(vec2(4.0, 0.0))));
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            child.with_layout(layout, |ui| {
                let name = format!("Pick a day for {}", named(&task.title));
                pressed.plan = Some(Btn::secondary("Pick a day").small().name(&name).show(ui));
            });
        } else {
            paint_when(ui, column, &when, is_late, true);
        }
        end -= day + GAP;
        let project = shell.ws.project(task.project.as_ref()).filter(|_| self.project);
        if self.project && room > 440.0 {
            if let Some(project) = project {
                let color = t.tint(project.color).solid;
                project_name(ui, place(end - PROJECT, end), named(&project.name), color);
            }
            end -= PROJECT + GAP;
        } else if let Some(project) = project {
            let dot = Rect::from_center_size(pos2(end - 4.0, y), Vec2::splat(8.0));
            ui.painter().rect_filled(dot, CornerRadius::same(3), t.tint(project.color).solid);
            end -= 8.0 + GAP;
        }
        if task.priority != Priority::None {
            flag(ui.painter(), pos2(end - 7.0, y), task.priority, 14.0);
            end -= 14.0 + GAP;
        }

        let signs = [(!task.description.trim().is_empty(), "text-left"), (task.origin.is_some(), "canvas")];
        let signs: Vec<&str> = signs.into_iter().filter(|(on, _)| *on).map(|(_, icon)| icon).collect();
        let steps = if task.subtasks.is_empty() { 0.0 } else { 50.0 };
        let most = (end - rect.min.x - steps - 20.0 * signs.len() as f32).max(40.0);
        let mut x = rect.min.x + title(task).paint_in(ui, place(rect.min.x, rect.min.x + most)) + GAP;
        if steps > 0.0 {
            x = paint_steps(ui, x, y, task) + 8.0;
        }
        for icon in signs {
            icons::paint(ui.painter(), icon, pos2(x + 7.0, y), 14.0, t.faint, false);
            x += 20.0;
        }
        if look.tools {
            self.tools(ui, shell, rect, id, [over, look.no_length], &mut pressed);
        }
        pressed
    }

    /// The tools under the pointer, over the columns at the right end.
    fn tools(
        &self,
        ui: &mut Ui,
        shell: &Shell,
        rect: Rect,
        id: egui::Id,
        [over, short]: [bool; 2],
        pressed: &mut Pressed,
    ) {
        // They stay while a menu of theirs is open.
        let kept = id.with("tools");
        let open = |id: Option<egui::Id>| id.is_some_and(|id| Popup::is_id_open(ui.ctx(), id.with("popup")));
        let [plan, more] = ui.data(|d| d.get_temp::<[Option<egui::Id>; 2]>(kept)).unwrap_or_default();
        if !over && !open(plan) && !open(more) {
            return;
        }
        let t = theme();
        let width = if short { 88.0 } else { 112.0 };
        let ground = Rect::from_min_max(pos2(rect.max.x - width, rect.min.y + 1.0), rect.max - vec2(-6.0, 1.0));
        let row = ui.ctx().read_response(id);
        let fill = if self.selected { t.picked } else { row.map_or(t.hover, |row| row_fill(ui, &row)) };
        for color in [t.canvas, fill] {
            ui.painter().rect_filled(ground, CornerRadius::same(6), color);
        }
        let name = named(&self.task.title);
        let mut child = ui.new_child(UiBuilder::new().id_salt("tools").max_rect(ground.with_max_x(rect.max.x + 4.0)));
        child.set_min_height(ground.height());
        right(&mut child, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let tool = |icon, label| IconBtn::new(icon, label).small();
            let more = tool("more", "More").show(ui);
            let (icon, label, _) = shell.timer_button(&self.task.id);
            pressed.start = !self.task.is_done() && tool(icon, label).show(ui).clicked();
            let plan = tool("calendar", "Plan").show(ui);
            for (response, what) in [(&more, "More about"), (&plan, "Plan")] {
                ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(format!("{what} {name}")));
            }
            ui.data_mut(|d| d.insert_temp(kept, [Some(plan.id), Some(more.id)]));
            (pressed.plan, pressed.more) = (Some(plan), Some(more));
        });
    }

    fn two_lines(&self, ui: &Ui, shell: &Shell, rect: Rect, wide: bool) {
        let t = theme();
        let task = self.task;
        let (when, late) = task_when(task, shell.today, self.day, shell.config.twelve_hour, wide);
        let day = if wide { 92.0 } else { 70.0 };
        let end = paint_when(ui, rect.with_min_x(rect.max.x - day), &when, late, true) - GAP;
        let line = |from: f32, to: f32| Rect::from_min_max(pos2(rect.min.x, from), pos2(end, to));
        let project = shell.ws.project(task.project.as_ref()).filter(|_| self.project);
        let has_facts = project.is_some() || task.minutes().is_some() || task.priority != Priority::None;
        if !has_facts && task.subtasks.is_empty() {
            title(task).paint_in(ui, line(rect.min.y, rect.max.y));
            return;
        }
        let under = line(rect.center().y + 1.0, rect.max.y - 4.0);
        title(task).paint_in(ui, line(rect.min.y + 4.0, rect.center().y + 2.0));
        let (mut x, y) = (rect.min.x, under.center().y);
        if let Some(project) = project {
            let room = under.with_max_x((x + 150.0).min(end));
            x += project_name(ui, room, named(&project.name), t.tint(project.color).solid) + 8.0;
        }
        if let Some(minutes) = task.minutes() {
            let text = digits(length_text(minutes), 12.0, crate::fonts::REGULAR).line(16.0).muted();
            x += text.paint_in(ui, under.with_min_x(x)) + 8.0;
        }
        x = paint_steps(ui, x, y, task) + if task.subtasks.is_empty() { 0.0 } else { 8.0 };
        if task.priority != Priority::None && x + 12.0 < end {
            flag(ui.painter(), pos2(x + 6.0, y), task.priority, 12.0);
        }
    }
}

/// What was pressed in a row.
#[derive(Default)]
struct Pressed {
    plan: Option<Response>,
    start: bool,
    more: Option<Response>,
}

/// A task on a board.
pub struct BoardCard<'a> {
    pub task: &'a Task,
    pub selected: bool,
    /// Says which project the task is in.
    pub project: bool,
    /// Is being dragged now.
    pub dragged: bool,
}

pub struct BoardCardShown {
    pub response: Response,
    pub toggled: bool,
}

impl BoardCard<'_> {
    /// Where the words begin.
    const TEXT: f32 = 38.0;

    fn has_facts(&self, shell: &Shell) -> bool {
        let task = self.task;
        task.priority != Priority::None
            || !task.subtasks.is_empty()
            || !task_when(task, shell.today, None, false, false).0.is_empty()
            || self.project && shell.ws.project(task.project.as_ref()).is_some()
    }

    fn title(&self) -> Txt {
        title(self.task).lines(2)
    }

    /// The height in a column of this width.
    pub fn height(&self, ui: &Ui, shell: &Shell, width: f32) -> f32 {
        let title = self.title().galley(ui, width - Self::TEXT - 11.0).size().y;
        title + 20.0 + if self.has_facts(shell) { 24.0 } else { 0.0 }
    }

    /// Takes the width there is. The response can be dragged.
    pub fn show(self, ui: &mut Ui, shell: &Shell) -> BoardCardShown {
        let t = theme();
        let (task, width) = (self.task, ui.available_width());
        let name = named(&task.title);
        let (_, rect) = ui.allocate_space(vec2(width, self.height(ui, shell, width)));
        let id = egui::Id::unique(("card", task.id.as_str()));
        let response = ui.interact(rect, id, egui::Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, self.selected, name));
        let facts = task_facts(shell, task);
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(facts));
        if !ui.is_rect_visible(rect) && !response.has_focus() {
            return BoardCardShown { response, toggled: false };
        }
        let mut ui = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        if self.dragged {
            ui.multiply_opacity(crate::kit::drag::LEFT);
        }
        let warm = crate::kit::warmth(ui.ctx(), id, response.hovered());
        let over = crate::theme::mix(t.lane_card, t.chosen, warm);
        let fill = if self.selected { t.chosen } else { over };
        let edge = egui::Stroke::new(1.0, if self.selected { t.box_line } else { t.lane_edge });
        ui.painter().rect(rect, CornerRadius::same(8), fill, edge, egui::StrokeKind::Inside);
        crate::kit::focus_ring(&ui, &response, rect.shrink(1.0), 7);
        let mark = Rect::from_min_size(rect.min + vec2(10.0, 8.5), Vec2::splat(21.0));
        let mut child = ui.new_child(UiBuilder::new().id_salt("box").max_rect(mark));
        let toggled = checkbox(&mut child, task.is_done(), &format!("Done: {name}"), t.muted).clicked();
        let words = Rect::from_min_max(rect.min + vec2(Self::TEXT, 9.0), rect.max - vec2(11.0, 10.0));
        let galley = self.title().galley(&ui, words.width());
        let under = words.min.y + galley.size().y + 7.0;
        ui.painter().galley(words.min, galley, t.text);
        if self.has_facts(shell) {
            self.facts(&ui, shell, Rect::from_min_max(pos2(words.min.x, under), pos2(words.max.x, under + 17.0)));
        }
        BoardCardShown { response, toggled }
    }

    fn facts(&self, ui: &Ui, shell: &Shell, line: Rect) {
        let (task, y) = (self.task, line.center().y);
        let (when, late) = task_when(task, shell.today, None, shell.config.twelve_hour, false);
        let mut end = paint_when(ui, line, &when, late, false);
        end -= if when.is_empty() { 0.0 } else { 8.0 };
        if task.priority != Priority::None {
            flag(ui.painter(), pos2(end - 7.0, y), task.priority, 14.0);
            end -= 22.0;
        }
        if !task.subtasks.is_empty() {
            paint_steps(ui, end - 38.0, y, task);
            end -= 46.0;
        }
        if let Some(project) = shell.ws.project(task.project.as_ref()).filter(|_| self.project) {
            project_name(ui, line.with_max_x(end), named(&project.name), theme().tint(project.color).solid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::time;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use jiff::civil::{date, time as at};

    type Seen = std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>;

    /// One task as `draw` shows it, with what it says was done to it.
    fn one(
        name: &str,
        mut draw: impl FnMut(&mut Ui, &Shell, &Task) -> Vec<&'static str> + 'static,
    ) -> (Harness<'static>, Seen) {
        let mut app = crate::testing::app_with(name, [900.0, 600.0], Default::default(), |ws| {
            ws.put("Add", Task { priority: Priority::High, ..Task::new("Proofs") });
        });
        app.run_steps(2);
        let seen = Seen::default();
        let told = seen.clone();
        let mut harness = Harness::builder().with_size([700.0, 300.0]).build_ui(move |ui| {
            crate::fonts::install(ui.ctx());
            crate::theme::apply(ui.ctx(), crate::theme::Theme::light(), true);
            let shell = &app.state().shell;
            told.borrow_mut().extend(draw(ui, shell, &shell.ws.tasks.items()[0]));
        });
        harness.run_steps(3);
        (harness, seen)
    }

    fn clicked(on: bool, what: &'static str) -> Option<&'static str> {
        on.then_some(what)
    }

    #[test]
    fn a_row_shows_its_tools_under_the_pointer() {
        let (mut harness, seen) = one("row-tools", |ui, shell, task| {
            let row = TaskRow { task, selected: false, joined: [false; 2], project: true, day: None, height: TASK };
            let shown = row.show_as(ui, shell, RowLook { tools: true, ..RowLook::default() });
            let plan = shown.plan.is_some_and(|r| r.clicked());
            let opened = clicked(shown.response.clicked(), "open");
            [opened, clicked(shown.start, "start"), clicked(plan, "plan"), clicked(shown.toggled, "done")]
                .into_iter()
                .flatten()
                .collect()
        });
        assert!(harness.query_by_label("Start the timer").is_none());
        let row = harness.get_by_label("Proofs").rect();
        harness.hover_at(row.center());
        harness.run_steps(3);
        for tool in ["Start the timer", "Plan", "Done: Proofs"] {
            harness.get_by_label(tool).click();
            harness.run_steps(3);
        }
        harness.get_by_label("Proofs").click();
        harness.run_steps(3);
        assert_eq!(*seen.borrow(), ["start", "plan", "done", "open"], "a tool does not open the row");
    }

    #[test]
    fn a_card_is_ticked_without_opening_it() {
        let (mut harness, seen) = one("board-card", |ui, shell, task| {
            let shown = BoardCard { task, selected: false, project: true, dragged: false }.show(ui, shell);
            let opened = clicked(shown.response.clicked(), "open");
            [opened, clicked(shown.toggled, "done")].into_iter().flatten().collect()
        });
        harness.get_by_label("Done: Proofs").click();
        harness.run_steps(3);
        harness.get_by_label("Proofs").click();
        harness.run_steps(3);
        assert_eq!(*seen.borrow(), ["done", "open"]);
    }

    #[test]
    fn the_day_ends_at_the_edge_without_lengths() {
        let end = |no_length| {
            let (harness, _) = one("row-edge", move |ui, shell, task| {
                let row = TaskRow { task, selected: false, joined: [false; 2], project: true, day: None, height: TASK };
                let look = RowLook { wide_day: true, pick_day: true, no_length, ..RowLook::default() };
                row.show_as(ui, shell, look);
                Vec::new()
            });
            let row = harness.get_by_label("Proofs").rect().max.x;
            row - harness.get_by_label("Pick a day for Proofs").rect().max.x
        };
        assert_eq!(end(false) - end(true), LENGTH + GAP);
    }

    #[test]
    fn the_day_of_a_row_is_short() {
        let today = date(2026, 11, 18);
        let mut task = Task::new("Proofs");
        let when = |task: &Task, over, wide| task_when(task, today, over, false, wide);
        assert_eq!(when(&task, None, false), (String::new(), false));
        task.plan(Some(today), Some(at(11, 30, 0, 0)));
        assert_eq!(when(&task, None, false).0, "Today");
        assert_eq!(when(&task, None, true).0, "Today, 11:30");
        assert_eq!(when(&task, Some(today), false).0, "11:30");
        task.plan(Some(time::add_days(today, 6)), None);
        assert_eq!(when(&task, None, false).0, "Tue");
        assert_eq!(when(&task, Some(time::add_days(today, 6)), false).0, "");
        task.plan(None, None);
        task.due = Some(time::add_days(today, -2));
        assert_eq!(when(&task, Some(today), false), ("Mon".into(), true));
    }
}
