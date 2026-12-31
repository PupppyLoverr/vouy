use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json};

use super::demo::{HOME, forget_home, home_shown};
use super::sheets::{Save, Typed, confirm};
use super::{ico, nav, page, quiet, red};
use crate::app::{App, Asked, Cx, How, Route, Screen};
use crate::core::Connection;
use crate::kit;
use crate::ui::{Mood, Node, Role, Row, icon, one};

static SINCE: Mutex<Option<HashMap<String, i64>>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub place: String,
    pub line: Connection,
    pub since: Option<i64>,
}

fn since(id: &str, offline: bool, now: i64) -> Option<i64> {
    let mut all = SINCE.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(HashMap::new);
    if offline {
        Some(*all.entry(id.to_string()).or_insert(now))
    } else {
        all.remove(id);
        None
    }
}

pub fn entries(app: &App) -> Vec<Entry> {
    let now = app.now();
    let mut out: Vec<Entry> = app
        .servers()
        .into_iter()
        .map(|s| {
            let off = matches!(s.line, Connection::Offline);
            Entry { since: since(&s.id, off, now), id: s.id, name: s.name, place: s.place, line: s.line }
        })
        .collect();
    if app.demo() && home_shown() {
        out.push(Entry {
            id: HOME.into(),
            name: "Home server".into(),
            place: "home.example.com".into(),
            line: Connection::Offline,
            since: Some(crate::demo::NOW - 1740),
        });
    }
    out
}

pub fn count(app: &App) -> usize {
    entries(app).len()
}

pub fn status(app: &App, e: &Entry, ping: Option<u32>) -> String {
    match &e.line {
        Connection::Online => ping.map_or_else(|| "Connected".into(), |ms| format!("Connected, {ms} ms")),
        Connection::Connecting => "Connecting".into(),
        Connection::Offline => e.since.map_or_else(|| "Offline".into(), |at| format!("Offline since {}", kit::when(app, at))),
        Connection::Refused { reason } => reason.clone(),
    }
}

