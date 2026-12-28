//! Finds cuts and describes shots.
//!
//! Pictures are read once, small and in order. A first thread reads them, this one compares them, and a third describes each
//! shot from a few kept pictures as soon as its end is known.

mod cuts;
mod describe;
mod look;
mod motion;
mod overview;

use crate::{AiError, Progress, Result};
use cuts::Step;
use describe::Travel;
pub(crate) use describe::hsv;
use look::Look;
use motion::Move;
pub use overview::{Sight, overview, sights};
use rayon::prelude::*;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use vv_core::{ColorMode, Shot};
use vv_frame::Frame;
use vv_media::{MediaError, ReadOptions, VideoReader};

/// Longest side of the pictures that are read.
pub(crate) const SIZE: usize = 320;
/// Pictures looked at per second. More does not find more cuts.
const RATE: f64 = 30.0;
/// Pictures handled at once.
const BATCH: usize = 24;

/// Finds cuts and describes each shot: light, motion, sharpness, focus point, faces, camera move, tags, score and descriptor.
pub fn analyse(path: &Path, progress: Progress) -> Result<Vec<Shot>> {
    let failed = |e: MediaError| if matches!(e, MediaError::Cancelled) { AiError::Cancelled } else { AiError::Failed(e.to_string()) };
    let mut reader = VideoReader::open(path, ReadOptions::default()).map_err(failed)?;
    let info = reader.info().clone();
    let fps = info.rate.fps();
    if !info.has_video {
        return Err(AiError::Invalid("This file has no picture to look at.".into()));
    }
    if info.duration <= 0.0 || fps <= 0.0 {
        let f = reader.frame(0.0, Some((SIZE, SIZE)), ColorMode::Rec709).map_err(failed)?;
        return Ok(vec![still(&f)]);
    }
    let every = (fps / RATE).round().max(1.0);
    let count = (info.duration * fps / every).ceil().max(1.0) as usize;
    let time = move |i: usize| (i as f64 + 0.25 / every) * every / fps;
    analyse_pictures(count, fps / every, info.duration, progress, |i| reader.frame(time(i), Some((SIZE, SIZE)), ColorMode::Rec709).map(Some).map_err(failed))
}

/// Describes one picture, for photos.
pub fn still(frame: &Arc<Frame>) -> Shot {
    let small = small(frame);
    let look = Look::new(&small);
    describe::shot([0.0, 0.0], &[(0, small)], &[look.stats], &Travel::default())
}

/// How sharp the sharpest parts of a picture are, from 0 to 1, in the size it has.
pub(crate) fn sharpness(frame: &Frame) -> f32 {
    Look::new(frame).stats.sharpness
}

/// How sharp the clear edges of a picture are, from 0 to 1. [`sharpness`] looks for fine structure, and a drawing with flat
/// fields has none: there it says 0 for the cleanest edge. 0 for a picture with few edges.
pub(crate) fn edge(frame: &Frame) -> f32 {
    let (w, h) = (frame.width(), frame.height());
    if w < 16 || h < 16 {
        return 0.0;
    }
    let y: Vec<f32> = frame.pixels().iter().map(|p| vv_frame::luma([p[0], p[1], p[2]])).collect();
    let mut rises = vec![];
    let mut line = |at: &dyn Fn(usize) -> f32, n: usize| {
        let v: Vec<f32> = (0..n).map(at).collect();
        for i in 4..n - 4 {
            // The step across two pixels, where it is the largest one around, against all that the light changes here.
            let step = |i: usize| (v[i + 1] - v[i - 1]).abs();
            let here = step(i);
            if here < 0.02 || (i - 3..=i + 3).any(|k| step(k) > here) {
                continue;
            }
            let (low, high) = v[i - 4..=i + 4].iter().fold((f32::MAX, f32::MIN), |(l, t), x| (l.min(*x), t.max(*x)));
            if high - low > 0.1 {
                rises.push(here / (high - low));
            }
        }
    };
    (0..h).for_each(|j| line(&|i| y[j * w + i], w));
    (0..w).for_each(|i| line(&|j| y[j * w + i], h));
    if rises.len() < 200 {
        return 0.0;
    }
    let k = rises.len() / 2;
    let middle = *rises.select_nth_unstable_by(k, f32::total_cmp).1;
    ((middle - 0.5) / 0.4).clamp(0.0, 1.0)
}

