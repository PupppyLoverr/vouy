//! Shows the canvas as people with a weak or missing color see it. The design and its export stay as they are.

use std::sync::OnceLock;

use gpui::Context;

use crate::canvas::tiles::Tiles;
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Vision {
    #[default]
    Full,
    NoRed,
    NoGreen,
    NoBlue,
    Gray,
}

type Matrix = [[f32; 3]; 3];

impl Vision {
    /// How the light of red, green and blue mixes, after Machado, Oliveira and Fernandes (2009).
    fn matrix(self) -> Option<Matrix> {
        Some(match self {
            Vision::Full => return None,
            Vision::NoRed => [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
            Vision::NoGreen => [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]],
            Vision::NoBlue => [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]],
            Vision::Gray => [[0.2126, 0.7152, 0.0722]; 3],
        })
    }

    fn says(self) -> &'static str {
        match self {
            Vision::Full => "All colors show as they are.",
            Vision::NoRed => "The canvas shows what people without red see. About 1 man in 100.",
            Vision::NoGreen => "The canvas shows what people without green see. About 1 man in 80.",
            Vision::NoBlue => "The canvas shows what people without blue see. It is rare.",
            Vision::Gray => "The canvas shows only light and dark.",
        }
    }
}

struct Curves {
    linear: [f32; 256],
    bytes: Vec<u8>,
}

fn curves() -> &'static Curves {
    static CURVES: OnceLock<Curves> = OnceLock::new();
    CURVES.get_or_init(|| Curves {
        linear: std::array::from_fn(|i| {
            let v = i as f32 / 255.;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        }),
        bytes: (0..4096)
            .map(|i| {
                let v = i as f32 / 4095.;
                let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
                (v * 255.).round() as u8
            })
            .collect(),
    })
}

/// Changes RGBA pixels in place.
pub fn see(pixels: &mut [u8], vision: Vision) {
    let Some(m) = vision.matrix() else { return };
    let curves = curves();
    let mut last = ([0u8; 3], [0u8; 3]);
    for p in pixels.as_chunks_mut::<4>().0 {
        let from = [p[0], p[1], p[2]];
        if from != last.0 {
            let light = from.map(|v| curves.linear[v as usize]);
            let to = m.map(|row| {
                let v = row[0] * light[0] + row[1] * light[1] + row[2] * light[2];
                curves.bytes[(v.clamp(0., 1.) * 4095.).round() as usize]
            });
            last = (from, to);
        }
        // The pixels are multiplied with their alpha, and no color may be above it.
        let alpha = p[3];
        p[..3].copy_from_slice(&last.1.map(|v| v.min(alpha)));
    }
}

impl Workspace {
    pub fn see_as(&mut self, vision: Vision, cx: &mut Context<Self>) {
        self.extra.vision = vision;
        self.draw_as(vision);
        self.hint(vision.says(), cx);
    }

    /// Draws the canvas with these colors from now on.
    pub fn draw_as(&mut self, vision: Vision) {
        let mut fresh = Tiles::new();
        fresh.vision = vision;
        fresh.round = self.tiles.round;
        let old = std::mem::replace(&mut self.tiles, fresh);
        self.tiles.discard(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whites_stay_and_red_and_green_meet() {
        for vision in [Vision::NoRed, Vision::NoGreen, Vision::NoBlue, Vision::Gray] {
            let mut p = [255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 0];
            see(&mut p, vision);
            assert!(p[..3].iter().all(|v| *v > 252), "{vision:?} {p:?}");
            assert_eq!(p[4..], [0, 0, 0, 255, 0, 0, 0, 0]);
        }
        let apart = |vision| {
            let mut p = [200, 60, 40, 255, 90, 120, 30, 255];
            see(&mut p, vision);
            (0..3).map(|i| p[i].abs_diff(p[i + 4]) as u32).sum::<u32>()
        };
        assert!(apart(Vision::NoGreen) < apart(Vision::Full) / 2);
        let mut p = [10, 200, 30, 255];
        see(&mut p, Vision::Gray);
        assert!(p[0] == p[1] && p[1] == p[2]);
    }
}
