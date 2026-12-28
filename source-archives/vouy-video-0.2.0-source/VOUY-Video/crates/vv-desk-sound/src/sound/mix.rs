//! Tasks that look at several clips: one loudness, music under speech, beats, and clips that belong together in time.

use std::sync::Arc;

use gpui::{App, AppContext, Context, Entity, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_core::edit::{Placement, Target};
use vv_core::model::{Clip, Content, Project, TrackKind};
use vv_core::{Command, Id, Rate, Value};
use vv_engine::Session;
use vv_engine::ai::{Plan, planners};

use super::place::{Draft, chosen, sounds};
use super::review::{Closed, Review};
use super::sheet;
use crate::mixer::{automation, loudness, tape};
use crate::state::{AppState, app};
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, Phase, Scroller, Tone, button, h, number, select, toast, toast_with, v};

const BEAT: &str = "Beat";
const BAR: &str = "Bar";
/// Below this the sounds do not have enough in common to line them up.
const SURE: f64 = 0.3;
/// Below this the person is asked to listen.
const DOUBT: f64 = 0.6;
/// How clear a beat has to be for a sound to count as music.
const MUSIC: f64 = 0.3;
const TRUE_PEAK: f64 = -1.;

/// How loud a clip is in LUFS, with its effects and volume but without fades, and its true peak.
fn loudness_of(p: &Project, clip: Id) -> Option<(f64, f64)> {
    let q = p.active();
    let c = q.find_clip(clip)?.1.clone();
    let mut p = tape::only(p, q.id, &Target::ClipAudio { id: clip }, tape::Spot::Before(0))?;
    let q = p.sequences.iter_mut().find(|s| s.id == q.id)?;
    let q = Arc::make_mut(q);
    let t = q.tracks.iter_mut().find(|t| t.clips.iter().any(|x| x.id == clip))?;
    let own = Arc::make_mut(Arc::make_mut(t).clips.first_mut()?);
    own.start = 0;
    own.audio.effects = c.audio.effects.clone();
    own.audio.params = c.audio.params.iter().filter(|(k, _)| k.as_str() == "volume").map(|(k, v)| (k.clone(), v.clone())).collect();
    let id = q.id;
    // Pictures do not matter here, and they would make the sequence as long as the film.
    q.tracks.retain(|t| t.kind == TrackKind::Audio && t.clips.iter().any(|x| x.id == clip));
    let m = loudness::measure(&p, id, &|_| true)?;
    Some((m.result.integrated, m.result.true_peak))
}

/// The change in dB for each clip that brings them all to one loudness. `None` means their average. Silent clips stay.
fn changes(heard: &[(f64, f64)], target: Option<f64>) -> Vec<f64> {
    let loud = |h: &&(f64, f64)| h.0 > -65.;
    let count = heard.iter().filter(loud).count().max(1) as f64;
    let target = target.unwrap_or_else(|| heard.iter().filter(loud).map(|h| h.0).sum::<f64>() / count);
    heard.iter().map(|h| if loud(&h) { (target - h.0).min((TRUE_PEAK - h.1).max(0.)) } else { 0. }).collect()
}

/// Commands that turn a clip up or down by `by` dB. Keyframes move together.
fn turn(c: &Clip, by: f64) -> Vec<Command> {
    let old = automation::param(&c.audio, "volume");
    if old.keys.is_empty() {
        let value = ((old.value.num() + by).clamp(-60., 12.) * 10.).round() / 10.;
        return vec![Command::SetParam { clip: c.id, path: "audio.volume".into(), value: Value::Num(value) }];
    }
    let keys = automation::shifted(&old, by, (-60., 12.));
    automation::replace(&Target::ClipAudio { id: c.id }, "volume", &keys, 0.)
}

