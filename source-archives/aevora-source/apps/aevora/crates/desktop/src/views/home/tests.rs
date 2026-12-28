use super::cases::a_day;
use super::*;
use crate::app::App;
use crate::testing::{app, app_with, open, shot};
use crate::views::tasks::tests::{LOOKS, click, click_row, has_row, press, press_with, row, run, task, write};
use core_model::calendar::{Event, When};
use core_model::config::{Config, ThemeChoice};
use core_model::tasks::{Priority, State, TaskView};
use core_model::{Id, Ref, RefKind, Workspace};
use eframe::egui::accesskit::Role as Kind;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use jiff::civil::time as clock;

type Window = Harness<'static, App>;

const LARGE: [f32; 2] = [1440.0, 900.0];

fn plain(ws: &mut Workspace) {
    let today = time::today();
    let mut add = |title: &str, change: &dyn Fn(&mut Task)| {
        let mut task = Task::new(title);
        change(&mut task);
        ws.put("Add", task)
    };
    add("Ask about the key", &|t| t.due = Some(time::add_days(today, -1)));
    add("Water the seedlings", &|t| {
        t.plan(Some(today), Some(clock(9, 0, 0, 0)));
        t.set_minutes(Some(25));
    });
    add("Draw the beds", &|t| t.plan(Some(today), None));
    add("Read the lease", &|t| t.plan_evening(today));
    add("Order soil", &|t| t.plan(Some(time::add_days(today, 1)), None));
}

fn home(name: &str, size: [f32; 2]) -> Window {
    let mut window = app_with(name, size, Config::default(), plain);
    window.run_steps(4);
    window
}

fn heads(window: &Window) -> Vec<String> {
    let names = ["Late", "Today", "Planned", "This evening", "Evening", "Due", "Left open", "Done today", "Done"];
    let nodes = window.root().children_recursive();
    let labels = nodes.filter_map(|n| {
        let node = n.accesskit_node();
        node.label().or_else(|| node.value()).map(|l| (n.rect().min.y, l))
    });
    let mut found: Vec<(f32, String)> =
        labels.filter(|(_, l)| names.iter().any(|name| l.starts_with(&format!("{name}, ")))).collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, label)| label).collect()
}

fn wait(window: &mut Window) {
    for _ in 0..140 {
        window.step();
    }
}

fn drag(window: &mut Window, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    window.hover_at(from);
    window.run_steps(1);
    window.event(button(from, true));
    window.run_steps(1);
    for at in [from + vec2(0.0, 12.0), to, to] {
        window.event(egui::Event::PointerMoved(at));
        window.run_steps(3);
    }
    window.event(button(to, false));
    window.run_steps(4);
}

#[test]
fn the_day_has_its_groups_and_a_sentence() {
    let window = home("day-groups", LARGE);
    assert_eq!(heads(&window), ["Late, 1", "Today, 2", "This evening, 1"]);
    window.get_by_label("4 to do, 25 min planned. The last one ends at 09:25.");
}

#[test]
fn a_task_planned_for_another_day_takes_no_time_today() {
    let today = time::today();
    let mut window = app_with("day-due-planned", LARGE, Config::default(), |ws| {
        plain(ws);
        let mut task = Task { due: Some(today), ..Task::new("Buy a hose") };
        task.plan(Some(time::add_days(today, 3)), None);
        task.set_minutes(Some(30));
        ws.put("Add", task);
    });
    window.run_steps(4);
    assert!(has_row(&window, "Buy a hose"));
    window.get_by_label("5 to do, 25 min planned. The last one ends at 09:25.");
    run(&mut window, Cmd::Go(Route::Tasks(TaskView::All)));
    let said = crate::views::tasks::tests::drawn(&window);
    let sums: Vec<_> = said.iter().filter(|(text, _)| text.ends_with(" planned")).map(|(text, _)| text).collect();
    assert_eq!(sums, ["25 min planned"]);
}

