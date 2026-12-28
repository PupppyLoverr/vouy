//! Turns the types of a host into the JSON of each protocol revision.

use crate::rpc::{Fault, Version, clip};
use crate::state::{base64, from_base64};
use crate::{Content, Prompt, Resource, ResourceBody, ResourceTemplate, Tool, ToolResult};
use serde_json::{Map, Value, json};

pub fn tool(tool: &Tool, version: Version) -> Value {
    let mut out = json!({"name": tool.name, "description": tool.description, "inputSchema": tool.input_schema});
    if version >= Version::V2025_03 {
        out["annotations"] = json!(tool.annotations);
    }
    if version == Version::V2025_03 {
        out["annotations"]["title"] = tool.title.as_str().into();
    }
    if version >= Version::V2025_06 {
        out["title"] = tool.title.as_str().into();
        if let Some(schema) = tool.output_schema.as_ref().filter(|s| version.is_modern() || s["type"] == "object") {
            out["outputSchema"] = schema.clone();
        }
    }
    out
}

pub fn resource(resource: &Resource) -> Value {
    drop_empty(json!({
        "uri": resource.uri, "name": resource.name, "description": resource.description, "mimeType": resource.mime_type,
    }))
}

pub fn template(template: &ResourceTemplate) -> Value {
    drop_empty(json!({
        "uriTemplate": template.uri_template, "name": template.name, "description": template.description, "mimeType": template.mime_type,
    }))
}

pub fn prompt(prompt: &Prompt, version: Version) -> Value {
    let mut out = drop_empty(json!({"name": prompt.name, "description": prompt.description}));
    if version >= Version::V2025_06 && !prompt.title.is_empty() {
        out["title"] = prompt.title.as_str().into();
    }
    let arguments = prompt.arguments.iter().map(|a| {
        let mut out = drop_empty(json!({"name": a.name, "description": a.description}));
        out["required"] = a.required.into();
        out
    });
    out["arguments"] = arguments.collect();
    out
}

/// Optional texts that are empty stay out of the message.
fn drop_empty(mut value: Value) -> Value {
    if let Value::Object(map) = &mut value {
        map.retain(|key, v| matches!(key.as_str(), "name" | "uri" | "uriTemplate") || v.as_str() != Some(""));
    }
    value
}

pub fn contents(uri: &str, mime: &str, body: &ResourceBody) -> Value {
    let mut out = json!({"uri": uri});
    if !mime.is_empty() {
        out["mimeType"] = mime.into();
    }
    match body {
        ResourceBody::Text(text) => out["text"] = text.as_str().into(),
        ResourceBody::Bytes(bytes) => out["blob"] = base64(bytes).into(),
    }
    out
}

pub fn content(content: &Content, version: Version) -> Value {
    match content {
        Content::Text(text) => json!({"type": "text", "text": text}),
        Content::Image(bytes, mime) => json!({"type": "image", "data": base64(bytes), "mimeType": mime}),
        Content::Audio(bytes, mime) if version >= Version::V2025_03 => json!({"type": "audio", "data": base64(bytes), "mimeType": mime}),
        Content::Audio(bytes, mime) => {
            json!({"type": "text", "text": format!("[{} bytes of {mime}. This client is too old to receive audio.]", bytes.len())})
        }
        Content::ResourceLink { uri, name, mime } if version >= Version::V2025_06 => {
            let mut out = json!({"type": "resource_link", "uri": uri, "name": name});
            if !mime.is_empty() {
                out["mimeType"] = mime.as_str().into();
            }
            out
        }
        Content::ResourceLink { uri, name, .. } => json!({"type": "text", "text": format!("{name}: {uri}")}),
        Content::Embedded { uri, mime, body } => json!({"type": "resource", "resource": contents(uri, mime, body)}),
    }
}

