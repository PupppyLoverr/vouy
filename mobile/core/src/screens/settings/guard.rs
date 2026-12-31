use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use serde_json::{Value, json};

use super::parts::{self, Guard};
use super::sheets::{choose, confirm};
use super::{nav, page, red, sw};
use crate::app::{App, Asked, Cmd, Cx, Event, How, Route, Screen};
use crate::kit::{self, Look};
use crate::ui::{Node, col, div, image, row, text};
use crate::view::RowKind;

static LOCKED: AtomicBool = AtomicBool::new(false);

type Held = Box<dyn FnOnce(&mut App) + Send>;

static HELD: std::sync::Mutex<Vec<Held>> = std::sync::Mutex::new(Vec::new());

pub fn hold(then: impl FnOnce(&mut App) + Send + 'static) -> bool {
    if !LOCKED.load(Ordering::Acquire) {
        return false;
    }
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if held.len() < 8 {
        held.push(Box::new(then));
    }
    true
}

fn let_go(app: &mut App) {
    let held = std::mem::take(&mut *HELD.lock().unwrap_or_else(|e| e.into_inner()));
    for then in held {
        then(app);
    }
}

pub fn started(app: &mut App) {
    app.parts.set::<Guard>(|g| g.here = true);
    let g = app.parts.get::<Guard>().clone();
    app.cmd(Cmd::Hide { on: g.hide || g.face });
    if g.face {
        lock(app);
    }
}

pub fn back(app: &mut App) {
    let now = app.now();
    app.parts.set::<Guard>(|g| (g.away, g.here) = (now, false));
}

pub fn front(app: &mut App) {
    let now = app.now();
    let asks = app.parts.get::<Guard>().asks(now);
    app.parts.set::<Guard>(|g| g.here = true);
    if asks {
        lock(app);
    }
}

impl Guard {
    fn asks(&self, now: i64) -> bool {
        !self.here && self.face && due(self.away, now, self.after)
    }
}

pub fn due(away: i64, now: i64, after: u32) -> bool {
    away <= 0 || now < away || now - away >= i64::from(after) * 60
}

fn lock(app: &mut App) {
    if LOCKED.swap(true, Ordering::AcqRel) {
        return;
    }
    app.present(Lock, How::Cover);
    app.cmd(Cmd::Unlock { reason: "Open Vouy".into() });
}

pub struct Lock;

impl Screen for Lock {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        col()
            .inset(0.)
            .bg(t.bg)
            .items_center()
            .pt(cx.room.h * 0.3)
            .px(40.)
            .child(image("asset:icon").size(92.).round(22.))
            .child(text("Vouy is locked").font(22., 28.).weight(600).mt(20.))
            .child(text("Use Face ID or your passcode to open it.").font(16., 23.).color(t.muted).text_center().mt(6.))
            .child(div().flex1())
            .child(
                row().w_full().pb(cx.room.bottom + 24.).child(kit::bt(&t, "Unlock", Look::Main).does(|cx| cx.cmd(Cmd::Unlock { reason: "Open Vouy".into() }))),
            )
    }

    fn event(&mut self, cx: &mut Cx, event: &Event) {
        if let Event::Unlocked { yes: true } = event {
            LOCKED.store(false, Ordering::Release);
            cx.back();
            let_go(cx.app);
        }
    }

    fn swipes(&self) -> bool {
        false
    }
}

#[derive(Default)]
pub struct Security {
    pending: bool,
    size: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Memory {
    items: Vec<Value>,
}

fn folder_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |all| {
        all.flatten()
            .map(|e| match e.file_type() {
                Ok(k) if k.is_dir() => folder_size(&e.path()),
                Ok(_) => e.metadata().map_or(0, |m| m.len()),
                Err(_) => 0,
            })
            .sum()
    })
}

pub fn size_words(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        _ => format!("{} MB", (bytes + 500_000) / 1_000_000),
    }
}

