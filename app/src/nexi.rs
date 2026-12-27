//! NEXI fast decision path for Glide.
//!
//! NEXI-S2 is a tiny (1.9M params, ~8MB) option-attention decision model that
//! answers one question in single-digit milliseconds: "given this goal and the
//! controls on screen, which control — if any — is the next one to use?" When
//! it is confident, Glide acts WITHOUT a cloud LLM round-trip: decision cost
//! drops from seconds (network + large-model inference) to milliseconds, and
//! the step works fully offline. When it is unsure — an unfamiliar goal, a
//! screen where nothing serves the goal, or a step needing typed text the
//! model does not produce — it abstains and Glide falls back to the general
//! model exactly as before. Vision stays a fallback either way.
//!
//! The fast path is conservative by design: it only fires for actions that
//! need no payload (click / scroll / select), only when the model does not
//! abstain AND the top candidate clears a confidence floor. Everything else
//! takes the slow path. Wrong fast clicks are the failure mode this avoids;
//! the abstain calibration is measured in the model's benchmark report.
//!
//! Model file: set NEXI_S2_MODEL to the path of nexi-s2.bin (exported from
//! the reference PyTorch checkpoint; format documented in the nexi-s2 crate).
//! Absent or unloadable, the fast path silently disables itself — Glide is
//! exactly as capable as before, just slower per step.

use crate::glide::Scene;
use std::sync::OnceLock;

/// Below this top-candidate probability the decision is treated as unsure
/// even when the model does not abstain outright. Measured on the bench:
/// correct picks cluster 0.9+, wrong picks smear across 0.2-0.6.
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

/// Is the fast path available at all? Public API surface for settings UI.
#[allow(dead_code)]
pub fn available() -> bool {
    model().is_some()
}

/// AX role -> the action vocabulary NEXI-S2 was trained on.
fn action_of(role: &str) -> &'static str {
    let r = role.to_lowercase();
    if r.contains("text") || r.contains("input") || r.contains("search") || r.contains("password") {
        "type"
    } else if r.contains("scroll") {
        "scroll"
    } else if r.contains("pop") || r.contains("combo") || r.contains("menu button") || r.contains("disclosure") {
        "select"
    } else {
        "click"
    }
}

/// Controls worth offering the decider, in scene order. Static text and
/// decorative elements are not actionable. Returns (scene_index, action,
/// label) triples — scene_index is the control's 0-based place in
/// scene.controls so the chosen one can be targeted by number.
pub fn candidates(scene: &Scene) -> Vec<(usize, String, String)> {
    let mut out = Vec::new();
    for (i, c) in scene.controls.iter().enumerate() {
        if c.name.trim().is_empty() {
            continue;
        }
        let role = c.role.to_lowercase();
        if matches!(role.as_str(), "statictext" | "static text" | "text" | "image" | "group" | "unknown")
            && !c.focused
        {
            continue;
        }
        out.push((i, action_of(&c.role).to_string(), c.name.clone()));
    }
    out.truncate(32); // model's MAX_CANDS
    out
}

/// What the decider needs to see in the goal: the task plus what already
/// happened, narrated the way training rows were written ("clicked X",
/// "typed in Y"). Glide's log lines are "click X" / "type X" / "key k" —
/// rephrased here so the model reads familiar grammar.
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
    /// 1-based control number, the same numbering `click N` steps use.
    pub number: usize,
    pub action: String,
    pub label: String,
    /// surfaced for future UI display of decision confidence
    #[allow(dead_code)]
    pub confidence: f32,
}

/// The one public question: given the task, history and screen, is there a
/// control NEXI-S2 will act on right now with no model round-trip?
/// Type actions never fast-path — S2 picks elements, not the text to type.
pub fn pick(task: &str, log: &[String], scene: &Scene) -> Option<FastPick> {
    let m = model()?;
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
    if prob < CONFIDENCE_FLOOR {
        return None;
    }
    let (scene_idx, action, label) = &cands[best];
    // never fast-path typing: no text payload is produced here
    if action == "type" {
        return None;
    }
    Some(FastPick {
        number: scene_idx + 1,
        action: action.clone(),
        label: label.clone(),
        confidence: prob,
    })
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
    fn goal_text_bare_without_history() {
        assert_eq!(goal_text("log in", &[]), "log in");
    }
}
