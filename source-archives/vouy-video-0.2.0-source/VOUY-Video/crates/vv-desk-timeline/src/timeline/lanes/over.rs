//! Drawing the lanes, and over them what a drag shows: the snap line, a box, the place where something will land.

use std::cell::RefCell;
use std::time::Instant;

use gpui::{App, Bounds, ContentMask, Context, Hsla, Modifiers, Pixels, Window, fill, outline, point, px};
use vv_core::edit::Edge;
use vv_core::editor::InTheWay;

use super::Lanes;
use super::drag::Doing;
use crate::ai_state;
use crate::prefs;
use crate::state::app;
use crate::theme::{BW_SEL, R_CLIP, Sizes, Theme};
use crate::timeline::geometry::Hit;
use crate::timeline::paint::pen::{Area, area, quad, width, write, write_in};
use crate::timeline::paint::{self, Ai, Scene, Store};
use crate::timeline::stack::Lane;
use crate::timeline::tools::Act;

impl Lanes {
    pub(super) fn paint(&mut self, b: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let started = Instant::now();
        let ai = ai_state::current(cx);
        let state = app(cx);
        let state = state.read(cx);
        let p = prefs::get(cx);
        let over = match &self.over {
            Some((Hit::Clip { clip, .. }, _)) if self.drag.is_none() => Some(*clip),
            _ => None,
        };
        // What the hand has in the film: the clips of a move, and the ones that are not in it yet.
        let lifted = match (&self.hold, &self.drag) {
            (Some(h), _) => h.drawn.iter().flat_map(|d| d.1.iter().copied()).collect(),
            (None, Some(d)) if d.moved && matches!(d.doing, Doing::Act(Act::Move { .. })) => d.ids.iter().copied().collect(),
            _ => Default::default(),
        };
        let scene = Scene {
            t: *Theme::get(cx),
            z: *Sizes::get(cx),
            look: p.clips,
            session: state.session.clone(),
            film: self.film.clone(),
            stack: self.stack.clone(),
            view: self.view,
            chosen: state.selection.clips.iter().copied().collect(),
            selection: state.selection.clone(),
            thumbnails: p.thumbnails,
            waveforms: p.waveforms,
            over,
            coming: state.coming.all().cloned().collect(),
            ai: Ai {
                made: ai.agents.iter().flat_map(|a| a.made.iter().copied()).collect(),
                edited: ai.agents.iter().filter_map(|a| a.now.as_ref()?.clip).collect(),
                planned: ai.agents.iter().flat_map(|a| a.planned.iter().cloned()).collect(),
            },
            cut: RefCell::default(),
            whole: RefCell::default(),
            lifted,
            end: crate::trimming::end(cx),
        };
        let below = Bounds::from_corners(point(b.left(), b.top() + scene.z.h_ruler), b.bottom_right());
        // The head of the playhead and the labels at 0:00 reach a little out of the lanes, the clips do not.
        self.thumbs.begin();
        window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
            paint::ruler::ruler(&scene, b, window, cx);
            window.with_content_mask(Some(ContentMask { bounds: below }), |window| {
                paint::lanes(&scene, below, &mut Store { thumbs: &mut self.thumbs, waves: &mut self.waves, guests: &self.guests }, window, cx);
                self.paint_over(&scene, below, window, cx);
            });
        });
        self.thumbs.end(cx);
        self.short = scene.cut.take();
        scene.whole.take().iter().for_each(|id| _ = self.short.remove(id));
        if self.thumbs.waiting {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        self.painted = started.elapsed().as_secs_f32() * 1000.;
    }

    fn paint_over(&self, sc: &Scene, b: Area, window: &mut Window, cx: &mut App) {
        let (t, v) = (&sc.t, &self.view);
        let (left, top): (f32, f32) = (b.left().into(), b.top().into());
        let line = |frame: i64, color: Hsla, window: &mut Window| {
            quad(area((left + v.at(frame as f64)).round(), top, 1., b.size.height.into()), color, window);
        };
        if let Some(d) = &self.drag {
            if d.moved && matches!(d.doing, Doing::Act(Act::Box | Act::Zoom)) {
                let (x, y) = self.local(d.at);
                let (x0, y0) = (v.at(d.from.0), d.from.1 - v.y);
                let place = area(left + x0.min(x), top + y0.min(y), (x - x0).abs(), (y - y0).abs());
                window.paint_quad(fill(place, t.hand.opacity(0.1)).corner_radii(R_CLIP));
                window.paint_quad(outline(place, t.hand, gpui::BorderStyle::Solid).corner_radii(R_CLIP).border_widths(px(1.)));
            }
            self.paint_old_end(sc, d, (left, top), window);
            if let Some(w) = &d.way {
                self.paint_way(sc, w, (left, top), window);
            }
        }
        if let Some(c) = self.drag.as_ref().and_then(|d| d.snap).or_else(|| self.hold.as_ref().and_then(|h| h.caught)) {
            line(c.at, t.hand, window);
            if let Some(word) = c.kind.word() {
                let at = (left + v.at(c.at as f64)).round() + 4.;
                let tab = area(at - 2., top + 2., width(word, sc.z.label, window) + 8., 16.);
                window.paint_quad(fill(tab, t.blk).corner_radii(R_CLIP));
                write(word, sc.z.label, t.text, (at + 2., top + 2.), 16., window, cx);
            }
        }
        self.paint_landing(sc, b, &line, window, cx);
        if self.drag.is_none()
            && let (Some(p), Some((_, Act::Cut))) = (self.pointer, &self.over)
        {
            line(self.cut_frame(p, Modifiers::default(), cx).0, t.hand, window);
        }
    }

    /// Where a clip that gets longer ended before.
    fn paint_old_end(&self, sc: &Scene, d: &super::drag::Drag, (left, top): (f32, f32), window: &mut Window) {
        let (id, edge) = match d.doing {
            Doing::Act(Act::Trim { clip, edge, .. }) => (clip, edge),
            Doing::Act(Act::Roll { left }) => (left, Edge::End),
            _ => return,
        };
        let (Some((_, was)), Some((_, is))) = (d.base.find_clip(id), self.film.sequence.find_clip(id)) else { return };
        let more = is.duration - was.duration;
        let Some(lane) = self.lane_of_clip(id).filter(|_| d.moved && more > 0) else { return };
        let x = (left + self.view.at((if edge == Edge::End { is.end() - more } else { is.start + more }) as f64)).round();
        let tall = lane.height - f32::from(sc.z.h_t_name) * f32::from(u8::from(crate::timeline::geometry::is_large_picture(&lane)));
        let mut y = 2.;
        while y < tall - 3. {
            quad(area(x, top + lane.top - self.view.y + y, 1., 3.), sc.t.hand, window);
            y += 5.;
        }
    }

    /// The clip that stops the trim, with a line from the one that would run into it.
    fn paint_way(&self, sc: &Scene, w: &InTheWay, (left, top): (f32, f32), window: &mut Window) {
        let (t, v, s) = (&sc.t, &self.view, &self.film.sequence);
        let place = |id| {
            let (_, c) = s.find_clip(id)?;
            Some((self.lane_of_clip(id)?, c.start, c.end()))
        };
        let Some((from, start, _)) = place(w.stuck) else { return };
        let x = (left + v.at(start as f64)).round();
        let middle = |l: &Lane| top + l.top - v.y + l.height / 2.;
        let mut dot = |y: f32| window.paint_quad(fill(area(x - 3.5, y - 3.5, 7., 7.), t.peak).corner_radii(px(3.5)));
        dot(middle(&from));
        let Some((to, a, b)) = w.clip.and_then(place) else { return };
        dot(middle(&to));
        let (y0, y1) = (middle(&from).min(middle(&to)), middle(&from).max(middle(&to)));
        quad(area(x - 0.5, y0, 1., y1 - y0), t.peak, window);
        let (xa, xb) = (v.at(a as f64).max(-8.), v.at(b as f64).min(v.width + 8.));
        let ring = area(left + xa, top + to.top - v.y, (xb - xa).max(3.), to.height);
        window.paint_quad(outline(ring, t.peak, gpui::BorderStyle::Solid).corner_radii(R_CLIP).border_widths(BW_SEL));
    }

    /// Where something from another part of the window will land, as an outline.
    fn paint_landing(&self, sc: &Scene, b: Area, line: &dyn Fn(i64, Hsla, &mut Window), window: &mut Window, cx: &mut App) {
        let Some(l) = &self.landing else { return };
        let (t, v) = (&sc.t, &self.view);
        let (left, top): (f32, f32) = (b.left().into(), b.top().into());
        let place = |xa: f32, xb: f32, y: f32, tall: f32, window: &mut Window| {
            let b = area(left + xa, top + y - v.y, (xb - xa).max(3.), tall);
            window.paint_quad(fill(b, t.hand.opacity(0.12)).corner_radii(R_CLIP));
            window.paint_quad(outline(b, t.hand, gpui::BorderStyle::Solid).corner_radii(R_CLIP).border_widths(BW_SEL));
        };
        if let Some((_, c)) = l.clip.and_then(|id| self.film.sequence.find_clip(id)) {
            let Some(lane) = self.lane_of_clip(c.id) else { return };
            let (mut a, mut z) = (v.at(c.start as f64), v.at(c.end() as f64));
            if l.frame > 0 || l.insert {
                // A transition lands on one end of the clip.
                let w = (z - a).min(28.);
                if l.insert { a = z - w } else { z = a + w }
            }
            return place(a, z, lane.top, lane.height, window);
        }
        if self.hold.as_ref().is_some_and(|h| h.drawn.is_some()) {
            // The clip itself stands there.
            if l.insert {
                line(l.frame, t.hand, window);
            }
            return;
        }
        let lane = match l.track {
            Some(track) => self.stack.of_track(track, &self.film.groups),
            // Something that gets a track of its own is shown at the head of its group.
            None => l.role.and_then(|r| self.stack.lanes.iter().find(|l| l.row.role() == r)),
        };
        let (xa, xb) = (v.at(l.frame as f64), v.at((l.frame + l.frames) as f64));
        if let Some(lane) = lane {
            if self.film.sequence.duration() == 0 {
                // The lanes of an empty film are targets as a whole.
                place(0., v.width, lane.top, lane.height, window);
            }
            if let Some(name) = &l.block {
                let b = area(left + xa, top + lane.top - v.y, (xb - xa).max(3.), lane.height);
                window.paint_quad(fill(b, t.raise).corner_radii(R_CLIP));
                window.paint_quad(outline(b, t.hand, gpui::BorderStyle::Solid).corner_radii(R_CLIP).border_widths(BW_SEL));
                write_in(name.clone(), sc.z.label, t.text, (f32::from(b.left()) + 8., f32::from(b.top()) + (lane.height - 16.) / 2.), xb - xa - 16., 16., window, cx);
            } else {
                place(xa, xb, lane.top, lane.height, window);
            }
        }
        if l.insert || lane.is_none() {
            line(l.frame, t.hand, window);
        }
    }

    /// What stands beside the pointer while something is dragged, and before a click with the trim tool.
    pub fn words_at_pointer(&self, cx: &App) -> Option<(String, gpui::Point<Pixels>)> {
        if let Some(d) = &self.drag {
            let says: Vec<&str> = d.says.iter().map(|s| s.0.as_str()).collect();
            return (d.moved && !says.is_empty()).then(|| (says.join(". "), d.at));
        }
        if let Some(l) = &self.landing {
            // Below the name of what is dragged, where that is at the pointer.
            let alone = l.clip.is_none() && self.hold.as_ref().is_some_and(|h| h.drawn.is_some());
            return (!l.says.is_empty()).then(|| Some((l.says.clone(), self.pointer? + point(px(0.), px(if alone { 0. } else { 56. }))))).flatten();
        }
        if app(cx).read(cx).tool == crate::state::Tool::Trim
            && let (Some(p), Some((Hit::Clip { .. }, act))) = (self.pointer, &self.over)
        {
            return act.sign().map(|s| (s.0.to_string(), p));
        }
        None
    }
}

impl Lanes {
    /// Whether something is said at the pointer, or was a moment ago.
    pub fn says_something(&self, cx: &App) -> bool {
        let now = self.tip.is_some() || self.words_at_pointer(cx).is_some();
        self.said.replace(now) || now
    }
}