fn clear(dir: &Path) {
    if let Ok(all) = std::fs::read_dir(dir) {
        for e in all.flatten() {
            let p = e.path();
            let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
    }
}

fn export(cx: &mut Cx) {
    let mut out = String::from("# Your chats in Vouy\n");
    let mut rows = cx.tasks();
    rows.sort_by_key(|r| std::cmp::Reverse(r.updated));
    for r in rows {
        out.push_str(&format!("\n## {}\n\n{}\n", r.title, r.project));
        let Some(task) = cx.task(&r.id) else { continue };
        let view = task.view(0);
        for id in &view.order {
            let Some(row) = view.changed.iter().find(|c| c.id == *id) else {
                continue;
            };
            match &row.kind {
                RowKind::User { text, .. } => out.push_str(&format!("\n**You:** {text}\n")),
                RowKind::Answer { text, .. } => out.push_str(&format!("\n{text}\n")),
                RowKind::Steps { summary, .. } => out.push_str(&format!("\n_{summary}_\n")),
                RowKind::Notice { title, .. } => out.push_str(&format!("\n_{title}_\n")),
                RowKind::Error { text } => out.push_str(&format!("\n_{text}_\n")),
                RowKind::Media { path, .. } => out.push_str(&format!("\n_{path}_\n")),
            }
        }
    }
    let path = cx.cache.join("Vouy chats.md");
    match std::fs::write(&path, out) {
        Ok(()) => cx.cmd(Cmd::Share { text: None, url: None, path: Some(path.to_string_lossy().into_owned()) }),
        Err(_) => cx.sorry("This phone could not write the file."),
    }
}

fn from_phone(cx: &mut App) {
    confirm(cx, "Delete everything?", "Servers, keys, chats and settings are removed from this phone. Your servers keep their tasks.", "Delete", |cx| wipe(cx));
}

pub fn forget_words(owner: bool) -> &'static str {
    if owner {
        "Your tasks, including ones from the desktop app, your crew, memories, profile and notification sign-ups are deleted from it. Files in the work folder stay, and so does the data of members."
    } else {
        "Your tasks, crew, profile and notification sign-ups are deleted from it. Files you added to projects stay. You stay on the team, and nothing of other members changes."
    }
}

fn from_server(cx: &mut App, server: &str, name: &str, owner: bool) {
    let (server, name) = (server.to_string(), name.to_string());
    confirm(cx, &format!("Delete your data on {name}?"), forget_words(owner), "Delete", move |cx| {
        let (server, name) = (server.clone(), name.clone());
        confirm(cx, "Delete it for good?", "This can't be undone.", "Delete for good", move |cx| {
            let name = name.clone();
            super::ask_at(cx, &server, "team.forget", json!({}), move |app, got| match got {
                Ok(_) => app.toast(format!("Your data on {name} is deleted")),
                Err(why) => app.sorry(why),
            });
        });
    });
}

pub fn wipe(app: &mut App) {
    for s in app.servers() {
        super::alerts::leave(app, &s.id);
    }
    let _ = app.keep_secret("push-key", "");
    app.parts.wipe();
    app.drafts.clear();
    HELD.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let cache = app.cache.clone();
    clear(&cache);
    LOCKED.store(false, Ordering::Release);
    app.cmd(Cmd::Hide { on: false });
    super::main::apply(app);
    app.open(Route::Welcome);
}

fn set(cx: &mut Cx, f: impl FnOnce(&mut Guard)) {
    cx.parts.set::<Guard>(f);
    let g = cx.parts.get::<Guard>().clone();
    cx.cmd(Cmd::Hide { on: g.hide || g.face });
    cx.dirty();
}

impl Screen for Security {
    fn open(&mut self, cx: &mut Cx) {
        self.size = Some(if cx.demo() { 38_000_000 } else { folder_size(&cx.cache.clone()) });
    }

