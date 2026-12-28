//! The picture at the playhead, on black, with the time row under it (`docs/design.md`, 3.7), and what a person does on
//! the picture: pick a clip, move it, size it, turn it, cut it off, and drop things on it.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, AnyView, App, Bounds, Context, DispatchPhase, Div, Entity, ExternalPaths, Global, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, ScrollEvent, SharedString, Task, WeakEntity, Window, canvas, div, prelude::*, px,
};
use vv_core::model::{Project, TrackKind};
use vv_core::registry::TRANSFORM;
use vv_core::Id;
use vv_engine::render::ClipBox;

use crate::dropper::Dropper;
use crate::edits::{Place as Put, add_effects};
use crate::grips::{self, Grip, Pull, Shape, Taken};
use crate::inset::Inset;
use crate::registry::{self, PanelDef, Registry};
use crate::stage::{self, Layer, Stage};
use crate::state::{AppEvent, Dragged, NewPicture, Pick, Tool, Workspace, app, transport};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::time_row::Typing;
use crate::two::Two;
use crate::ui::{Item, Phase, Picture, Place, Tone, Track, command_item, h, item, open_menu, submenu, toast, v};
use crate::{commands, layout, lines, window};

pub fn register(r: &mut Registry) {
    crate::asks::monitor::answer(crate::asks::monitor::Answers { type_timecode, zoom_to });
    r.command(
        commands::command("picture.cut_off", "Cut off the edges by hand", "Clip", "crop", |_, cx| {
            let on = !cuts(cx);
            cx.set_global(Cutting(on));
        })
        .in_film()
        .checked(cuts),
    );
    r.panel(PanelDef { id: "monitor", name: "Preview", icon: "movie", min: (380., 260.), bare: true, make: |window, cx| cx.new(|cx| Monitor::new(window, cx)).into() });
}

struct Current(WeakEntity<Monitor>);

impl Global for Current {}

pub(crate) fn with(cx: &mut App, f: impl FnOnce(&mut Monitor, &mut Context<Monitor>)) {
    if let Some(m) = cx.try_global::<Current>().and_then(|c| c.0.upgrade()) {
        m.update(cx, f);
    }
}

/// The grips of the sides cut the clip off without Alt. It stands apart from the view, because a menu that the view
/// opens asks for it.
struct Cutting(bool);

impl Global for Cutting {}

fn cuts(cx: &App) -> bool {
    cx.try_global::<Cutting>().is_some_and(|c| c.0)
}

/// Turns the timecode into a field, so that a place can be typed.
pub fn type_timecode(cx: &mut App) {
    with(cx, |m, cx| {
        m.wants_typing = true;
        cx.notify();
    });
}

/// Shows the picture at a zoom, 1 being one screen pixel for each pixel of the sequence. `None` fits it in its room.
pub fn zoom_to(cx: &mut App, zoom: Option<f32>) {
    with(cx, |m, cx| {
        (m.zoom, m.pan) = (zoom, (0., 0.));
        cx.notify();
    });
}

/// Words on the picture.
pub(crate) fn label(text: impl Into<SharedString>, cx: &App) -> Div {
    let (t, z) = (Theme::get(cx), Sizes::get(cx));
    z.body.on(h()).h(z.h_note).px(px(8.)).rounded(R_CLIP).bg(t.scrim).text_color(t.on_scrim).whitespace_nowrap().child(text.into())
}

/// Where the picture lies in its room. It fits as large as it can and stands on the lower edge, where the time row is;
/// in the full screen it is in the middle. A zoom and a shift count from there.
pub(crate) fn placed(picture: (f32, f32), room: (f32, f32), stands: bool, zoom: Option<f32>, pan: (f32, f32)) -> Stage {
    let fit = (room.0 / picture.0).min(room.1 / picture.1).max(0.01);
    let middle = if stands { room.1 - picture.1 * fit / 2. } else { room.1 / 2. };
    let pan = if zoom.is_some() { pan } else { (0., 0.) };
    Stage { center: (room.0 / 2. + pan.0, middle + pan.1), scale: zoom.unwrap_or(fit), width: picture.0, height: picture.1 }
}

