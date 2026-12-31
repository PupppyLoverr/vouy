use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use vouy_mobile::app::{App, Cmd, Did, Event, Host, Mode, Picked, Room, Route, ZoneTurn};
use vouy_mobile::ui::{Kind, Role, act};
use vouy_mobile::view::RowKind;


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

const TASK: &str = "demo/button";

fn start(name: &str) -> App {
    static OPENED: AtomicU32 = AtomicU32::new(0);
    let n = OPENED.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("vouy-commands-{}-{name}-{n}", std::process::id()));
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

fn hides(app: &mut App, label: &str) -> bool {
    let surface = app.at_top().expect("a screen");
    let item = app.top_canvas().and_then(|c| c.find(label)).unwrap_or_else(|| panic!("no {label} in\n{}", words(app)));
    let mut cmds = app.event(Event::Did { surface, item, what: Did::Tap });
    cmds.extend(app.settle(Duration::from_millis(400)));
    cmds.iter().any(|c| matches!(c, Cmd::Blur))
}

fn typing(app: &mut App, key: &str, text: &str) {
    app.draft(key).text = text.into();
    app.keyboard = 302.;
    app.dirty();
    app.settle(Duration::from_millis(300));
}

fn said(app: &App, key: &str) -> Vec<String> {
    let Some(task) = app.task(key) else { return vec![] };
    let v = task.view(0);
    v.order.iter().filter_map(|id| v.changed.iter().find(|r| r.id == *id)).filter_map(|r| if let RowKind::User { text, .. } = &r.kind { Some(text.clone()) } else { None }).collect()
}

fn model_now(app: &App, key: &str) -> String {
    app.task(key).and_then(|t| t.view(0).options.into_iter().find(|o| o.category == "model")).map(|o| o.current).unwrap_or_default()
}

fn task_key(app: &App) -> String {
    app.task(TASK).map(|_| TASK.to_string()).unwrap_or_else(|| panic!("no demo task {TASK}"))
}

#[test]
fn the_list_keeps_the_six_first_and_filters_everything() {
    let mut app = start("XCommands");
    let shown = words(&app);
    let six = ["/compact", "/review", "/flock", "/usage", "/doctor", "/permissions"];
    let at: Vec<usize> = six.iter().map(|n| shown.find(&format!("{n}\n")).unwrap_or_else(|| panic!("no {n} in\n{shown}"))).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{shown}");
    let rows = app.top_canvas().and_then(|c| c.list().into_iter().find_map(|i| match i.kind {
        vouy_mobile::ui::Kind::Scroll { ch, .. } if (i.h - 6. * 48.).abs() < 1. => Some(ch),
        _ => None,
    }));
    assert!(rows.is_some_and(|ch| ch > 10. * 48.), "the rest come under the six, to scroll to: {rows:?}");
    typing(&mut app, "new", "/pla");
    let got = words(&app);
    assert!(got.contains("/plan") && !got.contains("/compact"), "{got}");
    typing(&mut app, "new", "/mistakes");
    assert!(words(&app).contains("/review"));
    typing(&mut app, "new", "/");
    press(&mut app, "/plan");
    assert_eq!(app.draft("new").text, "/plan ");
}

#[test]
fn a_shortcut_is_sent_as_typed() {
    let mut app = start("XTask");
    let key = task_key(&app);
    press(&mut app, "Tell Vouy more");
    typing(&mut app, &key, "/");
    press(&mut app, "/fix");
    assert_eq!(app.draft(&key).text, "/fix ");
    typing(&mut app, &key, "/fix the save button");
    press(&mut app, "Send");
    for _ in 0..20 {
        if said(&app, &key).iter().any(|s| s == "/fix the save button") {
            break;
        }
        app.settle(Duration::from_millis(100));
    }
    assert!(said(&app, &key).iter().any(|s| s == "/fix the save button"), "{:?}", said(&app, &key));
}

#[test]
fn usage_opens_its_screen_from_the_list_and_when_sent() {
    let mut app = start("XCommands");
    press(&mut app, "/usage");
    assert_eq!(app.top_route(), Some(Route::Usage));
    let mut app = start("XCommands");
    typing(&mut app, "new", "/permissions");
    press(&mut app, "Send");
    assert_eq!(app.top_route(), Some(Route::Runtime));
    assert!(app.draft("new").text.is_empty());
    let mut app = start("XCommands");
    press(&mut app, "/flock");
    assert_eq!(app.top_route(), Some(Route::Flock(None)));
}

#[test]
fn today_shows_what_was_done_and_goes_back_a_day() {
    let mut app = start("XCommands");
    press(&mut app, "/today");
    assert_eq!(app.top_route(), Some(Route::Today));
    let shown = words(&app);
    assert!(shown.contains("Today") && shown.contains("Save button") && shown.contains("files changed"), "{shown}");
    press(&mut app, "Another day");
    press(&mut app, "Yesterday");
    let shown = words(&app);
    assert!(shown.contains("Yesterday") && !shown.contains("Save button"), "{shown}");
}

