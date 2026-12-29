//! The tools that agents use on design files, without a window and without state between calls.

mod arrows;
mod colors;
mod compare;
mod components;
mod copied;
mod diff;
pub(crate) mod effects;
mod export;
mod extra;
mod journal;
pub(crate) mod look;
mod motion;
mod operation;
pub(crate) mod path;
mod propose;
mod prototype;
mod read;
mod repeat;
mod replicate;
mod schema;
mod scope;
mod shapes;
mod site;
mod site_data;
mod system;
mod tokens;
mod variables;
mod write;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use vds_doc::{Document, NodeId, NodeKind};

pub use export::{Exporter, Format, MAX_SCALE, MIN_SCALE, What, render, render_noted};
pub(crate) use motion::page_color;
pub use operation::{Applied, OPERATIONS, Operation, Results, apply, apply_after};
pub(crate) use propose::folder_of;
pub(crate) use read::row;
pub use scope::Workspace;
pub(crate) use scope::plain as plain_path;
pub(crate) use scope::plain;

use crate::editor::{EditError, Editor};
use crate::figma;
use crate::file::{self, FileError, Stamp};
use crate::html_import;
use crate::paths;
use journal::{Gone, Journal};

const DESIGN: &[&str] = &[file::EXTENSION];
/// What export settings can ask for.
const EXPORTS: &[&str] = &["png", "jpg", "svg", "pdf"];
/// Formats of `design_export` for the variables of the file.
const VARIABLES: [&str; 2] = ["variables_css", "variables_json"];
const MAX_STEPS: usize = 200;
const MAX_ROWS: usize = 1000;
const MAX_INSPECT: usize = 100;
/// Layers listed after a change.
const MAX_SHOWN: usize = 100;
/// As base64 this stays below the 8 MiB that vo.uy takes for a picture.
const MAX_PREVIEW: usize = 6 * 1024 * 1024 - 1024;
const MAX_TEXT: usize = 1024 * 1024;

/// A message for the agent, in full sentences.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ToolError(pub String);

impl From<FileError> for ToolError {
    fn from(e: FileError) -> Self {
        Self(match e {
            FileError::ChangedOnDisk => {
                "The file was changed by another program in the meantime. Nothing was saved. Read it again and repeat the change.".into()
            }
            e => e.to_string(),
        })
    }
}

impl From<EditError> for ToolError {
    fn from(e: EditError) -> Self {
        let mut text = e.to_string();
        if let Some(first) = text.get(..1) {
            text.replace_range(..1, &first.to_uppercase());
        }
        if !text.ends_with(['.', '!', '?']) {
            text.push('.');
        }
        Self(text)
    }
}

/// What a tool answers.
#[derive(Clone, Debug)]
pub struct Reply {
    pub data: Value,
    /// A PNG picture.
    pub image: Option<Vec<u8>>,
}

impl From<Value> for Reply {
    fn from(data: Value) -> Self {
        Self { data, image: None }
    }
}

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
    pub read_only: bool,
}

/// The arguments that every tool takes, and those of its own.
fn arguments(own: Value, required: &[&str]) -> Value {
    let mut fields = Map::new();
    fields.insert(
        "file".into(),
        json!({"type": "string", "minLength": 1, "maxLength": 4096, "description": "Path of the .vouydesign file, absolute or relative to the first root"}),
    );
    fields.insert("proposal".into(), propose::field());
    if let Value::Object(own) = own {
        fields.extend(own);
    }
    let required: Vec<&str> = std::iter::once("file").chain(required.iter().copied()).collect();
    json!({"type": "object", "additionalProperties": false, "properties": fields, "required": required})
}

fn revision_field() -> Value {
    json!({"type": "string", "minLength": 8, "maxLength": 64, "description": "The revision that the last answer gave. The tool stops when the file is another one by now"})
}

fn with_revision(mut own: Value, required: &[&str]) -> Value {
    own["expect_revision"] = revision_field();
    arguments(own, required)
}

/// The actions of an operation that only read. Its tool has them, a batch does not.
fn reads(op: &str) -> &'static operation::Actions {
    match extra::of(op) {
        Some(extra) => extra.reads,
        None if matches!(op, "style" | "pages") => &[("list", &[], &[])],
        None => &[],
    }
}

