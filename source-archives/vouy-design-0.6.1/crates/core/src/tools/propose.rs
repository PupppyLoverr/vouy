//! `design_propose`, work on a proposal in place of the file, and what the open window shows.

use std::path::Path;

use serde_json::{Value, json};
use vds_doc::Document;

use super::{DESIGN, Reply, Tool, ToolError, Tools, arguments, journal};
use crate::adopt::{self, Touch};
use crate::editor::Editor;
use crate::proposals::{MAX_TITLE, Proposals, State};
use crate::showing;

const LISTED: usize = 100;
const MAX_REQUESTS: usize = 100;
/// Comments with this word are for agents.
const CALL: &str = "@agent";

/// The proposal that a call works on.
#[derive(Clone)]
pub struct Within {
    store: Proposals,
    number: u32,
}

/// The name of the folder that belongs to a file in the state of the app.
pub(crate) fn folder_of(file: &Path) -> String {
    use sha2::{Digest, Sha256};
    let path = file.canonicalize().or_else(|_| std::path::absolute(file)).unwrap_or_else(|_| file.to_path_buf());
    journal::hex(&Sha256::digest(path.as_os_str().as_encoded_bytes()))[..32].to_string()
}

pub fn field() -> Value {
    json!({"type": "integer", "minimum": 1, "maximum": 8000, "description": "Work in this proposal of design_propose and not in the file"})
}

pub fn tool() -> Tool {
    let mut schema = arguments(
        json!({
            "action": {"type": "string", "enum": ["begin", "finish", "reopen", "withdraw", "list", "requests"]},
            "title": {"type": "string", "minLength": 1, "maxLength": MAX_TITLE, "description": "For begin: what changes, in a few words"},
            "number": {"type": "integer", "minimum": 1, "maximum": 8000, "description": "For finish, reopen and withdraw: the proposal"}
        }),
        &["action"],
    );
    without_field(&mut schema);
    Tool {
        name: "design_propose",
        description: "Proposes changes in place of making them, for a file that somebody has open. begin gives a number. Pass it as proposal to the other tools, \
                      which then work on a copy. finish shows the proposal in the app, where the person accepts or rejects it. The file itself does not change before that. \
                      list tells what became of the proposals, reopen continues a finished one, requests lists open comments with @agent.",
        schema,
        read_only: false,
    }
}

/// Tools that make or manage files take no proposal.
pub fn without_field(schema: &mut Value) {
    if let Some(fields) = schema["properties"].as_object_mut() {
        fields.remove("proposal");
    }
}

/// Runs a tool that was called with a proposal. The answer names it again.
pub fn inside(t: &Tools, name: &str, args: &Value) -> Result<Reply, ToolError> {
    let mut own = args.clone();
    let number = own.as_object_mut().and_then(|f| f.remove("proposal")).and_then(|n| n.as_u64()).and_then(|n| u32::try_from(n).ok()).unwrap_or_default();
    let store = store(t, args)?;
    let found = store.get(number).ok_or_else(|| ToolError(format!("There is no proposal {number} for this file. design_propose lists them.")))?;
    if found.state == State::Withdrawn {
        return Err(ToolError(format!("Proposal {number} is withdrawn. Work in the file, or begin another one.")));
    }
    let tools = Tools { space: t.space.clone(), journal: t.journal.clone(), state: t.state.clone(), within: Some(Within { store, number }), live: None };
    let mut reply = tools.run(name, &own)?;
    reply.data["proposal"] = json!(number);
    Ok(reply)
}

impl Within {
    pub fn copy(&self) -> std::path::PathBuf {
        self.store.copy(self.number)
    }

    /// New layers get numbers that no other proposal uses.
    pub fn set_ids(&self, doc: &mut Document) {
        doc.set_id_peer(self.number);
    }

    pub fn may_write(&self) -> Result<(), ToolError> {
        match self.store.get(self.number).map(|p| p.state) {
            Some(State::Open) => Ok(()),
            state => Err(ToolError(format!(
                "Proposal {} is {}, so nothing was changed. Use design_propose with the action reopen to go on with it.",
                self.number,
                state.map_or("gone", State::name)
            ))),
        }
    }
}

fn store(t: &Tools, args: &Value) -> Result<Proposals, ToolError> {
    Ok(Proposals::of(&t.state, &t.space.place(args["file"].as_str().unwrap_or_default(), DESIGN)?))
}

