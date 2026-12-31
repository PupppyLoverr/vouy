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

#[test]
fn a_long_task_streams_quickly() {
    crate::demo::with_big_task(true);
    let data = std::env::temp_dir().join(format!("vouy-speed-{}", std::process::id()));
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
    task.clone().send("big".into(), vec![]);
    let mut took = Vec::new();
    let mut seen = task.view(u64::MAX).rev;
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(2));
        let rev = task.view(u64::MAX).rev;
        if rev == seen {
            if took.len() > 40 && task.view(u64::MAX).state == crate::core::TaskState::Idle {
                break;
            }
            continue;
        }
        seen = rev;
        let began = Instant::now();
        app.event(Event::Woke);
        took.push(began.elapsed());
    }
    let _ = std::fs::remove_dir_all(&data);
    crate::demo::with_big_task(false);
    assert!(took.len() > 20, "only {} updates", took.len());
    took.sort();
    let middle = took[took.len() / 2];
    eprintln!("{} updates, middle {:?}, slowest {:?}", took.len(), middle, took[took.len() - 1]);
    assert!(middle < Duration::from_millis(4), "a streamed update took {middle:?}");
}

