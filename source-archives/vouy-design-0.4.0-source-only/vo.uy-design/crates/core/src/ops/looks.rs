//! Named gradients, mesh gradients, grain and textures, made of ordinary paints and effects.

use vds_doc::{BlendMode, Color, Effect, GradientStop, Node, NodeId, NodeKind, NoiseEffect, NoiseMode, Paint, PaintKind, TextureEffect, Vec2};

use super::check_layers;
use crate::editor::{EditError, EditResult, Editor};

/// A named gradient. `spots` lie on the gradient as soft rounds, which makes a mesh.
pub struct GradientPreset {
    pub name: &'static str,
    angle: f32,
    stops: &'static [&'static str],
    /// Centre x and y as shares of the layer box, reach, colour.
    spots: &'static [(f32, f32, f32, &'static str)],
    /// The grain that goes with it.
    pub grain: Option<&'static str>,
}

macro_rules! gradients {
    ($($name:literal $angle:literal $stops:tt $spots:tt $grain:expr),* $(,)?) => {
        &[$(GradientPreset { name: $name, angle: $angle, stops: &$stops, spots: &$spots, grain: $grain }),*]
    };
}

pub static GRADIENT_PRESETS: &[GradientPreset] = gradients![
    "Sunset" 45. ["FF8A5C", "F0468A", "7B3FE4"] [] None,
    "Ocean" 60. ["0EA5E9", "2563EB", "1E1B6B"] [] None,
    "Mint" 45. ["D9F99D", "34D399", "0D9488"] [] None,
    "Peach" 90. ["FFF1E6", "FFC9A9", "FF8E8E"] [] None,
    "Orchid" 30. ["F5D0FE", "C084FC", "6366F1"] [] None,
    "Graphite" 90. ["3F3F46", "18181B"] [] None,
    "Frost" 90. ["FFFFFF", "E4E9F7"] [] None,
    "Mesh dawn" 90. ["FFE8D6", "FFD6E8"] [(0.15, 0.2, 0.7, "FFB86B"), (0.85, 0.15, 0.65, "FF7AB6"), (0.7, 0.9, 0.75, "9B8CFF")] None,
    "Mesh lagoon" 90. ["DDF7F0", "D6E8FF"] [(0.1, 0.8, 0.7, "2DD4BF"), (0.8, 0.25, 0.7, "60A5FA"), (0.5, 0.05, 0.5, "A7F3D0")] None,
    "Mesh night" 90. ["0B1026", "17112E"] [(0.2, 0.15, 0.7, "3B4BD8"), (0.85, 0.7, 0.7, "8B2FC9"), (0.35, 1.0, 0.6, "0E7490")] None,
    "Grain sunset" 45. ["FFB36B", "E8507A", "5B2A9D"] [] Some("Film grain"),
    "Grain haze" 90. ["E9E4FF", "C7D2FE"] [(0.2, 0.3, 0.7, "A78BFA"), (0.85, 0.75, 0.7, "F9A8D4")] Some("Film grain"),
];

pub const GRAIN_PRESETS: [&str; 5] = ["Fine grain", "Film grain", "Speckle", "Paper", "Rough edge"];

/// The effect behind a name of [`GRAIN_PRESETS`].
pub fn grain_effect(name: &str) -> Option<Effect> {
    let noise = |mode, size, density, opacity, blend| Effect::Noise(NoiseEffect { mode, size, density, opacity, blend, seed: 7, visible: true });
    let texture = |size, radius| Effect::Texture(TextureEffect { size, radius, clip_to_shape: true, seed: 7, visible: true });
    Some(match GRAIN_PRESETS.iter().position(|p| p.eq_ignore_ascii_case(name))? {
        0 => noise(NoiseMode::Mono { color: Color::BLACK }, 1., 0.5, 0.12, BlendMode::Normal),
        1 => noise(NoiseMode::Duo { color: Color::BLACK, secondary: Color::WHITE }, 1., 0.9, 0.18, BlendMode::Overlay),
        2 => noise(NoiseMode::Multi, 2., 0.25, 0.3, BlendMode::Normal),
        3 => texture(3., 1.5),
        _ => texture(8., 6.),
    })
}

fn color(hex: &str) -> Color {
    Color::from_hex(hex).unwrap_or(Color::BLACK)
}

