//! Drawing the ruler, the lanes and the clips. Only what can be seen is drawn, straight onto the canvas, so a film may
//! have thousands of clips.
//!
//! - `pen`: words, rectangles and outlines
//! - `ruler`: times, In and Out, markers
//! - `clips`: a clip by its kind
//! - `waves`: the loudness of sound

mod clips;
pub mod pen;
pub mod ruler;
mod waves;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Window, fill, point, px};
use vv_core::Id;
use vv_core::edit::Edge;
use vv_core::model::TrackRole;
use vv_engine::Session;

use super::guests::Guests;
use super::geometry::{View, first_after, is_large_picture, transition_area, transitions};
use super::shown::Film;
use super::stack::{Lane, Row, Stack};
use crate::ai_state::Planned;
use crate::pictures::Thumbs;
use crate::state::{Coming, Selection};
use crate::theme::{ClipLook, R_CLIP, Sizes, Theme};
use pen::{Area, area, corners, outlined, quad, selected, write_in};
pub use clips::name_of;
pub use waves::Waves;

/// What the lanes show of the AIs in the film.
#[derive(Default)]
pub struct Ai {
    /// Clips they made or changed.
    pub made: HashSet<Id>,
    /// Clips they work on at this moment.
    pub edited: HashSet<Id>,
    pub planned: Vec<Planned>,
}

/// Everything one frame of the timeline shows.
pub struct Scene {
    pub t: Theme,
    pub z: Sizes,
    pub look: ClipLook,
    pub session: Arc<Session>,
    pub film: Rc<Film>,
    pub stack: Rc<Stack>,
    pub view: View,
    pub selection: Selection,
    /// The selected clips, to ask for each clip that is drawn.
    pub chosen: HashSet<Id>,
    pub thumbnails: bool,
    pub waveforms: bool,
    /// The clip under the pointer.
    pub over: Option<Id>,
    /// What is being fetched or composed, to show where it will land.
    pub coming: Vec<Coming>,
    pub ai: Ai,
    /// Fills up with the clips whose name could not be written whole. Their tip says it.
    pub cut: RefCell<HashSet<Id>>,
    /// Those whose name stands whole somewhere: a folded group can show a clip in several parts.
    pub whole: RefCell<HashSet<Id>>,
    /// Clips in the hand.
    pub lifted: HashSet<Id>,
    /// The end of a clip that is selected.
    pub end: Option<(Id, Edge)>,
}

/// Where the pictures and the loudness of files come from.
pub struct Store<'a> {
    pub thumbs: &'a mut Thumbs,
    pub waves: &'a mut Waves,
    pub guests: &'a Guests,
}

impl Scene {
    /// Where a lane is in the window. `None` out of sight.
    fn place(&self, l: &Lane, b: Area) -> Option<Area> {
        let y = l.top - self.view.y;
        (y < self.view.height && y + l.height > 0.).then(|| area(b.left().into(), f32::from(b.top()) + y, self.view.width, l.height))
    }

    fn across(&self, from: i64, to: i64) -> (f32, f32) {
        (self.view.at(from as f64).max(-8.), self.view.at(to as f64).min(self.view.width + 8.))
    }
}

/// All lanes with their clips. `b` is the part of the window below the ruler.
pub fn lanes(sc: &Scene, b: Area, store: &mut Store, window: &mut Window, cx: &mut App) {
    let t = &sc.t;
    let seen: Vec<(&Lane, Area)> = sc.stack.lanes.iter().filter_map(|l| Some((l, sc.place(l, b)?))).collect();
    let is_lane = |l: &Lane| !matches!(l.row, Row::Head { .. } | Row::More { .. });
    window.paint_layer(|window| {
        for (l, place) in seen.iter().filter(|(l, _)| is_lane(l)) {
            let on = l.row.track().is_some() && sc.selection.track == l.row.track();
            quad(*place, if on { t.raise } else { t.lane }, window);
        }
        borders(sc, b, window);
        gap(sc, b, window);
    });
    // All clips share one place in the order of drawing: each shape for itself would cost far more than it takes to
    // draw. Within it come first the areas, then words, then pictures. What lies over a picture comes after.
    let over: Vec<clips::Over> = window.paint_layer(|window| seen.iter().map(|(l, place)| clips::lane(sc, l, *place, store, window, cx)).collect());
    window.paint_layer(|window| {
        for ((l, place), o) in seen.iter().zip(over) {
            clips::over(sc, l, *place, o, window);
        }
    });
    expected(sc, b, window, cx);
    heads(sc, b, window);
}

/// The lines between two scenes, from the ruler to the end of the lanes. They lie under the clips.
fn borders(sc: &Scene, b: Area, window: &mut Window) {
    for s in &sc.film.sequence.scenes {
        let x = sc.view.at(s.start as f64).round();
        if s.start > 0 && x >= 0. && x < sc.view.width {
            quad(area(f32::from(b.left()) + x, b.top().into(), 1., b.size.height.into()), sc.t.line2, window);
        }
    }
}

/// The free place that was clicked, up to the clips on both sides.
fn gap(sc: &Scene, b: Area, window: &mut Window) {
    let Some((track, frame)) = sc.selection.gap else { return };
    let (Some(l), Some(tr)) = (sc.stack.of_track(track, &sc.film.groups), sc.film.track(track)) else { return };
    let i = first_after(tr, frame);
    let from = i.checked_sub(1).map_or(0, |i| tr.clips[i].end());
    if let (Some(c), Some(p)) = (tr.clips.get(i), sc.place(l, b)) {
        let (xa, xb) = sc.across(from, c.start);
        let p = area(f32::from(p.left()) + xa, p.top().into(), xb - xa, l.height);
        quad(p, sc.t.raise, window);
        outlined(p, R_CLIP, sc.t.hand, window);
    }
}

