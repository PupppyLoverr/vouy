//! Mixes a sequence. Sound is made in steps of [`STEP`] samples on a fixed grid, so the block size never matters. Effects
//! that need to look ahead get their input early, so that everything stays in time with the picture. The mix is not
//! limited: levels over 1 are kept and shown, and only [`crate::output`] rounds them off.

mod clip;
mod nested;
mod plan;

use crate::SoundSource;
use crate::dsp::{SmallIsZero, fader};
use crate::effects::{self, Processor};
use clip::ClipMix;
use plan::Plan;
use std::collections::HashMap;
use std::sync::Arc;
use vv_core::{ChannelStrip, Effect, Id, MediaItem, Multicam, Param, ParamMap, Project, Rate, Sequence, Track};

/// Meter values of one block, as linear peaks for left and right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Levels {
    pub master: [f32; 2],
    pub tracks: HashMap<Id, [f32; 2]>,
}

const STEP: usize = 512;
/// Moving volumes are worked out on this grid and drawn as straight lines in between.
const GRID: usize = 64;
const MARKS: usize = STEP / GRID;

/// Mixes blocks in order. Effects keep state between blocks, so call `seek` when jumping.
pub struct Mixer {
    source: Arc<dyn SoundSource>,
    open: Option<(Id, SequenceMix)>,
    /// The last step made and where it starts, when part of it is still to be played.
    step: Vec<f32>,
    held: Option<i64>,
    next: Option<i64>,
    seen: Seen,
}

/// The parts of the project outside the sequence being played, to notice changes.
#[derive(Default)]
struct Seen {
    media: Vec<Arc<MediaItem>>,
    multicams: Vec<Arc<Multicam>>,
    nested: Vec<Arc<Sequence>>,
    media_epoch: u64,
    nested_epoch: u64,
}

impl Seen {
    fn follow(&mut self, project: &Project, root: Id) {
        fn same<T>(a: &[Arc<T>], b: &[Arc<T>]) -> bool {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
        }
        if !same(&self.media, &project.media) || !same(&self.multicams, &project.multicams) {
            self.media.clone_from(&project.media);
            self.multicams.clone_from(&project.multicams);
            self.media_epoch += 1;
            self.nested_epoch += 1;
        }
        let others = || project.sequences.iter().filter(|s| s.id != root);
        if self.nested.len() != others().count() || !self.nested.iter().zip(others()).all(|(a, b)| Arc::ptr_eq(a, b)) {
            self.nested = others().cloned().collect();
            self.nested_epoch += 1;
        }
    }
}

impl Mixer {
    pub fn new(source: Arc<dyn SoundSource>) -> Self {
        Mixer { source, open: None, step: vec![0.0; STEP * 2], held: None, next: None, seen: Seen::default() }
    }

    /// Forgets effect tails and stretcher state.
    pub fn seek(&mut self) {
        self.held = None;
        self.next = None;
        if let Some((_, m)) = &mut self.open {
            m.next = None;
        }
    }

    /// Mixes stereo at the sequence's sample rate from sample `start`. `out` may have any length.
    /// Values may pass 1. Use [`crate::output`] when turning them into samples for a device or a file.
    pub fn render(&mut self, project: &Project, sequence: Id, start: i64, out: &mut [f32]) -> Levels {
        let _quick = SmallIsZero::new();
        let mut levels = Levels::default();
        out.fill(0.0);
        let Some(seq) = project.sequence(sequence) else { return levels };
        let rate = seq.settings.sample_rate.clamp(8000, 384_000);
        if self.open.as_ref().is_none_or(|(id, m)| *id != sequence || m.rate != rate) {
            self.open = Some((sequence, SequenceMix::new(rate)));
            self.held = None;
        }
        if self.next != Some(start) {
            self.held = None;
        }
        self.seen.follow(project, sequence);
        let scene = Scene { project, source: &*self.source, rate, depth: 0, media_epoch: self.seen.media_epoch, nested_epoch: self.seen.nested_epoch };
        let frames = out.len() / 2;
        let (_, mix) = self.open.as_mut().unwrap();
        let mut done = 0;
        while done < frames {
            let at = start + done as i64;
            let base = at.div_euclid(STEP as i64) * STEP as i64;
            if self.held != Some(base) {
                mix.step(&scene, seq, base, &mut self.step);
                self.held = Some(base);
            }
            let from = (at - base) as usize;
            let n = (STEP - from).min(frames - done);
            let part = &self.step[from * 2..(from + n) * 2];
            out[done * 2..(done + n) * 2].copy_from_slice(part);
            for f in part.chunks_exact(2) {
                levels.master = [levels.master[0].max(f[0].abs()), levels.master[1].max(f[1].abs())];
            }
            for t in mix.tracks.iter().filter(|t| t.audible) {
                let l = levels.tracks.entry(t.id).or_default();
                for p in &t.peaks[from / GRID..=(from + n - 1) / GRID] {
                    *l = [l[0].max(p[0]), l[1].max(p[1])];
                }
            }
            done += n;
        }
        self.next = Some(start + frames as i64);
        levels
    }
}