/// The body of a tool result, without the modern fields. Structured data goes out once, as text that every client reads.
/// Only a tool with an output schema (`both`) gets it as structured content too, as the protocol asks of such tools.
pub fn tool_result(result: &ToolResult, version: Version, both: bool) -> Value {
    let mut blocks: Vec<Value> = result.content.iter().map(|c| content(c, version)).collect();
    let structured = result.structured.as_ref().filter(|_| !result.is_error);
    if let Some(value) = structured {
        let told = result.content.iter().any(|c| matches!(c, Content::Text(t) if serde_json::from_str::<Value>(t).is_ok_and(|v| v == *value)));
        if !told {
            blocks.push(json!({"type": "text", "text": value.to_string()}));
        }
    }
    blocks.extend(result.news.iter().map(|n| json!({"type": "text", "text": n})));
    let mut out = json!({"content": blocks, "isError": result.is_error});
    if let Some(value) = structured.filter(|v| both && (version.is_modern() || version >= Version::V2025_06 && v.is_object())) {
        out["structuredContent"] = value.clone();
    }
    out
}

/// One page of a list. The cursor holds the position of the next item.
pub fn page(items: Vec<Value>, key: &str, size: usize, params: &Map<String, Value>) -> Result<Value, Fault> {
    let start = match params.get("cursor") {
        None | Some(Value::Null) => 0,
        Some(cursor) => cursor.as_str().and_then(cursor_position).filter(|at| *at < items.len()).ok_or_else(|| {
            let shown = clip(&cursor.to_string(), 60);
            Fault::params(format!("The cursor {shown} is not valid. Start the list again without a cursor"))
        })?,
    };
    let more = items.len() > start + size;
    let mut out = json!({ key: items.into_iter().skip(start).take(size).collect::<Vec<_>>() });
    if more {
        out["nextCursor"] = base64(format!("from:{}", start + size).as_bytes()).into();
    }
    Ok(out)
}

