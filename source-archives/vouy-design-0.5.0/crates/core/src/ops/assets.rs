//! The components of a document as an assets panel shows them, and placing instances of them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use sha2::{Digest, Sha256};
use vds_doc::{
    Document, LayoutDirection, Node, NodeId, NodeKind, Vec2, components_of, instance_component, is_library_node, is_top_instance, library_asset_of_component,
    library_component_copies, local_component_roots, variant_set,
};

use super::components::put_instance;
use super::properties::{nests, property_owner, shown_component};
use super::*;
use crate::editor::{EditError, EditResult, Editor, to_local};

pub const MAX_DESCRIPTION: usize = 10_000;
pub const MAX_LINK: usize = 2_000;
const CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_SIDE: u32 = 1024;

/// A component or a set, as a panel lists it. Variants are inside their set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetInfo {
    pub id: NodeId,
    /// The last part of the name: `Primary` for `Button/Primary`.
    pub name: String,
    /// The parts before it.
    pub folder: Vec<String>,
    /// The page it is on. `None` for a copy from a library.
    pub page: Option<NodeId>,
    /// The library it is from.
    pub library: Option<String>,
    /// The variants with their names. Empty for a single component.
    pub variants: Vec<(NodeId, String)>,
    /// How many instances were placed on the pages, those inside other instances not counted.
    pub uses: usize,
    pub description: String,
    pub link: String,
}

/// Where the main component of an instance is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainComponent {
    pub id: NodeId,
    pub name: String,
    /// `None` when it comes from a library.
    pub page: Option<NodeId>,
    pub library: Option<String>,
}

impl Editor {
    /// Every component and set of the document, page by page, then the copies from libraries.
    pub fn assets(&self) -> Vec<AssetInfo> {
        let doc = &self.doc;
        let mut uses: HashMap<NodeId, usize> = HashMap::new();
        for page in &doc.pages {
            doc.walk(*page, |n, _| {
                if let Some(c) = instance_component(n).filter(|_| is_top_instance(n)) {
                    *uses.entry(variant_set(doc, c).unwrap_or(c)).or_default() += 1;
                }
            });
        }
        let local = local_component_roots(doc).into_iter().map(|(id, _)| id);
        let copies = library_component_copies(doc).into_iter().map(|(_, id, _)| id);
        local.chain(copies).filter_map(|id| asset(doc, id, uses.get(&id).copied().unwrap_or(0))).collect()
    }

