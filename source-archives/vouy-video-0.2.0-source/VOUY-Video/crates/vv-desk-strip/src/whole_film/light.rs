//! The part of the map that moves: the playhead, the chosen scene, what an AI holds, and where a scene would go.

use std::collections::HashSet;

use gpui::{App, Bounds, Pixels, Window};

use crate::draw::area;
use crate::map::Map;
use crate::paint::{ai_line, hand_box, tick, upright};
use crate::theme::{R_SEL, Theme};
use super::still::{WAVE, WAVE_HALF};

/// What the light layer draws over the map.
pub struct Light {
    pub map: Map,
    pub chosen: Option<usize>,
    /// The playhead, or nothing in a film that is empty.
    pub frame: Option<(usize, f32)>,
    /// Held by an AI: from, to, and whether it is paused.
    pub works: Vec<(i64, i64, bool)>,
    pub now: Vec<(i64, bool)>,
    /// Changed stretches, while the column asks for them.
    pub changes: Vec<(i64, i64)>,
    /// Where a dragged scene would go: row and place.
    pub drop: Option<(usize, f32)>,
}

impl Light {
    pub fn paint(&self, b: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let t = *Theme::get(cx);
        let m = &self.map;
        let (x0, y0) = (f32::from(b.left()), f32::from(b.top()));
        for (from, to, quiet) in &self.works {
            let parts = m.parts(*from, *to);
            let last = parts.len().saturating_sub(1);
            for (k, (line, x, w)) in parts.into_iter().enumerate() {
                let (x, y, w) = (x0 + x, y0 + m.lines[line].y - 5., (w - crate::map::BETWEEN).max(2.));
                ai_line(x, y, w, *quiet, &t, window);
                let color = if *quiet { t.ai_weak } else { t.ai_bg };
                for corner in [(k == 0).then_some(x), (k == last).then_some(x + w - 2.)].into_iter().flatten() {
                    tick(corner + 1., y, 2., 11., color, t.ai_edge, window);
                }
            }
        }
        let mut lined = HashSet::new();
        for (from, to) in &self.changes {
            for (line, x, w) in m.parts(*from, *to) {
                let y = y0 + m.lines[line].y;
                tick(x0 + x + w.min(2.) / 2., y + m.picture + m.foot * 0.7, 2., 6., t.ai_bg, if t.dark { gpui::transparent_black() } else { t.ai_edge }, window);
                let (first, last) = (m.cell_at(*from), m.cell_at((*to - 1).max(*from)));
                for i in first.into_iter().flat_map(|a| a..=last.unwrap_or(a)) {
                    if m.line_of(i) == line && lined.insert(i) {
                        let (x, w) = m.span(i);
                        ai_line(x0 + x, y - 5., w, false, &t, window);
                    }
                }
            }
        }
        if let Some(i) = self.chosen {
            let (x, w) = m.span(i);
            hand_box(area(x0 + x, y0 + m.lines[m.line_of(i)].y, w, m.picture), R_SEL, true, &t, window);
        }
        for (frame, quiet) in &self.now {
            if let Some((line, x)) = m.place(*frame) {
                upright(x0 + x, y0 + m.lines[line].y - 5., m.picture + 7., if *quiet { t.ai_weak } else { t.ai_bg }, t.ai_edge, window);
            }
        }
        if let Some((line, x)) = self.frame {
            let top = y0 + m.lines[line].y;
            // It leaves the number and the name of the scene free, and goes on over the wave.
            upright(x0 + x, top - 4., m.picture + 8., t.hand, t.edge, window);
            upright(x0 + x, top + m.picture + WAVE - 1., m.foot * WAVE_HALF * 2. + 2., t.hand, t.edge, window);
        }
        if let Some((line, x)) = self.drop {
            let x = x0 + x - crate::map::BETWEEN / 2.;
            upright(x, y0 + m.lines[line].y - 8., m.picture + 16., t.hand, t.edge, window);
        }
    }
}
