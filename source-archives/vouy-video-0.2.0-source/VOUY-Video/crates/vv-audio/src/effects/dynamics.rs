use super::{Dsp, Learned};
use crate::dsp::*;
use crate::loudness::Weighting;
use std::sync::Arc;

/// The louder side of each frame in dB. Whole pieces at once run several times faster.
#[inline]
fn levels(part: &[f32], out: &mut [f32]) {
    for (o, f) in out.iter_mut().zip(part.chunks_exact(2)) {
        let (a, b) = (f[0].abs(), f[1].abs());
        *o = if a > b { a } else { b };
    }
    out.iter_mut().for_each(|o| *o = to_db(*o));
}

/// Applies gains in dB.
#[inline]
fn scale(part: &mut [f32], gains: &mut [f32]) {
    gains.iter_mut().for_each(|g| *g = from_db(*g));
    for (f, g) in part.chunks_exact_mut(2).zip(gains) {
        f[0] *= *g;
        f[1] *= *g;
    }
}

/// Gain computer with a soft knee and a smooth two-stage detector, all in dB
/// (Giannoulis, Massberg and Reiss, "Digital dynamic range compressor design").
#[derive(Clone, Copy, Debug, Default)]
pub struct Squash {
    pub threshold: f32,
    /// How much of each dB over the threshold is removed, 0 to 1.
    pub slope: f32,
    pub knee: f32,
    pub attack: f32,
    pub release: f32,
    held: f32,
    cut: f32,
}

impl Squash {
    pub fn set(&mut self, threshold: f64, ratio: f64, knee: f64, attack: f64, release: f64, rate: f64) {
        self.threshold = threshold as f32;
        self.slope = (1.0 - 1.0 / ratio.max(1.0)) as f32;
        self.knee = knee.max(0.01) as f32;
        self.attack = pole(attack, rate);
        self.release = pole(release, rate);
    }

    /// The reduction for a steady level, in dB as a positive number.
    #[inline(always)]
    fn curve(&self, level: f32) -> f32 {
        let over = level - self.threshold;
        let half = self.knee * 0.5;
        if over <= -half {
            0.0
        } else if over < half {
            self.slope * (over + half) * (over + half) / (2.0 * self.knee)
        } else {
            self.slope * over
        }
    }

    /// Takes a level in dB and returns the reduction in dB.
    #[inline(always)]
    pub fn tick(&mut self, level: f32) -> f32 {
        let want = self.curve(level);
        self.held = want.max(want + (self.held - want) * self.release);
        self.cut = self.held + (self.cut - self.held) * self.attack;
        self.cut
    }

    pub fn reset(&mut self) {
        self.held = 0.0;
        self.cut = 0.0;
    }

    /// Compresses a stereo block with both sides moving together. `gain` is make-up in dB.
    pub fn run(&mut self, block: &mut [f32], gain: &mut Glide) {
        let (mut g, d) = gain.ramp(block.len() / 2);
        let mut level = [0f32; 64];
        for part in block.chunks_mut(128) {
            let level = &mut level[..part.len() / 2];
            levels(part, level);
            for l in level.iter_mut() {
                g += d;
                *l = g - self.tick(*l);
            }
            scale(part, level);
        }
        if self.held < 1e-6 {
            self.held = 0.0;
        }
        if self.cut < 1e-6 {
            self.cut = 0.0;
        }
    }
}

pub struct Compressor {
    rate: f64,
    squash: Squash,
    makeup: Glide,
    mix: Glide,
}

impl Compressor {
    pub fn new(rate: u32) -> Self {
        Compressor { rate: rate as f64, squash: Squash::default(), makeup: Glide::new(0.0), mix: Glide::new(1.0) }
    }
}

