use serde_json::{Value, json};

use super::{server_of, session_of};
use crate::app::{Cmd, Cx, How, Route, Screen};
use crate::kit::{self, Look};
use crate::ui::{Node, col, div, input, row, text};

pub fn session(cx: &Cx, id: &str) -> String {
    cx.task(id).and_then(|t| t.session_id()).unwrap_or_else(|| session_of(id).to_string())
}

pub fn closed(cx: &mut Cx, id: &str) {
    cx.close_over();
    if matches!(cx.top_route(), Some(Route::Task(t)) | Some(Route::Steps(t, _)) if t == id) {
        cx.back();
    }
}

pub struct TaskMenu {
    id: String,
}

impl TaskMenu {
    pub fn new(id: &str) -> Self {
        Self { id: id.into() }
    }

    fn post(&self, cx: &mut Cx, op: &str, args: Value, then: impl FnOnce(&mut Cx, Value) + Send + 'static) {
        let server = server_of(&self.id).to_string();
        cx.post_at(&server, op, args, move |_: &mut TaskMenu, cx, got| match got {
            Ok(v) => then(cx, v),
            Err(why) => cx.sorry(why),
        });
    }

    fn pin(&mut self, cx: &mut Cx, on: bool) {
        let s = session(cx, &self.id);
        self.post(cx, "sessions.pin", json!({"session": s, "on": on}), move |cx, _| {
            cx.toast(if on { "Pinned" } else { "Unpinned" });
            cx.close_over();
            super::refresh(cx);
        });
    }

    fn share(&mut self, cx: &mut Cx) {
        let s = session(cx, &self.id);
        self.post(cx, "sessions.share", json!({"session": s}), |cx, v| {
            let words = v["text"].as_str().unwrap_or_default().to_string();
            cx.close_over();
            if !words.is_empty() {
                cx.cmd(Cmd::Share { text: Some(words), url: None, path: None });
            }
        });
    }

    fn fork(&mut self, cx: &mut Cx) {
        let (s, server) = (session(cx, &self.id), server_of(&self.id).to_string());
        self.post(cx, "sessions.fork", json!({"session": s}), move |cx, v| {
            let Some(new) = v["session"].as_str().map(|n| format!("{server}/{n}")) else { return cx.close_over() };
            let core = cx.core.clone();
            cx.wait(async move { core.refresh().await }, move |_: &mut TaskMenu, cx, ()| {
                cx.close_over();
                cx.open(Route::Task(new.clone()));
            });
        });
    }

    fn archive(&mut self, cx: &mut Cx) {
        let (s, id) = (session(cx, &self.id), self.id.clone());
        self.post(cx, "sessions.archive", json!({"session": s, "on": true}), move |cx, _| {
            cx.toast("Archived");
            closed(cx, &id);
            super::refresh(cx);
        });
    }
}

impl Screen for TaskMenu {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let row_of = cx.tasks().into_iter().find(|r| r.id == self.id);
        let pinned = row_of.as_ref().is_some_and(|r| r.more.pinned);
        let cwd = cx.task(&self.id).map(|task| task.cwd()).or_else(|| row_of.map(|r| r.cwd)).unwrap_or_default();
        let id = self.id.clone();
        let one = |icon: &str, words: &str| kit::menu_row(&t, icon, words, false).say(words);
        let inside = col()
            .right(16.)
            .top(cx.room.top + 51.)
            .w(262.)
            .child(one("edit", "Rename").tap(|s: &mut TaskMenu, cx| {
                let id = s.id.clone();
                cx.close_over();
                let sheet = Rename::new(&id, cx);
                cx.present(sheet, How::Sheet);
            }))
            .child(one(if pinned { "pin-off" } else { "pin" }, if pinned { "Unpin" } else { "Pin" }).tap(move |s: &mut TaskMenu, cx| s.pin(cx, !pinned)))
            .child(one("share", "Share").tap(|s: &mut TaskMenu, cx| s.share(cx)))
            .child(kit::menu_line())
            .child(one("chat", "Side chat").tap(move |s: &mut TaskMenu, cx| {
                let id = s.id.clone();
                cx.close_over();
                cx.open(Route::SideChat(id));
            }))
            .child(one("fork", "Branch off from here").tap(|s: &mut TaskMenu, cx| s.fork(cx)))
            .child(one("undo", "Undo changes").tap(move |s: &mut TaskMenu, cx| {
                let id = s.id.clone();
                cx.close_over();
                cx.open(Route::Undo(id));
            }))
            .child(kit::menu_line())
            .child(one("folder", "Files").tap({
                let cwd = cwd.clone();
                move |_: &mut TaskMenu, cx| {
                    cx.close_over();
                    cx.open(Route::Files(cwd.clone(), String::new()));
                }
            }))
            .child(one("browser-window", "Browser").tap(|_: &mut TaskMenu, cx| {
                cx.close_over();
                cx.open(Route::Browser(None));
            }))
            .child(one("git-branch", "Worktrees").tap({
                let cwd = cwd.clone();
                move |_: &mut TaskMenu, cx| {
                    cx.close_over();
                    cx.open(Route::Worktrees(cwd.clone()));
                }
            }))
            .child(kit::menu_line())
            .child(one("archive", "Archive").tap(|s: &mut TaskMenu, cx| s.archive(cx)))
            .child(kit::menu_row(&t, "trash", "Delete", true).say("Delete").tap(move |_: &mut TaskMenu, cx| {
                cx.close_over();
                cx.present(Delete::new(vec![id.clone()]), How::Sheet);
            }));
        kit::menu(cx, inside)
    }
}

