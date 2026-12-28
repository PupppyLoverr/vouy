//! The popover with every ease as a small picture, and an editor for one of your own.

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, KeyDownEvent, PathBuilder, Render, SharedString, Window, canvas, div,
    point, prelude::*, px,
};
use vv_core::Ease;

use super::keys::keys_of;
use super::set_ease;
use super::work::work;
use crate::state::app;
use crate::theme::{R_BTN, R_POP, Sizes, Theme};
use crate::ui::{Choose, Place, close_top, ease_editor, h, heading, key_focus, lift, nth, number, outline, popover, presses, toast, v};

/// What an ease is called.
pub fn name(e: Ease) -> SharedString {
    match Ease::PRESETS.iter().find(|p| p.1 == e) {
        Some((n, _)) => (*n).into(),
        None if matches!(e, Ease::Spring { .. }) => "Spring".into(),
        None => OWN.into(),
    }
}

/// How a value may come to a keyframe or go from it: the name for each, and the reach and height of the handle.
const SIDES: [(&str, &str, [f64; 2]); 5] = [
    ("Even", "Even", [1. / 3., 1. / 3.]),
    ("Slowing", "Gathering", [0.42, 0.]),
    ("Slowing hard", "Gathering hard", [0.75, 0.]),
    ("Fast", "Fast", [0.16, 1.]),
    ("Overshooting", "Drawing back", [0.36, -0.56]),
];
const OWN: &str = "Own curve";

/// The handle of one side, seen from its own keyframe.
fn side_of(e: Ease, arrives: bool) -> [f64; 2] {
    let h = match e {
        Ease::Linear => [1. / 3., 1. / 3., 2. / 3., 2. / 3.],
        e => e.handles(),
    };
    if arrives { [1. - h[2], 1. - h[3]] } else { [h[0], h[1]] }
}

/// How the value arrives at the end of a stretch, or leaves its beginning, in a word.
pub fn side_name(e: Ease, arrives: bool) -> &'static str {
    match e {
        Ease::Hold => return if arrives { "At once" } else { "Holding" },
        Ease::ElasticOut => return "Swinging",
        Ease::BounceOut => return "Bouncing",
        Ease::Spring { .. } => return "Springing",
        _ => {}
    }
    let [x, y] = side_of(e, arrives);
    let i = match () {
        _ if (x - y).abs() < 0.03 => 0,
        _ if y < -0.03 => 4,
        _ if y < 0.03 => if x < 0.6 { 1 } else { 2 },
        _ if y > x * 1.3 => 3,
        _ => return OWN,
    };
    if arrives { SIDES[i].0 } else { SIDES[i].1 }
}

/// The names one can choose from for a side.
pub fn side_names(arrives: bool) -> Vec<&'static str> {
    let mut out: Vec<_> = SIDES.iter().map(|s| if arrives { s.0 } else { s.1 }).collect();
    out.extend(if arrives { &["Swinging", "Bouncing", "Springing", "At once"][..] } else { &["Holding"][..] });
    out
}

/// The ease with one side changed to the one of this name. The other side keeps its handle.
pub fn with_side(e: Ease, arrives: bool, name: &str) -> Ease {
    match name {
        "At once" | "Holding" => return Ease::Hold,
        "Swinging" => return Ease::ElasticOut,
        "Bouncing" => return Ease::BounceOut,
        "Springing" => return SPRING,
        _ => {}
    }
    let Some(s) = SIDES.iter().find(|s| name == if arrives { s.0 } else { s.1 }) else { return e };
    // A hold, a swing or a bounce has no handles, so its other side becomes even.
    let e = if matches!(e, Ease::Hold | Ease::ElasticOut | Ease::BounceOut | Ease::Spring { .. }) { Ease::Linear } else { e };
    let (a, b) = if arrives { (side_of(e, false), s.2) } else { (s.2, side_of(e, true)) };
    let h = [a[0], a[1], 1. - b[0], 1. - b[1]];
    let near = |o: [f64; 4]| o.iter().zip(h).all(|(x, y)| (x - y).abs() < 1e-6);
    if near([1. / 3., 1. / 3., 2. / 3., 2. / 3.]) {
        return Ease::Linear;
    }
    [Ease::EaseIn, Ease::EaseOut, Ease::EaseInOut].into_iter().find(|e| near(e.handles())).unwrap_or(Ease::Bezier(h))
}

/// The names of a side as lines of a menu, and which of them holds now.
pub fn sides(e: Ease, arrives: bool) -> (Vec<Choose>, Option<usize>) {
    let names = side_names(arrives);
    let on = names.iter().position(|n| *n == side_name(e, arrives));
    (names.into_iter().map(Choose::from).collect(), on)
}

/// Opens all eases and the curve of one's own for the selected keyframes.
pub fn open(place: Place, window: &mut Window, cx: &mut App) {
    if app(cx).read(cx).selection.keys.is_empty() {
        return toast(crate::ui::Tone::Info, "Select a keyframe first.", cx);
    }
    popover("How it moves on", place, picker(cx), window, cx);
}