/// The words for another speed than the normal one, while the film plays.
fn speed_words(speed: f64) -> Option<String> {
    let times = (speed.abs() * 100.).round() / 100.;
    match (speed < 0., (times - 1.).abs() < 0.01) {
        (false, true) => None,
        (false, false) => Some(format!("{times} \u{d7}")),
        (true, true) => Some("Backwards".into()),
        (true, false) => Some(format!("Backwards, {times} \u{d7}")),
    }
}

/// How long no new picture came before one that looks the same is taken.
const RESTS: Duration = Duration::from_millis(250);

/// What a picture is made of: the film, and what lies at the frame.
struct Made {
    film: Arc<Project>,
    frame: i64,
    parts: Vec<(Id, bool, usize)>,
}

impl Made {
    fn of(p: &Arc<Project>, frame: i64) -> Self {
        let s = p.active();
        let seen = s.tracks.iter().filter(|t| t.kind != TrackKind::Audio);
        // A transition at the frame is made of the clip before it too.
        let parts = seen.flat_map(|t| {
            let i = t.clips.partition_point(|c| c.end() <= frame);
            t.clips[i.saturating_sub(1)..].iter().take_while(move |c| c.start <= frame).map(|c| (t.id, t.hidden, Arc::as_ptr(c) as usize))
        });
        Made { film: p.clone(), frame, parts: parts.collect() }
    }

    /// The film was edited, and nothing of the edit is seen at the frame.
    fn is_same_after_an_edit(&self, o: &Made) -> bool {
        let (a, b) = (self.film.active(), o.film.active());
        let tracks = || a.tracks.iter().zip(&b.tracks).all(|(a, b)| a.transitions == b.transitions && a.style == b.style && a.kind == b.kind);
        !Arc::ptr_eq(&self.film, &o.film)
            && self.frame == o.frame
            && self.parts == o.parts
            && a.id == b.id
            && a.settings == b.settings
            && a.tracks.len() == b.tracks.len()
            && tracks()
            && self.film.media.len() == o.film.media.len()
            && self.film.media.iter().zip(&o.film.media).all(|(a, b)| Arc::ptr_eq(a, b))
            // The film shows other films as well.
            && self.film.sequences.iter().zip(&o.film.sequences).all(|(x, y)| x.id == a.id || Arc::ptr_eq(x, y))
    }
}

pub struct Monitor {
    picture: Entity<Picture>,
    seen: u64,
    /// What the picture that is shown was made of.
    made: Option<Made>,
    /// How many pictures are taken at once after a change that is seen: the one on its way may be older than the change.
    owed: u8,
    /// A picture that shows nothing new waits here until the hand rests.
    later: Option<Task<()>>,
    /// The room of the picture, in the window.
    pub(crate) bounds: Rc<Cell<Bounds<Pixels>>>,
    /// `None` fits the picture.
    pub(crate) zoom: Option<f32>,
    pan: (f32, f32),
    pan_from: Option<((f32, f32), Point<Pixels>)>,
    pull: Option<Pull>,
    /// The pointer is over the picture, which shows the handles.
    over: bool,
    wants_typing: bool,
    pub(crate) typing: Option<Typing>,
    asked: (u32, u32),
    pub(crate) two: Two,
    pub(crate) inset: Inset,
    /// The film or the state changed since the small picture was asked for last.
    pub(crate) film_changed: bool,
    pub(crate) dropper: Option<Dropper>,
    empty: Option<AnyView>,
}

