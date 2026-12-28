//! Small real pictures of titles, templates and caption styles. They are rendered in the background, one at a time.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gpui::{App, AppContext, Context, Entity, Global, RenderImage};
use vv_core::{Id, Project};
use vv_engine::Session;
use vv_engine::frame::{Frame, luma};
use vv_engine::render::Options;

use crate::state::app;
use crate::ui::to_image;

/// What to draw: a project, one of its sequences and a frame, at a scale.
pub struct Scene {
    pub project: Project,
    pub sequence: Id,
    pub frame: i64,
    pub scale: f32,
    pub view: View,
}

#[derive(Clone, PartialEq, Debug)]
pub enum View {
    Whole,
    /// Goes near what is drawn, on a plain dark ground. Small titles can be read that way.
    Close,
    /// The same without a ground, to be laid over another picture.
    Clear,
    /// Draws these frames and keeps the one that shows most.
    Best(Vec<i64>),
}

/// A part of a picture: left, top, width and height, from 0 to 1.
type Crop = [f32; 4];

fn draw(session: &Session, s: &Scene, crop: Option<Crop>) -> Option<(Arc<RenderImage>, Option<Crop>)> {
    let shot = |frame, scale, transparent| session.render_project(&s.project, s.sequence, frame, Options { scale, transparent, ..Default::default() });
    match &s.view {
        View::Whole => Some((to_image(&shot(s.frame, s.scale, false))?, None)),
        View::Best(frames) => {
            let all = frames.iter().map(|f| shot(*f, s.scale, false));
            let best = all.max_by(|a, b| spread(a).total_cmp(&spread(b)))?;
            Some((to_image(&best)?, None))
        }
        View::Close | View::Clear => {
            // A closer view needs more points, up to twice as many each way.
            let f = shot(s.frame, s.scale * 2., true);
            let c = crop.unwrap_or_else(|| around(&f));
            Some((to_image(&cut(&f, c, s.view == View::Close))?, Some(c)))
        }
    }
}

/// How much there is to see in a picture.
fn spread(f: &Frame) -> f32 {
    let all: Vec<f32> = f.pixels().iter().step_by(7).map(|p| luma([p[0], p[1], p[2]])).collect();
    let n = all.len().max(1) as f32;
    let mean = all.iter().sum::<f32>() / n;
    all.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n
}

/// The part of a picture with something in it and some room around, in the shape of the picture and never less than 45% of it.
fn around(f: &Frame) -> Crop {
    let (w, h) = (f.width() as f32, f.height() as f32);
    let (mut l, mut t, mut r, mut b) = (w, h, 0f32, 0f32);
    for y in 0..f.height() {
        for (x, p) in f.row(y).iter().enumerate() {
            if p[3] > 0.08 {
                (l, t, r, b) = (l.min(x as f32), t.min(y as f32), r.max(x as f32 + 1.), b.max(y as f32 + 1.));
            }
        }
    }
    if r <= l {
        return [0., 0., 1., 1.];
    }
    let side = ((r - l) / w * 1.25).max((b - t) / h * 1.5).clamp(0.45, 1.);
    let place = |a: f32, z: f32, long: f32| ((a + z) / 2. / long - side / 2.).clamp(0., 1. - side);
    [place(l, r, w), place(t, b, h), side, side]
}

/// Cuts a part out, and puts it on the dark ground if it wants one.
fn cut(f: &Frame, c: Crop, grounded: bool) -> Frame {
    let (w, h) = (f.width() as f32, f.height() as f32);
    let (tw, th) = ((w * c[2]).round().max(2.) as usize, (h * c[3]).round().max(2.) as usize);
    Frame::from_fn(tw, th, |x, y| {
        let p = f.sample_inside(c[0] * w + x as f32 + 0.5, c[1] * h + y as f32 + 0.5);
        if !grounded {
            return p;
        }
        let k = y as f32 / th as f32;
        let ground = [0.23 - 0.14 * k, 0.275 - 0.165 * k, 0.325 - 0.195 * k];
        let under = 1. - p[3];
        [p[0] + ground[0] * under, p[1] + ground[1] * under, p[2] + ground[2] * under, 1.]
    })
}

