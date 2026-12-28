//! Multicam: shows whoever speaks.

use super::kit::{Draft, place, plural};
use super::listen::{self, has_words};
use crate::{AiError, Plan, Result, Toolbox};
use vv_core::*;

const STEP: f64 = 0.1;

pub fn switch_speakers(project: &Project, clip: Id, tools: &dyn Toolbox) -> Result<Plan> {
    let (s, t, c) = project.find_clip(clip).ok_or_else(|| AiError::Invalid("That clip does not exist.".into()))?;
    let Content::Multicam { multicam, angle: now } = c.content else { return Err(AiError::Invalid("Choose a multicam clip. Sync the cameras first to make one.".into())) };
    let Some(mc) = project.multicam(multicam) else { return Err(AiError::Invalid("The cameras of this clip are missing.".into())) };
    let rate = s.settings.rate;
    let mut d = Draft::new(project, "Follow the speaker");
    if t.locked {
        d.warn(format!("Track '{}' is locked. Unlock it first.", t.name));
        return Ok(d.finish("Nothing was changed."));
    }
    if t.kind != TrackKind::Video {
        return Err(AiError::Invalid("Choose the picture part of the multicam clip.".into()));
    }
    if mc.angles.len() < 2 || c.speed.freeze {
        return Ok(d.finish("There is only one angle here, so there is nothing to switch."));
    }
    let map = c.time_map(rate);
    let steps = (rate.seconds(c.duration) / STEP).floor() as usize;
    // Level of each angle over the clip, set against its own quiet and loud parts so that microphones compare fairly.
    let raw: Vec<Vec<f32>> = mc
        .angles
        .iter()
        .map(|a| {
            let Some(mono) = project.media(a.media).filter(|m| m.info.has_audio).and_then(|m| tools.sound(m).ok()) else { return vec![] };
            let b = listen::blocks(&mono, STEP);
            (0..steps)
                .map(|i| {
                    let sec = map.at((i as f64 + 0.5) * STEP * rate.fps()) + a.offset;
                    if sec < 0.0 { 0.0 } else { b.get((sec / STEP) as usize).copied().unwrap_or(0.0) }
                })
                .collect()
        })
        .collect();
    let wide = mc.angles.iter().position(|a| {
        let n = a.name.to_lowercase();
        ["wide", "master", "both", "all", "group", "two shot", "total"].iter().any(|w| n.contains(w))
    });
    let level: Vec<Vec<f32>> = raw
        .iter()
        .map(|r| {
            let mut v: Vec<f32> = r.iter().copied().filter(|x| *x > 1e-5).collect();
            if v.len() < 10 {
                return vec![0.0; steps];
            }
            v.sort_by(f32::total_cmp);
            let (floor, top) = (v[v.len() / 5], v[v.len() * 95 / 100]);
            r.iter().map(|x| ((x - floor) / (top - floor).max(floor * 0.5 + 1e-5)).clamp(0.0, 1.5)).collect()
        })
        .collect();
    let speakers: Vec<usize> = (0..mc.angles.len()).filter(|i| Some(*i) != wide && level[*i].iter().any(|v| *v > 0.0)).collect();
    // Cameras in one room hear everybody. Without a difference between them the labels of the transcript have to tell.
    let apart = speakers.len() > 1 && {
        let mut diff = 0.0;
        let mut n = 0.0f32;
        for i in 0..steps {
            let mut v: Vec<f32> = speakers.iter().map(|s| level[*s][i]).collect();
            v.sort_by(|a, b| b.total_cmp(a));
            if v[0] > 0.3 {
                diff += (v[0] - v[1]) / v[0];
                n += 1.0;
            }
        }
        n > 0.0 && diff / n > 0.25
    };
    let mut want: Vec<Option<usize>> = vec![None; steps];
    let mut sure = 0.85;
    if apart {
        // Half a second of smoothing, so that a cough does not take the picture.
        let smooth: Vec<Vec<f32>> = level.iter().map(|l| (0..steps).map(|i| { let r = &l[i.saturating_sub(2)..(i + 3).min(steps)]; r.iter().sum::<f32>() / r.len() as f32 }).collect()).collect();
        for (i, w) in want.iter_mut().enumerate() {
            let mut v: Vec<(usize, f32)> = speakers.iter().map(|s| (*s, smooth[*s][i])).collect();
            v.sort_by(|a, b| b.1.total_cmp(&a.1));
            if v[0].1 < 0.22 {
                continue;
            }
            *w = if v[1].1 > 0.4 && v[1].1 > v[0].1 * 0.75 { wide } else { (v[0].1 > v[1].1 * 1.35).then_some(v[0].0) };
        }
    } else {
        let Some((names, by)) = labels(project, mc, &map, steps, rate) else {
            d.warn("The microphones sound alike and the transcript has no speaker names, so nobody can tell who talks. Give the speakers names in the transcript, or record each person with their own microphone.");
            return Ok(d.finish("Nothing was changed."));
        };
        let order: Vec<usize> = (0..mc.angles.len()).filter(|i| Some(*i) != wide).collect();
        let find = |n: &str| mc.angles.iter().position(|a| !n.is_empty() && a.name.to_lowercase().contains(&n.to_lowercase()));
        let angle: Vec<Option<usize>> = names.iter().enumerate().map(|(k, n)| find(n).or_else(|| order.get(k).copied()).or(wide)).collect();
        if names.iter().any(|n| find(n).is_none()) {
            sure = 0.5;
            d.warn("Speakers were matched to cameras in the order they talk. Name the angles after the people to be sure.");
        }
        for (w, b) in want.iter_mut().zip(by) {
            *w = b.and_then(|b| angle[b]);
        }
    }
    // Runs of one angle, short ones joined to the one before.
    let least = (1.8 / STEP) as usize;
    let mut runs: Vec<(usize, usize, usize)> = vec![];
    for (i, w) in want.iter().enumerate() {
        let Some(a) = w else { continue };
        match runs.last_mut() {
            Some(r) if r.2 == *a => r.1 = i + 1,
            _ => runs.push((i, i + 1, *a)),
        }
    }
    runs.retain(|r| r.1 - r.0 >= 4);
    let mut cuts: Vec<(usize, usize)> = vec![];
    for (from, to, a) in runs {
        match cuts.last() {
            Some(l) if l.1 == a => {}
            Some(l) if from - l.0 < least => {
                // A quick answer does not get a cut unless it goes on.
                if to - from >= least && to > l.0 + least {
                    let at = l.0 + least;
                    cuts.push((at, a));
                }
            }
            _ => cuts.push((from, a)),
        }
    }
    cuts.dedup_by_key(|c| c.1);
    if cuts.is_empty() {
        return Ok(d.finish("Nobody was heard clearly enough to switch angles."));
    }
    // Pictures change a moment before the voice.
    let mut list: Vec<(i64, usize)> = cuts.iter().map(|(i, a)| (c.start + rate.frames((*i as f64 * STEP - 0.2).max(0.0)), *a)).collect();
    list[0].0 = if list[0].0 - c.start < rate.frames(3.0) { c.start } else { list[0].0 };
    if list[0].1 == now {
        list.remove(0);
    }
    list.retain(|l| l.0 < c.end() - rate.frames(0.5));
    let n = list.len();
    let name = |a: usize| mc.angles.get(a).map_or("", |a| a.name.as_str());
    for (frame, a) in list.into_iter().rev() {
        let why = if Some(a) == wide { "Two people talk at once." } else { "This person starts to talk." };
        d.step(format!("Show '{}' from {}", name(a), place(rate, frame)), why, sure).at = Some([frame, c.end()]);
        d.run(Command::SwitchAngle { clip, frame, angle: a })?;
    }
    if n == 0 {
        return Ok(d.finish("The right person is already on screen the whole time."));
    }
    Ok(d.finish(format!("Switches cameras {}. The cuts can be moved like any other.", if n == 1 { "once".into() } else { plural(n, "time", "times") })))
}

/// Speaker names in the order they talk, and who talks in each step.
fn labels(p: &Project, mc: &Multicam, map: &TimeMap, steps: usize, rate: Rate) -> Option<(Vec<String>, Vec<Option<usize>>)> {
    let first = mc.audio_angle.unwrap_or(0);
    let order = std::iter::once(first).chain((0..mc.angles.len()).filter(|i| *i != first));
    for i in order {
        let Some(a) = mc.angles.get(i) else { continue };
        let Some(m) = p.media(a.media).filter(|m| has_words(m)) else { continue };
        let words = &m.transcript.as_ref()?.words;
        let mut names: Vec<String> = vec![];
        for w in words.iter().filter(|w| !w.speaker.is_empty()) {
            if !names.contains(&w.speaker) {
                names.push(w.speaker.clone());
            }
        }
        if names.len() < 2 {
            continue;
        }
        let by = (0..steps)
            .map(|k| {
                let sec = map.at((k as f64 + 0.5) * STEP * rate.fps()) + a.offset;
                let j = words.partition_point(|w| w.end <= sec);
                words.get(j).filter(|w| w.start <= sec + 0.05).and_then(|w| names.iter().position(|n| *n == w.speaker))
            })
            .collect();
        return Some((names, by));
    }
    None
}
