use super::Dsp;
use crate::dsp::*;

/// Dry and wet gains that keep the power steady. No mix leaves the sound untouched.
fn blend(mix: f64) -> (f32, f32) {
    let a = (mix / 100.0).clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
    if mix >= 100.0 { (0.0, 1.0) } else { (a.cos() as f32, a.sin() as f32) }
}

const LINES: usize = 16;

/// Samples between lines, so that they do not fight over the same places in the processor cache.
const GAP: usize = 80;

/// The start of each line is repeated after its end, so that a part can be read in one go.
const EDGE: usize = PART + 8;

/// Frames worked on at once. Shorter than the shortest line.
const PART: usize = 32;

/// Lengths in ms of a middle-sized room. No two share a common factor to speak of.
const LENGTHS: [f64; LINES] = [29.17, 31.33, 33.91, 36.13, 38.69, 41.23, 43.79, 46.43, 49.03, 52.27, 55.61, 59.11, 62.71, 66.83, 71.17, 75.79];

/// A short allpass that smears sound without colouring it.
struct Smear {
    buf: Vec<f32>,
    at: usize,
    gain: f32,
}

impl Smear {
    fn new(ms: f64, gain: f32, rate: f64) -> Self {
        Smear { buf: vec![0.0; ((ms * rate / 1000.0) as usize).max(1) | 1], at: 0, gain }
    }

    #[inline(always)]
    fn tick(&mut self, x: f32) -> f32 {
        let d = self.buf[self.at];
        let v = x - self.gain * d;
        self.buf[self.at] = v;
        self.at += 1;
        if self.at == self.buf.len() {
            self.at = 0;
        }
        d + self.gain * v
    }
}

/// Sixteen delay lines that feed each other through a Hadamard matrix. Each line loses the right amount for its
/// length, more in the treble, and its length drifts slightly so that no ringing builds up.
pub struct Reverb {
    rate: f64,
    /// The delay lines one after another, `size` samples each and a little apart.
    lines: Vec<f32>,
    size: usize,
    at: usize,
    length: [f32; LINES],
    goal: [f32; LINES],
    gain: [f32; LINES],
    pole: [f32; LINES],
    low: [f32; LINES],
    /// Slow sine for each line as a turning pair.
    lfo: [[f32; LINES]; 2],
    turn: [[f32; LINES]; 2],
    /// The same for a whole part.
    leap: [[f32; LINES]; 2],
    drift: f32,
    smear: [[Smear; 4]; 2],
    pre: Vec<[f32; 2]>,
    pre_at: usize,
    pre_len: usize,
    early: [(usize, usize); 8],
    tone: [Biquad; 2],
    dry: Glide,
    wet: Glide,
    level: Glide,
    tail: usize,
    fresh: bool,
    scratch: Vec<f32>,
}

/// Early echoes: time in ms for a middle-sized room and gain, one list per side.
const EARLY: [([f64; 8], [f32; 8]); 2] = [
    ([4.3, 9.1, 14.7, 21.3, 27.1, 34.9, 43.3, 52.9], [0.62, -0.51, 0.45, 0.37, -0.31, 0.27, -0.21, 0.17]),
    ([5.9, 11.3, 16.9, 23.9, 30.7, 38.3, 47.1, 57.3], [0.58, 0.53, -0.43, 0.35, 0.29, -0.25, 0.2, -0.15]),
];

