//! An agent proposes changes to the open file, and the person answers in the window.

use serde_json::{Value, json};
use vouy_design_core::Editor;
use vouy_design_core::doc::Node;
use vouy_design_core::paths;
use vouy_design_core::proposals::{Proposals, State};
use vouy_design_core::tools::{Tools, Workspace as Space};

use super::*;

struct Agent {
    path: PathBuf,
    tools: Tools,
}

impl Agent {
    fn new(name: &str) -> Self {
        let dir = home().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.canonicalize().unwrap().join("a.vouydesign");
        let agent = Self { tools: Tools::new(Space::new(vec![dir]).unwrap()), path };
        agent.call("design_create", json!({}));
        agent.call("design_add", json!({"kind": "rectangle", "name": "Box", "x": 100, "y": 100, "w": 80, "h": 60, "fill": "#FF0000"}));
        agent
    }

    fn call(&self, tool: &str, mut args: Value) -> Value {
        args["file"] = json!(self.path);
        self.tools.call(tool, &args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}")).data
    }

    fn propose(&self, title: &str, x: f32, name: &str) -> u32 {
        let number = self.call("design_propose", json!({"action": "begin", "title": title}))["number"].clone();
        let layers = self.call("design_read", json!({"name": "Box"}))["layers"].clone();
        self.call("design_update", json!({"proposal": number, "ids": [layers[0]["id"]], "x": x}));
        self.call("design_add", json!({"proposal": number, "kind": "ellipse", "name": name, "x": 300, "y": 100, "w": 40, "h": 40}));
        self.call("design_propose", json!({"action": "finish", "number": number}));
        number.as_u64().unwrap() as u32
    }

    fn state(&self, number: u32) -> State {
        Proposals::of(&paths::data_dir(), &self.path).get(number).unwrap().state
    }
}

fn shown<'a>(agent: &Agent, cx: &'a mut TestAppContext) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| {
        this.load(&agent.path, cx);
        this.fit_pending = false;
    });
    look(&view, cx);
    (view, cx)
}

/// What the window does every few seconds. The work runs on threads of its own.
fn look(view: &Entity<Workspace>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| view.update(cx, |this, cx| this.watch_proposals(window, cx)));
    cx.run_until_parked();
}

fn press_on(cx: &mut VisualTestContext, name: &'static str) {
    let p = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen")).center();
    cx.simulate_click(p, Modifiers::default());
    cx.run_until_parked();
}

fn names(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| this.ed.page_node().children.iter().map(|id| this.ed.doc.nodes[id].name.clone()).collect())
}

fn x_of(view: &Entity<Workspace>, cx: &mut VisualTestContext, name: &str) -> f32 {
    view.read_with(cx, |this, _| {
        let id = this.ed.page_node().children.iter().copied().find(|id| this.ed.doc.nodes[id].name == name).unwrap();
        this.ed.bounds(id).unwrap().x
    })
}

#[gpui::test]
fn a_proposal_is_looked_at_and_accepted_in_one_step(cx: &mut TestAppContext) {
    let agent = Agent::new("accepted");
    let (view, cx) = shown(&agent, cx);
    assert!(cx.debug_bounds("proposal-bar").is_none());
    let number = agent.propose("Move the box", 200., "Dot");
    look(&view, cx);
    assert!(cx.debug_bounds("proposal-bar").is_some());
    view.read_with(cx, |this, _| assert!(!this.ed.is_dirty() && !this.ed.can_undo(), "nothing changes by itself"));

    press_on(cx, "proposal-look");
    assert!(cx.debug_bounds("proposal-sheet").is_some() && cx.debug_bounds("proposal-bar").is_none());
    press_on(cx, "proposal-later");
    press_on(cx, "proposal-accept");
    assert_eq!((names(&view, cx), x_of(&view, cx, "Box")), (vec!["Box".to_string(), "Dot".into()], 200.));
    assert!(cx.debug_bounds("proposal-bar").is_none());
    assert_eq!(agent.state(number), State::Accepted);
    look(&view, cx);
    assert!(cx.debug_bounds("proposal-bar").is_none());

    view.update(cx, |this, _| {
        assert!(this.ed.is_dirty());
        this.ed.undo().unwrap();
        assert!(!this.ed.can_undo(), "one step");
    });
    assert_eq!((names(&view, cx), x_of(&view, cx, "Box")), (vec!["Box".to_string()], 100.));
}

