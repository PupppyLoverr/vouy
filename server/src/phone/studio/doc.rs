use serde_json::{Value, json};

fn heading(line: &str) -> Option<(usize, &str)> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes).then(|| line[hashes..].strip_prefix(' ').map(|t| (hashes, t.trim()))).flatten()
}

fn check(line: &str) -> Option<(usize, bool, &str)> {
    let body = line.trim_start();
    let pad = line.len() - body.len();
    let rest = body.strip_prefix("- ").or_else(|| body.strip_prefix("* ")).or_else(|| body.strip_prefix("+ "))?;
    let (done, text) = match rest.get(..3)? {
        "[ ]" => (false, &rest[3..]),
        "[x]" | "[X]" => (true, &rest[3..]),
        _ => return None,
    };
    Some((pad + 5, done, text.trim()))
}

fn bullet(line: &str) -> Option<&str> {
    let body = line.trim_start();
    body.strip_prefix("- ").or_else(|| body.strip_prefix("* ")).or_else(|| body.strip_prefix("+ ")).map(str::trim)
}

fn number(line: &str) -> Option<(u64, &str)> {
    let body = line.trim_start();
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let n = body[..digits].parse().ok()?;
    let rest = body[digits..].strip_prefix(". ").or_else(|| body[digits..].strip_prefix(") "))?;
    Some((n, rest.trim()))
}

fn rule(line: &str) -> bool {
    let t: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*') || t.chars().all(|c| c == '_'))
}

fn image(line: &str) -> Option<&str> {
    let t = line.trim();
    let inner = t.strip_prefix("![")?.strip_suffix(')')?;
    inner.split_once("](").map(|(_, src)| src.split_whitespace().next().unwrap_or_default())
}

pub fn blocks(text: &str) -> Vec<Value> {
    let lines: Vec<&str> = text.lines().collect();
    let (mut out, mut i) = (vec![], 0);
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        let at = i;
        i += 1;
        if t.is_empty() {
            continue;
        }
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
            let lang = t[3..].trim();
            let start = i;
            while i < lines.len() && !lines[i].trim().starts_with(fence) {
                i += 1;
            }
            let code = lines[start..i].join("\n");
            i = (i + 1).min(lines.len());
            out.push(json!({"type": "code", "lang": lang, "text": code, "line": at, "lines": i - at}));
            continue;
        }
        let block = if let Some((level, words)) = heading(t) {
            json!({"type": format!("h{}", level.min(3)), "text": words})
        } else if rule(t) {
            json!({"type": "rule", "text": ""})
        } else if let Some((_, done, words)) = check(line) {
            json!({"type": "check", "text": words, "done": done})
        } else if let Some(words) = bullet(line) {
            json!({"type": "bullet", "text": words})
        } else if let Some((n, words)) = number(line) {
            json!({"type": "number", "n": n, "text": words})
        } else if let Some(src) = image(t) {
            json!({"type": "image", "src": src, "text": ""})
        } else if let Some(words) = t.strip_prefix('>') {
            json!({"type": "quote", "text": words.trim()})
        } else {
            let mut words = vec![t];
            while i < lines.len() {
                let next = lines[i].trim();
                if next.is_empty() || heading(next).is_some() || bullet(lines[i]).is_some() || number(lines[i]).is_some() || next.starts_with("```") || next.starts_with('>') || rule(next) {
                    break;
                }
                words.push(next);
                i += 1;
            }
            json!({"type": "p", "text": words.join(" ")})
        };
        let mut block = block;
        block["line"] = json!(at);
        block["lines"] = json!(i - at);
        out.push(block);
    }
    out
}

pub fn read(text: &str) -> Value {
    json!({"text": text, "blocks": blocks(text)})
}

pub fn preview(text: &str) -> Value {
    let all = blocks(text);
    let title = all.iter().find(|b| b["type"] == "h1").and_then(|b| b["text"].as_str()).map(str::to_string);
    let lines: Vec<String> = all
        .iter()
        .filter(|b| title.is_none() || b["type"] != "h1" || b["text"].as_str() != title.as_deref())
        .filter(|b| !matches!(b["type"].as_str(), Some("rule" | "image" | "code")))
        .take(6)
        .map(|b| {
            let words: String = b["text"].as_str().unwrap_or_default().chars().take(160).collect();
            if matches!(b["type"].as_str(), Some("h2" | "h3")) { format!("## {words}") } else { words }
        })
        .collect();
    json!({"title": title, "lines": lines})
}

