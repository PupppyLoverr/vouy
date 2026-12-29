//! `design_tokens`: variables and styles as files for code, and back.

use serde_json::{Value, json};

use super::{MAX_TEXT, Reply, Tool, ToolError, Tools, add_notes, revision, with_revision};
use crate::editor::Editor;
use crate::ops::{TokenChange, TokenPlan, TokenTarget};
use crate::tokens::{self, Format, MAX_BYTES, TokenError, Tokens};

const READS: &[&str] = &["json", "css"];
/// Rows of a comparison in one answer.
const MAX_LISTED: usize = 300;

impl From<TokenError> for ToolError {
    fn from(e: TokenError) -> Self {
        Self(e.to_string())
    }
}

pub fn tools() -> Vec<Tool> {
    let path = |about: &str| json!({"type": "string", "minLength": 1, "maxLength": 4096, "description": about});
    let name = |about: &str| json!({"type": "string", "minLength": 1, "maxLength": 200, "description": about});
    vec![Tool {
        name: "design_tokens",
        description: "Takes variables with their modes and the styles out of the file as design tokens, and brings them back in. export gives json (W3C design tokens), css, \
             a tailwind theme, or design_md, a page that describes the design system. compare shows what import would add and change and what the file lacks. \
             import does it: variables keep their ids, layers follow, nothing is removed.",
        schema: with_revision(
            json!({
                "action": {"type": "string", "enum": ["export", "compare", "import"]},
                "format": {"type": "string", "enum": Format::NAMES, "description": "For export. Taken from the name in to if left out, else json"},
                "to": path("For export: file to write, ending in .json, .css or .md. The text is returned if left out"),
                "overwrite": {"type": "boolean", "description": "Replace a file that exists"},
                "source": path("For compare and import: a .json file of design tokens or Tokens Studio, or a .css file with custom properties"),
                "text": {"type": "string", "minLength": 1, "maxLength": MAX_TEXT, "description": "The tokens themselves in place of source"},
                "collection": name("Where new variables go when the tokens do not say it. Made if it does not exist"),
                "mode": name("The mode that gets the values when the tokens name none, for one file for each mode. Made if it does not exist")
            }),
            &["action"],
        ),
        read_only: false,
    }]
}

pub fn run(t: &Tools, name: &str, args: &Value) -> Option<Result<Reply, ToolError>> {
    (name == "design_tokens").then(|| if args["action"] == "export" { export(t, args) } else { bring(t, args) })
}

fn only(args: &Value, fields: &[&str], what: &str) -> Result<(), ToolError> {
    match fields.iter().find(|f| args.get(**f).is_some()) {
        Some(field) => Err(ToolError(format!("\"{field}\" has no meaning for {what}."))),
        None => Ok(()),
    }
}

fn export(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    only(args, &["source", "text", "collection", "mode"], "export")?;
    let to = args["to"].as_str();
    let format = args["format"].as_str().and_then(Format::named).or_else(|| to.and_then(Format::of_file)).unwrap_or(Format::Json);
    let open = t.open(args)?;
    let made = tokens::export(&open.doc, format)?;
    let mut out = json!({"revision": revision(&open.stamp), "bytes": made.text.len()});
    match to {
        Some(to) => {
            t.space.write(to, &[format.extension()], made.text.as_bytes(), args["overwrite"] == true)?;
            out["path"] = json!(to);
        }
        None if made.text.len() > MAX_TEXT => return Err(ToolError("The text is larger than 1 MB. Give a file in to.".into())),
        None => out["text"] = json!(made.text),
    }
    add_notes(&mut out, made.notes);
    Ok(out.into())
}

fn given(t: &Tools, args: &Value) -> Result<Tokens, ToolError> {
    let bytes = match (args["source"].as_str(), args["text"].as_str()) {
        (Some(source), None) => t.space.read(source, READS, MAX_BYTES)?,
        (None, Some(text)) => text.as_bytes().to_vec(),
        _ => return Err(ToolError("Give either \"source\" or \"text\".".into())),
    };
    Ok(tokens::read(&bytes)?)
}

fn bring(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    only(args, &["format", "to", "overwrite"], "compare and import")?;
    let tokens = given(t, args)?;
    let name = |key: &str| args[key].as_str().map(String::from);
    let target = TokenTarget { collection: name("collection"), mode: name("mode") };
    let open = t.open(args)?;
    let mut e = Editor::open(open.doc.clone());
    if args["action"] == "compare" {
        let mut out = rows(&e.compare_tokens(&tokens, &target)?);
        out["revision"] = json!(revision(&open.stamp));
        return Ok(out.into());
    }
    let before = e.state();
    let plan = e.import_tokens(&tokens, &target)?;
    let changed = e.state() != before;
    t.finish(&open, &e, changed, &[], rows(&plan))
}

fn rows(plan: &TokenPlan) -> Value {
    let list = |change: TokenChange| -> Vec<Value> {
        let own = plan.rows.iter().filter(|r| r.change == change).take(MAX_LISTED);
        own.map(|r| {
            let mut row = json!({"what": r.what, "name": r.name});
            if !r.detail.is_empty() {
                row["detail"] = json!(r.detail);
            }
            row
        })
        .collect()
    };
    let mut out = json!({"added": list(TokenChange::Added), "changes": list(TokenChange::Changed), "missing": list(TokenChange::Missing), "same": plan.same});
    let more: usize = [TokenChange::Added, TokenChange::Changed, TokenChange::Missing].iter().map(|c| plan.count(*c).saturating_sub(MAX_LISTED)).sum();
    if more > 0 {
        out["not_listed"] = json!(more);
    }
    add_notes(&mut out, plan.notes.clone());
    out
}
