use super::*;
use crate::route::Route;
use crate::testing::app_with;
use crate::views::calendar::stage;
use core_model::config::Config;
use egui_kittest::kittest::{By, Queryable};

#[test]
fn an_event_with_a_page_has_a_button_and_a_task_is_ticked_in_its_day() {
    let mut harness = app_with("agenda-link", [1280.0, 900.0], Config::default(), |ws| {
        // What is over has no use for its page.
        let day = add_days(time::today(), 1);
        let mut call = core_model::calendar::Event::new("Call", stage::hours(day, (10, 0), 30));
        call.location = "https://meet.example.org/lease".into();
        ws.put("Add", call);
        let mut task = Task::new("Check the proofs");
        task.plan(Some(day), Some(stage::clock(11, 30)));
        ws.put("Add", task);
        ws.set_state("calendar", serde_json::json!({ "view": "Agenda" }));
    });
    harness.state_mut().shell.run(Cmd::Go(Route::Calendar));
    harness.run_steps(4);
    harness.get_by_role_and_label(Role::Button, "Open link").click();
    harness.run_steps(3);
    assert_eq!(harness.state().shell.toasts.texts(), ["Opened https://meet.example.org/lease"]);
    assert!(harness.state().shell.peek.is_none(), "the button is not the row");
    let done = By::new().role(Role::CheckBox).label("Done: Check the proofs");
    harness.query_all(done).last().unwrap().click();
    harness.run_steps(3);
    assert!(harness.state().shell.ws.tasks.items()[0].is_done());
}

#[test]
fn a_link_is_read_from_a_place_or_a_text() {
    let of = |text: &str| first_link(text);
    assert_eq!(of("Room 4, https://meet.example.org/a?b=1."), Some("https://meet.example.org/a?b=1".into()));
    assert_eq!(of("(see https://example.org)"), Some("https://example.org".into()));
    assert_eq!((of("http://example.org"), of("https://"), of("Kanaal 12")), (None, None, None));
    assert_eq!(host_of("https://meet.example.org/a?b=1"), "meet.example.org");
}

#[test]
fn a_day_goes_by_the_clock_and_ends_with_what_has_no_hour() {
    let today = time::today();
    let at = |hour: i8| jiff::civil::time(hour, 0, 0, 0);
    let planned = |hour: Option<i8>| {
        let mut task = Task::new("Task");
        task.plan(Some(today), hour.map(at));
        task
    };
    let event = |hour: i8| Occurrence {
        event: core_model::Id::new("e"),
        key: today,
        title: "Event".into(),
        location: String::new(),
        color: Default::default(),
        all_day: hour == 0,
        start: time::local_zone().to_zoned_datetime(today.to_datetime(at(hour))).unwrap(),
        end: time::local_zone().to_zoned_datetime(today.to_datetime(at(hour + 1))).unwrap(),
        repeats: false,
    };
    let items = day_items(&[event(9), event(0), event(16)], &[planned(None), planned(Some(11))]);
    assert_eq!(items, [Item::Event(1), Item::Event(0), Item::Task(1), Item::Event(2), Item::Task(0)]);
}
