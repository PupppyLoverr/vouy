//! What is heard now: the small level of a track, the two bars of the whole film with their scale, the curve of the
//! loudness of the film, and its facts in the head of the tool.

use std::time::{Duration, Instant};

use gpui::{Bounds, Context, CursorStyle, Entity, IntoElement, MouseButton, MouseDownEvent, Pixels, Render, Window, canvas, div, fill, point, prelude::*, px};
use vv_core::Id;

use super::menus;
use super::sums::{above, scale, signed, squeezed, whole};
use crate::draw::{self, area, wide};
use crate::mixer::levels::{Levels, levels};
use crate::mixer::loudness::{Gauge, TARGETS, gauge};
use crate::state::{Selection, app, transport};
use crate::theme::{R_SEL, Sizes, Theme};
use crate::ui::Track as Pointer;
use crate::ui::{button, h, icon_button, key_focus, meter_place, outline, pointer_area, presses, spacer, tip, tip_delay, v};

/// How long the highest peak stands.
const HOLD: Duration = Duration::from_secs(3);
const SILENCE: f32 = -60.;

/// Two levels in dB with the highest of the last three seconds.
#[derive(Clone, Copy, Debug)]
struct Heard {
    level: [f32; 2],
    peak: [(f32, Instant); 2],
}

impl Heard {
    fn new() -> Self {
        Self { level: [-120.; 2], peak: [(-120., Instant::now()); 2] }
    }

    /// Takes new levels. True when the picture changes.
    fn feed(&mut self, now: [f32; 2], at: Instant) -> bool {
        let was = (self.level, self.peak.map(|p| p.0));
        self.level = now;
        for (p, db) in self.peak.iter_mut().zip(now) {
            if db >= p.0 || at.duration_since(p.1) >= HOLD {
                *p = (db, at);
            }
        }
        was != (self.level, self.peak.map(|p| p.0)) && (self.top() > SILENCE || was.1.iter().any(|p| *p > SILENCE))
    }

    fn top(&self) -> f32 {
        self.peak[0].0.max(self.peak[1].0)
    }
}

/// One bar along `b`. `up` for one that stands.
fn bar(b: Bounds<Pixels>, up: bool, level: f32, peak: f32, t: &Theme, window: &mut Window) {
    let long: f32 = if up { b.size.height } else { b.size.width }.into();
    let part = |from: f32, to: f32| {
        let (x, y, w, tall) = (f32::from(b.left()), f32::from(b.top()), f32::from(b.size.width), f32::from(b.size.height));
        if up { area(x, y + long - to, w, to - from) } else { area(x + from, y, to - from, tall) }
    };
    let limit = long * meter_place(0.);
    let to = long * meter_place(level);
    window.paint_quad(fill(part(0., long), t.raise));
    if to > 0. {
        window.paint_quad(fill(part(0., to.min(limit)), t.wave[0]));
    }
    if to > limit {
        window.paint_quad(fill(part(limit, to), t.peak));
    }
    if peak > SILENCE {
        let at = (long * meter_place(peak)).max(2.);
        window.paint_quad(fill(part(at - 2., at), if peak > 0. { t.peak } else { t.text }));
    }
}

/// The level of one track, in its row. It moves alone, so nothing else is drawn while the film plays.
pub struct TrackMeter {
    track: Id,
    heard: Heard,
}

impl TrackMeter {
    pub fn new(track: Id, cx: &mut Context<Self>) -> Self {
        let all = levels(cx);
        cx.observe(&all, |m: &mut Self, l: Entity<Levels>, cx| {
            let now = l.read(cx).of(Some(m.track)).level;
            if m.heard.feed(now, Instant::now()) {
                cx.notify();
            }
        })
        .detach();
        Self { track, heard: Heard::new() }
    }
}

impl Render for TrackMeter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, m) = (*Theme::get(cx), self.heard);
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let place = area(b.left().into(), (f32::from(b.center().y) - 2.).round(), b.size.width.into(), 4.);
                bar(place, false, m.level[0].max(m.level[1]), m.top(), &t, window);
            },
        )
        .size_full()
    }
}

/// The meter of the whole film: two bars, a scale whose labels never touch, and the highest peak of now.
pub struct Film {
    heard: Heard,
    gauge: Entity<Gauge>,
}

