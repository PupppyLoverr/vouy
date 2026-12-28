//! Reads text aloud with voices that run on this computer.

use gpui::{App, AppContext, Context, Entity, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_core::model::TrackRole;
use vv_engine::ai::models::{self, Model};
use vv_engine::ai::{AiError, AssetRequest, voice};
use vv_engine::{JobId, JobState};

use super::audition::{Hearing, audition, hearing, read_file};
use super::place::add_sound;
use super::{note, setting, sheet};
use crate::state::{AppEvent, app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, InputEvent, Phase, Scroller, TextInput, Tone, button, field, h, icon_button, number, progress, select, toast, v};

pub struct Read {
    scroll: Scroller,
    text: Entity<TextInput>,
    /// Voices that are on this computer, as id and name.
    voices: Vec<(String, String)>,
    voice: Option<String>,
    speed: f64,
    /// Downloads that run, with their voice model.
    loading: Vec<(JobId, &'static str, f32)>,
    more: bool,
    making: bool,
}

/// Voice models that can be downloaded.
fn offers(cx: &App) -> Vec<&'static Model> {
    let dir = app(cx).read(cx).session.folders().models();
    models::catalog().iter().filter(|m| m.kind == "voice" && !models::installed(&dir, m.id)).collect()
}

/// Seconds that a text takes to say, roughly.
fn about(text: &str, speed: f64) -> f64 {
    text.split_whitespace().count() as f64 / 2.6 / speed.max(0.1)
}

impl Read {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| TextInput::new("Type or paste what should be read aloud", cx).multiline().rows(6));
        cx.subscribe(&text, |r: &mut Self, _, e: &InputEvent, cx| match e {
            InputEvent::Submit(_) => r.add(cx),
            _ => cx.notify(),
        })
        .detach();
        cx.subscribe(&app(cx), |r: &mut Self, _, e: &AppEvent, cx| {
            if let AppEvent::Job(j) = e
                && let Some(i) = r.loading.iter().position(|l| l.0 == j.id)
            {
                r.loading[i].2 = j.progress as f32;
                if matches!(j.state, JobState::Done | JobState::Failed | JobState::Cancelled) {
                    r.loading.remove(i);
                    r.find(cx);
                    if let Some(e) = j.error.clone().filter(|_| j.state == JobState::Failed) {
                        toast(Tone::Bad, e, cx);
                    }
                }
                cx.notify();
            }
        })
        .detach();
        let a = audition(cx);
        cx.observe(&a, |_, _, cx| cx.notify()).detach();
        let mut r = Self { scroll: Scroller::new(), text, voices: vec![], voice: None, speed: 1., loading: vec![], more: false, making: false };
        r.find(cx);
        r
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        self.voices = voice::voices(&app(cx).read(cx).session.folders().models());
        if !self.voices.iter().any(|v| Some(&v.0) == self.voice.as_ref()) {
            self.voice = self.voices.first().map(|v| v.0.clone());
        }
    }

    fn ask(&self, cx: &App) -> Option<AssetRequest> {
        let text = self.text.read(cx).text().trim().to_string();
        let voice = self.voice.clone().filter(|_| !text.is_empty())?;
        let speed = (self.speed * 100.).round() / 100.;
        Some(AssetRequest::Speech { text, voice, speed: (speed != 1.).then_some(speed) })
    }

    fn listen(&mut self, cx: &mut Context<Self>) {
        let Some(ask) = self.ask(cx) else { return };
        let session = app(cx).read(cx).session.clone();
        let key = self.key(cx);
        let a = audition(cx);
        a.update(cx, |a, cx| {
            let make = move || {
                let m = session.toolbox().asset(&ask).map_err(|e| e.to_string())?;
                read_file(std::path::Path::new(&m.path))
            };
            a.toggle(key, 0., make, cx)
        });
    }

    fn key(&self, cx: &App) -> String {
        format!("{} {:.2} {}", self.voice.as_deref().unwrap_or(""), self.speed, self.text.read(cx).text().trim())
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(ask) = self.ask(cx).filter(|_| !self.making) else { return };
        self.making = true;
        let (at, me) = (transport(cx).read(cx).frame, cx.entity());
        app(cx).update(cx, |s, cx| {
            s.run(
                move |session| session.toolbox().asset(&ask),
                move |s, m, cx| {
                    match m {
                        Ok(m) => _ = add_sound(s, "Read text aloud", m, TrackRole::Voice, at, 0., 0., cx),
                        Err(AiError::ModelMissing { name, megabytes, .. }) => {
                            toast(Tone::Warn, format!("The voice {name} is not on this computer. It has {megabytes:.0} MB."), cx)
                        }
                        Err(e) => toast(Tone::Bad, e.to_string(), cx),
                    }
                    me.update(cx, |r, cx| {
                        r.making = false;
                        cx.notify();
                    });
                },
                cx,
            )
        });
        cx.notify();
    }
}

