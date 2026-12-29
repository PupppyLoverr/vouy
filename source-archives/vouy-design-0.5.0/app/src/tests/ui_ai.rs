//! The AI bar with a stand-in agent, from the first word to the undo.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use serde_json::{Value, json};
use vouy_design_agents::chats::{Item, State, Undo};
use vouy_design_agents::{Agent, AgentId, Model, Note, Progress, ReasoningLevel, Said, acp_registry};
use vouy_design_core::bridge::OpenRequest;
use vouy_design_core::doc::NodeId;
use vouy_design_core::ops::Write;
use vouy_design_core::prefs::ThemeChoice;

use super::shell::{place, press_at, pull};
use super::{at, blank, home, md, open};
use crate::commands::{AiCmd, Cmd};
use crate::overlays::menus::Menu;
use crate::panels::right::Key;
use crate::workspace::Workspace;

/// The program of the stand-in agent, which `cargo test --workspace` builds.
fn program() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let name = format!("stand-in{}", std::env::consts::EXE_SUFFIX);
    exe.ancestors().skip(1).map(|d| d.join(&name)).find(|p| p.is_file()).expect("run `cargo build -p vouy-design-agents --bin stand-in` first")
}

fn agent(id: AgentId, name: &str, installed: bool, locked: bool) -> Agent {
    Agent { id, name: name.into(), installed, locked, install: (!installed).then(|| format!("npm install -g {}", id.as_str())), hint: None, icon: None }
}

fn model(id: &str, label: &str) -> Model {
    serde_json::from_value(json!({
        "id": id, "label": label, "description": null, "provider": null,
        "reasoningLevels": ["low", "medium", "high", "xhigh", "max"],
        "options": [
            {"id": "fastMode", "label": "Fast mode", "choices": [{"id": "off", "label": "Off"}, {"id": "on", "label": "On"}], "defaultChoice": "off"},
            {"id": "contextWindow", "label": "Context window", "choices": [{"id": "200k", "label": "Standard"}, {"id": "1m", "label": "1M"}], "defaultChoice": "200k"}
        ],
        "default": id == "big"
    }))
    .unwrap()
}

fn cast() -> Vec<Agent> {
    use AgentId::*;
    let here = [(Vouy, "Vouy", false), (ClaudeCode, "Claude Code", true), (Codex, "Codex", true), (Cursor, "Cursor", false), (Opencode, "OpenCode", true)];
    let away = [(Grok, "Grok"), (Pi, "Pi"), (Omp, "Oh My Pi"), (Muse, "Muse"), (Devin, "Devin"), (Fx, "fx"), (Hermes, "Hermes"), (Antigravity, "Antigravity")];
    here.map(|(id, name, locked)| agent(id, name, true, locked)).into_iter().chain(away.map(|(id, name)| agent(id, name, false, false))).collect()
}

/// Opens the bar with agents that are only names.
fn dressed(this: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<Workspace>) {
    this.run(Cmd::Ai(AiCmd::Bar), window, cx);
    this.ai_note(Note::Catalog(cast()), cx);
    let models = vec![model("big", "Opus 5.6"), model("mid", "Sonnet 5.6"), model("small", "Haiku 5.5"), model("old", "Opus 5.5")];
    this.ai_note(Note::Models { agent: AgentId::ClaudeCode, models: Ok(models) }, cx);
}

/// Opens the bar with the stand-in as its agent.
fn staffed(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> AgentId {
    let id = view.update(cx, |this, cx| {
        this.ai.program = Some(program());
        this.agents(cx);
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| drop(acp_registry::add_own("Stand-in", &format!("\"{}\" acp", program().display()), "").unwrap()));
        AgentId::from_slug(&format!("acp.{}", acp_registry::records()[0].id)).unwrap()
    });
    cx.simulate_keystrokes(&format!("{}-l", md()));
    view.update(cx, |this, cx| {
        this.prefs.ai.allowed = vec![id.as_str().into()];
        this.ai_note(Note::Catalog(vec![agent(id, "Stand-in", true, false)]), cx);
    });
    cx.run_until_parked();
    id
}

