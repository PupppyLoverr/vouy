//! Changes one field of a JSON file and leaves every other byte: comments, order, spaces, and fields this app does not know.

use serde_json::{Map, Value};
use std::ops::Range;

/// Why a file cannot be changed.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Trouble {
    /// It has a mistake in this line.
    Broken(usize),
    /// It is written in a way that this app does not change by itself.
    Shape(String),
}

type Result<T> = std::result::Result<T, Trouble>;

struct Member {
    key: String,
    start: usize,
    value: Range<usize>,
    node: Node,
    comma: Option<usize>,
}

enum Node {
    Object { open: usize, close: usize, members: Vec<Member> },
    List(Vec<Node>),
    Plain(Value),
}

impl Node {
    fn value(&self) -> Value {
        match self {
            Node::Object { members, .. } => members.iter().map(|m| (m.key.clone(), m.node.value())).collect::<Map<_, _>>().into(),
            Node::List(list) => list.iter().map(Node::value).collect(),
            Node::Plain(value) => value.clone(),
        }
    }
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Self {
        Reader { text, at: if text.starts_with('\u{feff}') { 3 } else { 0 }, depth: 0 }
    }

    fn broken<T>(&self) -> Result<T> {
        Err(Trouble::Broken(self.text[..self.at.min(self.text.len())].matches('\n').count() + 1))
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn skip(&mut self) -> Result<()> {
        loop {
            let rest = &self.text[self.at..];
            if rest.starts_with("//") {
                self.at += rest.find('\n').unwrap_or(rest.len());
            } else if rest.starts_with("/*") {
                match rest.find("*/") {
                    Some(end) => self.at += end + 2,
                    None => return self.broken(),
                }
            } else if self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
                self.at += 1;
            } else {
                return Ok(());
            }
        }
    }

    fn string(&mut self) -> Result<String> {
        let start = self.at;
        self.at += 1;
        while let Some(c) = self.peek() {
            match c {
                b'"' => {
                    self.at += 1;
                    return serde_json::from_str(&self.text[start..self.at]).or_else(|_| self.broken());
                }
                b'\\' => self.at += 2,
                b'\n' => break,
                _ => self.at += 1,
            }
        }
        self.broken()
    }

    fn value(&mut self) -> Result<(Range<usize>, Node)> {
        let start = self.at;
        self.depth += 1;
        if self.depth > 100 {
            return Err(Trouble::Shape("it is nested too deeply".into()));
        }
        let node = match self.peek() {
            Some(b'{') => self.object()?,
            Some(b'[') => {
                self.at += 1;
                let mut list = vec![];
                loop {
                    self.skip()?;
                    if self.peek() == Some(b']') {
                        break;
                    }
                    list.push(self.value()?.1);
                    self.skip()?;
                    match self.peek() {
                        Some(b',') => self.at += 1,
                        Some(b']') => {}
                        _ => return self.broken(),
                    }
                }
                self.at += 1;
                Node::List(list)
            }
            Some(b'"') => Node::Plain(self.string()?.into()),
            _ => {
                while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.')) {
                    self.at += 1;
                }
                match serde_json::from_str(&self.text[start..self.at]) {
                    Ok(value) => Node::Plain(value),
                    Err(_) => return self.broken(),
                }
            }
        };
        self.depth -= 1;
        Ok((start..self.at, node))
    }

    fn object(&mut self) -> Result<Node> {
        let open = self.at;
        self.at += 1;
        let mut members: Vec<Member> = vec![];
        loop {
            self.skip()?;
            let start = self.at;
            match self.peek() {
                Some(b'}') => break,
                Some(b'"') => {}
                _ => return self.broken(),
            }
            let key = self.string()?;
            self.skip()?;
            if self.peek() != Some(b':') {
                return self.broken();
            }
            self.at += 1;
            self.skip()?;
            let (value, node) = self.value()?;
            self.skip()?;
            let comma = (self.peek() == Some(b',')).then_some(self.at);
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {}
                _ => return self.broken(),
            }
            members.push(Member { key, start, value, node, comma });
        }
        let close = self.at;
        self.at += 1;
        Ok(Node::Object { open, close, members })
    }
}

