//! Turns eased, scripted and ramped values into straight segments that other editors understand.

use crate::rat::Rat;
use vv_core::{Clip, Ease, Key, Param, Rate, Speed, Value};

/// A straight piece ends when the real curve is further away than this many source frames.
const RAMP_TOLERANCE: f64 = 0.2;
const MAX_SAMPLES: i64 = 40_000;

/// Picks the samples that rebuild the curve with straight lines, within `tol`.
pub fn simplify(samples: &[(i64, Vec<f64>)], tol: &[f64]) -> Vec<(i64, Vec<f64>)> {
    if samples.len() < 3 {
        return samples.to_vec();
    }
    let dims = samples[0].1.len();
    let t = |i: usize| tol.get(i).or(tol.last()).copied().unwrap_or(0.0);
    let mut out = vec![samples[0].clone()];
    let mut start = 0;
    let mut cone = vec![(f64::NEG_INFINITY, f64::INFINITY); dims];
    let mut i = 1;
    while i < samples.len() {
        let dx = (samples[i].0 - samples[start].0) as f64;
        let slope = |d: usize, off: f64| (samples[i].1[d] + off - samples[start].1[d]) / dx;
        if (0..dims).all(|d| slope(d, 0.0) >= cone[d].0 && slope(d, 0.0) <= cone[d].1) {
            for d in 0..dims {
                cone[d] = (cone[d].0.max(slope(d, -t(d))), cone[d].1.min(slope(d, t(d))));
            }
            i += 1;
        } else {
            start = i - 1;
            out.push(samples[start].clone());
            cone.fill((f64::NEG_INFINITY, f64::INFINITY));
        }
    }
    out.push(samples[samples.len() - 1].clone());
    out
}

pub struct Baked {
    pub keys: Vec<(i64, Vec<f64>)>,
    /// Easing or an expression was turned into plain keys.
    pub flattened: bool,
}

/// Straight keyframes for a number or point setting. None when it does not move.
pub fn bake(p: &Param, duration: i64, fps: f64, tol: f64) -> Option<Baked> {
    if !p.animated() {
        return None;
    }
    if p.expr.is_none() && p.keys.iter().zip(p.keys.iter().skip(1)).all(|(a, b)| a.ease == Ease::Linear || a.v == b.v) {
        return Some(Baked { keys: p.keys.iter().map(|k| (k.t, k.v.list())).collect(), flattened: false });
    }
    Some(Baked { keys: sample(duration, tol, |f| p.at(f, fps).list()), flattened: true })
}

/// Samples any function of the clip frame and keeps the keys that matter.
pub fn sample(duration: i64, tol: f64, f: impl Fn(f64) -> Vec<f64>) -> Vec<(i64, Vec<f64>)> {
    let last = (duration - 1).max(0);
    let step = (last / MAX_SAMPLES).max(1);
    let mut s: Vec<(i64, Vec<f64>)> = (0..=last / step).map(|i| (i * step, f((i * step) as f64))).collect();
    if s.last().is_some_and(|x| x.0 != last) {
        s.push((last, f(last as f64)));
    }
    let dims = s[0].1.len();
    s.retain(|x| x.1.len() == dims);
    simplify(&s, &vec![tol; dims.max(1)])
}

pub fn keyed(keys: Vec<(i64, Value)>) -> Param {
    let mut keys: Vec<Key> = keys.into_iter().map(|(t, v)| Key { t, v, ease: Ease::Linear }).collect();
    keys.sort_by_key(|k| k.t);
    keys.dedup_by_key(|k| k.t);
    let value = keys.first().map(|k| k.v.clone()).unwrap_or(Value::Num(0.0));
    if keys.len() < 2 { value.into() } else { Param { keys, ..value.into() } }
}

