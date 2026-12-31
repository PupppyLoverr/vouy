mod about;
mod accounts;
mod alerts;
mod demo;
mod guard;
mod licences;
mod main;
mod parts;
mod report;
mod servers;
mod sheets;
mod team;
mod texts;

use serde_json::Value;

pub use alerts::{Choices, alerts_now, dropped as alerts_dropped, leave, note};
pub use parts::Phone;
pub use report::report;
pub use sheets::{choose, confirm};

use super::Answer;
use crate::app::{App, Cx, Event, How, Route, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Color, Node, Role, Row, center, col, div, hex, icon, row, scroll, stack, text};

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Settings => Box::new(main::Settings),
        Route::General => Box::new(main::General),
        Route::Texts => Box::new(texts::Texts),
        Route::Alerts => Box::new(alerts::Alerts),
        Route::Servers => Box::new(servers::Servers::default()),
        Route::Server(id) => Box::new(servers::Server::new(id)),
        Route::Providers => Box::new(accounts::Providers::default()),
        Route::Own(id) => Box::new(accounts::Own::new(id.clone())),
        Route::Security => Box::new(guard::Security::default()),
        Route::About => Box::new(about::About),
        Route::Profile => Box::new(team::Profile),
        Route::TeamAdmin => Box::new(team::TeamAdmin),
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
    let light = name.ends_with("Light");
    let name = name.strip_suffix("Light").unwrap_or(name);
    let under: &[Route] = match name {
        "XSettings" => &[Route::Settings],
        "XGeneral" => &[Route::Settings, Route::General],
        "XText" => &[Route::Settings, Route::General, Route::Texts],
        "XAlerts" => &[Route::Settings, Route::Alerts],
        "XServers" => &[Route::Settings, Route::Servers],
        "XProviders" => &[Route::Settings, Route::Providers],
        "XOwn" => &[Route::Settings, Route::Providers],
        "XSecurity" => &[Route::Settings, Route::Security],
        "XAbout" => &[Route::Settings, Route::About],
        "XProfile" => &[Route::Settings, Route::Profile],
        "XTeamAdmin" => &[Route::Settings, Route::Profile, Route::TeamAdmin],
        _ => return false,
    };
    demo::reset();
    if light {
        app.set_style(|s| s.mode = crate::app::Mode::Light);
    }
    let (lock, now) = (name == "XSecurity", app.now());
    app.parts.set::<parts::Guard>(|g| {
        g.face = lock;
        g.hide = lock;
        g.away = now;
    });
    app.open(Route::More);
    for r in under {
        app.open(r.clone());
    }
    if name == "XOwn" {
        app.present(accounts::Own::sample(), How::Push);
    }
    true
}

pub fn locks(app: &mut App) -> bool {
    app.parts.get::<parts::Guard>().face
}

pub fn hold(app: &mut App, then: impl FnOnce(&mut App) + Send + 'static) -> bool {
    guard::front(app);
    guard::hold(then)
}

pub fn heard(event: &Event, app: &mut App) {
    match event {
        Event::Start { .. } => {
            guard::started(app);
            main::started(app);
        }
        Event::Front => guard::front(app),
        Event::Back => guard::back(app),
        _ => {}
    }
    alerts::heard(event, app);
}

pub fn head(t: &Theme, words: &str) -> Node {
    row().mt(14.).px(34.).h(34.).text_size(16.).color(t.muted).child(text(words.to_string()).one_line())
}

pub fn ico(t: &Theme, name: &str, size: f32) -> Node {
    center().w(26.).shrink0().child(icon(name, size).color(t.soft))
}

pub fn more(t: &Theme, value: &str) -> Node {
    if value.is_empty() { kit::chev(t) } else { kit::val(t, value) }
}

pub fn room(cx: &Cx) -> f32 {
    (cx.room.w.min(600.) - 230.).clamp(90., 260.)
}

pub fn cut(t: &Theme, value: &str, most: f32) -> Node {
    row().child(text(value.to_string()).one_line().max_w(most).mr(6.)).child(kit::chev(t))
}

