//! Many versions of one main film: other words, other shapes, other lengths.
//!
//! Each version is a copy of the main film and a step of its own, so any of them can be left out. A shorter one leaves whole
//! scenes out. Speech is never made faster and no scene is cut short.

use super::{Copy, Eyes, Misfit, Words, misfits, needed_for, plan_copy, shape, shapes, watch};
use crate::planners::kit;
use crate::{AiError, Plan, Progress, Result, Step, Toolbox};
use vv_core::edit::{Edge, TrackPatch};
use vv_core::*;

/// Most films in one go.
const MOST: usize = 200;

#[derive(Clone, Debug, Default)]
pub struct Version {
    pub name: String,
    /// The row of the table it came from, as a spreadsheet counts.
    pub row: usize,
    pub words: Vec<Words>,
}

#[derive(Clone, Debug, Default)]
pub struct Ask {
    /// None keeps the words of the main film.
    pub versions: Vec<Version>,
    /// None keeps its shape.
    pub sizes: Vec<[u32; 2]>,
    /// None keeps its length.
    pub seconds: Vec<f64>,
    /// Names of scenes from the most important. The first and the last scene come first otherwise.
    pub keep: Vec<String>,
}

/// A film that the plan makes.
#[derive(Clone, Debug)]
pub struct Film {
    pub name: String,
    pub version: String,
    pub size: [u32; 2],
    pub seconds: f64,
    /// What was asked for, when it is another length.
    pub asked: Option<f64>,
    pub without: Vec<String>,
}

/// A film that is not made.
#[derive(Clone, Debug)]
pub struct Left {
    pub name: String,
    pub row: usize,
    pub misfits: Vec<Misfit>,
    pub why: String,
}

pub fn plan_variants(project: &Project, sequence: Id, ask: &Ask, tools: &dyn Toolbox, progress: Progress) -> Result<(Plan, Vec<Film>, Vec<Left>)> {
    let main = super::main_film(project, sequence);
    let film = project.sequence(main).ok_or_else(|| AiError::Invalid("This sequence is no longer in the project.".into()))?.clone();
    if film.clips().next().is_none() {
        return Err(AiError::Invalid(format!("\"{}\" is empty.", film.name)));
    }
    let versions = if ask.versions.is_empty() { vec![Version::default()] } else { ask.versions.clone() };
    let mut sizes: Vec<[u32; 2]> = vec![];
    for s in ask.sizes.iter().map(|s| s.map(|v| v & !1)) {
        if !sizes.contains(&s) {
            sizes.push(s);
        }
    }
    if sizes.is_empty() {
        sizes.push([film.settings.width, film.settings.height]);
    }
    let lengths: Vec<Option<f64>> = if ask.seconds.is_empty() { vec![None] } else { ask.seconds.iter().map(|s| Some(*s)).collect() };
    let count = versions.len() * sizes.len() * lengths.len();
    if count > MOST {
        return Err(AiError::Invalid(format!("These are {count} films. Up to {MOST} are made at once.")));
    }
    let album = watch::study(&needed_for(project, main, &sizes)?, tools, &|part, note| progress(part * 0.5, note))?;
    let eyes: Eyes = &|item, span, _, _| Ok(album.get(&item.id).map(|s| s.sights(span)).unwrap_or_default());
    let mut d = kit::Draft::new(project, format!("Make {count} films from \"{}\"", film.name));
    let (mut films, mut left) = (vec![], vec![]);
    let mut n = 0;
    for v in &versions {
        for [w, h] in &sizes {
            for length in &lengths {
                n += 1;
                if !progress(0.5 + 0.5 * n as f64 / count as f64, "Making the versions") {
                    return Err(AiError::Cancelled);
                }
                let (s, old, new) = shapes(&d.project, main, *w, *h)?;
                let form = shape(new[0], new[1]);
                let long = length.map(seconds_of);
                let name = [Some(film.name.clone()), Some(v.name.clone()).filter(|n| !n.is_empty()), Some(form), long.clone()].into_iter().flatten().collect::<Vec<_>>().join(", ");
                let differs = [Some(v.name.clone()).filter(|n| !n.is_empty()), long].into_iter().flatten().collect();
                let mut one = kit::Draft::new(&d.project, name.clone());
                one.absorb(plan_copy(&d.project, &s, old, new, &Copy { name: Some(name.clone()), words: &v.words, differs }, eyes)?)?;
                let copy = one.project.active_sequence;
                let without = match length.map(|l| shorten(&mut one, copy, l, &ask.keep)).transpose()? {
                    Some(Ok(w)) => w,
                    None => vec![],
                    Some(Err(why)) => {
                        left.push(Left { name, row: v.row, misfits: vec![], why });
                        continue;
                    }
                };
                let bad = misfits(&one.project, copy);
                if !bad.is_empty() {
                    left.push(Left { name, row: v.row, misfits: bad, why: "A text does not fit.".into() });
                    continue;
                }
                let now = one.sequence(copy)?;
                films.push(Film { name: name.clone(), version: v.name.clone(), size: [now.settings.width, now.settings.height], seconds: now.settings.rate.seconds(now.duration()), asked: *length, without });
                // The main film stays open.
                let commands = one.plan.steps.into_iter().flat_map(|s| s.commands).filter(|c| !matches!(c, Command::SetActiveSequence { .. })).collect();
                let open = d.project.active_sequence;
                d.project = one.project;
                d.project.active_sequence = open;
                d.plan.steps.push(Step { title: format!("Make \"{name}\""), confidence: 0.8, commands, ..Default::default() });
                one.plan.warnings.into_iter().for_each(|w| d.warn(w));
            }
        }
    }
    let summary = format!("{} films from \"{}\".{}", films.len(), film.name, if left.is_empty() { String::new() } else { format!(" {} are left out.", left.len()) });
    Ok((d.finish(summary), films, left))
}

