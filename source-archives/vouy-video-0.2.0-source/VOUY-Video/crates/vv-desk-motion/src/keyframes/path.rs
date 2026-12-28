//! The path of a moving clip over the preview: a line with a dot for every frame, the keyframes of its position as points,
//! and a handle in the middle of every stretch that bends it.
//!
//! The preview calls [`overlay`] with the place of its picture. Everything else is here.

use gpui::{AnyElement, App, CursorStyle, IntoElement, MouseButton, MouseDownEvent, Pixels, Point, Window, canvas, deferred, div, fill, point, prelude::*, px, size};
use vv_core::model::{Clip, Content, Sequence, TrackKind};
use vv_core::registry::TRANSFORM;
use vv_core::{Command, Ease, Id, Key, Value};

use super::curves::split;
use super::keys::{KeyId, keys_of};
use super::view::line;
use super::work::work;
use crate::stage::Stage;
use crate::state::{app, transport};
use crate::theme::{BW, BW_SEL, Theme};
use crate::ui::{Item, Phase, Place, Track, drag_tip, item, nth, open_menu, pointer_area, show_number, tip};

const PATH: &str = "transform.position";
/// Points on a bent stretch.
const PARTS: usize = 64;

fn far(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Whether the clip goes along a curve through its keyframes, or straight from one to the next.
pub fn is_curved(c: &Clip) -> bool {
    c.transform.get("spatial_curve").is_none_or(|p| p.value.bool()) && keys_of(c, PATH).len() > 2
}

/// The way from key `i` to the next one, as the renderer draws it: a centripetal Catmull-Rom curve that ends where the
/// clip jumps or rests.
pub fn stretch(keys: &[Key], i: usize, curved: bool) -> Vec<[f64; 2]> {
    let (a, b) = (keys[i].v.point(), keys[i + 1].v.point());
    let last = keys.len() - 1;
    let before = (i > 0 && keys[i - 1].ease != Ease::Hold).then(|| keys[i - 1].v.point()).filter(|p| far(*p, a) > 1e-6);
    let after = (i + 2 <= last && keys[i + 1].ease != Ease::Hold).then(|| keys[i + 2].v.point()).filter(|p| far(*p, b) > 1e-6);
    if !curved || far(a, b) < 1e-6 || (before.is_none() && after.is_none()) {
        return vec![a, b];
    }
    let d = far(a, b).sqrt();
    let slope = |p: [f64; 2], q: [f64; 2], r: [f64; 2], pq: f64, qr: f64| -> [f64; 2] {
        std::array::from_fn(|c| d * ((q[c] - p[c]) / pq - (r[c] - p[c]) / (pq + qr) + (r[c] - q[c]) / qr))
    };
    let start = before.map(|p| slope(p, a, b, far(p, a).sqrt(), d));
    let end = after.map(|p| slope(a, b, p, d, far(b, p).sqrt()));
    let relaxed = |o: [f64; 2]| -> [f64; 2] { std::array::from_fn(|c| (3. * (b[c] - a[c]) - o[c]) / 2.) };
    let m0 = start.unwrap_or_else(|| relaxed(end.unwrap_or_default()));
    let m1 = end.unwrap_or_else(|| relaxed(m0));
    (0..=PARTS)
        .map(|k| {
            let t = k as f64 / PARTS as f64;
            let (t2, t3) = (t * t, t * t * t);
            std::array::from_fn(|c| (2. * t3 - 3. * t2 + 1.) * a[c] + (t3 - 2. * t2 + t) * m0[c] + (3. * t2 - 2. * t3) * b[c] + (t3 - t2) * m1[c])
        })
        .collect()
}

/// The point after a part of the length of a line. Parts below 0 and above 1 go on straight ahead.
fn along(points: &[[f64; 2]], part: f64) -> [f64; 2] {
    let total: f64 = points.windows(2).map(|w| far(w[0], w[1])).sum();
    let want = part * total;
    let mut gone = 0.;
    let n = points.len() - 1;
    for (i, w) in points.windows(2).enumerate() {
        let l = far(w[0], w[1]);
        if want <= gone + l || i + 1 == n {
            let k = (want - gone) / l.max(1e-12);
            return [w[0][0] + (w[1][0] - w[0][0]) * k, w[0][1] + (w[1][1] - w[0][1]) * k];
        }
        gone += l;
    }
    points[0]
}

/// Where the keyframes put the clip at a frame, before an expression.
pub fn point_at(keys: &[Key], curved: bool, frame: f64) -> [f64; 2] {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else { return [0.; 2] };
    if frame <= first.t as f64 {
        return first.v.point();
    }
    if frame >= last.t as f64 {
        return last.v.point();
    }
    let i = keys.partition_point(|k| k.t as f64 <= frame) - 1;
    let e = keys[i].ease.at((frame - keys[i].t as f64) / (keys[i + 1].t - keys[i].t).max(1) as f64);
    along(&stretch(keys, i, curved), e)
}

/// A flat map: turns and scales, then moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flat {
    m: [f64; 4],
    by: [f64; 2],
}

