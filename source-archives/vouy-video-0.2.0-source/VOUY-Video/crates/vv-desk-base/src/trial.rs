//! Trying a thing before it is in the film: it plays in the picture with the label "Trying: " and its name, and
//! nothing of the film changes. A second engine session plays it, so the playhead stays where it is.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui::{AnyView, App, AppContext, Context, Entity, Global, IntoElement, Render, SharedString, Subscription, Task, Window, div, prelude::*, px};
use parking_lot::Mutex;
use vv_core::model::{MediaItem, MediaKind, Project, SequenceSettings};
use vv_core::{Command, Id, persist};
use vv_engine::frame::Frame;
use vv_engine::{Folders, Session};

use crate::commands::complain;
use crate::state::{app, transport};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::ui::{Picture, blocked, h, v};

/// A film that shows the thing, and the frames to play.
pub struct Reel {
    pub project: Project,
    pub from: i64,
    pub to: i64,
}

impl Reel {
    /// The open film after some commands. Only what lies near these frames is kept, so a long film is as quick as a short one.
    pub fn film(session: &Session, commands: &[Command], from: i64, to: i64) -> Result<Self, String> {
        let (project, _) = session.preview(commands).map_err(|e| e.to_string())?;
        Ok(Self::of(project, from, to))
    }

    pub fn of(mut project: Project, from: i64, to: i64) -> Self {
        let near = (from - 60, to + 60);
        let now = project.active_sequence;
        if let Some(s) = project.sequences.iter_mut().find(|s| s.id == now) {
            let s = Arc::make_mut(s);
            s.markers.clear();
            s.notes.clear();
            (s.mark_in, s.mark_out) = (None, None);
            if s.tracks.iter().map(|t| t.clips.len()).sum::<usize>() > 200 {
                for t in &mut s.tracks {
                    let t = Arc::make_mut(t);
                    t.clips.retain(|c| c.end() > near.0 && c.start < near.1);
                    let there: Vec<Id> = t.clips.iter().map(|c| c.id).collect();
                    t.transitions.retain(|x| [x.left, x.right].into_iter().flatten().all(|c| there.contains(&c)));
                }
                s.chapters.clear();
                s.scenes.clear();
            }
        }
        for m in project.media.iter_mut().filter(|m| m.transcript.is_some()) {
            Arc::make_mut(m).transcript = None;
        }
        Self { project, from, to: to.max(from + 1) }
    }

    /// A file on its own, or the stretch of it between two seconds.
    pub fn file(film: &Project, media: &Arc<MediaItem>, stretch: Option<(f64, f64)>) -> Result<Self, String> {
        let settings = film.active().settings.clone();
        // A file is seen in the rate it was filmed in, so that nothing jumps.
        let rate = if media.kind == MediaKind::Video { media.info.rate } else { settings.rate };
        let mut project = Project::with_settings("Trying", SequenceSettings { rate, ..settings });
        let mut m = (**media).clone();
        (m.transcript, m.bin) = (None, None);
        project.next_id = project.next_id.max(m.id + 1);
        project.media.push(Arc::new(m));
        let (src_in, src_out) = stretch.map_or((0., None), |(a, b)| (a, (media.kind != MediaKind::Image).then_some(b)));
        let put = Command::AddMediaClip { media: media.id, video_track: None, audio_track: None, start: 0, src_in, src_out, placement: Default::default() };
        vv_core::ops::apply(&mut project, &put).map_err(|e| e.to_string())?;
        let to = project.active().duration();
        Ok(Self { project, from: 0, to })
    }
}

/// The second session. It is made when the first thing is tried.
#[derive(Default)]
struct Booth {
    session: OnceLock<Arc<Session>>,
    /// Held while a film is loaded, so that quick presses load one after the other.
    loading: Mutex<()>,
    /// Goes up with every start and stop. Work for an older turn is given up.
    turn: AtomicUsize,
}

impl Booth {
    fn is(&self, turn: usize) -> bool {
        self.turn.load(Ordering::Relaxed) == turn
    }

    /// Loads a film and plays its stretch. Gives nothing when something else was asked for meanwhile.
    fn play(&self, main: &Session, make: Make, view: (u32, u32), turn: usize) -> Result<Option<(i64, i64)>, String> {
        let _one = self.loading.lock();
        if !self.is(turn) {
            return Ok(None);
        }
        let reel = make(main)?;
        let dir = main.folders().cache.join("trying");
        let p = self.session.get_or_init(|| {
            let s = Session::new(Folders::inside(&dir));
            s.set_auto_analyse(false);
            s
        });
        p.player().pause();
        let file = dir.join("trying.vvproj");
        std::fs::create_dir_all(&dir).and_then(|_| persist::save(&reel.project, &file)).map_err(|e| format!("This cannot be tried: {e}."))?;
        if !self.is(turn) {
            return Ok(None);
        }
        p.open(&file).map_err(|e| format!("This cannot be tried. {e}"))?;
        let player = p.player();
        player.set_view(view.0, view.1);
        player.set_volume(main.player().state().volume);
        player.set_looping(false);
        player.seek(reel.from);
        player.play();
        Ok(Some((reel.from, reel.to)))
    }
}

