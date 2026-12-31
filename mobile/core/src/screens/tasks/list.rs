use std::collections::BTreeSet;

use serde_json::json;

use super::menu::{Delete, session};
use super::server_of;
use crate::app::{Cx, How, Route, Screen};
use crate::core::{ServerView, TaskRow, TaskState};
use crate::kit::{self, Tab};
use crate::app::Theme;
use crate::ui::{Mood, Node, On, Role, Row, act, center, col, hash, icon, one, row, stack, text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Show {
    #[default]
    All,
    Open,
    Done,
    Archived,
}

impl Show {
    const ALL: [Show; 4] = [Show::All, Show::Open, Show::Done, Show::Archived];

    fn name(self) -> &'static str {
        match self {
            Show::All => "All tasks",
            Show::Open => "Working and waiting",
            Show::Done => "Finished",
            Show::Archived => "Archived",
        }
    }

    pub fn keeps(self, r: &TaskRow) -> bool {
        let open = matches!(r.state, TaskState::Waiting | TaskState::Working);
        match self {
            Show::All => !r.more.archived,
            Show::Open => !r.more.archived && open,
            Show::Done => !r.more.archived && !open,
            Show::Archived => r.more.archived,
        }
    }
}

#[derive(Default)]
pub struct Tasks {
    show: Show,
    picked: Option<BTreeSet<String>>,
}

pub fn mood(state: TaskState) -> Mood {
    match state {
        TaskState::Working => Mood::Work,
        TaskState::Waiting => Mood::Need,
        TaskState::Failed => Mood::Fail,
        TaskState::Idle => Mood::Done,
    }
}

fn lower(words: &str) -> String {
    let mut c = words.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().chain(c).collect())
}

pub fn elsewhere(here: &str, servers: &[ServerView]) -> Vec<(String, String)> {
    let clash = |s: &ServerView| servers.iter().any(|o| o.id != s.id && super::short(&o.name) == super::short(&s.name));
    servers.iter().filter(|s| s.id != here).map(|s| (s.id.clone(), if clash(s) { s.name.clone() } else { super::short(&s.name).to_string() })).collect()
}

fn sub(r: &TaskRow, on: Option<&str>) -> String {
    let place = if r.more.from.as_deref() == Some("tide") { "Tide" } else { &r.project };
    let place = on.map_or_else(|| place.to_string(), |on| format!("{place} on {on}"));
    let rest = match r.state {
        TaskState::Waiting if r.more.question => Some("has a question for you".into()),
        TaskState::Waiting => r.detail.as_ref().map(|d| format!("wants to run {}", d.split(' ').take(2).collect::<Vec<_>>().join(" "))),
        TaskState::Working => r.more.doing.as_deref().map(lower),
        TaskState::Failed => None,
        TaskState::Idle => r.more.files.filter(|n| *n > 0).map(|n| format!("{n} file{}", if n == 1 { "" } else { "s" })),
    };
    match rest {
        Some(rest) => format!("{place}, {rest}"),
        None => place,
    }
}

pub fn by_server(ids: &[String]) -> Vec<(String, Vec<String>)> {
    let mut by: Vec<(String, Vec<String>)> = Vec::new();
    for id in ids {
        let server = server_of(id).to_string();
        match by.iter_mut().find(|(s, _)| *s == server) {
            Some((_, all)) => all.push(id.clone()),
            None => by.push((server, vec![id.clone()])),
        }
    }
    by
}

fn set(cx: &mut Cx, ids: Vec<String>, op: &'static str, on: bool, done: &'static str) {
    let groups = by_server(&ids);
    let tally = std::sync::Arc::new(std::sync::Mutex::new((groups.len(), 0usize)));
    for (server, ids) in groups {
        let sessions: Vec<String> = ids.iter().map(|id| session(cx, id)).collect();
        let tally = tally.clone();
        cx.post_at(&server, op, json!({"sessions": sessions, "on": on}), move |_: &mut Tasks, cx, got| {
            let (left, moved) = {
                let mut g = tally.lock().unwrap_or_else(|e| e.into_inner());
                g.0 = g.0.saturating_sub(1);
                if got.is_ok() {
                    g.1 += ids.len();
                }
                *g
            };
            match got {
                Ok(_) if op == "sessions.archive" && on => ids.iter().for_each(|id| super::menu::closed(cx, id)),
                Ok(_) => {}
                Err(why) => cx.sorry(why),
            }
            if left == 0 {
                super::refresh(cx);
                if moved > 0 {
                    cx.toast(if moved == 1 { done.to_string() } else { format!("{done} {moved}") });
                }
            }
        });
    }
}