impl Monitor {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.set_global(Current(cx.weak_entity()));
        cx.observe(&app(cx), |m: &mut Self, _, cx| {
            m.film_changed = true;
            cx.notify();
        })
        .detach();
        crate::state::on_playhead(cx, |_, cx| cx.notify());
        // A new picture draws itself. The rest of the view stays as it is.
        cx.subscribe_in(&transport(cx), window, |m, _, _: &NewPicture, window, cx| m.arrived(window, cx)).detach();
        cx.subscribe(&app(cx), |m, _, e: &AppEvent, cx| {
            if matches!(e, AppEvent::Opened) {
                (m.zoom, m.pan) = (None, (0., 0.));
                cx.set_global(Cutting(false));
                cx.notify();
            }
        })
        .detach();
        crate::dropper::register(cx);
        Self {
            picture: cx.new(|_| Picture::new()),
            seen: 0,
            made: None,
            owed: 0,
            later: None,
            bounds: Rc::default(),
            zoom: None,
            pan: (0., 0.),
            pan_from: None,
            pull: None,
            over: false,
            wants_typing: false,
            typing: None,
            asked: (0, 0),
            two: Two::default(),
            inset: Inset::default(),
            film_changed: true,
            dropper: None,
            empty: None,
        }
    }

    fn fitted(&self, cx: &App) -> Stage {
        self.placed(None, cx)
    }

    pub(crate) fn stage(&self, cx: &App) -> Stage {
        self.placed(self.zoom, cx)
    }

    fn placed(&self, zoom: Option<f32>, cx: &App) -> Stage {
        let state = app(cx);
        let state = state.read(cx);
        let set = &state.sequence().settings;
        let b = self.bounds.get().size;
        placed((set.width.max(1) as f32, set.height.max(1) as f32), (b.width.into(), b.height.into()), !state.cinema, zoom, self.pan)
    }

    /// Takes the newest picture of the player, and tells it how large pictures need to be.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = app(cx).read(cx).session.clone();
        let (_, _, w, h) = self.stage(cx).rect();
        let dense = window.scale_factor();
        let want = ((w * dense).round() as u32, (h * dense).round() as u32);
        if want != self.asked && self.bounds.get().size.width > px(1.) {
            self.asked = want;
            session.player().set_view(want.0, want.1);
        }
        if self.picture.read(cx).is_empty() {
            self.show_newest(window, cx);
        }
    }

    fn show_newest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.later = None;
        self.seen = transport(cx).read(cx).picture;
        let s = app(cx).read(cx);
        self.made = Some(Made::of(&s.project, s.playhead()));
        if let Some((_, frame)) = s.session.player().picture() {
            self.picture.update(cx, |p, cx| p.show(frame, window, cx));
        }
    }

    /// The player draws again after every edit, also when the edit was far from the playhead. Such a picture looks like the
    /// one that is shown, so it is taken only when no more of them come: a drag then costs no pictures.
    fn arrived(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if transport(cx).read(cx).picture == self.seen {
            return;
        }
        let s = app(cx).read(cx);
        let now = Made::of(&s.project, s.playhead());
        let same = self.made.as_ref().is_some_and(|m| m.is_same_after_an_edit(&now));
        self.owed = if same { self.owed.saturating_sub(1) } else { 3 };
        if self.owed > 0 {
            return self.show_newest(window, cx);
        }
        self.later = Some(cx.spawn_in(window, async move |me, cx| {
            cx.background_executor().timer(RESTS).await;
            _ = me.update_in(cx, |m, window, cx| m.show_newest(window, cx));
        }));
    }

    /// A place in the window as sequence pixels from the middle of the picture.
    fn at(&self, p: Point<Pixels>, cx: &App) -> [f64; 2] {
        let b = self.bounds.get();
        self.stage(cx).back((p.x - b.left()).into(), (p.y - b.top()).into())
    }

    /// The clip that the hand can change on the picture: the selected one, when it can be seen at the playhead.
    fn held(&self, cx: &App) -> Option<(Id, ClipBox)> {
        let state = app(cx);
        let s = state.read(cx);
        // Nobody moves clips while colouring or exporting, and the lines would disturb the picture.
        if s.cinema || s.tool != Tool::Select || matches!(s.workspace, Workspace::Colour | Workspace::Deliver) || transport(cx).read(cx).playing {
            return None;
        }
        let frame = s.playhead();
        let (_, c) =
            s.selected_clips().into_iter().rev().find(|(t, c)| t.kind == TrackKind::Video && !t.locked && !t.hidden && c.contains(frame) && c.enabled)?;
        Some((c.id, s.session.clip_box(c.id, frame)?))
    }

    pub(crate) fn grab(&mut self, clip: Id, b: &ClipBox, grip: Grip, cut: bool, from: Point<Pixels>, cx: &mut Context<Self>) {
        let taken = {
            let state = app(cx);
            let s = state.read(cx);
            let Some((_, c)) = s.sequence().find_clip(clip) else { return };
            let (at, fps) = ((s.playhead() - c.start) as f64, s.sequence().settings.rate.fps());
            let value = |key: &str| TRANSFORM.value(&c.transform, key, at, fps);
            let off = stage::cut_of(c, at, fps);
            match (grip, Layer::new(b, off)) {
                (Grip::Side(side), Some(layer)) if (cut || cuts(cx)) && stage::is_layer(c) => Taken::Cut { side, cut: off, layer },
                _ => Taken::Place {
                    grip,
                    start: Shape { position: value("position").point(), scale: value("scale").point(), rotation: value("rotation").num(), anchor: b.anchor },
                    corners: b.corners,
                },
            }
        };
        self.pull = Some(Pull { clip, taken, from: self.at(from, cx), lines: [None; 2] });
    }

    /// A drag of a grip after its press.
    pub(crate) fn drag(&mut self, tr: Track, cx: &mut Context<Self>) {
        match tr {
            Track::Down(_) => {}
            Track::Move(at) => self.pull(at.pos, at.modifiers.shift, true, Phase::Live, cx),
            Track::Up(at) => self.pull(at.pos, at.modifiers.shift, true, Phase::Done, cx),
            Track::Cancel => self.give_up(cx),
        }
    }

    fn pull(&mut self, to: Point<Pixels>, free: bool, snap: bool, phase: Phase, cx: &mut Context<Self>) {
        let to = self.at(to, cx);
        let stage = self.stage(cx);
        let state = app(cx);
        let Some(p) = &mut self.pull else { return };
        let (name, edits) = p.edits(to, free, snap, &stage, state.read(cx));
        if phase != Phase::Live {
            self.pull = None;
        }
        state.update(cx, |s, cx| _ = s.slide(name, edits, phase, cx));
        cx.notify();
    }

    /// True while the whole clip is in the hand, not one of its grips.
    fn moves_body(&self) -> bool {
        self.pull.as_ref().is_some_and(|p| matches!(p.taken, Taken::Place { grip: Grip::Body, .. }))
    }

    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        // A press on the picture ends the typing in a field elsewhere.
        window.blur(cx);
        let state = app(cx);
        state.update(cx, |s, cx| s.set_area("monitor", cx));
        if state.read(cx).cinema {
            if e.click_count == 2 {
                window::toggle_cinema(window, cx);
            }
            return;
        }
        let point = self.at(e.position, cx);
        let s = state.read(cx);
        let found = s.session.clip_under(s.project.active_sequence, s.playhead(), point);
        match found {
            Some(id) if e.click_count == 2 => crate::asks::timeline::edit_words(id, window, cx),
            Some(id) => {
                let how = if e.modifiers.secondary(cx) || e.modifiers.shift { Pick::Toggle } else { Pick::Only };
                if how == Pick::Toggle || !s.selection.has(id) {
                    state.update(cx, |s, cx| s.pick_clip(id, how, false, cx));
                }
                // The same press can go on as a move. In Masks and tracking the hand has the mask and not the clip.
                let masks = state.read(cx).frame.tool.as_deref() == Some("masks");
                if let Some((clip, b)) = self.held(cx).filter(|h| h.0 == id && !masks) {
                    self.grab(clip, &b, Grip::Body, false, e.position, cx);
                    let me = cx.weak_entity();
                    crate::ui::begin_drag(move |_, cx| _ = me.update(cx, |s, cx| s.give_up(cx)), cx);
                }
            }
            None => state.update(cx, |s, cx| _ = s.clear_selection(cx)),
        }
    }

    fn give_up(&mut self, cx: &mut Context<Self>) {
        if self.pull.take().is_some() {
            app(cx).update(cx, |s, cx| _ = s.slide("", vec![], Phase::Cancel, cx));
        }
        cx.notify();
    }

    fn wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(40.));
        let (dx, dy): (f32, f32) = (d.x.into(), d.y.into());
        if e.modifiers.secondary(cx) || e.modifiers.alt {
            let (stage, rest) = (self.stage(cx), self.fitted(cx));
            let b = self.bounds.get();
            let at = (f32::from(e.position.x - b.left()), f32::from(e.position.y - b.top()));
            let next = (stage.scale * 1.002_f32.powf(dy + dx)).clamp(0.05, 16.);
            let k = next / stage.scale;
            // What is under the pointer stays there.
            let center = (at.0 + (stage.center.0 - at.0) * k, at.1 + (stage.center.1 - at.1) * k);
            self.zoom = Some(next);
            self.pan = (center.0 - rest.center.0, center.1 - rest.center.1);
        } else if self.zoom.is_some() {
            self.pan = (self.pan.0 + dx, self.pan.1 + dy);
        } else {
            return;
        }
        cx.notify();
    }

    fn menu(&self, window: &Window, cx: &App) -> Vec<Item> {
        let dense = window.scale_factor();
        let now = self.zoom.map(|z| (z * dense * 100.).round());
        let sizes = [25., 50., 100., 200., 400.].map(|z: f32| {
            item(format!("{z} %"), move |_, cx| zoom_to(cx, Some(z / 100. / dense))).checked(now == Some(z)).into()
        });
        let row = |id| command_item(id, cx);
        vec![
            row("view.fit_picture"),
            submenu("Size of the picture", Some("photo"), sizes.into()),
            row("view.fullscreen"),
            Item::Line,
            submenu("Lines over the picture", Some("aspect-ratio"), lines::menu(cx)),
            submenu("Picture quality", Some("movie"), window::quality_items(cx)),
            row("play.loop"),
            Item::Line,
            row("picture.cut_off"),
            row("clip.freeze"),
            row("file.still"),
            Item::Line,
            row("file.project_settings"),
        ]
    }

    /// Follows the pointer: whether it is over the picture, the move of a clip and of the picture itself.
    fn watch(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let me = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let m = me.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    // A little more than the room, for the grips on its edge.
                    let over = m.read(cx).bounds.get().dilate(px(10.)).contains(&e.position);
                    if over != m.read(cx).over {
                        m.update(cx, |m, cx| {
                            m.over = over;
                            cx.notify();
                        });
                    }
                    if m.read(cx).moves_body() {
                        m.update(cx, |m, cx| m.pull(e.position, e.modifiers.shift, !e.modifiers.secondary(cx), Phase::Live, cx));
                    }
                    if m.read(cx).pan_from.is_some() {
                        m.update(cx, |m, cx| {
                            if let Some((pan, from)) = m.pan_from {
                                m.pan = (pan.0 + f32::from(e.position.x - from.x), pan.1 + f32::from(e.position.y - from.y));
                                cx.notify();
                            }
                        });
                    }
                });
                let m = me.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture || (!m.read(cx).moves_body() && m.read(cx).pan_from.is_none()) {
                        return;
                    }
                    m.update(cx, |m, cx| {
                        m.pan_from = None;
                        if m.moves_body() {
                            crate::ui::end_drag(cx);
                            let moved = m.pull.as_ref().is_some_and(|p| {
                                let to = m.at(e.position, cx);
                                (to[0] - p.from[0]).hypot(to[1] - p.from[1]) * m.stage(cx).scale as f64 > 3.
                            });
                            if moved { m.pull(e.position, e.modifiers.shift, !e.modifiers.secondary(cx), Phase::Done, cx) } else { m.give_up(cx) }
                        }
                    });
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// What is said on the picture when it is not the film as it is.
    fn words(&self, cx: &App) -> Option<String> {
        let t = transport(cx).read(cx);
        if t.playing
            && let Some(speed) = speed_words(t.speed)
        {
            return Some(speed);
        }
        if let Some(words) = crate::asks::effects::words(cx) {
            return Some(words.to_string());
        }
        commands::look("colour.bypass", cx).2.then(|| "Before".into())
    }

    fn room(&mut self, two: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = *Theme::get(cx);
        let state = app(cx);
        let (cinema, nothing) = {
            let s = state.read(cx);
            (s.cinema, s.sequence().duration() == 0)
        };
        let stage = self.stage(cx);
        let (x, y, w, tall) = stage.rect();
        let bounds = self.bounds.clone();
        let again = cx.weak_entity();
        let sized = canvas(
            move |b, _, cx| {
                if bounds.replace(b).size != b.size {
                    // Asking for a new picture in the middle of drawing one has no effect.
                    let again = again.clone();
                    cx.defer(move |cx| _ = again.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let mut over: Vec<AnyElement> = vec![];
        let mut area = div().id("stage").absolute().inset_0().overflow_hidden().child(sized);
        let picture = div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(tall)).bg(t.black);
        if nothing {
            // The format of the film with the choice of its shape stands here (8.1).
            if self.empty.is_none() {
                self.empty = registry::empty_picture(cx).map(|make| make(window, cx));
            }
            area = area.child(picture.flex().items_center().justify_center().children(self.empty.clone()));
        } else if two {
            let now = layout::now(cx).picture_box;
            // Not inside the area, which would cut the outline on the lower edge.
            over = self.two_frames((now.x, now.y), cx);
        } else {
            // What is tried from a list or the library covers the film, and its label takes the place of the words.
            let trying = crate::asks::browser::over_picture(cx);
            let free = trying.is_none() && self.dropper.is_none() && !crate::asks::colour::is_picking(cx);
            let masks = state.read(cx).frame.tool.as_deref() == Some("masks");
            // Beside the whole film the picture only shows where the film stands.
            let works = free && !masks && !state.read(cx).frame.whole_film;
            let held = self.held(cx).filter(|_| (self.over || self.pull.is_some()) && works);
            let held_lines = self.pull.as_ref().map_or([None; 2], |p| p.lines);
            if let Some((clip, b)) = held {
                let room = self.bounds.get().size;
                let room = (room.width.into(), room.height.into());
                over = grips::around(clip, b, stage, room, &t, &cx.entity());
            }
            if masks && free {
                over.extend(crate::asks::masks::handles(stage, window, cx));
            }
            let path = lines::shows_path(cx) && state.read(cx).frame.tool.as_deref() == Some("movement");
            // The dropper takes from the film itself, so nothing may cover that until it has its colour.
            let versions = [crate::asks::effects::over_picture(cx), crate::asks::masks::over_picture(cx), crate::asks::colour::over_picture(cx), crate::asks::export::over_picture(cx), trying.clone()];
            let covers = versions.into_iter().flatten().filter(|_| self.dropper.is_none());
            area = area.child(picture.child(self.picture.clone()).children(covers));
            if !cinema {
                area = area.child(lines::over(stage, held_lines, cx));
                if path {
                    area = area.children(crate::asks::keyframes::path_overlay(stage, window, cx));
                }
                let words = self.words(cx).filter(|_| trying.is_none()).map(|w| label(w, cx).into_any_element());
                let corner = v().absolute().left(px(x.max(0.) + 12.)).top(px(y.max(0.) + 12.)).items_start().gap(px(6.));
                area = area.child(corner.children(words)).children(self.inset(window, cx));
            }
            area = area
                .child(self.watch(cx))
                .on_mouse_down(MouseButton::Left, cx.listener(|m, e, window, cx| m.press(e, window, cx)))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|m, e: &MouseDownEvent, _, cx| {
                        if m.zoom.is_none() {
                            (m.zoom, m.pan) = (Some(m.stage(cx).scale), (0., 0.));
                        }
                        m.pan_from = Some((m.pan, e.position));
                    }),
                )
                .on_scroll(cx.listener(|m, e, _, cx| m.wheel(e, cx)));
        }
        let area = area
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|m, e: &MouseDownEvent, window, cx| {
                    // The press would give the keyboard to the window, away from the menu.
                    window.prevent_default();
                    let items = m.menu(window, cx);
                    open_menu(Place::At(e.position), items, window, cx);
                }),
            )
            .on_drop(|what: &Dragged, _, cx| dropped(what, cx))
            .on_drop(|paths: &ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                app(cx).update(cx, |s, cx| s.import(paths, None, |s, ids, cx| s.place_media(&ids, Put::Append, None, cx), cx));
            });
        div().relative().flex_1().min_h_0().w_full().child(area).children(over).children(self.drop_layer(cx))
    }
}

