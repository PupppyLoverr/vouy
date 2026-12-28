//! The right side while the tool Sound is open: the sound of the selected clip, of the selected track, or of the whole
//! film. The loudness of the film stays at the lower end, whatever is selected. Everything else is in All settings and in
//! Effects.

use std::sync::Arc;

use gpui::{AnyElement, App, Context, Entity, FocusHandle, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_core::edit::Target;
use vv_core::model::{ChannelStrip, Clip, Project, Track, TrackKind, TrackRole};
use vv_core::value::Param;
use vv_core::{Command, Id, Value};

use crate::mixer::automation::{self, desk, strip_of};
use crate::mixer::loudness::{Gauge, TARGETS, Verdict, gauge};
use crate::mixer::strip::{duck, pick_effect, values};
use crate::sound::place::chosen;
use crate::sound::speech;
use crate::state::{AppState, app, transport};
use crate::theme::{Sizes, Theme};
use crate::tool::sums::{VOLUME, fades, signed, volume_at, volume_points, whole};
use crate::ui::{Choose, Phase, Scroller, button, h, item, number, property_row, scroll_area, select, toggle, v};

/// How far music goes down under a voice when nobody said otherwise, as in the effect itself.
const BY: f64 = -12.;
const BACK: f64 = 400.;

pub struct Side {
    gauge: Entity<Gauge>,
    scroll: Scroller,
    /// The film before a drag, for values that are worked out from what was there.
    before: Option<Arc<Project>>,
    focus: FocusHandle,
}

/// The rows of one matter. A line stands between two groups.
type Group = Vec<AnyElement>;

/// A number has room around its text and stands out of the column by it. What has none is set in by as much.
const OUT: f32 = 6.;

fn set_in(el: impl IntoElement) -> impl IntoElement {
    div().pr(px(OUT)).child(el)
}

/// The first value, and whether the others differ from it.
fn same(all: impl IntoIterator<Item = f64>) -> (f64, bool) {
    let mut all = all.into_iter();
    let first = all.next().unwrap_or(0.);
    (first, all.any(|v| (v - first).abs() > 0.005))
}

/// The ducking of the music under one track: of every music track the effect that listens to it.
fn ducks(tracks: &[Arc<Track>], voice: Id) -> Vec<(Id, Option<&vv_core::model::Effect>)> {
    let listens = |t: &Track| t.channel.effects.iter().position(|e| e.kind == "ducking" && e.params.get("sidechain").map_or(0., |p| p.value.num()) as Id == voice);
    tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio && t.group() == TrackRole::Music && t.id != voice)
        .map(|t| (t.id, listens(t).map(|i| &t.channel.effects[i])))
        .collect()
}

/// Commands that make all music go down under a track, or no longer.
fn duck_all(tracks: &[Arc<Track>], voice: Id, on: bool) -> Vec<Command> {
    let strip = |id: Id| tracks.iter().find(|t| t.id == id).map(|t| t.channel.clone()).unwrap_or_default();
    ducks(tracks, voice)
        .into_iter()
        .flat_map(|(id, e)| {
            let target = Target::Track { id };
            match (e, on) {
                (Some(e), false) => vec![Command::RemoveEffect { effect: e.id }],
                (Some(e), true) if !e.enabled => vec![Command::EnableEffect { effect: e.id, enabled: true }],
                (None, true) => duck(&ChannelStrip { effects: vec![], ..strip(id) }, &target, Some(voice)),
                _ => vec![],
            }
        })
        .collect()
}

fn setting(e: &vv_core::model::Effect, key: &str, usual: f64) -> f64 {
    e.params.get(key).map_or(usual, |p| p.value.num())
}

/// Sets one value of the ducking effects of these tracks.
fn set_ducks(list: &[(Id, Id)], key: &'static str, v: f64) -> Vec<Command> {
    list.iter().map(|(track, e)| Command::SetStripParam { target: Target::Track { id: *track }, path: format!("fx.{e}.{key}"), value: Value::Num(v), frame: None, ease: None }).collect()
}

fn slide(label: &'static str, list: Vec<Command>, phase: Phase, cx: &mut App) {
    app(cx).update(cx, |s, cx| _ = s.slide(label, if phase == Phase::Cancel { vec![] } else { list }, phase, cx));
}

impl Side {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        cx.observe(&transport(cx), |_, t, cx| {
            // A value with keyframes follows the playhead. While the film plays, half a second is often enough.
            if !t.read(cx).playing || t.read(cx).frame % 12 == 0 {
                cx.notify();
            }
        })
        .detach();
        let gauge = gauge(cx);
        cx.observe(&gauge, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
        Self { gauge, scroll: Scroller::new(), before: None, focus: cx.focus_handle() }
    }

