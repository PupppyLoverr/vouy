//! Times what the app does with a workspace that `seed` made, without the window.
//! Usage: cargo run --release -p core-model --example speed -- <folder>

use core_model::history::Author;
use core_model::pages::Shelf;
use core_model::search::{prepare, search};
use core_model::store::Writer;
use core_model::tasks::Task;
use core_model::{Actor, Workspace, backup};
use std::path::Path;
use std::time::{Duration, Instant};

const ROUNDS: usize = 9;

fn show(what: &str, mut run: impl FnMut(usize)) {
    show_timed(what, |round| {
        let since = Instant::now();
        run(round);
        since.elapsed()
    });
}

fn show_timed(what: &str, run: impl FnMut(usize) -> Duration) {
    let mut took: Vec<Duration> = (0..ROUNDS).map(run).collect();
    took.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    println!("{what}: {:.1} ms (slowest of {ROUNDS} {:.1} ms)", ms(took[ROUNDS / 2]), ms(took[ROUNDS - 1]));
}

fn main() {
    let folder = std::env::args().nth(1).expect("a folder that seed has filled");
    let folder = Path::new(&folder);
    let open = || Workspace::open(folder, Writer::inline()).expect("the folder opens");
    show("open the workspace", |_| drop(open()));

    let canvas = open().boards.list().first().expect("there is a canvas").info.id.clone();
    show_timed("open the canvas", |_| {
        let mut ws = open();
        let since = Instant::now();
        ws.boards.open(&canvas, &mut Vec::new()).expect("the canvas opens");
        since.elapsed()
    });

    let mut ws = open();
    let note = ws.pages.shelf(Shelf::Notes).first().expect("there is a note").id.clone();
    let text = ws.pages.body(&note).expect("the note is read").to_string();
    show("change a note and write it to disk", |round| {
        ws.pages.set_body(&note, &format!("{text}\n{round}"), Author::You);
        ws.save_and_wait().expect("it is saved");
    });
    let task = ws.tasks.items().first().expect("there is a task").id.clone();
    show("change a task and write it to disk", |round| {
        ws.change::<Task>("Rename", &task, |t| t.title = format!("Round {round}"));
        ws.save_and_wait().expect("it is saved");
    });
    show("move an object on the canvas and write it to disk", |round| {
        let board = ws.boards.open(&canvas, &mut Vec::new()).expect("the canvas opens");
        let id = board.nodes().next().expect("there is an object").id.clone();
        let mut draft = board.edit(Actor::Human, "Move");
        draft.update(&id, |n| n.x = round as f64);
        draft.commit().expect("it is valid");
        ws.save_and_wait().expect("it is saved");
    });
    drop(ws);

    show("read everything for the search", |_| {
        let mut ws = open();
        while !prepare(&mut ws, Duration::from_secs(1)) {}
    });
    let mut ws = open();
    while !prepare(&mut ws, Duration::from_secs(1)) {}
    let queries = ["garden", "quiet or", "\"river copper\"", "lantern 41"];
    show("search for a word", |round| {
        std::hint::black_box(search(&mut ws, queries[round % queries.len()], 50));
    });
    let backup = folder.with_extension("zip");
    show("export everything", |_| {
        backup::export(&mut ws, &backup).expect("it is exported");
    });
    show("restore the export", |round| {
        backup::restore(&backup, &folder.with_extension(format!("restored-{round}"))).expect("it is restored");
    });
}
