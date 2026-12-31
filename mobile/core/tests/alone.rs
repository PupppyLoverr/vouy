use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use vouy_mobile::app::{App, Cmd, Did, Draft, Event, Host, Picked, Room, Route};
use vouy_mobile::ui::{Drag, Kind, Phase, act};

static ONE: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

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

fn start(name: &str) -> App {
    static OPENED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("vouy-leaving-{}-{name}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some(name.into()) });
    app.settle(Duration::from_millis(400));
    app
}

fn words(app: &App) -> String {
    app.top_canvas().map(|c| c.words()).unwrap_or_default()
}

fn press(app: &mut App, label: &str) {
    let surface = app.at_top().expect("a screen");
    let item = app.top_canvas().and_then(|c| c.find(label)).unwrap_or_else(|| panic!("no {label} in\n{}", words(app)));
    app.event(Event::Did { surface, item, what: Did::Tap });
    app.settle(Duration::from_millis(400));
}

fn did(app: &mut App, item: u64, what: Did) -> Vec<Cmd> {
    let surface = app.at_top().expect("a screen");
    let mut cmds = app.event(Event::Did { surface, item, what });
    cmds.extend(app.settle(Duration::from_millis(400)));
    cmds
}

fn write(app: &mut App, new: &str) {
    let item = app.top_canvas().and_then(|c| c.list().into_iter().find(|i| matches!(i.kind, Kind::Input { .. })).map(|i| i.id)).unwrap_or_else(|| panic!("no field in\n{}", words(app)));
    did(app, item, Did::Text { text: new.into() });
}

fn leave(app: &mut App) -> Vec<Cmd> {
    let surface = app.at_top().expect("a screen");
    let mut cmds = app.event(Event::Gone { surface });
    cmds.extend(app.settle(Duration::from_millis(400)));
    cmds
}

#[test]
fn leaving_a_document_keeps_what_was_typed() {
    let _one = alone();
    let mut app = start("XDoc");
    press(&mut app, "Write more");
    write(&mut app, "One last line before going back");
    leave(&mut app);
    app.open(Route::Doc("/work/aurora/release-notes.md".into()));
    app.settle(Duration::from_millis(400));
    assert!(words(&app).contains("One last line before going back"), "{}", words(&app));
}

#[test]
fn leaving_a_sheet_keeps_what_was_typed() {
    let _one = alone();
    let mut app = start("XSheet");
    press(&mut app, "A2");
    press(&mut app, "A2");
    write(&mut app, "Gardening");
    leave(&mut app);
    app.open(Route::Sheet("/work/aurora/budget.csv".into()));
    app.settle(Duration::from_millis(400));
    assert!(words(&app).contains("Gardening"), "{}", words(&app));
}

#[test]
fn a_note_is_kept_when_the_board_moves_or_closes() {
    let _one = alone();
    let path = "/work/site/pricing.vouyboard.json";
    let mut app = start("XBoard");
    press(&mut app, "Read the old page");
    press(&mut app, "Read the old page");
    write(&mut app, "Call the printer");
    let stage = app.top_canvas().and_then(|c| c.list().into_iter().find(|i| i.acts & act::DRAG != 0 && i.label.is_empty()).map(|i| i.id)).expect("the board");
    let surface = app.at_top().expect("a screen");
    app.event(Event::Did { surface, item: stage, what: Did::Drag { drag: Drag { phase: Phase::Start, x: 300., y: 700., ..Default::default() } } });
    app.settle(Duration::from_millis(400));
    assert!(words(&app).contains("Call the printer"), "{}", words(&app));
    press(&mut app, "Call the printer");
    press(&mut app, "Call the printer");
    write(&mut app, "Call the printer today");
    leave(&mut app);
    app.open(Route::Board(path.into()));
    app.settle(Duration::from_millis(400));
    assert!(words(&app).contains("Call the printer today"), "{}", words(&app));
}

fn fill(app: &mut App, n: usize, new: &str) {
    let item = app.top_canvas().and_then(|c| c.list().into_iter().filter(|i| matches!(i.kind, Kind::Input { .. })).nth(n).map(|i| i.id)).unwrap_or_else(|| panic!("no field {n} in\n{}", words(app)));
    did(app, item, Did::Text { text: new.into() });
}

fn said(app: &mut App, label: &str) -> Vec<String> {
    let item = app.top_canvas().and_then(|c| c.find(label)).unwrap_or_else(|| panic!("no {label} in\n{}", words(app)));
    let cmds = did(app, item, Did::Tap);
    cmds.into_iter().filter_map(|c| if let Cmd::Toast { text, .. } = c { Some(text) } else { None }).collect()
}

#[test]
fn a_connector_of_one_project_can_be_tested_and_removed() {
    let _one = alone();
    let mut app = start("XExt");
    press(&mut app, "Add your own");
    fill(&mut app, 0, "Rain data");
    fill(&mut app, 1, "https://rain.example.com/mcp");
    press(&mut app, "Use it in");
    press(&mut app, "umbrella");
    press(&mut app, "Add");
    press(&mut app, "Rain data");
    assert!(words(&app).contains("Used in umbrella"), "{}", words(&app));
    assert_eq!(said(&mut app, "Test"), ["It works, 6 tools"]);
    press(&mut app, "Remove");
    press(&mut app, "Remove");
    assert!(!words(&app).contains("Rain data"), "{}", words(&app));
}

#[test]
fn a_memory_added_from_others_shows_where_it_went() {
    let _one = alone();
    let mut app = start("XMemory");
    press(&mut app, "Others");
    fill(&mut app, 0, "Deploy from the release branch");
    let item = app.top_canvas().and_then(|c| c.list().into_iter().find(|i| matches!(i.kind, Kind::Input { .. })).map(|i| i.id)).expect("the field");
    did(&mut app, item, Did::Submit);
    assert!(words(&app).contains("Deploy from the release branch"), "{}", words(&app));
}

#[test]
fn the_filter_opens_its_menu_without_a_connection() {
    let _one = alone();
    let mut app = start("XOffline");
    press(&mut app, "Show");
    assert!(words(&app).contains("Working and waiting"), "{}", words(&app));
    press(&mut app, "Working and waiting");
    assert!(!words(&app).contains("Yesterday"), "{}", words(&app));
}

#[test]
fn a_task_starts_even_if_the_page_is_closed_while_it_is_sent() {
    let _one = alone();
    let mut app = start("XHome");
    app.open(Route::Write);
    app.event(Event::Room { room: Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() } });
    let photo = std::env::temp_dir().join(format!("vouy-leaving-big-{}.jpg", std::process::id()));
    std::fs::write(&photo, vec![7u8; 6 << 20]).expect("a photo");
    let d = app.draft("new");
    d.text = "Water the plants every day".into();
    d.attach(&[Picked { path: photo.display().to_string(), name: "Plants.jpg".into(), mime: "image/jpeg".into(), size: 6 << 20 }]);
    app.event(Event::Room { room: Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() } });
    let find = |app: &App, name: &str| app.top_canvas().and_then(|c| c.find(name)).unwrap_or_else(|| panic!("no {name} in\n{}", words(app)));
    let (send, close, top) = (find(&app, "Send"), find(&app, "Close"), app.at_top().expect("the page"));
    app.event(Event::Did { surface: top, item: send, what: Did::Tap });
    let mut cmds = app.event(Event::Did { surface: top, item: close, what: Did::Tap });
    cmds.extend(app.settle(Duration::from_secs(5)));
    assert_eq!(app.top_route(), Some(Route::Home));
    let said: Vec<&String> = cmds.iter().filter_map(|c| if let Cmd::Toast { text, .. } = c { Some(text) } else { None }).collect();
    assert_eq!(said, ["Started. It's in Tasks."]);
    assert!(!app.draft("new").ready(), "nothing of it is left in the box");
    let _ = std::fs::remove_file(photo);
}

