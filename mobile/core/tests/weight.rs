use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;

use serde_json::json;
use vouy_mobile::app::{App, Did, Event, Host, Room, Route};
use vouy_mobile::ui::Kind;

struct Counted;

static HELD: AtomicIsize = AtomicIsize::new(0);

unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        HELD.fetch_add(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        HELD.fetch_add(size as isize - layout.size() as isize, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static COUNTED: Counted = Counted;

struct Quiet;

impl Host for Quiet {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.55
    }

    fn key_get(&self, _: String) -> Option<String> {
        None
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

fn scroll(app: &mut App) {
    let Some(surface) = app.at_top() else { return };
    let Some((item, ch)) = app.top_canvas().and_then(|c| c.list().iter().filter_map(|i| match i.kind { Kind::Scroll { ch, .. } => Some((i.id, ch)), _ => None }).max_by(|a, b| a.1.total_cmp(&b.1))) else { return };
    for k in 0..30 {
        let at = (k as f32 * 500.).min((ch - 900.).max(0.));
        app.event(Event::Did { surface, item, what: Did::Roll { at, hand: true } });
    }
}

#[test]
fn a_long_session_does_not_grow() {
    let dir = std::env::temp_dir().join(format!("vouy-weight-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("tasks")).expect("a folder");
    std::fs::write(dir.join("servers.json"), json!([{"id": "office", "url": "vouy://127.0.0.1:9/", "name": "Office", "provider": "claude", "agreed": true}]).to_string()).expect("servers");
    let rows: Vec<_> = (0..2000).map(|i| json!({"session": format!("s{i}"), "title": format!("Task number {i} with a longer title to measure"), "cwd": "/work/aurora", "state": "Idle", "detail": null, "updated": 1_767_000_000 - i * 60})).collect();
    std::fs::write(dir.join("shelf-office.json"), json!({"rows": rows, "folders": [], "work": "/work", "options": null}).to_string()).expect("shelf");
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    app.event(Event::Start { room: Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() }, dark: true, still: true, tablet: false, zone: 0, screen: None });
    let mut held = Vec::new();
    for round in 0..8 {
        for r in [Route::Tasks, Route::Home, Route::More, Route::Crew] {
            app.open(r);
            app.settle(Duration::from_millis(2));
            scroll(&mut app);
        }
        for i in 0..40 {
            app.open(Route::Task(format!("office/s{}", round * 40 + i)));
            app.settle(Duration::from_millis(1));
            scroll(&mut app);
            if let Some(top) = app.at_top() {
                app.close_from(top);
            }
        }
        app.open(Route::Write);
        app.settle(Duration::from_millis(2));
        if let Some(top) = app.at_top() {
            app.close_from(top);
        }
        app.settle(Duration::from_millis(2));
        held.push(HELD.load(Ordering::Relaxed) / 1024);
    }
    eprintln!("KB held after each round: {held:?}");
    let (early, late) = (held[2], held[7]);
    assert!(late < early + early / 10 + 256, "{early} KB after round 3, {late} KB after round 8");
    let _ = std::fs::remove_dir_all(dir);
}
