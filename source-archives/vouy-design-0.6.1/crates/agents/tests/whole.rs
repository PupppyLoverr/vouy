//! Requests from the first word to the undo, with the stand-in agent and a window made of an editor.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use serde_json::{Map, Value, json};
use vouy_design_agents::{AgentId, Agents, End, Note, Order, Said, Saved, acp_registry};
use vouy_design_core::doc::{Document, NodeId};
use vouy_design_core::{Editor, adopt};

const PROGRAM: &str = env!("CARGO_BIN_EXE_stand-in");

type Meddle = Box<dyn FnMut(&mut Editor)>;

struct Window {
    ed: Editor,
    path: PathBuf,
    agents: Agents,
    notes: UnboundedReceiver<Note>,
    /// Runs before each change is put in.
    meddle: Option<Meddle>,
    text: String,
    points: Vec<(usize, String, usize)>,
    joined: Vec<String>,
    left: Vec<Option<String>>,
    title: String,
    session: String,
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vouy-agents-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("folder")).unwrap();
    dir.canonicalize().unwrap()
}

impl Window {
    fn new(name: &str) -> Self {
        let dir = temp(name);
        let (agents, notes) = Agents::new(dir.join("home"), PROGRAM.into(), vec![]);
        Self {
            ed: Editor::blank("Trips"),
            path: dir.join("folder").join("Trips.vouydesign"),
            agents,
            notes,
            meddle: None,
            text: String::new(),
            points: vec![],
            joined: vec![],
            left: vec![],
            title: String::new(),
            session: String::new(),
        }
    }

    fn order(&self, run: u64, steps: Value) -> Order {
        Order {
            run,
            chat: format!("chat{run}"),
            agent: stand_in(),
            model: None,
            level: None,
            options: Map::new(),
            text: format!("Do: {steps}"),
            files: vec![],
            design: self.path.clone(),
            folder: self.path.parent().unwrap().into(),
            selection: vec![],
            resume: None,
            team: 4,
        }
    }

    /// Answers the agents until the request ends.
    fn serve(&mut self) -> End {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        loop {
            let note = runtime
                .block_on(async { tokio::time::timeout(Duration::from_secs(60), self.notes.next()).await })
                .expect("the request takes too long")
                .unwrap();
            match note {
                Note::Open { path, reply } => drop(reply.send((path == self.path).then(|| (self.ed.doc.clone(), self.ed.rev())))),
                Note::Save { run, base, doc, reply, .. } => {
                    if let Some(meddle) = &mut self.meddle {
                        meddle(&mut self.ed);
                    }
                    let merged = adopt::merge(&base, &self.ed.doc, &doc, &BTreeSet::new()).unwrap();
                    self.ed.take_help(merged.doc, run).unwrap();
                    let _ = reply.send(Ok(Saved { state: self.ed.rev(), kept: merged.conflicts.into_iter().map(|c| c.name).collect() }));
                }
                Note::Point { member, text, ids, .. } => self.points.push((member, text, ids.len())),
                Note::Said { member: 0, what: Said::Text(t), .. } => self.text += &t,
                Note::Said { member: 0, what: Said::Session(s), .. } => self.session = s,
                Note::Title { title, .. } => self.title = title,
                Note::Joined { task, .. } => self.joined.push(task),
                Note::Left { failed, .. } => self.left.push(failed),
                Note::Ended { end, .. } => return end,
                _ => {}
            }
        }
    }

    fn named(&self, name: &str) -> Vec<NodeId> {
        self.ed.doc.nodes.values().filter(|n| n.name == name).map(|n| n.id).collect()
    }
}

fn stand_in() -> AgentId {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        acp_registry::add_own("Stand-in", &format!("\"{PROGRAM}\" acp"), "").unwrap();
    });
    acp_registry::records().first().and_then(|r| AgentId::from_slug(&format!("acp.{}", r.id))).unwrap()
}

fn write(markup: &str) -> Value {
    json!({"tool": "design_write", "args": {"file": "Trips.vouydesign", "markup": markup, "doing": "Adding the trail cards."}})
}

