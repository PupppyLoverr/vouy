//! What stands in the place of the timeline while Cameras is open.

use std::sync::Arc;

use gpui::{AnyElement, App, AppContext, Context, Entity, FocusHandle, Global, IntoElement, KeyDownEvent, Render, SharedString, StyleRefinement, Window, div, prelude::*, px};
use vv_core::edit::NewClip;
use vv_core::model::{Content, TrackKind};
use vv_core::{Command, Placement};

use crate::commands::{self, Do, command, why};
use crate::cuts::Cuts;
use crate::hand::place;
use crate::make::{self, here};
use crate::registry::{Registry, ToolDef, ToolHead};
use crate::run::{Run, beats, flat, next_beat};
use crate::state::{app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{button, h, on_control, placeholder, v};
use crate::wall::Wall;
use crate::{prefs, side};

/// The choice "A key cuts" among the preferences.
const ON_BEAT: &str = "cameras.on_beat";

pub fn register(r: &mut Registry) {
    crate::asks::cameras::answer(crate::asks::cameras::Answers { lands });
    r.tool(ToolDef {
        id: "cameras",
        name: "Cameras",
        key: "open.cameras",
        list: None,
        head: |cx| ToolHead { on: here(cx).map_or_else(SharedString::default, |r| r.cameras.name.clone().into()), facts: SharedString::default() },
        make: |window, cx| cx.new(|cx| Tool::new(window, cx)).into(),
        side: Some(|_, cx| cx.new(side::Side::new).into()),
    });
    r.tool_head("cameras", |head, _, cx| {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        if here(cx).is_none() {
            return head;
        }
        let say = s.body.on(div()).pl(px(8.)).min_w_0().truncate().text_color(t.dim).child("Press a number while it plays. The cut lands on the frame you see.");
        head.choices(say).fact(button("flat", "Open as a flat clip").ghost().command("cameras.flat"))
    });
    for c in make::commands() {
        r.command(c);
    }
    let none = |cx: &App| here(cx).is_some();
    r.command(command("cameras.flat", "Open as a flat clip", "Cameras", "layers", |_, cx| open_flat(cx)).needs(none, "The film has no camera clip"));
    r.command(command("cameras.sound", "Put the sound of the cameras in the film", "Cameras", "wave", |_, cx| put_sound(cx)).needs_so(|cx| no_sound_why(cx).is_none(), |cx| no_sound_why(cx).unwrap_or_default()));
    r.command(
        command("cameras.beat", "Cut cameras on the beat", "Cameras", "", |_, cx| {
            let on = !on_beat(cx);
            set_on_beat(on, cx);
        })
        .needs_so(|cx| has_beats(cx), |_| NO_BEATS.into())
        .checked(on_beat),
    );
}

pub const NO_BEATS: &str = "No beat is marked here. \u{201c}Mark the beats of the music\u{201d} does it";

pub fn on_beat(cx: &App) -> bool {
    prefs::get(cx).note(ON_BEAT).unwrap_or(false)
}

pub fn set_on_beat(on: bool, cx: &mut App) {
    prefs::set(cx, |p| p.remember(ON_BEAT, on));
    app(cx).update(cx, |_, cx| cx.notify());
}

/// The beats of the open film under the camera clip. They are looked up again only when the film changed.
#[derive(Default)]
struct Beats(std::cell::RefCell<Option<((usize, i64), Arc<Vec<i64>>)>>);

impl Global for Beats {}

fn beats_here(cx: &App) -> Arc<Vec<i64>> {
    let Some(run) = here(cx) else { return Default::default() };
    let s = app(cx).read(cx);
    let find = || Arc::new(beats(&s.project, s.sequence(), run.from(), run.to()));
    let Some(kept) = cx.try_global::<Beats>() else { return find() };
    let of = (Arc::as_ptr(&s.project) as usize, run.from());
    let mut kept = kept.0.borrow_mut();
    match &*kept {
        Some((k, all)) if *k == of => all.clone(),
        _ => {
            let all = find();
            *kept = Some((of, all.clone()));
            all
        }
    }
}

pub fn has_beats(cx: &App) -> bool {
    !beats_here(cx).is_empty()
}

/// Where a cut lands: at the playhead, or on the next beat.
fn lands(cx: &App) -> Option<i64> {
    if !on_beat(cx) {
        return None;
    }
    let run = here(cx)?;
    next_beat(&beats_here(cx), app(cx).read(cx).playhead(), run.to())
}

/// Cuts to a camera, or gives the part under the playhead this camera. What the digits do, for the pointer.
pub fn cut_to(camera: usize, change: bool, cx: &mut App) {
    let Some(run) = here(cx) else { return };
    let now = app(cx).read(cx).playhead();
    let (_, inside) = run.near(now);
    if inside != now {
        transport(cx).update(cx, |t, cx| t.seek(inside, cx));
    }
    let at = lands(cx);
    app(cx).update(cx, |s, cx| if change { s.change_angle(camera, cx) } else { s.switch_angle(camera, at, cx) });
}

fn open_flat(cx: &mut App) {
    let Some(run) = here(cx) else { return };
    app(cx).update(cx, |s, cx| {
        let list = flat(&run, s.sequence());
        if s.edit_all("Open as a flat clip", list, cx).is_some() {
            s.set_clips(run.parts.iter().map(|c| c.id).collect(), cx);
            s.leave_tool(cx);
        }
    });
}

/// Why the sound of the cameras cannot be put in the film.
fn no_sound_why(cx: &App) -> Option<SharedString> {
    let Some(run) = here(cx) else { return Some("The film has no camera clip".into()) };
    let s = app(cx).read(cx);
    if run.sounds(s.sequence()).next().is_some() {
        return Some("It is in the film already".into());
    }
    let heard = |a: &vv_core::model::Angle| s.project.media(a.media).is_some_and(|m| m.info.has_audio);
    (!run.cameras.angles.iter().any(heard)).then(|| "No camera has sound".into())
}

fn put_sound(cx: &mut App) {
    let Some(run) = here(cx) else { return };
    app(cx).update(cx, |s, cx| {
        let heard = |i: &usize| s.project.media(run.cameras.angles[*i].media).is_some_and(|m| m.info.has_audio);
        let all = 0..run.cameras.angles.len();
        let Some(angle) = run.cameras.audio_angle.filter(heard).or_else(|| all.clone().find(heard)) else { return };
        let (from, long) = (run.from(), run.to() - run.from());
        let q = s.sequence().clone();
        let mut list = vec![];
        if run.cameras.audio_angle != Some(angle) {
            list.push(Command::UpdateMulticam { id: run.cameras.id, angles: None, audio_angle: Some(Some(angle)) });
        }
        let track = q.tracks_of(TrackKind::Audio).find(|t| !t.locked && t.is_free(from, from + long, &[])).map(|t| t.id).unwrap_or_else(|| {
            list.push(Command::AddTrack { sequence: q.id, kind: TrackKind::Audio, name: None, index: None, role: None });
            s.project.next_id
        });
        let mut c = NewClip::new(Content::Multicam { multicam: run.cameras.id, angle }, from);
        (c.name, c.duration, c.src_in, c.speed) = (run.cameras.name.clone(), Some(long), run.parts[0].src_in, Some(run.parts[0].speed.clone()));
        list.push(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite });
        s.edit_all("Put the sound of the cameras in the film", list, cx);
    });
}

