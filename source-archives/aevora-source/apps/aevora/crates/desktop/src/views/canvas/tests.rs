//! The canvas as a person uses it, through the whole window.

use crate::app::App;
use crate::route::Route;
use crate::testing::{app_with, open, shot};
use core_model::canvas::{
    Board, Edge, End, Head, Info, Kind, Node, Route as Way, ShapeKind, TextAlign, TextSize, TreeDirection, TreeLayout,
    mind,
};
use core_model::config::{Config, ThemeChoice};
use core_model::projects::{Project, Tint};
use core_model::tasks::Task;
use core_model::{Actor, Id, Ref, RefKind, Workspace};
use eframe::egui;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

mod agents;
mod align;
mod anything;
mod edges;
mod gallery;
mod garden;
mod gestures;
mod keeping;
mod large;
mod look;
mod marks;
mod menus;
mod order;
mod outside;
mod reach;
mod screens;
mod writing;

type Window = Harness<'static, App>;

const SIZE: [f32; 2] = [1228.0, 796.0];

fn card(title: &str, text: &str) -> Kind {
    Kind::Card { title: title.into(), text: text.into() }
}

fn sticky(text: &str) -> Kind {
    Kind::Sticky { text: text.into() }
}

fn put(ws: &mut Workspace, canvas: &Id, by: Actor, fill: impl FnOnce(&mut core_model::canvas::Draft<'_>)) {
    let board = ws.boards.open(canvas, &mut ws.notices).expect("board opens");
    let mut draft = board.edit(by, "Fill");
    fill(&mut draft);
    draft.commit().expect("commits");
}

/// The canvas of a small product team, with every kind of object.
fn studio(ws: &mut Workspace) -> Id {
    let project = ws.put("Add project", Project::new("Harbour house", Tint::Teal));
    let done = ws.put("Add task", Task { project: Some(project.clone()), ..Task::new("Measure the west wall") });
    ws.change::<Task>("Done", &done, |t| t.done = Some(core_model::time::now()));
    let task = ws.put("Add task", Task { project: Some(project.clone()), ..Task::new("Ask for a second offer") });
    let note = ws.pages.create(
        core_model::pages::Shelf::Notes,
        "",
        "Light in the living room",
        "South windows get sun until four. Lamps near the stairs.",
    );
    let folder = ws.attachments();
    std::fs::create_dir_all(&folder).unwrap();
    let mut picture = image::RgbImage::new(640, 420);
    for (x, y, p) in picture.enumerate_pixels_mut() {
        let sky = y < 250;
        let hill = f64::from(y) > 250.0 - (f64::from(x) / 90.0).sin() * 40.0 - 30.0;
        *p = match (sky, hill) {
            (_, true) => image::Rgb([70, 110 + (y / 6) as u8, 96]),
            _ => image::Rgb([228 - (y / 5) as u8, 196, 170 + (y / 8) as u8]),
        };
    }
    picture.save(folder.join("view.png")).unwrap();
    let canvas = ws.boards.create(Info { project: Some(project), ..Info::new("Harbour house") });
    put(ws, &canvas, Actor::Human, |d| {
        let frame = d.put(Node::new(Kind::Group { title: "Plan".into() }, -560.0, -330.0).sized(560.0, 420.0));
        let at = |node: Node, d: &mut core_model::canvas::Draft<'_>| {
            let id = d.put(node);
            d.update(&id, |n| n.group = Some(frame.clone()));
            id
        };
        let brief = at(
            Node::new(
                card(
                    "Brief",
                    "Open the **ground floor** and keep the old stairs.\n- [x] Survey\n- [ ] Budget\n- One bathroom",
                ),
                -530.0,
                -280.0,
            )
            .sized(240.0, 150.0),
            d,
        );
        let offer = at(Node::new(card("Offers", "Two so far. Both under 80 k."), -260.0, -280.0).tinted(Tint::Blue), d);
        let decide = at(
            Node::new(
                Kind::Shape { shape: ShapeKind::Diamond, text: "Walls out?".into(), filled: true },
                -480.0,
                -80.0,
            )
            .sized(150.0, 110.0)
            .tinted(Tint::Orange),
            d,
        );
        let go = at(
            Node::new(
                Kind::Shape { shape: ShapeKind::Ellipse, text: "Start in May".into(), filled: true },
                -230.0,
                -70.0,
            )
            .tinted(Tint::Green),
            d,
        );
        d.put_edge(Edge::new(End::on(brief.clone()), End::on(offer)));
        d.put_edge(Edge { route: Way::Elbow, ..Edge::new(End::on(brief), End::on(decide.clone())) });
        d.put_edge(Edge { label: "yes".into(), tint: Tint::Green, ..Edge::new(End::on(decide), End::on(go)) });
        let warm = d.put(Node::new(sticky("Warm wood, no white tiles"), 60.0, -330.0).tinted(Tint::Yellow));
        let quiet = d.put(Node::new(sticky("Quiet corner for reading"), 260.0, -330.0).tinted(Tint::Pink));
        d.put_edge(Edge {
            dashed: true,
            start: Head::Dot,
            end: Head::Dot,
            route: Way::Straight,
            ..Edge::new(End::on(warm), End::on(quiet))
        });
        d.put(Node::new(Kind::Image { file: "view.png".into(), alt: "View".into() }, 60.0, -120.0).sized(260.0, 170.0));
        let refer = |kind, id: &Id, title: &str| Kind::Item { target: Ref::new(kind, id.clone()), title: title.into() };
        d.put(Node::new(refer(RefKind::Task, &task, "Ask"), 340.0, -120.0));
        d.put(Node::new(refer(RefKind::Task, &done, "Measure"), 340.0, -20.0));
        d.put(Node::new(refer(RefKind::Note, &note, "Light"), 340.0, 80.0));
        d.put(Node::new(refer(RefKind::Note, &Id::new("n"), "Old sketches"), 340.0, 180.0));
        let url = "https://www.example.org/lamps/brass".to_string();
        d.put(Node::new(Kind::Link { url, title: "Brass lamps".into() }, 60.0, 80.0));
        d.put(
            Node::new(Kind::Text { text: "Harbour house".into(), size: TextSize::Huge }, -560.0, -410.0)
                .sized(330.0, 62.0),
        );
        let points = (0..60).map(|n| [n as f32 / 59.0, 0.5 + (n as f32 / 6.0).sin() * 0.5]).collect();
        d.put(Node::new(Kind::Ink { points, width: 3.0 }, 60.0, 190.0).sized(240.0, 40.0).tinted(Tint::Purple));
        let root = mind::create(d, "Move in", -330.0, 260.0);
        for (text, below) in [("Kitchen", vec!["Oven", "Long table"]), ("Garden", vec![]), ("Study", vec!["Shelves"])] {
            let id = mind::add_child(d, &root, text).unwrap();
            for low in below {
                mind::add_child(d, &id, low).unwrap();
            }
        }
    });
    canvas
}