fn match_loudness(target: Option<f64>, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let clips: Vec<Arc<Clip>> = chosen(s).into_iter().map(|c| c.1).collect();
        if clips.is_empty() || (target.is_none() && clips.len() < 2) {
            return toast(Tone::Info, "Select two or more clips with sound first.", cx);
        }
        s.run(
            move |session| {
                let p = session.project();
                let heard: Vec<(f64, f64)> = clips.iter().map(|c| loudness_of(&p, c.id).unwrap_or((-70., -120.))).collect();
                let list: Vec<Command> = clips.iter().zip(changes(&heard, target)).filter(|(_, by)| by.abs() >= 0.1).flat_map(|(c, by)| turn(c, by)).collect();
                (list, clips.len(), heard.iter().filter(|h| h.0 <= -65.).count())
            },
            |s, (list, count, silent), cx| {
                if list.is_empty() {
                    return toast(Tone::Info, if silent == count { "These clips are silent." } else { "These clips are as loud as each other already." }, cx);
                }
                if s.edit_all("Match loudness", list, cx).is_some() {
                    let left = if silent > 0 { format!(" {silent} silent left alone.") } else { String::new() };
                    toast(Tone::Good, format!("{} matched.{left}", clips_text(count - silent)), cx);
                }
            },
            cx,
        );
    });
}

fn clips_text(n: usize) -> String {
    if n == 1 { "One clip".into() } else { format!("{n} clips") }
}

pub fn match_now(cx: &mut App) {
    match_loudness(None, cx);
}

/// Sequence frames where moments of the source, in seconds, are heard in a clip.
fn frames_of(c: &Clip, rate: Rate, moments: &[f64]) -> Vec<i64> {
    if c.speed.freeze || c.speed.reverse {
        return vec![];
    }
    let map = c.time_map(rate);
    let (a, b) = (map.at(0.), map.at(c.duration as f64));
    (moments.iter().filter(|m| **m >= a && **m < b))
        .map(|m| {
            let (mut lo, mut hi) = (0., c.duration as f64);
            for _ in 0..40 {
                let k = (lo + hi) / 2.;
                if map.at(k) < *m { lo = k } else { hi = k }
            }
            c.start + hi.round() as i64
        })
        .collect()
}

/// Markers on these moments of clips. Beat markers from before are replaced.
fn beat_markers(p: &Project, heard: &[(Arc<Clip>, Vec<f64>)], name: &str) -> Vec<Command> {
    let q = p.active();
    let mut frames: Vec<i64> = heard.iter().flat_map(|(c, at)| frames_of(c, q.settings.rate, at)).collect();
    frames.sort_unstable();
    frames.dedup();
    if frames.is_empty() {
        return vec![];
    }
    let mut out = drop_markers(p);
    out.extend(frames.into_iter().map(|frame| Command::AddMarker { sequence: q.id, frame, name: name.into(), note: String::new(), color: 5, duration: 0 }));
    out
}

fn drop_markers(p: &Project) -> Vec<Command> {
    p.active().markers.iter().filter(|m| m.name == BEAT || m.name == BAR).map(|m| Command::RemoveMarker { id: m.id }).collect()
}

fn mark_beats(bars: bool, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let picked: Vec<Arc<Clip>> = chosen(s).into_iter().map(|c| c.1).collect();
        // Without a selection only what is clearly music counts.
        let (clips, least) = if picked.is_empty() { (sounds(s).into_iter().map(|c| c.1).collect(), MUSIC) } else { (picked, 0.) };
        s.run(
            move |session| {
                let p = session.project();
                let mut files: Vec<(Id, Option<Vec<f64>>)> = vec![];
                let mut heard = vec![];
                for c in clips {
                    let Content::Media { media } = c.content else { continue };
                    if !files.iter().any(|f| f.0 == media) {
                        let sound = p.media(media).and_then(|m| session.toolbox().sound(m).ok());
                        let b = sound.map(|s| vv_engine::audio::analysis::beats(&s, 16000)).filter(|b| b.confidence >= least);
                        files.push((media, b.map(|b| if bars && !b.downbeats.is_empty() { b.downbeats } else { b.beats })));
                    }
                    if let Some((_, Some(at))) = files.iter().find(|f| f.0 == media) {
                        heard.push((c, at.clone()));
                    }
                }
                beat_markers(&p, &heard, if bars { BAR } else { BEAT })
            },
            |s, list, cx| {
                let n = list.iter().filter(|c| matches!(c, Command::AddMarker { .. })).count();
                if n == 0 {
                    return toast(Tone::Info, "No clear beat was found. Select the music clip and try again.", cx);
                }
                if s.edit_all("Mark beats", list, cx).is_some() {
                    toast(Tone::Good, format!("{n} markers were set."), cx);
                }
            },
            cx,
        );
    });
}

