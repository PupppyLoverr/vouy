use serde::Deserialize;
use serde_json::json;

use crate::app::{Cx, How, Route, Screen, Theme};
use crate::core::{Connection, ServerView, TaskRow, TaskState};
use crate::kit;
use crate::ui::{Mood, Node, Role, center, col, div, eyes, hex, icon, row, scroll, text, white};

use super::main::open_task;
use super::{Seen, words};

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Project {
    pub name: String,
    pub path: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Projects {
    pub projects: Vec<Project>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Mate {
    pub id: String,
    pub look: String,
    pub state: String,
    pub first: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Crew {
    pub mates: Vec<Mate>,
}

pub struct Group {
    pub name: String,
    pub rows: Vec<TaskRow>,
}

fn open(r: &TaskRow) -> bool {
    matches!(r.state, TaskState::Waiting | TaskState::Working)
}

pub fn groups(order: &[String], rows: Vec<TaskRow>) -> Vec<Group> {
    let mut rows: Vec<TaskRow> = rows.into_iter().filter(|r| r.more.from.as_deref() != Some("tide")).collect();
    rows.sort_by_key(|r| {
        let rank = match r.state {
            TaskState::Waiting => 0,
            TaskState::Working => 1,
            _ => 2,
        };
        (rank, if open(r) { r.more.started.or(r.updated).unwrap_or(0) } else { -r.updated.unwrap_or(0) })
    });
    let mut out: Vec<Group> = order.iter().map(|n| Group { name: n.clone(), rows: vec![] }).collect();
    for r in rows {
        let name = if r.project.is_empty() { crate::view::base(&r.cwd).to_string() } else { r.project.clone() };
        match out.iter_mut().find(|g| g.name == name) {
            Some(g) => g.rows.push(r),
            None => out.push(Group { name, rows: vec![r] }),
        }
    }
    out.retain(|g| !g.rows.is_empty());
    out
}

fn shown(r: &TaskRow, today: i64) -> bool {
    open(r) || r.state == TaskState::Failed && r.updated.is_some_and(|u| u >= today - kit::DAY) || r.updated.is_some_and(|u| u >= today)
}

fn fresh(g: &Group, today: i64) -> bool {
    g.rows.iter().any(|r| shown(r, today))
}

pub fn dot(t: &Theme, line: &Connection) -> crate::ui::Color {
    match line {
        Connection::Online => hex(0x7fe0a0),
        Connection::Connecting => t.wait,
        _ => t.faint,
    }
}

fn right(t: &Theme, r: &TaskRow) -> Option<Node> {
    match r.state {
        TaskState::Waiting => Some(eyes(Mood::Need, 28.).color(kit::mood_color(t, Mood::Need))),
        TaskState::Working => Some(eyes(Mood::Work, 28.).color(kit::mood_color(t, Mood::Work))),
        TaskState::Failed => Some(kit::tag(t, "Failed", Some(t.bad))),
        TaskState::Idle => r.more.added.filter(|a| *a > 0).map(|a| kit::pm(t, a, r.more.removed.unwrap_or(0))),
    }
}

#[derive(Default)]
pub struct Side;

impl Screen for Side {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let here = cx.here();
        let servers = cx.servers();
        let server = servers.iter().find(|s| s.id == here).cloned();
        let seen = cx.parts.get::<Seen>().clone();
        let order: Vec<String> = cx.get::<Projects>("files.projects", json!({})).data.map(|p| p.projects.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
        let mates: Vec<Mate> = cx.get::<Crew>("crew.list", json!({})).data.map(|c| c.mates.clone()).unwrap_or_default();
        let rows: Vec<TaskRow> = cx.tasks().into_iter().filter(|r| r.server == here && !r.more.archived).collect();
        let today = kit::date(cx, cx.now()).day * kit::DAY - cx.zone();

        let name = server.as_ref().map_or_else(|| "Add".into(), |s| words::short(&s.name));
        let dot_c = server.as_ref().map_or(t.faint, |s| dot(&t, &s.line));
        let switch = row()
            .h(40.)
            .px(14.)
            .gap(8.)
            .round(20.)
            .bg(if t.dark { white(0.13) } else { t.fill2 })
            .text_size(15.)
            .weight(500)
            .track(0.)
            .role(Role::Button)
            .say("Switch server")
            .child(div().size(8.).round(4.).bg(dot_c))
            .child(text(name).nowrap())
            .does(|cx| cx.present(Servers, How::Menu));
        let header = row().pad(0., 18., 14., 18.).child(div().flex1().child(kit::mark(48.).color(t.text))).child(switch);

        let mut kids = vec![header];
        if !mates.is_empty() {
            kids.push(text("Talk to").text_size(15.).color(t.muted).pad(2., 18., 6., 18.));
            let size = ((cx.room.w - 72.).clamp(248., 318.) - 36. - 30.) / 6.;
            let size = if cx.pane { 38. } else { size.min(38.).floor() };
            let heads: Vec<Node> = mates
                .iter()
                .take(6)
                .map(|m| {
                    let look = if m.look.is_empty() { m.id.trim_start_matches("crew:").to_string() } else { m.look.clone() };
                    let id = m.id.clone();
                    kit::head(cx, &look, size, m.state == "working").say(look.clone()).role(Role::Button).does(move |cx| cx.open(Route::Chat(id.clone())))
                })
                .collect();
            kids.push(row().between().pad(0., 18., 18., 18.).kids(heads));
        }

        let all = groups(&order, rows);
        if all.is_empty() {
            kids.push(text("No projects yet.").font(16., 23.).color(t.muted).px(18.).py(10.));
        }
        for (i, g) in all.iter().enumerate() {
            let open = fresh(g, today) != seen.shut.contains(&g.name);
            let key = g.name.clone();
            let head = row()
                .h(46.)
                .px(18.)
                .gap(12.)
                .font(17., 23.)
                .weight(600)
                .role(Role::Button)
                .key(format!("p:{}", g.name))
                .child(icon("folder", 21.).color(t.muted))
                .child(text(g.name.clone()).one_line().flex1())
                .child(icon(if open { "chevron-down" } else { "chevron-right" }, 17.).color(t.muted).mr(-4.))
                .does(move |cx| {
                    let key = key.clone();
                    cx.parts.set::<Seen>(|s| {
                        if let Some(at) = s.shut.iter().position(|n| *n == key) {
                            s.shut.remove(at);
                        } else {
                            s.shut.push(key);
                        }
                    });
                    cx.dirty();
                });
            if i > 0 {
                kids.push(div().h(8.));
            }
            kids.push(head);
            if !open {
                continue;
            }
            let recent: Vec<&TaskRow> = g.rows.iter().filter(|r| shown(r, today)).collect();
            let list = if recent.is_empty() { g.rows.iter().take(3).collect() } else { recent };
            for r in list.into_iter().take(6) {
                let on = seen.task.as_deref() == Some(r.id.as_str());
                let line = row()
                    .h(42.)
                    .gap(10.)
                    .text_size(16.)
                    .role(Role::Button)
                    .picked(on)
                    .key(&r.id)
                    .child(text(r.title.clone()).one_line().flex1())
                    .kids(right(&t, r))
                    .does(open_task(&r.id));
                kids.push(if on { line.bg(if t.dark { white(0.11) } else { t.fill2 }).round(12.).mx(8.).pad(0., 10., 0., 43.) } else { line.pad(0., 18., 0., 51.) });
            }
        }

        let search = row()
            .flex1()
            .h(50.)
            .px(16.)
            .gap(10.)
            .round(25.)
            .bg(if t.dark { crate::ui::black(0.3) } else { t.fill2 })
            .text_size(16.)
            .color(t.muted)
            .role(Role::Button)
            .child(icon("search", 20.))
            .child(text("Search").one_line())
            .go(Route::Search);
        let gear = center().size(50.).round(25.).bg(if t.dark { crate::ui::black(0.3) } else { t.fill2 }).color(t.text).say("Settings").role(Role::Button).child(icon("settings", 22.)).go(Route::Settings);
        let foot = row().abs().left(10.).right(10.).bottom(10. + (cx.room.bottom - 31.).max(0.)).gap(8.).child(search).child(gear);
        let body = scroll().abs().left(0.).right(0.).top(0.).bottom(70.).key("side").child(col().pt(16.).pb(16.).kids(kids));
        if cx.pane {
            return div().inset(0.).child(div().abs().left(0.).right(0.).top(8.).bottom(0.).child(body).child(foot));
        }
        let w = (cx.room.w - 72.).clamp(248., 318.);
        let panel = kit::thick(div().abs().left(8.).top(cx.room.top + 1.).bottom(8.).w(w).clip(), &t, 34.).key("panel").flag(crate::ui::act::PANEL).child(body).child(foot);
        div().child(kit::scrim(0.45, 6.)).child(panel)
    }
}

pub struct Servers;

fn server_row(t: &Theme, s: &ServerView, on: bool) -> Node {
    let id = s.id.clone();
    let sub = match &s.line {
        Connection::Online if s.place.is_empty() => "Online".into(),
        Connection::Online => s.place.clone(),
        Connection::Connecting => "Connecting".into(),
        Connection::Offline => "Not answering".into(),
        Connection::Refused { reason } => reason.clone(),
    };
    row()
        .gap(12.)
        .min_h(52.)
        .px(18.)
        .role(Role::Button)
        .picked(on)
        .child(div().size(8.).round(4.).bg(dot(t, &s.line)))
        .child(col().flex1().child(text(s.name.clone()).font(17., 23.).one_line()).child(text(sub).font(14., 19.).color(t.muted).one_line()))
        .kids(on.then(|| icon("check", 18.)))
        .does(move |cx| {
            cx.go_to_server(&id);
            cx.back();
        })
}

impl Screen for Servers {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let here = cx.here();
        let mut kids: Vec<Node> = cx.servers().iter().map(|s| server_row(&t, s, s.id == here)).collect();
        kids.push(kit::menu_line());
        kids.push(kit::menu_row(&t, "plus", "Add a server", false).does(|cx| {
            cx.back();
            cx.open(Route::Scan);
        }));
        kids.push(kit::menu_row(&t, "settings", "Your servers", false).does(|cx| {
            cx.back();
            cx.open(Route::Servers);
        }));
        let w = 260f32.min(cx.room.w - 40.);
        kit::menu(cx, col().left(cx.room.w.min(334.) - w).top(cx.room.top + 58.).w(w).kids(kids))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::RowMore;

    fn row(project: &str, at: i64) -> TaskRow {
        TaskRow {
            id: format!("s/{project}{at}"),
            server: "s".into(),
            title: "t".into(),
            cwd: format!("/work/{project}"),
            project: project.into(),
            state: TaskState::Idle,
            detail: None,
            updated: Some(at),
            more: RowMore::default(),
        }
    }

    #[test]
    fn projects_with_tasks_come_first() {
        let order = vec!["notes".to_string(), "site".into(), "aurora".into()];
        let g = groups(&order, vec![row("site", 5), row("aurora", 9), row("aurora", 3), row("umbrella", 7)]);
        let names: Vec<&str> = g.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["site", "aurora", "umbrella"]);
        assert_eq!(g[1].rows.len(), 2);
        assert_eq!(g[1].rows[0].updated, Some(9));
    }

    #[test]
    fn waiting_comes_before_working() {
        let mut work = row("aurora", 1);
        work.state = TaskState::Working;
        let mut wait = row("aurora", 5);
        wait.state = TaskState::Waiting;
        let g = groups(&[], vec![row("aurora", 9), work, wait]);
        let states: Vec<TaskState> = g[0].rows.iter().map(|r| r.state).collect();
        assert_eq!(states, [TaskState::Waiting, TaskState::Working, TaskState::Idle]);
    }
}
