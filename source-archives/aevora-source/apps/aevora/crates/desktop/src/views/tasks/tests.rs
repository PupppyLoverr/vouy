use crate::route::{ProjectTab, Route};
use crate::shell::Cmd;
use crate::testing::{app_with, open, shot};
use core_model::calendar::{Event, When};
use core_model::canvas::{Info, mind};
use core_model::config::{Config, ThemeChoice};
use core_model::projects::{Project, Tint};
use core_model::tasks::{Priority, Subtask, Task, TaskView};
use core_model::{Id, Ref, RefKind, Workspace, pages::Shelf, time};
use eframe::egui::accesskit::Role;
use eframe::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

mod layouts;

pub type App = Harness<'static, crate::app::App>;

/// Title, days until it is due, priority, project and tags.
type Line<'a> = (&'a str, Option<i64>, Priority, Option<&'a Id>, &'a [&'a str]);

/// Some projects and tasks like a person would have.
pub fn sample(ws: &mut Workspace) {
    let today = time::today();
    let garden = ws.put("Add", Project::new("Garden plan", Tint::Green));
    ws.change::<Project>("Edit", &garden, |p| {
        p.description = "Beds, paths and what to plant where next spring.".into()
    });
    let flat = ws.put("Add", Project::new("New flat", Tint::Blue));
    let reading = ws.put("Add", Project::new("Winter reading", Tint::Purple));
    let list: [Line; 12] = [
        ("Order seed potatoes", Some(-2), Priority::High, Some(&garden), &["shop"]),
        ("Send the signed lease back", Some(-1), Priority::Medium, Some(&flat), &["mail"]),
        ("Draw the beds to scale", Some(0), Priority::Medium, Some(&garden), &[]),
        ("Ask Mira about the greenhouse", Some(0), Priority::None, Some(&garden), &["calls"]),
        (
            "Measure the kitchen wall for the shelves and note where the pipes run",
            Some(0),
            Priority::Low,
            Some(&flat),
            &["home", "shop"],
        ),
        ("Return the library books", Some(1), Priority::None, Some(&reading), &["errands"]),
        ("Compare drip hoses", Some(3), Priority::Low, Some(&garden), &["shop"]),
        ("Book the moving van", Some(6), Priority::High, Some(&flat), &["calls"]),
        ("Renew the bike insurance", Some(24), Priority::None, None, &["mail"]),
        ("Find a frame for the photo of the lake", None, Priority::None, None, &["home"]),
        ("Look up how to sharpen the pruning shears", None, Priority::None, None, &[]),
        ("Try the bread recipe from Jonas", None, Priority::Low, None, &["home"]),
    ];
    for (title, days, priority, project, tags) in list {
        let mut task = Task::new(title);
        task.due = days.map(|d| time::add_days(today, d));
        task.priority = priority;
        task.project = project.cloned();
        task.tags = tags.iter().map(ToString::to_string).collect();
        if title.starts_with("Draw") {
            task.subtasks =
                ["Measure the long side", "Mark the tree", "Copy it to the canvas"].map(Subtask::new).into();
            task.subtasks[0].done = true;
            task.description = "Use the plan from the city archive.\nhttps://example.org/plans/1954".into();
        }
        ws.put("Add", task);
    }
    for (title, days) in [("Clear out the shed", 0), ("Buy a spade", -1), ("Read the first chapter", -9)] {
        let mut task = Task::new(title);
        task.done = time::now().checked_add(jiff::Span::new().hours(days * 24)).ok();
        task.project = Some(garden.clone());
        ws.put("Add", task);
    }
    let page = ws.pages.create(Shelf::Notes, "", "Bed layout", "Three beds along the wall.\n");
    ws.pages.edit(&page, |p| p.project = Some(garden.clone()));
    let page = ws.pages.create(Shelf::Documents, "", "Planting guide", "What goes where, and when.\n");
    ws.pages.edit(&page, |p| p.project = Some(garden.clone()));
}

/// A studio with a garden: three projects, a day with events and pages.
pub fn studio(ws: &mut Workspace) {
    let today = time::today();
    let garden = ws.put("Add", Project::new("Garden plan", Tint::Green));
    ws.change::<Project>("Edit", &garden, |p| {
        p.description = "A vegetable garden behind the house, ready to plant in spring.".into()
    });
    let cards = ws.put("Add", Project::new("Spring cards", Tint::Orange));
    let studio = ws.put("Add", Project::new("Studio move", Tint::Purple));
    let list: [Line; 15] = [
        ("Ask about the greenhouse key", Some(-1), Priority::None, Some(&garden), &[]),
        ("Choose the envelope colour", Some(0), Priority::High, Some(&cards), &[]),
        ("Draw the beds to scale", Some(0), Priority::Medium, Some(&garden), &["beds"]),
        ("Send the proof to the printer", Some(0), Priority::None, Some(&cards), &[]),
        ("Water the seedlings", Some(0), Priority::None, Some(&garden), &[]),
        ("Order seed potatoes", Some(1), Priority::High, Some(&garden), &[]),
        ("Print the address labels", Some(1), Priority::None, Some(&cards), &[]),
        ("Move the path", Some(2), Priority::None, Some(&garden), &[]),
        ("Send the open studios list", Some(4), Priority::Medium, Some(&cards), &[]),
        ("Measure the doors of the new room", Some(5), Priority::None, Some(&studio), &[]),
        ("Fix the rain barrel", Some(7), Priority::None, Some(&garden), &[]),
        ("Return the pallet", Some(9), Priority::None, Some(&garden), &[]),
        ("Compare drip hoses", None, Priority::None, Some(&garden), &[]),
        ("Paint the plant labels", None, Priority::None, Some(&garden), &[]),
        ("Look for a second bench", None, Priority::None, None, &[]),
    ];
    let mut drawn = None;
    for (title, days, priority, project, tags) in list {
        let mut task = Task::new(title);
        task.due = days.map(|d| time::add_days(today, d));
        task.priority = priority;
        task.project = project.cloned();
        task.tags = tags.iter().map(ToString::to_string).collect();
        if title.starts_with("Draw") {
            task.subtasks = ["Measure the south wall", "Mark the drain and the tap", "Copy it onto the canvas"]
                .map(Subtask::new)
                .into();
            task.subtasks[0].done = true;
            task.description = "One square is 25 cm. Leave 60 cm for the path so the barrow fits.".into();
            drawn = Some(task.id.clone());
        }
        ws.put("Add", task);
    }
    for (title, project) in [("Order compost", &garden), ("Pay the paper invoice", &cards)] {
        ws.put("Add", Task { done: Some(time::now()), project: Some(project.clone()), ..Task::new(title) });
    }
    for title in ["Pick the spot", "Borrow a level", "Clear the ivy", "Buy string"] {
        let done = time::now().checked_add(jiff::Span::new().hours(-60)).ok();
        ws.put("Add", Task { done, project: Some(garden.clone()), ..Task::new(title) });
    }
    let zone = time::zone_name(&time::local_zone());
    let events = [
        (0, "Open the studio", (8, 30), (9, 30), Tint::Yellow, None, ""),
        (0, "Proof check", (11, 0), (12, 15), Tint::Orange, None, ""),
        (0, "Plant the raised beds", (13, 30), (15, 15), Tint::Green, Some(&garden), "Garden"),
        (0, "Call the nursery", (23, 30), (23, 45), Tint::Blue, Some(&garden), ""),
        (1, "Planting workshop", (10, 0), (12, 0), Tint::Green, Some(&garden), "Community garden"),
        (1, "Pack the first orders", (14, 0), (15, 30), Tint::Orange, None, ""),
        (1, "Drinks at the studio", (17, 0), (18, 30), Tint::Pink, None, ""),
    ];
    for (days, title, from, to, color, project, place) in events {
        let clock = |(hour, minute): (i8, i8)| time::add_days(today, days).at(hour, minute, 0, 0);
        let mut event = Event::new(title, When::Time { start: clock(from), end: clock(to), zone: zone.clone() });
        (event.color, event.project, event.location) = (color, project.cloned(), place.into());
        ws.put("Add", event);
    }
    let beds = "Three beds along the south wall. The long one gets sun from ten until four.\n\n- Beans and sweetcorn\n- Lettuce, sown in turns\n";
    let seeds = "- [x] Beans, saved from last year\n- [ ] Seed potatoes, 3 kg\n- [ ] Two kinds of tomatoes\n- [x] Parsley and dill\n";
    let mut first = None;
    for (title, text) in [("Tool shed", "What hangs where."), ("Seed list", seeds), ("Bed layout", beds)] {
        let page = ws.pages.create(Shelf::Notes, "", title, text);
        ws.pages.edit(&page, |p| p.project = Some(garden.clone()));
        first = Some(page);
    }
    let map = Info { project: Some(garden.clone()), ..Info::new("Garden map") };
    let board = ws.boards.create(map);
    let mut draft = ws.boards.open(&board, &mut Vec::new()).unwrap().edit(core_model::Actor::Human, "Add");
    mind::from_outline(
        &mut draft,
        "Garden\n  Beds\n    Beans\n    Lettuce\n  Paths\n    Gravel\n  Water\n    Barrel",
        0.0,
        0.0,
    );
    draft.commit().unwrap();
    if let (Some(task), Some(page)) = (drawn, first) {
        ws.change::<Task>("Link", &task, |t| t.links.push(Ref::new(RefKind::Note, page)));
    }
}

/// The studio at a place in the app, for pictures.
pub fn scene(name: &str, size: [f32; 2], theme: ThemeChoice, route: impl Fn(&Workspace) -> Route) -> App {
    let config = Config { theme, ..Config::default() };
    let mut app = app_with(name, size, config, studio);
    let route = route(&app.state().shell.ws);
    app.state_mut().shell.run(Cmd::Go(route));
    app.run_steps(3);
    app
}

/// Both themes, with a word for the names of the pictures.
pub const LOOKS: [(ThemeChoice, &str); 2] = [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")];

pub fn task(app: &App, title: &str) -> Task {
    let all = app.state().shell.ws.tasks.items();
    all.iter().find(|t| t.title == title).unwrap_or_else(|| panic!("no task {title}")).clone()
}

pub fn at(name: &str, size: [f32; 2], theme: ThemeChoice, route: impl Fn(&Workspace) -> Route) -> App {
    let config = Config { theme, ..Config::default() };
    let mut app = app_with(name, size, config, sample);
    let route = route(&app.state().shell.ws);
    app.state_mut().shell.run(Cmd::Go(route));
    app.run_steps(3);
    app
}

fn tasks(name: &str, view: TaskView) -> App {
    at(name, [1180.0, 760.0], ThemeChoice::Dark, |_| Route::Tasks(view.clone()))
}

pub fn row<'a>(app: &'a App, title: &'a str) -> egui_kittest::Node<'a> {
    app.get_by_role_and_label(Role::ListItem, title)
}

pub fn has_row(app: &App, title: &str) -> bool {
    app.query_by_role_and_label(Role::ListItem, title).is_some()
}

pub fn press(app: &mut App, key: Key) {
    app.key_press(key);
    app.run_steps(3);
}

pub fn press_with(app: &mut App, modifiers: Modifiers, key: Key) {
    app.key_press_modifiers(modifiers, key);
    app.run_steps(3);
}

/// Clicks the line of the open menu or else the control with this name.
pub fn click(app: &mut App, label: &str) {
    let role = |n: &egui_kittest::Node<'_>| n.accesskit_node().role();
    let named = || app.query_all_by_label(label).filter(|n| role(n) != Role::Label);
    let found = named().rfind(|n| role(n) == Role::MenuItem).or_else(|| named().next_back());
    found.unwrap_or_else(|| panic!("nothing is called {label}")).click();
    app.run_steps(3);
}

/// Types into the field that has the keyboard.
pub fn write(app: &mut App, text: &str) {
    app.event(eframe::egui::Event::Text(text.into()));
    app.run_steps(2);
}

pub fn click_row(app: &mut App, title: &str, modifiers: Modifiers) {
    row(app, title).click_modifiers(modifiers);
    app.run_steps(3);
}

/// Runs a command as the palette or a shortcut does.
pub fn run(app: &mut App, cmd: Cmd) {
    app.state_mut().shell.run(cmd);
    app.run_steps(4);
}

/// The texts that are drawn and where they start.
pub fn drawn(app: &App) -> Vec<(String, egui::Pos2)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(text) => out.push((text.galley.text().into(), text.pos)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    app.output().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// The titles of all tasks with this priority, in the order of the workspace.
fn with(app: &App, priority: Priority) -> Vec<String> {
    app.state().shell.ws.tasks.items().iter().filter(|t| t.priority == priority).map(|t| t.title.clone()).collect()
}

#[test]
fn a_typed_line_becomes_a_task_that_fits_the_view() {
    let mut app = tasks("tasks-add", TaskView::Today);
    press(&mut app, Key::N);
    write(&mut app, "Call the roofer !high #calls @garden");
    app.get_by_label_contains("Garden plan  ·  High priority  ·  #calls");
    press(&mut app, Key::Enter);
    write(&mut app, "Fill in the form");
    press(&mut app, Key::Enter);
    let first = task(&app, "Call the roofer");
    let shell = &app.state().shell;
    assert_eq!(
        (first.start, first.priority, first.tags.as_slice()),
        (Some(shell.today), Priority::High, &["calls".into()][..])
    );
    assert_eq!(shell.ws.project(first.project.as_ref()).map(|p| p.name.as_str()), Some("Garden plan"));
    assert_eq!(task(&app, "Fill in the form").start, Some(time::today()));
    assert!(has_row(&app, "Call the roofer") && has_row(&app, "Fill in the form"));

    app.state_mut().shell.run(Cmd::Go(Route::Tasks(TaskView::Tag("home".into()))));
    app.run_steps(3);
    press(&mut app, Key::N);
    write(&mut app, "Oil the hinges");
    press(&mut app, Key::Enter);
    let new = task(&app, "Oil the hinges");
    assert_eq!((new.due, new.tags), (None, vec!["home".to_string()]));
}

#[test]
fn a_task_that_is_not_in_the_view_says_where_it_went() {
    let mut app = tasks("tasks-elsewhere", TaskView::Today);
    press(&mut app, Key::N);
    write(&mut app, "Water the ferns tomorrow");
    press(&mut app, Key::Enter);
    assert!(!has_row(&app, "Water the ferns"));
    app.get_by_label_contains("Task added to");
    click(&mut app, "Open");
    assert_eq!(app.state().shell.peek.as_ref().map(|r| r.id.clone()), Some(task(&app, "Water the ferns").id));
}

#[test]
fn a_completed_task_stays_for_a_moment_and_then_leaves() {
    let mut app = tasks("tasks-stay", TaskView::Today);
    let below = row(&app, "Ask Mira about the greenhouse").rect();
    click(&mut app, "Done: Draw the beds to scale");
    assert!(task(&app, "Draw the beds to scale").is_done());
    assert_eq!(row(&app, "Ask Mira about the greenhouse").rect(), below);
    app.run_steps(9);
    assert!(!has_row(&app, "Draw the beds to scale"));
    assert!(row(&app, "Ask Mira about the greenhouse").rect().min.y < below.min.y);
}

#[test]
fn a_completed_task_leaves_when_the_pointer_does() {
    let mut app = tasks("tasks-leave", TaskView::Today);
    click(&mut app, "Done: Draw the beds to scale");
    assert!(has_row(&app, "Draw the beds to scale"));
    app.hover_at(eframe::egui::pos2(60.0, 500.0));
    app.run_steps(2);
    assert!(!has_row(&app, "Draw the beds to scale"));
}

#[test]
fn several_tasks_change_together_and_one_undo_takes_it_back() {
    let mut app = tasks("tasks-bulk", TaskView::All);
    let before = app.state().shell.ws.tasks.items().to_vec();
    click_row(&mut app, "Order seed potatoes", Modifiers::COMMAND);
    click_row(&mut app, "Return the library books", Modifiers::SHIFT);
    app.get_by_label("6 tasks");
    app.get_all_by_label("More").last().unwrap().click();
    app.run_steps(3);
    click(&mut app, "High");
    let high = |app: &App| app.state().shell.ws.tasks.items().iter().filter(|t| t.priority == Priority::High).count();
    assert_eq!(high(&app), 7);
    click(&mut app, "Plan");
    click(&mut app, "Tomorrow");
    let tomorrow = time::add_days(time::today(), 1);
    assert_eq!(app.state().shell.ws.tasks.items().iter().filter(|t| t.start == Some(tomorrow)).count(), 6);
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(high(&app), 7);
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    let now = app.state().shell.ws.tasks.items();
    assert!(
        before.iter().all(|old| now.iter().any(|t| (t.start, t.priority, &t.id) == (old.start, old.priority, &old.id)))
    );
}

#[test]
fn picked_tasks_can_be_completed_and_deleted_from_the_bar() {
    let mut app = tasks("tasks-bar", TaskView::Today);
    press_with(&mut app, Modifiers::COMMAND, Key::A);
    app.get_by_label("5 tasks");
    shot(&mut app, "tasks-picked");
    click(&mut app, "Done");
    assert_eq!(app.state().shell.ws.tasks.items().iter().filter(|t| t.is_done()).count(), 8);
    assert!(app.query_by_label("5 tasks").is_none());
    app.get_by_label("5 tasks completed");
    click(&mut app, "Undo");
    assert_eq!(app.state().shell.ws.tasks.items().iter().filter(|t| t.is_done()).count(), 3);
    press_with(&mut app, Modifiers::COMMAND, Key::A);
    app.get_all_by_label("More").last().unwrap().click();
    app.run_steps(3);
    click(&mut app, "Move to the trash");
    app.get_by_label("Moved 5 items to the trash");
    assert_eq!(app.state().shell.ws.tasks.items().len(), 10);
    assert_eq!(app.state().shell.ws.trash.entries().len(), 5);
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(app.state().shell.ws.tasks.items().len(), 15);
}

#[test]
fn the_list_is_worked_with_the_keyboard() {
    let mut app = tasks("tasks-keys", TaskView::Today);
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::Num1);
    assert_eq!(task(&app, "Send the signed lease back").priority, Priority::High);
    press(&mut app, Key::T);
    assert_eq!(task(&app, "Send the signed lease back").start, Some(time::today()));
    assert!(app.state().shell.peek.is_none());
    press(&mut app, Key::Enter);
    assert_eq!(
        app.state().shell.peek.as_ref().map(|r| r.id.clone()),
        Some(task(&app, "Send the signed lease back").id)
    );
    press(&mut app, Key::ArrowDown);
    let open = app.state().shell.peek.as_ref().map(|r| r.id.clone());
    assert_ne!(open, Some(task(&app, "Send the signed lease back").id));
    press(&mut app, Key::Escape);
    assert!(app.state().shell.peek.is_none());
    press(&mut app, Key::Home);
    press(&mut app, Key::Space);
    assert!(task(&app, "Order seed potatoes").is_done());
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    assert!(!task(&app, "Order seed potatoes").is_done());
    press(&mut app, Key::Home);
    press_with(&mut app, Modifiers::SHIFT, Key::ArrowDown);
    app.get_by_label("2 tasks");
    press(&mut app, Key::Delete);
    assert_eq!(app.state().shell.ws.tasks.items().len(), 13);
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::Num3);
    assert_eq!(app.state().shell.ws.tasks.items().iter().filter(|t| t.priority == Priority::Low).count(), 3);
}

#[test]
fn letters_in_a_field_are_text_and_no_commands() {
    let mut app = tasks("tasks-letters", TaskView::Today);
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::N);
    write(&mut app, "1");
    press(&mut app, Key::Num1);
    press(&mut app, Key::Space);
    press(&mut app, Key::Delete);
    assert_eq!(app.state().shell.ws.tasks.items().len(), 15);
    assert!(!task(&app, "Order seed potatoes").is_done());
}