#[test]
fn find_without_words_lists_what_you_wrote_and_goes_there() {
    let mut app = start("XTask");
    let key = task_key(&app);
    let last = said(&app, &key).pop().expect("the demo task has a message");
    press(&mut app, "Tell Vouy more");
    typing(&mut app, &key, "/find");
    press(&mut app, "Send");
    let shown = words(&app);
    assert!(shown.contains("What you wrote") && shown.contains(&last), "{shown}");
    press(&mut app, &last);
    assert!(matches!(app.top_route(), Some(Route::Steps(k, _)) if k == key));
}

#[test]
fn light_or_dark_can_be_picked_in_the_app() {
    let mut app = start("XBack");
    assert!(app.t.dark);
    press(&mut app, "Light or dark");
    press(&mut app, "Light");
    assert!(!app.t.dark);
    press(&mut app, "Light or dark");
    press(&mut app, "Same as phone");
    assert!(app.t.dark);
}

#[test]
fn retry_sends_the_last_message_again_to_the_model_picked() {
    let mut app = start("XTasks");
    let key = "demo/login".to_string();
    app.task(&key).expect("an idle demo task").watch();
    app.open(Route::Task(key.clone()));
    app.settle(Duration::from_millis(1500));
    let before = said(&app, &key);
    let last = before.last().cloned().expect("the demo task has a message");
    let was = model_now(&app, &key);
    assert!(!was.is_empty(), "the demo task has a model");
    press(&mut app, "Tell Vouy more");
    typing(&mut app, &key, "/retry");
    press(&mut app, "Send");
    assert!(words(&app).contains("Model"), "the Model sheet opens\n{}", words(&app));
    let models = words(&app);
    assert!(models.contains("Gemini 3 Pro"), "{models}");
    press(&mut app, "Gemini 3 Pro");
    for _ in 0..30 {
        if said(&app, &key).len() > before.len() {
            break;
        }
        app.settle(Duration::from_millis(100));
    }
    let now = said(&app, &key);
    assert_eq!(now.len(), before.len() + 1, "{now:?}");
    assert_eq!(now.last(), Some(&last));
    assert_ne!(was, "gemini-3-pro");
    assert_eq!(model_now(&app, &key), "gemini-3-pro", "the task now uses the model picked");
    assert!(app.draft(&key).picks.iter().any(|(k, v)| k == "model" && !v.is_empty()));
}

#[test]
fn find_searches_this_task_and_goes_to_the_message() {
    let mut app = start("XTask");
    let key = task_key(&app);
    let first = said(&app, &key).into_iter().next().expect("a message");
    let word = first.split_whitespace().max_by_key(|w| w.len()).unwrap().trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    press(&mut app, "Tell Vouy more");
    typing(&mut app, &key, &format!("/find {word}"));
    press(&mut app, "Send");
    app.settle(Duration::from_millis(400));
    let got = words(&app);
    assert!(got.contains("Messages") && got.contains("You"), "{got}");
    assert!(!got.contains("Tasks\n"), "only this task\n{got}");
    let surface = app.at_top().expect("a screen");
    let hit = app.top_canvas().and_then(|c| c.list().into_iter().rev().find(|i| i.label.contains("You") && i.acts != 0)).map(|i| i.id).expect("a hit");
    app.event(Event::Did { surface, item: hit, what: Did::Tap });
    app.settle(Duration::from_millis(400));
    assert!(matches!(app.top_route(), Some(Route::Steps(t, _)) if t == key), "{:?}", app.top_route());
}


#[test]
fn the_keyboard_goes_away_unless_the_next_page_has_a_field() {
    for name in ["/today", "/usage", "/permissions"] {
        let mut app = start("XCommands");
        assert!(app.keyboard > 0.);
        assert!(hides(&mut app, name), "{name} leaves the keyboard over the page");
    }
    let mut app = start("XCommands");
    assert!(!hides(&mut app, "/find"), "/find has a field of its own, so the keyboard stays");
}

fn tap(app: &mut App, label: &str) {
    if hides(app, label) {
        app.event(Event::Keyboard { h: 0. });
        app.settle(Duration::from_millis(100));
    }
}

fn field(app: &App) -> Option<(String, bool)> {
    app.top_canvas().and_then(|c| {
        c.list().into_iter().find_map(|i| match &i.kind {
            Kind::Input { text, focus, .. } => Some((text.to_string(), *focus)),
            _ => None,
        })
    })
}

fn keys(app: &mut App) {
    app.event(Event::Keyboard { h: 302. });
    app.settle(Duration::from_millis(100));
}