impl Flat {
    pub const SAME: Flat = Flat { m: [1., 0., 0., 1.], by: [0.; 2] };

    pub fn out(&self, p: [f64; 2]) -> [f64; 2] {
        let d = self.turn(p);
        [d[0] + self.by[0], d[1] + self.by[1]]
    }

    fn turn(&self, p: [f64; 2]) -> [f64; 2] {
        let m = &self.m;
        [m[0] * p[0] + m[1] * p[1], m[2] * p[0] + m[3] * p[1]]
    }

    fn after(&self, o: &Flat) -> Flat {
        let (x, y) = (self.turn([o.m[0], o.m[2]]), self.turn([o.m[1], o.m[3]]));
        Flat { m: [x[0], y[0], x[1], y[1]], by: self.out(o.by) }
    }

    /// The way before the map that becomes `d` after it. `None` when the map squeezes everything flat.
    pub fn way_back(&self, d: [f64; 2]) -> Option<[f64; 2]> {
        let m = &self.m;
        let det = m[0] * m[3] - m[1] * m[2];
        (det.abs() > 1e-9).then(|| [(m[3] * d[0] - m[1] * d[1]) / det, (m[0] * d[1] - m[2] * d[0]) / det])
    }
}

/// Where a clip puts its own picture and what hangs on it, without its parents.
pub fn placed(c: &Clip, frame: f64, fps: f64) -> Flat {
    let v = |key: &str, at: f64| TRANSFORM.value(&c.transform, key, at, fps);
    let curved = is_curved(c);
    let at = |f: f64| {
        if keys_of(c, PATH).is_empty() || c.transform.get("position").is_some_and(|p| p.expr.is_some()) {
            v("position", f).point()
        } else {
            point_at(keys_of(c, PATH), curved, f)
        }
    };
    let (pos, scale, anchor) = (at(frame), v("scale", frame).point().map(|s| s / 100.), v("anchor", frame).point());
    let mut turn = v("rotation", frame).num();
    if v("auto_orient", frame).bool() {
        let (a, b) = (at(frame - 0.5), at(frame + 0.5));
        if far(a, b) > 1e-4 {
            turn += (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
        }
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let k = v("skew", frame).num().clamp(-89., 89.).to_radians().tan();
    let m = [cos * scale[0], (cos * k - sin) * scale[1], sin * scale[0], (sin * k + cos) * scale[1]];
    let f = Flat { m, by: [0.; 2] };
    let a = f.turn(anchor);
    Flat { m, by: [pos[0] - a[0], pos[1] - a[1]] }
}

/// The map from the numbers of a clip's position to the picture, through its parents. `None` when depth plays a part.
pub fn ground(s: &Sequence, c: &Clip, frame: i64) -> Option<Flat> {
    let mut out = Flat::SAME;
    let (mut next, mut three_d) = (c.parent, c.three_d);
    for _ in 0..32 {
        let Some((_, p)) = next.filter(|id| *id != c.id).and_then(|id| s.find_clip(id)) else { break };
        out = placed(p, (frame - p.start) as f64, s.settings.rate.fps()).after(&out);
        three_d |= p.three_d;
        next = p.parent;
    }
    (!three_d).then_some(out)
}

/// The commands that bend a stretch: a new keyframe where half of the way is done, at `to`. The timing stays the same.
pub fn bend(clip: Id, keys: &[Key], i: usize, to: [f64; 2]) -> Vec<Command> {
    let (a, b) = (&keys[i], &keys[i + 1]);
    let long = b.t - a.t;
    // The frame where the ease is half way.
    let half = (1..long).min_by(|x, y| {
        let off = |f: &i64| (a.ease.at(*f as f64 / long as f64) - 0.5).abs();
        off(x).total_cmp(&off(y))
    });
    let Some(half) = half else { return vec![] };
    let (first, second) = split(a.ease, half as f64 / long as f64);
    vec![
        Command::SetEase { clip, path: PATH.into(), frame: Some(a.t), ease: first },
        Command::SetKey { clip, path: PATH.into(), frame: a.t + half, value: to.into(), ease: Some(second) },
    ]
}

/// The layer that is worked on, when it moves from place to place and is in the picture now.
fn held(cx: &App) -> Option<(Clip, Flat)> {
    let s = app(cx).read(cx);
    if s.cinema || transport(cx).read(cx).playing {
        return None;
    }
    let at = s.playhead();
    let w = work(cx);
    let (t, c) = w.seq.find_clip(super::layer(cx)?)?;
    let seen = t.kind == TrackKind::Video && !t.locked && !t.hidden && c.enabled && c.contains(at) && !matches!(c.content, Content::Camera);
    if !seen || keys_of(c, PATH).len() < 2 || super::keys::ruled(c, PATH) {
        return None;
    }
    if !w.layers.contains(&c.id) {
        return Some(((**c).clone(), ground(s.sequence(), c, at)?));
    }
    // A layer lies in the picture of its title, and that lies in the film as the title does.
    let outer = w.outer(c.id)?;
    let inner = s.project.title_of(outer)?;
    let (_, own) = inner.find_clip(c.id)?;
    let fps = s.sequence().settings.rate.fps();
    let film = placed(outer, (at - outer.start) as f64, fps);
    let up = ground(s.sequence(), outer, at)?;
    Some(((**c).clone(), up.after(&film).after(&ground(inner, own, at - c.start + own.start)?)))
}

/// What was grabbed, and where the point was.
#[derive(Clone)]
struct Grab {
    base: Clip,
    /// The key, or the stretch that a middle handle bends.
    key: Result<i64, usize>,
    from: [f64; 2],
}

fn round(p: [f64; 2]) -> Value {
    p.map(|v| (v * 10.).round() / 10.).into()
}

fn switch(clip: Id, key: &'static str, label: &'static str, on: bool, cx: &mut App) {
    let c = Command::SetParam { clip, path: format!("transform.{key}"), value: Value::Bool(on) };
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, vec![c], cx));
}