#[test]
fn keys_that_go_to_a_menu_do_not_reach_the_list() {
    let mut app = tasks("tasks-menu-keys", TaskView::All);
    press_with(&mut app, Modifiers::COMMAND, Key::A);
    click(&mut app, "Plan");
    app.get_by_label("Type a date").click();
    app.run_steps(2);
    for key in [Key::Num1, Key::T, Key::Delete, Key::Space] {
        press(&mut app, key);
    }
    let all = app.state().shell.ws.tasks.items();
    assert_eq!((all.len(), all.iter().filter(|t| t.is_done()).count()), (15, 3));
    assert_eq!(with(&app, Priority::High).len(), 2);
    write(&mut app, "tomorrow");
    press(&mut app, Key::Enter);
    let tomorrow = Some(time::add_days(time::today(), 1));
    assert_eq!(app.state().shell.ws.tasks.items().iter().filter(|t| t.start == tomorrow).count(), 12);
}

#[test]
fn escape_closes_what_is_open_one_after_the_other() {
    let mut app = tasks("tasks-escape", TaskView::All);
    click_row(&mut app, "Order seed potatoes", Modifiers::NONE);
    click(&mut app, "Priority, High");
    app.get_by_role_and_label(Role::MenuItem, "Medium");
    press(&mut app, Key::Escape);
    assert!(app.query_by_role_and_label(Role::MenuItem, "Medium").is_none());
    assert!(app.state().shell.peek.is_some());
    press(&mut app, Key::Escape);
    assert!(app.state().shell.peek.is_none());

    click_row(&mut app, "Return the library books", Modifiers::SHIFT);
    app.get_by_label("6 tasks");
    click(&mut app, "Group");
    press(&mut app, Key::Escape);
    run(&mut app, Cmd::Palette);
    press(&mut app, Key::Escape);
    app.get_by_label("6 tasks");
    press(&mut app, Key::Escape);
    assert!(app.query_by_label("6 tasks").is_none());

    run(&mut app, Cmd::NewTask);
    write(&mut app, "Sharpen the shears");
    press(&mut app, Key::Enter);
    press(&mut app, Key::Escape);
    assert!(app.state().shell.peek.is_none());
}

