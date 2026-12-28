use super::actions;
use super::buffer::{Change as Edit, Kind as Undo};
use super::editor::{Editor, Happened, galley, spans};
use super::highlight::{Kind, Look, Mark};
use super::images::{Images, Place};
use super::layout::{self, LINE, Laid, QUOTE, TODO};
use crate::icons;
use crate::kit::{Txt, checkbox};
use crate::theme::theme;
use core_model::history::Change;
use eframe::egui;
use egui::emath::GuiRounding;
use egui::{Color32, CornerRadius, Pos2, Rect, Stroke, Ui, UiBuilder, Vec2, pos2, vec2};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

impl Editor {
    pub(super) fn paint(
        &mut self,
        ui: &Ui,
        origin: Pos2,
        images: &mut Images,
        place: &Place,
        found: &[Range<usize>],
        found_at: Option<usize>,
    ) {
        self.paint_code(ui, origin);
        self.paint_quotes(ui, origin);
        self.paint_changes(ui, origin);
        self.paint_found(ui, origin, found, found_at);
        // The place that was found is selected too, and shows its own colour.
        if self.focused || found.is_empty() {
            self.paint_selection(ui, origin);
        }
        for line in self.visible.clone() {
            self.paint_line(ui, origin, line, images, place);
        }
        self.caret = (self.focused && self.earlier.is_none()).then(|| {
            let row = self.rect_of(ui, self.doc.sel.head, images).translate(origin.to_vec2());
            let empty = layout::is_empty(&self.doc, self.doc.buffer().line_at(self.doc.sel.head));
            let high = if empty { 20.0 } else { (row.height() - 6.0).clamp(14.0, 28.0) };
            Rect::from_center_size(row.center(), vec2(1.5, high))
        });
        if let Some(caret) = self.caret
            && ui.input(|i| i.focused)
        {
            ui.painter().rect_filled(caret.round_to_pixels(ui.pixels_per_point()), 0, theme().text);
        }
    }

    /// Runs of visible lines for which `is` gives the same answer.
    fn runs<T: PartialEq>(&self, mut is: impl FnMut(usize) -> Option<T>) -> Vec<(Range<usize>, T)> {
        let mut out: Vec<(Range<usize>, T)> = Vec::new();
        for line in self.visible.clone() {
            let Some(what) = is(line) else { continue };
            match out.last_mut() {
                Some((range, same)) if range.end == line && *same == what => range.end = line + 1,
                _ => out.push((line..line + 1, what)),
            }
        }
        out
    }

    fn paint_code(&self, ui: &Ui, origin: Pos2) {
        let t = theme();
        let mut block = 0;
        let blocks = self.runs(|line| {
            let read = self.doc.line(line);
            block += usize::from(self.doc.opens_code(line));
            read.kind.is_code().then(|| (block, layout::left_of(read) - layout::CODE_PAD))
        });
        for (lines, (_, left)) in blocks {
            let ends = !self.doc.opens_code(lines.end - 1) && self.doc.line(lines.end - 1).kind == Kind::Fence
                || lines.end == self.doc.lines().len();
            let top = if self.doc.opens_code(lines.start) { 8 } else { 0 };
            let bottom = if ends { 8 } else { 0 };
            let rect = Rect::from_min_max(
                pos2(origin.x + left, origin.y + self.tops[lines.start]),
                pos2(origin.x + self.paper.width, origin.y + self.tops[lines.end]),
            );
            let radius = CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
            ui.painter().rect_filled(rect, radius, t.code);
        }
    }

    fn paint_quotes(&self, ui: &Ui, origin: Pos2) {
        let deepest = self.visible.clone().map(|line| self.doc.line(line).quotes).max().unwrap_or(0);
        for depth in 0..deepest.min(12) {
            for (lines, ()) in self.runs(|line| (self.doc.line(line).quotes > depth).then_some(())) {
                let x = origin.x + f32::from(depth) * QUOTE;
                let rect = Rect::from_min_max(
                    pos2(x, origin.y + self.tops[lines.start] + 1.0),
                    pos2(x + 3.0, origin.y + self.tops[lines.end] - 1.0),
                );
                ui.painter().rect_filled(rect, 1, theme().line_strong);
            }
        }
    }

    /// Fills the part of the visible lines that a range covers.
    fn fill(&self, ui: &Ui, origin: Pos2, range: &Range<usize>, color: Color32, radius: u8) -> Option<Rect> {
        self.fill_with(ui, origin, range, color, radius, true)
    }

    /// `breaks` shows a line break as a small piece after the line.
    fn fill_with(
        &self,
        ui: &Ui,
        origin: Pos2,
        range: &Range<usize>,
        color: Color32,
        radius: u8,
        breaks: bool,
    ) -> Option<Rect> {
        let mut all: Option<Rect> = None;
        let lines = self.doc.buffer().line_at(range.start)..self.doc.buffer().line_at(range.end) + 1;
        for line in lines.start.max(self.visible.start)..lines.end.min(self.visible.end) {
            let Some(laid) = self.laid(line) else { continue };
            let (start, end) = (self.doc.buffer().start(line), self.doc.buffer().end(line));
            let here = range.start.max(start) - start..range.end.min(end) - start;
            let move_by = vec2(origin.x, origin.y + self.tops[line] + laid.above);
            for rect in spans(ui, laid, here, breaks && range.end > end) {
                let rect = rect.translate(move_by);
                ui.painter().rect_filled(rect.round_to_pixels(ui.pixels_per_point()), radius, color);
                all = Some(all.map_or(rect, |a| a.union(rect)));
            }
        }
        all
    }