impl Dsp for Compressor {
    fn set(&mut self, v: &[f64]) {
        self.squash.set(v[0], v[1], v[4], v[2], v[3], self.rate);
        self.makeup.target = v[5] as f32;
        self.mix.target = (v[6] / 100.0) as f32;
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        let (mut m, ms) = self.mix.ramp(block.len() / 2);
        if m == 1.0 && ms == 0.0 {
            self.squash.run(block, &mut self.makeup);
            return;
        }
        let (mut g, d) = self.makeup.ramp(block.len() / 2);
        for f in block.chunks_exact_mut(2) {
            g += d;
            m += ms;
            let cut = self.squash.tick(to_db(f[0].abs().max(f[1].abs())));
            let k = 1.0 + (from_db(g - cut) - 1.0) * m;
            f[0] *= k;
            f[1] *= k;
        }
    }

    fn reset(&mut self, _: i64) {
        self.squash.reset();
        self.makeup.reset();
        self.mix.reset();
    }

    fn settle(&self) -> usize {
        (self.rate * 0.4) as usize
    }
}

pub struct Multiband {
    rate: f64,
    /// Low and high halves of the lower split, the higher split, and the filter that keeps the low band in phase.
    low: [Biquad; 2],
    rest: [Biquad; 2],
    mid: [Biquad; 2],
    high: [Biquad; 2],
    align: Biquad,
    squash: [Squash; 3],
    makeup: [Glide; 3],
    a: Vec<f32>,
    b: Vec<f32>,
}

impl Multiband {
    pub fn new(rate: u32) -> Self {
        Multiband {
            rate: rate as f64,
            low: Default::default(),
            rest: Default::default(),
            mid: Default::default(),
            high: Default::default(),
            align: Default::default(),
            squash: Default::default(),
            makeup: [Glide::new(0.0); 3],
            a: vec![],
            b: vec![],
        }
    }
}

impl Dsp for Multiband {
    fn set(&mut self, v: &[f64]) {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let r = self.rate;
        let f1 = v[0].min(r * 0.2);
        let f2 = v[1].max(f1 * 1.5).min(r * 0.45);
        self.low.iter_mut().for_each(|b| b.set(Coefs::lowpass(f1, q, r)));
        self.rest.iter_mut().for_each(|b| b.set(Coefs::highpass(f1, q, r)));
        self.mid.iter_mut().for_each(|b| b.set(Coefs::lowpass(f2, q, r)));
        self.high.iter_mut().for_each(|b| b.set(Coefs::highpass(f2, q, r)));
        self.align.set(Coefs::allpass(f2, q, r));
        // Low sounds need slower times to stay clean.
        for (i, (attack, release)) in [(30.0, 220.0), (12.0, 140.0), (4.0, 90.0)].into_iter().enumerate() {
            self.squash[i].set(v[2 + i], v[5], 6.0, attack, release, r);
            self.makeup[i].target = v[6] as f32;
        }
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        self.a.clear();
        self.a.extend_from_slice(block);
        self.rest.iter_mut().for_each(|b| b.run(&mut self.a));
        self.b.clear();
        self.b.extend_from_slice(&self.a);
        self.low.iter_mut().for_each(|b| b.run(block));
        self.align.run(block);
        self.mid.iter_mut().for_each(|b| b.run(&mut self.a));
        self.high.iter_mut().for_each(|b| b.run(&mut self.b));
        self.squash[0].run(block, &mut self.makeup[0]);
        self.squash[1].run(&mut self.a, &mut self.makeup[1]);
        self.squash[2].run(&mut self.b, &mut self.makeup[2]);
        for ((x, a), b) in block.iter_mut().zip(&self.a).zip(&self.b) {
            *x += a + b;
        }
    }

    fn reset(&mut self, _: i64) {
        for b in self.low.iter_mut().chain(&mut self.rest).chain(&mut self.mid).chain(&mut self.high).chain([&mut self.align]) {
            b.reset();
        }
        self.squash.iter_mut().for_each(Squash::reset);
        self.makeup.iter_mut().for_each(Glide::reset);
    }

