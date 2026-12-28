//! Showing pictures from the engine. Each new picture takes the place of the last one in graphics memory.

use std::sync::Arc;

use gpui::{App, Bounds, Context, Corners, IntoElement, Pixels, Render, RenderImage, Styled, Window, canvas, px, size};
use smallvec::smallvec;
use vv_frame::Frame;

/// Turns a frame into a texture. This takes a few milliseconds for a full HD picture, so do it off the window thread.
pub fn to_image(frame: &Frame) -> Option<Arc<RenderImage>> {
    let (w, h) = frame.size();
    let data = image::RgbaImage::from_raw(w as u32, h as u32, frame.to_bgra8_premultiplied())?;
    Some(Arc::new(RenderImage::new(smallvec![image::Frame::new(data)])))
}

/// The largest rectangle with the shape `picture` inside `room`, in the middle.
pub fn fit(picture: (f32, f32), room: Bounds<Pixels>) -> Bounds<Pixels> {
    let (w, h): (f32, f32) = (room.size.width.into(), room.size.height.into());
    let scale = (w / picture.0.max(1.)).min(h / picture.1.max(1.));
    Bounds::centered_at(room.center(), size(px((picture.0 * scale).max(1.)), px((picture.1 * scale).max(1.))))
}

/// The smallest rectangle with the shape `picture` that covers `room`, in the middle.
pub fn cover(picture: (f32, f32), room: Bounds<Pixels>) -> Bounds<Pixels> {
    let (w, h): (f32, f32) = (room.size.width.into(), room.size.height.into());
    let scale = (w / picture.0.max(1.)).max(h / picture.1.max(1.));
    Bounds::centered_at(room.center(), size(px(picture.0 * scale), px(picture.1 * scale)))
}

/// A view that shows a stream of pictures without keeping the old ones.
#[derive(Default)]
pub struct Picture {
    now: Option<Arc<RenderImage>>,
    busy: bool,
    next: Option<Arc<Frame>>,
    fill: bool,
    radius: Pixels,
}

impl Picture {
    pub fn new() -> Self {
        Self::default()
    }

    /// Covers the whole view and cuts what sticks out, for thumbnails.
    pub fn covering(mut self) -> Self {
        self.fill = true;
        self
    }

    pub fn rounded(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.now.is_none()
    }

    /// Shows a frame. It is prepared on another thread, one at a time; of those that arrive meanwhile only the newest is
    /// shown.
    pub fn show(&mut self, frame: Arc<Frame>, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            self.next = Some(frame);
            return;
        }
        self.busy = true;
        cx.spawn_in(window, async move |this, cx| {
            let image = cx.background_executor().spawn(async move { to_image(&frame) }).await;
            this.update_in(cx, |p, window, cx| {
                p.busy = false;
                p.set(image, window, cx);
                if let Some(next) = p.next.take() {
                    p.show(next, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Shows a texture that is ready, and frees the one before it.
    pub fn set(&mut self, image: Option<Arc<RenderImage>>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = std::mem::replace(&mut self.now, image) {
            window.drop_image(old).ok();
        }
        cx.notify();
    }
}

impl Render for Picture {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (image, covers, radius) = (self.now.clone(), self.fill, self.radius);
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                if let Some(image) = &image {
                    paint_picture(image, b, covers, radius, window);
                }
            },
        )
        .size_full()
    }
}

/// Draws a texture inside `room`, whole or covering it.
pub fn paint_picture(image: &Arc<RenderImage>, room: Bounds<Pixels>, covers: bool, radius: Pixels, window: &mut Window) {
    let s = image.size(0);
    let shape = (s.width.0 as f32, s.height.0 as f32);
    let (at, clip) = if covers { (cover(shape, room), room) } else { (fit(shape, room), fit(shape, room)) };
    window.paint_image(clip, at, Corners::all(radius), image.clone(), 0, false).ok();
}

/// Frees a texture that nothing shows any more.
pub fn drop_picture(image: Arc<RenderImage>, cx: &mut App) {
    let id = cx.active_window().or_else(|| cx.windows().first().copied());
    if let Some(w) = id {
        cx.defer(move |cx| {
            w.update(cx, |_, window, _| window.drop_image(image).ok()).ok();
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::point;

    use super::*;

    fn room() -> Bounds<Pixels> {
        Bounds::new(point(px(10.), px(10.)), size(px(200.), px(100.)))
    }

    #[test]
    fn a_picture_fits_whole() {
        let b = fit((100., 100.), room());
        assert_eq!((b.size.width, b.size.height), (px(100.), px(100.)));
        assert_eq!(b.origin, point(px(60.), px(10.)));
    }

    #[test]
    fn a_picture_covers_everything() {
        let b = cover((100., 100.), room());
        assert_eq!((b.size.width, b.size.height), (px(200.), px(200.)));
        assert_eq!(b.origin, point(px(10.), px(-40.)));
    }

    #[test]
    fn textures_are_blue_first() {
        let f = Frame::from_fn(2, 1, |x, _| if x == 0 { [1., 0., 0., 1.] } else { [0., 0., 0., 0.] });
        let image = to_image(&f).unwrap();
        assert_eq!(image.as_bytes(0).unwrap(), &[0, 0, 255, 255, 0, 0, 0, 0]);
    }
}
