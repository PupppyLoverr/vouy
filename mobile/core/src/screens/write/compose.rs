use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use super::listen;
use crate::app::{Attached, Cx, Draft, Route, Screen, Theme};
use crate::kit;
use crate::ui::{Color, Node, On, Role, act, center, col, div, icon, image, input, level, rgba, rich, row, span, space, spinner, text, white};

pub type Send<S> = Arc<dyn Fn(&mut S, &mut Cx, Draft) + std::marker::Send + Sync>;
pub type Stop<S> = Arc<dyn Fn(&mut S, &mut Cx) + std::marker::Send + Sync>;

pub struct Ask<S> {
    pub busy: bool,
    pub sending: bool,
    pub crew: bool,
    pub focus: bool,
    pub commands: Vec<(String, String)>,
    pub above: Option<Node>,
    pub send: Send<S>,
    pub stop: Option<Stop<S>>,
}

impl<S: Screen> Ask<S> {
    pub fn new(send: impl Fn(&mut S, &mut Cx, Draft) + std::marker::Send + Sync + 'static) -> Self {
        Self { busy: false, sending: false, crew: false, focus: false, commands: Vec::new(), above: None, send: Arc::new(send), stop: None }
    }

    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn sending(mut self, on: bool) -> Self {
        self.sending = on;
        self
    }

    pub fn focus(mut self, on: bool) -> Self {
        self.focus = on;
        self
    }

    pub fn crew(mut self) -> Self {
        self.crew = true;
        self
    }

    pub fn commands(mut self, list: Vec<(String, String)>) -> Self {
        self.commands = list;
        self
    }

    pub fn above(mut self, n: Node) -> Self {
        self.above = Some(n);
        self
    }

