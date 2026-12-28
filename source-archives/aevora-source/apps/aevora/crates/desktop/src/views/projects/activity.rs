//! What happened in a project. It is read from the things themselves and from
//! what agents did, and not kept anywhere.

use crate::parts::named;
use crate::shell::Shell;
use bridge::activity::{self, Activity};
use core_model::history::Author;
use core_model::{Id, Ref, RefKind, Workspace, time};
use jiff::Timestamp;
use jiff::civil::Date;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    You,
    Agent,
    /// A task was done.
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Happened {
    pub at: Timestamp,
    pub who: Who,
    pub text: String,
    pub target: Ref,
}

/// The last change of the text of a page.
type Last = Option<(Author, Timestamp)>;

/// Keeps what was read until something changed.
#[derive(Default)]
pub struct History {
    made_for: Option<(PathBuf, u64, Id, Option<Timestamp>)>,
    pub list: Vec<Happened>,
    pages: HashMap<Id, (u64, Last)>,
    log: Vec<Activity>,
}

impl History {
    pub fn refresh(&mut self, shell: &Shell, project: &Id) {
        let ws = &shell.ws;
        let wanted = (ws.root().to_path_buf(), ws.generation(), project.clone(), shell.agents_news);
        if self.made_for.as_ref() == Some(&wanted) {
            return;
        }
        let is_known = |made: &(PathBuf, u64, Id, Option<Timestamp>)| (&made.0, made.3) == (&wanted.0, wanted.3);
        if !self.made_for.as_ref().is_some_and(is_known) {
            self.log = activity::recent(ws.root(), usize::MAX);
        }
        self.made_for = Some(wanted);
        for page in ws.pages.iter().filter(|page| page.project.as_ref() == Some(project)) {
            if self.pages.get(&page.id).is_none_or(|(rev, _)| *rev != page.rev) {
                let last = ws.pages.versions(&page.id, &ws.writer).into_iter().next();
                self.pages.insert(page.id.clone(), (page.rev, last.map(|version| (version.by, version.at))));
            }
        }
        let last = |id: &Id| self.pages.get(id).and_then(|(_, last)| last.clone());
        self.list = read(ws, project, &self.log, last);
    }
}

fn read(ws: &Workspace, project: &Id, log: &[Activity], last: impl Fn(&Id) -> Last) -> Vec<Happened> {
    let is_here = |of: &Option<Id>| of.as_ref() == Some(project);
    let mut list = Vec::new();
    for task in ws.tasks.items().iter().filter(|task| is_here(&task.project)) {
        if let Some(at) = task.done {
            let target = Ref::new(RefKind::Task, task.id.clone());
            list.push(Happened { at, who: Who::Done, text: format!("Done: {}", named(&task.title)), target });
        }
    }
    for page in ws.pages.iter().filter(|page| is_here(&page.project)) {
        let target = Ref::new(page.shelf.kind(), page.id.clone());
        let title = page.journal.map_or(named(&page.title).into(), |day| crate::views::long_day(day, time::today()));
        let last = last(&page.id).filter(|(_, at)| *at >= page.created);
        thing(&mut list, &target, &title, page.created, page.updated, last);
    }
    for board in ws.boards.list().iter().filter(|board| is_here(&board.info.project)) {
        let info = &board.info;
        let (target, title) = (Ref::new(RefKind::Canvas, info.id.clone()), named(&info.title));
        // Only a step that changed something can be taken back.
        for entry in log.iter().filter(|e| e.ok && e.tx.is_some() && e.canvas.as_ref() == Some(&info.id)) {
            list.push(Happened { text: by_agent(entry, title), ..step(entry.at, Who::Agent, &target) });
        }
        thing(&mut list, &target, title, info.created, info.updated, None);
    }
    list.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| (a.who == Who::You).cmp(&(b.who == Who::You))));
    once_a_day(list)
}

fn step(at: Timestamp, who: Who, target: &Ref) -> Happened {
    Happened { at, who, text: String::new(), target: target.clone() }
}

/// A page or a canvas was made, and maybe changed on a later day.
fn thing(list: &mut Vec<Happened>, target: &Ref, title: &str, made: Timestamp, changed: Timestamp, last: Last) {
    let agent = last.and_then(|(by, at)| match by {
        Author::Agent(name) => Some((name, at)),
        _ => None,
    });
    if let Some((name, at)) = agent {
        list.push(Happened { text: format!("{name} changed {title}"), ..step(at, Who::Agent, target) });
    }
    if day_of(changed) != day_of(made) {
        list.push(Happened { text: format!("Changed {title}"), ..step(changed, Who::You, target) });
    }
    list.push(Happened { text: format!("Added {title}"), ..step(made, Who::You, target) });
}

