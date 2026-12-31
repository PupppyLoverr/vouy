use crate::app::{Cx, Route, Screen};
use crate::core::{TaskRow, TaskState};
use crate::kit::{self, Tab};
use crate::ui::{Mood, Node, col};

#[derive(Default)]
pub struct Tasks;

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

fn sub(r: &TaskRow) -> String {
    let place = if r.more.from.as_deref() == Some("tide") { "Tide" } else { &r.project };
    let rest = match r.state {
        TaskState::Waiting if r.more.question => Some("has a question for you".into()),
        TaskState::Waiting => r.detail.as_ref().map(|d| format!("wants to run {}", d.split(' ').take(2).collect::<Vec<_>>().join(" "))),
        TaskState::Working => r.more.doing.as_deref().map(lower),
        TaskState::Failed => None,
        TaskState::Idle => r.more.files.filter(|n| *n > 0).map(|n| format!("{n} file{}", if n == 1 { "" } else { "s" })),
    };
    rest.map_or_else(|| place.to_string(), |rest| format!("{place}, {rest}"))
}

impl Tasks {
    fn row(cx: &Cx, r: TaskRow, main: bool, last: bool) -> Node {
        let t = &cx.t;
        let right = match r.state {
            TaskState::Waiting => Some(kit::cap(t, if r.more.question { "Answer" } else { "Review" }, main)),
            TaskState::Working => r.more.started.map(|s| kit::tm(t, kit::clock(cx.now() - s))),
            TaskState::Failed => Some(kit::tag(t, r.more.why.as_deref().unwrap_or("Failed"), Some(t.bad))),
            TaskState::Idle => r.more.added.map(|a| kit::pm(t, a, r.more.removed.unwrap_or(0))),
        };
        kit::task_row(t, mood(r.state), &r.title, &sub(&r), right, last).key(&r.id).go(Route::Task(r.id))
    }
}

impl Screen for Tasks {
    fn view(&mut self, cx: &mut Cx) -> Node {
        if let Some(page) = super::super::home::tasks_state(cx) {
            return page;
        }
        let t = cx.t;
        let (mut open, mut rest): (Vec<TaskRow>, Vec<TaskRow>) =
            cx.tasks().into_iter().filter(|r| !r.more.archived).partition(|r| matches!(r.state, TaskState::Waiting | TaskState::Working));
        open.sort_by_key(|r| (r.state != TaskState::Waiting, r.more.started));
        if open.iter().any(|r| r.state == TaskState::Working) {
            cx.again(1000);
        }
        let mut kids = Vec::new();
        let n = open.len();
        kids.extend(open.into_iter().enumerate().map(|(i, r)| Self::row(cx, r, i == 0, i + 1 == n)));
        let mut day = i64::MIN;
        rest.sort_by_key(|r| std::cmp::Reverse(r.updated));
        let days: Vec<i64> = rest.iter().map(|r| kit::days_ago(cx, r.updated.unwrap_or(0))).collect();
        for (i, r) in rest.into_iter().enumerate() {
            if days[i] != day {
                day = days[i];
                kids.push(kit::gh(&t, kit::day_name(cx, r.updated.unwrap_or(0)), None));
            }
            kids.push(Self::row(cx, r, false, days.get(i + 1) != Some(&day)));
        }
        let list = kit::list(cx, "Tasks", 180., [col().kids(kids)]);
        let tools = kit::clus(&t, [kit::part("search", "Search").go(Route::Search), kit::part("filter", "Show")]);
        kit::page(cx, list, [kit::top(cx, kit::side(&t), "", "", Some(tools)), kit::dock(cx, Tab::Tasks, "Start a task")])
    }
}
