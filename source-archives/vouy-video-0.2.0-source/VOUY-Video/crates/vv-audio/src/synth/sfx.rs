//! Sound effect recipes. Every one is layered from noise, sines and resonances, then given a space and a level.

use super::SoundRecipe;
use super::dsp::*;

const fn r(id: &'static str, name: &'static str, category: &'static str, seconds: f64, hit: f64) -> SoundRecipe {
    SoundRecipe { id, name, category, seconds, hit }
}

pub static SOUNDS: &[SoundRecipe] = &[
    r("whoosh-soft", "Soft whoosh", "Whoosh", 0.9, 0.42),
    r("whoosh-fast", "Fast whoosh", "Whoosh", 0.5, 0.2),
    r("whoosh-deep", "Deep whoosh", "Whoosh", 1.5, 0.72),
    r("whoosh-reverse", "Reverse whoosh", "Whoosh", 1.2, 1.12),
    r("whoosh-cinematic", "Cinematic whoosh", "Whoosh", 2.4, 1.0),
    r("whoosh-whip", "Whip", "Whoosh", 0.36, 0.15),
    r("whoosh-flyby", "Fly-by", "Whoosh", 1.7, 0.8),
    r("whoosh-sparkle", "Sparkle whoosh", "Whoosh", 1.6, 0.6),
    r("whoosh-fire", "Fire whoosh", "Whoosh", 1.5, 0.45),
    r("whoosh-double", "Double whoosh", "Whoosh", 0.9, 0.24),
    r("swish-light", "Light swish", "Whoosh", 0.28, 0.12),
    r("whoosh-air", "Air pass", "Whoosh", 1.1, 0.5),
    r("impact-cinematic", "Cinematic impact", "Impact", 3.6, 0.015),
    r("impact-deep", "Deep impact", "Impact", 2.6, 0.015),
    r("impact-metal", "Metal impact", "Impact", 3.2, 0.01),
    r("impact-glass", "Glass break", "Impact", 1.8, 0.01),
    r("impact-wood", "Wood hit", "Impact", 0.7, 0.005),
    r("impact-stone", "Stone and rubble", "Impact", 1.9, 0.01),
    r("hit-punch", "Punch hit", "Impact", 0.6, 0.01),
    r("hit-trailer", "Trailer hit", "Impact", 4.5, 0.02),
    r("hit-reverse", "Reverse hit", "Impact", 2.0, 1.94),
    r("hit-door", "Door slam", "Impact", 1.4, 0.01),
    r("boom-distant", "Distant boom", "Impact", 4.0, 0.2),
    r("boom-low", "Low boom", "Impact", 2.2, 0.01),
    r("sub-drop", "Sub drop", "Impact", 2.6, 0.02),
    r("thunder", "Thunder", "Impact", 6.0, 0.7),
    r("braam-classic", "Braam", "Impact", 4.2, 0.12),
    r("braam-dark", "Dark braam", "Impact", 5.0, 0.18),
    r("braam-bright", "Bright braam", "Impact", 3.2, 0.08),
    r("riser-noise", "Noise riser", "Riser", 4.0, 3.94),
    r("riser-synth", "Synth riser", "Riser", 4.0, 3.94),
    r("riser-tension", "Tension riser", "Riser", 6.0, 5.94),
    r("riser-pulse", "Pulse riser", "Riser", 4.0, 3.94),
    r("riser-endless", "Endless riser", "Riser", 8.0, 7.9),
    r("riser-cymbal", "Reverse cymbal", "Riser", 2.6, 2.54),
    r("downer-synth", "Synth downer", "Riser", 2.6, 0.03),
    r("downer-power", "Power down", "Riser", 2.0, 0.02),
    r("glitch-burst", "Glitch burst", "Texture", 0.7, 0.02),
    r("glitch-stutter", "Glitch stutter", "Texture", 1.0, 0.02),
    r("glitch-short", "Short glitch", "Texture", 0.3, 0.01),
    r("data-stream", "Data stream", "Texture", 2.4, 0.0),
    r("data-readout", "Data readout", "Texture", 1.2, 0.0),
    r("scan", "Scan", "Texture", 1.6, 0.8),
    r("static-tv", "TV static", "Texture", 2.0, 0.0),
    r("static-radio", "Radio tuning", "Texture", 2.6, 0.0),
    r("signal-lost", "Signal lost", "Texture", 1.3, 0.05),
    r("vinyl-crackle", "Vinyl crackle", "Texture", 8.0, 0.0),
    r("tape-stop", "Tape stop", "Texture", 1.3, 0.0),
    r("tape-rewind", "Tape rewind", "Texture", 1.6, 0.0),
    r("film-projector", "Film projector", "Texture", 6.0, 0.0),
    r("click-soft", "Soft click", "Interface", 0.12, 0.002),
    r("click-sharp", "Sharp click", "Interface", 0.1, 0.002),
    r("toggle", "Toggle", "Interface", 0.16, 0.002),
    r("hover", "Hover", "Interface", 0.14, 0.01),
    r("pop-soft", "Soft pop", "Interface", 0.22, 0.01),
    r("pop-bubble", "Bubble pop", "Interface", 0.28, 0.03),
    r("tick", "Tick", "Interface", 0.09, 0.002),
    r("key-press", "Key press", "Interface", 0.16, 0.004),
    r("typing", "Typing", "Interface", 2.4, 0.0),
    r("notification-bell", "Bell notification", "Interface", 1.8, 0.005),
    r("notification-soft", "Soft notification", "Interface", 1.2, 0.01),
    r("success", "Success", "Interface", 1.5, 0.28),
    r("error", "Error", "Interface", 0.6, 0.01),
    r("message-sent", "Message sent", "Interface", 0.5, 0.18),
    r("camera-shutter", "Camera shutter", "Interface", 0.4, 0.01),
    r("wind", "Wind", "Ambience", 12.0, 0.0),
    r("wind-cold", "Howling wind", "Ambience", 12.0, 0.0),
    r("rain", "Rain", "Ambience", 12.0, 0.0),
    r("rain-window", "Rain on a window", "Ambience", 12.0, 0.0),
    r("sea", "Sea waves", "Ambience", 16.0, 0.0),
    r("room-tone", "Room tone", "Ambience", 12.0, 0.0),
    r("city", "City hum", "Ambience", 14.0, 0.0),
    r("forest", "Forest", "Ambience", 14.0, 0.0),
    r("night", "Night", "Ambience", 12.0, 0.0),
    r("fire", "Fire", "Ambience", 12.0, 0.0),
    r("space", "Deep space", "Ambience", 16.0, 0.0),
    r("underwater", "Underwater", "Ambience", 12.0, 0.0),
    r("drone-dark", "Dark drone", "Drone", 12.0, 0.0),
    r("drone-warm", "Warm drone", "Drone", 12.0, 0.0),
    r("drone-tension", "Tense drone", "Drone", 12.0, 0.0),
    r("drone-air", "Airy drone", "Drone", 12.0, 0.0),
    r("drone-machine", "Machine drone", "Drone", 12.0, 0.0),
    r("heartbeat-slow", "Slow heartbeat", "Foley", 4.0, 0.02),
    r("heartbeat-fast", "Fast heartbeat", "Foley", 3.0, 0.02),
    r("cloth", "Cloth movement", "Foley", 0.8, 0.3),
    r("footsteps-wood", "Footsteps on wood", "Foley", 3.0, 0.02),
    r("footsteps-gravel", "Footsteps on gravel", "Foley", 3.0, 0.05),
    r("paper", "Page turn", "Foley", 0.8, 0.35),
    r("clock", "Clock ticking", "Foley", 4.0, 0.01),
    r("water-drop", "Water drop", "Foley", 1.6, 0.02),
];

/// Everything a recipe needs while it is made.
pub struct C {
    pub rate: u32,
    pub secs: f64,
    n: usize,
    /// Length against the usual length.
    k: f64,
    pub rng: Rng,
}

/// Rises to 1 at `peak` and falls to 0 at 1. Higher powers make sharper sides.
fn hump(x: f64, peak: f64, rise: f64, fall: f64) -> f64 {
    if x <= peak { (x / peak.max(1e-6)).clamp(0.0, 1.0).powf(rise) } else { ((1.0 - x) / (1.0 - peak).max(1e-6)).clamp(0.0, 1.0).powf(fall) }
}

/// 60 dB down after `t60` seconds. Holds at 1 before the start.
pub fn fall(t: f64, t60: f64) -> f64 {
    if t <= 0.0 { 1.0 } else { 10f64.powf(-3.0 * t / t60) }
}

/// Goes through points of x and value, with soft corners.
fn path(x: f64, pts: &[(f64, f64)]) -> f64 {
    let i = pts.partition_point(|p| p.0 <= x);
    if i == 0 {
        return pts[0].1;
    }
    if i == pts.len() {
        return pts[i - 1].1;
    }
    let (a, b) = (pts[i - 1], pts[i]);
    lerp(a.1, b.1, smooth((x - a.0) / (b.0 - a.0)))
}

/// Like [`path`], for frequencies.
fn freqs(x: f64, pts: &[(f64, f64)]) -> f64 {
    let logs: Vec<(f64, f64)> = pts.iter().map(|p| (p.0, p.1.ln())).collect();
    path(x, &logs).exp()
}

impl C {
    pub fn new(rate: u32, secs: f64, rng: Rng) -> Self {
        C { rate, secs, n: ((secs * rate as f64).round() as usize).max(1), k: 1.0, rng }
    }

    pub fn zero(&self) -> Buf {
        silence(self.n)
    }

    pub fn frames(&self, s: f64) -> usize {
        (s * self.rate as f64) as usize
    }

    pub fn pink(&mut self, secs: f64) -> Buf {
        let n = self.frames(secs).max(1);
        wide(|r| pink(n, r), &mut self.rng)
    }

    pub fn white(&mut self, secs: f64) -> Buf {
        let n = self.frames(secs).max(1);
        let mut b = wide(|r| white(n, r), &mut self.rng);
        b.iter_mut().for_each(|x| *x = [x[0] * 0.5, x[1] * 0.5]);
        b
    }

    /// Noise through a moving band. Times run from 0 to 1.
    fn air(&mut self, f: impl Fn(f64) -> f64, q: f64, amp: impl Fn(f64) -> f64) -> Buf {
        let (secs, rate) = (self.secs, self.rate);
        let mut b = self.pink(secs);
        // Twice, so the band is narrow enough for the movement to be heard.
        sweep(&mut b, rate, Mode::Band, |t| (f(t / secs), q));
        sweep(&mut b, rate, Mode::Band, |t| (f(t / secs), q));
        gain(&mut b, |t| amp(t / secs) * (1.0 + q).sqrt() * 2.8, rate);
        b
    }

    /// An oscillator with moving pitch and level, in seconds. Returns mono on both sides.
    pub fn osc(&mut self, secs: f64, wave: Option<&Wave>, f: impl Fn(f64) -> f64, amp: impl Fn(f64) -> f64) -> Buf {
        let n = self.frames(secs).min(self.n * 2);
        let sr = self.rate as f64;
        let mut ph = if wave.is_some() { self.rng.f() } else { 0.0 };
        let mut out = silence(n);
        let mut g0 = amp(0.0);
        for (i, part) in out.chunks_mut(16).enumerate() {
            let t = (i * 16) as f64 / sr;
            let step = f(t).clamp(1.0, sr * 0.45) / sr;
            let g1 = amp(t + 16.0 / sr);
            let table = wave.map(|w| w.level(step));
            for (j, o) in part.iter_mut().enumerate() {
                let v = match table {
                    Some(t) => look(t, ph),
                    None => (ph * std::f64::consts::TAU).sin() as f32,
                };
                ph += step;
                ph -= ph.floor();
                let g = lerp(g0, g1, j as f64 / 16.0) as f32;
                *o = [v * g, v * g];
            }
            g0 = g1;
        }
        out
    }

    /// Struck resonances.
    pub fn ring(&mut self, secs: f64, base: f64, ratios: &[f64], t60: f64, spread: f64, tilt: f64) -> Buf {
        let mut b = silence(self.frames(secs).min(self.n));
        let mut list = vec![];
        for (i, q) in ratios.iter().enumerate() {
            let f = base * q * (1.0 + self.rng.bi() * 0.012);
            let a = (1.0 + i as f64).powf(-tilt) * self.rng.range(0.6, 1.0);
            let t = t60 / (1.0 + i as f64 * 0.22) * self.rng.range(0.7, 1.2);
            list.push(Mode1 { freq: f, amp: a, t60: t, pan: self.rng.bi() * spread });
            list.push(Mode1 { freq: f * (1.0 + self.rng.range(0.0008, 0.004)), amp: a * 0.6, t60: t * 0.8, pan: self.rng.bi() * spread });
        }
        modes(&mut b, self.rate, &list, 0.0004, &mut self.rng);
        b
    }

    /// A short burst of noise in a band, for the first moment of a hit.
    pub fn snap(&mut self, freq: f64, q: f64, t60: f64, amp: f64) -> Buf {
        let mut b = self.white((t60 * 1.4).max(0.01));
        let rate = self.rate;
        band_pass(&mut b, rate, freq, q);
        gain(&mut b, |t| amp * (1.0 + q).sqrt() * 2.0 * fall(t, t60) * smooth(t / 0.0006), rate);
        b
    }

