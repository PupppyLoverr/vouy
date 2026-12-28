//! Level meters, a fader and a knob.

use std::f32::consts::PI;
use std::rc::Rc;

use gpui::{App, Bounds, CursorStyle, ElementId, IntoElement, PathBuilder, Pixels, Point, RenderOnce, Window, canvas, fill, point, prelude::*, px, size};

use super::{Phase, Track, h, pointer_area, stride};
use crate::theme::Theme;

/// The quietest level a meter shows.
pub const FLOOR_DB: f32 = -60.;

pub fn to_db(level: f32) -> f32 {
    if level <= 0.000_001 { -120. } else { 20. * level.log10() }
}

/// Where a level sits on a meter, from 0 to 1. The top 20 dB get half of the room.
pub fn meter_place(db: f32) -> f32 {
    if db >= -20. { 0.5 + (db.min(6.) + 20.) / 26. * 0.5 } else { ((db - FLOOR_DB) / 40.).clamp(0., 1.) * 0.5 }
}

/// Held peaks that sink slowly. Keep one per meter and feed it every frame.
#[derive(Clone, Copy, Debug)]
pub struct PeakHold {
    pub level: [f32; 2],
    pub peak: [f32; 2],
    held: [f32; 2],
    pub clipped: bool,
}

impl Default for PeakHold {
    fn default() -> Self {
        Self { level: [-120.; 2], peak: [-120.; 2], held: [0.; 2], clipped: false }
    }
}

impl PeakHold {
    /// Takes the linear levels after `dt` seconds. True while something still moves.
    pub fn feed(&mut self, now: [f32; 2], dt: f32) -> bool {
        for i in 0..2 {
            let db = to_db(now[i]);
            self.level[i] = db.max(self.level[i] - 24. * dt).max(-120.);
            if db >= self.peak[i] {
                (self.peak[i], self.held[i]) = (db, 1.2);
            } else if self.held[i] > 0. {
                self.held[i] -= dt;
            } else {
                self.peak[i] = (self.peak[i] - 18. * dt).max(-120.);
            }
            self.clipped |= db > 0.;
        }
        self.peak.iter().chain(&self.level).any(|v| *v > FLOOR_DB)
    }
}

/// Draws a stereo meter into `bounds`: green to -12 dB, yellow to -3 dB, red above.
pub fn paint_meter(bounds: Bounds<Pixels>, m: &PeakHold, t: &Theme, window: &mut Window) {
    let gap = px(2.);
    let across = bounds.size.width < bounds.size.height;
    let thick = (if across { bounds.size.width } else { bounds.size.height } - gap) / 2.;
    let long = f32::from(if across { bounds.size.height } else { bounds.size.width });
    let rect = |i: usize, from: f32, to: f32| {
        let side = (thick + gap) * i as f32;
        if across {
            Bounds::new(point(bounds.left() + side, bounds.bottom() - px(to * long)), size(thick, px((to - from) * long)))
        } else {
            Bounds::new(point(bounds.left() + px(from * long), bounds.top() + side), size(px((to - from) * long), thick))
        }
    };
    let marks = [(0., meter_place(-12.), t.dim), (meter_place(-12.), meter_place(-3.), t.text), (meter_place(-3.), 1., t.peak)];
    for i in 0..2 {
        window.paint_quad(fill(rect(i, 0., 1.), t.raise).corner_radii(px(1.5)));
        let at = meter_place(m.level[i]);
        for (from, to, color) in marks {
            if at > from {
                window.paint_quad(fill(rect(i, from, at.min(to)), color));
            }
        }
        if m.peak[i] > FLOOR_DB {
            let p = meter_place(m.peak[i]);
            let color = marks.iter().find(|(_, to, _)| p <= *to).map_or(t.peak, |m| m.2);
            window.paint_quad(fill(rect(i, (p - 1.5 / long).max(0.), p), color));
        }
    }
}

/// A meter as an element. Give it a size.
pub fn meter(m: PeakHold, cx: &App) -> gpui::Canvas<()> {
    let t = *Theme::get(cx);
    canvas(|_, _, _| {}, move |b, _, window, _| paint_meter(b, &m, &t, window))
}

type OnChange = Rc<dyn Fn(f64, Phase, &mut Window, &mut App)>;

/// A round control for pan, sends and effect amounts. Drag up and down, or sideways.
#[derive(IntoElement)]
pub struct Knob {
    id: ElementId,
    value: f64,
    min: f64,
    max: f64,
    origin: f64,
    size: f32,
    on_change: OnChange,
}

