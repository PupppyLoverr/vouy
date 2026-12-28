//! Makes voices clearer with real effects on the clips, and takes pauses and fillers out of the film.

use std::sync::Arc;

use gpui::{App, Context, Entity, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_core::edit::Target;
use vv_core::model::{Clip, Content, Project, Track};
use vv_core::value::{Param, ParamMap};
use vv_core::{Command, Id, Value, registry};
use vv_engine::ai::models::{self, Model};
use vv_engine::ai::planners::{self, CleanSpeech};
use vv_engine::audio::analysis::SilenceRules;
use vv_engine::{JobId, JobInfo, JobState};

use super::place::{chosen, sounds};
use super::review::{Closed, Review};
use super::{note, setting, sheet};
use crate::state::{AppEvent, AppState, app};
use crate::ui::{Phase, Scroller, Tone, busy_line, button, h, icon_button, number, toast, toggle, v};

/// One strength slider: the effect and its setting, how to call it, and a strength that suits most recordings.
struct Part {
    kind: &'static str,
    key: &'static str,
    usual: f64,
    /// What the setting is at full strength.
    full: f64,
}

const PARTS: [Part; 6] = [
    Part { kind: "noise_reduction", key: "amount", usual: 60., full: 100. },
    Part { kind: "voice", key: "clean", usual: 40., full: 100. },
    Part { kind: "deesser", key: "amount", usual: 35., full: -24. },
    Part { kind: "voice", key: "level", usual: 60., full: 100. },
    Part { kind: "voice", key: "presence", usual: 45., full: 100. },
    Part { kind: "voice", key: "warmth", usual: 20., full: 100. },
];

/// The order that works best: noise first, so that later steps do not lift it.
const ORDER: [&str; 4] = ["dehum", "noise_reduction", "deesser", "voice"];

fn strength(c: &Clip, p: &Part) -> f64 {
    let Some(e) = c.audio.effects.iter().find(|e| e.kind == p.kind) else { return 0. };
    registry::audio_effect(p.kind).map_or(0., |d| d.value(&e.params, p.key, 0., 30.).num() / p.full * 100.)
}

/// Whether the clip has any of the effects of this page, and whether they are on.
pub fn cleaned(c: &Clip) -> Option<bool> {
    let mut own = c.audio.effects.iter().filter(|e| ORDER.contains(&e.kind.as_str())).peekable();
    own.peek()?;
    Some(own.any(|e| e.enabled))
}

/// Commands that give clips these strengths. Effects are added when they are needed and removed when nothing is left of
/// them.
fn set_strengths(p: &Project, clips: &[Id], list: &[(&'static str, &'static str, f64)]) -> Vec<Command> {
    let mut out = vec![];
    for id in clips {
        let Some((_, c)) = p.active().find_clip(*id) else { continue };
        let target = Target::ClipAudio { id: *id };
        let mut chain: Vec<(&str, Option<Id>)> = c.audio.effects.iter().map(|e| (e.kind.as_str(), Some(e.id))).collect();
        for kind in ORDER {
            let set: Vec<(&str, f64)> = list.iter().filter(|l| l.0 == kind).map(|l| (l.1, l.2)).collect();
            if set.is_empty() {
                continue;
            }
            let have = c.audio.effects.iter().find(|e| e.kind == kind);
            // Of the voice effect a part that was not asked for is off, not at its usual strength.
            let after = |key: &str| match set.iter().find(|s| s.0 == key) {
                Some(s) => s.1,
                None => have.and_then(|e| e.params.get(key)).map_or(0., |v| v.value.num()),
            };
            let parts: Vec<&Part> = PARTS.iter().filter(|p| p.kind == kind).collect();
            let gone = parts.iter().all(|p| after(p.key) == 0.);
            match have {
                Some(e) if gone => {
                    out.push(Command::RemoveEffect { effect: e.id });
                    chain.retain(|x| x.1 != Some(e.id));
                }
                Some(e) => out.extend(set.iter().map(|(key, v)| Command::SetStripParam {
                    target: target.clone(),
                    path: format!("fx.{}.{key}", e.id),
                    value: Value::Num(*v),
                    frame: None,
                    ease: None,
                })),
                None if gone => {}
                None => {
                    let params: ParamMap = parts.iter().map(|p| (p.key.to_string(), Param::from(after(p.key)))).collect();
                    let place = ORDER.iter().position(|o| *o == kind).unwrap_or(0);
                    let index = chain.iter().rposition(|(k, _)| ORDER.iter().position(|o| o == k).is_some_and(|i| i < place)).map_or(0, |i| i + 1);
                    chain.insert(index, (kind, None));
                    out.push(Command::AddEffect { target: target.clone(), kind: kind.into(), params, index: Some(index) });
                }
            }
        }
    }
    out
}

fn usual() -> Vec<(&'static str, &'static str, f64)> {
    PARTS.iter().map(|p| (p.kind, p.key, p.usual / 100. * p.full)).collect()
}

/// The strength of noise removal in the usual clean-up. It stands for the whole of it.
pub const USUAL: f64 = 60.;

/// How strongly a clip is cleaned.
pub fn amount(c: &Clip) -> f64 {
    strength(c, &PARTS[0])
}

pub fn warmth(c: &Clip) -> f64 {
    strength(c, &PARTS[5])
}

/// Cleans more or less. All parts but the warmth go along, and keep their shares.
pub fn set_amount(p: &Project, clips: &[Id], to: f64) -> Vec<Command> {
    let one = |id: &Id| {
        let c = p.active().find_clip(*id).map(|x| x.1.clone());
        let now = c.as_ref().map_or(0., |c| amount(c));
        let list: Vec<_> = (PARTS[..5].iter())
            .map(|part| {
                let own = c.as_ref().filter(|_| now > 0.).map_or(part.usual / USUAL, |c| strength(c, part) / now);
                (part.kind, part.key, ((own * to).clamp(0., 100.) / 100. * part.full * 10.).round() / 10.)
            })
            .collect();
        set_strengths(p, &[*id], &list)
    };
    clips.iter().flat_map(one).collect()
}

pub fn set_warmth(p: &Project, clips: &[Id], to: f64) -> Vec<Command> {
    set_strengths(p, clips, &[(PARTS[5].kind, PARTS[5].key, to)])
}

/// Switches the clean-up of clips on or off. What was set stays for the next time.
pub fn turn(clips: &[Id], on: bool, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let list = turned(&s.project, clips, on);
        s.edit_all(if on { "Clean up speech" } else { "Switch clean-up off" }, list, cx);
    });
}

