use std::sync::Arc;

use crate::app::{Cmd, Theme};
use crate::markdown::{Block, Span as Piece, TableRow};
use crate::ui::{Node, On, Role, Span, col, div, icon, image, rich, row, scroll, span, text};

pub fn spans(t: &Theme, pieces: &[Piece]) -> Vec<Span> {
    pieces
        .iter()
        .map(|p| {
            let mut s = span(p.text.clone());
            if p.bold {
                s = s.weight(600);
            }
            if p.italic {
                s = s.italic();
            }
            if p.strike {
                s = s.strike();
            }
            if p.code {
                s = s.mono().text_size(15.).back(if t.dark { t.fill } else { t.fill2 }, 7., 6., 2.);
            }
            if p.link.is_some() {
                s = s.color(t.info).under();
            }
            s
        })
        .collect()
}

fn links(pieces: &[Piece]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in pieces.iter().filter_map(|p| p.link.clone()) {
        if !out.contains(&l) {
            out.push(l);
        }
    }
    out
}

fn tapped(urls: &[Option<String>], first: &str, n: f32) -> Option<String> {
    if n < 1. {
        return Some(first.to_string());
    }
    urls.get(n as usize - 1).cloned().flatten()
}

fn named(pieces: &[Piece], url: &str) -> String {
    let words: String = pieces.iter().filter(|p| p.link.as_deref() == Some(url)).map(|p| p.text.trim()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    format!("Open {}", if words.is_empty() { url } else { &words })
}

fn para(t: &Theme, pieces: &[Piece], size: f32, line: f32) -> Node {
    let mut n = rich(spans(t, pieces)).font(size, line).can_pick();
    let all = links(pieces);
    if all.len() > 1 {
        for url in all.iter().take(20).cloned() {
            n = n.also(named(pieces, &url), Arc::new(move |_, cx, _| cx.cmd(Cmd::Visit { url: url.clone() })));
        }
    }
    match all.first() {
        Some(first) => {
            let first = first.clone();
            let urls: Vec<Option<String>> = pieces.iter().filter(|p| !p.text.is_empty()).map(|p| p.link.clone()).collect();
            n.role(Role::Link).act(
                On::Tap,
                Arc::new(move |_, cx, said| {
                    if let Some(url) = tapped(&urls, &first, said.n) {
                        cx.cmd(Cmd::Visit { url });
                    }
                }),
            )
        }
        None => n,
    }
}

const WIDE: usize = 240;

pub fn folded(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    for (n, line) in words.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        for (i, c) in line.chars().enumerate() {
            if i > 0 && i % WIDE == 0 {
                out.push('\n');
            }
            out.push(c);
        }
    }
    out
}

fn code(t: &Theme, language: &str, body: &str) -> Node {
    let copy = body.to_string();
    let top = row()
        .h(38.)
        .pl(14.)
        .pr(4.)
        .text_size(14.)
        .color(t.muted)
        .child(text(if language.is_empty() { "code" } else { language }).flex1().one_line())
        .child(
            row()
                .gap(6.)
                .h(36.)
                .px(10.)
                .say("Copy code")
                .role(Role::Button)
                .child(icon("copy", 16.))
                .child(text("Copy"))
                .does(move |cx| {
                    cx.copy(copy.clone());
                    cx.toast("Copied");
                }),
        );
    let lines = text(folded(body)).mono().font(14., 21.).color(t.text).nowrap().copies(body);
    col()
        .bg(if t.dark { t.code } else { t.fill })
        .round(14.)
        .clip()
        .child(top)
        .child(scroll().across().key(("code", body.len(), language.to_string())).child(div().pad(2., 14., 14., 14.).child(lines)))
}

