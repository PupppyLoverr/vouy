use std::collections::HashSet;

use super::chat::Chat;
use super::md;
use crate::app::{Route, Theme};
use crate::kit;
use crate::markdown::Block;
use crate::ui::{Inside, Node, Role, center, col, div, icon, row, scroll, text};
use crate::view::{DiffLine, FileChange, Row, RowKind, StepIcon, StepView};

pub const PART: usize = 24;

pub fn step_icon(i: StepIcon) -> &'static str {
    match i {
        StepIcon::Terminal => "terminal",
        StepIcon::Edit => "file-edit",
        StepIcon::Read => "file-read",
        StepIcon::Search => "search",
        StepIcon::Web => "browser-window",
        StepIcon::Think => "thought",
        StepIcon::Agent => "subagents",
        StepIcon::Tool => "tool",
    }
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Look {
    pub open: bool,
    pub details: Vec<String>,
    pub cwd: String,
    pub room: u16,
    pub scale: u16,
}

pub fn sums(files: &[FileChange]) -> (usize, u32, u32) {
    let mut seen = HashSet::new();
    let (mut added, mut removed) = (0, 0);
    for f in files {
        seen.insert(f.path.as_str());
        added += f.added;
        removed += f.removed;
    }
    (seen.len(), added, removed)
}

pub fn bubble(t: &Theme, words: &str, room: f32) -> Node {
    let most = (room - 64. - 32.).max(80.);
    row().at_end().pl(64.).child(div().bg(t.bub).round(20.).py(10.).px(16.).child(text(words.to_string()).font(17., 25.).track(-0.17).hug(most).color(t.text).can_pick()))
}

fn user(t: &Theme, words: &str, pictures: u32, key: Option<String>, waiting: bool, failed: bool, room: f32) -> Node {
    let bubble = (!words.is_empty()).then(|| bubble(t, words, room).when(waiting, |n| n.opacity(0.6)));
    let wrap = if pictures == 0 {
        bubble.unwrap_or_else(div)
    } else {
        let label = if pictures == 1 { "1 picture".to_string() } else { format!("{pictures} pictures") };
        let chip = row().gap(6.).h(30.).px(12.).bg(t.bub).round(15.).text_size(15.).color(t.soft).self_end().child(icon("image", 17.)).child(text(label));
        col().gap(8.).child(chip).kids(bubble)
    };
    if waiting {
        return col().gap(4.).child(wrap).child(text("Sending").font(13., 17.).color(t.muted).self_end().mr(6.));
    }
    if !failed {
        return wrap;
    }
    let (a, b) = (key.clone().unwrap_or_default(), key.unwrap_or_default());
    let again = text("Try again").weight(500).color(t.text).role(Role::Button).tap(move |s: &mut Chat, cx| s.retry(cx, a.clone()));
    let drop = text("Remove").color(t.muted).role(Role::Button).tap(move |s: &mut Chat, cx| s.discard(cx, b.clone()));
    col()
        .gap(6.)
        .child(wrap)
        .child(row().gap(14.).self_end().mr(6.).font(14., 20.).child(text("Not sent").color(t.bad)).child(again).child(drop))
}

fn diff_line(t: &Theme, l: &DiffLine) -> Node {
    if l.sign == 2 {
        return text("⋯").font(13., 20.).color(t.faint).px(10.);
    }
    let (bg, mark) = match l.sign {
        1 => (Some(t.good_bg), "+"),
        -1 => (Some(t.bad_bg), "-"),
        _ => (None, " "),
    };
    let ink = match l.sign {
        1 => t.good,
        -1 => t.bad,
        _ => t.faint,
    };
    row()
        .min_w(0.)
        .pr(12.)
        .maybe(bg, |n, c| n.bg(c))
        .child(text(if l.number > 0 { l.number.to_string() } else { String::new() }).mono().font(12., 20.).color(t.faint).w(34.).text_right().shrink0())
        .child(text(mark).mono().font(13., 20.).color(ink).w(18.).text_center().shrink0())
        .child(text(short(&l.text)).mono().font(13., 20.).color(t.text).nowrap())
}

fn short(words: &str) -> String {
    match words.char_indices().nth(400) {
        Some((at, _)) => format!("{}\u{2026}", &words[..at]),
        None => words.to_string(),
    }
}

pub fn diff(t: &Theme, f: &FileChange) -> Node {
    let lines: Vec<Node> = f.lines.iter().take(400).map(|l| diff_line(t, l)).collect();
    let more = f.lines.len().saturating_sub(400);
    col()
        .bg(if t.dark { t.code } else { t.fill })
        .round(12.)
        .clip()
        .child(scroll().across().key(("diff", f.path.clone(), f.lines.len())).child(col().py(6.).kids(lines)))
        .when(more > 0, |n| n.child(text(format!("{more} more lines")).font(13., 20.).color(t.muted).pad(0., 12., 8., 12.)))
}

