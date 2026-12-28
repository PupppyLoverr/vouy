//! The masks over the picture: their outlines, the grips of the chosen one, its soft edge, and the pen that draws one.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, App, Bounds, CursorStyle, Hsla, IntoElement, PathBuilder, Pixels, Point, SharedString, Window, canvas, div, fill, point, prelude::*, px, size};
use vv_core::edit::MaskPatch;
use vv_core::model::{Clip, Mask, MaskShape};
use vv_core::registry::MASK;
use vv_core::{Command, Id, Value};
use vv_engine::render::ClipBox;

use crate::draw::{area, text, wide};
use crate::hand::{self, Hand};
use crate::masks::{self, State};
use crate::shape::{Lie, around, has_place, inside, outline, path, with_point};
use crate::stage::{self, Layer, Stage};
use crate::state::app;
use crate::theme::{R_BTN, Theme, Type};
use crate::ui::{Phase, PointerAt, Track, nth, pointer_area};

/// How far the round handle that turns a mask stands out, and the least distance of the one for its soft edge.
const TURN: f32 = 26.;
const SOFT: f32 = 18.;

#[derive(Clone, Debug, PartialEq)]
enum Grab {
    /// The whole mask, by its centre when the drag began.
    Whole([f64; 2]),
    /// A side or a corner: which ways it sizes.
    Size([bool; 2]),
    Turn,
    /// The soft edge, as it was.
    Soft(f64),
    /// A point of a path, or one of its two handles.
    Point(usize, usize),
    /// The handle of the point that the pen just placed.
    Pen,
}

/// One mask with its place at the playhead.
#[derive(Clone)]
struct Shown {
    id: Id,
    shape: MaskShape,
    lie: Lie,
    soft: f64,
    /// How far the edge is grown.
    grow: f64,
    enabled: bool,
}

thread_local! {
    /// What is in the hand. There is one pointer.
    static GRAB: RefCell<Option<Grab>> = const { RefCell::new(None) };
}

fn grabbed() -> Option<Grab> {
    GRAB.with(|g| g.borrow().clone())
}

/// The picture of a clip as a layer on the stage.
fn layer_of(c: &Clip, stage: &Stage, cx: &App) -> Option<Layer> {
    let s = app(cx).read(cx);
    let at = s.playhead();
    if !stage::is_layer(c) {
        // What is drawn fills the frame.
        let (w, h) = (f64::from(stage.width) / 2., f64::from(stage.height) / 2.);
        return Layer::new(&ClipBox { corners: [[-w, -h], [w, -h], [w, h], [-w, h]], anchor: [0., 0.], size: [w * 2., h * 2.] }, [0.; 4]);
    }
    let fps = s.sequence().settings.rate.fps();
    Layer::new(&s.session.clip_box(c.id, at)?, stage::cut_of(c, (at - c.start) as f64, fps))
}

/// Turns places of a mask into places in the room of the picture and back.
#[derive(Clone, Copy)]
struct Way {
    stage: Stage,
    layer: Layer,
}

impl Shown {
    /// How far out the soft edge ends, in pixels of the layer: it is as wide as its value, half of it on each side.
    fn end(&self) -> f64 {
        self.grow + self.soft / 2.
    }
}

impl Way {
    fn out(&self, p: [f64; 2]) -> (f32, f32) {
        self.stage.out(self.layer.out(p))
    }

    fn back(&self, p: (f32, f32)) -> [f64; 2] {
        self.layer.back(self.stage.back(p.0, p.1))
    }

    /// How large a pixel of the layer is on the screen.
    fn scale(&self) -> f32 {
        let (a, b) = (self.out([0., 0.]), self.out([1., 0.]));
        (a.0 - b.0).hypot(a.1 - b.1) / (self.layer.size[0].max(1.)) as f32
    }
}