/// The tool for one operation.
fn operation_schema(op: &str) -> Value {
    let mut own = operation::schema_of(op);
    if let Some(actions) = own["properties"]["action"]["enum"].as_array_mut() {
        actions.extend(reads(op).iter().map(|a| json!(a.0)));
    }
    let required: Vec<&str> = own["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    with_revision(own["properties"].clone(), &required)
}

fn page_field() -> Value {
    json!({"description": "Id or name of a page. The first page if left out", "anyOf": [{"type": "integer", "minimum": 1}, {"type": "string", "minLength": 1, "maxLength": 200}]})
}

/// All tools with their arguments.
pub fn list() -> Vec<Tool> {
    let id = json!({"type": "integer", "minimum": 1});
    let name = json!({"type": "string", "minLength": 1, "maxLength": 200});
    let tool = |name, description, schema| Tool { name, description, schema, read_only: false };
    let reader = |name, description, schema| Tool { name, description, schema, read_only: true };
    let mut all = vec![
        tool(
            "design_create",
            "Makes a new, empty design file with one page. Fails when the file exists.",
            arguments(json!({"name": name, "page": name, "background": look::color_schema()}), &[]),
        ),
        tool(
            "design_import",
            "Makes a new design file from a web page (.html with the CSS and pictures in its folder), a Figma .fig file, the JSON of Figma's REST API, or layers copied in Figma. The source is only read. \
             Fails when the new file exists, except that page adds copied layers to a file. The answer lists in notes what is missing or different.",
            copied::schema(),
        ),
        reader(
            "design_read",
            "Lists the pages of a design file and the layers of one page or below one layer: id, kind, name, place and size. \
             Layers come parents first and from back to front. Sizes are in page units, x and y are relative to the parent, y grows downwards.",
            with_revision(
                json!({
                    "page": page_field(),
                    "root": {"type": "integer", "minimum": 1, "description": "List only what is inside this layer"},
                    "kind": {"type": "string", "enum": read::KINDS, "description": "Only layers of this kind"},
                    "name": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Only layers with this in their name"},
                    "text": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Only text layers with this in their text"},
                    "depth": {"type": "integer", "minimum": 1, "maximum": file::MAX_DEPTH, "description": "How many levels to go down. All if left out"},
                    "offset": {"type": "integer", "minimum": 0, "maximum": file::MAX_LAYERS, "description": "Skip this many layers"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": MAX_ROWS, "description": "Layers per answer, 200 if left out"}
                }),
                &[],
            ),
        ),
        reader(
            "design_inspect",
            "Shows all properties of some layers, in the words that design_update takes.",
            with_revision(json!({"ids": {"type": "array", "minItems": 1, "maxItems": MAX_INSPECT, "items": id}}), &["ids"]),
        ),
        tool("design_add", "Adds one layer and returns its id. New layers go on top of the others.", operation_schema("add")),
        tool("design_update", "Changes properties of layers. Those that are left out stay as they are.", operation_schema("update")),
        tool("design_arrange", "Aligns, distributes, groups, orders, moves, copies and deletes layers, and sets up auto layout.", operation_schema("arrange")),
        tool("design_style", "Creates, applies and lists the shared styles of the file.", operation_schema("style")),
        tool("design_component", "Makes and lists components, variants, their properties and linked instances.", operation_schema("component")),
        tool(
            "design_variables",
            "Makes, changes and lists variables such as colors and sizes, with modes like light and dark, and lets properties of layers follow them. \
             design_export with the format variables_css or variables_json gives them as code.",
            operation_schema("variables"),
        ),
        tool(
            "design_prototype",
            "Links layers to frames, overlays and web pages, lets frames scroll, and sets starting points and the device. list shows all of it for a page.",
            operation_schema("prototype"),
        ),
        tool(
            "design_motion",
            "Animates layers: ready presets, keyframes with easing, staggered starts and the timeline of a page. \
             Look at the result with the action preview, which returns one picture with several moments.",
            operation_schema("motion"),
        ),
        tool("design_find", "Finds and replaces words in texts and layer names, and renames many layers at once.", operation_schema("find")),
        tool(
            "design_site",
            "Makes a website from frames: the address, title and versions of its pages, links, HTML elements, effects on scroll and hover, and what rows do on a phone. \
             Collections fill cards and pages with entries from a CSV file or a folder of Markdown files, and frames can be forms. \
             check lists what is missing. export writes the site into a folder as HTML, one style sheet, pictures and fonts.",
            operation_schema("site"),
        ),
        tool("design_guides", "Adds, moves, removes and lists guides and layout grids.", operation_schema("guides")),
        tool("design_pages", "Adds, renames, removes, moves, colors and lists pages.", operation_schema("pages")),
        tool(
            "design_batch",
            "Makes several changes at once: either all of them or, when one fails, none. Each step has an op and the fields of the tool with that name, \
             so {\"op\": \"add\", \"kind\": \"frame\", \"as\": \"card\"} is a design_add. Later steps can use \"$card\", or \"$1\" for the first step, in place of a layer id.",
            with_revision(
                json!({"steps": {"type": "array", "minItems": 1, "maxItems": MAX_STEPS, "items": {
                    "type": "object", "required": ["op"],
                    "properties": {
                        "op": {"type": "string", "enum": OPERATIONS},
                        "as": {"type": "string", "minLength": 1, "maxLength": 100, "description": "A name for the result, without the $"}
                    }
                }}}),
                &["steps"],
            ),
        ),
        tool(
            "design_undo",
            "Takes back the last change that a tool made, as long as nothing else changed the file since. Can be repeated.",
            with_revision(json!({}), &[]),
        ),
        tool(
            "design_export",
            "Exports a page or layers as a picture, PDF or code, or the variables of the file as code. Pictures and PDFs are written to a file. \
             SVG and code without a file are returned as text. \
             Use preview to look at a design.",
            with_revision(
                json!({
                    "page": page_field(),
                    "ids": {"type": "array", "minItems": 1, "maxItems": MAX_INSPECT, "items": id, "description": "Layers to export instead of a page"},
                    "format": {"type": "string", "enum": Format::NAMES.into_iter().chain(VARIABLES).collect::<Vec<_>>(), "description": "Taken from the file name if left out"},
                    "to": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "Path to write, ending in .svg, .png, .jpg or .pdf"},
                    "assets": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "For code: a folder for the pictures that the code has at /assets/. It is made if it does not exist"},
                    "scale": {"type": "number", "minimum": MIN_SCALE, "maximum": MAX_SCALE, "description": "Pixels per page unit for PNG, JPG and the preview, 1 if left out"},
                    "overwrite": {"type": "boolean", "description": "Replace a file that exists"},
                    "preview": {"type": "boolean", "description": "Also return a PNG picture, at most 2048 pixels wide and high"}
                }),
                &[],
            ),
        ),
        tool(
            "design_export_settings",
            "Says which files layers are exported to: format, size and suffix. list shows all of them.",
            operation_schema("export_settings"),
        ),
        tool(
            "design_repeat",
            "Makes a grid of copies of a layer, changes how many there are, and fills the texts of the copies with rows of data. \
             The grid is a frame with auto layout that wraps. fields lists the names that data can fill.",
            operation_schema("repeat"),
        ),
        tool(
            "design_colors",
            "Works out tints and shades and adds colors as variables. contrast checks texts against what is behind them, palette reads the colors of a picture.",
            operation_schema("colors"),
        ),
        tool("design_arrows", "Joins layers with arrows that stay attached, for flows and diagrams, and changes and lists them.", operation_schema("arrows")),
        tool(
            "design_export_all",
            "Writes every file that the export settings of the layers ask for into a folder. Writes nothing when one of them exists, unless overwrite is true.",
            with_revision(
                json!({
                    "to": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "The folder. It is made if it does not exist"},
                    "page": {"description": "Only this page, by id or name. All pages if left out", "anyOf": page_field()["anyOf"]},
                    "ids": {"type": "array", "minItems": 1, "maxItems": MAX_INSPECT, "items": id, "description": "Only the settings of these layers"},
                    "overwrite": {"type": "boolean", "description": "Replace files that exist"}
                }),
                &["to"],
            ),
        ),
    ];
    all.iter_mut().take(2).for_each(|making| propose::without_field(&mut making.schema));
    all.push(diff::tool());
    all.extend(write::tools());
    all.push(replicate::tool());
    all.push(system::tool());
    all.push(compare::tool());
    all.extend(tokens::tools());
    all.push(propose::tool());
    all
}

