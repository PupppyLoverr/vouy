//! Crop mode: moving and scaling the picture inside its layer, and the layer over its picture.

use vds_doc::{Affine, ImageProps, ImageScaleMode, NodeId, PaintKind, Rect, Vec2};
use vds_engine::layout;

use super::handles::{Grab, Handle, hit_handle, resize_box};
use super::{Mods, add, sub};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::{crop_for, fix_sizing, image_size, picture_box, top_picture};

/// A layer whose picture is being cropped. Entering changes nothing yet: the
/// picture goes to the crop mode with the first change.
pub struct Crop {
    id: NodeId,
    drag: Option<Dragging>,
}

struct Dragging {
    part: CropPart,
    to_local: Affine,
    from: Vec2,
    size: Vec2,
    picture: Rect,
    /// The top left of the layer in its parent, and whether it is neither turned nor scaled.
    corner: Vec2,
    upright: bool,
    live: bool,
}

/// What a drag in crop mode takes hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropPart {
    /// Moves the picture under the layer.
    Picture,
    /// Scales the picture. It keeps its proportions unless `keep_ratio` is set.
    PictureHandle(Handle),
    /// Moves an edge of the layer while the picture stays where it is.
    LayerHandle(Handle),
}

/// What to draw in crop mode: corners in page coordinates, clockwise from the
/// top left of the layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropMarks {
    /// The outline of the whole picture, also where the layer hides it.
    pub picture: [Vec2; 4],
    pub layer: [Vec2; 4],
}