/// How a clip plays its source: clip frames against source seconds, as edges rather than frame centres.
pub fn speed_points(c: &Clip, rate: Rate) -> Vec<(i64, f64)> {
    let fps = rate.fps();
    if c.speed.freeze {
        return vec![(0, c.src_in), (c.duration, c.src_in)];
    }
    if c.speed.ramp.as_ref().is_none_or(|r| r.keys.is_empty()) {
        let span = c.duration as f64 / fps * c.speed.rate;
        return if c.speed.reverse { vec![(0, c.src_in + span), (c.duration, c.src_in)] } else { vec![(0, c.src_in), (c.duration, c.src_in + span)] };
    }
    let mut forward = c.clone();
    forward.speed.reverse = false;
    let map = forward.time_map(rate);
    let total = map.at(c.duration as f64);
    let step = (c.duration / MAX_SAMPLES).max(1);
    let at = |f: i64| if c.speed.reverse { c.src_in + total - map.at(f as f64) } else { map.at(f as f64) };
    let mut s: Vec<(i64, Vec<f64>)> = (0..=c.duration / step).map(|i| (i * step, vec![at(i * step)])).collect();
    if s.last().is_some_and(|x| x.0 != c.duration) {
        s.push((c.duration, vec![at(c.duration)]));
    }
    simplify(&s, &[RAMP_TOLERANCE / fps]).into_iter().map(|(f, v)| (f, v[0])).collect()
}

/// A piecewise linear function of time, extended past both ends.
#[derive(Clone, Debug)]
pub struct Map {
    pts: Vec<(Rat, Rat)>,
}

impl Map {
    /// `x` maps to `y`, one to one.
    pub fn shift(x: Rat, y: Rat) -> Map {
        Map { pts: vec![(x, y), (x + Rat::ONE, y + Rat::ONE)] }
    }

    pub fn line(x: Rat, y: Rat, slope: Rat) -> Map {
        Map { pts: vec![(x, y), (x + Rat::ONE, y + slope)] }
    }

    /// None when there are not two points at different times.
    pub fn new(mut pts: Vec<(Rat, Rat)>) -> Option<Map> {
        pts.sort_by_key(|p| p.0);
        pts.dedup_by_key(|p| p.0);
        (pts.len() > 1).then_some(Map { pts })
    }

    fn piece(&self, x: Rat) -> ((Rat, Rat), Rat) {
        let i = self.pts.partition_point(|p| p.0 <= x).clamp(1, self.pts.len() - 1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        (a, (b.1 - a.1) / (b.0 - a.0))
    }

    pub fn at(&self, x: Rat) -> Rat {
        let ((x0, y0), k) = self.piece(x);
        y0 + (x - x0) * k
    }

    /// The first `x` that maps to `y`, past the ends if need be.
    pub fn find(&self, y: Rat) -> Rat {
        let mut best: Option<(Rat, Rat)> = None;
        for w in self.pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            if y0 == y1 {
                if y == y0 {
                    return x0;
                }
                continue;
            }
            let x = x0 + (y - y0) * (x1 - x0) / (y1 - y0);
            if x >= x0 && x <= x1 {
                return x;
            }
            let off = if x < x0 { x0 - x } else { x - x1 };
            if best.is_none_or(|b| off < b.1) {
                best = Some((x, off));
            }
        }
        best.map_or(self.pts[0].0, |b| b.0)
    }

    /// The same map with `by` added to every value.
    pub fn moved(&self, by: Rat) -> Map {
        Map { pts: self.pts.iter().map(|p| (p.0, p.1 + by)).collect() }
    }

    /// `next(self(x))`, exact on `[from, to]`.
    pub fn then(&self, next: &Map, from: Rat, to: Rat) -> Map {
        let mut xs: Vec<Rat> = vec![from, to];
        xs.extend(self.pts.iter().map(|p| p.0).filter(|x| *x > from && *x < to));
        xs.sort();
        xs.dedup();
        let mut all = xs.clone();
        for w in xs.windows(2) {
            let (a, b) = (self.at(w[0]), self.at(w[1]));
            let (lo, hi) = (a.min(b), a.max(b));
            if lo == hi {
                continue;
            }
            let i = next.pts.partition_point(|p| p.0 <= lo);
            for (y, _) in next.pts[i..].iter().take_while(|p| p.0 < hi) {
                all.push(w[0] + (*y - a) * (w[1] - w[0]) / (b - a));
            }
        }
        all.sort();
        all.dedup();
        if all.len() < 2 {
            all = vec![from, from + Rat::ONE];
        }
        Map { pts: all.into_iter().map(|x| (x, next.at(self.at(x)))).collect() }
    }

