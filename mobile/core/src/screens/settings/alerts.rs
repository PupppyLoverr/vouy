use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use x25519_dalek::{PublicKey, StaticSecret};

use super::parts::Push;
use super::sheets::choose;
use super::{nav, page, quiet, sw};
use crate::app::{App, Asked, Cmd, Cx, Event, Need, Route, Screen};
use crate::core::Task;
use crate::kit;
use crate::ui::Node;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Quiet {
    pub on: bool,
    pub from: u32,
    pub to: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Kinds {
    pub ask: bool,
    pub done: bool,
    pub failed: bool,
    pub tides: String,
    pub progress: bool,
    pub hide: bool,
    pub sound: String,
    pub quiet: Quiet,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Info {
    pub relay: bool,
    pub why: Option<String>,
    pub registered: bool,
    pub alerts: Kinds,
    pub tides_labels: HashMap<String, String>,
    pub sounds: Vec<Sound>,
}

pub struct Alerts;

const TOPIC: &str = "uy.vo.mobile";
const KEY: &str = "push-key";

fn random_bytes<const N: usize>() -> Option<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).ok().map(|()| b)
}

pub fn leave(app: &mut App, id: &str) {
    let Some(s) = app.servers().into_iter().find(|s| s.id == id) else { return };
    if s.demo || s.line != crate::core::Connection::Online {
        return app.remove_server(id);
    }
    let device = device(app);
    let work = app.core.call(id, json!({"op": "machine.leave", "device": device}));
    let id = id.to_string();
    app.spawn(async move { tokio::time::timeout(std::time::Duration::from_secs(5), work).await }, move |app, _| app.remove_server(&id));
}

pub fn dropped(app: &mut App, server: &str) {
    app.parts.set::<Push>(|p| p.said.retain(|s| s != server));
}

pub fn device(app: &mut App) -> String {
    let id = app.parts.get::<Push>().device.clone();
    if !id.is_empty() {
        return id;
    }
    let Some(raw) = random_bytes::<12>() else { return id };
    let id: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let keep = id.clone();
    app.parts.set::<Push>(|p| p.device = keep);
    id
}

fn public_key(app: &mut App) -> Option<String> {
    let secret = match app.secret(KEY).and_then(|s| STANDARD.decode(s).ok()).and_then(|b| <[u8; 32]>::try_from(b).ok()) {
        Some(s) => s,
        None => {
            let s = random_bytes::<32>()?;
            if !app.keep_secret(KEY, &STANDARD.encode(s)) {
                return None;
            }
            s
        }
    };
    Some(STANDARD.encode(public(&secret)))
}

#[derive(Clone, Debug, Default)]
pub struct Choices {
    pub ask: bool,
    pub done: bool,
    pub failed: bool,
    pub progress: bool,
    pub hide: bool,
    pub quiet: bool,
    pub pushed: bool,
}

pub fn alerts_now(app: &mut App) -> Option<Choices> {
    let id = device(app);
    let info = app.get::<Info>("push.get", json!({"device": id})).data?;
    let a = &info.alerts;
    let minute = ((app.now() + app.zone()).rem_euclid(86_400) / 60) as u32;
    let quiet = a.quiet.on && if a.quiet.from <= a.quiet.to { (a.quiet.from..a.quiet.to).contains(&minute) } else { minute >= a.quiet.from || minute < a.quiet.to };
    Some(Choices { ask: a.ask, done: a.done, failed: a.failed, progress: a.progress, hide: a.hide, quiet, pushed: info.relay && info.registered })
}

pub fn clock(minutes: u32) -> String {
    format!("{}:{:02}", minutes / 60 % 24, minutes % 60)
}

pub fn quiet_words(q: &Quiet) -> String {
    if q.on { format!("{} to {}", clock(q.from), clock(q.to)) } else { "Off".into() }
}

