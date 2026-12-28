pub mod act;
mod facts;
mod links;
mod subtasks;
mod timer;

use super::event_details;
use crate::icons;
use crate::kit::{IconBtn, RING, Txt, checkbox, digits, menu, scroll, space, start_over};
use crate::parts::{Drafts, InPlace, toggle_done};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::tasks::{Subtask, Task};
use core_model::{Id, Ref, RefKind, time};
use eframe::egui;
use egui::{Align, Frame, Layout, Margin, Pos2, Rect, Role, Sense, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2};
use jiff::Timestamp;
use subtasks::Drag;

/// A text of a task that is typed.
#[derive(Clone, Debug, PartialEq, Hash)]
enum Part {
    Title,
    Description,
    Subtask(Id),
    NewSubtask,
}

/// The task or event in the inspector.
#[derive(Default)]
pub struct Details {
    /// Moves the keyboard to the title when the panel is drawn next.
    pub fresh: bool,
    open: Option<Ref>,
    /// The task that was just made and has no title yet.
    unnamed: Option<Id>,
    drafts: Drafts<(Id, Part)>,
    drag: Option<Drag>,
}

fn task_ref(id: &Id) -> Ref {
    Ref::new(RefKind::Task, id.clone())
}

impl Details {
    pub fn title(target: &Ref) -> &'static str {
        if target.kind == RefKind::Event { "Calendar" } else { "Tasks" }
    }

    /// The tools in the bar over the details, before the one that closes them:
    /// the last one first.
    pub fn tools(&mut self, ui: &mut Ui, shell: &mut Shell, target: &Ref) {
        if target.kind != RefKind::Task {
            return;
        }
        let more = IconBtn::new("more", "More").show(ui);
        if more.clicked() {
            self.write_draft(shell);
        }
        menu(&more, 200.0, |ui| act::last_items(ui, shell, std::slice::from_ref(&target.id)));
        let kept = shell.is_favorite(target);
        let label = if kept { "Remove from favorites" } else { "Add to favorites" };
        if IconBtn::new("star", label).on(kept).show(ui).clicked() {
            shell.set_favorite(target, !kept);
        }
    }

    /// Call before anything is drawn. Finishes the edits of what was shown
    /// before when the inspector is about something else now.
    pub fn settle(&mut self, shell: &mut Shell) {
        if self.open == shell.peek {
            return;
        }
        self.finish(shell);
        self.open = shell.peek.clone();
        if self.fresh {
            self.unnamed = self.open.as_ref().filter(|r| r.kind == RefKind::Task).map(|r| r.id.clone());
        }
    }

    /// Stores everything that is still being edited here.
    pub fn leave(&mut self, shell: &mut Shell) {
        self.finish(shell);
        event_details::leave(shell);
    }

    /// Stores what was typed so far. The field stays as it is. Returns false
    /// when the person has to answer a question first.
    pub fn store(&mut self, shell: &mut Shell) -> bool {
        if let Some(((id, part), text)) = self.drafts.unwritten(|(_, part)| *part != Part::NewSubtask) {
            self.write(shell, &id, part, &text);
        }
        event_details::store(shell)
    }

    /// Runs on every frame, also when nothing is open.
    pub fn overlay(&mut self, shell: &mut Shell) {
        event_details::overlay(shell);
    }

    /// Writes what is typed, and removes a new task that got no title.
    fn finish(&mut self, shell: &mut Shell) {
        self.write_draft(shell);
        self.drag = None;
        let Some(id) = self.unnamed.take() else { return };
        let is_blank = |t: &Task| {
            t.title.trim().is_empty() && t.description.trim().is_empty() && t.subtasks.is_empty() && t.links.is_empty()
        };
        // When it was undone already, redo must not bring it back either.
        if shell.ws.tasks.get(&id).is_none_or(is_blank) {
            shell.ws.discard(&task_ref(&id));
        }
    }

    /// Writes what is typed into the workspace.
    pub fn write_draft(&mut self, shell: &mut Shell) {
        if let Some(((id, part), text)) = self.drafts.take() {
            self.write(shell, &id, part, &text);
        }
    }

    fn write(&mut self, shell: &mut Shell, id: &Id, part: Part, text: &str) {
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let ws = &mut shell.ws;
        let mut change = |label: &str, change: &dyn Fn(&mut Task)| {
            ws.change::<Task>(label, id, change);
        };
        match part {
            Part::Description => change("Edit the description", &|t| t.description = text.into()),
            _ if line.is_empty() => {}
            Part::Title if self.unnamed.as_ref() == Some(id) => {
                self.unnamed = None;
                name_new(shell, id, &line);
            }
            Part::Title => change("Rename task", &|t| t.title.clone_from(&line)),
            Part::Subtask(sub) => change("Rename a step", &|t| {
                t.subtasks.iter_mut().filter(|s| s.id == sub).for_each(|s| s.title.clone_from(&line));
            }),
            Part::NewSubtask => change("Add a step", &|t| t.subtasks.push(Subtask::new(line.as_str()))),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, target: &Ref) {
        self.settle(shell);
        let fresh = std::mem::take(&mut self.fresh);
        if target.kind != RefKind::Task {
            return event_details::show(ui, shell, target, fresh);
        }
        let Some(task) = shell.ws.tasks.get(&target.id).cloned() else { return };
        let unnamed = self.unnamed.as_ref();
        let rested = self
            .drafts
            .rested(ui.ctx(), |(id, part)| *part != Part::NewSubtask && (*part != Part::Title || unnamed != Some(id)));
        if let Some(((id, part), text)) = rested {
            self.write(shell, &id, part, &text);
        }
        let room = ui.available_rect_before_wrap();
        // Rows reach past the text on both sides, and so must the page.
        let wide = Rect::from_min_max(room.min - vec2(LEAD, 0.0), room.max + vec2(TAIL, 0.0));
        let mut page = ui.new_child(UiBuilder::new().id_salt(target.id.as_str()).max_rect(wide));
        scroll(&mut page, ("details", target.id.as_str()), |ui| {
            let margin = Margin { left: LEAD as i8, right: TAIL as i8, top: RING.top, bottom: FOOT as i8 };
            Frame::new().inner_margin(margin).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                self.head(ui, shell, &task);
                Frame::new().inner_margin(Margin { left: MARK as i8, ..Margin::ZERO }).show(ui, |ui| {
                    space(ui, 14.0);
                    facts::show(ui, shell, &task);
                    space(ui, 14.0);
                    timer::show(ui, shell, &task);
                    space(ui, 14.0);
                    self.description(ui, &task, shell);
                    space(ui, 14.0);
                    self.subtasks(ui, shell, &task);
                    space(ui, 14.0);
                    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().rect_filled(line, 0, theme().line);
                    space(ui, 10.0);
                    links::show(ui, shell, &task);
                    space(ui, 18.0);
                    dates(ui, shell, &task);
                });
            });
        });
        if act::take_rename(page.ctx(), &task.id) || fresh {
            crate::kit::focus(ui.ctx(), InPlace::id_of((&task.id, Part::Title)), &task.title);
        }
    }

    /// An edited text. Returns true when Enter was pressed in it.
    fn text(&mut self, ui: &mut Ui, shell: &mut Shell, task: &Id, part: Part, field: Field<'_>) -> bool {
        let is_new = part == Part::NewSubtask;
        let key = (task.clone(), part);
        let mut text = self.drafts.text(&key, field.stored);
        let mut edit = InPlace::new((task, &key.1), field.name, field.hint, field.look);
        if field.lines > 0 {
            edit = edit.lines(field.lines);
        }
        let edited = edit.show(ui, &mut text);
        if edited.response.changed() && key.1 == Part::Title && self.unnamed.as_ref() == Some(task) {
            name_new(shell, task, text.trim());
        }
        if edited.response.changed()
            && let Some(((id, part), text)) = self.drafts.typed(key, text, ui.input(|i| i.time))
        {
            self.write(shell, &id, part, &text);
        }
        if edited.is_left() {
            self.write_draft(shell);
            if is_new {
                start_over(ui.ctx(), edited.response.id);
            }
        }
        edited.entered
    }

    fn head(&mut self, ui: &mut Ui, shell: &mut Shell, task: &Task) {
        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let mark = Rect::from_min_size(ui.cursor().min + vec2(-HANG, 3.0), Vec2::splat(22.0));
            let mut mark = ui.new_child(UiBuilder::new().id_salt("mark").max_rect(mark));
            if checkbox(&mut mark, task.is_done(), "Done", theme().muted).clicked() {
                self.write_draft(shell);
                toggle_done(shell, &task.id);
            }
            ui.add_space(MARK);
            ui.vertical(|ui| {
                let look = Txt::item("").strike(task.is_done());
                let look = if task.is_done() { look.muted() } else { look };
                let field = Field { stored: &task.title, name: "Title", hint: "What is to be done?", look, lines: 0 };
                self.text(ui, shell, &task.id, Part::Title, field);
            });
        });
    }

    fn description(&mut self, ui: &mut Ui, task: &Task, shell: &mut Shell) {
        let look = Txt::read_small("").soft();
        let field = Field { stored: &task.description, name: "Description", hint: "Add a description", look, lines: 1 };
        self.text(ui, shell, &task.id, Part::Description, field);
    }
}

