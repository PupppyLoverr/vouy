use std::sync::Arc;
use std::time::Duration;

use vouy_mobile::app::{App, Cmd, Did, Event, Host, Room, Route};
use vouy_mobile::ui::{Kind, On};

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
    let dir = std::env::temp_dir().join(format!("vouy-wired-{}-{name}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some(name.into()) });
    app.settle(Duration::from_millis(400));
    app
}

fn press(app: &mut App, label: &str, what: Did) -> Vec<Cmd> {
    let surface = app.at_top().expect("a screen");
    let item = app.top_canvas().and_then(|c| c.list().into_iter().find(|i| i.label == label)).unwrap_or_else(|| panic!("no {label}")).id;
    let mut cmds = app.event(Event::Did { surface, item, what });
    cmds.extend(app.settle(Duration::from_millis(300)));
    cmds
}

fn listens(cmds: &[Cmd]) -> bool {
    cmds.iter().any(|c| matches!(c, Cmd::Listen { on: true }))
}

#[test]
fn the_mic_on_a_file_dictates_into_a_task_about_that_file() {
    let mut app = start("XFile");
    assert_ne!(app.top_route(), Some(Route::Write));
    let cmds = press(&mut app, "Dictate", Did::Tap);
    assert!(listens(&cmds), "{cmds:?}");
    assert_eq!(app.top_route(), Some(Route::Write));
    let d = app.draft("new").clone();
    assert_eq!(d.files.len(), 1, "{:?}", d.files);
    assert!(d.cwd.is_some());
}

#[test]
fn the_mic_on_a_studio_file_keeps_its_folder_and_words() {
    let mut app = start("XDoc");
    let cmds = press(&mut app, "Dictate", Did::Tap);
    assert!(listens(&cmds), "{cmds:?}");
    assert_eq!(app.top_route(), Some(Route::Write));
    let d = app.draft("new").clone();
    assert!(d.cwd.is_some());
    assert!(d.text.starts_with("In "), "{:?}", d.text);
}

#[test]
fn the_mic_on_home_dictates_a_new_task() {
    let mut app = start("XHome");
    let cmds = press(&mut app, "Dictate", Did::Tap);
    assert!(listens(&cmds), "{cmds:?}");
    assert_eq!(app.top_route(), Some(Route::Write));
}

#[test]
fn pulling_the_task_list_ends_with_pulled_for_that_surface() {
    let mut app = start("XTasks");
    let surface = app.at_top().expect("a screen");
    let list = app
        .top_canvas()
        .and_then(|c| c.list().into_iter().find(|i| matches!(i.kind, Kind::Scroll { pull: true, .. }) && c.act(i.id, On::Pull).is_some()))
        .expect("a list that can be pulled");
    let mut cmds = app.event(Event::Did { surface, item: list.id, what: Did::Pull });
    for _ in 0..40 {
        cmds.extend(app.settle(Duration::from_millis(50)));
        if cmds.iter().any(|c| matches!(c, Cmd::Pulled { .. })) {
            break;
        }
    }
    let pulled: Vec<u32> = cmds.iter().filter_map(|c| if let Cmd::Pulled { surface } = c { Some(*surface) } else { None }).collect();
    assert_eq!(pulled, vec![surface]);
}

#[test]
fn the_tide_time_wheel_moves_with_the_finger_not_where_it_lands() {
    use vouy_mobile::ui::{Drag, Phase};
    let mut app = start("XTide");
    let surface = app.at_top().expect("a screen");
    let wheel = app
        .top_canvas()
        .and_then(|c| c.list().into_iter().find(|i| c.act(i.id, On::Drag).is_some() && (i.w - 60.).abs() < 1.))
        .expect("the hour wheel");
    let words = |app: &App| app.top_canvas().map(|c| c.words()).unwrap_or_default();
    let drag = |phase, dy: f32| Did::Drag { drag: Drag { phase, x: wheel.x + 30., y: 500. + dy, dx: 0., dy, w: 60., h: 132., zoom: 1., turn: 0. } };
    let before = words(&app);
    app.event(Event::Did { surface, item: wheel.id, what: drag(Phase::Start, 0.) });
    app.event(Event::Did { surface, item: wheel.id, what: drag(Phase::Move, 20.) });
    app.settle(Duration::from_millis(100));
    assert_eq!(words(&app), before, "a small touch moved the wheel");
    app.event(Event::Did { surface, item: wheel.id, what: drag(Phase::Move, 50.) });
    app.event(Event::Did { surface, item: wheel.id, what: drag(Phase::End, 50.) });
    app.settle(Duration::from_millis(100));
    assert_ne!(words(&app), before, "a drag of one row did not move the wheel");
}

#[test]
fn sharing_a_board_from_its_menu_reaches_the_share_sheet() {
    let mut app = start("XBoard");
    let opened = press(&mut app, "More", Did::Tap);
    assert!(opened.iter().any(|c| matches!(c, Cmd::Open { .. })), "{opened:?}");
    let mut cmds = press(&mut app, "Share the file", Did::Tap);
    for _ in 0..40 {
        if cmds.iter().any(|c| matches!(c, Cmd::Share { .. })) {
            break;
        }
        cmds.extend(app.settle(Duration::from_millis(50)));
    }
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Share { path: Some(_), .. })), "{cmds:?}");
}

#[test]
fn a_page_that_does_not_open_says_so_and_can_be_tried_again() {
    let mut app = start("XBrowser");
    let surface = app.at_top().expect("a screen");
    let page = |app: &App| app.top_canvas().and_then(|c| c.list().into_iter().find_map(|i| if let Kind::Web { rev, .. } = i.kind { Some((i.id, rev)) } else { None })).expect("the page");
    let words = |app: &App| app.top_canvas().map(|c| c.words()).unwrap_or_default();
    let (id, first) = page(&app);
    app.event(Event::Did { surface, item: id, what: Did::Broke { url: "http://localhost:3000/".into(), code: -1004 } });
    app.settle(Duration::from_millis(100));
    assert!(words(&app).contains("localhost:3000 is not answering"), "{}", words(&app));
    assert!(matches!(app.top_route(), Some(Route::Browser(_))), "{:?}", app.top_route());
    press(&mut app, "Try again", Did::Tap);
    app.settle(Duration::from_millis(100));
    assert!(!words(&app).contains("is not answering"));
    assert_eq!(page(&app).1, first + 1, "the page was not loaded again");
}

#[test]
fn a_teammate_moves_without_dragging() {
    let mut app = start("XNewTeam");
    let surface = app.at_top().expect("a screen");
    let grips = |app: &App| app.top_canvas().map(|c| c.list()).unwrap_or_default().into_iter().filter(|i| i.label.starts_with("Move ") && !i.more.is_empty()).collect::<Vec<_>>();
    let order = |app: &App| grips(app).iter().map(|i| i.label.clone()).collect::<Vec<_>>();
    let was = order(&app);
    assert!(was.len() > 1, "{was:?}");
    let first = grips(&app)[0].clone();
    assert_eq!(first.more, ["Move down"]);
    app.event(Event::Did { surface, item: first.id, what: Did::More { n: 0 } });
    app.settle(Duration::from_millis(100));
    let now = order(&app);
    assert_eq!((&now[0], &now[1]), (&was[1], &was[0]), "{now:?}");
}