/// What stands in the row of the sound when the film has none of the cameras.
pub fn no_sound(_: &Run, cx: &App) -> AnyElement {
    let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
    let none = no_sound_why(cx);
    let words = if none.is_some() { "No camera has sound" } else { "The film does not have the sound of the cameras" };
    h().size_full()
        .gap(px(8.))
        .child(s.label.on(div()).text_color(t.faint).child(words))
        .when(none.is_none(), |d| d.child(button("put-sound", "Put it in").command("cameras.sound")))
        .into_any_element()
}

struct Tool {
    wall: Entity<Wall>,
    cuts: Entity<Cuts>,
    focus: FocusHandle,
    shown: bool,
    open: bool,
}

impl Tool {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.default_global::<Beats>();
        cx.observe_in(&app(cx), window, |t: &mut Self, state, window, cx| {
            // Opened again, by a key or from the menu: Tab goes on from the tool.
            let open = state.read(cx).frame.tool.as_deref() == Some("cameras");
            if open && !t.open {
                let focus = t.focus.clone();
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
            }
            t.open = open;
            let run = here(cx);
            if run.is_some() != t.shown {
                cx.notify();
            }
            // An undo can take the chosen part away. The right side and the keys then go on with the one at the playhead.
            let s = app(cx).read(cx);
            if let Some(run) = run.filter(|_| s.selection.clips.is_empty() && s.selection.media.is_empty()) {
                let part = run.near(s.playhead()).0.id;
                app(cx).update(cx, |s, cx| s.set_clips(vec![part], cx));
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self { wall: cx.new(Wall::new), cuts: cx.new(Cuts::new), focus, shown: false, open: true }
    }
}

impl Render for Tool {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = *Sizes::get(cx);
        self.shown = here(cx).is_some();
        let root = v()
            .id("cameras-tool")
            .size_full()
            .track_focus(&self.focus)
            .key_context(place::TOOL)
            .on_key_down(cx.listener(|t, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && on_control(window) {
                    cx.stop_propagation();
                    window.focus(&t.focus, cx);
                }
            }))
            .on_action(cx.listener(|t, a: &Do, _, cx| match a.0 {
                "timeline.zoom_in" => t.cuts.update(cx, |c, cx| c.zoom(1.5, cx)),
                "timeline.zoom_out" => t.cuts.update(cx, |c, cx| c.zoom(1. / 1.5, cx)),
                "timeline.fit" => t.cuts.update(cx, |c, cx| c.whole(cx)),
                _ => cx.propagate(),
            }));
        if !self.shown {
            let words = "The film has no camera clip. Choose two or more recordings of the same moment, in Footage or in the timeline.";
            let make = button("make", "Make a camera clip").off(why("cameras.make", cx)).on_click(|_, window, cx| commands::run("cameras.make", window, cx));
            return root.child(placeholder(words, Some(make.into_any_element()), cx));
        }
        let still = StyleRefinement::default().w_full().h(px({
            let (a, b, c) = crate::cuts::heights(&s);
            a + b + 4. + c
        }));
        root.px(s.margin)
            .pt(px(if s.small { 6. } else { 12. }))
            .pb(px(if s.small { 6. } else { 12. }))
            .gap(px(if s.small { 4. } else { 12. }))
            .child(div().flex_1().min_h_0().child(self.wall.clone()))
            .child(div().flex_none().w_full().child(gpui::AnyView::from(self.cuts.clone()).cached(still)))
    }
}