fn output(t: &Theme, words: &str) -> Node {
    let whole = super::md::folded(words);
    let lines: Vec<&str> = whole.lines().collect();
    let shown = if lines.len() > 40 { lines[lines.len() - 40..].join("\n") } else { whole.clone() };
    col()
        .bg(if t.dark { t.code } else { t.fill })
        .round(12.)
        .clip()
        .child(scroll().across().key(("out", words.len())).child(text(shown).mono().font(13., 20.).color(t.soft).nowrap().copies(words).p(12.)))
}

fn step(t: &Theme, s: &StepView, look: &Look, live: bool) -> Node {
    let right = if live {
        None
    } else if let Some(note) = &s.note {
        Some(text(note.clone()).text_size(15.).nowrap().shrink0().when(note == "Failed", |n| n.color(t.bad)))
    } else if !s.files.is_empty() {
        let (_, a, r) = sums(&s.files);
        Some(kit::pm(t, a, r))
    } else {
        None
    };
    let label = super::rel(&s.label, &look.cwd).to_string();
    let open = look.details.contains(&s.id);
    let has = !s.output.trim().is_empty() || s.files.iter().any(|f| !f.lines.is_empty());
    let id = s.id.clone();
    let line = kit::ran(t, step_icon(s.icon), &s.verb, &label, s.running, right)
        .when(s.failed && s.note.is_none(), |n| n.color(t.bad))
        .when(has, |n| n.say(format!("{} {}", s.verb, label)).role(Role::Button).tap(move |c: &mut Chat, cx| c.toggle_detail(cx, &id)));
    if !open || !has {
        return line;
    }
    let mut more = col().gap(8.).pt(4.).pb(8.);
    for f in &s.files {
        more = more.child(diff(t, f));
    }
    if s.files.is_empty() {
        more = more.child(if s.icon == StepIcon::Think { text(s.output.clone()).font(15., 22.).color(t.muted).can_pick() } else { output(t, &s.output) });
    }
    col().child(line).child(more)
}

fn steps(t: &Theme, id: i64, summary: &str, running: bool, list: &[StepView], look: &Look) -> Node {
    if let [only] = list {
        return div().child(step(t, only, look, running));
    }
    let open = running || look.open;
    let head = kit::summary(t, summary, open).say(summary.to_string()).tap(move |c: &mut Chat, cx| c.toggle_steps(cx, id));
    if !open {
        return div().child(head);
    }
    let rows: Vec<Node> = list.iter().map(|s| step(t, s, look, running)).collect();
    if running {
        return col().kids(rows);
    }
    div().child(head).child(col().pt(4.).kids(rows))
}

fn notice(t: &Theme, warning: bool, title: &str, detail: Option<&str>) -> Node {
    let named = |words: &str| words.strip_prefix("vouy ").map_or_else(|| words.to_string(), |rest| format!("Vouy {rest}"));
    row()
        .gap(10.)
        .items_start()
        .child(icon(if warning { "alert" } else { "info" }, 18.).color(if warning { t.wait } else { t.muted }).mt(3.))
        .child(col().flex1().child(text(named(title)).font(15., 22.).color(t.soft)).kids(detail.map(|d| text(named(d)).font(14., 20.).color(t.muted))))
}

fn error(t: &Theme, words: &str) -> Node {
    row()
        .gap(10.)
        .items_start()
        .p(14.)
        .bg(t.bad_bg)
        .round(14.)
        .child(icon("alert", 18.).color(t.bad).mt(2.))
        .child(text(words.to_string()).font(15., 22.).color(t.text).flex1().can_pick())
}

pub fn grow(mut n: Node, k: f32) -> Node {
    n.font.size = n.font.size.map(|s| s * k);
    n.font.line = n.font.line.map(|l| (l * k).round());
    if let Inside::Text { spans, .. } = &mut n.inside {
        for s in spans {
            s.font.size = s.font.size.map(|v| v * k);
            s.font.line = s.font.line.map(|l| (l * k).round());
        }
    }
    n.kids = std::mem::take(&mut n.kids).into_iter().map(|c| grow(c, k)).collect();
    n
}

pub fn draw(t: &Theme, r: &Row, look: &Look) -> Node {
    let n = shown(t, r, look).keep_size();
    if look.scale == 100 || look.scale == 0 { n } else { grow(n, f32::from(look.scale) / 100.) }
}

