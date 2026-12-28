//! "Fix the problems": edits for what the check of the film found.

use super::edits::say;
use super::scope::{Did, Talk};
use super::words::Phrase;
use crate::Result;
use crate::planners;
use crate::planners::check::TARGET;
use crate::planners::kit::{place, plural};
use crate::planners::look::layer;
use crate::planners::music::main_track;
use vv_core::edit::Edge;
use vv_core::*;

pub(super) fn fix(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("fix|solve|repair|correct|resolve|sort out|take care of|get rid of|remove") || !p.has("problem|problems|issue|issues|errors|everything that is wrong|what is wrong|warnings") {
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let mut found = planners::check_film(&t.d.project, s.id, t.tools)?;
    const SOUND: &[&str] = &["loudness", "clipping", "silence", "sync"];
    if p.has("sound|audio|volume|loudness") {
        found.retain(|i| SOUND.contains(&i.kind.as_str()));
    } else if p.has("picture|video") {
        found.retain(|i| !SOUND.contains(&i.kind.as_str()));
    }
    if found.is_empty() {
        return Ok(say("No problems were found, so nothing needs to be fixed."));
    }
    let has = |kind: &str| found.iter().any(|i| i.kind == kind);
    let before = t.d.plan.steps.len();
    let mut done: Vec<&str> = vec![];
    // Edits that change no times come first, so that switching off one of the others keeps them right.
    if has("bars") {
        let mut ids = vec![];
        for c in t.main() {
            let Content::Media { media } = &c.content else { continue };
            let Some(m) = t.d.project.media(*media) else { continue };
            let fit = c.transform.get("fit").is_none_or(|v| v.value.text() == "fit");
            let size = layer(m, &s.settings, false);
            if fit && c.enabled && (size[0] < s.settings.width as f64 - 4.0 || size[1] < s.settings.height as f64 - 4.0) {
                ids.push(c.id);
            }
        }
        if !ids.is_empty() {
            t.d.step(format!("Fill the frame with {}", t.label(&ids)), "No black bars. The edges of the picture are cut off.", 0.85).at = t.span(&ids);
            for id in ids {
                t.d.run(Command::SetParam { clip: id, path: "transform.fit".into(), value: "fill".into() })?;
            }
            done.push("bars");
        }
    }
    if has("title_short") {
        for (_, c) in s.clips().filter(|(x, c)| x.kind == TrackKind::Video && super::scope::is_text(c)) {
            let words = c.params.get("text").map(|q| q.value.text()).unwrap_or_default().split_whitespace().count();
            let need = rate.frames((0.4 + 0.28 * words as f64).max(0.8).ceil());
            if words == 0 || c.duration >= need {
                continue;
            }
            t.d.step(format!("Show {} longer", t.label(&[c.id])), "Long enough to read it.", 0.88).at = Some([c.start, c.start + need]);
            if t.d.attempt(Command::Trim { id: c.id, edge: Edge::End, to: c.start + need, ripple: false, linked: false }).is_none() {
                t.d.plan.steps.pop();
            }
            done.push("title_short");
        }
    }
    if has("loudness") || has("clipping") {
        super::looks::set_loudness(t, TARGET)?;
        done.extend(["loudness", "clipping"]);
    }
    if has("jump_cut") {
        let plan = planners::hide_jump_cuts(&t.d.project, s.id)?;
        if !plan.steps.is_empty() {
            t.d.absorb(plan)?;
            done.push("jump_cut");
        }
    }
    if (has("gap") || has("flash_frame"))
        && let Ok(s) = t.seq()
        && let Some(m) = main_track(&s)
    {
        let gaps = query::gaps(&m);
        if !gaps.is_empty() {
            t.d.step(format!("Close {}", plural(gaps.len(), "gap", "gaps")), "Clips on synced tracks move together.", 0.9).at = Some([gaps[0].0, gaps[gaps.len() - 1].1]);
            for (a, _) in gaps.iter().rev() {
                t.d.run(Command::CloseGap { track: m.id, frame: *a })?;
            }
            done.push("gap");
        }
    }
    let rest: Vec<_> = found.iter().filter(|i| !done.contains(&i.kind.as_str())).collect();
    if t.d.plan.steps.len() == before {
        let list: Vec<String> = rest.iter().take(6).map(|i| format!("{}: {}", place(rate, i.frame), i.message)).collect();
        return Ok(say(format!("These need a decision from you:\n{}", list.join("\n"))));
    }
    for i in rest.iter().take(4) {
        t.d.warn(format!("Not fixed, at {}: {}", place(rate, i.frame), i.message));
    }
    if rest.len() > 4 {
        t.d.warn(format!("And {} more to look at. Ask 'Check my film' for the list.", rest.len() - 4));
    }
    t.done(&[])
}
