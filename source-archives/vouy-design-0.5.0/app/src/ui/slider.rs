use std::cell::Cell;
use std::ops::RangeInclusive;
use std::rc::Rc;

use gpui::{Bounds, Context, ElementId, MouseButton, MouseDownEvent, Pixels, Stateful, canvas, div, prelude::*, px, relative};

use crate::theme::Theme;
use crate::ui::Step;
use crate::workspace::Workspace;

const KNOB: f32 = 12.;

/// A value on a line. `set` is called for every move and should change the document through `Editor::preview`
/// or a helper that does, such as `Workspace::write`; the whole drag is then one undo step.
/// The value lands on whole steps of `step`; with 0 it moves freely.
/// A range on both sides of zero fills from the middle, and a double click gives zero.
pub fn slider(
    id: impl Into<ElementId>,
    value: Option<f32>,
    range: RangeInclusive<f32>,
    step: f32,
    set: impl Fn(&mut Workspace, f32, &mut Context<Workspace>) + 'static,
    cx: &mut Context<Workspace>,
) -> Stateful<gpui::Div> {
    let t = Theme::get(cx);
    let (low, high) = (*range.start(), *range.end());
    let part = value.map_or(0., |v| ((v - low) / (high - low).max(1e-6)).clamp(0., 1.));
    let origin = if low < 0. && high > 0. { -low / (high - low) } else { 0. };
    let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let measured = area.clone();
    let set = Rc::new(move |this: &mut Workspace, area: Bounds<Pixels>, x: Pixels, cx: &mut Context<Workspace>| {
        let room = (f32::from(area.size.width) - KNOB).max(1.);
        let part = ((f32::from(x - area.left()) - KNOB / 2.) / room).clamp(0., 1.);
        let v = low + part * (high - low);
        set(this, if step > 0. { ((v / step).round() * step).clamp(low, high) } else { v }, cx);
    });
    let inset = |d: gpui::Div| d.absolute().left(px(KNOB / 2.)).right(px(KNOB / 2.));
    let id = id.into();
    let name = id.to_string();
    div()
        .id(id)
        .debug_selector(|| name)
        .relative()
        .flex_1()
        .min_w(px(40.))
        .h(px(20.))
        .cursor_pointer()
        .child(canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {}).absolute().size_full())
        .child(div().absolute().left_0().right_0().top(px(8.)).h(px(4.)).rounded_full().bg(t.line_strong))
        .when(origin == 0., |d| {
            d.child(inset(div()).top(px(8.)).h(px(4.)).child(div().ml(px(-KNOB / 2.)).h_full().w(relative(part)).rounded_full().bg(t.muted)))
        })
        .when(origin > 0., |d| {
            let (from, to) = (origin.min(part), origin.max(part));
            d.child(inset(div()).top(px(8.)).h(px(4.)).child(div().absolute().left(relative(from)).w(relative(to - from)).h_full().bg(t.muted)))
                .child(inset(div()).top(px(7.)).h(px(6.)).child(div().absolute().left(relative(origin)).ml(px(-0.75)).w(px(1.5)).h_full().bg(t.muted)))
        })
        .when(value.is_some(), |d| {
            d.child(inset(div()).top(px(4.)).h(px(KNOB)).child(
                div().absolute().left(relative(part)).ml(px(-KNOB / 2.)).size(px(KNOB)).rounded_full().bg(t.accent).border_2().border_color(if t.dark {
                    t.panel
                } else {
                    t.on_accent
                }),
            ))
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.settle(cx);
                let area = area.get();
                if origin > 0. && e.click_count == 2 {
                    set(this, area, area.left() + px(KNOB / 2.) + (area.size.width - px(KNOB)) * origin, cx);
                    this.ed.commit_live();
                    return;
                }
                set(this, area, e.position.x, cx);
                let set = set.clone();
                this.pull(e.position, move |this, pull, step, cx| {
                    if step == Step::Move {
                        set(this, area, pull.at.x, cx);
                    }
                });
            }),
        )
}
