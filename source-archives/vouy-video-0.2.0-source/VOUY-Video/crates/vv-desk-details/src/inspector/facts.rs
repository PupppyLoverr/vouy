//! What is not a clip: the film, a track, a transition, a gap, a scene, a marker and the files of the footage.

use std::path::Path;

use gpui::{App, Context, SharedString, Window, canvas, div, prelude::*, px};
use vv_core::edit::{COMMON_RATES, MediaPatch, ScenePatch, Target, TrackPatch};
use vv_core::model::{Align, ColorMode, Content, MediaItem, MediaKind, SequenceSettings, TrackKind};
use vv_core::{Command, Ease, Id, Param, Track, query, registry};

use super::groups::{LETTERS, is_used, rest};
use super::rows::{Line, OUT, action, chooser, room, fact, in_row, line, note, plain, run_all, with_field};
use super::settings::{Column, WIDE, label_row};
use super::spot::{Owner, Spot};
use super::{Body, inputs};
use crate::file_dialog::size_name;
use crate::state::app;
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::ui::*;
use crate::{files, names};

/// The shapes a film can have, with what they are called.
const FORMATS: [(u32, u32, &str); 8] = [
    (3840, 2160, "4K"),
    (1920, 1080, "Full HD"),
    (1280, 720, "HD"),
    (1080, 1920, "Upright"),
    (1080, 1080, "Square"),
    (1080, 1350, "Portrait"),
    (4096, 2160, "Cinema"),
    (2560, 1080, "Wide"),
];

const COLOURS: [(ColorMode, &str); 3] = [(ColorMode::Rec709, "Rec. 709"), (ColorMode::Hdr10, "HDR10"), (ColorMode::Hlg, "HLG")];

pub fn channels(n: u32) -> String {
    match n {
        0 => "No sound".into(),
        1 => "Mono".into(),
        2 => "Stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} channels"),
    }
}

/// The names that files use for codecs, as people know them.
fn codec_name(c: &str) -> String {
    match c {
        "h264" => "H.264".into(),
        "prores" => "ProRes".into(),
        "dnxhd" => "DNxHD".into(),
        "mjpeg" => "JPEG".into(),
        c if c.starts_with("pcm") => "PCM".into(),
        c => c.to_uppercase(),
    }
}

fn size_text(w: u32, h: u32) -> String {
    format!("{w} \u{d7} {h}")
}

/// The film settings of the open sequence, changed as one step.
fn film_step(label: &str, phase: Phase, cx: &mut App, change: impl Fn(&mut SequenceSettings)) {
    app(cx).update(cx, |s, cx| {
        let (id, mut settings) = (s.sequence().id, s.sequence().settings.clone());
        change(&mut settings);
        let list = if phase == Phase::Cancel { vec![] } else { vec![Command::SetSequenceSettings { id, settings }] };
        _ = s.slide(label, list, phase, cx);
    });
}

impl Body {
    // The film

    /// Format, frames, colour and loudness.
    pub fn film_side(&mut self, cx: &mut Context<Self>) -> Vec<Line> {
        let s = app(cx).read(cx);
        let (q, now) = (s.sequence().clone(), s.sequence().settings.clone());
        let on = FORMATS.iter().position(|f| (f.0, f.1) == (now.width, now.height));
        let shapes = FORMATS.iter().map(|f| Choose { label: size_text(f.0, f.1).into(), note: Some(f.2.into()), ..Default::default() }).collect();
        let format = select("format", shapes, on, |i, _, cx| film_step("Change the format", Phase::Done, cx, |s| (s.width, s.height) = (FORMATS[i].0, FORMATS[i].1)));
        let rates = COMMON_RATES.iter().map(|r| Choose::from(names::fps_name(r.1))).collect();
        let frames = select("frames", rates, COMMON_RATES.iter().position(|r| r.1 == now.rate), |i, _, cx| {
            film_step("Change the frames", Phase::Done, cx, |s| s.rate = COMMON_RATES[i].1)
        });
        let colour = select("colour", COLOURS.iter().map(|c| Choose::from(c.1)).collect(), COLOURS.iter().position(|c| c.0 == now.color), |i, _, cx| {
            film_step("Change the colour", Phase::Done, cx, |s| s.color = COLOURS[i].0)
        });
        let target = q.master.effects.iter().find(|e| e.kind == "loudness" && e.enabled).map(|e| e.params.get("target").map_or(-14., |t| t.value.num()));
        let loud = target.map_or_else(|| if crate::edits::has_sound(&q) { "Not set" } else { "This film has no sound" }.to_string(), |t| format!("{} LUFS", show_number(t, 1)));
        // The film has to be measured before its loudness can be set, which is the work of Sound.
        let loudness = chooser("loudness", loud, target.is_none(), |_, _, cx| app(cx).update(cx, |s, cx| s.show_tool("sound", cx)), cx);
        vec![
            line("format", "Format", format.placeholder(size_text(now.width, now.height)), cx),
            line("frames", "Frames", frames.placeholder(names::fps_name(now.rate)), cx),
            line("colour", "Colour", colour, cx),
            line("loudness", "Loudness", loudness, cx),
        ]
    }

