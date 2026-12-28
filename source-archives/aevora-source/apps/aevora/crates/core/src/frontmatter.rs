//! The `---` block at the top of a Markdown file. Lines this app does not know
//! are kept exactly as they were.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrontMatter {
    entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    key: String,
    raw: String,
}

/// Splits a file into its front matter and its body.
pub fn split(text: &str) -> (FrontMatter, &str) {
    let Some(rest) = text.strip_prefix("---\n") else { return (FrontMatter::default(), text) };
    let mut end = 0;
    for line in rest.split_inclusive('\n') {
        let bare = line.trim_end_matches('\n').trim_end();
        if bare == "---" || bare == "..." {
            return match FrontMatter::parse(&rest[..end]) {
                Some(front) => {
                    let body = &rest[end + line.len()..];
                    (front, body.strip_prefix('\n').unwrap_or(body))
                }
                None => (FrontMatter::default(), text),
            };
        }
        end += line.len();
    }
    (FrontMatter::default(), text)
}

impl FrontMatter {
    fn parse(block: &str) -> Option<Self> {
        let mut entries: Vec<Entry> = Vec::new();
        for line in block.lines() {
            let continues = line.is_empty() || line.starts_with([' ', '\t', '-', '#']);
            if continues {
                match entries.last_mut() {
                    Some(last) => {
                        last.raw.push('\n');
                        last.raw.push_str(line);
                    }
                    None => entries.push(Entry { key: String::new(), raw: line.into() }),
                }
                continue;
            }
            let (key, _) = line.split_once(':')?;
            entries.push(Entry { key: key.trim().into(), raw: line.into() });
        }
        Some(Self { entries })
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn raw_value(&self, key: &str) -> Option<&str> {
        let entry = self.entries.iter().find(|e| e.key == key)?;
        Some(entry.raw.split_once(':')?.1)
    }

    pub fn get(&self, key: &str) -> Option<String> {
        let value = unquote(self.raw_value(key)?.lines().next().unwrap_or("").trim());
        (!value.is_empty()).then_some(value)
    }

    pub fn list(&self, key: &str) -> Vec<String> {
        let Some(raw) = self.raw_value(key) else { return Vec::new() };
        let first = raw.lines().next().unwrap_or("").trim();
        let items: Vec<String> = if let Some(inner) = first.strip_prefix('[') {
            split_inline(inner.trim_end_matches(']'))
        } else if first.is_empty() {
            raw.lines().skip(1).filter_map(|l| l.trim().strip_prefix('-')).map(|l| unquote(l.trim())).collect()
        } else {
            first.split(',').map(|s| unquote(s.trim())).collect()
        };
        items.into_iter().filter(|s| !s.is_empty()).collect()
    }

    fn put(&mut self, key: &str, raw: Option<String>) {
        let at = self.entries.iter().position(|e| e.key == key);
        match (at, raw) {
            (Some(at), Some(raw)) => self.entries[at].raw = raw,
            (Some(at), None) => {
                self.entries.remove(at);
            }
            (None, Some(raw)) => self.entries.push(Entry { key: key.into(), raw }),
            (None, None) => {}
        }
    }

    pub fn set(&mut self, key: &str, value: Option<&str>) {
        if self.get(key).as_deref() != value {
            self.put(key, value.map(|v| format!("{key}: {}", quote(v))));
        }
    }

    pub fn set_list(&mut self, key: &str, items: &[String]) {
        if self.list(key) != items {
            let inner = items.iter().map(|i| quote(i)).collect::<Vec<_>>().join(", ");
            self.put(key, (!items.is_empty()).then(|| format!("{key}: [{inner}]")));
        }
    }

    pub fn join(&self, body: &str) -> String {
        if self.is_empty() {
            return body.to_string();
        }
        let mut out = String::with_capacity(body.len() + 256);
        out.push_str("---\n");
        for entry in &self.entries {
            out.push_str(&entry.raw);
            out.push('\n');
        }
        out.push_str("---\n\n");
        out.push_str(body);
        out
    }
}

fn split_inline(text: &str) -> Vec<String> {
    let (mut items, mut current, mut quoted) = (Vec::new(), String::new(), None);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (Some('"'), '\\') => {
                current.push(c);
                current.extend(chars.next());
            }
            (Some(q), _) if c == q => {
                quoted = None;
                current.push(c);
            }
            (None, '"' | '\'') if current.trim().is_empty() => {
                quoted = Some(c);
                current.push(c);
            }
            (None, ',') => items.push(unquote(std::mem::take(&mut current).trim())),
            _ => current.push(c),
        }
    }
    items.push(unquote(current.trim()));
    items
}