/// A design that is open in a window. Tools work on what the window has, and their changes go there.
pub trait Live: Send + Sync {
    /// The design with this path as it is now, and a number for that state. `None` when no window has it.
    fn open(&self, path: &Path) -> Option<(Document, u64)>;
    /// Puts the difference between `base` and `doc` into the window. Returns the number of the new state.
    fn save(&self, path: &Path, base: &Document, doc: &Document) -> Result<u64, ToolError>;
    /// Takes back the last change that came through this link.
    fn undo(&self, path: &Path) -> Result<u64, ToolError>;
    /// Whether a file that no window shows may be changed.
    fn may_change(&self, path: &Path) -> bool;
}

/// The tools for one workspace.
pub struct Tools {
    space: Workspace,
    journal: Journal,
    /// The data folder of the app.
    state: PathBuf,
    within: Option<propose::Within>,
    live: Option<std::sync::Arc<dyn Live>>,
}

struct Open {
    path: PathBuf,
    bytes: Vec<u8>,
    stamp: Stamp,
    doc: Document,
    /// What the window had, when the design is open in one.
    shown: Option<Document>,
}

/// Stands for a state of an open window, which has no file.
fn shown_stamp(state: u64) -> Stamp {
    use sha2::{Digest, Sha256};
    Stamp { len: 0, mtime: std::time::SystemTime::UNIX_EPOCH, digest: Sha256::digest(state.to_le_bytes()).into() }
}

fn revision(stamp: &Stamp) -> String {
    journal::hex(&stamp.digest[..8])
}

impl Tools {
    pub fn new(space: Workspace) -> Self {
        Self::with_journal(space, paths::data_dir().join("tools-undo"))
    }

    /// Keeps the states for `design_undo` in `dir`, which lies in the data folder of the app.
    pub fn with_journal(space: Workspace, dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let state = dir.parent().unwrap_or(&dir).to_path_buf();
        Self { space, journal: Journal::new(dir), state, within: None, live: None }
    }

    /// Works on the open windows of the app where they show the file.
    pub fn with_live(mut self, live: std::sync::Arc<dyn Live>) -> Self {
        self.live = Some(live);
        self
    }

    /// Runs the tool `name`, or returns `None` when there is no such tool.
    pub fn call(&self, name: &str, args: &Value) -> Option<Result<Reply, ToolError>> {
        let tool = list().into_iter().find(|t| t.name == name)?;
        Some(schema::check(args, &tool.schema, "").and_then(|()| self.run(name, args)))
    }

    fn run(&self, name: &str, args: &Value) -> Result<Reply, ToolError> {
        if self.live.is_some() && (args.get("proposal").is_some() || name == "design_propose") {
            return Err(ToolError("Work on the design itself. The person sees each change at once and can undo it.".into()));
        }
        if self.live.is_some() && args["overwrite"] == true {
            return Err(ToolError("Files that exist are not replaced here. Choose another name.".into()));
        }
        if args.get("proposal").is_some() {
            return propose::inside(self, name, args);
        }
        if let Some(reply) = write::run(self, name, args) {
            return reply;
        }
        if let Some(reply) = tokens::run(self, name, args) {
            return reply;
        }
        match name {
            "design_create" => self.create(args),
            "design_import" => self.import(args),
            "design_propose" => propose::run(self, args),
            "design_undo" => self.undo(args),
            "design_replicate" => replicate::run(self, args),
            "design_system" => system::run(self, args),
            "design_diff" => diff::run(self, args),
            "design_read" => self.read(args),
            "design_inspect" => self.inspect(args),
            "design_export" => self.export(args),
            "design_export_all" => self.export_all(args),
            "design_batch" => self.batch(args),
            "design_compare" => compare::run(self, args),
            "design_motion" if args["action"] == "preview" || args["action"] == "export" => self.film(args),
            "design_site" if args["action"] == "export" => self.export_site(args),
            _ => {
                let op = name.trim_start_matches("design_");
                if reads(op).iter().any(|a| args["action"] == a.0) { self.look(op, args) } else { self.change(op, args) }
            }
        }
    }

