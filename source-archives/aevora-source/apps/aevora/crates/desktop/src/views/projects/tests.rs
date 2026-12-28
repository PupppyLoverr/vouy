use super::Tally;
use crate::route::{ProjectTab, Route};
use crate::shell::Cmd;
use crate::testing::{open, shot};
use crate::views::tasks::tests::{App, LOOKS, at, click, has_row, press, press_with, run, scene, task, write};
use core_model::calendar::{Event, When};
use core_model::canvas::model::Info;
use core_model::config::{Config, ThemeChoice};
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::{Id, Workspace, time};
use eframe::egui::accesskit::Role;
use eframe::egui::{self, Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};

fn garden(ws: &Workspace) -> Id {
    ws.projects.items().iter().find(|p| p.name == "Garden plan").expect("a garden").id.clone()
}

fn page(name: &str) -> App {
    at(name, [1180.0, 760.0], ThemeChoice::Dark, |ws| Route::Project(garden(ws), ProjectTab::Overview))
}

fn overview(name: &str) -> App {
    at(name, [1180.0, 760.0], ThemeChoice::Dark, |_| Route::Projects)
}

fn projects(app: &App) -> &[Project] {
    app.state().shell.ws.projects.items()
}

fn new_project(app: &mut App) {
    app.state_mut().shell.run(Cmd::NewProject);
    app.run_steps(4);
}

#[test]
fn the_overview_counts_what_is_open_and_done() {
    let mut app = overview("projects-overview");
    let shell = &app.state().shell;
    let tally = Tally::all(shell)[&garden(&shell.ws)];
    assert_eq!((tally.open, tally.done, tally.things), (4, 3, 2));
    app.get_by_role_and_label(Role::Row, "Garden plan").click();
    app.run_steps(3);
    assert_eq!(app.state().shell.route, Route::Project(garden(&app.state().shell.ws), ProjectTab::Overview));
}

#[test]
fn an_archived_project_moves_to_the_end_and_comes_back() {
    let mut app = overview("projects-archive");
    app.get_by_role_and_label(Role::Row, "New flat").click_secondary();
    app.run_steps(3);
    click(&mut app, "Archive");
    assert!(app.query_by_role_and_label(Role::Row, "New flat").is_none());
    app.get_by_role_and_label(Role::Button, "Archived, 1").click();
    app.run_steps(3);
    shot(&mut app, "projects-archived");
    app.get_by_role_and_label(Role::Row, "New flat").click();
    app.run_steps(3);
    app.get_by_label("This project is archived.");
    click(&mut app, "Bring back");
    assert!(projects(&app).iter().all(|p| !p.archived));
}

#[test]
fn a_new_project_starts_with_its_name_and_is_one_step() {
    let mut app = overview("projects-new");
    new_project(&mut app);
    write(&mut app, "Bike trip");
    shot(&mut app, "project-new");
    press(&mut app, Key::Enter);
    let Route::Project(id, _) = app.state().shell.route.clone() else { panic!("no project page") };
    assert_eq!(app.state().shell.ws.projects.get(&id).map(|p| p.name.as_str()), Some("Bike trip"));
    app.state_mut().shell.run(Cmd::Undo);
    app.run_steps(3);
    assert_eq!(projects(&app).len(), 3);
}

#[test]
fn a_project_without_a_name_is_gone_when_the_person_leaves() {
    let mut app = overview("projects-blank");
    let step = app.state().shell.ws.next_undo().map(str::to_string);
    new_project(&mut app);
    assert_eq!(projects(&app).len(), 4);
    app.state_mut().shell.run(Cmd::Go(Route::Home(None)));
    app.run_steps(3);
    assert_eq!(projects(&app).len(), 3);
    assert_eq!(app.state().shell.ws.next_undo().map(str::to_string), step);
    new_project(&mut app);
    press(&mut app, Key::Escape);
    press(&mut app, Key::N);
    write(&mut app, "Pack the tent");
    press(&mut app, Key::Enter);
    app.state_mut().shell.run(Cmd::Go(Route::Home(None)));
    app.run_steps(3);
    assert_eq!(projects(&app).len(), 4);
    assert!(task(&app, "Pack the tent").project.is_some());
}

