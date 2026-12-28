use super::{Details, Field, HANG, LEAD, MARK, Part, TAIL, add_line, title};
use crate::icons;
use crate::kit::{IconBtn, Txt, checkbox_sized, focus_ring};
use crate::parts::{InPlace, shy};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::Id;
use core_model::tasks::{Subtask, Task};
use eframe::egui;
use egui::{CursorIcon, Key, Modifiers, Rect, Response, Role, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2};

/// A subtask that is being moved, and the place it would get.
pub struct Drag {
    id: Id,
    to: usize,
}

const LINE: f32 = 20.0;
/// The space over and under the words of a row.
const PAD: f32 = 5.0;
const RING: f32 = 16.0;

impl Details {
    pub(super) fn subtasks(&mut self, ui: &mut Ui, shell: &mut Shell, task: &Task) {
        let done = task.subtasks.iter().filter(|s| s.done).count();
        let all = task.subtasks.len();
        title(ui, "Steps", &if all == 0 { String::new() } else { format!("{done} of {all}") });
        self.move_by_key(ui, shell, task);
        let mut rows = Vec::with_capacity(task.subtasks.len());
        for (i, subtask) in task.subtasks.iter().enumerate() {
            rows.push(self.subtask(ui, shell, task, i, subtask));
        }
        self.drop_row(ui, shell, task, &rows);
        self.add_subtask(ui, shell, task);
    }

