use super::setup::Filter;
use crate::kit::length_text;
use crate::parts::named;
use core_model::calendar::Occurrence;
use core_model::projects::{Project, Tint};
use core_model::tasks::{Priority, State, Task, TaskView, has_tag};
use core_model::{Id, Workspace, time};
use jiff::Timestamp;
use jiff::civil::{Date, Time, Weekday};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;

/// What puts the tasks of a list or a board into groups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Date,
    Project,
    Priority,
    State,
    Tag,
    None,
}

impl Sort {
    pub const ALL: [Sort; 6] = [Sort::Date, Sort::Project, Sort::Priority, Sort::State, Sort::Tag, Sort::None];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Date => "Day",
            Sort::Project => "Project",
            Sort::Priority => "Priority",
            Sort::State => "State",
            Sort::Tag => "Tag",
            Sort::None => "None",
        }
    }

    /// Whether a list of this view can be grouped so.
    pub fn is_offered(self, view: &TaskView) -> bool {
        match view {
            TaskView::Today | TaskView::Upcoming | TaskView::Completed => self == Sort::Date,
            TaskView::Inbox => !matches!(self, Sort::Date | Sort::Project),
            TaskView::Someday => self != Sort::Date,
            TaskView::Project(_) => self != Sort::Project,
            TaskView::All | TaskView::Tag(_) => true,
        }
    }

    /// Whether it makes the columns of a board.
    pub fn is_lane(self, view: &TaskView) -> bool {
        let fits = match view {
            TaskView::Project(_) | TaskView::Inbox => self != Sort::Project,
            _ => true,
        };
        fits && matches!(self, Sort::State | Sort::Priority | Sort::Project)
    }

    /// What was chosen before each place had a setup of its own.
    pub fn load(ws: &Workspace, view: &TaskView) -> Self {
        let key = match view {
            TaskView::All => Some("sort_tasks"),
            TaskView::Project(_) => Some("sort_project_tasks"),
            TaskView::Tag(_) => Some("sort_tagged_tasks"),
            _ => None,
        };
        let saved = key.and_then(|key| ws.state(key)).and_then(|v| v.as_str());
        let first = match view {
            TaskView::Inbox => Sort::None,
            TaskView::Someday => Sort::Project,
            _ => Sort::Date,
        };
        Self::ALL.into_iter().find(|s| Some(s.label()) == saved && s.is_offered(view)).unwrap_or(first)
    }
}

/// What a task gets when it is dropped on a group.
#[derive(Clone, Debug, PartialEq)]
pub enum Put {
    /// The planned day. The hour stays.
    Day(Option<Date>),
    Someday,
    Project(Option<Id>),
    Priority(Priority),
    State(State),
    Tag(String),
    /// A square of the matrix.
    Square {
        important: bool,
        soon: bool,
    },
    Done,
}

impl Put {
    pub fn apply(&self, task: &mut Task, today: Date) {
        match self {
            Put::Day(day) => task.plan(*day, day.and(task.at())),
            Put::Someday => task.set_someday(true),
            Put::Project(project) => task.project = project.clone(),
            Put::Priority(priority) => task.priority = *priority,
            Put::State(state) => {
                task.done = None;
                task.set_state(*state);
            }
            Put::Tag(tag) => {
                if !has_tag(&task.tags, tag) {
                    task.tags.insert(0, tag.clone());
                }
            }
            Put::Square { important, soon } => {
                match (important, task.priority) {
                    (true, _) => task.priority = Priority::High,
                    (false, Priority::High) => task.priority = Priority::Medium,
                    _ => {}
                }
                match (soon, is_soon(task, today)) {
                    (true, false) => task.plan(Some(today), None),
                    (false, true) => task.plan(None, None),
                    _ => {}
                }
                if !soon && task.is_someday() {
                    task.set_someday(false);
                }
            }
            Put::Done => task.done = task.done.or_else(|| Some(time::now())),
        }
    }

    /// `apply` for a new task, which keeps what was typed.
    pub fn fill(&self, task: &mut Task, today: Date) {
        let is_said = match self {
            Put::Day(_) | Put::Someday => task.day().is_some() || task.is_someday(),
            Put::Project(_) => task.project.is_some(),
            Put::Priority(_) => task.priority != Priority::None,
            Put::Square { soon: false, important: false } => true,
            Put::Square { soon: false, important: true } => {
                task.priority = Priority::High;
                true
            }
            _ => false,
        };
        if !is_said {
            self.apply(task, today);
        }
    }

