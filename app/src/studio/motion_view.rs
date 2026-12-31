//! The motion page: a stage, a timeline of keys, and the speed curve between
//! two of them.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, CursorStyle, Entity, EventEmitter, FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, PathBuilder, Pixels, Point, TextAlign, TextRun, Window, canvas, div, fill, point,
    prelude::*, px, relative, size,
};

use super::file::{self, Loaded, Loader, Page, Shell, Writer};
use super::ui::{self, Ask, item, popup, tip, tool, word};
use crate::i18n::tr;
use crate::motion::{self, Ease, Key, Motion, Prop, Track};
use crate::theme::Theme;
use crate::ui::text_input::{Submit, TextInput};

const MAX_BYTES: u64 = 2 << 20;
const LABEL: f32 = 116.;
const ROW: f32 = 28.;
/// Free space at both ends of a lane, so the outer keys can be grabbed whole.
const EDGE: f32 = 10.;
const CURVE: f32 = 124.;
/// Free space around the curve inside its box.
const INSET: f32 = 14.;

const CURVES: [(&str, Ease); 4] = [("Soft", motion::SOFT), ("Both ends", motion::BOTH), ("Slow start", motion::SLOW), ("Even", motion::EVEN)];
const FORMATS: [(&str, &str); 3] = [("css", "Website, CSS"), ("js", "Website, JavaScript"), ("swiftui", "App, SwiftUI")];

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Seek,
    /// A key being dragged: its track and place.
    Key(usize, usize),
    /// The first or second handle of the curve.
    Handle(bool),
}

pub struct MotionView {
    shell: Shell,
    focus: FocusHandle,
    motion: Motion,
    picked: Option<(usize, usize)>,
    act: Option<Act>,
    /// Where the playhead is, in ms, and since when it runs.
    at: f32,
    playing: Option<Instant>,
    undo: Vec<Motion>,
    lane: Rc<Cell<Bounds<Pixels>>>,
    curve: Rc<Cell<Bounds<Pixels>>>,
    value: Entity<TextInput>,
    time: Entity<TextInput>,
    /// The key the two fields show, so typing is not written over.
    shown: Option<(usize, usize, Key)>,
    menu: Option<&'static str>,
    said: Option<String>,
}

impl EventEmitter<Ask> for MotionView {}

