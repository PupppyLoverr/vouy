//! Changes speed without changing pitch, and pitch without changing speed.
//!
//! Speech and solo lines go through a waveform matcher (WSOLA), which keeps every glottal pulse intact. Music with several
//! notes at once is first split into held tones and hits. Tones go through a phase-locked vocoder, hits through a
//! matcher with short windows. Attacks always play at their own speed and land where the time map puts them.
//!
//! The result depends only on the position, never on where reading began: both engines pass through known states at
//! fixed places of the output.

use crate::dsp::{Biquad, Coefs, hann, reach, read_between};
use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// Gives stereo input from a sample position.
pub(crate) type Read<'a> = &'a mut dyn FnMut(i64, &mut [f32]);

/// A run of input kept in memory.
#[derive(Default)]
struct Tape {
    start: i64,
    data: Vec<f32>,
}

const TAPE_KEEP: i64 = 1 << 16;

impl Tape {
    fn end(&self) -> i64 {
        self.start + self.data.len() as i64 / 2
    }

    fn view(&mut self, from: i64, frames: usize, read: Read) -> &[f32] {
        let to = from + frames as i64;
        if self.data.is_empty() || from < self.start || from > self.end() + 8192 {
            self.start = from;
            self.data.clear();
        } else if from - self.start > TAPE_KEEP * 3 {
            let drop = from - self.start - TAPE_KEEP;
            self.data.drain(..drop as usize * 2);
            self.start += drop;
        }
        let end = self.end();
        if to > end {
            let old = self.data.len();
            self.data.resize(old + (to - end).max(2048) as usize * 2, 0.0);
            read(end, &mut self.data[old..]);
        }
        let i = (from - self.start) as usize * 2;
        &self.data[i..i + frames * 2]
    }
}

/// Where an engine takes its input from.
trait Input {
    fn view(&mut self, from: i64, frames: usize) -> &[f32];
}

struct Whole<'a, 'b> {
    tape: &'a mut Tape,
    read: Read<'b>,
}

impl Input for Whole<'_, '_> {
    fn view(&mut self, from: i64, frames: usize) -> &[f32] {
        self.tape.view(from, frames, self.read)
    }
}

#[derive(Clone, Copy, Debug)]
struct Attack {
    /// Place in the input and in the output.
    at: f64,
    out: f64,
}

/// Finds sudden rises of energy, which must keep their own speed.
#[derive(Default)]
struct Attacks {
    hop: usize,
    /// Treble energy in hops, from hop `first`.
    first: i64,
    energy: Vec<f32>,
    /// Next hop to judge.
    next: i64,
    found: Vec<Attack>,
    /// Room around an attack in output samples, before and after.
    room: [f64; 2],
}

const BEFORE: i64 = 8;
const AROUND: i64 = 10;
const MEMORY: i64 = 190;

impl Attacks {
    fn new(rate: u32, before: f64, after: f64) -> Self {
        let ms = rate as f64 / 1000.0;
        Attacks { hop: (ms * 2.667).round() as usize, room: [before * ms, after * ms], ..Default::default() }
    }

    fn clear(&mut self) {
        self.energy.clear();
        self.found.clear();
    }

    /// Makes sure every attack between two input positions is known.
    fn cover(&mut self, from: f64, to: f64, map: &dyn Fn(f64) -> f64, near: f64, input: &mut dyn Input) {
        let hop = self.hop as i64;
        let (a, b) = ((from / hop as f64).floor() as i64, (to / hop as f64).ceil() as i64);
        if self.energy.is_empty() || a < self.first + MEMORY || a > self.next + 400 {
            self.energy.clear();
            self.found.clear();
            self.first = a - MEMORY;
            self.next = a;
        }
        let need = b + AROUND + 1;
        let have = self.first + self.energy.len() as i64;
        if need > have {
            let from = have * hop - 1;
            let x = input.view(from, ((need - have) * hop + 1) as usize);
            for h in 0..(need - have) as usize {
                let s = &x[h * self.hop * 2..(h + 1) * self.hop * 2 + 2];
                let mut e = 0.0;
                for i in 0..self.hop {
                    e += (s[i * 2 + 2] - s[i * 2]).powi(2) + (s[i * 2 + 3] - s[i * 2 + 1]).powi(2);
                }
                self.energy.push(e);
            }
        }
        while self.next <= b {
            let i = (self.next - self.first) as usize;
            if let Some(at) = self.judge(i) {
                let at = (self.first * hop) as f64 + at;
                let start = self.found.last().map_or(near, |f| f.out);
                if let Some(out) = invert(map, at, start) {
                    self.found.push(Attack { at, out });
                }
            }
            self.next += 1;
        }
        if self.energy.len() > 8192 {
            let drop = self.energy.len() - 2048;
            if (a - self.first) as usize > drop + MEMORY as usize + 16 {
                self.energy.drain(..drop);
                self.first += drop as i64;
                let old = from - 8192.0 * hop as f64;
                self.found.retain(|f| f.at > old);
            }
        }
    }

    /// Input samples from the first hop to the attack, when hop `i` starts one.
    fn judge(&self, i: usize) -> Option<f64> {
        let e = &self.energy;
        let rise = |i: usize| {
            let past = &e[i - BEFORE as usize..i];
            e[i] / (past.iter().sum::<f32>() / BEFORE as f32 + 1e-7 * self.hop as f32)
        };
        let r = rise(i);
        if r < 5.0 {
            return None;
        }
        let loud = e[i - (MEMORY - BEFORE - AROUND - 2) as usize..=i].iter().fold(0f32, |a, b| a.max(*b));
        if e[i] < loud * 0.03 {
            return None;
        }
        for j in i - AROUND as usize..=i + AROUND as usize {
            let other = if j == i { continue } else { rise(j) };
            if other > r || other == r && j < i {
                return None;
            }
        }
        Some((i * self.hop) as f64)
    }

