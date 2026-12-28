use crate::fonts::mono;
use crate::theme::theme;
use eframe::egui;
use egui::{Label, RichText, ScrollArea, Ui};
use std::ops::Range;
use std::sync::Arc;

/// Pages above this size, or with a line above the other, are only shown.
const MOST: usize = 2 * 1024 * 1024;
const MOST_LINE: usize = 200 * 1024;

pub fn is_needed(text: &str) -> bool {
    text.len() > MOST || (text.len() > MOST_LINE && text.split('\n').any(|line| line.len() > MOST_LINE))
}

/// A very large page as plain text that can be read and copied.
pub struct Plain {
    text: Arc<str>,
    rows: Vec<Range<usize>>,
    chars: usize,
}

const ROW: f32 = 20.0;

impl Plain {
    pub fn new(text: Arc<str>) -> Self {
        Self { text, rows: Vec::new(), chars: 0 }
    }

    fn cut(&mut self, chars: usize) {
        if self.chars == chars {
            return;
        }
        self.chars = chars;
        self.rows.clear();
        let mut start = 0;
        for line in self.text.split('\n') {
            let (mut from, mut count) = (start, 0);
            for (at, _) in line.char_indices() {
                if count == chars {
                    self.rows.push(from..start + at);
                    (from, count) = (start + at, 0);
                }
                count += 1;
            }
            self.rows.push(from..start + line.len());
            start += line.len() + 1;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, id: egui::Id) {
        let t = theme();
        let side = 24.0;
        self.cut((((ui.available_width() - side * 2.0) / 7.85) as usize).clamp(20, 400));
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt(id).auto_shrink(false).show_rows(ui, ROW, self.rows.len(), |ui, shown| {
            for row in shown {
                let Some(text) = self.rows.get(row).and_then(|range| self.text.get(range.clone())) else { continue };
                ui.horizontal(|ui| {
                    ui.set_height(ROW);
                    ui.add_space(side);
                    let text = RichText::new(text).font(mono(13.0)).color(t.soft);
                    ui.add(Label::new(text).selectable(true).extend());
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_hold_all_of_the_text() {
        let text = "short\n\n1234567890éé\nend";
        let mut plain = Plain::new(text.into());
        plain.cut(4);
        let rows: Vec<&str> = plain.rows.iter().map(|r| &text[r.clone()]).collect();
        assert_eq!(rows, ["shor", "t", "", "1234", "5678", "90éé", "end"]);
        assert!(!is_needed(text) && is_needed(&"a".repeat(MOST_LINE + 1)) && !is_needed(&"a\n".repeat(MOST_LINE)));
    }
}