/// The places that can be grabbed, with what they do.
fn grips(m: &Shown, way: &Way) -> Vec<(Grab, (f32, f32))> {
    let l = &m.lie;
    let mut all = vec![];
    match &m.shape {
        MaskShape::Path { points, .. } => {
            for (i, q) in points.iter().enumerate() {
                let c = [q[0], q[1]];
                all.push((Grab::Point(i, 0), way.out(l.path_out(c))));
                for (k, h) in [[q[2], q[3]], [q[4], q[5]]].into_iter().enumerate() {
                    if h != [0., 0.] {
                        all.push((Grab::Point(i, k + 1), way.out(l.path_out([c[0] + h[0], c[1] + h[1]]))));
                    }
                }
            }
        }
        MaskShape::Rectangle | MaskShape::Ellipse => {
            let (w, h) = (l.size[0] / 2., l.size[1] / 2.);
            for p in [[0., -h], [w, 0.], [0., h], [-w, 0.]] {
                all.push((Grab::Size([p[0] != 0., p[1] != 0.]), way.out(l.out(p))));
            }
            if m.shape == MaskShape::Rectangle {
                all.extend([[-w, -h], [w, -h], [w, h], [-w, h]].map(|p| (Grab::Size([true; 2]), way.out(l.out(p)))));
            }
        }
        _ => return all,
    }
    if let Some((side, off)) = side_of(m, way) {
        let far = (m.end() as f32 * way.scale()).max(SOFT);
        all.push((Grab::Soft(m.soft), (side.0 + off.0 * far, side.1 + off.1 * far)));
    }
    if !matches!(m.shape, MaskShape::Path { .. }) {
        let (top, middle) = (way.out(l.out([0., -l.size[1] / 2.])), way.out(l.center));
        let long = (top.0 - middle.0).hypot(top.1 - middle.1).max(1.);
        // Past the soft edge, so that the two never lie on each other.
        let far = TURN + (m.end() as f32 * way.scale()).clamp(0., 60.);
        all.push((Grab::Turn, (top.0 + (top.0 - middle.0) / long * far, top.1 + (top.1 - middle.1) / long * far)));
    }
    all
}

/// The middle of the right side, and the way out from there.
fn side_of(m: &Shown, way: &Way) -> Option<((f32, f32), (f32, f32))> {
    let (side, middle) = if let MaskShape::Path { .. } = m.shape {
        let (c, s) = around(&outline(&m.shape, &m.lie))?;
        (way.out([c[0] + s[0] / 2., c[1]]), way.out(c))
    } else {
        (way.out(m.lie.out([m.lie.size[0] / 2., 0.])), way.out(m.lie.center))
    };
    let long = (side.0 - middle.0).hypot(side.1 - middle.1).max(1.);
    Some((side, ((side.0 - middle.0) / long, (side.1 - middle.1) / long)))
}

pub fn handles(stage: Stage, _: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if masks::only(cx) && State::get(cx).pen.is_none() {
        return None;
    }
    let c = masks::owner(cx)?;
    let s = app(cx).read(cx);
    if !c.contains(s.playhead()) {
        return None;
    }
    let way = Way { stage, layer: layer_of(&c, &stage, cx)? };
    let (at, fps) = ((s.playhead() - c.start) as f64, s.sequence().settings.rate.fps());
    let aspect = way.layer.size[0] / way.layer.size[1].max(1.);
    let show = |m: &Mask| Shown {
        id: m.id,
        shape: m.shape.clone(),
        lie: Lie::of(m, at, fps, aspect),
        soft: MASK.value(&m.params, "feather", at, fps).num(),
        grow: MASK.value(&m.params, "expand", at, fps).num(),
        enabled: m.enabled,
    };
    let all: Rc<Vec<Shown>> = Rc::new(c.masks.iter().filter(|m| has_place(&m.shape)).map(show).collect());
    let picked = masks::chosen(&c, cx).map(|m| m.id);
    // The way that the chosen mask goes, a point for each few frames.
    let trail: Vec<[f64; 2]> = masks::chosen(&c, cx)
        .and_then(|m| crate::shape::tracked(m, &c).map(|t| (m, t)))
        .map(|(m, (a, b))| {
            let count = (b - a).clamp(1, 48);
            let middle = match &m.shape {
                MaskShape::Path { points, closed } => around(&path(points, *closed)).map_or([0.5; 2], |a| a.0),
                _ => [0.5; 2],
            };
            (0..=count).map(|i| Lie::of(m, a as f64 + (b - a) as f64 * i as f64 / count as f64, fps, aspect).path_out(middle)).collect()
        })
        .unwrap_or_default();
    let pen = State::get(cx).pen.clone().filter(|p| p.0 == c.id).map(|p| p.1);
    let t = *Theme::get(cx);
    let one = all.iter().find(|m| Some(m.id) == picked && pen.is_none()).cloned();
    let places = one.as_ref().map(|m| grips(m, &way)).unwrap_or_default();
    let cursors: Vec<_> = places
        .iter()
        .enumerate()
        .map(|(i, (g, p))| {
            let cursor = match g {
                Grab::Size([true, false]) | Grab::Soft(_) => CursorStyle::ResizeLeftRight,
                Grab::Size([false, true]) => CursorStyle::ResizeUpDown,
                _ => CursorStyle::PointingHand,
            };
            div().id(nth("mask-grip", i as u64)).absolute().left(px(p.0 - 10.)).top(px(p.1 - 10.)).size(px(20.)).cursor(cursor)
        })
        .collect();
    let drawn = all.clone();
    let paint = canvas(
        |_, _, _| {},
        move |b, _, window, cx| {
            window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                paint_all(b, &drawn, picked, pen.as_deref(), one.as_ref(), &places, &trail, &way, &t, window, cx);
            })
        },
    );
    let drawing = State::get(cx).pen.is_some();
    let cursor = if drawing { CursorStyle::Crosshair } else { CursorStyle::Arrow };
    Some(
        div()
            .absolute()
            .inset_0()
            .child(paint.absolute().size_full())
            .child(pointer_area("mask-handles", cursor, move |track, window, cx| on_picture(&c, &all, &way, track, window, cx)))
            .children(cursors)
            .into_any_element(),
    )
}