    fn clip_rows(&self, clips: &[(Arc<Track>, Arc<Clip>)], s: &AppState, cx: &Context<Self>) -> Vec<Group> {
        let rate = s.sequence().settings.rate;
        let fps = rate.fps();
        let head = transport(cx).read(cx).frame;
        let ids: Vec<Id> = clips.iter().map(|c| c.1.id).collect();
        let locked: Option<SharedString> = clips.iter().any(|c| c.0.locked).then(|| "The track is locked".into());
        let at = |c: &Clip| (head - c.start).clamp(0, (c.duration - 1).max(0));
        let (level, mixed) = same(clips.iter().map(|(_, c)| volume_at(c, at(c) as f64, fps)));
        let first = &clips[0].1;
        let inside = head >= first.start && head < first.end();
        let has = |c: &Clip| volume_points(c).any(|p| p.0 == at(c));
        let set = {
            let ids = ids.clone();
            move |v: f64, phase: Phase, _: &mut Window, cx: &mut App| {
                let s = app(cx).read(cx);
                let list = ids.iter().map(|id| s.param_command(*id, VOLUME, Value::Num(v))).collect();
                slide("Change the level", list, phase, cx)
            }
        };
        let mut row = property_row("level", "Level")
            .off(locked.clone())
            .value(number("level-number", (level * 10.).round() / 10.).range(-60., 24.).step(0.5).decimals(1).unit("dB").default(0.).mixed(mixed).off(locked.clone()).on_change(set));
        if inside && clips.len() == 1 {
            let (id, here, frame) = (first.id, has(first), at(first));
            let point = move |_: &mut Window, cx: &mut App| {
                app(cx).update(cx, |s, cx| {
                    let c = match here {
                        true => Command::RemoveKey { clip: id, path: VOLUME.into(), frame },
                        false => Command::SetKey { clip: id, path: VOLUME.into(), frame, value: Value::Num(level), ease: None },
                    };
                    s.edit_all(if here { "Remove a keyframe" } else { "Add a keyframe" }, vec![c], cx);
                })
            };
            // The mark comes with the first point.
            row = if volume_points(first).next().is_some() { row.keyframe(here).on_keyframe(point) } else { row.menu(vec![item("Add a keyframe at the playhead", point).into()]) };
        }
        let fade = |id: &'static str, name: &'static str, path: &'static str, frames: Vec<i64>, most: i64| {
            let (now, mixed) = same(frames.iter().map(|f| rate.seconds(*f)));
            let ids = ids.clone();
            property_row(id, name)
                .off(locked.clone())
                .value(number(path, now).range(0., rate.seconds(most)).step(0.05).decimals(2).unit("s").default(0.).mixed(mixed).off(locked.clone()).on_change(move |v, phase, _, cx| {
                    let list = ids.iter().map(|clip| Command::SetParam { clip: *clip, path: path.into(), value: Value::Num(rate.frames(v) as f64) }).collect();
                    slide(name, list, phase, cx)
                }))
                .into_any_element()
        };
        let most = clips.iter().map(|c| c.1.duration).min().unwrap_or(0);
        let mut groups = vec![vec![
            row.into_any_element(),
            fade("fade-in", "Fade in", "audio.fade_in", clips.iter().map(|c| fades(&c.1).0).collect(), most),
            fade("fade-out", "Fade out", "audio.fade_out", clips.iter().map(|c| fades(&c.1).1).collect(), most),
        ]];
        if clips.iter().all(|c| c.0.group() == TrackRole::Music) {
            groups.push(self.under(&clips[0].0, s, cx));
            return groups;
        }
        groups.push(self.clean(clips, locked, cx));
        groups.push(self.duck(&clips[0].0, s, cx));
        groups
    }

    fn clean(&self, clips: &[(Arc<Track>, Arc<Clip>)], locked: Option<SharedString>, cx: &Context<Self>) -> Group {
        let on = clips.iter().all(|c| speech::cleaned(&c.1) == Some(true));
        let ids: Vec<Id> = clips.iter().map(|c| c.1.id).collect();
        let turn = ids.clone();
        let mut out = vec![
            property_row("clean", "Clean speech")
                .off(locked.clone())
                .value(set_in(toggle("clean-switch", on).off(locked.clone()).on_change(move |on, _, cx| speech::turn(&turn, on, cx))))
                .into_any_element(),
        ];
        if !on {
            return out;
        }
        let part = |id: &'static str, name: &'static str, of: fn(&Clip) -> f64, usual: f64, make: fn(&Project, &[Id], f64) -> Vec<Command>| {
            let (now, mixed) = same(clips.iter().map(|c| of(&c.1).round()));
            let (me, ids) = (cx.entity(), ids.clone());
            property_row(id, name)
                .value(number(name, now).range(0., 100.).decimals(0).unit("%").default(usual).mixed(mixed).off(locked.clone()).on_change(move |v, phase, _, cx| {
                    let from = me.update(cx, |m, cx| m.start(phase, cx));
                    slide("Change clean speech", make(&from, &ids, v), phase, cx);
                }))
                .into_any_element()
        };
        out.push(part("amount", "Amount", speech::amount, speech::USUAL, speech::set_amount));
        out.push(part("warmth", "Warmth", speech::warmth, 20., speech::set_warmth));
        out
    }

    /// The film as it was before the drag that goes on.
    fn start(&mut self, phase: Phase, cx: &App) -> Arc<Project> {
        let from = self.before.take().unwrap_or_else(|| app(cx).read(cx).project.clone());
        if phase == Phase::Live {
            self.before = Some(from.clone());
        }
        from
    }

    /// The music goes down while this track is heard.
    fn duck(&self, voice: &Arc<Track>, s: &AppState, cx: &Context<Self>) -> Group {
        let all = ducks(&s.sequence().tracks, voice.id);
        let why: Option<SharedString> = if all.is_empty() { Some("The film has no music track yet".into()) } else { None };
        let list: Vec<_> = all.iter().filter_map(|d| d.1.map(|e| (d.0, e))).collect();
        let on = !list.is_empty() && list.iter().all(|e| e.1.enabled) && list.len() == all.len();
        let voice = voice.id;
        let mut out = vec![
            property_row("duck", "Duck music under it")
                .off(why.clone())
                .value(set_in(toggle("duck-switch", on).off(why).on_change(move |on, _, cx| {
                    app(cx).update(cx, |s, cx| {
                        let list = duck_all(&s.sequence().tracks, voice, on);
                        s.edit_all(if on { "Duck music" } else { "Stop ducking music" }, list, cx);
                    })
                })))
                .into_any_element(),
        ];
        if on {
            out.extend(self.duck_rows(&list, cx));
        }
        out
    }

    fn duck_rows(&self, list: &[(Id, &vv_core::model::Effect)], _: &Context<Self>) -> Group {
        let ids: Vec<(Id, Id)> = list.iter().map(|(t, e)| (*t, e.id)).collect();
        let (by, by_mixed) = same(list.iter().map(|e| setting(e.1, "amount", BY)));
        let (back, back_mixed) = same(list.iter().map(|e| setting(e.1, "release", BACK) / 1000.));
        let second = ids.clone();
        vec![
            property_row("by", "By")
                .value(number("by-number", by).range(-48., 0.).step(0.5).decimals(0).unit("dB").default(BY).mixed(by_mixed).on_change(move |v, p, _, cx| slide("Change how far the music goes down", set_ducks(&ids, "amount", v), p, cx)))
                .into_any_element(),
            property_row("back", "Comes back in")
                .value(
                    number("back-number", back)
                        .range(0.01, 5.)
                        .step(0.05)
                        .decimals(2)
                        .unit("s")
                        .default(BACK / 1000.)
                        .mixed(back_mixed)
                        .on_change(move |v, p, _, cx| slide("Change how fast the music comes back", set_ducks(&second, "release", v * 1000.), p, cx)),
                )
                .into_any_element(),
        ]
    }

    /// For music: which track it goes down under.
    fn under(&self, t: &Arc<Track>, s: &AppState, cx: &Context<Self>) -> Group {
        let others: Vec<(Id, SharedString)> = s.sequence().tracks_of(TrackKind::Audio).filter(|o| o.id != t.id).map(|o| (o.id, o.name.clone().into())).collect();
        let e = t.channel.effects.iter().find(|e| e.kind == "ducking" && e.enabled);
        let now = e.map_or(0, |e| setting(e, "sidechain", 0.) as Id);
        let on = others.iter().position(|o| o.0 == now).map_or(0, |i| i + 1);
        let list: Vec<Choose> = std::iter::once("Nothing".into()).chain(others.iter().map(|o| Choose { label: o.1.clone(), group: None, note: None, icon: None })).collect();
        let (target, strip) = (Target::Track { id: t.id }, t.channel.clone());
        let why: Option<SharedString> = others.is_empty().then(|| "The film has no other sound track".into());
        let mut out = vec![
            property_row("under", "Goes down under")
                .off(why.clone())
                .value(select("under-select", list, Some(on), move |i, _, cx| {
                    let list = duck(&strip, &target, i.checked_sub(1).and_then(|i| others.get(i)).map(|o| o.0));
                    app(cx).update(cx, |s, cx| _ = s.edit_all("Change how far the music goes down", list, cx));
                }).off(why))
                .into_any_element(),
        ];
        if let Some(e) = e.filter(|_| on > 0) {
            out.extend(self.duck_rows(&[(t.id, e)], cx));
        }
        out
    }

    /// Level and pan of a track or of the whole film.
    fn strip_rows(&self, target: Target, s: &AppState, cx: &Context<Self>) -> Group {
        let Some(strip) = strip_of(s, &target) else { return vec![] };
        let fps = s.sequence().settings.rate.fps();
        let frame = transport(cx).read(cx).frame;
        let (level, pan) = values(strip, frame, fps);
        let row = |key: &'static str, name: &'static str, now: f64, most: (f64, f64), step: f64, scale: f64| {
            let old: Param = automation::param(strip, key);
            let here = old.keys.iter().any(|k| k.t == frame);
            let (a, b) = (target.clone(), target.clone());
            let marked = !old.keys.is_empty();
            let point = move |_: &mut Window, cx: &mut App| {
                let list = automation::toggle_key(&old, &a, key, frame, fps);
                app(cx).update(cx, |s, cx| _ = s.edit_all(if here { "Remove a keyframe" } else { "Add a keyframe" }, list, cx));
            };
            let made = property_row(key, name);
            if marked { made.keyframe(here).on_keyframe(point) } else { made.menu(vec![item("Add a keyframe at the playhead", point).into()]) }
                .value(number((key, 0usize), now).range(most.0, most.1).step(step).decimals(if key == "pan" { 0 } else { 1 }).unit(if key == "pan" { "" } else { "dB" }).default(0.).on_change(move |v, p, _, cx| {
                    let d = desk(cx);
                    d.update(cx, |d, cx| d.slide(&b, key, v / scale, p, cx));
                }))
                .into_any_element()
        };
        vec![
            row("volume", "Level", (level * 10.).round() / 10., (-96., 24.), 0.5, 1.),
            row("pan", "Pan", (pan * 100.).round(), (-100., 100.), 1., 100.),
            self.effects(target.clone(), strip.effects.len()),
        ]
    }

    /// How many effects there are, with the way to them and to one more.
    fn effects(&self, target: Target, n: usize) -> AnyElement {
        property_row("effects", "Effects")
            .value(button("effects-open", if n == 0 { "Add".to_string() } else { format!("{n}") }).ghost().tip("Its effects").on_open(move |b, window, cx| {
                if n == 0 {
                    pick_effect(target.clone(), b, window, cx)
                } else {
                    crate::tool::effects_of(target.clone(), b.bottom_left(), window, cx)
                }
            }))
            .into_any_element()
    }

    /// The target of the whole film and the one act that reaches it.
    fn film_rows(&self, now: bool, cx: &Context<Self>) -> Group {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let g = self.gauge.read(cx);
        let list: Vec<Choose> = TARGETS.iter().map(|x| Choose { label: format!("{} LUFS", whole(x.1.round() as i32)).into(), note: Some(x.0.into()), group: None, icon: None }).collect();
        let (pick, reach) = (self.gauge.clone(), self.gauge.clone());
        let verdict = g.verdict();
        let busy = g.working().map(|w| w.0);
        let silent = !crate::edits::has_sound(app(cx).read(cx).sequence());
        let fact = match (busy, verdict, g.stale) {
            _ if silent => crate::edits::NO_SOUND.into(),
            (Some(name), ..) => name.to_string(),
            (None, Some(v), false) => v.words(),
            (None, Some(_), true) => "Changed since".into(),
            _ => "Not measured".into(),
        };
        let why: Option<SharedString> = if busy.is_some() {
            Some("It is being measured".into())
        } else if !app(cx).read(cx).has_clips() {
            Some("The film has no clip yet".into())
        } else if silent {
            Some(crate::edits::NO_SOUND.into())
        } else if g.stale {
            None
        } else {
            match verdict {
                Some(Verdict::There) => Some("The film is on target".into()),
                Some(Verdict::Silent) => Some("The film is silent".into()),
                _ => None,
            }
        };
        let mut out = vec![
            property_row("target", "Loudness target")
                .value(select("target-select", list, Some(g.target), move |i, _, cx| pick.update(cx, |g, cx| {
                    g.target = i;
                    cx.notify();
                })))
                .into_any_element(),
        ];
        if now {
            let text = g.measured.as_ref().map_or("\u{2013}".to_string(), |m| signed(m.result.integrated));
            out.push(
                property_row("now", "Whole film now")
                    .value(h().pr(px(OUT)).gap(px(4.)).child(z.body.number().on(div()).text_color(if g.stale { t.dim } else { t.text }).child(text)).children(g.measured.as_ref().map(|_| z.label.number().on(div()).text_color(t.faint).child("LUFS"))))
                    .into_any_element(),
            );
        }
        out.push(
            h().h(px(f32::from(z.h_btn) + 8.))
                .gap(px(12.))
                .child(button("reach", "Reach the target").off(why).on_click(move |_, _, cx| reach.update(cx, |g, cx| g.reach(cx))))
                .child(z.label.on(div()).min_w_0().truncate().text_color(t.dim).child(fact))
                .into_any_element(),
        );
        out
    }
}

