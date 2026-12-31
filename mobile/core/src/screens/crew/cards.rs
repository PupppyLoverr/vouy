use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::chat::ChatScreen;
use super::data::{Card, Mate, Msg, Picture, Relay, Steps};
use super::look;
use super::team::{NewTeam, Plan};
use crate::app::{App, Cx, How, Route, Screen};
use crate::kit;
use crate::ui::{Node, Role, center, col, div, icon, image, row, spinner, text};

pub fn people_words(card: &Card) -> String {
    let names: Vec<&str> = card.people.iter().map(|p| p.name.as_str()).collect();
    let who = match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} then {last}", rest.join(", ")),
    };
    match (&card.project, who.is_empty()) {
        (Some(p), false) => format!("{p}, {who}"),
        (Some(p), true) => p.clone(),
        (None, _) => who,
    }
}

pub fn steps_line(t: &crate::app::Theme, steps: &Steps, at: &str) -> Node {
    let steps = steps.clone();
    kit::summary(t, steps.said.clone(), false).key(("steps", at)).does(move |cx| cx.present(StepsSheet(steps.clone()), How::Sheet))
}

fn small_button(t: &crate::app::Theme, words: &str, main: bool) -> Node {
    let (bg, ink) = if main { (crate::ui::hex(0xffffff), crate::ui::hex(0x000000)) } else { (t.fill2, t.text) };
    let (bg, ink) = if main && !t.dark { (t.text, t.bg) } else { (bg, ink) };
    center().flex1().h(44.).px(12.).round(14.).bg(bg).role(Role::Button).child(text(words).text_size(16.).weight(500).color(ink).nowrap())
}

pub fn card(cx: &mut Cx, m: &Msg, c: &Card, mates: &[Mate], with: &str) -> Option<Node> {
    let t = cx.t;
    let base = |n: Node| n.bg(t.fill).round(16.);
    Some(match c.kind.as_str() {
        "task" => {
            let mut faces = row().shrink0();
            for (i, p) in c.people.iter().take(4).enumerate() {
                let f = look::person(cx, p, mates, 32.).shadow(0., 0., 0., 2.5, t.fill).round(16.);
                faces = faces.child(if i == 0 { f } else { f.ml(-7.) });
            }
            let words = col()
                .flex1()
                .child(text(c.goal.clone()).font(17., 23.).weight(600))
                .child(text(if c.started.is_some() { "Started".to_string() } else { people_words(c) }).font(15., 21.).color(t.muted));
            let top = row().gap(12.).child(words).child(faces);
            let buttons = match &c.started {
                Some(id) => {
                    let id = id.clone();
                    row().gap(8.).mt(14.).child(small_button(&t, "Open", false).go(Route::Team(id)))
                }
                None => {
                    let (msg, plan) = (m.id.clone(), Plan::from_card(c, &m.id));
                    let with = with.to_string();
                    row()
                        .gap(8.)
                        .mt(14.)
                        .child(small_button(&t, "Change it", false).does(move |cx| cx.present(NewTeam::new(plan.clone()), How::Sheet)))
                        .child(small_button(&t, "Start", true).tap(move |_: &mut ChatScreen, cx| start_task(cx, &msg, &with)))
                }
            };
            base(col().p(16.)).child(top).child(buttons)
        }
        "choices" => {
            let mut rows = Vec::new();
            for (i, choice) in c.choices.iter().enumerate() {
                let (id, pick) = (m.id.clone(), choice.clone());
                let r = row()
                    .gap(12.)
                    .h(52.)
                    .role(Role::Button)
                    .when(i > 0, |n| n.edge(1., 0., 0., 0., t.line))
                    .child(text(choice.clone()).font(17., 23.).track(0.).flex1().one_line())
                    .child(kit::chev(&t))
                    .tap(move |s: &mut ChatScreen, cx| s.pick(cx, &id, &pick));
                rows.push(r);
            }
            base(col().px(16.)).kids(rows)
        }
        "checks" => {
            let mut rows = Vec::new();
            for (i, k) in c.checks.iter().enumerate() {
                let mark = if k.ok { icon("check", 20.).color(t.good) } else { icon("close", 20.).color(t.bad) };
                rows.push(
                    row()
                        .h(if i > 0 { 49. } else { 48. })
                        .text_size(17.)
                        .when(i > 0, |n| n.edge(1., 0., 0., 0., t.line))
                        .child(text(k.label.clone()).flex1().one_line())
                        .child(text(k.detail.clone()).text_size(15.).color(t.muted).mr(12.).nowrap())
                        .child(mark)
                        .say(format!("{}, {}", k.label, if k.ok { "works" } else { "fails" })),
                );
            }
            base(col().px(16.)).kids(rows)
        }
        "note" => {
            let saved = c.at.map(|at| format!("Saved {}", saved_day(cx, at))).unwrap_or_else(|| "Saved".into());
            base(row().gap(14.).h(64.).mt(-4.).px(16.))
                .role(Role::Button)
                .child(icon("memory", 22.).color(t.muted))
                .child(col().flex1().child(text(c.title.clone()).font(17., 23.).one_line()).child(text(saved).font(15., 20.).color(t.muted)))
                .child(kit::chev(&t))
                .go(Route::Memory)
        }
        "pictures" => {
            let mut tiles = Vec::new();
            for p in c.pictures.iter().take(4) {
                let path = full_path(c.project.as_deref(), &p.path);
                let shown = picture(cx, &path);
                let label = p.label.clone();
                let tile = col()
                    .flex1()
                    .max_w(200.)
                    .items_center()
                    .child(div().h(128.).w_full().round(8.).clip().bg(t.fill2).child(shown.clone()))
                    .child(text(p.label.clone()).font(14., 18.).color(t.muted).mt(10.))
                    .say(label.clone())
                    .does(move |cx| cx.present(Viewer { path: path.clone(), label: label.clone() }, How::Sheet));
                tiles.push(tile);
            }
            base(row().gap(12.).p(16.).items_start()).kids(tiles)
        }
        _ => return None,
    })
}

