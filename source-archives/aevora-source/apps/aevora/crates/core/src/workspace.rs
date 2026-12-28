use crate::calendar::Event;
use crate::canvas::{Boards, Kind, Node};
use crate::pages::{Found, Pages, Rescan, Shelf};
use crate::projects::Project;
use crate::store::{Collection, Job, List, Notice, Outcome, Record, Writer};
use crate::tasks::{Origin, Task};
use crate::trash::{Entry, Payload, Trash, restore_path};
use crate::{Actor, Id, Ref, RefKind, fsx, time};
use jiff::Timestamp;
use jiff::civil::Date;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

pub const FORMAT: &str = "aevora-workspace";
const VERSION: u64 = 1;
const SAVE_AFTER: Duration = Duration::from_millis(600);
const RETRY_AFTER: Duration = Duration::from_secs(8);
const MAX_UNDO: usize = 200;
const DAILY_BACKUPS: usize = 7;

#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    /// Another process has the workspace open.
    Busy,
    Newer(u64),
    Failed(String),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::Busy => write!(f, "This workspace is already open in another {} window.", crate::brand::NAME),
            OpenError::Newer(version) => {
                write!(f, "This workspace was made by a newer version of {} (format {version}).", crate::brand::NAME)
            }
            OpenError::Failed(problem) => write!(f, "Could not open the workspace: {problem}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// A record kept in one of the workspace's JSON files.
pub trait Stored: Record + PartialEq {
    const KIND: RefKind;
    fn all(ws: &Workspace) -> &Collection<Self>;
    fn all_mut(ws: &mut Workspace) -> &mut Collection<Self>;
    fn stamp(&mut self, rev: u64, at: Timestamp);
    fn rev(&self) -> u64;
    fn title(&self) -> &str;
    fn wrap(self) -> Item;
}

macro_rules! stored {
    ($type:ident, $field:ident, $title:ident) => {
        impl Stored for $type {
            const KIND: RefKind = RefKind::$type;
            fn all(ws: &Workspace) -> &Collection<Self> {
                &ws.$field
            }
            fn all_mut(ws: &mut Workspace) -> &mut Collection<Self> {
                &mut ws.$field
            }
            fn stamp(&mut self, rev: u64, at: Timestamp) {
                (self.rev, self.updated) = (rev, at);
            }
            fn rev(&self) -> u64 {
                self.rev
            }
            fn title(&self) -> &str {
                &self.$title
            }
            fn wrap(self) -> Item {
                Item::$type(Box::new(self))
            }
        }
    };
}

stored!(Task, tasks, title);
stored!(Project, projects, name);
stored!(Event, events, title);

/// Any kind of record, for steps that change several at once.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Task(Box<Task>),
    Project(Box<Project>),
    Event(Box<Event>),
}

impl Item {
    pub fn reference(&self) -> Ref {
        match self {
            Item::Task(t) => Ref::new(RefKind::Task, t.id.clone()),
            Item::Project(p) => Ref::new(RefKind::Project, p.id.clone()),
            Item::Event(e) => Ref::new(RefKind::Event, e.id.clone()),
        }
    }

    fn title(&self) -> &str {
        match self {
            Item::Task(t) => &t.title,
            Item::Project(p) => &p.name,
            Item::Event(e) => &e.title,
        }
    }

    fn project(&self) -> Option<&Id> {
        match self {
            Item::Task(t) => t.project.as_ref(),
            Item::Event(e) => e.project.as_ref(),
            Item::Project(_) => None,
        }
    }

    fn rev(&self) -> u64 {
        match self {
            Item::Task(t) => t.rev,
            Item::Project(p) => p.rev,
            Item::Event(e) => e.rev,
        }
    }

    fn to_value(&self) -> Value {
        match self {
            Item::Task(t) => serde_json::to_value(t),
            Item::Project(p) => serde_json::to_value(p),
            Item::Event(e) => serde_json::to_value(e),
        }
        .unwrap_or_default()
    }

    fn from_value(kind: RefKind, value: Value) -> Option<Self> {
        match kind {
            RefKind::Task => serde_json::from_value(value).ok().map(Item::Task),
            RefKind::Project => serde_json::from_value(value).ok().map(Item::Project),
            RefKind::Event => serde_json::from_value(value).ok().map(Item::Event),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Step {
    number: u64,
    at: Timestamp,
    label: String,
    changes: Vec<(Option<Item>, Option<Item>)>,
    deleted: Vec<Ref>,
    entries: Vec<Id>,
    /// The canvas and its step that belong to this one.
    with: Option<(Id, Id)>,
    /// It brought `deleted` back from the trash.
    back: bool,
    by_agent: bool,
    /// It cannot be taken back, which is said once.
    lasts: bool,
    mark: Option<Mark>,
}

/// The icon and the pin of a page, before and after.
struct Mark {
    page: Id,
    icon: (Option<String>, Option<String>),
    pinned: (bool, bool),
}

impl Step {
    fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), at: time::now(), ..Self::default() }
    }

    /// The title of the one thing it changed, when the label does not say it.
    fn said(&self) -> String {
        match self.changes.as_slice() {
            [(before, after)] if self.deleted.is_empty() => {
                let title = after.as_ref().or(before.as_ref()).map(Item::title).unwrap_or_default().trim();
                if title.is_empty() || self.label.contains(title) {
                    self.label.clone()
                } else {
                    format!("{} \"{title}\"", self.label)
                }
            }
            _ => self.label.clone(),
        }
    }
}

/// Everything in one folder on disk, open for changes by this process only.
pub struct Workspace {
    root: PathBuf,
    _lock: File,
    pub writer: Writer,
    pub pages: Pages,
    pub tasks: Collection<Task>,
    pub projects: Collection<Project>,
    pub events: Collection<Event>,
    pub boards: Boards,
    pub trash: Trash,
    pub index: crate::search::Index,
    pub notices: Vec<Notice>,
    state: Map<String, Value>,
    state_dirty: bool,
    undo: Vec<Step>,
    steps: u64,
    redo: Vec<Step>,
    generation: u64,
    dirty_since: Option<Instant>,
    /// Files whose last save failed, with the reason.
    failing: BTreeMap<PathBuf, String>,
    failed_at: Option<Instant>,
    /// The person knows that versions of pages cannot be saved.
    history_failed: bool,
    rescan: Option<Receiver<Vec<Found>>>,
    backed_up: Option<Date>,
}

impl Workspace {
    pub fn open(root: &Path, writer: Writer) -> Result<Self, OpenError> {
        let failed = |e: std::io::Error| OpenError::Failed(e.to_string());
        fsx::create_private_dir(root).map_err(failed)?;
        let root = root.canonicalize().map_err(failed)?;
        let hidden = root.join(hidden_dir());
        fsx::create_private_dir(&hidden).map_err(failed)?;
        let lock = fsx::open_lock(&hidden.join("lock")).map_err(failed)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(OpenError::Busy),
            Err(TryLockError::Error(error)) => return Err(failed(error)),
        }
        check_marker(&root)?;
        for shelf in Shelf::ALL {
            fsx::create_private_dir(&root.join(shelf.folder())).map_err(failed)?;
        }
        for name in ["canvases", "attachments"] {
            fsx::create_private_dir(&root.join(name)).map_err(failed)?;
        }
        fsx::remove_leftovers(&root);
        let mut notices = Vec::new();
        let backups = hidden.join("backups");
        let state = fs::read(hidden.join("state.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let mut this = Self {
            pages: Pages::load(&root, &writer, &mut notices),
            tasks: Collection::load(&root.join("tasks.json"), &backups, &mut notices),
            projects: Collection::load(&root.join("projects.json"), &backups, &mut notices),
            events: Collection::load(&root.join("calendar.json"), &backups, &mut notices),
            boards: Boards::load(&root.join("canvases"), &mut notices),
            trash: Trash::load(&hidden.join("trash"), &mut notices),
            index: Default::default(),
            root,
            _lock: lock,
            writer,
            notices,
            state: state.unwrap_or_default(),
            state_dirty: false,
            undo: Vec::new(),
            steps: 0,
            redo: Vec::new(),
            generation: 0,
            dirty_since: None,
            failing: BTreeMap::new(),
            failed_at: None,
            history_failed: false,
            rescan: None,
            backed_up: None,
        };
        for list in this.lists() {
            if let Some(stamp) = list.stamp() {
                this.writer.send(Job::Know { path: list.path().into(), stamp });
            }
        }
        this.finish_moves();
        this.erase_old();
        this.back_up_daily(time::today());
        Ok(this)
    }

    /// Projects come first, so that no task is on the disk before its project.
    fn lists(&self) -> [&dyn List; 3] {
        [&self.projects, &self.tasks, &self.events]
    }

    /// The three lists, and what is needed to work on them.
    fn lists_mut(&mut self) -> ([&mut dyn List; 3], &Writer, &mut Vec<Notice>) {
        ([&mut self.projects, &mut self.tasks, &mut self.events], &self.writer, &mut self.notices)
    }

    /// A crash can stop things on their way to the trash or back. Tasks and
    /// events then follow their project.
    fn finish_moves(&mut self) {
        let can_follow = self.is_writable(RefKind::Task) && self.is_writable(RefKind::Event);
        for entry in self.trash.entries().to_vec() {
            let is_back = self.is_back(&entry);
            if is_back {
                self.trash.take(&entry.id);
            }
            if entry.kind != RefKind::Project || !can_follow {
                continue;
            }
            if is_back {
                self.attach_project(&entry.item, &entry.members);
            } else if self.projects.get(&entry.item).is_none() {
                self.detach_project(&entry.item, &mut Step::default());
            }
        }
    }

    /// Whether something in the trash is also in its list, and nothing newer is
    /// in the trash. It was deleted or restored just before a crash.
    fn is_back(&self, entry: &Entry) -> bool {
        let Some(now) = self.current(&Ref::new(entry.kind, entry.item.clone())) else { return false };
        let old = entry.record.clone().and_then(|record| Item::from_value(entry.kind, record));
        old.is_some_and(|old| now.rev() >= old.rev() || changed_fields(&now, &old).is_empty())
    }

    /// The list for `kind`, when it is open for reading only.
    fn read_only(&self, kind: RefKind) -> Option<&dyn List> {
        let list: &dyn List = match kind {
            RefKind::Task => &self.tasks,
            RefKind::Project => &self.projects,
            RefKind::Event => &self.events,
            _ => return None,
        };
        Some(list).filter(|list| !list.is_writable())
    }

    pub fn is_writable(&self, kind: RefKind) -> bool {
        self.read_only(kind).is_none()
    }

