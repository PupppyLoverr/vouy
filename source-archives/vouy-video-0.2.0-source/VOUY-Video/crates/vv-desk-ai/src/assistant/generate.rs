//! Making media with a service the user connected: what, with whom, how long and how large, and what it costs.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, FocusHandle, IntoElement, Render, Window, div, prelude::*, px};
use serde_json::{Map, Value, json};
use vv_connect::providers::{Job, Provider, Task};
use vv_core::Id;
use vv_engine::JobState;
use vv_mcp::CallContext;

use crate::agents;
use crate::files::FORM;
use crate::connections;
use crate::state::{AppEvent, app};
use crate::theme::{BW, R_POP, Sizes, Theme};
use crate::ui::{
    Accept, Choose, InputEvent, Kind, Place, TextInput, Tone, button, choice, close_top, field, h, number, open_layer, property_row, segmented, select, spacer,
    toast_with, toggle, v,
};

/// What can be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Video,
    Image,
    Sound,
    Voice,
    Music,
}

const WHATS: [(What, &str, &str); 5] = [
    (What::Video, "Video", "video"),
    (What::Image, "Picture", "photo"),
    (What::Sound, "Sound", "waveform"),
    (What::Voice, "Voice", "microphone"),
    (What::Music, "Music", "music"),
];

impl What {
    fn name(self) -> &'static str {
        WHATS.iter().find(|w| w.0 == self).map_or("Video", |w| w.1)
    }

    /// The work a provider has to be able to do. With `frame`, a picture of the timeline is sent too.
    pub fn task(self, frame: bool) -> Task {
        match (self, frame) {
            (What::Video, false) => Task::TextToVideo,
            (What::Video, true) => Task::ImageToVideo,
            (What::Image, false) => Task::TextToImage,
            (What::Image, true) => Task::ImageToImage,
            (What::Sound, _) => Task::SoundEffect,
            (What::Voice, _) => Task::TextToSpeech,
            (What::Music, _) => Task::Music,
        }
    }

    fn pictures(self) -> bool {
        matches!(self, What::Video | What::Image)
    }

    fn timed(self) -> bool {
        matches!(self, What::Video | What::Sound | What::Music)
    }

    fn hint(self) -> &'static str {
        match self {
            What::Video => "What happens in it, and how it looks",
            What::Image => "What it shows, and how it looks",
            What::Sound => "The sound, for example \"heavy rain on a tin roof\"",
            What::Voice => "The words to say",
            What::Music => "Mood, instruments and speed",
        }
    }
}

/// Sizes to choose from: a name with width and height. The first is that of the timeline.
pub fn sizes(width: u32, height: u32) -> Vec<(String, u32, u32)> {
    // Services make pictures of about this size; larger ones are refused by most of them.
    let part = (1280. / width.max(height).max(1) as f64).min(1.);
    let even = |n: u32| ((n as f64 * part / 2.).round() as u32 * 2).max(16);
    let own = (even(width), even(height));
    let mut out = vec![("Like the film".to_owned(), own.0, own.1)];
    for (name, w, h) in [("Wide", 1280, 720), ("Tall", 720, 1280), ("Square", 1024, 1024)] {
        if (w, h) != own {
            out.push((name.to_owned(), w, h));
        }
    }
    out
}

/// What the tool `generate` is given.
pub struct Wish {
    pub what: What,
    pub prompt: String,
    pub provider: String,
    pub model: String,
    pub seconds: f64,
    pub size: (u32, u32),
    pub voice: String,
    /// Seconds in the timeline of the picture that is sent.
    pub frame: Option<f64>,
    /// Where the result goes on the timeline, in seconds.
    pub place: Option<f64>,
}

impl Wish {
    pub fn arguments(&self) -> Value {
        let mut m = Map::new();
        let mut put = |k: &str, v: Value| _ = m.insert(k.to_owned(), v);
        put("provider", json!(self.provider));
        put("task", json!(self.what.task(self.frame.is_some())));
        put("prompt", json!(self.prompt));
        if !self.model.is_empty() {
            put("model", json!(self.model));
        }
        if self.what.timed() {
            put("seconds", json!(self.seconds));
        }
        if self.what.pictures() {
            put("width", json!(self.size.0));
            put("height", json!(self.size.1));
        }
        if self.what == What::Voice && !self.voice.trim().is_empty() {
            put("voice", json!(self.voice.trim()));
        }
        if let Some(t) = self.frame {
            put("frame_at", json!(t));
        }
        if let Some(t) = self.place {
            put("place_at", json!(t));
        }
        Value::Object(m)
    }

