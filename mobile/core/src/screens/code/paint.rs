use crate::app::Theme;
use crate::ui::{Color, Span, hex, span};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Plain,
    Word,
    Kind,
    Call,
    Text,
    Note,
}

const WORDS: &[&str] = &[
    "as", "async", "await", "break", "case", "catch", "class", "const", "continue", "def", "default", "defer", "del", "do", "dyn",
    "elif", "else", "enum", "except", "export", "extends", "extern", "false", "finally", "fn", "for", "from", "func", "function", "go", "guard",
    "if", "impl", "implements", "import", "in", "interface", "is", "lambda", "let", "loop", "match", "mod", "move", "mut", "new", "nil", "None",
    "not", "null", "or", "and", "package", "pass", "private", "protected", "pub", "public", "raise", "ref", "return", "static", "struct",
    "super", "switch", "throw", "trait", "true", "try", "type", "typeof", "undefined", "unsafe", "use", "var", "void", "where", "while", "with",
    "yield", "True", "False", "val", "override", "protocol", "extension", "init", "deinit", "readonly", "declare", "namespace",
];

const KINDS: &[&str] = &[
    "bool", "char", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "int", "float",
    "double", "long", "short", "string", "number", "boolean", "any", "unknown", "never", "object", "byte", "rune", "error",
];

fn hashes(lang: &str) -> bool {
    matches!(lang, "python" | "ruby" | "shell" | "bash" | "toml" | "yaml" | "perl" | "r" | "makefile" | "dockerfile" | "nix" | "elixir")
}

fn plain(lang: &str) -> bool {
    matches!(lang, "text" | "markdown" | "plain" | "csv" | "log" | "")
}

pub fn language(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    if name == "makefile" || name == "dockerfile" {
        return "makefile";
    }
    match name.rsplit_once('.').map_or("", |(_, e)| e) {
        "rs" => "rust",
        "ts" | "tsx" | "mts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" => "python",
        "rb" => "ruby",
        "go" => "go",
        "swift" => "swift",
        "kt" | "kts" => "kotlin",
        "java" => "java",
        "c" | "h" | "cpp" | "cc" | "hpp" => "c",
        "cs" => "csharp",
        "css" | "scss" => "css",
        "html" | "htm" | "vue" | "svelte" | "xml" | "svg" => "html",
        "json" => "json",
        "md" | "mdx" => "markdown",
        "toml" => "toml",
        "yml" | "yaml" => "yaml",
        "sh" | "bash" | "zsh" => "shell",
        "sql" => "sql",
        _ => "text",
    }
}

pub fn tokens(line: &str, lang: &str) -> Vec<(Ink, String)> {
    let mut out: Vec<(Ink, String)> = Vec::new();
    if plain(lang) {
        out.push((Ink::Plain, line.to_string()));
        return out;
    }
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let push = |out: &mut Vec<(Ink, String)>, ink: Ink, s: String| match out.last_mut() {
        Some((k, t)) if *k == ink => t.push_str(&s),
        _ => out.push((ink, s)),
    };
    while i < chars.len() {
        let c = chars[i];
        let rest: String = chars[i..].iter().take(2).collect();
        if rest == "//" || rest == "--" && lang == "sql" || (c == '#' && hashes(lang)) {
            push(&mut out, Ink::Note, chars[i..].iter().collect());
            break;
        }
        if c == '"' || c == '\'' || c == '`' {
            if c == '\'' && lang == "rust" && chars.get(i + 2) != Some(&'\'') && chars.get(i + 1) != Some(&'\\') {
                push(&mut out, Ink::Plain, c.to_string());
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < chars.len() && chars[j] != c {
                j += if chars[j] == '\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(chars.len());
            push(&mut out, Ink::Text, chars[i..end].iter().collect());
            i = end;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '.' || chars[j] == '_') {
                j += 1;
            }
            push(&mut out, Ink::Kind, chars[i..j].iter().collect());
            i = j;
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' || c == '@' {
            let mut j = i + 1;
            while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_' || chars[j] == '$') {
                j += 1;
            }
            let w: String = chars[i..j].iter().collect();
            let call = chars.get(j) == Some(&'(') || (chars.get(j) == Some(&'!') && chars.get(j + 1) == Some(&'('));
            let ink = if WORDS.contains(&w.as_str()) {
                Ink::Word
            } else if KINDS.contains(&w.as_str()) || w.chars().next().is_some_and(char::is_uppercase) {
                Ink::Kind
            } else if call {
                Ink::Call
            } else {
                Ink::Plain
            };
            push(&mut out, ink, w);
            i = j;
            continue;
        }
        push(&mut out, Ink::Plain, c.to_string());
        i += 1;
    }
    out
}

pub fn color(t: &Theme, ink: Ink) -> Color {
    match (ink, t.dark) {
        (Ink::Plain, _) => t.text,
        (Ink::Word, true) => hex(0xff8fa3),
        (Ink::Word, false) => hex(0xc42b5c),
        (Ink::Kind, true) => hex(0xffc777),
        (Ink::Kind, false) => hex(0x9a5b00),
        (Ink::Call, true) => hex(0x82c4ff),
        (Ink::Call, false) => hex(0x2456c4),
        (Ink::Text, true) => hex(0x9fe3b4),
        (Ink::Text, false) => hex(0x1a7f37),
        (Ink::Note, _) => t.faint,
    }
}

pub fn spans(t: &Theme, line: &str, lang: &str) -> Vec<Span> {
    tokens(line, lang).into_iter().map(|(ink, s)| if ink == Ink::Plain { span(s) } else { span(s).color(color(t, ink)) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inks(line: &str) -> Vec<(Ink, String)> {
        tokens(line, "rust")
    }

    #[test]
    fn rust_lines_get_their_colours() {
        let got = inks("    pub fn draw(&self, f: &mut Frame) {");
        assert!(got.contains(&(Ink::Word, "pub".into())));
        assert!(got.contains(&(Ink::Call, "draw".into())));
        assert!(got.contains(&(Ink::Kind, "Frame".into())));
        assert!(got.contains(&(Ink::Word, "mut".into())));
        let got = inks("f.round(20);");
        assert!(got.contains(&(Ink::Call, "round".into())));
        assert!(got.contains(&(Ink::Kind, "20".into())));
        assert_eq!(inks("use crate::motion::spring;")[0], (Ink::Word, "use".into()));
    }

    #[test]
    fn strings_and_notes() {
        let got = inks("let a = \"/\"; // home");
        assert!(got.contains(&(Ink::Text, "\"/\"".into())));
        assert_eq!(got.last().map(|g| g.0), Some(Ink::Note));
        assert_eq!(tokens("# title", "markdown"), vec![(Ink::Plain, "# title".to_string())]);
        let life = inks("fn a<'a>(x: &'a str)");
        assert!(!life.iter().any(|g| g.0 == Ink::Text));
    }
}
