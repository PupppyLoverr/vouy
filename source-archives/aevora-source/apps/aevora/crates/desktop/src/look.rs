//! Draws whole pages, for a person to look at. Nothing is checked here: run it
//! by its name, `cargo test -p desktop -- --ignored looks_of`, and open
//! `target/shots`. `LOOK=tasks,home` draws only the names that begin so.
use crate::app::App;
use crate::route::{Part, Place, ProjectTab, Route};
use crate::shell::Cmd;
use crate::testing::{app_with, shot};
use core_model::calendar::{Event, When};
use core_model::config::{Config, ThemeChoice};
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::tasks::{Priority, Subtask, Task, TaskView};
use core_model::{Ref, RefKind, Workspace, time};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn fill(ws: &mut Workspace) {
    let today = time::today();
    let on = |days: i64| time::add_days(today, days);
    let mut projects = Vec::new();
    for (name, color, done, open) in [
        ("Garden plan", Tint::Green, 5, 2),
        ("Spring cards", Tint::Orange, 7, 3),
        ("Studio move", Tint::Purple, 0, 4),
        ("New idea", Tint::Blue, 0, 0),
    ] {
        let id = ws.put("Add project", Project::new(name, color));
        for n in 0..done + open {
            let task = Task::new(format!("{name} step {}", n + 1));
            ws.put("Add task", Task { project: Some(id.clone()), done: (n < done).then(time::now), ..task });
        }
        projects.push(id);
    }
    let subtask = |title: &str, done| Subtask { done, ..Subtask::new(title) };
    for (title, due, priority, project, subtasks) in [
        ("Ask about the greenhouse key", on(-1), Priority::None, 0, vec![]),
        ("Choose the envelope colour", on(0), Priority::High, 1, vec![]),
        ("Draw the beds to scale", on(0), Priority::Medium, 0, vec![subtask("Measure", true), subtask("Draw", false)]),
        ("Send the proof to the printer", on(0), Priority::None, 1, vec![]),
        ("Water the seedlings", on(0), Priority::Low, 0, vec![]),
        ("Book the van", on(1), Priority::None, 2, vec![]),
    ] {
        let project = Some(projects[project].clone());
        ws.put("Add task", Task { due: Some(due), priority, project, subtasks, ..Task::new(title) });
    }
    let zone = time::zone_name(&time::local_zone());
    for (title, day, from, to, color, location) in [
        ("Open the studio", 0, (8, 30), (9, 30), Tint::Yellow, ""),
        ("Proof check", 0, (11, 0), (12, 15), Tint::Orange, "Print room"),
        ("Plant the raised beds", 0, (13, 30), (15, 15), Tint::Green, "Community garden"),
        ("Call the nursery", 0, (16, 30), (17, 0), Tint::Blue, ""),
        ("Planting workshop", 1, (10, 0), (12, 0), Tint::Green, "Community garden"),
        ("Pack the first orders", 1, (14, 0), (15, 30), Tint::Orange, "Print room"),
        ("Dinner", 3, (19, 0), (21, 0), Tint::Pink, ""),
    ] {
        let at = |(hour, minute): (i8, i8)| on(day).at(hour, minute, 0, 0);
        let event = Event::new(title, When::Time { start: at(from), end: at(to), zone: zone.clone() });
        ws.put("Add event", Event { color, location: location.into(), ..event });
    }
    let words = "Three beds along the south wall. The long one gets sun from ten until four.\n\n## Soil\n\n- Compost\n";
    ws.pages.create(Shelf::Notes, "", "Bed layout", words);
    let list = "- [x] Spring, front and back\n- [ ] Thank you, short one\n- [ ] Open studios invitation\n";
    let id = ws.pages.create(Shelf::Notes, "", "Card texts", list);
    ws.pages.edit(&id, |p| p.pinned = true);
    ws.pages.create(Shelf::Documents, "", "Community garden rules", "Water early. Close the gate.");
    crate::samples::add(ws);
}

fn open(name: &str, size: [f32; 2], theme: ThemeChoice) -> Harness<'static, App> {
    let mut harness = app_with(name, size, Config { theme, ..Config::default() }, fill);
    harness.run_steps(3);
    harness
}

