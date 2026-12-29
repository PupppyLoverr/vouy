//! A text field, cut down from `app/src/ui/text_input.rs` of vo.uy. It has one line, or grows with its text.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use crate::theme::Theme;
use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, GlobalElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Role, ShapedLine,
    SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::*;

actions!(
    field,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        ShowCharacterPalette,
        Cancel,
        StepUp,
        StepDown,
        BigStepUp,
        BigStepDown,
        FineStepUp,
        FineStepDown,
        Next,
        Previous,
        Paste,
        Cut,
        Copy,
        Submit,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        SelectHome,
        SelectEnd,
        DeleteWordLeft,
        DeleteToStart,
        Break,
        LineUp,
        LineDown,
        SelectLineUp,
        SelectLineDown,
        Undo,
        Redo,
    ]
);

pub struct Field {
    pub(super) focus_handle: FocusHandle,
    pub(super) content: SharedString,
    pub(super) placeholder: SharedString,
    name: SharedString,
    pub(super) selected_range: Range<usize>,
    selection_reversed: bool,
    pub(super) marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    pub(super) last_bounds: Option<Bounds<Pixels>>,
    pub(super) is_selecting: bool,
    scroll_x: Pixels,
    text_size: f32,
    by_mouse: bool,
    /// The most lines that show at once. A field with more than one takes line breaks.
    pub(super) rows: usize,
    pub(super) lines: super::area::Lines,
    past: Vec<(SharedString, usize)>,
    undone: Vec<(SharedString, usize)>,
    _watches: [gpui::Subscription; 2],
}

pub enum FieldEvent {
    Changed,
    Submit,
    Blur,
    Cancel,
    Step(f32),
    /// A picture or files were pasted into a field with several lines.
    Picture(Arc<gpui::Image>),
    Files(Vec<PathBuf>),
}

const LINE: f32 = 18.;
const MAX_PAST: usize = 100;

impl EventEmitter<FieldEvent> for Field {}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("Field")),
        KeyBinding::new("delete", Delete, Some("Field")),
        KeyBinding::new("left", Left, Some("Field")),
        KeyBinding::new("right", Right, Some("Field")),
        KeyBinding::new("shift-left", SelectLeft, Some("Field")),
        KeyBinding::new("shift-right", SelectRight, Some("Field")),
        KeyBinding::new(key!("a"), SelectAll, Some("Field")),
        KeyBinding::new(key!("v"), Paste, Some("Field")),
        KeyBinding::new(key!("c"), Copy, Some("Field")),
        KeyBinding::new(key!("x"), Cut, Some("Field")),
        KeyBinding::new("home", Home, Some("Field")),
        KeyBinding::new("end", End, Some("Field")),
        KeyBinding::new("enter", Submit, Some("Field")),
        KeyBinding::new("alt-left", WordLeft, Some("Field")),
        KeyBinding::new("alt-right", WordRight, Some("Field")),
        KeyBinding::new("ctrl-left", WordLeft, Some("Field")),
        KeyBinding::new("ctrl-right", WordRight, Some("Field")),
        KeyBinding::new("shift-alt-left", SelectWordLeft, Some("Field")),
        KeyBinding::new("shift-alt-right", SelectWordRight, Some("Field")),
        KeyBinding::new("shift-ctrl-left", SelectWordLeft, Some("Field")),
        KeyBinding::new("shift-ctrl-right", SelectWordRight, Some("Field")),
        KeyBinding::new("cmd-left", Home, Some("Field")),
        KeyBinding::new("cmd-right", End, Some("Field")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-a", Home, Some("Field")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-e", End, Some("Field")),
        KeyBinding::new("escape", Cancel, Some("Field")),
        KeyBinding::new("up", StepUp, Some("Field")),
        KeyBinding::new("down", StepDown, Some("Field")),
        KeyBinding::new("shift-up", BigStepUp, Some("Field")),
        KeyBinding::new("shift-down", BigStepDown, Some("Field")),
        KeyBinding::new("alt-up", FineStepUp, Some("Field")),
        KeyBinding::new("alt-down", FineStepDown, Some("Field")),
        KeyBinding::new("tab", Next, Some("Field")),
        KeyBinding::new("shift-tab", Previous, Some("Field")),
        KeyBinding::new("shift-home", SelectHome, Some("Field")),
        KeyBinding::new("shift-end", SelectEnd, Some("Field")),
        KeyBinding::new("shift-cmd-left", SelectHome, Some("Field")),
        KeyBinding::new("shift-cmd-right", SelectEnd, Some("Field")),
        KeyBinding::new("alt-backspace", DeleteWordLeft, Some("Field")),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, Some("Field")),
        KeyBinding::new("cmd-backspace", DeleteToStart, Some("Field")),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some("Field")),
        KeyBinding::new("shift-enter", Break, Some("Area")),
        KeyBinding::new("up", LineUp, Some("Area")),
        KeyBinding::new("down", LineDown, Some("Area")),
        KeyBinding::new("shift-up", SelectLineUp, Some("Area")),
        KeyBinding::new("shift-down", SelectLineDown, Some("Area")),
        KeyBinding::new(key!("z"), Undo, Some("Area")),
        KeyBinding::new(key!("shift-z"), Redo, Some("Area")),
        KeyBinding::new(key!("y"), Redo, Some("Area")),
    ]);
}

