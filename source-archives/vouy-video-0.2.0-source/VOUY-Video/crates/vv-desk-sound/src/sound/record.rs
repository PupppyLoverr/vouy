//! Recording a voice: a level check, a countdown, and recording while the film plays.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, Global, IntoElement, MouseButton, MouseDownEvent, Pixels, Point, Render, SharedString, UniformListScrollHandle, Window,
    canvas, div, fill, point, prelude::*, px, size,
};
use vv_core::edit::{NewClip, Placement};
use vv_core::model::{Content, MediaItem, Project, TrackKind, TrackRole};
use vv_core::{Command, Id};
use vv_engine::Session;

use super::audition::{Hearing, audition, hearing, read_file};
use super::capture::{Capture, NO_INPUT, devices, save};
use super::place::Draft;
use super::{length, note, setting};
use crate::names::length_name;
use crate::state::{AppEvent, app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, Item, PeakHold, Place, Tone, button, h, icon_button, item, list_row, menu_button, meter_place, open_menu, peak_dot, select, toast, toggle, v, virtual_list};

/// The longest recording in seconds. It is held in memory until it is over.
const LONGEST: f64 = 1800.;

/// Starts or stops a recording from anywhere.
pub fn record_now(cx: &mut App) {
    let r = recorder(cx);
    r.update(cx, |r, cx| r.press(cx));
}

#[derive(Clone, Debug, PartialEq)]
struct Take {
    name: String,
    path: PathBuf,
    seconds: f64,
    /// Where in the film it was spoken. Unknown for a recording that the film does not use.
    start: Option<i64>,
    /// Seconds at the head of the file from before the film moved.
    lead: f64,
    media: Option<Id>,
}

enum Stage {
    Idle,
    Opening,
    /// The moment when the countdown is over.
    Counting(Instant),
    Recording(Instant),
    Saving,
}

/// The one recorder of the app. It goes on when another page is opened.
pub struct Recorder {
    names: Option<Rc<Vec<String>>>,
    device: Option<String>,
    capture: Option<Capture>,
    stage: Stage,
    countdown: u64,
    /// Whether the film plays, and is heard, while recording.
    play: bool,
    quiet: bool,
    /// Puts each take into the film at once.
    place: bool,
    start: i64,
    leads: Vec<f64>,
    was_muted: bool,
    takes: Vec<Take>,
    problem: Option<String>,
    /// Bumped when the microphone changes, so that an old loop ends.
    turn: usize,
    level: Entity<Level>,
}

/// How loud the microphone is. A view of its own, because it moves all the time.
pub struct Level(PeakHold);

struct Shared(Entity<Recorder>);

impl Global for Shared {}

pub fn recorder(cx: &mut App) -> Entity<Recorder> {
    if let Some(r) = cx.try_global::<Shared>() {
        return r.0.clone();
    }
    let r = cx.new(|cx| {
        cx.subscribe(&app(cx), |r: &mut Recorder, _, e: &AppEvent, cx| {
            // Takes belong to one project.
            if matches!(e, AppEvent::Opened) {
                r.takes = takes_of(&app(cx).read(cx).project);
                cx.notify();
            }
        })
        .detach();
        Recorder {
            names: None,
            device: None,
            capture: None,
            stage: Stage::Idle,
            countdown: 3,
            play: true,
            quiet: false,
            place: true,
            start: 0,
            leads: vec![],
            was_muted: false,
            takes: takes_of(&app(cx).read(cx).project),
            problem: None,
            turn: 0,
            level: cx.new(|_| Level(PeakHold::default())),
        }
    });
    cx.set_global(Shared(r.clone()));
    r.update(cx, |r, cx| r.look(cx));
    r
}

/// Where recordings go: next to the project file, or with the app's own data before the project was saved.
fn folder(s: &Session) -> PathBuf {
    match s.path().as_deref().and_then(Path::parent) {
        Some(d) => d.join("Recorded voice"),
        None => s.folders().library().join("recorded-voice"),
    }
}

