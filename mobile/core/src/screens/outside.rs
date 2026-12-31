use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{crew, home, knows, settings};
use crate::app::{App, Cmd, Route};
use crate::core::{TaskRow, TaskState};
use crate::ui::hash;

const APART: Duration = Duration::from_secs(1);
const LONGEST: i64 = 7 * 3600;

#[derive(Default)]
pub struct Outside {
    on: bool,
    front: bool,
    later: bool,
    looked: Option<Instant>,
    board: u64,
    badge: Option<u32>,
    live: u64,
    task: Option<String>,
    states: HashMap<String, TaskState>,
    seen: Option<String>,
}

pub fn start(app: &mut App) {
    app.outside.on = true;
    app.outside.front = true;
    app.soon(300, |app| look(app, true));
}

pub fn front(app: &mut App, on: bool) {
    app.outside.front = on;
    look(app, true);
}

pub fn woke(app: &mut App) {
    look(app, false);
}

fn look(app: &mut App, now: bool) {
    if !app.outside.on {
        return;
    }
    if !now && app.outside.looked.is_some_and(|at| at.elapsed() < APART) {
        if !std::mem::replace(&mut app.outside.later, true) {
            app.soon(APART.as_millis() as u64, |app| {
                app.outside.later = false;
                look(app, true);
            });
        }
        return;
    }
    app.outside.looked = Some(Instant::now());
    let mut rows: Vec<TaskRow> = app.rows().iter().filter(|r| !r.more.archived).cloned().collect();
    home::open_first(&mut rows);
    let alerts = if app.demo() || app.servers().is_empty() { None } else { settings::alerts_now(app) };
    let alerts = alerts.unwrap_or_default();
    let hide = alerts.hide || settings::locks(app);
    board(app, &rows, hide);
    badge(app, &rows);
    live(app, &rows, &alerts, hide);
    notices(app, &rows, &alerts, hide);
}

fn link(id: &str) -> String {
    format!("vouy://task/{id}")
}

fn mood(state: TaskState) -> &'static str {
    match state {
        TaskState::Waiting => "need",
        TaskState::Working => "work",
        TaskState::Failed => "fail",
        TaskState::Idle => "done",
    }
}

fn right(r: &TaskRow) -> String {
    match (r.state, r.more.files) {
        (TaskState::Waiting, _) if r.more.question => "Answer".into(),
        (TaskState::Waiting, _) => "Review".into(),
        (TaskState::Failed, _) => "Failed".into(),
        (TaskState::Working, _) => String::new(),
        (TaskState::Idle, Some(1)) => "1 file".into(),
        (TaskState::Idle, Some(n)) if n > 1 => format!("{n} files"),
        (TaskState::Idle, _) => "Done".into(),
    }
}

fn row(r: &TaskRow, hide: bool) -> Value {
    let since = if r.state == TaskState::Working { r.more.started.unwrap_or(0) } else { 0 };
    let title = if hide { "A task" } else { r.title.as_str() };
    json!({"id": r.id, "title": title, "mood": mood(r.state), "right": right(r), "link": link(&r.id), "since": since})
}

fn board(app: &mut App, rows: &[TaskRow], hide: bool) {
    let need: Vec<Value> = rows.iter().filter(|r| r.state == TaskState::Waiting).take(20).map(|r| row(r, hide)).collect();
    let first: Vec<Value> = rows.iter().take(3).map(|r| row(r, hide)).collect();
    let busy = rows.iter().filter(|r| r.state == TaskState::Working).count();
    let mate = if hide { Value::Null } else { crew::busiest(app) };
    let json = json!({"need": need, "rows": first, "busy": busy, "mate": mate, "at": 0}).to_string();
    let h = hash(&json);
    if app.outside.board != h {
        app.outside.board = h;
        app.cmd(Cmd::Widgets { json });
    }
}

fn badge(app: &mut App, rows: &[TaskRow]) {
    let n = if app.demo() { 0 } else { rows.iter().filter(|r| r.state == TaskState::Waiting).count() as u32 };
    if app.outside.badge != Some(n) {
        app.outside.badge = Some(n);
        app.cmd(Cmd::Badge { n });
    }
}

fn line(r: &TaskRow, step: usize, steps: usize, hide: bool) -> String {
    let words = match r.state {
        TaskState::Waiting if hide => "Needs your answer".into(),
        TaskState::Waiting => home::wants(r),
        TaskState::Working => r.more.doing.clone().filter(|_| !hide).unwrap_or_else(|| "Working".into()),
        TaskState::Failed => "Stopped. Something went wrong".into(),
        TaskState::Idle if hide => "Done".into(),
        TaskState::Idle => match r.more.files {
            Some(1) => "Done, 1 file changed".into(),
            Some(n) if n > 1 => format!("Done, {n} files changed"),
            _ => "Done".into(),
        },
    };
    if r.state == TaskState::Working && steps > 1 { format!("{words}, {} of {steps}", (step + 1).min(steps)) } else { words }
}

fn card(r: &TaskRow, step: usize, steps: usize, part: f32, started: i64, hide: bool) -> Value {
    let steps = if hide { 0 } else { steps };
    let title = if hide { "Vouy" } else { r.title.as_str() };
    json!({"task": r.id, "link": link(&r.id), "title": title, "line": line(r, step, steps, hide), "mood": mood(r.state),
        "steps": steps, "step": if hide { 0 } else { step }, "part": part, "started": started, "ended": 0})
}

