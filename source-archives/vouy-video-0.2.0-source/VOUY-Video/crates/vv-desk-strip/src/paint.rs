//! What the strip and the map draw in the same way.

use std::sync::Arc;

use gpui::{App, BorderStyle, Bounds, Entity, Hsla, Pixels, Point, RenderImage, SharedString, TextAlign, TextRun, TruncateFrom, Window, fill, font, point, px, quad, transparent_black};
use vv_core::Id;
use vv_core::model::{Project, Sequence};
use vv_engine::Session;
use vv_engine::media::Moment;

use crate::draw::area;
use crate::pictures::Thumbs;
use crate::source::{face, sight, sight_of};
use crate::stills::{Scene, View, stills};
use crate::theme::{BW_SEL, Theme, Type};
use crate::ui::paint_picture;

/// The film as it is now, for drawing.
#[derive(Clone)]
pub struct Film {
    pub session: Arc<Session>,
    pub project: Arc<Project>,
    pub sequence: Arc<Sequence>,
}

/// Where a stretch gets its picture from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A moment of a file.
    File(Moment),
    /// There is no file: the frame is drawn, as for a title on a colour.
    Drawn(i64, SharedString),
    /// Nothing is there.
    Empty,
}

impl Source {
    /// Whether it comes from this file.
    pub fn is_from(&self, media: Id) -> bool {
        matches!(self, Source::File(m) if m.media == media)
    }

    pub fn of(film: &Film, from: i64, to: i64) -> Source {
        if let Some(found) = sight_of(&film.project, &film.sequence, from, to) {
            return Source::File(found);
        }
        Source::drawn(film, (from + to) / 2)
    }

    /// The picture that stands for a whole scene.
    pub fn of_scene(film: &Film, from: i64, to: i64) -> Source {
        let frame = face(&film.project, &film.sequence, from, to);
        match sight(&film.project, &film.sequence, frame) {
            Some(found) => Source::File(found),
            None => Source::of(film, from, to),
        }
    }

    fn drawn(film: &Film, frame: i64) -> Source {
        // The clips say when it has to be drawn anew.
        let clips: Vec<usize> = film.sequence.visible_tracks().filter_map(|t| t.clip_at(frame)).map(|c| Arc::as_ptr(c) as usize).collect();
        if clips.is_empty() { Source::Empty } else { Source::Drawn(frame, format!("film {} {frame} {clips:x?}", film.sequence.id).into()) }
    }

    /// The picture, once it is there.
    pub fn picture(&self, film: &Film, thumbs: &mut Thumbs, cx: &mut App) -> Option<Arc<RenderImage>> {
        match self {
            // While it is being read, one from close by may stand for it.
            Source::File(m) => thumbs.get_at(&film.session, *m, || (m.frame - 4 * m.step, m.frame + 4 * m.step)),
            Source::Drawn(frame, key) => {
                let (project, sequence, frame) = (film.project.clone(), film.sequence.id, *frame);
                let scale = (180. / film.sequence.settings.height.max(1) as f32).min(1.);
                stills(cx).update(cx, |s, cx| s.get(key, move |_| Some(Scene { project: (*project).clone(), sequence, frame, scale, view: View::Whole }), cx))
            }
            Source::Empty => None,
        }
    }
}

/// A picture that covers its room, or the ground it will stand on.
pub fn tile(source: &Source, room: Bounds<Pixels>, radius: Pixels, film: &Film, thumbs: &mut Thumbs, window: &mut Window, cx: &mut App) {
    let t = Theme::get(cx);
    let ground = if matches!(source, Source::File(..)) { t.raise } else { t.black };
    window.paint_quad(quad(room, radius, ground, px(0.), transparent_black(), BorderStyle::Solid));
    if let Some(image) = source.picture(film, thumbs, cx) {
        paint_picture(&image, room, true, radius, window);
    }
}

/// Asks for another frame when more pictures were ready than one frame takes over.
pub fn go_on<T: 'static>(me: &Entity<T>, window: &Window) {
    let me = me.downgrade();
    window.on_next_frame(move |_, cx| _ = me.update(cx, |_, cx| cx.notify()));
}

