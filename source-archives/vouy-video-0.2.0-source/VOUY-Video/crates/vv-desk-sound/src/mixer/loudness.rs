//! The loudness of the whole film, and the one button that brings it to a target.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use gpui::{App, AppContext, Context, Entity, Global};
use vv_core::edit::Target;
use vv_core::model::{Effect, Project, Sequence, TrackKind};
use vv_core::value::{Param, ParamMap};
use vv_core::{Command, Id, Value};
use vv_engine::audio::Mixer;
use vv_engine::audio::effects;
use vv_engine::audio::loudness::{FLOOR, Loudness, Meter};

use super::tape::Files;
use crate::state::{app, transport};
use crate::ui::{Tone, toast};

/// Where a film is heard, its loudness in LUFS and the highest true peak in dB.
pub const TARGETS: [(&str, f64, f64); 4] =
    [("YouTube and Spotify", -14., -1.), ("Apple Podcasts", -16., -1.), ("Broadcast EBU R128", -23., -1.), ("Broadcast ATSC A/85", -24., -2.)];

/// Blocks per second that are measured.
const BLOCKS: u32 = 10;
/// Films that take longer than this to measure are measured only when asked.
const QUICK: Duration = Duration::from_secs(6);

/// What a measurement found.
pub struct Measured {
    pub result: Loudness,
    /// Loudness of the last 0.4 and of the last 3 seconds, ten times a second.
    pub momentary: Vec<f32>,
    pub short: Vec<f32>,
    sequence: Arc<Sequence>,
    took: Duration,
}

/// True when two states of a sequence sound the same.
pub fn same_sound(a: &Sequence, b: &Sequence) -> bool {
    let list = |s: &Sequence| s.tracks_of(TrackKind::Audio).cloned().collect::<Vec<_>>();
    let (x, y) = (list(a), list(b));
    a.id == b.id
        && a.master == b.master
        && a.settings.rate == b.settings.rate
        && x.len() == y.len()
        && x.iter().zip(&y).all(|(x, y)| {
            let clips = || x.clips.len() == y.clips.len() && x.clips.iter().zip(&y.clips).all(|(a, b)| Arc::ptr_eq(a, b) || a == b);
            Arc::ptr_eq(x, y) || (x.id == y.id && x.muted == y.muted && x.solo == y.solo && x.channel == y.channel && x.transitions == y.transitions && clips())
        })
}

/// Mixes a sequence in blocks of a tenth of a second. `each` gets the block and its frame, and returns false to stop.
fn listen(p: &Project, sequence: Id, mut each: impl FnMut(&mut [f32], f64) -> bool) -> bool {
    let Some(q) = p.sequence(sequence) else { return false };
    let rate = q.settings.sample_rate;
    let end = q.settings.rate.sample(q.duration(), rate);
    let mut mixer = Mixer::new(Arc::new(Files::default()));
    let block = (rate / BLOCKS) as i64;
    let mut out = vec![0.; block as usize * 2];
    let mut at = 0;
    while at < end {
        mixer.render(p, sequence, at, &mut out);
        let n = ((end - at).min(block) * 2) as usize;
        if !each(&mut out[..n], at as f64 / rate as f64 * q.settings.rate.fps()) {
            return false;
        }
        at += block;
    }
    true
}

/// Listens to the whole sequence. `go` gets the part that is done and returns false to stop.
pub fn measure(p: &Project, sequence: Id, go: &dyn Fn(f32) -> bool) -> Option<Measured> {
    let began = Instant::now();
    let q = p.sequences.iter().find(|s| s.id == sequence)?.clone();
    let mut meter = Meter::new(q.settings.sample_rate);
    let (mut momentary, mut short) = (vec![], vec![]);
    let end = q.duration().max(1) as f64;
    let whole = listen(p, sequence, |b, frame| {
        meter.push(b);
        momentary.push(meter.momentary() as f32);
        short.push(meter.short_term() as f32);
        go((frame / end) as f32)
    });
    whole.then(|| Measured { result: meter.result(), momentary, short, sequence: q, took: began.elapsed() })
}

fn effect(kind: &str, params: &[(&str, f64)]) -> Effect {
    let params: ParamMap = params.iter().map(|(k, v)| (k.to_string(), Param::from(*v))).collect();
    Effect { id: 1, kind: kind.into(), enabled: true, params, masks: vec![] }
}

