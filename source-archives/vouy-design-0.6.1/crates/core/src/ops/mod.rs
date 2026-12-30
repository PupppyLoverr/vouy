// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Editing commands on an [`Editor`]. Each one is a single undo step.

mod arrange;
pub mod arrows;
mod assets;
mod clipboard;
pub mod colors;
mod comments;
mod components;
pub mod cutout;
mod data;
mod design_system;
mod effects;
mod entries;
mod exports;
mod film;
mod find;
mod guides;
mod handoff;
mod instances;
mod layers;
mod libraries;
mod look;
mod looks;
mod markup;
mod mask;
mod media;
pub mod motion;
mod motion_css;
#[cfg(test)]
mod motion_tests;
mod on_canvas;
pub mod original;
mod picture;
mod plugins;
mod pose;
mod properties;
mod props;
pub mod prototype;
mod repeat;
mod scale;
mod sections;
mod shapes;
mod styles;
mod text;
mod tidy;
mod tokens;
mod variables;
mod variants;
mod vector;

pub(crate) use media::{check_image, read_svg};

pub use arrange::{Align, Axis, Placement, fix_sizing, place_in};
pub use assets::{AssetInfo, MAX_DESCRIPTION, MAX_LINK, MainComponent, Thumbnail, ThumbnailCache, ThumbnailJob, is_web_link};
pub(crate) use clipboard::each_paints;
pub use clipboard::is_clip;
pub(crate) use comments::{keep_pins, pins};
pub use components::ComponentInfo;
pub(crate) use data::cells;
pub use data::{Filled, MAX_DATA_BYTES, MAX_ROWS, Sample, Slot, Source, Table};
pub use design_system::{SystemReport, Variation};
pub use effects::{BlurKind, GLASS_FILL, GLASS_PRESETS, GlassPreset, takes_glass};
pub(crate) use entries::expand;
pub(crate) use exports::export_jobs;
pub use exports::{ExportJob, PRESET_SCALES, PRESET_SIDES, next_preset};
pub use film::{Film, MAX_PICTURES};
pub use find::{FindQuery, Rename, Same};
pub use guides::{Aids, GridShape, GuideInfo, grid_shape, guide_line};
pub use handoff::{Code, Distance, UsedColor, UsedFont, code_assets, distances, recolor};
pub(crate) use handoff::{ModeAttribute, code_of, mode_attributes, tokens_css};
pub(crate) use handoff::{collections, css_blocks, free as free_name, plain_numbers, slug};
pub use instances::InstanceChange;
pub use layers::ZMove;
pub use libraries::LibraryInfo;
pub use look::{LookChange, MAX_SHAPE_POINTS};
pub use looks::{GRADIENT_PRESETS, GRAIN_PRESETS, GradientPreset, grain_effect, put_grain};
pub(crate) use markup::placement_of;
pub use markup::{Write, Written, markup_files};
pub use media::{IMAGE_FILES, ImageInfo, MAX_IMAGE_BYTES, MAX_IMAGE_SIDE, MAX_SVG_BYTES};
pub(crate) use motion_css::{OnSite, site_motion_css};
pub use motion_css::{ease_css, motion_css};
pub use on_canvas::gradient_handles;
pub use picture::PictureChange;
pub(crate) use picture::{crop_for, image_size, picture_box, top_picture};
pub use plugins::PluginReport;
pub use pose::{Pose, Stored};
pub(crate) use pose::{Posing, leave as leave_pose};
pub use properties::{ComponentProperty, InstanceProperty};
pub use props::Properties;
pub use repeat::{MAX_COPIES, Repeat};
pub use scale::SCALE_RANGE;
pub(crate) use scale::{scale_layers, scale_limits};
pub use shapes::WidthProfile;
pub use styles::{StyleInfo, unlink_changed};
pub use text::{Feature, TypeChange};
pub use tidy::{Arrange, GapBar, GapDrag, SmartGaps};
pub use tokens::{TokenChange, TokenPlan, TokenRow, TokenTarget};
pub use variables::{Binding, MAX_COLLECTIONS, MAX_MODES, MAX_VARIABLES, chosen_scopes, offered_everywhere, scopes_of};

use std::collections::{HashMap, HashSet};

use vds_doc::{Affine, Command, Document, Node, NodeId, NodeKind, Rect, Vec2, would_nest_in_itself};
use vds_engine::edit::{Edit, Tx};
use vds_engine::{layout, util};

use crate::editor::{EditError, EditResult, Editor};

const MAX_DEPTH: usize = 256;
const MAX_LAYERS: usize = 200_000;
const INSIDE_INSTANCE: &str = "Layers inside an instance cannot be added, removed or moved. Detach the instance first.";