#[gpui::test]
fn a_rejected_proposal_changes_nothing(cx: &mut TestAppContext) {
    let agent = Agent::new("rejected");
    let number = agent.propose("Move the box", 200., "Dot");
    let (view, cx) = shown(&agent, cx);
    press_on(cx, "proposal-reject");
    assert!(cx.debug_bounds("proposal-bar").is_none());
    view.read_with(cx, |this, _| assert!(!this.ed.is_dirty() && !this.ed.can_undo()));
    assert_eq!((names(&view, cx), agent.state(number)), (vec!["Box".to_string()], State::Rejected));
}

#[gpui::test]
fn a_layer_that_both_changed_needs_an_answer(cx: &mut TestAppContext) {
    let agent = Agent::new("both");
    let (view, cx) = shown(&agent, cx);
    agent.propose("Move the box", 200., "Dot");
    view.update(cx, |this, cx| {
        let id = this.ed.page_node().children[0];
        this.ed.edit_nodes(&[id], |n| n.transform.tx = 150.).unwrap();
        cx.notify();
    });
    look(&view, cx);
    // Accept does not decide this on its own.
    press_on(cx, "proposal-accept");
    assert_eq!((names(&view, cx).len(), x_of(&view, cx, "Box")), (1, 150.));
    assert!(cx.debug_bounds("conflict-0-agent").is_some());
    press_on(cx, "proposal-sheet-accept");
    assert_eq!((names(&view, cx).len(), x_of(&view, cx, "Box")), (2, 150.));

    agent.propose("Move it again", 260., "Other");
    look(&view, cx);
    press_on(cx, "proposal-look");
    press_on(cx, "conflict-0-agent");
    press_on(cx, "proposal-sheet-accept");
    assert_eq!((names(&view, cx).len(), x_of(&view, cx, "Box")), (3, 260.));
}

#[gpui::test]
fn two_agents_are_answered_one_after_the_other(cx: &mut TestAppContext) {
    let agent = Agent::new("two");
    let (first, second) = (agent.propose("One", 100., "First"), agent.propose("Two", 100., "Second"));
    let (view, cx) = shown(&agent, cx);
    press_on(cx, "proposal-accept");
    assert_eq!((agent.state(first), agent.state(second)), (State::Accepted, State::Ready));
    look(&view, cx);
    press_on(cx, "proposal-accept");
    assert_eq!(names(&view, cx), ["Box", "First", "Second"]);
}

#[gpui::test]
fn only_what_was_shown_is_accepted(cx: &mut TestAppContext) {
    let agent = Agent::new("later");
    let number = agent.propose("Move the box", 200., "Dot");
    let (view, cx) = shown(&agent, cx);
    std::thread::sleep(std::time::Duration::from_millis(20));
    agent.call("design_propose", json!({"action": "reopen", "number": number}));
    agent.call("design_add", json!({"proposal": number, "kind": "ellipse", "name": "Later"}));
    agent.call("design_propose", json!({"action": "finish", "number": number}));
    press_on(cx, "proposal-accept");
    assert_eq!((names(&view, cx), agent.state(number)), (vec!["Box".to_string()], State::Ready));
    look(&view, cx);
    press_on(cx, "proposal-accept");
    assert_eq!(names(&view, cx), ["Box", "Dot", "Later"]);
}

#[gpui::test]
fn a_damaged_proposal_is_told_about_once(cx: &mut TestAppContext) {
    let agent = Agent::new("damaged");
    let number = agent.propose("Broken", 200., "Dot");
    std::fs::write(Proposals::of(&paths::data_dir(), &agent.path).copy(number), "{").unwrap();
    let (view, cx) = shown(&agent, cx);
    view.update(cx, |this, _| assert!(this.toast.take().is_some_and(|t| t.bad && t.text.contains("could not be read"))));
    look(&view, cx);
    view.read_with(cx, |this, _| assert!(this.toast.is_none()));
    assert!(cx.debug_bounds("proposal-bar").is_none());
    let next = agent.propose("Fine", 200., "Dot");
    look(&view, cx);
    press_on(cx, "proposal-accept");
    assert_eq!(agent.state(next), State::Accepted);
}