impl Field {
    pub fn new(placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(true);
        let blur = cx.on_blur(&focus_handle, window, |this, _, cx| {
            if this.rows == 1 {
                this.selected_range = 0..0;
            }
            this.marked_range = None;
            this.is_selecting = false;
            this.scroll_x = px(0.);
            cx.emit(FieldEvent::Blur);
            cx.notify();
        });
        // Tab lands on the whole value, a click where it points.
        let focus = cx.on_focus(&focus_handle, window, |this, window, cx| {
            if !std::mem::take(&mut this.by_mouse) && this.rows == 1 {
                this.selected_range = 0..this.content.len();
                this.selection_reversed = false;
                window.notify_text_selection_changed(&this.focus_handle);
                cx.notify();
            }
        });
        Self {
            focus_handle,
            content: "".into(),
            placeholder: placeholder.into(),
            name: "".into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            scroll_x: px(0.),
            text_size: 12.5,
            by_mouse: false,
            rows: 1,
            lines: Default::default(),
            past: Vec::new(),
            undone: Vec::new(),
            _watches: [blur, focus],
        }
    }

    pub fn text_size(mut self, size: f32) -> Self {
        self.text_size = size;
        self
    }

    /// Lets the field grow with its text, up to this many lines.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows.max(1);
        self
    }

    /// Replaces the text without telling anyone, for values that come from the document.
    pub fn sync(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.content.as_ref() != text {
            self.content = SharedString::from(text.to_string());
            let end = self.content.len();
            self.selected_range = end..end;
            self.selection_reversed = false;
            self.marked_range = None;
            (self.past, self.undone) = Default::default();
            cx.notify();
        }
    }

    /// What a screen reader calls the field. Without it the placeholder is read.
    pub fn set_name(&mut self, name: impl Into<SharedString>) {
        self.name = name.into();
    }

    pub fn set_placeholder(&mut self, text: impl Into<SharedString>) {
        self.placeholder = text.into();
    }

    /// Where the field was drawn last, in the window.
    pub fn place(&self) -> Option<Bounds<Pixels>> {
        self.last_bounds
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// Focuses the field with its whole text selected.
    pub fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    /// Types a text where the caret is and keeps the caret behind it.
    pub fn put_in(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.by_mouse = !self.focus_handle.is_focused(window);
        window.focus(&self.focus_handle, cx);
        self.replace_text_in_range(None, text, window, cx);
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Submit);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Cancel);
    }

    fn line_break(&mut self, _: &Break, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn line_up(&mut self, _: &LineUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.above(self.cursor_offset(), -1), window, cx);
    }

    fn line_down(&mut self, _: &LineDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.above(self.cursor_offset(), 1), window, cx);
    }

    fn select_line_up(&mut self, _: &SelectLineUp, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.above(self.cursor_offset(), -1), window, cx);
    }

    fn select_line_down(&mut self, _: &SelectLineDown, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.above(self.cursor_offset(), 1), window, cx);
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.past.pop() {
            self.undone.push((self.content.clone(), self.cursor_offset()));
            self.put_back(back, window, cx);
        }
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.undone.pop() {
            self.past.push((self.content.clone(), self.cursor_offset()));
            self.put_back(back, window, cx);
        }
    }

    fn put_back(&mut self, (text, at): (SharedString, usize), window: &mut Window, cx: &mut Context<Self>) {
        self.content = text;
        self.marked_range = None;
        cx.emit(FieldEvent::Changed);
        self.move_to(at.min(self.content.len()), window, cx);
    }

    /// Keeps the text for undo. Typing goes back by words.
    fn keep(&mut self, new: &str) {
        if self.rows == 1 || self.marked_range.is_some() {
            return;
        }
        let word = new.chars().count() == 1 && !new.contains(char::is_whitespace) && self.selected_range.is_empty();
        let within = self.content[..self.selected_range.start].chars().next_back().is_some_and(|c| !c.is_whitespace());
        if !(word && within && !self.past.is_empty() && self.undone.is_empty()) {
            self.past.push((self.content.clone(), self.selected_range.end));
            if self.past.len() > MAX_PAST {
                self.past.remove(0);
            }
        }
        self.undone.clear();
    }

    fn step_up(&mut self, _: &StepUp, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Step(1.));
    }

    fn step_down(&mut self, _: &StepDown, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Step(-1.));
    }

    fn big_step_up(&mut self, _: &BigStepUp, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Step(10.));
    }

    fn big_step_down(&mut self, _: &BigStepDown, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Step(-10.));
    }

    fn fine_step_up(&mut self, _: &FineStepUp, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Step(0.1));
    }

    fn fine_step_down(&mut self, _: &FineStepDown, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Step(-0.1));
    }

    fn next(&mut self, _: &Next, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_next(cx);
    }

    fn previous(&mut self, _: &Previous, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_prev(cx);
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    fn word_start(&self, offset: usize) -> usize {
        let mut found = 0;
        for (i, w) in self.content.split_word_bound_indices() {
            if i >= offset {
                break;
            }
            if w.chars().any(|c| c.is_alphanumeric()) {
                found = i;
            }
        }
        found
    }

    fn word_end(&self, offset: usize) -> usize {
        for (i, w) in self.content.split_word_bound_indices() {
            let e = i + w.len();
            if e > offset && w.chars().any(|c| c.is_alphanumeric()) {
                return e;
            }
        }
        self.content.len()
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        let t = self.word_start(self.selected_range.start.min(self.cursor_offset()));
        self.move_to(t, window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        let t = self.word_end(self.selected_range.end.max(self.cursor_offset()));
        self.move_to(t, window, cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.word_start(self.cursor_offset()), window, cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.word_end(self.cursor_offset()), window, cx);
    }

    fn select_home(&mut self, _: &SelectHome, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_edges().start, window, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_edges().end, window, cx);
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.word_start(self.cursor_offset()), window, cx);
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete_to_start(&mut self, _: &DeleteToStart, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.line_edges().start, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_edges().start, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_edges().end, window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let entering = !self.focus_handle.is_focused(window);
        self.by_mouse = entering;
        window.focus(&self.focus_handle, cx);
        window.request_virtual_keyboard();
        cx.stop_propagation();
        if entering && event.click_count == 1 && self.rows == 1 {
            self.move_to(0, window, cx);
            self.select_to(self.content.len(), window, cx);
            return;
        }
        self.is_selecting = true;

        let at = self.index_for_mouse_position(event.position);
        if event.click_count >= 3 {
            self.move_to(0, window, cx);
            self.select_to(self.content.len(), window, cx);
        } else if event.click_count == 2 {
            let a = self.word_start(at + 1).min(at);
            let b = self.word_end(at).max(at);
            self.move_to(a, window, cx);
            self.select_to(b, window, cx);
        } else if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn show_character_palette(&mut self, _: &ShowCharacterPalette, window: &mut Window, _: &mut Context<Self>) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        if self.rows > 1 {
            for entry in item.entries() {
                match entry {
                    ClipboardEntry::Image(image) => return cx.emit(FieldEvent::Picture(Arc::new(image.clone()))),
                    ClipboardEntry::ExternalPaths(files) => return cx.emit(FieldEvent::Files(files.paths().to_vec())),
                    ClipboardEntry::String(_) => {}
                }
            }
            if let Some(text) = item.text() {
                self.replace_text_in_range(None, &text.replace("\r\n", "\n").replace('\r', "\n"), window, cx);
            }
        } else if let Some(text) = item.text() {
            let line = text.replace(['\r', '\n'], " ");
            self.replace_text_in_range(None, line.trim(), window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    pub(super) fn cursor_offset(&self) -> usize {
        if self.selection_reversed { self.selected_range.start } else { self.selected_range.end }
    }

    pub(super) fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        if self.rows > 1 {
            return self.index_at(position);
        }

        let (Some(bounds), Some(line)) = (self.last_bounds, &self.last_layout) else { return 0 };
        line.closest_index_for_x(position.x - bounds.left() + self.scroll_x).min(self.content.len())
    }

    pub(super) fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content.grapheme_indices(true).rev().find_map(|(idx, _)| (idx < offset).then_some(idx)).unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content.grapheme_indices(true).find_map(|(idx, _)| (idx > offset).then_some(idx)).unwrap_or(self.content.len())
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(&mut self, _ignore_disabled_input: bool, _window: &mut Window, _cx: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected_range), reversed: self.selection_reversed })
    }

    fn set_selected_text_range(&mut self, range_utf16: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(&mut self, range_utf16: Option<Range<usize>>, new_text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let range =
            range_utf16.as_ref().map(|range_utf16| self.range_from_utf16(range_utf16)).or(self.marked_range.clone()).unwrap_or(self.selected_range.clone());

        self.keep(new_text);
        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range =
            range_utf16.as_ref().map(|range_utf16| self.range_from_utf16(range_utf16)).or(self.marked_range.clone()).unwrap_or(self.selected_range.clone());

        self.keep(new_text);
        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;

        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(&mut self, range_utf16: Range<usize>, bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        if self.rows > 1 {
            return self.lines.bounds(range, bounds);
        }
        let line = self.last_layout.as_ref()?;
        let x = |index: usize| bounds.left() - self.scroll_x + line.x_for_index(index.min(line.text.len()));
        Some(Bounds::from_corners(point(x(range.start), bounds.top()), point(x(range.end), bounds.bottom())))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx).into_iter().collect()
    }

    fn character_index_for_point(&mut self, point: gpui::Point<Pixels>, _window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        self.last_bounds?.localize(&point)?;
        Some(self.offset_to_utf16(self.index_for_mouse_position(point)))
    }
}

