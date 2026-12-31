use serde_json::{Value, json};

use super::data::{Helper, HookAsk, Places, RuleText, Script, SkillFull};
use super::sheets::{Choose, Confirm, Field, words_page};
use crate::app::{Cx, How, Screen, Theme};
use crate::kit::{self, Look};
use crate::ui::{Node, Role, black, col, div, input, row, text};

pub fn does(command: &str, project: Option<&str>) -> String {
    let first = command.split_whitespace().next().unwrap_or_default();
    let base = if matches!(first, "paplay" | "afplay" | "aplay" | "play" | "ffplay" | "say") { "Plays a sound".to_string() } else { format!("Runs {command}") };
    match project {
        Some(p) if !base.starts_with("Plays") => format!("{base} in {p}"),
        _ => base,
    }
}

pub fn good_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && !matches!(name, "main" | "agent") && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().chain(c).collect())
}

fn answer(cx: &mut Cx, op: &str, project: &str, done: &'static str) {
    let p = project.to_string();
    cx.guess("knows.hooks", &json!({}), |v| {
        if let Some(asks) = v["asks"].as_array_mut() {
            asks.retain(|a| a["project"].as_str() != Some(&p));
        }
    });
    cx.post(op, json!({"project": project}), move |_: &mut super::ext::Ext, cx, got| match got {
        Ok(_) => cx.toast(done),
        Err(why) => cx.sorry(why),
    });
}

pub fn ask_card(t: &Theme, a: &HookAsk) -> Node {
    let what = if a.script.is_some() { format!("Runs this script {}", lower_first(&a.when)) } else { format!("Runs a command {}", lower_first(&a.when)) };
    let well = if t.dark { black(0.4) } else { t.fill2 };
    let mut code = row()
        .h(50.)
        .my(14.)
        .px(16.)
        .round(12.)
        .bg(well)
        .text_size(15.)
        .color(t.muted)
        .child(text(a.command.clone()).mono().track(0.).color(t.text).one_line().flex1());
    if a.script.is_some() {
        let (project, hook) = (a.project.clone(), a.id.clone());
        code = code
            .child(text(if a.lines == 1 { "1 line".to_string() } else { format!("{} lines", a.lines) }).mr(6.).nowrap())
            .child(kit::chev(t))
            .role(Role::Button)
            .say(format!("Read {}", a.command))
            .does(move |cx| cx.present(ScriptPage { project: project.clone(), hook: hook.clone() }, How::Push));
    }
    let (p1, p2) = (a.project.clone(), a.project.clone());
    let off = super::bt(t, "Keep it off", Look::Fill).does(move |cx| answer(cx, "knows.hook_keep_off", &p1, "Its hooks stay off"));
    let trust = super::bt(t, "Trust it", Look::Main).does(move |cx| answer(cx, "knows.hook_trust", &p2, "Trusted"));
    let also = (!a.servers.is_empty()).then(|| text(format!("Also lets in {}", a.servers.join(", "))).font(14., 20.).color(t.muted).pb(12.).mt(-4.));
    col()
        .mx(16.)
        .mt(8.)
        .p(18.)
        .round(16.)
        .bg(t.fill)
        .key(("ask", &a.project, &a.id))
        .child(text(format!("{} wants to add a hook", a.project)).font(17., 23.).weight(600))
        .child(text(what).font(15., 21.).color(t.muted).mt(2.))
        .child(code)
        .kids(also)
        .child(row().gap(8.).child(off).child(trust))
}