fn live(app: &mut App, rows: &[TaskRow], alerts: &settings::Choices, hide: bool) {
    let now = app.now();
    let going = |r: &&TaskRow| matches!(r.state, TaskState::Working | TaskState::Waiting);
    let was = app.outside.task.clone();
    let same = was.as_ref().and_then(|id| rows.iter().find(|r| r.id == *id));
    let fresh = |r: &&TaskRow| r.state == TaskState::Working && r.more.from.is_none() && r.more.started.is_some_and(|at| now - at < LONGEST);
    let pick = same.or_else(|| rows.iter().filter(fresh).max_by_key(|r| r.more.started));
    let Some(r) = pick.filter(|_| alerts.progress) else {
        app.outside.task = None;
        if std::mem::take(&mut app.outside.live) != 0 {
            app.cmd(Cmd::Live { json: None });
        }
        return;
    };
    let plan = app.core.loaded(&r.id).map(|t| t.view(u64::MAX).plan).unwrap_or_default();
    let steps = if plan.len() > 8 { 0 } else { plan.len() };
    let step = plan.iter().filter(|p| p.status == "completed").count();
    let part = if plan.iter().any(|p| p.status == "in_progress") { 0.45 } else { 0. };
    let started = r.more.started.unwrap_or(now);
    let over = !going(&r);
    let mut note = card(r, step, steps, part, started, hide);
    note["eyes"] = json!(knows::lock_eyes(app));
    let h = hash(note.to_string());
    if over {
        note["ended"] = json!(now);
        app.outside.task = None;
        app.outside.live = 0;
        app.cmd(Cmd::Live { json: Some(note.to_string()) });
        return;
    }
    app.outside.task = Some(r.id.clone());
    if app.outside.live != h {
        app.outside.live = h;
        app.cmd(Cmd::Live { json: Some(note.to_string()) });
    }
}

fn notices(app: &mut App, rows: &[TaskRow], alerts: &settings::Choices, hide: bool) {
    let states: HashMap<String, TaskState> = rows.iter().map(|r| (r.id.clone(), r.state)).collect();
    let was = std::mem::replace(&mut app.outside.states, states);
    let top = match app.top_route() {
        Some(Route::Task(id)) if app.outside.front => Some(id),
        _ => None,
    };
    if top != app.outside.seen {
        if let Some(id) = top.clone() {
            app.cmd(Cmd::Unnotify { id });
        }
        app.outside.seen = top;
    }
    for r in rows {
        let Some(before) = was.get(&r.id).filter(|s| **s != r.state) else { continue };
        if *before == TaskState::Waiting {
            app.cmd(Cmd::Unnotify { id: r.id.clone() });
        }
        if app.outside.front || alerts.pushed {
            continue;
        }
        let (on, loud, title) = match r.state {
            TaskState::Waiting => (alerts.ask, true, format!("{} needs you", r.title)),
            TaskState::Failed => (alerts.failed, false, format!("{} stopped", r.title)),
            TaskState::Idle => (alerts.done, false, format!("{} is done", r.title)),
            TaskState::Working => continue,
        };
        if !on || (alerts.quiet && !loud) {
            continue;
        }
        let (title, body) = if hide { ("Vouy".to_string(), if loud { "Vouy needs you" } else { "A task finished" }.to_string()) } else { (title, line(r, 0, 0, false)) };
        app.cmd(Cmd::Notify { id: r.id.clone(), title, body, thread: r.id.clone(), actions: false });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::RowMore;

    fn task(state: TaskState, more: RowMore) -> TaskRow {
        TaskRow { id: "office/s1".into(), server: "office".into(), title: "Save button".into(), cwd: "/w/aurora".into(), project: "aurora".into(), state, detail: Some("git push origin main".into()), updated: None, more }
    }

    #[test]
    fn the_lock_screen_says_what_happens() {
        let more = RowMore { doing: Some("Editing card.rs".into()), started: Some(100), ..Default::default() };
        let r = task(TaskState::Working, more.clone());
        assert_eq!(line(&r, 1, 3, false), "Editing card.rs, 2 of 3");
        assert_eq!(line(&r, 1, 0, true), "Working");
        assert_eq!(line(&task(TaskState::Waiting, more.clone()), 0, 0, false), "Wants to run git push");
        assert_eq!(line(&task(TaskState::Idle, RowMore { files: Some(3), ..more }), 0, 0, false), "Done, 3 files changed");
    }

    #[test]
    fn hidden_details_stay_off_the_lock_screen() {
        let more = RowMore { doing: Some("Editing card.rs".into()), started: Some(100), files: Some(2), question: true, ..Default::default() };
        for state in [TaskState::Working, TaskState::Waiting, TaskState::Idle, TaskState::Failed] {
            let r = task(state, more.clone());
            let shown = format!("{} {}", card(&r, 1, 3, 0.45, 100, true), row(&r, true));
            for secret in ["Save button", "aurora", "card.rs", "git push", "of 3"] {
                assert!(!shown.contains(secret), "{secret} in {shown}");
            }
            assert!(card(&r, 1, 3, 0.45, 100, false).to_string().contains("Save button"));
        }
    }

    #[test]
    fn widget_rows_are_complete() {
        let v = row(&task(TaskState::Working, RowMore { started: Some(100), ..Default::default() }), false);
        for key in ["id", "title", "mood", "right", "link", "since"] {
            assert!(!v[key].is_null(), "{key}");
        }
        assert_eq!((v["mood"].as_str(), v["since"].as_i64(), v["link"].as_str()), (Some("work"), Some(100), Some("vouy://task/office/s1")));
        assert_eq!(right(&task(TaskState::Waiting, RowMore { question: true, ..Default::default() })), "Answer");
        assert_eq!(right(&task(TaskState::Idle, RowMore { files: Some(1), ..Default::default() })), "1 file");
    }
}