fn line(t: &Theme, now: i64, r: TaskRow, on: Option<&str>, (main, last): (bool, bool), picked: Option<bool>) -> Node {
    if let Some(yes) = picked {
        let mark = icon(if yes { "check-circle" } else { "circle" }, 24.).color(if yes { t.acc } else { t.faint }).shrink0();
        let id = r.id.clone();
        return kit::task_row(t, mood(r.state), &r.title, &sub(&r, on), Some(mark), last)
            .key(&r.id)
            .role(Role::Button)
            .picked(yes)
            .say(r.title.clone())
            .tap(move |s: &mut Tasks, _| s.flip(&id));
    }
    let right = match r.state {
        TaskState::Waiting => Some(kit::cap(t, if r.more.question { "Answer" } else { "Review" }, main)),
        TaskState::Working => r.more.started.map(|s| kit::tm(t, kit::clock(now - s))),
        TaskState::Failed => Some(kit::tag(t, r.more.why.as_deref().unwrap_or("Failed"), Some(t.bad))),
        TaskState::Idle => r.more.added.map(|a| kit::pm(t, a, r.more.removed.unwrap_or(0))),
    };
    let (pinned, archived) = (r.more.pinned, r.more.archived);
    let (a, b) = (r.id.clone(), r.id.clone());
    let line = kit::task_row(t, mood(r.state), &r.title, &sub(&r, on), right, last).key(&r.id);
    if r.id.contains("/new-") {
        return line.swipe("Delete", "trash", t.bad, move |_: &mut Tasks, cx| cx.present(Delete::new(vec![a.clone()]), How::Sheet)).go(Route::Task(r.id));
    }
    line.swipe(if pinned { "Unpin" } else { "Pin" }, if pinned { "pin-off" } else { "pin" }, t.info, move |_: &mut Tasks, cx| {
            set(cx, vec![a.clone()], "sessions.pin", !pinned, if pinned { "Unpinned" } else { "Pinned" });
        })
        .swipe(if archived { "Restore" } else { "Archive" }, if archived { "archive-restore" } else { "archive" }, t.wait, move |_: &mut Tasks, cx| {
            set(cx, vec![b.clone()], "sessions.archive", !archived, if archived { "Restored" } else { "Archived" });
        })
        .go(Route::Task(r.id))
}

impl Tasks {
    fn row(&self, cx: &Cx, (look, far): (u64, &[(String, String)]), r: TaskRow, main: bool, last: bool) -> Row {
        let t = cx.t;
        let on = far.iter().find(|(id, _)| *id == r.server).map(|(_, name)| name.clone());
        let picked = self.picked.as_ref().map(|p| p.contains(&r.id));
        let now = if r.state == TaskState::Working && picked.is_none() { cx.now() } else { 0 };
        let m = &r.more;
        let more = (m.pinned, m.archived, m.question, m.started, m.files, m.added, m.removed, &m.why, &m.doing, &m.from);
        let rev = hash((&r.id, &r.title, &r.cwd, &r.project, r.state as u8, &r.detail, r.updated, more, &on, (main, last, picked, now, look)));
        one(r.id.clone(), rev, move || line(&t, now, r.clone(), on.as_deref(), (main, last), picked))
    }

    fn head(cx: &Cx, look: u64, words: String) -> Row {
        let t = cx.t;
        one(("head", words.clone()), hash((&words, look)), move || kit::gh(&t, words.clone(), None))
    }

    fn flip(&mut self, id: &str) {
        if let Some(p) = self.picked.as_mut()
            && !p.remove(id)
        {
            p.insert(id.to_string());
        }
    }

    fn chosen(&self) -> Vec<String> {
        self.picked.as_ref().map(|p| p.iter().cloned().collect()).unwrap_or_default()
    }

