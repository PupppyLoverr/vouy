use crate::route::Route;
use crate::shell::Cmd;
use crate::testing::{open, shot};
use crate::views::tasks::tests::{
    App, LOOKS, at, click, click_row, has_row, press, press_with, row, run, sample, scene, task, write,
};
use core_model::canvas::model::{Info, Kind, Node};
use core_model::config::{Config, ThemeChoice};
use core_model::projects::{Project, Tint};
use core_model::tasks::{Origin, Priority, Task, TaskView};
use core_model::{Actor, Ref, RefKind, time};
use eframe::egui::accesskit::Role;
use eframe::egui::{self, Key, Modifiers, OutputCommand};
use egui_kittest::kittest::Queryable;

fn inspect(name: &str, title: &str) -> App {
    let mut app = at(name, [1180.0, 760.0], ThemeChoice::Dark, |_| Route::Tasks(TaskView::All));
    let target = Ref::new(RefKind::Task, task(&app, title).id);
    app.state_mut().shell.run(Cmd::Open(target));
    app.run_steps(3);
    app
}

fn count(app: &App) -> usize {
    app.state().shell.ws.tasks.items().len()
}

fn new_task(app: &mut App) {
    app.state_mut().shell.run(Cmd::NewTask);
    app.run_steps(4);
}

/// Puts the keyboard into a field and types there.
fn edit(app: &mut App, field: &str, text: &str) {
    app.get_by_role_and_label(Role::TextInput, field).click();
    app.run_steps(2);
    press_with(app, Modifiers::COMMAND, Key::A);
    write(app, text);
}

fn edit_lines(app: &mut App, field: &str, text: &str) {
    app.get_by_role_and_label(Role::MultilineTextInput, field).click();
    app.run_steps(2);
    press_with(app, Modifiers::COMMAND, Key::End);
    write(app, text);
}

#[test]
fn a_new_task_starts_with_its_title_and_is_one_step() {
    let mut app = at("details-new", [1180.0, 760.0], ThemeChoice::Dark, |_| Route::Tasks(TaskView::Today));
    new_task(&mut app);
    write(&mut app, "Sharpen the shears");
    assert!(has_row(&app, "Sharpen the shears"));
    shot(&mut app, "details-new");
    press(&mut app, Key::Enter);
    assert_eq!(task(&app, "Sharpen the shears").start, Some(time::today()));
    assert_eq!(count(&app), 16);
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(count(&app), 15);
    app.state_mut().shell.run(Cmd::Redo);
    app.run_steps(3);
    assert_eq!(task(&app, "Sharpen the shears").start, Some(time::today()));
}

#[test]
fn a_new_task_without_a_title_is_gone_when_the_person_leaves() {
    let mut app = inspect("details-blank", "Compare drip hoses");
    let step = app.state().shell.ws.next_undo().map(str::to_string);
    new_task(&mut app);
    assert_eq!(count(&app), 16);
    app.state_mut().shell.run(Cmd::CloseInspector);
    app.run_steps(3);
    assert_eq!(count(&app), 15);
    new_task(&mut app);
    row(&app, "Compare drip hoses").click();
    app.run_steps(3);
    assert_eq!(count(&app), 15);
    new_task(&mut app);
    new_task(&mut app);
    assert_eq!(count(&app), 16);
    eframe::App::on_exit(app.state_mut(), None);
    let ws = &app.state().shell.ws;
    assert_eq!((ws.tasks.items().len(), ws.trash.entries().len()), (15, 0));
    assert_eq!(ws.next_undo().map(str::to_string), step);
    assert!(app.query_by_label("Undo").is_none());
}

#[test]
fn a_new_task_with_a_description_is_kept_without_a_title() {
    let mut app = at("details-half", [1180.0, 760.0], ThemeChoice::Dark, |_| Route::Tasks(TaskView::Today));
    new_task(&mut app);
    edit_lines(&mut app, "Description", "The code is on the fridge");
    app.state_mut().shell.run(Cmd::CloseInspector);
    app.run_steps(3);
    assert_eq!(task(&app, "").description, "The code is on the fridge");
}