    /// Output samples kept at natural speed around attack `i`.
    fn room(&self, i: usize) -> [f64; 2] {
        let mut after = self.room[1];
        if let Some(n) = self.found.get(i + 1) {
            let gap = (n.out - self.found[i].out).min(n.at - self.found[i].at) - self.room[0];
            after = after.min(gap * 0.6);
        }
        let mut before = self.room[0];
        if i > 0 {
            let p = &self.found[i - 1];
            before = before.min((self.found[i].out - p.out).min(self.found[i].at - p.at) * 0.3);
        }
        [before, after.max(0.0)]
    }

    /// The time map with attacks at natural speed. The second value says whether the place belongs to an attack.
    fn warp(&self, n: f64, map: &dyn Fn(f64) -> f64, blend: f64) -> (f64, bool) {
        let f = &self.found;
        let mut i = f.partition_point(|a| a.out - self.room[0] <= n);
        if i > 0 && f[i - 1].out - self.room(i - 1)[0] > n {
            i -= 1;
        }
        let mut out = map(n);
        let mut left = f64::NEG_INFINITY;
        let right = (i < f.len()).then(|| f[i].out - self.room(i)[0]);
        if i > 0 {
            let a = f[i - 1];
            let after = self.room(i - 1)[1];
            left = a.out + after;
            if n <= left {
                return (a.at + n - a.out, true);
            }
            let end = right.unwrap_or(f64::INFINITY).min(left + blend);
            if n < end {
                out += (a.at + after - map(left)) * (end - n) / (end - left);
            }
        }
        if let Some(r) = right {
            let begin = (r - blend).max(left);
            if n > begin {
                out += (f[i].at - self.room(i)[0] - map(r)) * (n - begin) / (r - begin);
            }
        }
        (out, false)
    }
}

/// The output position that reads input position `x`. None where time stands still.
fn invert(map: &dyn Fn(f64) -> f64, x: f64, near: f64) -> Option<f64> {
    let (mut lo, mut hi, mut step) = (near, near, 256.0);
    while map(lo) > x {
        lo -= step;
        step *= 2.0;
        if step > 1e12 {
            return None;
        }
    }
    step = 256.0;
    while map(hi) < x {
        hi += step;
        step *= 2.0;
        if step > 1e12 {
            return None;
        }
    }
    for _ in 0..60 {
        let m = (lo + hi) * 0.5;
        if map(m) < x {
            lo = m
        } else {
            hi = m
        }
        if hi - lo < 0.01 {
            break;
        }
    }
    Some((lo + hi) * 0.5)
}

/// What the engines ask about time.
struct Time<'a> {
    map: &'a dyn Fn(f64) -> f64,
    attacks: &'a Attacks,
    blend: f64,
}

impl Time<'_> {
    fn at(&self, n: f64) -> (f64, bool) {
        self.attacks.warp(n, self.map, self.blend)
    }
}

/// A gain pair for joining two sounds that are alike by `r`, at a position from 0 to 1. The power stays steady.
#[inline(always)]
fn join(t: f32, r: f32) -> (f32, f32) {
    let b = t * t * (3.0 - 2.0 * t);
    let a = 1.0 - b;
    let k = 1.0 / (a * a + b * b + 2.0 * r * a * b).sqrt();
    (a * k, b * k)
}

/// One run of the matcher from a fixed start.
#[derive(Clone, Copy)]
struct Line {
    /// Output position of the next piece and the input that would follow naturally.
    out: i64,
    pos: i64,
}

struct Matcher {
    hop: usize,
    search: i64,
    tight: i64,
    /// Every line starts at a multiple of this and hands over within `overlap`.
    segment: i64,
    overlap: usize,
    fade: usize,
    thin: usize,
    line: Option<Line>,
    /// The line has not played anything yet.
    cold: bool,
    /// Finished output from `start`.
    ready: Vec<f32>,
    start: i64,
    a: Vec<f32>,
    b: Vec<f32>,
    small: Vec<f32>,
}

impl Matcher {
    fn new(rate: u32, hop_ms: f64, search_ms: f64, overlap_ms: f64) -> Self {
        let ms = rate as f64 / 1000.0;
        let hop = (hop_ms * ms).round() as usize;
        let hops = |t: f64| (t * ms / hop as f64).ceil() as usize * hop;
        Matcher {
            hop,
            search: (search_ms * ms) as i64,
            tight: (1.2 * ms) as i64,
            segment: hops(2000.0) as i64,
            overlap: hops(overlap_ms),
            fade: (9.0 * ms) as usize,
            thin: (rate as usize / 12000).max(1),
            line: None,
            cold: true,
            ready: vec![],
            start: 0,
            a: vec![],
            b: vec![],
            small: vec![],
        }
    }

    fn reset(&mut self) {
        self.line = None;
        self.ready.clear();
    }

    fn render(&mut self, t: i64, out: &mut [f32], time: &Time, input: &mut dyn Input) {
        let end = self.start + self.ready.len() as i64 / 2;
        if self.line.is_none() || t < self.start || t > end + self.segment / 2 {
            let mut k = t.div_euclid(self.segment);
            if t < k * self.segment + self.overlap as i64 {
                k -= 1;
            }
            self.start = k * self.segment;
            self.ready.clear();
            self.line = Some(self.begin(self.start, time));
            self.cold = true;
        }
        let frames = out.len() / 2;
        while self.start + (self.ready.len() as i64 / 2) < t + frames as i64 {
            self.advance(time, input);
            let spare = (t - self.start).min(self.ready.len() as i64 / 2);
            if spare > 0 {
                self.ready.drain(..spare as usize * 2);
                self.start += spare;
            }
        }
        let i = (t - self.start) as usize * 2;
        out.copy_from_slice(&self.ready[i..i + out.len()]);
    }

