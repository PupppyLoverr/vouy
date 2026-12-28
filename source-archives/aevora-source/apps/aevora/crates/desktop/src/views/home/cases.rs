//! What the tests of the whole window look at here.

use crate::App;
use crate::route::Route;
use crate::shell::Shell;
use crate::views::cases::Case;
use core_model::calendar::{Event, When};
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::tasks::{Priority, State, Subtask, Task};
use core_model::{Id, Ref, RefKind, Workspace, time};
use eframe::egui::Modifiers;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use jiff::civil::time as clock;

type Window = Harness<'static, App>;

/// A day of a small studio.
pub fn a_day(ws: &mut Workspace) {
    let today = time::today();
    let on = |days: i64| time::add_days(today, days);
    let mut project = |name: &str, tint| ws.put("Add project", Project::new(name, tint));
    let cards = project("Spring cards", Tint::Pink);
    let garden = project("Garden plan", Tint::Green);
    let studio = project("Studio move", Tint::Blue);
    let site = project("Website", Tint::Purple);
    let mut add = |title: &str, project: &Id, change: &dyn Fn(&mut Task)| {
        let mut task = Task { project: Some(project.clone()), ..Task::new(title) };
        change(&mut task);
        ws.put("Add task", task)
    };
    add("Send the signed lease back", &studio, &|t| {
        t.due = Some(on(-2));
        t.priority = Priority::High;
        t.set_minutes(Some(10));
    });
    let proofs = add("Check the proofs from the printer", &cards, &|t| {
        t.plan(Some(today), Some(clock(11, 30, 0, 0)));
        t.set_minutes(Some(45));
        t.set_state(State::Doing);
        t.tags = vec!["print".into()];
        t.description = "Compare with the swatch by daylight. The green must be darker than the last time.".into();
        let steps =
            ["Color of the hare", "Edges of the plate", "Text on the back", "Folding line", "Call back before one"];
        t.subtasks = steps.map(Subtask::new).into();
        t.subtasks.iter_mut().take(2).for_each(|s| s.done = true);
        t.created = time::now().checked_sub(jiff::Span::new().hours(50)).unwrap();
    });
    add("Set the inside text of the hare card", &cards, &|t| {
        t.plan(Some(today), Some(clock(14, 0, 0, 0)));
        t.set_minutes(Some(90));
    });
    add("Ask Ines which beds stay for winter", &garden, &|t| {
        t.plan(Some(today), None);
        t.set_minutes(Some(10));
        t.description = "The long one, or both.".into();
    });
    add("Renew the web address", &site, &|t| {
        t.plan(Some(today), None);
        t.set_minutes(Some(15));
        t.priority = Priority::Medium;
    });
    add("Read the lease again before signing the annex", &studio, &|t| {
        t.plan(Some(today), Some(clock(19, 30, 0, 0)));
        t.set_minutes(Some(30));
    });
    add("Water the seedlings", &garden, &|t| {
        t.plan_evening(today);
        t.set_minutes(Some(5));
    });
    for title in ["Order the envelopes", "Print the labels", "Close the old account"] {
        add(title, &cards, &|t| {
            t.plan(Some(today), None);
            t.done = Some(time::now());
        });
    }
    add("Fold the first cards", &cards, &|t| {
        t.plan(Some(on(1)), Some(clock(10, 0, 0, 0)));
        t.set_minutes(Some(60));
    });
    add("Pay the studio rent", &studio, &|t| t.due = Some(on(1)));
    add("Try the new ink", &cards, &|t| t.plan(Some(on(-1)), None));

    let page = ws.pages.create(Shelf::Notes, "", "Print notes", "Two papers, and a darker green.\n");
    let zone = time::zone_name(&time::local_zone());
    let mut event = |title: &str, day, from: (i8, i8), to: (i8, i8), color, location: &str, words: &str| {
        let at = |(hour, minute): (i8, i8)| on(day).at(hour, minute, 0, 0);
        let event = Event::new(title, When::Time { start: at(from), end: at(to), zone: zone.clone() });
        ws.put("Add event", Event { color, location: location.into(), description: words.into(), ..event })
    };
    event("Standup", 0, (9, 0), (9, 30), Tint::Purple, "", "");
    let link = "The call is at https://meet.example/lease.";
    event("Call with the landlord", 0, (10, 30), (11, 30), Tint::Blue, "", link);
    event("Lunch with Noor", 0, (12, 30), (13, 30), Tint::Orange, "Kanaal 12", "");
    event("Garden visit with Ines", 0, (16, 0), (17, 0), Tint::Green, "", "");
    let approval = event("Print approval", 2, (11, 0), (12, 0), Tint::Pink, "", "");
    ws.change::<Task>("Link", &proofs, |t| {
        t.links = vec![Ref::new(RefKind::Note, page), Ref::new(RefKind::Event, approval)];
    });
    ws.pages.create_journal(today, "Slept badly, clear head after the walk. The proofs came early.\n");
}

fn fill(window: &mut Window) {
    a_day(&mut window.state_mut().shell.ws);
    window.run_steps(4);
}

fn row(window: &mut Window, title: &str, modifiers: Modifiers) {
    window.get_by_role_and_label(eframe::egui::accesskit::Role::ListItem, title).click_modifiers(modifiers);
    window.run_steps(3);
}

fn today(_: &Shell) -> Route {
    Route::Home(None)
}

pub fn cases() -> Vec<Case> {
    let case = |name, route, act| Case { name, route, act, reach: true, look: true };
    vec![
        case("today", today, fill),
        case("today-typed", today, |window| {
            fill(window);
            window.key_press(eframe::egui::Key::N);
            window.run_steps(3);
            window.event(eframe::egui::Event::Text("Call the printer 14:00 30m !high @spring #print".into()));
            window.run_steps(3);
        }),
        case("today-picked", today, |window| {
            fill(window);
            row(window, "Set the inside text of the hare card", Modifiers::COMMAND);
            row(window, "Check the proofs from the printer", Modifiers::SHIFT);
        }),
        case("task-details", today, |window| {
            fill(window);
            row(window, "Check the proofs from the printer", Modifiers::NONE);
        }),
        case("another-day", |shell| Route::Home(Some(time::add_days(shell.today, 1))), fill),
    ]
}