pub struct Rename {
    id: String,
    words: String,
    busy: bool,
}

impl Rename {
    pub fn new(id: &str, cx: &Cx) -> Self {
        let words = cx.task(id).map(|t| t.view(u64::MAX).title).unwrap_or_default();
        Self { id: id.into(), words, busy: false }
    }

    fn save(&mut self, cx: &mut Cx) {
        let title = self.words.trim().to_string();
        if title.is_empty() || self.busy {
            return;
        }
        let Some(task) = cx.task(&self.id) else { return cx.sorry("This task isn't here any more.") };
        self.busy = true;
        cx.wait(task.rename(title), |s: &mut Rename, cx, got| {
            s.busy = false;
            match got {
                Ok(()) => cx.back(),
                Err(e) => cx.sorry(e.to_string()),
            }
        });
    }
}

impl Screen for Rename {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let field = input(self.words.clone(), "Task name")
            .font(17., 24.)
            .h(52.)
            .px(16.)
            .bg(t.fill)
            .round(14.)
            .mx(16.)
            .focus_now(true)
            .typed(|s: &mut Rename, _, w| s.words = w.to_string())
            .submit(|s: &mut Rename, cx| s.save(cx));
        let ready = !self.words.trim().is_empty() && !self.busy;
        let buttons = row()
            .gap(8.)
            .px(16.)
            .mt(14.)
            .child(kit::bt(&t, "Cancel", Look::Fill).say("Cancel").does(|cx| cx.back()))
            .child(kit::bt(&t, "Save", Look::Main).say("Save").when(!ready, |n| n.opacity(0.5)).tap(|s: &mut Rename, cx| s.save(cx)));
        kit::sheet(cx, "Rename", None, [field, buttons])
    }
}

pub struct Delete {
    ids: Vec<String>,
    all: Vec<String>,
    left: usize,
    busy: bool,
}

impl Delete {
    pub fn new(ids: Vec<String>) -> Self {
        Self { all: ids.clone(), ids, left: 0, busy: false }
    }

    fn go(&mut self, cx: &mut Cx) {
        if self.busy || self.ids.is_empty() {
            return;
        }
        let mut by: Vec<(String, Vec<String>)> = Vec::new();
        for id in &self.ids {
            let server = server_of(id).to_string();
            match by.iter_mut().find(|(s, _)| *s == server) {
                Some((_, ids)) => ids.push(id.clone()),
                None => by.push((server, vec![id.clone()])),
            }
        }
        self.busy = true;
        self.left = by.len();
        for (server, ids) in by {
            let sessions: Vec<String> = ids.iter().map(|id| session(cx, id)).collect();
            cx.post_at(&server, "sessions.delete", json!({"sessions": sessions}), move |s: &mut Delete, cx, got| {
                s.left = s.left.saturating_sub(1);
                match got {
                    Ok(_) => s.ids.retain(|id| !ids.contains(id)),
                    Err(why) => cx.sorry(why),
                }
                if s.left > 0 {
                    return;
                }
                s.busy = false;
                let gone = s.all.len() - s.ids.len();
                super::refresh(cx);
                if gone == 0 {
                    return;
                }
                cx.toast(if gone == 1 { "Deleted".to_string() } else { format!("Deleted {gone}") });
                if s.ids.is_empty() {
                    cx.back();
                    for id in s.all.clone() {
                        closed(cx, &id);
                    }
                }
            });
        }
    }
}

impl Screen for Delete {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let n = self.ids.len();
        let head = if n == 1 { "Delete this task?".to_string() } else { format!("Delete {n} tasks?") };
        let words = text("The conversation is removed from your server. Changes already made to files stay.").font(16., 23.).color(t.muted).px(18.).pb(18.);
        let buttons = row()
            .gap(8.)
            .px(16.)
            .child(kit::bt(&t, "Cancel", Look::Fill).say("Cancel").does(|cx| cx.back()))
            .child(kit::bt(&t, "Delete", Look::Bad).say("Delete").when(self.busy, |b| b.opacity(0.5)).tap(|s: &mut Delete, cx| s.go(cx)));
        kit::sheet(cx, &head, None, [words, buttons, div()])
    }
}
