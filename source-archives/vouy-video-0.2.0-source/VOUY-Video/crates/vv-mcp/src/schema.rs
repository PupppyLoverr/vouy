//! Checks values against the part of JSON Schema 2020-12 that tool definitions use. The messages are written for the model that
//! made the call: they name the field, say what was expected and what arrived.
//!
//! Understood: type, enum, const, properties, required, additionalProperties, patternProperties, propertyNames, dependentRequired,
//! min/maxProperties, items, prefixItems, min/maxItems, uniqueItems, min/maxLength, pattern, minimum, maximum, exclusive bounds,
//! multipleOf, allOf, anyOf, oneOf, not, if/then/else, and `$ref` inside the same schema. Other keywords are ignored. A `$ref` to
//! another document is never fetched and accepts anything.

use crate::Tool;
use crate::rpc::clip;
use serde_json::{Map, Value};
use std::collections::HashSet;

const MAX_PROBLEMS: usize = 6;
const MAX_VISITS: u32 = 500_000;

/// Checks `value` and describes up to six problems, one per line.
pub fn validate(schema: &Value, value: &Value) -> Result<(), String> {
    let problems = check(schema, value, "the value");
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n")) }
}

pub(crate) fn check(schema: &Value, value: &Value, whole: &str) -> Vec<String> {
    let mut checker = Checker { root: schema, visits: 0 };
    let mut found = Vec::new();
    checker.check(schema, value, &Path::Root(whole), 0, &mut found);
    if checker.visits >= MAX_VISITS {
        return vec![format!("{whole} is too large to check. Send less in one call.")];
    }
    let more = found.len().saturating_sub(MAX_PROBLEMS);
    let mut lines: Vec<String> = found.into_iter().take(MAX_PROBLEMS).map(|p| p.text).collect();
    if more > 0 {
        lines.push(format!("and {more} more"));
    }
    lines
}

enum Path<'a> {
    Root(&'a str),
    Key(&'a Path<'a>, &'a str),
    Index(&'a Path<'a>, usize),
}

impl Path<'_> {
    fn raw(&self) -> String {
        match self {
            Path::Root(_) => String::new(),
            Path::Key(parent, key) => {
                let parent = parent.raw();
                if parent.is_empty() { (*key).to_owned() } else { format!("{parent}.{key}") }
            }
            Path::Index(parent, at) => format!("{}[{at}]", parent.raw()),
        }
    }

    fn show(&self) -> String {
        match self {
            Path::Root(name) => (*name).to_owned(),
            _ => format!("`{}`", self.raw()),
        }
    }
}

struct Problem {
    text: String,
    /// The value itself has the wrong type, so this branch of a choice is not the one that was meant.
    wrong_type: bool,
}

struct Checker<'s> {
    root: &'s Value,
    visits: u32,
}

impl<'s> Checker<'s> {
    fn passes(&mut self, schema: &'s Value, value: &Value, depth: u32) -> bool {
        let mut found = Vec::new();
        self.check(schema, value, &Path::Root(""), depth, &mut found);
        found.is_empty()
    }

    fn check(&mut self, schema: &'s Value, value: &Value, path: &Path, depth: u32, out: &mut Vec<Problem>) {
        self.visits += 1;
        if self.visits >= MAX_VISITS || depth > 96 {
            return;
        }
        let mut say = |text: String| out.push(Problem { text, wrong_type: false });
        let schema = match schema {
            Value::Object(map) => map,
            Value::Bool(false) => return say(format!("{} is not allowed", path.show())),
            _ => return,
        };
        if !type_allows(schema, value) {
            let hint = type_hint(schema, value);
            let text = format!("{} must be {}, got {}{hint}", path.show(), describe(schema), describe_value(value));
            return out.push(Problem { text, wrong_type: true });
        }
        if let Some(options) = schema.get("enum").and_then(Value::as_array)
            && !options.iter().any(|o| same(o, value))
        {
            let hint = value.as_str().and_then(|v| closest(v, options.iter().filter_map(Value::as_str))).map(|c| format!(". Did you mean \"{c}\"?"));
            return say(format!("{} must be {}, got {}{}", path.show(), list_values(options), describe_value(value), hint.unwrap_or_default()));
        }
        if let Some(only) = schema.get("const")
            && !same(only, value)
        {
            return say(format!("{} must be {}, got {}", path.show(), literal(only), describe_value(value)));
        }
        match value {
            Value::Number(_) => check_number(schema, value, path, out),
            Value::String(text) => check_string(schema, text, path, out),
            Value::Array(items) => self.check_array(schema, items, path, depth, out),
            Value::Object(map) => self.check_object(schema, map, path, depth, out),
            _ => {}
        }
        if let Some(target) = schema.get("$ref").and_then(Value::as_str).and_then(|r| self.resolve(r)) {
            self.check(target, value, path, depth + 1, out);
        }
        for part in schema.get("allOf").and_then(Value::as_array).into_iter().flatten() {
            self.check(part, value, path, depth + 1, out);
        }
        if let Some(branches) = schema.get("anyOf").and_then(Value::as_array) {
            self.check_choice(branches, false, value, path, depth, out);
        }
        if let Some(branches) = schema.get("oneOf").and_then(Value::as_array) {
            self.check_choice(branches, true, value, path, depth, out);
        }
        if let Some(banned) = schema.get("not")
            && self.passes(banned, value, depth + 1)
        {
            out.push(Problem { text: format!("{} has a value that is not allowed: {}", path.show(), describe_value(value)), wrong_type: false });
        }
        if let Some(condition) = schema.get("if") {
            let branch = if self.passes(condition, value, depth + 1) { "then" } else { "else" };
            if let Some(branch) = schema.get(branch) {
                self.check(branch, value, path, depth + 1, out);
            }
        }
    }