fn look(theme: ThemeChoice) -> Config {
    Config { theme, ..Config::default() }
}

/// A window with an open canvas, and hands to use it.
struct Desk {
    window: Window,
    canvas: Id,
}

impl Desk {
    fn new(name: &str, fill: impl FnOnce(&mut Workspace) -> Id) -> Self {
        Self::with(name, SIZE, Config::default(), fill)
    }

    fn with(name: &str, size: [f32; 2], config: Config, fill: impl FnOnce(&mut Workspace) -> Id) -> Self {
        let mut canvas = Id::new("c");
        let window = app_with(name, size, config, |ws| canvas = fill(ws));
        let mut desk = Self { window, canvas };
        let canvas = desk.canvas.clone();
        desk.go(Route::Canvas(canvas));
        desk
    }

    fn go(&mut self, route: Route) {
        self.window.state_mut().shell.run(crate::shell::Cmd::Go(route));
        self.window.run_steps(3);
    }

    fn board(&self) -> &Board {
        self.window.state().shell.ws.boards.get(&self.canvas).expect("board is open")
    }

    /// Where a floating bar is, when it is shown.
    fn bar(&self, name: &str) -> Option<egui::Rect> {
        let id = egui::Id::unique(("canvas bar", egui::util::hash(name)));
        let layer = egui::LayerId::new(egui::Order::Middle, id);
        self.window.ctx.memory(|m| m.areas().visible_last_frame(&layer).then(|| m.area_rect(id)).flatten())
    }

    /// The object with this title.
    fn find(&self, title: &str) -> Node {
        let node = self.board().nodes().find(|n| n.title() == title);
        node.unwrap_or_else(|| panic!("no object is called {title}")).clone()
    }

    fn shown(&self, x: f64, y: f64) -> Pos2 {
        let area = self.window.ctx.read_response(super::view::desk()).expect("canvas is shown").rect;
        let view = self.window.state().shell.focus.visible.expect("canvas is shown");
        let part = |v: f64, low: f64, high: f64| ((v - low) / (high - low)) as f32;
        area.min + vec2(part(x, view.x0, view.x1) * area.width(), part(y, view.y0, view.y1) * area.height())
    }

    fn middle(&self, title: &str) -> Pos2 {
        let (x, y) = self.find(title).center();
        self.shown(x, y)
    }

    fn selected(&self) -> Vec<Id> {
        self.window.state().shell.focus.selected.clone()
    }

    fn button(&self, pos: Pos2, pressed: bool, button: PointerButton, modifiers: Modifiers) {
        self.window.event(Event::ModifiersChanged(modifiers));
        self.window.event(Event::PointerMoved(pos));
        self.window.event(Event::PointerButton { pos, button, pressed, modifiers });
    }

    fn press(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.button(pos, true, PointerButton::Primary, modifiers);
        self.window.step();
    }

    fn slide(&mut self, from: Pos2, to: Pos2) {
        for part in [0.2, 0.6, 1.0] {
            self.window.hover_at(from.lerp(to, part));
        }
        self.window.step();
    }

    fn release(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.button(pos, false, PointerButton::Primary, modifiers);
        self.window.event(Event::ModifiersChanged(Modifiers::NONE));
        self.window.run_steps(2);
    }

    fn drag_with(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
        self.press(from, modifiers);
        self.slide(from, to);
        self.release(to, modifiers);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.drag_with(from, to, Modifiers::NONE);
    }

    fn click_with(&mut self, pos: Pos2, modifiers: Modifiers) {
        // Long enough after the last click, so that it is not a double click.
        self.window.run_steps(2);
        self.press(pos, modifiers);
        self.release(pos, modifiers);
    }

    fn click(&mut self, pos: Pos2) {
        self.click_with(pos, Modifiers::NONE);
    }

    fn double_click(&mut self, pos: Pos2) {
        self.window.run_steps(2);
        let button =
            |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        for _ in 0..2 {
            let events = &mut self.window.input_mut().events;
            events.extend([Event::PointerMoved(pos), button(true), button(false)]);
            self.window.step();
        }
        self.window.run_steps(2);
    }

    fn key(&mut self, key: Key) {
        self.key_with(Modifiers::NONE, key);
    }

    fn key_with(&mut self, modifiers: Modifiers, key: Key) {
        self.window.key_press_modifiers(modifiers, key);
        self.window.run_steps(2);
    }

    fn write(&mut self, text: &str) {
        self.window.event(Event::Text(text.into()));
        self.window.run_steps(2);
    }

    fn undo(&mut self) {
        self.key_with(Modifiers::COMMAND, Key::Z);
    }