pub fn add_skill() -> Field {
    Field::new("Add a skill", "", "github.com/sam/release-notes", "Add", |cx, from| {
        let from = from.to_string();
        cx.toast("Adding the skill");
        cx.under(|_: &mut super::ext::Ext, cx| {
            cx.post("knows.skill_add", json!({"from": from}), |_: &mut super::ext::Ext, cx, got| match got {
                Ok(v) => {
                    let names: Vec<&str> = v["added"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    cx.toast(if names.is_empty() { "Nothing new was added".to_string() } else { format!("Added {}", names.join(", ")) });
                }
                Err(why) => cx.sorry(why),
            })
        });
    })
    .note("A git link, or a folder in the work folder with a SKILL.md in it.")
}

fn top_bar(cx: &Cx, right: Option<Node>) -> Node {
    kit::top(cx, kit::back(&cx.t), "", "", right)
}

pub struct SkillPage {
    pub id: String,
}

impl Screen for SkillPage {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<SkillFull>("knows.skill", json!({"skill": self.id}));
        let body = match super::state(&t, &got, "knows") {
            Some(n) => n,
            None => {
                let s = got.data.unwrap_or_default();
                let id = s.id.clone();
                let switch = kit::tog(&t, s.on).say("Use it").switched(move |_: &mut SkillPage, cx, on| {
                    let id = id.clone();
                    cx.guess("knows.skill", &json!({"skill": id}), |v| v["on"] = json!(on));
                    cx.save("knows.skill_set", json!({"skill": id, "on": on}));
                });
                let files = match s.files {
                    0 | 1 => String::new(),
                    n => format!("{n} files"),
                };
                let mut text_body = s.text.clone();
                if s.cut {
                    text_body.push_str("\n...");
                }
                col()
                    .child(words_page(cx, &s.title, &s.about, &text_body, true))
                    .child(kit::grp(&t, [kit::line("Use it", files).right(switch).node(&t)]).mt(16.))
            }
        };
        let id = self.id.clone();
        let trash = kit::circ(&t, "trash", "Remove").does(move |cx| {
            let id = id.clone();
            cx.present(
                Confirm::new("Remove this skill?", "Its folder goes to the trash on the server.", "Remove", move |cx| {
                    cx.save("knows.skill_delete", json!({"skill": id}));
                    cx.under(|_: &mut SkillPage, cx| cx.back());
                }),
                How::Sheet,
            );
        });
        kit::page(cx, kit::list(cx, "", 120., [body]), [top_bar(cx, Some(trash))])
    }
}

const EFFORTS: [(&str, &str); 7] = [("", "Same as the task"), ("low", "Low"), ("medium", "Medium"), ("high", "High"), ("xhigh", "Extra high"), ("max", "Max"), ("auto", "Auto")];

#[derive(Default)]
pub struct HelperPage {
    name: String,
    project: Option<String>,
    fresh: bool,
    loaded: bool,
    keep: Helper,
    busy: bool,
    changed: bool,
}

impl HelperPage {
    pub fn fresh() -> Self {
        Self { fresh: true, loaded: true, keep: Helper { place: "yours".into(), ..Helper::default() }, ..Self::default() }
    }

    pub fn open(name: &str, project: Option<String>) -> Self {
        Self { name: name.into(), project, ..Self::default() }
    }

    fn kept_key(&self) -> String {
        if self.fresh { "helper:new".into() } else { format!("helper:{}:{}", self.project.clone().unwrap_or_default(), self.name) }
    }

    fn take_kept(&mut self, cx: &mut Cx) {
        let Some(v) = kit::kept(cx, &self.kept_key()).and_then(|w| serde_json::from_str::<Value>(&w).ok()) else { return };
        let h = &mut self.keep;
        for (k, field) in [("name", &mut h.name), ("about", &mut h.about), ("prompt", &mut h.prompt)] {
            if let Some(w) = v[k].as_str() {
                *field = w.to_string();
            }
        }
        self.changed = true;
    }

    fn save(&mut self, cx: &mut Cx) {
        let h = &self.keep;
        let name = if self.fresh { h.name.trim().to_lowercase().replace(' ', "-") } else { self.name.clone() };
        if name.is_empty() {
            return cx.sorry("Give the helper a name.");
        }
        if self.fresh && !good_name(&name) {
            return cx.sorry("Use small letters, digits, - and _ in the name, not main or agent.");
        }
        if self.fresh && h.about.trim().is_empty() {
            return cx.sorry("Say in a few words what the helper does.");
        }
        let effort: Value = h.effort.clone().filter(|e| !e.is_empty()).map_or(Value::Null, Value::from);
        let args = json!({"name": name, "about": h.about.trim(), "model": h.model, "effort": effort, "prompt": h.prompt, "new": self.fresh});
        self.busy = true;
        cx.post("knows.helper_save", args, |s: &mut HelperPage, cx, got| {
            s.busy = false;
            match got {
                Ok(_) => {
                    s.changed = false;
                    kit::keep(cx, &s.kept_key(), None);
                    cx.toast("Saved");
                    cx.back();
                }
                Err(why) => cx.sorry(why),
            }
        });
    }

