use std::collections::HashSet;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};

use vouy_mobile::app::{App, Cmd, Did, Event, Host, Mode, Room, Route};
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

static TURN: RwLock<()> = RwLock::new(());

fn beside() -> RwLockReadGuard<'static, ()> {
    TURN.read().unwrap_or_else(|e| e.into_inner())
}

fn alone() -> RwLockWriteGuard<'static, ()> {
    TURN.write().unwrap_or_else(|e| e.into_inner())
}

fn start(name: &str, w: f32, h: f32) -> App {
    static OPENED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("vouy-walk-{}-{name}-{w}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let room = Room { w, h, top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: w > 700., zone: 0, screen: Some("XHome".into()) });
    app.settle(Duration::from_millis(500));
    app
}

fn routes() -> Vec<Route> {
    let task = || "demo/button".to_string();
    let aurora = || "/work/aurora".to_string();
    vec![
        Route::Welcome,
        Route::Scan,
        Route::Home,
        Route::Tasks,
        Route::Crew,
        Route::More,
        Route::Side,
        Route::Write,
        Route::Who,
        Route::Attach("new".into()),
        Route::Model("new".into()),
        Route::Commands("new".into()),
        Route::Task(task()),
        Route::Task("demo/release".into()),
        Route::Task("demo/pricing".into()),
        Route::Task("demo/rain".into()),
        Route::TaskMenu(task()),
        Route::Plan(task()),
        Route::SideChat(task()),
        Route::Search,
        Route::Needs,
        Route::History,
        Route::Pages,
        Route::Voice(None),
        Route::VoicePick,
        Route::Tides,
        Route::Tide(None),
        Route::Flock(None),
        Route::Projects,
        Route::Project(aurora()),
        Route::Worktrees(aurora()),
        Route::Changes(aurora()),
        Route::Commit(aurora()),
        Route::Undo(aurora()),
        Route::Files(aurora(), String::new()),
        Route::File(aurora(), "src/ui/card.rs".into()),
        Route::Browser(None),
        Route::Sim,
        Route::Studio,
        Route::Chat("crew:scout".into()),
        Route::Everyone,
        Route::Mate("crew:scout".into()),
        Route::NewMate,
        Route::NewTeam,
        Route::Extensions,
        Route::Skills,
        Route::Helpers,
        Route::Hooks,
        Route::Connectors,
        Route::Memory,
        Route::Usage,
        Route::Today,
        Route::Pet,
        Route::Archive,
        Route::Runtime,
        Route::Import,
        Route::Settings,
        Route::CrewLook,
        Route::Backdrop,
        Route::Adjust,
        Route::Colour,
        Route::Photo,
        Route::General,
        Route::Texts,
        Route::Alerts,
        Route::Servers,
        Route::Server("demo".into()),
        Route::Providers,
        Route::Own(None),
        Route::Security,
        Route::About,
        Route::Profile,
        Route::TeamAdmin,
    ]
}

fn words(app: &App) -> String {
    app.top_canvas().map(|c| c.words()).unwrap_or_default()
}

fn walk(w: f32, h: f32, light: bool) {
    let _turn = beside();
    let mut app = start(if light { "light" } else { "dark" }, w, h);
    if light {
        app.set_style(|s| s.mode = Mode::Light);
    }
    let mut unbuilt = Vec::new();
    for route in routes() {
        app.open(route.clone());
        app.settle(Duration::from_millis(400));
        if words(&app).contains("Not built yet") {
            unbuilt.push(format!("{route:?}"));
        }
        assert!(app.top_canvas().is_some_and(|c| !c.list().is_empty()), "{route:?} draws nothing at {w}");
        let bad = app.faults();
        assert!(bad.is_empty(), "{route:?} can't read its answers: {bad:?}");
        app.open(Route::Home);
    }
    if std::env::var_os("VOUY_ALL_BUILT").is_some() {
        assert!(unbuilt.is_empty(), "not built: {unbuilt:?}");
    }
}

#[test]
fn every_screen_opens_on_a_small_phone() {
    walk(320., 568., false);
}

#[test]
fn every_screen_opens_in_light() {
    walk(430., 932., true);
}

#[test]
fn every_screen_opens_on_a_tablet() {
    walk(1194., 834., false);
}

#[test]
fn everything_can_be_pressed() {
    let _turn = beside();
    let mut app = start("press", 390., 844.);
    let mut silent = Vec::new();
    let end = Instant::now() + Duration::from_secs(50);
    for route in routes() {
        app.open(route.clone());
        app.settle(Duration::from_millis(300));
        let all: Vec<(u64, String)> = app
            .top_canvas()
            .into_iter()
            .flat_map(|c| c.list())
            .filter(|i| i.acts & act::TAP != 0 && i.acts & act::SCRIM == 0)
            .map(|i| (i.id, i.label.clone()))
            .collect();
        let mut seen = HashSet::new();
        for (item, label) in all {
            if Instant::now() > end || !seen.insert(item) {
                continue;
            }
            app.open(Route::Home);
            app.open(route.clone());
            app.settle(Duration::from_millis(80));
            let Some(surface) = app.at_top() else { continue };
            if !app.top_canvas().is_some_and(|c| c.list().iter().any(|i| i.id == item)) {
                continue;
            }
            let before = words(&app);
            let mut cmds = app.event(Event::Did { surface, item, what: Did::Tap });
            cmds.extend(app.settle(Duration::from_millis(80)));
            let moved = cmds.iter().any(|c| !matches!(c, Cmd::Haptic { .. }));
            if !moved && before == words(&app) {
                silent.push(format!("{route:?}: {label}"));
            }
        }
        app.open(Route::Home);
    }
    let bad = app.faults();
    assert!(bad.is_empty(), "answers the screens can't read: {bad:?}");
    if std::env::var_os("VOUY_ALL_BUILT").is_some() {
        assert!(silent.is_empty(), "these do nothing: {silent:#?}");
    }
}

struct Later {
    fired: u32,
}

impl vouy_mobile::app::Screen for Later {
    fn view(&mut self, cx: &mut vouy_mobile::app::Cx) -> vouy_mobile::ui::Node {
        if self.fired == 0 {
            cx.after(5, |s: &mut Later, _| s.fired += 1);
        }
        vouy_mobile::ui::text(self.fired.to_string())
    }
}

#[test]
fn after_is_safe_from_view() {
    let mut app = start("after", 390., 844.);
    app.present(Later { fired: 0 }, vouy_mobile::app::How::Sheet);
    app.settle(Duration::from_millis(300));
    app.open(Route::Home);
    app.settle(Duration::from_millis(100));
}

#[test]
fn a_picked_photo_is_kept_and_gives_a_colour() {
    let mut app = start("photo", 390., 844.);
    let path = format!("{}/src/screens/code/sim.jpg", env!("CARGO_MANIFEST_DIR"));
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    app.open(Route::Photo);
    app.settle(Duration::from_millis(100));
    let picked = vouy_mobile::app::Picked { name: "sim.jpg".into(), mime: "image/jpeg".into(), path, size };
    app.event(Event::Files { files: vec![picked] });
    let until = Instant::now() + Duration::from_secs(5);
    while app.style().wall.tint.is_none() && Instant::now() < until {
        app.settle(Duration::from_millis(50));
    }
    let wall = app.style().wall;
    assert!(wall.photo.as_deref().is_some_and(|p| p.starts_with(&app.data.join("walls").display().to_string())), "{:?}", wall.photo);
    assert!(wall.tint.is_some());
}

fn field(app: &App) -> Option<u64> {
    app.top_canvas()?.list().into_iter().find(|i| matches!(i.kind, vouy_mobile::ui::Kind::Input { .. })).map(|i| i.id)
}

fn veiled(app: &App) -> bool {
    app.top_canvas().is_some_and(|c| c.list().iter().any(|i| i.label == "Hide the keyboard"))
}

#[test]
fn the_mention_list_keeps_the_same_text_field() {
    let _turn = beside();
    let dir = std::env::temp_dir().join(format!("vouy-walk-{}-mention", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XMention".into()) });
    app.settle(Duration::from_millis(500));
    let open = field(&app).expect("the chat has a text field");
    assert!(veiled(&app), "the list hides the chat");
    for (said, shown) in [("bring it back", false), ("bring it back @", true), ("bring it back @sc", true), ("", false)] {
        let surface = app.at_top().expect("a screen is open");
        app.event(Event::Did { surface, item: open, what: Did::Text { text: said.into() } });
        app.settle(Duration::from_millis(200));
        assert_eq!(veiled(&app), shown, "veil after {said:?}");
        assert_eq!(field(&app), Some(open), "the text field must stay the same after {said:?}");
    }
}

#[test]
fn a_sample_screen_stays_open_when_the_phone_comes_to_the_front() {
    let _turn = beside();
    let dir = std::env::temp_dir().join(format!("vouy-walk-{}-front", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XSecurity".into()) });
    let mut cmds = app.settle(Duration::from_millis(300));
    cmds.extend(app.event(Event::Front));
    assert!(!cmds.iter().any(|c| matches!(c, Cmd::Unlock { .. })));
    assert!(matches!(app.top_route(), Some(Route::Security)), "{:?}", app.top_route());
}

#[test]
fn the_sample_call_keeps_the_words_it_is_still_hearing() {
    let _turn = alone();
    let dir = std::env::temp_dir().join(format!("vouy-walk-{}-call", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: false, tablet: false, zone: 0, screen: Some("XVoice".into()) });
    let inks = |app: &App| {
        let all = app.top_canvas().map(|c| c.list()).unwrap_or_default();
        all.iter().filter_map(|i| if let vouy_mobile::ui::Kind::Text { inks, .. } = &i.kind { Some(inks.len()) } else { None }).max()
    };
    assert_eq!(inks(&app), Some(2));
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(300));
        app.event(Event::Front);
        app.settle(Duration::from_millis(100));
    }
    assert_eq!(inks(&app), Some(2));
}

#[test]
fn chats_follow_the_text_size_of_the_phone() {
    let _turn = alone();
    let size = |text: f32| {
        let dir = std::env::temp_dir().join(format!("vouy-walk-{}-size-{text}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let at = dir.display().to_string();
        let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., text, ..Default::default() };
        app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XTask".into()) });
        let tallest = |app: &App| {
            let all = app.top_canvas().map(|c| c.list()).unwrap_or_default();
            all.iter().filter(|i| matches!(&i.kind, vouy_mobile::ui::Kind::Text { runs, .. } if runs.len() > 3)).map(|i| i.h).fold(0., f32::max)
        };
        for _ in 0..50 {
            if tallest(&app) > 0. {
                break;
            }
            app.settle(Duration::from_millis(100));
        }
        tallest(&app)
    };
    let usual = size(0.);
    assert!(usual > 0., "the chat stayed empty");
    assert_eq!(usual, size(1.));
    assert!(size(1.35) > usual * 1.3, "{} is not larger than {usual}", size(1.35));
    assert_eq!(size(3.1), size(1.6));
}