#[allow(clippy::too_many_arguments)]
fn paint_all(
    b: Bounds<Pixels>,
    all: &[Shown],
    picked: Option<Id>,
    pen: Option<&[[f64; 6]]>,
    one: Option<&Shown>,
    places: &[(Grab, (f32, f32))],
    trail: &[[f64; 2]],
    way: &Way,
    t: &Theme,
    window: &mut Window,
    cx: &mut App,
) {
    let at = |p: (f32, f32)| b.origin + point(px(p.0), px(p.1));
    let on = |p: [f64; 2]| at(way.out(p));
    for m in all.iter().filter(|m| Some(m.id) != picked || pen.is_some()) {
        let o: Vec<_> = outline(&m.shape, &m.lie).into_iter().map(on).collect();
        stroke(&o, true, 1., t.hand.opacity(if m.enabled { 0.6 } else { 0.35 }), t, window);
    }
    if let Some(m) = one {
        let o: Vec<_> = outline(&m.shape, &m.lie).into_iter().map(on).collect();
        stroke(&o, true, 2., if m.enabled { t.hand } else { t.hand.opacity(0.5) }, t, window);
        // Where the soft edge ends.
        if m.soft > 0. && !matches!(m.shape, MaskShape::Path { .. }) {
            let grow = [0, 1].map(|k| (m.lie.size[k] + 2. * m.end() / way.layer.size[k].max(1.)).max(0.));
            let ring: Vec<_> = outline(&m.shape, &Lie { size: grow, ..m.lie }).into_iter().map(on).collect();
            dashed(&ring, 3., t.edge, window);
            dashed(&ring, 1.5, t.hand, window);
        }
        for w in trail.windows(2) {
            stroke(&[on(w[0]), on(w[1])], false, 1.5, t.hand.opacity(0.7), t, window);
        }
        if let MaskShape::Path { points, .. } = &m.shape {
            for q in points {
                for h in [[q[2], q[3]], [q[4], q[5]]].into_iter().filter(|h| *h != [0., 0.]) {
                    stroke(&[on(m.lie.path_out([q[0], q[1]])), on(m.lie.path_out([q[0] + h[0], q[1] + h[1]]))], false, 1., t.hand.opacity(0.7), t, window);
                }
            }
        }
        for (g, p) in places {
            match g {
                Grab::Soft(_) | Grab::Turn => ring(at(*p), t, window),
                Grab::Point(_, 1 | 2) => square(at(*p), 6., t, window),
                _ => square(at(*p), 9., t, window),
            }
        }
        if let (Some(Grab::Soft(_)), Some((_, p))) = (grabbed(), places.iter().find(|p| matches!(p.0, Grab::Soft(_)))) {
            let value: SharedString = format!("{:.0} px", m.soft).into();
            let (name, number) = (wide("Soft edge", &Type::BODY, window), wide(value.clone(), &Type::BODY.number(), window));
            let r = area(p.0 + 14., p.1 - 14., name + number + 24., 28.) + b.origin;
            window.paint_quad(fill(r, t.solid).corner_radii(R_BTN));
            text("Soft edge", r.origin + point(px(8.), px(0.)), 28., 13., false, t.on_solid, window, cx);
            text(value, r.origin + point(px(16. + name), px(0.)), 28., 13., true, t.on_solid, window, cx);
        }
    }
    if let Some(points) = pen {
        let line: Vec<_> = path(points, false).into_iter().map(on).collect();
        stroke(&line, false, 2., t.hand, t, window);
        for (i, q) in points.iter().enumerate() {
            if q[4] != 0. || q[5] != 0. {
                stroke(&[on([q[0] + q[2], q[1] + q[3]]), on([q[0] + q[4], q[1] + q[5]])], false, 1., t.hand.opacity(0.7), t, window);
            }
            square(on([q[0], q[1]]), if i == 0 { 11. } else { 9. }, t, window);
        }
    }
}

