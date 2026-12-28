//! The time row under the picture: the only clock and the only play buttons of the window (3.7).

use gpui::{Context, Div, Entity, Focusable, IntoElement, SharedString, Window, div, prelude::*, px};
use vv_core::Rate;

use crate::commands;
use crate::monitor::Monitor;
use crate::state::{app, transport};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{InputEvent, Place, TextInput, button, h, icon_button, key_focus, open_menu, outline, presses, tip, tip_delay, typed_timecode};
use crate::{lines, registry, ui};

/// Under this width the play buttons stand right after the timecode.
const NARROW: f32 = 480.;
/// Under this width the length is left out.
const NARROWEST: f32 = 400.;
/// From this width on a switch shows its key.
const ROOMY: f32 = 760.;
/// "Fit" and the button of the full screen.
const RIGHT: f32 = 90.;
/// Switches a tool may add.
const SWITCHES: usize = 2;

/// The timecode while it is open for typing.
pub struct Typing {
    input: Entity<TextInput>,
    /// Where the playhead stood, which Esc gives back.
    first: i64,
    now: i64,
    /// The text that stands for `now`. While it is untouched there is nothing typed.
    shown: String,
    wrong: bool,
}

/// Whether the play buttons stand right after the timecode, and whether the length of the film has room, for a row of this
/// width and the widths of a timecode, the length and the play buttons.
fn arrange(wide: f32, time: f32, length: f32, play: f32) -> (bool, bool) {
    // Before the first layout the width is not known. Nothing is left out then, so that nothing jumps in.
    if wide <= 1. {
        return (false, true);
    }
    let (narrow, gap) = (wide < NARROW, 12.);
    let room = if narrow { wide - play - 2. * gap - RIGHT } else { (wide - play) / 2. - gap };
    (narrow, wide >= NARROWEST && time + gap + length <= room)
}

/// What a typed time means: a frame of the film, brought to its last one when it lies behind it. `None` for a text that is
/// no time. "+10" and "-6" are frames from here, "1:00" is a minute, "1.5" is a time in seconds.
pub fn typed(text: &str, now: i64, rate: Rate, length: i64) -> Option<i64> {
    typed_timecode(text, now, rate, length).map(|f| f.clamp(0, (length - 1).max(0)))
}

/// What is said while the text in the field is no time.
const WRONG: &str = "Type a time such as 1:00, 00:12:42:09, +10 or 1.5s";

/// The part of the full size, as the button "Fit" writes it.
fn zoom_name(zoom: Option<f32>, dense: f32) -> String {
    zoom.map_or_else(|| "Fit".into(), |z| format!("{} %", (z * dense * 100.).round()))
}

impl Monitor {
    pub(crate) fn start_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rate = app(cx).read(cx).sequence().settings.rate;
        let first = transport(cx).read(cx).frame;
        let shown = rate.timecode(first);
        let size = Sizes::get(cx).time.size;
        let input = cx.new(|cx| {
            let mut i = TextInput::new("", cx).with_text(shown.clone()).mono();
            i.set_size(size);
            i
        });
        cx.subscribe_in(&input, window, |m, _, e: &InputEvent, window, cx| match e {
            InputEvent::Submit(_) => m.go(window, cx),
            InputEvent::Cancel => {
                if let Some(t) = m.typing.as_ref().filter(|t| t.now != t.first) {
                    let first = t.first;
                    transport(cx).update(cx, |p, cx| p.seek(first, cx));
                }
                m.stop_typing(window, cx);
            }
            InputEvent::Changed => {
                if let Some(t) = &mut m.typing {
                    t.wrong = false;
                }
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |i, cx| i.focus_over(window, cx));
        // A click elsewhere gives the text up: that click may move the playhead itself.
        cx.on_focus_out(&input.focus_handle(cx), window, |m, _, _, cx| {
            m.typing = None;
            cx.notify();
        })
        .detach();
        self.typing = Some(Typing { input, first, now: first, shown, wrong: false });
        cx.notify();
    }

    fn stop_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.typing = None;
        window.blur(cx);
        cx.notify();
    }

    /// The frame that the open field stands for now, or nothing when its text is no time.
    fn read_typed(&self, cx: &Context<Self>) -> Option<i64> {
        let t = self.typing.as_ref()?;
        let s = app(cx).read(cx).sequence();
        let text = t.input.read(cx).text();
        if text.trim() == t.shown { Some(t.now) } else { typed(text, t.now, s.settings.rate, s.duration()) }
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.read_typed(cx) {
            Some(to) => {
                transport(cx).update(cx, |p, cx| p.seek(to, cx));
                crate::asks::timeline::reveal_playhead(cx);
                self.stop_typing(window, cx);
            }
            None => {
                if let Some(t) = &mut self.typing {
                    t.wrong = true;
                }
                cx.notify();
            }
        }
    }

