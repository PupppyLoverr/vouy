//! Questions that a connected MCP server asks the user while it works.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::Sender;

use gpui::{App, Window};
use serde_json::{Map, Value};
use vv_connect::client::{Answer, Question};

use crate::forms::{self, Fields, Values};
use crate::ui::{Look, answer, dialog};

/// A question with the place its answer goes to. The server waits for it; without one it hears that the user closed it.
pub struct Asked {
    pub question: Question,
    pub answer: Sender<Answer>,
}

/// One thing to fill in.
#[derive(Clone, Debug, PartialEq)]
struct Blank {
    key: String,
    name: String,
    kind: &'static str,
    value: String,
}

/// The things to fill in, from a flat JSON Schema.
fn blanks(schema: &Value) -> Vec<Blank> {
    let must: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let Some(all) = schema["properties"].as_object() else { return vec![] };
    all.iter()
        .map(|(key, s)| {
            let kind = match s["type"].as_str() {
                Some("boolean") => "boolean",
                Some("integer") => "integer",
                Some("number") => "number",
                _ => "string",
            };
            let mut name = s["title"].as_str().unwrap_or(key).to_owned();
            let options: Vec<&str> = s["enum"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if !options.is_empty() {
                name.push_str(&format!(" ({})", options.join(", ")));
            } else if !must.contains(&key.as_str()) && kind != "boolean" {
                name.push_str(" (optional)");
            }
            let value = match &s["default"] {
                Value::String(t) => t.clone(),
                Value::Null => options.first().map(|o| (*o).to_owned()).unwrap_or_default(),
                v => v.to_string(),
            };
            Blank { key: key.clone(), name, kind, value }
        })
        .collect()
}

/// What was filled in, as the server wants it. Things left empty are not sent.
fn filled(blanks: &[Blank], values: &[String]) -> Value {
    let mut out = Map::new();
    for (b, v) in blanks.iter().zip(values) {
        let v = v.trim();
        let value = match b.kind {
            "boolean" => Value::Bool(v == "true"),
            _ if v.is_empty() => continue,
            "integer" => v.parse::<i64>().map(Value::from).unwrap_or_else(|_| v.into()),
            "number" => v.parse::<f64>().map(Value::from).unwrap_or_else(|_| v.into()),
            _ => v.into(),
        };
        out.insert(b.key.clone(), value);
    }
    Value::Object(out)
}

/// Shows the question of a server.
pub fn ask(asked: Asked, window: &mut Window, cx: &mut App) {
    let Asked { question: q, answer: to } = asked;
    let title = format!("{} asks", q.server);
    if let Some(url) = q.url {
        let (yes, no) = (to.clone(), to);
        let host = url.split("://").nth(1).unwrap_or(&url).split('/').next().unwrap_or_default().to_owned();
        let answers = vec![
            answer("Refuse", Look::Ghost, move |_, _| _ = no.send(Answer::Decline)),
            answer("Open the page", Look::Primary, move |_, cx| {
                cx.open_url(&url);
                yes.send(Answer::Accept(Value::Null)).ok();
            }),
        ];
        return dialog(title, format!("{}\n\nThis opens {host} in your browser.", q.message), answers, window, cx);
    }
    let blanks = blanks(&q.fields);
    let mut fields = Fields::new();
    for b in &blanks {
        fields = if b.kind == "boolean" { fields.toggle(&b.name, b.value == "true") } else { fields.text(&b.name, &b.value) };
    }
    let to = Rc::new(Cell::new(Some(to)));
    let text = format!("{}\n\nWhat you enter is sent to {}. Do not enter passwords.", q.message, q.server);
    forms::open(&title, &text, fields, "Send", window, cx, move |v: &Values, _, _| {
        let values: Vec<String> = blanks.iter().enumerate().map(|(i, b)| if b.kind == "boolean" { v.on(i).to_string() } else { v.text(i) }).collect();
        if let Some(to) = to.take() {
            to.send(Answer::Accept(filled(&blanks, &values))).ok();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_schema_becomes_fields_and_back() {
        let schema = json!({ "properties": {
            "name": { "type": "string", "title": "Name" },
            "size": { "type": "string", "enum": ["small", "large"] },
            "count": { "type": "integer", "default": 2 },
            "loud": { "type": "boolean" }
        }, "required": ["name"] });
        let b = blanks(&schema);
        let name = |k: &str| b.iter().find(|x| x.key == k).unwrap();
        assert_eq!((name("name").name.as_str(), name("size").name.as_str(), name("count").name.as_str()), ("Name", "size (small, large)", "count (optional)"));
        assert_eq!((name("size").value.as_str(), name("count").value.as_str()), ("small", "2"));
        let values: Vec<String> = b
            .iter()
            .map(|x| match x.key.as_str() {
                "name" => "Sea".into(),
                "count" => " 3 ".into(),
                "loud" => "true".into(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(filled(&b, &values), json!({ "name": "Sea", "count": 3, "loud": true }));
        assert!(blanks(&Value::Null).is_empty());
    }
}
