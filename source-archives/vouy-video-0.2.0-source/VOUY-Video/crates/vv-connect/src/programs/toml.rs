//! Changes one table of a TOML file and leaves every other byte. It knows as much of TOML as it takes to find tables and fields.

use super::jsonc::Trouble;
use serde_json::Value;
use std::ops::Range;

type Result<T> = std::result::Result<T, Trouble>;

struct Table {
    path: Vec<String>,
    list: bool,
    start: usize,
    /// Behind the line with the name.
    body: usize,
    fields: Vec<Field>,
}

struct Field {
    key: Vec<String>,
    value: Range<usize>,
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn broken<T>(&self) -> Result<T> {
        Err(Trouble::Broken(self.text[..self.at.min(self.text.len())].matches('\n').count() + 1))
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn blank(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.at += 1;
        }
    }

    /// To behind the end of the line. Only a comment may stand before that.
    fn line_end(&mut self) -> Result<()> {
        self.blank();
        if self.peek() == Some(b'#') {
            self.at += self.text[self.at..].find('\n').unwrap_or(self.text.len() - self.at);
        }
        if self.text[self.at..].starts_with("\r\n") {
            self.at += 1;
        }
        match self.peek() {
            None => Ok(()),
            Some(b'\n') => {
                self.at += 1;
                Ok(())
            }
            _ => self.broken(),
        }
    }

    fn string(&mut self) -> Result<String> {
        let rest = &self.text[self.at..];
        let quote = &rest[..1];
        let long = quote.repeat(3);
        let start = self.at;
        if rest.starts_with(&long) {
            self.at += 3;
            loop {
                let rest = &self.text[self.at..];
                if rest.is_empty() {
                    return self.broken();
                } else if rest.starts_with(&long) {
                    // Up to two more quotes belong to the text.
                    self.at += 3 + rest[3..].chars().take(2).take_while(|c| quote.starts_with(*c)).count();
                    return Ok(self.text[start + 3..self.at - 3].to_owned());
                }
                self.at += if quote == "\"" && rest.starts_with('\\') { 2 } else { 1 };
                while !self.text.is_char_boundary(self.at) {
                    self.at += 1;
                }
            }
        }
        self.at += 1;
        while let Some(c) = self.peek() {
            match c {
                b'\n' => break,
                b'\\' if quote == "\"" => self.at += 2,
                c if c == quote.as_bytes()[0] => {
                    self.at += 1;
                    let inner = &self.text[start..self.at];
                    return Ok(match quote {
                        "\"" => serde_json::from_str(inner).unwrap_or_else(|_| inner.to_owned()),
                        _ => inner[1..inner.len() - 1].to_owned(),
                    });
                }
                _ => self.at += 1,
            }
        }
        self.broken()
    }

    fn key(&mut self) -> Result<Vec<String>> {
        let mut parts = vec![];
        loop {
            self.blank();
            match self.peek() {
                Some(b'"' | b'\'') => parts.push(self.string()?),
                _ => {
                    let start = self.at;
                    while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')) {
                        self.at += 1;
                    }
                    if start == self.at {
                        return self.broken();
                    }
                    parts.push(self.text[start..self.at].to_owned());
                }
            }
            self.blank();
            if self.peek() != Some(b'.') {
                return Ok(parts);
            }
            self.at += 1;
        }
    }

    /// To the end of a value, which can go over several lines inside brackets.
    fn value(&mut self) -> Result<Range<usize>> {
        self.blank();
        let start = self.at;
        let mut end = start;
        let mut open = vec![];
        loop {
            match self.peek() {
                Some(b'"' | b'\'') => {
                    self.string()?;
                    end = self.at;
                }
                Some(c @ (b'[' | b'{')) => {
                    open.push(c + 2);
                    self.at += 1;
                    end = self.at;
                }
                Some(c @ (b']' | b'}')) => {
                    if open.pop() != Some(c) {
                        return self.broken();
                    }
                    self.at += 1;
                    end = self.at;
                }
                Some(b'#') => self.at += self.text[self.at..].find('\n').unwrap_or(self.text.len() - self.at),
                Some(b'\n' | b'\r') if open.is_empty() => break,
                None => break,
                Some(c) => {
                    self.at += 1;
                    while !self.text.is_char_boundary(self.at) {
                        self.at += 1;
                    }
                    if !c.is_ascii_whitespace() {
                        end = self.at;
                    }
                }
            }
        }
        if !open.is_empty() || end == start { self.broken() } else { Ok(start..end) }
    }
}

