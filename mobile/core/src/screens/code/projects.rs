use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::look::{self, Name};
use crate::app::{Cx, How, Part, Route, Screen, Wall};
use crate::core::{Connection, TaskRow, TaskState};
use crate::kit::{self, Tab};
use crate::ui::{Mood, Node, col, div, hash, one, row, scroll, stack, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Proj {
    pub name: String,
    pub path: String,
    pub git: bool,
    pub branch: Option<String>,
    pub last: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Projs {
    pub work: String,
    pub projects: Vec<Proj>,
    pub cut: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Info {
    pub name: String,
    pub path: String,
    pub git: bool,
    pub branch: Option<String>,
    pub changed: u32,
    pub adds: u32,
    pub dels: u32,
    pub worktrees: u32,
    pub last: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub servers: HashMap<String, (i64, Vec<String>)>,
    pub covers: HashMap<String, String>,
}

impl Part for Seen {
    const NAME: &'static str = "code-seen";
}

pub fn dropped(app: &mut crate::app::App, server: &str) {
    let last = app.servers().iter().all(|s| s.id == server);
    app.parts.set::<Seen>(|k| {
        k.servers.remove(server);
        if last {
            k.covers.clear();
        }
    });
}

pub fn mood(state: TaskState) -> Mood {
    match state {
        TaskState::Working => Mood::Work,
        TaskState::Waiting => Mood::Need,
        TaskState::Failed => Mood::Fail,
        TaskState::Idle => Mood::Done,
    }
}

pub fn of_project(r: &TaskRow, path: &str, name: &str) -> bool {
    let inside = r.cwd == path || r.cwd.strip_prefix(path.trim_end_matches('/')).is_some_and(|rest| rest.starts_with('/'));
    !r.more.archived && r.more.from.as_deref() != Some("tide") && (inside || (!name.is_empty() && r.project == name && r.cwd.contains("/.vouy/worktrees/")))
}

pub fn summary(cx: &Cx, rows: &[TaskRow]) -> (String, Option<Mood>) {
    if rows.is_empty() {
        return ("No tasks yet".into(), None);
    }
    let count = look::many(rows.len() as u64, "task", "tasks");
    let waiting = rows.iter().filter(|r| r.state == TaskState::Waiting).count();
    if waiting > 0 {
        let verb = if waiting == 1 { "needs" } else { "need" };
        let who = if rows.len() == 1 { "it".to_string() } else { look::word(waiting) };
        return (format!("{count}, {who} {verb} you"), Some(Mood::Need));
    }
    if let Some(f) = rows.iter().find(|r| r.state == TaskState::Failed) {
        let why = f.more.why.clone().unwrap_or_else(|| "Failed".into()).to_lowercase();
        return (format!("{count}, {why}"), Some(Mood::Fail));
    }
    let working = rows.iter().filter(|r| r.state == TaskState::Working).count();
    if working > 0 {
        return (format!("{count}, {} working", look::word(working)), Some(Mood::Work));
    }
    let last = rows.iter().filter_map(|r| r.updated).max().unwrap_or(0);
    let day = kit::day_name(cx, last);
    let day = if kit::days_ago(cx, last) < 2 { day.to_lowercase() } else { day };
    (format!("{count}, done {day}"), None)
}

pub struct Projects;

struct Group {
    server: String,
    name: String,
    off: Option<i64>,
    list: Vec<Proj>,
    busy: bool,
    error: Option<String>,
}

pub fn count(cx: &mut Cx) -> Option<usize> {
    let all = Projects::groups(cx);
    (!all.is_empty() && all.iter().any(|g| !g.busy)).then(|| all.iter().map(|g| g.list.len()).sum())
}

impl Projects {
    fn groups(cx: &mut Cx) -> Vec<Group> {
        let mut out = Vec::new();
        for s in cx.servers() {
            let got = cx.get_at::<Projs>(&s.id, "files.projects", json!({}));
            let online = s.line == Connection::Online || s.demo;
            match &got.data {
                Some(d) => {
                    let names: Vec<String> = d.projects.iter().map(|p| p.path.clone()).collect();
                    let now = cx.now();
                    let keep = cx.parts.get::<Seen>().servers.get(&s.id).map(|k| k.1.clone());
                    if online && keep.as_ref() != Some(&names) {
                        cx.parts.set::<Seen>(|k| _ = k.servers.insert(s.id.clone(), (now, names)));
                    }
                }
                None if !online => {
                    let kept = cx.parts.get::<Seen>().servers.get(&s.id).cloned();
                    if let Some((at, paths)) = kept {
                        let list = paths.iter().map(|p| Proj { name: look::base(p).into(), path: p.clone(), ..Default::default() }).collect();
                        out.push(Group { server: s.id.clone(), name: s.name.clone(), off: Some(at), list, busy: false, error: None });
                        continue;
                    }
                }
                None => {}
            }
            let list = got.data.as_ref().map(|d| d.projects.clone()).unwrap_or_default();
            let off = (!online).then(|| cx.parts.get::<Seen>().servers.get(&s.id).map_or(0, |k| k.0));
            out.push(Group { server: s.id.clone(), name: s.name.clone(), off, list, busy: got.busy && got.data.is_none(), error: got.error.clone() });
        }
        if cx.demo() {
            let since = crate::demo::NOW - 29 * 60;
            let photos = Proj { name: "photos".into(), path: "/home/photos".into(), ..Default::default() };
            out.push(Group { server: String::new(), name: "Home server".into(), off: Some(since), list: vec![photos], busy: false, error: None });
        }
        out
    }

    fn row(cx: &Cx, server: &str, p: &Proj, off: Option<i64>, last: bool, tasks: &[TaskRow]) -> Node {
        let t = &cx.t;
        let (sub, mood) = match off {
            Some(at) if at > 0 => (format!("Offline since {}", kit::when(cx, at)), None),
            Some(_) => ("Offline".into(), None),
            None => {
                let mine: Vec<TaskRow> = tasks.iter().filter(|r| r.server == server && of_project(r, &p.path, &p.name)).cloned().collect();
                summary(cx, &mine)
            }
        };
        let words = col()
            .flex1()
            .child(text(p.name.clone()).font(17., 24.).weight(500).one_line())
            .child(text(sub).font(15., 21.).color(t.muted).one_line());
        let inside = row()
            .min_h(71.)
            .px(24.)
            .child(look::project_icon(off.is_some()))
            .child(div().w(16.).shrink0())
            .child(words)
            .kids(mood.map(|m| row().ml(12.).shrink0().child(look::eyes(t, m))));
        let name = p.name.clone();
        let n = div().key(&p.path).child(inside).when(!last, |n| n.child(kit::hair(t, 70., 24.)));
        match off {
            Some(_) => n.does(move |cx| cx.toast(format!("{name} is on a server that is offline"))),
            None => n.go_at(server, Route::Project(p.path.clone())),
        }
    }
}

impl Screen for Projects {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let groups = Self::groups(cx);
        let tasks = cx.tasks();
        let mut kids = Vec::new();
        for (i, g) in groups.iter().enumerate() {
            kids.push(look::head(&t, &g.name, if i == 0 { 16. } else { 14. }));
            if g.list.is_empty() {
                let words = match (&g.error, g.busy) {
                    (_, true) => "Looking for projects".to_string(),
                    (Some(_), _) if g.off.is_some() => "This server is offline".to_string(),
                    (Some(why), _) => why.clone(),
                    _ => "No projects in the work folder yet".to_string(),
                };
                let again = g.error.is_some() && g.off.is_none();
                let note = div().pad(10., 24., 12., 24.).child(text(words).font(15., 21.).color(t.muted));
                kids.push(note);
                if again {
                    let server = g.server.clone();
                    kids.push(row().px(24.).pb(8.).child(kit::cap(&t, "Try again", false).say("Try again").does(move |cx| cx.forget_at(&server, "files"))));
                }
                continue;
            }
            let n = g.list.len();
            for (j, p) in g.list.iter().enumerate() {
                kids.push(Self::row(cx, &g.server, p, g.off, j + 1 == n, &tasks));
            }
        }
        if groups.is_empty() {
            kids.push(kit::empty(&t, Mood::Idle, "No server yet", "Connect a computer to see its projects."));
        }
        let list = kit::list(cx, "Projects", 200., [col().kids(kids)]);
        let tools = kit::clus(
            &t,
            [
                kit::part("folder-plus", "New project").does(|cx| {
                    Name::ask(cx, "New project", "Folder name", "", "Make it", |cx, name| {
                        cx.under::<Projects>(|_, cx| {
                            cx.post::<Projects>("new_folder", json!({"name": name}), |_, cx, got| match got {
                                Ok(_) => {
                                    cx.toast("Project made");
                                    cx.forget("files");
                                }
                                Err(why) => cx.sorry(why),
                            });
                        });
                    });
                }),
                kit::part("search", "Search").go(Route::Search),
            ],
        );
        let pill = look::pill(&t, "Start a task", |cx| cx.open(Route::Write));
        kit::page(cx, list, [kit::top(cx, kit::side(&t), "", "", Some(tools)), look::dock(cx, Tab::More, pill)])
    }
}

pub struct Project {
    pub path: String,
}

const COVERS: [(&str, &str); 7] =
    [("peaks", "Peaks"), ("arches", "Arches"), ("street", "Street"), ("window", "Window"), ("eclipse", "Eclipse"), ("planet", "Planet"), ("plain", "None")];

impl Project {
    fn cover(cx: &mut Cx, path: &str) -> String {
        cx.parts.get::<Seen>().covers.get(path).cloned().unwrap_or_else(|| "peaks".into())
    }

    fn rows(cx: &Cx, rows: Vec<TaskRow>) -> Node {
        let t = cx.t;
        let n = rows.len();
        let now = cx.now();
        let lines = rows.into_iter().enumerate().map(|(i, r)| {
            let clock = if r.state == TaskState::Working { now } else { 0 };
            let rev = hash((format!("{r:?}"), i == 0, i + 1 == n, clock, format!("{t:?}")));
            one(r.id.clone(), rev, move || {
                let r = r.clone();
                let sub = match r.state {
                    TaskState::Waiting if r.more.question => "Has a question for you".to_string(),
                    TaskState::Waiting => r.detail.as_ref().map_or_else(
                        || "Needs you".into(),
                        |d| format!("Wants to run {}", d.split(' ').take(2).collect::<Vec<_>>().join(" ")),
                    ),
                    TaskState::Working => r.more.doing.clone().unwrap_or_else(|| "Working".into()),
                    TaskState::Failed => r.more.why.clone().unwrap_or_else(|| "Failed".into()),
                    TaskState::Idle => r.more.files.filter(|f| *f > 0).map_or_else(|| "Done".into(), |f| look::many(f.into(), "file", "files")),
                };
                let right = match r.state {
                    TaskState::Waiting => Some(kit::cap(&t, if r.more.question { "Answer" } else { "Review" }, i == 0)),
                    TaskState::Working => r.more.started.map(|s| kit::tm(&t, kit::clock(clock - s))),
                    TaskState::Failed => Some(kit::tag(&t, "Failed", Some(t.bad))),
                    TaskState::Idle => r.more.added.map(|a| kit::pm(&t, a, r.more.removed.unwrap_or(0))),
                };
                kit::task_row(&t, mood(r.state), &r.title, &sub, right, i + 1 == n).key(&r.id).go(Route::Task(r.id))
            })
        });
        stack(0., lines)
    }
}

impl Screen for Project {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let info = cx.get::<Info>("files.project", json!({"path": self.path}));
        let name = info.data.as_ref().map_or_else(|| look::base(&self.path).to_string(), |i| i.name.clone());
        let here = cx.here();
        let server = cx.servers().into_iter().find(|s| s.id == here).map(|s| s.name).unwrap_or_default();
        let sub = match info.data.as_ref().and_then(|i| i.branch.clone()) {
            Some(b) => format!("{server}, {b} branch"),
            None if info.data.as_ref().is_some_and(|i| !i.git) => format!("{server}, not in git"),
            None => server,
        };
        let mut rows: Vec<TaskRow> = cx.tasks().into_iter().filter(|r| r.server == here && of_project(r, &self.path, &name)).collect();
        rows.sort_by_key(|r| (r.state != TaskState::Waiting, r.state != TaskState::Working, std::cmp::Reverse(r.updated)));
        if rows.iter().any(|r| r.state == TaskState::Working) {
            cx.again(1000);
        }
        let path = self.path.clone();
        let side = if cx.room.w < 360. { 16. } else { 24. };
        let buttons = row().gap(8.).pad(0., side, 12., side).kids([
            look::button(&t, "Files", false).go(Route::Files(path.clone(), String::new())),
            look::button(&t, "Memory", false).go(Route::Memory),
            look::button(&t, "Worktrees", false).go(Route::Worktrees(path.clone())),
        ]);
        let mut body = vec![
            col().px(24.).pb(24.).child(kit::title(name.clone())).child(text(sub).font(16., 23.).color(t.muted).mt(5.).one_line()),
            buttons,
        ];
        if rows.is_empty() {
            let failed = info.error.is_some() && info.data.is_none();
            let words = if failed { info.error.clone().unwrap_or_default() } else { "No tasks here yet".into() };
            body.push(div().pad(14., 24., 0., 24.).child(text(words).font(15., 21.).color(t.muted)));
            if failed {
                body.push(row().px(24.).pt(16.).child(kit::cap(&t, "Try again", false).say("Try again").does(|cx| cx.forget("files"))));
            }
        } else {
            body.push(Self::rows(cx, rows));
        }
        let list = scroll().inset(0.).key("list").child(kit::column(col().pt(200.).pb(220.).kids(body)));
        let cover = Self::cover(cx, &self.path);
        let wall = Wall { name: cover, dim: if t.dark { 0.45 } else { 0.3 }, ..Default::default() };
        let back = div().inset(0.).kids(kit::wall(cx, &wall)).child(div().inset(0.).gradient(180., &[(0., t.bg.alpha(0.)), (80. / cx.room.h, t.bg.alpha(0.)), (244. / cx.room.h, t.bg)]));
        let p = path.clone();
        let tools = kit::clus(
            &t,
            [
                kit::part("image", "Change picture").tap(|s: &mut Self, cx| cx.present(Cover { path: s.path.clone() }, How::Sheet)),
                kit::part("more", "More").tap(|s: &mut Self, cx| cx.present(More { path: s.path.clone() }, How::Sheet)),
            ],
        );
        let pill = look::pill(&t, &format!("Start a task in {name}"), move |cx| look::start(cx, &p, "", vec![]));
        div()
            .bg(t.bg)
            .child(back)
            .child(list)
            .child(kit::top(cx, kit::back(&t), "", "", Some(tools)))
            .child(look::dock(cx, Tab::More, pill))
    }
}

struct Cover {
    path: String,
}

impl Screen for Cover {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let now = Project::cover(cx, &self.path);
        let rows = COVERS.iter().map(|(id, label)| {
            let id = id.to_string();
            let picked = now == id;
            kit::line(*label, "")
                .right(if picked { crate::ui::icon("check", 20.).color(t.info) } else { div() })
                .node(&t)
                .tap(move |s: &mut Self, cx| {
                    let (path, id) = (s.path.clone(), id.clone());
                    cx.parts.set::<Seen>(|k| _ = k.covers.insert(path, id));
                    cx.dirty();
                    cx.back();
                })
        });
        kit::sheet(cx, "Picture", None, rows.collect::<Vec<_>>())
    }
}

