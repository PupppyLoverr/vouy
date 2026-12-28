//! Where people and movement are, several times a second. Every moment of a file is looked at once, whatever number of clips use it.

use crate::shots::{Glance, SIZE};
use crate::{AiError, Progress, Result, Toolbox};
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vv_core::{ColorMode, Id, MediaItem};
use vv_media::{MediaError, ReadOptions, VideoReader};

/// What is worth keeping in view at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sight {
    /// Seconds in the media.
    pub time: f64,
    /// Faces as `[x, y, w, h]`, 0 to 1.
    pub faces: Vec<[f32; 4]>,
    /// Centre of the subject or the movement, 0 to 1.
    pub point: [f32; 2],
    /// How clear that centre is, from 0.
    pub weight: f32,
    /// The picture jumps to another shot between the last moment and this one.
    pub cut: bool,
}

/// Moments looked at per second. They lie on a grid that starts with the file, so that clips share them.
const RATE: f64 = 5.0;
/// Seconds between the two pictures that show movement.
const GAP: f64 = 1.0 / 12.0;
/// The subject is only looked for at every fourth moment.
const SUBJECT: u32 = 4;
/// Moments that one thread looks at in one go: half a minute.
const PIECE: u32 = 150;
/// Decoding through a hole this long costs less than another start.
const HOLE: u32 = 10;

/// What one moment of a file shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Moment {
    /// Its number on the grid.
    n: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    faces: Vec<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subject: Option<([f32; 2], f32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moved: Option<([f32; 2], f32)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    cut: bool,
}

/// The moments of one file that somebody looked at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// In order, each once.
    moments: Vec<Moment>,
}

/// Moments that a part of a file needs, one more on each side.
fn moments(span: [f64; 2], duration: f64) -> Range<u32> {
    if duration <= 0.0 {
        return 0..1;
    }
    let at = |s: f64| (s.clamp(0.0, duration) * RATE).max(0.0);
    at(span[0]).floor() as u32..(at(span[1]).ceil() as u32).min((duration * RATE).floor() as u32) + 1
}

impl Seen {
    pub fn is_empty(&self) -> bool {
        self.moments.is_empty()
    }

    /// Moments that these parts of a file need and nobody looked at.
    fn lacks(&self, spans: &[[f64; 2]], duration: f64) -> Vec<Range<u32>> {
        let mut wanted: Vec<Range<u32>> = spans.iter().map(|s| moments(*s, duration)).collect();
        wanted.sort_by_key(|r| r.start);
        let mut out: Vec<Range<u32>> = vec![];
        for r in wanted {
            // What the parts before it did not ask for yet, without what is known.
            let from = out.last().map_or(r.start, |l| l.end.max(r.start));
            let known = self.moments.partition_point(|m| m.n < from);
            let mut known = self.moments[known..].iter().map(|m| m.n).peekable();
            for n in from..r.end {
                if known.next_if_eq(&n).is_some() {
                    continue;
                }
                match out.last_mut() {
                    Some(l) if n <= l.end + HOLE => l.end = n + 1,
                    _ => out.push(n..n + 1),
                }
            }
        }
        out
    }

    fn add(&mut self, new: Vec<Moment>) {
        self.moments.extend(new);
        // The first finding stays, so that a second look changes nothing.
        self.moments.sort_by_key(|m| m.n);
        self.moments.dedup_by_key(|m| m.n);
    }

    /// What part of a file shows, in seconds. The subject is only looked for now and then, so the nearest finding in the same
    /// shot counts.
    pub fn sights(&self, span: [f64; 2]) -> Vec<Sight> {
        let (a, b) = ((span[0].max(0.0) * RATE).floor() as u32, (span[1].max(0.0) * RATE).ceil() as u32);
        let m = &self.moments[self.moments.partition_point(|m| m.n < a)..self.moments.partition_point(|m| m.n <= b)];
        let cut = |i: usize| i > 0 && (m[i].cut || m[i].n > m[i - 1].n + 1);
        let shot: Vec<usize> = (0..m.len())
            .scan(0, |n, i| {
                *n += cut(i) as usize;
                Some(*n)
            })
            .collect();
        let mut out = Vec::with_capacity(m.len());
        for i in 0..m.len() {
            let near = |j: &usize| shot[*j] == shot[i] && m[*j].subject.is_some();
            let subject =
                (0..=4).find_map(|d| i.checked_sub(d).filter(near).or(Some(i + d).filter(|j| *j < m.len()).filter(near))).and_then(|j| m[j].subject);
            let (mut x, mut y, mut w) = (0.0, 0.0, 0.0);
            for (p, k) in subject.into_iter().chain(m[i].moved.map(|m| (m.0, m.1 * 0.6))) {
                (x, y, w) = (x + p[0] * k, y + p[1] * k, w + k);
            }
            let point = if w > 1e-3 { [x / w, y / w] } else { [0.5, 0.5] };
            out.push(Sight { time: m[i].n as f64 / RATE, faces: m[i].faces.clone(), point, weight: w, cut: m[i].cut && i > 0 });
        }
        out
    }
}