/// What stays the same while a step is made.
#[derive(Clone, Copy)]
struct Scene<'a> {
    project: &'a Project,
    source: &'a dyn SoundSource,
    rate: u32,
    depth: u32,
    /// Counts changes of files and multicams, and of any nested sequence.
    media_epoch: u64,
    nested_epoch: u64,
}

/// Turns samples into frames of a sequence.
#[derive(Clone, Copy, PartialEq)]
struct Clock {
    rate: Rate,
    samples: u32,
}

impl Clock {
    fn frame(&self, sample: i64) -> f64 {
        sample as f64 * self.rate.num as f64 / (self.rate.den.max(1) as f64 * self.samples as f64)
    }

    fn sample(&self, frame: i64) -> i64 {
        self.rate.sample(frame, self.samples)
    }

    /// Samples in one frame, which may be a fraction.
    fn width(&self) -> f64 {
        self.samples as f64 * self.rate.den as f64 / self.rate.num.max(1) as f64
    }
}

/// Volume and pan. Equal power, with no change in the middle.
fn gains(params: &ParamMap, frame: f64, fps: f64) -> [f32; 2] {
    let read = |key: &str| params.get(key).map_or(0.0, |p| if p.animated() { p.at(frame, fps).num() } else { p.value.num() });
    let volume = fader(read("volume").clamp(-96.0, 24.0));
    let pan = read("pan").clamp(-1.0, 1.0);
    if pan == 0.0 {
        return [volume; 2];
    }
    let a = (pan + 1.0) * std::f64::consts::FRAC_PI_4;
    let k = std::f64::consts::SQRT_2;
    [volume * (k * a.cos()) as f32, volume * (k * a.sin()) as f32]
}

/// Applies volume and pan without steps.
#[derive(Default)]
struct Fader {
    last: Option<[f32; 2]>,
}

impl Fader {
    /// `frame` gives the frame for a sample of the block.
    fn apply(&mut self, params: &ParamMap, block: &mut [f32], fps: f64, frame: impl Fn(usize) -> f64) {
        let moving = ["volume", "pan"].iter().any(|k| params.get(*k).is_some_and(Param::animated));
        let mut from = match self.last {
            Some(g) if !moving => g,
            _ => gains(params, frame(0), fps),
        };
        let size = if moving { GRID } else { block.len() / 2 };
        for (i, part) in block.chunks_mut(size * 2).enumerate() {
            let to = gains(params, frame((i + 1) * size), fps);
            if from == [1.0; 2] && to == [1.0; 2] {
                continue;
            }
            let k = 1.0 / size as f32;
            let step = [(to[0] - from[0]) * k, (to[1] - from[1]) * k];
            let mut g = from;
            for f in part.chunks_exact_mut(2) {
                f[0] *= g[0];
                f[1] *= g[1];
                g = [g[0] + step[0], g[1] + step[1]];
            }
            from = to;
        }
        self.last = Some(from);
    }
}

/// A running effect of a chain.
struct Slot {
    id: Id,
    kind: String,
    latency: usize,
    lead: usize,
    /// The track it listens to.
    key: Option<Id>,
    unit: Box<dyn Processor>,
}

/// Effects that are on and that exist.
fn active(strip: &ChannelStrip) -> impl Iterator<Item = &Effect> {
    strip.effects.iter().filter(|e| e.enabled && vv_core::registry::audio_effect(&e.kind).is_some())
}

fn key_of(e: &Effect) -> Option<Id> {
    let id = e.params.get("sidechain").map_or(0.0, |p| p.value.num());
    (e.kind == "ducking" && id > 0.0).then_some(id as Id)
}