fn same(a: &Document, b: &Document) -> bool {
    adopt::changes(a, b).is_empty() && !adopt::others_differ(a, b)
}

#[test]
fn a_request_changes_the_open_design_and_one_undo_takes_it_back() {
    let mut w = Window::new("one");
    let before = w.ed.doc.clone();
    w.agents.start(w.order(
        1,
        json!([
            {"tool": "design_title", "args": {"title": "Trail cards"}},
            write("<col name=\"Card\" w=200 p=16><text>Hello</text></col>"),
            write("<col name=\"Card two\" w=200 p=16 x=300><text>Hello</text></col>"),
            {"say": "Two cards."}
        ]),
    ));
    assert_eq!(w.serve(), End::Done);
    assert_eq!((w.text.as_str(), w.title.as_str()), ("Two cards.", "Trail cards"));
    assert!(!w.session.is_empty());
    assert_eq!((w.named("Card").len(), w.named("Card two").len()), (1, 1));
    assert!(w.points.iter().any(|p| p.1 == "Adding the trail cards" && p.2 > 0), "{:?}", w.points);
    assert!(w.ed.is_dirty() && !w.path.exists());
    assert!(w.ed.undo().unwrap());
    assert!(same(&before, &w.ed.doc) && !w.ed.can_undo() && !w.ed.is_dirty());
    assert!(w.ed.redo().unwrap() && w.named("Card two").len() == 1);
}

#[test]
fn the_person_wins_where_both_change_the_same_layer() {
    let mut w = Window::new("both");
    let id =
        w.ed.write_markup("<col name=\"Mine\" w=100 h=100/>", vouy_design_core::ops::Write::Into { parent: w.ed.page(), index: None }, &Default::default())
            .unwrap()
            .roots[0];
    w.meddle = Some(Box::new(move |ed| drop(ed.rename(id, "Person"))));
    w.agents.start(w.order(
        2,
        json!([
            {"tool": "design_update", "show": true, "args": {"file": "Trips.vouydesign", "ids": [id.0], "name": "Agent"}},
            {"tool": "design_undo", "args": {"file": "Trips.vouydesign"}}
        ]),
    ));
    assert_eq!(w.serve(), End::Done);
    assert_eq!(w.ed.doc.get(id).unwrap().name, "Person");
    assert!(w.text.contains("kept_by_person"), "{}", w.text);
}

#[test]
fn nothing_but_this_design_can_be_changed() {
    let mut w = Window::new("lock");
    let folder = w.path.parent().unwrap().to_path_buf();
    let other = |p: &Path| std::fs::write(p, vouy_design_core::file::encode(&Editor::blank("Other").doc).unwrap()).unwrap();
    let (beside, outside) = (folder.join("Other.vouydesign"), folder.parent().unwrap().join("Secret.vouydesign"));
    other(&beside);
    other(&outside);
    let old = std::fs::read(&beside).unwrap();
    let on = |file: &str| json!({"tool": "design_write", "args": {"file": file, "markup": "<rect w=9 h=9/>"}});
    w.agents.start(w.order(
        3,
        json!([
            on("Other.vouydesign"),
            on("../Secret.vouydesign"),
            on(outside.to_str().unwrap()),
            {"tool": "design_read", "args": {"file": outside.to_str().unwrap()}},
            {"tool": "design_propose", "args": {"file": "Trips.vouydesign", "action": "begin", "title": "x"}},
            {"tool": "design_create", "args": {"file": "Other.vouydesign"}},
            {"ask": "rm -rf ~"},
            {"ask": "vouy_design: design_read", "kind": "other"},
            {"tool": "design_create", "args": {"file": "New.vouydesign"}},
            on("New.vouydesign"),
            {"tool": "design_read", "args": {"file": "Other.vouydesign"}},
            {"say": "end"}
        ]),
    ));
    assert_eq!(w.serve(), End::Done);
    let count = |s: &str| w.text.matches(s).count();
    assert_eq!(count("[design_write:"), 3, "{}", w.text);
    assert_eq!(
        (count("Only the design of this chat"), count("outside the folders"), count("[design_propose:"), count("already exists")),
        (1, 2, 1, 1),
        "{}",
        w.text
    );
    assert!(w.text.contains("[rm -rf ~: no]"), "{}", w.text);
    assert_eq!(std::fs::read(&beside).unwrap(), old);
    assert_eq!(vouy_design_core::file::load(&folder.join("New.vouydesign")).unwrap().doc.nodes.len(), 2);
}

