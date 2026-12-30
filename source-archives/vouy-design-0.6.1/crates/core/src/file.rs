//! The `.vouydesign` file: encoding, checking, and saving that never leaves half a file.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use crate::ops::{MAX_DESCRIPTION, is_web_link};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::ser;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use vds_doc::{
    Document, Effect, ExportConstraint, ImageBytes, LibraryAssetKind, LibraryState, MAX_BLUR, Node, NodeId, NodeKind, Paint, PaintKind, ProgressiveBlur, Style,
    TextProps, VariableKind, VariableMode, VariableValue, Vec2,
};

use crate::ops::{PRESET_SCALES, PRESET_SIDES};

pub const EXTENSION: &str = "vouydesign";
/// 2 added triggers, drag rules, form fields and scroll-linked timelines. Version 1 files open unchanged.
pub const FORMAT_VERSION: u32 = 2;
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_LAYERS: usize = 200_000;
pub const MAX_DEPTH: usize = 256;
pub const MAX_POINTS: u32 = 10_000;
/// The most variables, comments and guides, each. The editor stops earlier.
pub const MAX_ENTRIES: usize = 200_000;

/// serde_json reads at most 127 levels, and the file adds one around the document.
const MAX_VALUE_DEPTH: usize = 120;
/// Leaves room to hand out new ids for as long as anyone edits the file.
const MAX_ID: u64 = u64::MAX / 2;

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("That file is not a vo.uy Design document.")]
    NotADesign,
    #[error("That file was made by a newer vo.uy Design (format {found}, this app reads up to {supported}). Update the app to open it.")]
    Newer { found: u64, supported: u32 },
    #[error("That design file is damaged: {0}.")]
    Damaged(String),
    #[error("The design cannot be saved: {0}.")]
    Unsavable(String),
    #[error("Design files can be at most {} MB.", MAX_FILE_BYTES / (1024 * 1024))]
    TooLarge,
    #[error("The file was changed or removed by another program since it was opened.")]
    ChangedOnDisk,
    #[error("A file with that name already exists.")]
    Exists,
    #[error("That file does not exist.")]
    Missing,
    #[error("That is a folder or a device, not a file.")]
    NotAFile,
    #[error("That file is read-only.")]
    ReadOnly,
    #[error("That design is open in another window.")]
    InUse,
    #[error("{0}")]
    Invalid(String),
    #[error("The file could not be {action}: {}.", reason(.source))]
    Io { action: &'static str, source: io::Error },
}

impl FileError {
    pub fn read(source: io::Error) -> Self {
        Self::Io { action: "read", source }
    }

    pub fn write(source: io::Error) -> Self {
        Self::Io { action: "written", source }
    }
}

fn reason(e: &io::Error) -> Cow<'static, str> {
    match e.kind() {
        io::ErrorKind::NotFound => "the folder does not exist".into(),
        io::ErrorKind::PermissionDenied => "you do not have permission".into(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => "the disk is full".into(),
        io::ErrorKind::ReadOnlyFilesystem => "the disk is read-only".into(),
        _ => e.to_string().into(),
    }
}

/// The document as file bytes. Images that nothing uses are left out. Fails
/// when the result could not be opened again.
pub fn encode(doc: &Document) -> Result<Vec<u8>, FileError> {
    let used = check(doc).map_err(FileError::Unsavable)?;
    let mut shell = doc.clone_without_images();
    shell.images.clear();
    let mut out = format!("{{\"type\":\"{EXTENSION}\",\n\"version\":{FORMAT_VERSION},\n\"app\":\"{}\",\n\"document\":", env!("CARGO_PKG_VERSION")).into_bytes();
    let json = |e: serde_json::Error| FileError::Unsavable(e.to_string());
    serde_json::to_writer(&mut out, &shell).map_err(json)?;
    out.extend_from_slice(b",\n\"images\":{");
    let images: u64 = used.iter().map(|k| doc.images[*k].len() as u64 / 3 * 4 + 4).sum();
    if out.len() as u64 + images > MAX_FILE_BYTES {
        return Err(FileError::TooLarge);
    }
    for (i, key) in used.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        serde_json::to_writer(&mut out, key).map_err(json)?;
        out.extend_from_slice(b":\"");
        out.extend_from_slice(BASE64.encode(doc.images[*key].as_slice()).as_bytes());
        out.push(b'"');
    }
    out.extend_from_slice(b"}\n}\n");
    if out.len() as u64 > MAX_FILE_BYTES { Err(FileError::TooLarge) } else { Ok(out) }
}

/// From this size on a file is read on two threads.
const PARALLEL_FROM: usize = 4 << 20;

pub fn decode(bytes: &[u8]) -> Result<Document, FileError> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(FileError::TooLarge);
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let damaged = |e: serde_json::Error| FileError::Damaged(e.to_string());

    // The head is read on its own, so that a newer or damaged file is told apart from other files.
    // Both readings go over the whole file, so a large one is read for both at the same time.
    let read_head = || {
        let mut head = Head::default();
        let mut json = serde_json::Deserializer::from_slice(bytes);
        let whole = HeadSeed(&mut head).deserialize(&mut json).and_then(|()| json.end());
        (head, whole)
    };
    let read_body = || serde_json::from_slice::<Body>(bytes);
    let ((head, whole), body) = if bytes.len() < PARALLEL_FROM {
        (read_head(), None)
    } else {
        std::thread::scope(|s| {
            let head = s.spawn(read_head);
            let body = read_body();
            (head.join().unwrap_or_else(|e| std::panic::resume_unwind(e)), Some(body))
        })
    };
    if head.kind.as_ref().and_then(|k| k.as_str()) != Some(EXTENSION) {
        return Err(FileError::NotADesign);
    }
    match head.version.as_ref().and_then(|v| v.as_u64()) {
        Some(found) if found > u64::from(FORMAT_VERSION) => return Err(FileError::Newer { found, supported: FORMAT_VERSION }),
        Some(found) if found >= 1 => whole.map_err(damaged)?,
        _ => {
            whole.map_err(damaged)?;
            return Err(FileError::Damaged("it has no valid format version".into()));
        }
    }

    let body = body.unwrap_or_else(read_body).map_err(damaged)?;
    let mut doc = body.document;
    doc.images.extend(body.images.into_iter().map(|(k, v)| (k, v.0)));
    check(&doc).map_err(FileError::Damaged)?;
    repair(&mut doc).map_err(FileError::Damaged)?;
    Ok(doc)
}

#[derive(Default)]
struct Head {
    kind: Option<serde_json::Value>,
    version: Option<serde_json::Value>,
}

struct HeadSeed<'a>(&'a mut Head);

impl<'de> DeserializeSeed<'de> for HeadSeed<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for HeadSeed<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a design document")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            let slot = match key.as_str() {
                "type" => &mut self.0.kind,
                "version" => &mut self.0.version,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                    continue;
                }
            };
            if slot.is_some() {
                return Err(de::Error::custom("the file header appears twice"));
            }
            *slot = Some(map.next_value()?);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Body {
    document: Document,
    #[serde(default)]
    images: BTreeMap<String, Picture>,
}

struct Picture(ImageBytes);

impl<'de> Deserialize<'de> for Picture {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Text;
        impl Visitor<'_> for Text {
            type Value = Picture;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an image in base64")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Picture, E> {
                BASE64.decode(v).map(|b| Picture(Arc::new(b))).map_err(|_| E::custom("an image is not valid base64"))
            }
        }
        d.deserialize_str(Text)
    }
}

/// Puts right what a hand edited file can get wrong without losing layers,
/// so that later edits can rely on it.
pub(crate) fn repair(doc: &mut Document) -> Result<(), String> {
    let last = doc.nodes.keys().next_back().map_or(0, |id| id.0);
    doc.reserve_ids(NodeId(last));
    if next_id(doc).is_none_or(|id| id.0 > MAX_ID) {
        return Err("its layer ids are out of range".into());
    }
    for n in doc.nodes.values_mut() {
        if n.motion.clips.iter().any(|c| c.id > u32::MAX / 2) {
            return Err(format!("{} has an animation id out of range", label(n)));
        }
        if !n.motion.is_empty() {
            crate::ops::motion::mend(&mut n.motion);
        }
        if let NodeKind::Vector { network, .. } = &mut n.kind
            && network.as_ref().is_some_and(|w| !w.is_valid())
        {
            // The outline in `paths` is what is drawn, and it stays.
            *network = None;
        }
        crate::ops::each_paints(n, |paints| repair_pictures(paints));
        if let Some(t) = n.kind.any_text_mut() {
            repair_ranges(t);
        }
        for p in &mut n.export_settings {
            match &mut p.constraint {
                ExportConstraint::Scale(s) => *s = s.clamp(*PRESET_SCALES.start(), *PRESET_SCALES.end()),
                ExportConstraint::Width(s) | ExportConstraint::Height(s) => *s = s.clamp(*PRESET_SIDES.start(), *PRESET_SIDES.end()),
            }
        }
        repair_effects(&mut n.effects);
        if let Some(p) = &mut n.site {
            crate::site::keep_limits(p);
        }
        repair_numbers(n);
        // The window opens this address, so nothing else gets through.
        if !n.component.link.is_empty() && !is_web_link(&n.component.link) {
            n.component.link.clear();
        }
        if let Some((end, _)) = n.component.description.char_indices().nth(MAX_DESCRIPTION) {
            n.component.description.truncate(end);
        }
    }
    for s in doc.styles.values_mut() {
        match s {
            Style::Effect(effects) => repair_effects(effects),
            Style::Fill(paints) => repair_pictures(paints),
            Style::Text(t) => repair_pictures(&mut t.fills),
            Style::Grid(_) => {}
        }
    }
    repair_variables(doc);
    repair_notes(doc);
    repair_library(doc);
    doc.normalize_motion();
    let Document { timelines, pages, .. } = &mut *doc;
    timelines.retain(|page, _| pages.contains(page));
    crate::ops::prototype::mend_document(doc);
    crate::site::repair(doc);
    Ok(())
}