/// Gives a new task its title. Making the task and naming it are one step,
/// and the lists show the title while it is typed.
fn name_new(shell: &mut Shell, id: &Id, title: &str) {
    if let Some(task) = shell.ws.tasks.get(id).cloned() {
        shell.ws.discard(&task_ref(id));
        shell.ws.put("Add task", Task { title: title.into(), ..task });
    }
}

/// Space beside the text of the panel, for the handles and fills of rows.
const LEAD: f32 = 14.0;
const TAIL: f32 = 10.0;

/// The space under the last line of the panel.
const FOOT: f32 = 16.0;

/// How far a checkbox reaches past the text, so that its ring is in line.
const HANG: f32 = 2.0;
/// From the edge of the text to the text beside a checkbox.
const MARK: f32 = 28.0;

struct Field<'a> {
    stored: &'a str,
    name: &'a str,
    hint: &'a str,
    look: Txt,
    /// Rows to show at least when Enter starts a new line. 0 for one paragraph.
    lines: usize,
}

/// The name of a part of the panel, and how much of it there is.
fn title(ui: &mut Ui, text: &str, count: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, format!("{text} {count}").trim()));
    let width = Txt::control(text).paint_in(ui, rect);
    digits(count, 12.0, crate::fonts::REGULAR)
        .line(16.0)
        .faint()
        .paint_in(ui, rect.with_min_x(rect.min.x + width + 7.0));
}

