//! Settings that follow the sound: how loud it is becomes ordinary keyframes.

use std::ops::Range;
use std::sync::Arc;
use vv_ai::Toolbox;
use vv_core::{Command, Ease, Id, Project, Value};

/// Which part of the sound counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Band {
    #[default]
    All,
    /// Kicks and bass, below about 150 Hz.
    Low,
    /// Voices and most instruments.
    Middle,
    /// Hi-hats and consonants, above about 4 kHz.
    High,
}

#[derive(Clone, Debug)]
pub struct Follow {
    pub clip: Id,
    pub path: String,
    /// The setting when it is quiet and when it is loudest.
    pub quiet: Value,
    pub loud: Value,
    pub band: Band,
    /// One track, or the whole mix.
    pub track: Option<Id>,
    /// Seconds until a peak has died away.
    pub release: f64,
}

/// A second order low-pass.
struct Low {
    k: [f32; 5],
    z: [f32; 2],
}

impl Low {
    fn new(freq: f32, rate: f32) -> Low {
        let w = std::f32::consts::TAU * (freq / rate).min(0.45);
        let (alpha, cos) = (w.sin() / std::f32::consts::SQRT_2, w.cos());
        let a = 1.0 + alpha;
        Low { k: [(1.0 - cos) / 2.0 / a, (1.0 - cos) / a, (1.0 - cos) / 2.0 / a, -2.0 * cos / a, (1.0 - alpha) / a], z: [0.0; 2] }
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.k[0] * x + self.z[0];
        self.z[0] = self.k[1] * x - self.k[3] * y + self.z[1];
        self.z[1] = self.k[2] * x - self.k[4] * y;
        y
    }
}

/// How loud each frame of a range is, from 0 to 1. The loudest moments are 1.
pub fn loudness(tools: &dyn Toolbox, project: &Project, sequence: Id, f: &Follow, range: Range<i64>) -> Result<Vec<f32>, String> {
    let s = project.sequence(sequence).ok_or("There is no such sequence.")?;
    let (rate, hz) = (s.settings.rate, s.settings.sample_rate);
    let mut alone = project.clone();
    if let Some(id) = f.track {
        let own = alone.sequences.iter_mut().find(|x| x.id == sequence).ok_or("There is no such sequence.")?;
        for t in &mut Arc::make_mut(own).tracks {
            if t.id == id || t.solo {
                let t = Arc::make_mut(t);
                t.solo = t.id == id;
                t.muted &= t.id != id;
            }
        }
    }
    let count = (range.end - range.start).max(0) as usize;
    let mut power = vec![(0f64, 0u32); count];
    let (mut low, mut high) = (Low::new(150.0, hz as f32), Low::new(4000.0, hz as f32));
    let (first, last) = (rate.sample(range.start, hz), rate.sample(range.end, hz));
    let (mut at, mut frame) = (0i64, 0usize);
    let real = tools.hear(&alone, sequence, &mut |block| {
        for (i, x) in block.chunks_exact(2).enumerate() {
            let n = at + i as i64;
            if n >= last {
                break;
            }
            let x = (x[0] + x[1]) * 0.5;
            let v = match f.band {
                Band::All => x,
                Band::Low => low.run(x),
                Band::High => x - high.run(x),
                Band::Middle => high.run(x) - low.run(x),
            };
            if n < first {
                continue;
            }
            while frame + 1 < count && n >= rate.sample(range.start + frame as i64 + 1, hz) {
                frame += 1;
            }
            power[frame].0 += (v * v) as f64;
            power[frame].1 += 1;
        }
        at += block.len() as i64 / 2;
    });
    if !real {
        return Err("The sound cannot be heard here.".into());
    }
    let mut level: Vec<f32> = power.iter().map(|(p, n)| (p / (*n).max(1) as f64).sqrt() as f32).collect();
    // One stray peak must not make everything else look quiet.
    let mut order = level.clone();
    order.sort_by(f32::total_cmp);
    let top = order.get((order.len() * 97 / 100).min(order.len().saturating_sub(1))).copied().unwrap_or(0.0);
    if top < 1e-4 {
        return Err("It is silent there. Choose another track or part of the sound.".into());
    }
    // Up at once, down slowly.
    let fall = (-1.0 / (f.release.max(0.001) * rate.fps())).exp() as f32;
    let mut now = 0f32;
    for v in &mut level {
        now = (*v / top).min(1.0).max(now * fall);
        *v = now;
    }
    Ok(level)
}

/// Frames that are enough to draw a curve again, never off by more than `by`.
fn corners(v: &[f32], by: f32) -> Vec<usize> {
    if v.len() < 3 {
        return (0..v.len()).collect();
    }
    let (mut keep, mut todo) = (vec![0, v.len() - 1], vec![(0, v.len() - 1)]);
    while let Some((a, b)) = todo.pop() {
        let line = |i: usize| v[a] + (v[b] - v[a]) * (i - a) as f32 / (b - a) as f32;
        let Some(i) = (a + 1..b).max_by(|x, y| (v[*x] - line(*x)).abs().total_cmp(&(v[*y] - line(*y)).abs())) else { continue };
        if (v[i] - line(i)).abs() > by {
            keep.push(i);
            todo.extend([(a, i), (i, b)]);
        }
    }
    keep.sort_unstable();
    keep
}

/// The keyframes that make a setting of a clip follow the sound under it.
pub fn commands(tools: &dyn Toolbox, project: &Project, f: &Follow) -> Result<Vec<Command>, String> {
    let (s, _, c) = project.find_clip(f.clip).ok_or("There is no such clip.")?;
    let level = loudness(tools, project, s.id, f, c.start..c.end())?;
    let mut out = vec![Command::ClearKeys { clip: c.id, path: f.path.clone() }, Command::SetParam { clip: c.id, path: f.path.clone(), value: f.quiet.clone() }];
    out.extend(corners(&level, 0.04).into_iter().map(|i| Command::SetKey {
        clip: c.id,
        path: f.path.clone(),
        frame: i as i64,
        value: f.quiet.mix(&f.loud, level[i] as f64),
        ease: Some(Ease::Linear),
    }));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn few_keys_draw_the_same_curve() {
        let v: Vec<f32> = (0..200).map(|i| (-((i % 40) as f32) / 8.0).exp()).collect();
        let k = corners(&v, 0.04);
        assert!(k.len() < 80, "{}", k.len());
        for w in k.windows(2) {
            for i in w[0]..=w[1] {
                let line = v[w[0]] + (v[w[1]] - v[w[0]]) * (i - w[0]) as f32 / (w[1] - w[0]) as f32;
                assert!((line - v[i]).abs() <= 0.041);
            }
        }
    }

    #[test]
    fn the_filter_keeps_bass_and_stops_treble() {
        let gain = |hz: f32| {
            let mut l = Low::new(150.0, 48000.0);
            (0..48000).map(|i| l.run((std::f32::consts::TAU * hz * i as f32 / 48000.0).sin())).skip(24000).fold(0f32, |a, v| a.max(v.abs()))
        };
        assert!(gain(50.0) > 0.95 && gain(2000.0) < 0.01);
    }
}