impl Reverb {
    pub fn new(rate: u32) -> Self {
        let r = rate as f64;
        let size = ((r * 0.2) as usize).next_power_of_two();
        let smear = [[3.13, 5.71, 9.43, 13.17], [3.41, 6.07, 8.89, 12.61]].map(|v| {
            let mut g = [0.7, 0.68, 0.62, 0.58].into_iter();
            v.map(|ms| Smear::new(ms, g.next().unwrap(), r))
        });
        let mut s = Reverb {
            rate: r,
            lines: vec![0.0; (size + GAP) * LINES],
            size,
            at: 0,
            length: [1000.0; LINES],
            goal: [1000.0; LINES],
            gain: [0.0; LINES],
            pole: [0.0; LINES],
            low: [0.0; LINES],
            lfo: [[0.0; LINES]; 2],
            turn: [[1.0; LINES], [0.0; LINES]],
            leap: [[1.0; LINES], [0.0; LINES]],
            drift: (r * 0.000_22) as f32,
            smear,
            pre: vec![[0.0; 2]; ((r * 0.42) as usize).next_power_of_two()],
            pre_at: 0,
            pre_len: 0,
            early: [(0, 0); 8],
            tone: [Biquad::with(Coefs::highpass(90.0, 0.6, r)), Biquad::with(Coefs::lowpass(14000.0f64.min(r * 0.4), 0.6, r))],
            dry: Glide::new(1.0),
            wet: Glide::new(0.0),
            level: Glide::new(0.3),
            tail: 0,
            fresh: true,
            scratch: vec![],
        };
        for i in 0..LINES {
            let w = 2.0 * std::f64::consts::PI * (0.31 + 0.083 * i as f64) / r;
            s.turn[0][i] = w.cos() as f32;
            s.turn[1][i] = w.sin() as f32;
            s.leap[0][i] = (w * PART as f64).cos() as f32;
            s.leap[1][i] = (w * PART as f64).sin() as f32;
        }
        s.start(0);
        s
    }

    fn start(&mut self, at: i64) {
        let t = at as f64 / self.rate;
        for i in 0..LINES {
            let a = 2.0 * std::f64::consts::PI * ((0.31 + 0.083 * i as f64) * t + i as f64 * 0.618).fract();
            self.lfo[0][i] = a.cos() as f32;
            self.lfo[1][i] = a.sin() as f32;
        }
    }
}

type Rows = [[f32; PART]; LINES];

fn hadamard(rows: &mut Rows) {
    let mut step = 1;
    while step < LINES {
        for group in rows.chunks_exact_mut(step * 2) {
            let (a, b) = group.split_at_mut(step);
            for (a, b) in a.iter_mut().zip(b) {
                for (a, b) in a.iter_mut().zip(b) {
                    (*a, *b) = (*a + *b, *a - *b);
                }
            }
        }
        step *= 2;
    }
}

/// Weights for a place `x` past the third of four samples, counted backwards in time. Two points would eat the treble on
/// every round.
#[inline(always)]
fn four(x: f32) -> [f32; 4] {
    let (u, v, w) = (x + 1.0, x - 1.0, x - 2.0);
    [u * x * v / 6.0, u * x * w * -0.5, u * v * w * 0.5, x * v * w / -6.0]
}

/// Reads a part of a line, `delay` samples behind `at` and growing by `step` for each sample.
#[inline(always)]
fn tap(line: &[f32], mask: usize, at: usize, delay: f32, step: f32, out: &mut [f32; PART]) {
    if step.abs() * PART as f32 > 0.1 {
        for (k, o) in out.iter_mut().enumerate() {
            let d = delay + step * k as f32;
            let whole = d as usize;
            let p = at + k + mask - 1 - whole;
            *o = four(d - whole as f32).iter().enumerate().map(|(j, w)| line[(p + j) & mask] * w).sum();
        }
        return;
    }
    let whole = delay as usize;
    let x = delay - whole as f32;
    let (a, b) = (four(x), four(x + step * PART as f32));
    let grow: [f32; 4] = std::array::from_fn(|j| (b[j] - a[j]) / PART as f32);
    let from = (at + mask - 1 - whole) & mask;
    let s: &[f32; PART + 3] = line[from..from + PART + 3].try_into().unwrap();
    for (k, o) in out.iter_mut().enumerate() {
        let t = k as i32 as f32;
        *o = s[k] * (a[0] + grow[0] * t) + s[k + 1] * (a[1] + grow[1] * t) + s[k + 2] * (a[2] + grow[2] * t) + s[k + 3] * (a[3] + grow[3] * t);
    }
}

