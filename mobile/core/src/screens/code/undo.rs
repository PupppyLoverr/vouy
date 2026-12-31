use serde::Deserialize;
use serde_json::{Value, json};

use super::look::{self, Sure};
use crate::app::{Cx, Screen};
use crate::core::TaskRow;
use crate::kit::{self, Tab};
use crate::ui::{Mood, Node, col, div, row, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Count {
    pub files: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Turn {
    pub ord: i64,
    pub title: String,
    pub at: i64,
    pub files: Vec<String>,
    pub count: u32,
    pub undone: bool,
    pub why: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Turns {
    pub now: Count,
    pub turns: Vec<Turn>,
    pub start: Count,
    pub keep_days: u32,
}

pub struct Undo {
    pub key: String,
}

pub fn session_for(tasks: &[TaskRow], key: &str) -> Option<String> {
    let session = |r: &TaskRow| r.id.split_once('/').map_or_else(|| r.id.clone(), |(_, s)| s.to_string());
    if let Some(r) = tasks.iter().find(|r| r.id == key || session(r) == key) {
        return Some(session(r));
    }
    let mut near: Vec<&TaskRow> = tasks.iter().filter(|r| r.cwd.trim_end_matches('/') == key.trim_end_matches('/')).collect();
    near.sort_by_key(|r| std::cmp::Reverse((r.more.files.unwrap_or(0) > 0, r.updated)));
    near.first().map(|r| session(r))
}

pub fn file_words(files: &[String], count: u32) -> String {
    let names: Vec<&str> = files.iter().map(|f| look::base(f)).collect();
    let more = (count as usize).saturating_sub(names.len());
    match (names.as_slice(), more) {
        ([], _) => look::many(count.into(), "file", "files"),
        ([one], 0) => (*one).to_string(),
        ([rest @ .., last], 0) => format!("{} and {last}", rest.join(", ")),
        (all, more) => format!("{} and {more} more", all.join(", ")),
    }
}

fn done(cx: &mut Cx, v: &Value, back: bool) {
    let files = v["files"].as_u64().unwrap_or(0);
    let failed = v["failed"].as_array().map_or(0, Vec::len);
    let verb = if back { "Put back" } else { "Brought back" };
    if failed > 0 {
        cx.sorry(format!("{verb} {}, but {} could not be changed.", look::many(files, "file", "files"), look::many(failed as u64, "file", "files")));
    } else {
        cx.toast(format!("{verb} {}", look::many(files, "file", "files")));
    }
}

fn go_back(cx: &mut Cx, session: String, ord: i64, mode: Option<&str>) {
    let mut ask = json!({"session": session, "ord": ord});
    if let Some(m) = mode {
        ask["mode"] = json!(m);
    }
    cx.post::<Undo>("git.undo_back", ask, move |_, cx, got| match got {
        Ok(v) if v.get("ask").is_some() => {
            let changed = v["ask"]["changed"].as_array().map_or(0, Vec::len);
            let shared = v["ask"]["shared"].as_array().map_or(0, Vec::len);
            let words = if shared > 0 {
                format!("{} may belong to another task in this folder.", look::many((changed + shared) as u64, "file", "files"))
            } else {
                format!("{} changed after this task edited {}.", look::many(changed as u64, "file was", "files were"), if changed == 1 { "it" } else { "them" })
            };
            let (a, b) = (session.clone(), session.clone());
            cx.present(Choice { words, keep: Box::new(move |cx| go_back(cx, a.clone(), ord, Some("keep"))), replace: Box::new(move |cx| go_back(cx, b.clone(), ord, Some("replace"))) }, crate::app::How::Sheet);
        }
        Ok(v) => done(cx, &v, true),
        Err(why) => cx.sorry(why),
    });
}

type Step = Box<dyn Fn(&mut Cx) + Send + Sync>;

struct Choice {
    words: String,
    keep: Step,
    replace: Step,
}

impl Screen for Choice {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let keep = kit::bt(&t, "Keep their edits", kit::Look::Fill).tap(|s: &mut Self, cx| {
            cx.back();
            cx.under::<Undo>(|_, cx| (s.keep)(cx));
        });
        let replace = kit::bt(&t, "Replace them", kit::Look::Bad).tap(|s: &mut Self, cx| {
            cx.back();
            cx.under::<Undo>(|_, cx| (s.replace)(cx));
        });
        kit::sheet(
            cx,
            "Some files changed since",
            None,
            [text(self.words.clone()).font(16., 23.).color(t.muted).px(18.), row().gap(8.).pad(14., 18., 0., 18.).child(keep).child(replace)],
        )
    }
}

impl Undo {
    fn step(t: &crate::app::Theme, title: &str, sub: &str, first: bool, last: bool, right: Option<Node>) -> Node {
        let dot = div().abs().left(1.).top(6.).size(12.).round(6.).border(2., if first { t.info } else { t.muted }).bg(if first { t.info } else { t.bg });
        let rail = div().w(14.).shrink0().when(!last, |n| n.child(div().abs().left(6.).top(20.).bottom(-4.).w(1.5).bg(t.fill2))).child(dot);
        let words = col()
            .flex1()
            .child(text(title.to_string()).font(17., 24.).weight(500).one_line())
            .child(text(sub.to_string()).font(15., 21.).color(t.muted).one_line());
        row().items_stretch().gap(16.).min_h(78.).px(24.).child(rail).child(words).kids(right.map(|r| r.self_start().mt(5.)))
    }
}

impl Screen for Undo {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let tasks = cx.tasks();
        let session = session_for(&tasks, &self.key);
        let mut kids = Vec::new();
        let mut any = false;
        match session.clone() {
            None => kids.push(kit::empty(&t, Mood::Idle, "No task here", "Undo works on the changes a task made.")),
            Some(s) => {
                let got = cx.get::<Turns>("git.undo", json!({"session": s}));
                match &got.data {
                    Some(d) => {
                        let days = if d.keep_days > 0 { d.keep_days } else { 7 };
                        let days = if days == 1 { "a day".to_string() } else { format!("{days} days") };
                        kids.push(look::intro(&t, format!("Your files go back to how they were. Commits stay as they are. You can bring the changes back for {days}."), 12., 22.));
                        any = d.turns.iter().any(|x| !x.undone && x.why.is_none());
                        let now = if d.now.files == 0 { "Nothing changed in this task".into() } else { format!("{} in this task", look::many(d.now.files.into(), "file changed", "files changed")) };
                        kids.push(Self::step(&t, "Now", &now, true, false, None));
                        for x in &d.turns {
                            let sub = match &x.why {
                                Some(why) => why.clone(),
                                None => format!("{}, {}", kit::when(cx, x.at), file_words(&x.files, x.count)),
                            };
                            let (ord, title) = (x.ord, x.title.clone());
                            let button = match (&x.why, x.undone) {
                                (Some(_), _) => None,
                                (None, false) => Some(look::capsule(&t, "Go back").tap(move |s: &mut Self, cx| {
                                    let Some(session) = session_for(&cx.tasks(), &s.key) else { return };
                                    let words = format!("Files go back to how they were before \u{201c}{title}\u{201d}. Later turns are undone too.");
                                    Sure::ask(cx, "Go back?", &words, "Go back", true, move |cx| {
                                        let session = session.clone();
                                        cx.under::<Self>(|_, cx| go_back(cx, session, ord, None));
                                    });
                                })),
                                (None, true) => Some(look::capsule(&t, "Bring back").tap(move |s: &mut Self, cx| {
                                    let Some(session) = session_for(&cx.tasks(), &s.key) else { return };
                                    cx.post::<Self>("git.undo_redo", json!({"session": session, "ord": ord}), |_, cx, got| match got {
                                        Ok(v) => done(cx, &v, false),
                                        Err(why) => cx.sorry(why),
                                    });
                                })),
                            };
                            let title = if x.undone { format!("{} (undone)", x.title) } else { x.title.clone() };
                            kids.push(Self::step(&t, &title, &sub, false, false, button).key(x.ord));
                        }
                        let before = if d.start.files == 0 { "Nothing changed yet".into() } else { format!("{} already changed", look::many(d.start.files.into(), "file", "files")) };
                        kids.push(Self::step(&t, "Before this task", &before, false, true, None));
                    }
                    None => match &got.error {
                        Some(why) => kids.push(kit::retry(&t, why, "git")),
                        None => kids.push(kit::loading(&t)),
                    },
                }
            }
        }
        let list = kit::list(cx, "Undo", 200., [col().kids(kids)]);
        let all = row()
            .h(48.)
            .middle()
            .text_size(17.)
            .weight(500)
            .color(if any { t.bad } else { t.muted })
            .child(text("Undo every change"))
            .tap(move |s: &mut Self, cx| {
                let Some(session) = session.clone().or_else(|| session_for(&cx.tasks(), &s.key)) else { return };
                if !any {
                    return cx.toast("Nothing to undo");
                }
                Sure::ask(cx, "Undo every change?", "Every file this task changed goes back to how it was. Commits stay as they are.", "Undo all", true, move |cx| {
                    let session = session.clone();
                    cx.under::<Self>(|_, cx| go_back(cx, session, -1, None));
                });
            });
        let bar = kit::tinted(all, &t, kit::pill_tint(&t), 10., 24.);
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", None), look::dock(cx, Tab::Tasks, bar)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_files_read_well() {
        assert_eq!(file_words(&["card.rs".into()], 1), "card.rs");
        assert_eq!(file_words(&["src/button.rs".into(), "tests/save.rs".into()], 2), "button.rs and save.rs");
        assert_eq!(file_words(&["a.rs".into(), "b.rs".into()], 5), "a.rs, b.rs and 3 more");
        assert_eq!(file_words(&[], 4), "4 files");
        let row = |id: &str, cwd: &str, at: i64| TaskRow {
            id: id.into(),
            server: "demo".into(),
            title: String::new(),
            cwd: cwd.into(),
            project: "aurora".into(),
            state: crate::core::TaskState::Idle,
            detail: None,
            updated: Some(at),
            more: crate::core::RowMore::default(),
        };
        let mut tasks = [row("demo/a", "/work/aurora", 1), row("demo/b", "/work/aurora", 5)];
        assert_eq!(session_for(&tasks, "demo/a"), Some("a".into()));
        assert_eq!(session_for(&tasks, "/work/aurora/"), Some("b".into()));
        tasks[0].more.files = Some(2);
        assert_eq!(session_for(&tasks, "/work/aurora"), Some("a".into()), "the newest task that changed files, not a newer one that only talked");
    }
}