pub fn knob(id: impl Into<ElementId>, value: f64, min: f64, max: f64, on_change: impl Fn(f64, Phase, &mut Window, &mut App) + 'static) -> Knob {
    Knob { id: id.into(), value, min, max, origin: min, size: 30., on_change: Rc::new(on_change) }
}

impl Knob {
    /// The value the arc starts from, and the one a double click goes back to.
    pub fn origin(mut self, at: f64) -> Self {
        self.origin = at;
        self
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

fn arc(centre: Point<Pixels>, r: f32, from: f32, to: f32, width: f32) -> Option<gpui::Path> {
    let at = |a: f32| point(centre.x + px(r * a.sin()), centre.y - px(r * a.cos()));
    let mut b = PathBuilder::stroke(px(width));
    b.move_to(at(from));
    let steps = (((to - from).abs() / 0.12).ceil() as usize).max(1);
    for i in 1..=steps {
        b.line_to(at(from + (to - from) * i as f32 / steps as f32));
    }
    b.build().ok()
}

impl RenderOnce for Knob {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let Knob { id, value, min, max, origin, size: d, on_change } = self;
        let state = window.use_keyed_state(id.clone(), cx, |_, _| None::<(f64, f64)>);
        let live = state.read(cx).is_some();
        let span = (max - min).max(f64::EPSILON);
        let angle = move |v: f64| (((v - min) / span).clamp(0., 1.) as f32 - 0.5) * 1.5 * PI;
        gpui::div()
            .id(id)
            .relative()
            .flex_none()
            .size(px(d))
            .role(gpui::Role::Slider)
            .aria_numeric_value(value)
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let (c, r) = (b.center(), d / 2. - 2.);
                        if let Some(p) = arc(c, r, -0.75 * PI, 0.75 * PI, 3.) {
                            window.paint_path(p, t.raise);
                        }
                        let (from, to) = (angle(origin), angle(value));
                        if (from - to).abs() > 0.01
                            && let Some(p) = arc(c, r, from, to, 3.)
                        {
                            window.paint_path(p, if live { t.hand } else { t.dim });
                        }
                        let (inner, dot) = (r - 4., angle(value));
                        window.paint_quad(fill(Bounds::centered_at(c, size(px(inner * 2.), px(inner * 2.))), t.raise).corner_radii(px(inner)));
                        let tip = point(c.x + px((inner - 4.) * dot.sin()), c.y - px((inner - 4.) * dot.cos()));
                        window.paint_quad(fill(Bounds::centered_at(tip, size(px(4.), px(4.))), t.text).corner_radii(px(2.)));
                    },
                )
                .size_full(),
            )
            .child(pointer_area("turn", CursorStyle::ResizeUpDown, move |track, window, cx| match track {
                Track::Down(p) if p.clicks == 2 => on_change(origin, Phase::Done, window, cx),
                Track::Down(_) => state.update(cx, |s, _| *s = Some((value, value))),
                Track::Move(p) => {
                    let Some((from, at)) = *state.read(cx) else { return };
                    let way =
                        f64::from(f32::from(p.step.x) - f32::from(p.step.y)) * span / 160. * if p.modifiers.alt { 0.1 } else { stride(&p.modifiers).min(3.) };
                    let next = (at + way).clamp(min, max);
                    state.update(cx, |s, _| *s = Some((from, next)));
                    on_change(next, Phase::Live, window, cx);
                }
                Track::Up(p) => {
                    if let Some((_, at)) = state.update(cx, |s, _| s.take()).filter(|_| p.moved()) {
                        on_change(at, Phase::Done, window, cx);
                    }
                }
                Track::Cancel => {
                    if let Some((from, _)) = state.update(cx, |s, _| s.take()) {
                        on_change(from, Phase::Cancel, window, cx);
                    }
                }
            }))
    }
}

/// Where a fader stands for a level in dB, from 0 to 1. Zero dB sits at three quarters.
pub fn fader_place(db: f64) -> f64 {
    if db >= 0. { 0.75 + (db / 12.).min(1.) * 0.25 } else { 0.75 * 10f64.powf((db.max(-96.)) / 40.).powf(0.9) }
}

/// The level in dB for a place on the fader.
pub fn fader_db(place: f64) -> f64 {
    let p = place.clamp(0., 1.);
    if p >= 0.75 {
        (p - 0.75) / 0.25 * 12.
    } else if p < 0.005 {
        -96.
    } else {
        ((p / 0.75).powf(1. / 0.9).log10() * 40.).max(-96.)
    }
}

