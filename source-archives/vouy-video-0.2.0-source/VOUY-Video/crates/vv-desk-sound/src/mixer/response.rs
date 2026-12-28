//! What tone and level effects do, as curves to draw, and the spectrum behind them.

use std::f64::consts::PI;

use vv_core::model::Effect;
use vv_core::registry;

/// A setting of an effect at a frame, as a number.
pub fn number(e: &Effect, key: &str, frame: f64, fps: f64) -> f64 {
    registry::audio_effect(&e.kind).map_or(0., |d| d.value(&e.params, key, frame, fps).num())
}

/// The settings of the equaliser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eq {
    pub low_cut: f64,
    /// Frequency and gain.
    pub low: [f64; 2],
    /// Frequency, gain and width.
    pub mid1: [f64; 3],
    pub mid2: [f64; 3],
    pub high: [f64; 2],
    pub high_cut: f64,
}

impl Eq {
    pub fn read(e: &Effect, frame: f64, fps: f64) -> Eq {
        let n = |key| number(e, key, frame, fps);
        Eq {
            low_cut: n("low_cut"),
            low: [n("low_freq"), n("low_gain")],
            mid1: [n("mid1_freq"), n("mid1_gain"), n("mid1_q")],
            mid2: [n("mid2_freq"), n("mid2_gain"), n("mid2_q")],
            high: [n("high_freq"), n("high_gain")],
            high_cut: n("high_cut"),
        }
    }

    /// The change in dB at a frequency, for sound at `rate`.
    pub fn db(&self, hz: f64, rate: f64) -> f64 {
        let warped = |f: f64| (PI * f.min(rate * 0.499) / rate).tan();
        let mut out = 0.;
        if self.low_cut > 20.01 {
            out -= 10. * (1. + (warped(self.low_cut) / warped(hz)).powi(8)).log10();
        }
        if self.high_cut < 19990. {
            out -= 10. * (1. + (warped(hz) / warped(self.high_cut)).powi(8)).log10();
        }
        out += signed(self.low[1], |a| {
            let x = (hz / self.low[0]).powi(2);
            a * a * ((a - x).powi(2) + 2. * a * x) / ((1. - a * x).powi(2) + 2. * a * x)
        });
        out += signed(self.high[1], |a| {
            let x = (hz / self.high[0]).powi(2);
            a * a * ((1. - a * x).powi(2) + 2. * a * x) / ((a - x).powi(2) + 2. * a * x)
        });
        for [f, gain, q] in [self.mid1, self.mid2] {
            out += signed(gain, |a| {
                let x = hz / f;
                let y = (1. - x * x).powi(2);
                (y + (x * a / q).powi(2)) / (y + (x / (a * q)).powi(2))
            });
        }
        out
    }
}

/// A cut is the mirror of the same boost.
fn signed(gain: f64, power: impl Fn(f64) -> f64) -> f64 {
    if gain.abs() < 0.001 { 0. } else { (10. * power(10f64.powf(gain.abs() / 40.)).log10()).copysign(gain) }
}

/// How an effect maps the level that goes in to the one that comes out, in dB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transfer {
    Compressor { threshold: f64, ratio: f64, knee: f64, makeup: f64, mix: f64 },
    Limiter { ceiling: f64, gain: f64 },
    Gate { threshold: f64, range: f64 },
}

impl Transfer {
    pub fn read(e: &Effect, frame: f64, fps: f64) -> Option<Transfer> {
        let n = |key| number(e, key, frame, fps);
        Some(match e.kind.as_str() {
            "compressor" => {
                Transfer::Compressor { threshold: n("threshold"), ratio: n("ratio").max(1.), knee: n("knee"), makeup: n("makeup"), mix: n("mix") / 100. }
            }
            "limiter" => Transfer::Limiter { ceiling: n("ceiling"), gain: n("gain") },
            "gate" => Transfer::Gate { threshold: n("threshold"), range: n("range") },
            _ => return None,
        })
    }

