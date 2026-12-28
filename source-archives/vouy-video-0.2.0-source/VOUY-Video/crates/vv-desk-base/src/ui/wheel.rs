//! The colour wheel of a grade: drag the dot toward a colour to push the picture that way.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Bounds, CursorStyle, ElementId, Global, IntoElement, RenderImage, RenderOnce, Window, canvas, div, fill, point, prelude::*, px, size};
use smallvec::smallvec;

use super::{ARROWS, Arrow, ArrowBack, Phase, Track, control_context, drop_picture, key_focus, outline, pointer_area};
use crate::theme::Theme;

/// Red, green and blue sit where a vectorscope shows them, a third of a turn apart.
const ANGLES: [f64; 3] = [100., 220., 340.];

/// The push on red, green and blue for a dot at `x`, `y` (right and up), at most 1 from the middle.
pub fn push(x: f64, y: f64) -> [f64; 3] {
    ANGLES.map(|a| {
        let a = a.to_radians();
        x * a.cos() + y * a.sin()
    })
}

/// Where the dot stands for a push. The part that all three share is brightness, which the wheel does not show.
pub fn unpush(c: [f64; 3]) -> (f64, f64) {
    let sum = |f: fn(f64) -> f64| 2. / 3. * (0..3).map(|i| c[i] * f(ANGLES[i].to_radians())).sum::<f64>();
    (sum(f64::cos), sum(f64::sin))
}

/// The rings of colours by their width in pixels of the screen, shared by all wheels of a size.
#[derive(Default)]
struct Rings(HashMap<u32, Arc<RenderImage>>);

impl Global for Rings {}

/// A ring drawn for exactly this many pixels, so that its thin line stays even. `line` is how thick it is with its soft edges.
fn ring_image(across: u32, line: f32) -> Arc<RenderImage> {
    let half = across as f32 / 2.;
    let mut data = image::RgbaImage::new(across, across);
    for (px, py, out) in data.enumerate_pixels_mut() {
        let (x, y) = (px as f32 + 0.5 - half, half - py as f32 - 0.5);
        let r = x.hypot(y);
        let a = (half - r).clamp(0., 1.) * (r - (half - line)).clamp(0., 1.);
        if a <= 0. {
            continue;
        }
        let c = push(f64::from(x / r), f64::from(y / r));
        let low = c.iter().copied().fold(f64::MAX, f64::min);
        let high = c.iter().copied().fold(f64::MIN, f64::max);
        let f = |v: f64| ((0.25 + 0.65 * ((v - low) / (high - low))) as f32 * a * 255.) as u8;
        *out = image::Rgba([f(c[2]), f(c[1]), f(c[0]), (a * 255.) as u8]);
    }
    Arc::new(RenderImage::new(smallvec![image::Frame::new(data)]))
}

fn ring(size: f32, scale: f32, cx: &mut App) -> Arc<RenderImage> {
    let across = ((size * scale).round() as u32).clamp(8, 1024);
    let rings = &mut cx.default_global::<Rings>().0;
    // A window that is being resized asks for many sizes.
    if rings.len() > 8 && !rings.contains_key(&across) {
        for old in std::mem::take(rings).into_values() {
            drop_picture(old, cx);
        }
    }
    cx.default_global::<Rings>().0.entry(across).or_insert_with(|| ring_image(across, 3. * scale)).clone()
}

/// The dot goes this far toward the ring.
const ROOM: f32 = 0.9;

/// How far one press of an arrow moves the dot, as a part of the way to the rim.
const STEP: f64 = 0.02;

type OnWheel = Rc<dyn Fn([f64; 3], Phase, &mut Window, &mut App)>;

/// A wheel for a push on red, green and blue, each about -1 to 1. It fills a square of the size it is given.
#[derive(IntoElement)]
pub struct Wheel {
    id: ElementId,
    value: [f64; 3],
    reach: f64,
    size: f32,
    on_change: OnWheel,
}

pub fn wheel(id: impl Into<ElementId>, value: [f64; 3], on_change: impl Fn([f64; 3], Phase, &mut Window, &mut App) + 'static) -> Wheel {
    Wheel { id: id.into(), value, reach: 1., size: 120., on_change: Rc::new(on_change) }
}