    /// Up and Down, in the open field and on the closed one: a frame, with Shift ten.
    fn step_time(&mut self, by: i64, window: &mut Window, cx: &mut Context<Self>) {
        let (rate, length) = {
            let s = app(cx).read(cx).sequence();
            (s.settings.rate, s.duration())
        };
        let from = self.read_typed(cx).unwrap_or(transport(cx).read(cx).frame);
        let to = (from + by).clamp(0, (length - 1).max(0));
        if let Some(t) = &mut self.typing {
            (t.now, t.shown, t.wrong) = (to, rate.timecode(to), false);
            let text = SharedString::from(t.shown.clone());
            t.input.clone().update(cx, |i, cx| {
                i.set_text(text, cx);
                i.focus_over(window, cx);
            });
        }
        transport(cx).update(cx, |p, cx| p.scrub(to, cx));
        crate::asks::timeline::reveal_playhead(cx);
        cx.notify();
    }

    fn timecode(&mut self, frame: i64, rate: Rate, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let id = gpui::ElementId::from("timecode");
        let (focus, by_key) = key_focus(&id, window, cx);
        // The box is wider than the figures by its padding, and begins that much further left, so that the figures stand
        // on the edge of the picture and do not move when the field opens.
        let pad = px(6.);
        let el = z
            .time
            .on(h())
            .id(id)
            .key_context("Number")
            .relative()
            .flex_none()
            .h(z.h_btn_lg)
            .ml(-pad)
            .px(pad)
            .rounded(R_BTN)
            .text_color(t.text)
            .on_action(cx.listener(|m, _: &ui::StepUp, window, cx| m.step_time(1, window, cx)))
            .on_action(cx.listener(|m, _: &ui::StepDown, window, cx| m.step_time(-1, window, cx)))
            .on_action(cx.listener(|m, _: &ui::StepUpCoarse, window, cx| m.step_time(10, window, cx)))
            .on_action(cx.listener(|m, _: &ui::StepDownCoarse, window, cx| m.step_time(-10, window, cx)))
            .on_action(cx.listener(|m, _: &ui::StepUpFine, window, cx| m.step_time(1, window, cx)))
            .on_action(cx.listener(|m, _: &ui::StepDownFine, window, cx| m.step_time(-1, window, cx)));
        let text = rate.timecode(frame);
        let el = match &self.typing {
            // The figures under the field keep its width, however much is typed.
            Some(open) => el
                .bg(t.raise)
                .child(div().invisible().child(text))
                .child(h().absolute().inset_0().px(pad).child(div().w_full().child(open.input.clone())))
                .child(outline(R_BTN, window, cx))
                .into_any_element(),
            None => el
                .track_focus(&focus)
                .role(gpui::Role::SpinButton)
                .aria_label(text.clone())
                .hover(|s| s.bg(t.raise))
                .child(text)
                .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
                .tooltip(tip("Go to a timecode", Some("play.go_to")))
                .tooltip_show_delay(tip_delay(cx))
                .on_action(cx.listener(|m, _: &ui::TypeValue, window, cx| m.start_typing(window, cx)))
                .on_click(cx.listener(|m, e, window, cx| {
                    if presses(e) {
                        m.start_typing(window, cx);
                    }
                }))
                .into_any_element(),
        };
        div().flex_none().child(el)
    }