fn register(app: &mut App, all: bool) {
    let p = app.parts.get::<Push>().clone();
    let Some(token) = p.token.clone() else { return };
    let Some(key) = public_key(app) else { return };
    let id = device(app);
    let tz = app.zone() / 60;
    if all {
        app.parts.set::<Push>(|p| {
            p.said.clear();
            p.tz = tz;
        });
    }
    let ask = json!({"op": "push.register", "device": id, "token": token, "key": key, "env": if p.sandbox { "sandbox" } else { "production" },
        "topic": TOPIC, "tz": tz, "name": app.device.clone()});
    for s in app.servers().into_iter().filter(|s| !s.demo && s.agreed && (all || !p.said.contains(&s.id))) {
        let mut ask = ask.clone();
        ask["server"] = json!(s.id);
        let work = app.core.call(&s.id, ask);
        let server = s.id.clone();
        app.spawn(work, move |app, got| {
            if got.is_ok() {
                app.parts.set::<Push>(|p| {
                    if !p.said.contains(&server) {
                        p.said.push(server);
                    }
                });
                app.forget("push");
            }
        });
    }
}

pub fn heard(event: &Event, app: &mut App) {
    match event {
        Event::Start { screen: None, .. } => register(app, true),
        Event::Front => {
            let changed = app.parts.get::<Push>().tz != app.zone() / 60;
            register(app, changed);
            let push = app.parts.get::<Push>();
            if push.asked && push.token.is_none() {
                app.cmd(Cmd::Ask { need: Need::Notifications });
            }
        }
        Event::Zone { .. } if app.parts.get::<Push>().tz != app.zone() / 60 => register(app, true),
        Event::Token { token, sandbox } => {
            let (token, sandbox) = (token.clone(), *sandbox);
            app.parts.set::<Push>(|p| {
                p.token = Some(token);
                p.sandbox = sandbox;
            });
            register(app, true);
            app.dirty();
        }
        Event::LiveToken { task, token } => {
            let Some((server, _)) = task.split_once('/') else { return };
            let Some(run) = app.task(task).and_then(|t| t.run_id()) else { return };
            let device = device(app);
            let work = app.core.call(server, json!({"op": "push.activity", "device": device, "run": run, "token": token}));
            app.spawn(work, |_, _| {});
        }
        Event::Allowed { need: Need::Notifications, yes } => {
            app.parts.set::<Push>(|p| p.asked = !yes);
            app.dirty();
        }
        _ => {}
    }
}

fn set(cx: &mut Cx, key: &str, value: Value) {
    let device = device(cx);
    let args = json!({"device": device});
    let (k, v) = (key.to_string(), value.clone());
    cx.guess("push.get", &args, move |got| got["alerts"][&k] = v);
    cx.save("push.set", json!({"device": device, "alerts": { key: value }}));
}

const QUIET: [(u32, u32); 4] = [(1320, 420), (1380, 480), (1260, 360), (0, 540)];

