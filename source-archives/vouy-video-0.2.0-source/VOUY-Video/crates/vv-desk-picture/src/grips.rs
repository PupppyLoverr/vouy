//! The handles on the picture: what a drag of one of them does to the clip, and how they are drawn.

use gpui::{AnyElement, Bounds, CursorStyle, Entity, PathBuilder, Point, canvas, div, point, prelude::*, px};
use vv_core::{Command, Id, Value};
use vv_engine::render::ClipBox;

use crate::monitor::Monitor;
use crate::stage::{CUT, Layer, Stage};
use crate::state::AppState;
use crate::theme::Theme;
use crate::ui::{Track, pointer_area};

/// The part of the frame around a clip that was grabbed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Body,
    /// A corner, counted from the top left with the clock.
    Corner(usize),
    /// A side: top, right, bottom, left.
    Side(usize),
    Turn,
}

/// The transform a drag begins with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub position: [f64; 2],
    pub scale: [f64; 2],
    pub rotation: f64,
    pub anchor: [f64; 2],
}

/// The transform after a grip was dragged from one point to another, both in sequence pixels from the centre. `free`
/// scales width and height on their own, or turns without steps.
pub fn drag_shape(s: Shape, grip: Grip, from: [f64; 2], to: [f64; 2], free: bool) -> Shape {
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let (a, b) = (sub(from, s.anchor), sub(to, s.anchor));
    // Along the clip's own axes.
    let own = |v: [f64; 2]| {
        let (sin, cos) = s.rotation.to_radians().sin_cos();
        [v[0] * cos + v[1] * sin, -v[0] * sin + v[1] * cos]
    };
    let (oa, ob) = (own(a), own(b));
    let ratio = |k: usize| if oa[k].abs() < 1. { 1. } else { ob[k] / oa[k] };
    let limit = |v: f64| if v.abs() < 1. { 1_f64.copysign(v) } else { v.clamp(-10_000., 10_000.) };
    let mut out = s;
    match grip {
        Grip::Body => out.position = [s.position[0] + to[0] - from[0], s.position[1] + to[1] - from[1]],
        Grip::Corner(_) if free => out.scale = [limit(s.scale[0] * ratio(0)), limit(s.scale[1] * ratio(1))],
        Grip::Corner(_) => {
            // The way along the diagonal counts, so the picture follows the pointer without jumps.
            let long = oa[0] * oa[0] + oa[1] * oa[1];
            let r = if long < 1. { 1. } else { ((ob[0] * oa[0] + ob[1] * oa[1]) / long).max(0.01) };
            out.scale = [limit(s.scale[0] * r), limit(s.scale[1] * r)];
        }
        Grip::Side(i) => {
            let k = if i % 2 == 0 { 1 } else { 0 };
            out.scale[k] = limit(s.scale[k] * ratio(k));
        }
        Grip::Turn => {
            let by = (b[1].atan2(b[0]) - a[1].atan2(a[0])).to_degrees();
            let by = (by + 540.).rem_euclid(360.) - 180.;
            let to = s.rotation + by;
            // Near a right angle it holds on, which is what people nearly always want.
            let straight = (to / 45.).round() * 45.;
            out.rotation = if !free && (to - straight).abs() < 3. { straight } else { to };
        }
    }
    out
}

/// Moves a box so that its middle or its sides meet those of the picture when they are near. Returns the shift and the
/// guide lines: vertical ones and horizontal ones.
pub fn snap_box(corners: &[[f64; 2]; 4], half: [f64; 2], reach: f64) -> ([f64; 2], [Option<f64>; 2]) {
    let mut shift = [0.; 2];
    let mut lines = [None; 2];
    for k in 0..2 {
        let (lo, hi) = corners.iter().fold((f64::MAX, f64::MIN), |(l, h), c| (l.min(c[k]), h.max(c[k])));
        let tries = [((lo + hi) / 2., 0.), (lo, -half[k]), (hi, half[k]), (lo, 0.), (hi, 0.)];
        let best = tries.iter().map(|(at, to)| (to - at, *to)).filter(|(d, _)| d.abs() <= reach).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
        if let Some((d, to)) = best {
            (shift[k], lines[k]) = (d, Some(to));
        }
    }
    (shift, lines)
}

/// What is cut off at a side, in percent, after its grip was dragged by this much of the layer. One percent always stays.
pub fn cut_off(cut: [f64; 4], side: usize, by: [f64; 2]) -> f64 {
    let (own, other, by) = match side {
        0 => (cut[1], cut[3], by[1]),
        1 => (cut[2], cut[0], -by[0]),
        2 => (cut[3], cut[1], -by[1]),
        _ => (cut[0], cut[2], by[0]),
    };
    (own + by * 100.).clamp(0., (99. - other).max(0.))
}

/// What is in the hand, as it was when it was taken.
#[derive(Clone, Debug)]
pub enum Taken {
    Place { grip: Grip, start: Shape, corners: [[f64; 2]; 4] },
    Cut { side: usize, cut: [f64; 4], layer: Layer },
}

