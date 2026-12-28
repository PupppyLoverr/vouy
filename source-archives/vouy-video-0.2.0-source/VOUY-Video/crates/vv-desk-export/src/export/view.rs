//! The four columns side by side. Each has a heading, a body that scrolls and an end that stays in sight.

use std::sync::Arc;

use gpui::{AnyElement, App, Context, Div, IntoElement, KeyDownEvent, Pixels, Render, SharedString, Window, div, prelude::*, px, relative};
use vv_core::model::Sequence;

use super::checks::Facts;
use super::super::queue::line::parts_said;
use super::{Export, Kept, LAST, other};
use crate::hand::place;
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{button, h, on_control, scroll_area, typing, v};
use crate::prefs;

/// The share of the width that each column takes. The queue takes the rest.
const SHARES: [f32; 3] = [0.1775, 0.268, 0.295];
/// In a small window the names of the formats need more of it.
const SMALL_SHARES: [f32; 3] = [0.193, 0.268, 0.285];

/// Height of a heading.
fn heading(s: &Sizes) -> Pixels {
    if s.small { px(22.) } else { px(28.) }
}

/// The air under the columns.
fn air(s: &Sizes) -> Pixels {
    if s.small { px(8.) } else { px(14.) }
}

const OVER_FOOT: Pixels = px(6.);
const IN_FOOT: Pixels = px(6.);

/// What the end of a column takes, as the line that counts with the buttons under it does.
fn foot(s: &Sizes) -> Pixels {
    OVER_FOOT + s.label.line + IN_FOOT + s.h_btn
}

/// What is left of the height of the tool for the part that scrolls.
#[cfg(test)]
fn body(tool: Pixels, s: &Sizes) -> Pixels {
    tool - heading(s) - foot(s) - air(s)
}

pub(crate) fn title(name: &'static str, fact: String, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.label.on(h()).flex_none().h(heading(s)).gap(px(8.)).child(s.body.medium().on(div()).flex_1().truncate().text_color(t.text).child(name)).child(div().flex_none().text_color(t.faint).child(SharedString::from(fact)))
}

/// What a press of Enter does while no field and no control has the keyboard: `Some(true)` exports now.
fn enter(e: &KeyDownEvent) -> Option<bool> {
    let m = &e.keystroke.modifiers;
    (e.keystroke.key == "enter" && !e.is_held && !m.control && !m.alt && !m.platform).then_some(!m.shift)
}

impl Export {
    fn column(&self, at: usize, head: Div, body: AnyElement, end: AnyElement, cx: &App) -> Div {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        // The rows of the first and third column have a surface that reaches 8 past their text.
        let rows = if at == 1 { px(0.) } else { px(8.) };
        let pad = s.margin;
        v().flex_none()
            .w(relative(if s.small { SMALL_SHARES } else { SHARES }[at]))
            .h_full()
            .min_h_0()
            .border_r_1()
            .border_color(t.line)
            .child(head.mx(pad))
            .child(div().flex_1().min_h_0().mt(px(-4.)).child(scroll_area(["format", "file", "checked"][at]).track(&self.scrolls[at]).on(t.bg).child(div().px(pad - rows).py(px(4.)).child(body))))
            .child(h().flex_none().px(pad).pt(OVER_FOOT).when(at != 1, |d| d.h(if at == 2 { foot(&s) } else { OVER_FOOT + s.h_btn })).child(end))
    }

    fn format_foot(&self, cx: &Context<Self>) -> AnyElement {
        button("all", if self.all { "Back to the short list" } else { "All formats and your own" })
            .ghost()
            .wide()
            .align_start()
            .on_click(cx.listener(|e, _, _, cx| {
                e.all = !e.all;
                e.scrolls[0] = Default::default();
                cx.notify();
            }))
            .map(|b| div().flex_1().mx(px(-12.)).child(b))
            .into_any_element()
    }

    fn file_foot(&self, q: &Sequence, cx: &Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let more = button("more", if self.more { "Less" } else { "More" }).ghost().off(self.other.then(|| "A timeline has no more settings".into())).on_click(cx.listener(|e, _, _, cx| {
            e.more = !e.more;
            e.scrolls[1] = Default::default();
            cx.notify();
        }));
        let guess = if self.other { "Written at once".into() } else { self.guess(q, cx) };
        h().w_full().gap(px(8.)).child(s.label.on(div()).flex_1().min_w_0().line_clamp(2).text_color(t.dim).child(guess)).child(div().mr(px(-12.)).child(more)).into_any_element()
    }