type Make = Box<dyn FnOnce(&Session) -> Result<Reel, String> + Send>;

pub struct Trial {
    booth: Arc<Booth>,
    /// The thing that is tried: its key in its list, and its name.
    on: Option<(String, SharedString)>,
    /// How far it is, from 0 to 1.
    at: f32,
    picture: Entity<Picture>,
    /// Whether the first picture is there. Until then the film stays in sight.
    ready: bool,
    last: Option<Arc<Frame>>,
    watch: Option<Task<()>>,
    /// What the film was when it began. The film goes first: when it plays or changes, trying ends.
    film: Option<(Arc<Project>, i64)>,
    /// What is heard on its own: there is no picture for it, only its name.
    said: Option<SharedString>,
    _esc: Option<Subscription>,
}

struct Shared(Entity<Trial>);
impl Global for Shared {}

pub fn trial(cx: &mut App) -> Entity<Trial> {
    if let Some(e) = cx.try_global::<Shared>() {
        return e.0.clone();
    }
    let e = cx.new(|cx| {
        cx.observe(&transport(cx), |e: &mut Trial, t, cx| {
            let t = t.read(cx);
            if e.film.as_ref().is_some_and(|f| t.playing || t.frame != f.1) {
                e.stop(cx);
            }
        })
        .detach();
        cx.observe(&app(cx), |e: &mut Trial, s, cx| {
            if e.film.as_ref().is_some_and(|f| !Arc::ptr_eq(&f.0, &s.read(cx).project)) {
                e.stop(cx);
            }
        })
        .detach();
        Trial { booth: Arc::default(), on: None, at: 0., picture: cx.new(|_| Picture::new()), ready: false, last: None, watch: None, film: None, said: None, _esc: None }
    });
    cx.set_global(Shared(e.clone()));
    e
}

/// How far the thing with this key is, while it is tried.
pub fn at(key: &str, cx: &App) -> Option<f32> {
    let t = cx.try_global::<Shared>()?.0.read(cx);
    t.on.as_ref().filter(|o| o.0 == key).map(|_| t.at)
}

pub fn stop(cx: &mut App) {
    if let Some(t) = cx.try_global::<Shared>().map(|s| s.0.clone()) {
        t.update(cx, |t, cx| t.stop(cx));
    }
}

/// Another thing was chosen: what is tried ends, unless it is this one.
pub fn moved_to(key: &str, cx: &mut App) {
    if cx.try_global::<Shared>().is_some_and(|s| s.0.read(cx).on.as_ref().is_some_and(|o| o.0 != key)) {
        stop(cx);
    }
}

/// How far something is that plays, along the lower edge of its card.
pub fn bar(at: f32, cx: &App) -> gpui::Div {
    div().absolute().left_0().bottom_0().h(px(3.)).w(gpui::relative(at.clamp(0., 1.))).bg(Theme::get(cx).hand)
}

/// Space: tries a thing, or stops when it is this one that plays.
pub fn turn(key: &str, name: impl Into<SharedString>, window: &mut Window, cx: &mut App, make: impl FnOnce(&Session) -> Result<Reel, String> + Send + 'static) {
    if at(key, cx).is_some() {
        return stop(cx);
    }
    let name = name.into();
    trial(cx).update(cx, |t, cx| t.start(key.into(), name, Box::new(make), window, cx));
}

/// Plays a stretch of a file, for lists of other regions: a sentence, a shot, a version.
pub fn part(media: Id, from: f64, to: f64, window: &mut Window, cx: &mut App) -> bool {
    let film = app(cx).read(cx).project.clone();
    let Some(m) = film.media(media).cloned() else { return false };
    turn(&format!("part:{media}:{from:.2}"), m.name.clone(), window, cx, move |_| Reel::file(&film, &m, Some((from, to))));
    true
}

/// The view the monitor lays over the picture while something is tried.
pub fn over_picture(cx: &mut App) -> Option<AnyView> {
    let t = cx.try_global::<Shared>()?.0.clone();
    (t.read(cx).on.is_some() || t.read(cx).said.is_some()).then(|| t.into())
}

/// The name of a sound that is listened to on its own, or nothing when it ended. Esc ends it with `stop`.
pub fn label(name: Option<SharedString>, stop: fn(&mut App), cx: &mut App) {
    if name.is_none() && cx.try_global::<Shared>().is_none() {
        return;
    }
    trial(cx).update(cx, |t, cx| {
        if t.said != name {
            t._esc = name.as_ref().map(|_| on_escape(stop, cx));
            t.said = name;
            cx.notify();
            app(cx).update(cx, |_, cx| cx.notify());
        }
    });
}

/// Esc ends what is tried before it does anything else, but not while a menu or a dialog is open.
fn on_escape(stop: impl Fn(&mut App) + 'static, cx: &mut App) -> Subscription {
    cx.intercept_keystrokes(move |e, _, cx| {
        if e.keystroke.key == "escape" && !e.keystroke.modifiers.modified() && !blocked(cx) {
            stop(cx);
            cx.stop_propagation();
        }
    })
}

