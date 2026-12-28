//! The small picture of a file: a frame of it, or its sound.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Bounds, IntoElement, Pixels, Styled, Window, canvas, fill, point, px, size};
use vv_core::model::{MediaItem, MediaKind};
use vv_engine::Session;

use crate::pictures::{Thumbs, round_time};
use crate::theme::{R_CLIP, Theme};
use crate::ui::paint_picture;

pub fn kind_icon(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video => "movie",
        MediaKind::Audio => "music",
        MediaKind::Image => "photo",
    }
}

/// Which moment of a file is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// One that says what the file is.
    Rest,
    /// Where the pointer is along the picture, 0 to 1.
    Along(f32),
    Second(f64),
}

/// The second of a file that stands for it. The first frames are often black.
pub fn rest_at(long: f64) -> f64 {
    (long * 0.12).min(3.)
}

pub fn still(m: Arc<MediaItem>, session: Arc<Session>, thumbs: Rc<RefCell<Thumbs>>, at: At) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, cx| paint(&m, &session, &thumbs, at, b, window, cx)).size_full()
}

fn paint(m: &MediaItem, session: &Session, thumbs: &RefCell<Thumbs>, at: At, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let t = *Theme::get(cx);
    if m.kind == MediaKind::Audio {
        window.paint_quad(fill(b, t.raise).corner_radii(R_CLIP));
        if let Some(p) = session.peaks(m.id).filter(|p| !p.values.is_empty()) {
            let loud = p.values.iter().fold(0.02f32, |m, v| m.max(-v[0]).max(v[1]));
            wave(&p.values, loud, b, t.wave[0], window);
        }
    } else {
        let long = m.info.duration;
        let seconds = match at {
            _ if m.kind == MediaKind::Image => 0.,
            At::Along(x) => round_time(x as f64 * long, long / 32.),
            At::Second(s) => s,
            At::Rest => rest_at(long),
        };
        let image = thumbs.borrow_mut().get(session, m.id, seconds);
        match image {
            Some(image) => paint_picture(&image, b, true, R_CLIP, window),
            None => {
                window.paint_quad(fill(b, t.raise).corner_radii(R_CLIP));
                let place = Bounds::centered_at(b.center(), size(px(16.), px(16.)));
                window.paint_svg(place, format!("icons/{}.svg", kind_icon(m.kind)).into(), None, gpui::TransformationMatrix::unit(), t.faint, cx).ok();
            }
        }
    }
    if let (At::Along(x), true) = (at, m.kind != MediaKind::Image) {
        window.paint_quad(fill(Bounds::new(point(b.left() + (b.size.width - px(1.)) * x, b.top()), size(px(1.), b.size.height)), t.hand));
    }
}

/// A sound as bars from its lowest and highest values, `loud` filling the height.
pub fn wave(values: &[[f32; 2]], loud: f32, b: Bounds<Pixels>, color: gpui::Hsla, window: &mut Window) {
    let (w, h): (f32, f32) = (b.size.width.into(), b.size.height.into());
    let n = (w / 3.) as usize;
    for i in 0..n {
        let from = i * values.len() / n;
        let to = ((i + 1) * values.len() / n).max(from + 1).min(values.len());
        // A few points of each part are enough to draw it, however long the sound is.
        let jump = ((to - from) / 24).max(1);
        let top = values[from..to].iter().step_by(jump).fold(0f32, |m, v| m.max(v[1]).max(-v[0]));
        let bar = ((top / loud).sqrt() * h * 0.8).max(1.);
        window.paint_quad(fill(Bounds::new(point(b.left() + px(i as f32 * 3. + 0.5), b.top() + px((h - bar) / 2.)), size(px(2.), px(bar))), color));
    }
}