/// Hands the window what the agents have sent since the last time.
fn listen(view: &Entity<Workspace>, cx: &mut VisualTestContext) {
    loop {
        let more = view.update(cx, |this, cx| {
            let note = this.ai.notes.as_mut().and_then(|n| n.try_recv().ok());
            note.map(|n| this.ai_note(n, cx)).is_some()
        });
        if !more {
            return;
        }
    }
}

fn wait(view: &Entity<Workspace>, cx: &mut VisualTestContext, what: &str, done: impl Fn(&Workspace) -> bool) {
    for _ in 0..3000 {
        listen(view, cx);
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        if view.read_with(cx, |this, _| done(this)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{what}: {:?}", view.read_with(cx, |this, _| this.ai.chat().map(|c| c.items.clone())));
}

fn ask(cx: &mut VisualTestContext, text: &str) {
    press_at(cx, "ai-bar");
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
}

fn steps(view: &Entity<Workspace>, cx: &mut VisualTestContext, list: Value) -> String {
    let file = view.read_with(cx, |this, _| match &this.file.path {
        Some(p) => p.file_name().unwrap().to_string_lossy().into_owned(),
        None => format!("{}.vouydesign", this.ed.doc.name),
    });
    format!("Do: {}", list.to_string().replace("FILE", &file))
}

fn write(markup: &str) -> Value {
    json!({"tool": "design_write", "args": {"file": "FILE", "markup": markup, "doing": "Adding the trail cards"}})
}

fn named(view: &Entity<Workspace>, cx: &mut VisualTestContext, name: &str) -> Vec<NodeId> {
    view.read_with(cx, |this, _| this.ed.doc.nodes.values().filter(|n| n.name == name).map(|n| n.id).collect())
}

fn words(this: &Workspace) -> String {
    this.ai.chat().into_iter().flat_map(|c| &c.items).filter_map(|i| if let Item::Text { text } = i { Some(text.as_str()) } else { None }).collect()
}

fn ended(this: &Workspace) -> bool {
    this.ai.runs.is_empty() && matches!(this.ai.chat().and_then(|c| c.items.last()), Some(Item::End { .. }))
}

#[gpui::test]
fn the_bar_takes_the_place_of_the_tools_and_gives_it_back(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    press_at(cx, "ai");
    assert!(cx.debug_bounds("ai").is_none());
    let (bar, rail) = (place(cx, "ai-bar"), place(cx, "rail"));
    assert_eq!(bar.size.width, px(600.));
    assert!(rail.right() < bar.left() && rail.size.height > px(300.));
    // Typing goes to the bar, and the keys of the tools work again from the canvas.
    cx.simulate_input("r");
    view.read_with(cx, |this, cx| assert_eq!(this.draft_text(Key::AiText, cx), "r"));
    press_at(cx, "rail-more-2");
    view.read_with(cx, |this, _| assert_eq!(this.menu.unwrap().0, Menu::Tools(2)));
    assert!(place(cx, "menu").left() >= rail.right());
    cx.simulate_keystrokes("escape");
    // Shift and Enter make the bar higher, and it grows upwards.
    press_at(cx, "ai-bar");
    cx.simulate_keystrokes("shift-enter shift-enter");
    let high = place(cx, "ai-bar");
    assert!(high.size.height > bar.size.height && high.bottom() == bar.bottom(), "{high:?}");
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("ai-bar").is_none());
    place(cx, "ai");
    // What was typed waits for the next time.
    cx.simulate_keystrokes(&format!("{}-l", md()));
    view.read_with(cx, |this, cx| assert_eq!(this.draft_text(Key::AiText, cx), "r\n\n"));
    press_at(cx, "ai-close");
    view.read_with(cx, |this, _| assert!(!this.ai.open));
}

#[gpui::test]
fn the_smallest_window_holds_the_bar_and_the_tools(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(720.), px(480.)));
    view.update_in(cx, |this, window, cx| {
        dressed(this, window, cx);
        cx.notify();
    });
    let (bar, rail, close) = (place(cx, "ai-bar"), place(cx, "rail"), place(cx, "ai-close"));
    assert!(bar.left() >= rail.right() && close.right() <= px(720.), "{bar:?} {rail:?} {close:?}");
    assert!(rail.top() >= px(44.) && rail.bottom() <= px(480.));
    for name in ["ai-add", "ai-design", "ai-model", "ai-send"] {
        let b = place(cx, name);
        assert!(b.left() >= bar.left() && b.right() <= bar.right(), "{name}");
    }
    press_at(cx, "ai-model");
    press_at(cx, "all-models");
    let menu = place(cx, "menu");
    assert!(menu.top() >= px(0.) && menu.bottom() <= bar.top(), "{menu:?}");
}

