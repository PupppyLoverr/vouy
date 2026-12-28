//! Another version of the film's picture, laid over it while a tool shows one: the film without some effects, a step of a
//! graph, a mask alone. It is made away from the window's thread, one picture at a time, and of the wishes that come
//! meanwhile only the last one counts.

use std::sync::Arc;

use gpui::{App, AppContext, Context, Entity, IntoElement, Render, RenderImage, Window, canvas, div, prelude::*, px};
use vv_core::Project;
use vv_engine::render::Options;

use crate::state::{app, transport};
use crate::ui::{drop_picture, paint_picture, to_image};

/// Makes the project whose picture is shown out of the film's own. `None` shows the film as it is.
pub type Version = Arc<dyn Fn(&Project) -> Option<Project> + Send + Sync>;

/// What a cover shows. Two wishes with the same name make the same version of the same film.
#[derive(Clone)]
pub struct Wish {
    pub name: String,
    pub version: Version,
}

struct Key {
    name: String,
    project: Arc<Project>,
    frame: i64,
    scale: u32,
}

impl PartialEq for Key {
    fn eq(&self, o: &Self) -> bool {
        self.name == o.name && self.frame == o.frame && self.scale == o.scale && Arc::ptr_eq(&self.project, &o.project)
    }
}

pub struct Cover {
    wish: fn(&App) -> Option<Wish>,
    image: Option<Arc<RenderImage>>,
    shown: Option<Key>,
    busy: bool,
}

impl Cover {
    /// `wish` is asked again whenever the film, the state of the window or the playhead changes.
    pub fn new(wish: fn(&App) -> Option<Wish>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            cx.observe(&transport(cx), |c: &mut Self, _, cx| c.refresh(cx)).detach();
            cx.observe(&app(cx), |c: &mut Self, _, cx| c.refresh(cx)).detach();
            let mut c = Self { wish, image: None, shown: None, busy: false };
            c.refresh(cx);
            c
        })
    }

    fn key(&self, cx: &App) -> Option<(Key, Version)> {
        let w = (self.wish)(cx)?;
        let t = transport(cx).read(cx);
        Some((Key { name: w.name, project: app(cx).read(cx).project.clone(), frame: t.frame, scale: (t.scale * 1000.) as u32 }, w.version))
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some((key, version)) = self.key(cx) else {
            self.shown = None;
            if let Some(i) = self.image.take() {
                drop_picture(i, cx);
                cx.notify();
            }
            return;
        };
        if self.shown.as_ref() == Some(&key) {
            return;
        }
        let session = app(cx).read(cx).session.clone();
        let options = Options { scale: (key.scale as f32 / 1000.).clamp(0.05, 1.), draft: true, transparent: false, sdr_preview: true };
        let (project, frame) = (key.project.clone(), key.frame);
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let image = cx
                .background_executor()
                .spawn(async move { version(&project).and_then(|p| to_image(&session.render_project(&p, p.active_sequence, frame, options))) })
                .await;
            this.update(cx, |c, cx| {
                c.busy = false;
                // What was asked for may have ended, or be something else by now.
                if (c.wish)(cx).is_some_and(|w| w.name == key.name) {
                    if let Some(old) = std::mem::replace(&mut c.image, image) {
                        drop_picture(old, cx);
                    }
                    c.shown = Some(key);
                } else if let Some(i) = image {
                    drop_picture(i, cx);
                }
                c.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Cover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A picture of another wish must not stand under the words of this one.
        let fits = (self.wish)(cx).is_some_and(|w| self.shown.as_ref().is_some_and(|k| k.name == w.name));
        let image = self.image.clone().filter(|_| fits);
        div().absolute().inset_0().children(image.map(|i| canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&i, b, true, px(0.), window)).absolute().size_full()))
    }
}