fn delay_of(strip: &ChannelStrip, rate: u32) -> usize {
    active(strip).map(|e| effects::latency_of(e, rate)).sum()
}

#[derive(Default)]
struct Chain {
    slots: Vec<Slot>,
}

impl Chain {
    fn matches(&self, strip: &ChannelStrip, rate: u32) -> bool {
        let mut n = 0;
        for e in active(strip) {
            let same = self.slots.get(n).is_some_and(|s| {
                s.id == e.id && s.kind == e.kind && s.latency == effects::latency_of(e, rate) && s.key == key_of(e) && s.lead == effects::lead_of(e, rate)
            });
            if !same {
                return false;
            }
            n += 1;
        }
        n == self.slots.len()
    }

    /// Makes the running effects match the project. Says whether anything had to be built.
    fn sync(&mut self, strip: &ChannelStrip, rate: u32) -> bool {
        if self.matches(strip, rate) {
            return false;
        }
        self.slots = active(strip)
            .filter_map(|e| {
                let unit = effects::create(e, rate)?;
                debug_assert_eq!(unit.latency(), effects::latency_of(e, rate), "{}", e.kind);
                Some(Slot { id: e.id, kind: e.kind.clone(), latency: unit.latency(), lead: effects::lead_of(e, rate), key: key_of(e), unit })
            })
            .collect();
        true
    }

    fn latency(&self) -> usize {
        self.slots.iter().map(|s| s.latency).sum()
    }

    fn settle(&self) -> usize {
        self.latency() + self.slots.iter().map(|s| s.unit.settle()).max().unwrap_or(0)
    }

    fn tail(&self) -> usize {
        self.slots.iter().map(|s| s.unit.tail()).sum()
    }

    /// The effect from which echoes ring on, or the end of the chain.
    fn first_tail(&self) -> usize {
        self.slots.iter().position(|s| s.unit.tail() > 0).unwrap_or(self.slots.len())
    }

    /// Tells every effect that input continues at sample `at`.
    fn seek(&mut self, mut at: i64) {
        for s in &mut self.slots {
            s.unit.seek(at);
            at -= s.latency as i64;
        }
    }

    /// Runs the block, which starts at sample `at`, through some of the effects. Returns where the result starts.
    fn run(
        &mut self,
        strip: &ChannelStrip,
        range: std::ops::Range<usize>,
        block: &mut [f32],
        mut at: i64,
        fps: f64,
        frame: impl Fn(i64) -> f64,
        keys: &Keys,
    ) -> i64 {
        for (e, s) in active(strip).zip(&mut self.slots).skip(range.start).take(range.len()) {
            let side = s.key.and_then(|k| keys.read(k, at + s.lead as i64, block.len() / 2));
            s.unit.process(block, side, &e.params, frame(at), fps);
            at -= s.latency as i64;
        }
        at
    }
}

/// Frames on each side of a cut that show how much the sound moves by itself.
const LOOK: usize = 8;

/// Joins whole files side by side, which have nothing to cross over with. A break between them melts away. Loops and
/// recordings that go on in the next file stay as they are.
#[derive(Default)]
struct Seam {
    /// The last frames of the step before.
    past: [[f32; 2]; LOOK],
    gap: [f32; 2],
    /// Frames until the gap is gone.
    left: usize,
}

impl Seam {
    /// Frames a break takes to melt away.
    fn size(rate: u32) -> usize {
        rate as usize * 3 / 1000
    }

    /// `cuts` are the frames of the block where clips meet.
    fn mend(&mut self, cuts: impl Iterator<Item = usize>, block: &mut [f32], size: usize) {
        let frames = block.as_chunks_mut::<2>().0;
        let mut from = 0;
        for cut in cuts.map(Some).chain([None]) {
            let to = cut.unwrap_or(frames.len());
            for f in frames[from..to].iter_mut().take(self.left) {
                let t = self.left as f32 / size as f32;
                let w = t * t * (3.0 - 2.0 * t);
                *f = [f[0] + self.gap[0] * w, f[1] + self.gap[1] * w];
                self.left -= 1;
            }
            if cut.is_some() {
                let near: Vec<[f32; 2]> = self.past.iter().chain(frames.iter()).skip(to).take(LOOK * 2).copied().collect();
                let bends: Vec<f32> = near.windows(3).map(|w| (0..2).map(|ch| (w[0][ch] - 2.0 * w[1][ch] + w[2][ch]).abs()).fold(0.0, f32::max)).collect();
                // The two in the middle reach over the cut.
                let (over, own) =
                    bends.iter().enumerate().fold((0f32, 0f32), |(o, s), (i, b)| if i + 2 == LOOK || i + 1 == LOOK { (o.max(*b), s) } else { (o, s.max(*b)) });
                self.left = 0;
                if over > own * 2.0 + 1e-4 {
                    self.gap = [near[LOOK - 1][0] - near[LOOK][0], near[LOOK - 1][1] - near[LOOK][1]];
                    self.left = size;
                }
            }
            from = to;
        }
        self.past.copy_from_slice(&frames[frames.len() - LOOK..]);
    }
}

