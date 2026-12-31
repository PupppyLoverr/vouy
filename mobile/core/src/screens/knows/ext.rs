use serde_json::{Value, json};

use super::data::{Catalogue, Connector, Connectors, Helpers, Hooks, Login, Places, Popular, Rules, Skills};
use super::sheets::{Choose, Confirm};
use super::{extras, glyph, has, icon_box, item, label, small, tabs};
use crate::app::{Cx, Event, How, Screen, Theme};
use crate::kit::{self, Look};
use crate::ui::{Node, Role, black, col, div, hash, icon, input, one, row, stack, text};

const NAMES: [&str; 4] = ["Connectors", "Skills", "Helpers", "Hooks"];

pub struct Ext {
    pub tab: usize,
    q: String,
}

impl Ext {
    pub fn new(tab: usize) -> Self {
        Self { tab, q: String::new() }
    }

    fn add(&mut self, cx: &mut Cx) {
        match self.tab {
            0 => cx.present(Own { ask: true, ..Default::default() }, How::Sheet),
            1 => cx.present(extras::add_skill(), How::Sheet),
            2 => cx.present(extras::HelperPage::fresh(), How::Push),
            _ => cx.present(extras::AddHook::default(), How::Sheet),
        }
    }

    fn connectors(&self, cx: &mut Cx) -> Vec<Node> {
        let t = cx.t;
        let got = cx.get::<Connectors>("knows.connectors", json!({}));
        if let Some(n) = super::state(&t, &got, "knows") {
            return vec![n];
        }
        let all = got.data.unwrap_or_default();
        let q = self.q.clone();
        let mine: Vec<&Connector> = all.items.iter().filter(|c| has(&format!("{} {}", c.title, c.about), &q)).collect();
        let found = if q.trim().is_empty() { None } else { cx.get::<Catalogue>("knows.catalogue", json!({"q": q.trim()})).data };
        let popular: Vec<Popular> = match found {
            Some(c) => c.items.iter().filter(|p| !p.added).cloned().collect(),
            None => all.popular.iter().filter(|p| has(&format!("{} {}", p.title, p.about), &q)).cloned().collect(),
        };
        if mine.is_empty() && popular.is_empty() {
            return vec![if q.trim().is_empty() {
                super::nothing(&t, "No connectors yet", "Add your own with the plus button.")
            } else {
                super::nothing(&t, "Nothing found", "Try other words.")
            }];
        }
        let mut out = Vec::new();
        let look = hash(format!("{t:?}"));
        let n = mine.len();
        let rows: Vec<_> = mine
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let c = c.clone();
                let rev = hash((format!("{c:?}"), i + 1 == n, look));
                one(("c", c.name.clone(), c.project.clone()), rev, move || {
                    let (name, project) = (c.name.clone(), c.project.clone());
                    let face = icon_box(&t, kit::brand(if c.icon.is_empty() { &c.name } else { &c.icon }, 23.).color(t.text));
                    let title = if c.title.is_empty() { &c.name } else { &c.title };
                    let about = match (&c.error, c.about.is_empty()) {
                        (Some(e), _) if c.state == "failed" => e.clone(),
                        (_, true) => c.address.clone().unwrap_or_default(),
                        _ => c.about.clone(),
                    };
                    item(&t, Some(face), title, &about, Some(status(&t, &c)), 82., i + 1 == n).role(Role::Button).say(title.clone()).does(move |cx| {
                        cx.present(Detail { name: name.clone(), project: project.clone() }, How::Sheet)
                    })
                })
            })
            .collect();
        out.push(stack(0., rows));
        if !popular.is_empty() {
            out.push(label(&t, "Popular", 20.));
            let n = popular.len();
            let rows: Vec<_> = popular
                .into_iter()
                .enumerate()
                .map(|(i, p)| {
                    let rev = hash((format!("{p:?}"), i + 1 == n, look));
                    one(("p", p.id.clone()), rev, move || {
                        let (id, title) = (p.id.clone(), p.title.clone());
                        let face = icon_box(&t, kit::brand(&p.icon, 23.).color(t.text));
                        let right = if p.can {
                            small(&t, "Connect").say(format!("Connect {}", p.title)).does(move |cx| connect(cx, "knows.connect", json!({"connector": id}), &title))
                        } else {
                            kit::tag(&t, "Not yet", None)
                        };
                        item(&t, Some(face), &p.title, &p.about, Some(right), 82., i + 1 == n)
                    })
                })
                .collect();
            out.push(stack(0., rows));
        }
        out
    }

    fn skills(&self, cx: &mut Cx) -> Vec<Node> {
        let t = cx.t;
        let got = cx.get::<Skills>("knows.skills", json!({}));
        if let Some(n) = super::state(&t, &got, "knows") {
            return vec![n];
        }
        let all = got.data.unwrap_or_default();
        let list: Vec<_> = all.items.iter().filter(|s| has(&format!("{} {} {}", s.title, s.about, s.name), &self.q)).collect();
        if list.is_empty() {
            return vec![if self.q.trim().is_empty() {
                super::nothing(&t, "No skills yet", "Add one from a git link or a folder.")
            } else {
                super::nothing(&t, "Nothing found", "Try other words.")
            }];
        }
        let n = list.len();
        let rows: Vec<_> = list
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let title = if s.title.is_empty() { s.name.clone() } else { s.title.clone() };
                let (id, about, on, last) = (s.id.clone(), s.about.clone(), s.on, i + 1 == n);
                one(&s.id, hash((&title, &about, on, last, t.dark)), move || skill_row(&t, &id, &title, &about, on, last))
            })
            .collect();
        let mut out = vec![stack(0., rows)];
        if all.cut {
            out.push(kit::note(&t, "Only the first 500 skills are shown."));
        }
        out
    }

    fn helpers(&self, cx: &mut Cx) -> Vec<Node> {
        let t = cx.t;
        let got = cx.get::<Helpers>("knows.helpers", json!({}));
        let rules = cx.get::<Rules>("knows.rules", json!({}));
        let mut out = Vec::new();
        match super::state(&t, &got, "knows") {
            Some(n) => out.push(n),
            None => {
                let all = got.data.unwrap_or_default();
                let list: Vec<_> = all.items.iter().filter(|h| has(&format!("{} {}", h.title, h.about), &self.q)).collect();
                if list.is_empty() {
                    out.push(text("No helpers yet. Add one with the plus button.").font(15., 21.).color(t.muted).px(24.).py(12.));
                }
                let n = list.len();
                for (i, h) in list.into_iter().enumerate() {
                    let (name, project) = (h.name.clone(), h.project.clone());
                    let sub = match (&h.working, &h.model_title) {
                        (Some(p), _) => format!("Working in {p}"),
                        (None, Some(m)) if h.model.is_some() => format!("Uses {m}"),
                        _ => h.about.clone(),
                    };
                    let right = if h.working.is_some() { kit::face(&t, crate::ui::Mood::Work, 28.) } else { kit::chev(&t) };
                    let title = if h.title.is_empty() { &h.name } else { &h.title };
                    out.push(item(&t, Some(glyph(&t, helper_icon(&h.name))), title, &sub, Some(right), 63., i + 1 == n).key(("h", &h.name, &h.project)).role(Role::Button).say(title.clone()).does(
                        move |cx| cx.present(extras::HelperPage::open(&name, project.clone()), How::Push),
                    ));
                }
            }
        }
        let list: Vec<_> = rules.data.map(|r| r.items.clone()).unwrap_or_default().into_iter().filter(|r| has(&format!("{} {}", r.place, r.file), &self.q)).collect();
        if !list.is_empty() {
            out.push(label(&t, "Rules Vouy follows", 20.));
            let n = list.len();
            for (i, r) in list.into_iter().enumerate() {
                let everywhere = r.place == "everywhere";
                let title = if everywhere { "Everywhere".to_string() } else { r.place.clone() };
                let lines = if r.lines == 1 { "1 line".to_string() } else { format!("{} lines", r.lines) };
                let mut sub = match (r.exists, everywhere) {
                    (false, _) => "Not written yet".to_string(),
                    (true, true) => lines,
                    (true, false) => format!("{}, {lines}", r.file),
                };
                if !r.used {
                    sub.push_str(", Vouy doesn't read it");
                }
                let id = r.id.clone();
                out.push(item(&t, Some(glyph(&t, if everywhere { "book" } else { "folder" })), &title, &sub, Some(kit::chev(&t)), 63., i + 1 == n).key(("r", &r.id)).role(Role::Button).say(title.clone()).does(move |cx| {
                    cx.present(extras::RulePage::new(&id), How::Push)
                }));
            }
        }
        out
    }

    fn hooks(&self, cx: &mut Cx) -> Vec<Node> {
        let t = cx.t;
        let got = cx.get::<Hooks>("knows.hooks", json!({}));
        if let Some(n) = super::state(&t, &got, "knows") {
            return vec![n];
        }
        let all = got.data.unwrap_or_default();
        let mut out = Vec::new();
        if !all.on {
            let switch = kit::tog(&t, false).say("Run hooks").switched(|_: &mut Ext, cx, on| {
                cx.guess("knows.hooks", &json!({}), |v| v["on"] = json!(on));
                cx.save("knows.hooks_on", json!({"on": on}));
            });
            out.push(kit::grp(&t, [kit::line("Hooks are off", "None of them run until you turn this on").right(switch).node(&t)]).mt(8.));
        }
        for a in all.asks.iter().filter(|a| has(&format!("{} {} {}", a.project, a.when, a.command), &self.q)) {
            out.push(extras::ask_card(&t, a));
        }
        let list: Vec<_> = all.items.iter().filter(|h| has(&format!("{} {}", h.when, h.command), &self.q)).collect();
        out.push(label(&t, "Your hooks", 20.));
        if list.is_empty() {
            out.push(text("No hooks yet.").font(15., 21.).color(t.muted).px(24.).py(12.));
        }
        let n = list.len();
        for (i, h) in list.into_iter().enumerate() {
            let (id, project) = (h.id.clone(), h.project.clone());
            let right = if h.state == "waiting" {
                small(&t, "Trust").does(|cx| cx.save("knows.hook_trust", json!({})))
            } else {
                kit::tog(&t, h.on && h.state != "disabled").say(h.when.clone()).switched(move |_: &mut Ext, cx, on| {
                    let id = id.clone();
                    cx.guess("knows.hooks", &json!({}), |v| set_where(&mut v["items"], "id", &id, "on", on));
                    let mut args = json!({"hook": id, "on": on});
                    if let Some(p) = &project {
                        args["project"] = json!(p);
                    }
                    cx.save("knows.hook_set", args);
                })
            };
            let sub = if h.state == "waiting" { "Changed, waits for you".to_string() } else { extras::does(&h.command, h.project.as_deref()) };
            out.push(item(&t, None, &h.when, &sub, Some(right), 24., i + 1 == n).key(("k", &h.id)));
        }
        out.extend(all.problems.iter().map(|p| kit::note(&t, p.clone())));
        out
    }
}

