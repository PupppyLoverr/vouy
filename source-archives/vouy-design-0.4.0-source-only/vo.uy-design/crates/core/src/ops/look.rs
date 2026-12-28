//! Corners, strokes and the numbers behind ellipses, polygons and stars.

use vds_doc::{ArcData, Node, NodeId, NodeKind, StrokeAlign, StrokeCap, StrokeEnd, StrokeJoin};

use super::*;
use crate::editor::{EditError, EditResult, Editor, edit_each};

const MAX_LENGTH: f32 = 1e6;
const MAX_DASHES: usize = 32;
/// Most points of a polygon or star that the tools offer.
pub const MAX_SHAPE_POINTS: u32 = 60;

const RADII: [&str; 4] = ["topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"];
const SIDES: [&str; 4] = ["strokeTopWeight", "strokeRightWeight", "strokeBottomWeight", "strokeLeftWeight"];

/// One change of a shape or its stroke, for [`Editor::set_look`].
#[derive(Clone, Debug, PartialEq)]
pub enum LookChange {
    /// The same radius on all corners.
    Radius(f32),
    /// The radius of one corner: 0 top left, 1 top right, 2 bottom right, 3 bottom left.
    Corner(usize, f32),
    /// From 0, a circular corner, to 1.
    Smoothing(f32),
    /// The same width on all sides.
    StrokeWeight(f32),
    /// The width of one side: 0 top, 1 right, 2 bottom, 3 left.
    SideWeight(usize, f32),
    StrokeAlign(StrokeAlign),
    StrokeCap(StrokeCap),
    StrokeJoin(StrokeJoin),
    /// Lengths of dashes and gaps in turn. Empty is a solid line.
    Dashes(Vec<f32>),
    StartMark(StrokeEnd),
    EndMark(StrokeEnd),
    SwapMarks,
    /// Angles in radians, clockwise from the right. The inner radius is a share of the outer one.
    Arc(ArcData),
    /// The inner radius of a star as a share of the outer one, from 0 to 1.
    StarRatio(f32),
    /// Sides of a polygon or points of a star.
    PointCount(u32),
}

impl LookChange {
    /// Whether the change means something for the layer.
    pub fn fits(&self, n: &Node) -> bool {
        let is_box = matches!(n.kind, NodeKind::Rectangle | NodeKind::Section) || n.kind.frame_props().is_some();
        let has_points = matches!(n.kind, NodeKind::Polygon { .. } | NodeKind::Star { .. });
        let drawn = !matches!(n.kind, NodeKind::Page { .. } | NodeKind::Group | NodeKind::Unknown { .. }) && !n.kind.is_board_item();
        match self {
            Self::Radius(_) => is_box || has_points,
            Self::Corner(..) | Self::Smoothing(_) | Self::SideWeight(..) => is_box,
            Self::StrokeWeight(_) | Self::StrokeAlign(_) | Self::StrokeCap(_) | Self::StrokeJoin(_) | Self::Dashes(_) => drawn,
            Self::StartMark(_) | Self::EndMark(_) | Self::SwapMarks => matches!(n.kind, NodeKind::Line | NodeKind::Vector { .. }),
            Self::Arc(_) => matches!(n.kind, NodeKind::Ellipse(_)),
            Self::StarRatio(_) => matches!(n.kind, NodeKind::Star { .. }),
            Self::PointCount(_) => has_points,
        }
    }

    fn check(&self) -> EditResult {
        let length = |v: &f32| (0. ..=MAX_LENGTH).contains(v);
        let share = |v: &f32| (0. ..=1.).contains(v);
        let sound = match self {
            Self::Radius(v) | Self::StrokeWeight(v) => length(v),
            Self::Corner(i, v) | Self::SideWeight(i, v) => *i < 4 && length(v),
            Self::Smoothing(v) | Self::StarRatio(v) => share(v),
            Self::Dashes(d) => d.len() <= MAX_DASHES && d.iter().all(length) && (d.is_empty() || d.iter().any(|v| *v > 0.)),
            Self::Arc(a) => share(&a.inner_radius) && a.start.abs() <= 100. && a.end.abs() <= 100.,
            Self::PointCount(n) => (3..=MAX_SHAPE_POINTS).contains(n),
            _ => true,
        };
        if sound { Ok(()) } else { Err(EditError::invalid("That value is out of range.")) }
    }

    /// Changes one layer that is already being edited. Layers it does not fit stay as they are.
    pub fn apply(&self, n: &mut Node) {
        if !self.fits(n) {
            return;
        }
        let bound: &[&str] = match self {
            Self::Radius(_) => &RADII,
            Self::Corner(i, _) => &RADII[*i..=*i],
            Self::StrokeWeight(_) => &["strokeWeight", SIDES[0], SIDES[1], SIDES[2], SIDES[3]],
            Self::SideWeight(i, _) => &SIDES[*i..=*i],
            _ => &[],
        };
        bound.iter().for_each(|k| drop(n.variables.bindings.remove(*k)));
        match self {
            Self::Radius(v) => n.corner_radii = [*v; 4],
            Self::Corner(i, v) => n.corner_radii[*i] = *v,
            Self::Smoothing(v) => n.corner_smoothing = *v,
            Self::StrokeWeight(v) => (n.stroke.weight, n.stroke.side_weights) = (*v, None),
            Self::SideWeight(i, v) => {
                let mut sides = n.stroke.side_weights.unwrap_or([n.stroke.weight; 4]);
                sides[*i] = *v;
                let same = sides.iter().all(|s| *s == sides[0]);
                (n.stroke.weight, n.stroke.side_weights) = if same { (sides[0], None) } else { (n.stroke.weight, Some(sides)) };
            }
            Self::StrokeAlign(v) => n.stroke.align = *v,
            Self::StrokeCap(v) => n.stroke.cap = *v,
            Self::StrokeJoin(v) => n.stroke.join = *v,
            Self::Dashes(v) => n.stroke.dashes = v.clone(),
            Self::StartMark(v) => n.stroke.start = *v,
            Self::EndMark(v) => n.stroke.end = *v,
            Self::SwapMarks => std::mem::swap(&mut n.stroke.start, &mut n.stroke.end),
            Self::Arc(v) => n.kind = NodeKind::Ellipse(*v),
            Self::StarRatio(v) => {
                if let NodeKind::Star { inner_ratio, .. } = &mut n.kind {
                    *inner_ratio = *v;
                }
            }
            Self::PointCount(v) => {
                if let NodeKind::Star { count, .. } | NodeKind::Polygon { count } = &mut n.kind {
                    *count = *v;
                }
            }
        }
    }
}

