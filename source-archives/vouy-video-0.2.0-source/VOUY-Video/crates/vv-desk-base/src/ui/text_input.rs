//! A text field with selection, undo, input methods and, when asked, several rows.

use std::ops::Range;

use crate::theme::Theme;
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::*;

/// Height of one row of text.
const LINE: Pixels = px(20.);
const UNDO_STEPS: usize = 200;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectAll,
        Home,
        End,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        Enter,
        InsertBreak,
        SubmitText,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        SelectHome,
        SelectEnd,
        DeleteWordLeft,
        DeleteWordRight,
        DeleteToStart,
        UndoText,
        RedoText,
        Leave,
    ]
);

/// A single-line or multi-line text field. Make it with `cx.new(|cx| TextInput::new("Name", cx))`, show it inside
/// [`super::field`], and subscribe to [`InputEvent`].
pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Vec<(usize, ShapedLine)>,
    multiline: bool,
    max_rows: usize,
    submit_on_enter: bool,
    mono: bool,
    size: Pixels,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    masked: bool,
    scroll_x: Pixels,
    undo: Vec<(SharedString, Range<usize>)>,
    redo: Vec<(SharedString, Range<usize>)>,
    /// A search field: Esc empties it first.
    search: bool,
    /// The text the field had when the caret came. Esc goes back to it.
    at_focus: Option<SharedString>,
    on_backspace_empty: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    /// Enter was pressed. Holds the text without the space around it.
    Submit(String),
    /// The text is different, by typing or by code.
    Changed,
    /// Escape was pressed. The key goes on to whatever holds the field.
    Cancel,
}

impl EventEmitter<InputEvent> for TextInput {}

// A field's own bindings run before any key listener around it. A list that is steered from a field sits in a "Picker"
// context and handles these instead; `cx.propagate()` hands the key back to the field.
actions!(picker, [PickUp, PickDown, PickEnter]);

/// Must run after the shortcut tables are bound, so that the keys of a field win while it has the focus.
pub fn bind_keys(cx: &mut App) {
    const IN: Option<&str> = Some("TextInput");
    const PICK: Option<&str> = Some("Picker > TextInput");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, IN),
        KeyBinding::new("shift-backspace", Backspace, IN),
        KeyBinding::new("delete", Delete, IN),
        KeyBinding::new("left", Left, IN),
        KeyBinding::new("right", Right, IN),
        KeyBinding::new("up", Up, IN),
        KeyBinding::new("down", Down, IN),
        KeyBinding::new("shift-left", SelectLeft, IN),
        KeyBinding::new("shift-right", SelectRight, IN),
        KeyBinding::new("shift-up", SelectUp, IN),
        KeyBinding::new("shift-down", SelectDown, IN),
        super::bind("secondary-a", SelectAll, IN, cx),
        super::bind("secondary-v", Paste, IN, cx),
        super::bind("secondary-c", Copy, IN, cx),
        super::bind("secondary-x", Cut, IN, cx),
        super::bind("secondary-z", UndoText, IN, cx),
        super::bind("secondary-shift-z", RedoText, IN, cx),
        super::bind("secondary-y", RedoText, IN, cx),
        KeyBinding::new("home", Home, IN),
        KeyBinding::new("end", End, IN),
        KeyBinding::new("shift-enter", InsertBreak, IN),
        super::bind("secondary-enter", SubmitText, IN, cx),
        KeyBinding::new("enter", Enter, IN),
        KeyBinding::new("escape", Leave, IN),
        KeyBinding::new("alt-left", WordLeft, IN),
        KeyBinding::new("alt-right", WordRight, IN),
        KeyBinding::new("ctrl-left", WordLeft, IN),
        KeyBinding::new("ctrl-right", WordRight, IN),
        KeyBinding::new("shift-alt-left", SelectWordLeft, IN),
        KeyBinding::new("shift-alt-right", SelectWordRight, IN),
        KeyBinding::new("shift-ctrl-left", SelectWordLeft, IN),
        KeyBinding::new("shift-ctrl-right", SelectWordRight, IN),
        KeyBinding::new("cmd-left", Home, IN),
        KeyBinding::new("cmd-right", End, IN),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-a", Home, IN),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-e", End, IN),
        KeyBinding::new("shift-home", SelectHome, IN),
        KeyBinding::new("shift-end", SelectEnd, IN),
        KeyBinding::new("shift-cmd-left", SelectHome, IN),
        KeyBinding::new("shift-cmd-right", SelectEnd, IN),
        KeyBinding::new("alt-backspace", DeleteWordLeft, IN),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, IN),
        KeyBinding::new("alt-delete", DeleteWordRight, IN),
        KeyBinding::new("ctrl-delete", DeleteWordRight, IN),
        KeyBinding::new("cmd-backspace", DeleteToStart, IN),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, IN),
        KeyBinding::new("up", PickUp, PICK),
        KeyBinding::new("down", PickDown, PICK),
        KeyBinding::new("enter", PickEnter, PICK),
    ]);
}

