use serde::Deserialize;
use serde_json::{Value, json};

use super::parts::{self, Phone};
use super::sheets::choose;
use super::{ico, letter, nav, page, sw};
use crate::app::{App, CrewStyle, Cx, Route, Screen};
use crate::kit;
use crate::screens::voice::VoiceSet;
use crate::ui::{Node, Role, col, row, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Me {
    pub name: String,
    pub initial: String,
    pub color: String,
    pub picture: Option<String>,
    pub does: String,
    pub use_name: bool,
    pub team: Option<String>,
    #[serde(deserialize_with = "crate::kit::or_default")]
    pub role: String,
    #[serde(deserialize_with = "crate::kit::or_default")]
    pub role_label: String,
    #[serde(deserialize_with = "crate::kit::or_default")]
    pub signin: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Count {
    pub accounts: Vec<Value>,
}

pub struct Settings;

fn wall_name(cx: &mut Cx) -> String {
    let style = cx.style();
    if style.wall.photo.is_some() {
        return "Photo".into();
    }
    let mut c = style.wall.name.chars();
    c.next().map_or_else(|| "Plain".into(), |f| f.to_uppercase().chain(c).collect())
}

pub fn avatar(me: &Me, size: f32, font: f32) -> Node {
    match &me.picture {
        Some(p) if p.starts_with("data:image/") => crate::ui::image(p.clone()).size(size).shrink0().round(size / 2.),
        _ => letter(&me.name, &me.color, size, font),
    }
}

impl Screen for Settings {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let me: crate::app::Asked<Me> = cx.get("team.me", json!({}));
        let accounts: crate::app::Asked<Count> = cx.get("accounts.list", json!({}));
        let me = me.data.as_deref().cloned().unwrap_or_else(|| Me { name: "You".into(), color: "#31518a".into(), ..Default::default() });
        let sub = me.team.clone().unwrap_or_else(|| me.signin.clone());
        let you = row()
            .gap(10.)
            .mt(-2.)
            .pad(0., 34., 12., 24.)
            .role(Role::Button)
            .say("Your profile")
            .child(avatar(&me, 42., 18.))
            .child(
                col()
                    .flex1()
                    .child(text(me.name.clone()).font(20., 24.).weight(600).track(-0.3).one_line())
                    .when(!sub.is_empty(), |n| n.child(text(sub).font(15., 20.).color(t.muted).one_line())),
            )
            .child(kit::chev(&t))
            .go(Route::Profile);
        let crew = if cx.style().crew == CrewStyle::Simple { "Simple" } else { "Characters" };
        let wall = wall_name(cx);
        let line = |name: &str, title: &str, value: &str, to: Route| {
            kit::line(title, "").left(ico(&t, name, 22.)).right(super::more(&t, value)).node(&t).role(Role::Button).go(to)
        };
        let servers = super::servers::count(cx).to_string();
        let n = accounts.data.as_ref().map(|a| a.accounts.len().to_string()).unwrap_or_default();
        let look = kit::grp(
            &t,
            [
                line("image", "Background", &wall, Route::Backdrop),
                line("palette", "Colours and text", "", Route::Colour),
                line("crew", "Crew", crew, Route::CrewLook),
                line("settings", "General", "", Route::General),
                line("bell", "Notifications", "", Route::Alerts),
            ],
        );
        let work = kit::grp(
            &t,
            [
                line("server", "Servers", &servers, Route::Servers),
                line("key", "AI accounts", &n, Route::Providers),
                line("gauge", "How Vouy works", "", Route::Runtime),
                line("download", "Bring your chats", "", Route::Import),
            ],
        )
        .mt(14.);
        let rest =
            kit::grp(&t, [line("lock", "Privacy and security", "", Route::Security), line("info", "About", super::about::version(), Route::About)]).mt(38.);
        let search = kit::circ(&t, "search", "Search").go(Route::Search);
        page(cx, kit::close(&t), "Settings", Some(search), vec![you, look, work, rest])
    }
}

pub struct General;

fn set(cx: &mut Cx, f: impl FnOnce(&mut Phone)) {
    cx.parts.set::<Phone>(f);
    apply(cx);
}

pub fn apply(app: &mut App) {
    let p = app.parts.get::<Phone>().clone();
    kit::tab_look(p.names, p.tabs != "no-crew");
    app.dirty();
}

pub fn started(app: &mut App) {
    apply(app);
    let start = app.parts.get::<Phone>().start.clone();
    if app.servers().is_empty() {
        return;
    }
    match start.as_str() {
        "tasks" => app.open(Route::Tasks),
        "crew" => app.open(Route::Crew),
        _ => {}
    }
}

fn pick(cx: &mut Cx, head: &str, all: &[(&str, &str)], on: &str, f: fn(&mut Phone, String)) {
    choose(cx, head, parts::choices(all), on, move |cx, id| {
        let id = id.to_string();
        set(cx, |p| f(p, id));
    });
}

impl Screen for General {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let p = cx.parts.get::<Phone>().clone();
        let texts: crate::app::Asked<Bridges> = cx.get("texts.get", json!({}));
        let bridges = texts.data.as_ref().map(|d| d.on_names()).unwrap_or_default();
        let (lang, start, tabs, steps, voice, answers) =
            (p.language.clone(), p.start.clone(), p.tabs.clone(), p.steps.clone(), cx.parts.get::<VoiceSet>().voice.to_lowercase(), p.answers.clone());
        let first = kit::grp(
            &t,
            [
                nav(&t, "Language", &parts::name_of(&parts::LANGUAGES, &p.language))
                    .does(move |cx| pick(cx, "Language", &parts::LANGUAGES, &lang, |p, v| p.language = v)),
                nav(&t, "Start on", &parts::name_of(&parts::STARTS, &p.start)).does(move |cx| pick(cx, "Start on", &parts::STARTS, &start, |p, v| p.start = v)),
                nav(&t, "Tabs", &parts::name_of(&parts::TABS, &p.tabs)).does(move |cx| pick(cx, "Tabs", &parts::TABS, &tabs, |p, v| p.tabs = v)),
                sw(&t, "Names under the tabs", "", p.names).switched(|_: &mut General, cx, on| set(cx, |p| p.names = on)),
            ],
        );
        let second = kit::grp(
            &t,
            [
                nav(&t, "Steps in chats", &parts::name_of(&parts::STEPS, &p.steps))
                    .does(move |cx| pick(cx, "Steps in chats", &parts::STEPS, &steps, |p, v| p.steps = v)),
                nav(&t, "Text Vouy", &bridges).go(Route::Texts),
            ],
        )
        .mt(14.);
        let third = kit::grp(
            &t,
            [
                nav(&t, "Voice", &parts::name_of(&parts::VOICES, &voice)).does(move |cx| {
                    choose(cx, "Voice", parts::choices(&parts::VOICES), &voice, |cx, id| {
                        let name = parts::name_of(&parts::VOICES, id);
                        cx.parts.set::<VoiceSet>(|v| v.voice = name);
                        let id = id.to_string();
                        set(cx, |p| p.voice = id);
                    });
                }),
                nav(&t, "Answers in a call", &parts::name_of(&parts::ANSWERS, &p.answers))
                    .does(move |cx| pick(cx, "Answers in a call", &parts::ANSWERS, &answers, |p, v| p.answers = v)),
                sw(&t, "Read answers out loud", "", p.aloud).switched(|_: &mut General, cx, on| set(cx, |p| p.aloud = on)),
            ],
        )
        .mt(14.);
        page(cx, kit::back(&t), "General", None, vec![first, second, third])
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Bridge {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub ready: bool,
    pub sub: String,
    pub why: Option<String>,
    pub bot: Option<String>,
    pub senders: u32,
    pub code: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct May {
    pub any_model: bool,
    pub files: bool,
    pub commands: String,
    pub commands_label: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Bridges {
    pub bridges: Vec<Bridge>,
    pub may: May,
    pub projects: Vec<String>,
    pub project: String,
}

impl Bridges {
    fn on_names(&self) -> String {
        let on: Vec<String> = self
            .bridges
            .iter()
            .filter(|b| b.on)
            .enumerate()
            .map(|(i, b)| if i > 0 && b.id == "email" { "email".to_string() } else { b.name.clone() })
            .collect();
        match on.as_slice() {
            [] => "Off".into(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_names_read_as_a_list() {
        let b = |id: &str, name: &str, on: bool| Bridge { id: id.into(), name: name.into(), on, ..Default::default() };
        let all = |l: Vec<Bridge>| Bridges { bridges: l, ..Default::default() }.on_names();
        assert_eq!(all(vec![b("telegram", "Telegram", false)]), "Off");
        assert_eq!(all(vec![b("telegram", "Telegram", true), b("email", "Email", true)]), "Telegram and email");
        assert_eq!(all(vec![b("telegram", "Telegram", true), b("imessage", "iMessage", true), b("email", "Email", true)]), "Telegram, iMessage and email");
    }
}
