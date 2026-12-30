//! Layers copied in Figma, as the HTML that Figma puts on the clipboard.

use std::borrow::Cow;
use std::path::Path;

use serde_json::{Value, json};

use super::{DESIGN, Reply, ToolError, Tools, Workspace, no_font, page, page_field, with_revision};
use crate::editor::Editor;
use crate::figma;

/// A line of the connection holds no more than this either.
const MAX_CLIPBOARD: usize = 32 << 20;
const NOT_COPIED: &str = "That HTML holds no layers copied in Figma. It needs the data-buffer that Figma writes.";

pub(super) fn schema() -> Value {
    with_revision(
        json!({
            "source": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "Path of the .html, .htm, .fig or .json file. An .html file can also hold layers copied in Figma"},
            "width": {"type": "integer", "minimum": 200, "maximum": 4000, "description": "Width of the window that a web page is read at, 1440 when left out"},
            "clipboard_html": {"type": "string", "minLength": 1, "maxLength": MAX_CLIPBOARD, "description": "In place of source: the text/html that Figma puts on the clipboard"},
            "page": {"description": "For copied layers: add them to this page of a file that exists, by id or name", "anyOf": page_field()["anyOf"]}
        }),
        &[],
    )
}

/// The HTML that is meant, or `None` when the source is a file to read.
pub(super) fn html<'a>(space: &Workspace, args: &'a Value) -> Result<Option<Cow<'a, str>>, ToolError> {
    match (args["source"].as_str(), args["clipboard_html"].as_str()) {
        (None, Some(html)) => Ok(Some(html.into())),
        (Some(source), None) if Path::new(source).extension().is_some_and(|x| figma::HTML.iter().any(|e| x.eq_ignore_ascii_case(e))) => {
            let bytes = space.read(source, &figma::HTML, figma::MAX_HTML_BYTES as usize)?;
            let copied = String::from_utf8(bytes).ok().filter(|text| figma::is_clipboard_html(text));
            if copied.is_none() && !args["page"].is_null() {
                return Err(ToolError(NOT_COPIED.into()));
            }
            Ok(copied.map(Cow::from))
        }
        (Some(_), None) if !args["page"].is_null() => Err(ToolError("page is only for layers copied in Figma. Leave it out to make a new file.".into())),
        (Some(_), None) => Ok(None),
        _ => Err(ToolError("Give either source or clipboard_html.".into())),
    }
}

impl Tools {
    pub(super) fn import_copied(&self, args: &Value, html: &str) -> Result<Reply, ToolError> {
        let failed = |e: figma::FigmaError| ToolError(e.to_string());
        if args["page"].is_null() {
            let given = args["file"].as_str().unwrap_or_default();
            let path = self.space.place(given, DESIGN)?;
            if path.exists() {
                return Err(ToolError(format!("{given} already exists. Name a page to add the layers to it.")));
            }
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let made = figma::import_clipboard_html(html, &name).ok_or_else(|| ToolError(NOT_COPIED.into()))?.map_err(failed)?;
            return self.save_imported(given, path, made);
        }
        let mut open = self.open(args)?;
        let to = page(&open.doc, &args["page"])?;
        let copied = figma::from_clipboard_html(html).ok_or_else(|| ToolError(NOT_COPIED.into()))?.map_err(failed)?;
        let mut e = Editor::open(std::mem::take(&mut open.doc));
        e.set_page(to)?;
        let ids = e.paste(&copied.clip, Some(to), None)?;
        let mut more = json!({"ids": ids.iter().map(|i| i.0).collect::<Vec<_>>()});
        if !copied.notes.is_empty() {
            more["notes"] = json!(copied.notes);
        }
        if !copied.missing_fonts.is_empty() {
            more["warnings"] = copied.missing_fonts.iter().map(|f| no_font(f)).collect();
        }
        self.finish(&open, &e, true, &ids, more)
    }
}
