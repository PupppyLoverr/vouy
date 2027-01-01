use std::sync::Arc;
use std::time::{Duration, Instant};

use std::collections::HashMap;

use vouy_mobile::app::{App, Cmd, Did, Event, Host, Mode, Room, Route};
use vouy_mobile::ui::{Item, Kind, Role};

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

fn room() -> Room {
    Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() }
}

fn calm(app: &mut App) -> Vec<Cmd> {
    let end = Instant::now() + Duration::from_millis(400);
    let mut out = Vec::new();
    while Instant::now() < end {
        out.extend(app.settle(Duration::from_millis(5)));
        if app.waiting() == 0 && app.asking().is_empty() {
            break;
        }
    }
    out
}

fn items(app: &App) -> Vec<Arc<Item>> {
    app.top_canvas().map(|c| c.list()).unwrap_or_default()
}

fn words(app: &App) -> String {
    app.top_canvas().map(|c| c.words()).unwrap_or_default()
}

fn tabs(app: &App) -> Vec<String> {
    items(app).iter().filter(|i| i.role == Role::Tab).map(|i| i.label.clone()).collect()
}

fn images(app: &App) -> String {
    format!("{:?}", items(app).iter().map(|i| format!("{:?}", i.kind)).collect::<Vec<_>>())
}

fn press(app: &mut App, what: &str) -> Vec<Cmd> {
    assert!(app.press(what), "nothing called {what:?} on {:?}: {}", app.top_route(), words(app));
    calm(app)
}

fn flip(app: &mut App, label: &str) -> Vec<Cmd> {
    let all = items(app);
    let by: HashMap<u64, u64> = all.iter().map(|i| (i.id, i.parent)).collect();
    let up = |mut id: u64| {
        let mut out = vec![id];
        while let Some(p) = by.get(&id).copied().filter(|p| *p != id && out.len() < 12) {
            out.push(p);
            id = p;
        }
        out
    };
    let near = all
        .iter()
        .find(|i| i.label.contains(label) || matches!(&i.kind, Kind::Text { runs, .. } if runs.iter().map(|r| r.text.as_str()).collect::<String>().contains(label)))
        .map(|i| up(i.id))
        .unwrap_or_else(|| panic!("no {label:?} on {:?}", app.top_route()));
    let (_, item, on) = all
        .iter()
        .filter_map(|i| match i.kind {
            Kind::Toggle { on, .. } => up(i.id).iter().position(|a| near.contains(a)).map(|d| (d, i.id, on)),
            _ => None,
        })
        .min()
        .unwrap_or_else(|| panic!("no switch for {label:?}"));
    let surface = app.at_top().expect("a screen");
    let mut cmds = app.event(Event::Did { surface, item, what: Did::Toggle { on: !on } });
    cmds.extend(calm(app));
    cmds
}

fn open(app: &mut App, route: Route) {
    app.open(route);
    calm(app);
}

#[test]
fn every_phone_setting_changes_what_the_app_does() {
    let dir = std::env::temp_dir().join(format!("vouy-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    app.event(Event::Start { room: room(), dark: true, still: true, tablet: false, zone: 0, screen: Some("XHome".into()) });
    calm(&mut app);

    open(&mut app, Route::Home);
    assert_eq!(tabs(&app), ["Home", "Tasks", "Crew", "More"]);
    open(&mut app, Route::General);
    press(&mut app, "Tabs");
    press(&mut app, "Without Crew");
    open(&mut app, Route::Home);
    assert_eq!(tabs(&app), ["Home", "Tasks", "More"], "the Crew tab goes");
    open(&mut app, Route::General);
    press(&mut app, "Tabs");
    press(&mut app, "All four");
    open(&mut app, Route::Home);
    assert_eq!(tabs(&app), ["Home", "Tasks", "Crew", "More"]);

    let bare = words(&app).matches("More").count();
    open(&mut app, Route::General);
    flip(&mut app, "Names under the tabs");
    open(&mut app, Route::Home);
    assert!(words(&app).matches("More").count() > bare, "names show under the tabs");

    open(&mut app, Route::General);
    press(&mut app, "Start on");
    press(&mut app, "Crew");
    app.event(Event::Start { room: room(), dark: true, still: true, tablet: false, zone: 0, screen: None });
    calm(&mut app);
    assert_eq!(app.top_route(), Some(Route::Crew), "the app starts on Crew");

    assert_eq!(app.style().mode, Mode::System, "the app follows the phone");
    app.event(Event::Dark { on: false });
    calm(&mut app);
    assert!(!app.t.dark, "the light colours are used when the phone is light");
    app.event(Event::Dark { on: true });
    calm(&mut app);
    assert!(app.t.dark);
    open(&mut app, Route::Colour);
    flip(&mut app, "Less glass");
    assert!(app.t.solid, "less glass draws solid buttons");
    app.event(Event::Still { on: false });
    calm(&mut app);
    assert!(!app.still);
    flip(&mut app, "Less motion");
    assert!(app.still, "less motion stills the app even when the phone moves");

    open(&mut app, Route::Security);
    let cmds = flip(&mut app, "Hide in the app switcher");
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Hide { on: true })), "the phone hides the app: {cmds:?}");
    let cmds = flip(&mut app, "Open with Face ID");
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Unlock { .. })), "Face ID is asked first");
    app.event(Event::Unlocked { yes: true });
    calm(&mut app);
    let cmds = flip(&mut app, "Hide in the app switcher");
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Hide { on: true })), "the page stays covered while Face ID is on: {cmds:?}");
    press(&mut app, "Lock after");
    press(&mut app, "Right away");
    open(&mut app, Route::Home);
    app.event(Event::Back);
    app.event(Event::Front);
    calm(&mut app);
    assert!(words(&app).contains("Vouy is locked"), "the app locks: {}", words(&app));
    app.event(Event::Unlocked { yes: true });
    calm(&mut app);
    assert!(!words(&app).contains("Vouy is locked"));
    let _ = std::fs::remove_dir_all(dir);
    the_crew_look_switches_change_the_crew();
    every_step_shows_every_step();
    dark_screens_stay_dark_on_a_light_phone();
}

