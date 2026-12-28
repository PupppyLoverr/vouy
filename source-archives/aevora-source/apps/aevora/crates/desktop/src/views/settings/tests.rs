use crate::App;
use crate::route::{Part, Route};
use crate::shell::Cmd;
use crate::testing::{app_with, open, shot};
use core_model::config::{Config, RowHeight, ThemeChoice};
use core_model::pages::Shelf;
use core_model::store::Writer;
use core_model::tasks::Task;
use core_model::{Workspace, fsx};
use eframe::egui::accesskit::{Role, Toggled};
use eframe::egui::{Key, OutputCommand};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SIZE: [f32; 2] = [1180.0, 760.0];

type Window = Harness<'static, App>;

fn at(name: &str, size: [f32; 2], config: Config, page: &str) -> Window {
    to_settings(app_with(name, size, config, |_| {}), page)
}

fn to_settings(mut harness: Window, page: &str) -> Window {
    harness.run();
    harness.state_mut().shell.run(Cmd::Go(Route::Settings(Part::General)));
    harness.run_steps(4);
    turn_to(&mut harness, page);
    harness
}

/// Goes to a part by its name.
fn turn_to(harness: &mut Window, page: &str) {
    let part = Part::ALL.into_iter().find(|part| part.label() == page).unwrap();
    harness.state_mut().shell.run(Cmd::Go(Route::Settings(part)));
    harness.run_steps(4);
}

fn click(harness: &mut Window, label: &str) {
    scroll_to(harness, label);
    harness.query_all_by_label(label).last().unwrap().click();
    harness.run_steps(4);
}

fn scroll_to(harness: &mut Window, label: &str) {
    let node = harness.query_all_by_label(label).last();
    node.unwrap_or_else(|| panic!("no {label}")).scroll_to_me();
    harness.run_steps(4);
}

/// Answers the question for a path, which is typed in tests.
fn answer(harness: &mut Window, path: &Path) {
    harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::A);
    harness.run_steps(2);
    harness.get_by_role_and_label(Role::TextInput, "Path").type_text(&path.display().to_string());
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(6);
}

fn saved(dir: &Path) -> Config {
    Config::load(&dir.join("config.json"))
}

fn says(harness: &Window, text: &str) -> bool {
    harness.state().shell.toasts.texts().iter().any(|t| t.contains(text))
}

fn wait_for(harness: &mut Window, text: &str) {
    let until = Instant::now() + Duration::from_secs(20);
    while !says(harness, text) {
        assert!(Instant::now() < until, "{:?} without {text}", harness.state().shell.toasts.texts());
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
}

fn with_pages(ws: &mut Workspace) {
    ws.pages.create(Shelf::Notes, "", "Compost", "Leaves and grass.\n");
    ws.pages.create(Shelf::Documents, "", "Planting guide", "Rows of beans.\n");
}

fn root(harness: &Window) -> PathBuf {
    harness.state().shell.ws.root().to_path_buf()
}

#[test]
fn every_choice_counts_at_once_and_is_saved() {
    let dir = fsx::scratch("settings-choices");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), |_| {}), "Appearance");
    click(&mut harness, "Light");
    assert!(!harness.ctx.global_style().visuals.dark_mode);
    assert_eq!(saved(&dir).theme, ThemeChoice::Light);
    assert_eq!(harness.ctx.global_style().animation_time, 0.0);
    click(&mut harness, "Move less");
    assert!(harness.ctx.global_style().animation_time > 0.0);
    click(&mut harness, "Move less");
    click(&mut harness, "Sidebar");
    assert!(harness.query_by_label("New project").is_none());
    click(&mut harness, "Sidebar");
    turn_to(&mut harness, "Calendar and tasks");
    click(&mut harness, "Sunday");
    click(&mut harness, "2:30 pm");
    click(&mut harness, "Day starts: 8 am");
    click(&mut harness, "7 am");
    click(&mut harness, "10 minutes before");
    click(&mut harness, "1 day before");
    turn_to(&mut harness, "Canvas");
    click(&mut harness, "Grid");
    click(&mut harness, "Snap to other objects");
    turn_to(&mut harness, "General");
    click(&mut harness, "Reminders outside the window");
    turn_to(&mut harness, "Agents");
    click(&mut harness, "Let agents in");
    let now = saved(&dir);
    assert_eq!(now, harness.state().shell.config);
    assert!(now.sunday_first && now.twelve_hour && now.sidebar_open && now.reduce_motion);
    assert_eq!((now.day_starts, now.default_reminder), (7, Some(24 * 60)));
    assert!(!now.canvas_grid && !now.canvas_snap);
    assert!(now.system_notifications && now.agents_enabled);
}