/// Something from the lists was dropped on the picture: it goes to the end of the film, or on the selected clips.
fn dropped(what: &Dragged, cx: &mut App) {
    let state = app(cx);
    match what {
        Dragged::Media(ids) => state.update(cx, |s, cx| s.place_media(ids, Put::Append, None, cx)),
        Dragged::Part { media, from, to } => state.update(cx, |s, cx| s.place_parts(&[(*media, Some((*from, *to)))], Put::Append, None, cx)),
        Dragged::Generator { kind, params } => state.update(cx, |s, cx| s.add_generator(kind, params.clone(), cx)),
        Dragged::Effect { kind, params } => state.update(cx, |s, cx| {
            let sound = vv_core::registry::AUDIO_EFFECTS.iter().any(|d| d.kind == kind);
            let q = s.sequence().clone();
            let fits = |id: &&Id| q.find_clip(**id).is_some_and(|(t, _)| !t.locked && sound == (t.kind == TrackKind::Audio));
            let list: Vec<_> = s.selection.clips.iter().filter(fits).flat_map(|id| add_effects(&q, *id, sound, std::iter::once((kind, params)))).collect();
            if list.is_empty() {
                return toast(Tone::Info, "Select a clip for this effect first, or drop it on one.", cx);
            }
            s.edit_all("Add effect", list, cx);
        }),
        Dragged::Transition { kind, .. } => state.update(cx, |s, cx| s.add_transition(kind, cx)),
        Dragged::Other { id, on_clip, run, .. } => {
            let (on, at) = {
                let s = state.read(cx);
                (s.selection.clips.first().copied().filter(|_| *on_clip), s.playhead())
            };
            (run.0)(id, on, at, cx)
        }
    }
}