    pub fn film(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let q = app(cx).read(cx).sequence().clone();
        let (id, now) = (q.id, q.settings.clone());
        let kind = inputs::Kind { placeholder: "Name", rows: 1, ..Default::default() };
        let input = self.inputs.get(
            format!("sequence {id}"),
            &q.name,
            kind,
            move |text, phase, _, cx| {
                if phase == Phase::Done && !text.trim().is_empty() {
                    run_all("Rename the film", vec![Command::RenameSequence { id, name: text.trim().into() }], cx);
                }
            },
            window,
            cx,
        );
        let mut lines = self.film_side(cx);
        let side = |name: &'static str, value: u32, put: fn(&mut SequenceSettings, u32)| {
            // Video needs an even number of pixels.
            number(name, f64::from(value))
                .range(16., 8192.)
                .step(2.)
                .decimals(0)
                .on_change(move |v, phase, _, cx| film_step("Change the format", phase, cx, |s| put(s, (v / 2.).round() as u32 * 2)))
        };
        let own = super::rows::pair(side("wide", now.width, |s, v| s.width = v), side("high", now.height, |s, v| s.height = v).unit("px"), cx);
        lines.insert(1, line("own", "Own size", own, cx));
        let swap: Why = (now.width == now.height).then(|| "The film is square".into());
        lines.insert(2, action("swap", "Swap width and height", swap, |_, cx| film_step("Change the format", Phase::Done, cx, |s| std::mem::swap(&mut s.width, &mut s.height)), cx));
        let back = super::rows::colour(vv_core::Value::from(now.background.as_str()).color(), true, cx, |c, phase, _, cx| {
            film_step("Change the background", phase, cx, |s| s.background = to_hex(c))
        });
        lines.push(line("background", "Background", back, cx));
        let linear = toggle("linear", now.linear_blending).on_change(|on, _, cx| film_step("Change how it mixes", Phase::Done, cx, |s| s.linear_blending = on));
        lines.push(line("linear", "Mixes in linear light", plain(linear), cx));
        lines.push(with_field("name", "Name", &input, cx));