    /// For the step that can be undone.
    pub fn label(&self) -> &'static str {
        match self {
            Put::Day(_) | Put::Someday => "Plan",
            Put::Project(_) => "Set the project",
            Put::Priority(_) => "Set the priority",
            Put::State(_) => "Set the state",
            Put::Tag(_) => "Add a tag",
            Put::Square { .. } => "Move in the matrix",
            Put::Done => "Complete",
        }
    }
}

/// The name over some tasks.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub text: String,
    /// The date of a day, or how many tasks there are.
    pub note: String,
    /// The planned time of a day.
    pub sum: String,
    /// Its tasks were for a day that is over, so it offers to move them.
    pub late: bool,
    pub tint: Option<Tint>,
    pub day: Option<Date>,
    /// Set when the group can be folded, and whether it is open.
    pub fold: Option<bool>,
    pub put: Option<Put>,
}

/// A line of a task list.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Head(Head),
    /// `at` is where the task was in the workspace when the lines were made.
    Task {
        id: Id,
        at: usize,
        done: Option<Timestamp>,
        day: Option<Date>,
    },
    /// An event of the days that are shown, by its place in `Ask::events`.
    Event {
        at: usize,
        day: Date,
    },
}

impl Line {
    pub fn task(&self) -> Option<&Id> {
        match self {
            Line::Task { id, .. } => Some(id),
            _ => None,
        }
    }
}

/// What to put into a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub view: TaskView,
    pub sort: Sort,
    pub filter: Filter,
    pub today: Date,
    pub first: Weekday,
    /// Shows the completed tasks at the end.
    pub finished: bool,
    /// The rows say their day, so the groups of days have no heads.
    pub plain: bool,
    /// The events of the next days, for "Upcoming".
    pub events: Arc<Vec<Occurrence>>,
}

impl Ask {
    /// Whether a task belongs here, done or not.
    fn covers(&self, task: &Task) -> bool {
        let is_in = if task.is_done() {
            self.view.holds(&Task { done: None, ..task.clone() }, self.today)
        } else {
            self.view.holds(task, self.today)
        };
        is_in && self.filter.holds(task)
    }
}

/// The groups in the order they are shown.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Overdue,
    Carried,
    Day(Date),
    ThisWeek,
    NextWeek,
    Later,
    Undated,
    Someday,
    Priority(Reverse<Priority>),
    State(State),
    Project(String, Id),
    NoProject,
    Tag(String, String),
    NoTag,
    Plain,
    Done(Reverse<Date>),
    Finished,
}

type Order = (Date, bool, Option<Time>, Reverse<Priority>, Reverse<Option<Timestamp>>, Timestamp);

struct Entry<'a> {
    group: Group,
    order: Order,
    task: &'a Task,
    at: usize,
    done: Option<Timestamp>,
}

/// For how many days "Upcoming" has a group each.
const NEAR: i64 = 7;

/// The lines of a list. `held` says for some tasks when they were done as far
/// as this list knows, so that they stay where they were for a moment.
pub fn lines(ws: &Workspace, ask: &Ask, held: &HashMap<Id, Option<Timestamp>>) -> Vec<Line> {
    let projects: HashMap<&Id, &Project> = ws.projects.items().iter().map(|p| (&p.id, p)).collect();
    let mut entries: Vec<Entry> = Vec::new();
    let mut finished = 0;
    for (at, task) in ws.tasks.items().iter().enumerate() {
        let done = held.get(&task.id).copied().unwrap_or(task.done);
        let shown = if done == task.done {
            ask.view.holds(task, ask.today)
        } else {
            ask.view.holds(&Task { done, ..task.clone() }, ask.today)
        };
        if !ask.filter.holds(task) {
            continue;
        }
        let group = if shown {
            group_of(task, done, ask, &projects)
        } else if was_in(ask, task, done) {
            finished += 1;
            if !ask.finished {
                continue;
            }
            Group::Finished
        } else {
            continue;
        };
        entries.push(Entry { order: order_of(task, done, &group), group, task, at, done });
    }
    entries.sort_by(|a, b| (&a.group, &a.order).cmp(&(&b.group, &b.order)));
    let mut out = Vec::with_capacity(entries.len() + 16);
    let mut events = events_by_day(ask).into_iter().peekable();
    for group in entries.chunk_by(|a, b| a.group == b.group) {
        let first = &group[0];
        // Days that have only events stand between those with tasks.
        while let Some((day, of_day)) = events.next_if(|(day, _)| Group::Day(*day) < first.group) {
            out.push(Line::Head(day_head(day, ask, String::new())));
            out.extend(of_day);
        }
        let head = head_of(&first.group, group, ask, &projects);
        let day = head.as_ref().and_then(|h| h.day);
        out.extend(head.map(Line::Head));
        if let Some((_, of_day)) = events.next_if(|(event_day, _)| Some(*event_day) == day) {
            out.extend(of_day);
        }
        out.extend(group.iter().map(|e| Line::Task { id: e.task.id.clone(), at: e.at, done: e.done, day }));
    }
    for (day, of_day) in events {
        out.push(Line::Head(day_head(day, ask, String::new())));
        out.extend(of_day);
    }
    if finished > 0 && !ask.finished {
        out.push(Line::Head(finished_head(ask, finished, false)));
    }
    out
}