    /// Says what a component is for and where its documentation is. The link has to be a web
    /// address. A variant has those of its set. Empty text removes them.
    pub fn set_component_info(&mut self, id: NodeId, description: &str, link: &str) -> EditResult {
        let (description, link) = (description.trim(), link.trim());
        if description.chars().count() > MAX_DESCRIPTION {
            return Err(EditError::invalid("This description is too long."));
        }
        if !link.is_empty() && !is_web_link(link) {
            return Err(EditError::invalid("Enter a web address that starts with https:// or http://."));
        }
        self.transact(|doc, tx| {
            let owner = property_owner(doc, id)?;
            if let Some(n) = tx.ed.node(doc, owner) {
                n.component.description = description.into();
                n.component.link = link.into();
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Adds an instance with its centre at the page point `at` and selects it. It goes into the
    /// frame that is there, between its layers when that has an auto layout.
    pub fn insert_component(&mut self, component: NodeId, at: Vec2) -> EditResult<NodeId> {
        let page = self.page();
        self.create_one(|doc, tx| place_at(doc, tx, page, component, at))
    }

    /// Adds an instance in the middle of `parent`, before the child that is at `index` now or on
    /// top, and selects it. An auto layout gives it its place.
    pub fn insert_component_into(&mut self, component: NodeId, parent: NodeId, index: Option<usize>) -> EditResult<NodeId> {
        self.create_one(|doc, tx| {
            let component = shown_component(doc, component, &[])?;
            let size = get(doc, parent)?.size;
            let middle = doc.world_transform(parent).apply(Vec2::new(size.x / 2., size.y / 2.));
            let at = corner_for(middle, get(doc, component)?);
            put_instance(doc, tx, component, parent, index.unwrap_or(usize::MAX), at)
        })
    }

    /// The frame that [`Editor::insert_component`] would use at a page point, and the place among
    /// its children. For showing where a dragged component will land.
    pub fn drop_place(&self, component: NodeId, at: Vec2) -> EditResult<(NodeId, usize)> {
        drop_place(&self.doc, self.page(), shown_component(&self.doc, component, &[])?, at)
    }

    /// The main component of an instance, or of the instance around a layer.
    pub fn main_component(&self, id: NodeId) -> EditResult<MainComponent> {
        let doc = &self.doc;
        let n = layer(doc, id)?;
        let around = Some(n).filter(|n| is_instance(n)).or_else(|| ancestors(doc, id).find(|n| is_instance(n)));
        let instance = around.ok_or_else(|| EditError::invalid("Select an instance of a component."))?;
        let main = instance_component(instance).and_then(|c| doc.get(c));
        let main = main.ok_or_else(|| EditError::invalid("The main component of this instance no longer exists."))?;
        let library = library_name(doc, main.id);
        let page = doc.page_of(main.id).filter(|p| doc.pages.contains(p));
        Ok(MainComponent { id: main.id, name: main.name.clone(), page, library })
    }

    /// Says which library the component of an instance came from.
    pub fn library_line(&self, id: NodeId) -> Option<String> {
        let state = &self.doc.library;
        let main = self.main_component(id).ok().filter(|m| m.library.is_some())?;
        let (_, entry) = library_asset_of_component(&self.doc, main.id)?;
        if let Some(library) = state.enabled.iter().find(|l| l.id == entry.library_id) {
            return Some(format!("From the library {}", library.name));
        }
        let name = state.names.get(&entry.library_id).filter(|name| !name.trim().is_empty());
        Some(name.map_or_else(|| "From a library that is not connected".into(), |name| format!("From the library {name}, which was removed from this design")))
    }

    /// Opens the page with the main component of an instance and selects it. This is no edit.
    pub fn go_to_main_component(&mut self, id: NodeId) -> EditResult<NodeId> {
        let main = self.main_component(id)?;
        match (main.page, main.library) {
            (Some(page), _) => {
                self.set_page(page)?;
                self.select([main.id]);
                Ok(main.id)
            }
            (None, Some(library)) => Err(EditError::invalid(format!("This component is in the library {library}."))),
            (None, None) => Err(EditError::invalid("This component comes from a library.")),
        }
    }
}

fn asset(doc: &Document, id: NodeId, uses: usize) -> Option<AssetInfo> {
    let n = doc.get(id)?;
    let mut folder: Vec<String> = n.name.split('/').map(str::trim).filter(|p| !p.is_empty()).map(String::from).collect();
    let name = folder.pop().unwrap_or_else(|| n.name.clone());
    let variants = match n.kind {
        NodeKind::ComponentSet(_) => components_of(doc, id).into_iter().filter_map(|v| Some((v, doc.get(v)?.name.clone()))).collect(),
        _ => Vec::new(),
    };
    Some(AssetInfo {
        id,
        name,
        folder,
        page: doc.page_of(id).filter(|p| doc.pages.contains(p)),
        library: library_name(doc, id),
        variants,
        uses,
        description: n.component.description.clone(),
        link: n.component.link.clone(),
    })
}

fn library_name(doc: &Document, component: NodeId) -> Option<String> {
    if !is_library_node(doc, component) {
        return None;
    }
    let (_, entry) = library_asset_of_component(doc, component)?;
    let known = doc.library.enabled.iter().find(|l| l.id == entry.library_id);
    let known = known.map(|l| &l.name).or_else(|| doc.library.names.get(&entry.library_id));
    Some(known.cloned().unwrap_or_else(|| "a library that is not connected".into()))
}

/// Whether a text is an address that can be opened in a browser.
pub fn is_web_link(text: &str) -> bool {
    let lower = text.get(..8).unwrap_or(text).to_ascii_lowercase();
    let host = ["https://", "http://"].iter().find(|s| lower.starts_with(**s)).and_then(|s| text.get(s.len()..));
    let odd = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>' | '\\' | '`');
    text.len() <= MAX_LINK && !text.contains(odd) && host.is_some_and(|h| h.starts_with(|c: char| c.is_alphanumeric() || c == '['))
}

pub(super) fn place_at(doc: &mut Document, tx: &mut Tx, page: NodeId, component: NodeId, at: Vec2) -> EditResult<NodeId> {
    let component = shown_component(doc, component, &[])?;
    let (parent, index) = drop_place(doc, page, component, at)?;
    let corner = corner_for(at, get(doc, component)?);
    put_instance(doc, tx, component, parent, index, corner)
}

fn drop_place(doc: &Document, page: NodeId, component: NodeId, at: Vec2) -> EditResult<(NodeId, usize)> {
    if !(at.x.is_finite() && at.y.is_finite()) {
        return Err(EditError::invalid("That number is too large."));
    }
    let mut parent = page;
    let mut around = page;
    // The topmost layer at the point decides. Below an instance or a shape nothing takes part.
    while let Some(next) = get(doc, around)?.children.iter().rev().copied().find(|c| holds(doc, *c, at)) {
        around = next;
        let fits = check_room(doc, next, &[]).is_ok() && nests(doc, component, Some(next)).is_ok();
        match get(doc, next)?.kind {
            NodeKind::Group => continue,
            NodeKind::Frame(_) | NodeKind::Component(_) | NodeKind::Section if fits => parent = next,
            NodeKind::ComponentSet(_) => continue,
            _ => break,
        }
    }
    let p = get(doc, parent)?;
    let end = p.children.len();
    let Some(al) = auto_layout_of(p) else { return Ok((parent, end)) };
    let at = to_local(doc, parent, at);
    let after = |c: &NodeId| {
        let Some(n) = doc.get(*c).filter(|n| n.visible && !n.layout_child.absolute) else { return false };
        let r = box_in_parent(n);
        let (row_end, row_start, middle, across, along) = match al.direction {
            LayoutDirection::Horizontal => (r.y + r.h, r.y, r.x + r.w / 2., at.y, at.x),
            LayoutDirection::Vertical => (r.x + r.w, r.x, r.y + r.h / 2., at.x, at.y),
        };
        if al.wrap { across < row_start || (across <= row_end && along < middle) } else { along < middle }
    };
    Ok((parent, p.children.iter().position(after).unwrap_or(end)))
}

/// Whether a shown and unlocked layer covers a page point.
fn holds(doc: &Document, id: NodeId, at: Vec2) -> bool {
    let Some(n) = doc.get(id).filter(|n| n.visible && !n.locked) else { return false };
    if doc.world_transform(id).invert().is_none() {
        return false;
    }
    let p = to_local(doc, id, at);
    p.x >= 0. && p.y >= 0. && p.x <= n.size.x && p.y <= n.size.y
}

/// A drawn component, as straight RGBA rows from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A copy of what a thumbnail shows. Make it where the document is, which is quick, and draw it
/// on another thread with [`ThumbnailJob::run`].
pub struct ThumbnailJob {
    layers: Document,
    id: NodeId,
    side: u32,
}

impl ThumbnailJob {
    /// `side` is the longest side of the picture in pixels, from 1 to 1024. A set shows the
    /// variant with the default values. `None` when the layer does not exist.
    pub fn new(doc: &Document, id: NodeId, side: u32) -> Option<Self> {
        let id = match doc.get(id)?.kind {
            NodeKind::ComponentSet(_) => shown_component(doc, id, &[]).ok()?,
            NodeKind::Page { .. } => return None,
            _ => id,
        };
        Some(Self { layers: vds_export::scratch_doc(doc, id, Vec2::ZERO).0, id, side: side.clamp(1, MAX_SIDE) })
    }

    /// Draws the picture, or takes it from the cache when the layers look the same as before.
    pub fn run(&self, cache: &ThumbnailCache) -> Option<Arc<Thumbnail>> {
        let key = self.key()?;
        if let Some(found) = cache.get(&key) {
            return Some(found);
        }
        let made = Arc::new(self.draw()?);
        cache.put(key, made.clone());
        Some(made)
    }

    fn key(&self) -> Option<[u8; 32]> {
        let mut hash = Sha256::new();
        hash.update(self.side.to_le_bytes());
        for n in self.layers.nodes.values() {
            // The name is not in the picture.
            let n = Node { name: String::new(), ..n.clone() };
            hash.update(serde_json::to_vec(&n).ok()?);
        }
        for (key, bytes) in &self.layers.images {
            hash.update(key.as_bytes());
            hash.update((bytes.len() as u64).to_le_bytes());
        }
        Some(hash.finalize().into())
    }

    fn draw(&self) -> Option<Thumbnail> {
        let b = vds_export::render_bounds(&self.layers, self.id);
        let longest = b.w.max(b.h);
        if !longest.is_finite() || longest <= 0. {
            return None;
        }
        let scale = self.side as f32 / longest;
        let (w, h) = vds_export::render_size(&self.layers, self.id, scale)?;
        // Too large to be shown this small: the renderer goes no lower than one in a hundred.
        if w > 2 * MAX_SIDE || h > 2 * MAX_SIDE {
            return None;
        }
        let pm = vds_export::render_export(&self.layers, self.id, scale)?;
        Some(Thumbnail { width: pm.width(), height: pm.height(), rgba: vds_export::rgba_bytes(&pm) })
    }
}

/// Pictures by what they show. Clones share one store, which drops the least used pictures above 32 MB.
#[derive(Clone, Default)]
pub struct ThumbnailCache(Arc<Mutex<Store>>);

#[derive(Default)]
struct Store {
    pictures: HashMap<[u8; 32], (u64, Arc<Thumbnail>)>,
    clock: u64,
    bytes: usize,
}

impl ThumbnailCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn get(&self, key: &[u8; 32]) -> Option<Arc<Thumbnail>> {
        let mut store = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        store.clock += 1;
        let now = store.clock;
        store.pictures.get_mut(key).map(|(used, picture)| {
            *used = now;
            picture.clone()
        })
    }

    fn put(&self, key: [u8; 32], picture: Arc<Thumbnail>) {
        let mut store = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        store.clock += 1;
        let now = store.clock;
        store.bytes += picture.rgba.len();
        if let Some((_, old)) = store.pictures.insert(key, (now, picture)) {
            store.bytes -= old.rgba.len();
        }
        while store.bytes > CACHE_BYTES {
            let Some(oldest) = store.pictures.iter().min_by_key(|(_, (used, _))| *used).map(|(k, _)| *k) else { break };
            if let Some((_, old)) = store.pictures.remove(&oldest) {
                store.bytes -= old.rgba.len();
            }
        }
    }
}

fn corner_for(centre: Vec2, n: &Node) -> Vec2 {
    Vec2::new(centre.x - n.size.x / 2., centre.y - n.size.y / 2.)
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{AutoLayout, Color, Paint, Sizing};

    fn component(e: &mut Editor, name: &str, x: f32) -> NodeId {
        let page = e.page();
        let f = frame(e, page, x, 0., 40., 20.);
        e.edit_nodes(&[f], |n| n.fills = vec![Paint::solid(Color::rgb(255, 0, 0))]).unwrap();
        e.rename(f, name).unwrap();
        e.create_component(f).unwrap()
    }

    #[test]
    fn assets_are_listed_with_their_folder_and_uses() {
        let mut e = editor();
        let page = e.page();
        let a = component(&mut e, "Form / Input/Text", 0.);
        let b = component(&mut e, "Chip", 100.);
        let c = component(&mut e, "Tag", 200.);
        let set = e.combine_as_variants(&[b, c]).unwrap();
        e.rename(set, "Chips").unwrap();
        e.create_instance(a, page, Vec2::new(0., 300.)).unwrap();
        e.create_instance(c, page, Vec2::new(100., 300.)).unwrap();
        e.create_instance(set, page, Vec2::new(200., 300.)).unwrap();
        one_step(&mut e, |e| e.set_component_info(c, " For filters ", "https://example.com/chips").unwrap());
        let list = e.assets();
        let input = list.iter().find(|x| x.id == a).unwrap();
        assert_eq!((input.name.as_str(), input.folder.as_slice(), input.uses), ("Text", ["Form".to_string(), "Input".to_string()].as_slice(), 1));
        let chips = list.iter().find(|x| x.id == set).unwrap();
        assert_eq!((chips.uses, chips.variants.len(), chips.page, &chips.library), (2, 2, Some(page), &None));
        assert_eq!((chips.description.as_str(), chips.link.as_str()), ("For filters", "https://example.com/chips"));
        assert_eq!(list.len(), 2);
        let back = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(back.get(set).unwrap().component, e.node(set).unwrap().component);
    }

    #[test]
    fn a_documentation_link_is_a_web_address() {
        let mut e = editor();
        let a = component(&mut e, "A", 0.);
        for link in ["javascript:alert(1)", "file:///etc/passwd", "https://", "http:// a", "example.com", "https://a\nb", "https://é\"", "/bin/sh"] {
            assert!(!is_web_link(link), "{link}");
            refused(&mut e, |e| e.set_component_info(a, "", link));
        }
        assert!(is_web_link("HTTP://example.com") && is_web_link("https://[::1]/a?b=c#d"));
        refused(&mut e, |e| e.set_component_info(a, &"x".repeat(MAX_DESCRIPTION + 1), ""));
        let page = e.page();
        let loose = rect(&mut e, page, 0., 0., 1., 1.);
        refused(&mut e, |e| e.set_component_info(loose, "x", ""));
        let mut doc = e.doc.clone();
        doc.get_mut(a).unwrap().component.link = "file:///etc/passwd".into();
        doc.get_mut(a).unwrap().component.description = "é".repeat(MAX_DESCRIPTION + 5);
        let back = crate::file::decode(&crate::file::encode(&doc).unwrap()).unwrap();
        let info = &back.get(a).unwrap().component;
        assert_eq!((info.link.as_str(), info.description.chars().count()), ("", MAX_DESCRIPTION));
    }

    #[test]
    fn a_component_lands_in_the_frame_at_the_point() {
        let mut e = editor();
        let page = e.page();
        let a = component(&mut e, "A", 0.);
        let free = one_step(&mut e, |e| e.insert_component(a, Vec2::new(500., 500.)).unwrap());
        assert_eq!((world(&e, free), e.node(free).unwrap().parent), ([480., 490., 40., 20.], Some(page)));
        let f = frame(&mut e, page, 0., 100., 200., 100.);
        let inside = e.insert_component(a, Vec2::new(100., 150.)).unwrap();
        assert_eq!((world(&e, inside), e.node(inside).unwrap().parent), ([80., 140., 40., 20.], Some(f)));
        let beside = e.insert_component(a, Vec2::new(100., 150.)).unwrap();
        assert_eq!(e.node(beside).unwrap().parent, Some(f), "an instance does not take layers");
        let into_itself = e.insert_component(a, Vec2::new(10., 10.)).unwrap();
        assert_eq!(e.node(into_itself).unwrap().parent, Some(page));
        refused(&mut e, |e| e.insert_component(a, Vec2::new(f32::NAN, 0.)));
        refused(&mut e, |e| e.insert_component(f, Vec2::ZERO));
        refused(&mut e, |e| e.insert_component_into(a, free, None));
    }

    #[test]
    fn an_auto_layout_takes_a_component_at_its_place() {
        let mut e = editor();
        let page = e.page();
        let a = component(&mut e, "A", 0.);
        let f = frame(&mut e, page, 0., 100., 10., 10.);
        let kids: Vec<NodeId> = (0..4).map(|i| rect(&mut e, f, i as f32 * 60., 0., 50., 50.)).collect();
        let row = AutoLayout { item_spacing: 10., primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, ..Default::default() };
        e.set_auto_layout(f, Some(row)).unwrap();
        assert_eq!(e.drop_place(a, Vec2::new(70., 120.)).unwrap(), (f, 1));
        assert_eq!(e.drop_place(a, Vec2::new(55., 120.)).unwrap(), (f, 1));
        assert_eq!(e.drop_place(a, Vec2::new(5., 120.)).unwrap(), (f, 0));
        assert_eq!(e.drop_place(a, Vec2::new(229., 120.)).unwrap(), (f, 4));
        let i = one_step(&mut e, |e| e.insert_component(a, Vec2::new(55., 120.)).unwrap());
        assert_eq!(children(&e, f)[..3], [kids[0], i, kids[1]]);
        assert_eq!(world(&e, i)[0], 60.);
        let last = e.insert_component_into(a, f, None).unwrap();
        let first = one_step(&mut e, |e| e.insert_component_into(a, f, Some(0)).unwrap());
        assert_eq!((children(&e, f)[0], *children(&e, f).last().unwrap()), (first, last));
        assert_eq!(world(&e, first)[..2], [0., 100.]);

        let wrapped = AutoLayout {
            wrap: true,
            primary_sizing: Sizing::Fixed,
            counter_sizing: Sizing::Hug,
            item_spacing: 10.,
            counter_spacing: 10.,
            ..Default::default()
        };
        e.delete(&[i, first, last]).unwrap();
        e.set_auto_layout(f, Some(wrapped)).unwrap();
        e.place(&[f], Placement { w: Some(115.), ..Default::default() }).unwrap();
        assert_eq!(world(&e, kids[2])[1], 160.);
        assert_eq!(e.drop_place(a, Vec2::new(114., 120.)).unwrap(), (f, 2));
        assert_eq!(e.drop_place(a, Vec2::new(5., 180.)).unwrap(), (f, 2));
        assert_eq!(e.drop_place(a, Vec2::new(55., 180.)).unwrap(), (f, 3));
    }

    #[test]
    fn the_main_component_is_found_from_any_layer_and_page() {
        let mut e = editor();
        let a = component(&mut e, "A", 0.);
        let r = rect(&mut e, a, 0., 0., 5., 5.);
        let home = e.page();
        let other = e.add_page(Some("Other")).unwrap();
        e.set_page(other).unwrap();
        let i = e.create_instance(a, other, Vec2::ZERO).unwrap();
        let inner = children(&e, i)[0];
        let state = e.state();
        assert_eq!(e.go_to_main_component(inner).unwrap(), a);
        assert_eq!((e.page(), e.selection(), e.state()), (home, [a].as_slice(), state));
        assert!(e.main_component(r).is_err());
        e.delete(&[a]).unwrap();
        assert!(e.go_to_main_component(i).is_err());
    }

    #[test]
    fn thumbnails_are_drawn_on_another_thread_and_kept() {
        let mut e = editor();
        let a = component(&mut e, "A", 0.);
        let cache = ThumbnailCache::new();
        let run = |e: &Editor, side| {
            let (job, cache) = (ThumbnailJob::new(&e.doc, a, side).unwrap(), cache.clone());
            std::thread::spawn(move || job.run(&cache)).join().unwrap().unwrap()
        };
        let first = run(&e, 80);
        assert_eq!((first.width, first.height, first.rgba.len()), (80, 40, 80 * 40 * 4));
        assert_eq!(first.rgba[..4], [255, 0, 0, 255]);
        e.rename(a, "Other name").unwrap();
        assert!(Arc::ptr_eq(&first, &run(&e, 80)));
        assert!(!Arc::ptr_eq(&first, &run(&e, 40)));
        e.edit_nodes(&[a], |n| n.fills = vec![Paint::solid(Color::rgb(0, 0, 255))]).unwrap();
        assert_eq!(run(&e, 80).rgba[..4], [0, 0, 255, 255]);
        assert!(ThumbnailJob::new(&e.doc, e.page(), 80).is_none());
        assert!(ThumbnailJob::new(&e.doc, NodeId(9999), 80).is_none());
        e.edit_nodes(&[a], |n| n.size = Vec2::new(1e9, 1.)).unwrap();
        assert!(ThumbnailJob::new(&e.doc, a, 80).unwrap().run(&cache).is_none());
        e.edit_nodes(&[a], |n| n.size = Vec2::ZERO).unwrap();
        assert!(ThumbnailJob::new(&e.doc, a, 80).unwrap().run(&cache).is_none());
    }

    #[test]
    fn the_cache_drops_what_was_used_longest_ago() {
        let cache = ThumbnailCache::new();
        let big = || Arc::new(Thumbnail { width: 1, height: 1, rgba: vec![0; CACHE_BYTES / 2] });
        cache.put([1; 32], big());
        cache.put([2; 32], big());
        assert!(cache.get(&[1; 32]).is_some());
        cache.put([3; 32], big());
        assert!(cache.get(&[2; 32]).is_none() && cache.get(&[1; 32]).is_some() && cache.get(&[3; 32]).is_some());
        assert_eq!(cache.0.lock().unwrap().bytes, CACHE_BYTES);
    }
}
