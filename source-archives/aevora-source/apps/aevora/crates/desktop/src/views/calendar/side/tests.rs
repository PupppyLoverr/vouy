use super::*;
use crate::views::calendar::stage::{self, Part, both, button, choose, clock, press, pull, rect, says, stage};
use core_model::config::ThemeChoice;
use egui::Key as Press;
use egui_kittest::kittest::Queryable;

const SIZE: [f32; 2] = [320.0, 860.0];

/// High enough for every row.
const HIGH: [f32; 2] = [320.0, 1500.0];

fn side(name: &str, size: [f32; 2]) -> stage::Window {
    let mut ws = stage::workspace(name);
    stage::fill(&mut ws);
    stage(name, size, ThemeChoice::Light, Some(clock(10, 42)), Part::Side, ws)
}

fn state(harness: &stage::Window) -> Option<Value> {
    harness.state().shell.as_ref().unwrap().ws.state(STATE).cloned()
}

#[test]
fn a_filter_shows_its_tasks_and_is_remembered() {
    let mut harness = side("side-filter", self::HIGH);
    assert!(says(&harness, "Garden plan, 3") && says(&harness, "Renew the library card"));
    assert_eq!(state(&harness), None, "looking changes nothing");
    choose(&mut harness, Role::Tab, "Inbox, 1");
    assert!(says(&harness, "Renew the library card") && !says(&harness, "Check the proofs"));
    choose(&mut harness, Role::Button, "More filters");
    choose(&mut harness, Role::MenuItem, "Studio move");
    assert!(says(&harness, "Book a van") && !says(&harness, "Renew the library card"));
    harness.get_by_role_and_label(Role::Tab, "Studio move, 3");
    let id = stage::task(&harness, "Book a van").project.unwrap();
    assert_eq!(state(&harness).unwrap()["show"], id.as_str());
}

#[test]
fn a_project_folds_and_stays_folded() {
    let mut harness = side("side-fold", self::HIGH);
    choose(&mut harness, Role::Button, "Garden plan, 3");
    assert!(!says(&harness, "Sharpen the shears") && says(&harness, "Check the proofs"));
    let look = Look::read(stage::shell(&mut harness));
    assert_eq!(look.folded.len(), 1);
    choose(&mut harness, Role::Button, "Garden plan, 3");
    assert!(says(&harness, "Sharpen the shears"));
}

#[test]
fn the_field_reads_a_day_an_hour_and_a_length() {
    let mut harness = side("side-write", self::HIGH);
    press(&mut harness, Press::N);
    harness.event(egui::Event::Text("Fold the maps @website 14:00 30m".into()));
    harness.run_steps(2);
    press(&mut harness, Press::Enter);
    let task = stage::task(&harness, "Fold the maps");
    assert_eq!((task.start, task.at()), (Some(time::today()), Some(clock(14, 0))));
    assert_eq!(task.minutes(), Some(30));
    assert!(task.project.is_some() && says(&harness, "Website, 3"));

    // What is written under a filter shows up there.
    choose(&mut harness, Role::Tab, "Today, 6");
    harness.ctx.memory_mut(|m| m.request_focus(Side::field()));
    harness.run_steps(2);
    harness.event(egui::Event::Text("Water the ferns".into()));
    harness.run_steps(2);
    press(&mut harness, Press::Enter);
    assert_eq!(stage::task(&harness, "Water the ferns").start, Some(time::today()));
}

#[test]
fn display_groups_by_day_and_shows_what_is_done() {
    let mut harness = side("side-display", self::HIGH);
    choose(&mut harness, Role::Button, "Display");
    choose(&mut harness, Role::MenuItem, "Show done tasks");
    assert!(says(&harness, "Choose the paper"));
    choose(&mut harness, Role::Button, "Display");
    choose(&mut harness, Role::MenuItem, "By day");
    assert!(says(&harness, "Late and carried over, 1") && says(&harness, "No day yet, "));
    choose(&mut harness, Role::Button, "Display");
    choose(&mut harness, Role::MenuItem, "By name");
    let state = state(&harness).unwrap();
    assert_eq!((&state["done"], &state["group"], &state["sort"]), (&true.into(), &"day".into(), &"name".into()));
}

#[test]
fn a_row_can_be_ticked_opened_and_dragged() {
    let mut harness = side("side-row", self::HIGH);
    choose(&mut harness, Role::CheckBox, "Done: Sharpen the shears");
    assert!(stage::task(&harness, "Sharpen the shears").is_done());
    // The buttons of the row are over its right part.
    let row = rect(&harness, Role::ListItem, "Compare seed prices").left_center() + vec2(70.0, 0.0);
    pull(&mut harness, row, row + vec2(80.0, 60.0));
    let id = stage::task(&harness, "Compare seed prices").id;
    assert_eq!(drag::current(&harness.ctx), Some(drag::Dragged::Tasks(vec![id])));
    button(&mut harness, row + vec2(80.0, 60.0), false);
    assert!(drag::current(&harness.ctx).is_none());
    stage::point(&mut harness, row);
    button(&mut harness, row, true);
    button(&mut harness, row, false);
    assert!(stage::is_open(&harness, RefKind::Task));
}

