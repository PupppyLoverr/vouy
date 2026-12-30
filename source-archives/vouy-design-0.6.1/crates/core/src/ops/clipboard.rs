// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Copying layers within a document and through the clipboard as text.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use vds_doc::{
    Affine, ComponentLink, Document, LayoutGrid, Node, NodeId, NodeKind, Paint, PaintKind, PropKind, PropValue, Rect, StyleProperty, TextProps, Vec2,
    apply_style_values, enclosing_component, instance_component, is_top_instance, style_property, sync_instance,
};
use vds_engine::components::{instance_shapes, settle_instance};
use vds_engine::layout;
use vds_svg::looks_like_svg;

use super::layers::refit_texts;
use super::media::{check_image, hex, read_svg};
use super::*;
use crate::editor::{EditError, EditResult, Editor, node_bounds};

const TYPE: &str = "vouydesign/clip";
const VERSION: u32 = 1;
const MAX_CLIP_BYTES: usize = 256 * 1024 * 1024;
const MAX_NUMBER: f64 = 1e9;
const MAX_POINTS: u32 = 10_000;
const STEP: f32 = 10.;

#[derive(Serialize, Deserialize)]
struct Clip {
    #[serde(rename = "type")]
    kind: String,
    version: u32,
    roots: Vec<Root>,
    nodes: Vec<Node>,
    #[serde(default)]
    images: BTreeMap<String, String>,
    #[serde(default)]
    styles: BTreeMap<String, StyleTag>,
    #[serde(default)]
    variables: BTreeMap<String, String>,
    /// What the main components of the copied instances look like, to recognise them on paste.
    #[serde(default)]
    components: BTreeMap<NodeId, String>,
    /// The open document it was copied from. Links only mean something in there.
    #[serde(default)]
    origin: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Root {
    id: NodeId,
    parent: NodeId,
    parent_name: String,
    /// Where the layer was on its page.
    world: Affine,
}

#[derive(Serialize, Deserialize, PartialEq)]
struct StyleTag {
    name: String,
    property: StyleProperty,
}

#[derive(Deserialize)]
struct Header {
    #[serde(rename = "type")]
    kind: String,
    version: u32,
}

/// Whether the text is what [`Editor::copy`] writes.
pub fn is_clip(text: &str) -> bool {
    header(text).is_some()
}

fn header(text: &str) -> Option<Header> {
    let text = text.trim_start();
    if !text.starts_with('{') || !text.contains(TYPE) {
        return None;
    }
    serde_json::from_str::<Header>(text).ok().filter(|h| h.kind == TYPE)
}

impl Editor {
    /// Layers as text for the clipboard, with the images they use. `None` when there is nothing to copy.
    pub fn copy(&self, ids: &[NodeId]) -> Option<String> {
        let doc = &self.doc;
        let tops = top_level(doc, ids).ok().filter(|t| !t.is_empty())?;
        let mut roots = Vec::new();
        let mut nodes = Vec::new();
        for id in tops {
            let parent = doc.get(id)?.parent?;
            roots.push(Root { id, parent, parent_name: doc.get(parent)?.name.clone(), world: doc.world_transform(id) });
            nodes.extend(if in_instance(doc, id) { loosened(doc, id) } else { subtree(doc, id) });
        }
        let inside: HashSet<NodeId> = nodes.iter().map(|n| n.id).collect();
        let mut clip = Clip {
            kind: TYPE.into(),
            version: VERSION,
            roots,
            nodes: Vec::new(),
            images: BTreeMap::new(),
            styles: BTreeMap::new(),
            variables: BTreeMap::new(),
            components: BTreeMap::new(),
            origin: self.origin(),
        };
        for n in &mut nodes {
            each_paints(n, |paints| {
                for p in paints {
                    if let PaintKind::Image { image_ref, .. } = &p.kind
                        && let Some(bytes) = doc.images.get(image_ref)
                    {
                        clip.images.entry(image_ref.clone()).or_insert_with(|| STANDARD.encode(bytes.as_slice()));
                    }
                }
            });
            for key in n.style_refs.values().filter(|k| doc.styles.contains_key(*k)) {
                clip.styles.insert(key.clone(), StyleTag { name: doc.style_name(key).into(), property: style_property(doc, key) });
            }
            for id in n.variables.bindings.values() {
                if let Some(v) = doc.variables.get(id) {
                    clip.variables.insert(id.clone(), v.name.clone());
                }
            }
            if let Some(c) = instance_component(n).filter(|c| !inside.contains(c))
                && let Some(digest) = structure(doc, c)
            {
                clip.components.insert(c, digest);
            }
        }
        clip.nodes = nodes;
        serde_json::to_string(&clip).ok()
    }

