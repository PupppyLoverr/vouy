//! What an instance changed: listing it, taking single changes back, giving them to the main component.

use vds_doc::{Node, NodeId, NodeKind, OverrideField, copy_field, instance_component, is_library_node, record_override, sync_instance};
use vds_engine::components::{instance_shapes, settle_instance};
use vds_engine::{apply_resize, layout};

use super::properties::in_library;
use super::tidy::follows_content;
use super::variants::show;
use super::*;
use crate::editor::{EditError, EditResult, Editor, refit_text};

/// One thing that an instance does differently from its main component.
#[derive(Clone, Debug, PartialEq)]
pub struct InstanceChange {
    /// The layer that is different. For a property it is the instance that has the value.
    pub layer: NodeId,
    pub layer_name: String,
    /// What [`Editor::reset_changes`] needs. `None` for a property and for a detached layer.
    pub field: Option<OverrideField>,
    /// What [`Editor::reset_instance_property`] needs. `None` for a change of a layer.
    pub property: Option<String>,
    /// In plain words, as in `Text is "Buy"`.
    pub text: String,
}

/// These belong to where an instance stands and not to its component.
const OWN: [OverrideField; 4] = [OverrideField::Name, OverrideField::Transform, OverrideField::Visible, OverrideField::Locked];

impl Editor {
    /// What an instance changed, from the outside in. Changes that make no difference are left out.
    pub fn instance_changes(&self, id: NodeId) -> EditResult<Vec<InstanceChange>> {
        let doc = &self.doc;
        if !is_instance(layer(doc, id)?) {
            return Err(EditError::invalid("Select an instance of a component."));
        }
        let mut out = Vec::new();
        for n in subtree(doc, id) {
            let entry = |field, property, text| InstanceChange { layer: n.id, layer_name: n.name.clone(), field, property, text };
            if is_instance(&n) {
                let values = self.instance_properties(n.id)?.into_iter().filter(|p| p.changed && p.value != p.default);
                out.extend(values.map(|p| {
                    let text = format!("{} is {}", p.name, shown_value(doc, &p.value));
                    entry(None, Some(p.name), text)
                }));
            }
            let Some(main) = main_layer(doc, &n) else { continue };
            if is_detached(&n) {
                out.push(entry(None, None, "Detached".into()));
                continue;
            }
            let differs = record_override(main, &n);
            let root = n.id == id && !in_instance(doc, id);
            for field in n.component.overrides.iter().filter(|f| differs.contains(f) && !(root && OWN.contains(f))) {
                let text = if *field == OverrideField::Size { own_size(main, &n) } else { Some(in_words(doc, &n, *field)) };
                out.extend(text.map(|text| entry(Some(*field), None, text)));
            }
        }
        Ok(out)
    }

