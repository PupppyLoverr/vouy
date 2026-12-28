//! What the tests of the whole window look at here.

use crate::app::App;
use crate::route::{AgentPlace, Part, Route};
use crate::shell::Shell;
use crate::views::cases::Case;
use egui_kittest::Harness;

pub fn cases() -> Vec<Case> {
    let part = |name, route: fn(&Shell) -> Route| Case { name, route, act: stay, reach: true, look: true };
    vec![
        part("settings-general", |_| Route::Settings(Part::General)),
        part("settings-appearance", |_| Route::Settings(Part::Appearance)),
        part("settings-calendar", |_| Route::Settings(Part::CalendarAndTasks)),
        part("settings-canvas", |_| Route::Settings(Part::Canvas)),
        part("settings-agents", |_| Route::Settings(Part::Agents)),
        part("settings-data", |_| Route::Settings(Part::Data)),
        part("settings-shortcuts", |_| Route::Settings(Part::Shortcuts)),
        part("settings-about", |_| Route::Settings(Part::About)),
        part("agents", |_| Route::Agents(AgentPlace::Everything)),
        part("agents-connect", |_| Route::Agents(AgentPlace::Connect)),
    ]
}

fn stay(_: &mut Harness<'static, App>) {}
