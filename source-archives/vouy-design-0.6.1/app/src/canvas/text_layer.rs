//! Typing into a text layer on the canvas, including input methods.

use std::ops::Range;

use gpui::{Bounds, ClipboardItem, Context, EntityInputHandler, KeyDownEvent, Pixels, Point, UTF16Selection, Window, point, px, size};
use vouy_design_core::doc::{NodeId, Vec2};
use vouy_design_core::text_edit::{Motion, TextEdit, range_from_utf16, range_to_utf16};

use crate::commands::Cmd;
use crate::ui;
use crate::workspace::Workspace;

impl Workspace {
    pub fn start_text(&mut self, id: NodeId, at: Option<Vec2>, cx: &mut Context<Self>) {
        self.end_text(cx);
        self.ed.select([id]);
        let started = TextEdit::start(&self.ed, id);
        self.text = self.check(started, cx);
        if let (Some(text), Some(p)) = (&mut self.text, at) {
            let local = vouy_design_core::to_local(&self.ed.doc, id, p);
            text.click(&self.ed, local, false, 1);
        }
        self.hover = None;
    }

    pub fn end_text(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.text.take() {
            let done = text.finish(&mut self.ed);
            self.check(done, cx);
        }
    }

    /// Puts the caret where the pointer is. Returns false when that is outside the layer.
    pub fn text_click(&mut self, p: Vec2, extend: bool, count: usize) -> bool {
        let Some(text) = &mut self.text else { return false };
        let local = vouy_design_core::to_local(&self.ed.doc, text.id(), p);
        let slack = 4. / self.view.zoom;
        let size = self.ed.doc.get(text.id()).map(|n| n.size).unwrap_or_default();
        if local.x < -slack || local.y < -slack || local.x > size.x + slack || local.y > size.y + slack {
            return false;
        }
        text.click(&self.ed, local, extend, count);
        true
    }

    pub fn text_drag(&mut self, p: Vec2) {
        if let Some(text) = &mut self.text {
            let local = vouy_design_core::to_local(&self.ed.doc, text.id(), p);
            text.drag_to(&self.ed, local);
        }
    }

    pub fn text_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        let Some(text) = &mut self.text else { return };
        let ed = &mut self.ed;
        let word = if cfg!(target_os = "macos") { m.alt } else { m.control };
        let line = cfg!(target_os = "macos") && m.platform;
        let motion = match key {
            "left" if line => Some(Motion::LineStart),
            "right" if line => Some(Motion::LineEnd),
            "left" if word => Some(Motion::WordLeft),
            "right" if word => Some(Motion::WordRight),
            "left" => Some(Motion::Left),
            "right" => Some(Motion::Right),
            "up" if line => Some(Motion::DocStart),
            "down" if line => Some(Motion::DocEnd),
            "up" => Some(Motion::Up),
            "down" => Some(Motion::Down),
            "home" if m.control => Some(Motion::DocStart),
            "end" if m.control => Some(Motion::DocEnd),
            "home" => Some(Motion::LineStart),
            "end" => Some(Motion::LineEnd),
            _ => None,
        };
        if let Some(motion) = motion {
            text.move_caret(ed, motion, m.shift);
        } else if ui::secondary(&m) && !m.alt {
            match key {
                "a" => text.select_all(ed),
                "c" | "x" => {
                    let picked = text.selected_text(ed).to_string();
                    if !picked.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(picked));
                        if key == "x" {
                            text.insert(ed, "");
                        }
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        text.insert(ed, &pasted.replace("\r\n", "\n").replace('\r', "\n"));
                    }
                }
                "b" | "i" | "u" => self.toggle_mark(key, cx),
                "backspace" => text.delete_word_back(ed),
                "enter" => self.end_text(cx),
                _ => return,
            }
        } else {
            match key {
                "backspace" if word => text.delete_word_back(ed),
                "backspace" => text.backspace(ed),
                "delete" => text.delete_forward(ed),
                "enter" => text.newline(ed),
                "tab" => text.insert(ed, "\t"),
                "escape" => self.run(Cmd::Escape, window, cx),
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl EntityInputHandler for Workspace {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let text = self.text.as_ref()?;
        let bytes = range_from_utf16(text.content(&self.ed), range);
        actual.replace(range_to_utf16(text.content(&self.ed), bytes.clone()));
        text.content(&self.ed).get(bytes).map(str::to_string)
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let text = self.text.as_ref()?;
        Some(UTF16Selection { range: range_to_utf16(text.content(&self.ed), text.range()), reversed: text.is_reversed() })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let text = self.text.as_ref()?;
        text.marked_range().map(|r| range_to_utf16(text.content(&self.ed), r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = &mut self.text {
            text.unmark(&self.ed);
            cx.notify();
        }
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, new: &str, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = &mut self.text {
            text.replace(&mut self.ed, range, new);
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(text) = &mut self.text {
            text.set_marked(&mut self.ed, range, new, selected);
            cx.notify();
        }
    }

    fn bounds_for_range(&mut self, _: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let text = self.text.as_ref()?;
        let (top, height) = text.caret(&self.ed);
        let world = self.ed.doc.world_transform(text.id());
        let p = self.view.to_screen(world.apply(top));
        let at = point(self.area.origin.x + px(p.x), self.area.origin.y + px(p.y));
        Some(Bounds::new(at, size(px(1.), px(height * self.view.zoom))))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