impl Dsp for Reverb {
    fn set(&mut self, v: &[f64]) {
        let (size, decay, damping) = (v[0], v[1], v[2]);
        let scale = 0.35 + 1.3 * size;
        // Treble dies sooner. Full damping leaves it about a tenth of the time.
        let treble = decay * (1.0 - 0.88 * damping.powf(0.7));
        let mut energy = 0.0;
        for i in 0..LINES {
            let len = (LENGTHS[i] * scale * self.rate / 1000.0).min(self.size as f64 - 60.0);
            self.goal[i] = len as f32;
            let lose = |t: f64| 10f64.powf(-3.0 * len / self.rate / t.max(0.05));
            let (g0, g1) = (lose(decay), lose(treble));
            let p = (g0 - g1) / (g0 + g1);
            self.pole[i] = p as f32;
            self.gain[i] = (g0 * (1.0 - p)) as f32;
            energy += 1.0 - g0 * g0;
        }
        if self.fresh {
            self.length = self.goal;
        }
        // The same loudness for short and long rooms.
        self.level.target = (energy / LINES as f64).sqrt() as f32 * 0.72;
        self.pre_len = (v[3] * self.rate / 1000.0) as usize;
        for (k, e) in self.early.iter_mut().enumerate() {
            let t = |side: usize| (EARLY[side].0[k] * scale * self.rate / 1000.0) as usize;
            *e = (t(0), t(1));
        }
        let (dry, wet) = blend(v[4]);
        self.dry.target = dry;
        self.wet.target = wet;
        self.tail = ((decay * 1.1 + v[3] / 1000.0 + 0.1) * self.rate) as usize;
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        self.fresh = false;
        let n = block.len() / 2;
        let pmask = self.pre.len() - 1;
        self.scratch.clear();
        self.scratch.resize(block.len(), 0.0);
        let mut wet = std::mem::take(&mut self.scratch);
        let (mut lv, ls) = self.level.ramp(n);
        let mask = self.size - 1;
        let mut rows: Rows = [[0.0; PART]; LINES];
        for (f, w) in block.chunks(PART * 2).zip(wet.chunks_mut(PART * 2)) {
            let frames = (f.len() / 2).min(PART);
            let whole = frames == PART;
            let near = 1.0 - 0.9998f32.powi(frames as i32);
            for (i, row) in rows.iter_mut().enumerate() {
                let from = self.length[i] + self.lfo[1][i] * self.drift;
                self.length[i] += (self.goal[i] - self.length[i]) * near;
                let by = if whole { &self.leap } else { &self.turn };
                for _ in 0..if whole { 1 } else { frames } {
                    let (c, s) = (self.lfo[0][i], self.lfo[1][i]);
                    self.lfo[0][i] = c * by[0][i] - s * by[1][i];
                    self.lfo[1][i] = c * by[1][i] + s * by[0][i];
                }
                let step = (self.length[i] + self.lfo[1][i] * self.drift - from) / frames as f32;
                tap(&self.lines[i * (self.size + GAP)..][..self.size + EDGE], mask, self.at, from, step, row);
            }
            for (g, four) in rows.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let take = |v: &[f32; LINES]| -> [f32; 4] { std::array::from_fn(|j| v[g * 4 + j]) };
                let (mut low, gain, pole) = (take(&self.low), take(&self.gain), take(&self.pole));
                for k in 0..frames {
                    for j in 0..4 {
                        low[j] = four[j][k] * gain[j] + low[j] * pole[j];
                        four[j][k] = low[j];
                    }
                }
                self.low[g * 4..g * 4 + 4].copy_from_slice(&low);
            }
            // Orthogonal sign patterns give two sides that are equally loud and hardly alike.
            let mut sides = [[0f32; PART]; 2];
            for [a, b, c, d] in rows.as_chunks::<4>().0 {
                for k in 0..PART {
                    sides[0][k] += a[k] - b[k] + c[k] * 0.4;
                    sides[1][k] += c[k] - d[k] - a[k] * 0.4;
                }
            }
            let mut feed = [[0f32; PART]; 2];
            for (k, (f, w)) in f.chunks_exact(2).zip(w.chunks_exact_mut(2)).enumerate() {
                lv += ls;
                self.pre_at = (self.pre_at + 1) & pmask;
                self.pre[self.pre_at] = [f[0], f[1]];
                let base = self.pre_at + self.pre.len() - self.pre_len;
                let x = self.pre[base & pmask];
                let mut early = [0f32; 2];
                for (k, (tl, tr)) in self.early.iter().enumerate() {
                    let (a, b) = (self.pre[(base - tl) & pmask], self.pre[(base - tr) & pmask]);
                    early[0] += a[0] * EARLY[0].1[k];
                    early[1] += b[1] * EARLY[1].1[k];
                }
                for side in 0..2 {
                    feed[side][k] = self.smear[side].iter_mut().fold(x[side], |x, s| s.tick(x)) * 0.5;
                    w[side] = sides[side][k] * lv + early[side] * 0.45;
                }
            }
            hadamard(&mut rows);
            let start = (self.at + 1) & mask;
            for (i, row) in rows.iter_mut().enumerate() {
                for (x, f) in row.iter_mut().zip(&feed[i % 2]) {
                    *x = *x * 0.25 + f;
                }
                let line = &mut self.lines[i * (self.size + GAP)..][..self.size + EDGE];
                let first = frames.min(self.size - start);
                line[start..start + first].copy_from_slice(&row[..first]);
                line[..frames - first].copy_from_slice(&row[first..frames]);
                if start < EDGE || first < frames {
                    line.copy_within(..EDGE, self.size);
                }
            }
            self.at = (self.at + frames) & mask;
        }
        for v in &mut self.low {
            if v.abs() < 1e-20 {
                *v = 0.0;
            }
        }
        // Keeps the slow sines at full size.
        for i in 0..LINES {
            let k = 1.5 - 0.5 * (self.lfo[0][i].powi(2) + self.lfo[1][i].powi(2));
            self.lfo[0][i] *= k;
            self.lfo[1][i] *= k;
        }
        self.tone.iter_mut().for_each(|t| t.run(&mut wet));
        let ((mut d, ds), (mut g, gs)) = (self.dry.ramp(n), self.wet.ramp(n));
        for (f, w) in block.chunks_exact_mut(2).zip(wet.chunks_exact(2)) {
            d += ds;
            g += gs;
            f[0] = f[0] * d + w[0] * g;
            f[1] = f[1] * d + w[1] * g;
        }
        self.scratch = wet;
    }

    fn reset(&mut self, at: i64) {
        self.lines.fill(0.0);
        self.low = [0.0; LINES];
        self.pre.fill([0.0; 2]);
        self.smear.iter_mut().flatten().for_each(|s| s.buf.fill(0.0));
        self.tone.iter_mut().for_each(Biquad::reset);
        self.dry.reset();
        self.wet.reset();
        self.level.reset();
        self.fresh = true;
        self.start(at);
    }

    fn settle(&self) -> usize {
        (self.tail / 2).min((self.rate * 1.5) as usize)
    }

    fn tail(&self) -> usize {
        self.tail
    }
}