    fn check_array(&mut self, schema: &'s Map<String, Value>, items: &[Value], path: &Path, depth: u32, out: &mut Vec<Problem>) {
        let mut say = |text: String| out.push(Problem { text, wrong_type: false });
        let count = items.len() as u64;
        if let Some(min) = schema.get("minItems").and_then(Value::as_u64).filter(|m| count < *m) {
            say(format!("{} needs at least {}, got {count}", path.show(), plural(min, "item")));
        }
        if let Some(max) = schema.get("maxItems").and_then(Value::as_u64).filter(|m| count > *m) {
            say(format!("{} can have at most {}, got {count}", path.show(), plural(max, "item")));
        }
        if schema.get("uniqueItems") == Some(&Value::Bool(true)) {
            let mut seen = HashSet::new();
            if let Some(double) = items.iter().find(|i| !seen.insert(i.to_string())) {
                say(format!("{} must not repeat an item, but {} appears twice", path.show(), describe_value(double)));
            }
        }
        let fixed = schema.get("prefixItems").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let rest = schema.get("items");
        for (at, item) in items.iter().enumerate() {
            if let Some(schema) = fixed.get(at).or(rest) {
                self.check(schema, item, &Path::Index(path, at), depth + 1, out);
                if out.len() > 40 {
                    return;
                }
            }
        }
    }