#[test]
fn undo_after_adding_takes_the_task_back_and_not_the_typed_line() {
    let mut app = tasks("tasks-add-undo", TaskView::Today);
    press(&mut app, Key::N);
    write(&mut app, "Buy milk");
    app.run_steps(8);
    press(&mut app, Key::Enter);
    task(&app, "Buy milk");
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(app.state().shell.ws.tasks.items().len(), 15);
    assert_eq!(app.get_by_label("Add a task").value().unwrap_or_default(), "");
}

#[test]
fn escape_leaves_the_typed_line_in_the_field() {
    let mut app = tasks("tasks-add-escape", TaskView::Today);
    press(&mut app, Key::N);
    write(&mut app, "Half a tho");
    press(&mut app, Key::Escape);
    assert_eq!(app.get_by_label("Add a task").value().as_deref(), Some("Half a tho"));
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::Space);
    assert!(task(&app, "Order seed potatoes").is_done());
}

#[test]
fn a_new_task_is_in_the_view_it_was_made_in() {
    for view in [TaskView::Today, TaskView::Inbox, TaskView::Upcoming, TaskView::All, TaskView::Tag("shop".into())] {
        let mut app = tasks("tasks-new-in-view", view.clone());
        press(&mut app, Key::N);
        write(&mut app, "Typed in the field");
        press(&mut app, Key::Enter);
        run(&mut app, Cmd::NewTask);
        write(&mut app, "Typed in the panel");
        press(&mut app, Key::Enter);
        assert!(has_row(&app, "Typed in the field") && has_row(&app, "Typed in the panel"), "{view:?}");
    }
}