    fn begin(&self, out: i64, time: &Time) -> Line {
        Line { out, pos: time.at(out as f64).0.round() as i64 }
    }

    fn advance(&mut self, time: &Time, input: &mut dyn Input) {
        let mut line = self.line.unwrap();
        if line.out % self.segment != 0 || self.cold {
            self.cold = false;
            let mut buf = std::mem::take(&mut self.a);
            buf.clear();
            self.piece(&mut line, time, input, &mut buf);
            self.ready.extend_from_slice(&buf);
            self.a = buf;
            self.line = Some(line);
            return;
        }
        // Two lines run side by side for a while and swap where the difference is least.
        let mut fresh = self.begin(line.out, time);
        let (mut a, mut b) = (std::mem::take(&mut self.a), std::mem::take(&mut self.b));
        a.clear();
        b.clear();
        while a.len() < self.overlap * 2 {
            self.piece(&mut line, time, input, &mut a);
            self.piece(&mut fresh, time, input, &mut b);
        }
        let n = self.fade;
        let mut best = (f32::INFINITY, 0);
        let mut s = 0;
        while s + n <= self.overlap {
            let e: f32 = a[s * 2..(s + n) * 2].iter().zip(&b[s * 2..(s + n) * 2]).map(|(a, b)| (a - b) * (a - b)).sum();
            if e < best.0 {
                best = (e, s);
            }
            s += 24;
        }
        let s = best.1;
        let r = likeness(&a[s * 2..(s + n) * 2], &b[s * 2..(s + n) * 2]).max(0.0);
        self.ready.extend_from_slice(&a[..s * 2]);
        for i in 0..n {
            let (ga, gb) = join((i as f32 + 0.5) / n as f32, r);
            for ch in 0..2 {
                self.ready.push(a[(s + i) * 2 + ch] * ga + b[(s + i) * 2 + ch] * gb);
            }
        }
        self.ready.extend_from_slice(&b[(s + n) * 2..]);
        self.a = a;
        self.b = b;
        self.line = Some(fresh);
    }

    /// Adds one hop of output, joining the natural continuation to the best nearby match.
    fn piece(&mut self, line: &mut Line, time: &Time, input: &mut dyn Input, out: &mut Vec<f32>) {
        let hop = self.hop;
        let h = hop as i64;
        let (goal, held) = time.at((line.out + h) as f64);
        let soon = held || time.at((line.out + 2 * h) as f64).1;
        let goal = goal.round() as i64;
        let natural = line.pos + h;
        let search = if soon { self.tight } else { self.search };
        line.out += h;
        if (natural - goal).abs() <= if soon { self.tight } else { self.search / 3 } {
            out.extend_from_slice(input.view(line.pos, hop));
            line.pos = natural;
            return;
        }
        // Compared stretch: what would follow, against what leads up to each candidate.
        let first = line.pos.min(goal - search - h);
        let last = (line.pos + h).max(goal + search);
        let x = input.view(first, (last - first) as usize);
        let base = (line.pos - first) as usize;
        let from = (goal - search - h - first) as usize;
        let wide = 2 * search as usize;
        let thin = self.thin;
        let small = &mut self.small;
        small.clear();
        let squeeze = |small: &mut Vec<f32>, from: usize, n: usize| {
            for c in x[from * 2..(from + n) * 2].chunks_exact(thin * 2) {
                let (mut l, mut r) = (0.0, 0.0);
                for f in c.chunks_exact(2) {
                    l += f[0];
                    r += f[1];
                }
                small.push(l);
                small.push(r);
            }
        };
        squeeze(small, base, hop);
        let split = small.len();
        squeeze(small, from, wide + hop);
        let (want, field) = small.split_at(split);
        let ew: f32 = want.iter().map(|v| v * v).sum::<f32>() + 1e-9;
        let mut e: f32 = field[..split].iter().map(|v| v * v).sum();
        let mut best = (f32::NEG_INFINITY, 0usize);
        let steps = (field.len() - split) / 2;
        for k in 0..=steps {
            let c = &field[k * 2..k * 2 + split];
            let away = (k * thin) as f32 / search as f32 - 1.0;
            let score = dot(want, c) / (ew * e.max(1e-9)).sqrt() - 0.12 * away * away;
            if score > best.0 {
                best = (score, k * thin);
            }
            if k < steps {
                e += field[split + k * 2].powi(2) + field[split + k * 2 + 1].powi(2) - field[k * 2].powi(2) - field[k * 2 + 1].powi(2);
            }
        }
        let want = &x[base * 2..(base + hop) * 2];
        let mut fine = (f32::NEG_INFINITY, 0usize);
        for k in best.1.saturating_sub(thin)..=(best.1 + thin).min(wide) {
            let c = &x[(from + k) * 2..(from + k + hop) * 2];
            let s = likeness(want, c);
            if s > fine.0 {
                fine = (s, k);
            }
        }
        let c = &x[(from + fine.1) * 2..(from + fine.1 + hop) * 2];
        let r = fine.0.clamp(0.0, 1.0);
        for i in 0..hop {
            let (ga, gb) = join((i as f32 + 0.5) / hop as f32, r);
            out.push(want[i * 2] * ga + c[i * 2] * gb);
            out.push(want[i * 2 + 1] * ga + c[i * 2 + 1] * gb);
        }
        line.pos = first + (from + fine.1 + hop) as i64;
    }
}