    /// Like [`Self::is_writable`], and tells the person when it is not.
    fn may_change(&mut self, kind: RefKind) -> bool {
        let Some(list) = self.read_only(kind) else { return true };
        let name = list.path().file_name().unwrap_or_default().to_string_lossy();
        let told = Notice::warning(format!("{name} is open for reading only, so this was not changed."));
        if !self.notices.contains(&told) {
            self.notices.push(told);
        }
        false
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn attachments(&self) -> PathBuf {
        self.root.join("attachments")
    }

    pub fn hidden(&self) -> PathBuf {
        self.root.join(hidden_dir())
    }

    /// Goes up when a record or page changes. Canvases have their own `seq`.
    pub fn generation(&self) -> u64 {
        self.generation + self.pages.generation()
    }

    // Records

    pub fn get<T: Stored>(&self, id: &Id) -> Option<&T> {
        T::all(self).get(id)
    }

    /// Adds or replaces a record as one step that can be undone.
    pub fn put<T: Stored>(&mut self, label: &str, item: T) -> Id {
        let id = item.id().clone();
        self.put_all(label, vec![item.wrap()]);
        id
    }

    /// Changes one record in place. Returns false when it is gone or nothing
    /// changed.
    pub fn change<T: Stored>(&mut self, label: &str, id: &Id, change: impl FnOnce(&mut T)) -> bool {
        let Some(before) = T::all(self).get(id) else { return false };
        let mut after = before.clone();
        change(&mut after);
        if after == *before || after.id() != id {
            return false;
        }
        self.put_all(label, vec![after.wrap()])
    }

    /// Returns false when a list is open for reading only. Then nothing is
    /// changed.
    pub fn put_all(&mut self, label: &str, items: Vec<Item>) -> bool {
        if !items.iter().all(|item| self.may_change(item.reference().kind)) {
            return false;
        }
        let changes = items.into_iter().map(|item| (self.current(&item.reference()), Some(item))).collect();
        self.apply(Step { changes, ..Step::new(label) });
        true
    }

    /// Gives a page another icon and pin. Unlike its text this is a step here.
    pub fn mark_page(&mut self, label: &str, id: &Id, icon: Option<String>, pinned: bool) -> bool {
        let Some(page) = self.pages.get(id).filter(|p| p.icon != icon || p.pinned != pinned) else { return false };
        let mark = Mark { page: id.clone(), icon: (page.icon.clone(), icon), pinned: (page.pinned, pinned) };
        self.run_mark(Some(&mark), false);
        self.remember(Step { mark: Some(mark), ..Step::new(label) });
        true
    }

    /// Changes only what is still as the step left it.
    fn run_mark(&mut self, mark: Option<&Mark>, back: bool) {
        let Some(Mark { page, icon: (old, new), pinned: (off, on) }) = mark else { return };
        let ((from, to), (was, is)) = if back { ((new, old), (on, off)) } else { ((old, new), (off, on)) };
        let differs = |p: &crate::pages::Page| from != to && p.icon == *from || was != is && p.pinned == *was;
        if self.pages.get(page).is_some_and(differs) {
            self.pages.edit(page, |p| {
                if p.icon == *from {
                    p.icon.clone_from(to);
                }
                if p.pinned == *was {
                    p.pinned = *is;
                }
            });
        }
    }

    /// The page whose icon or pin the next step back or forward is about.
    pub fn marked_page(&self, redo: bool) -> Option<&Id> {
        let step = if redo { self.redo.last() } else { self.last_own().map(|at| &self.undo[at]) };
        step?.mark.as_ref().map(|mark| &mark.page)
    }

    fn current(&self, what: &Ref) -> Option<Item> {
        match what.kind {
            RefKind::Task => self.tasks.get(&what.id).cloned().map(Stored::wrap),
            RefKind::Project => self.projects.get(&what.id).cloned().map(Stored::wrap),
            RefKind::Event => self.events.get(&what.id).cloned().map(Stored::wrap),
            _ => None,
        }
    }

    fn set(&mut self, item: &Item) {
        fn store<T: Stored>(ws: &mut Workspace, item: &T) {
            let mut item = item.clone();
            let rev = T::all(ws).get(item.id()).map_or(0, T::rev).max(item.rev()) + 1;
            item.stamp(rev, time::now());
            T::all_mut(ws).put(item);
        }
        match item {
            Item::Task(t) => store(self, &**t),
            Item::Project(p) => store(self, &**p),
            Item::Event(e) => store(self, &**e),
        }
    }

    fn unset(&mut self, what: &Ref) {
        match what.kind {
            RefKind::Task => drop(self.tasks.take(&what.id)),
            RefKind::Project => drop(self.projects.take(&what.id)),
            RefKind::Event => drop(self.events.take(&what.id)),
            _ => {}
        }
    }

    fn apply(&mut self, step: Step) {
        self.run_changes(&step.changes, false);
        self.remember(step);
    }

    fn run_changes(&mut self, changes: &[(Option<Item>, Option<Item>)], back: bool) {
        for (before, after) in changes {
            let (from, to) = if back { (after, before) } else { (before, after) };
            match (to, from) {
                (Some(item), _) => self.set(item),
                (None, Some(item)) => self.unset(&item.reference()),
                (None, None) => {}
            }
        }
        self.generation += 1;
    }

    fn remember(&mut self, mut step: Step) {
        self.steps += 1;
        step.number = self.steps;
        self.redo.clear();
        self.undo.push(step);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
    }

    // Removing and bringing back

    /// Moves something to the trash. Tasks and events of a project stay and
    /// lose the project.
    pub fn remove(&mut self, what: &[Ref]) -> usize {
        let title = match what {
            [one] => self.title_of(one).unwrap_or_default(),
            _ => format!("{} items", what.len()),
        };
        let mut step = Step::new(format!("Delete {title}"));
        self.remove_into(what, &mut step);
        let count = step.deleted.len();
        if count > 0 {
            self.remember(step);
        }
        count
    }

    /// Takes out a record as if it had never been made. It does not go to the
    /// trash, and the steps that were only about it are forgotten.
    pub fn discard(&mut self, what: &Ref) {
        self.unset(what);
        let only = |step: &Step| {
            let mut items = step.changes.iter().flat_map(|(before, after)| before.iter().chain(after)).peekable();
            step.deleted.is_empty() && items.peek().is_some() && items.all(|item| item.reference() == *what)
        };
        self.undo.retain(|step| !only(step));
        self.redo.retain(|step| !only(step));
        self.generation += 1;
    }

    fn remove_into(&mut self, what: &[Ref], step: &mut Step) {
        if what.iter().any(|w| matches!(w.kind, RefKind::Note | RefKind::Document | RefKind::Canvas)) {
            self.save_files();
        }
        let places: Vec<Option<usize>> = what.iter().map(|w| self.projects.place(&w.id)).collect();
        for (target, place) in what.iter().zip(places) {
            if !self.may_remove(target) {
                continue;
            }
            let is_project = target.kind == RefKind::Project;
            let members = if is_project { self.detach_project(&target.id, step) } else { Vec::new() };
            let entry = match target.kind {
                RefKind::Note | RefKind::Document => self.pages.trash(&target.id, &mut self.trash, &self.writer),
                RefKind::Canvas => self.boards.trash(&target.id, &mut self.trash, &self.writer),
                RefKind::Task | RefKind::Event | RefKind::Project => self.current(target).map(|item| {
                    self.unset(target);
                    let payload = Payload::Record(item.to_value(), members, place);
                    self.trash.put(target.kind, target.id.clone(), item.title(), payload)
                }),
            };
            if let Some(entry) = entry {
                step.deleted.push(target.clone());
                step.entries.push(entry);
            }
        }
        self.trash.send(&self.writer);
        self.generation += 1;
    }

    /// The trash takes pages and canvases as they are on the disk, so what was
    /// just typed has to be there first.
    fn save_files(&mut self) {
        if self.pages.has_unsaved() || self.boards.has_unsaved() || !self.writer.is_idle() {
            self.pages.save(&self.writer);
            self.boards.save(&self.writer);
            self.writer.flush();
            self.collect();
        }
    }

    fn may_remove(&mut self, what: &Ref) -> bool {
        let kinds: &[RefKind] = match what.kind {
            RefKind::Project => &[RefKind::Project, RefKind::Task, RefKind::Event],
            _ => &[what.kind],
        };
        if !kinds.iter().all(|kind| self.may_change(*kind)) {
            return false;
        }
        let file = match what.kind {
            RefKind::Note | RefKind::Document => self.pages.get(&what.id).map(|p| p.path().to_path_buf()),
            RefKind::Canvas => Some(self.boards.dir().join(what.id.as_str())),
            _ => None,
        };
        if file.is_some_and(|file| self.failing.contains_key(&file)) {
            let title = self.title_of(what).unwrap_or_default();
            let text = format!("\"{title}\" has changes that could not be saved, so it was not deleted.");
            self.notices.push(Notice::warning(text));
            return false;
        }
        true
    }

    /// Takes tasks and events out of a project, and says which.
    fn detach_project(&mut self, project: &Id, step: &mut Step) -> Vec<Ref> {
        let mut changes = Vec::new();
        for task in self.tasks.items().iter().filter(|t| t.project.as_ref() == Some(project)) {
            let after = Task { project: None, ..task.clone() };
            changes.push((Some(task.clone().wrap()), Some(after.wrap())));
        }
        for event in self.events.items().iter().filter(|e| e.project.as_ref() == Some(project)) {
            let after = Event { project: None, ..event.clone() };
            changes.push((Some(event.clone().wrap()), Some(after.wrap())));
        }
        self.run_changes(&changes, false);
        let members = changes.iter().filter_map(|(before, _)| before.as_ref()).map(Item::reference).collect();
        step.changes.extend(changes);
        members
    }

    /// Puts things into a project, except those that have another one by now.
    fn attach_project(&mut self, project: &Id, members: &[Ref]) {
        for member in members {
            match self.current(member) {
                Some(Item::Task(t)) if t.project.is_none() => {
                    self.set(&Task { project: Some(project.clone()), ..*t }.wrap());
                }
                Some(Item::Event(e)) if e.project.is_none() => {
                    self.set(&Event { project: Some(project.clone()), ..*e }.wrap());
                }
                _ => {}
            }
        }
    }

    /// Brings something back from the trash. A task or event whose project is
    /// gone comes back without one. A project has its tasks and events again.
    pub fn restore(&mut self, entry: &Id) -> Option<Ref> {
        self.restore_all(std::slice::from_ref(entry)).pop()?
    }

    /// The same for several things in one step. Says what each one is now.
    pub fn restore_all(&mut self, entries: &[Id]) -> Vec<Option<Ref>> {
        let places = self.places_of(entries);
        let done: Vec<Option<Ref>> = entries.iter().map(|entry| self.restore_one(entry)).collect();
        self.put_in_places(places);
        let back = done.iter().zip(entries).filter_map(|(target, entry)| Some((target.clone()?, entry.clone())));
        let (deleted, entries): (Vec<Ref>, Vec<Id>) = back.unzip();
        let title = match deleted.as_slice() {
            [] => return done,
            [one] => self.title_of(one).unwrap_or_default(),
            many => format!("{} items", many.len()),
        };
        self.remember(Step { deleted, entries, back: true, ..Step::new(format!("Put back {title}")) });
        done
    }

    /// Where the projects among these stood, from the first one on.
    fn places_of(&self, entries: &[Id]) -> Vec<(usize, Id)> {
        let gone = self.trash.entries().iter().filter(|e| e.place.is_some() && self.projects.get(&e.item).is_none());
        let gone = gone.filter(|e| entries.contains(&e.id));
        let mut places: Vec<_> = gone.filter_map(|e| Some((e.place?, e.item.clone()))).collect();
        places.sort();
        places
    }

    fn put_in_places(&mut self, places: Vec<(usize, Id)>) {
        for (place, project) in places {
            self.projects.move_to(&project, place);
        }
    }

    fn restore_one(&mut self, entry: &Id) -> Option<Ref> {
        let members = self.trash.entries().iter().find(|e| e.id == *entry)?.members.clone();
        let target = self.bring_back(entry)?;
        self.attach_project(&target.id, &members);
        let project = self.current(&target).and_then(|item| item.project().cloned());
        if let Some(gone) = project.filter(|id| self.projects.get(id).is_none()) {
            self.detach_project(&gone, &mut Step::default());
        }
        Some(target)
    }

    /// Moves the things of `step` to the trash again. The other steps then mean
    /// what is in the trash now.
    fn remove_again(&mut self, step: &mut Step) -> bool {
        let (targets, old) = (std::mem::take(&mut step.deleted), std::mem::take(&mut step.entries));
        step.changes.clear();
        self.remove_into(&targets, step);
        if step.deleted.is_empty() {
            (step.deleted, step.entries) = (targets, old);
            return false;
        }
        for (target, new) in step.deleted.iter().zip(&step.entries) {
            let Some(at) = targets.iter().position(|t| t == target) else { continue };
            let steps = self.undo.iter_mut().chain(&mut self.redo);
            for entry in steps.flat_map(|step| &mut step.entries).filter(|e| **e == old[at]) {
                *entry = new.clone();
            }
        }
        true
    }

    fn bring_back(&mut self, entry: &Id) -> Option<Ref> {
        let found = self.trash.entries().iter().find(|e| e.id == *entry)?.clone();
        if !self.may_change(found.kind) {
            return None;
        }
        let target = match found.kind {
            RefKind::Note | RefKind::Document => {
                let place = self.put_back(&found)?;
                Ref::new(found.kind, self.pages.adopt(&place, &self.writer)?)
            }
            RefKind::Canvas => {
                self.put_back(&found)?;
                self.boards
                    .adopt(&found.item, &mut self.notices)
                    .then(|| Ref::new(RefKind::Canvas, found.item.clone()))?
            }
            _ => {
                let mut record = found.record.clone()?;
                let old = Ref::new(found.kind, found.item.clone());
                if self.current(&old).is_some() && !self.is_back(&found) {
                    // Another version is in the list, which stays as it is.
                    let prefix = old.id.as_str().split('_').next().unwrap_or("x");
                    record["id"] = Id::new(prefix).as_str().into();
                }
                let item = Item::from_value(found.kind, record)?;
                let target = item.reference();
                if self.current(&target).is_none() {
                    self.set(&item);
                }
                self.trash.take(entry)?;
                target
            }
        };
        self.generation += 1;
        Some(target)
    }

    /// Moves a file or folder out of the trash. When that fails it stays there.
    fn put_back(&mut self, found: &Entry) -> Option<PathBuf> {
        self.writer.flush();
        self.collect();
        if let Some(place) = self.trash.unmove(&found.id) {
            self.trash.take(&found.id);
            return Some(place);
        }
        let place = match found.kind {
            RefKind::Canvas => restore_path(&self.root, found, Path::exists)
                .filter(|p| p.file_name() == Some(found.item.as_str().as_ref()))?,
            _ => restore_path(&self.root, found, |p| !self.pages.path_is_free(p))?,
        };
        let moved = place
            .parent()
            .map_or(Ok(()), fsx::create_private_dir)
            .and_then(|()| fs::rename(self.trash.payload_path(&found.id), &place));
        if let Err(error) = moved {
            self.notices.push(Notice::error(format!("Could not move \"{}\" out of the trash: {error}", found.title)));
            return None;
        }
        self.trash.take(&found.id);
        Some(place)
    }

    /// Deletes something in the trash for good.
    pub fn erase(&mut self, entry: &Id) {
        let before = self.trash.entries().to_vec();
        self.trash.erase(&self.writer, entry);
        self.forget_versions(&before);
        self.forget(entry, true);
        self.generation += 1;
    }

    fn erase_old(&mut self) {
        let before = self.trash.entries().to_vec();
        for entry in self.trash.erase_old(&self.writer, time::now()) {
            self.forget(&entry, true);
        }
        self.forget_versions(&before);
    }

    /// Removes the history of pages that left the trash and are nowhere else.
    fn forget_versions(&mut self, before: &[Entry]) {
        let is_page = |e: &&Entry| Shelf::of(e.kind).is_some();
        for gone in before.iter().filter(is_page) {
            let is_here = self.trash.entries().iter().any(|e| e.id == gone.id || e.item == gone.item);
            if !is_here && self.pages.get(&gone.item).is_none() {
                self.pages.history.forget(&gone.item, &self.writer);
            }
        }
    }

    /// Something left the trash, so no step can bring it back any more.
    fn forget(&mut self, entry: &Id, erased: bool) {
        let mut gone = None;
        for step in self.undo.iter_mut().chain(&mut self.redo) {
            if let Some(at) = step.entries.iter().position(|e| e == entry) {
                step.entries.remove(at);
                gone = Some(step.deleted.remove(at));
            }
        }
        if let Some(gone) = gone.filter(|_| erased) {
            let is_gone = |item: &Item| item.reference() == gone || item.project() == Some(&gone.id);
            for step in &mut self.undo {
                step.changes.retain(|(before, after)| !before.iter().chain(after).any(is_gone));
                step.mark.take_if(|mark| mark.page == gone.id);
                while let Some(at) = step.deleted.iter().position(|what| *what == gone) {
                    step.deleted.remove(at);
                    step.entries.remove(at);
                }
            }
        }
        let is_left = |step: &Step| !step.entries.is_empty() || !step.changes.is_empty() || step.mark.is_some();
        self.undo.retain(|step| step.lasts || is_left(step));
        self.redo.retain(|step| !step.back || !step.entries.is_empty());
    }

    // Undo

    /// The last step that is not one of an agent.
    fn last_own(&self) -> Option<usize> {
        self.undo.iter().rposition(|step| !step.by_agent)
    }

    pub fn next_undo(&self) -> Option<&str> {
        self.last_own().map(|at| self.undo[at].label.as_str())
    }

    pub fn next_redo(&self) -> Option<&str> {
        self.redo.last().map(|s| s.label.as_str())
    }

    /// The number and the time of the step that [`Self::undo`] takes back.
    pub fn undo_step(&self) -> Option<(u64, Timestamp)> {
        self.last_own().map(|at| (self.undo[at].number, self.undo[at].at))
    }

    /// The number and the time of the step that [`Self::redo`] does again.
    pub fn redo_step(&self) -> Option<(u64, Timestamp)> {
        self.redo.last().map(|s| (s.number, s.at))
    }

    /// The steps after `number` were made by an agent, so [`Self::undo`] leaves
    /// them alone.
    pub fn made_by_agent(&mut self, number: u64) {
        self.undo.iter_mut().filter(|step| step.number > number).for_each(|step| step.by_agent = true);
    }

    /// Keeps in mind that `what` was done and cannot be taken back.
    pub fn lasts(&mut self, what: &str) {
        self.remember(Step { lasts: true, ..Step::new(what) });
    }

    /// What was done last, when it cannot be taken back. It is said once.
    pub fn take_lasting(&mut self) -> Option<String> {
        let at = self.last_own().filter(|at| self.undo[*at].lasts)?;
        Some(self.undo.remove(at).label)
    }

    /// Takes back the last change to tasks, events, projects or the last
    /// deletion, unless an agent made it. Text and canvases have their own undo.
    pub fn undo(&mut self) -> Option<String> {
        while let Some(at) = self.last_own().filter(|at| self.undo[*at].lasts || self.is_settled(&self.undo[*at])) {
            self.undo.remove(at);
        }
        self.undo_at(self.last_own()?)
    }

    fn undo_at(&mut self, at: usize) -> Option<String> {
        let is_last = at + 1 == self.undo.len();
        let mut step = self.undo.remove(at);
        if step.back {
            if !self.remove_again(&mut step) {
                // It may not be deleted now. What is gone is no step any more.
                if step.deleted.iter().any(|what| self.title_of(what).is_some()) {
                    self.undo.insert(at, step);
                }
                return None;
            }
        } else {
            let places = self.places_of(&step.entries);
            for entry in &step.entries {
                self.bring_back(entry);
            }
            self.put_in_places(places);
            if is_last {
                self.run_changes(&step.changes, true);
            } else {
                self.merge_changes(&step.changes, true);
            }
        }
        self.run_mark(step.mark.as_ref(), true);
        self.step_canvas(&step, false);
        let label = step.label.clone();
        self.redo.push(step);
        Some(label)
    }

    /// Like [`Self::run_changes`], after others came. What was changed since
    /// then stays as it is.
    fn merge_changes(&mut self, changes: &[(Option<Item>, Option<Item>)], back: bool) {
        for (before, after) in changes {
            let (from, to) = if back { (after, before) } else { (before, after) };
            let Some(what) = from.as_ref().or(to.as_ref()).map(Item::reference) else { continue };
            match (self.current(&what), from, to) {
                (Some(now), Some(from), Some(to)) => {
                    if let Some(item) = without_change(&now, to, from) {
                        self.set(&item);
                    }
                }
                (Some(now), Some(from), None) if changed_fields(&now, from).is_empty() => self.unset(&what),
                (None, None, Some(to)) => self.set(to),
                _ => {}
            }
        }
        self.generation += 1;
    }

    /// The number of the step that was made last, for [`Self::take_back`].
    pub fn last_step(&self) -> u64 {
        self.steps
    }

    pub fn can_take_back(&self, number: u64) -> bool {
        self.undo.iter().any(|step| step.number == number && !self.is_settled(step))
    }

    /// Whether everything that a step deleted was put back by hand.
    fn is_settled(&self, step: &Step) -> bool {
        let is_here = |entry: &Id| self.trash.entries().iter().any(|e| e.id == *entry);
        !step.back && !step.entries.is_empty() && !step.entries.iter().any(is_here)
    }

    /// Takes back one step, also when others came after it. What was changed
    /// since then stays as it is.
    pub fn take_back(&mut self, number: u64) -> Option<String> {
        let at = self.undo.iter().position(|s| s.number == number && !s.lasts)?;
        if self.is_settled(&self.undo[at]) {
            return None;
        }
        let is_last = at + 1 == self.undo.len();
        let label = self.undo_at(at);
        if !is_last {
            self.redo.clear();
        }
        label
    }

    pub fn redo(&mut self) -> Option<String> {
        let mut step = self.redo.pop()?;
        // Steps of agents may have come in between.
        let at = self.undo.partition_point(|s| s.number < step.number);
        if step.back {
            let entries = std::mem::take(&mut step.entries);
            let back = entries.into_iter().filter_map(|entry| Some((self.restore_one(&entry)?, entry)));
            (step.deleted, step.entries) = back.unzip();
        } else if !step.deleted.is_empty() {
            if !self.remove_again(&mut step) {
                return None;
            }
        } else if at == self.undo.len() {
            self.run_changes(&step.changes, false);
            self.run_mark(step.mark.as_ref(), false);
        } else {
            self.merge_changes(&step.changes, false);
        }
        self.step_canvas(&step, true);
        let label = step.label.clone();
        self.undo.insert(at, step);
        Some(label)
    }

    /// The step that was just undone or done again, with the name of the thing.
    pub fn said(&self, redone: bool) -> Option<String> {
        let step = if redone { self.undo.get(self.last_own()?) } else { self.redo.last() };
        step.map(Step::said)
    }

    /// Goes back or forward on the canvas too, when nothing came after the step there.
    fn step_canvas(&mut self, step: &Step, redo: bool) {
        let Some((canvas, tx)) = &step.with else { return };
        let Some(board) = self.boards.get_mut(canvas) else { return };
        let next = if redo { board.next_redo() } else { board.next_undo() };
        if next.is_none_or(|next| next.id != *tx) {
            return;
        }
        if redo {
            board.redo();
        } else {
            board.undo();
        }
    }

    // Links between things

    /// The present title, or nothing when the thing is gone.
    pub fn title_of(&self, what: &Ref) -> Option<String> {
        match what.kind {
            RefKind::Note | RefKind::Document => self.pages.get(&what.id).map(|p| p.title.clone()),
            RefKind::Task => self.tasks.get(&what.id).map(|t| t.title.clone()),
            RefKind::Event => self.events.get(&what.id).map(|e| e.title.clone()),
            RefKind::Project => self.projects.get(&what.id).map(|p| p.name.clone()),
            RefKind::Canvas => self.boards.summary(&what.id).map(|s| s.info.title.clone()),
        }
    }

    /// The project with this id, when it still exists.
    pub fn project(&self, id: Option<&Id>) -> Option<&Project> {
        self.projects.get(id?)
    }

    /// Tasks and events that link to something.
    pub fn linked_from(&self, what: &Ref) -> Vec<Ref> {
        let tasks = self.tasks.items().iter().filter(|t| {
            t.links.contains(what)
                || (what.kind == RefKind::Canvas && t.origin.as_ref().is_some_and(|o| o.canvas == what.id))
        });
        let events = self.events.items().iter().filter(|e| e.links.contains(what));
        tasks
            .map(|t| Ref::new(RefKind::Task, t.id.clone()))
            .chain(events.map(|e| Ref::new(RefKind::Event, e.id.clone())))
            .collect()
    }

    /// Makes one task from each object that has none yet, and links the two.
    pub fn tasks_from_nodes(&mut self, canvas: &Id, nodes: &[Id], by: Actor) -> Result<Vec<Id>, String> {
        if !self.is_writable(RefKind::Task) {
            return Err("The tasks are open for reading only.".into());
        }
        let board = self.boards.open(canvas, &mut self.notices)?;
        let project = board.info().project.clone();
        let mut made = Vec::new();
        for id in nodes {
            let node = board.node(id).ok_or_else(|| format!("There is no object {id}."))?;
            if node.links.iter().any(|l| l.kind == RefKind::Task && self.tasks.get(&l.id).is_some())
                || node.is_group()
                || matches!(node.kind, Kind::Ink { .. })
            {
                continue;
            }
            let (title, description) = task_text(node);
            let mut task = Task::new(title);
            task.description = description;
            task.project = project.clone();
            task.origin = Some(Origin { canvas: canvas.clone(), node: id.clone() });
            made.push((id.clone(), task));
        }
        if made.is_empty() {
            return Ok(Vec::new());
        }
        let mut draft = board.edit(by, if made.len() == 1 { "Make a task" } else { "Make tasks" });
        for (node, task) in &made {
            draft.update(node, |n| {
                n.links.retain(|l| l.kind != RefKind::Task);
                n.links.push(Ref::new(RefKind::Task, task.id.clone()));
            });
        }
        let with = draft.commit().map_err(|e| e.to_string())?.map(|tx| (canvas.clone(), tx));
        let at = board.next_undo().map_or_else(time::now, |tx| tx.at);
        let ids = made.iter().map(|(_, t)| t.id.clone()).collect();
        let changes = made.into_iter().map(|(_, t)| (None, Some(t.wrap()))).collect();
        self.apply(Step { changes, at, with, ..Step::new("Make tasks from canvas") });
        Ok(ids)
    }

    // Small things the interface remembers

    pub fn state(&self, key: &str) -> Option<&Value> {
        self.state.get(key)
    }

    pub fn set_state(&mut self, key: &str, value: Value) {
        if self.state.get(key) != Some(&value) {
            self.state.insert(key.into(), value);
            self.state_dirty = true;
        }
    }

    /// What was typed into a field and not used yet, also before a restart.
    pub fn typed(&self, field: &str) -> &str {
        self.state(&typed_key(field)).and_then(Value::as_str).unwrap_or_default()
    }

    pub fn set_typed(&mut self, field: &str, text: &str) {
        let key = typed_key(field);
        if !text.is_empty() {
            self.set_state(&key, text.into());
        } else if self.state.remove(&key).is_some() {
            self.state_dirty = true;
        }
    }

    // Saving

    pub fn has_unsaved(&self) -> bool {
        self.has_unsaved_work() || self.state_dirty
    }

    /// Like `has_unsaved`, without what the interface remembers by itself.
    pub fn has_unsaved_work(&self) -> bool {
        self.pages.has_unsaved()
            || self.lists().iter().any(|list| list.is_dirty())
            || self.trash.has_unsaved()
            || self.boards.has_unsaved()
    }

    /// Why the last save failed, while it is still failing.
    pub fn save_problem(&self) -> Option<&str> {
        self.failing.values().next().map(String::as_str)
    }

    /// Hands everything that changed to the writer now.
    pub fn save(&mut self) {
        self.dirty_since = None;
        self.pages.save(&self.writer);
        self.save_lists();
        self.boards.save(&self.writer);
        if std::mem::take(&mut self.state_dirty) {
            let bytes = serde_json::to_vec_pretty(&self.state).unwrap_or_default();
            self.writer.write(&self.hidden().join("state.json"), bytes);
        }
    }

    /// The lists wait until everything that was taken out of them is in the
    /// trash, and the trash waits until they are saved with what came back.
    fn save_lists(&mut self) {
        self.trash.send(&self.writer);
        self.collect();
        if !self.trash.is_arriving() {
            let (lists, writer, _) = self.lists_mut();
            lists.into_iter().for_each(|list| list.save(writer));
        }
        let is_written = !self.lists().iter().any(|list| self.writer.is_pending(list.path()));
        self.collect();
        if is_written && !self.lists().iter().any(|list| list.is_dirty()) {
            self.trash.thin(&self.writer);
        }
    }

    /// Removes the versions of all pages. Their present text stays.
    pub fn empty_history(&mut self) {
        self.pages.history.clear(&self.writer);
    }

    /// Saves and waits until it is on disk.
    pub fn save_and_wait(&mut self) -> Result<(), String> {
        for _ in 0..3 {
            self.save();
            self.writer.flush();
            self.collect();
            if !self.has_unsaved() || self.save_problem().is_some() {
                break;
            }
        }
        self.save_problem().map_or(Ok(()), |p| Err(p.to_string()))
    }

    /// Call often. Saves shortly after a change and takes in finished file
    /// work. Returns how long until it has something to do again.
    pub fn tick(&mut self, now: Instant) -> Option<Duration> {
        self.collect();
        if self.writer.is_idle() {
            self.boards.settle();
        }
        self.pages.history.close_old(time::now(), &self.writer);
        let today = time::today();
        if self.backed_up != Some(today) {
            self.back_up_daily(today);
            self.erase_old();
        }
        if !self.has_unsaved() {
            self.dirty_since = None;
            return None;
        }
        let since = *self.dirty_since.get_or_insert(now);
        let mut due = since + SAVE_AFTER;
        if let Some(at) = self.failed_at.filter(|_| !self.failing.is_empty()) {
            due = due.max(at + RETRY_AFTER);
        }
        if now >= due {
            self.save();
            return None;
        }
        Some(due - now)
    }

    fn collect(&mut self) {
        let is_idle = self.writer.is_idle();
        for outcome in self.writer.outcomes() {
            if self.pages.note_outcome(&outcome, &self.writer).is_some() {
                self.generation += 1;
            }
            match outcome {
                Outcome::Saved { path, stamp, seen } => {
                    self.failing.remove(&self.unit_of(&path));
                    self.trash.note_saved(&path);
                    if let Some(list) = self.lists_mut().0.into_iter().find(|list| list.path() == path) {
                        list.note_saved(stamp, seen);
                    }
                }
                Outcome::NotMoved { from, to, error } => {
                    let Some(entry) = self.trash.note_not_moved(&to) else { continue };
                    self.forget(&entry.id, false);
                    if entry.kind == RefKind::Canvas && from.exists() {
                        self.boards.adopt(&entry.item, &mut self.notices);
                    }
                    let text = format!("Could not move \"{}\" to the trash: {error}", entry.title);
                    self.notices.push(Notice::error(text));
                }
                Outcome::Conflict { path, kept } if path.starts_with(self.boards.dir()) => {
                    let ours = self.boards.note_failure(&path).and_then(|id| self.boards.summary(&id));
                    let title = ours.map(|s| s.info.title.clone()).unwrap_or_default();
                    let id = kept.file_name().and_then(|n| n.to_str()).and_then(Id::parse);
                    let kept = id.and_then(|id| self.boards.adopt_foreign(&id, &mut self.notices, &self.writer));
                    let kept = kept.unwrap_or_default();
                    self.notices.push(Notice::warning(format!(
                        "\"{title}\" was also changed outside {}. That version is kept as \"{kept}\".",
                        crate::brand::NAME
                    )));
                }
                Outcome::Conflict { path, kept } => {
                    let name = |p: &Path| p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.notices.push(Notice::warning(format!(
                        "\"{}\" was also changed outside {}. That version is kept as \"{}\".",
                        name(&path),
                        crate::brand::NAME,
                        name(&kept)
                    )));
                }
                Outcome::Failed { path, error } if self.pages.history.is_file(&path) => {
                    // Saving goes on without it.
                    if !std::mem::replace(&mut self.history_failed, true) {
                        let text = format!("The history of pages could not be saved: {error}");
                        self.notices.push(Notice::warning(text));
                    }
                }
                Outcome::Failed { path, error } => {
                    self.boards.note_failure(&path);
                    self.trash.note_failed(&path);
                    self.state_dirty |= path == self.hidden().join("state.json");
                    if let Some(list) = self.lists_mut().0.into_iter().find(|list| list.path() == path) {
                        list.retry();
                    }
                    let place = path.strip_prefix(&self.root).unwrap_or(&path).display().to_string();
                    let text = format!("Could not save {place}: {error}");
                    if self.failing.is_empty() {
                        self.notices.push(Notice::error(text.clone()));
                    }
                    self.failing.insert(self.unit_of(&path), text);
                    self.failed_at = Some(Instant::now());
                }
            }
        }
        // What is not tried again, such as moving a file, was told once.
        if is_idle && !self.failing.is_empty() && !self.has_unsaved() {
            self.failing.clear();
        }
    }

    /// The files of one canvas count as one.
    fn unit_of(&self, path: &Path) -> PathBuf {
        let canvases = self.boards.dir();
        match path.strip_prefix(canvases).ok().and_then(|p| p.iter().next()) {
            Some(id) => canvases.join(id),
            None => path.into(),
        }
    }

    /// Looks for files that changed outside the app, on another thread.
    pub fn start_rescan(&mut self, wake: impl FnOnce() + Send + 'static) {
        if self.rescan.is_some() {
            return;
        }
        let (send, receive) = channel();
        let root = self.root.clone();
        let started = std::thread::Builder::new().name("rescan".into()).spawn(move || {
            let _ = send.send(crate::pages::scan(&root));
            wake();
        });
        if started.is_ok() {
            self.rescan = Some(receive);
        }
    }

    pub fn finish_rescan(&mut self) -> Option<Rescan> {
        match self.rescan.as_ref()?.try_recv() {
            Ok(mut found) => {
                self.rescan = None;
                let lists = self.refresh_lists();
                let canvases = self.boards.refresh(&self.trash, &mut self.notices);
                self.generation += u64::from(canvases);
                found.retain(|file| !self.trash.is_leaving(&file.path));
                Some(Rescan { lists, canvases, ..self.pages.absorb(&found, &self.writer) })
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rescan = None;
                None
            }
        }
    }

    /// Takes in lists that another program changed. The steps to undo were
    /// about what was there before.
    fn refresh_lists(&mut self) -> bool {
        let is_pending = self.lists().map(|list| self.writer.is_pending(list.path()));
        self.collect();
        let (lists, writer, notices) = self.lists_mut();
        let mut changed = false;
        for (list, is_pending) in lists.into_iter().zip(is_pending) {
            if !is_pending
                && list.refresh(notices)
                && let Some(stamp) = list.stamp()
            {
                writer.send(Job::Know { path: list.path().into(), stamp });
                changed = true;
            }
        }
        if changed {
            self.undo.clear();
            self.redo.clear();
            self.generation += 1;
        }
        changed
    }

    fn back_up_daily(&mut self, today: Date) {
        self.backed_up = Some(today);
        let daily = self.hidden().join("backups").join("daily");
        let dir = daily.join(today.to_string());
        if dir.exists() {
            return;
        }
        for list in self.lists() {
            let name = list.path().file_name().unwrap_or_default();
            let last = self.hidden().join("backups").join("last").join(name);
            let from = if list.is_sound() { list.path().to_path_buf() } else { last };
            if from.is_file() {
                self.writer.send(Job::Copy { from, to: dir.join(name) });
            }
        }
        let mut days: Vec<PathBuf> =
            fs::read_dir(&daily).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        days.sort();
        for old in days.iter().rev().skip(DAILY_BACKUPS) {
            self.writer.send(Job::Remove { path: old.clone() });
        }
    }
}

/// The names of the fields that differ, leaving out what every save changes.
fn changed_fields(a: &Item, b: &Item) -> Vec<String> {
    let (Value::Object(a), Value::Object(b)) = (a.to_value(), b.to_value()) else { return Vec::new() };
    let mut names: Vec<String> = a.keys().chain(b.keys()).cloned().collect();
    names.sort();
    names.dedup();
    names.retain(|name| !matches!(name.as_str(), "rev" | "updated") && a.get(name) != b.get(name));
    names
}

/// `now` with the fields that went from `before` to `after` set back, except
/// the ones that were changed again.
fn without_change(now: &Item, before: &Item, after: &Item) -> Option<Item> {
    let again = changed_fields(now, after);
    let mut fields = now.to_value();
    let old = before.to_value();
    for name in changed_fields(before, after).into_iter().filter(|name| !again.contains(name)) {
        match old.get(&name) {
            Some(value) => fields[&name] = value.clone(),
            None => drop(fields.as_object_mut()?.remove(&name)),
        }
    }
    Item::from_value(now.reference().kind, fields)
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.boards.close_all(&self.writer);
        let _ = self.save_and_wait();
        self.pages.history.finish(&self.writer);
    }
}

