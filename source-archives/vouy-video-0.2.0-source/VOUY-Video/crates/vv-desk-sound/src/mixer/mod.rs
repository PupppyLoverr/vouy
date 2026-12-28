//! The sums and the acts behind the tool Sound: the strips of the tracks, the levels of what plays, and the loudness of
//! the whole film.
//!
//! - `strip`: what can be done to a track or to the whole film
//! - `automation`: how moves of a fader become keyframes
//! - `levels`: what the player plays now
//! - `effect`: the window of an effect with its graph
//! - `response`: the curves of effects, and spectra
//! - `tape`: listens to one place in the mix
//! - `loudness`: measures the film and brings it to a target

pub mod automation;
pub mod effect;
pub mod levels;
pub mod loudness;
pub mod response;
pub mod strip;
pub mod tape;

use gpui::App;
use vv_core::edit::TrackPatch;
use vv_core::model::TrackKind;
use vv_core::{Command, Id};

use crate::commands::command;
use crate::registry::Registry;
use crate::state::app;
use automation::desk;
use levels::levels;
use loudness::gauge;

pub fn register(r: &mut Registry) {
    r.command(command("mixer.mute", "Mute the track", "Sound", "volume-off", |_, cx| switch(false, cx)).needs(has_track, "Select a sound track first"));
    r.command(command("mixer.solo", "Solo the track", "Sound", "headphones", |_, cx| switch(true, cx)).needs(has_track, "Select a sound track first"));
    r.command(
        command("mixer.clear_solo", "Turn off solo and mute everywhere", "Sound", "headphones", |_, cx| {
            app(cx).update(cx, |s, cx| {
                let list = s
                    .sequence()
                    .tracks_of(TrackKind::Audio)
                    .filter(|own| own.solo || own.muted)
                    .map(|t| Command::UpdateTrack { id: t.id, patch: TrackPatch { solo: Some(false), muted: Some(false), ..Default::default() } })
                    .collect();
                s.edit_all("Turn off solo and mute", list, cx);
            })
        })
        .needs(|cx| app(cx).read(cx).sequence().tracks_of(TrackKind::Audio).any(|own| own.solo || own.muted), "No track is on solo or muted"),
    );
    r.command(
        command("mixer.write", "Write fader moves as keyframes", "Sound", "record", |_, cx| {
            let d = desk(cx);
            d.update(cx, |d, cx| d.set_write(!d.write, cx));
        })
        .checked(automation::writes),
    );
    r.command(command("mixer.reset_peaks", "Reset peaks and clip lights", "Sound", "refresh", |_, cx| {
        let l = levels(cx);
        l.update(cx, |l, cx| l.reset(cx));
    }));
    r.command(command("mixer.measure", "Measure the loudness", "Sound", "gauge", |_, cx| {
        let g = gauge(cx);
        g.update(cx, |g, cx| g.measure(cx));
    })
    .needs(has_film, NO_FILM));
    r.command(command("mixer.reach_target", "Bring the film to the loudness target", "Sound", "target", |_, cx| {
        let g = gauge(cx);
        g.update(cx, |g, cx| g.reach(cx));
    })
    .needs(has_film, NO_FILM));
}

/// The audio track that commands work on: the chosen one, or the one that gets new clips.
pub fn track(cx: &App) -> Option<Id> {
    let s = app(cx).read(cx);
    let q = s.sequence();
    let audio = |id: &Id| q.track(*id).is_some_and(|t| t.kind == TrackKind::Audio);
    let of_clip = s.primary().map(|(t, _)| t.id);
    [s.selection.track, of_clip, s.target_audio].into_iter().flatten().find(audio)
}

const NO_FILM: &str = "The film has no clip yet";

fn has_film(cx: &App) -> bool {
    app(cx).read(cx).has_clips()
}

fn has_track(cx: &App) -> bool {
    track(cx).is_some()
}

fn switch(solo: bool, cx: &mut App) {
    let Some(id) = track(cx) else { return };
    app(cx).update(cx, |s, cx| {
        let Some(own) = s.sequence().track(id) else { return };
        let patch = if solo { TrackPatch { solo: Some(!own.solo), ..Default::default() } } else { TrackPatch { muted: Some(!own.muted), ..Default::default() } };
        s.edit_all(if solo { "Solo track" } else { "Mute track" }, vec![Command::UpdateTrack { id, patch }], cx);
    });
}