fn unquote(text: &str) -> String {
    let inner = |q: char| text.strip_prefix(q).and_then(|t| t.strip_suffix(q)).filter(|_| text.len() >= 2);
    if let Some(inner) = inner('"') {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some(other) => out.push(other),
                    None => {}
                },
                _ => out.push(c),
            }
        }
        out
    } else if let Some(inner) = inner('\'') {
        inner.replace("''", "'")
    } else {
        text.to_string()
    }
}

fn quote(text: &str) -> String {
    let plain = !text.is_empty()
        && text.trim() == text
        && text.chars().all(|c| c.is_alphanumeric() || " _-./+".contains(c) || (c == ':' && !text.contains(": ")))
        && !text.starts_with(['-', '.', '+'])
        && !text.ends_with(':')
        && !matches!(text.to_lowercase().as_str(), "true" | "false" | "null" | "yes" | "no" | "~");
    if plain {
        text.to_string()
    } else {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_lines_are_kept() {
        let text = "---\naliases:\n  - One\n  - Two\ntitle: Old\n# a comment\ncustom: {a: 1}\n---\n\nBody\n";
        let (mut front, body) = split(text);
        assert_eq!(body, "Body\n");
        assert_eq!(front.list("aliases"), ["One", "Two"]);
        front.set("title", Some("New: name"));
        let out = front.join(body);
        assert_eq!(out, text.replace("title: Old\n# a comment", "title: \"New: name\""));
    }

    #[test]
    fn blank_lines_at_the_top_are_kept() {
        for text in ["---\nid: a\n---\n\n\n\nBody", "---\nid: a\n---\n\n\n", "---\nid: a\n---\n\n"] {
            let (front, body) = split(text);
            assert_eq!(front.join(body), text);
        }
        assert_eq!(split("---\nid: a\n---\nBody").1, "Body");
    }

    #[test]
    fn unchanged_values_do_not_rewrite_a_line() {
        let text = "---\ntags: [ a,  'b c' ]\ntitle:   'It''s'\n---\n\nx";
        let (mut front, body) = split(text);
        front.set("title", Some("It's"));
        front.set_list("tags", &["a".into(), "b c".into()]);
        assert_eq!(front.join(body), text);
    }

    #[test]
    fn values_survive_a_round_trip() {
        for value in [
            "plain",
            "with: colon",
            "\"quoted\"",
            "back\\slash",
            "- dash",
            "true",
            "a, b",
            "2026-12-24T01:02:03Z",
            "日本",
        ] {
            let mut front = FrontMatter::default();
            front.set("k", Some(value));
            front.set_list("l", &[value.to_string(), "z".into()]);
            let joined = front.join("body");
            let (again, body) = split(&joined);
            assert_eq!((again.get("k").as_deref(), body), (Some(value), "body"), "{joined}");
            assert_eq!(again.list("l"), [value, "z"], "{joined}");
        }
    }

    #[test]
    fn a_rule_or_broken_block_is_just_text() {
        for text in ["---\nno end", "---\njust words\n---\nx", "text\n---\n", ""] {
            let (front, body) = split(text);
            assert!(front.is_empty());
            assert_eq!(body, text);
        }
    }
}