impl Trial {
    fn stop(&mut self, cx: &mut Context<Self>) {
        self.booth.turn.fetch_add(1, Ordering::Relaxed);
        if self.on.take().is_none() {
            return;
        }
        (self.watch, self.film, self._esc, self.last, self.ready) = (None, None, None, None, false);
        if let Some(p) = self.booth.session.get() {
            p.player().pause();
        }
        cx.notify();
        // The monitor asks for the view again.
        app(cx).update(cx, |_, cx| cx.notify());
    }

    fn start(&mut self, key: String, name: SharedString, make: Make, window: &mut Window, cx: &mut Context<Self>) {
        transport(cx).update(cx, |t, cx| {
            if t.playing {
                t.pause(cx)
            }
        });
        self.stop(cx);
        let turn = self.booth.turn.load(Ordering::Relaxed);
        (self.on, self.at) = (Some((key, name)), 0.);
        let state = app(cx);
        let main = state.read(cx).session.clone();
        self.film = Some((state.read(cx).project.clone(), transport(cx).read(cx).frame));
        state.update(cx, |_, cx| cx.notify());
        self._esc = Some(on_escape(stop, cx));
        let (room, scale) = (crate::layout::now(cx).picture, window.scale_factor());
        let view = ((room.w * scale) as u32, (room.h * scale) as u32);
        let booth = self.booth.clone();
        let load = cx.background_executor().spawn(async move { booth.play(&main, make, view, turn) });
        self.watch = Some(cx.spawn_in(window, async move |me, cx| {
            let (from, to) = match load.await {
                Ok(Some(l)) => l,
                Ok(None) => return,
                Err(e) => {
                    me.update(cx, |t, cx| {
                        t.stop(cx);
                        complain(e, cx);
                    })
                    .ok();
                    return;
                }
            };
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let more = me.update_in(cx, |t, window, cx| {
                    let Some(p) = t.booth.session.get().filter(|_| t.booth.is(turn)).cloned() else { return false };
                    let state = p.player().state();
                    if let Some((n, frame)) = p.player().picture().filter(|(n, f)| (from..to).contains(n) && !t.last.as_ref().is_some_and(|l| Arc::ptr_eq(l, f))) {
                        _ = n;
                        t.last = Some(frame.clone());
                        t.ready = true;
                        t.picture.update(cx, |p, cx| p.show(frame, window, cx));
                    }
                    let now = (state.frame - from) as f32 / (to - from) as f32;
                    if (now - t.at).abs() > 0.002 {
                        t.at = now.clamp(0., 1.);
                        cx.notify();
                    }
                    if !state.playing || state.frame >= to - 1 {
                        t.stop(cx);
                        return false;
                    }
                    true
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        }));
        cx.notify();
    }
}

impl Render for Trial {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(name) = self.on.as_ref().map(|o| o.1.clone()).or(self.said.clone()) else { return div() };
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        div()
            .absolute()
            .inset_0()
            .when(self.ready, |d| d.child(div().absolute().inset_0().bg(t.black).child(self.picture.clone())))
            .child(
                v().absolute().left(px(12.)).top(px(12.)).child(
                    s.body.on(h()).h(s.h_note).px(px(8.)).rounded(R_CLIP).bg(t.scrim).text_color(t.on_scrim).whitespace_nowrap().child(format!("Trying: {name}")),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use vv_core::edit::NewClip;
    use vv_core::model::{Content, TrackKind};

    use super::*;

    fn long_film() -> Project {
        let mut p = Project::new("Long");
        let track = p.active().tracks_of(TrackKind::Video).next().unwrap().id;
        let one = |i: i64| {
            let mut c = NewClip::new(Content::Generator { kind: "gradient".into() }, i * 100);
            c.duration = Some(100);
            Command::AddClip { track, clip: Box::new(c), placement: Default::default() }
        };
        vv_core::ops::apply(&mut p, &Command::Batch { label: "Fill".into(), commands: (0..1000).map(one).collect() }).unwrap();
        p
    }

    #[test]
    fn only_what_is_near_is_tried() {
        let reel = Reel::of(long_film(), 5000, 5100);
        let left: Vec<i64> = reel.project.active().clips().map(|(_, c)| c.start).collect();
        assert_eq!(left, [4900, 5000, 5100]);
        assert!(vv_core::query::faults(&reel.project).is_empty());
    }

    #[test]
    fn a_stretch_of_a_file_is_played_on_its_own() {
        let film = Project::new("Film");
        let info = serde_json::json!({ "duration": 60, "has_video": true, "has_audio": true, "width": 1920, "height": 1080 });
        let mut m: MediaItem = serde_json::from_value(serde_json::json!({ "id": 900, "name": "Speech", "path": "/none/speech.mp4", "kind": "video", "info": info })).unwrap();
        m.info.rate = vv_core::Rate::new(25, 1);
        let reel = Reel::file(&film, &Arc::new(m), Some((12., 15.))).unwrap();
        assert_eq!((reel.from, reel.to), (0, 75));
        let (_, c) = reel.project.active().clips().next().unwrap();
        assert_eq!(c.src_in, 12.);
    }
}