/// Every table with its fields. The first one is the part before any table.
fn read(text: &str) -> Result<Vec<Table>> {
    let mut r = Reader { text, at: if text.starts_with('\u{feff}') { 3 } else { 0 } };
    let mut all = vec![Table { path: vec![], list: false, start: r.at, body: r.at, fields: vec![] }];
    while r.at < text.len() {
        r.blank();
        let start = r.at;
        match r.peek() {
            None | Some(b'#' | b'\n' | b'\r') => r.line_end()?,
            Some(b'[') => {
                r.at += 1;
                let list = r.peek() == Some(b'[');
                r.at += usize::from(list);
                let path = r.key()?;
                for _ in 0..=usize::from(list) {
                    if r.peek() != Some(b']') {
                        return r.broken();
                    }
                    r.at += 1;
                }
                r.line_end()?;
                all.push(Table { path, list, start, body: r.at, fields: vec![] });
            }
            _ => {
                let key = r.key()?;
                if r.peek() != Some(b'=') {
                    return r.broken();
                }
                r.at += 1;
                let value = r.value()?;
                r.line_end()?;
                if let Some(table) = all.last_mut() {
                    table.fields.push(Field { key, value });
                }
            }
        }
    }
    Ok(all)
}

fn quoted(text: &str) -> String {
    Value::from(text).to_string().replace('\u{7f}', "\\u007F")
}

