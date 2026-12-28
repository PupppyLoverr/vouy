//! The small picture of where an AI edits, in the lower right corner of the picture (7.5).

use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, SharedString, Window, canvas, div, prelude::*, px};
use vv_core::Id;
use vv_core::model::Sequence;
use vv_engine::render::Options;

use crate::ai_state::{self, AiView};
use crate::monitor::Monitor;
use crate::state::{app, transport};
use crate::theme::{R_SEL, Sizes, Theme};
use crate::ui::{h, icon_button, paint_picture, to_image, v};

/// Where an AI edits, for the small picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// The hand-over it belongs to.
    pub part: Id,
    pub words: SharedString,
    pub frame: i64,
    clip: Option<Id>,
}

/// The first AI that is editing.
fn spot(view: &AiView) -> Option<Spot> {
    let a = view.agents.iter().find(|a| a.moving())?;
    let now = a.now.as_ref()?;
    Some(Spot { part: a.id, words: format!("{}, now: {}", a.name, now.label).into(), frame: now.frame, clip: now.clip })
}

/// Whether the person sees that place already: the clip it edits is under the playhead.
fn is_seen(spot: &Spot, playhead: i64, s: &Sequence) -> bool {
    let clip = spot.clip.and_then(|id| s.find_clip(id)).map(|(_, c)| c);
    clip.map_or(playhead == spot.frame, |c| c.contains(playhead))
}

/// How many times wider than the small picture the room must be.
const LEAST_ROOM: f32 = 2.4;

#[derive(Default)]
pub struct Inset {
    spot: Option<Spot>,
    /// The hand-over whose small picture the person closed. The next one shows it again.
    closed: Option<Id>,
    image: Option<Arc<RenderImage>>,
    shown: Option<(i64, Arc<Sequence>)>,
    busy: bool,
}

impl Monitor {
    /// The small picture, when there is an AI to follow. It is drawn anew when the AI went on or the film changed.
    pub(crate) fn inset(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        // While the film plays the place is asked for only when the film changes, not for every picture.
        let playing = transport(cx).read(cx).playing;
        if !playing || std::mem::take(&mut self.film_changed) {
            self.film_changed = false;
            self.inset.spot = spot(&ai_state::current(cx));
        }
        let state = app(cx);
        let s = state.read(cx);
        let playhead = transport(cx).read(cx).frame;
        let there = self.inset.spot.clone().filter(|x| !s.cinema && self.inset.closed != Some(x.part) && !is_seen(x, playhead, s.sequence()));
        let Some(there) = there else {
            if self.inset.spot.is_none()
                && let Some(old) = self.inset.image.take()
            {
                window.drop_image(old).ok();
                self.inset.shown = None;
            }
            return None;
        };
        let set = &s.sequence().settings;
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        // Beside the whole film the picture is small itself, and the map shows the place.
        let wide = f32::from(z.w_inset);
        if f32::from(self.bounds.get().size.width) < wide * LEAST_ROOM {
            return None;
        }
        let tall = (wide * set.height as f32 / set.width.max(1) as f32).min(wide);
        let fresh = self.inset.shown.as_ref().is_some_and(|(f, film)| *f == there.frame && Arc::ptr_eq(film, s.sequence()));
        if !fresh && !self.inset.busy {
            self.inset.busy = true;
            let (session, film, key) = (s.session.clone(), s.project.clone(), (there.frame, s.sequence().clone()));
            let scale = (wide * window.scale_factor() / set.width.max(1) as f32).clamp(0.02, 1.);
            cx.spawn_in(window, async move |this, cx| {
                let frame = key.0;
                let options = Options { scale, draft: true, transparent: false, sdr_preview: true };
                let image = cx.background_executor().spawn(async move { to_image(&session.render_project(&film, film.active_sequence, frame, options)) }).await;
                this.update_in(cx, |m, window, cx| {
                    m.inset.busy = false;
                    if let Some(old) = std::mem::replace(&mut m.inset.image, image) {
                        window.drop_image(old).ok();
                    }
                    m.inset.shown = Some(key);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let image = self.inset.image.clone();
        // The corner of the picture, or of its room when the picture is larger.
        let (x, y, w, h_) = self.stage(cx).rect();
        let room = self.bounds.get().size;
        let (right, low) = ((f32::from(room.width) - x - w).max(0.), (f32::from(room.height) - y - h_).max(0.));
        let (part, frame) = (there.part, there.frame);
        Some(
            v().id("ai-place")
                .absolute()
                .right(px(right + 12.))
                .bottom(px(low + 12.))
                .w(px(wide))
                .rounded(R_SEL)
                .overflow_hidden()
                .bg(t.black)
                .shadow(t.shadow_float.boxes())
                .occlude()
                .child(div().w_full().h(px(tall)).when_some(image, |d, i| d.child(canvas(|_, _, _| {}, move |b, _, w, _| paint_picture(&i, b, false, px(0.), w)).size_full())))
                .child(
                    z.label
                        .on(h())
                        .h(z.h_note + px(4.))
                        .pl(px(8.))
                        .pr(px(2.))
                        .text_color(t.on_scrim)
                        .child(div().flex_1().min_w_0().truncate().child(there.words))
                        .child(icon_button("close-ai-place", "x").color(t.on_scrim).tip("Close until the next hand-over").on_click(cx.listener(move |m, _, _, cx| {
                            m.inset.closed = Some(part);
                            cx.notify();
                        }))),
                )
                .tooltip(crate::ui::tip("Go there", None))
                .on_click(move |_, _, cx| {
                    transport(cx).update(cx, |t, cx| t.seek(frame, cx));
                    crate::asks::timeline::reveal_playhead(cx);
                })
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_state::fixture_in;

    #[test]
    fn the_small_picture_follows_an_ai_that_edits() {
        let mut film = Sequence::clone(vv_core::Project::new("Film").active());
        assert_eq!(spot(&AiView::default()), None);
        // The fixtures belong to one film. In another one nobody edits.
        assert_eq!(spot(&fixture_in("edits", &film).unwrap_or_default()), None);
        let track = film.tracks.iter_mut().find(|t| t.kind == vv_core::model::TrackKind::Video).unwrap();
        let clip = vv_core::model::Clip::new(77, "Walkers, far", vv_core::model::Content::Null, 100, 50);
        Arc::make_mut(track).clips.push(Arc::new(clip));
        let place = Spot { part: 1, words: "".into(), frame: 120, clip: Some(77) };
        assert!(is_seen(&place, 101, &film) && is_seen(&place, 149, &film), "any frame of the clip it edits");
        assert!(!is_seen(&place, 99, &film) && !is_seen(&place, 150, &film));
        let free = Spot { clip: None, ..place };
        assert!(is_seen(&free, 120, &film) && !is_seen(&free, 121, &film));
    }
}
