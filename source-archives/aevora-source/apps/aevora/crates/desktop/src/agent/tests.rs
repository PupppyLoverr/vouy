//! Drives the whole app while real clients talk to it. A client is this test
//! program started once more, running the same server that `aevora mcp` runs.

use super::vouy::{Host, State, Vouy};
use super::*;
use crate::app::App;
use crate::route::AgentPlace;
use crate::shell::Cmd;
use crate::testing::{open, shot};
use bridge::connect::{Entry, Server, VouyStatus};
use bridge::grants::{Access, Canvases, Grant, Level};
use core_model::canvas::{self, Edge, End, Info, Kind};
use core_model::config::{Config, ThemeChoice};
use core_model::pages::Shelf;
use core_model::{Actor, Workspace, fsx};
use eframe::egui::Key;
use eframe::egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, Node};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

mod hostile;
mod runs;

const PLAY: &str = "AEVORA_TEST_CLIENT";
const LONG: Duration = Duration::from_secs(20);

/// Not a test of its own: this is the client that the others start.
#[test]
fn plays_the_client() {
    let Some(play) = std::env::var_os(PLAY) else { return };
    let options: Vec<PathBuf> = std::env::split_paths(&play).collect();
    let grant = options[2].file_name().and_then(|n| Id::parse(n.to_str()?));
    let options = bridge::mcp::Options { workspace: options[0].clone(), config_dir: options[1].clone(), grant };
    std::process::exit(bridge::mcp::run(options));
}

fn everything() -> Access {
    Access { canvases: Canvases::All, level: Level::Edit, may_delete: false, tasks: Level::Edit, notes: Level::Edit }
}

struct Room {
    dir: PathBuf,
    app: Harness<'static, App>,
}

struct Agent {
    child: Child,
    input: ChildStdin,
    lines: Receiver<Value>,
    next: u64,
    heard: Vec<Value>,
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Agent {
    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        let line = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params});
        writeln!(self.input, "{line}").unwrap();
        self.next
    }

    fn call(&mut self, tool: &str, args: Value) -> u64 {
        self.send("tools/call", json!({"name": tool, "arguments": args}))
    }

    fn cancel(&mut self, call: u64) {
        let params = json!({"requestId": call});
        writeln!(self.input, "{}", json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": params}))
            .unwrap();
    }

    fn answer(&mut self, call: u64) -> Option<Value> {
        self.heard.extend(self.lines.try_iter());
        let at = self.heard.iter().position(|v| v["id"] == call)?;
        Some(self.heard.remove(at)["result"].clone())
    }
}

fn words(node: &Node<'_>) -> String {
    let node = node.accesskit_node();
    node.label().or_else(|| node.value()).unwrap_or_default()
}

/// What the tool said, and whether it worked.
fn said(answer: &Value) -> (bool, Value) {
    let (value, failed) = (&answer["structuredContent"], answer["isError"] == true);
    (!failed, if failed { value["error"].clone() } else { value.clone() })
}

impl Room {
    fn new(name: &str, fill: impl FnOnce(&mut Workspace)) -> Self {
        Self::with(name, [1180.0, 760.0], Config::default(), fill)
    }

    fn with(name: &str, size: [f32; 2], config: Config, fill: impl FnOnce(&mut Workspace)) -> Self {
        let dir = fsx::scratch(name);
        let config = Config { agents_enabled: true, ..config };
        let mut app = open(&dir, size, config, fill);
        app.state_mut().shell.save_config();
        app.run_steps(2);
        Self { dir, app }
    }

    fn root(&self) -> PathBuf {
        self.dir.join("workspace")
    }

    fn shell(&mut self) -> &mut Shell {
        &mut self.app.state_mut().shell
    }

    fn let_in(&self, name: &str, access: Access) -> Id {
        Grants::of(&self.root()).add(name, access, &keys_dir(&self.dir)).unwrap().id
    }