    fn open(&self, args: &Value) -> Result<Open, ToolError> {
        let given = args["file"].as_str().unwrap_or_default();
        let place = self.space.place(given, DESIGN)?;
        if let Some((doc, state)) = self.live.as_ref().and_then(|l| l.open(&place)) {
            let stamp = shown_stamp(state);
            // Changes by others are merged, so only numbers from a list have to fit exactly.
            if args.get("numbers").is_some()
                && args["expect_revision"].as_str().is_some_and(|r| !journal::hex(&stamp.digest).starts_with(&r.to_ascii_lowercase()))
            {
                return Err(ToolError("The design has changed since that list. Make the list again.".into()));
            }
            return Ok(Open { path: place, bytes: Vec::new(), stamp, shown: Some(doc.clone()), doc });
        }
        let path = self.within.as_ref().map_or(place, |w| w.copy());
        let (bytes, stamp) = file::read(&path).map_err(|e| match e {
            FileError::Missing => ToolError(format!("{given} does not exist. design_create makes a new file.")),
            e => e.into(),
        })?;
        if let Some(expected) = args["expect_revision"].as_str()
            && !journal::hex(&stamp.digest).starts_with(&expected.to_ascii_lowercase())
        {
            return Err(ToolError(format!("The file has changed: its revision is {} and not {expected}. Read it again before changing it.", revision(&stamp))));
        }
        let mut doc = file::decode(&bytes)?;
        if let Some(within) = &self.within {
            within.set_ids(&mut doc);
        }
        Ok(Open { path, bytes, stamp, doc, shown: None })
    }

    fn create(&self, args: &Value) -> Result<Reply, ToolError> {
        let given = args["file"].as_str().unwrap_or_default();
        let path = self.space.place(given, DESIGN)?;
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut e = Editor::blank(args["name"].as_str().unwrap_or(&stem));
        let page = e.page();
        if let Some(name) = args["page"].as_str() {
            e.rename(page, name)?;
        }
        if let Some(color) = args["background"].as_str() {
            e.set_page_background(page, look::color(color, "background")?)?;
        }
        self.save_new(given, path, &e.doc).map(Reply::from)
    }

    fn import(&self, args: &Value) -> Result<Reply, ToolError> {
        if let Some(html) = copied::html(&self.space, args)? {
            return self.import_copied(args, &html);
        }
        let given = args["file"].as_str().unwrap_or_default();
        let path = self.space.place(given, DESIGN)?;
        if path.exists() {
            return Err(ToolError(format!("{given} already exists.")));
        }
        let source = args["source"].as_str().unwrap_or_default();
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let made = if html_import::is_html(Path::new(source)) {
            let page = self.space.place(source, &html_import::EXTENSIONS)?;
            let width = args["width"].as_f64().map_or(html_import::WIDTH, |w| w as f32);
            let mut made = html_import::load(&page, width).map_err(|e| ToolError(format!("{source}: {e}")))?;
            made.doc.name = name;
            made
        } else {
            let bytes = self.space.read(source, &figma::EXTENSIONS, file::MAX_FILE_BYTES as usize)?;
            figma::import(&bytes, &name).map_err(|e| ToolError(format!("{source}: {e}")))?
        };
        self.save_imported(given, path, made)
    }

    fn save_imported(&self, given: &str, path: PathBuf, made: figma::Imported) -> Result<Reply, ToolError> {
        let mut out = self.save_new(given, path, &made.doc)?;
        if !made.notes.is_empty() {
            out["notes"] = json!(made.notes);
        }
        if !made.missing_fonts.is_empty() {
            out["warnings"] = made.missing_fonts.iter().map(|f| no_font(f)).collect();
        }
        Ok(out.into())
    }

    fn save_new(&self, given: &str, path: PathBuf, doc: &Document) -> Result<Value, ToolError> {
        let bytes = file::encode(doc)?;
        scope::make_folder(&path)?;
        let stamp = file::save(&path, &bytes, None).map_err(|e| match e {
            FileError::Exists | FileError::ChangedOnDisk => ToolError(format!("{given} already exists.")),
            e => e.into(),
        })?;
        Ok(json!({"revision": revision(&stamp), "path": scope::plain(&path), "name": doc.name, "pages": read::pages(doc)}))
    }

    fn may_change(&self, open: &Open) -> Result<(), ToolError> {
        match &self.live {
            Some(live) if open.shown.is_none() && !live.may_change(&open.path) => {
                Err(ToolError("Only the design of this chat and files made in it can be changed. This one can be read.".into()))
            }
            _ => Ok(()),
        }
    }