fn turned(p: &Project, clips: &[Id], on: bool) -> Vec<Command> {
    let one = |id: &Id| {
        let own: Vec<Id> = p.active().find_clip(*id).map(|(_, c)| c.audio.effects.iter().filter(|e| ORDER.contains(&e.kind.as_str())).map(|e| e.id).collect()).unwrap_or_default();
        if own.is_empty() && on { set_strengths(p, &[*id], &usual()) } else { own.into_iter().map(|effect| Command::EnableEffect { effect, enabled: on }).collect() }
    };
    clips.iter().flat_map(one).collect()
}

/// Gives the selected clips the usual clean-up.
pub fn clean_now(cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let clips: Vec<Id> = chosen(s).iter().map(|c| c.1.id).collect();
        let list = set_strengths(&s.project, &clips, &usual());
        s.edit_all("Clean up speech", list, cx);
    });
}

/// What the page is busy with.
enum Work {
    None,
    /// Going through the sound for pauses and fillers.
    Looking,
    Review(Entity<Review>),
}

pub struct Speech {
    scroll: Scroller,
    options: CleanSpeech,
    work: Work,
    /// Downloading the speech model, or writing down what is said.
    job: Option<(JobId, f32, String)>,
    /// Files that wait to be written down.
    waiting: Vec<Id>,
}