#[test]
fn late_tasks_move_to_today_in_one_step_and_keep_their_last_day() {
    let mut window = home("day-late", LARGE);
    let due = task(&window, "Ask about the key").due;
    click(&mut window, "Move to today");
    let moved = task(&window, "Ask about the key");
    assert_eq!((moved.start, moved.due), (Some(time::today()), due));
    assert_eq!(heads(&window), ["Today, 3", "This evening, 1"]);
    run(&mut window, Cmd::Undo);
    assert_eq!(task(&window, "Ask about the key").start, None);
}

#[test]
fn a_typed_line_shows_what_it_became_and_is_added_to_the_day() {
    let mut window = home("day-add", LARGE);
    press(&mut window, Key::N);
    write(&mut window, "Call the printer 14:00 30m !high #print");
    for sign in ["Today", "14:00", "30 min", "High priority", "print"] {
        assert!(window.query_all_by_label(sign).any(|n| n.accesskit_node().role() == Kind::Label), "{sign}");
    }
    click(&mut window, "Keep \"30m\" as words");
    press(&mut window, Key::Enter);
    let made = task(&window, "Call the printer 30m");
    assert_eq!((made.start, made.at(), made.minutes()), (Some(time::today()), Some(clock(14, 0, 0, 0)), None));
    assert_eq!((made.priority, made.tags), (Priority::High, vec!["print".to_string()]));
    // The field stays for the next one, and Escape closes it.
    write(&mut window, "Buy stamps");
    press(&mut window, Key::Enter);
    assert!(has_row(&window, "Buy stamps"));
    press(&mut window, Key::Escape);
    assert!(window.query_by_role_and_label(Kind::TextInput, "Add a task").is_none());
}

#[test]
fn a_line_for_another_day_says_where_it_went() {
    let mut window = home("day-add-away", LARGE);
    press(&mut window, Key::N);
    write(&mut window, "Buy stamps tomorrow");
    press(&mut window, Key::Enter);
    assert!(!has_row(&window, "Buy stamps"));
    window.get_by_label_contains("Task added to tomorrow");
}

#[test]
fn what_was_typed_is_still_there_after_a_restart() {
    let dir = core_model::fsx::scratch("day-kept");
    let mut window = open(&dir, LARGE, Config::default(), plain);
    window.run_steps(3);
    press(&mut window, Key::N);
    write(&mut window, "Half a thought");
    drop(window);
    let mut window = open(&dir, LARGE, Config::default(), |_| {});
    window.run_steps(3);
    let field = window.get_by_role_and_label(Kind::TextInput, "Add a task");
    assert_eq!(field.value().as_deref(), Some("Half a thought"));
}

#[test]
fn shift_and_enter_keep_the_line_as_a_note() {
    let mut window = home("day-note", LARGE);
    press(&mut window, Key::N);
    write(&mut window, "The green must be darker");
    press_with(&mut window, Modifiers::SHIFT, Key::Enter);
    let ws = &window.state().shell.ws;
    assert!(ws.pages.iter().any(|p| p.title == "The green must be darker"));
    assert_eq!(ws.tasks.items().len(), 5);
}

#[test]
fn a_ticked_task_stays_a_moment_and_goes_to_the_done_ones() {
    let mut window = home("day-tick", LARGE);
    click(&mut window, "Done: Draw the beds");
    assert!(has_row(&window, "Draw the beds"));
    assert_eq!(heads(&window), ["Late, 1", "Today, 2", "This evening, 1"]);
    wait(&mut window);
    assert!(!has_row(&window, "Draw the beds"));
    assert_eq!(heads(&window), ["Late, 1", "Today, 1", "This evening, 1", "Done today, 1"]);
    click(&mut window, "Done today, 1");
    assert!(has_row(&window, "Draw the beds"));
}