    /// Takes back one kind of change on layers of an instance, or on the instance itself.
    /// Changes of the layers inside them stay.
    pub fn reset_changes(&mut self, ids: &[NodeId], field: OverrideField) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            for id in ids {
                let n = layer(doc, *id)?;
                if main_layer(doc, n).is_none() {
                    return Err(EditError::invalid("This layer does not follow a main component."));
                }
                if is_detached(n) {
                    return Err(EditError::invalid("This layer was detached. Reset the whole instance to bring it back."));
                }
                if !n.component.overrides.contains(&field) {
                    continue;
                }
                let mut n = n.clone();
                n.component.overrides.remove(&field);
                let was = instance_shapes(doc, *id);
                tx.cmd(doc, Command::Update { node: Box::new(n) })?;
                // From the outside in: an instance can outlive the component of the one around it.
                for around in instances_around(doc, *id) {
                    let cmd = sync_instance(doc, around);
                    tx.cmd(doc, cmd)?;
                }
                settle_instance(doc, &mut tx.ed, *id, &was);
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Gives the changes of an instance to its main component, so that every instance without a
    /// change of its own shows them. Property values, the place and the name stay with the instance.
    pub fn push_changes_to_main(&mut self, id: NodeId) -> EditResult {
        let n = layer(&self.doc, id)?;
        if !is_instance(n) {
            return Err(EditError::invalid("Select an instance of a component."));
        }
        if in_instance(&self.doc, id) {
            return Err(EditError::invalid("Select the instance around this one."));
        }
        let main = instance_component(n).filter(|c| self.doc.get(*c).is_some());
        let main = main.ok_or_else(|| EditError::invalid("The main component of this instance no longer exists."))?;
        if is_library_node(&self.doc, main) {
            return Err(in_library());
        }
        self.one_step(|e| {
            // Another component brings other layers, so each swap goes first and by itself.
            for _ in 0..subtree(&e.doc, id).len() {
                let swapped = subtree(&e.doc, id).into_iter().skip(1).find_map(|n| {
                    let to = instance_component(&n).filter(|_| n.component.overrides.contains(&OverrideField::MainComponent))?;
                    Some((n.id, main_layer(&e.doc, &n)?.id, to))
                });
                let Some((copy, original, to)) = swapped else { break };
                e.transact_at_rest(|doc, tx| {
                    show(doc, tx, original, to)?;
                    clear(doc, tx, copy, &[OverrideField::MainComponent]);
                    Ok(())
                })?;
            }
            e.transact_at_rest(|doc, tx| {
                let layers = subtree(doc, id);
                let size = layers[0].size;
                if layers[0].component.overrides.contains(&OverrideField::Size) {
                    let old = get(doc, main)?.transform;
                    apply_resize(doc, &mut tx.ed, main, size, old, true);
                }
                for n in layers.iter().filter(|n| !is_detached(n)) {
                    let root = n.id == id;
                    let Some(original) = (if root { Some(main) } else { main_layer(doc, n).map(|m| m.id) }) else { continue };
                    let mut fields: Vec<OverrideField> = n.component.overrides.iter().copied().filter(|f| !root || !OWN.contains(f)).collect();
                    // The box of a group follows from its layers, which hold the changes.
                    if layout::fits_children(&n.kind) && moved_inside(doc, n) {
                        fields.extend([OverrideField::Transform, OverrideField::Size]);
                    }
                    if fields.is_empty() {
                        continue;
                    }
                    if !root && fields.contains(&OverrideField::Size) && n.kind.is_container() {
                        let place = get(doc, original)?.transform;
                        apply_resize(doc, &mut tx.ed, original, n.size, place, false);
                    }
                    if let Some(m) = tx.ed.node(doc, original) {
                        fields.iter().for_each(|f| copy_field(*f, n, m));
                        if let (true, NodeKind::Text(from), NodeKind::Text(to)) = (fields.contains(&OverrideField::Size), &n.kind, &mut m.kind) {
                            to.auto_resize = from.auto_resize;
                        }
                    }
                    if !fields.contains(&OverrideField::Size) {
                        refit_text(doc, &mut tx.ed, original);
                    }
                    clear(doc, tx, n.id, &fields);
                }
                layout::layout_node(doc, &mut tx.ed, main);
                layout::relayout_around(doc, &mut tx.ed, main);
                Ok(())
            })?;
            Ok(())
        })
    }
}

/// A nested instance that was detached keeps its link, but follows nothing any more.
fn is_detached(n: &Node) -> bool {
    !is_instance(n) && n.component.overrides.contains(&OverrideField::MainComponent)
}

fn moved_inside(doc: &Document, group: &Node) -> bool {
    let own = |n: &Node| [OverrideField::Transform, OverrideField::Size].iter().any(|f| n.component.overrides.contains(f));
    group.children.iter().filter_map(|c| doc.get(*c)).any(|n| own(n) || (layout::fits_children(&n.kind) && moved_inside(doc, n)))
}

fn clear(doc: &mut Document, tx: &mut Tx, id: NodeId, fields: &[OverrideField]) {
    if let Some(n) = tx.ed.node(doc, id) {
        n.component.overrides.retain(|f| !fields.contains(f));
    }
}

/// The layer that `n` copies. For an instance by itself that is its main component.
fn main_layer<'a>(doc: &'a Document, n: &Node) -> Option<&'a Node> {
    let own = || instance_component(n).filter(|_| !in_instance(doc, n.id));
    own().or(n.component.source).and_then(|m| doc.get(m))
}

