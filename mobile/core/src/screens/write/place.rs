use serde::Deserialize;
use serde_json::json;

use super::new::{KEY, project_of, server_of};
use super::send::REMOTE;
use crate::app::{Attached, Cx, Screen};
use crate::core::Connection;
use crate::kit;
use crate::kit::Look;
use crate::ui::{Mood, Node, col, icon, row, scroll};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub name: String,
    pub path: String,
    pub branch: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Projects {
    pub work: String,
    pub projects: Vec<Folder>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Item {
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub count: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Listing {
    pub path: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Page {
    pub path: String,
    pub title: String,
    pub project: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Pages {
    pub docs: Vec<Page>,
    pub tables: Vec<Page>,
}

fn check(t: &crate::app::Theme) -> Node {
    icon("check", 21.).color(t.info)
}

fn rows_box(cx: &Cx, kids: Vec<Node>) -> Node {
    scroll().max_h((cx.room.h * 0.6).max(240.)).child(col().kids(kids))
}

pub fn oops(cx: &Cx, why: &str, area: &'static str) -> Node {
    let t = cx.t;
    col().pb(24.).child(kit::failed(&t, why)).child(row().px(40.).mt(18.).child(kit::bt(&t, "Try again", Look::Fill).does(move |cx| cx.forget(area))))
}

fn quiet(cx: &Cx, busy: bool, error: Option<String>, empty: &str, area: &'static str) -> Node {
    let t = cx.t;
    match (busy, error) {
        (busy, Some(why)) if !busy || why == crate::app::SLOW_WORDS => oops(cx, &why, area),
        (true, _) => kit::loading(&t),
        _ => kit::empty(&t, Mood::Idle, empty, "").pb(30.),
    }
}

#[derive(Default)]
pub struct Server;

impl Screen for Server {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let d = cx.draft(KEY).clone();
        let now = server_of(cx, &d);
        let rows: Vec<Node> = cx
            .servers()
            .into_iter()
            .map(|s| {
                let sub = match &s.line {
                    Connection::Online => "Connected".to_string(),
                    Connection::Connecting => "Connecting".into(),
                    Connection::Offline => "Offline".into(),
                    Connection::Refused { reason } => reason.clone(),
                };
                let id = s.id.clone();
                let mut l = kit::line(s.name.clone(), sub).left(icon("laptop", 23.)).strong();
                if s.id == now {
                    l = l.right(check(&t));
                }
                l.node(&t).key(&s.id).does(move |cx| {
                    let d = cx.draft(KEY);
                    if d.server.as_deref() != Some(&id) {
                        d.server = Some(id.clone());
                        d.cwd = None;
                    }
                    cx.back();
                })
            })
            .collect();
        let body = if rows.is_empty() { quiet(cx, false, None, "No servers yet", "files") } else { rows_box(cx, rows) };
        kit::sheet(cx, "Server", None, [body])
    }
}

#[derive(Default)]
pub struct Project;

impl Screen for Project {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let d = cx.draft(KEY).clone();
        let server = server_of(cx, &d);
        let now = project_of(cx, &d);
        let got = cx.get_at::<Projects>(&server, "files.projects", json!({}));
        let rows: Vec<Node> = got
            .data
            .iter()
            .flat_map(|p| p.projects.iter())
            .map(|p| {
                let (path, server) = (p.path.clone(), server.clone());
                let mut l = kit::line(p.name.clone(), p.branch.clone().unwrap_or_default()).left(icon("folder", 23.)).strong();
                if now.as_deref() == Some(&p.path) {
                    l = l.right(check(&t));
                }
                l.node(&t).key(&p.path).does(move |cx| {
                    cx.draft(KEY).work_in(&server, &path);
                    cx.back();
                })
            })
            .collect();
        let body = if rows.is_empty() { quiet(cx, got.busy && got.data.is_none(), got.error.clone(), "No projects on this server", "files") } else { rows_box(cx, rows) };
        kit::sheet(cx, "Project", None, [body])
    }
}

pub struct Browse {
    pub key: String,
    pub trail: Vec<String>,
}

impl Browse {
    pub fn new(key: String) -> Self {
        Self { key, trail: Vec::new() }
    }

}

fn home_of(cx: &mut Cx, key: &str) -> String {
    if key == KEY {
        let d = cx.draft(KEY).clone();
        return server_of(cx, &d);
    }
    cx.task(key).and_then(|t| t.id().split_once('/').map(|(s, _)| s.to_string())).unwrap_or_else(|| cx.here())
}

impl Screen for Browse {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let server = home_of(cx, &self.key);
        let Some(path) = self.trail.last().cloned() else {
            let got = cx.get_at::<Projects>(&server, "files.projects", json!({}));
            let rows: Vec<Node> = got
                .data
                .iter()
                .flat_map(|p| p.projects.iter())
                .map(|p| {
                    let path = p.path.clone();
                    kit::line(p.name.clone(), "").left(icon("folder", 23.)).right(kit::chev(&t)).node(&t).key(&p.path).tap(move |s: &mut Browse, _| {
                        s.trail.push(path.clone());
                    })
                })
                .collect();
            let body = if rows.is_empty() { quiet(cx, got.busy && got.data.is_none(), got.error.clone(), "No projects", "files") } else { rows_box(cx, rows) };
            return kit::sheet(cx, "From a project", None, [body]);
        };
        let got = cx.get_at::<Listing>(&server, "files.list", json!({"path": path}));
        let mut rows = vec![kit::line("Back", "").left(icon("arrow-left", 23.)).node(&t).key("up").tap(|s: &mut Browse, _| {
            s.trail.pop();
        })];
        let items = got.data.as_ref().map(|l| l.items.clone()).unwrap_or_default();
        for it in items {
            let full = format!("{}/{}", path.trim_end_matches('/'), it.name);
            if it.kind == "dir" {
                rows.push(
                    kit::line(it.name.clone(), "")
                        .left(icon("folder", 23.))
                        .right(kit::val(&t, it.count.to_string()))
                        .node(&t)
                        .key(&full)
                        .tap(move |s: &mut Browse, _| s.trail.push(full.clone())),
                );
            } else {
                let (name, size, key) = (it.name.clone(), it.size, self.key.clone());
                rows.push(kit::line(it.name.clone(), super::compose::size_words(it.size)).left(icon("file", 23.)).node(&t).key(&full).does(move |cx| {
                    let files = &mut cx.draft(&key).files;
                    if !files.iter().any(|f| f.path.display().to_string() == full) {
                        files.push(Attached { name: name.clone(), mime: REMOTE.into(), path: full.clone().into(), size });
                    }
                    cx.close_over();
                    super::compose::added(cx, &key);
                }));
            }
        }
        if rows.len() == 1 {
            rows.push(quiet(cx, got.busy && got.data.is_none(), got.error.clone(), "This folder is empty", "files"));
        }
        let title = crate::view::base(&path).to_string();
        kit::sheet(cx, &title, None, [rows_box(cx, rows)])
    }
}

pub struct PagePick {
    pub key: String,
}

impl Screen for PagePick {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let server = home_of(cx, &self.key);
        let got = cx.get_at::<Pages>(&server, "sessions.pages", json!({}));
        let rows: Vec<Node> = got
            .data
            .iter()
            .flat_map(|p| p.docs.iter().map(|d| (d, "st-doc")).chain(p.tables.iter().map(|d| (d, "st-sheet"))))
            .map(|(p, face)| {
                let (key, path, name) = (self.key.clone(), p.path.clone(), crate::view::base(&p.path).to_string());
                kit::line(p.title.clone(), p.project.clone()).left(icon(face, 23.)).node(&t).key(&p.path).does(move |cx| {
                    let files = &mut cx.draft(&key).files;
                    if !files.iter().any(|f| f.path.display().to_string() == path) {
                        files.push(Attached { name: name.clone(), mime: REMOTE.into(), path: path.clone().into(), size: 0 });
                    }
                    cx.close_over();
                    super::compose::added(cx, &key);
                })
            })
            .collect();
        let body = if rows.is_empty() { quiet(cx, got.busy && got.data.is_none(), got.error.clone(), "No pages yet", "sessions") } else { rows_box(cx, rows) };
        kit::sheet(cx, "A page", None, [body])
    }
}