        let of = |k: TrackKind| q.tracks_of(k).count();
        let clips: usize = q.tracks.iter().map(|t| t.clips.len()).sum();
        let about = vec![
            fact("Length", now.rate.timecode(q.duration()), cx),
            fact("Shape", names::ratio_name(now.width, now.height), cx),
            fact("Picture tracks", of(TrackKind::Video).to_string(), cx),
            fact("Sound tracks", of(TrackKind::Audio).to_string(), cx),
            fact("Clips", clips.to_string(), cx),
            fact("Scenes", q.scenes.len().to_string(), cx),
            fact("Markers", q.markers.len().to_string(), cx),
        ];
        vec![Column::new("film", "Film", lines), Column::new("about", "About", about)]
    }

    // A transition

    pub fn transition(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let q = app(cx).read(cx).sequence().clone();
        let Some((track, tr)) = q.tracks.iter().find_map(|t| Some((t, t.transitions.iter().find(|x| x.id == id)?))) else { return vec![] };
        let tr = tr.clone();
        let def = registry::transition(&tr.kind);
        let sound = track.kind == TrackKind::Audio;
        let list = sorted_by_category(registry::TRANSITIONS.iter().filter(|d| (d.category == "Audio" || d.category == "Sound") == sound).collect());
        let on = list.iter().position(|d| d.kind == tr.kind);
        let kinds: Vec<&'static str> = list.iter().map(|d| d.kind).collect();
        let shapes = list.iter().map(|d| Choose { label: d.name.into(), group: Some(d.category.into()), ..Default::default() }).collect();
        let edit = move |label: &str, phase: Phase, cx: &mut App, f: &dyn Fn(&mut Command)| {
            let mut c = Command::UpdateTransition { id, kind: None, duration: None, align: None, ease: None, params: None };
            f(&mut c);
            app(cx).update(cx, |s, cx| _ = s.slide(label, if phase == Phase::Cancel { vec![] } else { vec![c] }, phase, cx));
        };
        let kind = select("kind", shapes, on, move |i, _, cx| {
            edit("Change the transition", Phase::Done, cx, &|c| {
                if let Command::UpdateTransition { kind, .. } = c {
                    *kind = Some(kinds[i].into())
                }
            })
        });
        let length = number("length", tr.duration as f64).range(2., 100_000.).step(1.).decimals(0).unit("frames").on_change(move |v, phase, _, cx| {
            edit("Change the length of the transition", phase, cx, &|c| {
                if let Command::UpdateTransition { duration, .. } = c {
                    *duration = Some(v.round() as i64)
                }
            })
        });
        let mut lines = vec![line("kind", "Kind", kind, cx), line("length", "Length", length, cx)];
        if tr.left.is_some() && tr.right.is_some() {
            const PLACES: [(Align, &str); 3] = [(Align::End, "Before the cut"), (Align::Center, "Over the cut"), (Align::Start, "After the cut")];
            let place = select("align", PLACES.iter().map(|p| Choose::from(p.1)).collect(), PLACES.iter().position(|p| p.0 == tr.align), move |i, _, cx| {
                edit("Move the transition", Phase::Done, cx, &|c| {
                    if let Command::UpdateTransition { align, .. } = c {
                        *align = Some(PLACES[i].0)
                    }
                })
            });
            lines.push(line("place", "Lies", place, cx));
        }
        let ways = Ease::PRESETS.iter().map(|(n, _)| Choose::from(*n)).collect();
        let way = select("way", ways, Ease::PRESETS.iter().position(|(_, e)| *e == tr.ease), move |i, _, cx| {
            edit("Change how the transition moves", Phase::Done, cx, &|c| {
                if let Command::UpdateTransition { ease, .. } = c {
                    *ease = Some(Ease::PRESETS[i].1)
                }
            })
        });
        lines.push(line("way", "Moves", way.placeholder("Own curve"), cx));
        for p in def.iter().flat_map(|d| &d.params) {
            lines.push(self.setting(p, vec![Spot { owner: Owner::Transition(id), path: p.key.into() }], window, cx));
        }
        let others: Vec<Id> = track.transitions.iter().map(|t| t.id).filter(|t| *t != id).collect();
        let why: Why = others.is_empty().then(|| "It is the only transition on this track".into());
        let same = action(
            "same",
            "Use for all on this track",
            why,
            move |_, cx| {
                let one = |id: &Id| Command::UpdateTransition {
                    id: *id,
                    kind: Some(tr.kind.clone()),
                    duration: Some(tr.duration),
                    align: None,
                    ease: Some(tr.ease),
                    params: Some(tr.params.clone()),
                };
                run_all("Make the transitions the same", others.iter().map(one).collect(), cx);
            },
            cx,
        );
        lines.push(same.after_a_gap());
        lines.push(action("remove", "Take the transition out", None, move |_, cx| run_all("Take the transition out", vec![Command::RemoveTransition { id }], cx), cx));
        vec![Column::new("transition", "Transition", lines)]
    }

    // A gap

    pub fn gap(&mut self, track: Id, frame: i64, cx: &mut Context<Self>) -> Vec<Column> {
        let q = app(cx).read(cx).sequence().clone();
        let Some(t) = q.track(track) else { return vec![] };
        let Some((from, to)) = gap_at(t, frame) else { return vec![Column::new("gap", "Gap", vec![note("Nothing comes after this place.", 1, cx)])] };
        let rate = q.settings.rate;
        let why: Why = t.locked.then(|| "The track is locked".into());
        let close = action("close", "Close the gap", why, move |_, cx| run_all("Close the gap", vec![Command::CloseGap { track, frame }], cx), cx);
        let lines = vec![
            fact("In", rate.timecode(from), cx),
            fact("Out", rate.timecode(to - 1), cx),
            fact("Length", rate.timecode(to - from), cx),
            fact("Track", t.name.clone(), cx).after_a_gap(),
            close,
        ];
        vec![Column::new("gap", "Gap", lines)]
    }

    // A marker

    pub fn marker(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let q = app(cx).read(cx).sequence().clone();
        let Some(m) = q.markers.iter().find(|m| m.id == id).cloned() else { return vec![] };
        let rate = q.settings.rate;
        let blank = move || Command::UpdateMarker { id, frame: None, name: None, note: None, color: None, duration: None };
        let time = move |name: &'static str, now: i64, label: &'static str, put: fn(&mut Command, i64)| {
            number(name, now as f64).timecode(rate).range(0., 1e9).on_change(move |v, phase, _, cx| {
                let mut c = blank();
                put(&mut c, v.round() as i64);
                app(cx).update(cx, |s, cx| _ = s.slide(label, if phase == Phase::Cancel { vec![] } else { vec![c] }, phase, cx));
            })
        };
        let at = time("at", m.frame, "Move the marker", |c, v| {
            if let Command::UpdateMarker { frame, .. } = c {
                *frame = Some(v)
            }
        });
        let length = time("length", m.duration, "Change the length of the marker", |c, v| {
            if let Command::UpdateMarker { duration, .. } = c {
                *duration = Some(v)
            }
        });
        let name = self.text_of(format!("marker {id}"), &m.name, "Name", 1, window, cx, move |text, cx| {
            run_all("Rename the marker", vec![Command::UpdateMarker { id, frame: None, name: Some(text), note: None, color: None, duration: None }], cx)
        });
        let words = self.text_of(format!("marker note {id}"), &m.note, "Note", 3, window, cx, move |text, cx| {
            run_all("Change the note", vec![Command::UpdateMarker { id, frame: None, name: None, note: Some(text), color: None, duration: None }], cx)
        });
        let label = label_row(m.color, false, move |n, cx| run_all("Change the label", vec![Command::UpdateMarker { id, frame: None, name: None, note: None, color: Some(n), duration: None }], cx), cx);
        let lines = vec![
            with_field("name", "Name", &name, cx),
            line("at", "At", at, cx),
            line("length", "Length", length, cx),
            label,
            tall_field(&words, cx),
            action("delete", "Delete the marker", None, move |_, cx| run_all("Delete the marker", vec![Command::RemoveMarker { id }], cx), cx),
        ];
        vec![Column::new("marker", "Marker", lines)]
    }

    // A scene

    pub fn scene(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let q = app(cx).read(cx).sequence().clone();
        let Some(c) = q.scenes.iter().find(|c| c.id == id).cloned() else { return vec![] };
        let rate = q.settings.rate;
        let time = move |name: &'static str, now: i64, label: &'static str, patch: fn(&vv_core::model::Scene, i64) -> ScenePatch| {
            let was = c.clone();
            number(name, now as f64).timecode(rate).range(0., 1e9).on_change(move |v, phase, _, cx| {
                let c = Command::UpdateScene { id, patch: patch(&was, v.round() as i64) };
                app(cx).update(cx, |s, cx| _ = s.slide(label, if phase == Phase::Cancel { vec![] } else { vec![c] }, phase, cx));
            })
        };
        let Some(c) = q.scenes.iter().find(|c| c.id == id) else { return vec![] };
        let name = self.text_of(format!("scene {id}"), &c.name, "Name", 1, window, cx, move |text, cx| {
            run_all("Rename the scene", vec![Command::UpdateScene { id, patch: ScenePatch { name: Some(text), ..Default::default() } }], cx)
        });
        let words = self.text_of(format!("scene note {id}"), &c.note, "Note", 3, window, cx, move |text, cx| {
            run_all("Change the note", vec![Command::UpdateScene { id, patch: ScenePatch { note: Some(text), ..Default::default() } }], cx)
        });
        let start = time("start", c.start, "Move the scene", |_, v| ScenePatch { start: Some(v), ..Default::default() });
        let length = time.clone()("length", c.duration, "Change the length of the scene", |_, v| ScenePatch { duration: Some(v.max(1)), ..Default::default() });
        let clips = q.tracks.iter().filter(|t| t.kind == TrackKind::Video).map(|t| t.clips.iter().filter(|k| k.start < c.end() && k.end() > c.start).count()).sum::<usize>();
        let mut lines = vec![
            with_field("name", "Name", &name, cx),
            line("start", "In", start, cx),
            fact("Out", rate.timecode(c.end() - 1), cx),
            line("length", "Length", length, cx),
            fact("Clips", clips.to_string(), cx).after_a_gap(),
        ];
        if let Some(ch) = c.chapter.and_then(|ch| q.chapters.iter().find(|x| x.id == ch)) {
            lines.push(fact("Chapter", ch.name.clone(), cx));
        }
        lines.push(tall_field(&words, cx));
        lines.push(action("delete", "Remove the scene, keep its clips", None, move |_, cx| run_all("Remove a scene", vec![Command::RemoveScene { id }], cx), cx));
        vec![Column::new("scene", "Scene", lines)]
    }

    // A track

    /// Name, level or look, muted or hidden, locked.
    pub fn track_side(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Vec<Line> {
        let q = app(cx).read(cx).sequence().clone();
        let Some(track) = q.track(id) else { return vec![] };
        let mut lines = vec![self.track_name(track, window, cx)];
        if let (TrackKind::Audio, Some(p)) = (track.kind, registry::STRIP.param("volume")) {
            lines.push(self.setting(p, vec![Spot { owner: Owner::Track(id), path: p.key.into() }], window, cx));
        }
        lines.push(if track.kind == TrackKind::Audio { switch(id, "Muted", track.muted, muted, cx) } else { switch(id, "Hidden", track.hidden, hidden, cx) });
        lines.push(switch(id, "Locked", track.locked, locked, cx));
        if track.kind == TrackKind::Caption {
            for (i, key) in ["font", "size", "place", "highlight"].into_iter().enumerate() {
                let l = self.style_row(id, key, window, cx);
                lines.extend(l.map(|l| if i == 0 { l.after_a_gap() } else { l }));
            }
        }
        lines
    }

    fn track_name(&mut self, track: &Track, window: &mut Window, cx: &mut Context<Self>) -> Line {
        let id = track.id;
        let input = self.text_of(format!("track {id}"), &track.name, "Name", 1, window, cx, move |text, cx| {
            if !text.is_empty() {
                run_all("Rename the track", vec![Command::UpdateTrack { id, patch: TrackPatch { name: Some(text), ..Default::default() } }], cx);
            }
        });
        with_field("name", "Name", &input, cx)
    }

    /// One setting of the look that all captions of a track have.
    fn style_row(&mut self, id: Id, key: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Line> {
        let p = registry::generator("caption")?.param(key)?;
        let spots = vec![Spot { owner: Owner::Style(id), path: p.key.into() }];
        match key {
            "place" => self.place_row(spots, cx),
            "highlight" => self.lights_row(spots, cx),
            _ => Some(self.setting(p, spots, window, cx)),
        }
    }

    pub fn track(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let q = app(cx).read(cx).sequence().clone();
        let Some(track) = q.track(id).cloned() else { return vec![] };
        let sound = track.kind == TrackKind::Audio;
        let kind = match track.kind {
            TrackKind::Caption => "Captions".to_string(),
            _ => track.role.map_or_else(|| if sound { "Sound" } else { "Picture" }.to_string(), |r| r.name().to_string()),
        };
        let mut lines = vec![self.track_name(&track, window, cx), fact("Kind", kind, cx)];
        if sound {
            lines.push(switch(id, "Muted", track.muted, muted, cx));
            lines.push(switch(id, "Heard alone", track.solo, |on| TrackPatch { solo: Some(on), ..Default::default() }, cx));
        } else {
            lines.push(switch(id, "Hidden", track.hidden, hidden, cx));
        }
        lines.push(switch(id, "Locked", track.locked, locked, cx));
        lines.push(switch(id, "Follows cuts", track.sync, |on| TrackPatch { sync: Some(on), ..Default::default() }, cx));
        lines.push(fact("Clips", track.clips.len().to_string(), cx).after_a_gap());
        let mut out = vec![Column::new("track", "Track", lines)];
        match track.kind {
            TrackKind::Audio => {
                let mut lines = vec![];
                for p in registry::STRIP.params.iter().filter(|p| !p.key.starts_with("fade_")) {
                    lines.push(self.setting(p, vec![Spot { owner: Owner::Track(id), path: p.key.into() }], window, cx));
                }
                out.push(Column::new("sound", "Sound", lines));
                out.extend(self.effect_columns_of(vec![Target::Track { id }], window, cx));
            }
            TrackKind::Caption => {
                let Some(def) = registry::generator("caption") else { return out };
                let known = |k: &str| def.param(k).map(|p| track.style.get(k).map_or_else(|| p.default_value(), |q: &Param| q.value.clone()));
                for (gid, name, keys) in LETTERS.iter().map(|g| (g.id, g.name, g.keys.to_vec())).chain([("more", "More", rest(def))]) {
                    let mut lines = vec![];
                    for p in keys.iter().filter_map(|k| def.param(k)).filter(|p| p.key != "text" && is_used(p.key, &known)) {
                        if matches!(p.key, "place" | "highlight") {
                            lines.extend(self.style_row(id, p.key, window, cx));
                        }
                        if p.key != "place" {
                            let spots = vec![Spot { owner: Owner::Style(id), path: p.key.into() }];
                            lines.push(if p.key == "highlight" { self.setting_as("How they light up", p, spots, window, cx) } else { self.setting(p, spots, window, cx) });
                        }
                    }
                    if !lines.is_empty() {
                        out.push(Column::new(gid, if gid == "text" { "All captions" } else { name }, lines));
                    }
                }
            }
            TrackKind::Video => {}
        }
        out
    }

    // Files

    pub fn files(&mut self, ids: Vec<Id>, window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let t = *Theme::get(cx);
        let s = app(cx).read(cx);
        let (project, session) = (s.project.clone(), s.session.clone());
        let Some(m) = ids.last().and_then(|id| project.media(*id)).cloned() else { return vec![] };
        let (id, one) = (m.id, ids.len() == 1);
        let edit = move |label: &str, patch: MediaPatch, cx: &mut App| {
            run_all(label, ids.iter().map(|id| Command::UpdateMedia { id: *id, patch: Box::new(patch.clone()) }).collect(), cx);
        };
        let mut lines = vec![];
        if one {
            let set = edit.clone();
            let name = self.text_of(format!("media {id}"), &m.name, "Name", 1, window, cx, move |text, cx| {
                if !text.is_empty() {
                    set("Rename the file in the list", MediaPatch { name: Some(text), ..Default::default() }, cx);
                }
            });
            lines.push(with_field("name", "Name", &name, cx));
        }
        let set = edit.clone();
        let stars = h().children((1..=5u8).map(|n| {
            let (set, on, now) = (set.clone(), m.rating >= n, m.rating);
            in_row(icon_button(nth("star", n), if on { "star-filled" } else { "star" }))
                .color(if on { t.text } else { t.faint })
                .tip(format!("{n} of 5"))
                .on_click(move |_, _, cx| set("Change the rating", MediaPatch { rating: Some(if now == n { 0 } else { n }), ..Default::default() }, cx))
        }));
        lines.push(line("rating", "Rating", stars, cx));
        let set = edit.clone();
        lines.push(label_row(m.label, false, move |n, cx| set("Change the label", MediaPatch { label: Some(n), ..Default::default() }, cx), cx));
        if one {
            let set = edit.clone();
            let words = self.text_of(format!("tags {id}"), &m.tags.join(", "), "beach, evening", 1, window, cx, move |text, cx| {
                set("Change the tags", MediaPatch { tags: Some(tags(&text)), ..Default::default() }, cx)
            });
            lines.push(with_field("tags", "Tags", &words, cx));
        }
        if session.is_offline(id) {
            lines.push(action("find", "Find the file again", None, move |window, cx| files::relink(id, window, cx), cx).after_a_gap());
        } else if one {
            let path = m.path.clone();
            lines.push(action("show", "Show in folder", None, move |_, cx| cx.reveal_path(Path::new(&path)), cx).after_a_gap());
        }
        if m.kind == MediaKind::Video && one {
            lines.push(self.light_copy(&m, edit, cx));
        }
        let mut out = vec![Column::new("file", if one { "File".into() } else { SharedString::from("Files") }, lines)];
        if m.kind != MediaKind::Audio {
            let shape = m.info.width.max(1) as f32 / m.info.height.max(1) as f32;
            let high = (WIDE / shape).min(210.);
            let image = self.thumbs.get(&session, id, crate::pictures::round_time(m.info.duration * 0.1, 1.));
            let show = image.map(|i| canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&i, b, false, R_CLIP, window)).size_full());
            let picture = div().w(px(WIDE)).h(px(high)).rounded(R_CLIP).overflow_hidden().bg(t.black).children(show);
            out.push(Column::new("look", "Picture", vec![Line::new(high, picture)]));
        }
        if one {
            let uses = project.sequences.iter().flat_map(|s| s.clips()).filter(|(_, c)| matches!(c.content, Content::Media { media } if media == id)).count();
            let used = match uses {
                0 => "Not yet".to_string(),
                1 => "Once".into(),
                n => format!("{n} times"),
            };
            let facts = facts_of(&m, project.active().settings.rate).into_iter().chain([("In the film", used)]).map(|(name, value)| fact(name, value, cx)).collect();
            out.push(Column::new("facts", "About the file", facts));
        }
        out
    }

    /// The small copy that a large file plays from.
    fn light_copy(&self, m: &MediaItem, edit: impl Fn(&str, MediaPatch, &mut App) + 'static, cx: &mut Context<Self>) -> Line {
        let t = *Theme::get(cx);
        let s = app(cx).read(cx);
        let job = s.running_jobs().find(|j| j.kind == "proxy" && j.media == Some(m.id)).map(|j| j.progress as f32);
        let (id, has, session) = (m.id, s.session.light_copy(m.id).is_some(), s.session.clone());
        // One that came by itself is not a part of the film, so it cannot be taken out of it.
        let own: Why = (has && m.proxy.is_none()).then(|| "This copy was made by itself, as the settings of the program say".into());
        let control = match job {
            Some(at) => div().w(px(96.)).pr(px(OUT)).child(progress(Some(at), t.text, cx)).into_any_element(),
            None => plain(toggle("copy", has).off(own).on_change(move |on, _, cx| {
                if on {
                    session.make_proxy(id);
                    app(cx).update(cx, |_, cx| cx.notify());
                } else {
                    edit("Take the light copy away", MediaPatch { proxy: Some(String::new()), ..Default::default() }, cx);
                }
            }))
            .into_any_element(),
        };
        line("copy", "Plays from a light copy", control, cx)
    }

    /// A field whose finished text goes to `keep`.
    #[allow(clippy::too_many_arguments)]
    fn text_of(
        &mut self,
        key: String,
        text: &str,
        placeholder: &'static str,
        rows: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
        keep: impl Fn(String, &mut App) + 'static,
    ) -> gpui::Entity<TextInput> {
        let kind = inputs::Kind { placeholder, rows, ..Default::default() };
        self.inputs.get(
            key,
            text,
            kind,
            move |text, phase, _, cx| {
                if phase == Phase::Done {
                    keep(text.trim().to_string(), cx);
                }
            },
            window,
            cx,
        )
    }
}