/// Clips that are not there yet, as outlines: what is fetched or composed, and what an AI plans.
fn expected(sc: &Scene, b: Area, window: &mut Window, cx: &mut App) {
    let role = |sound| if sound { TrackRole::Sound } else { TrackRole::Picture };
    let coming = sc.coming.iter().map(|c| {
        let sound = c.kind == vv_core::model::TrackKind::Audio;
        let lane = c.track.and_then(|id| sc.stack.of_track(id, &sc.film.groups)).or_else(|| {
            // What gets a track of its own is shown at the head of its group.
            sc.stack.lanes.iter().find(|l| l.row.role() == role(sound))
        });
        (lane, c.start, c.frames, c.label.as_str())
    });
    let planned = sc.ai.planned.iter().map(|p| (sc.stack.of_track(p.track, &sc.film.groups), p.start, p.duration, p.name.as_str()));
    for (lane, start, frames, name) in coming.chain(planned) {
        let Some((l, p)) = lane.and_then(|l| Some((l, sc.place(l, b)?))) else { continue };
        let (xa, xb) = sc.across(start, start + frames);
        if xb - xa < 2. {
            continue;
        }
        let p = area(f32::from(p.left()) + xa, p.top().into(), xb - xa - 1., l.height);
        window.paint_quad(fill(p, sc.t.bg).corner_radii(R_CLIP));
        outlined(p, R_CLIP, sc.t.line2, window);
        let x = f32::from(p.left()) + (-xa).max(0.) + 8.;
        let room = f32::from(p.right()) - 8. - x;
        let foot = f32::from(sc.z.h_t_name);
        let (top, tall) = if super::geometry::is_large_picture(l) { (l.height - foot, foot) } else { (0., l.height) };
        if top > 0. {
            quad(area(p.left().into(), f32::from(p.top()) + top, p.size.width.into(), 1.), sc.t.line2, window);
        }
        if xb - xa >= 24. {
            write_in(name.to_string(), sc.z.label, sc.t.faint, (x, f32::from(p.top()) + top + (tall - 16.) / 2.), room, 16., window, cx);
        }
    }
}

/// The head lines of open groups. Each stays under the ruler while its tracks pass, so it covers them.
fn heads(sc: &Scene, b: Area, window: &mut Window) {
    for (_, y, tall) in sc.stack.heads(sc.view.y) {
        if y + tall > 0. && y < sc.view.height {
            quad(area(b.left().into(), f32::from(b.top()) + y, sc.view.width, tall), sc.t.bg, window);
        }
    }
}

/// Whether a transition has a clip on one side only: true when that clip starts with it.
fn one_sided(sc: &Scene, track: Id, id: Id) -> Option<bool> {
    let x = sc.film.track(track)?.transitions.iter().find(|x| x.id == id)?;
    match (x.left, x.right) {
        (None, Some(_)) => Some(true),
        (Some(_), None) => Some(false),
        _ => None,
    }
}

/// The transitions of a lane, over its clips.
fn cuts(sc: &Scene, l: &Lane, place: Area, window: &mut Window) {
    let (from, to) = sc.view.range();
    let (left, y): (f32, f32) = (place.left().into(), place.top().into());
    let (top, tall) = transition_area(l.height);
    for (id, a, z, track) in transitions(&sc.film, l.row, from, to) {
        let (xa, xb) = (sc.view.at(a as f64).round(), sc.view.at(z as f64).round());
        if xb - xa < 3. {
            continue;
        }
        if let Some(starts) = one_sided(sc, track, id) {
            // A fade: the clip comes out of the dark, or goes into it.
            let tall = if is_large_picture(l) { l.height - f32::from(sc.z.h_t_name) } else { l.height };
            let b = area(left + xa, y, xb - xa, tall);
            let dark = gpui::black().opacity(0.85);
            let turn = if starts { 270. } else { 90. };
            window.paint_quad(fill(b, gpui::linear_gradient(turn, gpui::linear_color_stop(dark.opacity(0.), 0.), gpui::linear_color_stop(dark, 1.))).corner_radii(R_CLIP));
            if sc.selection.transition == Some(id) {
                selected(b, &sc.t, window);
            }
            continue;
        }
        let b = area(left + xa, y + top, xb - xa, tall);
        window.paint_quad(fill(b, sc.t.blk).corner_radii(R_CLIP));
        outlined(b, R_CLIP, sc.t.line2, window);
        if xb - xa > 12. {
            // One picture goes and the other comes.
            crate::draw::line(&[point(b.left() + px(4.), b.bottom() - px(4.)), point(b.right() - px(4.), b.top() + px(4.))], 1., sc.t.faint, window);
        }
        if sc.selection.transition == Some(id) {
            selected(b, &sc.t, window);
        }
    }
}

/// The left edge that tells the kind of a clip, 2 px wide and round like the clip.
fn kind_edge(b: Area, top: gpui::Pixels, color: gpui::Hsla, window: &mut Window) {
    let radii = corners(top, R_CLIP);
    let edges = gpui::Edges { left: px(2.), ..Default::default() };
    window.paint_quad(gpui::quad(b, radii, gpui::transparent_black(), edges, color, gpui::BorderStyle::Solid));
}