fn table(t: &Theme, rows: &[TableRow]) -> Node {
    let columns = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    let mut grid = row().items_stretch();
    for c in 0..columns {
        let mut column = col();
        for (i, r) in rows.iter().enumerate() {
            let cell = r.cells.get(c).map(|p| spans(t, p)).unwrap_or_default();
            let cell = rich(cell).font(15., 21.).nowrap().when(i == 0, |n| n.weight(600));
            let line = if i + 1 < rows.len() { 1. } else { 0. };
            column = column.child(div().h(40.).px(12.).pt(9.).edge(0., 0., line, 0., t.line).child(cell));
        }
        grid = grid.child(column.when(c + 1 < columns, |n| n.edge(0., 1., 0., 0., t.line)));
    }
    div().child(scroll().across().key(("table", rows.len(), columns)).child(div().border(1., t.line).round(12.).clip().child(grid)))
}

pub const DEEPEST: u8 = 4;

pub fn block(t: &Theme, b: &Block) -> Node {
    match b {
        Block::Text { spans: pieces, quoted: false } => para(t, pieces, 17., 26.),
        Block::Text { spans: pieces, quoted: true } => {
            row().child(div().w(3.).round(2.).bg(t.fill2).mr(14.)).child(para(t, pieces, 17., 26.).color(t.muted).flex1())
        }
        Block::Heading { level, spans: pieces } => {
            let (size, line) = match level {
                1 => (22., 28.),
                2 => (20., 26.),
                _ => (18., 25.),
            };
            para(t, pieces, size, line).weight(600).role(Role::Header).mt(4.)
        }
        Block::Item { depth, marker, spans: pieces } => row()
            .items_start()
            .pl(f32::from((*depth).min(DEEPEST)) * 22.)
            .child(text(marker.clone()).font(17., 26.).color(t.muted).w(22.).shrink0())
            .child(para(t, pieces, 17., 26.).flex1()),
        Block::Code { language, text: body } => code(t, language, body),
        Block::Table { rows } => table(t, rows),
        Block::Image { url, alt } if crate::safe::local_picture(url) => image(url.clone()).w_full().aspect(1.6).round(14.).bg(t.fill).say(alt.clone()).role(Role::Image),
        Block::Image { url, alt } => {
            let open = url.clone();
            let words = if alt.trim().is_empty() { format!("Picture from {}", crate::safe::host_of(url)) } else { format!("{}, from {}", alt.trim(), crate::safe::host_of(url)) };
            row()
                .gap(10.)
                .h(48.)
                .px(14.)
                .round(14.)
                .bg(t.fill)
                .color(t.muted)
                .role(Role::Link)
                .say(words.clone())
                .child(icon("image", 20.))
                .child(text(words).text_size(15.).one_line().flex1())
                .does(move |cx| cx.cmd(Cmd::Visit { url: open.clone() }))
        }
        Block::Rule => div().h(1.).bg(t.line).my(6.),
    }
}