    /// Low thud whose pitch drops.
    pub fn thud(&mut self, from: f64, to: f64, drop: f64, t60: f64, amp: f64) -> Buf {
        self.osc(t60 * 1.3, None, move |t| to + (from - to) * (-t / drop).exp(), move |t| amp * fall(t, t60) * smooth(t / 0.002))
    }

    fn rub(&mut self, rate_per_second: f64, mut one: impl FnMut(&mut C, f64) -> (Buf, f64)) -> Buf {
        let mut out = self.zero();
        let mut t = self.rng.f() / rate_per_second;
        while t < self.secs {
            let (g, amp) = one(self, t);
            mix_at(&mut out, &g, self.frames(t) as i64, amp as f32);
            t += -(1.0 - self.rng.f()).max(1e-4).ln() / rate_per_second;
        }
        out
    }

    /// Very short clicks through different resonances, like sparks, dust or dry leaves.
    fn crackle(&mut self, per_second: f64, low: f64, high: f64, loud: f64) -> Buf {
        let mut out = self.zero();
        let sr = self.rate as f64;
        let mut t = 0.0;
        loop {
            t += -(1.0 - self.rng.f()).max(1e-5).ln() / per_second;
            let at = (t * sr) as usize;
            if at >= self.n {
                return out;
            }
            let f = glide(low, high, self.rng.f());
            let amp = loud * self.rng.f().powi(4) + 0.03 * loud;
            let life = self.rng.range(0.6, 2.6) / f;
            let p = self.rng.bi();
            let len = ((life * 7.0 * sr) as usize).clamp(12, self.n - at + 12).min(self.n - at);
            let step = std::f64::consts::TAU * f / sr;
            for (i, o) in out[at..at + len].iter_mut().enumerate() {
                let v = ((i as f64 * step).sin() * (-(i as f64) / (life * sr)).exp() * amp) as f32;
                o[0] += v * (1.0 - p.max(0.0)) as f32;
                o[1] += v * (1.0 + p.min(0.0)) as f32;
            }
        }
    }
}

/// Adds layers together.
macro_rules! layer {
    ($out:expr, $src:expr, $at:expr, $g:expr) => {{
        let b = &$src;
        mix_at(&mut $out, b, $at as i64, $g as f32);
    }};
}

const METAL: [f64; 14] = [1.0, 1.47, 2.09, 2.56, 3.14, 3.88, 4.61, 5.43, 6.21, 7.34, 8.17, 9.62, 11.3, 13.1];
const PLATE: [f64; 12] = [1.0, 2.76, 5.40, 8.93, 13.34, 18.64, 1.52, 3.61, 6.8, 10.2, 15.7, 4.44];

pub fn make(recipe: &SoundRecipe, seconds: Option<f64>, rate: u32, seed: u64) -> Buf {
    let shortest = (recipe.seconds * 0.25).clamp(0.05, 1.0);
    let secs = seconds.filter(|s| s.is_finite()).unwrap_or(recipe.seconds).clamp(shortest, 600.0);
    let n = (secs * rate as f64).round() as usize;
    let salt = recipe.id.bytes().fold(7u64, |h, b| h.wrapping_mul(131).wrapping_add(b as u64));
    let mut c = C { rate, secs, n, k: secs / recipe.seconds, rng: Rng::new(seed ^ salt.wrapping_mul(0x9E37_79B9)) };
    let (mut b, tail) = shape(&mut c, recipe.id);
    b.resize(n, [0.0; 2]);
    // The meter reads any offset, so take it out before setting the level.
    high_pass_soft(&mut b, rate, 22.0);
    fade_edges(
        &mut b,
        rate,
        match recipe.category {
            "Ambience" | "Drone" => 0.15,
            _ if recipe.hit < 0.03 => 0.0002,
            _ => 0.004,
        },
        tail.min(secs * 0.4),
    );
    let p = peak(&b);
    if p > 0.0 {
        let g = db(-3.0) / p;
        b.iter_mut().for_each(|x| *x = [x[0] * g, x[1] * g]);
    }
    b
}