/// Echoes. Changing the time fades between the old and the new one instead of bending the pitch.
pub struct Echo {
    rate: f64,
    buf: Vec<[f32; 2]>,
    at: usize,
    time: [usize; 2],
    wish: usize,
    fade: f32,
    feedback: Glide,
    cross: bool,
    pole: f32,
    low: [f32; 2],
    cut: Biquad,
    dry: Glide,
    wet: Glide,
    tail: usize,
    fresh: bool,
}

impl Echo {
    pub fn new(rate: u32) -> Self {
        let r = rate as f64;
        Echo {
            rate: r,
            buf: vec![[0.0; 2]; ((r * 4.05) as usize).next_power_of_two()],
            at: 0,
            time: [1; 2],
            wish: 1,
            fade: 1.0,
            feedback: Glide::new(0.0),
            cross: false,
            pole: 0.0,
            low: [0.0; 2],
            cut: Biquad::with(Coefs::highpass(60.0, 0.7, r)),
            dry: Glide::new(1.0),
            wet: Glide::new(0.0),
            tail: 0,
            fresh: true,
        }
    }
}

impl Dsp for Echo {
    fn set(&mut self, v: &[f64]) {
        self.wish = ((v[0] * self.rate / 1000.0).round() as usize).max(1);
        if self.fresh {
            self.time = [self.wish; 2];
            self.fade = 1.0;
        }
        self.feedback.target = v[1] as f32;
        self.cross = v[2] != 0.0;
        self.pole = if v[3] >= 19_990.0 { 0.0 } else { (-2.0 * std::f64::consts::PI * v[3] / self.rate).exp() as f32 };
        let (dry, wet) = blend(v[4]);
        self.dry.target = dry;
        self.wet.target = wet;
        let repeats = if v[1] > 0.0 { (0.001f64.ln() / v[1].ln()).ceil() + 1.0 } else { 1.0 };
        self.tail = ((v[0] / 1000.0 * repeats).min(30.0) * self.rate) as usize + 64;
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        self.fresh = false;
        let n = block.len() / 2;
        let mask = self.buf.len() - 1;
        let ((mut d, ds), (mut g, gs), (mut fb, fs)) = (self.dry.ramp(n), self.wet.ramp(n), self.feedback.ramp(n));
        let step = (1.0 / (0.03 * self.rate)) as f32;
        for f in block.chunks_exact_mut(2) {
            d += ds;
            g += gs;
            fb += fs;
            if self.fade >= 1.0 && self.wish != self.time[1] {
                self.time = [self.time[1], self.wish];
                self.fade = 0.0;
            }
            let new = self.buf[(self.at + self.buf.len() + 1 - self.time[1]) & mask];
            let mut y = new;
            if self.fade < 1.0 {
                self.fade = (self.fade + step).min(1.0);
                let old = self.buf[(self.at + self.buf.len() + 1 - self.time[0]) & mask];
                y = [old[0] + (new[0] - old[0]) * self.fade, old[1] + (new[1] - old[1]) * self.fade];
            }
            for ch in 0..2 {
                self.low[ch] = y[ch] + (self.low[ch] - y[ch]) * self.pole;
            }
            let back = self.cut.tick([(self.low[0] * fb) as f64, (self.low[1] * fb) as f64]).map(|v| v as f32);
            self.at = (self.at + 1) & mask;
            self.buf[self.at] = if self.cross { [(f[0] + f[1]) * 0.5 + back[1], back[0]] } else { [f[0] + back[0], f[1] + back[1]] };
            f[0] = f[0] * d + self.low[0] * g;
            f[1] = f[1] * d + self.low[1] * g;
        }
        for v in &mut self.low {
            if v.abs() < 1e-20 {
                *v = 0.0;
            }
        }
    }