fn events_by_day(ask: &Ask) -> Vec<(Date, Vec<Line>)> {
    let days = (1..=NEAR).map(|n| time::add_days(ask.today, n));
    days.filter_map(|day| {
        let on = |e: &Occurrence| e.start.date() <= day && crate::parts::last_day(e) >= day;
        let of_day = ask.events.iter().enumerate().filter(|(_, e)| on(e));
        let of_day: Vec<Line> = of_day.map(|(at, _)| Line::Event { at, day }).collect();
        (!of_day.is_empty()).then_some((day, of_day))
    })
    .collect()
}

fn day_head(day: Date, ask: &Ask, sum: String) -> Head {
    Head {
        text: day_name(day, ask.today),
        note: day_note(day),
        sum,
        late: false,
        tint: None,
        day: Some(day),
        fold: None,
        put: Some(Put::Day(Some(day))),
    }
}

/// The planned time of the open tasks of a day, without what is due then and
/// planned for a later one.
fn sum(entries: &[Entry], day: Date) -> String {
    let here = entries.iter().filter(|e| e.done.is_none() && e.task.start.is_none_or(|start| start <= day));
    let minutes: u32 = here.filter_map(|e| e.task.minutes()).sum();
    if minutes > 0 { format!("{} planned", length_text(minutes)) } else { String::new() }
}

/// Whether a task that is done belongs to the group at the end.
fn was_in(ask: &Ask, task: &Task, done: Option<Timestamp>) -> bool {
    let Some(done) = done else { return false };
    match &ask.view {
        TaskView::Project(id) => task.project.as_ref() == Some(id),
        TaskView::Tag(tag) => has_tag(&task.tags, tag),
        TaskView::Today => time::local(done).date() == ask.today,
        TaskView::Completed => false,
        // These say nothing of what is done until they are asked to.
        _ => ask.finished && ask.covers(task),
    }
}

fn group_of(task: &Task, done: Option<Timestamp>, ask: &Ask, projects: &HashMap<&Id, &Project>) -> Group {
    match (&ask.view, ask.sort) {
        (TaskView::Completed, _) => Group::Done(Reverse(done.map_or(ask.today, |at| time::local(at).date()))),
        (TaskView::Today | TaskView::Upcoming, _) | (_, Sort::Date) => date_group(task, ask),
        (_, Sort::Priority) => Group::Priority(Reverse(task.priority)),
        (_, Sort::State) => Group::State(task.state()),
        (_, Sort::Project) => match task.project.as_ref().and_then(|id| projects.get(id)) {
            Some(project) => Group::Project(project.name.to_lowercase(), project.id.clone()),
            None => Group::NoProject,
        },
        (_, Sort::Tag) => match task.tags.first() {
            Some(tag) => Group::Tag(tag.to_lowercase(), tag.clone()),
            None => Group::NoTag,
        },
        (_, Sort::None) => Group::Plain,
    }
}