fn tall_field(input: &gpui::Entity<TextInput>, cx: &App) -> Line {
    let high = f32::from(Sizes::get(cx).h_area) + 8.;
    room(high, OUT, field(input).side()).after_a_gap()
}

fn muted(on: bool) -> TrackPatch {
    TrackPatch { muted: Some(on), ..Default::default() }
}

fn hidden(on: bool) -> TrackPatch {
    TrackPatch { hidden: Some(on), ..Default::default() }
}

fn locked(on: bool) -> TrackPatch {
    TrackPatch { locked: Some(on), ..Default::default() }
}

fn switch(id: Id, name: &'static str, on: bool, patch: fn(bool) -> TrackPatch, cx: &App) -> Line {
    let switch = toggle(name, on).on_change(move |on, _, cx| run_all(&format!("{name}: {}", if on { "on" } else { "off" }), vec![Command::UpdateTrack { id, patch: patch(on) }], cx));
    line(name, name, plain(switch), cx)
}

/// The empty place on a track that a frame lies in.
fn gap_at(t: &Track, frame: i64) -> Option<(i64, i64)> {
    query::gaps(t).into_iter().find(|g| (g.0..g.1).contains(&frame))
}

/// Tags from a list with commas. Each one once.
fn tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in text.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t.into());
        }
    }
    out
}

