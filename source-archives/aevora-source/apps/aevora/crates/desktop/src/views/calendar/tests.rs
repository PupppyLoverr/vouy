mod grid;
mod hard;
mod to_place;

use super::{Mode, stage};
use crate::App;
use crate::route::Route;
use crate::shell::Cmd;
use crate::testing::{app_with, open, shot};
use core_model::calendar::{Event, Frequency, Recurrence, Reminder, When, recur};
use core_model::config::{Config, ThemeChoice};
use core_model::projects::{Project, Tint};
use core_model::tasks::{Priority, Task};
use core_model::time::{self, add_days, week_start};
use core_model::{Ref, RefKind, Workspace};
use eframe::egui::accesskit::Role;
use eframe::egui::{
    Event as Input, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, pos2, vec2,
};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use jiff::civil::{Date, DateTime, Weekday};
use std::time::{Duration, Instant};

fn monday() -> Date {
    week_start(time::today(), Weekday::Monday)
}

fn timed(date: Date, from: (i8, i8), minutes: i64) -> When {
    let start = date.at(from.0, from.1, 0, 0);
    let end = start.checked_add(jiff::Span::new().minutes(minutes)).unwrap();
    When::Time { start, end, zone: time::zone_name(&time::local_zone()) }
}

fn colored(title: &str, when: When, color: Tint) -> Event {
    Event { color, ..Event::new(title, when) }
}

/// A week with the things a real one has.
fn full_week(ws: &mut Workspace) {
    let day = |n: i64| add_days(monday(), n);
    let garden = ws.put("Add", Project::new("Garden plan", Tint::Green));
    let mut standup = colored("Standup", timed(day(-14), (9, 0), 20), Tint::Blue);
    standup.repeats = Some(Recurrence {
        weekdays: vec![Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday],
        ..Recurrence::new(Frequency::Weekly)
    });
    standup.reminders = vec![Reminder(5)];
    ws.put("Add", standup);
    let mut workshop = colored("Soil workshop", timed(day(1), (10, 0), 150), Tint::Orange);
    workshop.location = "Community garden".into();
    workshop.project = Some(garden.clone());
    ws.put("Add", workshop);
    for (title, d, from, minutes, color) in [
        ("Call with the nursery", 1, (10, 30), 45, Tint::Teal),
        ("Review the bed layout", 1, (11, 30), 60, Tint::Purple),
        ("Lunch with Mira", 2, (12, 30), 60, Tint::Pink),
        ("Compare drip hoses and order the ones that fit", 2, (14, 0), 90, Tint::Neutral),
        ("Dentist", 3, (8, 15), 45, Tint::Red),
        ("Plan the greenhouse", 3, (13, 0), 120, Tint::Green),
        ("Send the order", 3, (14, 0), 5, Tint::Yellow),
        ("Pick up seeds", 3, (14, 30), 30, Tint::Orange),
        ("Night train to Vienna", 4, (21, 30), 600, Tint::Purple),
        ("Market", 5, (9, 0), 180, Tint::Yellow),
        ("Dinner", 5, (19, 0), 120, Tint::Pink),
        ("Read", 6, (16, 0), 60, Tint::Neutral),
        ("Budget", 9, (15, 0), 60, Tint::Blue),
        ("Interview", 15, (11, 0), 60, Tint::Teal),
    ] {
        ws.put("Add", colored(title, timed(day(d), from, minutes), color));
    }
    for (title, a, b, color) in [
        ("Garden show", 2, 4, Tint::Green),
        ("Anna visits", 5, 9, Tint::Pink),
        ("Rent", 3, 3, Tint::Red),
        ("School holidays", -3, 12, Tint::Neutral),
    ] {
        ws.put("Add", colored(title, When::Day { first: day(a), last: day(b) }, color));
    }
    for (title, d, priority) in [
        ("Order seed potatoes", 1, Priority::High),
        ("Draw the beds to scale", 3, Priority::Medium),
        ("Ask about the greenhouse", 3, Priority::None),
        ("Water the ferns", 4, Priority::Low),
    ] {
        let mut task = Task::new(title);
        (task.due, task.priority, task.project) = (Some(day(d)), priority, Some(garden.clone()));
        ws.put("Add", task);
    }
}

fn calendar(name: &str, size: [f32; 2], config: Config, mode: Mode) -> Harness<'static, App> {
    calendar_with(name, size, config, mode, full_week)
}

fn calendar_with(
    name: &str,
    size: [f32; 2],
    config: Config,
    mode: Mode,
    fill: impl FnOnce(&mut Workspace),
) -> Harness<'static, App> {
    let mut harness = app_with(name, size, config, |ws| {
        fill(ws);
        look_at(ws, mode, time::today());
    });
    harness.state_mut().shell.run(Cmd::Go(Route::Calendar));
    harness.run_steps(4);
    harness
}

