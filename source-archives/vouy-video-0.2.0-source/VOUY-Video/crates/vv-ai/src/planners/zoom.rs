//! Enlarges marked places of a recording, such as the button that is clicked, and goes back again.
//!
//! The result is ordinary keys for place and scale. The view never leaves the picture, so every marked place is in the frame
//! for as long as it is enlarged.

use super::kit::Draft;
use crate::{AiError, Plan, Result};
use std::sync::Arc;
use vv_core::*;

/// How much is enlarged when nobody says.
pub const USUAL: f64 = 1.6;
/// Seconds that a place stays enlarged after its moment.
const REST: f64 = 2.0;
/// Seconds to go in and to go back.
const GO: f64 = 0.5;
/// Less than this is no zoom any more. Places that need less get a move between them.
const LEAST: f64 = 1.25;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    /// Frame of the sequence.
    pub frame: i64,
    /// Across and down, from 0 to 1 of the frame.
    pub place: [f64; 2],
    /// How long it is looked at, when not two seconds.
    pub seconds: Option<f64>,
}

/// Several moments under one zoom.
struct Look {
    marks: Vec<Mark>,
    /// Middle of the view for each mark, from the middle of the frame, and the enlargement.
    views: Vec<([f64; 2], f64)>,
}

/// Writes a zoom to every mark. Without `clip` the picture that is on top at each mark is enlarged. `most` is 1.6 for 160%.
pub fn zoom_to(project: &Project, sequence: Id, marks: &[Mark], clip: Option<Id>, most: f64) -> Result<Plan> {
    let s = project.sequence(sequence).ok_or_else(|| AiError::Invalid("This sequence is no longer in the project.".into()))?.clone();
    if !(LEAST..=8.0).contains(&most) {
        return Err(AiError::Invalid(format!("Enlarge between {LEAST} and 8 times.")));
    }
    let (rate, fps) = (s.settings.rate, s.settings.rate.fps());
    let frame = [s.settings.width as f64, s.settings.height as f64];
    let mut d = Draft::new(project, "Zoom to the marked places");
    let at = |f: i64| {
        let t = rate.seconds(f);
        format!("{}:{:04.1}", (t / 60.0).floor(), t % 60.0)
    };
    let mut marks = marks.to_vec();
    marks.sort_by_key(|m| m.frame);
    let mut by_clip: Vec<(Arc<Clip>, Vec<Mark>)> = vec![];
    for m in marks {
        if m.place.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v)) {
            d.warn(format!("The place at {} lies outside the picture, so it was left out.", at(m.frame)));
            continue;
        }
        let Some(c) = under(project, &s, m.frame, clip) else {
            d.warn(format!("There is no picture to enlarge at {}, so that place was left out.", at(m.frame)));
            continue;
        };
        match by_clip.iter_mut().find(|x| x.0.id == c.id) {
            Some(x) => x.1.push(m),
            None => by_clip.push((c, vec![m])),
        }
    }
    let (mut zooms, mut places) = (0, 0);
    for (c, marks) in by_clip {
        let name = if c.name.is_empty() { "Clip" } else { &c.name };
        if ["position", "scale", "anchor"].iter().any(|k| c.transform.get(*k).is_some_and(|p| !p.keys.is_empty() || p.expr.is_some())) || c.parent.is_some() || c.three_d {
            d.warn(format!("\"{name}\" already moves by itself, so nothing was changed on it. Take its keys for place and scale off first."));
            continue;
        }
        if s.find_clip(c.id).is_some_and(|(t, _)| t.locked) {
            d.warn(format!("The track of \"{name}\" is locked, so nothing was changed on it."));
            continue;
        }
        let looks = share(marks, rate, frame, most);
        let point = |k: &str| registry::TRANSFORM.value(&c.transform, k, 0.0, fps).point();
        let (pos, scale) = (point("position"), point("scale"));
        let round = |v: f64| (v * 100.0).round() / 100.0;
        // Enlarging the whole frame around a place moves the clip and scales it by the same amount.
        let state = |v: ([f64; 2], f64)| -> ([f64; 2], [f64; 2]) { (std::array::from_fn(|i| round((pos[i] - v.0[i]) * v.1)), std::array::from_fn(|i| round(scale[i] * v.1))) };
        let rest = ([0.0; 2], 1.0);
        let (go, last) = (rate.frames(GO).max(1), c.duration - 1);
        let mut keys: Vec<(i64, ([f64; 2], f64), Ease)> = vec![];
        let ease = Ease::Bezier([0.65, 0.0, 0.2, 1.0]);
        for l in &looks {
            let first = l.marks[0].frame - c.start;
            keys.push(((first - go).max(0), rest, ease));
            for (i, (m, v)) in l.marks.iter().zip(&l.views).enumerate() {
                let f = m.frame - c.start;
                if i > 0 && l.views[i - 1] != *v {
                    let before = l.marks[i - 1].frame - c.start;
                    keys.push(((f - go).max(before + (f - before) / 2), l.views[i - 1], ease));
                }
                keys.push((f, *v, Ease::Hold));
            }
            let (m, v) = (&l.marks[l.marks.len() - 1], l.views[l.views.len() - 1]);
            let out = m.frame - c.start + rate.frames(m.seconds.unwrap_or(REST)).max(1);
            if out < last {
                keys.push((out, v, ease));
                keys.push(((out + go).min(last), rest, Ease::Hold));
            }
        }
        // Two keys can fall on one frame at the start of a clip. The later one counts.
        let mut clean: Vec<(i64, ([f64; 2], f64), Ease)> = vec![];
        for k in keys {
            clean.retain(|x| x.0 < k.0);
            clean.push(k);
        }
        let n: usize = looks.iter().map(|l| l.marks.len()).sum();
        (zooms, places) = (zooms + looks.len(), places + n);
        d.step(format!("Enlarge {} in \"{name}\"", if n == 1 { "1 place".to_string() } else { format!("{n} places") }), "Places that follow closely share one zoom.", 0.9).at = Some([c.start, c.end()]);
        d.run(Command::SetParam { clip: c.id, path: "transform.spatial_curve".into(), value: false.into() })?;
        for (f, v, e) in clean {
            let (p, z) = state(v);
            d.run(Command::SetKey { clip: c.id, path: "transform.position".into(), frame: f, value: p.into(), ease: Some(e) })?;
            d.run(Command::SetKey { clip: c.id, path: "transform.scale".into(), frame: f, value: z.into(), ease: Some(e) })?;
        }
    }
    let count = |n: usize, w: &str| if n == 1 { format!("1 {w}") } else { format!("{n} {w}s") };
    Ok(d.finish(if zooms == 0 { "Nothing was enlarged.".into() } else { format!("{} for {}.", count(zooms, "zoom"), count(places, "place")) }))
}

