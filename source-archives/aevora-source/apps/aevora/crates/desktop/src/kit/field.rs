use crate::fonts::REGULAR;
use crate::icons;
use crate::theme::{Marked, theme};
use eframe::egui;
use egui::text::{CCursor, CCursorRange, CharIndex, TextFormat};
use egui::widgets::text_edit::TextEditState;
use egui::{CornerRadius, Frame, Id, Key, Margin, Response, Stroke, StrokeKind, TextEdit, Ui, pos2};
use std::ops::Range;

const RADIUS: u8 = 7;
/// More room between a word with a mark and the words beside it.
const BESIDE_MARK: f32 = 3.0;

/// A text field. `hint` is also its name for screen readers unless `name` is set.
pub struct Field<'a> {
    id: Id,
    hint: &'a str,
    name: Option<&'a str>,
    icon: Option<&'a str>,
    width: Option<f32>,
    tail: f32,
    height: f32,
    size: f32,
    rows: usize,
    bare: bool,
    lined: bool,
    large: bool,
    marks: Vec<(Range<usize>, Marked)>,
    font: Option<egui::FontId>,
    inset: f32,
    wrong: Option<&'a str>,
}

impl<'a> Field<'a> {
    pub fn new(id: impl std::hash::Hash, hint: &'a str) -> Self {
        Self {
            id: Id::unique(("field", egui::util::hash(id))),
            hint,
            name: None,
            icon: None,
            width: None,
            tail: 0.0,
            height: 32.0,
            size: 13.5,
            rows: 1,
            bare: false,
            lined: false,
            large: false,
            marks: Vec::new(),
            font: None,
            inset: 0.0,
            wrong: None,
        }
    }

    pub fn name(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }

    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Room at the end for a button that is drawn over the field.
    pub fn tail(mut self, room: f32) -> Self {
        self.tail = room;
        self
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Room beside the text of a field without a box.
    pub fn inset(mut self, room: f32) -> Self {
        self.inset = room;
        self
    }

    pub fn font(mut self, font: egui::FontId) -> Self {
        self.font = Some(font);
        self
    }

    /// Several lines. The field grows with its text.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }

    /// Without a fill, for text that is edited in place.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Fills behind words, by their bytes, with the color of these words.
    pub fn marks(mut self, marks: Vec<(Range<usize>, Marked)>) -> Self {
        self.marks = marks;
        self
    }

    /// For a raised surface: a hairline under the text in place of a fill.
    pub fn lined(mut self) -> Self {
        self.lined = true;
        self
    }

    pub fn id(&self) -> Id {
        self.id
    }

    pub fn show(self, ui: &mut Ui, text: &mut String) -> Response {
        let t = theme();
        let font = self.font.unwrap_or_else(|| REGULAR.at(self.size));
        let row = ui.fonts_mut(|f| f.row_height(&font));
        let side = if self.bare {
            self.inset
        } else if self.lined {
            2.0
        } else if self.large {
            14.0
        } else {
            9.0
        };
        let (icon, corner) = if self.large { (18.0, 10) } else { (15.0, RADIUS) };
        let lead = if self.icon.is_some() { icon + if self.large { 14.0 } else { 9.0 } } else { 0.0 };
        let top = if self.bare && self.inset == 0.0 {
            0.0
        } else if self.rows > 1 {
            6.0
        } else {
            ((self.height - row) / 2.0).max(0.0)
        };
        let (left, right) = (side + lead, side + self.tail);
        let margin = Margin { left: left as i8, right: right as i8, top: top.floor() as i8, bottom: top.ceil() as i8 };
        let (slot, under) = (ui.painter().add(egui::Shape::Noop), ui.painter().add(egui::Shape::Noop));
        let words = text.clone();
        let edit = if self.rows > 1 { TextEdit::multiline(text) } else { TextEdit::singleline(text) };
        let hint = egui::RichText::new(self.hint).color(t.faint).font(font.clone());
        let (marks, marked, ink) = (self.marks, font.clone(), t.text);
        let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
            let text = text.as_str();
            let mut job = egui::text::LayoutJob::default();
            // What was typed in this frame has no marks of its own yet.
            let marks = if text == words { &marks[..] } else { &[] };
            let (mut at, mut room) = (0, 0.0);
            for (range, (_, color)) in marks.iter().filter(|(range, _)| text.get(range.clone()).is_some()) {
                job.append(&text[at..range.start], room, TextFormat::simple(marked.clone(), ink));
                room = if range.start > 0 { BESIDE_MARK } else { 0.0 };
                job.append(&text[range.clone()], room, TextFormat::simple(marked.clone(), *color));
                (at, room) = (range.end, BESIDE_MARK);
            }
            job.append(&text[at..], room, TextFormat::simple(marked.clone(), ink));
            job.wrap.max_width = if self.rows > 1 { wrap } else { f32::INFINITY };
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let output = edit
            .layouter(&mut layouter)
            .id(self.id)
            .font(font)
            .text_color(t.text)
            .hint_text(hint)
            .desired_width(self.width.unwrap_or(f32::INFINITY))
            .desired_rows(self.rows)
            .frame(Frame::NONE.inner_margin(margin))
            .show(ui);
        if !marks.is_empty() && *text == words {
            let clip = output.text_clip_rect.expand(4.0);
            let fills = marks.iter().flat_map(|(range, (fill, _))| {
                behind(&output.galley, text, range).into_iter().map(|rect| {
                    let rect = rect.translate(output.galley_pos.to_vec2()).intersect(clip);
                    egui::Shape::rect_filled(rect, CornerRadius::same(5), *fill)
                })
            });
            ui.painter().set(under, egui::Shape::Vec(fills.collect()));
        }
        if !marks.is_empty() && *text != words {
            // The marks belong to the words before this key.
            ui.ctx().request_discard("a marked field was typed in");
        }
        let response = output.response.response;
        let rect = response.rect;
        if self.lined {
            let line = if response.has_focus() { Stroke::new(1.5, t.accent) } else { Stroke::new(1.0, t.line_strong) };
            ui.painter().set(slot, egui::Shape::hline(rect.x_range(), rect.max.y - 0.5, line));
        } else if !self.bare {
            let line = match self.wrong {
                Some(_) => Stroke::new(1.5, t.tint(core_model::projects::Tint::Red).solid),
                None => Stroke::new(1.0, t.box_line),
            };
            let radius = CornerRadius::same(corner);
            let fill = egui::epaint::RectShape::new(rect, radius, t.field, line, StrokeKind::Inside);
            ui.painter().set(slot, fill);
            if response.has_focus() {
                let line = Stroke::new(2.0, t.accent);
                ui.painter().rect_stroke(rect, radius, line, StrokeKind::Middle);
            }
        }
        if let Some(name) = self.icon {
            icons::paint(
                ui.painter(),
                name,
                pos2(rect.min.x + side + icon / 2.0, rect.center().y),
                icon,
                t.faint,
                false,
            );
        }
        let name = self.name.unwrap_or(self.hint);
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(name));
        if let Some(wrong) = self.wrong {
            super::Txt::detail(wrong).color(t.danger).show(ui);
        }
        response
    }
}