    /// Saves the document in place of the one that was opened.
    fn save(&self, open: &Open, doc: &Document) -> Result<(Stamp, bool), ToolError> {
        self.within.as_ref().map_or(Ok(()), |w| w.may_write())?;
        self.may_change(open)?;
        if let (Some(live), Some(shown)) = (&self.live, &open.shown) {
            file::validate(doc).map_err(|e| ToolError(format!("This cannot be saved. {e}")))?;
            return Ok((shown_stamp(live.save(&open.path, shown, doc)?), true));
        }
        let bytes = file::encode(doc)?;
        let entry = self.journal.record(&open.path, &open.bytes, &bytes).ok();
        match file::save(&open.path, &bytes, Some(&open.stamp)) {
            Ok(stamp) => Ok((stamp, entry.is_some())),
            Err(e) => {
                if let Some(entry) = entry {
                    let _ = fs::remove_file(entry);
                }
                Err(e.into())
            }
        }
    }

    fn finish(&self, open: &Open, e: &Editor, changed: bool, touched: &[NodeId], more: Value) -> Result<Reply, ToolError> {
        let mut out = more;
        out["changed"] = json!(changed);
        out["revision"] = json!(revision(&open.stamp));
        if changed {
            let (stamp, undo) = self.save(open, &e.doc)?;
            out["revision"] = json!(revision(&stamp));
            if !undo {
                out["undo"] = json!(false);
            }
        }
        let mut ids: Vec<NodeId> = Vec::new();
        for id in touched {
            if !ids.contains(id) && e.doc.get(*id).is_some_and(|n| !matches!(n.kind, NodeKind::Page { .. })) {
                ids.push(*id);
            }
        }
        if !ids.is_empty() {
            out["layers"] = ids.iter().take(MAX_SHOWN).filter_map(|id| read::row(e, *id)).map(Value::Object).collect();
        }
        if ids.len() > MAX_SHOWN {
            out["layers_left_out"] = json!(ids.len() - MAX_SHOWN);
        }
        add_notes(&mut out, missing_fonts(&e.doc, &ids));
        Ok(out.into())
    }

    fn change(&self, op: &str, args: &Value) -> Result<Reply, ToolError> {
        let mut own = args.clone();
        if let Some(fields) = own.as_object_mut() {
            fields.remove("file");
            fields.remove("expect_revision");
        }
        let mut open = self.open(args)?;
        let operation = Operation::parse(op, &own, &self.space)?;
        let mut e = Editor::open(std::mem::take(&mut open.doc));
        let before = e.state();
        let done = apply(&mut e, &operation)?;
        let mut more = json!({"ids": done.ids.iter().map(|i| i.0).collect::<Vec<_>>()});
        describe(&done, &mut more);
        if op == "pages" {
            more["pages"] = read::pages(&e.doc);
        }
        let changed = e.state() != before;
        self.finish(&open, &e, changed, &done.ids, more)
    }

    fn batch(&self, args: &Value) -> Result<Reply, ToolError> {
        let mut open = self.open(args)?;
        let steps = args["steps"].as_array().map(Vec::as_slice).unwrap_or_default();
        let mut e = Editor::open(std::mem::take(&mut open.doc));
        let before = e.state();
        let mut shown = Vec::new();
        let mut touched = Vec::new();
        e.one_step(|e| {
            let mut results = Results::new();
            for (i, step) in steps.iter().enumerate() {
                let number = (i + 1).to_string();
                let failed = |why: ToolError| EditError::invalid(format!("Step {number}: {why} Nothing was changed."));
                let mut own = step.clone();
                let mut take = |key: &str| own.as_object_mut().and_then(|f| f.remove(key)).and_then(|v| v.as_str().map(String::from));
                let (op, name) = (take("op").unwrap_or_default(), take("as"));
                if let Some(name) = &name
                    && (name.starts_with('$') || name.bytes().all(|b| b.is_ascii_digit()) || results.contains_key(name))
                {
                    return Err(failed(ToolError(format!("\"{name}\" cannot be the name of a result. Use a new name with letters and without \"$\"."))));
                }
                let operation = Operation::parse(&op, &own, &self.space).map_err(failed)?;
                let done = apply_after(e, &operation, &results).map_err(|e| failed(e.into()))?;
                let mut row = json!({"step": i + 1, "ids": done.ids.iter().map(|i| i.0).collect::<Vec<_>>()});
                if let Some(name) = &name {
                    row["as"] = json!(name);
                }
                describe(&done, &mut row);
                shown.push(row);
                touched.extend(done.ids.iter().copied());
                results.extend(name.into_iter().map(|n| (n, done.clone())));
                results.insert(number, done);
            }
            Ok(())
        })?;
        let changed = e.state() != before;
        self.finish(&open, &e, changed, &touched, json!({"results": shown}))
    }

    fn undo(&self, args: &Value) -> Result<Reply, ToolError> {
        self.within.as_ref().map_or(Ok(()), |w| w.may_write())?;
        let open = self.open(args)?;
        if let (Some(live), Some(_)) = (&self.live, &open.shown) {
            let state = live.undo(&open.path)?;
            let (doc, _) = live.open(&open.path).ok_or_else(|| ToolError("The design was closed.".into()))?;
            return Ok(json!({"revision": revision(&shown_stamp(state)), "undone": true, "pages": read::pages(&doc)}).into());
        }
        self.may_change(&open)?;
        let (entry, bytes) = self.journal.before(&open.path, &open.stamp.digest).map_err(|gone| {
            ToolError(match gone {
                Gone::Empty => "There is no change to take back.".into(),
                Gone::ChangedSince => "The file was changed by something else after the last tool, so that change cannot be taken back.".into(),
            })
        })?;
        let doc = file::decode(&bytes)?;
        let stamp = file::save(&open.path, &bytes, Some(&open.stamp))?;
        let _ = fs::remove_file(entry);
        Ok(json!({"revision": revision(&stamp), "undone": true, "pages": read::pages(&doc)}).into())
    }

