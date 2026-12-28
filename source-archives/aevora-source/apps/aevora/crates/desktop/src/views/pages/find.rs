use super::buffer::Sel;
use super::editor::Editor;
use crate::kit::{Field, IconBtn, Txt};
use crate::theme::{Level, raised_frame};
use eframe::egui;
use egui::{Area, Key, Margin, Modifiers, Order, Rect, pos2, vec2};
use std::ops::Range;

const MOST: usize = 10_000;

/// The places where `what` is, without a difference between large and small
/// letters.
pub fn places(text: &str, what: &str) -> Vec<Range<usize>> {
    let what: Vec<char> = what.chars().flat_map(char::to_lowercase).collect();
    let Some(first) = what.first().copied() else { return Vec::new() };
    let begins = |c: char| match c.is_ascii() {
        true => c.to_ascii_lowercase() == first,
        false => c.to_lowercase().next() == Some(first),
    };
    let mut out = Vec::new();
    let mut free = 0;
    for (at, c) in text.char_indices() {
        if at < free || !begins(c) {
            continue;
        }
        if let Some(len) = starts_with(&text[at..], &what) {
            free = at + len;
            out.push(at..free);
            if out.len() == MOST {
                break;
            }
        }
    }
    out
}

/// How much of `text` is the word `what`, when it starts with it.
fn starts_with(text: &str, what: &[char]) -> Option<usize> {
    let mut letters = text.char_indices().flat_map(|(at, c)| c.to_lowercase().map(move |l| (l, at + c.len_utf8())));
    let mut end = 0;
    for wanted in what {
        let (letter, after) = letters.next()?;
        if letter != *wanted {
            return None;
        }
        end = after;
    }
    Some(end)
}

/// The bar that finds words in a page.
#[derive(Default)]
pub struct Find {
    pub open: bool,
    text: String,
    seen: Option<(u64, String)>,
    pub found: Vec<Range<usize>>,
    pub at: usize,
    fresh: bool,
}

impl Find {
    pub fn start(&mut self, editor: &Editor) {
        let selected = editor.doc.selected();
        if !selected.is_empty() && !selected.contains('\n') && selected.len() < 100 {
            self.text = selected.into();
        }
        (self.open, self.fresh, self.seen) = (true, true, None);
    }

    pub fn current(&self) -> Option<usize> {
        (self.open && !self.found.is_empty()).then_some(self.at)
    }

    fn look(&mut self, editor: &mut Editor) {
        let now = (editor.doc.version, self.text.clone());
        if self.seen.as_ref() == Some(&now) {
            return;
        }
        let typed = self.seen.as_ref().is_none_or(|seen| seen.1 != now.1);
        self.found = places(editor.doc.text(), &self.text);
        let from = editor.doc.sel.range().start;
        self.at = self.found.iter().position(|range| range.end > from).unwrap_or(0);
        self.seen = Some(now);
        if typed {
            self.show_it(editor);
        }
    }

    fn show_it(&self, editor: &mut Editor) {
        if let Some(range) = self.found.get(self.at) {
            editor.select(Sel::of(range.clone()));
        }
    }

    pub fn step(&mut self, editor: &mut Editor, back: bool) {
        let count = self.found.len();
        if count > 0 {
            self.at = (self.at + if back { count - 1 } else { 1 }) % count;
            self.show_it(editor);
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, body: Rect, id: egui::Id, editor: &mut Editor) {
        if !self.open {
            return;
        }
        self.look(editor);
        let width = (body.width() - 24.0).min(348.0);
        let field = Field::new(("find", id), "Find in this page").icon("search").width(width - 176.0);
        let field_id = field.id();
        let in_field = ctx.memory(|m| m.has_focus(field_id));
        let mut step = None;
        if in_field {
            ctx.input_mut(|i| {
                if i.consume_key(Modifiers::SHIFT, Key::Enter) {
                    step = Some(true);
                } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                    step = Some(false);
                }
            });
        }
        let mut close = false;
        Area::new(id.with("find"))
            .order(Order::Middle)
            .fixed_pos(pos2(body.max.x - width - 14.0, body.min.y + 4.0))
            .constrain_to(body)
            .show(ctx, |ui| {
                crate::kit::appear(ui, id.with("find"));
                raised_frame(ui, Margin::same(3), 14, Level::Two, |ui| {
                    ui.set_width(width - 6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let shown = field.show(ui, &mut self.text);
                        close |= shown.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape));
                        ui.allocate_ui(vec2(74.0, 34.0), |ui| {
                            ui.set_min_size(vec2(74.0, 34.0));
                            let text = match (self.text.is_empty(), self.found.len()) {
                                (true, _) => String::new(),
                                (_, 0) => "None".into(),
                                (_, MOST) => format!("{} of many", self.at + 1),
                                (_, count) => format!("{} of {count}", self.at + 1),
                            };
                            ui.centered_and_justified(|ui| Txt::new(text).size(12.0).muted().one_line().show(ui));
                        });
                        let some = !self.found.is_empty();
                        let up = IconBtn::new("chevron-up", "Previous").keys("Shift Enter").enabled(some);
                        if up.show(ui).clicked() {
                            step = Some(true);
                        }
                        if IconBtn::new("chevron-down", "Next").keys("Enter").enabled(some).show(ui).clicked() {
                            step = Some(false);
                        }
                        close |= IconBtn::new("close", "Close the search").keys("Esc").show(ui).clicked();
                    });
                });
            });
        if std::mem::take(&mut self.fresh) {
            crate::kit::focus(ctx, field_id, &self.text);
        }
        self.look(editor);
        if let Some(back) = step {
            self.step(editor, back);
        }
        if close {
            self.open = false;
            self.found.clear();
            editor.focus(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_whatever_their_case() {
        assert_eq!(places("One one ONEone", "one"), [0..3, 4..7, 8..11, 11..14]);
        assert_eq!(places("Größe GRÖSSE größe", "größe"), [0..7, 16..23]);
        assert_eq!(places("Größe GRÖSSE", "GRÖ"), [0..4, 8..12]);
        assert_eq!(places("İstanbul i̇", "i̇"), [0..2, 10..13]);
        assert!(places("abc", "").is_empty() && places("abc", "abcd").is_empty());
    }
}