fn skill_row(t: &Theme, id: &str, title: &str, about: &str, on: bool, last: bool) -> Node {
    let (id, open) = (id.to_string(), id.to_string());
    let switch = kit::tog(t, on).say(format!("Use {title}")).switched(move |_: &mut Ext, cx, on| {
        let id = id.clone();
        cx.guess("knows.skills", &json!({}), |v| set_where(v, "id", &id, "on", on));
        cx.save("knows.skill_set", json!({"skill": id, "on": on}));
    });
    item(t, None, title, about, Some(switch), 24., last).role(Role::Button).say(title.to_string()).does(move |cx| cx.present(extras::SkillPage { id: open.clone() }, How::Push))
}

fn set_where(v: &mut Value, key: &str, id: &str, field: &str, on: bool) {
    let list = if v.get("items").is_some() { &mut v["items"] } else { v };
    if let Some(all) = list.as_array_mut() {
        for x in all.iter_mut().filter(|x| x[key].as_str() == Some(id)) {
            x[field] = json!(on);
        }
    }
}

pub fn helper_icon(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.contains("test") {
        "flask"
    } else if n.contains("review") || n.contains("read") {
        "eye"
    } else if n.contains("translat") || n.contains("lang") {
        "globe"
    } else if n.contains("doc") || n.contains("writ") {
        "file-edit"
    } else {
        "agent"
    }
}