    fn read(&self, args: &Value) -> Result<Reply, ToolError> {
        let mut open = self.open(args)?;
        let number = |key: &str, default: usize| args[key].as_u64().map_or(default, |n| n as usize);
        let lower = |key: &str| args[key].as_str().map(str::to_lowercase);
        let e = Editor::open(std::mem::take(&mut open.doc));
        let root = match args["root"].as_u64() {
            Some(id) if args.get("page").is_none() => e.node(NodeId(id))?.id,
            Some(_) => return Err(ToolError("Give either \"page\" or \"root\".".into())),
            None => page(&e.doc, &args["page"])?,
        };
        let filter = read::Filter { kind: lower("kind"), name: lower("name"), text: lower("text"), depth: number("depth", file::MAX_DEPTH) };
        let found = read::outline(&e.doc, root, &filter);
        let (offset, limit) = (number("offset", 0), number("limit", 200));
        let rows: Vec<Value> = found
            .iter()
            .skip(offset)
            .take(limit)
            .filter_map(|(id, depth)| {
                let mut row = read::row(&e, *id)?;
                row.insert("depth".into(), json!(depth));
                Some(Value::Object(row))
            })
            .collect();
        let mut out = json!({
            "revision": revision(&open.stamp), "name": e.doc.name, "pages": read::pages(&e.doc), "root": root.0, "total": found.len(), "layers": rows
        });
        if offset + limit < found.len() {
            out["next_offset"] = json!(offset + limit);
        }
        propose::add_window(self, args, &mut out);
        add_notes(&mut out, missing_fonts(&e.doc, &found.iter().map(|(id, _)| *id).collect::<Vec<_>>()));
        Ok(out.into())
    }

    fn inspect(&self, args: &Value) -> Result<Reply, ToolError> {
        let mut open = self.open(args)?;
        let e = Editor::open(std::mem::take(&mut open.doc));
        let layers = ids(args).into_iter().map(|id| read::details(&e, id)).collect::<Result<Vec<_>, _>>()?;
        Ok(json!({"revision": revision(&open.stamp), "layers": layers}).into())
    }

    /// An action that changes nothing.
    fn look(&self, op: &str, args: &Value) -> Result<Reply, ToolError> {
        let fields = args.as_object().ok_or_else(|| ToolError("The arguments must be an object.".into()))?;
        operation::check_action("action", reads(op), fields, &|k| matches!(k, "file" | "expect_revision"))?;
        let mut open = self.open(args)?;
        let e = Editor::open(std::mem::take(&mut open.doc));
        let revision = revision(&open.stamp);
        if let Some(extra) = extra::of(op) {
            let mut out = (extra.look)(&e, args)?;
            out["revision"] = json!(revision);
            return Ok(out.into());
        }
        if op == "pages" {
            return Ok(json!({"revision": revision, "pages": read::pages(&e.doc)}).into());
        }
        let styles: Vec<Value> =
            e.styles().iter().map(|s| json!({"style": s.key, "name": s.name, "property": format!("{:?}", s.property).to_lowercase()})).collect();
        Ok(json!({"revision": revision, "styles": styles}).into())
    }

    /// Pictures of an animation, for the answer or as a file.
    fn film(&self, args: &Value) -> Result<Reply, ToolError> {
        let fields = args.as_object().ok_or_else(|| ToolError("The arguments must be an object.".into()))?;
        operation::check_action("action", reads("motion"), fields, &|k| matches!(k, "file" | "expect_revision"))?;
        let mut open = self.open(args)?;
        let doc = std::mem::take(&mut open.doc);
        if args["action"] == "preview" {
            let (mut out, png) = motion::preview(&doc, args)?;
            out["revision"] = json!(revision(&open.stamp));
            return Ok(Reply { data: out, image: Some(png) });
        }
        let to = args["to"].as_str().unwrap_or_default();
        self.space.place(to, &["gif", "svg", "mp4", "webm"])?;
        if let Some(kind) = crate::video::Kind::of(to.as_ref()) {
            let mut out = motion::video(&doc, args, kind, &self.space)?;
            out["revision"] = json!(revision(&open.stamp));
            return Ok(out.into());
        }
        if args.get("transparent").is_some() {
            return Err(ToolError("\"transparent\" is for a .webm file.".into()));
        }
        let svg = Path::new(to).extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        let endings: &[&str] = if svg { &["svg"] } else { &["gif"] };
        let (bytes, mut out) = motion::export(&doc, args, svg)?;
        self.space.write(to, endings, &bytes, args["overwrite"] == true)?;
        out["path"] = json!(scope::plain(&self.space.place(to, endings)?));
        out["bytes"] = json!(bytes.len());
        out["revision"] = json!(revision(&open.stamp));
        Ok(out.into())
    }

