//! What stands on the page of a day, and in which order.

use core_model::Id;
use core_model::tasks::{Task, TaskView};
use core_model::time;
use jiff::civil::Date;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Late,
    Day,
    Evening,
    /// Only the last day is this one.
    Due,
    Project(Option<Id>),
    /// What was left open on a day that is over.
    Open,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub kind: Kind,
    pub tasks: Vec<Id>,
}

pub struct Look<'a> {
    pub day: Date,
    pub today: Date,
    /// The projects in their order, when the tasks stand by project.
    pub projects: Option<Vec<Id>>,
    pub done: bool,
    /// Tasks that were just ticked and keep their place.
    pub held: &'a [Id],
}

impl Look<'_> {
    fn kind(&self, task: &Task) -> Option<Kind> {
        let (day, today) = (self.day, self.today);
        if task.is_done() && !self.held.contains(&task.id) {
            let done = task.done.map(|at| time::local(at).date());
            let ahead = day > today && task.start == Some(day);
            return (self.done && (done == Some(day) || ahead)).then_some(Kind::Done);
        }
        let open = Task { done: None, ..task.clone() };
        let kind = if day == today {
            match () {
                _ if !TaskView::Today.holds(&open, today) => return None,
                _ if open.is_late(today) => return Some(Kind::Late),
                _ if open.is_evening(today) => Kind::Evening,
                _ => Kind::Day,
            }
        } else {
            match () {
                _ if open.is_someday() => return None,
                _ if day < today && (open.start == Some(day) || open.due == Some(day)) => Kind::Open,
                _ if day < today => return None,
                _ if open.is_evening(day) => Kind::Evening,
                _ if open.start == Some(day) => Kind::Day,
                _ if open.due == Some(day) => Kind::Due,
                _ => return None,
            }
        };
        let Some(projects) = &self.projects else { return Some(kind) };
        Some(Kind::Project(task.project.clone().filter(|id| projects.contains(id))))
    }

    /// Where a group stands. What was done comes first on a day that is over.
    fn place(&self, kind: &Kind) -> usize {
        match kind {
            Kind::Done if self.day < self.today => 0,
            Kind::Late => 1,
            Kind::Day => 2,
            Kind::Evening => 3,
            Kind::Due => 4,
            Kind::Open => 5,
            Kind::Project(id) => {
                let known = |id| self.projects.iter().flatten().position(|p| p == id);
                6 + id.as_ref().and_then(known).unwrap_or(9_999)
            }
            Kind::Done => usize::MAX,
        }
    }

    pub fn groups(&self, tasks: &[Task]) -> Vec<Group> {
        let mut found: Vec<(Kind, &Task)> = tasks.iter().filter_map(|t| Some((self.kind(t)?, t))).collect();
        found.sort_by(|(ka, a), (kb, b)| {
            let key = |kind: &Kind, t: &Task| {
                let hour = t.at().filter(|_| t.start == Some(self.day));
                let done = t.done.filter(|_| *kind == Kind::Done);
                let late = t.day().filter(|_| *kind == Kind::Late);
                (self.place(kind), done, late, hour.is_none(), hour, std::cmp::Reverse(t.priority), t.created)
            };
            key(ka, a).cmp(&key(kb, b)).then_with(|| a.id.cmp(&b.id))
        });
        let mut out: Vec<Group> = Vec::new();
        for (kind, task) in found {
            match out.last_mut().filter(|group| group.kind == kind) {
                Some(group) => group.tasks.push(task.id.clone()),
                None => out.push(Group { kind, tasks: vec![task.id.clone()] }),
            }
        }
        out
    }
}