fn both(name: &str, size: [f32; 2], mut act: impl FnMut(&mut Harness<'static, App>)) {
    if let Ok(wanted) = std::env::var("LOOK")
        && !wanted.split(',').any(|start| name.trim_start_matches("case-").starts_with(start))
    {
        return;
    }
    for (theme, suffix) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
        let mut harness = open(&format!("look-{name}-{suffix}"), size, theme);
        act(&mut harness);
        harness.run_steps(3);
        shot(&mut harness, &format!("look-{name}-{suffix}"));
    }
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_every_case() {
    for case in crate::views::cases::all().into_iter().filter(|case| case.look) {
        for (size, end) in [(LARGE, ""), ([760.0, 800.0], "-760"), ([480.0, 800.0], "-480")] {
            both(&format!("case-{}{end}", case.name), size, |h| {
                let route = (case.route)(&h.state().shell);
                run(h, Cmd::Go(route));
                (case.act)(h);
            });
        }
        both(&format!("case-{}-zoom", case.name), LARGE, |h| {
            h.state_mut().shell.config.zoom = 1.5;
            h.state_mut().shell.restyle = true;
            h.run_steps(3);
            let route = (case.route)(&h.state().shell);
            run(h, Cmd::Go(route));
            (case.act)(h);
        });
    }
}

const LARGE: [f32; 2] = [1440.0, 900.0];

fn run(harness: &mut Harness<'static, App>, cmd: Cmd) {
    harness.state_mut().shell.run(cmd);
    harness.run_steps(3);
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_the_frame() {
    both("home", LARGE, |_| {});
    for (name, size) in [
        ("home-1180", [1180.0, 760.0]),
        ("home-900", [900.0, 700.0]),
        ("home-760", [760.0, 900.0]),
        ("home-480", [480.0, 800.0]),
        ("home-320", [320.0, 240.0]),
    ] {
        both(name, size, |_| {});
    }
    both("scrolled", [900.0, 700.0], |h| {
        h.hover_at(egui::pos2(600.0, 400.0));
        for _ in 0..4 {
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -40.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Trackpad,
                modifiers: egui::Modifiers::NONE,
            });
            h.run_steps(3);
        }
    });
    both("over", [480.0, 800.0], |h| h.get_by_label("Show the sidebar").click());
    both("tasks", LARGE, |h| run(h, Cmd::Go(Route::Tasks(TaskView::Today))));
    both("inspector", LARGE, |h| {
        run(h, Cmd::Go(Route::Tasks(TaskView::Today)));
        let task = h.state().shell.ws.tasks.items().iter().find(|t| t.title.starts_with("Draw")).unwrap().id.clone();
        run(h, Cmd::Open(Ref::new(RefKind::Task, task)));
    });
    both("empty", LARGE, |h| run(h, Cmd::Go(Route::Tasks(TaskView::Tag("none".into())))));
    both("menu", LARGE, |h| h.get_by_label("New").click());
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_every_view() {
    for (name, route) in [
        ("calendar", Route::Calendar),
        ("notes", Route::Shelf(Shelf::Notes, Place::All)),
        ("canvases", Route::Canvases),
        ("projects", Route::Projects),
        ("search", Route::Search),
        ("trash", Route::Trash),
        ("settings", Route::Settings(Part::General)),
    ] {
        both(name, LARGE, |h| run(h, Cmd::Go(route.clone())));
    }
    both("project", LARGE, |h| {
        let id = h.state().shell.ws.projects.items()[0].id.clone();
        run(h, Cmd::Go(Route::Project(id, ProjectTab::Overview)));
    });
    both("page", LARGE, |h| {
        let id = h.state().shell.ws.pages.iter().next().unwrap().id.clone();
        run(h, Cmd::Go(Route::Page(id)));
    });
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_what_lies_over_the_page() {
    both("capture", LARGE, |h| {
        run(h, Cmd::Capture);
        h.get_by_label("What to remember").type_text("Call the plumber friday !high #home @garden");
    });
    both("shortcuts", LARGE, |h| run(h, Cmd::Shortcuts));
    both("palette", LARGE, |h| run(h, Cmd::Palette));
    both("toasts", LARGE, |h| {
        h.state_mut().shell.toasts.info("Saved.");
        h.state_mut().shell.toasts.error("The file could not be read.");
        h.state_mut().shell.toasts.offer("Task completed", "Undo", Cmd::Undo);
    });
}
