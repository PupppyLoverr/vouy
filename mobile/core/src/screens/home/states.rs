use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use crate::app::{Cx, Here, Route, Theme};
use crate::core::{Connection, TaskRow, TaskState};
use crate::kit::{self, Tab};
use crate::ui::{Mood, Node, Role, center, col, div, row, text};

use super::main::{away, chip, open_task};

#[derive(Clone, Debug, PartialEq)]
pub enum Show {
    Empty,
    Early,
    Lost(String),
    Away(i64),
}

static PRETEND: Mutex<Option<Show>> = Mutex::new(None);
static SEEN: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Mutex::default);

pub fn calm() {
    *PRETEND.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn pretend(show: Show) {
    *PRETEND.lock().unwrap_or_else(|e| e.into_inner()) = Some(show);
}

fn show(cx: &mut Cx, rows: &[TaskRow]) -> Option<Show> {
    if let Some(s) = PRETEND.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Some(s);
    }
    let here = cx.here();
    let server = cx.servers().into_iter().find(|s| s.id == here)?;
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if server.line == Connection::Online {
        seen.insert(here, cx.now());
        return rows.is_empty().then_some(match server.trouble {
            Some(why) => Show::Lost(why),
            None if server.listed => Show::Empty,
            None => Show::Early,
        });
    }
    if away(cx) {
        let last = rows.iter().filter_map(|r| r.updated).max().unwrap_or(0);
        return Some(Show::Away(seen.get(&server.id).copied().unwrap_or(last)));
    }
    None
}

fn lower(words: &str) -> String {
    let mut c = words.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().chain(c).collect())
}

pub fn sub(r: &TaskRow) -> String {
    let place = if r.more.from.as_deref() == Some("tide") { "Tide" } else { &r.project };
    let rest = match r.state {
        TaskState::Waiting if r.more.question => Some("has a question for you".into()),
        TaskState::Waiting => r.detail.as_ref().map(|d| format!("wants to run {}", d.split_whitespace().take(2).collect::<Vec<_>>().join(" "))),
        TaskState::Working => r.more.doing.as_deref().map(lower),
        TaskState::Failed => None,
        TaskState::Idle => r.more.files.filter(|n| *n > 0).map(|n| format!("{n} file{}", if n == 1 { "" } else { "s" })),
    };
    rest.map_or_else(|| place.to_string(), |rest| format!("{place}, {rest}"))
}

fn mood(state: TaskState) -> Mood {
    match state {
        TaskState::Working => Mood::Work,
        TaskState::Waiting => Mood::Need,
        TaskState::Failed => Mood::Fail,
        TaskState::Idle => Mood::Done,
    }
}

fn bar(cx: &Cx, away: bool) -> Node {
    let t = &cx.t;
    let tools = kit::clus(t, [kit::part("search", "Search").go(Route::Search), kit::part("filter", "Show").go(Route::Needs)]);
    let mid = if away { center().flex1().child(chip(t)) } else { div().flex1() };
    row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).key("top").child(kit::side(t)).child(mid).child(tools)
}

fn start(cx: &mut Cx, cwd: &str, words: &str) {
    let here = cx.here();
    match cx.core.new_task(here, cwd.into(), words.into(), vec![], vec![]) {
        Ok(task) => cx.open(Route::Task(task.id())),
        Err(why) => cx.sorry(why.to_string()),
    }
}

fn empty(cx: &mut Cx) -> Node {
    let t = cx.t;
    let here = cx.here();
    let folders = cx.servers().into_iter().find(|s| s.id == here).map(|s| s.folders).unwrap_or_default();
    let want = cx.parts.get::<Here>().cwd.clone();
    let cwd = want.filter(|w| folders.contains(w)).or_else(|| folders.iter().find(|f| f.ends_with("/aurora")).or(folders.first()).cloned());
    let mut block = col().items_center().text_center().pt(92.).child(kit::mark(54.).color(t.text).mb(20.)).child(text("No tasks yet").font(20., 28.).weight(600));
    let tries = ["Explain this project", "Find something to fix", "Set it up from the readme"];
    block = match &cwd {
        Some(cwd) => {
            let name = crate::view::base(cwd).to_string();
            let buttons = tries.iter().map(|w| {
                let (cwd, w) = (cwd.clone(), w.to_string());
                kit::glass(center().w(238.).h(44.).px(15.).text_size(15.).weight(500).track(0.).color(t.text).role(Role::Button), &t, 22.)
                    .child(text(w.clone()).nowrap())
                    .does(move |cx| start(cx, &cwd, &w))
            });
            block
                .child(col().font(16., 23.).color(t.muted).pad(6., 40., 22., 40.).child(text("Tell Vouy what you need,")).child(text(format!("or try one of these in {name}."))))
                .child(col().items_center().gap(10.).kids(buttons.collect::<Vec<_>>()))
        }
        None => block.child(text("Tell Vouy what you need.").font(16., 23.).color(t.muted).pad(6., 40., 22., 40.)),
    };
    let list = kit::list(cx, "Tasks", 180., [block]);
    kit::page(cx, list, [bar(cx, false), kit::dock(cx, Tab::Tasks, "Start a task")])
}