fn status(t: &Theme, c: &Connector) -> Node {
    match c.state.as_str() {
        "ready" => icon("check", 20.).color(t.good).mr(-3.).say("Connected"),
        "needs_login" => {
            let (it, title) = (c.which(), c.title.clone());
            small(t, "Sign in").does(move |cx| connect(cx, "knows.login", it.clone(), &title))
        }
        "waiting" => kit::tag(t, "Waits for you", Some(t.wait)),
        "failed" => kit::tag(t, "Failed", Some(t.bad)),
        "off" => kit::tag(t, "Off", None),
        _ => kit::tag(t, "Set up", None),
    }
}

pub fn connect(cx: &mut Cx, op: &str, args: Value, title: &str) {
    cx.present(SignIn::start(op, args, title), How::Sheet);
}

impl Screen for Ext {
    fn close(&mut self, cx: &mut Cx) {
        crate::screens::write::hush_search(cx);
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let names: Vec<String> = NAMES.iter().map(|s| s.to_string()).collect();
        let bar = tabs(&t, &names, self.tab, true, |s: &mut Ext, cx, i| {
            s.tab = i;
            s.q.clear();
            cx.blur();
        })
        .mx(16.);
        let body = match self.tab {
            0 => self.connectors(cx),
            1 => self.skills(cx),
            2 => self.helpers(cx),
            _ => self.hooks(cx),
        };
        let list = kit::list(cx, "", 200., [super::heading("Extensions"), div().pad(14., 0., 8., 0.).child(bar), col().key(self.tab).kids(body)]);
        let what = ["Add your own", "Add a skill", "New helper", "Add a hook"][self.tab.min(3)];
        let plus = kit::circ(&t, "plus", what).tap(|s: &mut Ext, cx| s.add(cx));
        let hint = match self.tab {
            0 => match cx.get::<Connectors>("knows.connectors", json!({})).data.map(|c| c.count).filter(|n| *n > 0) {
                Some(1) => "Search 1 connector".into(),
                Some(n) => format!("Search {n} connectors"),
                None => "Search connectors".into(),
            },
            1 => "Search skills".into(),
            2 => "Search helpers".into(),
            _ => "Search hooks".into(),
        };
        let pill = super::pill(cx, super::Pill { hint: &hint, text: &self.q, search: true, key: "q" }, |s: &mut Ext, _cx, words| s.q = words.into(), |_: &mut Ext, cx| cx.blur());
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(plus)), pill])
    }
}

