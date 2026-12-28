//! Every state of the window that the tests go to. Each folder of a view adds
//! its own.

use crate::App;
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use core_model::pages::Shelf;
use core_model::tasks::TaskView;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

pub struct Case {
    /// Used as the name of its picture too, such as "tasks-board".
    pub name: &'static str,
    /// Where it is, in a workspace with the example.
    pub route: fn(&Shell) -> Route,
    /// What a person does there first.
    pub act: fn(&mut Harness<'static, App>),
    /// The tests for the keyboard, the names and the rest go there.
    pub reach: bool,
    /// Pictures are made of it.
    pub look: bool,
}

pub fn all() -> Vec<Case> {
    let mut all = frame();
    all.extend(super::home::cases());
    all.extend(super::tasks::cases());
    all.extend(super::calendar::cases());
    all.extend(super::pages::cases());
    all.extend(super::canvas::cases());
    all.extend(super::projects::cases());
    all.extend(super::settings::cases());
    all
}

/// The strip, the rail and the timer.
fn frame() -> Vec<Case> {
    vec![
        Case {
            name: "tabs",
            route: |_| Route::Home(None),
            act: |h| {
                let page = h.state().shell.ws.pages.iter().next().map(|page| Route::Page(page.id.clone()));
                for route in
                    [Route::Calendar, Route::Shelf(Shelf::Notes, crate::route::Place::All)].into_iter().chain(page)
                {
                    h.state_mut().shell.run(Cmd::OpenTab(route));
                    h.run_steps(3);
                }
                h.state_mut().shell.run(Cmd::ShowTab(0));
                h.run_steps(3);
            },
            reach: true,
            look: true,
        },
        Case {
            name: "rail-new",
            route: |_| Route::Home(None),
            act: |h| {
                if h.query_by_label("New").is_none() {
                    h.get_by_label("Show the sidebar").click();
                    h.run_steps(3);
                }
                h.get_by_label("New").click();
            },
            reach: false,
            look: true,
        },
        Case {
            name: "timer",
            route: |_| Route::Tasks(TaskView::Today),
            act: |h| {
                let task = h.state().shell.ws.tasks.items().iter().find(|t| !t.is_done()).map(|t| t.id.clone());
                h.state_mut().shell.run(Cmd::StartTimer(task.expect("the example has tasks")));
                h.run_steps(3);
            },
            reach: true,
            look: true,
        },
    ]
}
