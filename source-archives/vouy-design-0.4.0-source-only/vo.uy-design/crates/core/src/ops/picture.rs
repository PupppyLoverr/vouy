//! How a picture sits in its layer, and its colours.

use std::io::Cursor;

use image::ImageReader;
use vds_doc::{Document, ImageAdjust, ImageProps, ImageScaleMode, Node, NodeId, NodeKind, Paint, PaintKind, Rect, Vec2};

use super::*;
use crate::editor::{EditError, EditResult, Editor, edit_each};

/// One change of a picture, for [`Editor::set_picture`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PictureChange {
    /// Going to `Crop` keeps what is seen, unless a crop was made before.
    Mode(ImageScaleMode),
    /// The size of a tile, 1 is one picture pixel per unit. From 0.01 to 100.
    TileScale(f32),
    /// A quarter turn clockwise.
    Turn,
    /// The part of the turned picture to show, in fractions of it. Sets the mode to `Crop`.
    Crop(Rect),
    /// Each value from -1 to 1, 0 changes nothing.
    Adjust(ImageAdjust),
    /// Back to a filled layer without turns, crop and colour changes.
    Reset,
}

impl Editor {
    /// Changes the topmost visible picture in the fill of each layer as one undo step.
    /// Layers without one stay as they are.
    pub fn set_picture(&mut self, ids: &[NodeId], change: &PictureChange) -> EditResult<bool> {
        let sized = self.pictured(ids, change)?;
        let ids: Vec<NodeId> = sized.iter().map(|(id, _)| *id).collect();
        let mut sizes = sized.iter().map(|(_, s)| *s);
        self.edit_nodes(&ids, |n| apply(n, sizes.next().flatten(), change))
    }

    /// Shows the change while a value is dragged. End with [`Editor::commit_live`] or [`Editor::cancel_live`].
    pub fn preview_picture(&mut self, ids: &[NodeId], change: &PictureChange) -> EditResult {
        let sized = self.pictured(ids, change)?;
        let ids: Vec<NodeId> = sized.iter().map(|(id, _)| *id).collect();
        let mut sizes = sized.iter().map(|(_, s)| *s);
        self.preview(|doc, ed| edit_each(doc, ed, &ids, &mut |n| apply(n, sizes.next().flatten(), change)));
        Ok(())
    }

    /// The picture [`Editor::set_picture`] changes: its key, how it is placed and its settings.
    pub fn picture(&self, id: NodeId) -> Option<(&str, ImageScaleMode, ImageProps)> {
        let fills = fills(self.doc.get(id)?);
        match &fills[top_picture(fills)?].kind {
            PaintKind::Image { image_ref, scale_mode, props } => Some((image_ref, *scale_mode, *props)),
            _ => None,
        }
    }

    /// The layers with a picture and the size of it.
    fn pictured(&self, ids: &[NodeId], change: &PictureChange) -> EditResult<Vec<(NodeId, Option<Vec2>)>> {
        let sound = match change {
            PictureChange::TileScale(s) => (ImageProps::TILE_SCALE.0..=ImageProps::TILE_SCALE.1).contains(s),
            PictureChange::Crop(c) => ImageProps::good_crop(c),
            PictureChange::Adjust(a) => *a == a.sane(),
            _ => true,
        };
        if !sound {
            return Err(EditError::invalid("That value is out of range."));
        }
        check_layers(&self.doc, ids)?;
        let found: Vec<_> = ids.iter().filter_map(|id| self.picture(*id).map(|(key, ..)| (*id, image_size(&self.doc, key)))).collect();
        if found.is_empty() { Err(EditError::invalid("The selected layers have no picture.")) } else { Ok(found) }
    }
}

fn fills(n: &Node) -> &[Paint] {
    match &n.kind {
        NodeKind::Text(t) => &t.style.fills,
        _ => &n.fills,
    }
}

