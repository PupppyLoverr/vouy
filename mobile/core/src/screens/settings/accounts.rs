use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Value, json};

use super::sheets::{Save, Typed, choose, confirm};
use super::{head, page, pill, quiet, red};
use crate::app::{App, Asked, Cmd, Cx, How, Route, Screen, Theme};
use crate::kit::{self, Look};
use crate::ui::{Keys, Mood, Node, Return, Role, center, col, icon, input, one, row, scroll, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Acct {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub how: String,
    pub status: String,
    pub works: bool,
    pub hint: Option<String>,
    pub default: bool,
    pub own: bool,
    pub admin: bool,
    pub models: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Offer {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub how: String,
    pub flow: String,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct List {
    pub accounts: Vec<Acct>,
    pub add: Vec<Offer>,
    pub fallback: String,
    pub fallback_label: String,
    pub machine: String,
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
    pub effort_labels: HashMap<String, String>,
}

pub fn brand(t: &Theme, name: &str) -> Node {
    let file = match name {
        "claude" => "providers/claude",
        "chatgpt" => "providers/openai",
        "gemini" => "providers/gemini",
        "grok" => "providers/grok",
        "copilot" => "providers/githubcopilot",
        "openrouter" => "providers/openrouter",
        "ollama" => "providers/ollama",
        _ => "plus",
    };
    center().w(28.).shrink0().color(t.text).child(icon(file, 24.))
}

fn status(t: &Theme, a: &Acct, most: f32) -> Node {
    if a.works {
        row().child(text(a.status.clone()).one_line().max_w(most).mr(8.)).child(icon("check", 20.).color(t.good).mr(-3.))
    } else {
        row().child(text(a.status.clone()).one_line().max_w(most).color(t.bad).mr(6.)).child(kit::chev(t))
    }
}

fn found(words: &str, name: &str) -> bool {
    words.trim().is_empty() || name.to_lowercase().contains(&words.trim().to_lowercase())
}

#[derive(Default)]
pub struct Providers {
    search: Option<String>,
}

pub fn start(cx: &mut App, offer: &Offer) {
    let (id, name) = (offer.id.clone(), offer.name.clone());
    match offer.flow.as_str() {
        _ if offer.icon == "own" || id.is_empty() => cx.open(Route::Own(None)),
        "key" => key_sheet(cx, &id, &name),
        "local" => cx.toast(format!("Start {name} on your server and Vouy finds it.")),
        _ => super::ask(cx, "accounts.signin", json!({"account": id}), move |cx, got| match got {
            Ok(v) => SignIn::open(cx, &name, &v),
            Err(why) => cx.sorry(why),
        }),
    }
}

fn key_sheet(cx: &mut App, id: &str, name: &str) {
    let id = id.to_string();
    Typed::new(&format!("{name} key"), "", "Paste the key", move |_cx, key| {
        if key.is_empty() {
            return Save::Wrong("Paste the key first.".into());
        }
        Save::Post("accounts.add_key", json!({"account": id, "key": key}))
    })
    .note("It goes to your server and is never shown again.")
    .keys(Keys::Plain)
    .secure()
    .open(cx);
}

impl Screen for Providers {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got: Asked<List> = cx.get("accounts.list", json!({}));
        let right = kit::circ(&t, if self.search.is_some() { "close" } else { "search" }, "Search 60 services").tap(|s: &mut Providers, _cx| {
            s.search = if s.search.is_some() { None } else { Some(String::new()) };
        });
        let Some(d) = got.data.as_deref().cloned() else {
            return page(cx, kit::back(&t), "AI accounts", Some(right), vec![quiet(cx, got.busy, got.error, "accounts")]);
        };
        let words = self.search.clone().unwrap_or_default();
        let mut kids = Vec::new();
        if let Some(q) = &self.search {
            kids.push(
                row().px(16.).pb(14.).child(
                    input(q.clone(), "Search")
                        .h(44.)
                        .px(16.)
                        .bg(t.fill2)
                        .round(14.)
                        .text_size(17.)
                        .flex1()
                        .key("search")
                        .focus_now(true)
                        .keys(Keys::Search, Return::Search)
                        .typed(|s: &mut Providers, _cx, w| s.search = Some(w.into())),
                ),
            );
        }
        let most = super::room(cx);
        let have: Vec<Node> = d
            .accounts
            .iter()
            .filter(|a| found(&words, &a.name))
            .map(|a| {
                let a2 = a.clone();
                kit::line(a.name.clone(), "")
                    .left(brand(&t, &a.icon))
                    .right(status(&t, a, most))
                    .node(&t)
                    .key(&a.id)
                    .role(Role::Button)
                    .does(move |cx| cx.present(Account { id: a2.id.clone() }, How::Sheet))
            })
            .collect();
        if !have.is_empty() {
            kids.push(kit::grp(&t, have));
        } else if self.search.is_none() {
            kids.push(kit::note(&t, "No AI accounts yet. Add one below and Vouy can start tasks."));
        }
        let offers: Vec<Node> = d
            .add
            .iter()
            .filter(|o| found(&words, &o.name))
            .map(|o| {
                let o2 = o.clone();
                kit::line(o.name.clone(), "")
                    .left(brand(&t, &o.icon))
                    .right(super::more(&t, o.note.as_deref().unwrap_or_default()))
                    .node(&t)
                    .key(format!("add-{}", o.id))
                    .role(Role::Button)
                    .does(move |cx| start(cx, &o2))
            })
            .collect();
        if !offers.is_empty() {
            kids.push(head(&t, "Add another"));
            kids.push(kit::grp(&t, offers));
        }
        if self.search.is_none() {
            let on = d.fallback.clone();
            let label = if d.fallback_label.is_empty() { "Try the next one".to_string() } else { d.fallback_label.clone() };
            kids.push(
                kit::grp(
                    &t,
                    [super::nav(&t, "When one fails", &label).does(move |cx| {
                        let items = vec![("next".to_string(), "Try the next one".to_string()), ("stop".into(), "Stop and tell me".into())];
                        choose(cx, "When one fails", items, &on, |cx, id| {
                            let id2 = id.to_string();
                            cx.guess("accounts.list", &json!({}), move |v| {
                                v["fallback"] = json!(id2);
                                v["fallback_label"] = json!(if id2 == "stop" { "Stop and tell me" } else { "Try the next one" });
                            });
                            cx.save("accounts.fallback", json!({"mode": id}));
                        });
                    })],
                )
                .mt(14.),
            );
        } else if kids.len() == 1 {
            kids.push(kit::empty(&t, Mood::Idle, "Nothing found", ""));
        }
        page(cx, kit::back(&t), "AI accounts", Some(right), kids)
    }
}

pub struct Account {
    id: String,
}

impl Screen for Account {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let list: Asked<List> = cx.get("accounts.list", json!({}));
        let models: Asked<Models> = cx.get("accounts.models", json!({}));
        let Some(a) = list.data.as_ref().and_then(|l| l.accounts.iter().find(|a| a.id == self.id).cloned()) else {
            return kit::sheet(cx, "", None, [kit::loading(&t)]);
        };
        let mut rows: Vec<Node> = Vec::new();
        let sub = match &a.hint {
            Some(h) => format!("{}, {h}", a.status),
            None => a.status.clone(),
        };
        rows.push(col().px(18.).pb(8.).child(text(sub).font(16., 23.).color(if a.works { t.muted } else { t.bad })));
        let mine: Vec<Model> = models.data.as_ref().map(|m| m.models.iter().filter(|m| m.account == a.id).cloned().collect()).unwrap_or_default();
        if !mine.is_empty() {
            rows.push(col().px(18.).pt(8.).pb(2.).child(text("New tasks use").font(15., 21.).color(t.muted)));
            for m in mine {
                let on = m.default;
                let (acc, model) = (m.account.clone(), m.model.clone());
                rows.push(
                    row()
                        .h(52.)
                        .px(18.)
                        .gap(12.)
                        .role(Role::Button)
                        .picked(on)
                        .child(
                            col()
                                .flex1()
                                .child(text(m.name.clone()).font(17., 24.).one_line())
                                .child(text(m.sub.clone()).font(14., 19.).color(t.muted).one_line()),
                        )
                        .when(on, |n| n.child(icon("check", 21.).color(t.info)))
                        .does(move |cx| {
                            let (acc, model) = (acc.clone(), model.clone());
                            crate::screens::home::before_sending(cx, &acc.clone(), move |cx| {
                                let (a2, m2) = (acc.clone(), model.clone());
                                cx.guess("accounts.models", &json!({}), move |v| {
                                    if let Some(l) = v["models"].as_array_mut() {
                                        for r in l.iter_mut() {
                                            r["default"] = json!(r["account"] == a2.as_str() && r["model"] == m2.as_str());
                                        }
                                    }
                                });
                                cx.save("accounts.default", json!({"account": acc, "model": model}));
                            });
                        }),
                );
            }
        }
        if a.admin || a.how == "admin" {
            rows.push(col().px(18.).pt(12.).child(text("Your team's admin set this account.").font(15., 21.).color(t.muted)));
            return kit::sheet(cx, &a.name, None, [scroll().max_h((cx.room.h * 0.62).max(240.)).child(col().kids(rows))]);
        }
        let mut acts = Vec::new();
        let (id, name) = (a.id.clone(), a.name.clone());
        if a.own {
            let id = id.clone();
            acts.push(kit::bt(&t, "Edit", Look::Fill).does(move |cx| {
                cx.back();
                cx.open(Route::Own(Some(id.clone())));
            }));
        } else if a.how == "key" {
            let (id, name) = (id.clone(), name.clone());
            acts.push(kit::bt(&t, "New key", Look::Fill).does(move |cx| key_sheet(cx, &id, &name)));
        } else if a.how == "signin" {
            let offer = Offer { id: id.clone(), name: name.clone(), icon: a.icon.clone(), how: "signin".into(), flow: "paste".into(), note: None };
            acts.push(kit::bt(&t, "Sign in again", Look::Fill).does(move |cx| start(cx, &offer)));
        }
        acts.push(kit::bt(&t, "Remove", Look::Bad).does(move |cx| {
            let (id, name) = (id.clone(), name.clone());
            confirm(cx, &format!("Remove {name}?"), "Vouy signs out and forgets its key on your server. Tasks that use it stop.", "Remove", move |cx| {
                let gone = id.clone();
                cx.guess("accounts.list", &json!({}), move |v| {
                    if let Some(l) = v["accounts"].as_array_mut() {
                        l.retain(|a| a["id"] != gone.as_str());
                    }
                });
                cx.close_over();
                cx.save("accounts.remove", json!({"account": id}));
            });
        }));
        rows.push(row().px(18.).pt(16.).gap(10.).kids(acts));
        kit::sheet(cx, &a.name, None, [scroll().max_h((cx.room.h * 0.62).max(240.)).child(col().kids(rows))])
    }
}

pub struct SignIn {
    name: String,
    flow: String,
    code: Option<String>,
    wait: String,
    say: String,
    address: String,
    why: Option<String>,
    busy: bool,
    done: bool,
}

impl SignIn {
    fn open(cx: &mut App, name: &str, v: &Value) {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        if let Some(url) = v["url"].as_str().filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
            cx.cmd(Cmd::Visit { url: url.into() });
        }
        cx.present(
            SignIn {
                name: name.into(),
                flow: s("flow"),
                code: v["code"].as_str().map(String::from),
                wait: s("wait"),
                say: s("say"),
                address: String::new(),
                why: None,
                busy: false,
                done: false,
            },
            How::Sheet,
        );
    }

    fn poll(&mut self, cx: &mut Cx) {
        if self.wait != "auto" || self.done {
            return;
        }
        cx.post("accounts.signin_state", json!({"flow": self.flow}), |s: &mut SignIn, cx, got| match got {
            Ok(v) if v["state"] == "done" => {
                s.done = true;
                cx.toast(format!("{} is ready", s.name));
                cx.back();
            }
            Ok(v) if v["state"] == "failed" => s.why = Some(v["error"].as_str().unwrap_or("The sign-in failed. Try again.").into()),
            _ => cx.after(2000, |s: &mut SignIn, cx| s.poll(cx)),
        });
    }

    fn finish(&mut self, cx: &mut Cx) {
        if self.address.trim().is_empty() || self.busy {
            self.why = Some("Paste the address the page ended on.".into());
            return;
        }
        self.busy = true;
        cx.post("accounts.signin_finish", json!({"flow": self.flow, "address": self.address.trim()}), |s: &mut SignIn, cx, got| {
            s.busy = false;
            match got {
                Ok(_) => {
                    s.done = true;
                    cx.toast(format!("{} is ready", s.name));
                    cx.back();
                }
                Err(why) => s.why = Some(why),
            }
        });
    }
}