/// Where the letters of `range` stand, one shape in each line.
fn behind(galley: &egui::Galley, text: &str, range: &Range<usize>) -> Vec<egui::Rect> {
    let Some(before) = text.get(..range.start) else { return Vec::new() };
    let first = before.chars().count();
    let count = text.get(range.clone()).map_or(0, |word| word.chars().count());
    let at = |index: usize| galley.pos_from_cursor(CCursor::new(CharIndex(index)));
    let (from, mut to) = (at(first), at(first + count));
    if range.end < text.len() {
        // The room beside the mark is not a part of it.
        to = to.translate(egui::vec2(-BESIDE_MARK, 0.0));
    }
    let shape = |left: f32, right: f32, line: egui::Rect| {
        egui::Rect::from_min_max(pos2(left - 3.0, line.min.y - 1.0), pos2(right + 3.0, line.max.y + 1.0))
    };
    if (from.min.y - to.min.y).abs() < 1.0 {
        return vec![shape(from.min.x, to.min.x, from)];
    }
    vec![shape(from.min.x, galley.rect.max.x, from), shape(galley.rect.min.x, to.min.x, to)]
}

/// Whether Enter was pressed in a one-line field.
pub fn submitted(ui: &Ui, response: &Response) -> bool {
    response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

/// Whether the field that has the keyboard is empty and has nothing of its own
/// to undo or redo.
pub fn is_untouched(ctx: &egui::Context) -> bool {
    let focused = ctx.memory(|m| m.focused());
    focused.and_then(|id| TextEdit::load_state(ctx, id)).is_some_and(|state| {
        let (undoer, empty) = (state.undoer(), Default::default());
        !undoer.is_in_flux() && !undoer.has_undo(&empty) && !undoer.has_redo(&empty)
    })
}

/// Forgets what was typed in a field, so that undo does not bring it back.
pub fn start_over(ctx: &egui::Context, id: Id) {
    TextEditState::default().store(ctx, id);
}

/// Keeps the letter of a key that opens something out of the field that opens.
pub fn drop_letter(ctx: &egui::Context) {
    ctx.input_mut(|i| i.events.retain(|event| !matches!(event, egui::Event::Text(_))));
}

/// Moves the keyboard to a field and selects its text.
pub fn focus(ctx: &egui::Context, id: Id, text: &str) {
    ctx.memory_mut(|m| m.request_focus(id));
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let end = CCursor::new(CharIndex(text.chars().count()));
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(CharIndex(0)), end)));
    state.store(ctx, id);
}