    fn agent(&self, grant: &Id) -> Agent {
        let play = std::env::join_paths([self.root(), self.dir.clone(), PathBuf::from(grant.as_str())]).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "agent::tests::plays_the_client", "--nocapture", "--test-threads=1"])
            .env(PLAY, play)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let (send, lines) = channel();
        let out = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                // The test program says something of its own first.
                let value = line.find('{').and_then(|at| serde_json::from_str(&line[at..]).ok());
                if value.is_some_and(|v| send.send(v).is_err()) {
                    return;
                }
            }
        });
        let input = child.stdin.take().unwrap();
        let mut agent = Agent { child, input, lines, next: 0, heard: Vec::new() };
        let hello =
            json!({"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}});
        let hello = agent.send("initialize", hello);
        let since = Instant::now();
        while agent.answer(hello).is_none() {
            assert!(since.elapsed() < LONG, "the client did not start");
            std::thread::sleep(Duration::from_millis(5));
        }
        agent
    }

    /// Draws frames until `done` says so. Little time passes for the window, so
    /// that messages stay on a slow computer too.
    fn until<T>(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> Option<T>) -> T {
        let since = Instant::now();
        loop {
            let now = self.app.ctx.input(|i| i.time);
            self.app.input_mut().time = Some(now + 0.01);
            self.app.step();
            self.app.input_mut().time = None;
            if let Some(found) = done(self) {
                return found;
            }
            assert!(since.elapsed() < LONG, "waited too long for {what}");
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    fn hear(&mut self, agent: &mut Agent, call: u64) -> (bool, Value) {
        said(&self.until("an answer", |_| agent.answer(call)))
    }

    fn ask(&mut self, agent: &mut Agent, tool: &str, args: Value) -> (bool, Value) {
        let call = agent.call(tool, args);
        self.hear(agent, call)
    }

    fn ok(&mut self, agent: &mut Agent, tool: &str, args: Value) -> Value {
        let (ok, value) = self.ask(agent, tool, args);
        assert!(ok, "{tool}: {value}");
        value
    }

    fn fails(&mut self, agent: &mut Agent, tool: &str, args: Value) -> Value {
        let (ok, value) = self.ask(agent, tool, args);
        assert!(!ok, "{tool}: {value}");
        value
    }

    fn sees(&self, label: &str) -> bool {
        self.app.query_by_label(label).is_some()
    }

    fn click(&mut self, role: Role, label: &str) {
        self.app.step();
        self.app.get_by_role_and_label(role, label).click();
        self.app.run_steps(3);
    }

    fn questions(&mut self) -> usize {
        self.shell().agents.questions.len()
    }

    fn wait_for_card(&mut self) {
        self.until("the card", |r| r.sees("Allow once").then_some(()));
        // It takes no answer right after it came up.
        self.app.run_steps(4);
    }

    fn toasts(&mut self) -> Vec<String> {
        self.shell().toasts.texts().into_iter().map(String::from).collect()
    }
}

/// A canvas with four stickies and two connectors.
fn roadmap(ws: &mut Workspace) -> (Id, Vec<Id>) {
    let canvas = ws.boards.create(Info::new("Roadmap"));
    let board = ws.boards.get_mut(&canvas).unwrap();
    let mut draft = board.edit(Actor::Human, "Add");
    let ids: Vec<Id> = ["Ask Mira", "Compare prices", "Old idea", "Venue near the lake"]
        .iter()
        .enumerate()
        .map(|(at, text)| {
            let kind = Kind::Sticky { text: (*text).into() };
            let node = canvas::Node::new(kind, at as f64 * 220.0, 0.0);
            let id = node.id.clone();
            draft.put(node);
            id
        })
        .collect();
    for (from, to) in [(0, 1), (1, 2)] {
        draft.put_edge(Edge::new(End::on(ids[from].clone()), End::on(ids[to].clone())));
    }
    draft.commit().unwrap();
    ws.boards.close(&canvas, &ws.writer);
    (canvas, ids)
}

fn changes(canvas: &Id) -> Value {
    json!({"canvas": canvas, "ops": [
        {"op": "add", "type": "card", "id": "$plan", "title": "Plan"},
        {"op": "add", "type": "sticky", "id": "$risk", "text": "No Windows machine", "near": "$plan"},
        {"op": "connect", "from": "$plan", "to": "$risk"},
    ]})
}

fn removal(canvas: &Id, ids: &[Id]) -> Value {
    json!({"canvas": canvas, "ids": ids})
}

#[test]
fn an_agent_reads_and_changes_the_workspace_that_is_open() {
    let mut made = None;
    let mut room = Room::new("agent-change", |ws| made = Some(roadmap(ws)));
    let (canvas, _) = made.unwrap();
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    let status = room.ok(&mut atlas, "get_status", json!({}));
    assert_eq!((&status["app_open"], &status["authorized"]), (&json!(true), &json!(true)));
    let list = room.ok(&mut atlas, "list_canvases", json!({}));
    assert_eq!(list["canvases"][0]["title"], "Roadmap");
    assert!(room.toasts().is_empty(), "reading is not announced");

    let done = room.ok(&mut atlas, "apply_canvas_changes", changes(&canvas));
    assert_eq!(room.toasts(), ["Atlas changed 3 things in Roadmap"]);
    assert!(room.sees("Saved"));
    let more = json!({"canvas": canvas, "ops": [{"op": "add", "type": "text", "text": "Soon"}]});
    room.ok(&mut atlas, "apply_canvas_changes", more);
    assert_eq!(room.toasts(), ["Atlas changed 4 things in Roadmap"], "calls in a row are one message");

    room.click(Role::Button, "Undo");
    assert_eq!(room.toasts(), ["Taken back."]);
    let count = |ws: &mut Workspace| ws.boards.peek(&canvas, |b| b.len()).unwrap();
    assert_eq!(count(&mut room.shell().ws), 4);
    let plan = Id::parse(done["ids"]["$plan"].as_str().unwrap()).unwrap();
    assert!(room.shell().ws.boards.peek(&canvas, |b| b.node(&plan).is_none()).unwrap());

    room.ok(&mut atlas, "apply_canvas_changes", changes(&canvas));
    room.click(Role::Button, "Show");
    assert_eq!(room.shell().route, Route::Canvas(canvas.clone()));
    room.app.run_steps(2);
    assert!(!room.shell().focus.selected.is_empty(), "the changed object comes into view");
    room.ok(&mut atlas, "apply_canvas_changes", changes(&canvas));
    assert_eq!(room.toasts(), ["Taken back."], "the open canvas shows it by itself");
}

#[test]
fn canvases_stay_in_memory_only_while_agents_use_them() {
    let mut made = Vec::new();
    let mut room = Room::new("agent-warm", |ws| made.extend((0..5).map(|_| roadmap(ws).0)));
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    let open = |room: &mut Room| room.shell().ws.boards.open_boards().count();
    for canvas in &made {
        room.ok(&mut atlas, "apply_canvas_changes", changes(canvas));
    }
    assert_eq!(open(&mut room), WARM_CANVASES);
    room.shell().run(Cmd::Go(Route::Canvas(made[4].clone())));
    room.app.run_steps(2);
    room.shell().agents.warm.iter_mut().for_each(|w| w.1 = Instant::now());
    room.app.run_steps(2);
    assert_eq!(open(&mut room), 1, "the one on the screen stays");
    room.fails(&mut atlas, "get_canvas", json!({"canvas": "c_gone"}));
    assert!(room.shell().agents.warm.is_empty());
    let len = room.shell().ws.boards.peek(&made[0], |b| b.len()).unwrap();
    assert_eq!(len, 6);
}

#[test]
fn new_canvases_and_tasks_are_announced_and_can_be_taken_back() {
    let mut room = Room::new("agent-make", |_| {});
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    let ops = json!([{"op": "mind_map", "outline": "- Launch\n  - Website\n  - Press"}]);
    room.ok(&mut atlas, "create_canvas", json!({"title": "Launch plan", "ops": ops}));
    assert_eq!(room.toasts(), ["Atlas made the canvas Launch plan"]);
    room.click(Role::Button, "Undo");
    assert!(room.shell().ws.boards.list().is_empty());
    assert_eq!(room.toasts(), ["Moved \"Launch plan\" to the trash"]);
    clean(&mut room);

    let task = |title: &str| json!({"kind": "task", "title": title});
    room.ok(&mut atlas, "save_items", json!({"items": [task("Buy soil")]}));
    assert_eq!(room.toasts().last().unwrap(), "Atlas saved Buy soil");
    room.ok(&mut atlas, "save_items", json!({"items": [task("Dig"), task("Plant")]}));
    assert_eq!(room.toasts().last().unwrap(), "Atlas saved 3 tasks");
    room.click(Role::Button, "Undo");
    assert!(room.shell().ws.tasks.items().is_empty());

    let note = json!({"items": [{"kind": "note", "title": "Soil", "text": "Loam"}]});
    room.ok(&mut atlas, "save_items", note);
    assert!(room.toasts().contains(&"Atlas saved Soil".into()));
    assert!(!room.sees("Undo"), "nothing is offered that would not work");
    room.click(Role::Button, "Show");
    let page = room.shell().ws.pages.shelf(Shelf::Notes)[0].id.clone();
    assert_eq!(room.shell().route, Route::Page(page));
}

#[test]
fn a_page_that_an_agent_rewrote_can_be_taken_back() {
    let mut room = Room::new("agent-page-back", |_| {});
    let pages = &mut room.shell().ws.pages;
    let id = pages.create(Shelf::Notes, "", "Diary", "Rain\n");
    pages.edit(&id, |page| page.tags = vec!["home".into()]);
    room.shell().run(Cmd::Go(Route::Page(id.clone())));
    room.app.run_steps(2);
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    let mut save = |room: &mut Room, title: &str, text: &str| {
        let base = room.shell().ws.pages.get(&id).unwrap().rev;
        let item = json!({"kind": "note", "id": id, "base_rev": base, "title": title, "text": text, "tags": ["x"], "project": null});
        room.ok(&mut atlas, "save_items", json!({"items": [item]}));
    };
    let now = |room: &mut Room| {
        let pages = &mut room.shell().ws.pages;
        let (body, page) = (pages.body(&id).unwrap().to_string(), pages.get(&id).unwrap());
        (page.title.clone(), page.tags.clone(), body)
    };
    let before = now(&mut room);
    save(&mut room, "Log", "Sun\n");
    save(&mut room, "Log book", "Snow\n");
    assert_eq!(room.toasts(), ["Atlas saved Log book"], "it is told although the page is open");
    room.click(Role::Button, "Undo");
    assert_eq!((now(&mut room), room.toasts()), (before, vec!["Taken back.".into()]));

    save(&mut room, "Log", "Sun\n");
    room.shell().ws.pages.set_body(&id, "Sun and wind\n", core_model::history::Author::You);
    room.click(Role::Button, "Undo");
    assert_eq!(now(&mut room).2, "Sun and wind\n");
    assert_eq!(room.toasts().last().unwrap(), "Nothing was taken back, because it all changed since.");
}

#[test]
fn what_a_person_works_on_is_busy_until_they_are_done() {
    let mut made = None;
    let mut room = Room::new("agent-busy", |ws| made = Some(roadmap(ws)));
    let (canvas, ids) = made.unwrap();
    let note = room.shell().ws.pages.create(Shelf::Notes, "", "Diary", "Rain\n");
    room.shell().run(Cmd::Go(Route::Canvas(canvas.clone())));
    room.app.run_steps(2);
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    room.shell().reveal = Some(ids[0].clone());
    room.app.run_steps(4);
    room.app.key_press_modifiers(eframe::egui::Modifiers::SHIFT, Key::Num2);
    room.app.run_steps(40);
    room.app.key_press(Key::F2);
    room.app.run_steps(4);
    let status = room.ok(&mut atlas, "get_status", json!({}));
    assert_eq!(status["on_screen"], json!({"canvas": canvas, "title": "Roadmap", "selected": [ids[0]]}));
    let seen = room.ok(&mut atlas, "get_canvas", json!({"visible": true}));
    let seen: Vec<&Value> = seen["objects"].as_array().unwrap().iter().map(|o| &o["id"]).collect();
    assert!(seen.contains(&&json!(ids[0])) && seen.len() < 4, "only what is on the screen: {seen:?}");

    let rev = room.shell().ws.boards.peek(&canvas, |b| b.node(&ids[0]).unwrap().rev).unwrap();
    let step = json!({"op": "update", "id": ids[0], "base_rev": rev, "text": "Ask Mara"});
    let update = json!({"canvas": canvas, "ops": [step]});
    assert_eq!(room.fails(&mut atlas, "apply_canvas_changes", update.clone())["code"], "busy");
    room.app.key_press(Key::Escape);
    room.app.run_steps(4);
    room.ok(&mut atlas, "apply_canvas_changes", update);

    // A page that someone writes in, as long as the window has the focus.
    room.shell().run(Cmd::Go(Route::Page(note.clone())));
    room.app.run_steps(3);
    let rev = room.shell().ws.pages.get(&note).unwrap().rev;
    let save = json!({"items": [{"kind": "note", "id": note, "base_rev": rev, "text": "Sun\n"}]});
    room.app.get_by_label("Text of the page").focus();
    room.app.run_steps(2);
    room.app.key_press(Key::End);
    room.app.run_steps(2);
    assert_eq!(room.fails(&mut atlas, "save_items", save.clone())["code"], "busy");
    room.shell().run(Cmd::Capture);
    room.app.run_steps(3);
    room.app.get_by_label("What to remember").type_text("x");
    assert_eq!(room.fails(&mut atlas, "save_items", save.clone())["code"], "busy");
    room.app.input_mut().focused = false;
    let saved = room.ok(&mut atlas, "save_items", save);

    // Someone who stops to speak with the agent is not writing any more.
    room.app.input_mut().focused = true;
    room.app.key_press(Key::End);
    room.app.run_steps(2);
    let again =
        json!({"items": [{"kind": "note", "id": note, "base_rev": saved["saved"][0]["rev"], "text": "Snow\n"}]});
    assert_eq!(room.fails(&mut atlas, "save_items", again.clone())["code"], "busy");
    room.shell().agents.typed -= WRITING;
    room.ok(&mut atlas, "save_items", again);
}

#[test]
fn removing_needs_an_answer_and_enter_never_allows_it() {
    let mut made = None;
    let mut room = Room::new("agent-remove", |ws| made = Some(roadmap(ws)));
    let (canvas, ids) = made.unwrap();
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    let there = |room: &mut Room| room.shell().ws.boards.peek(&canvas, |b| b.len()).unwrap();

    let call = atlas.call("delete_canvas_objects", removal(&canvas, &ids[2..]));
    room.until("the card", |r| r.sees("Allow once").then_some(()));
    let now = room.shell().ctx.input(|i| i.time);
    room.shell().agents.questions[0].since = Some(now + 1.0);
    assert!(room.sees(
        "Atlas wants to remove \"Old idea\" and \"Venue near the lake\" from the canvas \"Roadmap\". 1 connector goes with it."
    ));
    room.app.get_by_role_and_label(Role::Button, "Allow once").click();
    room.app.run_steps(1);
    assert_eq!((room.questions(), there(&mut room)), (1, 4), "a click on its way does not count");
    room.app.run_steps(8);
    assert!(room.app.get_by_role_and_label(Role::Button, "Refuse").is_focused());
    room.app.key_press(Key::Enter);
    let (ok, value) = room.hear(&mut atlas, call);
    assert_eq!((ok, &value["code"], there(&mut room)), (false, &json!("declined"), 4));
    assert!(!room.sees("Allow once"));

    let call = atlas.call("delete_canvas_objects", removal(&canvas, &ids[2..]));
    room.wait_for_card();
    room.app.key_press(Key::Escape);
    assert_eq!(room.hear(&mut atlas, call).1["code"], "declined");

    let call = atlas.call("delete_canvas_objects", removal(&canvas, &ids[2..]));
    room.wait_for_card();
    room.click(Role::Button, "Allow once");
    let (ok, value) = room.hear(&mut atlas, call);
    assert!(ok, "{value}");
    assert_eq!(value["removed"].as_array().unwrap().len(), 3);
    assert_eq!((there(&mut room), room.questions()), (2, 0));
    assert!(room.toasts().contains(&"Atlas changed 3 things in Roadmap".into()), "{:?}", room.toasts());
    room.click(Role::Button, "Undo");
    assert_eq!(there(&mut room), 4);
}

#[test]
fn nobody_there_is_a_refusal_and_an_agent_that_left_takes_its_question_with_it() {
    let mut made = None;
    let mut room = Room::new("agent-away", |ws| made = Some(roadmap(ws)));
    let (canvas, ids) = made.unwrap();
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    room.shell().agents.patience = Duration::from_millis(300);
    let (ok, value) = room.ask(&mut atlas, "delete_canvas_objects", removal(&canvas, &ids[..1]));
    assert_eq!((ok, &value["code"]), (false, &json!("declined")));
    assert!(value["message"].as_str().unwrap().starts_with("Nobody answered in time"));
    assert_eq!(room.toasts(), ["Atlas asked for permission and nobody answered, so it was refused."]);

    room.shell().agents.patience = PATIENCE;
    let call = atlas.call("delete_canvas_objects", removal(&canvas, &ids[..1]));
    room.wait_for_card();
    atlas.cancel(call);
    room.until("the card to go", |r| (!r.sees("Allow once")).then_some(()));
    assert_eq!(room.questions(), 0);
    let len = room.shell().ws.boards.peek(&canvas, |b| b.len()).unwrap();
    assert_eq!(len, 4);
}

#[test]
fn a_person_can_look_before_they_answer() {
    let mut made = None;
    let mut room = Room::new("agent-look", |ws| made = Some(roadmap(ws)));
    let (canvas, ids) = made.unwrap();
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    let call = atlas.call("delete_canvas_objects", removal(&canvas, &ids[2..3]));
    room.wait_for_card();
    room.click(Role::Button, "Look first");
    assert_eq!(room.shell().route, Route::Canvas(canvas.clone()));
    assert_eq!(room.shell().focus.selected, ids[2..3]);
    assert!(!room.sees("Allow once") && room.sees("Atlas waits for your answer"));

    // The person changes the very thing. What they allow then is another question.
    let board = room.shell().ws.boards.get_mut(&canvas);
    let board = match board {
        Some(board) => board,
        None => {
            let ws = &mut room.shell().ws;
            ws.boards.open(&canvas, &mut ws.notices).unwrap()
        }
    };
    let mut draft = board.edit(Actor::Human, "Write");
    draft.update(&ids[2], |n| n.kind = Kind::Sticky { text: "Good idea".into() });
    draft.commit().unwrap();
    room.click(Role::Button, "Answer");
    room.app.run_steps(4);
    room.click(Role::Button, "Allow once");
    let (ok, value) = room.hear(&mut atlas, call);
    assert_eq!((ok, &value["code"]), (false, &json!("conflict")));
    assert!(room.toasts().contains(&"The canvas changed in the meantime, so nothing was removed.".into()));
}

#[test]
fn a_question_waits_until_the_person_stops_typing() {
    let mut made = None;
    let mut room = Room::new("agent-typing", |ws| made = Some(roadmap(ws)));
    let (canvas, ids) = made.unwrap();
    let page = room.shell().ws.pages.create(Shelf::Notes, "", "Diary", "");
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    for (route, role) in [(Route::Home(None), Role::TextInput), (Route::Page(page), Role::MultilineTextInput)] {
        room.shell().run(Cmd::Go(route));
        room.app.run_steps(3);
        if role == Role::TextInput {
            room.app.key_press(egui::Key::N);
            room.app.run_steps(3);
        }
        match role {
            Role::MultilineTextInput => room.app.get_by_label("Text of the page").focus(),
            _ => room.app.get_all_by_role(role).last().unwrap().focus(),
        }
        room.app.run_steps(2);
        room.app.event(egui::Event::Text("a".into()));
        let call = atlas.call("delete_canvas_objects", removal(&canvas, &ids[..1]));
        room.until("the question", |r| {
            r.app.event(egui::Event::Text("a".into()));
            (r.questions() == 1).then_some(())
        });
        for _ in 0..12 {
            room.app.event(egui::Event::Text("b".into()));
            room.app.step();
            assert!(!room.sees("Allow once"), "{role:?}");
        }
        // Someone who looks for each key, and frames that take longer than that.
        for wait in [0.25, 5.0] {
            for _ in 0..4 {
                room.app.event(egui::Event::Text("c".into()));
                for _ in 0..6 {
                    let now = room.app.ctx.input(|i| i.time);
                    room.app.input_mut().time = Some(now + wait);
                    room.app.step();
                    assert!(!room.sees("Allow once"), "{role:?}, a frame every {wait} s");
                }
            }
        }
        room.app.input_mut().time = None;
        room.app.run_steps(6);
        assert!(room.sees("Allow once"));
        room.app.run_steps(4);
        room.click(Role::Button, "Refuse");
        assert_eq!(room.hear(&mut atlas, call).1["code"], "declined");
    }
}

#[test]
fn undo_takes_back_what_the_person_did_and_not_the_agent() {
    let mut room = Room::new("agent-undo", |_| {});
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    crate::capture::add_task(room.shell(), "Water the ferns", None);
    room.ok(&mut atlas, "save_items", json!({"items": [{"kind": "task", "title": "Buy a pot"}]}));
    room.shell().run(Cmd::Undo);
    room.app.run_steps(3);
    let titles: Vec<_> = room.shell().ws.tasks.items().iter().map(|t| t.title.clone()).collect();
    assert_eq!(titles, ["Buy a pot"]);
    room.shell().run(Cmd::Undo);
    room.app.run_steps(3);
    assert_eq!(room.shell().ws.tasks.items().len(), 1);
}

#[test]
fn taking_access_away_ends_a_session_that_is_running() {
    let mut made = None;
    let mut room = Room::new("agent-revoke", |ws| made = Some(roadmap(ws)));
    let (canvas, ids) = made.unwrap();
    let (first, second) = (room.let_in("Atlas", everything()), room.let_in("Quill", everything()));
    let (mut atlas, mut quill) = (room.agent(&first), room.agent(&second));
    room.ok(&mut atlas, "list_canvases", json!({}));
    let asked = atlas.call("delete_canvas_objects", removal(&canvas, &ids[..1]));
    room.until("the question", |r| (r.questions() == 1).then_some(()));
    revoke(room.shell(), &first);
    assert_eq!(room.hear(&mut atlas, asked).1["code"], "declined");
    assert_eq!(room.fails(&mut atlas, "list_canvases", json!({}))["code"], "unauthorized");
    room.ok(&mut quill, "list_canvases", json!({}));
}

#[test]
fn turning_agents_off_stops_them_at_once() {
    let mut made = None;
    let mut room = Room::new("agent-off", |ws| made = Some(roadmap(ws)));
    let (canvas, ids) = made.unwrap();
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    let card = room.root().join(".aevora/endpoint.json");
    room.ok(&mut atlas, "list_canvases", json!({}));
    let asked = atlas.call("delete_canvas_objects", removal(&canvas, &ids[..1]));
    room.wait_for_card();
    assert!(card.is_file());
    turn(room.shell(), false);
    assert!(!card.exists() && room.questions() == 0);
    let (ok, value) = room.hear(&mut atlas, asked);
    assert!(!ok && value["message"].as_str().unwrap().contains("turned off"), "{value}");
    assert!(room.fails(&mut atlas, "list_canvases", json!({}))["message"].as_str().unwrap().contains("turned off"));
    assert!(!room.sees("Allow once"));
    turn(room.shell(), true);
    room.ok(&mut atlas, "list_canvases", json!({}));
}

#[test]
fn two_agents_work_at_once_and_their_questions_queue() {
    let mut made = None;
    let mut room = Room::new("agent-two", |ws| made = Some(roadmap(ws)));
    let (canvas, ids) = made.unwrap();
    let (first, second) = (room.let_in("Atlas", everything()), room.let_in("Quill", everything()));
    let (mut atlas, mut quill) = (room.agent(&first), room.agent(&second));
    let calls: Vec<(u64, u64)> = (0..8)
        .map(|_| {
            (atlas.call("apply_canvas_changes", changes(&canvas)), quill.call("apply_canvas_changes", changes(&canvas)))
        })
        .collect();
    for (one, two) in calls {
        assert!(room.hear(&mut atlas, one).0 && room.hear(&mut quill, two).0);
    }
    let len = room.shell().ws.boards.peek(&canvas, |b| b.len()).unwrap();
    assert_eq!(len, 4 + 8 * 4);
    assert_eq!(room.toasts().len(), 2);
    assert!(room.toasts().iter().all(|t| t.ends_with("changed 24 things in Roadmap")), "{:?}", room.toasts());

    let one = atlas.call("delete_canvas_objects", removal(&canvas, &ids[..1]));
    room.wait_for_card();
    let two = quill.call("delete_canvas_objects", removal(&canvas, &ids[3..]));
    room.until("both", |r| (r.questions() == 2).then_some(()));
    assert!(room.sees("Atlas asks for permission"));
    room.click(Role::Button, "Refuse");
    assert_eq!(room.hear(&mut atlas, one).1["code"], "declined");
    room.wait_for_card();
    assert!(room.sees("Quill asks for permission"));
    room.click(Role::Button, "Allow once");
    assert!(room.hear(&mut quill, two).0);
}

#[cfg(unix)]
#[test]
fn a_client_that_says_nothing_holds_nobody_up() {
    let mut room = Room::new("agent-stuck", |ws| drop(roadmap(ws)));
    let grant = room.let_in("Atlas", everything());
    let card = std::fs::read(room.root().join(".aevora/endpoint.json")).unwrap();
    let address = serde_json::from_slice::<Value>(&card).unwrap()["address"].clone();
    let connect = |_| -> Box<dyn std::any::Any> {
        match address["socket"].as_str() {
            Some(path) => Box::new(std::os::unix::net::UnixStream::connect(path).unwrap()),
            None => Box::new(std::net::TcpStream::connect(address["tcp"].as_str().unwrap()).unwrap()),
        }
    };
    let stuck: Vec<_> = (0..5).map(connect).collect();
    let mut atlas = room.agent(&grant);
    let since = Instant::now();
    room.ok(&mut atlas, "list_canvases", json!({}));
    assert!(since.elapsed() < Duration::from_secs(5));
    drop(stuck);
}

#[test]
fn a_terminal_can_let_agents_in_while_the_window_is_open() {
    let dir = fsx::scratch("agent-switch");
    let mut app = open(&dir, [900.0, 700.0], Config::default(), |_| {});
    app.run_steps(2);
    let config = dir.join("config.json");
    app.state_mut().shell.save_config();
    let write = |on: bool| {
        let mut other = Config::load(&config);
        other.agents_enabled = on;
        other.save(&config).unwrap();
    };
    write(true);
    app.state_mut().shell.config.zoom = 1.1;
    app.state_mut().shell.save_config();
    assert_eq!((Config::load(&config).agents_enabled, Config::load(&config).zoom), (true, 1.1));
    app.run_steps(2);
    let card = dir.join("workspace/.aevora/endpoint.json");
    assert!(card.is_file());

    write(false);
    app.input_mut().focused = false;
    app.run_steps(2);
    assert!(card.is_file(), "it is read again when the person comes back");
    app.input_mut().focused = true;
    app.run_steps(2);
    assert!(!card.exists());

    app.state_mut().shell.config.agents_enabled = true;
    app.state_mut().shell.save_config();
    assert!(Config::load(&config).agents_enabled, "a change made here is kept");
    std::fs::write(&config, "{broken").unwrap();
    app.state_mut().shell.read_agents_switch();
    assert!(app.state().shell.config.agents_enabled);
}

#[test]
fn another_workspace_takes_the_agents_of_the_first_one_away() {
    let mut room = Room::new("agent-switch-workspace", |ws| drop(roadmap(ws)));
    let grant = room.let_in("Atlas", everything());
    let mut atlas = room.agent(&grant);
    room.ok(&mut atlas, "list_canvases", json!({}));
    let other = room.dir.join("other");
    room.shell().run(Cmd::Switch(other.clone()));
    room.app.run_steps(3);
    assert!(!room.root().join(".aevora/endpoint.json").exists());
    assert!(other.join(".aevora/endpoint.json").is_file());
    // Its own workspace is closed now, so it works on the files, not on the other one.
    let status = room.ok(&mut atlas, "get_status", json!({}));
    assert_eq!((&status["app_open"], &status["authorized"]), (&json!(false), &json!(true)));
}

#[test]
fn a_window_that_agents_cannot_reach_says_so_and_tries_again() {
    let dir = fsx::scratch("agent-blocked");
    let mut app = open(&dir, [900.0, 700.0], Config::default(), |_| {});
    let blocked = dir.join("workspace/.aevora/endpoint.json");
    std::fs::create_dir_all(blocked.join("in the way")).unwrap();
    to_page(&mut app);
    turn(&mut app.state_mut().shell, true);
    app.run_steps(3);
    assert!(app.query_by_label_contains("Agents cannot reach this window").is_some());
    std::fs::remove_dir_all(&blocked).unwrap();
    look_again(&mut app.state_mut().shell);
    app.run_steps(3);
    assert!(app.query_by_label_contains("Agents cannot reach this window").is_none());
    assert!(blocked.is_file());
}

// Vouy

#[derive(Default)]
struct Told {
    status: Option<VouyStatus>,
    entry: Option<Entry>,
    refuses: Option<String>,
    broken: Option<String>,
    calls: Vec<String>,
}

struct Pretend {
    told: Mutex<Told>,
    skills: PathBuf,
}

impl Pretend {
    fn ready(room: &mut Room) -> Arc<Self> {
        let status = Some(VouyStatus::Found { version: "0.0.20".into(), connected: false });
        let told = Mutex::new(Told { status, ..Told::default() });
        let host = Arc::new(Self { told, skills: room.dir.join("skills") });
        room.shell().agents.vouy = Vouy::with(host.clone());
        host
    }

    fn tell(&self, change: impl FnOnce(&mut Told)) {
        change(&mut self.told.lock().unwrap());
    }
}

impl Host for Pretend {
    fn status(&self) -> VouyStatus {
        let told = self.told.lock().unwrap();
        match told.status.clone().unwrap() {
            VouyStatus::Found { version, .. } => VouyStatus::Found { version, connected: told.entry.is_some() },
            other => other,
        }
    }

    fn entry(&self) -> Result<Entry, String> {
        let told = self.told.lock().unwrap();
        let entry = told.entry.clone().ok_or("nothing there")?;
        Ok(Entry { problem: told.broken.clone(), ..entry })
    }

    fn connect(&self, server: &Server) -> Result<(), String> {
        let mut told = self.told.lock().unwrap();
        told.calls.push(format!("connect {}", server.grant));
        if let Some(problem) = &told.refuses {
            return Err(problem.clone());
        }
        told.entry = Some(Entry { grant: Some(server.grant.clone()), problem: None });
        Ok(())
    }

    fn disconnect(&self) -> Result<bool, String> {
        let mut told = self.told.lock().unwrap();
        told.calls.push("disconnect".into());
        Ok(told.entry.take().is_some())
    }

    fn skills(&self) -> PathBuf {
        self.skills.clone()
    }
}

fn active(room: &Room) -> Vec<Grant> {
    Grants::of(&room.root()).list().into_iter().filter(Grant::is_active).collect()
}

/// Opens the page where programs are connected.
fn to_page(app: &mut Harness<'static, App>) {
    go(app, AgentPlace::Connect);
}

fn go(app: &mut Harness<'static, App>, place: AgentPlace) {
    app.state_mut().shell.run(Cmd::Go(Route::Agents(place)));
    app.run_steps(4);
}

fn settle_vouy(room: &mut Room) -> State {
    room.until("Vouy", |r| r.shell().agents.vouy.work().is_none().then_some(()));
    room.app.run_steps(2);
    vouy::state(&room.app.state().shell)
}

fn settings(name: &str) -> (Room, Arc<Pretend>) {
    let mut room = Room::new(name, |ws| drop(roadmap(ws)));
    let host = Pretend::ready(&mut room);
    to_page(&mut room.app);
    room.app.run_steps(2);
    settle_vouy(&mut room);
    (room, host)
}

#[test]
fn vouy_is_connected_and_disconnected_from_the_settings() {
    let (mut room, host) = settings("vouy-connect");
    assert!(active(&room).is_empty());
    room.click(Role::Button, "Connect Vouy");
    assert!(room.sees("Connect to Vouy"));
    room.click(Role::Button, "Connect");
    let State::Connected(grant) = settle_vouy(&mut room) else { panic!("not connected") };
    let now = active(&room);
    assert_eq!((now.len(), &now[0].id, now[0].name.as_str()), (1, &grant, "Vouy"));
    assert_eq!(
        (now[0].access.level, now[0].access.tasks, now[0].access.notes),
        (Level::Edit, Level::Edit, Level::View)
    );
    assert!(!now[0].access.may_delete);

    room.click(Role::Button, "Add the guide for Vouy");
    assert!(room.dir.join("skills/aevora-guide/SKILL.md").is_file());

    room.click(Role::Button, "Disconnect Vouy");
    assert!(active(&room).is_empty(), "the access ends before Vouy answers");
    assert_eq!(settle_vouy(&mut room), State::Ready("0.0.20".into()));
    assert!(!room.dir.join("skills/aevora-guide").exists());
    assert_eq!(host.told.lock().unwrap().calls, [format!("connect {grant}"), "disconnect".into()]);
}

#[test]
fn a_connection_that_fails_leaves_no_access_behind() {
    let (mut room, host) = settings("vouy-fails");
    host.tell(|t| t.refuses = Some("Vouy did not add Aevora: the list is locked".into()));
    vouy::connect(room.shell(), everything()).unwrap();
    assert_eq!(settle_vouy(&mut room), State::Problem("Vouy did not add Aevora: the list is locked".into()));
    assert!(active(&room).is_empty());
    host.tell(|t| t.refuses = None);
    vouy::connect(room.shell(), everything()).unwrap();
    assert!(matches!(settle_vouy(&mut room), State::Connected(_)));
    assert_eq!(active(&room).len(), 1);
}

#[test]
fn connecting_again_uses_the_same_access() {
    let (mut room, host) = settings("vouy-again");
    vouy::connect(room.shell(), everything()).unwrap();
    let State::Connected(grant) = settle_vouy(&mut room) else { panic!("not connected") };
    host.tell(|t| t.broken = Some("Vouy could not start Aevora: no such file".into()));
    vouy::look(room.shell());
    assert!(matches!(settle_vouy(&mut room), State::Problem(p) if p.contains("no such file")));
    assert!(room.sees("Try again to connect Vouy"));
    host.tell(|t| t.broken = None);
    let less = Access { tasks: Level::None, ..everything() };
    vouy::connect(room.shell(), less.clone()).unwrap();
    assert_eq!(settle_vouy(&mut room), State::Connected(grant.clone()));
    let now = active(&room);
    assert_eq!((now.len(), &now[0].id, &now[0].access), (1, &grant, &less));

    // The entry was made for another workspace since.
    host.tell(|t| t.entry = Some(Entry { grant: Id::parse("g_other"), problem: None }));
    vouy::look(room.shell());
    assert_eq!(settle_vouy(&mut room), State::Elsewhere);
    assert!(room.sees("Connect here instead"));
}

#[test]
fn a_missing_or_old_vouy_is_said_in_plain_words() {
    let (mut room, host) = settings("vouy-missing");
    host.tell(|t| t.status = Some(VouyStatus::Missing));
    vouy::look(room.shell());
    settle_vouy(&mut room);
    assert!(room.app.query_by_label_contains("It was not found on this computer").is_some());
    host.tell(|t| t.status = Some(VouyStatus::TooOld { version: "0.0.3".into() }));
    room.click(Role::Button, "Look again");
    settle_vouy(&mut room);
    assert!(room.app.query_by_label_contains("Version 0.0.3 is too old").is_some());
}

// The page

#[test]
fn another_app_gets_its_settings_and_its_rights_can_be_changed() {
    let (mut room, _host) = settings("agents-other");
    let canvas = room.shell().ws.boards.list()[0].info.id.clone();
    room.click(Role::Button, "Add another app");
    room.app.get_by_role(Role::TextInput).type_text("Quill");
    room.app.run_steps(2);
    room.click(Role::Button, "Add");
    let grant = active(&room).pop().unwrap();
    assert_eq!((grant.name.as_str(), grant.access.level), ("Quill", Level::View));
    let text = words(&room.app.get_by_label_contains("mcpServers"));
    assert!(text.contains(grant.id.as_str()) && text.contains("--workspace"), "{text}");
    room.click(Role::Button, "Copy");
    assert!(room.toasts().contains(&"Copied.".into()));
    room.click(Role::Button, "Done");

    room.click(Role::Button, "Change what Quill may do");
    room.click(Role::RadioButton, "Chosen");
    assert!(room.sees("Choose at least one canvas."));
    room.click(Role::ListItem, "Roadmap");
    room.click(Role::Button, "Save");
    let now = active(&room).pop().unwrap();
    assert_eq!(now.access.canvases, Canvases::Only(vec![canvas]));

    room.click(Role::Button, "More for Quill");
    room.click(Role::MenuItem, "Take access away");
    assert_eq!(active(&room).len(), 1, "it asks first");
    room.click(Role::Button, "Take away");
    assert!(active(&room).is_empty());
    assert!(room.sees("No agent has access yet."));
}

// Screenshots

/// Two weeks of work with agents, so that lists look like they do in use.
fn busy_weeks(room: &mut Room) -> Id {
    let ws = &mut room.shell().ws;
    let (canvas, _) = roadmap(ws);
    for title in ["Kitchen renovation", "Reading list 2027", "Onboarding for new volunteers", "Garden plan"] {
        ws.boards.create(Info::new(title));
    }
    let mut free = everything();
    (free.may_delete, free.tasks, free.notes) = (true, Level::None, Level::View);
    let quill = room.let_in("Quill for research", free);
    let few = Access { level: Level::View, tasks: Level::None, notes: Level::None, ..everything() };
    room.let_in("Backup script", Access { canvases: Canvases::Only(vec![canvas.clone()]), ..few });
    vouy::connect(room.shell(), Access { notes: Level::View, ..everything() }).unwrap();
    let State::Connected(vouy) = settle_vouy(room) else { panic!("not connected") };
    let (mut vouy, mut quill) = (room.agent(&vouy), room.agent(&quill));
    room.ok(&mut vouy, "get_canvas", json!({"canvas": canvas}));
    room.ok(&mut vouy, "apply_canvas_changes", changes(&canvas));
    let outline = "- Launch\n  - Website\n    - Pictures\n  - Press\n  - Party";
    let ops = json!([{"op": "mind_map", "outline": outline}]);
    let made = room.ok(&mut quill, "create_canvas", json!({"title": "Launch plan", "ops": ops}));
    let task = json!({"kind": "task", "title": "Ask Mira about the venue"});
    room.ok(&mut vouy, "save_items", json!({"items": [task]}));
    room.fails(&mut vouy, "save_items", json!({"items": [{"kind": "note", "title": "Notes", "text": "x"}]}));
    let undone = room.ok(&mut quill, "apply_canvas_changes", changes(&canvas));
    let tx = Id::parse(undone["tx"].as_str().unwrap()).unwrap();
    take_back(room.shell(), &[Step::OnCanvas { canvas: canvas.clone(), tx }]);
    room.ok(&mut quill, "search_workspace", json!({"query": "lake"}));
    Id::parse(made["canvas"].as_str().unwrap()).unwrap()
}

fn studio(name: &str, size: [f32; 2], config: Config) -> (Room, Arc<Pretend>) {
    let mut room = Room::with(name, size, config, |_| {});
    let host = Pretend::ready(&mut room);
    to_page(&mut room.app);
    room.app.run_steps(2);
    settle_vouy(&mut room);
    (room, host)
}

fn clean(room: &mut Room) {
    room.shell().toasts = Default::default();
    room.app.run_steps(3);
}

#[test]
fn the_page_looks_right() {
    let (mut room, _host) = studio("agents-shots", [1180.0, 1130.0], Config::default());
    shot(&mut room.app, "agents-first");
    busy_weeks(&mut room);
    clean(&mut room);
    shot(&mut room.app, "agents-page");
    room.app.get_by_label("Change what Backup script may do").click();
    room.app.run_steps(3);
    shot(&mut room.app, "agents-rights");
    room.click(Role::Button, "Cancel");
    room.click(Role::Button, "More for Quill for research");
    shot(&mut room.app, "agents-menu");
    room.click(Role::MenuItem, "Show the settings");
    shot(&mut room.app, "agents-settings");
    room.click(Role::Button, "Done");
    go(&mut room.app, AgentPlace::Everything);
    shot(&mut room.app, "agents-runs");
    go(&mut room.app, AgentPlace::One("Quill for research".into()));
    shot(&mut room.app, "agents-one");
    turn(room.shell(), false);
    room.app.run_steps(3);
    shot(&mut room.app, "agents-off");
}

#[test]
fn the_page_looks_right_when_it_is_narrow_light_or_large() {
    let light = Config { theme: ThemeChoice::Light, ..Config::default() };
    let (mut room, host) = studio("agents-narrow", [480.0, 1130.0], light.clone());
    busy_weeks(&mut room);
    clean(&mut room);
    shot(&mut room.app, "agents-page-narrow");
    host.tell(|t| t.broken = Some("Vouy could not start Aevora: the program was moved.".into()));
    vouy::look(room.shell());
    settle_vouy(&mut room);
    room.app.get_by_label("Add another app").click();
    room.app.run_steps(3);
    shot(&mut room.app, "agents-other-narrow");

    let (mut room, _host) = studio("agents-large", [1600.0, 1130.0], Config { zoom: 1.5, ..light });
    busy_weeks(&mut room);
    clean(&mut room);
    shot(&mut room.app, "agents-page-large");
}

#[test]
fn the_card_and_the_messages_look_right() {
    for (theme, size, name) in [
        (ThemeChoice::Dark, [1180.0, 760.0], "dark"),
        (ThemeChoice::Light, [1180.0, 760.0], "light"),
        (ThemeChoice::Light, [480.0, 620.0], "narrow"),
    ] {
        let config = Config { theme, ..Config::default() };
        let (mut room, _host) = studio(&format!("agents-card-{name}"), size, config);
        let launch = busy_weeks(&mut room);
        room.shell().run(Cmd::Go(Route::Home(None)));
        let grant = active(&room).into_iter().find(|g| g.name == "Vouy").unwrap().id;
        let mut vouy = room.agent(&grant);
        let roadmap = room.shell().ws.boards.list().iter().find(|s| s.info.title == "Roadmap").unwrap().info.id.clone();
        for _ in 0..2 {
            room.ok(&mut vouy, "apply_canvas_changes", changes(&roadmap));
        }
        room.app.run_steps(3);
        assert!(room.toasts().contains(&"Vouy changed 6 things in Roadmap".into()), "{:?}", room.toasts());
        shot(&mut room.app, &format!("agents-toasts-{name}"));
        clean(&mut room);
        let ws = &mut room.shell().ws;
        let all = |b: &Board| b.nodes().map(|n| n.id.clone()).collect::<Vec<Id>>();
        let ids = ws.boards.peek(&launch, all).unwrap();
        let one = vouy.call("delete_canvas_objects", removal(&launch, &ids));
        room.wait_for_card();
        let ws = &mut room.shell().ws;
        let ids = ws.boards.peek(&roadmap, all).unwrap();
        let two = vouy.call("delete_canvas_objects", removal(&roadmap, &ids[..2]));
        room.until("both", |r| (r.questions() == 2).then_some(()));
        room.app.run_steps(2);
        shot(&mut room.app, &format!("agents-card-{name}"));
        room.click(Role::Button, "Refuse");
        room.hear(&mut vouy, one);
        room.wait_for_card();
        shot(&mut room.app, &format!("agents-card-short-{name}"));
        room.click(Role::Button, "Look first");
        room.app.run_steps(2);
        shot(&mut room.app, &format!("agents-pill-{name}"));
        room.click(Role::Button, "Answer");
        room.wait_for_card();
        room.click(Role::Button, "Refuse");
        room.hear(&mut vouy, two);
    }
}