#[test]
fn the_size_goes_in_steps_between_its_limits() {
    let dir = fsx::scratch("settings-size");
    let config = Config { zoom: 1.45, ..Config::default() };
    let mut harness = to_settings(open(&dir, SIZE, config, |_| {}), "Appearance");
    harness.get_by_label("145 %");
    click(&mut harness, "Larger");
    harness.get_by_label("150 %");
    click(&mut harness, "Larger");
    click(&mut harness, "Larger");
    assert_eq!(saved(&dir).zoom, 1.6);
    assert_eq!(harness.ctx.zoom_factor(), 1.6);
    for _ in 0..12 {
        click(&mut harness, "Smaller");
    }
    assert_eq!(saved(&dir).zoom, 0.8);
}

#[test]
fn the_frame_of_the_system_takes_the_place_of_our_buttons() {
    let mut harness = at("settings-frame", SIZE, Config::default(), "Appearance");
    harness.get_by_label("Close window");
    click(&mut harness, "Frame of the system");
    assert!(harness.query_by_label("Close window").is_none());
}

#[test]
fn starting_where_one_left_off_is_kept_with_the_workspace() {
    let dir = fsx::scratch("settings-resume");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "General");
    click(&mut harness, "Start where I left off");
    let note = harness.state().shell.ws.pages.iter().next().unwrap().id.clone();
    harness.state_mut().shell.run(Cmd::Go(Route::Page(note.clone())));
    harness.run_steps(4);
    harness.state_mut().shell.ws.save_and_wait().unwrap();
    drop(harness);
    let harness = open(&dir, SIZE, Config::default(), |_| {});
    assert_eq!(harness.state().shell.route, Route::Page(note));
}

#[test]
fn an_empty_folder_becomes_a_workspace_and_the_old_one_opens_again() {
    let dir = fsx::scratch("settings-switch");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "General");
    let first = root(&harness);
    click(&mut harness, "Change");
    harness.get_by_label("What is in the folder");
    let empty = first.with_file_name("empty");
    std::fs::create_dir(&empty).unwrap();
    click_choose(&mut harness, "Another workspace");
    answer(&mut harness, &empty);
    assert_eq!(root(&harness), empty.canonicalize().unwrap());
    assert!(harness.state().shell.ws.pages.is_empty());
    assert_eq!(saved(&dir).workspace, Some(root(&harness)));
    let mut harness = to_settings(harness, "Data");
    click_choose(&mut harness, "Another workspace");
    answer(&mut harness, &first);
    assert_eq!(root(&harness), first);
    assert_eq!(harness.state().shell.ws.pages.len(), 2);
}

fn click_choose(harness: &mut Window, title: &str) {
    let row = harness.get_by_label_contains(&format!("{title}. ")).rect();
    let button = harness.query_all_by_label("Choose").find(|b| row.y_range().contains(b.rect().center().y));
    button.unwrap().click();
    harness.run_steps(4);
}

#[test]
fn a_folder_with_other_files_gets_the_workspace_inside_after_a_question() {
    let dir = fsx::scratch("settings-inside");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), |_| {}), "Data");
    let first = root(&harness);
    let used = first.with_file_name("Papers");
    std::fs::create_dir(&used).unwrap();
    std::fs::write(used.join("letter.txt"), "Dear all").unwrap();
    click_choose(&mut harness, "Another workspace");
    answer(&mut harness, &used);
    shot(&mut harness, "settings-inside");
    click(&mut harness, "Cancel");
    assert_eq!(root(&harness), first);
    click_choose(&mut harness, "Another workspace");
    answer(&mut harness, &used);
    click(&mut harness, "Make it");
    assert_eq!(root(&harness), used.join("Aevora").canonicalize().unwrap());
    let beside: Vec<_> = std::fs::read_dir(&used).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(beside.len(), 2, "{beside:?}");
}