fn date_group(task: &Task, ask: &Ask) -> Group {
    let today = ask.today;
    if task.is_someday() {
        return Group::Someday;
    }
    if task.due.is_some_and(|d| d < today) && task.start != Some(today) {
        return Group::Overdue;
    }
    if task.start.is_some_and(|d| d < today) {
        return Group::Carried;
    }
    if task.start == Some(today) || task.due == Some(today) {
        return Group::Day(today);
    }
    let Some(day) = task.day() else { return Group::Undated };
    if ask.view == TaskView::Upcoming {
        return if day <= time::add_days(today, NEAR) { Group::Day(day) } else { Group::Later };
    }
    let next = time::add_days(time::week_start(today, ask.first), 7);
    match day {
        day if day == time::add_days(today, 1) => Group::Day(day),
        day if day < next => Group::ThisWeek,
        day if day < time::add_days(next, 7) => Group::NextWeek,
        _ => Group::Later,
    }
}

/// With an hour first, then by priority, then the oldest.
fn order_of(task: &Task, done: Option<Timestamp>, group: &Group) -> Order {
    if matches!(group, Group::Done(_) | Group::Finished) {
        return (Date::MAX, false, None, Reverse(Priority::None), Reverse(done), task.created);
    }
    let day = if matches!(group, Group::Day(_)) { Date::MAX } else { task.day().unwrap_or(Date::MAX) };
    (day, task.at().is_none(), task.at(), Reverse(task.priority), Reverse(None), task.created)
}

fn head_of(group: &Group, entries: &[Entry], ask: &Ask, projects: &HashMap<&Id, &Project>) -> Option<Head> {
    let days = [Group::Overdue, Group::Carried, Group::ThisWeek, Group::NextWeek, Group::Later, Group::Undated];
    if ask.plain && (days.contains(group) || matches!(group, Group::Day(_))) {
        return None;
    }
    let head = |text: &str, put: Option<Put>| Head {
        text: text.into(),
        note: entries.len().to_string(),
        sum: String::new(),
        late: false,
        tint: None,
        day: None,
        fold: None,
        put,
    };
    let week = |days: i64| time::add_days(time::week_start(ask.today, ask.first), days);
    Some(match group {
        Group::Overdue => Head { late: true, ..head("Late", None) },
        Group::Carried => Head { late: true, ..head("Carried over", None) },
        Group::Day(date) if *date == ask.today => {
            let put = Some(Put::Day(Some(ask.today)));
            Head { sum: sum(entries, *date), day: Some(*date), ..head("Today", put) }
        }
        Group::Day(date) => day_head(*date, ask, sum(entries, *date)),
        Group::Done(Reverse(date)) => {
            let name = day_name(*date, ask.today);
            let note = if name == full(*date, ask.today) { String::new() } else { day_note(*date) };
            Head { note, ..head(&name, None) }
        }
        Group::ThisWeek => head("This week", Some(Put::Day(entries.first().and_then(|e| e.task.day())))),
        Group::NextWeek => head("Next week", Some(Put::Day(Some(week(7))))),
        Group::Later => head("Later", None),
        Group::Undated => head("No day", Some(Put::Day(None))),
        Group::Someday => head("Someday", Some(Put::Someday)),
        Group::Priority(Reverse(priority)) => lane_of_priority(*priority).head(entries.len()),
        Group::State(state) => lane_of_state(*state).head(entries.len()),
        Group::Project(_, id) => lane_of_project(projects.get(id)?).head(entries.len()),
        Group::NoProject => head("No project", Some(Put::Project(None))),
        Group::Tag(_, tag) => {
            let tint = Some(crate::kit::tag_tint(tag));
            Head { tint, ..head(&format!("#{tag}"), Some(Put::Tag(tag.clone()))) }
        }
        Group::NoTag => head("No tag", None),
        Group::Plain => return None,
        Group::Finished => finished_head(ask, entries.len(), true),
    })
}

fn finished_head(ask: &Ask, count: usize, open: bool) -> Head {
    let text = if ask.view == TaskView::Today { "Done today" } else { "Done" };
    Head {
        text: text.into(),
        note: count.to_string(),
        sum: String::new(),
        late: false,
        tint: None,
        day: None,
        fold: Some(open),
        put: Some(Put::Done),
    }
}

/// A card in a column: its task, and where that was in the workspace.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub id: Id,
    pub at: usize,
}

/// A column of a board.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub name: String,
    pub tint: Tint,
    pub put: Put,
    pub cards: Vec<Card>,
    pub minutes: u32,
}

impl Lane {
    pub fn new(name: &str, tint: Tint, put: Put) -> Self {
        Self { name: name.into(), tint, put, cards: Vec::new(), minutes: 0 }
    }