/// Finds the gain that brings the film to `target` LUFS with no true peak over `peak` dB, by trying it out. Returns the
/// commands that set it on the master: a gain and a limiter behind it.
pub fn reach(p: &Project, sequence: Id, target: f64, peak: f64, go: &dyn Fn(f32) -> bool) -> Result<Vec<Command>, String> {
    const STOPPED: &str = "Stopped.";
    let mut bare = p.clone();
    let q = Arc::make_mut(bare.sequences.iter_mut().find(|s| s.id == sequence).ok_or("There is no sequence.")?);
    let (rate, fps) = (q.settings.sample_rate, q.settings.rate.fps());
    let chain = q.master.effects.clone();
    let gain = chain.iter().find(|e| e.kind == "loudness").cloned();
    let limiter = chain.iter().rfind(|e| e.kind == "limiter").cloned();
    q.master.effects.retain(|e| e.kind != "loudness" && limiter.as_ref().is_none_or(|l| l.id != e.id));
    let fader = q.master.params.remove("volume").unwrap_or_else(|| Param::from(0.));
    let level = |frame: f64| 10f64.powf(fader.at(frame, fps).num() / 20.) as f32;
    // The fader comes after the limiter, so it must not lift the peaks over the line.
    let lift = fader.keys.iter().map(|k| k.v.num()).fold(fader.value.num(), f64::max).max(0.);
    let ceiling = (peak - lift).max(-24.);
    let end = p.sequence(sequence).map_or(1, |s| s.duration()).max(1) as f64;

    let mut plain = Meter::new(rate);
    if !listen(&bare, sequence, |b, frame| {
        let k = level(frame);
        b.iter_mut().for_each(|x| *x *= k);
        plain.push(b);
        go((frame / end * 0.4) as f32)
    }) {
        return Err(STOPPED.into());
    }
    let now = plain.result().integrated;
    if !now.is_finite() || now <= FLOOR + 1. {
        return Err("The film is silent, so its loudness cannot be set.".into());
    }
    let first = target - now;
    let unit = effect("limiter", &[("ceiling", ceiling)]);
    let mut tries: Vec<_> = [0., 1., 2.5, 5., 9.].iter().filter_map(|more| Some((first + more, effects::create(&unit, rate)?, Meter::new(rate)))).collect();
    let mut copy = vec![];
    if !listen(&bare, sequence, |b, frame| {
        let k = level(frame);
        for (gain, limiter, meter) in &mut tries {
            let g = 10f64.powf(*gain / 20.) as f32;
            copy.clear();
            copy.extend(b.iter().map(|x| x * g));
            limiter.process(&mut copy, None, &unit.params, frame, fps);
            copy.iter_mut().for_each(|x| *x *= k);
            meter.push(&copy);
        }
        go((0.4 + frame / end * 0.6) as f32)
    }) {
        return Err(STOPPED.into());
    }
    let found: Vec<(f64, f64)> = tries.iter().map(|t| (t.0, t.2.result().integrated)).collect();
    let best = solve(&found, target).clamp(-40., 40.);

    let master = Target::Master { id: sequence };
    let set = |id: Id, key: &str, v: f64| Command::SetStripParam {
        target: master.clone(),
        path: format!("fx.{id}.{key}"),
        value: Value::Num(v),
        frame: None,
        ease: None,
    };
    let on = |e: &Effect| (!e.enabled).then_some(Command::EnableEffect { effect: e.id, enabled: true });
    // The gain and the limiter end the chain, whatever stood there before.
    let last = if limiter.is_some() { chain.len() - 1 } else { chain.len() };
    let mut out = vec![];
    match &limiter {
        Some(l) => {
            out.extend(on(l));
            out.extend([Command::MoveEffect { effect: l.id, index: last }, set(l.id, "ceiling", ceiling), set(l.id, "gain", 0.)]);
        }
        None => out.push(Command::AddEffect {
            target: master.clone(),
            kind: "limiter".into(),
            params: effect("limiter", &[("ceiling", ceiling)]).params,
            index: None,
        }),
    }
    match &gain {
        Some(g) => {
            out.extend(on(g));
            out.extend([Command::MoveEffect { effect: g.id, index: last - 1 }, set(g.id, "target", target), set(g.id, "gain", best)]);
        }
        None => out.push(Command::AddEffect {
            target: master,
            kind: "loudness".into(),
            params: effect("loudness", &[("target", target), ("gain", best)]).params,
            index: Some(last),
        }),
    }
    Ok(out)
}