impl Screen for Alerts {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let id = device(cx);
        let got: Asked<Info> = cx.get("push.get", json!({"device": id}));
        let Some(d) = got.data.as_deref().cloned() else {
            return page(cx, kit::back(&t), "Notifications", None, vec![quiet(cx, got.busy, got.error, "push")]);
        };
        let allowed = cx.demo() || cx.parts.get::<Push>().token.is_some();
        let a = d.alerts.clone();
        let mut kids = Vec::new();
        if !allowed {
            let asked = cx.parts.get::<Push>().asked;
            let (name, cmd) = if asked { ("Open Settings", Cmd::Settings) } else { ("Allow notifications", Cmd::Ask { need: Need::Notifications }) };
            kids.push(kit::grp(&t, [nav(&t, name, "").does(move |cx| cx.cmd(cmd.clone()))]));
            let words = if asked {
                "Notifications are off for Vouy. Turn them on in the Settings app."
            } else {
                "Vouy can tell you when a task needs you, even when the app is closed."
            };
            kids.push(kit::note(&t, words));
        }
        let labels = d.tides_labels.clone();
        let tides = labels.get(&a.tides).cloned().unwrap_or_else(|| a.tides.clone());
        let on_tides = a.tides.clone();
        kids.push(
            kit::grp(
                &t,
                [
                    sw(&t, "Vouy needs you", "", a.ask).switched(|_: &mut Alerts, cx, on| set(cx, "ask", json!(on))),
                    sw(&t, "A task is done", "", a.done).switched(|_: &mut Alerts, cx, on| set(cx, "done", json!(on))),
                    sw(&t, "A task failed", "", a.failed).switched(|_: &mut Alerts, cx, on| set(cx, "failed", json!(on))),
                    nav(&t, "Tides", &tides).does(move |cx| {
                        let items = ["all", "problems", "off"].iter().filter_map(|k| labels.get(*k).map(|l| ((*k).to_string(), l.clone()))).collect();
                        choose(cx, "Tides", items, &on_tides, |cx, id| set(cx, "tides", json!(id)));
                    }),
                ],
            )
            .when(!allowed, |n| n.mt(14.)),
        );
        kids.push(
            kit::grp(
                &t,
                [
                    sw(&t, "Progress on the Lock Screen", "", a.progress).switched(|_: &mut Alerts, cx, on| set(cx, "progress", json!(on))),
                    sw(&t, "Hide details", "Shows only that Vouy needs you", a.hide).switched(|_: &mut Alerts, cx, on| set(cx, "hide", json!(on))),
                ],
            )
            .mt(14.),
        );
        let sounds = d.sounds.clone();
        let sound = sounds.iter().find(|s| s.id == a.sound).map_or_else(|| a.sound.clone(), |s| s.name.clone());
        let on_sound = a.sound.clone();
        let q = a.quiet.clone();
        kids.push(
            kit::grp(
                &t,
                [
                    nav(&t, "Sound", &sound).does(move |cx| {
                        let items = sounds.iter().map(|s| (s.id.clone(), s.name.clone())).collect();
                        choose(cx, "Sound", items, &on_sound, |cx, id| set(cx, "sound", json!(id)));
                    }),
                    nav(&t, "Quiet hours", &quiet_words(&q)).does(move |cx| {
                        let mut items = vec![("off".to_string(), "Off".to_string())];
                        let mut times: Vec<(u32, u32)> = QUIET.to_vec();
                        if q.on && !times.contains(&(q.from, q.to)) {
                            times.insert(0, (q.from, q.to));
                        }
                        items.extend(times.iter().map(|(f, to)| (format!("{f}-{to}"), quiet_words(&Quiet { on: true, from: *f, to: *to }))));
                        let on = if q.on { format!("{}-{}", q.from, q.to) } else { "off".into() };
                        choose(cx, "Quiet hours", items, &on, |cx, id| {
                            let v = match id.split_once('-') {
                                Some((f, to)) => json!({"on": true, "from": f.parse::<u32>().unwrap_or(1320), "to": to.parse::<u32>().unwrap_or(420)}),
                                None => json!({"on": false}),
                            };
                            set(cx, "quiet", v);
                        });
                    }),
                ],
            )
            .mt(14.),
        );
        if !d.relay {
            kids.push(kit::note(&t, d.why.as_deref().unwrap_or("Notifications are off on this server.")));
        } else if allowed && !cx.demo() {
            kids.push(
                kit::grp(
                    &t,
                    [nav(&t, "Send a test", "").does(move |cx| {
                        super::ask(cx, "push.test", json!({"device": id}), |app, got| match got {
                            Ok(_) => app.toast("Sent. It should arrive in a moment."),
                            Err(why) => app.sorry(why),
                        });
                    })],
                )
                .mt(14.),
            );
        }
        page(cx, kit::back(&t), "Notifications", None, kids)
    }
}

fn option(data: &Value, kind: &str, fallback: &str) -> String {
    data["options"].as_array().and_then(|l| l.iter().find(|o| o["kind"] == kind)).and_then(|o| o["id"].as_str()).unwrap_or(fallback).to_string()
}

