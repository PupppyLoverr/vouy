//! The colour field and its popover: a field of colour, a hue line, the value as text and a dropper (4.17).

use std::rc::Rc;

use gpui::{
    App, Bounds, Context, CursorStyle, ElementId, Entity, FocusHandle, Focusable, Global, Hsla, IntoElement, Pixels, Render, RenderOnce, Rgba, Window, canvas,
    div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};

use super::{InputEvent, Phase, Place, Shown, TextInput, Track, Why, control_context, field, h, icon_button, key_focus, number, outline, pointer_area, popover, presses, v};
use crate::theme::{BW, R_BTN, R_POP, Sizes, Theme};

pub type Rgb = [f32; 4];

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let k = |n: f32| {
        let k = (n + h * 6.).rem_euclid(6.);
        v - v * s * k.min(4. - k).clamp(0., 1.)
    };
    [k(5.), k(3.), k(1.)]
}

pub fn rgb_to_hsv([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d <= 1e-6 {
        0.
    } else if max == r {
        ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    (h / 6., if max <= 0. { 0. } else { d / max }, max)
}

/// `#rrggbb`, with the opacity added when it is not full.
pub fn to_hex(c: Rgb) -> String {
    let f = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    if f(c[3]) == 255 {
        format!("#{:02x}{:02x}{:02x}", f(c[0]), f(c[1]), f(c[2]))
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", f(c[0]), f(c[1]), f(c[2]), f(c[3]))
    }
}

pub fn to_hsla(c: Rgb) -> Hsla {
    Rgba { r: c[0].clamp(0., 1.), g: c[1].clamp(0., 1.), b: c[2].clamp(0., 1.), a: c[3].clamp(0., 1.) }.into()
}

type OnColor = Rc<dyn Fn(Rgb, Phase, &mut Window, &mut App)>;

type Take = Rc<dyn Fn(Rgb, &mut Window, &mut App)>;

/// What the dropper does: it lets the person point at the picture and hands the colour found there to `take`.
struct Dropper(Rc<dyn Fn(Take, &mut Window, &mut App)>);

impl Global for Dropper {}

/// The picture says how a colour is taken from it. Until it has, the dropper of the popover is drawn off.
pub fn set_dropper(pick: impl Fn(Rc<dyn Fn(Rgb, &mut Window, &mut App)>, &mut Window, &mut App) + 'static, cx: &mut App) {
    cx.set_global(Dropper(Rc::new(pick)));
}

pub struct ColorPicker {
    focus: FocusHandle,
    hue: f32,
    sat: f32,
    val: f32,
    alpha: f32,
    before: Rgb,
    with_alpha: bool,
    hex: Entity<TextInput>,
    on_change: OnColor,
}

/// Opens the picker next to something.
pub fn open_color_picker(
    place: Place,
    color: Rgb,
    with_alpha: bool,
    on_change: impl Fn(Rgb, Phase, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| ColorPicker::new(color, with_alpha, Rc::new(on_change), window, cx));
    popover("Choose a colour", place, view, window, cx);
}

impl ColorPicker {
    fn new(color: Rgb, with_alpha: bool, on_change: OnColor, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (hue, sat, val) = rgb_to_hsv([color[0], color[1], color[2]]);
        let hex = cx.new(|cx| TextInput::new("#ffffff", cx).mono().with_text(to_hex(color)));
        cx.subscribe_in(&hex, window, |p, _, e: &InputEvent, window, cx| {
            if let InputEvent::Submit(text) = e {
                let text = if text.starts_with('#') { text.clone() } else { format!("#{text}") };
                if let Some(c) = vv_core::value::parse_color(&text) {
                    p.set(c);
                    p.tell(Phase::Done, window, cx);
                }
                p.sync(cx);
            }
        })
        .detach();
        Self { focus: cx.focus_handle(), hue, sat, val, alpha: color[3], before: color, with_alpha, hex, on_change }
    }

    fn color(&self) -> Rgb {
        let [r, g, b] = hsv_to_rgb(self.hue, self.sat, self.val);
        [r, g, b, self.alpha]
    }

    fn set(&mut self, c: Rgb) {
        let (h, s, v) = rgb_to_hsv([c[0], c[1], c[2]]);
        // Grey has no hue, and black no saturation. Keep the old ones so that the knobs do not jump.
        if s > 0. && v > 0. {
            self.hue = h;
        }
        if v > 0. {
            self.sat = s;
        }
        self.val = v;
        self.alpha = if self.with_alpha { c[3] } else { 1. };
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let text = to_hex(self.color());
        self.hex.update(cx, |i, cx| i.set_text(text, cx));
        cx.notify();
    }

    fn tell(&mut self, phase: Phase, window: &mut Window, cx: &mut Context<Self>) {
        let color = self.color();
        let f = self.on_change.clone();
        window.defer(cx, move |window, cx| f(color, phase, window, cx));
        cx.notify();
    }

    fn follow(&self, id: &'static str, change: fn(&mut Self, (f32, f32)), cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let me = cx.entity();
        pointer_area(id, CursorStyle::Crosshair, move |track, window, cx| {
            me.update(cx, |p, cx| match track {
                Track::Down(at) => {
                    p.before = p.color();
                    change(p, at.unit());
                    p.tell(Phase::Live, window, cx);
                    p.sync(cx);
                }
                Track::Move(at) => {
                    change(p, at.unit());
                    p.tell(Phase::Live, window, cx);
                    p.sync(cx);
                }
                Track::Up(at) => {
                    change(p, at.unit());
                    p.tell(Phase::Done, window, cx);
                    p.sync(cx);
                }
                Track::Cancel => {
                    p.set(p.before);
                    p.tell(Phase::Cancel, window, cx);
                    p.sync(cx);
                }
            })
        })
    }
}

impl Focusable for ColorPicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The knob on a colour: 12 with a light ring, and a dark line round it so that it shows on any colour.
fn knob_dot(at: gpui::Point<Pixels>, color: Hsla, t: &Theme, window: &mut Window) {
    let dot = |d: f32| Bounds::centered_at(at, size(px(d), px(d)));
    window.paint_quad(fill(dot(14.), t.scrim).corner_radii(px(7.)));
    window.paint_quad(fill(dot(12.), t.on_full).corner_radii(px(6.)));
    window.paint_quad(fill(dot(8.), color).corner_radii(px(4.)));
}

/// The grey squares behind anything that can be see-through.
pub fn paint_checks(b: Bounds<Pixels>, cell: f32, window: &mut Window) {
    window.paint_quad(fill(b, crate::theme::hex(0x9a9aa0)));
    let (nx, ny) = ((f32::from(b.size.width) / cell).ceil() as i32, (f32::from(b.size.height) / cell).ceil() as i32);
    for y in 0..ny {
        for x in (y % 2..nx).step_by(2) {
            let at = Bounds::new(point(b.left() + px(x as f32 * cell), b.top() + px(y as f32 * cell)), size(px(cell), px(cell)));
            window.paint_quad(fill(at.intersect(&b), crate::theme::hex(0x6e6e74)));
        }
    }
}

impl Render for ColorPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let (hue, sat, val, alpha) = (self.hue, self.sat, self.val, self.alpha);
        let color = self.color();
        let solid = to_hsla([color[0], color[1], color[2], 1.]);
        let pure = {
            let [r, g, b] = hsv_to_rgb(hue, 1., 1.);
            to_hsla([r, g, b, 1.])
        };
        let clear = |mut c: Hsla| {
            c.a = 0.;
            c
        };
        let square = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                window.paint_quad(fill(b, linear_gradient(90., linear_color_stop(gpui::white(), 0.), linear_color_stop(pure, 1.))).corner_radii(R_BTN));
                window.paint_quad(
                    fill(b, linear_gradient(180., linear_color_stop(clear(gpui::black()), 0.), linear_color_stop(gpui::black(), 1.))).corner_radii(R_BTN),
                );
                knob_dot(point(b.left() + b.size.width * sat, b.top() + b.size.height * (1. - val)), solid, &t, window);
            },
        );
        let rainbow = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let part = b.size.width / 6.;
                for i in 0..6 {
                    let c = |n: usize| {
                        let [r, g, b] = hsv_to_rgb(n as f32 / 6., 1., 1.);
                        to_hsla([r, g, b, 1.])
                    };
                    let at = Bounds::new(point(b.left() + part * i as f32, b.top()), size(part + px(0.5), b.size.height));
                    let r = |on: bool| if on { px(5.) } else { px(0.) };
                    window.paint_quad(
                        fill(at, linear_gradient(90., linear_color_stop(c(i), 0.), linear_color_stop(c(i + 1), 1.))).corner_radii(gpui::Corners {
                            top_left: r(i == 0),
                            bottom_left: r(i == 0),
                            top_right: r(i == 5),
                            bottom_right: r(i == 5),
                        }),
                    );
                }
                knob_dot(point(b.left() + b.size.width * hue, b.center().y), pure, &t, window);
            },
        );
        let fade = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                paint_checks(b, 5., window);
                window.paint_quad(fill(b, linear_gradient(90., linear_color_stop(clear(solid), 0.), linear_color_stop(solid, 1.))));
                knob_dot(point(b.left() + b.size.width * alpha, b.center().y), solid, &t, window);
            },
        );
        let me = cx.entity();
        let s = *Sizes::get(cx);
        let dropper = cx.try_global::<Dropper>().map(|d| d.0.clone());
        // NEXT: the picture registers `set_dropper`, so that the dropper can take a colour from it.
        let drop = icon_button("dropper", "color-picker").tip("Take a colour from the picture");
        let drop = match dropper {
            Some(pick) => {
                let me = me.clone();
                drop.on_click(move |_, window, cx| {
                    let me = me.clone();
                    let take: Take = Rc::new(move |c, window, cx| {
                        me.update(cx, |p, cx| {
                            p.set(c);
                            p.tell(Phase::Done, window, cx);
                            p.sync(cx);
                        })
                    });
                    pick(take, window, cx);
                })
            }
            None => drop.off_because("The picture cannot give a colour yet"),
        };
        s.body
            .on(v())
            .track_focus(&self.focus)
            .w(px(236.))
            .p(px(12.))
            .gap(px(12.))
            .rounded(R_POP)
            .bg(t.pop)
            .shadow(t.shadow_pop.boxes())
            .text_color(t.text)
            .child(div().relative().h(px(150.)).child(square.size_full()).child(self.follow("square", |p, (x, y)| (p.sat, p.val) = (x, 1. - y), cx)))
            .child(div().relative().h(px(10.)).child(rainbow.size_full()).child(self.follow("hue", |p, (x, _)| p.hue = x.min(0.9999), cx)))
            .when(self.with_alpha, |d| {
                d.child(div().relative().h(px(10.)).child(fade.size_full()).child(self.follow("alpha", |p, (x, _)| p.alpha = (x * 100.).round() / 100., cx)))
            })
            .child(h().gap(px(8.)).child(div().flex_1().min_w_0().child(field(&self.hex).side())).when(self.with_alpha, |d| {
                let me = me.clone();
                d.child(number("opacity", (alpha * 100.) as f64).range(0., 100.).decimals(0).unit("%").width(px(56.)).on_change(move |v, phase, window, cx| {
                    me.update(cx, |p, cx| {
                        p.alpha = v as f32 / 100.;
                        p.tell(phase, window, cx);
                        p.sync(cx);
                    })
                }))
            })
            .child(drop))
    }
}

