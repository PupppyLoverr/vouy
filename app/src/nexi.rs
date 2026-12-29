
use crate::glide::Scene;
use std::sync::OnceLock;

const CONFIDENCE_FLOOR: f32 = 0.6;

static MODEL: OnceLock<Option<nexi_s2::Model>> = OnceLock::new();

fn model() -> Option<&'static nexi_s2::Model> {
    MODEL
        .get_or_init(|| {
            let path = std::env::var("NEXI_S2_MODEL").ok()?;
            nexi_s2::Model::load_file(std::path::Path::new(&path)).ok()
        })
        .as_ref()
}

#[allow(dead_code)]
pub fn available() -> bool {
    model().is_some()
}

fn action_of(role: &str) -> &'static str {
    let r = role.to_lowercase();
    if r == "edit" || r.contains("text") || r.contains("input") || r.contains("search") || r.contains("password") {
        "type"
    } else if r.contains("scroll") {
        "scroll"
    } else if r.contains("pop") || r.contains("combo") || r.contains("menu button") || r.contains("disclosure") {
        "select"
    } else {
        "click"
    }
}

pub fn candidates(scene: &Scene) -> Vec<(usize, String, String)> {
    let mut out = Vec::new();
    for (i, c) in scene.controls.iter().enumerate() {
        if c.name.trim().is_empty() {
            continue;
        }
        let role = c.role.to_lowercase();
        if matches!(role.strip_prefix("ax").unwrap_or(&role), "statictext" | "static text" | "text" | "image" | "group" | "unknown")
            && !c.focused
        {
            continue;
        }
        if role.contains("password") { continue; }
        out.push((i, action_of(&c.role).to_string(), c.name.clone()));
    }
    out.truncate(32); // model's MAX_CANDS
    out
}

fn goal_text(task: &str, log: &[String]) -> String {
    if log.is_empty() {
        return task.to_string();
    }
    let from = log.len().saturating_sub(8);
    let done: Vec<String> = log[from..]
        .iter()
        .map(|l| {
            if let Some(rest) = l.strip_prefix("click ") {
                format!("clicked {}", rest.trim_matches('"'))
            } else if let Some(rest) = l.strip_prefix("type ") {
                format!("typed in {}", rest.trim_matches('"'))
            } else {
                l.clone()
            }
        })
        .collect();
    format!("{} [done: {}]", task, done.join("; "))
}

pub struct FastPick {
    pub number: usize,
    pub action: String,

    #[allow(dead_code)]
    pub confidence: f32,
}

pub fn pick(task: &str, log: &[String], scene: &Scene) -> Option<FastPick> {
    choose(model()?,task,log,scene)
}

pub fn choose(m:&nexi_s2::Model,task:&str,log:&[String],scene:&Scene) -> Option<FastPick> {
    let cands = candidates(scene);
    if cands.is_empty() {
        return None;
    }
    let goal = goal_text(task, log);
    let pairs: Vec<(&str, &str)> = cands.iter().map(|(_, a, l)| (a.as_str(), l.as_str())).collect();
    let d = m.decide(&goal, &pairs).ok()?;
    if d.abstained() {
        return None;
    }
    let best = d.best;
    let prob = d.probs.get(best).copied().unwrap_or(0.0);
    if !prob.is_finite() || prob < CONFIDENCE_FLOOR {
        return None;
    }
    let (scene_idx, action, _) = cands.get(best)?;
    if !matches!(action.as_str(), "click" | "select") || !unique(scene,*scene_idx) {
        return None;
    }
    Some(FastPick {
        number: scene_idx + 1,
        action: action.clone(),

        confidence: prob,
    })
}

fn unique(scene: &Scene, index: usize) -> bool {
    let Some(target) = scene.controls.get(index) else { return false };
    scene.controls.iter().filter(|c| c.name.trim().eq_ignore_ascii_case(target.name.trim())).count() == 1
}

pub fn observe(task: &str, log: &[String], scene: &Scene) {
    if !available() {
        return;
    }
    let start = std::time::Instant::now();
    let result = pick(task, log, scene);
    let elapsed = start.elapsed().as_micros();
    if let Some(p) = result {
        eprintln!("nexi shadow action={} index={} confidence={:.3} us={}", p.action, p.number, p.confidence, elapsed);
    } else {
        eprintln!("nexi shadow abstain us={elapsed}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glide::Control;

    fn control(role: &str, name: &str) -> Control {
        Control { role: role.into(), name: name.into(), ..Default::default() }
    }

    #[test]
    fn candidates_skip_static_and_empty() {
        let scene = Scene {
            app: "App".into(),
            title: "Win".into(),
            window: [0.0; 4],
            controls: vec![
                control("AXButton", "Save"),
                control("AXStaticText", "Some label text"),
                control("AXTextField", "Email"),
                control("AXButton", ""),
            ],
        };
        let c = candidates(&scene);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].1, "click");
        assert_eq!(c[1].1, "type");
        assert_eq!(c[1].0, 2); // scene index preserved
    }

    #[test]
    fn goal_text_rephrases_history() {
        let log = vec!["click Save".to_string(), "type hello".to_string()];
        let g = goal_text("save the document", &log);
        assert!(g.starts_with("save the document [done: "));
        assert!(g.contains("clicked Save"));
        assert!(g.contains("typed in hello"));
    }

    #[test]
    fn windows_controls_and_ambiguity() {
        let scene = Scene { controls: vec![control("Edit","Search"),control("Button","Next"),control("Button","NEXT "),control("Password","Secret")], ..Default::default() };
        let list = candidates(&scene);
        assert_eq!(list.len(),3);
        assert_eq!(list[0].1,"type");
        assert!(!unique(&scene,1));
        assert!(!unique(&scene,99));
    }

    #[test]
    fn synthetic_decision_is_never_replayed_after_a_change() {
        let model = nexi_s2::Model::load(include_bytes!("../../nexi-s2/tests/test-model.bin")).unwrap();
        let scene = Scene {
            app: "Fixture".into(),
            controls: vec![control("Edit","Email field"),control("Edit","Password field"),control("Button","Log in"),control("Button","Log out")],
            ..Default::default()
        };
        let picked = choose(&model,"log in",&[],&scene).unwrap();
        assert_eq!(picked.number,3);
        let mut current = scene.clone();
        let mut dispatched = Vec::new();
        let mut route = |now:&Scene, approved:bool, stopped:bool| {
            if now != &scene || !approved || stopped || !dispatched.is_empty() { return; }
            let item = &now.controls[picked.number-1];
            if now.app=="Fixture" && item.name=="Log in" && picked.action=="click" {
                dispatched.push(picked.number);
            }
        };
        route(&current,false,false);
        route(&current,true,true);
        current.controls.swap(2,3);
        route(&current,true,false);
        route(&scene,true,false);
        route(&scene,true,false);
        assert_eq!(dispatched,vec![3]);
        current.controls.push(control("Button","Log in"));
        assert!(choose(&model,"log in",&[],&current).is_none());
    }

    #[test]
    fn goal_text_bare_without_history() {
        assert_eq!(goal_text("log in", &[]), "log in");
    }
}
