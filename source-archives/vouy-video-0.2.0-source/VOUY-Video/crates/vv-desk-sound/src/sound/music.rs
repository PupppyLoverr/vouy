//! Music that the app composes: mood, length, tempo, key and how the energy goes.

use gpui::{App, Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_core::model::TrackRole;
use vv_engine::Session;
use vv_engine::ai::AssetRequest;
use vv_engine::audio::synth::{Mood, MusicSpec};

use super::audition::{Hearing, audition, hearing, read_file};
use super::place::add_sound;
use super::{length, note, setting, sheet};
use crate::state::{app, transport};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::ui::{Choose, Phase, Scroller, Tone, button, curve_at, curve_editor, h, number, progress, select, toast, toggle, v};

const KEYS: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
/// Parts of the piece that get an energy of their own.
const PARTS: usize = 16;

/// Shapes for the energy, as a start for the curve.
const SHAPES: [(&str, &[[f64; 2]]); 5] = [
    ("Steady", &[[0., 0.6], [1., 0.6]]),
    ("Builds", &[[0., 0.25], [1., 0.95]]),
    ("Rise and fall", &[[0., 0.25], [0.6, 0.95], [1., 0.3]]),
    ("Two peaks", &[[0., 0.3], [0.3, 0.8], [0.5, 0.35], [0.8, 1.], [1., 0.4]]),
    ("Calm end", &[[0., 0.7], [0.7, 0.75], [1., 0.2]]),
];

fn mood_name(m: Mood) -> SharedString {
    let s = serde_json::to_value(m).ok().and_then(|v| v.as_str().map(|s| s.replace('_', " "))).unwrap_or_default();
    match s.as_str() {
        "lo fi" | "lofi" => "Lo-fi".into(),
        _ => super::capital(&s).into(),
    }
}

pub struct MusicPage {
    scroll: Scroller,
    spec: MusicSpec,
    /// As long as the film, or the marked part of it.
    fit: bool,
    curve: Vec<[f64; 2]>,
    volume: f64,
    adding: bool,
}

impl MusicPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        let a = audition(cx);
        cx.observe(&a, |_, _, cx| cx.notify()).detach();
        Self {
            scroll: Scroller::default(),
            spec: MusicSpec { seconds: 30., ..Default::default() },
            fit: true,
            curve: SHAPES[2].1.to_vec(),
            volume: -8.,
            adding: false,
        }
    }

    /// The frame where the music starts, and the piece that is asked for.
    fn wish(&self, cx: &App) -> (i64, MusicSpec) {
        let s = app(cx).read(cx);
        let rate = s.sequence().settings.rate;
        let mut spec = self.spec.clone();
        let mut start = transport(cx).read(cx).frame;
        let (from, to) = s.marked().unwrap_or((0, s.sequence().duration()));
        if self.fit && to > from {
            (start, spec.seconds) = (from, rate.seconds(to - from));
        }
        spec.seconds = (spec.seconds.clamp(4., 1800.) * 1000.).round() / 1000.;
        spec.energy = (0..PARTS).map(|i| curve_at(&self.curve, (i as f64 + 0.5) / PARTS as f64).clamp(0., 1.) as f32).collect();
        (start, spec)
    }

    fn change(&mut self, f: impl FnOnce(&mut Self), cx: &mut Context<Self>) {
        f(self);
        cx.notify();
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let (start, spec) = self.wish(cx);
        let (volume, me) = (self.volume, cx.entity());
        self.adding = true;
        app(cx).update(cx, |s, cx| {
            let rate = s.sequence().settings.rate;
            let track = super::place::free_of(&s.project, TrackRole::Music, start, start + rate.frames(spec.seconds));
            let coming = crate::placing::coming_sound(&s.project, "Composing music".into(), spec.seconds, start, 0., track);
            s.run_for(
                coming,
                move |session| session.toolbox().asset(&AssetRequest::Music { spec }).map_err(|e| e.to_string()),
                move |s, m, cx| {
                    match m {
                        Ok(m) => _ = add_sound(s, "Add music", m, TrackRole::Music, start, 0., volume, cx),
                        Err(e) => toast(Tone::Bad, e, cx),
                    }
                    me.update(cx, |m, cx| m.change(|m| m.adding = false, cx));
                },
                cx,
            )
        });
        cx.notify();
    }
}

/// A name for a piece, equal for equal wishes.
fn key_of(s: &MusicSpec) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

fn compose(session: &Session, spec: MusicSpec) -> Result<Vec<f32>, String> {
    let m = session.toolbox().asset(&AssetRequest::Music { spec }).map_err(|e| e.to_string())?;
    read_file(std::path::Path::new(&m.path))
}