#[derive(Default)]
pub struct Own {
    pub name: String,
    pub address: String,
    pub command: String,
    pub by_command: bool,
    pub project: Option<String>,
    pub ask: bool,
    pub busy: bool,
}

impl Own {
    fn add(&mut self, cx: &mut Cx) {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return cx.sorry("Give it a name.");
        }
        let mut args = json!({"title": name, "project": self.project, "ask": self.ask});
        if self.by_command {
            let mut parts = self.command.split_whitespace().map(str::to_string);
            let Some(first) = parts.next() else { return cx.sorry("Type the command that starts it.") };
            args["command"] = json!(first);
            args["args"] = json!(parts.collect::<Vec<_>>());
        } else {
            let address = self.address.trim();
            if !(address.starts_with("https://") || address.starts_with("http://")) {
                return cx.sorry("The address starts with https://");
            }
            args["address"] = json!(address);
        }
        self.busy = true;
        let project = self.project.clone();
        cx.post("knows.connector_add", args, move |s: &mut Own, cx, got| {
            s.busy = false;
            match got {
                Ok(v) => {
                    let added = v["name"].as_str().unwrap_or_default().to_string();
                    let login = v["needs_login"].as_bool().unwrap_or(false);
                    cx.back();
                    if login {
                        connect(cx, "knows.login", json!({"name": added, "project": project}), &name);
                    } else {
                        cx.toast(format!("Added {name}"));
                    }
                }
                Err(why) => cx.sorry(why),
            }
        });
    }
}

