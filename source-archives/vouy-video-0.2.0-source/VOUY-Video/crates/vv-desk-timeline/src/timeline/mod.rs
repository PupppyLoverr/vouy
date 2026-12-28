//! The timeline (`docs/design.md`, section 5).
//!
//! - `stack`: which lanes there are and how high each is
//! - `shown`: what the lane of a folded group shows, and the words of titles
//! - `geometry`: frames to pixels, and what is under the pointer
//! - `tools`: what each tool does and the edits a drag makes
//! - `snaps`: what a drag catches on, and how firmly
//! - `step`: picture and sound in step, and what a ripple runs into
//! - `guests`: pictures and loudness of files that are not in the project yet
//! - `lanes`: the ruler and the clips, with everything the pointer does to them
//! - `paint`: how they look
//! - `heads`: the names of groups and tracks, and their levels
//! - `marks`: the playhead, notes and what an AI holds, over everything
//! - `swap`: another file in the place of a clip
//! - `saved`: the marked stretch as a file of the footage
//! - `naming`: a name that is typed where it stands
//! - `menus`: the right-click menus

mod geometry;
mod guests;
mod heads;
mod lanes;
mod marks;
mod menus;
mod naming;
mod paint;
mod saved;
mod shown;
mod snaps;
mod stack;
mod step;
mod swap;
mod tools;

use gpui::{
    AnyView, App, AppContext, Context, Entity, Global, IntoElement, Pixels, Point, Render, StyleRefinement, WeakEntity, Window, anchored, deferred, div,
    point, prelude::*, px,
};
use vv_core::Id;
use vv_core::model::TrackRole;

