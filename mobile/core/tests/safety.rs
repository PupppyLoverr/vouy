use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use vouy_mobile::app::{App, Cmd, Event, Host, Room, Route};

struct Quiet;

impl Host for Quiet {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.6
    }

    fn key_get(&self, _: String) -> Option<String> {
        None
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn start(name: &str, state: &str) -> App {
    let dir = std::env::temp_dir().join(format!("vouy-safety-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    std::fs::write(dir.join("app.json"), state).expect("the state file");
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test phone").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: None });
    app.settle(Duration::from_millis(200));
    app
}

fn words(app: &App) -> String {
    app.top_canvas().map(|c| c.words()).unwrap_or_default()
}

#[test]
fn a_locked_app_opens_nothing_until_unlocked() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = start("lock", r#"{"guard":{"face":true,"after":0}}"#);
    assert!(words(&app).contains("Vouy is locked"), "{}", words(&app));
    app.event(Event::Url { url: "vouy://task/office/s1".into() });
    app.event(Event::Note { id: r#"{"server":"office","session":"s1"}"#.into(), action: "open".into(), text: String::new() });
    app.settle(Duration::from_millis(100));
    assert!(words(&app).contains("Vouy is locked"), "a link opened over the lock: {}", words(&app));
    app.event(Event::Unlocked { yes: true });
    app.settle(Duration::from_millis(100));
    assert!(!words(&app).contains("Vouy is locked"));
    assert!(matches!(app.top_route(), Some(Route::Task(_) | Route::Tasks)), "{:?}", app.top_route());
}

#[test]
fn a_link_from_another_app_pairs_only_after_a_yes() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let ear = TcpListener::bind("127.0.0.1:0").expect("a port");
    ear.set_nonblocking(true).expect("nonblocking");
    let port = ear.local_addr().expect("an address").port();
    let mut app = start("pair", "{}");
    app.event(Event::Url { url: format!("vouy://127.0.0.1:{port}/?code=123456&pin=abc") });
    app.settle(Duration::from_millis(400));
    std::thread::sleep(Duration::from_millis(300));
    assert!(ear.accept().is_err(), "the phone called the server before the person said yes");
    let shown = words(&app);
    assert!(shown.contains(&format!("127.0.0.1:{port}")), "{shown}");
    assert!(app.press("Continue"), "{shown}");
    app.settle(Duration::from_millis(400));
    let mut called = false;
    for _ in 0..40 {
        if ear.accept().is_ok() {
            called = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(called, "a yes did not connect");
}

#[test]
fn links_inside_the_app_do_not_ask_twice() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let ear = TcpListener::bind("127.0.0.1:0").expect("a port");
    ear.set_nonblocking(true).expect("nonblocking");
    let port = ear.local_addr().expect("an address").port();
    let mut app = start("scan", "{}");
    app.open(Route::Confirm(format!("vouy://127.0.0.1:{port}/?code=123456&pin=abc")));
    let mut called = false;
    for _ in 0..40 {
        app.settle(Duration::from_millis(20));
        if ear.accept().is_ok() {
            called = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(called, "a scanned code should connect at once");
}

#[test]
fn widgets_hide_titles_when_the_app_is_locked() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = start("widgets", r#"{"guard":{"face":true,"after":0}}"#);
    app.core.start_demo();
    app.event(Event::Back);
    let cmds = app.settle(Duration::from_millis(300));
    let mut all: Vec<Cmd> = cmds;
    all.extend(app.event(Event::Front));
    all.extend(app.settle(Duration::from_millis(300)));
    let titles: Vec<String> = app.tasks().into_iter().map(|t| t.title).filter(|t| t.len() > 3).collect();
    assert!(!titles.is_empty());
    for c in &all {
        if let Cmd::Widgets { json } = c {
            for t in &titles {
                assert!(!json.contains(t.as_str()), "{t} shows on the widget: {json}");
            }
        }
    }
    app.event(Event::Unlocked { yes: true });
}

#[test]
fn only_sealed_notes_can_approve() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = start("note", "{}");
    app.core.start_demo();
    let id = r#"{"server":"demo","session":"release","run":"release","ask":"demo-ask","options":[{"kind":"allow_once","id":"allow_once"}]}"#;
    let mut cmds = app.event(Event::Note { id: id.into(), action: "allow".into(), text: String::new() });
    cmds.extend(app.settle(Duration::from_millis(500)));
    assert!(!cmds.iter().any(|c| matches!(c, Cmd::Notify { .. })), "{cmds:?}");
    assert!(matches!(app.top_route(), Some(Route::Task(_) | Route::Tasks)), "{:?}", app.top_route());
}

#[test]
fn a_plain_allow_from_the_lock_screen_waits_for_the_unlock() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = start("plain-allow", r#"{"guard":{"face":true,"after":0}}"#);
    app.core.start_demo();
    let id = r#"{"server":"demo","session":"release","run":"release","ask":"demo-ask"}"#;
    for action in ["allow", "deny"] {
        app.event(Event::Note { id: id.into(), action: action.into(), text: String::new() });
        app.settle(Duration::from_millis(100));
        assert!(words(&app).contains("Vouy is locked"), "{action} opened a task over the lock: {}", words(&app));
    }
    app.event(Event::Unlocked { yes: true });
    app.settle(Duration::from_millis(100));
    assert!(matches!(app.top_route(), Some(Route::Task(_) | Route::Tasks)), "{:?}", app.top_route());
}

const KEY: &str = "very-secret-key";

struct Holder;

impl Host for Holder {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.6
    }

    fn key_get(&self, _: String) -> Option<String> {
        Some(KEY.into())
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

#[test]
fn a_page_never_gets_the_server_key() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("vouy-safety-{}-proxy", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    std::fs::write(dir.join("servers.json"), r#"[{"id":"office","url":"vouy://127.0.0.1:9/?pin=abc","name":"Office","provider":null,"agreed":true}]"#).expect("servers");
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Holder), &at, &format!("{at}/cache"), "Test phone").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: None });
    assert_eq!(app.servers().len(), 1);
    app.open(Route::Browser(Some("http://localhost:39417/".into())));
    let mut cmds = app.settle(Duration::from_millis(200));
    cmds.extend(app.settle(Duration::from_millis(100)));
    let pages: Vec<String> = app.top_canvas().map(|c| c.list().into_iter().filter(|i| matches!(i.kind, vouy_mobile::ui::Kind::Web { .. })).map(|i| format!("{i:?}")).collect()).unwrap_or_default();
    assert!(!pages.is_empty(), "no page");
    assert!(std::net::TcpStream::connect(("127.0.0.1", 39_417)).is_ok(), "no door");
    for said in pages.iter().cloned().chain(cmds.iter().map(|c| format!("{c:?}"))) {
        assert!(!said.contains(KEY), "{said}");
    }
    let host = include_str!("../../ios/Vouy/Draw/Web.swift");
    assert!(!host.contains("ProxyConfiguration"));
    app.event(Event::Back);
    assert!(std::net::TcpStream::connect(("127.0.0.1", 39_417)).is_err(), "a door stayed open");
}

#[test]
fn pairing_again_drops_what_the_older_pairing_left() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let servers = r#"[{"id":"old","url":"vouy://127.0.0.1:9/?pin=abc","name":"Office","provider":null,"agreed":true},{"id":"new","url":"vouy://127.0.0.1:9/?pin=abd","name":"Office","provider":null,"agreed":false}]"#;
    let dir = std::env::temp_dir().join(format!("vouy-safety-{}-again", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    std::fs::write(dir.join("servers.json"), servers).expect("servers");
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test phone").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: None });
    app.draft("old/s1").text = "a plan for the old pairing".into();
    app.open(Route::Confirm("new".into()));
    app.settle(Duration::from_millis(100));
    assert!(app.press("Agree and connect"), "{}", words(&app));
    app.settle(Duration::from_millis(100));
    let ids: Vec<String> = app.servers().into_iter().map(|s| s.id).collect();
    assert_eq!(ids, vec!["new".to_string()]);
    assert!(!app.drafts.contains_key("old/s1"), "the older pairing's draft stayed");
}

#[test]
fn a_link_that_wakes_the_app_meets_the_lock_first() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = start("wake", r#"{"guard":{"face":true,"after":0}}"#);
    app.core.start_demo();
    app.event(Event::Unlocked { yes: true });
    app.settle(Duration::from_millis(100));
    assert!(!words(&app).contains("Vouy is locked"));
    app.event(Event::Back);
    app.settle(Duration::from_millis(50));
    app.event(Event::Url { url: "vouy://task/demo/release".into() });
    app.settle(Duration::from_millis(100));
    assert!(words(&app).contains("Vouy is locked"), "the link came before the lock: {}", words(&app));
    app.event(Event::Front);
    app.event(Event::Unlocked { yes: true });
    app.settle(Duration::from_millis(100));
    assert!(matches!(app.top_route(), Some(Route::Task(_))), "{:?}", app.top_route());
}

#[test]
fn the_mic_in_a_search_stops_when_the_screen_closes() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = start("dictate", "{}");
    app.core.start_demo();
    app.open(Route::Memory);
    app.settle(Duration::from_millis(200));
    let listen = |cmds: &[Cmd], on: bool| cmds.iter().any(|c| matches!(c, Cmd::Listen { on: o } if *o == on));
    assert!(app.press("Dictate"), "{}", words(&app));
    let cmds = app.settle(Duration::from_millis(100));
    assert!(listen(&cmds, true), "the mic did not start");
    assert!(app.top_canvas().and_then(|c| c.find("Use it")).is_some(), "the search does not show that it listens");
    app.event(Event::Heard { text: "staging notes".into(), done: true });
    assert!(app.press("Use it"));
    let cmds = app.settle(Duration::from_millis(100));
    assert!(listen(&cmds, false));
    let typed = app.top_canvas().map(|c| c.list().iter().any(|i| matches!(&i.kind, vouy_mobile::ui::Kind::Input { text, .. } if text == "staging notes"))).unwrap_or(false);
    assert!(typed, "the words did not go into the search");
    assert!(app.press("Dictate"));
    app.settle(Duration::from_millis(100));
    assert!(app.press("Back"), "{}", words(&app));
    let cmds = app.settle(Duration::from_millis(100));
    assert!(listen(&cmds, false), "the mic kept listening after Memory closed");
}

#[test]
fn dictation_ends_when_the_app_leaves_and_when_the_page_closes() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = start("dictate-ends", "{}");
    app.core.start_demo();
    app.open(Route::Home);
    app.settle(Duration::from_millis(200));
    let listen = |cmds: &[Cmd], on: bool| cmds.iter().any(|c| matches!(c, Cmd::Listen { on: o } if *o == on));
    for (words, leave) in [("fix the footer", true), ("then the header", false)] {
        assert!(app.press("Dictate"));
        assert!(listen(&app.settle(Duration::from_millis(200)), true));
        app.event(Event::Heard { text: words.into(), done: false });
        let surface = app.at_top().expect("a screen");
        let mut cmds = app.event(if leave { Event::Back } else { Event::Gone { surface } });
        cmds.extend(app.settle(Duration::from_millis(100)));
        assert!(listen(&cmds, false), "{cmds:?}");
        assert!(app.draft("new").text.contains(words), "{:?}", app.draft("new").text);
        app.event(Event::Front);
        app.settle(Duration::from_millis(100));
    }
}
