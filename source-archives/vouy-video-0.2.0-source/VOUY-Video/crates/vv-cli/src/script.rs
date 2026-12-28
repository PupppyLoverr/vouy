//! Runs a list of tool calls from a file, so that a whole film can be written down and rendered again.
//!
//! ```json
//! {
//!   "about": "A short title film",
//!   "values": {"footage": "clips"},
//!   "steps": [
//!     {"tool": "project_create", "args": {"name": "Demo", "discard": true}},
//!     {"tool": "media_import", "args": {"paths": ["${footage}"]}, "as": "files"},
//!     {"tool": "clip_add", "args": {"clips": [{"media": "${files.added.0.id}", "in": 2, "out": 6}]}}
//!   ]
//! }
//! ```

use crate::{clear, options, pairs, start, watch};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::time::Instant;

pub fn run(args: &[String]) -> Result<(), String> {
    let o = options(args, &["project", "from"], &["quiet", "results"], &[])?;
    let (file, words) = o.words.split_first().ok_or("Give a script.")?;
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let script: Value = serde_json::from_str(&text).map_err(|e| format!("{file} is not a valid script: {e}"))?;
    let mut known: Map<String, Value> = script["values"].as_object().cloned().unwrap_or_default();
    let here = std::path::absolute(file).ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    known.insert("here".into(), here.to_string_lossy().into_owned().into());
    known.extend(pairs(words)?);
    let app = start(o.value("project"))?;
    let steps = script["steps"].as_array().ok_or("The script has no steps.")?;
    for (i, step) in steps.iter().enumerate() {
        let tool = step["tool"].as_str().ok_or_else(|| format!("Step {} has no tool.", i + 1))?;
        let a = fill(step.get("args").unwrap_or(&Value::Null), &known).map_err(|e| format!("Step {} ({tool}): {e}", i + 1))?;
        let began = Instant::now();
        let r = app.call("user", tool, &if a.is_null() { Value::Object(Map::new()) } else { a }, &watch());
        clear();
        let say = r.content.iter().find_map(|c| if let vv_mcp::Content::Text(t) = c { Some(t.as_str()) } else { None }).unwrap_or("");
        if r.is_error {
            if step["optional"] == true {
                eprintln!("{:>3}  {tool}  skipped: {say}", i + 1);
                continue;
            }
            return Err(format!("Step {} ({tool}) failed: {say}", i + 1));
        }
        if let Some(path) = step["picture"].as_str() {
            let path = fill(&path.into(), &known)?;
            for c in &r.content {
                if let (vv_mcp::Content::Image(data, _), Some(p)) = (c, path.as_str()) {
                    std::fs::write(p, data).map_err(|e| format!("{p}: {e}"))?;
                }
            }
        }
        if let Some(name) = step["as"].as_str() {
            known.insert(name.into(), r.structured.clone().unwrap_or(Value::Null));
        }
        if o.is("results") {
            println!("{}", json!({ "step": i + 1, "tool": tool, "result": r.structured.unwrap_or_else(|| say.into()) }));
        }
        if !o.is("quiet") {
            eprintln!("{:>3}  {tool}  {:.1} s", i + 1, began.elapsed().as_secs_f64());
        }
    }
    Ok(())
}

/// Puts known values in place of `${name.path.0}`. A text that is only a reference takes the type of its value.
fn fill(v: &Value, known: &Map<String, Value>) -> Result<Value, String> {
    Ok(match v {
        Value::String(s) => {
            if let Some(key) = s.strip_prefix("${").and_then(|r| r.strip_suffix('}')).filter(|k| !k.contains('}')) {
                return look(key, known).cloned();
            }
            let mut out = String::new();
            let mut rest = s.as_str();
            while let Some(i) = rest.find("${") {
                let j = rest[i..].find('}').ok_or("a reference is not closed")?;
                out.push_str(&rest[..i]);
                match look(&rest[i + 2..i + j], known)? {
                    Value::String(t) => out.push_str(t),
                    other => out.push_str(&other.to_string()),
                }
                rest = &rest[i + j + 1..];
            }
            out.push_str(rest);
            out.into()
        }
        Value::Array(a) => a.iter().map(|x| fill(x, known)).collect::<Result<Vec<_>, _>>()?.into(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| Ok((k.clone(), fill(x, known)?))).collect::<Result<_, String>>()?),
        v => v.clone(),
    })
}

fn look<'a>(key: &str, known: &'a Map<String, Value>) -> Result<&'a Value, String> {
    let mut parts = key.split('.');
    let first = parts.next().unwrap_or("");
    let mut v = known.get(first).ok_or_else(|| format!("nothing is called '{first}'"))?;
    for p in parts {
        v = p.parse::<usize>().ok().and_then(|i| v.get(i)).or_else(|| v.get(p)).ok_or_else(|| format!("'{key}' has no value"))?;
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_keep_their_type() {
        let known = json!({ "a": { "list": [{ "id": 7 }] }, "dir": "/x" }).as_object().unwrap().clone();
        let v = fill(&json!({ "clip": "${a.list.0.id}", "path": "${dir}/f-${a.list.0.id}.mp4", "n": [1, "${dir}"] }), &known).unwrap();
        assert_eq!(v, json!({ "clip": 7, "path": "/x/f-7.mp4", "n": [1, "/x"] }));
        assert!(fill(&json!("${b}"), &known).is_err());
        assert!(fill(&json!("${a.list.3}"), &known).is_err());
    }
}
