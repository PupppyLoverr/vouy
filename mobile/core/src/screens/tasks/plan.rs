use serde::Deserialize;
use serde_json::json;

use super::server_of;
use crate::app::{Cx, Route, Screen, Theme};
use crate::kit;
use crate::ui::{Mood, Node, Role, center, col, div, icon, row, text};

#[derive(Deserialize, Default)]
#[serde(default)]
struct Step {
    text: String,
    status: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Helper {
    id: String,
    name: String,
    doing: String,
    state: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Program {
    pid: i64,
    command: String,
    since: i64,
    url: Option<String>,
    ports: Vec<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Got {
    steps: Vec<Step>,
    helpers: Vec<Helper>,
    programs: Vec<Program>,
}

pub struct Plan {
    id: String,
    stopping: Vec<String>,
}

impl Plan {
    pub fn new(id: &str) -> Self {
        Self { id: id.into(), stopping: Vec::new() }
    }

    fn show_helpers(&mut self, cx: &mut Cx) {
        let row = cx.task(&self.id).and_then(|t| super::chat::helper_steps(&t.view(0)));
        cx.back();
        if let Some(row) = row {
            cx.open(Route::Steps(self.id.clone(), row));
        }
    }

    fn stop(&mut self, cx: &mut Cx, what: &str, args: serde_json::Value, mark: String) {
        self.stopping.push(mark.clone());
        cx.post_at(server_of(&self.id), what, args, move |s: &mut Plan, cx, got| {
            s.stopping.retain(|m| *m != mark);
            if let Err(why) = got {
                cx.sorry(why);
            }
        });
    }
}

fn step(t: &Theme, s: &Step) -> Node {
    let (face, ink) = match s.status.as_str() {
        "done" => (icon("check-circle", 21.).color(t.good), t.muted),
        "doing" => (center().size(21.).child(crate::ui::spinner(19., t.info, 2.)), t.text),
        _ => (icon("circle", 21.).color(t.faint), t.text),
    };
    row().gap(16.).min_h(44.).px(18.).text_size(17.).color(ink).child(center().w(23.).shrink0().child(face)).child(text(s.text.clone()).font(17., 24.).flex1())
}

fn stop_pill(t: &Theme, label: &str, busy: bool) -> Node {
    center()
        .h(36.)
        .px(16.)
        .round(18.)
        .bg(t.fill2)
        .say(label.to_string())
        .role(Role::Button)
        .when(busy, |n| n.opacity(0.5))
        .child(text("Stop").text_size(15.).weight(500).color(t.text))
}

fn line(t: &Theme, name: &str, title: &str, sub: &str, right: Node) -> Node {
    row()
        .min_h(64.)
        .px(18.)
        .child(icon(name, 23.).color(t.text))
        .child(div().w(16.).shrink0())
        .child(col().flex1().child(text(title.to_string()).font(17., 24.).one_line()).child(text(sub.to_string()).font(15., 21.).color(t.muted).one_line()))
        .child(row().ml(12.).shrink0().text_size(15.).color(t.muted).child(right))
}

fn head(t: &Theme, words: &str, first: bool) -> Node {
    row().mt(if first { 0. } else { 14. }).px(18.).h(28.).items_end().text_size(16.).color(t.muted).child(text(words.to_string()))
}

impl Screen for Plan {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let run = cx.task(&self.id).and_then(|task| task.run_id());
        let Some(run) = run else {
            return kit::sheet(cx, "Plan", None, [text("Open the task first to see its plan.").font(16., 23.).color(t.muted).px(18.).pb(8.)]);
        };
        let asked = cx.get_at::<Got>(server_of(&self.id), "sessions.plan", json!({"run": run}));
        let mut kids = Vec::new();
        match (&asked.data, &asked.error) {
            (Some(g), _) => {
                if g.steps.is_empty() && g.helpers.is_empty() && g.programs.is_empty() {
                    kids.push(text("No plan yet. Vouy makes one for bigger jobs.").font(16., 23.).color(t.muted).px(18.).pb(8.));
                }
                if !g.steps.is_empty() {
                    kids.push(head(&t, "Steps", true));
                    kids.extend(g.steps.iter().map(|s| step(&t, s)));
                }
                if !g.helpers.is_empty() {
                    kids.push(head(&t, "Helpers", g.steps.is_empty()));
                    for h in &g.helpers {
                        let working = h.state == "working";
                        let busy = self.stopping.contains(&h.id);
                        let (id, run) = (h.id.clone(), run.clone());
                        let right = if working {
                            stop_pill(&t, &format!("Stop {}", h.name), busy).tap(move |s: &mut Plan, cx| {
                                if !s.stopping.contains(&id) {
                                    s.stop(cx, "sessions.helper_stop", json!({"run": run, "helper": id}), id.clone());
                                }
                            })
                        } else {
                            kit::face(&t, Mood::Done, 28.)
                        };
                        let n = line(&t, "subagents", &h.name, &h.doing, right).say(format!("{}, {}", h.name, h.doing)).role(Role::Button);
                        kids.push(n.tap(|s: &mut Plan, cx| s.show_helpers(cx)));
                    }
                }
                if !g.programs.is_empty() {
                    kids.push(head(&t, "Runs in the background", g.steps.is_empty() && g.helpers.is_empty()));
                    for p in &g.programs {
                        let at = kit::date(cx, p.since).clock();
                        let place = p.url.clone().or_else(|| p.ports.first().map(|port| format!("localhost:{port}")));
                        let sub = place.map_or_else(|| format!("Since {at}"), |u| format!("Since {at}, {u}"));
                        let mark = p.pid.to_string();
                        let busy = self.stopping.contains(&mark);
                        let (pid, run) = (p.pid, run.clone());
                        let stop = stop_pill(&t, &format!("Stop {}", p.command), busy)
                            .tap(move |s: &mut Plan, cx| s.stop(cx, "sessions.program_stop", json!({"run": run, "pid": pid}), mark.clone()));
                        kids.push(line(&t, "terminal", &p.command, &sub, stop));
                    }
                }
            }
            (None, Some(why)) => kids.push(text(why.clone()).font(16., 23.).color(t.muted).px(18.).pb(8.)),
            (None, None) => kids.push(kit::loading(&t)),
        }
        if asked.data.as_ref().is_some_and(|g| g.helpers.iter().any(|h| h.state == "working")) {
            cx.again(3000);
        }
        kit::sheet(cx, "Plan", None, kids)
    }
}
