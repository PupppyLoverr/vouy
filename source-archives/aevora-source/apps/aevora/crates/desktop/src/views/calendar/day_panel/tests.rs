use super::*;
use crate::views::calendar::stage::{self, Part, both, button, clock as at, pull, rect, says, stage};
use core_model::config::ThemeChoice;
use egui_kittest::kittest::Queryable;

const SIZE: [f32; 2] = [320.0, 852.0];

fn panel(name: &str, now: (i8, i8)) -> stage::Window {
    let mut ws = stage::workspace(name);
    stage::fill(&mut ws);
    // A task without an hour, with and without a length.
    let part = Part::Day(Box::default(), time::today());
    stage(name, SIZE, ThemeChoice::Light, Some(at(now.0, now.1)), part, ws)
}

/// Where a minute of the day is on the screen, by the line of an event.
fn place(harness: &stage::Window, hour: f32) -> Pos2 {
    let lunch = rect(harness, Role::Button, "Lunch with Noor, 12:30");
    pos2(200.0, lunch.min.y - 1.0 + (hour - 12.5) * HOURS[1])
}

#[test]
fn the_day_says_what_is_free() {
    let harness = panel("panel-free", (10, 42));
    // 10:42 to 18:00, without the call, the proofs, lunch, the text and the visit.
    assert_eq!(free_text(135), "2 h 15 min free");
    let shell = harness.state().shell.as_ref().unwrap();
    let day = planned(shell, time::today());
    assert_eq!(free_minutes(shell, time::today(), &day), Some(15 + 30 + 30 + 60));
    assert_eq!(free_minutes(shell, add_days(-1), &day), None);
    assert!(says(&harness, "Check the proofs, 11:30 to 12:15, planned task") && says(&harness, "Now, 10:42"));
    let late = panel("panel-over", (20, 0));
    let shell = late.state().shell.as_ref().unwrap();
    assert_eq!(free_minutes(shell, time::today(), &planned(shell, time::today())), None);
}

fn add_days(days: i64) -> Date {
    time::add_days(time::today(), days)
}

#[test]
fn a_task_is_moved_to_another_hour_and_back() {
    let mut harness = panel("panel-task", (10, 42));
    let task = rect(&harness, Role::Button, "Check the proofs, 11:30");
    let (from, to) = (task.min + vec2(60.0, 1.0), place(&harness, 15.75));
    pull(&mut harness, from, pos2(from.x, to.y));
    button(&mut harness, pos2(from.x, to.y), false);
    let moved = stage::task(&harness, "Check the proofs");
    assert_eq!((moved.start, moved.at(), moved.minutes()), (Some(time::today()), Some(at(15, 45)), Some(45)));
    assert!(stage::shell(&mut harness).ws.events.items().iter().all(|e| e.title != "Check the proofs"));
    stage::shell(&mut harness).ws.undo();
    assert_eq!(stage::task(&harness, "Check the proofs").at(), Some(at(11, 30)));
}

#[test]
fn an_event_keeps_its_length_when_it_is_moved() {
    let mut harness = panel("panel-event", (10, 42));
    let from = rect(&harness, Role::Button, "Garden visit with Ines, 16:00").min + vec2(60.0, 20.0);
    let to = place(&harness, 17.5) + vec2(0.0, 20.0);
    pull(&mut harness, from, pos2(from.x, to.y));
    button(&mut harness, pos2(from.x, to.y), false);
    assert!(says(&harness, "Garden visit with Ines, 17:30 to 18:30"));
}

#[test]
fn a_task_without_a_length_takes_what_is_free() {
    let mut harness = panel("panel-drop", (10, 42));
    let id = stage::task(&harness, "Sharpen the shears").id;
    let shell = stage::shell(&mut harness);
    let events = planned(shell, time::today()).list;
    put(shell, drag::Dragged::Tasks(vec![id]), &events, time::today(), 13 * 60 + 30);
    let task = stage::task(&harness, "Sharpen the shears");
    assert_eq!((task.at(), task.minutes()), (Some(at(13, 30)), Some(30)));
    assert_eq!(free_length(&events, time::today(), 17 * 60), 60);
}