#[gpui::test]
fn tools_read_what_is_selected(cx: &mut TestAppContext) {
    let agent = Agent::new("selected");
    let (view, cx) = shown(&agent, cx);
    let id = view.update(cx, |this, _| {
        let id = this.ed.page_node().children[0];
        this.ed.select([id]);
        id
    });
    look(&view, cx);
    let window = agent.call("design_read", json!({}))["window"].clone();
    assert_eq!((&window["selection"], &window["unsaved"]), (&json!([id.0]), &json!(false)));
    view.update(cx, |this, _| {
        let page = this.ed.page();
        this.ed.insert(Node::ellipse(NodeId(0), vouy_design_core::doc::Rect::new(0., 0., 9., 9.)), page, None).unwrap();
    });
    look(&view, cx);
    assert_eq!(agent.call("design_read", json!({}))["window"]["unsaved"], true);
    // Another document in this window: nobody shows the file any more.
    view.update(cx, |this, _| {
        this.file.path = None;
        this.ed = Editor::blank("Other");
    });
    look(&view, cx);
    assert!(agent.call("design_read", json!({})).get("window").is_none());
}

/// Saves pictures of the bar and the sheet when `VOUY_DESIGN_SHOTS` names a folder. Needs a Vulkan driver.
#[test]
fn pictures_of_a_proposal() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(|d| PathBuf::from(d).join("proposal")) else { return };
    use vouy_design_core::prefs::ThemeChoice;
    home();
    std::fs::create_dir_all(&dir).unwrap();
    let agent = Agent::new("pictures");
    agent.call("design_write", json!({"markup": "<col name=Home w=300 h=400 p=20 gap=12 fill=#FFFFFF><text size=28 weight=700>Today</text><rect name=Card w=fill h=120 radius=16 fill=#E7E7EA/></col>"}));
    agent.propose("A darker card and a dot", 40., "Dot");
    let card = agent.call("design_read", json!({"name": "Card"}))["layers"][0]["id"].clone();
    let number = agent.call("design_propose", json!({"action": "begin", "title": "Second idea"}))["number"].clone();
    agent.call("design_update", json!({"proposal": number, "ids": [card], "fill": "#2F6BFF"}));
    agent.call("design_propose", json!({"action": "finish", "number": number}));
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    for (theme, name) in [(ThemeChoice::Dark, "dark"), (ThemeChoice::Light, "light")] {
        for sheet in [false, true] {
            let window = cx.open_window(size(px(1100.), px(800.)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
            let run = |cx: &mut gpui::HeadlessAppContext, act: &dyn Fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>)| {
                cx.update_window(window.into(), |view, window, cx| view.downcast::<Workspace>().unwrap().update(cx, |this, cx| act(this, window, cx))).unwrap();
                for _ in 0..16 {
                    std::thread::sleep(std::time::Duration::from_millis(12));
                    cx.advance_clock(std::time::Duration::from_millis(40));
                    cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
                    cx.run_until_parked();
                }
            };
            run(&mut cx, &|this, window, cx| {
                crate::theme::Theme::apply(theme, cx);
                this.load(&agent.path, cx);
                this.watch_proposals(window, cx);
            });
            if sheet {
                run(&mut cx, &|this, window, cx| {
                    let id = this.ed.doc.nodes.values().find(|n| n.name == "Box").unwrap().id;
                    this.ed.edit_nodes(&[id], |n| n.size.x = 120.).unwrap();
                    this.answer_proposal(crate::extra::proposal::Answer::Accept, window, cx);
                });
            }
            let file = dir.join(format!("{name}-{}.png", if sheet { "sheet" } else { "bar" }));
            cx.capture_screenshot(window.into()).unwrap().save(file).unwrap();
            cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
        }
    }
}