impl Film {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let all = levels(cx);
        cx.observe(&all, |m: &mut Self, l: Entity<Levels>, cx| {
            let now = l.read(cx).of(None).level;
            if m.heard.feed(now, Instant::now()) {
                cx.notify();
            }
        })
        .detach();
        let gauge = gauge(cx);
        cx.observe(&gauge, |_, _, cx| cx.notify()).detach();
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        Self { heard: Heard::new(), gauge }
    }
}

/// How wide the meter of the whole film is, with the margin of the window.
pub fn film_wide(small: bool) -> f32 {
    if small { 100. } else { 132. }
}

impl Render for Film {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let m = self.heard;
        let target = TARGETS[self.gauge.read(cx).target].1;
        let ty = z.label.number();
        let line: f32 = ty.line.into();
        let id = gpui::ElementId::from("whole-film");
        let (focus, by_key) = key_focus(&id, window, cx);
        let bars = canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let tall: f32 = b.size.height.into();
                let left: f32 = b.left().into();
                for i in 0..2 {
                    bar(area(left + i as f32 * 12., b.top().into(), 9., tall), true, m.level[i], m.peak[i].0, &t, window);
                }
                for (db, y) in scale(tall, target, line) {
                    let own = db == target.round() as i32;
                    let at = (f32::from(b.top()) + tall * (1. - meter_place(db as f32))).round();
                    window.paint_quad(fill(area(left + 24., at, 5., 1.), if own { t.dim } else { t.line2 }));
                    let words = whole(db);
                    let x = left + 58. - wide(words.clone(), &ty, window);
                    draw::text(words, point(px(x), b.top() + px((y - line / 2.).round())), line, ty.size.into(), true, if own { t.text } else { t.dim }, window, cx);
                }
            },
        );
        let top = m.top();
        v().size_full()
            .pl(px(if z.small { 10. } else { 14. }))
            .pr(z.margin)
            .pt(px(6.))
            .pb(px(6.))
            .gap(px(8.))
            .border_l_1()
            .border_color(t.line)
            .on_mouse_down(MouseButton::Right, |e: &MouseDownEvent, window, cx| menus::film(e.position, window, cx))
            .child(
                z.label
                    .on(h())
                    .id(id)
                    .relative()
                    .flex_none()
                    .h(px(18.))
                    .mx(px(-4.))
                    .px(px(4.))
                    .rounded(R_SEL)
                    .text_color(t.dim)
                    .whitespace_nowrap()
                    .hover(|s| s.bg(t.raise).text_color(t.text))
                    .active(|s| s.bg(t.hover))
                    .track_focus(&focus)
                    .key_context(crate::ui::control_context())
                    .role(gpui::Role::Button)
                    .child("Whole film")
                    .when(by_key, |d| d.child(outline(R_SEL, window, cx)))
                    .tooltip(tip("The level and the loudness of the whole film, at the right", None))
                    .tooltip_show_delay(tip_delay(cx))
                    .on_click(|e, _, cx| {
                        if presses(e) {
                            app(cx).update(cx, |s, cx| s.set_selection(Selection::default(), cx));
                        }
                    }),
            )
            .child(div().flex_1().min_h_0().child(bars.size_full()))
            .child(
                h().flex_none()
                    .child(z.label.on(div()).text_color(t.dim).child("Now"))
                    .child(spacer())
                    .child(ty.on(div()).text_color(t.text).child(if top <= SILENCE { "\u{2013}".to_string() } else { signed(top as f64) })),
            )
    }
}

/// The loudness of the whole film from its start to its end, with the target as a line.
pub struct Curve {
    gauge: Entity<Gauge>,
}

impl Curve {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let gauge = gauge(cx);
        cx.observe(&gauge, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
        Self { gauge }
    }
}