    fn event(&mut self, cx: &mut Cx, event: &Event) {
        if let Event::Unlocked { yes } = event
            && self.pending
        {
            self.pending = false;
            let yes = *yes;
            set(cx, |g| g.face = yes);
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let g = cx.parts.get::<Guard>().clone();
        let memory: Asked<Memory> = cx.get("knows.memory", json!({}));
        let count = memory.data.as_ref().map(|m| m.items.len().to_string()).unwrap_or_default();
        let info: Asked<super::servers::Info> = cx.get("machine.info", json!({}));
        let devices = info.data.as_ref().filter(|i| i.devices > 0).map(|i| i.devices.to_string()).unwrap_or_default();
        let after = g.after;
        let me: Asked<super::main::Me> = cx.get("team.me", json!({}));
        let owner = me.data.as_ref().map(|m| m.role.is_empty());
        let first = kit::grp(
            &t,
            [
                sw(&t, "Open with Face ID", "", g.face).switched(|s: &mut Security, cx, on| {
                    if on {
                        s.pending = true;
                        cx.cmd(Cmd::Unlock { reason: "Turn on Face ID for Vouy".into() });
                    } else {
                        set(cx, |g| g.face = false);
                    }
                }),
                nav(&t, "Lock after", &parts::lock_name(g.after)).does(move |cx| {
                    let items = parts::LOCKS.iter().map(|(m, n)| (m.to_string(), (*n).to_string())).collect();
                    choose(cx, "Lock after", items, &after.to_string(), |cx, id| {
                        let m = id.parse().unwrap_or(5);
                        cx.parts.set::<Guard>(|g| g.after = m);
                    });
                }),
                sw(&t, "Hide in the app switcher", "", g.hide).switched(|_: &mut Security, cx, on| {
                    set(cx, |g| g.hide = on);
                }),
            ],
        );
        let second = kit::grp(
            &t,
            [
                nav(&t, "Memory", &count).go(Route::Memory),
                nav(&t, "Phones and computers", &devices).does(|cx| {
                    let server = cx.here();
                    cx.present(super::servers::Devices::new(&server), How::Push);
                }),
            ],
        )
        .mt(16.);
        let size = self.size.map(size_words).unwrap_or_default();
        let third = kit::grp(
            &t,
            [
                nav(&t, "Saved on this phone", &size).does(|cx| {
                    confirm(cx, "Clear saved files?", "Pictures and files Vouy kept to open faster are removed. Your chats stay.", "Clear", |cx| {
                        let cache = cx.cache.clone();
                        clear(&cache);
                        let size = folder_size(&cache);
                        cx.under::<Security>(|s, _| s.size = Some(size));
                        cx.toast("Cleared");
                    });
                }),
                nav(&t, "Get a copy of your chats", "").does(export),
                red(&t, "Delete everything from this phone").does(move |cx| {
                    let here = cx.here();
                    let server = cx.servers().into_iter().find(|s| s.id == here).map(|s| s.name).filter(|n| !n.is_empty());
                    let Some(name) = server else { return from_phone(cx) };
                    let items = vec![("phone".to_string(), "Everything on this phone".to_string()), ("server".into(), format!("My data on {name}"))];
                    choose(cx, "Delete", items, "", move |cx, pick| match (pick, owner) {
                        ("server", Some(owner)) => from_server(cx, &here, &name, owner),
                        ("server", None) => {
                            let (server, name) = (here.clone(), name.clone());
                            super::ask_at(cx, &here, "team.me", json!({}), move |app, got| match got {
                                Ok(me) => from_server(app, &server, &name, me["role"].as_str().unwrap_or_default().is_empty()),
                                Err(why) => app.sorry(why),
                            });
                        }
                        _ => from_phone(cx),
                    });
                }),
            ],
        )
        .mt(14.);
        page(cx, kit::back(&t), "Privacy and security", None, vec![first, kit::note(&t, "Server keys stay in the Keychain on this iPhone."), second, third])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_waits_the_chosen_minutes() {
        assert!(due(0, 1000, 5));
        assert!(!due(1000, 1200, 5));
        assert!(due(1000, 1300, 5));
        assert!(due(1000, 1000, 0));
        assert!(due(1000, 400, 60));
    }

    #[test]
    fn the_lock_only_comes_back_after_the_app_was_left() {
        let away = Guard { face: true, after: 0, away: 10, here: false, ..Guard::default() };
        assert!(!serde_json::to_string(&away).unwrap_or_default().contains("here"));
        assert!(away.asks(1000));
        assert!(!Guard { here: true, ..away.clone() }.asks(1000));
        assert!(!Guard { face: false, ..away }.asks(1000));
    }

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size_words(38_000_000), "38 MB");
        assert_eq!(size_words(4_200), "4 KB");
        assert_eq!(size_words(12), "12 bytes");
    }
}