    fn reset(&mut self, _: i64) {
        self.buf.fill([0.0; 2]);
        self.low = [0.0; 2];
        self.cut.reset();
        self.dry.reset();
        self.wet.reset();
        self.feedback.reset();
        self.fresh = true;
    }

    fn settle(&self) -> usize {
        self.tail.min((self.rate * 1.5) as usize)
    }

    fn tail(&self) -> usize {
        self.tail
    }
}

const VOICES: usize = 3;

pub struct Chorus {
    rate: f64,
    buf: Vec<[f32; 2]>,
    at: usize,
    phase: f64,
    speed: f64,
    start: i64,
    depth: Glide,
    dry: Glide,
    wet: Glide,
}

impl Chorus {
    pub fn new(rate: u32) -> Self {
        Chorus {
            rate: rate as f64,
            buf: vec![[0.0; 2]; ((rate as f64 * 0.06) as usize).next_power_of_two()],
            at: 0,
            phase: 0.0,
            speed: 0.8,
            start: 0,
            depth: Glide::new(0.0),
            dry: Glide::new(1.0),
            wet: Glide::new(0.0),
        }
    }

    /// Four-point reading between samples, which keeps the treble.
    #[inline(always)]
    fn read(&self, delay: f32, ch: usize) -> f32 {
        let mask = self.buf.len() - 1;
        let whole = delay as usize;
        let t = delay - whole as f32;
        let p = self.at + self.buf.len() - whole;
        let v = |k: usize| self.buf[(p + 1 - k) & mask][ch];
        let (a, b, c, d) = (v(0), v(1), v(2), v(3));
        let c1 = 0.5 * (c - a);
        let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
        let c3 = 0.5 * (d - a) + 1.5 * (b - c);
        ((c3 * t + c2) * t + c1) * t + b
    }
}