/// Picks a folder for "Another workspace" and says yes to what is asked.
fn pick(harness: &mut Window, folder: &Path, yes: Option<&str>) {
    harness.state_mut().shell.toasts = Default::default();
    click_choose(harness, "Another workspace");
    answer(harness, folder);
    if let Some(yes) = yes {
        click(harness, yes);
    }
}

#[test]
fn the_open_workspace_is_not_opened_again_from_around_or_inside_it() {
    let dir = fsx::scratch("settings-same");
    let used = dir.join("Papers");
    std::fs::create_dir(&used).unwrap();
    std::fs::write(used.join("letter.txt"), "Dear all").unwrap();
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), |_| {}), "Data");
    pick(&mut harness, &used, Some("Make it"));
    let inside = root(&harness);
    let mut harness = to_settings(harness, "Data");
    for folder in [inside.clone(), used.clone(), inside.join("notes"), inside.join("notes/not there")] {
        pick(&mut harness, &folder, None);
        assert!(says(&harness, "This workspace is open already."), "{folder:?}");
        assert_eq!(root(&harness), inside);
    }
    assert!(!inside.join("notes/workspace.json").exists());
}

#[test]
fn a_folder_that_is_not_there_is_made_only_after_a_yes() {
    let dir = fsx::scratch("settings-typo");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), |_| {}), "Data");
    let place = dir.join("Garten");
    pick(&mut harness, &place, Some("Cancel"));
    assert!(!place.exists());
    pick(&mut harness, &place, Some("Make it"));
    assert_eq!(root(&harness), place.canonicalize().unwrap());
}

#[test]
fn a_folder_with_the_marker_of_another_program_is_not_taken_for_a_workspace() {
    let dir = fsx::scratch("settings-foreign");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), |_| {}), "Data");
    let place = dir.join("code");
    std::fs::create_dir(&place).unwrap();
    std::fs::write(place.join("workspace.json"), "{\"version\": 2, \"projects\": {}}").unwrap();
    pick(&mut harness, &place, Some("Make it"));
    assert_eq!(root(&harness), place.join("Aevora").canonicalize().unwrap());
}

#[test]
fn what_is_not_saved_yet_goes_along_when_the_workspace_changes() {
    let dir = fsx::scratch("settings-unsaved");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "Data");
    let first = root(&harness);
    let ws = &mut harness.state_mut().shell.ws;
    let page = ws.pages.iter().next().unwrap().id.clone();
    ws.pages.set_body(&page, "Changed a moment ago\n", core_model::history::Author::You);
    ws.put("Add", Task::new("Not saved yet"));
    harness.state_mut().shell.run(Cmd::Switch(dir.join("second")));
    harness.run_steps(4);
    let mut ws = Workspace::open(&first, Writer::inline()).unwrap();
    assert_eq!(ws.pages.body(&page).as_deref(), Some("Changed a moment ago\n"));
    assert_eq!(ws.tasks.items().len(), 1);
}

#[test]
fn a_workspace_that_cannot_be_saved_stays_open() {
    let dir = fsx::scratch("settings-stays");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), |_| {}), "Data");
    let first = root(&harness);
    std::fs::create_dir_all(first.join("tasks.json/in the way")).unwrap();
    harness.state_mut().shell.ws.put("Add", Task::new("Not lost"));
    harness.state_mut().shell.run(Cmd::Switch(dir.join("second")));
    harness.run_steps(4);
    assert!(says(&harness, "This workspace stays open"));
    assert_eq!(root(&harness), first);
    assert_eq!(harness.state().shell.ws.tasks.items().len(), 1);
}

fn restored(harness: &mut Window, zip: &Path, target: &Path, expect: &str) {
    harness.state_mut().shell.toasts = Default::default();
    click(harness, "Restore");
    answer(harness, zip);
    answer(harness, target);
    wait_for(harness, expect);
}

