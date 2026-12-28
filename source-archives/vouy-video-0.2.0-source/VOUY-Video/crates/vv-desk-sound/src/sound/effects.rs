//! Sounds that the app makes itself: whooshes, hits, risers, rooms and more.

use std::rc::Rc;

use gpui::{AnyElement, App, AppContext, Context, Entity, IntoElement, Render, UniformListScrollHandle, Window, div, prelude::*, px};
use vv_core::model::TrackRole;
use vv_engine::ai::AssetRequest;
use vv_engine::audio::synth::{self, SoundRecipe};

use super::audition::{Hearing, RATE, audition, hearing};
use super::place::add_sound;
use super::setting;
use crate::state::{Dragged, Land, app, transport};
use crate::theme::Theme;
use crate::names::length_name;
use crate::ui::{Choose, InputEvent, Phase, TextInput, Tone, button, h, list_row, number, placeholder, progress, search_field, select, toast, toggle, v, virtual_list};

pub struct Effects {
    search: Entity<TextInput>,
    group: Option<&'static str>,
    list: Rc<Vec<&'static SoundRecipe>>,
    scroll: UniformListScrollHandle,
    chosen: &'static SoundRecipe,
    seconds: f64,
    volume: f64,
    /// The loudest moment of the sound lands on the playhead, not its beginning.
    hit: bool,
}

/// Groups of sounds, in the order they come.
fn groups() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = vec![];
    for s in synth::sounds() {
        if !out.contains(&s.category) {
            out.push(s.category);
        }
    }
    out
}

pub fn search(words: &str, group: Option<&str>) -> Vec<&'static SoundRecipe> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let fits = |s: &&SoundRecipe| {
        let text = format!("{} {}", s.name, s.category).to_lowercase();
        group.is_none_or(|g| g == s.category) && words.iter().all(|w| text.contains(w.as_str()))
    };
    synth::sounds().iter().filter(fits).collect()
}

/// The id of a sound in the library. Sounds that the library also has as a recording have a name of their own.
fn library_id(s: &SoundRecipe) -> String {
    let made = format!("sound/{}-made", s.id);
    if vv_engine::library::asset(&made).is_some() { made } else { format!("sound/{}", s.id) }
}

impl Effects {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let search_box = cx.new(|cx| TextInput::new("Search sounds", cx));
        cx.subscribe(&search_box, |e: &mut Self, _, i: &InputEvent, cx| {
            if *i == InputEvent::Changed {
                e.filter(cx);
            }
        })
        .detach();
        let a = audition(cx);
        cx.observe(&a, |_, _, cx| cx.notify()).detach();
        let first = &synth::sounds()[0];
        Self {
            search: search_box,
            group: None,
            list: Rc::new(search("", None)),
            scroll: UniformListScrollHandle::new(),
            chosen: first,
            seconds: first.seconds,
            volume: -6.,
            hit: true,
        }
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        self.list = Rc::new(search(self.search.read(cx).text(), self.group));
        cx.notify();
    }

    fn choose(&mut self, s: &'static SoundRecipe, cx: &mut Context<Self>) {
        if self.chosen.id != s.id {
            (self.chosen, self.seconds) = (s, s.seconds);
            cx.notify();
        }
    }

    fn listen(&mut self, cx: &mut Context<Self>) {
        hear(self.chosen, self.seconds, self.volume, cx);
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        put(self.chosen, self.seconds, self.volume, self.hit, cx);
    }

    fn foot(&self, cx: &mut Context<Self>) -> AnyElement {
        let heard = hearing(&key_of(self.chosen, self.seconds), cx);
        let me = cx.entity();
        let set = |f: fn(&mut Effects, f64)| {
            let me = me.clone();
            move |v: f64, phase: Phase, _: &mut Window, cx: &mut App| {
                if phase != Phase::Cancel {
                    me.update(cx, |m, cx| {
                        f(m, v);
                        cx.notify();
                    })
                }
            }
        };
        let hit = me.clone();
        v().flex_none()
            .pt(px(8.))
            .children(match heard {
                Hearing::Yes(p) => Some(progress(Some(p), Theme::get(cx).dim, cx)),
                _ => None,
            })
            .child(setting(
                "Length",
                number("seconds", self.seconds).range(0.05, 120.).step(0.05).decimals(2).unit("s").default(self.chosen.seconds).on_change(set(|m, v| m.seconds = v)),
            ))
            .child(setting("Level", number("volume", self.volume).range(-40., 6.).step(0.5).decimals(1).unit("dB").default(-6.).on_change(set(|m, v| m.volume = v))))
            .child(setting(
                "Its peak on the playhead",
                toggle("hit", self.hit).on_change(move |on, _, cx| {
                    hit.update(cx, |m, cx| {
                        m.hit = on;
                        cx.notify();
                    })
                }),
            ))
            .child(
                h().pt(px(8.))
                    .gap(px(8.))
                    .child(button("listen", if heard == Hearing::No { "Listen" } else { "Stop" }).on_click(cx.listener(|e, _, _, cx| e.listen(cx))))
                    .child(button("add", "Add to the film").primary().on_click(cx.listener(|e, _, _, cx| e.add(cx)))),
            )
            .into_any_element()
    }
}