/// The ease the selected keyframes have, when they agree.
fn of_selection(cx: &App) -> Option<Ease> {
    let w = work(cx);
    let mut all = app(cx).read(cx).selection.keys.iter().filter_map(|k| keys_of(w.find(k.0)?, &k.1).iter().find(|q| q.t == k.2).map(|q| q.ease));
    let first = all.next()?;
    all.all(|e| e == first).then_some(first)
}

const SPRING: Ease = Ease::Spring { stiffness: 170., damping: 14. };

pub struct EasePicker {
    focus: FocusHandle,
    over: Option<usize>,
    /// The letters typed to find one, and when the last came.
    typed: (String, Instant),
}

/// The eases of the picker in their order.
fn all(now: Option<Ease>) -> Vec<(SharedString, Ease)> {
    let mut all: Vec<(SharedString, Ease)> = Ease::PRESETS.iter().map(|(n, e)| ((*n).into(), *e)).collect();
    all.push(("Spring".into(), if let Some(e @ Ease::Spring { .. }) = now { e } else { SPRING }));
    all
}

/// The ease that typed letters mean: one that begins with them, or else one that holds them.
fn typed_name(typed: &str) -> Option<usize> {
    let names: Vec<String> = all(None).iter().map(|(n, _)| n.to_lowercase()).collect();
    names.iter().position(|n| n.starts_with(typed)).or_else(|| names.iter().position(|n| n.contains(typed)))
}

const ACROSS: usize = 4;

impl EasePicker {
    /// Arrows go through the eases, letters go to one by its name, and Enter is done.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if !self.focus.is_focused(window) || k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        let now = of_selection(cx);
        let all = all(now);
        let at = now.and_then(|now| all.iter().position(|a| a.1 == now));
        let to = match k.key.as_str() {
            "enter" => {
                window.defer(cx, |window, cx| _ = close_top(window, cx));
                return cx.stop_propagation();
            }
            "left" => at.map_or(0, |i| i.saturating_sub(1)),
            "right" => at.map_or(0, |i| (i + 1).min(all.len() - 1)),
            "up" => at.map_or(0, |i| if i < ACROSS { i } else { i - ACROSS }),
            "down" => at.map_or(0, |i| if i + ACROSS < all.len() { i + ACROSS } else { i }),
            _ => {
                let Some(c) = k.key_char.as_ref().filter(|c| !c.trim().is_empty() || !self.typed.0.is_empty()) else { return };
                if self.typed.1.elapsed() > Duration::from_millis(1200) {
                    self.typed.0.clear();
                }
                self.typed.0 += &c.to_lowercase();
                self.typed.1 = Instant::now();
                cx.stop_propagation();
                let Some(i) = typed_name(&self.typed.0) else { return };
                i
            }
        };
        cx.stop_propagation();
        if at != Some(to) {
            set_ease(all[to].1, crate::ui::Phase::Done, cx);
        }
    }
}

pub fn picker(cx: &mut App) -> Entity<EasePicker> {
    cx.new(|cx| {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        EasePicker { focus: cx.focus_handle(), over: None, typed: (String::new(), Instant::now()) }
    })
}

impl Focusable for EasePicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// A small drawing of an ease, with room for what goes past its ends.
pub fn curve(e: Ease, width: f32, color: gpui::Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let high = h * 0.62;
            let at = |x: f64, y: f64| point(b.left() + px(w * x as f32), b.top() + px((h + high) / 2. - high * y as f32));
            let mut p = PathBuilder::stroke(px(width));
            p.move_to(at(0., 0.));
            if e == Ease::Hold {
                p.line_to(at(1., 0.));
                p.line_to(at(1., 1.));
            } else {
                (1..=48).for_each(|i| p.line_to(at(i as f64 / 48., e.at(i as f64 / 48.))));
            }
            if let Ok(p) = p.build() {
                window.paint_path(p, color);
            }
        },
    )
    .size_full()
}