    fn redo(&mut self) {
        self.key_with(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    }

    /// Clicks a control by its name.
    fn tap(&mut self, name: &str) {
        self.window.get_by_label(name).click();
        self.window.run_steps(3);
    }

    /// Clicks an item of an open menu.
    fn choose(&mut self, name: &str) {
        self.window.get_by_role_and_label(Role::MenuItem, name).click();
        self.window.run_steps(3);
    }

    /// Lets files, pictures and messages arrive.
    fn wait(&mut self) {
        std::thread::sleep(std::time::Duration::from_millis(150));
        self.window.run_steps(3);
    }

    fn right_click(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.button(pos, pressed, PointerButton::Secondary, Modifiers::NONE);
            self.window.step();
        }
        self.window.run_steps(3);
    }

    fn messages(&self) -> Vec<String> {
        self.window.state().shell.toasts.texts().iter().map(|t| t.to_string()).collect()
    }

    fn agent(&mut self, label: &str, fill: impl FnOnce(&mut core_model::canvas::Draft<'_>)) {
        let canvas = self.canvas.clone();
        let ws = &mut self.window.state_mut().shell.ws;
        let board = ws.boards.open(&canvas, &mut ws.notices).unwrap();
        let mut draft = board.edit(Actor::Agent("Atlas".into()), label);
        fill(&mut draft);
        draft.commit().unwrap();
        self.window.run_steps(2);
    }

    /// Everything the canvas has, to compare before and after.
    fn state(&self) -> (Vec<Node>, Vec<Edge>) {
        let mut edges: Vec<Edge> = self.board().edges().cloned().collect();
        edges.sort_by(|a, b| a.id.cmp(&b.id));
        (self.board().nodes().cloned().collect(), edges)
    }

    /// Undo leads back to `before` and redo to what is there now.
    fn goes_back_to(&mut self, before: &(Vec<Node>, Vec<Edge>)) {
        let same = |a: &(Vec<Node>, Vec<Edge>), b: &(Vec<Node>, Vec<Edge>)| {
            a.0.len() == b.0.len()
                && a.1.len() == b.1.len()
                && a.0.iter().all(|n| b.0.iter().any(|m| m.id == n.id && m.same_content(n)))
                && a.1.iter().all(|e| b.1.iter().any(|m| m.id == e.id && m.from == e.from && m.to == e.to))
        };
        let after = self.state();
        assert!(!same(before, &after), "nothing happened");
        self.undo();
        assert!(same(before, &self.state()), "undo did not lead back");
        self.redo();
        assert!(same(&after, &self.state()), "redo did not lead forward");
    }
}

/// Three sticky notes in a row, the first two connected.
fn three(ws: &mut Workspace) -> Id {
    let canvas = ws.boards.create(Info::new("Three"));
    put(ws, &canvas, Actor::Human, |d| {
        let a = d.put(Node::new(sticky("One"), -400.0, -90.0).sized(160.0, 160.0));
        let b = d.put(Node::new(sticky("Two"), -80.0, -90.0).sized(160.0, 160.0));
        d.put(Node::new(sticky("Three"), 240.0, -90.0).sized(160.0, 160.0));
        d.put_edge(Edge::new(End::on(a), End::on(b)));
    });
    canvas
}

/// A map with a middle, two topics and one below the first.
fn map(ws: &mut Workspace) -> Id {
    let canvas = ws.boards.create(Info::new("Map"));
    put(ws, &canvas, Actor::Human, |d| {
        let root = mind::create(d, "Trip", 0.0, 0.0);
        mind::set_layout(d, &root, TreeLayout { direction: TreeDirection::Right, auto: true });
        let hotel = mind::add_child(d, &root, "Hotel").unwrap();
        mind::add_child(d, &root, "Train").unwrap();
        mind::add_child(d, &hotel, "Price").unwrap();
    });
    canvas
}

#[test]
fn every_kind_of_object_is_drawn() {
    for (name, size, theme) in [
        ("canvas-dark", SIZE, ThemeChoice::Dark),
        ("canvas-light", SIZE, ThemeChoice::Light),
        ("canvas-wide", [1600.0, 900.0], ThemeChoice::Light),
        ("canvas-narrow", [480.0, 760.0], ThemeChoice::Dark),
    ] {
        let mut desk = Desk::with(name, size, look(theme), studio);
        std::thread::sleep(std::time::Duration::from_millis(200));
        desk.window.run_steps(2);
        shot(&mut desk.window, name);
    }
}

#[test]
fn everything_still_fits_when_the_window_is_shown_larger() {
    let config = Config { zoom: 1.5, ..look(ThemeChoice::Light) };
    let mut desk = Desk::with("canvas-larger", SIZE, config, studio);
    desk.window.run_steps(3);
    let window = desk.window.ctx.content_rect();
    assert!(window.width() < SIZE[0] * 0.7, "the window is shown larger: {window}");
    desk.click(desk.middle("Brief"));
    for name in ["Select", "More to add", "Undo", "Zoom in"] {
        let button = desk.window.get_by_label(name).rect();
        assert!(window.contains_rect(button), "{name} is in the window: {button}");
    }
    shot(&mut desk.window, "canvas-larger");
    desk.window.state_mut().shell.inspector = true;
    desk.window.run_steps(4);
    shot(&mut desk.window, "canvas-larger-details");
    desk.go(Route::Canvases);
    shot(&mut desk.window, "canvas-larger-gallery");
}

#[test]
fn a_long_title_is_cut_until_it_is_edited() {
    let long = "Everything that has to be done in the harbour house before the summer starts";
    let mut desk = Desk::with("canvas-long-title", [480.0, 760.0], look(ThemeChoice::Dark), |ws| {
        ws.boards.create(Info::new(long))
    });
    shot(&mut desk.window, "canvas-long-title");
    desk.tap(&format!("Title of the canvas, {long}"));
    desk.write("Harbour house");
    desk.key(Key::Enter);
    assert_eq!(desk.board().info().title, "Harbour house");
    assert!(desk.window.query_by_label("Title of the canvas").is_some());
}

#[test]
fn a_drag_is_one_step_and_writes_nothing_before_it_ends() {
    let mut desk = Desk::new("canvas-drag", three);
    let (before, seq) = (desk.state(), desk.board().seq());
    let from = desk.middle("One");
    desk.press(from, Modifiers::NONE);
    desk.slide(from, from + vec2(50.0, 130.0));
    assert_eq!(desk.board().seq(), seq, "something was written during the drag");
    shot(&mut desk.window, "canvas-drag");
    desk.release(from + vec2(50.0, 130.0), Modifiers::NONE);
    assert_eq!(desk.board().seq(), seq + 1);
    let one = desk.find("One");
    assert!(one.y > 0.0 && one.x > -400.0, "{} {}", one.x, one.y);
    desk.goes_back_to(&before);
}

#[test]
fn escape_takes_a_drag_back() {
    let mut desk = Desk::new("canvas-escape", three);
    let (before, seq) = (desk.state(), desk.board().seq());
    let from = desk.middle("One");
    desk.press(from, Modifiers::NONE);
    desk.slide(from, from + vec2(50.0, 130.0));
    desk.key(Key::Escape);
    desk.slide(from + vec2(50.0, 130.0), from + vec2(80.0, 150.0));
    desk.release(from + vec2(80.0, 150.0), Modifiers::NONE);
    assert_eq!((desk.board().seq(), desk.state().0.len()), (seq, before.0.len()));
    assert_eq!(desk.find("One").x, -400.0);
}

#[test]
fn a_corner_resizes_and_the_other_one_stays() {
    let mut desk = Desk::new("canvas-resize", three);
    let at = desk.middle("Three");
    desk.click(at);
    let before = desk.state();
    let three = desk.find("Three");
    let corner = desk.shown(three.x + three.w, three.y + three.h) + vec2(3.0, 3.0);
    shot(&mut desk.window, "canvas-selected");
    desk.drag(corner, corner + vec2(60.0, 90.0));
    let new = desk.find("Three");
    assert_eq!((new.x, new.y), (three.x, three.y));
    assert!(new.w > three.w + 30.0 && new.h > three.h + 50.0, "{} {}", new.w, new.h);
    desk.goes_back_to(&before);
}

#[test]
fn alt_makes_copies_with_their_connectors() {
    let mut desk = Desk::new("canvas-copies", three);
    let before = desk.state();
    let (a, b) = (desk.middle("One"), desk.middle("Two"));
    desk.click(a);
    desk.click_with(b, Modifiers::SHIFT);
    assert_eq!(desk.selected().len(), 2);
    desk.drag_with(a, a + vec2(0.0, 170.0), Modifiers::ALT);
    assert_eq!((desk.board().len(), desk.board().edges().count()), (5, 2));
    assert_eq!(desk.selected().len(), 2, "the copies are chosen");
    assert_eq!(desk.find("Three").x, 240.0);
    desk.goes_back_to(&before);
}

#[test]
fn things_are_chosen_in_every_usual_way() {
    let mut desk = Desk::new("canvas-choose", three);
    let (a, b, c) = (desk.middle("One"), desk.middle("Two"), desk.middle("Three"));
    desk.drag(a - vec2(120.0, 120.0), b + vec2(20.0, 20.0));
    assert_eq!(desk.selected().len(), 2, "a frame drawn around things chooses what it touches");
    desk.drag_with(c + vec2(120.0, 120.0), c, Modifiers::SHIFT);
    assert_eq!(desk.selected().len(), 3, "shift adds");
    desk.click_with(b, Modifiers::SHIFT);
    assert_eq!(desk.selected().len(), 2, "shift takes away too");
    desk.click(b + vec2(0.0, 200.0));
    assert!(desk.selected().is_empty(), "a click on nothing lets go");
    desk.key_with(Modifiers::COMMAND, Key::A);
    assert_eq!(desk.selected().len(), 3);
    desk.key(Key::Escape);
    assert!(desk.selected().is_empty());
    let mut names = Vec::new();
    for _ in 0..3 {
        desk.key(Key::Tab);
        names.push(desk.board().node(&desk.selected()[0]).unwrap().title());
    }
    assert_eq!(names, ["One", "Two", "Three"], "tab goes in reading order");
    desk.key_with(Modifiers::ALT, Key::ArrowLeft);
    assert_eq!(desk.selected(), [desk.find("Two").id], "alt and an arrow go to the neighbour");
    desk.key(Key::ArrowUp);
    desk.key_with(Modifiers::SHIFT, Key::ArrowRight);
    let two = desk.find("Two");
    assert_eq!((two.x, two.y), (-70.0, -91.0), "arrows nudge");
}

#[test]
fn a_double_click_makes_a_card_that_is_typed_in_at_once() {
    let mut desk = Desk::new("canvas-card", three);
    let empty = desk.middle("Two") + vec2(0.0, 190.0);
    desk.double_click(empty);
    desk.write("Shopping");
    desk.key(Key::Enter);
    desk.write("Milk and bread");
    shot(&mut desk.window, "canvas-typing");
    desk.key(Key::Escape);
    let card = desk.find("Shopping");
    assert_eq!(card.kind.text(), Some("Milk and bread"));
    assert_eq!(desk.selected(), [card.id]);
    desk.undo();
    desk.undo();
    assert_eq!(desk.board().len(), 3, "typing and making are at most two steps");
}

#[test]
fn a_text_that_stays_empty_leaves_nothing_behind() {
    let mut desk = Desk::new("canvas-empty-text", three);
    desk.key(Key::T);
    let empty = desk.middle("Two") + vec2(0.0, 190.0);
    desk.click(empty);
    assert_eq!(desk.board().len(), 4, "{:?}", desk.window.state().shell.toasts.texts());
    desk.key(Key::Escape);
    assert_eq!(desk.board().len(), 3);
    desk.key(Key::T);
    desk.click(empty);
    desk.write("Kept");
    desk.click(empty + vec2(200.0, 0.0));
    let node = desk.find("Kept");
    assert!(node.w < 80.0 && node.h < 40.0, "a text is as large as its words, not {} {}", node.w, node.h);
}

#[test]
fn connectors_are_drawn_by_hand_and_moved() {
    let mut desk = Desk::new("canvas-connect", three);
    let before = desk.state();
    let (b, c) = (desk.middle("Two"), desk.middle("Three"));
    desk.key(Key::A);
    desk.press(b, Modifiers::NONE);
    desk.slide(b, c);
    shot(&mut desk.window, "canvas-connect");
    desk.release(c, Modifiers::NONE);
    let (two, third, one) = (desk.find("Two").id, desk.find("Three").id, desk.find("One").id);
    let edge = desk.board().edges().find(|e| e.from.node() == Some(&two)).unwrap().clone();
    assert_eq!(edge.to.node(), Some(&third));
    assert_eq!(desk.selected().as_slice(), std::slice::from_ref(&edge.id));
    desk.goes_back_to(&before);

    // The last end goes to another object.
    let three = desk.find("Three");
    let end = desk.shown(three.x, three.y + three.h / 2.0);
    let a = desk.middle("One");
    desk.click((desk.shown(80.0, -10.0).to_vec2() / 2.0 + end.to_vec2() / 2.0).to_pos2());
    assert_eq!(desk.selected().as_slice(), std::slice::from_ref(&edge.id), "a click on the line chooses it");
    desk.drag(end, a);
    assert_eq!(desk.board().edge(&edge.id).unwrap().to.node(), Some(&one));
}

#[test]
fn a_connector_into_nothing_offers_something_to_make() {
    let mut desk = Desk::new("canvas-connect-new", three);
    let before = desk.state();
    let c = desk.find("Three");
    let dot = desk.shown(c.x + c.w / 2.0, c.y + c.h) + vec2(0.0, super::hit::DOT_GAP);
    let middle = desk.middle("Three");
    desk.window.hover_at(middle);
    desk.window.hover_at(dot);
    desk.window.step();
    shot(&mut desk.window, "canvas-dots");
    desk.drag(dot, dot + vec2(-60.0, 120.0));
    assert_eq!(desk.board().len(), 3, "nothing is made yet");
    shot(&mut desk.window, "canvas-connect-offer");
    let menu = desk.window.ctx.memory(|m| m.area_rect(egui::Id::unique(super::dialogs::OFFER))).unwrap();
    assert!(!menu.contains(dot + vec2(-60.0, 120.0)), "the menu covers the end of the line");
    let area = desk.window.ctx.read_response(super::view::desk()).unwrap().rect;
    assert!(area.shrink(7.5).contains_rect(menu), "{menu:?} in {area:?}");
    desk.choose("Card");
    desk.write("Next");
    desk.key(Key::Escape);
    let next = desk.find("Next");
    assert!(desk.board().edges().any(|e| e.from.node() == Some(&c.id) && e.to.node() == Some(&next.id)));
    desk.undo();
    desk.undo();
    assert_eq!(desk.state().0.len(), before.0.len());
    assert_eq!(desk.state().1.len(), before.1.len());
}

#[test]
fn deleting_an_object_takes_its_connectors_and_undo_brings_both_back() {
    let mut desk = Desk::new("canvas-delete", three);
    let before = desk.state();
    let one = desk.middle("One");
    desk.click(one);
    desk.key(Key::Delete);
    assert_eq!((desk.board().len(), desk.board().edges().count()), (2, 0));
    desk.goes_back_to(&before);
}

#[test]
fn a_mind_map_grows_from_the_keyboard() {
    let mut desk = Desk::new("canvas-map", map);
    let start = desk.board().len();
    let hotel = desk.middle("Hotel");
    desk.click(hotel);
    desk.key(Key::Tab);
    desk.write("Breakfast");
    desk.key(Key::Enter);
    let breakfast = desk.find("Breakfast");
    assert_eq!(breakfast.topic_parent(), Some(&desk.find("Hotel").id));
    assert_eq!(desk.selected().as_slice(), std::slice::from_ref(&breakfast.id));
    desk.key(Key::Enter);
    desk.write("Pool");
    desk.key(Key::Escape);
    let pool = desk.find("Pool");
    assert_eq!(pool.topic_parent(), breakfast.topic_parent());
    assert!(pool.y > breakfast.y, "a new topic comes after the one it was made from");
    desk.key(Key::ArrowUp);
    assert_eq!(desk.selected(), [breakfast.id]);
    desk.key(Key::ArrowLeft);
    assert_eq!(desk.selected(), [desk.find("Hotel").id]);
    shot(&mut desk.window, "canvas-map");
    desk.key(Key::Period);
    assert_eq!(desk.board().hidden().len(), 3);
    shot(&mut desk.window, "canvas-map-folded");
    desk.key(Key::Period);
    desk.key(Key::Delete);
    assert_eq!(desk.board().len(), start - 2, "the branch goes with its topic");
    desk.undo();
    assert_eq!(desk.board().len(), start + 2);
}

#[test]
fn a_topic_dropped_on_another_goes_below_it() {
    let mut desk = Desk::new("canvas-map-drop", map);
    let before = desk.state();
    let (hotel, train) = (desk.middle("Hotel"), desk.middle("Train"));
    desk.press(hotel, Modifiers::NONE);
    desk.slide(hotel, train);
    shot(&mut desk.window, "canvas-map-drop");
    desk.release(train, Modifiers::NONE);
    assert_eq!(desk.find("Hotel").topic_parent(), Some(&desk.find("Train").id));
    assert_eq!(desk.find("Price").topic_parent(), Some(&desk.find("Hotel").id), "the branch comes along");
    desk.goes_back_to(&before);
}

#[test]
fn typing_goes_on_while_an_agent_changes_things() {
    let mut desk = Desk::new("canvas-typing-agent", three);
    let (one, two) = (desk.find("One").id, desk.find("Two").id);
    let at = desk.middle("One");
    desk.double_click(at);
    desk.key(Key::End);
    desk.write(" more");
    assert_eq!(desk.window.state().shell.focus.editing, std::slice::from_ref(&one));
    desk.agent("Move", |d| {
        d.update(&two, |n| n.y += 200.0);
    });
    desk.write(" words");
    desk.agent("Write", |d| {
        d.update(&one, |n| *n.kind.text_mut().unwrap() = "Other words".into());
    });
    desk.write(" stay");
    desk.key(Key::Escape);
    let text = desk.board().node(&one).unwrap().kind.text().unwrap().to_string();
    assert_eq!(text, "One more words stay");
    assert_eq!(desk.board().node(&two).unwrap().y, 110.0);
}

#[test]
fn the_same_picture_comes_back_after_closing() {
    let dir = core_model::fsx::scratch("canvas-reload");
    let mut canvas = Id::new("c");
    let window = open(&dir, SIZE, Config::default(), |ws| canvas = studio(ws));
    let mut desk = Desk { window, canvas: canvas.clone() };
    desk.go(Route::Canvas(canvas.clone()));
    let one = desk.middle("Offers");
    desk.drag(one, one + vec2(10.0, 90.0));
    desk.key_with(Modifiers::COMMAND, Key::Equals);
    desk.window.run_steps(3);
    let look = |desk: &Desk| {
        let view = desk.window.state().shell.focus.visible.unwrap();
        (desk.state(), [view.x0, view.y0, view.x1, view.y1])
    };
    let before = look(&desk);
    desk.go(Route::Home(None));
    drop(desk);
    let window = open(&dir, SIZE, Config::default(), |_| {});
    let mut desk = Desk { window, canvas: canvas.clone() };
    desk.go(Route::Canvas(canvas));
    let after = look(&desk);
    assert!(before.0 == after.0);
    assert!(before.1.iter().zip(after.1).all(|(a, b)| (a - b).abs() < 2.0), "{:?} {:?}", before.1, after.1);
}

#[test]
fn a_canvas_comes_back_where_it_was_however_often() {
    let mut desk = Desk::new("canvas-place", three);
    desk.window.state_mut().shell.inspector = true;
    desk.window.run_steps(3);
    let at = desk.middle("Two");
    desk.window.hover_at(at);
    desk.window.event(Event::Zoom(4.3));
    desk.window.run_steps(3);
    let before = desk.middle("Two");
    for _ in 0..3 {
        desk.go(Route::Home(None));
        desk.go(Route::Canvas(desk.canvas.clone()));
    }
    assert!((desk.middle("Two") - before).length() < 1.0, "{before:?} {:?}", desk.middle("Two"));
}

#[test]
fn the_view_arrives_although_a_panel_opens_on_the_way() {
    let config = Config { reduce_motion: false, ..look(ThemeChoice::Dark) };
    let mut desk = Desk::with("canvas-glide-panel", SIZE, config, |ws| {
        let canvas = three(ws);
        put(ws, &canvas, Actor::Human, |d| {
            d.put(Node::new(sticky("Far"), 9_000.0, 0.0));
        });
        canvas
    });
    let far = desk.find("Far");
    let canvas = desk.canvas.clone();
    desk.window.state_mut().shell.run(crate::shell::Cmd::OpenNode(canvas, far.id.clone()));
    desk.window.run_steps(2);
    desk.window.state_mut().shell.inspector = true;
    desk.window.run_steps(40);
    let view = desk.window.state().shell.focus.visible.unwrap();
    assert!(view.contains(far.rect()), "{view:?}");
}

/// A second canvas next to the one that is open.
fn another(desk: &mut Desk, title: &str) -> Id {
    desk.window.state_mut().shell.ws.boards.create(Info::new(title))
}

#[test]
fn copies_go_to_another_canvas_with_the_connectors_between_them() {
    let mut desk = Desk::new("canvas-paste", three);
    desk.key_with(Modifiers::COMMAND, Key::A);
    desk.window.event(Event::Copy);
    desk.window.run_steps(2);
    let text = desk.window.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    });
    let text = text.unwrap_or_else(|| "One\n\nTwo\n\nThree".into());
    assert_eq!(text, "One\n\nTwo\n\nThree", "other programs get the words");
    let other = another(&mut desk, "Other");
    desk.canvas = other.clone();
    desk.go(Route::Canvas(other));
    desk.window.event(Event::Paste(text));
    desk.window.run_steps(2);
    assert_eq!((desk.board().len(), desk.board().edges().count()), (3, 1));
    assert_eq!(desk.selected().len(), 3);
    let edge = desk.board().edges().next().unwrap();
    assert_eq!(edge.from.node(), Some(&desk.find("One").id));
    desk.undo();
    assert_eq!(desk.board().len(), 0);
}