/// The gain at which a rising line of gains and loudness meets the target.
fn solve(found: &[(f64, f64)], target: f64) -> f64 {
    let Some(i) = found.iter().position(|f| f.1 >= target) else { return found.last().map_or(0., |f| f.0) };
    if i == 0 {
        return found[0].0 + target - found[0].1;
    }
    let (a, b) = (found[i - 1], found[i]);
    a.0 + (b.0 - a.0) * (target - a.1) / (b.1 - a.1).max(1e-6)
}

/// How a film stands to its target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Silent,
    There,
    /// Peaks over the limit by so many dB.
    Peaks(f64),
    /// So many LU over the target, or under it below zero.
    Off(f64),
}

impl Verdict {
    pub fn words(self) -> String {
        match self {
            Verdict::Silent => "Silent".into(),
            Verdict::There => "On target".into(),
            Verdict::Peaks(by) => format!("Peaks {by:.1} dB over"),
            Verdict::Off(by) => format!("{:.1} LU too {}", by.abs(), if by > 0. { "loud" } else { "quiet" }),
        }
    }
}

fn verdict(now: f64, top: f64, target: f64, peak: f64) -> Verdict {
    let off = now - target;
    if !now.is_finite() || now <= FLOOR + 1. {
        Verdict::Silent
    } else if off.abs() > 0.5 {
        Verdict::Off(off)
    } else if top > peak + 0.2 {
        Verdict::Peaks(top - peak)
    } else {
        Verdict::There
    }
}

/// The measurement of the open sequence, shared by the panel and the commands.
#[derive(Default)]
pub struct Gauge {
    pub measured: Option<Arc<Measured>>,
    pub target: usize,
    /// The film has changed since it was measured.
    pub stale: bool,
    work: Option<Work>,
    turn: u64,
}

struct Work {
    name: &'static str,
    done: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}

struct Shared(Entity<Gauge>);

impl Global for Shared {}

pub fn gauge(cx: &mut App) -> Entity<Gauge> {
    if let Some(g) = cx.try_global::<Shared>() {
        return g.0.clone();
    }
    let g = cx.new(|cx: &mut Context<Gauge>| {
        cx.observe(&app(cx), |g, _, cx| g.check(cx)).detach();
        Gauge::default()
    });
    cx.set_global(Shared(g.clone()));
    g.update(cx, |g, cx| g.check(cx));
    g
}

