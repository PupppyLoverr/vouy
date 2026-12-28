use super::act::asked_menu;
use super::group::{Ask, Head, Line, Sort, lines};
use super::picks::{Picks, STAY, Touched, Wants, move_to_today, row_id};
use super::setup::Filter;
use crate::icons;
use crate::kit::drag::{self, Dragged};
use crate::kit::{Btn, Txt, focus_ring, right};
use crate::parts::{RowLook, TASK, TaskRow, event_row_on, task_height};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::Id;
use core_model::calendar::Occurrence;
use core_model::tasks::TaskView;
use eframe::egui;
use egui::{CornerRadius, Rect, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use jiff::Timestamp;
use jiff::civil::Date;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const HEAD: f32 = 46.0;
const FIRST_HEAD: f32 = 32.0;
const SMALL_HEAD: f32 = 42.0;
const EVENT: f32 = 30.0;
/// How far a row goes past its words at both sides.
pub const BLEED: f32 = 10.0;
/// Seconds in which the place of a task that left closes.
const CLOSE: f32 = 0.18;
const MOVE_LATE: &str = "Move all late tasks to today";
const MOVE_CARRIED: &str = "Move all carried over tasks to today";

/// A list of tasks that can be walked, picked from and changed with the
/// keyboard and the pointer. Only the rows in view are drawn.
#[derive(Default)]
pub struct TaskList {
    made_for: Option<(u64, Ask)>,
    lines: Vec<Line>,
    /// Where each line starts, and then where the last one ends.
    tops: Vec<f32>,
    /// How high a task is.
    row: f32,
    /// No task in it has a length.
    no_length: bool,
    /// Room over some lines, left by tasks that are gone, since when.
    gaps: Vec<(usize, f32)>,
    closing: Option<f64>,
    /// Shows the completed tasks at the end.
    pub finished: bool,
    /// What narrows it down.
    pub filter: Filter,
    /// The events of the days in "Upcoming".
    pub events: Arc<Vec<Occurrence>>,
    /// In a part of a page: small heads, and none for days.
    plain: bool,
    /// When these tasks were done as far as the list shows it.
    held: HashMap<Id, Option<Timestamp>>,
    held_until: f64,
    under_pointer: bool,
    area: Option<Rect>,
    pub picks: Picks,
    drawn: u64,
}

impl TaskList {
    /// Forgets what was picked, for a list of something else.
    pub fn reset(&mut self) {
        let (filter, events) = (std::mem::take(&mut self.filter), std::mem::take(&mut self.events));
        *self = Self { plain: self.plain, finished: self.finished, filter, events, ..Self::default() };
    }

    /// Whether there is nothing but the fold of what was done today.
    pub fn is_empty(&self) -> bool {
        match self.lines.first() {
            Some(Line::Head(head)) => head.fold.is_some() && self.view() == Some(&TaskView::Today),
            first => first.is_none(),
        }
    }

    /// Scrolls to a task when the list is drawn next.
    pub fn reveal(&mut self, id: Id) {
        self.picks.reveal = Some(id);
    }

    /// What the list shows now.
    pub fn view(&self) -> Option<&TaskView> {
        self.made_for.as_ref().map(|(_, ask)| &ask.view)
    }

    /// Draws the list. Returns true when the person asked for the add field.
    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, view: &TaskView, sort: Sort) -> bool {
        self.refresh(ui, shell, view, sort);
        let Wants { field, .. } = self.picks.keys(ui, shell, view);
        self.refresh(ui, shell, view, sort);
        let height = self.tops.last().copied().unwrap_or(0.0);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let clip = ui.clip_rect();
        let first = self.tops.partition_point(|y| area.min.y + y <= clip.min.y).saturating_sub(1);
        let after = self.tops.partition_point(|y| area.min.y + y < clip.max.y).min(self.lines.len());
        self.places(ui, shell, view, area);
        let cursor = self.picks.cursor.as_ref().and_then(|id| self.index_of(id));
        if let Some(i) = cursor.filter(|i| self.picks.active && !(first..after).contains(i)) {
            self.line(ui, shell, view, area, i);
        }
        for i in first..after {
            self.line(ui, shell, view, area, i);
        }
        if let Some(i) = self.picks.reveal.take().and_then(|id| self.index_of(&id)) {
            let head = if i > 0 && self.lines.get(i - 1).is_some_and(|l| l.task().is_none()) { HEAD } else { 6.0 };
            let rect = self.rect_of(area, i);
            ui.scroll_to_rect(Rect::from_min_max(rect.min - vec2(0.0, head), rect.max + vec2(0.0, 72.0)), None);
        }
        asked_menu(ui, shell, &mut self.picks, view);
        self.under_pointer = ui.rect_contains_pointer(area);
        self.area = Some(area);
        field
    }

    /// Takes tasks that are let go over a group, and shows which one that is.
    fn places(&mut self, ui: &Ui, shell: &mut Shell, view: &TaskView, area: Rect) {
        let Some(Dragged::Tasks(ids)) = drag::hovering(ui, area) else { return };
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let on = self.tops.partition_point(|y| area.min.y + y <= at.y).saturating_sub(1);
        let on = on.min(self.lines.len().saturating_sub(1));
        let Some(from) = (0..=on).rev().find(|i| matches!(self.lines[*i], Line::Head(_))) else { return };
        let Line::Head(Head { put: Some(put), .. }) = self.lines[from].clone() else { return };
        let next = self.lines[from + 1..].iter().position(|l| matches!(l, Line::Head(_)));
        let to = next.map_or(self.lines.len(), |n| from + 1 + n);
        let mut group = self.rect_of(area, from).union(self.rect_of(area, to - 1));
        group.min.y = self.rect_of(area, from).max.y - 32.0;
        // They are there already.
        let inside = |id: &Id| self.index_of(id).is_some_and(|i| (from..to).contains(&i));
        if ids.iter().all(inside) {
            return;
        }
        drag::paint_place(ui, group, 7);
        if drag::take_drop(ui, area).is_some() {
            self.picks.put_all(shell, view, &ids, &put);
        }
    }

    // Keeping up with the workspace

    /// Makes the lines ready, for what has to be known before they are drawn.
    pub fn prepare(&mut self, ui: &Ui, shell: &Shell, view: &TaskView, sort: Sort) {
        self.refresh(ui, shell, view, sort);
    }

    fn refresh(&mut self, ui: &Ui, shell: &Shell, view: &TaskView, sort: Sort) {
        let now = ui.input(|i| i.time);
        let row = if self.plain { TASK } else { task_height(ui, shell) };
        let resized = std::mem::replace(&mut self.row, row) != row;
        let ask = Ask {
            view: view.clone(),
            sort,
            filter: self.filter.clone(),
            today: shell.today,
            first: shell.config.first_weekday(),
            finished: self.finished,
            plain: self.plain,
            events: self.events.clone(),
        };
        let generation = shell.ws.generation();
        if self.made_for.as_ref().is_some_and(|(_, old)| old.view != *view) {
            self.reset();
            self.row = row;
        }
        let pass = ui.ctx().cumulative_pass_nr();
        if self.drawn + 1 < pass {
            // What happened while the list was away is not news.
            (self.made_for, self.lines) = (None, Vec::new());
            self.held.clear();
        }
        self.drawn = pass;
        let changed = self.made_for.as_ref() != Some(&(generation, ask.clone()));
        if changed {
            self.hold(shell, now);
        }
        let mut let_go = false;
        if !self.held.is_empty() {
            let left = self.under_pointer && self.area.is_some_and(|area| !ui.rect_contains_pointer(area));
            let_go = left || now >= self.held_until;
            if let_go {
                self.held.clear();
            } else {
                ui.ctx().request_repaint_after(Duration::from_secs_f64((self.held_until - now).max(0.01)));
            }
        }
        if !changed && !let_go {
            if resized {
                self.measure(1.0);
            }
            self.close(ui, now);
            return;
        }
        let before = std::mem::replace(&mut self.lines, lines(&shell.ws, &ask, &self.held));
        self.made_for = Some((generation, ask));
        let tasks = shell.ws.tasks.items();
        let has_length = |line: &Line| matches!(line, Line::Task { at, .. } if tasks.get(*at).is_some_and(|t| t.minutes().is_some()));
        self.no_length = !self.lines.iter().any(has_length);
        (self.gaps, self.closing) = (Vec::new(), None);
        if let_go && !changed && ui.style().animation_time > 0.0 {
            (self.gaps, self.closing) = (self.gaps_since(&before), Some(now));
        }
        self.measure(1.0);
        self.close(ui, now);
        self.picks.set(ui, row_id, vec![self.lines.iter().filter_map(Line::task).cloned().collect()]);
    }

    /// Keeps tasks that were just completed or opened again where they are.
    fn hold(&mut self, shell: &Shell, now: f64) {
        let shown = self.lines.iter().filter_map(|line| match line {
            Line::Task { id, done, .. } => Some((id, *done)),
            _ => None,
        });
        let shown: HashMap<&Id, Option<Timestamp>> = shown.collect();
        let mut held = HashMap::new();
        for task in shell.ws.tasks.items() {
            if let Some(was) = shown.get(&task.id)
                && was.is_some() != task.is_done()
            {
                held.insert(task.id.clone(), *was);
            }
        }
        if held.keys().any(|id| !self.held.contains_key(id)) {
            self.held_until = now + STAY;
        }
        self.held = held;
    }

    /// Closes the room of tasks that left, a bit more in each frame.
    fn close(&mut self, ui: &Ui, now: f64) {
        let Some(since) = self.closing else { return };
        let t = ((now - since) as f32 / CLOSE).clamp(0.0, 1.0);
        if t >= 1.0 {
            (self.gaps, self.closing) = (Vec::new(), None);
        } else {
            ui.ctx().request_repaint();
        }
        self.measure((1.0 - t).powi(3));
    }

    /// `open` is how much of the gaps is left.
    fn measure(&mut self, open: f32) {
        let mut y = 0.0;
        self.tops.clear();
        let mut gaps = self.gaps.iter().peekable();
        for (i, line) in self.lines.iter().enumerate() {
            y += gaps.next_if(|(at, _)| *at == i).map_or(0.0, |(_, room)| room * open);
            self.tops.push(y);
            y += self.height(line, i);
        }
        self.tops.push(y);
    }

    fn height(&self, line: &Line, i: usize) -> f32 {
        match line {
            Line::Task { .. } => self.row,
            Line::Event { .. } => EVENT,
            Line::Head(_) if self.plain => SMALL_HEAD,
            Line::Head(_) if i == 0 => FIRST_HEAD,
            Line::Head(_) => HEAD,
        }
    }

    /// The room of the lines of `before` that are no longer there, over the line
    /// that follows them now.
    fn gaps_since(&self, before: &[Line]) -> Vec<(usize, f32)> {
        let key = |line: &Line| match line {
            Line::Task { id, .. } => id.to_string(),
            Line::Event { at, day } => format!("{at} on {day}"),
            Line::Head(head) => head.text.clone(),
        };
        let there: HashMap<String, usize> = self.lines.iter().enumerate().map(|(i, line)| (key(line), i)).collect();
        let (mut out, mut room) = (Vec::new(), 0.0);
        for (i, line) in before.iter().enumerate() {
            match there.get(&key(line)) {
                Some(at) if room > 0.0 => out.push((*at, std::mem::take(&mut room))),
                Some(_) => {}
                None => room += self.height(line, i),
            }
        }
        out.sort_by_key(|(at, _)| *at);
        out
    }

    fn index_of(&self, id: &Id) -> Option<usize> {
        self.lines.iter().position(|line| line.task() == Some(id))
    }

    fn rect_of(&self, area: Rect, i: usize) -> Rect {
        let top = area.min.y + self.tops.get(i).copied().unwrap_or(0.0);
        let height = self.lines.get(i).map_or(0.0, |line| self.height(line, i));
        Rect::from_x_y_ranges(area.x_range(), top..=top + height)
    }

    // Drawing

    fn line(&mut self, ui: &mut Ui, shell: &mut Shell, view: &TaskView, area: Rect, i: usize) {
        let rect = self.rect_of(area, i);
        let Some(line) = self.lines.get(i).cloned() else { return };
        let salt = match &line {
            Line::Task { id, .. } => id.to_string(),
            Line::Event { at, day } => format!("event {at} {day}"),
            // Two projects can have the same name.
            Line::Head(head) => match self.lines.get(i + 1).and_then(Line::task) {
                Some(below) if head.fold.is_none() => format!("over {below}"),
                _ => head.text.clone(),
            },
        };
        let mut child = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect));
        match line {
            Line::Head(head) => match head_row(&mut child, rect, &head) {
                HeadAct::Fold => self.finished = !self.finished,
                HeadAct::ToToday => move_to_today(shell, &self.open_under(i)),
                HeadAct::None => {}
            },
            Line::Task { id, at, day, .. } => {
                let is_picked =
                    |i: usize| self.lines.get(i).and_then(Line::task).is_some_and(|id| self.picks.is_picked(id));
                let joined = [i > 0 && is_picked(i - 1), is_picked(i + 1)];
                self.row(&mut child, shell, view, &id, at, day, joined);
            }
            Line::Event { at, day } => {
                if let Some(event) = self.events.clone().get(at) {
                    event_row_on(&mut child, shell, event, day);
                }
            }
        }
    }

    /// The open tasks of the group whose head is at `i`.
    fn open_under(&self, i: usize) -> Vec<Id> {
        let tasks = self.lines[i + 1..].iter().map_while(|line| match line {
            Line::Task { id, done, .. } => Some((id, done)),
            _ => None,
        });
        tasks.filter(|(_, done)| done.is_none()).map(|(id, _)| id.clone()).collect()
    }

    #[expect(clippy::too_many_arguments)]
    fn row(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        view: &TaskView,
        id: &Id,
        at: usize,
        day: Option<Date>,
        joined: [bool; 2],
    ) {
        let quick = shell.ws.tasks.items().get(at).filter(|t| t.id == *id);
        let Some(task) = quick.or_else(|| shell.ws.tasks.get(id)).cloned() else { return };
        let by_project = matches!(&self.made_for, Some((_, ask)) if ask.sort == Sort::Project);
        let project = !by_project && !matches!(view, TaskView::Project(_) | TaskView::Inbox);
        let row =
            TaskRow { task: &task, selected: self.picks.is_on(shell, id), joined, project, day, height: self.row };
        let dragged = self.picks.is_dragged(ui, id);
        let look = RowLook { tools: true, no_length: self.no_length, drag: true, dragged, ..RowLook::default() };
        let shown = row.show_as(ui, shell, look);
        let touched = Touched {
            response: shown.response,
            toggled: shown.toggled,
            plan: shown.plan,
            start: shown.start,
            more: shown.more,
        };
        self.picks.touched(ui, shell, view, id, touched, 7);
    }
}

