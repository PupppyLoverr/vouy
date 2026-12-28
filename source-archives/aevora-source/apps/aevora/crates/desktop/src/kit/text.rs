use crate::fonts::{MEDIUM, REGULAR, SEMIBOLD, Weight, mono};
use crate::theme::theme;
use eframe::egui;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, FontId, Galley, Pos2, Rect, Response, Role, Sense, Stroke, WidgetInfo};
use std::ops::Range;
use std::sync::Arc;

/// A piece of text with its look. Lines are 1.45 times the size unless set.
#[derive(Clone)]
pub struct Txt {
    text: String,
    size: f32,
    weight: Weight,
    mono: bool,
    color: Color32,
    line: Option<f32>,
    lines: usize,
    strike: bool,
    letters: f32,
    even: bool,
    lit: bool,
    marks: Vec<Range<usize>>,
    then: Vec<Txt>,
}

/// The roles of text: size, line and the space between letters.
impl Txt {
    fn bold(text: impl Into<String>, size: f32, line: f32, letters: f32) -> Self {
        Self { weight: SEMIBOLD, letters, ..Self::new(text) }.size(size).line(line)
    }

    /// The title of a view, one line.
    pub fn view(text: impl Into<String>) -> Self {
        Self::bold(text, 26.0, 34.0, -0.3).one_line()
    }

    /// The count or the date beside the title of a view.
    pub fn view_side(text: impl Into<String>) -> Self {
        Self::new(text).size(17.0).line(34.0).faint().one_line()
    }

    /// The written title of a page or a project.
    pub fn title(text: impl Into<String>) -> Self {
        Self::bold(text, 32.0, 40.0, -0.4)
    }

    /// The title of a task or an event in the details.
    pub fn item(text: impl Into<String>) -> Self {
        Self::bold(text, 18.0, 25.0, 0.0)
    }

    /// The title of a dialog.
    pub fn dialog(text: impl Into<String>) -> Self {
        Self::bold(text, 17.0, 24.0, 0.0).one_line()
    }

    /// "13 of 21".
    pub fn number(text: impl Into<String>) -> Self {
        Self::bold(text, 22.0, 30.0, 0.0).one_line()
    }

    /// What an empty place says first.
    pub fn empty(text: impl Into<String>) -> Self {
        Self::bold(text, 16.0, 24.0, 0.0)
    }

    /// The text of a page.
    pub fn read(text: impl Into<String>) -> Self {
        Self::new(text).size(15.5).line(25.0)
    }

    /// Descriptions.
    pub fn read_small(text: impl Into<String>) -> Self {
        Self::new(text).size(14.0).line(21.0).soft()
    }

    /// The head of a group in a list.
    pub fn section(text: impl Into<String>) -> Self {
        Self::bold(text, 13.5, 20.0, 0.0).one_line()
    }

    /// Words on buttons, segments and tabs.
    pub fn control(text: impl Into<String>) -> Self {
        Self::new(text).size(13.0).line(20.0).medium().one_line()
    }

    /// Side facts and captions.
    pub fn detail(text: impl Into<String>) -> Self {
        Self::new(text).size(12.0).line(16.0).faint().one_line()
    }

    /// The name over a field.
    pub fn label(text: impl Into<String>) -> Self {
        Self::detail(text)
    }

    /// Keycaps, hours and the letters of weekdays.
    pub fn tick(text: impl Into<String>) -> Self {
        Self::new(text).size(11.5).line(14.0).medium().faint().one_line()
    }

    /// The size of a large title in a narrow window.
    pub fn narrow(self, narrow: bool) -> Self {
        let (size, line) = match self.size {
            32.0 => (28.0, 36.0),
            26.0 => (24.0, 32.0),
            _ => return self,
        };
        if narrow { self.size(size).line(line) } else { self }
    }

    pub fn weight(mut self, weight: Weight) -> Self {
        self.weight = weight;
        self
    }

    /// Goes on in the same line with another look.
    pub fn then(mut self, more: Txt) -> Self {
        self.then.push(more);
        self
    }
}

