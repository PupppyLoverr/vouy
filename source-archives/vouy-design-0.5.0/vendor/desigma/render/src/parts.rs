//! Single parts of a layer as pixels, for exporters that write the rest as vectors.

use crate::geom::node_shape;
use crate::{effects, fx, paint, text, ts_scale, Renderer, Root};
use tiny_skia as sk;
use vds_doc::{shown_effects, Document, Effect, Node, NodeKind, NoiseEffect, Paint, Vec2};

/// What [`render_effect`] draws.
#[derive(Clone, Copy)]
pub enum EffectPart<'a> {
    /// The drop shadows that go on under the layer.
    ShadowsUnder,
    /// The drop shadows that stop at its outline.
    ShadowsAround,
    InnerShadows,
    Noise(&'a NoiseEffect),
}

/// Draws one part of the effects of `n` without the layer itself. `ts` maps the space of the layer
/// to pixels, `grid` that of the whole drawing.
pub fn render_effect(doc: &Document, n: &Node, ts: sk::Transform, grid: sk::Transform, part: EffectPart, pm: &mut sk::Pixmap) {
    effects::set_grid_origin(&grid);
    let r = Renderer::new(doc, None, Root::Part);
    let scale = ts_scale(&ts);
    let shape = node_shape(doc, n, 0.15 / scale);
    let lines = match &n.kind {
        NodeKind::Text(t) => Some(text::layout(t, n.size)),
        _ => None,
    };
    let bb = r.bbox(n, &ts);
    let solid = shown_effects(&n.effects).any(|e| matches!(e, Effect::Glass(g) if g.visible));
    let sil = |pm: &mut sk::Pixmap, dx: f32, dy: f32, grow: f32, opaque: bool| {
        r.draw_silhouette(n, ts, shape.as_ref(), lines.as_deref(), pm, dx, dy, grow, opaque || solid);
    };
    let sil_at = |pm: &mut sk::Pixmap, at: sk::Transform, grow: f32, opaque: bool| {
        r.draw_silhouette(n, ts.post_concat(at), shape.as_ref(), lines.as_deref(), pm, 0.0, 0.0, grow, opaque || solid);
    };
    if let EffectPart::Noise(e) = part {
        fx::noise(pm, None, bb, scale, e, 1.0, &sil);
        return;
    }
    for e in shown_effects(&n.effects) {
        match (e, part) {
            (Effect::DropShadow { color, offset, radius, spread, visible: true, show_behind }, EffectPart::ShadowsUnder | EffectPart::ShadowsAround)
                if *show_behind == matches!(part, EffectPart::ShadowsUnder) =>
            {
                if effects::is_wide(*radius, scale) {
                    let kind = effects::Kind::Drop { show_behind: *show_behind };
                    effects::wide_shadow(pm, None, bb, scale, color, *offset, *radius, *spread, kind, 1.0, &sil_at);
                } else {
                    effects::drop_shadow(pm, None, bb, scale, color, *offset, *radius, *spread, *show_behind, 1.0, &sil);
                }
            }
            (Effect::InnerShadow { color, offset, radius, spread, visible: true }, EffectPart::InnerShadows) => {
                if effects::is_wide(*radius, scale) {
                    effects::wide_shadow(pm, None, bb, scale, color, *offset, *radius, *spread, effects::Kind::Inner, 1.0, &sil_at);
                } else {
                    effects::inner_shadow(pm, None, bb, scale, color, *offset, *radius, *spread, 1.0, &sil);
                }
            }
            _ => {}
        }
    }
}

/// Covers all of `pm` with `paint` as a layer of `size` has it. `margin` is how far past the layer it is wanted.
pub fn render_paint(doc: &Document, paint: &Paint, size: Vec2, ts: sk::Transform, alpha: f32, margin: f32, pm: &mut sk::Pixmap) {
    let Some(back) = ts.invert() else { return };
    let (w, h) = (pm.width(), pm.height());
    let b = crate::transformed_bounds(&back, -2.0, -2.0, w as f32 + 4.0, h as f32 + 4.0);
    let Some(all) = sk::Rect::from_ltrb(b.0, b.1, b.2, b.3) else { return };
    let path = sk::PathBuilder::from_rect(all);
    let normal = Paint { blend: vds_doc::BlendMode::Normal, ..paint.clone() };
    paint::with_paint(&paint::PaintEnv { doc }, &normal, size, &ts, alpha, margin, (w, h), |p| pm.fill_path(&path, p, sk::FillRule::Winding, ts, None));
}
