// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Editing the text of one layer on the canvas: caret, selection, styles, input methods and undo.

use std::ops::Range;
use std::time::Instant;

use unicode_segmentation::UnicodeSegmentation;
use vds_doc::{ListItem, ListKind, NodeId, NodeKind, Rect, TextProps, TextRun, TextStyle, Vec2, lists_for_splice, paragraph_index, paragraph_ranges};
use vds_engine::{layout, textmeasure as measure};
use vds_render::TextGeometry;

use crate::canvas::insert_layer;
use crate::editor::{EditError, EditResult, Editor, refit_text};

/// A pause longer than this starts a new undo step.
const BURST_SECONDS: f64 = 1.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Up,
    Down,
    DocStart,
    DocEnd,
}

/// An open text layer. The document shows a preview until [`TextEdit::finish`];
/// until then only this session may change the document. Offsets are bytes
/// into the text, always between two characters as a reader sees them.
pub struct TextEdit {
    id: NodeId,
    caret: usize,
    anchor: usize,
    /// The x position to keep while the caret moves up and down.
    goal: Option<f32>,
    /// Where the caret was placed when its offset has two places, between left to right and right to left text.
    hint: Option<f32>,
    /// What a double or triple click selected, for a drag that follows.
    grain: Grain,
    marked: Option<Range<usize>>,
    /// The text before the input method began to compose.
    composing: Option<Snap>,
    log: Log,
    clock: Instant,
    live: bool,
    /// [`Editor::state`] at the start, when the layer had no text yet.
    fresh: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit {
    Character,
    Word,
    Paragraph,
}

struct Grain {
    unit: Unit,
    range: Range<usize>,
}

impl TextEdit {
    /// Opens a text layer with the caret at its end.
    pub fn start(editor: &Editor, id: NodeId) -> EditResult<Self> {
        let NodeKind::Text(t) = &editor.node(id)?.kind else {
            return Err(EditError::invalid("That layer has no text to edit."));
        };
        let end = t.content.len();
        Ok(Self {
            id,
            caret: end,
            anchor: end,
            goal: None,
            hint: None,
            grain: Grain { unit: Unit::Character, range: end..end },
            marked: None,
            composing: None,
            log: Log::default(),
            clock: Instant::now(),
            live: false,
            fresh: t.content.is_empty().then(|| editor.state()),
        })
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn content<'a>(&self, editor: &'a Editor) -> &'a str {
        self.text(editor).map_or("", |(t, _)| &t.content)
    }

