use serde_json::{Value, json};

use super::data::{Memo, Memos, Places};
use super::sheets::{Confirm, Field};
use super::{has, item, tabs};
use crate::app::{Cx, Here, How, Screen, Theme};
use crate::kit::{self, Look};
use crate::ui::{Node, Role, col, div, hash, input, one, row, stack, text};

#[derive(Default)]
pub struct Memory {
    place: Option<usize>,
    q: String,
}

pub fn said_words(from: &str, on: bool, day: &str) -> String {
    if !on {
        return "You turned this off".into();
    }
    match from {
        "said" => match day {
            "today" | "yesterday" => format!("You said this {day}"),
            _ => format!("You said this on {day}"),
        },
        "added" => "You added this".into(),
        "setup" => "From setting up Vouy".into(),
        _ => "Learned from the project".into(),
    }
}

fn project(cx: &mut Cx) -> Option<String> {
    let cwd = cx.parts.get::<Here>().cwd.clone();
    if let Some(name) = cwd.as_deref().and_then(|c| c.trim_end_matches('/').rsplit('/').next()).filter(|n| !n.is_empty()) {
        return Some(name.to_string());
    }
    cx.get::<Places>("files.projects", json!({})).data.and_then(|p| p.projects.first().map(|p| p.name.clone()))
}

impl Memory {
    fn args(&self, project: &Option<String>) -> Value {
        match (self.place.unwrap_or(1), project) {
            (1, Some(p)) => json!({"place": "project", "project": p}),
            (2, Some(p)) => json!({"place": "others", "project": p}),
            (2, None) => json!({"place": "others"}),
            _ => json!({"place": "everywhere"}),
        }
    }

    fn add(&mut self, cx: &mut Cx) {
        let words = self.q.trim().to_string();
        if words.is_empty() {
            let here = self.place.unwrap_or(1) == 1;
            let p = if here { project(cx) } else { None };
            cx.present(
                Field::new("Remember", "", "Staging is at staging.aurora.test", "Remember", move |cx, words| {
                    let (words, p) = (words.to_string(), p.clone());
                    cx.under(|s: &mut Memory, cx| s.save(cx, &words, p));
                }).note("Not keys, tokens or passwords. Vouy won't keep those."),
                How::Sheet,
            );
            return;
        }
        let p = if self.place.unwrap_or(1) == 1 { project(cx) } else { None };
        self.q.clear();
        cx.blur();
        self.save(cx, &words, p);
    }

    fn save(&mut self, cx: &mut Cx, words: &str, project: Option<String>) {
        if project.is_none() {
            self.place = Some(0);
        }
        add(cx, words, project);
    }
}

fn add(cx: &mut Cx, words: &str, project: Option<String>) {
    let mut args = json!({"text": words});
    if let Some(p) = project {
        args["project"] = json!(p);
    }
    cx.post("knows.memory_add", args, |_: &mut Memory, cx, got| match got {
        Ok(_) => cx.toast("Vouy will remember that"),
        Err(why) => cx.sorry(why),
    });
}

fn memo_row(t: &Theme, id: i64, words: &str, sub: &str, on: bool, last: bool, args: &Value) -> Node {
    let a = args.clone();
    let switch = kit::tog(t, on).say("Use this memory").switched(move |_: &mut Memory, cx, on| {
        cx.guess("knows.memory", &a, |v| {
            for x in v["items"].as_array_mut().into_iter().flatten().filter(|x| x["id"].as_i64() == Some(id)) {
                x["on"] = json!(on);
            }
        });
        cx.save("knows.memory_set", json!({"memory": id, "on": on}));
    });
    let (text, a) = (words.to_string(), args.clone());
    item(t, None, words, sub, Some(switch), 24., last).role(Role::Button).say(words.to_string()).does(move |cx| {
        let e = Edit::new(cx, id, &text, a.clone());
        cx.present(e, How::Sheet);
    })
}