/// The raw sound and the length of its closing fade.
fn shape(c: &mut C, id: &str) -> (Buf, f64) {
    let (rate, secs, k) = (c.rate, c.secs, c.k);
    let v = c.rng.range(0.9, 1.12);
    let side = if c.rng.chance(0.5) { 1.0 } else { -1.0 };
    let seed = c.rng.next();
    match id {
        "whoosh-soft" => {
            let p = 0.47;
            let mut b = c.air(|x| freqs(x, &[(0.0, 260.0 * v), (p, 1250.0 * v), (1.0, 380.0 * v)]), 0.9, |x| hump(x, p, 2.2, 2.4));
            layer!(b, c.air(|x| freqs(x, &[(0.0, 2600.0), (p, 6800.0 * v), (1.0, 3000.0)]), 0.7, |x| 0.32 * hump(x, p + 0.03, 3.0, 3.2)), 0, 1.0);
            layer!(b, c.air(|x| 150.0 + 90.0 * hump(x, p, 1.0, 1.0), 1.2, |x| 0.5 * hump(x, p, 2.0, 2.0)), 0, 1.0);
            pan(&mut b, |t| side * lerp(-0.55, 0.55, smooth(t / secs)), rate);
            add_reverb(&mut b, rate, Space::ROOM, 0.18, seed);
            (b, 0.05)
        }
        "whoosh-fast" => {
            let p = 0.4;
            let mut b = c.air(|x| freqs(x, &[(0.0, 500.0 * v), (p, 3300.0 * v), (1.0, 700.0)]), 1.1, |x| hump(x, p, 2.8, 2.6));
            layer!(b, c.air(|x| freqs(x, &[(0.0, 3500.0), (p, 9000.0), (1.0, 4000.0)]), 0.8, |x| 0.45 * hump(x, p, 4.0, 4.0)), 0, 1.0);
            layer!(b, c.air(|x| freqs(x, &[(0.0, 120.0), (p, 340.0), (1.0, 130.0)]), 1.4, |x| 0.7 * hump(x, p, 2.0, 2.4)), 0, 1.0);
            saturate(&mut b, rate, 1.6, 0.0);
            pan(&mut b, |t| side * lerp(-0.7, 0.7, smooth(t / secs)), rate);
            add_reverb(&mut b, rate, Space::ROOM, 0.22, seed);
            (b, 0.04)
        }
        "whoosh-deep" => {
            let p = 0.48;
            let flutter = Drift::new(&mut c.rng);
            let mut b = c.air(
                |x| freqs(x, &[(0.0, 75.0 * v), (p, 390.0 * v), (1.0, 90.0)]),
                0.9,
                |x| hump(x, p, 1.9, 1.8) * (1.0 + 0.35 * flutter.at(x * secs * 17.0)),
            );
            layer!(b, c.air(|x| freqs(x, &[(0.0, 300.0), (p, 1500.0 * v), (1.0, 260.0)]), 0.8, |x| 0.3 * hump(x, p, 3.0, 3.0)), 0, 1.0);
            layer!(b, c.osc(secs, None, |t| freqs(t / secs, &[(0.0, 38.0), (p, 66.0 * v), (1.0, 34.0)]), |t| 0.24 * hump(t / secs, p, 1.6, 1.7)), 0, 1.0);
            saturate(&mut b, rate, 1.9, 0.08);
            pan(&mut b, |t| side * lerp(-0.4, 0.4, smooth(t / secs)), rate);
            mono_lows(&mut b, rate, 120.0);
            add_reverb(&mut b, rate, Space::HALL, 0.22, seed);
            (b, 0.15)
        }
        "whoosh-reverse" => {
            let p = 0.935;
            let mut b = c.air(
                |x| freqs(x, &[(0.0, 220.0 * v), (0.6, 900.0), (p, 4600.0 * v)]),
                0.8,
                |x| if x < p { (4.6 * (x / p - 1.0)).exp() * smooth(x / 0.1) } else { smooth((1.0 - x) / (1.0 - p)).powi(3) },
            );
            layer!(
                b,
                c.air(
                    |x| freqs(x, &[(0.0, 90.0), (p, 300.0)]),
                    1.0,
                    |x| 0.8 * if x < p { (3.4 * (x / p - 1.0)).exp() * smooth(x / 0.1) } else { smooth((1.0 - x) / (1.0 - p)).powi(3) }
                ),
                0,
                1.0
            );
            width(&mut b, 1.3);
            (b, 0.01)
        }
        "whoosh-cinematic" => {
            let p = 0.42;
            let fl = Drift::new(&mut c.rng);
            let mut b =
                c.air(|x| freqs(x, &[(0.0, 140.0), (p, 820.0 * v), (1.0, 150.0)]), 0.8, |x| hump(x, p, 2.6, 3.0) * (1.0 + 0.3 * fl.at(x * secs * 13.0)));
            layer!(b, c.air(|x| freqs(x, &[(0.0, 900.0), (p, 5200.0 * v), (1.0, 1200.0)]), 0.7, |x| 0.42 * hump(x, p, 4.0, 4.4)), 0, 1.0);
            layer!(
                b,
                c.osc(secs, Some(Wave::saw()), |t| freqs(t / secs, &[(0.0, 41.0), (p, 82.0 * v), (1.0, 36.0)]), |t| 0.16 * hump(t / secs, p, 2.0, 2.4)),
                0,
                1.0
            );
            layer!(b, c.osc(secs, None, |t| freqs(t / secs, &[(0.0, 36.0), (p, 58.0), (1.0, 30.0)]), |t| 0.2 * hump(t / secs, p + 0.02, 2.0, 2.0)), 0, 1.0);
            saturate(&mut b, rate, 2.0, 0.05);
            pan(&mut b, |t| side * lerp(-0.6, 0.6, smooth(t / secs)), rate);
            mono_lows(&mut b, rate, 130.0);
            add_reverb(&mut b, rate, Space::CATHEDRAL, 0.45, seed);
            (b, 0.4)
        }
        "whoosh-whip" => {
            let p = 0.42;
            let mut b = c.air(|x| freqs(x, &[(0.0, 700.0), (p, 5200.0 * v), (1.0, 1300.0)]), 1.6, |x| hump(x, p, 4.0, 5.0));
            layer!(b, c.snap(3800.0 * v, 0.8, 0.05, 0.5), c.frames(p * secs), 1.0);
            layer!(b, c.air(|x| freqs(x, &[(0.0, 180.0), (p, 620.0), (1.0, 200.0)]), 1.2, |x| 0.6 * hump(x, p, 3.0, 3.0)), 0, 1.0);
            saturate(&mut b, rate, 2.2, 0.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.3, seed);
            (b, 0.04)
        }
        "whoosh-flyby" => {
            let p = 0.47;
            // Distance to a passer-by sets the level, the highs and the pitch.
            let near = move |x: f64| 1.0 / (1.0 + ((x - p) * 7.5).powi(2));
            let shift = move |x: f64| 1.0 - 0.17 * ((x - p) * 9.0).tanh();
            let mut b = c.zero();
            for (m, a) in [(1.0, 0.3), (1.502, 0.2), (2.01, 0.14), (3.03, 0.08)] {
                layer!(b, c.osc(secs, Some(Wave::saw()), |t| 118.0 * v * m * shift(t / secs), |t| a * near(t / secs).powf(1.4)), 0, 1.0);
            }
            layer!(b, c.air(|x| 420.0 * shift(x) * (0.6 + 1.6 * near(x)), 0.8, |x| near(x).powf(1.5)), 0, 0.8);
            layer!(b, c.air(|x| 3000.0 * (0.5 + 1.4 * near(x)), 0.7, |x| 0.4 * near(x).powi(3)), 0, 1.0);
            sweep(&mut b, rate, Mode::Low, |t| (500.0 + 9000.0 * near(t / secs), 0.7));
            saturate(&mut b, rate, 1.8, 0.0);
            pan(&mut b, |t| side * ((t / secs - p) * 5.0).tanh() * 0.95, rate);
            gain(&mut b, |t| smooth(t / secs * 6.0) * smooth((1.0 - t / secs) * 5.0), rate);
            add_reverb(&mut b, rate, Space::HALL, 0.16, seed);
            (b, 0.2)
        }
        "whoosh-sparkle" => {
            let p = 0.36;
            let mut b = c.air(|x| freqs(x, &[(0.0, 700.0), (p, 4200.0 * v), (1.0, 2200.0)]), 0.8, |x| 0.6 * hump(x, p, 2.4, 3.2));
            let scale = [0.0, 2.0, 4.0, 7.0, 9.0];
            for i in 0..34 {
                let at = secs * (p * 0.5 + 0.55 * c.rng.f().powf(1.4));
                let note = 84.0 + scale[c.rng.below(5)] + 12.0 * c.rng.below(3) as f64;
                let g = 0.075 * c.rng.range(0.3, 1.0) * (1.0 - i as f64 / 60.0);
                let bell = c.ring(0.9 * k, midi(note) * v, &[1.0, 2.76, 5.4], 0.7 * k, 0.9, 1.1);
                layer!(b, bell, c.frames(at), g);
            }
            pan(&mut b, |t| side * 0.4 * (t / secs * 2.0 - 1.0), rate);
            add_reverb(&mut b, rate, Space::HALL, 0.55, seed);
            (b, 0.3)
        }
        "whoosh-fire" => {
            let p = 0.3;
            let fl = Drift::new(&mut c.rng);
            let mut b = c.air(
                |x| freqs(x, &[(0.0, 160.0), (p, 620.0 * v), (1.0, 130.0)]),
                0.6,
                |x| hump(x, p, 1.6, 2.2) * (1.0 + 0.6 * fl.at(x * secs * 34.0)).max(0.0),
            );
            layer!(
                b,
                c.air(
                    |x| freqs(x, &[(0.0, 1500.0), (p, 4200.0), (1.0, 900.0)]),
                    0.6,
                    |x| 0.4 * hump(x, p, 2.0, 2.6) * (1.0 + 0.8 * fl.at(40.0 + x * secs * 55.0)).max(0.0)
                ),
                0,
                1.0
            );
            let mut cr = c.crackle(120.0, 900.0, 7000.0, 0.5);
            gain(&mut cr, |t| hump(t / secs, p, 2.0, 1.6), rate);
            layer!(b, cr, 0, 1.0);
            layer!(b, c.thud(95.0, 46.0, 0.12, 0.7 * k, 0.5), c.frames(secs * p * 0.6), 1.0);
            saturate(&mut b, rate, 2.4, 0.1);
            add_reverb(&mut b, rate, Space::ROOM, 0.25, seed);
            (b, 0.25)
        }
        "whoosh-double" => {
            let mut b = c.zero();
            for (at, g, s) in [(0.0, 1.0, -1.0), (0.4, 0.86, 1.0)] {
                let p = 0.26;
                let mut one = c.air(
                    |x| freqs(x, &[(0.0, 500.0), (p, 2900.0 * v * (1.0 + 0.12 * s)), (0.6, 700.0)]),
                    1.0,
                    |x| hump((x / 0.58).min(1.0), p / 0.58, 2.6, 2.6),
                );
                layer!(
                    one,
                    c.air(|x| freqs(x, &[(0.0, 130.0), (p, 330.0), (0.6, 140.0)]), 1.2, |x| 0.6 * hump((x / 0.58).min(1.0), p / 0.58, 2.0, 2.2)),
                    0,
                    1.0
                );
                pan(&mut one, |t| side * s * lerp(-0.8, 0.8, smooth(t / secs / 0.58)), rate);
                layer!(b, one, c.frames(at * secs), g);
            }
            saturate(&mut b, rate, 1.5, 0.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.25, seed);
            (b, 0.05)
        }
        "swish-light" => {
            let p = 0.44;
            let mut b = c.air(|x| freqs(x, &[(0.0, 1800.0), (p, 5600.0 * v), (1.0, 2600.0)]), 1.3, |x| hump(x, p, 2.6, 3.0));
            layer!(b, c.air(|x| freqs(x, &[(0.0, 700.0), (p, 1500.0), (1.0, 800.0)]), 1.0, |x| 0.35 * hump(x, p, 2.0, 2.6)), 0, 1.0);
            pan(&mut b, |t| side * lerp(-0.5, 0.5, t / secs), rate);
            (b, 0.03)
        }
        "whoosh-air" => {
            let p = 0.45;
            let fl = Drift::new(&mut c.rng);
            let mut b = c.air(|x| 700.0 * v * (1.0 + 0.5 * fl.at(x * 5.0)), 2.2, |x| hump(x, p, 1.5, 1.7));
            layer!(b, c.air(|x| 1700.0 * v * (1.0 + 0.4 * fl.at(9.0 + x * 6.0)), 2.6, |x| 0.6 * hump(x, p + 0.06, 1.8, 1.8)), 0, 1.0);
            layer!(b, c.air(|_| 6500.0, 0.6, |x| 0.25 * hump(x, p, 2.0, 2.0)), 0, 1.0);
            pan(&mut b, |t| side * 0.6 * (t / secs * 2.0 - 1.0), rate);
            add_reverb(&mut b, rate, Space::PLATE, 0.3, seed);
            (b, 0.1)
        }

        "impact-cinematic" => {
            let mut b = c.zero();
            layer!(b, c.thud(150.0 * v, 41.0, 0.07, 1.2 * k, 0.8), 0, 1.0);
            layer!(b, c.thud(320.0, 78.0, 0.03, 0.35, 0.7), 0, 1.0);
            layer!(b, c.snap(2400.0 * v, 0.5, 0.11, 2.2), 0, 1.0);
            layer!(b, c.snap(420.0, 0.6, 0.3, 2.6), 0, 1.0);
            layer!(b, c.snap(1000.0, 0.5, 0.5, 0.7), 0, 1.0);
            let ring = c.ring(1.6 * k, 196.0 * v, &METAL, 1.1 * k, 0.8, 0.9);
            layer!(b, ring, 0, 0.16);
            saturate(&mut b, rate, 2.8, 0.1);
            let mut air = c.pink(secs);
            low_pass(&mut air, rate, 1800.0);
            gain(&mut air, |t| 0.5 * fall(t, 1.4 * k) * smooth(t / 0.02), rate);
            layer!(b, air, 0, 1.0);
            mono_lows(&mut b, rate, 140.0);
            add_reverb(&mut b, rate, Space { decay: 3.6 * k.sqrt(), ..Space::CATHEDRAL }, 0.6, seed);
            (b, 0.7 * k)
        }
        "impact-deep" => {
            let mut b = c.zero();
            layer!(b, c.thud(110.0 * v, 36.0, 0.09, 1.4 * k, 0.85), 0, 1.0);
            layer!(b, c.snap(240.0, 0.7, 0.34, 2.6), 0, 1.0);
            layer!(b, c.snap(1200.0, 0.5, 0.08, 1.2), 0, 1.0);
            saturate(&mut b, rate, 2.2, 0.12);
            mono_lows(&mut b, rate, 160.0);
            add_reverb(&mut b, rate, Space { decay: 2.4 * k.sqrt(), high: 0.25, ..Space::HALL }, 0.38, seed);
            low_pass(&mut b, rate, 5000.0);
            (b, 0.5 * k)
        }
        "impact-metal" => {
            let mut b = c.zero();
            layer!(b, c.ring(secs, 142.0 * v, &METAL, 2.4 * k, 0.9, 0.55), 0, 0.28);
            layer!(b, c.ring(secs, 611.0 * v, &METAL[..9], 1.1 * k, 0.9, 0.7), 0, 0.16);
            layer!(b, c.snap(3600.0, 0.5, 0.04, 0.8), 0, 1.0);
            layer!(b, c.thud(210.0, 72.0, 0.03, 0.4, 0.7), 0, 1.0);
            saturate(&mut b, rate, 1.7, 0.06);
            add_reverb(&mut b, rate, Space { decay: 2.8 * k.sqrt(), ..Space::HALL }, 0.4, seed);
            (b, 0.6 * k)
        }
        "impact-glass" => {
            let mut b = c.zero();
            layer!(b, c.snap(5200.0, 0.5, 0.06, 1.0), 0, 1.0);
            layer!(b, c.snap(1700.0, 0.8, 0.05, 0.5), 0, 1.0);
            for i in 0..58 {
                let at = if i < 9 { c.rng.f() * 0.03 } else { 0.03 + 0.95 * k * c.rng.f().powf(1.9) };
                let f = glide(1500.0, 9000.0, c.rng.f());
                let life = c.rng.range(0.05, 0.42) * k.sqrt();
                let g = 0.34 * c.rng.range(0.25, 1.0) * (-at * 1.9 / k).exp();
                let piece = c.ring(life * 1.4, f, &PLATE[..4], life, 0.95, 0.7);
                layer!(b, piece, c.frames(at), g);
            }
            let mut dust = c.crackle(260.0, 3000.0, 11000.0, 0.35);
            gain(&mut dust, |t| fall(t, 1.3 * k), rate);
            layer!(b, dust, 0, 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.35, seed);
            (b, 0.3 * k)
        }
        "impact-wood" => {
            let mut b = c.zero();
            layer!(b, c.ring(0.4, 182.0 * v, &[1.0, 2.31, 3.9, 5.6, 7.7], 0.19 * k, 0.35, 0.7), 0, 0.8);
            layer!(b, c.snap(1500.0, 0.7, 0.03, 0.8), 0, 1.0);
            layer!(b, c.thud(160.0, 88.0, 0.02, 0.16, 0.8), 0, 1.0);
            saturate(&mut b, rate, 1.6, 0.05);
            add_reverb(&mut b, rate, Space::ROOM, 0.4, seed);
            (b, 0.12)
        }
        "impact-stone" => {
            let mut b = c.zero();
            layer!(b, c.thud(170.0, 52.0, 0.04, 0.5, 1.0), 0, 1.0);
            layer!(b, c.snap(800.0 * v, 0.5, 0.18, 1.0), 0, 1.0);
            for _ in 0..46 {
                let at = 0.02 + 1.35 * k * c.rng.f().powf(1.7);
                let f = glide(260.0, 2600.0, c.rng.f());
                let g = 0.5 * c.rng.range(0.15, 1.0) * (-at * 1.7 / k).exp();
                let life = c.rng.range(0.02, 0.07);
                let mut bit = c.snap(f, 1.6, life, 1.0);
                let p = c.rng.bi() * 0.8;
                pan(&mut bit, |_| p, rate);
                layer!(b, bit, c.frames(at), g);
            }
            let mut grit = c.crackle(420.0, 700.0, 6000.0, 0.3);
            gain(&mut grit, |t| fall(t, 1.5 * k), rate);
            layer!(b, grit, 0, 1.0);
            saturate(&mut b, rate, 1.9, 0.08);
            add_reverb(&mut b, rate, Space { decay: 1.2, ..Space::ROOM }, 0.4, seed);
            (b, 0.3 * k)
        }
        "hit-punch" => {
            let mut b = c.zero();
            layer!(b, c.thud(230.0 * v, 62.0, 0.022, 0.3 * k, 1.0), 0, 1.0);
            layer!(b, c.snap(700.0, 0.6, 0.11, 2.8), 0, 1.0);
            layer!(b, c.snap(3100.0 * v, 0.6, 0.045, 2.4), 0, 1.0);
            saturate(&mut b, rate, 3.2, 0.12);
            add_reverb(&mut b, rate, Space::ROOM, 0.3, seed);
            (b, 0.1)
        }
        "hit-trailer" => {
            let mut b = c.zero();
            for (i, at) in [0.0, 0.013, 0.031].into_iter().enumerate() {
                let g = [1.0, 0.7, 0.5][i];
                layer!(b, c.thud(180.0 * v * (1.0 + 0.1 * i as f64), 44.0, 0.05, 1.0 * k, 1.0), c.frames(at), g);
                layer!(b, c.snap(1100.0 * (1.0 + 0.5 * i as f64), 0.5, 0.2, 3.0), c.frames(at), g);
            }
            for d in [0.0, 0.07, -0.08, 7.03, 12.0] {
                layer!(
                    b,
                    c.osc(secs, Some(Wave::saw()), |t| midi(26.0 + d) * v * (1.0 - 0.02 * (t / secs)), |t| 0.16 * fall(t, 2.3 * k) * smooth(t / 0.01)),
                    0,
                    1.0
                );
            }
            sweep(&mut b, rate, Mode::Low, |t| (520.0 + 9000.0 * (-t * 3.2 / k).exp(), 0.7));
            saturate(&mut b, rate, 3.2, 0.12);
            layer!(b, c.ring(2.0 * k, 88.0 * v, &METAL, 1.8 * k, 0.9, 0.5), 0, 0.2);
            layer!(b, c.snap(2600.0, 0.5, 0.35, 0.6), 0, 1.0);
            mono_lows(&mut b, rate, 130.0);
            add_reverb(&mut b, rate, Space { decay: 4.6 * k.sqrt(), ..Space::CATHEDRAL }, 0.7, seed);
            (b, 1.0 * k)
        }
        "hit-reverse" => {
            let end = secs - 0.06;
            let mut b = c.zero();
            layer!(b, c.thud(160.0 * v, 45.0, 0.06, 0.9 * k, 1.0), 0, 1.0);
            layer!(b, c.snap(1500.0, 0.5, 0.3, 2.4), 0, 1.0);
            layer!(b, c.ring(secs, 233.0 * v, &METAL, 1.1 * k, 0.9, 0.7), 0, 0.13);
            add_reverb(&mut b, rate, Space { decay: 2.4 * k, ..Space::HALL }, 1.0, seed);
            gain(&mut b, |t| smooth((end - t) / (end * 0.4)), rate);
            b.truncate(c.frames(end));
            b.reverse();
            (b, 0.004)
        }
        "hit-door" => {
            let mut b = c.zero();
            layer!(b, c.thud(125.0 * v, 58.0, 0.03, 0.42, 1.0), 0, 1.0);
            layer!(b, c.ring(0.5, 104.0 * v, &[1.0, 1.9, 2.7, 4.1, 5.3, 7.9], 0.26, 0.3, 0.6), 0, 0.7);
            layer!(b, c.snap(1900.0, 0.6, 0.05, 0.8), 0, 1.0);
            // The latch follows the panel.
            for (at, g) in [(0.018, 0.5), (0.047, 0.35), (0.085, 0.16)] {
                layer!(b, c.ring(0.2, 1480.0 * v, &[1.0, 1.7, 2.9, 4.6], 0.07, 0.3, 0.6), c.frames(at), g);
            }
            saturate(&mut b, rate, 2.2, 0.08);
            add_reverb(&mut b, rate, Space { decay: 1.1 * k.sqrt(), build: 0.012, ..Space::ROOM }, 0.6, seed);
            (b, 0.3)
        }
        "boom-distant" => {
            let fl = Drift::new(&mut c.rng);
            let mut b = c.zero();
            layer!(b, c.thud(70.0 * v, 31.0, 0.3, 2.6 * k, 1.0), 0, 1.0);
            let mut rumble = c.pink(secs);
            sweep(&mut rumble, rate, Mode::Low, |t| (90.0 + 380.0 * (-t * 1.6 / k).exp(), 0.6));
            gain(&mut rumble, |t| 1.6 * smooth(t / 0.09) * fall(t, 3.2 * k) * (1.0 + 0.5 * fl.at(t * 8.0)), rate);
            layer!(b, rumble, 0, 1.0);
            gain(&mut b, |t| smooth(t / 0.07), rate);
            mono_lows(&mut b, rate, 90.0);
            add_reverb(&mut b, rate, Space { decay: 4.0 * k.sqrt(), high: 0.2, ..Space::CATHEDRAL }, 0.7, seed);
            low_pass(&mut b, rate, 900.0);
            (b, 0.9 * k)
        }
        "boom-low" => {
            let mut b = c.zero();
            layer!(b, c.thud(140.0, 47.0 * v, 0.035, 2.0 * k, 1.0), 0, 1.0);
            layer!(b, c.snap(1500.0, 0.5, 0.05, 1.6), 0, 1.0);
            layer!(b, c.snap(300.0, 0.6, 0.2, 1.4), 0, 1.0);
            saturate(&mut b, rate, 2.6, 0.18);
            low_pass(&mut b, rate, 2600.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.12, seed);
            (b, 0.5 * k)
        }
        "sub-drop" => {
            let mut b = c.osc(secs, None, |t| 27.0 + 95.0 * v * (-t * 2.1 / k).exp(), |t| smooth(t / 0.012) * smooth((secs - t) / (secs * 0.55)));
            saturate(&mut b, rate, 2.4, 0.22);
            layer!(b, c.snap(900.0, 0.5, 0.06, 0.25), 0, 1.0);
            let mut air = c.pink(secs);
            sweep(&mut air, rate, Mode::Low, |t| (80.0 + 1400.0 * (-t * 3.0 / k).exp(), 0.7));
            gain(&mut air, |t| 0.3 * fall(t, 1.5 * k), rate);
            layer!(b, air, 0, 1.0);
            low_pass(&mut b, rate, 3500.0);
            (b, 0.4 * k)
        }
        "thunder" => {
            let fl = Drift::new(&mut c.rng);
            let mut b = c.zero();
            // Several strikes arrive close together, then the roll.
            for i in 0..7 {
                let at = 0.25 + c.rng.f() * 0.55 + i as f64 * 0.05;
                let f = c.rng.range(250.0, 2300.0);
                let life = c.rng.range(0.12, 0.5);
                let g = c.rng.range(0.3, 1.0);
                layer!(b, c.snap(f, 0.5, life, 1.0), c.frames(at), g);
                layer!(b, c.thud(120.0, 38.0, 0.1, 0.9, 0.7), c.frames(at), g);
            }
            let mut roll = c.pink(secs);
            sweep(&mut roll, rate, Mode::Low, |t| (70.0 + 900.0 * (-t * 1.1 / k).exp() + 90.0 * fl.at(t * 3.0).abs(), 0.6));
            gain(&mut roll, |t| 2.6 * smooth((t - 0.15) / 0.3) * fall(t, 6.5 * k) * (0.55 + 0.75 * fl.at(70.0 + t * 4.5)).max(0.05), rate);
            layer!(b, roll, 0, 1.0);
            saturate(&mut b, rate, 1.8, 0.05);
            add_reverb(&mut b, rate, Space { decay: 4.0, high: 0.25, ..Space::CATHEDRAL }, 0.6, seed);
            (b, 1.6 * k)
        }
        "braam-classic" | "braam-dark" | "braam-bright" => {
            let (root, cut, drive, rise, decay): (f64, f64, f64, f64, f64) = match id {
                "braam-dark" => (24.0, 520.0, 2.6, 0.16, 4.6),
                "braam-bright" => (33.0, 2600.0, 3.4, 0.05, 2.6),
                _ => (29.0, 1300.0, 3.0, 0.09, 3.4),
            };
            let root = root + (c.rng.below(5) as f64) - 2.0;
            let mut b = c.zero();
            for (iv, g) in [(0.0, 1.0), (0.0, 1.0), (7.0, 0.55), (12.0, 0.8), (12.0, 0.6), (19.0, 0.3), (24.0, 0.32)] {
                let det = c.rng.bi() * 0.09;
                let p = c.rng.bi() * 0.75;
                let wob = Drift::new(&mut c.rng);
                let mut one = c.osc(
                    secs,
                    Some(Wave::saw()),
                    |t| midi(root + iv + det + 0.05 * wob.at(t * 3.0) - 0.7 * (-t / 0.05).exp()),
                    |t| g * smooth(t / rise) * fall(t - rise, decay * k).min(1.0),
                );
                pan(&mut one, |_| p, rate);
                layer!(b, one, 0, 0.3);
            }
            sweep(&mut b, rate, Mode::Low, |t| (90.0 + cut * smooth(t / rise) * (-(t - rise).max(0.0) * 1.3 / k).exp() + cut * 0.16, 1.1));
            saturate(&mut b, rate, drive, 0.15);
            for (f, g) in [(180.0, 3.0), (520.0, 4.0), (1150.0, 3.0)] {
                Biquad::bell(f * v, g, 1.4, rate).run(&mut b);
            }
            low_pass(&mut b, rate, if id == "braam-dark" { 2600.0 } else { 7500.0 });
            layer!(
                b,
                c.osc(
                    secs,
                    None,
                    |_| midi(root + 12.0) * if root < 28.0 { 1.0 } else { 0.5 },
                    |t| 0.35 * smooth(t / rise) * fall(t - rise, decay * 0.8 * k).min(1.0)
                ),
                0,
                1.0
            );
            layer!(b, c.snap(700.0, 0.5, 0.18, 0.5), 0, 1.0);
            mono_lows(&mut b, rate, 120.0);
            add_reverb(&mut b, rate, Space { decay: 3.8 * k.sqrt(), ..Space::CATHEDRAL }, 0.5, seed);
            (b, 1.0 * k)
        }

        "riser-noise" => {
            let end = secs - 0.06;
            let up = |t: f64| (t / end).clamp(0.0, 1.0);
            let mut b = c.pink(secs);
            sweep(&mut b, rate, Mode::Band, |t| (glide(240.0, 7200.0 * v, up(t)), 0.9 + 1.6 * up(t)));
            gain(&mut b, |t| 3.0 * up(t).powf(2.2), rate);
            let mut hiss = c.white(secs);
            sweep(&mut hiss, rate, Mode::High, |t| (glide(3000.0, 9000.0, up(t)), 0.7));
            gain(&mut hiss, |t| 0.6 * up(t).powi(4), rate);
            layer!(b, hiss, 0, 1.0);
            layer!(b, c.osc(secs, None, |t| glide(60.0, 170.0, up(t)), |t| 0.1 * up(t).powi(2)), 0, 1.0);
            // The tremble gets faster toward the hit.
            gain(&mut b, |t| 1.0 - 0.45 * up(t) * (0.5 + 0.5 * (std::f64::consts::TAU * (3.0 * t + 1.7 * t * t / secs * 4.0)).sin()), rate);
            gain(&mut b, |t| smooth((secs - t) / 0.05), rate);
            width(&mut b, 1.2);
            add_reverb(&mut b, rate, Space::PLATE, 0.2, seed);
            gain(&mut b, |t| smooth((secs - t) / 0.05), rate);
            (b, 0.01)
        }
        "riser-synth" => {
            let end = secs - 0.06;
            let up = |t: f64| (t / end).clamp(0.0, 1.0);
            let root = 45.0 + c.rng.below(5) as f64;
            let mut b = c.zero();
            for (i, iv) in [0.0, 0.0, 7.0, 12.0, 12.0, 19.0].into_iter().enumerate() {
                let det = (i as f64 - 2.5) * 0.05;
                let p = (i as f64 - 2.5) / 3.2 * side;
                let mut one = c.osc(
                    secs,
                    Some(Wave::saw()),
                    |t| midi(root + iv + det + 12.0 * up(t).powf(1.7) + 0.25 * up(t) * (std::f64::consts::TAU * 5.5 * t).sin()),
                    |t| 0.22 * up(t).powf(1.3),
                );
                pan(&mut one, |_| p, rate);
                layer!(b, one, 0, 1.0);
            }
            sweep(&mut b, rate, Mode::Low, |t| (glide(180.0, 11000.0, up(t).powf(0.9)), 1.4));
            let mut n = c.white(secs);
            sweep(&mut n, rate, Mode::Band, |t| (glide(500.0, 8000.0, up(t)), 0.8));
            gain(&mut n, |t| 0.8 * up(t).powi(3), rate);
            layer!(b, n, 0, 1.0);
            saturate(&mut b, rate, 1.6, 0.0);
            high_pass(&mut b, rate, 90.0);
            add_reverb(&mut b, rate, Space::HALL, 0.35, seed);
            gain(&mut b, |t| smooth((secs - t) / 0.05), rate);
            (b, 0.01)
        }
        "riser-tension" => {
            let end = secs - 0.06;
            let up = |t: f64| (t / end).clamp(0.0, 1.0);
            let mut b = c.zero();
            // A cluster of players that slides from one note to a wide, high chord.
            for i in 0..14 {
                let from = 57.0 + c.rng.bi() * 0.4;
                let to = 69.0 + i as f64 * 1.05 + c.rng.bi() * 0.3;
                let (d, p) = (Drift::new(&mut c.rng), c.rng.bi() * 0.95);
                let trem = c.rng.range(8.0, 12.0);
                let mut one = c.osc(
                    secs,
                    Some(Wave::bow()),
                    |t| midi(lerp(from, to, up(t).powf(1.8)) + 0.18 * d.at(t * 4.0)),
                    |t| 0.12 * (0.12 + up(t).powf(1.6)) * (1.0 + 0.5 * (std::f64::consts::TAU * trem * t).sin()),
                );
                pan(&mut one, |_| p, rate);
                layer!(b, one, 0, 1.0);
            }
            sweep(&mut b, rate, Mode::Low, |t| (glide(500.0, 8500.0, up(t)), 0.8));
            layer!(b, c.osc(secs, Some(Wave::saw()), |t| midi(33.0 + 2.0 * up(t)), |t| 0.14 * up(t)), 0, 1.0);
            let mut n = c.pink(secs);
            sweep(&mut n, rate, Mode::Band, |t| (glide(300.0, 3000.0, up(t)), 1.0));
            gain(&mut n, |t| 0.8 * up(t).powi(3), rate);
            layer!(b, n, 0, 1.0);
            high_pass(&mut b, rate, 45.0);
            add_reverb(&mut b, rate, Space::HALL, 0.5, seed);
            gain(&mut b, |t| smooth(t / 0.4) * smooth((secs - t) / 0.05), rate);
            (b, 0.01)
        }
        "riser-pulse" => {
            let end = secs - 0.06;
            let mut b = c.zero();
            let (mut t, root) = (0.0, 50.0 + c.rng.below(4) as f64);
            let mut i = 0;
            while t < end - 0.02 {
                let x = t / end;
                let gap = lerp(0.36, 0.055, x.powf(0.8)) * k.clamp(0.6, 1.5);
                let hold = (gap * 0.8).min(end - t);
                let p = if i % 2 == 0 { 0.5 } else { -0.5 };
                let mut one = c.osc(
                    hold,
                    Some(Wave::square()),
                    |_| midi(root + 12.0 * x + if i % 4 == 3 { 7.0 } else { 0.0 }),
                    |s| (0.25 + 0.75 * x) * smooth(s / 0.003) * fall(s, 0.32) * smooth((hold - s) / 0.006),
                );
                sweep(&mut one, rate, Mode::Low, |s| (400.0 + 6500.0 * x + 2600.0 * (-s * 28.0).exp(), 1.6));
                pan(&mut one, |_| p * (0.4 + 0.6 * x), rate);
                layer!(b, one, c.frames(t), 1.0);
                layer!(b, c.snap(3000.0 + 5000.0 * x, 0.8, 0.025, 0.25 * x), c.frames(t), 1.0);
                t += gap;
                i += 1;
            }
            let mut n = c.pink(secs);
            sweep(&mut n, rate, Mode::Band, |t| (glide(200.0, 5200.0, t / end), 0.9));
            gain(&mut n, |t| 1.1 * (t / end).clamp(0.0, 1.0).powf(2.4), rate);
            layer!(b, n, 0, 1.0);
            add_reverb(&mut b, rate, Space::PLATE, 0.35, seed);
            gain(&mut b, |t| smooth((secs - t) / 0.05), rate);
            (b, 0.01)
        }
        "riser-endless" => {
            let end = secs - 0.06;
            let mut b = c.zero();
            // Voices an octave apart rise together. Each fades in at the bottom and out at the top.
            for i in 0..8 {
                let cycles = secs / 5.0;
                let start = i as f64 / 8.0;
                let pos = move |t: f64| (start + t / secs * cycles / 1.6).fract();
                let p = (i as f64 / 7.0 * 2.0 - 1.0) * 0.7;
                let mut one =
                    c.osc(secs, Some(Wave::triangle()), |t| 55.0 * v * (pos(t) * 6.0).exp2(), |t| 0.4 * (std::f64::consts::PI * pos(t)).sin().powi(2));
                pan(&mut one, |_| p, rate);
                layer!(b, one, 0, 1.0);
            }
            let mut n = c.pink(secs);
            sweep(&mut n, rate, Mode::Band, |t| (glide(400.0, 4200.0, t / end), 1.2));
            gain(&mut n, |t| 0.9 * (t / end).clamp(0.0, 1.0).powi(2), rate);
            layer!(b, n, 0, 1.0);
            gain(&mut b, |t| 0.18 + 0.82 * (t / end).clamp(0.0, 1.0).powf(1.5), rate);
            add_reverb(&mut b, rate, Space::HALL, 0.4, seed);
            gain(&mut b, |t| smooth(t / 0.3) * smooth((secs - t) / 0.05), rate);
            (b, 0.01)
        }
        "riser-cymbal" => {
            let end = secs - 0.06;
            let mut b = cymbal(c, secs, v, 2.2 * k);
            add_reverb(&mut b, rate, Space::HALL, 0.25, seed);
            b.truncate(c.frames(end));
            fade_edges(&mut b, rate, 0.001, end * 0.3);
            b.reverse();
            (b, 0.004)
        }
        "downer-synth" => {
            let x = |t: f64| (t / secs).clamp(0.0, 1.0);
            let root = 69.0 + c.rng.below(5) as f64;
            let mut b = c.zero();
            for (i, iv) in [0.0, 0.0, 7.0, 12.0, -12.0].into_iter().enumerate() {
                let p = (i as f64 - 2.0) / 2.6;
                let det = (i as f64 - 2.0) * 0.06;
                let mut one =
                    c.osc(secs, Some(Wave::saw()), |t| midi(root + iv + det - 30.0 * x(t).powf(0.7)), |t| 0.22 * smooth(t / 0.01) * (1.0 - x(t)).powf(1.5));
                pan(&mut one, |_| p, rate);
                layer!(b, one, 0, 1.0);
            }
            sweep(&mut b, rate, Mode::Low, |t| (glide(9500.0, 160.0, x(t).powf(0.7)), 1.3));
            let mut n = c.pink(secs);
            sweep(&mut n, rate, Mode::Band, |t| (glide(6500.0, 180.0, x(t)), 0.9));
            gain(&mut n, |t| 1.1 * (1.0 - x(t)).powi(2), rate);
            layer!(b, n, 0, 1.0);
            add_reverb(&mut b, rate, Space::HALL, 0.4, seed);
            (b, 0.4 * k)
        }
        "downer-power" => {
            let x = |t: f64| (t / secs).clamp(0.0, 1.0);
            let slow = |t: f64| (1.0 - x(t)).powf(1.7) + 0.02;
            let mut b = c.zero();
            for (m, g) in [(1.0, 0.5), (2.01, 0.3), (3.02, 0.2), (5.0, 0.12)] {
                layer!(b, c.osc(secs, Some(Wave::saw()), |t| 210.0 * v * m * slow(t), |t| g * smooth(t / 0.004) * (1.0 - x(t)).powf(0.8)), 0, 0.7);
            }
            let mut n = c.pink(secs);
            sweep(&mut n, rate, Mode::Band, |t| (150.0 + 4200.0 * slow(t), 1.4));
            gain(&mut n, |t| 0.8 * (1.0 - x(t)), rate);
            layer!(b, n, 0, 1.0);
            sweep(&mut b, rate, Mode::Low, |t| (140.0 + 6000.0 * slow(t), 0.9));
            saturate(&mut b, rate, 2.0, 0.1);
            layer!(b, c.snap(1800.0, 0.6, 0.05, 0.8), 0, 1.0);
            layer!(b, c.thud(90.0, 40.0, 0.05, 0.6, 0.6), 0, 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.25, seed);
            (b, 0.3 * k)
        }

        "glitch-burst" | "glitch-stutter" | "glitch-short" => {
            let mut b = c.zero();
            let mut t = 0.0;
            while t < secs - 0.01 {
                let len = c.rng.range(0.008, 0.075).min(secs - t);
                let g = c.rng.range(0.35, 1.0);
                let f = glide(90.0, 5200.0, c.rng.f());
                let mut one = match c.rng.below(5) {
                    0 => {
                        let mut n = c.white(len);
                        band_pass(&mut n, rate, f.max(300.0), 0.9);
                        n
                    }
                    1 => c.osc(len, Some(Wave::square()), |_| f, |_| 0.6),
                    2 => c.osc(len, Some(Wave::saw()), |s| f * (1.0 + 9.0 * s / len), |_| 0.6),
                    3 => {
                        // Broken frames repeat the same few milliseconds.
                        let grain = c.white(c.rng.clone().range(0.0015, 0.006));
                        let n = c.frames(len);
                        (0..n).map(|i| grain[i % grain.len()]).collect()
                    }
                    _ => c.osc(len, None, |s| f * (1.0 + (s * 900.0).sin()), |_| 0.8),
                };
                // Coarse steps in level and time.
                let (bits, hold) = (c.rng.range(3.0, 24.0) as f32, 1 + c.rng.below(9));
                let mut last = [0.0; 2];
                for (i, x) in one.iter_mut().enumerate() {
                    if i % hold == 0 {
                        last = x.map(|s| (s * bits).round() / bits);
                    }
                    *x = last;
                }
                fade_edges(&mut one, rate, 0.0006, 0.0012);
                let p = c.rng.bi() * 0.9;
                pan(&mut one, |_| p, rate);
                let repeats = if id == "glitch-stutter" { 2 + c.rng.below(5) } else { 1 + c.rng.below(2) };
                for i in 0..repeats {
                    layer!(b, one, c.frames(t), g * 0.88f64.powi(i as i32));
                    t += len;
                }
                if c.rng.chance(0.35) {
                    t += c.rng.range(0.004, 0.05);
                }
            }
            if id != "glitch-short" {
                layer!(b, c.thud(140.0, 48.0, 0.04, 0.3, 0.7), 0, 1.0);
                gain(&mut b, |t| (1.0 - t / secs).max(0.0).powf(0.5), rate);
            }
            low_pass(&mut b, rate, 13000.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.12, seed);
            (b, 0.02)
        }
        "data-stream" | "data-readout" => {
            let mut b = c.zero();
            let fast = id == "data-stream";
            let notes = [72.0, 74.0, 76.0, 79.0, 81.0, 84.0, 86.0, 88.0, 91.0];
            let step = if fast { 0.042 } else { 0.075 };
            let mut t = 0.0;
            while t < secs - 0.04 {
                if c.rng.chance(if fast { 0.8 } else { 0.9 }) {
                    let f = midi(notes[c.rng.below(9)] + if fast { 12.0 } else { 7.0 }) * v;
                    let len = step * c.rng.range(0.45, 0.85);
                    let g = c.rng.range(0.3, 0.9);
                    let mut one = c.osc(len, None, |_| f, |s| g * smooth(s / 0.002) * smooth((len - s) / 0.004));
                    layer!(one, c.osc(len, None, |_| f * 2.0, |s| 0.25 * g * smooth(s / 0.002) * fall(s, 0.05)), 0, 1.0);
                    layer!(one, c.snap(f * 2.6, 2.0, 0.006, 0.4 * g), 0, 1.0);
                    let p = c.rng.bi() * 0.7;
                    pan(&mut one, |_| p, rate);
                    layer!(b, one, c.frames(t), 1.0);
                }
                t += step;
            }
            let hum = c.osc(secs, Some(Wave::triangle()), |_| 110.0 * v, |t| 0.05 * smooth(t / 0.1) * smooth((secs - t) / 0.15));
            layer!(b, hum, 0, 1.0);
            high_pass(&mut b, rate, 80.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.25, seed);
            (b, 0.06)
        }
        "scan" => {
            let x = |t: f64| (t / secs).clamp(0.0, 1.0);
            let there = |t: f64| if x(t) < 0.5 { x(t) * 2.0 } else { 2.0 - 2.0 * x(t) };
            let mut b = c.osc(secs, None, |t| glide(420.0 * v, 1500.0 * v, smooth(there(t))), |t| 0.4 * hump(x(t), 0.5, 0.7, 0.7));
            layer!(b, c.osc(secs, None, |t| glide(424.0 * v, 1509.0 * v, smooth(there(t))) * 2.0, |t| 0.14 * hump(x(t), 0.5, 1.0, 1.0)), 0, 1.0);
            gain(&mut b, |t| 0.6 + 0.4 * (std::f64::consts::TAU * 38.0 * t).sin(), rate);
            let n = c.air(|x| glide(1200.0, 6000.0, (std::f64::consts::PI * x).sin()), 4.0, |x| 0.35 * hump(x, 0.5, 1.0, 1.0));
            layer!(b, n, 0, 1.0);
            pan(&mut b, |t| 0.8 * side * (std::f64::consts::PI * (x(t) - 0.5)).sin(), rate);
            add_reverb(&mut b, rate, Space::PLATE, 0.35, seed);
            (b, 0.15)
        }
        "static-tv" => {
            let fl = Drift::new(&mut c.rng);
            let mut b = c.white(secs);
            low_pass(&mut b, rate, 9500.0);
            high_pass_soft(&mut b, rate, 260.0);
            Biquad::bell(2600.0, 5.0, 0.8, rate).run(&mut b);
            gain(&mut b, |t| 0.8 + 0.25 * fl.at(t * 24.0), rate);
            width(&mut b, 0.7);
            layer!(b, c.osc(secs, Some(Wave::saw()), |_| 59.94, |_| 0.05), 0, 1.0);
            layer!(b, c.crackle(40.0, 700.0, 5000.0, 0.7), 0, 1.0);
            (b, 0.03)
        }
        "static-radio" => {
            let (a, d) = (Drift::new(&mut c.rng), Drift::new(&mut c.rng));
            let near = move |t: f64| (1.0 - 2.4 * d.at(t * 1.7).abs()).max(0.0);
            let mut b = c.white(secs);
            sweep(&mut b, rate, Mode::Band, |t| (900.0 + 700.0 * a.at(t * 2.2), 0.9));
            let n2 = near.clone();
            gain(&mut b, move |t| 1.0 - 0.7 * n2(t), rate);
            // Whistles slide past as stations go by.
            let e = Drift::new(&mut c.rng);
            let n3 = near.clone();
            layer!(b, c.osc(secs, None, |t| 700.0 + 1500.0 * e.at(t * 2.4).abs() + 120.0 * near(t), move |t| 0.32 * n3(t)), 0, 1.0);
            let words = Drift::new(&mut c.rng);
            let n4 = near.clone();
            layer!(b, c.osc(secs, Some(Wave::saw()), |t| 130.0 + 28.0 * words.at(t * 5.0), |t| 0.7 * n4(t) * words.size(t * 9.0)), 0, 0.8);
            band_pass(&mut b, rate, 1300.0, 0.5);
            layer!(b, c.crackle(26.0, 500.0, 3000.0, 0.7), 0, 1.0);
            saturate(&mut b, rate, 2.6, 0.1);
            width(&mut b, 0.25);
            (b, 0.03)
        }
        "signal-lost" => {
            let mut b = c.white(secs);
            low_pass(&mut b, rate, 8000.0);
            let cut = 0.28 * secs;
            gain(&mut b, |t| if t < cut { 0.7 } else { 0.7 * fall(t - cut, 0.12) }, rate);
            layer!(b, c.osc(secs, None, |_| 1000.0 * v, |t| 0.55 * smooth((t - cut) / 0.004) * smooth((secs - 0.1 - t) / 0.01)), 0, 1.0);
            layer!(b, c.snap(2200.0, 0.6, 0.04, 1.0), c.frames(cut), 1.0);
            layer!(b, c.thud(130.0, 45.0, 0.04, 0.3, 0.7), c.frames(cut), 1.0);
            layer!(b, c.crackle(60.0, 700.0, 6000.0, 0.5), 0, 0.5);
            add_reverb(&mut b, rate, Space::ROOM, 0.15, seed);
            (b, 0.04)
        }
        "vinyl-crackle" => {
            let mut b = c.pink(secs);
            low_pass(&mut b, rate, 5200.0);
            high_pass_soft(&mut b, rate, 90.0);
            gain(&mut b, |_| 0.13, rate);
            layer!(b, c.crackle(34.0, 900.0, 7000.0, 0.45), 0, 1.0);
            layer!(b, c.crackle(3.0, 400.0, 2200.0, 1.0), 0, 1.0);
            // A scratch comes round once per turn at 33 1/3.
            let (mut t, turn) = (c.rng.f() * 1.8, 1.8);
            while t < secs {
                layer!(b, c.snap(1500.0, 0.9, 0.012, 0.5), c.frames(t), 1.0);
                layer!(b, c.snap(1900.0, 0.9, 0.009, 0.3), c.frames(t + 0.021), 1.0);
                t += turn;
            }
            layer!(b, c.osc(secs, None, |_| 33.0, |t| 0.014 * (1.0 + 0.4 * (std::f64::consts::TAU * t / turn).sin())), 0, 1.0);
            (b, 0.1)
        }
        "tape-stop" => {
            // A short chord whose motor runs down.
            let speed = |t: f64| (1.0 - (t / (secs * 0.86)).clamp(0.0, 1.0)).powf(0.75);
            let mut b = c.zero();
            for (i, note) in [45.0, 57.0, 60.0, 64.0, 67.0, 72.0].into_iter().enumerate() {
                let p = (i as f64 / 5.0 * 2.0 - 1.0) * 0.6;
                let mut one = c.osc(
                    secs,
                    Some(if i == 0 { Wave::triangle() } else { Wave::saw() }),
                    |t| midi(note) * v * speed(t).max(0.004),
                    |t| 0.2 * smooth(t / 0.003) * speed(t).powf(0.35),
                );
                pan(&mut one, |_| p, rate);
                layer!(b, one, 0, 1.0);
            }
            sweep(&mut b, rate, Mode::Low, |t| (60.0 + 5200.0 * speed(t), 0.8));
            let mut hiss = c.pink(secs);
            sweep(&mut hiss, rate, Mode::Band, |t| (100.0 + 4200.0 * speed(t), 0.6));
            gain(&mut hiss, |t| 0.14 * speed(t), rate);
            layer!(b, hiss, 0, 1.0);
            saturate(&mut b, rate, 1.8, 0.06);
            layer!(b, c.snap(420.0, 0.9, 0.05, 0.35), c.frames(secs * 0.86), 1.0);
            (b, 0.05)
        }
        "tape-rewind" => {
            let x = |t: f64| (t / secs).clamp(0.0, 1.0);
            let run = |t: f64| path(x(t), &[(0.0, 0.15), (0.25, 1.0), (0.85, 1.15), (1.0, 0.1)]);
            let chat = Drift::new(&mut c.rng);
            let mut b = c.osc(
                secs,
                Some(Wave::saw()),
                |t| 900.0 * v * run(t) * (1.0 + 0.45 * chat.at(t * 26.0)),
                |t| 0.35 * run(t).min(1.0) * (0.5 + 0.5 * chat.size(70.0 + t * 31.0)),
            );
            layer!(
                b,
                c.osc(
                    secs,
                    Some(Wave::saw()),
                    |t| 1430.0 * v * run(t) * (1.0 + 0.4 * chat.at(200.0 + t * 33.0)),
                    |t| 0.22 * run(t).min(1.0) * chat.size(140.0 + t * 22.0)
                ),
                0,
                1.0
            );
            band_pass(&mut b, rate, 2300.0, 0.6);
            let mut n = c.pink(secs);
            sweep(&mut n, rate, Mode::Band, |t| (600.0 + 2200.0 * run(t), 1.2));
            gain(&mut n, |t| 0.5 * run(t).min(1.0), rate);
            layer!(b, n, 0, 1.0);
            layer!(b, c.osc(secs, Some(Wave::saw()), |t| 95.0 * run(t), |t| 0.12 * run(t).min(1.0)), 0, 1.0);
            layer!(b, c.snap(1200.0, 0.8, 0.04, 1.0), 0, 1.0);
            layer!(b, c.snap(800.0, 0.8, 0.06, 1.0), c.frames(secs * 0.95), 1.0);
            saturate(&mut b, rate, 1.5, 0.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.15, seed);
            (b, 0.03)
        }
        "film-projector" => {
            let mut b = c.pink(secs);
            band_pass(&mut b, rate, 700.0, 0.5);
            gain(&mut b, |t| 0.16 * (1.0 + 0.25 * (std::f64::consts::TAU * 24.0 * t).sin()), rate);
            layer!(b, c.osc(secs, Some(Wave::saw()), |t| 47.0 * v + 0.4 * (t * 3.0).sin(), |_| 0.05), 0, 1.0);
            // The claw pulls 24 frames a second and the shutter answers.
            let mut t = 0.004;
            while t < secs {
                let g = c.rng.range(0.75, 1.0);
                layer!(b, c.ring(0.03, 930.0 * v, &[1.0, 1.83, 2.77, 4.2], 0.022, 0.25, 0.5), c.frames(t), 0.42 * g);
                layer!(b, c.snap(2500.0, 0.8, 0.012, 0.55 * g), c.frames(t), 1.0);
                layer!(b, c.snap(1300.0, 1.0, 0.014, 0.3 * g), c.frames(t + 0.0195), 1.0);
                t += 1.0 / 24.0 + c.rng.bell(0.0005);
            }
            low_pass(&mut b, rate, 7500.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.4, seed);
            (b, 0.08)
        }

        "click-soft" => {
            let mut b = c.ring(secs, 1250.0 * v, &[1.0, 2.4], 0.022, 0.1, 1.0);
            layer!(b, c.snap(2100.0, 0.8, 0.009, 0.5), 0, 1.0);
            layer!(b, c.thud(320.0, 190.0, 0.008, 0.03, 0.5), 0, 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.06, seed);
            (b, 0.02)
        }
        "click-sharp" => {
            let mut b = c.ring(secs, 2600.0 * v, &[1.0, 1.9, 3.1], 0.014, 0.1, 0.8);
            layer!(b, c.snap(5200.0, 0.7, 0.005, 1.0), 0, 1.0);
            layer!(b, c.thud(500.0, 260.0, 0.005, 0.02, 0.4), 0, 1.0);
            (b, 0.02)
        }
        "toggle" => {
            let mut b = c.zero();
            for (at, f, g) in [(0.0, 1500.0, 0.7), (0.052, 2050.0, 1.0)] {
                layer!(b, c.ring(0.06, f * v, &[1.0, 2.2, 3.3], 0.02, 0.15, 0.9), c.frames(at * k), g);
                layer!(b, c.snap(f * 2.0, 0.8, 0.006, 0.7 * g), c.frames(at * k), 1.0);
                layer!(b, c.thud(340.0, 200.0, 0.006, 0.025, 0.4 * g), c.frames(at * k), 1.0);
            }
            add_reverb(&mut b, rate, Space::ROOM, 0.07, seed);
            (b, 0.02)
        }
        "hover" => {
            let mut b = c.osc(secs, None, |_| 1050.0 * v, |t| smooth(t / 0.008) * fall(t, 0.07));
            layer!(b, c.osc(secs, None, |_| 2100.0 * v, |t| 0.2 * smooth(t / 0.008) * fall(t, 0.04)), 0, 1.0);
            layer!(b, c.snap(4200.0, 0.8, 0.02, 0.06), 0, 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.08, seed);
            (b, 0.03)
        }
        "pop-soft" => {
            let mut b = c.osc(secs, None, |t| 260.0 * v + 420.0 * v * (1.0 - (-t / 0.018).exp()), |t| smooth(t / 0.002) * fall(t, 0.12 * k));
            layer!(b, c.snap(1300.0, 0.8, 0.012, 0.3), 0, 1.0);
            layer!(b, c.osc(secs, None, |t| 900.0 * v + 700.0 * (1.0 - (-t / 0.02).exp()), |t| 0.14 * fall(t, 0.06)), 0, 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.1, seed);
            (b, 0.04)
        }
        "pop-bubble" => {
            let mut b = c.zero();
            for (at, f, g) in [(0.0, 380.0, 0.6), (0.032, 560.0, 1.0)] {
                layer!(b, c.osc(0.16, None, |t| f * v * (1.0 + 11.0 * t), |t| g * smooth(t / 0.003) * fall(t, 0.09 * k)), c.frames(at), 1.0);
            }
            layer!(b, c.snap(2300.0, 1.0, 0.01, 0.2), c.frames(0.032), 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.12, seed);
            (b, 0.05)
        }
        "tick" => {
            let mut b = c.ring(secs, 3150.0 * v, &[1.0, 1.52, 2.6], 0.012, 0.1, 0.6);
            layer!(b, c.snap(6200.0, 0.8, 0.003, 0.8), 0, 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.05, seed);
            (b, 0.02)
        }
        "key-press" => {
            let mut b = c.zero();
            key(c, &mut b, 0.0, 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.1, seed);
            (b, 0.03)
        }
        "typing" => {
            let mut b = c.zero();
            let mut t = 0.01;
            while t < secs - 0.16 {
                let g = c.rng.range(0.55, 1.0);
                key(c, &mut b, t, g);
                // Words come in runs with a breath between them.
                t += if c.rng.chance(0.16) { c.rng.range(0.2, 0.34) } else { c.rng.range(0.075, 0.15) };
            }
            add_reverb(&mut b, rate, Space::ROOM, 0.14, seed);
            (b, 0.05)
        }
        "notification-bell" | "notification-soft" | "success" => {
            let mut b = c.zero();
            let up = c.rng.below(4) as f64;
            let (notes, soft): (&[(f64, f64)], bool) = match id {
                "notification-bell" => (&[(0.0, 81.0), (0.11, 88.0)], false),
                "notification-soft" => (&[(0.0, 72.0), (0.14, 79.0)], true),
                _ => (&[(0.0, 72.0), (0.095, 76.0), (0.19, 79.0), (0.285, 84.0)], false),
            };
            for (i, (at, note)) in notes.iter().enumerate() {
                let f = midi(note + up - 2.0);
                let last = i + 1 == notes.len();
                let life = if last { 1.25 } else { 0.7 } * k;
                let ratios: &[f64] = if soft { &[1.0, 2.0, 4.0] } else { &[1.0, 2.0, 2.76, 5.4] };
                let mut one = c.ring(life * 1.2, f, ratios, life, 0.5, if soft { 1.9 } else { 1.35 });
                if soft {
                    fade_edges(&mut one, rate, 0.006, 0.02);
                } else {
                    layer!(one, c.snap(f * 3.0, 1.0, 0.008, 0.12), 0, 1.0);
                }
                layer!(b, one, c.frames(at * k), if last { 1.0 } else { 0.8 });
            }
            add_reverb(&mut b, rate, Space::PLATE, 0.28, seed);
            (b, 0.3 * k)
        }
        "error" => {
            let mut b = c.zero();
            for (at, f) in [(0.0, 196.0), (0.13, 155.6)] {
                let len = 0.2;
                let mut one = c.osc(len, Some(Wave::square()), |_| f * v, |t| 0.6 * smooth(t / 0.004) * smooth((len - t) / 0.06));
                layer!(one, c.osc(len, Some(Wave::saw()), |_| f * 1.007 * v, |t| 0.4 * smooth(t / 0.004) * smooth((len - t) / 0.06)), 0, 1.0);
                sweep(&mut one, rate, Mode::Low, |t| (500.0 + 1500.0 * (-t * 14.0).exp(), 0.9));
                layer!(b, one, c.frames(at * k), 1.0);
            }
            add_reverb(&mut b, rate, Space::ROOM, 0.12, seed);
            (b, 0.06)
        }
        "message-sent" => {
            let p = 0.42;
            let mut b = c.air(|x| freqs(x, &[(0.0, 900.0), (p, 3600.0 * v), (1.0, 5200.0)]), 1.2, |x| 0.7 * hump(x, p, 2.0, 2.8));
            layer!(b, c.osc(secs, None, |t| glide(520.0 * v, 1180.0 * v, t / (secs * 0.5)), |t| 0.5 * hump((t / secs).min(1.0), 0.3, 1.0, 3.0)), 0, 1.0);
            pan(&mut b, |t| lerp(-0.3, 0.5, t / secs), rate);
            add_reverb(&mut b, rate, Space::ROOM, 0.15, seed);
            (b, 0.08)
        }
        "camera-shutter" => {
            let mut b = c.zero();
            for (at, f, g) in [(0.0, 2100.0, 1.0), (0.012, 3300.0, 0.6), (0.085, 1650.0, 0.85), (0.098, 2700.0, 0.5)] {
                let at = c.frames(at * k.sqrt());
                layer!(b, c.ring(0.05, f * v, &[1.0, 1.61, 2.43, 3.9], 0.018, 0.25, 0.4), at, 0.5 * g);
                layer!(b, c.snap(f * 1.7, 0.6, 0.012, g), at, 1.0);
                layer!(b, c.thud(290.0, 150.0, 0.01, 0.04, 0.6 * g), at, 1.0);
            }
            // Curtain travel between the two clacks.
            let mut slide = c.pink(0.085);
            band_pass(&mut slide, rate, 3800.0, 0.9);
            fade_edges(&mut slide, rate, 0.01, 0.02);
            layer!(b, slide, c.frames(0.01), 0.35);
            add_reverb(&mut b, rate, Space::ROOM, 0.2, seed);
            (b, 0.06)
        }

        "wind" | "wind-cold" => {
            let cold = id == "wind-cold";
            let gust = Drift::new(&mut c.rng);
            let blow = |t: f64| (0.62 + 0.5 * gust.at(t * 0.23) + 0.22 * gust.at(500.0 + t * 0.9)).clamp(0.12, 1.3);
            let mut b = c.pink(secs);
            sweep(&mut b, rate, Mode::Low, |t| (260.0 + 620.0 * blow(t), 0.6));
            gain(&mut b, |t| 1.2 * blow(t), rate);
            for i in 0..if cold { 4 } else { 3 } {
                let d = Drift::new(&mut c.rng);
                let base = if cold { [410.0, 640.0, 930.0, 1380.0][i] } else { [300.0, 520.0, 870.0][i] };
                let q = if cold { 13.0 } else { 3.2 };
                let mut n = c.pink(secs);
                sweep(&mut n, rate, Mode::Band, |t| (base * (1.0 + 0.32 * d.at(t * 0.55) + 0.25 * (blow(t) - 0.6)), q));
                gain(&mut n, |t| if cold { 4.4 } else { 1.7 } * blow(t).powi(2) * (0.55 + 0.45 * d.at(90.0 + t * 0.7)), rate);
                let p = c.rng.bi() * 0.7;
                pan(&mut n, |t| p + 0.3 * d.at(300.0 + t * 0.2), rate);
                layer!(b, n, 0, 1.0);
            }
            let mut high = c.pink(secs);
            sweep(&mut high, rate, Mode::High, |_| (3200.0, 0.6));
            gain(&mut high, |t| 0.28 * blow(t).powi(3), rate);
            layer!(b, high, 0, 1.0);
            (b, 0.6)
        }
        "rain" | "rain-window" => {
            let glass = id == "rain-window";
            let d = Drift::new(&mut c.rng);
            let mut b = c.pink(secs);
            sweep(&mut b, rate, Mode::Low, |_| (if glass { 1500.0 } else { 9500.0 }, 0.6));
            high_pass_soft(&mut b, rate, if glass { 90.0 } else { 380.0 });
            gain(&mut b, |t| (if glass { 0.5 } else { 0.55 }) * (1.0 + 0.16 * d.at(t * 0.4)), rate);
            if glass {
                layer!(b, c.crackle(170.0, 700.0, 3600.0, 0.55), 0, 1.0);
                let taps = c.rub(9.0, |c, _| {
                    let (f, p) = (c.rng.range(420.0, 1300.0), c.rng.bi() * 0.8);
                    let mut one = c.ring(0.06, f, &[1.0, 2.4, 4.1], 0.028, 0.2, 0.9);
                    pan(&mut one, |_| p, rate);
                    (one, 0.24 * c.rng.f().powi(2))
                });
                layer!(b, taps, 0, 1.0);
            } else {
                layer!(b, c.crackle(1400.0, 1800.0, 9000.0, 0.22), 0, 1.0);
                layer!(b, c.crackle(120.0, 700.0, 3500.0, 0.42), 0, 1.0);
                let mut low = c.pink(secs);
                low_pass(&mut low, rate, 300.0);
                layer!(b, low, 0, 0.3);
            }
            add_reverb(&mut b, rate, Space::ROOM, 0.12, seed);
            (b, 0.5)
        }
        "sea" => {
            let mut b = c.pink(secs);
            low_pass(&mut b, rate, 420.0);
            gain(&mut b, |_| 0.5, rate);
            let mut t = -c.rng.range(2.0, 5.0);
            while t < secs {
                // Each wave swells, breaks and hisses back down the sand.
                let len = c.rng.range(6.5, 9.5);
                let (crest, g, p) = (c.rng.range(0.32, 0.42), c.rng.range(0.6, 1.0), c.rng.bi() * 0.6);
                let mut w = c.pink(len);
                sweep(&mut w, rate, Mode::Low, |s| (freqs(s / len, &[(0.0, 180.0), (crest, 2600.0), (crest + 0.12, 4600.0), (1.0, 900.0)]), 0.6));
                gain(&mut w, |s| 1.3 * hump(s / len, crest + 0.03, 2.4, 1.9), rate);
                let mut foam = c.pink(len);
                high_pass_soft(&mut foam, rate, 2400.0);
                gain(&mut foam, |s| 0.75 * hump(s / len, crest + 0.14, 5.0, 2.4), rate);
                layer!(w, foam, 0, 1.0);
                pan(&mut w, |s| p + 0.35 * side * (s / len - 0.5), rate);
                layer!(b, w, (t * rate as f64) as i64, g);
                t += len * c.rng.range(0.5, 0.72);
            }
            mono_lows(&mut b, rate, 90.0);
            (b, 0.8)
        }
        "room-tone" => {
            let d = Drift::new(&mut c.rng);
            let mut b = c.pink(secs);
            low_pass(&mut b, rate, 1100.0);
            Biquad::shelf(180.0, 5.0, false, rate).run(&mut b);
            Biquad::bell(330.0 * v, 2.5, 1.6, rate).run(&mut b);
            gain(&mut b, |t| 1.0 + 0.1 * d.at(t * 0.6), rate);
            let mut high = c.pink(secs);
            high_pass_soft(&mut high, rate, 1500.0);
            layer!(b, high, 0, 0.07);
            for (f, g) in [(100.0, 0.02), (200.0, 0.008), (300.0, 0.004)] {
                layer!(b, c.osc(secs, None, |_| f, |_| g), 0, 1.0);
            }
            (b, 0.4)
        }
        "city" => {
            let d = Drift::new(&mut c.rng);
            let mut b = c.pink(secs);
            sweep(&mut b, rate, Mode::Low, |t| (420.0 + 160.0 * d.at(t * 0.3), 0.6));
            gain(&mut b, |t| 1.1 + 0.22 * d.at(60.0 + t * 0.4), rate);
            let mut air = c.pink(secs);
            band_pass(&mut air, rate, 1500.0, 0.4);
            layer!(b, air, 0, 0.16);
            let cars = c.rub(0.42, |c, _| {
                let (len, p) = (c.rng.range(3.5, 6.5), if c.rng.chance(0.5) { 1.0 } else { -1.0 });
                let near = move |s: f64| 1.0 / (1.0 + ((s / len - 0.5) * 6.0).powi(2));
                let mut w = c.pink(len);
                sweep(&mut w, rate, Mode::Low, |s| (260.0 + 1300.0 * near(s), 0.6));
                gain(&mut w, |s| 1.2 * near(s) * smooth(s / 0.8) * smooth((len - s) / 0.8), rate);
                let f = c.rng.range(62.0, 96.0);
                let engine = c.osc(
                    len,
                    Some(Wave::saw()),
                    |s| f * (1.0 - 0.07 * ((s / len - 0.5) * 8.0).tanh()),
                    |s| 0.1 * near(s).powi(2) * smooth(s / 0.8) * smooth((len - s) / 0.8),
                );
                layer!(w, engine, 0, 1.0);
                pan(&mut w, |s| p * ((s / len - 0.5) * 3.0).tanh() * 0.8, rate);
                (w, c.rng.range(0.35, 0.85))
            });
            layer!(b, cars, 0, 1.0);
            let horns = c.rub(0.11, |c, _| {
                let (f, len) = (c.rng.range(330.0, 440.0), c.rng.range(0.25, 0.7));
                let mut h = c.osc(len, Some(Wave::saw()), |_| f, |s| smooth(s / 0.03) * smooth((len - s) / 0.06));
                layer!(h, c.osc(len, Some(Wave::saw()), |_| f * 1.26, |s| 0.8 * smooth(s / 0.03) * smooth((len - s) / 0.06)), 0, 1.0);
                low_pass(&mut h, rate, 1100.0);
                let p = c.rng.bi() * 0.8;
                pan(&mut h, |_| p, rate);
                (h, 0.05)
            });
            layer!(b, horns, 0, 1.0);
            add_reverb(&mut b, rate, Space::HALL, 0.35, seed);
            (b, 0.8)
        }
        "forest" => {
            let d = Drift::new(&mut c.rng);
            let mut b = c.pink(secs);
            band_pass(&mut b, rate, 3200.0, 0.4);
            gain(&mut b, |t| 0.22 * (1.0 + 0.7 * d.at(t * 0.45)).max(0.2), rate);
            let mut low = c.pink(secs);
            low_pass(&mut low, rate, 500.0);
            layer!(b, low, 0, 0.14);
            let kinds: Vec<(f64, f64, f64, usize)> =
                (0..4).map(|_| (c.rng.range(2300.0, 5200.0), c.rng.range(0.05, 0.13), c.rng.bi() * 0.9, 2 + c.rng.below(5))).collect();
            let mut birds = c.rub(0.95, |c, _| {
                let (f, len, p, count) = kinds[c.rng.below(4)];
                let mut song = silence(c.frames(len * 1.7 * count as f64 + 0.05));
                let (shape, up) = (c.rng.below(3), c.rng.range(0.85, 1.15));
                for i in 0..count {
                    let one = c.osc(
                        len,
                        None,
                        |s| {
                            let x = s / len;
                            f * up
                                * match shape {
                                    0 => 1.0 + 0.28 * (std::f64::consts::PI * x).sin(),
                                    1 => 1.25 - 0.4 * x,
                                    _ => 1.0 + 0.08 * (x * 40.0).sin() + 0.1 * (i % 2) as f64,
                                }
                        },
                        |s| (std::f64::consts::PI * s / len).sin().powi(2),
                    );
                    layer!(song, one, c.frames(i as f64 * len * 1.55), 1.0 - 0.09 * i as f64);
                }
                pan(&mut song, |_| p, rate);
                (song, c.rng.range(0.03, 0.15))
            });
            add_reverb(&mut birds, rate, Space::HALL, 0.6, seed);
            layer!(b, birds, 0, 1.0);
            (b, 0.7)
        }
        "night" => {
            let mut b = c.pink(secs);
            low_pass(&mut b, rate, 700.0);
            gain(&mut b, |_| 0.12, rate);
            for i in 0..7 {
                let (f, gap, p, g) = (c.rng.range(3900.0, 5100.0), c.rng.range(0.34, 0.8), c.rng.bi() * 0.95, c.rng.range(0.04, 0.16));
                let (pulses, beat, off) = (2 + c.rng.below(3), c.rng.range(0.028, 0.041), c.rng.f());
                let slow = Drift::new(&mut c.rng);
                let mut one = c.osc(
                    secs,
                    None,
                    |t| f * (1.0 + 0.004 * slow.at(t * 0.5)),
                    |t| {
                        let x = (t / gap + off).fract() * gap;
                        let n = (x / beat) as usize;
                        let on = if n < pulses { (std::f64::consts::PI * (x / beat).fract()).sin().powi(2) } else { 0.0 };
                        g * on * (0.55 + 0.45 * slow.at(80.0 + t * 0.21)).max(0.0)
                    },
                );
                pan(&mut one, |_| p, rate);
                layer!(b, one, 0, if i == 0 { 1.4 } else { 1.0 });
            }
            let mut air = c.pink(secs);
            band_pass(&mut air, rate, 5200.0, 0.8);
            layer!(b, air, 0, 0.05);
            add_reverb(&mut b, rate, Space::HALL, 0.3, seed);
            (b, 0.6)
        }
        "fire" => {
            let d = Drift::new(&mut c.rng);
            let mut b = c.pink(secs);
            sweep(&mut b, rate, Mode::Low, |t| (300.0 + 180.0 * d.at(t * 2.2), 0.6));
            gain(&mut b, |t| 0.6 * (1.0 + 0.5 * d.at(50.0 + t * 7.0) + 0.3 * d.at(150.0 + t * 19.0)).max(0.1), rate);
            let mut hiss = c.pink(secs);
            high_pass_soft(&mut hiss, rate, 2600.0);
            gain(&mut hiss, |t| 0.13 * (1.0 + 0.6 * d.at(400.0 + t * 1.3)), rate);
            layer!(b, hiss, 0, 1.0);
            layer!(b, c.crackle(24.0, 700.0, 6500.0, 0.85), 0, 1.0);
            layer!(b, c.crackle(150.0, 1500.0, 9000.0, 0.16), 0, 1.0);
            let pops = c.rub(1.6, |c, _| {
                let (f, p) = (c.rng.range(500.0, 1900.0), c.rng.bi() * 0.7);
                let mut one = c.snap(f, 1.2, 0.03, 1.0);
                pan(&mut one, |_| p, rate);
                (one, 0.5 * c.rng.f().powi(2))
            });
            layer!(b, pops, 0, 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.12, seed);
            (b, 0.5)
        }
        "space" => {
            let mut b = c.zero();
            for (i, note) in [26.0, 38.0, 45.0, 57.0, 64.0, 71.0].into_iter().enumerate() {
                let (d, p) = (Drift::new(&mut c.rng), c.rng.bi() * 0.8);
                let mut one = c.osc(
                    secs,
                    Some(Wave::triangle()),
                    |t| midi(note + 0.12 * d.at(t * 0.3)),
                    |t| 0.3 / (1.0 + i as f64 * 0.75) * (0.55 + 0.45 * d.at(40.0 + t * 0.17)).max(0.0),
                );
                pan(&mut one, |t| p * d.at(90.0 + t * 0.1).signum() * d.at(90.0 + t * 0.1).abs().sqrt(), rate);
                layer!(b, one, 0, 1.0);
            }
            let d = Drift::new(&mut c.rng);
            let mut n = c.pink(secs);
            sweep(&mut n, rate, Mode::Band, |t| (480.0 + 330.0 * d.at(t * 0.2), 1.6));
            gain(&mut n, |t| 0.4 * (0.6 + 0.4 * d.at(20.0 + t * 0.3)), rate);
            layer!(b, n, 0, 1.0);
            let far = c.rub(0.35, |c, _| {
                let f = midi(76.0 + [0.0, 3.0, 7.0, 10.0][c.rng.below(4)] + 12.0 * c.rng.below(2) as f64);
                let mut one = c.ring(2.6, f, &[1.0, 2.01, 3.03], 2.0, 0.9, 1.6);
                fade_edges(&mut one, rate, 0.12, 0.3);
                (one, 0.055)
            });
            layer!(b, far, 0, 1.0);
            mono_lows(&mut b, rate, 90.0);
            add_reverb(&mut b, rate, Space::CATHEDRAL, 0.9, seed);
            (b, 1.5)
        }
        "underwater" => {
            let d = Drift::new(&mut c.rng);
            let mut b = c.pink(secs);
            sweep(&mut b, rate, Mode::Low, |t| (210.0 + 110.0 * d.at(t * 0.5), 1.2));
            gain(&mut b, |t| 1.3 * (1.0 + 0.35 * d.at(70.0 + t * 0.6)), rate);
            let bubbles = c.rub(5.0, |c, _| {
                let (f, p, n) = (c.rng.range(240.0, 900.0), c.rng.bi() * 0.8, 1 + c.rng.below(6));
                let mut run = silence(c.frames(0.09 * n as f64 + 0.1));
                for i in 0..n {
                    let up = 1.0 + 0.12 * i as f64;
                    layer!(run, c.osc(0.07, None, |s| f * up * (1.0 + 6.0 * s), |s| smooth(s / 0.004) * fall(s, 0.055)), c.frames(i as f64 * 0.075), 0.8);
                }
                pan(&mut run, |_| p, rate);
                (run, 0.2 * c.rng.f())
            });
            layer!(b, bubbles, 0, 1.0);
            layer!(b, c.osc(secs, None, |t| 58.0 + 3.0 * d.at(t * 0.3), |_| 0.12), 0, 1.0);
            add_reverb(&mut b, rate, Space { decay: 2.4, high: 0.2, ..Space::HALL }, 0.6, seed);
            low_pass(&mut b, rate, 2200.0);
            (b, 0.7)
        }

        "drone-dark" | "drone-warm" | "drone-tension" | "drone-air" | "drone-machine" => {
            let (notes, cut, wave, noise): (&[f64], f64, &Wave, f64) = match id {
                "drone-dark" => (&[26.0, 26.08, 33.0, 38.0, 38.1, 41.0], 420.0, Wave::saw(), 0.35),
                "drone-warm" => (&[33.0, 40.0, 45.0, 49.0, 52.0, 56.0], 900.0, Wave::saw(), 0.14),
                "drone-tension" => (&[28.0, 28.1, 40.0, 41.05, 46.0, 58.0, 59.1], 760.0, Wave::bow(), 0.3),
                "drone-air" => (&[57.0, 62.0, 64.0, 69.0, 74.0, 76.0, 81.0], 2600.0, Wave::triangle(), 0.45),
                _ => (&[29.0, 29.15, 41.0, 41.2, 48.0, 53.1], 640.0, Wave::square(), 0.4),
            };
            let up = c.rng.below(5) as f64 - 2.0;
            let mut b = c.zero();
            for (i, note) in notes.iter().enumerate() {
                for s in [-1.0, 1.0] {
                    let d = Drift::new(&mut c.rng);
                    let mut one = c.osc(
                        secs,
                        Some(wave),
                        |t| midi(note + up + s * 0.04 + 0.05 * d.at(t * 0.4)),
                        |t| 0.24 / (1.0 + i as f64 * 0.35) * (0.6 + 0.4 * d.at(40.0 + t * 0.23)),
                    );
                    pan(&mut one, |t| s * (0.45 + 0.3 * d.at(80.0 + t * 0.15)) * (i as f64 / 3.0).min(1.0), rate);
                    layer!(b, one, 0, 1.0);
                }
            }
            let d = Drift::new(&mut c.rng);
            sweep(&mut b, rate, Mode::Low, |t| (cut * (1.0 + 0.55 * d.at(t * 0.21)), 0.9));
            if id == "drone-machine" {
                let hz = c.rng.range(5.6, 7.4);
                gain(&mut b, |t| 0.66 + 0.34 * (std::f64::consts::TAU * hz * t).sin(), rate);
                layer!(b, c.ring(0.5, 311.0, &METAL[..6], 0.3, 0.8, 0.7), 0, 0.0);
            }
            if id == "drone-tension" {
                let trem = Drift::new(&mut c.rng);
                gain(&mut b, |t| 0.8 + 0.3 * trem.at(t * 6.0), rate);
            }
            let mut n = c.pink(secs);
            sweep(&mut n, rate, Mode::Band, |t| (cut * (1.3 + 0.7 * d.at(200.0 + t * 0.25)), 1.4));
            gain(&mut n, |t| noise * (0.7 + 0.5 * d.at(260.0 + t * 0.35)), rate);
            layer!(b, n, 0, 1.0);
            saturate(&mut b, rate, 1.5, 0.05);
            mono_lows(&mut b, rate, 100.0);
            add_reverb(&mut b, rate, Space::CATHEDRAL, 0.6, seed);
            gain(&mut b, |t| smooth(t / (secs * 0.12).min(2.0)), rate);
            (b, (secs * 0.15).min(2.0))
        }

        "heartbeat-slow" | "heartbeat-fast" => {
            let gap = if id == "heartbeat-slow" { 1.0 } else { 0.52 } * v;
            let mut b = c.zero();
            let mut t = 0.0;
            while t < secs - 0.3 {
                for (at, f, g) in [(0.0, 74.0, 1.0), (0.26 * gap.min(0.9) + 0.03, 92.0, 0.68)] {
                    let g = g * c.rng.range(0.92, 1.0);
                    layer!(b, c.thud(f * 1.5, f * 0.62, 0.03, 0.26, g), c.frames(t + at), 1.0);
                    layer!(b, c.snap(190.0, 1.0, 0.07, 0.55 * g), c.frames(t + at), 1.0);
                }
                t += gap * (1.0 + c.rng.bell(0.012));
            }
            saturate(&mut b, rate, 1.7, 0.12);
            low_pass(&mut b, rate, 1100.0);
            add_reverb(&mut b, rate, Space { decay: 0.9, high: 0.3, ..Space::ROOM }, 0.25, seed);
            (b, 0.15)
        }
        "cloth" => {
            let d = Drift::new(&mut c.rng);
            let p = 0.38;
            let mut b =
                c.air(|x| 1700.0 * v * (1.0 + 0.6 * d.at(x * secs * 11.0)), 0.7, |x| hump(x, p, 1.4, 1.8) * (0.45 + 0.8 * d.at(30.0 + x * secs * 24.0).abs()));
            layer!(
                b,
                c.air(|x| 420.0 * (1.0 + 0.3 * d.at(60.0 + x * secs * 8.0)), 0.9, |x| 0.5 * hump(x, p, 1.4, 2.0) * (0.4 + d.at(90.0 + x * secs * 15.0).abs())),
                0,
                1.0
            );
            let mut fibre = c.crackle(700.0, 2500.0, 9000.0, 0.2);
            gain(&mut fibre, |t| hump(t / secs, p, 1.4, 1.8), rate);
            layer!(b, fibre, 0, 1.0);
            add_reverb(&mut b, rate, Space::ROOM, 0.1, seed);
            (b, 0.08)
        }
        "footsteps-wood" | "footsteps-gravel" => {
            let gravel = id == "footsteps-gravel";
            let mut b = c.zero();
            let (mut t, mut i) = (0.01, 0);
            while t < secs - 0.35 {
                let (g, p) = (c.rng.range(0.75, 1.0), if i % 2 == 0 { 0.16 } else { -0.16 });
                let mut step = silence(c.frames(0.45));
                // Heel first, then the sole rolls down.
                for (at, h) in [(0.0, 1.0), (c.rng.range(0.085, 0.12), 0.55)] {
                    if gravel {
                        let len = 0.17;
                        let mut n = c.pink(len);
                        let f = c.rng.range(1500.0, 2400.0);
                        band_pass(&mut n, rate, f, 0.5);
                        let d = Drift::new(&mut c.rng);
                        gain(&mut n, |s| 1.6 * h * hump(s / len, 0.2, 1.0, 1.8) * (0.3 + 1.2 * d.at(s * 160.0).abs()), rate);
                        layer!(step, n, c.frames(at), 1.0);
                        for _ in 0..16 {
                            let f = glide(900.0, 5200.0, c.rng.f());
                            let life = c.rng.range(0.006, 0.02);
                            let bit = c.snap(f, 2.0, life, 0.5 * h * c.rng.clone().f());
                            let when = at + c.rng.f() * 0.13;
                            layer!(step, bit, c.frames(when), 1.0);
                        }
                        layer!(step, c.thud(120.0, 70.0, 0.02, 0.08, 0.35 * h), c.frames(at), 1.0);
                    } else {
                        let f = c.rng.range(120.0, 150.0);
                        layer!(step, c.ring(0.3, f, &[1.0, 1.74, 2.9, 4.4, 6.3], 0.13, 0.25, 0.75), c.frames(at), 0.7 * h);
                        layer!(step, c.snap(1700.0 * v, 0.7, 0.022, 1.5 * h), c.frames(at), 1.0);
                        layer!(step, c.snap(600.0, 0.8, 0.05, 0.8 * h), c.frames(at), 1.0);
                        layer!(step, c.thud(130.0, 78.0, 0.02, 0.12, 0.7 * h), c.frames(at), 1.0);
                    }
                }
                pan(&mut step, |_| p, rate);
                layer!(b, step, c.frames(t), g);
                t += 0.56 + c.rng.bell(0.012);
                i += 1;
            }
            add_reverb(
                &mut b,
                rate,
                if gravel { Space { early: 0.4, ..Space::ROOM } } else { Space { decay: 0.8, ..Space::ROOM } },
                if gravel { 0.08 } else { 0.4 },
                seed,
            );
            (b, 0.1)
        }
        "paper" => {
            let d = Drift::new(&mut c.rng);
            let p = 0.45;
            let mut b = c.air(
                |x| freqs(x, &[(0.0, 2600.0), (p, 4800.0 * v), (1.0, 2200.0)]),
                0.6,
                |x| hump(x, p, 1.6, 2.0) * (0.35 + 1.1 * d.at(x * secs * 60.0).abs()),
            );
            let mut snaps = c.crackle(420.0, 1500.0, 8000.0, 0.7);
            gain(&mut snaps, |t| hump(t / secs, p, 1.2, 1.6), rate);
            layer!(b, snaps, 0, 1.0);
            // The page lands.
            layer!(b, c.snap(650.0, 0.7, 0.06, 0.6), c.frames(secs * 0.72), 1.0);
            pan(&mut b, |t| lerp(0.45, -0.45, smooth(t / secs)), rate);
            add_reverb(&mut b, rate, Space::ROOM, 0.12, seed);
            (b, 0.06)
        }
        "clock" => {
            let mut b = c.zero();
            let (mut t, mut i) = (0.005, 0);
            while t < secs - 0.1 {
                let (f, g) = if i % 2 == 0 { (2350.0, 1.0) } else { (1870.0, 0.82) };
                layer!(b, c.ring(0.14, f * v, &[1.0, 1.58, 2.71, 4.3], 0.05, 0.25, 0.7), c.frames(t), 0.6 * g);
                layer!(b, c.snap(4300.0, 0.8, 0.005, 0.8 * g), c.frames(t), 1.0);
                layer!(b, c.ring(0.2, 410.0 * v, &[1.0, 2.3], 0.09, 0.1, 1.0), c.frames(t), 0.22 * g);
                t += 0.5;
                i += 1;
            }
            add_reverb(&mut b, rate, Space { decay: 0.7, ..Space::ROOM }, 0.35, seed);
            (b, 0.1)
        }
        _ => {
            // Water drop: a small splash, then the cavity rings upward.
            let mut b = c.zero();
            for (at, f, g) in [(0.0, 820.0, 1.0), (0.13, 1240.0, 0.34), (0.21, 1010.0, 0.16)] {
                layer!(b, c.osc(0.3, None, |t| f * v * (1.0 + 1.9 * t.min(0.2)), |t| g * smooth(t / 0.003) * fall(t, 0.16)), c.frames(at), 1.0);
                layer!(b, c.snap(3300.0, 0.8, 0.012, 0.2 * g), c.frames(at), 1.0);
            }
            add_reverb(&mut b, rate, Space { decay: 2.2 * k.sqrt(), ..Space::HALL }, 0.5, seed);
            (b, 0.4 * k)
        }
    }
}

