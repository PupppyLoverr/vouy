//! The two small handles beside the line under the pointer: one adds a line
//! below, the other moves the block or opens what can be done with it.

use super::buffer::{Change, Sel};
use super::doc::Doc;
use super::highlight::Kind;
use super::menus::Choice;
use super::page::Open;
use crate::kit::{IconBtn, Item, focus_ring, menu, menu_line, submenu, touch};
use crate::shell::Shell;
use crate::theme::theme;
use eframe::egui;
use egui::{Area, Order, Popup, Rect, Response, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use std::ops::Range;

#[derive(Default)]
pub struct Handles {
    /// The first line of the block they stand beside.
    at: Option<usize>,
    /// The block that is dragged, and the line it would go before.
    held: Option<(Range<usize>, usize)>,
    menu: bool,
}

const SIZE: f32 = 24.0;
const GAP: f32 = 6.0;

/// The lines that belong together with `line`: a piece of code, a table, an item
/// with what is inside it, or the line alone.
fn block_of(doc: &Doc, line: usize) -> Range<usize> {
    let count = doc.lines().len();
    let kind = doc.line(line).kind;
    let (mut start, mut end) = (line, line + 1);
    if kind.is_code() {
        while start > 0 && !doc.opens_code(start) {
            start -= 1;
        }
        while end < count && (doc.opens_code(end - 1) || doc.line(end - 1).kind != Kind::Fence) {
            end += 1;
        }
        return start..end;
    }
    let is_table = |line: usize| matches!(doc.line(line).kind, Kind::Row | Kind::RowRule);
    if is_table(line) {
        while start > 0 && is_table(start - 1) {
            start -= 1;
        }
        while end < count && is_table(end) {
            end += 1;
        }
    } else if kind.is_list() {
        let level = doc.line(line).level;
        while end < count && !is_blank(doc, end) && doc.line(end).level > level {
            end += 1;
        }
    }
    start..end
}

fn is_blank(doc: &Doc, line: usize) -> bool {
    doc.buffer().line(line).trim().is_empty() && !doc.line(line).kind.is_code()
}

/// Puts a block before the line `to`, with the empty lines that keep it apart.
fn moved(doc: &Doc, block: &Range<usize>, to: usize) -> Option<Change> {
    let count = doc.lines().len();
    if to >= block.start && to <= block.end {
        return None;
    }
    let line = |i: usize| doc.buffer().line(i).to_string();
    let (from, until) = (to.min(block.start), to.max(block.end));
    let rest: Vec<usize> = (from..until).filter(|i| !block.contains(i)).collect();
    let mut parts: [Vec<usize>; 2] = [block.clone().collect(), rest];
    if to > block.start {
        parts.swap(0, 1);
    }
    // Lists and tables stay whole, everything else is kept apart by empty lines.
    let blanks = |part: &[usize]| {
        let first = part.iter().take_while(|i| is_blank(doc, **i)).count();
        let last = part[first..].iter().rev().take_while(|i| is_blank(doc, **i)).count();
        (first, part.len() - last)
    };
    let trimmed: Vec<Vec<usize>> = parts
        .iter()
        .map(|part| {
            let (first, last) = blanks(part);
            part[first..last].to_vec()
        })
        .collect();
    if trimmed.iter().any(Vec::is_empty) {
        return None;
    }
    let joined = |a: usize, b: usize| {
        let (a, b) = (doc.line(a).kind, doc.line(b).kind);
        a.is_list() && b.is_list()
    };
    let mut out: Vec<String> = Vec::new();
    let mut put = |part: &[usize], last: &mut Option<usize>| {
        if let Some(last) = *last
            && !joined(last, part[0])
        {
            out.push(String::new());
        }
        out.extend(part.iter().map(|i| line(*i)));
        *last = part.last().copied();
    };
    let mut last = None;
    let before = from.checked_sub(1).filter(|i| !is_blank(doc, *i));
    if before.is_some() {
        last = before;
    }
    put(&trimmed[0], &mut last);
    put(&trimmed[1], &mut last);
    let after = (until < count && !is_blank(doc, until)).then_some(until);
    if after.is_some_and(|after| last.is_some_and(|last| !joined(last, after)))
        || until < count && after.is_none() && is_blank(doc, until - 1)
    {
        out.push(String::new());
    }
    let range = doc.buffer().start(from)..doc.buffer().end(until - 1);
    let text = out.join("\n");
    let first = &line(block.start);
    let at = range.start + text.find(first.as_str()).unwrap_or(0);
    Some(Change::one(range, text, Sel::at(at)))
}

/// The range of a block with the line end that goes with it.
fn whole(doc: &Doc, block: &Range<usize>) -> Range<usize> {
    let count = doc.lines().len();
    let mut end = block.end;
    while end < count && is_blank(doc, end) {
        end += 1;
    }
    if end < count {
        return doc.buffer().start(block.start)..doc.buffer().start(end);
    }
    let start = doc.buffer().start(block.start);
    start.saturating_sub(1)..doc.buffer().len()
}

/// The line before the block above, or the one after the block below.
fn beside(doc: &Doc, block: &Range<usize>, down: bool) -> Option<usize> {
    let mut near: Box<dyn Iterator<Item = usize>> =
        if down { Box::new(block.end..doc.lines().len()) } else { Box::new((0..block.start).rev()) };
    let near = block_of(doc, near.find(|line| !is_blank(doc, *line))?);
    Some(if down { near.end } else { near.start })
}

pub(super) fn show(ui: &Ui, body: Rect, open: &mut Open, shell: &mut Shell) {
    let id = open.editor.id.with("handles");
    let origin = open.editor.origin;
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let doc = &open.editor.doc;
    let line_under = |y: f32| {
        let line = open.editor.line_at_y(y - origin.y);
        (y >= origin.y && y < origin.y + open.editor.tops.last().copied().unwrap_or(0.0)).then_some(line)
    };
    let busy = Popup::is_any_open(ui.ctx()) || open.menus.is_open() || open.editor.is_held();
    if open.handles.held.is_none() && !open.handles.menu && !ui.input(|i| i.pointer.any_down()) {
        let right = origin.x + open.editor.paper.width;
        let near = pointer.filter(|pos| {
            !busy
                && body.contains(*pos)
                && pos.x > origin.x - 60.0
                && pos.x < right
                && ui.input(|i| i.pointer.has_pointer())
        });
        let line = near.and_then(|pos| line_under(pos.y)).map(|line| block_of(doc, line).start);
        open.handles.at = line.filter(|line| {
            // The marks of a heading stand there while it is written.
            let written = open.editor.is_focused() && doc.buffer().line_at(doc.sel.head) == *line;
            !(written && matches!(doc.line(*line).kind, Kind::Heading(_)))
        });
    }
    let Some(line) = open.handles.at.filter(|line| *line < doc.lines().len()) else { return };
    let room = origin.x - body.min.x;
    let both = room >= SIZE * 2.0 + GAP;
    if room < SIZE + GAP {
        return;
    }
    let y = origin.y + open.editor.middle_of(doc.buffer().start(line)) - SIZE / 2.0;
    if y < body.min.y || y + SIZE > body.max.y {
        return;
    }
    let left = origin.x - GAP - if both { SIZE * 2.0 } else { SIZE };
    let block = block_of(doc, line);
    let (mut add, mut act) = (false, None);
    let (mut dragged, mut has_menu) = (None, false);
    Area::new(id).order(Order::Middle).fixed_pos(pos2(left, y)).show(ui.ctx(), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let ink = theme().faint;
            if both {
                add = IconBtn::new("plus", "Add a line below").small().color(ink).show(ui).clicked();
            }
            let hold = grip(ui);
            if hold.dragged() {
                dragged = Some(true);
            } else if hold.drag_stopped() {
                dragged = Some(false);
            }
            has_menu = menu(&hold, 210.0, |ui| act = act_menu(ui)).is_some();
        });
    });
    open.handles.menu = has_menu;
    let now = ui.input(|i| i.time);
    if add {
        let empty = is_blank(doc, line);
        let at = doc.buffer().end(block.end - 1);
        let text = if empty { "/" } else { "\n\n/" };
        open.editor.apply(&Change::one(at..at, text, Sel::at(at + text.len())), now);
        open.editor.focus(ui.ctx());
        open.editor.focused = true;
        open.menus.update(shell, &open.id, &open.editor, true);
        ui.ctx().request_repaint();
        return;
    }
    if let Some(act) = act {
        return do_act(ui, open, shell, &block, act);
    }
    drag(ui, open, &block, dragged, pointer, now);
}