#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut s = [0f32; 8];
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(a, b)| a * b).sum();
    for (a, b) in ca.zip(cb) {
        for i in 0..8 {
            s[i] += a[i] * b[i];
        }
    }
    s.iter().sum::<f32>() + rest
}

/// Normalised correlation, 1 for the same shape.
fn likeness(a: &[f32], b: &[f32]) -> f32 {
    dot(a, b) / (dot(a, a) * dot(b, b) + 1e-18).sqrt()
}

type C32 = Complex<f32>;

struct Transform {
    n: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    time: Vec<f32>,
    scratch: Vec<C32>,
    back: Vec<C32>,
}

impl Transform {
    fn new(n: usize, window: Vec<f32>) -> Self {
        let mut p = RealFftPlanner::<f32>::new();
        let (fwd, inv) = (p.plan_fft_forward(n), p.plan_fft_inverse(n));
        Transform { n, window, time: vec![0.0; n], scratch: fwd.make_scratch_vec(), back: inv.make_scratch_vec(), fwd, inv }
    }

    fn bands(&self) -> usize {
        self.n / 2 + 1
    }

    /// Spectra of both channels of a stereo stretch of `n` frames.
    fn forward(&mut self, x: &[f32], spec: &mut [Vec<C32>; 2]) {
        for (ch, s) in spec.iter_mut().enumerate() {
            for ((t, f), w) in self.time.iter_mut().zip(x.chunks_exact(2)).zip(&self.window) {
                *t = f[ch] * w;
            }
            self.fwd.process_with_scratch(&mut self.time, s, &mut self.scratch).ok();
        }
    }

    /// Adds the windowed inverse to interleaved stereo.
    fn inverse(&mut self, spec: &mut [Vec<C32>; 2], scale: f32, out: &mut [f32]) {
        let scale = scale / self.n as f32;
        for (ch, s) in spec.iter_mut().enumerate() {
            s[0].im = 0.0;
            s[self.n / 2].im = 0.0;
            self.inv.process_with_scratch(s, &mut self.time, &mut self.back).ok();
            for ((o, t), w) in out.chunks_exact_mut(2).zip(&self.time).zip(&self.window) {
                o[ch] += t * w * scale;
            }
        }
    }
}

/// A window length near `ms`, as a power of two.
fn window_near(rate: u32, ms: f64) -> usize {
    2usize.pow((rate as f64 * ms / 1000.0).log2().round() as u32)
}

/// Frames looked at in time and bands in frequency when telling tones from hits.
const SPAN: usize = 17;
const SIDE: i64 = SPAN as i64 / 2;

/// Splits sound into held tones and hits by median filtering its spectrogram (Fitzgerald). The two always add up to the input.
struct Split {
    fft: Transform,
    hop: usize,
    /// Next frame to turn back into sound.
    frame: i64,
    /// Frames already analysed.
    seen: i64,
    specs: Vec<[Vec<C32>; 2]>,
    levels: Vec<Vec<f32>>,
    over: Vec<f32>,
    across: Vec<f32>,
    work: Vec<f32>,
    tones: Vec<f32>,
    hits: Vec<f32>,
    /// Input position of the first sample held.
    start: i64,
    live: bool,
}

impl Split {
    fn new(rate: u32) -> Self {
        let n = window_near(rate, 43.0);
        let fft = Transform::new(n, hann(n).iter().map(|w| w.sqrt()).collect());
        let b = fft.bands();
        let spec = || [vec![C32::default(); b], vec![C32::default(); b]];
        Split {
            hop: n / 4,
            frame: 0,
            seen: 0,
            specs: (0..SPAN).map(|_| spec()).collect(),
            levels: vec![vec![0.0; b]; SPAN],
            over: vec![0.0; b],
            across: vec![0.0; b],
            work: vec![],
            tones: vec![],
            hits: vec![],
            start: 0,
            live: false,
            fft,
        }
    }

    fn reset(&mut self) {
        self.live = false;
    }

    fn done(&self) -> i64 {
        self.start + self.hits.len() as i64 / 2
    }

    fn cover(&mut self, from: i64, to: i64, input: &mut dyn Input) {
        let (n, hop) = (self.fft.n as i64, self.hop as i64);
        if !self.live || from < self.start || from > self.done() + 8 * n {
            self.frame = (from - n / 2).div_euclid(hop);
            self.start = self.frame * hop - n / 2;
            self.seen = self.frame - SIDE;
            self.tones.clear();
            self.tones.resize(n as usize * 2, 0.0);
            self.hits.clear();
            self.live = true;
        }
        while self.done() < to {
            while self.seen <= self.frame + SIDE {
                let slot = self.seen.rem_euclid(SPAN as i64) as usize;
                let x = input.view(self.seen * hop - n / 2, n as usize);
                self.fft.forward(x, &mut self.specs[slot]);
                let s = &self.specs[slot];
                for ((l, a), b) in self.levels[slot].iter_mut().zip(&s[0]).zip(&s[1]) {
                    *l = a.norm_sqr() + b.norm_sqr();
                }
                self.seen += 1;
            }
            let slot = self.frame.rem_euclid(SPAN as i64) as usize;
            self.medians(slot);
            let spec = &mut self.specs[slot];
            for s in spec.iter_mut() {
                for ((c, o), a) in s.iter_mut().zip(&self.over).zip(&self.across) {
                    // Powers, so this is a Wiener mask of the squared kind.
                    let (o, a) = (o * o, a * a);
                    *c *= (o + 1e-30) / (o + a + 2e-30);
                }
            }
            let at = self.hits.len();
            let tail = self.tones.len() - n as usize * 2;
            debug_assert_eq!(at, tail);
            self.fft.inverse(spec, 0.5, &mut self.tones[tail..]);
            let x = input.view(self.frame * hop - n / 2, hop as usize);
            self.hits.extend(x.iter().zip(&self.tones[tail..]).map(|(x, t)| x - t));
            self.tones.resize(self.tones.len() + hop as usize * 2, 0.0);
            self.frame += 1;
        }
        if from - self.start > TAPE_KEEP * 2 {
            let drop = from - self.start - TAPE_KEEP;
            self.tones.drain(..drop as usize * 2);
            self.hits.drain(..drop as usize * 2);
            self.start += drop;
        }
    }

