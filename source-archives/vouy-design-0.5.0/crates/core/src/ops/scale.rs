//! Scaling layers with everything in them, as opposed to resizing their boxes.

use vds_doc::{
    Affine, Document, Effect, ImageProps, LayoutGrid, LineHeight, MAX_BLUR, Node, NodeId, NodeKind, Paint, PaintKind, Path, PathCmd, TextProps, TextStyle,
    Vec2, resolve_node,
};
use vds_engine::edit::Edit;
use vds_engine::layout;

use super::*;
use crate::editor::{EditError, EditResult, Editor, node_bounds, refit_text};

/// Smallest and largest factor of one scale.
pub const SCALE_RANGE: (f32, f32) = (0.01, 100.);
const MAX_LENGTH: f32 = 1e6;
/// The largest font size of the file format.
const MAX_FONT: f32 = 10_000.;
const MIN_FONT: f32 = 0.1;

/// Variables of these properties are numbers and would undo a scale.
const NUMBERS: [&str; 20] = [
    "width",
    "height",
    "topLeftRadius",
    "topRightRadius",
    "bottomRightRadius",
    "bottomLeftRadius",
    "strokeWeight",
    "strokeTopWeight",
    "strokeRightWeight",
    "strokeBottomWeight",
    "strokeLeftWeight",
    "itemSpacing",
    "counterAxisSpacing",
    "paddingTop",
    "paddingRight",
    "paddingBottom",
    "paddingLeft",
    "fontSize",
    "lineHeight",
    "letterSpacing",
];

impl Editor {
    /// Scales layers by `factor` with their strokes, radii, effects, texts and
    /// spacing. `anchor` is the point of their common box that stays in place,
    /// from (0, 0) at its top left to (1, 1).
    pub fn scale(&mut self, ids: &[NodeId], factor: f32, anchor: Vec2) -> EditResult<bool> {
        let (_, changed) = self.transact(|doc, tx| {
            let tops = check_scale(doc, ids, factor)?;
            let bounds = tops.iter().filter_map(|id| node_bounds(doc, *id)).reduce(|a, b| a.union(&b));
            let Some(b) = bounds else { return Ok(()) };
            if ![anchor.x, anchor.y].iter().all(|v| (0. ..=1.).contains(v)) {
                return Err(EditError::invalid("The anchor lies outside of the layers."));
            }
            scale_layers(doc, &mut tx.ed, &tops, factor, Vec2::new(b.x + b.w * anchor.x, b.y + b.h * anchor.y));
            Ok(())
        })?;
        Ok(changed)
    }
}

/// The topmost of the layers, when `factor` keeps every number in them within bounds.
pub(crate) fn check_scale(doc: &Document, ids: &[NodeId], factor: f32) -> EditResult<Vec<NodeId>> {
    let tops = top_level(doc, ids)?;
    if !(SCALE_RANGE.0..=SCALE_RANGE.1).contains(&factor) {
        return Err(EditError::invalid("Scale by a factor from 0.01 to 100."));
    }
    let (_, most) = scale_limits(doc, &tops);
    if factor > most {
        return Err(EditError::invalid("The layers would become too large."));
    }
    Ok(tops)
}

/// The smallest and largest factor for the layers.
pub(crate) fn scale_limits(doc: &Document, tops: &[NodeId]) -> (f32, f32) {
    let mut most = SCALE_RANGE.1;
    for id in tops {
        doc.walk(*id, |n, _| {
            let long = n.size.x.max(n.size.y).max(n.transform.tx.abs().min(MAX_LENGTH)).max(n.transform.ty.abs().min(MAX_LENGTH));
            most = most.min(MAX_LENGTH / long.max(1e-3));
            if let Some(t) = n.kind.any_text() {
                let font = t.runs.iter().map(|r| r.style.font_size).fold(t.style.font_size, f32::max);
                most = most.min(MAX_FONT / font.max(1e-3));
            }
        });
    }
    (SCALE_RANGE.0, most.max(1.))
}