fn menu(clip: Id, t: i64, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let w = work(cx);
    let Some(c) = w.find(clip) else { return };
    let (start, curved) = (c.start, c.transform.get("spatial_curve").is_none_or(|p| p.value.bool()));
    let follows = c.transform.get("auto_orient").is_some_and(|p| p.value.bool());
    let items: Vec<Item> = vec![
        item("Go to this keyframe", move |_, cx| transport(cx).update(cx, |p, cx| p.scrub(start + t, cx))).icon("keyframe").into(),
        item("Delete keyframe", move |_, cx| {
            let c = Command::RemoveKey { clip, path: PATH.into(), frame: t };
            app(cx).update(cx, |s, cx| _ = s.edit_all("Remove keyframe", vec![c], cx));
        })
        .icon("trash")
        .into(),
        Item::Line,
        item("Round path", move |_, cx| switch(clip, "spatial_curve", "Change motion path", !curved, cx)).checked(curved).into(),
        item("Turn along the path", move |_, cx| switch(clip, "auto_orient", "Turn along path", !follows, cx)).checked(follows).into(),
    ];
    open_menu(Place::At(at), items, window, cx);
}

/// The path of the selected clip, for the layer above the picture. `stage` tells where the picture lies in the element that
/// this is put into. `None` when nothing that is selected moves.
pub fn overlay(stage: Stage, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let (clip, ground) = held(cx)?;
    let t = *Theme::get(cx);
    let id = clip.id;
    let keys = keys_of(&clip, PATH).to_vec();
    let curved = is_curved(&clip);
    let out = move |p: [f64; 2]| stage.out(ground.out(p));
    let grab = window.use_keyed_state(("path", id), cx, |_, _| None::<Grab>);
    let moved = move |g: &Grab, by: Point<Pixels>| -> Option<Vec<Command>> {
        let d = ground.way_back([f32::from(by.x) as f64 / stage.scale as f64, f32::from(by.y) as f64 / stage.scale as f64])?;
        let to = [g.from[0] + d[0], g.from[1] + d[1]];
        Some(match g.key {
            Ok(frame) => vec![Command::SetKey { clip: id, path: PATH.into(), frame, value: round(to), ease: None }],
            Err(i) => {
                let mut list = bend(id, keys_of(&g.base, PATH), i, to);
                if let Some(Command::SetKey { value, .. }) = list.last_mut() {
                    *value = round(to);
                }
                list
            }
        })
    };
    let handle = |name: &'static str, n: u64, key: Result<i64, usize>, from: [f64; 2], size: f32| {
        let (grab, base) = (grab.clone(), clip.clone());
        let at = out(from);
        div().absolute().left(px(at.0 - size / 2.)).top(px(at.1 - size / 2.)).size(px(size)).child(
            pointer_area(nth(name, n), CursorStyle::PointingHand, move |tr, _, cx| {
                let phase = match tr {
                    Track::Down(p) => {
                        if p.clicks == 2
                            && let Ok(t) = key
                        {
                            let to = base.start + t;
                            return transport(cx).update(cx, |p, cx| p.scrub(to, cx));
                        }
                        grab.update(cx, |g, _| *g = Some(Grab { base: base.clone(), key, from }));
                        if let Ok(t) = key {
                            let k: KeyId = (id, PATH.into(), t);
                            super::choose(super::Chosen { layer: Some(id), settings: vec![(id, PATH.into())], dim: None }, cx);
                            app(cx).update(cx, |s, cx| {
                                s.selection.keys = vec![k];
                                cx.notify();
                            });
                        }
                        return;
                    }
                    Track::Move(p) if !p.moved() => return,
                    Track::Move(p) => (Phase::Live, p.pos - p.start),
                    Track::Up(p) if !p.moved() => return grab.update(cx, |g, _| *g = None),
                    Track::Up(p) => (Phase::Done, p.pos - p.start),
                    Track::Cancel => (Phase::Cancel, Point::default()),
                };
                let Some(g) = grab.read(cx).clone() else { return };
                if phase.0 != Phase::Live {
                    grab.update(cx, |g, _| *g = None);
                }
                if let Some(list) = moved(&g, phase.1) {
                    let label = if g.key.is_ok() { "Move point on the path" } else { "Bend the path" };
                    app(cx).update(cx, |s, cx| _ = s.slide(label, list, phase.0, cx));
                }
            })
            .grow(px(4.)),
        )
    };
    let selected: Vec<i64> = app(cx).read(cx).selection.keys.iter().filter(|k| k.0 == id && k.1 == PATH).map(|k| k.2).collect();
    let mut parts: Vec<AnyElement> = vec![];
    let mut lines: Vec<Vec<(f32, f32)>> = vec![];
    for i in 0..keys.len() - 1 {
        if keys[i].ease == Ease::Hold {
            continue;
        }
        let way = stretch(&keys, i, curved);
        let on_screen: Vec<(f32, f32)> = way.iter().map(|p| out(*p)).collect();
        let long: f32 = on_screen.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
        // While a bend is under way its new point is a keyframe already.
        if long > 48. && keys[i + 1].t - keys[i].t > 1 {
            parts.push(
                handle("bend", i as u64, Err(i), along(&way, 0.5), 9.)
                    .id(nth("bend-tip", i as u64))
                    .tooltip(tip("Drag to bend the path", None))
                    .child(div().size_full().rounded_full().border(BW_SEL).border_color(t.hand).bg(t.edge))
                    .into_any_element(),
            );
        }
        lines.push(on_screen);
    }
    let n = keys.len();
    for (i, k) in keys.iter().enumerate() {
        let on = selected.contains(&k.t);
        let (frame, p) = (k.t, k.v.point());
        let says = format!("Keyframe {}  {}, {}", i + 1, show_number(p[0], 0), show_number(p[1], 0));
        // The first one is dark, so that the way has a direction.
        let (fill, rim) = if i == 0 && n > 1 { (t.edge.alpha(1.), t.hand) } else { (t.hand, t.edge) };
        let r = if on { 7. } else { 5.5 };
        let mark = canvas(|_, _, _| {}, move |b, _, window, _| super::view::mark(b.center(), super::view::Mark::Diamond, r, fill, rim, window)).size_full();
        parts.push(
            handle("point", i as u64, Ok(k.t), p, 14.)
                .id(nth("spot", i as u64))
                .child(mark)
                .when(grab.read(cx).is_none(), |d| d.tooltip(tip(says.clone(), None)))
                .when(grab.read(cx).as_ref().is_some_and(|g| g.key == Ok(frame)), |d| {
                    // While it is dragged its place stands beside it.
                    d.child(deferred(drag_tip(says, point(px(14.), px(7.)), cx)))
                })
                .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    menu(id, frame, e.position, window, cx);
                })
                .into_any_element(),
        );
    }
    let (first, last) = (keys[0].t, keys[keys.len() - 1].t);
    let long: f32 = lines.iter().flat_map(|l| l.windows(2)).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
    // One dot for every frame, or for every second, fifth and so on when they would touch.
    let every = [1i64, 2, 5, 10, 25, 50, 100, 250, 1000].into_iter().find(|n| long / ((last - first) as f32 / *n as f32).max(1.) >= 5.).unwrap_or(1000);
    let dots: Vec<(f32, f32)> = (first..=last).step_by(every as usize).map(|f| out(point_at(&keys, curved, f as f64))).collect();
    let picture = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let at = |p: &(f32, f32)| b.origin + point(px(p.0), px(p.1));
            for l in &lines {
                let l: Vec<_> = l.iter().map(at).collect();
                line(&l, 3., t.edge, window);
                line(&l, 1., t.hand, window);
            }
            for d in &dots {
                let r = gpui::Bounds::centered_at(at(d), size(px(4.), px(4.)));
                window.paint_quad(fill(r, t.hand).corner_radii(px(2.)).border_widths(BW).border_color(t.edge));
            }
        },
    )
    .absolute()
    .size_full();
    Some(div().absolute().inset_0().child(picture).children(parts).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoMedia;

    impl vv_engine::render::Sources for NoMedia {
        fn picture(&self, _: &vv_core::MediaItem, _: f64, _: (usize, usize), _: vv_core::ColorMode) -> Option<std::sync::Arc<vv_frame::Frame>> {
            None
        }

        fn lut(&self, _: &str) -> Option<std::sync::Arc<vv_engine::render::Lut>> {
            None
        }
    }

    fn key(t: i64, x: f64, y: f64, ease: Ease) -> Key {
        Key { t, v: [x, y].into(), ease }
    }

    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        far(a, b) < 0.6
    }

    #[test]
    fn the_path_goes_through_its_keys() {
        let k = [key(0, 0., 0., Ease::Linear), key(10, 100., 80., Ease::EaseInOut), key(20, 200., 0., Ease::Linear), key(30, 260., 0., Ease::Linear)];
        for q in &k {
            assert!(near(point_at(&k, true, q.t as f64), q.v.point()));
        }
        assert_eq!(stretch(&k, 0, false).len(), 2);
        assert_eq!(stretch(&k, 0, true).len(), PARTS + 1);
        let straight = point_at(&k, false, 5.);
        assert!(near(straight, [50., 40.]) && !near(point_at(&k, true, 5.), straight));
        let hold = [k[0].clone(), key(10, 100., 80., Ease::Hold), k[2].clone()];
        assert!(near(point_at(&hold, true, 19.), [100., 80.]));
    }

    #[test]
    fn maps_go_there_and_back() {
        let (s, c) = 0.7_f64.sin_cos();
        let f = Flat { m: [2. * c, -3. * s, 2. * s, 3. * c], by: [10., -4.] };
        let (a, b) = (f.out([5., 6.]), f.out([9., 1.]));
        let back = f.way_back([b[0] - a[0], b[1] - a[1]]).unwrap();
        assert!(far(back, [4., -5.]) < 1e-9);
        let two = f.after(&f);
        assert!(far(two.out([1., 2.]), f.out(f.out([1., 2.]))) < 1e-9);
        assert!(Flat { m: [0.; 4], by: [0.; 2] }.way_back([1., 1.]).is_none());
    }

    #[test]
    fn bending_adds_a_point_and_keeps_the_timing() {
        let k = [key(0, 0., 0., Ease::EaseIn), key(40, 100., 0., Ease::Linear)];
        let list = bend(7, &k, 0, [50., 60.]);
        let (Command::SetEase { ease: first, .. }, Command::SetKey { frame, ease: Some(second), .. }) = (&list[0], &list[1]) else { panic!() };
        let half = Ease::EaseIn.at(*frame as f64 / 40.);
        assert!((half - 0.5).abs() < 0.05);
        for f in [5., 12., 20.] {
            assert!((first.at(f / *frame as f64) * half - Ease::EaseIn.at(f / 40.)).abs() < 1e-3);
        }
        let rest = (40 - frame) as f64;
        assert!((half + second.at(6. / rest) * (1. - half) - Ease::EaseIn.at((*frame as f64 + 6.) / 40.)).abs() < 1e-3);
        assert!(bend(7, &[key(0, 0., 0., Ease::Linear), key(1, 5., 5., Ease::Linear)], 0, [1., 1.]).is_empty());
    }

    /// Checks the path against the renderer itself, through a parent that turns and scales.
    #[test]
    fn the_path_is_where_the_renderer_puts_the_clip() {
        use vv_core::edit::ClipPatch;
        let (mut e, a, b) = crate::keyframes::keys::tests::sample();
        let set = |clip, key: &str, value: Value| Command::SetParam { clip, path: format!("transform.{key}"), value };
        e.apply(set(b, "rotation", 30.0.into())).unwrap();
        e.apply(set(b, "scale", [50., 80.].into())).unwrap();
        e.apply(set(b, "position", [120., -40.].into())).unwrap();
        e.apply(set(b, "anchor", [10., 20.].into())).unwrap();
        e.apply(Command::UpdateClips { ids: vec![a], patch: Box::new(ClipPatch { parent: Some(b), ..Default::default() }) }).unwrap();
        let renderer = vv_engine::render::Renderer::new(std::sync::Arc::new(NoMedia));
        let s = e.project().active();
        let (_, c) = s.find_clip(a).unwrap();
        for f in [0, 10, 14, 20, 23, 29, 40] {
            let at = c.start + f;
            let want = renderer.clip_box(e.project(), a, at).unwrap().anchor;
            let have = ground(s, c, at).unwrap().out(point_at(keys_of(c, PATH), is_curved(c), f as f64));
            assert!(near(want, have), "frame {f}: {want:?} {have:?}");
        }
    }
}
