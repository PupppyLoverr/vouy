//! What a [`Field`] with several lines needs on top: wrapped lines, scrolling, and moving up and down.

use std::ops::Range;

use gpui::{
    App, Bounds, DispatchPhase, ElementId, ElementInputHandler, Entity, GlobalElementId, LayoutId, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString,
    Style, TextAlign, TextRun, TextStyle, UnderlineStyle, Window, WrappedLine, fill, point, prelude::*, px, relative, size,
};

use super::field::Field;
use crate::theme::Theme;

pub const LINE: f32 = 21.;

/// The text as it was drawn last.
#[derive(Default)]
pub struct Lines {
    /// Each paragraph with its place in the text and its first row.
    all: Vec<(usize, usize, WrappedLine)>,
    rows: usize,
    scroll: Pixels,
    /// The caret was scrolled into view for this place of it.
    followed: Option<(usize, usize)>,
}

fn rows_of(line: &WrappedLine) -> usize {
    line.wrap_boundaries().len() + 1
}

impl Lines {
    /// Where a place in the text is, from the top left of all lines.
    fn place(&self, at: usize) -> Point<Pixels> {
        let Some((start, row, line)) = self.all.iter().rev().find(|(start, ..)| *start <= at) else { return Point::default() };
        let p = line.position_for_index((at - start).min(line.len()), px(LINE)).unwrap_or_default();
        point(p.x, p.y + px(LINE) * *row as f32)
    }

    fn index(&self, p: Point<Pixels>) -> usize {
        let row = (p.y / px(LINE)).max(0.) as usize;
        let Some((start, first, line)) = self.all.iter().rev().find(|(_, first, _)| *first <= row) else { return 0 };
        let row = (row - first).min(rows_of(line) - 1);
        let (Ok(at) | Err(at)) = line.closest_index_for_position(point(p.x.max(px(0.)), px(LINE) * row as f32), px(LINE));
        start + at
    }

    pub fn bounds(&self, range: Range<usize>, within: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        let (a, b) = (self.place(range.start), self.place(range.end));
        let to = if a.y == b.y { b.x } else { within.size.width };
        let from = within.origin + a - point(px(0.), self.scroll);
        Some(Bounds::new(from, size((to - a.x).max(px(1.)), px(LINE))))
    }

    pub fn scroll_by(&mut self, by: Pixels) {
        self.scroll -= by;
    }

    /// The parts of a selection, one for each row.
    fn covered(&self, range: &Range<usize>, width: Pixels) -> Vec<Bounds<Pixels>> {
        let (a, b) = (self.place(range.start), self.place(range.end));
        let mut out = Vec::new();
        let mut y = a.y;
        while y <= b.y {
            let left = if y == a.y { a.x } else { px(0.) };
            let right = if y == b.y { b.x } else { width };
            out.push(Bounds::new(point(left, y), size((right - left).max(px(2.)), px(LINE))));
            y += px(LINE);
        }
        out
    }
}

impl Field {
    /// The place one row up or down.
    pub(super) fn above(&self, at: usize, by: i32) -> usize {
        let p = self.lines.place(at);
        let y = p.y + px(LINE) * by as f32;
        if y < px(0.) {
            return 0;
        }
        if y >= px(LINE) * self.lines.rows as f32 {
            return self.content.len();
        }
        self.lines.index(point(p.x, y + px(1.))).min(self.content.len())
    }

    /// Start and end of the paragraph with the caret.
    pub(super) fn line_edges(&self) -> Range<usize> {
        let at = self.cursor_offset();
        let start = self.content[..at].rfind('\n').map_or(0, |i| i + 1);
        start..self.content[at..].find('\n').map_or(self.content.len(), |i| at + i)
    }

    pub(super) fn index_at(&self, p: Point<Pixels>) -> usize {
        let Some(bounds) = self.last_bounds else { return 0 };
        self.lines.index(p - bounds.origin + point(px(0.), self.lines.scroll)).min(self.content.len())
    }
}

pub struct AreaElement(pub Entity<Field>);

