//! The slider, the switch and the checkbox (4.7, 4.16).

use std::rc::Rc;

use gpui::{Animation, AnimationExt, App, CursorStyle, ElementId, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px, relative};

use super::{
    Phase, Shown, StepDown, StepDownCoarse, StepDownFine, StepUp, StepUpCoarse, StepUpFine, Track, Why, control_context, h, icon, key_focus, less_motion,
    number::ResetValue, outline, pointer_area, presses, switched_off,
};
use crate::theme::{BW, R_BTN, Sizes, T_FAST, Theme};

type OnChange = Rc<dyn Fn(f64, Phase, &mut Window, &mut App)>;

/// A line with a knob, only where a hand wants to move while listening or looking. Put its number beside it as a
/// [`super::number`]. A double click goes back to the default.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f64,
    min: f64,
    max: f64,
    origin: Option<f64>,
    default: Option<f64>,
    curve: f64,
    disabled: bool,
    why: Why,
    shown: Shown,
    on_change: Option<OnChange>,
}

pub fn slider(id: impl Into<ElementId>, value: f64, min: f64, max: f64) -> Slider {
    Slider { id: id.into(), value, min, max, origin: None, default: None, curve: 1., disabled: false, why: None, shown: Shown::Rest, on_change: None }
}

impl Slider {
    /// Where the filled part starts, for values that go both ways from zero.
    pub fn origin(mut self, at: f64) -> Self {
        self.origin = Some(at);
        self
    }

    pub fn default(mut self, value: f64) -> Self {
        self.default = Some(value);
        self
    }

    /// Gives the low end more room when above 1, for zoom and volume.
    pub fn curve(mut self, curve: f64) -> Self {
        self.curve = curve;
        self
    }

    /// Off without a word. Give the reason with [`Slider::off`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Off for this reason, which the tip says, or on when there is none.
    pub fn off(mut self, why: Why) -> Self {
        self.disabled = why.is_some();
        self.why = why;
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }

    pub fn on_change(mut self, f: impl Fn(f64, Phase, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let Slider { id, value, min, max, origin, default, curve, disabled, why, shown, on_change } = self;
        let start = window.use_keyed_state(id.clone(), cx, |_, _| None::<f64>);
        let (focus, by_key) = key_focus(&id, window, cx);
        let change: OnChange = on_change.unwrap_or_else(|| Rc::new(|_, _, _, _| {}));
        let span = (max - min).max(f64::EPSILON);
        let place = move |v: f64| ((v - min) / span).clamp(0., 1.).powf(1. / curve) as f32;
        let at = place(value);
        let from = origin.map_or(0., place);
        let (left, right) = (at.min(from), at.max(from));
        let step = span / 100.;
        macro_rules! step_on {
            ($d:expr, $action:ty, $by:expr) => {{
                let change = change.clone();
                $d.on_action(move |_: &$action, window, cx| change((value + $by * step).clamp(min, max), Phase::Done, window, cx))
            }};
        }
        let base = h()
            .id(id)
            .children(super::ids::watch())
            .relative()
            .key_context("Slider")
            .h(px(20.))
            .flex_1()
            .min_w(px(40.))
            .rounded(R_BTN)
            .role(gpui::Role::Slider)
            .aria_numeric_value(value)
            .aria_min_numeric_value(min)
            .aria_max_numeric_value(max)
            .when(disabled, |d| switched_off(d, why, cx));
        let base = step_on!(base, StepUp, 1.);
        let base = step_on!(base, StepDown, -1.);
        let base = step_on!(base, StepUpCoarse, 10.);
        let base = step_on!(base, StepDownCoarse, -10.);
        let base = step_on!(base, StepUpFine, 0.1);
        let base = step_on!(base, StepDownFine, -0.1);
        let reset = change.clone();
        base.when(!disabled, |d| d.track_focus(&focus))
            .on_action(move |_: &ResetValue, window, cx| {
                if let Some(d) = default {
                    reset(d, Phase::Done, window, cx);
                }
            })
            // The track is 2 high. The knob of 12 stands on it, kept inside the ends.
            .child(
                div()
                    .relative()
                    .mx(px(6.))
                    .flex_1()
                    .h(px(2.))
                    .rounded_full()
                    .bg(t.line2)
                    .child(div().absolute().top_0().bottom_0().left(relative(left)).w(relative(right - left)).rounded_full().bg(t.dim))
                    .child(div().absolute().top(px(-5.)).left(relative(at)).child(div().ml(px(-6.)).size(px(12.)).rounded_full().bg(t.text))),
            )
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)))
            .when(!disabled, |d| {
                d.child(pointer_area("drag", CursorStyle::Arrow, move |track, window, cx| {
                    let value_at = |p: &super::PointerAt| {
                        // The knob follows the pointer between the ends of the track, 6 inside the control.
                        let wide = f32::from(p.bounds.size.width).max(13.);
                        let unit = ((f32::from(p.pos.x - p.bounds.left()) - 6.) / (wide - 12.)).clamp(0., 1.);
                        let x = f64::from(unit).powf(curve) * span + min;
                        // Shift means larger steps: whole tenths of the range.
                        if p.modifiers.shift { (((x - min) / span * 10.).round() / 10.) * span + min } else { x }
                    };
                    match track {
                        Track::Down(p) if p.clicks == 2 => {
                            if let Some(d) = default {
                                start.update(cx, |s, _| *s = None);
                                change(d, Phase::Done, window, cx);
                            }
                        }
                        Track::Down(p) => {
                            start.update(cx, |s, _| *s = Some(value));
                            change(value_at(&p), Phase::Live, window, cx);
                        }
                        Track::Move(p) if start.read(cx).is_some() => change(value_at(&p), Phase::Live, window, cx),
                        Track::Up(p) => {
                            if start.update(cx, |s, _| s.take()).is_some() {
                                change(value_at(&p), Phase::Done, window, cx);
                            }
                        }
                        Track::Cancel => {
                            if let Some(v) = start.update(cx, |s, _| s.take()) {
                                change(v, Phase::Cancel, window, cx);
                            }
                        }
                        _ => {}
                    }
                }))
            })
    }
}