    /// Adds what [`Editor::copy`] wrote, or SVG markup, and selects it. `at` is the page point for
    /// the centre. Without it, layers go back to their place in their old parent, or a little
    /// beside it when it is taken. Without `parent` they go to the old one if it is on this page.
    pub fn paste(&mut self, text: &str, parent: Option<NodeId>, at: Option<Vec2>) -> EditResult<Vec<NodeId>> {
        if at.is_some_and(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return Err(EditError::invalid("That number is too large."));
        }
        if let Some(p) = parent {
            check_room(&self.doc, p, &[])?;
            page_inverse(&self.doc, p)?;
        }
        if looks_like_svg(text) {
            return self.paste_svg(text, parent.unwrap_or(self.page()), at).map(|id| vec![id]);
        }
        let clip = parse(text)?;
        let images = read_images(&self.doc, &clip)?;
        let (page, new, origin) = (self.page(), images.new, self.origin());
        let added: Vec<String> = new.keys().filter(|k| !self.doc.images.contains_key(*k)).cloned().collect();
        self.doc.images.extend(new);
        let done = self.create(|doc, tx| {
            let trees = adapt(
                doc,
                clip.nodes,
                &clip.roots,
                &Origin { images: &images.keys, styles: &clip.styles, variables: &clip.variables, components: &clip.components, same: clip.origin == origin },
            );
            let places = placements(doc, page, &clip.roots, &trees, parent, at)?;
            let mut out = Vec::new();
            for (mut nodes, (parent, transform)) in trees.into_iter().zip(places) {
                if let Some(root) = nodes.first_mut() {
                    root.transform = transform;
                }
                out.push(add_subtree(doc, tx, parent, usize::MAX, nodes)?);
            }
            let instances: Vec<NodeId> = out.iter().flat_map(|id| subtree(doc, *id)).filter(is_instance).map(|n| n.id).collect();
            for id in instances.into_iter().filter(|id| !in_instance(doc, *id)).collect::<Vec<_>>() {
                let was = instance_shapes(doc, id);
                let cmd = sync_instance(doc, id);
                tx.cmd(doc, cmd)?;
                settle_instance(doc, &mut tx.ed, id, &was);
            }
            for id in &out {
                refit_texts(doc, tx, *id);
                layout::relayout_around(doc, &mut tx.ed, *id);
            }
            Ok(out)
        });
        if done.is_err() {
            self.doc.images.retain(|k, _| !added.contains(k));
        }
        done
    }

