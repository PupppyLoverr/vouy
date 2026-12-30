// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Main components and their instances.

use vds_doc::{Command, NodeId, OverrideField, PropValue, Vec2, instance_component, variant_set};
use vds_engine::components::{instance_shapes, settle_instance};
use vds_engine::layout;

use super::properties::{nests, set_value, shown_component, swap_property};
use super::variants::{show, values_of};
use super::*;
use crate::editor::{EditError, EditResult, Editor, to_local};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentInfo {
    pub id: NodeId,
    /// For a variant this starts with the name of its set.
    pub name: String,
    pub page: NodeId,
}

impl Editor {
    /// Makes a main component of a layer and selects it. A shape or a text gets a component around it.
    pub fn create_component(&mut self, id: NodeId) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let n = layer(doc, id)?;
            if is_component(n) {
                return Ok(id);
            }
            check_movable(doc, &[id])?;
            if ancestors(doc, id).any(is_main) || subtree(doc, id).iter().any(is_main) {
                return Err(EditError::invalid("A component cannot hold another main component. Use an instance of it."));
            }
            let cmd = vds_doc::create_component(doc, id);
            tx.cmd(doc, cmd)?;
            let made = [Some(id), layer(doc, id)?.parent].into_iter().flatten().find(|id| doc.get(*id).is_some_and(is_component));
            let made = made.ok_or_else(|| EditError::invalid("This layer cannot become a component."))?;
            layout::relayout_around(doc, &mut tx.ed, made);
            Ok(made)
        })
    }

    /// Adds an instance of a component with its top left corner at the page point `at`, and
    /// selects it. For a set it shows the variant with the default values.
    pub fn create_instance(&mut self, component: NodeId, parent: NodeId, at: Vec2) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let component = shown_component(doc, component, &[])?;
            put_instance(doc, tx, component, parent, usize::MAX, at)
        })
    }

    /// Turns instances into plain frames.
    pub fn detach(&mut self, ids: &[NodeId]) -> EditResult {
        self.each_instance(ids, |doc, tx, id| {
            let links = prototype::mirrored(doc, id);
            let cmd = vds_doc::detach_instance(doc, id);
            tx.cmd(doc, cmd)?;
            prototype::take_over(doc, tx, links);
            Ok(())
        })
    }

    /// Drops every change that was made to instances, apart from their place.
    pub fn reset_instance(&mut self, ids: &[NodeId]) -> EditResult {
        self.each_instance(ids, |doc, tx, id| {
            let main = instance_component(get(doc, id)?).and_then(|c| doc.get(c));
            if main.is_none() {
                return Err(EditError::invalid("The main component of this instance no longer exists."));
            }
            let was = instance_shapes(doc, id);
            let cmd = vds_doc::reset_instance(doc, id);
            tx.cmd(doc, cmd)?;
            prototype::reset(doc, tx, id);
            settle_instance(doc, &mut tx.ed, id, &was);
            Ok(())
        })
    }

    pub(super) fn each_instance(&mut self, ids: &[NodeId], mut f: impl FnMut(&mut Document, &mut Tx, NodeId) -> EditResult) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            check_layers(doc, ids)?;
            let mut instances = Vec::new();
            ids.iter().filter(|id| doc.get(**id).is_some_and(is_instance)).for_each(|id| push_new(&mut instances, *id));
            if instances.is_empty() && !ids.is_empty() {
                return Err(EditError::invalid("Select an instance of a component."));
            }
            instances.iter().try_for_each(|id| f(doc, tx, *id))?;
            instances.iter().for_each(|id| layout::relayout_up(doc, &mut tx.ed, *id));
            Ok(())
        })?;
        Ok(())
    }

    /// Every main component, page by page.
    pub fn components(&self) -> Vec<ComponentInfo> {
        let mut out = Vec::new();
        for page in &self.doc.pages {
            self.doc.walk(*page, |n, _| {
                if is_component(n) {
                    let set = variant_set(&self.doc, n.id).and_then(|s| self.doc.get(s));
                    let name = set.map_or_else(|| n.name.clone(), |s| format!("{}/{}", s.name, n.name));
                    out.push(ComponentInfo { id: n.id, name, page: *page });
                }
            });
        }
        out
    }

    /// Makes an instance show another component, or for a set the variant that is most like the
    /// one it shows now. Changes carry over to layers with the same name. Where a property of the
    /// instance around it decides what is shown, that property is set.
    pub fn swap_instance(&mut self, id: NodeId, component: NodeId) -> EditResult {
        self.transact_at_rest(|doc, tx| swap(doc, tx, id, component))?;
        Ok(())
    }
}

