//! Words and small shapes on the canvas of the timeline.

use gpui::{App, Bounds, Corners, Hsla, Pixels, ShapedLine, SharedString, TextAlign, TextRun, Window, fill, font, outline, point, px};

pub use crate::draw::area;
use crate::theme::{BW, BW_SEL, R_SEL, Theme, Type};

pub type Area = Bounds<Pixels>;

fn shaped(s: SharedString, ty: Type, color: Hsla, window: &Window) -> ShapedLine {
    let mut f = font(ty.family());
    f.weight = ty.weight;
    let run = TextRun { len: s.len(), font: f, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(s, ty.size, &[run], None)
}

pub fn width(s: impl Into<SharedString>, ty: Type, window: &Window) -> f32 {
    shaped(s.into(), ty, gpui::black(), window).width.into()
}

/// Writes one line from `at`, in the middle of `tall`, and returns how wide it is.
pub fn write(s: impl Into<SharedString>, ty: Type, color: Hsla, at: (f32, f32), tall: f32, window: &mut Window, cx: &mut App) -> f32 {
    write_in(s, ty, color, at, f32::MAX, tall, window, cx).0
}

/// The same in a room that may be too narrow: what does not fit ends in an ellipsis. Tells whether all of it did fit.
#[allow(clippy::too_many_arguments)]
pub fn write_in(s: impl Into<SharedString>, ty: Type, color: Hsla, at: (f32, f32), room: f32, tall: f32, window: &mut Window, cx: &mut App) -> (f32, bool) {
    let s: SharedString = s.into();
    let mut line = shaped(s.clone(), ty, color, window);
    let whole = f32::from(line.width) <= room;
    if !whole {
        let dots = width("\u{2026}", ty, window);
        let cut = if room > dots { line.index_for_x(px(room - dots)).unwrap_or(s.len()) } else { 0 };
        if cut == 0 {
            return (0., false);
        }
        line = shaped(format!("{}\u{2026}", s[..cut].trim_end()).into(), ty, color, window);
    }
    line.paint(point(px(at.0.round()), px(at.1.round())), px(tall), TextAlign::Left, None, window, cx).ok();
    (line.width.into(), whole)
}

/// Writes one line that ends at `right`.
pub fn write_back(s: impl Into<SharedString>, ty: Type, color: Hsla, right: f32, y: f32, tall: f32, window: &mut Window, cx: &mut App) -> f32 {
    let line = shaped(s.into(), ty, color, window);
    let wide: f32 = line.width.into();
    line.paint(point(px((right - wide).round()), px(y.round())), px(tall), TextAlign::Left, None, window, cx).ok();
    wide
}

/// Figures with their unit ("8 s", "50 %") in the mono face, and how wide they are. Its space is as wide as a figure,
/// too wide between a number and its unit.
pub struct Figures {
    /// The words, each with the place where it begins.
    parts: Vec<(String, f32)>,
    ty: Type,
    pub wide: f32,
}

impl Figures {
    pub fn new(words: &str, ty: Type, window: &Window) -> Self {
        let mut parts: Vec<(String, f32)> = vec![];
        let mut wide = 0.;
        for word in words.split(' ') {
            wide += parts.last().map_or(0., |p| if p.0.ends_with(|c: char| c.is_ascii_digit()) { 3. } else { 6. });
            parts.push((word.into(), wide));
            wide += width(word.to_string(), ty, window);
        }
        Self { parts, ty, wide }
    }

    pub fn write(self, color: Hsla, at: (f32, f32), tall: f32, window: &mut Window, cx: &mut App) {
        for (word, x) in self.parts {
            write(word, self.ty, color, (at.0 + x, at.1), tall, window, cx);
        }
    }
}

pub fn quad(b: Area, color: Hsla, window: &mut Window) {
    window.paint_quad(fill(b, color));
}

pub fn grown(b: Area, by: f32) -> Area {
    b.dilate(px(by))
}

/// The outline of what is selected: 2 px in `hand` inside the clip and 1 px of dark around it, which makes it stand
/// out from pictures.
pub fn selected(b: Area, t: &Theme, window: &mut Window) {
    window.paint_quad(outline(grown(b, 1.), t.edge, gpui::BorderStyle::Solid).corner_radii(R_SEL + px(1.)).border_widths(BW));
    window.paint_quad(outline(b, t.hand, gpui::BorderStyle::Solid).corner_radii(R_SEL).border_widths(BW_SEL));
}

/// The outline of the clip an AI edits at this moment.
pub fn edited(b: Area, t: &Theme, on_footage: bool, window: &mut Window) {
    if on_footage || !t.dark {
        for (b, r) in [(grown(b, 1.), R_SEL + px(1.)), (grown(b, -2.), R_SEL - px(1.))] {
            window.paint_quad(outline(b, t.ai_edge, gpui::BorderStyle::Solid).corner_radii(r).border_widths(BW));
        }
    }
    window.paint_quad(outline(b, t.ai_bg, gpui::BorderStyle::Solid).corner_radii(R_SEL).border_widths(BW_SEL));
}

pub fn outlined(b: Area, radius: Pixels, color: Hsla, window: &mut Window) {
    window.paint_quad(outline(b, color, gpui::BorderStyle::Solid).corner_radii(radius).border_widths(BW));
}

/// Corners at the top or at the bottom only.
pub fn corners(top: Pixels, bottom: Pixels) -> Corners<Pixels> {
    Corners { top_left: top, top_right: top, bottom_left: bottom, bottom_right: bottom }
}
