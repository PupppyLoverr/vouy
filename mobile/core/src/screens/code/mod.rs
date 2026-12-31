mod browser;
pub mod changes;
mod commit;
mod demo;
mod file;
mod files;
pub mod look;
mod paint;
mod projects;
mod sim;
mod undo;
mod worktrees;
#[cfg(test)]
mod fuzz;

pub use projects::dropped as projects_dropped;

use serde_json::Value;

use super::Answer;
use crate::app::{App, Did, Route, Screen};

pub fn projects(cx: &mut crate::app::Cx) -> Option<usize> {
    projects::count(cx)
}

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Projects => Box::new(projects::Projects),
        Route::Project(path) => Box::new(projects::Project { path: path.clone() }),
        Route::Worktrees(path) => Box::new(worktrees::Worktrees { path: path.clone() }),
        Route::Changes(path) => Box::new(changes::Changes::new(path)),
        Route::Commit(path) => Box::new(commit::Commit::new(path)),
        Route::Undo(key) => Box::new(undo::Undo { key: key.clone() }),
        Route::Files(root, sub) => Box::new(files::Files { root: root.clone(), sub: sub.clone() }),
        Route::File(root, file) => Box::new(file::File::new(root, file)),
        Route::Browser(url) => Box::new(browser::Browser::new(url.clone())),
        Route::Sim => Box::new(sim::Simulator::new()),
        _ => return None,
    })
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    demo::answer(op, ask)
}

pub fn reset() {
    demo::reset();
}

pub fn preview(name: &str, app: &mut App) -> bool {
    let aurora = "/work/aurora".to_string();
    match name {
        "XProjects" => app.open(Route::Projects),
        "XProject" => app.open(Route::Project(aurora)),
        "XWorktrees" => app.open(Route::Worktrees(aurora)),
        "XChanges" => app.open(Route::Changes(aurora)),
        "XCommit" => {
            app.open(Route::Changes(aurora.clone()));
            app.open(Route::Commit(aurora));
        }
        "XUndo" => app.open(Route::Undo("button".into())),
        "XFiles" => app.open(Route::Files(aurora, "src/ui".into())),
        "XFile" => app.open(Route::File(aurora, "src/ui/card.rs".into())),
        "XBrowser" => {
            app.open(Route::Browser(Some("http://localhost:3000/".into())));
            for text in browser::DEMO_ERRORS {
                app.from_web(Did::Console { level: "error".into(), text: text.into() });
            }
        }
        "XSim" => app.open(Route::Sim),
        _ => return false,
    }
    true
}