impl Screen for Own {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let names = vec!["Address".to_string(), "Command".to_string()];
        let kind = tabs(&t, &names, usize::from(self.by_command), false, |s: &mut Own, _cx, i| s.by_command = i == 1).mx(18.);
        let field = |head: &str, value: &str, hint: &str, mono: bool, key: &'static str, set: fn(&mut Own, &str)| {
            let f = input(value.to_string(), hint.to_string()).font(if mono { 15. } else { 17. }, 25.).hint_color(t.faint).key(key).say(head);
            let f = if mono { f.mono().track(0.) } else { f };
            col().pad(10., 18., 10., 18.).child(text(head.to_string()).text_size(14.).color(t.muted)).child(f.typed(move |s: &mut Own, _cx, w| set(s, w)))
        };
        let name = field("Name", &self.name, "Rain data", false, "name", |s, w| s.name = w.into());
        let second = if self.by_command {
            field("Command", &self.command, "npx -y @scope/server", true, "command", |s, w| s.command = w.into())
        } else {
            field("Address", &self.address, "https://example.com/mcp", true, "address", |s, w| s.address = w.into())
        };
        let well = if t.dark { black(0.34) } else { t.fill };
        let card = col().mx(18.).py(4.).round(16.).clip().bg(well).child(name).child(div().h(1.).mx(18.).bg(t.line)).child(second);
        let place = self.project.clone().unwrap_or_else(|| "Every project".into());
        let use_in = kit::line("Use it in", "").left(icon("folder", 22.).color(t.text)).right(kit::val(&t, place)).node(&t).role(Role::Button).say("Use it in").tap(|s: &mut Own, cx| s.pick(cx));
        let ask = kit::line("Ask before each use", "")
            .left(icon("shield", 22.).color(t.text))
            .right(kit::tog(&t, self.ask).say("Ask before each use").switched(|s: &mut Own, _cx, on| s.ask = on))
            .node(&t);
        let cancel = kit::bt(&t, "Cancel", Look::Fill).basis(140.).grow(0.).does(|cx| cx.back());
        let add = kit::bt(&t, if self.busy { "Adding" } else { "Add" }, Look::Main).tap(|s: &mut Own, cx| if !s.busy { s.add(cx) });
        kit::sheet(
            cx,
            "Your own connector",
            None,
            [div().pad(4., 0., 14., 0.).child(kind), card, div().h(6.), use_in, ask, row().gap(8.).pad(14., 18., 0., 18.).child(cancel).child(add)],
        )
    }
}

impl Own {
    fn pick(&mut self, cx: &mut Cx) {
        let got = cx.get::<Places>("files.projects", json!({}));
        let mut items = vec![(String::new(), "Every project".to_string(), String::new())];
        items.extend(got.data.map(|p| p.projects.iter().map(|p| (p.name.clone(), p.name.clone(), String::new())).collect::<Vec<_>>()).unwrap_or_default());
        let on = self.project.clone().unwrap_or_default();
        cx.present(
            Choose::new("Use it in", items, &on, |cx, id| {
                let id = id.to_string();
                cx.under(|s: &mut Own, _cx| s.project = (!id.is_empty()).then_some(id));
            }),
            How::Sheet,
        );
    }
}

