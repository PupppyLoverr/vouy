use crate::App;
use crate::route::Route;
use crate::views::cases::Case;
use core_model::tasks::TaskView;
use eframe::egui::{Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

pub fn cases() -> Vec<Case> {
    let case = |name, act| Case { name, route: |_| Route::Tasks(TaskView::All), act, reach: true, look: true };
    vec![
        case("tasks-all", |_| {}),
        case("tasks-board", |h| lay_out(h, "Board")),
        case("tasks-week", |h| lay_out(h, "Week")),
        case("tasks-matrix", |h| lay_out(h, "Matrix")),
        case("tasks-picked", |h| {
            lay_out(h, "Board");
            pick(h, 2);
        }),
        Case { reach: false, ..case("tasks-filter", |h| h.get_by_role_and_label(Role::Button, "Filter").click()) },
        Case { route: |_| Route::Tasks(TaskView::Someday), ..case("tasks-someday", |_| {}) },
        Case { route: |_| Route::Tasks(TaskView::Upcoming), ..case("tasks-upcoming", |_| {}) },
        Case { route: |_| Route::Tasks(TaskView::Completed), ..case("tasks-completed", |_| {}) },
    ]
}

fn lay_out(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_role_and_label(Role::RadioButton, name).click();
    h.run_steps(3);
}

fn pick(h: &mut Harness<'static, App>, count: usize) {
    for at in 0..count {
        {
            let mut cards = h.query_all_by_role(Role::ListItem).filter(|n| n.rect().height() > 40.0);
            cards.nth(at).expect("the example has tasks").click_modifiers(Modifiers::COMMAND);
        }
        h.run_steps(3);
    }
}
