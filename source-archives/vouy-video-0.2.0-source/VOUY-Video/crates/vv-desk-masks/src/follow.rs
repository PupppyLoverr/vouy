//! Follows what is inside a mask through the frames of its clip, and keeps how sure it was at each of them.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{App, Hsla};
use vv_core::edit::MaskPatch;
use vv_core::model::{Clip, Mask};
use vv_core::{Command, Id, Param};
use vv_engine::media_io::{ReadOptions, VideoReader};
use vv_engine::render::track::PointTracker;

use crate::masks::State;
use crate::shape::{self, Lie};
use crate::state::{app, transport};
use crate::theme::Theme;
use crate::ui::{Tone, toast, toast_with};

/// Below this the tool asks to look.
pub const WEAK: f32 = 0.6;
/// Below this it has lost what it followed.
const LOST: f32 = 0.25;

/// What the work on another thread has found so far.
#[derive(Default)]
pub struct Found {
    /// Frame of the clip, how far the middle has moved, and how sure that is.
    pub steps: Vec<(i64, [f64; 2], f32)>,
    pub lost: Option<i64>,
    pub error: Option<String>,
    pub over: bool,
}

pub struct Run {
    pub job: vv_engine::JobId,
    pub clip: Id,
    pub mask: Id,
    pub back: bool,
    /// The frame of the clip it began at, and the middle of the mask there.
    from: i64,
    center: [f64; 2],
    pub found: Arc<Mutex<Found>>,
}

impl Run {
    /// The frame of the clip it began at.
    pub fn at_start(&self) -> i64 {
        self.from
    }

    /// The frame it has come to.
    pub fn at(&self) -> i64 {
        self.found.lock().map(|f| f.steps.last().map_or(self.from, |s| s.0)).unwrap_or(self.from)
    }
}

/// Starts to follow from the playhead to the end of the clip, or back to its start.
pub fn start(c: &Clip, m: &Mask, back: bool, cx: &mut App) {
    let s = app(cx).read(cx);
    let (project, session) = (s.project.clone(), s.session.clone());
    let rate = s.sequence().settings.rate;
    let from = s.playhead() - c.start;
    let Some((media, offset)) = crate::masks::source(&project, &c.content) else { return };
    let Some(file) = project.media(media).map(|m| m.path.clone()) else { return };
    let aspect = crate::masks::aspect(c, &project);
    let lie = Lie::of(m, from as f64, rate.fps(), aspect);
    let Some((middle, size)) = shape::around(&shape::outline(&m.shape, &lie)) else { return };
    let locals: Vec<i64> = if back { (0..from).rev().collect() } else { (from + 1..c.duration).collect() };
    let map = c.time_map(rate);
    let found = Arc::new(Mutex::new(Found::default()));
    let put = found.clone();
    let job = session.run_job("Track the mask", "track", move |h| {
        let work = || -> Result<(), String> {
            let mut r = VideoReader::open(Path::new(&file), ReadOptions::default()).map_err(|e| e.to_string())?;
            let mut read = |l: i64| r.frame(map.at(l as f64) + offset, Some((960, 540)), vv_core::model::ColorMode::Rec709).map_err(|e| e.to_string());
            let mut t = PointTracker::new(&*read(from)?, middle.map(|v| v as f32), size.map(|v| v as f32));
            let count = locals.len().max(1);
            for (i, l) in locals.into_iter().enumerate() {
                let (p, sure) = t.next(&*read(l)?);
                let mut f = put.lock().map_err(|_| "The tracking stopped.")?;
                if sure < LOST {
                    f.lost = Some(l);
                    break;
                }
                f.steps.push((l, [f64::from(p[0]) - middle[0], f64::from(p[1]) - middle[1]], sure));
                drop(f);
                if !h.progress((i + 1) as f64 / count as f64, "Tracking") {
                    break;
                }
            }
            Ok(())
        };
        let done = work();
        if let Ok(mut f) = put.lock() {
            f.over = true;
            f.error = done.err();
        }
        Ok(serde_json::Value::Null)
    });
    let run = Run { job, clip: c.id, mask: m.id, back, from, center: lie.center, found };
    State::change(cx, |s| s.run = Some(run));
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(80)).await;
            if !cx.update(tick) {
                return;
            }
        }
    })
    .detach();
}

/// Draws how far it is, and keeps the track once it is over. False when there is nothing more to wait for.
fn tick(cx: &mut App) -> bool {
    let Some((job, over)) = State::get(cx).run.as_ref().map(|r| (r.job, r.found.lock().map(|f| f.over).unwrap_or(true))) else { return false };
    // A job that was taken off the list before it began never says that it is over.
    let over = over || !app(cx).read(cx).running_jobs().any(|j| j.id == job);
    if !over {
        State::change(cx, |_| {});
        return true;
    }
    let mut run = None;
    State::change(cx, |s| run = s.run.take());
    if let Some(run) = run {
        keep(run, cx);
    }
    false
}