impl Dsp for Chorus {
    fn set(&mut self, v: &[f64]) {
        self.speed = v[0];
        self.depth.target = (v[1] * self.rate / 1000.0) as f32;
        let (dry, wet) = blend(v[2]);
        self.dry.target = dry;
        self.wet.target = wet;
        if self.start != i64::MIN {
            self.phase = (self.start as f64 / self.rate * self.speed).rem_euclid(1.0);
        }
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        self.start = i64::MIN;
        let n = block.len() / 2;
        let ((mut d, ds), (mut g, gs), (mut depth, dds)) = (self.dry.ramp(n), self.wet.ramp(n), self.depth.ramp(n));
        let mask = self.buf.len() - 1;
        let base = (self.rate * 0.007) as f32;
        const PART: usize = 32;
        for part in block.chunks_mut(PART * 2) {
            let len = part.len() / 2;
            // The slow sines are straight lines over a few samples.
            let wave = |phase: f64| -> [[f32; VOICES]; 2] {
                std::array::from_fn(|ch| {
                    std::array::from_fn(|v| (0.5 + 0.5 * (2.0 * std::f64::consts::PI * (phase + v as f64 / VOICES as f64 + ch as f64 * 0.17)).sin()) as f32)
                })
            };
            let next = self.phase + self.speed * len as f64 / self.rate;
            let (a, b) = (wave(self.phase), wave(next));
            self.phase = next.fract();
            for (i, f) in part.chunks_exact_mut(2).enumerate() {
                d += ds;
                g += gs;
                depth += dds;
                self.at = (self.at + 1) & mask;
                self.buf[self.at] = [f[0], f[1]];
                let t = i as f32 / len as f32;
                for ch in 0..2 {
                    let mut y = 0.0;
                    for v in 0..VOICES {
                        let m = a[ch][v] + (b[ch][v] - a[ch][v]) * t;
                        y += self.read(base * (1.0 + 0.35 * v as f32) + m * depth, ch);
                    }
                    f[ch] = f[ch] * d + y * g * 0.577_35;
                }
            }
        }
    }

    fn reset(&mut self, at: i64) {
        self.buf.fill([0.0; 2]);
        self.start = at;
        self.depth.reset();
        self.dry.reset();
        self.wet.reset();
    }

    fn settle(&self) -> usize {
        self.buf.len()
    }

    fn tail(&self) -> usize {
        (self.rate * 0.03) as usize
    }
}

pub struct Width(Glide);

impl Default for Width {
    fn default() -> Self {
        Width(Glide::new(1.0))
    }
}

impl Dsp for Width {
    fn set(&mut self, v: &[f64]) {
        self.0.target = (v[0] / 100.0) as f32;
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        let (mut w, d) = self.0.ramp(block.len() / 2);
        if w == 1.0 && d == 0.0 {
            return;
        }
        for f in block.chunks_exact_mut(2) {
            w += d;
            let (m, s) = ((f[0] + f[1]) * 0.5, (f[0] - f[1]) * 0.5 * w);
            f[0] = m + s;
            f[1] = m - s;
        }
    }

    fn reset(&mut self, _: i64) {
        self.0.reset();
    }
}
