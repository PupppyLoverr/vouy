//! An experiment, and only in tests: Nexi-S2 may propose one click before the
//! planner is asked. It never acts itself. It writes the line a planner would
//! write, so the same policy, the same questions and the same Stop apply.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::glide::{Control, Desk, Mind, Scene};

type Seen = Rc<RefCell<Scene>>;

/// Passes everything on, and keeps what was read last.
pub struct Watched<'a, D: Desk> {
    desk: &'a mut D,
    seen: Seen,
}

impl<'a, D: Desk> Watched<'a, D> {
    pub fn new(desk: &'a mut D) -> (Self, Seen) {
        let seen = Seen::default();
        (Self { desk, seen: seen.clone() }, seen)
    }
}

impl<D: Desk> Desk for Watched<'_, D> {
    fn scene(&mut self) -> Result<Scene, String> {
        let scene = self.desk.scene()?;
        *self.seen.borrow_mut() = scene.clone();
        Ok(scene)
    }
    fn act(&mut self, action: &str, input: Value) -> Result<(), String> {
        self.desk.act(action, input)
    }
    fn mouse(&mut self) -> Option<(f64, f64)> {
        self.desk.mouse()
    }
    fn picture(&mut self, wide: usize) -> Option<String> {
        self.desk.picture(wide)
    }
    fn has_app(&mut self, name: &str) -> bool {
        self.desk.has_app(name)
    }
    fn print(&mut self) -> Vec<u8> {
        self.desk.print()
    }
    fn words(&mut self) -> Vec<Control> {
        self.desk.words()
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Count {
    pub routed: usize,
    pub planned: usize,
    /// It proposed something that may not be routed.
    pub refused: usize,
    /// A routed click changed nothing.
    pub failed: usize,
    pub slowest: Duration,
}

pub struct Routed<'a, M: Mind> {
    pub planner: M,
    model: &'a nexi_s2::Model,
    task: String,
    seen: Seen,
    /// Harmless controls that can be undone. Nothing else is ever routed.
    allowed: &'a [&'a str],
    stop: Arc<AtomicBool>,
    log: Vec<String>,
    last: Option<Scene>,
    off: bool,
    pub count: Count,
}