    fn check_object(&mut self, schema: &'s Map<String, Value>, map: &Map<String, Value>, path: &Path, depth: u32, out: &mut Vec<Problem>) {
        let properties = schema.get("properties").and_then(Value::as_object);
        let mut missing = Vec::new();
        for name in schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if !map.contains_key(name) {
                missing.push(name);
                let field = properties.and_then(|p| p.get(name)).and_then(Value::as_object);
                let expected = field.map(|f| format!(": {}{}", describe(f), purpose(f))).unwrap_or_default();
                out.push(Problem { text: format!("{} is missing{expected}", Path::Key(path, name).show()), wrong_type: false });
            }
        }
        for (name, needed) in schema.get("dependentRequired").and_then(Value::as_object).into_iter().flatten() {
            if map.contains_key(name) {
                for other in needed.as_array().into_iter().flatten().filter_map(Value::as_str).filter(|o| !map.contains_key(*o)) {
                    let text = format!("{} is needed together with {}", Path::Key(path, other).show(), Path::Key(path, name).show());
                    out.push(Problem { text, wrong_type: false });
                }
            }
        }
        let count = map.len() as u64;
        if let Some(min) = schema.get("minProperties").and_then(Value::as_u64).filter(|m| count < *m) {
            out.push(Problem { text: format!("{} needs at least {}", path.show(), plural(min, "field")), wrong_type: false });
        }
        if let Some(max) = schema.get("maxProperties").and_then(Value::as_u64).filter(|m| count > *m) {
            out.push(Problem { text: format!("{} can have at most {}, got {count}", path.show(), plural(max, "field")), wrong_type: false });
        }
        let patterns: Vec<(regex_lite::Regex, &'s Value)> = schema
            .get("patternProperties")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(pattern, schema)| Some((regex_lite::Regex::new(pattern).ok()?, schema)))
            .collect();
        for (name, value) in map {
            let here = Path::Key(path, name);
            if let Some(schema) = schema.get("propertyNames") {
                self.check(schema, &Value::String(name.clone()), &Path::Root(&format!("the name {}", here.show())), depth + 1, out);
            }
            let mut known = false;
            if let Some(schema) = properties.and_then(|p| p.get(name)) {
                known = true;
                self.check(schema, value, &here, depth + 1, out);
            }
            for (_, schema) in patterns.iter().filter(|(pattern, _)| pattern.is_match(name)) {
                known = true;
                self.check(schema, value, &here, depth + 1, out);
            }
            match schema.get("additionalProperties") {
                Some(Value::Bool(false)) if !known => {
                    let names: Vec<&str> = properties.map(|p| p.keys().map(String::as_str).collect()).unwrap_or_default();
                    let free = names.iter().copied().filter(|n| !map.contains_key(*n) || missing.contains(n));
                    let hint = match closest(name, free) {
                        Some(near) => format!(". Did you mean `{near}`?"),
                        None if names.is_empty() => ". No fields are allowed here".into(),
                        None => format!(". Known: {}", clip(&names.join(", "), 400)),
                    };
                    out.push(Problem { text: format!("{} is not a known field{hint}", here.show()), wrong_type: false });
                }
                Some(schema) if !known => self.check(schema, value, &here, depth + 1, out),
                _ => {}
            }
            if out.len() > 40 {
                return;
            }
        }
    }

    fn check_choice(&mut self, branches: &'s [Value], exactly_one: bool, value: &Value, path: &Path, depth: u32, out: &mut Vec<Problem>) {
        let mut matching = 0;
        let mut failures = Vec::new();
        for branch in branches {
            let mut found = Vec::new();
            self.check(branch, value, path, depth + 1, &mut found);
            if found.is_empty() {
                matching += 1;
                if !exactly_one {
                    return;
                }
            } else {
                failures.push((branch, found));
            }
        }
        let mut say = |text: String| out.push(Problem { text, wrong_type: false });
        match matching {
            1 => return,
            0 => {}
            n => return say(format!("{} fits {n} of the possible forms, but must fit exactly one", path.show())),
        }
        // A choice of tagged objects: the tag decides which branch was meant.
        if let Value::Object(map) = value
            && let Some((tag, names)) = self.tag(branches)
        {
            let here = Path::Key(path, tag);
            let Some(given) = map.get(tag) else {
                return say(format!("{} is missing: {}", here.show(), list_values(&names)));
            };
            return match names.iter().position(|n| n == given) {
                Some(at) => out.extend(failures.into_iter().find(|(b, _)| std::ptr::eq(*b, &branches[at])).map(|(_, found)| found).unwrap_or_default()),
                None => {
                    let hint = given.as_str().and_then(|g| closest(g, names.iter().filter_map(Value::as_str))).map(|c| format!(". Did you mean \"{c}\"?"));
                    say(format!("{} must be {}, got {}{}", here.show(), list_values(&names), describe_value(given), hint.unwrap_or_default()));
                }
            };
        }
        if failures.iter().all(|(_, found)| found.iter().any(|p| p.wrong_type) && found.len() == 1) {
            let mut kinds: Vec<String> = Vec::new();
            for (branch, _) in &failures {
                let kind = self.follow(branch).and_then(Value::as_object).map(describe).unwrap_or_default();
                if !kind.is_empty() && !kinds.contains(&kind) {
                    kinds.push(kind);
                }
            }
            return say(format!("{} must be {}, got {}", path.show(), kinds.join(" or "), describe_value(value)));
        }
        let score = |found: &[Problem]| found.len() + if found.iter().any(|p| p.wrong_type) { 100 } else { 0 };
        if let Some((_, found)) = failures.into_iter().min_by_key(|(_, found)| score(found)) {
            out.extend(found);
        }
    }

    /// The field that tells tagged objects apart, with its value in each branch.
    fn tag(&self, branches: &'s [Value]) -> Option<(&'s str, Vec<Value>)> {
        let fields = |branch: &'s Value| self.follow(branch)?.get("properties")?.as_object();
        let fixed = |field: &Value| {
            let one = field.get("enum").and_then(Value::as_array).filter(|e| e.len() == 1).map(|e| e[0].clone());
            field.get("const").cloned().or(one).filter(Value::is_string)
        };
        let first = fields(branches.first()?)?;
        first.iter().filter(|(_, field)| fixed(field).is_some()).find_map(|(tag, _)| {
            let names: Option<Vec<Value>> = branches.iter().map(|b| fields(b)?.get(tag).and_then(fixed)).collect();
            Some((tag.as_str(), names?))
        })
    }

    fn follow(&self, schema: &'s Value) -> Option<&'s Value> {
        let mut at = schema;
        for _ in 0..16 {
            match at.get("$ref").and_then(Value::as_str) {
                Some(target) => at = self.resolve(target)?,
                None => return Some(at),
            }
        }
        None
    }

    fn resolve(&self, target: &str) -> Option<&'s Value> {
        let pointer = target.strip_prefix('#')?;
        if pointer.is_empty() || pointer.starts_with('/') {
            return self.root.pointer(&pointer.replace("%25", "%").replace("%24", "$"));
        }
        let anchor = |s: &&Value| s.get("$anchor").and_then(Value::as_str) == Some(pointer);
        self.root.get("$defs")?.as_object()?.values().find(anchor)
    }
}