/// Looks at some moments of a file, one after another. `step` is called after each and says whether to go on.
fn look(path: &Path, part: Range<u32>, threads: u32, step: &dyn Fn() -> bool) -> Result<Vec<Moment>> {
    let failed = |e: MediaError| if matches!(e, MediaError::Cancelled) { AiError::Cancelled } else { AiError::Failed(e.to_string()) };
    let mut reader = VideoReader::open(path, ReadOptions { threads }).map_err(failed)?;
    if !reader.info().has_video {
        return Err(AiError::Invalid("This file has no picture to look at.".into()));
    }
    let still = reader.info().duration <= 0.0;
    let round = |v: f32| (v * 1e4).round() / 1e4;
    let mut read = |t: f64| reader.frame(t, Some((SIZE, SIZE)), ColorMode::Rec709).map_err(failed);
    let mut last: Option<Glance> = None;
    let mut out = vec![];
    // The moment before shows whether the first one belongs to another shot.
    for n in part.start.saturating_sub(1)..part.end {
        let t = n as f64 / RATE;
        let a = match read(t) {
            Ok(f) => f,
            // A damaged end should not lose the rest.
            Err(e) if out.is_empty() && n >= part.start || matches!(e, AiError::Cancelled) => return Err(e),
            Err(_) if n < part.start => continue,
            Err(_) => break,
        };
        let next = if still { None } else { read(t + GAP).ok() };
        let g = Glance::new(&a, next.as_ref(), n.is_multiple_of(SUBJECT));
        if n >= part.start {
            let spot = |s: ([f32; 2], f32)| (s.0.map(round), round(s.1));
            out.push(Moment { n, faces: g.faces.iter().map(|f| f.map(round)).collect(), subject: g.subject.map(spot), moved: g.moved.map(spot), cut: last.as_ref().is_some_and(|l| g.jumps(l)) });
            if !step() {
                return Err(AiError::Cancelled);
            }
        }
        last = Some(g);
    }
    Ok(out)
}

/// Looks at part of a film, or at a photo, five times a second.
pub fn watch(path: &Path, span: [f64; 2], progress: Progress) -> Result<Vec<Sight>> {
    let duration = VideoReader::open(path, ReadOptions::default()).map_err(|e| AiError::Failed(e.to_string()))?.info().duration;
    let part = moments(span, duration);
    let (count, done) = (part.len() as f64, std::cell::Cell::new(0.0));
    let found = look(path, part, 0, &|| {
        done.set(done.get() + 1.0);
        progress(done.get() / count, NOTE)
    })?;
    Ok(Seen { moments: found }.sights(span))
}

const NOTE: &str = "Looking for people and movement";

/// What was seen in each file.
pub(super) type Album = HashMap<Id, Seen>;

struct Piece {
    /// Which of the files.
    file: usize,
    part: Range<u32>,
}

