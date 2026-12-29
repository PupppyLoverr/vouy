//! How a picture paint places and colours its picture.

use crate::{Affine, ImageScaleMode, Rect, Vec2};
use serde::{Deserialize, Serialize};

/// Colour changes of a picture paint, each from -1 to 1. Zero changes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageAdjust {
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub tint: f32,
    pub highlights: f32,
    pub shadows: f32,
}

impl ImageAdjust {
    pub fn values(&self) -> [f32; 7] {
        [self.exposure, self.contrast, self.saturation, self.temperature, self.tint, self.highlights, self.shadows]
    }

    pub fn is_zero(&self) -> bool {
        self.sane().values().iter().all(|v| *v == 0.0)
    }

    /// Every value finite and from -1 to 1.
    pub fn sane(&self) -> Self {
        let c = |v: f32| if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
        Self {
            exposure: c(self.exposure),
            contrast: c(self.contrast),
            saturation: c(self.saturation),
            temperature: c(self.temperature),
            tint: c(self.tint),
            highlights: c(self.highlights),
            shadows: c(self.shadows),
        }
    }
}

/// The part of `PaintKind::Image` that says how the picture is placed and coloured.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageProps {
    /// For `ImageScaleMode::Crop`: the part of the turned picture that fills the
    /// layer, in fractions of the turned picture. It may reach outside of it.
    pub crop: Option<Rect>,
    /// For `ImageScaleMode::Tile`: the size of a tile, 1 is one picture pixel per unit.
    pub tile_scale: f32,
    /// Quarter turns clockwise, counted modulo 4.
    pub turns: u8,
    pub adjust: ImageAdjust,
}

impl Default for ImageProps {
    fn default() -> Self {
        Self { crop: None, tile_scale: 1.0, turns: 0, adjust: ImageAdjust::default() }
    }
}

impl ImageProps {
    pub const TILE_SCALE: (f32, f32) = (0.01, 100.0);
    /// Smallest side of a crop, as a fraction of the picture.
    pub const MIN_CROP: f32 = 1e-3;
    /// How far a crop may reach, in pictures.
    pub const MAX_CROP: f32 = 1e3;

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Whether [`Self::placement`] and the renderer take every value as it is.
    pub fn is_sane(&self) -> bool {
        self.crop.is_none_or(|c| Self::good_crop(&c))
            && (Self::TILE_SCALE.0..=Self::TILE_SCALE.1).contains(&self.tile_scale)
            && self.turns < 4
            && self.adjust == self.adjust.sane()
    }

    /// The nearest settings that [`Self::is_sane`] accepts.
    pub fn sane(&self) -> Self {
        let scale = self.tile_scale;
        Self {
            crop: self.crop.filter(Self::good_crop),
            tile_scale: if scale.is_finite() { scale.clamp(Self::TILE_SCALE.0, Self::TILE_SCALE.1) } else { 1.0 },
            turns: self.turns % 4,
            adjust: self.adjust.sane(),
        }
    }

    pub fn good_crop(c: &Rect) -> bool {
        let side = |v: f32| (Self::MIN_CROP..=Self::MAX_CROP).contains(&v);
        c.x.abs() <= Self::MAX_CROP && c.y.abs() <= Self::MAX_CROP && side(c.w) && side(c.h)
    }

    /// Size of the picture after its turns.
    pub fn turned(&self, w: f32, h: f32) -> Vec2 {
        if self.turns % 2 == 1 {
            Vec2::new(h, w)
        } else {
            Vec2::new(w, h)
        }
    }

    /// Turns the picture clockwise by a quarter, with what the crop shows.
    pub fn turn(&mut self) {
        self.turns = (self.turns % 4 + 1) % 4;
        if let Some(c) = &mut self.crop {
            *c = Rect::new(1.0 - c.y - c.h, c.x, c.h, c.w);
        }
    }

    /// Maps the pixels of a picture of `w` by `h` to a layer of `size`, or
    /// `None` when nothing can be drawn.
    pub fn placement(&self, mode: ImageScaleMode, size: Vec2, w: f32, h: f32) -> Option<Affine> {
        let t = self.turned(w, h);
        let turn = match self.turns % 4 {
            0 => Affine::default(),
            1 => Affine { a: 0.0, b: 1.0, c: -1.0, d: 0.0, tx: h, ty: 0.0 },
            2 => Affine { a: -1.0, b: 0.0, c: 0.0, d: -1.0, tx: w, ty: h },
            _ => Affine { a: 0.0, b: -1.0, c: 1.0, d: 0.0, tx: 0.0, ty: w },
        };
        let centered = |s: f32| (s, s, (size.x - t.x * s) / 2.0, (size.y - t.y * s) / 2.0);
        let (sx, sy, tx, ty) = match (mode, self.crop) {
            (ImageScaleMode::Crop, Some(c)) if Self::good_crop(&c) => {
                let (sx, sy) = (size.x / (c.w * t.x), size.y / (c.h * t.y));
                (sx, sy, -c.x * t.x * sx, -c.y * t.y * sy)
            }
            (ImageScaleMode::Fill | ImageScaleMode::Crop, _) => centered((size.x / t.x).max(size.y / t.y)),
            (ImageScaleMode::Fit, _) => centered((size.x / t.x).min(size.y / t.y)),
            (ImageScaleMode::Tile, _) => {
                let s = if self.tile_scale.is_finite() { self.tile_scale.clamp(Self::TILE_SCALE.0, Self::TILE_SCALE.1) } else { 1.0 };
                (s, s, 0.0, 0.0)
            }
        };
        let good = |s: f32| s.is_finite() && s > 0.0;
        (good(sx) && good(sy) && tx.is_finite() && ty.is_finite()).then(|| Affine { a: sx, b: 0.0, c: 0.0, d: sy, tx, ty } * turn)
    }