impl Editor {
    /// Runs `f` as one undo step and selects the layers it returns.
    fn create(&mut self, f: impl FnOnce(&mut Document, &mut Tx) -> EditResult<Vec<NodeId>>) -> EditResult<Vec<NodeId>> {
        let (ids, _) = self.transact_at_rest(f)?;
        self.select_new(&ids);
        Ok(ids)
    }

    fn create_one(&mut self, f: impl FnOnce(&mut Document, &mut Tx) -> EditResult<NodeId>) -> EditResult<NodeId> {
        let (id, _) = self.transact_at_rest(f)?;
        self.select_new(&[id]);
        Ok(id)
    }

    /// Selects new layers, unless they are all on another page.
    fn select_new(&mut self, ids: &[NodeId]) {
        if ids.iter().any(|id| self.doc.page_of(*id) == Some(self.page())) {
            self.select(ids.iter().copied());
        }
    }
}

fn get(doc: &Document, id: NodeId) -> EditResult<&Node> {
    doc.get(id).ok_or(EditError::NoLayer(id.0))
}

/// A node that exists and is not a page.
fn layer(doc: &Document, id: NodeId) -> EditResult<&Node> {
    let n = get(doc, id)?;
    match n.kind {
        NodeKind::Page { .. } => Err(EditError::invalid("This works on layers, not on a page.")),
        _ if vds_doc::is_library_node(doc, id) => Err(properties::in_library()),
        _ => Ok(n),
    }
}

fn check_layers(doc: &Document, ids: &[NodeId]) -> EditResult {
    ids.iter().try_for_each(|id| layer(doc, *id).map(|_| ()))
}

fn parent_of(doc: &Document, id: NodeId) -> EditResult<NodeId> {
    layer(doc, id)?.parent.ok_or(EditError::NoLayer(id.0))
}

fn index_of(doc: &Document, parent: NodeId, id: NodeId) -> usize {
    doc.get(parent).and_then(|p| p.children.iter().position(|c| *c == id)).unwrap_or(0)
}

/// The layers of `ids` that no other one contains, in document order, back to front.
fn top_level(doc: &Document, ids: &[NodeId]) -> EditResult<Vec<NodeId>> {
    fn visit(doc: &Document, id: NodeId, ids: &HashSet<NodeId>, out: &mut Vec<NodeId>) {
        if ids.contains(&id) {
            out.push(id);
        } else if let Some(n) = doc.get(id) {
            n.children.iter().for_each(|c| visit(doc, *c, ids, out));
        }
    }
    check_layers(doc, ids)?;
    let wanted: HashSet<NodeId> = ids.iter().copied().collect();
    let mut out = Vec::new();
    if !wanted.is_empty() {
        doc.pages.iter().chain(&doc.library_page).for_each(|p| visit(doc, *p, &wanted, &mut out));
    }
    Ok(out)
}

fn ancestors(doc: &Document, id: NodeId) -> impl Iterator<Item = &Node> {
    let up = |n: &Node| n.parent.and_then(|p| doc.get(p));
    std::iter::successors(doc.get(id).and_then(up), move |n| up(n))
}

fn subtree(doc: &Document, id: NodeId) -> Vec<Node> {
    let mut out = Vec::new();
    doc.walk(id, |n, _| out.push(n.clone()));
    out
}

fn is_instance(n: &Node) -> bool {
    matches!(n.kind, NodeKind::Instance { .. })
}

fn is_main(n: &Node) -> bool {
    matches!(n.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_))
}

/// Whether the layer belongs to the copy an instance holds.
fn in_instance(doc: &Document, id: NodeId) -> bool {
    ancestors(doc, id).any(is_instance)
}

/// Refuses layers whose place in the tree is set by a main component.
fn check_movable(doc: &Document, ids: &[NodeId]) -> EditResult {
    match ids.iter().any(|id| in_instance(doc, *id)) {
        true => Err(EditError::invalid(INSIDE_INSTANCE)),
        false => Ok(()),
    }
}

/// Whether the subtree `nodes` (root first) may become a child of `parent`.
fn check_room(doc: &Document, parent: NodeId, nodes: &[Node]) -> EditResult {
    let p = get(doc, parent)?;
    if is_instance(p) || in_instance(doc, parent) {
        return Err(EditError::invalid(INSIDE_INSTANCE));
    }
    if !p.kind.is_container() || matches!(p.kind, NodeKind::Table(_)) {
        return Err(EditError::invalid("This layer cannot hold other layers."));
    }
    check_depth(doc, parent, levels(nodes))?;
    if matches!(p.kind, NodeKind::ComponentSet(_)) && !nodes.first().is_some_and(|n| matches!(n.kind, NodeKind::Component(_))) {
        return Err(EditError::invalid("A component set can only hold components."));
    }
    let in_component = is_component(p) || ancestors(doc, parent).any(is_component);
    if in_component && nodes.iter().any(is_main) {
        return Err(EditError::invalid("A component cannot hold another main component. Use an instance of it."));
    }
    let loops = |n: &Node| vds_doc::instance_component(n).is_some_and(|c| would_nest_in_itself(doc, c, Some(parent)));
    if in_component && nodes.iter().any(loops) {
        return Err(EditError::invalid("A component cannot hold an instance of itself."));
    }
    Ok(())
}