    fn subtask(&mut self, ui: &mut Ui, shell: &mut Shell, task: &Task, i: usize, subtask: &Subtask) -> Rect {
        let part = Part::Subtask(subtask.id.clone());
        let field_id = InPlace::id_of((&task.id, &part));
        let focused = ui.memory(|m| m.has_focus(field_id));
        // An empty subtask goes away with one more Backspace.
        if focused
            && self.drafts.text(&(task.id.clone(), part.clone()), &subtask.title).is_empty()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace))
        {
            self.remove_subtask(shell, task, subtask);
            focus_before(ui, task, i);
        }
        let top = ui.cursor().min;
        let right = ui.max_rect().max.x;
        let room = Rect::from_min_max(top + vec2(MARK, PAD), pos2(right - 24.0, top.y + 4000.0));
        let mut text = ui.new_child(UiBuilder::new().id_salt(subtask.id.as_str()).max_rect(room));
        let look = Txt::new("").size(14.0).line(LINE).strike(subtask.done);
        let look = if subtask.done { look.muted() } else { look };
        let field = Field { stored: &subtask.title, name: "Step", hint: "Step", look, lines: 0 };
        if self.text(&mut text, shell, &task.id, part, field) {
            ui.memory_mut(|m| m.request_focus(InPlace::id_of((&task.id, Part::NewSubtask))));
        }
        let height = text.min_rect().height().max(LINE) + PAD * 2.0;
        let row = Rect::from_min_max(pos2(top.x - LEAD, top.y), pos2(right + TAIL, top.y + height));
        ui.advance_cursor_after_rect(Rect::from_min_max(top, pos2(right, row.max.y)));
        let is_still = self.drag.as_ref().is_none_or(|d| d.id == subtask.id);
        let over = is_still && (ui.rect_contains_pointer(row) || focused);
        let mark = Rect::from_min_size(top + vec2(-HANG, 5.0), vec2(20.0, 20.0));
        let mut tools = ui.new_child(UiBuilder::new().id_salt((subtask.id.as_str(), "mark")).max_rect(mark));
        if checkbox_sized(&mut tools, subtask.done, &format!("Done: {}", subtask.title), theme().muted, RING).clicked()
        {
            let (id, done) = (subtask.id.clone(), !subtask.done);
            let label = if done { "Complete a step" } else { "Reopen a step" };
            shell.ws.change::<Task>(label, &task.id, |t| {
                t.subtasks.iter_mut().filter(|s| s.id == id).for_each(|s| s.done = done);
            });
        }
        let cross = Rect::from_min_size(pos2(right - 22.0, top.y + 2.5), vec2(26.0, 26.0));
        let mut tools = ui.new_child(UiBuilder::new().id_salt((subtask.id.as_str(), "remove")).max_rect(cross));
        let remove = shy(&mut tools, over, IconBtn::new("close", "Remove the step").small());
        if remove.clicked() {
            self.remove_subtask(shell, task, subtask);
            if remove.has_focus() {
                focus_before(ui, task, i);
            }
        }
        if task.subtasks.len() > 1 {
            let grip = Rect::from_min_size(pos2(top.x - LEAD, top.y + 4.5), vec2(LEAD - HANG, 22.0));
            let handle = self.handle(ui, grip, over, subtask);
            if handle.drag_started() {
                self.drag = Some(Drag { id: subtask.id.clone(), to: i });
            }
        }
        row
    }

    fn handle(&self, ui: &Ui, rect: Rect, over: bool, subtask: &Subtask) -> Response {
        let id = handle_id(&subtask.id);
        let response = ui.interact(rect, id, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Move {}", subtask.title)));
        let moving = self.drag.as_ref().is_some_and(|d| d.id == subtask.id);
        if over || moving || response.hovered() || response.has_focus() {
            icons::paint(ui.painter(), "drag", rect.center(), 13.0, theme().faint, false);
        }
        focus_ring(ui, &response, rect, 6);
        response.on_hover_cursor(CursorIcon::Grab)
    }

    /// Shows where a dragged subtask would go, and puts it there in the end.
    fn drop_row(&mut self, ui: &Ui, shell: &mut Shell, task: &Task, rows: &[Rect]) {
        let Some(drag) = &mut self.drag else { return };
        let from = task.subtasks.iter().position(|s| s.id == drag.id);
        let (Some(from), Some(last)) = (from, rows.last()) else {
            self.drag = None;
            return;
        };
        if let Some(at) = ui.ctx().pointer_interact_pos() {
            drag.to = rows.iter().take_while(|r| r.center().y < at.y).count();
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.drag = None;
            return;
        }
        let gap = drag.to;
        if ui.input(|i| i.pointer.primary_down()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if gap != from && gap != from + 1 {
                let y = rows.get(gap).map_or(last.max.y, |r| r.min.y);
                let x = last.min.x + LEAD..=last.max.x - TAIL;
                ui.painter().hline(x, y, Stroke::new(2.0, theme().accent));
            }
            return;
        }
        self.drag = None;
        move_subtask(shell, task, from, if gap > from { gap - 1 } else { gap });
    }

    /// Alt with Up or Down moves the subtask that has the keyboard.
    fn move_by_key(&mut self, ui: &Ui, shell: &mut Shell, task: &Task) {
        let Some(focused) = ui.memory(|m| m.focused()) else { return };
        let is_here = |s: &Subtask| {
            focused == InPlace::id_of((&task.id, Part::Subtask(s.id.clone()))) || focused == handle_id(&s.id)
        };
        let Some(from) = task.subtasks.iter().position(is_here) else { return };
        let (up, down) = ui.input_mut(|i| {
            (i.consume_key(Modifiers::ALT, Key::ArrowUp), i.consume_key(Modifiers::ALT, Key::ArrowDown))
        });
        if !up && !down {
            return;
        }
        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        let to = if up { from.saturating_sub(1) } else { (from + 1).min(task.subtasks.len() - 1) };
        self.write_draft(shell);
        move_subtask(shell, task, from, to);
    }

    fn remove_subtask(&mut self, shell: &mut Shell, task: &Task, gone: &Subtask) {
        self.drafts.forget(&(task.id.clone(), Part::Subtask(gone.id.clone())));
        shell.ws.change::<Task>("Remove a step", &task.id, |t| t.subtasks.retain(|s| s.id != gone.id));
    }

    fn add_subtask(&mut self, ui: &mut Ui, shell: &mut Shell, task: &Task) {
        let top = ui.cursor().min;
        let right = ui.max_rect().max.x;
        add_line(ui, top, LINE + PAD * 2.0);
        let room = Rect::from_min_max(top + vec2(MARK, PAD), pos2(right, top.y + 4000.0));
        let mut text = ui.new_child(UiBuilder::new().id_salt("new subtask").max_rect(room));
        let look = Txt::new("").size(14.0).line(LINE);
        let field = Field { stored: "", name: "Add a step", hint: "Add a step", look, lines: 0 };
        let written = !self.drafts.text(&(task.id.clone(), Part::NewSubtask), "").trim().is_empty();
        if self.text(&mut text, shell, &task.id, Part::NewSubtask, field) && written {
            ui.memory_mut(|m| m.request_focus(InPlace::id_of((&task.id, Part::NewSubtask))));
        }
        let height = text.min_rect().height().max(LINE) + PAD * 2.0;
        ui.advance_cursor_after_rect(Rect::from_min_max(top, pos2(right, top.y + height)));
    }
}

/// Moves the keyboard from a subtask that goes away to the one over it.
fn focus_before(ui: &Ui, task: &Task, i: usize) {
    let before = i.checked_sub(1).and_then(|i| task.subtasks.get(i)).map(|s| s.id.clone());
    let next = before.map_or(Part::NewSubtask, Part::Subtask);
    ui.memory_mut(|m| m.request_focus(InPlace::id_of((&task.id, next))));
}

fn handle_id(subtask: &Id) -> egui::Id {
    egui::Id::unique(("move subtask", subtask.as_str()))
}

fn move_subtask(shell: &mut Shell, task: &Task, from: usize, to: usize) {
    if from == to {
        return;
    }
    shell.ws.change::<Task>("Move a step", &task.id, |t| {
        if from < t.subtasks.len() && to < t.subtasks.len() {
            let moved = t.subtasks.remove(from);
            t.subtasks.insert(to, moved);
        }
    });
}