    fn bar(&self, cx: &Cx) -> Node {
        let t = cx.t;
        let n = self.picked.as_ref().map_or(0, |p| p.len());
        let archived = self.show == Show::Archived;
        let button = |words: &str, bad: bool| {
            center()
                .flex1()
                .h(50.)
                .round(16.)
                .bg(t.fill2)
                .role(Role::Button)
                .say(words)
                .when(n == 0, |b| b.opacity(0.4))
                .child(text(words.to_string()).font(17., 22.).weight(500).color(if bad { t.bad } else { t.text }))
        };
        row()
            .abs()
            .left(0.)
            .right(0.)
            .bottom(0.)
            .gap(10.)
            .px(16.)
            .pt(12.)
            .pb(cx.room.bottom.max(12.) + 8.)
            .bg(t.bg)
            .edge(1., 0., 0., 0., t.line)
            .child(button(if archived { "Restore" } else { "Archive" }, false).tap(move |s: &mut Tasks, cx| {
                let ids = s.chosen();
                if ids.is_empty() {
                    return;
                }
                s.picked = None;
                set(cx, ids, "sessions.archive", !archived, if archived { "Restored" } else { "Archived" });
            }))
            .child(button("Delete", true).tap(|s: &mut Tasks, cx| {
                let ids = s.chosen();
                if ids.is_empty() {
                    return;
                }
                s.picked = None;
                cx.present(Delete::new(ids), How::Sheet);
            }))
    }
}

impl Screen for Tasks {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let show = self.show;
        let tools = kit::clus(&t, [kit::part("search", "Search").go(Route::Search), kit::part("filter", "Show").tap(move |_: &mut Tasks, cx| cx.present(ShowMenu { show }, How::Menu))]);
        if let Some(page) = super::super::home::tasks_state(cx, |r| show.keeps(r), tools.clone()) {
            return page;
        }
        let (mut open, mut rest): (Vec<TaskRow>, Vec<TaskRow>) =
            cx.rows().iter().filter(|r| show.keeps(r)).cloned().partition(|r| !r.more.archived && matches!(r.state, TaskState::Waiting | TaskState::Working));
        open.sort_by_key(|r| (r.state != TaskState::Waiting, r.more.started));
        if open.iter().any(|r| r.state == TaskState::Working) {
            cx.again(1000);
        }
        let mut kids = Vec::new();
        let look = hash(format!("{t:?}"));
        let far = elsewhere(&cx.here(), &cx.servers());
        let n = open.len();
        kids.extend(open.into_iter().enumerate().map(|(i, r)| self.row(cx, (look, &far), r, i == 0, i + 1 == n)));
        let (pinned, mut rest): (Vec<TaskRow>, Vec<TaskRow>) = {
            rest.sort_by_key(|r| std::cmp::Reverse(r.updated));
            rest.into_iter().partition(|r| r.more.pinned)
        };
        if !pinned.is_empty() {
            kids.push(Self::head(cx, look, "Pinned".into()));
            let n = pinned.len();
            kids.extend(pinned.into_iter().enumerate().map(|(i, r)| self.row(cx, (look, &far), r, false, i + 1 == n)));
        }
        let mut day = i64::MIN;
        rest.sort_by_key(|r| std::cmp::Reverse(r.updated));
        let days: Vec<i64> = rest.iter().map(|r| kit::days_ago(cx, r.updated.unwrap_or(0))).collect();
        for (i, r) in rest.into_iter().enumerate() {
            if days[i] != day {
                day = days[i];
                kids.push(Self::head(cx, look, kit::day_name(cx, r.updated.unwrap_or(0))));
            }
            kids.push(self.row(cx, (look, &far), r, false, days.get(i + 1) != Some(&day)));
        }
        let trouble = cx.servers().into_iter().find_map(|s| s.trouble);
        let body = if let (true, Show::All, Some(why)) = (kids.is_empty(), show, trouble) {
            let again = kit::cap(&t, "Try again", false).say("Try again").tap(|_: &mut Tasks, cx| {
                let core = cx.core.clone();
                cx.wait(async move { core.refresh().await }, |_: &mut Tasks, cx, ()| cx.dirty());
            });
            col().child(kit::failed(&t, &format!("Could not read your tasks. {why}"))).child(center().pt(16.).child(again))
        } else if kids.is_empty() {
            let (title, words) = match show {
                Show::Archived => ("Nothing archived", "Swipe a task to archive it."),
                Show::All => ("No tasks yet", "Tell Vouy what to do and it starts a task."),
                _ => ("Nothing here", "No task matches what you chose to show."),
            };
            kit::empty(&t, Mood::Idle, title, words)
        } else {
            stack(0., kids)
        };
        let heading = if show == Show::All { "Tasks" } else { show.name() };
        let list = kit::list(cx, heading, 180., [body]).act(
            On::Pull,
            act(|_: &mut Tasks, cx, _| {
                let core = cx.core.clone();
                cx.wait(async move { core.refresh().await }, |_: &mut Tasks, cx, ()| cx.pulled());
            }),
        );
        if let Some(p) = &self.picked {
            let label = if p.is_empty() { "Select tasks".to_string() } else { format!("{} selected", p.len()) };
            let done = kit::clus(&t, [center().h(44.).px(14.).role(Role::Button).say("Done").child(text("Done").text_size(16.).weight(500)).tap(|s: &mut Tasks, _| s.picked = None)]);
            let top = kit::top(cx, kit::circ(&t, "close", "Cancel").tap(|s: &mut Tasks, _| s.picked = None), &label, "", Some(done));
            return kit::page(cx, list, [top, self.bar(cx)]);
        }
        kit::page(cx, list, [kit::top(cx, kit::side(&t), "", "", Some(tools)), kit::dock(cx, Tab::Tasks, "Start a task")])
    }
}

