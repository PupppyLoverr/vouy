//! Changes a workspace at random until it is killed, and looks afterwards what
//! is left of it. Used by `scripts/crash.sh`.
//! Usage: crash run <folder> <ledger> <seed>, then crash check <folder> <ledger>

use core_model::calendar::{Event, When};
use core_model::canvas::{Info, Kind, Node};
use core_model::history::Author;
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::tasks::Task;
use core_model::{Actor, Id, Ref, RefKind, Workspace, store::Writer, time};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

const UNREADABLE: &str = "UNREADABLE";

/// Everything there is, by its id. Things in the trash have no words.
type Things = BTreeMap<String, Option<String>>;

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides.max(1)
    }

    fn pick<T: Clone>(&mut self, from: &[T]) -> Option<T> {
        (!from.is_empty()).then(|| from[self.roll(from.len())].clone())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let words: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    match words[..] {
        ["run", folder, ledger, seed] => run(Path::new(folder), ledger, seed.parse().expect("a number")),
        ["check", folder, ledger] => check(Path::new(folder), ledger),
        _ => panic!("crash run <folder> <ledger> <seed>, or crash check <folder> <ledger>"),
    }
}

fn run(folder: &Path, ledger: &str, seed: u64) {
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut ledger = File::create(ledger).expect("the ledger can be written");
    let mut ws = Workspace::open(folder, Writer::threaded(Arc::new(|| {}))).expect("the folder opens");
    for turn in 0.. {
        for part in 0..1 + dice.roll(6) {
            change(&mut ws, &mut dice, turn * 10 + part);
        }
        ws.save();
        if dice.roll(3) == 0 {
            ws.save_and_wait().expect("everything is saved");
            let line = serde_json::to_string(&things(&mut ws)).expect("it can be written");
            ledger.write_all(format!("{line}\n").as_bytes()).expect("the ledger can be written");
        }
    }
}

fn change(ws: &mut Workspace, dice: &mut Dice, n: usize) {
    let projects: Vec<Id> = ws.projects.items().iter().map(|p| p.id.clone()).collect();
    match dice.roll(16) {
        0 | 1 => {
            ws.put("Add", Task { project: dice.pick(&projects), ..Task::new(format!("task {n}")) });
        }
        2 => {
            let start = time::today().at(9, 0, 0, 0);
            let when = When::Time { start, end: start.date().at(10, 0, 0, 0), zone: "UTC".into() };
            ws.put("Add", Event { project: dice.pick(&projects), ..Event::new(format!("event {n}"), when) });
        }
        3 => {
            ws.put("Add", Project::new(format!("project {n}"), Tint::Green));
        }
        4 | 5 => {
            let shelf = if n.is_multiple_of(2) { Shelf::Notes } else { Shelf::Documents };
            ws.pages.create(shelf, "", &format!("page {n}"), &format!("text {n}"));
        }
        6 => {
            let canvas = ws.boards.create(Info::new(format!("canvas {n}")));
            add_card(ws, &canvas, n);
        }
        7 => {
            let canvases: Vec<Id> = ws.boards.list().iter().map(|b| b.info.id.clone()).collect();
            if let Some(canvas) = dice.pick(&canvases) {
                add_card(ws, &canvas, n);
            }
        }
        8 => {
            let pages: Vec<Id> = ws.pages.iter().map(|p| p.id.clone()).collect();
            if let Some(page) = dice.pick(&pages) {
                let text = ws.pages.body(&page).unwrap_or_default();
                ws.pages.set_body(&page, &format!("{text} +{n}"), Author::You);
            }
        }
        9..=12 => {
            let mut left = everything(ws);
            let count = if dice.roll(4) == 0 { 1 + dice.roll(8) } else { 1 };
            let some: Vec<Ref> = (0..count.min(left.len())).map(|_| left.swap_remove(dice.roll(left.len()))).collect();
            ws.remove(&some);
        }
        13 | 14 => {
            let entries: Vec<Id> = ws.trash.entries().iter().map(|e| e.id.clone()).collect();
            if let Some(entry) = dice.pick(&entries) {
                ws.restore(&entry);
            }
        }
        _ if ws.next_undo().is_some_and(|step| step.starts_with("Delete")) => {
            ws.undo();
            if dice.roll(3) == 0 {
                ws.redo();
            }
        }
        _ => {}
    }
}