pub fn mark_now(cx: &mut App) {
    mark_beats(false, cx);
}

/// Moves the cuts of the film onto beats of the music, by name in the field. One undo takes it back.
pub fn cut_now(cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        s.run(
            |session| beat_plan(session, 0.),
            |s, plan, cx| match plan {
                Err(e) => toast(Tone::Bad, e, cx),
                Ok(p) if p.steps.is_empty() => toast(Tone::Info, p.warnings.first().cloned().unwrap_or(p.summary), cx),
                Ok(p) => match s.session.apply_plan("user", &p, None) {
                    Ok(_) => toast_with(Tone::Good, p.summary, "Undo", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx),
                    Err(e) => toast(Tone::Bad, e.to_string(), cx),
                },
            },
            cx,
        );
    });
}

/// Moves clips so that the same sound is heard at the same moment. The first clip stays where it is.
fn line_up(p: &Project, clips: &[Arc<Clip>], shift: &[f64]) -> Result<Vec<Command>, String> {
    let rate = p.active().settings.rate;
    let zero = |c: &Clip| rate.seconds(c.start) - c.src_in;
    let base = zero(&clips[0]);
    let starts: Vec<i64> = clips.iter().zip(shift).map(|(c, s)| rate.frames(base + s + c.src_in)).collect();
    // Nothing may begin before the film, so all go later together when one would.
    let late = -starts.iter().copied().min().unwrap_or(0).min(0);
    let mut d = Draft::new(p);
    for (c, start) in clips.iter().zip(starts) {
        let delta = start + late - c.start;
        if delta == 0 {
            continue;
        }
        let mut kinds: [Vec<Id>; 2] = Default::default();
        for (t, x) in d.project.active().clips().filter(|(_, x)| x.id == c.id || (c.link.is_some() && x.link == c.link)) {
            kinds[(t.kind == TrackKind::Audio) as usize].push(x.id);
        }
        for (ids, kind) in kinds.into_iter().zip([TrackKind::Video, TrackKind::Audio]).filter(|k| !k.0.is_empty()) {
            let step = |track_delta| Command::MoveClips { ids: ids.clone(), delta, track_delta, placement: Placement::Strict, linked: false };
            let done = [0, 1, -1, 2, -2, 3, -3].into_iter().any(|n| d.run(step(n)).is_ok());
            if !done {
                let sequence = d.project.active().id;
                d.run(Command::AddTrack { sequence, kind, name: None, index: None, role: None })?;
                let far = d.project.active().tracks_of(kind).count() as i32;
                let found = (1..far).flat_map(|n| [n, -n]).any(|n| d.run(step(n)).is_ok());
                if !found {
                    return Err(format!("There is no free track for '{}'.", c.name));
                }
            }
        }
    }
    Ok(d.commands)
}