/// Finished sound of the other tracks, before their faders.
struct Keys<'a>(&'a [TrackMix]);

impl Keys<'_> {
    fn read(&self, track: Id, at: i64, frames: usize) -> Option<&[f32]> {
        let t = self.0.iter().find(|t| t.id == track && t.keyed)?;
        let i = usize::try_from(at - t.past_at).ok()? * 2;
        t.past.get(i..i + frames * 2)
    }
}

#[derive(Default)]
struct TrackMix {
    id: Id,
    /// The state the plan was made from.
    track: Option<Arc<Track>>,
    epoch: u64,
    audible: bool,
    /// Moves between 0 and 1 when the track is muted or heard again during playback.
    level: f32,
    /// Taken out of the mix, but still fading.
    leaving: bool,
    /// The clip under the playhead was changed or taken away.
    cut: bool,
    /// Another track listens to this one.
    keyed: bool,
    /// Tracks this one listens to, with the samples it needs to hear ahead of its own output.
    needs: Vec<(Id, usize)>,
    /// How far this track runs ahead of the mix, for its listeners.
    ahead: usize,
    chain: Chain,
    fader: Fader,
    plans: Vec<Plan>,
    /// Longest look-ahead and tail among the clips.
    reach: usize,
    live: Vec<ClipMix>,
    seam: Seam,
    block: Vec<f32>,
    /// Output kept for listeners and for the mix, when the track runs ahead.
    past: Vec<f32>,
    past_at: i64,
    peaks: [[f32; 2]; MARKS],
}

impl TrackMix {
    /// Follows changes of the track. Says whether delays or effects changed.
    fn sync(&mut self, scene: &Scene, clock: Clock, track: &Arc<Track>) -> bool {
        if self.epoch == scene.media_epoch && self.track.as_ref().is_some_and(|t| Arc::ptr_eq(t, track)) {
            return false;
        }
        let rate = scene.rate;
        let mut changed = self.chain.sync(&track.channel, rate);
        self.plans = plan::plans(scene, clock, track);
        if changed && self.chain.slots.iter().any(|s| s.kind == "pitch") {
            clip::teach_track(scene, clock, &self.plans, &mut self.chain);
        }
        self.reach = self.plans.iter().map(|p| p.lead + p.warm).max().unwrap_or(0);
        for c in &mut self.live {
            match self.plans.iter().position(|p| p.clip.id == c.id()) {
                Some(i) => changed |= c.follow(scene, clock, i, &self.plans[i]),
                None => c.gone = true,
            }
        }
        self.cut |= changed || self.live.iter().any(|c| c.gone);
        self.live.retain(|c| !c.gone);
        self.needs.clear();
        let own = self.chain.latency();
        let mut left = own;
        for s in &self.chain.slots {
            self.needs.extend(s.key.map(|k| (k, left + s.lead)));
            left -= s.latency;
        }
        for p in &self.plans {
            let mut left = own + p.lead;
            for e in active(&p.clip.audio) {
                self.needs.extend(key_of(e).map(|k| (k, left + effects::lead_of(e, rate))));
                left -= effects::latency_of(e, rate);
            }
        }
        self.needs.retain(|n| n.0 != track.id);
        self.needs.sort_unstable();
        self.needs.dedup();
        self.track = Some(track.clone());
        self.epoch = scene.media_epoch;
        changed
    }

    /// Whether a clip that is not being played yet should already be sounding.
    fn missed(&self, at: i64) -> bool {
        let input = at + self.chain.latency() as i64;
        self.plans.iter().any(|p| p.from < input && input < p.to && !self.live.iter().any(|c| c.id() == p.clip.id))
    }