/// Makes every link between variables, collections, modes and layers lead somewhere.
fn repair_variables(doc: &mut Document) {
    let collections = &mut doc.variable_collections;
    for (id, c) in collections.iter_mut() {
        c.id.clone_from(id);
        let mut seen = BTreeSet::new();
        c.modes.retain(|m| seen.insert(m.id.clone()));
        if c.modes.is_empty() {
            c.modes.push(VariableMode { id: format!("{id}:1"), name: "Mode 1".into() });
        }
        if !c.modes.iter().any(|m| m.id == c.default_mode) {
            c.default_mode.clone_from(&c.modes[0].id);
        }
    }
    let variables = &mut doc.variables;
    variables.retain(|_, v| collections.contains_key(&v.collection));
    let kinds: BTreeMap<String, VariableKind> = variables.iter().map(|(id, v)| (id.clone(), v.kind)).collect();
    for (id, v) in variables.iter_mut() {
        v.id.clone_from(id);
        let c = &collections[&v.collection];
        v.values.retain(|mode, value| {
            c.modes.iter().any(|m| m.id == *mode)
                && match (&*value, v.kind) {
                    (VariableValue::Alias(to), kind) => to != id && kinds.get(to) == Some(&kind),
                    (VariableValue::Color(_), VariableKind::Color) | (VariableValue::Number(_), VariableKind::Number) => true,
                    (VariableValue::String(_), VariableKind::String) | (VariableValue::Boolean(_), VariableKind::Boolean) => true,
                    _ => false,
                }
        });
        v.values.entry(c.default_mode.clone()).or_insert_with(|| match v.kind {
            VariableKind::Color => VariableValue::Color(vds_doc::Color::BLACK),
            VariableKind::Number => VariableValue::Number(0.),
            VariableKind::String => VariableValue::String(String::new()),
            VariableKind::Boolean => VariableValue::Boolean(true),
        });
    }
    let mut listed = BTreeSet::new();
    for (id, c) in collections.iter_mut() {
        c.variables.retain(|v| variables.get(v).is_some_and(|v| v.collection == *id) && listed.insert(v.clone()));
    }
    for (id, v) in variables.iter().filter(|(id, _)| !listed.contains(*id)) {
        if let Some(c) = collections.get_mut(&v.collection) {
            c.variables.push(id.clone());
        }
    }
    for n in doc.nodes.values_mut().filter(|n| !n.variables.is_empty()) {
        n.variables.bindings.retain(|_, v| variables.contains_key(v));
        n.variables.modes.retain(|c, mode| collections.get(c).is_some_and(|c| c.modes.iter().any(|m| m.id == *mode)));
    }
}

/// Drops guides and comments whose page is gone, and leaves comments of missing layers on the page.
fn repair_notes(doc: &mut Document) {
    let mut guides = std::mem::take(&mut doc.guides);
    guides.retain(|page, all| {
        all.retain(|g| g.frame.is_none_or(|f| doc.page_of(f) == Some(*page)));
        doc.pages.contains(page) && !all.is_empty()
    });
    doc.guides = guides;
    let mut threads = std::mem::take(&mut doc.comments);
    let mut seen = BTreeSet::new();
    threads.retain_mut(|t| {
        if t.anchor.node.is_some_and(|n| doc.get(n).is_none()) {
            t.anchor.node = None;
        }
        let mut ids = BTreeSet::new();
        t.messages.retain(|m| ids.insert(m.id.clone()));
        !t.messages.is_empty() && doc.pages.contains(&t.anchor.page) && seen.insert(t.id.clone())
    });
    doc.comments = threads;
}

/// Puts the place and the colours of pictures into the range that can be drawn.
fn repair_pictures(paints: &mut [Paint]) {
    for p in paints {
        if let PaintKind::Image { props, .. } = &mut p.kind
            && !props.is_sane()
        {
            *props = props.sane();
        }
    }
}

/// Puts glass, blurs and shadows into the range that can be drawn.
fn repair_effects(effects: &mut [Effect]) {
    for e in effects {
        match e {
            Effect::Glass(g) => *g = g.clamped(),
            Effect::LayerBlur { radius, progressive, .. } | Effect::BackgroundBlur { radius, progressive, .. } => {
                *radius = radius.clamp(0., MAX_BLUR);
                *progressive = progressive.map(ProgressiveBlur::clamped);
            }
            Effect::DropShadow { offset, radius, spread, .. } | Effect::InnerShadow { offset, radius, spread, .. } => {
                *radius = radius.clamp(0., MAX_BLUR);
                [&mut offset.x, &mut offset.y, spread].into_iter().for_each(|v| *v = v.clamp(-1e6, 1e6));
            }
            _ => {}
        }
    }
}

/// Lengths further out than this overflow the pixel counts of the renderer.
const MAX_NUMBER: f64 = 1e8;

fn repair_numbers(n: &mut Node) {
    let thick = |w: f32| w > 1e6;
    if is_sound(n, MAX_NUMBER) && !thick(n.stroke.weight) && !n.stroke.side_weights.is_some_and(|w| w.into_iter().any(thick)) {
        return;
    }
    let t = &mut n.transform;
    [&mut t.a, &mut t.b, &mut t.c, &mut t.d].into_iter().for_each(|v| *v = v.clamp(-1e4, 1e4));
    [&mut t.tx, &mut t.ty].into_iter().for_each(|v| *v = v.clamp(-1e7, 1e7));
    n.size = Vec2::new(n.size.x.min(1e7), n.size.y.min(1e7));
    crate::figma::settle_values(n);
}

/// Forgets copies from libraries that are not there. The rest of the document works without them.
fn repair_library(doc: &mut Document) {
    doc.library_page = doc.library_page.filter(|id| doc.nodes.contains_key(id));
    let Document { library, library_page, nodes, styles, variables, variable_collections, .. } = doc;
    library.external.retain(|_, e| match (e.kind, e.node, &e.local_key) {
        (LibraryAssetKind::Component | LibraryAssetKind::ComponentSet, Some(id), _) => {
            library_page.is_some()
                && nodes.get(&id).is_some_and(|n| n.parent == *library_page && matches!(n.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_)))
        }
        (LibraryAssetKind::Style, _, Some(key)) => styles.contains_key(key),
        (LibraryAssetKind::Variable, _, Some(key)) => variables.contains_key(key),
        (LibraryAssetKind::VariableCollection, _, Some(key)) => variable_collections.contains_key(key),
        _ => false,
    });
    let mut seen = BTreeSet::new();
    library.enabled.retain(|l| seen.insert(l.id.clone()));
    let LibraryState { external, names, .. } = library;
    names.retain(|id, _| external.values().any(|e| e.library_id == *id));
}

/// The id the document would hand out next. The counter is private, so a copy without content is asked.
fn next_id(doc: &mut Document) -> Option<NodeId> {
    let nodes = std::mem::take(&mut doc.nodes);
    let mut probe = doc.clone_without_images();
    doc.nodes = nodes;
    probe.try_alloc_id()
}

fn repair_ranges(t: &mut TextProps) {
    let TextProps { content, runs, lists, .. } = t;
    let fix = |start: &mut usize, end: &mut usize| {
        *start = content.floor_char_boundary(*start);
        *end = content.floor_char_boundary(*end);
    };
    runs.retain_mut(|r| {
        fix(&mut r.start, &mut r.end);
        r.start < r.end
    });
    lists.retain_mut(|l| {
        fix(&mut l.start, &mut l.end);
        l.start <= l.end
    });
}

/// Whether a part of a document can be saved, and has no number further from zero than `limit`.
pub(crate) fn is_sound(part: &(impl Serialize + ?Sized), limit: f64) -> bool {
    let images = BTreeMap::new();
    part.serialize(&mut Scan { limit, ..Scan::new(&images) }).is_ok()
}

/// Whether the document can be saved and opened again: a sound layer tree and
/// only finite numbers. The error names the layer at fault, without a full stop.
pub fn validate(doc: &Document) -> Result<(), String> {
    check(doc).map(|_| ())
}

/// The keys of the pictures that something in the document names.
pub(crate) fn pictures_in_use(doc: &Document) -> BTreeSet<String> {
    let mut scan = Scan::new(&doc.images);
    let _ = doc.serialize(&mut scan);
    scan.used.into_iter().map(String::from).collect()
}

/// Validates, and returns the keys of the images in use.
fn check(doc: &Document) -> Result<BTreeSet<&str>, String> {
    check_tree(doc)?;
    let guides: usize = doc.guides.values().map(Vec::len).sum();
    let replies: usize = doc.comments.iter().map(|t| t.messages.len()).sum();
    for (count, what) in [(doc.variables.len(), "variables"), (guides, "guides"), (replies.max(doc.comments.len()), "comments")] {
        if count > MAX_ENTRIES {
            return Err(format!("it has more than {MAX_ENTRIES} {what}"));
        }
    }
    for n in doc.nodes.values() {
        if n.size.x < 0. || n.size.y < 0. {
            return Err(format!("{} has a negative size", label(n)));
        }
        if let NodeKind::Polygon { count } | NodeKind::Star { count, .. } = n.kind
            && count > MAX_POINTS
        {
            return Err(format!("{} has more than {MAX_POINTS} points", label(n)));
        }
        crate::ops::prototype::check_limits(&n.prototype).map_err(|e| format!("{} {e}", label(n)))?;
    }
    let mut scan = Scan::new(&doc.images);
    match doc.serialize(&mut scan) {
        Ok(()) => Ok(scan.used),
        Err(e) => Err(match doc.nodes.values().find(|n| n.serialize(&mut Scan::new(&doc.images)).is_err()) {
            Some(n) => format!("{} {}", label(n), e.0),
            None => format!("the document {}", e.0),
        }),
    }
}

