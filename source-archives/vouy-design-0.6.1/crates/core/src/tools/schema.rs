//! Checks arguments against the same JSON schema that agents are shown.

use serde_json::Value;

use super::ToolError;

/// Checks `value`. `at` names it in messages, as in `steps[2].fill`.
pub fn check(value: &Value, schema: &Value, at: &str) -> Result<(), ToolError> {
    if let Some(options) = schema["anyOf"].as_array() {
        let mut same_type = options.iter().filter(|s| is_type(value, &s["type"]));
        return match (same_type.next(), same_type.next()) {
            (Some(only), None) => check(value, only, at),
            (Some(first), Some(second)) if check(value, first, at).is_err() => check(value, second, at),
            (Some(_), Some(_)) => Ok(()),
            (None, _) => Err(wrong(at, format!("must be {}", options.iter().map(what).collect::<Vec<_>>().join(" or ")))),
        };
    }
    if !is_type(value, &schema["type"]) {
        return Err(wrong(at, format!("must be {}", what(schema))));
    }
    match value {
        Value::String(text) => check_text(text, schema, at),
        Value::Number(_) => check_number(value, schema, at),
        Value::Array(items) => {
            let limit = |key: &str| schema[key].as_u64();
            let len = items.len() as u64;
            if limit("minItems").is_some_and(|min| len < min) || limit("maxItems").is_some_and(|max| len > max) {
                return Err(wrong(at, format!("must have {}", span(limit("minItems"), limit("maxItems"), "entries"))));
            }
            items.iter().enumerate().try_for_each(|(i, item)| check(item, &schema["items"], &format!("{at}[{i}]")))
        }
        Value::Object(fields) => {
            let known = schema["properties"].as_object();
            for (key, value) in fields {
                let path = if at.is_empty() { key.clone() } else { format!("{at}.{key}") };
                match known.and_then(|k| k.get(key)) {
                    Some(schema) => check(value, schema, &path)?,
                    None if schema["additionalProperties"] == false => {
                        let mut names: Vec<&str> = known.into_iter().flat_map(|k| k.keys()).map(String::as_str).collect();
                        names.sort_unstable();
                        return Err(ToolError(format!("\"{path}\" is not a known field. The fields here are {}.", names.join(", "))));
                    }
                    None => {}
                }
            }
            let required = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
            match required.into_iter().find(|key| !fields.contains_key(*key)) {
                Some(key) if at.is_empty() => Err(ToolError(format!("\"{key}\" is missing."))),
                Some(key) => Err(ToolError(format!("\"{at}.{key}\" is missing."))),
                None => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

fn wrong(at: &str, message: String) -> ToolError {
    if at.is_empty() { ToolError(format!("The arguments {message}.")) } else { ToolError(format!("\"{at}\" {message}.")) }
}

fn check_text(text: &str, schema: &Value, at: &str) -> Result<(), ToolError> {
    if let Some(allowed) = schema["enum"].as_array()
        && !allowed.iter().any(|a| a == text)
    {
        let names: Vec<&str> = allowed.iter().filter_map(Value::as_str).collect();
        return Err(wrong(at, format!("must be one of {}", names.join(", "))));
    }
    let len = text.chars().count() as u64;
    let (min, max) = (schema["minLength"].as_u64(), schema["maxLength"].as_u64());
    if min.is_some_and(|min| len < min) || max.is_some_and(|max| len > max) {
        return Err(wrong(at, format!("must have {}", span(min, max, "characters"))));
    }
    Ok(())
}

fn check_number(value: &Value, schema: &Value, at: &str) -> Result<(), ToolError> {
    let number = value.as_f64().unwrap_or(f64::INFINITY);
    let (min, max) = (schema["minimum"].as_f64(), schema["maximum"].as_f64());
    if number.is_finite() && min.is_none_or(|min| number >= min) && max.is_none_or(|max| number <= max) {
        return Ok(());
    }
    Err(wrong(
        at,
        match (min, max) {
            (Some(min), Some(max)) => format!("must be from {min} to {max}"),
            (Some(min), None) => format!("must be at least {min}"),
            _ => "is too large".into(),
        },
    ))
}

fn span(min: Option<u64>, max: Option<u64>, unit: &str) -> String {
    match (min, max) {
        (Some(min), Some(max)) if min == max => format!("{min} {unit}"),
        (Some(min), Some(max)) => format!("{min} to {max} {unit}"),
        (Some(min), None) => format!("at least {min} {unit}"),
        (None, max) => format!("at most {} {unit}", max.unwrap_or_default()),
    }
}

fn is_type(value: &Value, kind: &Value) -> bool {
    match kind.as_str() {
        Some("object") => value.is_object(),
        Some("array") => value.is_array(),
        Some("string") => value.is_string(),
        Some("boolean") => value.is_boolean(),
        Some("number") => value.is_number(),
        Some("integer") => value.is_u64() || value.is_i64(),
        _ => false,
    }
}

fn what(schema: &Value) -> &'static str {
    match schema["type"].as_str() {
        Some("object") => "an object",
        Some("array") => "a list",
        Some("string") => "a text",
        Some("boolean") => "true or false",
        Some("integer") => "a whole number",
        _ => "a number",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn messages_name_the_field_and_the_rule() {
        let schema = json!({
            "type": "object", "required": ["a"], "additionalProperties": false,
            "properties": {
                "a": {"type": "integer", "minimum": 1, "maximum": 9},
                "kind": {"type": "string", "enum": ["x", "y"]},
                "list": {"type": "array", "minItems": 1, "maxItems": 2, "items": {"type": "object", "properties": {"n": {"type": "number", "minimum": 0}}, "required": ["n"]}},
                "either": {"anyOf": [{"type": "integer"}, {"type": "string", "maxLength": 3}]},
            }
        });
        let error = |v: Value| check(&v, &schema, "").unwrap_err().to_string();
        assert!(check(&json!({"a": 1, "kind": "x", "list": [{"n": 0.5}], "either": "abc"}), &schema, "").is_ok());
        assert_eq!(error(json!({})), "\"a\" is missing.");
        assert_eq!(error(json!([])), "The arguments must be an object.");
        assert_eq!(error(json!({"a": 1, "b": 1})), "\"b\" is not a known field. The fields here are a, either, kind, list.");
        assert_eq!(error(json!({"a": 1.5})), "\"a\" must be a whole number.");
        assert_eq!(error(json!({"a": 10})), "\"a\" must be from 1 to 9.");
        assert_eq!(error(json!({"a": 1, "kind": "z"})), "\"kind\" must be one of x, y.");
        assert_eq!(error(json!({"a": 1, "list": []})), "\"list\" must have 1 to 2 entries.");
        assert_eq!(error(json!({"a": 1, "list": [{}]})), "\"list[0].n\" is missing.");
        assert_eq!(error(json!({"a": 1, "list": [{"n": -1}]})), "\"list[0].n\" must be at least 0.");
        assert_eq!(error(json!({"a": 1, "either": "abcd"})), "\"either\" must have at most 3 characters.");
        assert_eq!(error(json!({"a": 1, "either": null})), "\"either\" must be a whole number or a text.");
    }
}