/// What Esc makes of the text of a field, and whether the key goes on to leave the field. `before` is the text the
/// field had when the caret came.
fn after_escape<'a>(now: &'a str, before: Option<&'a str>, search: bool) -> (&'a str, bool) {
    match (search, now.is_empty()) {
        (true, false) => ("", false),
        (true, true) => ("", true),
        (false, _) => (before.unwrap_or(now), true),
    }
}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: vec![],
            multiline: false,
            max_rows: 7,
            submit_on_enter: true,
            mono: false,
            size: crate::theme::Type::BODY.size,
            last_bounds: None,
            is_selecting: false,
            masked: false,
            scroll_x: px(0.),
            undo: vec![],
            redo: vec![],
            search: false,
            at_focus: None,
            on_backspace_empty: None,
        }
    }

    /// Makes Esc empty the field before it leaves it, as a search field does.
    pub fn set_search(&mut self, search: bool) {
        self.search = search;
    }

    pub fn is_multiline(&self) -> bool {
        self.multiline
    }

    /// What Backspace does while the field is empty: it removes the chip before the text.
    pub fn on_backspace_empty(&mut self, f: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_backspace_empty = Some(std::rc::Rc::new(f));
    }

    /// Lets the text run over several rows. Enter starts a new row; Ctrl+Enter submits.
    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self.submit_on_enter = false;
        self
    }

    /// Makes Enter submit and Shift+Enter start a new row, as in a chat box.
    pub fn submit_on_enter(mut self) -> Self {
        self.submit_on_enter = true;
        self
    }

    /// The most rows shown before the text scrolls.
    pub fn rows(mut self, rows: usize) -> Self {
        self.max_rows = rows.max(1);
        self
    }

    /// Uses the fixed-width font, for timecodes, keys and code.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// The size of the letters. A field sets it: `field` in the open, `body` in a side.
    pub fn set_size(&mut self, size: Pixels) {
        self.size = size;
    }

    pub fn with_text(mut self, text: impl Into<SharedString>) -> Self {
        self.content = text.into();
        self.selected_range = self.content.len()..self.content.len();
        self
    }

    pub fn set_placeholder(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = text.into();
        cx.notify();
    }

    /// Takes the keyboard with everything selected. In a field with several rows the cursor goes to the end instead,
    /// where Enter starts a new row and would otherwise replace all of it.
    pub fn focus_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_at(false, window, cx);
    }

    /// Takes the keyboard with the whole text selected, so that what is typed next replaces it.
    pub fn focus_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_at(true, window, cx);
    }

    fn focus_at(&mut self, over: bool, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.selected_range = first_selection(self.content.len(), self.multiline && !self.submit_on_enter, over);
        self.selection_reversed = false;
        cx.notify();
    }

    fn remember(&mut self) {
        if self.undo.last().is_none_or(|(text, _)| *text != self.content) {
            self.undo.push((self.content.clone(), self.selected_range.clone()));
            if self.undo.len() > UNDO_STEPS {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    fn step_history(&mut self, back: bool, cx: &mut Context<Self>) {
        let from = if back { self.undo.pop() } else { self.redo.pop() };
        let Some((text, range)) = from else { return };
        let now = (std::mem::replace(&mut self.content, text), std::mem::replace(&mut self.selected_range, range));
        if back {
            self.redo.push(now)
        } else {
            self.undo.push(now)
        }
        self.marked_range = None;
        self.selection_reversed = false;
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    /// The offset one row up or down from the caret, or the start or end of the text.
    fn row_offset(&self, down: bool) -> usize {
        let at = self.cursor_offset();
        let row = self.last_layout.partition_point(|(start, _)| *start <= at).saturating_sub(1);
        let Some((start, line)) = self.last_layout.get(row) else { return at };
        let x = line.x_for_index(at.saturating_sub(*start));
        let next = if down { row.checked_add(1) } else { row.checked_sub(1) };
        match next.and_then(|n| self.last_layout.get(n)) {
            Some((start, line)) => start + line.closest_index_for_x(x),
            None if down => self.content.len(),
            None => 0,
        }
    }

    /// In a dialog the key belongs to its main answer.
    fn submit_text(&mut self, _: &SubmitText, window: &mut Window, cx: &mut Context<Self>) {
        if window.context_stack().iter().any(|c| c.contains("Dialog")) {
            cx.propagate();
        } else {
            cx.emit(InputEvent::Submit(self.content.trim().to_string()));
        }
    }

    fn insert_break(&mut self, _: &InsertBreak, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        }
    }

    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    pub fn selection(&self) -> std::ops::Range<usize> {
        self.selected_range.clone()
    }

    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = text.into();
        let end = self.content.len();
        self.selected_range = end..end;
        self.marked_range = None;
        // Text that the program puts in is what Esc goes back to.
        if self.at_focus.is_some() {
            self.at_focus = Some(self.content.clone());
        }
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn shown(&self) -> SharedString {
        if self.masked { SharedString::from("*".repeat(self.content.len())) } else { self.content.clone() }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.content = "".into();
        self.selected_range = 0..0;
        self.marked_range = None;
        cx.notify();
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline && !self.submit_on_enter {
            self.replace_text_in_range(None, "\n", window, cx);
        } else {
            self.at_focus = Some(self.content.clone());
            cx.emit(InputEvent::Submit(self.content.trim().to_string()));
        }
    }

    /// Esc. A search field is emptied first. Any other field gets back the text it had when the caret came, and
    /// the key goes on to whatever holds the field.
    fn leave(&mut self, _: &Leave, _: &mut Window, cx: &mut Context<Self>) {
        let (text, went_on) = after_escape(&self.content, self.at_focus.as_deref(), self.search);
        let text = text.to_string();
        if text != self.content.as_ref() {
            self.remember();
            self.content = text.into();
            let end = self.content.len();
            self.selected_range = end..end;
            self.marked_range = None;
            cx.emit(InputEvent::Changed);
            cx.notify();
        }
        if went_on {
            cx.emit(InputEvent::Cancel);
            cx.propagate();
        }
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_offset(false), window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_offset(true), window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_offset(false), window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_offset(true), window, cx);
    }

    fn undo_text(&mut self, _: &UndoText, _: &mut Window, cx: &mut Context<Self>) {
        self.step_history(true, cx);
    }

    fn redo_text(&mut self, _: &RedoText, _: &mut Window, cx: &mut Context<Self>) {
        self.step_history(false, cx);
    }

    fn delete_word_right(&mut self, _: &DeleteWordRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.word_end(self.cursor_offset()), window, cx);
        }
        self.replace_text_in_range(None, "", window, cx)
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
        self.content
            .split_word_bound_indices()
            .take_while(|(i, _)| *i < offset)
            .filter(|(_, w)| w.chars().any(|c| c.is_alphanumeric()))
            .last()
            .map_or(0, |(i, _)| i)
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
        self.select_to(0, window, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.content.len(), window, cx);
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.word_start(self.cursor_offset()), window, cx);
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete_to_start(&mut self, _: &DeleteToStart, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(0, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                if let Some(f) = self.on_backspace_empty.clone().filter(|_| self.content.is_empty()) {
                    f(window, cx);
                }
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
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.is_selecting = true;
        window.request_virtual_keyboard();

        let at = self.index_for_mouse_position(event.position);
        if event.click_count >= 3 {
            self.move_to(0, window, cx);
            self.select_to(self.content.len(), window, cx);
        } else if event.click_count == 2 {
            let a = self.word_start(at + 1).min(at);
            let a = if a > at { at } else { a };
            let b = self.word_end(at.saturating_sub(0)).max(at);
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
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            let pasted = if self.multiline { text } else { text.replace('\n', " ") };
            self.replace_text_in_range(None, &pasted, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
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

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed { self.selected_range.start } else { self.selected_range.end }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }

        let Some(bounds) = self.last_bounds else { return 0 };
        let row = ((position.y - bounds.top()) / LINE) as usize;
        let Some((start, line)) = self.last_layout.get(row).or_else(|| self.last_layout.last()) else { return 0 };
        (*start + line.closest_index_for_x(position.x - bounds.left() + self.scroll_x - lead(line, bounds.size.width))).min(self.content.len())
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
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

impl EntityInputHandler for TextInput {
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

        self.remember();
        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(InputEvent::Changed);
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
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(&mut self, range_utf16: Range<usize>, bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let (row, (start, line)) = self.last_layout.iter().enumerate().rev().find(|(_, (start, _))| *start <= range.start)?;
        let x = |index: usize| bounds.left() - self.scroll_x + lead(line, bounds.size.width) + line.x_for_index((index - start).min(line.text.len()));
        let y = bounds.top() + LINE * row as f32;
        Some(Bounds::from_corners(point(x(range.start), y), point(x(range.end), y + LINE)))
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

/// True for a text that is read from the right: its first letter is Hebrew, Arabic or of a script written like them.
pub fn from_the_right(text: &str) -> bool {
    let first = text.chars().find(|c| c.is_alphabetic()).map_or(0, |c| c as u32);
    matches!(first, 0x0590..=0x08ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff | 0x10800..=0x10fff | 0x1e800..=0x1efff)
}

/// The room before a line: a text that is read from the right stands at the right edge, with room for the caret.
fn lead(line: &ShapedLine, wide: Pixels) -> Pixels {
    if from_the_right(&line.text) { (wide - line.width - px(2.)).max(px(0.)) } else { px(0.) }
}

// Soft breaks share an offset with the next row; only hard breaks consume a byte.
fn row_ranges(text: &str, mut breaks: Vec<usize>) -> Vec<Range<usize>> {
    breaks.sort_unstable();
    let mut breaks = breaks.into_iter().peekable();
    let mut rows = Vec::new();
    let mut start = 0;
    for part in text.split('\n') {
        let end = start + part.len();
        while let Some(index) = breaks.next_if(|&index| index <= end) {
            if start < index && index < end {
                rows.push(start..index);
                start = index;
            }
        }
        rows.push(start..end);
        start = end + 1;
    }
    rows
}

fn visual_rows(text: &SharedString, width: Pixels, font_size: Pixels, run: &TextRun, window: &Window) -> Vec<Range<usize>> {
    let mut breaks = Vec::new();
    let width = (width - px(3.)).max(px(1.)); // Leave room for the caret.
    if let Ok(lines) = window.text_system().shape_text(text.clone(), font_size, std::slice::from_ref(run), Some(width), None) {
        let mut offset = 0;
        for line in lines {
            for boundary in line.wrap_boundaries() {
                let run = &line.unwrapped_layout.runs[boundary.run_ix];
                breaks.push(offset + run.glyphs[boundary.glyph_ix].index);
            }
            offset += line.text.len() + 1;
        }
    }
    row_ranges(text, breaks)
}

fn cursor_row(rows: &[Range<usize>], cursor: usize) -> usize {
    rows.partition_point(|row| row.start <= cursor).saturating_sub(1)
}

/// Cuts a row where an underline starts or ends: the length of each piece, and whether it is underlined.
fn pieces(row: Range<usize>, marked: &[Range<usize>]) -> Vec<(usize, bool)> {
    let mut cuts: Vec<usize> = marked.iter().flat_map(|r| [r.start, r.end]).filter(|i| row.start < *i && *i < row.end).collect();
    cuts.extend([row.start, row.end]);
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2).map(|w| (w[1] - w[0], marked.iter().any(|r| r.contains(&w[0])))).collect()
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    lines: Vec<(usize, ShapedLine)>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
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
        let input = self.input.read(cx);
        if !input.multiline || input.is_empty() {
            style.size.height = LINE.into();
            return (window.request_layout(style, [], cx), ());
        }
        let text = input.shown();
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let run = text_style.to_run(text.len());
        let max_rows = input.max_rows;
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.unwrap_or_else(|| match available.width {
                gpui::AvailableSpace::Definite(width) => width,
                _ => px(0.),
            });
            let count = if width > px(0.) { visual_rows(&text, width, font_size, &run, window).len() } else { text.split('\n').take(max_rows).count() };
            size(width, LINE * count.min(max_rows) as f32)
        });
        (layout, ())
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
        let content = input.shown();
        let selected_range = input.selected_range.clone();
        let cursor = input.cursor_offset();
        let style = window.text_style();

        let (display_text, text_color) = if content.is_empty() { (input.placeholder.clone(), cx.global::<Theme>().faint) } else { (content, style.color) };

        let run = TextRun { len: display_text.len(), font: style.font(), color: text_color, background_color: None, underline: None, strikethrough: None };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let rows = if input.multiline && !input.is_empty() {
            visual_rows(&display_text, bounds.size.width, font_size, &run, window)
        } else {
            vec![0..display_text.find('\n').unwrap_or(display_text.len())]
        };
        let cursor_row = cursor_row(&rows, cursor);
        let visible_rows = ((f32::from(bounds.size.height) / f32::from(LINE)).round() as usize).clamp(1, input.max_rows);
        let first = (cursor_row + 1).saturating_sub(visible_rows);
        let mut lines = Vec::new();
        for range in rows.into_iter().skip(first).take(visible_rows) {
            let offset = range.start;
            let part = &display_text[range];
            let marks = input.marked_range.clone().into_iter().collect::<Vec<_>>();
            let runs: Vec<TextRun> = pieces(offset..offset + part.len(), &marks)
                .into_iter()
                .map(|(len, marked)| TextRun {
                    len,
                    underline: marked.then_some(UnderlineStyle { color: Some(run.color), thickness: px(1.), wavy: false }),
                    ..run.clone()
                })
                .collect();
            let line = window.text_system().shape_line(part.to_owned().into(), font_size, &runs, None);
            lines.push((offset, line));
        }
        let mut scroll_x = input.scroll_x;
        let mut caret = None;
        if let Some((start, line)) = lines.get(cursor_row - first) {
            let x = line.x_for_index(cursor.saturating_sub(*start));
            scroll_x = scroll_x.max(x - bounds.size.width + px(3.)).min(x).max(px(0.));
            if input.multiline || line.width <= bounds.size.width {
                scroll_x = px(0.);
            }
            if selected_range.is_empty() {
                let y = bounds.top() + LINE * (cursor_row - first) as f32;
                let high = crate::theme::Sizes::get(cx).h_caret;
                caret = Some(fill(Bounds::new(point(bounds.left() + x - scroll_x + lead(line, bounds.size.width), y + (LINE - high) / 2.), size(crate::theme::BW_FOCUS, high)), cx.global::<Theme>().text));
            }
        }
        // A field that nobody types in shows how its text begins.
        if !input.focus_handle.is_focused(window) {
            scroll_x = px(0.);
        } else if input.is_empty() {
            // Keeps the caret off the first letter of the placeholder.
            scroll_x = px(-4.);
        }
        let mut selection = vec![];
        for (row, (start, line)) in lines.iter().enumerate() {
            let a = selected_range.start.saturating_sub(*start).min(line.text.len());
            let b = selected_range.end.saturating_sub(*start).min(line.text.len());
            if b > a {
                let left = bounds.left() - scroll_x + lead(line, bounds.size.width);
                let y = bounds.top() + LINE * row as f32;
                selection.push(fill(
                    Bounds::from_corners(point(left + line.x_for_index(a), y), point(left + line.x_for_index(b), y + LINE)),
                    cx.global::<Theme>().line2,
                ));
            }
        }
        PrepaintState { lines, cursor: caret, selection, scroll_x }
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
        for selection in prepaint.selection.drain(..) {
            window.paint_quad(selection)
        }
        let lines = std::mem::take(&mut prepaint.lines);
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
        for (row, (_, line)) in lines.iter().enumerate() {
            let pos = point(origin.x + lead(line, bounds.size.width), origin.y + LINE * row as f32);
            let _ = line.paint(pos, window.line_height(), gpui::TextAlign::Left, None, window, cx);
        }

        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }

        self.input.update(cx, |input, _cx| {
            input.last_layout = lines;
            input.last_bounds = Some(bounds);
            input.scroll_x = scroll_x;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus_handle.is_focused(window) {
            self.at_focus = None;
        } else if self.at_focus.is_none() {
            self.at_focus = Some(self.content.clone());
        }
        // What kind of field it is, for the hints of the bottom line.
        let kind = match (self.search, self.multiline && !self.submit_on_enter) {
            (true, _) => "TextInput text=search",
            (_, true) => "TextInput text=rows",
            _ => "TextInput text=row",
        };
        div()
            .flex()
            .key_context(kind)
            .track_focus(&self.focus_handle(cx).tab_stop(true))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .when(self.multiline, |d| {
                d.on_action(cx.listener(Self::up))
                    .on_action(cx.listener(Self::down))
                    .on_action(cx.listener(Self::select_up))
                    .on_action(cx.listener(Self::select_down))
            })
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
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::leave))
            .on_action(cx.listener(Self::undo_text))
            .on_action(cx.listener(Self::redo_text))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::insert_break))
            .on_action(cx.listener(Self::submit_text))
            .w_full()
            .overflow_hidden()
            .line_height(LINE)
            .text_size(self.size)
            .when(self.mono, |d| d.font_family(crate::theme::MONO))
            .child(TextElement { input: cx.entity() })
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// What is selected when a field takes the keyboard. A long text keeps the cursor at its end, unless it is a stand-in
/// that the first key should replace.
fn first_selection(len: usize, long: bool, over: bool) -> Range<usize> {
    if long && !over { len..len } else { 0..len }
}

