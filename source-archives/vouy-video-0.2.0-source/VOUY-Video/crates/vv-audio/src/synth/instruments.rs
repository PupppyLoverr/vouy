//! Playable instruments. Struck and plucked ones are made once per note and reused; held ones are made for each note.

use super::dsp::*;
use super::sfx::{C, cymbal, fall};
use rayon::prelude::*;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

/// Times are seconds when played. The composer works in beats and converts at the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub t: f64,
    pub d: f64,
    /// MIDI pitch.
    pub p: f64,
    /// 0 to 1.
    pub v: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Inst {
    Piano,
    Felt,
    EPiano,
    Nylon,
    Harp,
    Muted,
    Pizz,
    Marimba,
    Kalimba,
    Glock,
    Vibes,
    Celesta,
    Pluck,
    Pulse,
    Spiccato,
    Upright,
    Strings,
    HighStrings,
    LowStrings,
    Tremolo,
    Solo,
    Choir,
    Brass,
    LowBrass,
    Flute,
    Whistle,
    Pad,
    Glass,
    Lead,
    Super,
    SynthBass,
    Sub,
    Kick,
    KickSoft,
    KickDusty,
    Snare,
    SnareDusty,
    SnareBig,
    Clap,
    Snap,
    Rim,
    Hat,
    HatOpen,
    Shaker,
    Tambourine,
    Tom,
    Taiko,
    Crash,
    Brush,
    Woodblock,
    Timpani,
    Thump,
}

use Inst::*;

/// Loudness against velocity: 26 dB from the softest to the loudest.
pub fn touch(v: f64) -> f64 {
    10f64.powf((v.clamp(0.0, 1.1) - 1.0) * 26.0 / 20.0)
}

impl Inst {
    pub fn is_drum(self) -> bool {
        matches!(
            self,
            Kick | KickSoft
                | KickDusty
                | Snare
                | SnareDusty
                | SnareBig
                | Clap
                | Snap
                | Rim
                | Hat
                | HatOpen
                | Shaker
                | Tambourine
                | Tom
                | Taiko
                | Crash
                | Brush
                | Woodblock
                | Timpani
                | Thump
        )
    }

    /// Made once per pitch and touch.
    fn struck(self) -> bool {
        self.is_drum()
            || matches!(
                self,
                Piano | Felt | EPiano | Nylon | Harp | Muted | Pizz | Marimba | Kalimba | Glock | Vibes | Celesta | Pluck | Pulse | Spiccato | Upright
            )
    }

    /// Spread of the start time in seconds, as people play.
    pub fn looseness(self) -> f64 {
        match self {
            Kick | Super | SynthBass | Pluck | Pulse | Sub | Lead => 0.001,
            _ if self.is_drum() => 0.0045,
            Strings | HighStrings | LowStrings | Choir | Pad | Glass => 0.014,
            _ => 0.007,
        }
    }

    /// How early to start so that a slow attack is heard on the beat.
    pub fn lead(self) -> f64 {
        match self {
            Strings | HighStrings | LowStrings | Choir | Tremolo => 0.05,
            Solo | Flute | Whistle => 0.03,
            Brass | LowBrass => 0.025,
            Pad | Glass => 0.08,
            Shaker | Brush => 0.012,
            _ => 0.0,
        }
    }

    /// Seconds for a struck note to die once let go.
    fn damping(self) -> f64 {
        match self {
            Piano | Felt => 0.32,
            EPiano => 0.2,
            Harp | Vibes | Kalimba | Glock | Celesta => 1.6,
            Nylon => 0.35,
            Upright => 0.14,
            Pluck | Pulse => 0.12,
            _ => 5.0,
        }
    }
}

/// Partials of a plucked or struck string.
struct StringSpec {
    stiff: f64,
    /// Where it is struck, as a part of its length.
    at: f64,
    slope: f64,
    /// Frequency where the partials fade.
    cut: f64,
    t60: f64,
    /// How much faster the upper partials fade.
    damp: f64,
    detune: f64,
    /// A slower second stage: its share and length.
    after: (f64, f64),
    spread: f64,
    attack: f64,
}

fn string(out: &mut Buf, rate: u32, p: f64, s: &StringSpec, rng: &mut Rng) {
    let f0 = midi(p);
    let mut list = vec![];
    let mut power = 0.0;
    for n in 1..=44 {
        let k = n as f64;
        let f = k * f0 * ((1.0 + s.stiff * k * k) / (1.0 + s.stiff)).sqrt();
        if f > (s.cut * 7.0).min(rate as f64 * 0.45) {
            break;
        }
        let a = ((PI * k * s.at).sin().abs() + 0.04) * k.powf(-s.slope) * (-f / s.cut).exp() * rng.range(0.85, 1.15);
        let t = s.t60 / (1.0 + s.damp * (k - 1.0) + (f / 4200.0).powi(2));
        power += a * a;
        let c = (s.detune / 1200.0).exp2();
        list.push(Mode1 { freq: f / c, amp: a * (1.0 - s.after.0), t60: t, pan: rng.bi() * s.spread });
        list.push(Mode1 { freq: f * c, amp: a * s.after.0, t60: t * s.after.1, pan: rng.bi() * s.spread });
    }
    let g = 1.0 / power.sqrt().max(1e-9);
    list.iter_mut().for_each(|m| m.amp *= g);
    modes(out, rate, &list, s.attack, rng);
}

