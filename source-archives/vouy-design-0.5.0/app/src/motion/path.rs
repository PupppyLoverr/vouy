//! The way of the selected layer on the canvas, with a point for each keyframe.

use gpui::{PathBuilder, Pixels, Point, Window, fill, point, px};
use vouy_design_core::doc::motion::{AnimProperty, evaluate_node};
use vouy_design_core::doc::{Node, Vec2};

use crate::modes::Mode;
use crate::theme::MARK;
use crate::workspace::Workspace;

const STEPS: usize = 96;

/// The middle of the layer at a moment, in the space of its parent.
fn middle(n: &Node, ms: f32) -> Vec2 {
    let mut out = n.clone();
    evaluate_node(n, ms).apply_to(n, &mut out);
    out.transform.apply(Vec2::new(out.size.x / 2., out.size.y / 2.))
}

/// A keyframe and where the middle of the layer is then.
type Stop = (u32, Vec2);

/// The way from the first key to the last one, and the keys.
fn way(n: &Node) -> Option<(Vec<Vec2>, Vec<Stop>)> {
    let track = n.motion.track(AnimProperty::Position).filter(|t| t.visible && t.keys.len() > 1)?;
    let (from, to) = (track.keys.first()?.time_ms as f32, track.keys.last()?.time_ms as f32);
    let line = (0..=STEPS).map(|i| middle(n, from + (to - from) * i as f32 / STEPS as f32)).collect();
    Some((line, track.keys.iter().map(|k| (k.time_ms, middle(n, k.time_ms as f32))).collect()))
}

impl Workspace {
    pub fn paint_way(&self, window: &mut Window) {
        let [id] = self.ed.selection() else { return };
        if self.mode != Mode::Animate || self.text.is_some() || self.crop.is_some() || self.precise.points.is_some() {
            return;
        }
        let Some(n) = self.ed.doc.get(*id) else { return };
        let Some((line, keys)) = way(n) else { return };
        let up = n.parent.map(|p| self.ed.doc.world_transform(p)).unwrap_or_default();
        let place = |p: Vec2| -> Point<Pixels> {
            let p = self.view.to_screen(up.apply(p));
            self.area.origin + point(px(p.x), px(p.y))
        };
        let mut path = PathBuilder::stroke(px(1.5));
        path.move_to(place(line[0]));
        line[1..].iter().for_each(|p| path.line_to(place(*p)));
        if let Ok(path) = path.build() {
            window.paint_path(path, MARK.opacity(0.75));
        }
        for (t, p) in keys {
            let here = self.motion.at.is_some_and(|at| (at - t as f32).abs() < 1.);
            let side = if here { 10. } else { 7. };
            let ink = if here { MARK } else { gpui::white() };
            window.paint_quad(fill(crate::canvas::square(place(p), side), ink).corner_radii(px(side / 2.)).border_widths(px(1.5)).border_color(MARK));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vouy_design_core::Editor;
    use vouy_design_core::doc::motion::AnimValue;
    use vouy_design_core::doc::{NodeId, Rect};

    #[test]
    fn the_way_goes_through_the_middle_of_the_layer_at_its_keys() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = e.insert(Node::rectangle(NodeId(0), Rect::new(0., 0., 40., 20.)), page, None).unwrap();
        e.set_key(id, AnimProperty::Position, 0, None, None).unwrap();
        assert!(way(e.doc.get(id).unwrap()).is_none(), "one key goes nowhere");
        e.set_key(id, AnimProperty::Position, 500, Some(AnimValue::Vec2(Vec2::new(100., 50.))), None).unwrap();
        let (line, keys) = way(e.doc.get(id).unwrap()).unwrap();
        assert_eq!(keys, [(0, Vec2::new(20., 10.)), (500, Vec2::new(120., 60.))]);
        assert_eq!((line[0], line[STEPS]), (keys[0].1, keys[1].1));
    }
}
