//! The small pictures of titles, templates and drawn things: the thing itself, over the frame at the playhead dimmed by
//! half (6.10).

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext, Context, Div, Entity, Global, RenderImage, Task, Window, canvas, div, prelude::*};
use vv_core::Project;
use vv_engine::Session;
use vv_engine::render::Options;

use crate::effects::entries::{Entry, Make};
use crate::effects::previews;
use crate::library::scenes::{self, STEPS, Shape};
use crate::state::{app, transport};
use crate::stills::{Scene, stills};
use crate::theme::{R_CLIP, Theme};
use crate::ui::{drop_picture, icon, paint_picture, to_image};

/// How wide the pictures are made, in points of the screen.
const WIDE: f32 = 320.;

/// The shape of the film, as the cards show it: never so tall or so flat that a card says nothing.
pub fn shape(p: &Project) -> Shape {
    let s = &p.active().settings;
    let ratio = (s.width as f32 / s.height.max(1) as f32).clamp(1.2, 2.4);
    ((1080. * ratio).round() as u32, 1080)
}

/// The frame at the playhead, small. It is made anew when the playhead has rested, and never while the film plays.
pub struct Ground {
    image: Option<Arc<RenderImage>>,
    of: Option<(Arc<Project>, i64)>,
    wait: Option<Task<()>>,
}

struct Shared(Entity<Ground>);
impl Global for Shared {}

pub fn ground(cx: &mut App) -> Entity<Ground> {
    if let Some(g) = cx.try_global::<Shared>() {
        return g.0.clone();
    }
    let g = cx.new(|_| Ground { image: None, of: None, wait: None });
    cx.set_global(Shared(g.clone()));
    g
}

impl Ground {
    /// Call it when cards are drawn. Asks for the frame when it is another one than the last.
    pub fn want(&mut self, cx: &mut Context<Self>) {
        let t = transport(cx).read(cx);
        let (playing, at) = (t.playing, t.frame);
        let project = app(cx).read(cx).project.clone();
        if playing || self.wait.is_some() || self.of.as_ref().is_some_and(|o| o.1 == at && Arc::ptr_eq(&o.0, &project)) {
            return;
        }
        let first = self.of.is_none();
        self.wait = Some(cx.spawn(async move |me, cx| {
            cx.background_executor().timer(Duration::from_millis(if first { 1 } else { 400 })).await;
            let Ok((session, project, at)) = me.update(cx, |_, cx| (app(cx).read(cx).session.clone(), app(cx).read(cx).project.clone(), transport(cx).read(cx).frame)) else { return };
            let film = project.clone();
            let image = cx.background_executor().spawn(async move {
                let s = film.active();
                if s.duration() == 0 {
                    return None;
                }
                let scale = scenes::scale((s.settings.width, s.settings.height), WIDE);
                to_image(&session.render_project(&film, s.id, at, Options { scale, draft: true, ..Default::default() }))
            });
            let image = image.await;
            me.update(cx, |g, cx| {
                g.wait = None;
                g.of = Some((project, at));
                if let Some(old) = std::mem::replace(&mut g.image, image) {
                    drop_picture(old, cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }
}

/// What an entry looks like. With `k` it is a step of its moving picture.
fn scene(e: &Entry, values: &[(String, String)], k: Option<usize>, shape: Shape) -> impl FnOnce(&Session) -> Option<Scene> + Send + 'static {
    let (make, values) = (e.make.clone(), values.to_vec());
    let scale = scenes::scale(shape, WIDE);
    move |session| match make {
        Make::Title(id) => scenes::title(&id, &values, k, shape, scale),
        Make::Template(id) => scenes::template(&id, &values, k, None, shape, scale),
        Make::Generator { kind } => scenes::graphic(&kind, k, shape, scale),
        Make::Letters => scenes::letters(&previews::sample(&session.folders().cache)?, k, shape, scale),
        _ => None,
    }
}

fn key(e: &Entry, shape: Shape) -> String {
    format!("card {} {}", e.id, shape.0)
}

/// The picture of a card, with the words that were typed for it. `step` counts while the pointer rests on it, and then
/// it moves.
pub fn picture(e: &Entry, values: &[(String, String)], shape: Shape, step: Option<usize>, cx: &mut App) -> Div {
    let t = *Theme::get(cx);
    let key = key(e, shape);
    let all = stills(cx);
    let still = all.update(cx, |s, cx| s.get(&key, scene(e, values, None, shape), cx));
    let failed = all.read(cx).failed(&key);
    // Its frames are made one by one, and those that are there are shown in turn. They show the same part of the picture
    // as the still, so that comes first.
    let moving = step.filter(|_| still.is_some()).and_then(|n| {
        let frames: Vec<_> = (0..STEPS).filter_map(|k| all.update(cx, |s, cx| s.get(&format!("{key}#{k}"), scene(e, values, Some(k), shape), cx))).collect();
        (frames.len() > 2).then(|| frames[n % frames.len()].clone())
    });
    // A template is a film of its own and fills its card.
    let ground = (!matches!(e.make, Make::Template(_))).then(|| ground(cx).read(cx).image.clone()).flatten();
    let shown = moving.or(still);
    div().relative().size_full().bg(t.blk).when(failed, |d| d.flex().items_center().justify_center().child(icon(e.section.icon(), 16., t.faint))).child(
        canvas(
            |_, _, _| {},
            move |b, _, window: &mut Window, _| {
                if let Some(g) = &ground {
                    paint_picture(g, b, true, R_CLIP, window);
                    window.paint_quad(gpui::fill(b, gpui::black().opacity(0.5)).corner_radii(R_CLIP));
                }
                if let Some(p) = &shown {
                    paint_picture(p, b, true, R_CLIP, window);
                }
            },
        )
        .absolute()
        .size_full(),
    )
}

/// The moving picture of a card that nobody looks at any more is not made.
pub fn left(e: &Entry, shape: Shape, cx: &mut App) {
    let key = key(e, shape);
    stills(cx).update(cx, |s, _| s.forget(&format!("{key}#")));
}

/// Other words were typed: the pictures of this card are made again.
pub fn forget(e: &Entry, shape: Shape, cx: &mut App) {
    let key = key(e, shape);
    stills(cx).update(cx, |s, _| s.forget(&key));
}