    fn paste_svg(&mut self, svg: &str, parent: NodeId, at: Option<Vec2>) -> EditResult<NodeId> {
        let size = read_svg(&mut self.doc, svg, "")?.nodes.first().map(|n| n.size).unwrap_or_default();
        let area = if parent == self.page() { self.page_bounds() } else { None };
        let at = match (at, area) {
            (Some(c), _) => Vec2::new((c.x - size.x / 2.).round(), (c.y - size.y / 2.).round()),
            (None, Some(area)) => Vec2::new(area.x + area.w + 4. * STEP, area.y),
            (None, None) if parent == self.page() => Vec2::ZERO,
            (None, None) => {
                let c = node_bounds(&self.doc, parent).map(|r| center(&r)).unwrap_or_default();
                Vec2::new((c.x - size.x / 2.).round(), (c.y - size.y / 2.).round())
            }
        };
        self.import_svg(svg, "", parent, at)
    }
}

/// Copies of whole subtrees under new ids, root first and not yet inserted. Instances whose
/// main component is copied along follow the copy.
pub(super) fn copy_layers(doc: &mut Document, tops: &[NodeId]) -> Vec<Vec<Node>> {
    let mut trees: Vec<Vec<Node>> = tops.iter().map(|id| subtree(doc, *id)).collect();
    renumber(doc, &mut trees);
    trees
}

fn renumber(doc: &mut Document, trees: &mut [Vec<Node>]) {
    let ids: HashMap<NodeId, NodeId> = trees.iter().flatten().map(|n| (n.id, doc.alloc_id())).collect();
    let mains = in_mains(trees);
    let new = |id: &mut NodeId| {
        if let Some(to) = ids.get(id) {
            *id = *to;
        }
    };
    for tree in trees {
        for (i, n) in tree.iter_mut().enumerate() {
            new(&mut n.id);
            n.source_id = None;
            n.children.iter_mut().for_each(&new);
            prototype::map_targets(&mut n.prototype, &|id| ids.get(&id).copied().unwrap_or(id));
            if let Some(s) = &mut n.site {
                // A copy of a page is not a second page with its address.
                s.page = None;
            }
            n.site = n.site.take().filter(|s| !s.is_empty());
            n.parent = if i == 0 { None } else { n.parent.and_then(|p| ids.get(&p).copied()) };
            if let NodeKind::Instance { component: Some(c), .. } = &mut n.kind {
                new(c);
            }
            if let NodeKind::Connector(c) = &mut n.kind {
                [&mut c.start, &mut c.end].into_iter().filter_map(|e| e.node.as_mut()).for_each(&new);
            }
            if let Some(s) = n.component.source.as_mut().filter(|s| mains.contains(s)) {
                new(s);
            }
            let swap = |v: &mut PropValue| {
                if let PropValue::Instance(id) = v {
                    new(id);
                }
            };
            n.component.values.values_mut().for_each(swap);
            for p in &mut n.component.props {
                swap(&mut p.default);
                if let PropKind::InstanceSwap { preferred } = &mut p.kind {
                    preferred.iter_mut().for_each(&new);
                }
            }
        }
    }
}

/// The layers of `trees`, each root first and parents before children, that belong to a main component in them.
fn in_mains(trees: &[Vec<Node>]) -> HashSet<NodeId> {
    let mut out = HashSet::new();
    for n in trees.iter().flatten() {
        if is_component(n) || n.parent.is_some_and(|p| out.contains(&p)) {
            out.insert(n.id);
        }
    }
    out
}

/// A layer from inside an instance as if it stood alone. An instance in it stays one,
/// linked straight to its own main component.
fn loosened(doc: &Document, id: NodeId) -> Vec<Node> {
    let mut nodes = subtree(doc, id);
    for (n, (_, links)) in nodes.iter_mut().zip(prototype::mirrored(doc, id)) {
        n.prototype = links.into();
    }
    let mut owner: HashMap<NodeId, NodeId> = HashMap::new();
    for n in &mut nodes {
        if let Some(main) = n.parent.and_then(|p| owner.get(&p).copied()) {
            let mut at = n.component.source;
            while let Some(s) = at.filter(|s| enclosing_component(doc, *s) != Some(main)).and_then(|s| doc.get(s)) {
                n.component.overrides.extend(s.component.overrides.iter().copied());
                at = s.component.source;
            }
            n.component.source = at.filter(|s| doc.get(*s).is_some());
            owner.insert(n.id, main);
        } else if let Some(main) = instance_component(n).filter(|c| doc.get(*c).is_some_and(is_component)) {
            let mut at = n.component.source;
            while let Some(s) = at.and_then(|s| doc.get(s)).filter(|s| s.id != main && instance_component(s) == Some(main)) {
                n.component.overrides.extend(s.component.overrides.iter().copied());
                at = s.component.source;
            }
            n.component.source = Some(main);
            n.component.bindings.clear();
            owner.insert(n.id, main);
        } else {
            unlink(n);
        }
    }
    nodes
}

fn unlink(n: &mut Node) {
    n.component = Default::default();
    if let NodeKind::Instance { frame, .. } = &n.kind {
        n.kind = NodeKind::Frame(frame.clone());
    }
}

/// A fingerprint of the layers a main component holds.
fn structure(doc: &Document, id: NodeId) -> Option<String> {
    let n = doc.get(id).filter(|n| is_component(n))?;
    let mut hash = Sha256::new();
    doc.walk(n.id, |n, depth| hash.update(format!("{depth} {} {} {:?}\n", n.id.0, n.kind.default_name(), n.name)));
    Some(hex(&hash.finalize()))
}

/// Calls `f` with every list of paints a layer draws with.
pub(crate) fn each_paints(n: &mut Node, mut f: impl FnMut(&mut Vec<Paint>)) {
    f(&mut n.fills);
    f(&mut n.stroke.paints);
    if let NodeKind::Text(t) = &mut n.kind {
        f(&mut t.style.fills);
        t.runs.iter_mut().for_each(|r| f(&mut r.style.fills));
    }
}

fn parse(text: &str) -> EditResult<Clip> {
    if text.len() > MAX_CLIP_BYTES {
        return Err(EditError::invalid("The clipboard holds too much to paste."));
    }
    let head = header(text).ok_or_else(|| EditError::invalid("The clipboard holds no layers."))?;
    if head.version > VERSION {
        return Err(EditError::invalid("These layers were copied in a newer version of the app."));
    }
    let damaged = || EditError::invalid("The copied layers are damaged.");
    let value: Value = serde_json::from_str(text).map_err(|_| damaged())?;
    if !small_numbers(&value) {
        return Err(damaged());
    }
    let mut clip: Clip = serde_json::from_value(value).map_err(|_| damaged())?;
    if clip.nodes.len() > MAX_LAYERS {
        return Err(EditError::invalid("The clipboard holds too many layers."));
    }
    let sound = split(&clip).is_some_and(|trees| trees.iter().all(|t| check_tree(t).is_ok())) && clip.nodes.iter_mut().all(sound_node);
    if sound { Ok(clip) } else { Err(damaged()) }
}

/// Refuses numbers that a 32 bit float cannot hold or that would break the layout. Ids are whole numbers.
fn small_numbers(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.is_u64() || n.as_f64().is_some_and(|n| n.abs() <= MAX_NUMBER),
        Value::Array(a) => a.iter().all(small_numbers),
        Value::Object(o) => o.values().all(small_numbers),
        _ => true,
    }
}