/// The first name that no file has.
fn free_name(dir: &Path) -> (String, PathBuf) {
    let of = |i: usize| (format!("Voice {i}"), dir.join(format!("Voice {i}.wav")));
    (1..).map(of).find(|(_, p)| !p.exists()).unwrap_or_else(|| of(0))
}

/// The usual distance between the recording and the film. Single late readings do not count.
fn middle(leads: &[f64]) -> f64 {
    let mut v = leads.to_vec();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.)
}

impl Recorder {
    /// Looks which microphones there are.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.names = None;
        self.problem = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let names = cx.background_executor().spawn(async { devices() }).await;
            this.update(cx, |r, cx| {
                if r.device.as_ref().is_some_and(|d| !names.contains(d)) {
                    r.device = None;
                }
                r.names = Some(Rc::new(names));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn busy(&self) -> bool {
        !matches!(self.stage, Stage::Idle)
    }

    fn off(&mut self, cx: &mut Context<Self>) {
        self.turn += 1;
        self.capture = None;
        self.level.update(cx, |l, cx| {
            l.0 = PeakHold::default();
            cx.notify();
        });
        cx.notify();
    }

    /// Switches the microphone on, then does `then`.
    fn on(&mut self, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        if self.capture.is_some() {
            return then(self, cx);
        }
        self.problem = None;
        self.stage = Stage::Opening;
        self.turn += 1;
        let (turn, name) = (self.turn, self.device.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let made = cx.background_executor().spawn(async move { Capture::open(name) }).await;
            this.update(cx, |r, cx| {
                if r.turn != turn {
                    return;
                }
                r.stage = Stage::Idle;
                match made {
                    Ok(c) => {
                        r.capture = Some(c);
                        r.follow(cx);
                        then(r, cx);
                    }
                    Err(e) => r.problem = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Feeds the level, and measures how the recording lies against the film.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let turn = self.turn;
        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                let go = this.update(cx, |r, cx| {
                    let Some(c) = r.capture.as_ref().filter(|_| r.turn == turn) else { return false };
                    let (peak, error) = (c.peak(), c.error());
                    let dt = last.elapsed().as_secs_f32();
                    last = Instant::now();
                    r.level.update(cx, |l, cx| {
                        l.0.feed(peak, dt);
                        cx.notify();
                    });
                    if let Some(e) = error {
                        r.problem = Some(format!("The microphone stopped. {e}"));
                        if matches!(r.stage, Stage::Recording(_)) {
                            r.stop(cx);
                        }
                        r.off(cx);
                        return false;
                    }
                    r.tick(cx);
                    true
                });
                if !go.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        match self.stage {
            Stage::Counting(until) if Instant::now() >= until => self.begin(cx),
            Stage::Counting(_) => cx.notify(),
            Stage::Recording(_) if self.capture.as_ref().is_some_and(|c| c.seconds() >= LONGEST) => {
                self.stop(cx);
                toast(Tone::Info, "The recording was stopped after 30 minutes and is kept.", cx);
            }
            Stage::Recording(_) => {
                let t = transport(cx);
                let t = t.read(cx);
                if let Some(c) = self.capture.as_ref().filter(|_| self.play && t.playing && t.frame > self.start) {
                    let fps = app(cx).read(cx).sequence().settings.rate.fps();
                    let (sound, delay) = (c.seconds(), c.delay());
                    // What is in the file and still on its way, against what the film has shown.
                    self.leads.push(sound + delay - (t.frame - self.start) as f64 / fps);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// The record button: starts, or stops what is going on.
    pub fn press(&mut self, cx: &mut Context<Self>) {
        match self.stage {
            Stage::Idle => self.on(
                |r, cx| {
                    let t = transport(cx);
                    t.update(cx, |t, cx| t.pause(cx));
                    let a = audition(cx);
                    a.update(cx, |a, cx| a.stop(cx));
                    r.stage = Stage::Counting(Instant::now() + Duration::from_secs(r.countdown));
                    cx.notify();
                },
                cx,
            ),
            Stage::Counting(_) => {
                self.stage = Stage::Idle;
                cx.notify();
            }
            Stage::Recording(_) => self.stop(cx),
            Stage::Opening | Stage::Saving => {}
        }
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &self.capture else { return };
        let t = transport(cx);
        self.start = t.read(cx).frame;
        self.leads.clear();
        c.begin();
        self.stage = Stage::Recording(Instant::now());
        if self.play && app(cx).read(cx).sequence().duration() > 0 {
            self.was_muted = t.read(cx).muted;
            let quiet = self.quiet;
            t.update(cx, |t, cx| {
                if quiet {
                    t.set_muted(true, cx);
                }
                t.play(1., cx);
            });
        }
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &self.capture else { return };
        let (rate, channels, samples) = (c.rate, c.channels, c.finish());
        if self.play {
            let (t, quiet, muted) = (transport(cx), self.quiet, self.was_muted);
            t.update(cx, |t, cx| {
                t.pause(cx);
                if quiet {
                    t.set_muted(muted, cx);
                }
            });
        }
        let seconds = samples.len() as f64 / channels as f64 / rate as f64;
        let lead = middle(&self.leads).clamp(0., (seconds - 0.1).max(0.));
        if seconds < 0.2 {
            self.stage = Stage::Idle;
            self.problem = Some("The microphone gave no sound.".into());
            return self.off(cx);
        }
        self.stage = Stage::Saving;
        let (start, place, me) = (self.start, self.place, cx.entity());
        app(cx).update(cx, |s, cx| {
            s.run(
                move |session| {
                    let (name, path) = free_name(&folder(session));
                    save(&path, samples, channels, rate).map(|_| Take { name, path, seconds, start: Some(start), lead, media: None })
                },
                move |_, take, cx| {
                    me.update(cx, |r, cx| {
                        r.stage = Stage::Idle;
                        match take {
                            Ok(take) => {
                                r.takes.insert(0, take);
                                if place {
                                    // The project is still being updated here.
                                    let me = cx.entity();
                                    cx.defer(move |cx| me.update(cx, |r, cx| r.use_take(0, cx)));
                                }
                            }
                            Err(e) => toast(Tone::Bad, e, cx),
                        }
                        // The microphone is only on while it is needed.
                        r.off(cx);
                    })
                },
                cx,
            )
        });
        cx.notify();
    }

    /// Puts a take where it was spoken, in place of what other takes say there.
    fn use_take(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(mut take) = self.takes.get(i).cloned() else { return };
        take.start.get_or_insert(app(cx).read(cx).playhead());
        let others: Vec<Id> = self.takes.iter().filter_map(|t| t.media).collect();
        let me = cx.entity();
        app(cx).update(cx, |s, cx| {
            s.run(
                move |session| {
                    let m = vv_engine::media::describe(&take.path)?;
                    let mut d = Draft::new(&session.project());
                    let clip = use_take(&mut d, m, &take, &others)?;
                    Ok::<_, String>((d.commands, clip, d.project))
                },
                move |s, made, cx| match made {
                    Ok((list, clip, p)) => {
                        let media = p.active().find_clip(clip).and_then(|(_, c)| if let Content::Media { media } = c.content { Some(media) } else { None });
                        if !list.is_empty() && s.edit_all("Record a voice", list, cx).is_none() {
                            return;
                        }
                        s.set_clips(vec![clip], cx);
                        me.update(cx, |r, cx| {
                            if let Some(t) = r.takes.get_mut(i) {
                                t.media = media;
                            }
                            cx.notify();
                        });
                    }
                    Err(e) => toast(Tone::Bad, e, cx),
                },
                cx,
            )
        });
    }

    fn forget(&mut self, i: usize, cx: &mut Context<Self>) {
        self.takes.remove(i);
        cx.notify();
    }
}

/// How near to the beginning of a take the next one begins when it is the same words again.
const AGAIN: f64 = 1.;

/// Puts a take in the film. A take that began at the same place is replaced as a whole. Of one that began earlier only what
/// is spoken again is replaced, so that one sentence can be said anew. All takes stay on one track.
fn use_take(d: &mut Draft, m: vv_core::model::MediaItem, take: &Take, others: &[Id]) -> Result<Id, String> {
    let media_of = |c: &vv_core::model::Clip| if let Content::Media { media } = c.content { Some(media) } else { None };
    let own = d.project.media.iter().find(|x| x.path == m.path).map(|x| x.id);
    let q = d.project.active();
    let rate = q.settings.rate;
    let start = take.start.ok_or("The take has no place in the film.")?;
    let long = rate.frames(take.seconds - take.lead).max(1);
    let end = start + long;
    let of_takes = |c: &vv_core::model::Clip| media_of(c).is_some_and(|m| others.contains(&m) || Some(m) == own);
    if let Some((_, c)) = q.clips().find(|(_, c)| own.is_some() && media_of(c) == own && c.enabled && c.duration >= long - 2) {
        return Ok(c.id);
    }
    let there = |t: &vv_core::Track| t.clips.iter().filter(|c| c.start < end && c.end() > start).cloned().collect::<Vec<_>>();
    let track = q.tracks_of(TrackKind::Audio).filter(|t| !t.locked).find(|t| {
        let there = there(t);
        !there.is_empty() && there.iter().all(|c| of_takes(c))
    });
    let track = track.map(|t| t.id);
    let near = rate.frames(AGAIN);
    let gone: Vec<Id> = (q.clips())
        .filter(|(t, c)| of_takes(c) && (media_of(c) == own || c.start < end && c.end() > start && ((c.start - start).abs() <= near || Some(t.id) != track)))
        .map(|(_, c)| c.id)
        .collect();
    if !gone.is_empty() {
        d.run(Command::RemoveClips { ids: gone, ripple: false, linked: false })?;
    }
    let Some(track) = track else { return d.add_part(m, start, take.lead, 0., TrackRole::Voice) };
    let media = d.take_in(m)?;
    let clip = NewClip { src_in: take.lead, duration: Some(long), ..NewClip::new(Content::Media { media }, start) };
    d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })
}

/// The takes of a film that was opened: its recordings, the newest first.
fn takes_of(p: &Project) -> Vec<Take> {
    let of = |m: &MediaItem| {
        let path = PathBuf::from(&m.path);
        let kept = path.parent().and_then(|d| d.file_name()).is_some_and(|d| ["Recorded voice", "recorded-voice", "voice-overs"].iter().any(|n| d.eq_ignore_ascii_case(n)));
        let clip = || p.active().clips().map(|c| c.1).find(|c| matches!(c.content, Content::Media { media } if media == m.id));
        (kept && m.info.has_audio).then(|| {
            let clip = clip();
            Take {
                name: path.file_stem().map_or_else(|| m.name.clone(), |n| n.to_string_lossy().into_owned()),
                path,
                seconds: m.info.duration,
                start: clip.map(|c| c.start),
                lead: clip.map_or(0., |c| c.src_in),
                media: Some(m.id),
            }
        })
    };
    p.media.iter().rev().filter_map(|m| of(m)).collect()
}

/// What a level of the microphone means for a recording.
fn heard(peak: f32) -> &'static str {
    match peak {
        p if p > -1. => "Too loud",
        p if p > -20. => "Good",
        p if p > -50. => "Quiet",
        _ => "Silent",
    }
}

impl Render for Level {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let m = self.0;
        let (level, peak) = (m.level[0].max(m.level[1]), m.peak[0].max(m.peak[1]));
        h().gap(px(8.))
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let w = b.size.width;
                        let bar = |from: f32, to: f32| Bounds::new(point(b.left() + w * from, b.top()), size(w * (to - from).max(0.), b.size.height));
                        let (limit, to) = (meter_place(0.), meter_place(level).clamp(0., 1.));
                        window.paint_quad(fill(b, t.raise));
                        window.paint_quad(fill(bar(0., to.min(limit)), t.wave[0]));
                        if to > limit {
                            window.paint_quad(fill(bar(limit, to), t.peak));
                        }
                        if peak > -60. {
                            let x = b.left() + w * meter_place(peak).clamp(0., 1.);
                            window.paint_quad(fill(Bounds::new(point(x - px(2.), b.top()), size(px(2.), b.size.height)), if peak > 0. { t.peak } else { t.text }));
                        }
                    },
                )
                .w(px(72.))
                .h(z.h_meter),
            )
            .child(z.label.on(div()).w(px(52.)).text_right().text_color(t.dim).child(heard(peak)))
    }
}

/// The page. All it shows belongs to the [`Recorder`].
pub struct Record {
    recorder: Entity<Recorder>,
    scroll: UniformListScrollHandle,
}

impl Record {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let recorder = recorder(cx);
        cx.observe(&recorder, |_, _, cx| cx.notify()).detach();
        let a = audition(cx);
        cx.observe(&a, |_, _, cx| cx.notify()).detach();
        Self { recorder, scroll: UniformListScrollHandle::new() }
    }

    fn takes(&self, cx: &mut Context<Self>) -> AnyElement {
        let r = self.recorder.read(cx);
        let takes = Rc::new(r.takes.clone());
        if takes.is_empty() {
            let s = &app(cx).read(cx).session;
            let text = if s.path().is_some() {
                "Takes are kept in the folder Recorded voice next to the film."
            } else {
                "Save the film first to keep takes next to it. Until then they are kept with the app's data."
            };
            return note(text, cx).px(px(8.)).into_any_element();
        }
        let me = self.recorder.clone();
        virtual_list("takes", takes.len(), &self.scroll, move |i, _, cx| {
            let take = &takes[i];
            let s = app(cx).read(cx);
            let used = s.sequence().clips().any(|(_, c)| c.enabled && matches!(c.content, Content::Media { media } if Some(media) == take.media));
            let key: SharedString = take.path.display().to_string().into();
            let heard = hearing(&key, cx);
            let path = take.path.clone();
            let (choose, drop) = (me.clone(), me.clone());
            let hear = move |cx: &mut App| {
                let path = path.clone();
                let a = audition(cx);
                a.update(cx, |a, cx| a.toggle(key.clone(), 0., move || read_file(&path), cx));
            };
            let click = hear.clone();
            let menu = std::rc::Rc::new(move |at: Point<Pixels>, window: &mut Window, cx: &mut App| {
                let (hear, choose, drop) = (hear.clone(), choose.clone(), drop.clone());
                let items: Vec<Item> = vec![
                    item("Hear it", move |_, cx| hear(cx)).into(),
                    item("Use it in the film", move |_, cx| choose.update(cx, |r, cx| r.use_take(i, cx))).off(used.then(|| "It is in the film".into())).into(),
                    Item::Line,
                    item("Take it off this list", move |_, cx| drop.update(cx, |r, cx| r.forget(i, cx))).note("The file stays").into(),
                ];
                open_menu(Place::At(at), items, window, cx);
            });
            let right = menu.clone();
            div()
                .id(("take", i))
                .w_full()
                .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| right(e.position, window, cx))
                .child(
                    list_row(("take-row", i), take.name.clone())
                        .fact(if used { format!("In the film, {}", length(take.seconds)) } else { length(take.seconds) })
                        .chosen(used)
                        .trailing(icon_button(("hear", i), if heard == Hearing::No { "play" } else { "stop" }).ghost().tip(if heard == Hearing::No { "Hear it" } else { "Stop" }).on_click(move |_, _, cx| click(cx)))
                        .trailing(menu_button(("more", i)).tip("More").on_open(move |b, window, cx| menu(b.bottom_left(), window, cx))),
                )
        })
    }
}

impl Render for Record {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let me = self.recorder.clone();
        let r = self.recorder.read(cx);
        let (busy, on) = (r.busy(), r.capture.is_some());
        let film = app(cx).read(cx).sequence().duration() > 0;
        let wait_why: Option<SharedString> = busy.then(|| "It is recording".into());
        let none = r.names.as_ref().is_none_or(|n| n.is_empty());
        let why: Option<SharedString> = match (&r.names, &r.stage) {
            (None, _) => Some("Looking for microphones".into()),
            (Some(n), _) if n.is_empty() => Some("No microphone was found".into()),
            (_, Stage::Saving) => Some("The recording is being saved".into()),
            (_, Stage::Opening) => Some("The microphone is starting".into()),
            _ => None,
        };
        let device: AnyElement = match &r.names {
            None => note("Looking", cx).into_any_element(),
            Some(n) if n.is_empty() => {
                let again = me.clone();
                button("again", "Look again").ghost()
                    .on_click(move |_, _, cx| {
                        again.update(cx, |r, cx| {
                            r.off(cx);
                            r.look(cx);
                        })
                    })
                    .into_any_element()
            }
            Some(n) => {
                let names = n.clone();
                let on = r.device.as_ref().map_or(Some(0), |d| n.iter().position(|x| x == d));
                let pick = me.clone();
                let mut list: Vec<Choose> = n.iter().map(|n| Choose::from(n.as_str())).collect();
                list.push("Look again".into());
                select("device", list, on, move |i, _, cx| {
                    pick.update(cx, |r, cx| {
                        let was = r.capture.is_some();
                        r.off(cx);
                        match names.get(i) {
                            Some(n) => r.device = Some(n.clone()),
                            None => return r.look(cx),
                        }
                        if was {
                            r.on(|_, _| {}, cx);
                        }
                    })
                })
                .off(wait_why.clone())
                .into_any_element()
            }
        };
        let (big, text): (SharedString, &'static str) = match &r.stage {
            Stage::Idle | Stage::Opening => ("".into(), "Record"),
            Stage::Counting(until) => (format!("{}", (until.saturating_duration_since(Instant::now()).as_secs_f32()).ceil().max(1.)).into(), "Cancel"),
            Stage::Recording(from) => (length_name(from.elapsed().as_secs_f64().floor()).into(), "Stop"),
            Stage::Saving => ("".into(), "Saving"),
        };
        let live = matches!(r.stage, Stage::Recording(_));
        let set = |f: fn(&mut Recorder, bool)| {
            let me = me.clone();
            move |on: bool, _: &mut Window, cx: &mut App| {
                me.update(cx, |r, cx| {
                    f(r, on);
                    cx.notify();
                })
            }
        };
        const WAITS: [(u64, &str); 4] = [(0, "At once"), (3, "3 s"), (5, "5 s"), (10, "10 s")];
        let (wait, press, check) = (me.clone(), me.clone(), me.clone());
        v().size_full()
            .child(
                v().flex_none()
                    .child(setting("Microphone", device))
                    .child(setting(
                        "Level",
                        if on {
                            r.level.clone().into_any_element()
                        } else {
                            button("check", "Check it").ghost()
                                .off(if none { Some("No microphone was found".into()) } else { wait_why })
                                .on_click(move |_, _, cx| check.update(cx, |r, cx| r.on(|_, _| {}, cx)))
                                .into_any_element()
                        },
                    ))
                    .child(setting(
                        "Count down",
                        select("wait", WAITS.iter().map(|w| w.1.into()).collect(), WAITS.iter().position(|w| w.0 == r.countdown), move |i, _, cx| {
                            wait.update(cx, |r, cx| {
                                r.countdown = WAITS[i].0;
                                cx.notify();
                            })
                        }),
                    ))
                    .child(setting("Play the film", toggle("play", r.play).on_change(set(|r, on| r.play = on))))
                    .child(setting(
                        "With its sound",
                        toggle("loud", r.play && !r.quiet).off((!r.play).then(|| "The film does not play along".into())).on_change(set(|r, on| r.quiet = !on)),
                    ))
                    .child(setting("Put it in the film", toggle("place", r.place).on_change(set(|r, on| r.place = on))))
                    .children(r.problem.clone().map(|e| note(e, cx).text_color(t.text).py(px(8.))))
                    .children(r.names.as_ref().filter(|n| n.is_empty() && r.problem.is_none()).map(|_| note(NO_INPUT, cx).py(px(8.)))),
            )
            .child(div().flex_1().min_h_0().py(px(8.)).mx(px(-8.)).child(self.takes(cx)))
            .child(
                h().flex_none()
                    .pt(px(8.))
                    .gap(px(12.))
                    .child(button("record", text).primary().command("sound.record_now").off(why).on_click(move |_, _, cx| press.update(cx, |r, cx| r.press(cx))))
                    .when(live, |d| d.child(peak_dot(cx)))
                    .child(z.time.on(div()).text_color(t.text).child(big))
                    .when(!busy, |d| d.child(note(if film { "From the playhead" } else { "The film is empty" }, cx).min_w_0().truncate())),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::tape::tests::with_tone;

    #[test]
    fn a_late_reading_does_not_move_a_take() {
        assert_eq!(middle(&[0.12, 0.11, 0.9, 0.12, 0.1]), 0.12);
        assert_eq!(middle(&[]), 0.);
    }

    #[test]
    fn a_level_is_told_in_a_word() {
        assert_eq!([-0.5, -10., -30., -90.].map(heard), ["Too loud", "Good", "Quiet", "Silent"]);
    }

    #[test]
    fn names_of_takes_count_up() {
        let dir = std::env::temp_dir().join(format!("vouy-takes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&dir).0, "Voice 1");
        std::fs::write(dir.join("Voice 1.wav"), b"").unwrap();
        assert_eq!(free_name(&dir).0, "Voice 2");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_new_take_replaces_what_it_says_again_and_stays_on_one_track() {
        let (e, _, _, dir) = with_tone("takes");
        let m = e.project().media[0].as_ref().clone();
        let fps = e.project().active().settings.rate.fps();
        let at = |s: f64| 100 + (s * fps).round() as i64;
        let make = |n: &str, start: i64, seconds: f64| {
            let mut m = MediaItem { path: dir.join("Recorded voice").join(n).display().to_string(), ..m.clone() };
            m.info.duration = seconds;
            (Take { name: n.into(), path: m.path.clone().into(), seconds, start: Some(start), lead: 0., media: None }, m)
        };
        let mut d = Draft::new(e.project());
        let mut takes: Vec<Id> = vec![];
        let mut speak = |d: &mut Draft, t: &(Take, MediaItem)| {
            let clip = use_take(d, t.1.clone(), &t.0, &takes).unwrap();
            takes.push(d.project.media.iter().find(|m| m.path == t.1.path).unwrap().id);
            clip
        };
        let heard = |d: &Draft| {
            let q = d.project.active();
            let mut all: Vec<_> = q.clips().filter(|(_, c)| c.start >= 100).map(|(t, c)| (c.start, c.end(), t.id, c.id)).collect();
            all.sort();
            assert!(all.iter().all(|c| c.2 == all[0].2), "all on one track");
            all.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>()
        };
        let (one, two, three) = (make("1.wav", 100, 6.), make("2.wav", 104, 5.), make("3.wav", at(2.), 1.));
        speak(&mut d, &one);
        speak(&mut d, &two);
        assert_eq!(heard(&d), [(104, 104 + (5. * fps).round() as i64)], "the same words again");
        speak(&mut d, &three);
        assert_eq!(heard(&d).len(), 3, "one sentence of it anew");
        let first = speak(&mut d, &one);
        assert_eq!(heard(&d).first().map(|c| c.0), Some(100));
        assert_eq!(speak(&mut d, &one), first, "it is there already");
        assert_eq!(takes_of(&d.project).len(), 3, "opened again, the film still has its takes");
        std::fs::remove_dir_all(dir).ok();
    }
}