/// The picture in the size that shots are looked at.
fn small(frame: &Arc<Frame>) -> Arc<Frame> {
    if frame.width().max(frame.height()) > SIZE {
        let (w, h) = Frame::fit_size(frame.width(), frame.height(), (SIZE, SIZE));
        Arc::new(frame.resized(w, h))
    } else {
        frame.clone()
    }
}

/// What one moment shows, for following a subject through a shot.
pub(crate) struct Glance {
    pub faces: Vec<[f32; 4]>,
    /// Centre and clearness of what stands out. Only looked for when asked, and not when there are faces.
    pub subject: Option<([f32; 2], f32)>,
    /// Centre and strength of what moves on its own.
    pub moved: Option<([f32; 2], f32)>,
    look: Look,
}

impl Glance {
    /// `next` is a picture a moment later.
    pub fn new(frame: &Frame, next: Option<&Arc<Frame>>, subject: bool) -> Glance {
        let look = Look::new(frame);
        let faces: Vec<[f32; 4]> = crate::faces::look(frame, SIZE).into_iter().filter(|f| f.1 > 0.7 || f.0[2] * f.0[3] > 0.004).map(|f| f.0).collect();
        let subject = (subject && faces.is_empty()).then(|| describe::Spot::find(frame)).filter(|s| s.sure > 0.0).map(|s| (s.at, s.sure));
        let moved =
            next.map(|n| motion::between(&look, &Look::new(n)).place).filter(|p| p[2] > 1e-4).map(|p| ([p[0] / p[2], p[1] / p[2]], (p[2] * 6.0).min(1.0)));
        Glance { faces, subject, moved, look }
    }

    /// Whether another shot began between `last` and this moment.
    pub fn jumps(&self, last: &Glance) -> bool {
        self.look.difference(&last.look) > 24.0 && self.look.palette_shift(&last.look) > 0.3
    }
}

/// Like [`analyse`] for `count` pictures from any source, `fps` per second. `next` is called in order and may end early with `None`.
pub fn analyse_pictures(
    count: usize,
    fps: f64,
    duration: f64,
    progress: Progress,
    mut next: impl FnMut(usize) -> Result<Option<Arc<Frame>>> + Send,
) -> Result<Vec<Shot>> {
    std::thread::scope(|scope| {
        let (send, pictures) = sync_channel::<Result<Vec<Arc<Frame>>>>(2);
        scope.spawn(move || {
            let mut i = 0;
            while i < count {
                let mut batch = Vec::with_capacity(BATCH);
                let mut end = false;
                while batch.len() < BATCH && i < count {
                    match next(i) {
                        Ok(Some(f)) => batch.push(f),
                        Ok(None) => end = true,
                        Err(e) => {
                            // A damaged end should not lose the rest of the film.
                            if i == 0 || matches!(e, AiError::Cancelled) {
                                let _ = send.send(Err(e));
                                return;
                            }
                            end = true;
                        }
                    }
                    if end {
                        break;
                    }
                    i += 1;
                }
                if !batch.is_empty() && send.send(Ok(batch)).is_err() || end {
                    return;
                }
            }
        });
        let (tell, described) = sync_channel::<describe::Job>(4);
        let writer = scope.spawn(move || described.into_iter().map(describe::Job::run).collect::<Vec<Shot>>());

        let mut film = Film::new(fps);
        let mut done = 0;
        for batch in pictures {
            let batch = batch?;
            done += batch.len();
            film.add(batch);
            for job in film.finished(false, duration) {
                let _ = tell.send(job);
            }
            if !progress(done as f64 / count as f64 * 0.98, "Looking at shots") {
                return Err(AiError::Cancelled);
            }
        }
        for job in film.finished(true, duration) {
            let _ = tell.send(job);
        }
        drop(tell);
        let shots = writer.join().map_err(|_| AiError::Failed("Describing the shots stopped with an error.".into()))?;
        progress(1.0, "Done");
        Ok(shots)
    })
}