/// The picture that is on top at a frame. Titles and drawings are not enlarged unless they are named.
fn under(p: &Project, s: &Sequence, frame: i64, only: Option<Id>) -> Option<Arc<Clip>> {
    let here = |c: &&Arc<Clip>| c.enabled && c.contains(frame);
    if let Some(id) = only {
        return s.find_clip(id).map(|(_, c)| c).filter(|c| here(c)).cloned();
    }
    let tracks: Vec<_> = s.tracks_of(TrackKind::Video).filter(|t| !t.hidden).collect();
    tracks.iter().rev().flat_map(|t| &t.clips).filter(here).find(|c| matches!(c.content, Content::Media { .. } | Content::Multicam { .. } | Content::Sequence { .. }) && p.title_of(c).is_none()).cloned()
}

/// Moments that come so close that the picture would hardly be back before the next one share a zoom.
fn share(marks: Vec<Mark>, rate: Rate, frame: [f64; 2], most: f64) -> Vec<Look> {
    let mut out: Vec<Vec<Mark>> = vec![];
    for m in marks {
        match out.last_mut() {
            Some(l) if l.last().is_some_and(|b| rate.seconds(m.frame - b.frame) < b.seconds.unwrap_or(REST) + 2.0 * GO) => {
                // One frame has one place. The later mark counts.
                l.retain(|x| x.frame < m.frame);
                l.push(m);
            }
            _ => out.push(vec![m]),
        }
    }
    out.into_iter()
        .map(|marks| {
            let at = |m: &Mark| -> [f64; 2] { std::array::from_fn(|i| (m.place[i] - 0.5) * frame[i]) };
            let low: [f64; 2] = std::array::from_fn(|i| marks.iter().map(|m| at(m)[i]).fold(f64::MAX, f64::min));
            let high: [f64; 2] = std::array::from_fn(|i| marks.iter().map(|m| at(m)[i]).fold(f64::MIN, f64::max));
            // All places in one view, with some air around them.
            let fits = (0..2).map(|i| 0.8 * frame[i] / (high[i] - low[i]).max(1.0)).fold(most, f64::min);
            let view = |c: [f64; 2], z: f64| -> ([f64; 2], f64) {
                let room = |i: usize| frame[i] / 2.0 * (1.0 - 1.0 / z);
                (std::array::from_fn(|i| c[i].clamp(-room(i), room(i))), z)
            };
            let views = if fits >= LEAST { vec![view(std::array::from_fn(|i| (low[i] + high[i]) / 2.0), fits); marks.len()] } else { marks.iter().map(|m| view(at(m), most)).collect() };
            Look { marks, views }
        })
        .collect()
}
