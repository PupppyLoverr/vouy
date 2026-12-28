//! The parts of the camera clip along a ruler, and the sound of the cameras under them. A cut can be moved by hand.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, ContentMask, Context, CursorStyle, Entity, Hsla, IntoElement, MouseButton, MouseDownEvent, Pixels, Render, ScrollDelta, ScrollEvent, Window, canvas,
    div, fill, prelude::*, px,
};
use vv_core::model::{Clip, TrackRole};
use vv_core::{Command, Id, Rate};
use vv_engine::media_io::Peaks;

use crate::draw::{area, text, wide};
use crate::make::here;
use crate::pictures::Thumbs;
use crate::run::Run;
use crate::state::{AppEvent, app, transport};
use crate::stretch::{self, Stretch};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::ui::{Item, Phase, Place, Track, h, item, open_menu, paint_picture, pointer_area, v};
use crate::{prefs, tool};

/// How near to a cut the pointer catches it.
const NEAR: f32 = 5.;
/// What a wheel that turns by lines moves for each of them.
const LINE: f32 = 40.;

/// The stretch of the clip that is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    /// The first and the last frame of the clip.
    pub all: (i64, i64),
    pub from: f64,
    /// Pixels for each frame.
    pub ppf: f64,
    pub width: f32,
}

impl View {
    /// Keeps the stretch inside the clip, and no closer than one frame for 24 pixels.
    fn hold(&mut self) {
        let long = (self.all.1 - self.all.0).max(1) as f64;
        let whole = self.width as f64 / long;
        self.ppf = self.ppf.clamp(whole, whole.max(24.));
        self.from = self.from.min(self.all.1 as f64 - self.width as f64 / self.ppf).max(self.all.0 as f64);
    }

    /// Takes a clip and a width. A clip that was shown whole stays whole.
    pub fn fit(&mut self, all: (i64, i64), width: f32) {
        let whole = self.ppf <= 0. || self.is_whole();
        (self.all, self.width) = (all, width);
        if whole {
            self.ppf = 0.;
        }
        self.hold();
    }

    pub fn is_whole(&self) -> bool {
        self.ppf * (self.all.1 - self.all.0) as f64 <= self.width as f64 + 0.5
    }

    pub fn x(&self, frame: f64) -> f32 {
        ((frame - self.from) * self.ppf) as f32
    }

    pub fn frame(&self, x: f32) -> f64 {
        self.from + x as f64 / self.ppf.max(1e-9)
    }

    pub fn zoom(&mut self, by: f64, x: f32) {
        let still = self.frame(x);
        self.ppf *= by;
        self.hold();
        self.from = still - x as f64 / self.ppf;
        self.hold();
    }

    pub fn scroll(&mut self, by: f32) {
        self.from += by as f64 / self.ppf.max(1e-9);
        self.hold();
    }

    /// Turns the page when a frame is out of sight.
    pub fn follow(&mut self, frame: i64) -> bool {
        let x = self.x(frame as f64);
        if (0. ..=self.width).contains(&x) || !(self.all.0..self.all.1).contains(&frame) {
            return false;
        }
        self.from = frame as f64 - 0.05 * self.width as f64 / self.ppf;
        self.hold();
        true
    }
}

/// Frames between two numbers on the ruler, and between two marks.
pub fn steps(ppf: f64, rate: Rate) -> (i64, i64) {
    let second = rate.nominal().max(1);
    let list = [1, 2, 5, 10].into_iter().filter(|f| *f < second).chain([1, 2, 5, 10, 30, 60, 120, 300, 600, 1800, 3600].map(|s| s * second));
    let step = list.into_iter().find(|f| *f as f64 * ppf >= 110.).unwrap_or(7200 * second);
    let parts = [4, 5, 2, 3, 1].into_iter().find(|n| step % n == 0 && (step / n) as f64 * ppf >= 8.).unwrap_or(1);
    (step, step / parts)
}

/// The peaks of a file, and the loudest of every 2, 4, 8 and more of them.
struct Wave {
    of: Arc<Peaks>,
    levels: Vec<Vec<f32>>,
}

impl Wave {
    fn new(of: Arc<Peaks>) -> Self {
        let mut levels = vec![of.values.iter().map(|p| p[0].abs().max(p[1].abs())).collect::<Vec<f32>>()];
        while levels.last().is_some_and(|l| l.len() > 256) {
            let next = levels[levels.len() - 1].chunks(2).map(|p| p.iter().copied().fold(0., f32::max)).collect();
            levels.push(next);
        }
        Self { of, levels }
    }

