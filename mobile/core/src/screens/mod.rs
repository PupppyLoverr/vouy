mod code;
mod crew;
mod home;
mod knows;
pub mod outside;
mod settings;
mod studio;
mod tasks;
mod voice;
pub mod write;

use serde_json::Value;

use crate::app::{App, Cx, Event, How, Route, Screen};
use crate::kit;
use crate::ui::{Mood, Node};

pub type Answer = Option<Result<Value, String>>;

pub fn build(route: &Route) -> Box<dyn Screen> {
    let all = [home::build, write::build, tasks::build, voice::build, code::build, studio::build, crew::build, knows::build, settings::build];
    all.iter().find_map(|b| b(route)).unwrap_or_else(|| Box::new(Soon(route.clone())))
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    let all = [code::demo, knows::demo, write::demo, tasks::demo, voice::demo, studio::demo, crew::demo, settings::demo];
    all.iter().find_map(|d| d(op, ask))
}

pub fn preview(name: &str, app: &mut App) {
    crate::demo::on_a_desk(app.wide());
    code::reset();
    knows::reset();
    voice::reset();
    studio::reset();
    crew::reset();
    settings::reset();
    app.core.start_demo();
    knows::sample_pet(app);
    crate::core::play_day(Some(crate::demo::NOW), true);
    app.open(Route::Home);
    let all =
        [home::preview, write::preview, tasks::preview, voice::preview, code::preview, studio::preview, crew::preview, knows::preview, settings::preview];
    let _ = all.iter().any(|p| p(name, app));
}

pub fn wide(route: &Route, app: &mut App) -> Option<Box<dyn Screen>> {
    studio::wide(route, app)
}

pub fn url(url: &str, app: &mut App) {
    let later = url.to_string();
    if settings::hold(app, move |app| home::url(&later, app)) {
        return;
    }
    home::url(url, app);
}

pub fn calling() -> bool {
    voice::live::on()
}

pub fn unseen(app: &mut App) {
    voice::live::unseen(app);
}

pub fn note(id: &str, action: &str, text: &str, app: &mut App) {
    let (i, a, t) = (id.to_string(), action.to_string(), text.to_string());
    if !matches!(action, "allow" | "deny" | "dismiss" | "reply") && settings::hold(app, move |app| settings::note(&i, &a, &t, app)) {
        return;
    }
    settings::note(id, action, text, app);
}

pub fn heard(event: &Event, app: &mut App) {
    home::heard(event, app);
    write::heard(event, app);
    settings::heard(event, app);
    voice::heard(event, app);
}

#[cfg(test)]
pub fn agreed(app: &mut App, server: &str, names: Vec<String>) {
    home::tell(app, server, names);
}

pub fn dropped(server: &str, app: &mut App) {
    home::dropped(app, server);
    code::projects_dropped(app, server);
    settings::alerts_dropped(app, server);
}

pub fn tick(app: &mut App) {
    voice::tick(app);
}

pub fn camera(app: &mut App) {
    app.open(Route::Write);
    app.cmd(crate::app::Cmd::Pick { source: crate::app::Source::Camera, many: false });
}

pub fn call_bar(app: &App) -> Option<Node> {
    voice::bar(app)
}

struct Soon(Route);

impl Screen for Soon {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let name = format!("{:?}", self.0);
        if self.0.how() == How::Sheet {
            return kit::sheet(cx, &name, None, [kit::empty(&t, Mood::Idle, "Not built yet", "")]);
        }
        kit::page(cx, kit::list(cx, "", 160., [kit::empty(&t, Mood::Idle, &name, "Not built yet")]), [kit::top(cx, kit::back(&t), "", "", None)])
    }
}