#[test]
fn text_is_written_when_the_field_is_left_and_undone_in_one_step() {
    let mut app = inspect("details-text", "Compare drip hoses");
    edit_lines(&mut app, "Description", "Ask ");
    for part in ["for ", "the ", "long ", "one."] {
        write(&mut app, part);
    }
    assert_eq!(task(&app, "Compare drip hoses").description, "");
    press(&mut app, Key::Tab);
    assert_eq!(task(&app, "Compare drip hoses").description, "Ask for the long one.");
    edit(&mut app, "Title", "Buy a drip hose");
    press(&mut app, Key::Enter);
    assert_eq!(task(&app, "Buy a drip hose").description, "Ask for the long one.");
    app.state_mut().shell.run(Cmd::Undo);
    app.run_steps(3);
    assert_eq!(task(&app, "Compare drip hoses").description, "Ask for the long one.");
    app.state_mut().shell.run(Cmd::Undo);
    app.run_steps(3);
    assert_eq!(task(&app, "Compare drip hoses").description, "");
}

#[test]
fn an_empty_title_changes_nothing() {
    let mut app = inspect("details-empty-title", "Compare drip hoses");
    edit(&mut app, "Title", " ");
    press(&mut app, Key::Enter);
    task(&app, "Compare drip hoses");
    assert_eq!(app.get_by_role_and_label(Role::TextInput, "Title").value().as_deref(), Some("Compare drip hoses"));
}

#[test]
fn closing_the_window_while_typing_keeps_the_text() {
    let fields = [
        ("Compare drip hoses", "Title", Role::TextInput),
        ("Compare drip hoses", "Description", Role::MultilineTextInput),
        ("Compare drip hoses", "Add a step", Role::TextInput),
        ("Draw the beds to scale", "Step", Role::TextInput),
    ];
    for (title, field, role) in fields {
        let mut app = inspect("details-close", title);
        let id = task(&app, title).id;
        app.get_all_by_role_and_label(role, field).next().unwrap().click();
        app.run_steps(2);
        press_with(&mut app, Modifiers::COMMAND, Key::A);
        write(&mut app, "Half a sent");
        app.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        app.run_steps(2);
        let dir = app.state().shell.ws.root().parent().unwrap().to_path_buf();
        drop(app);
        let app = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
        let task = app.state().shell.ws.tasks.get(&id).unwrap();
        let mut texts = task.subtasks.iter().map(|s| &s.title).chain([&task.title, &task.description]);
        assert!(texts.any(|text| text == "Half a sent"), "{field}");
    }
}

#[test]
fn another_task_can_be_opened_while_typing() {
    let mut app = at("details-switch", [1180.0, 900.0], ThemeChoice::Dark, |_| Route::Tasks(TaskView::All));
    new_task(&mut app);
    write(&mut app, "Half a title");
    click_row(&mut app, "Compare drip hoses", Modifiers::NONE);
    task(&app, "Half a title");
    edit(&mut app, "Title", "Compare all hoses");
    click_row(&mut app, "Renew the bike insurance", Modifiers::NONE);
    task(&app, "Compare all hoses");
    edit_lines(&mut app, "Description", "Ask about the lock");
    press(&mut app, Key::Escape);
    assert_eq!(task(&app, "Renew the bike insurance").description, "Ask about the lock");
    assert!(app.state().shell.peek.is_some());
}

#[test]
fn undo_in_the_middle_of_typing_takes_back_what_is_typed() {
    let name = "Compare drip hoses";
    let mut app = inspect("details-undo-typing", name);
    edit_lines(&mut app, "Description", "Some words");
    run(&mut app, Cmd::Undo);
    let shown = app.get_by_role_and_label(Role::MultilineTextInput, "Description").value().unwrap_or_default();
    assert_eq!((task(&app, name).description.as_str(), shown.as_str()), ("", ""));
    run(&mut app, Cmd::Redo);
    assert_eq!(task(&app, name).description, "Some words");
    edit(&mut app, "Title", "Compare all hoses");
    click(&mut app, "More");
    click(&mut app, "Move to the trash");
    assert_eq!(count(&app), 14);
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    task(&app, "Compare all hoses");
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    task(&app, name);
}

