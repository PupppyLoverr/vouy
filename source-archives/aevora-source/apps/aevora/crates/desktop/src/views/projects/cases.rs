//! What the tests of the whole window look at here, and in the search and the
//! trash.

use crate::App;
use crate::route::{ProjectTab, Route};
use crate::shell::{Cmd, Shell};
use crate::views::cases::Case;
use core_model::{Id, Ref, RefKind};
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn tab(shell: &Shell, tab: ProjectTab) -> Route {
    let pages = |id: &Id| shell.ws.pages.iter().filter(|p| p.project.as_ref() == Some(id)).count();
    let fullest = shell.ws.projects.items().iter().max_by_key(|p| pages(&p.id));
    fullest.map_or(Route::Projects, |p| Route::Project(p.id.clone(), tab))
}

fn nothing(_: &mut Harness<'static, App>) {}

pub fn cases() -> Vec<Case> {
    let case = |name, route, act| Case { name, route, act, reach: true, look: true };
    vec![
        case("projects", |_| Route::Projects, nothing),
        case("project", |shell| tab(shell, ProjectTab::Overview), nothing),
        case(
            "project-progress",
            |shell| tab(shell, ProjectTab::Overview),
            |h| {
                h.state_mut().shell.run(Cmd::ToggleInspector);
                h.run_steps(4);
            },
        ),
        case("project-tasks", |shell| tab(shell, ProjectTab::Tasks), nothing),
        case("project-calendar", |shell| tab(shell, ProjectTab::Calendar), nothing),
        case("project-pages", |shell| tab(shell, ProjectTab::Pages), nothing),
        case("project-canvases", |shell| tab(shell, ProjectTab::Canvases), nothing),
        case(
            "search",
            |_| Route::Search,
            |h| {
                h.get_by_role_and_label(Role::TextInput, "Search everything").type_text("garden");
                h.run_steps(4);
            },
        ),
        case("search-empty", |_| Route::Search, nothing),
        case(
            "trash",
            |_| Route::Trash,
            |h| {
                let ws = &mut h.state_mut().shell.ws;
                let tasks: Vec<Ref> =
                    ws.tasks.items().iter().take(3).map(|t| Ref::new(RefKind::Task, t.id.clone())).collect();
                ws.remove(&tasks);
                h.run_steps(4);
            },
        ),
    ]
}