pub(super) fn swap(doc: &mut Document, tx: &mut Tx, id: NodeId, component: NodeId) -> EditResult {
    let n = layer(doc, id)?;
    if !is_instance(n) {
        return Err(EditError::invalid("Select an instance of a component."));
    }
    let now = instance_component(n);
    let component = shown_component(doc, component, &now.map(|c| values_of(doc, c)).unwrap_or_default())?;
    if now == Some(component) {
        return Ok(());
    }
    nests(doc, component, n.parent)?;
    if let Some((holder, name)) = swap_property(doc, id) {
        set_value(doc, tx, holder, &name, Some(PropValue::Instance(component)))?;
        layout::relayout_up(doc, &mut tx.ed, holder);
        return Ok(());
    }
    show(doc, tx, id, component)?;
    if in_instance(doc, id)
        && !get(doc, id)?.component.overrides.contains(&OverrideField::MainComponent)
        && let Some(n) = tx.ed.node(doc, id)
    {
        n.component.overrides.insert(OverrideField::MainComponent);
    }
    Ok(())
}

/// Adds an instance of a main component with its top left corner at the page point `at`.
pub(super) fn put_instance(doc: &mut Document, tx: &mut Tx, component: NodeId, parent: NodeId, index: usize, at: Vec2) -> EditResult<NodeId> {
    check_room(doc, parent, &[])?;
    nests(doc, component, Some(parent))?;
    page_inverse(doc, parent)?;
    if !(at.x.is_finite() && at.y.is_finite()) {
        return Err(EditError::invalid("That number is too large."));
    }
    let at = to_local(doc, parent, at);
    let at = Vec2::new(at.x.round(), at.y.round());
    let Command::Insert { parent, mut nodes, .. } = vds_doc::create_instance(doc, component, parent, at) else {
        return Err(EditError::invalid("The instance cannot be placed here."));
    };
    if let Some(root) = nodes.first_mut() {
        root.layout_child.absolute = false;
        root.locked = false;
    }
    insert_subtree(doc, tx, parent, index, nodes)
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{AutoLayout, Color, Constraint, LayoutDirection, NodeKind, OverrideField, Paint, Sizing, StyleProperty, TextAutoResize};

    fn button(e: &mut Editor) -> (NodeId, NodeId) {
        let page = e.page();
        let f = frame(e, page, 0., 0., 100., 40.);
        let r = rect(e, f, 10., 10., 20., 20.);
        e.rename(f, "Button").unwrap();
        e.create_component(f).unwrap();
        (f, r)
    }

    #[test]
    fn instances_follow_their_component() {
        let mut e = editor();
        let page = e.page();
        let (main, r) = button(&mut e);
        assert_eq!(e.components(), [ComponentInfo { id: main, name: "Button".into(), page }]);
        let i = one_step(&mut e, |e| e.create_instance(main, page, Vec2::new(200., 5.)).unwrap());
        assert_eq!(world(&e, i), [200., 5., 100., 40.]);
        assert_eq!(e.selection(), [i]);
        let copy = children(&e, i)[0];
        one_step(&mut e, |e| e.place(&[r], Placement { x: Some(50.), ..Default::default() }).unwrap());
        assert_eq!(world(&e, copy)[0], 250.);
        let red = vec![Paint::solid(Color::rgb(255, 0, 0))];
        e.edit_nodes(&[copy], |n| n.fills = red.clone()).unwrap();
        e.edit_nodes(&[r], |n| n.fills.clear()).unwrap();
        assert_eq!(e.node(copy).unwrap().fills, red);
        one_step(&mut e, |e| e.reset_instance(&[i]).unwrap());
        assert!(e.node(children(&e, i)[0]).unwrap().fills.is_empty());
        assert_eq!(world(&e, i)[0], 200.);
        one_step(&mut e, |e| e.detach(&[i]).unwrap());
        assert!(matches!(e.node(i).unwrap().kind, NodeKind::Frame(_)));
        refused(&mut e, |e| e.detach(&[i]));
        assert!(e.detach(&[]).is_ok());
    }

    #[test]
    fn many_components_changed_at_once_all_reach_their_instances() {
        let mut e = editor();
        let page = e.page();
        let mut pairs = Vec::new();
        for i in 0..24 {
            let f = frame(&mut e, page, 0., i as f32 * 50., 10., 10.);
            e.create_component(f).unwrap();
            pairs.push((f, e.create_instance(f, page, Vec2::new(100., i as f32 * 50.)).unwrap()));
        }
        let mains: Vec<NodeId> = pairs.iter().map(|p| p.0).collect();
        e.edit_nodes(&mains, |n| n.opacity = 0.5).unwrap();
        assert!(pairs.iter().all(|(_, i)| e.node(*i).unwrap().opacity == 0.5));
    }

    #[test]
    fn a_shape_gets_a_component_around_it() {
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 5., 6., 10., 10.);
        let c = one_step(&mut e, |e| e.create_component(r).unwrap());
        assert_ne!(c, r);
        assert_eq!(children(&e, c), [r]);
        assert_eq!(world(&e, r), [5., 6., 10., 10.]);
        let state = e.state();
        assert_eq!(e.create_component(c).unwrap(), c);
        assert_eq!(e.state(), state);
        refused(&mut e, |e| e.create_component(r));
        refused(&mut e, |e| e.create_component(page));
    }

    #[test]
    fn the_layers_of_an_instance_stay_in_place() {
        let mut e = editor();
        let page = e.page();
        let (main, _) = button(&mut e);
        let i = e.create_instance(main, page, Vec2::ZERO).unwrap();
        let copy = children(&e, i)[0];
        let loose = rect(&mut e, page, 0., 0., 5., 5.);
        refused(&mut e, |e| e.move_to(&[copy], page, 0));
        refused(&mut e, |e| e.move_to(&[loose], i, 0));
        refused(&mut e, |e| e.group(&[copy]));
        refused(&mut e, |e| e.duplicate(&[copy], Vec2::ZERO));
        refused(&mut e, |e| e.reorder(&[copy], ZMove::Front));
        refused(&mut e, |e| e.insert(vds_doc::Node::new(NodeId(0), NodeKind::Rectangle), i, None));
        one_step(&mut e, |e| e.delete(&[copy]).unwrap());
        assert!(!e.node(copy).unwrap().visible);
    }

    #[test]
    fn a_component_never_holds_itself() {
        let mut e = editor();
        let page = e.page();
        let (main, _) = button(&mut e);
        refused(&mut e, |e| e.create_instance(main, main, Vec2::ZERO));
        let i = e.create_instance(main, page, Vec2::ZERO).unwrap();
        refused(&mut e, |e| e.move_to(&[i], main, 0));
        let other = frame(&mut e, page, 300., 0., 50., 50.);
        e.create_component(other).unwrap();
        e.move_to(&[i], other, 0).unwrap();
        refused(&mut e, |e| e.create_instance(other, main, Vec2::ZERO));
        refused(&mut e, |e| e.move_to(&[other], main, 0));
        refused(&mut e, |e| e.swap_instance(i, other));
        refused(&mut e, |e| e.create_instance(i, page, Vec2::ZERO));
    }

    #[test]
    fn swapping_takes_the_other_component_whole() {
        let mut e = editor();
        let page = e.page();
        let (main, _) = button(&mut e);
        let other = frame(&mut e, page, 300., 0., 70., 30.);
        e.rename(other, "Chip").unwrap();
        e.edit_nodes(&[other], |n| n.fills = vec![Paint::solid(Color::BLACK)]).unwrap();
        e.create_component(other).unwrap();
        let i = e.create_instance(main, page, Vec2::new(0., 100.)).unwrap();
        one_step(&mut e, |e| e.swap_instance(i, other).unwrap());
        let n = e.node(i).unwrap();
        assert_eq!((n.name.as_str(), n.children.len()), ("Chip", 0));
        assert_eq!(n.fills, [Paint::solid(Color::BLACK)]);
        assert_eq!(world(&e, i), [0., 100., 70., 30.]);
        let state = e.state();
        e.swap_instance(i, other).unwrap();
        assert_eq!(e.state(), state);
    }

    #[test]
    fn an_instance_outlives_its_component() {
        let mut e = editor();
        let page = e.page();
        let (main, _) = button(&mut e);
        let i = e.create_instance(main, page, Vec2::new(200., 0.)).unwrap();
        e.delete(&[main]).unwrap();
        assert_eq!(children(&e, i).len(), 1);
        refused(&mut e, |e| e.reset_instance(&[i]));
        e.detach(&[i]).unwrap();
        assert!(matches!(e.node(i).unwrap().kind, NodeKind::Frame(_)));
    }

    fn width(e: &mut Editor, id: NodeId, w: f32) {
        e.place(&[id], Placement { w: Some(w), ..Default::default() }).unwrap();
    }

    fn pin(e: &mut Editor, id: NodeId, horizontal: Constraint) {
        e.edit_nodes(&[id], |n| n.constraints.horizontal = horizontal).unwrap();
    }

    fn fade(e: &mut Editor, id: NodeId) {
        let to = e.node(id).unwrap().opacity * 0.9;
        one_step(e, |e| e.edit_nodes(&[id], |n| n.opacity = to).unwrap());
    }

    fn overrides(e: &Editor, id: NodeId) -> Vec<OverrideField> {
        e.node(id).unwrap().component.overrides.iter().copied().collect()
    }

    fn row(gap: f32) -> AutoLayout {
        AutoLayout { item_spacing: gap, primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, ..Default::default() }
    }

    /// A component that holds a label and an icon in a row.
    fn labelled(e: &mut Editor, x: f32, label: &str) -> [NodeId; 3] {
        let page = e.page();
        let f = frame(e, page, x, 0., 100., 40.);
        let t = text(e, f, label);
        e.rename(t, "label").unwrap();
        let icon = rect(e, f, 60., 0., 20., 20.);
        e.set_auto_layout(f, Some(row(10.))).unwrap();
        e.create_component(f).unwrap();
        [f, t, icon]
    }

    #[test]
    fn a_resized_instance_keeps_its_layout_when_the_component_changes() {
        let mut e = editor();
        let page = e.page();
        let main = frame(&mut e, page, 0., 0., 100., 40.);
        let wide = rect(&mut e, main, 10., 10., 80., 20.);
        let right = rect(&mut e, main, 80., 0., 10., 5.);
        let group = {
            let (a, b) = (rect(&mut e, main, 0., 30., 40., 5.), rect(&mut e, main, 40., 30., 10., 10.));
            e.group(&[a, b]).unwrap()
        };
        pin(&mut e, wide, Constraint::Stretch);
        pin(&mut e, right, Constraint::Max);
        pin(&mut e, group, Constraint::Scale);
        e.create_component(main).unwrap();
        let i = e.create_instance(main, page, Vec2::new(0., 100.)).unwrap();
        width(&mut e, i, 200.);
        let copies = children(&e, i);
        let all: Vec<NodeId> = copies.iter().copied().chain(children(&e, copies[2])).collect();
        let before: Vec<_> = all.iter().map(|id| world(&e, *id)).collect();
        assert_eq!((before[0], before[1], before[2]), ([10., 110., 180., 20.], [180., 100., 10., 5.], [0., 130., 100., 10.]));
        assert!(all.iter().all(|id| overrides(&e, *id).is_empty()));
        fade(&mut e, wide);
        fade(&mut e, main);
        one_step(&mut e, |e| e.nudge(&[main], 5., 5.).unwrap());
        assert_eq!(all.iter().map(|id| world(&e, *id)).collect::<Vec<_>>(), before);
        assert!(all.iter().all(|id| overrides(&e, *id).is_empty()));
        one_step(&mut e, |e| e.place(&[wide], Placement { h: Some(15.), ..Default::default() }).unwrap());
        assert_eq!(world(&e, copies[0]), [10., 110., 180., 15.]);
        one_step(&mut e, |e| e.reset_instance(&[i]).unwrap());
        assert_eq!((world(&e, i)[2], world(&e, copies[0])[2]), (100., 80.));
    }

    #[test]
    fn values_changed_in_a_resized_instance_are_not_moved_twice() {
        let mut e = editor();
        let page = e.page();
        let main = frame(&mut e, page, 0., 0., 100., 40.);
        let a = rect(&mut e, main, 80., 0., 10., 10.);
        let b = rect(&mut e, main, 10., 20., 80., 10.);
        pin(&mut e, a, Constraint::Max);
        pin(&mut e, b, Constraint::Stretch);
        e.create_component(main).unwrap();
        let i = e.create_instance(main, page, Vec2::new(0., 100.)).unwrap();
        width(&mut e, i, 200.);
        let k = children(&e, i);
        e.nudge(&[k[0]], -30., 0.).unwrap();
        width(&mut e, k[1], 60.);
        assert_eq!((world(&e, k[0]), world(&e, k[1])), ([150., 100., 10., 10.], [10., 120., 60., 10.]));
        fade(&mut e, a);
        fade(&mut e, main);
        assert_eq!((world(&e, k[0]), world(&e, k[1])), ([150., 100., 10., 10.], [10., 120., 60., 10.]));
        width(&mut e, i, 300.);
        fade(&mut e, b);
        assert_eq!((world(&e, k[0])[0], world(&e, k[1])[2]), (250., 160.));
    }

    #[test]
    fn a_changed_label_keeps_its_room_when_the_component_changes() {
        let mut e = editor();
        let page = e.page();
        let [main, label, icon] = labelled(&mut e, 0., "OK");
        let i = e.create_instance(main, page, Vec2::new(0., 100.)).unwrap();
        let k = children(&e, i);
        e.set_text(k[0], "A much longer label").unwrap();
        let before = [i, k[0], k[1]].map(|id| world(&e, id));
        assert_eq!(before[2][0], before[1][2] + 10.);
        fade(&mut e, icon);
        assert_eq!([i, k[0], k[1]].map(|id| world(&e, id)), before);
        assert!(overrides(&e, k[1]).is_empty());
        one_step(&mut e, |e| e.set_auto_layout(main, Some(row(30.))).unwrap());
        assert_eq!(world(&e, k[1])[0], before[1][2] + 30.);
        assert_eq!(world(&e, i)[2], before[0][2] + 20.);
        one_step(&mut e, |e| {
            e.edit_nodes(&[label], |n| {
                if let NodeKind::Text(t) = &mut n.kind {
                    t.style.font_size *= 2.
                }
            })
            .unwrap()
        });
        let long = world(&e, k[0]);
        assert!((long[2] - before[1][2] * 2.).abs() < 1., "{long:?}");
        assert_eq!(world(&e, k[1])[0], long[2] + 30.);
        one_step(&mut e, |e| e.set_text(label, "Fine").unwrap());
        assert_eq!(world(&e, k[0]), long);
    }

    #[test]
    fn a_hidden_layer_of_an_instance_leaves_no_gap_when_the_component_changes() {
        let mut e = editor();
        let page = e.page();
        let [main, _, icon] = labelled(&mut e, 0., "OK");
        let i = e.create_instance(main, page, Vec2::new(0., 100.)).unwrap();
        let k = children(&e, i);
        e.set_visible(&[k[0]], false).unwrap();
        assert_eq!((world(&e, k[1])[0], world(&e, i)[2]), (0., 20.));
        fade(&mut e, icon);
        assert_eq!((world(&e, k[1])[0], world(&e, i)[2]), (0., 20.));
    }

    #[test]
    fn nested_instances_keep_their_layout_when_either_component_changes() {
        let mut e = editor();
        let page = e.page();
        let inner = frame(&mut e, page, 0., 0., 100., 20.);
        let bar = rect(&mut e, inner, 10., 5., 80., 10.);
        pin(&mut e, bar, Constraint::Stretch);
        e.create_component(inner).unwrap();
        let outer = frame(&mut e, page, 0., 200., 120., 60.);
        let used = e.create_instance(inner, outer, Vec2::new(10., 210.)).unwrap();
        pin(&mut e, used, Constraint::Stretch);
        e.create_component(outer).unwrap();
        let i = e.create_instance(outer, page, Vec2::new(0., 400.)).unwrap();
        width(&mut e, i, 320.);
        let nested = children(&e, i)[0];
        let deep = children(&e, nested)[0];
        let wanted = ([10., 410., 300., 20.], [20., 415., 280., 10.]);
        assert_eq!((world(&e, nested), world(&e, deep)), wanted);
        for id in [bar, inner, used, outer] {
            fade(&mut e, id);
            assert_eq!((world(&e, nested), world(&e, deep)), wanted);
        }
        one_step(&mut e, |e| e.nudge(&[inner], 7., 0.).unwrap());
        assert_eq!((world(&e, nested), world(&e, deep)), wanted);
        assert!(overrides(&e, nested).is_empty() && overrides(&e, deep).is_empty());
        width(&mut e, used, 90.);
        assert_eq!(world(&e, deep), [20., 415., 270., 10.]);
        one_step(&mut e, |e| e.reset_instance(&[nested]).unwrap());
        assert_eq!(world(&e, deep), [20., 415., 270., 10.]);
    }

    #[test]
    fn a_deep_chain_of_components_settles_in_one_step() {
        let mut e = editor();
        let page = e.page();
        let [mut last, label, _] = labelled(&mut e, 0., "OK");
        let mut mains = vec![last];
        for depth in 1..12 {
            let f = frame(&mut e, page, 0., depth as f32 * 100., 50., 50.);
            e.create_instance(last, f, Vec2::ZERO).unwrap();
            rect(&mut e, f, 100., 0., 5., 5.);
            e.set_auto_layout(f, Some(row(1.))).unwrap();
            e.create_component(f).unwrap();
            mains.push(f);
            last = f;
        }
        one_step(&mut e, |e| e.set_text(label, "A much longer label").unwrap());
        let first = world(&e, mains[0])[2];
        for (depth, id) in mains.iter().enumerate() {
            assert!((world(&e, *id)[2] - first - depth as f32 * 6.).abs() < 0.05, "{depth}");
        }
    }

    #[test]
    fn filling_layers_and_wrapped_text_of_an_instance_are_not_changes() {
        let mut e = editor();
        let page = e.page();
        let main = frame(&mut e, page, 0., 0., 400., 100.);
        let t = text(&mut e, main, "some words that wrap when the instance gets narrow");
        let card = frame(&mut e, main, 0., 50., 100., 20.);
        let dot = rect(&mut e, card, 90., 0., 10., 10.);
        pin(&mut e, dot, Constraint::Max);
        e.set_auto_layout(main, Some(AutoLayout { direction: LayoutDirection::Vertical, primary_sizing: Sizing::Hug, ..Default::default() })).unwrap();
        e.edit_nodes(&[t, card], |n| n.layout_child.horizontal = Sizing::Fill).unwrap();
        e.create_component(main).unwrap();
        let i = e.create_instance(main, page, Vec2::new(0., 300.)).unwrap();
        width(&mut e, i, 120.);
        let k = children(&e, i);
        let copy = children(&e, k[1])[0];
        let wrapped = world(&e, k[0]);
        let place = [k[1], copy].map(|id| world(&e, id));
        assert_eq!((place[0][1], place[0][2], place[1][0]), (300. + wrapped[3], 120., 110.));
        for id in [k[0], k[1], copy] {
            assert!(overrides(&e, id).is_empty(), "{:?}", overrides(&e, id));
        }
        fade(&mut e, dot);
        fade(&mut e, t);
        assert_eq!((world(&e, k[0]), [k[1], copy].map(|id| world(&e, id))), (wrapped, place));
        e.edit_nodes(&[t], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.style.font_size = 30.
            }
        })
        .unwrap();
        assert!(matches!(&e.node(k[0]).unwrap().kind, NodeKind::Text(t) if t.style.font_size == 30.));
        assert_eq!(world(&e, k[1])[1], 300. + world(&e, k[0])[3]);
    }

    #[test]
    fn a_layer_resized_by_hand_in_a_hugging_instance_stays_changed() {
        let mut e = editor();
        let page = e.page();
        let [main, _, icon] = labelled(&mut e, 0., "OK");
        let i = e.create_instance(main, page, Vec2::new(0., 100.)).unwrap();
        let copy = children(&e, i)[1];
        width(&mut e, copy, 50.);
        assert!(overrides(&e, copy).contains(&OverrideField::Size));
        let wide = world(&e, i);
        fade(&mut e, icon);
        assert_eq!((world(&e, copy)[2], world(&e, i)), (50., wide));
    }

    #[test]
    fn a_vector_resized_in_an_instance_keeps_its_drawing_in_its_box() {
        let mut e = editor();
        let page = e.page();
        let main = frame(&mut e, page, 0., 0., 100., 40.);
        let v = curve(&mut e, main, 50., 30.);
        e.create_component(main).unwrap();
        let i = e.create_instance(main, page, Vec2::new(0., 100.)).unwrap();
        let copy = children(&e, i)[0];
        width(&mut e, copy, 100.);
        assert_eq!(curve_end(&e, copy), Vec2::new(100., 30.));
        fade(&mut e, v);
        assert_eq!((e.node(copy).unwrap().size, curve_end(&e, copy)), (Vec2::new(100., 30.), Vec2::new(100., 30.)));
    }

    #[test]
    fn own_style_links_of_an_instance_survive_a_change_of_the_component() {
        let mut e = editor();
        let page = e.page();
        let solid = |r, g, b| vec![Paint::solid(Color::rgb(r, g, b))];
        let (main, r) = button(&mut e);
        let label = text(&mut e, main, "Hi");
        let s = e.create_style("S", StyleProperty::Fill, r).unwrap();
        e.apply_style(&[label], &s).unwrap();
        let sample = rect(&mut e, page, 0., 300., 10., 10.);
        e.edit_nodes(&[sample], |n| n.fills = solid(0, 0, 255)).unwrap();
        let blue = e.create_style("Blue", StyleProperty::Fill, sample).unwrap();
        let [i, j, plain] = [200., 400., 600.].map(|x| e.create_instance(main, page, Vec2::new(x, 0.)).unwrap());
        let link = |e: &Editor, id| e.node(id).unwrap().style_refs.get("fill").cloned();
        e.apply_style(&children(&e, i), &blue).unwrap();
        let red = children(&e, j);
        e.edit_nodes(&red, |n| match &mut n.kind {
            NodeKind::Text(t) => t.style.fills = solid(255, 0, 0),
            _ => n.fills = solid(255, 0, 0),
        })
        .unwrap();
        fade(&mut e, r);
        fade(&mut e, label);
        assert!(children(&e, i).iter().all(|id| link(&e, *id) == Some(blue.clone())));
        assert!(red.iter().all(|id| link(&e, *id).is_none()));
        assert!(children(&e, plain).iter().all(|id| link(&e, *id) == Some(s.clone())));
        e.edit_nodes(&[sample], |n| n.fills = solid(0, 255, 0)).unwrap();
        e.update_style_from(&blue, sample).unwrap();
        assert_eq!(e.node(children(&e, i)[0]).unwrap().fills, solid(0, 255, 0));
        e.apply_style(&[r], &blue).unwrap();
        assert_eq!(link(&e, children(&e, plain)[0]), Some(blue));
    }

    #[test]
    fn a_style_with_the_same_values_is_still_a_change_of_an_instance() {
        let mut e = editor();
        let page = e.page();
        let (main, r) = button(&mut e);
        let style = e.create_style("Same", StyleProperty::Fill, r).unwrap();
        let link = |e: &Editor, id| e.node(id).unwrap().style_refs.get("fill").cloned();
        let unlink = |e: &mut Editor, id| e.edit_nodes(&[id], |n| drop(n.style_refs.remove("fill"))).unwrap();
        let [linked, unlinked] = [200., 400.].map(|x| e.create_instance(main, page, Vec2::new(x, 0.)).unwrap());
        let (linked, unlinked) = (children(&e, linked)[0], children(&e, unlinked)[0]);
        assert_eq!(link(&e, linked), Some(style.clone()));
        unlink(&mut e, unlinked);
        fade(&mut e, r);
        assert_eq!((link(&e, linked), link(&e, unlinked)), (Some(style.clone()), None));

        unlink(&mut e, r);
        assert_eq!(link(&e, linked), None);
        e.apply_style(&[linked], &style).unwrap();
        fade(&mut e, r);
        assert_eq!((link(&e, linked), link(&e, unlinked)), (Some(style), None));
    }

    #[test]
    fn a_swap_carries_style_links_and_makes_room_for_the_label() {
        let mut e = editor();
        let page = e.page();
        let [a, ..] = labelled(&mut e, 0., "OK");
        let [b, ..] = labelled(&mut e, 300., "Go");
        let sample = rect(&mut e, page, 0., 300., 10., 10.);
        let style = e.create_style("Dark", StyleProperty::Fill, sample).unwrap();
        let i = e.create_instance(a, page, Vec2::new(0., 100.)).unwrap();
        let label = children(&e, i)[0];
        e.set_text(label, "A much longer label").unwrap();
        e.apply_style(&[label], &style).unwrap();
        let wide = world(&e, label)[2];
        one_step(&mut e, |e| e.swap_instance(i, b).unwrap());
        let k = children(&e, i);
        assert_eq!((world(&e, k[0])[2], world(&e, k[1])[0], world(&e, i)[2]), (wide, wide + 10., wide + 30.));
        assert_eq!(e.node(k[0]).unwrap().style_refs.get("fill"), Some(&style));
        assert!(matches!(&e.node(k[0]).unwrap().kind, NodeKind::Text(t) if t.auto_resize == TextAutoResize::WidthAndHeight));
    }

    #[test]
    fn a_swap_forgets_the_size_that_came_from_the_old_content() {
        let mut e = editor();
        let page = e.page();
        let [button, ..] = labelled(&mut e, 0., "Go");
        let card = frame(&mut e, page, 400., 0., 200., 150.);
        e.create_component(card).unwrap();
        let i = e.create_instance(button, page, Vec2::new(0., 300.)).unwrap();
        let label = children(&e, i)[0];
        e.set_text(label, "A much longer label").unwrap();
        assert!(world(&e, i)[2] > world(&e, button)[2]);
        let told: Vec<String> = e.instance_changes(i).unwrap().into_iter().map(|c| c.text).collect();
        assert_eq!(told, ["Text is \"A much longer label\""]);
        one_step(&mut e, |e| e.swap_instance(i, card).unwrap());
        assert_eq!(world(&e, i), [0., 300., 200., 150.]);
        // A width set by hand stays, the height still comes from the component.
        let j = e.create_instance(button, page, Vec2::new(0., 600.)).unwrap();
        e.set_sizing(&[j], Some(Sizing::Fixed), None).unwrap();
        width(&mut e, j, 333.);
        e.swap_instance(j, card).unwrap();
        assert_eq!(world(&e, j), [0., 600., 333., 150.]);
    }

    #[test]
    fn swapping_a_nested_instance_leaves_it_in_place() {
        let mut e = editor();
        let page = e.page();
        let [a, ..] = labelled(&mut e, 0., "OK");
        let [b, ..] = labelled(&mut e, 300., "Go on");
        let outer = frame(&mut e, page, 0., 200., 300., 60.);
        e.create_instance(a, outer, Vec2::new(10., 220.)).unwrap();
        e.create_component(outer).unwrap();
        let i = e.create_instance(outer, page, Vec2::new(0., 400.)).unwrap();
        let nested = children(&e, i)[0];
        one_step(&mut e, |e| e.swap_instance(nested, b).unwrap());
        let [x, y, w, _] = world(&e, nested);
        assert_eq!((x, y, w), (10., 420., world(&e, b)[2]));
        fade(&mut e, b);
        fade(&mut e, outer);
        assert_eq!(world(&e, nested)[..2], [10., 420.]);
    }

    /// A button inside a card, a card on the page, and the button in it.
    fn card(e: &mut Editor, button: NodeId) -> (NodeId, NodeId, NodeId, NodeId) {
        let page = e.page();
        let card = frame(e, page, 0., 200., 200., 100.);
        e.create_component(card).unwrap();
        let inner = e.create_instance(button, card, Vec2::new(30., 30.)).unwrap();
        let copy = e.create_instance(card, page, Vec2::new(400., 200.)).unwrap();
        let nested = e.node(copy).unwrap().children[0];
        (card, inner, copy, nested)
    }

    #[test]
    fn a_nested_instance_that_was_detached_stays_as_it_is() {
        let mut e = editor();
        let (main, _) = button(&mut e);
        let (_, _, _, nested) = card(&mut e, main);
        e.detach(&[nested]).unwrap();
        let before = e.doc.nodes.len();
        e.edit_nodes(&[main], |n| n.opacity = 0.5).unwrap();
        assert!(matches!(e.node(nested).unwrap().kind, NodeKind::Frame(_)));
        assert_eq!((e.doc.nodes.len(), e.node(nested).unwrap().opacity), (before, 1.));
    }

    #[test]
    fn detaching_in_the_main_component_detaches_in_its_instances() {
        let mut e = editor();
        let (main, r) = button(&mut e);
        let (_, inner, _, nested) = card(&mut e, main);
        e.detach(&[inner]).unwrap();
        assert!(matches!(e.node(nested).unwrap().kind, NodeKind::Frame(_)));
        e.edit_nodes(&[r], |n| n.opacity = 0.5).unwrap();
        let kid = e.node(nested).unwrap().children[0];
        assert_eq!(e.node(kid).unwrap().opacity, 1.);
    }

    #[test]
    fn an_instance_inside_a_detached_one_keeps_its_place() {
        let mut e = editor();
        let (main, r) = button(&mut e);
        e.place(&[main], Placement { x: Some(-50.), y: Some(-70.), ..Default::default() }).unwrap();
        let (outer, _, _, _) = card(&mut e, main);
        let page = e.page();
        let sheet = frame(&mut e, page, 0., 500., 300., 200.);
        e.create_component(sheet).unwrap();
        e.create_instance(outer, sheet, Vec2::new(10., 10.)).unwrap();
        let copy = e.create_instance(sheet, page, Vec2::new(400., 500.)).unwrap();
        let mid = e.node(copy).unwrap().children[0];
        e.detach(&[mid]).unwrap();
        let kid = e.node(mid).unwrap().children[0];
        let place = e.node(kid).unwrap().transform;
        e.edit_nodes(&[r], |n| n.opacity = 0.5).unwrap();
        assert_eq!(e.node(kid).unwrap().transform, place);
        let inside = e.node(kid).unwrap().children[0];
        assert_eq!(e.node(inside).unwrap().opacity, 0.5);
    }

    #[test]
    fn a_turned_layer_in_auto_layout_keeps_its_turn() {
        let mut e = editor();
        let (main, r) = button(&mut e);
        e.set_auto_layout(main, Some(AutoLayout::default())).unwrap();
        let page = e.page();
        let copy = e.create_instance(main, page, Vec2::new(300., 0.)).unwrap();
        let kid = e.node(copy).unwrap().children[0];
        e.place(&[kid], Placement { rotation: Some(30.), ..Default::default() }).unwrap();
        let turn = e.node(kid).unwrap().transform.a;
        assert!(turn < 0.9);
        e.edit_nodes(&[r], |n| n.opacity = 0.5).unwrap();
        assert!((e.node(kid).unwrap().transform.a - turn).abs() < 1e-4);
    }

    #[test]
    fn an_instance_left_over_from_a_detached_one_keeps_later_changes() {
        let mut e = editor();
        let (main, r) = button(&mut e);
        let (_, _, copy, nested) = card(&mut e, main);
        e.detach(&[copy]).unwrap();
        e.place(&[nested], Placement { w: Some(150.), ..Default::default() }).unwrap();
        e.edit_nodes(&[r], |n| n.opacity = 0.5).unwrap();
        assert_eq!(e.node(nested).unwrap().size, Vec2::new(150., 40.));
    }
}
