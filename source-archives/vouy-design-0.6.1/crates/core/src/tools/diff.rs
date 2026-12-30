//! `design_diff`: what changed between two design files.

use serde_json::{Value, json};
use vds_doc::NodeId;

use super::{DESIGN, Reply, Tool, ToolError, Tools, page_field, revision, with_revision};
use crate::file;
use crate::merge;

const MOST: usize = 500;

pub(super) fn tool() -> Tool {
    Tool {
        name: "design_diff",
        description: "Compares a design file with an earlier version of it in another file: layers that were added, removed, moved or changed, with old and new values, \
                      and variables, styles, flows and comments. Layers are found by their ids, so both files must come from the same one. same_file says whether they seem to.",
        schema: with_revision(
            json!({
                "before": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "Path of the earlier .vouydesign file"},
                "page": {"description": "Only changes on this page, by id or name", "anyOf": page_field()["anyOf"]},
                "offset": {"type": "integer", "minimum": 0, "maximum": 1_000_000, "description": "Skip this many changes"},
                "limit": {"type": "integer", "minimum": 1, "maximum": MOST, "description": "Changes per answer, 100 if left out"}
            }),
            &["before"],
        ),
        read_only: true,
    }
}

pub(super) fn run(tools: &Tools, args: &Value) -> Result<Reply, ToolError> {
    let open = tools.open(args)?;
    let given = args["before"].as_str().unwrap_or_default();
    let path = tools.space.place(given, DESIGN)?;
    let before = file::load(&path).map_err(|e| ToolError(format!("{given}: {e}")))?;
    let diff = merge::compare(&before.doc, &open.doc);
    let only: Option<NodeId> = match args.get("page") {
        // A page that was removed is only in the earlier file.
        Some(page) => Some(super::page(&open.doc, page).or_else(|e| super::page(&before.doc, page).map_err(|_| e))?),
        None => None,
    };
    let changes: Vec<&merge::Change> = diff.changes.iter().filter(|c| only.is_none() || c.page == only).collect();
    let number = |key: &str, default: usize| args[key].as_u64().map_or(default, |n| n as usize);
    let (offset, limit) = (number("offset", 0), number("limit", 100));
    let pages: Vec<Value> = diff.pages.iter().map(|(id, name)| json!({"id": id.0, "name": name})).collect();
    let rows: Vec<Value> = changes.iter().skip(offset).take(limit).map(|c| c.json()).collect();
    let mut out = json!({"revision": revision(&open.stamp), "before_revision": revision(&before.stamp), "same_file": diff.related, "pages": pages, "total": changes.len(), "changes": rows});
    if offset.saturating_add(limit) < changes.len() {
        out["next_offset"] = json!(offset + limit);
    }
    if !diff.related {
        out["warnings"] = json!([merge::UNRELATED]);
    }
    Ok(out.into())
}
