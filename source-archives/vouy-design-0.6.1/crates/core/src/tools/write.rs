//! Whole designs as markup: `design_write` and `design_markup`.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use vds_doc::{NodeId, NodeKind};

use super::export::{self, What};
use super::{MAX_PREVIEW, Open, Reply, Tool, ToolError, Tools, add_notes, below, missing_fonts, page, page_field, revision, with_revision};
use crate::blocks;
use crate::editor::Editor;
use crate::markup::print::{self, Options};
use crate::markup::{MAX_DEPTH, MAX_SOURCE};
use crate::ops::{IMAGE_FILES, MAX_IMAGE_BYTES, MAX_SVG_BYTES, Write, Written, markup_files};
use crate::review::{Finding, Kind, MAX_FINDINGS};

/// The longest side of a picture that comes back with a change.
const LOOK: f32 = 1000.;
const LONG: usize = 60_000;

pub fn tools() -> Vec<Tool> {
    let id = json!({"type": "integer", "minimum": 1});
    let tool = |name, description, schema, read_only| Tool { name, description, schema, read_only };
    vec![
        tool(
            "design_guide",
            "The whole way of working on one page: the markup with an example, and which tool does what. Read this first.",
            json!({"type": "object", "additionalProperties": false, "properties": {}}),
            true,
        ),
        tool(
            "design_write",
            "Makes or changes whole screens from markup in one step, like <col name=\"Home\" w=390 h=844 p=24 gap=16><text size=28 weight=700>Hello</text>\
             <button w=fill>Start</button></col>. Without other fields the layers are new, on the page or in parent. replace puts the markup in place of one layer: \
             layers with their id from design_markup keep it, the others are made or go away. With patch only the attributes that are written change. design_guide has all of it.",
            with_revision(
                json!({
                    "markup": {"type": "string", "minLength": 1, "maxLength": MAX_SOURCE, "description": "One or more tags"},
                    "page": page_field(),
                    "parent": {"type": "integer", "minimum": 1, "description": "The layer that gets the new layers"},
                    "index": {"type": "integer", "minimum": 0, "maximum": 100_000, "description": "Place in the parent, 0 is the first. At the end if left out"},
                    "replace": {"type": "integer", "minimum": 1, "description": "The layer that the markup describes as a whole"},
                    "patch": {"type": "boolean", "description": "Change only what is written, in layers with an id"},
                    "preview": {"type": "boolean", "description": "Also return a small picture of the result"}
                }),
                &["markup"],
            ),
            false,
        ),
        tool(
            "design_markup",
            "Shows a layer or a page as the markup that design_write takes, with ids. What is not shown has its default.",
            with_revision(
                json!({
                    "id": id,
                    "page": page_field(),
                    "depth": {"type": "integer", "minimum": 1, "maximum": MAX_DEPTH, "description": "How many levels to go down. All if left out"},
                    "ids": {"type": "boolean", "description": "false leaves the ids out, to make a copy"}
                }),
                &[],
            ),
            true,
        ),
        tool(
            "design_blocks",
            "Ready parts and whole designs with real layout and light and dark colors. list shows them, place puts one on the page or in a parent. \
             Change its words with design_markup and design_write.",
            file_when_placing(with_revision(
                json!({
                    "action": {"type": "string", "enum": ["list", "place"]},
                    "block": {"type": "string", "enum": blocks::all().iter().map(|b| b.id).collect::<Vec<_>>()},
                    "page": page_field(),
                    "parent": {"type": "integer", "minimum": 1, "description": "The layer that gets the block. In a row or col the block fills the width"},
                    "index": {"type": "integer", "minimum": 0, "maximum": 100_000, "description": "Place in the parent, 0 is the first. At the end if left out"},
                    "preview": {"type": "boolean", "description": "Also return a small picture"}
                }),
                &["action"],
            )),
            false,
        ),
        tool(
            "design_review",
            "Looks for problems: contrast, text that is cut off or too small, small touch targets, layers off the frame, almost aligned layers, colors beside the \
             variables, copies, leftovers. list numbers them, fix repairs all that have a fix, or those with the given numbers or kinds, in one step.",
            with_revision(
                json!({
                    "action": {"type": "string", "enum": ["list", "fix"]},
                    "page": page_field(),
                    "id": {"type": "integer", "minimum": 1, "description": "Look only at this layer"},
                    "kinds": {"type": "array", "minItems": 1, "maxItems": 14, "items": {"type": "string", "enum": Kind::ALL.map(Kind::name)}},
                    "numbers": {"type": "array", "minItems": 1, "maxItems": MAX_FINDINGS, "items": {"type": "integer", "minimum": 1, "maximum": MAX_FINDINGS},
                        "description": "For fix: numbers of the last list, together with its revision in expect_revision"}
                }),
                &["action"],
            ),
            false,
        ),
    ]
}