    /// The selected bytes, empty at the caret when nothing is selected.
    pub fn range(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// Whether the caret is at the start of the selection.
    pub fn is_reversed(&self) -> bool {
        self.caret < self.anchor
    }

    pub fn selected_text<'a>(&self, editor: &'a Editor) -> &'a str {
        self.content(editor).get(self.range()).unwrap_or("")
    }

    fn text<'a>(&self, editor: &'a Editor) -> Option<(&'a TextProps, Vec2)> {
        let n = editor.doc.get(self.id)?;
        match &n.kind {
            NodeKind::Text(t) => Some((t, n.size)),
            _ => None,
        }
    }

    // Changes

    /// Replaces the selection. One typed character joins the undo step before it, longer text stands alone.
    pub fn insert(&mut self, editor: &mut Editor, text: &str) {
        self.replace(editor, None, text);
    }

    /// Replaces a range in UTF-16 units, or what the input method marked, or the selection. Ends the composition.
    pub fn replace(&mut self, editor: &mut Editor, range_utf16: Option<Range<usize>>, text: &str) {
        let text = clean(text);
        let range = self.replaced(editor, range_utf16);
        let composed = self.composing.take();
        self.marked = None;
        if text.is_empty() && range.is_empty() && composed.is_none() {
            return;
        }
        let typed = composed.is_none() && text.graphemes(true).count() == 1 && text != "\n";
        let step = match composed {
            Some(before) => Step::Since(Box::new(before)),
            None if typed => Step::Burst { typing: true, new_word: begins_word(self.content(editor), range.start, &text) },
            None => Step::Alone,
        };
        self.edit(editor, step, |t, caret| {
            *caret = splice(t, range, &text);
            if typed && text == " " {
                begin_list(t, caret);
            }
        });
    }

    fn replaced(&self, editor: &Editor, range_utf16: Option<Range<usize>>) -> Range<usize> {
        let content = self.content(editor);
        match range_utf16 {
            Some(r) => whole_range(content, range_from_utf16(content, r)),
            None => self.marked.clone().unwrap_or_else(|| self.range()),
        }
    }

    /// Shows text an input method is still composing, in place of `range_utf16`,
    /// the earlier marked text or the selection. `selected_utf16` is the part it
    /// selects, counted from the start of `text`; the caret goes to the end without it.
    pub fn set_marked(&mut self, editor: &mut Editor, range_utf16: Option<Range<usize>>, text: &str, selected_utf16: Option<Range<usize>>) {
        let text = clean(text);
        let range = self.replaced(editor, range_utf16);
        if self.composing.is_none() {
            self.composing = self.snap(editor);
        }
        let start = range.start;
        self.edit(editor, Step::None, |t, caret| *caret = splice(t, range, &text));
        if text.is_empty() {
            self.unmark(editor);
            return;
        }
        self.marked = Some(start..start + text.len());
        if let Some(selected) = selected_utf16.map(|r| range_from_utf16(&text, r)) {
            self.anchor = start + selected.start;
            self.caret = start + selected.end;
        }
    }

    /// The bytes an input method is composing.
    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    /// Accepts the marked text as it is.
    pub fn unmark(&mut self, editor: &Editor) {
        self.marked = None;
        if let Some(before) = self.composing.take()
            && self.text(editor).is_some_and(|(t, _)| *t != before.text)
        {
            self.log.record(before, Kind::Alone, self.clock.elapsed().as_secs_f64(), true);
        }
    }

    /// Deletes the selection or the character before the caret. At the start of a list item it ends the item.
    pub fn backspace(&mut self, editor: &mut Editor) {
        self.unmark(editor);
        let caret = self.caret;
        if self.range().is_empty()
            && let Some((t, _)) = self.text(editor)
            && let Some(lists) = less_nested(t, caret, false)
        {
            self.edit(editor, Step::Alone, |t, _| t.set_paragraph_lists(&lists));
            return;
        }
        self.delete(editor, prev_grapheme);
    }

    pub fn delete_forward(&mut self, editor: &mut Editor) {
        self.unmark(editor);
        self.delete(editor, next_grapheme);
    }

    pub fn delete_word_back(&mut self, editor: &mut Editor) {
        self.unmark(editor);
        self.delete(editor, prev_word);
    }

    fn delete(&mut self, editor: &mut Editor, to: fn(&str, usize) -> usize) {
        let mut range = self.range();
        if range.is_empty() {
            let other = to(self.content(editor), self.caret);
            range = self.caret.min(other)..self.caret.max(other);
        }
        if !range.is_empty() {
            self.edit(editor, Step::Burst { typing: false, new_word: false }, |t, caret| *caret = splice(t, range, ""));
        }
    }

    /// Starts a new paragraph. In an empty list item it ends the item instead.
    pub fn newline(&mut self, editor: &mut Editor) {
        self.unmark(editor);
        let caret = self.caret;
        if self.range().is_empty()
            && let Some((t, _)) = self.text(editor)
            && let Some(lists) = less_nested(t, caret, true)
        {
            self.edit(editor, Step::Alone, |t, _| t.set_paragraph_lists(&lists));
            return;
        }
        self.insert(editor, "\n");
    }

    /// Changes the style of the selected text, or of all text when nothing is
    /// selected. Alignment and paragraph spacing always count for the whole layer.
    pub fn style(&mut self, editor: &mut Editor, f: impl Fn(&mut TextStyle)) {
        self.unmark(editor);
        let range = self.range();
        let (caret, anchor) = (self.caret, self.anchor);
        self.edit(editor, Step::Style, |t, _| restyle(t, range, &f));
        (self.caret, self.anchor) = (caret, anchor);
    }

    /// Makes the selected paragraphs, or the one with the caret, items of a list or none.
    pub fn set_list(&mut self, editor: &mut Editor, kind: Option<ListKind>) {
        self.unmark(editor);
        let range = self.range();
        let (caret, anchor) = (self.caret, self.anchor);
        self.edit(editor, Step::Alone, |t, _| {
            let paragraphs = paragraph_ranges(&t.content);
            let mut lists = t.paragraph_lists();
            for (list, p) in lists.iter_mut().zip(paragraphs) {
                if p.start <= range.end && range.start <= p.end {
                    *list = kind.map(|kind| ListItem { kind, level: list.map_or(0, |l| l.level) });
                }
            }
            t.set_paragraph_lists(&lists);
        });
        (self.caret, self.anchor) = (caret, anchor);
    }

    /// The list all the paragraphs belong to that `set_list` would change.
    pub fn list(&self, editor: &Editor) -> Option<ListKind> {
        let (t, _) = self.text(editor)?;
        let range = self.range();
        let mut kinds = t
            .paragraph_lists()
            .into_iter()
            .zip(paragraph_ranges(&t.content))
            .filter(|(_, p)| p.start <= range.end && range.start <= p.end)
            .map(|(list, _)| list.map(|l| l.kind));
        let first = kinds.next().flatten()?;
        kinds.all(|k| k == Some(first)).then_some(first)
    }

    /// The style at the start of the selection, which text typed at the caret gets.
    pub fn current_style(&self, editor: &Editor) -> Option<TextStyle> {
        let (t, _) = self.text(editor)?;
        let range = self.range();
        Some(if range.is_empty() { typing_style(t, range.start) } else { style_at(t, range.start) }.clone())
    }

    /// Takes back the last change of this session. False when there is none.
    pub fn undo(&mut self, editor: &mut Editor) -> bool {
        self.unmark(editor);
        let Some(now) = self.snap(editor) else { return false };
        let to = self.log.undo(now);
        self.restore(editor, to)
    }

    pub fn redo(&mut self, editor: &mut Editor) -> bool {
        self.unmark(editor);
        let Some(now) = self.snap(editor) else { return false };
        let to = self.log.redo(now);
        self.restore(editor, to)
    }

    fn restore(&mut self, editor: &mut Editor, to: Option<Snap>) -> bool {
        let Some(to) = to else { return false };
        self.show(editor, to.text);
        self.select(to.anchor, to.caret);
        true
    }

    fn snap(&self, editor: &Editor) -> Option<Snap> {
        self.text(editor).map(|(t, _)| Snap { text: t.clone(), caret: self.caret, anchor: self.anchor })
    }

    /// Runs `f` on a copy of the text and shows the result. `f` gets the caret to move.
    fn edit(&mut self, editor: &mut Editor, step: Step, f: impl FnOnce(&mut TextProps, &mut usize)) {
        let Some(before) = self.snap(editor) else { return };
        let mut text = before.text.clone();
        let mut caret = self.caret;
        f(&mut text, &mut caret);
        let now = self.clock.elapsed().as_secs_f64();
        let changed = text != before.text;
        match step {
            Step::Since(first) if text != first.text => self.log.record(*first, Kind::Alone, now, true),
            Step::Burst { typing, new_word } if changed => self.log.record(before, if typing { Kind::Typing } else { Kind::Deleting }, now, new_word),
            Step::Style if changed => self.log.record(before, Kind::Style, now, false),
            Step::Alone if changed => self.log.record(before, Kind::Alone, now, true),
            _ => {}
        }
        if changed {
            self.show(editor, text);
        }
        self.select(caret, caret);
    }

    fn show(&mut self, editor: &mut Editor, text: TextProps) {
        if !self.live {
            editor.commit_live();
            self.live = true;
        }
        let id = self.id;
        editor.preview(|doc, ed| {
            if let Some(n) = ed.node(doc, id)
                && let NodeKind::Text(t) = &mut n.kind
            {
                if t.style != text.style {
                    let paint_only = TextStyle { fills: text.style.fills.clone(), ..t.style.clone() } == text.style;
                    n.style_refs.remove(if paint_only { "fill" } else { "text" });
                }
                *t = text;
            }
            refit_text(doc, ed, id);
            layout::relayout_up(doc, ed, id);
        });
    }

    fn select(&mut self, anchor: usize, caret: usize) {
        self.anchor = anchor;
        self.caret = caret;
        self.goal = None;
        self.hint = None;
        self.grain = Grain { unit: Unit::Character, range: caret..caret };
    }

    // Caret and selection

    /// Moves the caret. Left and right follow the screen, also in right to left text.
    pub fn move_caret(&mut self, editor: &Editor, motion: Motion, extend: bool) {
        self.unmark(editor);
        let Some((t, size)) = self.text(editor) else { return };
        let (s, caret, range) = (t.content.as_str(), self.caret.min(t.content.len()), self.range());
        let g = shaped(t, size);
        let (mut goal, mut hint) = (None, None);
        let to = match motion {
            Motion::Left | Motion::Right | Motion::WordLeft | Motion::WordRight => {
                let right = matches!(motion, Motion::Right | Motion::WordRight);
                let forward = right != measure::run_rtl_in(&g, caret);
                if matches!(motion, Motion::WordLeft | Motion::WordRight) {
                    if forward { next_word(s, caret) } else { prev_word(s, caret) }
                } else if !extend && !range.is_empty() {
                    if forward { range.end } else { range.start }
                } else if let Some((at, x)) = measure::move_visual_in(&g, s, caret, self.hint, if right { 1 } else { -1 }) {
                    hint = Some(x);
                    at
                } else if right != g.lines[measure::line_of(&g, caret)].rtl {
                    next_grapheme(s, caret)
                } else {
                    prev_grapheme(s, caret)
                }
            }
            Motion::Up | Motion::Down => {
                let x = self.goal.unwrap_or_else(|| caret_place(&g, s, caret, self.hint).0);
                goal = Some(x);
                let line = measure::line_of(&g, caret);
                let next = if motion == Motion::Up { line.checked_sub(1) } else { Some(line + 1) };
                match next.map(|i| g.lines.get(i)) {
                    None => 0,
                    Some(None) => s.len(),
                    Some(Some(l)) => {
                        let (at, x) = measure::hit_in(&g, s, x, l.top + l.height / 2.);
                        hint = Some(x);
                        at
                    }
                }
            }
            Motion::LineStart => measure::line_bounds(t, size, caret).0,
            Motion::LineEnd => measure::line_bounds(t, size, caret).1,
            Motion::DocStart => 0,
            Motion::DocEnd => s.len(),
        };
        self.log.pause();
        self.select(if extend { self.anchor } else { to }, to);
        (self.goal, self.hint) = (goal, hint);
    }

    pub fn select_all(&mut self, editor: &Editor) {
        self.unmark(editor);
        self.log.pause();
        self.select(0, self.content(editor).len());
    }

    /// Selects a range in UTF-16 units, as input methods ask for.
    pub fn select_utf16(&mut self, editor: &Editor, range: Range<usize>) {
        let content = self.content(editor);
        let range = whole_range(content, range_from_utf16(content, range));
        self.log.pause();
        self.select(range.start, range.end);
    }

    /// A press at a point of the layer. `count` 2 selects a word and 3 a paragraph; `extend` keeps the other end.
    pub fn click(&mut self, editor: &Editor, local: Vec2, extend: bool, count: usize) {
        self.unmark(editor);
        let Some((t, size)) = self.text(editor) else { return };
        let (at, x) = measure::hit_in(&shaped(t, size), &t.content, local.x, local.y);
        self.log.pause();
        if extend {
            self.select(self.anchor, at);
        } else {
            let unit = match count {
                0 | 1 => Unit::Character,
                2 => Unit::Word,
                _ => Unit::Paragraph,
            };
            let range = unit_at(&t.content, at, unit);
            self.select(range.start, range.end);
            self.grain = Grain { unit, range };
        }
        if self.caret == at {
            self.hint = Some(x);
        }
    }

    /// Extends the selection of the last [`TextEdit::click`] to a point of the layer, by whole words or paragraphs if that click selected one.
    pub fn drag_to(&mut self, editor: &Editor, local: Vec2) {
        let Some((t, size)) = self.text(editor) else { return };
        let (at, x) = measure::hit_in(&shaped(t, size), &t.content, local.x, local.y);
        self.goal = None;
        self.hint = Some(x);
        if self.grain.unit == Unit::Character {
            self.caret = at;
            return;
        }
        let (first, last) = (self.grain.range.clone(), unit_at(&t.content, at, self.grain.unit));
        (self.anchor, self.caret) = if last.start < first.start { (first.end, last.start) } else { (first.start, last.end.max(first.end)) };
    }

    /// The top of the caret and its height, in the coordinates of the layer.
    pub fn caret(&self, editor: &Editor) -> (Vec2, f32) {
        let Some((t, size)) = self.text(editor) else { return (Vec2::ZERO, 0.) };
        let (x, y, height) = caret_place(&shaped(t, size), &t.content, self.caret, self.hint);
        (Vec2::new(x, y), height)
    }

    /// The selected areas in the coordinates of the layer, at least one for each line.
    pub fn selection_rects(&self, editor: &Editor) -> Vec<Rect> {
        self.rects(editor, self.range())
    }

    /// The areas of any range of bytes, such as marked text.
    pub fn rects(&self, editor: &Editor, range: Range<usize>) -> Vec<Rect> {
        let Some((t, size)) = self.text(editor) else { return Vec::new() };
        measure::selection_rects(t, size, range).into_iter().map(|(x, y, w, h)| Rect::new(x, y, w, h)).collect()
    }

    /// Ends the session as one undo step and returns whether the document
    /// changed. A new layer and its text are one step together; a new layer
    /// that got no text goes away.
    pub fn finish(mut self, editor: &mut Editor) -> EditResult<bool> {
        self.keep(editor)
    }

    /// Puts what was typed so far into the document, as one undo step, and goes on. For saving while the text is open.
    pub fn store(&mut self, editor: &mut Editor) -> EditResult {
        if self.fresh.is_none() || !self.content(editor).is_empty() {
            self.keep(editor)?;
        }
        Ok(())
    }

    fn keep(&mut self, editor: &mut Editor) -> EditResult<bool> {
        self.unmark(editor);
        let was_live = std::mem::take(&mut self.live);
        let Some(state) = self.fresh.take() else {
            return Ok(was_live && editor.commit_live());
        };
        let Some(node) = editor.doc.get(self.id).cloned() else { return Ok(false) };
        let empty = self.content(editor).is_empty();
        if was_live {
            editor.cancel_live();
        }
        let parent = node.parent.unwrap_or(editor.page());
        let index = editor.node(parent)?.children.iter().position(|c| *c == self.id).unwrap_or(0);
        if editor.state() == state && self.take_back_insertion(editor)? {
            if !empty {
                insert_layer(editor, node, parent, index)?;
            }
            return Ok(!empty);
        }
        let id = self.id;
        if empty {
            return editor
                .transact(|doc, tx| {
                    tx.cmd(doc, vds_doc::Command::Remove { id })?;
                    layout::relayout_around(doc, &mut tx.ed, parent);
                    Ok(())
                })
                .map(|(_, changed)| changed);
        }
        editor.edit_nodes(&[id], |n| {
            n.kind = node.kind.clone();
            n.style_refs = node.style_refs.clone();
        })
    }

    /// Undoes the last step for good if it did nothing but add this layer.
    fn take_back_insertion(&self, editor: &mut Editor) -> EditResult<bool> {
        let count = editor.doc.nodes.len();
        if !editor.undo()? {
            return Ok(false);
        }
        if editor.doc.get(self.id).is_none() && editor.doc.nodes.len() + 1 == count {
            editor.forget_undone();
            return Ok(true);
        }
        editor.redo()?;
        Ok(false)
    }
}