/// A switch for one setting that is on or off and acts at once: 28 by 16.
#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    disabled: bool,
    why: Why,
    label: Option<SharedString>,
    shown: Shown,
    on_change: Option<Rc<dyn Fn(bool, &mut Window, &mut App)>>,
}

pub fn toggle(id: impl Into<ElementId>, on: bool) -> Toggle {
    Toggle { id: id.into(), on, disabled: false, why: None, label: None, shown: Shown::Rest, on_change: None }
}

impl Toggle {
    /// Read out by screen readers.
    pub fn label(mut self, text: impl Into<SharedString>) -> Self {
        self.label = Some(text.into());
        self
    }

    /// Off without a word. Give the reason with [`Toggle::off`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Off for this reason, which the tip says, or on when there is none.
    pub fn off(mut self, why: Why) -> Self {
        self.disabled = why.is_some();
        self.why = why;
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }

    pub fn on_change(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

/// Where the knob of a switch stands, from its left edge.
const KNOB: (f32, f32) = (2., 14.);

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let Toggle { id, on, disabled, why, label, shown, on_change } = self;
        let seen = window.use_keyed_state((id.clone(), "seen"), cx, |_, _| (on, 0u64));
        let turns = seen.update(cx, |s, _| {
            if s.0 != on {
                *s = (on, s.1 + 1);
            }
            s.1
        });
        let (focus, by_key) = key_focus(&id, window, cx);
        let (off_at, on_at) = KNOB;
        let knob = div().absolute().top(px(2.)).left(px(if on { on_at } else { off_at })).size(px(12.)).rounded_full().bg(if on { t.text } else { t.faint });
        let knob = if turns == 0 || less_motion(cx) {
            knob.into_any_element()
        } else {
            knob.with_animation(("slide", turns as usize), Animation::new(T_FAST).with_easing(gpui::ease_out_quint()), move |d, at| {
                let way = (on_at - off_at) * at;
                d.left(px(if on { off_at + way } else { on_at - way }))
            })
            .into_any_element()
        };
        let near = matches!(shown, Shown::Hover | Shown::Pressed);
        let el = div()
            .id(id)
            .children(super::ids::watch())
            .relative()
            .flex_none()
            .w(px(28.))
            .h(px(16.))
            .rounded(px(8.))
            .bg(match (on, near) {
                (true, _) => t.dim,
                (false, true) => t.hover,
                (false, false) => t.raise,
            })
            .role(gpui::Role::Switch)
            .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
            .when_some(label, |d, l| d.aria_label(l))
            .child(knob)
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(px(8.), window, cx)));
        if disabled {
            return switched_off(el, why, cx);
        }
        el.when(!on, |d| d.hover(|s| s.bg(t.hover)))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
            .key_context(control_context())
            .track_focus(&focus)
            .on_click(move |e, window, cx| {
                if let (true, Some(f)) = (presses(e), &on_change) {
                    f(!on, window, cx);
                }
            })
    }
}

/// A box to tick with its label. Only for lists where several things are picked before an action; one setting that
/// is on or off is a [`toggle`].
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    on: bool,
    label: SharedString,
    disabled: bool,
    why: Why,
    shown: Shown,
    on_change: Rc<dyn Fn(bool, &mut Window, &mut App)>,
}

pub fn checkbox(id: impl Into<ElementId>, on: bool, label: impl Into<SharedString>, on_change: impl Fn(bool, &mut Window, &mut App) + 'static, _cx: &App) -> Checkbox {
    Checkbox { id: id.into(), on, label: label.into(), disabled: false, why: None, shown: Shown::Rest, on_change: Rc::new(on_change) }
}

impl Checkbox {
    /// Off without a word. Give the reason with [`Checkbox::off`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Off for this reason, which the tip says, or on when there is none.
    pub fn off(mut self, why: Why) -> Self {
        self.disabled = why.is_some();
        self.why = why;
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Checkbox { id, on, label, disabled, why, shown, on_change } = self;
        let (focus, by_key) = key_focus(&id, window, cx);
        let near = matches!(shown, Shown::Hover | Shown::Pressed);
        let the_box = h()
            .relative()
            .justify_center()
            .flex_none()
            .size(px(16.))
            .rounded(px(4.))
            .border(BW)
            .border_color(t.line2)
            // No surface at rest: `raise` under the pointer. A checked box is `raise` already and becomes `hover`.
            .when(on, |d| d.bg(if near { t.hover } else { t.raise }).child(icon("check", 12., t.text)))
            .when(near && !on, |d| d.bg(t.raise))
            .when(!disabled, |d| d.group_hover("checkbox", move |s| s.bg(if on { t.hover } else { t.raise })))
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(px(4.), window, cx)));
        let el = s
            .body
            .on(h())
            .id(id)
            .group("checkbox")
            .gap(px(8.))
            .min_h(px(24.))
            .text_color(t.text)
            .role(gpui::Role::CheckBox)
            .aria_label(label.clone())
            .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
            .child(the_box)
            .when(!label.is_empty(), |d| d.child(div().min_w_0().truncate().child(label)));
        if disabled {
            return switched_off(el, why, cx);
        }
        el.on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default()).key_context(control_context()).track_focus(&focus).on_click(move |e, window, cx| {
            if presses(e) {
                on_change(!on, window, cx);
            }
        })
    }
}