#[test]
fn undo_after_adding_a_subtask_leaves_no_text_in_the_field() {
    let name = "Compare drip hoses";
    let mut app = inspect("details-subtask-undo", name);
    app.get_by_label("Add a step").click();
    app.run_steps(2);
    write(&mut app, "Length");
    app.run_steps(8);
    press(&mut app, Key::Enter);
    assert_eq!(titles(&app, name), ["Length"]);
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    assert!(titles(&app, name).is_empty());
    assert_eq!(app.get_by_label("Add a step").value().unwrap_or_default(), "");
}

#[test]
fn a_new_task_without_a_title_does_not_come_back_with_redo() {
    let mut app = at("details-blank-redo", [1180.0, 760.0], ThemeChoice::Dark, |_| Route::Tasks(TaskView::Today));
    new_task(&mut app);
    press(&mut app, Key::Escape);
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    press_with(&mut app, Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
    run(&mut app, Cmd::CloseInspector);
    assert_eq!(count(&app), 15);
}

#[test]
fn the_panel_over_a_narrow_page_makes_room_for_the_page() {
    let mut app = at("details-covering", [480.0, 760.0], ThemeChoice::Dark, |_| Route::Tasks(TaskView::Today));
    click_row(&mut app, "Order seed potatoes", Modifiers::NONE);
    assert!(app.query_by_label("Add a task").is_none());
    press(&mut app, Key::Escape);
    assert!(app.state().shell.peek.is_none());
    app.get_by_label("Add a task");

    let ws = &mut app.state_mut().shell.ws;
    let note = ws.pages.iter().find(|p| p.title == "Bed layout").unwrap().id.clone();
    let id = ws.tasks.items().iter().find(|t| t.title.starts_with("Draw")).unwrap().id.clone();
    ws.change::<Task>("Link", &id, |t| t.links.push(Ref::new(RefKind::Note, note.clone())));
    run(&mut app, Cmd::Open(Ref::new(RefKind::Task, id)));
    click(&mut app, "Bed layout");
    app.run_steps(2);
    assert_eq!(app.state().shell.route, Route::Page(note));
    assert!(app.query_by_label("Close the inspector").is_none());
    run(&mut app, Cmd::Back);

    run(&mut app, Cmd::NewTask);
    write(&mut app, "Typed under the panel");
    run(&mut app, Cmd::NewNote);
    task(&app, "Typed under the panel");
    assert!(app.state().shell.peek.is_none());
}

#[test]
fn the_edges_of_the_bars_show_no_line_under_the_pointer() {
    fn has_line(shape: &egui::Shape) -> bool {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().any(has_line),
            egui::Shape::LineSegment { points: [a, b], stroke } => {
                stroke.width > 0.0 && a.x == b.x && (a.y - b.y).abs() > 700.0
            }
            _ => false,
        }
    }
    let mut app = inspect("details-bar-edge", "Draw the beds to scale");
    let panel = app.get_by_label("Edge of the panel").rect().center().x;
    let sidebar = crate::rail::RAIL + app.state().shell.config.sidebar_width;
    let lines = |app: &App| app.output().shapes.iter().filter(|s| has_line(&s.shape)).count();
    let before = lines(&app);
    for edge in [panel, sidebar - 2.0] {
        app.hover_at(egui::pos2(edge, 400.0));
        app.run_steps(6);
        assert_eq!(app.output().platform_output.cursor_icon, egui::CursorIcon::ResizeHorizontal);
        assert_eq!(lines(&app), before, "{edge}");
    }
}

#[test]
fn the_panel_has_one_left_edge() {
    let app = inspect("details-edge", "Draw the beds to scale");
    let left = |role, label: &str| app.get_all_by_role_and_label(role, label).next().unwrap().rect().min.x;
    let words = left(Role::TextInput, "Title");
    assert_eq!(left(Role::MultilineTextInput, "Description"), words);
    assert_eq!(left(Role::Button, "Project, Garden plan"), words);
    assert_eq!(left(Role::CheckBox, "Done: Mark the tree") + 2.0, words);
}

#[test]
fn a_pause_in_typing_writes_the_text() {
    let mut app = inspect("details-pause", "Compare drip hoses");
    edit_lines(&mut app, "Description", "Look at the prices");
    app.run_steps(8);
    assert_eq!(task(&app, "Compare drip hoses").description, "Look at the prices");
    write(&mut app, " again");
    press(&mut app, Key::Tab);
    assert_eq!(task(&app, "Compare drip hoses").description, "Look at the prices again");
}