#[test]
fn a_backup_that_cannot_be_used_is_explained_and_leaves_nothing_behind() {
    let dir = fsx::scratch("settings-bad-backup");
    let good = dir.join("good.zip");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "Data");
    core_model::backup::export(&mut harness.state_mut().shell.ws, &good).unwrap();
    let bytes = std::fs::read(&good).unwrap();
    std::fs::write(dir.join("half.zip"), &bytes[..bytes.len() / 2]).unwrap();
    std::fs::write(dir.join("text.zip"), "Dear all").unwrap();
    let name = b"notes/Compost.md";
    let content = bytes.windows(name.len()).position(|w| w == name).unwrap() + name.len();
    let mut damaged = bytes.clone();
    damaged[content + 74] ^= 0x55;
    std::fs::write(dir.join("damaged.zip"), &damaged).unwrap();
    let target = dir.join("target");
    for (name, expect) in [
        ("half.zip", "not a complete zip file"),
        ("text.zip", "not a complete zip file"),
        ("damaged.zip", "damaged"),
        ("missing.zip", "Could not open"),
    ] {
        restored(&mut harness, &dir.join(name), &target, expect);
        assert!(!target.exists(), "{name}");
    }
    let inside = root(&harness).join("notes/back");
    restored(&mut harness, &good, &inside, "belongs to a workspace");
    assert!(!inside.exists());
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("letter.txt"), "Dear all").unwrap();
    restored(&mut harness, &good, &target, "empty folder");
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 1);
    let texts = harness.state().shell.toasts.texts().join(" ");
    assert!(!texts.contains("os error"), "{texts}");
}

#[test]
fn an_export_to_a_folder_goes_into_the_folder() {
    let dir = fsx::scratch("settings-export-folder");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "Data");
    for name in ["Papers", "old.zip"] {
        let folder = dir.join(name);
        std::fs::create_dir(&folder).unwrap();
        harness.state_mut().shell.toasts = Default::default();
        click(&mut harness, "Export");
        answer(&mut harness, &folder);
        wait_for(&mut harness, "Exported");
        let zip = std::fs::read_dir(&folder).unwrap().flatten().next().unwrap();
        assert!(zip.file_name().to_string_lossy().starts_with("workspace "), "{zip:?}");
    }
    assert!(!dir.join("Papers.zip").exists());
}

#[test]
fn an_export_is_restored_into_an_empty_folder_and_opened() {
    let dir = fsx::scratch("settings-backup");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "Data");
    let first = root(&harness);
    click(&mut harness, "Export");
    answer(&mut harness, &first.with_file_name("copy v1.2"));
    wait_for(&mut harness, "Exported");
    let zip = first.with_file_name("copy v1.2.zip");
    assert!(zip.is_file());
    shot(&mut harness, "settings-exported");

    click(&mut harness, "Restore");
    answer(&mut harness, &zip);
    answer(&mut harness, &first);
    wait_for(&mut harness, "empty folder");
    assert_eq!(harness.state().shell.ws.pages.len(), 2, "a folder in use stays as it is");

    let target = first.with_file_name("back again");
    click(&mut harness, "Restore");
    answer(&mut harness, &zip);
    answer(&mut harness, &target);
    wait_for(&mut harness, "Restored");
    assert_eq!(root(&harness), first);
    harness.run_steps(3);
    click(&mut harness, "Open it");
    assert_eq!(root(&harness), target.canonicalize().unwrap());
    let titles: Vec<_> = harness.state().shell.ws.pages.iter().map(|p| p.title.clone()).collect();
    assert!(titles.contains(&"Compost".to_string()) && titles.contains(&"Planting guide".to_string()));
}

#[test]
fn an_export_replaces_a_file_only_after_a_yes() {
    let dir = fsx::scratch("settings-replace");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "Data");
    let zip = root(&harness).with_file_name("mine.zip");
    std::fs::write(&zip, "something else").unwrap();
    click(&mut harness, "Export");
    answer(&mut harness, &zip);
    click(&mut harness, "Cancel");
    assert_eq!(std::fs::read(&zip).unwrap(), b"something else");
    click(&mut harness, "Export");
    answer(&mut harness, &zip);
    click(&mut harness, "Replace");
    wait_for(&mut harness, "Exported");
    assert!(core_model::backup::check(&zip).is_ok());
}