    fn export_site(&self, args: &Value) -> Result<Reply, ToolError> {
        let fields = args.as_object().ok_or_else(|| ToolError("The arguments must be an object.".into()))?;
        operation::check_action("action", reads("site"), fields, &|k| matches!(k, "file" | "expect_revision"))?;
        let mut open = self.open(args)?;
        let mut out = site::export(&Editor::open(std::mem::take(&mut open.doc)), args, &self.space)?;
        out["revision"] = json!(revision(&open.stamp));
        Ok(out.into())
    }

    fn export_all(&self, args: &Value) -> Result<Reply, ToolError> {
        let mut open = self.open(args)?;
        let doc = std::mem::take(&mut open.doc);
        let only = match (args.get("ids"), args.get("page")) {
            (Some(_), Some(_)) => return Err(ToolError("Give either \"page\" or \"ids\".".into())),
            (_, Some(name)) => Some(page(&doc, name)?),
            _ => None,
        };
        let e = Editor::open(doc.clone());
        let jobs = if args.get("ids").is_some() {
            let ids = ids(args);
            ids.iter().try_for_each(|id| e.node(*id).map(|_| ()))?;
            e.export_jobs_of(&ids)
        } else {
            e.export_jobs(only)
        };
        if jobs.is_empty() {
            return Err(ToolError("None of these layers has export settings. design_export_settings adds them.".into()));
        }
        let folder = args["to"].as_str().unwrap_or_default().trim_end_matches('/');
        let overwrite = args["overwrite"] == true;
        let mut places = Vec::new();
        for job in &jobs {
            let path = format!("{folder}/{}", job.file);
            let place = self.space.place(&path, EXPORTS)?;
            if place.exists() && !overwrite {
                return Err(ToolError(format!("{path} already exists. Nothing was written. Set overwrite to true to replace it.")));
            }
            places.push((path, place));
        }
        let mut notes = missing_fonts(&doc, &below(&doc, jobs.iter().map(|j| j.node).collect()));
        let mut exporter = Exporter::new(doc);
        let (mut files, mut failed) = (Vec::new(), Vec::new());
        for (job, (path, place)) in jobs.iter().zip(places) {
            let made = exporter.render(job.node, &job.preset).and_then(|bytes| {
                self.space.write(&path, EXPORTS, &bytes, overwrite)?;
                Ok(bytes.len())
            });
            match made {
                Ok(bytes) => files.push(json!({"id": job.node.0, "path": scope::plain(&place), "bytes": bytes})),
                Err(e) => failed.push(json!({"id": job.node.0, "file": job.file, "why": e.0})),
            }
        }
        notes.append(&mut exporter.notes);
        let mut out = json!({"revision": revision(&open.stamp), "files": files});
        if !failed.is_empty() {
            out["failed"] = json!(failed);
        }
        add_notes(&mut out, notes);
        Ok(out.into())
    }

    fn export_variables(&self, args: &Value) -> Result<Reply, ToolError> {
        if let Some(field) = ["page", "ids", "to", "assets", "scale", "overwrite", "preview"].iter().find(|f| args.get(**f).is_some()) {
            return Err(ToolError(format!("\"{field}\" has no meaning for variables. They are returned as text.")));
        }
        let mut open = self.open(args)?;
        let e = Editor::open(std::mem::take(&mut open.doc));
        if e.doc.variables.is_empty() {
            return Err(ToolError("The file has no variables. design_variables adds them.".into()));
        }
        let text = if args["format"] == VARIABLES[1] { e.tokens_json() } else { e.tokens_css() };
        if text.len() > MAX_TEXT {
            return Err(ToolError("The text is larger than 1 MB.".into()));
        }
        Ok(json!({"revision": revision(&open.stamp), "bytes": text.len(), "text": text}).into())
    }

    /// Writes the pictures that code refers to. Nothing is written when one of the names stands for another file.
    fn write_assets(&self, doc: &Document, layers: &[NodeId], folder: &str, overwrite: bool) -> Result<Vec<String>, ToolError> {
        let files = crate::ops::code_assets(doc, layers);
        let mut places = Vec::new();
        for (name, bytes) in &files {
            let path = format!("{folder}/{name}");
            let place = self.space.place(&path, EXPORTS)?;
            let same =
                place.exists() && std::fs::metadata(&place).is_ok_and(|m| m.len() == bytes.len() as u64) && std::fs::read(&place).is_ok_and(|b| b == *bytes);
            if place.exists() && !overwrite && !same {
                return Err(ToolError(format!("{path} already exists. Nothing was written. Set overwrite to true to replace it.")));
            }
            places.push((path, place, same));
        }
        for ((_, bytes), (path, _, _)) in files.iter().zip(&places).filter(|(_, (.., same))| !same) {
            self.space.write(path, EXPORTS, bytes, overwrite)?;
        }
        Ok(places.iter().map(|(_, place, _)| scope::plain(place).display().to_string()).collect())
    }