#[test]
fn the_keys_change_the_row_that_has_the_keyboard() {
    let mut window = home("day-keys", LARGE);
    press(&mut window, Key::ArrowDown);
    press(&mut window, Key::T);
    assert_eq!(task(&window, "Ask about the key").start, Some(time::today()));
    press(&mut window, Key::E);
    assert!(task(&window, "Ask about the key").is_evening(time::today()));
    press(&mut window, Key::Num1);
    assert_eq!(task(&window, "Ask about the key").priority, Priority::High);
    press(&mut window, Key::Space);
    assert!(task(&window, "Ask about the key").is_done());
    press(&mut window, Key::Space);
    assert!(!task(&window, "Ask about the key").is_done());
    assert!(window.state().shell.peek.is_none(), "Space does not open it");
    press(&mut window, Key::Enter);
    assert_eq!(window.state().shell.peek.as_ref().unwrap().id, task(&window, "Ask about the key").id);
    press(&mut window, Key::Delete);
    assert!(!window.state().shell.ws.tasks.items().iter().any(|t| t.title == "Ask about the key"));
}

#[test]
fn keys_open_the_menus_of_a_row() {
    let mut window = home("day-key-menus", LARGE);
    for (key, line) in [(Key::L, "45 min"), (Key::S, "Waiting"), (Key::D, "Someday")] {
        window.ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
        let id = window.state().shell.ws.tasks.items()[2].id.clone();
        window.state_mut().shell.peek = Some(Ref::new(RefKind::Task, id));
        window.run_steps(3);
        press(&mut window, key);
        assert!(window.query_all_by_label(line).any(|n| n.accesskit_node().role() == Kind::MenuItem), "{key:?}");
        click(&mut window, line);
        window.run_steps(3);
    }
    let changed = task(&window, "Draw the beds");
    assert!(changed.is_someday());
    assert_eq!((changed.minutes(), changed.state()), (Some(45), State::Waiting));
}

#[test]
fn several_tasks_change_together_from_the_bar() {
    let mut window = home("day-picked", LARGE);
    click_row(&mut window, "Water the seedlings", Modifiers::COMMAND);
    click_row(&mut window, "Read the lease", Modifiers::SHIFT);
    window.get_by_label("3 tasks");
    click(&mut window, "Length");
    click(&mut window, "1 h");
    let titles = ["Water the seedlings", "Draw the beds", "Read the lease"];
    assert!(titles.iter().all(|title| task(&window, title).minutes() == Some(60)));
    run(&mut window, Cmd::Undo);
    assert_eq!(task(&window, "Draw the beds").minutes(), None);
    let bar = window.get_all_by_label("Done").rfind(|n| n.accesskit_node().role() == Kind::Button).unwrap();
    bar.click();
    window.run_steps(3);
    assert!(titles.iter().all(|title| task(&window, title).is_done()));
    assert!(window.query_by_label("3 tasks").is_none());
}

#[test]
fn shift_and_arrows_pick_and_escape_lets_go() {
    let mut window = home("day-reach", LARGE);
    press(&mut window, Key::ArrowDown);
    press_with(&mut window, Modifiers::SHIFT, Key::ArrowDown);
    window.get_by_label("2 tasks");
    press_with(&mut window, Modifiers::SHIFT, Key::ArrowDown);
    window.get_by_label("3 tasks");
    press_with(&mut window, Modifiers::SHIFT, Key::ArrowUp);
    window.get_by_label("2 tasks");
    press(&mut window, Key::Escape);
    assert!(window.query_by_label("2 tasks").is_none());
}

#[test]
fn a_row_that_is_dropped_on_a_group_goes_there() {
    let mut window = home("day-drag", LARGE);
    let from = row(&window, "Draw the beds").rect().center() - vec2(60.0, 0.0);
    let to = row(&window, "Read the lease").rect().center() - vec2(60.0, 0.0);
    drag(&mut window, from, to);
    assert!(task(&window, "Draw the beds").is_evening(time::today()));
    assert_eq!(heads(&window), ["Late, 1", "Today, 1", "This evening, 2"]);
    let from = row(&window, "Ask about the key").rect().center() - vec2(60.0, 0.0);
    let to = row(&window, "Water the seedlings").rect().center() - vec2(60.0, 0.0);
    drag(&mut window, from, to);
    assert_eq!(task(&window, "Ask about the key").start, Some(time::today()));
}

