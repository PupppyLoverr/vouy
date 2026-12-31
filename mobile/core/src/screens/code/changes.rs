use std::collections::HashSet;
use serde::Deserialize;
use serde_json::json;

use super::commit::Commit;
use super::look;
use crate::app::{Cx, How, Route, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Color, Mood, Node, Row, center, col, div, hex, icon, one, rgba, rich, row, scroll, span, stack, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Change {
    pub file: String,
    pub name: String,
    pub dir: String,
    pub adds: u32,
    pub dels: u32,
    pub kind: String,
    pub old: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Changed {
    pub path: String,
    #[serde(default = "yes")]
    pub git: bool,
    pub branch: Option<String>,
    pub adds: u32,
    pub dels: u32,
    pub unpushed: Option<u32>,
    pub remote: bool,
    pub files: Vec<Change>,
    pub cut: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Hash)]
#[serde(default)]
pub struct Line {
    pub kind: String,
    pub old: u32,
    pub new: u32,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Diff {
    pub file: String,
    pub rows: Vec<Line>,
    pub cut: bool,
    pub binary: bool,
}

fn yes() -> bool {
    true
}

pub struct Changes {
    pub path: String,
    open: HashSet<String>,
    first: bool,
}

impl Changes {
    pub fn new(path: &str) -> Self {
        Self { path: path.into(), open: HashSet::new(), first: true }
    }
}

pub fn pm_big(t: &Theme, adds: u32, dels: u32) -> Node {
    let mut spans = vec![span(format!("+{adds}")).color(t.good)];
    if dels > 0 {
        spans.push(span(format!(" -{dels}")).color(t.bad));
    }
    rich(spans).text_size(20.).weight(600).nowrap().shrink0()
}

fn marks(t: &Theme) -> (Color, Color, Color) {
    if t.dark { (hex(0x88888c), hex(0x62d26f), hex(0xff6b63)) } else { (hex(0x8c8c92), hex(0x1a7f37), hex(0xc93026)) }
}

pub fn diff_row(t: &Theme, l: &Line) -> Node {
    let (num, good, bad) = marks(t);
    let (bg, sign, ink) = match l.kind.as_str() {
        "add" => (Some(t.good_bg), "+", good),
        "del" => (Some(t.bad_bg), "-", bad),
        _ => (None, "", t.muted),
    };
    if l.kind == "gap" {
        return row().h(23.).pl(58.).text_size(13.).color(t.muted).child(text(l.text.clone()).nowrap());
    }
    let n = if l.kind == "del" { l.old } else { l.new };
    row()
        .h(23.)
        .maybe(bg, |r, c| r.bg(c))
        .mono()
        .track(0.)
        .font(13., 23.)
        .child(text(if n > 0 { n.to_string() } else { String::new() }).w(34.).shrink0().text_right().color(num))
        .child(text(sign).w(24.).shrink0().text_center().color(ink))
        .child(text(l.text.clone()).nowrap().color(t.text))
}

fn body(cx: &mut Cx, path: &str, file: &Change) -> Node {
    let t = cx.t;
    let got = cx.get::<Diff>("git.diff", json!({"path": path, "file": file.file}));
    let inside = match got.data.clone() {
        Some(d) if d.binary || (d.rows.is_empty() && file.kind == "binary") => text("Not a text file").font(15., 21.).color(t.muted).px(18.).py(4.),
        Some(d) if d.rows.is_empty() => text("No lines changed").font(15., 21.).color(t.muted).px(18.).py(4.),
        Some(d) => {
            let lines: Vec<Row> = (0..d.rows.len())
                .map(|i| {
                    let d = d.clone();
                    let (path, name) = (path.to_string(), file.file.clone());
                    let rev = crate::ui::hash((&d.rows[i], t.dark));
                    one(i, rev, move || {
                        let l = &d.rows[i];
                        let n = if l.kind == "del" { l.old } else { l.new };
                        let (path, name) = (path.clone(), name.clone());
                        diff_row(&t, l).when(n > 0, |r| {
                            r.say(format!("Line {n}, {}", l.text.trim())).hold(move |_: &mut Changes, cx| look::start(cx, &path, &format!("{name}, line {n}: "), vec![]))
                        })
                    })
                })
                .collect();
            let wide = d.rows.iter().map(|l| l.text.chars().count()).max().unwrap_or(0) as f32 * 7.8 + 70.;
            let mut all = col().child(stack(0., lines).min_w(wide));
            if d.cut {
                all = all.child(text("The rest is too long to show here.").font(14., 20.).color(t.muted).px(18.).pt(6.));
            }
            scroll().across().child(all)
        }
        None => match &got.error {
            Some(why) => text(why.clone()).font(15., 21.).color(t.muted).px(18.).py(4.),
            None => center().h(46.).child(kit::spin(&t)),
        },
    };
    let back = if t.dark { rgba(0, 0, 0, 0.3) } else { rgba(0, 0, 0, 0.03) };
    div().bg(back).py(10.).child(inside)
}

fn head(t: &Theme, f: &Change, open: bool) -> Node {
    let name = rich([span(format!("{} ", f.name)), span(f.dir.clone()).weight(400).text_size(15.).color(t.muted)]).one_line().flex1();
    let right = match f.kind.as_str() {
        "binary" => kit::tag(t, "Binary", None),
        "deleted" if f.adds == 0 && f.dels == 0 => kit::tag(t, "Deleted", Some(t.bad)),
        _ => kit::pm(t, f.adds, f.dels),
    };
    let chev = icon(if open { "chevron-down" } else { "chevron-right" }, 17.).color(t.faint).mr(-3.);
    row().gap(12.).h(60.).px(18.).text_size(17.).weight(500).child(name).child(right).child(chev)
}

impl Screen for Changes {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Changed>("git.changes", json!({"path": self.path}));
        let mut kids = Vec::new();
        let mut remote = false;
        match &got.data {
            Some(d) if !d.git => kids.push(kit::empty(&t, Mood::Idle, "Not in git", "This folder is not a git project, so there are no changes to show.")),
            Some(d) if d.files.is_empty() => {
                kids.push(kit::empty(&t, Mood::Done, "Nothing changed", "Every change here is committed."));
            }
            Some(d) => {
                remote = d.remote;
                if self.first {
                    self.first = false;
                    if let Some(f) = d.files.first() {
                        self.open.insert(f.file.clone());
                    }
                }
                let words = look::many(d.files.len() as u64, "file", "files");
                let title = row().items_baseline().gap(14.).px(24.).pb(28.).child(kit::title(words)).child(pm_big(&t, d.adds, d.dels));
                kids.push(title);
                let cards: Vec<Node> = d
                    .files
                    .iter()
                    .map(|f| {
                        let open = self.open.contains(&f.file);
                        let key = f.file.clone();
                        let top = head(&t, f, open).tap(move |s: &mut Self, cx| {
                            cx.ease(crate::ui::Ease::Quick);
                            if !s.open.remove(&key) {
                                s.open.insert(key.clone());
                            }
                        });
                        let card = col().bg(t.fill).round(16.).clip().key(&f.file).child(top);
                        if open { card.child(body(cx, &self.path, f)) } else { card }
                    })
                    .collect();
                kids.push(col().gap(8.).px(16.).kids(cards));
                if d.cut {
                    kids.push(kit::note(&t, "More files changed than can be shown here."));
                }
            }
            None => match &got.error {
                Some(why) => kids.push(kit::failed(&t, why).does(|cx| cx.forget("git"))),
                None => kids.push(kit::loading(&t)),
            },
        }
        let list = scroll().inset(0.).key("list").child(col().pt(cx.room.top + 69.).pb(220.).kids(kids));
        let tools = kit::clus(
            &t,
            [
                kit::part("undo", "Undo").tap(|s: &mut Self, cx| cx.open(Route::Undo(s.path.clone()))),
                kit::part("more", "More").tap(|s: &mut Self, cx| cx.present(Extra { path: s.path.clone() }, How::Sheet)),
            ],
        );
        let p = self.path.clone();
        let ask = text("Ask").text_size(17.).color(t.soft).nowrap().flex1().pl(14.).h(46.).leading(46.).does(move |cx| look::start(cx, &p, "", vec![]));
        let ready = got.data.as_ref().is_some_and(|d| !d.files.is_empty());
        let commit = center().h(40.).px(17.).round(20.).bg(t.fill2).role(crate::ui::Role::Button).child(text("Commit").text_size(16.).weight(500).color(t.text));
        let pr = center().h(40.).px(17.).round(20.).bg(t.text).role(crate::ui::Role::Button).child(text("Open PR").text_size(16.).weight(600).color(t.bg).nowrap());
        let commit = commit.when(!ready, |n| n.opacity(0.45)).tap(move |s: &mut Self, cx| {
            if ready {
                open_commit(cx, &s.path, false);
            }
        });
        let pr = pr.when(!ready && !remote, |n| n.opacity(0.45)).tap(move |s: &mut Self, cx| {
            if ready {
                open_commit(cx, &s.path, true);
            } else if remote {
                pr_only(cx, &s.path);
            }
        });
        let bar = look::bar(&t).child(ask).child(commit).child(pr);
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(tools)), look::dock(cx, Tab::Tasks, bar)])
    }
}