/// Whether `levels` more levels fit under `parent`. Deeper files cannot be opened.
fn check_depth(doc: &Document, parent: NodeId, levels: usize) -> EditResult {
    match ancestors(doc, parent).count() + levels <= MAX_DEPTH {
        true => Ok(()),
        false => Err(EditError::invalid("The layers are nested too deeply.")),
    }
}

/// How many levels a subtree has. Parents come before their children in `nodes`.
fn levels(nodes: &[Node]) -> usize {
    let mut depth: HashMap<NodeId, usize> = HashMap::new();
    for n in nodes {
        let above = n.parent.and_then(|p| depth.get(&p).copied()).unwrap_or(0);
        depth.insert(n.id, above + 1);
    }
    depth.into_values().max().unwrap_or(0)
}

fn is_component(n: &Node) -> bool {
    matches!(n.kind, NodeKind::Component(_))
}

/// Checks that `nodes` is one tree that starts with its root and uses each id once.
fn check_tree(nodes: &[Node]) -> EditResult {
    let broken = || EditError::invalid("These layers are not linked correctly.");
    let by_id: HashMap<NodeId, &Node> = nodes.iter().map(|n| (n.id, n)).collect();
    let root = nodes.first().ok_or_else(broken)?;
    if by_id.len() != nodes.len() {
        return Err(broken());
    }
    let mut seen = 0;
    let mut open = vec![(root, 1)];
    while let Some((n, depth)) = open.pop() {
        seen += 1;
        if seen > nodes.len() || depth > MAX_DEPTH || matches!(n.kind, NodeKind::Page { .. }) || (!n.children.is_empty() && !n.kind.is_container()) {
            return Err(broken());
        }
        for c in &n.children {
            let child = by_id.get(c).filter(|c| c.parent == Some(n.id)).ok_or_else(broken)?;
            open.push((child, depth + 1));
        }
    }
    if seen == nodes.len() { Ok(()) } else { Err(broken()) }
}

/// Inserts a checked subtree and lays it out with its surroundings.
fn insert_subtree(doc: &mut Document, tx: &mut Tx, parent: NodeId, index: usize, nodes: Vec<Node>) -> EditResult<NodeId> {
    let root = add_subtree(doc, tx, parent, index, nodes)?;
    layout::relayout_around(doc, &mut tx.ed, root);
    Ok(root)
}

fn add_subtree(doc: &mut Document, tx: &mut Tx, parent: NodeId, index: usize, nodes: Vec<Node>) -> EditResult<NodeId> {
    check_room(doc, parent, &nodes)?;
    if doc.nodes.len() + nodes.len() > MAX_LAYERS {
        return Err(EditError::invalid("The document would hold too many layers."));
    }
    let root = nodes.first().map(|n| n.id).ok_or_else(|| EditError::invalid("There is nothing to insert."))?;
    tx.cmd(doc, Command::Insert { parent, index, nodes })?;
    Ok(root)
}

fn page_inverse(doc: &Document, id: NodeId) -> EditResult<Affine> {
    doc.world_transform(id).invert().ok_or_else(|| EditError::invalid("The layer around it has no size, so nothing can be placed in it."))
}

/// Turns a movement on the page into one in the parent of `id`.
fn delta_in_parent(doc: &Document, id: NodeId, d: Vec2) -> Vec2 {
    let parent = doc.get(id).and_then(|n| n.parent).map(|p| doc.world_transform(p)).unwrap_or_default();
    let turn = Affine { tx: 0., ty: 0., ..parent };
    turn.invert().unwrap_or_default().apply(d)
}

/// The box `n` covers in its parent.
fn box_in_parent(n: &Node) -> Rect {
    util::aabb_of(&util::rect_corners(&n.local_bounds()).map(|p| n.transform.apply(p)))
}

fn center(r: &Rect) -> Vec2 {
    Vec2::new(r.x + r.w / 2., r.y + r.h / 2.)
}

fn auto_layout_of(n: &Node) -> Option<&vds_doc::AutoLayout> {
    n.kind.frame_props().and_then(|f| f.auto_layout.as_ref())
}