fn seconds_of(s: f64) -> String {
    format!("{} s", (s * 100.0).round() / 100.0)
}

/// Leaves scenes out until the film is no longer than asked. Gives the names of those, or why it cannot be done.
fn shorten(d: &mut kit::Draft, id: Id, seconds: f64, keep: &[String]) -> Result<std::result::Result<Vec<String>, String>> {
    let s = d.sequence(id)?;
    let (rate, end) = (s.settings.rate, s.duration());
    let most = rate.frames(seconds);
    if end <= most {
        return Ok(Ok(vec![]));
    }
    if s.scenes.is_empty() {
        return Err(AiError::Invalid("A shorter version leaves scenes out, and this film has none. Name them with scene_edit first.".into()));
    }
    let mut order: Vec<usize> = vec![];
    for k in keep {
        let i = s.scenes.iter().position(|x| x.name.trim().eq_ignore_ascii_case(k.trim())).ok_or_else(|| {
            AiError::Invalid(format!("There is no scene '{k}'. There are: {}.", s.scenes.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ")))
        })?;
        order.push(i);
    }
    let must = if keep.is_empty() { 2.min(s.scenes.len()) } else { 1 };
    order.extend([0, s.scenes.len() - 1]);
    order.extend(0..s.scenes.len());
    let mut chosen: Vec<usize> = vec![];
    let mut sum = 0;
    let mut tried: Vec<usize> = vec![];
    for i in order {
        if tried.contains(&i) {
            continue;
        }
        tried.push(i);
        let long = s.scenes[i].end().min(end) - s.scenes[i].start;
        if sum + long <= most {
            chosen.push(i);
            sum += long;
        } else if tried.len() <= must {
            let names: Vec<String> = tried.iter().map(|i| format!("\"{}\"", s.scenes[*i].name)).collect();
            return Ok(Err(format!("{} alone {} {}, more than {}.", names.join(" and "), if names.len() == 1 { "takes" } else { "take" }, seconds_of(rate.seconds(sum + long)), seconds_of(seconds))));
        }
    }
    chosen.sort();
    let without = s.scenes.iter().enumerate().filter(|(i, _)| !chosen.contains(i)).map(|(_, x)| x.name.clone()).collect();
    let kept: Vec<[i64; 2]> = chosen.iter().map(|i| [s.scenes[*i].start, s.scenes[*i].end().min(end)]).collect();
    // Music runs on under the cuts, so it stays where it is and ends with the film.
    let lock = |d: &mut kit::Draft, id: Id, on: bool| d.run(Command::UpdateTrack { id, patch: TrackPatch { locked: Some(on), ..Default::default() } });
    let shut: Vec<Id> = s.tracks.iter().filter(|t| t.locked).map(|t| t.id).collect();
    let music: Vec<Id> = s.tracks.iter().filter(|t| t.kind == TrackKind::Audio && t.group() == TrackRole::Music).map(|t| t.id).collect();
    for t in &s.tracks {
        let on = music.contains(&t.id);
        if t.locked != on {
            lock(d, t.id, on)?;
        }
    }
    let mut to = end;
    for [a, b] in kept.iter().rev() {
        if to > *b {
            d.run(Command::GoOn { command: Box::new(Command::Extract { sequence: id, from: *b, to }) })?;
        }
        to = *a;
    }
    if to > 0 {
        d.run(Command::GoOn { command: Box::new(Command::Extract { sequence: id, from: 0, to }) })?;
    }
    for t in &music {
        lock(d, *t, false)?;
        for c in s.track(*t).map(|t| t.clips.clone()).unwrap_or_default() {
            under(d, &c, &kept, sum, rate)?;
        }
    }
    for t in &shut {
        lock(d, *t, true)?;
    }
    d.run(Command::SetMarks { sequence: id, mark_in: None, mark_out: None })?;
    Ok(Ok(without))
}

/// Ends a music clip with the shorter film and moves its changes of level to where their scenes are now.
fn under(d: &mut kit::Draft, c: &Clip, kept: &[[i64; 2]], end: i64, rate: Rate) -> Result<()> {
    if c.start >= end {
        d.run(Command::RemoveClips { ids: vec![c.id], ripple: false, linked: false })?;
        return Ok(());
    }
    let fps = rate.fps();
    let path = || "audio.volume".to_string();
    if let Some(p) = c.audio.params.get("volume").filter(|p| !p.keys.is_empty()) {
        let level = |f: i64| registry::STRIP.value(&c.audio.params, "volume", (f - c.start) as f64, fps).num();
        let mut keys: Vec<(i64, f64, Ease)> = vec![];
        let mut at = 0;
        for [a, b] in kept {
            keys.push((at, level(*a), Ease::Linear));
            keys.extend(p.keys.iter().filter(|k| k.t + c.start > *a && k.t + c.start < b - 1).map(|k| (k.t + c.start - a + at, k.v.num(), k.ease)));
            keys.push((at + b - a - 1, level(b - 1), Ease::Linear));
            at += b - a;
        }
        d.run(Command::ClearKeys { clip: c.id, path: path() })?;
        for (f, v, ease) in keys.into_iter().filter(|k| k.0 >= c.start && k.0 < end.min(c.end())) {
            d.run(Command::SetKey { clip: c.id, path: path(), frame: f - c.start, value: Value::Num((v * 100.0).round() / 100.0), ease: Some(ease) })?;
        }
    }
    if c.end() > end {
        d.run(Command::Trim { id: c.id, edge: Edge::End, to: end, ripple: false, linked: false })?;
        d.run(Command::SetParam { clip: c.id, path: "audio.fade_out".into(), value: Value::Num(rate.frames(1.2).min((end - c.start) / 3) as f64) })?;
    }
    Ok(())
}