pub fn parts(blocks: &[Block]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    for i in 1..blocks.len() {
        let joined = matches!(blocks[i], Block::Item { .. }) && matches!(blocks[i - 1], Block::Item { .. });
        if i - from >= PART && !joined {
            out.push((from, i));
            from = i;
        }
    }
    out.push((from, blocks.len()));
    out
}

pub fn part(t: &Theme, r: &Row, look: &Look, (from, to): (usize, usize)) -> Node {
    let RowKind::Answer { blocks, .. } = &r.kind else { return draw(t, r, look) };
    let k = f32::from(look.scale) / 100.;
    let n = md::answer(t, blocks.get(from..to).unwrap_or_default()).keep_size();
    let n = if look.scale == 100 || look.scale == 0 { n } else { grow(n, k) };
    if from == 0 { n } else { div().child(n.mt(-4.)) }
}

fn shown(t: &Theme, r: &Row, look: &Look) -> Node {
    match &r.kind {
        RowKind::User { text: words, pictures, key, waiting, failed } => user(t, words, *pictures, key.clone(), *waiting, *failed, f32::from(look.room)),
        RowKind::Answer { blocks, .. } => md::answer(t, blocks),
        RowKind::Steps { summary, running, steps: list, .. } => steps(t, r.id, summary, *running, list, look),
        RowKind::Notice { warning, title, detail } => notice(t, *warning, title, detail.as_deref()),
        RowKind::Error { text: words } => error(t, words),
        RowKind::Media { path, sound } => super::media::draw(t, r.id, path, *sound, &super::media::Kept::Loading, false, &look.cwd),
    }
}

pub fn actions(t: &Theme, words: String, undo: Option<String>, speaking: bool) -> Node {
    let one = |name: &str, label: &str| center().size(36.).round(18.).color(t.muted).say(label).role(Role::Button).child(icon(name, 19.));
    let copy = words.clone();
    row()
        .gap(8.)
        .ml(-8.)
        .child(one("copy", "Copy").does(move |cx| {
            cx.copy(copy.clone());
            cx.toast("Copied");
        }))
        .child(one(if speaking { "stop" } else { "speak" }, if speaking { "Stop reading" } else { "Read out loud" }).tap(move |c: &mut Chat, cx| c.speak(cx, &words)))
        .kids(undo.map(|id| one("undo", "Undo").go(Route::Undo(id))))
}

pub fn changes_words(files: usize, narrow: bool) -> String {
    let words = if files == 1 { "1 file".to_string() } else { format!("{files} files") };
    if narrow { words } else { format!("{words} changed") }
}

pub fn changes(t: &Theme, files: usize, added: u32, removed: u32, cwd: String, narrow: bool) -> Node {
    let words = changes_words(files, narrow);
    row()
        .gap(12.)
        .h(54.)
        .pad(0., 9., 0., 16.)
        .round(16.)
        .bg(t.fill)
        .text_size(16.)
        .say(format!("{}, review", changes_words(files, false)))
        .role(Role::Button)
        .child(text(words).weight(500).flex1().one_line())
        .child(kit::pm(t, added, removed))
        .child(center().h(36.).px(15.).round(18.).bg(t.fill2).child(text("Review").text_size(15.).weight(500).nowrap()))
        .go(Route::Changes(cwd))
}

pub fn older(t: &Theme) -> Node {
    crate::ui::center().h(40.).key("older").say("Loading earlier messages").child(kit::spin(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_answer_splits_but_never_inside_a_list() {
        let words: String = (0..100).map(|i| if i % 10 < 5 { format!("- item {i}\n") } else { format!("\npara {i}\n\n") }).collect();
        let blocks = crate::markdown::blocks(&words);
        let all = parts(&blocks);
        assert!(all.len() > 1);
        assert_eq!(all.first().map(|p| p.0), Some(0));
        assert_eq!(all.last().map(|p| p.1), Some(blocks.len()));
        for w in all.windows(2) {
            assert_eq!(w[0].1, w[1].0);
            let at = w[1].0;
            assert!(!(matches!(blocks[at], Block::Item { .. }) && matches!(blocks[at - 1], Block::Item { .. })));
        }
    }

    #[test]
    fn changes_say_less_on_a_narrow_phone() {
        assert_eq!(changes_words(2, false), "2 files changed");
        assert_eq!(changes_words(1, false), "1 file changed");
        assert_eq!(changes_words(2, true), "2 files");
        assert_eq!(changes_words(1, true), "1 file");
    }

    #[test]
    fn changes_add_up_by_file() {
        let f = |p: &str, a, r| FileChange { path: p.into(), added: a, removed: r, lines: vec![] };
        assert_eq!(sums(&[f("a", 11, 2), f("b", 8, 2), f("a", 1, 0)]), (2, 20, 4));
    }
}
