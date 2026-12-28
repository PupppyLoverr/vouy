//! One part of the calendar alone in a window, for tests.

use super::{DayPanel, MonthOf, Side};
use crate::files::Files;
use crate::shell::{Cmd, Shell};
use crate::testing::{Raster, shot};
use crate::theme::{self, theme};
use crate::{fonts, kit};
use core_model::calendar::{Event, Reminder, When};
use core_model::config::{Config, ThemeChoice};
use core_model::projects::{Project, Tint};
use core_model::store::Writer;
use core_model::tasks::{Priority, Task};
use core_model::time::{self, add_days};
use core_model::{Id, RefKind, Workspace};
use eframe::egui;
use egui::{Key, Modifiers, PointerButton, Pos2, Rect, Role, UiBuilder};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use jiff::civil::{Date, Time};

pub enum Part {
    Side,
    Day(Box<DayPanel>, Date),
    Month(Box<MonthOf>, Id),
}

pub struct Stage {
    kept: Option<(Workspace, Config)>,
    pub shell: Option<Shell>,
    part: Part,
    /// What was asked of the app.
    pub asked: Vec<Cmd>,
    now: Option<Time>,
}

pub type Window = Harness<'static, Stage>;

/// Shows `part` in a window of `size`, at `now` of today.
pub fn stage(name: &str, size: [f32; 2], choice: ThemeChoice, now: Option<Time>, part: Part, ws: Workspace) -> Window {
    let config = Config { theme: choice, reduce_motion: true, ..Config::default() };
    let path = core_model::fsx::scratch(&format!("{name}-config")).join("config.json");
    let app = move |ui: &mut egui::Ui, stage: &mut Stage| {
        let ctx = ui.ctx().clone();
        if let Some((ws, config)) = stage.kept.take() {
            fonts::install(&ctx);
            let wanted = theme::choose(&ctx, config.theme);
            theme::apply(&ctx, wanted, true);
            stage.shell = Some(Shell::new(ctx.clone(), ws, config, path.clone(), Files::default()));
        }
        let Some(shell) = &mut stage.shell else { return };
        if let Some(now) = stage.now {
            shell.now = time::local_zone().to_zoned_datetime(shell.today.to_datetime(now)).unwrap().timestamp();
        }
        let whole = ctx.content_rect();
        let fill = if matches!(stage.part, Part::Side) { theme().sidebar } else { theme().canvas };
        ui.painter().rect_filled(whole, 0, fill);
        let mut own = ui.new_child(UiBuilder::new().max_rect(whole));
        match &mut stage.part {
            Part::Side => Side::show(&mut own, shell),
            Part::Day(panel, day) => panel.show(&mut own, shell, *day),
            Part::Month(month, project) => month.show(&mut own, shell, project),
        }
        kit::drag::paint_copy(&ctx);
        for cmd in shell.take_commands() {
            if let Cmd::Open(target) = &cmd {
                shell.peek = Some(target.clone());
            }
            stage.asked.push(cmd);
        }
    };
    let state = Stage { kept: Some((ws, config)), shell: None, part, asked: Vec::new(), now };
    let mut harness = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(1.5)
        .with_max_steps(12)
        .renderer(Raster::default())
        .build_ui_state(app, state);
    harness.run_steps(4);
    harness
}

pub fn workspace(name: &str) -> Workspace {
    Workspace::open(&core_model::fsx::scratch(name).join("workspace"), Writer::inline()).unwrap()
}

pub fn hours(day: Date, from: (i8, i8), minutes: i64) -> When {
    let start = day.at(from.0, from.1, 0, 0);
    let end = start.checked_add(jiff::Span::new().minutes(minutes)).unwrap();
    When::Time { start, end, zone: time::zone_name(&time::local_zone()) }
}

pub fn clock(hour: i8, minute: i8) -> Time {
    jiff::civil::time(hour, minute, 0, 0)
}

