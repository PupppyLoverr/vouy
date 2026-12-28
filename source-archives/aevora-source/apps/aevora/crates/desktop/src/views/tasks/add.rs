use super::group::Put;
use crate::capture;
use crate::icons;
use crate::kit::{Field, Txt, paint_keycaps, ring, row_ring, start_over, submitted, touch, warmth};
use crate::parts::{fit_task, quick_marks, reading};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::tasks::{Task, TaskView};
use core_model::{Id, Ref, RefKind};
use eframe::egui;
use egui::{CornerRadius, CursorIcon, Rect, Sense, Ui, UiBuilder, pos2, vec2};

/// The room that the second line takes: what was understood, or what can be typed.
const MORE: f32 = 34.0;

/// The field that turns a typed line into a task of the list below it.
#[derive(Default)]
pub struct AddField {
    text: String,
    /// The second line shows.
    grown: bool,
}

impl AddField {
    pub fn focus(&self, ui: &Ui, id: &str) {
        crate::kit::focus(ui.ctx(), Field::new(id, "").id(), &self.text);
    }

    /// Returns the task that was added.
    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, id: &str, view: &TaskView) -> Option<Id> {
        let hint = match view {
            TaskView::Today => "Add a task for today".into(),
            TaskView::Upcoming => "Add a task for tomorrow".into(),
            TaskView::Tag(tag) => format!("Add a task with #{tag}"),
            _ => "Add a task: call the printer friday 14:00 30m".into(),
        };
        if self.text.is_empty() {
            self.text = shell.ws.typed(id).into();
        }
        let t = theme();
        let (height, size, lead, radius) = (34.0, 14.0, 37.0, 7);
        let field = Field::new(id, &hint).name("Add a task").size(size).bare();
        let (field_id, focused) = (field.id(), ui.memory(|m| m.has_focus(field.id())));
        let is_typed = !self.text.trim().is_empty();
        // What the pointer is about to click must not move away under it.
        if !ui.input(|i| i.pointer.any_down()) || focused {
            self.grown = focused || is_typed;
        }
        let time = if ui.style().animation_time <= 0.0 { 0.0 } else { 0.14 };
        let open = ui.ctx().animate_bool_with_time(field_id.with("grown"), self.grown, time);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height + MORE * open), Sense::hover());
        let around = ui.interact(rect, field_id.with("around"), Sense::CLICK);
        let round = CornerRadius::same(radius);
        let fill = match focused || is_typed {
            true => t.menu,
            false => t.hover.gamma_multiply(warmth(ui.ctx(), around.id, around.contains_pointer())),
        };
        ui.painter().rect_filled(rect, round, fill);
        let first = Rect::from_min_size(rect.min, vec2(rect.width(), height));
        let plus = pos2(rect.min.x + 18.5, first.center().y);
        icons::paint(ui.painter(), "plus", plus, 17.0, t.muted, false);
        let mut end = rect.max.x - 14.0;
        if is_typed && rect.width() > 260.0 {
            end = paint_keycaps(ui, pos2(end, first.center().y), "Enter") - 10.0;
        } else if !focused && rect.width() > 480.0 {
            end = paint_keycaps(ui, pos2(end, first.center().y), "N") - 10.0;
        }
        let line = ui.fonts_mut(|f| f.row_height(&crate::fonts::REGULAR.at(size)));
        let top = first.center().y - line / 2.0;
        let place = Rect::from_min_max(pos2(rect.min.x + lead, top), pos2(end, top + line));
        let mut inner = ui.new_child(UiBuilder::new().id_salt("line").max_rect(place));
        let marks = quick_marks(shell, &self.text);
        let response = field.marks(marks).show(&mut inner, &mut self.text);
        if around.on_hover_cursor(CursorIcon::Text).clicked() {
            response.request_focus();
        }
        if response.has_focus() {
            ring(ui, rect, radius);
        }
        let mut added = None;
        if submitted(ui, &response) && !self.text.trim().is_empty() {
            let text = std::mem::take(&mut self.text);
            added = Some(add(shell, &text, view, None));
            start_over(ui.ctx(), response.id);
            response.request_focus();
        }
        shell.ws.set_typed(id, &self.text);
        if open >= 1.0 {
            let under = pos2(place.min.x, first.max.y);
            let under = Rect::from_min_max(under, pos2(rect.max.x - 14.0, rect.max.y));
            let mut line = ui.new_child(UiBuilder::new().id_salt("under").max_rect(under));
            if self.text.trim().is_empty() {
                let help = "A date, !high, #tag and @project are understood.";
                Txt::detail(help).line(22.0).show(&mut line);
            } else {
                let task = read(shell, &self.text, view, None);
                reading(&mut line, shell, &task, &capture::describe(shell, &task));
            }
        }
        added
    }
}

fn read(shell: &Shell, text: &str, view: &TaskView, put: Option<&Put>) -> Task {
    let mut task = capture::read_task(shell, text, None);
    if let Some(put) = put {
        put.fill(&mut task, shell.today);
    }
    fit_task(&mut task, view, shell.today);
    task
}

/// Says where the task went when it is not in the list.
fn add(shell: &mut Shell, text: &str, view: &TaskView, put: Option<&Put>) -> Id {
    let task = read(shell, text, view, put);
    let hidden = (!view.holds(&task, shell.today)).then(|| capture::added(shell, &task));
    let id = shell.ws.put("Add task", task);
    if let Some(added) = hidden {
        let target = Ref::new(RefKind::Task, id.clone());
        shell.toasts.offer(added, "Open", Cmd::Open(target));
    }
    id
}

/// "New" at the end of a column. It turns into a field that makes tasks which
/// belong there.
#[derive(Default)]
pub struct NewHere {
    /// The column that is written in.
    open: Option<usize>,
    text: String,
    focus: bool,
}

impl NewHere {
    pub const HEIGHT: f32 = 32.0;

    pub fn open(&mut self, at: usize) {
        (self.open, self.focus) = (Some(at), true);
        self.text.clear();
    }

    /// Returns the task that was added.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        view: &TaskView,
        (at, label, name): (usize, &str, &str),
        put: &Put,
    ) -> Option<Id> {
        let t = theme();
        let size = vec2(ui.available_width(), Self::HEIGHT);
        let id = ui.scope_id().with(("new", at));
        if self.open != Some(at) {
            let (_, rect) = ui.allocate_space(size);
            let response = ui.interact(rect, id, Sense::click());
            let spoken = format!("{label} in {name}");
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken));
            ui.painter().rect_filled(rect, CornerRadius::same(7), touch(&response));
            let y = rect.center().y;
            icons::paint(ui.painter(), "plus", pos2(rect.min.x + 13.0, y), 15.0, t.muted, false);
            let words = Rect::from_min_max(pos2(rect.min.x + 27.0, rect.min.y), rect.max);
            Txt::new(label).muted().one_line().paint_in(ui, words);
            row_ring(ui, &response, rect, 7);
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.open(at);
            }
            return None;
        }
        let name = format!("New task in {name}");
        let field = Field::new(id.with("field"), "What is there to do?").name(&name);
        let field_id = field.id();
        if std::mem::take(&mut self.focus) {
            crate::kit::focus(ui.ctx(), field_id, "");
        }
        let response = field.show(ui, &mut self.text);
        if submitted(ui, &response) && !self.text.trim().is_empty() {
            let text = std::mem::take(&mut self.text);
            start_over(ui.ctx(), response.id);
            response.request_focus();
            return Some(add(shell, &text, view, Some(put)));
        }
        if response.lost_focus() && self.text.trim().is_empty() {
            self.open = None;
        }
        None
    }
}