fn subtasks(app: &App, of: &str) -> Vec<(String, bool)> {
    task(app, of).subtasks.iter().map(|s| (s.title.clone(), s.done)).collect()
}

fn titles(app: &App, of: &str) -> Vec<String> {
    subtasks(app, of).into_iter().map(|(title, _)| title).collect()
}

#[test]
fn subtasks_are_added_ticked_renamed_and_removed() {
    let name = "Compare drip hoses";
    let mut app = inspect("details-subtasks", name);
    app.get_by_label("Add a step").click();
    app.run_steps(2);
    for title in ["Length", "Price", "Color"] {
        write(&mut app, title);
        press(&mut app, Key::Enter);
    }
    assert_eq!(titles(&app, name), ["Length", "Price", "Color"]);
    click(&mut app, "Done: Price");
    assert_eq!(subtasks(&app, name)[1], ("Price".into(), true));
    app.get_all_by_label("Step").nth(2).unwrap().click();
    app.run_steps(2);
    write(&mut app, "s");
    press(&mut app, Key::Enter);
    assert_eq!(titles(&app, name), ["Length", "Price", "Colors"]);
    app.get_all_by_label("Step").nth(1).unwrap().click();
    app.run_steps(2);
    press_with(&mut app, Modifiers::COMMAND, Key::A);
    press(&mut app, Key::Backspace);
    assert_eq!(titles(&app, name).len(), 3);
    press(&mut app, Key::Backspace);
    assert_eq!(titles(&app, name), ["Length", "Colors"]);
    app.get_all_by_label("Remove the step").next().unwrap().click();
    app.run_steps(3);
    assert_eq!(titles(&app, name), ["Colors"]);
    app.state_mut().shell.run(Cmd::Undo);
    app.run_steps(3);
    assert_eq!(titles(&app, name), ["Length", "Colors"]);
}

#[test]
fn a_subtask_that_is_typed_is_kept_when_the_person_leaves() {
    let mut app = inspect("details-subtask-left", "Compare drip hoses");
    app.get_by_label("Add a step").click();
    app.run_steps(2);
    write(&mut app, "Ask the neighbor");
    app.run_steps(10);
    assert!(titles(&app, "Compare drip hoses").is_empty());
    app.state_mut().shell.run(Cmd::Go(Route::Home(None)));
    app.state_mut().shell.run(Cmd::CloseInspector);
    app.run_steps(3);
    assert_eq!(titles(&app, "Compare drip hoses"), ["Ask the neighbor"]);
}

#[test]
fn subtasks_move_with_the_keyboard_and_the_handle() {
    let name = "Draw the beds to scale";
    let mut app = inspect("details-move", name);
    app.get_all_by_label("Step").next().unwrap().click();
    app.run_steps(2);
    press_with(&mut app, Modifiers::ALT, Key::ArrowDown);
    assert_eq!(titles(&app, name), ["Mark the tree", "Measure the long side", "Copy it to the canvas"]);
    press_with(&mut app, Modifiers::ALT, Key::ArrowDown);
    press_with(&mut app, Modifiers::ALT, Key::ArrowDown);
    assert_eq!(titles(&app, name), ["Mark the tree", "Copy it to the canvas", "Measure the long side"]);
    let from = app.get_by_label("Move Measure the long side").rect().center();
    let to = app.get_by_label("Move Mark the tree").rect().center() - egui::vec2(0.0, 12.0);
    app.drag_at(from);
    app.run_steps(1);
    app.hover_at(from - egui::vec2(0.0, 20.0));
    app.run_steps(2);
    app.hover_at(to);
    app.run_steps(2);
    shot(&mut app, "details-drag");
    app.drop_at(to);
    app.run_steps(3);
    assert_eq!(titles(&app, name), ["Measure the long side", "Mark the tree", "Copy it to the canvas"]);
}

#[test]
fn escape_puts_a_dragged_subtask_back() {
    let name = "Draw the beds to scale";
    let mut app = inspect("details-drag-escape", name);
    let before = titles(&app, name);
    let from = app.get_by_label("Move Measure the long side").rect().center();
    let to = from + egui::vec2(0.0, 84.0);
    app.drag_at(from);
    app.run_steps(1);
    for step in 1..=3 {
        app.hover_at(from.lerp(to, step as f32 / 3.0));
        app.run_steps(1);
    }
    press(&mut app, Key::Escape);
    app.drop_at(to);
    app.run_steps(3);
    assert_eq!(titles(&app, name), before);
    assert!(app.state().shell.peek.is_some());
}

