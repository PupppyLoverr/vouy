//! Audio effects from `vv_core::registry::AUDIO_EFFECTS`.

mod clean;
mod dynamics;
mod pitch;
mod room;
mod space;
mod tone;

use std::sync::Arc;
use vv_core::registry::{self, Def, ParamKind};
use vv_core::{Effect, ParamMap, Value};

/// What an effect may know about the whole sound before it starts. The mixer measures it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Learned {
    /// Power of the steady noise in each band of [`noise_size`] / 2 + 1 bands. Empty when no quiet part was found.
    pub noise: Vec<f32>,
    /// Gated loudness in LUFS.
    pub loudness: Option<f64>,
    /// Several notes at once, as in most music. Speech and solo lines are not.
    pub polyphonic: bool,
}

/// One running effect. Settings are read again for every block.
pub trait Processor: Send {
    /// `sidechain` is another track's sound, for ducking. `frame` is the frame for animated settings.
    fn process(&mut self, block: &mut [f32], sidechain: Option<&[f32]>, params: &ParamMap, frame: f64, fps: f64);
    /// Samples of delay the effect adds. The mixer makes up for it.
    fn latency(&self) -> usize {
        0
    }
    /// Forgets the past. The next block starts at sample `at` of the sequence.
    fn seek(&mut self, at: i64) {
        let _ = at;
    }
    /// Samples of sound the effect needs before its output is right after a seek.
    fn settle(&self) -> usize {
        0
    }
    /// Samples the effect may go on sounding after its input stops.
    fn tail(&self) -> usize {
        0
    }
    /// Samples the sidechain should run ahead of the sound, so that ducking starts in time.
    fn sidechain_lead(&self) -> usize {
        0
    }
    /// Takes measurements of the whole sound, when [`learns`] says the effect wants them.
    fn learn(&mut self, learned: Arc<Learned>) {
        let _ = learned;
    }
}

pub fn create(effect: &Effect, rate: u32) -> Option<Box<dyn Processor>> {
    let def = registry::audio_effect(&effect.kind)?;
    let rate = rate.max(8000);
    let inner: Box<dyn Dsp> = match def.kind {
        "eq" => Box::new(tone::Eq::new(rate)),
        "compressor" => Box::new(dynamics::Compressor::new(rate)),
        "multiband" => Box::new(dynamics::Multiband::new(rate)),
        "limiter" => Box::new(dynamics::Limiter::new(rate)),
        "loudness" => Box::new(dynamics::Match::new(rate)),
        "gate" => Box::new(dynamics::Gate::new(rate)),
        "ducking" => Box::new(dynamics::Ducking::new(rate)),
        "deesser" => Box::new(clean::DeEsser::new(rate)),
        "noise_reduction" => Box::new(clean::NoiseReduction::new(rate)),
        "dehum" => Box::new(clean::DeHum::new(rate)),
        "dereverb" => Box::new(room::RoomEcho::new(rate)),
        "voice" => Box::new(clean::Voice::new(rate)),
        "reverb" => Box::new(space::Reverb::new(rate)),
        "delay" => Box::new(space::Echo::new(rate)),
        "chorus" => Box::new(space::Chorus::new(rate)),
        "stereo_width" => Box::new(space::Width::default()),
        "pitch" => Box::new(pitch::Pitch::new(rate, widest_pitch(def, &effect.params))),
        "distortion" => Box::new(tone::Distortion::new(rate)),
        "telephone" => Box::new(tone::Telephone::new(rate)),
        _ => return None,
    };
    let mut r = Runner { def, rate: rate as f64, now: vec![], next: vec![], fresh: true, inner };
    r.read(&effect.params, 0.0, 30.0);
    r.now = r.next.clone();
    r.inner.set(&r.now);
    Some(Box::new(r))
}

/// The delay of an effect without making it.
pub(crate) fn latency_of(effect: &Effect, rate: u32) -> usize {
    let rate = rate.max(8000);
    match effect.kind.as_str() {
        "limiter" => dynamics::Limiter::delay(rate),
        "gate" => dynamics::Gate::delay(rate),
        "noise_reduction" | "dereverb" => clean::noise_size(rate),
        "voice" => clean::Voice::delay(rate),
        "distortion" | "telephone" => crate::dsp::Oversampler::LATENCY,
        "pitch" => registry::audio_effect("pitch").map_or(0, |d| pitch::Pitch::delay(rate, widest_pitch(d, &effect.params))),
        _ => 0,
    }
}

/// How far ahead an effect wants to hear its sidechain, without making it.
pub(crate) fn lead_of(effect: &Effect, rate: u32) -> usize {
    if effect.kind != "ducking" {
        return 0;
    }
    let attack = effect.params.get("attack").map_or(80.0, |p| p.at(0.0, 30.0).num());
    dynamics::Ducking::lead(rate, attack)
}