    /// Fills behind what a version added.
    fn paint_changes(&self, ui: &Ui, origin: Pos2) {
        let Some(earlier) = &self.earlier else { return };
        let paper = theme().tint(earlier.tint).paper;
        for (range, _) in earlier.changes.iter().filter(|(_, change)| *change == Change::Added) {
            self.fill_with(ui, origin, range, paper, 3, false);
        }
    }

    fn paint_found(&self, ui: &Ui, origin: Pos2, found: &[Range<usize>], at: Option<usize>) {
        let t = theme();
        let (from, to) =
            (self.doc.buffer().start(self.visible.start), self.doc.buffer().end(self.visible.end.saturating_sub(1)));
        let first = found.partition_point(|range| range.end < from);
        for (i, range) in found.iter().enumerate().skip(first).take_while(|(_, range)| range.start <= to) {
            let color = if at == Some(i) { t.accent.gamma_multiply(0.55) } else { t.selection };
            self.fill(ui, origin, range, color, 3);
        }
    }

    fn paint_selection(&mut self, ui: &Ui, origin: Pos2) {
        let range = self.doc.sel.range();
        self.marked = None;
        if !range.is_empty() {
            let t = theme();
            let color = if self.focused { t.selection } else { t.picked };
            self.marked = self.fill(ui, origin, &range, color, 0);
        }
    }

    fn paint_line(&self, ui: &Ui, origin: Pos2, line: usize, images: &mut Images, place: &Place) {
        let t = theme();
        let Some(laid) = self.laid(line) else { return };
        let read = self.doc.line(line);
        let top = origin.y + self.tops[line];
        let at = pos2(origin.x + laid.x, top + laid.above);
        let painter = ui.painter();
        if let Some(head) = &laid.head {
            let galley = galley(ui, head);
            painter.galley(pos2(at.x - galley.size().x, at.y), galley, t.faint);
        }
        let quiet = laid.seen.points.is_empty();
        if let Some(mark) = laid.image.as_ref().filter(|_| quiet && !laid.bare) {
            return self.paint_no_image(ui, line, at, mark, images, place);
        }
        match read.kind {
            Kind::Rule | Kind::RowRule if quiet => {
                let y = painter.round_to_pixel_center(at.y + self.doc.shapes[line].height / 2.0);
                let color = if read.kind == Kind::Rule { t.line_strong } else { t.line };
                painter.hline(at.x..=origin.x + self.paper.width, y, Stroke::new(1.0, color));
                return;
            }
            Kind::Row => return self.paint_row(ui, origin, line, laid),
            Kind::Fence if quiet => {
                let name = laid.job.text.trim_start_matches(['`', '~', ' ']).to_string();
                let galley = Txt::new(name).size(11.5).faint().one_line().galley(ui, self.paper.width - 40.0);
                painter.galley(pos2(at.x, at.y + 4.0), galley, t.faint);
                return;
            }
            Kind::Bullet if laid.head.is_none() => bullet(ui, pos2(at.x - 14.0, at.y + LINE / 2.0 + 0.5), read.level),
            Kind::Number(number) if laid.head.is_none() => {
                let galley = galley(ui, &layout::number(number, &t));
                painter.galley(pos2(at.x - 6.0 - galley.size().x, at.y), galley, t.muted);
            }
            _ => {}
        }
        if !laid.bare {
            painter.galley(at, galley(ui, &laid.job), t.text);
            underline(ui, laid, at);
        }
        if let Some(mark) = &laid.image {
            let address = &self.doc.buffer().line(line)[mark.to.clone()];
            let texture = images.get(ui.ctx(), address, place);
            if let Some(rect) = self.picture_rect(line, laid, images) {
                paint_image(ui, rect.translate(origin.to_vec2()), texture);
            }
        }
    }

    /// A row of a table: its cells, the hairline under it, and its bars while
    /// the cursor is in it.
    fn paint_row(&self, ui: &Ui, origin: Pos2, line: usize, laid: &Laid) {
        let t = theme();
        let top = origin.y + self.tops[line];
        for part in laid.parts() {
            let at = pos2(origin.x + part.x, top + laid.above);
            ui.painter().galley(at, galley(ui, &part.job), t.text);
            underline(ui, part, at);
        }
        if !layout::is_head(&self.doc, line) {
            let y = ui.painter().round_to_pixel_center(origin.y + self.tops[line + 1] - 0.5);
            let across = origin.x + laid.x - layout::TABLE_PAD..=origin.x + self.paper.width;
            ui.painter().hline(across, y, Stroke::new(1.0, t.line));
        }
    }

