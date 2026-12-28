//! What Colour shows over the picture: the clip as it was before, whole or up to a line that can be dragged, a kept
//! frame beside that line, a look before it is applied, and the pipette.
//!
//! The picture asks for [`over_picture`] and draws it exactly over itself. Until it has done so once, [`is_ready`] is
//! false and what needs it is off.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    AnyView, App, AppContext, Bounds, ContentMask, Context, CursorStyle, ElementId, Entity, Global, IntoElement, Pixels, Render, RenderImage,
    SharedString, Window, canvas, div, fill, point, prelude::*, px, relative, size,
};
use vv_core::model::Clip;
use vv_core::{Command, Id, Project};
use vv_engine::render::Options;

use super::{grade, stills};
use crate::state::{app, transport};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::ui::{
    ARROWS, Arrow, ArrowBack, Phase, Track, control_context, drop_picture, h, key_focus, outline, paint_picture, pointer_area, to_image,
};

static ASKED: AtomicBool = AtomicBool::new(false);

/// True once the monitor draws what this file has to show.
pub fn is_ready() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// How much of the picture shows the other one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    /// All of it: "Before".
    Whole,
    /// The part left of the line: "Split".
    Left,
}

/// What stands left of the line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum With {
    /// The same frame without what the open tool does to the clip.
    #[default]
    Before,
    Still(u64),
}

/// Gets the place in the picture, 0 to 1 in both directions, where the pointer went down and where it is now.
type OnPick = Rc<dyn Fn([f32; 2], [f32; 2], Phase, &mut Window, &mut App)>;

/// What a rendered picture was made from. Another key means that it is out of date.
#[derive(Clone, PartialEq)]
struct Key {
    with: Option<With>,
    look: Option<String>,
    project: Option<grade::Same<Project>>,
    clips: Vec<Id>,
    frame: i64,
    scale: u32,
}

pub struct Compare {
    on: Option<Shows>,
    /// The tool it was switched on in.
    tool: Option<SharedString>,
    with: With,
    at: f32,
    /// Where the line was when a drag began.
    held: Option<f32>,
    /// The width of the picture on screen.
    width: f32,
    look: Option<(String, Vec<Command>)>,
    image: Option<Arc<RenderImage>>,
    shown: Option<Key>,
    busy: bool,
    pick: Option<OnPick>,
}

struct Shared(Entity<Compare>);

impl Global for Shared {}

/// The one comparison of the window.
pub fn compare(cx: &mut App) -> Entity<Compare> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let e = cx.new(Compare::new);
    cx.set_global(Shared(e.clone()));
    e
}

fn read<T>(cx: &App, f: impl FnOnce(&Compare) -> T) -> Option<T> {
    cx.try_global::<Shared>().map(|s| f(s.0.read(cx)))
}

/// True while a line parts the picture.
pub fn is_split(cx: &App) -> bool {
    read(cx, |c| c.on == Some(Shows::Left)).unwrap_or(false)
}

/// True while the whole picture is the one of before.
pub fn is_before(cx: &App) -> bool {
    read(cx, |c| c.on == Some(Shows::Whole)).unwrap_or(false)
}

/// The still that is compared now.
pub fn still_on(cx: &App) -> Option<u64> {
    read(cx, |c| if let (Some(_), With::Still(id)) = (c.on, c.with) { Some(id) } else { None }).flatten()
}

pub fn is_picking(cx: &App) -> bool {
    read(cx, |c| c.pick.is_some()).unwrap_or(false)
}

/// The view the monitor lays over the picture.
pub fn over_picture(cx: &mut App) -> AnyView {
    if !ASKED.swap(true, Ordering::Relaxed) {
        // The panels were drawn without the buttons that need this.
        cx.defer(|cx| cx.refresh_windows());
    }
    compare(cx).into()
}