fn shape(input: &Field, style: &TextStyle, width: Pixels, window: &Window, cx: &App) -> Vec<WrappedLine> {
    let (text, color): (SharedString, _) =
        if input.content.is_empty() { (input.placeholder.clone(), Theme::get(cx).faint) } else { (input.content.clone(), style.color) };
    let run = TextRun { len: text.len(), font: style.font(), color, background_color: None, underline: None, strikethrough: None };
    let mark = input.marked_range.clone().filter(|_| !input.content.is_empty()).unwrap_or(0..0);
    let underline = Some(UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false });
    let runs =
        [TextRun { len: mark.start, ..run.clone() }, TextRun { len: mark.len(), underline, ..run.clone() }, TextRun { len: text.len() - mark.end, ..run }];
    let runs: Vec<_> = runs.into_iter().filter(|r| r.len > 0).collect();
    // The placeholder never takes a second line.
    let clamp = input.content.is_empty().then_some(1);
    let wrap = (!input.content.is_empty()).then_some(width);
    window.text_system().shape_text(text, style.font_size.to_pixels(window.rem_size()), &runs, wrap, clamp).map(|l| l.into_vec()).unwrap_or_default()
}

impl Element for AreaElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let (field, text) = (self.0.clone(), window.text_style());
        let id = window.request_measured_layout(style, move |known, room, window, cx| {
            let width = known.width.unwrap_or(match room.width {
                gpui::AvailableSpace::Definite(w) => w,
                _ => px(0.),
            });
            let input = field.read(cx);
            let rows = shape(input, &text, width, window, cx).iter().map(rows_of).sum::<usize>();
            size(width, px(LINE) * rows.clamp(1, input.rows) as f32)
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let shaped = shape(self.0.read(cx), &style, bounds.size.width, window, cx);
        self.0.update(cx, |input, _| {
            let (mut start, mut row) = (0, 0);
            input.lines.all.clear();
            for line in shaped {
                let (len, rows) = (line.len(), rows_of(&line));
                input.lines.all.push((start, row, line));
                start += len + 1;
                row += rows;
            }
            input.lines.rows = row;
            let caret = input.cursor_offset();
            let most = (px(LINE) * row as f32 - bounds.size.height).max(px(0.));
            let now = Some((caret, input.content.len()));
            if input.lines.followed != now {
                input.lines.followed = now;
                let y = input.lines.place(caret).y;
                input.lines.scroll = input.lines.scroll.max(y + px(LINE) - bounds.size.height).min(y);
            }
            input.lines.scroll = input.lines.scroll.clamp(px(0.), most);
            input.last_bounds = Some(bounds);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let t = Theme::get(cx);
        let field = self.0.clone();
        let focus = field.read(cx).focus_handle.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, field.clone()), cx);
        window.on_mouse_event({
            let field = field.clone();
            move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    field.update(cx, |f, cx| {
                        if f.is_selecting {
                            f.select_to(f.index_at(e.position), window, cx);
                        }
                    });
                }
            }
        });
        window.on_mouse_event({
            let field = field.clone();
            move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    field.update(cx, |f, _| f.is_selecting = false);
                }
            }
        });
        let lit = focus.is_focused(window);
        let lines = field.update(cx, |f, _| std::mem::take(&mut f.lines));
        let input = field.read(cx);
        let (selected, empty) = (input.selected_range.clone(), input.content.is_empty());
        let top = bounds.origin - point(px(0.), lines.scroll);
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            if !selected.is_empty() && lit {
                for b in lines.covered(&selected, bounds.size.width) {
                    window.paint_quad(fill(Bounds::new(top + b.origin, b.size), t.selection));
                }
            }
            for (_, row, line) in &lines.all {
                let at = top + point(px(0.), px(LINE) * *row as f32);
                if at.y < bounds.bottom() && at.y + px(LINE) * rows_of(line) as f32 > bounds.top() {
                    let _ = line.paint(at, px(LINE), TextAlign::Left, None, window, cx);
                }
            }
            if lit && selected.is_empty() {
                let p = if empty { Point::default() } else { lines.place(selected.end) };
                let at = top + p + point(px(0.), px(2.));
                window.paint_quad(fill(Bounds::new(at, size(px(1.5), px(LINE - 4.))), t.text));
            }
        });
        field.update(cx, |f, _| f.lines = lines);
    }
}