/// Samples after which an effect no longer remembers how its input began, without making it.
pub(crate) fn settle_of(effect: &Effect, rate: u32) -> usize {
    let num = |key: &str, default: f64| effect.params.get(key).map_or(default, |p| p.at(0.0, 30.0).num());
    let seconds = match effect.kind.as_str() {
        "eq" | "distortion" | "telephone" => 0.1,
        "deesser" => 0.15,
        "limiter" => 0.3,
        "compressor" => 0.4,
        "multiband" | "gate" | "ducking" => 0.6,
        "noise_reduction" | "dereverb" => 0.5,
        "voice" => 1.5,
        "dehum" => (1.5 / num("width", 2.0)).clamp(0.1, 2.0),
        // The stretcher finds its own way back to a known state.
        "pitch" => 0.1,
        _ => 0.0,
    };
    (seconds * rate as f64) as usize
}

/// Whether an effect goes on sounding after its input stops.
pub(crate) fn rings(kind: &str) -> bool {
    matches!(kind, "reverb" | "delay" | "chorus")
}

/// Whether an effect works better after listening to the sound first.
pub fn learns(kind: &str) -> bool {
    matches!(kind, "noise_reduction" | "voice" | "loudness" | "pitch")
}

pub(crate) use clean::learn_noise;
pub use clean::noise_size;

/// The largest shift a pitch effect reaches, in semitones.
fn widest_pitch(def: &Def, params: &ParamMap) -> f64 {
    let top = |key: &str| {
        let p = params.get(key);
        let fixed = def.param(key).map_or(0.0, |d| d.default_value().num());
        match p {
            None => fixed.abs(),
            Some(p) if p.expr.is_some() => 24.0,
            Some(p) if !p.keys.is_empty() => p.keys.iter().map(|k| k.v.num().abs()).fold(0.0, f64::max) * 1.3,
            Some(p) => p.value.num().abs(),
        }
    };
    top("semitones") + top("cents") / 100.0
}

/// The sound part of an effect. Settings arrive in the order of the registry, choices as their index.
trait Dsp: Send {
    fn set(&mut self, v: &[f64]);
    fn run(&mut self, block: &mut [f32], side: Option<&[f32]>);
    fn reset(&mut self, at: i64);
    fn latency(&self) -> usize {
        0
    }
    fn settle(&self) -> usize {
        0
    }
    fn tail(&self) -> usize {
        0
    }
    fn lead(&self) -> usize {
        0
    }
    fn learn(&mut self, learned: Arc<Learned>) {
        let _ = learned;
    }
}

/// Animated settings are read every 64 frames, others once for each block.
const STEP: usize = 64;

struct Runner {
    def: &'static Def,
    rate: f64,
    now: Vec<f64>,
    next: Vec<f64>,
    fresh: bool,
    inner: Box<dyn Dsp>,
}

impl Runner {
    fn read(&mut self, params: &ParamMap, frame: f64, fps: f64) {
        self.next.clear();
        for d in &self.def.params {
            let moving;
            let value = match params.get(d.key) {
                Some(p) if p.animated() => {
                    moving = p.at(frame, fps);
                    Some(&moving)
                }
                Some(p) => Some(&p.value),
                None => None,
            };
            self.next.push(match (&d.kind, value) {
                (ParamKind::Number { default, min, max, .. }, v) => {
                    let n = v.map_or(*default, Value::num);
                    if n.is_finite() { n.clamp(*min, *max) } else { *default }
                }
                (ParamKind::Bool { default }, v) => v.map_or(*default, Value::bool) as u8 as f64,
                (ParamKind::Choice { default, options }, v) => {
                    let find = |t: &str| options.iter().position(|o| *o == t);
                    let picked = match v {
                        Some(Value::Text(t)) => find(t),
                        Some(Value::Num(n)) => find(&n.to_string()),
                        _ => None,
                    };
                    picked.or_else(|| find(default)).unwrap_or(0) as f64
                }
                (_, v) => v.map_or(0.0, Value::num),
            });
        }
    }
}

impl Processor for Runner {
    fn process(&mut self, block: &mut [f32], sidechain: Option<&[f32]>, params: &ParamMap, frame: f64, fps: f64) {
        let animated = params.values().any(|p| p.animated());
        let step = if animated { STEP * 2 } else { block.len().max(2) };
        for (i, chunk) in block.chunks_mut(step).enumerate() {
            let at = i * step;
            self.read(params, frame + (at / 2) as f64 * fps / self.rate, fps);
            if self.fresh || self.next != self.now {
                std::mem::swap(&mut self.next, &mut self.now);
                self.inner.set(&self.now);
                self.fresh = false;
            }
            let side = sidechain.and_then(|s| s.get(at..at + chunk.len()));
            self.inner.run(chunk, side);
        }
    }
    fn latency(&self) -> usize {
        self.inner.latency()
    }
    fn seek(&mut self, at: i64) {
        self.fresh = true;
        self.inner.reset(at);
    }
    fn settle(&self) -> usize {
        self.inner.settle()
    }
    fn tail(&self) -> usize {
        self.inner.tail()
    }
    fn sidechain_lead(&self) -> usize {
        self.inner.lead()
    }
    fn learn(&mut self, learned: Arc<Learned>) {
        self.inner.learn(learned);
    }
}

#[cfg(test)]
mod tests;
