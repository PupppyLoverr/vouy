//! The row that adds a task, with what was understood of the typed line.

use crate::capture;
use crate::icons;
use crate::kit::{Field, IconBtn, Txt, add_row, clock_text, focus, length_text};
use crate::parts::{day_in_text, marks_of, named};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::tasks::{Part, PartKind, QuickTask, Task, parse_quick_except};
use core_model::{Ref, RefKind, time};
use eframe::egui;
use egui::{CornerRadius, Key, Modifiers, Rect, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use jiff::civil::Date;

/// The key that the line is kept under when the window closes.
const KEPT: &str = "home";
const HEIGHT: f32 = 34.0;
/// From the left of the row to its words.
const TEXT: f32 = 37.0;
const CHIP: f32 = 24.0;

#[derive(Default)]
pub struct Add {
    open: bool,
    fresh: bool,
    read: bool,
    text: String,
    /// What the person wants to keep as words.
    except: Vec<String>,
}

impl Add {
    pub fn open(&mut self) {
        (self.open, self.fresh) = (true, true);
    }

    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, day: Date, narrow: bool) {
        if !std::mem::replace(&mut self.read, true) {
            self.text = shell.ws.typed(KEPT).into();
            self.open = !self.text.is_empty();
        }
        if !self.open {
            let hint = if narrow { "Add a task" } else { "Add a task: call the printer 14:00 30m @cards" };
            let key = if narrow { "" } else { "N" };
            if add_row(ui, hint, key).clicked() {
                self.open();
            }
            return;
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(7), theme().field);
        icons::paint(ui.painter(), "plus", pos2(rect.min.x + 18.5, rect.center().y), 17.0, theme().muted, false);
        let quick = self.quick(shell);
        let field = Field::new("add a task here", "Call the printer 14:00 30m @cards")
            .name("Add a task")
            .bare()
            .height(HEIGHT)
            .inset(7.0)
            .marks(marks_of(shell, &quick, &self.text));
        let id = field.id();
        let has_focus = ui.memory(|m| m.has_focus(id));
        let pressed = |ui: &Ui, modifiers| has_focus && ui.input_mut(|i| i.consume_key(modifiers, Key::Enter));
        let as_note = pressed(ui, Modifiers::SHIFT);
        let enter = pressed(ui, Modifiers::NONE);
        let escape = has_focus && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let room = Rect::from_min_max(pos2(rect.min.x + TEXT - 7.0, rect.min.y), pos2(rect.max.x - 10.0, rect.max.y));
        let response = field.show(&mut ui.new_child(UiBuilder::new().id_salt("add").max_rect(room)), &mut self.text);
        if std::mem::take(&mut self.fresh) {
            focus(ui.ctx(), id, &self.text);
        }
        if self.text.trim().is_empty() {
            self.except.clear();
        } else {
            self.chips(ui, shell, day, &quick);
        }
        if enter && !self.text.trim().is_empty() {
            self.add(shell, day);
        } else if as_note && !self.text.trim().is_empty() {
            let note = capture::add_note(shell, &self.text);
            shell.toasts.offer("Note saved", "Open", Cmd::Open(note));
            self.clear();
        }
        if escape {
            self.clear();
            self.open = false;
            ui.memory_mut(|m| m.surrender_focus(id));
        } else if response.lost_focus() && self.text.trim().is_empty() {
            self.open = false;
        }
        shell.ws.set_typed(KEPT, &self.text);
    }

    fn clear(&mut self) {
        self.text.clear();
        self.except.clear();
    }

    fn quick(&self, shell: &Shell) -> QuickTask {
        parse_quick_except(&self.text, shell.today.to_datetime(time::local_now().time()), &self.except)
    }

    /// The task as it would be made on the page of `day`.
    fn task(&self, shell: &Shell, day: Date) -> Task {
        let quick = self.quick(shell);
        let has = |kind| quick.parts.iter().any(|part| part.kind == kind);
        let free = !has(PartKind::Day) && !has(PartKind::Due) && !has(PartKind::Someday);
        let (at, evening) = (quick.at, quick.evening);
        let project = quick.project.as_ref().and_then(|name| capture::find_project(shell, name));
        let title = match (&quick.project, &project) {
            (Some(name), None) => format!("{} @{name}", quick.title),
            _ => quick.title.clone(),
        };
        let mut task = QuickTask { title, ..quick }.into_task(project);
        if free && evening && at.is_none() {
            task.plan_evening(day);
        } else if free {
            task.plan(Some(day), at);
        }
        task
    }

    fn add(&mut self, shell: &mut Shell, day: Date) {
        let task = self.task(shell, day);
        let here = task.start == Some(day) || task.due.is_some_and(|due| due == day);
        let added = capture::added(shell, &task);
        let id = shell.ws.put("Add task", task);
        if !here {
            let open = Cmd::Open(Ref::new(RefKind::Task, id));
            shell.toasts.offer(added, "Open", open);
        }
        self.clear();
    }

    /// What was understood. The cross puts the words back into the title.
    fn chips(&mut self, ui: &mut Ui, shell: &Shell, day: Date, quick: &QuickTask) {
        ui.add_space(6.0);
        let left = ui.cursor().min.x + TEXT;
        let (mut at, right) = (pos2(left, ui.cursor().min.y), ui.max_rect().max.x);
        let mut give_back = None;
        let plan = [PartKind::Day, PartKind::Due, PartKind::Someday, PartKind::Evening];
        let mut signs = Vec::new();
        if !quick.parts.iter().any(|part| plan.contains(&part.kind)) {
            let name = if day == shell.today { "Today".to_string() } else { time::friendly_date(day, shell.today) };
            signs.push(("today", name, None));
        }
        for part in &quick.parts {
            if let Some((icon, name)) = sign(shell, quick, part, &self.text) {
                signs.push((icon, name, Some(&self.text[part.range.clone()])));
            }
        }
        let t = theme();
        for (icon, name, words) in signs {
            let galley = Txt::new(name.as_str()).size(12.5).line(18.0).one_line().galley(ui, 180.0);
            let width = galley.size().x + 28.0 + if words.is_some() { 22.0 } else { 8.0 };
            if at.x + width > right && at.x > left {
                at = pos2(left, at.y + CHIP + 6.0);
            }
            let rect = Rect::from_min_size(at, vec2(width, CHIP));
            at.x += width + 6.0;
            let label = ui.interact(rect, ui.scope_id().with(("read", icon, &name)), Sense::hover());
            label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
            ui.painter().rect_filled(rect, CornerRadius::same(6), t.hover);
            icons::paint(ui.painter(), icon, pos2(rect.min.x + 14.0, rect.center().y), 14.0, t.muted, false);
            let y = rect.center().y - galley.size().y / 2.0;
            ui.painter().galley(pos2(rect.min.x + 26.0, y), galley, t.text);
            let Some(words) = words else { continue };
            let place = Rect::from_center_size(pos2(rect.max.x - 12.0, rect.center().y), vec2(20.0, 20.0));
            let mut child = ui.new_child(UiBuilder::new().id_salt(("keep", icon, &name)).max_rect(place));
            let cross = format!("Keep \"{words}\" as words");
            if IconBtn::new("close", &cross).sized(20.0, 11.0).show(&mut child).clicked() {
                give_back = Some(words.to_string());
            }
        }
        ui.advance_cursor_after_rect(Rect::from_min_max(pos2(left, at.y), pos2(right, at.y + CHIP)));
        ui.add_space(4.0);
        if let Some(words) = give_back {
            self.except.push(words);
            self.fresh = true;
        }
    }
}

/// The icon and the words for a part that was understood.
fn sign(shell: &Shell, quick: &QuickTask, part: &Part, text: &str) -> Option<(&'static str, String)> {
    let day = |day: Date| {
        let words = day_in_text(day, shell.today);
        words[..1].to_uppercase() + &words[1..]
    };
    Some(match part.kind {
        PartKind::Day => ("calendar", day(quick.start?)),
        PartKind::Hour => ("clock", clock_text(quick.at?, shell.config.twelve_hour)),
        PartKind::Length => ("timer", length_text(quick.minutes?)),
        PartKind::Evening => ("evening", "This evening".into()),
        PartKind::Someday => ("someday", "Someday".into()),
        PartKind::Due => ("bell", format!("Due {}", day_in_text(quick.due?, shell.today))),
        PartKind::Priority => ("flag", format!("{} priority", quick.priority.label())),
        PartKind::Tag => ("tag", text[part.range.clone()].trim_start_matches('#').into()),
        PartKind::Project => {
            let project = capture::find_project(shell, quick.project.as_ref()?)?;
            ("projects", named(&shell.ws.project(Some(&project))?.name).into())
        }
    })
}