/// "3 h 25 min", as it stands in a sentence.
pub fn minutes_text(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::tasks::Priority;
    use jiff::civil::{date, time as clock};

    const TODAY: Date = date(2026, 11, 18);

    fn task(title: &str, change: impl FnOnce(&mut Task)) -> Task {
        let mut task = Task::new(title);
        change(&mut task);
        task
    }

    fn shown(tasks: &[Task], look: &Look) -> Vec<(Kind, Vec<String>)> {
        let title = |id: &Id| tasks.iter().find(|t| t.id == *id).unwrap().title.clone();
        look.groups(tasks).into_iter().map(|g| (g.kind, g.tasks.iter().map(title).collect())).collect()
    }

    fn look(day: Date) -> Look<'static> {
        Look { day, today: TODAY, projects: None, done: true, held: &[] }
    }

    fn some() -> Vec<Task> {
        let (yesterday, tomorrow) = (time::add_days(TODAY, -1), time::add_days(TODAY, 1));
        let mut all = vec![
            task("Plain", |t| t.plan(Some(TODAY), None)),
            task("Urgent", |t| {
                t.plan(Some(TODAY), None);
                t.priority = Priority::High;
            }),
            task("At two", |t| t.plan(Some(TODAY), Some(clock(14, 0, 0, 0)))),
            task("At nine", |t| t.plan(Some(TODAY), Some(clock(9, 0, 0, 0)))),
            task("At seven", |t| t.plan(Some(TODAY), Some(clock(19, 0, 0, 0)))),
            task("After dinner", |t| t.plan_evening(TODAY)),
            task("Late", |t| t.due = Some(yesterday)),
            task("Late but planned", |t| {
                t.due = Some(yesterday);
                t.plan(Some(TODAY), None);
            }),
            task("Left over", |t| t.plan(Some(yesterday), Some(clock(8, 0, 0, 0)))),
            task("Tomorrow", |t| t.plan(Some(tomorrow), None)),
            task("Due tomorrow", |t| t.due = Some(tomorrow)),
            task("One day", |t| t.set_someday(true)),
            task("No day", |_| {}),
        ];
        for (i, task) in all.iter_mut().enumerate() {
            task.created = jiff::Timestamp::from_second(i as i64).unwrap();
        }
        all
    }

    #[test]
    fn today_has_its_groups_in_their_order() {
        let all = some();
        let found = shown(&all, &look(TODAY));
        let kinds: Vec<Kind> = found.iter().map(|g| g.0.clone()).collect();
        assert_eq!(kinds, [Kind::Late, Kind::Day, Kind::Evening]);
        assert_eq!(found[0].1, ["Late"]);
        // The hour of a day that is over says nothing about today.
        assert_eq!(found[1].1, ["At nine", "At two", "Urgent", "Plain", "Late but planned", "Left over"]);
        assert_eq!(found[2].1, ["At seven", "After dinner"]);
    }

    #[test]
    fn another_day_shows_what_is_planned_and_due_then() {
        let all = some();
        let found = shown(&all, &look(time::add_days(TODAY, 1)));
        assert_eq!(found, [(Kind::Day, vec!["Tomorrow".into()]), (Kind::Due, vec!["Due tomorrow".into()])]);
        let found = shown(&all, &look(time::add_days(TODAY, -1)));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, Kind::Open);
        assert_eq!(found[0].1, ["Left over", "Late", "Late but planned"]);
    }

    #[test]
    fn a_ticked_task_keeps_its_place_while_it_is_held() {
        let mut all = some();
        let noon = time::local_zone().to_zoned_datetime(TODAY.at(12, 0, 0, 0)).unwrap().timestamp();
        all[1].done = Some(noon);
        let held = [all[1].id.clone()];
        let before = Look { held: &held, ..look(TODAY) };
        assert!(shown(&all, &before)[1].1.contains(&"Urgent".to_string()));
        assert_eq!(shown(&all, &look(TODAY)).last().unwrap(), &(Kind::Done, vec!["Urgent".into()]));
        assert_eq!(shown(&all, &Look { done: false, ..look(TODAY) }).len(), 3);
    }

    #[test]
    fn projects_stand_in_the_order_of_the_sidebar() {
        let (a, b) = (Id::new("p"), Id::new("p"));
        let mut all = some();
        (all[0].project, all[1].project) = (Some(b.clone()), Some(a.clone()));
        let found = shown(&all, &Look { projects: Some(vec![a.clone(), b.clone()]), ..look(TODAY) });
        let kinds: Vec<Kind> = found.into_iter().map(|g| g.0).collect();
        assert_eq!(kinds, [Kind::Late, Kind::Project(Some(a)), Kind::Project(Some(b)), Kind::Project(None)]);
    }

    #[test]
    fn minutes_are_written_out() {
        let texts = [5, 60, 205].map(minutes_text);
        assert_eq!(texts, ["5 min", "1 h", "3 h 25 min"]);
    }
}
