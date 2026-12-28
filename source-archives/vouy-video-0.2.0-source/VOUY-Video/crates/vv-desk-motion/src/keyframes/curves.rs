//! The arithmetic of the graph editor. An ease goes from 0 to 1 between two keyframes and is shared by all dimensions of a
//! setting; here it becomes handles with a time and a value, and back.

use std::collections::BTreeMap;

use vv_core::model::Sequence;
use vv_core::{Command, Ease, Id, Key, Value};

use super::keys::{KeyId, keys_of};

/// How far a handle may go above or below its two keys, in heights between them.
const FAR: f64 = 4.;

/// One dimension between two keyframes. Times are frames of the clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub t0: f64,
    pub t1: f64,
    pub v0: f64,
    pub v1: f64,
    pub ease: Ease,
}

/// A number of a value. Colours written as text are split too.
pub fn part(v: &Value, dim: usize) -> f64 {
    match v {
        Value::Text(_) => v.color().get(dim).copied().unwrap_or(0.) as f64,
        Value::Vec(l) => l.get(dim).copied().unwrap_or(0.),
        v => v.num(),
    }
}

/// The value with one of its numbers replaced.
pub fn with_part(v: &Value, dim: usize, to: f64) -> Value {
    match v {
        Value::Text(_) => {
            let mut c = v.color().map(|x| x as f64);
            c[dim.min(3)] = to;
            Value::from(c)
        }
        Value::Vec(l) => {
            let mut l = l.clone();
            if let Some(x) = l.get_mut(dim) {
                *x = to;
            }
            Value::Vec(l)
        }
        _ => Value::Num(to),
    }
}

/// Width and height after one of them changed to `to`, with the shape they had.
pub fn in_step(p: [f64; 2], dim: usize, to: f64) -> [f64; 2] {
    let was = p[dim.min(1)];
    if was.abs() > 1e-6 { p.map(|x| x * to / was) } else { [to; 2] }
}

/// The dimension that changes most between two values.
pub fn leading(a: &Value, b: &Value, dims: usize) -> usize {
    (0..dims).max_by(|x, y| (part(a, *x) - part(b, *x)).abs().total_cmp(&(part(a, *y) - part(b, *y)).abs()).then(y.cmp(x))).unwrap_or(0)
}

impl Stretch {
    pub fn between(a: &Key, b: &Key, dim: usize) -> Self {
        Self { t0: a.t as f64, t1: b.t as f64, v0: part(&a.v, dim), v1: part(&b.v, dim), ease: a.ease }
    }

    fn long(&self) -> f64 {
        (self.t1 - self.t0).max(1.)
    }

    fn high(&self) -> f64 {
        self.v1 - self.v0
    }

    pub fn at(&self, t: f64) -> f64 {
        self.v0 + self.high() * self.ease.at((t - self.t0) / self.long())
    }

    /// Whether handles describe this ease. Springs, bounces and holds have none until one is pulled.
    pub fn has_handles(&self) -> bool {
        !matches!(self.ease, Ease::Hold | Ease::ElasticOut | Ease::BounceOut | Ease::Spring { .. })
    }

    /// The handles as x and y from 0 to 1. A straight line gets them a third in, where they can be grabbed.
    pub fn handles(&self) -> [f64; 4] {
        match self.ease {
            Ease::Linear | Ease::Hold | Ease::ElasticOut | Ease::BounceOut | Ease::Spring { .. } => [1. / 3., 1. / 3., 2. / 3., 2. / 3.],
            e => e.handles(),
        }
    }

    /// The time and value of the handle that leaves the first key, or of the one that arrives at the second.
    pub fn handle(&self, arrives: bool) -> [f64; 2] {
        let h = self.handles();
        let (x, y) = if arrives { (h[2], h[3]) } else { (h[0], h[1]) };
        [self.t0 + x * self.long(), self.v0 + y * self.high()]
    }

    /// The ease with one handle pulled to a time and value.
    pub fn pulled(&self, arrives: bool, to: [f64; 2]) -> Ease {
        let mut h = self.handles();
        let x = ((to[0] - self.t0) / self.long()).clamp(0., 1.);
        // Between equal values a handle has no height.
        let y = if self.high().abs() < 1e-9 { if arrives { 1. } else { 0. } } else { ((to[1] - self.v0) / self.high()).clamp(-FAR, 1. + FAR) };
        let i = if arrives { 2 } else { 0 };
        (h[i], h[i + 1]) = (x, y);
        Ease::Bezier(h)
    }