impl Screen for Memory {
    fn close(&mut self, cx: &mut Cx) {
        crate::screens::write::hush_search(cx);
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let here = project(cx);
        let names = vec!["Everywhere".to_string(), here.clone().unwrap_or_else(|| "This project".into()), "Others".to_string()];
        let on = self.place.unwrap_or(1);
        let bar = tabs(&t, &names, on, false, |s: &mut Memory, _cx, i| s.place = Some(i)).mx(16.);
        let args = self.args(&here);
        let mut body: Vec<Node> = Vec::new();
        let member = cx.get::<Value>("team.me", json!({})).data.is_some_and(|v| v["role"] == "member");
        let got = if member || (on == 1 && here.is_none()) { None } else { Some(cx.get::<Memos>("knows.memory", args.clone())) };
        match got.as_ref().map(|g| super::state(&t, g, "knows")) {
            None if member => body.push(super::nothing(&t, "Only for admins", "An admin of this server decides what Vouy remembers.")),
            None => body.push(super::nothing(&t, "No project yet", "Memories for a project show up here once the server has one.")),
            Some(Some(n)) => body.push(n),
            Some(None) => {
                let all = got.and_then(|g| g.data).unwrap_or_default();
                if !all.on {
                    let args_on = args.clone();
                    let turn = super::bt(&t, "Turn it on", Look::Main).does(move |cx| {
                        cx.guess("knows.memory", &args_on, |v| v["on"] = json!(true));
                        cx.save("knows.memory_all", json!({"on": true}));
                    });
                    body.push(
                        col()
                            .mx(16.)
                            .mt(8.)
                            .mb(8.)
                            .p(18.)
                            .round(16.)
                            .bg(t.fill)
                            .child(text("Memory is off").font(17., 23.).weight(600))
                            .child(text("Tasks don't read or add memories until you turn it on.").font(15., 21.).color(t.muted).mt(2.).mb(14.))
                            .child(row().child(turn)),
                    );
                }
                let list: Vec<&Memo> = all.items.iter().filter(|m| has(&m.text, &self.q)).collect();
                if list.is_empty() {
                    body.push(if self.q.trim().is_empty() {
                        super::nothing(&t, "Nothing remembered yet", "Tell Vouy something to keep, like where staging is.")
                    } else {
                        super::nothing(&t, "Nothing found", "Press return to remember it.")
                    });
                }
                let n = list.len();
                let others = on == 2;
                let rows: Vec<_> = list
                    .into_iter()
                    .enumerate()
                    .map(|(i, m)| {
                        let day = super::plain_day(cx, m.at);
                        let mut sub = said_words(&m.from, m.on, &day);
                        if let (true, Some(p)) = (others, &m.project) {
                            sub = format!("{p}, {}", sub.to_lowercase());
                        }
                        let (id, a, words, on, last) = (m.id, args.clone(), m.text.clone(), m.on, i + 1 == n);
                        one(m.id, hash((&words, &sub, on, last, t.dark)), move || memo_row(&t, id, &words, &sub, on, last, &a))
                    })
                    .collect();
                body.push(stack(0., rows));
                if all.cut {
                    body.push(kit::note(&t, "Only the newest 500 are shown."));
                }
            }
        }
        let list = kit::list(cx, "", 200., [super::heading("Memory"), div().pad(14., 0., 8., 0.).child(bar), col().key(on).kids(body)]);
        let plus = kit::circ(&t, "plus", "Add a memory").tap(|s: &mut Memory, cx| {
            s.q.clear();
            s.add(cx);
        });
        let hint = if cx.room.w < 360. { "Tell Vouy to remember" } else { "Tell Vouy what to remember" };
        let pill = super::pill(
            cx,
            super::Pill { hint, text: &self.q, search: false, key: "remember" },
            |s: &mut Memory, _cx, w| s.q = w.into(),
            |s: &mut Memory, cx| s.add(cx),
        );
        if member {
            return kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", None)]);
        }
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(plus)), pill])
    }
}

struct Edit {
    id: i64,
    text: String,
    was: String,
    args: Value,
}

impl Edit {
    fn new(cx: &mut crate::app::App, id: i64, text: &str, args: Value) -> Self {
        let mine = kit::kept(cx, &format!("memory:{id}")).unwrap_or_else(|| text.to_string());
        Self { id, text: mine, was: text.to_string(), args }
    }
}

impl Screen for Edit {
    fn close(&mut self, cx: &mut Cx) {
        let key = format!("memory:{}", self.id);
        kit::keep(cx, &key, (self.text != self.was).then_some(self.text.as_str()));
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let field = input(self.text.clone(), "What Vouy should remember")
            .multi(6)
            .px(16.)
            .py(14.)
            .bg(t.fill2)
            .round(14.)
            .font(17., 24.)
            .key("memo")
            .focus_now(true)
            .typed(|s: &mut Edit, _cx, w| s.text = w.into());
        let forget = kit::bt(&t, "Forget", Look::Bad).basis(140.).grow(0.).tap(|s: &mut Edit, cx| {
            let (id, a) = (s.id, s.args.clone());
            cx.present(
                Confirm::new("Forget this?", "Vouy won't use it in any task again.", "Forget", move |cx| {
                    cx.guess("knows.memory", &a, |v| {
                        if let Some(all) = v["items"].as_array_mut() {
                            all.retain(|x| x["id"].as_i64() != Some(id));
                        }
                    });
                    cx.save("knows.memory_delete", json!({"memory": id}));
                    cx.close_over();
                }),
                How::Sheet,
            );
        });
        let save = kit::bt(&t, "Save", Look::Main).tap(|s: &mut Edit, cx| {
            let words = s.text.trim().to_string();
            if words.is_empty() {
                return;
            }
            let (id, a) = (s.id, s.args.clone());
            let w2 = words.clone();
            cx.guess("knows.memory", &a, |v| {
                for x in v["items"].as_array_mut().into_iter().flatten().filter(|x| x["id"].as_i64() == Some(id)) {
                    x["text"] = json!(w2);
                }
            });
            cx.save("knows.memory_edit", json!({"memory": id, "text": words}));
            s.was = s.text.clone();
            cx.back();
        });
        kit::sheet(cx, "Memory", None, [div().px(18.).child(field), row().gap(8.).px(18.).pt(18.).child(forget).child(save)])
    }
}

#[cfg(test)]
mod tests {
    use super::said_words;

    #[test]
    fn where_a_memory_came_from() {
        assert_eq!(said_words("said", true, "Monday"), "You said this on Monday");
        assert_eq!(said_words("said", true, "today"), "You said this today");
        assert_eq!(said_words("added", false, "Monday"), "You turned this off");
        assert_eq!(said_words("learned", true, ""), "Learned from the project");
    }
}