#[test]
fn a_menu_of_a_row_plans_and_starts_the_timer() {
    let mut window = home("day-tools", LARGE);
    let place = row(&window, "Draw the beds").rect();
    window.hover_at(place.center());
    window.run_steps(3);
    let button = |window: &mut Window, label: &str| {
        let found = window.get_all_by_label(label).find(|n| place.contains(n.rect().center()));
        found.unwrap_or_else(|| panic!("no {label} in the row")).click();
        window.run_steps(3);
    };
    button(&mut window, "Start the timer");
    let id = task(&window, "Draw the beds").id;
    assert_eq!(window.state().shell.timer.task, Some(id));
    window.hover_at(place.center());
    window.run_steps(3);
    button(&mut window, "More");
    click(&mut window, "Tomorrow");
    assert_eq!(task(&window, "Draw the beds").start, Some(time::add_days(time::today(), 1)));
    window.get_by_label_contains("Task moved to tomorrow");
}

#[test]
fn another_day_plans_for_that_day() {
    let mut window = home("day-other", LARGE);
    click(&mut window, "Next day");
    assert_eq!(heads(&window), ["Planned, 1"]);
    assert!(has_row(&window, "Order soil"));
    press(&mut window, Key::N);
    write(&mut window, "Fetch the van 8:00");
    press(&mut window, Key::Enter);
    let made = task(&window, "Fetch the van");
    assert_eq!((made.start, made.at()), (Some(time::add_days(time::today(), 1)), Some(clock(8, 0, 0, 0))));
    press(&mut window, Key::Escape);
    click(&mut window, "Previous day");
    click(&mut window, "Previous day");
    assert_eq!(heads(&window), ["Left open, 1"]);
    click(&mut window, "Move to today");
    assert_eq!(task(&window, "Ask about the key").start, Some(time::today()));
    // The stepper goes back to today.
    let back = window.get_all_by_label("Today").find(|n| n.rect().min.y < 90.0 && n.rect().min.x > 290.0);
    back.unwrap().click();
    window.run_steps(3);
    assert_eq!(window.state().shell.route, Route::Home(None));
}

#[test]
fn what_is_shown_can_be_chosen_and_is_kept() {
    let mut window = home("day-display", LARGE);
    click(&mut window, "Display");
    click(&mut window, "Group by project");
    assert_eq!(heads(&window), ["Late, 1"]);
    window.get_by_label("No project, 3");
    let kept = window.state().shell.ws.state(DISPLAY).cloned().unwrap();
    assert_eq!((kept["projects"].as_bool(), kept["events"].as_bool()), (Some(true), Some(true)));
}

#[test]
fn a_workspace_that_is_only_looked_at_keeps_no_state_of_the_day() {
    let mut window = home("day-untouched", LARGE);
    click(&mut window, "Next day");
    click(&mut window, "Previous day");
    assert!(window.state().shell.ws.state(DISPLAY).is_none());
}

/// An event that runs the whole day until a minute before midnight.
fn with_event(ws: &mut Workspace) {
    plain(ws);
    let today = time::today();
    let zone = time::zone_name(&time::local_zone());
    let when = When::Time { start: today.at(0, 0, 0, 0), end: today.at(23, 59, 0, 0), zone };
    let place = "https://meet.example/proof".to_string();
    ws.put("Add", Event { location: place, ..Event::new("Proof check", when) });
}