#[test]
fn telling_vouy_something_starts_with_the_keyboard() {
    let mut app = start("XHome");
    press(&mut app, "Tell Vouy");
    assert_eq!(app.top_route(), Some(Route::Write));
    assert_eq!(field(&app), Some((String::new(), true)));
    keys(&mut app);
    app.event(Event::Keyboard { h: 0. });
    app.settle(Duration::from_millis(100));
    assert_eq!(field(&app), Some((String::new(), false)), "a keyboard put away stays away");
}

#[test]
fn what_is_added_on_home_shows_in_the_message_box() {
    let mut app = start("XHome");
    press(&mut app, "Add");
    press(&mut app, "Mention");
    assert_eq!(app.top_route(), Some(Route::Write));
    assert_eq!(field(&app), Some(("@".into(), true)));
    let mut app = start("XHome");
    press(&mut app, "Add");
    press(&mut app, "Commands");
    press(&mut app, "/review");
    assert_eq!(app.top_route(), Some(Route::Write));
    assert_eq!(field(&app), Some(("/review ".into(), true)));
}

#[test]
fn adding_in_a_task_opens_its_message_box() {
    for open in [false, true] {
        let mut app = start("XTask");
        if open {
            press(&mut app, "Tell Vouy more");
            keys(&mut app);
        }
        tap(&mut app, "Add");
        tap(&mut app, "Mention");
        assert_eq!(field(&app), Some(("@".into(), true)), "open before: {open}");
        assert!(words(&app).contains("card.rs"), "the list of files is shown\n{}", words(&app));
    }
}

#[test]
fn a_reply_survives_opening_the_add_sheet() {
    let mut app = start("XCrewChat");
    let surface = app.at_top().expect("a screen");
    let canvas = app.top_canvas().expect("a canvas");
    let held = canvas.list().into_iter().find(|i| i.acts & act::HOLD != 0 && i.label.contains("Fine by me")).expect("a message that can be held");
    app.event(Event::Did { surface, item: held.id, what: Did::Hold });
    app.settle(Duration::from_millis(300));
    press(&mut app, "Reply");
    keys(&mut app);
    assert!(words(&app).contains("Replying to Critic"), "{}", words(&app));
    tap(&mut app, "Add");
    assert_eq!(app.keyboard, 0.);
    let sheet = app.at_top().expect("the sheet");
    app.event(Event::Gone { surface: sheet });
    app.settle(Duration::from_millis(300));
    assert!(words(&app).contains("Replying to Critic"), "{}", words(&app));
    assert_eq!(field(&app), Some((String::new(), true)), "the keyboard comes back");
}

#[test]
fn the_look_picked_in_the_app_is_told_to_the_phone_again() {
    let dir = std::env::temp_dir().join(format!("vouy-commands-{}-theme", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let open = || App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    open().set_style(|s| s.mode = Mode::Light);
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    let cmds = open().event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: None });
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Theme { dark: Some(false) })));
}