#[gpui::test]
fn a_model_is_picked_as_in_the_list_of_zeron(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    view.update_in(cx, dressed);
    // Vouy cannot be kept to the design tools, so the first agent that can be is taken.
    view.read_with(cx, |this, _| assert_eq!(this.ai.chat().unwrap().agent, AgentId::ClaudeCode.as_str()));
    press_at(cx, "ai-model");
    let level = |this: &Workspace| this.ai.chat().unwrap().level;
    view.read_with(cx, |this, _| assert_eq!(level(this), Some(ReasoningLevel::Medium)));
    let slider = place(cx, "level");
    pull(cx, slider.center(), (400., 0.), Modifiers::default());
    view.read_with(cx, |this, _| assert_eq!(level(this), Some(ReasoningLevel::Max)));
    press_at(cx, "fast");
    press_at(cx, "option-contextWindow");
    press_at(cx, "choice-1");
    press_at(cx, "at-once");
    press_at(cx, "team-6");
    view.read_with(cx, |this, _| {
        let chat = this.ai.chat().unwrap();
        assert_eq!((chat.options["fastMode"].as_str(), chat.options["contextWindow"].as_str(), this.team()), (Some("on"), Some("1m"), 6));
    });
    press_at(cx, "all-models");
    press_at(cx, "star-1");
    cx.simulate_input("haiku");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| {
        assert_eq!(this.ai.chat().unwrap().model.as_deref(), Some("small"));
        assert_eq!((this.prefs.ai.model.as_deref(), this.prefs.ai.starred[0].model.as_str()), (Some("small"), "mid"));
    });
    press_at(cx, "all-models");
    press_at(cx, "tab-starred");
    press_at(cx, "model-0");
    view.read_with(cx, |this, _| assert_eq!(this.ai.chat().unwrap().model.as_deref(), Some("mid")));
}

#[gpui::test]
fn an_agent_with_tools_of_its_own_stays_off_until_it_is_allowed(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    view.update_in(cx, |this, window, cx| {
        dressed(this, window, cx);
        this.ai_note(Note::Catalog(vec![agent(AgentId::Cursor, "Cursor", true, false), agent(AgentId::Grok, "Grok", false, true)]), cx);
        this.ai_new(window, cx);
    });
    press_at(cx, "ai-model");
    press_at(cx, "tab-cursor");
    assert!(cx.debug_bounds("model-0").is_none());
    place(cx, "allow-agent");
    // Sending does not get around it.
    cx.simulate_keystrokes("escape");
    ask(cx, "Draw a card");
    view.read_with(cx, |this, _| assert!(this.ai.runs.is_empty() && this.ai.chat().unwrap().is_empty()));
    press_at(cx, "tab-grok");
    place(cx, "install-agent");
}