/// A channel fader in dB, from silence to +12. It fills the height it is given; put a [`meter`] beside it.
#[derive(IntoElement)]
pub struct Fader {
    id: ElementId,
    db: f64,
    on_change: OnChange,
}

pub fn fader(id: impl Into<ElementId>, db: f64, on_change: impl Fn(f64, Phase, &mut Window, &mut App) + 'static) -> Fader {
    Fader { id: id.into(), db, on_change: Rc::new(on_change) }
}

impl RenderOnce for Fader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const CAP: f32 = 22.;
        let t = *Theme::get(cx);
        let Fader { id, db, on_change } = self;
        let state = window.use_keyed_state(id.clone(), cx, |_, _| None::<(f64, f64)>);
        let live = state.read(cx).is_some();
        h().id(id)
            .relative()
            .flex_none()
            .h_full()
            .w(px(26.))
            .role(gpui::Role::Slider)
            .aria_numeric_value(db)
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let run = f32::from(b.size.height) - CAP;
                        let y = |p: f64| b.top() + px(CAP / 2. + run * (1. - p as f32));
                        let mid = b.center().x;
                        window.paint_quad(
                            fill(Bounds::new(point(mid - px(1.5), b.top() + px(4.)), size(px(3.), b.size.height - px(8.))), t.raise).corner_radii(px(1.5)),
                        );
                        for mark in [6., 0., -6., -12., -24., -48.] {
                            let wide = if mark == 0. { 9. } else { 5. };
                            window.paint_quad(fill(
                                Bounds::new(point(b.left(), y(fader_place(mark))), size(px(wide), px(1.))),
                                if mark == 0. { t.faint } else { t.faint.opacity(0.5) },
                            ));
                        }
                        let cap = Bounds::centered_at(point(mid, y(fader_place(db))), size(px(18.), px(CAP)));
                        window.paint_quad(fill(cap, if live { t.text } else { t.dim }).corner_radii(px(5.)));
                        window.paint_quad(fill(Bounds::centered_at(cap.center(), size(px(12.), px(1.5))), t.bg));
                    },
                )
                .size_full(),
            )
            .child(pointer_area("slide", CursorStyle::ResizeUpDown, move |track, window, cx| match track {
                Track::Down(p) if p.clicks == 2 => on_change(0., Phase::Done, window, cx),
                Track::Down(_) => state.update(cx, |s, _| *s = Some((db, fader_place(db)))),
                Track::Move(p) => {
                    let Some((from, at)) = *state.read(cx) else { return };
                    let run = f64::from(f32::from(p.bounds.size.height) - CAP).max(1.);
                    let next = (at - f64::from(f32::from(p.step.y)) / run * if p.modifiers.alt || p.modifiers.shift { 0.2 } else { 1. }).clamp(0., 1.);
                    state.update(cx, |s, _| *s = Some((from, next)));
                    on_change((fader_db(next) * 10.).round() / 10., Phase::Live, window, cx);
                }
                Track::Up(p) => {
                    if let Some((_, at)) = state.update(cx, |s, _| s.take()).filter(|_| p.moved()) {
                        on_change((fader_db(at) * 10.).round() / 10., Phase::Done, window, cx);
                    }
                }
                Track::Cancel => {
                    if let Some((from, _)) = state.update(cx, |s, _| s.take()) {
                        on_change(from, Phase::Cancel, window, cx);
                    }
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fader_goes_there_and_back() {
        for db in [-48., -24., -12., -6., -1., 0., 3., 12.] {
            assert!((fader_db(fader_place(db)) - db).abs() < 0.01, "{db}");
        }
        assert_eq!(fader_db(0.), -96.);
        assert!(fader_place(-6.) > 0.5 && fader_place(-6.) < 0.6);
    }

    #[test]
    fn meters_give_loud_sound_the_most_room() {
        assert_eq!(meter_place(FLOOR_DB), 0.);
        assert_eq!(meter_place(-20.), 0.5);
        assert_eq!(meter_place(6.), 1.);
        assert_eq!(meter_place(-200.), 0.);
    }

    #[test]
    fn peaks_wait_and_then_sink() {
        let mut m = PeakHold::default();
        m.feed([1., 0.5], 0.02);
        assert!(m.peak[0].abs() < 0.01 && !m.clipped);
        m.feed([0., 0.], 0.5);
        assert!(m.peak[0].abs() < 0.01, "the peak is held for a moment");
        m.feed([0., 0.], 1.);
        m.feed([0., 0.], 1.);
        assert!(m.peak[0] < -10.);
        assert!(m.feed([1.2, 0.], 0.02) && m.clipped);
    }
}