fn facts_of(m: &MediaItem, film: vv_core::Rate) -> Vec<(&'static str, String)> {
    let i = &m.info;
    let mut out = vec![];
    if i.has_video || m.kind == MediaKind::Image {
        out.push(("Size", size_text(i.width, i.height)));
    }
    if m.kind == MediaKind::Video {
        out.push(("Frames", names::fps_name(i.rate)));
    }
    if m.kind != MediaKind::Image {
        out.push(("Length", names::length_name(i.duration)));
    }
    if !i.video_codec.is_empty() {
        out.push(("Picture", codec_name(&i.video_codec)));
    }
    let hdr = match i.color_transfer.as_str() {
        "smpte2084" => Some("HDR10"),
        "arib-std-b67" => Some("HLG"),
        _ => None,
    };
    out.extend(hdr.map(|h| ("Colour", h.to_string())));
    if i.has_alpha {
        out.push(("See-through parts", "Yes".into()));
    }
    if i.has_audio {
        let rate = (i.sample_rate > 0).then(|| format!("{} kHz", show_number(f64::from(i.sample_rate) / 1000., 1)));
        let codec = (!i.audio_codec.is_empty()).then(|| codec_name(&i.audio_codec));
        out.push(("Sound", [Some(channels(i.channels)), rate, codec].into_iter().flatten().collect::<Vec<_>>().join(", ")));
    }
    if let Some(start) = &i.start {
        out.push(("Starts at", start.text(if i.has_video && i.rate.fps() > 0. { i.rate } else { film })));
    }
    out.extend(i.recorded.as_deref().map(|r| ("Recorded", day(r))));
    out.extend(i.reel.clone().map(|r| ("Reel", r)));
    if i.size_bytes > 0 {
        out.push(("On the disk", size_name(i.size_bytes)));
    }
    out.extend(m.credit.as_ref().map(|c| ("Licence", c.license.clone())));
    out
}

