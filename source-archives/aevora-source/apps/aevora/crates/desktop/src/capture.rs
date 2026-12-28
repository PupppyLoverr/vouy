use crate::kit::{Btn, Field, IconBtn, Txt, appear, ask, clock_text, focus, keycaps, length_text, right, segmented};
use crate::parts::{event_marks, named, new_event, quick_marks};
use crate::shell::{Cmd, Shell};
use crate::theme::{Level, raised_frame, theme};
use core_model::calendar::{Event, When};
use core_model::pages::Shelf;
use core_model::tasks::{PartKind, Priority, QuickTask, Task, parse_quick, parse_quick_except};
use core_model::{Id as Of, Ref, RefKind, time};
use eframe::egui;
use egui::{Align, Align2, Frame, Id, Key, Layout, Margin, Modal, Modifiers, ScrollArea, Ui, UiBuilder, vec2};
use jiff::Span;

/// Adds a task from a line such as "Pay rent friday !high #home" and offers to
/// open it. Without a date it goes to the inbox.
pub fn add_task(shell: &mut Shell, text: &str, project: Option<Of>) {
    if text.trim().is_empty() {
        return;
    }
    let task = read_task(shell, text, project);
    let added = added(shell, &task);
    let id = shell.ws.put("Add task", task);
    shell.toasts.offer(added, "Open", Cmd::Open(Ref::new(RefKind::Task, id)));
}

/// Where a person finds the task, for a message.
pub fn place_of(shell: &Shell, task: &Task) -> String {
    match (task.day(), &task.project) {
        (Some(date), _) => time::friendly_date(date, shell.today),
        (None, _) if task.is_someday() => "Someday".into(),
        (None, Some(id)) => named(shell.ws.project(Some(id)).map_or("", |p| &p.name)).into(),
        (None, None) => "Inbox".into(),
    }
}

/// Reads a line for an event. Words that an event has no place for, such as a
/// priority, stay in the title.
pub fn quick_event(shell: &Shell, text: &str) -> QuickTask {
    let now = shell.today.to_datetime(time::local_now().time());
    let mut except = Vec::new();
    loop {
        let quick = parse_quick_except(text, now, &except);
        let before = except.len();
        for part in &quick.parts {
            let word = &text[part.range.clone()];
            let fits = match part.kind {
                PartKind::Day | PartKind::Hour | PartKind::Length => true,
                PartKind::Evening => quick.at.is_some(),
                PartKind::Project => {
                    word.strip_prefix('@') == quick.project.as_deref() && find_project(shell, &word[1..]).is_some()
                }
                _ => false,
            };
            if !fits {
                except.push(word.to_string());
            }
        }
        if except.len() == before {
            return quick;
        }
    }
}

/// The message about a new task, "Task added to tomorrow".
pub fn added(shell: &Shell, task: &Task) -> String {
    let day = task.day().map(|day| crate::parts::day_in_text(day, shell.today));
    format!("Task added to {}", day.unwrap_or_else(|| place_of(shell, task)))
}

/// Turns "Dentist fri 14:00 45m" into an event. Without an hour it is at the
/// next one.
pub fn read_event(shell: &Shell, text: &str) -> Event {
    let quick = quick_event(shell, text);
    let mut event = new_event(shell, quick.start);
    if let When::Time { start, end, .. } = &mut event.when {
        if let Some(at) = quick.at {
            *start = quick.start.unwrap_or(shell.today).to_datetime(at);
        }
        let minutes = i64::from(quick.minutes.unwrap_or(60));
        *end = start.checked_add(Span::new().minutes(minutes)).unwrap_or(*start);
    }
    event.project = quick.project.as_ref().and_then(|name| find_project(shell, name));
    if let Some(project) = shell.ws.project(event.project.as_ref()) {
        event.color = project.color;
    }
    event.title = quick.title;
    event
}

pub fn add_event(shell: &mut Shell, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let event = read_event(shell, text);
    let day = event.when.first_date();
    let id = shell.ws.put("Add event", event);
    let on = crate::parts::day_in_text(day, shell.today);
    shell.toasts.offer(format!("Event added {on}"), "Open", Cmd::Open(Ref::new(RefKind::Event, id)));
}

/// Turns typed text into a task. A project named with "@" wins over `project`.
pub fn read_task(shell: &Shell, text: &str, project: Option<Of>) -> Task {
    let quick = parse_quick(text, shell.today.to_datetime(time::local_now().time()));
    let named = quick.project.as_ref().and_then(|name| find_project(shell, name));
    if let (Some(name), None) = (&quick.project, &named) {
        // An unknown project stays in the title, so nothing typed is lost.
        let title = format!("{} @{name}", quick.title);
        return QuickTask { title, ..quick }.into_task(project);
    }
    quick.into_task(named.or(project))
}

pub fn find_project(shell: &Shell, name: &str) -> Option<Of> {
    let plain = |s: &str| s.to_lowercase().replace([' ', '-', '_'], "");
    let wanted = plain(name);
    let open = || shell.ws.projects.items().iter().filter(|p| !p.archived);
    open()
        .find(|p| plain(&p.name) == wanted)
        .or_else(|| open().find(|p| plain(&p.name).starts_with(&wanted)))
        .map(|p| p.id.clone())
}

