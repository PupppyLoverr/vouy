//! Copying the look of a layer to others, and pasting in place of or over a selection.

use std::collections::BTreeMap;

use vds_doc::{BlendMode, Effect, ImageBytes, Paint, PaintKind, Stroke, TextStyle};

use super::*;
use crate::editor::{EditResult, Editor, node_bounds};

/// Numbers that the look of a layer sets and that a variable may hold.
const BOUND: [&str; 10] = [
    "opacity",
    "topLeftRadius",
    "topRightRadius",
    "bottomRightRadius",
    "bottomLeftRadius",
    "strokeWeight",
    "strokeTopWeight",
    "strokeRightWeight",
    "strokeBottomWeight",
    "strokeLeftWeight",
];
const BOUND_TEXT: [&str; 4] = ["fontSize", "fontWeight", "lineHeight", "letterSpacing"];

/// The look of a layer, without its place, size and content.
#[derive(Clone, Debug, PartialEq)]
pub struct Properties {
    fills: Vec<Paint>,
    stroke: Stroke,
    effects: Vec<Effect>,
    opacity: f32,
    blend: BlendMode,
    corners: Option<([f32; 4], f32)>,
    /// The style of the first character, without its fills.
    text: Option<TextStyle>,
    styles: BTreeMap<String, String>,
    bindings: BTreeMap<String, String>,
    images: BTreeMap<String, ImageBytes>,
}

impl Editor {
    /// The look of a layer, for [`Editor::paste_properties`] in this or another document.
    pub fn copy_properties(&self, id: NodeId) -> EditResult<Properties> {
        let n = layer(&self.doc, id)?;
        let text = match &n.kind {
            NodeKind::Text(t) => Some(t.runs.iter().find(|r| r.start == 0 && r.end > 0).map_or(&t.style, |r| &r.style)),
            _ => None,
        };
        let fills = text.map_or(&n.fills, |t| &t.fills).clone();
        let images = fills.iter().chain(&n.stroke.paints).filter_map(|p| match &p.kind {
            PaintKind::Image { image_ref, .. } => self.doc.images.get(image_ref).map(|b| (image_ref.clone(), b.clone())),
            _ => None,
        });
        Ok(Properties {
            images: images.collect(),
            fills,
            stroke: n.stroke.clone(),
            effects: n.effects.clone(),
            opacity: n.opacity,
            blend: n.blend,
            corners: has_corners(n).then_some((n.corner_radii, n.corner_smoothing)),
            text: text.map(|t| TextStyle { fills: Vec::new(), ..t.clone() }),
            styles: n.style_refs.iter().filter(|(k, _)| *k != "grid").map(|(k, v)| (k.clone(), v.clone())).collect(),
            bindings: n.variables.bindings.iter().filter(|(k, _)| is_look(k)).map(|(k, v)| (k.clone(), v.clone())).collect(),
        })
    }

    /// Gives layers the copied look as one undo step. Each takes what it has a use for.
    pub fn paste_properties(&mut self, ids: &[NodeId], look: &Properties) -> EditResult<bool> {
        check_layers(&self.doc, ids)?;
        for (key, bytes) in &look.images {
            self.doc.images.entry(key.clone()).or_insert_with(|| bytes.clone());
        }
        let known = |all: &BTreeMap<String, String>, has: &dyn Fn(&String) -> bool| -> BTreeMap<String, String> {
            all.iter().filter(|(_, v)| has(v)).map(|(k, v)| (k.clone(), v.clone())).collect()
        };
        let styles = known(&look.styles, &|k| self.doc.styles.contains_key(k));
        let bindings = known(&look.bindings, &|k| self.doc.variables.contains_key(k));
        self.edit_nodes(ids, |n| apply(n, look, &styles, &bindings))
    }

    /// Puts what [`Editor::copy`] wrote in the place of each layer, centred on it, and selects it.
    pub fn paste_to_replace(&mut self, text: &str, ids: &[NodeId]) -> EditResult<Vec<NodeId>> {
        let tops = top_level(&self.doc, ids)?;
        check_movable(&self.doc, &tops)?;
        if tops.is_empty() {
            return Err(EditError::invalid("Select the layers to replace."));
        }
        self.one_step(|e| {
            let mut all = Vec::new();
            for id in tops {
                let at = node_bounds(&e.doc, id).map(|b| center(&b));
                all.extend(e.paste_above(text, id, at)?);
                e.delete(&[id])?;
            }
            e.select(all.iter().copied());
            Ok(all)
        })
    }