/// Such as `"mcp"` or `["mcp", "--x"]`. Only texts, lists of texts and numbers are written here.
fn written(value: &Value) -> String {
    match value {
        Value::String(s) => quoted(s),
        Value::Array(list) => format!("[{}]", list.iter().map(written).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    }
}

/// What a file says about one table: its fields as plain texts, with those of the tables inside it as `env.KEY`.
pub(super) fn get(text: &str, path: &[&str]) -> Result<Option<Vec<(String, String)>>> {
    let all = read(text)?;
    if elsewhere(&all, path) {
        return Err(shape(path));
    }
    let own: Vec<&Table> = all.iter().filter(|t| inside(&t.path, path)).collect();
    if own.is_empty() {
        return Ok(None);
    }
    let mut found = vec![];
    for table in own {
        for field in &table.fields {
            let name = table.path[path.len()..].iter().chain(&field.key).cloned().collect::<Vec<_>>().join(".");
            let raw = &text[field.value.clone()];
            if raw.starts_with('{') {
                for (key, value) in inline(text, &field.value)? {
                    found.push((format!("{name}.{}", key.join(".")), plain(&text[value])?));
                }
            } else {
                found.push((name, plain(raw)?));
            }
        }
    }
    Ok(Some(found))
}

fn plain(raw: &str) -> Result<String> {
    if raw.starts_with(['"', '\'']) { Reader { text: raw, at: 0 }.string() } else { Ok(raw.to_owned()) }
}

fn inside(path: &[String], of: &[&str]) -> bool {
    path.len() >= of.len() && path.iter().zip(of).all(|(a, b)| a == b)
}

/// Whether the table is written in another way, such as `mcp_servers = { … }`.
fn elsewhere(all: &[Table], path: &[&str]) -> bool {
    all.iter().any(|t| {
        let short = t.path.len() < path.len() && t.path.iter().zip(path).all(|(a, b)| a == b);
        (short && (t.list || t.fields.iter().any(|f| f.key.first().is_some_and(|k| k == path[t.path.len()])))) || (t.list && inside(&t.path, path))
    })
}

fn shape(path: &[&str]) -> Trouble {
    Trouble::Shape(format!("it does not write \"{}\" as a table of its own", path.join(".")))
}

/// The fields of a table in one line.
fn inline(text: &str, place: &Range<usize>) -> Result<Vec<(Vec<String>, Range<usize>)>> {
    let mut r = Reader { text: &text[..place.end - 1], at: place.start + 1 };
    let mut found = vec![];
    loop {
        r.blank();
        if r.peek().is_none() {
            return Ok(found);
        }
        let key = r.key()?;
        if r.peek() != Some(b'=') {
            return r.broken();
        }
        r.at += 1;
        r.blank();
        let start = r.at;
        match r.peek() {
            Some(b'"' | b'\'') => {
                r.string()?;
            }
            _ => {
                while r.peek().is_some_and(|c| !matches!(c, b',' | b' ' | b'\t')) {
                    r.at += 1;
                }
            }
        }
        found.push((key, start..r.at));
        r.blank();
        match r.peek() {
            Some(b',') => r.at += 1,
            None => {}
            _ => return r.broken(),
        }
    }
}

/// Sets the fields of a table and the values of its `env`. A table that is not there comes at the end of the file.
pub(super) fn set(text: &str, path: &[&str], fields: &[(&str, Value)], env: &[(&str, &str)]) -> Result<String> {
    let all = read(text)?;
    if elsewhere(&all, path) {
        return Err(shape(path));
    }
    let line = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let name = path.join(".");
    let Some(table) = all.iter().find(|t| t.path == path) else {
        if all.iter().any(|t| inside(&t.path, path)) {
            return Err(shape(path));
        }
        let mut new = text.to_owned();
        if !text.trim_start_matches('\u{feff}').is_empty() {
            new += if text.ends_with('\n') { "" } else { line };
            new += line;
        }
        new += &format!("[{name}]{line}");
        for (key, value) in fields {
            new += &format!("{key} = {}{line}", written(value));
        }
        if !env.is_empty() {
            new += &format!("{line}[{name}.env]{line}");
            for (key, value) in env {
                new += &format!("{key} = {}{line}", quoted(value));
            }
        }
        return Ok(new);
    };
    // Where something is put in place of what, with the last place first.
    let mut changes: Vec<(Range<usize>, String)> = vec![];
    let mut put = |table: &Table, key: &str, value: String| match table.fields.iter().find(|f| f.key == [key]) {
        Some(field) => changes.push((field.value.clone(), value)),
        None => {
            let gap = if text[..table.body].ends_with('\n') { "" } else { line };
            changes.push((table.body..table.body, format!("{gap}{key} = {value}{line}")));
        }
    };
    for (key, value) in fields {
        put(table, key, written(value));
    }
    let inner = all.iter().find(|t| t.path.len() == path.len() + 1 && inside(&t.path, path) && t.path[path.len()] == "env");
    if let Some(inner) = inner {
        env.iter().for_each(|(key, value)| put(inner, key, quoted(value)));
    } else if let Some(field) = table.fields.iter().find(|f| f.key == ["env"]) {
        if !text[field.value.clone()].starts_with('{') {
            return Err(shape(path));
        }
        let there = inline(text, &field.value)?;
        for (key, value) in env {
            match there.iter().find(|(k, _)| k == &[*key]) {
                Some((_, place)) => changes.push((place.clone(), quoted(value))),
                None => {
                    let at = field.value.start + 1;
                    changes.push((at..at, format!(" {key} = {}{}", quoted(value), if there.is_empty() { " " } else { "," })));
                }
            }
        }
    } else if table.fields.iter().any(|f| f.key.first().is_some_and(|k| k == "env")) {
        return Err(shape(path));
    } else if !env.is_empty() {
        let list: Vec<String> = env.iter().map(|(k, v)| format!("{k} = {}", quoted(v))).collect();
        put(table, "env", format!("{{ {} }}", list.join(", ")));
    }
    changes.sort_by_key(|(place, _)| place.start);
    let mut new = String::with_capacity(text.len() + 200);
    let mut at = 0;
    for (place, with) in changes {
        new += &text[at..place.start];
        new += &with;
        at = place.end;
    }
    new += &text[at..];
    Ok(new)
}

/// Takes a table out, with the tables inside it. Comments behind it stay.
pub(super) fn remove(text: &str, path: &[&str]) -> Result<String> {
    let all = read(text)?;
    if elsewhere(&all, path) {
        return Err(shape(path));
    }
    let mut new = String::new();
    let mut at = 0;
    for table in all.iter().skip(1).filter(|t| inside(&t.path, path)) {
        // The empty line in front goes too.
        let before = &text[at..table.start];
        let cut = ["\r\n\r\n", "\n\n"].iter().find_map(|gap| before.strip_suffix(gap).map(|b| b.len() + gap.len() / 2));
        // Between two tables that go there is nothing to keep but comments.
        if at == 0 || !before.trim().is_empty() {
            new += &before[..cut.unwrap_or(before.len())];
        }
        at = table.fields.last().map_or(table.body, |f| text[f.value.end..].find('\n').map_or(text.len(), |n| f.value.end + n + 1));
    }
    new += &text[at..];
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PATH: &[&str] = &["mcp_servers", "vouy-video"];
    const CODEX: &str = "# My settings\nmodel = \"gpt-5\" # the usual one\nnotify = [\n  \"python3\", # [not a table]\n  \"/x/notify.py\",\n]\ninstructions = \"\"\"\n[mcp_servers.vouy-video]\nnot = \"this\"\n\"\"\"\n\n[mcp_servers.docs]\ncommand = 'C:\\bin\\docs.exe'\nenv = { TOKEN = \"a#b\" }\n\n# projects\n[projects.\"/home/me/a.b\"]\ntrust_level = \"trusted\"\n";

    fn put(text: &str) -> Result<String> {
        set(text, PATH, &[("command", json!("/opt/My \"apps\"/v")), ("args", json!(["mcp"])), ("tool_timeout_sec", json!(600))], &[("KEY", "k1")])
    }

    #[test]
    fn a_new_table_comes_at_the_end() {
        let new = put(CODEX).unwrap();
        assert_eq!(
            new,
            format!("{CODEX}\n[mcp_servers.vouy-video]\ncommand = \"/opt/My \\\"apps\\\"/v\"\nargs = [\"mcp\"]\ntool_timeout_sec = 600\n\n[mcp_servers.vouy-video.env]\nKEY = \"k1\"\n")
        );
        assert_eq!(remove(&new, PATH).unwrap(), CODEX);
        let found = get(&new, PATH).unwrap().unwrap();
        assert!(found.contains(&("command".into(), "/opt/My \"apps\"/v".into())) && found.contains(&("env.KEY".into(), "k1".into())), "{found:?}");
        assert_eq!(get(CODEX, PATH).unwrap(), None, "the text inside a text is not a table");
        assert_eq!(get(CODEX, &["mcp_servers", "docs"]).unwrap().unwrap()[1], ("env.TOKEN".into(), "a#b".into()));
        for old in ["", "a = 1", "a = 1\r\n[b]\r\nc = 2\r\n"] {
            let new = put(old).unwrap();
            assert_eq!(remove(&new, PATH).unwrap().trim_end(), old.trim_end());
            assert_eq!(new.matches('\n').count() == new.matches("\r\n").count(), old.contains("\r\n"));
        }
    }

    #[test]
    fn a_table_that_is_there_keeps_its_other_fields() {
        let old = "[mcp_servers.\"vouy-video\"] # mine\ncommand = \"/old\" # where it was\nenabled = false\nenv = { LANG = \"de\" }\n[other]\nx = 1\n# end\n";
        let new = put(old).unwrap();
        assert_eq!(
            new,
            "[mcp_servers.\"vouy-video\"] # mine\nargs = [\"mcp\"]\ntool_timeout_sec = 600\ncommand = \"/opt/My \\\"apps\\\"/v\" # where it was\nenabled = false\nenv = { KEY = \"k1\", LANG = \"de\" }\n[other]\nx = 1\n# end\n"
        );
        assert_eq!(put(&new).unwrap(), new, "a second time changes nothing");
        assert_eq!(remove(&new, PATH).unwrap(), "[other]\nx = 1\n# end\n");
        let split = "[mcp_servers.vouy-video]\ncommand = \"/old\"\nargs = [\"mcp\"]\n\n[mcp_servers.vouy-video.env]\nKEY = 'old'\n\n[mcp_servers.vouy-video.tools.clip_add]\napproval_mode = \"approve\"\n\n[z]\n";
        let new = put(split).unwrap();
        assert!(new.contains("KEY = \"k1\"\n\n[mcp_servers.vouy-video.tools.clip_add]"), "{new}");
        assert_eq!(remove(&new, PATH).unwrap(), "\n[z]\n");
    }

    #[test]
    fn what_it_cannot_change_is_left_alone() {
        for text in ["mcp_servers = { a = { command = \"x\" } }", "mcp_servers.a.command = \"x\"", "[[mcp_servers]]\na = 1", "[mcp_servers]\nvouy-video = { command = \"x\" }", "[mcp_servers.vouy-video.env]\nA = \"1\"", "[mcp_servers.vouy-video]\nenv.A = \"1\""] {
            assert!(matches!(put(text), Err(Trouble::Shape(_))), "{text}");
        }
        for (text, line) in [("a = \n", 1), ("a = 1\nb\n", 2), ("[a\n", 1), ("a = \"x\n", 1), ("a = [1,\n2\n", 3), ("a = \"\"\"x\n", 2)] {
            assert_eq!(put(text), Err(Trouble::Broken(line)), "{text:?}");
        }
        // A table of servers without this one is no hindrance.
        assert!(put("[mcp_servers]\n[mcp_servers.a]\ncommand = \"x\"\n").is_ok());
    }
}