#[test]
fn a_photo_from_the_camera_button_is_on_the_new_task() {
    let _one = alone();
    let mut app = start("XHome");
    app.event(Event::Url { url: "vouy://camera".into() });
    let photo = std::env::temp_dir().join(format!("vouy-leaving-{}.jpg", std::process::id()));
    std::fs::write(&photo, b"x").expect("a photo");
    app.event(Event::Files { files: vec![Picked { path: photo.display().to_string(), name: "Photo.jpg".into(), mime: "image/jpeg".into(), size: 1 }] });
    app.settle(Duration::from_secs(3));
    assert_eq!(app.top_route(), Some(Route::Write));
    assert_eq!(app.draft("new").files.len(), 1);
    assert!(app.top_canvas().and_then(|c| c.find("Remove")).is_some(), "the photo shows in the box");
    app.draft("new").files.clear();
}

#[test]
fn a_message_with_a_photo_is_sent_even_if_the_task_is_closed() {
    let _one = alone();
    let mut app = start("XHome");
    let id = app.tasks().into_iter().find(|t| t.title.contains("login")).map(|t| t.id).expect("a finished task");
    app.open(Route::Task(id.clone()));
    app.settle(Duration::from_secs(2));
    let photo = std::env::temp_dir().join(format!("vouy-leaving-chat-{}.jpg", std::process::id()));
    std::fs::write(&photo, vec![7u8; 6 << 20]).expect("a photo");
    let d = app.draft(&id);
    d.text = "Look at this corner please".into();
    d.attach(&[Picked { path: photo.display().to_string(), name: "Corner.jpg".into(), mime: "image/jpeg".into(), size: 6 << 20 }]);
    d.added = true;
    app.event(Event::Room { room: Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() } });
    let (send, top) = (app.top_canvas().and_then(|c| c.find("Send")).unwrap_or_else(|| panic!("no Send in\n{}", words(&app))), app.at_top().expect("the page"));
    app.event(Event::Did { surface: top, item: send, what: Did::Tap });
    app.event(Event::Gone { surface: top });
    assert_eq!(app.top_route(), Some(Route::Home), "the task is closed before the photo is up");
    app.settle(Duration::from_secs(6));
    let sent = format!("{:?}", app.task(&id).expect("the task").view(0).changed);
    assert_eq!(sent.matches("Look at this corner please").count(), 1, "{sent}");
    assert!(!app.draft(&id).ready(), "nothing of it is left in the box");
    let _ = std::fs::remove_file(photo);
}