type Make = Box<dyn FnOnce(&Session) -> Option<Scene> + Send>;

pub struct Stills {
    done: HashMap<String, Option<Arc<RenderImage>>>,
    waiting: VecDeque<(String, Make)>,
    now: Option<String>,
    /// Which part of a picture was shown, so that the moving preview shows the same.
    crops: HashMap<String, Crop>,
}

struct Shared(Entity<Stills>);
impl Global for Shared {}

/// The pictures that all panels share. Observe it to see new ones.
pub fn stills(cx: &mut App) -> Entity<Stills> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let s = cx.new(|_| Stills { done: HashMap::new(), waiting: VecDeque::new(), now: None, crops: HashMap::new() });
    cx.set_global(Shared(s.clone()));
    s
}

impl Stills {
    /// The picture for a key. The first time it is asked for, `make` says what to draw, off the window thread.
    pub fn get(&mut self, key: &str, make: impl FnOnce(&Session) -> Option<Scene> + Send + 'static, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        if let Some(p) = self.done.get(key) {
            return p.clone();
        }
        if self.now.as_deref() != Some(key) && !self.waiting.iter().any(|w| w.0 == key) {
            // Pictures of a moving preview are wanted now, the others in the order they are seen.
            let at = if key.contains('#') { self.waiting.iter().take_while(|w| w.0.contains('#')).count() } else { self.waiting.len() };
            self.waiting.insert(at, (key.into(), Box::new(make)));
            self.next(cx);
        }
        None
    }

    /// Leaves out pictures that nobody looks at any more.
    pub fn forget(&mut self, start: &str) {
        self.waiting.retain(|w| !w.0.starts_with(start));
    }

    /// Whether a picture was tried and could not be made.
    pub fn failed(&self, key: &str) -> bool {
        self.done.get(key).is_some_and(Option::is_none)
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        if self.now.is_some() {
            return;
        }
        let Some((key, make)) = self.waiting.pop_front() else { return };
        self.now = Some(key.clone());
        let session = app(cx).read(cx).session.clone();
        let crop = key.split_once('#').map(|(base, _)| self.crops.get(base).copied().unwrap_or([0., 0., 1., 1.]));
        let task = cx.background_executor().spawn(async move { draw(&session, &make(&session)?, crop) });
        cx.spawn(async move |me, cx| {
            let (image, crop) = task.await.map_or((None, None), |(i, c)| (Some(i), c));
            me.update(cx, |s, cx| {
                if let Some(c) = crop
                    && !key.contains('#')
                {
                    s.crops.insert(key.clone(), c);
                }
                s.done.insert(key, image);
                s.now = None;
                s.next(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_title_is_seen_from_near() {
        let dot =
            |x0: usize, y0: usize| Frame::from_fn(160, 90, move |x, y| if (x0..x0 + 20).contains(&x) && (y0..y0 + 5).contains(&y) { [1.; 4] } else { [0.; 4] });
        let c = around(&dot(10, 70));
        assert_eq!((c[0], c[2]), (0., 0.45));
        assert!((c[1] - 0.55).abs() < 1e-4);
        assert_eq!(around(&Frame::new(16, 9)), [0., 0., 1., 1.]);
        assert_eq!(around(&Frame::filled(16, 9, [1.; 4])), [0., 0., 1., 1.]);
        let near = cut(&dot(10, 70), c, true);
        assert_eq!((near.width(), near.height()), (72, 41));
        assert!(near.pixels().iter().all(|p| p[3] == 1.));
        assert!(cut(&dot(10, 70), c, false).pixels().iter().any(|p| p[3] == 0.));
    }
}