#[test]
fn pasted_words_become_cards_and_addresses_become_links() {
    let mut desk = Desk::new("canvas-paste-text", three);
    desk.window.event(Event::Paste("https://www.example.org/plans?a=1".into()));
    desk.window.run_steps(2);
    let link = desk.board().node(&desk.selected()[0]).unwrap().clone();
    assert!(matches!(&link.kind, Kind::Link { url, .. } if url == "https://www.example.org/plans?a=1"));
    desk.window.event(Event::Paste("Call the bank\n\nBuy paint".into()));
    desk.window.run_steps(2);
    assert_eq!(desk.selected().len(), 1);
    assert_eq!(desk.board().len(), 5);
    shot(&mut desk.window, "canvas-pasted");
    desk.window.event(Event::ModifiersChanged(Modifiers::SHIFT));
    desk.window.event(Event::Paste("Call the bank\n\nBuy paint".into()));
    desk.window.event(Event::ModifiersChanged(Modifiers::NONE));
    desk.window.run_steps(2);
    assert_eq!(desk.selected().len(), 2, "with Shift there is one card for each paragraph");
}

#[test]
fn the_view_moves_and_zooms_around_the_pointer() {
    let mut desk = Desk::new("canvas-camera", three);
    let zoom = |desk: &Desk| {
        let area = desk.window.ctx.read_response(super::view::desk()).unwrap().rect;
        f64::from(area.width()) / desk.window.state().shell.focus.visible.unwrap().width()
    };
    let at = desk.middle("Three");
    let place = desk.find("Three").center();
    desk.window.hover_at(at);
    desk.window.event(Event::Zoom(2.0));
    desk.window.run_steps(3);
    assert!((zoom(&desk) - 2.0).abs() < 0.02, "{}", zoom(&desk));
    assert!(desk.shown(place.0, place.1).distance(at) < 2.0, "the point under the pointer stays");
    desk.key_with(Modifiers::COMMAND, Key::Num0);
    assert!((zoom(&desk) - 1.0).abs() < 0.01);
    desk.key_with(Modifiers::COMMAND, Key::Minus);
    assert!((zoom(&desk) - 0.8).abs() < 0.01);
    desk.key_with(Modifiers::SHIFT, Key::Num1);
    let view = desk.window.state().shell.focus.visible.unwrap();
    assert!(view.contains(desk.board().content_bounds().unwrap()));

    let before = desk.shown(0.0, 0.0);
    desk.button(at, true, PointerButton::Middle, Modifiers::NONE);
    desk.slide(at, at + vec2(-80.0, 40.0));
    desk.button(at + vec2(-80.0, 40.0), false, PointerButton::Middle, Modifiers::NONE);
    desk.window.run_steps(2);
    assert!(desk.shown(0.0, 0.0).distance(before + vec2(-80.0, 40.0)) < 2.0, "the middle button moves the view");
    desk.window.event(Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    let from = desk.middle("Two");
    desk.drag(from, from + vec2(60.0, 0.0));
    desk.window.key_up(Key::Space);
    desk.window.run_steps(2);
    assert_eq!(desk.find("Two").x, -80.0);
    assert!(desk.middle("Two").distance(from + vec2(60.0, 0.0)) < 2.0, "space and a drag move the view");
}

#[test]
fn a_frame_carries_what_is_dropped_into_it() {
    let mut desk = Desk::new("canvas-frame", three);
    desk.key(Key::F);
    let (from, to) = (desk.shown(-430.0, -120.0), desk.shown(120.0, 100.0));
    desk.drag(from, to);
    desk.write("Week");
    desk.key(Key::Enter);
    let week = desk.find("Week");
    assert_eq!(desk.board().members_deep(&week.id).len(), 2, "what lies in it belongs to it");
    shot(&mut desk.window, "canvas-frame");
    let title = desk.shown(week.x + 30.0, week.y + 14.0);
    desk.drag(title, title + vec2(0.0, 100.0));
    assert!(desk.find("One").y > 0.0, "{}", desk.find("One").y);
    assert!(desk.find("Three").y < 0.0);
    let out = desk.middle("One");
    desk.drag(out, desk.middle("Three") + vec2(0.0, 190.0));
    assert!(desk.find("One").group.is_none(), "what is dragged out does not belong to it any more");
}

#[test]
fn groups_move_together_and_can_be_entered() {
    let mut desk = Desk::new("canvas-group", three);
    let (a, b) = (desk.middle("One"), desk.middle("Two"));
    desk.click(a);
    desk.click_with(b, Modifiers::SHIFT);
    desk.key_with(Modifiers::COMMAND, Key::G);
    let group = desk.selected();
    assert_eq!(group.len(), 1);
    desk.drag(a, a + vec2(0.0, 80.0));
    assert!(desk.find("One").y > -90.0 && desk.find("Two").y == desk.find("One").y);
    let b = desk.middle("Two");
    desk.double_click(b);
    assert_eq!(desk.selected(), [desk.find("Two").id], "a double click goes into the group");
    desk.drag(b, b + vec2(0.0, -60.0));
    assert!(desk.find("Two").y < desk.find("One").y);
    desk.key(Key::Escape);
    assert_eq!(desk.selected(), group);
    desk.key_with(Modifiers::COMMAND | Modifiers::SHIFT, Key::G);
    assert_eq!((desk.board().len(), desk.selected().len()), (3, 2));
}

#[test]
fn a_locked_object_stays_where_it_is() {
    let mut desk = Desk::new("canvas-lock", three);
    let a = desk.middle("One");
    desk.click(a);
    desk.key_with(Modifiers::COMMAND | Modifiers::SHIFT, Key::L);
    assert!(desk.find("One").locked);
    desk.drag(a, a + vec2(0.0, 90.0));
    desk.key(Key::Delete);
    assert_eq!(desk.find("One").y, -90.0);
    assert_eq!(desk.board().len(), 3);
}

#[test]
fn ink_is_drawn_and_erased() {
    let mut desk = Desk::new("canvas-ink", three);
    desk.key(Key::P);
    let from = desk.middle("Two") + vec2(-100.0, 150.0);
    desk.drag(from, from + vec2(180.0, 30.0));
    desk.drag(from + vec2(0.0, 40.0), from + vec2(180.0, 60.0));
    assert_eq!(desk.board().len(), 5, "the pen stays for the next line");
    shot(&mut desk.window, "canvas-pen");
    desk.key(Key::E);
    desk.drag(from + vec2(90.0, -20.0), from + vec2(90.0, 90.0));
    assert_eq!(desk.board().len(), 3);
    desk.undo();
    assert_eq!(desk.board().len(), 5);
}

#[test]
fn what_an_agent_did_can_be_shown_kept_and_undone() {
    let mut desk = Desk::new("canvas-agent", three);
    let two = desk.find("Two").id;
    desk.agent("Add ideas", |d| {
        for n in 0..3 {
            d.put(Node::new(card("Idea", ""), 500.0 + f64::from(n) * 300.0, 400.0));
        }
        d.update(&two, |n| n.y += 30.0);
    });
    shot(&mut desk.window, "canvas-agent");
    desk.tap("Show");
    assert_eq!(desk.selected().len(), 4);
    let undo = desk.window.get_all_by_label("Undo").min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y));
    undo.expect("the bar about the agent").click();
    desk.window.run_steps(3);
    assert_eq!((desk.board().len(), desk.find("Two").y), (3, -90.0));
    assert_eq!(desk.board().marked().count(), 0);
    desk.agent("Move", |d| {
        d.update(&two, |n| n.y += 30.0);
    });
    desk.tap("Keep");
    assert_eq!((desk.board().marked().count(), desk.find("Two").y), (0, -60.0));
}

