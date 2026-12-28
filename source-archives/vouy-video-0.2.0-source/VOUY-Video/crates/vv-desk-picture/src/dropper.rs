//! Taking a colour from the picture: the dropper of every colour field (4.17).

use std::rc::Rc;

use gpui::{App, Context, CursorStyle, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, canvas, div, point, prelude::*, px};

use crate::monitor::{Monitor, with};
use crate::state::app;
use crate::theme::{BW, R_CLIP, Theme};
use crate::ui::{Rgb, to_hex, to_hsla};

type Take = Rc<dyn Fn(Rgb, &mut Window, &mut App)>;

pub struct Dropper {
    take: Take,
    /// The colour under the pointer and where the pointer is, in this view.
    under: Option<(Rgb, Point<Pixels>)>,
    /// The press that took a colour. Its release belongs to it too.
    taken: bool,
}

pub(crate) fn register(cx: &mut App) {
    crate::ui::set_dropper(
        |take, _, cx| {
            with(cx, |m, cx| {
                m.dropper = Some(Dropper { take, under: None, taken: false });
                cx.notify();
            })
        },
        cx,
    );
    cx.intercept_keystrokes(|e, _, cx| {
        let mut had = false;
        if e.keystroke.key == "escape" {
            with(cx, |m, cx| had = m.end_dropper(cx));
        }
        if had {
            cx.stop_propagation();
        }
    })
    .detach();
}

impl Monitor {
    /// The colour of the shown picture at a place of this view, or nothing beside the picture.
    fn colour_at(&self, at: Point<Pixels>, cx: &App) -> Option<Rgb> {
        let b = self.bounds.get();
        let (x, y, w, h) = self.stage(cx).rect();
        let u = (f32::from(at.x - b.left()) - x) / w;
        let v = (f32::from(at.y - b.top()) - y) / h;
        if !b.contains(&at) || !(0.0..1.).contains(&u) || !(0.0..1.).contains(&v) {
            return None;
        }
        let (_, f) = app(cx).read(cx).session.player().picture()?;
        // Three by three pixels, so that a single noisy one does not decide.
        let (px, py) = ((u * f.width() as f32) as i64, (v * f.height() as f32) as i64);
        let mut sum = [0.; 3];
        for (dx, dy) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
            let c = f.clamped(px + dx, py + dy);
            (0..3).for_each(|k| sum[k] += c[k].clamp(0., 1.) / 9.);
        }
        Some([sum[0], sum[1], sum[2], 1.])
    }

    /// Follows the pointer until a colour is taken. It hears the mouse before the open colour field does, which would
    /// otherwise close.
    pub(crate) fn drop_layer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let d = self.dropper.as_ref()?;
        let me = cx.entity();
        let t = *Theme::get(cx);
        let listen = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.set_window_cursor_style(CursorStyle::Crosshair);
                let m = me.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        m.update(cx, |m, cx| {
                            let under = m.colour_at(e.position, cx).map(|c| (c, e.position - m.bounds.get().origin));
                            if let Some(d) = &mut m.dropper {
                                d.under = under;
                                cx.notify();
                            }
                        });
                    }
                });
                let m = me.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let found = m.read(cx).colour_at(e.position, cx).filter(|_| e.button == MouseButton::Left);
                    let take = m.update(cx, |m, cx| {
                        cx.notify();
                        match (&mut m.dropper, found) {
                            (Some(d), Some(_)) => {
                                d.taken = true;
                                Some(d.take.clone())
                            }
                            // A press beside the picture gives the dropper up and does what it does.
                            _ => {
                                m.dropper = None;
                                None
                            }
                        }
                    });
                    if let (Some(take), Some(c)) = (take, found) {
                        cx.stop_propagation();
                        take(c, window, cx);
                    }
                });
                let m = me.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && m.read(cx).dropper.as_ref().is_some_and(|d| d.taken) {
                        cx.stop_propagation();
                        m.update(cx, |m, cx| {
                            m.dropper = None;
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let near = d.under.map(|(c, at)| {
            let swatch = div().flex_none().size(px(14.)).rounded(R_CLIP).bg(to_hsla(c)).border(BW).border_color(t.on_scrim.opacity(0.6));
            let at = at + point(px(14.), px(14.));
            crate::monitor::label(to_hex(c), cx).absolute().left(at.x).top(at.y).flex_row_reverse().gap(px(6.)).child(swatch)
        });
        Some(div().absolute().inset_0().child(listen).children(near))
    }

    /// Esc gives the dropper up. False when there is none.
    pub(crate) fn end_dropper(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.dropper.take().is_some();
        if had {
            cx.notify();
        }
        had
    }
}