    /// Clips that sound in the step at `at`, the output time of the clips.
    fn wake(&mut self, scene: &Scene, clock: Clock, at: i64) {
        let end = at + (STEP + self.reach) as i64;
        let first = self.plans.partition_point(|p| p.until <= at);
        for (i, p) in self.plans.iter().enumerate().skip(first) {
            if p.to <= at {
                continue;
            }
            if p.from - p.warm as i64 >= end {
                break;
            }
            let begins = p.from - (p.warm + p.lead) as i64;
            if begins < at + STEP as i64 && !self.live.iter().any(|c| c.id() == p.clip.id) {
                self.live.push(ClipMix::new(scene, clock, i, p));
            }
        }
    }

    /// Makes one step of the track that comes out of its effects at sample `at`.
    fn make(&mut self, scene: &Scene, clock: Clock, at: i64, keys: &Keys) {
        let track = self.track.clone().unwrap();
        let input = at + self.chain.latency() as i64;
        self.wake(scene, clock, input);
        self.block.clear();
        self.block.resize(STEP * 2, 0.0);
        for c in &mut self.live {
            c.add(scene, clock, &self.plans[c.plan], input, &mut self.block, keys);
        }
        self.live.retain(|c| !c.gone);
        let first = self.plans.partition_point(|p| p.from < input);
        let cuts = self.plans[first..].iter().take_while(|p| p.from < input + STEP as i64).filter(|p| p.seam).map(|p| (p.from - input) as usize);
        self.seam.mend(cuts, &mut self.block, Seam::size(scene.rate));
        let fps = clock.rate.fps();
        self.chain.run(&track.channel, 0..usize::MAX, &mut self.block, input, fps, |s| clock.frame(s), keys);
    }

    /// Samples needed before the sound at `at` is right after a jump.
    fn settle(&mut self, scene: &Scene, clock: Clock, at: i64) -> usize {
        let input = at + self.chain.latency() as i64;
        self.wake(scene, clock, input);
        let size = Seam::size(scene.rate);
        let mending = self.plans.iter().any(|p| p.seam && p.from > input - size as i64 && p.from < input + LOOK as i64);
        let live = self.live.iter().map(|c| c.settle()).max().unwrap_or(0).max(if mending { size + LOOK } else { 0 });
        self.chain.settle() + live + self.ahead
    }
}

/// The mix of one sequence. Nested sequences have their own.
struct SequenceMix {
    rate: u32,
    /// Let echoes build up before a new start too. Slow, for reading backwards.
    patient: bool,
    epoch: u64,
    seen: Option<Arc<Sequence>>,
    tracks: Vec<TrackMix>,
    /// Tracks in the order they must be made, so that sidechains are ready in time.
    order: Vec<usize>,
    master: Chain,
    fader: Fader,
    /// Where the next step should start for sound to go on without a break.
    next: Option<i64>,
    /// The last frame made.
    last: [f32; 2],
}

impl SequenceMix {
    fn new(rate: u32) -> Self {
        SequenceMix {
            rate,
            patient: false,
            epoch: 0,
            seen: None,
            tracks: vec![],
            order: vec![],
            master: Chain::default(),
            fader: Fader::default(),
            next: None,
            last: [0.0; 2],
        }
    }