#[test]
fn an_answer_that_comes_on_another_page_still_counts() {
    let dir = fsx::scratch("settings-late");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "Data");
    let zip = root(&harness).with_file_name("late.zip");
    click(&mut harness, "Export");
    harness.state_mut().shell.run(Cmd::Go(Route::Trash));
    harness.run_steps(3);
    answer(&mut harness, &zip);
    wait_for(&mut harness, "Exported");
    assert_eq!(harness.state().shell.route, Route::Settings(Part::Data));
    assert!(zip.is_file());
}

#[test]
fn notes_come_in_from_files() {
    let dir = fsx::scratch("settings-import");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), |_| {}), "Data");
    let file = root(&harness).with_file_name("Bread.md");
    std::fs::write(&file, "# Bread\n\nFlour and water.\n").unwrap();
    click(&mut harness, "Import: Notes");
    answer(&mut harness, &file);
    let ws = &harness.state().shell.ws;
    assert_eq!(ws.pages.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["Bread"]);
}

fn with_attachments(ws: &mut Workspace) {
    ws.pages.create(Shelf::Notes, "", "Garden", "![The pond](../attachments/pond.png)\n");
    for (name, size) in [("pond.png", 10), ("old plan.png", 3_400_000), ("receipt.pdf", 48_200), ("list.txt", 1)] {
        std::fs::write(ws.attachments().join(name), vec![b'x'; size]).unwrap();
    }
}

#[test]
fn unused_attachments_are_listed_and_deleted_after_a_yes() {
    let dir = fsx::scratch("settings-unused");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_attachments), "Data");
    let folder = harness.state().shell.ws.attachments();
    let there = |name: &str| folder.join(name).exists();
    click(&mut harness, "Look");
    scroll_to(&mut harness, "What is in the folder");
    assert!(harness.query_by_label("pond.png").is_none());
    harness.get_by_label_contains("3 files, 3.3 MB");
    shot(&mut harness, "settings-unused");
    harness.query_all_by_label("Delete this file").next().unwrap().click();
    harness.run_steps(4);
    shot(&mut harness, "settings-delete");
    click(&mut harness, "Cancel");
    assert!(there("list.txt"));
    harness.query_all_by_label("Delete this file").next().unwrap().click();
    harness.run_steps(4);
    click(&mut harness, "Delete");
    assert!(!there("list.txt") && there("old plan.png") && there("receipt.pdf"));
    click(&mut harness, "Delete all");
    click(&mut harness, "Delete");
    assert!(!there("old plan.png") && !there("receipt.pdf") && there("pond.png"));
    harness.get_by_label_contains("Every attachment is in use");
}

#[test]
fn a_file_that_came_into_use_meanwhile_is_not_deleted() {
    let dir = fsx::scratch("settings-used-again");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_attachments), "Data");
    click(&mut harness, "Look");
    let ws = &mut harness.state_mut().shell.ws;
    ws.pages.create(Shelf::Notes, "", "Costs", "[Receipt](../attachments/receipt.pdf)\n");
    let folder = ws.attachments();
    click(&mut harness, "Delete all");
    click(&mut harness, "Delete");
    assert!(folder.join("receipt.pdf").exists());
    assert!(!folder.join("list.txt").exists());
}

#[test]
fn looking_for_changes_always_gets_an_answer() {
    let dir = fsx::scratch("settings-look-now");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "Data");
    harness.state_mut().shell.ws.save_and_wait().unwrap();
    click(&mut harness, "Look now");
    wait_for(&mut harness, "Nothing changed outside the app.");
    std::fs::write(root(&harness).join("notes/From elsewhere.md"), "Hello\n").unwrap();
    click(&mut harness, "Look now");
    wait_for(&mut harness, "A page came in from outside the app.");
    assert_eq!(harness.state().shell.ws.pages.len(), 3);
}

