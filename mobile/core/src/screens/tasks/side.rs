use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::json;

use super::compose::{self, Bar, Writes, Writing};
use super::{md, server_of};
use crate::app::{Cx, Draft, Screen};
use crate::kit;
use crate::markdown::blocks;
use crate::ui::{Node, act, col, div, row, scroll, spinner, text};

#[derive(Clone, Default)]
struct Talk {
    side: Option<String>,
    lines: Vec<(bool, String)>,
}

static TALKS: Mutex<Option<HashMap<String, Talk>>> = Mutex::new(None);

fn with<R>(id: &str, f: impl FnOnce(&mut Talk) -> R) -> R {
    let mut all = TALKS.lock().unwrap_or_else(|e| e.into_inner());
    f(all.get_or_insert_with(HashMap::new).entry(id.to_string()).or_default())
}

pub fn remember(id: &str, asked: &str, answer: &str) {
    with(id, |t| {
        t.lines.push((true, asked.to_string()));
        t.lines.push((false, answer.to_string()));
    });
}

pub struct SideChat {
    id: String,
    key: String,
    writing: Writing,
    waiting: bool,
}

impl SideChat {
    pub fn new(id: &str) -> Self {
        Self { id: id.into(), key: format!("side:{id}"), writing: Writing::default(), waiting: false }
    }

    fn forget(&mut self, cx: &mut Cx) {
        let side = with(&self.id, |t| {
            t.lines.clear();
            t.side.take()
        });
        if let Some(side) = side {
            cx.post_at(server_of(&self.id), "sessions.side_close", json!({"side": side}), |_: &mut SideChat, _, _| {});
        }
    }
}

impl Writes for SideChat {
    fn writing(&mut self) -> &mut Writing {
        &mut self.writing
    }

    fn send(&mut self, cx: &mut Cx, d: Draft) {
        if self.waiting {
            return compose::put_back(cx, &self.key, &d);
        }
        if d.files.is_empty() {
            return self.ask(cx, d.text.trim().to_string());
        }
        let key = self.key.clone();
        cx.wait(crate::screens::write::prepare(d.clone(), None), move |s: &mut SideChat, cx, got| match got {
            Ok(ready) if ready.pictures.is_empty() => s.ask(cx, ready.text),
            Ok(_) => {
                compose::put_back(cx, &key, &d);
                cx.sorry("The side chat reads text only. Send pictures in the task.");
            }
            Err(why) => {
                compose::put_back(cx, &key, &d);
                cx.sorry(why);
            }
        });
    }
}

impl SideChat {
    fn ask(&mut self, cx: &mut Cx, words: String) {
        if words.is_empty() {
            return;
        }
        let session = super::menu::session(cx, &self.id);
        let cwd = cx.task(&self.id).map(|t| t.cwd()).filter(|c| !c.is_empty()).or_else(|| cx.tasks().into_iter().find(|r| r.id == self.id).map(|r| r.cwd)).unwrap_or_default();
        let side = with(&self.id, |t| {
            t.lines.push((true, words.clone()));
            t.side.clone()
        });
        self.waiting = true;
        let mut args = json!({"session": session, "cwd": cwd, "text": words});
        if let Some(side) = side {
            args["side"] = json!(side);
        }
        let id = self.id.clone();
        cx.post_at(server_of(&self.id), "sessions.side", args, move |s: &mut SideChat, _, got| {
            s.waiting = false;
            match got {
                Ok(v) => with(&id, |t| {
                    t.side = v["side"].as_str().map(str::to_string).or(t.side.take());
                    t.lines.push((false, v["reply"].as_str().unwrap_or("No answer came back.").to_string()));
                }),
                Err(why) => with(&id, |t| {
                    t.side = None;
                    t.lines.push((false, format!("{why} Ask again to try once more.")));
                }),
            }
        });
    }
}

impl Screen for SideChat {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let talk = with(&self.id, |t| t.clone());
        let head = col()
            .pad(20., 18., 12., 18.)
            .child(row().child(text("Side chat").font(20., 27.).weight(600).track(-0.3).flex1().role(crate::ui::Role::Header)).when(!talk.lines.is_empty(), |r| {
                r.child(text("Clear").text_size(15.).color(t.muted).role(crate::ui::Role::Button).tap(|s: &mut SideChat, cx| s.forget(cx)))
            }))
            .child(text("It can read this task, but not change it.").font(15., 21.).color(t.muted).mt(1.));
        let mut lines = col().gap(18.).pad(4., 18., 26., 18.);
        for (you, words) in &talk.lines {
            if *you {
                lines = lines.child(super::rows::bubble(&t, words, cx.room.w - 52.));
            } else {
                for b in blocks(words) {
                    lines = lines.child(md::block(&t, &b));
                }
            }
        }
        if self.waiting {
            lines = lines.child(row().gap(10.).h(26.).child(spinner(15., t.muted, 1.7)).child(text("Reading the task").font(16., 26.).color(t.muted)));
        }
        let most = (cx.room.h * 0.55).max(200.);
        let body = scroll().key("side").starts_at_end().max_h(most).child(lines);
        let key = self.key.clone();
        self.writing.settle(cx, &key);
        let bar = Bar { hint: "Ask on the side", key: &key, running: false, voice: None };
        let pill = div().px(18.).child(compose::pill::<SideChat>(cx, &self.writing, bar));
        let panel = kit::thick(col().abs().left(kit::sheet_side(cx)).right(kit::sheet_side(cx)).bottom(8. + cx.keyboard).clip().pb(22.), &t, 34.).key("panel").flag(act::PANEL).child(head).child(body).child(pill);
        div().child(kit::scrim(0.45, 6.)).child(panel)
    }
}