    /// Puts what [`Editor::copy`] wrote right above the topmost of the layers, centred on all of them, and selects it.
    pub fn paste_over(&mut self, text: &str, ids: &[NodeId]) -> EditResult<Vec<NodeId>> {
        let tops = top_level(&self.doc, ids)?;
        check_movable(&self.doc, &tops)?;
        let Some(top) = tops.last().copied() else {
            return Err(EditError::invalid("Select the layers to paste over."));
        };
        let at = self.bounds_of(&tops).map(|b| center(&b));
        self.one_step(|e| {
            let all = e.paste_above(text, top, at)?;
            e.select(all.iter().copied());
            Ok(all)
        })
    }

    fn paste_above(&mut self, text: &str, id: NodeId, at: Option<Vec2>) -> EditResult<Vec<NodeId>> {
        let parent = parent_of(&self.doc, id)?;
        let made = self.paste(text, Some(parent), at)?;
        // the new layers are last, so what lies below them keeps its index
        let index = index_of(&self.doc, parent, id) + 1;
        self.transact(|doc, tx| {
            let mut order = get(doc, parent)?.children.clone();
            order.retain(|c| !made.contains(c));
            order.splice(index..index, made.iter().copied());
            super::layers::apply_order(doc, tx, parent, &order)?;
            relayout(doc, &mut tx.ed, &[parent]);
            Ok(())
        })?;
        Ok(made)
    }
}

fn is_look(key: &str) -> bool {
    BOUND.contains(&key) || BOUND_TEXT.contains(&key) || key.starts_with("fills/") || key.starts_with("strokes/")
}

fn has_corners(n: &Node) -> bool {
    n.kind.frame_props().is_some() || matches!(n.kind, NodeKind::Rectangle | NodeKind::Section | NodeKind::Polygon { .. } | NodeKind::Star { .. })
}