impl Drift {
    /// Size of the wander, 0 to 1. Handy as a level.
    fn size(&self, x: f64) -> f64 {
        self.at(x).abs()
    }
}

/// A mechanical key: down, bottom out, and the lighter release.
fn key(c: &mut C, out: &mut Buf, at: f64, g: f64) {
    let f = c.rng.range(1500.0, 2300.0);
    let p = c.rng.bi() * 0.35;
    let mut b = silence(c.frames(0.15));
    for (t, h) in [(0.0, 1.0), (0.062, 0.32)] {
        layer!(b, c.ring(0.05, f * (1.0 + 0.2 * t / 0.06), &[1.0, 1.7, 2.6], 0.016, 0.15, 0.7), c.frames(t), 0.45 * h);
        layer!(b, c.snap(f * 1.9, 0.7, 0.008, 0.7 * h), c.frames(t), 1.0);
        layer!(b, c.thud(270.0, 150.0, 0.008, 0.045, 0.6 * h), c.frames(t + 0.002), 1.0);
    }
    pan(&mut b, |_| p, c.rate);
    mix_at(out, &b, c.frames(at) as i64, g as f32);
}

/// Dense, inharmonic shimmer over noise.
pub fn cymbal(c: &mut C, secs: f64, v: f64, t60: f64) -> Buf {
    let rate = c.rate;
    let mut b = silence(c.frames(secs));
    let list: Vec<Mode1> = (0..90)
        .map(|_| {
            let f = glide(420.0, 13500.0, c.rng.f()) * v;
            Mode1 {
                freq: f,
                amp: 0.05 * c.rng.range(0.3, 1.0),
                t60: t60 * c.rng.range(0.5, 1.0) * (3500.0 / (f + 2500.0)).clamp(0.3, 1.0),
                pan: c.rng.bi() * 0.9,
            }
        })
        .collect();
    modes(&mut b, rate, &list, 0.002, &mut c.rng);
    let mut n = c.white(secs);
    high_pass(&mut n, rate, 3800.0);
    gain(&mut n, |t| 0.5 * fall(t, t60 * 0.6) * smooth(t / 0.002), rate);
    layer!(b, n, 0, 1.0);
    layer!(b, c.snap(6000.0, 0.5, 0.05, 0.5), 0, 1.0);
    b
}