#[test]
fn the_row_with_the_keyboard_has_one_color_and_ends_before_the_scroll_bar() {
    for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
        let config = Config { theme, ..Config::default() };
        let mut app = app_with("tasks-row-look", [1180.0, 520.0], config, sample);
        app.state_mut().shell.run(Cmd::Go(Route::Tasks(TaskView::All)));
        app.run_steps(4);
        press(&mut app, Key::ArrowDown);
        press(&mut app, Key::ArrowDown);
        let rect = row(&app, "Send the signed lease back").rect();
        let tool = app.get_by_label("Plan").rect();
        assert!(rect.contains(tool.center()));
        let picture = app.render().unwrap();
        let color = |x: f32| *picture.get_pixel((x * 1.5) as u32, ((rect.min.y + 5.0) * 1.5) as u32);
        assert_eq!(color(tool.min.x), color(rect.min.x + 6.0), "{theme:?}");
        assert_eq!(color(rect.max.x - 5.0), color(rect.min.x + 6.0), "{theme:?}");

        app.hover_at(rect.right_center() + egui::vec2(-4.0, 3.0 * rect.height()));
        app.run_steps(4);
        let hovered = app.render().unwrap();
        let ring = |picture: &image::RgbaImage| {
            *picture.get_pixel(((rect.max.x - 7.0) * 1.5) as u32, ((rect.min.y + 0.7) * 1.5) as u32)
        };
        assert_eq!(ring(&hovered), ring(&picture), "the scroll bar does not cover the row");
    }
}