impl Speech {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        cx.subscribe(&app(cx), |s: &mut Self, _, e: &AppEvent, cx| {
            if let AppEvent::Job(j) = e {
                s.follow(j, cx);
            }
        })
        .detach();
        Self { scroll: Scroller::default(), options: CleanSpeech::default(), work: Work::None, job: None, waiting: vec![] }
    }

    /// Files with speech that nobody wrote down yet: those of the selected clips, or of the whole film.
    fn unheard(&self, s: &AppState) -> Vec<Id> {
        let mut out = vec![];
        for (_, c) in scope(s) {
            if let Content::Media { media } = c.content
                && s.project.media(media).is_some_and(|m| m.transcript.is_none())
                && !out.contains(&media)
            {
                out.push(media);
            }
        }
        out
    }

    fn write_down(&mut self, cx: &mut Context<Self>) {
        let state = app(cx);
        let s = state.read(cx);
        self.waiting = self.unheard(s);
        match missing(s) {
            Some(m) => self.job = Some((s.session.install_model(m.id), 0., format!("Downloading {}", m.name))),
            None => self.next(cx),
        }
        cx.notify();
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        self.job = None;
        if let Some(id) = self.waiting.pop() {
            let state = app(cx);
            let s = state.read(cx);
            let name = s.project.media(id).map_or(String::new(), |m| m.name.clone());
            self.job = Some((s.session.transcribe(id, None), 0., format!("Listening to {name}")));
        }
        cx.notify();
    }

    fn follow(&mut self, j: &JobInfo, cx: &mut Context<Self>) {
        let Some(job) = self.job.as_mut().filter(|k| k.0 == j.id) else { return };
        job.1 = j.progress as f32;
        match j.state {
            JobState::Done => self.next(cx),
            JobState::Failed | JobState::Cancelled => {
                self.job = None;
                self.waiting.clear();
                if let Some(e) = j.error.clone().filter(|_| j.state == JobState::Failed) {
                    toast(Tone::Bad, e, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.work = Work::Looking;
        cx.notify();
        let (options, me) = (self.options.clone(), cx.entity());
        app(cx).update(cx, |s, cx| {
            // With clips selected, only what lies inside them is cut.
            let spans: Vec<(i64, i64)> = chosen(s).iter().map(|(_, c)| (c.start, c.end())).collect();
            s.run(
                move |session| {
                    let p = session.project();
                    planners::clean_speech(&p, p.active_sequence, &options, session.toolbox()).map_err(|e| e.to_string())
                },
                move |_, plan, cx| {
                    me.update(cx, |m, cx| {
                        m.work = Work::None;
                        match plan {
                            Ok(mut plan) => {
                                if !spans.is_empty() {
                                    plan.steps.retain(|s| s.required || s.at.is_none_or(|a| spans.iter().any(|(x, y)| a[0] < *y && a[1] > *x)));
                                }
                                if plan.steps.is_empty() {
                                    let text = plan.warnings.first().cloned().unwrap_or(plan.summary);
                                    toast(Tone::Info, text, cx);
                                } else {
                                    m.show(Review::new, plan, cx);
                                }
                            }
                            Err(e) => toast(Tone::Bad, e, cx),
                        }
                        cx.notify();
                    })
                },
                cx,
            );
        });
    }

    fn show(
        &mut self,
        make: impl FnOnce(vv_engine::ai::Plan, &'static str, &mut Context<Review>) -> Review,
        plan: vv_engine::ai::Plan,
        cx: &mut Context<Self>,
    ) {
        let r = gpui::AppContext::new(cx, |cx| make(plan, "Cut", cx));
        cx.subscribe(&r, |s: &mut Self, _, _: &Closed, cx| {
            s.work = Work::None;
            cx.notify();
        })
        .detach();
        self.work = Work::Review(r);
    }

    fn tighten(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = app(cx);
        let s = state.read(cx);
        let unheard = self.unheard(s);
        let words = self.options.fillers || self.options.retakes;
        let r = self.options.rules;
        let me = cx.entity();
        let set = move |f: fn(&mut SilenceRules, f64)| {
            let me = me.clone();
            move |v: f64, phase: Phase, _: &mut Window, cx: &mut App| {
                if phase != Phase::Cancel {
                    me.update(cx, |s, cx| {
                        f(&mut s.options.rules, v);
                        cx.notify();
                    })
                }
            }
        };
        let tick = |id: &'static str, on: bool, f: fn(&mut CleanSpeech, bool), cx: &mut Context<Self>| {
            let me = cx.entity();
            toggle(id, on).on_change(move |on, _, cx| {
                me.update(cx, |s, cx| {
                    f(&mut s.options, on);
                    cx.notify();
                })
            })
        };
        let models = missing(s);
        let seconds = |id: &'static str, v: f64, from: f64, to: f64, usual: f64| number(id, v).range(from, to).step(0.05).decimals(2).unit("s").default(usual);
        v().child(setting("Pauses", tick("pauses", self.options.silences, |o, on| o.silences = on, cx)))
            .when(self.options.silences, |d| {
                d.child(setting("Longer than", seconds("shortest", r.min_silence, 0.1, 5., 0.45).on_change(set(|r, v| r.min_silence = v))))
                    .child(setting("Keep at each side", seconds("keep", r.padding, 0., 1., 0.12).on_change(set(|r, v| r.padding = v))))
                    .child(setting("Quieter than the voice by", number("threshold", r.threshold).range(6., 60.).step(1.).decimals(0).unit("dB").default(28.).on_change(set(|r, v| r.threshold = v))))
            })
            .child(setting("Um and er", tick("fillers", self.options.fillers, |o, on| o.fillers = on, cx)))
            .child(setting("Repeated takes", tick("retakes", self.options.retakes, |o, on| o.retakes = on, cx)))
            .when(words && !unheard.is_empty() && self.job.is_none(), |d| {
                let text = match models {
                    Some(m) => format!("Fillers and takes are found in the words. What writes them down is downloaded once, {:.0} MB.", m.megabytes),
                    None => "Fillers and takes are found in the words, which have to be written down first.".into(),
                };
                d.child(note(text, cx).pt(px(8.))).child(h().pt(px(8.)).child(
                    button("write", if models.is_some() { "Download and write down" } else { "Write down the words" }).on_click(cx.listener(|s, _, _, cx| s.write_down(cx))),
                ))
            })
            .children(self.job.clone().map(|(id, part, text)| {
                h().pt(px(8.))
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(busy_line(text, Some(part), cx)))
                    .child(icon_button("stop", "x").ghost().tip("Stop").on_click(move |_, _, cx| app(cx).read(cx).session.cancel_job(id)))
            }))
    }
}

/// The clips that a task on this page is about.
fn scope(s: &AppState) -> Vec<(Arc<Track>, Arc<Clip>)> {
    let c = chosen(s);
    if c.is_empty() { sounds(s) } else { c }
}

/// The speech model that has to be downloaded first, if any.
fn missing(s: &AppState) -> Option<&'static Model> {
    let dir = s.session.folders().models();
    let mut all = models::catalog().iter().filter(|m| m.kind == "speech_to_text").peekable();
    let first = *all.peek()?;
    if all.any(|m| models::installed(&dir, m.id)) { None } else { Some(first) }
}

impl Render for Speech {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Work::Review(r) = &self.work {
            return div().size_full().child(r.clone());
        }
        let state = app(cx);
        let s = state.read(cx);
        let some = !chosen(s).is_empty();
        let looking = matches!(self.work, Work::Looking);
        let o = &self.options;
        let why: Option<SharedString> = if sounds(s).is_empty() {
            Some("The film has no sound yet".into())
        } else if looking {
            Some("It is listening".into())
        } else if !(o.silences || o.fillers || o.retakes) {
            Some("Switch on what should go".into())
        } else {
            None
        };
        let foot = v()
            .gap(px(8.))
            .child(note(if some { "In the selected clips. Nothing is cut before you have seen the list." } else { "In the whole film. Nothing is cut before you have seen the list." }, cx))
            .child(h().child(button("look", if looking { "Listening" } else { "Find cuts" }).primary().busy(looking).off(why).on_click(cx.listener(|s, _, _, cx| s.look(cx)))))
            .into_any_element();
        let body = v().child(self.tighten(cx));
        sheet("speech", &self.scroll, body, Some(foot), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::tape::tests::with_tone;
    use crate::mixer::tape::tried;

    #[test]
    fn strengths_add_change_and_remove_effects() {
        let (e, _, clip, dir) = with_tone("speech");
        let p = tried(e.project(), &set_strengths(e.project(), &[clip], &usual())).unwrap();
        let c = p.active().find_clip(clip).unwrap().1.clone();
        assert_eq!(c.audio.effects.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["noise_reduction", "deesser", "voice"]);
        for part in &PARTS {
            assert!((strength(&c, part) - part.usual).abs() < 0.5, "{}", part.key);
        }
        assert_eq!(cleaned(&c), Some(true));
        // One part alone leaves the others of the same effect as they are.
        let p = tried(&p, &set_strengths(&p, &[clip], &[("voice", "level", 0.)])).unwrap();
        let c = p.active().find_clip(clip).unwrap().1.clone();
        assert_eq!((strength(&c, &PARTS[3]), strength(&c, &PARTS[4])), (0., 45.));
        let none: Vec<_> = PARTS.iter().map(|p| (p.kind, p.key, 0.)).collect();
        let p = tried(&p, &set_strengths(&p, &[clip], &none)).unwrap();
        assert_eq!(cleaned(&p.active().find_clip(clip).unwrap().1), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_amount_takes_all_parts_along() {
        let (e, _, clip, dir) = with_tone("speech-amount");
        let p = tried(e.project(), &turned(e.project(), &[clip], true)).unwrap();
        let of = |p: &Project| p.active().find_clip(clip).unwrap().1.clone();
        assert_eq!(amount(&of(&p)), USUAL);
        let less = tried(&p, &set_amount(&p, &[clip], 30.)).unwrap();
        for part in &PARTS[..5] {
            assert!((strength(&of(&less), part) - part.usual / 2.).abs() < 0.5, "{}", part.key);
        }
        assert_eq!(warmth(&of(&less)), 20.);
        let off = tried(&less, &turned(&less, &[clip], false)).unwrap();
        assert_eq!(cleaned(&of(&off)), Some(false));
        let on = tried(&off, &turned(&off, &[clip], true)).unwrap();
        assert_eq!((cleaned(&of(&on)), amount(&of(&on))), (Some(true), 30.));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_single_part_adds_only_itself() {
        let (e, _, clip, dir) = with_tone("speech-one");
        let p = tried(e.project(), &set_strengths(e.project(), &[clip], &[("voice", "presence", 30.)])).unwrap();
        let c = p.active().find_clip(clip).unwrap().1.clone();
        assert_eq!(PARTS.map(|part| strength(&c, &part)), [0., 0., 0., 0., 30., 0.]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
