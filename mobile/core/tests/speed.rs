use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;
use vouy_mobile::app::{App, Did, Event, Host, Room, Route};
use vouy_mobile::ui::Kind;

struct Quiet;

impl Host for Quiet {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.55
    }

    fn key_get(&self, _: String) -> Option<String> {
        Some("k".into())
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

const ROOM: Room = Room { w: 390., h: 844., top: 47., right: 0., bottom: 34., left: 0., text: 1., bold: false };

fn slow() -> f32 {
    if cfg!(debug_assertions) { 12. } else { 1. }
}

fn fill(dir: &Path, tasks: usize, port: u16, busy: bool) {
    std::fs::create_dir_all(dir.join("tasks")).expect("a folder");
    let servers = json!([
        {"id": "office", "url": format!("vouy://127.0.0.1:{port}/"), "name": "Office Mac mini", "provider": "claude", "agreed": true},
        {"id": "home", "url": format!("vouy://127.0.0.1:{port}/"), "name": "Home laptop", "provider": "codex", "agreed": true},
    ]);
    std::fs::write(dir.join("servers.json"), servers.to_string()).expect("servers");
    let state = |i: usize| match i % 50 {
        0 if busy => "Working",
        1 => "Waiting",
        7 => "Failed",
        _ => "Idle",
    };
    for (n, id) in ["office", "home"].into_iter().enumerate() {
        let rows: Vec<_> = (0..tasks / 2)
            .map(|i| {
                json!({"session": format!("s{i}"), "title": format!("Task {i} on {id}: tidy the settings page and the tests"), "cwd": format!("/work/project-{}", i % 12),
                    "state": state(i), "detail": null, "updated": 1_767_000_000 - (i * 2 + n) as i64 * 60, "more": {"files": i % 5}})
            })
            .collect();
        let shelf = json!({"rows": rows, "folders": ["aurora", "site"], "work": "/work", "options": null});
        std::fs::write(dir.join(format!("shelf-{id}.json")), shelf.to_string()).expect("shelf");
    }
}

fn data(name: &str) -> (std::path::PathBuf, TcpListener) {
    let dir = std::env::temp_dir().join(format!("vouy-speed-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let silent = TcpListener::bind("127.0.0.1:0").expect("a port");
    fill(&dir, 2000, silent.local_addr().expect("a port").port(), name != "idle");
    (dir, silent)
}

fn open(dir: &Path) -> App {
    let at = dir.display().to_string();
    App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens")
}

fn start(app: &mut App) -> usize {
    let cmds = app.event(Event::Start { room: ROOM, dark: true, still: true, tablet: false, zone: 0, screen: None });
    cmds.len()
}

fn scroller(app: &App) -> Option<(u64, f32)> {
    let canvas = app.top_canvas()?;
    canvas.list().iter().filter_map(|i| match i.kind { Kind::Scroll { ch, .. } => Some((i.id, ch)), _ => None }).max_by(|a, b| a.1.total_cmp(&b.1))
}

fn middle(mut took: Vec<Duration>) -> (Duration, Duration) {
    took.sort();
    (took[took.len() / 2], took[took.len() * 95 / 100])
}

#[test]
fn a_cold_start_with_two_thousand_tasks_is_quick() {
    let (dir, _silent) = data("start");
    let began = Instant::now();
    let mut app = open(&dir);
    let made = began.elapsed();
    let cmds = start(&mut app);
    let first = began.elapsed();
    eprintln!("start: app {made:?}, first frame {first:?}, {cmds} commands");
    assert!(cmds > 0);
    assert!(app.tasks().len() == 2000);
    assert!(first.as_secs_f32() * 1000. < 40. * slow(), "the first frame took {first:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn scrolling_two_thousand_tasks_stays_smooth() {
    let (dir, _silent) = data("scroll");
    let mut app = open(&dir);
    start(&mut app);
    app.open(Route::Tasks);
    app.settle(Duration::from_millis(200));
    let surface = app.at_top().expect("a screen");
    let (item, ch) = scroller(&app).expect("a list");
    assert!(ch > 20_000., "the list is only {ch} tall");
    let mut took = Vec::new();
    let mut at = 0.;
    while at < 30_000_f32.min(ch - 900.) {
        at += 37.;
        let began = Instant::now();
        app.event(Event::Did { surface, item, what: Did::Roll { at, hand: true } });
        took.push(began.elapsed());
    }
    let (mid, high) = middle(took);
    eprintln!("scroll: middle {mid:?}, 95th {high:?}");
    assert!(mid.as_secs_f32() * 1000. < 4. * slow(), "a scroll step took {mid:?}");
    assert!(high.as_secs_f32() * 1000. < 16. * slow(), "one in twenty scroll steps took {high:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn typing_a_long_draft_stays_smooth() {
    let (dir, _silent) = data("type");
    let mut app = open(&dir);
    start(&mut app);
    app.open(Route::Write);
    app.settle(Duration::from_millis(200));
    let surface = app.at_top().expect("a screen");
    let field = app.top_canvas().and_then(|c| c.list().iter().find(|i| matches!(i.kind, Kind::Input { .. })).map(|i| i.id)).expect("a field");
    let line = "Make the settings page line up and check it with large text, then run the tests. ";
    let mut text = String::new();
    let mut took = Vec::new();
    for i in 0..400 {
        text.push_str(&line[i % 8 * 10..i % 8 * 10 + 10]);
        if i % 9 == 8 {
            text.push('\n');
        }
        let began = Instant::now();
        app.event(Event::Did { surface, item: field, what: Did::Text { text: text.clone() } });
        took.push(began.elapsed());
    }
    let (mid, high) = middle(took);
    eprintln!("typing {} chars: middle {mid:?}, 95th {high:?}", text.len());
    assert!(mid.as_secs_f32() * 1000. < 4. * slow(), "a key took {mid:?}");
    assert!(high.as_secs_f32() * 1000. < 16. * slow(), "one in twenty keys took {high:?}");
    let _ = std::fs::remove_dir_all(dir);
}

struct Counting(Arc<AtomicUsize>);

impl Host for Counting {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.55
    }

    fn key_get(&self, _: String) -> Option<String> {
        Some("k".into())
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

#[test]
fn nothing_ticks_while_nothing_moves() {
    let (dir, _silent) = data("idle");
    let woke = Arc::new(AtomicUsize::new(0));
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Counting(woke.clone())), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    app.event(Event::Start { room: ROOM, dark: true, still: false, tablet: false, zone: 0, screen: None });
    for route in [Route::Home, Route::Tasks] {
        app.open(route.clone());
        let end = Instant::now() + Duration::from_secs(1);
        while Instant::now() < end {
            app.settle(Duration::from_millis(100));
        }
        let before = woke.load(Ordering::Relaxed);
        let end = Instant::now() + Duration::from_secs(3);
        let mut drawn = 0;
        while Instant::now() < end {
            let got = app.settle(Duration::from_millis(100));
            drawn += got.iter().filter(|c| matches!(c, vouy_mobile::app::Cmd::Draw { .. })).count();
            std::thread::sleep(Duration::from_millis(50));
        }
        let woken = woke.load(Ordering::Relaxed) - before;
        eprintln!("still {route:?}: {woken} wake-ups, {drawn} draws in 3 s");
        assert!(woken <= 1 && drawn == 0, "on a still {route:?} screen the core woke {woken} times and drew {drawn} times in 3 s");
    }
    let _ = std::fs::remove_dir_all(dir);
}