    fn pick_model(&mut self, cx: &mut Cx) {
        let got = cx.get::<Value>("accounts.models", json!({}));
        let mut items = vec![(String::new(), "Same as the task".to_string(), String::new())];
        let mut from: Vec<(String, String)> = Vec::new();
        if let Some(v) = got.data {
            for m in v["models"].as_array().into_iter().flatten() {
                let id = m["model"].as_str().unwrap_or_default();
                if !id.is_empty() {
                    items.push((id.into(), m["name"].as_str().unwrap_or(id).into(), m["sub"].as_str().unwrap_or_default().into()));
                    from.push((id.into(), m["account"].as_str().unwrap_or_default().into()));
                }
            }
        }
        let on = self.keep.model.clone().unwrap_or_default();
        cx.present(
            Choose::new("Model", items.clone(), &on, move |cx, id| {
                let title = items.iter().find(|i| i.0 == id).map(|i| i.1.clone());
                let account = from.iter().find(|f| f.0 == id).map(|f| f.1.clone()).unwrap_or_default();
                let id = id.to_string();
                crate::screens::home::before_sending(cx, &account, move |cx| {
                    let (id, title) = (id.clone(), title.clone());
                    cx.under(|s: &mut HelperPage, _cx| {
                        s.keep.model = (!id.is_empty()).then_some(id);
                        s.keep.model_title = title;
                    });
                });
            }),
            How::Sheet,
        );
    }

    fn pick_effort(&mut self, cx: &mut Cx) {
        let items = EFFORTS.iter().map(|(id, t)| (id.to_string(), t.to_string(), String::new())).collect();
        let on = self.keep.effort.clone().unwrap_or_default();
        cx.present(
            Choose::new("Effort", items, &on, |cx, id| {
                let id = id.to_string();
                cx.under(|s: &mut HelperPage, _cx| s.keep.effort = (!id.is_empty()).then_some(id));
            }),
            How::Sheet,
        );
    }
}

impl Screen for HelperPage {
    fn open(&mut self, cx: &mut Cx) {
        if self.fresh {
            self.take_kept(cx);
        }
    }

    fn close(&mut self, cx: &mut Cx) {
        let h = &self.keep;
        let words = json!({"name": h.name, "about": h.about, "prompt": h.prompt}).to_string();
        kit::keep(cx, &self.kept_key(), self.changed.then_some(words.as_str()));
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        if !self.loaded {
            let mut args = json!({"name": self.name});
            if let Some(p) = &self.project {
                args["project"] = json!(p);
            }
            let got = cx.get::<Helper>("knows.helper", args);
            if let Some(h) = got.data.clone() {
                self.keep = (*h).clone();
                self.loaded = true;
                self.take_kept(cx);
            } else if let Some(n) = super::state(&t, &got, "knows") {
                return kit::page(cx, kit::list(cx, "", 120., [n]), [top_bar(cx, None)]);
            }
        }
        let h = self.keep.clone();
        let mine = h.place != "project";
        let field = |head: &str, value: &str, hint: &str, key: &'static str, pick: fn(&mut Helper) -> &mut String| {
            let typed = move |s: &mut HelperPage, _: &mut Cx, w: &str| {
                *pick(&mut s.keep) = w.into();
                s.changed = true;
            };
            col()
                .pad(10., 18., 10., 18.)
                .child(text(head.to_string()).text_size(14.).color(t.muted))
                .child(input(value.to_string(), hint.to_string()).font(17., 25.).hint_color(t.faint).key(key).typed(typed))
        };
        let mut card = col().mx(16.).py(4.).round(16.).clip().bg(t.fill);
        if self.fresh {
            card = card.child(field("Name", &h.name, "test-writer", "name", |h| &mut h.name)).child(div().h(1.).mx(18.).bg(t.line));
        }
        card = card.child(field("What it does", &h.about, "Writes tests for new code", "about", |h| &mut h.about));
        let model = h.model_title.clone().or(h.model.clone()).unwrap_or_else(|| "Same as the task".into());
        let effort = EFFORTS.iter().find(|e| Some(e.0) == h.effort.as_deref()).map_or_else(|| h.effort.clone().unwrap_or_else(|| "Same as the task".into()), |e| e.1.to_string());
        let picks = kit::grp(
            &t,
            [
                kit::line("Model", "").right(kit::val(&t, model)).node(&t).role(Role::Button).say("Model").tap(|s: &mut HelperPage, cx| s.pick_model(cx)),
                kit::line("Effort", "").right(kit::val(&t, effort)).node(&t).role(Role::Button).say("Effort").tap(|s: &mut HelperPage, cx| s.pick_effort(cx)),
            ],
        )
        .mt(14.);
        let prompt = input(h.prompt.clone(), "You review changes and never edit files.")
            .multi(40)
            .min_h(160.)
            .font(16., 23.)
            .hint_color(t.faint)
            .key("prompt")
            .typed(|s: &mut HelperPage, _cx, w| {
                s.keep.prompt = w.into();
                s.changed = true;
            });
        let tools = match &h.tools {
            Some(list) if !list.is_empty() => format!("Tools: {}", list.join(", ")),
            Some(_) => "No tools".into(),
            None => String::new(),
        };
        let head = if self.fresh { "New helper".to_string() } else if h.title.is_empty() { h.name.clone() } else { h.title.clone() };
        let mut kids = vec![super::heading(&head)];
        if mine {
            kids.extend([
                card,
                picks,
                super::label(&t, "How it works", 20.),
                div().mx(16.).mt(6.).p(16.).round(16.).bg(t.fill).child(prompt),
                row().px(16.).pt(18.).child(kit::bt(&t, if self.busy { "Saving" } else { "Save" }, Look::Main).tap(|s: &mut HelperPage, cx| if !s.busy { s.save(cx) })),
            ]);
        } else {
            let place = h.project.clone().unwrap_or_default();
            kids.push(words_page(cx, "", &format!("From the {place} project. Change it in the project's .vouy folder."), &h.prompt, false));
        }
        if !tools.is_empty() {
            kids.push(kit::note(&t, tools));
        }
        let right = (mine && !self.fresh).then(|| {
            let name = self.name.clone();
            kit::circ(&t, "trash", "Delete helper").does(move |cx| {
                let name = name.clone();
                cx.present(
                    Confirm::new("Delete this helper?", "It goes to the trash on the server.", "Delete", move |cx| {
                        cx.save("knows.helper_delete", json!({"name": name}));
                        cx.under(|s: &mut HelperPage, cx| {
                            s.changed = false;
                            cx.back();
                        });
                    }),
                    How::Sheet,
                );
            })
        });
        kit::page(cx, kit::list(cx, "", 120., kids), [top_bar(cx, right)])
    }
}