#[test]
fn removing_a_subtask_with_the_mouse_starts_no_typing() {
    let name = "Draw the beds to scale";
    let mut app = inspect("details-remove", name);
    app.get_all_by_label("Remove the step").nth(1).unwrap().click();
    app.run_steps(3);
    assert_eq!(titles(&app, name), ["Measure the long side", "Copy it to the canvas"]);
    assert!(!app.ctx.text_edit_focused());
}

#[test]
fn a_task_is_linked_to_other_things() {
    let mut app = inspect("details-links", "Compare drip hoses");
    click(&mut app, "Link something");
    app.run_steps(2);
    write(&mut app, "bed");
    shot(&mut app, "details-finder");
    click(&mut app, "Bed layout");
    let links = task(&app, "Compare drip hoses").links;
    assert_eq!(links.iter().map(|l| l.kind).collect::<Vec<_>>(), [RefKind::Note]);
    click(&mut app, "Link something");
    app.run_steps(2);
    write(&mut app, "draw the");
    press(&mut app, Key::Enter);
    assert_eq!(task(&app, "Compare drip hoses").links.len(), 2);
    click(&mut app, "Draw the beds to scale");
    assert_eq!(app.state().shell.peek.as_ref().map(|r| r.id.clone()), Some(task(&app, "Draw the beds to scale").id));
    // What leads to a task stands with what it leads to.
    let linked = |app: &App| {
        let panel = app.get_by_label("Close the inspector").rect().min.x - 340.0;
        app.get_all_by_role_and_label(Role::ListItem, "Compare drip hoses")
            .find(|n| n.rect().min.x > panel)
            .map(|n| n.click())
    };
    linked(&app).expect("the task that links here");
    app.run_steps(3);
    app.get_all_by_label("Remove the link").next().unwrap().click();
    app.run_steps(3);
    assert_eq!(task(&app, "Compare drip hoses").links.len(), 1);
}

#[test]
fn a_near_last_day_is_written_small() {
    let name = "Find a frame for the photo of the lake";
    let mut app = inspect("details-due-words", name);
    let id = task(&app, name).id;
    for (days, words) in [(-1, "Due yesterday, late"), (0, "Due today"), (1, "Due tomorrow")] {
        let day = time::add_days(time::today(), days);
        app.state_mut().shell.ws.change::<Task>("Change", &id, |t| t.due = Some(day));
        app.run_steps(3);
        assert!(app.query_all_by_label_contains(words).count() > 0, "{words}");
    }
}

#[test]
fn the_properties_are_chosen_in_the_inspector() {
    let name = "Find a frame for the photo of the lake";
    let mut app = inspect("details-properties", name);
    click(&mut app, "Due, not set");
    shot(&mut app, "details-date");
    click(&mut app, "Tomorrow");
    click(&mut app, "Planned, not set");
    click(&mut app, "Next week");
    click(&mut app, "Priority, not set");
    click(&mut app, "Medium");
    click(&mut app, "Project, not set");
    click(&mut app, "New flat");
    let now = task(&app, name);
    let today = time::today();
    let next_week = time::add_days(time::week_start(today, app.state().shell.config.first_weekday()), 7);
    let expected = (Some(time::add_days(today, 1)), Some(next_week), Priority::Medium);
    assert_eq!((now.due, now.start, now.priority), expected);
    assert_eq!(app.state().shell.ws.project(now.project.as_ref()).map(|p| p.name.as_str()), Some("New flat"));
}

#[test]
fn several_tags_are_typed_one_after_the_other() {
    let name = "Look up how to sharpen the pruning shears";
    let mut app = inspect("details-tags", name);
    click(&mut app, "Tags, not set");
    for tag in ["tools", "#garden", "not!a!tag"] {
        write(&mut app, tag);
        press(&mut app, Key::Enter);
    }
    shot(&mut app, "details-tags");
    assert_eq!(task(&app, name).tags, ["tools", "garden"]);
    press(&mut app, Key::Escape);
    click(&mut app, "Tag, tools");
    click(&mut app, "Remove the tag");
    assert_eq!(task(&app, name).tags, ["garden"]);
}