/// What a typed task will become, in words, for the line under the field.
pub fn describe(shell: &Shell, task: &Task) -> String {
    let mut parts = Vec::new();
    parts.push(match (task.day(), shell.ws.project(task.project.as_ref())) {
        (Some(date), Some(project)) => {
            format!("{}, {}", time::friendly_date(date, shell.today), named(&project.name))
        }
        (Some(date), None) => time::friendly_date(date, shell.today),
        (None, _) if task.is_someday() => "Someday".into(),
        (None, Some(project)) => named(&project.name).into(),
        (None, None) => "Inbox".into(),
    });
    if task.priority != Priority::None {
        parts.push(format!("{} priority", task.priority.label()));
    }
    parts.extend(task.tags.iter().map(|t| format!("#{t}")));
    parts.join("  ·  ")
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Task,
    Event,
    Note,
}

const WIDTH: f32 = 560.0;

/// The small sheet for writing something down from anywhere.
#[derive(Default)]
pub struct Capture {
    open: bool,
    kind: Kind,
    text: String,
    fresh: bool,
}

impl Capture {
    /// Opens with what was typed but not added yet, also before the app was closed.
    pub fn open(&mut self, shell: &Shell) {
        (self.open, self.fresh) = (true, true);
        if self.text.is_empty() {
            self.text = shell.ws.typed("capture").into();
            if self.text.contains('\n') {
                self.kind = Kind::Note;
            }
        }
    }

    pub fn show(&mut self, shell: &mut Shell) {
        if !self.open {
            return;
        }
        let ctx = shell.ctx.clone();
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        if self.kind != Kind::Note {
            done |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }
        ask(&ctx);
        let (id, window) = (Id::unique(("dialog", egui::util::hash("capture"))), ctx.content_rect().size());
        let above = (window.y * 0.12).clamp(16.0, 120.0).round();
        let area = Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, above));
        let modal = Modal::new(id).area(area).frame(Frame::NONE).backdrop_color(theme().scrim);
        let mut cancel = false;
        let shown = modal.show(&ctx, |ui| {
            appear(ui, id);
            raised_frame(ui, Margin::ZERO, 14, Level::Three, |ui| {
                ui.set_width(WIDTH.min(window.x - 32.0));
                let room = (window.y - above - 18.0).max(80.0);
                let body = ScrollArea::vertical().id_salt("capture").max_height(room).min_scrolled_height(room);
                body.show(ui, |ui| {
                    Frame::new().inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
                        self.sheet(ui, shell, &mut done, &mut cancel);
                    });
                });
            });
        });
        let open = !shown.should_close();
        if done && !self.text.trim().is_empty() {
            let text = std::mem::take(&mut self.text);
            match self.kind {
                Kind::Task => add_task(shell, &text, None),
                Kind::Event => add_event(shell, &text),
                Kind::Note => {
                    let target = add_note(shell, &text);
                    shell.toasts.offer("Note saved", "Open", Cmd::Open(target));
                }
            }
            self.close(&ctx);
        } else if !open || cancel {
            self.close(&ctx);
        }
        shell.ws.set_typed("capture", &self.text);
    }

    fn sheet(&mut self, ui: &mut Ui, shell: &Shell, done: &mut bool, cancel: &mut bool) {
        let ctx = ui.ctx().clone();
        let mut switched = false;
        ui.horizontal(|ui| {
            let kinds = [(Kind::Task, "Task"), (Kind::Event, "Event"), (Kind::Note, "Note")];
            switched = segmented(ui, &mut self.kind, &kinds);
            switched |= ui.rect_contains_pointer(ui.min_rect()) && ui.input(|i| i.pointer.primary_clicked());
            right(ui, |ui| *cancel = IconBtn::new("close", "Cancel").show(ui).clicked());
        });
        ui.add_space(12.0);
        let hint = match self.kind {
            Kind::Task => "Call the plumber friday !high #home",
            Kind::Event => "Dentist friday 14:00 45m",
            Kind::Note => "Write it down",
        };
        let marks = match self.kind {
            Kind::Task => quick_marks(shell, &self.text),
            Kind::Event => event_marks(shell, &self.text),
            Kind::Note => Vec::new(),
        };
        let rows = if self.kind == Kind::Note { 5 } else { 2 };
        let field = Field::new("capture", hint).name("What to remember").rows(rows).size(18.0).bare().marks(marks);
        let id = field.id();
        // The field scrolls inside, so that the sheet keeps its height.
        let height = rows as f32 * 26.0;
        ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
            ui.set_min_height(height);
            ScrollArea::vertical().id_salt("what").max_height(height).min_scrolled_height(height).show(ui, |ui| {
                field.show(ui, &mut self.text);
            });
        });
        if std::mem::take(&mut self.fresh) {
            focus(&ctx, id, &self.text);
        } else if switched {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        ui.add_space(8.0);
        self.facts(ui, shell);
        ui.add_space(12.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
            let label = match self.kind {
                Kind::Task => "Add task",
                Kind::Event => "Add event",
                Kind::Note => "Save note",
            };
            *done |= Btn::primary(label).enabled(!self.text.trim().is_empty()).show(ui).clicked();
            if ui.available_width() > 180.0 {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    keycaps(ui, if self.kind == Kind::Note { "Ctrl Enter" } else { "Enter" });
                    Txt::detail(if self.kind == Kind::Note { "Save" } else { "Add" }).muted().show(ui);
                });
            }
        });
    }

    /// What was understood, always one line of the same height.
    fn facts(&self, ui: &mut Ui, shell: &Shell) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::hover());
        let layout = Layout::left_to_right(Align::Center);
        let mut line = ui.new_child(UiBuilder::new().id_salt("facts").max_rect(rect).layout(layout));
        line.set_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
        let help = match self.kind {
            Kind::Note => "The first line becomes the title.",
            Kind::Task if self.text.trim().is_empty() => "Add a day, a time, !high, #home or @garden.",
            Kind::Event if self.text.trim().is_empty() => "Add a day, a time and a length, such as 45m.",
            _ => "",
        };
        if !help.is_empty() {
            Txt::detail(help).muted().one_line().show(&mut line);
        } else if self.kind == Kind::Task {
            let task = read_task(shell, &self.text, None);
            let words = describe(shell, &task);
            let spoken = line.interact(rect, Id::unique("what it will be"), egui::Sense::hover());
            spoken.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &words));
            task_facts(&mut line, shell, &task);
        } else {
            let event = read_event(shell, &self.text);
            let day = time::friendly_date(event.when.first_date(), shell.today);
            fact(&mut line, "calendar", "Date", &day);
            if let When::Time { start, end, .. } = &event.when {
                let clock = |at: &jiff::civil::DateTime| clock_text(at.time(), shell.config.twelve_hour);
                fact(&mut line, "clock", "Hours", &format!("{} to {}", clock(start), clock(end)));
            }
            if let Some(project) = shell.ws.project(event.project.as_ref()) {
                fact(&mut line, "projects", "Project", named(&project.name));
            }
        }
    }

    fn close(&mut self, ctx: &egui::Context) {
        self.open = false;
        crate::kit::disappear(ctx, Id::unique(("dialog", egui::util::hash("capture"))));
    }
}

