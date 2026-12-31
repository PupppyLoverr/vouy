use serde::{Deserialize, Serialize};
use serde_json::json;

use super::say::Say;
use super::tides::{label, pill};
use crate::app::{Cx, How, Route, Screen, Theme};
use crate::kit::{self, Look, Tab};
use crate::ui::{Mood, Node, Role, col, div, one, row, stack, text};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Model {
    pub model: String,
    pub model_name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub model: String,
    pub model_name: String,
    pub state: String,
    pub doing: String,
    pub files: i64,
    pub after: Option<String>,
    pub session: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Post {
    pub seq: i64,
    pub from: String,
    pub name: String,
    pub model_name: String,
    pub text: String,
    pub at: i64,
    pub done: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Merge {
    pub can: bool,
    pub why: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Done {
    pub text: String,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Flock {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub project: String,
    pub status: String,
    pub started: i64,
    pub lead: Model,
    pub parts: Vec<Part>,
    pub board: Vec<Post>,
    pub result: Option<Done>,
    pub merge: Merge,
    pub git: bool,
    pub more: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Brief {
    pub id: String,
    pub title: String,
    pub status: String,
    pub started: i64,
    pub parts: i64,
    pub project: String,
    pub lead_name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Flocks {
    pub flocks: Vec<Brief>,
}

pub fn maker(model: &str) -> &'static str {
    let m = model.to_lowercase();
    if m.contains("gpt") || m.starts_with('o') && m.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) {
        "openai"
    } else if m.contains("gemini") {
        "gemini"
    } else if m.contains("qwen") {
        "qwen"
    } else if m.contains("grok") {
        "grok"
    } else if m.contains("deepseek") {
        "deepseek"
    } else if m.contains("kimi") {
        "kimi"
    } else {
        "claude"
    }
}

pub fn minutes_ago(now: i64, then: i64) -> String {
    let m = (now - then).max(0) / 60;
    match m {
        0 => "just now".into(),
        1 => "1 minute ago".into(),
        2..60 => format!("{m} minutes ago"),
        60..120 => "1 hour ago".into(),
        120..1440 => format!("{} hours ago", m / 60),
        1440..2880 => "1 day ago".into(),
        _ => format!("{} days ago", m / 1440),
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) if c.clone().next().is_some_and(char::is_lowercase) || c.clone().next().is_none() => f.to_lowercase().chain(c).collect(),
        Some(f) => std::iter::once(f).chain(c).collect(),
        None => String::new(),
    }
}

pub fn mood(state: &str) -> Mood {
    match state {
        "working" => Mood::Work,
        "done" => Mood::Done,
        "failed" => Mood::Fail,
        _ => Mood::Idle,
    }
}

fn running(status: &str) -> bool {
    matches!(status, "planning" | "running")
}

fn open_session(cx: &mut Cx, session: &str) -> Route {
    if session.contains('/') { Route::Task(session.into()) } else { Route::Task(format!("{}/{session}", cx.here())) }
}

pub struct FlockScreen {
    pub id: Option<String>,
}

impl FlockScreen {
    fn which(&self, cx: &mut Cx) -> Result<Option<String>, Option<String>> {
        if let Some(id) = &self.id {
            return Ok(Some(id.clone()));
        }
        let got = cx.get::<Flocks>("flock.list", json!({}));
        match (got.data, got.error) {
            (Some(l), _) => Ok(l.flocks.first().map(|f| f.id.clone())),
            (None, Some(e)) => Err(Some(e)),
            (None, None) => Err(None),
        }
    }

    fn body(cx: &mut Cx, f: &Flock) -> Vec<Node> {
        let t = cx.t;
        let lead = if f.lead.model_name.is_empty() { "The lead".to_string() } else { f.lead.model_name.clone() };
        let line2 = match f.status.as_str() {
            "planning" => format!("{lead} is splitting the work."),
            "ready" => "Every part is done. It can be merged.".into(),
            "merged" => "Merged into the project.".into(),
            "stopped" => "Stopped.".into(),
            "failed" => "A part failed, so the Flock stopped.".into(),
            _ => format!("{lead} splits the work and merges it."),
        };
        let mut kids = vec![
            col()
                .pad(12., 24., 17., 24.)
                .font(16., 23.)
                .child(text(f.goal.clone()).color(t.text))
                .child(text(line2).color(t.muted)),
        ];
        let n = f.parts.len();
        for (i, p) in f.parts.iter().enumerate() {
            let doing = if p.doing.is_empty() { String::new() } else { format!(", {}", lower_first(&p.doing)) };
            let words = col()
                .flex1()
                .child(text(p.name.clone()).font(17., 23.).weight(500).one_line())
                .child(text(format!("{}{doing}", p.model_name)).font(15., 21.).color(t.muted).one_line());
            let mut r = div()
                .key(("part", &p.id))
                .child(row().gap(16.).min_h(72.).px(24.).child(kit::brand(maker(&p.model), 23.)).child(words).child(kit::face(&t, mood(&p.state), 28.)))
                .when(i + 1 < n, |d| d.child(kit::hair(&t, 63., 24.)));
            if let Some(s) = &p.session {
                let to = open_session(cx, s);
                r = r.role(Role::Button).go(to);
            }
            kids.push(r);
        }
        if let Some(done) = &f.result {
            kids.push(label(&t, "Result"));
            kids.push(text(done.text.clone()).font(17., 25.).px(24.).pt(6.).can_pick());
            if !done.files.is_empty() {
                kids.push(text(done.files.join(", ")).mono().text_size(14.).color(t.muted).px(24.).pt(8.));
            }
        }
        if f.merge.can {
            let id = f.id.clone();
            let into = if f.project.is_empty() { "Merge".to_string() } else { format!("Merge into {}", f.project) };
            kids.push(row().px(24.).pt(18.).child(kit::bt(&t, into, Look::Main).does(move |cx| merge(cx, &id))));
        } else if f.status == "ready" && !f.merge.why.is_empty() {
            kids.push(text(f.merge.why.clone()).font(15., 21.).color(t.muted).px(24.).pt(14.));
        }
        if !f.board.is_empty() {
            kids.push(label(&t, "Board").mt(7.).h(34.));
            let now = cx.now();
            let m = f.board.len();
            let mut posts = Vec::new();
            for (i, b) in f.board.iter().enumerate() {
                let who = if b.model_name.is_empty() { b.name.clone() } else { b.model_name.clone() };
                let sub = format!("{who}, {}", minutes_ago(now, b.at));
                let to = f.parts.iter().find(|p| p.id == b.from).and_then(|p| p.session.clone()).map(|s| open_session(cx, &s));
                let words = b.text.clone();
                let last = i + 1 == m;
                let rev = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    (&words, &sub, last, to.is_some()).hash(&mut h);
                    h.finish()
                };
                posts.push(one(("post", b.seq), rev, move || {
                    let r = super::tides::row_line(&t, &words, &sub, None, last);
                    match &to {
                        Some(route) => r.role(Role::Button).go(route.clone()),
                        None => r,
                    }
                }));
            }
            kids.push(stack(0., posts));
        }
        kids
    }
}

fn merge(cx: &mut Cx, id: &str) {
    cx.post("flock.merge", json!({"flock": id}), move |_: &mut FlockScreen, cx, got| match got {
        Ok(v) => {
            let n = v["files"].as_i64().unwrap_or(0);
            cx.toast(if n == 1 { "Merged 1 file".to_string() } else { format!("Merged {n} files") });
            cx.forget("flock");
        }
        Err(why) => cx.sorry(why),
    });
}

fn tell(cx: &mut Cx, id: String, words: String) {
    let key = json!({"flock": id});
    let now = cx.now();
    let said = words.clone();
    cx.guess("flock.get", &key, move |v| {
        if let Some(b) = v["board"].as_array_mut() {
            let seq = b.first().and_then(|p| p["seq"].as_i64()).unwrap_or(0) + 1;
            b.insert(0, json!({"seq": seq, "from": "you", "name": "You", "model_name": "You", "text": said, "at": now, "done": false}));
        }
    });
    cx.save("flock.say", json!({"flock": id, "text": words}));
}

pub fn say_to(cx: &mut Cx, words: String) {
    let id = current(cx);
    match id {
        Some(id) => tell(cx, id, words),
        None => start(cx, words, None),
    }
}

pub fn start(cx: &mut Cx, goal: String, project: Option<String>) {
    let mut args = json!({"goal": goal, "models": []});
    let here = cx.parts.get::<crate::app::Here>().cwd.as_deref().map(|c| crate::view::base(c).to_string());
    if let Some(p) = project.or(here) {
        args["project"] = json!(p);
    }
    let found = cx.under::<FlockScreen>(|_, cx| {
        cx.post("flock.start", args.clone(), |s: &mut FlockScreen, cx, got| match got {
            Ok(v) => {
                s.id = v["id"].as_str().map(str::to_string);
                cx.forget("flock");
            }
            Err(why) => cx.sorry(why),
        });
    });
    if !found {
        cx.save("flock.start", args);
        cx.open(Route::Flock(None));
    }
}

impl Screen for FlockScreen {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let mut kids = Vec::new();
        let mut live: Option<Flock> = None;
        match self.which(cx) {
            Ok(Some(id)) => {
                let got = cx.get::<Flock>("flock.get", json!({"flock": id}));
                match (got.data, got.error) {
                    (Some(f), _) => {
                        if running(&f.status) {
                            cx.again(4000);
                        }
                        kids.extend(Self::body(cx, &f));
                        live = Some((*f).clone());
                    }
                    (None, Some(e)) => kids.push(kit::retry(&t, &e, "flock")),
                    (None, None) => kids.push(kit::loading(&t)),
                }
            }
            Ok(None) => kids.push(kit::empty(&t, Mood::Idle, "No Flock yet", "Give a goal and several models split the work, each in its own copy of the project.")),
            Err(Some(e)) => kids.push(kit::retry(&t, &e, "flock")),
            Err(None) => kids.push(kit::loading(&t)),
        }
        let list = kit::list(cx, "Flock", 200., [col().kids(kids)]);
        let mut parts = vec![kit::part("users", "Members").does(|cx| cx.present(Members, How::Sheet))];
        if let Some(f) = live.as_ref().filter(|f| running(&f.status)) {
            let id = f.id.clone();
            parts.push(kit::part("stop", "Stop").does(move |cx| cx.present(Stop { id: id.clone() }, How::Sheet)));
        } else if let Some(f) = live.as_ref().filter(|f| matches!(f.status.as_str(), "merged" | "stopped" | "failed")) {
            let id = f.id.clone();
            parts.push(kit::part("trash", "Delete").does(move |cx| cx.present(Delete { id: id.clone() }, How::Sheet)));
        }
        let right = kit::clus(&t, parts);
        let hint = if live.as_ref().is_some_and(|f| running(&f.status)) { "Tell the Flock something" } else { "Give the Flock a goal" };
        let (head, action) = if hint.starts_with("Tell") { ("Tell the Flock", "Send") } else { ("New Flock", "Start") };
        let say = move |listen: bool| {
            move |cx: &mut Cx| {
                let s = Say::new(head, hint, action, say_to);
                cx.present(if listen { s.listening() } else { s }, How::Sheet);
            }
        };
        let composer = pill(&t, hint, |n| n.does(|cx| cx.present(Say::new("New Flock", "Give the Flock a goal", "Start", |cx, w| start(cx, w, None)), How::Sheet)), |n| n.does(say(false)), |n| n.does(say(true)));
        let foot = kit::foot(cx, "blue", div().child(crate::screens::call_bar(cx).unwrap_or(composer)).child(kit::tab_row(&t, Tab::More)));
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(right)), foot])
    }
}