/// One struck sound at full level. `v` changes the tone, not the level.
fn strike(inst: Inst, p: f64, v: f64, longest: f64, rate: u32, seed: u64) -> Buf {
    let secs = match inst {
        Piano | Felt => (15.0 * (-(p - 36.0) * 0.03).exp()).clamp(1.6, 11.0),
        Harp | Vibes => 4.5,
        EPiano => 5.0,
        Nylon | Glock | Kalimba | Celesta => 3.0,
        Upright | Marimba => 2.2,
        Crash => 4.5,
        Timpani | Taiko => 2.6,
        Pluck => 1.3,
        Thump | Tom | SnareBig => 1.4,
        _ => 0.8,
    };
    let secs = if inst.is_drum() { secs } else { f64::min(secs, longest) };
    let mut c = C::new(rate, secs, Rng::new(seed ^ ((p * 8.0) as u64) << 20 ^ (inst as u64) << 40));
    let mut b = c.zero();
    let f0 = midi(p);
    let up = |k: f64| (-(p - 60.0) * k).exp();
    macro_rules! add {
        ($src:expr, $at:expr, $g:expr) => {{
            let s = &$src;
            mix_at(&mut b, s, ($at * rate as f64) as i64, $g as f32);
        }};
    }
    match inst {
        Piano | Felt => {
            let felt = inst == Felt;
            let spec = StringSpec {
                stiff: 7e-5 * ((p - 36.0) * 0.07).exp(),
                at: 0.118,
                slope: if felt { 0.85 } else { 0.55 },
                cut: if felt { 380.0 + 1100.0 * v * v } else { 560.0 + 3000.0 * v.powf(1.6) } * (0.75 + 0.25 * (f0 / 262.0).powf(0.55)),
                t60: 18.0 * (-(p - 36.0) * 0.036).exp() * 0.42,
                damp: 0.075,
                detune: 0.55,
                after: (0.3, 2.3),
                spread: 0.35,
                attack: if felt { 0.006 } else { 0.0022 - 0.0008 * v },
            };
            string(&mut b, rate, p, &spec, &mut c.rng);
            // Hammer and action.
            add!(c.snap(210.0 + f0 * 0.25, 0.8, 0.055, if felt { 0.2 } else { 0.14 }), 0.0, 1.0);
            if !felt {
                add!(c.snap(1900.0, 0.8, 0.014, 0.12 * v), 0.0, 1.0);
            }
        }
        EPiano => {
            let bark = 0.2 + 0.55 * v * v;
            let t60 = 4.6 * up(0.022);
            let mut lp = Svf::new(1500.0 + 2600.0 * v, 0.6, rate);
            let (mut a, mut t) = (0.0f64, 0.0f64);
            for o in b.iter_mut() {
                let x = (TAU * a).sin() * fall(t, t60) * (0.72 + 0.28 * fall(t, 0.35));
                let tine = (TAU * a * 7.02).sin() * fall(t, 0.22 * up(0.02)) * 0.15 * v;
                let y = (x + bark * x * x * 0.8 - bark * 0.2 * fall(t, t60).powi(2) + tine) * smooth(t / 0.0025);
                *o = lp.tick([y as f32; 2], Mode::Low);
                a += f0 / rate as f64;
                t += 1.0 / rate as f64;
            }
            add!(c.snap(700.0, 0.8, 0.02, 0.1), 0.0, 1.0);
        }
        Nylon | Harp | Muted | Upright => {
            let spec = match inst {
                Nylon => StringSpec {
                    stiff: 3e-5,
                    at: 0.19,
                    slope: 0.95,
                    cut: 900.0 + 1700.0 * v,
                    t60: 3.2 * up(0.028),
                    damp: 0.22,
                    detune: 0.7,
                    after: (0.25, 1.4),
                    spread: 0.25,
                    attack: 0.0016,
                },
                Harp => StringSpec {
                    stiff: 2e-5,
                    at: 0.3,
                    slope: 0.9,
                    cut: 1100.0 + 2300.0 * v,
                    t60: 3.6 * up(0.026),
                    damp: 0.12,
                    detune: 0.5,
                    after: (0.3, 1.3),
                    spread: 0.3,
                    attack: 0.003,
                },
                Muted => StringSpec {
                    stiff: 6e-5,
                    at: 0.13,
                    slope: 0.6,
                    cut: 700.0 + 1900.0 * v,
                    t60: 0.42 * up(0.012),
                    damp: 0.12,
                    detune: 1.6,
                    after: (0.35, 1.5),
                    spread: 0.3,
                    attack: 0.001,
                },
                _ => StringSpec {
                    stiff: 5e-5,
                    at: 0.22,
                    slope: 0.9,
                    cut: 330.0 + 520.0 * v,
                    t60: 2.1 * (-(p - 36.0) * 0.03).exp(),
                    damp: 0.3,
                    detune: 0.8,
                    after: (0.3, 1.3),
                    spread: 0.05,
                    attack: 0.004,
                },
            };
            string(&mut b, rate, p, &spec, &mut c.rng);
            let (body, tap) = if inst == Upright { (95.0, 0.24) } else { (190.0, 0.12) };
            add!(c.snap(body, 1.6, 0.09, tap), 0.0, 1.0);
            add!(c.snap(2300.0, 0.8, 0.008, 0.16 * v), 0.0, 1.0);
        }
        Pizz => {
            // Four players, never quite together.
            for i in 0..4 {
                let mut one = silence(b.len());
                let spec = StringSpec {
                    stiff: 4e-5,
                    at: 0.17,
                    slope: 0.85,
                    cut: 700.0 + 1500.0 * v,
                    t60: 0.62 * up(0.02),
                    damp: 0.28,
                    detune: 1.0,
                    after: (0.2, 1.4),
                    spread: 0.2,
                    attack: 0.002,
                };
                string(&mut one, rate, p + c.rng.bell(0.05), &spec, &mut c.rng);
                let (x, late) = ((i as f64 - 1.5) * 0.4, c.rng.f() * 0.011);
                pan(&mut one, |_| x, rate);
                add!(one, late, 0.55);
            }
            add!(c.snap(330.0, 1.2, 0.04, 0.12), 0.0, 1.0);
        }
        Marimba | Kalimba | Glock | Vibes | Celesta => {
            let (ratios, amps, t60, tail): (&[f64], &[f64], f64, f64) = match inst {
                Marimba => (&[1.0, 3.93, 9.24], &[1.0, 0.22, 0.06], 1.15 * up(0.045), 0.28),
                Kalimba => (&[1.0, 2.0, 5.6, 9.1], &[1.0, 0.12, 0.12, 0.04], 1.9 * up(0.03), 0.35),
                Glock => (&[1.0, 2.76, 5.4, 8.93], &[1.0, 0.3, 0.13, 0.04], 2.6 * up(0.02).min(1.0), 0.5),
                Vibes => (&[1.0, 4.0, 10.1], &[1.0, 0.16, 0.03], 4.2 * up(0.025), 0.3),
                _ => (&[1.0, 2.0, 3.98, 6.6], &[1.0, 0.24, 0.13, 0.03], 1.7 * up(0.025), 0.6),
            };
            let mut list = vec![];
            for (i, (r, a)) in ratios.iter().zip(amps).enumerate() {
                let a = if i == 0 { *a } else { a * (0.35 + v) };
                let t = if i == 0 { t60 } else { t60 * tail / i as f64 };
                list.push(Mode1 { freq: f0 * r, amp: a * 0.6, t60: t, pan: c.rng.bi() * 0.25 });
                list.push(Mode1 { freq: f0 * r * 1.0007, amp: a * 0.4, t60: t, pan: c.rng.bi() * 0.25 });
            }
            modes(&mut b, rate, &list, if matches!(inst, Celesta | Vibes) { 0.0016 } else { 0.0008 }, &mut c.rng);
            add!(c.snap(if inst == Marimba { 520.0 } else { 2400.0 }, 0.9, 0.018, 0.09), 0.0, 1.0);
        }
        Pluck | Pulse => {
            let short = inst == Pulse;
            let w = Wave::saw();
            let mut voices: Vec<(f64, f64, f32, f32)> = [-0.07, 0.0, 0.07, 12.02]
                .iter()
                .map(|d| (c.rng.f(), midi(p + d) / rate as f64, 0.5 + 0.4 * (d * 12.0) as f32 * 0.6, 0.5 - 0.4 * (d * 12.0) as f32 * 0.6))
                .collect();
            voices[3] = (voices[3].0, voices[3].1, 0.22, 0.22);
            let (floor, reach, speed) = if short { (260.0, 900.0 + 2600.0 * v, 0.055) } else { (420.0, 1500.0 + 4300.0 * v, 0.1) };
            let mut lp = Svf::new(1000.0, 1.0, rate);
            let life = if short { 0.34 } else { 1.0 };
            for (i, o) in b.iter_mut().enumerate() {
                let t = i as f64 / rate as f64;
                if i % 16 == 0 {
                    lp.tune(floor + f0 * 1.5 + reach * (-t / speed).exp(), if short { 1.7 } else { 1.05 }, rate);
                }
                let mut x = [0f32; 2];
                for q in voices.iter_mut() {
                    let s = look(w.level(q.1), q.0);
                    q.0 = (q.0 + q.1).fract();
                    x[0] += s * q.2;
                    x[1] += s * q.3;
                }
                let g = (fall(t, life) * smooth(t / 0.002)) as f32;
                *o = lp.tick([x[0] * g, x[1] * g], Mode::Low);
            }
        }
        Spiccato => {
            for i in 0..6 {
                let cents = c.rng.bell(0.04);
                let mut one = c.osc(
                    0.5,
                    Some(Wave::bow()),
                    |t| midi(p + cents) * (1.0 + 0.004 * (-t / 0.02).exp()),
                    |t| smooth(t / 0.012) * fall(t - 0.035, 0.3 * up(0.008)),
                );
                let mut bow = c.pink(0.06);
                band_pass(&mut bow, rate, 2600.0, 0.6);
                mix_at(&mut one, &bow, 0, 0.28);
                let (x, late) = ((i as f64 - 2.5) * 0.3, c.rng.f() * 0.013);
                sweep(&mut one, rate, Mode::Low, |t| ((f0 * 2.0 + 900.0 + 2900.0 * v * (-t / 0.09).exp()).min(9000.0), 0.7));
                pan(&mut one, |_| x, rate);
                add!(one, late, 0.4);
            }
        }

        Kick => {
            let mut k = c.osc(
                0.5,
                None,
                |t| 47.0 + 170.0 * (-t / 0.011).exp() + 58.0 * (-t / 0.045).exp(),
                |t| smooth(t / 0.0008) * (0.65 * fall(t, 0.42) + 0.35 * fall(t, 0.16)),
            );
            saturate(&mut k, rate, 2.0, 0.05);
            add!(k, 0.0, 1.0);
            add!(c.snap(3400.0, 0.6, 0.012, 0.6 * v), 0.0, 1.0);
        }
        KickSoft => {
            add!(c.osc(0.5, None, |t| 50.0 + 60.0 * (-t / 0.022).exp(), |t| smooth(t / 0.003) * fall(t, 0.36)), 0.0, 1.0);
            add!(c.snap(420.0, 0.8, 0.03, 0.5 * v), 0.0, 1.0);
            add!(c.snap(1700.0, 0.8, 0.008, 0.2 * v), 0.0, 1.0);
        }
        KickDusty => {
            let mut k = c.osc(0.4, None, |t| 54.0 + 95.0 * (-t / 0.017).exp(), |t| smooth(t / 0.0015) * fall(t, 0.27));
            saturate(&mut k, rate, 2.6, 0.12);
            add!(k, 0.0, 1.0);
            add!(c.snap(900.0, 0.7, 0.03, 0.7), 0.0, 1.0);
            low_pass(&mut b, rate, 3600.0);
        }
        Snare | SnareDusty | SnareBig => {
            let (tone, len, wires): (f64, f64, f64) = match inst {
                SnareDusty => (185.0, 0.17, 2.6),
                SnareBig => (165.0, 0.42, 3.4),
                _ => (196.0, 0.2, 3.4),
            };
            let w = c.rng.range(0.98, 1.02);
            add!(c.osc(0.3, None, |t| tone * w * (1.0 + 0.5 * (-t / 0.012).exp()), |t| 0.62 * smooth(t / 0.0008) * fall(t, 0.16)), 0.0, 1.0);
            add!(c.osc(0.2, None, |t| tone * 1.72 * w * (1.0 + 0.3 * (-t / 0.01).exp()), |t| 0.3 * fall(t, 0.1)), 0.0, 1.0);
            let mut n = c.white(len * 1.3);
            high_pass_soft(&mut n, rate, 1300.0);
            low_pass(&mut n, rate, if inst == SnareDusty { 5200.0 } else { 9500.0 });
            gain(&mut n, |t| wires * (0.6 * fall(t, len) + 0.4 * fall(t, len * 0.3)) * smooth(t / 0.0008), rate);
            width(&mut n, 0.5);
            add!(n, 0.0, 0.5 + 0.35 * v);
            add!(c.snap(2300.0, 0.6, 0.01, 0.8 * v), 0.0, 1.0);
            if inst == SnareBig {
                add_reverb(&mut b, rate, Space { decay: 1.0, ..Space::PLATE }, 0.4, seed);
            }
        }
        Clap => {
            for (t, g) in [(0.0, 0.7), (0.011, 0.8), (0.021, 0.75), (0.032, 1.0)] {
                let len = if t > 0.03 { 0.17 } else { 0.022 };
                let mut n = c.white(len * 1.3);
                band_pass(&mut n, rate, 1450.0, 0.9);
                gain(&mut n, |t| fall(t, len) * smooth(t / 0.0006), rate);
                width(&mut n, 0.8);
                add!(n, t + c.rng.f() * 0.002, g * 2.2);
            }
            high_pass_soft(&mut b, rate, 500.0);
        }
        Snap => {
            add!(c.ring(0.12, 1950.0, &[1.0, 1.42, 2.3], 0.05, 0.3, 0.8), 0.0, 0.7);
            add!(c.snap(2500.0, 1.3, 0.05, 1.4), 0.0, 1.0);
            add!(c.snap(1200.0, 1.0, 0.012, 0.6), 0.0, 1.0);
        }
        Rim => {
            add!(c.ring(0.12, 1690.0, &[1.0, 1.47, 2.1], 0.045, 0.1, 0.8), 0.0, 1.0);
            add!(c.ring(0.1, 480.0, &[1.0, 1.9], 0.05, 0.1, 0.8), 0.0, 0.6);
            add!(c.snap(3000.0, 0.7, 0.006, 0.7), 0.0, 1.0);
        }
        Hat | HatOpen => {
            let len = if inst == Hat { 0.05 + 0.035 * v } else { 0.42 };
            // Six clashing square waves, as in old drum machines, under filtered noise.
            for f in [2050.0, 3010.0, 4170.0, 5230.0, 6350.0, 8110.0] {
                let q = c.rng.range(0.99, 1.01);
                add!(c.osc(len * 1.3, Some(Wave::square()), |_| f * q, |t| 0.16 * fall(t, len)), 0.0, 1.0);
            }
            let mut n = c.white(len * 1.3);
            gain(&mut n, |t| 1.1 * fall(t, len) * smooth(t / 0.0005), rate);
            width(&mut n, 0.6);
            add!(n, 0.0, 1.0);
            high_pass(&mut b, rate, 6400.0);
            low_pass(&mut b, rate, 13500.0);
        }
        Shaker => {
            let mut n = c.white(0.14);
            let peak = 0.022 + 0.012 * (1.0 - v);
            gain(&mut n, |t| if t < peak { (t / peak).powf(1.6) } else { fall(t - peak, 0.075) }, rate);
            band_pass(&mut n, rate, 7200.0, 0.8);
            high_pass_soft(&mut n, rate, 3500.0);
            width(&mut n, 0.6);
            add!(n, 0.0, 2.0);
        }
        Tambourine => {
            for _ in 0..7 {
                let (f, late) = (c.rng.range(5200.0, 9800.0), c.rng.f() * 0.018);
                add!(c.ring(0.25, f, &[1.0, 1.31, 1.62], 0.13, 0.6, 0.4), late, 0.16);
            }
            let mut n = c.white(0.16);
            high_pass(&mut n, rate, 5200.0);
            gain(&mut n, |t| fall(t, 0.11) * smooth(t / 0.002), rate);
            add!(n, 0.0, 0.7);
        }
        Tom => {
            add!(c.osc(1.0, None, |t| f0 * (1.0 + 0.45 * (-t / 0.035).exp()), |t| smooth(t / 0.001) * fall(t, 0.62)), 0.0, 1.0);
            add!(c.osc(0.5, None, |t| f0 * 1.52 * (1.0 + 0.2 * (-t / 0.03).exp()), |t| 0.35 * fall(t, 0.28)), 0.0, 1.0);
            add!(c.snap(1500.0, 0.6, 0.02, 0.6 * v), 0.0, 1.0);
        }
        Taiko => {
            let mut d = c.osc(2.4, None, |t| f0 * (1.0 + 0.55 * (-t / 0.03).exp()), |t| smooth(t / 0.0015) * (0.6 * fall(t, 1.3) + 0.4 * fall(t, 0.4)));
            saturate(&mut d, rate, 1.7, 0.08);
            add!(d, 0.0, 1.0);
            add!(c.ring(0.8, f0, &[1.59, 2.14, 2.65, 3.16, 3.6], 0.42, 0.5, 0.6), 0.0, 0.3);
            add!(c.snap(900.0, 0.6, 0.05, 1.3 * v), 0.0, 1.0);
            add!(c.snap(2900.0, 0.7, 0.014, 0.8 * v * v), 0.0, 1.0);
        }
        Timpani => {
            add!(c.osc(2.4, None, |t| f0 * (1.0 + 0.05 * (-t / 0.05).exp()), |t| smooth(t / 0.003) * fall(t, 2.0)), 0.0, 1.0);
            add!(c.ring(2.0, f0, &[1.5, 1.98, 2.44], 1.2, 0.4, 0.5), 0.0, 0.35);
            add!(c.snap(260.0, 0.8, 0.06, 0.8), 0.0, 1.0);
        }
        Crash => {
            let w = c.rng.range(0.95, 1.05);
            add!(cymbal(&mut c, 4.4, w, 3.4), 0.0, 1.0);
        }
        Brush => {
            let mut n = c.pink(0.3);
            band_pass(&mut n, rate, 3400.0, 0.5);
            gain(&mut n, |t| 2.0 * if t < 0.03 { t / 0.03 } else { fall(t - 0.03, 0.2) }, rate);
            add!(n, 0.0, 1.0);
        }
        Woodblock => {
            add!(c.ring(0.2, f0, &[1.0, 2.43, 3.9], 0.07, 0.2, 1.0), 0.0, 1.0);
            add!(c.snap(2600.0, 0.8, 0.005, 0.5), 0.0, 1.0);
        }
        _ => {
            // A soft, deep pulse such as a hand on a large drum.
            add!(c.osc(1.2, None, |t| 43.0 + 34.0 * (-t / 0.03).exp(), |t| smooth(t / 0.004) * fall(t, 0.75)), 0.0, 1.0);
            add!(c.snap(170.0, 0.8, 0.12, 0.7), 0.0, 1.0);
        }
    }
    b
}