#[test]
fn sample_content_comes_and_goes() {
    let mut harness = at("settings-sample", SIZE, Config::default(), "Data");
    click(&mut harness, "Add");
    assert!(crate::samples::present(&harness.state().shell.ws));
    assert!(says(&harness, "The garden plan is added"));
    click(&mut harness, "Remove");
    assert!(!crate::samples::present(&harness.state().shell.ws));
    assert!(crate::welcome::is_empty(&harness.state().shell.ws));
}

#[test]
fn the_path_is_copied_and_the_folder_is_opened() {
    let mut harness = at("settings-path", SIZE, Config::default(), "Data");
    let path = root(&harness);
    let mut commands = Vec::new();
    for label in ["Copy the path", "Open folder"] {
        harness.get_by_label(label).click();
        for _ in 0..3 {
            harness.step();
            commands.extend(harness.output().platform_output.commands.clone());
        }
    }
    let copied = commands.iter().any(|c| matches!(c, OutputCommand::CopyText(t) if *t == path.display().to_string()));
    let opened =
        commands.iter().any(|c| matches!(c, OutputCommand::OpenUrl(u) if u.url == super::data::file_url(&path)));
    assert!(copied && opened, "{commands:?}");
}

#[test]
fn the_licenses_can_be_read() {
    let mut harness = at("settings-license", SIZE, Config::default(), "About");
    click(&mut harness, "Read the license of Hugeicons");
    harness.get_by_label_contains("Permission is hereby granted, free of charge");
    shot(&mut harness, "settings-license");
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    assert!(harness.query_by_label_contains("Permission is hereby granted, free of charge").is_none());
}

#[test]
fn it_looks_right_in_every_size() {
    let mut harness = at("settings-look", SIZE, Config::default(), "General");
    for page in Part::ALL.map(|part| part.label()) {
        turn_to(&mut harness, page);
        shot(&mut harness, &format!("settings-{}", page.to_lowercase()));
    }
    turn_to(&mut harness, "Data");
    scroll_to(&mut harness, "Marks the folder as a workspace");
    shot(&mut harness, "settings-data-end");
    let light = Config { theme: ThemeChoice::Light, ..Config::default() };
    shot(&mut at("settings-light", SIZE, light, "Data"), "settings-light");
    shot(&mut at("settings-narrow", [480.0, 760.0], Config::default(), "Data"), "settings-narrow");
    let zoomed = Config { zoom: 1.5, ..Config::default() };
    shot(&mut at("settings-zoom", [1600.0, 900.0], zoomed.clone(), "Appearance"), "settings-zoom");
    let mut harness = at("settings-tight", [480.0, 760.0], zoomed, "Appearance");
    assert!(harness.query_by_label("Sidebar").is_none(), "it only comes for a moment in a narrow window");
    for page in ["Appearance", "Calendar and tasks", "Data"] {
        turn_to(&mut harness, page);
        shot(&mut harness, &format!("settings-tight-{}", page.to_lowercase()));
    }
}

#[test]
fn the_pictures_of_the_themes_are_one_choice() {
    let config = Config { theme: ThemeChoice::Dark, ..Config::default() };
    let mut harness = at("settings-themes", [1440.0, 900.0], config, "Appearance");
    let picture = |harness: &Window, name: &str| {
        let node = harness.get_by_role_and_label(Role::RadioButton, name);
        (node.accesskit_node().toggled() == Some(Toggled::True), node.rect())
    };
    assert_eq!(["Like the system", "Light", "Dark"].map(|name| picture(&harness, name).0), [false, false, true]);
    assert_eq!(picture(&harness, "Light").1.width(), 206.0);
    harness.get_by_role_and_label(Role::RadioButton, "Light").focus();
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(picture(&harness, "Light").0 && !picture(&harness, "Dark").0);
    assert!(!harness.ctx.global_style().visuals.dark_mode);
}

#[test]
fn without_a_sidebar_the_parts_are_a_menu() {
    let mut harness = at("settings-nav", [700.0, 480.0], Config::default(), "Data");
    harness.get_by_role_and_label(Role::Button, "Data").click();
    harness.run_steps(4);
    harness.get_by_role_and_label(Role::MenuItem, "Canvas").click();
    harness.run_steps(4);
    assert_eq!(harness.state().shell.route, Route::Settings(Part::Canvas));
}