#[test]
fn an_event_of_today_opens_and_so_does_its_link() {
    let mut window = app_with("day-event", LARGE, Config::default(), with_event);
    window.run_steps(4);
    window.get_by_label("Open link").click();
    let mut links = Vec::new();
    for _ in 0..3 {
        window.step();
        for command in &window.output().platform_output.commands {
            if let egui::OutputCommand::OpenUrl(open) = command {
                links.push(open.url.clone());
            }
        }
    }
    assert_eq!(links, ["https://meet.example/proof"]);
    assert!(window.state().shell.peek.is_none(), "the event does not open too");
    row(&window, "Proof check").click();
    window.run_steps(3);
    assert_eq!(window.state().shell.peek.as_ref().map(|p| p.kind), Some(RefKind::Event));
}

#[test]
fn the_page_fits_into_every_window() {
    for size in [LARGE, [1180.0, 760.0], [900.0, 700.0], [760.0, 900.0], [480.0, 800.0], [320.0, 240.0]] {
        let mut window = app_with(&format!("day-fits-{}", size[0]), size, Config::default(), with_event);
        window.run_steps(4);
        for label in ["Proof check", "Water the seedlings"] {
            let rect = row(&window, label).rect();
            assert!(rect.min.x >= 0.0 && rect.max.x <= size[0], "{label} at {rect:?} in {size:?}");
        }
    }
}

#[test]
fn the_hours_come_over_a_narrow_page() {
    let mut window = home("day-over", [900.0, 700.0]);
    let hours = |window: &Window| window.query_by_label("Higher hours").is_some();
    assert!(!hours(&window));
    click(&mut window, "Show the day");
    assert!(hours(&window));
    press(&mut window, Key::Escape);
    assert!(!hours(&window));
}

#[test]
fn a_new_workspace_offers_the_first_steps() {
    let mut window = app("day-new");
    window.run_steps(4);
    window.get_by_label("Nothing planned.");
    window.get_by_label("Bring your notes");
    click(&mut window, "Write your first task");
    write(&mut window, "Water the seedlings");
    press(&mut window, Key::Enter);
    assert!(has_row(&window, "Water the seedlings"));
    assert!(window.query_by_label("Look at the example").is_none());
    assert_eq!(heads(&window), ["Today, 1"]);
}

#[test]
fn the_example_comes_from_the_first_steps() {
    let mut window = app("day-example");
    window.run_steps(4);
    click(&mut window, "Look at the example");
    assert!(samples::present(&window.state().shell.ws));
}

#[test]
fn the_line_at_the_foot_opens_the_journal() {
    let mut window = app_with("day-journal", LARGE, Config::default(), a_day);
    window.run_steps(4);
    let line = window.get_all_by_label("Journal").max_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x)).unwrap();
    line.click();
    window.run_steps(3);
    assert_eq!(window.state().shell.route, Route::Journal(None));
}

#[test]
fn a_canvas_that_was_opened_leads_back_to_a_picture() {
    let mut canvas: Option<Id> = None;
    let mut window = app_with("day-large-canvas", [1180.0, 900.0], Config::default(), |ws| {
        let id = ws.boards.create(core_model::canvas::Info::new("Garden map"));
        let mut draft = ws.boards.get_mut(&id).unwrap().edit(core_model::Actor::Human, "Fill");
        for i in 0..1_600 {
            let text = core_model::canvas::Kind::Sticky { text: "Bed".into() };
            draft.put(core_model::canvas::Node::new(text, f64::from(i % 40) * 200.0, f64::from(i / 40) * 200.0));
        }
        draft.commit().unwrap();
        canvas = Some(id);
    });
    let id = canvas.unwrap();
    run(&mut window, Cmd::Go(Route::Canvas(id.clone())));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    run(&mut window, Cmd::Go(Route::Canvases));
    let state = window.state().shell.ws.state(&format!("canvas.sketch.{id}")).cloned();
    assert!(state.and_then(|s| s.get("boxes")?.as_array().map(Vec::len)).is_some_and(|n| n > 10));
}