pub fn answer(t: &Theme, blocks: &[Block]) -> Node {
    let mut out = col().gap(12.);
    let mut items = Vec::new();
    for b in blocks {
        if matches!(b, Block::Item { .. }) {
            items.push(block(t, b));
            continue;
        }
        if !items.is_empty() {
            out = out.child(col().gap(4.).kids(std::mem::take(&mut items)));
        }
        out = out.child(block(t, b));
    }
    if !items.is_empty() {
        out = out.child(col().gap(4.).kids(items));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::blocks;

    #[test]
    fn links_are_found_once() {
        let b = blocks("See [a](https://a.x) and [again](https://a.x) or [b](https://b.x)");
        let Block::Text { spans: pieces, .. } = &b[0] else { panic!() };
        assert_eq!(links(pieces), vec!["https://a.x".to_string(), "https://b.x".to_string()]);
    }

    #[test]
    fn every_link_can_be_opened_without_touching_it() {
        let t = crate::app::DARK;
        let b = blocks("See [the docs](https://a.x) and [the issue](https://b.x)");
        let Block::Text { spans: pieces, .. } = &b[0] else { panic!() };
        let n = para(&t, pieces, 17., 24.);
        assert_eq!(n.more, ["Open the docs", "Open the issue"]);
        assert_eq!(n.on.iter().filter(|(on, _)| matches!(on, On::More(_))).count(), 2);
        let b = blocks("See [the docs](https://a.x)");
        let Block::Text { spans: pieces, .. } = &b[0] else { panic!() };
        assert!(para(&t, pieces, 17., 24.).more.is_empty(), "one link opens with a plain tap");
    }

    #[test]
    fn the_tapped_link_opens() {
        let urls = vec![None, Some("https://a.x".to_string()), None, Some("https://b.x".to_string())];
        assert_eq!(tapped(&urls, "https://a.x", 4.), Some("https://b.x".to_string()));
        assert_eq!(tapped(&urls, "https://a.x", 2.), Some("https://a.x".to_string()));
        assert_eq!(tapped(&urls, "https://a.x", 1.), None);
        assert_eq!(tapped(&urls, "https://a.x", 0.), Some("https://a.x".to_string()));
    }

    #[test]
    fn very_long_lines_are_folded_and_copied_whole() {
        assert_eq!(folded("a\n\nb"), "a\n\nb");
        let long = "é".repeat(WIDE * 2 + 5);
        let got = folded(&format!("{long}\nend"));
        assert_eq!(got.lines().map(|l| l.chars().count()).collect::<Vec<_>>(), vec![WIDE, WIDE, 5, 3]);
        assert_eq!(folded(&"x".repeat(WIDE)).lines().count(), 1);
    }

    #[test]
    fn every_kind_draws() {
        let t = crate::app::DARK;
        let b = blocks("# H\n\ntext `x`\n\n- a\n- b\n\n```rs\nfn a() {}\n```\n\n| a | b |\n|--|--|\n| 1 | 2 |\n\n> q\n\n---\n\n![p](https://x.y/p.png)");
        assert_eq!(answer(&t, &b).kids.len(), 8);
    }

    #[test]
    fn a_deep_list_keeps_room_for_its_words() {
        let t = crate::app::DARK;
        let words: String = (0..8).map(|d| format!("{}- level {d}\n", "  ".repeat(d))).collect();
        let b = blocks(&words);
        let deepest = b.iter().filter_map(|b| match b { Block::Item { depth, .. } => Some(*depth), _ => None }).max().unwrap_or(0);
        assert!(deepest > DEEPEST);
        let last = b.iter().rev().find(|b| matches!(b, Block::Item { .. })).map(|b| block(&t, b));
        let pad = last.map(|n| n.style.padding.left);
        assert_eq!(pad, Some(taffy::LengthPercentage::length(f32::from(DEEPEST) * 22.)));
    }

    #[test]
    fn two_tables_of_one_size_keep_their_own_keys() {
        let t = crate::app::DARK;
        let b = blocks("| a | b |\n|--|--|\n| 1 | 2 |\n\nand\n\n| c | d |\n|--|--|\n| 3 | 4 |");
        let all = answer(&t, &b);
        let keys: Vec<_> = all.kids.iter().filter_map(|k| k.key).collect();
        let mut seen = keys.clone();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(keys.len(), seen.len());
    }

    fn pictures(n: &Node, out: &mut Vec<String>) {
        if let crate::ui::Inside::Leaf(crate::ui::Kind::Image { src, .. }) = &n.inside {
            out.push(src.clone());
        }
        n.kids.iter().for_each(|k| pictures(k, out));
    }

    #[test]
    fn pictures_in_an_answer_never_load_by_themselves() {
        let t = crate::app::DARK;
        let b = blocks("![x](https://evil.example/p.png?d=secret)\n\n![y](file:///var/mobile/a.png)\n\n![z](/var/mobile/a.png)\n\n![w](http://192.168.1.1/reboot)");
        let mut seen = Vec::new();
        pictures(&answer(&t, &b), &mut seen);
        assert!(seen.is_empty(), "{seen:?}");
        let mut seen = Vec::new();
        pictures(&answer(&t, &blocks("![dot](data:image/png;base64,iVBORw0KGgo=)")), &mut seen);
        assert_eq!(seen.len(), 1);
    }
}
