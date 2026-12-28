//! Measures the Zig loops against plain Rust, and whole layouts:
//! `cargo run --release -p geometry --example bench`

use geometry::{Body, Guide, Points, Rect, Rects, Snap, organic, push};
use reference::Dice;
use std::hint::black_box;
use std::time::Instant;

#[allow(dead_code)]
#[path = "../reference.rs"]
mod reference;

const RUNS: usize = 301;
/// A new view for every run, or the processor learns the answer by heart.
const VIEWS: usize = 64;
/// Places that `organic` asks about in one call.
const PLACES: usize = 16;

fn median(runs: usize, mut run: impl FnMut(usize)) -> f64 {
    let time = |i| {
        let start = Instant::now();
        run(i);
        start.elapsed().as_secs_f64() * 1e6
    };
    let mut times: Vec<f64> = (0..runs).map(time).collect();
    times.sort_by(f64::total_cmp);
    times[runs / 2]
}

fn row(name: &str, count: usize, zig: f64, rust: f64, branch_free: Option<f64>) {
    let times = |rust: f64| format!("{rust:9.1} {:6.1}x", rust / zig);
    let branch_free = branch_free.map(times).unwrap_or_default();
    println!("{name:22}{count:>7}{zig:9.1}  {} {branch_free}", times(rust));
}

/// The best plain Rust found for `touching`: no branch per box.
fn touching_branch_free(columns: &[Vec<f64>; 4], view: Rect, out: &mut Vec<u32>) {
    let [x0, y0, x1, y1] = columns;
    out.clear();
    out.resize(x0.len(), 0);
    let slots = out.as_mut_slice();
    let mut found = 0;
    for (slot, (((x0, y0), x1), y1)) in x0.iter().zip(y0).zip(x1).zip(y1).enumerate() {
        let hit = (*x0 <= view.x1) & (*x1 >= view.x0) & (*y0 <= view.y1) & (*y1 >= view.y0);
        if let Some(end) = slots.get_mut(found) {
            *end = slot as u32;
        }
        found += usize::from(hit);
    }
    out.truncate(found);
}

fn boxes(count: usize) {
    let mut dice = Dice::new(1);
    let side = (count as f64).sqrt() * 400.0;
    let mut card = || {
        let (x, y) = (dice.roll() * side, dice.roll() * side);
        Rect::new(x, y, x + 80.0 + dice.roll() * 300.0, y + 40.0 + dice.roll() * 200.0)
    };
    let boxes: Vec<Rect> = (0..count).map(|_| card()).collect();
    let moving: Vec<Rect> = (0..VIEWS).map(|_| card()).collect();
    let mut rects = Rects::default();
    boxes.iter().for_each(|b| rects.push(*b));
    let columns = [|b: &Rect| b.x0, |b: &Rect| b.y0, |b: &Rect| b.x1, |b: &Rect| b.y1]
        .map(|pick| boxes.iter().map(pick).collect::<Vec<f64>>());
    let mut out = Vec::with_capacity(count);

    let views = |wide: f64| moving.iter().map(|b| b.grow(wide / 2.0)).collect::<Vec<Rect>>();
    for (name, views) in [("one screen", views(2000.0)), ("half", views(side * 0.7)), ("all", views(side * 3.0))] {
        row(
            &format!("touching, {name}"),
            count,
            median(RUNS, |i| rects.touching(black_box(views[i % VIEWS]), black_box(&mut out))),
            median(RUNS, |i| reference::touching(&boxes, black_box(views[i % VIEWS]), black_box(&mut out))),
            Some(median(RUNS, |i| touching_branch_free(&columns, black_box(views[i % VIEWS]), black_box(&mut out)))),
        );
    }
    row(
        "snap",
        count,
        median(RUNS, |i| _ = black_box(rects.snap(black_box(moving[i % VIEWS]), 6.0, &[7]))),
        median(RUNS, |i| _ = black_box(reference::snap(&boxes, black_box(moving[i % VIEWS]), 6.0, &[7]))),
        None,
    );
}

fn pushes(count: usize) {
    let mut dice = Dice::new(2);
    let mut from = Points::default();
    for _ in 0..count {
        from.add(dice.around(100.0) as f32, dice.around(100.0) as f32, dice.roll() as f32);
    }
    let (x, y) = (from.x[..PLACES].to_vec(), from.y[..PLACES].to_vec());
    let (mut out_x, mut out_y) = ([0.0; PLACES], [0.0; PLACES]);
    row(
        "push, 16 places",
        count,
        median(RUNS, |_| push(black_box(&from), &x, &y, 0.05, &mut out_x, &mut out_y)),
        median(RUNS, |_| {
            for i in 0..PLACES {
                (out_x[i], out_y[i], _) = reference::push(black_box(&from), x[i], y[i], 0.05);
            }
            black_box((&mut out_x, &mut out_y));
        }),
        None,
    );
}

fn layout(count: u32) {
    let mut dice = Dice::new(3);
    let links: Vec<(u32, u32)> = (1..count).map(|i| ((dice.roll() * f64::from(i)) as u32, i)).collect();
    let mut card = |_| Body { x: dice.around(2e3), y: dice.around(2e3), w: 200.0, h: 80.0, fixed: false };
    let bodies: Vec<Body> = (0..count).map(&mut card).collect();
    let time = median(9, |_| organic(black_box(&mut bodies.clone()), &links, 24.0));
    println!("{count:7} linked bodies {:9.1} ms", time / 1000.0);
}

fn main() {
    println!("median of {RUNS} runs in microseconds, and how many times faster Zig is");
    println!("{:22}{:>7}{:>9}  {:>9}{:8} {:>9}", "", "boxes", "Zig", "Rust", "", "Rust without branches");
    for count in [1_000, 10_000, 50_000] {
        boxes(count);
        pushes(count);
    }
    println!("\norganic, median of 9 runs");
    [100, 500, 2_000].into_iter().for_each(layout);
}