#[gpui::test]
fn a_request_draws_live_and_is_undone_from_the_chat(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    staffed(&view, cx);
    let card = |name: &str, x: i32| write(&format!("<col name=\"{name}\" x={x} w=200 p=16 fill=#FFFFFF><text>Hello</text></col>"));
    let list = json!([
        {"tool": "design_title", "args": {"title": "Trail cards"}},
        card("Card", 0), {"sleep": 400}, card("Card two", 300), {"sleep": 1500},
        {"say": "Two **cards**."}
    ]);
    let text = steps(&view, cx, list);
    ask(cx, &text);
    wait(&view, cx, "a cursor", |this| this.ai.hands.first().is_some_and(|h| !h.ids.is_empty()));
    view.read_with(cx, |this, _| assert!(this.is_busy() && this.shows_chat() && this.hand_on(this.ai.hands[0].ids[0]).is_some()));
    place(cx, "chat");
    place(cx, "working");
    wait(&view, cx, "the second card", |this| this.ed.doc.nodes.values().any(|n| n.name == "Card two"));
    // The person renames a layer while the agent works.
    let mine = named(&view, cx, "Card")[0];
    view.update(cx, |this, _| this.ed.rename(mine, "Mine").unwrap());
    wait(&view, cx, "the end", ended);
    view.read_with(cx, |this, _| {
        let chat = this.ai.chat().unwrap();
        assert_eq!((chat.title.as_str(), words(this).as_str()), ("Trail cards", "Two **cards**."));
        assert!(matches!(chat.items.last(), Some(Item::End { undo: Undo::Can, stopped: false, .. })));
        assert!(chat.items.iter().any(|i| matches!(i, Item::Tool { ours: true, state: State::Done, .. })));
        assert!(this.ai.hands.is_empty());
    });
    // It is kept, and folds to a line with its title.
    let id = view.read_with(cx, |this, _| this.ai.chat().unwrap().id.clone());
    assert!(find(&home(), &id));
    press_at(cx, "fold-chat");
    place(cx, "chat-strip");
    press_at(cx, "show-chat");
    press_at(cx, "undo-run");
    assert_eq!(named(&view, cx, "Card two").len(), 0);
    assert_eq!(named(&view, cx, "Mine").len(), 1, "what the person changed stays");
    view.read_with(cx, |this, _| assert!(matches!(this.ai.chat().unwrap().items.last(), Some(Item::End { undo: Undo::Taken, .. }))));
    // The undo is one step of the document.
    cx.simulate_keystrokes("escape escape");
    cx.simulate_keystrokes(&format!("{}-z", md()));
    assert_eq!(named(&view, cx, "Card two").len(), 1);
}

fn find(dir: &Path, name: &str) -> bool {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|f| f.file_name().to_string_lossy().contains(name) || (f.path().is_dir() && find(&f.path(), name)))
}

#[gpui::test]
fn a_change_waits_while_the_person_draws(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    staffed(&view, cx);
    let text = steps(&view, cx, json!([{"sleep": 700}, write("<col name=\"Card\" x=600 w=100 h=100 fill=#FFFFFF/>")]));
    ask(cx, &text);
    press_at(cx, "fold-chat");
    let start = at(&view, cx, 100., 100.);
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(start, gpui::MouseButton::Left, Modifiers::default());
    cx.simulate_keystrokes("r");
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(start + point(px(80.), px(80.)), gpui::MouseButton::Left, Modifiers::default());
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(10));
        listen(&view, cx);
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
    }
    assert!(named(&view, cx, "Card").is_empty());
    cx.simulate_mouse_up(start + point(px(80.), px(80.)), gpui::MouseButton::Left, Modifiers::default());
    wait(&view, cx, "the end", ended);
    assert_eq!(named(&view, cx, "Card").len(), 1);
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children.len(), 2));
}