pub struct RulePage {
    id: String,
    text: String,
    loaded: bool,
    changed: bool,
    busy: bool,
}

impl RulePage {
    pub fn new(id: &str) -> Self {
        Self { id: id.into(), text: String::new(), loaded: false, changed: false, busy: false }
    }

    fn save(&mut self, cx: &mut Cx) {
        self.busy = true;
        cx.post("knows.rule_save", json!({"rule": self.id, "text": self.text}), |s: &mut RulePage, cx, got| {
            s.busy = false;
            match got {
                Ok(_) => {
                    s.changed = false;
                    kit::keep(cx, &format!("rule:{}", s.id), None);
                    cx.toast("Saved");
                }
                Err(why) => cx.sorry(why),
            }
        });
    }
}

impl Screen for RulePage {
    fn close(&mut self, cx: &mut Cx) {
        let key = format!("rule:{}", self.id);
        kit::keep(cx, &key, self.changed.then_some(self.text.as_str()));
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<RuleText>("knows.rule", json!({"rule": self.id}));
        if !self.loaded {
            match (&got.data, super::state(&t, &got, "knows")) {
                (Some(r), _) => {
                    self.text = r.text.clone();
                    self.loaded = true;
                    if let Some(words) = kit::kept(cx, &format!("rule:{}", self.id)).filter(|w| *w != r.text) {
                        self.text = words;
                        self.changed = true;
                    }
                }
                (None, Some(n)) => return kit::page(cx, kit::list(cx, "", 120., [n]), [top_bar(cx, None)]),
                _ => {}
            }
        }
        let (place, file) = self.id.split_once('/').unwrap_or(("everywhere", "AGENTS.md"));
        let head = if place == "everywhere" { "Everywhere".to_string() } else { place.to_string() };
        let editor = input(self.text.clone(), "# Rules\n- Ask before pushing to main")
            .multi(400)
            .min_h(300.)
            .font(14., 21.)
            .mono()
            .track(0.)
            .hint_color(t.faint)
            .key("rule")
            .typed(|s: &mut RulePage, _cx, w| {
                s.text = w.into();
                s.changed = true;
            });
        let kids = [
            super::heading(&head),
            text(if file == "CLAUDE.md" { format!("{file}. Vouy doesn't read it, but you can keep it here.") } else { format!("{file}. Vouy reads it at the start of each task.") }).font(15., 21.).color(t.muted).px(24.).mt(-10.).pb(16.),
            div().mx(16.).p(16.).round(16.).bg(t.code).child(editor),
        ];
        let save = self.changed.then(|| {
            kit::clus(&t, [crate::ui::center().h(44.).px(14.).role(Role::Button).child(text(if self.busy { "Saving" } else { "Save" }).text_size(16.).weight(500)).tap(|s: &mut RulePage, cx| {
                if !s.busy {
                    s.save(cx)
                }
            })])
        });
        kit::page(cx, kit::list(cx, "", 300., kids), [top_bar(cx, save)])
    }
}