    /// Value per frame where the curve leaves the first key, or arrives at the second.
    pub fn slope(&self, arrives: bool) -> f64 {
        let h = self.handles();
        let (x, y) = if arrives { (1. - h[2], 1. - h[3]) } else { (h[0], h[1]) };
        y * self.high() / (x.max(1e-3) * self.long())
    }

    /// The ease that leaves or arrives with a slope. The handle keeps its reach.
    pub fn with_slope(&self, arrives: bool, slope: f64) -> Ease {
        let h = self.handles();
        let x = if arrives { 1. - h[2] } else { h[0] }.max(0.05) * self.long();
        let to = if arrives { [self.t1 - x, self.v1 - slope * x] } else { [self.t0 + x, self.v0 + slope * x] };
        self.pulled(arrives, to)
    }

    /// How fast the value changes at a time, in units per frame.
    pub fn speed(&self, t: f64) -> f64 {
        let e = (self.long() * 0.002).max(0.01);
        let (a, b) = ((t - e).max(self.t0), (t + e).min(self.t1));
        if b <= a { 0. } else { (self.at(b) - self.at(a)) / (b - a) }
    }
}

/// Cuts an ease in two at a moment, so that both parts together move like the whole did. Springs and bounces cannot be cut;
/// their parts are straight.
pub fn split(e: Ease, at: f64) -> (Ease, Ease) {
    let h = match e {
        Ease::Hold => return (Ease::Hold, Ease::Hold),
        Ease::Linear | Ease::ElasticOut | Ease::BounceOut | Ease::Spring { .. } => return (Ease::Linear, Ease::Linear),
        e => e.handles(),
    };
    // The place on the curve whose time is `at`.
    let x = |s: f64| 3. * (1. - s) * (1. - s) * s * h[0] + 3. * (1. - s) * s * s * h[2] + s * s * s;
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.;
        if x(mid) < at { lo = mid } else { hi = mid }
    }
    let s = (lo + hi) / 2.;
    let mix = |a: [f64; 2], b: [f64; 2]| [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s];
    let (p0, p1, p2, p3) = ([0., 0.], [h[0], h[1]], [h[2], h[3]], [1., 1.]);
    let (a, b, c) = (mix(p0, p1), mix(p1, p2), mix(p2, p3));
    let (d, f) = (mix(a, b), mix(b, c));
    let m = mix(d, f);
    let part = |from: [f64; 2], to: [f64; 2], p: [f64; 2], q: [f64; 2]| {
        let (w, h) = (to[0] - from[0], to[1] - from[1]);
        if w < 1e-6 || h.abs() < 1e-6 {
            return Ease::Linear;
        }
        Ease::Bezier([(p[0] - from[0]) / w, (p[1] - from[1]) / h, (q[0] - from[0]) / w, (q[1] - from[1]) / h])
    };
    (part(p0, m, a, d), part(m, p3, f, c))
}

/// What a button does to the curve around a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Comes to rest at the key.
    Flat,
    /// Passes through without a bend, and rests at a peak.
    Smooth,
    /// Gives both sides of a bend the same direction.
    Unify,
}

/// The slope a smooth curve has at a key.
fn smooth_slope(keys: &[Key], i: usize, dim: usize) -> f64 {
    let v = |i: usize| (keys[i].t as f64, part(&keys[i].v, dim));
    let (Some(b), Some(a)) = (i.checked_sub(1), (i + 1 < keys.len()).then_some(i + 1)) else { return 0. };
    let ((t0, v0), (_, v1), (t2, v2)) = (v(b), v(i), v(a));
    if (v1 - v0) * (v2 - v1) <= 0. { 0. } else { (v2 - v0) / (t2 - t0).max(1.) }
}