/// Whether `name` is a tool of this file, and what it answers.
pub fn run(t: &Tools, name: &str, args: &Value) -> Option<Result<Reply, ToolError>> {
    Some(match name {
        "design_guide" => Ok(json!({"guide": guide()}).into()),
        "design_write" => write(t, args),
        "design_markup" => markup(t, args),
        "design_blocks" => place(t, args),
        "design_review" => review(t, args),
        _ => return None,
    })
}

pub fn guide() -> String {
    include_str!("guide.txt").replace("ICONS", &crate::markup::sugar::icon_names())
}

fn write(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    let source = args["markup"].as_str().unwrap_or_default();
    let given = |key: &str| args[key].as_u64().map(NodeId);
    let patch = args["patch"].as_bool().unwrap_or(false);
    if [patch, given("replace").is_some(), given("parent").is_some()].iter().filter(|b| **b).count() > 1 {
        return Err(ToolError("Use one of parent, replace and patch.".into()));
    }
    let open = t.open(args)?;
    let mut e = Editor::open(open.doc.clone());
    let how = match (given("replace"), given("parent")) {
        _ if patch => Write::Patch,
        (Some(id), _) => Write::Replace(id),
        (_, parent) => Write::Into { parent: parent.map_or_else(|| page(&e.doc, &args["page"]), Ok)?, index: args["index"].as_u64().map(|i| i as usize) },
    };
    let files = read_files(t, source)?;
    let before = e.state();
    let done = e.write_markup(source, how, &files)?;
    let changed = e.state() != before;
    answer(t, &open, &e, &done, changed, args["preview"] == true)
}

fn read_files(t: &Tools, source: &str) -> Result<BTreeMap<String, Vec<u8>>, ToolError> {
    let mut out = BTreeMap::new();
    for name in markup_files(source)? {
        let svg = name.to_ascii_lowercase().ends_with(".svg");
        let (kinds, limit): (&[&str], usize) = if svg { (&["svg"], MAX_SVG_BYTES) } else { (&IMAGE_FILES, MAX_IMAGE_BYTES) };
        let bytes = t.space.read(&name, kinds, limit)?;
        out.insert(name, bytes);
    }
    Ok(out)
}

/// A short answer: where things are now, and what to look at.
pub fn answer(t: &Tools, open: &Open, e: &Editor, done: &Written, changed: bool, look: bool) -> Result<Reply, ToolError> {
    let mut out = json!({"ids": done.roots.iter().map(|i| i.0).collect::<Vec<_>>(), "created": done.created});
    for (name, count) in [("updated", done.changed), ("removed", done.removed)] {
        if count > 0 {
            out[name] = json!(count);
        }
    }
    if !done.handles.is_empty() {
        out["named"] = done.handles.iter().map(|(n, id)| (n.clone(), json!(id.0))).collect::<serde_json::Map<_, _>>().into();
    }
    if !done.notes.is_empty() {
        out["notes"] = json!(done.notes);
    }
    out["revision"] = json!(revision(&open.stamp));
    if changed {
        let (stamp, undo) = t.save(open, &e.doc)?;
        out["revision"] = json!(revision(&stamp));
        if !undo {
            out["undo"] = json!(false);
        }
    }
    add_notes(&mut out, missing_fonts(&e.doc, &below(&e.doc, done.roots.clone())));
    let image = if look { small(e, &done.roots) } else { None };
    Ok(Reply { data: out, image })
}

/// A picture of some layers that is large enough to judge and small enough to read quickly.
fn small(e: &Editor, ids: &[NodeId]) -> Option<Vec<u8>> {
    let area = e.bounds_of(ids).filter(|a| a.w >= 1. && a.h >= 1.)?;
    let scale = (LOOK / area.w.max(area.h)).clamp(0.05, 1.);
    export::preview(e.doc.clone(), &What::Layers(ids.to_vec()), scale, MAX_PREVIEW).ok()
}