/// Whether an auto layout decides where the layer sits.
pub(crate) fn in_flow(doc: &Document, id: NodeId) -> bool {
    doc.get(id).is_some_and(|n| !n.layout_child.absolute && n.parent.and_then(|p| doc.get(p)).and_then(auto_layout_of).is_some())
}

/// Removes groups that lost their last layer. Returns the parents that are still there.
fn drop_empty(doc: &mut Document, tx: &mut Tx, parents: &[NodeId]) -> EditResult<Vec<NodeId>> {
    let mut left = Vec::new();
    for p in parents {
        let mut cur = *p;
        while let Some(n) = doc.get(cur) {
            let hollow = n.children.is_empty() && matches!(n.kind, NodeKind::Group | NodeKind::BooleanOp(_) | NodeKind::ComponentSet(_));
            let Some(up) = n.parent.filter(|_| hollow) else {
                if !left.contains(&cur) {
                    left.push(cur);
                }
                break;
            };
            tx.cmd(doc, Command::Remove { id: cur })?;
            cur = up;
        }
    }
    Ok(left)
}

/// Lays out containers whose children changed. Pages have no layout.
fn relayout(doc: &mut Document, ed: &mut Edit, parents: &[NodeId]) {
    for p in parents {
        if doc.get(*p).is_some_and(|n| !matches!(n.kind, NodeKind::Page { .. })) {
            layout::relayout_around(doc, ed, *p);
        }
    }
}

fn push_new(list: &mut Vec<NodeId>, id: NodeId) {
    if !list.contains(&id) {
        list.push(id);
    }
}

fn unique_name(doc: &Document, base: &str) -> String {
    let taken: HashSet<&str> = doc.nodes.values().map(|n| n.name.as_str()).filter(|n| n.starts_with(base)).collect();
    let mut i = 1;
    loop {
        let name = format!("{base} {i}");
        if !taken.contains(name.as_str()) {
            return name;
        }
        i += 1;
    }
}