/// "14 Mar 2026, 09:26" for the time a file gives as 2026-03-14T09:26:53+01:00.
fn day(at: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (date, time) = at.split_once(['T', ' ']).unwrap_or((at, ""));
    let parts: Vec<usize> = date.split('-').filter_map(|p| p.parse().ok()).collect();
    let [y, m, d] = parts[..] else { return at.to_string() };
    let Some(month) = MONTHS.get(m.wrapping_sub(1)) else { return at.to_string() };
    match time.get(..5) {
        Some(clock) => format!("{d} {month} {y}, {clock}"),
        None => format!("{d} {month} {y}"),
    }
}

fn sorted_by_category(list: Vec<&'static registry::Def>) -> Vec<&'static registry::Def> {
    let mut order: Vec<&str> = vec![];
    for d in &list {
        if !order.contains(&d.category) {
            order.push(d.category);
        }
    }
    order.into_iter().flat_map(|c| list.iter().filter(move |d| d.category == c).copied().collect::<Vec<_>>()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_read_well() {
        assert_eq!((codec_name("pcm_s16le"), codec_name("h264"), codec_name("flac")), ("PCM".into(), "H.264".into(), "FLAC".into()));
        assert_eq!(tags(" Beach, evening,, beach ,sea"), ["Beach", "evening", "sea"]);
        assert_eq!(size_text(1920, 1080), "1920 \u{d7} 1080");
        assert_eq!((day("2026-03-14T09:26:53+01:00"), day("2026-12-01"), day("yesterday")), ("14 Mar 2026, 09:26".into(), "1 Dec 2026".into(), "yesterday".into()));
    }

    #[test]
    fn categories_stand_together() {
        let list = sorted_by_category(registry::TRANSITIONS.iter().collect());
        assert_eq!(list.len(), registry::TRANSITIONS.len());
        let mut seen: Vec<&str> = vec![];
        for d in list {
            if seen.last() != Some(&d.category) {
                assert!(!seen.contains(&d.category), "{} is split", d.category);
                seen.push(d.category);
            }
        }
    }
}