    /// A quiet line in place of an image that is missing or not read yet.
    fn paint_no_image(&self, ui: &Ui, line: usize, at: Pos2, mark: &Mark, images: &mut Images, place: &Place) {
        let t = theme();
        let text = self.doc.buffer().line(line);
        let address = &text[mark.to.clone()];
        images.get(ui.ctx(), address, place);
        let alt = &text[mark.inner.clone()];
        let name = if alt.is_empty() { address.rsplit('/').next().unwrap_or(address) } else { alt };
        let label = match (super::images::is_web(address), images.is_missing(address)) {
            (true, _) => format!("{address} is on the web and is not loaded"),
            (_, true) => format!("{name} was not found"),
            _ => name.to_string(),
        };
        icons::paint(ui.painter(), "image", pos2(at.x + 8.0, at.y + LINE / 2.0), 15.0, t.faint, false);
        let galley = Txt::new(label).size(13.0).faint().one_line().galley(ui, self.paper.width - 40.0);
        ui.painter().galley(pos2(at.x + 23.0, at.y + (LINE - galley.size().y) / 2.0), galley, t.faint);
    }

    /// The boxes of to-dos, which can be ticked without going into the text.
    pub(super) fn boxes(&mut self, ui: &mut Ui, origin: Pos2, out: &mut Happened) {
        let mut ticked = None;
        let mut names: Vec<u64> = Vec::new();
        for line in self.visible.clone() {
            let Kind::Todo(done) = self.doc.line(line).kind else { continue };
            let Some(laid) = self.laid(line).filter(|l| l.head.is_none()) else { continue };
            let middle = self.tops[line] + laid.above + LINE / 2.0;
            let center = pos2(origin.x + laid.x - TODO + 8.5, origin.y + middle + 1.0);
            let rect = Rect::from_center_size(center, Vec2::splat(21.0));
            if !ui.clip_rect().intersects(rect) {
                continue;
            }
            let name = name_of(&laid.job.text);
            let twins = names.iter().filter(|n| **n == name).count();
            names.push(name);
            let builder = UiBuilder::new().id_salt((self.id, name, twins)).max_rect(rect);
            let mut child = ui.new_child(builder);
            child.set_clip_rect(ui.clip_rect());
            let t = theme();
            let label = if laid.job.text.trim().is_empty() { "Empty to-do" } else { laid.job.text.trim() };
            if checkbox(&mut child, done, label, t.muted).clicked() {
                ticked = Some(line);
            }
        }
        if let Some(line) = ticked.filter(|_| self.earlier.is_none()) {
            let edit = actions::tick_line(&self.doc, line);
            let sel = self.doc.sel;
            self.doc.apply(&Edit { edits: vec![edit], sel }, Undo::Other, ui.input(|i| i.time));
            out.changed = true;
        }
    }
}

/// The line under links. It stands a little under the letters, where that of a
/// text layout would touch the next row.
fn underline(ui: &Ui, laid: &Laid, at: Pos2) {
    let galley = galley(ui, &laid.job);
    let is_link = |mark: &&Mark| mark.is_link() && mark.look != Look::Tag;
    for mark in laid.marks.iter().filter(is_link) {
        for rect in super::editor::spans(ui, laid, mark.inner.clone(), false) {
            let row = galley.rows.iter().find(|row| (row.min_y() - rect.min.y).abs() < 0.5);
            let base = row.and_then(|row| row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y));
            let y = at.y + base.unwrap_or(rect.max.y - 6.0) + 4.0;
            // The spans count from the left of the line.
            let start = at.x - laid.x + rect.min.x;
            // A space where the line is wrapped is not underlined.
            let last = row.and_then(|row| {
                let words = row.glyphs.iter().filter(|glyph| !glyph.chr.is_whitespace());
                words.map(|glyph| at.x + row.pos.x + glyph.max_x()).rfind(|x| *x <= start + rect.width() + 0.5)
            });
            let across = start..=last.unwrap_or(start + rect.width());
            ui.painter().hline(
                across,
                ui.painter().round_to_pixel_center(y),
                Stroke::new(1.0, theme().accent_text.gamma_multiply(0.4)),
            );
        }
    }
}

/// A picture, or a quiet area while it is read again.
fn paint_image(ui: &Ui, rect: Rect, texture: Option<egui::TextureHandle>) {
    let rect = rect.round_to_pixels(ui.pixels_per_point());
    let Some(texture) = texture else {
        ui.painter().rect_filled(rect, 8, theme().card);
        return;
    };
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    let shape = egui::epaint::RectShape::filled(rect, 8, Color32::WHITE).with_texture(texture.id(), uv);
    ui.painter().add(shape);
}

fn name_of(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn bullet(ui: &Ui, center: Pos2, level: u8) {
    let t = theme();
    match level % 3 {
        0 => drop(ui.painter().circle_filled(center, 2.5, t.muted)),
        1 => drop(ui.painter().circle_stroke(center, 2.5, Stroke::new(1.0, t.muted))),
        _ => drop(ui.painter().rect_filled(Rect::from_center_size(center, Vec2::splat(4.0)), 1, t.muted)),
    }
}
