use crate::clock::{Kept, hour_text};
use crate::store::Record;
use crate::{Id, Ref};
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

mod quick;

pub use quick::{Part, PartKind, QuickTask, parse_date, parse_quick, parse_quick_except};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    #[default]
    None,
    Low,
    Medium,
    High,
}

impl Priority {
    pub const ALL: [Priority; 4] = [Priority::None, Priority::Low, Priority::Medium, Priority::High];

    pub fn label(self) -> &'static str {
        match self {
            Priority::None => "None",
            Priority::Low => "Low",
            Priority::Medium => "Medium",
            Priority::High => "High",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Subtask {
    pub id: Id,
    pub title: String,
    #[serde(default)]
    pub done: bool,
}

impl Subtask {
    pub fn new(title: impl Into<String>) -> Self {
        Self { id: Id::new("s"), title: title.into(), done: false }
    }
}

/// How far an open task is. Whether it is done is told by [`Task::done`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Todo,
    Doing,
    Waiting,
}

impl State {
    pub const ALL: [State; 3] = [State::Todo, State::Doing, State::Waiting];

    pub fn label(self) -> &'static str {
        match self {
            State::Todo => "To do",
            State::Doing => "Doing",
            State::Waiting => "Waiting",
        }
    }

    /// As it is written in a file and typed after `is:`.
    pub fn name(self) -> &'static str {
        match self {
            State::Todo => "todo",
            State::Doing => "doing",
            State::Waiting => "waiting",
        }
    }
}

/// The longest length of a task: one day.
pub const MAX_MINUTES: u32 = 1440;
/// From this hour on a task belongs to the evening.
const EVENING: Time = Time::constant(18, 0, 0, 0);

/// The canvas object a task came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub canvas: Id,
    pub node: Id,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: Id,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<Timestamp>,
    #[serde(default)]
    pub priority: Priority,
    /// The last day it can be done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<Date>,
    /// The day it is planned for. Set it with [`Task::plan`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Date>,
    #[serde(default, skip_serializing_if = "Kept::is_unset")]
    pub at: Kept<Time>,
    #[serde(default, skip_serializing_if = "Kept::is_unset")]
    pub minutes: Kept<u32>,
    #[serde(default, skip_serializing_if = "Kept::is_unset")]
    pub spent: Kept<u32>,
    #[serde(default, skip_serializing_if = "Kept::is_unset")]
    pub evening: Kept<bool>,
    #[serde(default, skip_serializing_if = "Kept::is_unset")]
    pub someday: Kept<bool>,
    #[serde(default, skip_serializing_if = "Kept::is_unset")]
    pub state: Kept<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subtasks: Vec<Subtask>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Ref>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    pub created: Timestamp,
    pub updated: Timestamp,
    #[serde(default)]
    pub rev: u64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Record for Task {
    const FORMAT: &'static str = "aevora-tasks";
    const VERSION: u32 = 1;
    fn id(&self) -> &Id {
        &self.id
    }
}

impl Task {
    pub fn new(title: impl Into<String>) -> Self {
        let now = crate::time::now();
        Self {
            id: Id::new("t"),
            title: title.into(),
            description: String::new(),
            done: None,
            priority: Priority::None,
            due: None,
            start: None,
            at: Kept::Unset,
            minutes: Kept::Unset,
            spent: Kept::Unset,
            evening: Kept::Unset,
            someday: Kept::Unset,
            state: Kept::Unset,
            subtasks: Vec::new(),
            tags: Vec::new(),
            project: None,
            links: Vec::new(),
            origin: None,
            created: now,
            updated: now,
            rev: 0,
            extra: Map::new(),
        }
    }

    pub fn is_done(&self) -> bool {
        self.done.is_some()
    }

    pub fn is_overdue(&self, today: Date) -> bool {
        !self.is_done() && self.due.is_some_and(|d| d < today)
    }

    /// The day that decides where an open task belongs: the one it is planned
    /// for, or its last one.
    pub fn day(&self) -> Option<Date> {
        self.start.or(self.due)
    }

    /// The hour on the planned day.
    pub fn at(&self) -> Option<Time> {
        self.start.and(self.at.get().copied())
    }