    fn loudest(&self, from: f64, to: f64) -> f32 {
        let from = from.max(0.) as usize;
        let to = (to.ceil().max(0.) as usize).max(from + 1).min(self.levels[0].len());
        if from >= to {
            return 0.;
        }
        let k = (to - from).ilog2() as usize;
        let k = k.saturating_sub(1).min(self.levels.len() - 1);
        let l = &self.levels[k];
        l[from >> k..=((to - 1) >> k).min(l.len() - 1)].iter().copied().fold(0., f32::max)
    }
}

pub struct Cuts {
    pub view: View,
    run: Option<Run>,
    thumbs: Thumbs,
    waves: HashMap<Id, Wave>,
    head: Entity<Head>,
    room: Rc<Cell<Bounds<Pixels>>>,
    /// The cut that is moved, by the part before it, and the frame it stands at.
    moving: Option<(Id, i64)>,
    over_cut: bool,
}

impl Cuts {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let me = cx.entity();
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        cx.observe(&transport(cx), |c: &mut Self, t, cx| {
            let frame = t.read(cx).frame;
            let out = c.run.as_ref().is_some_and(|r| !(r.from()..r.to()).contains(&frame));
            // Another clip may be under the playhead now.
            if c.view.follow(frame) || out {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&app(cx), |_, _, e: &AppEvent, cx| if let AppEvent::Media(_) = e { cx.notify() }).detach();
        Self { view: View::default(), run: None, thumbs: Thumbs::new(96), waves: HashMap::new(), head: cx.new(|cx| Head::new(me, cx)), room: Default::default(), moving: None, over_cut: false }
    }

    pub fn zoom(&mut self, by: f64, cx: &mut Context<Self>) {
        let x = self.view.x(transport(cx).read(cx).frame as f64);
        let x = if (0. ..=self.view.width).contains(&x) { x } else { self.view.width / 2. };
        self.view.zoom(by, x);
        cx.notify();
    }

    pub fn whole(&mut self, cx: &mut Context<Self>) {
        self.view.ppf = 0.;
        self.view.hold();
        cx.notify();
    }

    fn wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let (dx, dy) = match e.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(p) => (p.x * LINE, p.y * LINE),
        };
        if e.modifiers.secondary(cx) {
            self.view.zoom(1.0035_f64.powf((dx + dy) as f64), (e.position.x - self.room.get().left()).into());
        } else {
            self.view.scroll(-(dx + dy));
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The part before the cut at this place.
    fn cut_at(&self, x: f32) -> Option<&Arc<Clip>> {
        let r = self.run.as_ref()?;
        let near = |c: &&Arc<Clip>| (self.view.x(c.end() as f64) - x).abs() <= NEAR;
        let i = r.part_at((self.view.frame(x).floor() as i64).clamp(r.from(), r.to() - 1))?;
        let last = r.parts.len() - 1;
        [i.checked_sub(1), Some(i)].into_iter().flatten().filter(|i| *i < last).map(|i| &r.parts[i]).find(near)
    }

    fn hand(&mut self, e: Track, cut: bool, cx: &mut Context<Self>) {
        let at = |v: &View, p: &crate::ui::PointerAt| v.frame((p.pos.x - p.bounds.left()).into()).round() as i64;
        match e {
            Track::Down(p) => {
                self.moving = if cut { self.cut_at((p.pos.x - p.bounds.left()).into()).map(|c| (c.id, c.end())) } else { None };
                if self.moving.is_none() {
                    self.seek(at(&self.view, &p), cx);
                }
            }
            Track::Move(p) => match self.moving {
                Some((left, _)) if p.moved() => self.roll(left, at(&self.view, &p), Phase::Live, cx),
                Some(_) => {}
                None => self.seek(at(&self.view, &p), cx),
            },
            Track::Up(p) => {
                if let Some((left, _)) = self.moving.take() {
                    if p.moved() {
                        self.roll(left, at(&self.view, &p), Phase::Done, cx);
                    } else {
                        self.seek(at(&self.view, &p), cx);
                    }
                }
            }
            Track::Cancel => {
                if let Some((left, was)) = self.moving.take() {
                    self.roll(left, was, Phase::Cancel, cx);
                }
            }
        }
        cx.notify();
    }

    fn seek(&self, frame: i64, cx: &mut App) {
        let Some(r) = &self.run else { return };
        let frame = frame.clamp(r.from(), r.to() - 1);
        transport(cx).update(cx, |t, cx| t.scrub(frame, cx));
    }

    fn roll(&self, left: Id, to: i64, phase: Phase, cx: &mut App) {
        app(cx).update(cx, |s, cx| _ = s.slide("Move the cut", vec![Command::Roll { left, to, linked: false }], phase, cx));
    }

    fn paint(&mut self, b: Bounds<Pixels>, tall: (f32, f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let Some(run) = self.run.clone() else { return };
        self.view.fit((run.from(), run.to()), b.size.width.into());
        let said = Stretch { from: self.view.from, to: self.view.frame(self.view.width), least: self.view.width as f64 / 24., most: (run.to() - run.from()) as f64 };
        cx.defer(move |cx| stretch::show("cameras", said, cx));
        let state = app(cx).read(cx);
        let (session, project, q) = (state.session.clone(), state.project.clone(), state.sequence().clone());
        let rate = q.settings.rate;
        let look = prefs::get(cx).clips;
        let v = self.view;
        let (left, top): (f32, f32) = (b.left().into(), b.top().into());
        let (ruler, cuts, sound) = tall;
        let playhead = state.playhead();
        let resting = (!transport(cx).read(cx).playing).then(|| left + v.x(playhead as f64));
        window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
            let quad = |a: Bounds<Pixels>, c: Hsla, window: &mut Window| window.paint_quad(fill(a, c));
            let (step, small) = steps(v.ppf, rate);
            let mut f = (v.from as i64).div_euclid(small) * small;
            while f as f64 <= v.frame(v.width) {
                let x = (left + v.x(f as f64)).round();
                let long = f % step == 0;
                if x >= left {
                    quad(area(x, top + ruler - if long { 8. } else { 4. }, 1., if long { 8. } else { 4. }), t.line2, window);
                }
                if long && x >= left {
                    let words = rate.timecode(f);
                    let words = words.strip_prefix("00:").unwrap_or(&words).to_string();
                    let end = x + 6. + wide(words.clone(), &z.label.number(), window);
                    // The playhead at rest would cover it, and the time under the picture says it.
                    let covered = resting.is_some_and(|h| h + 7. > x + 6. && h - 7. < end);
                    if end < left + v.width && !covered {
                        text(words, gpui::point(px(x + 6.), px(top)), ruler - 6., f32::from(z.label.size), true, t.faint, window, cx);
                    }
                }
                f += small;
            }
            // The parts.
            self.thumbs.begin();
            let y = top + ruler;
            let picture = t.clip_paint(Some(TrackRole::Picture), look);
            let ratio = q.settings.width.max(1) as f32 / q.settings.height.max(1) as f32;
            let each = (cuts * ratio).max(8.);
            let seen = |c: &Arc<Clip>| (v.x(c.start as f64).max(-each), v.x(c.end() as f64).min(v.width));
            let first = run.parts.partition_point(|c| (c.end() as f64) < v.from);
            let mut last_x = f32::MIN;
            for (i, c) in run.parts.iter().enumerate().skip(first) {
                let (a, e) = seen(c);
                if a > v.width {
                    break;
                }
                // Parts that share a pixel would be drawn over each other.
                if e.round() <= last_x {
                    continue;
                }
                last_x = e.round();
                let start = v.x(c.start as f64);
                let (a, e) = (start.max(0.).round(), e.round());
                let place = area(left + a, y, (e - a - 1.).max(1.), cuts);
                window.paint_quad(fill(place, picture.fill).corner_radii(R_CLIP));
                let angle = run.camera_of(i);
                if e - a > 6. {
                    let mut n = ((a - start) / each).floor().max(0.);
                    while start + n * each < e {
                        let (from, to) = (n as f64 * each as f64 / v.ppf, (n as f64 + 1.) * each as f64 / v.ppf);
                        let moment = vv_engine::media::moment(&project, rate, c, from, to);
                        if let Some(img) = moment.and_then(|m| self.thumbs.get_at(&session, m, || (m.frame - 8 * m.step, m.frame + 8 * m.step))) {
                            let whole = area(left + start + n * each, y, each, cuts);
                            let part = whole.intersect(&place);
                            if part.size.width > px(0.) {
                                window.with_content_mask(Some(ContentMask { bounds: part }), |window| paint_picture(&img, whole, true, px(0.), window));
                            }
                        }
                        n += 1.;
                    }
                }
                // What comes after the playhead is not cut yet while one goes through the clip.
                if c.start > playhead && run.part_at(playhead).is_some() {
                    quad(place, t.bg.opacity(0.35), window);
                }
                let name = run.cameras.angles.get(angle).map_or("", |a| a.name.as_str());
                let label = format!("{} {name}", angle + 1);
                let ty = z.label;
                let long = wide(label.clone(), &ty, window);
                let label = if long + 22. < e - a { label } else { (angle + 1).to_string() };
                let long = wide(label.clone(), &ty, window);
                if long + 14. < e - a {
                    let tall = 20_f32.min(cuts - 8.);
                    let chip = area(left + a + 6., y + (cuts - tall) / 2., long + 12., tall);
                    window.paint_quad(fill(chip, t.scrim).corner_radii(R_CLIP));
                    text(label, gpui::point(px(left + a + 12.), chip.top()), tall, f32::from(ty.size), false, t.on_scrim, window, cx);
                }
                if self.moving.is_some_and(|m| m.0 == c.id) {
                    quad(area(left + e - 1.5, y, 2., cuts), t.hand, window);
                }
            }
            self.thumbs.end(cx);
            // The sound.
            let y = y + cuts + 4.;
            let paint = t.clip_paint(Some(TrackRole::Sound), look);
            for c in run.sounds(&q) {
                let (a, e) = (v.x(c.start.max(run.from()) as f64).max(0.), v.x(c.end().min(run.to()) as f64).min(v.width));
                if e <= a {
                    continue;
                }
                let room = area(left + a, y, e - a, sound);
                window.paint_quad(fill(room, paint.fill).corner_radii(R_CLIP));
                let Some(angle) = run.cameras.angles.get(run.heard(c)) else { continue };
                let Some(peaks) = session.peaks(angle.media).filter(|p| !p.values.is_empty()) else { continue };
                let slot = self.waves.entry(angle.media).or_insert_with(|| Wave::new(peaks.clone()));
                if !Arc::ptr_eq(&slot.of, &peaks) {
                    *slot = Wave::new(peaks);
                }
                let (map, per) = (c.time_map(rate), slot.of.per_second as f64);
                let at = |x: f32| (map.at(v.frame(x) - c.start as f64) + angle.offset) * per;
                let gain = 10_f32.powf(c.audio.params.get("volume").map_or(0., |p| p.value.num()).clamp(-96., 24.) as f32 / 20.);
                let color = t.wave_of(TrackRole::Sound);
                let mut x = a.floor();
                while x < e {
                    let (p, q) = (at(x), at(x + 1.));
                    let half = ((slot.loudest(p.min(q), p.max(q)) * gain).clamp(0., 1.).sqrt() * (sound - 4.) / 2.).max(0.5);
                    quad(area(left + x, y + sound / 2. - half, 1., half * 2.), color, window);
                    x += 1.;
                }
            }
        });
        if self.thumbs.waiting {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
    }
}

/// The heights of the ruler, the parts and the sound.
pub fn heights(z: &Sizes) -> (f32, f32, f32) {
    if z.small { (20., 34., 22.) } else { (24., 54., 32.) }
}

/// What a right click on a part offers: its camera.
fn menu(run: &Run, part: usize, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut App) {
    let (clip, frame, now) = (run.parts[part].id, run.parts[part].start, run.camera_of(part));
    let mut items = vec![Item::Heading("Camera of this part".into())];
    for (i, a) in run.cameras.angles.iter().enumerate() {
        let pick = move |_: &mut Window, cx: &mut App| app(cx).update(cx, |s, cx| _ = s.edit(Command::SwitchAngle { clip, frame, angle: i }, cx));
        items.push(item(format!("{} {}", i + 1, a.name), pick).checked(i == now).into());
    }
    open_menu(Place::At(at), items, window, cx);
}

impl Render for Cuts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        self.run = here(cx);
        let tall = heights(&z);
        let (ruler, cuts, sound) = tall;
        let left = px(if z.small { 64. } else { 96. });
        let Some(run) = self.run.clone() else { return div() };
        let q = app(cx).read(cx).sequence().clone();
        let silent = run.sounds(&q).next().is_none();
        let word = |text: &'static str, tall: f32| z.label.on(h()).h(px(tall)).text_color(t.dim).child(text);
        let (me, room, over) = (cx.entity(), self.room.clone(), cx.entity());
        let (on_ruler, on_cuts) = (cx.entity(), cx.entity());
        let paint = canvas(
            move |b, _, _| room.set(b),
            move |b, _, window, cx| me.update(cx, |c, cx| c.paint(b, tall, window, cx)),
        );
        let cursor = if self.moving.is_some() || self.over_cut { CursorStyle::ResizeLeftRight } else { CursorStyle::Arrow };
        let lanes = div()
            .id("lanes")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(paint.absolute().size_full())
            .child(div().absolute().top_0().left_0().right_0().h(px(ruler)).child(pointer_area("ruler", CursorStyle::Arrow, move |e, _, cx| on_ruler.update(cx, |c, cx| c.hand(e, false, cx)))))
            .child(
                div()
                    .id("parts")
                    .absolute()
                    .top(px(ruler))
                    .left_0()
                    .right_0()
                    .h(px(cuts))
                    .on_mouse_move(move |e, _, cx| {
                        over.update(cx, |c, cx| {
                            let on = c.cut_at((e.position.x - c.room.get().left()).into()).is_some();
                            if on != c.over_cut {
                                c.over_cut = on;
                                cx.notify();
                            }
                        })
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|c, e: &MouseDownEvent, window, cx| {
                            // The menu takes the keyboard, and the tool under it does not take it back.
                            window.prevent_default();
                            let Some(r) = c.run.clone() else { return };
                            if let Some(i) = r.part_at(c.view.frame((e.position.x - c.room.get().left()).into()).floor() as i64) {
                                menu(&r, i, e.position, window, cx);
                            }
                        }),
                    )
                    .child(pointer_area("parts-hand", cursor, move |e, _, cx| on_cuts.update(cx, |c, cx| c.hand(e, true, cx)))),
            )
            .when(silent, |d| d.child(div().absolute().top(px(ruler + cuts + 4.)).left_0().right_0().h(px(sound)).child(tool::no_sound(&run, cx))))
            .child(div().absolute().size_full().child(self.head.clone()))
            .on_scroll(cx.listener(|c, e, _, cx| c.wheel(e, cx)));
        let names = v().flex_none().w(left).child(div().h(px(ruler))).child(word("Cuts", cuts)).child(div().h(px(4.))).child(word("Sound", sound));
        h().w_full().h(px(ruler + cuts + 4. + sound)).items_stretch().child(names).child(lanes)
    }
}