/// A group of players on a held note.
struct Hold {
    wave: &'static Wave,
    players: usize,
    /// Cents.
    detune: f64,
    vibrato: f64,
    attack: f64,
    release: f64,
    /// Cut-off for a note at pitch `f0`: base, share of f0, and how much the envelope and touch open it.
    cut: (f64, f64, f64),
    spread: f64,
    breath: f64,
    sub: f64,
}

fn hold(inst: Inst, n: &Note, rate: u32, seed: u64) -> Buf {
    let saw = Wave::saw();
    let bow = Wave::bow();
    let short = (n.d * 0.45).max(0.02);
    let s = match inst {
        Strings => Hold {
            wave: bow,
            players: 7,
            detune: 7.0,
            vibrato: 7.0,
            attack: 0.28f64.min(short),
            release: 0.5,
            cut: (700.0, 1.8, 3600.0),
            spread: 0.85,
            breath: 0.02,
            sub: 0.0,
        },
        HighStrings => Hold {
            wave: bow,
            players: 7,
            detune: 7.0,
            vibrato: 10.0,
            attack: 0.12f64.min(short),
            release: 0.4,
            cut: (1200.0, 1.9, 5000.0),
            spread: 0.8,
            breath: 0.022,
            sub: 0.0,
        },
        LowStrings => Hold {
            wave: bow,
            players: 5,
            detune: 5.0,
            vibrato: 4.0,
            attack: 0.16f64.min(short),
            release: 0.35,
            cut: (260.0, 2.2, 1200.0),
            spread: 0.45,
            breath: 0.015,
            sub: 0.0,
        },
        Tremolo => Hold {
            wave: bow,
            players: 8,
            detune: 9.0,
            vibrato: 3.0,
            attack: 0.3f64.min(short),
            release: 0.35,
            cut: (800.0, 1.8, 4200.0),
            spread: 0.9,
            breath: 0.03,
            sub: 0.0,
        },
        Solo => Hold {
            wave: bow,
            players: 2,
            detune: 3.0,
            vibrato: 15.0,
            attack: 0.1f64.min(short),
            release: 0.28,
            cut: (800.0, 2.0, 3400.0),
            spread: 0.25,
            breath: 0.018,
            sub: 0.0,
        },
        Choir => Hold {
            wave: saw,
            players: 7,
            detune: 11.0,
            vibrato: 14.0,
            attack: 0.4f64.min(short),
            release: 0.65,
            cut: (900.0, 1.0, 2000.0),
            spread: 0.9,
            breath: 0.07,
            sub: 0.0,
        },
        Brass => Hold {
            wave: saw,
            players: 4,
            detune: 6.0,
            vibrato: 3.0,
            attack: 0.075f64.min(short),
            release: 0.22,
            cut: (260.0, 1.4, 3000.0),
            spread: 0.6,
            breath: 0.008,
            sub: 0.0,
        },
        LowBrass => Hold {
            wave: saw,
            players: 4,
            detune: 6.0,
            vibrato: 2.0,
            attack: 0.06f64.min(short),
            release: 0.25,
            cut: (160.0, 2.0, 1900.0),
            spread: 0.5,
            breath: 0.008,
            sub: 0.25,
        },
        Pad => Hold {
            wave: saw,
            players: 4,
            detune: 8.0,
            vibrato: 0.0,
            attack: 0.7f64.min(short),
            release: 1.1,
            cut: (380.0, 1.3, 900.0),
            spread: 0.9,
            breath: 0.0,
            sub: 0.0,
        },
        Lead => Hold {
            wave: saw,
            players: 3,
            detune: 7.0,
            vibrato: 9.0,
            attack: 0.008,
            release: 0.14,
            cut: (900.0, 2.0, 4200.0),
            spread: 0.45,
            breath: 0.0,
            sub: 0.2,
        },
        Super => Hold {
            wave: saw,
            players: 7,
            detune: 13.0,
            vibrato: 0.0,
            attack: 0.006,
            release: 0.12,
            cut: (1200.0, 2.0, 6000.0),
            spread: 1.0,
            breath: 0.0,
            sub: 0.0,
        },
        SynthBass => Hold {
            wave: saw,
            players: 2,
            detune: 5.0,
            vibrato: 0.0,
            attack: 0.004,
            release: 0.05,
            cut: (110.0, 1.6, 900.0),
            spread: 0.0,
            breath: 0.0,
            sub: 0.75,
        },
        Sub => Hold {
            wave: Wave::triangle(),
            players: 1,
            detune: 0.0,
            vibrato: 0.0,
            attack: 0.012,
            release: 0.09,
            cut: (200.0, 2.0, 100.0),
            spread: 0.0,
            breath: 0.0,
            sub: 0.0,
        },
        _ => Hold {
            wave: Wave::triangle(),
            players: 1,
            detune: 0.0,
            vibrato: 10.0,
            attack: 0.05f64.min(short),
            release: 0.14,
            cut: (1200.0, 2.5, 3000.0),
            spread: 0.0,
            breath: 0.05,
            sub: 0.0,
        },
    };
    if inst == Glass {
        return glass(n, rate, seed);
    }
    let sr = rate as f64;
    let mut rng = Rng::new(seed);
    let f0 = midi(n.p);
    let len = ((n.d + s.release * 1.15) * sr) as usize;
    let mut out = silence(len);
    struct Player {
        ph: f64,
        cents: f64,
        hz: f64,
        at: f64,
        gl: f32,
        gr: f32,
        drift: Drift,
        late: f64,
        trem: f64,
        step: f64,
    }
    let mut group: Vec<Player> = (0..s.players)
        .map(|i| {
            let x = if s.players == 1 { 0.0 } else { (i as f64 / (s.players - 1) as f64 * 2.0 - 1.0) * s.spread };
            let a = (x + 1.0) * PI / 4.0;
            let even = if s.players == 1 { 0.0 } else { i as f64 / (s.players - 1) as f64 * 2.0 - 1.0 };
            Player {
                ph: rng.f(),
                cents: s.detune * (0.7 * even + 0.3 * rng.bi()),
                hz: rng.range(4.8, 6.1),
                at: rng.f(),
                gl: (a.cos() * 1.414) as f32,
                gr: (a.sin() * 1.414) as f32,
                drift: Drift::new(&mut rng),
                late: rng.f() * s.attack * 0.25,
                trem: rng.range(10.5, 13.5),
                step: f0 / sr,
            }
        })
        .collect();
    let level = 1.0 / (s.players as f64).sqrt();
    let mut lp = Svf::new(1000.0, 0.62, rate);
    let mut air = Svf::new((f0 * 2.0).clamp(1200.0, 5000.0), 0.8, rate);
    let mut noise = rng.next() | 1;
    let reed = matches!(inst, Flute | Whistle);
    let brass = matches!(inst, Brass | LowBrass);
    let mut sub = 0.0f64;
    let table = s.wave.level(f0 * 1.03 / sr);
    const BLOCK: usize = 32;
    let env = |t: f64| -> f64 {
        let up = smooth(t / s.attack);
        let body = match inst {
            // A push at the start, then a hold that breathes.
            Brass | LowBrass => 0.72 + 0.28 * (-(t - s.attack).max(0.0) / 0.35).exp(),
            SynthBass => 0.6 + 0.4 * (-t / 0.12).exp(),
            Super | Lead => 0.8 + 0.2 * (-t / 0.1).exp(),
            Strings | Choir | HighStrings | LowStrings | Solo => 0.86 + 0.14 * (PI * (t / n.d.max(0.1)).min(1.0)).sin(),
            _ => 1.0,
        };
        let down = if t > n.d { fall(t - n.d, s.release * 1.1) * smooth((n.d + s.release * 1.15 - t) / (s.release * 0.3)) } else { 1.0 };
        up * body * down
    };
    let mut g0 = 0.0;
    for (i, part) in out.chunks_mut(BLOCK).enumerate() {
        let t = (i * BLOCK) as f64 / sr;
        let e = env(t);
        let open = match inst {
            SynthBass => (-t / 0.09).exp() * 0.8 + 0.2,
            Pad => 0.75 + 0.25 * (TAU * (t * 0.11 + group[0].at)).sin(),
            _ => e,
        };
        lp.tune((s.cut.0 + s.cut.1 * f0 + s.cut.2 * open * (0.25 + 0.9 * n.v)).min(15000.0), if inst == SynthBass { 1.1 } else { 0.62 }, rate);
        for q in group.iter_mut() {
            // Vibrato grows after the note has settled.
            let vib = s.vibrato * smooth((t - 0.18) / 0.5) * (TAU * (q.hz * t + q.at)).sin();
            let scoop = if brass {
                -45.0 * (-t / 0.035).exp()
            } else if inst == Whistle {
                -60.0 * (-t / 0.03).exp()
            } else {
                0.0
            };
            let wander = if s.detune > 0.0 { 2.0 * q.drift.at(t * 2.3) } else { 0.0 };
            q.step = f0 * ((q.cents + vib + scoop + wander) / 1200.0).exp2() / sr;
        }
        let g1 = env(t + BLOCK as f64 / sr) * level;
        for (j, o) in part.iter_mut().enumerate() {
            let g = lerp(g0, g1, j as f64 / BLOCK as f64) as f32;
            let mut x = [0f32; 2];
            for q in group.iter_mut() {
                let mut v = look(table, q.ph);
                q.ph += q.step;
                if q.ph >= 1.0 {
                    q.ph -= 1.0;
                }
                if inst == Tremolo {
                    let w = (TAU * (q.trem * (t + q.late + j as f64 / sr) + q.at)).sin() as f32;
                    v *= 0.62 + 0.38 * w;
                }
                x[0] += v * q.gl;
                x[1] += v * q.gr;
            }
            if s.sub > 0.0 {
                let v = (TAU * sub).sin() as f32 * (s.sub * s.players as f64 * 0.6) as f32;
                sub += f0 / sr * if inst == Lead { 0.5 } else { 1.0 };
                sub -= sub.floor();
                x[0] += v;
                x[1] += v;
            }
            if s.breath > 0.0 {
                noise ^= noise << 13;
                noise ^= noise >> 7;
                noise ^= noise << 17;
                let w = (noise >> 40) as f32 / 8_388_608.0 - 1.0;
                let w2 = (noise >> 16 & 0xFF_FFFF) as f32 / 8_388_608.0 - 1.0;
                let y = air.tick([w, w2], Mode::Band);
                let k = (s.breath * s.players as f64 * if reed { 4.0 } else { 3.0 }) as f32;
                x[0] += y[0] * k;
                x[1] += y[1] * k;
            }
            *o = lp.tick([x[0] * g, x[1] * g], Mode::Low);
        }
        g0 = g1;
    }
    out
}