pub(crate) fn top_picture(fills: &[Paint]) -> Option<usize> {
    fills.iter().rposition(|p| p.visible && matches!(p.kind, PaintKind::Image { .. }))
}

/// The size in pixels, read from the header of the file.
pub(crate) fn image_size(doc: &Document, key: &str) -> Option<Vec2> {
    let bytes = doc.images.get(key)?;
    let (w, h) = ImageReader::new(Cursor::new(bytes.as_slice())).with_guessed_format().ok()?.into_dimensions().ok()?;
    (w > 0 && h > 0).then_some(Vec2::new(w as f32, h as f32))
}

fn apply(n: &mut Node, picture: Option<Vec2>, change: &PictureChange) {
    let size = n.size;
    let fills = match &mut n.kind {
        NodeKind::Text(t) => &mut t.style.fills,
        _ => &mut n.fills,
    };
    let Some(PaintKind::Image { scale_mode, props, .. }) = top_picture(fills).map(|i| &mut fills[i].kind) else { return };
    match change {
        PictureChange::Mode(ImageScaleMode::Crop) => to_crop(scale_mode, props, size, picture),
        PictureChange::Mode(mode) => *scale_mode = *mode,
        PictureChange::TileScale(s) => props.tile_scale = *s,
        PictureChange::Turn => {
            let turned = props.crop.and_then(|crop| crop_for(&turned_box(picture_box(&crop, size), size), size));
            props.turn();
            if turned.is_some() {
                props.crop = turned;
            }
        }
        PictureChange::Crop(c) => (*scale_mode, props.crop) = (ImageScaleMode::Crop, Some(*c)),
        PictureChange::Adjust(a) => props.adjust = *a,
        PictureChange::Reset => (*scale_mode, *props) = (ImageScaleMode::Fill, ImageProps::default()),
    }
}

/// Goes to the crop mode without moving the picture.
fn to_crop(mode: &mut ImageScaleMode, props: &mut ImageProps, size: Vec2, picture: Option<Vec2>) {
    if *mode != ImageScaleMode::Crop && props.crop.is_none() {
        props.crop = picture.and_then(|p| props.crop_of(*mode, size, p.x, p.y));
    }
    *mode = ImageScaleMode::Crop;
}

/// The box of the whole picture in a layer of `size` that shows `crop`.
pub(crate) fn picture_box(crop: &Rect, size: Vec2) -> Rect {
    let (w, h) = (size.x / crop.w, size.y / crop.h);
    Rect::new(-crop.x * w, -crop.y * h, w, h)
}

/// The crop that puts the whole picture at `b` in a layer of `size`.
pub(crate) fn crop_for(b: &Rect, size: Vec2) -> Option<Rect> {
    let crop = Rect::new(-b.x / b.w, -b.y / b.h, size.x / b.w, size.y / b.h);
    ImageProps::good_crop(&crop).then_some(crop)
}

/// The picture box `b` a quarter turn further about the centre of its layer.
/// A picture that covered the layer grows until it covers it again.
fn turned_box(b: Rect, size: Vec2) -> Rect {
    let c = Vec2::new(size.x / 2., size.y / 2.);
    // how far the picture reaches from the centre to each side
    let (left, right, top, bottom) = (c.x - b.x, b.x + b.w - c.x, c.y - b.y, b.y + b.h - c.y);
    let near = 1e-2;
    let covers = left >= c.x - near && right >= c.x - near && top >= c.y - near && bottom >= c.y - near;
    let (l, r, t, d) = (bottom, top, left, right);
    let grow = if covers { (c.x / l.min(r).max(1e-3)).max(c.y / t.min(d).max(1e-3)).max(1.) } else { 1. };
    Rect::new(c.x - l * grow, c.y - t * grow, (l + r) * grow, (t + d) * grow)
}

#[cfg(test)]
mod tests {
    use super::super::media::tests::picture;
    use super::super::testing::*;
    use super::*;
    use image::ImageFormat;

