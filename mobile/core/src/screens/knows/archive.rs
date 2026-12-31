use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::data::Archived;
use super::sheets::Confirm;
use super::{item, label};
use crate::app::{Cx, How, Route, Screen};
use crate::kit;
use crate::ui::{Node, Role, center, col, icon};

#[derive(Default)]
pub struct Archive {
    q: String,
    picking: bool,
    picked: BTreeSet<String>,
}

fn args(q: &str) -> Value {
    let q = q.trim();
    if q.chars().count() >= 2 { json!({"q": q}) } else { json!({}) }
}

pub fn drop_from(v: &mut Value, ids: &[String]) {
    if let Some(months) = v["months"].as_array_mut() {
        for m in months.iter_mut() {
            if let Some(tasks) = m["tasks"].as_array_mut() {
                tasks.retain(|t| !ids.iter().any(|id| t["session"].as_str() == Some(id)));
            }
        }
        months.retain(|m| m["tasks"].as_array().is_some_and(|t| !t.is_empty()));
    }
}

impl Archive {
    fn delete(&mut self, cx: &mut Cx) {
        if !self.picking {
            self.picking = true;
            cx.toast("Pick the tasks to delete");
            return;
        }
        if self.picked.is_empty() {
            cx.toast("Pick the tasks to delete");
            return;
        }
        let ids: Vec<String> = self.picked.iter().cloned().collect();
        let n = ids.len();
        let head = if n == 1 { "Delete this task?".to_string() } else { format!("Delete {n} tasks?") };
        let a = args(&self.q);
        cx.present(
            Confirm::new(&head, "Their chats are deleted on the server. This can't be undone.", "Delete", move |cx| {
                let ids = ids.clone();
                cx.guess("sessions.archived", &a, |v| drop_from(v, &ids));
                cx.save("sessions.delete", json!({"sessions": ids}));
                cx.under(|s: &mut Archive, _cx| {
                    s.picked.clear();
                    s.picking = false;
                });
            }),
            How::Sheet,
        );
    }
}

impl Screen for Archive {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let a = args(&self.q);
        let got = cx.get::<Archived>("sessions.archived", a.clone());
        let server = cx.here();
        let mut kids = vec![super::heading("Archive")];
        match super::state(&t, &got, "sessions") {
            Some(n) => kids.push(n),
            None => {
                let all = got.data.unwrap_or_default();
                if all.months.iter().all(|m| m.tasks.is_empty()) {
                    kids.push(if self.q.trim().is_empty() {
                        super::nothing(&t, "Nothing archived", "Tasks you archive wait here.")
                    } else {
                        super::nothing(&t, "Nothing found", "Try other words.")
                    });
                }
                for (mi, m) in all.months.iter().filter(|m| !m.tasks.is_empty()).enumerate() {
                    kids.push(label(&t, m.label.clone(), if mi == 0 { 6. } else { 20. }));
                    let n = m.tasks.len();
                    for (i, task) in m.tasks.iter().enumerate() {
                        let id = task.session.clone();
                        let sub = format!("{}, {}", task.project, kit::day_name(cx, task.updated));
                        let on = self.picked.contains(&id);
                        let row = if self.picking {
                            let mark = if on { icon("check-circle", 24.).color(t.info) } else { center().size(22.).round(11.).border(1.5, t.faint) };
                            let left = center().size(24.).child(mark);
                            let id = id.clone();
                            item(&t, Some(left), &task.title, &sub, None, 64., i + 1 == n).picked(on).tap(move |s: &mut Archive, _cx| {
                                if !s.picked.remove(&id) {
                                    s.picked.insert(id.clone());
                                }
                            })
                        } else {
                            let (back, a2) = (id.clone(), a.clone());
                            let restore = center().size(44.).mr(-12.).color(t.muted).say("Restore").role(Role::Button).child(icon("archive-restore", 19.)).does(move |cx| {
                                let ids = vec![back.clone()];
                                cx.guess("sessions.archived", &a2, |v| drop_from(v, &ids));
                                cx.save("sessions.archive", json!({"session": back, "on": false}));
                                cx.toast("Back in Tasks");
                            });
                            let to = Route::Task(format!("{server}/{id}"));
                            item(&t, None, &task.title, &sub, Some(restore), 24., i + 1 == n).go(to)
                        };
                        kids.push(row.key(&task.session).role(Role::Button).say(task.title.clone()));
                    }
                }
                if all.cut {
                    kids.push(kit::note(&t, "Only the newest 500 are shown. Search to find older ones."));
                }
            }
        }
        let list = kit::list(cx, "", 200., [col().kids(kids)]);
        let pick = kit::part(if self.picking { "close" } else { "check-circle" }, if self.picking { "Stop picking" } else { "Select" }).tap(|s: &mut Archive, _cx| {
            s.picking = !s.picking;
            s.picked.clear();
        });
        let trash = kit::part("trash", "Delete").tap(|s: &mut Archive, cx| s.delete(cx));
        let tools = kit::clus(&t, [pick, trash]);
        let pill = super::pill(cx, super::Pill { hint: "Search the archive", text: &self.q, search: true, key: "q" }, |s: &mut Archive, _cx, w| s.q = w.into(), |_: &mut Archive, cx| cx.blur());
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(tools)), pill])
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::drop_from;

    #[test]
    fn restoring_drops_the_row_and_empty_months() {
        let mut v = json!({"months": [
            {"label": "This month", "tasks": [{"session": "a"}, {"session": "b"}]},
            {"label": "November", "tasks": [{"session": "c"}]}
        ]});
        drop_from(&mut v, &["c".into(), "a".into()]);
        assert_eq!(v["months"].as_array().map(Vec::len), Some(1));
        assert_eq!(v["months"][0]["tasks"][0]["session"], "b");
    }
}