/// The nodes of each root, root first. `None` when some belong to no root or to more than one.
fn split(clip: &Clip) -> Option<Vec<Vec<Node>>> {
    let by_id: HashMap<NodeId, &Node> = clip.nodes.iter().map(|n| (n.id, n)).collect();
    if clip.roots.is_empty() || by_id.len() != clip.nodes.len() {
        return None;
    }
    let mut left = by_id.len();
    let mut trees = Vec::new();
    for root in &clip.roots {
        let mut tree = Vec::new();
        let mut open = vec![root.id];
        while let Some(id) = open.pop() {
            left = left.checked_sub(1)?;
            let n = *by_id.get(&id)?;
            open.extend(n.children.iter().rev());
            tree.push(n.clone());
        }
        trees.push(tree);
    }
    (left == 0).then_some(trees)
}

fn sound_node(n: &mut Node) -> bool {
    if prototype::check_limits(&n.prototype).is_err() {
        n.prototype = Default::default();
    }
    // These point into the document the layers came from.
    n.prototype.videos.clear();
    n.dev = Default::default();
    n.motion = Default::default();
    n.ai_versions.clear();
    if let Some(s) = &mut n.site {
        s.page = None;
        crate::site::keep_limits(s);
    }
    let mut pictures = true;
    each_paints(n, |paints| pictures &= paints.iter().all(|p| !matches!(&p.kind, PaintKind::Image { props, .. } if !props.is_sane())));
    let count = |c: u32| (3..=MAX_POINTS).contains(&c);
    let kind = match &mut n.kind {
        NodeKind::Page { .. } | NodeKind::Unknown { .. } => false,
        k if k.is_board_item() => false,
        NodeKind::Polygon { count: c } | NodeKind::Star { count: c, .. } => count(*c),
        NodeKind::Vector { network, .. } => network.as_ref().is_none_or(|n| n.is_valid()),
        NodeKind::Text(t) => sound_text(t),
        k => k.frame_props().is_none_or(|f| {
            f.grids.iter().all(|g| match g {
                LayoutGrid::Grid { size, .. } => *size > 0.,
                LayoutGrid::Columns { count, .. } | LayoutGrid::Rows { count, .. } => *count <= MAX_POINTS,
            })
        }),
    };
    kind && pictures && n.size.x >= 0. && n.size.y >= 0. && n.stroke.weight >= 0.
}

fn sound_text(t: &TextProps) -> bool {
    let fits = |a: usize, b: usize| a <= b && t.content.is_char_boundary(a) && t.content.is_char_boundary(b);
    let sized = |s: f32| s > 0. && s <= 10_000.;
    sized(t.style.font_size) && t.runs.iter().all(|r| fits(r.start, r.end) && sized(r.style.font_size)) && t.lists.iter().all(|l| fits(l.start, l.end))
}

struct Images {
    /// The key in this document for a key in the clip.
    keys: HashMap<String, String>,
    new: BTreeMap<String, vds_doc::ImageBytes>,
}

fn read_images(doc: &Document, clip: &Clip) -> EditResult<Images> {
    let mut out = Images { keys: HashMap::new(), new: BTreeMap::new() };
    for (key, data) in &clip.images {
        let bytes = STANDARD.decode(data).map_err(|_| EditError::invalid("An image in the copied layers is damaged."))?;
        if doc.images.get(key).is_some_and(|b| **b == bytes) {
            out.keys.insert(key.clone(), key.clone());
            continue;
        }
        let hash = check_image(&bytes)?.hash;
        out.keys.insert(key.clone(), hash.clone());
        if !doc.images.contains_key(&hash) {
            out.new.insert(hash, Arc::new(bytes));
        }
    }
    Ok(out)
}

struct Origin<'a> {
    images: &'a HashMap<String, String>,
    styles: &'a BTreeMap<String, StyleTag>,
    variables: &'a BTreeMap<String, String>,
    components: &'a BTreeMap<NodeId, String>,
    /// Whether the layers come from this very document.
    same: bool,
}

/// Turns the layers of a clip into subtrees for this document: new ids, and only links
/// that mean the same thing here.
fn adapt(doc: &mut Document, nodes: Vec<Node>, roots: &[Root], from: &Origin) -> Vec<Vec<Node>> {
    let mut by_id: HashMap<NodeId, Node> = nodes.into_iter().map(|n| (n.id, n)).collect();
    let mut trees = Vec::new();
    for root in roots {
        let mut tree = Vec::new();
        let mut open = vec![root.id];
        while let Some(n) = open.pop().and_then(|id| by_id.remove(&id)) {
            open.extend(n.children.iter().rev());
            tree.push(n);
        }
        trees.push(tree);
    }
    drop_foreign_instances(doc, &mut trees, from.components);
    prototype::drop_foreign(doc, &mut trees, from.same);
    for n in trees.iter_mut().flatten() {
        each_paints(n, |paints| {
            paints.retain_mut(|p| match &mut p.kind {
                PaintKind::Image { image_ref, .. } => from.images.get(image_ref).is_some_and(|k| {
                    k.clone_into(image_ref);
                    true
                }),
                _ => true,
            })
        });
        n.variables.bindings.retain(|_, id| doc.variables.get(id).is_some_and(|v| from.variables.get(id) == Some(&v.name)));
        n.variables.modes.retain(|c, m| doc.variable_collections.get(c).is_some_and(|c| c.modes.iter().any(|x| x.id == *m)));
        let known = |key: &String| {
            let style = doc.styles.get(key)?;
            let tag = StyleTag { name: doc.style_name(key).into(), property: style_property(doc, key) };
            (from.styles.get(key) == Some(&tag)).then_some((style, tag.property))
        };
        n.style_refs.retain(|_, key| known(key).is_some());
        if n.component.source.is_none() {
            for key in n.style_refs.values().cloned().collect::<Vec<_>>() {
                if let Some((style, property)) = known(&key) {
                    apply_style_values(n, style, property, &key);
                }
            }
        }
    }
    renumber(doc, &mut trees);
    trees
}

