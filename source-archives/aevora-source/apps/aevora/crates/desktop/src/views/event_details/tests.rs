use crate::App;
use crate::shell::Cmd;
use crate::testing::{app_with, open, shot};
use core_model::calendar::{Ends, Event, Frequency, Recurrence, Reminder, When, recur};
use core_model::config::{Config, ThemeChoice};
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::tasks::Task;
use core_model::time::{self, add_days};
use core_model::{Ref, RefKind, Workspace};
use eframe::egui::accesskit::Role;
use eframe::egui::{Event as Input, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use jiff::civil::{Date, DateTime};

type Window = Harness<'static, App>;

const SIZE: [f32; 2] = [1280.0, 900.0];

/// A day far enough from today that no name like "Tomorrow" stands for it.
fn day() -> Date {
    add_days(time::today(), 40)
}

fn timed(from: DateTime, to: DateTime) -> When {
    When::Time { start: from, end: to, zone: time::zone_name(&time::local_zone()) }
}

fn meeting() -> Event {
    Event { color: Tint::Blue, ..Event::new("Meeting", timed(day().at(10, 0, 0, 0), day().at(11, 30, 0, 0))) }
}

fn weekly() -> Event {
    Event { repeats: Some(Recurrence::new(Frequency::Weekly)), ..meeting() }
}

/// Opens the first event on the `nth` week after its first one.
fn show(name: &str, event: Event, nth: i64) -> Window {
    show_with(name, Config::default(), nth, |ws| {
        ws.put("Add", event);
    })
}

fn show_with(name: &str, config: Config, nth: i64, fill: impl FnOnce(&mut Workspace)) -> Window {
    let mut harness = app_with(name, SIZE, config, fill);
    open_first(&mut harness, nth);
    harness
}

fn open_first(harness: &mut Window, nth: i64) {
    let id = harness.state().shell.ws.events.items()[0].id.clone();
    let shell = &mut harness.state_mut().shell;
    shell.open(&Ref::new(RefKind::Event, id));
    shell.peek_day = Some(add_days(day(), nth * 7));
    harness.run_steps(4);
}

fn events(harness: &Window) -> Vec<Event> {
    harness.state().shell.ws.events.items().to_vec()
}

fn first(harness: &Window) -> Event {
    events(harness).remove(0)
}

fn hours(event: &Event) -> (DateTime, DateTime) {
    match &event.when {
        When::Time { start, end, .. } => (*start, *end),
        When::Day { .. } => panic!("{} takes whole days", event.title),
    }
}

/// The title and start of the first four appearances.
fn series(harness: &Window) -> Vec<(String, DateTime)> {
    let list = recur::agenda(&events(harness), add_days(day(), -2), add_days(day(), 26), &time::local_zone());
    list.into_iter().map(|o| (o.title, o.start.datetime())).collect()
}

fn says(harness: &Window, text: &str) -> bool {
    harness.query_all(By::new().label_contains(text)).next().is_some()
}

fn press(harness: &mut Window, role: Role, label: &str) {
    harness.get_by_role_and_label(role, label).click();
    harness.run_steps(4);
}

fn button(harness: &mut Window, label: &str) {
    press(harness, Role::Button, label);
}

fn item(harness: &mut Window, label: &str) {
    harness.get_by_role_and_label(Role::MenuItem, label).click_accesskit();
    harness.run_steps(4);
}

/// Replaces what a field holds, and leaves the keyboard in it.
fn retype(harness: &mut Window, field: &str, text: &str) {
    let text_field = |r: Role| matches!(r, Role::TextInput | Role::MultilineTextInput);
    harness.query_all(By::new().label(field)).find(|n| text_field(n.accesskit_node().role())).unwrap().click();
    harness.run_steps(2);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run_steps(1);
    harness.event(Input::Text(text.into()));
    harness.run_steps(2);
}

fn undo(harness: &mut Window) {
    harness.state_mut().shell.run(Cmd::Undo);
    harness.run_steps(3);
}

fn close(harness: &mut Window) {
    harness.state_mut().shell.run(Cmd::CloseInspector);
    harness.run_steps(4);
}

fn rich(ws: &mut Workspace) {
    let project = ws.put("Add", Project::new("Garden plan", Tint::Green));
    let note = ws.pages.create(Shelf::Notes, "", "Bed layout", "Three beds along the wall.\n");
    let weekdays = vec![jiff::civil::Weekday::Tuesday, day().weekday(), jiff::civil::Weekday::Friday];
    let event = Event {
        location: "Community garden, back gate".into(),
        description: "Bring the soil samples from the long bed.\nMira has the key.".into(),
        project: Some(project),
        reminders: vec![Reminder(10), Reminder(1440)],
        links: vec![Ref::new(RefKind::Note, note)],
        repeats: Some(Recurrence {
            interval: 2,
            weekdays,
            ends: Ends::After { count: 12 },
            ..Recurrence::new(Frequency::Weekly)
        }),
        color: Tint::Green,
        ..Event::new(
            "Soil workshop",
            When::Time { start: day().at(10, 0, 0, 0), end: day().at(11, 30, 0, 0), zone: "Asia/Tokyo".into() },
        )
    };
    ws.put("Add", event);
}

#[test]
fn it_shows_all_of_an_event() {
    let mut harness = show_with("ev-rich", Config::default(), 0, rich);
    shot(&mut harness, "event-dark");
    for text in ["Soil workshop", "Community garden, back gate", "Bed layout", "Garden plan", "Here: ", "12"] {
        assert!(says(&harness, text) || harness.query_all(By::new().value(text)).next().is_some(), "{text}");
    }
    let mut harness = show_with("ev-light", Config { theme: ThemeChoice::Light, ..Config::default() }, 0, rich);
    shot(&mut harness, "event-light");
    let mut harness = app_with("ev-narrow", [480.0, 760.0], Config::default(), rich);
    open_first(&mut harness, 0);
    shot(&mut harness, "event-narrow");
}

#[test]
fn typing_is_stored_as_one_step_when_the_field_is_left() {
    let mut harness = show("ev-title", meeting(), 0);
    retype(&mut harness, "Title", "Planning");
    harness.event(Input::Text(" session".into()));
    harness.run_steps(2);
    assert_eq!(first(&harness).title, "Meeting", "not on every key");
    harness.get_by_label("Place").click();
    harness.run_steps(3);
    assert_eq!(first(&harness).title, "Planning session");
    undo(&mut harness);
    assert_eq!(first(&harness).title, "Meeting");
    assert!(harness.query_all(By::new().value("Meeting")).next().is_some(), "the field follows");
}

#[test]
fn what_is_typed_is_stored_after_a_rest_and_when_the_person_saves() {
    let mut harness = show("ev-rest", meeting(), 0);
    retype(&mut harness, "Description", "Bring the list");
    assert_eq!(first(&harness).description, "");
    harness.run_steps(6);
    assert_eq!(first(&harness).description, "Bring the list");
    harness.event(Input::Text(" and tea".into()));
    harness.run_steps(1);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run_steps(2);
    assert_eq!(first(&harness).description, "Bring the list and tea");
    assert!(says(&harness, "Everything is saved."));
    harness.event(Input::Text(".".into()));
    harness.run_steps(6);
    assert_eq!(first(&harness).description, "Bring the list and tea.", "the keyboard stays in the field");
}

#[test]
fn saving_a_repeating_event_asks_before_it_says_that_all_is_saved() {
    let mut harness = show("ev-save-repeating", weekly(), 1);
    retype(&mut harness, "Description", "Bring the list");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run_steps(3);
    assert!(says(&harness, "Save the changes") && !says(&harness, "Everything is saved."));
    button(&mut harness, "All events");
    assert_eq!(first(&harness).description, "Bring the list");
}

#[test]
fn closing_the_inspector_keeps_what_was_typed() {
    let mut harness = show("ev-close", meeting(), 0);
    retype(&mut harness, "Title", "Planning");
    close(&mut harness);
    assert_eq!(first(&harness).title, "Planning");
    open_first(&mut harness, 0);
    retype(&mut harness, "Description", "Bring the list");
    harness.state_mut().shell.run(Cmd::NewEvent(None));
    harness.run_steps(4);
    let kept = events(&harness).into_iter().find(|e| e.title == "Planning").unwrap();
    assert_eq!(kept.description, "Bring the list");
}

#[test]
fn a_new_event_without_a_title_leaves_no_trace() {
    let mut harness = app_with("ev-empty", SIZE, Config::default(), |_| {});
    harness.run_steps(2);
    harness.state_mut().shell.run(Cmd::NewEvent(Some(day())));
    harness.run_steps(4);
    assert_eq!(events(&harness).len(), 1);
    close(&mut harness);
    assert!(events(&harness).is_empty());
    assert!(harness.state().shell.ws.trash.entries().is_empty(), "it is not in the trash either");
    undo(&mut harness);
    assert!(events(&harness).is_empty(), "undo does not bring it back");

    harness.state_mut().shell.run(Cmd::NewEvent(Some(day())));
    harness.run_steps(4);
    harness.event(Input::Text("Dentist".into()));
    harness.run_steps(2);
    close(&mut harness);
    assert_eq!(first(&harness).title, "Dentist", "the keyboard starts in the title");
}

#[test]
fn the_app_can_close_with_a_draft_open() {
    let dir = core_model::fsx::scratch("ev-leave");
    let mut harness = open(&dir, SIZE, Config::default(), |ws| {
        ws.put("Add", weekly());
    });
    open_first(&mut harness, 1);
    retype(&mut harness, "Title", "Only here");
    super::leave(&mut harness.state_mut().shell);
    harness.state_mut().shell.ws.save_and_wait().unwrap();
    drop(harness);
    let harness = open(&dir, SIZE, Config::default(), |_| {});
    let titles: Vec<String> = series(&harness).into_iter().map(|(title, _)| title).collect();
    assert_eq!(titles, ["Meeting", "Only here", "Meeting", "Meeting"]);
}

#[test]
fn a_change_to_a_repeating_event_waits_for_an_answer() {
    let old = "Meeting".to_string();
    for (answer, titles) in [
        ("This event", [&old, "New", &old, &old]),
        ("This and following", [&old, "New", "New", "New"]),
        ("All events", ["New", "New", "New", "New"]),
    ] {
        let mut harness = show("ev-scope", weekly(), 1);
        assert!(!says(&harness, "Not saved yet"));
        retype(&mut harness, "Title", "New");
        harness.key_press(Key::Tab);
        harness.run_steps(3);
        assert!(says(&harness, "Not saved yet"));
        assert_eq!(first(&harness).title, "Meeting");
        button(&mut harness, "Save");
        if answer == "This event" {
            shot(&mut harness, "event-save");
        }
        item(&mut harness, answer);
        let now: Vec<String> = series(&harness).into_iter().map(|(title, _)| title).collect();
        assert_eq!(now, titles, "{answer}");
        assert!(!says(&harness, "Not saved yet"), "{answer}");
        assert_eq!(harness.state().shell.peek_day, Some(add_days(day(), 7)), "{answer}");
        undo(&mut harness);
        assert!(series(&harness).iter().all(|(title, _)| *title == old), "{answer} is one step");
    }
}

#[test]
fn discard_goes_back_to_what_is_stored() {
    let mut harness = show("ev-discard", weekly(), 1);
    retype(&mut harness, "Title", "New");
    button(&mut harness, "Discard");
    assert!(!says(&harness, "Not saved yet"));
    assert!(harness.query_all(By::new().value("Meeting")).next().is_some());
    assert_eq!(first(&harness), harness.state().shell.ws.events.items()[0]);
    close(&mut harness);
    assert!(!says(&harness, "Save the changes"));
}

#[test]
fn leaving_an_unsaved_change_asks_and_loses_nothing() {
    let mut harness = show("ev-leaving", weekly(), 1);
    retype(&mut harness, "Title", "New");
    close(&mut harness);
    assert!(says(&harness, "Save the changes"));
    shot(&mut harness, "event-leaving");
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    assert!(says(&harness, "Not saved yet"), "closing the question goes back to the inspector");
    assert!(harness.query_all(By::new().value("New")).next().is_some());
    close(&mut harness);
    button(&mut harness, "This and following");
    let titles: Vec<String> = series(&harness).into_iter().map(|(title, _)| title).collect();
    assert_eq!(titles, ["Meeting", "New", "New", "New"]);
    assert!(harness.state().shell.peek.is_none());
}

#[test]
fn all_day_and_back_keeps_the_hours() {
    let mut harness = show("ev-allday", meeting(), 0);
    press(&mut harness, Role::Switch, "All day");
    assert_eq!(first(&harness).when, When::Day { first: day(), last: day() });
    press(&mut harness, Role::Switch, "All day");
    assert_eq!(hours(&first(&harness)), (day().at(10, 0, 0, 0), day().at(11, 30, 0, 0)));
}

#[test]
fn another_zone_keeps_the_hours_and_says_what_time_it_is_here() {
    let mut harness = show("ev-zone", meeting(), 0);
    button(&mut harness, "Time zone");
    let here = time::zone_name(&time::local_zone());
    let city = here.rsplit('/').next().unwrap().replace('_', " ");
    button(&mut harness, &city);
    harness.event(Input::Text("auckland".into()));
    harness.run_steps(3);
    shot(&mut harness, "event-zone");
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    let When::Time { start, zone, .. } = first(&harness).when else { panic!("it has hours") };
    assert_eq!((start, zone.as_str()), (day().at(10, 0, 0, 0), "Pacific/Auckland"));
    assert!(here == "Pacific/Auckland" || says(&harness, "Here: "));
}

#[test]
fn an_event_can_be_made_to_repeat() {
    let mut harness = show("ev-repeat", meeting(), 0);
    button(&mut harness, "Does not repeat");
    item(&mut harness, "Every month");
    let rule = |harness: &Window| first(harness).repeats.unwrap();
    assert_eq!(rule(&harness).every, Frequency::Monthly);
    retype(&mut harness, "Interval", "3");
    harness.key_press(Key::Tab);
    harness.run_steps(3);
    assert_eq!(rule(&harness).interval, 3, "it is still one event for the person who just made it repeat");
    button(&mut harness, "Never");
    item(&mut harness, "After some times");
    retype(&mut harness, "Number of times", "4");
    harness.key_press(Key::Tab);
    harness.run_steps(3);
    assert_eq!(rule(&harness).ends, Ends::After { count: 4 });
    retype(&mut harness, "Number of times", "0");
    harness.key_press(Key::Tab);
    harness.run_steps(3);
    assert_eq!(rule(&harness).ends, Ends::After { count: 4 }, "none at all makes no sense");
    shot(&mut harness, "event-monthly");
}

#[test]
fn weekdays_are_chosen_with_one_click_each() {
    let mut harness = show("ev-weekdays", meeting(), 0);
    button(&mut harness, "Does not repeat");
    item(&mut harness, "Every week");
    let own = day().weekday();
    let next = own.next();
    press(&mut harness, Role::CheckBox, &format!("{next:?}"));
    let days = first(&harness).repeats.unwrap().weekdays;
    assert!(days.len() == 2 && days.contains(&own) && days.contains(&next), "{days:?}");
    press(&mut harness, Role::CheckBox, &format!("{next:?}"));
    press(&mut harness, Role::CheckBox, &format!("{own:?}"));
    assert!(first(&harness).repeats.unwrap().weekdays.is_empty(), "the last one stays");
}

#[test]
fn reminders_are_added_and_taken_away() {
    let mut harness = show("ev-remind", meeting(), 0);
    button(&mut harness, "No reminder");
    item(&mut harness, "10 min before");
    assert!(says(&harness, "is running."));
    button(&mut harness, "Add");
    harness.get_by_label("Other, like 45 min or 2 h").click();
    harness.run_steps(2);
    harness.event(Input::Text("2 h".into()));
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    assert_eq!(first(&harness).reminders, [Reminder(10), Reminder(120)]);
    button(&mut harness, "Remove 10 min before");
    assert_eq!(first(&harness).reminders, [Reminder(120)]);
}

#[test]
fn links_are_found_by_name_and_open_what_they_name() {
    let mut harness = show_with("ev-links", Config::default(), 0, |ws| {
        ws.put("Add", meeting());
        ws.pages.create(Shelf::Notes, "", "Bed layout", "Three beds.\n");
        ws.pages.create(Shelf::Notes, "", "Seed list", "Beans.\n");
    });
    button(&mut harness, "Add a link");
    harness.event(Input::Text("bed".into()));
    harness.run_steps(3);
    shot(&mut harness, "event-links");
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    assert_eq!(first(&harness).links.len(), 1);
    button(&mut harness, "Remove Bed layout");
    assert!(first(&harness).links.is_empty());
}

#[test]
fn a_copy_of_one_date_happens_once() {
    let mut harness = show("ev-copy", weekly(), 1);
    button(&mut harness, "More for this event");
    item(&mut harness, "Duplicate");
    let list = events(&harness);
    assert_eq!(list.len(), 2);
    let copy = list.iter().find(|e| e.repeats.is_none()).unwrap();
    assert_eq!((copy.title.as_str(), copy.when.first_date()), ("Meeting", add_days(day(), 7)));
    assert_eq!(harness.state().shell.peek.as_ref().map(|p| &p.id), Some(&copy.id));
    undo(&mut harness);
    assert_eq!(events(&harness).len(), 1);
}

#[test]
fn an_export_can_be_read_again() {
    let mut harness = show("ev-export", weekly(), 0);
    button(&mut harness, "More for this event");
    item(&mut harness, "Export as .ics");
    let path = core_model::fsx::scratch("ev-export-file").join("out.ics");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run_steps(1);
    harness.event(Input::Text(path.display().to_string()));
    harness.run_steps(2);
    button(&mut harness, "Save");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("SUMMARY:Meeting") && text.contains("RRULE:FREQ=WEEKLY"), "{text}");
    assert!(harness.state().shell.toasts.texts().iter().any(|t| t.contains("out.ics")));
}