fn fact(ui: &mut Ui, icon: &'static str, name: &str, value: &str) {
    // The words can be changed where they were typed.
    ui.spacing_mut().item_spacing.x = 6.0;
    let words = Txt::new(value).size(13.0).one_line().galley(ui, 200.0);
    if ui.available_width() < words.size().x + 38.0 {
        return;
    }
    let (rect, response) = ui.allocate_exact_size(vec2(words.size().x + 38.0, 28.0), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name}, {value}")));
    let t = theme();
    let line = egui::Stroke::new(1.0, t.line_strong);
    ui.painter().rect_stroke(rect, 7, line, egui::StrokeKind::Inside);
    crate::icons::paint(ui.painter(), icon, rect.left_center() + vec2(16.0, 0.0), 14.0, t.muted, false);
    ui.painter().galley(rect.left_center() + vec2(29.0, -words.size().y / 2.0), words, t.text);
}

fn task_facts(ui: &mut Ui, shell: &Shell, task: &Task) {
    let day = match task.start {
        Some(day) => time::friendly_date(day, shell.today),
        None if task.is_someday() => "Someday".into(),
        None if task.due.is_none() && task.project.is_none() => "Inbox".into(),
        None => String::new(),
    };
    if !day.is_empty() {
        fact(ui, if day == "Inbox" { "inbox" } else { "calendar" }, "Start", &day);
    }
    if let Some(at) = task.at() {
        fact(ui, "clock", "Time", &clock_text(at, shell.config.twelve_hour));
    } else if task.evening.get() == Some(&true) {
        fact(ui, "moon", "Time", "This evening");
    }
    if let Some(minutes) = task.minutes.get() {
        fact(ui, "timer", "Length", &length_text(*minutes));
    }
    if let Some(due) = task.due {
        fact(ui, "calendar", "Date", &format!("Due {}", crate::parts::day_in_text(due, shell.today)));
    }
    if task.priority != Priority::None {
        fact(ui, "flag", "Priority", task.priority.label());
    }
    if let Some(project) = shell.ws.project(task.project.as_ref()) {
        fact(ui, "projects", "Project", named(&project.name));
    }
    for tag in &task.tags {
        fact(ui, "tag", "Tag", &format!("#{tag}"));
    }
}

/// Makes a note whose title is the first line of `text`.
pub fn add_note(shell: &mut Shell, text: &str) -> Ref {
    let (first, rest) = text.trim().split_once('\n').unwrap_or((text.trim(), ""));
    let title = core_model::markdown::plain_line(first);
    let id = shell.ws.pages.create(Shelf::Notes, "", &title, rest.trim_start());
    Ref::new(RefKind::Note, id)
}
