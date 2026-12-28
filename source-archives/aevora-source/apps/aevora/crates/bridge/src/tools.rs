//! What an agent reads about each tool. The texts are kept short, because an
//! agent host may only show all tools at once when they fit into 8 KiB.

use core_model::brand;
use serde_json::{Value, json};

pub struct Tool {
    pub name: &'static str,
    /// Changes something, so it takes a `request_id`.
    pub changes: bool,
    title: &'static str,
    description: &'static str,
    arguments: fn() -> Value,
    required: &'static [&'static str],
}

const OPS: &str = "Up to 500 steps, done in order, all or none. Each has \"op\":
add {type, id?: \"$name\" for later steps, x?, y?, w?, h?, tint?, group?, near?: id, links?} with type card {title, text}, sticky {text}, text {text, size: small|medium|large|huge}, shape {shape: rectangle|rounded|ellipse|diamond|hexagon, text, filled}, link {url, title}, item {target: {kind: note|document|task|event|project|canvas, id}}, topic {text, parent?}. Without x and y it goes to free space
update {id, base_rev, any field}: base_rev is the rev you read and is needed to change words
move {id or ids, x, y or dx, dy}
connect {from, to, label?, route?: curve|straight|elbow, dashed?, start?, end?: none|arrow|dot}, update_connector {id, ...}, disconnect {id}
group {ids, title?}, ungroup {id}
mind_map {outline: indented list, or root: {text, children}, direction?: both|right|down}
add_topic {parent or after, text, children?}, set_parent {id, parent or null, index?}, fold {id, folded}
arrange {ids, how: tidy|grid|row|column|flow|organic|align|distribute, to?: left|center|right|top|middle|bottom, axis?: horizontal|vertical}
describe {title?, description?, tags?, project?} for the canvas
Tints: neutral, red, orange, yellow, green, teal, blue, purple, pink. Markdown works in text";

const ITEMS: &str = "Each has \"kind\": task, note or document. New ones need \"title\"; to change one give \"id\" and \"base_rev\", the rev you read. Task: description, done, priority: none|low|medium|high, start (planned day) and due (last day): YYYY-MM-DD or null, at: 14:30, minutes: planned length, evening, someday, state: todo|doing|waiting, subtasks: [{title, done}], links: [{kind, id}]. Note and document: text, all of it as Markdown. All: tags, project";

pub const TOOLS: [Tool; 10] = [
    Tool {
        name: "get_status",
        changes: false,
        title: "Status of {app}",
        description: "Tells if {app} is there, what this agent may do in it, its limits, and which canvas is on the screen. {app} is a workspace with canvases, mind maps, notes, documents, tasks and a calendar.",
        arguments: || json!({}),
        required: &[],
    },
    Tool {
        name: "list_canvases",
        changes: false,
        title: "List canvases",
        description: "Lists the canvases this agent may see in {app}, the newest first.",
        arguments: || json!({"query": text("Words in the title, description or tags"), "limit": number(), "cursor": number()}),
        required: &[],
    },
    Tool {
        name: "get_canvas",
        changes: false,
        title: "Read a canvas",
        description: "Reads a canvas in {app}: its objects with id, type, text, place and rev, its connectors, and your last changes. Long texts are cut and say so; ask for them with ids and full_text. When \"next\" is there, call again with it as cursor.",
        arguments: || {
            json!({
                "canvas": text("Id. The one on the screen if left out"),
                "format": {"type": "string", "enum": ["json", "outline", "svg"]},
                "ids": strings("Only these objects"),
                "region": {"type": "object", "description": "Only what touches {x, y, w, h}"},
                "visible": flag("Only what the person sees now"),
                "selected": flag("Only what the person selected"),
                "types": strings("Such as card or topic"),
                "text": text("Only objects with this text"),
                "limit": number(), "cursor": {"type": "string"}, "full_text": {"type": "boolean"},
            })
        },
        required: &[],
    },
    Tool {
        name: "search_workspace",
        changes: false,
        title: "Search",
        description: "Searches everything this agent may see in {app}, also objects on canvases.",
        arguments: || json!({"query": text("Words, \"a phrase\", type:task, tag:idea, project:name, is:open, -without"), "limit": number()}),
        required: &["query"],
    },
    Tool {
        name: "create_canvas",
        changes: true,
        title: "Create a canvas",
        description: "Creates a canvas in {app}, and fills it when \"ops\" is given.",
        arguments: || {
            json!({
                "title": text(""), "description": text(""), "tags": strings(""), "project": text("Id"),
                "ops": {"type": "array", "items": {"type": "object"}, "description": "As in apply_canvas_changes"},
                "request_id": request_id(),
            })
        },
        required: &["title"],
    },
    Tool {
        name: "apply_canvas_changes",
        changes: true,
        title: "Change a canvas",
        description: "Adds, changes, connects and arranges objects on a canvas in {app} as one step that can be undone. Read the canvas first. The answer maps your $names to ids and gives new revs and a tx for undo. After a conflict, look at \"current\", merge and send again.",
        arguments: || {
            json!({
                "canvas": text("Id"),
                "ops": {"type": "array", "items": {"type": "object"}, "description": OPS},
                "label": text("What this step does, for the person"),
                "request_id": request_id(),
            })
        },
        required: &["canvas", "ops"],
    },
    Tool {
        name: "delete_canvas_objects",
        changes: true,
        title: "Remove objects from a canvas",
        description: "Removes objects or connectors from a canvas in {app}, with what is inside a group or below a topic. The person may be asked first, so the answer can take a while.",
        arguments: || {
            json!({
                "canvas": text("Id"), "ids": strings(""),
                "base_revs": {"type": "object", "description": "{id: rev you read}. Fails if it changed since"},
                "request_id": request_id(),
            })
        },
        required: &["canvas", "ids"],
    },
    Tool {
        name: "undo_canvas_changes",
        changes: true,
        title: "Undo own changes",
        description: "Takes back steps this agent made on a canvas in {app}. What a person changed since stays and is listed in \"kept\".",
        arguments: || json!({"canvas": text("Id"), "tx": strings("From the answer of a change"), "request_id": request_id()}),
        required: &["canvas", "tx"],
    },
    Tool {
        name: "get_items",
        changes: false,
        title: "Read tasks, notes and events",
        description: "Reads tasks, notes, documents, events or projects in {app}, by id or as a list. Whole texts come only with ids.",
        arguments: || {
            json!({
                "kind": {"type": "string", "enum": ["task", "note", "document", "event", "project"]},
                "ids": strings(""),
                "view": {"type": "string", "enum": ["open", "inbox", "today", "upcoming", "someday", "completed"], "description": "For tasks; open leaves out someday"},
                "project": text("Id"), "tag": text(""),
                "from": text("First day, for events"), "to": text("Last day"),
                "limit": number(), "cursor": number(), "full_text": {"type": "boolean"},
            })
        },
        required: &["kind"],
    },
    Tool {
        name: "save_items",
        changes: true,
        title: "Save tasks and notes",
        description: "Creates or changes tasks, notes and documents in {app}, or makes tasks from objects on a canvas and links them.",
        arguments: || {
            json!({
                "items": {"type": "array", "items": {"type": "object"}, "description": ITEMS},
                "from_canvas": {"type": "object", "description": "{canvas, ids}: one task from each object"},
                "request_id": request_id(),
            })
        },
        required: &[],
    },
];

fn described(kind: &str, description: &str) -> Value {
    if description.is_empty() { json!({"type": kind}) } else { json!({"type": kind, "description": description}) }
}

fn text(description: &str) -> Value {
    described("string", description)
}

fn flag(description: &str) -> Value {
    described("boolean", description)
}

fn number() -> Value {
    json!({"type": "integer"})
}

fn strings(description: &str) -> Value {
    let mut value = described("array", description);
    value["items"] = json!({"type": "string"});
    value
}

fn request_id() -> Value {
    text("Any new text. Sending the same call again with it does nothing twice")
}

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

impl Tool {
    pub fn definition(&self) -> Value {
        let hints = if self.changes {
            json!({"destructiveHint": self.name == "delete_canvas_objects", "openWorldHint": false})
        } else {
            json!({"readOnlyHint": true, "openWorldHint": false})
        };
        let mut schema = json!({"type": "object", "properties": (self.arguments)()});
        if !self.required.is_empty() {
            schema["required"] = json!(self.required);
        }
        json!({
            "name": self.name,
            "title": brand::named(self.title),
            "description": brand::named(self.description),
            "inputSchema": schema,
            "annotations": hints,
        })
    }
}

/// The answer to `tools/list`.
pub fn definitions() -> Vec<Value> {
    TOOLS.iter().map(Tool::definition).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::projects::Tint;

    /// What an agent host shows when it opens all tools at once.
    fn shown() -> String {
        let one = |t: &Tool| {
            let shown = t.definition();
            json!({"name": format!("mcp_{}_{}", brand::SLUG, t.name), "description": shown["description"],
                "arguments": shown["inputSchema"]})
        };
        json!(TOOLS.iter().map(one).collect::<Vec<_>>()).to_string()
    }

    #[test]
    fn all_definitions_fit_into_eight_kilobytes() {
        assert!(TOOLS.len() <= 10);
        let all = json!(definitions()).to_string();
        assert!(all.len() < 8 * 1024 && shown().len() < 7 * 1024 + 512, "{} and {} bytes", all.len(), shown().len());
        assert!(TOOLS.iter().all(|t| t.description.len() <= 1024));
    }

    #[test]
    fn every_schema_is_a_plain_object() {
        for tool in definitions() {
            let schema = &tool["inputSchema"];
            assert_eq!(schema["type"], "object");
            let properties = schema["properties"].as_object().unwrap();
            for name in schema["required"].as_array().into_iter().flatten() {
                assert!(properties.contains_key(name.as_str().unwrap()), "{name}");
            }
            for (name, property) in properties {
                assert!(property["type"].is_string(), "{name}");
                assert!(property["type"] != "array" || property["items"].is_object(), "{name}");
            }
        }
    }

    #[test]
    fn tools_that_change_something_take_a_request_id_and_none_promises_too_much() {
        for tool in &TOOLS {
            assert_eq!((tool.arguments)()["request_id"].is_object(), tool.changes, "{}", tool.name);
            assert!(tool.description.contains("in {app}") || tool.name == "get_status");
            for word in ["file", "command", "internet", "web"] {
                assert!(!tool.description.to_lowercase().contains(word), "{}: {word}", tool.name);
            }
        }
    }

    #[test]
    fn the_tints_in_the_text_are_the_ones_there_are() {
        let named: Vec<String> = Tint::ALL.iter().map(|t| json!(t).as_str().unwrap().to_string()).collect();
        assert!(OPS.contains(&format!("Tints: {}.", named.join(", "))), "{named:?}");
    }
}