#[cfg(test)]
mod tests {
    use super::{after_escape, cursor_row, first_selection, from_the_right, pieces, row_ranges};

    #[test]
    fn a_text_that_is_read_from_the_right_is_known_by_its_first_letter() {
        assert!(from_the_right("\u{5e9}\u{5dc}\u{5d5}\u{5dd}") && from_the_right("1. \u{645}\u{631}\u{62d}\u{628}\u{627}"));
        assert!(!from_the_right("Osprey \u{5e9}") && !from_the_right("12:30") && !from_the_right(""));
    }

    #[test]
    fn escape_restores_a_field_and_empties_a_search() {
        // A field: the text it had when the caret came is back, and the key goes on.
        assert_eq!(after_escape("Osprey, turning", Some("Osprey, turn"), false), ("Osprey, turn", true));
        assert_eq!(after_escape("", Some("Osprey"), false), ("Osprey", true));
        assert_eq!(after_escape("typed", None, false), ("typed", true), "nothing is known to go back to");
        // A search field: the first Esc empties it and stays, the second leaves it.
        assert_eq!(after_escape("osp", Some(""), true), ("", false));
        assert_eq!(after_escape("", Some(""), true), ("", true));
    }

    #[test]
    fn a_stand_in_text_is_selected_so_that_typing_replaces_it() {
        // "Title" in the long text field of a new title.
        assert_eq!(first_selection(5, true, true), 0..5);
        assert_eq!(first_selection(5, true, false), 5..5, "a text that is there keeps the cursor at its end");
        assert_eq!(first_selection(5, false, false), 0..5);
    }

