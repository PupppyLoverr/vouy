//! Cutaways over speech, where the words fit a shot.

use super::footage::{Index, speaking, takes};
use super::kit::{Draft, clock, place, plural};
use super::look::{Drift, drift, focus};
use super::text::{norm, sentences, shorten};
use crate::{Plan, Result, Toolbox};
use std::collections::HashSet;
use vv_core::edit::NewClip;
use vv_core::query::{SpokenWord, spoken_words};
use vv_core::*;

/// Lowest fit that is worth showing. One exact word gives 0.75, one related word 0.54.
const FLOOR: f32 = 0.52;

pub fn b_roll(project: &Project, sequence: Id, _tools: &dyn Toolbox) -> Result<Plan> {
    let s = super::kit::sequence(project, sequence)?;
    let rate = s.settings.rate;
    let mut d = Draft::new(project, "Add cutaways");
    let words = spoken_words(project, &s);
    if words.is_empty() {
        d.warn("Cutaways are chosen by what is said. Transcribe the clips on this timeline first.");
        return Ok(d.finish("Nothing was added."));
    }
    let talking = speaking(project, &s);
    // Shots that already play somewhere on this timeline are not shown again.
    let used: Vec<(Id, f64, f64)> = s
        .tracks_of(TrackKind::Video)
        .flat_map(|t| &t.clips)
        .filter_map(|c| super::listen::source(project, c, false).map(|(m, o)| (m.id, c.src_in + o, c.src_in + o + c.source_span(rate))))
        .collect();
    let all = takes(project, &[]);
    let mut free: Vec<bool> = all
        .iter()
        .map(|t| !talking.contains(&t.media) && !used.iter().any(|(m, a, b)| *m == t.media && (t.still || *a < t.shot.end - 0.1 && *b > t.shot.start + 0.1)) && t.seconds() >= 1.2)
        .collect();
    if !free.contains(&true) {
        d.warn("There is no spare footage. Import shots that show what is said and analyse them.");
        return Ok(d.finish("Nothing was added."));
    }
    if all.iter().zip(&free).any(|(t, f)| *f && !t.known) {
        d.warn("Some footage has not been analysed, so it is matched by its name only.");
    }
    let index = Index::new(&all);
    let lines = sentences(&words.iter().map(|w| (w.start_seconds, w.end_seconds, w.text.as_str(), w.speaker.as_str())).collect::<Vec<_>>(), 0.7);
    let main = super::music::main_track(&s);
    // Picture above the speaker that is already there keeps its place.
    let above: Vec<(i64, i64)> = {
        let mut seen = false;
        s.tracks_of(TrackKind::Video)
            .filter(|t| {
                let after = seen;
                seen |= main.as_ref().is_some_and(|m| m.id == t.id);
                after && !t.hidden
            })
            .flat_map(|t| t.clips.iter().filter(|c| c.enabled && !matches!(c.content, Content::Adjustment)).map(|c| (c.start, c.end())))
            .collect()
    };
    let end = s.duration();
    let mut next = rate.frames(2.0);
    let mut picks: Vec<(i64, i64, super::footage::Fit, String)> = vec![];
    let mut recent: Vec<Id> = vec![];
    let mut weak = 0;
    for l in &lines {
        let line = &words[l.clone()];
        let stop = line[line.len() - 1].end.max(line[0].start);
        if stop < next + rate.frames(1.2) {
            continue;
        }
        let said: Vec<String> = line.iter().map(|w| norm(&w.text)).collect();
        let fits = index.find(&all, &said);
        let best = fits
            .into_iter()
            .take(400)
            .filter(|f| free[f.take])
            .map(|f| {
                let t = &all[f.take];
                let v = f.score + 0.22 * t.shot.score - if recent.contains(&t.media) { 0.1 } else { 0.0 };
                (v, f)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.take.cmp(&a.1.take)));
        let Some((_, fit)) = best else { continue };
        if fit.score < FLOOR {
            weak += 1;
            continue;
        }
        let t = &all[fit.take];
        let at = line.iter().find(|w| norm(&w.text) == fit.said).map_or(line[0].start, |w| w.start);
        let start = (at - rate.frames(0.35)).max(next).max(line[0].start.min(at));
        let longest = rate.frames((t.seconds() - 0.1).min(5.0)).max(1);
        // Ends with the sentence when that is near, and never leaves less than a moment of the speaker after it.
        let mut stop = (start + longest).min(end);
        if let Some(e) = line.iter().map(|w| w.end).filter(|e| *e >= start + rate.frames(1.8) && *e <= stop).next_back() {
            stop = e;
        }
        let stop = above.iter().filter(|(_, b)| *b > start).map(|(a, _)| *a).fold(stop, i64::min);
        if stop - start < rate.frames(1.2) || above.iter().any(|(a, b)| *a < stop && *b > start) {
            continue;
        }
        next = stop + rate.frames(2.0).max((stop - start) * 2 / 3);
        free[fit.take] = false;
        recent.push(t.media);
        if recent.len() > 3 {
            recent.remove(0);
        }
        picks.push((start, stop, fit, quote(line)));
    }
    if picks.is_empty() {
        d.warn("No spare shot fits the words well enough. Tags on your footage help.");
        return Ok(d.finish("Nothing was added."));
    }
    if weak > 0 {
        d.warn(format!("{} left on the speaker because no shot fits well.", plural(weak, "sentence was", "sentences were")));
    }
    let busy = |t: &Track| t.clips.iter().any(|c| picks.iter().any(|p| c.start < p.1 && c.end() > p.0));
    let mut passed = false;
    let track = s.tracks_of(TrackKind::Video).find(|t| {
        let after = passed;
        passed |= main.as_ref().is_some_and(|m| m.id == t.id);
        after && !t.locked && !t.hidden && !busy(t) && t.clips.iter().all(|c| !matches!(c.content, Content::Adjustment))
    });
    let track = match track {
        Some(t) => t.id,
        None => {
            d.step("Add a track for cutaways", "They go above the speaker.", 1.0).required = true;
            d.run(Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: Some("Cutaways".into()), index: None, role: Some(TrackRole::Picture) })?.first()
        }
    };
    let total: i64 = picks.iter().map(|p| p.1 - p.0).sum();
    let n = picks.len();
    let mut kinds: HashSet<Id> = HashSet::new();
    for (i, (start, stop, fit, line)) in picks.into_iter().enumerate() {
        let t = &all[fit.take];
        let Some(m) = project.media(t.media) else { continue };
        kinds.insert(m.id);
        let need = rate.seconds(stop - start);
        let src_in = if t.still { 0.0 } else { (t.shot.start + ((t.seconds() - need) / 2.0).clamp(0.05, 1.0)).min(t.shot.end - need).max(0.0) };
        let calm = t.still || t.shot.motion < 0.12;
        let way = if !calm { Drift::None } else if i % 2 == 0 { Drift::In } else { Drift::Out };
        let clip = NewClip {
            name: m.name.clone(),
            src_in,
            duration: Some(stop - start),
            transform: drift(m, &s.settings, focus(Some(&t.shot)), way, if t.still { 1.1 } else { 1.05 }, stop - start),
            note: format!("Shows '{}'", fit.said),
            ..NewClip::new(Content::Media { media: m.id }, start)
        };
        let why = if super::text::stem(&fit.said) == fit.seen { format!("'{}' is said and seen", fit.said) } else { format!("'{}' is said and the shot shows '{}'", fit.said, fit.seen) };
        d.step(format!("Show '{}' at {} for {}", shorten(&m.name, 32), place(rate, start), clock(need)), format!("{why}: {line}"), (fit.score * 0.95).min(0.95)).at = Some([start, stop]);
        d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Strict })?;
    }
    Ok(d.finish(format!("Adds {} from {}, {} in total. The sound stays with the speaker.", plural(n, "cutaway", "cutaways"), plural(kinds.len(), "file", "files"), clock(rate.seconds(total)))))
}

fn quote(line: &[SpokenWord]) -> String {
    format!("\"{}\"", shorten(&line.iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" "), 60))
}