fn check_number(schema: &Map<String, Value>, value: &Value, path: &Path, out: &mut Vec<Problem>) {
    let Some(number) = value.as_f64() else { return };
    let bound = |name: &str| schema.get(name).and_then(Value::as_f64);
    let low = bound("minimum").is_some_and(|m| number < m) || bound("exclusiveMinimum").is_some_and(|m| number <= m);
    let high = bound("maximum").is_some_and(|m| number > m) || bound("exclusiveMaximum").is_some_and(|m| number >= m);
    let step = bound("multipleOf").filter(|s| *s > 0.0 && ((number / s) - (number / s).round()).abs() > 1e-9);
    if low || high {
        out.push(Problem { text: format!("{} must be {}, got {value}", path.show(), describe(schema)), wrong_type: false });
    }
    if let Some(step) = step {
        out.push(Problem { text: format!("{} must be a multiple of {step}, got {value}", path.show()), wrong_type: false });
    }
}

fn check_string(schema: &Map<String, Value>, text: &str, path: &Path, out: &mut Vec<Problem>) {
    let mut say = |text: String| out.push(Problem { text, wrong_type: false });
    let min = schema.get("minLength").and_then(Value::as_u64);
    let max = schema.get("maxLength").and_then(Value::as_u64);
    if min.is_some() || max.is_some() {
        let length = text.chars().count() as u64;
        if let Some(min) = min.filter(|m| length < *m) {
            say(if min == 1 { format!("{} must not be empty", path.show()) } else { format!("{} needs at least {min} characters, got {length}", path.show()) });
        }
        if let Some(max) = max.filter(|m| length > *m) {
            say(format!("{} can have at most {}, got {length}", path.show(), plural(max, "character")));
        }
    }
    if let Some(pattern) = schema.get("pattern").and_then(Value::as_str)
        && regex_lite::Regex::new(pattern).is_ok_and(|r| !r.is_match(text))
    {
        say(format!("{} must match the pattern {pattern}{}, got \"{}\"", path.show(), purpose(schema), clip(text, 60)));
    }
}

fn types(schema: &Map<String, Value>) -> Vec<&str> {
    match schema.get("type") {
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    }
}

fn type_allows(schema: &Map<String, Value>, value: &Value) -> bool {
    let types = types(schema);
    types.is_empty()
        || types.iter().any(|t| match *t {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "number" => value.is_number(),
            "integer" => value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|f| f.fract() == 0.0),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => true,
        })
}

fn type_hint(schema: &Map<String, Value>, value: &Value) -> &'static str {
    let Value::String(text) = value else { return "" };
    let types = types(schema);
    let wants = |t: &str| types.contains(&t);
    let text = text.trim();
    if (wants("number") || wants("integer")) && text.parse::<f64>().is_ok() || wants("boolean") && matches!(text, "true" | "false") {
        ". Send it without quotes"
    } else if wants("array") && text.starts_with('[') || wants("object") && text.starts_with('{') {
        ". Send the JSON itself, not a string that holds JSON"
    } else {
        ""
    }
}