#[test]
fn a_canvas_that_was_never_opened_has_its_picture() {
    let mut canvas = None;
    let mut window = app_with("day-canvas", [1180.0, 900.0], Config::default(), |ws| {
        let id = ws.boards.create(core_model::canvas::Info::new("Garden map"));
        let mut draft = ws.boards.get_mut(&id).unwrap().edit(core_model::Actor::Human, "Fill");
        let text = core_model::canvas::Kind::Sticky { text: "Sun from ten".into() };
        draft.put(core_model::canvas::Node::new(text, 0.0, 0.0));
        draft.commit().unwrap();
        canvas = Some(id);
    });
    run(&mut window, Cmd::Go(Route::Canvases));
    window.run_steps(6);
    let state = window.state().shell.ws.state(&format!("canvas.sketch.{}", canvas.unwrap())).cloned();
    assert_eq!(state.and_then(|s| s.get("boxes")?.as_array().map(Vec::len)), Some(1));
}

#[test]
fn a_project_that_is_typed_has_its_color() {
    let window = app_with("day-typed", [1180.0, 900.0], Config::default(), |ws| {
        ws.put("Add project", core_model::projects::Project::new("Garden plan", core_model::projects::Tint::Green));
    });
    let shell = &window.state().shell;
    let marks = crate::parts::quick_marks(shell, "Sow peas #home @garden");
    let look = theme().tint(core_model::projects::Tint::Green);
    assert_eq!(marks[1].1, (look.paper, look.text));
    assert_ne!(marks[0].1, marks[1].1);
}

#[test]
fn a_tag_and_a_project_are_tinted_while_they_are_typed() {
    let mut window = app_with("day-tinted", LARGE, Config::default(), |ws| {
        ws.put("Add project", core_model::projects::Project::new("Garden", core_model::projects::Tint::Green));
    });
    window.run_steps(4);
    press(&mut window, Key::N);
    write(&mut window, "Sow peas #home @garden");
    let fills: Vec<_> = window.output().shapes.iter().map(|s| &s.shape).collect();
    let is_there = |color| fills.iter().any(|s| format!("{s:?}").contains(&format!("fill: {color:?}")));
    let t = theme();
    assert!(is_there(t.tint(core_model::projects::Tint::Green).paper), "the project");
    assert!(is_there(t.tint(crate::kit::tag_tint("home")).paper), "the tag");
}