#[test]
fn an_address_in_the_description_opens_in_the_browser() {
    let mut app = inspect("details-address", "Draw the beds to scale");
    let field = app.get_by_role_and_label(Role::MultilineTextInput, "Description").rect();
    let at = egui::pos2(field.min.x + 60.0, field.min.y + 30.0);
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mut opened = Vec::new();
    for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
        app.event(event);
        app.step();
        opened.extend(app.output().platform_output.commands.iter().filter_map(|c| match c {
            OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        }));
    }
    assert_eq!(opened, ["https://example.org/plans/1954"]);
    assert!(!app.get_by_role_and_label(Role::MultilineTextInput, "Description").is_focused());
}

#[test]
fn a_task_is_duplicated_and_deleted_from_the_menu() {
    let mut app = inspect("details-menu", "Draw the beds to scale");
    let more = |app: &mut App| {
        app.get_by_role_and_label(Role::Button, "More").click();
        app.run_steps(3);
    };
    more(&mut app);
    shot(&mut app, "details-menu");
    click(&mut app, "Duplicate");
    assert_eq!(count(&app), 16);
    let copy = app.state().shell.peek.clone().unwrap();
    let copied = app.state().shell.ws.tasks.get(&copy.id).unwrap().clone();
    assert_eq!((copied.title.as_str(), copied.subtasks.len()), ("Draw the beds to scale", 3));
    assert!(copied.subtasks.iter().all(|s| !s.done));
    more(&mut app);
    click(&mut app, "Move to the trash");
    assert_eq!(count(&app), 15);
    assert!(app.state().shell.peek.is_none());
    click(&mut app, "Undo");
    assert_eq!(count(&app), 16);
}

#[test]
fn a_task_leads_back_to_the_canvas_it_came_from() {
    let mut app = at("details-origin", [1180.0, 760.0], ThemeChoice::Dark, |_| Route::Tasks(TaskView::All));
    let ws = &mut app.state_mut().shell.ws;
    let canvas = ws.boards.create(Info::new("Garden sketch"));
    let mut notices = Vec::new();
    let mut draft = ws.boards.open(&canvas, &mut notices).unwrap().edit(Actor::Human, "Add");
    let node = draft.put(Node::new(Kind::Sticky { text: "Buy string".into() }, 0.0, 0.0));
    draft.commit().unwrap();
    let mut made = Task::new("Buy string");
    made.origin = Some(Origin { canvas: canvas.clone(), node });
    let id = ws.put("Add", made);
    app.state_mut().shell.run(Cmd::Open(Ref::new(RefKind::Task, id)));
    app.run_steps(3);
    click(&mut app, "Garden sketch");
    assert_eq!(app.state().shell.route, Route::Canvas(canvas));
}

#[test]
fn the_inspector_fits_a_narrow_window_and_large_text() {
    let mut app = at("details-narrow", [480.0, 760.0], ThemeChoice::Light, |_| Route::Tasks(TaskView::Today));
    let target =
        Ref::new(RefKind::Task, task(&app, "Measure the kitchen wall for the shelves and note where the pipes run").id);
    app.state_mut().shell.run(Cmd::Open(target));
    app.run_steps(3);
    shot(&mut app, "details-narrow");
    assert!(app.query_by_label("Add a task").is_none());
    click(&mut app, "Close the inspector");
    assert!(app.query_by_label("Add a task").is_some());

    let mut app = at("details-beside", [900.0, 700.0], ThemeChoice::Dark, |_| Route::Tasks(TaskView::All));
    let shell = &mut app.state_mut().shell;
    let long = shell.ws.put("Add", Project::new("The house by the lake with the old boat shed", Tint::Teal));
    shell.ws.put("Add", Task { project: Some(long.clone()), ..Task::new("Paint the shed") });
    shell.run(Cmd::Go(Route::Tasks(TaskView::Project(long))));
    let target = Ref::new(RefKind::Task, task(&app, "Paint the shed").id);
    app.state_mut().shell.run(Cmd::Open(target));
    app.run_steps(3);
    shot(&mut app, "details-beside");
    run(&mut app, Cmd::Go(Route::Tasks(TaskView::All)));
    assert_eq!(app.state().shell.route, Route::Tasks(TaskView::All));
    app.run_steps(3);
    shot(&mut app, "details-beside-all");
    let dir = core_model::fsx::scratch("details-zoom");
    let config = Config { zoom: 1.5, ..Config::default() };
    let mut app = open(&dir, [1500.0, 1000.0], config, sample);
    app.state_mut().shell.run(Cmd::Go(Route::Tasks(TaskView::Today)));
    app.run_steps(3);
    row(&app, "Draw the beds to scale").click();
    app.run_steps(3);
    shot(&mut app, "details-zoom");
    assert!(has_row(&app, "Draw the beds to scale"));
}