struct More {
    path: String,
}

impl Screen for More {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let path = self.path.clone();
        let one = |icon: &str, words: &str, to: Route| kit::menu_row(&t, icon, words, false).does(move |cx| cx.swap(to.clone()));
        let copy = path.clone();
        kit::sheet(
            cx,
            "",
            None,
            [
                one("diff", "Changes", Route::Changes(path.clone())),
                one("browser-window", "Preview", Route::Browser(Some(path.clone()))),
                kit::menu_row(&t, "phone", "Simulator", false).does({
                    let from = path.clone();
                    move |cx| {
                        let from = from.clone();
                        cx.parts.set::<super::sim::Picked>(|p| p.from = Some(from));
                        cx.swap(Route::Sim);
                    }
                }),
                kit::menu_row(&t, "copy", "Copy path", false).does(move |cx| {
                    cx.back();
                    cx.copy(copy.clone());
                }),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::RowMore;

    fn task(cwd: &str, state: TaskState) -> TaskRow {
        TaskRow {
            id: "a".into(),
            server: "s".into(),
            title: "t".into(),
            cwd: cwd.into(),
            project: look::base(cwd).into(),
            state,
            detail: None,
            updated: Some(0),
            more: RowMore::default(),
        }
    }

    #[test]
    fn tasks_belong_to_their_folder() {
        assert!(of_project(&task("/work/aurora", TaskState::Idle), "/work/aurora", "aurora"));
        assert!(of_project(&task("/work/aurora/web", TaskState::Idle), "/work/aurora", "aurora"));
        assert!(!of_project(&task("/work/aurora-old", TaskState::Idle), "/work/aurora", "aurora"));
        let mut tide = task("/work/aurora", TaskState::Working);
        tide.more.from = Some("tide".into());
        assert!(!of_project(&tide, "/work/aurora", "aurora"));
    }
}