pub fn sync(cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let clips: Vec<Arc<Clip>> = chosen(s).into_iter().map(|c| c.1).collect();
        if clips.len() < 2 {
            return toast(Tone::Info, "Select two or more clips of the same moment first.", cx);
        }
        s.run(
            move |session| {
                let p = session.project();
                let mut sounds = vec![];
                for c in &clips {
                    let Content::Media { media } = c.content else { return Err(format!("'{}' has no file of its own to compare.", c.name)) };
                    if !c.speed.is_normal() {
                        return Err(format!("'{}' plays at another speed, so it cannot be lined up.", c.name));
                    }
                    let m = p.media(media).ok_or("A file is missing.")?;
                    sounds.push(session.toolbox().sound(m).map_err(|e| e.to_string())?);
                }
                let (mut shift, mut least) = (vec![0.], 1f64);
                for (b, c) in sounds.iter().zip(&clips).skip(1) {
                    let (by, sure) = vv_engine::audio::analysis::align(&sounds[0], b, 16000);
                    if sure < SURE {
                        return Err(format!("'{}' does not match '{}', only {} sure. Nothing was moved.", short(&c.name), short(&clips[0].name), share(sure)));
                    }
                    least = least.min(sure);
                    shift.push(by);
                }
                Ok((line_up(&p, &clips, &shift)?, clips.len(), least))
            },
            |s, out, cx| match out {
                Ok((l, _, sure)) if l.is_empty() => toast(Tone::Info, format!("These clips are in step already, {} sure.", share(sure)), cx),
                Ok((l, n, sure)) => {
                    if s.edit_all("Line up by sound", l, cx).is_some() {
                        toast_with(Tone::Good, lined_up(n, sure), "Undo", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx);
                    }
                }
                Err(e) => toast(Tone::Bad, e, cx),
            },
            cx,
        );
    });
}

/// The start of a long name, for a message.
fn short(name: &str) -> String {
    let mut s: String = name.chars().take(28).collect();
    if s.len() < name.len() {
        s.truncate(s.trim_end().len());
        s.push('\u{2026}');
    }
    s
}

/// 0.934 as "93 %". Two sounds that are compared are never the same for certain.
fn share(sure: f64) -> String {
    format!("{:.0} %", (sure * 100.).clamp(0., 99.))
}

/// What is said after clips were lined up: how sure it is, and what to do when it is not very.
fn lined_up(clips: usize, sure: f64) -> String {
    let check = if sure < DOUBT { " Listen once to check." } else { "" };
    format!("{clips} clips are in step, {} sure.{check}", share(sure))
}

pub struct Mix {
    scroll: Scroller,
    level: usize,
    duck: f64,
    bars: bool,
    review: Option<Entity<Review>>,
}

/// Loudness targets for clips. The first is their average.
const LEVELS: [(&str, Option<f64>); 5] =
    [("Their average", None), ("\u{2212}14 LUFS", Some(-14.)), ("\u{2212}16 LUFS", Some(-16.)), ("\u{2212}18 LUFS", Some(-18.)), ("\u{2212}23 LUFS", Some(-23.))];

type Planner = fn(&Session, f64) -> Result<Plan, String>;

fn duck_plan(s: &Session, amount: f64) -> Result<Plan, String> {
    let p = s.project();
    planners::duck_music(&p, p.active_sequence, amount, s.toolbox()).map_err(|e| e.to_string())
}

fn beat_plan(s: &Session, _: f64) -> Result<Plan, String> {
    let p = s.project();
    planners::cut_to_beat(&p, p.active_sequence, s.toolbox()).map_err(|e| e.to_string())
}

fn design_plan(s: &Session, _: f64) -> Result<Plan, String> {
    let p = s.project();
    planners::sound_design(&p, p.active_sequence, s.toolbox()).map_err(|e| e.to_string())
}

impl Mix {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        Self { scroll: Scroller::default(), level: 0, duck: -12., bars: false, review: None }
    }

    /// Makes a plan and shows it, or does it at once when there is nothing to choose.
    fn plan(&mut self, planner: Planner, verb: Option<&'static str>, cx: &mut Context<Self>) {
        let (amount, me) = (self.duck, cx.entity());
        app(cx).update(cx, |s, cx| {
            s.run(
                move |session| planner(session, amount),
                move |s: &mut AppState, plan, cx| match plan {
                    Err(e) => toast(Tone::Bad, e, cx),
                    Ok(p) if p.steps.is_empty() => toast(Tone::Info, p.warnings.first().cloned().unwrap_or(p.summary), cx),
                    Ok(p) => match verb {
                        Some(verb) => me.update(cx, |m, cx| m.show(p, verb, cx)),
                        None => match s.session.apply_plan("user", &p, None) {
                            Ok(_) => toast_with(Tone::Good, p.summary, "Undo", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx),
                            Err(e) => toast(Tone::Bad, e.to_string(), cx),
                        },
                    },
                },
                cx,
            );
        });
    }

    fn show(&mut self, p: Plan, verb: &'static str, cx: &mut Context<Self>) {
        let r = cx.new(|cx| Review::new(p, verb, cx));
        cx.subscribe(&r, |m, _, _: &Closed, cx| {
            m.review = None;
            cx.notify();
        })
        .detach();
        self.review = Some(r);
        cx.notify();
    }
}