use crate::commands::command;
use crate::prefs;
use crate::registry::{PanelDef, Registry};
use crate::state::{app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{drag_tip, tip_box};
use heads::Heads;
use lanes::Lanes;
use marks::Marks;
pub use menus::edit_words;
use naming::{Naming, What};

pub fn register(r: &mut Registry) {
    crate::asks::timeline::answer(crate::asks::timeline::Answers {
        reveal_playhead,
        zoom,
        fit,
        fit_soon,
        fit_selection,
        show,
        scale_tracks,
        room,
        draw_time,
        edit_words,
        rename,
        pointed,
        hold_trim,
    });
    r.panel(PanelDef { id: "timeline", name: "Timeline", icon: "timeline", min: (520., 190.), bare: true, make: |_, cx| cx.new(Timeline::new).into() });
    let used = command("timeline.used_here", "Show the tracks used here", "Timeline", "filter", |_, cx| with(cx, |l, cx| l.show_used(cx)));
    r.command(used.needs(|cx| app(cx).read(cx).frame.groups.as_ref().is_some_and(|g| !g.is_empty()), "Open a group first"));
    let swap = command("clip.swap", "Swap the footage", "Clip", "replace", |_, cx| swap::run(cx));
    r.command(swap.needs_so(|cx| swap::why_not(cx).is_none(), |cx| swap::why_not(cx).unwrap_or_default()));
    let save = command("mark.to_footage", "Save the marked stretch to the footage", "Mark", "download", |_, cx| saved::run(cx));
    r.command(save.needs(|cx| app(cx).read(cx).marked().is_some(), "Mark In and Out first"));
}

/// The timeline that is on screen, for commands.
struct Current(WeakEntity<Timeline>, WeakEntity<Lanes>);

impl Global for Current {}

fn current(cx: &App) -> Option<Entity<Lanes>> {
    cx.try_global::<Current>()?.1.upgrade()
}

fn with(cx: &mut App, f: impl FnOnce(&mut Lanes, &mut Context<Lanes>)) {
    if let Some(l) = current(cx) {
        l.update(cx, f);
    }
}

/// Scrolls to the playhead when it is out of sight.
pub fn reveal_playhead(cx: &mut App) {
    let frame = transport(cx).read(cx).frame;
    with(cx, |l, cx| l.reveal(frame, false, cx));
}

pub fn zoom(cx: &mut App, factor: f64) {
    with(cx, |l, cx| l.zoom(factor, cx));
}

/// Shows the whole sequence.
pub fn fit(cx: &mut App) {
    with(cx, |l, cx| l.fit(cx));
}

/// Shows the whole sequence the next time the timeline is drawn. For a sequence that was just made or filled.
pub fn fit_soon(cx: &mut App) {
    with(cx, |l, cx| l.fit_soon(cx));
}

/// The height in which the timeline shows tracks, when it is on screen.
pub fn room(cx: &App) -> Option<f32> {
    Some(current(cx)?.read(cx).room())
}

/// Shows the selected clips, or the range between In and Out.
pub fn fit_selection(cx: &mut App) {
    let state = app(cx);
    let s = state.read(cx);
    let clips = s.selected_clips();
    let span = clips.iter().map(|(_, c)| c.start).min().zip(clips.iter().map(|(_, c)| c.end()).max()).or_else(|| s.marked());
    match span {
        Some((a, b)) => with(cx, |l, cx| l.show(a, b, cx)),
        None => fit(cx),
    }
}

/// Shows a stretch from edge to edge. The strip scrolls and zooms with it.
fn show(cx: &mut App, from: f64, to: f64) {
    with(cx, |l, cx| l.show_exactly(from, to, cx));
}

/// "Taller tracks" above 1 and "Lower tracks" below: one step for the group that holds the selection, else for the one
/// under the pointer, else for all that are open.
pub fn scale_tracks(cx: &mut App, factor: f32) {
    let chosen = {
        let s = app(cx).read(cx);
        let track = s.selected_clips().first().map(|(t, _)| t.id).or(s.selection.track);
        track.and_then(|id| s.sequence().track(id)).map(|t| t.group())
    };
    let Some(lanes) = current(cx) else { return };
    let roles: Vec<TrackRole> = match chosen.or_else(|| pointed(cx)) {
        Some(role) => vec![role],
        None => TrackRole::ORDER.into_iter().filter(|r| lanes.read(cx).is_open(*r)).collect(),
    };
    if !roles.iter().any(|r| lanes.read(cx).is_open(*r)) {
        return crate::ui::toast(crate::ui::Tone::Info, "The group is folded. Open it to change the height of its tracks.", cx);
    }
    app(cx).update(cx, |s, cx| {
        s.frame(cx, |f| {
            for role in roles {
                let step = stack::Tall::from_kept(f.heights.get(role.key()).copied().unwrap_or(0)).moved(factor > 1.);
                f.heights.insert(role.key().into(), step.kept());
            }
        })
    });
}

/// The milliseconds the clips took to draw last time.
pub fn draw_time(cx: &App) -> Option<f32> {
    Some(current(cx)?.read(cx).draw_time())
}

fn hold_trim(cx: &mut App, clip: Id, frames: i64) -> bool {
    current(cx).is_some_and(|l| l.update(cx, |l, cx| l.hold_trim(clip, frames, cx)))
}

/// The group the pointer is at.
fn pointed(cx: &App) -> Option<TrackRole> {
    current(cx)?.read(cx).pointed
}

/// Opens the name of the selected clip or track for typing where it stands. False when it cannot be seen there.
fn rename(window: &mut Window, cx: &mut App) -> bool {
    let s = app(cx).read(cx);
    let what = match (s.selection.clips.last(), s.selection.track) {
        (Some(clip), _) => What::Clip(*clip),
        (None, Some(track)) => What::Track(track),
        _ => return false,
    };
    name(what, window, cx)
}

fn name(what: What, window: &mut Window, cx: &mut App) -> bool {
    let Some(me) = cx.try_global::<Current>().and_then(|c| c.0.upgrade()) else { return false };
    me.update(cx, |s, cx| s.name(what, window, cx))
}

/// Opens the name of a track for typing.
fn name_track(id: Id, window: &mut Window, cx: &mut App) {
    if !name(What::Track(id), window, cx) {
        crate::files::rename_track(id, window, cx);
    }
}

struct Timeline {
    lanes: Entity<Lanes>,
    heads: Entity<Heads>,
    marks: Entity<Marks>,
    naming: Option<Naming>,
}

impl Timeline {
    fn new(cx: &mut Context<Self>) -> Self {
        let lanes = cx.new(Lanes::new);
        cx.set_global(Current(cx.weak_entity(), lanes.downgrade()));
        let mut last = transport(cx).read(cx).frame;
        cx.observe(&transport(cx), move |s, t, cx| {
            let (frame, playing) = (t.read(cx).frame, t.read(cx).playing);
            if frame == last {
                return;
            }
            last = frame;
            if !s.lanes.read(cx).is_dragging() && (!playing || prefs::get(cx).follow) {
                s.lanes.update(cx, |l, cx| l.reveal(frame, playing, cx));
            }
        })
        .detach();
        cx.observe(&lanes, |s, l, cx| {
            // What stands at the pointer or over a name is drawn here.
            if s.naming.is_some() || l.read(cx).says_something(cx) {
                cx.notify();
            }
        })
        .detach();
        Self { heads: cx.new(|cx| Heads::new(lanes.clone(), cx)), marks: cx.new(|cx| Marks::new(lanes.clone(), cx)), lanes, naming: None }
    }
}

/// A view that is drawn again only when it asks for it.
fn still(view: impl Into<AnyView>) -> impl IntoElement {
    view.into().cached(StyleRefinement::default().size_full())
}

/// Words beside the pointer, over everything and never out of the window. `at` counts from the corner of the window.
fn beside(tip: impl IntoElement, at: Point<Pixels>, cx: &App) -> impl IntoElement {
    let off = point(px(12.), -Sizes::get(cx).h_tip / 2.);
    deferred(anchored().position(at + off).snap_to_window_with_margin(px(8.)).child(tip)).with_priority(2)
}

impl Render for Timeline {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let l = self.lanes.read(cx);
        let at_pointer = l.words_at_pointer(cx);
        let rest = l.tip.clone();
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(t.bg)
            .child(div().absolute().top_0().bottom_0().left(z.margin).w(z.w_head).child(still(self.heads.clone())))
            .child(div().absolute().top_0().bottom_0().left(z.margin + z.w_head).right(z.margin).child(still(self.lanes.clone())))
            .child(div().absolute().inset_0().child(self.marks.clone()))
            .children(self.field(cx))
            .children(at_pointer.map(|(words, at)| {
                // Only figures stand in the type of figures.
                let figures = words.contains(|c: char| c.is_ascii_digit());
                beside(if figures { drag_tip(words, Point::default(), cx).relative().left_0().top_0() } else { tip_box(words, None, None, cx) }, at, cx)
            }))
            .children(rest.map(|(name, long, at)| {
                // A tip writes its first line on one line only, so a sentence goes under the length.
                let whole = name.chars().count() < 40;
                beside(if whole { tip_box(name, Some(long), None, cx) } else { tip_box(long, None, Some(name), cx) }, at, cx)
            }))
    }
}