/// A name for a sound at a length, for the player that lets it be heard.
pub fn key_of(s: &SoundRecipe, seconds: f64) -> String {
    format!("{} {seconds:.2}", s.id)
}

/// Lets a sound be heard, or stops it.
pub fn hear(s: &'static SoundRecipe, seconds: f64, volume: f64, cx: &mut App) {
    let a = audition(cx);
    a.update(cx, |a, cx| {
        a.toggle(key_of(s, seconds), volume, move || synth::make_sound(s.id, Some(seconds), RATE, 1).ok_or("This sound could not be made.".into()), cx)
    });
}

/// Puts a sound at the playhead. With `hit` its loudest moment lands there, not its beginning.
pub fn put(s: &'static SoundRecipe, seconds: f64, volume: f64, hit: bool, cx: &mut App) {
    put_at(s, seconds, volume, hit, transport(cx).read(cx).frame, cx)
}

/// What a drag of this sound carries. It begins where it is dropped.
pub fn dragged(s: &'static SoundRecipe) -> Dragged {
    let land = |id: &str, _: Option<vv_core::Id>, at: i64, cx: &mut App| {
        if let Some(s) = synth::sounds().iter().find(|s| s.id == id) {
            put_at(s, s.seconds, -6., false, at, cx)
        }
    };
    Dragged::Other { id: s.id.into(), on_clip: false, seconds: s.seconds, run: Land(land), name: s.name.into(), role: Some(TrackRole::Sound), plan: None }
}

fn put_at(s: &'static SoundRecipe, seconds: f64, volume: f64, hit: bool, at: i64, cx: &mut App) {
    let seconds = (seconds * 100.).round() / 100.;
    let own = (seconds - s.seconds).abs() > 0.01;
    let id = library_id(s);
    let hit = if hit { synth::sound_hit(s, own.then_some(seconds)) } else { 0. };
    app(cx).update(cx, |state, cx| {
        state.run(
            move |session| {
                let ask = if own { AssetRequest::Made { id, seconds } } else { AssetRequest::Library { id } };
                session.toolbox().asset(&ask).map_err(|e| e.to_string())
            },
            move |state, m, cx| match m {
                Ok(m) => _ = add_sound(state, "Add a sound", m, TrackRole::Sound, at, hit, volume, cx),
                Err(e) => toast(Tone::Bad, e, cx),
            },
            cx,
        )
    });
}

impl Render for Effects {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let groups = groups();
        let names: Vec<Choose> = std::iter::once("All sounds".into()).chain(groups.iter().map(|g| (*g).into())).collect();
        let on = self.group.and_then(|g| groups.iter().position(|x| *x == g)).map_or(0, |i| i + 1);
        let me = cx.entity();
        let pick = me.clone();
        let (list, chosen) = (self.list.clone(), self.chosen.id);
        let line = move |i: usize, _: &mut Window, _: &mut App| {
            let s = list[i];
            let (me, open) = (me.clone(), me.clone());
            list_row(s.id, s.name)
                .fact(length_name(s.seconds))
                .chosen(s.id == chosen)
                .on_click(move |_, _, cx| {
                    me.update(cx, |m, cx| {
                        m.choose(s, cx);
                        m.listen(cx);
                    })
                })
                .on_open(move |_, cx| {
                    open.update(cx, |m, cx| {
                        m.choose(s, cx);
                        m.add(cx);
                    })
                })
        };
        v().size_full()
            .child(search_field(&self.search).side())
            .child(setting(
                "Kind",
                select("group", names, Some(on), move |i, _, cx| {
                    pick.update(cx, |m, cx| {
                        m.group = i.checked_sub(1).and_then(|i| self::groups().get(i).copied());
                        m.filter(cx);
                    })
                }),
            ))
            .child(div().flex_1().min_h_0().mx(px(-8.)).child(if self.list.is_empty() {
                placeholder("No sound has this name. Try another word, or look in all sounds.", None, cx).into_any_element()
            } else {
                virtual_list("sounds", self.list.len(), &self.scroll, line)
            }))
            .child(self.foot(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_can_be_added() {
        for s in synth::sounds() {
            let id = library_id(s);
            assert!(vv_engine::library::asset(&id).is_some(), "{id}");
            assert_eq!(vv_engine::library::recipe(&id).map(|r| r.id), Some(s.id));
        }
    }

    #[test]
    fn search_looks_at_names_and_groups() {
        let all = search("", None).len();
        let g = groups();
        assert_eq!(g.iter().map(|g| search("", Some(g)).len()).sum::<usize>(), all);
        assert!(!search(&g[0].to_uppercase(), None).is_empty());
        assert!(search("no such thing", None).is_empty());
    }
}
