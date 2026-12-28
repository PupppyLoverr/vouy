//! Edits that follow the music.

use super::kit::{Draft, place, plural};
use super::listen::{self, music_clips, timeline_grid};
use crate::{Plan, Result, Toolbox};
use vv_core::query::spoken_words;
use vv_core::*;

/// The video track that carries the story: the one with the most picture on it.
pub(crate) fn main_track(s: &Sequence) -> Option<std::sync::Arc<Track>> {
    s.tracks_of(TrackKind::Video)
        .filter(|t| !t.hidden)
        .rev()
        .max_by_key(|t| t.clips.iter().filter(|c| matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. })).map(|c| c.duration).sum::<i64>())
        .filter(|t| !t.clips.is_empty())
        .cloned()
}

pub fn cut_to_beat(project: &Project, sequence: Id, tools: &dyn Toolbox) -> Result<Plan> {
    let s = super::kit::sequence(project, sequence)?;
    let rate = s.settings.rate;
    let mut d = Draft::new(project, "Cut to the beat");
    let Some(g) = timeline_grid(project, &s, tools) else {
        d.warn("There is no music on this timeline. Add some first.");
        return Ok(d.finish("Nothing was moved."));
    };
    if g.beats.len() < 2 {
        d.warn("No beat was found in the music.");
        return Ok(d.finish("Nothing was moved."));
    }
    if !g.steady {
        d.warn("The music has no steady beat, so check these cuts by ear.");
    }
    let Some(t) = main_track(&s) else { return Ok(d.finish("There are no clips to move.")) };
    if t.locked {
        d.warn(format!("Track '{}' is locked. Unlock it first.", t.name));
        return Ok(d.finish("Nothing was moved."));
    }
    // A frame before the beat looks right, a frame after looks late.
    let beats: Vec<(i64, bool)> = g.beats.iter().map(|b| (rate.frames_floor(*b), g.downbeats.iter().any(|x| (x - b).abs() < 0.06))).collect();
    let period = listen::median(g.beats.windows(2).map(|w| w[1] - w[0]).collect());
    let reach = rate.frames((period * 0.5).clamp(0.12, 0.6)) + 1;
    let least = rate.frames(0.2).max(3);
    let words = spoken_words(project, &s);
    let cuts: Vec<(Id, i64)> = t.clips.windows(2).filter(|w| w[0].end() == w[1].start).map(|w| (w[0].id, w[0].end())).collect();
    if cuts.is_empty() {
        return Ok(d.finish("There are no cuts to move."));
    }
    let span = |id: Id| t.clips.iter().find(|c| c.id == id).map(|c| c.start).unwrap_or(0);
    let mut moves: Vec<(Id, i64, i64)> = vec![];
    let (mut there, mut stuck) = (0, 0);
    let mut last = i64::MIN / 2;
    for (k, (left, at)) in cuts.iter().enumerate() {
        let i = beats.partition_point(|b| b.0 < *at);
        // The first beat of a bar wins when it is nearly as close.
        let to = beats[i.saturating_sub(3)..(i + 3).min(beats.len())]
            .iter()
            .filter(|b| (b.0 - at).abs() <= reach && b.0 > last)
            .min_by_key(|b| ((b.0 - at).abs() * 10 - if b.1 { reach * 2 } else { 0 }, b.0))
            .map(|b| b.0);
        let Some(to) = to else {
            stuck += 1;
            last = *at;
            continue;
        };
        if (to - at).abs() <= 1 {
            there += 1;
            last = *at;
            continue;
        }
        // Each move must work alone, so both the old and the new place of the neighbours count.
        let before = span(*left).max(moves.last().filter(|m| k > 0 && m.0 == cuts[k - 1].0).map_or(0, |m| m.2));
        let after = cuts.get(k + 1).map_or_else(|| t.clips.iter().find(|c| c.start == *at).map_or(i64::MAX, |c| c.end()), |n| n.1 - reach);
        if to < before + least || to > after - least {
            stuck += 1;
            last = *at;
            continue;
        }
        moves.push((*left, *at, to));
        last = to;
    }
    // Rolling runs on the copy first, because a clip may have no more source to give.
    for (left, at, to) in moves.iter().rev() {
        let talk = words.iter().any(|w| w.start < (*to).max(*at) + 2 && w.end > (*to).min(*at) - 2);
        let mut trial = d.project.clone();
        let c = Command::Roll { left: *left, to: *to, linked: !talk };
        let ok = ops::apply(&mut trial, &c).is_ok() && trial.find_clip(*left).is_some_and(|(_, _, c)| (c.end() - to).abs() <= 1);
        if !ok {
            stuck += 1;
            continue;
        }
        let by = to - at;
        let reason = if talk { "Only the picture moves, so that no word is cut." } else { "Picture and sound move together." };
        let near = 1.0 - by.abs() as f32 / (reach as f32 * 1.6);
        d.step(format!("Move the cut at {} {} earlier", place(rate, *at), plural(by.unsigned_abs() as usize, "frame", "frames")).replace("earlier", if by > 0 { "later" } else { "earlier" }), reason, near * if g.steady { 1.0 } else { 0.6 }).at = Some([(*at).min(*to), (*at).max(*to)]);
        d.run(c)?;
    }
    if stuck > 0 {
        d.warn(format!("{} left because there is no beat close enough or the clip has no more footage.", plural(stuck, "cut was", "cuts were")));
    }
    let n = d.plan.steps.len();
    Ok(d.finish(match (n, there) {
        (0, 0) => "No cut could be moved to a beat.".to_string(),
        (0, k) => format!("{} already on a beat.", plural(k, "cut is", "cuts are")),
        (n, _) => format!("Moves {} to the beat at {:.0} beats per minute.", plural(n, "cut", "cuts"), g.bpm),
    }))
}