/// Six dots to hold a block by.
fn grip(ui: &mut Ui) -> Response {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(vec2(SIZE, SIZE), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Move this block"));
    ui.painter().rect_filled(rect, 6, touch(&response));
    for i in 0..6 {
        let place = vec2((i % 2) as f32 * 5.0 - 2.5, (i / 2) as f32 * 5.0 - 5.0);
        ui.painter().circle_filled(rect.center() + place, 1.2, if response.hovered() { t.muted } else { t.faint });
    }
    focus_ring(ui, &response, rect, 6);
    response.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag to move, click for more")
}

fn drag(ui: &Ui, open: &mut Open, block: &Range<usize>, dragged: Option<bool>, pointer: Option<egui::Pos2>, now: f64) {
    let escaped =
        open.handles.held.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if escaped {
        open.handles.held = None;
        return ui.ctx().stop_dragging();
    }
    let (Some(goes_on), Some(pos)) = (dragged, pointer) else {
        open.handles.held = None;
        return;
    };
    let (origin, doc) = (open.editor.origin, &open.editor.doc);
    let under = block_of(doc, open.editor.line_at_y(pos.y - origin.y));
    let (top, end) = (origin.y + open.editor.tops[under.start], origin.y + open.editor.tops[under.end]);
    let to = if pos.y < (top + end) / 2.0 { under.start } else { under.end };
    if !goes_on {
        open.handles = Handles::default();
        if let Some(change) = moved(doc, block, to) {
            open.editor.apply(&change, now);
            open.editor.focus(ui.ctx());
        }
        return;
    }
    open.handles.held = Some((block.clone(), to));
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    let t = theme();
    let own = Rect::from_min_max(
        pos2(origin.x - 6.0, origin.y + open.editor.tops[block.start]),
        pos2(origin.x + open.editor.paper.width + 6.0, origin.y + open.editor.tops[block.end]),
    );
    ui.painter().rect_filled(own, 6, t.canvas.gamma_multiply(0.55));
    if to < block.start || to > block.end {
        let y = origin.y + open.editor.tops[to];
        let line = Rect::from_x_y_ranges(origin.x..=origin.x + open.editor.paper.width, y - 1.0..=y + 1.0);
        ui.painter().rect_filled(line, 1, t.accent);
    }
}

#[derive(Clone, Debug)]
enum Act {
    Turn(Choice),
    Copy,
    Up,
    Down,
    Delete,
}

fn act_menu(ui: &mut Ui) -> Option<Act> {
    let mut act = None;
    submenu(ui, Item::new("Turn into").icon("heading"), 180.0, |ui| {
        for (icon, label, choice) in [
            ("heading", "Heading 1", Choice::Heading(1)),
            ("heading", "Heading 2", Choice::Heading(2)),
            ("heading", "Heading 3", Choice::Heading(3)),
            ("list", "List", Choice::List),
            ("numbers", "Numbered list", Choice::Numbers),
            ("checklist", "Checklist", Choice::Checklist),
            ("quote", "Quote", Choice::Quote),
            ("code-block", "Code", Choice::Code),
        ] {
            if Item::new(label).icon(icon).show(ui) {
                act = Some(Act::Turn(choice));
            }
        }
    });
    for (icon, label, what) in [
        ("duplicate", "Duplicate", Act::Copy),
        ("arrow-up", "Move up", Act::Up),
        ("arrow-down", "Move down", Act::Down),
    ] {
        if Item::new(label).icon(icon).show(ui) {
            act = Some(what);
        }
    }
    menu_line(ui);
    if Item::new("Delete").icon("trash").danger().show(ui) {
        act = Some(Act::Delete);
    }
    act
}

fn do_act(ui: &Ui, open: &mut Open, shell: &mut Shell, block: &Range<usize>, act: Act) {
    let doc = &open.editor.doc;
    let lines = doc.buffer().start(block.start)..doc.buffer().end(block.end - 1);
    let change = match act {
        Act::Turn(choice) => {
            open.editor.select(Sel::of(lines));
            open.choose(ui, shell, choice, None);
            open.editor.focus(ui.ctx());
            return;
        }
        Act::Copy => {
            let list = doc.line(block.start).kind.is_list();
            let text = format!("{}{}", if list { "\n" } else { "\n\n" }, &doc.text()[lines.clone()]);
            Some(Change::one(lines.end..lines.end, text.as_str(), Sel::at(lines.end + text.len())))
        }
        Act::Up => beside(doc, block, false).and_then(|to| moved(doc, block, to)),
        Act::Down => beside(doc, block, true).and_then(|to| moved(doc, block, to)),
        Act::Delete => {
            let range = whole(doc, block);
            let at = range.start;
            Some(Change::one(range, "", Sel::at(at)))
        }
    };
    if let Some(change) = change {
        open.editor.apply(&change, ui.input(|i| i.time));
        open.editor.focus(ui.ctx());
    }
    open.handles = Handles::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(text: &str, line: usize, to: impl Fn(&Doc, &Range<usize>) -> Option<usize>) -> String {
        let mut doc = Doc::new(text);
        let block = block_of(&doc, line);
        let to = to(&doc, &block).expect("a place to go to");
        let change = moved(&doc, &block, to).expect("it moves");
        doc.apply(&change, super::super::buffer::Kind::Other, 0.0);
        doc.text().to_string()
    }

    #[test]
    fn a_block_moves_with_all_its_lines() {
        let up = |doc: &Doc, block: &Range<usize>| beside(doc, block, false);
        let down = |doc: &Doc, block: &Range<usize>| beside(doc, block, true);
        assert_eq!(after("one\n\ntwo\n\nthree", 2, up), "two\n\none\n\nthree");
        assert_eq!(after("one\n\ntwo\n\nthree", 2, down), "one\n\nthree\n\ntwo");
        assert_eq!(after("- a\n  - b\n- c\n\nend", 0, down), "- c\n- a\n  - b\n\nend");
        assert_eq!(after("# H\n\n- a\n- b", 3, up), "# H\n\n- b\n- a");
        assert_eq!(after("text\n\n```\na\n\nb\n```\n\nend", 4, up), "```\na\n\nb\n```\n\ntext\n\nend");
        assert_eq!(after("| a |\n|---|\n| b |\n\nend", 2, down), "end\n\n| a |\n|---|\n| b |");
        assert_eq!(after("- a\n- b\n\nend", 0, |_, _| Some(4)), "- b\n\nend\n\n- a");
    }

    #[test]
    fn a_block_goes_with_the_space_after_it() {
        let gone = |text: &str, line: usize| {
            let mut doc = Doc::new(text);
            let range = whole(&doc, &block_of(&doc, line));
            let at = range.start;
            doc.apply(&Change::one(range, "", Sel::at(at)), super::super::buffer::Kind::Other, 0.0);
            doc.text().to_string()
        };
        assert_eq!(gone("one\n\ntwo\n\nthree", 2), "one\n\nthree");
        assert_eq!(gone("one\n\ntwo", 2), "one\n");
        assert_eq!(gone("- a\n- b", 0), "- b");
        assert_eq!(gone("one", 0), "");
    }
}