#[test]
fn the_keyboard_goes_on_from_where_a_task_was() {
    let mut app = tasks("tasks-go-on", TaskView::Today);
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::Space);
    app.run_steps(12);
    assert!(!has_row(&app, "Send the signed lease back"));
    press(&mut app, Key::Num1);
    assert_eq!(task(&app, "Draw the beds to scale").priority, Priority::High);

    let mut app = tasks("tasks-go-on-box", TaskView::Today);
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::Tab);
    press(&mut app, Key::Space);
    assert!(task(&app, "Order seed potatoes").is_done());
    app.run_steps(12);
    assert!(!has_row(&app, "Order seed potatoes"));
    assert!(app.ctx.memory(|m| m.focused()).is_some());

    let mut app = tasks("tasks-go-on-deleted", TaskView::All);
    click_row(&mut app, "Compare drip hoses", Modifiers::COMMAND);
    press(&mut app, Key::Delete);
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::Num1);
    assert!(with(&app, Priority::High).iter().any(|t| t == "Renew the bike insurance"));
}

#[test]
fn another_filter_or_order_does_not_move_the_selection() {
    let mut app = tasks("tasks-other-filter", TaskView::All);
    click_row(&mut app, "Compare drip hoses", Modifiers::NONE);
    press(&mut app, Key::Escape);
    run(&mut app, Cmd::Go(Route::Tasks(TaskView::Tag("calls".into()))));
    press(&mut app, Key::Delete);
    press(&mut app, Key::Space);
    run(&mut app, Cmd::Back);
    press(&mut app, Key::Delete);
    let all = app.state().shell.ws.tasks.items();
    assert_eq!((all.len(), all.iter().filter(|t| t.is_done()).count()), (15, 3));

    let mut app = tasks("tasks-other-order", TaskView::All);
    click_row(&mut app, "Order seed potatoes", Modifiers::COMMAND);
    click_row(&mut app, "Send the signed lease back", Modifiers::COMMAND);
    click(&mut app, "Group");
    click(&mut app, "Priority");
    app.get_by_label("2 tasks");
    press(&mut app, Key::Num0);
    assert_eq!(task(&app, "Order seed potatoes").priority, Priority::None);
    assert_eq!(task(&app, "Send the signed lease back").priority, Priority::None);
    assert_eq!(with(&app, Priority::High), ["Book the moving van"]);
}

