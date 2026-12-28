//! "As it will be written": the frame at the playhead in the size and the shape of the format, over the picture.

use gpui::{AnyView, App, AppContext, Context, Entity, Global, IntoElement, Render, Window, div, prelude::*, relative};
use vv_engine::render::Options;

use super::plan::{Format, picture_size};
use super::current;
use crate::state::{app, transport};
use crate::theme::Theme;
use crate::ui::Picture;

#[derive(Default)]
struct On(bool);

impl Global for On {}

struct Made(Entity<Written>);

impl Global for Made {}

pub fn is_on(cx: &App) -> bool {
    cx.try_global::<On>().is_some_and(|o| o.0)
}

pub fn turn(cx: &mut App) {
    cx.set_global(On(!is_on(cx)));
    app(cx).update(cx, |_, cx| cx.notify());
}

/// The view over the picture while the switch is on, for a format that has a picture.
pub fn over_picture(cx: &mut App) -> Option<AnyView> {
    if !is_on(cx) || app(cx).read(cx).frame.tool.as_deref() != Some("export") {
        return None;
    }
    let e = current(cx)?;
    let e = e.read(cx);
    let f = e.formats.get(e.at).filter(|f| !e.other && f.settings.video.is_some())?.clone();
    if cx.try_global::<Made>().is_none() {
        let view = cx.new(Written::new);
        cx.set_global(Made(view));
    }
    let view = cx.global::<Made>().0.clone();
    view.update(cx, |w, _| w.format = Some(f));
    Some(view.into())
}

/// The film, the frame of it, and how much of its size is drawn.
type Asked = (usize, i64, u32);

struct Written {
    format: Option<Format>,
    picture: Entity<Picture>,
    /// What the picture shows or will show.
    of: Option<Asked>,
    busy: bool,
}

/// Where the film stands in a file of another shape: the part of the width and of the height it takes.
fn inside(film: (u32, u32), file: (u32, u32)) -> (f32, f32) {
    let (a, b) = (film.0 as f32 / film.1.max(1) as f32, file.0 as f32 / file.1.max(1) as f32);
    if a > b { (1., b / a) } else { (a / b, 1.) }
}

impl Written {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&transport(cx), |_, _, cx| cx.notify()).detach();
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        Self { format: None, picture: cx.new(|_| Picture::new()), of: None, busy: false }
    }

    /// Draws the frame on another thread. Frames that pass while it does are left out.
    fn ask(&mut self, scale: f32, window: &mut Window, cx: &mut Context<Self>) {
        let state = app(cx).read(cx);
        let asked = (std::sync::Arc::as_ptr(&state.project) as usize, state.playhead(), (scale * 1000.) as u32);
        if self.busy || self.of == Some(asked) {
            return;
        }
        (self.of, self.busy) = (Some(asked), true);
        let (session, sequence) = (state.session.clone(), state.project.active_sequence);
        let options = Options { scale, draft: false, transparent: false, sdr_preview: true };
        cx.spawn_in(window, async move |me, cx| {
            let frame = cx.background_executor().spawn(async move { session.render_frame(sequence, asked.1, options) }).await;
            me.update_in(cx, |w, window, cx| {
                w.busy = false;
                w.picture.update(cx, |p, cx| p.show(std::sync::Arc::new(frame), window, cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Written {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let set = app(cx).read(cx).sequence().settings.clone();
        let Some(f) = self.format.clone() else { return div() };
        let film = (set.width.max(1), set.height.max(1));
        let file = picture_size(&f.settings, &set);
        let part = inside(film, file);
        // More points than the film has would show nothing more here.
        let scale = (file.0 as f32 * part.0 / film.0 as f32).clamp(0.05, 1.);
        self.ask(scale, window, cx);
        // The file fits into the place of the film, and the film into the file.
        let room = inside(file, film);
        let size = |of: (f32, f32)| div().flex().items_center().justify_center().w(relative(of.0)).h(relative(of.1));
        let shown = size(part).child(self.picture.clone());
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(if room == (1., 1.) { t.black } else { t.stage })
            .child(size(room).bg(t.black).child(shown))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_film_gets_bars_in_a_tall_file() {
        let (w, h) = inside((1920, 1080), (1080, 1920));
        assert_eq!(w, 1.);
        assert!((h - 0.3164).abs() < 0.001, "{h}");
        assert_eq!(inside((1920, 804), (1280, 536)).0, 1.);
        assert!((inside((1080, 1920), (1920, 1080)).0 - 0.3164).abs() < 0.001);
    }
}