    /// The planned length.
    pub fn minutes(&self) -> Option<u32> {
        self.minutes.get().copied().filter(|m| (1..=MAX_MINUTES).contains(m))
    }

    pub fn set_minutes(&mut self, minutes: Option<u32>) {
        self.minutes.set(minutes.filter(|m| *m > 0).map(|m| m.min(MAX_MINUTES)));
    }

    /// Minutes of work that the timer counted.
    pub fn spent(&self) -> u32 {
        self.spent.get().copied().unwrap_or(0)
    }

    pub fn add_spent(&mut self, minutes: u32) {
        if minutes > 0 {
            self.spent.set(Some(self.spent().saturating_add(minutes)));
        }
    }

    pub fn state(&self) -> State {
        let name = self.state.get().map(String::as_str);
        State::ALL.into_iter().find(|s| Some(s.name()) == name).unwrap_or_default()
    }

    pub fn set_state(&mut self, state: State) {
        if state != self.state() {
            self.state.set((state != State::Todo).then(|| state.name().into()));
        }
    }

    pub fn is_someday(&self) -> bool {
        self.someday.get() == Some(&true)
    }

    /// Whether it is planned for the evening of `day`.
    pub fn is_evening(&self, day: Date) -> bool {
        self.start == Some(day) && (self.evening.get() == Some(&true) || self.at().is_some_and(|at| at >= EVENING))
    }

    /// Late, and not planned for today.
    pub fn is_late(&self, today: Date) -> bool {
        self.is_overdue(today) && self.start != Some(today)
    }

    /// Planned for a day that is over, and not late.
    pub fn is_carried(&self, today: Date) -> bool {
        !self.is_done() && !self.is_late(today) && self.start.is_some_and(|d| d < today)
    }

    /// Plans it for a day and an hour, or for none.
    pub fn plan(&mut self, day: Option<Date>, at: Option<Time>) {
        if day.is_none() || day != self.start || at.is_some() {
            self.evening.clear();
        }
        self.start = day;
        match at.filter(|_| day.is_some()) {
            Some(at) => self.at.set(Some(at)),
            None => self.at.clear(),
        }
        if day.is_some() {
            self.someday.clear();
        }
    }

    /// Plans it for the evening of a day.
    pub fn plan_evening(&mut self, day: Date) {
        self.plan(Some(day), None);
        self.evening.set(Some(true));
    }

    /// Keeps it for later, without a planned day.
    pub fn set_someday(&mut self, someday: bool) {
        if someday {
            self.plan(None, None);
        }
        self.someday.set(someday.then_some(true));
    }
}

/// Tasks as a Markdown list, for other programs.
pub fn as_text(tasks: &[&Task]) -> String {
    let mark = |done: bool| if done { "[x]" } else { "[ ]" };
    let mut out = String::new();
    for task in tasks {
        let hour = task.at().map(hour_text);
        let length = task.minutes().map(|m| format!("{m} min"));
        let facts: Vec<String> = hour.into_iter().chain(length).collect();
        let facts = if facts.is_empty() { String::new() } else { format!(" ({})", facts.join(", ")) };
        out.push_str(&format!("- {} {}{facts}\n", mark(task.is_done()), task.title));
        for step in &task.subtasks {
            out.push_str(&format!("  - {} {}\n", mark(step.done), step.title));
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskView {
    Inbox,
    Today,
    Upcoming,
    Someday,
    Completed,
    /// Every open task, except those for someday.
    All,
    Project(Id),
    Tag(String),
}

impl TaskView {
    pub fn holds(&self, task: &Task, today: Date) -> bool {
        match self {
            TaskView::Completed => task.is_done(),
            _ if task.is_done() => false,
            TaskView::Someday => task.is_someday(),
            TaskView::Project(id) => task.project.as_ref() == Some(id),
            TaskView::Tag(tag) => has_tag(&task.tags, tag),
            _ if task.is_someday() => false,
            TaskView::Inbox => task.project.is_none() && task.day().is_none(),
            TaskView::Today => task.due.is_some_and(|d| d <= today) || task.start.is_some_and(|s| s <= today),
            TaskView::Upcoming => !TaskView::Today.holds(task, today) && task.day().is_some_and(|d| d > today),
            TaskView::All => true,
        }
    }

    /// The tasks of this view, in the order they should be read.
    pub fn select<'a>(&self, tasks: &'a [Task], today: Date) -> Vec<&'a Task> {
        let mut out: Vec<&Task> = tasks.iter().filter(|t| self.holds(t, today)).collect();
        match self {
            TaskView::Completed => out.sort_by_key(|t| std::cmp::Reverse(t.done)),
            _ => out.sort_by(|a, b| {
                let key = |t: &Task| {
                    let day = t.day().unwrap_or(Date::MAX);
                    (day, t.at().is_none(), t.at(), std::cmp::Reverse(t.priority), t.created)
                };
                key(a).cmp(&key(b)).then_with(|| a.id.cmp(&b.id))
            }),
        }
        out
    }
}

pub fn is_tag(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|c| c.is_alphanumeric() || "-_/".contains(c))
        && text.chars().any(|c| !c.is_ascii_digit())
}