    pub fn out(&self, level: f64) -> f64 {
        match *self {
            Transfer::Compressor { threshold, ratio, knee, makeup, mix } => {
                let over = level - threshold;
                let slope = 1. - 1. / ratio;
                let cut = if over <= -knee / 2. {
                    0.
                } else if over < knee / 2. {
                    slope * (over + knee / 2.).powi(2) / (2. * knee)
                } else {
                    slope * over
                };
                let wet = 10f64.powf((makeup - cut) / 20.);
                level + 20. * (wet * mix + (1. - mix)).max(1e-6).log10()
            }
            Transfer::Limiter { ceiling, gain } => (level + gain).min(ceiling),
            Transfer::Gate { threshold, range } => {
                if level >= threshold {
                    level
                } else {
                    level + range
                }
            }
        }
    }

    pub fn threshold(&self) -> f64 {
        match *self {
            Transfer::Compressor { threshold, .. } | Transfer::Gate { threshold, .. } => threshold,
            Transfer::Limiter { ceiling, gain } => ceiling - gain,
        }
    }
}

/// The lowest and the highest frequency of the graph.
pub const LOW: f64 = 20.;
pub const HIGH: f64 = 20000.;

/// Where a frequency stands on the graph, from 0 to 1.
pub fn place(hz: f64) -> f64 {
    ((hz / LOW).ln() / (HIGH / LOW).ln()).clamp(0., 1.)
}

pub fn hz_at(place: f64) -> f64 {
    LOW * (HIGH / LOW).powf(place.clamp(0., 1.))
}

/// Samples for one spectrum.
pub const WINDOW: usize = 4096;

fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (wi, wr) = (-2. * PI / len as f64).sin_cos();
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1., 0.);
            for k in start..start + len / 2 {
                let m = k + len / 2;
                let (xr, xi) = (re[m] * cr - im[m] * ci, re[m] * ci + im[m] * cr);
                (re[m], im[m]) = (re[k] - xr, im[k] - xi);
                (re[k], im[k]) = (re[k] + xr, im[k] + xi);
                (cr, ci) = (cr * wr - ci * wi, cr * wi + ci * wr);
            }
        }
        len *= 2;
    }
}

