//! Agents and the assistant: the one [`vv_tools::App`] behind them, and the door through which other programs reach the
//! open project.

use std::sync::Arc;

use gpui::{App, Global};
use vv_engine::Folders;
use vv_tools::{Door, Reception};

use crate::prefs;

struct Agents {
    app: Arc<vv_tools::App>,
    reception: Option<Reception>,
    /// Why agents cannot connect, when they should be able to.
    problem: Option<String>,
}

impl Global for Agents {}

/// Makes the tools and their session. Other programs can connect from here on, unless the user turned that off.
pub fn start(folders: Folders, cx: &mut App) -> Result<Arc<vv_tools::App>, String> {
    let app = vv_tools::App::start(folders, true)?;
    cx.set_global(Agents { app: app.clone(), reception: None, problem: None });
    if prefs::get(cx).agents {
        set_open(true, cx);
    }
    Ok(app)
}

/// Tools, approvals, activity, servers and providers.
pub fn app(cx: &App) -> Arc<vv_tools::App> {
    cx.global::<Agents>().app.clone()
}

/// Where agents connect, or None while they cannot.
pub fn door(cx: &App) -> Option<Door> {
    cx.try_global::<Agents>()?.reception.as_ref().map(|r| r.door.clone())
}

pub fn problem(cx: &App) -> Option<String> {
    cx.global::<Agents>().problem.clone()
}

/// Lets agents in, or turns them away. The choice is kept.
pub fn set_open(on: bool, cx: &mut App) {
    let a = cx.global_mut::<Agents>();
    a.problem = None;
    if !on {
        a.reception = None;
    } else if a.reception.is_none() {
        match Reception::open(&a.app) {
            Ok(r) => a.reception = Some(r),
            Err(e) => a.problem = Some(format!("Agents cannot connect: {e}")),
        }
    }
    prefs::set(cx, |p| p.agents = on);
}

/// Turns agents away before the app ends, so that nobody looks for it afterwards.
pub fn stop(cx: &mut App) {
    if cx.has_global::<Agents>() {
        cx.global_mut::<Agents>().reception = None;
    }
}
