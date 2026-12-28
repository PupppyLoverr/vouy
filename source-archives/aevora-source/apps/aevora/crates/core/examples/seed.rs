//! Fills an empty folder with a large made-up workspace, for measurements.
//! Usage: cargo run --release -p core-model --example seed -- <folder> [pages] [tasks] [events] [objects]

use core_model::calendar::{Event, When};
use core_model::canvas::{Edge, End, Info, Kind, Node};
use core_model::pages::Shelf;
use core_model::tasks::{Priority, Task};
use core_model::{Actor, Workspace, store::Writer, time};
use std::path::Path;

const WORDS: [&str; 16] = [
    "garden", "harvest", "north", "bridge", "paper", "signal", "window", "river", "copper", "letter", "quiet", "orbit",
    "market", "lantern", "field", "table",
];

fn words(seed: usize, count: usize) -> String {
    let pick = |i: usize| WORDS[(seed.wrapping_mul(31) + i * i * 7 + i * 3) % WORDS.len()];
    (0..count).map(pick).collect::<Vec<_>>().join(" ")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let count = |at: usize, or: usize| args.get(at).and_then(|v| v.parse().ok()).unwrap_or(or);
    let folder = args.get(1).expect("a folder to fill");
    let (pages, tasks, events, objects) = (count(2, 500), count(3, 1000), count(4, 500), count(5, 2000));
    let mut ws = Workspace::open(Path::new(folder), Writer::inline()).expect("the folder can be opened");
    let today = time::today();
    for i in 0..pages {
        let shelf = if i % 5 == 0 { Shelf::Documents } else { Shelf::Notes };
        let title = format!("{} {i}", words(i, 2));
        let body = format!("# {title}\n\n{}\n\n- {}\n- {}\n", words(i, 120), words(i + 1, 5), words(i + 2, 5));
        ws.pages.create(shelf, "", &title, &body);
    }
    for i in 0..tasks {
        let mut task = Task::new(format!("{} {i}", words(i, 4)));
        task.due = (i % 3 == 0).then(|| time::add_days(today, (i % 60) as i64 - 10));
        task.priority = if i % 7 == 0 { Priority::High } else { Priority::None };
        ws.put("Add", task);
    }
    for i in 0..events {
        let start = time::add_days(today, (i % 120) as i64 - 30).at((8 + i % 10) as i8, 0, 0, 0);
        let end = start.date().at((9 + i % 10) as i8, 0, 0, 0);
        let when = When::Time { start, end, zone: time::zone_name(&time::local_zone()) };
        ws.put("Add", Event::new(words(i, 3), when));
    }
    let canvas = ws.boards.create(Info::new("Large canvas"));
    let board = ws.boards.open(&canvas, &mut Vec::new()).expect("the canvas opens");
    let mut draft = board.edit(Actor::Human, "Fill");
    let side = (objects as f64).sqrt().ceil() as usize;
    let mut last = None;
    for i in 0..objects {
        let card = Kind::Card { title: words(i, 2), text: words(i, 8) };
        let id = draft.put(Node::new(card, (i % side) as f64 * 300.0, (i / side) as f64 * 200.0));
        if let Some(last) = last.replace(id.clone()).filter(|_| i % 3 == 0) {
            draft.put_edge(Edge::new(End::on(last), End::on(id)));
        }
    }
    draft.commit().expect("the objects are valid");
    ws.save_and_wait().expect("everything is saved");
    println!("{pages} pages, {tasks} tasks, {events} events, {objects} objects");
}
