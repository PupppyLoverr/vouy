//! Glass and blur of layers.

use vds_doc::{Color, Effect, GlassEffect, MAX_BLUR, Node, NodeId, NodeKind, Paint, PaintKind, ProgressiveBlur};

use super::check_layers;
use crate::editor::{EditError, EditResult, Editor, edit_each};

/// A named look for the glass effect.
#[derive(Clone, Debug, PartialEq)]
pub struct GlassPreset {
    pub name: &'static str,
    pub glass: GlassEffect,
}

const fn preset(name: &'static str, values: [f32; 7]) -> GlassPreset {
    toned(name, values, Color { r: 1., g: 1., b: 1., a: 0. }, 0.)
}

const fn toned(name: &'static str, values: [f32; 7], tint: Color, adapt: f32) -> GlassPreset {
    let [light_angle, light_intensity, refraction, depth, dispersion, frost, splay] = values;
    GlassPreset { name, glass: GlassEffect { light_angle, light_intensity, refraction, depth, dispersion, frost, splay, tint, adapt, visible: true } }
}

/// Angle, light, refraction, depth, dispersion, frost, splay, then tint and adapt.
pub const GLASS_PRESETS: [GlassPreset; 8] = [
    preset("Clear", [225., 0.8, 0.75, 22., 0.08, 0., 0.1]),
    preset("Frosted", [225., 0.7, 0.55, 18., 0., 18., 0.3]),
    preset("Thick", [225., 0.9, 1., 48., 0.15, 3., 0.35]),
    preset("Bubble", [240., 1., 0.9, 400., 0.1, 0., 0.05]),
    preset("Prism", [215., 0.75, 0.9, 30., 1., 0., 0.15]),
    preset("Subtle", [225., 0.4, 0.3, 10., 0., 8., 0.]),
    toned("Pill", [225., 0.85, 0.5, 36., 0.05, 6., 0.25], Color { r: 1., g: 1., b: 1., a: 0.08 }, 0.35),
    toned("Dark", [225., 0.55, 0.6, 20., 0., 16., 0.2], Color { r: 0.04, g: 0.04, b: 0.06, a: 0.35 }, 0.7),
];

/// The most opacity `make_glass` leaves a fill, because a fill lies on top of the glass.
pub const GLASS_FILL: f32 = 0.2;

/// Whether `make_glass` can do something with a layer.
pub fn takes_glass(n: &Node) -> bool {
    let k = &n.kind;
    !matches!(k, NodeKind::Page { .. } | NodeKind::Group | NodeKind::Line | NodeKind::Unknown { .. }) && !k.is_board_item()
}