#[test]
fn changes_of_many_tasks_are_undone_and_done_again_one_by_one() {
    let mut app = tasks("tasks-bulk-redo", TaskView::All);
    let look = |app: &App| -> Vec<_> {
        let all = app.state().shell.ws.tasks.items().iter();
        let mut all: Vec<_> = all.map(|t| (t.id.clone(), t.start, t.priority, t.is_done())).collect();
        all.sort();
        all
    };
    let mut states = vec![look(&app)];
    press_with(&mut app, Modifiers::COMMAND, Key::A);
    for key in [Key::T, Key::Num1, Key::Space] {
        press(&mut app, key);
        states.push(look(&app));
    }
    assert!(app.state().shell.ws.tasks.items().iter().all(Task::is_done));
    for state in states.iter().rev().skip(1) {
        press_with(&mut app, Modifiers::COMMAND, Key::Z);
        assert_eq!(look(&app), *state);
    }
    for state in &states[1..] {
        press_with(&mut app, Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
        assert_eq!(look(&app), *state);
    }
}

#[test]
fn the_filter_of_a_deleted_project_goes_with_it() {
    let mut app = tasks("tasks-dead-filter", TaskView::Today);
    let garden = app.state().shell.ws.projects.items()[0].id.clone();
    run(&mut app, Cmd::Go(Route::Tasks(TaskView::Project(garden.clone()))));
    run(&mut app, Cmd::Delete(vec![Ref::new(RefKind::Project, garden)]));
    assert_eq!(app.state().shell.route, Route::Tasks(TaskView::All));
    app.get_by_label("Moved \"Garden plan\" to the trash");
    press(&mut app, Key::N);
    write(&mut app, "Buy seeds");
    press(&mut app, Key::Enter);
    assert_eq!(task(&app, "Buy seeds").project, None);
}

#[test]
fn tags_are_the_same_in_capitals_in_every_language() {
    let mut app = tasks("tasks-tag-case", TaskView::All);
    for (title, tag) in [("Heat the oven", "Küche"), ("Oil the board", "kÜche")] {
        app.state_mut().shell.ws.put("Add", Task { tags: vec![tag.into()], ..Task::new(title) });
    }
    run(&mut app, Cmd::Go(Route::Tasks(TaskView::Tag("KÜCHE".into()))));
    assert!(has_row(&app, "Heat the oven") && has_row(&app, "Oil the board"));
    click(&mut app, "Filter");
    click(&mut app, "Tag");
    let found = app.query_all_by_role(Role::MenuItem).filter_map(|n| n.accesskit_node().label());
    let found: Vec<_> = found.filter(|text| text.to_lowercase() == "#küche").collect();
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn projects_of_the_same_name_have_a_group_each() {
    let mut app = tasks("tasks-same-name", TaskView::All);
    for title in ["Write the offer", "Read the contract"] {
        let ws = &mut app.state_mut().shell.ws;
        let work = ws.put("Add", Project::new("Work", Tint::Red));
        ws.put("Add", Task { project: Some(work), ..Task::new(title) });
    }
    click(&mut app, "Group");
    click(&mut app, "Project");
    assert_eq!(app.query_all_by_label("Work, 1").count(), 2);
}

#[test]
fn a_project_without_a_name_is_called_untitled() {
    let mut app = tasks("tasks-untitled", TaskView::Inbox);
    let blank = app.state_mut().shell.ws.put("Add", Project::new("", Tint::Red));
    click_row(&mut app, "Try the bread recipe from Jonas", Modifiers::COMMAND);
    click(&mut app, "Project");
    click(&mut app, "Untitled");
    app.get_by_label("Task moved to Untitled");
    assert_eq!(task(&app, "Try the bread recipe from Jonas").project, Some(blank));
}

#[test]
fn the_lines_of_a_menu_start_at_one_edge() {
    let mut app = tasks("tasks-menu-edge", TaskView::Today);
    row(&app, "Order seed potatoes").click_secondary();
    app.run_steps(3);
    let texts = drawn(&app);
    let left = |label: &str| texts.iter().rfind(|(text, _)| text == label).map(|(_, at)| at.x);
    assert!(left("Duplicate").is_some());
    assert_eq!(left("Duplicate"), left("Priority"));
}

#[test]
fn all_completed_tasks_are_deleted_after_a_question() {
    let mut app = tasks("tasks-clear", TaskView::Completed);
    click(&mut app, "Delete all");
    app.get_by_label_contains("3 tasks move to the trash");
    shot(&mut app, "tasks-clear");
    click(&mut app, "Cancel");
    assert_eq!(app.state().shell.ws.tasks.items().len(), 15);
    click(&mut app, "Delete all");
    run(&mut app, Cmd::Go(Route::Home(None)));
    run(&mut app, Cmd::Back);
    assert!(app.query_by_label_contains("3 tasks move to the trash").is_none());
    click(&mut app, "Delete all");
    app.get_by_role_and_label(Role::Button, "Delete").click();
    app.run_steps(3);
    assert_eq!(app.state().shell.ws.tasks.items().len(), 12);
    app.get_by_label("Nothing is completed yet");
    click(&mut app, "Undo");
    assert_eq!(app.state().shell.ws.tasks.items().len(), 15);
}

#[test]
fn projects_and_tags_filter_the_page_and_each_place_keeps_its_own() {
    let mut app = tasks("tasks-filter", TaskView::All);
    click(&mut app, "Filter");
    shot(&mut app, "tasks-filter");
    click(&mut app, "Tag");
    click(&mut app, "#shop");
    assert_eq!(app.state().shell.route, Route::Tasks(TaskView::All), "a filter leads nowhere");
    assert!(has_row(&app, "Compare drip hoses") && !has_row(&app, "Draw the beds to scale"));
    run(&mut app, Cmd::Go(Route::Tasks(TaskView::Today)));
    assert!(has_row(&app, "Draw the beds to scale"), "each place has its own filter");
    run(&mut app, Cmd::Back);
    assert!(!has_row(&app, "Draw the beds to scale"));
    click(&mut app, "Remove the filter #shop");
    assert!(has_row(&app, "Draw the beds to scale"));
}

#[test]
fn the_order_is_remembered() {
    let mut app = tasks("tasks-order", TaskView::All);
    click(&mut app, "Group");
    click(&mut app, "Project");
    app.get_by_role_and_label(Role::Label, "New flat, 3");
    shot(&mut app, "tasks-by-project");
    let dir = app.state().shell.ws.root().parent().unwrap().to_path_buf();
    app.state_mut().shell.ws.save_and_wait().unwrap();
    drop(app);
    let mut app = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
    app.state_mut().shell.run(Cmd::Go(Route::Tasks(TaskView::All)));
    app.run_steps(3);
    app.get_by_role_and_label(Role::Label, "New flat, 3");
}

#[test]
fn a_task_of_a_deleted_project_stays_and_shows_none() {
    let mut app = tasks("tasks-orphan", TaskView::All);
    let garden = app.state().shell.ws.projects.items()[0].id.clone();
    app.state_mut().shell.run(Cmd::Delete(vec![Ref::new(RefKind::Project, garden)]));
    app.run_steps(3);
    click(&mut app, "Group");
    click(&mut app, "Project");
    assert!(has_row(&app, "Draw the beds to scale"));
    app.get_by_role_and_label(Role::Label, "No project, 8");
}

#[test]
fn a_renamed_project_is_found_by_its_new_name() {
    let mut app = tasks("tasks-renamed", TaskView::Inbox);
    let garden = app.state().shell.ws.projects.items()[0].id.clone();
    app.state_mut().shell.ws.change::<Project>("Rename project", &garden, |p| p.name = "Orchard".into());
    press(&mut app, Key::N);
    write(&mut app, "Prune the pear tree @orchard");
    press(&mut app, Key::Enter);
    assert_eq!(task(&app, "Prune the pear tree").project, Some(garden));
    press(&mut app, Key::N);
    write(&mut app, "Ask @garden about it");
    press(&mut app, Key::Enter);
    assert_eq!(task(&app, "Ask about it @garden").project, None);
}

#[test]
fn thousands_of_tasks_are_drawn_a_screen_at_a_time() {
    let mut app = app_with("tasks-many", [1180.0, 760.0], Config::default(), |ws| {
        let today = time::today();
        let project = ws.put("Add", Project::new("Archive", Tint::Blue));
        let all = (0..5000).map(|i| {
            let mut task = Task::new(format!("Look at box {i:04}"));
            task.due = (i % 3 > 0).then(|| time::add_days(today, i % 90 - 10));
            task.project = (i % 4 == 0).then(|| project.clone());
            core_model::workspace::Stored::wrap(task)
        });
        ws.put_all("Add", all.collect());
    });
    app.state_mut().shell.run(Cmd::Go(Route::Tasks(TaskView::All)));
    app.run_steps(4);
    let rows = |app: &App| app.query_all_by_label_contains("Look at box").count();
    assert!((10..120).contains(&rows(&app)), "{} rows", rows(&app));
    let start = std::time::Instant::now();
    app.run_steps(20);
    let idle = start.elapsed() / 20;
    let start = std::time::Instant::now();
    press(&mut app, Key::End);
    let jump = start.elapsed();
    assert!((5..120).contains(&rows(&app)));
    let start = std::time::Instant::now();
    press_with(&mut app, Modifiers::COMMAND, Key::A);
    app.get_by_label("5000 tasks");
    let pick = start.elapsed();
    let start = std::time::Instant::now();
    press(&mut app, Key::Num1);
    let change = start.elapsed();
    assert!(app.state().shell.ws.tasks.items().iter().all(|t| t.priority == Priority::High));
    let mut small = tasks("tasks-few", TaskView::All);
    let start = std::time::Instant::now();
    small.run_steps(20);
    println!("a step with 15 tasks {:?}", start.elapsed() / 20);
    println!("a step {idle:?}, to the end {jump:?}, select all {pick:?}, change all {change:?}");
    assert!(idle.as_millis() < 250, "{idle:?}");
}

#[test]
fn a_list_at_rest_asks_for_no_more_frames() {
    let mut app = tasks("tasks-idle", TaskView::Today);
    let rests =
        |app: &App| app.output().viewport_output.values().all(|v| v.repaint_delay > std::time::Duration::from_secs(5));
    // The bar says for a moment that all is saved.
    for _ in 0..40 {
        app.run_steps(1);
        if rests(&app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("a frame is asked for all the time");
}

#[test]
fn an_empty_view_offers_to_add_a_task() {
    let mut app = app_with("tasks-empty", [1180.0, 760.0], Config::default(), |_| {});
    app.state_mut().shell.run(Cmd::Go(Route::Tasks(TaskView::Today)));
    app.run_steps(3);
    shot(&mut app, "tasks-empty");
    app.get_by_role_and_label(Role::Button, "Add a task").click();
    app.run_steps(3);
    write(&mut app, "Start");
    press(&mut app, Key::Enter);
    assert!(has_row(&app, "Start"));
}

#[test]
fn screenshots_of_every_view() {
    let views = [
        ("today", TaskView::Today),
        ("inbox", TaskView::Inbox),
        ("upcoming", TaskView::Upcoming),
        ("all", TaskView::All),
        ("completed", TaskView::Completed),
    ];
    for (name, view) in views {
        shot(&mut tasks(&format!("shot-{name}"), view), &format!("tasks-{name}"));
    }
    let mut app = tasks("shot-inspector", TaskView::Today);
    app.get_by_role_and_label(Role::ListItem, "Draw the beds to scale").click();
    app.run_steps(3);
    shot(&mut app, "tasks-inspector");
    let mut app = at("shot-light", [1180.0, 760.0], ThemeChoice::Light, |_| Route::Tasks(TaskView::Today));
    app.get_by_role_and_label(Role::ListItem, "Draw the beds to scale").click();
    app.run_steps(3);
    shot(&mut app, "tasks-inspector-light");
    app.get_by_role_and_label(Role::ListItem, "Order seed potatoes").click_modifiers(Modifiers::COMMAND);
    app.run_steps(3);
    shot(&mut app, "tasks-picked-light");
    let mut app = at("shot-narrow", [480.0, 760.0], ThemeChoice::Dark, |_| Route::Tasks(TaskView::Today));
    shot(&mut app, "tasks-narrow");
    let mut app = at("shot-project", [1180.0, 760.0], ThemeChoice::Dark, |ws| {
        Route::Project(ws.projects.items()[0].id.clone(), ProjectTab::Overview)
    });
    shot(&mut app, "project-dark");
    let mut app = at("shot-projects", [1180.0, 760.0], ThemeChoice::Dark, |_| Route::Projects);
    shot(&mut app, "projects-dark");
}

#[test]
fn pictures_of_the_tasks_in_both_themes() {
    for (theme, look) in LOOKS {
        let wide = |view: TaskView| scene("look-tasks", [1440.0, 900.0], theme, move |_| Route::Tasks(view.clone()));
        let mut app = wide(TaskView::Today);
        shot(&mut app, &format!("wp3-tasks-rest-{look}"));
        click(&mut app, "Done today, 2");
        press(&mut app, Key::N);
        write(&mut app, "Order seed potatoes tomorrow !high @garden");
        shot(&mut app, &format!("wp3-tasks-{look}"));
        shot(&mut wide(TaskView::Upcoming), &format!("wp3-tasks-upcoming-{look}"));
        for (size, name) in [
            ([1180.0, 760.0], "1180"),
            ([900.0, 700.0], "900"),
            ([760.0, 900.0], "760"),
            ([480.0, 800.0], "480"),
            ([320.0, 240.0], "320"),
        ] {
            let mut app = scene("look-tasks-size", size, theme, |_| Route::Tasks(TaskView::Upcoming));
            shot(&mut app, &format!("wp3-tasks-{name}-{look}"));
        }
    }
}

fn studio_at(name: &str, view: TaskView) -> App {
    scene(name, [1440.0, 900.0], ThemeChoice::Light, |_| Route::Tasks(view.clone()))
}

#[test]
fn all_late_tasks_move_to_today_in_one_step() {
    let mut app = studio_at("tasks-overdue", TaskView::Today);
    let today = time::today();
    let old = Task { due: Some(time::add_days(today, -9)), ..Task::new("Give the ladder back") };
    app.state_mut().shell.ws.put("Add", old);
    app.run_steps(3);
    let late = |app: &App| app.state().shell.ws.tasks.items().iter().filter(|t| t.is_late(today)).count();
    assert_eq!(late(&app), 2);
    click(&mut app, "Move all late tasks to today");
    assert_eq!(late(&app), 0);
    let ladder = task(&app, "Give the ladder back");
    assert_eq!((ladder.start, ladder.due), (Some(today), Some(time::add_days(today, -9))), "the last day stays");
    assert!(app.query_by_label("Move all late tasks to today").is_none());
    run(&mut app, Cmd::Undo);
    assert_eq!(late(&app), 2);
}

#[test]
fn upcoming_shows_the_events_of_its_days_and_opens_them() {
    let mut app = studio_at("tasks-day", TaskView::Upcoming);
    assert!(app.query_by_label("Day strip").is_none() && app.query_by_label("Your day").is_none());
    row(&app, "Planting workshop").click();
    app.run_steps(3);
    let peek = app.state().shell.peek.clone().expect("the event is open");
    assert_eq!(peek.kind, RefKind::Event);
    run(&mut app, Cmd::Go(Route::Tasks(TaskView::All)));
    assert!(!has_row(&app, "Planting workshop"));
}

#[test]
fn what_was_done_today_waits_behind_a_fold() {
    let mut app = studio_at("tasks-done-today", TaskView::Today);
    assert!(!has_row(&app, "Order compost"));
    click(&mut app, "Done today, 2");
    assert!(has_row(&app, "Order compost") && has_row(&app, "Pay the paper invoice"));
    assert!(!has_row(&app, "Clear the ivy"), "that was done on another day");
}

#[test]
fn late_tasks_move_to_today_in_one_step() {
    let mut app = crate::testing::app("to-today");
    let shell = &mut app.state_mut().shell;
    let (today, late) = (shell.today, time::add_days(shell.today, -3));
    let ids: Vec<Id> =
        ["One", "Two"].map(|name| shell.ws.put("Add task", Task { due: Some(late), ..Task::new(name) })).to_vec();
    super::picks::move_to_today(shell, &ids);
    let day =
        |shell: &crate::shell::Shell| ids.iter().map(|id| shell.ws.tasks.get(id).unwrap().day()).collect::<Vec<_>>();
    assert_eq!(day(shell), [Some(today); 2]);
    assert_eq!(shell.ws.undo().as_deref(), Some("Move to today for 2 tasks"));
    assert_eq!(day(shell), [Some(late); 2]);
}