fn lost(cx: &mut Cx, why: Option<&str>) -> Node {
    let t = cx.t;
    let body = match why {
        None => kit::loading(&t),
        Some(why) => kit::failed(&t, why).child(center().pt(2.).child(kit::cap(&t, "Try again", false).say("Try again").does(again))),
    };
    let list = kit::list(cx, "Tasks", 180., [body]);
    kit::page(cx, list, [bar(cx, false), kit::dock(cx, Tab::Tasks, "Start a task")])
}

fn again(cx: &mut Cx) {
    let core = cx.core.clone();
    cx.app.spawn(async move { core.refresh().await }, |app, ()| app.dirty());
}

fn stood(cx: &mut Cx, since: i64, rows: Vec<TaskRow>) -> Node {
    let t = cx.t;
    let here = cx.here();
    let name = cx.servers().into_iter().find(|s| s.id == here).map_or_else(|| "Your server".into(), |s| s.name);
    let at = if kit::days_ago(cx, since) == 0 { kit::date(cx, since).clock() } else { kit::day_name(cx, since) };
    let note = col()
        .font(16., 23.)
        .color(t.muted)
        .pad(12., 24., 8., 24.)
        .child(text(format!("{name} isn't answering.")))
        .child(text(format!("This is how your tasks stood at {at}.")));
    let (mut open, mut rest): (Vec<TaskRow>, Vec<TaskRow>) = rows.into_iter().partition(|r| matches!(r.state, TaskState::Waiting | TaskState::Working));
    open.sort_by_key(|r| (r.state != TaskState::Waiting, r.more.started));
    rest.sort_by_key(|r| std::cmp::Reverse(r.updated));
    rest.truncate(30);
    let n = open.len();
    let open_rows: Vec<Node> = open.into_iter().enumerate().map(|(i, r)| shown_row(t, r, i + 1 == n)).collect();
    let mut kids = vec![note, col().opacity(0.74).kids(open_rows)];
    let days: Vec<i64> = rest.iter().map(|r| kit::days_ago(cx, r.updated.unwrap_or(0))).collect();
    let mut day = i64::MIN;
    for (i, r) in rest.into_iter().enumerate() {
        if days[i] != day {
            day = days[i];
            kids.push(kit::gh(&t, kit::day_name(cx, r.updated.unwrap_or(0)), None));
        }
        let last = days.get(i + 1) != Some(&day);
        kids.push(shown_row(t, r, last));
    }
    let list = kit::list(cx, "Tasks", 180., [col().kids(kids)]);
    kit::page(cx, list, [bar(cx, true), kit::dock(cx, Tab::Tasks, "Start a task")])
}

fn shown_row(t: Theme, r: TaskRow, last: bool) -> Node {
    let right = match r.state {
        TaskState::Failed => Some(kit::tag(&t, r.more.why.clone().unwrap_or_else(|| "Failed".into()), Some(t.bad))),
        TaskState::Idle => r.more.added.map(|a| kit::pm(&t, a, r.more.removed.unwrap_or(0))),
        _ => None,
    };
    kit::task_row(&t, mood(r.state), &r.title, &sub(&r), right, last).key(&r.id).does(open_task(&r.id))
}

pub fn tasks_state(cx: &mut Cx) -> Option<Node> {
    let here = cx.here();
    let rows: Vec<TaskRow> = cx.tasks().into_iter().filter(|r| r.server == here && !r.more.archived).collect();
    match show(cx, &rows)? {
        Show::Empty => Some(empty(cx)),
        Show::Early => Some(lost(cx, None)),
        Show::Lost(why) => Some(lost(cx, Some(&why))),
        Show::Away(since) => Some(stood(cx, since, rows)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::RowMore;

    #[test]
    fn rows_say_where_and_what() {
        let mut r = TaskRow {
            id: "s/1".into(),
            server: "s".into(),
            title: "Save button".into(),
            cwd: "/work/aurora".into(),
            project: "aurora".into(),
            state: TaskState::Working,
            detail: None,
            updated: None,
            more: RowMore { doing: Some("Editing card.rs".into()), ..RowMore::default() },
        };
        assert_eq!(sub(&r), "aurora, editing card.rs");
        r.more.from = Some("tide".into());
        assert_eq!(sub(&r), "Tide, editing card.rs");
        r.state = TaskState::Idle;
        r.more.files = Some(1);
        assert_eq!(sub(&r), "Tide, 1 file");
    }
}