fn apply(n: &mut Node, look: &Properties, styles: &BTreeMap<String, String>, bindings: &BTreeMap<String, String>) {
    n.opacity = look.opacity;
    n.blend = look.blend;
    n.effects = look.effects.clone();
    let mut taken = vec!["effect"];
    let mut keys: Vec<&str> = vec!["opacity"];
    if !matches!(n.kind, NodeKind::Group) {
        n.stroke = look.stroke.clone();
        taken.push("stroke");
        keys.extend(&BOUND[5..]);
        if !matches!(n.kind, NodeKind::Line) {
            taken.push("fill");
        }
    }
    if let Some((radii, smoothing)) = look.corners.filter(|_| has_corners(n)) {
        (n.corner_radii, n.corner_smoothing) = (radii, smoothing);
        keys.extend(&BOUND[1..5]);
    }
    match &mut n.kind {
        NodeKind::Group | NodeKind::Line => {}
        NodeKind::Text(t) => {
            if let Some(style) = &look.text {
                t.style = TextStyle { fills: look.fills.clone(), ..style.clone() };
                t.runs.clear();
                taken.push("text");
                keys.extend(BOUND_TEXT);
            } else {
                t.style.fills = look.fills.clone();
                t.runs.iter_mut().for_each(|r| r.style.fills = look.fills.clone());
            }
        }
        _ => n.fills = look.fills.clone(),
    }
    let counts = |key: &str| {
        let paint = |prefix: &str, slot: &str| key.starts_with(prefix) && taken.contains(&slot);
        keys.contains(&key) || paint("fills/", "fill") || paint("strokes/", "stroke")
    };
    n.variables.bindings.retain(|k, _| !counts(k));
    n.variables.bindings.extend(bindings.iter().filter(|(k, _)| counts(k)).map(|(k, v)| (k.clone(), v.clone())));
    for slot in taken {
        match styles.get(slot) {
            Some(key) => drop(n.style_refs.insert(slot.into(), key.clone())),
            None => drop(n.style_refs.remove(slot)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::media::tests::picture;
    use super::super::testing::*;
    use super::*;
    use vds_doc::{AutoLayout, Color, StyleProperty};

    #[test]
    fn a_look_goes_to_other_kinds_of_layers() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 10., 10.);
        e.set_image_fill(&[r], picture(image::ImageFormat::Png, 4, 4)).unwrap();
        e.edit_nodes(&[r], |n| {
            n.stroke.weight = 3.;
            n.corner_radii = [4.; 4];
            n.opacity = 0.5;
            n.effects = vec![Effect::LayerBlur { radius: 2., visible: true, progressive: None }];
        })
        .unwrap();
        e.create_style("Picture", StyleProperty::Fill, r).unwrap();
        let look = e.copy_properties(r).unwrap();
        let t = text(&mut e, page, "Hi");
        let s = rect(&mut e, page, 50., 0., 30., 10.);
        let g = e.group(&[s]).unwrap();
        one_step(&mut e, |e| e.paste_properties(&[t, s, g], &look).unwrap());
        let [r, t, s, g] = [r, t, s, g].map(|id| e.node(id).unwrap());
        assert_eq!((&s.fills, &s.stroke, &s.effects, s.corner_radii, s.opacity), (&r.fills, &r.stroke, &r.effects, [4.; 4], 0.5));
        assert_eq!((s.size, &s.style_refs), (Vec2::new(30., 10.), &r.style_refs));
        assert!(g.fills.is_empty() && g.opacity == 0.5 && g.style_refs.is_empty());
        let NodeKind::Text(t) = &t.kind else { panic!() };
        assert_eq!((&t.style.fills, t.style.font_size), (&r.fills, 12.));
        // and to another document, which has no such style
        let mut other = editor();
        let page = other.page();
        let r = rect(&mut other, page, 0., 0., 10., 10.);
        other.paste_properties(&[r], &look).unwrap();
        assert_eq!((other.doc.images.len(), other.node(r).unwrap().style_refs.len()), (1, 0));
    }

    #[test]
    fn text_styles_are_copied_as_well() {
        let mut e = editor();
        let page = e.page();
        let (a, b) = (text(&mut e, page, "One"), text(&mut e, page, "Two"));
        e.edit_nodes(&[a], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.style.font_size = 30.;
                t.style.fills = vec![Paint::solid(Color::rgb(1, 2, 3))];
            }
        })
        .unwrap();
        let look = e.copy_properties(a).unwrap();
        let was = e.node(b).unwrap().size;
        one_step(&mut e, |e| e.paste_properties(&[b], &look).unwrap());
        let (a, b) = (e.node(a).unwrap(), e.node(b).unwrap());
        let (NodeKind::Text(ta), NodeKind::Text(tb)) = (&a.kind, &b.kind) else { panic!() };
        assert_eq!((&ta.style, tb.content.as_str()), (&tb.style, "Two"));
        assert!(b.size.y > was.y);
        assert!(e.copy_properties(page).is_err() && e.paste_properties(&[page], &look).is_err());
    }

    #[test]
    fn pasting_in_place_of_layers_and_over_them() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 10., 10.);
        let clip = e.copy(&[r]).unwrap();
        let [a, b, c] = [100., 200., 300.].map(|x| rect(&mut e, page, x, 0., 30., 30.));
        let new = one_step(&mut e, |e| e.paste_to_replace(&clip, &[c, a]).unwrap());
        assert_eq!(children(&e, page), [r, new[0], b, new[1]]);
        assert_eq!((world(&e, new[0]), e.selection()), ([110., 10., 10., 10.], new.as_slice()));
        let new = one_step(&mut e, |e| e.paste_over(&clip, &[r, b]).unwrap());
        assert_eq!((children(&e, page)[3], world(&e, new[0])), (new[0], [110., 10., 10., 10.]));

        let f = frame(&mut e, page, 0., 100., 100., 100.);
        let kids = [0., 1., 2.].map(|x| rect(&mut e, f, x, 0., 20., 20.));
        e.set_auto_layout(f, Some(AutoLayout::default())).unwrap();
        let new = e.paste_to_replace(&clip, &[kids[1]]).unwrap();
        assert_eq!(children(&e, f), [kids[0], new[0], kids[2]]);
        assert_eq!(world(&e, kids[2])[0], 30.);
        // the only layer of a group
        let g = e.group(&[b]).unwrap();
        let new = one_step(&mut e, |e| e.paste_to_replace(&clip, &[b]).unwrap());
        assert_eq!(children(&e, g), new);
        refused(&mut e, |e| e.paste_to_replace("no clip", &[g]));
        refused(&mut e, |e| e.paste_over(&clip, &[]));
        refused(&mut e, |e| e.paste_to_replace(&clip, &[page]));
    }
}
