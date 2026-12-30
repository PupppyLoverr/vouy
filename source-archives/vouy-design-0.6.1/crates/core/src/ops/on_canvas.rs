//! What handles on the canvas drag: gradients, shadows and the spaces of an auto layout.
//! Every change here is a preview. [`Editor::commit_live`] makes it one undo step.

use vds_doc::{Effect, Node, NodeId, Paint, PaintKind, Vec2};
use vds_engine::layout;

use super::check_layers;
use crate::editor::{EditError, EditResult, Editor, edit_each};

const MOST: f32 = 1e6;
const MOST_SPACE: f32 = 1e4;

fn finite(values: &[f32]) -> EditResult {
    match values.iter().all(|v| v.is_finite() && v.abs() <= MOST) {
        true => Ok(()),
        false => Err(EditError::invalid("That number is too large.")),
    }
}

/// The handles of a gradient: start, end and the point that gives its width.
pub fn gradient_handles(p: &Paint) -> Option<[Vec2; 3]> {
    match &p.kind {
        PaintKind::LinearGradient { handles, .. }
        | PaintKind::RadialGradient { handles, .. }
        | PaintKind::AngularGradient { handles, .. }
        | PaintKind::DiamondGradient { handles, .. } => Some(*handles),
        _ => None,
    }
}

impl Editor {
    /// Moves one end of the gradient of a fill. The width point turns and grows with the line.
    pub fn preview_gradient(&mut self, id: NodeId, fill: usize, start: Vec2, end: Vec2) -> EditResult {
        check_layers(&self.doc, &[id])?;
        finite(&[start.x, start.y, end.x, end.y])?;
        if (end.x - start.x).hypot(end.y - start.y) < 1e-3 {
            return Ok(());
        }
        self.preview(|doc, ed| {
            edit_each(doc, ed, &[id], &mut |n| {
                let Some(paint) = n.fills.get_mut(fill) else { return };
                let (PaintKind::LinearGradient { handles, .. }
                | PaintKind::RadialGradient { handles, .. }
                | PaintKind::AngularGradient { handles, .. }
                | PaintKind::DiamondGradient { handles, .. }) = &mut paint.kind
                else {
                    return;
                };
                *handles = turned(*handles, start, end);
            })
        });
        Ok(())
    }

    /// Changes where a drop or inner shadow falls and how soft it is.
    pub fn preview_shadow(&mut self, id: NodeId, effect: usize, offset: Vec2, radius: f32) -> EditResult {
        check_layers(&self.doc, &[id])?;
        finite(&[offset.x, offset.y, radius])?;
        self.preview(|doc, ed| {
            edit_each(doc, ed, &[id], &mut |n| {
                if let Some(Effect::DropShadow { offset: o, radius: r, .. } | Effect::InnerShadow { offset: o, radius: r, .. }) = n.effects.get_mut(effect) {
                    (*o, *r) = (offset, radius.max(0.));
                }
            })
        });
        Ok(())
    }

    /// Changes the padding (top, right, bottom, left) and the gap of an auto layout.
    pub fn preview_spacing(&mut self, id: NodeId, padding: [f32; 4], gap: f32) -> EditResult {
        check_layers(&self.doc, &[id])?;
        finite(&padding)?;
        finite(&[gap])?;
        let auto = self.doc.get(id).and_then(|n| n.kind.frame_props()).and_then(|f| f.auto_layout);
        let Some(old) = auto else { return Err(EditError::invalid("That layer has no auto layout.")) };
        let padding = padding.map(|p| p.clamp(0., MOST_SPACE));
        let gap = gap.clamp(-MOST_SPACE, MOST_SPACE);
        self.preview(|doc, ed| {
            edit_each(doc, ed, &[id], &mut |n: &mut Node| {
                const SIDES: [&str; 4] = ["paddingTop", "paddingRight", "paddingBottom", "paddingLeft"];
                for (i, side) in SIDES.iter().enumerate() {
                    if padding[i] != old.padding[i] {
                        n.variables.bindings.remove(*side);
                    }
                }
                if gap != old.item_spacing {
                    n.variables.bindings.remove("itemSpacing");
                }
                if let Some(l) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
                    (l.padding, l.item_spacing) = (padding, gap);
                }
            });
            layout::relayout_around(doc, ed, id);
        });
        Ok(())
    }
}