/// Everything known about the pictures so far, from the start of the current shot.
struct Film {
    fps: f64,
    /// Pictures between two that are compared for movement.
    stride: usize,
    /// Index of the first entry in `steps`.
    base: usize,
    steps: Vec<Step>,
    stats: Vec<look::Stats>,
    moves: Vec<(usize, Move)>,
    /// The last pictures, for comparing over a distance.
    recent: VecDeque<Arc<Look>>,
    seen: usize,
    kept: Vec<(usize, Arc<Frame>)>,
    spacing: usize,
}

impl Film {
    fn new(fps: f64) -> Film {
        Film {
            fps,
            stride: (fps / 12.0).round().max(1.0) as usize,
            base: 0,
            steps: vec![],
            stats: vec![],
            moves: vec![],
            recent: VecDeque::new(),
            seen: 0,
            kept: vec![],
            spacing: (fps * 0.4).round().max(1.0) as usize,
        }
    }

    /// Half lengths of the blends that are looked for, in pictures.
    fn spans(&self) -> [usize; 3] {
        [0.2, 0.4, 0.75].map(|s| (self.fps * s).round().max(2.0) as usize)
    }

    fn add(&mut self, batch: Vec<Arc<Frame>>) {
        let first = self.seen;
        let looks: Vec<Arc<Look>> = batch.par_iter().map(|f| Arc::new(Look::new(f))).collect();
        for (i, f) in batch.into_iter().enumerate() {
            if (first + i) % self.spacing == self.spacing / 2 || first + i == 0 {
                self.kept.push((first + i, f));
            }
        }
        // Index of the oldest picture in `recent` before this batch.
        let old = first - self.recent.len();
        self.recent.extend(looks);
        self.seen = first + (self.recent.len() + old - first);
        let recent = &self.recent;
        let at = |i: usize| &recent[i - old];
        let new: Vec<(Step, Option<Move>)> = (first..self.seen)
            .into_par_iter()
            .map(|i| {
                let s = at(i).stats;
                let mut step = Step { light: s.light, contrast: s.contrast, back: 255.0, like: 1.0, ..Default::default() };
                if i > old {
                    step.change = at(i).difference(at(i - 1));
                    if step.change > 6.0 {
                        step.palette = at(i).palette_shift(at(i - 1));
                        step.like = at(i).likeness(at(i - 1));
                    }
                }
                let m = (i % self.stride == 0 && i >= old + self.stride).then(|| motion::between(at(i - self.stride), at(i)));
                (step, m)
            })
            .collect();
        for (i, (step, m)) in new.into_iter().enumerate() {
            self.steps.push(step);
            self.stats.push(at(first + i).stats);
            if let Some(m) = m {
                self.moves.push((first + i, m));
            }
        }
        // Values that need later pictures.
        let spans = self.spans();
        let far = spans[2];
        let ready = first.saturating_sub(far).max(self.base)..self.seen;
        let late: Vec<(usize, Option<f32>, f32)> = ready
            .into_par_iter()
            .filter_map(|i| {
                let s = &self.steps[i - self.base];
                let mut back = None;
                if s.change > 6.0 && i > old {
                    let ahead = (self.fps * 0.14).round().max(2.0) as usize;
                    back = (i + 1..=i + ahead).filter(|j| *j < self.seen).map(|j| at(i - 1).difference(at(j))).reduce(f32::min);
                }
                let mut melt = 0f32;
                if i % 2 == 0 {
                    for k in spans {
                        if i < old + k || i + k >= self.seen {
                            continue;
                        }
                        let (a, b) = (at(i - k), at(i + k));
                        let gap = a.difference(b);
                        // A blend with black or white is a fade. Between flat pictures the light alone can look like a blend.
                        let plain = a.stats.contrast.min(b.stats.contrast) < 0.06;
                        if gap < 9.0 || plain || a.likeness(b) > 0.6 {
                            continue;
                        }
                        // No single step may hold most of the change, and the blend must be close to the middle of both.
                        let top = (i - k + 1..=i + k).filter(|j| *j >= self.base).map(|j| self.steps[j - self.base].change).fold(0.0, f32::max);
                        if top > gap * 0.45 {
                            continue;
                        }
                        let off = at(i).between(a, b);
                        melt = melt.max(((0.42 - off) / 0.3).clamp(0.0, 1.0));
                    }
                }
                (back.is_some() || melt > 0.0).then_some((i, back, melt))
            })
            .collect();
        for (i, back, melt) in late {
            let s = &mut self.steps[i - self.base];
            s.back = back.unwrap_or(s.back);
            s.melt = s.melt.max(melt);
        }
        // Blends are only tested on every second picture.
        for i in first.saturating_sub(far).max(self.base) + 1..self.seen.saturating_sub(1) {
            let k = i - self.base;
            if i % 2 == 1 && self.steps[k].melt == 0.0 {
                self.steps[k].melt = self.steps[k - 1].melt.min(self.steps[k + 1].melt);
            }
        }
        while self.recent.len() > far * 2 + 4 {
            self.recent.pop_front();
        }
        // Long shots keep fewer pictures.
        let begin = self.base;
        let firm = self.seen.saturating_sub(far * 3);
        let inside = self.kept.iter().filter(|k| k.0 >= begin && k.0 < firm).count();
        if inside > 24 {
            let mut n = 0;
            self.kept.retain(|k| {
                n += 1;
                k.0 >= firm || n % 2 == 1
            });
        }
    }