    /// Follows changes of the sequence. Says whether sound was cut off or put in at the playhead, which would click.
    fn sync(&mut self, scene: &Scene, clock: Clock, seq: &Arc<Sequence>, at: i64) -> bool {
        if self.epoch == scene.media_epoch && self.seen.as_ref().is_some_and(|s| Arc::ptr_eq(s, seq)) {
            return false;
        }
        let going = self.next == Some(at);
        let mut changed = self.master.sync(&seq.master, self.rate);
        if changed {
            let music = Arc::new(effects::Learned { polyphonic: true, ..Default::default() });
            self.master.slots.iter_mut().filter(|s| s.kind == "pitch").for_each(|s| s.unit.learn(music.clone()));
        }
        if self.seen.as_ref().is_some_and(|s| s.settings.rate != seq.settings.rate) {
            self.tracks.clear();
        }
        let heard: Vec<&Arc<Track>> = seq.audible_tracks().collect();
        // A track that was set aside by solo still ducks the others. A muted one does not.
        let mut wanted = heard.clone();
        let mut i = 0;
        let mut keys: Vec<Id> = active(&seq.master).filter_map(key_of).collect();
        loop {
            while let Some(t) = wanted.get(i) {
                keys.extend(active(&t.channel).chain(t.clips.iter().flat_map(|c| active(&c.audio))).filter_map(key_of));
                i += 1;
            }
            let more: Vec<_> = seq
                .tracks
                .iter()
                .filter(|t| t.kind == vv_core::TrackKind::Audio && !t.muted && keys.contains(&t.id) && !wanted.iter().any(|w| w.id == t.id))
                .collect();
            if more.is_empty() {
                break;
            }
            wanted.extend(more);
        }
        let mut old = std::mem::take(&mut self.tracks);
        for t in wanted {
            let mut m = match old.iter().position(|o| o.id == t.id) {
                Some(i) => old.swap_remove(i),
                None => {
                    changed |= active(&t.channel).next().is_some() || keys.contains(&t.id);
                    TrackMix { id: t.id, ..Default::default() }
                }
            };
            changed |= m.sync(scene, clock, t);
            m.leaving = false;
            m.audible = heard.iter().any(|h| h.id == t.id);
            changed |= m.keyed != keys.contains(&t.id);
            m.keyed = keys.contains(&t.id);
            self.tracks.push(m);
        }
        for mut o in old.into_iter().filter(|o| going && o.level > 0.0) {
            (o.audible, o.leaving) = (false, true);
            self.tracks.push(o);
        }
        changed |= self.arrange();
        self.seen = Some(seq.clone());
        self.epoch = scene.media_epoch;
        if changed {
            self.next = None;
        }
        let lead = self.master.latency() as i64;
        let cut = self.tracks.iter_mut().fold(changed, |c, t| c | std::mem::take(&mut t.cut) | (t.level > 0.0 && t.missed(at + lead + t.ahead as i64)));
        going && cut
    }

    /// Works out the order of tracks and how far each must run ahead. Says whether that distance changed for any.
    fn arrange(&mut self) -> bool {
        fn visit(tracks: &[TrackMix], i: usize, state: &mut [u8], order: &mut Vec<usize>) {
            state[i] = 1;
            for (key, _) in &tracks[i].needs {
                if let Some(j) = tracks.iter().position(|t| t.id == *key)
                    && state[j] == 0
                {
                    visit(tracks, j, state, order);
                }
            }
            state[i] = 2;
            order.push(i);
        }
        let mut order = vec![];
        let mut state = vec![0; self.tracks.len()];
        for i in 0..self.tracks.len() {
            if state[i] == 0 {
                visit(&self.tracks, i, &mut state, &mut order);
            }
        }
        let mut ahead = vec![0usize; self.tracks.len()];
        for s in &self.master.slots {
            if let Some(j) = s.key.and_then(|k| self.tracks.iter().position(|t| t.id == k)) {
                ahead[j] = ahead[j].max(s.lead);
            }
        }
        // Listeners come last in the order, so this meets each of them before the tracks they hear.
        for (n, i) in order.iter().enumerate().rev() {
            for (key, need) in &self.tracks[*i].needs {
                if let Some(j) = self.tracks.iter().position(|t| t.id == *key)
                    && order[..n].contains(&j)
                {
                    ahead[j] = ahead[j].max(ahead[*i] + need);
                }
            }
        }
        let mut changed = false;
        for (t, a) in self.tracks.iter_mut().zip(ahead) {
            changed |= t.ahead != a;
            t.ahead = a;
        }
        self.order = order;
        changed
    }

    fn step(&mut self, scene: &Scene, seq: &Arc<Sequence>, at: i64, out: &mut [f32]) {
        let clock = Clock { rate: seq.settings.rate, samples: self.rate };
        let going = self.next == Some(at);
        if self.tracks.iter().any(|t| t.leaving && t.level == 0.0) {
            self.tracks.retain(|t| !t.leaving || t.level > 0.0);
            if self.arrange() {
                self.next = None;
            }
        }
        let cut = self.sync(scene, clock, seq, at) || going && self.next != Some(at);
        if self.next != Some(at) {
            self.restart(scene, clock, seq, at, out, going);
        }
        self.make(scene, clock, seq, at, out);
        if cut {
            // The jump at the edit melts away within a few milliseconds.
            let jump = [self.last[0] - out[0], self.last[1] - out[1]];
            let n = STEP / 2;
            for (i, f) in out.chunks_exact_mut(2).take(n).enumerate() {
                let t = i as f32 / n as f32;
                let w = (1.0 - t) * (1.0 - t) * (1.0 + 2.0 * t);
                f[0] += jump[0] * w;
                f[1] += jump[1] * w;
            }
        }
        self.last = [out[STEP * 2 - 2], out[STEP * 2 - 1]];
        self.next = Some(at + STEP as i64);
    }