    fn head(self, count: usize) -> Head {
        let (text, put) = (self.name, Some(self.put));
        // Neutral says nothing.
        let tint = Some(self.tint).filter(|tint| *tint != Tint::Neutral);
        Head { text, note: count.to_string(), sum: String::new(), late: false, tint, day: None, fold: None, put }
    }
}

fn lane_of_priority(priority: Priority) -> Lane {
    let (name, tint) = match priority {
        Priority::None => ("No priority", Tint::Neutral),
        Priority::Low => ("Low", Tint::Blue),
        Priority::Medium => ("Medium", Tint::Yellow),
        Priority::High => ("High", Tint::Red),
    };
    Lane::new(name, tint, Put::Priority(priority))
}

pub fn state_tint(state: State) -> Tint {
    match state {
        State::Todo => Tint::Neutral,
        State::Doing => Tint::Blue,
        State::Waiting => Tint::Yellow,
    }
}

fn lane_of_state(state: State) -> Lane {
    Lane::new(state.label(), state_tint(state), Put::State(state))
}

fn lane_of_project(project: &Project) -> Lane {
    Lane::new(named(&project.name), project.color, Put::Project(Some(project.id.clone())))
}

/// Puts the tasks of `ask` into lanes, in the order of a list. `lane_of` says
/// in which one a task is, given when it was done.
pub fn sorted_into(
    ws: &Workspace,
    ask: &Ask,
    held: &HashMap<Id, Option<Timestamp>>,
    lanes: &mut [Lane],
    lane_of: impl Fn(&Task, Option<Timestamp>) -> Option<usize>,
) {
    let mut found: Vec<(usize, Order, usize, &Task)> = Vec::new();
    for (at, task) in ws.tasks.items().iter().enumerate() {
        let done = held.get(&task.id).copied().unwrap_or(task.done);
        let Some(lane) = lane_of(task, done) else { continue };
        if ask.covers(task) {
            let group = if done.is_some() { Group::Finished } else { Group::Plain };
            found.push((lane, order_of(task, done, &group), at, task));
        }
    }
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    for (lane, _, at, task) in found {
        lanes[lane].cards.push(Card { id: task.id.clone(), at });
        lanes[lane].minutes += task.minutes().unwrap_or(0);
    }
}

/// The columns of a board with their tasks. "Done" holds those of this week.
pub fn board(ws: &Workspace, ask: &Ask, held: &HashMap<Id, Option<Timestamp>>) -> Vec<Lane> {
    let mut lanes: Vec<Lane> = match ask.sort {
        Sort::Priority => Priority::ALL.map(lane_of_priority).into(),
        Sort::Project => {
            let mut all: Vec<_> = ws.projects.items().iter().filter(|p| !p.archived).collect();
            all.sort_by_key(|p| p.name.to_lowercase());
            let none = Lane::new("No project", Tint::Neutral, Put::Project(None));
            std::iter::once(none).chain(all.into_iter().map(lane_of_project)).collect()
        }
        _ => {
            let states = State::ALL.map(lane_of_state).into_iter();
            states.chain([Lane::new("Done", Tint::Green, Put::Done)]).collect()
        }
    };
    let puts: Vec<Put> = lanes.iter().map(|l| l.put.clone()).collect();
    let places = puts.iter().enumerate().filter_map(|(i, put)| match put {
        Put::Project(Some(id)) => Some((id, i)),
        _ => None,
    });
    let places: HashMap<&Id, usize> = places.collect();
    let week = time::week_start(ask.today, ask.first);
    sorted_into(ws, ask, held, &mut lanes, |task, done| match (ask.sort, done) {
        (Sort::Priority | Sort::Project, Some(_)) => None,
        (Sort::Priority, None) => Some(task.priority as usize),
        (Sort::Project, None) => Some(task.project.as_ref().and_then(|id| places.get(id)).copied().unwrap_or(0)),
        (_, Some(done)) => (time::local(done).date() >= week).then_some(State::ALL.len()),
        (_, None) => Some(task.state() as usize),
    });
    lanes
}

/// Whether a task cannot wait: it is late, planned for today, or due within two
/// days.
pub fn is_soon(task: &Task, today: Date) -> bool {
    task.start.is_some_and(|d| d <= today) || is_due_soon(task, today)
}