#[test]
fn an_age_reads_like_a_sentence() {
    let zone = time::local_zone();
    let at = |day: i8, hour: i8, minute: i8| {
        zone.to_zoned_datetime(jiff::civil::date(2026, 4, day).at(hour, minute, 0, 0)).unwrap().timestamp()
    };
    let now = at(16, 10, 35);
    let ages = [at(16, 10, 35), at(16, 10, 15), at(16, 8, 0), at(15, 23, 0), at(14, 9, 0), at(1, 9, 0)];
    let words = ["just now", "20 min ago", "2 h ago", "yesterday", "Tuesday", "1 Apr"];
    assert_eq!(ages.map(|then| crate::parts::ago(then, now)), words);
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_a_day() {
    for (theme, look) in LOOKS {
        for (size, end) in [(LARGE, ""), ([760.0, 800.0], "-760"), ([480.0, 800.0], "-480")] {
            for case in cases() {
                let name = format!("a1-{}{end}-{look}", case.name);
                let mut window = app_with(&name, size, Config { theme, ..Config::default() }, |_| {});
                let route = (case.route)(&window.state().shell);
                run(&mut window, Cmd::Go(route));
                (case.act)(&mut window);
                shot(&mut window, &name);
            }
        }
        for (size, end) in [(LARGE, ""), ([480.0, 800.0], "-480")] {
            let mut window =
                app_with(&format!("a1-new{end}-{look}"), size, Config { theme, ..Config::default() }, |_| {});
            shot(&mut window, &format!("a1-new{end}-{look}"));
        }
    }
    let config = Config { theme: ThemeChoice::Light, ..Config::default() };
    let mut window = app_with("a1-over", LARGE, config, a_day);
    window.run_steps(3);
    let place = row(&window, "Ask Ines which beds stay for winter").rect();
    window.hover_at(place.center());
    shot(&mut window, "a1-hover-light");
}

#[test]
fn details_close_when_the_place_changes() {
    let mut window = home("day-details-left", LARGE);
    let open = |window: &Window| window.state().shell.peek.is_some();
    for place in ["Calendar", "Notes", "Agents", "Settings"] {
        click_row(&mut window, "Draw the beds", egui::Modifiers::NONE);
        assert!(open(&window));
        window.get_all_by_role_and_label(Kind::ListItem, place).next().unwrap().click();
        window.run_steps(4);
        assert!(!open(&window), "{place}");
        run(&mut window, Cmd::Go(Route::Home(None)));
    }
    click_row(&mut window, "Draw the beds", egui::Modifiers::NONE);
    run(&mut window, Cmd::OpenTab(Route::Search));
    assert!(!open(&window));
}

#[test]
fn escape_closes_the_details_that_the_pointer_opened() {
    let mut window = home("day-details-escape", LARGE);
    let open = |window: &Window| window.state().shell.peek.is_some();
    click_row(&mut window, "Draw the beds", egui::Modifiers::NONE);
    assert!(open(&window));
    press(&mut window, Key::Escape);
    assert!(!open(&window));
    // A field and a menu take the key first.
    click_row(&mut window, "Draw the beds", egui::Modifiers::NONE);
    window.get_by_label("Add a step").click();
    window.run_steps(3);
    press(&mut window, Key::Escape);
    assert!(open(&window), "the field takes it");
    window.get_all_by_label("More").last().unwrap().click();
    window.run_steps(3);
    press(&mut window, Key::Escape);
    assert!(open(&window), "the menu takes it");
    press(&mut window, Key::Escape);
    assert!(!open(&window));
}

#[test]
fn there_is_one_page_for_today() {
    let mut window = home("day-one", LARGE);
    click(&mut window, "Tasks");
    assert_eq!(window.state().shell.route, Route::Tasks(TaskView::All));
    click(&mut window, "Today");
    assert_eq!(window.state().shell.route, Route::Home(None));
}

/// The lines of the open menu.
fn lines(window: &Window) -> Vec<String> {
    let mut lines: Vec<(f32, String)> = window
        .query_all_by_role(Kind::MenuItem)
        .map(|n| (n.rect().min.y, n.accesskit_node().label().unwrap_or_default()))
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines.into_iter().map(|(_, line)| line).collect()
}

#[test]
fn a_task_has_the_same_menu_everywhere() {
    let project = std::cell::RefCell::new(None);
    let mut window = app_with("day-one-menu", LARGE, Config::default(), |ws| {
        plain(ws);
        let garden = ws.put("Add", core_model::projects::Project::new("Garden", core_model::projects::Tint::Green));
        let task = ws.tasks.items().iter().find(|t| t.title == "Draw the beds").unwrap().id.clone();
        ws.change::<Task>("Move", &task, |t| t.project = Some(garden.clone()));
        project.replace(Some(garden));
    });
    window.run_steps(4);
    let garden = project.take().unwrap();
    let overview = Route::Project(garden, crate::route::ProjectTab::Overview);
    let mut menus = Vec::new();
    for route in [Route::Home(None), Route::Tasks(TaskView::All), overview, Route::Calendar] {
        run(&mut window, Cmd::Go(route.clone()));
        let row = window
            .query_all_by_role(Kind::ListItem)
            .rfind(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("Draw the beds")));
        row.unwrap_or_else(|| panic!("no row in {route:?}")).click_secondary();
        window.run_steps(4);
        menus.push((route, lines(&window)));
        press(&mut window, Key::Escape);
    }
    let first = menus[0].1.clone();
    for name in ["Next week", "Length", "Make an event of it", "Copy as text", "Move to the trash"] {
        assert!(first.iter().any(|line| line == name), "{name} in {first:?}");
    }
    for (route, menu) in menus {
        assert_eq!(menu, first, "{route:?}");
    }
}