    /// The part of `[from, to]` where the value lies inside `[lo, hi]`.
    pub fn window(&self, from: Rat, to: Rat, lo: Rat, hi: Rat) -> Option<(Rat, Rat)> {
        let mut xs = vec![from, to];
        xs.extend(self.pts.iter().map(|p| p.0).filter(|x| *x > from && *x < to));
        xs.sort();
        xs.dedup();
        let mut found: Option<(Rat, Rat)> = None;
        for w in xs.windows(2) {
            let (a, b) = (self.at(w[0]), self.at(w[1]));
            let (ylo, yhi) = (a.min(b), a.max(b));
            if ylo >= hi || yhi <= lo {
                if !(ylo == yhi && ylo >= lo && ylo < hi) {
                    continue;
                }
            }
            let x = |y: Rat| if a == b { w[0] } else { w[0] + (y - a) * (w[1] - w[0]) / (b - a) };
            let (mut s, mut e) = (w[0], w[1]);
            if a != b {
                let (p, q) = (x(lo), x(hi));
                s = s.max(p.min(q));
                e = e.min(p.max(q));
            }
            if s < e {
                found = Some(found.map_or((s, e), |f| (f.0.min(s), f.1.max(e))));
            }
        }
        found
    }
}

/// What a time map becomes in our model.
pub struct Timing {
    pub src_in: f64,
    pub speed: Speed,
    /// The map plays both forwards and backwards, which one clip cannot hold.
    pub mixed: bool,
}