fn prefix(line: &str) -> &str {
    if let Some((level, _)) = heading(line.trim_start()) {
        let pad = line.len() - line.trim_start().len();
        return &line[..pad + level + 1];
    }
    if let Some((end, _, _)) = check(line) {
        return &line[..(end + 1).min(line.len())];
    }
    let body = line.trim_start();
    let pad = line.len() - body.len();
    if bullet(line).is_some() {
        return &line[..pad + 2];
    }
    if number(line).is_some() {
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        return &line[..pad + digits + 2];
    }
    if body.starts_with("> ") {
        return &line[..pad + 2];
    }
    ""
}

pub fn edit(text: &str, ask: &Value) -> Result<String, String> {
    if ask["line"].is_null() {
        let whole = ask["text"].as_str().ok_or("Say what to change.")?;
        if whole.len() > 1 << 20 {
            return Err("That is too long for one document.".into());
        }
        return Ok(whole.to_string());
    }
    let at = ask["line"].as_u64().ok_or("Say which line.")? as usize;
    let block = blocks(text).into_iter().find(|b| b["line"] == at).ok_or("That line is not there anymore. Open the document again.")?;
    let mut lines: Vec<(String, String)> = text
        .split_inclusive('\n')
        .map(|l| {
            let body = l.strip_suffix('\n').map(|b| b.strip_suffix('\r').unwrap_or(b)).unwrap_or(l);
            (body.to_string(), l[body.len()..].to_string())
        })
        .collect();
    if at >= lines.len() {
        return Err("That line is not there anymore. Open the document again.".into());
    }
    let span = block["lines"].as_u64().unwrap_or(1) as usize;
    if let Some(done) = ask["done"].as_bool() {
        let Some((end, _, _)) = check(&lines[at].0) else { return Err("That line has no box to tick.".into()) };
        let mark = if done { "[x]" } else { "[ ]" };
        lines[at].0.replace_range(end - 3..end, mark);
    }
    if let Some(words) = ask["text"].as_str() {
        if block["type"] == "code" || block["type"] == "rule" || words.contains('\n') {
            return Err("Change that part with the whole text.".into());
        }
        let stop = (at + span).min(lines.len());
        let first = format!("{}{}", prefix(&lines[at].0), words.trim());
        let eol = lines[stop - 1].1.clone();
        lines.splice(at..stop, [(first, eol)]);
    }
    Ok(lines.into_iter().map(|(body, eol)| body + &eol).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTES: &str = "# Aurora 0.4.2\n\nThis version fixes signing in\nand feels quicker.\n\n## What changed\n- You go back to your page after login.\n1. First\n\n## Before we send it\n- [x] Tests pass\n- [ ] Noor has read it\n\n```sh\nls\n```\n---\n";

    #[test]
    fn blocks_come_with_their_lines() {
        let b = blocks(NOTES);
        let kinds: Vec<&str> = b.iter().map(|b| b["type"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["h1", "p", "h2", "bullet", "number", "h2", "check", "check", "code", "rule"]);
        assert_eq!(b[1]["text"], "This version fixes signing in and feels quicker.");
        assert_eq!((b[7]["done"].as_bool(), b[7]["line"].as_u64()), (Some(false), Some(11)));
        assert_eq!(b[8]["text"], "ls");
        assert_eq!(preview(NOTES)["title"], "Aurora 0.4.2");
    }

    #[test]
    fn ticking_and_rewording_touch_only_that_line() {
        let ticked = edit(NOTES, &json!({"line": 11, "done": true})).unwrap();
        assert_eq!(ticked, NOTES.replace("- [ ] Noor", "- [x] Noor"));
        let worded = edit(NOTES, &json!({"line": 2, "text": "One line now."})).unwrap();
        assert!(worded.contains("\nOne line now.\n\n## What changed"));
        let renamed = edit(NOTES, &json!({"line": 10, "text": "Tests are green"})).unwrap();
        assert!(renamed.contains("- [x] Tests are green\n"));
        assert!(edit(NOTES, &json!({"line": 3, "done": true})).is_err());
        assert!(edit(NOTES, &json!({"line": 6, "done": true})).is_err());
        assert_eq!(edit("a", &json!({"text": "b"})).unwrap(), "b");
        let mixed = "- [ ] a\r\n- [ ] b\nend";
        assert_eq!(edit(mixed, &json!({"line": 1, "done": true})).unwrap(), "- [ ] a\r\n- [x] b\nend");
        assert_eq!(edit(mixed, &json!({"line": 0, "text": "c"})).unwrap(), "- [ ] c\r\n- [ ] b\nend");
    }
}
