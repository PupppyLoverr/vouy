//! A name that is typed where it stands: the name of a track in the head column, or that of a clip on its lane.

use gpui::{AnyElement, App, Context, Entity, Focusable, Subscription, Window, div, prelude::*, px};
use vv_core::edit::{ClipPatch, TrackPatch};
use vv_core::{Command, Id};

use super::{Timeline, heads, menus};
use crate::state::app;
use crate::theme::{BW_FOCUS, R_SEL, Sizes, Theme};
use crate::ui::{InputEvent, TextInput};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Track(Id),
    Clip(Id),
}

pub struct Naming {
    what: What,
    input: Entity<TextInput>,
    _subs: [Subscription; 2],
}

/// The least and the greatest width of the field over a clip.
const WIDTH: (f32, f32) = (120., 260.);

impl Timeline {
    /// Where the field for a name goes: left, top and width in the timeline.
    fn place(&self, what: What, cx: &App) -> Option<(f32, f32, f32)> {
        let z = Sizes::get(cx);
        let l = self.lanes.read(cx);
        let (margin, head, ruler) = (f32::from(z.margin), f32::from(z.w_head), f32::from(z.h_ruler));
        let tall = f32::from(z.h_t_open);
        let seen = |lane: &super::stack::Lane, band: (f32, f32)| {
            let y = lane.top + band.0 + (band.1 - tall) / 2. - l.view.y;
            (y > -tall / 2. && y + tall / 2. < l.view.height).then_some(ruler + y.max(0.))
        };
        match what {
            What::Track(id) => {
                let lane = l.stack.lanes.iter().find(|r| r.row.track() == Some(id))?;
                Some((margin + 9., seen(lane, (0., lane.height))?, head - 13.))
            }
            What::Clip(id) => {
                let (track, c) = l.film.sequence.find_clip(id)?;
                let lane = l.stack.of_track(track.id, &l.film.groups)?;
                let (a, b) = (l.view.at(c.start as f64).max(0.), l.view.at(c.end() as f64).min(l.view.width));
                if b <= a {
                    return None;
                }
                let name = f32::from(z.h_t_name);
                let band = if super::geometry::is_large_picture(lane) { (lane.height - name, name) } else { (0., lane.height) };
                let wide = (b - a).clamp(WIDTH.0, WIDTH.1);
                Some((margin + head + a.min(l.view.width - wide), seen(lane, band)?, wide))
            }
        }
    }

    pub(super) fn name(&mut self, what: What, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.place(what, cx).is_none() {
            return false;
        }
        let s = app(cx).read(cx);
        let now = match what {
            What::Track(id) => s.sequence().track(id).map(|t| t.name.clone()),
            // The name of a title or a caption is its words, and those are typed in the right side.
            What::Clip(id) if menus::has_words(id, cx) => {
                menus::edit_words(id, window, cx);
                return true;
            }
            What::Clip(id) => s.sequence().find_clip(id).map(|(_, c)| crate::names::clip_name(&s.project, c)),
        };
        let Some(now) = now else { return false };
        let input = cx.new(|cx| TextInput::new("Name", cx).with_text(now));
        let events = cx.subscribe_in(&input, window, |s, _, e: &InputEvent, _, cx| match e {
            InputEvent::Submit(_) => s.named(true, cx),
            InputEvent::Cancel => s.named(false, cx),
            _ => {}
        });
        let focus = input.read(cx).focus_handle(cx);
        // A click elsewhere keeps what was typed, as in every field of the window.
        let left = cx.on_blur(&focus, window, |s, _, cx| s.named(true, cx));
        input.update(cx, |i, cx| i.focus_all(window, cx));
        self.naming = Some(Naming { what, input, _subs: [events, left] });
        cx.notify();
        true
    }

    fn named(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(n) = self.naming.take() else { return };
        cx.notify();
        let text = n.input.read(cx).text().trim().to_string();
        if !keep || text.is_empty() {
            return;
        }
        // The field is told to go while it speaks, so the film changes after that.
        cx.defer(move |cx| match n.what {
            What::Track(id) => {
                if app(cx).read(cx).sequence().track(id).is_some_and(|t| t.name != text) {
                    heads::patch(id, "Rename track", TrackPatch { name: Some(text), ..Default::default() }, cx);
                }
            }
            What::Clip(id) => {
                if app(cx).read(cx).sequence().find_clip(id).is_some_and(|(_, c)| c.name != text) {
                    let patch = ClipPatch { name: Some(text), ..Default::default() };
                    app(cx).update(cx, |s, cx| _ = s.edit_all("Rename clip", vec![Command::UpdateClips { ids: vec![id], patch: Box::new(patch) }], cx));
                }
            }
        });
    }

    /// The field, while a name is typed.
    pub(super) fn field(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let n = self.naming.as_ref()?;
        let (t, z) = (Theme::get(cx), Sizes::get(cx));
        let (x, y, wide) = self.place(n.what, cx)?;
        let field = z.label.on(div()).absolute().left(px(x)).top(px(y)).w(px(wide)).h(z.h_t_open).flex().items_center();
        let field = field.occlude().px(px(7.)).rounded(R_SEL).bg(t.raise).text_color(t.text).border(BW_FOCUS).border_color(t.focus);
        Some(field.child(div().flex_1().min_w_0().child(n.input.clone())).into_any_element())
    }
}