    fn medians(&mut self, slot: usize) {
        let bands = self.over.len();
        // Compare and swap whole rows, which the compiler turns into vector code.
        let w = &mut self.work;
        w.clear();
        for l in &self.levels {
            w.extend_from_slice(l);
        }
        sort_rows(w, bands);
        self.over.copy_from_slice(&w[SIDE as usize * bands..(SIDE as usize + 1) * bands]);
        w.clear();
        let l = &self.levels[slot];
        for k in 0..SPAN {
            let shift = k as i64 - SIDE;
            w.extend((0..bands as i64).map(|b| l[(b + shift).clamp(0, bands as i64 - 1) as usize]));
        }
        sort_rows(w, bands);
        self.across.copy_from_slice(&w[SIDE as usize * bands..(SIDE as usize + 1) * bands]);
    }
}

/// Sorts [`SPAN`] rows against each other, column by column (Batcher's odd-even merge sort).
fn sort_rows(w: &mut [f32], bands: usize) {
    let n = SPAN;
    let mut p = 1;
    while p < n {
        let mut k = p;
        while k >= 1 {
            let mut j = k % p;
            while j + k < n {
                for i in 0..k.min(n - j - k) {
                    if (i + j) / (p * 2) == (i + j + k) / (p * 2) {
                        let (a, b) = w.split_at_mut((i + j + k) * bands);
                        let a = &mut a[(i + j) * bands..(i + j + 1) * bands];
                        for (x, y) in a.iter_mut().zip(&mut b[..bands]) {
                            let (lo, hi) = (if *x < *y { *x } else { *y }, if *x < *y { *y } else { *x });
                            *x = lo;
                            *y = hi;
                        }
                    }
                }
                j += k * 2;
            }
            k /= 2;
        }
        p *= 2;
    }
}

struct Part<'a, 'b> {
    split: &'a mut Split,
    tape: &'a mut Tape,
    read: Read<'b>,
    hits: bool,
}

impl Input for Part<'_, '_> {
    fn view(&mut self, from: i64, frames: usize) -> &[f32] {
        self.split.cover(from, from + frames as i64, &mut Whole { tape: self.tape, read: self.read });
        let i = (from - self.split.start) as usize * 2;
        let v = if self.hits { &self.split.hits } else { &self.split.tones };
        &v[i..i + frames * 2]
    }
}

/// Phase-locked vocoder. Phases follow from two input spectra exactly one output hop apart, so nothing is unwrapped,
/// and both channels turn together, which keeps the stereo picture.
struct Vocoder {
    fft: Transform,
    hop: i64,
    steer: i64,
    /// Frame of the next step.
    frame: i64,
    live: bool,
    at: i64,
    turn: Vec<C32>,
    next: Vec<C32>,
    now: [Vec<C32>; 2],
    past: [Vec<C32>; 2],
    back: [Vec<C32>; 2],
    level: Vec<f32>,
    peaks: Vec<usize>,
    ready: Vec<f32>,
    start: i64,
}

/// Every so many frames all phases return to those of the input. The last ones before that steer towards it.
const HOME: i64 = 144;
const STEER: i64 = 28;
const STEER_LIVE: i64 = 12;

impl Vocoder {
    fn new(rate: u32, steer: i64) -> Self {
        let n = window_near(rate, 85.0);
        let fft = Transform::new(n, hann(n));
        let b = fft.bands();
        let spec = || [vec![C32::default(); b], vec![C32::default(); b]];
        Vocoder {
            hop: n as i64 / 4,
            steer,
            frame: 0,
            live: false,
            at: 0,
            turn: vec![C32::new(1.0, 0.0); b],
            next: vec![C32::new(1.0, 0.0); b],
            now: spec(),
            past: spec(),
            back: spec(),
            level: vec![0.0; b],
            peaks: Vec::with_capacity(b / 2),
            ready: vec![],
            start: 0,
            fft,
        }
    }

    fn reset(&mut self) {
        self.live = false;
    }

    fn render(&mut self, t: i64, out: &mut [f32], time: &Time, input: &mut dyn Input) {
        let n = self.fft.n as i64;
        let frames = out.len() as i64 / 2;
        if !self.live || t < self.start || t > self.frame * self.hop + HOME * self.hop / 2 {
            self.frame = (t - n / 2).div_euclid(self.hop).div_euclid(HOME) * HOME;
            self.start = self.frame * self.hop - n / 2;
            self.ready.clear();
            self.ready.resize(n as usize * 2, 0.0);
            self.live = true;
        }
        while self.frame * self.hop - n / 2 < t + frames {
            self.step(t, time, input);
        }
        let i = (t - self.start) as usize * 2;
        out.copy_from_slice(&self.ready[i..i + out.len()]);
        if t - self.start > n {
            let drop = t - self.start;
            self.ready.drain(..drop as usize * 2);
            self.start += drop;
        }
    }