/// The days of somebody who prints cards, moves and has a garden.
pub fn fill(ws: &mut Workspace) -> [Id; 4] {
    let today = time::today();
    let day = |n: i64| add_days(today, n);
    let projects = [
        ("Spring cards", Tint::Pink),
        ("Garden plan", Tint::Green),
        ("Studio move", Tint::Blue),
        ("Website", Tint::Purple),
    ]
    .map(|(name, tint)| ws.put("Add", Project::new(name, tint)));
    for (title, project, start, at, minutes, priority) in [
        ("Check the proofs", Some(0), Some(0), Some((11, 30)), Some(45), Priority::Medium),
        ("Set the inside text of the hare card", Some(0), Some(0), Some((14, 0)), Some(90), Priority::None),
        ("Photograph the cards", Some(0), None, None, Some(90), Priority::None),
        ("Write to the framer", Some(0), None, None, Some(10), Priority::None),
        ("Ask Ines which beds stay for winter", Some(1), Some(0), None, Some(10), Priority::None),
        ("Compare seed prices", Some(1), None, None, Some(30), Priority::None),
        ("Sharpen the shears", Some(1), None, None, None, Priority::None),
        ("Book a van", Some(2), Some(2), None, Some(20), Priority::High),
        ("Read the lease again before signing", Some(2), Some(0), Some((19, 30)), Some(30), Priority::None),
        ("Write the about page", Some(3), Some(2), Some((15, 0)), Some(120), Priority::None),
        ("Footer links", Some(3), None, None, Some(15), Priority::None),
        ("Renew the library card", None, None, None, None, Priority::None),
        ("Call the dentist", None, Some(1), None, Some(5), Priority::None),
    ] {
        let mut task = Task::new(title);
        task.project = project.map(|i: usize| projects[i].clone());
        task.plan(start.map(day), at.map(|(h, m)| clock(h, m)));
        task.set_minutes(minutes);
        task.priority = priority;
        // The days of the month also show what is due.
        task.due = at.and(start).map(day);
        ws.put("Add", task);
    }
    let late =
        Task { due: Some(day(-2)), project: Some(projects[2].clone()), ..Task::new("Send the signed lease back") };
    ws.put("Add", late);
    let done = Task { done: Some(time::now()), project: Some(projects[0].clone()), ..Task::new("Choose the paper") };
    ws.put("Add", Task { start: Some(day(-1)), ..done });
    for (title, n, from, minutes, tint, place, project) in [
        ("Standup", 0, (9, 0), 30, Tint::Purple, "", Some(3)),
        ("Call with the landlord", 0, (10, 30), 60, Tint::Blue, "https://meet.example.org/lease", Some(2)),
        ("Lunch with Noor", 0, (12, 30), 60, Tint::Orange, "Kanaal 12", None),
        ("Garden visit with Ines", 0, (16, 0), 60, Tint::Green, "", Some(1)),
        ("Standup", 1, (9, 0), 30, Tint::Purple, "", Some(3)),
        ("Talk: folding by hand", 1, (10, 0), 150, Tint::Teal, "Hall 2", Some(0)),
        ("Print approval", 2, (11, 0), 60, Tint::Pink, "", Some(0)),
        ("Bank", 2, (11, 30), 60, Tint::Yellow, "", None),
        ("Dinner at Samir's", 2, (19, 0), 120, Tint::Orange, "", None),
        ("Accountant", -1, (15, 0), 60, Tint::Yellow, "", None),
        ("Choir", -1, (18, 0), 90, Tint::Teal, "", None),
        ("Website review", -2, (14, 0), 45, Tint::Purple, "", Some(3)),
        ("Seed swap", -8, (18, 0), 60, Tint::Green, "", Some(1)),
        ("Hosting", -6, (11, 0), 30, Tint::Purple, "", Some(3)),
    ] {
        let mut event = Event::new(title, hours(day(n), from, minutes));
        (event.color, event.location) = (tint, place.into());
        event.project = project.map(|i: usize| projects[i].clone());
        if title == "Print approval" {
            event.reminders = vec![Reminder(10)];
        }
        ws.put("Add", event);
    }
    let fair = Event { color: Tint::Teal, ..Event::new("Paper fair", When::Day { first: day(1), last: day(2) }) };
    ws.put("Add", Event { project: Some(projects[0].clone()), ..fair });
    projects
}

pub fn shell(harness: &mut Window) -> &mut Shell {
    harness.state_mut().shell.as_mut().unwrap()
}

pub fn task(harness: &Window, title: &str) -> Task {
    let tasks = harness.state().shell.as_ref().unwrap().ws.tasks.items();
    tasks.iter().find(|t| t.title == title).cloned().unwrap()
}

pub fn point(harness: &mut Window, at: Pos2) {
    harness.event(egui::Event::PointerMoved(at));
    harness.run_steps(2);
}

pub fn button(harness: &mut Window, pos: Pos2, pressed: bool) {
    let button = PointerButton::Primary;
    harness.event(egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE });
    harness.run_steps(2);
}

/// Pulls from one point to another and holds it there.
pub fn pull(harness: &mut Window, from: Pos2, to: Pos2) {
    point(harness, from);
    button(harness, from, true);
    point(harness, from + (to - from) * 0.5);
    point(harness, to);
}

pub fn press(harness: &mut Window, key: Key) {
    harness.key_press(key);
    harness.run_steps(3);
}

pub fn choose(harness: &mut Window, role: Role, label: &str) {
    harness.get_by_role_and_label(role, label).click();
    harness.run_steps(4);
}

pub fn rect(harness: &Window, role: Role, starts: &str) -> Rect {
    let mut found = harness.query_all(By::new().role(role).label_contains(starts));
    found.next().unwrap_or_else(|| panic!("no {starts}")).rect()
}

pub fn says(harness: &Window, words: &str) -> bool {
    harness.query_all(By::new().label_contains(words)).next().is_some()
}

/// Draws a part in both themes.
pub fn both(name: &str, size: [f32; 2], part: impl Fn(&[Id; 4]) -> Part, act: impl Fn(&mut Window)) {
    for (choice, suffix) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
        let name = format!("c2-{name}-{suffix}");
        let mut ws = workspace(&name);
        let projects = fill(&mut ws);
        let mut harness = stage(&name, size, choice, Some(clock(10, 42)), part(&projects), ws);
        act(&mut harness);
        shot(&mut harness, &name);
    }
}

pub fn is_open(harness: &Window, kind: RefKind) -> bool {
    harness.state().shell.as_ref().unwrap().peek.as_ref().is_some_and(|p| p.kind == kind)
}