    fn job(&self) -> Job {
        Job {
            task: Some(self.what.task(self.frame.is_some())),
            model: self.model.clone(),
            prompt: self.prompt.clone(),
            seconds: self.what.timed().then_some(self.seconds),
            width: self.what.pictures().then_some(self.size.0),
            height: self.what.pictures().then_some(self.size.1),
            voice: self.voice.clone(),
            ..Default::default()
        }
    }
}

struct Generate {
    focus: FocusHandle,
    /// Has the keyboard while no service can do this, so that Enter connects one.
    alone: FocusHandle,
    what: What,
    /// The kind that the hint in the field is for.
    hinted: What,
    prompt: Entity<TextInput>,
    voice: Entity<TextInput>,
    provider: Option<String>,
    model: String,
    seconds: f64,
    size: usize,
    frame: bool,
    place: bool,
}

pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let prompt = cx.new(|cx| TextInput::new(What::Video.hint(), cx).multiline().rows(5));
        cx.subscribe_in(&prompt, window, |g: &mut Generate, _, e, window, cx| match e {
            InputEvent::Submit(_) => g.start(window, cx),
            _ => cx.notify(),
        })
        .detach();
        Generate {
            focus: cx.focus_handle(),
            alone: cx.focus_handle(),
            hinted: What::Video,
            what: What::Video,
            prompt,
            voice: cx.new(|cx| TextInput::new("The usual voice", cx)),
            provider: None,
            model: String::new(),
            seconds: 5.,
            size: 0,
            frame: false,
            place: true,
        }
    });
    let focus = view.read(cx).focus.clone();
    open_layer(Kind::Dialog, Place::Upper, view.clone(), focus, window, cx);
    crate::ui::name_top("Make a picture or a clip", cx);
    view.update(cx, |g, cx| g.settle(window, cx));
}

impl Generate {
    /// Services that are set up and can do this.
    fn able(&self, cx: &App) -> Vec<Arc<dyn Provider>> {
        let task = self.what.task(self.frame && self.what.pictures());
        connections::ready_providers(cx).into_iter().filter(|p| p.info().tasks.contains(&task)).collect()
    }

    fn picked(&self, able: &[Arc<dyn Provider>]) -> Option<Arc<dyn Provider>> {
        able.iter().find(|p| Some(p.info().id) == self.provider).or_else(|| able.first()).cloned()
    }

    fn wish(&self, provider: &dyn Provider, cx: &App) -> Wish {
        let state = app(cx).read(cx);
        let s = state.sequence();
        let now = s.settings.rate.seconds(state.playhead());
        let all = sizes(s.settings.width, s.settings.height);
        let size = &all[self.size.min(all.len() - 1)];
        let info = provider.info();
        Wish {
            what: self.what,
            prompt: self.prompt.read(cx).text().trim().to_owned(),
            model: if info.models.contains(&self.model) { self.model.clone() } else { String::new() },
            provider: info.id,
            seconds: self.seconds,
            size: (size.1, size.2),
            voice: self.voice.read(cx).text().to_owned(),
            frame: (self.frame && self.what.pictures()).then_some(now),
            place: self.place.then_some(now),
        }
    }

    /// Gives the keyboard to the words, or to the sheet when no service can make this yet.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let can = !self.able(cx).is_empty();
        crate::ui::act_top(if can { "make it" } else { "connect a service" }, cx);
        if can {
            self.prompt.update(cx, |p, cx| p.focus_all(window, cx));
        } else {
            window.focus(&self.alone, cx);
        }
    }

    fn connect(window: &mut Window, cx: &mut App) {
        close_top(window, cx);
        connections::open(connections::Page::Providers, window, cx);
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(provider) = self.picked(&self.able(cx)) else { return };
        let wish = self.wish(&*provider, cx);
        if wish.prompt.is_empty() {
            return;
        }
        run(wish, window, cx);
        window.defer(cx, |window, cx| _ = close_top(window, cx));
    }
}