pub fn saved_day(cx: &App, at: i64) -> String {
    let d = kit::date(cx, at);
    if d.year == kit::date(cx, cx.now()).year { format!("{} {}", d.date, d.month_name()) } else { format!("{} {} {}", d.date, d.month_name(), d.year) }
}

pub fn full_path(project: Option<&str>, path: &str) -> String {
    match project {
        Some(p) if !path.starts_with('/') && !path.starts_with(&format!("{p}/")) => format!("{p}/{path}"),
        _ => path.to_string(),
    }
}

fn extension(kind: &str) -> &str {
    match kind {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "img",
    }
}

pub fn loaded(cx: &mut Cx, m: &Msg) -> usize {
    let Some(c) = m.card.as_ref().filter(|c| c.kind == "pictures") else { return 0 };
    let paths: Vec<String> = c.pictures.iter().take(4).map(|p| full_path(c.project.as_deref(), &p.path)).collect();
    paths.iter().filter(|path| cx.get::<Picture>("files.picture", json!({ "path": path })).data.is_some()).count()
}

pub fn picture(cx: &mut Cx, path: &str) -> Node {
    let t = cx.t;
    let got = cx.get::<Picture>("files.picture", json!({ "path": path }));
    match (&got.data, &got.error) {
        (Some(p), _) => match saved(&cx.cache, path, p) {
            Some(file) => image(file).inset(0.).abs(),
            None => center().inset(0.).abs().child(icon("image", 22.).color(t.muted)),
        },
        (None, Some(_)) => center().inset(0.).abs().child(icon("image", 22.).color(t.muted)),
        _ => center().inset(0.).abs().child(spinner(18., t.muted, 2.)),
    }
}

static SAVED: LazyLock<Mutex<HashMap<u64, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn saved(cache: &std::path::Path, path: &str, p: &Picture) -> Option<String> {
    let id = crate::ui::hash((path, p.data.len(), p.data.get(..64), p.data.get(p.data.len().saturating_sub(64)..)));
    let mut known = SAVED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(file) = known.get(&id).filter(|f| std::path::Path::new(f).exists()) {
        return Some(file.clone());
    }
    let file: PathBuf = cache.join(format!("crew-{id:016x}.{}", extension(&p.kind)));
    if !file.exists() {
        let bytes = STANDARD.decode(p.data.as_bytes()).ok()?;
        std::fs::create_dir_all(cache).ok()?;
        std::fs::write(&file, bytes).ok()?;
    }
    let file = file.display().to_string();
    if known.len() > 64 {
        known.clear();
    }
    known.insert(id, file.clone());
    Some(file)
}

fn start_task(cx: &mut Cx, msg: &str, with: &str) {
    let (msg, with) = (msg.to_string(), with.to_string());
    cx.post("crew.task_new", json!({"from": msg}), move |_: &mut ChatScreen, cx, got| match got {
        Ok(v) => {
            let relay: Relay = serde_json::from_value(v).unwrap_or_default();
            cx.guess("crew.chat", &json!({"with": with}), |chat| mark_started(chat, &msg, &relay.id));
            cx.forget("crew");
            if !relay.id.is_empty() {
                cx.open(Route::Team(relay.id));
            }
        }
        Err(why) => cx.sorry(why),
    });
}

pub fn mark_started(chat: &mut Value, msg: &str, task: &str) {
    for m in chat["messages"].as_array_mut().into_iter().flatten().filter(|m| m["id"] == msg) {
        m["card"]["started"] = json!(task);
    }
}

pub struct StepsSheet(pub Steps);

impl Screen for StepsSheet {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let rows: Vec<Node> = self
            .0
            .list
            .iter()
            .map(|s| {
                let name = match s.kind.as_str() {
                    "read" => "file",
                    "search" => "search",
                    "edit" => "edit",
                    "execute" => "terminal",
                    _ => "check",
                };
                let mark = if s.ok { icon("check", 18.).color(t.good) } else { icon("close", 18.).color(t.bad) };
                row()
                    .gap(14.)
                    .h(48.)
                    .px(18.)
                    .child(icon(name, 20.).color(t.muted))
                    .child(text(s.title.clone()).text_size(17.).one_line().flex1())
                    .child(mark)
            })
            .collect();
        let body = if rows.is_empty() { vec![text("Nothing to show.").font(16., 23.).color(t.muted).px(18.)] } else { rows };
        kit::sheet(cx, &self.0.said, None, body)
    }
}

pub struct Viewer {
    pub path: String,
    pub label: String,
}

impl Screen for Viewer {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let shown = picture(cx, &self.path);
        let w = (cx.room.w - 52.).max(100.);
        let frame = div().mx(18.).h(w * 0.84).round(12.).clip().bg(cx.t.fill2).child(shown);
        kit::sheet(cx, &self.label, None, [frame])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::data::Person;

    #[test]
    fn task_card_words() {
        let p = |n: &str| Person { name: n.into(), ..Default::default() };
        let c = Card { project: Some("site".into()), people: vec![p("Maker"), p("Tester")], ..Default::default() };
        assert_eq!(people_words(&c), "site, Maker then Tester");
        let c = Card { project: None, people: vec![p("A"), p("B"), p("C")], ..Default::default() };
        assert_eq!(people_words(&c), "A, B then C");
        assert_eq!(full_path(Some("site"), "shots/a.png"), "site/shots/a.png");
        assert_eq!(full_path(Some("site"), "site/a.png"), "site/a.png");
    }
}