impl Render for Side {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let state = app(cx);
        let s = state.read(cx);
        let clips = chosen(s);
        let track = s.selection.track.filter(|id| s.sequence().track(*id).is_some_and(|t| t.kind == TrackKind::Audio));
        let silent = clips.is_empty() && !s.selection.clips.is_empty();
        let groups = if !clips.is_empty() {
            self.clip_rows(&clips, s, cx)
        } else if silent {
            vec![vec![z.body.on(h()).h(z.h_row).text_color(t.dim).child("It has no sound of its own.").into_any_element()]]
        } else if let Some(id) = track {
            let mut g = vec![self.strip_rows(Target::Track { id }, s, cx)];
            if let Some(t) = s.sequence().track(id).filter(|t| t.group() == TrackRole::Music) {
                g.push(self.under(t, s, cx));
            } else if let Some(t) = s.sequence().track(id) {
                g.push(self.duck(t, s, cx));
            }
            g
        } else {
            vec![self.strip_rows(Target::Master { id: s.sequence().id }, s, cx)]
        };
        let film = clips.is_empty() && track.is_none();
        let loudness = self.film_rows(film, cx);
        let column = || v().w_full().pl(px(8.)).pr(px(8. - OUT));
        let line = || div().flex_none().h(px(1.)).mr(px(OUT)).my(px(if z.small { 5. } else { 8. })).bg(t.line);
        let mut body = column().pb(px(4.));
        for (i, g) in groups.into_iter().enumerate() {
            body = body.when(i > 0, |d| d.child(div().flex_none().h(z.gap_rows))).children(g);
        }
        // The scrolled part reaches out of the column, so that outlines and surfaces are not cut. The loudness of the film
        // is the last thing done to every sound, so it is never scrolled away.
        v().h_full()
            .mx(px(-8.))
            .track_focus(&self.focus)
            .child(div().flex_initial().min_h_0().child(scroll_area("sound-side").track(&self.scroll).on(t.stage).child(body)))
            .child(column().flex_none().child(line()).children(loudness))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::tape::tests::with_tone;
    use crate::mixer::tape::tried;