fn rim(b: Bounds<Pixels>, radius: Pixels, width: Pixels, color: Hsla, window: &mut Window) {
    window.paint_quad(quad(b, radius, transparent_black(), width, color, BorderStyle::Solid));
}

/// A line of 2 in `hand` around something, with its dark or light edge inside and outside.
pub fn hand_box(room: Bounds<Pixels>, radius: Pixels, edges: bool, t: &Theme, window: &mut Window) {
    let around = |by: Pixels| Bounds::new(room.origin - point(by, by), room.size + gpui::size(by * 2., by * 2.));
    if edges {
        rim(around(BW_SEL + px(1.)), radius + px(1.), px(1.), t.edge, window);
        rim(room, (radius - BW_SEL).max(px(0.)), px(1.), t.edge, window);
    }
    rim(around(BW_SEL), radius, BW_SEL, t.hand, window);
}

/// An upright line of 2 with an edge on both sides.
pub fn upright(x: f32, top: f32, tall: f32, color: Hsla, edge: Hsla, window: &mut Window) {
    window.paint_quad(fill(area(x - 2., top, 4., tall), edge));
    window.paint_quad(fill(area(x - 1., top, 2., tall), color));
}

/// The line over a part that an AI holds or changed. `quiet` is an AI that is paused. In light it has its edge everywhere,
/// in dark where it lies on footage.
pub fn ai_line(x: f32, y: f32, w: f32, quiet: bool, t: &Theme, window: &mut Window) {
    if !t.dark {
        window.paint_quad(fill(area(x - 1., y - 1., w + 2., 4.), t.ai_edge));
    }
    window.paint_quad(fill(area(x, y, w, 2.), if quiet { t.ai_weak } else { t.ai_bg }));
}

/// A tick on a picture.
pub fn tick(x: f32, top: f32, wide: f32, tall: f32, color: Hsla, edge: Hsla, window: &mut Window) {
    window.paint_quad(fill(area(x - wide / 2. - 1., top - 1., wide + 2., tall + 2.), edge));
    window.paint_quad(fill(area(x - wide / 2., top, wide, tall), color));
}

/// One line of text, cut with dots when it is wider than `most`. Gives its width.
pub fn words(text: impl Into<SharedString>, at: Point<Pixels>, tall: f32, ty: Type, color: Hsla, most: f32, window: &mut Window, cx: &mut App) -> f32 {
    let line = shape(text, ty, color, most, window);
    let wide = line.width.into();
    line.paint(at, px(tall), TextAlign::Left, None, window, cx).ok();
    wide
}

/// The same with its right end at `at`.
pub fn words_before(text: impl Into<SharedString>, at: Point<Pixels>, tall: f32, ty: Type, color: Hsla, window: &mut Window, cx: &mut App) -> f32 {
    let line = shape(text, ty, color, f32::MAX, window);
    let wide = line.width;
    line.paint(at - point(wide, px(0.)), px(tall), TextAlign::Left, None, window, cx).ok();
    wide.into()
}

/// How wide a line of text is.
pub fn width(text: &str, ty: Type, window: &mut Window) -> f32 {
    shape(text.to_string(), ty, transparent_black(), f32::MAX, window).width.into()
}

fn shape(text: impl Into<SharedString>, ty: Type, color: Hsla, most: f32, window: &mut Window) -> gpui::ShapedLine {
    let mut f = font(ty.family());
    f.weight = ty.weight;
    let text: SharedString = text.into();
    // A name can hold a line break.
    let text = if text.contains('\n') { SharedString::from(text.replace('\n', " ")) } else { text };
    let run = |s: &SharedString| TextRun { len: s.len(), font: f.clone(), color, background_color: None, underline: None, strikethrough: None };
    let whole = window.text_system().shape_line(text.clone(), ty.size, &[run(&text)], None);
    if f32::from(whole.width) <= most {
        return whole;
    }
    let runs = [run(&text)];
    let (short, _) = window.text_system().line_wrapper(f.clone(), ty.size).truncate_line(text, px(most.max(1.)), "\u{2026}", &runs, TruncateFrom::End);
    window.text_system().shape_line(short.clone(), ty.size, &[run(&short)], None)
}