/// Reads the speed of a clip from a map of sequence seconds to source seconds.
pub fn timing(map: &Map, start: i64, duration: i64, rate: Rate) -> Timing {
    let at = |f: i64| map.at(Rat::frame(start + f, rate));
    let mut cuts = vec![0, duration];
    let first = map.pts.partition_point(|p| p.0.frames(rate) <= start);
    cuts.extend(map.pts[first..].iter().map(|p| p.0.frames(rate) - start).take_while(|f| *f < duration));
    cuts.sort();
    cuts.dedup();
    let speeds: Vec<(i64, f64)> = cuts.windows(2).map(|w| (w[0], ((at(w[1]) - at(w[0])) * Rat::rate(rate) / Rat::int(w[1] - w[0])).f64())).collect();
    let (head, tail) = (at(0).f64(), at(duration).f64());
    let slow = |v: f64| v.abs() < 1e-6;
    let mut speed = Speed::default();
    if speeds.iter().all(|s| slow(s.1)) {
        speed.freeze = true;
        return Timing { src_in: head, speed, mixed: false };
    }
    let mixed = speeds.iter().any(|s| s.1 > 1e-6) && speeds.iter().any(|s| s.1 < -1e-6);
    // A clip that turns round keeps the range it covers and its main direction.
    speed.reverse = tail < head || tail == head && speeds[0].1 < 0.0;
    let lo = cuts.iter().map(|f| at(*f).f64()).fold(f64::INFINITY, f64::min);
    let even = |v: f64| if (v - 1.0).abs() < 1e-7 { 1.0 } else { Rat::approx(v, 100_000).f64() };
    let (min, max) = speeds.iter().fold((f64::INFINITY, 0f64), |m, s| (m.0.min(s.1.abs()), m.1.max(s.1.abs())));
    if max - min < 1e-5 * max.max(1.0) {
        speed.rate = even((tail - head).abs() * rate.fps() / duration as f64).clamp(1e-4, 100.0);
    } else {
        let keys = speeds.iter().map(|(t, v)| Key { t: *t, v: Value::Num(v.abs().min(100.0)), ease: Ease::Hold }).collect::<Vec<_>>();
        speed.ramp = Some(Param { keys: keys.clone(), ..keys[0].v.clone().into() });
    }
    Timing { src_in: if speed.reverse || mixed { lo } else { head }, speed, mixed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::Content;

    const R: Rate = Rate::new(30000, 1001);

    fn clip(duration: i64, speed: Speed) -> Clip {
        let mut c = Clip::new(1, "c", Content::Null, 100, duration);
        c.src_in = R.seconds(45);
        c.speed = speed;
        c
    }

    fn back(c: &Clip) -> Timing {
        let pts = speed_points(c, R).into_iter().map(|(f, s)| (Rat::frame(c.start + f, R), Rat::seconds(s, &[R], 48000))).collect();
        timing(&Map::new(pts).unwrap(), c.start, c.duration, R)
    }

    #[test]
    fn simple_speeds_survive() {
        for speed in [
            Speed::default(),
            Speed { rate: 2.0, ..Speed::default() },
            Speed { rate: 0.4, reverse: true, ..Speed::default() },
            Speed { freeze: true, ..Speed::default() },
        ] {
            let c = clip(90, speed.clone());
            let t = back(&c);
            assert!((t.src_in - c.src_in).abs() < 1e-9 && !t.mixed, "{speed:?}");
            assert_eq!((t.speed.reverse, t.speed.freeze), (speed.reverse, speed.freeze));
            assert!((t.speed.rate - speed.rate).abs() < 1e-6 || speed.freeze, "{} {}", t.speed.rate, speed.rate);
        }
    }

    #[test]
    fn ramps_reach_the_same_frames() {
        for reverse in [false, true] {
            let mut ramp = Param::from(1.0);
            ramp.set_key(0, 1.0.into(), Some(Ease::EaseInOut));
            ramp.set_key(60, 4.0.into(), Some(Ease::Hold));
            ramp.set_key(100, 0.25.into(), Some(Ease::Linear));
            ramp.set_key(140, 1.0.into(), None);
            let c = clip(200, Speed { ramp: Some(ramp), reverse, ..Speed::default() });
            let t = back(&c);
            let mut d = c.clone();
            (d.src_in, d.speed) = (t.src_in, t.speed);
            let (a, b) = (c.time_map(R), d.time_map(R));
            for f in 0..200 {
                let off = (a.at(f as f64) - b.at(f as f64)).abs() * R.fps();
                assert!(off < 0.5, "reverse {reverse}, frame {f} is off by {off}");
            }
            assert!(speed_points(&c, R).len() < 40);
        }
    }

    #[test]
    fn maps_chain_and_clip() {
        let s = |n: i64| Rat::int(n);
        let half = Map::new(vec![(s(0), s(0)), (s(10), s(5)), (s(20), s(0))]).unwrap();
        let outer = Map::shift(s(100), s(2));
        let m = outer.then(&half, s(100), s(115));
        assert_eq!(m.at(s(100)), s(1));
        assert_eq!(m.at(s(108)), s(5));
        assert_eq!(m.at(s(110)), s(4));
        assert_eq!(outer.window(s(100), s(115), s(5), s(7)), Some((s(103), s(105))));
        assert_eq!(outer.window(s(100), s(115), s(50), s(70)), None);
        let t = timing(&m, 100 * 24, 10 * 24, Rate::new(24, 1));
        assert!(t.mixed);
    }

    #[test]
    fn baking_keeps_the_shape() {
        let mut p = Param::from(0.0);
        p.set_key(0, 0.0.into(), Some(Ease::EaseInOut));
        p.set_key(50, 100.0.into(), Some(Ease::Hold));
        p.set_key(80, 10.0.into(), None);
        let b = bake(&p, 100, 30.0, 0.25).unwrap();
        assert!(b.flattened && b.keys.len() < 30, "{}", b.keys.len());
        let q = keyed(b.keys.into_iter().map(|(t, v)| (t, Value::Num(v[0]))).collect());
        for f in 0..100 {
            assert!((p.at(f as f64, 30.0).num() - q.at(f as f64, 30.0).num()).abs() <= 0.251, "frame {f}");
        }
        assert!(bake(&Param::from(3.0), 100, 30.0, 0.1).is_none());
    }
}