/// Makes plain frames of instances whose main component is not in this document as it was when they were copied.
fn drop_foreign_instances(doc: &Document, trees: &mut [Vec<Node>], components: &BTreeMap<NodeId, String>) {
    let mains = in_mains(trees);
    let own: HashSet<NodeId> = trees.iter().flatten().filter(|n| is_component(n)).map(|n| n.id).collect();
    let mut known: HashMap<NodeId, bool> = HashMap::new();
    let mut here = |c: NodeId| *known.entry(c).or_insert_with(|| own.contains(&c) || components.get(&c).is_some_and(|d| structure(doc, c).as_ref() == Some(d)));
    for tree in trees {
        // For each layer, the outermost instance it is in.
        let mut outer: HashMap<NodeId, NodeId> = HashMap::new();
        let mut broken: HashSet<NodeId> = HashSet::new();
        for n in tree.iter() {
            let root = n.parent.and_then(|p| outer.get(&p).copied()).or_else(|| is_instance(n).then_some(n.id));
            let Some(root) = root else { continue };
            outer.insert(n.id, root);
            let linked = n.component.source.is_none_or(|s| mains.contains(&s) || enclosing_component(doc, s).is_some_and(&mut here));
            let shows = !is_instance(n) || instance_component(n).is_some_and(&mut here);
            if !linked || !shows || (n.id == root && !is_top_instance(n)) {
                broken.insert(root);
            }
        }
        for n in tree {
            if outer.get(&n.id).is_none_or(|root| broken.contains(root)) {
                let keeps = is_main(n).then(|| std::mem::take(&mut n.component));
                unlink(n);
                if let Some(link) = keeps {
                    n.component = ComponentLink { source: None, overrides: BTreeSet::new(), ..link.into_inner() }.into();
                }
            }
        }
    }
}

/// The parent and the transform in it for each pasted subtree.
fn placements(
    doc: &Document,
    page: NodeId,
    roots: &[Root],
    trees: &[Vec<Node>],
    parent: Option<NodeId>,
    at: Option<Vec2>,
) -> EditResult<Vec<(NodeId, Affine)>> {
    let items: Vec<(&Root, &Node)> = roots.iter().zip(trees.iter().filter_map(|t| t.first())).collect();
    let area = |place: &dyn Fn(&Root, &Node) -> Affine| {
        let boxes = items.iter().map(|(r, n)| util::aabb_of(&util::rect_corners(&n.local_bounds()).map(|p| place(r, n).apply(p))));
        boxes.reduce(|a, b| a.union(&b)).unwrap_or_default()
    };
    let on_page = |r: &Root, _: &Node| r.world;
    let in_parent = |_: &Root, n: &Node| n.transform;
    if let Some(at) = at {
        let to = parent.unwrap_or(page);
        let (into, c) = (page_inverse(doc, to)?, center(&area(&on_page)));
        let moved = Affine::translate(at.x - c.x, at.y - c.y);
        return Ok(items.iter().map(|(r, _)| (to, into * moved * r.world)).collect());
    }
    let home = |r: &Root| doc.get(r.parent).is_some_and(|p| p.name == r.parent_name);
    let mut out: Vec<(NodeId, Affine)> = match parent {
        Some(to) if to == page => items.iter().map(|(r, _)| (to, r.world)).collect(),
        Some(to) => {
            let kept = area(&in_parent);
            let room = get(doc, to)?.local_bounds();
            let stays = items.iter().all(|(r, _)| r.parent == to && home(r)) || touches(&kept, &room);
            let (from, c) = (center(&kept), center(&room));
            let shift = if stays { Affine::IDENTITY } else { Affine::translate((c.x - from.x).round(), (c.y - from.y).round()) };
            items.iter().map(|(_, n)| (to, shift * n.transform)).collect()
        }
        None => {
            let place = |(i, (r, n)): (usize, &(&Root, &Node))| {
                let fits = home(r) && doc.page_of(r.parent) == Some(page) && check_room(doc, r.parent, &trees[i]).is_ok();
                if fits { (r.parent, n.transform) } else { (page, r.world) }
            };
            items.iter().enumerate().map(place).collect()
        }
    };
    let mut parents = Vec::new();
    out.iter().for_each(|(p, _)| push_new(&mut parents, *p));
    let spot = |p: NodeId, t: &Affine| (p, (t.tx * 2.).round() as i64, (t.ty * 2.).round() as i64);
    let taken: HashSet<_> =
        parents.iter().filter_map(|p| doc.get(*p)).flat_map(|p| p.children.iter().filter_map(|c| doc.get(*c)).map(|c| spot(p.id, &c.transform))).collect();
    let free = |out: &[(NodeId, Affine)]| !out.iter().any(|(p, t)| taken.contains(&spot(*p, t)));
    let mut tries = 0;
    while !free(&out) && tries <= taken.len() {
        for (p, t) in &mut out {
            if doc.get(*p).and_then(auto_layout_of).is_none() {
                t.tx += STEP;
                t.ty += STEP;
            }
        }
        tries += 1;
    }
    Ok(out)
}