/// The new handles when the line from start to end changes: the third point keeps its place beside it.
fn turned([s, e, w]: [Vec2; 3], start: Vec2, end: Vec2) -> [Vec2; 3] {
    let (ax, ay) = (e.x - s.x, e.y - s.y);
    let long = ax * ax + ay * ay;
    if long < 1e-9 {
        return [start, end, Vec2::new(start.x - (end.y - start.y) / 2., start.y + (end.x - start.x) / 2.)];
    }
    let (dx, dy) = (w.x - s.x, w.y - s.y);
    let (along, across) = ((dx * ax + dy * ay) / long, (dy * ax - dx * ay) / long);
    let (bx, by) = (end.x - start.x, end.y - start.y);
    [start, end, Vec2::new(start.x + along * bx - across * by, start.y + along * by + across * bx)]
}

#[cfg(test)]
mod tests {
    use vds_doc::{AutoLayout, Color, GradientStop};

    use super::super::testing::{editor, rect};
    use super::*;
    use crate::doc::{Node, Rect};

    #[test]
    fn a_dragged_gradient_and_shadow_are_one_step() {
        let mut e = editor();
        let page = e.page();
        let id = rect(&mut e, page, 0., 0., 100., 80.);
        let stops = vec![GradientStop { pos: 0., color: Color::BLACK }, GradientStop { pos: 1., color: Color::WHITE }];
        let handles = [Vec2::new(0., 0.), Vec2::new(1., 0.), Vec2::new(0., 0.5)];
        e.edit_nodes(&[id], |n| {
            n.fills = vec![Paint { kind: PaintKind::LinearGradient { handles, stops: stops.clone() }, opacity: 1., visible: true, blend: Default::default() }];
            n.effects = vec![Effect::DropShadow { color: Color::BLACK, offset: Vec2::new(0., 4.), radius: 8., spread: 0., visible: true, show_behind: false }];
        })
        .unwrap();
        for i in 1..4 {
            e.preview_gradient(id, 0, Vec2::new(0., 0.), Vec2::new(0., i as f32)).unwrap();
        }
        e.commit_live();
        let now = gradient_handles(&e.node(id).unwrap().fills[0]).unwrap();
        assert!((now[2].x + 1.5).abs() < 1e-5 && now[2].y.abs() < 1e-5, "{now:?}");
        e.undo().unwrap();
        assert_eq!(gradient_handles(&e.node(id).unwrap().fills[0]).unwrap(), handles);
        for i in 1..4 {
            e.preview_shadow(id, 0, Vec2::new(i as f32, 2.), -1.).unwrap();
        }
        e.commit_live();
        assert!(matches!(e.node(id).unwrap().effects[0], Effect::DropShadow { offset, radius, .. } if offset == Vec2::new(3., 2.) && radius == 0.));
        e.undo().unwrap();
        assert!(matches!(e.node(id).unwrap().effects[0], Effect::DropShadow { radius, .. } if radius == 8.));
        assert!(e.preview_shadow(id, 0, Vec2::new(f32::NAN, 0.), 1.).is_err());
    }

    #[test]
    fn dragged_spaces_move_the_layers_and_undo_at_once() {
        let mut e = editor();
        let page = e.page();
        let frame = e.insert(Node::frame(NodeId(0), Rect::new(0., 0., 200., 100.)), page, None).unwrap();
        let a = rect(&mut e, frame, 0., 0., 20., 20.);
        let b = rect(&mut e, frame, 40., 0., 20., 20.);
        e.set_auto_layout(frame, Some(AutoLayout { item_spacing: 4., ..Default::default() })).unwrap();
        e.preview_spacing(frame, [10., 0., 0., 12.], 30.).unwrap();
        e.commit_live();
        let at = |e: &Editor, id| e.node(id).unwrap().transform.apply(Vec2::new(0., 0.));
        assert_eq!((at(&e, a), at(&e, b)), (Vec2::new(12., 10.), Vec2::new(62., 10.)));
        e.undo().unwrap();
        assert_ne!(at(&e, a), Vec2::new(12., 10.));
        assert!(e.preview_spacing(a, [0.; 4], 0.).is_err());
    }
}