// UTF-16, which input methods count in

/// A range of bytes of `s` in UTF-16 units.
pub fn range_to_utf16(s: &str, range: Range<usize>) -> Range<usize> {
    let units = |at: usize| s.char_indices().take_while(|(i, _)| *i < at).map(|(_, c)| c.len_utf16()).sum();
    units(range.start)..units(range.end)
}

/// A range in UTF-16 units of `s` in bytes, cut to the text. A place inside a character counts as its start.
pub fn range_from_utf16(s: &str, range: Range<usize>) -> Range<usize> {
    let byte = |unit: usize| {
        let mut seen = 0;
        for (i, c) in s.char_indices() {
            seen += c.len_utf16();
            if seen > unit {
                return i;
            }
        }
        s.len()
    };
    let start = byte(range.start);
    start..byte(range.end).max(start)
}

// Places on screen

/// The shaped lines with one cluster for each character. The shaper returns a flag without a
/// glyph of its own as two, and the caret would stop between them.
fn shaped(t: &TextProps, size: Vec2) -> TextGeometry {
    let mut g = TextGeometry::clone(&measure::geometry(t, size));
    let starts: Vec<usize> = t.content.grapheme_indices(true).map(|(i, _)| i).collect();
    for l in &mut g.lines {
        l.glyphs.dedup_by(|b, a| {
            let (first, last) = if a.rtl { (&*b, &*a) } else { (&*a, &*b) };
            let split = a.rtl == b.rtl && (first.start == last.start || (first.end == last.start && starts.binary_search(&last.start).is_err()));
            if split {
                a.start = a.start.min(b.start);
                a.end = a.end.max(b.end);
                a.w = b.x + b.w - a.x;
            }
            split
        });
    }
    g
}