struct TextElement {
    input: Entity<Field>,
}

struct PrepaintState {
    line: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    scroll_x: Pixels,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = px(LINE).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let content = input.content.clone();
        let selected = input.selected_range.clone();
        let cursor = input.cursor_offset();
        let style = window.text_style();
        let t = Theme::get(cx);
        let (text, color) = if content.is_empty() { (input.placeholder.clone(), t.faint) } else { (content, style.color) };
        let run = TextRun { len: text.len(), font: style.font(), color, background_color: None, underline: None, strikethrough: None };
        let mut runs = Vec::new();
        let mut push = |len: usize, marked: bool| {
            if len > 0 {
                let underline = marked.then_some(UnderlineStyle { color: Some(run.color), thickness: px(1.), wavy: false });
                runs.push(TextRun { len, underline, ..run.clone() });
            }
        };
        match &input.marked_range {
            Some(mark) if !input.content.is_empty() => {
                push(mark.start, false);
                push(mark.end - mark.start, true);
                push(text.len() - mark.end, false);
            }
            _ => push(text.len(), false),
        }
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(text, font_size, &runs, None);
        let x = if input.content.is_empty() { px(0.) } else { line.x_for_index(cursor) };
        let mut scroll_x = input.scroll_x.max(x - bounds.size.width + px(3.)).min(x).max(px(0.));
        // A field that is only read shows the start of its text.
        if line.width <= bounds.size.width || !input.focus_handle.is_focused(window) {
            scroll_x = px(0.);
        }
        let left = bounds.left() - scroll_x;
        if input.focus_handle.is_focused(window) {
            super::fold::light_shell(bounds);
        }
        let cursor = selected.is_empty().then(|| fill(Bounds::new(point(left + x, bounds.top() + px(1.)), size(px(1.5), bounds.size.height - px(2.))), t.text));
        let selection = (!selected.is_empty()).then(|| {
            let (a, b) = (line.x_for_index(selected.start), line.x_for_index(selected.end));
            fill(Bounds::from_corners(point(left + a, bounds.top()), point(left + b, bounds.bottom())), t.selection)
        });
        PrepaintState { line: Some(line), cursor, selection, scroll_x }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.input.clone()), cx);
        if let Some(selection) = prepaint.selection.take() {
            window.paint_quad(selection)
        }
        let line = prepaint.line.take();
        let scroll_x = prepaint.scroll_x;
        let origin = point(bounds.left() - scroll_x, bounds.top());
        let input_entity = self.input.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase == gpui::DispatchPhase::Capture {
                input_entity.update(cx, |i, cx| {
                    if i.is_selecting {
                        let at = i.index_for_mouse_position(e.position);
                        i.select_to(at, window, cx);
                    }
                });
            }
        });
        let input_entity = self.input.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _w, cx| {
            if phase == gpui::DispatchPhase::Capture {
                input_entity.update(cx, |i, _| i.is_selecting = false);
            }
        });
        if let Some(line) = &line {
            let _ = line.paint(origin, window.line_height(), gpui::TextAlign::Left, None, window, cx);
        }

        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }

        self.input.update(cx, |input, _cx| {
            input.last_layout = line;
            input.last_bounds = Some(bounds);
            input.scroll_x = scroll_x;
        });
    }
}