/// The plus before the line that adds something, in line with the rings.
fn add_line(ui: &Ui, top: Pos2, height: f32) {
    icons::paint(ui.painter(), "plus", pos2(top.x + 8.0, top.y + height / 2.0), 16.0, theme().muted, false);
}

/// When the task was made and done, in small text at the end.
fn dates(ui: &mut Ui, shell: &Shell, task: &Task) {
    let day = |at: Timestamp| {
        let date = time::local(at).date();
        match date.until(shell.today).map_or(99, |span| span.get_days()) {
            -1..=1 => time::friendly_date(date, shell.today).to_lowercase(),
            2..=6 => date.strftime("on %A").to_string(),
            _ if date.year() == shell.today.year() => date.strftime("on %-d %B").to_string(),
            _ => date.strftime("on %-d %B %Y").to_string(),
        }
    };
    let mut text = format!("Made {}", day(task.created));
    if let Some(from) = task.origin.as_ref().and_then(|origin| shell.ws.boards.summary(&origin.canvas)) {
        text += &format!(" from {}", crate::parts::named(&from.info.title));
    }
    if let Some(done) = task.done {
        text += &format!(", done {}", day(done));
    }
    let text = Txt::detail(text).faint();
    let height = text.galley(ui, ui.available_width()).size().y;
    let left = ui.clip_rect().max.y - FOOT - height - ui.cursor().min.y;
    space(ui, left.max(0.0).floor());
    text.show(ui);
}

#[cfg(test)]
mod tests;