    fn settle(&self) -> usize {
        (self.rate * 0.5) as usize
    }
}

/// Smallest value of the last `size` ones.
struct SlidingMin {
    items: Vec<(f32, u64)>,
    head: usize,
    len: usize,
    size: u64,
    now: u64,
}

impl SlidingMin {
    fn new(size: usize) -> Self {
        SlidingMin { items: vec![(0.0, 0); size + 1], head: 0, len: 0, size: size as u64, now: 0 }
    }

    #[inline(always)]
    fn tick(&mut self, x: f32) -> f32 {
        let cap = self.items.len();
        self.now += 1;
        while self.len > 0 {
            let i = (self.head + self.len - 1) % cap;
            if self.items[i].0 < x {
                break;
            }
            self.len -= 1;
        }
        let i = self.head + self.len;
        self.items[if i >= cap { i - cap } else { i }] = (x, self.now);
        self.len += 1;
        if self.items[self.head].1 + self.size <= self.now {
            self.head = if self.head + 1 == cap { 0 } else { self.head + 1 };
            self.len -= 1;
        }
        self.items[self.head].0
    }

    fn reset(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

/// Mean of the last values.
struct Box1 {
    buf: Vec<f32>,
    at: usize,
    sum: f64,
}

impl Box1 {
    fn new(n: usize) -> Self {
        Box1 { buf: vec![1.0; n], at: 0, sum: n as f64 }
    }

    #[inline(always)]
    fn tick(&mut self, x: f32) -> f32 {
        self.sum += x as f64 - self.buf[self.at] as f64;
        self.buf[self.at] = x;
        self.at += 1;
        if self.at == self.buf.len() {
            self.at = 0;
        }
        (self.sum / self.buf.len() as f64) as f32
    }

    fn reset(&mut self) {
        self.sum = self.buf.len() as f64;
        self.buf.fill(1.0);
    }
}

/// Holds the true peak under a ceiling. The gain always reaches its value before the peak arrives.
pub struct Limiter {
    rate: f64,
    ceiling: f32,
    gain: Glide,
    release: f32,
    finder: PeakFinder,
    loud: u32,
    min: SlidingMin,
    env: f32,
    slow: f32,
    first: Box1,
    second: Box1,
    delay: Delay,
}

impl Limiter {
    /// Frames of look-ahead.
    fn look(rate: u32) -> usize {
        (rate as usize / 250).max(16)
    }

    pub fn delay(rate: u32) -> usize {
        Self::look(rate) + PeakFinder::LATENCY
    }

    pub fn new(rate: u32) -> Self {
        let look = Self::look(rate);
        let half = look.div_ceil(2);
        Limiter {
            rate: rate as f64,
            ceiling: 1.0,
            gain: Glide::new(1.0),
            release: 0.0,
            finder: PeakFinder::new(),
            loud: 0,
            min: SlidingMin::new(look + 2),
            env: 1.0,
            slow: 1.0,
            first: Box1::new(half),
            second: Box1::new(look + 1 - half),
            delay: Delay::new(Self::delay(rate)),
        }
    }

    pub fn set_values(&mut self, ceiling: f64, gain: f64, release: f64) {
        // The margin covers what four times oversampling cannot see.
        self.ceiling = db(ceiling - 0.05) as f32;
        self.gain.target = db(gain) as f32;
        self.release = pole(release, self.rate);
    }
}

impl Limiter {
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn run_wide(&mut self, block: &mut [f32]) {
        self.run_plain(block);
    }

    #[inline(always)]
    fn run_plain(&mut self, block: &mut [f32]) {
        let (mut g, d) = self.gain.ramp(block.len() / 2);
        let rel = self.release;
        // A slower second stage takes over when limiting goes on for long, which avoids pumping.
        let long = rel + (1.0 - rel) * 0.8;
        // Between samples a wave can rise to this much over them at most, so quiet parts need no closer look.
        let quiet = self.ceiling / PEAK_REACH;
        for f in block.chunks_exact_mut(2) {
            g += d;
            let x = [f[0] * g, f[1] * g];
            self.loud = if x[0].abs() > quiet || x[1].abs() > quiet { PEAK_TAPS as u32 } else { self.loud.saturating_sub(1) };
            let p = if self.loud > 0 { self.finder.tick(x) } else { self.finder.skip(x) };
            let p = p[0].max(p[1]);
            let need = if p > self.ceiling { self.ceiling / p } else { 1.0 };
            let m = self.min.tick(need);
            self.slow += (m - self.slow) * (1.0 - long);
            let goal = m.min(self.slow);
            self.env = if goal < self.env { goal } else { goal + (self.env - goal) * rel };
            let k = self.second.tick(self.first.tick(self.env));
            let y = self.delay.tick(x);
            f[0] = y[0] * k;
            f[1] = y[1] * k;
        }
    }
}

impl Dsp for Limiter {
    fn set(&mut self, v: &[f64]) {
        self.set_values(v[0], v[1], v[2]);
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        #[cfg(target_arch = "x86_64")]
        if crate::dsp::wide() {
            // SAFETY: the processor has these features.
            unsafe { self.run_wide(block) };
            return;
        }
        self.run_plain(block);
    }

    fn reset(&mut self, _: i64) {
        self.finder = PeakFinder::new();
        self.min.reset();
        self.first.reset();
        self.second.reset();
        self.delay.reset();
        self.gain.reset();
        self.env = 1.0;
        self.slow = 1.0;
    }

    fn latency(&self) -> usize {
        self.delay.len()
    }

    fn settle(&self) -> usize {
        (self.rate * 0.3) as usize
    }
}

/// Brings a sound to a loudness. The mastering tool sets the gain. With no gain set it measures and follows slowly.
pub struct Match {
    rate: f64,
    target: f64,
    gain: Glide,
    weight: Weighting,
    sum: f64,
    count: usize,
    steps: [f64; 4],
    seen: usize,
    blocks: Vec<f32>,
    next: usize,
    auto: f64,
    fixed: bool,
    known: Option<f64>,
}

/// Five minutes of blocks.
const MATCH_BLOCKS: usize = 3000;

impl Match {
    pub fn new(rate: u32) -> Self {
        Match {
            rate: rate as f64,
            target: -14.0,
            gain: Glide::new(1.0),
            weight: Weighting::new(rate),
            sum: 0.0,
            count: 0,
            steps: [0.0; 4],
            seen: 0,
            blocks: Vec::with_capacity(MATCH_BLOCKS),
            next: 0,
            auto: 0.0,
            fixed: false,
            known: None,
        }
    }

    fn follow(&mut self) {
        self.steps[self.seen % 4] = self.sum / self.count.max(1) as f64;
        self.seen += 1;
        self.sum = 0.0;
        self.count = 0;
        if self.seen < 4 {
            return;
        }
        let e = self.steps.iter().sum::<f64>() / 4.0;
        if e < 1e-7 {
            return;
        }
        if self.blocks.len() < MATCH_BLOCKS {
            self.blocks.push(e as f32);
        } else {
            self.blocks[self.next % MATCH_BLOCKS] = e as f32;
            self.next += 1;
        }
        let mean = self.blocks.iter().map(|e| *e as f64).sum::<f64>() / self.blocks.len() as f64;
        let (s, n) = self.blocks.iter().map(|e| *e as f64).filter(|e| *e > mean * 0.1).fold((0.0, 0), |(s, n), e| (s + e, n + 1));
        let now = -0.691 + 10.0 * (s / n.max(1) as f64).max(1e-12).log10();
        let want = (self.target - now).clamp(-24.0, 24.0);
        // Quick at the start, then too slow to hear.
        let step = if self.blocks.len() < 20 { 2.0 } else { 0.1 };
        self.auto += (want - self.auto).clamp(-step, step);
    }
}

impl Dsp for Match {
    fn set(&mut self, v: &[f64]) {
        self.target = v[0];
        self.fixed = v[1] != 0.0;
        if self.fixed {
            self.gain.target = db(v[1]) as f32;
        } else if let Some(l) = self.known {
            self.gain.target = db((self.target - l).clamp(-40.0, 40.0)) as f32;
        }
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        if self.fixed || self.known.is_some() {
            self.gain.apply(block);
            return;
        }
        let step = (self.rate / 10.0) as usize;
        for part in block.chunks_mut(256) {
            for f in part.chunks_exact(2) {
                let y = self.weight.tick([f[0] as f64, f[1] as f64]);
                self.sum += y[0] * y[0] + y[1] * y[1];
                self.count += 1;
                if self.count >= step {
                    self.follow();
                }
            }
            let goal = db(self.auto) as f32;
            self.gain.target += (goal - self.gain.target) * 0.03;
            self.gain.apply(part);
        }
    }

    fn reset(&mut self, _: i64) {
        self.weight.reset();
        self.sum = 0.0;
        self.count = 0;
        self.seen = 0;
        self.gain.reset();
    }

    fn settle(&self) -> usize {
        0
    }

    fn learn(&mut self, learned: Arc<Learned>) {
        self.known = learned.loudness;
        if let Some(l) = self.known.filter(|_| !self.fixed) {
            self.gain.target = db((self.target - l).clamp(-40.0, 40.0)) as f32;
        }
    }
}

pub struct Gate {
    rate: f64,
    threshold: f32,
    range: f32,
    attack: f32,
    fall: f32,
    hold: usize,
    level: f32,
    level_fall: f32,
    open: usize,
    gain: f32,
    delay: Delay,
}

impl Gate {
    /// Opens a little early so that the first consonant is whole.
    pub fn delay(rate: u32) -> usize {
        (rate as usize / 400).max(8)
    }

    pub fn new(rate: u32) -> Self {
        let r = rate as f64;
        Gate {
            rate: r,
            threshold: -45.0,
            range: -40.0,
            attack: 0.0,
            fall: 0.0,
            hold: 0,
            level: 0.0,
            level_fall: pole(12.0, r),
            open: 0,
            gain: -40.0,
            delay: Delay::new(Self::delay(rate)),
        }
    }
}

impl Dsp for Gate {
    fn set(&mut self, v: &[f64]) {
        self.threshold = v[0] as f32;
        self.range = v[1] as f32;
        // The attack time covers 95% of the way.
        self.attack = pole(v[2] / 3.0, self.rate);
        self.hold = (v[3] * self.rate / 1000.0) as usize;
        self.fall = (-v[1] / (v[4] * self.rate / 1000.0)).max(1e-6) as f32;
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        let (up, down) = (from_db(self.threshold), from_db(self.threshold - 4.0));
        for f in block.chunks_exact_mut(2) {
            let a = f[0].abs().max(f[1].abs());
            self.level = a.max(self.level * self.level_fall);
            if self.level >= up || self.open > 0 && self.level >= down {
                self.open = self.hold + 1;
            }
            if self.open > 0 {
                self.open -= 1;
                self.gain *= self.attack;
            } else {
                self.gain = (self.gain - self.fall).max(self.range);
            }
            let k = from_db(self.gain);
            let y = self.delay.tick([f[0], f[1]]);
            f[0] = y[0] * k;
            f[1] = y[1] * k;
        }
        if self.gain > -1e-5 {
            self.gain = 0.0;
        }
    }

    fn reset(&mut self, _: i64) {
        self.level = 0.0;
        self.open = 0;
        self.gain = self.range;
        self.delay.reset();
    }

    fn latency(&self) -> usize {
        self.delay.len()
    }

    fn settle(&self) -> usize {
        self.hold + (self.rate * 0.4) as usize
    }
}

pub struct Ducking {
    rate: f64,
    amount: f32,
    threshold: f32,
    down: f32,
    up: f32,
    lead: usize,
    hold: usize,
    voice: [Biquad; 2],
    power: f32,
    fall: f32,
    want: f32,
    held: usize,
    ramp: f32,
    gain: f32,
    round: f32,
    key: Vec<f32>,
}

impl Ducking {
    /// Samples by which the gain moves before the other sound starts.
    pub fn lead(rate: u32, attack: f64) -> usize {
        (attack.clamp(1.0, 300.0) * rate as f64 / 1000.0) as usize
    }

    pub fn new(rate: u32) -> Self {
        let r = rate as f64;
        let voice = [Biquad::with(Coefs::highpass(120.0, 0.7, r)), Biquad::with(Coefs::lowpass(7000.0, 0.7, r))];
        Ducking {
            rate: r,
            amount: -12.0,
            threshold: -38.0,
            down: 0.0,
            up: 0.0,
            lead: 0,
            hold: 0,
            voice,
            power: 0.0,
            fall: pole(25.0, r),
            want: 0.0,
            held: 0,
            ramp: 0.0,
            gain: 0.0,
            round: 0.0,
            key: vec![],
        }
    }
}

impl Dsp for Ducking {
    fn set(&mut self, v: &[f64]) {
        let ms = self.rate / 1000.0;
        self.amount = v[1] as f32;
        self.threshold = v[2] as f32;
        self.down = (-v[1] / (v[3] * ms)) as f32;
        self.up = (-v[1] / (v[4] * ms)) as f32;
        self.lead = Self::lead(self.rate as u32, v[3]);
        // Long enough to bridge the gaps between words.
        self.hold = self.lead + (220.0 * ms) as usize;
        self.round = pole((v[3] / 6.0).clamp(2.0, 40.0), self.rate);
    }

    fn run(&mut self, block: &mut [f32], side: Option<&[f32]>) {
        self.key.clear();
        match side {
            Some(s) => self.key.extend_from_slice(s),
            None => self.key.resize(block.len(), 0.0),
        }
        self.key.resize(block.len(), 0.0);
        self.voice.iter_mut().for_each(|b| b.run(&mut self.key));
        for (f, k) in block.chunks_exact_mut(2).zip(self.key.chunks_exact(2)) {
            let e = (k[0] * k[0] + k[1] * k[1]) * 0.5;
            self.power = e + (self.power - e) * self.fall;
            // Peaks of speech sit about 10 dB over its mean, and thresholds are set by peaks.
            let level = 0.5 * to_db(self.power) + 10.0;
            let t = ((level - self.threshold + 3.0) / 6.0).clamp(0.0, 1.0);
            let on = t * t * (3.0 - 2.0 * t) * self.amount;
            if on <= self.want {
                self.want = on;
                self.held = self.hold;
            } else if self.held > 0 {
                self.held -= 1;
            } else {
                self.want = on;
            }
            self.ramp = if self.ramp > self.want { (self.ramp - self.down).max(self.want) } else { (self.ramp + self.up).min(self.want) };
            self.gain = self.ramp + (self.gain - self.ramp) * self.round;
            let g = from_db(self.gain);
            f[0] *= g;
            f[1] *= g;
        }
        if self.gain.abs() < 1e-5 {
            self.gain = 0.0;
        }
    }

    fn reset(&mut self, _: i64) {
        self.voice.iter_mut().for_each(Biquad::reset);
        self.power = 0.0;
        self.want = 0.0;
        self.held = 0;
        self.ramp = 0.0;
        self.gain = 0.0;
    }

    fn settle(&self) -> usize {
        self.hold + (self.rate * 0.5) as usize
    }

    fn lead(&self) -> usize {
        self.lead
    }
}