/// Soft partials that come and go on their own.
fn glass(n: &Note, rate: u32, seed: u64) -> Buf {
    let mut rng = Rng::new(seed);
    let (sr, f0) = (rate as f64, midi(n.p));
    let release = 1.8;
    let mut out = silence(((n.d + release) * sr) as usize);
    let attack = 0.9f64.min(n.d * 0.5);
    for (r, a) in [(1.0, 0.7), (1.0, 0.5), (2.0, 0.3), (3.0, 0.14), (4.0, 0.09), (6.0, 0.035)] {
        let d = Drift::new(&mut rng);
        let x = rng.bi() * 0.9;
        let an = (x + 1.0) * PI / 4.0;
        let (gl, gr) = (an.cos() * 1.3, an.sin() * 1.3);
        let f = f0 * r * (rng.bell(1.6) / 1200.0).exp2();
        let (s, c) = (TAU * f / sr).sin_cos();
        let (mut re, mut im) = (1.0f64, 0.0f64);
        for (i, part) in out.chunks_mut(64).enumerate() {
            let t = (i * 64) as f64 / sr;
            let g = a * (0.55 + 0.45 * d.at(t * 0.55)) * smooth(t / attack) * if t > n.d { smooth(1.0 - (t - n.d) / release).powi(2) } else { 1.0 };
            let m = 1.0 / (re * re + im * im).sqrt();
            (re, im) = (re * m, im * m);
            for o in part {
                o[0] += (im * g * gl) as f32;
                o[1] += (im * g * gr) as f32;
                (re, im) = (re * c - im * s, re * s + im * c);
            }
        }
    }
    // The block steps are far below hearing once smoothed.
    let mut lp = Svf::new(5200.0, 0.6, rate);
    out.iter_mut().for_each(|x| *x = lp.tick(*x, Mode::Low));
    out
}