pub struct Detail {
    pub name: String,
    pub project: Option<String>,
}

impl Detail {
    fn flip(cx: &mut Cx, it: &Value, field: &'static str, op: &str, on: bool) {
        cx.guess("knows.connectors", &json!({}), |v| {
            for x in v["items"].as_array_mut().into_iter().flatten().filter(|x| x["name"] == it["name"] && x["project"] == it["project"]) {
                x[field] = json!(on);
            }
        });
        let mut ask = it.clone();
        ask["on"] = json!(on);
        cx.save(op, ask);
    }
}

impl Screen for Detail {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Connectors>("knows.connectors", json!({}));
        let Some(c) = got.data.and_then(|all| all.items.iter().find(|c| c.name == self.name && c.project == self.project).cloned()) else {
            return kit::sheet(cx, "Connector", None, [kit::note(&t, "This connector isn't there anymore.")]);
        };
        let title = if c.title.is_empty() { c.name.clone() } else { c.title.clone() };
        let state = match c.state.as_str() {
            "ready" => format!("Connected, {}", tools_words(c.tools.into())),
            "idle" => "Starts when a task needs it".into(),
            "needs_login" => "Needs you to sign in".into(),
            "waiting" => "Waits for your approval".into(),
            "failed" => c.error.clone().unwrap_or_else(|| "Failed".into()),
            _ => "Off".into(),
        };
        let place = c.project.clone().unwrap_or_else(|| "every project".into());
        let it = c.which();
        let on = kit::tog(&t, c.on).say("Use it").switched(move |_: &mut Detail, cx, on| Self::flip(cx, &it, "on", "knows.connector_set", on));
        let it = c.which();
        let ask = kit::tog(&t, c.ask).say("Ask before each use").switched(move |_: &mut Detail, cx, on| Self::flip(cx, &it, "ask", "knows.connector_ask", on));
        let rows = [kit::line("Use it", "").right(on).node(&t), kit::line("Ask before each use", "").right(ask).node(&t)];
        let (n1, n2, n3) = (c.which(), c.which(), c.which());
        let title2 = title.clone();
        let test = super::bt(&t, "Test", Look::Fill).does(move |cx| {
            cx.post("knows.connector_test", n1.clone(), |_: &mut Detail, cx, got| match got {
                Ok(v) if v["state"] == "ready" => cx.toast(format!("It works, {}", tools_words(v["tools"].as_u64().unwrap_or(0)))),
                Ok(v) => cx.sorry(v["error"].as_str().unwrap_or("It didn't answer.").to_string()),
                Err(why) => cx.sorry(why),
            });
        });
        let login = (c.kind == "address").then(|| {
            super::bt(&t, if c.state == "needs_login" { "Sign in" } else { "Sign in again" }, Look::Fill).does(move |cx| connect(cx, "knows.login", n2.clone(), &title2))
        });
        let title3 = title.clone();
        let remove = super::bt(&t, "Remove", Look::Bad).does(move |cx| {
            let n = n3.clone();
            cx.present(
                Confirm::new(&format!("Remove {title3}?"), "Vouy forgets it and its sign-in.", "Remove", move |cx| {
                    cx.save("knows.connector_remove", n.clone());
                    cx.close_over();
                }),
                How::Sheet,
            );
        });
        let about = match &c.address {
            Some(a) => a.clone(),
            None => c.about.clone(),
        };
        kit::sheet(
            cx,
            &title,
            None,
            [
                text(format!("{state}. Used in {place}.")).font(15., 21.).color(t.muted).px(18.),
                text(about).font(14., 20.).mono().track(0.).color(t.soft).px(18.).pt(6.).one_line(),
                kit::grp(&t, rows).mx(10.).mt(14.),
                row().gap(8.).px(18.).pt(14.).child(test).kids(login).child(remove),
            ],
        )
    }
}