    /// Starts afresh at a sample. Effects hear a little of what came before, so that they sound as if they had never stopped.
    fn restart(&mut self, scene: &Scene, clock: Clock, seq: &Arc<Sequence>, at: i64, out: &mut [f32], going: bool) {
        let lead = self.master.latency() as i64;
        let mut settle = 0;
        let levels: Vec<f32> = self.tracks.iter().map(|t| if going { t.level } else { t.audible as u8 as f32 }).collect();
        for t in &mut self.tracks {
            t.live.clear();
            settle = settle.max(t.settle(scene, clock, at + lead + t.ahead as i64));
            t.live.clear();
        }
        settle += self.master.settle();
        if self.patient {
            settle = settle.max(self.rate as usize * 3);
        }
        let steps = settle.min(self.rate as usize * 8).div_ceil(STEP) as i64;
        let start = at - steps * STEP as i64;
        self.master.seek(start + lead);
        self.fader.last = None;
        for t in &mut self.tracks {
            let input = start + lead + t.ahead as i64;
            t.chain.seek(input + t.chain.latency() as i64);
            t.seam = Seam::default();
            t.fader.last = None;
            t.past.clear();
            t.past_at = start;
            if t.keyed {
                // Silence up to the first step it makes.
                t.past.resize((lead as usize + t.ahead) * 2, 0.0);
            }
        }
        for k in 0..steps {
            self.make(scene, clock, seq, start + k * STEP as i64, out);
        }
        self.tracks.iter_mut().zip(levels).for_each(|(t, l)| t.level = l);
    }

    fn make(&mut self, scene: &Scene, clock: Clock, seq: &Arc<Sequence>, at: i64, out: &mut [f32]) {
        out.fill(0.0);
        let fps = clock.rate.fps();
        let lead = self.master.latency() as i64;
        let mix = at + lead;
        for n in 0..self.order.len() {
            let i = self.order[n];
            let mut t = std::mem::take(&mut self.tracks[i]);
            t.make(scene, clock, mix + t.ahead as i64, &Keys(&self.tracks));
            if t.keyed {
                t.past.extend_from_slice(&t.block);
                let from = (mix - t.past_at) as usize * 2;
                t.block.copy_from_slice(&t.past[from..from + STEP * 2]);
            }
            if t.audible || t.level > 0.0 {
                let track = t.track.clone().unwrap();
                t.fader.apply(&track.channel.params, &mut t.block, fps, |s| clock.frame(mix + s as i64));
                let level = t.audible as u8 as f32;
                if t.level != level {
                    let k = 1.0 / STEP as f32;
                    for (i, f) in t.block.chunks_exact_mut(2).enumerate() {
                        let x = i as f32 * k;
                        let g = t.level + (level - t.level) * x * x * (3.0 - 2.0 * x);
                        f[0] *= g;
                        f[1] *= g;
                    }
                    t.level = level;
                }
                for (p, part) in t.peaks.iter_mut().zip(t.block.chunks_exact(GRID * 2)) {
                    *p = part.chunks_exact(2).fold([0.0; 2], |m, f| [f32::max(m[0], f[0].abs()), f32::max(m[1], f[1].abs())]);
                }
                for (o, x) in out.iter_mut().zip(&t.block) {
                    *o += x;
                }
            }
            self.tracks[i] = t;
        }
        self.master.run(&seq.master, 0..usize::MAX, out, mix, fps, |s| clock.frame(s), &Keys(&self.tracks));
        self.fader.apply(&seq.master.params, out, fps, |s| clock.frame(at + s as i64));
        for t in self.tracks.iter_mut().filter(|t| t.keyed) {
            // The next step starts here and master effects look back by at most their own delay.
            let drop = at + STEP as i64 - t.past_at;
            t.past.drain(..drop as usize * 2);
            t.past_at += drop;
        }
    }
}

#[cfg(test)]
mod tests;