fn failed(app: &mut App, why: &str) {
    app.cmd(Cmd::Notify {
        id: format!("vouy-answer-{}", app.now()),
        title: "Vouy couldn't send your answer".into(),
        body: why.into(),
        thread: String::new(),
        actions: false,
    });
}

fn bytes<const N: usize>(v: &Value) -> Option<[u8; N]> {
    v.as_str().and_then(|s| STANDARD.decode(s).ok()).and_then(|b| <[u8; N]>::try_from(b).ok())
}

fn public(secret: &[u8; 32]) -> [u8; 32] {
    PublicKey::from(&StaticSecret::from(*secret)).to_bytes()
}

pub fn unseal(secret: &[u8; 32], sealed: &Value) -> Option<Value> {
    use ring::{aead, hkdf};
    let epk = bytes::<32>(&sealed["epk"])?;
    let nonce = bytes::<12>(&sealed["n"])?;
    let mut data = STANDARD.decode(sealed["box"].as_str()?).ok()?;
    let shared = StaticSecret::from(*secret).diffie_hellman(&PublicKey::from(epk));
    if !shared.was_contributory() {
        return None;
    }
    let mut salt = epk.to_vec();
    salt.extend_from_slice(&public(secret));
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(shared.as_bytes());
    let okm = prk.expand(&[b"vouy push v1"], &aead::AES_256_GCM).ok()?;
    let key = aead::LessSafeKey::new(aead::UnboundKey::from(okm));
    let plain = key.open_in_place(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::empty(), &mut data).ok()?;
    serde_json::from_slice::<Value>(plain).ok().filter(Value::is_object)
}

pub fn read_note(id: &str) -> Value {
    serde_json::from_str::<Value>(id).ok().filter(Value::is_object).unwrap_or_else(|| {
        let mut parts = id.splitn(3, '/');
        match (parts.next(), parts.next()) {
            (Some(server), Some(session)) => json!({"server": server, "session": session}),
            _ => json!({}),
        }
    })
}

fn open_note(app: &App, id: &str) -> Value {
    let data = read_note(id);
    if data.get("box").is_none() {
        return data;
    }
    let secret = app.secret(KEY).and_then(|s| STANDARD.decode(s).ok()).and_then(|b| <[u8; 32]>::try_from(b).ok());
    secret.and_then(|s| unseal(&s, &data)).unwrap_or_else(|| json!({}))
}

fn note_server(app: &mut App, data: &Value, session: &str) -> String {
    let known = app.servers();
    if let Some(s) = data["server"].as_str().filter(|s| known.iter().any(|k| k.id == *s)) {
        return s.to_string();
    }
    let here = app.here();
    if session.is_empty() || app.task(&format!("{here}/{session}")).is_some() {
        return here;
    }
    app.servers().into_iter().map(|s| s.id).find(|s| app.task(&format!("{s}/{session}")).is_some()).unwrap_or(here)
}

fn noted(app: &App, data: &Value, task: Option<String>) -> Option<Arc<Task>> {
    let task = task?;
    app.task(&task).or_else(|| app.core.noted_task(task, data["cwd"].as_str().unwrap_or_default()).ok())
}

fn answered(app: &mut App, id: &str) {
    app.cmd(Cmd::Unnotify { id: id.into() });
}