/// Does the work in the background. The result is shown in the footage when it is there.
fn run(wish: Wish, window: &mut Window, cx: &mut App) {
    let tools = agents::app(cx);
    let session = tools.session.clone();
    let arguments = wish.arguments();
    let short: String = wish.prompt.chars().take(40).collect();
    let title = format!("{}: {}{}", wish.what.name(), short, if wish.prompt.chars().count() > 40 { ".." } else { "" });
    let job = session.run_job(&title, "generate", move |handle| {
        let (tx, rx) = std::sync::mpsc::channel::<(f64, String)>();
        let mut call = CallContext::detached();
        call.progress = Arc::new(move |at, of, note| _ = tx.send((at / of.unwrap_or(1.), note.to_owned())));
        let stop = call.cancelled.clone();
        let result = std::thread::scope(|s| {
            let work = s.spawn(|| tools.call("user", "generate", &arguments, &call));
            let mut last = (0., "Waiting for the service".to_owned());
            while !work.is_finished() {
                if let Ok(next) = rx.recv_timeout(Duration::from_millis(200)) {
                    last = next;
                }
                if !handle.progress(last.0, &last.1) {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            work.join()
        });
        let result = result.map_err(|_| "The work ended unexpectedly.".to_owned())?;
        let words = result.content.iter().find_map(|c| if let vv_mcp::Content::Text(t) = c { Some(t.clone()) } else { None });
        if result.is_error { Err(words.unwrap_or_else(|| "The service gave no reason.".into())) } else { Ok(result.structured.unwrap_or(Value::Null)) }
    });
    let window = window.window_handle();
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { session.wait_job(job, &|_| true) }).await;
        window
            .update(cx, |_, _, cx| match done {
                Some(j) if j.state == JobState::Done => {
                    let made: Vec<Id> = j.result["made"].as_array().into_iter().flatten().filter_map(|m| m["media"].as_u64()).collect();
                    let show = made.clone();
                    app(cx).update(cx, |_, cx| cx.emit(AppEvent::RevealMedia(made)));
                    toast_with(
                        Tone::Good,
                        "It is in the footage.",
                        "Show",
                        move |_, cx| {
                            let ids = show.clone();
                            app(cx).update(cx, |s, cx| {
                                s.select_media(ids.clone(), cx);
                                cx.emit(AppEvent::RevealMedia(ids));
                            })
                        },
                        cx,
                    );
                }
                Some(j) if j.state == JobState::Failed => crate::commands::complain(j.error.unwrap_or_else(|| "The service gave no reason.".into()), cx),
                _ => {}
            })
            .ok();
    })
    .detach();
}

