//! Small things drawn by hand on a canvas.

use gpui::{App, Bounds, FontWeight, Hsla, PathBuilder, Pixels, Point, SharedString, TextAlign, TextRun, Window, font, point, px, size};

use crate::theme::{MONO, SANS, Type};

pub fn area(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w.max(0.)), px(h.max(0.))))
}

/// Writes one line in the middle of a row `tall` pixels high and returns how wide it is.
pub fn text(s: impl Into<SharedString>, at: Point<Pixels>, tall: f32, big: f32, mono: bool, color: Hsla, window: &mut Window, cx: &mut App) -> f32 {
    let s: SharedString = s.into();
    let mut f = font(if mono { MONO } else { SANS });
    f.weight = FontWeight::MEDIUM;
    let run = TextRun { len: s.len(), font: f, color, background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(s, px(big), &[run], None);
    let width: f32 = line.width.into();
    line.paint(at, px(tall), TextAlign::Left, None, window, cx).ok();
    width
}

/// How wide a line of text is.
pub fn wide(s: impl Into<SharedString>, kind: &Type, window: &Window) -> f32 {
    let s: SharedString = s.into();
    let mut f = font(kind.family());
    f.weight = kind.weight;
    let run = TextRun { len: s.len(), font: f, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(s, kind.size, &[run], None).width.into()
}

pub fn line(points: &[Point<Pixels>], width: f32, color: Hsla, window: &mut Window) {
    let Some(first) = points.first() else { return };
    let mut p = PathBuilder::stroke(px(width));
    p.move_to(*first);
    points[1..].iter().for_each(|q| p.line_to(*q));
    if let Ok(p) = p.build() {
        window.paint_path(p, color);
    }
}

/// Notes the place of an element and draws again when its size is new, for what depends on the room there is.
pub fn watch(into: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>) -> impl gpui::IntoElement {
    use gpui::Styled;
    let look = move |b: Bounds<Pixels>, window: &mut Window, _: &mut App| {
        if into.replace(b).size != b.size {
            window.on_next_frame(|window, _| window.refresh());
        }
    };
    gpui::canvas(look, |_, _, _, _| {}).absolute().inset_0()
}
