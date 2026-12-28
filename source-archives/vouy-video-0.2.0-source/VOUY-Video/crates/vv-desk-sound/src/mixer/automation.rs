//! Volume and pan that move over time: what a drag of a fader writes, with and without keyframes.

use gpui::{App, AppContext, Context, Entity, Global};
use vv_core::edit::Target;
use vv_core::model::ChannelStrip;
use vv_core::value::{Ease, Param};
use vv_core::{Command, Value};

use crate::state::{AppState, app, transport};
use crate::ui::Phase;

/// Points closer to a straight line than this are left out: dB for volume, parts of the way for pan.
const VOLUME_ERROR: f64 = 0.2;
const PAN_ERROR: f64 = 0.02;
/// Frames in which a written move goes back to the keys that follow it.
const RETURN: i64 = 8;

/// A move of a control while the film plays: sequence frames with values, in the order of time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Touch(Vec<(i64, f64)>);

impl Touch {
    pub fn add(&mut self, frame: i64, value: f64) {
        // Playback that jumps back writes again from there.
        let keep = self.0.partition_point(|p| p.0 < frame);
        self.0.truncate(keep);
        self.0.push((frame, value));
    }

    /// The fewest of the points that stay within `error` of the move.
    pub fn thin(&self, error: f64) -> Vec<(i64, f64)> {
        let p = &self.0;
        if p.len() < 3 {
            return p.clone();
        }
        let mut keep = vec![false; p.len()];
        (keep[0], keep[p.len() - 1]) = (true, true);
        let mut open = vec![(0, p.len() - 1)];
        while let Some((a, b)) = open.pop() {
            let line = |i: usize| p[a].1 + (p[b].1 - p[a].1) * (p[i].0 - p[a].0) as f64 / (p[b].0 - p[a].0) as f64;
            let far = (a + 1..b).map(|i| (i, (p[i].1 - line(i)).abs())).max_by(|x, y| x.1.total_cmp(&y.1));
            if let Some((i, _)) = far.filter(|f| f.1 > error) {
                keep[i] = true;
                open.extend([(a, i), (i, b)]);
            }
        }
        p.iter().zip(keep).filter(|k| k.1).map(|k| *k.0).collect()
    }
}

type Keys = Vec<(i64, f64, Ease)>;

fn keys_of(p: &Param) -> Keys {
    p.keys.iter().map(|k| (k.t, k.v.num(), k.ease)).collect()
}

/// The keys after a move was written over them. What came before the move stays as it was, and the move runs back into the
/// keys behind it. Without any behind it, the last value stays.
pub fn written(old: &Param, points: &[(i64, f64)], fps: f64) -> Keys {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return keys_of(old) };
    let (from, to) = (first.0, last.0);
    let mut out: Keys = keys_of(old).into_iter().filter(|k| k.0 < from).collect();
    if from > 0 && out.last().is_none_or(|k| k.0 < from - 1) {
        out.push((from - 1, old.at((from - 1) as f64, fps).num(), Ease::Linear));
    }
    if let Some(k) = out.last_mut() {
        k.2 = Ease::Linear;
    }
    out.extend(points.iter().map(|p| (p.0, p.1, Ease::Linear)));
    let behind: Keys = keys_of(old).into_iter().filter(|k| k.0 > to).collect();
    if let Some(next) = behind.first() {
        if next.0 > to + RETURN {
            out.push((to + RETURN, old.at((to + RETURN) as f64, fps).num(), Ease::Linear));
        }
        out.extend(behind);
    }
    out
}

/// Every key moved by the same amount.
pub fn shifted(old: &Param, by: f64, (min, max): (f64, f64)) -> Keys {
    keys_of(old).into_iter().map(|k| (k.0, (k.1 + by).clamp(min, max), k.2)).collect()
}

fn set(target: &Target, path: &str, value: f64, key: Option<(i64, Ease)>) -> Command {
    Command::SetStripParam { target: target.clone(), path: path.into(), value: Value::Num(value), frame: key.map(|k| k.0), ease: key.map(|k| k.1) }
}

