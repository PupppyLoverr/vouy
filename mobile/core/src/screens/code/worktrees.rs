use serde::Deserialize;
use serde_json::{Value, json};

use super::look::{self, Name, Sure};
use crate::app::{Cx, Route, Screen};
use crate::core::TaskState;
use crate::kit::{self, Tab};
use crate::ui::{Mood, Node, center, col, div, icon, row, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Main {
    pub branch: String,
    pub path: String,
    pub changed: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Tree {
    pub name: String,
    pub branch: String,
    pub path: String,
    pub cwd: String,
    pub base: String,
    pub ahead: u32,
    pub changed: u32,
    pub own: bool,
    pub last: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Trees {
    pub project: String,
    pub main: Main,
    pub worktrees: Vec<Tree>,
    pub cut: bool,
}

pub struct Worktrees {
    pub path: String,
}

pub fn tree_words(t: &Tree, running: bool) -> String {
    let mut parts = Vec::new();
    if t.ahead > 0 {
        parts.push(format!("{} to merge", look::many(t.ahead.into(), "commit", "commits")));
    }
    if t.changed > 0 {
        parts.push(format!("{} changed", look::many(t.changed.into(), "file", "files")));
    }
    if parts.is_empty() {
        parts.push("Nothing to merge".into());
    }
    if running {
        parts.push("still running".into());
    }
    parts.join(", ")
}

fn new_tree(cx: &mut Cx, path: String) {
    Name::ask(cx, "New worktree", "What is it for?", "", "Start a task", move |cx, title| {
        let ask = json!({"path": path, "title": title});
        cx.under::<Worktrees>(move |_, cx| {
            cx.post::<Worktrees>("git.worktree_add", ask, |_, cx, got| match got {
                Ok(v) => {
                    let cwd = v["cwd"].as_str().or(v["path"].as_str()).unwrap_or_default().to_string();
                    look::start(cx, &cwd, "", vec![]);
                }
                Err(why) => cx.sorry(why),
            });
        });
    });
}

fn merged(cx: &mut Cx, v: &Value, base: &str) {
    if let Some(n) = v["merged"].as_u64() {
        cx.toast(format!("Merged {} into {base}", look::many(n, "commit", "commits")));
    } else if v["nothing"].as_bool() == Some(true) {
        cx.toast("Nothing to merge");
    } else if let Some(files) = v["conflicts"].as_array() {
        cx.sorry(format!("{} changed the same lines on {base}. Ask the task to merge {base} first.", names(files)));
    } else if let Some(files) = v["overlap"].as_array() {
        cx.sorry(format!("Commit {} in the project folder first.", names(files)));
    }
}

fn names(files: &[Value]) -> String {
    let all: Vec<&str> = files.iter().filter_map(Value::as_str).map(look::base).collect();
    match all.as_slice() {
        [] => "Some files".into(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn remove(cx: &mut Cx, path: String, sure: Option<Value>) {
    let mut ask = json!({"path": path});
    if let Some(s) = sure {
        ask["sure"] = s;
    }
    cx.post::<Worktrees>("git.worktree_remove", ask, move |_, cx, got| match got {
        Ok(v) if v.get("confirm").is_some() => {
            let c = v["confirm"].clone();
            let dirty = c["dirty"].as_array().map_or(0, Vec::len);
            let unmerged = c["unmerged"].as_u64().unwrap_or(0);
            let mut lost = Vec::new();
            if dirty > 0 {
                lost.push(look::many(dirty as u64, "changed file", "changed files"));
            }
            if unmerged > 0 {
                lost.push(look::many(unmerged, "commit that is not merged", "commits that are not merged"));
            }
            let words = format!("This loses {}.", lost.join(" and "));
            let path = path.clone();
            Sure::ask(cx, "Remove this worktree?", &words, "Remove", true, move |cx| {
                cx.under::<Worktrees>(|_, cx| remove(cx, path.clone(), Some(c.clone())));
            });
        }
        Ok(_) => cx.toast("Worktree removed"),
        Err(why) => cx.sorry(why),
    });
}

impl Worktrees {
    fn row(cx: &Cx, name: &str, words: &str, mood: Option<Mood>, buttons: Vec<Node>, last: bool) -> Node {
        let t = &cx.t;
        let top = row()
            .gap(12.)
            .child(
                col()
                    .flex1()
                    .child(text(name.to_string()).font(17., 23.).weight(500).one_line())
                    .child(text(words.to_string()).font(15., 21.).color(t.muted).one_line()),
            )
            .kids(mood.map(|m| look::eyes(t, m)));
        let line = if cx.room.w < 360. { col().items_stretch() } else { row() };
        let right = col().flex1().child(top).when(!buttons.is_empty(), |n| n.child(line.gap(8.).mt(12.).kids(buttons)));
        let mark = center().wh(23., 44.).shrink0().child(icon("git-branch", 23.).color(t.muted));
        let inside = row().items_start().gap(16.).pad(14., 24., 16., 24.).child(mark).child(right);
        div().child(inside).when(!last, |n| n.child(kit::hair(t, 63., 24.)))
    }
}

impl Screen for Worktrees {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Trees>("git.worktrees", json!({"path": self.path}));
        let name = got.data.as_ref().map(|d| d.project.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| look::base(&self.path).into());
        let tasks = cx.tasks();
        let mut kids = vec![look::intro(&t, format!("Separate copies of {name}, so tasks can run side\u{a0}by\u{a0}side without changing the same files."), 12., 10.)];
        match &got.data {
            Some(d) => {
                let n = d.worktrees.len();
                let main_words = if d.main.changed > 0 { format!("Your folder, {}", look::many(d.main.changed.into(), "file changed", "files changed")) } else { "Your folder".into() };
                let main = if d.main.branch.is_empty() { "No branch" } else { &d.main.branch };
                kids.push(Self::row(cx, main, &main_words, None, vec![], n == 0).key("main").go(Route::Files(d.main.path.clone(), String::new())));
                for (i, w) in d.worktrees.iter().enumerate() {
                    let task = tasks.iter().find(|r| r.cwd == w.path || r.cwd == w.cwd);
                    let running = task.is_some_and(|r| matches!(r.state, TaskState::Working | TaskState::Waiting));
                    let mood = if running { Some(Mood::Work) } else if w.ahead > 0 || w.changed > 0 { Some(Mood::Done) } else { None };
                    let mut buttons = vec![look::button(&t, "Changes", false).go(Route::Changes(w.path.clone()))];
                    if let Some(r) = task.filter(|_| running) {
                        buttons.push(look::button(&t, "Open the task", false).go(Route::Task(r.id.clone())));
                    } else if w.own && (w.ahead > 0 || w.changed > 0) {
                        let (path, title, base) = (w.path.clone(), task.map_or_else(|| w.name.clone(), |r| r.title.clone()), w.base.clone());
                        let label = format!("Merge into {}", if base.is_empty() { "main" } else { &base });
                        buttons.push(look::button(&t, label, true).does(move |cx| {
                            let base = base.clone();
                            cx.post::<Worktrees>("git.worktree_merge", json!({"path": path, "title": title}), move |_, cx, got| match got {
                                Ok(v) => merged(cx, &v, &base),
                                Err(why) => cx.sorry(why),
                            });
                        }));
                    }
                    let mut one = Self::row(cx, &w.name, &tree_words(w, running), mood, buttons, i + 1 == n).key(&w.path);
                    if w.own {
                        let path = w.path.clone();
                        one = one.swipe("Remove", "trash", t.bad, move |_: &mut Self, cx| remove(cx, path.clone(), None));
                    }
                    kids.push(one);
                }
                if n == 0 {
                    kids.push(kit::note(&t, "No worktrees yet. A task started in a new one keeps its changes apart."));
                }
            }
            None => match &got.error {
                Some(why) => kids.push(kit::retry(&t, why, "git")),
                None => kids.push(kit::loading(&t)),
            },
        }
        let list = kit::list(cx, "Worktrees", 200., [col().kids(kids)]);
        let p = self.path.clone();
        let plus = kit::circ(&t, "plus", "New worktree").tap(|s: &mut Self, cx| new_tree(cx, s.path.clone()));
        let pill = look::pill(&t, "Start a task in a new worktree", move |cx| new_tree(cx, p.clone()));
        let top = kit::top(cx, kit::back(&t), "", "", Some(plus));
        kit::page(cx, list, [top, look::dock(cx, Tab::More, pill)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_words() {
        let mut w = Tree { ahead: 2, ..Default::default() };
        assert_eq!(tree_words(&w, false), "2 commits to merge");
        w = Tree { changed: 1, ..Default::default() };
        assert_eq!(tree_words(&w, true), "1 file changed, still running");
        assert_eq!(tree_words(&Tree::default(), false), "Nothing to merge");
        assert_eq!(names(&[json!("src/a.rs"), json!("b.rs"), json!("c.rs")]), "a.rs, b.rs and c.rs");
    }
}