#[test]
fn the_hours_grow_and_stay_so() {
    let mut harness = panel("panel-zoom", (10, 42));
    let high = |h: &stage::Window| rect(h, Role::Button, "Garden visit with Ines").height();
    let before = high(&harness);
    stage::choose(&mut harness, Role::Button, "Higher hours");
    assert!(high(&harness) > before + 10.0);
    assert_eq!(stage::shell(&mut harness).ws.state(STATE), Some(&json!({"zoom": 2})));
    stage::choose(&mut harness, Role::Button, "Lower hours");
    assert!((high(&harness) - before).abs() < 1.0);
    harness.get_by_role_and_label(Role::CheckBox, "Done: Check the proofs").click();
    harness.run_steps(3);
    assert!(stage::task(&harness, "Check the proofs").is_done());
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_the_day() {
    let today = |_: &[Id; 4]| Part::Day(Box::default(), time::today());
    both("day", SIZE, today, |_| ());
    both("day-drag", SIZE, today, |harness| {
        let from = rect(harness, Role::Button, "Check the proofs, 11:30").min + vec2(60.0, 6.0);
        let to = place(harness, 17.5);
        pull(harness, from, to);
    });
    both("day-tomorrow", SIZE, |_| Part::Day(Box::default(), add_days(1)), |_| ());
}

fn write(harness: &mut stage::Window, text: &str) {
    harness.run_steps(3);
    harness.event(egui::Event::Text(text.into()));
    harness.run_steps(2);
    stage::press(harness, Key::Enter);
}

#[track_caller]
fn hours_of(harness: &stage::Window, title: &str) -> (jiff::civil::Time, jiff::civil::Time) {
    let events = harness.state().shell.as_ref().unwrap().ws.events.items();
    let titles: Vec<_> = events.iter().map(|e| &e.title).collect();
    let event = events.iter().find(|e| e.title == title).unwrap_or_else(|| panic!("no {title} in {titles:?}"));
    let When::Time { start, end, .. } = &event.when else { panic!("it has hours") };
    assert_eq!(start.date(), time::today());
    (start.time(), end.time())
}

#[test]
fn free_time_takes_something_new() {
    let mut harness = panel("panel-new", (10, 42));
    let (from, to) = (place(&harness, 17.3), place(&harness, 18.4));
    pull(&mut harness, from, to);
    button(&mut harness, to, false);
    assert!(says(&harness, "Title of the event"));
    write(&mut harness, "Tea");
    assert_eq!(hours_of(&harness, "Tea"), (at(17, 15), at(18, 30)));

    let free = place(&harness, 18.7);
    stage::point(&mut harness, free);
    for pressed in [true, false, true, false] {
        let (button, modifiers) = (PointerButton::Primary, egui::Modifiers::NONE);
        harness.input_mut().events.push(egui::Event::PointerButton { pos: free, button, pressed, modifiers });
    }
    write(&mut harness, "Walk 20m");
    assert_eq!(hours_of(&harness, "Walk"), (at(18, 30), at(18, 50)));

    pull(&mut harness, from, to);
    stage::press(&mut harness, Key::Escape);
    button(&mut harness, to, false);
    assert!(!says(&harness, "Title of the event"));
}

#[test]
fn the_day_begins_where_now_can_be_seen() {
    for now in [(6, 28), (10, 42), (22, 30)] {
        let harness = panel(&format!("panel-now-{}", now.0), now);
        let line = rect(&harness, Role::Label, "Now, ");
        assert!((HEAD..SIZE[1] - 20.0).contains(&line.center().y), "{now:?} at {line}");
    }
    let harness = panel("panel-morning", (6, 28));
    let shell = harness.state().shell.as_ref().unwrap();
    let events = planned(shell, time::today()).list;
    assert_eq!(first_minute(shell, time::today(), &events, 800), 5 * 60 + 58);
    assert_eq!(first_minute(shell, add_days(1), &[], 800), 8 * 60);
}

#[test]
fn a_later_event_lies_over_an_earlier_one() {
    let mut ws = stage::workspace("panel-over-it");
    stage::fill(&mut ws);
    let part = Part::Day(Box::default(), add_days(2));
    let harness = stage("panel-over-it", SIZE, ThemeChoice::Light, Some(at(10, 0)), part, ws);
    let (print, bank) = (rect(&harness, Role::Button, "Print approval"), rect(&harness, Role::Button, "Bank"));
    assert!(bank.min.x > print.min.x + 40.0 && bank.max.x == print.max.x && print.intersects(bank));
}
