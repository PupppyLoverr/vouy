//! The level display at the right end of the bottom line, and the volume of the monitor behind it (`docs/design.md`,
//! 3.10).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{App, Bounds, Context, FocusHandle, Focusable, IntoElement, Pixels, Render, Window, canvas, div, fill, point, prelude::*, px, size};

use crate::commands;
use crate::state::transport;
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{
    Place, close_top, command_key, control_context, h, key_cap, key_focus, measure, meter_place, number, outline, panel_box, popover, presses, property_row, slider, tip,
    tip_delay, to_db, toggle, top_layer,
};

/// How long the highest peak stands.
const HOLD: Duration = Duration::from_secs(3);
/// How often the display looks at the player.
const EVERY: Duration = Duration::from_millis(33);
/// Sound above this is drawn in `peak`.
pub const LIMIT_DB: f32 = 0.;
/// Quieter than this is silence.
const SILENCE_DB: f32 = -60.;

/// The highest value of the last three seconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held(Option<(f32, Instant)>);

impl Held {
    pub fn feed(&mut self, db: f32, now: Instant) {
        if self.0.is_none_or(|(peak, since)| db >= peak || now.duration_since(since) >= HOLD) {
            self.0 = Some((db, now));
        }
    }

    pub fn get(&self) -> f32 {
        self.0.map_or(f32::NEG_INFINITY, |p| p.0)
    }
}

/// What the display shows of the two channels.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown {
    level: [f32; 2],
    peak: [Held; 2],
}

impl Shown {
    pub fn feed(&mut self, levels: [f32; 2], now: Instant) {
        for (i, level) in levels.into_iter().enumerate() {
            let db = to_db(level);
            // The bar jumps up at once and sinks, so that a short sound can be seen.
            self.level[i] = db.max(self.level[i] - 24. * EVERY.as_secs_f32());
            self.peak[i].feed(db, now);
        }
    }

    /// The number before the bars: the highest peak of both, or nothing while it is silent.
    pub fn words(&self) -> Option<String> {
        let db = self.peak[0].get().max(self.peak[1].get());
        (db > SILENCE_DB).then(|| format!("{} dB", signed(db)))
    }
}

/// "-7.4" with a real minus sign. Nothing is "-0.0".
pub fn signed(db: f32) -> String {
    let n = (db * 10.).round() / 10.;
    if n < 0. { format!("\u{2212}{:.1}", -n) } else { format!("{:.1}", n.abs()) }
}

pub struct Level {
    /// Nothing while nothing plays.
    shown: Option<Shown>,
    looking: bool,
    at: Rc<Cell<Bounds<Pixels>>>,
}

impl Level {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&transport(cx), |l: &mut Self, t, cx| {
            if t.read(cx).playing {
                l.look(cx);
            }
        })
        .detach();
        Self { shown: None, looking: false, at: Rc::default() }
    }

    /// Follows the sound until the film stops.
    fn look(&mut self, cx: &mut Context<Self>) {
        if self.looking {
            return;
        }
        self.looking = true;
        self.shown = Some(Shown { level: [-120.; 2], ..Default::default() });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let on = this.update(cx, |l, cx| {
                    let s = crate::state::app(cx).read(cx).session.clone();
                    l.looking = transport(cx).read(cx).playing;
                    match &mut l.shown {
                        Some(shown) if l.looking => shown.feed(s.player().levels().master, Instant::now()),
                        shown => *shown = None,
                    }
                    cx.notify();
                    l.looking
                });
                if !on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn open(at: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if top_layer(cx).is_some_and(|l| l.1.as_deref() == Some(NAME)) {
            _ = close_top(window, cx);
            return;
        }
        let view = cx.new(Volume::new);
        // It ends where the bars end, at the margin of the window.
        let at = Bounds::new(point(at.right() - px(WIDE), at.top()), at.size);
        popover(NAME, Place::Above(at), view, window, cx);
    }
}

const NAME: &str = "Monitor volume";
/// The width of its popover.
const WIDE: f32 = 260.;