/// The whole file. None when it holds nothing.
fn read(text: &str) -> Result<Option<Node>> {
    let mut reader = Reader::new(text);
    reader.skip()?;
    if reader.at == text.len() {
        return Ok(None);
    }
    if reader.peek() != Some(b'{') {
        return Err(Trouble::Shape("it does not start with {".into()));
    }
    let (_, node) = reader.value()?;
    reader.skip()?;
    if reader.at == text.len() { Ok(Some(node)) } else { reader.broken() }
}

fn one<'n>(members: &'n [Member], key: &str) -> Result<Option<(usize, &'n Member)>> {
    let mut found = members.iter().enumerate().filter(|(_, m)| m.key == key);
    let first = found.next();
    if found.next().is_some() { Err(Trouble::Shape(format!("it has \"{key}\" twice"))) } else { Ok(first) }
}

/// The value at a path, or None when it is not there.
pub(super) fn get(text: &str, path: &[&str]) -> Result<Option<Value>> {
    let Some(root) = read(text)? else { return Ok(None) };
    let mut node = &root;
    for key in path {
        let Node::Object { members, .. } = node else { return Ok(None) };
        let Some((_, member)) = one(members, key)? else { return Ok(None) };
        node = &member.node;
    }
    Ok(Some(node.value()))
}

struct Style {
    unit: String,
    line: &'static str,
}

impl Style {
    fn of(text: &str, root: Option<&Node>) -> Style {
        let line = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let first = match root {
            Some(Node::Object { members, .. }) => members.first().map(|m| indent_at(text, m.start)),
            _ => None,
        };
        Style { unit: first.filter(|u| !u.is_empty()).unwrap_or("  ").to_owned(), line }
    }

    /// A value over several lines. Lists of plain values stay in one line.
    fn write(&self, value: &Value, indent: &str) -> String {
        match value {
            Value::Object(map) if !map.is_empty() => {
                let inner = format!("{indent}{}", self.unit);
                let fields: Vec<String> = map.iter().map(|(k, v)| format!("{inner}{}: {}", Value::from(k.as_str()), self.write(v, &inner))).collect();
                format!("{{{nl}{}{nl}{indent}}}", fields.join(&format!(",{}", self.line)), nl = self.line)
            }
            Value::Array(list) => format!("[{}]", list.iter().map(|v| self.write(v, indent)).collect::<Vec<_>>().join(", ")),
            other => other.to_string(),
        }
    }
}