#[test]
fn four_agents_fill_four_frames_without_touching_the_others() {
    let mut w = Window::new("team");
    let frames: Vec<u64> = (0..4)
        .map(|i| {
            let into = vouy_design_core::ops::Write::Into { parent: w.ed.page(), index: None };
            w.ed.write_markup(&format!("<col name=\"Screen {i}\" x={} w=390 h=844/>", i * 470), into, &Default::default()).unwrap().roots[0].0
        })
        .collect();
    let fill = |i: usize| {
        let args = |parent: u64| json!({"file": "Trips.vouydesign", "parent": parent, "markup": format!("<text name=\"By {i}\">Hi</text>")});
        let mut steps: Vec<Value> = (0..5).map(|_| json!({"tool": "design_write", "args": args(frames[i])})).collect();
        // A look over the fence.
        steps.push(json!({"tool": "design_write", "args": args(frames[(i + 1) % 4])}));
        steps.push(json!({"say": format!("Screen {i} is ready.")}));
        Value::from(steps)
    };
    let helper = |i: usize| json!({"task": format!("Fill it. Do: {}", fill(i)), "label": format!("Screen {i}"), "frames": [frames[i]]});
    let wait = json!({"tool": "design_team_wait", "show": true, "args": {}});
    w.agents.start(w.order(
        4,
        json!([
            {"tool": "design_team_start", "args": {"helpers": [helper(1), {"task": "x", "frames": [frames[1]]}]}},
            {"tool": "design_team_start", "args": {"helpers": [helper(1), helper(2), helper(3)]}},
            {"tool": "design_team_start", "args": {"helpers": [{"task": "x", "frames": [frames[0]]}]}},
            {"tool": "design_write", "args": {"file": "Trips.vouydesign", "parent": frames[0], "markup": "<text name=\"By 0\">Hi</text>"}},
            wait, wait, wait, {"say": "All done."}
        ]),
    ));
    assert_eq!(w.serve(), End::Done);
    eprintln!("{}", w.text);
    for (i, frame) in frames.iter().enumerate() {
        let inside: Vec<String> = w.ed.doc.nodes[&NodeId(*frame)].children.iter().map(|c| w.ed.doc.nodes[c].name.clone()).collect();
        assert_eq!(inside, vec![format!("By {i}"); if i == 0 { 1 } else { 5 }], "{}", w.text);
    }
    assert_eq!((w.joined.len(), &w.left), (3, &vec![None; 3]));
    assert!(w.text.contains("belongs to another helper") && w.text.contains("allows 4 agents") && w.text.contains("Screen 3 is ready."), "{}", w.text);
    assert!((1..4).all(|m| w.points.iter().any(|p| p.0 == m)));
    // The frames were made before. All that the team did is one step.
    assert!(w.ed.undo().unwrap() && w.ed.doc.nodes[&NodeId(frames[2])].children.is_empty());
}

#[test]
fn a_stopped_request_changes_nothing_more() {
    let mut w = Window::new("stop");
    w.agents.start(w.order(5, json!([write("<rect name=\"A\" w=9 h=9/>"), {"sleep": 1500}, write("<rect name=\"B\" w=9 h=9/>")])));
    let agents = w.agents.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(900));
        agents.stop(5);
    });
    assert_eq!(w.serve(), End::Stopped);
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!((w.named("A").len(), w.named("B").len()), (1, 0));
    assert!(!w.notes.try_recv().is_ok_and(|n| matches!(n, Note::Save { .. })));
}

#[test]
fn an_agent_that_is_missing_says_so() {
    let mut w = Window::new("missing");
    let mut order = w.order(6, json!([]));
    order.agent = AgentId::Hermes;
    w.agents.start(order);
    assert_eq!(w.serve(), End::Failed("Hermes is not installed on this computer.".into()));
}