fn check_tree(doc: &Document) -> Result<(), String> {
    if doc.pages.is_empty() {
        return Err("it has no pages".into());
    }
    if doc.nodes.len() > MAX_LAYERS {
        return Err(format!("it has more than {MAX_LAYERS} layers"));
    }
    if let Some((id, _)) = doc.nodes.iter().find(|(id, n)| **id != n.id) {
        return Err(format!("layer {} is stored under a wrong id", id.0));
    }
    let mut seen = BTreeSet::new();
    let library = doc.library_page.filter(|id| doc.nodes.contains_key(id));
    let mut stack = Vec::new();
    for id in doc.pages.iter().copied().chain(library) {
        let page = doc.get(id).ok_or_else(|| format!("page {} is missing", id.0))?;
        if !matches!(page.kind, NodeKind::Page { .. }) || page.parent.is_some() {
            return Err(format!("{} is not a page", label(page)));
        }
        if !seen.insert(id) {
            return Err(format!("{} is listed twice", label(page)));
        }
        stack.push((page, 0));
    }
    while let Some((n, depth)) = stack.pop() {
        if depth > MAX_DEPTH {
            return Err(format!("{} is more than {MAX_DEPTH} levels deep", label(n)));
        }
        for id in &n.children {
            let child = doc.get(*id).ok_or_else(|| format!("layer {} inside {} is missing", id.0, label(n)))?;
            if child.parent != Some(n.id) {
                return Err(format!("{} does not belong to the layer that holds it", label(child)));
            }
            if matches!(child.kind, NodeKind::Page { .. }) {
                return Err(format!("{} is a page inside another layer", label(child)));
            }
            if !seen.insert(*id) {
                return Err(format!("{} is listed twice", label(child)));
            }
            stack.push((child, depth + 1));
        }
    }
    match doc.nodes.values().find(|n| !seen.contains(&n.id)) {
        Some(n) => Err(format!("{} is not on any page", label(n))),
        None => Ok(()),
    }
}

fn label(n: &Node) -> String {
    let name: String = n.name.chars().take(60).collect();
    format!("{} \"{name}\"", if matches!(n.kind, NodeKind::Page { .. }) { "page" } else { "layer" })
}

/// A serializer that writes nothing. It visits every value that would be
/// saved, refuses what JSON cannot give back, and notes each image whose key
/// appears as a text anywhere, whatever field holds it.
struct Scan<'a> {
    images: &'a BTreeMap<String, ImageBytes>,
    used: BTreeSet<&'a str>,
    depth: usize,
    /// Numbers further from zero than this are refused.
    limit: f64,
}

#[derive(Debug)]
struct Fault(String);

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Fault {}

impl ser::Error for Fault {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

impl<'a> Scan<'a> {
    fn new(images: &'a BTreeMap<String, ImageBytes>) -> Self {
        Self { images, used: BTreeSet::new(), depth: 0, limit: f64::MAX }
    }

    fn level<'s>(&'s mut self, levels: usize) -> Result<Level<'s, 'a>, Fault> {
        self.depth += levels;
        if self.depth > MAX_VALUE_DEPTH { Err(Fault("is nested too deeply".into())) } else { Ok(Level { scan: self, levels, skip: None }) }
    }

    fn number(&self, v: f64) -> Result<(), Fault> {
        if v.is_finite() && v.abs() <= self.limit { Ok(()) } else { Err(Fault("has a number that is not finite".into())) }
    }
}

struct Level<'s, 'a> {
    scan: &'s mut Scan<'a>,
    levels: usize,
    skip: Option<&'static str>,
}

impl Level<'_, '_> {
    fn value<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Fault> {
        v.serialize(&mut *self.scan)
    }

    fn close(self) -> Result<(), Fault> {
        self.scan.depth -= self.levels;
        Ok(())
    }
}

macro_rules! accept {
    ($($name:ident: $ty:ty),*) => {
        $(fn $name(self, _: $ty) -> Result<(), Fault> {
            Ok(())
        })*
    };
}

impl<'s, 'a> Serializer for &'s mut Scan<'a> {
    type Ok = ();
    type Error = Fault;
    type SerializeSeq = Level<'s, 'a>;
    type SerializeTuple = Level<'s, 'a>;
    type SerializeTupleStruct = Level<'s, 'a>;
    type SerializeTupleVariant = Level<'s, 'a>;
    type SerializeMap = Level<'s, 'a>;
    type SerializeStruct = Level<'s, 'a>;
    type SerializeStructVariant = Level<'s, 'a>;

    accept!(
        serialize_bool: bool, serialize_i8: i8, serialize_i16: i16, serialize_i32: i32, serialize_i64: i64, serialize_u8: u8,
        serialize_u16: u16, serialize_u32: u32, serialize_u64: u64, serialize_char: char, serialize_bytes: &[u8], serialize_unit_struct: &'static str
    );

    fn serialize_f32(self, v: f32) -> Result<(), Fault> {
        self.number(v.into())
    }

    fn serialize_f64(self, v: f64) -> Result<(), Fault> {
        self.number(v)
    }

    fn serialize_str(self, v: &str) -> Result<(), Fault> {
        if let Some((key, _)) = self.images.get_key_value(v) {
            self.used.insert(key);
        }
        Ok(())
    }