/// The spaces in front of the line that holds this place.
fn indent_at(text: &str, at: usize) -> &str {
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let line = &text[start..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

fn nested(path: &[&str], value: &Value) -> Value {
    path.iter().rev().fold(value.clone(), |inner, key| Value::Object(Map::from_iter([((*key).to_owned(), inner)])))
}

/// Sets the field at a path and makes the objects on the way.
pub(super) fn set(text: &str, path: &[&str], value: &Value) -> Result<String> {
    let root = read(text)?;
    let style = Style::of(text, root.as_ref());
    let Some(mut node) = root else {
        let start = text.trim_end().len();
        let gap = if text[..start].trim_start_matches('\u{feff}').is_empty() { "" } else { style.line };
        return Ok(format!("{}{gap}{}{}", &text[..start], style.write(&nested(path, value), ""), style.line));
    };
    for (i, key) in path.iter().enumerate() {
        let Node::Object { open, close, members } = node else { return Err(Trouble::Shape(format!("\"{}\" is not a list of fields", path[i.saturating_sub(1)]))) };
        let Some((at, member)) = one(&members, key)? else {
            return Ok(insert(text, open, close, &members, key, &nested(&path[i + 1..], value), &style));
        };
        if i + 1 == path.len() || matches!(member.node, Node::Plain(Value::Null)) {
            let new = style.write(&nested(&path[i + 1..], value), indent_at(text, member.start));
            return Ok(format!("{}{new}{}", &text[..member.value.start], &text[member.value.end..]));
        }
        node = members.into_iter().nth(at).map_or(Node::Plain(Value::Null), |m| m.node);
    }
    Ok(text.to_owned())
}

/// Puts a field at the start of an object, where no comma of the file has to move.
fn insert(text: &str, open: usize, close: usize, members: &[Member], key: &str, value: &Value, style: &Style) -> String {
    let name = Value::from(key);
    let flat = match members.first() {
        Some(first) => !text[open..first.start].contains('\n'),
        // Inside a file that is one line as a whole.
        None => open > 0 && !text.trim_end().contains('\n'),
    };
    if flat {
        return format!("{}{name}: {value}{}{}", &text[..=open], if members.is_empty() { "" } else { "," }, &text[open + 1..]);
    }
    // After a comment that stands behind the bracket.
    let mut at = open + 1;
    let behind = text[at..].trim_start_matches([' ', '\t']);
    if behind.starts_with("//") {
        at = text.len() - behind.len() + behind.find(['\r', '\n']).unwrap_or(behind.len());
    } else if behind.starts_with("/*") {
        at = text.len() - behind.len() + behind.find("*/").map_or(behind.len(), |n| n + 2);
    }
    let around = indent_at(text, open);
    let indent = members.first().map_or_else(|| format!("{around}{}", style.unit), |m| indent_at(text, m.start).to_owned());
    let field = format!("{}{indent}{name}: {}", style.line, style.write(value, &indent));
    let end = match (members.is_empty(), text[at..close].contains('\n')) {
        (false, _) => ",".to_owned(),
        (true, true) => String::new(),
        (true, false) => format!("{}{around}", style.line),
    };
    format!("{}{field}{end}{}", &text[..at], &text[at..])
}

/// Takes the field at a path out. Nothing else changes.
pub(super) fn remove(text: &str, path: &[&str]) -> Result<String> {
    let Some(mut node) = read(text)? else { return Ok(text.to_owned()) };
    for (i, key) in path.iter().enumerate() {
        let Node::Object { open, close, members } = node else { return Ok(text.to_owned()) };
        let Some((at, member)) = one(&members, key)? else { return Ok(text.to_owned()) };
        if i + 1 < path.len() {
            node = members.into_iter().nth(at).map_or(Node::Plain(Value::Null), |m| m.node);
            continue;
        }
        let from = text[..member.start].trim_end().len();
        if members.len() == 1 {
            let behind = member.comma.map_or(member.value.end, |c| c + 1);
            let empty = from == open + 1 && text[behind..close].trim().is_empty();
            return Ok(format!("{}{}", &text[..from], &text[if empty { close } else { behind }..]));
        }
        return Ok(match (member.comma, at.checked_sub(1).and_then(|n| members[n].comma)) {
            (Some(comma), _) => format!("{}{}", &text[..from], &text[comma + 1..]),
            (None, Some(before)) if before + 1 == from => format!("{}{}", &text[..before], &text[member.value.end..]),
            (None, Some(before)) => format!("{}{}{}", &text[..before], &text[before + 1..from], &text[member.value.end..]),
            (None, None) => format!("{}{}", &text[..from], &text[member.value.end..]),
        });
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry() -> Value {
        json!({"args": ["mcp"], "command": "/opt/vouy-video"})
    }

    const PATH: &[&str] = &["mcpServers", "vouy-video"];

    #[test]
    fn a_new_field_leaves_the_rest_of_the_file() {
        let zed = "// Zed settings\n// see the docs\n{\n    \"theme\": \"One Dark\", // evening\n    /* servers */\n    \"mcpServers\": {\n        // mine\n        \"other\": { \"command\": \"x\", },\n    },\n    \"tab_size\": 4,\n}\n";
        let new = set(zed, PATH, &entry()).unwrap();
        assert_eq!(
            new,
            "// Zed settings\n// see the docs\n{\n    \"theme\": \"One Dark\", // evening\n    /* servers */\n    \"mcpServers\": {\n        \"vouy-video\": {\n            \"args\": [\"mcp\"],\n            \"command\": \"/opt/vouy-video\"\n        },\n        // mine\n        \"other\": { \"command\": \"x\", },\n    },\n    \"tab_size\": 4,\n}\n"
        );
        assert_eq!(remove(&new, PATH).unwrap(), zed);
        assert_eq!(get(&new, PATH).unwrap(), Some(entry()));
        assert_eq!(get(&new, &["mcpServers", "other", "command"]).unwrap(), Some(json!("x")));
        assert_eq!(get(&new, &["mcpServers", "none"]).unwrap(), None);
    }

    #[test]
    fn every_kind_of_file_comes_back_as_it_was() {
        for old in [
            "{\"a\":1,\"mcpServers\":{\"b\":{\"command\":\"y\"}}}",
            "{ \"mcpServers\": { \"b\": {} }, \"a\": [1, {\"mcpServers\": 2}] }",
            "{\r\n\t\"mcpServers\": {\r\n\t\t\"b\": {\"url\": \"https://x/{y}//z\"}\r\n\t},\r\n\t\"a\": \"\\\"{\"\r\n}",
            "{\n  \"mcpServers\": { // none, really\n    \"b\": 1\n  }\n}\n",
            "\u{feff}{\n  \"mcpServers\": {},\n  \"a\": null\n}\n",
        ] {
            let new = set(old, PATH, &entry()).unwrap();
            assert_eq!(get(&new, PATH).unwrap(), Some(entry()), "{new}");
            assert_eq!(remove(&new, PATH).unwrap(), old, "{new}");
            assert_eq!(old.contains("\r\n"), new.contains("\r\n"));
            assert!(!new.replace("\r\n", "").contains('\n') || !old.contains("\r\n"), "mixed line ends in {new:?}");
        }
        // The list itself stays, empty, when it was made for this entry.
        for (old, left) in [("{\n  \"a\": 1\n}\n", "{\n  \"mcpServers\": {},\n  \"a\": 1\n}\n"), ("{}", "{\n  \"mcpServers\": {}\n}"), ("", "{\n  \"mcpServers\": {}\n}\n")] {
            let new = set(old, PATH, &entry()).unwrap();
            assert_eq!(remove(&new, PATH).unwrap(), left, "{new}");
            assert!(serde_json::from_str::<Value>(&new).is_ok(), "{new}");
        }
        assert_eq!(set("{\"mcpServers\": null}", PATH, &json!(1)).unwrap(), "{\"mcpServers\": {\n  \"vouy-video\": 1\n}}");
        assert_eq!(set("{\"a\":{}}", &["a", "b"], &json!(1)).unwrap(), "{\"a\":{\"b\": 1}}");
    }

    #[test]
    fn single_fields_change_in_place() {
        let old = "{\n  \"mcpServers\": {\n    \"vouy-video\": {\n      \"command\": \"/old\", // moved\n      \"disabled\": false,\n      \"env\": { \"LANG\": \"de\" }\n    }\n  }\n}\n";
        let new = set(old, &["mcpServers", "vouy-video", "command"], &json!("/new")).unwrap();
        let new = set(&new, &["mcpServers", "vouy-video", "env", "KEY"], &json!("k")).unwrap();
        assert_eq!(new, old.replace("/old", "/new").replace("{ \"LANG\"", "{\"KEY\": \"k\", \"LANG\""));
    }

    #[test]
    fn the_last_field_goes_with_the_comma_before_it() {
        for (old, left) in [
            ("{\n  \"a\": 1,\n  \"b\": 2\n}", "{\n  \"a\": 1\n}"),
            ("{\n  \"a\": 1, // one\n  \"b\": 2\n}", "{\n  \"a\": 1 // one\n}"),
            ("{\n  \"b\": 2,\n  \"a\": 1\n}", "{\n  \"a\": 1\n}"),
            ("{\n  // about b\n  \"b\": 2\n}", "{\n  // about b\n}"),
            ("{\"b\": 2}", "{}"),
        ] {
            assert_eq!(remove(old, &["b"]).unwrap(), left);
        }
        assert_eq!(remove("{\"a\": 1}", &["b"]).unwrap(), "{\"a\": 1}");
    }

    #[test]
    fn a_file_with_a_mistake_is_left_alone() {
        for (text, line) in [("{\n  \"a\": 1\n  \"b\": 2\n}", 3), ("{\n\"a\": tru\n}", 2), ("{\"a\": \"x\n\"}", 1), ("{} {}", 1), ("{\n/* open", 2), ("{\"a\": [1 2]}", 1)] {
            assert_eq!(set(text, PATH, &entry()), Err(Trouble::Broken(line)), "{text}");
        }
        for text in ["[]", "{\"mcpServers\": []}", "{\"mcpServers\": \"x\"}", "{\"mcpServers\": {}, \"mcpServers\": {}}"] {
            assert!(matches!(set(text, PATH, &entry()), Err(Trouble::Shape(_))), "{text}");
        }
        assert!(matches!(set(&"{\"a\":".repeat(100_000), PATH, &entry()), Err(Trouble::Shape(_))));
    }
}
