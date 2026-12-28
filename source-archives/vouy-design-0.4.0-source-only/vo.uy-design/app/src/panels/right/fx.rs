//! The numbers of effects, stroke details and pictures. `Prop::Fx` holds one of these.

use vouy_design_core::doc::*;
use vouy_design_core::ops::LookChange;

/// The `u8` is the place in the effect list of the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FxProp {
    /// The stroke width of one side, clockwise from the top.
    Side(u8),
    Smoothing,
    DashGap,
    BlurStart(u8),
    Glass(u8, GlassPart),
    NoiseSize(u8),
    NoiseDensity(u8),
    NoiseOpacity(u8),
    TextureSize(u8),
    TextureRadius(u8),
    TileScale,
    /// One of [`ADJUSTMENTS`].
    Adjust(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlassPart {
    Angle,
    Light,
    Refraction,
    Depth,
    Dispersion,
    Frost,
    Splay,
    Adapt,
}

pub const ADJUSTMENTS: [&str; 7] = ["Exposure", "Contrast", "Saturation", "Temperature", "Tint", "Highlights", "Shadows"];

fn adjustment(a: &mut ImageAdjust, i: u8) -> &mut f32 {
    match i {
        0 => &mut a.exposure,
        1 => &mut a.contrast,
        2 => &mut a.saturation,
        3 => &mut a.temperature,
        4 => &mut a.tint,
        5 => &mut a.highlights,
        _ => &mut a.shadows,
    }
}

fn glass_part(g: &mut GlassEffect, part: GlassPart) -> &mut f32 {
    match part {
        GlassPart::Angle => &mut g.light_angle,
        GlassPart::Light => &mut g.light_intensity,
        GlassPart::Refraction => &mut g.refraction,
        GlassPart::Depth => &mut g.depth,
        GlassPart::Dispersion => &mut g.dispersion,
        GlassPart::Frost => &mut g.frost,
        GlassPart::Splay => &mut g.splay,
        GlassPart::Adapt => &mut g.adapt,
    }
}

/// The picture a layer shows: its topmost visible one, the same that `Editor::picture` finds.
pub fn picture_of(n: &Node) -> Option<(&str, ImageScaleMode, &ImageProps)> {
    super::paints(n, false).iter().rev().filter(|p| p.visible).find_map(|p| match &p.kind {
        PaintKind::Image { image_ref, scale_mode, props } => Some((image_ref.as_str(), *scale_mode, props)),
        _ => None,
    })
}

fn edit_picture(n: &mut Node, f: impl FnOnce(&mut ImageProps)) {
    super::edit_paints(n, false, |list| {
        let props = list.iter_mut().rev().filter(|p| p.visible).find_map(|p| match &mut p.kind {
            PaintKind::Image { props, .. } => Some(props),
            _ => None,
        });
        if let Some(props) = props {
            f(props);
        }
    });
}

/// The first and, for noise of two colours, the second colour of an effect.
pub fn effect_color(e: &mut Effect, second: bool) -> Option<&mut Color> {
    match (e, second) {
        (Effect::DropShadow { color, .. } | Effect::InnerShadow { color, .. }, false) => Some(color),
        (Effect::Noise(NoiseEffect { mode: NoiseMode::Mono { color } | NoiseMode::Duo { color, .. }, .. }), false) => Some(color),
        (Effect::Noise(NoiseEffect { mode: NoiseMode::Duo { secondary, .. }, .. }), true) => Some(secondary),
        (Effect::Glass(g), false) => Some(&mut g.tint),
        _ => None,
    }
}

pub fn color_in(n: &Node, i: u8, second: bool) -> Option<Color> {
    effect_color(&mut n.effects.get(i as usize)?.clone(), second).copied()
}

impl FxProp {
    /// Shares are shown in percent.
    fn factor(self) -> f32 {
        if self.unit() == "%" || matches!(self, Self::Adjust(_)) { 100. } else { 1. }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::Glass(_, GlassPart::Angle) => "°",
            Self::Glass(_, GlassPart::Depth | GlassPart::Frost) => "",
            Self::Smoothing | Self::Glass(..) | Self::NoiseDensity(_) | Self::NoiseOpacity(_) | Self::TileScale => "%",
            _ => "",
        }
    }

    pub fn read(self, n: &Node) -> Option<f32> {
        let effect = |i: u8| n.effects.get(i as usize);
        let raw = match self {
            Self::Side(i) => n.stroke.side_weights.map_or(n.stroke.weight, |s| s[i as usize]),
            Self::Smoothing => n.corner_smoothing,
            Self::DashGap => match n.stroke.dashes[..] {
                [] => return None,
                [dash] => dash,
                [_, gap, ..] => gap,
            },
            Self::BlurStart(i) => match effect(i)? {
                Effect::LayerBlur { progressive: Some(p), .. } | Effect::BackgroundBlur { progressive: Some(p), .. } => p.start_radius,
                _ => return None,
            },
            Self::Glass(i, part) => match effect(i)? {
                Effect::Glass(g) => *glass_part(&mut g.clone(), part),
                _ => return None,
            },
            Self::NoiseSize(i) | Self::NoiseDensity(i) | Self::NoiseOpacity(i) => match (effect(i)?, self) {
                (Effect::Noise(e), Self::NoiseSize(_)) => e.size,
                (Effect::Noise(e), Self::NoiseDensity(_)) => e.density,
                (Effect::Noise(e), _) => e.opacity,
                _ => return None,
            },
            Self::TextureSize(i) | Self::TextureRadius(i) => match (effect(i)?, self) {
                (Effect::Texture(e), Self::TextureSize(_)) => e.size,
                (Effect::Texture(e), _) => e.radius,
                _ => return None,
            },
            Self::TileScale => picture_of(n)?.2.tile_scale,
            Self::Adjust(i) => *adjustment(&mut picture_of(n)?.2.adjust.clone(), i),
        };
        Some(raw * self.factor())
    }

    pub fn write(self, n: &mut Node, v: f32) {
        let v = v / self.factor();
        let share = v.clamp(0., 1.);
        let length = v.clamp(0., MAX_BLUR);
        match self {
            Self::Side(i) => LookChange::SideWeight(i as usize, v.clamp(0., 1e6)).apply(n),
            Self::Smoothing => LookChange::Smoothing(share).apply(n),
            Self::DashGap => {
                let gap = v.clamp(0., 1e6);
                match &mut n.stroke.dashes {
                    d if d.is_empty() => {}
                    d if d.len() == 1 => d.push(gap),
                    d => d[1] = gap,
                }
                // Without any gap the line is solid.
                if n.stroke.dashes.iter().skip(1).step_by(2).all(|g| *g <= 0.) {
                    n.stroke.dashes.clear();
                }
            }
            Self::TileScale => edit_picture(n, |p| p.tile_scale = v.clamp(ImageProps::TILE_SCALE.0, ImageProps::TILE_SCALE.1)),
            Self::Adjust(i) => edit_picture(n, |p| *adjustment(&mut p.adjust, i) = v.clamp(-1., 1.)),
            Self::BlurStart(i)
            | Self::Glass(i, _)
            | Self::NoiseSize(i)
            | Self::NoiseDensity(i)
            | Self::NoiseOpacity(i)
            | Self::TextureSize(i)
            | Self::TextureRadius(i) => match (n.effects.get_mut(i as usize), self) {
                (Some(Effect::LayerBlur { progressive: Some(p), .. } | Effect::BackgroundBlur { progressive: Some(p), .. }), Self::BlurStart(_)) => {
                    p.start_radius = length;
                }
                (Some(Effect::Glass(g)), Self::Glass(_, part)) => {
                    *glass_part(g, part) = v;
                    *g = g.clamped();
                }
                (Some(Effect::Noise(e)), Self::NoiseSize(_)) => e.size = v.clamp(0.1, 100.),
                (Some(Effect::Noise(e)), Self::NoiseDensity(_)) => e.density = share,
                (Some(Effect::Noise(e)), Self::NoiseOpacity(_)) => e.opacity = share,
                (Some(Effect::Texture(e)), Self::TextureSize(_)) => e.size = v.clamp(0.1, 1000.),
                (Some(Effect::Texture(e)), Self::TextureRadius(_)) => e.radius = length,
                _ => {}
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::design::effects::{KINDS, new_effect};
    use super::*;

    #[test]
    fn every_value_can_be_written_and_read_back() {
        let mut n = Node::rectangle(NodeId(1), Rect::new(0., 0., 10., 10.));
        n.effects = KINDS.map(new_effect).to_vec();
        for e in &mut n.effects {
            if let Effect::LayerBlur { progressive, .. } = e {
                *progressive = Some(ProgressiveBlur::DOWN);
            }
        }
        n.stroke.dashes = vec![4., 2.];
        n.fills.push(Paint {
            kind: PaintKind::Image { image_ref: "a".into(), scale_mode: ImageScaleMode::Tile, props: Default::default() },
            ..Paint::solid(Color::BLACK)
        });
        let at = |f: fn(&Effect) -> bool| n.effects.iter().position(f).unwrap() as u8;
        let glass = at(|e| matches!(e, Effect::Glass(_)));
        let noise = at(|e| matches!(e, Effect::Noise(_)));
        let texture = at(|e| matches!(e, Effect::Texture(_)));
        use GlassPart::*;
        let mut all = vec![FxProp::Side(2), FxProp::Smoothing, FxProp::DashGap, FxProp::BlurStart(at(|e| matches!(e, Effect::LayerBlur { .. })))];
        all.extend([Angle, Light, Refraction, Depth, Dispersion, Frost, Splay, Adapt].map(|p| FxProp::Glass(glass, p)));
        all.extend([FxProp::NoiseSize(noise), FxProp::NoiseDensity(noise), FxProp::NoiseOpacity(noise)]);
        all.extend([FxProp::TextureSize(texture), FxProp::TextureRadius(texture), FxProp::TileScale]);
        all.extend((0..7).map(FxProp::Adjust));
        for p in all {
            p.write(&mut n, 37.);
            assert!((p.read(&n).unwrap() - 37.).abs() < 0.01, "{p:?}");
            p.write(&mut n, -1e9);
            assert!(p.read(&n).is_none_or(|v| v.is_finite() && v >= -100.), "{p:?}");
            n.stroke.dashes = vec![4., 2.];
        }
        // A layer without any of these gives nothing and takes nothing.
        let bare = Node::rectangle(NodeId(1), Rect::new(0., 0., 10., 10.));
        for p in [FxProp::BlurStart(9), FxProp::Glass(0, Angle), FxProp::NoiseSize(3), FxProp::TextureSize(0), FxProp::TileScale, FxProp::Adjust(6)] {
            let mut n = bare.clone();
            p.write(&mut n, 5.);
            assert_eq!((p.read(&n), n), (None, bare.clone()), "{p:?}");
        }
    }
}