impl Render for EasePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let now = of_selection(cx);
        let cells: Vec<_> = all(now).into_iter().enumerate().map(|(i, (name, e))| {
            let on = now == Some(e);
            let over = self.over == Some(i);
            // A dot runs along under the pointer, to feel the timing and not only see it.
            let runner = over.then(|| {
                div().absolute().bottom(px(3.)).left(px(6.)).size(px(5.)).rounded_full().bg(t.hand).with_animation(
                    ("run", i),
                    Animation::new(Duration::from_millis(1300)).repeat(),
                    move |d, k| {
                        let k = (k as f64 / 0.8).min(1.);
                        d.left(px(6. + 74. * e.at(k) as f32))
                    },
                )
            });
            let (focus, by_key) = key_focus(&nth("ease", i as u64), window, cx);
            v().id(nth("ease", i as u64))
                .track_focus(&focus)
                .relative()
                .w(px(104.))
                .h(px(62.))
                .p(px(5.))
                .rounded(R_BTN)
                .bg(if on { t.raise } else { t.pop })
                .when(!on, |d| d.hover(|s| s.bg(t.hover)))
                .child(div().h(px(32.)).px(px(8.)).child(curve(e, if on { 2. } else { 1.5 }, if on { t.text } else { t.dim })))
                .child(z.label.on(div()).text_center().truncate().text_color(if on { t.text } else { t.dim }).child(name))
                .children(runner)
                .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
                .on_hover(cx.listener(move |p, on: &bool, _, cx| {
                    p.over = if *on { Some(i) } else { p.over.filter(|o| *o != i) };
                    cx.notify();
                }))
                .on_click(move |by, _, cx| {
                    if presses(by) {
                        set_ease(e, crate::ui::Phase::Done, cx)
                    }
                })
        }).collect();
        let shape = now.unwrap_or(Ease::Linear);
        let handles = match shape {
            Ease::Linear => Some([1. / 3., 1. / 3., 2. / 3., 2. / 3.]),
            Ease::Hold | Ease::ElasticOut | Ease::BounceOut | Ease::Spring { .. } => None,
            e => Some(e.handles()),
        };
        let field = |i: usize, name: &'static str, h: [f64; 4]| {
            number(("handle", i), h[i])
                .range(if i % 2 == 0 { 0. } else { -4. }, if i % 2 == 0 { 1. } else { 5. })
                .step(0.01)
                .decimals(2)
                .prefix(name)
                .width(px(68.))
                .on_change(move |v, phase, _, cx| {
                    let mut h = h;
                    h[i] = v;
                    set_ease(Ease::Bezier(h), phase, cx);
                })
        };
        let below = match (shape, handles) {
            (Ease::Spring { stiffness, damping }, _) => h()
                .gap(px(6.))
                .child(
                    number("stiffness", stiffness)
                        .range(10., 1000.)
                        .step(1.)
                        .decimals(0)
                        .prefix("Tension")
                        .width(px(142.))
                        .on_change(move |v, phase, _, cx| set_ease(Ease::Spring { stiffness: v, damping }, phase, cx)),
                )
                .child(
                    number("damping", damping)
                        .range(1., 100.)
                        .step(0.2)
                        .decimals(1)
                        .prefix("Friction")
                        .width(px(142.))
                        .on_change(move |v, phase, _, cx| set_ease(Ease::Spring { stiffness, damping: v }, phase, cx)),
                ),
            (_, Some(k)) => h().gap(px(4.)).child(field(0, "X1", k)).child(field(1, "Y1", k)).child(field(2, "X2", k)).child(field(3, "Y2", k)),
            _ => h().h(px(24.)).text_color(t.dim).child("This one has no handles."),
        };
        // Letters are names here, so no command of the window runs on one.
        h().track_focus(&self.focus)
            .key_context("Modal")
            .on_key_down(cx.listener(Self::key))
            .items_start()
            .p(px(10.))
            .gap(px(12.))
            .rounded(R_POP)
            .bg(t.pop)
            .shadow(lift(&t))
            .child(v().w(px(104. * ACROSS as f32 + 12.)).gap(px(4.)).child(h().flex_wrap().gap(px(4.)).children(cells)))
            .child(
                v().w(px(290.))
                    .gap(px(8.))
                    .child(h().justify_between().child(heading("Curve", cx)).child(z.body.on(div()).text_color(t.dim).child(name(shape))))
                    .child(div().h(px(178.)).child(ease_editor(
                        "custom",
                        handles,
                        move |x| shape.at(x),
                        |h, phase, _, cx| set_ease(Ease::Bezier(h), phase, cx),
                    )))
                    .child(below),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ease_has_a_name() {
        assert_eq!((name(Ease::BackOut), name(Ease::Linear)), ("Back out".into(), "Linear".into()));
        assert_eq!(name(SPRING), "Spring");
        assert_eq!(name(Ease::Bezier([0.1, 0.2, 0.3, 0.4])), OWN);
    }

    #[test]
    fn a_typed_name_finds_its_ease() {
        let of = |t: &str| typed_name(t).map(|i| all(None)[i].0.to_string());
        assert_eq!([of("b"), of("bo"), of("ease in a"), of("overs"), of("spr")].map(|n| n.unwrap_or_default()), ["Back in", "Bounce", "Ease in and out", "", "Spring"]);
    }

    #[test]
    fn each_side_of_a_keyframe_is_chosen_by_name_and_reads_back() {
        for arrives in [true, false] {
            for from in Ease::PRESETS.map(|p| p.1) {
                for n in side_names(arrives) {
                    assert_eq!(side_name(with_side(from, arrives, n), arrives), n, "{from:?}");
                }
            }
        }
        // The other side stays as it is.
        let e = with_side(Ease::EaseIn, true, "Slowing");
        assert_eq!((e, side_name(e, false)), (Ease::EaseInOut, "Gathering"));
        assert_eq!(with_side(with_side(Ease::Linear, true, "Slowing"), true, "Even"), Ease::Linear);
        assert_eq!((side_name(Ease::EaseOut, true), side_name(Ease::EaseIn, true)), ("Slowing", "Even"));
    }
}