/// The x, top and height of the caret at `at`: nearest to `hint`, or else behind the text before it.
fn caret_place(g: &TextGeometry, content: &str, at: usize, hint: Option<f32>) -> (f32, f32, f32) {
    let l = &g.lines[measure::line_of(g, at)];
    let stops = measure::caret_stops(content, l);
    let far = |s: &measure::Stop| (s.at.abs_diff(at), hint.map_or(if s.trail { 0. } else { 1. }, |x| (s.x - x).abs()));
    let best = stops.iter().min_by(|a, b| {
        let (a, b) = (far(a), far(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    (best.map_or(l.empty_x, |s| s.x), l.top, l.height)
}

// Characters, words and paragraphs

fn whole_range(s: &str, range: Range<usize>) -> Range<usize> {
    let (mut a, mut b) = (range.start.min(s.len()), range.end.min(s.len()));
    while !s.is_char_boundary(a) {
        a -= 1;
    }
    while !s.is_char_boundary(b) {
        b += 1;
    }
    a..b.max(a)
}

fn prev_grapheme(s: &str, at: usize) -> usize {
    s.get(..at).unwrap_or(s).grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
}

fn next_grapheme(s: &str, at: usize) -> usize {
    s.get(at..).and_then(|rest| rest.graphemes(true).next()).map_or(s.len(), |g| at + g.len())
}

fn is_word(w: &str) -> bool {
    w.chars().any(|c| c.is_alphanumeric() || c == '_')
}

/// The start of the word at or before `at`.
fn prev_word(s: &str, at: usize) -> usize {
    s.split_word_bound_indices().take_while(|(i, _)| *i < at).filter(|(_, w)| is_word(w)).last().map_or(0, |(i, _)| i)
}

/// The end of the word at or after `at`.
fn next_word(s: &str, at: usize) -> usize {
    s.split_word_bound_indices().map(|(i, w)| (i + w.len(), w)).find(|(end, w)| *end > at && is_word(w)).map_or(s.len(), |(end, _)| end)
}

fn unit_at(s: &str, at: usize, unit: Unit) -> Range<usize> {
    match unit {
        Unit::Character => at..at,
        Unit::Word => {
            let last = s.split_word_bound_indices().take_while(|(i, _)| *i <= at).last();
            last.map_or(0..0, |(i, w)| i..i + w.len())
        }
        Unit::Paragraph => paragraph_ranges(s).get(paragraph_index(s, at)).cloned().unwrap_or(at..at),
    }
}

fn begins_word(s: &str, at: usize, typed: &str) -> bool {
    let before = s.get(..at).and_then(|s| s.chars().next_back());
    before.is_some_and(char::is_whitespace) && typed.chars().next().is_some_and(|c| !c.is_whitespace())
}

/// Text without control characters; tabs become spaces.
fn clean(s: &str) -> String {
    let tidy = |c: char| match c {
        '\t' => Some(' '),
        '\u{2028}' | '\u{2029}' => Some('\n'),
        c if c.is_control() && c != '\n' => None,
        c => Some(c),
    };
    s.replace("\r\n", "\n").replace('\r', "\n").chars().filter_map(tidy).collect()
}

// Runs: the layer has a base style, and runs hold the full style of parts that differ from it

struct Part {
    range: Range<usize>,
    style: TextStyle,
}

/// The style of the whole text as parts without gaps.
fn parts(t: &TextProps) -> Vec<Part> {
    let len = t.content.len();
    let mut cuts: Vec<usize> = t.runs.iter().flat_map(|r| [r.start.min(len), r.end.min(len)]).chain([0, len]).collect();
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2).map(|w| Part { range: w[0]..w[1], style: style_at(t, w[0]).clone() }).collect()
}

/// Writes parts back as few runs as possible. One style for everything becomes the base style.
fn set_parts(t: &mut TextProps, parts: Vec<Part>) {
    let mut merged: Vec<Part> = Vec::new();
    for p in parts.into_iter().filter(|p| !p.range.is_empty()) {
        match merged.last_mut() {
            Some(last) if last.style == p.style => last.range.end = p.range.end,
            _ => merged.push(p),
        }
    }
    if let [one] = merged.as_slice() {
        t.style = one.style.clone();
        t.runs.clear();
        return;
    }
    t.runs = merged.into_iter().filter(|p| p.style != t.style).map(|p| TextRun { start: p.range.start, end: p.range.end, style: p.style }).collect();
}

fn cut(parts: &mut Vec<Part>, at: usize) {
    if let Some(i) = parts.iter().position(|p| p.range.start < at && at < p.range.end) {
        let rest = Part { range: at..parts[i].range.end, style: parts[i].style.clone() };
        parts[i].range.end = at;
        parts.insert(i + 1, rest);
    }
}

fn style_at(t: &TextProps, at: usize) -> &TextStyle {
    t.runs.iter().rev().find(|r| r.start <= at && at < r.end).map_or(&t.style, |r| &r.style)
}

/// The style of the character before `at`, or of the first one.
fn typing_style(t: &TextProps, at: usize) -> &TextStyle {
    let before = t.content.get(..at).and_then(|s| s.char_indices().next_back());
    style_at(t, before.map_or(0, |(i, _)| i))
}

/// Replaces a range of the text and returns the end of the new part. It takes
/// the style of the first replaced character, or of the one before the caret.
fn splice(t: &mut TextProps, range: Range<usize>, new: &str) -> usize {
    let range = whole_range(&t.content, range);
    let end = range.start + new.len();
    let style = if range.is_empty() { typing_style(t, range.start) } else { style_at(t, range.start) }.clone();
    let lists = lists_for_splice(t, range.clone(), new);
    let mut parts = parts(t);
    cut(&mut parts, range.start);
    cut(&mut parts, range.end);
    let first = parts.iter().position(|p| p.range.start >= range.start).unwrap_or(parts.len());
    parts.retain(|p| p.range.end <= range.start || p.range.start >= range.end);
    for p in &mut parts[first..] {
        p.range = p.range.start - range.end + end..p.range.end - range.end + end;
    }
    parts.insert(first, Part { range: range.start..end, style });
    t.content.replace_range(range, new);
    if t.content.is_empty() {
        t.runs.clear();
    } else {
        set_parts(t, parts);
    }
    if let Some(lists) = lists {
        t.set_paragraph_lists(&lists);
    }
    end
}

fn restyle(t: &mut TextProps, range: Range<usize>, f: &impl Fn(&mut TextStyle)) {
    let all = range.is_empty();
    let mut parts = parts(t);
    cut(&mut parts, range.start);
    cut(&mut parts, range.end);
    let mut base = t.style.clone();
    f(&mut base);
    let (align_h, align_v, spacing) = (base.align_h, base.align_v, base.paragraph_spacing);
    if all {
        t.style = base;
    }
    let whole = |s: &mut TextStyle| (s.align_h, s.align_v, s.paragraph_spacing) = (align_h, align_v, spacing);
    whole(&mut t.style);
    for p in &mut parts {
        if all || (p.range.start >= range.start && p.range.end <= range.end) {
            f(&mut p.style);
        }
        whole(&mut p.style);
    }
    if !parts.is_empty() {
        set_parts(t, parts);
    }
}

// Lists

/// Turns `- ` or `1. ` typed at the start of a paragraph into a list item.
fn begin_list(t: &mut TextProps, caret: &mut usize) {
    let i = paragraph_index(&t.content, *caret);
    let Some(start) = paragraph_ranges(&t.content).get(i).map(|p| p.start) else { return };
    let kind = match t.content.get(start..*caret) {
        Some("- " | "* ") => ListKind::Bullet,
        Some("1. ") => ListKind::Numbered,
        _ => return,
    };
    let mut lists = t.paragraph_lists();
    if lists.get(i).copied().flatten().is_some() {
        return;
    }
    *caret = splice(t, start..*caret, "");
    lists[i] = Some(ListItem { kind, level: 0 });
    t.set_paragraph_lists(&lists);
}

/// The lists with the item that starts at `caret` moved out one level, or ended. `None` when no item starts there.
fn less_nested(t: &TextProps, caret: usize, only_empty: bool) -> Option<Vec<Option<ListItem>>> {
    let i = paragraph_index(&t.content, caret);
    let paragraph = paragraph_ranges(&t.content).get(i).cloned()?;
    let mut lists = t.paragraph_lists();
    let item = lists.get(i).copied().flatten()?;
    if paragraph.start != caret || (only_empty && !paragraph.is_empty()) {
        return None;
    }
    lists[i] = item.level.checked_sub(1).map(|level| ListItem { level, ..item });
    Some(lists)
}

// Undo inside the session

struct Snap {
    text: TextProps,
    caret: usize,
    anchor: usize,
}

enum Step {
    None,
    /// Typing or deleting, which joins the step before it when it follows quickly.
    Burst {
        typing: bool,
        new_word: bool,
    },
    Style,
    Alone,
    /// Everything since an earlier moment.
    Since(Box<Snap>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Typing,
    Deleting,
    Style,
    Alone,
}

#[derive(Default)]
struct Log {
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last: Option<(Kind, f64)>,
}

impl Log {
    fn record(&mut self, before: Snap, kind: Kind, now: f64, apart: bool) {
        let joins = !apart && kind != Kind::Alone && self.last.is_some_and(|(k, at)| k == kind && now - at < BURST_SECONDS);
        self.last = Some((kind, now));
        self.redo.clear();
        if !joins {
            self.undo.push(before);
        }
    }

    fn pause(&mut self) {
        self.last = None;
    }

    fn undo(&mut self, now: Snap) -> Option<Snap> {
        let to = self.undo.pop()?;
        self.redo.push(now);
        self.last = None;
        Some(to)
    }

    fn redo(&mut self, now: Snap) -> Option<Snap> {
        let to = self.redo.pop()?;
        self.undo.push(now);
        self.last = None;
        Some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::testing::*;
    use crate::canvas::{Drag, DragKind, Mods, new_text};
    use vds_doc::{Node, TextAlignH, TextAutoResize};

    const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";

    fn open(content: &str) -> (Editor, NodeId, TextEdit) {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put(&mut e, page, |id| Node::text(id, rect(0., 0., 1., 1.), content, Default::default()));
        let mut ed = vds_engine::edit::Edit::new();
        refit_text(&mut e.doc, &mut ed, id);
        let t = TextEdit::start(&e, id).unwrap();
        (e, id, t)
    }

    fn props(e: &Editor, id: NodeId) -> &TextProps {
        match &e.node(id).unwrap().kind {
            NodeKind::Text(t) => t,
            _ => panic!(),
        }
    }

    #[test]
    fn lists_of_the_selected_paragraphs() {
        let (mut e, id, mut t) = open("one\ntwo\nthree");
        t.select_utf16(&e, 5..9);
        assert_eq!(t.list(&e), None);
        t.set_list(&mut e, Some(ListKind::Bullet));
        assert_eq!(t.list(&e), Some(ListKind::Bullet));
        t.select_utf16(&e, 0..9);
        assert_eq!(t.list(&e), None, "not all of them are");
        t.select_utf16(&e, 5..9);
        let kinds = |e: &Editor| props(e, id).paragraph_lists().iter().map(|l| l.map(|l| l.kind)).collect::<Vec<_>>();
        assert_eq!((kinds(&e), t.range()), (vec![None, Some(ListKind::Bullet), Some(ListKind::Bullet)], 5..9));
        assert!(t.undo(&mut e));
        assert_eq!(kinds(&e), [None; 3]);
        t.select_all(&e);
        t.set_list(&mut e, Some(ListKind::Numbered));
        t.set_list(&mut e, None);
        assert_eq!(kinds(&e), [None; 3]);
        t.finish(&mut e).unwrap();
    }

    fn runs(e: &Editor, id: NodeId) -> Vec<(usize, usize, u16)> {
        props(e, id).runs.iter().map(|r| (r.start, r.end, r.style.font_weight)).collect()
    }

    fn bold(s: &mut TextStyle) {
        s.font_weight = 700;
    }

    #[test]
    fn a_session_is_one_step_that_undoes_exactly() {
        let (mut e, id, mut t) = open("Hello");
        let before = text_of(&e);
        let size = e.node(id).unwrap().size;
        for c in [" ", "w", "o", "r", "l", "d"] {
            t.insert(&mut e, c);
        }
        t.newline(&mut e);
        t.insert(&mut e, "again\r\nand\tagain\u{7}");
        assert_eq!(t.content(&e), "Hello world\nagain\nand again");
        assert!(e.node(id).unwrap().size.y > size.y * 2.);
        assert!(t.finish(&mut e).unwrap());
        assert!(e.undo().unwrap());
        assert_eq!(text_of(&e), before);
        assert!(!e.can_undo());
        e.redo().unwrap();
        assert_eq!(props(&e, id).content, "Hello world\nagain\nand again");
    }

    #[test]
    fn deleting_takes_whole_characters() {
        let (mut e, _, mut t) = open(&format!("e\u{301}{FAMILY}x"));
        t.backspace(&mut e);
        t.backspace(&mut e);
        assert_eq!(t.content(&e), "e\u{301}");
        t.move_caret(&e, Motion::Left, false);
        assert_eq!(t.range(), 0..0);
        t.delete_forward(&mut e);
        assert_eq!(t.content(&e), "");
        t.backspace(&mut e);
        t.delete_forward(&mut e);
        assert_eq!(t.content(&e), "");
    }

    #[test]
    fn the_caret_steps_over_clusters() {
        let text = format!("a{FAMILY}e\u{301}\u{1F1FA}\u{1F1FE}b");
        let (e, _, mut t) = open(&text);
        t.move_caret(&e, Motion::DocStart, false);
        let mut stops = vec![0];
        while t.range().start < text.len() {
            t.move_caret(&e, Motion::Right, false);
            stops.push(t.range().start);
        }
        let want: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).chain([text.len()]).collect();
        assert_eq!(stops, want);
        for at in want.iter().rev().skip(1) {
            t.move_caret(&e, Motion::Left, false);
            assert_eq!(t.range().start, *at);
        }
    }

    #[test]
    fn the_caret_does_not_stop_inside_a_flag() {
        let (e, _, mut t) = open("\u{1F1FA}\u{1F1FE}");
        let end = t.caret(&e).0.x;
        assert_eq!(end, t.rects(&e, 0..8).iter().map(|r| r.x + r.w).fold(0., f32::max));
        t.click(&e, v(end * 0.45, 5.), false, 1);
        assert_eq!((t.range(), t.caret(&e).0.x), (0..0, 0.));
        t.click(&e, v(end * 0.55, 5.), false, 1);
        assert_eq!((t.range(), t.caret(&e).0.x), (8..8, end));
    }

    #[test]
    fn moves_by_word_line_and_text() {
        let (mut e, _, mut t) = open("one two\nthree four");
        t.move_caret(&e, Motion::WordLeft, false);
        assert_eq!(t.range(), 14..14);
        t.move_caret(&e, Motion::LineStart, true);
        assert_eq!((t.range(), t.is_reversed()), (8..14, true));
        assert_eq!(t.selected_text(&e), "three ");
        t.move_caret(&e, Motion::Right, false);
        assert_eq!(t.range(), 14..14);
        t.move_caret(&e, Motion::Up, false);
        t.move_caret(&e, Motion::Down, false);
        assert_eq!(t.range(), 14..14);
        t.move_caret(&e, Motion::Up, false);
        t.move_caret(&e, Motion::Up, false);
        assert_eq!(t.range(), 0..0);
        t.move_caret(&e, Motion::WordRight, false);
        assert_eq!(t.range(), 3..3);
        t.move_caret(&e, Motion::LineEnd, false);
        assert_eq!(t.range(), 7..7);
        t.move_caret(&e, Motion::DocEnd, false);
        t.delete_word_back(&mut e);
        assert_eq!(t.content(&e), "one two\nthree ");
    }

    #[test]
    fn arrows_follow_the_screen_in_right_to_left_text() {
        let (e, _, mut t) = open("\u{5E9}\u{5DC}\u{5D5}\u{5DD}");
        t.move_caret(&e, Motion::DocStart, false);
        let x = t.caret(&e).0.x;
        t.move_caret(&e, Motion::Left, false);
        assert_eq!(t.range(), 2..2);
        assert!(t.caret(&e).0.x < x);
    }

    #[test]
    fn clicks_select_words_and_paragraphs_and_drags_extend_them() {
        let (e, _, mut t) = open("one two three\nfour");
        let mut probe = TextEdit::start(&e, t.id()).unwrap();
        let mut at = |byte: usize| {
            probe.select_utf16(&e, byte..byte);
            let (p, h) = probe.caret(&e);
            v(p.x + 1., p.y + h / 2.)
        };
        t.click(&e, at(5), false, 1);
        assert_eq!(t.range(), 5..5);
        t.click(&e, at(9), true, 1);
        assert_eq!(t.range(), 5..9);
        t.click(&e, at(5), false, 2);
        assert_eq!(t.selected_text(&e), "two");
        t.drag_to(&e, at(9));
        assert_eq!(t.selected_text(&e), "two three");
        t.drag_to(&e, at(1));
        assert_eq!((t.selected_text(&e), t.is_reversed()), ("one two", true));
        t.click(&e, at(5), false, 3);
        assert_eq!(t.selected_text(&e), "one two three");
        t.drag_to(&e, at(15));
        assert_eq!(t.selection_rects(&e).len(), 2);
        t.select_all(&e);
        assert_eq!(t.range(), 0..18);
    }

    #[test]
    fn styles_split_and_join_runs() {
        let (mut e, id, mut t) = open("one two three");
        t.select_utf16(&e, 4..7);
        t.style(&mut e, bold);
        assert_eq!(runs(&e, id), [(4, 7, 700)]);
        assert_eq!(t.selected_text(&e), "two");
        t.move_caret(&e, Motion::Right, false);
        t.insert(&mut e, "!");
        assert_eq!(runs(&e, id), [(4, 8, 700)]);
        assert_eq!(t.current_style(&e).unwrap().font_weight, 700);
        t.move_caret(&e, Motion::DocStart, false);
        t.insert(&mut e, "\u{E9}");
        assert_eq!(runs(&e, id), [(6, 10, 700)]);
        t.select_utf16(&e, 3..7);
        t.backspace(&mut e);
        assert_eq!((t.content(&e), runs(&e, id)), ("\u{E9}ono! three", vec![(4, 6, 700)]));
        t.style(&mut e, bold);
        assert!(runs(&e, id).is_empty());
        assert_eq!(props(&e, id).style.font_weight, 700);
    }

    #[test]
    fn alignment_counts_for_the_whole_layer() {
        let (mut e, id, mut t) = open("one two");
        e.doc.get_mut(id).unwrap().style_refs.insert("text".into(), "s".into());
        t.select_utf16(&e, 0..3);
        t.style(&mut e, |s| {
            s.align_h = TextAlignH::Center;
            s.font_weight = 700;
        });
        let p = props(&e, id);
        assert_eq!((p.style.align_h, p.style.font_weight), (TextAlignH::Center, 400));
        assert_eq!(p.runs[0].style.align_h, TextAlignH::Center);
        assert_eq!(runs(&e, id), [(0, 3, 700)]);
        assert!(e.node(id).unwrap().style_refs.is_empty());
    }

    #[test]
    fn undo_goes_back_word_by_word() {
        let (mut e, _, mut t) = open("");
        for c in "one two".chars() {
            t.insert(&mut e, &c.to_string());
        }
        t.insert(&mut e, " pasted text");
        t.backspace(&mut e);
        let mut seen = vec![t.content(&e).to_owned()];
        while t.undo(&mut e) {
            seen.push(t.content(&e).to_owned());
        }
        assert_eq!(seen, ["one two pasted tex", "one two pasted text", "one two", "one ", ""]);
        assert!(t.redo(&mut e) && t.redo(&mut e));
        assert_eq!((t.content(&e), t.range()), ("one two", 7..7));
        t.insert(&mut e, "!");
        assert!(!t.redo(&mut e));
    }

    #[test]
    fn a_pause_or_a_caret_move_starts_a_new_step() {
        let snap = || Snap { text: TextProps::default(), caret: 0, anchor: 0 };
        let mut log = Log::default();
        log.record(snap(), Kind::Typing, 0., false);
        log.record(snap(), Kind::Typing, 0.9, false);
        assert_eq!(log.undo.len(), 1);
        log.record(snap(), Kind::Typing, 2., false);
        assert_eq!(log.undo.len(), 2);
        log.pause();
        log.record(snap(), Kind::Typing, 2.1, false);
        log.record(snap(), Kind::Deleting, 2.2, false);
        assert_eq!(log.undo.len(), 4);
    }

    #[test]
    fn composing_shows_marks_and_is_one_undo_step() {
        let (mut e, _, mut t) = open("a\u{1F600}b");
        t.move_caret(&e, Motion::Left, false);
        t.set_marked(&mut e, None, "\u{306B}", None);
        t.set_marked(&mut e, None, "\u{306B}\u{307B}", Some(0..1));
        assert_eq!(t.content(&e), "a\u{1F600}\u{306B}\u{307B}b");
        assert_eq!(t.marked_range(), Some(5..11));
        assert_eq!(range_to_utf16(t.content(&e), 5..11), 3..5);
        assert_eq!(t.range(), 5..8);
        assert_eq!(t.rects(&e, 5..11).len(), 1);
        t.insert(&mut e, "\u{65E5}\u{672C}");
        assert_eq!((t.content(&e), t.marked_range()), ("a\u{1F600}\u{65E5}\u{672C}b", None));
        assert!(t.undo(&mut e));
        assert_eq!((t.content(&e), t.range()), ("a\u{1F600}b", 5..5));
        assert!(!t.undo(&mut e));
        assert!(t.redo(&mut e));
        assert_eq!(t.content(&e), "a\u{1F600}\u{65E5}\u{672C}b");
    }

    #[test]
    fn a_dropped_composition_leaves_no_step_and_an_open_one_is_kept() {
        let (mut e, id, mut t) = open("ab");
        t.set_marked(&mut e, None, "x", None);
        t.set_marked(&mut e, None, "", None);
        assert_eq!((t.content(&e), t.marked_range()), ("ab", None));
        assert!(!t.undo(&mut e));
        t.set_marked(&mut e, Some(0..1), "\u{E9}", None);
        assert_eq!(t.content(&e), "\u{E9}b");
        assert!(t.finish(&mut e).unwrap());
        assert_eq!(props(&e, id).content, "\u{E9}b");
    }

    #[test]
    fn input_methods_replace_ranges_in_utf16() {
        let (mut e, _, mut t) = open("\u{1F600}cafe");
        t.replace(&mut e, Some(5..6), "\u{E9}");
        assert_eq!(t.content(&e), "\u{1F600}caf\u{E9}");
        t.replace(&mut e, Some(90..99), "!");
        assert_eq!(t.content(&e), "\u{1F600}caf\u{E9}!");
        assert_eq!(range_from_utf16("\u{1F600}a", 0..1), 0..0);
        assert_eq!(range_from_utf16("\u{1F600}a", 2..3), 4..5);
        assert_eq!(range_to_utf16("\u{1F600}a", 4..5), 2..3);
        #[allow(clippy::reversed_empty_ranges)]
        let backwards = 3..1;
        assert_eq!(range_from_utf16("abcd", backwards), 3..3);
    }

    #[test]
    fn a_new_layer_and_its_text_are_one_step() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (frame, k) = put_row(&mut e, page, 0., 0., 2);
        let before = text_of(&e);
        let id = new_text(&mut e, v(55., 20.)).unwrap();
        let mut t = TextEdit::start(&e, id).unwrap();
        t.insert(&mut e, "hi");
        assert!(t.finish(&mut e).unwrap());
        assert_eq!(e.node(frame).unwrap().children, [k[0], id, k[1]]);
        assert_eq!(e.selection(), [id]);
        let after = text_of(&e);
        e.undo().unwrap();
        assert_eq!(text_of(&e), before);
        assert!(!e.can_undo());
        e.redo().unwrap();
        assert_eq!(text_of(&e), after);
    }

    #[test]
    fn a_new_layer_without_text_goes_away() {
        let mut e = Editor::blank("t");
        let before = text_of(&e);
        let id = new_text(&mut e, v(5., 5.)).unwrap();
        let mut t = TextEdit::start(&e, id).unwrap();
        t.insert(&mut e, "x");
        t.backspace(&mut e);
        assert!(!t.finish(&mut e).unwrap());
        assert_eq!(text_of(&e), before);
        assert!(!e.can_undo() && !e.can_redo() && !e.is_dirty());
    }

    #[test]
    fn a_new_layer_keeps_steps_made_since() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let other = put_rect(&mut e, page, rect(0., 0., 10., 10.));
        for text in ["", "word"] {
            let id = new_text(&mut e, v(5., 5.)).unwrap();
            e.edit_nodes(&[other], |n| n.opacity /= 2.).unwrap();
            let opacity = e.node(other).unwrap().opacity;
            let mut t = TextEdit::start(&e, id).unwrap();
            t.insert(&mut e, text);
            assert!(t.finish(&mut e).unwrap());
            assert_eq!(e.doc.get(id).is_some(), !text.is_empty());
            assert_eq!(e.node(other).unwrap().opacity, opacity);
        }
    }

    #[test]
    fn text_keeps_its_width_and_moves_its_neighbours() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let (frame, k) = put_row(&mut e, page, 0., 0., 1);
        let id = put(&mut e, frame, |id| Node::text(id, rect(0., 0., 60., 20.), "a", Default::default()));
        if let NodeKind::Text(t) = &mut e.doc.get_mut(id).unwrap().kind {
            t.auto_resize = TextAutoResize::Height;
        }
        e.exec(vds_doc::Command::Reparent { id: k[0], parent: frame, index: 1 }).unwrap();
        settle(&mut e, frame);
        let mut t = TextEdit::start(&e, id).unwrap();
        t.insert(&mut e, " longer text that wraps");
        let size = e.node(id).unwrap().size;
        assert!(size.x == 60. && size.y > 40.);
        assert_eq!(e.node(frame).unwrap().size.y, size.y + 20.);
        assert!(t.finish(&mut e).unwrap());
    }

    #[test]
    fn lists_begin_with_a_dash_and_end_when_empty() {
        let (mut e, id, mut t) = open("");
        for c in ["-", " ", "a"] {
            t.insert(&mut e, c);
        }
        assert_eq!((t.content(&e), props(&e, id).lists.len()), ("a", 1));
        t.newline(&mut e);
        assert_eq!(props(&e, id).paragraph_lists().iter().flatten().count(), 2);
        t.newline(&mut e);
        assert_eq!((t.content(&e), props(&e, id).paragraph_lists().iter().flatten().count()), ("a\n", 1));
        t.move_caret(&e, Motion::DocStart, false);
        t.backspace(&mut e);
        assert!(props(&e, id).lists.is_empty());
        assert_eq!(t.content(&e), "a\n");
    }

    #[test]
    fn only_text_layers_open() {
        let mut e = Editor::blank("t");
        let page = e.page();
        let id = put_rect(&mut e, page, rect(0., 0., 10., 10.));
        assert!(matches!(TextEdit::start(&e, id), Err(EditError::Invalid(_))));
        assert!(matches!(TextEdit::start(&e, NodeId(99)), Err(EditError::NoLayer(99))));
    }

    #[test]
    fn a_lost_layer_makes_every_call_a_no_op() {
        let (mut e, id, mut t) = open("text");
        e.exec(vds_doc::Command::Remove { id }).unwrap();
        t.insert(&mut e, "x");
        t.backspace(&mut e);
        t.select_all(&e);
        t.click(&e, v(0., 0.), false, 2);
        assert_eq!((t.content(&e), t.caret(&e)), ("", (Vec2::ZERO, 0.)));
        assert!(!t.finish(&mut e).unwrap());
    }

    #[test]
    fn an_open_session_leaves_an_earlier_drag_as_its_own_step() {
        let (mut e, id, mut t) = open("text");
        let mut d = Drag::begin(&e, &[id], DragKind::Move, v(0., 0.), None).unwrap();
        d.update(&mut e, v(30., 0.), Mods::default(), 0.);
        t.insert(&mut e, "!");
        assert!(t.finish(&mut e).unwrap());
        e.undo().unwrap();
        assert_eq!((props(&e, id).content.as_str(), e.node(id).unwrap().transform.tx), ("text", 30.));
        e.undo().unwrap();
        assert_eq!(e.node(id).unwrap().transform.tx, 0.);
    }
}