/// Scales `tops`, none inside another, about the page point `anchor`. For live previews too.
pub(crate) fn scale_layers(doc: &mut Document, ed: &mut Edit, tops: &[NodeId], factor: f32, anchor: Vec2) {
    let grow = Affine { a: factor, d: factor, tx: anchor.x * (1. - factor), ty: anchor.y * (1. - factor), ..Affine::IDENTITY };
    let mut texts = Vec::new();
    for top in tops {
        let to_parent = doc.get(*top).and_then(|n| n.parent).map(|p| doc.world_transform(p)).unwrap_or_default();
        let Some(from_page) = to_parent.invert() else { continue };
        let mut ids = Vec::new();
        doc.walk(*top, |n, _| ids.push(n.id));
        for id in ids {
            let resolved =
                doc.get(id).filter(|n| n.variables.bindings.keys().any(|k| NUMBERS.contains(&k.as_str()))).map(|n| resolve_node(doc, n).into_owned());
            let Some(n) = ed.node(doc, id) else { continue };
            if let Some(r) = resolved {
                *n = r;
                n.variables.bindings.retain(|k, _| !NUMBERS.contains(&k.as_str()));
            }
            let before = (!n.style_refs.is_empty()).then(|| n.clone());
            let origin = n.transform.translation();
            let origin = if id == *top { (from_page * grow * to_parent).apply(origin) } else { Vec2::new(origin.x * factor, origin.y * factor) };
            (n.transform.tx, n.transform.ty) = (origin.x, origin.y);
            scale_node(n, factor);
            if let Some(before) = before {
                unlink_changed(&before, n);
            }
            if matches!(n.kind, NodeKind::Text(_)) {
                texts.push(id);
            }
        }
    }
    let held = |doc: &Document, id: NodeId| tops.contains(&id) || super::ancestors(doc, id).any(|n| tops.contains(&n.id));
    let pages: Vec<NodeId> = doc.guides.iter().filter(|(_, all)| all.iter().any(|g| g.frame.is_some_and(|f| held(doc, f)))).map(|(p, _)| *p).collect();
    for page in pages {
        let mut all = doc.guides[&page].clone();
        all.iter_mut().filter(|g| g.frame.is_some_and(|f| held(doc, f))).for_each(|g| g.offset *= factor);
        *ed.guides(doc, page) = all;
    }
    if doc.comments.iter().any(|t| t.anchor.node.is_some_and(|n| held(doc, n))) {
        let mut all = doc.comments.clone();
        for t in all.iter_mut().filter(|t| t.anchor.node.is_some_and(|n| held(doc, n))) {
            t.anchor.offset = Vec2::new(t.anchor.offset.x * factor, t.anchor.offset.y * factor);
        }
        *ed.comments(doc) = all;
    }
    texts.into_iter().for_each(|id| refit_text(doc, ed, id));
    tops.iter().for_each(|id| layout::relayout_around(doc, ed, *id));
}

/// Scales every length of a layer except its place.
fn scale_node(n: &mut Node, k: f32) {
    let all = |values: &mut [f32]| values.iter_mut().for_each(|v| *v *= k);
    let some = |v: &mut Option<f32>| {
        if let Some(v) = v {
            *v *= k;
        }
    };
    n.size = Vec2::new(n.size.x * k, n.size.y * k);
    all(&mut n.corner_radii);
    all(std::slice::from_mut(&mut n.stroke.weight));
    all(&mut n.stroke.dashes);
    if let Some(sides) = &mut n.stroke.side_weights {
        all(sides);
    }
    let l = &mut n.layout_child;
    [&mut l.min_w, &mut l.max_w, &mut l.min_h, &mut l.max_h].into_iter().for_each(some);
    n.effects.iter_mut().for_each(|e| scale_effect(e, k));
    n.fills.iter_mut().chain(&mut n.stroke.paints).for_each(|p| scale_paint(p, k));
    [&mut n.fill_geometry, &mut n.stroke_geometry].into_iter().flatten().for_each(|paths| scale_paths(paths, k));
    match &mut n.kind {
        NodeKind::Vector { paths, network } => {
            scale_paths(paths, k);
            if let Some(net) = network {
                for v in &mut net.vertices {
                    v.pos = Vec2::new(v.pos.x * k, v.pos.y * k);
                    v.corner_radius *= k;
                }
                for s in &mut net.segments {
                    s.ta = Vec2::new(s.ta.x * k, s.ta.y * k);
                    s.tb = Vec2::new(s.tb.x * k, s.tb.y * k);
                }
            }
        }
        NodeKind::Table(t) => {
            all(&mut t.col_widths);
            all(&mut t.row_heights);
        }
        kind => {
            if let Some(t) = kind.any_text_mut() {
                scale_text(t, k);
            }
            if let Some(f) = kind.frame_props_mut() {
                if let Some(al) = &mut f.auto_layout {
                    al.item_spacing *= k;
                    al.counter_spacing *= k;
                    all(&mut al.padding);
                }
                for g in &mut f.grids {
                    match g {
                        LayoutGrid::Grid { size, .. } => *size *= k,
                        LayoutGrid::Columns { gutter, offset, .. } | LayoutGrid::Rows { gutter, offset, .. } => {
                            *gutter *= k;
                            *offset *= k;
                        }
                    }
                }
            }
        }
    }
}