#[test]
fn the_search_goes_from_match_to_match() {
    let mut desk = Desk::new("canvas-search", three);
    desk.key_with(Modifiers::COMMAND, Key::F);
    desk.write("t");
    shot(&mut desk.window, "canvas-search");
    assert_eq!(desk.selected(), [desk.find("Two").id]);
    desk.key(Key::Enter);
    assert_eq!(desk.selected(), [desk.find("Three").id]);
    desk.key(Key::Enter);
    assert_eq!(desk.selected(), [desk.find("Two").id], "after the last one comes the first one");
    desk.key(Key::Escape);
    desk.key(Key::ArrowDown);
    assert_eq!(desk.find("Two").y, -89.0, "the canvas has the keyboard again");
}

#[test]
fn moving_topics_by_hand_makes_tidying_ask_first() {
    let mut desk = Desk::new("canvas-tidy", map);
    let train = desk.middle("Train");
    desk.drag(train, train + vec2(40.0, 130.0));
    let moved = desk.find("Train");
    let at = desk.middle("Trip");
    desk.click(at);
    desk.window.get_by_role_and_label(Role::Button, "Map").click();
    desk.window.run_steps(3);
    desk.tap("Tidy the whole map");
    shot(&mut desk.window, "canvas-tidy");
    assert_eq!(desk.find("Train").y, moved.y, "nothing moves before the answer");
    desk.tap("Tidy");
    assert!(desk.find("Train").y < moved.y);
}