/// One task: what it is called, what it does, its settings and its button.
fn task(name: &'static str, about: &'static str, controls: impl IntoElement, first: bool, cx: &App) -> impl IntoElement {
    let (t, z) = (Theme::get(cx), Sizes::get(cx));
    v().py(px(8.))
        .when(!first, |d| d.border_t_1().border_color(t.line))
        .gap(px(2.))
        .child(z.body.on(div()).text_color(t.text).child(name))
        .child(z.label.on(div()).text_color(t.dim).child(about))
        .child(h().pt(px(6.)).gap(px(8.)).child(controls))
}

impl Render for Mix {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(r) = &self.review {
            return div().size_full().child(r.clone());
        }
        let state = app(cx);
        let s = state.read(cx);
        let (n, marked, busy) = (chosen(s).len(), !drop_markers(&s.project).is_empty(), s.is_busy());
        let work: Option<SharedString> = if sounds(s).is_empty() {
            Some("The film has no sound yet".into())
        } else {
            busy.then(|| "Something else is being worked out".into())
        };
        let me = cx.entity();
        let (level, set_level, set_duck, set_bars) = (self.level, me.clone(), me.clone(), me);
        let levels: Vec<Choose> = LEVELS.iter().map(|l| l.0.into()).collect();
        let few: Option<SharedString> = if n == 0 {
            Some("Select clips with sound first".into())
        } else {
            (n < 2 && level == 0).then(|| "Select two clips with sound first".into())
        };
        let body = v()
            .child(task(
                "Match loudness",
                "Brings the selected clips to one loudness.",
                h().gap(px(8.))
                    .child(select("level", levels, Some(level), move |i, _, cx| {
                        set_level.update(cx, |m, cx| {
                            m.level = i;
                            cx.notify();
                        })
                    }))
                    .child(button("match", "Match").off(work.clone().or(few)).on_click(move |_, _, cx| match_loudness(LEVELS[level].1, cx))),
                true,
                cx,
            ))
            .child(task(
                "Music under speech",
                "Turns the music down while somebody talks.",
                h().gap(px(8.))
                    .child(number("duck", self.duck).range(-40., -1.).step(0.5).decimals(0).unit("dB").default(-12.).on_change(move |v, phase, _, cx| {
                        if phase != Phase::Cancel {
                            set_duck.update(cx, |m, cx| {
                                m.duck = v;
                                cx.notify();
                            })
                        }
                    }))
                    .child(button("lower", "Lower").off(work.clone()).on_click(cx.listener(|m, _, _, cx| m.plan(duck_plan, None, cx)))),
                false,
                cx,
            ))
            .child(task(
                "Line up by sound",
                "Moves clips of the same moment into step, and says how sure it is.",
                button("sync", "Line up").off(work.clone().or((n < 2).then(|| "Select two clips with sound first".into()))).on_click(|_, _, cx| sync(cx)),
                false,
                cx,
            ))
            .child(task(
                "Mark beats",
                "Markers that clips and cuts snap to.",
                h().gap(px(8.))
                    .child(select("bars", vec!["Every beat".into(), "Every bar".into()], Some(self.bars as usize), move |i, _, cx| {
                        set_bars.update(cx, |m, cx| {
                            m.bars = i == 1;
                            cx.notify();
                        })
                    }))
                    .child(button("mark", "Mark").off(work.clone()).on_click(cx.listener(|m, _, _, cx| mark_beats(m.bars, cx))))
                    .children(marked.then(|| {
                        button("unmark", "Remove").ghost().on_click(|_, _, cx| {
                            app(cx).update(cx, |s, cx| {
                                let list = drop_markers(&s.project);
                                s.edit_all("Remove beat markers", list, cx);
                            })
                        })
                    })),
                false,
                cx,
            ))
            .child(task(
                "Cut to the beat",
                "Moves cuts of the film onto beats of the music.",
                button("beat", "Show changes").off(work.clone()).on_click(cx.listener(|m, _, _, cx| m.plan(beat_plan, Some("Move"), cx))),
                false,
                cx,
            ))
            .child(task(
                "Sounds for the picture",
                "Suggests sounds for cuts, titles and quiet places.",
                button("design", "Show ideas").off(work).on_click(cx.listener(|m, _, _, cx| m.plan(design_plan, Some("Add"), cx))),
                false,
                cx,
            ));
        sheet("mix", &self.scroll, body, None, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::tape::tests::with_tone;
    use crate::mixer::tape::tried;

    #[test]
    fn lining_up_says_how_sure_it_is() {
        assert_eq!(lined_up(2, 0.934), "2 clips are in step, 93 % sure.");
        assert_eq!(lined_up(3, 0.41), "3 clips are in step, 41 % sure. Listen once to check.");
        assert_eq!((share(1.), share(0.)), ("99 %".into(), "0 %".into()));
        assert_eq!(short("Take 2"), "Take 2");
        assert_eq!(short("It left the surface of a star, and crossed"), "It left the surface of a sta\u{2026}");
    }

    #[test]
    fn clips_meet_in_the_middle_without_clipping() {
        assert_eq!(changes(&[(-20., -8.), (-26., -14.), (-70., -120.)], None), [-3., 3., 0.]);
        // The second would need 12 dB, but its peaks leave only 5.
        assert_eq!(changes(&[(-14., -3.), (-26., -6.)], Some(-14.)), [0., 5.]);
    }

    #[test]
    fn matching_reaches_the_target() {
        let (e, _, clip, dir) = with_tone("match");
        let (was, _) = loudness_of(e.project(), clip).unwrap();
        let c = e.project().active().find_clip(clip).unwrap().1.clone();
        let p = tried(e.project(), &turn(&c, -30. - was)).unwrap();
        let (now, _) = loudness_of(&p, clip).unwrap();
        assert!((now + 30.).abs() < 0.2, "{was} became {now}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn beats_land_where_they_are_heard() {
        let (e, _, clip, _dir) = with_tone("beats");
        let q = e.project().active().clone();
        let mut c = q.find_clip(clip).unwrap().1.as_ref().clone();
        (c.start, c.src_in, c.duration) = (100, 1., 60);
        let fps = q.settings.rate.fps();
        assert_eq!(frames_of(&c, q.settings.rate, &[0.5, 1., 1.5, 50.]), [100, 100 + (0.5 * fps).round() as i64]);
    }

    #[test]
    fn lined_up_clips_share_their_moment_and_keep_apart() {
        let (e, track, clip, dir) = with_tone("sync");
        let mut d = Draft::new(e.project());
        let m = e.project().media[0].as_ref().clone();
        let role = e.project().active().track(track).unwrap().group();
        let long = e.project().active().find_clip(clip).unwrap().1.duration;
        let other = d.add_sound(m, long + 50, 0., 0., role).unwrap();
        let clips: Vec<Arc<Clip>> = [clip, other].iter().map(|id| d.project.active().find_clip(*id).unwrap().1.clone()).collect();
        let list = line_up(&d.project, &clips, &[0., 0.5]).unwrap();
        let p = tried(&d.project, &list).unwrap();
        let (t, c) = p.active().find_clip(other).unwrap();
        assert_eq!(c.start, p.active().settings.rate.frames(0.5));
        assert_ne!(t.id, track);
        assert_eq!(p.active().find_clip(clip).unwrap().1.start, 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
