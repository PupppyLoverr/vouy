use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::data::Archived;
use super::sheets::Confirm;
use super::{item, label};
use crate::app::{Cx, How, Route, Screen, Theme};
use crate::kit;
use crate::ui::{Node, Role, center, col, div, hash, icon, one, stack};

#[derive(Default)]
pub struct Archive {
    q: String,
    asked: String,
    pending: String,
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
    fn restore(&mut self, cx: &mut Cx) {
        if self.picked.is_empty() {
            return cx.toast("Pick the tasks to restore");
        }
        let ids: Vec<String> = self.picked.iter().cloned().collect();
        let n = ids.len();
        cx.guess("sessions.archived", &args(&self.asked), |v| drop_from(v, &ids));
        cx.save("sessions.archive", json!({"sessions": ids, "on": false}));
        cx.toast(if n == 1 { "Back in Tasks".to_string() } else { format!("{n} tasks back in Tasks") });
        self.picked.clear();
        self.picking = false;
    }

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
        let a = args(&self.asked);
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

fn task_row(t: &Theme, id: &str, title: &str, sub: &str, (picking, on, last): (bool, bool, bool), a: &Value, to: Route) -> Node {
    let id = id.to_string();
    let row = if picking {
        let mark = if on { icon("check-circle", 24.).color(t.info) } else { center().size(22.).round(11.).border(1.5, t.faint) };
        let left = center().size(24.).child(mark);
        let id = id.clone();
        item(t, Some(left), title, sub, None, 64., last).picked(on).tap(move |s: &mut Archive, _cx| {
            if !s.picked.remove(&id) {
                s.picked.insert(id.clone());
            }
        })
    } else {
        let (back, a2) = (id.clone(), a.clone());
        let restore = center().size(44.).mr(-12.).color(t.muted).say("Restore").role(Role::Button).child(icon("archive-restore", 19.)).does(move |cx| {
            let ids = vec![back.clone()];
            cx.guess("sessions.archived", &a2, |v| drop_from(v, &ids));
            cx.post("sessions.archive", json!({"session": back, "on": false}), |_: &mut Archive, cx, got| {
                if let Err(why) = got {
                    cx.sorry(why);
                }
                let core = cx.core.clone();
                cx.app.spawn(async move { core.refresh().await }, |app, ()| app.dirty());
            });
            cx.toast("Back in Tasks");
        });
        item(t, None, title, sub, Some(restore), 24., last).go(to)
    };
    row.role(Role::Button).say(title.to_string())
}

impl Screen for Archive {
    fn close(&mut self, cx: &mut Cx) {
        crate::screens::write::hush_search(cx);
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        if kit::ask_later(&self.q, &self.asked, &mut self.pending) {
            let q = self.q.clone();
            cx.after(200, move |s: &mut Archive, _| {
                if s.q == q {
                    s.asked = q;
                }
            });
        }
        let a = args(&self.asked);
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
                let mut rows = Vec::new();
                for (mi, m) in all.months.iter().filter(|m| !m.tasks.is_empty()).enumerate() {
                    let head = m.label.clone();
                    rows.push(one(("m", &m.month, &m.label), hash((&head, t.dark, mi == 0)), move || div().pt(if mi == 0 { 6. } else { 20. }).child(label(&t, head.clone(), 0.))));
                    let n = m.tasks.len();
                    for (i, task) in m.tasks.iter().enumerate() {
                        let id = task.session.clone();
                        let title = task.title.clone();
                        let sub = format!("{}, {}", task.project, kit::day_name(cx, task.updated));
                        let on = self.picked.contains(&id);
                        let (picking, last, a2) = (self.picking, i + 1 == n, a.clone());
                        let to = Route::Task(format!("{server}/{id}"));
                        let rev = hash((&title, &sub, picking, on, last, t.dark));
                        rows.push(one(&task.session, rev, move || task_row(&t, &id, &title, &sub, (picking, on, last), &a2, to.clone())));
                    }
                }
                kids.push(stack(0., rows));
                if all.cut {
                    kids.push(kit::note(&t, "Only the newest 500 are shown. Search to find older ones."));
                }
            }
        }
        let list = kit::list(cx, "", 200., [col().kids(kids)]);
        let restore = self.picking.then(|| kit::part("archive-restore", "Restore").tap(|s: &mut Archive, cx| s.restore(cx)));
        let pick = kit::part(if self.picking { "close" } else { "check-circle" }, if self.picking { "Stop picking" } else { "Select" }).tap(|s: &mut Archive, _cx| {
            s.picking = !s.picking;
            s.picked.clear();
        });
        let trash = kit::part("trash", "Delete").tap(|s: &mut Archive, cx| s.delete(cx));
        let tools = kit::clus(&t, [pick].into_iter().chain(restore).chain([trash]));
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