/// Seconds the music takes to go down before speech, to stay down after it and to come back.
const DOWN: f64 = 0.35;
const HOLD: f64 = 0.25;
const UP: f64 = 0.7;

/// Points of a volume curve that is lower inside the ranges. Frames and dB, sorted, never overlapping.
pub(crate) fn duck_curve(talk: &[(i64, i64)], rate: Rate, amount_db: f64) -> Vec<(i64, f64)> {
    let (down, hold, up) = (rate.frames(DOWN).max(1), rate.frames(HOLD), rate.frames(UP).max(1));
    let joined = query::merge_ranges(talk.to_vec(), down + hold + up + rate.frames(0.4));
    let mut out = vec![];
    for (a, b) in joined {
        out.extend([(a - down, 0.0), (a, amount_db), (b + hold, amount_db), (b + hold + up, 0.0)]);
    }
    out
}

/// The curve at a frame.
pub(crate) fn curve_at(curve: &[(i64, f64)], f: i64) -> f64 {
    let i = curve.partition_point(|p| p.0 <= f);
    match (i.checked_sub(1).map(|i| curve[i]), curve.get(i)) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (f - a.0) as f64 / (b.0 - a.0).max(1) as f64,
        (Some(a), None) => a.1,
        (None, Some(b)) => b.1,
        _ => 0.0,
    }
}

pub fn duck_music(project: &Project, sequence: Id, amount_db: f64, tools: &dyn Toolbox) -> Result<Plan> {
    let s = super::kit::sequence(project, sequence)?;
    let rate = s.settings.rate;
    let mut d = Draft::new(project, "Lower the music under speech");
    let amount = if amount_db.is_finite() { -amount_db.abs().clamp(1.0, 40.0) } else { -12.0 };
    let music = music_clips(project, &s);
    if music.is_empty() {
        d.warn("There is no music on this timeline.");
        return Ok(d.finish("Nothing was changed."));
    }
    let talk = listen::talking(project, &s, tools, 0.3);
    if talk.is_empty() {
        d.warn("Nobody talks on this timeline, or the clips have not been transcribed.");
        return Ok(d.finish("Nothing was changed."));
    }
    let curve = duck_curve(&talk, rate, amount);
    let mut n = 0;
    for (track, c) in music.iter().rev() {
        if s.track(*track).is_some_and(|t| t.locked) {
            d.warn(format!("The music track with '{}' is locked, so it was left alone.", c.name));
            continue;
        }
        let inside: Vec<i64> = curve.iter().map(|p| p.0).filter(|f| *f > c.start && *f < c.end() - 1).collect();
        if curve_at(&curve, c.start) == 0.0 && inside.is_empty() {
            continue;
        }
        let base = c.audio.params.get("volume").cloned().unwrap_or_else(|| Param::from(0.0));
        let mut frames: Vec<i64> = inside.iter().map(|f| f - c.start).chain(base.keys.iter().map(|k| k.t)).chain([0, c.duration - 1]).collect();
        frames.sort_unstable();
        frames.dedup();
        d.step(format!("Lower '{}' by {:.0} dB under speech", c.name, -amount), format!("Volume keyframes around {}.", plural(inside.len().div_ceil(4).max(1), "spoken part", "spoken parts")), 0.9).at = Some([c.start, c.end()]);
        for f in frames {
            let v = (base.at(f as f64, rate.fps()).num() + curve_at(&curve, f + c.start)).clamp(-96.0, 24.0);
            d.run(Command::SetKey { clip: c.id, path: "audio.volume".into(), frame: f, value: Value::Num((v * 100.0).round() / 100.0), ease: Some(Ease::Linear) })?;
        }
        n += 1;
    }
    if n == 0 {
        return Ok(d.finish("The music never plays under speech, so nothing was changed."));
    }
    Ok(d.finish(format!("Lowers the music by {:.0} dB while people talk. You can move the keyframes on the clip.", -amount)))
}
