//! The scale tool: a handle that scales layers with everything in them.

use vds_doc::{Affine, NodeId, Rect, Vec2};

use super::handles::{Handle, resize_box};
use super::{add, sub};
use crate::editor::{Editor, top_layers};
use crate::ops::{scale_layers, scale_limits};

/// A scale in progress. The document shows a preview until [`ScaleDrag::finish`] or [`ScaleDrag::cancel`].
pub struct ScaleDrag {
    ids: Vec<NodeId>,
    /// From the box whose handles are shown to the page.
    world: Affine,
    size: Vec2,
    handle: Handle,
    from: Vec2,
    limits: (f32, f32),
    factor: f32,
    live: bool,
}

impl ScaleDrag {
    /// Starts at the page point `at` on a handle from [`super::handles::hit_handle`].
    /// `None` when there is nothing to scale.
    pub fn begin(editor: &Editor, ids: &[NodeId], handle: Handle, at: Vec2) -> Option<Self> {
        let doc = &editor.doc;
        let ids: Vec<NodeId> = top_layers(doc, editor.page(), ids).into_iter().filter(|id| !editor.is_locked(*id)).collect();
        let (world, size) = match ids.as_slice() {
            [] => return None,
            [one] => (doc.world_transform(*one), doc.get(*one)?.size),
            many => {
                let b: Rect = editor.bounds_of(many)?;
                (Affine::translate(b.x, b.y), Vec2::new(b.w, b.h))
            }
        };
        world.invert()?;
        let finite = at.x.is_finite() && at.y.is_finite();
        let limits = scale_limits(doc, &ids);
        finite.then_some(Self { ids, world, size, handle, from: at, limits, factor: 1., live: false })
    }

    /// The layers that take part.
    pub fn layers(&self) -> &[NodeId] {
        &self.ids
    }

    /// The factor now, for a label next to the pointer.
    pub fn factor(&self) -> f32 {
        self.factor
    }

    /// Shows the layers scaled to the pointer at the page point `at`, away
    /// from the opposite side or from the centre.
    pub fn update(&mut self, editor: &mut Editor, at: Vec2, from_center: bool) {
        let place = |p: Vec2| Vec2::new(self.size.x * p.x, self.size.y * p.y);
        let grip = add(self.world.apply(place(self.handle.place())), sub(at, self.from));
        let Some(p) = self.world.invert().map(|i| i.apply(grip)).filter(|p| p.x.is_finite() && p.y.is_finite()) else { return };
        let (new, _) = resize_box(self.size, self.handle, p, true, from_center);
        let factor = match (self.handle.moves_x(), self.handle.moves_y()) {
            (true, _) if self.size.x > 1e-3 => new.x / self.size.x,
            (_, true) if self.size.y > 1e-3 => new.y / self.size.y,
            _ => 1.,
        };
        self.factor = factor.clamp(self.limits.0, self.limits.1);
        let stays = |moves: bool, at: f32| if from_center || !moves { 0.5 } else { 1. - at };
        let grip = self.handle.place();
        let anchor = self.world.apply(place(Vec2::new(stays(self.handle.moves_x(), grip.x), stays(self.handle.moves_y(), grip.y))));
        if !self.live {
            editor.commit_live();
            self.live = true;
        }
        let (ids, factor) = (&self.ids, self.factor);
        editor.preview(|doc, ed| {
            if factor != 1. {
                scale_layers(doc, ed, ids, factor, anchor);
            }
        });
    }

    /// Makes the preview one undo step and returns whether anything changed.
    pub fn finish(self, editor: &mut Editor) -> bool {
        self.live && editor.commit_live()
    }

    /// Puts everything back.
    pub fn cancel(self, editor: &mut Editor) {
        if self.live {
            editor.cancel_live();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn a_handle_scales_away_from_the_opposite_side() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put_rect(&mut e, page, rect(100., 100., 50., 20.));
        e.doc.get_mut(id).unwrap().stroke.weight = 2.;
        let (before, state) = (text_of(&e), e.state());
        let mut d = ScaleDrag::begin(&e, &[id], Handle::NW, v(101., 101.)).unwrap();
        d.update(&mut e, v(-300., 900.), false);
        d.update(&mut e, v(51., 90.), false);
        assert_eq!(d.factor(), 2.);
        near_rect(e.bounds(id).unwrap(), rect(50., 80., 100., 40.));
        assert_eq!(e.node(id).unwrap().stroke.weight, 4.);
        d.update(&mut e, v(f32::NAN, 0.), false);
        assert_eq!(d.factor(), 2.);
        d.cancel(&mut e);
        assert_eq!((text_of(&e), e.state()), (before.clone(), state));

        let mut d = ScaleDrag::begin(&e, &[id], Handle::E, v(150., 110.)).unwrap();
        d.update(&mut e, v(175., 110.), true);
        assert!(d.finish(&mut e));
        near_rect(e.bounds(id).unwrap(), rect(75., 90., 100., 40.));
        e.undo().unwrap();
        assert_eq!((text_of(&e), e.state()), (before, state));
        let d = ScaleDrag::begin(&e, &[id], Handle::E, v(150., 110.)).unwrap();
        assert!(!d.finish(&mut e));
    }

    #[test]
    fn several_and_turned_layers() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let a = put_rect(&mut e, page, rect(0., 0., 10., 10.));
        let b = put_rect(&mut e, page, rect(30., 30., 10., 10.));
        let mut d = ScaleDrag::begin(&e, &[a, b], Handle::SE, v(40., 40.)).unwrap();
        d.update(&mut e, v(80., 80.), false);
        assert!(d.finish(&mut e));
        near_rect(e.bounds(b).unwrap(), rect(60., 60., 20., 20.));
        e.doc.get_mut(b).unwrap().transform = Affine::translate(100., 100.) * Affine::rotate(std::f32::consts::FRAC_PI_2);
        let mut d = ScaleDrag::begin(&e, &[b], Handle::E, v(100., 120.)).unwrap();
        d.update(&mut e, v(100., 140.), false);
        near_rect(e.bounds(b).unwrap(), rect(70., 100., 40., 40.));
        d.cancel(&mut e);
        assert!(ScaleDrag::begin(&e, &[], Handle::E, v(0., 0.)).is_none());
    }
}
