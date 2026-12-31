pub fn plain(md: &str) -> String {
    let mut out = String::new();
    let mut fence = false;
    for line in md.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if fence || trimmed.starts_with('|') || trimmed.chars().all(|c| matches!(c, '-' | '*' | '_' | '=')) && !trimmed.is_empty() {
            continue;
        }
        let body = trimmed.trim_start_matches('#').trim_start_matches('>').trim_start();
        let body = strip_mark(body);
        let body = body.trim();
        if body.is_empty() {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            continue;
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push(' ');
        }
        out.push_str(&inline(body));
    }
    out.trim_end().to_string()
}

fn strip_mark(line: &str) -> &str {
    for mark in ["- [ ] ", "- [x] ", "- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(mark) {
            return rest;
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let rest = &line[digits..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return r;
        }
    }
    line
}

fn inline(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '*' | '_' | '`' | '~' => {
                let word_inside = c == '_' && i > 0 && i + 1 < chars.len() && chars[i - 1].is_alphanumeric() && chars[i + 1].is_alphanumeric();
                if word_inside {
                    out.push(c);
                }
            }
            '!' if chars.get(i + 1) == Some(&'[') => {}
            '[' => {
                if let Some(close) = chars[i..].iter().position(|x| *x == ']').map(|p| p + i)
                    && chars.get(close + 1) == Some(&'(')
                    && let Some(end) = chars[close..].iter().position(|x| *x == ')').map(|p| p + close)
                {
                    out.extend(&chars[i + 1..close]);
                    i = end + 1;
                    continue;
                }
                out.push(c);
            }
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

pub fn sentences(text: &str, from: usize, all: bool) -> (Vec<String>, usize) {
    let mut found = Vec::new();
    let mut start = from.min(text.len());
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    let rest = &text[start..];
    let mut last = 0;
    let bytes: Vec<(usize, char)> = rest.char_indices().collect();
    for (k, &(at, c)) in bytes.iter().enumerate() {
        let next = bytes.get(k + 1).map(|x| x.1);
        let end = match c {
            '.' | '?' | '!' | ':' | ';' => next.is_some_and(char::is_whitespace),
            '\n' => true,
            _ => false,
        };
        if end {
            let cut = at + c.len_utf8();
            push(&mut found, &rest[last..cut]);
            last = cut;
        }
    }
    if all {
        push(&mut found, &rest[last..]);
        last = rest.len();
    }
    (found, start + last)
}

fn push(found: &mut Vec<String>, piece: &str) {
    let s = piece.trim();
    if s.chars().any(char::is_alphanumeric) {
        found.push(s.to_string());
    }
}

pub fn yes_no(words: &str) -> Option<bool> {
    let low = words.to_lowercase();
    let list: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    let has = |w: &[&str]| list.iter().any(|x| w.contains(x));
    let no = ["no", "nope", "nah", "don't", "dont", "stop", "cancel", "deny", "reject", "wait", "not"];
    let asks = ["what", "why", "how", "which", "when", "where", "who", "if", "should", "does", "is", "can", "could", "would"];
    let yes = ["yes", "yeah", "yep", "yup", "sure", "ok", "okay", "allow", "go", "fine", "please", "do"];
    if has(&no) {
        return Some(false);
    }
    let clear = list.first().is_some_and(|w| yes.contains(w)) || (list.len() <= 5 && !has(&asks));
    (clear && has(&yes)).then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_drops_code_and_marks() {
        let md = "Done. The **button** now `springs`.\n\n```rust\nlet a = 1;\n```\n\n- It reads [the docs](https://x.y).\n- Tests pass.";
        assert_eq!(plain(md), "Done. The button now springs.\nIt reads the docs. Tests pass.");
        assert_eq!(plain("## Title\nsnake_case stays"), "Title snake_case stays");
        assert_eq!(plain("half a fence\n```\nlet x"), "half a fence");
    }

    #[test]
    fn sentences_wait_for_the_end() {
        let (s, at) = sentences("The third card is shorter. Want me to fi", 0, false);
        assert_eq!(s, vec!["The third card is shorter."]);
        assert_eq!(at, 26);
        let (s, at) = sentences("The third card is shorter. Want me to fix it?", at, true);
        assert_eq!(s, vec!["Want me to fix it?"]);
        assert_eq!(at, 45);
        let (s, _) = sentences("Version 0.4.2 is out. Yes", 0, false);
        assert_eq!(s, vec!["Version 0.4.2 is out."]);
    }

    #[test]
    fn yes_and_no_are_heard() {
        assert_eq!(yes_no("Yes please"), Some(true));
        assert_eq!(yes_no("ok go ahead"), Some(true));
        assert_eq!(yes_no("no, don't push it"), Some(false));
        assert_eq!(yes_no("what does it change"), None);
        assert_eq!(yes_no("what does it do"), None);
        assert_eq!(yes_no("I think you can go and look at the cards first"), None);
        assert_eq!(yes_no("that's fine"), Some(true));
        assert_eq!(yes_no("um yes"), Some(true));
        assert_eq!(yes_no("yes push it to main if the tests pass"), Some(true));
    }
}