    pub fn stop(mut self, f: impl Fn(&mut S, &mut Cx) + std::marker::Send + Sync + 'static) -> Self {
        self.stop = Some(Arc::new(f));
        self
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Mate {
    pub id: String,
    pub name: String,
    pub job: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Crew {
    pub mates: Vec<Mate>,
    pub project: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Command {
    pub name: String,
    pub about: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Commands {
    pub items: Vec<Command>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Model {
    pub account: String,
    pub model: String,
    pub name: String,
    pub icon: String,
    pub sub: String,
    pub efforts: Vec<String>,
    pub default: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Models {
    pub models: Vec<Model>,
    pub effort: String,
    pub fast: bool,
    pub effort_labels: std::collections::HashMap<String, String>,
}

impl Models {
    pub fn picked(&self, d: &Draft) -> Option<&Model> {
        let want = pick(d, "model");
        want.and_then(|w| self.models.iter().find(|m| model_id(m) == w)).or_else(|| self.models.iter().find(|m| m.default)).or(self.models.first())
    }

    pub fn effort(&self, d: &Draft) -> String {
        pick(d, "effort").map_or_else(|| self.effort.clone(), str::to_string)
    }

    pub fn label(&self, effort: &str) -> String {
        self.effort_labels.get(effort).cloned().unwrap_or_else(|| effort.to_string())
    }
}

pub fn model_id(m: &Model) -> String {
    format!("{}/{}", m.account, m.model)
}

pub fn pick<'a>(d: &'a Draft, name: &str) -> Option<&'a str> {
    d.picks.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

pub fn set_pick(d: &mut Draft, name: &str, value: &str) {
    d.picks.retain(|(k, _)| k != name);
    d.picks.push((name.into(), value.into()));
}

pub fn glow(t: &Theme) -> Color {
    if t.dark { white(0.12) } else { rgba(0, 0, 0, 0.06) }
}

pub fn soft_button(t: &Theme) -> Color {
    if t.dark { rgba(140, 140, 150, 0.24) } else { rgba(120, 120, 128, 0.14) }
}

pub fn low(cx: &Cx) -> f32 {
    if cx.keyboard > 0. { cx.keyboard + 12. } else { (cx.room.bottom - 12.).max(12.) }
}

pub fn side_room(cx: &Cx) -> f32 {
    ((cx.room.w - 720.) / 2.).max(12.)
}

pub enum Popup {
    None,
    Slash(String),
    At(String),
}

pub fn popup_of(text: &str) -> Popup {
    if let Some(rest) = text.strip_prefix('/')
        && !rest.contains(char::is_whitespace)
    {
        return Popup::Slash(rest.to_lowercase());
    }
    let last = text.rsplit(char::is_whitespace).next().unwrap_or_default();
    match last.strip_prefix('@') {
        Some(rest) if !rest.contains('@') => Popup::At(rest.to_lowercase()),
        _ => Popup::None,
    }
}

pub fn put_mention(text: &str, name: &str) -> String {
    let cut = text.rfind('@').unwrap_or(text.len());
    format!("{}@{name} ", &text[..cut])
}

pub fn round(t: &Theme, name: &str, label: &str) -> Node {
    center().size(40.).shrink0().bg(soft_button(t)).round(20.).color(t.text).say(label).role(Role::Button).child(icon(name, 21.))
}

pub fn sure(t: &Theme, name: &str, label: &str, on: bool) -> Node {
    let (bg, ink) = if on { (t.text, t.bg) } else { (soft_button(t), t.text) };
    center().size(40.).shrink0().bg(bg).round(20.).color(ink).say(label).role(Role::Button).when(!on, |n| n.opacity(0.45)).child(icon(name, 21.))
}

pub fn chip(t: &Theme, face: Node, words: &str) -> Node {
    kit::thick(row().h(38.).pad(0., 13., 0., 11.).gap(7.).shrink0().text_size(15.).weight(500).color(t.text).nowrap(), t, 19.)
        .role(Role::Button)
        .say(words)
        .child(face)
        .child(text(words))
}

pub fn shelf(t: &Theme, rows: Vec<Node>) -> Node {
    kit::thick(col().p(6.).mb(10.), t, 20.).key("shelf").kids(rows)
}

pub fn shelf_row(t: &Theme, lit: bool, face: Option<Node>, name: &str, about: &str) -> Node {
    row()
        .gap(12.)
        .h(48.)
        .px(12.)
        .round(14.)
        .when(lit, |n| n.bg(glow(t)))
        .kids(face)
        .child(text(name).text_size(17.).weight(500).nowrap())
        .child(text(about).flex1().text_size(15.).color(t.muted).text_right().one_line())
}

fn take(cx: &mut Cx, key: &str) -> Draft {
    let d = cx.draft(key);
    let out = d.clone();
    d.text.clear();
    d.files.clear();
    out
}

fn files_strip(t: &Theme, key: &str, files: &[Attached], busy: bool) -> Node {
    let x = |i: usize, key: String| {
        center()
            .abs()
            .right(-7.)
            .top(-7.)
            .size(24.)
            .round(12.)
            .bg(if t.dark { rgba(72, 72, 76, 1.) } else { rgba(200, 200, 205, 1.) })
            .border(2., if t.dark { rgba(30, 30, 31, 1.) } else { rgba(244, 244, 246, 1.) })
            .color(t.text)
            .say("Remove")
            .child(icon("close", 12.))
            .does(move |cx| {
                let files = &mut cx.draft(&key).files;
                if i < files.len() {
                    files.remove(i);
                }
            })
    };
    let one = |i: usize, f: &Attached| {
        let k = key.to_string();
        let done = super::send::progress().filter(|_| !super::send::remote(f));
        let wait = busy.then(|| {
            let turn = col().items_center().gap(3.).child(spinner(18., white(0.9), 2.)).kids(done.map(|p| text(format!("{p}%")).font(11., 13.).weight(600).color(white(0.9))));
            center().abs().inset(0.).round(12.).bg(rgba(0, 0, 0, 0.35)).child(turn)
        });
        if f.picture() {
            let src = f.path.display().to_string();
            return div().size(60.).shrink0().round(12.).bg(rgba(0, 0, 0, 1.)).child(image(src).inset(0.).round(12.)).kids(wait).child(x(i, k));
        }
        let size = size_words(f.size);
        row()
            .gap(9.)
            .wh(129., 60.)
            .px(10.)
            .shrink0()
            .round(12.)
            .bg(if t.dark { rgba(140, 140, 150, 0.2) } else { rgba(120, 120, 128, 0.12) })
            .child(icon("file", 22.).color(t.soft))
            .child(col().flex1().child(text(f.name.clone()).font(14., 19.).weight(500).one_line()).child(text(size).font(13., 17.).color(t.muted)))
            .kids(wait)
            .child(x(i, k))
    };
    let kids: Vec<Node> = files.iter().enumerate().map(|(i, f)| one(i, f)).collect();
    crate::ui::scroll().across().pad(6., 6., 4., 10.).child(row().gap(8.).items_start().kids(kids))
}

pub fn size_words(bytes: u64) -> String {
    match bytes {
        0 => String::new(),
        1..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.),
    }
}

fn model_chip(cx: &mut Cx, key: &str) -> Node {
    let t = cx.t;
    let got = cx.get::<Models>("accounts.models", json!({}));
    let d = cx.draft(key).clone();
    let (name, effort) = match got.data.as_deref() {
        Some(m) => match m.picked(&d) {
            Some(p) => (p.name.clone(), if p.efforts.is_empty() { String::new() } else { m.label(&m.effort(&d)) }),
            None => ("Model".into(), String::new()),
        },
        None => ("Model".into(), String::new()),
    };
    row()
        .gap(6.)
        .h(40.)
        .px(15.)
        .round(20.)
        .bg(soft_button(&t))
        .text_size(15.)
        .weight(500)
        .nowrap()
        .say("Model")
        .role(Role::Button)
        .child(text(name).one_line())
        .when(!effort.is_empty(), |n| n.child(text(effort).weight(400).color(t.muted)))
        .go(Route::Model(key.into()))
}

fn plan_chip(t: &Theme, key: &str) -> Node {
    let k = key.to_string();
    let ink = if t.dark { rgba(185, 206, 255, 1.) } else { t.info };
    row()
        .gap(6.)
        .h(40.)
        .pad(0., 12., 0., 14.)
        .round(20.)
        .bg(t.info.alpha(0.22))
        .color(ink)
        .say("Plan first")
        .role(Role::Button)
        .child(text("Plan first").text_size(15.).weight(500).track(0.).nowrap())
        .child(icon("close", 15.))
        .does(move |cx| cx.draft(&k).plan = false)
}

fn popup(cx: &mut Cx, key: &str, crew: bool, commands: &[(String, String)]) -> Option<Node> {
    let t = cx.t;
    let files_h = if cx.draft(key).files.is_empty() { 0. } else { 76. };
    let fit = (((cx.room.h - low(cx) - cx.room.top - 60. - 132. - files_h) / 48.).floor() as usize).clamp(1, 6);
    let text = cx.draft(key).text.clone();
    match popup_of(&text) {
        Popup::None => None,
        Popup::Slash(q) => {
            let mut all: Vec<(String, String)> = commands.to_vec();
            if let Some(got) = cx.get::<Commands>("knows.commands", json!({})).data {
                for c in &got.items {
                    if !all.iter().any(|(n, _)| *n == c.name) {
                        all.push((c.name.clone(), c.about.clone()));
                    }
                }
            }
            let hits: Vec<(String, String)> = all.into_iter().filter(|(n, _)| n.starts_with(&q)).take(fit).collect();
            if hits.is_empty() {
                return None;
            }
            let rows = hits
                .into_iter()
                .enumerate()
                .map(|(i, (name, about))| {
                    let k = key.to_string();
                    let n = name.clone();
                    shelf_row(&t, i == 0, None, &format!("/{name}"), &about).key(&name).does(move |cx| use_command(cx, &k, &n))
                })
                .collect();
            Some(shelf(&t, rows))
        }
        Popup::At(q) => {
            let mut rows = Vec::new();
            if let Some(got) = cx.get::<Crew>("crew.list", json!({})).data {
                for m in got.mates.iter().filter(|m| m.name.to_lowercase().starts_with(&q)).take(fit) {
                    let face = kit::head(cx, m.id.trim_start_matches("crew:"), 34., false);
                    let (k, name) = (key.to_string(), m.name.clone());
                    let lit = rows.is_empty();
                    rows.push(shelf_row(&t, lit, Some(face), &m.name, &m.job).key(&m.id).does(move |cx| {
                        let d = cx.draft(&k);
                        d.text = put_mention(&d.text, &name);
                    }));
                }
            }
            if !crew && q.chars().count() >= 2 {
                let got = cx.get::<Found>("files.find", json!({"q": q, "text": false}));
                for f in got.data.iter().flat_map(|g| g.names.iter()).take(fit - rows.len().min(fit)) {
                    let (k, path) = (key.to_string(), f.path.clone());
                    let lit = rows.is_empty();
                    rows.push(shelf_row(&t, lit, Some(icon("file", 22.).color(t.soft)), &f.name, &f.place).key(&f.path).does(move |cx| {
                        let d = cx.draft(&k);
                        d.text = put_mention(&d.text, &path);
                    }));
                }
            }
            (!rows.is_empty()).then(|| shelf(&t, rows))
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct FoundName {
    pub name: String,
    pub path: String,
    #[serde(rename = "where")]
    pub place: String,
    pub hit: Vec<usize>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct FoundText {
    pub name: String,
    pub path: String,
    #[serde(rename = "where")]
    pub place: String,
    pub line: u32,
    pub snippet: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Found {
    pub names: Vec<FoundName>,
    pub texts: Vec<FoundText>,
    pub cut: bool,
}

pub fn use_command(cx: &mut Cx, key: &str, name: &str) {
    match name {
        "flock" => {
            cx.draft(key).text.clear();
            cx.open(Route::Flock(None));
        }
        "usage" => {
            cx.draft(key).text.clear();
            cx.open(Route::Usage);
        }
        "permissions" => {
            cx.draft(key).text.clear();
            cx.open(Route::Runtime);
        }
        _ => cx.draft(key).text = format!("/{name} "),
    }
}

pub fn composer<S: Screen>(cx: &mut Cx, key: &str, hint: &str, ask: Ask<S>) -> Node {
    let t = cx.t;
    let d = cx.draft(key).clone();
    let listening = listen::state(key);
    let shown = if listening.is_some() { None } else { popup(cx, key, ask.crew, &ask.commands) };
    let veil = shown.is_some().then(|| div().abs().left(0.).right(0.).bottom(0.).top(cx.room.top + 44.).bg(t.bg).key("veil").say("Hide the keyboard").flag(act::QUIET).does(|cx| cx.blur()));
    let top = shown.or(ask.above);
    let files_h = if d.files.is_empty() { 0. } else { 76. };
    let above_h = if top.is_some() { 58. } else { 0. };
    let room = cx.room.h - low(cx) - cx.room.top - 60. - above_h - 70. - files_h;
    let most = ((room / 24.).floor() as usize).clamp(2, 8);
    let inside = match listening {
        Some((sure_words, live)) => {
            let mut spans = vec![span(sure_words)];
            if !live.is_empty() {
                spans.push(span(live).color(t.muted));
            }
            let words = div().pad(8., 10., 14., 10.).child(rich(spans).font(17., 24.).plain_wrap());
            let k = key.to_string();
            let k2 = key.to_string();
            let bar = row()
                .gap(8.)
                .child(round(&t, "close", "Cancel").does(move |cx| listen::stop(cx, &k, false)))
                .child(row().flex1().h(40.).px(6.).child(level(44, 3., t.info, t.faint).h(29.).w_full()))
                .child(sure(&t, "check", "Use it", true).does(move |cx| listen::stop(cx, &k2, true)));
            col().child(words).child(bar)
        }
        None => {
            let k = key.to_string();
            let field = input(d.text.clone(), hint)
                .multi(most)
                .font(17., 24.)
                .hint_color(t.muted)
                .spec(|s| s.tint = Some(t.info))
                .focus_now(cx.keyboard > 0. || ask.focus)
                .key("field")
                .act(On::Text, Arc::new(move |_, cx, said| cx.draft(&k).text = said.text.clone()));
            let field = div().pad(8., 10., 14., 10.).child(field);
            let k = key.to_string();
            let add = round(&t, "plus", "Add").go(Route::Attach(key.into()));
            let middle = if d.plan { plan_chip(&t, key) } else { model_chip(cx, key) };
            let mic = round(&t, "mic", "Dictate").does(move |cx| listen::start(cx, &k));
            let last = if ask.busy && !d.ready() {
                let stop = ask.stop.clone();
                center()
                    .size(40.)
                    .shrink0()
                    .bg(t.text)
                    .round(20.)
                    .say("Stop")
                    .role(Role::Button)
                    .child(kit::stop_mark().bg(t.bg))
                    .act(On::Tap, act(move |s: &mut S, cx, _| {
                        if let Some(f) = &stop {
                            f(s, cx);
                        }
                    }))
            } else {
                let send = ask.send.clone();
                let k = key.to_string();
                let ready = d.ready() && !ask.sending;
                sure(&t, "arrow-up", "Send", ready).act(On::Tap, act(move |s: &mut S, cx, _| {
                    if !cx.draft(&k).ready() {
                        return;
                    }
                    cx.tap(crate::app::Tap::Light);
                    let d = take(cx, &k);
                    send(s, cx, d);
                }))
            };
            let bar = row().gap(8.).h(40.).child(add).child(middle).child(space()).child(mic).child(last);
            col().when(!d.files.is_empty(), |n| n.child(files_strip(&t, key, &d.files, ask.sending))).child(field).child(bar)
        }
    };
    let panel = kit::thick(col().p(8.), &t, 28.).key("composer").child(inside);
    let side = side_room(cx);
    let compose = div().abs().left(side).right(side).bottom(low(cx)).key("compose").kids(top).child(panel);
    div().inset(0.).key("veiled").kids(veil).child(compose)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_opens_only_at_the_start() {
        assert!(matches!(popup_of("/rev"), Popup::Slash(q) if q == "rev"));
        assert!(matches!(popup_of("/"), Popup::Slash(q) if q.is_empty()));
        assert!(matches!(popup_of("/review this"), Popup::None));
        assert!(matches!(popup_of("fix a/b"), Popup::None));
    }

    #[test]
    fn at_opens_on_the_last_word() {
        assert!(matches!(popup_of("ok, bring it back then @"), Popup::At(q) if q.is_empty()));
        assert!(matches!(popup_of("hi @Sc"), Popup::At(q) if q == "sc"));
        assert!(matches!(popup_of("hi @Scout done"), Popup::None));
        assert!(matches!(popup_of("mail me@x"), Popup::None));
    }

    #[test]
    fn mention_replaces_the_partial_name() {
        assert_eq!(put_mention("ok then @sc", "Scout"), "ok then @Scout ");
        assert_eq!(put_mention("@", "Maker"), "@Maker ");
    }

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size_words(4000), "4 KB");
        assert_eq!(size_words(2048), "2 KB");
        assert_eq!(size_words(512), "512 bytes");
        assert_eq!(size_words(3_500_000), "3.3 MB");
    }
}