/// The level of mono sound in `bands` steps from [`LOW`] to [`HIGH`], in dB. A full-scale sine reads 0. Needs [`WINDOW`]
/// samples.
pub fn spectrum(mono: &[f32], rate: f64, bands: usize) -> Vec<f32> {
    if mono.len() < WINDOW {
        return vec![-120.; bands];
    }
    let mut re: Vec<f64> =
        mono[mono.len() - WINDOW..].iter().enumerate().map(|(i, x)| *x as f64 * (0.5 - 0.5 * (2. * PI * i as f64 / WINDOW as f64).cos())).collect();
    let mut im = vec![0.; WINDOW];
    fft(&mut re, &mut im);
    let power: Vec<f64> = (0..WINDOW / 2).map(|i| (re[i] * re[i] + im[i] * im[i]) * (4. / WINDOW as f64).powi(2)).collect();
    let bin = |hz: f64| hz * WINDOW as f64 / rate;
    (0..bands)
        .map(|b| {
            let (from, to) = (bin(hz_at(b as f64 / bands as f64)), bin(hz_at((b + 1) as f64 / bands as f64)));
            let p = if to - from < 1. {
                let at = ((from + to) / 2.).min(WINDOW as f64 / 2. - 1.001);
                let i = at as usize;
                power[i] + (power[i + 1] - power[i]) * at.fract()
            } else {
                let last = (to as usize).min(power.len() - 1);
                power[(from as usize).min(last)..=last].iter().copied().fold(0., f64::max)
            };
            10. * p.max(1e-12).log10() as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::value::{Param, ParamMap};
    use vv_engine::audio::effects;

    const RATE: u32 = 48000;

    fn effect(kind: &str, params: &[(&str, f64)]) -> Effect {
        let params: ParamMap = params.iter().map(|(k, v)| (k.to_string(), Param::from(*v))).collect();
        Effect { id: 1, kind: kind.into(), enabled: true, params, masks: vec![] }
    }

    fn sine(hz: f64, level: f64, n: usize) -> Vec<f32> {
        (0..n).flat_map(|i| [(2. * PI * hz * i as f64 / RATE as f64).sin() as f32 * 10f64.powf(level / 20.) as f32; 2]).collect()
    }

    /// The level of the last quarter of a sine after the real effect.
    fn heard(e: &Effect, hz: f64, level: f64) -> f64 {
        let mut s = sine(hz, level, RATE as usize);
        let mut unit = effects::create(e, RATE).unwrap();
        for (i, b) in s.chunks_mut(1024).enumerate() {
            unit.process(b, None, &e.params, i as f64, 25.);
        }
        let end = &s[s.len() * 3 / 4..];
        let mean = end.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / end.len() as f64;
        10. * (mean * 2.).log10()
    }

    #[test]
    fn the_drawn_response_is_the_one_heard() {
        let e = effect(
            "eq",
            &[
                ("low_cut", 60.),
                ("low_freq", 150.),
                ("low_gain", 6.),
                ("mid1_freq", 600.),
                ("mid1_gain", -9.),
                ("mid1_q", 2.),
                ("mid2_freq", 3000.),
                ("mid2_gain", 5.),
                ("high_freq", 7000.),
                ("high_gain", -4.),
                ("high_cut", 14000.),
            ],
        );
        let eq = Eq::read(&e, 0., 25.);
        for hz in [45., 100., 250., 600., 900., 3000., 5000., 9000., 14000.] {
            let (drawn, real) = (eq.db(hz, RATE as f64), heard(&e, hz, -20.) + 20.);
            assert!((drawn - real).abs() < 0.6, "{hz} Hz is drawn at {drawn:.2} dB and heard at {real:.2} dB");
        }
    }

    #[test]
    fn a_flat_equaliser_draws_a_flat_line() {
        let eq = Eq::read(&effect("eq", &[]), 0., 25.);
        assert!([20., 100., 1000., 20000.].iter().all(|hz| eq.db(*hz, 48000.).abs() < 1e-9));
    }

    #[test]
    fn the_transfer_curve_matches_the_compressor() {
        let e = effect("compressor", &[("threshold", -24.), ("ratio", 4.), ("knee", 6.), ("makeup", 3.), ("attack", 1.), ("release", 400.)]);
        let t = Transfer::read(&e, 0., 25.).unwrap();
        for level in [-40., -24., -12., -3.] {
            let (drawn, real) = (t.out(level), heard(&e, 1000., level));
            assert!((drawn - real).abs() < 1., "{level} dB is drawn at {drawn:.2} and heard at {real:.2}");
        }
    }

    #[test]
    fn limiter_and_gate_curves_turn_at_their_level() {
        let l = Transfer::Limiter { ceiling: -1., gain: 6. };
        assert_eq!((l.out(-20.), l.out(0.), l.threshold()), (-14., -1., -7.));
        let g = Transfer::Gate { threshold: -40., range: -30. };
        assert_eq!((g.out(-39.), g.out(-50.)), (-39., -80.));
    }

    #[test]
    fn the_spectrum_finds_a_tone_and_its_level() {
        let mono: Vec<f32> = sine(1000., -6., WINDOW).chunks_exact(2).map(|f| f[0]).collect();
        let s = spectrum(&mono, RATE as f64, 100);
        let (top, level) = s.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
        assert!((hz_at((top as f64 + 0.5) / 100.) / 1000. - 1.).abs() < 0.08);
        assert!((level + 6.).abs() < 1.5, "{level}");
        assert!(s[10] < -60.);
    }

    #[test]
    fn frequencies_go_there_and_back() {
        for hz in [20., 440., 20000.] {
            assert!((hz_at(place(hz)) - hz).abs() < 0.01);
        }
    }
}