fn mood(line: &Connection) -> Mood {
    match line {
        Connection::Online => Mood::Done,
        Connection::Connecting => Mood::Work,
        Connection::Offline => Mood::Idle,
        Connection::Refused { .. } => Mood::Fail,
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Info {
    pub name: String,
    pub address: String,
    pub version: String,
    pub latest: Option<String>,
    pub update_ready: bool,
    pub can_update: bool,
    pub how: Option<String>,
    pub devices: u32,
    pub online: u32,
    pub admin: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Accounts {
    accounts: Vec<Value>,
}

#[derive(Default)]
pub struct Servers {
    pings: HashMap<String, u32>,
}

fn remove(cx: &mut App, e: &Entry, close: bool) {
    let (id, name) = (e.id.clone(), e.name.clone());
    confirm(
        cx,
        &format!("Remove {name}?"),
        "Its tasks are removed from this phone, and the server forgets this phone. To add it again, make a new link on the server.",
        "Remove",
        move |cx| {
            if id == HOME {
                forget_home();
            } else {
                super::alerts::leave(cx, &id);
            }
            cx.toast(format!("Removed {name}"));
            if close {
                cx.under::<Server>(|_, cx| cx.back());
            }
        },
    );
}

fn retry(cx: &mut Cx) {
    cx.core.on_foreground();
    cx.toast("Trying again");
}

fn head_row(cx: &App, e: &Entry, ping: Option<u32>) -> Node {
    let t = cx.t;
    let mut l = kit::line(e.name.clone(), status(cx, e, ping)).left(ico(&t, "server", 22.)).right(kit::face(&t, mood(&e.line), 28.));
    l.high = 68.;
    l.weight = 600;
    l.node(&t).role(Role::Button).go(Route::Server(e.id.clone()))
}

impl Servers {
    fn ping(&mut self, cx: &mut Cx) {
        let demo = cx.demo();
        for e in entries(cx).into_iter().filter(|e| e.line == Connection::Online) {
            let start = Instant::now();
            let id = e.id.clone();
            cx.post_at(&e.id, "machine.ping", json!({}), move |s: &mut Servers, cx, got| {
                if got.is_ok() {
                    let ms = if demo { 12 } else { u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX) };
                    s.pings.insert(id, ms);
                    cx.dirty();
                }
            });
        }
        if !demo {
            cx.after(10_000, |s: &mut Servers, cx| s.ping(cx));
        }
    }

    fn online(&self, cx: &mut Cx, e: &Entry, here: bool) -> Node {
        let t = cx.t;
        let info: Asked<Info> = cx.get_at(&e.id, "machine.info", json!({}));
        let accounts: Asked<Accounts> = cx.get_at(&e.id, "accounts.list", json!({}));
        let default = accounts
            .data
            .as_ref()
            .and_then(|a| a.accounts.iter().find(|r| r["default"] == true).and_then(|r| r["name"].as_str()).map(String::from))
            .unwrap_or_default();
        let info = info.data.as_deref().cloned().unwrap_or_default();
        let version = if info.version.is_empty() { "Vouy".to_string() } else { format!("Vouy {}", info.version) };
        let devices = if info.devices > 0 { info.devices.to_string() } else { String::new() };
        let (a, b, c, d) = (e.id.clone(), e.id.clone(), e.id.clone(), e.id.clone());
        let mut rows = vec![
            head_row(cx, e, self.pings.get(&e.id).copied()),
            nav(&t, "AI account", &default).does(move |cx| {
                cx.go_to_server(&a);
                cx.open(Route::Providers);
            }),
            nav(&t, &version, if info.update_ready { "Update ready" } else { "" }).does(move |cx| {
                cx.go_to_server(&b);
                cx.open(Route::About);
            }),
            nav(&t, "Phones and computers", &devices).does(move |cx| cx.present(Devices { server: c.clone() }, How::Push)),
        ];
        if !here {
            rows.push(nav(&t, "Use this server", "").does(move |cx| {
                cx.go_to_server(&d);
                cx.toast("Switched");
            }));
        }
        kit::grp(&t, rows)
    }

    fn away(cx: &App, e: &Entry) -> Node {
        let t = cx.t;
        let e2 = e.clone();
        kit::grp(
            &t,
            [
                head_row(cx, e, None),
                kit::line("Try again", "").right(icon("retry", 20.).color(t.info)).node(&t).role(Role::Button).does(retry),
                red(&t, "Remove").does(move |cx| remove(cx, &e2, false)),
            ],
        )
    }
}

impl Screen for Servers {
    fn open(&mut self, cx: &mut Cx) {
        self.ping(cx);
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let here = cx.here();
        let mut kids = Vec::new();
        for (i, e) in entries(cx).into_iter().enumerate() {
            let group = if e.line == Connection::Online { self.online(cx, &e, e.id == here) } else { Self::away(cx, &e) };
            kids.push(group.key(&e.id).when(i > 0, |n| n.mt(14.)));
            if matches!(e.line, Connection::Offline) {
                kids.push(kit::note(&t, "You can still read its tasks while it's offline."));
            }
        }
        if kids.is_empty() {
            kids.push(kit::empty(&t, Mood::Idle, "No servers yet", "Add your server with the link it shows."));
        }
        let add = kit::circ(&t, "plus", "Add a server").go(Route::Scan);
        page(cx, kit::back(&t), "Servers", Some(add), kids)
    }
}

pub struct Server {
    id: String,
}

impl Server {
    pub fn new(id: &str) -> Self {
        Self { id: id.into() }
    }
}

impl Screen for Server {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let Some(e) = entries(cx).into_iter().find(|e| e.id == self.id) else {
            return page(cx, kit::back(&t), "Server", None, vec![kit::empty(&t, Mood::Idle, "This server was removed", "")]);
        };
        let here = cx.here() == e.id;
        let (id, name) = (e.id.clone(), e.name.clone());
        let fake = id == HOME;
        let rename = nav(&t, "Name", &e.name).does(move |cx| {
            let id = id.clone();
            Typed::new("Name this server", &name, "Office Mac mini", move |cx, words| {
                if words.is_empty() {
                    return Save::Wrong("Give it a name.".into());
                }
                if id != HOME {
                    cx.core.rename_server(id.clone(), words.into());
                }
                Save::Done
            })
            .note("Only this phone sees this name.")
            .open(cx);
        });
        let mut first = vec![
            rename,
            kit::line("Address", "").right(crate::ui::text(e.place.clone()).one_line()).node(&t),
            kit::line("Status", "").right(crate::ui::text(status(cx, &e, None)).one_line()).node(&t),
        ];
        if !here && !fake && e.line == Connection::Online {
            let id = e.id.clone();
            first.push(nav(&t, "Use this server", "").does(move |cx| {
                cx.go_to_server(&id);
                cx.toast("Switched");
            }));
        }
        let mut kids = vec![kit::grp(&t, first)];
        if e.line == Connection::Online {
            let id = e.id.clone();
            kids.push(kit::grp(&t, [nav(&t, "Phones and computers", "").does(move |cx| cx.present(Devices { server: id.clone() }, How::Push))]).mt(14.));
        } else {
            kids.push(kit::grp(&t, [kit::line("Try again", "").right(icon("retry", 20.).color(t.info)).node(&t).role(Role::Button).does(retry)]).mt(14.));
        }
        let e2 = e.clone();
        kids.push(kit::grp(&t, [red(&t, "Remove").does(move |cx| remove(cx, &e2, true))]).mt(14.));
        page(cx, kit::back(&t), &e.name, None, kids)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub since: Option<i64>,
    pub online: bool,
    pub last: Option<i64>,
    pub me: bool,
    pub can_remove: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Devices2 {
    pub items: Vec<Device>,
}

pub struct Devices {
    server: String,
}

impl Devices {
    pub fn new(server: &str) -> Self {
        Self { server: server.into() }
    }
}

impl Screen for Devices {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got: Asked<Devices2> = cx.get_at(&self.server, "machine.devices", json!({}));
        let Some(d) = got.data.as_deref().cloned() else {
            return page(cx, kit::back(&t), "Phones and computers", None, vec![quiet(cx, got.busy, got.error, "machine")]);
        };
        if d.items.is_empty() {
            return page(cx, kit::back(&t), "Phones and computers", None, vec![kit::empty(&t, Mood::Idle, "Nothing linked", "")]);
        }
        let now = cx.now();
        let rows: Vec<Row> = d
            .items
            .iter()
            .enumerate()
            .map(|(i, dev)| {
                let face = match dev.kind.as_str() {
                    "phone" => "phone",
                    "computer" => "laptop",
                    _ => "user",
                };
                let sub = match (dev.me, dev.online, dev.last) {
                    (true, _, _) => "This phone".to_string(),
                    (_, true, _) => "Connected now".into(),
                    (_, _, Some(at)) => format!("Last seen {}", kit::when(cx, at)),
                    _ => "Not seen lately".into(),
                };
                let (dev, server) = (dev.clone(), self.server.clone());
                one(dev.id.clone(), crate::ui::hash((&dev.name, &sub, dev.can_remove, now / 60)), move || {
                    let mut l = kit::line(dev.name.clone(), sub.clone()).left(ico(&t, face, 22.));
                    if dev.can_remove {
                        l = l.right(crate::ui::text("Sign out").color(t.bad));
                    }
                    let (server, id, name, me) = (server.clone(), dev.id.clone(), dev.name.clone(), dev.me);
                    let line = l.node(&t).when(dev.can_remove, |n| {
                        n.role(Role::Button).does(move |cx| {
                            let (server, id) = (server.clone(), id.clone());
                            let words =
                                if me { "This phone loses its link and has to be added again." } else { "It is cut off at once and has to be linked again." };
                            confirm(cx, &format!("Sign out {name}?"), words, "Sign out", move |cx| {
                                super::ask_at(cx, &server, "machine.remove", json!({"device": id}), |app, got| match got {
                                    Ok(v) => app.toast(format!("Signed out {}", v["removed"].as_str().unwrap_or("it"))),
                                    Err(why) => app.sorry(why),
                                });
                            });
                        })
                    });
                    super::lined(&t, i == 0, line)
                })
            })
            .collect();
        let note = kit::note(&t, "Members of your team sign out in Team.");
        page(cx, kit::back(&t), "Phones and computers", None, vec![super::long(&t, rows), note])
    }
}