pub(super) fn thin(fills: &mut [Paint]) {
    for p in fills.iter_mut().filter(|p| p.visible) {
        match &mut p.kind {
            PaintKind::Solid(c) => (c.a, p.opacity) = ((c.a * p.opacity).min(GLASS_FILL), 1.),
            _ => p.opacity = p.opacity.min(GLASS_FILL),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlurKind {
    Layer,
    Background,
}

fn put(effects: &mut Vec<Effect>, same: impl Fn(&Effect) -> bool, new: Option<Effect>) {
    let at = effects.iter().position(&same).unwrap_or(effects.len());
    effects.retain(|e| !same(e));
    if let Some(e) = new {
        effects.insert(at, e);
    }
}

pub(super) fn put_glass(effects: &mut Vec<Effect>, glass: Option<&GlassEffect>) {
    put(effects, |e| matches!(e, Effect::Glass(_)), glass.map(|g| Effect::Glass(g.clamped())));
}

fn checked(glass: &GlassEffect) -> EditResult {
    let g = glass;
    let numbers = [g.light_angle, g.light_intensity, g.refraction, g.depth, g.dispersion, g.frost, g.splay, g.adapt, g.tint.r, g.tint.g, g.tint.b, g.tint.a];
    if numbers.iter().all(|v| v.is_finite()) { Ok(()) } else { Err(EditError::invalid("The glass has a value that is not a number.")) }
}

impl Editor {
    /// Gives each layer this glass in place of the one it has, or takes the glass away with `None`.
    /// Values outside their range are limited. Returns whether anything changed.
    pub fn set_glass(&mut self, ids: &[NodeId], glass: Option<&GlassEffect>) -> EditResult<bool> {
        check_layers(&self.doc, ids)?;
        if let Some(g) = glass {
            checked(g)?;
        }
        self.edit_nodes(ids, |n| put_glass(&mut n.effects, glass))
    }

    /// Gives layers glass that can be seen: the effect, unless they have it already, and thin fills.
    pub fn make_glass(&mut self, ids: &[NodeId]) -> EditResult<bool> {
        check_layers(&self.doc, ids)?;
        let ids: Vec<NodeId> = ids.iter().copied().filter(|id| self.doc.get(*id).is_some_and(takes_glass)).collect();
        if ids.is_empty() {
            return Err(EditError::invalid("Select a shape, a frame or a text to make it glass."));
        }
        self.edit_nodes(&ids, |n| {
            let old = n.effects.iter().find_map(|e| if let Effect::Glass(g) = e { Some(g.clone()) } else { None });
            put_glass(&mut n.effects, Some(&GlassEffect { visible: true, ..old.unwrap_or_default() }));
            match &mut n.kind {
                NodeKind::Text(t) => {
                    thin(&mut t.style.fills);
                    t.runs.iter_mut().for_each(|r| thin(&mut r.style.fills));
                }
                _ => thin(&mut n.fills),
            }
        })
    }

    /// [`Editor::set_glass`] while a value is dragged. [`Editor::commit_live`] makes it one undo
    /// step, [`Editor::cancel_live`] takes it back.
    pub fn preview_glass(&mut self, ids: &[NodeId], glass: &GlassEffect) -> EditResult {
        check_layers(&self.doc, ids)?;
        checked(glass)?;
        self.preview(|doc, edit| edit_each(doc, edit, ids, &mut |n| put_glass(&mut n.effects, Some(glass))));
        Ok(())
    }

    /// The glass of a layer.
    pub fn glass(&self, id: NodeId) -> Option<&GlassEffect> {
        self.doc.get(id)?.effects.iter().find_map(|e| match e {
            Effect::Glass(g) => Some(g),
            _ => None,
        })
    }

    /// Sets the layer blur or background blur of each layer in place of the ones it has. A radius
    /// of 0, with no start radius either, takes the blur away.
    pub fn set_blur(&mut self, ids: &[NodeId], kind: BlurKind, radius: f32, progressive: Option<ProgressiveBlur>) -> EditResult<bool> {
        let new = self.blur(ids, kind, radius, progressive)?;
        self.edit_nodes(ids, |n| put(&mut n.effects, |e| is_blur(e, kind), new.clone()))
    }

    /// [`Editor::set_blur`] while a value is dragged, see [`Editor::preview_glass`].
    pub fn preview_blur(&mut self, ids: &[NodeId], kind: BlurKind, radius: f32, progressive: Option<ProgressiveBlur>) -> EditResult {
        let new = self.blur(ids, kind, radius, progressive)?;
        self.preview(|doc, edit| edit_each(doc, edit, ids, &mut |n| put(&mut n.effects, |e| is_blur(e, kind), new.clone())));
        Ok(())
    }

    fn blur(&self, ids: &[NodeId], kind: BlurKind, radius: f32, progressive: Option<ProgressiveBlur>) -> EditResult<Option<Effect>> {
        check_layers(&self.doc, ids)?;
        let numbers = progressive.map_or([0.; 5], |p| [p.start.x, p.start.y, p.end.x, p.end.y, p.start_radius]);
        if !radius.is_finite() || numbers.iter().any(|v| !v.is_finite()) {
            return Err(EditError::invalid("The blur has a value that is not a number."));
        }
        let (radius, progressive) = (radius.clamp(0., MAX_BLUR), progressive.map(ProgressiveBlur::clamped));
        let new = match kind {
            BlurKind::Layer => Effect::LayerBlur { radius, visible: true, progressive },
            BlurKind::Background => Effect::BackgroundBlur { radius, visible: true, progressive },
        };
        Ok(Some(new).filter(|e| e.blur_radius() > 0.))
    }
}

fn is_blur(e: &Effect, kind: BlurKind) -> bool {
    match kind {
        BlurKind::Layer => matches!(e, Effect::LayerBlur { .. }),
        BlurKind::Background => matches!(e, Effect::BackgroundBlur { .. }),
    }
}

#[cfg(test)]
mod tests {
    use vds_doc::Vec2;

    use super::super::testing::{editor, rect};
    use super::*;

    fn card() -> (Editor, NodeId) {
        let mut e = editor();
        let page = e.page();
        let id = rect(&mut e, page, 0., 0., 100., 80.);
        (e, id)
    }

    #[test]
    fn presets_are_in_range_and_clearly_different() {
        let names: Vec<_> = GLASS_PRESETS.iter().map(|p| p.name).collect();
        assert_eq!(names, ["Clear", "Frosted", "Thick", "Bubble", "Prism", "Subtle", "Pill", "Dark"]);
        for (i, p) in GLASS_PRESETS.iter().enumerate() {
            assert_eq!(p.glass.clamped(), p.glass, "{}", p.name);
            for q in &GLASS_PRESETS[i + 1..] {
                let (a, b) = (&p.glass, &q.glass);
                let far = [
                    (a.refraction - b.refraction).abs() / 0.2,
                    (a.depth - b.depth).abs() / 15.,
                    (a.dispersion - b.dispersion).abs() / 0.3,
                    (a.frost - b.frost).abs() / 8.,
                    (a.tint.a - b.tint.a).abs() / 0.2,
                ];
                assert!(far.iter().any(|v| *v >= 1.), "{} and {}", p.name, q.name);
            }
        }
    }

    #[test]
    fn glass_is_one_undo_step_and_replaces_itself() {
        let (mut e, id) = card();
        let before = e.node(id).unwrap().clone();
        assert!(e.set_glass(&[id], Some(&GLASS_PRESETS[0].glass)).unwrap());
        assert!(!e.set_glass(&[id], Some(&GLASS_PRESETS[0].glass)).unwrap());
        assert!(e.set_glass(&[id], Some(&GLASS_PRESETS[1].glass)).unwrap());
        assert_eq!(e.node(id).unwrap().effects.len(), 1);
        assert_eq!(e.glass(id), Some(&GLASS_PRESETS[1].glass));
        e.undo().unwrap();
        assert_eq!(e.glass(id), Some(&GLASS_PRESETS[0].glass));
        e.undo().unwrap();
        assert_eq!(*e.node(id).unwrap(), before);
        e.redo().unwrap();
        assert!(e.set_glass(&[id], None).unwrap());
        assert!(e.node(id).unwrap().effects.is_empty());
    }

    #[test]
    fn merged_glass_is_one_shape_and_one_undo_step() {
        let (mut e, a) = card();
        let page = e.page();
        let b = rect(&mut e, page, 80., 20., 100., 80.);
        e.set_glass(&[b], Some(&GLASS_PRESETS[6].glass)).unwrap();
        let steps = e.steps();
        let id = e.merge_glass(&[a, b]).unwrap();
        assert_eq!(e.steps(), steps + 1);
        assert_eq!(e.glass(id), Some(&GLASS_PRESETS[6].glass));
        assert_eq!(e.node(id).unwrap().children, [a, b]);
        e.undo().unwrap();
        assert!(e.doc.get(id).is_none());
        assert!(e.glass(a).is_none());
    }

    #[test]
    fn glass_from_before_tint_and_adapt_still_opens() {
        let old = r#"{"light_angle":225.0,"light_intensity":0.7,"refraction":0.7,"depth":20.0,"dispersion":0.15,"frost":4.0,"splay":0.15,"visible":true}"#;
        assert_eq!(serde_json::from_str::<GlassEffect>(old).unwrap(), GlassEffect::default());
    }

    #[test]
    fn made_glass_can_be_seen_and_keeps_what_was_set() {
        let (mut e, id) = card();
        let before = e.node(id).unwrap().clone();
        assert!(e.make_glass(&[id]).unwrap());
        assert_eq!(e.glass(id), Some(&GlassEffect::default()));
        let PaintKind::Solid(c) = e.node(id).unwrap().fills[0].kind else { panic!() };
        assert_eq!(c.a, GLASS_FILL);
        assert!(!e.make_glass(&[id]).unwrap(), "nothing more to do");
        e.undo().unwrap();
        assert_eq!(*e.node(id).unwrap(), before);

        let hidden = GlassEffect { visible: false, ..GLASS_PRESETS[4].glass.clone() };
        e.set_glass(&[id], Some(&hidden)).unwrap();
        e.edit_nodes(&[id], |n| n.fills = vec![Paint { opacity: 0.1, ..Paint::solid(vds_doc::Color::WHITE) }]).unwrap();
        e.make_glass(&[id]).unwrap();
        assert_eq!(e.glass(id), Some(&GLASS_PRESETS[4].glass));
        let PaintKind::Solid(c) = e.node(id).unwrap().fills[0].kind else { panic!() };
        assert_eq!(c.a, 0.1);
        let group = e.group(&[id]).unwrap();
        assert!(e.make_glass(&[group]).is_err() && e.make_glass(&[]).is_err() && e.make_glass(&[NodeId(9999)]).is_err());
    }

    #[test]
    fn values_are_limited_and_nonsense_is_refused() {
        let (mut e, id) = card();
        let wild = GlassEffect { splay: 7., refraction: -2., frost: 1e20, ..Default::default() };
        e.set_glass(&[id], Some(&wild)).unwrap();
        let g = e.glass(id).unwrap();
        assert_eq!((g.splay, g.refraction), (1., 0.));
        assert_eq!(*g, wild.clamped());
        let nan = GlassEffect { splay: f32::NAN, ..Default::default() };
        assert!(e.set_glass(&[id], Some(&nan)).is_err());
        assert!(e.preview_glass(&[id], &nan).is_err());
        assert!(e.set_glass(&[NodeId(9999)], None).is_err());
        assert!(e.set_blur(&[id], BlurKind::Layer, f32::INFINITY, None).is_err());
        let p = ProgressiveBlur { start_radius: f32::NAN, ..ProgressiveBlur::DOWN };
        assert!(e.set_blur(&[id], BlurKind::Background, 4., Some(p)).is_err());
    }

    #[test]
    fn a_drag_is_one_step_and_can_be_taken_back() {
        let (mut e, id) = card();
        for i in 1..5 {
            e.preview_glass(&[id], &GlassEffect { depth: i as f32 * 10., ..Default::default() }).unwrap();
        }
        assert_eq!(e.glass(id).unwrap().depth, 40.);
        e.commit_live();
        e.undo().unwrap();
        assert_eq!(e.glass(id), None);
        e.preview_blur(&[id], BlurKind::Layer, 12., Some(ProgressiveBlur::DOWN)).unwrap();
        assert_eq!(e.node(id).unwrap().effects[0].blur_radius(), 12.);
        e.cancel_live();
        assert!(e.node(id).unwrap().effects.is_empty());
    }

    #[test]
    fn blurs_of_both_kinds_live_side_by_side() {
        let (mut e, id) = card();
        let p = ProgressiveBlur { start: Vec2::new(0., 0.), end: Vec2::new(1., 1.), start_radius: 3. };
        e.set_blur(&[id], BlurKind::Layer, 8., None).unwrap();
        e.set_blur(&[id], BlurKind::Background, 0., Some(p)).unwrap();
        e.set_blur(&[id], BlurKind::Layer, 6., Some(p)).unwrap();
        let effects = &e.node(id).unwrap().effects;
        assert!(matches!(
            effects[..],
            [Effect::LayerBlur { radius: 6., progressive: Some(_), .. }, Effect::BackgroundBlur { radius: 0., progressive: Some(_), .. }]
        ));
        e.set_blur(&[id], BlurKind::Layer, 0., None).unwrap();
        assert_eq!(e.node(id).unwrap().effects.len(), 1);
    }
}