/// Looks at everything that these parts of files need and that nobody looked at before. Several threads work on parts of
/// their own. What was seen is kept as it comes, so a stopped look goes on where it was.
pub(super) fn study(wanted: &[(Arc<MediaItem>, Vec<[f64; 2]>)], tools: &dyn Toolbox, progress: Progress) -> Result<Album> {
    let known: Vec<Mutex<(Seen, Instant)>> = wanted.iter().map(|(m, _)| Mutex::new((tools.seen(m).unwrap_or_default(), Instant::now()))).collect();
    let mut pieces: Vec<Piece> = vec![];
    for (file, (m, spans)) in wanted.iter().enumerate() {
        for r in known[file].lock().0.lacks(spans, m.info.duration) {
            pieces.extend(r.clone().step_by(PIECE as usize).map(|a| Piece { file, part: a..(a + PIECE).min(r.end) }));
        }
    }
    let total: usize = pieces.iter().map(|p| p.part.len()).sum();
    let left: Vec<AtomicUsize> = (0..wanted.len()).map(|f| AtomicUsize::new(pieces.iter().filter(|p| p.file == f).count())).collect();
    let (next, seen, stop) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicBool::new(false));
    let (over, changed) = (Mutex::new(0usize), Condvar::new());
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8).min(pieces.len());
    // With fewer parts than cores a decoder may use more than one.
    let inner = (std::thread::available_parallelism().map_or(2, |n| n.get()) / threads.max(1)).clamp(1, 4) as u32;
    let work = |me: usize| {
        loop {
            while me > 0 && me >= tools.hands() && !stop.load(Ordering::Relaxed) && next.load(Ordering::Relaxed) < pieces.len() {
                std::thread::sleep(Duration::from_millis(100));
            }
            let Some(p) = pieces.get(next.fetch_add(1, Ordering::Relaxed)).filter(|_| !stop.load(Ordering::Relaxed)) else { return };
            let m = &wanted[p.file].0;
            let counted = AtomicUsize::new(0);
            let found = look(&tools.quick(m), p.part.clone(), inner, &|| {
                counted.fetch_add(1, Ordering::Relaxed);
                seen.fetch_add(1, Ordering::Relaxed);
                !stop.load(Ordering::Relaxed)
            });
            // Files that cannot be read are planned from what is already known about their shots.
            seen.fetch_add(p.part.len() - counted.load(Ordering::Relaxed).min(p.part.len()), Ordering::Relaxed);
            let last = left[p.file].fetch_sub(1, Ordering::Relaxed) == 1;
            let mut k = known[p.file].lock();
            if let Ok(found) = found {
                k.0.add(found);
            }
            if last || k.1.elapsed() > Duration::from_secs(20) {
                tools.keep_seen(m, &k.0);
                k.1 = Instant::now();
            }
        }
    };
    std::thread::scope(|scope| {
        for me in 0..threads {
            let (work, over, changed) = (&work, &over, &changed);
            scope.spawn(move || {
                // Counted also when a decoder brings the thread down.
                struct Leaving<'a>(&'a Mutex<usize>, &'a Condvar);
                impl Drop for Leaving<'_> {
                    fn drop(&mut self) {
                        *self.0.lock() += 1;
                        self.1.notify_all();
                    }
                }
                let _leaving = Leaving(over, changed);
                tools.step_back();
                work(me);
            });
        }
        let mut done = over.lock();
        while *done < threads {
            changed.wait_for(&mut done, Duration::from_millis(200));
            if !stop.load(Ordering::Relaxed) && !progress(seen.load(Ordering::Relaxed) as f64 / total.max(1) as f64, NOTE) {
                stop.store(true, Ordering::Relaxed);
            }
        }
    });
    if stop.load(Ordering::Relaxed) {
        for ((m, _), k) in wanted.iter().zip(&known).filter(|(_, k)| !k.lock().0.is_empty()) {
            tools.keep_seen(m, &k.lock().0);
        }
        return Err(AiError::Cancelled);
    }
    Ok(wanted.iter().map(|(m, _)| m.id).zip(known.into_iter().map(|k| k.into_inner().0)).collect())
}

/// How many moments a study has to look at, for a word on how long it takes.
pub(super) fn to_see(wanted: &[(Arc<MediaItem>, Vec<[f64; 2]>)], tools: &dyn Toolbox) -> f64 {
    wanted.iter().map(|(m, spans)| tools.seen(m).unwrap_or_default().lacks(spans, m.info.duration).iter().map(|r| r.len()).sum::<usize>()).sum::<usize>() as f64 / RATE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(of: impl IntoIterator<Item = u32>) -> Seen {
        Seen { moments: of.into_iter().map(|n| Moment { n, subject: n.is_multiple_of(4).then_some(([n as f32 / 1000.0, 0.5], 1.0)), ..Default::default() }).collect() }
    }

    #[test]
    fn no_moment_is_looked_at_twice() {
        let none = Seen::default();
        // Three clips that share a part, one far away, and one at the end of the file.
        let spans = [[10.0, 14.0], [12.0, 20.0], [10.5, 11.0], [100.0, 101.0], [599.0, 700.0]];
        assert_eq!(none.lacks(&spans, 600.0), [50..101, 500..506, 2995..3001]);
        // A short hole is read through, a long one is not.
        assert_eq!(none.lacks(&[[0.0, 1.0], [2.0, 3.0], [9.0, 10.0]], 600.0), [0..16, 45..51]);
        let some = seen(50..80);
        assert_eq!(some.lacks(&spans, 600.0), [80..101, 500..506, 2995..3001]);
        assert!(some.lacks(&[[10.0, 15.8]], 600.0).is_empty());
        assert_eq!(none.lacks(&[[0.0, 0.0]], 0.0), [0..1]);
        let mut all = seen(50..80);
        all.add(seen(60..90).moments);
        assert_eq!(all, seen(50..90));
    }

    #[test]
    fn sights_of_a_part_do_not_reach_over_a_cut() {
        let mut s = seen(0..40);
        s.moments[18].cut = true;
        let v = s.sights([3.0, 5.0]);
        assert_eq!((v.first().unwrap().time, v.last().unwrap().time, v.len()), (3.0, 5.0, 11));
        assert_eq!(v.iter().filter(|s| s.cut).map(|s| s.time).collect::<Vec<_>>(), [3.6]);
        // 17 is nearest to the finding at 16, and 18 lies behind the cut and takes the one at 20.
        assert_eq!((v[2].point[0], v[3].point[0]), (0.016, 0.02));
    }
}