impl Focusable for MotionView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for MotionView {
    type Value = Motion;
    fn shell(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn loader(&self) -> Loader<Motion> {
        let path = self.shell.path.clone();
        Box::new(move || {
            let (bytes, whole) = file::read_limited(&path, MAX_BYTES)?;
            if !whole {
                return Err(tr("This file is too large to open here"));
            }
            let stamp = file::stamp_of(&bytes);
            let (text, _) = file::decode(bytes)?;
            Ok(Loaded { value: Motion::read(&text)?, stamp, read_only: None })
        })
    }
    fn adopt(&mut self, m: Motion, cx: &mut Context<Self>) {
        let first = self.motion.tracks.is_empty();
        self.motion = m;
        self.act = None;
        self.shown = None;
        self.undo.clear();
        self.settle();
        if first {
            // Opens on the finished look, not on an empty start.
            self.at = self.motion.duration;
        }
        cx.emit(Ask::Touched(self.shell.path.clone()));
        cx.emit(Ask::Named(self.shell.path.clone(), self.motion.name.clone()));
    }
    fn busy(&self) -> bool {
        self.act.is_some()
    }
    fn heading(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *Theme::get(cx);
        Some(div().min_w_0().truncate().text_size(px(12.5)).text_color(t.text).child(self.motion.name.clone()).into_any_element())
    }
    fn writer(&self) -> Option<Writer> {
        let m = self.motion.clone();
        Some(Box::new(move || m.text().into_bytes()))
    }
}

fn ms(t: f32) -> String {
    if t >= 1_000. { format!("{:.2} s", t / 1_000.) } else { format!("{t:.0} ms") }
}

fn plain(v: f32) -> String {
    format!("{}", (v * 100.).round() / 100.)
}

/// How much one press of an arrow key changes a value.
fn step(p: Prop) -> f32 {
    match p {
        Prop::Scale | Prop::Opacity => 0.05,
        _ => 1.,
    }
}

impl MotionView {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            shell: Shell::new(path),
            focus: cx.focus_handle(),
            motion: Motion { name: String::new(), duration: 1_000., repeat: false, trigger: motion::Trigger::Load, tracks: vec![] },
            picked: None,
            act: None,
            at: 0.,
            playing: None,
            undo: vec![],
            lane: Rc::default(),
            curve: Rc::default(),
            value: cx.new(|cx| TextInput::new("Value", cx).translated()),
            time: cx.new(|cx| TextInput::new("Time", cx).translated()),
            shown: None,
            menu: None,
            said: None,
        };
        file::open(&mut this, cx);
        this
    }

    pub fn finish(&mut self, cx: &mut Context<Self>) {
        self.take_fields(cx);
    }

    pub fn typing(&self, window: &Window, cx: &gpui::App) -> bool {
        self.focus.is_focused(window) || self.in_field(window, cx)
    }

    fn in_field(&self, window: &Window, cx: &gpui::App) -> bool {
        [&self.value, &self.time].iter().any(|f| f.focus_handle(cx).is_focused(window))
    }

    /// Drops a pick or a playhead that no longer fits.
    fn settle(&mut self) {
        self.at = self.at.min(self.motion.duration);
        if self.picked.is_none_or(|p| self.key_at(p).is_none()) {
            self.picked = self.motion.tracks.first().map(|_| (0, 0));
        }
    }

    fn key_at(&self, (t, k): (usize, usize)) -> Option<Key> {
        self.motion.tracks.get(t)?.keys.get(k).copied()
    }

    fn mark(&mut self) {
        self.undo.push(self.motion.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.said = None;
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = self.undo.pop() {
            self.motion = m;
            self.shown = None;
            self.settle();
            file::edited(self, cx);
        }
    }

    /// Now, in ms, moving on while it plays.
    fn now(&mut self) -> f32 {
        if let Some(since) = self.playing {
            let gone = since.elapsed().as_secs_f32() * 1_000.;
            // The last ones of a group start late and need the time.
            let tail = self.motion.tracks.iter().map(|t| t.stagger * 2.).fold(0., f32::max);
            if self.motion.repeat {
                self.at = gone % self.motion.duration;
            } else if gone >= self.motion.duration + tail {
                self.playing = None;
                self.at = self.motion.duration + tail;
            } else {
                self.at = gone;
            }
        }
        self.at
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        if self.playing.take().is_none() && !self.motion.tracks.is_empty() {
            let from = if self.at >= self.motion.duration { 0. } else { self.at };
            self.playing = Instant::now().checked_sub(std::time::Duration::from_secs_f32(from / 1_000.));
            if from == 0. {
                cx.emit(Ask::Play(motion::page_script(&self.motion)));
            }
        }
        cx.notify();
    }

    fn seek(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.playing = None;
        self.at = self.time_at(at).clamp(0., self.motion.duration);
        cx.notify();
    }

    fn time_at(&self, at: Point<Pixels>) -> f32 {
        let b = self.lane.get();
        let wide = (f32::from(b.size.width) - EDGE * 2.).max(1.);
        (f32::from(at.x - b.origin.x) - EDGE) / wide * self.motion.duration
    }

    fn pick(&mut self, at: (usize, usize), cx: &mut Context<Self>) {
        self.take_fields(cx);
        self.picked = Some(at);
        cx.notify();
    }

    /// Moves a key in time. It never passes its neighbours.
    fn put(&mut self, (t, k): (usize, usize), to: f32) {
        let end = self.motion.duration;
        let Some(track) = self.motion.tracks.get_mut(t) else { return };
        let low = if k == 0 { 0. } else { track.keys[k - 1].t + 10. };
        let high = track.keys.get(k + 1).map_or(end, |n| n.t - 10.);
        if let Some(key) = track.keys.get_mut(k).filter(|_| low <= high) {
            key.t = to.clamp(low, high);
        }
    }

    /// Adds a key where the curve already is, so nothing jumps.
    fn add(&mut self, t: usize, at: f32, cx: &mut Context<Self>) {
        let at = (at.clamp(0., self.motion.duration) / 10.).round() * 10.;
        let at = at.min(self.motion.duration);
        let Some(track) = self.motion.tracks.get(t).filter(|_| self.shell.editable()) else { return };
        if track.keys.iter().any(|k| (k.t - at).abs() < 10.) {
            return;
        }
        let v = (motion::value(track, at) * 100.).round() / 100.;
        let i = track.keys.iter().position(|k| k.t > at).unwrap_or(track.keys.len());
        let ease = track.keys.get(i.saturating_sub(1)).map_or(motion::SOFT, |k| k.ease);
        self.take_fields(cx);
        self.mark();
        self.motion.tracks[t].keys.insert(i, Key { t: at, v, ease });
        self.shown = None;
        self.picked = Some((t, i));
        file::edited(self, cx);
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        let Some((t, k)) = self.picked.filter(|_| self.shell.editable()) else { return };
        // A track without keys means nothing, so its last one stays.
        if self.motion.tracks.get(t).is_none_or(|t| t.keys.len() < 2) {
            return;
        }
        self.mark();
        self.shown = None;
        self.motion.tracks[t].keys.remove(k);
        self.picked = Some((t, k.min(self.motion.tracks[t].keys.len() - 1)));
        file::edited(self, cx);
    }

    /// The key whose speed the curve box shows. The last key has none after
    /// it, so it shows the way that leads there.
    fn leg(&self) -> Option<(usize, usize)> {
        let (t, k) = self.picked?;
        let n = self.motion.tracks.get(t)?.keys.len();
        (n > 1).then(|| (t, k.min(n - 2)))
    }

    fn set_ease(&mut self, ease: Ease) {
        if let Some((t, k)) = self.leg() {
            self.motion.tracks[t].keys[k].ease = ease;
        }
    }

    /// Reads what was typed for the picked key.
    fn take_fields(&mut self, cx: &mut Context<Self>) {
        let Some((t, k, old)) = self.shown else { return };
        if self.key_at((t, k)) != Some(old) || !self.shell.editable() {
            return;
        }
        let read = |f: &Entity<TextInput>, was: f32| {
            let text = f.read(cx).text().trim().replace(',', ".");
            // Untouched text is a rounded number, not a new one.
            if text == plain(was) { was } else { text.parse::<f32>().ok().filter(|n| n.is_finite()).unwrap_or(was) }
        };
        let (v, at) = (self.motion.tracks[t].prop.fit(read(&self.value, old.v)), read(&self.time, old.t));
        self.shown = None;
        if v == old.v && at == old.t {
            return;
        }
        self.mark();
        self.motion.tracks[t].keys[k].v = v;
        if at != old.t {
            self.put((t, k), at);
        }
        file::edited(self, cx);
    }

    fn moved(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(act) = self.act else { return };
        if e.pressed_button.is_none() {
            return self.drop_it(cx);
        }
        match act {
            Act::Seek => self.seek(e.position, cx),
            Act::Key(t, k) => {
                let to = self.time_at(e.position);
                self.put((t, k), if e.modifiers.alt { to.round() } else { (to / 10.).round() * 10. });
                if let Some(key) = self.key_at((t, k)) {
                    self.at = key.t;
                }
            }
            Act::Handle(second) => {
                let b = self.curve.get();
                let side = (f32::from(b.size.width) - INSET * 2.).max(1.);
                let near = |v: f32| (v.clamp(0., 1.) * 100.).round() / 100.;
                let x = near((f32::from(e.position.x - b.origin.x) - INSET) / side);
                let y = near(1. - (f32::from(e.position.y - b.origin.y) - INSET) / side);
                if let Some(mut ease) = self.leg().and_then(|p| self.key_at(p)).map(|k| k.ease) {
                    let i = if second { 2 } else { 0 };
                    (ease[i], ease[i + 1]) = (x, y);
                    self.set_ease(ease);
                }
            }
        }
        cx.notify();
    }

    fn drop_it(&mut self, cx: &mut Context<Self>) {
        match self.act.take() {
            // Only a click: there is nothing to undo or save.
            Some(Act::Key(..) | Act::Handle(_)) if self.undo.last() == Some(&self.motion) => drop(self.undo.pop()),
            Some(Act::Key(..) | Act::Handle(_)) => file::edited(self, cx),
            Some(Act::Seek) => {}
            None => return,
        }
        cx.notify();
    }

    fn nudge(&mut self, time: f32, value: f32, cx: &mut Context<Self>) {
        let Some((t, k)) = self.picked.filter(|_| self.shell.editable()) else { return };
        let Some(key) = self.key_at((t, k)) else { return };
        self.mark();
        self.shown = None;
        if time != 0. {
            self.put((t, k), key.t + time);
        } else {
            let prop = self.motion.tracks[t].prop;
            self.motion.tracks[t].keys[k].v = prop.fit(((key.v + value * step(prop)) * 100.).round() / 100.);
        }
        file::edited(self, cx);
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The two fields sit inside this page and keep their own keys.
        if !self.focus.is_focused(window) {
            return;
        }
        let m = e.keystroke.modifiers;
        let far = if m.shift { 10. } else { 1. };
        match e.keystroke.key.as_str() {
            "z" if m.platform || m.control => self.undo(cx),
            _ if m.platform || m.control => return,
            "space" => self.play(cx),
            "left" => self.nudge(-10. * far, 0., cx),
            "right" => self.nudge(10. * far, 0., cx),
            "up" => self.nudge(0., far, cx),
            "down" => self.nudge(0., -far, cx),
            "backspace" | "delete" => self.remove(cx),
            "tab" => {
                let all: Vec<(usize, usize)> = self.motion.tracks.iter().enumerate().flat_map(|(t, r)| (0..r.keys.len()).map(move |k| (t, k))).collect();
                if all.is_empty() {
                    return;
                }
                let i = all.iter().position(|p| Some(*p) == self.picked).unwrap_or(0);
                let next = if m.shift { i + all.len() - 1 } else { i + 1 };
                self.pick(all[next % all.len()], cx);
            }
            "a" => {
                if let Some((t, _)) = self.picked {
                    self.playing = None;
                    self.add(t, self.at, cx);
                }
            }
            "escape" if self.menu.is_some() => self.menu = None,
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn export(&mut self, format: &str, cx: &mut Context<Self>) {
        self.take_fields(cx);
        self.menu = None;
        self.said = Some(match motion::export_to(&self.motion, &self.shell.path, format, None) {
            Ok(p) => crate::tf!("Saved {file}", file = p.file_name().unwrap_or_default().to_string_lossy()),
            Err(e) => e,
        });
        cx.notify();
    }

    fn tools(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.shell.state != file::State::Ready {
            return vec![];
        }
        let playing = self.playing.is_some();
        let (picture, hint) = if playing { ("pause", tr("Pause")) } else { ("play", tr("Play")) };
        vec![
            tool("mo-play", picture, false, cx).tooltip(tip(hint)).on_click(cx.listener(|this, _, _, cx| this.play(cx))).into_any_element(),
            tool("mo-loop", "retry", self.motion.repeat, cx)
                .tooltip(tip(tr("Repeat")))
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.shell.editable() {
                        this.mark();
                        this.motion.repeat = !this.motion.repeat;
                        this.playing = None;
                        this.settle();
                        file::edited(this, cx);
                    }
                }))
                .into_any_element(),
            div()
                .relative()
                .child(word("mo-export", tr("Export"), self.menu.is_some(), cx).on_click(cx.listener(|this, _, _, cx| {
                    this.menu = if this.menu.is_some() { None } else { Some("export") };
                    cx.notify();
                })))
                .when(self.menu.is_some(), |d| {
                    let items = FORMATS.into_iter().map(|(f, label)| item(f, tr(label), false, cx, move |this: &mut Self, _, cx| this.export(f, cx))).collect();
                    d.child(popup("mo-export-menu", items, |this: &mut Self| this.menu = None, cx))
                })
                .into_any_element(),
        ]
    }

    /// One soft tile per target, three when they follow each other.
    fn draw(&self, now: f32, area: Bounds<Pixels>, t: &Theme, window: &mut Window, cx: &mut gpui::App) {
        let targets = self.motion.targets();
        if targets.is_empty() {
            return;
        }
        let (w, h) = (f32::from(area.size.width), f32::from(area.size.height));
        let across = ((w / 190.).floor() as usize).clamp(1, targets.len());
        let down = targets.len().div_ceil(across);
        let (cw, ch) = (w / across as f32, h / down as f32);
        let chosen = self.picked.and_then(|(t, _)| self.motion.tracks.get(t)).map(|t| t.target.as_str());
        // Lengths on a page are much larger than this stage.
        let k = (cw / 420.).clamp(0.3, 1.);
        for (n, target) in targets.iter().enumerate() {
            let tracks: Vec<&Track> = self.motion.tracks.iter().filter(|t| t.target == *target).collect();
            let many = if tracks.iter().any(|t| t.stagger > 0.) { 3 } else { 1 };
            let tile = (cw * 0.44).min(ch * 0.62).clamp(18., 150.);
            let (tw, th) = if many > 1 { (tile * 0.56, tile * 0.56) } else { (tile, tile * 0.68) };
            let mid = area.origin + point(px(cw * ((n % across) as f32 + 0.5)), px(ch * ((n / across) as f32 + 0.5)));
            let base = if targets.len() == 1 || chosen == Some(target) { t.info } else { t.faint };
            for i in 0..many {
                let get = |p: Prop| tracks.iter().find(|t| t.prop == p).map(|t| (motion::value(t, if self.motion.repeat { now } else { now - i as f32 * t.stagger }), t.percent));
                let v = |p: Prop| get(p).map_or(p.rest(), |v| v.0);
                let far = |p: Prop, side: f32| get(p).map_or(0., |(v, percent)| if percent { v / 100. * side } else { v * k });
                let (dx, dy) = (far(Prop::X, tw), far(Prop::Y, th));
                let (sin, cos) = v(Prop::Rotate).to_radians().sin_cos();
                let (scale, blur, clip) = (v(Prop::Scale), v(Prop::Blur) * k, v(Prop::Clip));
                let cut = -tw / 2. + tw * clip / 100.;
                let home = mid + point(px((i as f32 - (many - 1) as f32 / 2.) * (tw + 8.)), px(0.));
                let see = v(Prop::Opacity);
                let mut shape = |grow: f32, alpha: f32| {
                    if alpha <= 0.004 || scale <= 0.001 || clip <= 0.1 {
                        return;
                    }
                    let mut b = PathBuilder::fill();
                    for (n, (x, y)) in round_rect(tw + grow, th + grow, 14_f32.min(th / 3.) + grow / 2.).into_iter().enumerate() {
                        let (x, y) = (if clip >= 100. { x } else { x.min(cut) } * scale, y * scale);
                        let q = home + point(px(x * cos - y * sin + dx), px(x * sin + y * cos + dy));
                        if n == 0 { b.move_to(q) } else { b.line_to(q) }
                    }
                    b.close();
                    if let Ok(path) = b.build() {
                        window.paint_path(path, Hsla { a: base.a * alpha, ..base });
                    }
                };
                if blur < 0.5 {
                    shape(0., see);
                } else {
                    // Thin layers of growing size stand in for a real blur.
                    (0..6).for_each(|n| shape(blur * (n as f32 / 2.5 - 1.) * 2., see * 0.24));
                }
                if let Some((n, _)) = get(Prop::Count) {
                    let s: gpui::SharedString = format!("{n:.0}").into();
                    let run = TextRun { len: s.len(), font: gpui::font("Geist"), color: t.canvas, background_color: None, underline: None, strikethrough: None };
                    let line = window.text_system().shape_line(s, px(22.), &[run], None);
                    let _ = line.paint(home - point(line.width / 2., px(14.)), px(28.), TextAlign::Left, None, window, cx);
                }
            }
        }
    }

    fn timeline(&self, now: f32, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let lane = self.lane.clone();
        let total = self.motion.duration;
        let now = now.min(total);
        let several = self.motion.targets().len() > 1;
        // Lanes have the same free edge at both ends as `time_at` counts with.
        let place = move |at: f32| relative((at / total).clamp(0., 1.));
        let marks = (0..=2).map(|i| {
            let at = total * i as f32 / 2.;
            // The outer ones lean inwards so they are never cut.
            let shift = [-EDGE, -26., -52.][i];
            div().absolute().left(place(at)).top(px(4.)).ml(px(shift)).w(px(52.)).map(|d| match i { 0 => d.text_left(), 1 => d.text_center(), _ => d.text_right() }).text_size(px(11.)).text_color(t.faint).child(ms(at))
        });
        let head = div()
            .h(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .child(div().w(px(LABEL)).flex_none().pl(px(12.)).text_size(px(11.5)).text_color(t.muted).child(ms(now)))
            .child(
                div()
                    .id("mo-ruler")
                    .relative()
                    .flex_1()
                    .h_full()
                    .cursor(CursorStyle::ResizeLeftRight)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        this.act = Some(Act::Seek);
                        this.seek(e.position, cx);
                    }))
                    .child(canvas(move |b, _, _| lane.set(b), |_, _, _, _| {}).absolute().size_full())
                    .child(div().absolute().inset_0().mx(px(EDGE)).children(marks)),
            );
        let mut rows: Vec<AnyElement> = vec![];
        for (n, track) in self.motion.tracks.iter().enumerate() {
            let on = self.picked.is_some_and(|p| p.0 == n);
            let (first, last) = (track.keys.first().map_or(0., |k| k.t), track.keys.last().map_or(0., |k| k.t));
            let mut line = div()
                .absolute()
                .inset_0()
                .mx(px(EDGE))
                .child(div().absolute().top(px(ROW / 2. - 2.)).left_0().right_0().h(px(4.)).rounded_full().bg(t.hover))
                .child(div().absolute().top(px(ROW / 2. - 2.)).left(place(first)).w(place(last - first)).h(px(4.)).rounded_full().bg(t.selected));
            for (k, key) in track.keys.iter().enumerate() {
                let mine = self.picked == Some((n, k));
                line = line.child(
                    div()
                        .id(gpui::SharedString::from(format!("mo-key-{n}-{k}")))
                        .absolute()
                        .left(place(key.t))
                        .ml(px(-10.))
                        .top(px(ROW / 2. - 10.))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::ResizeLeftRight)
                        .child(div().size(px(if mine { 12. } else { 9. })).rounded_full().bg(if mine { t.info } else { t.muted }))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus, cx);
                            this.playing = None;
                            this.pick((n, k), cx);
                            if let Some(key) = this.key_at((n, k)) {
                                this.at = key.t;
                            }
                            if this.shell.editable() {
                                this.mark();
                                this.act = Some(Act::Key(n, k));
                            }
                        })),
                );
            }
            rows.push(
                div()
                    .id(("mo-row", n))
                    .h(px(ROW))
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w(px(LABEL))
                            .flex_none()
                            .pl(px(12.))
                            .pr(px(6.))
                            .flex()
                            .gap(px(5.))
                            .text_size(px(12.))
                            .child(div().flex_none().text_color(if on { t.text } else { t.soft }).child(track.prop.name()))
                            .when(several, |d| d.child(div().min_w_0().truncate().text_color(t.muted).child(track.target.clone()))),
                    )
                    .child(
                        div()
                            .id(("mo-lane", n))
                            .relative()
                            .flex_1()
                            .h_full()
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                window.focus(&this.focus, cx);
                                if e.click_count == 2 {
                                    this.playing = None;
                                    let at = this.time_at(e.position);
                                    return this.add(n, at, cx);
                                }
                                this.act = Some(Act::Seek);
                                this.seek(e.position, cx);
                            }))
                            .child(line),
                    )
                    .into_any_element(),
            );
        }
        div()
            .relative()
            .flex_none()
            .max_h(relative(0.42))
            .flex()
            .flex_col()
            .child(head)
            .child(div().id("mo-rows").flex_1().min_h_0().overflow_y_scroll().children(rows))
            .child(div().absolute().top(px(20.)).bottom_0().left(px(LABEL + EDGE)).right(px(EDGE)).child(div().absolute().top_0().bottom_0().left(place(now)).ml(px(-0.5)).w(px(1.)).bg(t.text)))
            .into_any_element()
    }

    /// The speed between two keys, with its two handles.
    fn curve_box(&self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let theme = *t;
        let base = div().relative().flex_none().size(px(CURVE)).rounded(px(14.)).bg(t.code_bg);
        let Some(ease) = self.leg().and_then(|p| self.key_at(p)).map(|k| k.ease) else {
            return base.p(px(12.)).flex().items_center().text_size(px(12.)).text_color(t.muted).child(tr("Add a second key to shape the speed")).into_any_element();
        };
        let area = self.curve.clone();
        let side = CURVE - INSET * 2.;
        let to = move |x: f32, y: f32| (INSET + x * side, INSET + (1. - y) * side);
        let handles: Vec<AnyElement> = [false, true]
            .into_iter()
            .map(|second| {
                let i = if second { 2 } else { 0 };
                let (x, y) = to(ease[i], ease[i + 1].clamp(0., 1.));
                div()
                    .id(("mo-handle", i))
                    .absolute()
                    .left(px(x - 11.))
                    .top(px(y - 11.))
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::OpenHand)
                    .child(div().size(px(11.)).rounded_full().bg(theme.info))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus, cx);
                        this.take_fields(cx);
                        if this.shell.editable() {
                            this.mark();
                            this.act = Some(Act::Handle(second));
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        base.child(
            canvas(
                move |b, _, _| area.set(b),
                move |b, _, window, _| {
                    let at = |x: f32, y: f32| {
                        let (x, y) = to(x, y);
                        b.origin + point(px(x), px(y))
                    };
                    let mut line = |pts: Vec<Point<Pixels>>, wide: f32, c: Hsla| {
                        let mut p = PathBuilder::stroke(px(wide));
                        for (i, q) in pts.iter().enumerate() {
                            if i == 0 { p.move_to(*q) } else { p.line_to(*q) }
                        }
                        if let Ok(p) = p.build() {
                            window.paint_path(p, c);
                        }
                    };
                    line(vec![at(0., 0.), at(ease[0], ease[1])], 1.5, theme.faint);
                    line(vec![at(1., 1.), at(ease[2], ease[3])], 1.5, theme.faint);
                    line((0..=48).map(|i| i as f32 / 48.).map(|x| at(x, motion::curve(ease, x))).collect(), 2.5, theme.text);
                    for q in [at(0., 0.), at(1., 1.)] {
                        window.paint_quad(fill(Bounds::new(q - point(px(3.), px(3.)), size(px(6.), px(6.))), theme.text).corner_radii(px(3.)));
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .children(handles)
        .into_any_element()
    }

    fn details(&mut self, window: &mut Window, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some((n, k)) = self.picked else { return div().into_any_element() };
        let Some(key) = self.key_at((n, k)) else { return div().into_any_element() };
        if self.shown != Some((n, k, key)) && !self.in_field(window, cx) {
            self.shown = Some((n, k, key));
            self.value.update(cx, |f, cx| f.set_text(plain(key.v), cx));
            self.time.update(cx, |f, cx| f.set_text(plain(key.t), cx));
        }
        let track = &self.motion.tracks[n];
        let unit = match track.prop {
            Prop::Rotate => "°",
            Prop::Clip | Prop::Count => "%",
            Prop::Scale | Prop::Opacity => "",
            _ if track.percent => "%",
            _ => "px",
        };
        let more = track.keys.len() > 1;
        let ease = self.leg().and_then(|p| self.key_at(p)).map(|k| k.ease);
        let field = |label: String, input: &Entity<TextInput>, unit: &'static str| {
            div()
                .flex_1()
                .min_w(px(104.))
                .h(px(36.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(10.))
                .bg(t.field)
                .text_size(px(12.5))
                .child(div().flex_none().text_color(t.muted).child(label))
                .child(div().flex_1().min_w_0().child(input.clone()))
                .child(div().flex_none().text_color(t.faint).child(unit))
        };
        let speeds: Vec<AnyElement> = ease
            .into_iter()
            .flat_map(|now| CURVES.map(|c| (now, c)))
            .map(|(now, (label, e))| {
                word(label, tr(label), now == e, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.take_fields(cx);
                        if this.shell.editable() {
                            this.mark();
                            this.set_ease(e);
                            file::edited(this, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .flex_none()
            .px(px(12.))
            .pt(px(8.))
            .pb(px(12.))
            .flex()
            .gap(px(12.))
            .child(self.curve_box(t, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("mo-fields")
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .capture_action(cx.listener(|this, _: &Submit, window, cx| {
                                cx.stop_propagation();
                                this.take_fields(cx);
                                window.focus(&this.focus, cx);
                                cx.notify();
                            }))
                            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                                if e.keystroke.key == "escape" {
                                    this.shown = None;
                                    window.focus(&this.focus, cx);
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            }))
                            .child(field(tr("Value"), &self.value, unit))
                            .child(field(tr("Time"), &self.time, "ms")),
                    )
                    .child(div().flex().flex_wrap().gap(px(2.)).children(speeds))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(2.))
                            .child(word("mo-add", tr("Add key"), false, cx).tooltip(tip(tr("Adds a key at the line that shows the time"))).on_click(cx.listener(|this, _, _, cx| {
                                if let Some((t, _)) = this.picked {
                                    this.playing = None;
                                    this.add(t, this.at, cx);
                                }
                            })))
                            .when(more, |d| d.child(word("mo-del", tr("Remove key"), false, cx).on_click(cx.listener(|this, _, _, cx| this.remove(cx)))))
                            .when(!self.undo.is_empty(), |d| d.child(word("mo-undo", tr("Undo"), false, cx).on_click(cx.listener(|this, _, _, cx| this.undo(cx))))),
                    ),
            )
            .into_any_element()
    }
}

/// The outline of a rounded rectangle around the middle.
fn round_rect(w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    let (w, h) = (w.max(0.) / 2., h.max(0.) / 2.);
    let r = r.max(0.).min(w).min(h);
    [(w - r, h - r, 0.), (r - w, h - r, 90.), (r - w, r - h, 180.), (w - r, r - h, 270.)]
        .into_iter()
        .flat_map(|(x, y, from): (f32, f32, f32)| {
            (0..=8).map(move |i| {
                let a = (from + i as f32 * 11.25).to_radians();
                (x + a.cos() * r, y + a.sin() * r)
            })
        })
        .collect()
}

/// The motion's own name, for tabs and menus.
pub fn title_of(path: &Path) -> Option<String> {
    if !motion::is_motion(path) {
        return None;
    }
    let (bytes, whole) = file::read_limited(path, MAX_BYTES).ok()?;
    whole.then(|| Motion::read(&String::from_utf8_lossy(&bytes)).ok()).flatten().map(|m| m.name)
}

impl gpui::Render for MotionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let now = self.now();
        if self.playing.is_some() {
            window.request_animation_frame();
        }
        // Leaving a field keeps what was typed in it.
        if let Some((n, k, key)) = self.shown
            && self.key_at((n, k)) == Some(key)
            && !self.in_field(window, cx)
            && (self.value.read(cx).text() != plain(key.v) || self.time.read(cx).text() != plain(key.t))
        {
            self.take_fields(cx);
        }
        let tools = self.tools(cx);
        let entity = cx.entity();
        let empty = self.motion.tracks.is_empty();
        let mut stage = div()
            .id("mo-stage")
            .relative()
            .flex_1()
            .min_h(px(90.))
            .mx(px(12.))
            .mb(px(6.))
            .rounded(px(14.))
            .overflow_hidden()
            .bg(t.code_bg)
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.play(cx);
            }))
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, cx| {
                        let t = *Theme::get(cx);
                        entity.update(cx, |v, cx| v.draw(now, b, &t, window, cx));
                    },
                )
                .absolute()
                .size_full(),
            );
        if empty {
            stage = stage.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(4.))
                    .px(px(28.))
                    .text_center()
                    .child(div().text_size(px(13.)).text_color(t.text).child(tr("Nothing moves yet")))
                    .child(div().text_size(px(12.)).text_color(t.muted).child(tr("Ask Vouy to animate something in this file"))),
            );
        }
        if let Some(s) = self.said.clone() {
            stage = stage.child(div().absolute().bottom(px(8.)).left_0().right_0().flex().justify_center().child(div().max_w(relative(0.9)).px(px(10.)).py(px(5.)).rounded(px(9.)).bg(t.menu).text_size(px(12.)).text_color(t.text).child(s)));
        }
        let mut body = div()
            .id("motion")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.drop_it(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.drop_it(cx)))
            .child(stage);
        if !empty {
            let details = self.details(window, &t, cx);
            body = body.child(self.timeline(now, &t, cx)).child(details);
        }
        ui::frame(self, tools, body.into_any_element(), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_is_as_large_as_asked() {
        let pts = round_rect(80., 40., 10.);
        let far = |f: fn(&(f32, f32)) -> f32| pts.iter().map(f).fold(f32::MIN, f32::max);
        assert!((far(|p| p.0) - 40.).abs() < 0.01 && (far(|p| p.1) - 20.).abs() < 0.01);
        assert!((far(|p| -p.0) - 40.).abs() < 0.01 && (far(|p| -p.1) - 20.).abs() < 0.01);
        assert!(round_rect(-4., 10., 9.).iter().all(|p| p.0 == 0.));
    }
}
