//! What agents write, with the few marks they use: headings, lists, code, bold, italics and links.

use std::ops::Range;

use gpui::{AnyElement, App, FontStyle, FontWeight, HighlightStyle, InteractiveText, SharedString, StyledText, UnderlineStyle, div, prelude::*, px};

use crate::theme::Theme;

#[derive(Debug, PartialEq)]
enum Block {
    Head(String),
    Text(String),
    /// How deep it stands, the sign before it, and the words.
    Item(usize, String, String),
    Code(String),
    Line,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Look {
    bold: bool,
    italic: bool,
    code: bool,
    link: bool,
}

fn blocks(source: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut lines = source.lines();
    // Whether the next line of words goes on with the last block.
    let mut open = false;
    while let Some(line) = lines.next() {
        let words = line.trim();
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| words.starts_with(f)) {
            let code: Vec<&str> = lines.by_ref().take_while(|l| !l.trim_start().starts_with(fence)).collect();
            out.push(Block::Code(code.join("\n")));
            open = false;
            continue;
        }
        if words.is_empty() {
            open = false;
            continue;
        }
        let hashes = words.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && words[hashes..].starts_with(' ') {
            out.push(Block::Head(words[hashes..].trim().trim_end_matches('#').trim_end().into()));
            open = false;
            continue;
        }
        if words.len() >= 3 && ["-", "*", "_"].iter().any(|c| words.replace(' ', "").replace(c, "").is_empty()) {
            out.push(Block::Line);
            open = false;
            continue;
        }
        let depth = (line.len() - line.trim_start().len()) / 2;
        let bullet = ["- ", "* ", "+ ", "• "].iter().find_map(|b| words.strip_prefix(b)).map(|rest| ("•".to_string(), rest));
        let number = words
            .split_once(". ")
            .filter(|(n, _)| !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()))
            .map(|(n, rest)| (format!("{n}."), rest));
        if let Some((sign, rest)) = bullet.or(number) {
            out.push(Block::Item(depth.min(4), sign, rest.trim().into()));
            open = true;
            continue;
        }
        match out.last_mut() {
            Some(Block::Text(text) | Block::Item(_, _, text)) if open => {
                text.push('\n');
                text.push_str(words);
            }
            _ => out.push(Block::Text(words.into())),
        }
        open = true;
    }
    out
}

type Dressed = (String, Vec<(Range<usize>, Look)>, Vec<(Range<usize>, String)>);

/// The words without their marks, how parts of them look, and where the links go.
fn inline(source: &str) -> Dressed {
    let (mut text, mut looks, mut links) = (String::new(), Vec::new(), Vec::new());
    spans(source, Look::default(), &mut text, &mut looks, &mut links);
    (text, looks, links)
}

fn spans(source: &str, look: Look, text: &mut String, looks: &mut Vec<(Range<usize>, Look)>, links: &mut Vec<(Range<usize>, String)>) {
    let mut rest = source;
    let mut plain = String::new();
    let mut before = ' ';
    let flush = |plain: &mut String, text: &mut String, looks: &mut Vec<(Range<usize>, Look)>| {
        if !plain.is_empty() {
            let from = text.len();
            text.push_str(plain);
            plain.clear();
            if look != Look::default() {
                looks.push((from..text.len(), look));
            }
        }
    };
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`').filter(|e| *e > 0)
        {
            flush(&mut plain, text, looks);
            let from = text.len();
            text.push_str(&after[..end]);
            looks.push((from..text.len(), Look { code: true, ..look }));
            (rest, before) = (&after[end + 1..], '`');
            continue;
        }
        // A mark counts only at the edge of a word, so that names with underscores stay whole.
        let marks = [("**", true), ("__", true), ("*", false), ("_", false)];
        let marked = marks.into_iter().filter(|_| !before.is_alphanumeric()).find_map(|(mark, bold)| {
            let after = rest.strip_prefix(mark)?;
            let end = after.find(mark).filter(|e| *e > 0)?;
            let inner = &after[..end];
            let next = after[end + mark.len()..].chars().next().unwrap_or(' ');
            let tight = !inner.starts_with(char::is_whitespace) && !inner.ends_with(char::is_whitespace) && !next.is_alphanumeric();
            tight.then_some((inner, &after[end + mark.len()..], bold))
        });
        if let Some((inner, after, bold)) = marked {
            flush(&mut plain, text, looks);
            spans(inner, if bold { Look { bold: true, ..look } } else { Look { italic: true, ..look } }, text, looks, links);
            (rest, before) = (after, '*');
            continue;
        }
        if c == '['
            && let Some((name, after)) = rest[1..].split_once("](")
            && !name.contains('[')
            && let Some((to, after)) = after.split_once(')')
            && (to.starts_with("https://") || to.starts_with("http://"))
            && !to.contains(char::is_whitespace)
        {
            flush(&mut plain, text, looks);
            let from = text.len();
            text.push_str(name);
            looks.push((from..text.len(), Look { link: true, ..look }));
            links.push((from..text.len(), to.into()));
            (rest, before) = (after, ')');
            continue;
        }
        plain.push(c);
        before = c;
        rest = &rest[c.len_utf8()..];
    }
    flush(&mut plain, text, looks);
}

