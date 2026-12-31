use serde_json::{Value, json};

use super::data::{Memo, Memos, Places};
use super::sheets::{Confirm, Field};
use super::{has, item, tabs};
use crate::app::{Cx, Here, How, Screen};
use crate::kit::{self, Look};
use crate::ui::{Node, Role, col, div, input, row, text};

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
        "edits" => "Learned from your edits".into(),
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
                Field::new("Remember", "", "Staging is at staging.aurora.test", "Remember", move |cx, words| add(cx, words, p.clone())).note("Not keys, tokens or passwords. Vouy won't keep those."),
                How::Sheet,
            );
            return;
        }
        let p = if self.place.unwrap_or(1) == 1 { project(cx) } else { None };
        self.q.clear();
        cx.blur();
        add(cx, &words, p);
    }
}

fn add(cx: &mut Cx, words: &str, project: Option<String>) {
    let mut args = json!({"text": words});
    if let Some(p) = project {
        args["project"] = json!(p);
    }
    cx.toast("Vouy will remember that");
    cx.save("knows.memory_add", args);
}

impl Screen for Memory {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let here = project(cx);
        let names = vec!["Everywhere".to_string(), here.clone().unwrap_or_else(|| "This project".into()), "Others".to_string()];
        let on = self.place.unwrap_or(1);
        let bar = tabs(&t, &names, on, false, |s: &mut Memory, _cx, i| s.place = Some(i)).mx(16.);
        let args = self.args(&here);
        let got = cx.get::<Memos>("knows.memory", args.clone());
        let mut body: Vec<Node> = Vec::new();
        match super::state(&t, &got, "knows") {
            Some(n) => body.push(n),
            None => {
                let all = got.data.unwrap_or_default();
                if !all.on {
                    let turn = super::bt(&t, "Turn it on", Look::Main).does(|cx| {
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
                for (i, m) in list.into_iter().enumerate() {
                    let day = super::plain_day(cx, m.at);
                    let mut sub = said_words(&m.from, m.on, &day);
                    if let (true, Some(p)) = (others, &m.project) {
                        sub = format!("{p}, {}", sub.to_lowercase());
                    }
                    let (id, a) = (m.id, args.clone());
                    let switch = kit::tog(&t, m.on).say("Use this memory").switched(move |_: &mut Memory, cx, on| {
                        cx.guess("knows.memory", &a, |v| {
                            for x in v["items"].as_array_mut().into_iter().flatten().filter(|x| x["id"].as_i64() == Some(id)) {
                                x["on"] = json!(on);
                            }
                        });
                        cx.save("knows.memory_set", json!({"memory": id, "on": on}));
                    });
                    let words = m.text.clone();
                    let a = args.clone();
                    out_row(&mut body, item(&t, None, &m.text, &sub, Some(switch), 24., i + 1 == n).key(m.id).role(Role::Button).say(m.text.clone()).does(move |cx| {
                        cx.present(Edit { id, text: words.clone(), args: a.clone() }, How::Sheet)
                    }));
                }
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
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(plus)), pill])
    }
}

fn out_row(body: &mut Vec<Node>, n: Node) {
    body.push(n);
}

struct Edit {
    id: i64,
    text: String,
    args: Value,
}

impl Screen for Edit {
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