/// The playhead. It moves without the parts being drawn again.
struct Head {
    cuts: Entity<Cuts>,
}

impl Head {
    fn new(cuts: Entity<Cuts>, cx: &mut Context<Self>) -> Self {
        cx.observe(&transport(cx), |_, _, cx| cx.notify()).detach();
        Self { cuts }
    }
}

impl Render for Head {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (hand, ruler) = (Theme::get(cx).hand, heights(Sizes::get(cx)).0);
        let cuts = self.cuts.clone();
        canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let v = cuts.read(cx).view;
                let x = v.x(transport(cx).read(cx).frame as f64);
                if v.ppf <= 0. || x < 0. || x > v.width {
                    return;
                }
                let x = f32::from(b.left()) + x.round();
                let head = f32::from(b.top()) + ruler - 12.;
                window.paint_quad(fill(area(x - 1., head + 2., 2., f32::from(b.bottom()) - head - 2.), hand));
                let corners = gpui::Corners { top_left: px(2.), top_right: px(2.), bottom_left: px(5.), bottom_right: px(5.) };
                window.paint_quad(fill(area(x - 6., head, 12., 9.), hand).corner_radii(corners));
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_stays_inside_the_clip() {
        let mut v = View::default();
        v.fit((100, 400), 600.);
        assert!(v.is_whole() && v.x(100.) == 0. && v.x(400.) == 600.);
        v.zoom(4., 300.);
        assert!((v.frame(300.) - 250.).abs() < 1e-6, "what is under the pointer stays there");
        v.scroll(-1e6);
        assert_eq!(v.from, 100.);
        v.scroll(1e6);
        assert_eq!(v.frame(600.), 400.);
        // A wider window keeps the zoom, and a clip that was whole stays whole.
        let ppf = v.ppf;
        v.fit((100, 400), 700.);
        assert_eq!(v.ppf, ppf);
    }

    #[test]
    fn the_page_turns_with_the_playhead() {
        let mut v = View::default();
        v.fit((0, 1000), 500.);
        assert!(!v.follow(900), "all of it is in sight");
        v.zoom(4., 0.);
        assert!(v.follow(900) && (0. ..500.).contains(&v.x(900.)));
        assert!(!v.follow(2000), "that is another clip");
    }

    #[test]
    fn numbers_on_the_ruler_have_room() {
        for ppf in [0.01, 0.1, 1., 6., 24.] {
            let (step, small) = steps(ppf, Rate::new(24, 1));
            assert!(step as f64 * ppf >= 110. && step % small == 0, "{ppf}: {step} {small}");
        }
    }
}