#[gpui::test]
fn agents_are_stopped_and_what_was_typed_meanwhile_comes_back(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    staffed(&view, cx);
    let text = steps(&view, cx, json!([write("<col name=\"Card\" w=100 h=100 fill=#FFFFFF/>"), {"sleep": 60000}]));
    ask(cx, &text);
    wait(&view, cx, "the card", |this| this.ed.doc.nodes.values().any(|n| n.name == "Card"));
    // A file goes along only with a new request, so this one waits.
    let file = home().join("notes.txt");
    std::fs::write(&file, "x").unwrap();
    view.update(cx, |this, cx| this.ai_attach(vec![file], cx));
    ask(cx, "Later");
    ask(cx, "And this");
    view.read_with(cx, |this, _| assert_eq!(this.ai.runs[0].next.len(), 2));
    press_at(cx, "ai-send");
    wait(&view, cx, "the stop", |this| this.ai.runs.is_empty());
    view.read_with(cx, |this, cx| {
        assert_eq!(this.draft_text(Key::AiText, cx), "Later\n\nAnd this");
        assert!(matches!(this.ai.chat().unwrap().items.last(), Some(Item::End { stopped: true, undo: Undo::Can, .. })));
    });
    assert_eq!(named(&view, cx, "Card").len(), 1);
}

#[gpui::test]
fn chats_belong_to_a_design_and_go_with_it(cx: &mut TestAppContext) {
    let dir = home().join(format!("chats-{}", vouy_design_agents::chats::new_run()));
    std::fs::create_dir_all(&dir).unwrap();
    let (view, cx) = blank(cx);
    staffed(&view, cx);
    let text = steps(&view, cx, json!([{"tool": "design_title", "args": {"title": "First"}}, write("<col name=\"Card\" w=100 h=100 fill=#FFFFFF/>")]));
    ask(cx, &text);
    wait(&view, cx, "the end", ended);
    let path = dir.join("Trips.vouydesign");
    view.update(cx, |this, cx| this.save_to(path.clone(), false, cx));
    cx.run_until_parked();
    press_at(cx, "new-chat");
    view.read_with(cx, |this, _| assert!(this.ai.chat().unwrap().is_empty()));
    let text = steps(&view, cx, json!([{"tool": "design_title", "args": {"title": "Second"}}, {"say": "Done."}]));
    ask(cx, &text);
    wait(&view, cx, "the second end", ended);
    press_at(cx, "chat-title");
    press_at(cx, "past-1");
    view.read_with(cx, |this, _| assert_eq!(this.ai.chat().unwrap().title, "First"));

    // Another window finds them again, and the undo still works there.
    let mut other = cx.cx.clone();
    let (view, cx) = open(OpenRequest { path: Some(path), ..Default::default() }, &mut other);
    cx.simulate_keystrokes(&format!("{}-l", md()));
    press_at(cx, "chat-title");
    press_at(cx, "past-1");
    press_at(cx, "undo-run");
    assert!(named(&view, cx, "Card").is_empty());
}

#[gpui::test]
fn a_cursor_can_be_followed_and_its_agent_stopped(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    staffed(&view, cx);
    let far = "<col name=\"Far\" x=4000 y=3000 w=300 h=300 fill=#FFFFFF/>";
    let text = steps(&view, cx, json!([write("<col name=\"Card\" w=200 h=200 fill=#FFFFFF/>"), {"sleep": 1500}, write(far), {"sleep": 60000}]));
    ask(cx, &text);
    wait(&view, cx, "the card", |this| this.ai.hands.first().is_some_and(|h| !h.ids.is_empty()));
    press_at(cx, "fold-chat");
    view.update(cx, |this, cx| {
        let hand = &this.ai.hands[0];
        let p = this.ed.bounds(hand.ids[0]).unwrap();
        let p = this.at(vouy_design_core::doc::Vec2::new(p.x + p.w * 0.6 + 3., p.y + p.h * 0.6 + 5.));
        let e = gpui::MouseDownEvent { position: p, click_count: 1, ..Default::default() };
        assert!(this.hand_down(&e, cx));
    });
    press_at(cx, "hand-follow");
    wait(&view, cx, "the far card", |this| this.ed.doc.nodes.values().any(|n| n.name == "Far"));
    let far = named(&view, cx, "Far")[0];
    wait(&view, cx, "the view goes there", move |this| {
        let (b, free) = (
            this.view.to_screen({
                let b = this.ed.bounds(far).unwrap();
                vouy_design_core::doc::Vec2::new(b.x, b.y)
            }),
            this.free(),
        );
        free.contains(b)
    });
    view.update(cx, |this, cx| {
        let (run, member) = this.ai.follow.unwrap();
        this.menu = Some((Menu::Hand(run, member as u8), point(px(400.), px(300.))));
        cx.notify();
    });
    press_at(cx, "hand-stop");
    wait(&view, cx, "the stop", |this| this.ai.runs.is_empty());
}