impl Gauge {
    /// Notes whether the film still sounds as it did, and measures again after a while when that is quick.
    fn check(&mut self, cx: &mut Context<Self>) {
        let now = app(cx).read(cx).sequence().clone();
        let stale = match &self.measured {
            Some(m) => !Arc::ptr_eq(&m.sequence, &now) && !same_sound(&m.sequence, &now),
            None => now.duration() > 0,
        };
        if let Some(m) = self.measured.as_ref().filter(|m| m.sequence.id != now.id || now.duration() == 0) {
            let _ = m;
            self.measured = None;
        }
        let was = std::mem::replace(&mut self.stale, stale);
        if was != stale {
            cx.notify();
        }
        if !stale || self.measured.as_ref().is_some_and(|m| m.took > QUICK) {
            return;
        }
        self.turn += 1;
        let turn = self.turn;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                let wait = this.update(cx, |g, cx| {
                    if g.turn != turn || !g.stale || g.work.is_some() {
                        return false;
                    }
                    if transport(cx).read(cx).playing {
                        return true;
                    }
                    g.measure(cx);
                    false
                });
                if !wait.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn work<T: Send + 'static>(
        &mut self,
        name: &'static str,
        job: impl FnOnce(Arc<Project>, Id, &dyn Fn(f32) -> bool) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.work.is_some() {
            return;
        }
        let (done, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        self.work = Some(Work { name, done: done.clone(), stop: stop.clone() });
        let project = app(cx).read(cx).project.clone();
        let sequence = project.active_sequence;
        let job = cx.background_executor().spawn(async move {
            job(project, sequence, &|part| {
                done.store((part * 1000.) as u32, Ordering::Relaxed);
                !stop.load(Ordering::Relaxed)
            })
        });
        cx.spawn(async move |this, cx| {
            let out = job.await;
            this.update(cx, |g, cx| {
                g.work = None;
                then(g, out, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        // The bar moves while the work goes on.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let on = this.update(cx, |g, cx| {
                    cx.notify();
                    g.work.is_some()
                });
                if !on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub fn measure(&mut self, cx: &mut Context<Self>) {
        self.work(
            "Measuring",
            |p, q, go| measure(&p, q, go),
            |g, m, cx| {
                if let Some(m) = m {
                    g.measured = Some(Arc::new(m));
                    g.stale = false;
                    g.check(cx);
                }
            },
            cx,
        );
    }

    /// Brings the film to the chosen target in one undo step.
    pub fn reach(&mut self, cx: &mut Context<Self>) {
        let (_, target, peak) = TARGETS[self.target];
        self.work(
            "Finding the right level",
            move |p, q, go| reach(&p, q, target, peak, go),
            |_, commands, cx| match commands {
                Ok(c) => cx.defer(|cx| {
                    app(cx).update(cx, |s, cx| _ = s.edit_all("Set the loudness", c, cx));
                    let g = gauge(cx);
                    g.update(cx, |g, cx| g.measure(cx));
                }),
                Err(e) => toast(Tone::Info, e, cx),
            },
            cx,
        );
    }

    /// What is being worked out now, and how much of it is done.
    pub fn working(&self) -> Option<(&'static str, f32)> {
        self.work.as_ref().map(|w| (w.name, w.done.load(Ordering::Relaxed) as f32 / 1000.))
    }

    /// Whether the film is at the target as far as it was measured, or what is wrong with it.
    pub fn verdict(&self) -> Option<Verdict> {
        let r = self.measured.as_ref()?.result;
        let (_, target, peak) = TARGETS[self.target];
        Some(verdict(r.integrated, r.true_peak, target, peak))
    }

    pub fn stop(&mut self) {
        if let Some(w) = &self.work {
            w.stop.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tape::tests::with_tone;
    use super::super::tape::tried;
    use super::*;

    #[test]
    fn the_target_is_reached_on_the_first_try() {
        let (e, _, _, dir) = with_tone("loudness");
        let q = e.project().active_sequence;
        for (_, target, peak) in TARGETS {
            let list = reach(e.project(), q, target, peak, &|_| true).unwrap();
            let p = tried(e.project(), &list).unwrap();
            let kinds: Vec<&str> = p.active().master.effects.iter().map(|e| e.kind.as_str()).collect();
            assert_eq!(kinds, ["loudness", "limiter"]);
            let m = measure(&p, q, &|_| true).unwrap();
            assert!((m.result.integrated - target).abs() < 0.2, "{} instead of {target}", m.result.integrated);
            assert!(m.result.true_peak <= peak + 0.1);
            // Doing it again changes the same two effects.
            let again = tried(&p, &reach(&p, q, -16., -1., &|_| true).unwrap()).unwrap();
            assert_eq!(again.active().master.effects.len(), 2);
            assert!((measure(&again, q, &|_| true).unwrap().result.integrated + 16.).abs() < 0.2);
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_silent_film_has_no_target() {
        let p = Project::new("Empty");
        assert!(reach(&p, p.active_sequence, -14., -1., &|_| true).unwrap_err().contains("silent"));
    }

    #[test]
    fn the_film_is_told_where_it_stands() {
        assert_eq!(verdict(-14.3, -1.1, -14., -1.), Verdict::There);
        assert_eq!(verdict(-14.3, 0., -14., -1.).words(), "Peaks 1.0 dB over");
        assert_eq!(verdict(-17., -9., -14., -1.).words(), "3.0 LU too quiet");
        assert_eq!(verdict(f64::NEG_INFINITY, -99., -14., -1.), Verdict::Silent);
    }

    #[test]
    fn the_gain_is_read_between_the_tries() {
        assert_eq!(solve(&[(0., -20.), (4., -16.), (8., -14.)], -15.), 6.);
        assert_eq!(solve(&[(0., -20.), (4., -16.)], -10.), 4.);
        assert_eq!(solve(&[(3., -13.)], -14.), 2.);
    }

    #[test]
    fn only_changes_that_are_heard_count() {
        let (mut e, track, clip, dir) = with_tone("same");
        let a = e.project().active().clone();
        e.apply(Command::UpdateTrack { id: track, patch: vv_core::edit::TrackPatch { name: Some("Voice".into()), height: Some(90.), ..Default::default() } })
            .unwrap();
        assert!(same_sound(&a, e.project().active()));
        e.apply(Command::SetParam { clip, path: "audio.volume".into(), value: Value::Num(-3.) }).unwrap();
        assert!(!same_sound(&a, e.project().active()));
        std::fs::remove_dir_all(dir).ok();
    }
}