impl Compare {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&transport(cx), |c: &mut Self, _, cx| c.refresh(cx)).detach();
        cx.observe(&app(cx), |c: &mut Self, s, cx| {
            // It belongs to the tool it was switched on in. The others have no button to end it.
            if c.on.is_some() && s.read(cx).frame.tool != c.tool {
                return c.stop(cx);
            }
            c.refresh(cx)
        })
        .detach();
        Self { on: None, tool: None, with: With::Before, at: 0.5, held: None, width: 1., look: None, image: None, shown: None, busy: false, pick: None }
    }

    /// Parts the picture with this at the left of the line. The same choice again ends it.
    pub fn toggle(&mut self, with: With, cx: &mut Context<Self>) {
        self.turn(Shows::Left, with, cx);
    }

    /// Shows the whole picture as it was before, or ends that.
    pub fn toggle_before(&mut self, cx: &mut Context<Self>) {
        self.turn(Shows::Whole, With::Before, cx);
    }

    fn turn(&mut self, shows: Shows, with: With, cx: &mut Context<Self>) {
        self.on = (self.on != Some(shows) || self.with != with).then_some(shows);
        self.tool = app(cx).read(cx).frame.tool.clone();
        self.with = with;
        self.refresh(cx);
        cx.notify();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.on = None;
        self.refresh(cx);
        cx.notify();
    }

    /// Shows the whole picture with these changes, without making them. `None` ends that.
    pub fn preview(&mut self, look: Option<(String, Vec<Command>)>, cx: &mut Context<Self>) {
        if self.look.as_ref().map(|l| &l.0) != look.as_ref().map(|l| &l.0) {
            self.look = look;
            self.refresh(cx);
            cx.notify();
        }
    }

    fn move_line(&mut self, to: f32, cx: &mut Context<Self>) {
        self.at = to.clamp(0., 1.);
        cx.notify();
    }

    /// Hands the next press on the picture to `f`.
    pub fn pick(&mut self, f: Option<OnPick>, cx: &mut Context<Self>) {
        self.pick = f;
        cx.notify();
    }

    fn wanted(&self, cx: &App) -> Option<Key> {
        if self.look.is_none() && self.on.is_none() {
            return None;
        }
        let (s, t) = (app(cx), transport(cx));
        let (s, t) = (s.read(cx), t.read(cx));
        let still = self.look.is_none() && matches!(self.with, With::Still(_));
        Some(Key {
            with: self.look.is_none().then_some(self.with),
            look: self.look.as_ref().map(|l| l.0.clone()),
            project: (!still).then(|| grade::Same(s.project.clone())),
            clips: if still { vec![] } else { grade::targets(s).iter().map(|c| c.id).collect() },
            frame: if still { 0 } else { t.frame },
            scale: if still { 0 } else { (t.scale * 1000.) as u32 },
        })
    }

    /// Renders what is missing, one picture at a time. Of the wishes that come meanwhile only the last one counts.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(key) = self.wanted(cx) else {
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
        let state = app(cx);
        let s = state.read(cx);
        let (session, project, sequence) = (s.session.clone(), s.project.clone(), s.project.active_sequence);
        // In the tool Effects it is the clip without its effects, everywhere else without its colour (6.0).
        let off: fn(&Clip) -> Vec<Id> = if self.tool.as_deref() == Some("effects") { all_effects } else { colour_effects };
        let changes = self.look.as_ref().map(|l| l.1.clone());
        let still = match self.with {
            With::Still(id) if changes.is_none() => Some(stills::file(&session, id)),
            _ => None,
        };
        let options = Options { scale: (key.scale as f32 / 1000.).clamp(0.05, 1.), draft: true, transparent: false, sdr_preview: true };
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let (frame, ids) = (key.frame, key.clips.clone());
            let image = cx
                .background_executor()
                .spawn(async move {
                    if let Some(path) = still {
                        return vv_engine::media_io::read_image(&path, None, Default::default()).ok().and_then(|f| to_image(&f));
                    }
                    let project = match changes {
                        Some(list) => {
                            let mut p = (*project).clone();
                            for c in &list {
                                vv_core::ops::apply(&mut p, c).ok()?;
                            }
                            p
                        }
                        None => grade::without(&project, &ids, off),
                    };
                    to_image(&session.render_project(&project, sequence, frame, options))
                })
                .await;
            this.update(cx, |c, cx| {
                c.busy = false;
                // A preview that has ended meanwhile must not flash up.
                let stale = c.wanted(cx).is_none_or(|w| (w.with, &w.look) != (key.with, &key.look));
                if stale {
                    if let Some(i) = image {
                        drop_picture(i, cx);
                    }
                } else {
                    if let Some(old) = std::mem::replace(&mut c.image, image) {
                        drop_picture(old, cx);
                    }
                    c.shown = Some(key);
                }
                c.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// True when the picture that is ready belongs to what should be shown.
    fn is_current(&self) -> bool {
        self.shown.as_ref().is_some_and(|k| k.look.as_ref() == self.look.as_ref().map(|l| &l.0) && (k.look.is_some() || k.with == Some(self.with)))
    }
}

/// The part of the picture left of the line.
fn left_of(b: Bounds<Pixels>, at: f32) -> Bounds<Pixels> {
    Bounds::new(b.origin, size(b.size.width * at.clamp(0., 1.), b.size.height))
}

fn colour_effects(c: &Clip) -> Vec<Id> {
    grade::parts(c).into_iter().map(|e| e.id).collect()
}

fn all_effects(c: &Clip) -> Vec<Id> {
    c.effects.iter().map(|e| e.id).collect()
}

/// A name on the picture (4.17).
fn tag(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.body.on(h()).h(s.h_note).px(px(8.)).max_w(px(180.)).rounded(R_CLIP).bg(t.scrim).text_color(t.on_scrim).child(div().truncate().child(text.into()))
}

/// How far one press of an arrow moves the line.
const STEP: f32 = 0.01;

impl Render for Compare {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().absolute().inset_0();
        let me = cx.entity();
        let image = self.image.clone().filter(|_| self.is_current());
        let root = match (&self.look, image) {
            (Some(_), Some(image)) => {
                root.child(canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&image, b, true, px(0.), window)).absolute().size_full())
            }
            (None, Some(image)) if self.on == Some(Shows::Whole) => {
                root.child(canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&image, b, true, px(0.), window)).absolute().size_full())
            }
            (None, Some(image)) if self.on.is_some() => {
                let at = self.at;
                let name: SharedString = match self.with {
                    With::Before => "Before".into(),
                    With::Still(id) => stills::name(id, cx).unwrap_or_else(|| "Kept frame".into()),
                };
                let slide = me.clone();
                let (focus, by_key) = key_focus(&ElementId::from("split-line"), window, cx);
                let hold = focus.clone();
                let grip = h()
                    .absolute()
                    .top(relative(0.5))
                    .left(px(0.))
                    .mt(px(-18.))
                    .w(px(18.))
                    .h(px(36.))
                    .justify_center()
                    .rounded(R_CLIP)
                    .border_1()
                    .border_color(gpui::black().opacity(0.6))
                    .bg(gpui::white())
                    .gap(px(3.))
                    .children((0..2).map(|_| div().w(px(1.5)).h(px(12.)).bg(gpui::black())))
                    .when(by_key, |d| d.child(outline(R_CLIP, window, cx)));
                let line = div()
                    .relative()
                    .h_full()
                    .w(px(18.))
                    .ml(px(-9.))
                    .key_context(format!("{} {ARROWS}", control_context()).as_str())
                    .track_focus(&focus)
                    .on_action(cx.listener(|c, by: &Arrow, _, cx| c.move_line(c.at + by.x as f32 * STEP, cx)))
                    .on_action(cx.listener(|c, _: &ArrowBack, _, cx| c.move_line(0.5, cx)))
                    .child(grip)
                    .child(pointer_area("wipe", CursorStyle::ResizeLeftRight, move |track, window, cx| {
                        slide.update(cx, |c, cx| match track {
                            Track::Down(p) if p.clicks == 2 => c.move_line(0.5, cx),
                            Track::Down(_) => {
                                window.focus(&hold, cx);
                                c.held = Some(c.at)
                            }
                            // The area moves with the line, so the way since the press counts and not the place in it.
                            Track::Move(p) => {
                                if let Some(from) = c.held {
                                    c.move_line(from + f32::from(p.pos.x - p.start.x) / c.width.max(1.), cx);
                                }
                            }
                            Track::Up(_) => c.held = None,
                            Track::Cancel => {
                                if let Some(from) = c.held.take() {
                                    c.move_line(from, cx);
                                }
                            }
                        });
                        window.refresh();
                    }));
                let low = Sizes::get(cx).pad_picture + px(4.);
                root.child(
                    canvas(
                        |_, _, _| {},
                        move |b, _, window, _| {
                            window.with_content_mask(Some(ContentMask { bounds: left_of(b, at) }), |window| paint_picture(&image, b, true, px(0.), window));
                            let x = b.left() + b.size.width * at;
                            window.paint_quad(fill(Bounds::new(point(x - px(2.), b.top()), size(px(4.), b.size.height)), gpui::black().opacity(0.35)));
                            window.paint_quad(fill(Bounds::new(point(x - px(1.), b.top()), size(px(2.), b.size.height)), gpui::white()));
                        },
                    )
                    .absolute()
                    .size_full(),
                )
                // Each name stands at the left of its own half, and goes when the line leaves it no room.
                .children((at > 0.12).then(|| div().absolute().bottom(low).left(px(12.)).child(tag(name, cx))))
                .children((at < 0.9).then(|| div().absolute().bottom(low).left(relative(at)).child(div().pl(px(14.)).child(tag("Now", cx)))))
                .child(div().absolute().top_0().bottom_0().left(relative(at)).child(line))
            }
            _ => root,
        };
        let sized = me.clone();
        root.child(canvas(move |b, _, cx| sized.update(cx, |c, _| c.width = b.size.width.into()), |_, _, _, _| {}).absolute().size_full()).when_some(
            self.pick.clone(),
            |d, pick| {
                d.child(pointer_area("pick", CursorStyle::Crosshair, move |track, window, cx| {
                    let part = |p: gpui::Point<Pixels>, b: Bounds<Pixels>| {
                        [((p.x - b.left()) / b.size.width).clamp(0., 1.), ((p.y - b.top()) / b.size.height).clamp(0., 1.)]
                    };
                    match track {
                        Track::Down(p) => pick(part(p.start, p.bounds), part(p.pos, p.bounds), Phase::Live, window, cx),
                        Track::Move(p) => pick(part(p.start, p.bounds), part(p.pos, p.bounds), Phase::Live, window, cx),
                        Track::Up(p) => pick(part(p.start, p.bounds), part(p.pos, p.bounds), Phase::Done, window, cx),
                        Track::Cancel => pick([0.; 2], [0.; 2], Phase::Cancel, window, cx),
                    }
                }))
            },
        )
    }
}