/// What a schema wants, as part of a sentence: "a number from 0 to 1".
fn describe(schema: &Map<String, Value>) -> String {
    if let Some(options) = schema.get("enum").and_then(Value::as_array) {
        return list_values(options);
    }
    if let Some(only) = schema.get("const") {
        return literal(only);
    }
    let names: Vec<String> = types(schema)
        .into_iter()
        .map(|t| match t {
            "object" => "an object".into(),
            "array" => "a list".into(),
            "string" => "a string".into(),
            "number" => format!("a number{}", range(schema)),
            "integer" => format!("a whole number{}", range(schema)),
            "boolean" => "true or false".into(),
            other => other.to_owned(),
        })
        .collect();
    if names.is_empty() { "a value".into() } else { names.join(" or ") }
}

fn range(schema: &Map<String, Value>) -> String {
    let show = |name: &str| schema.get(name).filter(|v| v.is_number()).map(Value::to_string);
    match (show("minimum"), show("maximum"), show("exclusiveMinimum"), show("exclusiveMaximum")) {
        (Some(a), Some(b), ..) => format!(" from {a} to {b}"),
        (Some(a), None, _, Some(b)) => format!(" of at least {a} and below {b}"),
        (Some(a), None, ..) => format!(" of at least {a}"),
        (None, Some(b), Some(a), _) => format!(" above {a} and up to {b}"),
        (None, Some(b), ..) => format!(" of at most {b}"),
        (None, None, Some(a), Some(b)) => format!(" between {a} and {b}"),
        (None, None, Some(a), None) => format!(" above {a}"),
        (None, None, None, Some(b)) => format!(" below {b}"),
        _ => String::new(),
    }
}

fn purpose(schema: &Map<String, Value>) -> String {
    match schema.get("description").and_then(Value::as_str).filter(|d| !d.is_empty()) {
        Some(text) => format!(" ({})", clip(text.trim_end_matches('.'), 120)),
        None => String::new(),
    }
}

fn describe_value(value: &Value) -> String {
    match value {
        Value::String(text) => format!("\"{}\"", clip(text, 60)),
        Value::Array(items) => format!("a list of {}", items.len()),
        Value::Object(_) => "an object".into(),
        other => other.to_string(),
    }
}

fn literal(value: &Value) -> String {
    clip(&value.to_string(), 80)
}

fn list_values(options: &[Value]) -> String {
    match options {
        [] => "nothing".into(),
        [one] => literal(one),
        _ => {
            let shown: Vec<String> = options.iter().take(40).map(literal).collect();
            let more = if options.len() > 40 { format!(" and {} more", options.len() - 40) } else { String::new() };
            format!("one of {}{more}", shown.join(", "))
        }
    }
}