fn keep(run: Run, cx: &mut App) {
    let Ok(mut found) = run.found.lock().map(|mut f| std::mem::take(&mut *f)) else { return };
    if let Some(e) = found.error.take() {
        toast(Tone::Bad, format!("The mask could not be tracked. {e}"), cx);
    }
    let s = app(cx).read(cx);
    let Some((_, c)) = s.sequence().find_clip(run.clip).map(|(t, c)| (t.id, c.clone())) else { return };
    let Some(m) = c.masks.iter().find(|m| m.id == run.mask) else { return };
    if let Some(l) = found.lost {
        let at = s.sequence().settings.rate.timecode(c.start + l);
        let frame = c.start + l;
        toast_with(Tone::Info, format!("The track is lost at {at}. Move the mask there and track on."), "Go there", move |_, cx| transport(cx).update(cx, |t, cx| t.seek(frame, cx)), cx);
    }
    if found.steps.is_empty() {
        return;
    }
    let mut list: BTreeMap<i64, f32> = m.sure.iter().copied().collect();
    list.retain(|t, _| if run.back { *t > run.from } else { *t < run.from });
    list.insert(run.from, 1.);
    list.extend(found.steps.iter().map(|(t, _, sure)| (*t, *sure)));
    let walk: Vec<(i64, [f64; 2])> = std::iter::once((run.from, run.center))
        .chain(found.steps.iter().map(|(t, by, _)| (*t, [run.center[0] + by[0], run.center[1] + by[1]])))
        .collect();
    let mut commands = keyframes(c.id, m, &walk, run.back);
    commands.push(Command::UpdateMask { id: m.id, patch: MaskPatch { sure: Some(list.into_iter().collect()), ..Default::default() } });
    let label = if run.back { "Track back" } else { "Track on" };
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, commands, cx));
}

/// Puts a way into the keyframes of the place. What lies on the other side of where it began stays.
fn keyframes(clip: Id, m: &Mask, walk: &[(i64, [f64; 2])], back: bool) -> Vec<Command> {
    let path = format!("mask.{}.center", m.id);
    let Some(from) = walk.first().map(|w| w.0) else { return vec![] };
    let old = m.params.get("center").map(|p: &Param| p.keys.iter().map(|k| k.t).collect::<Vec<_>>()).unwrap_or_default();
    let new = simple(walk, 0.0008);
    let gone = old.into_iter().filter(|t| if back { *t < from } else { *t > from }).filter(|t| new.iter().all(|n| n.0 != *t));
    let mut all: Vec<Command> = gone.map(|frame| Command::RemoveKey { clip, path: path.clone(), frame }).collect();
    all.extend(new.iter().map(|(frame, v)| Command::SetKey { clip, path: path.clone(), frame: *frame, value: (*v).into(), ease: None }));
    all
}

/// The way with only the frames that it needs to stay as close as `far` to all of them.
fn simple(walk: &[(i64, [f64; 2])], far: f64) -> Vec<(i64, [f64; 2])> {
    if walk.len() < 3 {
        return walk.to_vec();
    }
    let mut keep = vec![false; walk.len()];
    (keep[0], keep[walk.len() - 1]) = (true, true);
    let mut parts = vec![(0, walk.len() - 1)];
    while let Some((a, b)) = parts.pop() {
        let (p, q) = (walk[a], walk[b]);
        let off = |i: usize| {
            let t = (walk[i].0 - p.0) as f64 / (q.0 - p.0) as f64;
            let at = [0, 1].map(|k| p.1[k] + (q.1[k] - p.1[k]) * t);
            (walk[i].1[0] - at[0]).hypot(walk[i].1[1] - at[1])
        };
        let Some((i, d)) = (a + 1..b).map(|i| (i, off(i))).max_by(|x, y| x.1.total_cmp(&y.1)) else { continue };
        if d > far {
            keep[i] = true;
            parts.extend([(a, i), (i, b)]);
        }
    }
    walk.iter().zip(keep).filter(|(_, k)| *k).map(|(w, _)| *w).collect()
}

/// The stretches under the line, first and last frame, and the frame where each is weakest.
pub fn weak(list: &BTreeMap<i64, f32>) -> Vec<(i64, i64, i64)> {
    let mut out: Vec<(i64, i64, i64)> = vec![];
    for (t, v) in list.iter().filter(|(_, v)| **v < WEAK) {
        match out.last_mut().filter(|l| l.1 + 1 == *t) {
            Some(l) => {
                l.1 = *t;
                if *v < list[&l.2] {
                    l.2 = *t;
                }
            }
            None => out.push((*t, *t, *t)),
        }
    }
    out
}

/// One piece of the curve.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub points: Vec<(f32, f32)>,
    pub dashed: bool,
    pub color: Hsla,
}