#[gpui::test]
fn several_agents_build_screens_side_by_side(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    staffed(&view, cx);
    let markup: String = (0..4).map(|i| format!("<col name=\"Screen {i}\" x={} w=390 h=844 fill=#FFFFFF/>", i * 500)).collect();
    let frames =
        view.update(cx, |this, _| this.ed.write_markup(&markup, Write::Into { parent: this.ed.page(), index: None }, &Default::default()).unwrap().roots);
    let file = view.read_with(cx, |this, _| format!("{}.vouydesign", this.ed.doc.name));
    let fill = |i: usize| -> Vec<Value> {
        let row = json!({"tool": "design_write", "args": {"file": file, "parent": frames[i].0, "markup": format!("<text name=\"By {i}\">Hi</text>"), "doing": "Adding the rows"}});
        vec![row.clone(), json!({"sleep": 700}), row, json!({"sleep": 700})]
    };
    let helpers: Vec<Value> =
        (1..4).map(|i| json!({"task": format!("Do: {}", Value::from(fill(i))), "label": format!("Screen {i}"), "frames": [frames[i].0]})).collect();
    let wait_one = json!({"tool": "design_team_wait", "args": {}});
    let mut list = vec![json!({"tool": "design_team_start", "args": {"helpers": helpers}})];
    list.extend(fill(0));
    list.extend([wait_one.clone(), wait_one.clone(), wait_one]);
    ask(cx, &format!("Do: {}", Value::from(list)));
    wait(&view, cx, "four cursors", |this| this.ai.hands.len() == 4);
    wait(&view, cx, "the end", ended);
    for (i, frame) in frames.iter().enumerate() {
        let inside: Vec<String> = view.read_with(cx, |this, _| this.ed.doc.nodes[frame].children.iter().map(|c| this.ed.doc.nodes[c].name.clone()).collect());
        assert_eq!(inside, vec![format!("By {i}"); 2]);
    }
    view.read_with(cx, |this, _| {
        let items = &this.ai.chat().unwrap().items;
        assert_eq!(items.iter().filter(|i| matches!(i, Item::Helper { state: State::Done, .. })).count(), 3, "{items:?}");
    });
    // All of it is one step.
    view.update(cx, |this, _| assert!(this.ed.undo().unwrap() && frames.iter().all(|f| this.ed.doc.nodes[f].children.is_empty())));
}