impl Render for Generate {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, sz) = (*Theme::get(cx), *Sizes::get(cx));
        let able = self.able(cx);
        let picked = self.picked(&able);
        if self.hinted != self.what {
            self.hinted = self.what;
            let hint = self.what.hint();
            self.prompt.update(cx, |p, cx| p.set_placeholder(hint, cx));
        }
        let on = WHATS.iter().position(|w| w.0 == self.what).unwrap_or(0);
        let me = cx.entity();
        let change = |f: fn(&mut Generate, usize)| {
            let me = me.clone();
            move |i: usize, window: &mut Window, cx: &mut App| {
                me.update(cx, |g, cx| {
                    let was = g.able(cx).is_empty();
                    f(g, i);
                    if g.able(cx).is_empty() != was {
                        g.settle(window, cx);
                    }
                    cx.notify();
                })
            }
        };
        let kinds = segmented("what", WHATS.iter().map(|w| choice(w.1)).collect(), on, change(|g, i| g.what = WHATS[i].0)).wide();
        let body = sz
            .body
            .on(v())
            .w(FORM + px(90.))
            .p(px(20.))
            .gap(px(8.))
            .rounded(R_POP)
            .bg(t.pop)
            .border(BW)
            .border_color(t.line2)
            .shadow(t.shadow_pop.boxes())
            .text_color(t.text)
            .child(sz.title.on(div()).child("Make a picture or a clip"))
            .child(div().py(px(4.)).child(kinds));
        let cancel = || button("cancel", "Cancel").key("Esc").on_click(|_, window, cx| window.defer(cx, |window, cx| _ = close_top(window, cx)));
        let Some(provider) = picked else {
            let kind = match self.what {
                What::Voice => "a voice",
                What::Image => "a picture",
                What::Video => "a video",
                What::Sound => "a sound",
                What::Music => "music",
            };
            let back = self.frame && self.what.pictures();
            let why = if back {
                "No connected service can start from a picture.".to_owned()
            } else {
                format!("No service is connected that can make {kind}. Add a key for one in the settings, and it can be used here.")
            };
            let body = body.key_context("Dialog").track_focus(&self.alone).on_action(|_: &Accept, window, cx| window.defer(cx, Self::connect));
            return body.child(div().text_color(t.dim).child(why)).child(
                h().pt(px(12.))
                    .gap(px(8.))
                    .child(spacer())
                    .child(cancel())
                    .when(back, |d| {
                        d.child(button("without", "Go on without a picture").on_click(cx.listener(|g, _, window, cx| {
                            g.frame = false;
                            g.settle(window, cx);
                            cx.notify();
                        })))
                    })
                    .child(button("connect", "Connect a service").primary().key("Enter").on_click(|_, window, cx| Self::connect(window, cx))),
            );
        };
        let info = provider.info();
        let wish = self.wish(&*provider, cx);
        let cost = provider.estimate(&wish.job()).unwrap_or_else(|| info.pricing.clone());
        let ready = !wish.prompt.is_empty();
        let names: Vec<(String, String)> = able.iter().map(|p| p.info()).map(|i| (i.id, i.name)).collect();
        let who = names.iter().position(|n| n.0 == info.id);
        let choices = names.iter().map(|n| Choose { label: n.1.clone().into(), ..Default::default() }).collect();
        let to = cx.entity();
        let services = select("provider", choices, who, move |i, _, cx| {
            let id = names[i].0.clone();
            to.update(cx, |g, cx| {
                g.provider = Some(id);
                g.model.clear();
                cx.notify();
            })
        });
        let models = info.models.clone();
        let mut list = vec![Choose { label: "The usual model".into(), ..Default::default() }];
        list.extend(models.iter().map(|m| Choose { label: m.clone().into(), ..Default::default() }));
        let model_on = models.iter().position(|m| *m == self.model).map_or(0, |i| i + 1);
        let to = cx.entity();
        let model = select("model", list, Some(model_on), move |i, _, cx| {
            let m = i.checked_sub(1).and_then(|i| models.get(i).cloned()).unwrap_or_default();
            to.update(cx, |g, cx| {
                g.model = m;
                cx.notify();
            })
        });
        let state = app(cx).read(cx);
        let s = state.sequence();
        let list = sizes(s.settings.width, s.settings.height);
        let size_choices =
            list.iter().map(|x| Choose { label: x.0.clone().into(), note: Some(format!("{} × {}", x.1, x.2).into()), ..Default::default() }).collect();
        let time = s.settings.rate.timecode(state.playhead());
        let has_picture = s.duration() > 0;
        let to = cx.entity();
        let length = number("seconds", self.seconds).range(1., 300.).step(1.).decimals(1).unit("s").width(px(90.)).on_change(move |n, _, _, cx| {
            to.update(cx, |g, cx| {
                g.seconds = n;
                cx.notify();
            })
        });
        let switch = |id: &'static str, on: bool, label: String, f: fn(&mut Generate, bool)| {
            let me = me.clone();
            property_row(id, label.clone()).value(toggle(id, on).label(label).on_change(move |on, window, cx| {
                me.update(cx, |g, cx| {
                    let was = g.able(cx).is_empty();
                    f(g, on);
                    if g.able(cx).is_empty() != was {
                        g.settle(window, cx);
                    }
                    cx.notify();
                })
            }))
        };
        let what = self.what;
        body.child(field(&self.prompt))
            .child(property_row("service", "Service").value(services))
            .when(!info.models.is_empty(), |d| d.child(property_row("model-row", "Model").value(model)))
            .when(what.timed(), |d| d.child(property_row("length-row", "Length").value(length)))
            .when(what.pictures(), |d| {
                d.child(property_row("size-row", "Size").value(select("size", size_choices, Some(self.size.min(list.len() - 1)), change(|g, i| g.size = i))))
            })
            .when(what == What::Voice, |d| d.child(property_row("voice-row", "Voice").value(div().w(px(200.)).child(field(&self.voice)))))
            .when(what.pictures() && has_picture, |d| {
                d.child(switch("frame", self.frame, format!("{} the picture at {time}", if what == What::Video { "Start from" } else { "Change" }), |g, on| {
                    g.frame = on
                }))
            })
            .child(switch("place", self.place, format!("Put it in the film at {time}"), |g, on| g.place = on))
            .child(div().pt(px(4.)).text_color(t.dim).child(cost))
            .child(h().pt(px(12.)).gap(px(8.)).child(spacer()).child(cancel()).child(
                button("start", "Make it")
                    .primary()
                    .key("Enter")
                    .off((!ready).then(|| "Say first what it should be".into()))
                    .on_click(cx.listener(|g, _, window, cx| g.start(window, cx))),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_fits_the_kind_is_sent() {
        let mut w = Wish {
            what: What::Voice,
            prompt: "Hello".into(),
            provider: "elevenlabs".into(),
            model: String::new(),
            seconds: 5.,
            size: (1280, 720),
            voice: " Anna ".into(),
            frame: None,
            place: Some(2.5),
        };
        assert_eq!(w.arguments(), json!({ "provider": "elevenlabs", "task": "text_to_speech", "prompt": "Hello", "voice": "Anna", "place_at": 2.5 }));
        w.what = What::Video;
        w.frame = Some(1.);
        w.place = None;
        w.model = "gen4".into();
        assert_eq!(
            w.arguments(),
            json!({ "provider": "elevenlabs", "task": "image_to_video", "prompt": "Hello", "model": "gen4", "seconds": 5., "width": 1280, "height": 720, "frame_at": 1. })
        );
    }

    #[test]
    fn sizes_start_with_the_shape_of_the_timeline() {
        let s = sizes(3840, 2160);
        assert_eq!((s[0].1, s[0].2), (1280, 720));
        assert_eq!(s.len(), 3, "the same size is not offered twice");
        assert_eq!(sizes(1080, 1350)[0], ("Like the film".into(), 1024, 1280));
    }
}