pub struct ScriptPage {
    pub project: String,
    pub hook: String,
}

impl Screen for ScriptPage {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Script>("knows.hook_script", json!({"project": self.project, "hook": self.hook}));
        let body = match super::state(&t, &got, "knows") {
            Some(n) => n,
            None => {
                let s = got.data.unwrap_or_default();
                let mut words = s.text.clone();
                if s.cut {
                    words.push_str("\n...");
                }
                words_page(cx, &s.path, &format!("{} wants to run this", self.project), &words, true)
            }
        };
        kit::page(cx, kit::list(cx, "", 120., [body]), [top_bar(cx, None)])
    }
}

const EVENTS: [(&str, &str); 5] = [
    ("Stop", "When a task is done"),
    ("PostToolUse", "After each edit"),
    ("PreToolUse", "Before each command"),
    ("UserPromptSubmit", "When you send a message"),
    ("SessionStart", "When a task starts"),
];

#[derive(Default)]
pub struct AddHook {
    event: usize,
    command: String,
    project: Option<String>,
}

impl AddHook {
    fn add(&mut self, cx: &mut Cx) {
        let command = self.command.trim().to_string();
        if command.is_empty() {
            return cx.sorry("Type the command to run.");
        }
        let (event, when) = EVENTS[self.event.min(EVENTS.len() - 1)];
        cx.save("knows.hook_add", json!({"event": event, "when": when, "command": command, "project": self.project}));
        cx.back();
    }
}

impl Screen for AddHook {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let when = EVENTS[self.event.min(EVENTS.len() - 1)].1;
        let place = self.project.clone().unwrap_or_else(|| "Every project".into());
        let rows = [
            kit::line("When", "").right(kit::val(&t, when)).node(&t).role(Role::Button).say("When").tap(|s: &mut AddHook, cx| {
                let items = EVENTS.iter().enumerate().map(|(i, e)| (i.to_string(), e.1.to_string(), String::new())).collect();
                let on = s.event.to_string();
                cx.present(
                    Choose::new("When", items, &on, |cx, id| {
                        let i = id.parse().unwrap_or(0);
                        cx.under(|s: &mut AddHook, _cx| s.event = i);
                    }),
                    How::Sheet,
                );
            }),
            kit::line("Use it in", "").right(kit::val(&t, place)).node(&t).role(Role::Button).say("Use it in").tap(|s: &mut AddHook, cx| {
                let got = cx.get::<Places>("files.projects", json!({}));
                let mut items = vec![(String::new(), "Every project".to_string(), String::new())];
                items.extend(got.data.map(|p| p.projects.iter().map(|p| (p.name.clone(), p.name.clone(), String::new())).collect::<Vec<_>>()).unwrap_or_default());
                let on = s.project.clone().unwrap_or_default();
                cx.present(
                    Choose::new("Use it in", items, &on, |cx, id| {
                        let id = id.to_string();
                        cx.under(|s: &mut AddHook, _cx| s.project = (!id.is_empty()).then_some(id));
                    }),
                    How::Sheet,
                );
            }),
        ];
        let field = input(self.command.clone(), "cargo fmt")
            .h(52.)
            .px(16.)
            .bg(t.fill2)
            .round(14.)
            .font(15., 21.)
            .mono()
            .track(0.)
            .hint_color(t.muted)
            .key("command")
            .focus_now(true)
            .typed(|s: &mut AddHook, _cx, w| s.command = w.into())
            .submit(|s: &mut AddHook, cx| s.add(cx));
        let cancel = kit::bt(&t, "Cancel", Look::Fill).basis(140.).grow(0.).does(|cx| cx.back());
        let add = kit::bt(&t, "Add", Look::Main).tap(|s: &mut AddHook, cx| s.add(cx));
        kit::sheet(cx, "Add a hook", None, [div().px(18.).child(field), kit::grp(&t, rows).mx(10.).mt(12.), row().gap(8.).px(18.).pt(18.).child(cancel).child(add)])
    }
}

#[cfg(test)]
mod tests {
    use super::{does, good_name, lower_first};

    #[test]
    fn hook_words() {
        assert_eq!(does("paplay done.oga", None), "Plays a sound");
        assert_eq!(does("cargo fmt", Some("aurora")), "Runs cargo fmt in aurora");
        assert_eq!(lower_first("Before each commit"), "before each commit");
        assert!(good_name("test-writer_2"));
        assert!(!good_name("main"));
        assert!(!good_name("Tester"));
    }
}
