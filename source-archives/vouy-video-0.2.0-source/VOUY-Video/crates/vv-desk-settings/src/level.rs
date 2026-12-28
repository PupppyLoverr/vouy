//! The level of what plays, for "Sound output" (6.12). With nothing playing it shows nothing.

use std::time::Duration;

use gpui::{Context, IntoElement, Render, Window, div, prelude::*, px};

use crate::state::{app, transport};
use crate::theme::Sizes;
use crate::ui::{PeakHold, meter};

const EVERY: Duration = Duration::from_millis(33);

#[derive(Default)]
pub struct Level {
    now: Option<PeakHold>,
}

impl Level {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&transport(cx), |l: &mut Self, _, cx| l.look(cx)).detach();
        let mut l = Self::default();
        l.look(cx);
        l
    }

    /// Follows the sound until the film stops.
    fn look(&mut self, cx: &mut Context<Self>) {
        if self.now.is_some() || !transport(cx).read(cx).playing {
            return;
        }
        self.now = Some(PeakHold::default());
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let on = this.update(cx, |l, cx| {
                    let on = transport(cx).read(cx).playing;
                    let levels = app(cx).read(cx).session.player().levels().master;
                    match &mut l.now {
                        Some(m) if on => _ = m.feed(levels, EVERY.as_secs_f32()),
                        now => *now = None,
                    }
                    cx.notify();
                    on
                });
                if !on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Render for Level {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = *Sizes::get(cx);
        let level = self.now.unwrap_or_default();
        div().w(px(200.)).h(s.h_meter * 2. + px(2.)).child(meter(level, cx).size_full())
    }
}