    /// The line that counts and the two buttons are one block, so that none of them is ever cut.
    fn last(&self, facts: &Facts, why: Option<String>, cx: &Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let look = !self.other && self.checks.to_look_at(facts, self.loudness) > 0;
        let sum = why.clone().unwrap_or_else(|| {
            let kept = self.ahead.found.as_ref().and_then(|p| parts_said(p, false));
            match self.other {
                true => self.other_sum(),
                false => kept.map_or(String::new(), |k| format!("{k}. ")) + &self.checks.sum(facts, self.loudness),
            }
        });
        let why: Option<SharedString> = why.map(Into::into);
        let queue = why.clone().or_else(|| self.other.then(|| other::NO_QUEUE.into()));
        let export = button("export", if self.other { "Write it now" } else if look { "Export anyway" } else { "Export now" }).primary().off(why).on_click(cx.listener(|e, _, _, cx| e.export(true, cx)));
        let export = if s.small { export.tip("Enter") } else { export.key("Enter") };
        v().w_full()
            .gap(IN_FOOT)
            .child(s.label.on(div()).w_full().truncate().text_color(if look { t.text } else { t.dim }).child(sum))
            .child(h().gap(px(8.)).child(export).child(button("queue", "Add to the queue").tip("Add to the queue, Shift Enter").off(queue).on_click(cx.listener(|e, _, _, cx| e.export(false, cx)))))
            .into_any_element()
    }
}

impl Render for Export {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let project = app(cx).read(cx).project.clone();
        let q: Arc<Sequence> = app(cx).read(cx).sequence().clone();
        if self.checks.stale && !self.checks.running && !self.other {
            self.check(cx);
        }
        if !self.other && q.duration() > 0 {
            self.look_ahead(&q, cx);
        }
        if self.other {
            self.preview_timeline(&project, cx);
        }
        // Words has the same choice for the captions.
        if let Some(k) = prefs::get(cx).note::<Kept>(LAST) {
            (self.burn, self.caption_files) = (k.burn, k.caption_files);
        }
        if self.formats.is_empty() {
            self.formats = Kept::default().formats;
        }
        self.at = self.at.min(self.formats.len() - 1);
        let f = self.formats[self.at].clone();
        let why = if self.other { (q.duration() == 0).then(|| "Add clips first".to_string()) } else { super::trouble(&self.plan(cx), &self.formats, &q) };
        let facts = Facts::of(&q, project.media.len());

        let list = if self.all { self.all_formats(&q, window, cx) } else { self.formats_part(&q, window, cx) };
        let formats = self.column(0, title("Format", String::new(), cx), list, self.format_foot(cx), cx);
        let body = match (self.other, self.more) {
            (true, _) => self.other_file(cx),
            (_, true) => self.more_part(&f, &q, cx),
            _ => self.file_part(&f, &q, cx),
        };
        let head = title("File", if self.more { "everything else".into() } else { String::new() }, cx);
        let file = self.column(1, head, body, self.file_foot(&q, cx), cx);
        let (name, when, body) = match self.other {
            true => ("In the other program", String::new(), self.other_checks(cx)),
            false => ("Checked before writing", self.checks.when(), self.checks_part(&facts, window, cx)),
        };
        let body = if self.other { div().px(px(8.)).child(body).into_any_element() } else { body };
        let checked = self.column(2, title(name, when, cx), body, self.last(&facts, why, cx), cx);
        h().id("export-tool")
            .size_full()
            .items_stretch()
            .pb(air(&s))
            .text_color(t.text)
            .track_focus(&self.focus)
            .key_context(place::TOOL)
            .on_key_down(cx.listener(|e, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" && on_control(window) {
                    cx.stop_propagation();
                    window.focus(&e.focus, cx);
                } else if let Some(now) = enter(ev).filter(|_| !typing(window) && !on_control(window) && !e.queue.read(cx).has_keys(window)) {
                    cx.stop_propagation();
                    e.export(now, cx);
                }
            }))
            .child(formats)
            .child(file)
            .child(checked)
            .child(div().flex_1().min_w_0().h_full().child(self.queue.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{FrameState, regions};

    /// The end of a column does not give way, so it is in sight wherever the part above it still has room.
    #[test]
    fn the_line_that_counts_and_all_formats_stay_in_sight_in_the_least_window() {
        for (w, tall) in [(1024., 640.), (1280., 800.), (1366., 768.), (1680., 1050.)] {
            for shape in [16. / 9., 2.39, 1., 9. / 16.] {
                let r = regions(w, tall, shape, &FrameState::default());
                let s = if r.small { Sizes::SMALL } else { Sizes::NORMAL };
                let head = if r.small { 34. } else { 40. };
                let left = body(px(r.timeline.h - head), &s);
                assert!(left >= s.h_row * 3., "{w} x {tall}, {shape}: {left:?} for the rows");
                let end = r.timeline.y + r.timeline.h - f32::from(air(&s));
                assert!(end <= r.bottom.y, "{w} x {tall}, {shape}: the buttons end at {end}");
            }
        }
    }
}