pub struct SignIn {
    op: String,
    args: Value,
    name: String,
    title: String,
    url: Option<String>,
    address: String,
    busy: bool,
}

impl SignIn {
    pub fn start(op: &str, args: Value, title: &str) -> Self {
        Self { op: op.into(), args, name: String::new(), title: title.into(), url: None, address: String::new(), busy: true }
    }

    fn begin(&mut self, cx: &mut Cx) {
        let op = self.op.clone();
        cx.post(&op, self.args.clone(), |s: &mut SignIn, cx, got| {
            s.busy = false;
            match got.and_then(|v| serde_json::from_value::<Login>(v).map_err(|e| e.to_string())) {
                Ok(l) => {
                    s.name = l.name;
                    match l.url.filter(|u| !u.is_empty()) {
                        Some(url) => {
                            cx.cmd(crate::app::Cmd::SignIn { url: url.clone(), scheme: "vouy".into() });
                            s.url = Some(url);
                        }
                        None => {
                            cx.toast(format!("{} is connected", s.title));
                            cx.back();
                        }
                    }
                }
                Err(why) => {
                    cx.sorry(why);
                    cx.back();
                }
            }
        });
    }

    fn finish(&mut self, cx: &mut Cx, address: Option<String>) {
        if self.busy || self.url.is_none() {
            return;
        }
        self.busy = true;
        let mut args = json!({"name": self.name});
        if let Some(a) = address.filter(|a| a.starts_with("http")) {
            args["address"] = json!(a);
        }
        let title = self.title.clone();
        cx.post("knows.login_finish", args, move |s: &mut SignIn, cx, got| {
            s.busy = false;
            match got {
                Ok(_) => {
                    cx.toast(format!("{title} is connected"));
                    cx.back();
                }
                Err(why) => cx.sorry(why),
            }
        });
    }
}

impl Screen for SignIn {
    fn open(&mut self, cx: &mut Cx) {
        self.begin(cx);
    }

    fn event(&mut self, cx: &mut Cx, event: &Event) {
        if let Event::Signed { url } = event {
            let got = (!url.is_empty()).then(|| url.clone());
            self.finish(cx, got);
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let field = input(self.address.clone(), "http://127.0.0.1:...")
            .h(52.)
            .px(16.)
            .bg(t.fill2)
            .round(14.)
            .font(15., 21.)
            .mono()
            .hint_color(t.muted)
            .key("address")
            .typed(|s: &mut SignIn, _cx, w| s.address = w.trim().into())
            .submit(|s: &mut SignIn, cx| {
                let a = s.address.clone();
                s.finish(cx, Some(a));
            });
        let again = kit::bt(&t, "Open the page", Look::Fill).basis(160.).grow(0.).tap(|s: &mut SignIn, cx| {
            if let Some(url) = s.url.clone() {
                cx.cmd(crate::app::Cmd::SignIn { url, scheme: "vouy".into() });
            }
        });
        let done = kit::bt(&t, if self.busy { "Waiting" } else { "Done" }, Look::Main).tap(|s: &mut SignIn, cx| {
            let a = s.address.clone();
            s.finish(cx, (!a.is_empty()).then_some(a));
        });
        kit::sheet(
            cx,
            &format!("Sign in to {}", self.title),
            None,
            [
                text("Sign in on the page. If it ends on a page that doesn't load, copy its address and paste it here.").font(15., 21.).color(t.muted).px(18.).pb(14.),
                div().px(18.).child(field),
                row().gap(8.).px(18.).pt(18.).child(again).child(done),
            ],
        )
    }
}

fn tools_words(n: u64) -> String {
    if n == 1 { "1 tool".into() } else { format!("{n} tools") }
}

#[cfg(test)]
mod tests {
    use super::tools_words;

    #[test]
    fn one_tool_is_one_tool() {
        assert_eq!(tools_words(1), "1 tool");
        assert_eq!(tools_words(12), "12 tools");
    }
}