fn scale_text(t: &mut TextProps, k: f32) {
    let style = |s: &mut TextStyle| {
        s.font_size = (s.font_size * k).clamp(MIN_FONT, MAX_FONT);
        s.letter_spacing *= k;
        s.paragraph_spacing *= k;
        if let LineHeight::Pixels(h) = &mut s.line_height {
            *h *= k;
        }
        s.fills.iter_mut().for_each(|p| scale_paint(p, k));
    };
    style(&mut t.style);
    t.runs.iter_mut().for_each(|r| style(&mut r.style));
    t.paragraph.indent *= k;
    t.paragraph.list_spacing *= k;
}

fn scale_paint(p: &mut Paint, k: f32) {
    if let PaintKind::Image { props, .. } = &mut p.kind {
        props.tile_scale = (props.tile_scale * k).clamp(ImageProps::TILE_SCALE.0, ImageProps::TILE_SCALE.1);
    }
}

fn scale_paths(paths: &mut [Path], k: f32) {
    let scale = |p: &mut Vec2| *p = Vec2::new(p.x * k, p.y * k);
    for c in paths.iter_mut().flat_map(|p| &mut p.cmds) {
        match c {
            PathCmd::MoveTo(p) | PathCmd::LineTo(p) => scale(p),
            PathCmd::QuadTo(a, p) => [a, p].into_iter().for_each(scale),
            PathCmd::CubicTo(a, b, p) => [a, b, p].into_iter().for_each(scale),
            PathCmd::Close => {}
        }
    }
}