fn look_at(ws: &mut Workspace, mode: Mode, date: Date) {
    let (view, date, today) = (mode.name(), date.to_string(), time::today().to_string());
    ws.set_state("calendar", serde_json::json!({ "view": view, "date": date, "on": today, "tasks": true }));
}

const WIDE: [f32; 2] = [1280.0, 800.0];

fn light() -> Config {
    Config { theme: ThemeChoice::Light, ..Config::default() }
}

#[test]
fn every_view_draws() {
    for (mode, name) in Mode::ALL {
        let name = name.to_lowercase();
        let mut harness = calendar(&format!("cal-{name}"), WIDE, Config::default(), mode);
        shot(&mut harness, &format!("cal-{name}"));
        let mut harness = calendar(&format!("cal-{name}-light"), WIDE, light(), mode);
        shot(&mut harness, &format!("cal-{name}-light"));
        let mut harness = calendar(&format!("cal-{name}-narrow"), [480.0, 760.0], Config::default(), mode);
        shot(&mut harness, &format!("cal-{name}-narrow"));
    }
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_the_month_and_the_agenda() {
    for (size, wide) in [([1440.0, 900.0], "1440"), ([760.0, 800.0], "760"), ([480.0, 800.0], "480")] {
        for (mode, of) in [(Mode::Month, "month"), (Mode::Agenda, "agenda"), (Mode::Week, "week")] {
            for (config, ink) in [(light(), "light"), (Config::default(), "dark")] {
                let name = format!("c2-app-{of}-{wide}-{ink}");
                let mut harness = calendar_with(&name, size, config, mode, |ws| _ = stage::fill(ws));
                shot(&mut harness, &name);
            }
        }
    }
}

#[test]
fn it_fits_a_wide_window_and_large_text() {
    for (mode, name) in [(Mode::Week, "week"), (Mode::Month, "month")] {
        let mut harness = calendar(&format!("cal-wide-{name}"), [1600.0, 1000.0], light(), mode);
        shot(&mut harness, &format!("cal-wide-{name}"));
        let config = Config { zoom: 1.5, ..Config::default() };
        let mut harness = calendar(&format!("cal-zoom-{name}"), WIDE, config, mode);
        shot(&mut harness, &format!("cal-zoom-{name}"));
    }
}

#[test]
fn the_inspector_draws() {
    let mut harness = calendar("cal-inspector", WIDE, Config::default(), Mode::Week);
    let id = harness.state().shell.ws.events.items()[0].id.clone();
    harness.state_mut().shell.run(Cmd::Open(Ref::new(RefKind::Event, id)));
    harness.run_steps(4);
    shot(&mut harness, "cal-inspector");
}

// Driving it. All of this happens in a week far enough from today that the
// hours start at the working day.

type Window = Harness<'static, App>;

/// A Wednesday.
fn far() -> Date {
    add_days(monday(), 37)
}

/// A Wednesday with a week on each side of it in the same month.
fn middle() -> Date {
    let fifteenth = far().with().day(15).build().unwrap();
    add_days(week_start(fifteenth, Weekday::Monday), 2)
}

fn far_app(name: &str, mode: Mode, fill: impl FnOnce(&mut Workspace)) -> Window {
    app_at(name, mode, far(), fill)
}

/// The days without the list beside them, which has the same tasks once more.
fn alone() -> Config {
    Config { sidebar_open: false, ..Config::default() }
}

fn app_at(name: &str, mode: Mode, date: Date, fill: impl FnOnce(&mut Workspace)) -> Window {
    let mut harness = app_with(name, WIDE, alone(), |ws| {
        fill(ws);
        look_at(ws, mode, date);
    });
    harness.state_mut().shell.run(Cmd::Go(Route::Calendar));
    harness.run_steps(4);
    harness
}

fn events(harness: &Window) -> Vec<Event> {
    harness.state().shell.ws.events.items().to_vec()
}

fn event(harness: &Window, title: &str) -> Event {
    let found = events(harness).into_iter().find(|e| e.title == title);
    found.unwrap_or_else(|| panic!("no event is called {title}"))
}

fn titles(harness: &Window) -> Vec<String> {
    events(harness).into_iter().map(|e| e.title).collect()
}

/// The middle of a day, at a time. In a month it is the middle of the cell.
fn place(harness: &Window, date: Date, clock: Option<(i8, i8)>) -> Pos2 {
    let start = date.strftime("%A %-d %B, ").to_string();
    let day = harness.get_by(|n| n.role() == Role::Group && n.label().is_some_and(|l| l.starts_with(&start)));
    let rect = day.rect();
    match clock {
        Some((hour, minute)) => {
            let part = (f32::from(hour) * 60.0 + f32::from(minute)) / 1440.0;
            pos2(rect.center().x, rect.min.y + rect.height() * part)
        }
        None => rect.center() + vec2(0.0, 24.0),
    }
}

fn click(harness: &mut Window, at: Pos2) {
    harness.hover_at(at);
    harness.run_steps(1);
    for pressed in [true, false] {
        harness.event(Input::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.run_steps(1);
    }
    harness.run_steps(2);
}

/// Holds the button and moves on, without letting go.
fn hold(harness: &mut Window, from: Pos2, to: Pos2) {
    harness.hover_at(from);
    harness.run_steps(1);
    harness.drag_at(from);
    harness.run_steps(1);
    for part in [0.3, 0.7, 1.0] {
        harness.hover_at(from + (to - from) * part);
        harness.run_steps(1);
    }
}

fn drag(harness: &mut Window, from: Pos2, to: Pos2) {
    hold(harness, from, to);
    harness.drop_at(to);
    harness.run_steps(3);
}

fn turn_wheel(harness: &mut Window, at: Pos2, by: f32) {
    harness.hover_at(at);
    let (unit, delta) = (MouseWheelUnit::Point, vec2(0.0, by));
    harness.event(Input::MouseWheel {
        unit,
        delta,
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Unknown,
    });
    harness.run_steps(1);
}

fn press(harness: &mut Window, key: Key) {
    harness.key_press(key);
    harness.run_steps(3);
}

fn write(harness: &mut Window, text: &str) {
    harness.event(Input::Text(text.into()));
    harness.run_steps(2);
}

fn press_button(harness: &mut Window, label: &str) {
    harness.get_by_role_and_label(Role::Button, label).click();
    harness.run_steps(3);
}

/// From the small form of an event to all of it.
fn open_details(harness: &mut Window) {
    press_button(harness, "More");
    harness.get_by_role_and_label(Role::MenuItem, "Open details").click();
    harness.run_steps(4);
}

fn says(harness: &Window, text: &str) -> bool {
    harness.query_all(By::new().label_contains(text)).next().is_some()
}

fn hours_of(event: &Event) -> (DateTime, DateTime) {
    match &event.when {
        When::Time { start, end, .. } => (*start, *end),
        When::Day { .. } => panic!("{} takes whole days", event.title),
    }
}

fn undo(harness: &mut Window) {
    harness.state_mut().shell.run(Cmd::Undo);
    harness.run_steps(3);
}

#[test]
fn a_click_on_empty_time_and_a_title_make_an_event() {
    let mut harness = far_app("cal-click", Mode::Week, |_| {});
    let at = place(&harness, far(), Some((10, 10)));
    click(&mut harness, at);
    shot(&mut harness, "cal-quick");
    press(&mut harness, Key::Enter);
    assert!(events(&harness).is_empty(), "an event needs a title here");
    write(&mut harness, "Walk");
    press(&mut harness, Key::Enter);
    let walk = event(&harness, "Walk");
    assert_eq!(hours_of(&walk), (far().at(10, 0, 0, 0), far().at(11, 0, 0, 0)));
    assert!(!says(&harness, "Title of the event"));
    assert!(harness.state().shell.peek.is_none(), "the inspector stays closed");
    undo(&mut harness);
    assert!(events(&harness).is_empty());
}

#[test]
fn a_drag_over_empty_time_sets_the_length() {
    let mut harness = far_app("cal-length", Mode::Week, |_| {});
    let (from, to) = (place(&harness, far(), Some((14, 40))), place(&harness, far(), Some((13, 2))));
    drag(&mut harness, from, to);
    write(&mut harness, "Upwards");
    press(&mut harness, Key::Enter);
    assert_eq!(hours_of(&event(&harness, "Upwards")), (far().at(13, 0, 0, 0), far().at(14, 45, 0, 0)));
    let next = add_days(far(), 1);
    let (from, to) = (place(&harness, far(), Some((18, 0))), place(&harness, next, Some((9, 50))));
    drag(&mut harness, from, to);
    shot(&mut harness, "cal-quick-night");
    assert!(says(&harness, &time::friendly_date(next, time::today())), "the form has the day it ends on");
    write(&mut harness, "Overnight");
    press(&mut harness, Key::Enter);
    assert_eq!(hours_of(&event(&harness, "Overnight")), (far().at(18, 0, 0, 0), next.at(10, 0, 0, 0)));
    let both = harness.query_all(By::new().label_contains("Overnight").role(Role::Button)).count();
    assert_eq!(both, 2, "it is on both days");
}

#[test]
fn a_click_beside_the_form_keeps_what_was_typed_and_escape_drops_it() {
    let mut harness = far_app("cal-beside", Mode::Week, |_| {});
    let (here, there) = (place(&harness, far(), Some((10, 0))), place(&harness, add_days(far(), -2), Some((15, 0))));
    click(&mut harness, here);
    write(&mut harness, "Kept");
    click(&mut harness, there);
    assert_eq!(titles(&harness), ["Kept"]);
    assert!(!says(&harness, "Title of the event"), "the click that closes it opens nothing");
    assert!(says(&harness, "Event added"));
    click(&mut harness, there);
    write(&mut harness, "Dropped");
    press(&mut harness, Key::Escape);
    assert_eq!(titles(&harness), ["Kept"]);
    assert!(!says(&harness, "Title of the event"));
}

#[test]
fn more_opens_the_new_event_in_the_inspector() {
    let mut harness = far_app("cal-more", Mode::Week, |_| {});
    let at = place(&harness, far(), Some((10, 0)));
    click(&mut harness, at);
    write(&mut harness, "Visit");
    press_button(&mut harness, "More");
    let visit = event(&harness, "Visit");
    assert_eq!(harness.state().shell.peek, Some(Ref::new(RefKind::Event, visit.id)));
    assert_eq!(harness.state().shell.peek_day, Some(far()));
    shot(&mut harness, "cal-more");
}

fn one(title: &str, date: Date, from: (i8, i8), minutes: i64) -> impl FnOnce(&mut Workspace) {
    let event = colored(title, timed(date, from, minutes), Tint::Blue);
    move |ws| {
        ws.put("Add", event);
    }
}

#[test]
fn dragging_moves_an_event_in_one_step() {
    let mut harness = far_app("cal-move", Mode::Week, one("Call", far(), (10, 0), 90));
    let from = place(&harness, far(), Some((10, 40)));
    let to = place(&harness, add_days(far(), 1), Some((12, 5)));
    hold(&mut harness, from, to);
    shot(&mut harness, "cal-drag");
    assert_eq!(hours_of(&event(&harness, "Call")).0, far().at(10, 0, 0, 0), "nothing is stored on the way");
    harness.drop_at(to);
    harness.run_steps(3);
    let next = add_days(far(), 1);
    assert_eq!(hours_of(&event(&harness, "Call")), (next.at(11, 30, 0, 0), next.at(13, 0, 0, 0)));
    assert!(says(&harness, "Moved \"Call\""));
    press_button(&mut harness, "Undo");
    assert_eq!(hours_of(&event(&harness, "Call")).0, far().at(10, 0, 0, 0));
}

#[test]
fn escape_puts_a_held_event_back() {
    let mut harness = far_app("cal-escape", Mode::Week, one("Call", far(), (10, 0), 90));
    let (from, to) = (place(&harness, far(), Some((10, 40))), place(&harness, far(), Some((15, 0))));
    hold(&mut harness, from, to);
    press(&mut harness, Key::Escape);
    harness.drop_at(to);
    harness.run_steps(3);
    assert_eq!(hours_of(&event(&harness, "Call")).0, far().at(10, 0, 0, 0));
    assert!(harness.state().shell.toasts.texts().is_empty());
}

#[test]
fn the_edges_change_the_length() {
    let mut harness = far_app("cal-edges", Mode::Week, one("Call", far(), (10, 0), 90));
    let end = place(&harness, far(), Some((11, 30))) - vec2(0.0, 3.0);
    let to = place(&harness, far(), Some((13, 0)));
    drag(&mut harness, end, to);
    assert_eq!(hours_of(&event(&harness, "Call")), (far().at(10, 0, 0, 0), far().at(13, 0, 0, 0)));
    let start = place(&harness, far(), Some((10, 0))) + vec2(0.0, 2.0);
    let to = place(&harness, far(), Some((8, 45)));
    drag(&mut harness, start, to);
    assert_eq!(hours_of(&event(&harness, "Call")), (far().at(8, 45, 0, 0), far().at(13, 0, 0, 0)));
}

#[test]
fn an_event_can_be_dragged_over_midnight() {
    let mut harness = far_app("cal-midnight", Mode::Week, one("Party", far(), (20, 0), 120));
    let at = place(&harness, far(), Some((12, 0)));
    turn_wheel(&mut harness, at, -900.0);
    harness.run_steps(12);
    let (from, to) = (place(&harness, far(), Some((20, 30))), place(&harness, far(), Some((23, 30))));
    drag(&mut harness, from, to);
    assert_eq!(hours_of(&event(&harness, "Party")), (far().at(23, 0, 0, 0), add_days(far(), 1).at(1, 0, 0, 0)));
    assert_eq!(harness.query_all(By::new().label_contains("Party,").role(Role::Button)).count(), 2);
}

#[test]
fn a_drag_onto_the_days_makes_it_last_all_day() {
    let mut harness = far_app("cal-allday", Mode::Week, one("Call", far(), (10, 0), 90));
    let from = place(&harness, far(), Some((10, 40)));
    let name = far().strftime("Open %A %-d %B").to_string();
    let to = harness.get_by_label(&name).rect().center() + vec2(0.0, 32.0);
    drag(&mut harness, from, to);
    assert_eq!(event(&harness, "Call").when, When::Day { first: far(), last: far() });
}

fn weekly(ws: &mut Workspace) {
    let mut event = colored("Choir", timed(add_days(far(), -7), (18, 0), 60), Tint::Purple);
    event.repeats = Some(Recurrence::new(Frequency::Weekly));
    ws.put("Add", event);
}

fn starts(harness: &Window) -> Vec<DateTime> {
    let from = add_days(far(), -10);
    let list = recur::agenda(&events(harness), from, add_days(from, 24), &time::local_zone());
    list.iter().map(|o| o.start.datetime()).collect()
}

fn move_choir(name: &str) -> Window {
    let mut harness = far_app(name, Mode::Week, weekly);
    let (from, to) = (place(&harness, far(), Some((18, 30))), place(&harness, add_days(far(), 1), Some((17, 30))));
    drag(&mut harness, from, to);
    harness
}

#[test]
fn moving_a_repeating_event_asks_which_ones() {
    let day = |n: i64, hour: i8| add_days(far(), n).at(hour, 0, 0, 0);
    let before = [day(-7, 18), day(0, 18), day(7, 18)];
    for (answer, after) in [
        ("This event", [day(-7, 18), day(1, 17), day(7, 18)]),
        ("This and following", [day(-7, 18), day(1, 17), day(8, 17)]),
        ("All events", [day(-6, 17), day(1, 17), day(8, 17)]),
    ] {
        let mut harness = move_choir("cal-scope");
        assert!(says(&harness, "Change a repeating event"));
        assert_eq!(starts(&harness), before, "nothing changes before the answer");
        if answer == "This event" {
            shot(&mut harness, "cal-scope");
        }
        press_button(&mut harness, answer);
        assert_eq!(starts(&harness), after, "{answer}");
        undo(&mut harness);
        assert_eq!(starts(&harness), before, "{answer} is one step");
    }
    let mut harness = move_choir("cal-scope");
    press(&mut harness, Key::Escape);
    assert_eq!(starts(&harness), before);
}

#[test]
fn one_appearance_can_change_and_then_all_of_them() {
    let mut harness = move_choir("cal-then-all");
    press_button(&mut harness, "This event");
    let next = place(&harness, add_days(far(), 1), Some((17, 30)));
    let to = place(&harness, add_days(far(), 1), Some((15, 30)));
    drag(&mut harness, next, to);
    press_button(&mut harness, "All events");
    let day = |n: i64| add_days(far(), n).at(15, 0, 0, 0);
    assert_eq!(starts(&harness), [day(-7), day(1), day(7)], "all take the new time, and the moved one its day");
    assert_eq!(events(&harness).len(), 1);
}

#[test]
fn deleting_one_appearance_leaves_the_others() {
    let mut harness = far_app("cal-delete", Mode::Week, weekly);
    let at = place(&harness, far(), Some((18, 30)));
    click(&mut harness, at);
    open_details(&mut harness);
    assert_eq!(harness.state().shell.peek_day, Some(far()));
    press(&mut harness, Key::Delete);
    assert!(says(&harness, "Delete a repeating event"));
    press_button(&mut harness, "This event");
    let day = |n: i64| add_days(far(), n).at(18, 0, 0, 0);
    assert_eq!(starts(&harness), [day(-7), day(7)]);
    assert!(harness.state().shell.peek.is_none());
    undo(&mut harness);
    assert_eq!(starts(&harness).len(), 3);
}

#[test]
fn the_keyboard_reaches_everything() {
    let mut harness = far_app("cal-keys", Mode::Week, |_| {});
    press(&mut harness, Key::M);
    assert!(says(&harness, &far().strftime("%B %Y").to_string()));
    press(&mut harness, Key::ArrowRight);
    let next = far().first_of_month().saturating_add(jiff::Span::new().months(1));
    assert!(says(&harness, &next.strftime("%B %Y").to_string()));
    press(&mut harness, Key::D);
    press(&mut harness, Key::T);
    let today = time::today();
    assert!(says(&harness, &today.strftime("%A %-d %B").to_string()));
    press(&mut harness, Key::ArrowRight);
    let next = add_days(today, 1);
    assert!(says(&harness, &next.strftime("%A %-d %B").to_string()));
    for key in [Key::ArrowDown, Key::ArrowDown, Key::ArrowDown, Key::ArrowRight] {
        harness.key_press_modifiers(Modifiers::SHIFT, key);
        harness.run_steps(2);
    }
    press(&mut harness, Key::Enter);
    write(&mut harness, "By keys");
    press(&mut harness, Key::Enter);
    let start = hours_of(&event(&harness, "By keys")).0;
    let opens = harness.state().shell.config.day_starts as i8;
    assert_eq!(start, add_days(next, 1).at(opens + 1, 0, 0, 0));
    press(&mut harness, Key::E);
    write(&mut harness, "And another");
    press(&mut harness, Key::Enter);
    assert_eq!(events(&harness).len(), 2);
}

#[test]
fn tab_reaches_an_event_and_enter_opens_it() {
    let mut harness = far_app("cal-tab", Mode::Week, one("Call", far(), (10, 0), 90));
    harness.get_by(|n| n.label().is_some_and(|l| l.starts_with("Call,"))).focus();
    harness.run_steps(2);
    press(&mut harness, Key::Enter);
    open_details(&mut harness);
    let id = event(&harness, "Call").id;
    assert_eq!(harness.state().shell.peek, Some(Ref::new(RefKind::Event, id)));
}

#[test]
fn a_double_click_in_the_month_makes_an_event_of_the_whole_day() {
    let mut harness = app_at("cal-double", Mode::Month, middle(), |_| {});
    let at = place(&harness, middle(), None);
    click(&mut harness, at);
    assert!(!says(&harness, "Title of the event"), "one click only marks the day");
    harness.run_steps(4);
    for pressed in [true, false, true, false] {
        let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
        harness.input_mut().events.push(Input::PointerButton { pos: at, button, pressed, modifiers });
    }
    harness.run_steps(3);
    write(&mut harness, "Trip");
    shot(&mut harness, "cal-month-quick");
    press(&mut harness, Key::Enter);
    assert_eq!(event(&harness, "Trip").when, When::Day { first: middle(), last: middle() });
}

#[test]
fn days_can_be_dragged_over_in_the_month() {
    let mut harness = app_at("cal-month-drag", Mode::Month, middle(), |_| {});
    let (from, to) = (place(&harness, middle(), None), place(&harness, add_days(middle(), 6), None));
    drag(&mut harness, from, to);
    write(&mut harness, "Trip");
    press(&mut harness, Key::Enter);
    assert_eq!(event(&harness, "Trip").when, When::Day { first: middle(), last: add_days(middle(), 6) });
    let bars = harness.query_all(By::new().label_contains("Trip").role(Role::Button)).count();
    assert_eq!(bars, 2, "one in each week");
}

#[test]
fn a_full_day_in_the_month_opens_from_its_last_line() {
    let mut harness = app_at("cal-month-more", Mode::Month, middle(), |ws| {
        for n in 0..9 {
            ws.put("Add", colored(&format!("Event {n}"), timed(middle(), (8 + n, 0), 30), Tint::Blue));
        }
    });
    let label = middle().strftime("more on %A %-d %B").to_string();
    harness.get_by_label_contains(&label).click();
    harness.run_steps(3);
    let count = |label: &str| harness.query_all(By::new().label_contains(label).role(Role::Button)).count();
    assert!((0..9).all(|n| count(&format!("Event {n}")) > 0));
    let shown = (0..9).filter(|n| count(&format!("Event {n}")) == 2).count();
    assert_eq!(count(&middle().strftime("Open %A %-d %B").to_string()), 2, "the day stays behind its list");
    assert!((1..9).contains(&shown));
}

#[test]
fn tasks_are_shown_ticked_and_moved() {
    let mut harness = app_at("cal-tasks", Mode::Month, middle(), |ws| {
        let mut task = Task::new("Water the ferns");
        task.due = Some(middle());
        ws.put("Add", task);
    });
    let row = harness.get_by_role_and_label(Role::Button, "Water the ferns").rect();
    let to = place(&harness, add_days(middle(), 2), None);
    drag(&mut harness, row.center(), to);
    let due = |harness: &Window| harness.state().shell.ws.tasks.items()[0].due;
    assert_eq!(due(&harness), Some(add_days(middle(), 2)));
    harness.get_by_label("Done: Water the ferns").click();
    harness.run_steps(3);
    assert!(harness.state().shell.ws.tasks.items()[0].is_done());
    press_button(&mut harness, "Calendar options");
    harness.get_by_label("Show tasks").click_accesskit();
    harness.run_steps(3);
    assert!(harness.query_by_label("Done: Water the ferns").is_none());
}

/// The list in the sidebar and the days are one thing to the pointer.
#[test]
fn a_task_is_pulled_from_the_list_to_an_hour_or_a_day() {
    for (mode, clock) in [(Mode::Week, Some((13, 0))), (Mode::Month, None)] {
        let mut harness = calendar_with("cal-list", [1440.0, 900.0], Config::default(), mode, |ws| {
            let mut task = Task::new("Compare seed prices");
            task.set_minutes(Some(45));
            ws.put("Add", task);
            ws.put("Add", Task { due: Some(time::today()), ..Task::new("Water the ferns") });
        });
        let row = |h: &Window| {
            let found = h.get_by(|n| n.role() == Role::ListItem && n.label().is_some_and(|l| l.starts_with("Compare")));
            found.rect().center()
        };
        let to = place(&harness, time::today(), clock);
        let from = row(&harness);
        hold(&mut harness, from, to);
        press(&mut harness, Key::Escape);
        harness.drop_at(to);
        harness.run_steps(3);
        assert_eq!(harness.state().shell.ws.tasks.items()[0].day(), None);

        hold(&mut harness, from, to);
        harness.drop_at(to);
        harness.run_steps(3);
        let task = harness.state().shell.ws.tasks.items()[0].clone();
        let at = clock.map(|(hour, minute)| jiff::civil::time(hour, minute, 0, 0));
        assert_eq!((task.start, task.at(), task.minutes()), (Some(time::today()), at, Some(45)));
        let on_day =
            harness.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Compare")));
        let on_day = on_day.rect().center();
        harness.hover_at(on_day);
        harness.run_steps(3);
        assert!(crate::views::calendar::side::is_pointed(&harness.ctx, &task.id), "both stand out");
        assert!(harness.state().shell.ws.events.items().is_empty());
    }
}

#[test]
fn the_list_has_its_own_width_and_its_month_moves_the_days() {
    let mut harness = calendar_with("cal-side", [1440.0, 900.0], Config::default(), Mode::Month, |_| {});
    let other = harness.state().shell.config.sidebar_width;
    let before = place(&harness, time::today().first_of_month(), None);
    let edge = harness.get_by_label("Calendar options").rect();
    assert!(edge.min.x > 320.0);
    let from = harness.get_by_role_and_label(Role::TextInput, "New task").rect();
    let from = pos2(from.max.x + 8.0, 500.0);
    let grip = (0..12).map(|n| from + vec2(n as f32, 0.0)).find(|at| {
        harness.hover_at(*at);
        harness.run_steps(2);
        harness.output().platform_output.cursor_icon == eframe::egui::CursorIcon::ResizeHorizontal
    });
    let grip = grip.expect("an edge to pull");
    drag(&mut harness, grip, grip + vec2(60.0, 0.0));
    harness.run_steps(3);
    let width = super::Side::width(&harness.state().shell);
    assert!((370.0..=390.0).contains(&width), "{width}");
    assert_eq!(harness.state().shell.config.sidebar_width, other);
    assert!(place(&harness, time::today().first_of_month(), None).x > before.x);

    press_button(&mut harness, "Month after");
    let next = add_days(time::today().last_of_month(), 10);
    press_button(&mut harness, &next.strftime("%-d %B").to_string());
    assert!(harness.query_by_label(&next.strftime("Open %A %-d %B").to_string()).is_some());
}

#[test]
fn the_calendar_opens_as_it_was_left() {
    let dir = core_model::fsx::scratch("cal-state");
    let mut harness = open(&dir, WIDE, Config::default(), |_| {});
    harness.state_mut().shell.run(Cmd::Go(Route::Calendar));
    harness.run_steps(3);
    press(&mut harness, Key::M);
    press(&mut harness, Key::ArrowRight);
    harness.state_mut().shell.ws.save_and_wait().unwrap();
    drop(harness);
    let mut harness = open(&dir, WIDE, Config::default(), |_| {});
    harness.state_mut().shell.run(Cmd::Go(Route::Calendar));
    harness.run_steps(3);
    let next = time::today().first_of_month().saturating_add(jiff::Span::new().months(1));
    assert!(says(&harness, &next.strftime("%B %Y").to_string()));
}

#[test]
fn a_narrow_window_shows_three_days_and_sunday_can_come_first() {
    let days = |harness: &Window| {
        let is_day = |l: String| l.ends_with(", nothing planned");
        harness.query_all(By::new().predicate(move |n| n.label().is_some_and(is_day))).count()
    };
    let config = Config { sunday_first: true, twelve_hour: true, ..Config::default() };
    let harness = calendar_with("cal-three", [480.0, 760.0], config.clone(), Mode::Week, |_| {});
    assert_eq!(days(&harness), 3);
    let mut harness = calendar_with("cal-sunday", WIDE, config, Mode::Week, full_week);
    let first = week_start(time::today(), Weekday::Sunday);
    let sunday = harness.get_by_label(&first.strftime("Open %A %-d %B").to_string()).rect();
    let saturday = harness.get_by_label(&add_days(first, 6).strftime("Open %A %-d %B").to_string()).rect();
    assert!(sunday.max.x < saturday.min.x);
    assert!(says(&harness, "am"));
    shot(&mut harness, "cal-sunday-12h");
}

#[test]
fn the_agenda_goes_on_in_both_directions() {
    let mut harness = far_app("cal-agenda-far", Mode::Agenda, |ws| {
        ws.put("Add", colored("Long ago", timed(add_days(far(), -200), (9, 0), 30), Tint::Blue));
        ws.put("Add", colored("Far ahead", timed(add_days(far(), 200), (9, 0), 30), Tint::Blue));
        weekly(ws);
    });
    let scroll = |harness: &mut Window, by: f32, until: &str| {
        for _ in 0..60 {
            if says(harness, until) {
                return true;
            }
            turn_wheel(harness, pos2(800.0, 400.0), by);
            harness.run_steps(4);
        }
        false
    };
    assert!(scroll(&mut harness, 700.0, "Long ago"));
    assert!(scroll(&mut harness, -600.0, "Far ahead"));
}

#[test]
fn the_title_opens_a_small_month_to_jump_from() {
    let mut harness = far_app("cal-jump", Mode::Day, weekly);
    let title = far().strftime("%A %-d %B").to_string();
    let title = harness.query_all(By::new().label_contains(&title).role(Role::Button)).next().unwrap().rect();
    click(&mut harness, title.center());
    shot(&mut harness, "cal-jump");
    let other = middle();
    let day = other.strftime("%A %-d %B %Y").to_string();
    harness.get_by_label_contains(&day).click();
    harness.run_steps(3);
    assert!(says(&harness, &other.strftime("%A %-d %B, ").to_string()), "the hours of that day are shown");
}

#[test]
fn the_bar_stays_where_it_is_when_something_is_saved() {
    // The word stands beside the title of the sidebar.
    let mut harness = calendar_with("cal-saved", WIDE, Config::default(), Mode::Week, weekly);
    let place_of = |harness: &Window| harness.get_by_label("New event").rect();
    let before = place_of(&harness);
    harness.state_mut().shell.ws.put("Add", Event::new("Another", timed(far(), (8, 0), 30)));
    let mut said = false;
    for _ in 0..40 {
        harness.step();
        said |= harness.query_by_label("Saved").is_some();
        assert_eq!(place_of(&harness), before);
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(said, "it was saved in that time");
}

#[test]
fn a_very_full_calendar_stays_fast() {
    let fill = |ws: &mut Workspace| {
        let mut items = Vec::new();
        for n in 0..1800_i64 {
            let date = add_days(far(), n % 365 - 180);
            items.push(colored(&format!("Event {n}"), timed(date, ((n % 14 + 7) as i8, 0), 30 + n % 90), Tint::Blue));
        }
        for n in 0..200_i64 {
            let mut event =
                colored(&format!("Repeat {n}"), timed(add_days(far(), -n), ((n % 20) as i8, 15), 45), Tint::Teal);
            event.repeats = Some(Recurrence::new(if n % 2 == 0 { Frequency::Weekly } else { Frequency::Monthly }));
            items.push(event);
        }
        ws.put_all("Add", items.into_iter().map(core_model::workspace::Stored::wrap).collect());
    };
    for (mode, name) in Mode::ALL {
        let mut harness = far_app("cal-full", mode, fill);
        let start = Instant::now();
        harness.run_steps(20);
        let frame = start.elapsed() / 20;
        println!("{name}: {frame:?} for each frame");
        assert!(frame < Duration::from_millis(60), "{name} takes {frame:?}");
        if mode == Mode::Week {
            shot(&mut harness, "cal-full");
        }
    }
}

/// The next date on which the clock of this computer changes, in a direction.
fn clock_change(forward: bool) -> Date {
    let zone = time::zone_name(&time::local_zone());
    let midnight = |date: Date| date.in_tz(&zone).unwrap().timestamp().as_second();
    let length = |date: Date| (midnight(add_days(date, 1)) - midnight(date)) / 3600;
    let wanted = if forward { 23 } else { 25 };
    (30..800).map(|n| add_days(time::today(), n)).find(|d| length(*d) == wanted).unwrap()
}

#[test]
fn a_day_on_which_the_clock_changes_keeps_its_hours() {
    let name = "views::calendar::tests::a_day_on_which_the_clock_changes_keeps_its_hours";
    if std::env::var("AEVORA_TZ").as_deref() != Ok("America/New_York") {
        let mut again = std::process::Command::new(std::env::current_exe().unwrap());
        let output = again.args(["--exact", name]).env("AEVORA_TZ", "America/New_York").output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
        return;
    }
    for forward in [true, false] {
        let date = clock_change(forward);
        let config = Config { day_starts: 0, ..Config::default() };
        let mut harness = app_with("cal-clock", WIDE, config, |ws| {
            ws.put("Add", colored("Breakfast", timed(date, (9, 0), 60), Tint::Yellow));
            ws.put("Add", colored("Early", timed(date, (1, 0), 180), Tint::Teal));
            look_at(ws, Mode::Week, date);
        });
        harness.state_mut().shell.run(Cmd::Go(Route::Calendar));
        harness.run_steps(4);
        for (title, hour) in [("Breakfast, 09:00 – 10:00", 9), ("Early, 01:00 – 04:00", 1)] {
            let top = harness.get_by_label(title).rect().min.y;
            let line = place(&harness, date, Some((hour, 0))).y;
            assert!((top - line).abs() < 2.0, "{title} is at {top} and not at {line}");
        }
        shot(&mut harness, if forward { "cal-clock-forward" } else { "cal-clock-back" });
        let (from, to) = (place(&harness, date, Some((9, 30))), place(&harness, date, Some((2, 45))));
        drag(&mut harness, from, to);
        let hour = if forward { 3 } else { 2 };
        assert_eq!(hours_of(&event(&harness, "Breakfast")).0, date.at(hour, 15, 0, 0));
        assert!(harness.query_by_label(&format!("Breakfast, 0{hour}:15 – 0{}:15", hour + 1)).is_some());
    }
}