impl Screen for SignIn {
    fn open(&mut self, cx: &mut Cx) {
        if self.wait == "auto" {
            cx.after(2000, |s: &mut SignIn, cx| s.poll(cx));
        }
    }

    fn close(&mut self, cx: &mut Cx) {
        if !self.done {
            let here = cx.here();
            let work = cx.core.call(&here, json!({"op": "accounts.signin_cancel", "flow": self.flow}));
            cx.spawn(work, |_, _| {});
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let mut kids = vec![col().px(18.).child(text(self.say.clone()).font(16., 23.).color(t.muted))];
        if let Some(code) = &self.code {
            let c = code.clone();
            kids.push(text(code.clone()).font(34., 42.).weight(600).mono().track(2.).text_center().pt(18.).can_pick().does(move |cx| cx.copy(c.clone())));
        }
        if self.wait == "paste" {
            kids.push(
                row().px(18.).pt(16.).child(
                    input(self.address.clone(), "http://localhost:...")
                        .h(52.)
                        .px(16.)
                        .bg(t.fill2)
                        .round(14.)
                        .text_size(16.)
                        .mono()
                        .flex1()
                        .key("address")
                        .keys(Keys::Url, Return::Done)
                        .typed(|s: &mut SignIn, _cx, w| {
                            s.address = w.into();
                            s.why = None;
                        })
                        .submit(|s: &mut SignIn, cx| s.finish(cx)),
                ),
            );
        } else {
            kids.push(row().middle().gap(10.).pt(18.).color(t.muted).child(kit::spin(&t)).child(text("Waiting for the page").text_size(15.)));
        }
        if let Some(why) = &self.why {
            kids.push(col().px(18.).pt(10.).child(text(why.clone()).font(15., 21.).color(t.bad)));
        }
        if self.wait == "paste" {
            kids.push(
                row().px(18.).pt(18.).child(kit::bt(&t, if self.busy { "Checking" } else { "Finish" }, Look::Main).tap(|s: &mut SignIn, cx| s.finish(cx))),
            );
        }
        kit::sheet(cx, &format!("Sign in to {}", self.name), None, kids)
    }
}

pub struct Own {
    account: Option<String>,
    name: String,
    url: String,
    key: String,
    hint: String,
    kind: String,
    models: Vec<(String, bool)>,
    typing_key: bool,
    busy: bool,
    testing: bool,
    loading: bool,
    failed: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct OwnModel {
    id: String,
    on: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct OwnGot {
    name: String,
    url: String,
    kind: String,
    hint: Option<String>,
    models: Vec<OwnModel>,
}

const KINDS: [(&str, &str); 3] = [("openai", "OpenAI"), ("anthropic", "Anthropic"), ("responses", "Responses")];

pub fn mask(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 8 {
        return "•".repeat(chars.len());
    }
    let first: String = chars[..3].iter().collect();
    let last: String = chars[chars.len() - 4..].iter().collect();
    format!("{first}{}{last}", "•".repeat(12))
}

impl Own {
    pub fn new(account: Option<String>) -> Self {
        Self {
            loading: account.is_some(),
            failed: None,
            account,
            name: String::new(),
            url: String::new(),
            key: String::new(),
            hint: String::new(),
            kind: "openai".into(),
            models: Vec::new(),
            typing_key: false,
            busy: false,
            testing: false,
        }
    }

    pub fn sample() -> Self {
        Self {
            name: "Office models".into(),
            url: "https://models.office.test/v1".into(),
            key: "sk-8d1e0c7b5a934f2a".into(),
            models: vec![("llama-4-70b".into(), true), ("qwen-3-coder".into(), true)],
            ..Self::new(None)
        }
    }

    fn test(&mut self, cx: &mut Cx) {
        if self.url.trim().is_empty() {
            cx.sorry("Type the address first.");
            return;
        }
        self.testing = true;
        let args = json!({"url": self.url.trim(), "key": self.key, "kind": self.kind, "account": self.account.clone().unwrap_or_default()});
        cx.post("accounts.own_probe", args, |s: &mut Own, cx, got| {
            s.testing = false;
            match got {
                Ok(v) => {
                    let found: Vec<String> =
                        v["models"].as_array().map(|l| l.iter().filter_map(|m| m.as_str().map(String::from)).collect()).unwrap_or_default();
                    let old = std::mem::take(&mut s.models);
                    s.models = found.iter().map(|m| (m.clone(), old.iter().find(|(o, _)| o == m).is_none_or(|(_, on)| *on))).collect();
                    let n = s.models.len();
                    cx.toast(format!("It answered with {n} model{}", if n == 1 { "" } else { "s" }));
                }
                Err(why) => cx.sorry(why),
            }
        });
    }

    fn save(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        if self.name.trim().is_empty() || self.url.trim().is_empty() {
            cx.sorry("Give it a name and an address.");
            return;
        }
        self.busy = true;
        let models: Vec<Value> = self.models.iter().map(|(id, on)| json!({"id": id, "on": on})).collect();
        let args = json!({"account": self.account.clone().unwrap_or_default(), "name": self.name.trim(), "url": self.url.trim(), "key": self.key, "kind": self.kind, "models": models});
        cx.post("accounts.own_save", args, |s: &mut Own, cx, got| {
            s.busy = false;
            match got {
                Ok(_) => {
                    s.key.clear();
                    cx.back();
                }
                Err(why) => cx.sorry(why),
            }
        });
    }
}

fn field(t: &Theme, label: &str, body: Node) -> Node {
    col().pad(10., 18., 10., 18.).child(text(label.to_string()).text_size(14.).color(t.muted)).child(body)
}

impl Screen for Own {
    fn open(&mut self, cx: &mut Cx) {
        self.load(cx);
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        if self.loading || self.failed.is_some() {
            let body = match &self.failed {
                Some(why) => {
                    col().child(kit::failed(&t, why)).child(row().px(40.).mt(18.).child(kit::bt(&t, "Try again", Look::Fill).tap(|s: &mut Own, cx| s.load(cx))))
                }
                None => kit::loading(&t),
            };
            return page(cx, kit::back(&t), "Your own", None, vec![body]);
        }
        self.form(cx)
    }
}

impl Own {
    fn load(&mut self, cx: &mut Cx) {
        let Some(id) = self.account.clone() else {
            return;
        };
        self.loading = true;
        self.failed = None;
        cx.post("accounts.own_get", json!({"account": id}), |s: &mut Own, cx, got| match got {
            Ok(v) => {
                s.loading = false;
                let g: OwnGot = serde_json::from_value(v).unwrap_or_default();
                s.name = g.name;
                s.url = g.url;
                s.kind = if g.kind.is_empty() { "openai".into() } else { g.kind };
                s.hint = g.hint.unwrap_or_default();
                s.models = g.models.into_iter().map(|m| (m.id, m.on)).collect();
                cx.dirty();
            }
            Err(why) => {
                s.loading = false;
                s.failed = Some(why);
            }
        });
    }

    fn form(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let plain = |v: &str, hint: &str, keys: Keys, key: &str| {
            input(v.to_string(), hint.to_string()).h(24.).font(17., 24.).key(key.to_string()).keys(keys, Return::Next).hint_color(t.faint)
        };
        let name = plain(&self.name, "Office models", Keys::Text, "name").typed(|s: &mut Own, _cx, w| s.name = w.into());
        let url = plain(&self.url, "https://", Keys::Url, "url").mono().text_size(16.).track(0.).typed(|s: &mut Own, _cx, w| s.url = w.into());
        let shown = if !self.key.is_empty() { mask(&self.key) } else { self.hint.replace('…', &"•".repeat(12)) };
        let key = if self.typing_key || shown.is_empty() {
            plain(&self.key, "sk-...", Keys::Plain, "key")
                .secure()
                .mono()
                .text_size(16.)
                .track(0.)
                .focus_now(self.typing_key)
                .typed(|s: &mut Own, _cx, w| s.key = w.into())
                .focused(|s: &mut Own, _cx, on| s.typing_key = on)
        } else {
            text(shown).mono().font(16., 24.).track(0.).role(Role::Field).say("Key").tap(|s: &mut Own, _cx| s.typing_key = true)
        };
        let fields = kit::grp(&t, [field(&t, "Name", name), field(&t, "Address", url), field(&t, "Key, if it needs one", key)]);
        let names: Vec<&str> = KINDS.iter().map(|(_, n)| *n).collect();
        let on = KINDS.iter().position(|(k, _)| *k == self.kind).unwrap_or(0);
        let kinds = kit::seg::<Own>(&t, &names, on, |s, _cx, i| s.kind = KINDS[i].0.into()).mx(16.);
        let test_word = if self.testing { "Testing" } else { "Test" };
        let models_head = row()
            .mt(14.)
            .pl(34.)
            .pr(24.)
            .h(34.)
            .text_size(16.)
            .color(t.muted)
            .child(text("Models it offers").flex1())
            .child(center().h(34.).px(10.).role(Role::Button).child(text(test_word).color(t.text).weight(500)).tap(|s: &mut Own, cx| s.test(cx)));
        let models = if self.models.is_empty() {
            kit::grp(&t, [kit::line("Test the address to see them", "").node(&t).role(Role::Button).tap(|s: &mut Own, cx| s.test(cx))])
        } else {
            let rows = self
                .models
                .iter()
                .enumerate()
                .map(|(i, (m, on))| {
                    let (m, on) = (m.clone(), *on);
                    one(m.clone(), crate::ui::hash((&m, on)), move || {
                        let row = super::sw(&t, &m, "", on).switched(move |s: &mut Own, _cx, on| {
                            if let Some(r) = s.models.get_mut(i) {
                                r.1 = on;
                            }
                        });
                        super::lined(&t, i == 0, row)
                    })
                })
                .collect();
            super::long(&t, rows)
        };
        let mut kids = vec![fields, kit::note(&t, "The key is saved on your server, not on this phone."), head(&t, "Works like"), kinds, models_head, models];
        if let Some(id) = self.account.clone() {
            let name = self.name.clone();
            kids.push(
                kit::grp(
                    &t,
                    [red(&t, "Remove").does(move |cx| {
                        let id = id.clone();
                        confirm(cx, &format!("Remove {name}?"), "Vouy forgets this address and its key on your server.", "Remove", move |cx| {
                            super::ask(cx, "accounts.remove", json!({"account": id}), |app, got| match got {
                                Ok(_) => {
                                    if let Some(at) = app.at_top().filter(|_| app.top_route().is_some_and(|r| matches!(r, Route::Own(_)))) {
                                        app.close_from(at);
                                    }
                                }
                                Err(why) => app.sorry(why),
                            });
                        });
                    })],
                )
                .mt(14.),
            );
        }
        let title = match &self.account {
            Some(_) if !self.name.is_empty() => self.name.clone(),
            Some(_) => "Your own".to_string(),
            None => "Add your own".to_string(),
        };
        let save = pill(&t, if self.busy { "Saving" } else { "Save" }).say("Save").tap(|s: &mut Own, cx| s.save(cx));
        page(cx, kit::back(&t), &title, Some(save), kids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_masked() {
        assert_eq!(mask("sk-8d1e0c7b5a934f2a"), "sk-••••••••••••4f2a");
        assert_eq!(mask("short"), "•••••");
        assert!(!mask("sk-supersecretkeyvalue1234").contains("secret"));
    }

    #[test]
    fn search_ignores_case() {
        assert!(found("open", "OpenRouter"));
        assert!(found("", "Grok"));
        assert!(!found("zz", "Grok"));
    }
}