#[test]
fn a_project_without_a_name_does_not_come_back_with_redo() {
    let mut app = overview("projects-blank-redo");
    new_project(&mut app);
    press(&mut app, Key::Escape);
    press_with(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(projects(&app).len(), 3);
    press_with(&mut app, Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
    run(&mut app, Cmd::Go(Route::Home(None)));
    assert_eq!(projects(&app).len(), 3);
}

fn rename(app: &mut App, name: &str) {
    app.get_by_role_and_label(Role::TextInput, "Name").click();
    app.run_steps(2);
    press_with(app, Modifiers::COMMAND, Key::A);
    write(app, name);
}

#[test]
fn undo_in_the_middle_of_a_name_takes_back_what_is_typed() {
    let mut app = page("project-undo-typing");
    rename(&mut app, "Orchard");
    run(&mut app, Cmd::Undo);
    let shown = app.get_by_role_and_label(Role::TextInput, "Name").value();
    assert_eq!((projects(&app)[0].name.as_str(), shown.as_deref()), ("Garden plan", Some("Garden plan")));
    run(&mut app, Cmd::Redo);
    assert_eq!(projects(&app)[0].name, "Orchard");
}

#[test]
fn closing_the_window_while_typing_keeps_the_name() {
    let mut app = page("project-close");
    rename(&mut app, "Orch");
    app.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    app.run_steps(2);
    let dir = app.state().shell.ws.root().parent().unwrap().to_path_buf();
    drop(app);
    let app = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
    assert_eq!(projects(&app)[0].name, "Orch");
}

#[test]
fn a_typed_line_stays_with_its_project() {
    let mut app = page("project-typed-line");
    let other = projects(&app)[1].id.clone();
    press(&mut app, Key::N);
    write(&mut app, "Half a tho");
    run(&mut app, Cmd::Go(Route::Project(other, ProjectTab::Overview)));
    assert_eq!(app.get_by_label("Add a task").value().unwrap_or_default(), "");
    run(&mut app, Cmd::Back);
    assert_eq!(app.get_by_label("Add a task").value().as_deref(), Some("Half a tho"));
}

#[test]
fn a_typed_line_is_still_there_after_a_restart() {
    let mut app = page("project-line-restart");
    press(&mut app, Key::N);
    write(&mut app, "Half a tho");
    run(&mut app, Cmd::Save);
    let dir = app.state().shell.ws.root().parent().unwrap().to_path_buf();
    drop(app);
    let mut app = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
    app.run_steps(2);
    let project = Route::Project(garden(&app.state().shell.ws), ProjectTab::Overview);
    run(&mut app, Cmd::Go(project));
    assert_eq!(app.get_by_label("Add a task").value().as_deref(), Some("Half a tho"));
    app.get_by_label("Add a task").click();
    app.run_steps(2);
    press(&mut app, Key::Enter);
    let shell = &app.state().shell;
    assert_eq!(shell.ws.tasks.items().last().unwrap().title, "Half a tho");
    assert_eq!(shell.ws.typed(garden(&shell.ws).as_str()), "");
}

#[test]
fn a_project_is_renamed_described_and_colored() {
    let mut app = page("project-edit");
    app.get_by_role_and_label(Role::TextInput, "Name").click();
    app.run_steps(2);
    press_with(&mut app, Modifiers::COMMAND, Key::A);
    write(&mut app, "Orchard");
    press(&mut app, Key::Enter);
    app.get_by_role_and_label(Role::MultilineTextInput, "Description").click();
    app.run_steps(2);
    press_with(&mut app, Modifiers::COMMAND, Key::A);
    write(&mut app, "Trees and bushes");
    app.state_mut().shell.run(Cmd::Go(Route::Home(None)));
    app.run_steps(3);
    let project = &projects(&app)[0];
    assert_eq!((project.name.as_str(), project.description.as_str()), ("Orchard", "Trees and bushes"));
    app.state_mut().shell.run(Cmd::Back);
    app.run_steps(3);
    run(&mut app, Cmd::ToggleInspector);
    click(&mut app, "Color: Green");
    shot(&mut app, "project-color");
    click(&mut app, "Purple");
    assert_eq!(projects(&app)[0].color, Tint::Purple);
}

#[test]
fn tasks_are_added_and_worked_on_in_the_project() {
    let mut app = page("project-tasks");
    press(&mut app, Key::N);
    write(&mut app, "Turn the compost");
    press(&mut app, Key::Enter);
    assert_eq!(task(&app, "Turn the compost").project, Some(garden(&app.state().shell.ws)));
    assert!(has_row(&app, "Turn the compost") && !has_row(&app, "Clear out the shed"));
    click(&mut app, "All tasks");
    let here = garden(&app.state().shell.ws);
    assert_eq!(app.state().shell.route, Route::Project(here, ProjectTab::Tasks));
}

#[test]
fn pages_and_canvases_are_put_in_and_taken_out() {
    let mut app = page("project-things");
    let ws = &mut app.state_mut().shell.ws;
    let note = ws.pages.create(Shelf::Notes, "", "Soil test", "Clay.\n");
    let canvas = ws.boards.create(Info::new("Garden sketch"));
    app.run_steps(2);
    click(&mut app, "Add a page or canvas");
    app.run_steps(2);
    write(&mut app, "soil");
    shot(&mut app, "project-put-in");
    press(&mut app, Key::Enter);
    let here = garden(&app.state().shell.ws);
    assert_eq!(app.state().shell.ws.pages.get(&note).and_then(|p| p.project.clone()), Some(here.clone()));
    click(&mut app, "Add a page or canvas");
    click(&mut app, "Garden sketch");
    let project = |app: &App| app.state().shell.ws.boards.summary(&canvas).and_then(|s| s.info.project.clone());
    assert_eq!(project(&app), Some(here));
    shot(&mut app, "project-full");
    app.get_by_role_and_label(Role::ListItem, "Garden sketch").scroll_to_me();
    app.run_steps(4);
    app.get_by_role_and_label(Role::ListItem, "Garden sketch").hover();
    app.run_steps(2);
    let row = app.get_by_role_and_label(Role::ListItem, "Garden sketch").rect();
    let button = app.query_all_by_label("Take out of the project").find(|n| row.contains(n.rect().center()));
    button.unwrap().click();
    app.run_steps(3);
    assert_eq!(project(&app), None);
}

#[test]
fn a_new_page_starts_in_the_project() {
    let mut app = page("project-page");
    click(&mut app, "Add a page or canvas");
    click(&mut app, "New note");
    let ws = &app.state().shell.ws;
    let here = garden(ws);
    assert_eq!(ws.pages.iter().filter(|p| p.project.as_ref() == Some(&here)).count(), 3);
}

#[test]
fn the_next_events_of_the_project_are_listed() {
    let mut app = page("project-events");
    run(&mut app, Cmd::ToggleInspector);
    let ws = &mut app.state_mut().shell.ws;
    let here = garden(ws);
    for (title, day, project) in [
        ("Seed swap", 5, Some(here.clone())),
        ("Dentist", 5, None),
        ("Pruning course", 12, Some(here)),
        ("Late", 90, None),
    ] {
        let date = time::add_days(time::today(), day);
        let mut event = Event::new(title, When::Day { first: date, last: date });
        event.project = project;
        ws.put("Add", event);
    }
    app.run_steps(3);
    let rows: Vec<bool> =
        ["Seed swap", "Pruning course", "Dentist", "Late"].into_iter().map(|title| has_row(&app, title)).collect();
    assert_eq!(rows, [true, true, false, false]);
    shot(&mut app, "project-events");
}

#[test]
fn a_deleted_project_leaves_its_tasks() {
    let mut app = page("project-delete");
    app.get_by_role_and_label(Role::Button, "More").click();
    app.run_steps(3);
    click(&mut app, "Delete");
    assert_eq!((projects(&app).len(), app.state().shell.ws.tasks.items().len()), (2, 15));
    assert!(!matches!(app.state().shell.route, Route::Project(..)));
    click(&mut app, "Undo");
    assert_eq!(projects(&app).len(), 3);
}

#[test]
fn screenshots_of_projects() {
    shot(&mut page("project-shot"), "project-dark");
    shot(&mut overview("projects-shot"), "projects-dark");
    let light = |ws: &Workspace| Route::Project(garden(ws), ProjectTab::Overview);
    shot(&mut at("project-light", [1600.0, 900.0], ThemeChoice::Light, light), "project-light-wide");
    shot(&mut at("project-narrow", [480.0, 860.0], ThemeChoice::Dark, light), "project-narrow");
    shot(&mut at("projects-narrow", [480.0, 760.0], ThemeChoice::Light, |_| Route::Projects), "projects-narrow");
}

#[test]
fn pictures_of_the_projects_in_both_themes() {
    for (theme, look) in LOOKS {
        for (size, name) in [
            ([1440.0, 900.0], ""),
            ([1180.0, 760.0], "-1180"),
            ([760.0, 800.0], "-760"),
            ([480.0, 800.0], "-480"),
            ([320.0, 240.0], "-320"),
        ] {
            let mut app = scene("look-project", size, theme, |_| Route::Canvases);
            let project = garden(&app.state().shell.ws);
            run(&mut app, Cmd::Go(Route::Project(project, ProjectTab::Overview)));
            shot(&mut app, &format!("wp3-project{name}-{look}"));
            if name.is_empty() {
                run(&mut app, Cmd::ToggleInspector);
                shot(&mut app, &format!("wp3-project-progress-{look}"));
                run(&mut app, Cmd::ToggleInspector);
            }
            if name != "-320" {
                app.state_mut().shell.run(Cmd::Go(Route::Projects));
                app.run_steps(3);
                shot(&mut app, &format!("wp3-projects{name}-{look}"));
            }
        }
    }
}

#[test]
fn the_page_says_how_much_is_done() {
    let mut app = scene("project-sun", [1440.0, 900.0], ThemeChoice::Light, |ws| {
        Route::Project(garden(ws), ProjectTab::Overview)
    });
    run(&mut app, Cmd::ToggleInspector);
    app.get_by_label("5 of 14  tasks done");
    click(&mut app, "Done: Move the path");
    app.get_by_label("6 of 14  tasks done");
    run(&mut app, Cmd::Undo);
    app.get_by_label("5 of 14  tasks done");
}

fn studio_page(name: &str, tab: ProjectTab) -> App {
    let mut app = scene(name, [1440.0, 900.0], ThemeChoice::Light, |_| Route::Projects);
    let project = garden(&app.state().shell.ws);
    run(&mut app, Cmd::Go(Route::Project(project, tab)));
    app
}

#[test]
fn the_tabs_of_a_project_are_places() {
    let mut app = studio_page("project-tabs", ProjectTab::Overview);
    let here = garden(&app.state().shell.ws);
    for (label, tab) in
        [("Tasks 9", ProjectTab::Tasks), ("Calendar", ProjectTab::Calendar), ("Overview", ProjectTab::Overview)]
    {
        app.get_by_role_and_label(Role::RadioButton, label).click();
        app.run_steps(3);
        assert_eq!(app.state().shell.route, Route::Project(here.clone(), tab));
    }
    run(&mut app, Cmd::Back);
    assert_eq!(app.state().shell.route, Route::Project(here, ProjectTab::Calendar));
}

#[test]
fn a_project_has_an_icon_a_status_and_a_target() {
    let mut app = page("project-facts");
    click(&mut app, "Add an icon");
    app.get_by_role_and_label(Role::RadioButton, "flag").click();
    app.run_steps(3);
    assert_eq!(projects(&app)[0].icon(), Some("flag"));
    app.get_by_label("Change the icon");
    click(&mut app, "Status, Active");
    click(&mut app, "Later");
    assert!(projects(&app)[0].is_later());
    click(&mut app, "Target, not set");
    click(&mut app, "Tomorrow");
    assert_eq!(projects(&app)[0].target(), Some(time::add_days(time::today(), 1)));
    run(&mut app, Cmd::ToggleInspector);
    click(&mut app, "Status: Later");
    click(&mut app, "Active");
    assert!(!projects(&app)[0].is_later());
}

#[test]
fn a_project_is_kept_in_the_favorites() {
    let mut app = page("project-favorite");
    let target = super::project_ref(&garden(&app.state().shell.ws));
    click(&mut app, "Add to favorites");
    assert!(app.state().shell.is_favorite(&target));
    click(&mut app, "Remove from favorites");
    assert!(!app.state().shell.is_favorite(&target));
}

#[test]
fn a_task_without_a_day_is_given_one() {
    let mut app = page("project-pick-day");
    press(&mut app, Key::N);
    write(&mut app, "Turn the compost");
    press(&mut app, Key::Enter);
    click(&mut app, "Pick a day for Turn the compost");
    shot(&mut app, "project-pick-day");
    click(&mut app, "Tomorrow");
    assert_eq!(task(&app, "Turn the compost").day(), Some(time::add_days(time::today(), 1)));
}

#[test]
fn new_things_are_made_in_the_project() {
    for (label, tab) in [("Task", ProjectTab::Overview), ("Note", ProjectTab::Pages), ("Event", ProjectTab::Calendar)] {
        let mut app = studio_page("project-new-thing", tab);
        let here = Some(garden(&app.state().shell.ws));
        let count = |app: &App| {
            let ws = &app.state().shell.ws;
            (
                ws.tasks.items().iter().filter(|t| t.project == here).count(),
                ws.pages.iter().filter(|p| p.project == here).count(),
                ws.events.items().iter().filter(|e| e.project == here).count(),
            )
        };
        let before = count(&app);
        app.get_all_by_role_and_label(Role::Button, "New").last().unwrap().click();
        app.run_steps(3);
        app.get_by_role_and_label(Role::MenuItem, label).click();
        app.run_steps(4);
        let after = count(&app);
        let grown = [after.0 - before.0, after.1 - before.1, after.2 - before.2];
        assert_eq!(grown.iter().sum::<usize>(), 1, "{label}: {grown:?}");
    }
}

#[test]
fn the_month_of_a_project_stands_under_its_bar() {
    let mut app = studio_page("project-month", ProjectTab::Calendar);
    let more = app.get_all_by_role_and_label(Role::Button, "More").last().unwrap().rect();
    assert!(app.get_by_label("Month before").rect().min.y >= more.max.y);
    click(&mut app, "Month after");
    app.get_by_label("Tasks 9").click();
    app.run_steps(3);
    let shell = &app.state().shell;
    assert_eq!(shell.route, Route::Project(garden(&shell.ws), ProjectTab::Tasks));
}

#[test]
fn what_happened_is_listed_and_opens() {
    let mut app = studio_page("project-happened", ProjectTab::Overview);
    run(&mut app, Cmd::ToggleInspector);
    app.get_by_role_and_label(Role::ListItem, "Done: Order compost").click();
    app.run_steps(3);
    let shell = &app.state().shell;
    assert_eq!(shell.peek.as_ref().and_then(|p| shell.ws.title_of(p)).as_deref(), Some("Order compost"));
}

#[test]
fn the_list_is_sorted_filtered_and_grouped() {
    let mut app = overview("projects-sorted");
    let shown = |app: &App| -> Vec<String> {
        let rows = app.query_all_by_role(Role::Row).filter_map(|row| row.accesskit_node().label());
        rows.collect()
    };
    app.get_by_role_and_label(Role::Button, "Name").click();
    app.run_steps(3);
    assert_eq!(shown(&app), ["Garden plan", "New flat", "Winter reading"]);
    app.get_by_role_and_label(Role::Button, "Name, sorted up").click();
    app.run_steps(3);
    assert_eq!(shown(&app), ["Winter reading", "New flat", "Garden plan"]);
    app.get_by_role_and_label(Role::Row, "Garden plan").click_secondary();
    app.run_steps(3);
    click(&mut app, "Set aside for later");
    app.get_by_role_and_label(Role::Button, "Later, 1").click();
    app.run_steps(3);
    assert_eq!(shown(&app), ["Winter reading", "New flat"]);
    click(&mut app, "Search the projects");
    write(&mut app, "flat");
    shot(&mut app, "projects-filter");
    assert_eq!(shown(&app), ["New flat"]);
    press(&mut app, Key::Escape);
    assert_eq!(shown(&app).len(), 2);
}
