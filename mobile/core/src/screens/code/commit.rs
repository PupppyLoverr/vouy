use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Value, json};

use super::changes::Changed;
use super::look::{self, Name};
use crate::app::{Cmd, Cx, How, Screen};
use crate::kit;
use crate::ui::{Node, Row, center, col, div, hash, icon, input, one, row, stack, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Message {
    pub title: String,
    pub body: String,
    pub by: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub last: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Branches {
    pub current: String,
    pub branches: Vec<Branch>,
    pub cut: bool,
}

pub struct Commit {
    pub path: String,
    pub pr: Option<bool>,
    title: String,
    body: String,
    writing: bool,
    editing: bool,
    fresh: bool,
    skip: HashSet<String>,
    busy: bool,
    tries: u8,
    only: bool,
}

impl Commit {
    pub fn new(path: &str) -> Self {
        Self { path: path.into(), pr: None, title: String::new(), body: String::new(), writing: false, editing: false, fresh: false, skip: HashSet::new(), busy: false, tries: 0, only: false }
    }

    pub fn pull(path: &str) -> Self {
        Self { pr: Some(true), only: true, ..Self::new(path) }
    }

    fn kept_key(&self) -> String {
        format!("{}:{}", if self.only { "pr" } else { "commit" }, self.path)
    }

    fn files(&self, all: &Changed) -> Vec<String> {
        all.files.iter().map(|f| f.file.clone()).filter(|f| !self.skip.contains(f)).collect()
    }

    fn write(&mut self, cx: &mut Cx) {
        let all = cx.get::<Changed>("git.changes", json!({"path": self.path}));
        let mut ask = json!({"path": self.path});
        if let Some(d) = &all.data
            && !self.skip.is_empty()
        {
            ask["files"] = json!(self.files(d));
        }
        self.writing = true;
        self.tries += 1;
        cx.post::<Self>("git.message", ask, |s, cx, got| {
            s.writing = false;
            match got.and_then(|v| serde_json::from_value::<Message>(v).map_err(|e| e.to_string())) {
                Ok(m) => {
                    s.title = m.title;
                    s.body = m.body;
                }
                Err(why) if s.tries >= 3 => cx.sorry(why),
                Err(_) => cx.again(1500),
            }
        });
    }

    fn send(&mut self, cx: &mut Cx, all: &Changed, pr: bool) {
        if self.title.trim().is_empty() || self.busy {
            return;
        }
        self.busy = true;
        let mut ask = json!({"path": self.path, "title": self.title.trim(), "body": self.body.trim()});
        if !self.skip.is_empty() {
            ask["files"] = json!(self.files(all));
        }
        let push = all.remote;
        cx.post::<Self>("git.commit", ask, move |s, cx, got| match got {
            Ok(v) => {
                (s.editing, s.fresh) = (false, false);
                let n = v["files"].as_u64().unwrap_or(0);
                if !push {
                    s.busy = false;
                    cx.toast(format!("Committed {}", look::many(n, "file", "files")));
                    cx.back();
                    return;
                }
                cx.post::<Self>("git.push", json!({"path": s.path}), move |s, cx, got| match got {
                    Ok(_) if pr => s.ask_pr(cx, "Committed and pushed. "),
                    Ok(_) => {
                        s.busy = false;
                        cx.toast(format!("Committed and pushed {}", look::many(n, "file", "files")));
                        cx.back();
                    }
                    Err(why) => {
                        s.busy = false;
                        cx.sorry(format!("Committed, but the push failed. {why}"));
                    }
                });
            }
            Err(why) => {
                s.busy = false;
                cx.sorry(why);
            }
        });
    }

    fn ask_pr(&self, cx: &mut Cx, done: &'static str) {
        let ask = json!({"path": self.path, "title": self.title.trim(), "body": self.body.trim()});
        cx.post::<Self>("git.pr", ask, move |s, cx, got| {
            s.busy = false;
            match got {
                Ok(v) => {
                    (s.editing, s.fresh) = (false, false);
                    let n = v["number"].as_u64().unwrap_or(0);
                    cx.toast(if v["existing"].as_bool() == Some(true) { format!("Pull request #{n} is up to date") } else { format!("Opened pull request #{n}") });
                    if let Some(url) = v["url"].as_str() {
                        cx.cmd(Cmd::Visit { url: url.into() });
                    }
                    cx.back();
                }
                Err(why) => cx.sorry(format!("{done}{why}")),
            }
        });
    }

    fn pull_request(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.ask_pr(cx, "");
    }

    fn message(&self, cx: &Cx) -> Node {
        let t = &cx.t;
        let shell = col().px(16.).pt(13.).pb(14.).round(14.).bg(look::well(t));
        if self.editing {
            let title = input(self.title.clone(), "Title").font(17., 24.).weight(500).hint_color(t.muted).spec(|s| s.tint = Some(t.info)).key("title").focus_now(self.fresh).typed(|s: &mut Self, _, w| s.title = w.into());
            let body = input(self.body.clone(), "More about it")
                .multi(6)
                .font(15., 21.)
                .color(t.muted)
                .hint_color(t.faint)
                .spec(|s| s.tint = Some(t.info))
                .mt(6.)
                .key("body")
                .typed(|s: &mut Self, _, w| s.body = w.into());
            return shell.child(title).child(body);
        }
        if self.writing && self.title.is_empty() {
            return shell.child(row().gap(10.).h(24.).child(kit::spin(t)).child(text("Writing a message").font(17., 24.).color(t.muted)));
        }
        let title = if self.title.is_empty() { text("Add a title").font(17., 24.).weight(500).color(t.muted) } else { text(self.title.clone()).font(17., 24.).weight(500) };
        shell
            .child(title)
            .when(!self.body.trim().is_empty(), |n| n.child(text(self.body.clone()).font(15., 21.).color(t.muted).mt(6.)))
            .say("Edit the message")
            .tap(|s: &mut Self, _| (s.editing, s.fresh) = (true, true))
    }
}

impl Screen for Commit {
    fn open(&mut self, cx: &mut Cx) {
        if let Some(words) = kit::kept(cx, &self.kept_key()) {
            let (title, body) = words.split_once('\n').unwrap_or((&words, ""));
            (self.title, self.body, self.editing) = (title.to_string(), body.to_string(), true);
            return;
        }
        if !self.only {
            self.write(cx);
        }
    }

    fn close(&mut self, cx: &mut Cx) {
        let words = format!("{}\n{}", self.title, self.body);
        kit::keep(cx, &self.kept_key(), self.editing.then_some(words.as_str()));
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        if !self.only && self.title.is_empty() && !self.writing && !self.editing && (1..3).contains(&self.tries) {
            self.write(cx);
        }
        let got = cx.get::<Changed>("git.changes", json!({"path": self.path}));
        let all = got.data.clone().unwrap_or_default();
        let branch = all.branch.clone().unwrap_or_default();
        if self.only && self.tries == 0 && got.data.is_some() {
            self.tries = 1;
            if self.title.is_empty() && !self.editing {
                self.title = titled(&branch);
            }
        }
        let pr = self.pr.unwrap_or(all.remote && !matches!(branch.as_str(), "main" | "master" | ""));
        let total = all.files.len();
        let picked = total - all.files.iter().filter(|f| self.skip.contains(&f.file)).count();
        let again = row()
            .gap(8.)
            .h(44.)
            .mb(2.)
            .text_size(15.)
            .weight(500)
            .track(0.)
            .color(t.info)
            .child(if self.writing { center().size(17.).child(kit::spin(&t)) } else { icon("retry", 17.) })
            .child(text("Write it again"))
            .tap(|s: &mut Self, cx| {
                if !s.writing {
                    (s.editing, s.fresh) = (false, false);
                    s.tries = 0;
                    s.write(cx);
                }
            });
        let line = |name: &str, words: &str, right: Node| {
            row()
                .min_h(52.)
                .px(18.)
                .child(icon(name, 22.))
                .child(div().w(16.).shrink0())
                .child(text(words.to_string()).font(17., 24.).one_line().flex1())
                .child(row().ml(12.).shrink0().text_size(15.).color(t.muted).child(right))
        };
        let files_words = if picked == total { format!("All {total}") } else { format!("{picked} of {total}") };
        let rows = [
            line("git-branch", "Branch", kit::val(&t, branch.clone())).tap(|s: &mut Self, cx| cx.present(Pick { path: s.path.clone() }, How::Sheet)),
            line("files", "Files", kit::val(&t, files_words)).tap(|s: &mut Self, cx| cx.present(Stage { path: s.path.clone() }, How::Sheet)),
            line("diff", "Open PR", kit::tog(&t, pr).switched(|s: &mut Self, _, on| s.pr = Some(on))).when(!all.remote, |n| n.opacity(0.45)),
        ];
        let label = if all.remote { "Commit and push" } else { "Commit" };
        let ready = !self.title.trim().is_empty() && picked > 0 && !self.busy;
        let go = kit::bt(&t, if self.busy { "Working" } else { label }, kit::Look::Main).when(!ready, |n| n.opacity(0.45)).tap(move |s: &mut Self, cx| {
            let all = cx.get::<Changed>("git.changes", json!({"path": s.path})).data.map(|d| (*d).clone()).unwrap_or_default();
            s.send(cx, &all, pr && all.remote);
        });
        if self.only {
            let ready = !self.title.trim().is_empty() && !self.busy && all.remote;
            let go = kit::bt(&t, if self.busy { "Working" } else { "Open pull request" }, kit::Look::Main).when(!ready, |n| n.opacity(0.45)).tap(move |s: &mut Self, cx| {
                if ready {
                    s.pull_request(cx);
                }
            });
            let mut kids = vec![col().px(18.).pb(10.).child(self.message(cx))];
            if let (None, Some(why)) = (&got.data, &got.error) {
                kids.push(text(why.clone()).font(15., 21.).color(t.muted).px(18.).pb(4.));
                kids.push(row().px(18.).pb(10.).child(kit::cap(&t, "Try again", false).say("Try again").does(|cx| cx.forget("git"))));
            }
            kids.push(rows.into_iter().next().unwrap_or_else(div));
            kids.push(look::foot_buttons(&t, cx.room.w, "Cancel", go));
            return kit::sheet(cx, "Pull request", None, kids);
        }
        let mut kids = vec![col().px(18.).child(self.message(cx)).child(again)];
        if let (None, Some(why)) = (&got.data, &got.error) {
            kids.push(text(why.clone()).font(15., 21.).color(t.muted).px(18.).pb(4.));
            kids.push(row().px(18.).pb(10.).child(kit::cap(&t, "Try again", false).say("Try again").does(|cx| cx.forget("git"))));
        }
        kids.extend(rows);
        kids.push(look::foot_buttons(&t, cx.room.w, "Cancel", go));
        kit::sheet(cx, "Commit", None, kids)
    }
}

fn titled(branch: &str) -> String {
    if matches!(branch, "" | "main" | "master") {
        return String::new();
    }
    let words = branch.rsplit('/').next().unwrap_or(branch).replace(['-', '_'], " ");
    let mut chars = words.trim().chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

struct Stage {
    path: String,
}

impl Screen for Stage {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Changed>("git.changes", json!({"path": self.path}));
        let mut skip = HashSet::new();
        cx.under::<Commit>(|c, _| skip = c.skip.clone());
        let rows: Vec<Row> = got
            .data
            .map(|d| d.files.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|f| {
                let on = !skip.contains(&f.file);
                let rev = hash((&f.file, &f.name, &f.dir, on, format!("{t:?}")));
                one(f.file.clone(), rev, move || {
                    let mark = if on { icon("check", 20.).color(t.info) } else { div().size(20.) };
                    let file = f.file.clone();
                    kit::line(f.name.clone(), f.dir.clone()).right(mark).node(&t).key(&f.file).does(move |cx| {
                        let file = file.clone();
                        cx.under::<Commit>(move |c, _| {
                            if !c.skip.remove(&file) {
                                c.skip.insert(file);
                            }
                        });
                        cx.dirty();
                    })
                })
            })
            .collect();
        let done = kit::bt(&t, "Done", kit::Look::Main).does(|cx| cx.back());
        let mut kids = vec![crate::ui::scroll().max_h((cx.room.h * 0.6).max(240.)).child(stack(0., rows))];
        kids.push(row().pad(14., 18., 0., 18.).child(done));
        kit::sheet(cx, "Files to commit", None, kids)
    }
}

struct Pick {
    path: String,
}

fn switched(cx: &mut Cx, got: Result<Value, String>) {
    match got {
        Ok(v) => cx.toast(format!("On {} now", v["current"].as_str().unwrap_or("the new branch"))),
        Err(why) => cx.sorry(why),
    }
}

impl Screen for Pick {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Branches>("git.branches", json!({"path": self.path}));
        let mut rows: Vec<Node> = Vec::new();
        for b in got.data.map(|d| d.branches.clone()).unwrap_or_default() {
            let sub = match (b.ahead, b.behind) {
                (0, 0) => b.upstream.clone().unwrap_or_else(|| "Not pushed yet".into()),
                (a, 0) => format!("{a} ahead"),
                (0, b) => format!("{b} behind"),
                (a, b) => format!("{a} ahead, {b} behind"),
            };
            let mark = if b.current { icon("check", 20.).color(t.info) } else { div().size(20.) };
            let name = b.name.clone();
            let current = b.current;
            rows.push(kit::line(b.name.clone(), sub).right(mark).node(&t).key(&b.name).tap(move |s: &mut Self, cx| {
                if current {
                    return cx.back();
                }
                cx.post::<Self>("git.switch", json!({"path": s.path, "name": name}), |_, cx, got| {
                    let fine = got.is_ok();
                    switched(cx, got);
                    if fine {
                        cx.back();
                    }
                });
            }));
        }
        let make = kit::line("New branch", "").left(icon("plus", 22.)).node(&t).tap(|s: &mut Self, cx| {
            let path = s.path.clone();
            cx.back();
            Name::ask(cx, "New branch", "Branch name", "", "Make it", move |cx, name| {
                let path = path.clone();
                cx.under::<Commit>(move |_, cx| cx.post::<Commit>("git.branch", json!({"path": path, "name": name}), |_, cx, got| switched(cx, got)));
            });
        });
        rows.push(make);
        kit::sheet(cx, "Branch", None, [crate::ui::scroll().max_h(420.).child(col().kids(rows))])
    }
}

#[cfg(test)]
mod tests {
    use super::titled;

    #[test]
    fn a_branch_name_becomes_a_title() {
        assert_eq!(titled("fix-login"), "Fix login");
        assert_eq!(titled("vouy/card_spring"), "Card spring");
        assert_eq!(titled("main"), "");
    }
}