/// A line in the colour of the hand, on a dark edge that keeps it clear of every picture.
fn stroke(points: &[Point<Pixels>], closed: bool, width: f32, color: Hsla, t: &Theme, window: &mut Window) {
    if points.len() < 2 {
        return;
    }
    for (width, color) in [(width + 1.5, t.edge), (width, color)] {
        let mut p = PathBuilder::stroke(px(width));
        p.move_to(points[0]);
        points[1..].iter().for_each(|q| p.line_to(*q));
        if closed {
            p.close();
        }
        if let Ok(p) = p.build() {
            window.paint_path(p, color);
        }
    }
}

fn dashed(points: &[Point<Pixels>], width: f32, color: Hsla, window: &mut Window) {
    // Dashes of 12 with room of 12, all the way round.
    let mut gone = 0f32;
    let count = points.len();
    let mut p = PathBuilder::stroke(px(width));
    let mut any = false;
    for i in 0..count {
        let (a, b) = (points[i], points[(i + 1) % count]);
        let long = (b - a).magnitude() as f32;
        let mut at = 0f32;
        while at < long {
            let phase = (gone + at) % 24.;
            let step = (if phase < 12. { 12. - phase } else { 24. - phase }).max(0.01).min(long - at);
            if phase < 12. {
                let on = |k: f32| point(a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k);
                p.move_to(on(at / long));
                p.line_to(on((at + step) / long));
                any = true;
            }
            at += step;
        }
        gone += long;
    }
    if any && let Ok(p) = p.build() {
        window.paint_path(p, color);
    }
}

fn square(c: Point<Pixels>, wide: f32, t: &Theme, window: &mut Window) {
    window.paint_quad(fill(Bounds::centered_at(c, size(px(wide), px(wide))), t.hand).border_widths(px(1.)).border_color(t.edge));
}

fn ring(c: Point<Pixels>, t: &Theme, window: &mut Window) {
    window.paint_quad(fill(Bounds::centered_at(c, size(px(13.), px(13.))), t.edge).corner_radii(px(6.5)));
    window.paint_quad(fill(Bounds::centered_at(c, size(px(11.), px(11.))), t.on_solid).corner_radii(px(5.5)).border_widths(px(2.)).border_color(t.hand));
}

