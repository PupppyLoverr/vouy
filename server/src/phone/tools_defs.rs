use serde_json::{Value, json};

pub fn list(several: bool, admin: bool, tides: bool) -> Vec<Value> {
    let mut tools = vec![media(), document()];
    if several {
        tools.push(team());
    }
    if admin {
        tools.push(memory());
    }
    if tides {
        tools.push(tides_tool());
    }
    for tool in &mut tools {
        if let Some(a) = tool["name"].as_str().and_then(approval) {
            tool["approval"] = a;
        }
    }
    tools
}

pub fn approval(tool: &str) -> Option<Value> {
    Some(match tool {
        "tides" => json!({"list": "none", "run": "ask", "resume": "ask", "pause": "none", "delete": "ask", "remove": "ask"}),
        "document_create" | "media_generate" | "team_ask" => json!({"*": "ask"}),
        _ => return None,
    })
}

pub fn asked(name: &str, input: &Value) -> Option<String> {
    let say = |k: &str| input[k].as_str().map(str::trim).filter(|v| !v.is_empty());
    let tide = say("name").or(say("id"));
    let (question, what) = match (name, input["modality"].as_str().or(input["action"].as_str()).unwrap_or_default()) {
        ("media_generate", "audio") => ("Make this sound", say("prompt")),
        ("media_generate", "video") => ("Make this video", say("prompt")),
        ("media_generate", "image_search") => ("Look for pictures on the web", say("prompt")),
        ("media_generate", _) => ("Make this picture", say("prompt")),
        ("document_create", _) => ("Write this document", say("output_path").or(say("title"))),
        ("team_ask", _) => ("Ask several models", say("prompt")),
        ("tides", "create") => ("Make this Tide", say("name").or(say("prompt"))),
        ("tides", "run") => ("Run this Tide now", tide),
        ("tides", "resume") => ("Turn this Tide back on", tide),
        ("tides", "delete" | "remove") => ("Delete this Tide", tide),
        ("tides", "set_access") => ("Change what this Tide may do", tide),
        ("memory_manage", _) => ("Change what Vouy remembers", say("content")),
        _ => return None,
    };
    Some(what.map_or_else(|| question.to_string(), |w| format!("{question}: {w}")))
}

fn memory() -> Value {
    json!({
        "name": "memory_manage",
        "description": "List, search, add, update, toggle or delete what Vouy remembers across chats, for this project or everywhere. add and update need said. Never store keys or secrets.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["list", "search", "add", "update", "toggle", "delete"]},
                "scope": {"type": "string", "enum": ["global", "project", "all"]},
                "category": {"type": "string"},
                "content": {"type": "string"},
                "said": {"type": "string", "description": "The user's words that ask for it, copied exactly from their message."},
                "tags": {"type": "string"},
                "query": {"type": "string"},
                "id": {"type": "integer"},
                "enabled": {"type": "boolean"},
                "limit": {"type": "integer"}
            },
            "required": ["action"]
        }
    })
}

fn media() -> Value {
    json!({
        "name": "media_generate",
        "description": "image_search finds existing pictures on Wikimedia Commons. image, audio (speech) and video are generated with the user's provider.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "modality": {"type": "string", "enum": ["image", "image_search", "audio", "video"]},
                "prompt": {"type": "string"},
                "model": {"type": "string"},
                "size": {"type": "string"},
                "voice": {"type": "string"}
            },
            "required": ["modality", "prompt"]
        }
    })
}

fn document() -> Value {
    json!({
        "name": "document_create",
        "description": "Write a document, HTML slides, CSV, SVG chart or OBJ model to disk.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "format": {"type": "string", "enum": ["markdown", "html", "presentation", "spreadsheet", "csv", "chart", "svg", "3d", "obj", "json"]},
                "title": {"type": "string"},
                "content": {"type": "string"},
                "output_path": {"type": "string"},
                "slides": {"type": "array", "items": {"type": "object"}},
                "data": {"type": "array", "items": {"type": "object"}}
            },
            "required": ["format", "title"]
        }
    })
}

fn team() -> Value {
    json!({
        "name": "team_ask",
        "description": "Ask up to 12 models at once for a second opinion on a hard decision or review. Send only the evidence they need.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "prompt": {"type": "string"},
                "models": {"type": "array", "items": {"type": "string"}}
            },
            "required": ["prompt"]
        }
    })
}

fn tides_tool() -> Value {
    json!({
        "name": "tides",
        "description": "Scheduled automations. create needs name and prompt; run, pause, resume, delete and set_access take an id or name.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["list", "create", "run", "pause", "resume", "delete", "set_access"]},
                "id": {"type": "string"},
                "name": {"type": "string"},
                "prompt": {"type": "string"},
                "schedule": {"type": "string", "description": "'daily 09:00', 'every 2h', 'weekdays 08:30' or cron."},
                "cwd": {"type": "string"},
                "access": {"type": "string", "enum": ["workspace", "full", "readonly"]},
                "model": {"type": "string"}
            },
            "required": ["action"]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(tools: &[Value]) -> Vec<&str> {
        tools.iter().filter_map(|t| t["name"].as_str()).collect()
    }

    #[test]
    fn tools_follow_settings_and_roles() {
        assert_eq!(names(&list(true, true, true)), ["media_generate", "document_create", "team_ask", "memory_manage", "tides"]);
        assert_eq!(names(&list(false, false, false)), ["media_generate", "document_create"]);
        assert!(!names(&list(true, false, true)).contains(&"memory_manage"));
        assert!(!names(&list(false, true, true)).contains(&"team_ask"));
    }

    #[test]
    fn what_costs_money_or_writes_asks_first() {
        let level = |tool: &str, action: &str| {
            let all = approval(tool).unwrap();
            all[action].as_str().or(all["*"].as_str()).unwrap_or("review").to_string()
        };
        for tool in ["media_generate", "document_create", "team_ask"] {
            assert_eq!(level(tool, ""), "ask", "{tool}");
        }
        assert_eq!(level("tides", "create"), "review");
        assert_eq!(level("tides", "set_access"), "review");
        assert_eq!(level("tides", "run"), "ask");
        assert_eq!(level("tides", "list"), "none");
        assert!(list(true, true, true).iter().filter(|t| t["name"] != "memory_manage").all(|t| t["approval"].is_object()));
    }

    #[test]
    fn the_desktop_and_the_server_offer_the_same_tools() {
        let desk = include_str!("../../../app/src/engine.rs");
        for t in list(true, true, true) {
            let name = t["name"].as_str().unwrap();
            let words = t["description"].as_str().unwrap();
            assert!(desk.contains(&format!("\"name\": \"{name}\"")), "{name}");
            assert!(desk.contains(words), "{name}");
        }
    }
}