    /// The crop that shows what `mode` shows now, for a picture of `w` by `h`.
    pub fn crop_of(&self, mode: ImageScaleMode, size: Vec2, w: f32, h: f32) -> Option<Rect> {
        let t = self.turned(w, h);
        let whole = Self { turns: 0, ..*self };
        let m = whole.placement(mode, size, t.x, t.y)?;
        let c = Rect::new(-m.tx / m.a / t.x, -m.ty / m.d / t.y, size.x / m.a / t.x, size.y / m.d / t.y);
        Self::good_crop(&c).then_some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PaintKind, Stroke, StrokeEnd};

    fn at(p: &ImageProps, mode: ImageScaleMode, x: f32, y: f32) -> (f32, f32) {
        let q = p.placement(mode, Vec2::new(100.0, 100.0), 200.0, 100.0).unwrap().apply(Vec2::new(x, y));
        ((q.x * 100.0).round() / 100.0, (q.y * 100.0).round() / 100.0)
    }

    #[test]
    fn placements() {
        let mut p = ImageProps::default();
        assert_eq!(at(&p, ImageScaleMode::Fill, 0.0, 0.0), (-50.0, 0.0));
        assert_eq!(at(&p, ImageScaleMode::Fit, 200.0, 100.0), (100.0, 75.0));
        p.crop = Some(Rect::new(0.5, 0.0, 0.5, 1.0));
        assert_eq!(at(&p, ImageScaleMode::Crop, 100.0, 0.0), (0.0, 0.0));
        assert_eq!(at(&p, ImageScaleMode::Crop, 200.0, 100.0), (100.0, 100.0));
        p.turn();
        // what was at the top left of the crop is at its top right now
        assert_eq!(at(&p, ImageScaleMode::Crop, 100.0, 0.0), (100.0, 0.0));
        assert_eq!(at(&p, ImageScaleMode::Crop, 200.0, 100.0), (0.0, 100.0));
        for _ in 0..3 {
            p.turn();
        }
        assert_eq!((p.turns, p.crop), (0, Some(Rect::new(0.5, 0.0, 0.5, 1.0))));
    }

    #[test]
    fn a_crop_can_take_over_from_every_mode() {
        for mode in [ImageScaleMode::Fill, ImageScaleMode::Fit, ImageScaleMode::Tile] {
            for turns in 0..4 {
                let p = ImageProps { turns, tile_scale: 0.7, ..Default::default() };
                let size = Vec2::new(120.0, 90.0);
                let crop = ImageProps { crop: p.crop_of(mode, size, 200.0, 100.0), ..p };
                assert!(crop.crop.is_some());
                let (a, b) = (p.placement(mode, size, 200.0, 100.0).unwrap(), crop.placement(ImageScaleMode::Crop, size, 200.0, 100.0).unwrap());
                for q in [Vec2::ZERO, Vec2::new(200.0, 100.0)] {
                    let (x, y) = (a.apply(q), b.apply(q));
                    assert!((x.x - y.x).abs() < 0.01 && (x.y - y.y).abs() < 0.01, "{mode:?} {turns}");
                }
            }
        }
    }

    #[test]
    fn hostile_values_give_nothing_or_something_finite() {
        for v in [f32::NAN, f32::INFINITY, -1.0, 0.0, 1e30] {
            let p = ImageProps { crop: Some(Rect::new(v, v, v, v)), tile_scale: v, turns: 255, adjust: ImageAdjust { exposure: v, ..Default::default() } };
            for mode in [ImageScaleMode::Fill, ImageScaleMode::Fit, ImageScaleMode::Crop, ImageScaleMode::Tile] {
                for size in [Vec2::ZERO, Vec2::new(v, v), Vec2::new(10.0, 10.0)] {
                    if let Some(m) = p.placement(mode, size, 10.0, 0.0) {
                        assert!(m.a.is_finite() && m.tx.is_finite());
                    }
                    p.crop_of(mode, size, 10.0, 10.0);
                }
            }
            assert!(p.adjust.sane().exposure.abs() <= 1.0);
            assert!(!p.is_sane() && p.sane().is_sane());
        }
    }

    #[test]
    fn pictures_are_saved_and_old_ones_load() {
        let old = r#"{"Image":{"image_ref":"i","scale_mode":"Fill"}}"#;
        let kind: PaintKind = serde_json::from_str(old).unwrap();
        assert_eq!(serde_json::to_string(&kind).unwrap(), old);
        let props = ImageProps { crop: Some(Rect::new(0.0, 0.1, 0.5, 0.5)), tile_scale: 2.0, turns: 1, adjust: ImageAdjust { tint: 0.5, ..Default::default() } };
        let kind = PaintKind::Image { image_ref: "i".into(), scale_mode: ImageScaleMode::Crop, props };
        assert_eq!(serde_json::from_str::<PaintKind>(&serde_json::to_string(&kind).unwrap()).unwrap(), kind);
        let mut v = serde_json::to_value(Stroke { end: StrokeEnd::Arrow, ..Default::default() }).unwrap();
        assert_eq!(serde_json::from_value::<Stroke>(v.clone()).unwrap().end, StrokeEnd::Arrow);
        v.as_object_mut().unwrap().retain(|k, _| k != "start" && k != "end");
        assert_eq!(serde_json::from_value::<Stroke>(v).unwrap(), Stroke::default());
    }
}