    #[test]
    fn a_value_that_differs_is_mixed() {
        assert_eq!(same([-3., -3.]), (-3., false));
        assert_eq!(same([-3., 0.]), (-3., true));
        assert_eq!(same([]), (0., false));
    }

    #[test]
    fn music_goes_down_under_a_voice_and_comes_back() {
        let (e, voice, _, dir) = with_tone("duck-all");
        let q = e.project().active_sequence;
        let p = tried(e.project(), &[Command::AddTrack { sequence: q, kind: TrackKind::Audio, name: Some("Music".into()), index: None, role: Some(TrackRole::Music) }]).unwrap();
        let p = tried(&p, &duck_all(&p.active().tracks, voice, true)).unwrap();
        let found = |p: &Project| ducks(&p.active().tracks, voice).iter().filter(|d| d.1.is_some()).count();
        assert_eq!(found(&p), 1);
        assert!(duck_all(&p.active().tracks, voice, true).is_empty(), "it is on already");
        let (t, id) = ducks(&p.active().tracks, voice).iter().map(|d| (d.0, d.1.unwrap().id)).next().unwrap();
        let p = tried(&p, &set_ducks(&[(t, id)], "amount", -10.)).unwrap();
        assert_eq!(setting(ducks(&p.active().tracks, voice)[0].1.unwrap(), "amount", BY), -10.);
        let p = tried(&p, &duck_all(&p.active().tracks, voice, false)).unwrap();
        assert_eq!(found(&p), 0);
        std::fs::remove_dir_all(dir).ok();
    }
}