/// Adds what the open window shows of the file to an answer.
pub fn add_window(t: &Tools, args: &Value, out: &mut Value) {
    let Ok(path) = t.space.place(args["file"].as_str().unwrap_or_default(), DESIGN) else { return };
    if let Some(s) = showing::showing(&t.state, &path) {
        let [x, y, w, h] = s.view;
        out["window"] = json!({
            "page": s.page, "page_name": s.page_name, "selection": s.selection, "selected": s.selected,
            "view": {"x": x, "y": y, "w": w, "h": h, "zoom": s.zoom}, "unsaved": s.unsaved
        });
    }
}

pub fn run(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    let action = args["action"].as_str().unwrap_or_default();
    let (title, number) = (args["title"].as_str(), args["number"].as_u64().and_then(|n| u32::try_from(n).ok()));
    if title.is_some() != (action == "begin") {
        return Err(ToolError(if title.is_some() { format!("\"title\" has no meaning for {action}.") } else { "\"title\" is missing.".into() }));
    }
    let numbered = matches!(action, "finish" | "reopen" | "withdraw");
    if number.is_some() != numbered {
        return Err(ToolError(if numbered { "\"number\" is missing.".into() } else { format!("\"number\" has no meaning for {action}.") }));
    }
    let store = store(t, args)?;
    let number = number.unwrap_or_default();
    let turned = |from: &[State], to: State| store.turn(number, from, to).map_err(ToolError::from);
    match action {
        "begin" => {
            let open = t.open(args)?;
            let made = store.begin(title.unwrap_or_default(), &open.bytes)?;
            Ok(json!({"number": made.number, "title": made.title, "state": made.state.name(), "revision": super::revision(&open.stamp),
                "next": format!("Pass \"proposal\": {} to the other tools, then use the action finish.", made.number)})
            .into())
        }
        "finish" => {
            let now = store.get(number).ok_or_else(|| ToolError(format!("There is no proposal {number}.")))?;
            let (base, copy) = store.load(number)?;
            let changes = adopt::changes(&base, &copy);
            if changes.is_empty() && !adopt::others_differ(&base, &copy) {
                return Err(ToolError(format!("Proposal {number} changes nothing yet. Pass \"proposal\": {number} to the tools that make the changes.")));
            }
            turned(&[State::Open], State::Ready)?;
            let rows: Vec<Value> = changes
                .iter()
                .take(LISTED)
                .filter_map(|(id, touch)| {
                    let what = match touch {
                        Touch::New => "new",
                        Touch::Changed => "changed",
                        Touch::Removed => "removed",
                    };
                    let name = copy.get(*id).or_else(|| base.get(*id))?.name.clone();
                    Some(json!({"id": id.0, "name": name, "change": what}))
                })
                .collect();
            Ok(json!({"number": number, "title": now.title, "state": "ready", "count": changes.len(), "changes": rows}).into())
        }
        "reopen" => {
            turned(&[State::Ready, State::Rejected, State::Accepted], State::Open)?;
            Ok(json!({"number": number, "state": "open"}).into())
        }
        "withdraw" => {
            turned(&[State::Open, State::Ready, State::Rejected], State::Withdrawn)?;
            Ok(json!({"number": number, "state": "withdrawn"}).into())
        }
        "requests" => {
            let open = t.open(args)?;
            let revision = super::revision(&open.stamp);
            let e = Editor::open(open.doc);
            let mut rows = Vec::new();
            for page in &e.doc.pages {
                for c in e.threads(*page).into_iter().filter(|c| !c.resolved && c.messages.iter().any(|m| m.text.to_lowercase().contains(CALL))) {
                    let at = e.thread_position(c);
                    let messages: Vec<Value> = c.messages.iter().map(|m| json!({"author": m.author, "text": m.text})).collect();
                    rows.push(json!({"comment": c.id, "page": page.0, "layer": c.anchor.node.map(|n| n.0), "x": at.x, "y": at.y, "messages": messages}));
                }
            }
            let total = rows.len();
            rows.truncate(MAX_REQUESTS);
            Ok(json!({"revision": revision, "total": total, "requests": rows}).into())
        }
        _ => {
            let rows: Vec<Value> = store.list().iter().map(|p| json!({"number": p.number, "title": p.title, "state": p.state.name()})).collect();
            Ok(json!({"proposals": rows}).into())
        }
    }
}
