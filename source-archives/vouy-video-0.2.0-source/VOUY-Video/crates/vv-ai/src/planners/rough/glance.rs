//! Where something happens inside a long shot. The camera of a machine or a room stands still for minutes, and most of that is empty.

use super::super::footage::Take;
use crate::Toolbox;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime};
use vv_core::{ColorMode, Project};
use vv_media::{ReadOptions, VideoReader};

/// A shorter shot is one moment.
const LONG: f64 = 10.0;
/// Seconds between two looks, and the most looks at one shot.
const STEP: f64 = 0.5;
const MOST: f64 = 240.0;
/// Shots looked at for one film, and the longest that may take. Every shot gets its share of the time: on a slow computer only its beginning is known.
const SHOTS: usize = 24;
const PATIENCE: Duration = Duration::from_secs(36);
const SMALL: (usize, usize) = (48, 48);

/// How much stands or moves in front of the background, 0 to 1, at even steps through a shot.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Course {
    pub from: f64,
    pub step: f64,
    pub values: Vec<f32>,
}

impl Course {
    /// Up to where the shot was seen.
    pub fn end(&self) -> f64 {
        self.from + self.step * (self.values.len() as f64 - 0.5)
    }

    /// How much there is to see in a stretch. A stretch that is empty for a while counts as less than its mean.
    pub fn over(&self, from: f64, to: f64) -> f32 {
        let at = |s: f64| ((s - self.from) / self.step).round().max(0.0) as usize;
        let n = self.values.len();
        let v = &self.values[at(from).min(n - 1)..=at(to).min(n - 1)];
        let least = v.iter().copied().fold(f32::MAX, f32::min);
        // What matters should pass in the middle and not at a cut.
        let half = ((v.len() - 1) as f32 / 2.0).max(0.5);
        let (sum, all) = v.iter().enumerate().fold((0.0, 0.0), |(s, a), (i, x)| {
            let w = 1.0 - 0.5 * ((i as f32 - half) / half).abs().min(1.0);
            (s + x * w, a + w)
        });
        0.65 * sum / all + 0.35 * least
    }
}

type Key = (PathBuf, Option<SystemTime>, i64, i64);
static KNOWN: LazyLock<Mutex<HashMap<Key, Option<Arc<Course>>>>> = LazyLock::new(Default::default);

/// Looks through the long shots of a film. Shots that cannot be read are left out.
pub(crate) fn courses(p: &Project, takes: &[Take], tools: &dyn Toolbox) -> HashMap<usize, Arc<Course>> {
    let mut long: Vec<(usize, Key)> = takes
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.still && t.known && t.seconds() >= LONG)
        .filter_map(|(i, t)| {
            let path = tools.quick(p.media(t.media)?);
            let changed = std::fs::metadata(&path).ok()?.modified().ok();
            Some((i, (path, changed, (t.shot.start * 1e3) as i64, (t.shot.end * 1e3) as i64)))
        })
        .collect();
    long.sort_by(|a, b| takes[b.0].seconds().total_cmp(&takes[a.0].seconds()).then(a.0.cmp(&b.0)));
    long.truncate(SHOTS);
    let begun = Instant::now();
    let todo: Vec<&Key> = long.iter().map(|l| &l.1).filter(|k| !KNOWN.lock().contains_key(*k)).collect();
    let next = AtomicUsize::new(0);
    let hands = tools.hands().clamp(1, 4).min(todo.len().max(1));
    let share = PATIENCE.mul_f64((hands as f64 / todo.len().max(1) as f64).min(1.0));
    let part = Mutex::new(HashMap::new());
    std::thread::scope(|s| {
        for _ in 0..hands.min(todo.len()) {
            s.spawn(|| {
                while let Some(k) = todo.get(next.fetch_add(1, Ordering::Relaxed)).filter(|_| begun.elapsed() < PATIENCE) {
                    tools.step_back();
                    let (found, whole) = course(&k.0, k.2 as f64 / 1e3, k.3 as f64 / 1e3, Instant::now() + share);
                    let found = found.map(Arc::new);
                    // A look that was broken off may see more next time.
                    if whole {
                        KNOWN.lock().insert((*k).clone(), found);
                    } else if let Some(c) = found {
                        part.lock().insert((*k).clone(), c);
                    }
                }
            });
        }
    });
    let (known, part) = (KNOWN.lock(), part.into_inner());
    long.into_iter().filter_map(|(i, k)| known.get(&k).cloned().flatten().or_else(|| part.get(&k).cloned()).map(|c| (i, c))).collect()
}