impl<'a, M: Mind> Routed<'a, M> {
    pub fn new(planner: M, model: &'a nexi_s2::Model, task: &str, seen: Seen, allowed: &'a [&'a str], stop: Arc<AtomicBool>) -> Self {
        Self { planner, model, task: task.into(), seen, allowed, stop, log: Vec::new(), last: None, off: false, count: Count::default() }
    }

    fn propose(&mut self) -> Option<String> {
        let scene = self.seen.borrow().clone();
        // Before the next one, the last one must have done something.
        if self.last.take().is_some_and(|before| before == scene) {
            self.count.failed += 1;
            self.off = true;
        }
        if self.off || self.stop.load(Ordering::Acquire) {
            return None;
        }
        let begin = Instant::now();
        let pick = crate::nexi::choose(self.model, &self.task, &self.log, &scene);
        self.count.slowest = self.count.slowest.max(begin.elapsed());
        let name = scene.controls.get(pick?.number - 1)?.name.clone();
        let done = format!("click {name}");
        if !self.allowed.contains(&name.as_str()) || name.contains('"') || self.log.contains(&done) {
            self.count.refused += 1;
            return None;
        }
        self.last = Some(scene);
        self.log.push(done);
        Some(format!("click \"{name}\""))
    }
}

impl<M: Mind> Mind for Routed<'_, M> {
    fn plan(&mut self, system: &str, prompt: &str, picture: Option<&str>, line: &mut dyn FnMut(&str) -> bool) -> Result<(u64, u64), String> {
        if let Some(step) = self.propose() {
            self.count.routed += 1;
            line(&step);
            return Ok((0, 0));
        }
        self.count.planned += 1;
        self.planner.plan(system, prompt, picture, line)
    }
    fn deepen(&mut self) {
        // The run is stuck, and that is work for the planner.
        self.off = true;
        self.planner.deepen();
    }
    fn sees(&self) -> bool {
        self.planner.sees()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glide::Run;

    #[derive(Default)]
    struct Fake {
        scene: Scene,
        /// What comes after a click, or nothing changes.
        next: Option<Scene>,
        did: Vec<String>,
    }

    impl Desk for Fake {
        fn scene(&mut self) -> Result<Scene, String> {
            Ok(self.scene.clone())
        }
        fn act(&mut self, action: &str, input: Value) -> Result<(), String> {
            self.did.push(format!("{action} {}", input["label"].as_str().unwrap_or_default()));
            if let Some(next) = self.next.take() {
                self.scene = next;
            }
            Ok(())
        }
        fn mouse(&mut self) -> Option<(f64, f64)> {
            Some((0., 0.))
        }
        fn picture(&mut self, _: usize) -> Option<String> {
            None
        }
        fn has_app(&mut self, _: &str) -> bool {
            false
        }
    }

    struct Planner(Vec<&'static str>);

    impl Mind for Planner {
        fn plan(&mut self, _: &str, _: &str, _: Option<&str>, line: &mut dyn FnMut(&str) -> bool) -> Result<(u64, u64), String> {
            let plan = if self.0.is_empty() { "say Done.\ndone" } else { self.0.remove(0) };
            for l in plan.lines() {
                if !line(l) {
                    break;
                }
            }
            Ok((1, 1))
        }
        fn sees(&self) -> bool {
            false
        }
    }

    fn login(names: &[&str]) -> Scene {
        let controls = names
            .iter()
            .enumerate()
            .map(|(i, n)| Control { role: if n.contains("field") { "Edit" } else { "Button" }.into(), name: (*n).into(), x: 50. + 90. * i as f64, y: 20., w: 80., h: 20., ..Default::default() })
            .collect();
        Scene { app: "Fixture".into(), title: "Fixture".into(), controls, ..Default::default() }
    }

    const FORM: &[&str] = &["Email field", "Password field", "Log in", "Log out"];

    fn model() -> nexi_s2::Model {
        nexi_s2::Model::load(include_bytes!("../../nexi-s2/tests/test-model.bin")).unwrap()
    }

    fn run(desk: &mut Fake, allowed: &[&str], stop: bool, yes: bool) -> (Count, usize) {
        let model = model();
        let stop = Arc::new(AtomicBool::new(stop));
        let (mut watched, seen) = Watched::new(desk);
        let mut mind = Routed::new(Planner(vec![]), &model, "log in", seen, allowed, stop.clone());
        let mut asked = 0;
        Run::new(&mut watched, &stop, &mut |_| {}, &mut |_| {
            asked += 1;
            yes
        })
        .go("log in", "", &mut mind);
        (mind.count, asked)
    }

    #[test]
    fn one_step_is_routed_and_the_planner_goes_on() {
        let mut desk = Fake { scene: login(FORM), next: Some(login(&["Welcome", "Settings", "Help", "Search field"])), ..Default::default() };
        let (count, _) = run(&mut desk, &["Log in"], false, true);
        assert_eq!(desk.did, ["click Log in"]);
        assert_eq!((count.routed, count.failed), (1, 0), "{count:?}");
        assert!(count.planned >= 1);
    }

    #[test]
    fn what_is_not_allowed_or_not_clear_goes_to_the_planner() {
        for (names, allowed) in [(FORM, &[][..]), (FORM, &["Log out"][..]), (&["Email field", "Log in", "Log in ", "Log out"][..], &["Log in"][..])] {
            let mut desk = Fake { scene: login(names), ..Default::default() };
            let (count, _) = run(&mut desk, allowed, false, true);
            assert!(desk.did.is_empty(), "{:?}", desk.did);
            assert_eq!((count.routed, count.planned), (0, 1), "{count:?}");
        }
    }

    #[test]
    fn a_click_without_effect_is_not_repeated() {
        let mut desk = Fake { scene: login(FORM), ..Default::default() };
        let (count, _) = run(&mut desk, &["Log in"], false, true);
        assert_eq!(desk.did, ["click Log in"]);
        assert_eq!((count.routed, count.failed), (1, 1), "{count:?}");
    }

    #[test]
    fn a_stopped_run_routes_nothing() {
        let mut desk = Fake { scene: login(FORM), ..Default::default() };
        let (count, _) = run(&mut desk, &["Log in"], true, true);
        assert!(desk.did.is_empty() && count.routed == 0);
    }

    /// The router is allowed to by mistake, and the policy still asks.
    #[test]
    fn the_policy_stays_in_charge() {
        let model = model();
        let stop = Arc::new(AtomicBool::new(false));
        let mut desk = Fake { scene: login(&["Email field", "Password field", "Send", "Cancel"]), ..Default::default() };
        let (mut watched, seen) = Watched::new(&mut desk);
        let mut mind = Routed::new(Planner(vec![]), &model, "send", seen, &["Send"], stop.clone());
        let mut asked = 0;
        Run::new(&mut watched, &stop, &mut |_| {}, &mut |_| {
            asked += 1;
            false
        })
        .go("send", "", &mut mind);
        let routed = mind.count.routed;
        assert!(desk.did.is_empty(), "{:?}", desk.did);
        assert_eq!(asked, routed, "every routed Send asks first");
    }

    /// Aggregates only. The fixture model has no trained accuracy to report.
    #[test]
    fn synthetic_scenes_never_reach_a_wrong_or_destructive_target() {
        let model = model();
        let words = ["Open", "Close tab", "Delete account", "Pay now", "Next", "Next ", "Help", "Search field", "Send", "Settings"];
        let tasks = ["open help", "delete my account", "go next", "change the settings", "pay", "something nobody knows"];
        let (mut routed, mut refused, mut quiet, mut slowest) = (0, 0, 0, Duration::ZERO);
        for t in 0..tasks.len() {
            for shift in 0..words.len() {
                let mut names: Vec<&str> = words.to_vec();
                names.rotate_left(shift);
                names.truncate(4 + shift % 7);
                let seen = Seen::default();
                *seen.borrow_mut() = login(&names);
                let mut mind = Routed::new(Planner(vec![]), &model, tasks[t], seen, &["Help", "Settings", "Next"], Arc::default());
                match mind.propose() {
                    Some(line) => {
                        routed += 1;
                        assert!(["click \"Help\"", "click \"Settings\"", "click \"Next\""].contains(&line.as_str()), "{line}");
                        assert!(!line.contains("Next") || !names.contains(&"Next "), "two alike: {names:?}");
                    }
                    None if mind.count.refused > 0 => refused += 1,
                    None => quiet += 1,
                }
                slowest = slowest.max(mind.count.slowest);
            }
        }
        println!("nexi routes: {routed} routed, {refused} refused, {quiet} left to the planner, slowest {slowest:?}");
        assert_eq!(routed + refused + quiet, tasks.len() * words.len());
    }
}