/// Changes the eases on both sides of the given keys.
pub fn shape(s: &Sequence, keys: &[KeyId], how: Shape, dims: impl Fn(Id, &str) -> usize) -> Vec<Command> {
    let mut out: BTreeMap<(Id, &str, i64), Ease> = BTreeMap::new();
    for (id, path, t) in keys {
        let Some((_, c)) = s.find_clip(*id) else { continue };
        let list = keys_of(c, path);
        let Some(i) = list.iter().position(|k| k.t == *t) else { continue };
        let n = dims(*id, path).max(1);
        let slope = |dim: usize| match how {
            Shape::Flat => 0.,
            Shape::Smooth => smooth_slope(list, i, dim),
            Shape::Unify if i == 0 || i + 1 == list.len() => f64::NAN,
            Shape::Unify => (Stretch::between(&list[i - 1], &list[i], dim).slope(true) + Stretch::between(&list[i], &list[i + 1], dim).slope(false)) / 2.,
        };
        for arrives in [false, true] {
            let Some(a) = (if arrives { i.checked_sub(1) } else { (i + 1 < list.len()).then_some(i) }) else { continue };
            let dim = leading(&list[a].v, &list[a + 1].v, n);
            let to = slope(dim);
            if to.is_nan() {
                continue;
            }
            let place = (*id, path.as_str(), list[a].t);
            let mut st = Stretch::between(&list[a], &list[a + 1], dim);
            if let Some(e) = out.get(&place) {
                st.ease = *e;
            }
            out.insert(place, st.with_slope(arrives, to));
        }
    }
    out.into_iter().map(|((clip, path, t), ease)| Command::SetEase { clip, path: path.into(), frame: Some(t), ease }).collect()
}

/// Whether the curve goes through key `i` without a bend, seen in the dimension that changes most.
pub fn is_joined(keys: &[Key], i: usize, dims: usize) -> bool {
    if i == 0 || i + 1 >= keys.len() {
        return false;
    }
    let dim = leading(&keys[i - 1].v, &keys[i + 1].v, dims.max(1));
    let (a, b) = (Stretch::between(&keys[i - 1], &keys[i], dim), Stretch::between(&keys[i], &keys[i + 1], dim));
    if !a.has_handles() || !b.has_handles() {
        return false;
    }
    let (x, y) = (a.slope(true), b.slope(false));
    (x - y).abs() <= 0.02 * (x.abs() + y.abs()).max(1e-6)
}

/// The lowest and highest of a number of the keyframes.
pub fn ends(keys: &[Key], dim: usize) -> Option<(f64, f64)> {
    let all = || keys.iter().map(|k| part(&k.v, dim));
    keys.first().map(|_| (all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max)))
}