/// "Vouy added 3 objects to Studio wall".
fn by_agent(entry: &Activity, title: &str) -> String {
    let mut letters = entry.summary.chars();
    let what: String = letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default();
    let beside = match what.split(' ').next() {
        Some("added") if !what.contains("changed") && !what.contains("removed") => "to",
        Some("removed") => "from",
        _ => "in",
    };
    if what.starts_with("created") {
        format!("{} added {title}", entry.agent)
    } else {
        format!("{} {what} {beside} {title}", entry.agent)
    }
}

fn day_of(at: Timestamp) -> Date {
    time::local(at).date()
}

/// The same thing stands there once for a day, with the last that happened to it.
/// What an agent did goes before a change that nobody is named for.
fn once_a_day(list: Vec<Happened>) -> Vec<Happened> {
    let agents: HashSet<(Id, Date)> =
        list.iter().filter(|h| h.who == Who::Agent).map(|h| (h.target.id.clone(), day_of(h.at))).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for one in list {
        let key = (one.target.id.clone(), day_of(one.at));
        if (one.who == Who::You && agents.contains(&key)) || !seen.insert(key) {
            continue;
        }
        out.push(one);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::canvas::Info;
    use core_model::pages::Shelf;
    use core_model::projects::{Project, Tint};
    use core_model::tasks::Task;

    #[test]
    fn the_same_thing_is_there_once_a_day_and_an_agent_is_named() {
        let dir = core_model::fsx::scratch("project-activity");
        let mut ws = Workspace::open(&dir, core_model::store::Writer::inline()).unwrap();
        let ago = |hours: i64| time::now().checked_sub(jiff::Span::new().hours(hours)).unwrap();
        let project = ws.put("Add", Project::new("Cards", Tint::Pink));
        let here = Some(project.clone());
        ws.put("Add", Task { done: Some(ago(50)), project: here.clone(), ..Task::new("Draw the hare") });
        ws.put("Add", Task { done: Some(ago(1)), ..Task::new("Something else") });
        ws.put("Add", Task { project: here.clone(), ..Task::new("Still open") });
        let page = ws.pages.create(Shelf::Notes, "", "Print notes", "Paper.\n");
        ws.pages.edit(&page, |page| (page.project, page.created) = (here.clone(), ago(100)));
        let wall = Info { project: here, created: ago(200), updated: ago(74), ..Info::new("Studio wall") };
        let wall = ws.boards.create(wall);
        ws.save_and_wait().unwrap();
        let act = |hours, tx: bool, summary: &str| Activity {
            at: ago(hours),
            agent: "Vouy".into(),
            grant: None,
            tool: "change_canvas".into(),
            canvas: Some(wall.clone()),
            summary: summary.into(),
            ok: true,
            tx: tx.then(|| Id::new("x")),
        };
        let log =
            [act(74, true, "Added 3 objects"), act(74, true, "Added 1 object"), act(73, false, "Read the canvas")];
        let list = read(&ws, &project, &log, |_| None);
        let texts: Vec<&str> = list.iter().map(|one| one.text.as_str()).collect();
        assert_eq!(texts.iter().filter(|t| t.starts_with("Vouy added") && t.ends_with("to Studio wall")).count(), 1);
        assert_eq!(texts[0], "Changed Print notes");
        assert_eq!(texts[1], "Done: Draw the hare");
        assert_eq!(texts.iter().filter(|t| t.contains("Print notes")).count(), 2, "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains("Something") || t.contains("open") || t.contains("read")));
        assert!(list.is_sorted_by(|a, b| a.at >= b.at));
        let list = read(&ws, &project, &[], |id| (*id == page).then(|| (Author::Agent("Vouy".into()), time::now())));
        assert_eq!((list[0].text.as_str(), list[0].who), ("Vouy changed Print notes", Who::Agent));
    }

    #[test]
    fn what_an_agent_did_reads_as_a_sentence() {
        let say = |summary: &str| {
            let entry = Activity {
                at: time::now(),
                agent: "Vouy".into(),
                grant: None,
                tool: String::new(),
                canvas: None,
                summary: summary.into(),
                ok: true,
                tx: None,
            };
            by_agent(&entry, "Studio wall")
        };
        assert_eq!(say("Added 3 objects"), "Vouy added 3 objects to Studio wall");
        assert_eq!(say("Added 1 object, changed 2 objects"), "Vouy added 1 object, changed 2 objects in Studio wall");
        assert_eq!(say("Removed 1 object"), "Vouy removed 1 object from Studio wall");
        assert_eq!(say("Created the canvas \"Studio wall\""), "Vouy added Studio wall");
    }
}