fn on_picture(c: &Arc<Clip>, all: &Rc<Vec<Shown>>, way: &Way, track: Track, window: &mut Window, cx: &mut App) {
    let local = |p: &PointerAt| (f32::from(p.pos.x - p.bounds.left()), f32::from(p.pos.y - p.bounds.top()));
    let clip = c.id;
    let picked = masks::chosen(c, cx).map(|m| m.id);
    let one = all.iter().find(|m| Some(m.id) == picked);
    match track {
        Track::Down(p) => {
            window.prevent_default();
            let (at, unit) = (local(&p), way.back(local(&p)));
            let near = |q: (f32, f32), reach: f32| (q.0 - at.0).hypot(q.1 - at.1) < reach;
            if let Some((_, points)) = State::get(cx).pen.clone() {
                if points.len() > 2 && near(way.out([points[0][0], points[0][1]]), 10.) {
                    return masks::close_pen(cx);
                }
                GRAB.with(|g| *g.borrow_mut() = Some(Grab::Pen));
                return State::change(cx, |s| {
                    if let Some((_, l)) = &mut s.pen {
                        l.push([unit[0], unit[1], 0., 0., 0., 0.]);
                    }
                });
            }
            let mut grab = None;
            if let Some(m) = one {
                grab = grips(m, way).into_iter().filter(|(_, q)| near(*q, 10.)).min_by(|a, b| dist(a.1, at).total_cmp(&dist(b.1, at))).map(|g| g.0);
                if let MaskShape::Path { points, closed } = &m.shape {
                    if let Some(Grab::Point(i, 0)) = grab
                        // Many desktops keep Alt and a click for themselves.
                        && (p.modifiers.alt || p.modifiers.secondary(cx))
                        && points.len() > 3
                    {
                        let mut points = points.clone();
                        points.remove(i);
                        let shape = MaskShape::Path { points, closed: *closed };
                        return masks::update("Take a point away", m.id, MaskPatch { shape: Some(shape), ..Default::default() }, cx);
                    }
                    if grab.is_none() && p.modifiers.secondary(cx) {
                        let q = m.lie.path_back(unit);
                        let reach = 10. / f64::from(way.scale()) / way.layer.size[0].max(1.) / (m.lie.size[0] * 2.).max(1e-6);
                        if let Some(points) = with_point(points, q, reach) {
                            let shape = MaskShape::Path { points, closed: *closed };
                            return masks::update("Add a point", m.id, MaskPatch { shape: Some(shape), ..Default::default() }, cx);
                        }
                    }
                }
                if grab.is_none() && inside(&outline(&m.shape, &m.lie), unit) {
                    grab = Some(Grab::Whole(m.lie.center));
                }
            }
            let other = grab.is_none().then(|| all.iter().rev().find(|m| inside(&outline(&m.shape, &m.lie), unit))).flatten();
            if let Some(o) = other {
                masks::choose(clip, o.id, cx);
                grab = Some(Grab::Whole(o.lie.center));
            }
            GRAB.with(|g| *g.borrow_mut() = grab);
        }
        Track::Move(p) | Track::Up(p) => {
            let up = matches!(track, Track::Up(_));
            let Some(grab) = grabbed() else { return };
            if up {
                GRAB.with(|g| *g.borrow_mut() = None);
            }
            let unit = way.back(local(&p));
            if grab == Grab::Pen {
                if p.moved() {
                    State::change(cx, |s| {
                        if let Some(q) = s.pen.as_mut().and_then(|l| l.1.last_mut()) {
                            let h = [unit[0] - q[0], unit[1] - q[1]];
                            [q[2], q[3], q[4], q[5]] = [-h[0], -h[1], h[0], h[1]];
                        }
                    });
                }
                return masks::say_pen(cx);
            }
            if !p.moved() {
                return;
            }
            let phase = if up { Phase::Done } else { Phase::Live };
            let Some(m) = one else { return };
            let from = way.back((f32::from(p.start.x - p.bounds.left()), f32::from(p.start.y - p.bounds.top())));
            drag(clip, m, way, &grab, from, unit, &p, phase, cx);
            if up {
                hand::set(None, &[], cx);
                State::change(cx, |_| {});
            }
        }
        Track::Cancel => {
            GRAB.with(|g| *g.borrow_mut() = None);
            app(cx).update(cx, |s, cx| _ = s.slide("", vec![], Phase::Cancel, cx));
            hand::set(None, &[], cx);
        }
    }
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

#[allow(clippy::too_many_arguments)]
fn drag(clip: Id, m: &Shown, way: &Way, grab: &Grab, from: [f64; 2], unit: [f64; 2], p: &PointerAt, phase: Phase, cx: &mut App) {
    let l = &m.lie;
    let round = |v: [f64; 2]| Value::from(v.map(|x| (x * 1e4).round() / 1e4));
    let (shift, alt) = (p.modifiers.shift, p.modifiers.alt);
    const FREE: &[hand::Take] = &[hand::key("Alt", "without snapping")];
    const EVEN: &[hand::Take] = &[hand::key("Shift", "keep its shape")];
    const STEPS: &[hand::Take] = &[hand::key("Shift", "steps of 15 degrees")];
    const APART: &[hand::Take] = &[hand::key("Alt", "bend one side")];
    let (words, takes, label, key, value) = match grab {
        Grab::Whole(center) => {
            let mut to = [center[0] + unit[0] - from[0], center[1] + unit[1] - from[1]];
            if !alt {
                // The middle of the picture catches.
                to.iter_mut().filter(|v| (**v - 0.5).abs() < 0.012).for_each(|v| *v = 0.5);
            }
            ("Moving the mask.", FREE, "Move the mask", "center", round(to))
        }
        Grab::Size(ways) => {
            let q = l.back(unit);
            let mut to = [0, 1].map(|k| if ways[k] { (q[k].abs() * 2.).max(0.01) } else { l.size[k] });
            if shift {
                let k = [0, 1].into_iter().filter(|k| ways[*k]).map(|k| to[k] / l.size[k].max(1e-6)).fold(0., f64::max);
                to = l.size.map(|v| v * k);
            }
            ("Sizing the mask.", EVEN, "Change the size of the mask", "size", round(to))
        }
        Grab::Turn => {
            let (x, y) = ((unit[0] - l.center[0]) * l.aspect, unit[1] - l.center[1]);
            let mut a = x.atan2(-y).to_degrees();
            if shift {
                a = (a / 15.).round() * 15.;
            }
            ("Turning the mask.", STEPS, "Turn the mask", "rotation", Value::Num((a * 10.).round() / 10.))
        }
        Grab::Soft(was) => {
            let Some((_, off)) = side_of(m, way) else { return };
            let by = f32::from(p.pos.x - p.start.x) * off.0 + f32::from(p.pos.y - p.start.y) * off.1;
            let to = (was + 2. * f64::from(by / way.scale().max(1e-3))).clamp(0., 2000.).round();
            ("Changing the soft edge.", &[] as &[hand::Take], "Change the soft edge", "feather", Value::Num(to))
        }
        Grab::Point(i, part) => {
            let MaskShape::Path { points, closed } = &m.shape else { return };
            let mut points = points.clone();
            let q = l.path_back(unit);
            let Some(k) = points.get_mut(*i) else { return };
            if *part == 0 {
                (k[0], k[1]) = (q[0], q[1]);
            } else {
                let h = [q[0] - k[0], q[1] - k[1]];
                let (own, far) = if *part == 1 { (2, 4) } else { (4, 2) };
                (k[own], k[own + 1]) = (h[0], h[1]);
                // Both sides of a point stay in line, unless Alt is held.
                if !alt {
                    (k[far], k[far + 1]) = (-h[0], -h[1]);
                }
            }
            hand::set(Some(Hand::Other("Shaping the mask.".into())), if *part == 0 { &[] } else { APART }, cx);
            let list = vec![Command::UpdateMask { id: m.id, patch: MaskPatch { shape: Some(MaskShape::Path { points, closed: *closed }), ..Default::default() } }];
            return app(cx).update(cx, |s, cx| _ = s.slide("Shape the mask", list, phase, cx));
        }
        Grab::Pen => return,
    };
    hand::set(Some(Hand::Other(words.into())), takes, cx);
    app(cx).update(cx, |s, cx| {
        let c = s.param_command(clip, &format!("mask.{}.{key}", m.id), value);
        s.slide(label, vec![c], phase, cx).ok();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of 400 by 200 in the middle of a stage of the same size, one to one.
    fn way() -> Way {
        let b = ClipBox { corners: [[-200., -100.], [200., -100.], [200., 100.], [-200., 100.]], anchor: [0., 0.], size: [400., 200.] };
        Way { stage: Stage { center: (200., 100.), scale: 1., width: 400., height: 200. }, layer: Layer::new(&b, [0.; 4]).unwrap() }
    }

    fn shown(shape: MaskShape) -> Shown {
        Shown { id: 7, shape, lie: Lie { center: [0.5, 0.5], size: [0.5, 0.5], turn: 0., round: 0., aspect: 2. }, soft: 80., grow: 0., enabled: true }
    }

    #[test]
    fn the_grips_lie_on_the_mask_and_the_soft_edge_outside_it() {
        let all = grips(&shown(MaskShape::Ellipse), &way());
        let at = |g: Grab| all.iter().find(|a| a.0 == g).unwrap().1;
        assert_eq!(all.iter().filter(|a| matches!(a.0, Grab::Size(_))).count(), 4);
        assert_eq!(at(Grab::Size([false, true])), (200., 50.));
        assert_eq!(at(Grab::Soft(80.)), (340., 100.), "half of the soft edge lies outside");
        assert!(at(Grab::Turn).1 < 50. - 40., "the handle that turns it stands past the soft edge");
        let corners = grips(&shown(MaskShape::Rectangle), &way()).iter().filter(|a| a.0 == Grab::Size([true; 2])).count();
        assert_eq!(corners, 4);
        assert!(grips(&shown(MaskShape::Subject), &way()).is_empty());
    }

    #[test]
    fn a_place_on_the_stage_goes_to_the_mask_and_back() {
        let w = way();
        let p = w.out([0.3, 0.8]);
        let q = w.back(p);
        assert!((q[0] - 0.3).abs() < 1e-6 && (q[1] - 0.8).abs() < 1e-6);
    }
}