/// Plays notes, times in seconds, into a buffer of `len` frames.
pub fn play(inst: Inst, notes: &[Note], rate: u32, len: usize, seed: u64) -> Buf {
    let mut out = silence(len);
    let sr = rate as f64;
    if !inst.struck() {
        for (g, group) in notes.chunks(16).enumerate() {
            let done: Vec<Buf> =
                group.par_iter().enumerate().map(|(i, n)| hold(inst, n, rate, seed ^ ((g * 16 + i) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))).collect();
            for (n, b) in group.iter().zip(done) {
                mix_at(&mut out, &b, (n.t * sr).round() as i64, touch(n.v) as f32);
            }
        }
        return out;
    }
    let takes: u64 = if inst.is_drum() || inst == Spiccato { 4 } else { 1 };
    let key = |i: usize, n: &Note| ((n.p * 4.0).round() as i64, ((n.v * 4.0).ceil() as i64).clamp(1, 4), i as u64 % takes);
    let mut keys: Vec<_> = notes.iter().enumerate().map(|(i, n)| key(i, n)).collect();
    keys.sort();
    keys.dedup();
    let need = notes.iter().map(|n| n.d).fold(0.0, f64::max) + inst.damping();
    let made: HashMap<_, Buf> =
        keys.par_iter().map(|k| (*k, strike(inst, k.0 as f64 / 4.0, k.1 as f64 / 4.0 - 0.06, need, rate, seed ^ k.2.wrapping_mul(0x51_7C_C1_B7)))).collect();
    let longest = made.values().map(|b| b.len()).max().unwrap_or(0);
    let mut order: Vec<(i64, usize)> = notes.iter().enumerate().map(|(i, n)| ((n.t * sr).round() as i64, i)).collect();
    order.sort();
    let part = rate as usize * 2;
    let tail = if inst.is_drum() { 0.0 } else { inst.damping() };
    out.par_chunks_mut(part).enumerate().for_each(|(c, out)| {
        let (from, to) = ((c * part) as i64, (c * part + out.len()) as i64);
        let first = order.partition_point(|o| o.0 < from - longest as i64);
        for (at, i) in order[first..].iter().take_while(|o| o.0 < to) {
            let n = &notes[*i];
            let s = &made[&key(*i, n)];
            let g = touch(n.v) as f32;
            let off = if tail > 0.0 { *at + (n.d * sr) as i64 } else { i64::MAX / 2 };
            let end = (*at + s.len() as i64).min(to).min(off.saturating_add((tail * sr) as i64));
            let mut k = (*at).max(from);
            let k1 = end.min(off).max(k);
            while k < k1 {
                let (x, o) = (s[(k - at) as usize], &mut out[(k - from) as usize]);
                o[0] += x[0] * g;
                o[1] += x[1] * g;
                k += 1;
            }
            while k < end {
                let q = 1.0 - (k - off) as f32 / (tail * sr) as f32;
                let g = g * q * q * q;
                let (x, o) = (s[(k - at) as usize], &mut out[(k - from) as usize]);
                o[0] += x[0] * g;
                o[1] += x[1] * g;
                k += 1;
            }
        }
    });
    out
}