pub struct Pull {
    pub clip: Id,
    pub taken: Taken,
    pub from: [f64; 2],
    pub lines: [Option<f64>; 2],
}

impl Pull {
    /// The step's name and its edits while the pointer is at `to`.
    pub fn edits(&mut self, to: [f64; 2], free: bool, snap: bool, stage: &Stage, s: &AppState) -> (&'static str, Vec<Command>) {
        let round = |v: [f64; 2], n: f64| Value::Vec(v.iter().map(|x| (x * n).round() / n).collect());
        self.lines = [None; 2];
        let clip = self.clip;
        let set = |path: &str, value| vec![s.param_command(clip, path, value)];
        match &self.taken {
            Taken::Place { grip, start, corners } => {
                let mut next = drag_shape(*start, *grip, self.from, to, free);
                if *grip == Grip::Body && snap {
                    let by = [next.position[0] - start.position[0], next.position[1] - start.position[1]];
                    let moved = corners.map(|c| [c[0] + by[0], c[1] + by[1]]);
                    let (shift, lines) = snap_box(&moved, [stage.width as f64 / 2., stage.height as f64 / 2.], 7. / stage.scale as f64);
                    next.position = [next.position[0] + shift[0], next.position[1] + shift[1]];
                    self.lines = lines;
                }
                match grip {
                    Grip::Body => ("Move the picture", set("transform.position", round(next.position, 1.))),
                    Grip::Turn => ("Turn the picture", set("transform.rotation", Value::Num((next.rotation * 10.).round() / 10.))),
                    _ => ("Size the picture", set("transform.scale", round(next.scale, 10.))),
                }
            }
            Taken::Cut { side, cut, layer } => {
                let (a, b) = (layer.back(self.from), layer.back(to));
                let off = cut_off(*cut, *side, [b[0] - a[0], b[1] - a[1]]);
                ("Crop the picture", set(&format!("transform.{}", CUT[*side]), Value::Num((off * 10.).round() / 10.)))
            }
        }
    }
}

/// How the handles are drawn: in the colour of the hand, on a dark edge that keeps them clear of every picture.
fn line_through(points: Vec<(f32, f32)>, room: (f32, f32), t: Theme) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let o = area.origin;
            let mask = Bounds::new(o, gpui::size(px(room.0), px(room.1))).dilate(px(2.));
            window.with_content_mask(Some(gpui::ContentMask { bounds: mask }), |window| {
                for (width, color) in [(3.5, t.edge), (1.5, t.hand)] {
                    let mut path = PathBuilder::stroke(px(width));
                    for (i, p) in points.iter().enumerate() {
                        let p = o + point(px(p.0), px(p.1));
                        if i == 0 { path.move_to(p) } else { path.line_to(p) }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                }
            });
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}

type Take = std::rc::Rc<dyn Fn(&mut Monitor, Track, &mut gpui::Context<Monitor>)>;

/// One grip: a dot or a short bar with room around it to catch it by. None where the picture is not seen.
fn grip(n: u64, at: (f32, f32), (w, h): (f32, f32), room: (f32, f32), cursor: CursorStyle, t: &Theme, me: &Entity<Monitor>, take: Take) -> Option<AnyElement> {
    let near = |v: f32, end: f32| (-1.0..=end + 1.).contains(&v);
    if !near(at.0, room.0) || !near(at.1, room.1) {
        return None;
    }
    let me = me.clone();
    let edge = vec![gpui::BoxShadow { color: t.edge, offset: Point::default(), blur_radius: px(0.), spread_radius: crate::theme::BW, inset: false }];
    let dot = div().absolute().left(px(at.0 - w / 2.)).top(px(at.1 - h / 2.)).w(px(w)).h(px(h)).rounded(px(w.min(h) / 2.)).bg(t.hand).shadow(edge);
    Some(dot.child(pointer_area(crate::ui::nth("grip", n), cursor, move |tr, _, cx| me.update(cx, |m, cx| take(m, tr, cx))).grow(px(6.))).into_any_element())
}

