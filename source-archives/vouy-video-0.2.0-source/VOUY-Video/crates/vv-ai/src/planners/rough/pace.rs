//! Where the parts of a film begin and where its cuts fall.

use super::super::kit::Rng;
use super::super::listen::{Grid, median};
use super::style::{Part, Style};
use vv_core::Rate;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Act {
    pub part: Part,
    /// Its place among the parts of the recipe.
    pub nth: usize,
    pub from: i64,
    pub to: i64,
    pub energy: f32,
}

/// Room for one shot.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Slot {
    pub from: i64,
    pub to: i64,
    pub part: Part,
    pub nth: usize,
    pub energy: f32,
    /// Speech bite whose speaker must be seen here.
    pub bite: Option<usize>,
}

impl Slot {
    pub fn frames(&self) -> i64 {
        self.to - self.from
    }
}

/// Most shots a film gets. Longer films get longer shots instead.
pub(crate) const MOST: usize = 3000;

/// Parts of the film, starting on bars of the music where there is one.
pub(crate) fn acts(style: &Style, total: i64, rate: Rate, grid: Option<&Grid>, titled: bool) -> Vec<Act> {
    let seconds = rate.seconds(total);
    let mut list: Vec<(Part, f64, f32, usize)> = style.acts.iter().enumerate().map(|(i, (p, share, e))| (*p, share * seconds, *e, i)).collect();
    // Long films do not need long openings, and a title needs time to read.
    let mut spare = 0.0;
    for (p, len, ..) in &mut list {
        let want = match p {
            Part::Open => len.min(24.0),
            Part::Title if !titled || seconds < 12.0 => 0.0,
            Part::Title => len.clamp(3.0, 7.0),
            Part::Close => len.min(26.0),
            _ => *len,
        };
        spare += *len - want;
        *len = want;
    }
    if seconds < 8.0 {
        // Too short for a story with five parts.
        list.retain(|a| matches!(a.0, Part::Build | Part::Close));
        let k = seconds / list.iter().map(|a| a.1).sum::<f64>().max(1e-6);
        list.iter_mut().for_each(|a| a.1 *= k);
    } else if let Some(b) = list.iter_mut().find(|a| a.0 == Part::Build) {
        b.1 += spare;
    }
    list.retain(|a| a.1 > 0.0);
    let least = (rate.fps() * 1.2).ceil() as i64;
    let mut out: Vec<Act> = vec![];
    let (mut at, mut from) = (0.0, 0i64);
    let n = list.len();
    for (i, (part, len, energy, nth)) in list.into_iter().enumerate() {
        at += len;
        let mut to = rate.frames(at);
        if i + 1 == n {
            to = total;
        } else if let Some(g) = grid.filter(|g| g.steady) {
            let near = |v: &[f64], reach: f64| v.iter().copied().filter(|b| (b - at).abs() <= reach && (part != Part::Title || b - rate.seconds(from) >= 2.8)).min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()));
            // The last chorus belongs to the climax even when it comes a little early or late.
            let reach = (len * 0.3).min(if i > 1 { 6.0 } else { 2.5 });
            if let Some(b) = near(&g.sections, reach).or_else(|| near(&g.downbeats, reach.min(2.2))) {
                to = rate.frames_floor(b);
            }
        }
        // A name needs time to be read, wherever the music puts the act before it.
        let to = if part == Part::Title { to.max(from + rate.frames(2.8)) } else { to }.min(total);
        if to - from < least && i + 1 < n {
            continue;
        }
        if to > from {
            out.push(Act { part, nth, from, to, energy });
            from = to;
        }
    }
    if let Some(l) = out.last_mut() {
        l.to = total;
    }
    out
}

pub(crate) struct Pace<'a> {
    pub style: &'a Style,
    pub rate: Rate,
    pub grid: Option<&'a Grid>,
    /// Frames of beats, with the first beat of each bar marked.
    beats: Vec<(i64, bool)>,
    period: i64,
    stretch: f64,
    rng: Rng,
    /// Shortest shot in frames.
    pub least: i64,
}

impl<'a> Pace<'a> {
    pub fn new(style: &'a Style, rate: Rate, grid: Option<&'a Grid>, total: i64, seed: u64) -> Self {
        let steady = grid.filter(|g| g.steady && g.beats.len() > 3);
        let beats = steady.map_or(vec![], |g| {
            let mut bars = g.downbeats.iter().peekable();
            g.beats
                .iter()
                .map(|b| {
                    while bars.next_if(|d| **d < *b - 0.06).is_some() {}
                    (rate.frames_floor(*b), bars.peek().is_some_and(|d| (**d - *b).abs() <= 0.06))
                })
                .collect()
        });
        let period = steady.map_or(0, |g| rate.frames(median(g.beats.windows(2).map(|w| w[1] - w[0]).collect())));
        let shots = rate.seconds(total) / ((style.slow + style.fast) / 2.0 * 0.8);
        let least = rate.frames((style.fast * 0.7).clamp(0.3, 1.2)).max(6);
        Pace { style, rate, grid, beats, period, stretch: (shots / MOST as f64).max(1.0), rng: Rng::new(seed ^ 0x7ace), least }
    }

    /// Frame of the beat nearest to a moment between two limits.
    fn beat(&self, want: i64, low: i64, high: i64, reach: i64) -> Option<i64> {
        let i = self.beats.partition_point(|b| b.0 < want);
        let wide = 12.min(self.beats.len());
        self.beats[i.saturating_sub(wide)..(i + wide).min(self.beats.len())]
            .iter()
            .filter(|b| b.0 >= low && b.0 <= high && (b.0 - want).abs() <= reach)
            .min_by_key(|b| (b.0 - want).abs() * 10 - if b.1 { self.period * 5 } else { 0 })
            .map(|b| b.0)
    }

    /// Fills a free stretch of one act with shots.
    pub fn fill(&mut self, act: &Act, from: i64, to: i64, out: &mut Vec<Slot>) {
        let mut at = from;
        while at < to {
            let sec = self.rate.seconds(at);
            let music = self.grid.map(|g| g.energy_at(sec));
            let e = music.map_or(act.energy, |m| act.energy * 0.65 + m * 0.35) as f64;
            // Busy parts speed up towards their end.
            let along = (at - act.from) as f64 / (act.to - act.from).max(1) as f64;
            let e = if act.part == Part::Climax { (e * (0.85 + 0.3 * along)).min(1.0) } else { e };
            let base = self.style.slow * (self.style.fast / self.style.slow).powf(e);
            let len = base * self.stretch * (0.8 + 0.45 * self.rng.next());
            let want = self.rate.frames(len).max(self.least);
            let left = to - at;
            let slot = |a: i64, b: i64| Slot { from: a, to: b, part: act.part, nth: act.nth, energy: e as f32, bite: None };
            if left < want + self.least.max(want / 2) {
                if left > want * 3 / 2 && left >= self.least * 2 {
                    let mid = at + left / 2;
                    let cut = self.beat(mid, at + self.least, to - self.least, self.period.max(left / 4)).unwrap_or(mid);
                    out.push(slot(at, cut));
                    at = cut;
                }
                out.push(slot(at, to));
                return;
            }
            let end = at + want;
            let cut = self.beat(end, at + self.least, to - self.least, self.period.max(want / 3)).unwrap_or(end);
            out.push(slot(at, cut));
            at = cut;
        }
    }
}