pub fn nav(t: &Theme, title: &str, value: &str) -> Node {
    kit::line(title, "").right(more(t, value)).node(t).role(Role::Button)
}

pub fn sw(t: &Theme, title: &str, sub: &str, on: bool) -> Node {
    kit::line(title, sub).right(kit::tog(t, on)).node(t).say(title.to_string())
}

pub fn long(t: &Theme, rows: Vec<Row>) -> Node {
    col().mx(16.).py(4.).bg(t.fill).round(16.).clip().child(stack(0., rows))
}

pub fn lined(t: &Theme, first: bool, n: Node) -> Node {
    if first { n } else { col().child(div().h(1.).mx(18.).bg(t.line)).child(n) }
}

pub fn red(t: &Theme, words: &str) -> Node {
    row().min_h(52.).px(18.).role(Role::Button).child(text(words.to_string()).font(17., 24.).color(t.bad).one_line())
}

pub fn letter(name: &str, color: &str, size: f32, font: f32) -> Node {
    let first = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    center().size(size).shrink0().round(size / 2.).bg(read_color(color)).color(hex(0xffffff)).child(text(first).font(font, font * 1.3).weight(600))
}

pub fn read_color(s: &str) -> Color {
    u32::from_str_radix(s.trim().trim_start_matches('#'), 16).map_or(hex(0x31518a), hex)
}

pub fn page(cx: &Cx, left: Node, title: &str, right: Option<Node>, kids: Vec<Node>) -> Node {
    let top = row().min_h(40.).px(24.).child(kit::hi(title.to_string(), 26.).font(26., 34.).flex1().one_line());
    let body = col().w_full().max_w(720.).pt(cx.room.top + 63.).pb(150.).child(top).child(div().h(12.)).kids(kids);
    let list = scroll().inset(0.).key("list").child(col().items_center().child(body));
    kit::page(cx, list, [kit::top(cx, left, "", "", right), kit::tabs_only(cx, Tab::More)])
}

pub fn quiet(cx: &Cx, busy: bool, error: Option<String>, area: &'static str) -> Node {
    let t = cx.t;
    match error {
        Some(why) if !busy || why == crate::app::SLOW_WORDS => col()
            .pb(24.)
            .child(kit::failed(&t, &why))
            .child(row().px(40.).mt(18.).child(kit::bt(&t, "Try again", kit::Look::Fill).does(move |cx| cx.forget(area)))),
        _ => kit::loading(&t),
    }
}

pub fn refused(app: &mut App, head: &str, words: &str) {
    super::code::look::Sure::ask(app, head, words, "Open Settings", false, |cx| cx.cmd(crate::app::Cmd::Settings));
}

pub fn no_mic(app: &mut App) {
    refused(app, "Vouy can't hear you", "The microphone or speech recognition is off for Vouy. Turn both on in the Settings app, then come back.");
}

pub fn pill(t: &Theme, words: &str) -> Node {
    kit::glass(row().h(44.).px(17.).shrink0().text_size(16.).weight(500).color(t.text).role(Role::Button), t, 22.).child(text(words.to_string()))
}

pub fn ask(app: &mut App, op: &str, args: serde_json::Value, then: impl FnOnce(&mut App, Result<Value, String>) + Send + 'static) {
    let server = app.here();
    ask_at(app, &server, op, args, then);
}

pub fn ask_at(app: &mut App, server: &str, op: &str, args: serde_json::Value, then: impl FnOnce(&mut App, Result<Value, String>) + Send + 'static) {
    let server = server.to_string();
    let work = app.core.call(&server, with_op(args, op));
    let area = op.split('.').next().unwrap_or(op).to_string();
    app.spawn(work, move |app, got| {
        app.forget_at(&server, &area);
        then(app, got);
        app.dirty();
    });
}

fn with_op(args: Value, op: &str) -> Value {
    let mut v = if args.is_object() { args } else { serde_json::json!({}) };
    v["op"] = serde_json::json!(op);
    v
}
