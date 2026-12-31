mod ask;
mod chat;
mod compose;
mod inbox;
mod list;
mod md;
mod media;
mod menu;
mod plan;
mod rows;
mod side;

#[cfg(test)]
mod speed;

use std::time::Duration;

use serde_json::Value;

use super::Answer;
use crate::app::{App, Mode, Route, Screen, Wall};


pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Tasks => Box::new(list::Tasks::default()),
        Route::Task(id) => Box::new(chat::Chat::new(id, None)),
        Route::Steps(id, row) => Box::new(chat::Chat::new(id, Some(*row))),
        Route::TaskMenu(id) => Box::new(menu::TaskMenu::new(id)),
        Route::Plan(id) => Box::new(plan::Plan::new(id)),
        Route::SideChat(id) => Box::new(side::SideChat::new(id)),
        Route::Needs => Box::new(inbox::Inbox::new(inbox::Part::Now)),
        Route::History => Box::new(inbox::Inbox::new(inbox::Part::History)),
        Route::Pages => Box::new(inbox::Inbox::new(inbox::Part::Pages)),
        _ => return None,
    })
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    let path = ask["path"].as_str().filter(|p| op == "files.picture" && p.contains("/.vouy-media/"))?;
    let (kind, data) = if path.ends_with(".mp3") { ("audio/mpeg", "SUQzAwAAAAAAAHZvdXk=") } else { ("image/png", "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==") };
    Some(Ok(serde_json::json!({"path": path, "name": crate::view::base(path), "type": kind, "size": data.len(), "limit": 8_388_608, "data": data})))
}

pub fn server_of(id: &str) -> &str {
    id.split_once('/').map_or(id, |(s, _)| s)
}

pub fn session_of(id: &str) -> &str {
    id.split_once('/').map_or(id, |(_, s)| s)
}

pub fn short(server: &str) -> &str {
    server.split_whitespace().next().unwrap_or(server)
}

pub fn rel<'a>(path: &'a str, cwd: &str) -> &'a str {
    let cwd = cwd.trim_end_matches('/');
    match path.strip_prefix(cwd).and_then(|p| p.strip_prefix('/')) {
        Some(inside) if !cwd.is_empty() => inside,
        _ if path.starts_with('/') => crate::view::base(path),
        _ => path,
    }
}

pub fn refresh(cx: &mut crate::app::Cx) {
    let core = cx.core.clone();
    cx.wait(async move { core.refresh().await }, |_: &mut list::Tasks, _, ()| {});
}

const BUTTON: &str = "demo/button";

fn wait(app: &mut App, most: u64) {
    for cmd in app.settle(Duration::from_secs(most)) {
        app.cmd(cmd);
    }
}

fn ready(app: &mut App, id: &str) {
    if let Some(task) = app.task(id) {
        task.watch();
    }
    wait(app, 2);
}

pub fn preview(name: &str, app: &mut App) -> bool {
    let light = |app: &mut App| app.set_style(|s| s.mode = Mode::Light);
    match name {
        "XTasks" => app.open(Route::Tasks),
        "XTasksLight" => {
            light(app);
            app.open(Route::Tasks);
        }
        "XTask" => {
            ready(app, BUTTON);
            app.open(Route::Task(BUTTON.into()));
        }
        "XTaskL" => {
            light(app);
            ready(app, BUTTON);
            app.open(Route::Task(BUTTON.into()));
        }
        "XChatBg" => {
            app.set_style(|s| s.chat_wall = Some(Wall { name: "vouy".into(), dim: 0.5, ..Wall::default() }));
            ready(app, BUTTON);
            app.open(Route::Task(BUTTON.into()));
        }
        "XLive" => {
            ready(app, "demo/live");
            app.open(Route::Task("demo/live".into()));
        }
        "XSteps" => {
            ready(app, BUTTON);
            app.open(Route::Task(BUTTON.into()));
            wait(app, 1);
            let row = app.task(BUTTON).and_then(|t| chat::first_steps(&t.view(0)));
            app.open(Route::Steps(BUTTON.into(), row.unwrap_or(0)));
        }
        "XTaskMenu" => {
            ready(app, BUTTON);
            app.open(Route::Task(BUTTON.into()));
            app.open(Route::TaskMenu(BUTTON.into()));
        }
        "XPlan" => {
            ready(app, BUTTON);
            app.open(Route::Task(BUTTON.into()));
            app.open(Route::Plan(BUTTON.into()));
        }
        "XSideChat" => {
            ready(app, BUTTON);
            app.open(Route::Task(BUTTON.into()));
            side::remember(BUTTON, "what does the spring value actually do?", "It sets how small a card gets while you press it. At 1.0 it stays the same size, and lower numbers shrink it more.\n\nYours is 0.97, which is quite subtle. Try 0.92 if you want people to notice it.");
            app.open(Route::SideChat(BUTTON.into()));
        }
        "XAsk" => {
            ready(app, "demo/release");
            app.open(Route::Task("demo/release".into()));
        }
        "XQuestion" => {
            ready(app, "demo/pricing");
            app.open(Route::Task("demo/pricing".into()));
        }
        "XNeeds" => {
            wait(app, 2);
            app.open(Route::Needs);
        }
        "XHistory" => {
            wait(app, 2);
            app.open(Route::History);
        }
        "XPages" => {
            wait(app, 2);
            app.open(Route::Pages);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_read_short() {
        assert_eq!(rel("/work/aurora/tests/save.rs", "/work/aurora"), "tests/save.rs");
        assert_eq!(rel("/etc/hosts", "/work/aurora"), "hosts");
        assert_eq!(rel("src/a.rs", "/work/aurora"), "src/a.rs");
        assert_eq!((server_of("demo/button"), session_of("demo/button")), ("demo", "button"));
        assert_eq!(short("Office Mac mini"), "Office");
    }
}