fn touches(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[cfg(test)]
mod tests {
    use super::super::media::tests::picture;
    use super::super::testing::*;
    use super::*;
    use vds_doc::Color;

    type Damage = fn(&mut Value);

    fn paint(r: u8) -> Vec<Paint> {
        vec![Paint::solid(Color::rgb(r, 0, 0))]
    }

    fn altered(clip: &str, f: impl FnOnce(&mut Value)) -> String {
        let mut v: Value = serde_json::from_str(clip).unwrap();
        f(&mut v);
        v.to_string()
    }

    #[test]
    fn a_copy_goes_beside_the_original() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 100., 200., 200.);
        let a = rect(&mut e, f, 10., 10., 20., 20.);
        assert_eq!(e.copy(&[]), None);
        assert_eq!(e.copy(&[NodeId(99)]), None);
        assert_eq!(e.copy(&[page]), None);
        let clip = e.copy(&[a]).unwrap();
        assert!(is_clip(&clip));
        assert!(clip.starts_with(r#"{"type":"vouydesign/clip","version":1,"#));
        let b = one_step(&mut e, |e| e.paste(&clip, None, None).unwrap())[0];
        assert_eq!(e.node(b).unwrap().parent, Some(f));
        assert_eq!(world(&e, b), [120., 120., 20., 20.]);
        assert_eq!(e.selection(), [b]);
        let c = e.paste(&clip, None, None).unwrap()[0];
        assert_eq!(world(&e, c), [130., 130., 20., 20.]);
        e.delete(&[a]).unwrap();
        let d = e.paste(&clip, None, None).unwrap()[0];
        assert_eq!(world(&e, d), [110., 110., 20., 20.]);
    }

    #[test]
    fn a_point_takes_the_centre_of_all_layers() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 100., 200., 200.);
        let a = rect(&mut e, f, 0., 0., 20., 20.);
        let b = rect(&mut e, page, 180., 100., 20., 20.);
        let clip = e.copy(&[b, a]).unwrap();
        let out = e.paste(&clip, None, Some(Vec2::new(0., 0.))).unwrap();
        assert_eq!(out.iter().map(|id| world(&e, *id)[0]).collect::<Vec<_>>(), [-50., 30.]);
        let out = e.paste(&clip, Some(f), Some(Vec2::new(200., 200.))).unwrap();
        assert_eq!(world(&e, out[0]), [150., 190., 20., 20.]);
        assert_eq!(e.node(out[0]).unwrap().parent, Some(f));
    }

    #[test]
    fn another_parent_or_page_still_gets_a_sensible_place() {
        let mut e = editor();
        let page = e.page();
        let far = frame(&mut e, page, 0., 0., 2000., 2000.);
        let small = frame(&mut e, page, 0., 0., 100., 100.);
        let a = rect(&mut e, far, 1000., 1000., 20., 20.);
        let clip = e.copy(&[a]).unwrap();
        let b = e.paste(&clip, Some(small), None).unwrap()[0];
        assert_eq!(world(&e, b), [40., 40., 20., 20.]);
        refused(&mut e, |e| e.paste(&clip, Some(a), None));
        let second = e.add_page(None).unwrap();
        let c = e.paste(&clip, None, None).unwrap()[0];
        assert_eq!(e.node(c).unwrap().parent, Some(second));
        assert_eq!(world(&e, c), [1000., 1000., 20., 20.]);
    }

    #[test]
    fn images_travel_with_the_layers() {
        let mut e = editor();
        let page = e.page();
        let a = e.insert_image(picture(image::ImageFormat::Png, 4, 4), "", page, Vec2::ZERO).unwrap();
        let clip = e.copy(&[a]).unwrap();
        let mut other = editor();
        let b = one_step(&mut other, |e| e.paste(&clip, None, None).unwrap())[0];
        assert_eq!(other.doc.images, e.doc.images);
        assert_eq!(other.node(b).unwrap().fills, e.node(a).unwrap().fills);
        let mut third = editor();
        let bad = altered(&clip, |v| v["images"].as_object_mut().unwrap().values_mut().for_each(|b| *b = "aGVsbG8=".into()));
        refused(&mut third, |e| e.paste(&bad, None, None));
        let none = altered(&clip, |v| v["images"] = serde_json::json!({}));
        let c = third.paste(&none, None, None).unwrap()[0];
        assert!(third.node(c).unwrap().fills.is_empty());
        assert!(third.doc.images.is_empty());
    }

    #[test]
    fn instances_keep_their_link_only_where_the_component_is() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 50., 50.);
        let r = rect(&mut e, f, 0., 0., 10., 10.);
        e.create_component(f).unwrap();
        let i = e.create_instance(f, page, Vec2::new(100., 0.)).unwrap();
        let clip = e.copy(&[i]).unwrap();
        e.edit_nodes(&[r], |n| n.fills = paint(9)).unwrap();
        let j = one_step(&mut e, |e| e.paste(&clip, None, None).unwrap())[0];
        assert_eq!(instance_component(e.node(j).unwrap()), Some(f));
        assert_eq!(e.node(children(&e, j)[0]).unwrap().fills, paint(9));
        let mut other = editor();
        let page = other.page();
        frame(&mut other, page, 0., 0., 50., 50.);
        let k = other.paste(&clip, None, None).unwrap()[0];
        assert!(matches!(other.node(k).unwrap().kind, NodeKind::Frame(_)));
        assert!(!vds_doc::is_linked(other.node(children(&other, k)[0]).unwrap()));
    }

    #[test]
    fn a_component_and_its_instance_stay_a_pair() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 50., 50.);
        rect(&mut e, f, 0., 0., 10., 10.);
        e.create_component(f).unwrap();
        let i = e.create_instance(f, page, Vec2::new(100., 0.)).unwrap();
        let clip = e.copy(&[f, i]).unwrap();
        let mut other = editor();
        let pasted = other.paste(&clip, None, None).unwrap();
        let copied = e.duplicate(&[f, i], Vec2::new(0., 100.)).unwrap();
        for (e, ids) in [(&mut other, pasted), (&mut e, copied)] {
            assert_eq!(instance_component(e.node(ids[1]).unwrap()), Some(ids[0]));
            let shape = children(e, ids[0])[0];
            e.edit_nodes(&[shape], |n| n.fills = paint(5)).unwrap();
            assert_eq!(e.node(children(e, ids[1])[0]).unwrap().fills, paint(5));
        }
        assert_ne!(e.node(children(&e, i)[0]).unwrap().fills, paint(5));
    }

    #[test]
    fn a_layer_of_a_component_copied_with_an_instance_leaves_the_link_alone() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 50., 50.);
        let r = rect(&mut e, f, 0., 0., 10., 10.);
        e.create_component(f).unwrap();
        let i = e.create_instance(f, page, Vec2::new(100., 0.)).unwrap();
        let clip = e.copy(&[r, i]).unwrap();
        let out = e.paste(&clip, Some(page), None).unwrap();
        let mirrored = children(&e, out[1])[0];
        assert_eq!(e.node(mirrored).unwrap().component.source, Some(r));
    }

    #[test]
    fn layers_from_inside_an_instance_come_out_loose() {
        let mut e = editor();
        let page = e.page();
        let icon = frame(&mut e, page, 0., 200., 20., 20.);
        let dot = rect(&mut e, icon, 0., 0., 10., 10.);
        e.create_component(icon).unwrap();
        let card = frame(&mut e, page, 0., 0., 100., 100.);
        let plain = rect(&mut e, card, 50., 50., 10., 10.);
        let nested = e.create_instance(icon, card, Vec2::new(5., 5.)).unwrap();
        e.edit_nodes(&[children(&e, nested)[0]], |n| n.fills = paint(1)).unwrap();
        e.create_component(card).unwrap();
        let i = e.create_instance(card, page, Vec2::new(300., 0.)).unwrap();
        let kids = children(&e, i);
        assert_eq!(e.node(kids[0]).unwrap().component.source, Some(plain));
        let clip = e.copy(&kids).unwrap();
        let out = e.paste(&clip, None, None).unwrap();
        assert!(out.iter().all(|id| e.node(*id).unwrap().parent == Some(page)));
        assert!(e.node(out[0]).unwrap().component.is_empty());
        assert_eq!(world(&e, out[1]), [305., 5., 20., 20.]);
        let inner = children(&e, out[1])[0];
        assert_eq!(e.node(inner).unwrap().component.source, Some(dot));
        e.edit_nodes(&[dot], |n| {
            n.fills = paint(2);
            n.opacity = 0.5;
        })
        .unwrap();
        assert_eq!((e.node(inner).unwrap().fills.clone(), e.node(inner).unwrap().opacity), (paint(1), 0.5));
    }

    #[test]
    fn style_links_need_the_same_style() {
        let mut e = editor();
        let page = e.page();
        let a = rect(&mut e, page, 0., 0., 10., 10.);
        let key = e.create_style("Brand", StyleProperty::Fill, a).unwrap();
        let clip = e.copy(&[a]).unwrap();
        e.edit_nodes(&[a], |n| n.fills = paint(4)).unwrap();
        e.update_style_from(&key, a).unwrap();
        let b = e.paste(&clip, None, None).unwrap()[0];
        assert_eq!(e.node(b).unwrap().fills, paint(4));
        assert_eq!(e.node(b).unwrap().style_refs.len(), 1);
        e.rename_style(&key, "Other").unwrap();
        let c = e.paste(&clip, None, None).unwrap()[0];
        assert!(e.node(c).unwrap().style_refs.is_empty());
        assert_ne!(e.node(c).unwrap().fills, paint(4));
    }

    #[test]
    fn damaged_clips_are_refused() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 50., 50.);
        rect(&mut e, f, 0., 0., 10., 10.);
        text(&mut e, f, "Hé");
        let clip = e.copy(&[f]).unwrap();
        let bad: [(&str, Damage); 13] = [
            ("number", |v| v["nodes"][0]["opacity"] = 1e300.into()),
            ("size", |v| v["nodes"][0]["size"]["x"] = (-1.).into()),
            ("cycle", |v| v["nodes"][0]["children"][0] = v["nodes"][0]["id"].clone()),
            ("missing child", |v| v["nodes"][0]["children"][0] = 999.into()),
            ("wrong parent", |v| v["nodes"][1]["parent"] = 999.into()),
            ("same id", |v| v["nodes"][1]["id"] = v["nodes"][2]["id"].clone()),
            ("no roots", |v| v["roots"] = serde_json::json!([])),
            ("root twice", |v| v["roots"] = serde_json::json!([v["roots"][0], v["roots"][0]])),
            ("page", |v| v["nodes"][1]["kind"] = serde_json::json!({ "Page": { "background": { "r": 0., "g": 0., "b": 0., "a": 1. } } })),
            ("sides", |v| v["nodes"][1]["kind"] = serde_json::json!({ "Polygon": { "count": 4_000_000_000u32 } })),
            ("list", |v| v["nodes"][2]["kind"]["Text"]["lists"] = serde_json::json!([{ "start": 0, "end": 2, "kind": "Bullet", "level": 0 }])),
            ("picture", |v| {
                let kind = serde_json::json!({ "Image": { "image_ref": "i", "scale_mode": "Tile", "props": { "tile_scale": 0. } } });
                v["nodes"][1]["fills"][0]["kind"] = kind;
            }),
            ("font", |v| v["nodes"][2]["kind"]["Text"]["style"]["font_size"] = 0.into()),
        ];
        for (what, f) in bad {
            let text = altered(&clip, f);
            assert_ne!(text, altered(&clip, |_| {}), "{what}");
            assert!(refused(&mut e, |e| e.paste(&text, None, None)).contains("damaged"), "{what}");
        }
        for text in ["", "hello", "{}", r#"{"type":"other"}"#, r#"["vouydesign/clip"]"#, &clip[..clip.len() - 5]] {
            assert!(!is_clip(text));
            refused(&mut e, |e| e.paste(text, None, None));
        }
        let newer = altered(&clip, |v| v["version"] = 2.into());
        assert!(refused(&mut e, |e| e.paste(&newer, None, None)).contains("newer"));
        assert!(e.paste(&altered(&clip, |_| {}), None, None).is_ok());
    }

    #[test]
    fn pasting_in_auto_layout_adds_to_the_end() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 20.);
        let [a, b] = [0., 20.].map(|x| rect(&mut e, f, x, 0., 10., 10.));
        e.set_auto_layout(f, Some(vds_doc::AutoLayout { item_spacing: 5., ..Default::default() })).unwrap();
        let clip = e.copy(&[a]).unwrap();
        let c = e.paste(&clip, None, None).unwrap()[0];
        assert_eq!(children(&e, f), [a, b, c]);
        assert_eq!(world(&e, c), [30., 0., 10., 10.]);
    }

    #[test]
    fn svg_text_is_pasted_as_layers() {
        let mut e = editor();
        let page = e.page();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="10" height="10"/></svg>"#;
        let a = one_step(&mut e, |e| e.paste(svg, None, Some(Vec2::new(100., 100.))).unwrap())[0];
        assert_eq!(world(&e, a), [80., 85., 40., 30.]);
        let b = e.paste(svg, None, None).unwrap()[0];
        assert_eq!(world(&e, b), [160., 85., 40., 30.]);
        let f = frame(&mut e, page, 0., 0., 100., 100.);
        let c = e.paste(svg, Some(f), None).unwrap()[0];
        assert_eq!(world(&e, c), [30., 35., 40., 30.]);
        refused(&mut e, |e| e.paste("<svg", None, None));
    }
}