    #[test]
    fn a_row_is_cut_at_underlines() {
        assert_eq!(pieces(3..9, &[4..6]), [(1, false), (2, true), (3, false)]);
        assert_eq!(pieces(4..4, &[]), []);
        assert_eq!(pieces(2..40, &[5..10]).iter().map(|p| p.0).sum::<usize>(), 38, "every byte of the row gets a run");
    }

    #[test]
    fn soft_breaks_preserve_utf8_offsets_and_whitespace() {
        let text = "hi 👋abc";
        let rows = row_ranges(text, vec![3, 7]);
        assert_eq!(rows, [0..3, 3..7, 7..10]);
        assert_eq!(cursor_row(&rows, 3), 1);
        assert_eq!(cursor_row(&rows, text.len()), 2);
        assert_eq!(rows.into_iter().map(|r| &text[r]).collect::<String>(), text);
    }

    #[test]
    fn hard_breaks_keep_blank_and_trailing_rows() {
        let rows = row_ranges("abcd\n\nxy\n", vec![2, 7]);
        assert_eq!(rows, [0..2, 2..4, 5..5, 6..7, 7..8, 9..9]);
        assert_eq!(cursor_row(&rows, 4), 1);
        assert_eq!(cursor_row(&rows, 5), 2);
        assert_eq!(cursor_row(&rows, 9), 5);
    }
}