fn scale_effect(e: &mut Effect, k: f32) {
    match e {
        Effect::DropShadow { offset, radius, spread, .. } | Effect::InnerShadow { offset, radius, spread, .. } => {
            *offset = Vec2::new(offset.x * k, offset.y * k);
            *radius = (*radius * k).min(MAX_BLUR);
            *spread *= k;
        }
        Effect::LayerBlur { radius, progressive, .. } | Effect::BackgroundBlur { radius, progressive, .. } => {
            *radius = (*radius * k).min(MAX_BLUR);
            if let Some(p) = progressive {
                p.start_radius = (p.start_radius * k).min(MAX_BLUR);
            }
        }
        Effect::Noise(n) => n.size *= k,
        Effect::Texture(t) => {
            t.size *= k;
            t.radius *= k;
        }
        Effect::Glass(g) => {
            g.depth = (g.depth * k).min(MAX_BLUR);
            g.frost = (g.frost * k).min(MAX_BLUR);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{AutoLayout, Color, Sizing, StrokeAlign, TextAutoResize};

    #[test]
    fn everything_in_a_layer_scales() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 100., 200., 100.);
        let r = rect(&mut e, f, 0., 0., 40., 20.);
        let t = text(&mut e, f, "Hello");
        e.edit_nodes(&[r], |n| {
            n.stroke.weight = 2.;
            n.stroke.side_weights = Some([1., 2., 3., 4.]);
            n.stroke.dashes = vec![4., 2.];
            n.corner_radii = [5.; 4];
            n.layout_child.min_w = Some(10.);
            n.effects = vec![Effect::DropShadow { color: Color::BLACK, offset: Vec2::new(1., 2.), radius: 3., spread: 1., visible: true, show_behind: false }];
        })
        .unwrap();
        e.edit_nodes(&[t], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                (t.style.font_size, t.style.letter_spacing, t.auto_resize) = (10., 1., TextAutoResize::WidthAndHeight);
            }
        })
        .unwrap();
        let hug = AutoLayout { item_spacing: 10., padding: [5.; 4], primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, ..Default::default() };
        e.set_auto_layout(f, Some(hug)).unwrap();
        let (was, text_was) = (world(&e, f), world(&e, t));
        assert!(one_step(&mut e, |e| e.scale(&[f], 2., Vec2::ZERO).unwrap()));
        let now = world(&e, f);
        assert_eq!((now[0], now[1]), (was[0], was[1]));
        assert!((now[2] - 2. * was[2]).abs() < 1.5 && (now[3] - 2. * was[3]).abs() < 1.5, "{was:?} {now:?}");
        assert!((world(&e, t)[2] - 2. * text_was[2]).abs() < 1.5);
        let n = e.node(r).unwrap();
        assert_eq!((n.size, n.corner_radii[0], n.stroke.weight, n.stroke.side_weights), (Vec2::new(80., 40.), 10., 4., Some([2., 4., 6., 8.])));
        assert_eq!((n.stroke.dashes.as_slice(), n.layout_child.min_w), ([8., 4.].as_slice(), Some(20.)));
        assert!(matches!(n.effects[0], Effect::DropShadow { radius: 6., spread: 2., .. }));
        assert_eq!(auto_layout_of(e.node(f).unwrap()).map(|a| (a.item_spacing, a.padding)), Some((20., [10.; 4])));
        let NodeKind::Text(t) = &e.node(t).unwrap().kind else { panic!() };
        assert_eq!((t.style.font_size, t.style.letter_spacing), (20., 2.));
    }

    #[test]
    fn the_picture_is_the_same_at_twice_the_size() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 10., 10., 60., 60.);
        let r = rect(&mut e, f, 10., 10., 30., 30.);
        let c = curve(&mut e, f, 50., 40.);
        e.edit_nodes(&[r, c], |n| {
            n.transform = n.transform * Affine::rotate(0.4);
            n.corner_radii = [6.; 4];
            n.stroke.weight = 3.;
            n.stroke.align = StrokeAlign::Center;
            n.stroke.paints = vec![Paint::solid(Color::BLACK)];
        })
        .unwrap();
        let shot = |e: &Editor, zoom: f32| {
            let mut pm = vds_render::tiny_skia::Pixmap::new(160, 160).unwrap();
            let view = vds_render::tiny_skia::Transform::from_scale(zoom, zoom);
            vds_render::render_node_into(&e.doc, f, view, view, &mut pm);
            pm
        };
        let before = shot(&e, 2.);
        e.scale(&[f], 2., Vec2::ZERO).unwrap();
        // the top left stays on the page, and the picture of it moves with the zoom
        e.edit_nodes(&[f], |n| (n.transform.tx, n.transform.ty) = (20., 20.)).unwrap();
        let after = shot(&e, 1.);
        let off = before.data().iter().zip(after.data()).filter(|(a, b)| a.abs_diff(**b) > 8).count();
        assert!(off < 12, "{off}");
    }

    #[test]
    fn variables_and_limits() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 10., 10.);
        let g = e.group(&[r]).unwrap();
        e.edit_nodes(&[r], |n| drop(n.variables.bindings.insert("width".into(), "gone".into()))).unwrap();
        one_step(&mut e, |e| e.scale(&[r, g], 3., Vec2::new(1., 1.)).unwrap());
        assert_eq!(world(&e, r), [-20., -20., 30., 30.]);
        assert!(e.node(r).unwrap().variables.bindings.is_empty());
        for k in [0., -1., f32::NAN, f32::INFINITY, 1e5] {
            refused(&mut e, |e| e.scale(&[g], k, Vec2::ZERO));
        }
        refused(&mut e, |e| e.scale(&[g], 2., Vec2::new(f32::NAN, 0.)));
        e.scale(&[g], 100., Vec2::ZERO).unwrap();
        e.scale(&[g], 100., Vec2::ZERO).unwrap();
        refused(&mut e, |e| e.scale(&[g], 100., Vec2::ZERO));
        assert!(!e.scale(&[], 2., Vec2::ZERO).unwrap());
    }

    #[test]
    fn an_instance_scales_with_its_contents() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 50.);
        let r = rect(&mut e, f, 10., 10., 20., 20.);
        e.edit_nodes(&[r], |n| n.corner_radii = [4.; 4]).unwrap();
        e.create_component(f).unwrap();
        let i = e.create_instance(f, page, Vec2::new(300., 0.)).unwrap();
        let was = world(&e, i);
        one_step(&mut e, |e| e.scale(&[i], 2., Vec2::ZERO).unwrap());
        let inner = children(&e, i)[0];
        let now = world(&e, inner);
        assert_eq!((now[0] - was[0], now[1] - was[1], now[2], now[3]), (20., 20., 40., 40.));
        assert_eq!(e.node(inner).unwrap().corner_radii, [8.; 4]);
        // a change of the main component leaves the scaled copy as it is
        e.edit_nodes(&[r], |n| n.opacity = 0.5).unwrap();
        assert_eq!((e.node(inner).unwrap().opacity, e.node(inner).unwrap().size.x), (0.5, 40.));
    }
}