fn add_card(ws: &mut Workspace, canvas: &Id, n: usize) {
    let Ok(board) = ws.boards.open(canvas, &mut Vec::new()) else { return };
    let mut draft = board.edit(Actor::Human, "Add");
    draft.put(Node::new(Kind::Card { title: format!("card {n}"), text: String::new() }, n as f64, 0.0));
    draft.commit().expect("a card can be added");
}

fn everything(ws: &Workspace) -> Vec<Ref> {
    let tasks = ws.tasks.items().iter().map(|t| Ref::new(RefKind::Task, t.id.clone()));
    let events = ws.events.items().iter().map(|e| Ref::new(RefKind::Event, e.id.clone()));
    let projects = ws.projects.items().iter().map(|p| Ref::new(RefKind::Project, p.id.clone()));
    let pages = ws.pages.iter().map(|p| Ref::new(p.shelf.kind(), p.id.clone()));
    let canvases = ws.boards.list().into_iter().map(|b| Ref::new(RefKind::Canvas, b.info.id.clone()));
    tasks.chain(events).chain(projects).chain(pages).chain(canvases).collect()
}

fn things(ws: &mut Workspace) -> Things {
    let mut out: Things = ws.trash.entries().iter().map(|e| (e.item.to_string(), None)).collect();
    for thing in everything(ws) {
        let words = match thing.kind {
            RefKind::Note | RefKind::Document => ws.pages.body(&thing.id).map(|text| text.to_string()),
            // As many letters as cards, so that more cards begin with fewer.
            RefKind::Canvas => {
                ws.boards.open(&thing.id, &mut Vec::new()).ok().map(|board| "x".repeat(board.nodes().count()))
            }
            _ => ws.title_of(&thing),
        };
        out.insert(thing.id.to_string(), Some(words.unwrap_or(UNREADABLE.into())));
    }
    out
}

/// Nothing that was saved may be gone, and no text may be older than it was.
fn check(folder: &Path, ledger: &str) {
    let ledger = std::fs::read_to_string(ledger).unwrap_or_default();
    let saved = ledger.split_inclusive('\n').rfind(|line| line.ends_with('\n'));
    let saved: Things = saved.map(|line| serde_json::from_str(line).expect("a whole line")).unwrap_or_default();
    let mut ws = Workspace::open(folder, Writer::inline()).expect("the folder opens again");
    let now = things(&mut ws);
    let mut problems: Vec<String> = ws.notices.iter().map(|notice| format!("{notice:?}")).collect();
    for (id, words) in &now {
        if words.as_deref() == Some(UNREADABLE) {
            problems.push(format!("{id} cannot be read"));
        }
    }
    for (id, before) in &saved {
        match (before, now.get(id)) {
            (_, None) => problems.push(format!("{id} is gone: {before:?}")),
            (Some(before), Some(Some(after))) if !after.starts_with(before) => {
                problems.push(format!("{id} is older: {before:?}, now {after:?}"));
            }
            _ => {}
        }
    }
    let projects = ws.tasks.items().iter().map(|t| &t.project).chain(ws.events.items().iter().map(|e| &e.project));
    for project in projects.flatten().filter(|p| ws.projects.get(p).is_none()) {
        problems.push(format!("something is in the project {project}, which is not there"));
    }
    // Every change adds words, so each version goes on from the one before.
    for page in ws.pages.iter().map(|p| p.id.clone()).collect::<Vec<_>>() {
        let mut texts: Vec<Arc<str>> = ws.pages.versions(&page, &ws.writer).into_iter().map(|v| v.text).collect();
        texts.insert(0, ws.pages.body(&page).unwrap_or_default());
        if texts.windows(2).any(|pair| !pair[0].starts_with(&*pair[1])) {
            problems.push(format!("the versions of {page} are out of order: {texts:?}"));
        }
    }
    println!("{} things were saved, {} are there, {} problems", saved.len(), now.len(), problems.len());
    problems.iter().for_each(|problem| println!("  {problem}"));
    std::process::exit(i32::from(!problems.is_empty()));
}