/// The curve in pieces: a weak stretch is dashed, everything else is a plain line. `x` gives the place of a frame. Of
/// frames that fall on the same pixel only the weakest is drawn, so that a short weak place in a long clip is seen.
pub fn strokes(list: &BTreeMap<i64, f32>, x: impl Fn(i64) -> f32, high: f32, t: &Theme) -> Vec<Stroke> {
    let mut points: Vec<(i64, f32, f32)> = vec![];
    for (f, v) in list {
        let at = x(*f);
        match points.last_mut().filter(|p| p.1.floor() == at.floor()) {
            Some(p) if *v < p.2 => (p.0, p.2) = (*f, *v),
            Some(_) => {}
            None => points.push((*f, at, *v)),
        }
    }
    let mut out: Vec<Stroke> = vec![];
    for (i, p) in points.iter().enumerate() {
        let dashed = p.2 < WEAK;
        let here = (p.1, (1. - p.2.clamp(0., 1.)) * high);
        if out.last().is_none_or(|s| s.dashed != dashed) {
            // The pieces meet.
            let before = i.checked_sub(1).map(|i| (points[i].1, (1. - points[i].2.clamp(0., 1.)) * high));
            out.push(Stroke { points: before.into_iter().collect(), dashed, color: if dashed { t.text } else { t.dim } });
        }
        if let Some(s) = out.last_mut() {
            s.points.push(here);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use vv_core::ParamMap;
    use vv_core::model::MaskShape;

    use super::*;

    fn curve() -> BTreeMap<i64, f32> {
        (0..100i64).map(|i| (i, if (40..=52).contains(&i) { 0.6 - 0.02 * (7 - (i - 46).abs()) as f32 } else { 0.9 })).collect()
    }

    #[test]
    fn a_weak_stretch_is_never_drawn_in_peak() {
        for t in [Theme::dark(), Theme::light()] {
            // At every width, also where many frames share one pixel.
            for wide in [900., 90., 20.] {
                let all = strokes(&curve(), |f| f as f32 / 100. * wide, 100., &t);
                assert!(all.iter().all(|s| s.color != t.peak), "red is kept for sound that is too loud");
                let weak: Vec<_> = all.iter().filter(|s| s.dashed).collect();
                assert_eq!(weak.len(), 1);
                assert_eq!(weak[0].color, t.text);
                // Under the line of 60 % everything belongs to the dashed piece.
                assert!(all.iter().filter(|s| !s.dashed).flat_map(|s| &s.points).filter(|p| p.1 > 40.01).count() <= 1);
            }
        }
    }

    #[test]
    fn a_weak_stretch_says_its_frames_and_where_to_look() {
        assert_eq!(weak(&curve()), [(40, 52, 46)]);
        assert!(weak(&BTreeMap::from([(0, 0.6), (1, 0.95)])).is_empty());
        let two = BTreeMap::from([(3, 0.5), (4, 0.4), (9, 0.3)]);
        assert_eq!(weak(&two), [(3, 4, 4), (9, 9, 9)]);
    }

    #[test]
    fn tracking_on_leaves_what_was_tracked_before_it() {
        let mut params = ParamMap::new();
        let mut p = Param::from([0.5, 0.5]);
        for t in [0, 10, 30, 60] {
            p.set_key(t, [0.5, 0.5].into(), None);
        }
        params.insert("center".into(), p);
        let m = Mask { id: 7, name: "Bird".into(), shape: MaskShape::Ellipse, mode: Default::default(), invert: false, enabled: true, cuts_layer: false, params, sure: vec![] };
        let walk: Vec<_> = (20..=50i64).map(|t| (t, [0.5 + (t - 20) as f64 * 0.01, 0.5])).collect();
        let done = keyframes(1, &m, &walk, false);
        let gone: Vec<i64> = done.iter().filter_map(|c| if let Command::RemoveKey { frame, .. } = c { Some(*frame) } else { None }).collect();
        let new: Vec<i64> = done.iter().filter_map(|c| if let Command::SetKey { frame, .. } = c { Some(*frame) } else { None }).collect();
        assert_eq!((gone, new), (vec![30, 60], vec![20, 50]), "a straight way needs its two ends");
        let back: Vec<_> = walk.iter().rev().copied().collect();
        let gone = keyframes(1, &m, &back, true).into_iter().filter(|c| matches!(c, Command::RemoveKey { frame: 0 | 10 | 30, .. })).count();
        assert_eq!(gone, 3);
    }

    #[test]
    fn a_way_keeps_its_bends() {
        let walk: Vec<_> = (0..=20i64).map(|t| (t, [if t < 10 { t as f64 * 0.01 } else { 0.2 - t as f64 * 0.01 }, 0.])).collect();
        assert_eq!(simple(&walk, 0.0008).iter().map(|w| w.0).collect::<Vec<_>>(), [0, 10, 20]);
    }
}