impl GradientPreset {
    pub fn find(name: &str) -> Option<&'static Self> {
        GRADIENT_PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(name))
    }

    /// The paints from back to front.
    pub fn paints(&self) -> Vec<Paint> {
        let gradient = |kind| Paint { kind, ..Paint::solid(Color::BLACK) };
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let reach = (sin.abs() + cos.abs()) / 2.;
        let from = Vec2::new(0.5 - cos * reach, 0.5 - sin * reach);
        let to = Vec2::new(0.5 + cos * reach, 0.5 + sin * reach);
        let handles = [from, to, Vec2::new(from.x - (to.y - from.y), from.y + (to.x - from.x))];
        let last = (self.stops.len() - 1).max(1) as f32;
        let stops = self.stops.iter().enumerate().map(|(i, c)| GradientStop { pos: i as f32 / last, color: color(c) }).collect();
        let mut out = vec![gradient(PaintKind::LinearGradient { handles, stops })];
        out.extend(self.spots.iter().map(|&(x, y, r, hex)| {
            let c = color(hex);
            let handles = [Vec2::new(x, y), Vec2::new(x + r, y), Vec2::new(x, y + r)];
            let stops = [(0., 1.), (0.45, 0.65), (1., 0.)].map(|(pos, a)| GradientStop { pos, color: c.with_alpha(a) }).to_vec();
            gradient(PaintKind::RadialGradient { handles, stops })
        }));
        out
    }
}

/// Puts the grain or texture in place of the one of its kind, or takes both away with `None`.
pub fn put_grain(effects: &mut Vec<Effect>, grain: Option<Effect>) {
    let is = |e: &Effect| matches!(e, Effect::Noise(_) | Effect::Texture(_));
    match grain {
        Some(new) => {
            let same = |e: &Effect| std::mem::discriminant(e) == std::mem::discriminant(&new);
            match effects.iter().position(same) {
                Some(at) => effects[at] = new,
                None => effects.push(new),
            }
        }
        None => effects.retain(|e| !is(e)),
    }
}

fn takes_paint(n: &Node) -> bool {
    !matches!(n.kind, NodeKind::Page { .. } | NodeKind::Group | NodeKind::Connector(_))
}

impl Editor {
    /// Fills each layer with a gradient preset, or with `stroke` makes it the border. One undo step.
    pub fn apply_gradient(&mut self, ids: &[NodeId], name: &str, stroke: bool) -> EditResult<bool> {
        check_layers(&self.doc, ids)?;
        let preset = GradientPreset::find(name).ok_or_else(|| EditError::invalid("There is no gradient with that name."))?;
        let paints = preset.paints();
        let grain = preset.grain.and_then(grain_effect);
        self.edit_nodes(ids, |n| {
            if !takes_paint(n) {
                return;
            }
            if stroke {
                n.stroke.paints = paints.clone();
                if n.stroke.weight <= 0. {
                    n.stroke.weight = 2.;
                }
            } else if let NodeKind::Text(t) = &mut n.kind {
                t.style.fills = paints.clone();
                t.runs.iter_mut().for_each(|r| r.style.fills = paints.clone());
            } else if !matches!(n.kind, NodeKind::Line) {
                n.fills = paints.clone();
                if grain.is_some() {
                    put_grain(&mut n.effects, grain.clone());
                }
            }
        })
    }

    /// Gives each layer a grain or texture, or takes them away with `None`. One undo step.
    pub fn apply_grain(&mut self, ids: &[NodeId], name: Option<&str>) -> EditResult<bool> {
        check_layers(&self.doc, ids)?;
        let grain = match name {
            Some(name) => Some(grain_effect(name).ok_or_else(|| EditError::invalid("There is no grain with that name."))?),
            None => None,
        };
        self.edit_nodes(ids, |n| {
            if takes_paint(n) {
                put_grain(&mut n.effects, grain.clone());
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::Rect;

    #[test]
    fn presets_change_one_step_and_refuse_unknown_names() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = e.insert(Node::frame(NodeId(0), Rect::new(0., 0., 100., 100.)), page, None).unwrap();
        let before = e.node(id).unwrap().clone();
        for p in GRADIENT_PRESETS {
            assert!(!p.paints().is_empty() && p.grain.is_none_or(|g| grain_effect(g).is_some()), "{}", p.name);
        }
        e.apply_gradient(&[id], "grain haze", false).unwrap();
        assert_eq!(e.node(id).unwrap().fills.len(), 3);
        assert!(matches!(e.node(id).unwrap().effects[..], [Effect::Noise(_)]));
        e.undo().unwrap();
        assert_eq!(e.node(id).unwrap(), &before);
        e.apply_gradient(&[id], "Ocean", true).unwrap();
        assert_eq!((e.node(id).unwrap().stroke.paints.len(), e.node(id).unwrap().stroke.weight), (1, before.stroke.weight.max(1.)));
        for name in GRAIN_PRESETS {
            e.apply_grain(&[id], Some(name)).unwrap();
        }
        assert_eq!(e.node(id).unwrap().effects.len(), 2, "one noise and one texture");
        e.apply_grain(&[id], None).unwrap();
        assert!(e.node(id).unwrap().effects.is_empty());
        assert!(e.apply_gradient(&[id], "none such", false).is_err());
        assert!(e.apply_grain(&[id], Some("none such")).is_err());
    }
}