    fn step(&mut self, wanted: i64, time: &Time, input: &mut dyn Input) {
        let (n, hop) = (self.fft.n as i64, self.hop);
        let m = self.frame;
        let place = |m: i64| time.at((m * hop) as f64).0.round() as i64;
        let a = place(m);
        self.fft.forward(input.view(a - n / 2, n as usize), &mut self.now);
        if m.rem_euclid(HOME) == 0 {
            self.turn.fill(C32::new(1.0, 0.0));
        } else {
            if a - hop == self.at {
                for ch in 0..2 {
                    self.back[ch].copy_from_slice(&self.past[ch]);
                }
            } else {
                self.fft.forward(input.view(a - hop - n / 2, n as usize), &mut self.back);
            }
            let left = HOME - m.rem_euclid(HOME);
            // Samples by which output and input still drift apart before the next known state.
            let steer = (left <= self.steer).then(|| (left, (left * hop - (place(m + left) - a)) as f64));
            self.lock(steer);
        }
        if m * hop + n / 2 > wanted {
            for s in &mut self.now {
                for (c, t) in s.iter_mut().zip(&self.turn) {
                    *c *= t;
                }
            }
            // Keep the untouched spectrum for the next step before the inverse uses it up.
            for ch in 0..2 {
                for ((p, c), t) in self.past[ch].iter_mut().zip(&self.now[ch]).zip(&self.turn) {
                    *p = c * t.conj();
                }
            }
            let i = (m * hop - n / 2 - self.start) as usize * 2;
            if self.ready.len() < i + n as usize * 2 {
                self.ready.resize(i + n as usize * 2, 0.0);
            }
            self.fft.inverse(&mut self.now, 1.0 / 1.5, &mut self.ready[i..i + n as usize * 2]);
        } else {
            std::mem::swap(&mut self.past, &mut self.now);
            let i = (m * hop - n / 2 - self.start) as usize * 2;
            if self.ready.len() < i + n as usize * 2 {
                self.ready.resize(i + n as usize * 2, 0.0);
            }
        }
        self.at = a;
        self.frame += 1;
    }

