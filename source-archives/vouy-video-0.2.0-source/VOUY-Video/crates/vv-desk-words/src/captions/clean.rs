//! Clean up the speech: the pauses, fillers and repeated takes that could go, listed before any of them is cut.

use gpui::{AnyElement, App, Context, IntoElement, Render, Window, div, prelude::*, px};
use vv_engine::ai::Plan;
use vv_engine::ai::planners::{self, CleanSpeech};

use crate::names::{length_name, time_name};
use crate::state::{app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{Phase, Tone, button, checkbox, h, icon_button, nth, number, scroll_area, spacer, toast, v};

pub struct Clean {
    options: CleanSpeech,
    plan: Option<Plan>,
    keep: Vec<bool>,
    running: bool,
    error: Option<String>,
}

/// Closed by the button of the page.
pub struct Done;
impl gpui::EventEmitter<Done> for Clean {}

impl Clean {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self { options: CleanSpeech::default(), plan: None, keep: vec![], running: false, error: None }
    }

    /// Looks for the places on another thread. Nothing is cut.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let options = self.options.clone();
        let me = cx.entity();
        (self.plan, self.error, self.running) = (None, None, true);
        cx.notify();
        app(cx).update(cx, |s, cx| {
            let id = s.sequence().id;
            s.run(
                move |session| planners::clean_speech(&session.project(), id, &options, session.toolbox()).map_err(|e| e.to_string()),
                move |_, r, cx| {
                    me.update(cx, |c, cx| {
                        c.running = false;
                        match r {
                            Ok(plan) => {
                                c.keep = plan.steps.iter().map(|s| s.required || s.confidence >= 0.5).collect();
                                c.plan = Some(plan);
                            }
                            Err(e) => c.error = Some(e),
                        }
                        cx.notify();
                    })
                },
                cx,
            )
        });
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.plan.take() else { return };
        let keep: Vec<usize> = self.keep.iter().enumerate().filter(|k| *k.1).map(|k| k.0).collect();
        // The film changed while the list stood here, so the places are looked up again.
        if plan.base_next_id != app(cx).read(cx).project.next_id {
            toast(Tone::Warn, "The film has changed, so the places are looked up again.", cx);
            return self.look(cx);
        }
        cx.emit(Done);
        app(cx).update(cx, |s, cx| {
            let id = s.sequence().id;
            s.run(
                move |session| {
                    let revision = session.revision();
                    let list = super::acts::tidied(&session.project(), id, &plan, &keep)?;
                    session.apply_at("user", &plan.title, list, revision).map(|_| ()).map_err(|e| e.to_string())
                },
                |_, r, cx| match r {
                    Ok(()) => super::acts::undoable("The speech was tidied up.", cx),
                    Err(e) => toast(Tone::Bad, e, cx),
                },
                cx,
            )
        });
    }

    /// How many places would be cut, and how many frames that is.
    fn total(&self) -> (usize, i64) {
        let Some(p) = &self.plan else { return (0, 0) };
        let on = p.steps.iter().zip(&self.keep).filter(|(s, on)| **on && !s.required).filter_map(|(s, _)| s.at);
        on.fold((0, 0), |(n, f), a| (n + 1, f + a[1] - a[0]))
    }

    fn places(&self, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let say = |s: String| z.body.on(div()).py(px(8.)).text_color(t.dim).child(s);
        if self.running {
            return say("Listening for pauses and fillers".into()).into_any_element();
        }
        if let Some(e) = &self.error {
            return say(e.clone()).text_color(t.text).into_any_element();
        }
        let Some(p) = &self.plan else { return div().into_any_element() };
        // Steps are made from the end of the film to its start. People read it the other way.
        let mut rows: Vec<usize> = (0..p.steps.len()).filter(|i| p.steps[*i].at.is_some() && !p.steps[*i].required).collect();
        rows.sort_by_key(|i| p.steps[*i].at.map(|a| a[0]));
        if rows.is_empty() {
            return v().child(say(p.summary.clone())).children(p.warnings.iter().filter(|w| !p.summary.contains(*w)).map(|w| say(w.clone()))).into_any_element();
        }
        let rate = app(cx).read(cx).sequence().settings.rate;
        let lines = rows.into_iter().map(|i| {
            let s = &p.steps[i];
            let at = s.at.unwrap_or_default();
            let me = cx.entity();
            let tick = move |on: bool, _: &mut Window, cx: &mut App| {
                me.update(cx, |c, cx| {
                    c.keep[i] = on;
                    cx.notify();
                })
            };
            h().h(z.h_row)
                .gap(px(10.))
                .child(z.body.number().on(div()).w(px(48.)).flex_none().text_color(t.faint).child(length_name(rate.seconds(at[0]).floor())))
                .child(div().flex_none().child(checkbox(nth("cut", i as u64), self.keep[i], s.title.clone(), tick, cx)))
                .child(z.body.on(div()).min_w_0().flex_1().truncate().text_color(t.dim).child(s.reason.clone()))
                .child(icon_button(nth("hear", i as u64), "player-play").tip("Listen to this place").on_click(move |_, _, cx| {
                    let from = at[0] - rate.frames(1.5);
                    transport(cx).update(cx, |t, cx| {
                        t.seek(from.max(0), cx);
                        t.play(1., cx);
                    })
                }))
        });
        scroll_area("cuts").child(v().max_w(px(860.)).children(lines)).into_any_element()
    }
}

impl Render for Clean {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let me = cx.entity();
        let set = |f: fn(&mut CleanSpeech, bool)| {
            let me = me.clone();
            move |on: bool, _: &mut Window, cx: &mut App| {
                me.update(cx, |s, cx| {
                    f(&mut s.options, on);
                    s.look(cx);
                })
            }
        };
        let o = &self.options;
        let least = me.clone();
        let (n, frames) = self.total();
        let shorter = (n > 0).then(|| format!("{} shorter", time_name(app(cx).read(cx).sequence().settings.rate.seconds(frames))));
        let label = match n {
            0 => "Cut".to_string(),
            1 => "Cut 1 place".into(),
            n => format!("Cut {n} places"),
        };
        let bar = h()
            .flex_none()
            .pb(px(8.))
            .gap(px(14.))
            .child(checkbox("fillers", o.fillers, "Fillers", set(|c, on| c.fillers = on), cx))
            .child(checkbox("retakes", o.retakes, "Repeated takes", set(|c, on| c.retakes = on), cx))
            .child(checkbox("pauses", o.silences, "Pauses over", set(|c, on| c.silences = on), cx))
            .child(div().w(px(64.)).ml(px(-8.)).flex_none().child(number("least", o.rules.min_silence).range(0.2, 5.).step(0.05).decimals(2).unit("s").default(0.45).on_change(move |n, p, _, cx| {
                least.update(cx, |s, cx| {
                    s.options.rules.min_silence = n;
                    if p == Phase::Done {
                        s.look(cx);
                    }
                    cx.notify();
                })
            })))
            .child(spacer())
            .children(shorter.map(|s| z.body.on(div()).text_color(t.dim).child(s)))
            .child(button("back", "Cancel").ghost().on_click(cx.listener(|_, _, _, cx| cx.emit(Done))))
            .child(button("tidy", label).primary().off((n == 0).then(|| "No place is ticked".into())).on_click(cx.listener(|s, _, _, cx| s.cut(cx))));
        v().size_full().child(bar).child(div().flex_1().min_h_0().child(self.places(cx)))
    }
}