#[test]
fn the_day_the_second_zone_and_the_rest_are_kept() {
    let dir = fsx::scratch("settings-day");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), |_| {}), "Calendar and tasks");
    click(&mut harness, "Day ends: 18:00");
    click(&mut harness, "10:00");
    assert_eq!(saved(&dir).day_ends, 10);
    click(&mut harness, "Day starts: 08:00");
    click(&mut harness, "12:00");
    assert_eq!((saved(&dir).day_starts, saved(&dir).day_ends), (12, 13), "a day has at least an hour");
    click(&mut harness, "50 min");
    assert_eq!(saved(&dir).rest_after, Some(50));
    click(&mut harness, "Never");
    assert_eq!(saved(&dir).rest_after, None);
    click(&mut harness, "Second time zone: None");
    harness.event(eframe::egui::Event::Text("lisbon".into()));
    harness.run_steps(3);
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    assert_eq!(saved(&dir).second_zone.as_deref(), Some("Europe/Lisbon"));
    click(&mut harness, "No second time zone");
    assert_eq!(saved(&dir).second_zone, None);
}

#[test]
fn rows_text_and_tabs_can_be_chosen() {
    let dir = fsx::scratch("settings-rows");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), |_| {}), "Appearance");
    let before = harness.state().shell.config.show_tabs;
    for label in ["Roomy", "Wide", "Show tabs"] {
        click(&mut harness, label);
    }
    let now = saved(&dir);
    assert_eq!((now.row_height, now.text_wide, now.show_tabs), (RowHeight::Roomy, true, !before));
}

#[test]
fn earlier_versions_are_kept_as_long_as_chosen_and_go_after_a_yes() {
    let dir = fsx::scratch("settings-history");
    let mut harness = to_settings(open(&dir, SIZE, Config::default(), with_pages), "General");
    let pages = &mut harness.state_mut().shell.ws.pages;
    let page = pages.iter().next().unwrap().id.clone();
    pages.set_body(&page, "Quite another text\n", core_model::history::Author::You);
    harness.state_mut().shell.ws.save_and_wait().unwrap();
    assert!(harness.state().shell.ws.pages.history.size() > 0);
    turn_to(&mut harness, "Data");
    click(&mut harness, "1 year");
    assert_eq!(saved(&dir).history_days, 365);
    assert_eq!(harness.state().shell.ws.pages.history.limits.days, 365);
    click(&mut harness, "Empty the history");
    click(&mut harness, "Cancel");
    assert!(harness.state().shell.ws.pages.history.size() > 0);
    click(&mut harness, "Empty the history");
    click(&mut harness, "Empty it");
    assert_eq!(harness.state().shell.ws.pages.history.size(), 0);
    assert_eq!(harness.state_mut().shell.ws.pages.body(&page).as_deref(), Some("Quite another text\n"));
    harness.get_by_label_contains("There are none yet.");
}

#[test]
fn shortcuts_are_found_by_their_words() {
    let mut harness = at("settings-keys", SIZE, Config::default(), "Shortcuts");
    let field = harness.get_by_role_and_label(Role::TextInput, "Find a shortcut");
    field.click();
    harness.run_steps(3);
    harness.event(eframe::egui::Event::Text("zzz".into()));
    harness.run_steps(3);
    harness.get_by_label("No shortcut has these words.");
}

#[test]
#[ignore = "draws pictures to look at"]
fn looks_of_the_settings() {
    for (theme, name) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
        let config = Config { theme, ..Config::default() };
        for page in Part::ALL.map(|part| part.label()) {
            let mut harness = at("settings-looks", [1440.0, 900.0], config.clone(), page);
            shot(&mut harness, &format!("settings-{page}-{name}"));
        }
        for size in [[1180.0, 760.0], [900.0, 700.0], [760.0, 900.0], [480.0, 800.0], [320.0, 240.0]] {
            let mut harness = at("settings-looks", size, config.clone(), "Appearance");
            shot(&mut harness, &format!("settings-{}x{}-{name}", size[0], size[1]));
        }
    }
}