    fn lock(&mut self, steer: Option<(i64, f64)>) {
        let b = self.level.len();
        for ((l, x), y) in self.level.iter_mut().zip(&self.now[0]).zip(&self.now[1]) {
            *l = x.norm_sqr() + y.norm_sqr();
        }
        self.peaks.clear();
        let l = &self.level;
        for k in 2..b - 2 {
            if l[k] > l[k - 1] && l[k] >= l[k + 1] && l[k] > l[k - 2] && l[k] >= l[k + 2] {
                self.peaks.push(k);
            }
        }
        if self.peaks.is_empty() {
            return;
        }
        let unit = |c: C32| {
            let m = c.norm_sqr();
            if m > 1e-30 { c * (1.0 / m.sqrt()) } else { C32::new(1.0, 0.0) }
        };
        let mut from = 0;
        for i in 0..self.peaks.len() {
            let k = self.peaks[i];
            let cross = self.past[0][k] * self.back[0][k].conj() + self.past[1][k] * self.back[1][k].conj();
            let mut r = unit(self.turn[k] * unit(cross));
            if let Some((left, drift)) = steer {
                let p = self.now[0][k] * self.back[0][k].conj() + self.now[1][k] * self.back[1][k].conj();
                let tau = std::f64::consts::TAU;
                let phase = p.arg() as f64;
                let middle = k as f64 / self.fft.n as f64 * tau * self.hop as f64;
                let speed = (phase + tau * ((middle - phase) / tau).round()) / self.hop as f64;
                let miss = (r.arg() as f64 + speed * drift + std::f64::consts::PI).rem_euclid(tau) - std::f64::consts::PI;
                r *= C32::from_polar(1.0, (-miss / (left + 1) as f64) as f32);
            }
            let to = self.peaks.get(i + 1).map_or(b, |n| (k + n).div_ceil(2));
            self.next[from..to].fill(r);
            from = to;
        }
        std::mem::swap(&mut self.turn, &mut self.next);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Material {
    /// Measured again every few seconds.
    Auto,
    Voice,
    Music,
}

/// Streaming time stretcher for stereo sound.
pub struct Stretcher {
    rate: u32,
    material: Material,
    /// Seconds of output the engines may look around the current position.
    look: f64,
    steer: i64,
    tape: Tape,
    attacks: Attacks,
    voice: Matcher,
    hit_attacks: Attacks,
    hits: Matcher,
    music: Option<Box<(Split, Vocoder)>>,
    choices: Vec<(i64, bool)>,
    other: Vec<f32>,
    hit_buf: Vec<f32>,
    /// Straight pieces of the time map used by [`Stretcher::process`]: output, input and speed.
    knots: Vec<[f64; 3]>,
    at: i64,
}

/// Seconds over which the time map gives way around an attack.
const BLEND: f64 = 0.12;

impl Stretcher {
    pub fn new(rate: u32) -> Self {
        Self::of(rate, Material::Auto)
    }

    /// For a known kind of sound.
    pub(crate) fn of(rate: u32, material: Material) -> Self {
        Self::build(rate, material, 0.75, STEER, 240.0)
    }

    /// For sound that arrives as it plays: looks less far ahead and is told what it will hear.
    pub(crate) fn live(rate: u32, material: Material) -> Self {
        Self::build(rate, material, 0.32, STEER_LIVE, 130.0)
    }

    fn build(rate: u32, material: Material, look: f64, steer: i64, overlap: f64) -> Self {
        let rate = rate.max(8000);
        Stretcher {
            rate,
            material,
            look,
            steer,
            tape: Tape::default(),
            attacks: Attacks::new(rate, 8.0, 18.0),
            voice: Matcher::new(rate, 12.0, 8.0, overlap),
            hit_attacks: Attacks::new(rate, 4.0, 14.0),
            hits: Matcher::new(rate, 6.0, 4.0, overlap),
            music: None,
            choices: vec![],
            other: vec![],
            hit_buf: vec![],
            knots: vec![],
            at: 0,
        }
    }

    pub fn reset(&mut self) {
        self.tape.data.clear();
        self.attacks.clear();
        self.hit_attacks.clear();
        self.voice.reset();
        self.hits.reset();
        if let Some(m) = &mut self.music {
            m.0.reset();
            m.1.reset();
        }
        self.choices.clear();
        self.knots.clear();
    }

    /// Fills `out` while reading input at `speed` times normal. `read(position, buffer)` gives input from a sample position.
    pub fn process(&mut self, position: f64, speed: f64, out: &mut [f32], read: &mut dyn FnMut(i64, &mut [f32])) {
        let speed = speed.clamp(0.0, 100.0);
        let now = self.at as f64;
        match self.knots.last().copied() {
            Some([n, p, s]) if (p + (now - n) * s - position).abs() < 1.5 => {
                if s != speed {
                    self.knots.push([now, position, speed]);
                    self.attacks.clear();
                    self.hit_attacks.clear();
                    if self.knots.len() > 64 {
                        self.knots.drain(..32);
                    }
                }
            }
            _ => {
                self.reset();
                self.at = 0;
                self.knots.push([0.0, position, speed]);
            }
        }
        let knots = std::mem::take(&mut self.knots);
        self.render(self.at, out, &|n| along(&knots, n), read);
        self.at += out.len() as i64 / 2;
        self.knots = knots;
    }

    /// Input samples a live stretcher may ask for beyond the current position, when it plays at `speed`.
    pub(crate) fn ahead(rate: u32, speed: f64) -> usize {
        let around = (0.32 + BLEND + 0.05) * rate as f64 * speed;
        let own = window_near(rate, 43.0) as f64 * (1.0 + SIDE as f64 / 4.0 + 0.25) + window_near(rate, 85.0) as f64 * 0.75;
        (around + own) as usize + 4096
    }

    /// Output needed before the result no longer depends on where reading began.
    pub(crate) fn settle(rate: u32) -> usize {
        (rate as f64 * 3.3) as usize
    }

    /// Fills `out` from output position `t`. `map` turns output positions into input positions and never falls.
    pub(crate) fn render(&mut self, t: i64, out: &mut [f32], map: &dyn Fn(f64) -> f64, read: Read) {
        let cell = self.rate as i64 * 4;
        let fade = self.rate as i64 / 20;
        let mut done = 0;
        while done < out.len() {
            let n = t + done as i64 / 2;
            let k = n.div_euclid(cell);
            let into = n - k * cell;
            let left = (out.len() - done) / 2;
            let music = self.is_music(k, cell, map, read);
            let before = if into < fade { self.is_music(k - 1, cell, map, read) } else { music };
            let len = left.min((if into < fade { fade } else { cell } - into) as usize);
            let part = &mut out[done..done + len * 2];
            self.engine(music, n, part, map, read);
            if music != before {
                let mut other = std::mem::take(&mut self.other);
                other.clear();
                other.resize(len * 2, 0.0);
                self.engine(before, n, &mut other, map, read);
                for (i, (f, o)) in part.chunks_exact_mut(2).zip(other.chunks_exact(2)).enumerate() {
                    let (a, b) = join((into as f32 + i as f32) / fade as f32, 0.5);
                    f[0] = o[0] * a + f[0] * b;
                    f[1] = o[1] * a + f[1] * b;
                }
                self.other = other;
            }
            done += len * 2;
        }
    }

    fn is_music(&mut self, k: i64, cell: i64, map: &dyn Fn(f64) -> f64, read: Read) -> bool {
        match self.material {
            Material::Voice => return false,
            Material::Music => return true,
            Material::Auto => {}
        }
        if let Some(c) = self.choices.iter().find(|c| c.0 == k) {
            return c.1;
        }
        let middle = map((k as f64 + 0.5) * cell as f64).round() as i64;
        let len = self.rate as usize * 7 / 2;
        let mut x = vec![0.0; len * 2];
        read(middle - len as i64 / 2, &mut x);
        let music = is_polyphonic(&x, self.rate);
        if self.choices.len() > 16 {
            self.choices.remove(0);
        }
        self.choices.push((k, music));
        music
    }

    fn engine(&mut self, music: bool, t: i64, out: &mut [f32], map: &dyn Fn(f64) -> f64, read: Read) {
        let blend = self.rate as f64 * BLEND;
        let frames = out.len() as f64 / 2.0;
        // Everything the engines may ask about lies within this distance of the block.
        let reach = self.rate as f64 * self.look + blend;
        let near = t as f64;
        if !music {
            let behind = if self.voice.line.is_none() || self.voice.start > t { self.voice.segment as f64 * 1.3 } else { 0.0 };
            self.attacks.cover(map(near - reach - behind), map(near + frames + reach), map, near, &mut Whole { tape: &mut self.tape, read });
            let time = Time { map, attacks: &self.attacks, blend };
            self.voice.render(t, out, &time, &mut Whole { tape: &mut self.tape, read });
            return;
        }
        let (rate, steer) = (self.rate, self.steer);
        let m = self.music.get_or_insert_with(|| Box::new((Split::new(rate), Vocoder::new(rate, steer))));
        let cold = !m.1.live || m.1.start > t || self.hits.line.is_none();
        let behind = if cold { (HOME * m.1.hop) as f64 * 1.1 } else { 0.0 };
        self.hit_attacks.cover(map(near - reach - behind), map(near + frames + reach), map, near, &mut Whole { tape: &mut self.tape, read });
        let time = Time { map, attacks: &self.hit_attacks, blend };
        m.1.render(t, out, &time, &mut Part { split: &mut m.0, tape: &mut self.tape, read, hits: false });
        self.hit_buf.clear();
        self.hit_buf.resize(out.len(), 0.0);
        self.hits.render(t, &mut self.hit_buf, &time, &mut Part { split: &mut m.0, tape: &mut self.tape, read, hits: true });
        for (o, h) in out.iter_mut().zip(&self.hit_buf) {
            *o += h;
        }
    }
}

/// Position on a chain of straight pieces.
pub(crate) fn along(knots: &[[f64; 3]], n: f64) -> f64 {
    let i = knots.partition_point(|k| k[0] <= n).max(1) - 1;
    knots[i][1] + (n - knots[i][0]) * knots[i][2]
}

/// How much the pattern of overtones stays the same over an eighth and a quarter of a second, 0 to 2.
/// Held notes keep it, while the pitch of a voice glides all the time.
fn sameness(stereo: &[f32], rate: u32) -> f32 {
    let thin = (rate as usize / 16000).max(1);
    let mut x: Vec<f32> = stereo.chunks_exact(2).flat_map(|f| [(f[0] + f[1]) * 0.5; 2]).collect();
    for q in crate::dsp::BUTTER4 {
        Biquad::with(Coefs::lowpass(rate as f64 / thin as f64 * 0.4, q, rate as f64)).run(&mut x);
    }
    let v: Vec<f32> = x.chunks_exact(2 * thin).flat_map(|f| [f[0], f[0]]).collect();
    let rate = rate as usize / thin;
    let n = window_near(rate as u32, 128.0);
    let mut fft = Transform::new(n, hann(n));
    let band = |hz: usize| hz * n / rate;
    let (lo, hi) = (band(150), band(4000));
    let mut spec = [vec![C32::default(); fft.bands()], vec![C32::default(); fft.bands()]];
    let mut frames: Vec<Vec<f32>> = vec![];
    for at in (0..(v.len() / 2).saturating_sub(n)).step_by(n / 4) {
        fft.forward(&v[at * 2..(at + n) * 2], &mut spec);
        frames.push(spec[0][lo..hi].iter().map(|c| c.norm()).collect());
    }
    let top = frames.iter().flatten().fold(0f32, |a, b| a.max(*b));
    let power: Vec<f32> = frames.iter().map(|f| f.iter().map(|x| x * x).sum()).collect();
    let loud = power.iter().fold(0f32, |a, b| a.max(*b)) * 1e-3;
    if top < 1e-5 * n as f32 {
        return 0.0;
    }
    // What stands out from the neighbourhood of each band.
    let side = 12;
    for f in &mut frames {
        f.iter_mut().for_each(|x| *x = (*x + top * 1e-4).ln());
        let copy = f.clone();
        for (k, x) in f.iter_mut().enumerate() {
            let near = &copy[k.saturating_sub(side)..(k + side + 1).min(copy.len())];
            *x = (*x - near.iter().sum::<f32>() / near.len() as f32).max(0.0);
        }
    }
    [4, 8]
        .into_iter()
        .map(|lag| {
            let mut all: Vec<f32> =
                (lag..frames.len()).filter(|i| power[*i] > loud && power[i - lag] > loud).map(|i| likeness(&frames[i], &frames[i - lag])).collect();
            all.sort_by(f32::total_cmp);
            if all.len() < 4 { 0.0 } else { all[all.len() / 2] }
        })
        .sum()
}

/// Whether the sound is made of held notes, as most music is, rather than speech or bare drums.
pub(crate) fn is_polyphonic(stereo: &[f32], rate: u32) -> bool {
    sameness(stereo, rate) > 0.93
}

/// Shifts pitch by semitones at the same length.
pub fn pitch_shift(stereo: &[f32], rate: u32, semitones: f64) -> Vec<f32> {
    let ratio = 2f64.powf(semitones / 12.0);
    if semitones == 0.0 || stereo.len() < 2 {
        return stereo.to_vec();
    }
    let mut out = vec![0.0; stereo.len()];
    let mut s = Stretcher::new(rate);
    let mut work = vec![];
    let mut read = |start: i64, buf: &mut [f32]| resample(start as f64 * ratio, ratio, buf, &mut work, &mut |from, part| copy_from(stereo, from, part));
    for (i, block) in out.chunks_mut(8192).enumerate() {
        s.render(i as i64 * 4096, block, &|n| n / ratio, &mut read);
    }
    out
}

/// Copies from a buffer, with silence outside it.
pub(crate) fn copy_from(stereo: &[f32], from: i64, out: &mut [f32]) {
    out.fill(0.0);
    let len = stereo.len() as i64 / 2;
    let (a, b) = (from.max(0), (from + out.len() as i64 / 2).min(len));
    if b > a {
        out[(a - from) as usize * 2..(b - from) as usize * 2].copy_from_slice(&stereo[a as usize * 2..b as usize * 2]);
    }
}

/// Reads at a steady step between samples, starting at `at`. `work` is reused between calls.
pub(crate) fn resample(at: f64, step: f64, out: &mut [f32], work: &mut Vec<f32>, read: Read) {
    let frames = out.len() / 2;
    let pad = reach(step);
    let from = at.floor() as i64 - pad;
    let to = (at + step * frames as f64).ceil() as i64 + pad;
    work.clear();
    work.resize((to - from) as usize * 2, 0.0);
    read(from, work);
    for (i, f) in out.chunks_exact_mut(2).enumerate() {
        f.copy_from_slice(&read_between(work, from, at + i as f64 * step, step));
    }
}

#[cfg(test)]
mod tests;
