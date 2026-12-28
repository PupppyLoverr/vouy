use super::*;
use crate::views::calendar::stage::{self, Part, both, button, choose, clock, pull, rect, says, stage};
use core_model::config::ThemeChoice;
use core_model::time;

fn of_project(name: &str, size: [f32; 2]) -> (stage::Window, Id) {
    let mut ws = stage::workspace(name);
    let [cards, ..] = stage::fill(&mut ws);
    let part = Part::Month(Box::default(), cards.clone());
    (stage(name, size, ThemeChoice::Light, Some(clock(10, 42)), part, ws), cards)
}

#[test]
fn the_month_of_a_project_has_only_what_belongs_to_it() {
    let (mut harness, _) = of_project("month-of", [1100.0, 800.0]);
    assert!(says(&harness, "Talk: folding by hand") && says(&harness, "Check the proofs"));
    assert!(!says(&harness, "Dinner at Samir") && !says(&harness, "Book a van"));
    let name = time::today().strftime("Open %A %-d %B").to_string();
    choose(&mut harness, Role::Button, &name);
    let today = time::today();
    assert_eq!(stage::shell(&mut harness).open_day, Some(today));
    assert_eq!(harness.state().asked, [Cmd::Go(crate::route::Route::Calendar)]);
    choose(&mut harness, Role::Button, "Month before");
    assert!(!says(&harness, "Talk: folding by hand") || today.day() < 9);
}

#[test]
fn a_task_goes_to_another_day_and_keeps_its_hour() {
    let (mut harness, _) = of_project("month-task", [1100.0, 800.0]);
    let today = time::today();
    let target = if today.day() > 14 { add_days(today, -7) } else { add_days(today, 7) };
    let from = rect(&harness, Role::Button, "Check the proofs, 11:30").center();
    let to = rect(&harness, Role::Group, &target.strftime("%A %-d %B, ").to_string()).center();
    pull(&mut harness, from, to);
    button(&mut harness, to, false);
    let task = stage::task(&harness, "Check the proofs");
    assert_eq!((task.start, task.at()), (Some(target), Some(clock(11, 30))));
}

#[test]
fn a_narrow_month_lists_the_chosen_day() {
    let (mut harness, _) = of_project("month-small", [460.0, 700.0]);
    assert!(says(&harness, "Check the proofs"));
    let next = add_days(time::today(), 1);
    let cell = rect(&harness, Role::Group, &next.strftime("%A %-d %B, ").to_string());
    let at = cell.center_bottom() - vec2(0.0, 6.0);
    stage::point(&mut harness, at);
    button(&mut harness, at, true);
    button(&mut harness, at, false);
    assert!(says(&harness, "Talk: folding by hand") && !says(&harness, "Check the proofs"));
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_a_project() {
    let part = |ids: &[Id; 4]| Part::Month(Box::default(), ids[0].clone());
    both("month-of", [1100.0, 780.0], part, |_| ());
    both("month-of-small", [460.0, 740.0], part, |_| ());
}