#[test]
fn the_keys_of_a_row_change_it() {
    let mut harness = side("side-keys", self::HIGH);
    let name = "Compare seed prices";
    let at = rect(&harness, Role::ListItem, name).center();
    assert!(harness.query_by_role_and_label(Role::Button, "Priority").is_none());
    stage::point(&mut harness, at);
    assert!(harness.query_by_role_and_label(Role::Button, "Priority").is_some());
    let before = stage::task(&harness, name).priority;
    let mut seen = vec![before];
    for _ in 0..4 {
        press(&mut harness, Press::P);
        seen.push(stage::task(&harness, name).priority);
    }
    assert_eq!(seen.pop(), Some(before), "the same row, wherever it went");
    seen.sort();
    assert_eq!(seen, Priority::ALL);

    press(&mut harness, Press::H);
    choose(&mut harness, Role::MenuItem, "Tomorrow");
    assert_eq!(stage::task(&harness, name).start, Some(add_days(time::today(), 1)));

    press(&mut harness, Press::D);
    assert!(!stage::task(&harness, name).is_done(), "no task is chosen");
    let id = stage::task(&harness, name).id;
    harness.ctx.memory_mut(|m| m.request_focus(row_id(&id)));
    harness.run_steps(2);
    press(&mut harness, Press::D);
    assert!(stage::task(&harness, name).is_done());
}

#[test]
fn the_buttons_of_a_row_work_and_important_tasks_come_first() {
    let mut harness = side("side-buttons", self::HIGH);
    let name = "Footer links";
    let first =
        |h: &stage::Window| rect(h, Role::ListItem, name).min.y < rect(h, Role::ListItem, "Write the about page").min.y;
    assert!(!first(&harness));
    let at = rect(&harness, Role::ListItem, name).center();
    stage::point(&mut harness, at);
    choose(&mut harness, Role::Button, "Priority");
    choose(&mut harness, Role::MenuItem, "High");
    assert_eq!(stage::task(&harness, name).priority, Priority::High);
    assert!(first(&harness));
}

#[test]
fn the_menu_of_a_row_plans_it() {
    let mut harness = side("side-menu", self::HIGH);
    let row = rect(&harness, Role::ListItem, "Footer links").center();
    stage::point(&mut harness, row);
    for pressed in [true, false] {
        let button = egui::PointerButton::Secondary;
        harness.event(egui::Event::PointerButton { pos: row, button, pressed, modifiers: Modifiers::NONE });
        harness.run_steps(2);
    }
    choose(&mut harness, Role::MenuItem, "Tomorrow");
    assert_eq!(stage::task(&harness, "Footer links").start, Some(add_days(time::today(), 1)));
}

#[test]
fn the_small_month_is_open_in_a_high_window_and_goes_to_a_day() {
    let mut harness = side("side-month", SIZE);
    assert!(says(&harness, "Month before"));
    let day = add_days(time::today().first_of_month(), 9);
    let name = day.strftime("%-d %B").to_string();
    let at = rect(&harness, Role::Button, &name).center();
    stage::point(&mut harness, at);
    button(&mut harness, at, true);
    button(&mut harness, at, false);
    assert!(sought(stage::shell(&mut harness)) == Some(day));
    choose(&mut harness, Role::Button, "Month");
    assert!(!says(&harness, "Month before"));
    assert_eq!(state(&harness).unwrap()["month"], false);
    assert!(!says(&side("side-month-low", [320.0, 700.0]), "Month before"));
}

fn sought(shell: &Shell) -> Option<Date> {
    shell.seek_day
}

#[test]
fn a_state_of_another_shape_is_the_usual_look() {
    let mut harness = side("side-shape", SIZE);
    let shell = stage::shell(&mut harness);
    for state in [json!([1, 2]), json!({"show": 4, "folded": "x", "width": "wide", "sort": null}), json!("a")] {
        shell.ws.set_state(STATE, state);
        let look = Look::read(shell);
        assert_eq!((look.view, look.done, look.width), (TaskView::All, false, Side::WIDTH));
    }
    Side::set_width(shell, 9000.0);
    assert_eq!(Side::width(shell), Side::MOST);
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_the_list() {
    both("side", SIZE, |_| Part::Side, |_| ());
    both(
        "side-wide",
        [440.0, 700.0],
        |_| Part::Side,
        |harness| {
            let row = rect(harness, Role::ListItem, "Photograph the cards").center();
            pull(harness, row, row + vec2(90.0, 74.0));
        },
    );
    both(
        "side-slim",
        [260.0, 700.0],
        |_| Part::Side,
        |harness| {
            choose(harness, Role::Button, "Display");
        },
    );
    both(
        "side-day",
        SIZE,
        |_| Part::Side,
        |harness| {
            let shell = stage::shell(harness);
            shell.ws.set_state(STATE, json!({"group": "day", "done": true}));
            harness.run_steps(3);
        },
    );
}
