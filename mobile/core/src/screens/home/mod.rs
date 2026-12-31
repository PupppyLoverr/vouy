mod demo;
mod look;
mod main;
mod more;
mod side;
mod start;
mod states;
mod tint;
mod words;
#[cfg(test)]
mod fuzz;

use serde_json::Value;

use super::Answer;
use crate::app::{App, CrewStyle, Event, How, Mode, Part, Route, Screen, Wall};

pub use demo::spare;
#[allow(unused_imports)]
pub use main::chat_wall;
pub use states::tasks_state;
pub use words::{open_first, wants};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Seen {
    pub task: Option<String>,
    pub shut: Vec<String>,
    pub photo: Option<String>,
    pub token: Option<String>,
    pub sandbox: bool,
}

impl Part for Seen {
    const NAME: &'static str = "seen";
}

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Welcome => Box::new(start::Welcome),
        Route::Scan => Box::new(start::Scan::default()),
        Route::Confirm(what) => Box::new(start::Confirm::new(what)),
        Route::Home => Box::new(main::Home),
        Route::More => Box::new(more::More),
        Route::Side => Box::new(side::Side),
        Route::Backdrop => Box::new(look::Backdrop),
        Route::Adjust => Box::new(look::Adjust::default()),
        Route::Colour => Box::new(look::Colour),
        Route::Photo => Box::new(look::Photo),
        Route::CrewLook => Box::new(look::CrewLook),
        _ => return None,
    })
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    demo::answer(op, ask)
}

fn walls(app: &mut App, wall: Wall) {
    app.set_style(|s| s.wall = wall);
}

pub fn preview(name: &str, app: &mut App) -> bool {
    states::calm();
    let plain = Wall::default();
    match name {
        "XWelcome" => {
            app.core.remove_server(crate::demo::ID.into());
            app.open(Route::Welcome);
        }
        "XScan" => {
            app.core.remove_server(crate::demo::ID.into());
            app.open(Route::Welcome);
            app.open(Route::Scan);
        }
        "XConfirm" => {
            app.open(Route::Welcome);
            let found = start::Found {
                id: crate::demo::ID.into(),
                name: "Office Mac mini".into(),
                place: "office.local:7332".into(),
                provider: Some("claude".into()),
                pinned: true,
            };
            app.present(start::Confirm::shown(found), How::Push);
        }
        "XHome" | "XHomeL" => {
            walls(app, plain);
            if name == "XHomeL" {
                app.set_style(|s| s.mode = Mode::Light);
            }
            app.open(Route::Home);
        }
        "XPhoto" => {
            walls(app, Wall { name: "photo".into(), photo: Some("asset:demo-photo".into()), dim: 0.22, ..Wall::default() });
            app.open(Route::Home);
        }
        "XGrain" => {
            walls(app, Wall { name: "peaks".into(), dim: 0.44, ..Wall::default() });
            app.open(Route::Home);
        }
        "XVouy" => {
            walls(app, Wall { name: "vouy".into(), ..Wall::default() });
            app.open(Route::Home);
        }
        "XChatBg" => {
            walls(app, plain);
            app.set_style(|s| s.chat_wall = Some(Wall { name: "vouy".into(), dim: 0.5, ..Wall::default() }));
            app.open(Route::Tasks);
            app.open(Route::Task(format!("{}/button", crate::demo::ID)));
        }
        "XEmpty" | "XOffline" => {
            states::pretend(if name == "XEmpty" { states::Show::Empty } else { states::Show::Away(crate::demo::NOW - 60) });
            app.open(Route::Tasks);
        }
        "XSide" => {
            walls(app, plain);
            app.parts.set::<Seen>(|s| s.task = Some(format!("{}/button", crate::demo::ID)));
            app.open(Route::Home);
            app.open(Route::Side);
        }
        "XPlaces" => app.open(Route::More),
        "XBack" => {
            walls(app, plain);
            app.open(Route::More);
            app.open(Route::Backdrop);
        }
        "XAdjust" => {
            let wall = Wall { name: "photo".into(), photo: Some("asset:demo-photo".into()), dim: 0.22, take: true, ..Wall::default() };
            app.set_style(|s| s.chat_wall = Some(wall.clone()));
            walls(app, wall);
            app.open(Route::More);
            app.open(Route::Adjust);
        }
        "XColour" => {
            app.open(Route::More);
            app.open(Route::Colour);
        }
        "XCrewLook" => {
            app.set_style(|s| s.crew = CrewStyle::Characters);
            app.open(Route::More);
            app.open(Route::CrewLook);
        }
        _ => return false,
    }
    true
}

fn plain(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn url(url: &str, app: &mut App) {
    let url = url.trim();
    if let Some(id) = url.strip_prefix("vouy://task/") {
        let (server, id) = match id.trim_end_matches('/').split_once('/') {
            Some((server, id)) => (server.to_string(), id),
            None => (app.here(), id.trim_end_matches('/')),
        };
        if plain(&server) && plain(id) {
            app.go_to_server(&server);
            app.open(Route::Task(format!("{server}/{id}")));
        }
        return;
    }
    if let Some(place) = url.strip_prefix("vouy://").filter(|_| !app.servers().is_empty()) {
        let place = place.trim_end_matches('/');
        let to = match place {
            "home" | "" => Some(Route::Home),
            "tasks" => Some(Route::Tasks),
            "needs" => Some(Route::Needs),
            "crew" => Some(Route::Crew),
            "new" => Some(Route::Write),
            "voice" => Some(Route::Voice(None)),
            _ => place.strip_prefix("crew/").filter(|id| plain(id)).map(|id| Route::Chat(format!("crew:{id}"))),
        };
        if let Some(to) = to {
            return app.open(to);
        }
        if place == "camera" {
            return super::camera(app);
        }
    }
    match app.core.read_link(url.into()) {
        Ok(_) => app.present(start::Confirm::outside(url), How::Push),
        Err(why) => {
            app.open(if app.servers().is_empty() { Route::Welcome } else { Route::Home });
            app.sorry(why.to_string());
        }
    }
}

pub fn heard(event: &Event, app: &mut App) {
    if let Event::Start { screen: None, .. } = event {
        look::keep_walls(app);
    }
    if let Event::Token { token, sandbox } = event {
        let (token, sandbox) = (token.clone(), *sandbox);
        app.parts.set::<Seen>(|s| {
            s.token = Some(token);
            s.sandbox = sandbox;
        });
    }
}