pub fn note(id: &str, action: &str, text: &str, app: &mut App) {
    let data = open_note(app, id);
    let session = data["session"].as_str().unwrap_or_default().to_string();
    let server = note_server(app, &data, &session);
    let task = (!session.is_empty()).then(|| format!("{server}/{session}"));
    let key = id.to_string();
    match action {
        "dismiss" => {}
        "allow" | "deny" => {
            let sealed = read_note(id).get("box").is_some();
            let (Some(run), Some(ask), true) = (data["run"].as_str(), data["ask"].as_str(), sealed) else {
                let (s, d, t) = (server.clone(), data.clone(), task.clone());
                if !super::hold(app, move |app| open_task(app, &s, &d, t)) {
                    open_task(app, &server, &data, task);
                }
                return answered(app, id);
            };
            let choice = if action == "allow" { option(&data, "allow_once", "allow_once") } else { option(&data, "reject_once", "reject_once") };
            let open = json!({"op": "open", "session": session, "cwd": data["cwd"], "run": run});
            let answer = json!({"op": "answer", "run": run, "ask": ask, "option": choice});
            let work = app.core.errand(&server, vec![open, answer]);
            app.spawn(work, move |app, got| {
                if let Err(why) = got {
                    failed(app, &why);
                }
                answered(app, &key);
            });
        }
        "reply" => match noted(app, &data, task) {
            Some(t) if !text.trim().is_empty() => app.spawn(t.reply(text.trim().to_string()), move |app, got| {
                if let Err(why) = got {
                    failed(app, &why);
                }
                answered(app, &key);
            }),
            Some(_) => answered(app, id),
            None => {
                failed(app, "That task is not on this phone anymore.");
                answered(app, id);
            }
        },
        _ => open_task(app, &server, &data, task),
    }
}

fn open_task(app: &mut App, server: &str, data: &Value, task: Option<String>) {
    if app.servers().iter().any(|s| s.id == server) {
        app.go_to_server(server);
    }
    let found = noted(app, data, task).map(|t| t.id());
    match (data["kind"].as_str(), found) {
        (Some("tide"), _) => app.open(Route::Tides),
        (_, Some(t)) => app.open(Route::Task(t)),
        _ => app.open(Route::Tasks),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_read_as_clock() {
        assert_eq!(quiet_words(&Quiet { on: true, from: 1320, to: 420 }), "22:00 to 7:00");
        assert_eq!(quiet_words(&Quiet { on: false, from: 1320, to: 420 }), "Off");
        assert_eq!(clock(0), "0:00");
    }

    #[test]
    fn notes_are_read_from_json_or_ids() {
        let v = read_note(r#"{"kind":"ask","session":"s_81fa","run":"9c0e","ask":"hub-17"}"#);
        assert_eq!(v["run"], "9c0e");
        let v = read_note("office/s_81fa");
        assert_eq!(v["server"], "office");
        assert_eq!(v["session"], "s_81fa");
        assert!(read_note("plain").as_object().is_some_and(|o| o.is_empty()));
    }

    #[test]
    fn sealed_pushes_open_with_the_phone_key() {
        use ring::{aead, hkdf};
        let phone = [7u8; 32];
        let server = [42u8; 32];
        let epk = public(&server);
        let shared = StaticSecret::from(server).diffie_hellman(&PublicKey::from(public(&phone)));
        let mut salt = epk.to_vec();
        salt.extend_from_slice(&public(&phone));
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(shared.as_bytes());
        let okm = prk.expand(&[b"vouy push v1"], &aead::AES_256_GCM).unwrap();
        let key = aead::LessSafeKey::new(aead::UnboundKey::from(okm));
        let nonce = [3u8; 12];
        let mut data = br#"{"kind":"ask","session":"s_81fa","run":"9c0e","ask":"hub-17"}"#.to_vec();
        key.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::empty(), &mut data).unwrap();
        let sealed = json!({"v": 1, "epk": STANDARD.encode(epk), "n": STANDARD.encode(nonce), "box": STANDARD.encode(&data)});
        let open = unseal(&phone, &sealed).unwrap();
        assert_eq!(open["ask"], "hub-17");
        assert!(unseal(&[8u8; 32], &sealed).is_none());
        assert_eq!(sealed["box"], "WSnP0HkBZhGo72Xneh7tjhDyqP1kRw1I2yKZHgfH8JD0TTIrZscpirjqMWDMynRWqsDDnKEPRKZ47ampVZWRpefkmGqolVyERrDw830=");
    }
}