/// The instances that hold `id`, itself included, outermost first.
fn instances_around(doc: &Document, id: NodeId) -> Vec<NodeId> {
    let own = doc.get(id).into_iter();
    let mut out: Vec<NodeId> = own.chain(ancestors(doc, id)).filter(|n| is_instance(n)).map(|n| n.id).collect();
    out.reverse();
    out
}

fn shown_value(doc: &Document, value: &vds_doc::PropValue) -> String {
    match value {
        vds_doc::PropValue::Bool(true) => "on".into(),
        vds_doc::PropValue::Bool(false) => "off".into(),
        vds_doc::PropValue::Text(t) => quoted(t),
        vds_doc::PropValue::Variant(v) => v.clone(),
        vds_doc::PropValue::Instance(id) => component_name(doc, *id),
    }
}

fn component_name(doc: &Document, id: NodeId) -> String {
    let set = vds_doc::variant_set(doc, id).and_then(|s| doc.get(s));
    let own = doc.get(id).map_or("a component that is gone", |n| n.name.as_str());
    set.map_or_else(|| own.into(), |s| format!("{} ({own})", s.name))
}

fn quoted(text: &str) -> String {
    let line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = line.chars().take(40).collect();
    if short.len() < line.len() { format!("\"{short}...\"") } else { format!("\"{short}\"") }
}

fn number(v: f32) -> String {
    format!("{}", (v * 100.).round() / 100.)
}

/// The size as far as someone chose it. What follows from the content cannot be taken back.
fn own_size(main: &Node, n: &Node) -> Option<String> {
    let follows = follows_content(n);
    let (across, down) = (n.size.x != main.size.x && !follows.0, n.size.y != main.size.y && !follows.1);
    match (across, down) {
        _ if follows != follows_content(main) || follows == (false, false) => Some(in_words_size(n)),
        (true, _) => Some(format!("Width is {}", number(n.size.x))),
        (_, true) => Some(format!("Height is {}", number(n.size.y))),
        _ => None,
    }
}

fn in_words_size(n: &Node) -> String {
    format!("Size is {} by {}", number(n.size.x), number(n.size.y))
}