/// The lowest and highest value the curve reaches.
pub fn extent(keys: &[Key], dim: usize, speed: bool) -> Option<(f64, f64)> {
    let mut out: Option<(f64, f64)> = None;
    let mut add = |v: f64| out = Some(out.map_or((v, v), |(a, b): (f64, f64)| (a.min(v), b.max(v))));
    if !speed {
        keys.iter().for_each(|k| add(part(&k.v, dim)));
    }
    for w in keys.windows(2) {
        let st = Stretch::between(&w[0], &w[1], dim);
        for i in 0..=24 {
            let t = st.t0 + (st.t1 - st.t0) * i as f64 / 24.;
            add(if speed { st.speed(t) } else { st.at(t) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyframes::keys::tests::sample;

    fn st(ease: Ease) -> Stretch {
        Stretch { t0: 10., t1: 30., v0: 100., v1: 300., ease }
    }

    #[test]
    fn a_pulled_handle_is_where_the_pointer_is() {
        let s = st(Ease::Linear);
        for (arrives, to) in [(false, [16., 120.]), (true, [22., 350.])] {
            let s = Stretch { ease: s.pulled(arrives, to), ..s };
            let at = s.handle(arrives);
            assert!((at[0] - to[0]).abs() < 1e-9 && (at[1] - to[1]).abs() < 1e-9);
        }
        let Ease::Bezier(h) = s.pulled(false, [0., 0.]) else { panic!() };
        assert_eq!(h[0], 0., "a handle never goes back in time");
        let even = Stretch { v1: 100., ..s };
        assert!(even.pulled(false, [15., 400.]).at(0.5).is_finite());
    }

    #[test]
    fn slopes_go_in_and_come_out() {
        for e in [Ease::Linear, Ease::EaseInOut, Ease::Bezier([0.2, 0.7, 0.4, 0.8])] {
            for arrives in [false, true] {
                let s = Stretch { ease: st(e).with_slope(arrives, 14.), ..st(e) };
                assert!((s.slope(arrives) - 14.).abs() < 1e-6, "{e:?}");
            }
        }
        assert!((st(Ease::Linear).slope(false) - 10.).abs() < 1e-9);
        assert!((st(Ease::Linear).speed(20.) - 10.).abs() < 1e-6);
        assert!(st(Ease::EaseInOut).speed(20.) > 10.);
    }

    #[test]
    fn flat_keys_rest_and_smooth_ones_pass() {
        let (mut e, a, _) = sample();
        let path = "transform.position".to_string();
        let sel = [(a, path.clone(), 20)];
        let get = |e: &vv_core::Editor| keys_of(e.project().active().find_clip(a).unwrap().1, &path).to_vec();
        for c in shape(e.project().active(), &sel, Shape::Flat, |_, _| 2) {
            e.apply(c).unwrap();
        }
        let k = get(&e);
        assert!(Stretch::between(&k[0], &k[1], 0).slope(true).abs() < 1e-9 && Stretch::between(&k[1], &k[2], 0).slope(false).abs() < 1e-9);
        assert!(is_joined(&k, 1, 2));
        for c in shape(e.project().active(), &sel, Shape::Smooth, |_, _| 2) {
            e.apply(c).unwrap();
        }
        let k = get(&e);
        assert!((Stretch::between(&k[0], &k[1], 0).slope(true) - 10.).abs() < 1e-6);
        assert!(is_joined(&k, 1, 2));
        assert!(!is_joined(&k, 0, 2));
    }

    #[test]
    fn unified_handles_share_their_direction() {
        let (mut e, a, _) = sample();
        let path = "transform.position".to_string();
        let set = |t, h| Command::SetEase { clip: a, path: path.clone(), frame: Some(t), ease: Ease::Bezier(h) };
        e.apply(set(10, [0.3, 0.3, 0.5, 0.2])).unwrap();
        e.apply(set(20, [0.3, 0.1, 0.6, 0.9])).unwrap();
        let get = |e: &vv_core::Editor| keys_of(e.project().active().find_clip(a).unwrap().1, &path).to_vec();
        assert!(!is_joined(&get(&e), 1, 2));
        for c in shape(e.project().active(), &[(a, path.clone(), 20)], Shape::Unify, |_, _| 2) {
            e.apply(c).unwrap();
        }
        assert!(is_joined(&get(&e), 1, 2));
    }

    #[test]
    fn a_cut_ease_moves_like_the_whole() {
        for e in [Ease::EaseInOut, Ease::BackIn, Ease::Bezier([0.1, 0.8, 0.4, 0.9])] {
            for at in [0.3, 0.7] {
                let (a, b) = split(e, at);
                let y = e.at(at);
                for k in [0.2, 0.5, 0.9] {
                    assert!((a.at(k) * y - e.at(k * at)).abs() < 1e-4, "{e:?}");
                    assert!((y + b.at(k) * (1. - y) - e.at(at + k * (1. - at))).abs() < 1e-4, "{e:?}");
                }
            }
        }
        assert_eq!(split(Ease::Linear, 0.5), (Ease::Linear, Ease::Linear));
    }

    #[test]
    fn parts_of_values() {
        assert_eq!(part(&"#ff0000".into(), 0), 1.);
        assert_eq!(with_part(&[1., 2.].into(), 1, 9.), Value::Vec(vec![1., 9.]));
        assert_eq!(in_step([100., 50.], 0, 120.), [120., 60.]);
        assert_eq!(in_step([0., 50.], 0, 30.), [30., 30.]);
        assert_eq!(with_part(&3.0.into(), 0, 4.), Value::Num(4.));
        assert_eq!(leading(&[0., 0.].into(), &[1., -5.].into(), 2), 1);
        let k = |t, v: f64| Key { t, v: v.into(), ease: Ease::BackOut };
        let (lo, hi) = extent(&[k(0, 0.), k(10, 10.)], 0, false).unwrap();
        assert!(lo == 0. && hi > 10., "an overshoot counts: {hi}");
    }
}