    fn with_picture(e: &mut Editor, w: f32, h: f32) -> NodeId {
        let page = e.page();
        let id = rect(e, page, 0., 0., w, h);
        e.set_image_fill(&[id], picture(ImageFormat::Png, 200, 100)).unwrap();
        id
    }

    #[test]
    fn modes_and_turns() {
        let mut e = editor();
        let id = with_picture(&mut e, 100., 100.);
        let get = |e: &Editor| e.picture(id).map(|(_, m, p)| (m, p)).unwrap();
        one_step(&mut e, |e| e.set_picture(&[id], &PictureChange::Mode(ImageScaleMode::Crop)).unwrap());
        assert_eq!((get(&e).0, get(&e).1.crop), (ImageScaleMode::Crop, Some(Rect::new(0.25, 0., 0.5, 1.))));
        one_step(&mut e, |e| e.set_picture(&[id], &PictureChange::Turn).unwrap());
        // in a square it shows the same part, on its side
        assert_eq!((get(&e).1.turns, get(&e).1.crop), (1, Some(Rect::new(0., 0.25, 1., 0.5))));
        one_step(&mut e, |e| e.set_picture(&[id], &PictureChange::Reset).unwrap());
        assert_eq!(get(&e), (ImageScaleMode::Fill, ImageProps::default()));
        e.set_picture(&[id], &PictureChange::Mode(ImageScaleMode::Tile)).unwrap();
        e.set_picture(&[id], &PictureChange::TileScale(0.5)).unwrap();
        assert_eq!((get(&e).0, get(&e).1.tile_scale), (ImageScaleMode::Tile, 0.5));
    }

    #[test]
    fn a_turned_crop_keeps_its_proportions_and_covers() {
        let mut e = editor();
        let id = with_picture(&mut e, 200., 100.);
        e.set_picture(&[id], &PictureChange::Mode(ImageScaleMode::Crop)).unwrap();
        for _ in 0..4 {
            e.set_picture(&[id], &PictureChange::Turn).unwrap();
            let (_, _, p) = e.picture(id).unwrap();
            let b = picture_box(&p.crop.unwrap(), Vec2::new(200., 100.));
            let ratio = if p.turns % 2 == 1 { 0.5 } else { 2. };
            assert!((b.w / b.h - ratio).abs() < 1e-3);
            assert!(b.x < 0.01 && b.y < 0.01 && b.x + b.w > 199.99 && b.y + b.h > 99.99);
        }
    }

    #[test]
    fn colours_preview_and_bad_values() {
        let mut e = editor();
        let id = with_picture(&mut e, 100., 100.);
        let page = e.page();
        let plain = rect(&mut e, page, 0., 0., 5., 5.);
        one_step(&mut e, |e| {
            for i in 0..5 {
                e.preview_picture(&[plain, id], &PictureChange::Adjust(ImageAdjust { exposure: i as f32 / 8., ..Default::default() })).unwrap();
            }
            e.commit_live()
        });
        assert_eq!(e.picture(id).unwrap().2.adjust.exposure, 0.5);
        refused(&mut e, |e| e.set_picture(&[plain], &PictureChange::Turn));
        for v in [f32::NAN, 2., f32::NEG_INFINITY] {
            refused(&mut e, |e| e.set_picture(&[id], &PictureChange::Adjust(ImageAdjust { tint: v, ..Default::default() })));
            refused(&mut e, |e| e.set_picture(&[id], &PictureChange::Crop(Rect::new(0., 0., v * 1e5, 1.))));
            refused(&mut e, |e| e.set_picture(&[id], &PictureChange::TileScale(v * 1e5)));
        }
        // a picture whose file is gone can still be changed
        e.doc.images.clear();
        e.set_picture(&[id], &PictureChange::Mode(ImageScaleMode::Crop)).unwrap();
        e.set_picture(&[id], &PictureChange::Turn).unwrap();
        assert_eq!(e.picture(id).unwrap().2.turns, 1);
    }
}