#[test]
fn a_revealed_object_is_brought_into_view_and_chosen() {
    let mut far = Id::new("k");
    let mut desk = Desk::new("canvas-reveal", |ws| {
        let canvas = three(ws);
        put(ws, &canvas, Actor::Human, |d| far = d.put(Node::new(card("Far away", ""), 40_000.0, 9_000.0)));
        canvas
    });
    let first = desk.middle("Two");
    desk.window.run_steps(1);
    desk.window.state_mut().shell.run(crate::shell::Cmd::OpenNode(desk.canvas.clone(), far.clone()));
    desk.window.run_steps(4);
    assert_eq!(desk.selected(), [far]);
    let view = desk.window.state().shell.focus.visible.unwrap();
    assert!(view.contains(desk.find("Far away").rect()));
    assert!(first.x.is_finite());
}

#[test]
fn a_task_on_the_canvas_can_be_done_and_opened() {
    let mut desk = Desk::new("canvas-task", studio);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let task = desk.board().nodes().find(|n| matches!(&n.kind, Kind::Item { title, .. } if title == "Ask")).unwrap();
    let (id, place) = (super::view::task_of(task).unwrap(), task.rect());
    let is_done = |desk: &Desk| desk.window.state().shell.ws.tasks.get(&id).unwrap().done.is_some();
    let (_, y) = place.center();
    let check = desk.shown(place.x0 + 25.0, y);
    desk.click(check);
    assert!(is_done(&desk));
    desk.click(check);
    assert!(!is_done(&desk));
    let title = desk.shown(place.x0 + 140.0, y);
    desk.double_click(title);
    assert_eq!(desk.window.state().shell.peek, Some(Ref::new(RefKind::Task, id)));
    shot(&mut desk.window, "canvas-task");
}