impl Render for Field {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = self.rows > 1;
        let name = if self.name.is_empty() { self.placeholder.clone() } else { self.name.clone() };
        div()
            .id(("field", cx.entity_id()))
            .role(Role::TextInput)
            .aria_label(name)
            .aria_value(self.content.clone())
            .flex()
            .key_context(if area { "Field Area" } else { "Field" })
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_to_start))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::step_up))
            .on_action(cx.listener(Self::step_down))
            .on_action(cx.listener(Self::big_step_up))
            .on_action(cx.listener(Self::big_step_down))
            .on_action(cx.listener(Self::fine_step_up))
            .on_action(cx.listener(Self::fine_step_down))
            .on_action(cx.listener(Self::next))
            .on_action(cx.listener(Self::previous))
            .w_full()
            .overflow_hidden()
            .when(area, |d| {
                d.on_action(cx.listener(Self::line_break))
                    .on_action(cx.listener(Self::line_up))
                    .on_action(cx.listener(Self::line_down))
                    .on_action(cx.listener(Self::select_line_up))
                    .on_action(cx.listener(Self::select_line_down))
                    .on_action(cx.listener(Self::undo))
                    .on_action(cx.listener(Self::redo))
                    .on_scroll(cx.listener(|this, e: &gpui::ScrollEvent, _, cx| {
                        this.lines.scroll_by(e.delta.pixel_delta(px(super::area::LINE)).y);
                        cx.stop_propagation();
                        cx.notify();
                    }))
            })
            .line_height(px(if area { super::area::LINE } else { LINE }))
            .text_size(px(self.text_size))
            .font_weight(gpui::FontWeight::NORMAL)
            .map(|d| if area { d.child(super::area::AreaElement(cx.entity())) } else { d.child(TextElement { input: cx.entity() }) })
    }
}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
