use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableRow {
    pub cells: Vec<Vec<Span>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Text { spans: Vec<Span>, quoted: bool },
    Heading { level: u8, spans: Vec<Span> },
    Item { depth: u8, marker: String, spans: Vec<Span> },
    Code { language: String, text: String },
    Table { rows: Vec<TableRow> },
    Image { url: String, alt: String },
    Rule,
}

#[derive(Default)]
struct Style {
    bold: u8,
    italic: u8,
    strike: u8,
    link: Option<String>,
}

pub fn blocks(text: &str) -> Vec<Block> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let (mut out, mut spans, mut style) = (Vec::new(), Vec::<Span>::new(), Style::default());
    let mut lists: Vec<Option<u64>> = Vec::new();
    let (mut marker, mut quotes, mut heading) = (None::<String>, 0u8, None::<u8>);
    let mut code: Option<(String, String)> = None;
    let (mut table, mut row) = (Vec::new(), Vec::new());
    let mut in_cell = false;
    let mut picture: Option<(String, String)> = None;

    fn flush(out: &mut Vec<Block>, spans: &mut Vec<Span>, lists: &[Option<u64>], marker: &mut Option<String>, quotes: u8) {
        if spans.iter().all(|s| s.text.trim().is_empty()) && marker.is_none() {
            spans.clear();
            return;
        }
        let spans = std::mem::take(spans);
        out.push(if lists.is_empty() {
            Block::Text { spans, quoted: quotes > 0 }
        } else {
            Block::Item { depth: (lists.len() - 1).min(5) as u8, marker: marker.take().unwrap_or_default(), spans }
        });
    }

    for event in Parser::new_ext(text, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    _ => 4,
                }),
                Tag::BlockQuote(_) => quotes += 1,
                Tag::CodeBlock(kind) => {
                    if marker.is_some() || !spans.is_empty() {
                        flush(&mut out, &mut spans, &lists, &mut marker, quotes);
                    }
                    let language = match kind {
                        CodeBlockKind::Fenced(l) => l.split([' ', ',']).next().unwrap_or_default().to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    code = Some((language, String::new()));
                }
                Tag::List(first) => {
                    if !spans.is_empty() {
                        flush(&mut out, &mut spans, &lists, &mut marker, quotes);
                    }
                    lists.push(first);
                }
                Tag::Item => marker = Some(match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{}.", *n - 1)
                    }
                    _ => "•".into(),
                }),
                Tag::Emphasis => style.italic += 1,
                Tag::Strong => style.bold += 1,
                Tag::Strikethrough => style.strike += 1,
                Tag::Link { dest_url, .. } => style.link = Some(dest_url.to_string()),
                Tag::Image { dest_url, .. } => picture = Some((dest_url.to_string(), String::new())),
                Tag::Table(_) => table.clear(),
                Tag::TableHead | Tag::TableRow => row.clear(),
                Tag::TableCell => in_cell = true,
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph if !in_cell => flush(&mut out, &mut spans, &lists, &mut marker, quotes),
                TagEnd::Heading(_) => {
                    let level = heading.take().unwrap_or(2);
                    out.push(Block::Heading { level, spans: std::mem::take(&mut spans) });
                }
                TagEnd::BlockQuote(_) => quotes = quotes.saturating_sub(1),
                TagEnd::CodeBlock => if let Some((language, text)) = code.take() {
                    out.push(Block::Code { language, text: text.trim_end_matches('\n').into() });
                },
                TagEnd::Item => {
                    if !spans.is_empty() {
                        flush(&mut out, &mut spans, &lists, &mut marker, quotes);
                    }
                    marker = None;
                }
                TagEnd::List(_) => {
                    lists.pop();
                }
                TagEnd::Emphasis => style.italic = style.italic.saturating_sub(1),
                TagEnd::Strong => style.bold = style.bold.saturating_sub(1),
                TagEnd::Strikethrough => style.strike = style.strike.saturating_sub(1),
                TagEnd::Link => style.link = None,
                TagEnd::Image => if let Some((url, alt)) = picture.take() {
                    if !spans.is_empty() {
                        flush(&mut out, &mut spans, &lists, &mut marker, quotes);
                    }
                    out.push(Block::Image { url, alt });
                },
                TagEnd::TableCell => {
                    in_cell = false;
                    row.push(std::mem::take(&mut spans));
                }
                TagEnd::TableHead | TagEnd::TableRow => table.push(TableRow { cells: std::mem::take(&mut row) }),
                TagEnd::Table => out.push(Block::Table { rows: std::mem::take(&mut table) }),
                _ => {}
            },
            Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => match (&mut code, &mut picture) {
                (Some((_, text)), _) => text.push_str(&t),
                (None, Some((_, alt))) => alt.push_str(&t),
                (None, None) => add(&mut spans, &t, &style, false),
            },
            Event::Code(t) => add(&mut spans, &t, &style, true),
            Event::SoftBreak => add(&mut spans, "\n", &style, false),
            Event::HardBreak => add(&mut spans, "\n", &style, false),
            Event::Rule => out.push(Block::Rule),
            Event::TaskListMarker(done) => marker = Some(if done { "☑" } else { "☐" }.into()),
            _ => {}
        }
    }
    flush(&mut out, &mut spans, &[], &mut None, 0);
    out
}

fn add(spans: &mut Vec<Span>, text: &str, style: &Style, code: bool) {
    let new = Span { text: text.into(), bold: style.bold > 0, italic: style.italic > 0, strike: style.strike > 0, code, link: style.link.clone() };
    match spans.last_mut() {
        Some(last) if Span { text: String::new(), ..last.clone() } == (Span { text: String::new(), ..new.clone() }) => last.text.push_str(text),
        _ => spans.push(new),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_becomes_blocks() {
        let got = blocks("# Hi\n\nA **b** `c` [d](https://e.x)\nmore\n\n1. one\n2. two\n   - deep\n\n```rust\nlet x = 1;\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n> q\n\n- [x] done");
        assert!(matches!(&got[0], Block::Heading { level: 1, .. }));
        let Block::Text { spans, quoted: false } = &got[1] else { panic!("{got:?}") };
        assert!(spans[1].bold && spans[3].code && spans[5].link.as_deref() == Some("https://e.x"));
        assert!(matches!(&got[2], Block::Item { marker, depth: 0, .. } if marker == "1."));
        assert!(matches!(&got[4], Block::Item { marker, depth: 1, .. } if marker == "•"));
        assert_eq!(got[5], Block::Code { language: "rust".into(), text: "let x = 1;".into() });
        assert!(matches!(&got[6], Block::Table { rows } if rows.len() == 2 && rows[1].cells.len() == 2));
        assert!(matches!(&got[7], Block::Text { quoted: true, .. }));
        assert!(matches!(&got[8], Block::Item { marker, .. } if marker == "☑"));
    }

    #[test]
    fn half_an_answer_still_draws() {
        let whole = "Look:\n\n```swift\nlet a = \"é\"\n```\n\n- **x** and `y`\n\n| a |\n|--|\n| b |";
        for (at, _) in whole.char_indices() {
            blocks(&whole[..at]);
        }
        assert!(matches!(&blocks("a\n\n```sh\nls")[1], Block::Code { text, .. } if text == "ls"));
    }

    #[test]
    fn pictures_stand_alone() {
        let got = blocks("Here:\n![a chart](https://x.y/c.png)\nafter");
        assert!(matches!(&got[1], Block::Image { url, alt } if url == "https://x.y/c.png" && alt == "a chart"), "{got:?}");
    }
}