/// A set of voices to download.
fn offer(m: &'static Model, loading: Option<(JobId, f32)>, me: Entity<Read>, cx: &App) -> impl IntoElement + use<> {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    v().py(px(8.))
        .gap(px(4.))
        .border_t_1()
        .border_color(t.line)
        .child(z.body.on(div()).text_color(t.text).truncate().child(m.name))
        .child(z.label.on(div()).text_color(t.dim).child(m.about))
        .child(match loading {
            Some((id, part)) => h()
                .gap(px(8.))
                .child(div().flex_1().child(progress(Some(part), t.dim, cx)))
                .child(icon_button(m.id, "x").ghost().tip("Stop").on_click(move |_, _, cx| app(cx).read(cx).session.cancel_job(id)))
                .into_any_element(),
            None => h()
                .child(button(m.id, format!("Download {:.0} MB", m.megabytes)).on_click(move |_, _, cx| {
                    let id = app(cx).read(cx).session.install_model(m.id);
                    me.update(cx, |r, cx| {
                        r.loading.push((id, m.id, 0.));
                        cx.notify();
                    })
                }))
                .into_any_element(),
        })
}

impl Render for Read {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let offers = offers(cx);
        let none = self.voices.is_empty();
        let words = self.text.read(cx).text().to_string();
        let empty = words.trim().is_empty();
        let heard = hearing(&self.key(cx), cx);
        let rate = app(cx).read(cx).sequence().settings.rate;
        let at = transport(cx).read(cx).frame;
        let names: Vec<Choose> = self.voices.iter().map(|v| Choose::from(v.1.as_str())).collect();
        let on = self.voices.iter().position(|x| Some(&x.0) == self.voice.as_ref());
        let (pick, pace) = (me.clone(), me.clone());
        let why: Option<SharedString> = if none {
            Some("Download a voice first".into())
        } else if empty {
            Some("Type a text first".into())
        } else {
            None
        };
        let add_why = why.clone().or_else(|| self.making.then(|| "It is being read".into()));
        let list = (none || self.more).then(|| {
            v().pt(px(8.))
                .gap(px(4.))
                .when(none, |d| d.child(note("Voices run on this computer and are downloaded once. They read English.", cx)))
                .children(offers.iter().map(|m| offer(m, self.loading.iter().find(|l| l.1 == m.id).map(|l| (l.0, l.2)), me.clone(), cx)))
        });
        let body = v()
            .child(field(&self.text).side())
            .when(!none, |d| {
                d.child(setting(
                    "Voice",
                    select("voice", names, on, move |i, _, cx| {
                        pick.update(cx, |r, cx| {
                            r.voice = r.voices.get(i).map(|v| v.0.clone());
                            cx.notify();
                        })
                    }),
                ))
                .child(setting(
                    "Speed",
                    number("speed", self.speed).range(0.5, 2.).step(0.05).decimals(2).unit("x").default(1.).on_change(move |v, phase, _, cx| {
                        if phase != Phase::Cancel {
                            pace.update(cx, |r, cx| {
                                r.speed = v;
                                cx.notify();
                            })
                        }
                    }),
                ))
                .when(!offers.is_empty(), |d| {
                    d.child(h().child(button("more", if self.more { "Fewer voices" } else { "More voices" }).ghost().on_click(cx.listener(|r, _, _, cx| {
                        r.more = !r.more;
                        cx.notify();
                    }))))
                })
            })
            .children(list);
        let about = if empty { format!("At {}", rate.timecode(at)) } else { format!("At {}, about {:.0} s", rate.timecode(at), about(&words, self.speed).ceil()) };
        let foot = v()
            .gap(px(8.))
            .child(note(about, cx).truncate())
            .child(
                h().gap(px(8.))
                    .child(
                        button("listen", match heard {
                            Hearing::No => "Listen",
                            Hearing::Making => "Reading",
                            Hearing::Yes(_) => "Stop",
                        })
                        .off(why)
                        .on_click(cx.listener(|r, _, _, cx| r.listen(cx))),
                    )
                    .child(button("add", if self.making { "Reading" } else { "Add to the film" }).primary().off(add_why).on_click(cx.listener(|r, _, _, cx| r.add(cx)))),
            )
            .into_any_element();
        sheet("read", &self.scroll, body, Some(foot), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_faster_voice_needs_less_time() {
        let text = "one two three four five six seven eight nine ten eleven twelve thirteen";
        assert!((about(text, 1.) - 5.).abs() < 1e-9);
        assert!((about(text, 2.) - 2.5).abs() < 1e-9);
    }

    #[test]
    fn there_are_voices_to_download() {
        assert!(models::catalog().iter().any(|m| m.kind == "voice" && m.megabytes > 0.));
    }
}