/// Replaces all keys of a setting. Without keys it keeps `rest`.
pub fn replace(target: &Target, path: &str, keys: &Keys, rest: f64) -> Vec<Command> {
    let mut out = vec![set(target, path, keys.first().map_or(rest, |k| k.1), None)];
    out.extend(keys.iter().map(|k| set(target, path, k.1, Some((k.0, k.2)))));
    out
}

/// Adds a key at the frame, or takes the one away that is there.
pub fn toggle_key(old: &Param, target: &Target, path: &str, frame: i64, fps: f64) -> Vec<Command> {
    if old.keys.iter().any(|k| k.t == frame) {
        let left: Keys = keys_of(old).into_iter().filter(|k| k.0 != frame).collect();
        replace(target, path, &left, old.at(frame as f64, fps).num())
    } else {
        vec![set(target, path, old.at(frame as f64, fps).num(), Some((frame, Ease::Linear)))]
    }
}

/// The setting of a strip, or its usual value.
pub fn param(strip: &ChannelStrip, key: &str) -> Param {
    strip.params.get(key).cloned().unwrap_or_else(|| Param::from(0.))
}

pub fn strip_of<'a>(s: &'a AppState, target: &Target) -> Option<&'a ChannelStrip> {
    let q = s.sequence();
    match target {
        Target::Track { id } => q.track(*id).map(|t| &t.channel),
        Target::Master { .. } => Some(&q.master),
        Target::ClipAudio { id } => q.find_clip(*id).map(|(_, c)| &c.audio),
        Target::Clip { .. } => None,
    }
}

struct Moving {
    target: Target,
    key: &'static str,
    old: Param,
    touch: Touch,
    value: f64,
    /// The frame up to which the move is in the project.
    sent: i64,
    /// Where the control stood at the start of the drag.
    from: f64,
}

/// How the faders write, shared by all strips.
#[derive(Default)]
pub struct Desk {
    /// Moves become keyframes.
    pub write: bool,
    moving: Option<Moving>,
}

struct Shared(Entity<Desk>);

impl Global for Shared {}

pub fn desk(cx: &mut App) -> Entity<Desk> {
    if let Some(d) = cx.try_global::<Shared>() {
        return d.0.clone();
    }
    let d = cx.new(|cx: &mut Context<Desk>| {
        cx.observe(&transport(cx), |d, _, cx| d.follow(cx)).detach();
        Desk::default()
    });
    cx.set_global(Shared(d.clone()));
    d
}

/// Whether fader moves become keyframes now.
pub fn writes(cx: &App) -> bool {
    cx.try_global::<Shared>().is_some_and(|d| d.0.read(cx).write)
}

fn label(key: &str) -> &'static str {
    if key == "pan" { "Change pan" } else { "Change the level" }
}

fn limits(key: &str) -> (f64, f64) {
    if key == "pan" { (-1., 1.) } else { (-96., 24.) }
}

impl Desk {
    pub fn set_write(&mut self, on: bool, cx: &mut Context<Self>) {
        self.write = on;
        cx.notify();
    }

    /// One step of a drag of a fader or knob.
    pub fn slide(&mut self, target: &Target, key: &'static str, value: f64, phase: Phase, cx: &mut Context<Self>) {
        let state = app(cx);
        let clock = transport(cx).read(cx);
        let (frame, playing) = (clock.frame, clock.playing);
        let fps = state.read(cx).sequence().settings.rate.fps();
        if self.moving.as_ref().is_none_or(|m| m.target != *target || m.key != key) {
            let Some(strip) = strip_of(state.read(cx), target) else { return };
            let old = param(strip, key);
            let from = old.at(frame as f64, fps).num();
            self.moving = Some(Moving { target: target.clone(), key, old, touch: Touch::default(), value, sent: i64::MIN, from });
        }
        let Some(m) = &mut self.moving else { return };
        m.value = value;
        if phase == Phase::Cancel {
            self.moving = None;
            state.update(cx, |s, cx| s.slide(label(key), vec![], phase, cx)).ok();
            return;
        }
        let list = if self.write && playing {
            m.touch.add(frame, value);
            m.sent = frame;
            m.commands(fps)
        } else if self.write {
            let mut list = vec![];
            if m.old.keys.is_empty() && frame > 0 {
                // The first key keeps the level that was there before.
                list.push(set(target, key, m.from, Some((0, Ease::Linear))));
            }
            list.push(set(target, key, value, Some((frame, Ease::Linear))));
            list
        } else if m.old.keys.is_empty() {
            vec![set(target, key, value, None)]
        } else {
            replace(target, key, &shifted(&m.old, value - m.from, limits(key)), value)
        };
        state.update(cx, |s, cx| s.slide(label(key), list, phase, cx)).ok();
        if phase == Phase::Done {
            self.moving = None;
        }
    }