impl Render for Curve {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let g = self.gauge.read(cx);
        let target = TARGETS[g.target].1;
        let (m, stale, working) = (g.measured.clone(), g.stale, g.working());
        let empty = m.as_ref().is_none_or(|m| m.short.is_empty());
        let ty = z.label.number();
        let margin: f32 = z.margin.into();
        let line: f32 = ty.line.into();
        let paint = canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let (left, top, w, tall): (f32, f32, f32, f32) = (b.left().into(), b.top().into(), b.size.width.into(), b.size.height.into());
                // From 12 LU under the target to 10 over it. The number stands over its line.
                let y = |v: f32| (top + 3. + (1. - ((v - target as f32 + 12.) / 22.).clamp(0., 1.)) * (tall - 6.)).round();
                let at = y(target as f32);
                let words = whole(target.round() as i32);
                window.paint_quad(fill(area(left, at, w, 1.), t.line2));
                draw::text(words, point(px(left), px(at - line)), line, ty.size.into(), true, t.faint, window, cx);
                let Some(m) = m.as_ref().filter(|m| !m.short.is_empty()) else { return };
                let list = squeezed(&m.short, (w / 2.) as usize);
                let step = w / list.len() as f32;
                let points = |a: usize, z: usize| (a..z).map(|i| point(px(left + (i as f32 + 0.5) * step), px(y(list[i]) as f32))).collect::<Vec<_>>();
                draw::line(&points(0, list.len()), 1.25, if stale { t.faint } else { t.dim }, window);
                for (a, z) in above(&list, target as f32 + 0.5) {
                    draw::line(&points(a.saturating_sub(1), (z + 1).min(list.len())), 1.75, t.peak, window);
                }
            },
        );
        let say = match (&working, stale, empty) {
            (Some((name, share)), ..) => {
                let g = self.gauge.clone();
                Some(
                    h().gap(px(8.))
                        .child(z.label.on(div()).text_color(t.dim).child(format!("{name} {:.0} %", share * 100.)))
                        .child(icon_button("stop-measuring", "x").tip("Stop").on_click(move |_, _, cx| g.update(cx, |g, _| g.stop()))),
                )
            }
            (None, true, _) => Some(
                h().gap(px(8.))
                    .child(z.label.on(div()).text_color(t.dim).child(if empty { "The loudness is not measured yet." } else { "The film has changed since." }))
                    .child(button("measure", if empty { "Measure" } else { "Measure again" }).command("mixer.measure")),
            ),
            (None, false, true) => Some(h().child(z.label.on(div()).text_color(t.dim).child(format!("{}.", crate::edits::NO_SOUND)))),
            _ => None,
        };
        div()
            .size_full()
            .relative()
            .px(px(margin))
            .child(paint.size_full())
            .child(div().absolute().inset_0().px(px(margin)).child(div().relative().size_full().child(pointer_area("seek", CursorStyle::Arrow, move |e, _, cx| {
                let (Pointer::Down(p) | Pointer::Move(p)) = e else { return };
                let frame = (app(cx).read(cx).sequence().duration() as f64 * p.unit().0 as f64) as i64;
                transport(cx).update(cx, |t, cx| t.scrub(frame, cx));
            }))))
            .children(say.map(|s| div().absolute().top_0().bottom_0().right(px(margin)).flex().items_center().child(s.bg(t.bg).pl(px(8.)))))
    }
}

/// The numbers of the whole film at the end of the head.
pub struct Facts {
    gauge: Entity<Gauge>,
}

impl Facts {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let gauge = gauge(cx);
        cx.observe(&gauge, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
        Self { gauge }
    }
}

impl Render for Facts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let g = self.gauge.read(cx);
        let r = g.measured.as_ref().map(|m| m.result);
        let ink = if g.stale { t.dim } else { t.text };
        let one = |name: &'static str, value: String, unit: &'static str| {
            h().gap(px(6.))
                .child(z.body.on(div()).text_color(t.dim).child(name))
                .child(h().gap(px(4.)).child(z.body.number().on(div()).text_color(ink).child(value)).children(r.map(|_| z.label.number().on(div()).text_color(t.faint).child(unit))))
        };
        let of = |f: fn(vv_engine::audio::loudness::Loudness) -> f64| r.map_or("\u{2013}".to_string(), |r| signed(f(r)));
        h().gap(px(if z.small { 12. } else { 20. }))
            .whitespace_nowrap()
            .child(one("Whole film", of(|r| r.integrated), "LUFS"))
            .child(one("Range", of(|r| r.range), "LU"))
            .child(one("True peak", of(|r| r.true_peak), "dB"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_peak_stands_for_three_seconds() {
        let mut h = Heard::new();
        let t = Instant::now();
        assert!(h.feed([-10., -12.], t));
        assert!(h.feed([-40., -40.], t + Duration::from_secs(1)));
        assert_eq!(h.top(), -10.);
        h.feed([-40., -40.], t + Duration::from_secs(4));
        assert_eq!(h.top(), -40.);
        h.feed([-120., -120.], t + Duration::from_secs(8));
        assert!(!h.feed([-120., -120.], t + Duration::from_secs(9)), "silence draws nothing");
    }
}