pub struct ShowMenu {
    show: Show,
}

impl Screen for ShowMenu {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let mut inside = col().right(16.).top(cx.room.top + 51.).w(262.);
        for s in Show::ALL {
            let on = s == self.show;
            inside = inside.child(
                kit::menu_row(&t, if on { "check" } else { "circle" }, s.name(), false).say(s.name()).picked(on).tap(move |_: &mut ShowMenu, cx| {
                    cx.under::<Tasks>(|list, _| list.show = s);
                    cx.close_over();
                }),
            );
        }
        inside = inside.child(kit::menu_line()).child(kit::menu_row(&t, "check-circle", "Select", false).say("Select").tap(|_: &mut ShowMenu, cx| {
            cx.under::<Tasks>(|list, _| list.picked = Some(BTreeSet::new()));
            cx.close_over();
        }));
        kit::menu(cx, inside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(state: TaskState, archived: bool) -> TaskRow {
        let more = crate::core::RowMore { archived, ..Default::default() };
        TaskRow { id: "a".into(), server: "s".into(), title: "A".into(), cwd: "/a".into(), project: "a".into(), state, detail: None, updated: None, more }
    }

    #[test]
    fn show_keeps_the_right_rows() {
        let working = row(TaskState::Working, false);
        let done = row(TaskState::Idle, false);
        let old = row(TaskState::Idle, true);
        assert!(Show::All.keeps(&working) && Show::All.keeps(&done) && !Show::All.keeps(&old));
        assert!(Show::Open.keeps(&working) && !Show::Open.keeps(&done));
        assert!(Show::Done.keeps(&done) && !Show::Done.keeps(&working));
        assert!(Show::Archived.keeps(&old) && !Show::Archived.keeps(&done));
    }

    #[test]
    fn picked_tasks_go_to_their_own_servers() {
        let ids = vec!["a/1".to_string(), "b/2".to_string(), "a/3".to_string()];
        let by = by_server(&ids);
        assert_eq!(by.len(), 2);
        assert_eq!(by[0].1, vec!["a/1".to_string(), "a/3".to_string()]);
        assert_eq!(by[1].0, server_of("b/2"));
    }

    #[test]
    fn a_task_on_another_server_says_where() {
        let view = |id: &str, name: &str| ServerView {
            id: id.into(),
            name: name.into(),
            place: String::new(),
            provider: None,
            line: crate::core::Connection::Online,
            folders: Vec::new(),
            demo: false,
            agreed: true,
            listed: true,
            trouble: None,
        };
        let two = [view("s", "Office Mac mini"), view("h", "Home Linux box")];
        assert_eq!(elsewhere("s", &two), vec![("h".to_string(), "Home".to_string())]);
        assert!(elsewhere("s", &two[..1]).is_empty());
        let same = [view("s", "Office Mac mini"), view("h", "Office Linux box")];
        assert_eq!(elsewhere("s", &same)[0].1, "Office Linux box");
        let mut r = row(TaskState::Idle, false);
        assert_eq!(sub(&r, None), "a");
        r.more.files = Some(2);
        assert_eq!(sub(&r, Some("Home")), "a on Home, 2 files");
    }

    #[test]
    fn picking_flips() {
        let mut s = Tasks { show: Show::All, picked: Some(BTreeSet::new()) };
        s.flip("a");
        s.flip("b");
        s.flip("a");
        assert_eq!(s.chosen(), vec!["b".to_string()]);
    }
}
