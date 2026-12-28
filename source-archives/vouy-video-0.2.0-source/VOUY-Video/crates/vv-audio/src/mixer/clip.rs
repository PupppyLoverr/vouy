//! Plays one clip: reads its source at the right speed and runs its effects.

use super::nested::Nested;
use super::plan::{Motion, Moving, Origin, Plan};
use super::{Chain, Clock, Fader, Keys, STEP, Scene, active};
use crate::dsp::{reach, read_between};
use crate::effects::{self, Learned};
use crate::loudness;
use crate::stretch::{self, Material, Stretcher};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock};
use vv_core::{ChannelStrip, Clip, Id};

/// Sound from a file or from a nested sequence.
struct Feed {
    origin: Origin,
    nested: Option<Box<Nested>>,
}

impl Feed {
    fn new(scene: &Scene, origin: &Origin, back: bool) -> Self {
        let nested = match origin {
            Origin::Nested(id) => Some(Box::new(Nested::new(*id, scene.rate, back))),
            Origin::Media(_) => None,
        };
        Feed { origin: origin.clone(), nested }
    }

    fn read(&mut self, scene: &Scene, from: i64, out: &mut [f32]) {
        match (&self.origin, &mut self.nested) {
            (Origin::Media(m), _) => scene.source.read(m, from, scene.rate, out),
            (_, Some(n)) => n.read(scene, from, out),
            _ => out.fill(0.0),
        }
    }
}

/// Slower than the first or faster than the second pair of speeds there is nothing left to hear.
const SLOWEST: [f64; 2] = [0.02, 0.08];
const FASTEST: [f64; 2] = [12.0, 16.0];

pub struct ClipMix {
    clip: Arc<Clip>,
    ends: [f64; 2],
    pub plan: usize,
    pub gone: bool,
    chain: Chain,
    /// Delay of the effects before the first one with a tail.
    early: i64,
    feed: Feed,
    stretch: Option<Box<Stretcher>>,
    fader: Fader,
    fresh: bool,
    buf: Vec<f32>,
    work: Vec<f32>,
}

impl ClipMix {
    pub fn new(scene: &Scene, clock: Clock, index: usize, plan: &Plan) -> Self {
        let mut c = ClipMix {
            clip: plan.clip.clone(),
            ends: ends(clock, plan),
            plan: index,
            gone: false,
            chain: Chain::default(),
            early: 0,
            feed: Feed::new(scene, &plan.origin, backwards(plan)),
            stretch: None,
            fader: Fader::default(),
            fresh: true,
            buf: vec![0.0; STEP * 2],
            work: vec![],
        };
        c.equip(scene, clock, plan);
        c
    }

    pub fn id(&self) -> Id {
        self.clip.id
    }

    /// Builds the effects when they differ from the project.
    fn equip(&mut self, scene: &Scene, clock: Clock, plan: &Plan) -> bool {
        if !self.chain.sync(&plan.clip.audio, scene.rate) {
            return false;
        }
        teach_clip(scene, clock, plan, &plan.clip.audio, &mut self.chain);
        let first = self.chain.first_tail();
        self.early = self.chain.slots[..first].iter().map(|s| s.latency as i64).sum();
        true
    }

    /// Follows an edit of the clip. Says whether the sound must start afresh.
    pub fn follow(&mut self, scene: &Scene, clock: Clock, index: usize, plan: &Plan) -> bool {
        self.plan = index;
        let (old, new) = (&self.clip, &plan.clip);
        let ends = ends(clock, plan);
        // Trimming the end of a clip that plays forwards leaves what comes before it alone.
        let last = old.end() != new.end() && !new.speed.reverse;
        let moved = !self.feed.origin.same(&plan.origin)
            || old.start != new.start
            || old.speed != new.speed
            || self.ends[0] != ends[0]
            || self.ends[1] != ends[1] && !last;
        if Arc::ptr_eq(old, new) && !moved {
            return false;
        }
        self.ends = ends;
        self.clip = new.clone();
        if moved {
            self.feed = Feed::new(scene, &plan.origin, backwards(plan));
            self.stretch = None;
        }
        self.equip(scene, clock, plan) || moved
    }

    pub fn settle(&self) -> usize {
        self.chain.settle()
    }

