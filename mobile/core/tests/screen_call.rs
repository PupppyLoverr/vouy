use std::sync::Arc;
use std::time::{Duration, Instant};

use vouy_mobile::app::{App, Did, Event, Host, Room, Route};
use vouy_mobile::ui::act;

struct Quiet;

impl Host for Quiet {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().count() as f32 * size
    }

    fn key_get(&self, _: String) -> Option<String> {
        None
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

fn start(name: &str, w: f32, h: f32) -> App {
    let dir = std::env::temp_dir().join(format!("vouy-walk-{}-{name}-{w}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let room = Room { w, h, top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: w > 700., zone: 0, screen: Some("XHome".into()) });
    app.settle(Duration::from_millis(500));
    app
}

fn words(app: &App) -> String {
    app.top_canvas().map(|c| c.words()).unwrap_or_default()
}

fn press(app: &mut App, label: &str) {
    let surface = app.at_top().expect("a screen is open");
    let item = app.top_canvas().and_then(|c| c.list().into_iter().find(|i| i.label == label && i.acts & act::TAP != 0).map(|i| i.id));
    let item = item.unwrap_or_else(|| panic!("nothing is called {label}: {}", words(app)));
    app.event(Event::Did { surface, item, what: Did::Tap });
    app.settle(Duration::from_millis(200));
}

fn wait_for(app: &mut App, what: &str, ok: impl Fn(&mut App) -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !ok(app) {
        assert!(Instant::now() < until, "never came: {what}. The screen says: {}", words(app));
        app.event(Event::Front);
        app.settle(Duration::from_millis(100));
    }
}

fn last_said(app: &App, id: &str) -> Option<(String, u32)> {
    let v = app.task(id)?.view(0);
    v.changed.iter().rev().find_map(|r| match &r.kind {
        vouy_mobile::view::RowKind::User { text, pictures, .. } => Some((text.clone(), *pictures)),
        _ => None,
    })
}

#[test]
fn the_call_shows_the_screen_speaks_with_it_and_lets_it_click() {
    let mut app = start("screen", 390., 844.);
    vouy_mobile::core::play_day(Some(vouy_mobile::demo::NOW), false);
    app.open(Route::Voice(None));
    app.settle(Duration::from_millis(300));
    app.core.calls();
    press(&mut app, "Look at my screen");
    let picture = |app: &mut App| app.top_canvas().is_some_and(|c| c.list().iter().any(|i| matches!(&i.kind, vouy_mobile::ui::Kind::Image { src, .. } if src.contains("screen-"))));
    wait_for(&mut app, "the picture of the screen", |app| picture(app));
    assert!(words(&app).contains("Only looking. Tap to let it click."));
    assert!(app.top_canvas().is_some_and(|c| c.list().iter().any(|i| i.label == "Stop showing the screen")));
    let task = |app: &App| app.tasks().into_iter().find(|t| t.title.starts_with("Have a look at my screen")).map(|t| t.id);
    wait_for(&mut app, "the first words with the picture", |app| task(app).is_some_and(|id| last_said(app, &id).is_some()));
    let id = task(&app).expect("a task was started");
    assert_eq!(last_said(&app, &id), Some(("Have a look at my screen.".to_string(), 1)));
    wait_for(&mut app, "the first answer to start", |app| app.task(&id).is_some_and(|t| t.view(0).state == vouy_mobile::core::TaskState::Working));
    wait_for(&mut app, "the first answer", |app| app.task(&id).is_some_and(|t| t.view(0).state == vouy_mobile::core::TaskState::Idle));
    app.event(Event::Heard { text: "Which card is taller".into(), done: true });
    wait_for(&mut app, "spoken words with the picture", |app| last_said(app, &id).is_some_and(|s| s.0 == "Which card is taller"));
    assert_eq!(last_said(&app, &id).map(|s| s.1), Some(1));
    wait_for(&mut app, "the second answer to start", |app| app.task(&id).is_some_and(|t| t.view(0).state == vouy_mobile::core::TaskState::Working));
    wait_for(&mut app, "the second answer", |app| app.task(&id).is_some_and(|t| t.view(0).state == vouy_mobile::core::TaskState::Idle));
    press(&mut app, "Only looking. Tap to let it click.");
    wait_for(&mut app, "clicking on", |app| words(app).contains("It can click and type. Tap to only look."));
    app.event(Event::Heard { text: "Click the third one".into(), done: true });
    wait_for(&mut app, "the words with the help for the agent", |app| last_said(app, &id).is_some_and(|s| s.0.starts_with("Click the third one")));
    let (text, n) = last_said(&app, &id).unwrap_or_default();
    assert!(text.contains("screen-help.txt:") && text.contains("/usr/local/bin/vouy-server screen click 0.5 0.5") && n == 1, "{text}");
    wait_for(&mut app, "the other command, asked as usual", |app| words(app).contains("rm -rf build"));
    let log = app.task(&id).map(|t| t.view(0)).expect("the task");
    assert!(log.changed.iter().any(|r| matches!(&r.kind, vouy_mobile::view::RowKind::Steps { .. })), "the helper command ran");
    assert_eq!(log.asks.len(), 1);
    assert_eq!(log.asks[0].detail, "rm -rf build");
    press(&mut app, "Don't allow");
    app.core.calls();
    press(&mut app, "Stop showing the screen");
    wait_for(&mut app, "the card to go", |app| !picture(app));
    assert!(app.core.calls().iter().any(|c| c == "screen.watch"));
    assert!(!words(&app).contains("Only looking"));
    assert!(app.top_canvas().is_some_and(|c| c.list().iter().any(|i| i.label == "Look at my screen")));
}