fn markup(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    let open = t.open(args)?;
    let id = match args["id"].as_u64() {
        Some(id) => NodeId(id),
        None => page(&open.doc, &args["page"])?,
    };
    let n = open.doc.get(id).ok_or_else(|| ToolError(format!("There is no layer {}.", id.0)))?;
    let empty = matches!(n.kind, NodeKind::Page { .. }) && n.children.is_empty();
    let depth = args["depth"].as_u64().map_or(usize::MAX, |d| d as usize);
    let options = Options { ids: args["ids"] != false, depth };
    let mut text = print::print(&open.doc, id, options);
    let mut out = json!({"revision": revision(&open.stamp)});
    if text.len() > LONG && args["depth"].is_null() {
        let fits = (1..=6).rev().map(|depth| print::print(&open.doc, id, Options { depth, ..options })).find(|t| t.len() <= LONG);
        text = fits.ok_or_else(|| ToolError("This is too much for one answer. Ask for one layer, or set depth.".into()))?;
        add_notes(&mut out, vec!["Too long for one answer, so deep layers are left out. more= says how many a layer holds. Read those by id.".into()]);
    }
    out["markup"] = json!(if empty { String::new() } else { text });
    Ok(out.into())
}

/// The list needs no file.
fn file_when_placing(mut schema: Value) -> Value {
    if let Some(list) = schema["required"].as_array_mut() {
        list.retain(|f| f != "file");
    }
    schema
}

fn place(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    if args["action"] == "list" {
        let row = |b: &blocks::Block| json!({"block": b.id, "about": b.about});
        let of = |g| blocks::all().iter().filter(|b| b.group == g).map(row).collect::<Vec<_>>();
        return Ok(json!({"app": of(blocks::Group::App), "website": of(blocks::Group::Website), "templates": of(blocks::Group::Template)}).into());
    }
    if args["file"].is_null() {
        return Err(ToolError("\"file\" is missing.".into()));
    }
    let id = args["block"].as_str().ok_or_else(|| ToolError("Say which block to place. list shows them.".into()))?;
    let block = blocks::find(id).ok_or_else(|| ToolError(format!("There is no block {id}.")))?;
    let open = t.open(args)?;
    let mut e = Editor::open(open.doc.clone());
    let parent = args["parent"].as_u64().map_or_else(|| page(&e.doc, &args["page"]), |id| Ok(NodeId(id)))?;
    let done = e.place_block(block, parent, args["index"].as_u64().map(|i| i as usize))?;
    answer(t, &open, &e, &done, true, args["preview"] == true)
}

fn review(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    let open = t.open(args)?;
    let mut e = Editor::open(open.doc.clone());
    let root = args["id"].as_u64().map_or_else(|| page(&e.doc, &args["page"]), |id| Ok(NodeId(id)))?;
    let kinds: Vec<&str> = args["kinds"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let numbers: Vec<u64> = args["numbers"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    let all = e.review(root)?;
    let wanted = |f: &Finding| kinds.is_empty() || kinds.contains(&f.kind.name());
    if args["action"] == "list" {
        let rows: Vec<Value> = all.iter().enumerate().filter(|(_, f)| wanted(f)).map(|(i, f)| finding(i + 1, f)).collect();
        return Ok(json!({"revision": revision(&open.stamp), "count": rows.len(), "findings": rows}).into());
    }
    if !numbers.is_empty() && args["expect_revision"].is_null() {
        return Err(ToolError("Numbers belong to one list. Send its revision as expect_revision too.".into()));
    }
    if let Some(n) = numbers.iter().find(|n| **n as usize > all.len()) {
        return Err(ToolError(format!("There is no finding {n}. The list has {}.", all.len())));
    }
    let chosen: Vec<Finding> =
        all.iter().enumerate().filter(|(i, f)| wanted(f) && (numbers.is_empty() || numbers.contains(&(*i as u64 + 1)))).map(|(_, f)| f.clone()).collect();
    let before = e.state();
    let fixed = e.fix_findings(&chosen)?;
    let left = e.review(root)?.len();
    let changed = e.state() != before;
    t.finish(&open, &e, changed, &[], json!({"fixed": fixed, "left": left}))
}

fn finding(number: usize, f: &Finding) -> Value {
    let ids: Vec<u64> = f.ids.iter().take(20).map(|i| i.0).collect();
    let mut row = json!({"number": number, "kind": f.kind.name(), "ids": ids, "problem": f.message});
    if f.ids.len() > ids.len() {
        row["more_ids"] = json!(f.ids.len() - ids.len());
    }
    if let Some(fix) = &f.fix {
        row["fix"] = json!(fix.label());
    }
    row
}