    /// Adds one step of the clip, which leaves its effects at sample `at`.
    pub fn add(&mut self, scene: &Scene, clock: Clock, plan: &Plan, at: i64, out: &mut [f32], keys: &Keys) {
        let input = at + self.chain.latency() as i64;
        let end = at + STEP as i64;
        self.gone = end >= plan.to + self.chain.tail() as i64;
        if self.chain.slots.is_empty() && (end <= plan.from || at >= plan.to) {
            return;
        }
        if self.fresh {
            self.chain.seek(input);
            self.fresh = false;
        }
        let mut buf = std::mem::take(&mut self.buf);
        if input + STEP as i64 > plan.from - plan.warm as i64 && input < plan.to + self.early {
            self.fill(scene, plan, input, &mut buf);
        } else {
            buf.fill(0.0);
        }
        let fps = clock.rate.fps();
        let start = self.clip.start as f64;
        let frame = |s: i64| clock.frame(s) - start;
        let strip = &self.clip.audio;
        let first = self.chain.first_tail();
        let middle = self.chain.run(strip, 0..first, &mut buf, input, fps, frame, keys);
        plan.shape(middle, &mut buf);
        self.chain.run(strip, first..usize::MAX, &mut buf, middle, fps, frame, keys);
        self.fader.apply(&strip.params, &mut buf, fps, |s| frame(at + s as i64));
        for (o, x) in out.iter_mut().zip(&buf) {
            *o += x;
        }
        self.buf = buf;
    }

    /// Reads the source for the step at sample `at`.
    fn fill(&mut self, scene: &Scene, plan: &Plan, at: i64, out: &mut [f32]) {
        let m = match &plan.motion {
            Motion::Direct(offset) => return self.feed.read(scene, at + offset, out),
            Motion::Moving(m) => m,
        };
        let marks = [m.speed(at as f64), m.speed((at + STEP as i64) as f64)];
        let gain =
            |s: f64| (((s - SLOWEST[0]) / (SLOWEST[1] - SLOWEST[0])).clamp(0.0, 1.0) * ((FASTEST[1] - s) / (FASTEST[1] - FASTEST[0])).clamp(0.0, 1.0)) as f32;
        let gains = marks.map(gain);
        if gains == [0.0; 2] {
            return out.fill(0.0);
        }
        if m.stretch {
            self.stretched(scene, m, at, out);
        } else {
            self.varied(scene, m, at, out);
        }
        if gains != [1.0; 2] {
            for (i, f) in out.chunks_exact_mut(2).enumerate() {
                let g = gains[0] + (gains[1] - gains[0]) * i as f32 / STEP as f32;
                f[0] *= g;
                f[1] *= g;
            }
        }
    }

    /// Pitch follows speed, as on tape.
    fn varied(&mut self, scene: &Scene, m: &Moving, at: i64, out: &mut [f32]) {
        let ends = [m.at(at as f64), m.at((at + STEP as i64) as f64)];
        let fastest = if m.ramp { (0..=4).map(|i| m.speed((at + i * STEP as i64 / 4) as f64)).fold(0.0, f64::max) } else { m.speed(at as f64) };
        let pad = reach(fastest) + 1;
        let from = ends[0].min(ends[1]).floor() as i64 - pad;
        let to = ends[0].max(ends[1]).ceil() as i64 + pad;
        self.work.clear();
        self.work.resize((to - from) as usize * 2, 0.0);
        self.feed.read(scene, from, &mut self.work);
        for (i, f) in out.chunks_exact_mut(2).enumerate() {
            f.copy_from_slice(&read_between(&self.work, from, m.at((at + i as i64) as f64), fastest));
        }
    }

    fn stretched(&mut self, scene: &Scene, m: &Moving, at: i64, out: &mut [f32]) {
        let mut s = self.stretch.take().unwrap_or_else(|| {
            Box::new(match self.feed.origin {
                Origin::Media(_) => Stretcher::new(scene.rate),
                // Looking ahead for the kind of sound would break the flow of a nested mix.
                Origin::Nested(_) => Stretcher::of(scene.rate, Material::Music),
            })
        });
        let sign = if m.back { -1.0 } else { 1.0 };
        let map = |t: f64| m.at(t + m.origin as f64) * sign;
        let feed = &mut self.feed;
        s.render(at - m.origin, out, &map, &mut |from, buf| {
            if !m.back {
                return feed.read(scene, from, buf);
            }
            // The stretcher sees the source running backwards from sample zero.
            let n = buf.len() / 2;
            feed.read(scene, 1 - from - n as i64, buf);
            for i in 0..n / 2 {
                buf.swap(i * 2, (n - 1 - i) * 2);
                buf.swap(i * 2 + 1, (n - 1 - i) * 2 + 1);
            }
        });
        self.stretch = Some(s);
    }
}

fn ends(clock: Clock, plan: &Plan) -> [f64; 2] {
    plan.motion.ends(clock.sample(plan.clip.start), clock.sample(plan.clip.end()))
}

fn backwards(plan: &Plan) -> bool {
    matches!(&plan.motion, Motion::Moving(m) if m.back)
}

/// Measurements of sources, kept for the whole run since playback, scopes and export all ask for the same ones.
static KNOWN: LazyLock<Mutex<HashMap<u64, Arc<Learned>>>> = LazyLock::new(Default::default);