pub fn open_commit(cx: &mut Cx, path: &str, pr: bool) {
    cx.open(Route::Commit(path.into()));
    cx.under::<Commit>(|c, _| c.pr = Some(pr));
}

fn pr_only(cx: &mut Cx, path: &str) {
    cx.post::<Changes>("git.pr", json!({"path": path}), |_, cx, got| match got {
        Ok(v) => {
            if let Some(url) = v["url"].as_str() {
                cx.cmd(crate::app::Cmd::Visit { url: url.into() });
            }
        }
        Err(why) => cx.sorry(why),
    });
}

struct Extra {
    path: String,
}

impl Screen for Extra {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let p = self.path.clone();
        let q = self.path.clone();
        let push = kit::menu_row(&t, "arrow-up", "Push", false).does(move |cx| {
            cx.back();
            let p = p.clone();
            cx.under::<Changes>(move |_, cx| {
                cx.post::<Changes>("git.push", json!({"path": p}), |_, cx, got| match got {
                    Ok(v) => cx.toast(format!("Pushed to {}", v["branch"].as_str().unwrap_or("the remote"))),
                    Err(why) => cx.sorry(why),
                });
            });
        });
        let pr = kit::menu_row(&t, "diff", "Open a pull request", false).does(move |cx| {
            cx.back();
            let q = q.clone();
            cx.under::<Changes>(move |_, cx| pr_only(cx, &q));
        });
        let files = kit::menu_row(&t, "files", "Files", false).tap(|s: &mut Self, cx| cx.swap(Route::Files(s.path.clone(), String::new())));
        let fresh = kit::menu_row(&t, "retry", "Refresh", false).does(|cx| {
            cx.back();
            cx.forget("git");
        });
        kit::sheet(cx, "", None, [push, pr, files, fresh])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_answers_still_read() {
        let old: Changed = serde_json::from_value(json!({"path": "/work/aurora", "files": [{"file": "a.rs"}]})).unwrap_or_default();
        assert!(old.git);
        assert_eq!(old.files.len(), 1);
        let none: Changed = serde_json::from_value(json!({"path": "/x", "git": false})).unwrap_or_default();
        assert!(!none.git);
    }
}