fn in_words(doc: &Document, n: &Node, field: OverrideField) -> String {
    match field {
        OverrideField::Name => format!("Named {}", quoted(&n.name)),
        OverrideField::Visible if n.visible => "Shown".into(),
        OverrideField::Visible => "Hidden".into(),
        OverrideField::Locked if n.locked => "Locked".into(),
        OverrideField::Locked => "Unlocked".into(),
        OverrideField::Opacity => format!("Opacity is {}%", number(n.opacity * 100.)),
        OverrideField::Blend => "Blend mode changed".into(),
        OverrideField::Size => in_words_size(n),
        OverrideField::Transform => "Moved or turned".into(),
        OverrideField::Fills if n.fills.is_empty() => "Fill removed".into(),
        OverrideField::Fills => "Fill changed".into(),
        OverrideField::Stroke => "Stroke changed".into(),
        OverrideField::Effects => "Effects changed".into(),
        OverrideField::CornerRadii => "Corners changed".into(),
        OverrideField::Characters => match &n.kind {
            NodeKind::Text(t) => format!("Text is {}", quoted(&t.content)),
            _ => "Text changed".into(),
        },
        OverrideField::TextStyle => "Text style changed".into(),
        OverrideField::Layout => "Layout changed".into(),
        OverrideField::MainComponent => match instance_component(n) {
            Some(c) => format!("Swapped for {}", component_name(doc, c)),
            None => "Swapped".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{Color, Constraint, Paint, Vec2};

    /// A component with a box and a nested instance, and an instance of it.
    fn card(e: &mut Editor) -> [NodeId; 5] {
        let page = e.page();
        let icons = [600., 700.].map(|x| {
            let f = frame(e, page, x, 0., 16., 16.);
            rect(e, f, 2., 2., 8., 8.);
            e.rename(f, if x > 650. { "Star" } else { "Dot" }).unwrap();
            e.create_component(f).unwrap()
        });
        let f = frame(e, page, 0., 0., 100., 40.);
        let r = rect(e, f, 10., 10., 80., 20.);
        e.edit_nodes(&[r], |n| n.constraints.horizontal = Constraint::Stretch).unwrap();
        e.create_component(f).unwrap();
        e.create_instance(icons[0], f, Vec2::new(5., 5.)).unwrap();
        let i = e.create_instance(f, page, Vec2::new(0., 200.)).unwrap();
        [f, r, i, icons[0], icons[1]]
    }

    fn words(e: &Editor, id: NodeId) -> Vec<String> {
        e.instance_changes(id).unwrap().into_iter().map(|c| c.text).collect()
    }

    fn red() -> Vec<Paint> {
        vec![Paint::solid(Color::rgb(255, 0, 0))]
    }

    #[test]
    fn changes_are_told_and_taken_back_one_by_one() {
        let mut e = editor();
        let [main, r, i, _, star] = card(&mut e);
        assert!(words(&e, i).is_empty());
        let [copy, icon] = children(&e, i)[..] else { panic!() };
        e.edit_nodes(&[copy], |n| {
            n.fills = red();
            n.opacity = 0.5;
        })
        .unwrap();
        e.set_visible(&[copy], false).unwrap();
        e.swap_instance(icon, star).unwrap();
        e.place(&[i], Placement { w: Some(150.), ..Default::default() }).unwrap();
        let told = words(&e, i);
        for text in ["Size is 150 by 40", "Fill changed", "Opacity is 50%", "Hidden", "Swapped for Star"] {
            assert!(told.contains(&text.to_string()), "{text} in {told:?}");
        }
        assert_eq!(told.len(), 5, "{told:?}");
        one_step(&mut e, |e| e.reset_changes(&[copy], OverrideField::Fills).unwrap());
        assert_eq!(e.node(copy).unwrap().fills, e.node(r).unwrap().fills);
        assert_eq!((e.node(copy).unwrap().opacity, world(&e, copy)[2]), (0.5, 130.));
        one_step(&mut e, |e| e.reset_changes(&[i], OverrideField::Size).unwrap());
        assert_eq!((world(&e, i)[2], world(&e, copy)[2]), (100., 80.));
        one_step(&mut e, |e| e.reset_changes(&[icon], OverrideField::MainComponent).unwrap());
        assert_eq!(words(&e, i).len(), 2, "{:?}", words(&e, i));
        refused(&mut e, |e| e.reset_changes(&[main], OverrideField::Size));
        assert!(e.instance_changes(copy).is_err());
    }

    #[test]
    fn pushed_changes_reach_the_other_instances() {
        let mut e = editor();
        let page = e.page();
        let [main, r, i, _, star] = card(&mut e);
        let j = e.create_instance(main, page, Vec2::new(0., 400.)).unwrap();
        let [copy, icon] = children(&e, i)[..] else { panic!() };
        e.edit_nodes(&[copy], |n| n.fills = red()).unwrap();
        e.swap_instance(icon, star).unwrap();
        let star_box = children(&e, icon)[0];
        e.edit_nodes(&[star_box], |n| n.opacity = 0.25).unwrap();
        e.place(&[i], Placement { w: Some(150.), ..Default::default() }).unwrap();
        let place = world(&e, main);
        one_step(&mut e, |e| e.push_changes_to_main(i).unwrap());
        assert_eq!(words(&e, i), [""; 0]);
        assert_eq!(world(&e, main), [place[0], place[1], 150., 40.]);
        assert_eq!((e.node(r).unwrap().fills.clone(), world(&e, r)[2]), (red(), 130.));
        for inst in [i, j] {
            let [b, icon] = children(&e, inst)[..] else { panic!() };
            assert_eq!((world(&e, inst)[2], world(&e, b)[2], e.node(b).unwrap().fills.clone()), (150., 130., red()));
            assert_eq!(instance_component(e.node(icon).unwrap()), Some(star));
            assert_eq!(e.node(children(&e, icon)[0]).unwrap().opacity, 0.25);
        }
        assert_ne!(e.node(children(&e, star)[0]).unwrap().opacity, 0.25, "the icon itself stays");
        refused(&mut e, |e| e.push_changes_to_main(icon));
        refused(&mut e, |e| e.push_changes_to_main(main));
        e.delete(&[main]).unwrap();
        refused(&mut e, |e| e.push_changes_to_main(i));
    }
}