/// Shows a chat as it looks while four agents work.
fn scene(this: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<Workspace>) {
    dressed(this, window, cx);
    let mut roots = Vec::new();
    for (i, name) in ["Trails", "Map", "Trip", "Profile"].into_iter().enumerate() {
        let markup = format!(
            "<col name=\"{name}\" x={} w=300 h=560 p=20 gap=12 radius=28 fill=#FFFFFF><text size=26 weight=700 color=#111111>{name}</text><box name=\"Card\" w=260 h=150 radius=18 fill=#E4EBDD/><box name=\"Row\" w=260 h=64 radius=14 fill=#F1F1EF/><box name=\"Row\" w=260 h=64 radius=14 fill=#F1F1EF/></col>",
            i * 340
        );
        roots.push(this.ed.write_markup(&markup, Write::Into { parent: this.ed.page(), index: None }, &Default::default()).unwrap().roots[0]);
    }
    this.ed.select([]);
    let run = this.ai.play(cx);
    let say = |this: &mut Workspace, what: Said, cx: &mut gpui::Context<Workspace>| this.ai_note(Note::Said { run, member: 0, what }, cx);
    this.ai_note(Note::Title { run, title: "Trail app, four screens".into() }, cx);
    say(this, Said::Thought("The app needs a list, a map, a trip and a profile.".into()), cx);
    say(
        this,
        Said::Text(
            "I set up the colors first, then four agents build one screen each. They share these:\n\n- **Moss** for actions\n- `16 px` between cards".into(),
        ),
        cx,
    );
    say(this, Said::Tool { id: 1, tool: "design_colors".into(), subject: "Setting up styles".into() }, cx);
    say(this, Said::ToolDone { id: 1, failed: None }, cx);
    say(
        this,
        Said::Plan(vec![
            ("Colors and type".into(), Progress::Done),
            ("Four screens".into(), Progress::Working),
            ("Check the result".into(), Progress::Waiting),
        ]),
        cx,
    );
    let doing = ["Adding the trail cards", "Drawing the map", "Placing the photos", "Setting the type"];
    let path = this.ai.runs[0].path().to_path_buf();
    for (i, task) in doing.into_iter().enumerate() {
        if i > 0 {
            this.ai_note(Note::Joined { run, member: i, task: task.into() }, cx);
        }
        let ids = vec![this.ed.doc.get(roots[i]).unwrap().children[1]];
        this.ai_note(Note::Point { run, member: i, path: path.clone(), ids, text: task.into() }, cx);
    }
}

/// Saves pictures of this file's surfaces when `VOUY_DESIGN_SHOTS` names a folder. Needs a Vulkan driver.
#[test]
fn pictures_of_the_bar() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(|d| PathBuf::from(d).join("ai")) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    const WIDE: (f32, f32) = (1280., 820.);
    let shots: [(&str, (f32, f32), Setup); 9] = [
        ("1-tools", WIDE, |_, _, _| {}),
        ("2-bar", WIDE, dressed),
        ("3-model", WIDE, |this, window, cx| {
            dressed(this, window, cx);
            this.menu = Some((Menu::Models, point(px(900.), px(750.))));
        }),
        ("4-list", WIDE, |this, window, cx| {
            dressed(this, window, cx);
            this.ai.show_list(AgentId::ClaudeCode);
            this.menu = Some((Menu::Models, point(px(900.), px(750.))));
        }),
        ("5-files", WIDE, |this, window, cx| {
            dressed(this, window, cx);
            this.ai.set_designs(["Trail app", "Website", "Icons"].map(|n| PathBuf::from(format!("/home/x/{n}.vouydesign"))).into());
            this.menu = Some((Menu::Designs, point(px(380.), px(750.))));
        }),
        ("6-chat", WIDE, scene),
        ("7-folded", WIDE, |this, window, cx| {
            scene(this, window, cx);
            this.ai.folded = true;
        }),
        ("8-small", (720., 480.), scene),
        ("9-off", WIDE, |this, window, cx| {
            dressed(this, window, cx);
            this.ai.show_list(AgentId::Grok);
            this.menu = Some((Menu::Models, point(px(900.), px(750.))));
        }),
    ];
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    for (name, (w, h), setup) in shots {
        for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
            let window = cx.open_window(size(px(w), px(h)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
            cx.run_until_parked();
            cx.update_window(window.into(), |view, window, cx| {
                view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                    crate::theme::Theme::apply(theme, cx);
                    this.ed = crate::workspace::blank(cx);
                    this.tiles.reset();
                    this.prefs = vouy_design_core::prefs::Prefs { theme, ..Default::default() };
                    setup(this, window, cx);
                    this.fit_pending = true;
                    cx.notify();
                })
            })
            .unwrap();
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(16));
                cx.advance_clock(Duration::from_millis(40));
                cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
                cx.run_until_parked();
            }
            let tone = if theme == ThemeChoice::Dark { "dark" } else { "light" };
            cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}-{tone}.png"))).unwrap();
            cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
        }
    }
}