impl Render for Monitor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.wants_typing) && self.typing.is_none() {
            self.start_typing(window, cx);
        }
        self.take(window, cx);
        let two = self.follow_trim(window, cx);
        let cut = self.two.cut.as_ref().filter(|_| two).and_then(|c| c.frame);
        let cinema = app(cx).read(cx).cinema;
        let room = self.room(two, window, cx);
        let row = (!cinema).then(|| self.time_and_play(cut, window, cx));
        v().size_full().child(room).children(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_stands_on_the_time_row() {
        let s = placed((1920., 1080.), (960., 700.), true, None, (50., 50.));
        assert_eq!((s.scale, s.rect()), (0.5, (0., 160., 960., 540.)), "a shift counts only with a zoom");
        assert_eq!(placed((1920., 1080.), (960., 700.), false, None, (0., 0.)).rect(), (0., 80., 960., 540.), "in the middle of the full screen");
        assert_eq!(placed((1080., 1920.), (960., 960.), true, None, (0., 0.)).rect(), (210., 0., 540., 960.));
        let near = placed((1920., 1080.), (960., 700.), true, Some(1.), (30., 0.));
        assert_eq!((near.center, near.back(510., 430.)), ((510., 430.), [0., 0.]), "a zoom goes out from the middle of the picture");
    }

    #[test]
    fn only_an_unusual_speed_is_said() {
        assert_eq!([1., 2., 0.5, -1., -4.].map(speed_words), [None, Some("2 \u{d7}".into()), Some("0.5 \u{d7}".into()), Some("Backwards".into()), Some("Backwards, 4 \u{d7}".into())]);
    }

    #[test]
    fn an_edit_that_is_not_seen_at_the_frame_leaves_the_picture() {
        use vv_core::model::{Clip, Content};
        let mut p = Project::new("Film");
        let edit = |p: &mut Project, f: &dyn Fn(&mut Vec<Arc<Clip>>)| {
            let s = Arc::make_mut(&mut p.sequences[0]);
            let t = s.tracks.iter_mut().find(|t| t.kind == TrackKind::Video).unwrap();
            f(&mut Arc::make_mut(t).clips);
        };
        edit(&mut p, &|c| c.extend([(70, 0), (71, 100), (72, 200)].map(|(id, at)| Arc::new(Clip::new(id, "Shot", Content::Null, at, 100)))));
        let before = Arc::new(p.clone());
        let was = Made::of(&before, 20);
        assert!(!was.is_same_after_an_edit(&Made::of(&before, 20)), "no edit: a finer picture of the same film");
        edit(&mut p, &|c| Arc::make_mut(&mut c[2]).start += 7);
        let far = Arc::new(p.clone());
        assert!(was.is_same_after_an_edit(&Made::of(&far, 20)));
        assert!(!was.is_same_after_an_edit(&Made::of(&far, 21)), "another frame");
        edit(&mut p, &|c| Arc::make_mut(&mut c[0]).enabled = false);
        assert!(!was.is_same_after_an_edit(&Made::of(&Arc::new(p), 20)));
    }
}