/// What was found, and whether the whole shot was seen.
fn course(path: &Path, from: f64, to: f64, until: Instant) -> (Option<Course>, bool) {
    let Ok(mut reader) = VideoReader::open(path, ReadOptions { threads: 2 }) else { return (None, true) };
    let step = STEP.max((to - from) / MOST);
    let mut seen: Vec<Vec<[f32; 3]>> = vec![];
    let mut at = from + step / 2.0;
    while at < to - 0.04 {
        if Instant::now() > until {
            break;
        }
        let Ok(f) = reader.frame(at, Some(SMALL), ColorMode::Rec709) else { return (None, true) };
        seen.push(f.pixels().iter().map(|p| [0, 1, 2].map(|i| p[i].clamp(0.0, 1.0).sqrt())).collect());
        at += step;
    }
    (presence(&seen).map(|values| Course { from: from + step / 2.0, step, values }), at >= to - 0.04)
}

/// Compares every picture with what stands there most of the time.
fn presence(seen: &[Vec<[f32; 3]>]) -> Option<Vec<f32>> {
    let n = seen.first()?.len();
    if seen.len() < 6 || n == 0 || seen.iter().any(|s| s.len() != n) {
        return None;
    }
    let mut usual = vec![[0f32; 3]; n];
    let mut line = Vec::with_capacity(seen.len());
    for (i, u) in usual.iter_mut().enumerate() {
        for (c, v) in u.iter_mut().enumerate() {
            line.clear();
            line.extend(seen.iter().map(|s| s[i][c]));
            line.sort_by(f32::total_cmp);
            *v = line[line.len() / 2];
        }
    }
    let mut line = Vec::with_capacity(n);
    let mut apart = |s: &Vec<[f32; 3]>| {
        // A lamp or the exposure moves the whole picture. That is no event.
        let light = [0, 1, 2].map(|c| {
            line.clear();
            line.extend(s.iter().zip(&usual).map(|(a, b)| a[c] - b[c]));
            line.sort_by(f32::total_cmp);
            line[n / 2]
        });
        s.iter().zip(&usual).map(|(a, b)| (0..3).map(|c| (a[c] - b[c] - light[c]).abs()).sum::<f32>().min(0.75) / 3.0).sum::<f32>() / n as f32
    };
    let values: Vec<f32> = seen.iter().map(&mut apart).collect();
    let most = values.iter().copied().fold(0.0, f32::max);
    // Noise alone says nothing.
    (most > 0.012).then(|| values.iter().map(|v| v / most).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_belt_counts_less_than_one_with_something_on_it() {
        let empty = vec![[0.4f32; 3]; 100];
        let mut seen = vec![empty.clone(); 20];
        for s in &mut seen[12..15] {
            s[20..50].fill([0.9; 3]);
        }
        let c = Course { from: 0.25, step: 0.5, values: presence(&seen).unwrap() };
        assert!(c.over(6.0, 7.2) > 0.9 && c.over(1.0, 4.0) < 0.05, "{c:?}");
        assert!(presence(&vec![empty; 20]).is_none());
        // A brighter exposure is not something on the belt.
        for s in &mut seen[..6] {
            s.iter_mut().for_each(|p| *p = p.map(|v| v + 0.2));
        }
        let c = Course { from: 0.25, step: 0.5, values: presence(&seen).unwrap() };
        assert!(c.over(0.5, 2.4) < 0.1 && c.over(5.0, 8.0) > c.over(5.8, 8.8), "{c:?}");
    }
}