impl Crop {
    /// Starts to crop the topmost visible picture in the fill of the layer.
    pub fn enter(editor: &mut Editor, id: NodeId) -> EditResult<Self> {
        editor.commit_live();
        if editor.is_locked(id) {
            return Err(EditError::invalid("This layer is locked."));
        }
        if place(editor, id).is_none() {
            return Err(EditError::invalid("This layer has no picture to crop."));
        }
        Ok(Self { id, drag: None })
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    /// False when an undo or another change took the layer or its picture away. Leave the mode then.
    pub fn is_valid(&self, editor: &Editor) -> bool {
        place(editor, self.id).is_some()
    }

    pub fn marks(&self, editor: &Editor) -> Option<CropMarks> {
        let (size, picture) = place(editor, self.id)?;
        let world = editor.doc.world_transform(self.id);
        let on_page = |r: Rect| vds_engine::util::rect_corners(&r).map(|p| world.apply(p));
        Some(CropMarks { picture: on_page(picture), layer: on_page(Rect::new(0., 0., size.x, size.y)) })
    }

    /// What a press at the page point `p` takes hold of. `tol` is in page units.
    pub fn hit(&self, editor: &Editor, p: Vec2, tol: f32) -> Option<CropPart> {
        let m = self.marks(editor)?;
        let handle = |corners: &[Vec2; 4]| match hit_handle(corners, p, tol, 0.) {
            Some(Grab::Resize(h)) => Some(h),
            _ => None,
        };
        if let Some(h) = handle(&m.layer) {
            return Some(CropPart::LayerHandle(h));
        }
        if let Some(h) = handle(&m.picture) {
            return Some(CropPart::PictureHandle(h));
        }
        let (_, picture) = place(editor, self.id)?;
        let q = editor.doc.world_transform(self.id).invert()?.apply(p);
        picture.contains(q).then_some(CropPart::Picture)
    }

    /// Starts a drag at the page point `at`. False when nothing can be dragged.
    pub fn begin_drag(&mut self, editor: &mut Editor, part: CropPart, at: Vec2) -> bool {
        self.cancel_drag(editor);
        let start = place(editor, self.id).zip(editor.doc.world_transform(self.id).invert());
        let Some(((size, picture), to_local)) = start.filter(|_| at.x.is_finite() && at.y.is_finite()) else { return false };
        let t = editor.doc.get(self.id).map(|n| n.transform).unwrap_or_default();
        let upright = Affine { tx: 0., ty: 0., ..t } == Affine::IDENTITY;
        self.drag = Some(Dragging { part, to_local, from: at, size, picture, corner: Vec2::new(t.tx, t.ty), upright, live: false });
        true
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Shows the drag with the pointer at the page point `at`. `keep_ratio`
    /// frees the proportions of the picture or keeps those of the layer,
    /// `from_center` scales about the centre, `snap` lines the edges of the
    /// picture and the layer up within `tol` page units, `step` keeps a move
    /// on one axis.
    pub fn update_drag(&mut self, editor: &mut Editor, at: Vec2, mods: Mods, tol: f32) {
        let Some(d) = self.drag.as_mut().filter(|_| at.x.is_finite() && at.y.is_finite()) else { return };
        let local = |p: Vec2| d.to_local.apply(p);
        let mut by = sub(local(at), local(d.from));
        let tol = if mods.snap { tol.max(0.) * d.to_local.a.hypot(d.to_local.b) } else { 0. };
        let (size, picture) = (d.size, d.picture);
        let near = |v: f32, to: f32| if (v - to).abs() <= tol { to } else { v };
        let (mut layer, mut shown) = (Rect::new(0., 0., size.x, size.y), picture);
        match d.part {
            CropPart::Picture => {
                if mods.step {
                    *(if by.x.abs() >= by.y.abs() { &mut by.y } else { &mut by.x }) = 0.;
                }
                let along = |at: f32, len: f32, room: f32| {
                    let start = near(at, 0.);
                    if start == at { near(at + len, room) - len } else { start }
                };
                shown.x = along(picture.x + by.x, picture.w, size.x);
                shown.y = along(picture.y + by.y, picture.h, size.y);
            }
            CropPart::PictureHandle(h) => {
                let place = h.place();
                let grip = add(Vec2::new(picture.w * place.x, picture.h * place.y), by);
                let (new, moved) = resize_box(Vec2::new(picture.w, picture.h), h, grip, !mods.keep_ratio, mods.from_center);
                shown = Rect::new(picture.x + moved.x, picture.y + moved.y, new.x, new.y);
            }
            CropPart::LayerHandle(h) => {
                let place = h.place();
                let mut grip = add(Vec2::new(size.x * place.x, size.y * place.y), by);
                if !mods.keep_ratio {
                    let snap = |v: f32, start: f32, len: f32| {
                        let s = near(v, start);
                        if s == v { near(v, start + len) } else { s }
                    };
                    let caught = Vec2::new(snap(grip.x, picture.x, picture.w), snap(grip.y, picture.y, picture.h));
                    // Edges that meet nothing go to whole pixels of the parent.
                    let whole = |v: f32, old: f32, from: f32| if mods.snap && d.upright && v == old { (from + v).round() - from } else { v };
                    grip = Vec2::new(whole(caught.x, grip.x, d.corner.x), whole(caught.y, grip.y, d.corner.y));
                }
                let (new, moved) = resize_box(size, h, grip, mods.keep_ratio, mods.from_center);
                layer = Rect::new(moved.x, moved.y, new.x, new.y);
            }
        }
        let new_size = Vec2::new(layer.w, layer.h);
        let from_layer = Rect::new(shown.x - layer.x, shown.y - layer.y, shown.w, shown.h);
        let Some(crop) = crop_for(&from_layer, new_size) else { return };
        let resized = layer != Rect::new(0., 0., size.x, size.y);
        if !d.live {
            editor.commit_live();
            d.live = true;
        }
        let id = self.id;
        let still = !resized && shown == d.picture;
        editor.preview(|doc, ed| {
            if resized {
                let transform = doc.get(id).map(|n| n.transform).unwrap_or_default() * Affine::translate(layer.x, layer.y);
                fix_sizing(doc, ed, id, new_size.x != size.x, new_size.y != size.y);
                vds_engine::apply_resize(doc, ed, id, new_size, transform, false);
            }
            if !still
                && let Some(n) = ed.node(doc, id)
                && let Some(i) = top_picture(&n.fills)
                && let PaintKind::Image { scale_mode, props, .. } = &mut n.fills[i].kind
            {
                (*scale_mode, props.crop) = (ImageScaleMode::Crop, Some(crop));
            }
            if resized {
                layout::relayout_up(doc, ed, id);
            }
        });
    }

    /// Makes the drag one undo step and returns whether anything changed.
    pub fn finish_drag(&mut self, editor: &mut Editor) -> bool {
        self.drag.take().is_some_and(|d| d.live) && editor.commit_live()
    }

    /// Puts everything back as it was before the drag.
    pub fn cancel_drag(&mut self, editor: &mut Editor) {
        if self.drag.take().is_some_and(|d| d.live) {
            editor.cancel_live();
        }
    }
}

fn picture_size(editor: &Editor, id: NodeId) -> Option<Vec2> {
    let fills = &editor.doc.get(id)?.fills;
    match &fills[top_picture(fills)?].kind {
        PaintKind::Image { image_ref, .. } => image_size(&editor.doc, image_ref),
        _ => None,
    }
}

/// The size of the layer and the box of its whole picture in it.
fn place(editor: &Editor, id: NodeId) -> Option<(Vec2, Rect)> {
    let n = editor.doc.get(id).filter(|n| n.size.x > 1e-3 && n.size.y > 1e-3)?;
    let PaintKind::Image { scale_mode, props, .. } = &n.fills[top_picture(&n.fills)?].kind else { return None };
    let picture = picture_size(editor, id)?;
    // a crop kept from before counts only in the crop mode
    let kept = props.crop.filter(|c| *scale_mode == ImageScaleMode::Crop && ImageProps::good_crop(c));
    let crop = kept.or_else(|| ImageProps { crop: None, ..*props }.crop_of(*scale_mode, n.size, picture.x, picture.y))?;
    Some((n.size, picture_box(&crop, n.size)))
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use crate::ops::PictureChange;

    const NONE: Mods = Mods { keep_ratio: false, from_center: false, snap: false, step: false };

    fn setup() -> (Editor, NodeId) {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put_rect(&mut e, page, rect(100., 100., 100., 100.));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(200, 100).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        e.set_image_fill(&[id], bytes.into_inner()).unwrap();
        (e, id)
    }

    fn drag(c: &mut Crop, e: &mut Editor, from: Vec2, to: Vec2, part: CropPart, mods: Mods) {
        assert_eq!(c.hit(e, from, 4.), Some(part));
        let (before, state) = (text_of(e), e.state());
        for keep in [false, true] {
            assert!(c.begin_drag(e, part, from));
            c.update_drag(e, v(f32::NAN, 0.), mods, 4.);
            c.update_drag(e, v((from.x + to.x) / 2., to.y), mods, 4.);
            c.update_drag(e, to, mods, 4.);
            if keep {
                assert!(c.finish_drag(e));
            } else {
                c.cancel_drag(e);
                assert_eq!((text_of(e), e.state()), (before.clone(), state));
            }
        }
        let after = text_of(e);
        e.undo().unwrap();
        assert_eq!((text_of(e), e.state()), (before, state));
        e.redo().unwrap();
        assert_eq!(text_of(e), after);
    }

    fn boxes(c: &Crop, e: &Editor) -> (Rect, Rect) {
        let m = c.marks(e).unwrap();
        let r = |q: [Vec2; 4]| rect(q[0].x, q[0].y, q[2].x - q[0].x, q[2].y - q[0].y);
        (r(m.layer), r(m.picture))
    }

    #[test]
    fn the_picture_moves_and_scales_under_the_layer() {
        let (mut e, id) = setup();
        let was = text_of(&e);
        let mut c = Crop::enter(&mut e, id).unwrap();
        assert_eq!(text_of(&e), was);
        near_rect(boxes(&c, &e).1, rect(50., 100., 200., 100.));
        drag(&mut c, &mut e, v(150., 150.), v(170., 160.), CropPart::Picture, NONE);
        near_rect(boxes(&c, &e).1, rect(70., 110., 200., 100.));
        assert_eq!(e.picture(id).unwrap().1, ImageScaleMode::Crop);
        drag(&mut c, &mut e, v(150., 150.), v(178., 142.), CropPart::Picture, Mods { snap: true, ..NONE });
        near_rect(boxes(&c, &e).1, rect(100., 100., 200., 100.));
        drag(&mut c, &mut e, v(300., 150.), v(500., 150.), CropPart::PictureHandle(Handle::E), NONE);
        near_rect(boxes(&c, &e).1, rect(100., 50., 400., 200.));
        drag(&mut c, &mut e, v(500., 150.), v(300., 150.), CropPart::PictureHandle(Handle::E), Mods { keep_ratio: true, ..NONE });
        near_rect(boxes(&c, &e).1, rect(100., 50., 200., 200.));
        near_rect(boxes(&c, &e).0, rect(100., 100., 100., 100.));
    }

    #[test]
    fn the_picture_stays_when_the_layer_changes() {
        let (mut e, id) = setup();
        let mut c = Crop::enter(&mut e, id).unwrap();
        drag(&mut c, &mut e, v(200., 200.), v(230., 180.), CropPart::LayerHandle(Handle::SE), NONE);
        near_rect(boxes(&c, &e).0, rect(100., 100., 130., 80.));
        near_rect(boxes(&c, &e).1, rect(50., 100., 200., 100.));
        drag(&mut c, &mut e, v(100., 140.), v(52., 140.), CropPart::LayerHandle(Handle::W), Mods { snap: true, ..NONE });
        near_rect(boxes(&c, &e).0, rect(50., 100., 180., 80.));
        near_rect(boxes(&c, &e).1, rect(50., 100., 200., 100.));
        // a turned picture as well
        e.set_picture(&[id], &PictureChange::Turn).unwrap();
        let was = boxes(&c, &e).1;
        assert!((was.w / was.h - 0.5).abs() < 1e-3);
        drag(&mut c, &mut e, v(230., 140.), v(200., 140.), CropPart::LayerHandle(Handle::E), NONE);
        near_rect(boxes(&c, &e).1, was);
    }

    #[test]
    fn edges_go_to_whole_pixels() {
        let (mut e, id) = setup();
        let mut c = Crop::enter(&mut e, id).unwrap();
        drag(&mut c, &mut e, v(200., 200.), v(230.4, 181.7), CropPart::LayerHandle(Handle::SE), Mods { snap: true, ..NONE });
        assert_eq!(boxes(&c, &e).0, rect(100., 100., 130., 82.));
        drag(&mut c, &mut e, v(230., 140.), v(220.3, 140.), CropPart::LayerHandle(Handle::E), NONE);
        near_rect(boxes(&c, &e).0, rect(100., 100., 120.3, 82.));
    }

    #[test]
    fn what_cannot_be_cropped() {
        let (mut e, id) = setup();
        let page = e.page();
        let plain = put_rect(&mut e, page, rect(0., 0., 9., 9.));
        for id in [plain, page, NodeId(999)] {
            assert!(Crop::enter(&mut e, id).is_err());
        }
        let mut c = Crop::enter(&mut e, id).unwrap();
        // far out of range is ignored, not stored
        assert!(c.begin_drag(&mut e, CropPart::Picture, v(150., 150.)));
        c.update_drag(&mut e, v(1e30, 0.), NONE, 4.);
        c.update_drag(&mut e, v(151., 1e30), NONE, f32::NAN);
        c.finish_drag(&mut e);
        assert!(c.is_valid(&e));
        e.delete(&[id]).unwrap();
        assert!(!c.is_valid(&e) && c.marks(&e).is_none() && !c.begin_drag(&mut e, CropPart::Picture, v(0., 0.)));
    }
}