#[test]
fn looking_at_an_event_changes_nothing() {
    let own = day().weekday();
    for weekdays in [vec![own], vec![own.next(), own], vec![own, own]] {
        let rule = Recurrence { weekdays, ..Recurrence::new(Frequency::Weekly) };
        let mut harness = show("ev-look", Event { repeats: Some(rule), ..meeting() }, 1);
        let before = first(&harness);
        assert!(!says(&harness, "Not saved yet"), "{:?}", before.repeats);
        close(&mut harness);
        assert!(!says(&harness, "Save the changes"));
        assert_eq!(first(&harness), before);
    }
}

#[test]
fn another_date_of_an_event_that_just_began_to_repeat_asks_again() {
    let mut harness = show("ev-whole", meeting(), 0);
    button(&mut harness, "Does not repeat");
    item(&mut harness, "Every week");
    harness.state_mut().shell.peek_day = Some(add_days(day(), 7));
    harness.run_steps(4);
    retype(&mut harness, "Title", "Only here");
    harness.key_press(Key::Tab);
    harness.run_steps(3);
    assert_eq!(first(&harness).title, "Meeting", "all of them changed without a question");
    assert!(says(&harness, "Not saved yet"));
}

#[test]
fn an_event_that_no_longer_repeats_is_stored_without_a_question() {
    let mut harness = show("ev-single", weekly(), 0);
    let mut single = first(&harness);
    single.repeats = None;
    harness.state_mut().shell.ws.put("Change event", single);
    harness.run_steps(3);
    retype(&mut harness, "Title", "Once");
    harness.key_press(Key::Tab);
    harness.run_steps(3);
    assert_eq!(first(&harness).title, "Once");
    assert!(!says(&harness, "Not saved yet"));
}