fn current(cx: &mut Cx) -> Option<String> {
    let mut id = None;
    cx.under::<FlockScreen>(|s, _| id = s.id.clone());
    if id.is_none()
        && let Some(l) = cx.get::<Flocks>("flock.list", json!({})).data
    {
        id = l.flocks.first().filter(|f| running(&f.status)).map(|f| f.id.clone());
    }
    id
}

pub struct Members;

impl Screen for Members {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let mut id = None;
        cx.under::<FlockScreen>(|s, _| id = s.id.clone());
        let id = id.or_else(|| cx.get::<Flocks>("flock.list", json!({})).data.and_then(|l| l.flocks.first().map(|f| f.id.clone())));
        let f = id.and_then(|id| cx.get::<Flock>("flock.get", json!({"flock": id})).data);
        let mut rows = Vec::new();
        if let Some(f) = &f {
            rows.push(member(&t, &f.lead.model, &f.lead.model_name, "Lead, splits and merges"));
            for p in &f.parts {
                rows.push(member(&t, &p.model, &p.model_name, &p.name));
            }
        }
        rows.push(
            row()
                .gap(8.)
                .pad(14., 18., 0., 18.)
                .child(kit::bt(&t, "Close", Look::Fill).grow(0.).basis(140.).does(|cx| cx.back()))
                .child(kit::bt(&t, "New Flock", Look::Main).does(|cx| {
                    cx.back();
                    cx.present(Say::new("New Flock", "Give the Flock a goal", "Start", |cx, w| start(cx, w, None)), How::Sheet);
                })),
        );
        kit::sheet(cx, "Members", None, rows)
    }
}