/// A colour as a square of 16 and its value as text. A click opens the popover.
#[derive(IntoElement)]
pub struct ColorField {
    id: ElementId,
    color: Rgb,
    alpha: bool,
    disabled: bool,
    why: Why,
    shown: Shown,
    on_change: OnColor,
}

pub fn color_field(id: impl Into<ElementId>, color: Rgb, on_change: impl Fn(Rgb, Phase, &mut Window, &mut App) + 'static) -> ColorField {
    ColorField { id: id.into(), color, alpha: true, disabled: false, why: None, shown: Shown::Rest, on_change: Rc::new(on_change) }
}

impl ColorField {
    /// Hides the opacity line, for colours that are always solid.
    pub fn solid(mut self) -> Self {
        self.alpha = false;
        self
    }

    /// Off without a word. Give the reason with [`ColorField::off`].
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

impl RenderOnce for ColorField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let place = window.use_keyed_state((self.id.clone(), "place"), cx, |_, _| Rc::new(std::cell::Cell::new(Bounds::default()))).read(cx).clone();
        let (focus, by_key) = key_focus(&self.id, window, cx);
        let (color, alpha, on_change, at, shown) = (self.color, self.alpha, self.on_change, place.clone(), self.shown);
        let el = s
            .body
            .number()
            .on(h())
            .id(self.id)
            .relative()
            .h(px(24.))
            .flex_1()
            .min_w_0()
            .px(px(6.))
            .gap(px(8.))
            .rounded(R_BTN)
            .text_color(t.text)
            .when(shown == Shown::Hover, |d| d.bg(t.raise))
            .when(shown == Shown::Pressed, |d| d.bg(t.hover))
            .child(
                div().flex_none().size(px(16.)).rounded(px(4.)).border(BW).border_color(t.line2).overflow_hidden().child(
                    canvas(
                        |_, _, _| {},
                        move |b, _, window, _| {
                            if color[3] < 1. {
                                window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| paint_checks(b, 4., window));
                            }
                            window.paint_quad(fill(b, to_hsla(color)).corner_radii(px(3.)));
                        },
                    )
                    .size_full(),
                ),
            )
            .child(div().flex_1().min_w_0().truncate().child(if color[3] > 0. { to_hex(color) } else { "None".into() }))
            .child(super::measure(place))
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)));
        if self.disabled {
            return super::switched_off(el, self.why, cx);
        }
        el.hover(|s| s.bg(t.raise))
            .active(|s| s.bg(t.hover))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
            .key_context(control_context())
            .track_focus(&focus)
            .on_click(move |e, window, cx| {
                if !presses(e) {
                    return;
                }
                let f = on_change.clone();
                open_color_picker(Place::Below(at.get()), color, alpha, move |c, p, window, cx| f(c, p, window, cx), window, cx);
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_go_there_and_back() {
        for c in [[1., 0., 0.], [0.2, 0.7, 0.4], [0.1, 0.1, 0.9], [0.5, 0.5, 0.5], [0., 0., 0.], [1., 1., 0.3]] {
            let (h, s, v) = rgb_to_hsv(c);
            let back = hsv_to_rgb(h, s, v);
            for i in 0..3 {
                assert!((c[i] - back[i]).abs() < 1e-4, "{c:?} {back:?}");
            }
        }
    }

    #[test]
    fn hex_keeps_the_opacity_only_when_it_matters() {
        assert_eq!(to_hex([1., 0.5, 0., 1.]), "#ff8000");
        assert_eq!(to_hex([1., 1., 1., 0.5]), "#ffffff80");
        assert_eq!(vv_core::value::parse_color(&to_hex([1., 0., 1., 0.])), Some([1., 0., 1., 0.]));
    }
}