    /// Goes on writing while a control is held still.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let clock = transport(cx).read(cx);
        let (frame, playing) = (clock.frame, clock.playing);
        let write = self.write;
        let Some(m) = self.moving.as_mut().filter(|_| playing && write) else { return };
        if m.touch.0.is_empty() || (frame - m.sent).abs() < 4 {
            return;
        }
        m.touch.add(frame, m.value);
        m.sent = frame;
        let state = app(cx);
        let list = m.commands(state.read(cx).sequence().settings.rate.fps());
        let name = label(m.key);
        cx.defer(move |cx| {
            app(cx).update(cx, |s, cx| s.slide(name, list, Phase::Live, cx)).ok();
        });
    }
}

impl Moving {
    fn commands(&self, fps: f64) -> Vec<Command> {
        let points = self.touch.thin(if self.key == "pan" { PAN_ERROR } else { VOLUME_ERROR });
        replace(&self.target, self.key, &written(&self.old, &points, fps), self.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyed(keys: &[(i64, f64)]) -> Param {
        let mut p = Param::from(0.);
        for (t, v) in keys {
            p.set_key(*t, Value::Num(*v), Some(Ease::Linear));
        }
        p
    }

    #[test]
    fn a_straight_move_needs_two_points() {
        let mut t = Touch::default();
        for f in 0..100 {
            t.add(f, f as f64 * 0.1);
        }
        assert_eq!(t.thin(0.05), [(0, 0.), (99, 9.9)]);
        for f in 100..150 {
            t.add(f, 9.9);
        }
        assert_eq!(t.thin(0.05).len(), 3);
    }

    #[test]
    fn a_jump_back_writes_over_the_move() {
        let mut t = Touch::default();
        for p in [(10, 1.), (11, 2.), (12, 3.), (11, 5.)] {
            t.add(p.0, p.1);
        }
        assert_eq!(t.0, [(10, 1.), (11, 5.)]);
    }

    #[test]
    fn the_level_before_a_first_move_stays() {
        let mut p = Param::from(-6.);
        let keys = written(&p, &[(50, -6.), (80, -20.)], 25.);
        for k in &keys {
            p.set_key(k.0, Value::Num(k.1), Some(k.2));
        }
        assert_eq!(p.at(0., 25.).num(), -6.);
        assert_eq!(p.at(200., 25.).num(), -20.);
    }

    #[test]
    fn a_move_runs_back_into_later_keys() {
        let old = keyed(&[(0, 0.), (40, -10.), (200, -10.), (300, 0.)]);
        let keys = written(&old, &[(50, -3.), (100, -3.)], 25.);
        let new = keyed(&keys.iter().map(|k| (k.0, k.1)).collect::<Vec<_>>());
        for (f, want) in [(0, 0.), (40, -10.), (49, -10.), (60, -3.), (100, -3.), (108, -10.), (200, -10.), (300, 0.)] {
            assert!((new.at(f as f64, 25.).num() - want).abs() < 1e-6, "frame {f}");
        }
    }

    #[test]
    fn moving_a_curve_keeps_its_shape_and_its_limits() {
        let old = keyed(&[(0, 0.), (10, -90.)]);
        let v: Vec<f64> = shifted(&old, -12., (-96., 24.)).iter().map(|k| k.1).collect();
        assert_eq!(v, [-12., -96.]);
    }

    #[test]
    fn a_key_goes_on_and_off() {
        let t = Target::Track { id: 3 };
        let p = keyed(&[(0, 0.), (10, -4.)]);
        assert_eq!(toggle_key(&p, &t, "volume", 5, 25.).len(), 1);
        assert_eq!(toggle_key(&p, &t, "volume", 10, 25.).len(), 2, "clears and puts the other one back");
    }
}