    /// Shots whose end is certain.
    fn finished(&mut self, end: bool, duration: f64) -> Vec<describe::Job> {
        let mut out = vec![];
        let margin = self.spans()[2] * 3 + 4;
        let marks = cuts::find(&self.steps, self.fps as f32);
        let base = self.base;
        let mut starts: Vec<usize> = marks.into_iter().map(|m| m + base).filter(|m| end || m + margin < self.seen).collect();
        if end && self.seen > base {
            starts.push(self.seen);
        }
        for stop in starts {
            let n = stop - self.base;
            let steps: Vec<Step> = self.steps.drain(..n).collect();
            let stats: Vec<look::Stats> = self.stats.drain(..n).collect();
            let first = self.base;
            let time = |i: usize| i as f64 / self.fps;
            let last = if end && stop == self.seen { duration.max(time(stop - 1)) } else { time(stop) };
            let split = self.moves.iter().position(|m| m.0 >= stop).unwrap_or(self.moves.len());
            // A move that starts before the cut compares two shots.
            let moves: Vec<Move> = self.moves.drain(..split).filter(|m| m.0 >= first + self.stride).map(|m| m.1).collect();
            let split = self.kept.iter().position(|k| k.0 >= stop).unwrap_or(self.kept.len());
            let kept: Vec<(usize, Arc<Frame>)> = self.kept.drain(..split).map(|(i, f)| (i.saturating_sub(first), f)).collect();
            let change = steps.iter().skip(1).map(|s| s.change).sum::<f32>() / (steps.len().max(2) - 1) as f32;
            out.push(describe::Job { span: [time(first), last], kept, stats, travel: Travel { moves, gap: self.stride as f64 / self.fps, change } });
            self.base = stop;
        }
        out
    }
}