pub fn is_due_soon(task: &Task, today: Date) -> bool {
    task.due.is_some_and(|d| d <= time::add_days(today, 2))
}

/// "Today", a weekday within a week, or the full date.
fn day_name(date: Date, today: Date) -> String {
    let days = today.until(date).map_or(0, |span| span.get_days());
    match days {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        -6..=7 => date.strftime("%A").to_string(),
        _ => full(date, today),
    }
}

fn full(date: Date, today: Date) -> String {
    let format = if date.year() == today.year() { "%A %-d %B" } else { "%A %-d %B %Y" };
    date.strftime(format).to_string()
}

fn day_note(date: Date) -> String {
    date.strftime("%-d %B").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::fsx::scratch;
    use core_model::store::Writer;
    use jiff::civil::date;

    const TODAY: Date = date(2026, 12, 24);

    fn workspace(name: &str) -> Workspace {
        Workspace::open(&scratch(name), Writer::inline()).unwrap()
    }

    fn add(ws: &mut Workspace, title: &str, change: impl FnOnce(&mut Task)) -> Id {
        let mut task = Task::new(title);
        change(&mut task);
        ws.put("Add", task)
    }

    fn ask(view: TaskView, sort: Sort) -> Ask {
        Ask {
            view,
            sort,
            filter: Filter::default(),
            today: TODAY,
            first: Weekday::Monday,
            finished: false,
            plain: false,
            events: Arc::default(),
        }
    }

    /// The list as text: names of groups end with a colon.
    fn read(ws: &Workspace, ask: &Ask) -> Vec<String> {
        let held = HashMap::new();
        lines(ws, ask, &held)
            .iter()
            .map(|line| match line {
                Line::Head(head) => format!("{}:", head.text),
                Line::Task { id, .. } => ws.tasks.get(id).unwrap().title.clone(),
                Line::Event { at, .. } => ask.events[*at].title.clone(),
            })
            .collect()
    }

    #[test]
    fn today_starts_with_what_is_late_or_left() {
        let mut ws = workspace("group-today");
        add(&mut ws, "due", |t| t.due = Some(TODAY));
        add(&mut ws, "late", |t| t.due = Some(date(2026, 12, 20)));
        add(&mut ws, "started", |t| (t.start, t.due) = (Some(date(2026, 12, 1)), Some(date(2027, 1, 9))));
        add(&mut ws, "soon", |t| t.due = Some(date(2026, 12, 25)));
        assert_eq!(
            read(&ws, &ask(TaskView::Today, Sort::Date)),
            ["Late:", "late", "Carried over:", "started", "Today:", "due"]
        );
    }

    #[test]
    fn upcoming_goes_by_day_for_a_week_and_then_says_later() {
        let mut ws = workspace("group-upcoming");
        for (title, day) in [("a", 25), ("b", 26), ("c", 31)] {
            add(&mut ws, title, |t| t.due = Some(date(2026, 12, day)));
        }
        add(&mut ws, "d", |t| t.due = Some(date(2027, 1, 1)));
        add(&mut ws, "e", |t| t.start = Some(date(2027, 3, 1)));
        let shown = read(&ws, &ask(TaskView::Upcoming, Sort::Date));
        assert_eq!(shown, ["Tomorrow:", "a", "Saturday:", "b", "Thursday:", "c", "Later:", "d", "e"]);
    }

    #[test]
    fn all_can_go_by_project_and_a_missing_project_counts_as_none() {
        let mut ws = workspace("group-project");
        let garden = ws.put("Add", Project::new("Garden", Tint::Green));
        let attic = ws.put("Add", Project::new("attic", Tint::Red));
        add(&mut ws, "seeds", |t| t.project = Some(garden));
        add(&mut ws, "boxes", |t| t.project = Some(attic));
        add(&mut ws, "orphan", |t| t.project = Id::parse("p_gone"));
        add(&mut ws, "free", |_| {});
        let shown = read(&ws, &ask(TaskView::All, Sort::Project));
        assert_eq!(shown, ["attic:", "boxes", "Garden:", "seeds", "No project:", "orphan", "free"]);
    }

    #[test]
    fn all_can_go_by_priority_or_by_nothing() {
        let mut ws = workspace("group-priority");
        add(&mut ws, "pear", |t| t.priority = Priority::Low);
        add(&mut ws, "Apple", |t| t.priority = Priority::High);
        add(&mut ws, "fig", |_| {});
        let by = |sort| read(&ws, &ask(TaskView::All, sort));
        assert_eq!(by(Sort::Priority), ["High:", "Apple", "Low:", "pear", "No priority:", "fig"]);
        assert_eq!(by(Sort::None), ["Apple", "pear", "fig"]);
        assert_eq!(by(Sort::Date), ["No day:", "Apple", "pear", "fig"]);
    }

    #[test]
    fn a_project_folds_its_completed_tasks_at_the_end() {
        let mut ws = workspace("group-finished");
        let garden = ws.put("Add", Project::new("Garden", Tint::Green));
        add(&mut ws, "open", |t| t.project = Some(garden.clone()));
        add(&mut ws, "done", |t| (t.project, t.done) = (Some(garden.clone()), Some(time::now())));
        let mut ask = ask(TaskView::Project(garden), Sort::Date);
        assert_eq!(read(&ws, &ask), ["No day:", "open", "Done:"]);
        ask.finished = true;
        assert_eq!(read(&ws, &ask), ["No day:", "open", "Done:", "done"]);
        ask.plain = true;
        assert_eq!(read(&ws, &ask), ["open", "Done:", "done"]);
    }

    fn at(day: Date, hour: i8) -> Timestamp {
        time::local_zone().to_zoned_datetime(day.at(hour, 0, 0, 0)).unwrap().timestamp()
    }

    #[test]
    fn today_ends_with_what_was_done_on_this_day() {
        let mut ws = workspace("group-done-today");
        add(&mut ws, "open", |t| t.due = Some(TODAY));
        add(&mut ws, "early", |t| t.done = Some(at(TODAY, 8)));
        add(&mut ws, "noon", |t| t.done = Some(at(TODAY, 12)));
        add(&mut ws, "before", |t| (t.due, t.done) = (Some(TODAY), Some(at(date(2026, 12, 23), 20))));
        let mut ask = ask(TaskView::Today, Sort::Date);
        let folded = lines(&ws, &ask, &HashMap::new());
        let Some(Line::Head(head)) = folded.last() else { panic!("no fold") };
        assert_eq!((head.text.as_str(), head.note.as_str(), head.fold), ("Done today", "2", Some(false)));
        ask.finished = true;
        assert_eq!(read(&ws, &ask), ["Today:", "open", "Done today:", "noon", "early"]);
        ask.today = date(2026, 12, 25);
        assert_eq!(read(&ws, &ask), ["Late:", "open"]);
    }

    #[test]
    fn a_held_task_stays_where_it_was() {
        let mut ws = workspace("group-held");
        let first = add(&mut ws, "first", |t| t.due = Some(TODAY));
        add(&mut ws, "second", |t| t.due = Some(TODAY));
        ws.change::<Task>("Complete", &first, |t| t.done = Some(at(TODAY, 9)));
        let ask = ask(TaskView::Today, Sort::Date);
        assert_eq!(read(&ws, &ask), ["Today:", "second", "Done today:"]);
        let held = HashMap::from([(first.clone(), None)]);
        assert_eq!(lines(&ws, &ask, &held)[1].task(), Some(&first));
    }

    #[test]
    fn the_groups_move_on_at_midnight() {
        let mut ws = workspace("group-midnight");
        add(&mut ws, "today", |t| t.due = Some(TODAY));
        add(&mut ws, "tomorrow", |t| t.due = Some(date(2026, 12, 25)));
        let mut ask = ask(TaskView::Today, Sort::Date);
        assert_eq!(read(&ws, &ask), ["Today:", "today"]);
        ask.today = date(2026, 12, 25);
        assert_eq!(read(&ws, &ask), ["Late:", "today", "Today:", "tomorrow"]);
    }

    #[test]
    fn an_order_from_before_is_still_known() {
        let mut ws = workspace("group-sort");
        let project = TaskView::Project(Id::new("p"));
        ws.set_state("sort_tasks", serde_json::json!("Priority"));
        ws.set_state("sort_project_tasks", serde_json::json!("Title"));
        assert_eq!(Sort::load(&ws, &TaskView::All), Sort::Priority);
        assert_eq!(Sort::load(&ws, &project), Sort::Date, "there is no order by title any more");
        assert!(!Sort::Project.is_offered(&project) && !Sort::Priority.is_offered(&TaskView::Today));
    }
}