#[test]
fn a_list_of_times_opens_at_the_present_time() {
    let from = day().at(21, 15, 0, 0);
    let late = Event::new("Late", timed(from, day().at(22, 0, 0, 0)));
    let mut harness = show("ev-times", late, 0);
    let seen = |harness: &Window, field: &str, time: &str| {
        let above = harness.get_by_role_and_label(Role::TextInput, field).rect().max.y;
        let line = harness.get_by_role_and_label(Role::MenuItem, time).rect().center().y;
        assert!((above..above + 220.0).contains(&line), "{time} at {line}, below {above}");
    };
    button(&mut harness, "21:15");
    seen(&harness, "Starts at", "21:00");
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    button(&mut harness, "22:00");
    seen(&harness, "Ends at", "22:00");
    shot(&mut harness, "event-times");
    item(&mut harness, "00:30");
    assert_eq!(hours(&first(&harness)), (from, add_days(day(), 1).at(0, 30, 0, 0)));
    button(&mut harness, "00:30");
    seen(&harness, "Ends at", "00:30");
}

#[test]
fn what_links_here_is_listed_once_and_the_foot_says_when_it_was_made() {
    let mut harness = show_with("ev-linked", Config::default(), 0, |ws| {
        let event = ws.put("Add", meeting());
        let own = Ref::new(RefKind::Event, event.clone());
        let near = ws.put("Add", Task { links: vec![own.clone()], ..Task::new("Print the agenda") });
        ws.put("Add", Task { links: vec![own], ..Task::new("Book the room") });
        ws.change::<Event>("Change", &event, |e| e.links = vec![Ref::new(RefKind::Task, near)]);
    });
    assert!(says(&harness, "Linked from"));
    assert_eq!(harness.query_all(By::new().role(Role::Button).label("Print the agenda")).count(), 1);
    assert!(harness.query_by_label("Remove Print the agenda").is_some());
    assert!(harness.query_by_label("Remove Book the room").is_none());
    assert!(says(&harness, " today, "));
    button(&mut harness, "Book the room");
    assert!(harness.state().shell.peek.as_ref().is_some_and(|p| p.kind == RefKind::Task));
}
