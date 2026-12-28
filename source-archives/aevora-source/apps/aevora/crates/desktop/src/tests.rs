use crate::app::App;
use crate::commands;
use crate::route::Route;
use crate::shell::Cmd;
use crate::start::Window;
use crate::testing::{app, app_with, open, shot, start};
use core_model::calendar::{Event, Reminder, When};
use core_model::config::{Config, ThemeChoice};
use core_model::projects::{Project, Tint};
use core_model::tasks::{Priority, Task, TaskView};
use core_model::{Ref, RefKind, Workspace, pages::Shelf, time};
use eframe::egui::accesskit::Role;
use eframe::egui::{Event as Input, Key, Modifiers, PointerButton, Pos2, Rect, ViewportId, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

mod frame;

fn some_content(ws: &mut Workspace) {
    let today = time::today();
    let project = ws.put("Add", Project::new("Garden plan", Tint::Green));
    ws.put("Add", Project::new("Winter reading", Tint::Purple));
    for (title, days, priority) in [
        ("Order seed potatoes", -2, Priority::High),
        ("Draw the beds to scale", 0, Priority::Medium),
        ("Ask Mira about the greenhouse", 0, Priority::None),
        ("Compare drip hoses", 3, Priority::Low),
    ] {
        let mut task = Task::new(title);
        task.due = Some(time::add_days(today, days));
        task.priority = priority;
        task.project = Some(project.clone());
        ws.put("Add", task);
    }
    for (title, day, hour, tint) in [
        ("Call with the nursery", 0, 23, Tint::Blue),
        ("Soil workshop", 1, 10, Tint::Orange),
        ("Dinner", 2, 19, Tint::Pink),
    ] {
        let start = time::add_days(today, day).at(hour, 0, 0, 0);
        let end = start.checked_add(jiff::Span::new().minutes(45)).unwrap();
        let mut event = Event::new(title, When::Time { start, end, zone: time::zone_name(&time::local_zone()) });
        event.color = tint;
        event.location = if day == 1 { "Community garden".into() } else { String::new() };
        ws.put("Add", event);
    }
    ws.pages.create(Shelf::Notes, "", "Bed layout", "Three beds along the wall, the long one gets the most sun.\n");
    let pinned = ws.pages.create(Shelf::Notes, "", "Seed list", "- Potatoes\n- Beans\n- Kale\n");
    ws.pages.edit(&pinned, |p| p.pinned = true);
    ws.pages.create(Shelf::Documents, "", "Planting guide", "# Planting guide\n\nWhat goes where, and when.\n");
}

#[test]
fn home_shows_the_day() {
    let mut harness = app_with("home", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    harness.get_by_role_and_label(Role::ListItem, "Order seed potatoes");
    harness.get_by_label_contains("Late, ");
    shot(&mut harness, "home-dark");
    let config = Config { theme: ThemeChoice::Light, ..Config::default() };
    let mut harness = app_with("home-light", [1180.0, 760.0], config, some_content);
    harness.run();
    shot(&mut harness, "home-light");
    let mut harness = app_with("home-narrow", [520.0, 760.0], Config::default(), some_content);
    harness.run();
    shot(&mut harness, "home-narrow");
}

#[test]
fn the_sidebar_lies_over_the_page_in_a_narrow_window() {
    let mut harness = app_with("home-narrow-sidebar", [480.0, 760.0], Config::default(), some_content);
    harness.run();
    let field = harness.get_by_label("Add a task").rect();
    harness.get_by_label("Show the sidebar").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Hide the sidebar").is_some());
    assert_eq!(harness.get_by_label("Add a task").rect(), field);
    shot(&mut harness, "home-narrow-sidebar");
    let at = field.right_center() - vec2(20.0, 0.0);
    harness.event(Input::PointerMoved(at));
    for pressed in [true, false] {
        harness.event(Input::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.run_steps(2);
    }
    assert!(harness.query_by_label("Hide the sidebar").is_none());
    harness.get_by_label("Show the sidebar").click();
    harness.run_steps(3);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label("Hide the sidebar").is_none());
    harness.get_by_label("Show the sidebar").click();
    harness.run_steps(3);
    harness.get_by_role_and_label(Role::ListItem, "Tasks").click();
    harness.run_steps(3);
    assert_eq!(harness.state().shell.section(), crate::route::Section::Tasks);
    assert!(harness.query_by_label("Hide the sidebar").is_none());
}

#[test]
fn home_shows_the_projects_that_were_opened_last() {
    let mut harness = app_with("home-projects", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    let projects: Vec<Project> = harness.state().shell.ws.projects.items().to_vec();
    for project in &projects {
        harness.state_mut().shell.open(&Ref::new(RefKind::Project, project.id.clone()));
        harness.run_steps(3);
    }
    harness.state_mut().shell.run(Cmd::Go(Route::Home(None)));
    harness.run_steps(3);
    for project in &projects {
        harness.get_by(|n| n.role() == Role::ListItem && n.label().is_some_and(|l| l.starts_with(&project.name)));
    }
}

#[test]
fn saving_stores_what_is_still_being_typed() {
    let mut harness = app_with("save-typed", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    let task = harness.state().shell.ws.tasks.items()[0].id.clone();
    let project = harness.state().shell.ws.projects.items()[0].id.clone();
    let page = harness.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Old title", "Text\n");
    let steps = [
        (Ref::new(RefKind::Task, task.clone()), "Description", "Two bags"),
        (Ref::new(RefKind::Project, project.clone()), "Description", "Behind the house"),
        (Ref::new(RefKind::Note, page.clone()), "Title", "New title"),
    ];
    for (target, field, text) in steps {
        harness.state_mut().shell.open(&target);
        harness.run_steps(4);
        harness.get_by_label(field).focus();
        harness.run_steps(1);
        harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        harness.run_steps(1);
        harness.event(eframe::egui::Event::Text(text.into()));
        harness.run_steps(1);
        harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
        harness.run_steps(1);
        harness.state_mut().shell.run(Cmd::CloseInspector);
    }
    let ws = &harness.state().shell.ws;
    assert_eq!(ws.tasks.get(&task).unwrap().description, "Two bags");
    assert_eq!(ws.projects.get(&project).unwrap().description, "Behind the house");
    assert_eq!(ws.pages.get(&page).unwrap().title, "New title");
}

#[test]
fn enter_in_the_title_of_an_event_does_not_start_another_one() {
    let mut harness = app("event-enter");
    harness.run();
    harness.state_mut().shell.run(Cmd::Go(Route::Calendar));
    harness.run_steps(3);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    harness.run_steps(2);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::E);
    harness.run_steps(3);
    harness.event(eframe::egui::Event::Text("Dentist".into()));
    harness.run_steps(1);
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    assert_eq!(harness.state().shell.ws.events.items()[0].title, "Dentist");
    assert!(harness.query_by_label("More").is_none());
}

#[test]
fn an_empty_workspace_offers_ways_to_start() {
    let mut harness = app("empty");
    harness.run();
    shot(&mut harness, "home-empty");
    harness.get_by_role_and_label(Role::Button, "Write your first task").click();
    harness.run_steps(3);
    harness.event(Input::Text("Water the ferns".into()));
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert_eq!(harness.state().shell.ws.tasks.items().len(), 1);
}

#[test]
fn a_typed_line_becomes_a_task() {
    let mut harness = app("capture");
    harness.run();
    harness.key_press(Key::N);
    harness.run_steps(3);
    harness.get_by_label("Add a task").type_text("Water the ferns tomorrow !high #home");
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    let app = harness.state();
    let task = &app.shell.ws.tasks.items()[0];
    assert_eq!((task.title.as_str(), task.priority), ("Water the ferns", Priority::High));
    assert_eq!((task.start, task.due), (Some(time::add_days(time::today(), 1)), None));
}

#[test]
fn the_palette_runs_commands_from_the_keyboard() {
    let mut harness = app_with("palette", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run_steps(3);
    shot(&mut harness, "palette");
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label("Quick capture sheet").is_none());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Num3);
    harness.run_steps(3);
    assert_eq!(harness.state().shell.section(), crate::route::Section::Tasks);
    harness.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
    harness.run_steps(3);
    assert_eq!(harness.state().shell.section(), crate::route::Section::Home);
}

#[test]
fn return_in_one_frame_with_the_letters_runs_what_they_find() {
    let mut harness = app("palette-fast");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run_steps(4);
    let (key, modifiers) = (Key::Enter, Modifiers::NONE);
    let enter = Input::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    harness.input_mut().events.extend([Input::Text("trash".into()), enter]);
    harness.run_steps(3);
    assert_eq!(harness.state().shell.section(), crate::route::Section::Trash);
}

/// What a screen reader would find, and where.
fn everything_shown(harness: &Harness<'static, App>) -> Vec<String> {
    let all = harness.query_all_by(|_| true).map(|n| n.accesskit_node());
    all.map(|n| format!("{:?} {:?} {:?} {:?}", n.role(), n.label(), n.value(), n.raw_bounds())).collect()
}

#[test]
fn no_command_is_dead() {
    for command in commands::all().into_iter().filter(|c| c.cmd != Cmd::Quit) {
        let mut harness = app_with("no-dead-command", [900.0, 600.0], Config::default(), some_content);
        harness.run();
        let page = harness.state().shell.ws.pages.iter().next().unwrap().id.clone();
        for cmd in [
            Cmd::Go(Route::Page(page.clone())),
            Cmd::OpenTab(Route::Trash),
            Cmd::CloseTab,
            Cmd::OpenTab(Route::Page(page.clone())),
            Cmd::Go(Route::Calendar),
            Cmd::Go(Route::Page(page)),
            Cmd::Go(Route::Calendar),
            Cmd::Back,
        ] {
            harness.state_mut().shell.run(cmd);
            harness.run_steps(3);
        }
        let before = everything_shown(&harness);
        harness.state_mut().shell.run(command.cmd);
        harness.run_steps(4);
        assert!(everything_shown(&harness) != before, "\"{}\" does nothing", command.label);
    }
}

#[test]
fn a_command_that_cannot_do_anything_here_says_so_or_is_not_offered() {
    let mut harness = app_with("idle-command", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::I);
    harness.run_steps(3);
    harness.get_by_label("This page has no details to show.");
    assert!(!harness.state().shell.inspector);
    let offered = |harness: &mut Harness<'static, App>, label: &str| {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
        harness.run_steps(3);
        harness.event(Input::Text(label.into()));
        harness.run_steps(3);
        let found = harness.query_by_role_and_label(Role::ListBoxOption, label).is_some();
        harness.key_press(Key::Escape);
        harness.run_steps(3);
        found
    };
    assert!(!offered(&mut harness, "Back") && !offered(&mut harness, "Forward"));
    harness.state_mut().shell.run(Cmd::Go(Route::Tasks(TaskView::Today)));
    harness.run_steps(3);
    assert!(offered(&mut harness, "Back") && !offered(&mut harness, "Forward"));
}

#[test]
fn the_palette_looks_for_words_inside_of_things_too() {
    let mut harness = app_with("palette-search", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run_steps(3);
    harness.event(eframe::egui::Event::Text("along the wall".into()));
    harness.run_steps(3);
    harness.get_by_role_and_label(Role::Button, "Search the words inside").click();
    harness.run_steps(4);
    assert_eq!(harness.state().shell.route, Route::Search);
    harness.get_by(|n| n.label().is_some_and(|l| l.contains("Bed layout")) && n.role() == Role::ListItem);
}

#[test]
fn enter_together_with_the_last_letter_takes_what_was_typed() {
    let mut harness = app_with("palette-fast", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run_steps(3);
    let enter = eframe::egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    harness.input_mut().events.extend([eframe::egui::Event::Text("Open the trash".into()), enter]);
    harness.run_steps(3);
    assert_eq!(harness.state().shell.route, Route::Trash);
}

#[test]
fn deleting_offers_a_way_back() {
    let mut harness = app_with("delete", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    let id = harness.state().shell.ws.tasks.items()[0].id.clone();
    let target = core_model::Ref::new(core_model::RefKind::Task, id);
    harness.state_mut().shell.run(Cmd::Delete(vec![target.clone()]));
    harness.run_steps(3);
    assert!(harness.state().shell.ws.title_of(&target).is_none());
    harness.get_by_label("Undo").click();
    harness.run_steps(3);
    assert!(harness.state().shell.ws.title_of(&target).is_some());
}

#[test]
fn a_message_goes_when_what_it_offers_was_done_with_the_keyboard() {
    let mut harness = app_with("offer-gone", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    let ids: Vec<_> = harness.state().shell.ws.tasks.items().iter().take(2).map(|t| t.id.clone()).collect();
    for id in ids {
        harness.state_mut().shell.run(Cmd::Delete(vec![Ref::new(RefKind::Task, id)]));
        harness.run_steps(2);
    }
    for left in [1, 0] {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        harness.run_steps(3);
        assert_eq!(harness.query_all_by_label("Undo").count(), left);
    }
}

#[test]
fn quick_capture_and_shortcuts_open_as_sheets() {
    let mut harness = app("sheets");
    harness.run();
    harness.state_mut().shell.run(Cmd::Capture);
    harness.run_steps(4);
    shot(&mut harness, "capture");
    harness.get_by_label("Add task");
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    assert!(harness.query_by_label("Add task").is_none());
    harness.state_mut().shell.run(Cmd::Shortcuts);
    harness.run_steps(4);
    shot(&mut harness, "shortcuts");
    harness.get_by_label("Lists of notes and documents");
}

#[test]
#[cfg(not(target_os = "macos"))]
fn keys_are_written_the_same_way_everywhere() {
    let lock = eframe::egui::KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::L);
    for written in ["Ctrl+Shift+L", "Ctrl Shift L"] {
        assert_eq!(crate::kit::written_keys(written), crate::kit::keys(&lock));
    }
}

#[test]
fn everything_is_there_after_a_restart() {
    let dir = core_model::fsx::scratch("restart");
    let mut harness = open(&dir, [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    harness.state_mut().shell.run(Cmd::NewCanvas);
    harness.run_steps(3);
    let count = |app: &crate::App| {
        let ws = &app.shell.ws;
        (
            ws.tasks.items().len(),
            ws.events.items().len(),
            ws.projects.items().len(),
            ws.pages.len(),
            ws.boards.list().len(),
        )
    };
    let before = count(harness.state());
    assert_eq!(before, (4, 3, 2, 3, 1));
    drop(harness);
    let mut harness = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
    harness.run();
    assert_eq!(count(harness.state()), before);
    assert!(harness.state().shell.toasts.texts().is_empty());
    harness.get_by_role_and_label(Role::ListItem, "Order seed potatoes");
}

#[test]
fn undo_in_a_message_means_what_the_message_says() {
    let mut harness = app_with("undo-exact", [1180.0, 760.0], Config::default(), some_content);
    harness.run();
    let first = harness.state().shell.ws.tasks.items()[0].id.clone();
    crate::parts::toggle_done(&mut harness.state_mut().shell, &first);
    harness.run_steps(3);
    harness.state_mut().shell.ws.put("Add task", Task::new("Added right after"));
    harness.run_steps(2);
    harness.get_by_label("Undo").click();
    harness.run_steps(3);
    let ws = &harness.state().shell.ws;
    assert!(!ws.tasks.get(&first).unwrap().is_done());
    assert_eq!(ws.tasks.items().len(), 5);
}

#[test]
fn a_save_that_fails_is_shown_and_loses_nothing() {
    let dir = core_model::fsx::scratch("save-fails");
    let mut harness = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
    harness.run();
    let file = dir.join("workspace/tasks.json");
    std::fs::create_dir_all(file.join("in the way")).unwrap();
    harness.state_mut().shell.ws.put("Add task", Task::new("Not lost"));
    harness.state_mut().shell.run(Cmd::Save);
    harness.run_steps(3);
    assert!(harness.state().shell.ws.has_unsaved());
    assert!(!harness.state().shell.toasts.texts().is_empty());
    shot(&mut harness, "save-problem");
    std::fs::remove_dir_all(&file).unwrap();
    harness.state_mut().shell.run(Cmd::Save);
    harness.run_steps(3);
    assert!(!harness.state().shell.ws.has_unsaved());
    drop(harness);
    let harness = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
    assert_eq!(harness.state().shell.ws.tasks.items()[0].title, "Not lost");
}

#[test]
fn a_reminder_that_came_due_while_the_app_slept_is_shown() {
    let harness = app_with("reminder", [1180.0, 760.0], Config::default(), |ws| {
        let at = |minutes: i64| jiff::Span::new().minutes(minutes);
        let now = time::local(time::now());
        let start = now.checked_add(at(7)).unwrap().datetime();
        let when = |start: jiff::civil::DateTime| {
            let end = start.checked_add(at(30)).unwrap();
            When::Time { start, end, zone: time::zone_name(&time::local_zone()) }
        };
        let mut due = Event::new("Train to Utrecht", when(start));
        due.reminders = vec![Reminder(10)];
        let mut later = Event::new("Much later", when(start.checked_add(at(300)).unwrap()));
        later.reminders = vec![Reminder(10)];
        ws.put_all("Add", [due, later].map(core_model::workspace::Stored::wrap).to_vec());
        ws.set_state("reminded", now.checked_sub(at(20)).unwrap().timestamp().to_string().into());
    });
    let mut harness = harness;
    harness.run_steps(3);
    let texts = harness.state().shell.toasts.texts().join("\n");
    assert!(texts.contains("Train to Utrecht in ") && !texts.contains("Much later"), "{texts}");
}

#[test]
fn a_folder_that_cannot_be_opened_is_explained_and_can_be_tried_again() {
    let dir = core_model::fsx::scratch("start-busy");
    let root = dir.join("workspace");
    let other = core_model::Workspace::open(&root, core_model::store::Writer::inline()).unwrap();
    let mut h = start(&root, dir.join("config.json"));
    h.run();
    h.get_by_label_contains("is already open in another window");
    shot(&mut h, "start-busy");
    h.get_by_label("Try again").click();
    h.run();
    h.get_by_label_contains("is already open in another window");
    drop(other);
    h.get_by_label("Try again").click();
    h.run();
    assert!(matches!(h.state(), Window::Open(_)));
}

#[test]
fn a_folder_that_is_gone_is_not_replaced_by_an_empty_one() {
    let dir = core_model::fsx::scratch("start-gone");
    let (root, moved) = (dir.join("workspace"), dir.join("moved"));
    let config = dir.join("config.json");
    Config { workspace: Some(root.clone()), ..Config::default() }.save(&config).unwrap();
    let mut ws = core_model::Workspace::open(&root, core_model::store::Writer::inline()).unwrap();
    some_content(&mut ws);
    drop(ws);
    std::fs::rename(&root, &moved).unwrap();
    let mut h = start(&root, config);
    h.run();
    h.get_by_label_contains("There is no folder");
    shot(&mut h, "start-gone");
    h.get_by_label("Try again").click();
    h.run();
    assert!(!root.exists() && matches!(h.state(), Window::Stuck(_)));
    std::fs::rename(&moved, &root).unwrap();
    h.get_by_label("Try again").click();
    h.run();
    let Window::Open(app) = h.state() else { panic!("the folder is back") };
    assert_eq!(app.shell.ws.pages.len(), 3);
}

#[test]
fn a_folder_that_was_never_used_is_made() {
    let dir = core_model::fsx::scratch("start-first");
    let root = dir.join("workspace");
    let mut h = start(&root, dir.join("config.json"));
    h.run();
    assert!(root.is_dir() && matches!(h.state(), Window::Open(_)));
}

#[test]
fn a_folder_from_a_newer_version_is_left_alone_and_another_can_be_opened() {
    let dir = core_model::fsx::scratch("start-newer");
    let root = dir.join("workspace");
    drop(core_model::Workspace::open(&root, core_model::store::Writer::inline()).unwrap());
    let marker = root.join("workspace.json");
    let newer = std::fs::read_to_string(&marker).unwrap().replace("\"version\": 1", "\"version\": 99");
    std::fs::write(&marker, &newer).unwrap();
    let mut h = start(&root, dir.join("config.json"));
    h.run();
    h.get_by_label_contains("newer version");
    let field = h.get_by_role_and_label(Role::TextInput, "Folder to open");
    field.focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    let other = dir.join("other");
    h.get_by_role_and_label(Role::TextInput, "Folder to open").type_text(other.to_str().unwrap());
    h.run();
    h.get_by_label("Open this folder").click();
    h.run();
    let Window::Open(app) = h.state() else { panic!("the other folder opens") };
    assert_eq!(app.shell.ws.root(), other);
    assert_eq!(app.shell.config.workspace.as_deref(), Some(other.as_path()));
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), newer);
}

#[test]
fn the_window_opens_as_large_as_it_was_also_when_everything_is_larger() {
    let config = Config { zoom: 1.5, ..Config::default() };
    let mut h = app_with("window-size", [1180.0, 760.0], config, |_| {});
    h.run();
    let seen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
    h.input_mut().viewports.entry(ViewportId::ROOT).or_default().inner_rect = Some(seen);
    h.run_steps(2);
    assert_eq!(h.state().shell.window, Some([1200.0, 900.0]));
}

#[test]
fn quick_capture_keeps_the_keyboard_when_the_kind_changes() {
    let mut harness = app("capture-kind");
    harness.run();
    harness.state_mut().shell.run(Cmd::Capture);
    harness.run_steps(4);
    harness.event(Input::Text("Call ".into()));
    harness.run_steps(2);
    harness.get_by_role_and_label(Role::RadioButton, "Note").click();
    harness.run_steps(3);
    harness.event(Input::Text("Ada".into()));
    harness.run_steps(2);
    harness.get_by_label("Save note").click();
    harness.run_steps(3);
    let ws = &harness.state().shell.ws;
    assert_eq!(ws.pages.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["Call Ada"]);
}

#[test]
fn quick_capture_still_has_its_words_after_a_restart() {
    let dir = core_model::fsx::scratch("capture-restart");
    let mut harness = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
    harness.run();
    harness.state_mut().shell.run(Cmd::Capture);
    harness.run_steps(4);
    harness.event(Input::Text("Call Ada".into()));
    harness.run_steps(2);
    harness.state_mut().shell.run(Cmd::Save);
    harness.run_steps(3);
    drop(harness);
    let mut harness = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
    harness.run();
    harness.state_mut().shell.run(Cmd::Capture);
    harness.run_steps(4);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    let shell = &harness.state().shell;
    assert_eq!(shell.ws.tasks.items()[0].title, "Call Ada");
    assert_eq!(shell.ws.typed("capture"), "");
}

#[test]
fn what_is_typed_right_after_a_shortcut_goes_to_what_it_opens() {
    let mut harness = app("type-ahead");
    let page = harness.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Page", "one");
    harness.state_mut().shell.run(Cmd::Go(crate::route::Route::Page(page.clone())));
    harness.run();
    harness.get_by_label("Text of the page").focus();
    harness.run();
    let type_ahead = |harness: &mut Harness<'static, crate::App>, key: Key, text: &str| {
        harness.key_press_modifiers(Modifiers::COMMAND, key);
        harness.event(Input::Text(text.into()));
        harness.run_steps(5);
    };
    type_ahead(&mut harness, Key::K, "zebra");
    harness.get_by_label_contains("Task: zebra");
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    harness.event(Input::Text("!".into()));
    harness.run_steps(3);
    type_ahead(&mut harness, Key::N, "New one");
    harness.key_press(Key::Enter);
    harness.run();
    let ws = &mut harness.state_mut().shell.ws;
    assert!(ws.pages.body(&page).unwrap().contains('!'), "the keyboard went back to the text");
    assert_eq!(ws.pages.body(&page).unwrap().replace('!', ""), "one");
    assert!(ws.pages.iter().any(|p| p.title == "New one"));
}

fn date_of_calendar(app: &App) -> Option<jiff::civil::Date> {
    app.shell.ws.state("calendar")?.get("date")?.as_str()?.parse().ok()
}

#[test]
fn the_small_month_opens_a_day() {
    let mut harness = app_with("small-month", [1180.0, 900.0], Config::default(), |ws| {
        let day = time::today().first_of_month().with().day(16).build().unwrap();
        for hour in [9, 11, 14] {
            let [start, end] = [hour, hour + 1].map(|hour| day.at(hour, 0, 0, 0));
            let zone = time::zone_name(&time::local_zone());
            ws.put("Add", Event::new(format!("At {hour}"), When::Time { start, end, zone }));
        }
    });
    harness.run_steps(3);
    let day = time::today().first_of_month().with().day(16).build().unwrap();
    harness.get_by_role_and_label(Role::Group, "Month");
    harness.get_by_label(&format!("{}, 3 events", day.strftime("%-d %B"))).click();
    harness.run_steps(4);
    assert_eq!(harness.state().shell.route, Route::Home(Some(day)));
    // Beside the calendar it moves the calendar.
    harness.state_mut().shell.run(Cmd::Go(Route::Calendar));
    harness.run_steps(4);
    let day = time::add_days(day, 1);
    harness.get_by_role_and_label(Role::Button, &day.strftime("%-d %B").to_string()).click();
    harness.run_steps(4);
    assert_eq!(harness.state().shell.route, Route::Calendar);
    assert_eq!(date_of_calendar(harness.state()), Some(day));
}

#[test]
fn the_small_month_is_one_stop_with_arrows() {
    let mut harness = app("small-month-keys");
    harness.run_steps(3);
    let today = time::today();
    harness.get_by_role_and_label(Role::Group, "Month").focus();
    harness.run_steps(2);
    for key in [Key::ArrowDown, Key::ArrowRight, Key::PageDown, Key::PageUp, Key::Enter] {
        harness.key_press(key);
        harness.run_steps(2);
    }
    let there = time::add_days(today, 8);
    let there = there.saturating_add(jiff::Span::new().months(1)).saturating_sub(jiff::Span::new().months(1));
    harness.run_steps(3);
    assert_eq!(harness.state().shell.route, Route::Home(Some(there)));
    // The tools of the pointer are no stops of their own.
    harness.get_by_label("Month after").click();
    harness.run_steps(2);
    let next = there.first_of_month().saturating_add(jiff::Span::new().months(1));
    assert!(harness.query_all_by_label_contains(&next.strftime("16 %B").to_string()).next().is_some());
}

#[test]
fn a_low_window_gives_the_room_of_the_small_month_to_the_list() {
    for (height, month) in [(760.0, true), (680.0, false), (400.0, false), (240.0, false)] {
        let mut harness = app_with("sidebar-low", [900.0, height], Config::default(), some_content);
        harness.run_steps(3);
        assert_eq!(harness.query_by_role_and_label(Role::Group, "Month").is_some(), month, "{height}");
        for name in ["Trash", "Settings"] {
            let rect = harness.get_by_role_and_label(Role::ListItem, name).rect();
            assert!(height < 420.0 || rect.max.y <= height, "{name} at {rect:?} in {height}");
        }
    }
}

#[test]
fn everything_new_starts_at_one_button() {
    let mut harness = app_with("one-new", [1180.0, 760.0], Config::default(), some_content);
    harness.run_steps(3);
    assert_eq!(harness.query_all_by_role_and_label(Role::Button, "New").count(), 1);
}

#[test]
fn a_project_knows_how_much_is_done() {
    let mut harness = app("project-share");
    let shell = &mut harness.state_mut().shell;
    let [some, none] = ["Garden", "Empty"].map(|name| shell.ws.put("Add", Project::new(name, Tint::Green)));
    for done in [true, false, false, false] {
        let done = done.then(time::now);
        shell.ws.put("Add", Task { done, project: Some(some.clone()), ..Task::new("Dig") });
    }
    assert_eq!(crate::parts::project_share(shell, &some), Some(0.25));
    assert_eq!(crate::parts::project_share(shell, &none), None);
}