fn plural(count: u64, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// 1 and 1.0 are the same number.
fn same(a: &Value, b: &Value) -> bool {
    a == b || matches!((a, b), (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64())
}

/// The candidate that looks like a slip of `name`, if there is one.
pub(crate) fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<Vec<char>>();
    let wanted = plain(name);
    if wanted.is_empty() || wanted.len() > 64 {
        return None;
    }
    let near = candidates.filter_map(|c| {
        let other = plain(c);
        let contained = wanted.len() >= 4 && other.len() >= 4 && (contains(&other, &wanted) || contains(&wanted, &other));
        let distance = if other.len() > 64 { usize::MAX } else { edits(&wanted, &other) };
        let limit = (wanted.len().max(other.len()) / 3).min(3);
        (distance <= limit || contained).then_some((distance, c))
    });
    near.min_by_key(|(distance, _)| *distance).map(|(_, c)| c)
}

fn contains(text: &[char], part: &[char]) -> bool {
    text.windows(part.len()).any(|w| w == part)
}

fn edits(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let change = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = change.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// Turns 5.0 into 5 where the schema asks for an integer. Python clients write whole floats that way.
pub(crate) fn settle_integers(schema: &Value, value: &mut Value) {
    match value {
        Value::Number(n) if schema.get("type").and_then(Value::as_str) == Some("integer") => {
            if let Some(f) = n.as_f64().filter(|f| n.is_f64() && f.fract() == 0.0 && f.abs() < 9e15) {
                *value = Value::from(f as i64);
            }
        }
        Value::Object(map) => {
            if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
                for (name, field) in map.iter_mut() {
                    if let Some(schema) = properties.get(name) {
                        settle_integers(schema, field);
                    }
                }
            }
        }
        Value::Array(items) => {
            if let Some(schema) = schema.get("items") {
                items.iter_mut().for_each(|item| settle_integers(schema, item));
            }
        }
        _ => {}
    }
}

/// An argument that HTTP clients copy to an `Mcp-Param-*` header.
pub(crate) struct HeaderParam {
    pub name: String,
    pub path: Vec<String>,
}

pub(crate) fn header_params(schema: &Value) -> Vec<HeaderParam> {
    fn walk(schema: &Value, path: &mut Vec<String>, out: &mut Vec<HeaderParam>) {
        for (name, field) in schema.get("properties").and_then(Value::as_object).into_iter().flatten() {
            path.push(name.clone());
            if let Some(header) = field.get("x-mcp-header").and_then(Value::as_str) {
                out.push(HeaderParam { name: header.to_owned(), path: path.clone() });
            }
            if path.len() < 16 {
                walk(field, path, out);
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(schema, &mut Vec::new(), &mut out);
    out
}

/// Problems in tool definitions that a strict client would refuse. Meant for the tests of a [`crate::Host`].
pub fn check_tools(tools: &[Tool]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen = HashSet::new();
    for tool in tools {
        let mut say = |text: String| problems.push(format!("{}: {text}", tool.name));
        if tool.name.is_empty() || tool.name.len() > 128 || !tool.name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)) {
            say("the name must have 1 to 128 characters from A-Z a-z 0-9 _ - .".into());
        }
        if !seen.insert(&tool.name) {
            say("the name is used twice".into());
        }
        if tool.description.trim().is_empty() {
            say("the description is empty".into());
        }
        if tool.input_schema.get("type").and_then(Value::as_str) != Some("object") {
            say("the input schema needs \"type\": \"object\" at the top".into());
        }
        if tool.output_schema.as_ref().is_some_and(|s| s.get("type").and_then(Value::as_str) != Some("object")) {
            say("the output schema needs \"type\": \"object\" at the top for older clients".into());
        }
        if tool.annotations.read_only_hint && tool.annotations.destructive_hint {
            say("a tool cannot be both read only and destructive".into());
        }
        let mut headers = HashSet::new();
        for param in header_params(&tool.input_schema) {
            let field = tool.input_schema.pointer(&format!("/properties/{}", param.path.join("/properties/")));
            let kind = field.and_then(|f| f.get("type")).and_then(Value::as_str).unwrap_or("");
            let token = !param.name.is_empty() && param.name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
            if !token || !headers.insert(param.name.to_ascii_lowercase()) || !matches!(kind, "string" | "integer" | "boolean") {
                say(format!("x-mcp-header \"{}\" must be a unique header token on a string, integer or boolean", param.name));
            }
        }
        for schema in [Some(&tool.input_schema), tool.output_schema.as_ref()].into_iter().flatten() {
            check_schema(schema, schema, &mut |text| say(text));
        }
    }
    problems
}

fn check_schema(root: &Value, schema: &Value, say: &mut dyn FnMut(String)) {
    const TYPES: [&str; 7] = ["object", "array", "string", "number", "integer", "boolean", "null"];
    match schema {
        Value::Object(map) => {
            if let Some(kind) = map.get("type")
                && !kind.is_object()
                && (types(map).is_empty() || types(map).iter().any(|t| !TYPES.contains(t)))
            {
                say(format!("{kind} is not a JSON Schema type"));
            }
            if let (Some(properties), Some(required)) = (map.get("properties").and_then(Value::as_object), map.get("required").and_then(Value::as_array)) {
                for name in required.iter().filter_map(Value::as_str).filter(|n| !properties.contains_key(*n)) {
                    say(format!("`{name}` is required but not described"));
                }
            }
            if let Some(target) = map.get("$ref").and_then(Value::as_str)
                && (Checker { root, visits: 0 }).resolve(target).is_none()
            {
                say(format!("the reference {target} leads nowhere"));
            }
            map.iter().filter(|(key, _)| !matches!(key.as_str(), "const" | "enum" | "default" | "examples")).for_each(|(_, v)| check_schema(root, v, say));
        }
        Value::Array(items) => items.iter().for_each(|v| check_schema(root, v, say)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn problem(schema: Value, value: Value) -> String {
        validate(&schema, &value).expect_err("should not pass")
    }

    fn split() -> Value {
        json!({
            "type": "object",
            "properties": {
                "clip_id": {"type": "string", "description": "Clip to split."},
                "at_seconds": {"type": "number", "minimum": 0},
                "side": {"type": "string", "enum": ["left", "right"]},
                "count": {"type": "integer", "minimum": 1, "maximum": 8}
            },
            "required": ["clip_id", "at_seconds"],
            "additionalProperties": false
        })
    }

    #[test]
    fn messages_name_the_field_and_what_was_expected() {
        assert_eq!(validate(&split(), &json!({"clip_id": "c", "at_seconds": 1, "count": 2.0})), Ok(()));
        assert_eq!(
            problem(split(), json!({"clip_id": "c1", "at_seconds": "12.5"})),
            "`at_seconds` must be a number of at least 0, got \"12.5\". Send it without quotes"
        );
        assert_eq!(problem(split(), json!({"at_seconds": 1})), "`clip_id` is missing: a string (Clip to split)");
        assert_eq!(problem(split(), json!({"clip_id": "c", "at_seconds": -1})), "`at_seconds` must be a number of at least 0, got -1");
        assert_eq!(problem(split(), json!({"clip_id": "c", "at_seconds": 1, "count": 9})), "`count` must be a whole number from 1 to 8, got 9");
        assert_eq!(
            problem(split(), json!({"clip_id": "c", "at_seconds": 1, "side": "lefft"})),
            "`side` must be one of \"left\", \"right\", got \"lefft\". Did you mean \"left\"?"
        );
        let text = problem(split(), json!({"clipId": "c", "at_seconds": 1}));
        assert!(text.contains("`clip_id` is missing") && text.contains("`clipId` is not a known field. Did you mean `clip_id`?"), "{text}");
        assert_eq!(problem(split(), json!([])), "the value must be an object, got a list of 0");
    }

    #[test]
    fn nested_paths() {
        let schema = json!({"type": "object", "properties": {"clips": {"type": "array", "minItems": 1, "items": {"type": "object",
            "properties": {"gain": {"type": "number"}}}}}});
        assert_eq!(problem(schema.clone(), json!({"clips": [{"gain": 1}, {"gain": null}]})), "`clips[1].gain` must be a number, got null");
        assert_eq!(problem(schema.clone(), json!({"clips": []})), "`clips` needs at least 1 item, got 0");
        assert!(problem(schema, json!({"clips": "[{}]"})).ends_with("Send the JSON itself, not a string that holds JSON"));
    }

    #[test]
    fn tagged_choices_report_the_branch_that_was_meant() {
        let schema = json!({"oneOf": [
            {"type": "object", "properties": {"kind": {"const": "move"}, "to": {"type": "number"}}, "required": ["kind", "to"]},
            {"type": "object", "properties": {"kind": {"const": "trim"}, "by": {"type": "number"}}, "required": ["kind", "by"]}
        ]});
        assert_eq!(validate(&schema, &json!({"kind": "trim", "by": 2})), Ok(()));
        assert_eq!(problem(schema.clone(), json!({"kind": "trim", "by": "x"})), "`by` must be a number, got \"x\"");
        assert_eq!(problem(schema.clone(), json!({"kind": "cut"})), "`kind` must be one of \"move\", \"trim\", got \"cut\"");
        assert_eq!(problem(schema.clone(), json!({})), "`kind` is missing: one of \"move\", \"trim\"");
        assert_eq!(problem(schema, json!(3)), "the value must be an object, got 3");
    }

    #[test]
    fn untagged_choices() {
        let schema = json!({"type": "object", "properties": {"at": {"anyOf": [{"type": "number"}, {"type": "string"}]}}});
        assert_eq!(validate(&schema, &json!({"at": "00:01"})), Ok(()));
        assert_eq!(problem(schema, json!({"at": true})), "`at` must be a number or a string, got true");
        let outer = json!({"oneOf": [
            {"type": "object", "properties": {"Move": {"type": "object", "properties": {"to": {"type": "number"}}, "required": ["to"]}},
                "required": ["Move"], "additionalProperties": false},
            {"type": "object", "properties": {"Trim": {"type": "object"}}, "required": ["Trim"], "additionalProperties": false}
        ]});
        assert_eq!(problem(outer, json!({"Move": {}})), "`Move.to` is missing: a number");
        assert!(problem(json!({"oneOf": [{"type": "number"}, {"minimum": 0}]}), json!(1)).contains("exactly one"));
    }

    #[test]
    fn references_conditions_and_the_rest() {
        let schema = json!({
            "$defs": {"node": {"type": "object", "properties": {"next": {"$ref": "#/$defs/node"}, "v": {"type": "integer"}}},
                "named": {"$anchor": "short", "type": "string", "maxLength": 3}},
            "type": "object",
            "properties": {"list": {"$ref": "#/$defs/node"}, "tag": {"$ref": "#short"}, "far": {"$ref": "https://example.com/x.json"}},
            "if": {"required": ["tag"]}, "then": {"required": ["list"]}
        });
        assert_eq!(validate(&schema, &json!({"far": 1})), Ok(()));
        assert_eq!(problem(schema.clone(), json!({"list": {"next": {"next": {"v": 1.5}}}})), "`list.next.next.v` must be a whole number, got 1.5");
        assert_eq!(problem(schema.clone(), json!({"tag": "abcd", "list": {}})), "`tag` can have at most 3 characters, got 4");
        assert_eq!(problem(schema, json!({"tag": "abc"})), "`list` is missing");
        assert!(problem(json!({"pattern": "^#[0-9a-f]{6}$"}), json!("red")).contains("pattern"));
        assert!(problem(json!({"not": {"const": 3}}), json!(3)).contains("not allowed"));
        assert!(problem(json!({"uniqueItems": true}), json!([1, 2, 1])).contains("repeat"));
        assert!(problem(json!({"multipleOf": 0.5}), json!(0.7)).contains("multiple of 0.5"));
        assert_eq!(validate(&json!({"multipleOf": 0.1}), &json!(0.3)), Ok(()));
        assert!(problem(json!({"prefixItems": [{"type": "string"}], "items": false}), json!(["a", 1])).contains("`[1]` is not allowed"));
        assert!(problem(json!({"dependentRequired": {"a": ["b"]}}), json!({"a": 1})).contains("needed together"));
        assert!(problem(json!({"additionalProperties": {"type": "number"}}), json!({"a": "x"})).contains("`a` must be a number"));
        assert!(problem(json!({"patternProperties": {"^x_": {"type": "number"}}, "additionalProperties": false}), json!({"x_a": 1, "y": 1})).contains("`y`"));
        assert!(problem(json!({"type": ["string", "null"]}), json!(1)).contains("a string or null"));
        assert_eq!(validate(&json!({"enum": [1, 2]}), &json!(1.0)), Ok(()));
        assert_eq!(validate(&json!(true), &json!(1)), Ok(()));
    }

    #[test]
    fn loops_and_huge_values_end() {
        let looping = json!({"$defs": {"a": {"$ref": "#/$defs/a"}}, "$ref": "#/$defs/a"});
        assert_eq!(validate(&looping, &json!(1)), Ok(()));
        let wide = json!({"$defs": {"n": {"anyOf": [{"items": {"$ref": "#/$defs/n"}, "maxItems": 0}, {"items": {"$ref": "#/$defs/n"}, "maxItems": 0}]}}, "$ref": "#/$defs/n"});
        let mut deep = json!([]);
        (0..60).for_each(|_| deep = json!([deep]));
        assert!(problem(wide, deep).contains("too large"));
        let many = json!({"items": {"type": "string"}});
        assert_eq!(problem(many, json!(vec![1; 1000])).lines().count(), MAX_PROBLEMS + 1);
    }

    #[test]
    fn whole_floats_become_integers() {
        let schema = json!({"type": "object", "properties": {"n": {"type": "integer"}, "f": {"type": "number"}, "l": {"items": {"type": "integer"}}}});
        let mut value = json!({"n": 5.0, "f": 5.0, "l": [1.0, 2]});
        settle_integers(&schema, &mut value);
        assert_eq!(value.to_string(), json!({"n": 5, "f": 5.0, "l": [1, 2]}).to_string());
    }

    #[test]
    fn finds_faulty_tools() {
        let tool = |name: &str, input: Value| Tool {
            name: name.into(),
            title: "T".into(),
            description: "D".into(),
            input_schema: input,
            output_schema: None,
            annotations: Default::default(),
        };
        assert!(check_tools(&[tool("clip_split", split())]).is_empty());
        let bad = [
            tool("clip split", split()),
            tool("a", json!({"type": "string"})),
            tool("b", json!({"type": "object", "properties": {"x": {"type": "float"}}})),
            tool("c", json!({"type": "object", "properties": {}, "required": ["y"]})),
            tool("d", json!({"type": "object", "properties": {"x": {"$ref": "#/$defs/no"}}})),
            tool("e", json!({"type": "object", "properties": {"x": {"type": "number", "x-mcp-header": "X"}}})),
        ];
        assert_eq!(check_tools(&bad).len(), 6, "{:?}", check_tools(&bad));
        assert_eq!(check_tools(&[tool("a", split()), tool("a", split())]).len(), 1);
    }
}