impl Txt {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            size: 13.5,
            weight: REGULAR,
            mono: false,
            color: theme().text,
            line: None,
            lines: usize::MAX,
            strike: false,
            letters: 0.0,
            even: false,
            lit: false,
            marks: Vec::new(),
            then: Vec::new(),
        }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn medium(mut self) -> Self {
        self.weight = MEDIUM;
        self
    }

    pub fn semibold(mut self) -> Self {
        self.weight = SEMIBOLD;
        self
    }

    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = color;
        self
    }

    pub fn soft(self) -> Self {
        self.color(theme().soft)
    }

    pub fn muted(self) -> Self {
        self.color(theme().muted)
    }

    pub fn faint(self) -> Self {
        self.color(theme().faint)
    }

    pub fn line(mut self, height: f32) -> Self {
        self.line = Some(height);
        self
    }

    /// Cuts the text after `lines` lines with an ellipsis.
    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = lines;
        self
    }

    pub fn one_line(self) -> Self {
        self.lines(1)
    }

    pub fn strike(mut self, strike: bool) -> Self {
        self.strike = strike;
        self
    }

    /// Draws every digit in a cell of the same width, so that numbers under each
    /// other line up and a clock does not tremble.
    pub fn even(mut self) -> Self {
        self.even = true;
        self
    }

    /// The marks lie on the color of selected text and are not bold.
    pub fn lit(mut self) -> Self {
        self.lit = true;
        self
    }

    /// Makes byte ranges of the text stand out, for search results.
    pub fn marks(mut self, marks: &[Range<usize>]) -> Self {
        self.marks = marks.to_vec();
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// How far its first baseline is under its top.
    pub fn baseline(&self, ui: &egui::Ui) -> f32 {
        super::baseline(&self.clone().one_line().galley(ui, f32::INFINITY))
    }

    /// All words, also those that follow with another look.
    fn words(&self) -> String {
        self.then.iter().fold(self.text.clone(), |all, more| all + &more.text)
    }

    fn font(&self) -> FontId {
        if self.mono { mono(self.size) } else { self.weight.at(self.size) }
    }

    /// For text that is laid out elsewhere.
    pub fn format(&self) -> TextFormat {
        TextFormat {
            font_id: self.font(),
            color: self.color,
            extra_letter_spacing: self.letters,
            line_height: Some(self.line.unwrap_or((self.size * 1.45).round())),
            strikethrough: if self.strike { Stroke::new(1.0, self.color) } else { Stroke::NONE },
            ..Default::default()
        }
    }

    pub fn job(&self, width: f32) -> LayoutJob {
        let mut job = LayoutJob {
            wrap: TextWrapping {
                max_width: width.max(1.0),
                max_rows: self.lines,
                break_anywhere: self.lines == 1,
                overflow_character: Some('…'),
            },
            break_on_newline: self.lines != 1,
            ..Default::default()
        };
        let plain = self.format();
        let mut at = 0;
        for mark in &self.marks {
            let (from, to) = (mark.start.max(at), mark.end.min(self.text.len()));
            if from >= to || !self.text.is_char_boundary(from) || !self.text.is_char_boundary(to) {
                continue;
            }
            job.append(&self.text[at..from], 0.0, plain.clone());
            let mut strong = plain.clone();
            if self.lit {
                strong.background = theme().selection;
            } else if !self.mono {
                strong.font_id = SEMIBOLD.at(self.size);
            }
            job.append(&self.text[from..to], 0.0, strong);
            at = to;
        }
        job.append(&self.text[at..], 0.0, plain);
        for more in &self.then {
            job.append(&more.text, 0.0, more.format());
        }
        job
    }

    pub fn galley(&self, ui: &egui::Ui, width: f32) -> Arc<Galley> {
        let mut job = self.job(width);
        if self.even || self.then.iter().any(|t| t.even) {
            ui.fonts_mut(|fonts| even_digits(&mut job, fonts));
        }
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }

    pub fn show(self, ui: &mut egui::Ui) -> Response {
        let galley = self.galley(ui, ui.available_width());
        let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
        let cut = galley.elided;
        ui.painter().galley(rect.min, galley, self.color);
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, self.words()));
        if cut && self.lines == 1 { response.on_hover_text(self.words()) } else { response }
    }

    /// Paints on one line, centered on the height of `rect`, and returns the width used.
    pub fn paint_in(self, ui: &egui::Ui, rect: Rect) -> f32 {
        let galley = self.clone().one_line().galley(ui, rect.width());
        let y = rect.center().y - galley.size().y / 2.0;
        let width = galley.size().x;
        ui.painter().galley(Pos2::new(rect.min.x, y), galley, self.color);
        width
    }
}

/// Gives every digit its own section with the room that it lacks to the widest
/// one, half before it and half after it.
fn even_digits(job: &mut LayoutJob, fonts: &mut egui::epaint::text::FontsView<'_>) {
    let sections = std::mem::take(&mut job.sections);
    let text = std::mem::take(&mut job.text);
    for section in sections {
        let font = &section.format.font_id;
        let wide = ('0'..='9').map(|c| fonts.glyph_width(font, c)).fold(0.0, f32::max);
        let mut room = section.leading_space;
        let (start, end) = (section.byte_range.start.0, section.byte_range.end.0);
        let mut from = start;
        let words = &text[start..end];
        for (at, digit) in words.char_indices().filter(|(_, c)| c.is_ascii_digit()) {
            let at = at + start;
            if from < at {
                job.append(&text[from..at], room, section.format.clone());
                room = 0.0;
            }
            let half = (wide - fonts.glyph_width(font, digit)) / 2.0;
            job.append(&text[at..at + 1], room + half, section.format.clone());
            (room, from) = (half, at + 1);
        }
        if from < end {
            job.append(&text[from..end], room, section.format.clone());
        }
    }
}

/// Hours, lengths, counts and the timer, with digits that line up.
pub fn digits(text: impl Into<String>, size: f32, cut: Weight) -> Txt {
    Txt::new(text).size(size).weight(cut).one_line().even()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_have_one_width() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for cut in [REGULAR, MEDIUM, SEMIBOLD] {
                let wide = |text: &str| digits(text, 12.0, cut).galley(ui, 200.0).size().x;
                // The room after the last digit is not a part of the text.
                for text in ["11:11", "10:47", "23:59"] {
                    assert!(
                        (wide(&format!("{text}:")) - wide("00:00:")).abs() < 0.3,
                        "{cut:?} {text} {} {}",
                        wide(&format!("{text}:")),
                        wide("00:00:")
                    );
                }
                assert_eq!(digits("1 h 30", 12.0, cut).galley(ui, 200.0).text(), "1 h 30");
            }
        });
        output.textures_delta.clear();
    }
}