#[test]
fn days_follow_the_clocks_going_forward() {
    let mut app = App::new(Arc::new(Quiet), &std::env::temp_dir().join(format!("vouy-commands-{}-zone", std::process::id())).display().to_string(), "/tmp", "Test").expect("the app opens");
    let forward = 1_774_746_000;
    app.event(Event::Turns { turns: vec![ZoneTurn { at: 1_761_440_400, before: 7200, after: 3600 }, ZoneTurn { at: forward, before: 3600, after: 7200 }] });
    assert_eq!((app.zone_at(forward - 1), app.zone_at(forward), app.zone_at(0)), (3600, 7200, 7200));
    let sunday = vouy_mobile::kit::date(&app, forward).day;
    let start = |day| vouy_mobile::kit::day_start(&app, day);
    assert_eq!((start(sunday) - start(sunday - 1), start(sunday + 1) - start(sunday), start(sunday + 2) - start(sunday + 1)), (86_400, 82_800, 86_400));
    assert_eq!(vouy_mobile::kit::date(&app, start(sunday + 1)).clock(), "0:00");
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
fn plan_first_in_a_task_makes_the_task_plan() {
    let mut app = start("XTask");
    let mode = |app: &App| app.core.loaded(TASK).and_then(|t| t.view(0).options.iter().find(|o| o.category == "mode").map(|o| o.current.clone()));
    assert_eq!(mode(&app).as_deref(), Some("ask"));
    press(&mut app, "Tell Vouy more");
    keys(&mut app);
    tap(&mut app, "Add");
    let item = app.top_canvas().and_then(|c| c.list().into_iter().find(|i| i.role == Role::Switch && i.label == "Plan first").map(|i| i.id)).expect("the switch");
    did(&mut app, item, Did::Toggle { on: true });
    leave(&mut app);
    write(&mut app, "add a dark mode");
    press(&mut app, "Send");
    assert_eq!(mode(&app).as_deref(), Some("plan"));
    assert!(!words(&app).contains("Plan first"), "the choice is used up\n{}", words(&app));
}

#[test]
fn a_keyboard_put_away_stays_away_after_a_photo() {
    let mut app = start("XHome");
    press(&mut app, "Tell Vouy");
    keys(&mut app);
    tap(&mut app, "Add");
    tap(&mut app, "Photos");
    let files = vec![Picked { name: "cat.jpg".into(), mime: "image/jpeg".into(), path: "/tmp/cat.jpg".into(), size: 10 }];
    app.event(Event::Files { files });
    app.settle(Duration::from_millis(300));
    assert_eq!(field(&app).map(|f| f.1), Some(true));
    keys(&mut app);
    app.event(Event::Keyboard { h: 0. });
    app.settle(Duration::from_millis(100));
    assert_eq!(field(&app).map(|f| f.1), Some(false));
    tap(&mut app, "Add");
    leave(&mut app);
    assert_eq!(field(&app).map(|f| f.1), Some(false));
}

#[test]
fn typing_goes_on_after_a_sheet_with_a_keyboard_of_its_own() {
    let mut app = start("XTask");
    press(&mut app, "Tell Vouy more");
    let under = app.at_top().expect("the task");
    let asks = |cmds: &[Cmd]| {
        cmds.iter().rev().find_map(|c| match c {
            Cmd::Draw { surface, patch } if *surface == under => patch.put.iter().find_map(|i| match &i.kind {
                Kind::Input { focus, .. } => Some(*focus),
                _ => None,
            }),
            _ => None,
        })
    };
    let item = app.top_canvas().and_then(|c| c.find("Add")).expect("the plus");
    assert_eq!(asks(&did(&mut app, item, Did::Tap)), Some(false), "the field rests under the sheet");
    assert_eq!(asks(&leave(&mut app)), Some(true), "and types again after it");
}

#[test]
fn an_edit_kept_on_one_server_does_not_show_on_another() {
    let dir = std::env::temp_dir().join(format!("vouy-commands-{}-kept", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    let servers = r#"[{"id":"office","url":"vouy://127.0.0.1:9/?pin=abc","name":"Office","provider":null,"agreed":true},{"id":"home","url":"vouy://127.0.0.2:9/?pin=abd","name":"Home","provider":null,"agreed":true}]"#;
    std::fs::write(dir.join("servers.json"), servers).expect("servers");
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let rule = "rule:everywhere/AGENTS.md";
    let on = |app: &mut App, server: &str, f: &dyn Fn(&mut App) -> Option<String>| app.on_server(Some(server.into()), f);
    on(&mut app, "office", &|a| {
        vouy_mobile::kit::keep(a, rule, Some("office words"));
        None
    });
    on(&mut app, "home", &|a| {
        vouy_mobile::kit::keep(a, "commit:/work/aurora", Some("home words"));
        None
    });
    assert_eq!(on(&mut app, "home", &|a| vouy_mobile::kit::kept(a, rule)), None);
    assert_eq!(on(&mut app, "office", &|a| vouy_mobile::kit::kept(a, rule)).as_deref(), Some("office words"));
    on(&mut app, "office", &|a| {
        vouy_mobile::kit::keep(a, rule, Some("again"));
        None
    });
    app.remove_server("office");
    assert!(!app.drafts.keys().any(|k| k.contains("office")), "removing a server drops what it kept");
    assert_eq!(on(&mut app, "home", &|a| vouy_mobile::kit::kept(a, "commit:/work/aurora")).as_deref(), Some("home words"));
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_notification_of_a_task_not_listed_yet_opens_that_task() {
    let mut app = start("XHome");
    let note = r#"{"kind":"done","session":"s-new-77","cwd":"/work/aurora","project":"aurora","server":"demo"}"#;
    app.event(Event::Note { id: note.into(), action: "open".into(), text: String::new() });
    app.settle(Duration::from_millis(300));
    assert_eq!(app.top_route(), Some(Route::Task("demo/s-new-77".into())));
    let mut cmds = app.event(Event::Note { id: note.into(), action: "reply".into(), text: "Ship it".into() });
    assert!(said(&app, "demo/s-new-77").contains(&"Ship it".to_string()), "{:?}", said(&app, "demo/s-new-77"));
    for _ in 0..40 {
        if cmds.iter().any(|c| matches!(c, Cmd::Unnotify { id } if id == note)) {
            break;
        }
        cmds.extend(app.settle(Duration::from_millis(100)));
    }
    assert!(!cmds.iter().any(|c| matches!(c, Cmd::Notify { body, .. } if body.contains("not on this phone"))), "{cmds:?}");
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Unnotify { id } if id == note)), "the phone is not told the answer is done: {cmds:?}");
}