    fn serialize_none(self) -> Result<(), Fault> {
        Ok(())
    }

    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> Result<(), Fault> {
        v.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Fault> {
        Ok(())
    }

    fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> Result<(), Fault> {
        Ok(())
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, v: &T) -> Result<(), Fault> {
        v.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(self, _: &'static str, _: u32, _: &'static str, v: &T) -> Result<(), Fault> {
        let mut level = self.level(1)?;
        level.value(v)?;
        level.close()
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Level<'s, 'a>, Fault> {
        self.level(1)
    }

    fn serialize_tuple(self, _: usize) -> Result<Level<'s, 'a>, Fault> {
        self.level(1)
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Level<'s, 'a>, Fault> {
        self.level(1)
    }

    fn serialize_tuple_variant(self, _: &'static str, _: u32, _: &'static str, _: usize) -> Result<Level<'s, 'a>, Fault> {
        self.level(2)
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Level<'s, 'a>, Fault> {
        self.level(1)
    }

    fn serialize_struct(self, name: &'static str, _: usize) -> Result<Level<'s, 'a>, Fault> {
        let mut level = self.level(1)?;
        // The image store itself would make every image count as used.
        level.skip = (name == "Document").then_some("images");
        Ok(level)
    }

    fn serialize_struct_variant(self, _: &'static str, _: u32, _: &'static str, _: usize) -> Result<Level<'s, 'a>, Fault> {
        self.level(2)
    }
}

macro_rules! items {
    ($($tr:ident::$f:ident),*) => {
        $(impl ser::$tr for Level<'_, '_> {
            type Ok = ();
            type Error = Fault;

            fn $f<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Fault> {
                self.value(v)
            }

            fn end(self) -> Result<(), Fault> {
                self.close()
            }
        })*
    };
}

macro_rules! fields {
    ($($tr:ident),*) => {
        $(impl ser::$tr for Level<'_, '_> {
            type Ok = ();
            type Error = Fault;

            fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, v: &T) -> Result<(), Fault> {
                if self.skip == Some(key) { Ok(()) } else { self.value(v) }
            }

            fn end(self) -> Result<(), Fault> {
                self.close()
            }
        })*
    };
}

items!(SerializeSeq::serialize_element, SerializeTuple::serialize_element, SerializeTupleStruct::serialize_field, SerializeTupleVariant::serialize_field);
fields!(SerializeStruct, SerializeStructVariant);

impl ser::SerializeMap for Level<'_, '_> {
    type Ok = ();
    type Error = Fault;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Fault> {
        self.value(key)
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Fault> {
        self.value(v)
    }

    fn end(self) -> Result<(), Fault> {
        self.close()
    }
}

/// What a file looked like when it was read or written, to notice changes by others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub len: u64,
    pub mtime: SystemTime,
    pub digest: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskState {
    Same,
    Changed,
    Missing,
}

#[derive(Debug)]
pub struct Loaded {
    pub doc: Document,
    pub stamp: Stamp,
}

pub fn load(path: &Path) -> Result<Loaded, FileError> {
    let (bytes, stamp) = read(path)?;
    Ok(Loaded { doc: decode(&bytes)?, stamp })
}

/// The bytes of a design file as they are on disk.
pub(crate) fn read(path: &Path) -> Result<(Vec<u8>, Stamp), FileError> {
    let mut file = open(path)?;
    // Taken before reading: a write that lands in between then shows as a newer time.
    let info = file.metadata().map_err(FileError::read)?;
    if info.len() > MAX_FILE_BYTES {
        return Err(FileError::TooLarge);
    }
    let mut bytes = Vec::with_capacity(info.len() as usize);
    Read::by_ref(&mut file).take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(FileError::read)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(FileError::TooLarge);
    }
    let stamp = stamp(&info, &bytes);
    Ok((bytes, stamp))
}

/// Opens only plain files: opening a pipe would wait for ever.
fn open(path: &Path) -> Result<File, FileError> {
    let missing = |e: io::Error| if e.kind() == io::ErrorKind::NotFound { FileError::Missing } else { FileError::read(e) };
    if !fs::metadata(path).map_err(missing)?.is_file() {
        return Err(FileError::NotAFile);
    }
    File::open(path).map_err(missing)
}

fn stamp(info: &fs::Metadata, bytes: &[u8]) -> Stamp {
    Stamp { len: bytes.len() as u64, mtime: modified(info), digest: Sha256::digest(bytes).into() }
}

fn modified(info: &fs::Metadata) -> SystemTime {
    info.modified().unwrap_or(SystemTime::UNIX_EPOCH)
}

fn digest_of(path: &Path) -> Result<[u8; 32], FileError> {
    let mut file = open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return Ok(hash.finalize().into()),
            Ok(n) => hash.update(&buffer[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(FileError::read(e)),
        }
    }
}

/// Compares the file with `stamp`. Cheap when size and time are the same; the
/// content is only read when the time differs.
pub fn changed_on_disk(path: &Path, stamp: &Stamp) -> DiskState {
    let info = match fs::metadata(path) {
        Ok(info) => info,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return DiskState::Missing,
        Err(_) => return DiskState::Changed,
    };
    if !info.is_file() || info.len() != stamp.len {
        return DiskState::Changed;
    }
    if modified(&info) == stamp.mtime {
        return DiskState::Same;
    }
    match digest_of(path) {
        Ok(digest) if digest == stamp.digest => DiskState::Same,
        Err(FileError::Missing) => DiskState::Missing,
        _ => DiskState::Changed,
    }
}

/// Saves over the file that `expected` describes, or creates a new one when it is `None`.
pub fn save(path: &Path, bytes: &[u8], expected: Option<&Stamp>) -> Result<Stamp, FileError> {
    replace(path, bytes, expected.map_or(Mode::New, Mode::Matching), false)
}

/// Saves whatever is there now, for after the user has confirmed it.
pub fn save_over(path: &Path, bytes: &[u8]) -> Result<Stamp, FileError> {
    replace(path, bytes, Mode::Any, false)
}

/// Writes a file in full or not at all. Without `overwrite` an existing file gives [`FileError::Exists`].
pub fn write_atomic(path: &Path, bytes: &[u8], overwrite: bool) -> Result<(), FileError> {
    replace(path, bytes, if overwrite { Mode::Any } else { Mode::New }, false).map(|_| ())
}

/// Lets `make` fill a file next to `path`, which takes its place once it is complete and is removed when `make` fails.
pub(crate) fn write_with<T, E: From<FileError>>(path: &Path, overwrite: bool, make: impl FnOnce(&Path) -> Result<T, E>) -> Result<T, E> {
    let target = follow(path).map_err(FileError::write)?;
    let old = fs::symlink_metadata(&target).ok();
    match &old {
        Some(_) if !overwrite => return Err(FileError::Exists.into()),
        Some(info) if !info.is_file() => return Err(FileError::NotAFile.into()),
        Some(info) if info.permissions().readonly() => return Err(FileError::ReadOnly.into()),
        _ => {}
    }
    let (file, temp) = Temp::create(&target, old.is_some()).map_err(FileError::write)?;
    let made = make(&temp.path)?;
    if let Some(old) = &old {
        keep_access(&file, old).map_err(FileError::write)?;
    }
    file.sync_all().map_err(FileError::write)?;
    drop(file);
    if overwrite {
        temp.rename(&target).map_err(FileError::write)?
    } else {
        temp.claim(&target)?
    }
    sync_dir(folder(&target));
    Ok(made)
}

/// Like [`write_atomic`] with overwriting, readable by the owner only.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<(), FileError> {
    replace(path, bytes, Mode::Any, true).map(|_| ())
}

#[derive(Clone, Copy)]
enum Mode<'a> {
    New,
    Any,
    Matching(&'a Stamp),
}

fn replace(path: &Path, bytes: &[u8], mode: Mode, private: bool) -> Result<Stamp, FileError> {
    let target = follow(path).map_err(FileError::write)?;
    let old = match fs::symlink_metadata(&target) {
        Ok(info) => Some(info),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(FileError::write(e)),
    };
    match (&old, mode) {
        (Some(_), Mode::New) => return Err(FileError::Exists),
        (Some(info), _) if !info.is_file() => return Err(FileError::NotAFile),
        (Some(info), Mode::Matching(s)) if info.len() != s.len => return Err(FileError::ChangedOnDisk),
        (Some(info), _) if info.permissions().readonly() => return Err(FileError::ReadOnly),
        (None, Mode::Matching(_)) => return Err(FileError::ChangedOnDisk),
        _ => {}
    }
    let (mut file, temp) = Temp::create(&target, private || old.is_some()).map_err(FileError::write)?;
    let written = (|| {
        file.write_all(bytes)?;
        if let Some(old) = old.as_ref().filter(|_| !private) {
            keep_access(&file, old)?;
        }
        file.sync_all()?;
        file.metadata()
    })();
    let info = written.map_err(FileError::write)?;
    drop(file);
    match mode {
        Mode::New => temp.claim(&target)?,
        Mode::Any => temp.rename(&target).map_err(FileError::write)?,
        Mode::Matching(s) => {
            // Last thing before the rename, to leave another program the least room.
            match digest_of(&target) {
                Ok(digest) if digest == s.digest => {}
                Ok(_) | Err(FileError::Missing | FileError::NotAFile) => return Err(FileError::ChangedOnDisk),
                Err(e) => return Err(e),
            }
            temp.rename(&target).map_err(FileError::write)?;
        }
    }
    sync_dir(folder(&target));
    Ok(stamp(&info, bytes))
}

/// The file a chain of symlinks ends at, which need not exist yet.
fn follow(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    for _ in 0..40 {
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink()) {
            return Ok(path);
        }
        let to = fs::read_link(&path)?;
        path = folder(&path).join(to);
    }
    Err(io::Error::other("the link points back to itself"))
}

fn folder(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

#[cfg(unix)]
fn keep_access(file: &File, old: &fs::Metadata) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
    let new = file.metadata()?;
    let mut mode = old.mode() & 0o777;
    let same = (new.uid(), new.gid()) == (old.uid(), old.gid());
    if !same && fchown(file, Some(old.uid()), Some(old.gid())).is_err() && fchown(file, None, Some(old.gid())).is_err() {
        // The group is another one now, so it gets no more than everyone has.
        mode = mode & 0o707 | (mode & 0o007) << 3;
    }
    file.set_permissions(fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn keep_access(file: &File, old: &fs::Metadata) -> io::Result<()> {
    file.set_permissions(old.permissions())
}

/// Makes the rename itself survive a power cut. The file is complete either
/// way, so a system that cannot do this is no reason to report a failed save.
fn sync_dir(dir: &Path) {
    if cfg!(unix) {
        let _ = File::open(dir).and_then(|d| d.sync_all());
    }
}

/// A file next to the target, removed again unless it takes the target's place.
struct Temp {
    path: PathBuf,
    keep: bool,
}

impl Temp {
    fn create(target: &Path, private: bool) -> io::Result<(File, Self)> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = target.file_name().ok_or_else(|| io::Error::other("the path has no file name"))?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if private {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        #[cfg(not(unix))]
        let _ = private;
        // Names may have 255 bytes on most systems, and the suffix has to fit as well.
        let name = if name.len() > 200 { name.to_string_lossy().chars().take(50).collect::<String>().into() } else { name.to_owned() };
        for _ in 0..10_000 {
            let mut own = name.clone();
            own.push(format!(".tmp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            let path = target.with_file_name(own);
            match options.open(&path) {
                Ok(file) => return Ok((file, Self { path, keep: false })),
                // Left by an interrupted save of a process that had the same number.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::from(io::ErrorKind::AlreadyExists))
    }

    fn rename(mut self, target: &Path) -> io::Result<()> {
        let mut tries = 0;
        // On Windows a virus scanner or a sync program that reads the old file can be in the way for a moment.
        while let Err(e) = fs::rename(&self.path, target) {
            tries += 1;
            if !cfg!(windows) || tries > 100 || e.kind() != io::ErrorKind::PermissionDenied && e.raw_os_error() != Some(32) {
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.keep = true;
        Ok(())
    }

    /// Takes a name that must still be free, which a hard link does in one step.
    fn claim(self, target: &Path) -> Result<(), FileError> {
        match fs::hard_link(&self.path, target) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(FileError::Exists),
            Err(_) => self.reserve(target),
        }
    }

    /// The same for disks without hard links: an empty file holds the name first.
    fn reserve(self, target: &Path) -> Result<(), FileError> {
        OpenOptions::new().write(true).create_new(true).open(target).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => FileError::Exists,
            _ => FileError::write(e),
        })?;
        self.rename(target).map_err(|e| {
            let _ = fs::remove_file(target);
            FileError::write(e)
        })
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use vds_doc::{
        Affine, AiVersion, Color, Command, Expression, GlassEffect, ImageScaleMode, Paint, PaintKind, Rect, TextRun, TextStyle, Vec2, VectorNetwork,
    };

    pub struct TempDir {
        pub path: PathBuf,
    }

    impl TempDir {
        pub fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!("vouy-design-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        pub fn join(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.path).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn broken_links_are_put_right() {
        let mut doc = sample();
        let page = doc.pages[0];
        let frame = doc.get(page).unwrap().children[0];
        let raw = serde_json::json!({
            "variables": {
                "a": {"id": "wrong", "name": "a", "collection": "c", "kind": "Color", "values": {"m": {"Number": 3.0}, "gone": {"Boolean": true}},
                      "description": "", "scopes": [], "hidden_from_publishing": false, "key": null},
                "b": {"id": "b", "name": "b", "collection": "c", "kind": "Color", "values": {"m": {"Alias": "none"}},
                      "description": "", "scopes": [], "hidden_from_publishing": false, "key": null},
                "lost": {"id": "lost", "name": "x", "collection": "none", "kind": "Color", "values": {},
                      "description": "", "scopes": [], "hidden_from_publishing": false, "key": null}},
            "collections": {
                "c": {"id": "c", "name": "C", "modes": [{"id": "m", "name": "M"}, {"id": "m", "name": "M"}], "default_mode": "x", "variables": ["b", "b", "none"], "key": null},
                "empty": {"id": "e", "name": "E", "modes": [], "default_mode": "", "variables": ["a"], "key": null}}
        });
        doc.variables = serde_json::from_value(raw["variables"].clone()).unwrap();
        doc.variable_collections = serde_json::from_value(raw["collections"].clone()).unwrap();
        let n = doc.get_mut(frame).unwrap();
        n.variables.bindings.extend([("fills/0".into(), "a".into()), ("opacity".into(), "none".into())]);
        n.variables.modes.extend([("c".into(), "m".into()), ("none".into(), "m".into()), ("empty".into(), "m".into())]);
        n.export_settings = vec![vds_doc::ExportPreset { constraint: ExportConstraint::Width(-5.), ..Default::default() }];
        let guide = |frame| vds_doc::Guide { axis: vds_doc::GuideAxis::X, offset: 1., frame };
        doc.guides.insert(page, vec![guide(None), guide(Some(frame)), guide(Some(NodeId(999)))]);
        doc.guides.insert(NodeId(999), vec![guide(None)]);
        let thread = |id: &str, page, node| vds_doc::CommentThread {
            id: id.into(),
            anchor: vds_doc::CommentAnchor { page, node, offset: Vec2::ZERO },
            messages: vec![vds_doc::Comment { id: "1".into(), author: String::new(), text: "x".into(), created: String::new(), edited: None }],
            resolved: false,
        };
        doc.comments = vec![thread("1", page, Some(NodeId(999))), thread("1", page, None), thread("2", NodeId(999), None)];
        let doc = decode(&encode(&doc).unwrap()).unwrap();
        let c = &doc.variable_collections["c"];
        assert_eq!((c.modes.len(), c.default_mode.as_str(), c.variables.as_slice()), (1, "m", ["b".to_string(), "a".into()].as_slice()));
        let e = &doc.variable_collections["empty"];
        assert_eq!((e.id.as_str(), e.modes.len(), e.default_mode == e.modes[0].id, e.variables.len()), ("empty", 1, true, 0));
        let black = BTreeMap::from([("m".to_string(), VariableValue::Color(Color::BLACK))]);
        assert_eq!(doc.variables.keys().collect::<Vec<_>>(), ["a", "b"]);
        assert!(doc.variables.iter().all(|(id, v)| v.id == *id && v.values == black));
        let n = doc.get(frame).unwrap();
        assert_eq!((n.variables.bindings.len(), n.variables.modes.len()), (1, 1));
        assert_eq!(n.export_settings[0].constraint, ExportConstraint::Width(1.));
        assert_eq!((doc.guides.len(), doc.guides[&page].len()), (1, 2));
        assert_eq!((doc.comments.len(), doc.comments[0].anchor.node), (1, None));
        assert_eq!(decode(&encode(&doc).unwrap()).unwrap().variables, doc.variables);
        let mut many = doc.clone();
        many.guides.insert(page, vec![guide(None); MAX_ENTRIES + 1]);
        assert!(validate(&many).unwrap_err().contains("guides"));
    }

    pub fn sample() -> Document {
        let mut doc = Document::new("Sample");
        let page = doc.add_page("Page 1");
        let frame = add(&mut doc, page, |id| Node::frame(id, Rect::new(0., 0., 300., 200.)));
        add(&mut doc, frame, |id| Node::rectangle(id, Rect::new(10., 20., 30.5, 40.1)));
        add(&mut doc, frame, |id| Node::text(id, Rect::new(0., 0., 50., 20.), "1. Grüße\n2. b", TextStyle::default()));
        doc
    }

    fn add(doc: &mut Document, parent: NodeId, make: impl FnOnce(NodeId) -> Node) -> NodeId {
        let id = doc.alloc_id();
        doc.insert(parent, make(id)).unwrap()
    }

    fn rect(id: NodeId) -> Node {
        Node::rectangle(id, Rect::new(0., 0., 1., 1.))
    }

    fn image(key: &str) -> Paint {
        Paint { kind: PaintKind::Image { image_ref: key.into(), scale_mode: ImageScaleMode::Fill, props: Default::default() }, ..Paint::solid(Color::BLACK) }
    }

    fn text(bytes: &[u8]) -> &str {
        std::str::from_utf8(bytes).unwrap()
    }

    fn layer(doc: &mut Document) -> &mut Node {
        doc.get_mut(NodeId(3)).unwrap()
    }

    #[test]
    fn odd_picture_settings_are_put_right() {
        let mut doc = Document::new("t");
        let page = doc.add_page("p");
        add(&mut doc, page, |id| {
            let mut paint = image("gone");
            if let PaintKind::Image { props, .. } = &mut paint.kind {
                (props.turns, props.tile_scale, props.adjust.tint) = (9, -3., 40.);
                props.crop = Some(Rect::new(0., 0., 0., 1.));
            }
            Node { fills: vec![paint], ..rect(id) }
        });
        repair(&mut doc).unwrap();
        let PaintKind::Image { props, .. } = &doc.nodes.values().find(|n| !n.fills.is_empty()).unwrap().fills[0].kind else { panic!() };
        assert!(props.is_sane());
        assert_eq!((props.turns, props.crop, props.adjust.tint), (1, None, 1.));
    }

    fn damaged(r: Result<Document, FileError>) -> String {
        match r {
            Err(FileError::Damaged(why)) => why,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_document_survives_the_round_trip() {
        let doc = sample();
        let bytes = encode(&doc).unwrap();
        let back = decode(&bytes).unwrap();
        assert_eq!(back.to_json().unwrap(), doc.to_json().unwrap());
        assert_eq!(encode(&back).unwrap(), bytes);
        let lines: Vec<&str> = text(&bytes).lines().collect();
        assert_eq!(lines[0], "{\"type\":\"vouydesign\",");
        assert_eq!(lines[1], "\"version\":2,");
        assert!(lines[2].starts_with("\"app\":\"") && lines[3].starts_with("\"document\":{") && lines[4].starts_with("\"images\":{"));
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["app"], env!("CARGO_PKG_VERSION"));
        let mut with_mark = b"\xEF\xBB\xBF".to_vec();
        with_mark.extend(&bytes);
        assert!(decode(&with_mark).is_ok());
    }

    #[test]
    fn images_are_kept_wherever_they_are_used() {
        let mut doc = sample();
        for key in ["fill", "stroke", "style", "run", "base", "old", "unused"] {
            doc.images.insert(key.into(), Arc::new(vec![0, 159, 255, key.len() as u8]));
        }
        doc.images.insert("empty".into(), Arc::default());
        let n = layer(&mut doc);
        n.fills = vec![image("fill"), image("not there"), image("empty")];
        n.stroke.paints = vec![image("stroke")];
        n.ai_versions = vec![AiVersion { image_ref: "old".into(), prompt: String::new() }];
        doc.styles.insert("s".into(), Style::Fill(vec![image("style")]));
        let NodeKind::Text(t) = &mut doc.get_mut(NodeId(4)).unwrap().kind else { panic!() };
        t.style.fills = vec![image("base")];
        t.runs = vec![TextRun { start: 0, end: 2, style: TextStyle { fills: vec![image("run")], ..TextStyle::default() } }];
        let back = decode(&encode(&doc).unwrap()).unwrap();
        doc.images.remove("unused");
        assert_eq!(back.images, doc.images);
    }

    #[test]
    fn other_files_are_not_designs() {
        for other in [
            "",
            " ",
            "x",
            "[]",
            "null",
            "{}",
            "\u{89}PNG",
            "<svg/>",
            r#"{"type":"vouydesign/clip","version":1}"#,
            r#"{"type":1,"version":1}"#,
            r#"{"version":1,"document":{}}"#,
        ] {
            assert!(matches!(decode(other.as_bytes()), Err(FileError::NotADesign)), "{other}");
        }
        assert!(matches!(decode(b"\xff\xfe\0\x01"), Err(FileError::NotADesign)));
        assert!(matches!(decode(sample().to_json().unwrap().as_bytes()), Err(FileError::NotADesign)));
    }

    #[test]
    fn newer_files_say_so_whatever_they_hold() {
        for newer in
            [r#"{"type":"vouydesign","version":3,"document":7}"#, r#"{"document":[],"version":3,"type":"vouydesign"}"#, r#"{"type":"vouydesign","version":3,"#]
        {
            assert!(matches!(decode(newer.as_bytes()), Err(FileError::Newer { found: 3, supported: 2 })), "{newer}");
        }
        for bad in ["0", "-1", "1.5", "\"1\"", "null", "{}"] {
            damaged(decode(format!(r#"{{"type":"vouydesign","version":{bad},"document":{{}}}}"#).as_bytes()));
        }
        damaged(decode(br#"{"type":"vouydesign"}"#));
        damaged(decode(br#"{"type":"vouydesign","version":1}"#));
        damaged(decode(br#"{"type":"vouydesign","version":1,"version":1,"document":{}}"#));
    }

    #[test]
    fn a_file_cut_off_anywhere_is_refused() {
        let mut doc = sample();
        doc.images.insert("i".into(), Arc::new(vec![7; 90]));
        layer(&mut doc).fills = vec![image("i")];
        let bytes = encode(&doc).unwrap();
        let end = bytes.len() - 1;
        for cut in 0..end {
            match decode(&bytes[..cut]) {
                Err(FileError::NotADesign) => assert!(cut < 21, "{cut}"),
                Err(FileError::Damaged(_)) => {}
                other => panic!("{cut}: {other:?}"),
            }
        }
        assert!(decode(&bytes[..end]).is_ok());
        damaged(decode(&[&bytes[..], b"x"].concat()));
        damaged(decode(text(&bytes).replace("BwcH", "B?cH").as_bytes()));
    }

    #[test]
    fn unknown_fields_are_tolerated() {
        let more = text(&encode(&sample()).unwrap()).replacen("\"app\":", "\"later\":{\"a\":[1,{}]},\n\"app\":", 1).replacen(
            "\"document\":{",
            "\"document\":{\"more\":[[]],",
            1,
        );
        assert_eq!(decode(more.as_bytes()).unwrap().nodes.len(), 4);
    }

    #[test]
    fn deep_nesting_does_not_overflow_the_stack() {
        const DEEP: usize = 100_000;
        let whole = encode(&sample()).unwrap();
        let whole = text(&whole);
        let (open, close) = ("[".repeat(DEEP), "]".repeat(DEEP));
        let objects = format!("{}1{}", "{\"a\":".repeat(DEEP), "}".repeat(DEEP));
        for deep in [format!("{open}{close}"), objects] {
            // Skipped where the key is unknown, refused where a value is expected.
            assert!(decode(whole.replacen("\"app\":", &format!("\"later\":{deep},\"app\":"), 1).as_bytes()).is_ok());
            assert!(decode(whole.replacen("\"document\":{", &format!("\"document\":{{\"later\":{deep},"), 1).as_bytes()).is_ok());
            assert!(matches!(decode(deep.as_bytes()), Err(FileError::NotADesign)));
            assert!(matches!(decode(format!(r#"{{"type":{deep},"version":1}}"#).as_bytes()), Err(FileError::NotADesign)));
            damaged(decode(format!(r#"{{"type":"vouydesign","version":{deep}}}"#).as_bytes()));
            damaged(decode(format!(r#"{{"type":"vouydesign","version":1,"document":{deep}}}"#).as_bytes()));
            damaged(decode(whole.replacen("\"fills\":[", &format!("\"fills\":[{deep},"), 1).as_bytes()));
        }
        assert!(matches!(decode(open.as_bytes()), Err(FileError::NotADesign)));
    }

    #[test]
    fn nested_expressions_load_or_are_refused_before_saving() {
        let nested = |levels: usize| {
            let mut e = Expression::boolean(true);
            for _ in 0..levels {
                e = Expression::logical_not(e);
            }
            let mut doc = sample();
            layer(&mut doc).prototype.reactions = serde_json::from_value(serde_json::json!([])).unwrap();
            let action = vds_doc::Action::SetVariable { variable: "v".into(), value: e };
            layer(&mut doc).prototype.reactions.push(vds_doc::Reaction {
                trigger: vds_doc::Trigger::OnClick,
                actions: vec![action],
                transition: Default::default(),
            });
            doc
        };
        let mut saved = 0;
        for levels in 1..90 {
            if let Ok(bytes) = encode(&nested(levels)) {
                decode(&bytes).unwrap();
                saved = levels;
            }
        }
        assert!((20..89).contains(&saved), "{saved}");
        assert!(validate(&nested(500)).unwrap_err().contains("nested too deeply"));
    }

    #[test]
    fn numbers_that_are_not_finite_are_never_saved() {
        let set: [fn(&mut Node); 8] = [
            |n| n.size.x = f32::NAN,
            |n| n.transform.tx = f32::INFINITY,
            |n| n.opacity = f32::NAN,
            |n| n.corner_radii[2] = f32::NEG_INFINITY,
            |n| n.stroke.weight = f32::NAN,
            |n| n.fills[0].opacity = f32::NAN,
            |n| n.fills = vec![Paint::solid(Color { r: f32::NAN, ..Color::BLACK })],
            // Would come back as "no limit" without a word.
            |n| n.layout_child.max_w = Some(f32::NAN),
        ];
        for (i, f) in set.iter().enumerate() {
            let mut doc = sample();
            f(layer(&mut doc));
            let why = validate(&doc).unwrap_err();
            assert_eq!(why, "layer \"Rectangle\" has a number that is not finite", "{i}");
            assert!(matches!(encode(&doc), Err(FileError::Unsavable(_))));
        }
        let mut doc = sample();
        doc.styles.insert("s".into(), Style::Text(TextStyle { font_size: f32::NAN, ..TextStyle::default() }));
        assert_eq!(validate(&doc).unwrap_err(), "the document has a number that is not finite");
        let mut doc = sample();
        layer(&mut doc).size.y = -1.;
        assert!(validate(&doc).unwrap_err().contains("negative size"));
        // Fits in JSON, not in an f32.
        let bytes = encode(&sample()).unwrap();
        assert!(damaged(decode(text(&bytes).replace("30.5", "1e39").as_bytes())).contains("not finite"));
        damaged(decode(text(&bytes).replace("30.5", "1e999").as_bytes()));
        damaged(decode(text(&bytes).replace("30.5", "null").as_bytes()));
        let mut extreme = sample();
        layer(&mut extreme).transform = Affine { a: 9e3, b: f32::MIN_POSITIVE, c: -0., d: 0.1, tx: 1e-45, ty: -9.9e7 };
        assert_eq!(decode(&encode(&extreme).unwrap()).unwrap().nodes, extreme.nodes);
        // The renderer never comes to an end with these.
        layer(&mut extreme).transform = Affine { a: f32::MAX, b: f32::MIN_POSITIVE, c: -0., d: 0.1, tx: 1e-45, ty: -f32::MAX };
        let mut back = decode(&encode(&extreme).unwrap()).unwrap();
        assert_eq!(layer(&mut back).transform, Affine { a: 1e4, b: f32::MIN_POSITIVE, c: -0., d: 0.1, tx: 1e-45, ty: -1e7 });
    }

    #[test]
    fn glass_and_blurs_load_from_old_files_and_stay_in_range() {
        let mut doc = sample();
        let progressive = Some(ProgressiveBlur { start_radius: 7.25, ..ProgressiveBlur::DOWN });
        layer(&mut doc).effects = vec![
            Effect::Glass(GlassEffect { splay: 0.625, ..Default::default() }),
            Effect::LayerBlur { radius: 9., visible: true, progressive },
            Effect::BackgroundBlur { radius: 5., visible: true, progressive: None },
        ];
        let bytes = encode(&doc).unwrap();
        assert_eq!(decode(&bytes).unwrap().nodes, doc.nodes);
        // Files from before these fields existed.
        let json: String = text(&bytes).split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(json.contains("0.625") && json.contains("7.25"), "{json}");
        let mut value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        fn strip(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(m) => {
                    m.remove("splay");
                    m.remove("progressive");
                    m.values_mut().for_each(strip);
                }
                serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
                _ => {}
            }
        }
        strip(&mut value);
        let mut old = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        let effects = &layer(&mut old).effects;
        assert!(matches!(&effects[0], Effect::Glass(g) if g.splay == 0.));
        assert!(matches!(&effects[1], Effect::LayerBlur { progressive: None, .. }));

        let wild = text(&bytes).replace("0.625", "40.0").replace("7.25", "1e30");
        let mut back = decode(wild.as_bytes()).unwrap();
        let effects = &layer(&mut back).effects;
        assert!(matches!(&effects[0], Effect::Glass(g) if g.splay == 1.), "{effects:?}");
        assert!(matches!(&effects[1], Effect::LayerBlur { progressive: Some(p), .. } if p.start_radius == MAX_BLUR), "{effects:?}");

        for bad in [
            Effect::Glass(GlassEffect { splay: f32::NAN, ..Default::default() }),
            Effect::LayerBlur { radius: 1., visible: true, progressive: Some(ProgressiveBlur { start_radius: f32::INFINITY, ..ProgressiveBlur::DOWN }) },
        ] {
            layer(&mut doc).effects = vec![bad];
            assert!(validate(&doc).unwrap_err().contains("not finite"));
        }
    }

    #[test]
    fn a_broken_layer_tree_is_refused() {
        let page = NodeId(1);
        let (frame, rect_id) = (NodeId(2), NodeId(3));
        type Break = Box<dyn Fn(&mut Document)>;
        let cases: Vec<(&str, Break)> = vec![
            ("no pages", Box::new(|d| d.pages.clear())),
            ("listed twice", Box::new(move |d| d.pages.push(page))),
            ("is missing", Box::new(|d| d.pages.push(NodeId(77)))),
            ("not a page", Box::new(move |d| d.pages.push(frame))),
            ("is missing", Box::new(move |d| d.get_mut(frame).unwrap().children.push(NodeId(77)))),
            ("listed twice", Box::new(move |d| d.get_mut(frame).unwrap().children.push(rect_id))),
            ("does not belong", Box::new(move |d| d.get_mut(rect_id).unwrap().parent = Some(page))),
            ("does not belong", Box::new(move |d| d.get_mut(rect_id).unwrap().parent = None)),
            ("not on any page", Box::new(move |d| d.get_mut(frame).unwrap().children.clear())),
            ("wrong id", Box::new(move |d| d.get_mut(rect_id).unwrap().id = NodeId(9))),
            // A ring that hangs on nothing.
            (
                "not on any page",
                Box::new(move |d| {
                    d.get_mut(page).unwrap().children.clear();
                    d.get_mut(frame).unwrap().parent = Some(rect_id);
                    d.get_mut(rect_id).unwrap().children.push(frame);
                }),
            ),
            // A ring that the page reaches, a layer inside itself, and a page inside its own frame.
            ("does not belong", Box::new(move |d| d.get_mut(rect_id).unwrap().children.push(frame))),
            ("does not belong", Box::new(move |d| d.get_mut(rect_id).unwrap().children.push(rect_id))),
            ("does not belong", Box::new(move |d| d.get_mut(rect_id).unwrap().children.push(page))),
            (
                "not a page",
                Box::new(move |d| {
                    d.get_mut(rect_id).unwrap().children.push(page);
                    d.get_mut(page).unwrap().parent = Some(rect_id);
                }),
            ),
            ("points", Box::new(move |d| d.get_mut(rect_id).unwrap().kind = NodeKind::Polygon { count: u32::MAX })),
        ];
        for (i, (want, f)) in cases.iter().enumerate() {
            let mut doc = sample();
            f(&mut doc);
            let why = validate(&doc).unwrap_err();
            assert!(why.contains(want), "{i}: {why}");
            assert!(encode(&doc).is_err());
            let file = format!(r#"{{"type":"vouydesign","version":1,"document":{}}}"#, doc.to_json().unwrap());
            assert_eq!(damaged(decode(file.as_bytes())), why, "{i}");
        }
    }

    #[test]
    fn layers_can_be_deep_and_many_up_to_the_limit() {
        let chain = |levels: usize| {
            let mut doc = Document::new("deep");
            let mut at = doc.add_page("p");
            for _ in 0..levels {
                at = add(&mut doc, at, |id| Node::frame(id, Rect::new(0., 0., 1., 1.)));
            }
            doc
        };
        assert_eq!(decode(&encode(&chain(MAX_DEPTH)).unwrap()).unwrap().nodes.len(), MAX_DEPTH + 1);
        assert!(validate(&chain(MAX_DEPTH + 1)).unwrap_err().contains("levels deep"));
        assert!(validate(&chain(100_000)).unwrap_err().contains("levels deep"));
        let mut wide = Document::new("wide");
        let page = wide.add_page("p");
        for _ in 0..MAX_LAYERS {
            add(&mut wide, page, |id| Node::new(id, NodeKind::Group));
        }
        assert!(validate(&wide).unwrap_err().contains("more than 200000 layers"));
    }

    #[test]
    fn the_library_page_counts_and_may_be_absent() {
        let mut doc = sample();
        let lib = vds_doc::ensure_library_page(&mut doc);
        add(&mut doc, lib, rect);
        assert_eq!(decode(&encode(&doc).unwrap()).unwrap().library_page, Some(lib));
        doc.library_page = None;
        assert!(validate(&doc).is_err());
        let mut doc = sample();
        doc.library_page = Some(NodeId(50));
        assert!(validate(&doc).is_ok());
        doc.library_page = Some(NodeId(1));
        assert!(validate(&doc).is_err());
    }

    #[test]
    fn a_wrong_id_counter_cannot_overwrite_layers() {
        let bytes = encode(&sample()).unwrap();
        let mut doc = decode(text(&bytes).replace("\"next_id\":4", "\"next_id\":0").as_bytes()).unwrap();
        assert_eq!(doc.alloc_id(), NodeId(5));
        assert!(damaged(decode(text(&bytes).replace("\"next_id\":4", &format!("\"next_id\":{}", u64::MAX)).as_bytes())).contains("out of range"));
        let mut last = sample();
        let page = last.pages[0];
        last.insert(page, rect(NodeId(u64::MAX))).unwrap();
        damaged(decode(&encode(&last).unwrap()));
    }

    #[test]
    fn text_ranges_and_networks_are_put_right() {
        let mut doc = sample();
        let NodeKind::Text(t) = &mut doc.get_mut(NodeId(4)).unwrap().kind else { panic!() };
        let len = t.content.len();
        let style = TextStyle::default();
        // "1. Grüße": the umlaut takes bytes 5 and 6.
        t.runs = [(0, 6), (6, 9999), (5000, 9999), (8, 3)].map(|(start, end)| TextRun { start, end, style: style.clone() }).to_vec();
        t.lists = vec![vds_doc::ListRange { start: 6, end: usize::MAX, kind: Default::default(), level: 0 }];
        let mut net = VectorNetwork::default();
        net.regions.push(serde_json::from_value(serde_json::json!({"loops": [[5]], "rule": "NonZero"})).unwrap());
        layer(&mut doc).kind = NodeKind::Vector { paths: vec![], network: Some(net) };
        let back = decode(&encode(&doc).unwrap()).unwrap();
        let NodeKind::Text(t) = &back.get(NodeId(4)).unwrap().kind else { panic!() };
        assert_eq!(t.runs.iter().map(|r| (r.start, r.end)).collect::<Vec<_>>(), [(0, 5), (5, len)]);
        assert_eq!((t.lists[0].start, t.lists[0].end), (5, len));
        assert_eq!(t.content, "1. Grüße\n2. b");
        assert!(matches!(back.get(NodeId(3)).unwrap().kind, NodeKind::Vector { network: None, .. }));
    }

    #[test]
    fn saving_and_loading_with_stamps() {
        let dir = TempDir::new();
        let path = dir.join("a.vouydesign");
        let bytes = encode(&sample()).unwrap();
        assert!(matches!(load(&path), Err(FileError::Missing)));
        let first = save(&path, &bytes, None).unwrap();
        assert!(matches!(save(&path, &bytes, None), Err(FileError::Exists)));
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.stamp, first);
        assert_eq!(changed_on_disk(&path, &first), DiskState::Same);
        let mut doc = loaded.doc;
        doc.name = "Other".into();
        let second = save(&path, &encode(&doc).unwrap(), Some(&first)).unwrap();
        assert_ne!(second.digest, first.digest);
        assert_eq!(load(&path).unwrap().doc.name, "Other");
        assert!(matches!(save(&path, &bytes, Some(&first)), Err(FileError::ChangedOnDisk)));
        assert_eq!(load(&path).unwrap().doc.name, "Other");
        assert_eq!(dir.names(), ["a.vouydesign"]);
    }

    #[test]
    fn changes_by_others_are_noticed() {
        let dir = TempDir::new();
        let path = dir.join("a");
        let mine = save(&path, b"one", None).unwrap();
        let later = mine.mtime + Duration::from_secs(5);
        let write = |data: &[u8], time: SystemTime| {
            fs::write(&path, data).unwrap();
            File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
        };
        write(b"one", later);
        assert_eq!(changed_on_disk(&path, &mine), DiskState::Same, "touched only");
        write(b"two", later);
        assert_eq!(changed_on_disk(&path, &mine), DiskState::Changed);
        // Same size and same time: the cheap check cannot see it, a save must.
        write(b"two", mine.mtime);
        assert!(matches!(save(&path, b"new", Some(&mine)), Err(FileError::ChangedOnDisk)));
        assert_eq!(fs::read(&path).unwrap(), b"two");
        write(b"longer", mine.mtime);
        assert_eq!(changed_on_disk(&path, &mine), DiskState::Changed);
        assert!(matches!(save(&path, b"new", Some(&mine)), Err(FileError::ChangedOnDisk)));
        assert_eq!(dir.names(), ["a"]);
        fs::remove_file(&path).unwrap();
        assert_eq!(changed_on_disk(&path, &mine), DiskState::Missing);
        assert!(matches!(save(&path, b"new", Some(&mine)), Err(FileError::ChangedOnDisk)));
        assert!(!path.exists());
        fs::create_dir(&path).unwrap();
        assert_eq!(changed_on_disk(&path, &mine), DiskState::Changed);
        assert!(matches!(save_over(&path, b"new"), Err(FileError::NotAFile)));
        assert!(matches!(load(&path), Err(FileError::NotAFile)));
    }

    #[test]
    fn an_interrupted_save_leaves_the_file_and_does_not_block_the_next() {
        let dir = TempDir::new();
        let path = dir.join("a");
        let stamp = save(&path, b"good", None).unwrap();
        // Every name the next saves would pick is taken by a leftover.
        let (_, probe) = Temp::create(&path, false).unwrap();
        let name = probe.path.to_str().unwrap().to_owned();
        drop(probe);
        let (stem, n) = name.rsplit_once('-').unwrap();
        let next: u32 = n.parse().unwrap();
        for i in next..next + 200 {
            fs::write(format!("{stem}-{i}"), b"ha").unwrap();
        }
        assert_eq!(changed_on_disk(&path, &stamp), DiskState::Same);
        save(&path, b"better", Some(&stamp)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"better");
        let left = dir.names().into_iter().filter(|n| n.contains(".tmp-")).collect::<Vec<_>>();
        assert_eq!(left.len(), 200, "leftovers may be the only copy of something, so they stay");
        assert!(left.iter().all(|n| fs::read(dir.join(n)).unwrap() == b"ha"));
    }

    #[test]
    fn only_one_of_many_creates_a_file_and_readers_never_see_half() {
        let dir = TempDir::new();
        let path = dir.join("a");
        let won: usize = std::thread::scope(|s| {
            let all: Vec<_> = (0..8)
                .map(|i| {
                    let path = &path;
                    s.spawn(move || save(path, &[i; 5000], None).is_ok() as usize)
                })
                .collect();
            all.into_iter().map(|t| t.join().unwrap()).sum()
        });
        assert_eq!(won, 1);
        let writing = std::sync::atomic::AtomicBool::new(true);
        std::thread::scope(|s| {
            s.spawn(|| {
                let done = (0..40u8).try_for_each(|i| save_over(&path, &vec![i; 20_000 + usize::from(i)]).map(|_| ()));
                writing.store(false, Ordering::Relaxed);
                done.unwrap();
            });
            while writing.load(Ordering::Relaxed) {
                let now = fs::read(&path).unwrap();
                assert!(now.len() == 5000 || now.len() == 20_000 + usize::from(now[0]));
                assert!(now.iter().all(|b| *b == now[0]));
            }
        });
        assert_eq!(dir.names(), ["a"]);
    }

    #[test]
    fn a_program_that_reads_the_file_for_a_moment_does_not_stop_a_save() {
        let dir = TempDir::new();
        let path = dir.join("a");
        save(&path, b"old", None).unwrap();
        let reader = File::open(&path).unwrap();
        std::thread::scope(|s| {
            s.spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                drop(reader);
            });
            save_over(&path, b"new").unwrap();
        });
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(dir.names(), ["a"]);
    }

    #[test]
    fn claiming_a_name_works_without_hard_links() {
        let dir = TempDir::new();
        let target = dir.join("a");
        let temp = |data: &[u8]| {
            let (mut file, temp) = Temp::create(&target, false).unwrap();
            file.write_all(data).unwrap();
            temp
        };
        temp(b"one").reserve(&target).unwrap();
        assert!(matches!(temp(b"two").reserve(&target), Err(FileError::Exists)));
        assert!(matches!(temp(b"two").claim(&target), Err(FileError::Exists)));
        assert_eq!(fs::read(&target).unwrap(), b"one");
        assert_eq!(dir.names(), ["a"]);
        fs::remove_file(&target).unwrap();
        // Without a source both ways fail, and nothing may stay behind.
        let gone = temp(b"three");
        fs::remove_file(&gone.path).unwrap();
        assert!(matches!(gone.claim(&target), Err(FileError::Io { .. })));
        assert_eq!(dir.names(), [""; 0]);
    }

    #[test]
    fn odd_names_and_places() {
        let dir = TempDir::new();
        let long = dir.join(&"ü".repeat(127));
        write_atomic(&long, b"x", false).unwrap();
        write_atomic(&long, b"y", true).unwrap();
        assert!(matches!(write_atomic(&long, b"z", false), Err(FileError::Exists)));
        assert_eq!(fs::read(&long).unwrap(), b"y");
        let e = write_atomic(&dir.join("no/such/a"), b"x", true).unwrap_err();
        assert_eq!(e.to_string(), "The file could not be written: the folder does not exist.");
        assert!(write_atomic(Path::new("/"), b"x", true).is_err());
        assert!(write_atomic(&dir.join(".."), b"x", true).is_err());
        assert_eq!(dir.names().len(), 1);
    }

    #[test]
    fn a_huge_file_is_refused_unread() {
        let dir = TempDir::new();
        let path = dir.join("a");
        File::create(&path).unwrap().set_len(MAX_FILE_BYTES + 1).unwrap();
        assert!(matches!(load(&path), Err(FileError::TooLarge)));
        let mut doc = sample();
        doc.images.insert("big".into(), Arc::new(vec![0; (MAX_FILE_BYTES / 4 * 3) as usize]));
        layer(&mut doc).fills = vec![image("big")];
        assert!(matches!(encode(&doc), Err(FileError::TooLarge)));
        assert_eq!(FileError::TooLarge.to_string(), "Design files can be at most 256 MB.");
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_followed_and_permissions_kept() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
        let dir = TempDir::new();
        let mode = |p: &Path| fs::metadata(p).unwrap().mode() & 0o777;
        fs::create_dir(dir.join("real")).unwrap();
        let (target, link, chain) = (dir.join("real/t"), dir.join("link"), dir.join("chain"));
        symlink("real/t", &link).unwrap();
        symlink(&link, &chain).unwrap();
        let stamp = save(&chain, b"1", None).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"1");
        for bits in [0o600, 0o664, 0o755] {
            fs::set_permissions(&target, fs::Permissions::from_mode(bits)).unwrap();
            save(&link, b"1", Some(&stamp)).unwrap();
            assert_eq!(mode(&target), bits);
        }
        assert!(matches!(save(&link, b"2", None), Err(FileError::Exists)));
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink() && fs::symlink_metadata(&chain).unwrap().is_symlink());
        fs::set_permissions(&target, fs::Permissions::from_mode(0o444)).unwrap();
        assert!(matches!(save_over(&link, b"3"), Err(FileError::ReadOnly)));
        assert_eq!(fs::read(&target).unwrap(), b"1");
        assert_eq!(fs::read_dir(dir.join("real")).unwrap().count(), 1);
        symlink("ring", dir.join("ring")).unwrap();
        assert!(matches!(save_over(&dir.join("ring"), b"x"), Err(FileError::Io { .. })));
        assert!(load(&dir.join("ring")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn pipes_are_refused_without_waiting() {
        let dir = TempDir::new();
        let path = dir.join("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        assert!(matches!(load(&path), Err(FileError::NotAFile)));
        assert!(matches!(save_over(&path, b"x"), Err(FileError::NotAFile)));
    }

    /// Runs `f` on a thread without the file rights of root, which ignores permissions.
    #[cfg(target_os = "linux")]
    fn as_nobody(f: impl FnOnce() + Send) {
        unsafe extern "C" {
            safe fn setfsuid(uid: u32) -> i32;
            safe fn setfsgid(gid: u32) -> i32;
        }
        std::thread::scope(|s| {
            s.spawn(|| {
                setfsgid(65534);
                setfsuid(65534);
                f();
            })
            .join()
            .unwrap()
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_without_write_permission_keeps_its_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new();
        let path = dir.join("a");
        let stamp = save(&path, b"old", None).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
        fs::set_permissions(&dir.path, fs::Permissions::from_mode(0o555)).unwrap();
        as_nobody(|| {
            let e = save(&path, b"new", Some(&stamp)).unwrap_err();
            assert_eq!(e.to_string(), "The file could not be written: you do not have permission.");
            assert!(save_over(&path, b"new").is_err());
            assert!(write_atomic(&dir.join("b"), b"new", false).is_err());
        });
        fs::set_permissions(&dir.path, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(dir.names(), ["a"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_new_group_gets_no_extra_access() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = TempDir::new();
        let path = dir.join("a");
        save(&path, b"old", None).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o664)).unwrap();
        fs::set_permissions(&dir.path, fs::Permissions::from_mode(0o777)).unwrap();
        let before = fs::metadata(&path).unwrap();
        as_nobody(|| {
            save_over(&path, b"new").unwrap();
        });
        let after = fs::metadata(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(after.mode() & 0o777, if after.gid() == before.gid() { 0o664 } else { 0o644 });
    }

    #[test]
    fn edits_after_loading_work() {
        let mut e = crate::Editor::open(decode(&encode(&sample()).unwrap()).unwrap());
        let page = e.page();
        let id = e.doc.alloc_id();
        e.exec(Command::Insert { parent: page, index: 0, nodes: vec![Node::rectangle(id, Rect::new(0., 0., 5., 5.))] }).unwrap();
        e.undo().unwrap();
        assert_eq!(e.node(NodeId(3)).unwrap().size, Vec2::new(30.5, 40.1));
        decode(&encode(&e.doc).unwrap()).unwrap();
    }

    #[test]
    fn links_that_lead_nowhere_are_dropped_on_opening() {
        use vds_doc::{Action, Flow, Reaction, Trigger};
        let mut doc = sample();
        let frame = doc.get(doc.pages[0]).unwrap().children[0];
        let layer = doc.get(frame).unwrap().children[0];
        let go =
            |dest| Reaction { trigger: Trigger::OnClick, actions: vec![Action::Navigate { dest: NodeId(dest), preserve_scroll: false }], transition: None };
        let p = &mut doc.get_mut(layer).unwrap().prototype;
        p.reactions = vec![go(999), go(frame.0)];
        (p.fixed_children, p.sticky_children) = (vec![NodeId(999)], vec![frame]);
        let page = doc.pages[0];
        let flow = |start| Flow { name: "x".into(), page: NodeId(999), start, description: String::new() };
        doc.flows = vec![flow(frame), flow(frame), flow(layer), flow(NodeId(999))];
        let file = |doc: &Document| format!(r#"{{"type":"vouydesign","version":1,"document":{},"images":{{}}}}"#, doc.to_json().unwrap());
        let read = decode(file(&doc).as_bytes()).unwrap();
        let p = &read.get(layer).unwrap().prototype;
        assert_eq!(p.reactions, [go(frame.0)]);
        assert!(p.fixed_children.is_empty() && p.sticky_children.is_empty());
        assert_eq!(read.flows, [Flow { page, ..flow(frame) }]);

        doc.get_mut(layer).unwrap().prototype.reactions = vec![go(frame.0); 1001];
        assert!(validate(&doc).unwrap_err().contains("too many interactions"));
        let mut deep = go(frame.0);
        for _ in 0..40 {
            deep.actions = vec![Action::Conditional { branches: Vec::new(), otherwise: deep.actions }];
        }
        doc.get_mut(layer).unwrap().prototype.reactions = vec![deep];
        assert!(validate(&doc).is_err());
    }

    #[test]
    fn a_file_without_sticky_layers_opens() {
        let mut doc = sample();
        let frame = doc.get(doc.pages[0]).unwrap().children[0];
        doc.get_mut(frame).unwrap().prototype.overflow = vds_doc::Overflow::Vertical;
        let bytes = encode(&doc).unwrap();
        assert!(!text(&bytes).contains("sticky_children"));
        assert_eq!(decode(&bytes).unwrap().get(frame).unwrap().prototype.overflow, vds_doc::Overflow::Vertical);
    }
}