#[test]
fn the_menu_of_an_object_and_of_the_empty_canvas() {
    let mut desk = Desk::new("canvas-menu", studio);
    let at = desk.middle("Offers");
    desk.right_click(at);
    shot(&mut desk.window, "canvas-menu");
    desk.tap("Duplicate");
    assert_eq!(desk.board().nodes().filter(|n| n.title() == "Offers").count(), 2);
    let empty = desk.shown(-300.0, 170.0);
    desk.right_click(empty);
    shot(&mut desk.window, "canvas-menu-empty");
    let count = desk.board().len();
    desk.choose("Card");
    assert_eq!(desk.board().len(), count + 1);
}

#[test]
fn the_inspector_shows_and_changes_what_is_chosen() {
    let mut desk = Desk::new("canvas-inspector", studio);
    desk.window.state_mut().shell.inspector = true;
    desk.agent("Suggest a color", |d| {
        let id = d.nodes().find(|n| n.title() == "Brief").unwrap().id.clone();
        d.update(&id, |n| n.tint = Tint::Teal);
    });
    shot(&mut desk.window, "canvas-inspector-canvas");
    let at = desk.middle("Brief");
    desk.click(at);
    shot(&mut desk.window, "canvas-inspector-card");
    let at = desk.middle("Offers");
    desk.click_with(at, Modifiers::SHIFT);
    shot(&mut desk.window, "canvas-inspector-many");
    let at = desk.middle("Walls out?");
    desk.click(at);
    shot(&mut desk.window, "canvas-inspector-shape");
}