impl Wheel {
    /// The push at the rim.
    pub fn reach(mut self, reach: f64) -> Self {
        self.reach = reach.max(1e-6);
        self
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Wheel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let Wheel { id, value, reach, size: d, on_change } = self;
        let ring = ring(d, window.scale_factor(), cx);
        let (focus, by_key) = key_focus(&id, window, cx);
        let hold = focus.clone();
        let state = window.use_keyed_state(id.clone(), cx, |_, _| None::<([f64; 3], (f64, f64))>);
        let live = state.read(cx).is_some();
        let bright = value.iter().sum::<f64>() / 3.;
        let (x, y) = unpush(value);
        let (x, y) = (x / reach, y / reach);
        let color_at = move |x: f64, y: f64| {
            let r = x.hypot(y).max(1.);
            push(x / r * reach, y / r * reach).map(|c| c + bright)
        };
        let (step, back) = (on_change.clone(), on_change.clone());
        div()
            .id(id)
            .relative()
            .flex_none()
            .size(px(d))
            .role(gpui::Role::ColorWell)
            .key_context(format!("{} {ARROWS}", control_context()).as_str())
            .track_focus(&focus)
            .on_action(move |go: &Arrow, window, cx| {
                let next = (x + go.x * STEP, y + go.y * STEP);
                let long = next.0.hypot(next.1).max(1.);
                step(color_at(next.0 / long, next.1 / long), Phase::Done, window, cx)
            })
            .on_action(move |_: &ArrowBack, window, cx| back([bright; 3], Phase::Done, window, cx))
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let r = b.size.width / 2.;
                        window.paint_image(b, b, gpui::Corners::all(px(0.)), ring.clone(), 0, false).ok();
                        let c = b.center();
                        for (w, h) in [(px(9.), px(1.)), (px(1.), px(9.))] {
                            window.paint_quad(fill(Bounds::centered_at(c, size(w, h)), t.faint));
                        }
                        let room = f32::from(r) * ROOM;
                        let at = point(c.x + px(x as f32 * room), c.y - px(y as f32 * room));
                        let wide = if live { 12. } else { 10. };
                        window.paint_quad(fill(Bounds::centered_at(at, size(px(wide + 3.), px(wide + 3.))), t.bg).corner_radii(px((wide + 3.) / 2.)));
                        window.paint_quad(fill(Bounds::centered_at(at, size(px(wide), px(wide))), t.text).corner_radii(px(wide / 2.)));
                    },
                )
                .size_full(),
            )
            .child(pointer_area("dot", CursorStyle::Crosshair, move |track, window, cx| match track {
                Track::Down(p) if p.clicks == 2 => on_change([bright; 3], Phase::Done, window, cx),
                Track::Down(_) => {
                    window.focus(&hold, cx);
                    state.update(cx, |s, _| *s = Some((value, (x, y))))
                }
                Track::Move(p) => {
                    let Some((from, at)) = *state.read(cx) else { return };
                    // The dot moves at a quarter of the pointer's speed: colour is made of small steps. Shift goes faster and
                    // Ctrl ten times finer, as in a number.
                    let speed = if p.modifiers.shift {
                        1.
                    } else if p.modifiers.control || p.modifiers.alt {
                        0.028
                    } else {
                        0.28
                    };
                    let room = f64::from(f32::from(p.bounds.size.width)) / 2. * f64::from(ROOM);
                    let next = (at.0 + f64::from(f32::from(p.step.x)) / room * speed, at.1 - f64::from(f32::from(p.step.y)) / room * speed);
                    let long = next.0.hypot(next.1).max(1.);
                    let next = (next.0 / long, next.1 / long);
                    state.update(cx, |s, _| *s = Some((from, next)));
                    on_change(color_at(next.0, next.1), Phase::Live, window, cx);
                }
                Track::Up(p) => {
                    if let Some((_, at)) = state.update(cx, |s, _| s.take()).filter(|_| p.moved()) {
                        on_change(color_at(at.0, at.1), Phase::Done, window, cx);
                    }
                }
                Track::Cancel => {
                    if let Some((from, _)) = state.update(cx, |s, _| s.take()) {
                        on_change(from, Phase::Cancel, window, cx);
                    }
                }
            }))
            .when(by_key, |e| e.child(outline(px(d / 2.), window, cx)))
    }
}

/// The angle of a hue on the wheel, for other round displays such as a vectorscope graticule.
pub fn wheel_angle(rgb: [f64; 3]) -> f32 {
    let (x, y) = unpush(rgb);
    (y.atan2(x) as f32).rem_euclid(TAU)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_push_can_be_read_back() {
        for (x, y) in [(0., 0.), (0.5, 0.2), (-0.7, 0.7), (0.1, -1.)] {
            let c = push(x, y);
            assert!(c.iter().sum::<f64>().abs() < 1e-9, "a push never changes the brightness");
            let back = unpush(c);
            assert!((back.0 - x).abs() < 1e-9 && (back.1 - y).abs() < 1e-9);
        }
    }

    #[test]
    fn red_is_up_and_a_little_left() {
        let a = wheel_angle([1., 0., 0.]).to_degrees();
        assert!((a - 100.).abs() < 0.01, "{a}");
    }
}
