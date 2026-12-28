//! Small pictures of the film as it was and as it is, drawn one at a time off the window thread. Only a few are kept:
//! two thousand changes can be walked through without filling the memory.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use gpui::{Context, IntoElement, Pixels, RenderImage, canvas, prelude::*};
use vv_core::Id;
use vv_core::model::Project;
use vv_engine::render::Options;

use crate::state::{app, transport};
use crate::ui::{drop_picture, paint_picture, to_image};

const KEPT: usize = 48;

/// Which film a picture shows, by a number that the caller gives to it, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shot {
    pub film: u64,
    pub sequence: Id,
    pub frame: i64,
    /// In pixels of the screen.
    pub height: u32,
}

/// The film as it is now.
pub const NOW: u64 = 0;
/// The film as it was at the hand-over. The numbers after it are the versions.
pub const OLD: u64 = 1;

struct Done {
    /// The film it was drawn from. Another one with the same number is drawn again, and until then this is shown. While
    /// this is kept no other film can come to lie at its address.
    of: Weak<Project>,
    image: Option<Arc<RenderImage>>,
    used: u64,
}

#[derive(Default)]
pub struct Shots {
    done: HashMap<Shot, Done>,
    wanted: Vec<(Shot, Arc<Project>)>,
    busy: bool,
    clock: u64,
}

fn drawn_from(of: &Weak<Project>, film: &Arc<Project>) -> bool {
    std::ptr::eq(of.as_ptr(), Arc::as_ptr(film))
}

impl Shots {
    /// Forgets what was wanted and not begun. Call it before a drawing, which wants again what it still shows.
    pub fn begin(&mut self) {
        self.wanted.clear();
        self.clock += 1;
    }

    /// The picture, or `None` until it is there. The caller is told by a notification.
    pub fn get(&mut self, shot: Shot, film: &Arc<Project>, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let clock = self.clock;
        let old = self.done.get_mut(&shot).map(|d| {
            d.used = clock;
            (drawn_from(&d.of, film), d.image.clone())
        });
        if !old.as_ref().is_some_and(|o| o.0) && !self.wanted.iter().any(|w| w.0 == shot) {
            self.wanted.push((shot, film.clone()));
            self.next(cx);
        }
        old.and_then(|o| o.1)
    }

    /// Lets go of everything, when another film or another hand-over is shown.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.wanted.clear();
        for (_, d) in self.done.drain() {
            d.image.into_iter().for_each(|i| drop_picture(i, cx));
        }
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        // The player needs the computer for itself.
        if self.busy || transport(cx).read(cx).playing {
            return;
        }
        let Some((shot, film)) = (!self.wanted.is_empty()).then(|| self.wanted.remove(0)) else { return };
        self.busy = true;
        let session = app(cx).read(cx).session.clone();
        let of = Arc::downgrade(&film);
        let task = cx.background_executor().spawn(async move {
            let s = film.sequence(shot.sequence)?;
            let scale = (shot.height as f32 / s.settings.height.max(1) as f32).clamp(0.02, 1.);
            to_image(&session.render_project(&film, shot.sequence, shot.frame, Options { scale, sdr_preview: true, ..Default::default() }))
        });
        cx.spawn(async move |me, cx| {
            let image = task.await;
            me.update(cx, |s, cx| {
                s.busy = false;
                if let Some(old) = s.done.insert(shot, Done { of, image, used: s.clock })
                    && let Some(i) = old.image
                {
                    drop_picture(i, cx);
                }
                s.trim(cx);
                s.next(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn trim(&mut self, cx: &mut Context<Self>) {
        while self.done.len() > KEPT {
            let Some(oldest) = self.done.iter().min_by_key(|d| d.1.used).map(|d| *d.0) else { return };
            if let Some(i) = self.done.remove(&oldest).and_then(|d| d.image) {
                drop_picture(i, cx);
            }
        }
    }
}

/// The picture whole inside its box, or over all of it. One that nearly has its shape leaves no hairline either way.
pub fn drawn(image: Option<Arc<RenderImage>>, covers: bool, radius: Pixels) -> impl IntoElement {
    let paint = canvas(|_, _, _| {}, move |b, _, window, _| {
        let Some(i) = &image else { return };
        let (size, shape) = (i.size(0), f32::from(b.size.width) / f32::from(b.size.height).max(1.));
        let near = (size.width.0 as f32 / size.height.0.max(1) as f32 / shape - 1.).abs() < 0.03;
        paint_picture(i, b, covers || near, radius, window)
    });
    paint.size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_film_never_passes_for_the_one_a_picture_was_drawn_from() {
        let mut film = Arc::new(Project::new("One"));
        for _ in 0..50 {
            let of = Arc::downgrade(&film);
            assert!(drawn_from(&of, &film));
            drop(film);
            film = Arc::new(Project::new("Another"));
            assert!(!drawn_from(&of, &film));
        }
    }
}