pub(crate) fn hidden_dir() -> String {
    format!(".{}", crate::brand::SLUG)
}

fn check_marker(root: &Path) -> Result<(), OpenError> {
    let path = root.join("workspace.json");
    match fs::read(&path) {
        Ok(bytes) => {
            let version =
                serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| v["version"].as_u64()).unwrap_or(VERSION);
            if version > VERSION { Err(OpenError::Newer(version)) } else { Ok(()) }
        }
        Err(_) => {
            let marker = json!({"format": FORMAT, "version": VERSION, "id": Id::new("w"), "created": time::now()});
            let bytes = serde_json::to_vec_pretty(&marker).unwrap_or_default();
            fsx::write_atomic(&path, &bytes).map_err(|e| OpenError::Failed(e.to_string()))
        }
    }
}

fn task_text(node: &Node) -> (String, String) {
    let text = node.all_text();
    let title = node.title();
    let rest = text.trim().split_once('\n').map(|(_, rest)| rest.trim().to_string()).unwrap_or_default();
    (title, rest)
}

fn typed_key(field: &str) -> String {
    format!("typed {field}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::When;
    use crate::canvas::Info;
    use crate::fsx::scratch;
    use crate::projects::Tint;

    fn open(dir: &Path) -> Workspace {
        Workspace::open(dir, Writer::inline()).unwrap()
    }

    #[test]
    fn an_icon_and_a_pin_of_a_page_are_steps() {
        let mut ws = open(&scratch("ws-mark"));
        let id = ws.pages.create(Shelf::Notes, "", "Beds", "text");
        let now = |ws: &Workspace| ws.pages.get(&id).map(|p| (p.icon.clone(), p.pinned)).unwrap();
        let sun = Some("sun".to_string());
        assert!(ws.mark_page("Change icon", &id, sun.clone(), false));
        assert!(!ws.mark_page("Change icon", &id, sun.clone(), false), "nothing changed");
        ws.mark_page("Add to favorites", &id, sun.clone(), true);
        let pin = ws.last_step();
        ws.put("Add", Task::new("Call"));
        ws.take_back(pin);
        assert_eq!(now(&ws), (sun.clone(), false));
        ws.undo();
        ws.pages.edit(&id, |p| p.icon = Some("moon".into()));
        assert_eq!(ws.undo().as_deref(), Some("Change icon"));
        assert_eq!(now(&ws), (Some("moon".into()), false), "what came later stays");
        ws.pages.edit(&id, |p| p.icon = None);
        ws.redo();
        assert_eq!(now(&ws), (sun, false));
    }

    #[test]
    fn everything_survives_a_restart() {
        let dir = scratch("ws-restart");
        let mut ws = open(&dir);
        let project = ws.put("Add", Project::new("Launch", Tint::Blue));
        let task = ws.put("Add", Task { project: Some(project.clone()), ..Task::new("Write the plan") });
        let note = ws.pages.create(Shelf::Notes, "", "Idea", "Hello");
        let canvas = ws.boards.create(Info::new("Board"));
        drop(ws);
        let ws = open(&dir);
        assert!(ws.notices.is_empty(), "{:?}", ws.notices);
        assert_eq!(ws.get::<Task>(&task).unwrap().project, Some(project));
        assert_eq!(ws.pages.get(&note).unwrap().title, "Idea");
        assert_eq!(ws.boards.summary(&canvas).unwrap().info.title, "Board");
    }

    #[test]
    fn a_discarded_record_leaves_no_trace() {
        let mut ws = open(&scratch("ws-discard"));
        let kept = ws.put("Add task", Task::new("Kept"));
        let blank = ws.put("Add task", Task::new(""));
        ws.change::<Task>("Set the date", &blank, |t| t.due = Some(jiff::civil::date(2026, 12, 24)));
        ws.discard(&Ref::new(RefKind::Task, blank.clone()));
        assert!(ws.get::<Task>(&blank).is_none());
        assert!(ws.trash.entries().is_empty());
        assert_eq!(ws.undo().as_deref(), Some("Add task"));
        assert!(ws.get::<Task>(&kept).is_none());
        assert_eq!(ws.undo(), None);
        ws.redo();
        assert!(ws.get::<Task>(&kept).is_some());
        assert_eq!(ws.redo(), None);
    }

    #[test]
    fn what_left_the_trash_is_no_step_to_undo() {
        let mut ws = open(&scratch("ws-erased"));
        let project = ws.put("Add project", Project::new("Garden", Tint::Green));
        let task = ws.put("Add task", Task { project: Some(project.clone()), ..Task::new("Dig") });
        let other = ws.put("Add task", Task::new("Read"));
        ws.remove(&[Ref::new(RefKind::Project, project.clone())]);
        ws.remove(&[Ref::new(RefKind::Task, other.clone())]);
        let entry = |ws: &Workspace, id: &Id| ws.trash.entries().iter().find(|e| e.item == *id).unwrap().id.clone();
        let erased = entry(&ws, &project);
        ws.erase(&erased);
        let restored = entry(&ws, &other);
        assert!(ws.restore(&restored).is_some());
        assert_eq!(ws.undo().as_deref(), Some("Put back Read"));
        assert!(ws.get::<Task>(&other).is_none());
        assert_eq!(ws.undo().as_deref(), Some("Delete Read"));
        assert_eq!(ws.next_undo(), Some("Add task"), "the project is gone for good");
        assert_eq!(ws.get::<Task>(&task).unwrap().project, None);
        assert!(ws.get::<Task>(&other).is_some());
    }

    #[test]
    fn putting_back_is_a_step_of_its_own() {
        let dir = scratch("ws-put-back");
        let mut ws = open(&dir);
        let task = ws.put("Add task", Task::new("Read"));
        let note = ws.pages.create(Shelf::Notes, "", "Idea", "Hello");
        let all = [Ref::new(RefKind::Task, task), Ref::new(RefKind::Note, note)];
        ws.change::<Task>("Rename", &all[0].id, |t| t.title = "Read on".into());
        all.iter().for_each(|one| assert_eq!(ws.remove(std::slice::from_ref(one)), 1));
        let deletion = ws.last_step();
        let entries: Vec<Id> = ws.trash.entries().iter().map(|e| e.id.clone()).collect();
        assert!(ws.restore_all(&entries).iter().all(Option::is_some));
        assert!(!ws.can_take_back(deletion) && ws.take_back(deletion).is_none(), "it is back already");
        let here = |ws: &Workspace| all.iter().filter(|one| ws.title_of(one).is_some()).count();
        for _ in 0..2 {
            assert_eq!(ws.undo().as_deref(), Some("Put back 2 items"));
            assert_eq!((here(&ws), ws.trash.entries().len()), (0, 2));
            assert_eq!(ws.redo().as_deref(), Some("Put back 2 items"));
            assert_eq!((here(&ws), ws.trash.entries().len()), (2, 0));
        }
        let labels: Vec<String> = std::iter::from_fn(|| ws.undo()).take(4).collect();
        assert_eq!(labels, ["Put back 2 items", "Delete Idea", "Delete Read on", "Rename"]);
        assert_eq!((here(&ws), ws.trash.entries().len()), (2, 0));
        assert_eq!(ws.title_of(&all[0]).as_deref(), Some("Read"));
        assert!(std::iter::from_fn(|| ws.redo()).count() == 4 && here(&ws) == 2);
        drop(ws);
        assert_eq!(here(&open(&dir)), 2);
    }

    #[test]
    fn undo_goes_past_what_agents_did() {
        let mut ws = open(&scratch("ws-undo-agent"));
        let task = ws.put("Add task", Task::new("One"));
        ws.change::<Task>("Rename", &task, |t| t.title = "Two".into());
        let before = ws.last_step();
        ws.change::<Task>("Vouy: save 1 task", &task, |t| t.description = "Theirs".into());
        let theirs = ws.put("Vouy: save 1 task", Task::new("New"));
        ws.made_by_agent(before);
        let now = |ws: &Workspace| ws.get::<Task>(&task).map(|t| (t.title.clone(), t.description.clone()));
        assert_eq!(ws.undo().as_deref(), Some("Rename"));
        assert_eq!(now(&ws), Some(("One".into(), "Theirs".into())));
        assert_eq!(ws.redo().as_deref(), Some("Rename"));
        assert_eq!(now(&ws), Some(("Two".into(), "Theirs".into())));
        assert_eq!(ws.undo().as_deref(), Some("Rename"));
        ws.undo();
        assert!(ws.get::<Task>(&task).is_some(), "an agent wrote in it, so it stays");
        assert_eq!(ws.undo(), None);
        assert!(ws.get::<Task>(&theirs).is_some());
    }

    #[test]
    fn what_cannot_be_taken_back_is_said_once() {
        let mut ws = open(&scratch("ws-lasts"));
        ws.put("Add task", Task::new("One"));
        ws.lasts("Emptying the trash");
        assert_eq!(ws.next_undo(), Some("Emptying the trash"));
        assert_eq!(ws.take_lasting().as_deref(), Some("Emptying the trash"));
        assert_eq!(ws.take_lasting(), None);
        assert_eq!(ws.undo().as_deref(), Some("Add task"));
    }

    #[test]
    fn only_one_process_can_open_it() {
        let dir = scratch("ws-lock");
        let ws = open(&dir);
        assert_eq!(Workspace::open(&dir, Writer::inline()).err(), Some(OpenError::Busy));
        drop(ws);
        open(&dir);
    }

    #[test]
    fn a_task_whose_project_is_gone_comes_back_without_one() {
        let mut ws = open(&scratch("ws-lost-project"));
        let project = ws.put("Add", Project::new("House", Tint::Blue));
        let task = ws.put("Add", Task { project: Some(project.clone()), ..Task::new("Paint") });
        let both = [Ref::new(RefKind::Task, task.clone()), Ref::new(RefKind::Project, project.clone())];
        ws.remove(&both);
        assert_eq!(ws.undo().as_deref(), Some("Delete 2 items"));
        assert_eq!(ws.tasks.get(&task).unwrap().project.as_ref(), Some(&project), "undo brings both back as they were");
        ws.remove(&both);
        let entry = ws.trash.entries().iter().find(|e| e.item == task).unwrap().id.clone();
        ws.restore(&entry);
        assert_eq!(ws.tasks.get(&task).unwrap().project, None);
    }

    #[test]
    fn what_was_erased_or_restored_by_hand_is_no_step_to_undo_any_more() {
        let mut ws = open(&scratch("ws-erased"));
        let kept = ws.put("Add kept", Task::new("Kept"));
        let id = ws.put("Add", Task::new("Old"));
        ws.change::<Task>("Rename", &id, |t| t.title = "New".into());
        ws.remove(&[Ref::new(RefKind::Task, id.clone())]);
        let entry = ws.trash.entries()[0].id.clone();
        ws.restore(&entry);
        assert_eq!(ws.next_undo(), Some("Put back New"));
        ws.remove(&[Ref::new(RefKind::Task, id.clone())]);
        let (entry, step) = (ws.trash.entries()[0].id.clone(), ws.last_step());
        ws.erase(&entry);
        assert_eq!(ws.take_back(step), None);
        assert_eq!(ws.undo().as_deref(), Some("Add kept"), "older changes to it are gone too");
        assert!(ws.tasks.get(&id).is_none() && ws.tasks.get(&kept).is_none());
    }

    #[test]
    fn a_restored_project_gets_its_tasks_back_and_an_erased_one_does_not() {
        let mut ws = open(&scratch("ws-project-tasks"));
        let project = ws.put("Add", Project::new("House", Tint::Blue));
        let task = ws.put("Add", Task { project: Some(project.clone()), ..Task::new("Paint") });
        ws.remove(&[Ref::new(RefKind::Project, project.clone())]);
        let entry = ws.trash.entries()[0].id.clone();
        assert_eq!(ws.tasks.get(&task).unwrap().project, None);
        ws.restore(&entry);
        assert_eq!(ws.tasks.get(&task).unwrap().project.as_ref(), Some(&project));
        assert_eq!(ws.undo().as_deref(), Some("Put back House"));
        assert_eq!(ws.tasks.get(&task).unwrap().project, None);
        assert_eq!(ws.redo().as_deref(), Some("Put back House"));
        assert_eq!(ws.tasks.get(&task).unwrap().project.as_ref(), Some(&project));
        ws.remove(&[Ref::new(RefKind::Project, project)]);
        let entry = ws.trash.entries()[0].id.clone();
        ws.erase(&entry);
        while ws.undo().is_some() {}
        assert!(ws.tasks.items().iter().all(|t| t.project.is_none()));
    }

    #[test]
    fn projects_come_back_to_their_places() {
        let mut ws = open(&scratch("ws-project-places"));
        let ids = ["A", "B", "C", "D"].map(|name| ws.put("Add", Project::new(name, Tint::Blue)));
        let names = |ws: &Workspace| ws.projects.items().iter().map(|p| p.name.as_str()).collect::<String>();
        let target = |at: usize| Ref::new(RefKind::Project, ids[at].clone());
        ws.remove(&[target(2), target(0)]);
        assert_eq!(names(&ws), "BD");
        ws.undo();
        assert_eq!(names(&ws), "ABCD");
        ws.remove(&[target(1)]);
        let entry = ws.trash.entries()[0].id.clone();
        ws.restore(&entry);
        assert_eq!(names(&ws), "ABCD");
        assert_eq!(ws.projects.get(&ids[3]).unwrap().name, "D");
        ws.remove(&[target(2), target(3), target(1)]);
        ws.restore(&ws.trash.entries()[1].id.clone());
        assert_eq!(names(&ws), "AD", "what is gone leaves no hole");
    }

    #[test]
    fn a_crash_between_two_lists_does_not_part_a_project_from_its_tasks() {
        let dir = scratch("ws-project-crash");
        let (project, task) = {
            let mut ws = open(&dir);
            let project = ws.put("Add", Project::new("House", Tint::Blue));
            let task = ws.put("Add", Task { project: Some(project.clone()), ..Task::new("Paint") });
            ws.save_and_wait().unwrap();
            (project, task)
        };
        let list = |name: &str| fs::read(dir.join(name)).unwrap();
        let (projects, tasks) = (list("projects.json"), list("tasks.json"));
        let project_of = |ws: &Workspace| ws.tasks.get(&task).unwrap().project.clone();
        let mut ws = open(&dir);
        ws.remove(&[Ref::new(RefKind::Project, project.clone())]);
        ws.save_and_wait().unwrap();
        drop(ws);
        let loose = list("tasks.json");
        // Deleted, and the tasks were not saved any more.
        fs::write(dir.join("tasks.json"), &tasks).unwrap();
        let mut ws = open(&dir);
        assert_eq!(project_of(&ws), None);
        ws.save_and_wait().unwrap();
        drop(ws);
        // Restored, and the tasks were not saved any more.
        fs::write(dir.join("projects.json"), &projects).unwrap();
        fs::write(dir.join("tasks.json"), &loose).unwrap();
        let ws = open(&dir);
        assert_eq!(project_of(&ws), Some(project));
        assert!(ws.trash.entries().is_empty());
    }

    #[test]
    fn a_newer_workspace_is_not_opened() {
        let dir = scratch("ws-newer");
        fs::write(dir.join("workspace.json"), r#"{"format":"aevora-workspace","version":9}"#).unwrap();
        assert_eq!(Workspace::open(&dir, Writer::inline()).err(), Some(OpenError::Newer(9)));
    }

    #[test]
    fn undo_and_redo_cover_changes_and_deletions() {
        let mut ws = open(&scratch("ws-undo"));
        let project = ws.put("Add project", Project::new("Launch", Tint::Blue));
        let task = ws.put("Add task", Task { project: Some(project.clone()), ..Task::new("One") });
        assert!(ws.change::<Task>("Rename", &task, |t| t.title = "Two".into()));
        assert!(!ws.change::<Task>("Rename", &task, |t| t.title = "Two".into()));
        assert_eq!(ws.undo().as_deref(), Some("Rename"));
        assert_eq!(ws.get::<Task>(&task).unwrap().title, "One");
        ws.redo();
        assert_eq!(ws.get::<Task>(&task).unwrap().title, "Two");
        assert_eq!(ws.remove(&[Ref::new(RefKind::Project, project.clone())]), 1);
        assert_eq!(ws.get::<Task>(&task).unwrap().project, None);
        ws.undo();
        assert_eq!(ws.get::<Task>(&task).unwrap().project, Some(project.clone()));
        assert!(ws.get::<Project>(&project).is_some());
        assert!(ws.trash.entries().is_empty());
        ws.redo();
        assert!(ws.get::<Project>(&project).is_none());
        ws.undo();
        assert_eq!(ws.get::<Task>(&task).unwrap().project, Some(project));
    }

    #[test]
    fn one_step_can_be_taken_back_after_others() {
        let mut ws = open(&scratch("ws-take-back"));
        let task = ws.put("Add task", Task::new("One"));
        let gone = ws.put("Add task", Task::new("Gone"));
        ws.change::<Task>("Complete task", &task, |t| t.done = Some(time::now()));
        let complete = ws.last_step();
        ws.remove(&[Ref::new(RefKind::Task, gone.clone())]);
        let deletion = ws.last_step();
        ws.change::<Task>("Rename", &task, |t| t.title = "Two".into());
        assert_eq!(ws.take_back(complete).as_deref(), Some("Complete task"));
        let now = ws.get::<Task>(&task).unwrap();
        assert_eq!((now.title.as_str(), now.done), ("Two", None));
        assert_eq!(ws.take_back(deletion).as_deref(), Some("Delete Gone"));
        assert!(ws.get::<Task>(&gone).is_some() && ws.trash.entries().is_empty());
        assert_eq!((ws.take_back(deletion), ws.take_back(complete)), (None, None));
        assert_eq!(ws.undo().as_deref(), Some("Rename"));
        assert_eq!(ws.get::<Task>(&task).unwrap().title, "One");
    }

    #[test]
    fn taking_back_an_import_leaves_what_was_edited_since() {
        let mut ws = open(&scratch("ws-take-back-import"));
        let tasks = [Task::new("A"), Task::new("B")];
        ws.put_all("Import", tasks.iter().cloned().map(Stored::wrap).collect());
        let import = ws.last_step();
        ws.change::<Task>("Rename", &tasks[1].id, |t| t.title = "Mine".into());
        ws.take_back(import);
        assert!(ws.get::<Task>(&tasks[0].id).is_none());
        assert_eq!(ws.get::<Task>(&tasks[1].id).unwrap().title, "Mine");
    }

    #[test]
    fn pages_and_canvases_come_back_from_the_trash() {
        let dir = scratch("ws-trash");
        let mut ws = open(&dir);
        let note = ws.pages.create(Shelf::Notes, "", "Idea", "Hello");
        let canvas = ws.boards.create(Info::new("Board"));
        ws.save();
        let both = [Ref::new(RefKind::Note, note.clone()), Ref::new(RefKind::Canvas, canvas.clone())];
        assert_eq!(ws.remove(&both), 2);
        assert!(ws.title_of(&both[0]).is_none() && ws.title_of(&both[1]).is_none());
        drop(ws);
        let mut ws = open(&dir);
        let entries: Vec<Id> = ws.trash.entries().iter().map(|e| e.id.clone()).collect();
        assert_eq!(entries.len(), 2);
        for entry in entries {
            ws.restore(&entry).unwrap();
        }
        assert_eq!(ws.title_of(&both[0]).as_deref(), Some("Idea"));
        assert_eq!(ws.title_of(&both[1]).as_deref(), Some("Board"));
        assert!(ws.boards.open(&canvas, &mut Vec::new()).is_ok());
    }

    #[test]
    fn a_project_from_the_trash_has_its_tasks_and_events_again() {
        let dir = scratch("ws-trash-project");
        let mut ws = open(&dir);
        let [project, other] = ["Home", "Garden"].map(|name| ws.put("Add", Project::new(name, Tint::Blue)));
        let inside = |title: &str| Task { project: Some(project.clone()), ..Task::new(title) };
        let [stays, moves] = ["Stays", "Moves"].map(|title| ws.put("Add", inside(title)));
        let day = When::Day { first: time::today(), last: time::today() };
        let event = ws.put("Add", Event { project: Some(project.clone()), ..Event::new("Visit", day) });
        ws.remove(&[Ref::new(RefKind::Project, project.clone())]);
        assert!(ws.get::<Task>(&stays).unwrap().project.is_none());
        ws.change::<Task>("Move", &moves, |t| t.project = Some(other.clone()));
        ws.save();
        drop(ws);
        let mut ws = open(&dir);
        let entry = ws.trash.entries()[0].id.clone();
        ws.restore(&entry).unwrap();
        assert_eq!(ws.get::<Task>(&stays).unwrap().project, Some(project.clone()));
        assert_eq!(ws.get::<Event>(&event).unwrap().project, Some(project));
        assert_eq!(ws.get::<Task>(&moves).unwrap().project, Some(other));
    }

    #[test]
    fn a_deletion_is_undone_while_it_is_still_being_written() {
        let dir = scratch("ws-quick-undo");
        let mut ws = Workspace::open(&dir, Writer::threaded(std::sync::Arc::new(|| {}))).unwrap();
        let tasks: Vec<Task> = (0..60).map(|i| Task::new(format!("Task {i}"))).collect();
        let targets: Vec<Ref> = tasks.iter().map(|t| Ref::new(RefKind::Task, t.id.clone())).collect();
        ws.put_all("Add", tasks.into_iter().map(Stored::wrap).collect());
        assert_eq!(ws.remove(&targets), 60);
        ws.undo();
        ws.save_and_wait().unwrap();
        drop(ws);
        let ws = open(&dir);
        assert_eq!((ws.tasks.items().len(), ws.trash.entries().len()), (60, 0));
    }

    #[test]
    fn tasks_made_from_a_canvas_point_back_to_it() {
        let mut ws = open(&scratch("ws-convert"));
        let canvas = ws.boards.create(Info::new("Board"));
        let board = ws.boards.get_mut(&canvas).unwrap();
        let mut draft = board.edit(Actor::Human, "Add");
        let node = draft.put(Node::new(Kind::Sticky { text: "Call Ada\nabout the venue".into() }, 0.0, 0.0));
        draft.commit().unwrap();
        let made = ws.tasks_from_nodes(&canvas, std::slice::from_ref(&node), Actor::Human).unwrap();
        let task = ws.get::<Task>(&made[0]).unwrap();
        assert_eq!((task.title.as_str(), task.description.as_str()), ("Call Ada", "about the venue"));
        assert_eq!(task.origin, Some(Origin { canvas: canvas.clone(), node: node.clone() }));
        assert_eq!(ws.boards.get(&canvas).unwrap().node(&node).unwrap().links[0].id, made[0]);
        assert!(ws.tasks_from_nodes(&canvas, &[node], Actor::Human).unwrap().is_empty());
        assert_eq!(ws.linked_from(&Ref::new(RefKind::Canvas, canvas)).len(), 1);
    }

    #[test]
    fn undo_of_tasks_made_from_a_canvas_takes_the_links_away_too() {
        let mut ws = open(&scratch("ws-convert-undo"));
        let canvas = ws.boards.create(Info::new("Board"));
        let mut draft = ws.boards.get_mut(&canvas).unwrap().edit(Actor::Human, "Add");
        let node = draft.put(Node::new(Kind::Sticky { text: "Call Ada".into() }, 0.0, 0.0));
        draft.commit().unwrap();
        let links = |ws: &Workspace| ws.boards.get(&canvas).unwrap().node(&node).unwrap().links.len();
        let make = |ws: &mut Workspace| ws.tasks_from_nodes(&canvas, std::slice::from_ref(&node), Actor::Human);
        make(&mut ws).unwrap();
        ws.undo();
        assert_eq!((ws.tasks.items().len(), links(&ws)), (0, 0));
        ws.redo();
        assert_eq!((ws.tasks.items().len(), links(&ws)), (1, 1));
        let step = ws.last_step();
        ws.put("Add", Task::new("Other"));
        ws.take_back(step);
        assert_eq!((ws.tasks.items().len(), links(&ws)), (1, 0));
    }

    #[test]
    fn an_object_whose_task_was_deleted_can_have_a_new_one() {
        let mut ws = open(&scratch("ws-convert-again"));
        let canvas = ws.boards.create(Info::new("Board"));
        let mut draft = ws.boards.get_mut(&canvas).unwrap().edit(Actor::Human, "Add");
        let node = draft.put(Node::new(Kind::Sticky { text: "Call Ada".into() }, 0.0, 0.0));
        draft.commit().unwrap();
        let nodes = [node];
        let first = ws.tasks_from_nodes(&canvas, &nodes, Actor::Human).unwrap();
        ws.remove(&[Ref::new(RefKind::Task, first[0].clone())]);
        let second = ws.tasks_from_nodes(&canvas, &nodes, Actor::Human).unwrap();
        assert_eq!(second.len(), 1);
        let links = &ws.boards.get(&canvas).unwrap().node(&nodes[0]).unwrap().links;
        assert_eq!(links[..], [Ref::new(RefKind::Task, second[0].clone())]);
    }

    #[test]
    fn saving_waits_a_moment_and_then_happens() {
        let dir = scratch("ws-tick");
        let mut ws = open(&dir);
        ws.put("Add", Task::new("One"));
        let now = Instant::now();
        assert!(ws.tick(now).is_some());
        assert!(!dir.join("tasks.json").exists());
        assert!(ws.tick(now + SAVE_AFTER).is_none());
        assert!(dir.join("tasks.json").exists());
        assert!(!ws.has_unsaved());
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_save_is_reported_and_tried_again() {
        let dir = scratch("ws-fail");
        let mut ws = open(&dir);
        fs::create_dir(dir.join("tasks.json")).unwrap();
        let canvas = ws.boards.create(Info::new("Board"));
        ws.put("Add", Task::new("One"));
        assert!(ws.save_and_wait().is_err());
        assert!(ws.has_unsaved());
        assert_eq!(ws.notices.len(), 1);
        fs::remove_dir(dir.join("tasks.json")).unwrap();
        assert_eq!(ws.save_and_wait(), Ok(()));
        assert!(dir.join("canvases").join(canvas.as_str()).join("canvas.json").exists());
        drop(ws);
        assert_eq!(open(&dir).tasks.items().len(), 1);
    }

    /// The folder as it is now, as if the app had been killed.
    fn killed(dir: &Path, name: &str) -> Workspace {
        fn copy(from: &Path, to: &Path) {
            fs::create_dir_all(to).unwrap();
            for entry in fs::read_dir(from).unwrap().flatten() {
                let to = to.join(entry.file_name());
                if entry.path().is_dir() {
                    copy(&entry.path(), &to);
                } else {
                    fs::copy(entry.path(), to).unwrap();
                }
            }
        }
        let to = scratch(name);
        copy(dir, &to);
        open(&to)
    }

    fn titles(ws: &Workspace) -> Vec<&str> {
        ws.tasks.items().iter().map(|t| t.title.as_str()).collect()
    }

    fn task(ws: &mut Workspace, title: &str) -> Ref {
        let made = Ref::new(RefKind::Task, ws.put("Add", Task::new(title)));
        ws.save_and_wait().unwrap();
        made
    }

    fn rescan(ws: &mut Workspace) -> Rescan {
        ws.start_rescan(|| {});
        loop {
            if let Some(found) = ws.finish_rescan() {
                return found;
            }
            std::thread::yield_now();
        }
    }

    #[test]
    fn what_is_deleted_or_restored_is_always_on_the_disk() {
        let dir = scratch("ws-always");
        let mut ws = open(&dir);
        let one = task(&mut ws, "One");
        let count = |ws: Workspace| (ws.tasks.items().len(), ws.trash.entries().len());
        ws.remove(std::slice::from_ref(&one));
        assert_eq!(count(killed(&dir, "ws-always-1")), (1, 0));
        ws.save_and_wait().unwrap();
        assert_eq!(count(killed(&dir, "ws-always-2")), (0, 1));
        let entry = ws.trash.entries()[0].id.clone();
        ws.restore(&entry).unwrap();
        assert_eq!(count(killed(&dir, "ws-always-3")), (0, 1));
        ws.save_and_wait().unwrap();
        assert_eq!(count(killed(&dir, "ws-always-4")), (1, 0));
        assert_eq!(fs::read_dir(ws.hidden().join("trash")).unwrap().count(), 0);
    }

    #[test]
    fn a_page_that_cannot_be_saved_is_not_deleted() {
        let dir = scratch("ws-keep-page");
        let mut ws = open(&dir);
        let id = ws.pages.create(Shelf::Notes, "", "Idea", "first");
        ws.save_and_wait().unwrap();
        ws.pages.set_body(&id, "second", crate::history::Author::You);
        fs::remove_file(dir.join("notes/Idea.md")).unwrap();
        fs::create_dir(dir.join("notes/Idea.md")).unwrap();
        let note = Ref::new(RefKind::Note, id.clone());
        assert_eq!(ws.remove(std::slice::from_ref(&note)), 0);
        assert_eq!(&*ws.pages.body(&id).unwrap(), "second");
        fs::remove_dir(dir.join("notes/Idea.md")).unwrap();
        assert_eq!(ws.remove(std::slice::from_ref(&note)), 1);
        ws.undo();
        assert_eq!(&*ws.pages.body(&id).unwrap(), "second");
    }

    #[test]
    fn a_restored_version_does_not_replace_another_one() {
        let dir = scratch("ws-versions");
        let mut ws = open(&dir);
        let one = task(&mut ws, "Old");
        let list = fs::read(dir.join("tasks.json")).unwrap();
        ws.change::<Task>("Edit", &one.id, |t| t.title = "New".into());
        ws.remove(std::slice::from_ref(&one));
        drop(ws);
        fs::write(dir.join("tasks.json"), list).unwrap();
        let mut ws = open(&dir);
        assert_eq!((titles(&ws), ws.trash.entries().len()), (vec!["Old"], 1));
        let entry = ws.trash.entries()[0].id.clone();
        assert_ne!(ws.restore(&entry).unwrap(), one);
        assert_eq!(titles(&ws), ["Old", "New"]);
    }

    #[test]
    fn a_task_stays_in_its_file_until_the_trash_has_it() {
        let dir = scratch("ws-trash-fails");
        let mut ws = open(&dir);
        let one = task(&mut ws, "One");
        let trash = ws.hidden().join("trash");
        let _ = fs::remove_dir(&trash);
        fs::write(&trash, "in the way").unwrap();
        ws.remove(&[one]);
        assert!(ws.save_and_wait().is_err());
        assert_eq!(titles(&killed(&dir, "ws-trash-fails-1")), ["One"]);
        fs::remove_file(&trash).unwrap();
        ws.save_and_wait().unwrap();
        let again = killed(&dir, "ws-trash-fails-2");
        assert_eq!((again.tasks.items().len(), again.trash.entries().len()), (0, 1));
    }

    #[test]
    fn things_deleted_together_share_a_file_in_the_trash() {
        let dir = scratch("ws-together");
        let mut ws = open(&dir);
        let tasks: Vec<Ref> = ["One", "Two", "Three"].map(|title| task(&mut ws, title)).to_vec();
        ws.remove(&tasks);
        ws.save_and_wait().unwrap();
        assert_eq!(fs::read_dir(ws.hidden().join("trash")).unwrap().count(), 1);
        let entry =
            |ws: &Workspace, title: &str| ws.trash.entries().iter().find(|e| e.title == title).unwrap().id.clone();
        let two = entry(&ws, "Two");
        ws.restore(&two).unwrap();
        let one = entry(&ws, "One");
        ws.erase(&one);
        drop(ws);
        let ws = open(&dir);
        assert_eq!(titles(&ws), ["Two"]);
        assert_eq!(ws.trash.entries().iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Three"]);
    }

    #[test]
    fn a_deletion_that_was_cut_off_leaves_the_page_where_it_is() {
        let dir = scratch("ws-cut-off");
        let mut ws = open(&dir);
        let note = ws.pages.create(Shelf::Notes, "", "Idea", "text");
        ws.save_and_wait().unwrap();
        ws.remove(&[Ref::new(RefKind::Note, note.clone())]);
        ws.save_and_wait().unwrap();
        let payload = ws.trash.payload_path(&ws.trash.entries()[0].id);
        fs::rename(payload, dir.join("notes/Idea.md")).unwrap();
        let mut again = killed(&dir, "ws-cut-off-1");
        assert!(again.pages.get(&note).is_some() && again.trash.entries().is_empty());
        assert_eq!(again.save_and_wait(), Ok(()));
    }

    #[test]
    fn a_list_changed_elsewhere_is_read_again() {
        let dir = scratch("ws-elsewhere");
        let mut ws = open(&dir);
        task(&mut ws, "Mine");
        let mut other = killed(&dir, "ws-elsewhere-1");
        task(&mut other, "Theirs");
        fs::copy(other.root().join("tasks.json"), dir.join("tasks.json")).unwrap();
        assert!(rescan(&mut ws).lists);
        assert_eq!((titles(&ws), ws.next_undo()), (vec!["Mine", "Theirs"], None));
        task(&mut ws, "Later");
        assert!(ws.notices.is_empty(), "{:?}", ws.notices);
        assert_eq!(titles(&open_copy(&dir)), ["Mine", "Theirs", "Later"]);
    }

    fn open_copy(dir: &Path) -> Workspace {
        killed(dir, "ws-copy")
    }

    #[test]
    fn a_list_changed_on_both_sides_is_kept_twice() {
        let dir = scratch("ws-both");
        let mut ws = open(&dir);
        task(&mut ws, "Mine");
        let mut other = killed(&dir, "ws-both-1");
        task(&mut other, "Theirs");
        ws.put("Add", Task::new("Later"));
        fs::copy(other.root().join("tasks.json"), dir.join("tasks.json")).unwrap();
        ws.save_and_wait().unwrap();
        assert_eq!(titles(&open_copy(&dir)), ["Mine", "Later"]);
        let kept = fs::read_to_string(dir.join("tasks (changed elsewhere).json")).unwrap();
        assert!(kept.contains("Theirs"));
        assert_eq!(ws.notices.len(), 1);
    }

    #[test]
    fn a_damaged_list_does_not_replace_its_backups() {
        let dir = scratch("ws-damaged");
        let mut ws = open(&dir);
        task(&mut ws, "One");
        task(&mut ws, "Two");
        drop(ws);
        fs::write(dir.join("tasks.json"), "{ \"format\"").unwrap();
        let mut ws = open(&dir);
        assert_eq!(titles(&ws), ["One"]);
        task(&mut ws, "Three");
        let backups = ws.hidden().join("backups");
        let is_whole = |path: PathBuf| serde_json::from_slice::<Value>(&fs::read(path).unwrap()).is_ok();
        assert!(is_whole(backups.join("last/tasks.json")));
        assert!(is_whole(backups.join("daily").join(time::today().to_string()).join("tasks.json")));
    }

    #[test]
    fn a_list_of_a_newer_version_cannot_be_changed() {
        let dir = scratch("ws-newer-list");
        let mut ws = open(&dir);
        let one = task(&mut ws, "One");
        drop(ws);
        let mut root: Value = serde_json::from_slice(&fs::read(dir.join("tasks.json")).unwrap()).unwrap();
        root["version"] = 99.into();
        fs::write(dir.join("tasks.json"), root.to_string()).unwrap();
        let mut ws = open(&dir);
        ws.notices.clear();
        assert!(!ws.change::<Task>("Edit", &one.id, |t| t.title = "Changed".into()));
        assert!(!ws.put_all("Add", vec![Task::new("Two").wrap()]));
        assert_eq!(ws.remove(&[one]), 0);
        assert_eq!((titles(&ws), ws.notices.len()), (vec!["One"], 1));
    }

    #[test]
    fn a_page_that_could_not_be_moved_ends_up_in_one_place() {
        let dir = scratch("ws-move-fails");
        let mut ws = open(&dir);
        let id = ws.pages.create(Shelf::Documents, "", "Idea", "text");
        ws.save_and_wait().unwrap();
        fs::write(dir.join("documents/Work"), "in the way").unwrap();
        ws.pages.move_to(&id, Shelf::Documents, "Work", &ws.writer);
        assert!(ws.save_and_wait().is_err());
        fs::remove_file(dir.join("documents/Work")).unwrap();
        assert_eq!(ws.save_and_wait(), Ok(()));
        let again = open_copy(&dir);
        assert_eq!((again.pages.iter().count(), &*again.pages.get(&id).unwrap().folder), (1, "Work"));
    }

    fn files(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for path in fs::read_dir(dir).unwrap().flatten().map(|e| e.path()) {
            if path.is_dir() {
                files(&path, out);
            } else {
                out.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }

    #[test]
    fn an_old_workspace_is_written_back_as_it_was() {
        const TASKS: &str = r#"{
  "format": "aevora-tasks",
  "items": [
    {
      "created": "2026-01-01T00:00:00Z",
      "due": "2026-12-28",
      "id": "t_old1",
      "priority": "high",
      "rev": 3,
      "start": "2026-12-24",
      "subtasks": [
        {
          "done": true,
          "id": "s_1",
          "title": "Find the form"
        }
      ],
      "title": "Pay rent",
      "updated": "2026-01-02T00:00:00Z"
    },
    {
      "at": "25:00",
      "created": "2026-01-01T00:00:00Z",
      "evening": "late",
      "from a newer one": 1,
      "id": "t_old2",
      "minutes": "long",
      "priority": "none",
      "rev": 1,
      "someday": 0,
      "spent": -3,
      "start": "2026-12-24",
      "state": "blocked",
      "title": "Odd",
      "updated": "2026-01-02T00:00:00Z"
    }
  ],
  "version": 1
}
"#;
        const PROJECTS: &str = r#"{
  "format": "aevora-projects",
  "items": [
    {
      "color": "green",
      "created": "2026-01-01T00:00:00Z",
      "description": "",
      "icon": 7,
      "id": "pr_old",
      "name": "Garden",
      "rev": 1,
      "status": "soon",
      "target": "spring",
      "updated": "2026-01-02T00:00:00Z"
    }
  ],
  "version": 1
}
"#;
        const PAGE: &str =
            "---\nid: \"n_old\"\ntags: [ a,b ]\nmood: calm\ncreated: 2026-01-01T00:00:00Z\n---\n\n# Hi\r\nText ";
        let dir = scratch("ws-old");
        fs::create_dir_all(dir.join("notes")).unwrap();
        fs::write(dir.join("tasks.json"), TASKS).unwrap();
        fs::write(dir.join("projects.json"), PROJECTS).unwrap();
        fs::write(dir.join("notes/Old.md"), PAGE).unwrap();
        fs::write(dir.join("notes/Plain.md"), "No front matter").unwrap();
        let mut before = BTreeMap::new();
        files(&dir, &mut before);
        let mut ws = open(&dir);
        assert!(ws.notices.is_empty(), "{:?}", ws.notices);
        assert_eq!((ws.tasks.items().len(), ws.pages.iter().count()), (2, 2));
        rescan(&mut ws);
        ws.tick(Instant::now());
        ws.save_and_wait().unwrap();
        drop(ws);
        let same = |but: &str| {
            for (path, bytes) in before.iter().filter(|(path, _)| !path.ends_with(but)) {
                assert_eq!(&fs::read(path).unwrap(), bytes, "{path:?}");
            }
        };
        same("none");
        assert!(!dir.join(hidden_dir()).join("history").exists());

        // The list is written again with one change in it, and nothing else.
        let mut ws = open(&dir);
        ws.change::<Task>("Rename", &Id::parse("t_old1").unwrap(), |t| t.title = "Pay the rent".into());
        ws.save_and_wait().unwrap();
        drop(ws);
        same("tasks.json");
        let text = fs::read_to_string(dir.join("tasks.json")).unwrap();
        let changed = |line: &&str| !line.contains("updated") && !line.contains("rev");
        let wanted = TASKS.replace("Pay rent", "Pay the rent");
        assert_eq!(
            text.lines().filter(changed).collect::<Vec<_>>(),
            wanted.lines().filter(changed).collect::<Vec<_>>()
        );
    }
}