/// Tags are the same when only the case of their letters differs.
pub fn is_same_tag(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || (!a.is_ascii() && a.to_lowercase() == b.to_lowercase())
}

pub fn has_tag(tags: &[String], tag: &str) -> bool {
    tags.iter().any(|t| is_same_tag(t, tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::add_days;
    use jiff::civil::date;
    use serde_json::json;

    const TODAY: Date = date(2026, 12, 24);

    #[test]
    fn views_do_not_overlap() {
        let with = |due: Option<Date>, start: Option<Date>, done: bool| {
            let mut t = Task::new("x");
            (t.due, t.start) = (due, start);
            t.done = done.then(crate::time::now);
            t
        };
        let day = |n| Some(add_days(TODAY, n));
        let cases = [
            (with(None, None, false), TaskView::Inbox),
            (with(day(-3), None, false), TaskView::Today),
            (with(day(0), None, false), TaskView::Today),
            (with(day(5), day(-1), false), TaskView::Today),
            (with(day(5), None, false), TaskView::Upcoming),
            (with(None, day(2), false), TaskView::Upcoming),
            (with(day(-3), None, true), TaskView::Completed),
            (Task { someday: Kept::Set(true), ..Task::new("x") }, TaskView::Someday),
            (Task { someday: Kept::Set(true), ..with(day(0), None, false) }, TaskView::Someday),
        ];
        let views = [TaskView::Inbox, TaskView::Today, TaskView::Upcoming, TaskView::Someday, TaskView::Completed];
        for (task, want) in &cases {
            let holding: Vec<_> = views.iter().filter(|v| v.holds(task, TODAY)).collect();
            assert_eq!(holding, [want], "{:?} {:?}", task.due, task.start);
        }
    }

    #[test]
    fn tags_are_compared_without_case() {
        for (a, b) in
            [("Home", "home"), ("K\u{fc}che", "K\u{dc}CHE"), ("\u{43c}\u{438}\u{440}", "\u{41c}\u{418}\u{420}")]
        {
            assert!(is_same_tag(a, b), "{a} {b}");
            assert!(has_tag(&["other".into(), a.into()], b));
        }
        assert!(!is_same_tag("home", "homes") && !has_tag(&[], "home"));
    }

    #[test]
    fn important_and_early_tasks_come_first() {
        let make = |title: &str, due: i64, priority| {
            let mut t = Task::new(title);
            t.due = Some(add_days(TODAY, due));
            t.priority = priority;
            t
        };
        let tasks =
            [make("later", 0, Priority::Low), make("late", -2, Priority::None), make("first", 0, Priority::High)];
        let titles: Vec<_> = TaskView::Today.select(&tasks, TODAY).iter().map(|t| t.title.clone()).collect();
        assert_eq!(titles, ["late", "first", "later"]);
    }

    #[test]
    fn tasks_keep_fields_from_other_versions() {
        let text = r#"{"id":"t_1","title":"x","created":"2026-01-01T00:00:00Z","updated":"2026-01-01T00:00:00Z","color":"red"}"#;
        let task: Task = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_value(&task).unwrap()["color"], "red");
    }

    #[test]
    fn planning_keeps_the_fields_in_agreement() {
        let mut task = Task::new("x");
        let two = Time::constant(14, 0, 0, 0);
        task.set_someday(true);
        task.plan(Some(TODAY), Some(two));
        assert_eq!((task.is_someday(), task.at(), task.is_evening(TODAY)), (false, Some(two), false));
        task.plan_evening(TODAY);
        assert_eq!((task.at(), task.is_evening(TODAY), task.is_evening(add_days(TODAY, 1))), (None, true, false));
        task.plan(Some(add_days(TODAY, 1)), None);
        assert!(!task.is_evening(add_days(TODAY, 1)), "the evening was that of another day");
        task.plan(Some(TODAY), Some(Time::constant(18, 0, 0, 0)));
        assert!(task.is_evening(TODAY));
        task.plan(None, Some(two));
        assert_eq!((task.day(), task.at(), task.at.is_unset()), (None, None, true));
        task.plan_evening(TODAY);
        task.set_someday(true);
        assert_eq!((task.start, task.is_evening(TODAY), task.is_someday()), (None, false, true));
        assert_eq!(serde_json::to_value(&task).unwrap()["evening"], json!(null));
    }

    #[test]
    fn late_and_carried_over_are_not_the_same() {
        let with = |due: Option<i64>, start: Option<i64>| {
            let day = |n: i64| add_days(TODAY, n);
            Task { due: due.map(day), start: start.map(day), ..Task::new("x") }
        };
        for (task, late, carried) in [
            (with(Some(-1), None), true, false),
            (with(Some(-1), Some(-4)), true, false),
            (with(Some(-1), Some(0)), false, false),
            (with(Some(2), Some(-1)), false, true),
            (with(None, Some(-1)), false, true),
            (with(Some(0), Some(0)), false, false),
        ] {
            assert_eq!((task.is_late(TODAY), task.is_carried(TODAY)), (late, carried), "{task:?}");
        }
        assert!(with(Some(-1), Some(0)).is_overdue(TODAY), "its day stays red");
        assert_eq!(with(Some(2), Some(-1)).day(), Some(add_days(TODAY, -1)));
    }

    #[test]
    fn values_that_cannot_be_read_stay_until_they_are_set() {
        let stored = json!({"id": "t_1", "title": "x", "priority": "none", "rev": 1, "start": "2026-12-24",
            "created": "2026-01-01T00:00:00Z", "updated": "2026-01-01T00:00:00Z"});
        for (name, value) in [
            ("at", json!("25:00")),
            ("minutes", json!("long")),
            ("minutes", json!(0)),
            ("minutes", json!(5000)),
            ("spent", json!(-3)),
            ("evening", json!("late")),
            ("someday", json!(1)),
            ("state", json!("blocked")),
            ("state", json!(["doing"])),
        ] {
            let mut stored = stored.clone();
            stored[name] = value;
            let mut task: Task = serde_json::from_value(stored.clone()).unwrap();
            assert_eq!((task.at(), task.minutes(), task.spent(), task.state()), (None, None, 0, State::Todo));
            assert!(!task.is_evening(TODAY) && !task.is_someday() && task.extra.is_empty());
            task.title = "y".into();
            task.plan(Some(add_days(TODAY, 1)), None);
            (stored["title"], stored["start"]) = (json!("y"), json!("2026-12-25"));
            assert_eq!(serde_json::to_value(&task).unwrap(), stored);
        }
        let mut task = Task { state: Kept::Raw(json!(1)), ..Task::new("x") };
        task.set_state(State::Doing);
        task.set_minutes(Some(9000));
        assert_eq!((task.state(), task.minutes()), (State::Doing, Some(MAX_MINUTES)));
    }

    #[test]
    fn a_list_goes_out_as_text() {
        let mut task = Task::new("Check the proofs");
        task.plan(Some(TODAY), Some(Time::constant(14, 0, 0, 0)));
        task.set_minutes(Some(45));
        task.subtasks = vec![Subtask { done: true, ..Subtask::new("Print them") }];
        let done = Task { done: Some(crate::time::now()), ..Task::new("Call Ana") };
        let text = as_text(&[&task, &done]);
        assert_eq!(text, "- [ ] Check the proofs (14:00, 45 min)\n  - [x] Print them\n- [x] Call Ana\n");
    }
}