    /// The row. `cut` is the frame of the cut that a hand trims, which stands in the place of the playhead then.
    pub(crate) fn time_and_play(&mut self, cut: Option<i64>, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let state = app(cx);
        let (rate, length, tool) = {
            let s = state.read(cx);
            (s.sequence().settings.rate, s.sequence().duration(), s.frame.tool.clone())
        };
        let (frame, playing) = {
            let p = transport(cx).read(cx);
            (cut.unwrap_or(p.frame), p.playing)
        };
        let wide = f32::from(self.bounds.get().size.width);
        let figures = |size: gpui::Pixels| f32::from(size) * 0.6 * 11.;
        let (narrow, has_length) = arrange(wide, figures(z.time.size), figures(z.body.size), f32::from(z.h_btn_lg) * 3. + 8.);
        let time = self.timecode(frame, rate, window, cx);
        let wrong = self.typing.as_ref().is_some_and(|t| t.wrong);
        let after = if wrong {
            Some(z.body.on(div()).min_w_0().truncate().text_color(t.text).child(WRONG))
        } else {
            has_length.then(|| z.body.number().on(div()).min_w_0().truncate().text_color(t.dim).child(rate.timecode(length)))
        };
        let play = |id: &'static str, name: &'static str, words: &'static str| {
            let step = id != "play.toggle";
            let b = icon_button(id, name).large().command(id).tip(words).icon_size(if step { 13. } else { 17. }).color(if step { t.dim } else { t.text });
            if length == 0 { b.off_because("The film is empty") } else { b }
        };
        let buttons = h()
            .flex_none()
            .gap(px(4.))
            .child(play("play.prev_frame", "skip-back", "One frame back"))
            .child(if playing { play("play.toggle", "pause", "Stop") } else { play("play.toggle", "play", "Play") })
            .child(play("play.next_frame", "skip-forward", "One frame on"));
        let mut switches = registry::time_switches(tool.as_deref(), cx);
        // A tool may register a switch that the picture brings for it as well.
        let mut seen = std::collections::HashSet::new();
        switches.retain(|s| seen.insert(s.command));
        let switches: Vec<_> = switches
            .into_iter()
            .take(SWITCHES)
            .map(|s| {
                let (icon, _, on) = commands::look(s.command, cx);
                // The words of a switch do not fit beside the time in the least window.
                if narrow && !icon.is_empty() {
                    return icon_button(s.command, icon).large().command(s.command).active(on).tip(commands::name(s.command, cx)).off(commands::why(s.command, cx)).into_any_element();
                }
                let b = button(s.command, commands::name(s.command, cx)).ghost().command(s.command).off(commands::why(s.command, cx)).active(on);
                if wide > ROOMY { b.with_key().into_any_element() } else { b.into_any_element() }
            })
            .collect();
        // A tool may have a choice in their place.
        let choice = if tool.as_deref() == Some("effects") { crate::asks::effects::beside_time(window, cx) } else { None };
        let switches: Vec<_> = if choice.is_some() { vec![] } else { switches };
        let zoom = zoom_name(self.zoom, window.scale_factor());
        let fits = self.zoom.is_none();
        let right = h()
            .min_w_0()
            .justify_end()
            .gap(px(4.))
            .children(choice)
            .children(switches)
            .when(!narrow, |d| {
                d.child(icon_button("lines", "aspect-ratio").large().active(lines::any(cx)).tip("Lines over the picture").on_open(|b, window, cx| {
                    let items = lines::menu(cx);
                    open_menu(Place::Above(b), items, window, cx);
                }))
            })
            .child(z.body.number().on(div()).child(button("fit", zoom).ghost().active(!fits).command("view.fit_picture").tip("Fit the picture")))
            .child(icon_button("fullscreen", "fullscreen").large().command("view.fullscreen"));
        let row = h().w_full().h(z.h_transport).flex_none().gap(px(12.));
        if narrow {
            return row.child(time).child(buttons).child(h().flex_1().min_w_0().children(after)).child(right.flex_none());
        }
        row.child(h().flex_1().min_w_0().gap(px(12.)).child(time).children(after)).child(buttons).child(right.flex_1())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timecode_field_takes_every_way_to_write_a_time() {
        let rate = Rate::new(24, 1);
        let film = 34_704; // 24:06:00 at 24 frames a second
        let go = |text| typed(text, 1000, rate, film);
        assert_eq!(go("00:12:42:09"), Some((12 * 60 + 42) * 24 + 9));
        assert_eq!(go("12:42:09"), Some((12 * 60 + 42) * 24 + 9), "without the hours");
        assert_eq!((go("+10"), go("-10"), go(" +10 ")), (Some(1010), Some(990), Some(1010)), "frames from here");
        assert_eq!((go("1.5s"), go("+1.5s")), (Some(36), Some(1036)));
        assert_eq!((go("-5000"), go("10:00:00:00")), (Some(0), Some(film - 1)), "a time outside the film goes to its end");
        assert_eq!((go("1:00"), go("1")), (Some(60 * 24), Some(24)), "as on the ruler");
        for wrong in ["", "noon", "+", "12:xx", "+-3", "s"] {
            assert_eq!(go(wrong), None, "{wrong:?} is no time");
        }
        assert_eq!(typed("+10", 0, rate, 0), Some(0), "an empty film has one place");
    }

    #[test]
    fn a_small_row_leaves_out_the_length_and_never_cuts_it() {
        let at = |wide| arrange(wide, 132., 86., 104.);
        assert_eq!((at(960.), at(600.)), ((false, true), (false, true)));
        assert_eq!(at(512.), (false, false), "a tall film: the buttons stay in the middle");
        assert_eq!((at(470.), at(420.)), ((true, true), (true, false)));
        assert_eq!(arrange(399., 60., 40., 80.), (true, false));
    }

    #[test]
    fn the_fit_button_says_how_large_the_picture_is() {
        assert_eq!((zoom_name(None, 2.), zoom_name(Some(0.7), 2.), zoom_name(Some(1.), 1.)), ("Fit".into(), "140 %".into(), "100 %".into()));
    }
}
