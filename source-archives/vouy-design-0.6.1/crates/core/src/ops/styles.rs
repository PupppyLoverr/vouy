// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Shared styles and the links from layers to them.

use vds_doc::{
    Command, Document, Node, NodeId, NodeKind, OverrideField, Paint, Style, StyleMeta, StyleProperty, TextStyle, apply_style_values, style_property,
};
use vds_engine::layout;

use super::*;
use crate::editor::{EditError, EditResult, Editor, refit_text};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleInfo {
    pub key: String,
    pub name: String,
    pub property: StyleProperty,
}

const ALL: [StyleProperty; 5] = [StyleProperty::Fill, StyleProperty::Stroke, StyleProperty::Text, StyleProperty::Effect, StyleProperty::Grid];

impl Editor {
    /// Saves a property of `from` as a shared style and links the layer to it. Returns the key of the style.
    pub fn create_style(&mut self, name: &str, property: StyleProperty, from: NodeId) -> EditResult<String> {
        let (key, _) = self.transact(|doc, tx| {
            let style = style_of(layer(doc, from)?, property)?;
            let name = match name.trim() {
                "" => free_style_name(doc, property),
                name => name.to_string(),
            };
            let (key, _) = doc.fresh_style_key(&name);
            let (mut styles, mut style_meta) = (doc.styles.clone(), doc.style_meta.clone());
            styles.insert(key.clone(), style);
            style_meta.insert(key.clone(), StyleMeta { name, property, ..Default::default() });
            tx.cmd(doc, Command::SetStyles { styles, style_meta })?;
            if let Some(n) = tx.ed.node(doc, from) {
                n.style_refs.insert(slot(property).into(), key.clone());
            }
            Ok(key)
        })?;
        Ok(key)
    }