impl Editor {
    /// Makes the change on every layer it means something for, as one undo step.
    pub fn set_look(&mut self, ids: &[NodeId], change: &LookChange) -> EditResult<bool> {
        let ids = self.fitting(ids, change)?;
        self.edit_nodes(&ids, |n| change.apply(n))
    }

    /// Shows the change while a value is dragged. End with [`Editor::commit_live`] or [`Editor::cancel_live`].
    pub fn preview_look(&mut self, ids: &[NodeId], change: &LookChange) -> EditResult {
        let ids = self.fitting(ids, change)?;
        self.preview(|doc, ed| edit_each(doc, ed, &ids, &mut |n| change.apply(n)));
        Ok(())
    }

    fn fitting(&self, ids: &[NodeId], change: &LookChange) -> EditResult<Vec<NodeId>> {
        change.check()?;
        check_layers(&self.doc, ids)?;
        let fits: Vec<NodeId> = ids.iter().copied().filter(|id| self.doc.get(*id).is_some_and(|n| change.fits(n))).collect();
        if fits.is_empty() { Err(EditError::invalid("The selected layers have no such setting.")) } else { Ok(fits) }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn changes_go_to_the_layers_they_fit() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 50., 50.);
        let c = curve(&mut e, page, 50., 50.);
        one_step(&mut e, |e| e.set_look(&[r, c], &LookChange::Smoothing(0.6)).unwrap());
        assert_eq!((e.node(r).unwrap().corner_smoothing, e.node(c).unwrap().corner_smoothing), (0.6, 0.));
        one_step(&mut e, |e| e.set_look(&[r, c], &LookChange::EndMark(StrokeEnd::Arrow)).unwrap());
        e.set_look(&[c], &LookChange::SwapMarks).unwrap();
        let s = &e.node(c).unwrap().stroke;
        assert_eq!((s.start, s.end, e.node(r).unwrap().stroke.end), (StrokeEnd::Arrow, StrokeEnd::None, StrokeEnd::None));
        refused(&mut e, |e| e.set_look(&[r], &LookChange::StarRatio(0.5)));
        refused(&mut e, |e| e.set_look(&[], &LookChange::Radius(5.)));
    }

    #[test]
    fn sides_become_one_width_again() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 50., 50.);
        e.edit_nodes(&[r], |n| {
            n.stroke.weight = 1.;
            n.variables.bindings.insert("strokeTopWeight".into(), "v".into());
        })
        .unwrap();
        e.set_look(&[r], &LookChange::SideWeight(0, 3.)).unwrap();
        assert_eq!(e.node(r).unwrap().stroke.side_weights, Some([3., 1., 1., 1.]));
        assert!(e.node(r).unwrap().variables.bindings.is_empty());
        for i in 1..4 {
            e.set_look(&[r], &LookChange::SideWeight(i, 3.)).unwrap();
        }
        let s = &e.node(r).unwrap().stroke;
        assert_eq!((s.weight, s.side_weights), (3., None));
    }

    #[test]
    fn a_dragged_value_is_one_step_and_bad_ones_are_refused() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 50., 50.);
        one_step(&mut e, |e| {
            for v in 0..9 {
                e.preview_look(&[r], &LookChange::Corner(2, v as f32)).unwrap();
            }
            e.commit_live()
        });
        assert_eq!(e.node(r).unwrap().corner_radii, [0., 0., 8., 0.]);
        let nan = f32::NAN;
        let bad = [
            LookChange::Radius(nan),
            LookChange::Radius(-1.),
            LookChange::Corner(4, 1.),
            LookChange::SideWeight(9, 1.),
            LookChange::StrokeWeight(1e9),
            LookChange::Smoothing(1.1),
            LookChange::Dashes(vec![0., 0.]),
            LookChange::Dashes(vec![nan]),
            LookChange::Dashes(vec![1.; 99]),
        ];
        for change in bad {
            refused(&mut e, |e| e.set_look(&[r], &change));
            assert!(e.preview_look(&[r], &change).is_err() && !e.is_live());
        }
        e.edit_nodes(&[r], |n| n.kind = NodeKind::Star { count: 5, inner_ratio: 0.5 }).unwrap();
        for change in [LookChange::PointCount(2), LookChange::PointCount(9999), LookChange::StarRatio(-0.1)] {
            refused(&mut e, |e| e.set_look(&[r], &change));
        }
        e.set_look(&[r], &LookChange::PointCount(9)).unwrap();
        e.set_look(&[r], &LookChange::Radius(4.)).unwrap();
        assert_eq!(e.node(r).unwrap().kind, NodeKind::Star { count: 9, inner_ratio: 0.5 });
    }
}