fn member(t: &Theme, model: &str, name: &str, role: &str) -> Node {
    row()
        .gap(16.)
        .min_h(52.)
        .px(18.)
        .child(kit::brand(maker(model), 22.))
        .child(text(if name.is_empty() { "Default model".to_string() } else { name.to_string() }).font(17., 24.).one_line().flex1())
        .child(text(role.to_string()).text_size(15.).color(t.muted).one_line().shrink(1.))
}

pub struct Stop {
    pub id: String,
}

impl Screen for Stop {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let note = text("Every part that is working stops. What they changed stays in their copies.").font(16., 23.).color(t.muted).pad(0., 18., 16., 18.);
        let id = self.id.clone();
        let pair = row()
            .gap(8.)
            .px(18.)
            .child(kit::bt(&t, "Cancel", Look::Fill).grow(0.).basis(140.).does(|cx| cx.back()))
            .child(kit::bt(&t, "Stop", Look::Bad).does(move |cx| {
                cx.save("flock.stop", json!({"flock": id}));
                cx.back();
            }));
        kit::sheet(cx, "Stop this Flock?", None, [note, pair])
    }
}

pub struct Delete {
    pub id: String,
}

impl Screen for Delete {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let note = text("Its copies of the project and its board are removed. What was merged stays.").font(16., 23.).color(t.muted).pad(0., 18., 16., 18.);
        let id = self.id.clone();
        let pair = row()
            .gap(8.)
            .px(18.)
            .child(kit::bt(&t, "Cancel", Look::Fill).grow(0.).basis(140.).does(|cx| cx.back()))
            .child(kit::bt(&t, "Delete", Look::Bad).does(move |cx| {
                let key = id.clone();
                cx.guess("flock.list", &json!({}), |v| {
                    if let Some(a) = v["flocks"].as_array_mut() {
                        a.retain(|x| x["id"] != key.as_str());
                    }
                });
                cx.save("flock.delete", json!({"flock": id}));
                cx.back();
                cx.under::<FlockScreen>(|s, _| s.id = None);
            }));
        kit::sheet(cx, "Delete this Flock?", None, [note, pair])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_get_their_maker() {
        assert_eq!(maker("gpt-6"), "openai");
        assert_eq!(maker("gemini-3-pro"), "gemini");
        assert_eq!(maker("opus-5.5"), "claude");
        assert_eq!(maker("o4-mini"), "openai");
    }

    #[test]
    fn times_read_as_words() {
        assert_eq!(minutes_ago(1000, 1000 - 120), "2 minutes ago");
        assert_eq!(minutes_ago(100_000, 100_000 - 86_400), "1 day ago");
        assert_eq!(minutes_ago(200_000, 200_000 - 2 * 86_400), "2 days ago");
        assert_eq!(minutes_ago(1000, 1000 - 30), "just now");
        assert_eq!(minutes_ago(200_000, 200_000 - 1500 * 60), "1 day ago");
        assert_eq!(minutes_ago(500_000, 500_000 - 3000 * 60), "2 days ago");
        assert_eq!(minutes_ago(1000, 5000), "just now");
        assert_eq!(lower_first("Writing the card fields"), "writing the card fields");
        assert_eq!(lower_first("GPT notes"), "GPT notes");
    }
}