    fn export(&self, args: &Value) -> Result<Reply, ToolError> {
        if args["format"].as_str().is_some_and(|f| VARIABLES.contains(&f)) {
            return self.export_variables(args);
        }
        let to = args["to"].as_str();
        let preview = args["preview"] == true;
        let named = to.and_then(|t| std::path::Path::new(t).extension()).and_then(|x| Format::named(&x.to_string_lossy()));
        let format = match args["format"].as_str() {
            Some(name) => Format::named(name),
            None => named,
        };
        let format = match (format, to) {
            (Some(format), Some(_)) if format.extensions().is_empty() => {
                return Err(ToolError("Code is returned as text and not written to a file. Leave out \"to\".".into()));
            }
            (Some(format), None) if !format.is_text() && !preview => return Err(ToolError("Give a path in \"to\", or set preview to true.".into())),
            (None, None) if !preview => return Err(ToolError("Give a path in \"to\" or a format, or set preview to true.".into())),
            (None, Some(path)) => return Err(ToolError(format!("{path} must end in .svg, .png, .jpg or .pdf."))),
            (format, _) => format,
        };
        let folder = args["assets"].as_str().map(|f| f.trim_end_matches('/'));
        if folder.is_some() && !matches!(format, Some(Format::Code(_))) {
            return Err(ToolError("\"assets\" is for code: css, html, tailwind, react or react_tailwind.".into()));
        }
        if let (Some(format), Some(to)) = (format, to) {
            self.space.place(to, format.extensions())?;
        }
        let mut open = self.open(args)?;
        let doc = std::mem::take(&mut open.doc);
        let what = match args.get("ids") {
            Some(_) if args.get("page").is_some() => return Err(ToolError("Give either \"page\" or \"ids\".".into())),
            Some(_) => What::Layers(ids(args)),
            None => What::Page(page(&doc, &args["page"])?),
        };
        let scale = args["scale"].as_f64().unwrap_or(1.) as f32;
        let roots = match &what {
            What::Page(id) => vec![*id],
            What::Layers(ids) => ids.clone(),
        };
        let mut out = json!({"revision": revision(&open.stamp)});
        add_notes(&mut out, missing_fonts(&doc, &below(&doc, roots)));
        if let Some(folder) = folder {
            let layers = match &what {
                What::Page(id) => {
                    doc.get(*id).map(|p| p.children.iter().copied().filter(|c| doc.get(*c).is_some_and(|n| n.visible)).collect()).unwrap_or_default()
                }
                What::Layers(ids) => {
                    ids.iter().try_for_each(|id| if doc.get(*id).is_some() { Ok(()) } else { Err(ToolError(format!("There is no layer {}.", id.0))) })?;
                    ids.clone()
                }
            };
            out["assets"] = json!(self.write_assets(&doc, &layers, folder, args["overwrite"] == true)?);
        }
        let image = if preview { Some(export::preview(doc.clone(), &what, scale, MAX_PREVIEW)?) } else { None };
        if let Some(format) = format.filter(|f| to.is_some() || f.is_text()) {
            if matches!(format, Format::Code(crate::ops::Code::ReactKit | crate::ops::Code::TailwindKit)) {
                out["tokens_css"] = json!(crate::ops::tokens_css(&doc));
            }
            let (bytes, notes) = render_noted(doc, &what, format, scale)?;
            add_notes(&mut out, notes);
            out["bytes"] = json!(bytes.len());
            if let Some(to) = to {
                self.space.write(to, format.extensions(), &bytes, args["overwrite"] == true)?;
                out["path"] = json!(scope::plain(&self.space.place(to, format.extensions())?));
            } else if bytes.len() > MAX_TEXT {
                return Err(ToolError("The text is larger than 1 MB. Export fewer layers, or write an SVG to a file with \"to\".".into()));
            } else {
                out["text"] = json!(String::from_utf8_lossy(&bytes));
            }
        }
        Ok(Reply { data: out, image })
    }
}

fn describe(done: &Applied, out: &mut Value) {
    if let Some((what, key)) = &done.key {
        out[*what] = json!(key);
    }
    if let Some((what, count)) = done.count {
        out[what] = json!(count);
    }
    add_notes(out, done.notes.clone());
}

fn ids(args: &Value) -> Vec<NodeId> {
    let mut out = Vec::new();
    for id in args["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(NodeId) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// The page with this id or name, or the first one.
pub fn page(doc: &Document, wanted: &Value) -> Result<NodeId, ToolError> {
    match wanted {
        Value::String(name) => Ok(read::page_named(doc, name)?),
        Value::Number(id) => {
            let id = NodeId(id.as_u64().unwrap_or_default());
            if doc.pages.contains(&id) { Ok(id) } else { Err(ToolError(format!("There is no page {}.", id.0))) }
        }
        _ => doc.pages.first().copied().ok_or_else(|| ToolError("The file has no pages.".into())),
    }
}

fn add_notes(out: &mut Value, notes: Vec<String>) {
    if notes.is_empty() {
        return;
    }
    match out["notes"].as_array_mut() {
        Some(there) => there.extend(notes.into_iter().map(Value::String)),
        None => out["notes"] = json!(notes),
    }
}

/// The layers and everything inside them.
fn below(doc: &Document, mut open: Vec<NodeId>) -> Vec<NodeId> {
    let mut out = Vec::new();
    while let Some(id) = open.pop() {
        if let Some(n) = doc.get(id) {
            open.extend(&n.children);
            out.push(id);
        }
    }
    out
}

/// Texts in a font that is not there are drawn in another one, which an agent cannot see in the file.
fn missing_fonts(doc: &Document, ids: &[NodeId]) -> Vec<String> {
    let missing = figma::missing_families(ids.iter().filter_map(|id| doc.get(*id)));
    missing.iter().map(|f| no_font(f)).collect()
}

pub(crate) fn no_font(family: &str) -> String {
    format!("The font \"{family}\" is not installed here, so another one is drawn in its place.")
}