/// What the instrument's body, amplifier or room adds, applied to the whole part.
pub fn body(inst: Inst, b: &mut Buf, rate: u32) {
    let bells = |b: &mut Buf, list: &[(f64, f64, f64)]| list.iter().for_each(|(f, g, q)| Biquad::bell(*f, *g, *q, rate).run(b));
    match inst {
        Strings | HighStrings | Tremolo | Spiccato => {
            bells(b, &[(290.0, 2.0, 1.2), (1150.0, 2.0, 0.9), (2700.0, -3.0, 0.9)]);
            Biquad::shelf(6500.0, -4.0, true, rate).run(b);
        }
        LowStrings | Solo => bells(b, &[(220.0, 2.0, 1.0), (700.0, 1.5, 1.0), (2500.0, -3.0, 0.8)]),
        Choir => {
            // The shape of a mouth on "ah".
            let dry = b.clone();
            let mut sum = silence(b.len());
            for (f, q, g) in [(640.0, 5.0, 1.0), (1080.0, 7.0, 0.55), (2650.0, 9.0, 0.2), (3300.0, 9.0, 0.12)] {
                let mut one = dry.clone();
                band_pass(&mut one, rate, f, q);
                mix_at(&mut sum, &one, 0, (g * 2.4) as f32);
            }
            let mut low = dry;
            low_pass(&mut low, rate, 480.0);
            mix_at(&mut sum, &low, 0, 0.4);
            *b = sum;
        }
        Brass | LowBrass => {
            saturate(b, rate, 1.3, 0.05);
            bells(b, &[(480.0, 2.0, 1.0), (1500.0, 2.0, 1.2), (3600.0, -3.0, 0.8)]);
        }
        EPiano => {
            saturate(b, rate, 1.4, 0.08);
            pan(b, |t| 0.28 * (TAU * 4.6 * t).sin(), rate);
            bells(b, &[(240.0, -2.0, 0.8), (1400.0, 1.5, 1.0)]);
        }
        Vibes => pan(b, |t| 0.3 * (TAU * 5.2 * t).sin(), rate),
        Piano | Felt => bells(b, &[(180.0, 1.0, 0.8), (330.0, -2.0, 0.9), (2600.0, 1.0, 0.8)]),
        Nylon | Muted => bells(b, &[(200.0, 1.5, 1.2), (420.0, -1.5, 1.0), (2800.0, 1.5, 0.8)]),
        Upright => {
            saturate(b, rate, 1.5, 0.08);
            bells(b, &[(700.0, 2.0, 0.8)]);
        }
        SynthBass => saturate(b, rate, 1.7, 0.06),
        Sub => saturate(b, rate, 1.6, 0.1),
        _ => {}
    }
}
