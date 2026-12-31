use serde::Deserialize;
use serde_json::json;

use super::sheets::Choose;
use crate::app::{App, Cmd, Cx, How, Route, Screen};
use crate::kit::{self, Tab};
use crate::ui::{Node, row, text};

const DAYS: i64 = 7;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Row {
    session: String,
    title: String,
    project: String,
    messages: usize,
    files: usize,
    at: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Day {
    tasks: Vec<Row>,
    cut: bool,
}

#[derive(Default)]
pub struct Today {
    back: i64,
}

fn span(cx: &App, back: i64) -> (i64, i64) {
    let day = kit::date(cx, cx.now()).day - back;
    (kit::day_start(cx, day), kit::day_start(cx, day + 1))
}

fn many(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn counts(r: &Row) -> String {
    let files = if r.files > 0 { format!(", {}", many(r.files, "file")) } else { String::new() };
    format!("{}{files}", many(r.messages, "message"))
}

impl Day {
    fn total(&self) -> String {
        let sum = |f: fn(&Row) -> usize| self.tasks.iter().map(f).sum::<usize>();
        format!("{}, {}, {} changed", many(self.tasks.len(), "task"), many(sum(|r| r.messages), "message"), many(sum(|r| r.files), "file"))
    }

    fn markdown(&self, name: &str) -> String {
        let mut out = format!("## {name}\n\n{}\n", self.total());
        let mut projects: Vec<&str> = Vec::new();
        for r in &self.tasks {
            if !projects.contains(&r.project.as_str()) {
                projects.push(&r.project);
            }
        }
        for p in projects {
            out.push_str(&format!("\n### {p}\n\n"));
            for r in self.tasks.iter().filter(|r| r.project == p) {
                out.push_str(&format!("- {} ({})\n", r.title, counts(r)));
            }
        }
        out
    }
}

impl Screen for Today {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let (from, to) = span(cx, self.back);
        let name = kit::day_name(cx, from + 43_200);
        let got = cx.get::<Day>("sessions.today", json!({"from": from, "to": to}));
        let here = cx.here();
        let mut kids = vec![kit::title(&name).px(24.).pb(if got.data.is_some() { 2. } else { 18. })];
        let data = got.data.clone();
        match super::state(&t, &got, "sessions") {
            Some(n) => kids.push(n),
            None => {
                let day = data.clone().unwrap_or_default();
                if day.tasks.is_empty() {
                    kids.push(super::nothing(&t, "Nothing on this day", "Tasks you work on show up here."));
                } else {
                    kids.push(text(day.total()).font(15., 21.).color(t.muted).px(24.).pb(12.));
                    let n = day.tasks.len();
                    for (i, r) in day.tasks.iter().enumerate() {
                        let to = format!("{here}/{}", r.session);
                        let sub = if r.project.is_empty() { counts(r) } else { format!("{}, {}", r.project, counts(r)) };
                        kids.push(super::item(&t, None, &r.title, &sub, None, 24., i + 1 == n).key(&r.session).go(Route::Task(to)));
                    }
                }
                if day.cut {
                    kids.push(kit::note(&t, "Only the last 200 tasks of this day are shown."));
                }
            }
        }
        let list = kit::list(cx, "", 200., kids);
        let words = data.filter(|d| !d.tasks.is_empty()).map(|d| d.markdown(&name));
        let share = kit::circ(&t, "share", "Share").tap(move |_: &mut Today, cx| match words.clone() {
            Some(words) => cx.cmd(Cmd::Share { text: Some(words), url: None, path: None }),
            None => cx.toast("Nothing to share yet"),
        });
        let day = kit::circ(&t, "calendar", "Another day").tap(|s: &mut Today, cx| {
            let items = (0..DAYS).map(|n| (n.to_string(), kit::day_name(cx, span(cx, n).0 + 43_200), String::new())).collect();
            let then = |cx: &mut Cx, id: &str| {
                let back = id.parse().unwrap_or(0);
                cx.under::<Today>(move |s, _| s.back = back);
            };
            cx.present(Choose::new("Day", items, &s.back.to_string(), then), How::Sheet);
        });
        let right = row().gap(10.).child(day).child(share);
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(right)), kit::dock(cx, Tab::More, "Tell Vouy")])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_reads_in_plain_words() {
        let done = |title: &str, project: &str, messages, files| Row { title: title.into(), project: project.into(), messages, files, ..Default::default() };
        let day = Day { tasks: vec![done("Fix login", "app", 2, 3), done("Write docs", "site", 1, 0), done("Tests", "app", 1, 1)], ..Default::default() };
        assert_eq!(day.total(), "3 tasks, 4 messages, 4 files changed");
        assert_eq!(day.markdown("Today"), "## Today\n\n3 tasks, 4 messages, 4 files changed\n\n### app\n\n- Fix login (2 messages, 3 files)\n- Tests (1 message, 1 file)\n\n### site\n\n- Write docs (1 message)\n");
    }
}