fn dark_screens_stay_dark_on_a_light_phone() {
    let dir = std::env::temp_dir().join(format!("vouy-night-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let look = |name: &str, dark: bool| {
        let mut app = App::new(Arc::new(Quiet), &format!("{at}/{name}-{dark}"), &format!("{at}/cache"), "Test").expect("the app opens");
        app.event(Event::Start { room: room(), dark, still: true, tablet: false, zone: 0, screen: Some(name.into()) });
        calm(&mut app);
        assert_eq!(app.t.dark, dark, "{name}");
        app.top_canvas().expect("a screen").list().iter().map(|i| format!("{:?} {:?}", i.look, i.kind)).collect::<Vec<_>>()
    };
    for name in ["XVoice", "XVoiceText", "XVoicePick", "XVoiceAsk", "XTalkAll", "XControl", "XScan", "XAdjust"] {
        let (night, day) = (look(name, true), look(name, false));
        assert_eq!(night.len(), day.len(), "{name}");
        for (a, b) in night.iter().zip(&day) {
            assert_eq!(a, b, "{name} takes a light colour on a light phone");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

fn every_step_shows_every_step() {
    let dir = std::env::temp_dir().join(format!("vouy-steps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    app.event(Event::Start { room: room(), dark: true, still: true, tablet: false, zone: 0, screen: Some("XTask".into()) });
    calm(&mut app);
    let task = app.top_route().expect("a task");
    let short = items(&app).len();
    open(&mut app, Route::General);
    press(&mut app, "Steps in chats");
    press(&mut app, "Every step");
    app.open(Route::Home);
    open(&mut app, task.clone());
    let long = items(&app).len();
    assert!(long > short, "every step shows: {short} then {long} on {task:?}");
    let _ = std::fs::remove_dir_all(dir);
}

fn the_crew_look_switches_change_the_crew() {
    let dir = std::env::temp_dir().join(format!("vouy-crewlook-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    app.event(Event::Start { room: room(), dark: true, still: true, tablet: false, zone: 0, screen: Some("XCrew".into()) });
    calm(&mut app);
    let route = Route::Chat("crew:scout".into());
    open(&mut app, route.clone());
    let tinted = images(&app);
    assert!(tinted.contains("wave-scout"), "a teammate's chat has its own dots: {tinted}");
    open(&mut app, Route::CrewLook);
    flip(&mut app, "Colour the dots in their chats");
    app.open(Route::Home);
    open(&mut app, route.clone());
    assert!(images(&app).contains("wave-blue"), "the dots are the usual blue");

    open(&mut app, Route::Crew);
    assert!(images(&app).contains("-work"), "a teammate at work shows it");
    open(&mut app, Route::CrewLook);
    flip(&mut app, "Move while they work");
    open(&mut app, Route::Crew);
    assert!(!images(&app).contains("-work"), "no one moves while they work");
    let _ = std::fs::remove_dir_all(dir);
}