#[test]
fn words_heard_before_the_mic_fails_stay_in_the_message() {
    let _one = alone();
    let mut app = start("XWriteNew");
    app.draft("new").text = "Please".into();
    press(&mut app, "Dictate");
    app.event(Event::Heard { text: "fix the login page".into(), done: false });
    let cmds = app.event(Event::HeardError { reason: "Vouy could not hear that.".into() });
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Toast { bad: true, .. })), "the reason was not shown");
    assert_eq!(app.draft("new").text, "Please fix the login page");
    assert!(app.top_canvas().and_then(|c| c.find("Use it")).is_none(), "{}", words(&app));
}

fn fields(app: &App) -> Vec<String> {
    app.top_canvas().map(|c| c.list().into_iter().filter_map(|i| if let Kind::Input { text, .. } = &i.kind { Some(text.clone()) } else { None }).collect()).unwrap_or_default()
}

#[test]
fn a_helper_keeps_what_was_typed_when_you_go_back() {
    let _one = alone();
    let mut app = start("XHelpers");
    press(&mut app, "Reviewer");
    fill(&mut app, 0, "Reads changes and says why");
    leave(&mut app);
    press(&mut app, "Reviewer");
    assert!(fields(&app).iter().any(|f| f == "Reads changes and says why"), "{:?}", fields(&app));
}

#[test]
fn a_pull_request_on_a_clean_branch_asks_for_a_title() {
    let _one = alone();
    let mut app = start("XChanges");
    press(&mut app, "More");
    press(&mut app, "Open a pull request");
    assert!(words(&app).contains("Fix login"), "{}", words(&app));
    leave(&mut app);
    press(&mut app, "Commit");
    press(&mut app, "Commit and push");
    assert!(words(&app).contains("Nothing changed"), "{}", words(&app));
    press(&mut app, "Open PR");
    assert!(words(&app).contains("Fix login"), "{}", words(&app));
    let item = app.top_canvas().and_then(|c| c.find("Open pull request")).unwrap_or_else(|| panic!("no button in\n{}", words(&app)));
    let cmds = did(&mut app, item, Did::Tap);
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Visit { url } if url.ends_with("/pull/42"))), "{cmds:?}");
    assert!(words(&app).contains("Nothing changed"), "{}", words(&app));
}

#[test]
fn a_notification_from_another_server_leaves_the_pages_below_where_they_were() {
    let dir = std::env::temp_dir().join(format!("vouy-leaving-{}-note", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    let servers = r#"[{"id":"office","url":"vouy://127.0.0.1:9/?pin=abc","name":"Office","provider":null,"agreed":true},{"id":"home","url":"vouy://127.0.0.2:9/?pin=abd","name":"Home","provider":null,"agreed":true}]"#;
    std::fs::write(dir.join("servers.json"), servers).expect("servers");
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: None });
    let first = app.chosen();
    let other = app.servers().into_iter().map(|s| s.id).find(|s| *s != first).expect("a second server");
    app.open(Route::Chat("crew:scout".into()));
    let note = format!(r#"{{"kind":"done","session":"s-77","cwd":"/work/aurora","project":"aurora","server":"{other}"}}"#);
    app.event(Event::Note { id: note, action: "open".into(), text: String::new() });
    app.settle(Duration::from_millis(100));
    assert_eq!(app.top_route(), Some(Route::Task(format!("{other}/s-77"))));
    assert_eq!(app.chosen(), first, "a notification does not switch the app to its server");
    app.give_back("side:home/s-77", &Draft { text: "kept".into(), ..Default::default() });
    assert_eq!(app.draft("side:home/s-77").text, "kept");
    app.remove_server("home");
    assert!(!app.drafts.contains_key("side:home/s-77"), "removing a server drops its side chats");
    app.give_back("gone/everyone", &Draft { text: "words".into(), ..Default::default() });
    assert!(!app.drafts.contains_key("gone/everyone"), "a removed server keeps no words");
}