    /// Gives layers the values of a style and links them to it.
    pub fn apply_style(&mut self, ids: &[NodeId], key: &str) -> EditResult {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            let style = find(doc, key)?;
            let property = style_property(doc, key);
            let fits: Vec<NodeId> = ids.iter().copied().filter(|id| doc.get(*id).is_some_and(|n| takes(n, property))).collect();
            if fits.is_empty() && !ids.is_empty() {
                return Err(EditError::invalid("This style does not fit the selected layers."));
            }
            for id in fits {
                if let Some(n) = tx.ed.node(doc, id) {
                    n.style_refs.insert(slot(property).into(), key.into());
                    apply_style_values(n, &style, property, key);
                }
                refit_text(doc, &mut tx.ed, id);
                layout::relayout_around(doc, &mut tx.ed, id);
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Cuts the link to a style. The layers keep their look.
    pub fn unlink_style(&mut self, ids: &[NodeId], property: StyleProperty) -> EditResult {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            for id in ids {
                if let Some(n) = tx.ed.node(doc, *id) {
                    n.style_refs.remove(slot(property));
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    pub fn rename_style(&mut self, key: &str, name: &str) -> EditResult {
        self.transact(|doc, tx| {
            find(doc, key)?;
            let name = name.trim();
            if name.is_empty() {
                return Err(EditError::invalid("A style needs a name."));
            }
            if doc.style_name(key) != name {
                let property = style_property(doc, key);
                let mut style_meta = doc.style_meta.clone();
                let meta = style_meta.entry(key.into()).or_insert_with(|| StyleMeta { property, ..Default::default() });
                meta.name = name.into();
                tx.cmd(doc, Command::SetStyles { styles: doc.styles.clone(), style_meta })?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Removes a style. Layers that used it keep their look.
    pub fn delete_style(&mut self, key: &str) -> EditResult {
        self.transact(|doc, tx| {
            find(doc, key)?;
            let (mut styles, mut style_meta) = (doc.styles.clone(), doc.style_meta.clone());
            styles.remove(key);
            style_meta.remove(key);
            tx.cmd(doc, Command::SetStyles { styles, style_meta })?;
            // Copies in instances lose the link with their main component. It is not a change of their own.
            let mirrors = |id: &NodeId| {
                let main = |n: &Node| n.component.source.and_then(|s| doc.get(s)).map(|m| m.style_refs.clone());
                doc.get(*id).is_some_and(|n| {
                    let own = n.style_refs.iter().filter(|(_, k)| *k == key);
                    main(n).is_some_and(|m| own.clone().all(|(slot, k)| m.get(slot) == Some(k) && !own_link(n, slot)))
                })
            };
            for id in users(doc, key).into_iter().filter(|id| !mirrors(id)).collect::<Vec<_>>() {
                if let Some(n) = tx.ed.node(doc, id) {
                    n.style_refs.retain(|_, k| k != key);
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Takes the look of `from` into the style and gives it to every layer that uses the style.
    pub fn update_style_from(&mut self, key: &str, from: NodeId) -> EditResult {
        self.transact(|doc, tx| {
            let old = find(doc, key)?;
            let property = style_property(doc, key);
            let style = style_of(layer(doc, from)?, property)?;
            let targets: Vec<NodeId> = users(doc, key).into_iter().filter(|id| *id != from && follows(doc, *id, key, property, &old)).collect();
            let mut styles = doc.styles.clone();
            styles.insert(key.into(), style.clone());
            if !same_style(&old, &style) {
                tx.cmd(doc, Command::SetStyles { styles, style_meta: doc.style_meta.clone() })?;
            }
            if let Some(n) = tx.ed.node(doc, from) {
                n.style_refs.insert(slot(property).into(), key.into());
            }
            for id in targets {
                if let Some(n) = tx.ed.node(doc, id) {
                    apply_style_values(n, &style, property, key);
                }
                if property == StyleProperty::Text {
                    refit_text(doc, &mut tx.ed, id);
                    layout::relayout_around(doc, &mut tx.ed, id);
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Every style, sorted by name.
    pub fn styles(&self) -> Vec<StyleInfo> {
        let info = |key: &String| StyleInfo { key: key.clone(), name: self.doc.style_name(key).to_string(), property: style_property(&self.doc, key) };
        let mut out: Vec<StyleInfo> = self.doc.styles.keys().map(info).collect();
        out.sort_by_cached_key(|s| (s.name.to_lowercase(), s.key.clone()));
        out
    }
}

/// Cuts the style links of properties that an edit changed by hand. A link that the edit set itself stays.
pub fn unlink_changed(before: &Node, after: &mut Node) {
    if after.style_refs.is_empty() {
        return;
    }
    for property in ALL {
        let link = slot(property);
        let kept = after.style_refs.contains_key(link) && before.style_refs.get(link) == after.style_refs.get(link);
        if kept && differs(before, after, property) {
            after.style_refs.remove(link);
        }
    }
}

fn differs(a: &Node, b: &Node, property: StyleProperty) -> bool {
    let grids = |n: &Node| n.kind.frame_props().map(|f| f.grids.clone());
    match property {
        StyleProperty::Fill => match (&a.kind, &b.kind) {
            (NodeKind::Text(_), NodeKind::Text(_)) => {
                let old = text_styles(a);
                text_styles(b).iter().any(|s| old.iter().all(|o| o.fills != s.fills))
            }
            _ => a.fills != b.fills,
        },
        StyleProperty::Stroke => a.stroke.paints != b.stroke.paints,
        StyleProperty::Text => {
            let plain = |n: &Node| -> Vec<TextStyle> { text_styles(n).into_iter().map(|s| TextStyle { fills: Vec::new(), ..s.clone() }).collect() };
            let old = plain(a);
            plain(b).iter().any(|s| !old.contains(s))
        }
        StyleProperty::Effect => a.effects != b.effects,
        StyleProperty::Grid => grids(a) != grids(b),
    }
}

fn text_styles(n: &Node) -> Vec<&TextStyle> {
    match &n.kind {
        NodeKind::Text(t) => std::iter::once(&t.style).chain(t.runs.iter().map(|r| &r.style)).collect(),
        _ => Vec::new(),
    }
}

pub(super) fn slot(property: StyleProperty) -> &'static str {
    match property {
        StyleProperty::Fill => "fill",
        StyleProperty::Stroke => "stroke",
        StyleProperty::Text => "text",
        StyleProperty::Effect => "effect",
        StyleProperty::Grid => "grid",
    }
}

fn free_style_name(doc: &Document, property: StyleProperty) -> String {
    let base = match property {
        StyleProperty::Fill => "Fill",
        StyleProperty::Stroke => "Stroke",
        StyleProperty::Text => "Text style",
        StyleProperty::Effect => "Effect",
        StyleProperty::Grid => "Grid",
    };
    let mut i = 1;
    while doc.styles.keys().any(|k| doc.style_name(k) == format!("{base} {i}")) {
        i += 1;
    }
    format!("{base} {i}")
}

fn find(doc: &Document, key: &str) -> EditResult<Style> {
    doc.styles.get(key).cloned().ok_or_else(|| EditError::invalid("This style does not exist."))
}

pub(super) fn takes(n: &Node, property: StyleProperty) -> bool {
    match property {
        StyleProperty::Text => matches!(n.kind, NodeKind::Text(_)),
        StyleProperty::Grid => n.kind.frame_props().is_some(),
        _ => true,
    }
}

fn fills_of(n: &Node) -> &Vec<Paint> {
    match &n.kind {
        NodeKind::Text(t) => &t.style.fills,
        _ => &n.fills,
    }
}

fn style_of(n: &Node, property: StyleProperty) -> EditResult<Style> {
    let missing = |what: &str| Err(EditError::invalid(format!("The layer has no {what} to save as a style.")));
    match property {
        StyleProperty::Fill if fills_of(n).is_empty() => missing("fill"),
        StyleProperty::Fill => Ok(Style::Fill(fills_of(n).clone())),
        StyleProperty::Stroke if n.stroke.paints.is_empty() => missing("stroke"),
        StyleProperty::Stroke => Ok(Style::Fill(n.stroke.paints.clone())),
        StyleProperty::Text => match &n.kind {
            NodeKind::Text(t) => Ok(Style::Text(t.style.clone())),
            _ => missing("text"),
        },
        StyleProperty::Effect if n.effects.is_empty() => missing("effect"),
        StyleProperty::Effect => Ok(Style::Effect(n.effects.clone())),
        StyleProperty::Grid => match n.kind.frame_props() {
            Some(f) if !f.grids.is_empty() => Ok(Style::Grid(f.grids.clone())),
            _ => missing("grid"),
        },
    }
}

fn same_style(a: &Style, b: &Style) -> bool {
    match (a, b) {
        (Style::Fill(a), Style::Fill(b)) => a == b,
        (Style::Text(a), Style::Text(b)) => a == b,
        (Style::Effect(a), Style::Effect(b)) => a == b,
        (Style::Grid(a), Style::Grid(b)) => a == b,
        _ => false,
    }
}

pub(super) fn users(doc: &Document, key: &str) -> Vec<NodeId> {
    doc.nodes.values().filter(|n| n.style_refs.values().any(|k| k == key)).map(|n| n.id).collect()
}

/// Whether a layer in an instance was changed in the property that a style link is about.
fn own_link(n: &Node, slot: &str) -> bool {
    let field = match (slot, &n.kind) {
        ("fill", NodeKind::Text(_)) | ("text", _) => OverrideField::TextStyle,
        ("fill", _) => OverrideField::Fills,
        ("stroke", _) => OverrideField::Stroke,
        ("effect", _) => OverrideField::Effects,
        _ => OverrideField::Layout,
    };
    n.component.overrides.contains(&field)
}

/// Whether a style change reaches this layer directly. Copies in instances take it from
/// their main component, unless they were changed there, and then they keep their own look.
pub(super) fn follows(doc: &Document, id: NodeId, key: &str, property: StyleProperty, old: &Style) -> bool {
    let Some(n) = doc.get(id).filter(|n| n.style_refs.get(slot(property)).is_some_and(|k| k == key)) else { return false };
    let Some(main) = n.component.source.and_then(|s| doc.get(s)) else { return true };
    if !own_link(n, slot(property)) {
        return main.style_refs.get(slot(property)).is_none_or(|k| k != key);
    }
    match (style_of(n, property), old) {
        (Ok(Style::Text(a)), Style::Text(b)) => TextStyle { fills: Vec::new(), ..a } == TextStyle { fills: Vec::new(), ..b.clone() },
        (Ok(now), old) => same_style(&now, old),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::Color;

    fn paint(r: u8) -> Vec<Paint> {
        vec![Paint::solid(Color::rgb(r, 0, 0))]
    }

    fn link<'a>(e: &'a Editor, id: NodeId, slot: &str) -> Option<&'a str> {
        e.node(id).unwrap().style_refs.get(slot).map(String::as_str)
    }

    #[test]
    fn a_style_reaches_every_linked_layer() {
        let mut e = editor();
        let page = e.page();
        let [a, b] = [0., 20.].map(|x| rect(&mut e, page, x, 0., 10., 10.));
        let t = text(&mut e, page, "Hi");
        e.edit_nodes(&[a], |n| n.fills = paint(1)).unwrap();
        let key = one_step(&mut e, |e| e.create_style("Brand", StyleProperty::Fill, a).unwrap());
        assert_eq!(e.styles(), [StyleInfo { key: key.clone(), name: "Brand".into(), property: StyleProperty::Fill }]);
        one_step(&mut e, |e| e.apply_style(&[b, t], &key).unwrap());
        assert_eq!(e.node(b).unwrap().fills, paint(1));
        assert_eq!(fills_of(e.node(t).unwrap()), &paint(1));
        e.edit_nodes(&[a], |n| n.fills = paint(2)).unwrap();
        assert_eq!(link(&e, a, "fill"), None);
        one_step(&mut e, |e| e.update_style_from(&key, a).unwrap());
        assert_eq!(e.node(b).unwrap().fills, paint(2));
        assert_eq!(fills_of(e.node(t).unwrap()), &paint(2));
        assert_eq!(link(&e, a, "fill"), Some(key.as_str()));
    }

    #[test]
    fn only_a_change_of_the_linked_property_unlinks() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        let key = e.create_style("", StyleProperty::Fill, a).unwrap();
        assert_eq!(e.styles()[0].name, "Fill 1");
        e.edit_nodes(&[a], |n| n.opacity = 0.5).unwrap();
        assert_eq!(link(&e, a, "fill"), Some(key.as_str()));
        e.preview(|doc, ed| crate::editor::edit_each(doc, ed, &[a], &mut |n| n.fills = paint(9)));
        e.commit_live();
        assert_eq!(link(&e, a, "fill"), None);
        e.apply_style(&[a], &key).unwrap();
        assert_ne!(e.node(a).unwrap().fills, paint(9));
        e.unlink_style(&[a], StyleProperty::Fill).unwrap();
        assert_eq!(link(&e, a, "fill"), None);
    }

    #[test]
    fn text_styles_leave_the_colour_alone() {
        let mut e = editor();
        let page = e.page();
        let [a, b] = ["One", "Two"].map(|s| text(&mut e, page, s));
        let set = |size: f32| {
            move |n: &mut Node| {
                if let NodeKind::Text(t) = &mut n.kind {
                    t.style.font_size = size;
                }
            }
        };
        e.edit_nodes(&[a], set(40.)).unwrap();
        e.edit_nodes(&[b], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.style.fills = paint(7);
            }
        })
        .unwrap();
        let key = e.create_style("Title", StyleProperty::Text, a).unwrap();
        let small = e.node(b).unwrap().size;
        e.apply_style(&[b], &key).unwrap();
        assert!(e.node(b).unwrap().size.y > small.y);
        assert_eq!(fills_of(e.node(b).unwrap()), &paint(7));
        e.edit_nodes(&[b], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.style.fills = paint(8);
                t.content = "Three".into();
            }
        })
        .unwrap();
        assert_eq!(link(&e, b, "text"), Some(key.as_str()));
        e.edit_nodes(&[b], set(41.)).unwrap();
        assert_eq!(link(&e, b, "text"), None);
        let r = rect(&mut e, page, 0., 0., 1., 1.);
        refused(&mut e, |e| e.apply_style(&[r], &key));
        refused(&mut e, |e| e.create_style("x", StyleProperty::Text, r));
        refused(&mut e, |e| e.create_style("x", StyleProperty::Effect, r));
    }

    #[test]
    fn styles_can_be_renamed_and_deleted() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        let key = e.create_style("Old", StyleProperty::Fill, a).unwrap();
        one_step(&mut e, |e| e.rename_style(&key, " New ").unwrap());
        assert_eq!(e.styles()[0].name, "New");
        refused(&mut e, |e| e.rename_style(&key, " "));
        let fills = e.node(a).unwrap().fills.clone();
        one_step(&mut e, |e| e.delete_style(&key).unwrap());
        assert!(e.styles().is_empty());
        assert_eq!(link(&e, a, "fill"), None);
        assert_eq!(e.node(a).unwrap().fills, fills);
        refused(&mut e, |e| e.delete_style("nope"));
        refused(&mut e, |e| e.apply_style(&[a], "nope"));
    }

    #[test]
    fn instances_follow_a_style_through_their_component() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 50., 50.);
        let r = rect(&mut e, f, 0., 0., 10., 10.);
        let key = e.create_style("Brand", StyleProperty::Fill, r).unwrap();
        e.create_component(f).unwrap();
        let [plain, own] = [100., 200.].map(|x| e.create_instance(f, page, Vec2::new(x, 0.)).unwrap());
        let (plain, own) = (children(&e, plain)[0], children(&e, own)[0]);
        e.edit_nodes(&[own], |n| n.fills = paint(3)).unwrap();
        let other = rect(&mut e, page, 0., 90., 10., 10.);
        e.edit_nodes(&[other], |n| n.fills = paint(200)).unwrap();
        e.update_style_from(&key, other).unwrap();
        assert_eq!(e.node(plain).unwrap().fills, paint(200));
        assert!(e.node(plain).unwrap().component.overrides.is_empty());
        assert_eq!(e.node(own).unwrap().fills, paint(3));
    }
}
