//! The edit, one scene after the other, then the checks and the repairs. Each scene gets a version to go back to, and a
//! failure in one of them leaves the others alone.

use super::*;
use vv_core::Scene;

/// How far a scene may be from the length on its card.
const NEAR: f64 = 0.1;
/// More findings than this help nobody.
const FINDINGS: usize = 200;
/// Seconds within which a fault counts as the same one.
const SAME: f64 = 1.0;

struct Fault {
    at: f64,
    kind: String,
    text: String,
    serious: bool,
}

impl Work<'_> {
    pub(super) fn edit(&self) -> Go<()> {
        let of = self.papers().scenes.len();
        for number in 1..=of {
            let papers = self.papers();
            let Some(c) = papers.scenes.get(number - 1).filter(|c| c.state < SceneState::Cut) else { continue };
            self.may_go()?;
            (self.on)(Event::Scene { card: c.id, name: c.name.clone(), number, of });
            self.at_card(Some(c.id));
            self.scene(c)?;
            let _ = self.app.session.keep_within(WHO, None, None);
            self.save();
        }
        self.at_card(None);
        if of > 1 && !self.is_finished("joins") {
            self.talk("joins", 4, None, &stages::JOINS, &stages::joins(&self.project()))?;
            self.finish("joins");
        }
        // A scene that was emptied since is not cut.
        for c in &self.papers().scenes {
            if c.state >= SceneState::Cut && self.place(c.id).is_none_or(|(p, sequence, s)| empty(&p, sequence, &s)) {
                let _ = self.state(c.id, if self.place(c.id).is_some() { SceneState::Laid } else { SceneState::Planned });
                return Err(failed(4, Some(c.id), format!("The scene '{}' was cut and is empty now. Go on to cut it again.", c.name)));
            }
        }
        Ok(())
    }

    /// The scene of a card as it is on the timeline now.
    fn place(&self, card: Id) -> Option<(Arc<Project>, Id, Scene)> {
        let p = self.project();
        let papers = papers(&p);
        let scene = p.sequence(papers.sequence)?.scene(papers.scene(card)?.scene?)?.clone();
        Some((p, papers.sequence, scene))
    }

    fn seconds(&self, card: Id) -> Option<f64> {
        let (p, sequence, scene) = self.place(card)?;
        Some(p.sequence(sequence)?.settings.rate.seconds(scene.duration))
    }

    fn scene(&self, c: &SceneCard) -> Go<()> {
        let no = |text: String| failed(4, Some(c.id), text);
        if c.scene.is_none() {
            let r = self.tool("scene_lay", json!({ "card": c.id }))?;
            if r.is_error {
                return Err(no(format!("The scene '{}' could not be laid. {}", c.name, said(&r))));
            }
        }
        let Some((_, sequence, scene)) = self.place(c.id) else { return Err(no(format!("The scene '{}' has no place on the timeline.", c.name))) };
        self.app.session.keep_within(WHO, Some(Part::Scene { scene: scene.id }), Some(sequence)).map_err(|e| no(e.to_string()))?;
        let name = format!("scene-{}", c.id);
        self.talk(&name, 4, Some(c.id), &stages::SCENE, &stages::scene(&self.project(), c.id))?;
        if let Some(why) = self.off(c) {
            self.talk(&name, 4, Some(c.id), &stages::SCENE, &format!("{why} Bring it to its length.\n{}", stages::scene(&self.project(), c.id)))?;
        }
        let Some((p, sequence, scene)) = self.place(c.id) else { return Err(no(format!("The scene '{}' is gone from the timeline.", c.name))) };
        if empty(&p, sequence, &scene) {
            return Err(no(format!("The scene '{}' is empty after the work on it.", c.name)));
        }
        if let Some(why) = self.off(c) {
            self.note(format!("'{}': {why}", c.name));
        }
        self.state(c.id, SceneState::Cut).map_err(no)?;
        self.app.session.keep_scene(WHO, c.id).map_err(|e| no(format!("No version of the scene '{}' could be kept: {e}", c.name)))?;
        Ok(())
    }

    /// Says so when a scene is not as long as its card wants.
    fn off(&self, c: &SceneCard) -> Option<String> {
        let now = self.seconds(c.id)?;
        ((now - c.seconds).abs() > (c.seconds * NEAR).max(0.2)).then(|| format!("The scene is {now:.1} seconds long and its card says {:.1}.", c.seconds))
    }

    /// The checks of the app. No model judges here.
    pub(super) fn review(&self) -> Go<()> {
        let faults = self.faults()?;
        let had = self.papers();
        let places: Vec<(Id, f64, f64)> = had.scenes.iter().filter_map(|c| self.span(c.id).map(|(a, b)| (c.id, a, b))).collect();
        for f in faults.iter().take(FINDINGS) {
            if had.findings.iter().any(|x| x.kind == f.kind && x.found == Found::Measured && (x.from - f.at).abs() < 0.01) {
                continue;
            }
            let card = places.iter().find(|(_, a, b)| (*a..*b).contains(&f.at)).map(|x| x.0);
            let patch = FindingPatch {
                card: Some(card),
                from: Some(f.at),
                to: Some(f.at),
                kind: Some(f.kind.clone()),
                text: Some(f.text.clone()),
                weight: Some(if f.serious { Weight::Must } else { Weight::Should }),
                ..Default::default()
            };
            self.write(CardPatch::Finding(patch), ByApp { measured: true, round: Some(1), ..Default::default() }).map_err(|e| failed(5, card, e))?;
        }
        for c in had.scenes.iter().filter(|c| c.state == SceneState::Cut) {
            self.state(c.id, SceneState::Reviewed).map_err(|e| failed(5, Some(c.id), e))?;
        }
        Ok(())
    }

    fn span(&self, card: Id) -> Option<(f64, f64)> {
        let (p, sequence, scene) = self.place(card)?;
        let rate = p.sequence(sequence)?.settings.rate;
        Some((rate.seconds(scene.start), rate.seconds(scene.end())))
    }

    fn faults(&self) -> Go<Vec<Fault>> {
        let papers = self.papers();
        let r = self.tool("film_check", json!({ "sequence": papers.sequence, "max_chars": crate::MOST_ROOM }))?;
        if r.is_error {
            return Err(failed(5, None, format!("The film could not be checked. {}", said(&r))));
        }
        let list = r.structured.as_ref().and_then(|v| v["issues"].as_array().cloned()).unwrap_or_default();
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_owned();
        let mut faults: Vec<Fault> = list.iter().map(|v| Fault { at: v["time"].as_f64().unwrap_or(0.0), kind: text(v, "kind"), text: text(v, "message"), serious: v["serious"] == true }).collect();
        let (all, wanted) = (papers.scenes.iter().filter_map(|c| self.seconds(c.id)).sum::<f64>(), papers.treatment.seconds);
        if wanted > 0.0 && (all - wanted).abs() > wanted * NEAR {
            faults.push(Fault { at: 0.0, kind: "length".into(), text: format!("The scenes are {all:.1} seconds long together. You said yes to a film of {wanted:.1} seconds."), serious: false });
        }
        Ok(faults)
    }

    /// One round of repairs, scene by scene. What is still there afterwards is left for the person, with the reason.
    pub(super) fn fix(&self) -> Go<()> {
        let papers = self.papers();
        let mut places: Vec<Option<Id>> = vec![];
        for f in papers.findings.iter().filter(|f| f.state == FindingState::Open && f.weight != Weight::Taste) {
            if !places.contains(&f.card) {
                places.push(f.card);
            }
        }
        for card in &places {
            let name = card.map_or("fix-film".into(), |c| format!("fix-{c}"));
            if self.is_finished(&name) {
                continue;
            }
            let faults: Vec<&Finding> = papers.findings.iter().map(|f| &**f).filter(|f| f.card == *card && f.state == FindingState::Open && f.weight != Weight::Taste).collect();
            self.at_card(*card);
            let task = match card.and_then(|c| self.place(c)) {
                Some((p, sequence, scene)) => {
                    self.app.session.keep_within(WHO, Some(Part::Scene { scene: scene.id }), Some(sequence)).map_err(|e| failed(6, *card, e.to_string()))?;
                    stages::fix(&p, card.unwrap_or_default(), &faults)
                }
                None => stages::fix_film(&self.project(), &faults),
            };
            self.talk(&name, 6, *card, &stages::FIX, &task)?;
            let _ = self.app.session.keep_within(WHO, None, None);
            if let Some(c) = card.filter(|c| self.place(*c).is_some()) {
                self.app.session.keep_scene(WHO, c).map_err(|e| failed(6, Some(c), e))?;
            }
            self.finish(&name);
            self.save();
        }
        self.at_card(None);
        if !places.is_empty() {
            let still = self.faults()?;
            for f in papers.findings.iter().filter(|f| f.state == FindingState::Open && f.weight != Weight::Taste) {
                // Repairs move what follows, so a fault is looked for in its scene and not only at its old second.
                let span = f.card.and_then(|c| self.span(c));
                let there = still.iter().any(|x| x.kind == f.kind && ((x.at - f.from).abs() <= SAME || span.is_some_and(|(a, b)| (a..b).contains(&x.at))));
                let measured = f.found == Found::Measured;
                let (state, why) = match (measured, there) {
                    (true, false) => (FindingState::Fixed, None),
                    (true, true) => (FindingState::Left, Some("Tried once. The check still finds it.".to_owned())),
                    (false, _) => (FindingState::Left, Some("Tried once. No check of the app can say whether it is repaired.".to_owned())),
                };
                // A model may have closed it in the talk. Only the check says that something is repaired.
                self.write(CardPatch::Finding(FindingPatch { id: f.id, state: Some(state), why, ..Default::default() }), ByApp::default()).map_err(|e| failed(6, f.card, e))?;
            }
        }
        for c in self.papers().scenes.iter().filter(|c| c.state == SceneState::Reviewed) {
            self.state(c.id, SceneState::Done).map_err(|e| failed(6, Some(c.id), e))?;
        }
        Ok(())
    }
}

/// Whether nothing at all stands in a scene.
fn empty(p: &Project, sequence: Id, scene: &Scene) -> bool {
    p.sequence(sequence).is_none_or(|s| !s.tracks.iter().flat_map(|t| &t.clips).any(|c| c.start < scene.end() && c.end() > scene.start))
}