/// Lets effects that work better with a first listen have one.
fn teach_clip(scene: &Scene, clock: Clock, plan: &Plan, strip: &ChannelStrip, chain: &mut Chain) {
    let on: Vec<_> = active(strip).cloned().collect();
    for (i, slot) in chain.slots.iter_mut().enumerate() {
        if effects::learns(&slot.kind) {
            let before = ChannelStrip { effects: on[..i].to_vec(), ..Default::default() };
            slot.unit.learn(listen(scene, clock, plan, &before, slot.kind != "pitch"));
        }
    }
}

/// Measures the sound of a clip as it leaves the effects in `before`.
fn listen(scene: &Scene, clock: Clock, plan: &Plan, before: &ChannelStrip, all: bool) -> Arc<Learned> {
    let rate = scene.rate as f64;
    let length = scene.project.source_duration(&plan.clip.content).unwrap_or(0.0);
    let span = plan.clip.source_span(clock.rate).max(0.1);
    let offset = match &plan.motion {
        Motion::Direct(o) => (plan.from + o) as f64 / rate,
        Motion::Moving(_) => plan.clip.src_in,
    };
    let mut h = DefaultHasher::new();
    match &plan.origin {
        Origin::Media(m) => (&m.path, m.info.size_bytes, m.info.duration.to_bits()).hash(&mut h),
        Origin::Nested(id) => (id, scene.nested_epoch).hash(&mut h),
    }
    (scene.rate, all, (offset * 100.0) as i64, (span * 100.0) as i64, serde_json::to_string(&before.effects).unwrap_or_default()).hash(&mut h);
    let key = h.finish();
    if let Some(l) = KNOWN.lock().get(&key) {
        return l.clone();
    }
    let mut feed = Feed::new(scene, &plan.origin, false);
    let mut hear = |from: f64, seconds: f64| {
        let mut chain = Chain::default();
        chain.sync(before, scene.rate);
        teach_clip(scene, clock, plan, before, &mut chain);
        let skip = chain.settle() + chain.latency();
        let mut v = vec![0.0; ((seconds * rate) as usize + skip).next_multiple_of(STEP) * 2];
        let start = (from * rate) as i64 - skip as i64;
        feed.read(scene, start, &mut v);
        chain.seek(start);
        for (i, b) in v.chunks_mut(STEP * 2).enumerate() {
            chain.run(before, 0..usize::MAX, b, start + (i * STEP) as i64, clock.rate.fps(), |_| 0.0, &Keys(&[]));
        }
        v.drain(..skip * 2);
        v
    };
    // The noise of a recording shows best in its pauses, wherever they are. Loudness is about the part that is used.
    let whole = if length > span { (0.0, length) } else { (offset, span) };
    let noise: Vec<Vec<f32>> = if all { spread(whole, 1.5, 16).into_iter().map(|(a, n)| hear(a, n)).collect() } else { vec![] };
    let used: Vec<f32> = if all { spread((offset, span), 3.0, 20).into_iter().flat_map(|(a, n)| hear(a, n)).collect() } else { vec![] };
    let votes: Vec<bool> = spread((offset, span), 3.5, 3).into_iter().map(|(a, n)| stretch::is_polyphonic(&hear(a, n), scene.rate)).collect();
    let l = Arc::new(Learned {
        noise: if all { effects::learn_noise(&noise, scene.rate) } else { vec![] },
        loudness: all.then(|| loudness::measure(&used, scene.rate).integrated).filter(|l| *l > loudness::FLOOR + 1.0),
        polyphonic: votes.iter().filter(|v| **v).count() * 2 > votes.len(),
    });
    let mut known = KNOWN.lock();
    if known.len() > 1000 {
        known.clear();
    }
    known.insert(key, l.clone());
    l
}

/// Up to `most` windows of `each` seconds spread evenly over a span, or all of it when it is short.
fn spread((from, length): (f64, f64), each: f64, most: usize) -> Vec<(f64, f64)> {
    if length <= each * most as f64 {
        return vec![(from, length)];
    }
    let gap = (length - each) / (most - 1) as f64;
    (0..most).map(|i| (from + gap * i as f64, each)).collect()
}

/// Tells the effects of a track what kind of sound its clips hold. Loudness and noise are followed as they play.
pub fn teach_track(scene: &Scene, clock: Clock, plans: &[Plan], chain: &mut Chain) {
    let some = plans.iter().step_by((plans.len() / 3).max(1)).take(3);
    let votes: Vec<bool> = some.map(|p| listen(scene, clock, p, &ChannelStrip::default(), false).polyphonic).collect();
    let l = Arc::new(Learned { polyphonic: votes.iter().filter(|v| **v).count() * 2 > votes.len(), ..Default::default() });
    chain.slots.iter_mut().filter(|s| s.kind == "pitch").for_each(|s| s.unit.learn(l.clone()));
}
