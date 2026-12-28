//! Every view is used without a mouse, and left alone.

use crate::App;
use crate::route::{AgentPlace, Part, Place, ProjectTab, Route};
use crate::shell::Cmd;
use crate::testing::{app_with, shot};
use core_model::calendar::{Event, When};
use core_model::config::Config;
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::tasks::{Task, TaskView};
use core_model::{Ref, RefKind, Workspace, time};
use eframe::egui;
use egui::accesskit::{Action, Role};
use egui::epaint::Shape;
use egui::{Color32, Key, Modifiers, Rect, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::collections::BTreeSet;

type Window = Harness<'static, App>;

fn filled(ws: &mut Workspace) {
    let garden = ws.put("Add", Project::new("Garden", Tint::Green));
    for title in ["Water the beans", "Order soil"] {
        let mut task = Task::new(title);
        task.due = Some(time::today());
        task.project = Some(garden.clone());
        ws.put("Add", task);
    }
    let day = time::today();
    ws.put("Add", Event::new("Seed swap", When::Day { first: day, last: day }));
    ws.pages.create(Shelf::Notes, "", "Beds", "Along the wall.\n\n[[Nothing yet]]\n");
    ws.pages.create(Shelf::Notes, "", "Seeds", "Beans.\n");
    ws.pages.create(Shelf::Documents, "Plans", "Guide", "# Guide\n\nWhat goes where.\n");
    let gone = ws.pages.create(Shelf::Notes, "", "Compost", "Leaves.\n");
    ws.remove(&[Ref::new(RefKind::Note, gone)]);
}

fn window(name: &str) -> Window {
    let mut window = app_with(name, [1180.0, 900.0], Config::default(), filled);
    window.run_steps(3);
    window
}

fn go(window: &mut Window, route: Route) {
    window.state_mut().shell.run(Cmd::Go(route));
    window.run_steps(5);
    window.ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
    window.run_steps(2);
}

fn views(window: &Window) -> Vec<Route> {
    let mut all = vec![
        Route::Home(None),
        Route::Calendar,
        Route::Tasks(TaskView::Today),
        Route::Tasks(TaskView::Completed),
        Route::Shelf(Shelf::Notes, Place::All),
        Route::Shelf(Shelf::Documents, Place::All),
        Route::Canvases,
        Route::Projects,
        Route::Search,
        Route::Trash,
        Route::Settings(Part::General),
    ];
    all.extend(
        window.state().shell.ws.projects.items().first().map(|p| Route::Project(p.id.clone(), ProjectTab::Overview)),
    );
    all
}

/// The names of what Tab can bring the keyboard to.
fn reachable(window: &Window) -> BTreeSet<String> {
    let nodes = window.root().children_recursive();
    nodes
        .filter(|n| n.accesskit_node().data().supports_action(Action::Focus) && !n.accesskit_node().is_disabled())
        .filter(|n| !n.accesskit_node().is_hidden())
        .map(|n| name_of(&n))
        .collect()
}

fn name_of(node: &egui_kittest::Node<'_>) -> String {
    let node = node.accesskit_node();
    format!("{:?} \"{}\"", node.role(), node.label().or(node.placeholder().map(Into::into)).unwrap_or_default())
}

/// The control with the keyboard and where it is.
fn focused(window: &Window) -> Option<(String, Rect)> {
    let node = window.root().children_recursive().find(|n| n.accesskit_node().is_focused())?;
    window.ctx.memory(|m| m.focused())?;
    Some((name_of(&node), node.rect()))
}

/// Whether a whole line in the accent color is drawn at the edge of `rect`.
fn has_ring(window: &Window, rect: Rect) -> bool {
    let accent = crate::theme::theme().accent;
    let near = rect.expand(6.0);
    fn any(shape: &Shape, hit: &dyn Fn(Color32, Rect) -> bool) -> bool {
        match shape {
            Shape::Vec(all) => all.iter().any(|s| any(s, hit)),
            Shape::Rect(r) => hit(r.stroke.color, shape.visual_bounding_rect()),
            Shape::LineSegment { stroke, points } => hit(stroke.color, Rect::from_two_pos(points[0], points[1])),
            _ => false,
        }
    }
    window.output().shapes.iter().any(|s| {
        let seen = s.clip_rect.expand(0.5);
        any(&s.shape, &|color, line| color == accent && near.contains_rect(line) && seen.contains_rect(line))
    })
}

fn press(window: &mut Window, key: Key) {
    window.key_press(key);
    window.run_steps(3);
}

/// Goes through a view with Tab and notes what cannot be reached or seen.
fn walk(window: &mut Window, place: &str, wrong: &mut BTreeSet<String>) {
    let mut left = reachable(window);
    let mut lost = 0;
    for _ in 0..140 {
        press(window, Key::Tab);
        let Some((name, rect)) = focused(window) else {
            lost += 1;
            continue;
        };
        left.remove(&name);
        if name.ends_with("\"\"") {
            wrong.insert(format!("{place}: {name} at {rect:?} has no name"));
        } else if !name.starts_with("TextInput") && !name.starts_with("Multiline") && !has_ring(window, rect) {
            wrong.insert(format!("{place}: {name} at {rect:?} has no ring"));
        }
        if left.is_empty() {
            break;
        }
    }
    if lost > 1 {
        wrong.insert(format!("{place}: the keyboard was on nothing {lost} times"));
    }
    wrong.extend(left.iter().map(|name| format!("{place}: {name} is never reached")));
}

#[test]
fn tab_reaches_every_control_of_every_view_and_shows_where_it_is() {
    let mut window = window("reach-tab");
    let mut wrong = BTreeSet::new();
    for route in views(&window) {
        go(&mut window, route.clone());
        walk(&mut window, &format!("{route:?}"), &mut wrong);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn tab_reaches_every_control_of_the_details() {
    let mut window = window("reach-inside");
    let mut wrong = BTreeSet::new();
    let ws = &window.state().shell.ws;
    let task = Ref::new(RefKind::Task, ws.tasks.items()[0].id.clone());
    let event = Ref::new(RefKind::Event, ws.events.items()[0].id.clone());
    for target in [task, event] {
        go(&mut window, Route::Projects);
        window.state_mut().shell.open(&target);
        window.run_steps(4);
        walk(&mut window, &format!("{:?}", target.kind), &mut wrong);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Brings the keyboard to a button with Tab.
fn walk_to(window: &mut Window, label: &str) {
    for _ in 0..120 {
        press(window, Key::Tab);
        if focused(window).is_some_and(|(name, _)| name == format!("Button \"{label}\"")) {
            return;
        }
    }
    panic!("{label} is never reached");
}

#[test]
fn a_closed_menu_or_sheet_gives_the_keyboard_back() {
    let mut window = window("reach-back");
    for (route, label) in [
        (Route::Home(None), "New"),
        (Route::Home(None), "Search or run a command"),
        (Route::Calendar, "Calendar options"),
        (Route::Tasks(TaskView::All), "Filter"),
        (Route::Shelf(Shelf::Notes, Place::All), "More"),
        (Route::Trash, "Empty the trash"),
    ] {
        go(&mut window, route.clone());
        walk_to(&mut window, label);
        let before = focused(&window);
        press(&mut window, Key::Enter);
        let ctx = window.ctx.clone();
        let covered = || egui::Popup::is_any_open(&ctx) || ctx.memory(|m| m.top_modal_layer().is_some());
        assert!(covered(), "{label} opens something");
        press(&mut window, Key::Escape);
        window.run_steps(4);
        assert!(!covered(), "Escape closes what {label} opened");
        assert_eq!(focused(&window), before, "{route:?}: {label}");
        assert!(has_ring(&window, before.unwrap().1), "{route:?}: {label} shows where the keyboard is");
    }
}

#[test]
fn details_give_the_keyboard_back_to_their_row() {
    let mut window = window("reach-details");
    go(&mut window, Route::Tasks(TaskView::All));
    let row = |w: &Window| focused(w).is_some_and(|(name, _)| name.contains("Water the beans"));
    while !row(&window) {
        press(&mut window, Key::Tab);
    }
    let before = focused(&window);
    press(&mut window, Key::Enter);
    assert!(window.state().shell.peek.is_some(), "the task is open at the side");
    window.get_by_role_and_label(Role::Button, "Close the inspector").focus();
    window.run_steps(2);
    press(&mut window, Key::Enter);
    window.run_steps(4);
    assert!(window.state().shell.peek.is_none());
    assert_eq!(focused(&window).map(|f| f.0), before.map(|f| f.0));
}

#[test]
fn a_long_place_leaves_the_title_of_an_event() {
    let place = "Rechtsschutzversicherungsgesellschaften und Kraftfahrzeughaftpflichtversicherung";
    let mut window = app_with("reach-place", [900.0, 700.0], Config::default(), |ws| {
        let day = time::add_days(time::today(), 1);
        let mut event = Event::new("Meet the neighbours", When::Day { first: day, last: day });
        event.location = place.into();
        ws.put("Add", event);
    });
    go(&mut window, Route::Home(Some(time::add_days(time::today(), 1))));
    let whole = |shape: &egui::Shape| match shape {
        egui::Shape::Text(text) => text.galley.text() == "Meet the neighbours" && !text.galley.elided,
        _ => false,
    };
    assert!(window.output().shapes.iter().any(|s| whole(&s.shape)), "the title is cut");
}

#[test]
fn long_texts_of_an_event_wrap_like_those_of_a_task() {
    let long = "Donaudampfschifffahrtsgesellschaftskapitän ".repeat(3);
    let title = long.clone();
    let mut window = app_with("reach-wrap", [1180.0, 760.0], Config::default(), move |ws| {
        let day = time::today();
        let mut event = Event::new(title.trim(), When::Day { first: day, last: day });
        event.location = title.trim().into();
        ws.put("Add", event);
    });
    let id = window.state().shell.ws.events.items()[0].id.clone();
    window.state_mut().shell.open(&Ref::new(RefKind::Event, id));
    window.run_steps(4);
    for (name, least) in [("Title", 60.0), ("Place", 50.0)] {
        let rect = window.get_by_role_and_label(Role::TextInput, name).rect();
        assert!(rect.height() >= least, "{name} is {} high", rect.height());
    }
}

#[test]
fn a_message_waits_while_the_keyboard_is_on_it() {
    let mut window = window("reach-message");
    go(&mut window, Route::Shelf(Shelf::Notes, Place::All));
    window.state_mut().shell.toasts.info("Copied.");
    window.run_steps(2);
    window.get_by_role_and_label(Role::Button, "Dismiss").focus();
    // Each step is a quarter of a second.
    let long = 120;
    window.run_steps(long);
    assert!(window.query_by_label("Copied.").is_some(), "it is still there");
    press(&mut window, Key::Enter);
    assert!(window.query_by_label("Copied.").is_none());
    window.state_mut().shell.toasts.info("Copied.");
    window.run_steps(long);
    assert!(window.query_by_label("Copied.").is_none(), "without the keyboard it goes by itself");
}

#[test]
fn a_choice_says_what_it_is_for() {
    let mut window = window("reach-names");
    let ws = &window.state().shell.ws;
    let task = Ref::new(RefKind::Task, ws.tasks.items()[0].id.clone());
    let event = Ref::new(RefKind::Event, ws.events.items()[0].id.clone());
    for (target, names) in
        [(task, ["Date", "Start", "Priority", "Project"]), (event, ["Starts", "Ends", "Repeat", "Project"])]
    {
        window.state_mut().shell.open(&target);
        window.run_steps(4);
        for name in names {
            let part = window.get_by_role_and_label(Role::Group, name);
            assert!(part.query_all_by_role(Role::Button).next().is_some(), "{name} has a button");
        }
    }
}

#[test]
fn long_names_do_not_push_the_details_under_the_page() {
    let long = "Rechtsschutzversicherungsgesellschaften und Kraftfahrzeughaftpflichtversicherung";
    let mut window = app_with("reach-under", [900.0, 700.0], Config::default(), move |ws| {
        let project = ws.put("Add", Project::new(long, Tint::Green));
        let id = ws.pages.create(Shelf::Notes, "", long, &format!("# {long}\n\n[[{long} zwei]]\n"));
        ws.pages.edit(&id, |page| page.project = Some(project));
        ws.pages.create(Shelf::Notes, "", &format!("{long} zwei"), &format!("[[{long}]]\n"));
    });
    let page = window.state().shell.ws.pages.iter().find(|p| p.project.is_some()).unwrap().id.clone();
    go(&mut window, Route::Page(page));
    window.state_mut().shell.run(Cmd::ToggleInspector);
    window.run_steps(8);
    let button = window.get_by_role_and_label(Role::Button, "Inspector").rect();
    let details = window.query_all_by_label("About").next().unwrap().rect();
    assert!(details.min.x > button.max.x, "{details:?} is under {button:?}");
}

#[test]
fn a_thing_without_a_title_has_a_name_in_the_palette() {
    let mut window = window("reach-unnamed");
    window.state_mut().shell.run(Cmd::NewProject);
    window.run_steps(4);
    window.state_mut().shell.run(Cmd::Palette);
    window.run_steps(4);
    let shown = window.query_all_by_role(Role::ListBoxOption);
    let nameless = shown.filter(|n| n.accesskit_node().label().is_none_or(|l| l.is_empty()));
    assert_eq!(nameless.count(), 0);
}

#[test]
fn a_sheet_fits_into_the_smallest_window() {
    let size = vec2(320.0, 240.0);
    let mut window = app_with("reach-small", size.into(), Config::default(), filled);
    for cmd in [Cmd::Palette, Cmd::Capture, Cmd::Shortcuts] {
        let name = format!("{cmd:?}");
        window.state_mut().shell.run(cmd);
        window.run_steps(6);
        shot(&mut window, &format!("small-{}", name.to_lowercase()));
        for node in window.query_all_by(|n| n.label().is_some()) {
            let rect = node.rect();
            assert!(rect.min.x >= 0.0 && rect.max.x <= size.x, "{name}: {} at {rect:?}", name_of(&node));
        }
        for _ in 0..6 {
            press(&mut window, Key::Tab);
            window.run_steps(2);
            let (control, rect) = focused(&window).unwrap();
            assert!(rect.min.y >= 0.0 && rect.max.y <= size.y, "{name}: {control} at {rect:?}");
            assert!(control.contains("TextInput") || has_ring(&window, rect), "{name}: {control} has no ring");
        }
        press(&mut window, Key::Escape);
        window.run_steps(6);
    }
}

#[test]
fn a_page_is_chosen_without_a_mouse() {
    let mut window = window("reach-choose");
    go(&mut window, Route::Shelf(Shelf::Notes, Place::All));
    while focused(&window).is_none_or(|(name, _)| !name.starts_with("CheckBox")) {
        press(&mut window, Key::Tab);
    }
    press(&mut window, Key::Space);
    assert!(window.query_by_label("1 selected").is_some());
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    assert!(window.query_by_label("1 selected").is_none());
}

/// What stands in the bar over the page, from left to right.
fn in_bar(window: &Window) -> Vec<(String, Rect)> {
    let part = |role| matches!(role, Role::Button | Role::Label | Role::RadioButton | Role::Tab | Role::Link);
    let mut all: Vec<_> = window
        .root()
        .children_recursive()
        .filter(|n| part(n.accesskit_node().role()) && n.accesskit_node().bounding_box().is_some())
        .map(|n| (name_of(&n), n.rect()))
        .filter(|(_, rect)| rect.max.y <= 84.0 && rect.width() > 0.0)
        .collect();
    all.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
    all
}

#[test]
fn nothing_in_a_bar_lies_on_something_else_at_any_width() {
    let mut window = window("reach-narrow");
    let mut wrong = Vec::new();
    let page = window.state().shell.ws.pages.iter().next().map(|p| Route::Page(p.id.clone()));
    // The gallery of canvases has a bar of its own.
    let views: Vec<_> = views(&window).into_iter().filter(|r| *r != Route::Canvases).chain(page).collect();
    for width in [320.0, 400.0, 480.0, 600.0, 700.0, 900.0, 1180.0] {
        window.set_size(vec2(width, 640.0));
        for route in &views {
            go(&mut window, route.clone());
            let bar = in_bar(&window);
            for (i, (name, rect)) in bar.iter().enumerate() {
                let hit = bar[i + 1..].iter().find(|(_, other)| other.shrink(1.0).intersects(rect.shrink(1.0)));
                // The cross of a tab is in it.
                let hit = hit.filter(|(other, _)| !(name.starts_with("Tab") && other.contains("\"Close ")));
                wrong.extend(hit.map(|(other, _)| format!("{width} {route:?}: {name} and {other}")));
                if rect.max.x > width + 0.5 {
                    wrong.push(format!("{width} {route:?}: {name} ends outside the window"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_buttons_of_a_page_and_a_canvas_stand_in_one_order() {
    let mut window = window("reach-order");
    let page = window.state().shell.ws.pages.iter().next().unwrap().id.clone();
    window.state_mut().shell.run(Cmd::NewCanvas);
    window.run_steps(4);
    let canvas = window.state().shell.route.clone();
    let places = [Route::Page(page), canvas].map(|route| {
        go(&mut window, route);
        let all: Vec<_> = in_bar(&window).into_iter().filter(|(_, rect)| rect.min.y > 40.0).collect();
        let at = all.iter().position(|(name, _)| name.contains("Inspector")).expect("the button of the inspector");
        let near = [&all[at - 1], &all[at], &all[at + 1]];
        assert!(near[0].0.contains("Find") || near[0].0.contains("Search"), "{near:?}");
        assert!(near[2].0.contains("More"), "{near:?}");
        near.map(|(_, rect)| rect.min.x)
    });
    assert_eq!(places[0], places[1]);
}

fn top(window: &mut Window, route: &Route, name: &str) -> f32 {
    go(window, route.clone());
    let high = |n: &egui_kittest::Node<'_>| n.accesskit_node().role() == Role::Label && n.rect().height() > 28.0;
    window.get_all_by_label(name).find(high).unwrap_or_else(|| panic!("no title {name}")).rect().min.y
}

#[test]
fn large_titles_begin_at_one_height() {
    let mut window = window("reach-titles");
    let mut tops = |titles: &[(Route, &str)]| {
        let tops: Vec<f32> = titles.iter().map(|(route, name)| top(&mut window, route, name)).collect();
        assert!(tops.iter().all(|top| (top - tops[0]).abs() < 0.5), "{tops:?}");
    };
    tops(&[
        (Route::Shelf(Shelf::Notes, Place::All), "Notes"),
        (Route::Shelf(Shelf::Documents, Place::All), "Documents"),
        (Route::Canvases, "Canvases"),
        (Route::Projects, "Projects"),
        (Route::Tasks(TaskView::All), "All tasks"),
        (Route::Trash, "Trash"),
    ]);
    tops(&[(Route::Settings(Part::General), "General"), (Route::Agents(AgentPlace::Connect), "Connect a program")]);
}
#[test]
fn arrows_move_the_edge_of_the_sidebar() {
    let mut window = window("reach-edge");
    go(&mut window, Route::Home(None));
    let edge = |w: &Window| focused(w).is_some_and(|(name, _)| name.contains("Resize panel"));
    for _ in 0..60 {
        if edge(&window) {
            break;
        }
        press(&mut window, Key::Tab);
    }
    assert!(edge(&window));
    let before = window.state().shell.config.sidebar_width;
    press(&mut window, Key::ArrowRight);
    press(&mut window, Key::ArrowRight);
    window.run_steps(3);
    assert_eq!(window.state().shell.config.sidebar_width, before + 32.0);
    press(&mut window, Key::ArrowLeft);
    window.run_steps(3);
    assert_eq!(window.state().shell.config.sidebar_width, before + 16.0);
    assert!(edge(&window), "the keyboard stays on the edge");
}

#[test]
fn nothing_is_drawn_again_while_a_view_rests() {
    let mut window = window("reach-rest");
    window.state_mut().shell.config.reduce_motion = false;
    window.state_mut().shell.restyle = true;
    for route in views(&window) {
        go(&mut window, route.clone());
        window.run_steps(60);
        std::thread::sleep(std::time::Duration::from_millis(1700));
        window.run_steps(10);
        for _ in 0..20 {
            window.step();
            let delay = window.output().viewport_output.values().map(|v| v.repaint_delay).min().unwrap();
            assert!(delay.as_secs_f32() > 0.9, "{route:?} wants to be drawn again after {delay:?}");
        }
    }
}

#[test]
fn the_word_saved_takes_no_room_and_moves_nothing() {
    let mut window = window("reach-saved");
    go(&mut window, Route::Shelf(Shelf::Notes, Place::All));
    window.set_size(vec2(1180.0, 760.0));
    let places = |w: &Window| {
        let of = |label| {
            w.get_all_by_role_and_label(Role::Button, label)
                .map(|n| n.rect())
                .max_by(|a, b| a.min.x.total_cmp(&b.min.x))
        };
        let of = |label| of(label).unwrap();
        (of("New note"), of("Close window"), of("Hide the sidebar"))
    };
    window.run_steps(3);
    let before = places(&window);
    assert!(before.1.min.x - before.0.max.x < 90.0, "there is a hole between {:?} and {:?}", before.0, before.1);
    window.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Paths", "");
    let mut said = false;
    for _ in 0..40 {
        window.step();
        said |= window.query_by_label("Saved").is_some();
        assert_eq!(places(&window), before);
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(said, "it was saved in that time");
}

#[test]
fn looking_at_something_is_not_called_saved() {
    let mut window = window("reach-looking");
    let wait = |window: &mut Window| {
        let mut said = false;
        for _ in 0..90 {
            window.step();
            said |= window.query_by_label("Saved").is_some();
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        said
    };
    wait(&mut window);
    let project = window.state().shell.ws.projects.items()[0].id.clone();
    window.state_mut().shell.open(&Ref::new(RefKind::Project, project));
    assert!(!wait(&mut window));
    assert!(!window.state().shell.ws.has_unsaved(), "what was opened is remembered");
}

#[test]
fn escape_leaves_every_sheet_that_a_key_opens() {
    let mut window = window("reach-sheets");
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    for (modifiers, key) in [
        (Modifiers::COMMAND, Key::K),
        (Modifiers::COMMAND, Key::Slash),
        (shift, Key::Space),
        (shift, Key::P),
        (Modifiers::COMMAND, Key::E),
    ] {
        go(&mut window, Route::Home(None));
        let before = window.state().shell.route.clone();
        window.key_press_modifiers(modifiers, key);
        window.run_steps(4);
        let opened = |w: &Window| {
            let modal = w.ctx.memory(|m| m.top_modal_layer().is_some());
            modal || w.state().shell.peek.is_some() || w.state().shell.route != before
        };
        assert!(opened(&window), "{key:?} opens something");
        for _ in 0..3 {
            press(&mut window, Key::Escape);
        }
        assert!(window.ctx.memory(|m| m.top_modal_layer().is_none()), "{key:?} can be left");
        assert!(!egui::Popup::is_any_open(&window.ctx), "{key:?} leaves no menu behind");
    }
}

/// How soon the window wants to be drawn again, in seconds.
fn delay(window: &Window) -> f32 {
    window.output().viewport_output.values().map(|v| v.repaint_delay.as_secs_f32()).fold(f32::MAX, f32::min)
}

#[test]
fn keys_do_the_same_in_every_view() {
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let sheet = |w: &Window| w.ctx.memory(|m| m.top_modal_layer().is_some());
    let mut window = window("reach-keys");
    for route in views(&window) {
        go(&mut window, route.clone());
        for (modifiers, key) in [(Modifiers::COMMAND, Key::K), (Modifiers::COMMAND, Key::Slash), (shift, Key::Space)] {
            assert!(!sheet(&window), "{route:?}");
            window.key_press_modifiers(modifiers, key);
            window.run_steps(4);
            assert!(sheet(&window), "{key:?} opens nothing on {route:?}");
            press(&mut window, Key::Escape);
            press(&mut window, Key::Escape);
        }
        let before = window.state().shell.config.sidebar_open;
        for shown in [!before, before] {
            window.key_press_modifiers(Modifiers::COMMAND, Key::Backslash);
            window.run_steps(4);
            assert_eq!(window.state().shell.config.sidebar_open, shown, "{route:?}");
        }
        for (key, there) in
            [(Key::Num1, Route::Home(None)), (Key::Comma, Route::Settings(Part::General)), (Key::Num2, Route::Calendar)]
        {
            window.key_press_modifiers(Modifiers::COMMAND, key);
            window.run_steps(4);
            assert_eq!(window.state().shell.route, there, "{key:?} on {route:?}");
        }
        for _ in 0..3 {
            window.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
            window.run_steps(4);
        }
        assert_eq!(window.state().shell.route, route);
        for (modifiers, key) in [(Modifiers::COMMAND, Key::N), (shift, Key::N), (shift, Key::C)] {
            window.key_press_modifiers(modifiers, key);
            window.run_steps(4);
            let now = &window.state().shell.route;
            assert!(matches!(now, Route::Page(_) | Route::Canvas(_)), "{key:?} on {route:?} leads to {now:?}");
            go(&mut window, route.clone());
        }
    }
}

#[test]
fn nothing_is_drawn_again_while_something_is_open() {
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let mut window = window("reach-open-rest");
    let rests = |window: &mut Window, what: &str| {
        window.run_steps(60);
        std::thread::sleep(std::time::Duration::from_millis(2500));
        window.run_steps(20);
        window.step();
        // A cursor that blinks in a field is drawn twice a second.
        let least = if window.ctx.memory(|m| m.focused().is_some()) { 0.2 } else { 0.9 };
        assert!(delay(window) >= least, "{what} wants to be drawn again after {}", delay(window));
    };
    for (modifiers, key) in
        [(Modifiers::COMMAND, Key::K), (Modifiers::COMMAND, Key::Slash), (shift, Key::Space), (shift, Key::P)]
    {
        go(&mut window, Route::Home(None));
        window.key_press_modifiers(modifiers, key);
        rests(&mut window, &format!("{key:?}"));
        press(&mut window, Key::Escape);
        press(&mut window, Key::Escape);
    }
    let shell = &window.state().shell;
    let task = Ref::new(RefKind::Task, shell.ws.tasks.items()[0].id.clone());
    let event = Ref::new(RefKind::Event, shell.ws.events.items()[0].id.clone());
    for target in [task, event] {
        go(&mut window, Route::Tasks(TaskView::Today));
        window.state_mut().shell.run(Cmd::Open(target.clone()));
        rests(&mut window, &format!("{:?}", target.kind));
    }
}

#[test]
fn without_motion_a_view_rests_at_once() {
    let mut window = window("reach-still");
    assert!(window.state().shell.config.reduce_motion);
    for route in views(&window) {
        window.state_mut().shell.run(Cmd::Go(route.clone()));
        window.run_steps(12);
        // What changed is saved a moment later, which is no motion.
        window.state_mut().shell.ws.save_and_wait().unwrap();
        window.step();
        assert!(delay(&window) >= 0.2, "{route:?} moves for {}", delay(&window));
    }
}

#[test]
fn tab_reaches_every_control_of_every_case() {
    let mut wrong = BTreeSet::new();
    for case in crate::views::cases::all().into_iter().filter(|case| case.reach) {
        let name = format!("reach-case-{}", case.name);
        let mut window = app_with(&name, [1180.0, 900.0], Config::default(), |ws| {
            crate::samples::add(ws);
        });
        window.run_steps(3);
        let route = (case.route)(&window.state().shell);
        go(&mut window, route);
        (case.act)(&mut window);
        window.run_steps(3);
        walk(&mut window, case.name, &mut wrong);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn f6_goes_through_the_parts_of_the_window() {
    let mut window = window("reach-parts");
    go(&mut window, Route::Tasks(TaskView::Today));
    let task = window.state().shell.ws.tasks.items()[0].id.clone();
    window.state_mut().shell.open(&Ref::new(RefKind::Task, task));
    window.run_steps(4);
    let part = |rect: Rect| match rect.center() {
        at if at.x < 52.0 => "rail",
        at if at.x < 292.0 => "sidebar",
        at if at.y < 40.0 => "strip",
        at if at.x > 1180.0 - 370.0 => "panel",
        at if at.y < 84.0 => "bar",
        _ => "page",
    };
    window.ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
    let mut seen = Vec::new();
    for _ in 0..6 {
        press(&mut window, Key::F6);
        let (_, rect) = focused(&window).expect("a part has the keyboard");
        seen.push(part(rect));
    }
    assert_eq!(seen, ["panel", "strip", "rail", "sidebar", "bar", "page"]);
    window.key_press_modifiers(Modifiers::SHIFT, Key::F6);
    window.run_steps(3);
    assert_eq!(focused(&window).map(|(_, rect)| part(rect)), Some("bar"));
}
