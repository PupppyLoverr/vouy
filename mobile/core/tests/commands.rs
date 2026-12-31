use std::sync::Arc;
use std::time::Duration;

use vouy_mobile::app::{App, Cmd, Did, Event, Host, Room, Route};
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
    let dir = std::env::temp_dir().join(format!("vouy-commands-{}-{name}", std::process::id()));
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