/// The outline of the held clip with its grips. A press with Alt on the grip of a side cuts that side off.
pub fn around(clip: Id, b: ClipBox, stage: Stage, room: (f32, f32), t: &Theme, me: &Entity<Monitor>) -> Vec<AnyElement> {
    let p = b.corners.map(|c| stage.out(c));
    let mid = |a: usize, b: usize| ((p[a].0 + p[b].0) / 2., (p[a].1 + p[b].1) / 2.);
    let top = mid(0, 1);
    let middle = ((p[0].0 + p[2].0) / 2., (p[0].1 + p[2].1) / 2.);
    let long = (top.0 - middle.0).hypot(top.1 - middle.1).max(1.);
    // The turning grip sits a little outside, or inside when there is no room above.
    let off = |k: f32| (top.0 + (top.0 - middle.0) / long * k, top.1 + (top.1 - middle.1) / long * k);
    let turn = if off(24.).1 < 8. { off(-24.) } else { off(24.) };
    let wide = (p[0].0 - p[1].0).hypot(p[0].1 - p[1].1);
    let tall = (p[0].0 - p[3].0).hypot(p[0].1 - p[3].1);
    let mut grips = vec![(Grip::Turn, turn, (10., 10.))];
    if wide > 60. {
        grips.extend([(Grip::Side(0), top, (18., 5.)), (Grip::Side(2), mid(2, 3), (18., 5.))]);
    }
    if tall > 60. {
        grips.extend([(Grip::Side(1), mid(1, 2), (5., 18.)), (Grip::Side(3), mid(3, 0), (5., 18.))]);
    }
    grips.extend((0..4).map(|i| (Grip::Corner(i), p[i], (9., 9.))));
    let mut out = vec![line_through([p[0], p[1], p[2], p[3], p[0], p[1]].into(), room, *t)];
    out.extend(grips.into_iter().enumerate().filter_map(|(i, (g, at, size))| {
        let cursor = match g {
            Grip::Turn => CursorStyle::Crosshair,
            Grip::Corner(i) if i % 2 == 0 => CursorStyle::ResizeUpLeftDownRight,
            Grip::Corner(_) => CursorStyle::ResizeUpRightDownLeft,
            Grip::Side(i) if i % 2 == 0 => CursorStyle::ResizeUpDown,
            _ => CursorStyle::ResizeLeftRight,
        };
        let take: Take = std::rc::Rc::new(move |m, tr, cx| match tr {
            Track::Down(at) => m.grab(clip, &b, g, at.modifiers.alt, at.start, cx),
            other => m.drag(other, cx),
        });
        grip(i as u64, at, size, room, cursor, t, me, take)
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_box(size: [f64; 2]) -> ClipBox {
        let (w, h) = (size[0] / 2., size[1] / 2.);
        ClipBox { corners: [[-w, -h], [w, -h], [w, h], [-w, h]], anchor: [0., 0.], size }
    }

    #[test]
    fn a_grip_of_a_side_cuts_it_off_and_leaves_something() {
        let none = [0.; 4];
        assert_eq!(cut_off(none, 3, [0.25, 0.]), 25., "the left side, inwards");
        assert_eq!(cut_off(none, 1, [-0.25, 0.]), 25., "the right side, inwards");
        assert_eq!(cut_off(none, 0, [0., -0.2]), 0., "nothing outside the picture");
        assert_eq!(cut_off([10., 0., 60., 0.], 3, [0.5, 0.]), 39., "one percent stays");
        assert_eq!(cut_off([0., 0., 0., 30.], 2, [0., 0.1]), 20., "and it can be given back");
    }

    fn shape() -> Shape {
        Shape { position: [10., 20.], scale: [100., 100.], rotation: 0., anchor: [0., 0.] }
    }

    #[test]
    fn grips_change_one_thing() {
        let s = drag_shape(shape(), Grip::Body, [0., 0.], [30., -10.], false);
        assert_eq!(s.position, [40., 10.]);
        let s = drag_shape(shape(), Grip::Corner(2), [100., 100.], [200., 200.], false);
        assert_eq!(s.scale, [200., 200.]);
        let s = drag_shape(shape(), Grip::Corner(2), [100., 100.], [200., 100.], true);
        assert_eq!(s.scale, [200., 100.]);
        let s = drag_shape(shape(), Grip::Side(1), [100., 0.], [50., 80.], false);
        assert_eq!(s.scale, [50., 100.]);
    }

    #[test]
    fn a_turned_clip_scales_along_its_own_sides() {
        let turned = Shape { rotation: 90., ..shape() };
        // The right side of a clip turned by 90 degrees points down.
        let s = drag_shape(turned, Grip::Side(1), [0., 100.], [0., 150.], false);
        assert!((s.scale[0] - 150.).abs() < 1e-6 && s.scale[1] == 100.);
    }

    #[test]
    fn turning_holds_on_to_straight_angles() {
        let to = |a: f64| [a.to_radians().cos() * 100., a.to_radians().sin() * 100.];
        assert_eq!(drag_shape(shape(), Grip::Turn, to(0.), to(43.5), false).rotation, 45.);
        assert!((drag_shape(shape(), Grip::Turn, to(0.), to(43.5), true).rotation - 43.5).abs() < 1e-6);
        assert!((drag_shape(shape(), Grip::Turn, to(170.), to(-170.), true).rotation - 20.).abs() < 1e-6, "across the seam");
    }

    #[test]
    fn boxes_snap_to_the_middle_and_the_edges() {
        let b = |x: f64, y: f64| [[x - 50., y - 50.], [x + 50., y - 50.], [x + 50., y + 50.], [x - 50., y + 50.]];
        assert_eq!(snap_box(&b(4., 200.), [960., 540.], 8.), ([-4., 0.], [Some(0.), None]));
        assert_eq!(snap_box(&b(905., 486.), [960., 540.], 8.), ([5., 4.], [Some(960.), Some(540.)]));
    }
}
