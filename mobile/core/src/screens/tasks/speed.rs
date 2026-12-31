use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::app::{App, Event, Host, Room, Route};

struct Quiet;

impl Host for Quiet {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().count() as f32 * 0.6 * size
    }

    fn key_get(&self, _: String) -> Option<String> {
        None
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

const BIG: &str = "demo/big";

fn stream(bytes: usize, tag: &str, least: usize) -> (usize, Duration, Duration) {
    let data = std::env::temp_dir().join(format!("vouy-speed-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let mut app = App::new(Arc::new(Quiet), &data.display().to_string(), &data.join("cache").display().to_string(), "Test").expect("app");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XTasks".into()) });
    app.settle(Duration::from_secs(3));
    let task = app.task(BIG).expect("the long task");
    task.clone().watch();
    app.settle(Duration::from_secs(3));
    app.open(Route::Task(BIG.into()));
    app.settle(Duration::from_secs(3));
    let rows = task.view(0).order.len();
    assert!(rows >= 2000, "only {rows} rows");
    crate::demo::with_long_answer(bytes);
    task.clone().send("big".into(), vec![]);
    let mut took = Vec::new();
    let mut seen = task.view(u64::MAX).rev;
    let end = Instant::now() + Duration::from_secs(60);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(2));
        let rev = task.view(u64::MAX).rev;
        if rev == seen {
            if took.len() > least && task.view(u64::MAX).state == crate::core::TaskState::Idle {
                break;
            }
            continue;
        }
        seen = rev;
        let began = Instant::now();
        app.event(Event::Woke);
        took.push(began.elapsed());
    }
    crate::demo::with_long_answer(0);
    let _ = std::fs::remove_dir_all(&data);
    assert!(took.len() > least, "only {} updates", took.len());
    took.sort();
    (took.len(), took[took.len() / 2], took[took.len() - 1])
}

#[test]
fn long_tasks_stream_quickly() {
    crate::demo::with_big_task(true);
    let (n, middle, slowest) = stream(0, "short", 20);
    eprintln!("{n} updates, middle {middle:?}, slowest {slowest:?}");
    assert!(middle < Duration::from_millis(4), "a streamed update took {middle:?}");
    let (n, middle, slowest) = stream(200_000, "long", if cfg!(debug_assertions) { 8 } else { 20 });
    eprintln!("200 KB answer: {n} updates, middle {middle:?}, slowest {slowest:?}");
    let most = if cfg!(debug_assertions) { 120 } else { 8 };
    assert!(middle < Duration::from_millis(most), "a streamed update of a long answer took {middle:?}");
    crate::demo::with_big_task(false);
}