fn cursor_position(cursor: &str) -> Option<usize> {
    let text = String::from_utf8(from_base64(cursor)?).ok()?;
    text.strip_prefix("from:")?.parse().ok().filter(|at| *at > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Version::*;

    #[test]
    fn older_revisions_get_fewer_fields() {
        let sample = Tool {
            name: "a".into(),
            title: "A".into(),
            description: "d".into(),
            input_schema: json!({"type": "object"}),
            output_schema: Some(json!({"type": "object"})),
            annotations: Default::default(),
        };
        let keys = |v| {
            let mut keys: Vec<String> = tool(&sample, v).as_object().unwrap().keys().cloned().collect();
            keys.sort();
            keys.join(" ")
        };
        assert_eq!(keys(V2024_11), "description inputSchema name");
        assert_eq!(keys(V2025_03), "annotations description inputSchema name");
        assert_eq!(keys(V2025_06), "annotations description inputSchema name outputSchema title");
        assert_eq!(keys(V2026_07), keys(V2025_11));
        assert_eq!(tool(&sample, V2025_03)["annotations"]["title"], "A");
        // Hints are written only where they differ from what the protocol takes for granted.
        use crate::Annotations;
        let hints = |a: Annotations| json!(a);
        assert_eq!(hints(Annotations { read_only_hint: true, idempotent_hint: true, ..Default::default() }), json!({ "readOnlyHint": true, "openWorldHint": false }));
        assert_eq!(hints(Annotations::default()), json!({ "destructiveHint": false, "openWorldHint": false }));
        assert_eq!(hints(Annotations { destructive_hint: true, open_world_hint: true, ..Default::default() }), json!({}));
        let list = Tool { output_schema: Some(json!({"type": "array"})), ..sample };
        assert!(tool(&list, V2025_11).get("outputSchema").is_none() && tool(&list, V2026_07).get("outputSchema").is_some());
    }

    #[test]
    fn content_blocks_by_revision() {
        let link = Content::ResourceLink { uri: "x://1".into(), name: "One".into(), mime: "text/plain".into() };
        assert_eq!(content(&link, V2025_06)["type"], "resource_link");
        assert_eq!(content(&link, V2025_03), json!({"type": "text", "text": "One: x://1"}));
        let audio = Content::Audio(vec![1, 2], "audio/wav".into());
        assert_eq!(content(&audio, V2025_03), json!({"type": "audio", "data": "AQI=", "mimeType": "audio/wav"}));
        assert_eq!(content(&audio, V2024_11)["type"], "text");
        let inside = Content::Embedded { uri: "x://2".into(), mime: "a/b".into(), body: ResourceBody::Bytes(vec![0]) };
        assert_eq!(content(&inside, V2024_11), json!({"type": "resource", "resource": {"uri": "x://2", "mimeType": "a/b", "blob": "AA=="}}));
    }

    #[test]
    fn structured_results_also_come_as_text() {
        let result = ToolResult::structured(json!({"b": 1, "a": 2}));
        let out = tool_result(&result, V2026_07, true);
        assert_eq!(serde_json::from_str::<Value>(out["content"][0]["text"].as_str().unwrap()).unwrap(), out["structuredContent"]);
        assert!(tool_result(&result, V2025_03, true).get("structuredContent").is_none());
        let told = ToolResult { content: vec![Content::Text("{ \"a\": 2, \"b\": 1 }".into())], ..result.clone() };
        assert_eq!(tool_result(&told, V2026_07, true)["content"].as_array().unwrap().len(), 1);
        let list = ToolResult::structured(json!([1]));
        assert!(tool_result(&list, V2025_11, true).get("structuredContent").is_none() && tool_result(&list, V2026_07, true)["structuredContent"] == json!([1]));
        let news = tool_result(&ToolResult { news: vec!["Messages: one".into()], ..ToolResult::error("No clip 9.") }, V2026_07, false);
        assert_eq!((&news["content"][0]["text"], &news["content"][1]["text"]), (&json!("No clip 9."), &json!("Messages: one")), "the model reads both");
        let error = ToolResult { is_error: true, ..result };
        assert!(tool_result(&error, V2026_07, true).get("structuredContent").is_none());
    }

    #[test]
    fn a_tool_without_an_output_schema_sends_its_data_once() {
        let result = ToolResult::structured(json!({"clips": [1, 2, 3]}));
        for version in [V2026_07, V2025_11, V2025_03] {
            let out = tool_result(&result, version, false);
            assert!(out.get("structuredContent").is_none(), "{out}");
            assert_eq!(out["content"].as_array().unwrap().len(), 1);
            assert_eq!(serde_json::from_str::<Value>(out["content"][0]["text"].as_str().unwrap()).unwrap(), json!({"clips": [1, 2, 3]}));
        }
    }

    #[test]
    fn pages() {
        let items = |n: usize| (0..n).map(Value::from).collect::<Vec<_>>();
        let params = |cursor: Value| json!({ "cursor": cursor }).as_object().unwrap().clone();
        let first = page(items(5), "x", 2, &Map::new()).unwrap();
        assert_eq!(first["x"], json!([0, 1]));
        let second = page(items(5), "x", 2, &params(first["nextCursor"].clone())).unwrap();
        let third = page(items(5), "x", 2, &params(second["nextCursor"].clone())).unwrap();
        assert_eq!((&second["x"], &third["x"], third.get("nextCursor")), (&json!([2, 3]), &json!([4]), None));
        assert!(page(items(4), "x", 4, &Map::new()).unwrap().get("nextCursor").is_none());
        for bad in [json!(""), json!("nonsense"), json!(3), json!(base64(b"from:0")), json!(base64(b"from:99"))] {
            assert_eq!(page(items(5), "x", 2, &params(bad)).unwrap_err().code, crate::rpc::INVALID_PARAMS);
        }
        assert_eq!(page(vec![], "x", 2, &Map::new()).unwrap(), json!({"x": []}));
    }
}