fn bars(shown: Option<Shown>, t: Theme) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let tall = (b.size.height - px(2.)) / 2.;
            let wide = b.size.width;
            let limit = wide * meter_place(LIMIT_DB);
            for i in 0..2 {
                let top = b.top() + (tall + px(2.)) * i as f32;
                let mut part = |from: Pixels, to: Pixels, color| {
                    if to > from {
                        window.paint_quad(fill(Bounds::new(point(b.left() + from, top), size(to - from, tall)), color));
                    }
                };
                let Some(s) = shown else {
                    let thin = Bounds::new(point(b.left(), top + (tall / 2.).floor()), size(wide, px(1.)));
                    window.paint_quad(fill(thin, t.line2));
                    continue;
                };
                part(px(0.), wide, t.raise);
                let to = wide * meter_place(s.level[i]);
                part(px(0.), to.min(limit), t.wave[0]);
                part(limit, to, t.peak);
                let peak = s.peak[i].get();
                if peak > SILENCE_DB {
                    let at = (wide * meter_place(peak)).max(px(2.));
                    part(at - px(2.), at, if peak > LIMIT_DB { t.peak } else { t.text });
                }
            }
        },
    )
    .size_full()
}

impl Render for Level {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let words = self.shown.and_then(|l| l.words());
        let at = self.at.clone();
        let id = gpui::ElementId::from("level");
        let said = words.clone().map_or_else(|| "Level of what plays: silent".to_string(), |w| format!("Level of what plays: {w}"));
        let (focus, by_key) = key_focus(&id, window, cx);
        h().id(id)
            .relative()
            .h(s.h_btn)
            .gap(px(12.))
            .rounded(R_BTN)
            .track_focus(&focus)
            .key_context(control_context())
            .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
            .role(gpui::Role::Button)
            .aria_label(said)
            .tooltip(tip("Level of what plays. Click for the monitor volume.", None))
            .tooltip_show_delay(tip_delay(cx))
            .on_click(move |e, window, cx| {
                if presses(e) {
                    Self::open(at.get(), window, cx);
                }
            })
            .child(measure(self.at.clone()))
            // The number has a fixed room before the bars, so that they stand still at the edge of the window.
            .child(s.label.number().on(h()).flex_none().w(px(60.)).justify_end().text_color(t.dim).children(words))
            .child(div().flex_none().w(s.w_meter).h(s.h_meter * 2. + px(2.)).child(bars(self.shown, t)))
    }
}

/// The volume of what the person hears. It never changes the film.
struct Volume {
    focus: FocusHandle,
}

impl Volume {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&transport(cx), |_, _, cx| cx.notify()).detach();
        Self { focus: cx.focus_handle() }
    }
}

impl Focusable for Volume {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Volume {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let (volume, muted) = {
            let p = transport(cx).read(cx);
            (f64::from(p.volume * 100.).min(100.), p.muted)
        };
        let set = |v: f64, cx: &mut App| transport(cx).update(cx, |p, cx| p.set_volume((v / 100.) as f32, cx));
        panel_box(cx)
            .w(px(WIDE))
            .p(px(12.))
            .gap(px(8.))
            .child(
                property_row("volume-row", NAME).above().value(
                    h().w_full()
                        .gap(px(10.))
                        .child(div().flex_1().min_w_0().child(slider("volume", volume, 0., 100.).default(100.).on_change(move |v, _, _, cx| set(v, cx))))
                        .child(number("volume-number", volume).range(0., 100.).unit("%").default(100.).width(px(64.)).on_change(move |v, _, _, cx| set(v, cx))),
                ),
            )
            .child(
                property_row("mute", "Mute").value(
                    h().gap(px(10.))
                        .children(command_key("play.mute", cx).map(|k| key_cap(k, cx)))
                        .child(toggle("mute-switch", muted).label("Mute").on_change(|_, window, cx| commands::run("play.mute", window, cx))),
                ),
            )
            .child(s.label.on(div()).text_color(t.dim).child("Only what you hear. The film stays as it is."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_is_the_highest_peak_of_the_last_three_seconds() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut s = Shown { level: [-120.; 2], ..Default::default() };
        assert_eq!(s.words(), None, "silence has no number");
        s.feed([0.426_58, 0.2], at(0));
        assert_eq!(s.words().as_deref(), Some("\u{2212}7.4 dB"));
        s.feed([0.1, 0.1], at(2900));
        assert_eq!(s.words().as_deref(), Some("\u{2212}7.4 dB"), "it stands for three seconds");
        s.feed([0.1, 0.1], at(3100));
        assert_eq!(s.words().as_deref(), Some("\u{2212}20.0 dB"));
        s.feed([0., 0.], at(6300));
        assert_eq!(s.words(), None);
    }

    #[test]
    fn a_level_is_written_with_a_minus_sign() {
        assert_eq!(signed(-7.36), "\u{2212}7.4");
        assert_eq!(signed(-0.01), "0.0");
        assert_eq!(signed(1.25), "1.3");
    }
}