impl Render for MusicPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let (start, spec) = self.wish(cx);
        let state = app(cx);
        let s = state.read(cx);
        let rate = s.sequence().settings.rate;
        let film = s.sequence().duration() > 0;
        let part = s.marked().is_some();
        let fit = self.fit && film;
        let me = cx.entity();
        let set = |f: fn(&mut MusicPage, f64)| {
            let me = me.clone();
            move |v: f64, phase: Phase, _: &mut Window, cx: &mut App| {
                if phase != Phase::Cancel {
                    me.update(cx, |m, cx| m.change(|m| f(m, v), cx));
                }
            }
        };
        let pick = |f: fn(&mut MusicPage, usize)| {
            let me = me.clone();
            move |i: usize, _: &mut Window, cx: &mut App| me.update(cx, |m, cx| m.change(|m| f(m, i), cx))
        };
        let moods: Vec<Choose> = Mood::ALL.iter().map(|m| mood_name(*m).to_string().into()).collect();
        let keys: Vec<Choose> = std::iter::once("Any".into()).chain(KEYS.iter().map(|k| (*k).into())).collect();
        let shapes: Vec<Choose> = SHAPES.iter().map(|s| s.0.into()).collect();
        let shape = SHAPES.iter().position(|s| self.curve == s.1);
        let bend = me.clone();
        let own = key_of(&spec);
        let heard = hearing(&own, cx);
        let session = s.session.clone();
        let (key, wish, volume) = (own, spec.clone(), self.volume);
        let me_bend = bend;
        let body = v()
            .child(setting("Mood", select("mood", moods, Mood::ALL.iter().position(|m| *m == self.spec.mood), pick(|m, i| m.spec.mood = Mood::ALL[i]))))
            .child(setting("As long as", select("fit", vec![(if part { "The marked part" } else { "The film" }).into(), "I say".into()], Some(!fit as usize), pick(|m, i| m.fit = i == 0)).off((!film).then(|| "The film has no clip yet".into()))))
            .child(setting(
                "Length",
                if fit {
                    z.body.number().on(div()).pr(px(6.)).text_color(t.dim).child(length(spec.seconds)).into_any_element()
                } else {
                    number("seconds", self.spec.seconds).range(4., 1800.).step(1.).decimals(1).unit("s").default(30.).on_change(set(|m, v| m.spec.seconds = v)).into_any_element()
                },
            ))
            .child(setting("Own tempo", toggle("own-tempo", self.spec.bpm.is_some()).on_change({
                let me = me.clone();
                move |on, _, cx| me.update(cx, |m, cx| m.change(|m| m.spec.bpm = on.then_some(100.), cx))
            })))
            .children(self.spec.bpm.map(|b| {
                setting("Tempo", number("bpm", b).range(40., 200.).step(1.).decimals(0).unit("bpm").default(100.).on_change(set(|m, v| m.spec.bpm = Some(v.round()))))
            }))
            .child(setting("Key", select("key", keys, Some(self.spec.key.map_or(0, |k| k as usize + 1)), pick(|m, i| m.spec.key = i.checked_sub(1).map(|k| k as u8)))))
            .child(setting("Energy", select("shape", shapes, shape, pick(|m, i| m.curve = SHAPES[i].1.to_vec())).placeholder("Own shape")))
            .child(div().h(px(92.)).w_full().mt(px(4.)).rounded(R_CLIP).overflow_hidden().bg(t.lane).child(curve_editor("energy", self.curve.clone(), move |points, phase, _, cx| {
                if phase != Phase::Cancel {
                    me_bend.update(cx, |m, cx| m.change(|m| m.curve = points, cx));
                }
            })))
            .child(z.label.on(h()).pt(px(4.)).justify_between().text_color(t.faint).child("Start").child("End"))
            .child(setting("Level", number("volume", self.volume).range(-40., 6.).step(0.5).decimals(1).unit("dB").default(-8.).on_change(set(|m, v| m.volume = v))));
        let adding = self.adding;
        let foot = v()
            .gap(px(8.))
            .children(match heard {
                Hearing::Yes(p) => Some(progress(Some(p), t.dim, cx).into_any_element()),
                Hearing::Making => Some(progress(None, t.dim, cx).into_any_element()),
                Hearing::No if adding => Some(progress(None, t.dim, cx).into_any_element()),
                Hearing::No => None,
            })
            .child(note(if fit && !part { "It starts with the film.".to_string() } else { format!("It starts at {}.", rate.timecode(start)) }, cx).truncate())
            .child(
                h().gap(px(8.))
                    .child(
                        button("listen", match heard {
                            Hearing::No => "Listen",
                            Hearing::Making => "Composing",
                            Hearing::Yes(_) => "Stop",
                        })
                        .on_click(move |_, _, cx| {
                            let (s, wish) = (session.clone(), wish.clone());
                            let a = audition(cx);
                            a.update(cx, |a, cx| a.toggle(key.clone(), volume, move || compose(&s, wish), cx));
                        }),
                    )
                    .child(button("again", "Another").tip("Another piece in the same mood").on_click(cx.listener(|m, _, _, cx| m.change(|m| m.spec.seed += 1, cx))))
                    .child(button("add", "Add to the film").primary().off(adding.then(|| "It is being composed".into())).on_click(cx.listener(|m, _, _, cx| m.add(cx)))),
            )
            .into_any_element();
        sheet("music", &self.scroll, body, Some(foot), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_wishes_share_a_name_and_others_do_not() {
        let a = MusicSpec::default();
        assert_eq!(key_of(&a), key_of(&a.clone()));
        assert_ne!(key_of(&a), key_of(&MusicSpec { seed: 2, ..a }));
        assert!(Mood::ALL.iter().all(|m| !mood_name(*m).contains('_')));
        assert!(SHAPES.iter().all(|s| s.1.windows(2).all(|w| w[0][0] < w[1][0])));
    }
}
