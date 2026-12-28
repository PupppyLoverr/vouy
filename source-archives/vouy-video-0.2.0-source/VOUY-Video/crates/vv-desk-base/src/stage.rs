//! Where the picture lies in its room, and where a clip lies on the picture, for everything that is drawn over it.

use vv_core::model::{Clip, Content};
use vv_core::registry::TRANSFORM;
use vv_engine::render::ClipBox;

/// Where the picture lies in the panel and how large a pixel of the sequence is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    pub center: (f32, f32),
    pub scale: f32,
    pub width: f32,
    pub height: f32,
}

impl Stage {
    /// Fits a picture into a room with `margin` around it, or shows it at `zoom` moved by `pan`.
    pub fn new(picture: (f32, f32), room: (f32, f32), margin: f32, zoom: Option<f32>, pan: (f32, f32)) -> Self {
        let fit = ((room.0 - 2. * margin) / picture.0).min((room.1 - 2. * margin) / picture.1).max(0.01);
        let scale = zoom.unwrap_or(fit);
        let pan = if zoom.is_some() { pan } else { (0., 0.) };
        Self { center: (room.0 / 2. + pan.0, room.1 / 2. + pan.1), scale, width: picture.0, height: picture.1 }
    }

    /// Left, top, width and height in the room.
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        let (w, h) = (self.width * self.scale, self.height * self.scale);
        (self.center.0 - w / 2., self.center.1 - h / 2., w, h)
    }

    /// A place in the room for a point in sequence pixels from the centre.
    pub fn out(&self, p: [f64; 2]) -> (f32, f32) {
        (self.center.0 + p[0] as f32 * self.scale, self.center.1 + p[1] as f32 * self.scale)
    }

    pub fn back(&self, x: f32, y: f32) -> [f64; 2] {
        [((x - self.center.0) / self.scale) as f64, ((y - self.center.1) / self.scale) as f64]
    }
}

/// The whole layer of a clip on the picture, also the part of it that is cut off: where a point of the layer, 0 to 1 in
/// each direction, lies in sequence pixels from the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    origin: [f64; 2],
    across: [f64; 2],
    down: [f64; 2],
    /// Its size before it was placed.
    pub size: [f64; 2],
}

impl Layer {
    /// `cut` is what is cut off at the left, top, right and bottom, in percent.
    pub fn new(b: &ClipBox, cut: [f64; 4]) -> Option<Self> {
        let [l, t, r, d] = cut.map(|c| (c / 100.).clamp(0., 1.));
        let (w, h) = (1. - l - r, 1. - t - d);
        if w < 0.001 || h < 0.001 {
            return None;
        }
        let c = b.corners;
        let across = [(c[1][0] - c[0][0]) / w, (c[1][1] - c[0][1]) / w];
        let down = [(c[3][0] - c[0][0]) / h, (c[3][1] - c[0][1]) / h];
        let origin = [c[0][0] - across[0] * l - down[0] * t, c[0][1] - across[1] * l - down[1] * t];
        Some(Self { origin, across, down, size: [b.size[0] / w, b.size[1] / h] })
    }

    pub fn out(&self, u: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|k| self.origin[k] + self.across[k] * u[0] + self.down[k] * u[1])
    }

    pub fn back(&self, p: [f64; 2]) -> [f64; 2] {
        let (a, b) = (self.across, self.down);
        let det = a[0] * b[1] - a[1] * b[0];
        if det.abs() < 1e-9 {
            return [0.; 2];
        }
        let d = [p[0] - self.origin[0], p[1] - self.origin[1]];
        [(d[0] * b[1] - d[1] * b[0]) / det, (a[0] * d[1] - a[1] * d[0]) / det]
    }
}

/// The settings that cut a clip off, in this order: top, right, bottom, left.
pub const CUT: [&str; 4] = ["crop_top", "crop_right", "crop_bottom", "crop_left"];

/// What is cut off at the left, top, right and bottom of a clip at one of its frames, in percent.
pub fn cut_of(c: &Clip, at: f64, fps: f64) -> [f64; 4] {
    [CUT[3], CUT[0], CUT[1], CUT[2]].map(|key| TRANSFORM.value(&c.transform, key, at, fps).num())
}

/// True for a clip whose box on the picture is its whole layer, so that a place on the layer can be read from it.
pub fn is_layer(c: &Clip) -> bool {
    matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_the_layer_is_found_under_what_is_cut_off() {
        // A picture of 400 by 200 of which a quarter is cut off at the left: what is left lies at the right.
        let b = ClipBox { corners: [[-100., -100.], [200., -100.], [200., 100.], [-100., 100.]], anchor: [0., 0.], size: [300., 200.] };
        let l = Layer::new(&b, [25., 0., 0., 0.]).unwrap();
        assert_eq!(l.size, [400., 200.]);
        assert_eq!(l.out([0., 0.]), [-200., -100.]);
        assert_eq!(l.out([1., 1.]), [200., 100.]);
        assert_eq!(l.back([0., 0.]), [0.5, 0.5]);
        assert!(Layer::new(&b, [60., 0., 40., 0.]).is_none());
    }
}