/// What was done with the name over some tasks.
#[derive(PartialEq)]
enum HeadAct {
    None,
    Fold,
    ToToday,
}

fn head_row(ui: &mut Ui, rect: Rect, head: &Head) -> HeadAct {
    let t = theme();
    let band = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 32.0), rect.max);
    let label = if head.note.is_empty() { head.text.clone() } else { format!("{}, {}", head.text, head.note) };
    let mut act = HeadAct::None;
    if let Some(open) = head.fold {
        let response = ui.interact(band, ui.scope_id().with("fold"), Sense::click());
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, true, &label);
            info.selected = Some(open);
            info
        });
        ui.painter().rect_filled(band, CornerRadius::same(7), crate::kit::touch(&response));
        focus_ring(ui, &response, band, 7);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            act = HeadAct::Fold;
        }
    } else {
        let response = ui.interact(band, ui.scope_id().with("head"), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    }
    let y = band.center().y;
    let (mut x, mut end) = (band.min.x + BLEED, band.max.x - BLEED);
    if head.late {
        let place = Rect::from_min_max(pos2(band.min.x, band.min.y), pos2(end + 8.0, band.max.y));
        let mut child = ui.new_child(UiBuilder::new().id_salt("late").max_rect(place));
        child.set_min_height(band.height());
        right(&mut child, |ui| {
            let button = Btn::word("Move to today").name(if head.text == "Late" { MOVE_LATE } else { MOVE_CARRIED });
            end -= button.width(ui);
            if button.show(ui).clicked() {
                act = HeadAct::ToToday;
            }
        });
    } else if !head.sum.is_empty() {
        let sum = Txt::detail(head.sum.as_str()).faint().galley(ui, 160.0);
        end -= sum.size().x;
        ui.painter().galley(pos2(end, y - sum.size().y / 2.0), sum, t.faint);
        end -= 10.0;
    }
    if let Some(tint) = head.tint {
        let dot = Rect::from_center_size(pos2(x + 4.0, y), vec2(8.0, 8.0));
        ui.painter().rect_filled(dot, CornerRadius::same(3), t.tint(tint).solid);
        x += 16.0;
    }
    let title = if head.fold == Some(false) { Txt::new(&head.text).muted() } else { Txt::section(&head.text) };
    let note = Txt::detail(head.note.as_str()).faint().galley(ui, 120.0);
    let title = title.one_line().galley(ui, (end - x - note.size().x - 30.0).max(40.0));
    ui.painter().galley(pos2(x, y - title.size().y / 2.0), title.clone(), t.text);
    x += title.size().x + 8.0;
    ui.painter().galley(pos2(x, y - note.size().y / 2.0 + 0.5), note.clone(), t.faint);
    x += note.size().x + 8.0;
    if let Some(open) = head.fold {
        let icon = if open { "chevron-down" } else { "chevron-right" };
        icons::paint(ui.painter(), icon, pos2(x + 6.0, y), 12.0, t.faint, false);
    }
    act
}