/// What a layer of this kind is called before anyone names it.
fn kind_name(kind: &NodeKind) -> &'static str {
    use vds_doc::BooleanOp::*;
    match kind {
        NodeKind::BooleanOp(Subtract) => "Subtract",
        NodeKind::BooleanOp(Intersect) => "Intersect",
        NodeKind::BooleanOp(Exclude) => "Exclude",
        k => k.default_name(),
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    pub fn editor() -> Editor {
        Editor::blank("t")
    }

    pub fn rect(e: &mut Editor, parent: NodeId, x: f32, y: f32, w: f32, h: f32) -> NodeId {
        e.insert(Node::rectangle(NodeId(0), Rect::new(x, y, w, h)), parent, None).unwrap()
    }

    pub fn frame(e: &mut Editor, parent: NodeId, x: f32, y: f32, w: f32, h: f32) -> NodeId {
        e.insert(Node::frame(NodeId(0), Rect::new(x, y, w, h)), parent, None).unwrap()
    }

    pub fn text(e: &mut Editor, parent: NodeId, content: &str) -> NodeId {
        e.insert(Node::text(NodeId(0), Rect::default(), content, Default::default()), parent, None).unwrap()
    }

    /// A straight line from the top left to the bottom right of its box, as a vector.
    pub fn curve(e: &mut Editor, parent: NodeId, w: f32, h: f32) -> NodeId {
        use vds_doc::{FillRule, Path, PathCmd};
        let path = Path { cmds: vec![PathCmd::MoveTo(Vec2::ZERO), PathCmd::LineTo(Vec2::new(w, h))], fill_rule: FillRule::NonZero };
        let n = Node { size: Vec2::new(w, h), ..Node::new(NodeId(0), NodeKind::Vector { paths: vec![path], network: None }) };
        e.insert(n, parent, None).unwrap()
    }

    pub fn curve_end(e: &Editor, id: NodeId) -> Vec2 {
        match &e.node(id).unwrap().kind {
            NodeKind::Vector { paths, .. } => match paths[0].cmds[1] {
                vds_doc::PathCmd::LineTo(p) => p,
                _ => panic!(),
            },
            _ => panic!(),
        }
    }

    pub fn world(e: &Editor, id: NodeId) -> [f32; 4] {
        let r = e.bounds(id).unwrap();
        [r.x, r.y, r.w, r.h].map(|v| (v * 100.).round() / 100.)
    }

    pub fn children(e: &Editor, id: NodeId) -> Vec<NodeId> {
        e.node(id).unwrap().children.clone()
    }

    pub fn json(e: &Editor) -> serde_json::Value {
        let mut v = serde_json::to_value(&e.doc).unwrap();
        v.as_object_mut().unwrap().remove("next_id");
        v.as_object_mut().unwrap().remove("images");
        v
    }

    /// Runs `f` and checks that it is exactly one undo step that undo and redo reproduce.
    pub fn one_step<T>(e: &mut Editor, f: impl FnOnce(&mut Editor) -> T) -> T {
        let (before, state) = (json(e), e.state());
        let out = f(e);
        assert_ne!(e.state(), state, "nothing was recorded");
        let (after, selection) = (json(e), e.selection().to_vec());
        assert!(e.undo().unwrap());
        assert_eq!(e.state(), state, "more than one step");
        assert_eq!(json(e), before);
        assert!(e.redo().unwrap());
        assert_eq!(json(e), after);
        e.select(selection);
        out
    }

    /// Runs `f`, which must fail and leave the document alone.
    pub fn refused<T: std::fmt::Debug>(e: &mut Editor, f: impl FnOnce(&mut Editor) -> EditResult<T>) -> String {
        let (before, state) = (json(e), e.state());
        let message = f(e).unwrap_err().to_string();
        assert_eq!(json(e), before);
        assert_eq!(e.state(), state);
        message
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use vds_doc::{Constraint, OverrideField, PropKind, PropValue, Sizing};

    fn seeds() -> u64 {
        std::env::var("VOUY_DESIGN_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(16)
    }

    #[test]
    fn top_level_skips_nested_layers_and_sorts_by_document_order() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 100.);
        let inner = rect(&mut e, f, 0., 0., 10., 10.);
        let top = rect(&mut e, page, 0., 0., 10., 10.);
        assert_eq!(top_level(&e.doc, &[top, inner, f, top]).unwrap(), [f, top]);
        assert!(matches!(top_level(&e.doc, &[NodeId(99)]), Err(EditError::NoLayer(99))));
        assert!(top_level(&e.doc, &[page]).is_err());
    }

    #[test]
    fn trees_with_bad_links_are_refused() {
        let mut a = Node::new(NodeId(1), NodeKind::Group);
        let mut b = Node::new(NodeId(2), NodeKind::Rectangle);
        assert!(check_tree(&[]).is_err());
        assert!(check_tree(&[a.clone(), b.clone()]).is_err());
        a.children = vec![NodeId(2)];
        assert!(check_tree(&[a.clone(), b.clone()]).is_err());
        b.parent = Some(NodeId(1));
        assert!(check_tree(&[a.clone(), b.clone()]).is_ok());
        a.children = vec![NodeId(2), NodeId(2)];
        assert!(check_tree(&[a.clone(), b.clone()]).is_err());
        a.children = vec![NodeId(1)];
        a.parent = Some(NodeId(1));
        assert!(check_tree(&[a]).is_err());
    }

    #[test]
    fn a_long_chain_is_refused_without_overflowing() {
        let n = 50_000;
        let chain: Vec<Node> = (1..=n)
            .map(|i| {
                let mut g = Node::new(NodeId(i), NodeKind::Group);
                g.parent = (i > 1).then(|| NodeId(i - 1));
                g.children = if i < n { vec![NodeId(i + 1)] } else { vec![] };
                g
            })
            .collect();
        assert!(check_tree(&chain).is_err());
    }

    /// Every layer is reachable once, linked both ways, and has only finite numbers.
    fn check_sound(e: &Editor) {
        let mut seen = 0;
        let mut open: Vec<(NodeId, Option<NodeId>)> = e.doc.pages.iter().map(|p| (*p, None)).collect();
        while let Some((id, parent)) = open.pop() {
            let n = e.node(id).unwrap();
            assert_eq!(n.parent, parent);
            let t = n.transform;
            assert!([t.a, t.b, t.c, t.d, t.tx, t.ty].iter().all(|v| v.is_finite()) && n.size.x >= 0. && n.size.y >= 0., "{n:?}");
            assert!(!matches!(n.kind, NodeKind::Group | NodeKind::BooleanOp(_)) || !n.children.is_empty());
            if matches!(n.kind, NodeKind::ComponentSet(_)) {
                check_set(e, n);
            }
            seen += 1;
            open.extend(n.children.iter().map(|c| (*c, Some(id))));
        }
        assert_eq!(seen, e.doc.nodes.len());
    }

    /// Every variant has a value of its own for each property, and the options are those in use.
    fn check_set(e: &Editor, set: &Node) {
        let mut seen = Vec::new();
        for v in vds_doc::components_of(&e.doc, set.id) {
            let mut values = vds_doc::parse_variant_name(&e.node(v).unwrap().name);
            values.sort();
            assert!(!seen.contains(&values), "two variants with {values:?}");
            seen.push(values);
        }
        let mut names = HashSet::new();
        for def in &set.component.props {
            assert!(names.insert(&def.name), "two properties {}", def.name);
            if let PropKind::Variant { options } = &def.kind {
                let of = |values: &Vec<(String, String)>| values.iter().find(|(k, _)| *k == def.name).map(|(_, v)| v.clone());
                let used: HashSet<Option<String>> = seen.iter().map(of).collect();
                assert_eq!(used, options.iter().cloned().map(Some).collect(), "{seen:?} {:?}", set.component.props);
                assert!(matches!(&def.default, PropValue::Variant(v) if options.contains(v) || options.is_empty()));
            }
        }
    }

    fn random_step(e: &mut Editor, mut next: impl FnMut(usize) -> usize) -> String {
        let mut pick = |wanted: fn(&Node) -> bool| {
            let ids: Vec<NodeId> = e.doc.nodes.values().filter(|n| wanted(n)).map(|n| n.id).collect();
            if ids.is_empty() { NodeId(1) } else { ids[next(ids.len())] }
        };
        let any = |n: &Node| !matches!(n.kind, NodeKind::Page { .. });
        let (a, b, c) = (pick(any), pick(any), pick(|n| n.kind.is_container()));
        let (main, copy) = (pick(is_component), pick(is_instance));
        let mut texts: Vec<NodeId> = e.doc.nodes.values().filter(|n| matches!(n.kind, NodeKind::Text(_))).map(|n| n.id).collect();
        texts.push(a);
        let sizing = [Sizing::Hug, Sizing::Fill, Sizing::Fixed][next(3)];
        let all_pins = [Constraint::Min, Constraint::Center, Constraint::Max, Constraint::Stretch, Constraint::Scale];
        let pins = (all_pins[next(5)], all_pins[next(5)]);
        let v = next(200) as f32 - 100.;
        let sets: Vec<NodeId> = e.doc.nodes.values().filter(|n| is_main(n)).map(|n| n.id).collect();
        let owner = sets.get(next(sets.len().max(1))).copied().unwrap_or(main);
        let properties = e.component_properties(owner).unwrap_or_default();
        let property = properties.get(next(properties.len().max(1))).map_or_else(String::new, |p| p.name.clone());
        let field = [OverrideField::Visible, OverrideField::Characters, OverrideField::MainComponent][next(3)];
        // What a property of this kind could be set to.
        let mut value = |def: Option<&PropKind>| match def {
            Some(PropKind::Boolean) => PropValue::Bool(next(2) == 0),
            Some(PropKind::Variant { options }) if !options.is_empty() => PropValue::Variant(options[next(options.len())].clone()),
            Some(PropKind::InstanceSwap { .. }) => PropValue::Instance(main),
            _ => PropValue::Text("text ".repeat(next(5))),
        };
        let own = value(properties.iter().find(|p| p.name == property).map(|p| &p.kind));
        let shown = e.instance_properties(copy).unwrap_or_default();
        let nth = shown.len().min(v.abs() as usize % shown.len().max(1));
        let (shown_name, shown_value) = shown.get(nth).map_or_else(|| (String::new(), PropValue::Bool(true)), |p| (p.name.clone(), value(Some(&p.kind))));
        let word = ["One", "Two", "Three"][next(3)];
        let changed = e.doc.get(copy).map(|_| e.instance_changes(copy).unwrap_or_default()).unwrap_or_default();
        let pick = next(52);
        let result = match pick {
            0 => e.insert(Node::rectangle(NodeId(0), Rect::new(v, 5., 20., 30.)), c, None).map(|_| ()),
            1 => e.insert(Node::frame(NodeId(0), Rect::new(v, 5., 60., 50.)), c, Some(0)).map(|_| ()),
            2 => e.group(&[a, b]).map(|_| ()),
            3 => e.ungroup(&[c]).map(|_| ()),
            4 => e.move_to(&[a, b], c, next(4)),
            5 => e.duplicate(&[a, b], Vec2::new(v, v)).map(|_| ()),
            6 => e.reorder(&[a, b], [ZMove::Forward, ZMove::Backward, ZMove::Front, ZMove::Back][next(4)]),
            7 => e.place(&[a], Placement { w: Some(v.abs()), rotation: Some(v), ..Default::default() }),
            8 => e.set_auto_layout(c, Some(Default::default())),
            9 => e.create_component(a).map(|_| ()),
            10 | 11 => e.create_instance(main, c, Vec2::new(v, v)).map(|_| ()),
            12 => e.copy(&[a, b]).map_or(Ok(()), |t| e.paste(&t, None, None).map(|_| ())),
            13 => e.copy(&[a]).map_or(Ok(()), |t| e.paste(&t, Some(c), Some(Vec2::ZERO)).map(|_| ())),
            14 => e.detach(&[copy]),
            15 => e.swap_instance(copy, main),
            16 => e.boolean(&[a, b], vds_doc::BooleanOp::Union).map(|_| ()),
            17 => e.flatten(&[a]).map(|_| ()),
            18 => e.nudge(&[a, b], v, 1.),
            19 => e.rotate(&[a, b], v),
            20 => e.create_style("s", vds_doc::StyleProperty::Fill, a).and_then(|k| e.apply_style(&[b, c], &k)),
            21 => e.wrap_in_auto_layout(&[a, b]).map(|_| ()),
            22 => e.reset_instance(&[copy]),
            23 => e.insert(Node::text(NodeId(0), Rect::default(), "some words", Default::default()), c, None).map(|_| ()),
            24 => e.set_text(texts[next(texts.len())], &"word ".repeat(next(9))),
            25 => e.set_sizing(&[a], Some(sizing), None),
            26 => e.set_sizing(&[a], None, Some(sizing)),
            27 if [a, b].iter().any(|id| in_instance(&e.doc, *id)) => Ok(()),
            27 => e.edit_nodes(&[a, b], |n| (n.constraints.horizontal, n.constraints.vertical) = pins).map(|_| ()),
            28 => e.place(&[copy], Placement { w: Some(v.abs() + 1.), h: Some(80.), ..Default::default() }),
            29 => e.combine_as_variants(&[main, owner]).map(|_| ()),
            30 | 31 => e.add_variant(owner).map(|_| ()),
            32 => e.remove_variant(main),
            33 => e.set_variant_value(main, &property, word),
            34 => e.add_variant_property(owner, word, "Off"),
            35 => e.rename_component_property(owner, &property, word),
            36 => e.delete_component_property(owner, &property),
            37 | 38 => e.create_property_from_layer(a, field, None).map(|_| ()),
            39 => e.create_property_from_layer(texts[next(texts.len())], OverrideField::Characters, None).map(|_| ()),
            40 => e.bind_property(a, field, (v > -50.).then_some(property.as_str())),
            41 => e.set_property_default(owner, &property, own),
            42..=44 => e.set_instance_property(&[copy], &shown_name, shown_value),
            45 => e.reset_instance_property(&[copy], &shown_name),
            46 => e.push_changes_to_main(copy),
            47 => match changed.iter().find_map(|c| Some((c.layer, c.field?))) {
                Some((id, field)) => e.reset_changes(&[id], field),
                None => Ok(()),
            },
            48 => e.insert_component(owner, Vec2::new(v, v)).map(|_| ()),
            49 => e.set_visible(&[a], v > 0.),
            _ => e.delete(&[a]),
        };
        format!("{pick} a {a:?} b {b:?} c {c:?} main {main:?} copy {copy:?} v {v} {}", result.map_or_else(|e| e.to_string(), |_| "ok".into()))
    }

    fn dice(seed: u64) -> impl FnMut(usize) -> usize {
        let mut state = seed * 7919 + 17;
        move |n: usize| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as usize % n
        }
    }

    /// An icon, a card that uses it, and an instance of the card.
    fn random_start() -> Editor {
        let mut e = editor();
        let page = e.page();
        let [icon, card] = [0., 100.].map(|x| frame(&mut e, page, x, 0., 80., 60.));
        rect(&mut e, icon, 10., 10., 20., 20.);
        e.create_component(icon).unwrap();
        e.create_instance(icon, card, Vec2::new(110., 10.)).unwrap();
        e.create_component(card).unwrap();
        e.create_instance(card, page, Vec2::new(300., 0.)).unwrap();
        e
    }

    fn outline(doc: &Document) -> String {
        let mut out = String::new();
        for page in &doc.pages {
            doc.walk(*page, |n, depth| {
                let (t, l) = (n.transform, n.layout_child);
                let turn = if t.b == 0. { String::new() } else { format!(" turned {:.2} {:.2}", t.a, t.b) };
                let flow =
                    n.kind.frame_props().and_then(|f| f.auto_layout).map(|a| format!(" {:?} {:?}/{:?}", a.direction, a.primary_sizing, a.counter_sizing));
                let mode = if let NodeKind::Text(t) = &n.kind { format!(" {:?} {}", t.auto_resize, t.content.len()) } else { String::new() };
                let sizing = if l == Default::default() { String::new() } else { format!(" {:?}/{:?} abs {}", l.horizontal, l.vertical, l.absolute) };
                let c = &n.component;
                out += &format!(
                    "{:indent$}{} {}{} [{:.2} {:.2} {:.2} {:.2}]{turn}{}{mode}{sizing} pins {:?}/{:?} of {:?} from {:?} own {:?} values {:?} bound {:?}\n",
                    "",
                    n.id.0,
                    n.kind.default_name(),
                    if n.visible { "" } else { " hidden" },
                    t.tx,
                    t.ty,
                    n.size.x,
                    n.size.y,
                    flow.unwrap_or_default(),
                    n.constraints.horizontal,
                    n.constraints.vertical,
                    vds_doc::instance_component(n).map(|c| c.0),
                    c.source.map(|s| s.0),
                    c.overrides,
                    c.values,
                    c.bindings,
                    indent = depth * 2
                );
            });
        }
        out
    }

    /// What is not the same after a change that only touched `main`, in words.
    fn strays(before: &Document, after: &Document, main: NodeId) -> Vec<String> {
        let near = |a: f32, b: f32| (a - b).abs() <= 0.05 + a.abs().max(b.abs()) * 1e-4;
        let gone = before.nodes.keys().filter(|id| after.get(**id).is_none()).map(|id| format!("{id:?} is gone"));
        let mut out: Vec<String> = gone.collect();
        for n in after.nodes.values().filter(|n| n.id != main) {
            let Some(old) = before.get(n.id) else {
                out.push(format!("{:?} is new", n.id));
                continue;
            };
            let (a, b) = (old.transform, n.transform);
            let same_place = near(a.tx, b.tx) && near(a.ty, b.ty) && near(a.a, b.a) && near(a.b, b.b) && near(a.c, b.c) && near(a.d, b.d);
            if !same_place || !near(old.size.x, n.size.x) || !near(old.size.y, n.size.y) {
                out.push(format!(
                    "{:?} {:?} {:?} {:?} -> {:?} {:?}, own {:?}",
                    n.id,
                    n.kind.default_name(),
                    old.transform,
                    old.size,
                    n.transform,
                    n.size,
                    n.component.overrides
                ));
            }
            let mut moved = Node { transform: n.transform, size: n.size, ..old.clone() };
            if let (NodeKind::Vector { .. }, NodeKind::Vector { .. }) = (&n.kind, &moved.kind) {
                moved.kind = n.kind.clone();
            }
            if moved != *n {
                let [a, b] = [&moved, n].map(|n| serde_json::to_value(n).unwrap());
                let other = b.as_object().unwrap().iter().filter(|(k, v)| a.get(k) != Some(v));
                let words: Vec<String> = other.map(|(k, v)| format!("{k}: {} -> {v}", a[k])).collect();
                out.push(format!("{:?} {:?} differs: {}", n.id, n.kind.default_name(), words.join(", ")));
            }
        }
        out
    }

    #[test]
    fn a_harmless_change_of_a_main_component_changes_nothing_in_its_instances() {
        let first = std::env::var("VOUY_DESIGN_FIRST_SEED").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
        let mut failed = Vec::new();
        for seed in first..first + seeds() {
            let mut next = dice(seed);
            let mut e = random_start();
            'steps: for step in 0..40 {
                if e.doc.nodes.len() > 150 {
                    break;
                }
                let earlier = e.doc.clone();
                let done = random_step(&mut e, &mut next);
                let mains: Vec<NodeId> = e.doc.nodes.values().filter(|n| is_main(n)).map(|n| n.id).collect();
                for main in mains {
                    let before = e.doc.clone();
                    e.edit_nodes(&[main], |n| n.source_id = Some("x".into())).unwrap();
                    let strays = strays(&before, &e.doc, main);
                    let after = e.doc.clone();
                    e.undo().unwrap();
                    if !strays.is_empty() {
                        if first > 0 {
                            for (name, doc) in [("EARLIER", &earlier), ("BEFORE", &before), ("AFTER", &after)] {
                                println!("{name}\n{}", outline(doc));
                            }
                        }
                        println!("seed {seed} step {step} {done}, main {main:?}:\n  {}", strays.join("\n  "));
                        failed.push(seed);
                        break 'steps;
                    }
                }
            }
        }
        assert!(failed.is_empty(), "{} seeds: {failed:?}", failed.len());
    }

    #[test]
    fn random_edits_keep_the_document_sound_and_can_all_be_undone() {
        for seed in 0..seeds() {
            let mut next = dice(seed);
            let mut e = random_start();
            let mut steps = vec![(e.state(), json(&e))];
            for _ in 0..40 {
                if e.doc.nodes.len() > 150 {
                    break;
                }
                random_step(&mut e, &mut next);
                check_sound(&e);
                if steps.last().unwrap().0 != e.state() {
                    steps.push((e.state(), json(&e)));
                } else {
                    assert_eq!(steps.last().unwrap().1, json(&e), "a change without an undo step, seed {seed}");
                }
            }
            let last = steps.last().unwrap().1.clone();
            for (state, before) in steps.iter().rev().skip(1) {
                while e.state() != *state {
                    assert!(e.undo().unwrap());
                }
                assert_eq!(&json(&e), before, "seed {seed}");
            }
            while e.redo().unwrap() {}
            assert_eq!(json(&e), last, "seed {seed}");
        }
    }
}