#[test]
fn pictures_of_a_task_in_both_themes() {
    for (theme, look) in LOOKS {
        for (size, name) in [([1440.0, 900.0], ""), ([900.0, 700.0], "-900"), ([480.0, 800.0], "-480")] {
            let mut app = scene("look-details", size, theme, |_| Route::Tasks(TaskView::Today));
            let target = Ref::new(RefKind::Task, task(&app, "Draw the beds to scale").id);
            app.state_mut().shell.run(Cmd::Open(target));
            app.run_steps(3);
            app.get_by_role_and_label(Role::Button, "Priority, Medium").hover();
            app.run_steps(2);
            shot(&mut app, &format!("wp3-details{name}-{look}"));
        }
    }
}

#[test]
fn a_length_a_state_and_the_timer_are_set_in_the_details() {
    let name = "Compare drip hoses";
    let mut app = inspect("details-work", name);
    click(&mut app, "Length, not set");
    click(&mut app, "45 min");
    click(&mut app, "State, not set");
    click(&mut app, "Waiting");
    let now = task(&app, name);
    assert_eq!((now.minutes(), now.state()), (Some(45), core_model::tasks::State::Waiting));
    click(&mut app, "Start the timer");
    assert_eq!(app.state().shell.timer.task, Some(now.id.clone()));
    app.get_by_label("of 45 min");
    let pause = app.get_all_by_label("Pause the timer").max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y));
    pause.unwrap().click();
    app.run_steps(3);
    assert!(!app.state().shell.timer.is_running());
    click(&mut app, "Stop the timer");
    assert_eq!(app.state().shell.timer.task, None);
}

#[test]
fn delete_clears_the_chip_that_has_the_keyboard() {
    let name = "Compare drip hoses";
    let mut app = inspect("details-clear", name);
    let chip = app.get_by_role_and_label(Role::Button, "Priority, Low");
    chip.focus();
    app.run_steps(2);
    press(&mut app, Key::Delete);
    assert_eq!(task(&app, name).priority, Priority::None);
    assert_eq!(count(&app), 15);
}

#[test]
fn a_task_becomes_an_event_or_a_page() {
    let name = "Draw the beds to scale";
    let mut app = inspect("details-becomes", name);
    let more = |app: &mut App| {
        app.get_by_role_and_label(Role::Button, "More").click();
        app.run_steps(3);
    };
    more(&mut app);
    click(&mut app, "Make an event of it");
    let event = app.state().shell.ws.events.items().last().unwrap().clone();
    assert_eq!((event.title.as_str(), event.links[0].id.clone()), (name, task(&app, name).id));
    let target = Ref::new(RefKind::Task, task(&app, name).id);
    run(&mut app, Cmd::Open(target));
    more(&mut app);
    click(&mut app, "Turn into a page");
    assert_eq!(count(&app), 14);
    let page = app.state().shell.ws.pages.iter().find(|p| p.title == name).unwrap().id.clone();
    assert_eq!(app.state().shell.route, Route::Page(page.clone()));
    let body = app.state_mut().shell.ws.pages.body(&page).unwrap_or_default();
    assert!(body.contains("- [x] Measure the long side\n- [ ] Mark the tree"), "{body}");
}

#[test]
fn a_task_is_kept_among_the_favorites_from_its_details() {
    let mut app = inspect("details-favorite", "Compare drip hoses");
    let target = Ref::new(RefKind::Task, task(&app, "Compare drip hoses").id);
    click(&mut app, "Add to favorites");
    assert!(app.state().shell.is_favorite(&target));
    click(&mut app, "Remove from favorites");
    assert!(!app.state().shell.is_favorite(&target));
}