fn words(id: String, source: &str, t: &Theme) -> AnyElement {
    let (text, looks, links) = inline(source);
    let highlights = looks.into_iter().map(|(range, look)| {
        let style = HighlightStyle {
            font_weight: look.bold.then_some(FontWeight::SEMIBOLD),
            font_style: look.italic.then_some(FontStyle::Italic),
            background_color: look.code.then_some(t.field),
            underline: look.link.then_some(UnderlineStyle { thickness: px(1.), color: Some(t.faint), wavy: false }),
            ..Default::default()
        };
        (range, style)
    });
    let styled = StyledText::new(text).with_highlights(highlights);
    if links.is_empty() {
        return styled.into_any_element();
    }
    let (ranges, to): (Vec<_>, Vec<_>) = links.into_iter().unzip();
    InteractiveText::new(SharedString::from(id), styled).on_click(ranges, move |i, _, cx| cx.open_url(&to[i])).into_any_element()
}

pub fn markdown(id: &str, source: &str, cx: &App) -> AnyElement {
    let t = Theme::get(cx);
    let all = blocks(source);
    let rows = all.iter().enumerate().map(|(i, block)| {
        let id = format!("{id}-{i}");
        let first = i == 0;
        match block {
            Block::Head(text) => div().when(!first, |d| d.mt(px(12.))).font_weight(FontWeight::SEMIBOLD).child(words(id, text, &t)),
            Block::Text(text) => div().when(!first, |d| d.mt(px(8.))).child(words(id, text, &t)),
            Block::Item(depth, sign, text) => {
                let near = i > 0 && matches!(all[i - 1], Block::Item(..));
                div()
                    .when(!first, |d| d.mt(px(if near { 3. } else { 8. })))
                    .pl(px(*depth as f32 * 14.))
                    .flex()
                    .gap(px(8.))
                    .child(div().flex_none().min_w(px(10.)).text_color(t.faint).child(sign.clone()))
                    .child(div().flex_1().min_w_0().child(words(id, text, &t)))
            }
            Block::Code(text) => div()
                .when(!first, |d| d.mt(px(8.)))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(10.))
                .bg(t.field)
                .font_family("Geist Mono")
                .text_size(px(12.))
                .line_height(px(18.))
                .child(text.clone()),
            Block::Line => div().my(px(12.)).h(px(1.)).bg(t.ring),
        }
    });
    div().flex().flex_col().text_size(px(14.)).line_height(px(22.)).text_color(t.text).children(rows.collect::<Vec<_>>()).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_become_looks_and_names_stay_whole() {
        let (text, looks, links) = inline("**Bold** and *thin* with `a_b*c` and snake_case_name, [more](https://vo.uy)");
        assert_eq!(text, "Bold and thin with a_b*c and snake_case_name, more");
        assert_eq!(looks[0], (0..4, Look { bold: true, ..Look::default() }));
        assert_eq!(looks[1], (9..13, Look { italic: true, ..Look::default() }));
        assert_eq!(looks[2], (19..24, Look { code: true, ..Look::default() }));
        assert_eq!(links, [(46..50, "https://vo.uy".to_string())]);
        // Half a mark, as it comes while an agent writes, and an address that is not of the web.
        for plain in ["2 * 3 * 4", "**open", "`", "[a](file:///etc/passwd)", "a**b", "é*"] {
            assert_eq!(inline(plain).0, plain);
        }
    }

    #[test]
    fn blocks_are_told_apart() {
        let all = blocks("# Title\nOne\ntwo\n\n- a\n  - b\n1. c\n---\n```rust\nlet x;\n\ny\n");
        let item = |d, s: &str, t: &str| Block::Item(d, s.into(), t.into());
        assert_eq!(
            all,
            [
                Block::Head("Title".into()),
                Block::Text("One\ntwo".into()),
                item(0, "•", "a"),
                item(1, "•", "b"),
                item(0, "1.", "c"),
                Block::Line,
                Block::Code("let x;\n\ny".into())
            ]
        );
    }
}
