use std::sync::Arc;

use serde_json::{Value, json};

use crate::app::{Cx, Route, Screen};
use crate::kit::{self, Tab};
use crate::ui::{Node, Role, col, div, row, space};

use super::words;

pub struct More;

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn ask(cx: &mut Cx, op: &str, args: Value) -> Option<Arc<Value>> {
    cx.get::<Value>(op, args).data
}

pub fn counts(cx: &mut Cx) -> [String; 9] {
    let projects = ask(cx, "files.projects", json!({})).map(|v| list(&v, "projects").len().to_string()).unwrap_or_default();
    let studio = ask(cx, "studio.list", json!({})).map(|v| things(list(&v, "items").len())).unwrap_or_default();
    let site = ask(cx, "sites.list", json!({}))
        .and_then(|v| list(&v, "sites").first().and_then(|s| s.get("url")).and_then(Value::as_str).map(str::to_string))
        .unwrap_or_default();
    let tides = ask(cx, "tides.list", json!({}))
        .map(|v| {
            let n = list(&v, "tides").iter().filter(|t| t.get("running").and_then(Value::as_bool) == Some(true)).count();
            if n > 0 { format!("{n} running") } else { String::new() }
        })
        .unwrap_or_default();
    let first = ask(cx, "flock.list", json!({})).and_then(|v| list(&v, "flocks").first().and_then(|f| f.get("id")).and_then(Value::as_str).map(str::to_string));
    let flock = first
        .and_then(|id| ask(cx, "flock.get", json!({"flock": id})))
        .map(|f| {
            let parts = list(&f, "parts");
            let done = parts.iter().filter(|p| p.get("state").and_then(Value::as_str) == Some("done")).count();
            if parts.is_empty() { String::new() } else { format!("{done} of {} done", parts.len()) }
        })
        .unwrap_or_default();
    let admin = ask(cx, "team.me", json!({})).is_some_and(|v| v.get("role").and_then(Value::as_str) != Some("member"));
    let memory = admin
        .then(|| ask(cx, "knows.memory", json!({"place": "everywhere"})))
        .flatten().map(|v| list(&v, "items").len().to_string()).unwrap_or_default();
    let tools = ask(cx, "knows.connectors", json!({}))
        .map(|v| {
            let n = list(&v, "items").iter().filter(|c| c.get("state").and_then(Value::as_str) == Some("ready")).count();
            if n > 0 { format!("{n} connected") } else { String::new() }
        })
        .unwrap_or_default();
    let zone = cx.zone() / 60;
    let usage = admin
        .then(|| ask(cx, "usage.get", json!({"range": "7d", "tz": zone})))
        .flatten()
        .and_then(|v| v.get("tokens").and_then(Value::as_u64))
        .filter(|n| *n > 0)
        .map(|n| format!("{} this week", words::tokens(n)))
        .unwrap_or_default();
    [projects, studio, site, tides, flock, memory, tools, usage, String::new()]
}

fn things(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => "1 thing".into(),
        n => format!("{n} things"),
    }
}

impl Screen for More {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let c = counts(cx);
        let one = |icon: &str, size: f32, name: &str, value: &str, to: Route| kit::place(&t, icon, size, name, value).role(Role::Button).say(name).go(to);
        let hair = || div().h(1.).mx(24.).my(9.).bg(t.line);
        let rows = col()
            .mt(-2.)
            .child(one("folder", 23., "Projects", &c[0], Route::Projects))
            .child(one("palette", 23., "Studio", &c[1], Route::Studio))
            .child(one("globe", 23., "Browser", &c[2], Route::Browser(None)))
            .child(hair())
            .child(one("clock", 23., "Tides", &c[3], Route::Tides))
            .child(one("subagents", 23., "Flock", &c[4], Route::Flock(None)))
            .child(hair())
            .child(one("memory", 27., "Memory", &c[5], Route::Memory))
            .child(one("plug", 23., "Extensions", &c[6], Route::Extensions))
            .child(one("gauge", 23., "Usage", &c[7], Route::Usage))
            .child(one("smile", 27., "Pet", "", Route::Pet))
            .child(one("archive", 23., "Archive", "", Route::Archive));
        let list = kit::list(cx, "More", 200., [rows]);
        let gear = kit::circ(&t, "settings", "Settings").go(Route::Settings);
        let bar = row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).key("top").child(kit::side(&t)).child(space()).child(gear);
        kit::page(cx, list, [bar, kit::dock_search(cx, Tab::More, "Search")])
    }
}
