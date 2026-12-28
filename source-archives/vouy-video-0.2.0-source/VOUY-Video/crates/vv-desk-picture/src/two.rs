//! The two frames in the place of the picture while a hand trims, rolls, slips or slides (3.2, 5.7): which frame each
//! shows, the lines over it, and the pictures themselves.

use std::sync::Arc;

use gpui::{Context, IntoElement, RenderImage, SharedString, Window, canvas, div, prelude::*, px, relative};
use vv_core::edit::Edge;
use vv_core::model::{Clip, Sequence, Track, TrackKind, TrackRole};
use vv_core::{Id, Project};
use vv_engine::render::Options;

use crate::layout::{self, Rect};
use crate::monitor::Monitor;
use crate::names::time_name;
use crate::state::app;
use crate::theme::{BW_SEL, R_CLIP, Sizes, Theme};
use crate::trimming::{Kind, Trimming};
use crate::ui::{frame_line, h, paint_picture, to_image, v};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    First,
    Last,
}

/// What one of the two frames shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    pub clip: Id,
    pub name: String,
    pub end: End,
    /// Its frame in the sequence.
    pub frame: i64,
    /// How far the hand moved this end. `None` for a clip that stands still.
    pub by: Option<i64>,
    /// The part of the source that the clip uses, from 0 to 1.
    pub used: Option<(f32, f32)>,
    /// What of the source lies beyond this end.
    pub words: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    /// What the time row shows. A slip moves no cut.
    pub frame: Option<i64>,
    pub sides: [Option<Side>; 2],
}

/// The two frames of a trim in this film, which holds its edits already.
pub fn cut(p: &Project, t: &Trimming) -> Option<Cut> {
    let s = p.active();
    let (track, clip) = s.find_clip(t.clip)?;
    let i = track.clips.iter().position(|c| c.id == t.clip)?;
    let before = i.checked_sub(1).map(|i| &*track.clips[i]);
    let after = track.clips.get(i + 1).map(|c| &**c);
    let side = |c: &Clip, end, by| Some(side(p, s, c, end, by));
    let by = Some(t.by);
    let sides = match t.kind {
        Kind::Trim { edge: Edge::End, .. } => [side(clip, End::Last, by), after.and_then(|c| side(c, End::First, None))],
        Kind::Trim { edge: Edge::Start, .. } => [before.and_then(|c| side(c, End::Last, None)), side(clip, End::First, by)],
        Kind::Roll => [side(clip, End::Last, by), after.and_then(|c| side(c, End::First, by))],
        Kind::Slip => [side(clip, End::First, by), side(clip, End::Last, by)],
        Kind::Slide => [before.and_then(|c| side(c, End::Last, by)), after.and_then(|c| side(c, End::First, by))],
    };
    // While the end of a clip is trimmed the time row says what the name line says: its last frame.
    let frame = match t.kind {
        Kind::Trim { edge: Edge::End, .. } => sides[0].as_ref().map(|s| s.frame),
        _ => t.cut(s),
    };
    Some(Cut { frame, sides })
}

fn side(p: &Project, s: &Sequence, c: &Clip, end: End, by: Option<i64>) -> Side {
    let rate = s.settings.rate;
    let mut out = Side {
        clip: c.id,
        name: crate::names::clip_name(p, c),
        end,
        frame: if end == End::First { c.start } else { c.end() - 1 },
        by,
        used: None,
        words: String::new(),
    };
    if let Some(all) = p.source_duration(&c.content).filter(|d| *d > 0.) {
        let from = c.src_in;
        let to = from + c.source_span(rate);
        out.used = Some(((from / all).clamp(0., 1.) as f32, (to / all).clamp(0., 1.) as f32));
        // A clip that runs backwards begins at the end of what it uses.
        let first = (end == End::First) != c.speed.reverse;
        let beyond = if first { from } else { all - to };
        // Less than a frame is nothing.
        let left = beyond.max(0.) * rate.fps() >= 0.5;
        out.words = match (end, left) {
            (End::Last, true) => format!("{} of this clip left after it", seconds(beyond)),
            (End::Last, false) => "Nothing of this clip left after it".into(),
            (End::First, true) => format!("Starts {} into its clip", seconds(beyond)),
            (End::First, false) => "Starts where its clip starts".into(),
        };
    }
    out
}

/// "1.5 s", "9 s", "1 min 20 s". Tenths only where they matter, so that the words stay calm under the hand.
fn seconds(v: f64) -> String {
    let tenths = (v * 10.).round() / 10.;
    if tenths < 3. { format!("{tenths} s") } else { time_name(v) }
}

/// The film with only this track to see, for a clip in the group Picture: a title or a picture over the cut would hide
/// what the hand cuts. Looks stay. For another clip the film as it is.
pub fn alone(p: &Project, clip: Id) -> Project {
    let mut p = p.clone();
    let active = p.active_sequence;
    let Some(track) = p.active().find_clip(clip).map(|(t, _)| t.clone()).filter(|t| t.group() == TrackRole::Picture) else { return p };
    let Some(s) = p.sequences.iter_mut().find(|s| s.id == active) else { return p };
    let hides = |t: &Track| if t.id == track.id { !t.transitions.is_empty() } else { !t.hidden && t.kind != TrackKind::Audio && t.group() != TrackRole::Look };
    let s = Arc::make_mut(s);
    for t in s.tracks.iter_mut().filter(|t| hides(t)) {
        let t = Arc::make_mut(t);
        if t.id == track.id { t.transitions.clear() } else { t.hidden = true }
    }
    p
}

/// What the pictures were made from. Another key means that they are out of date.
#[derive(Clone)]
struct Key {
    trim: Trimming,
    film: Arc<Sequence>,
    scale: f32,
}

impl PartialEq for Key {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.film, &o.film) && self.trim == o.trim && self.scale == o.scale
    }
}

/// The two frames while they are shown. Dropped when the drag ends.
#[derive(Default)]
pub struct Two {
    /// What the lines say. It follows the hand at once; the pictures come as fast as they are drawn.
    pub cut: Option<Cut>,
    images: [Option<Arc<RenderImage>>; 2],
    shown: Option<Key>,
    busy: bool,
}

impl Two {
    fn clear(&mut self, window: &mut Window) {
        for old in self.images.iter_mut().filter_map(Option::take) {
            window.drop_image(old).ok();
        }
        (self.cut, self.shown) = (None, None);
    }
}

impl Monitor {
    /// Follows what is trimmed. True while two frames stand in the place of the picture.
    pub(crate) fn follow_trim(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let places = layout::now(cx).two;
        let state = app(cx);
        let s = state.read(cx);
        let (Some(trim), Some(places), false) = (crate::trimming::now(cx).cloned(), places, s.cinema) else {
            self.two.clear(window);
            return false;
        };
        if trim.edits.is_empty() {
            self.two.cut = cut(&s.project, &trim);
        }
        let set = &s.sequence().settings;
        let scale = (places[0].frame.w * window.scale_factor() / set.width.max(1) as f32).clamp(0.02, 1.);
        let key = Key { trim, film: s.sequence().clone(), scale };
        // The picture stays until the first two frames are there. Two black ones would look like a fault.
        let there = self.two.shown.is_some();
        if self.two.busy || self.two.shown.as_ref() == Some(&key) {
            return there;
        }
        self.two.busy = true;
        let session = s.session.clone();
        cx.spawn_in(window, async move |this, cx| {
            let trim = key.trim.clone();
            let made = cx
                .background_executor()
                .spawn(async move {
                    let (film, _) = session.preview(&trim.edits).ok()?;
                    let found = cut(&film, &trim)?;
                    let film = alone(&film, trim.clip);
                    let options = Options { scale, draft: true, transparent: false, sdr_preview: true };
                    let images = [0, 1].map(|i| {
                        let side = found.sides[i].as_ref()?;
                        to_image(&session.render_project(&film, film.active_sequence, side.frame, options))
                    });
                    Some((found, images))
                })
                .await;
            this.update_in(cx, |m, window, cx| {
                m.two.busy = false;
                let (found, images) = made.map_or((None, [None, None]), |(c, i)| (Some(c), i));
                if crate::trimming::now(cx).is_some() {
                    m.two.clear(window);
                    (m.two.cut, m.two.images, m.two.shown) = (found, images, Some(key));
                } else {
                    images.into_iter().flatten().for_each(|i| _ = window.drop_image(i));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        there
    }

    /// The two frames, each with its name line and its source line over it. `corner` is where this view begins.
    pub(crate) fn two_frames(&self, corner: (f32, f32), cx: &Context<Self>) -> Vec<gpui::AnyElement> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let Some(places) = layout::now(cx).two else { return vec![] };
        let rate = app(cx).read(cx).sequence().settings.rate;
        let at = |r: Rect| div().absolute().left(px(r.x - corner.0)).top(px(r.y - corner.1)).w(px(r.w)).h(px(r.h));
        let sides = self.two.cut.as_ref().map(|c| c.sides.clone()).unwrap_or_default();
        let known = self.two.cut.is_some();
        let mut out = vec![];
        for (i, (place, side)) in places.into_iter().zip(sides).enumerate() {
            if let Some(s) = &side {
                let end = if s.end == End::First { "first frame" } else { "last frame" };
                out.push(
                    at(place.name)
                        .child(
                            z.body
                                .on(h())
                                .size_full()
                                .gap(px(8.))
                                .child(z.body.medium().on(div()).min_w_0().truncate().text_color(t.text).child(SharedString::from(s.name.clone())))
                                .child(div().flex_none().text_color(t.dim).child(end))
                                .child(div().flex_1())
                                .children(s.by.filter(|b| *b != 0).map(|b| z.body.medium().number().on(div()).flex_none().text_color(t.text).child(format!("{b:+}"))))
                                .child(z.body.number().on(div()).flex_none().text_color(t.dim).child(rate.timecode(s.frame))),
                        )
                        .into_any_element(),
                );
                if let Some((from, to)) = s.used {
                    let line = div()
                        .relative()
                        .flex_none()
                        .h(z.h_source)
                        .w_full()
                        .bg(t.line2)
                        .child(div().absolute().top_0().h_full().left(relative(from)).w(relative((to - from).max(0.004))).bg(t.text));
                    let words = z.label.on(div()).truncate().text_color(t.dim).child(SharedString::from(s.words.clone()));
                    out.push(at(place.source).child(v().size_full().gap(px(3.)).child(line).child(words)).into_any_element());
                }
            }
            let image = self.two.images[i].clone();
            let none = known && side.is_none();
            let hand = side.is_some_and(|s| s.by.is_some());
            out.push(
                at(place.frame)
                    .bg(t.black)
                    .when_some(image, |d, image| d.child(canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&image, b, false, px(0.), window)).size_full()))
                    .when(none, |d| {
                        let words = if i == 0 { "Nothing before it" } else { "Nothing after it" };
                        d.flex().items_center().justify_center().child(z.body.on(div()).text_color(t.on_scrim.opacity(0.7)).child(words))
                    })
                    .when(hand, |d| d.child(frame_line(R_CLIP, px(0.), BW_SEL, t.hand)))
                    .into_any_element(),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use vv_core::Command;
    use vv_core::edit::{NewClip, Placement};
    use vv_core::model::Content;
    use vv_engine::{Folders, Session};

    use super::*;

    /// A film of two shots on one track. The source of both grows from black to white over its 100 frames, so that a
    /// picture tells which frame of the source it shows. The first uses 10 to 50, the second 40 to 80.
    fn film(name: &str) -> (Arc<Session>, std::path::PathBuf, [Id; 2]) {
        let dir = std::env::temp_dir().join(format!("vv-two-{name}-{}", std::process::id()));
        let s = Session::new(Folders::inside(&dir));
        let run = |c: Command| s.apply("user", c).unwrap();
        let track = s.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let solid = NewClip { duration: Some(100), ..NewClip::new(Content::Generator { kind: "solid".into() }, 0) };
        let white = run(Command::AddClip { track, clip: Box::new(solid), placement: Placement::Overwrite }).first();
        run(Command::SetParam { clip: white, path: "content.color".into(), value: vv_core::Value::Text("#ffffff".into()) });
        for (frame, value) in [(0, 0.), (99, 100.)] {
            run(Command::SetKey { clip: white, path: "transform.opacity".into(), frame, value: vv_core::Value::Num(value), ease: Some(vv_core::Ease::Linear) });
        }
        run(Command::Nest { ids: vec![white], name: "Rising light".into(), title: false });
        let a = s.project().active().tracks.iter().find_map(|t| t.clips.first()).unwrap().id;
        let trim = |id, edge, to| run(Command::Trim { id, edge, to, ripple: false, linked: true });
        run(Command::CopyClips { ids: vec![a], at: 200, track_delta: 0, placement: Placement::Overwrite });
        let b = s.project().active().find_clip(a).unwrap().0.clips.iter().find(|c| c.start == 200).unwrap().id;
        trim(a, Edge::Start, 10);
        trim(a, Edge::End, 50);
        trim(b, Edge::Start, 240);
        trim(b, Edge::End, 280);
        run(Command::MoveClips { ids: vec![b], delta: -190, track_delta: 0, placement: Placement::Overwrite, linked: true });
        let start = |id| s.project().active().find_clip(id).map(|(_, c)| (c.start, c.end()));
        assert_eq!((start(a), start(b)), (Some((10, 50)), Some((50, 90))));
        (s, dir, [a, b])
    }

    /// The frame of the source that a frame of the film shows, read from how light the picture is.
    fn source_frame(s: &Session, p: &Project, frame: i64) -> i64 {
        let set = &p.active().settings;
        let scale = 32. / set.width as f32;
        let f = s.render_project(p, p.active_sequence, frame, Options { scale, draft: true, transparent: false, sdr_preview: true });
        let c = f.sample(f.width() as f32 / 2., f.height() as f32 / 2.);
        (c[0] as f64 * 99.).round() as i64
    }

    /// The two frames as the window makes them: from [`Session::preview`], with only the picture to see.
    fn frames(s: &Session, t: &Trimming) -> (Cut, [Option<i64>; 2]) {
        let (film, _) = s.preview(&t.edits).unwrap();
        let c = cut(&film, t).unwrap();
        let film = alone(&film, t.clip);
        let shown = [0, 1].map(|i| c.sides[i].as_ref().map(|x| source_frame(s, &film, x.frame)));
        (c, shown)
    }

    fn near(a: [Option<i64>; 2], b: [Option<i64>; 2]) -> bool {
        a.iter().zip(b).all(|(a, b)| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() <= 1,
            (a, b) => *a == b,
        })
    }

    #[test]
    fn a_drag_shows_the_right_frames_of_both_sources_until_it_ends() {
        let (s, dir, [a, b]) = film("drag");
        let before = s.project().active().clone();
        let try_it = |edits: Vec<Command>| {
            let (after, _) = s.preview(&edits).unwrap();
            // As the timeline tells it for edits that the film does not hold yet.
            Trimming { edits: edits.clone(), ..Trimming::of(&edits, &before, after.active()).unwrap() }
        };
        // Nothing moved: the last frame of the first shot is 49 of its source, the first of the second is 40.
        let still = try_it(vec![Command::Roll { left: a, to: 50, linked: true }]);
        let (c, shown) = frames(&s, &still);
        assert!(near(shown, [Some(49), Some(40)]), "{shown:?}");
        assert_eq!((c.frame, still.by), (Some(50), 0));

        let roll = try_it(vec![Command::Roll { left: a, to: 58, linked: true }]);
        let (c, shown) = frames(&s, &roll);
        assert!(near(shown, [Some(57), Some(48)]), "{shown:?}");
        assert_eq!((c.frame, c.sides.map(|s| s.map(|s| (s.end, s.frame, s.by)))), (Some(58), [Some((End::Last, 57, Some(8))), Some((End::First, 58, Some(8)))]));
        assert_eq!(s.project().active().find_clip(a).unwrap().1.end(), 50, "trying does not touch the film");

        let shorter = try_it(vec![Command::Trim { id: a, edge: Edge::End, to: 30, ripple: false, linked: true }]);
        let (c, shown) = frames(&s, &shorter);
        assert!(near(shown, [Some(29), Some(40)]), "the next shot stands still: {shown:?}");
        assert_eq!(c.frame, Some(29), "the time row and the name line say the same");
        assert_eq!(c.sides.map(|s| s.unwrap().by), [Some(-20), None]);

        let head = try_it(vec![Command::Trim { id: b, edge: Edge::Start, to: 60, ripple: true, linked: true }]);
        assert!(near(frames(&s, &head).1, [Some(49), Some(50)]));

        let rate = s.project().active().settings.rate;
        let slip = try_it(vec![Command::Slip { id: b, seconds: rate.seconds(5), linked: true }]);
        let (c, shown) = frames(&s, &slip);
        assert!(near(shown, [Some(45), Some(84)]), "both ends of the one shot: {shown:?}");
        assert_eq!((c.frame, slip.by), (None, 5), "a slip moves no cut");

        // The same while the drag runs on the film itself. When it ends there is nothing left to show.
        s.begin_gesture("Trim");
        let edits = [Command::Trim { id: a, edge: Edge::End, to: 45, ripple: false, linked: true }];
        s.gesture(&edits).unwrap();
        let live = Trimming::of(&edits, &before, s.project().active()).unwrap();
        assert!(live.edits.is_empty() && near(frames(&s, &live).1, [Some(44), Some(40)]));
        s.cancel_gesture();
        assert_eq!(s.project().active().find_clip(a).unwrap().1.end(), 50);
        drop(s);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_source_line_says_what_is_left() {
        let (s, dir, [a, b]) = film("words");
        let p = s.project();
        let fps = p.active().settings.rate.fps();
        let trim = |clip, edge| cut(&p, &Trimming { kind: Kind::Trim { edge, ripple: false }, clip, by: 0, edits: vec![] }).unwrap().sides;
        let [left, right] = trim(a, Edge::End).map(Option::unwrap);
        assert_eq!((left.name.as_str(), left.end), ("Rising light", End::Last));
        let used = left.used.unwrap();
        assert!((used.0 - 0.1).abs() < 0.01 && (used.1 - 0.5).abs() < 0.01, "{used:?}");
        assert_eq!(left.words, format!("{} of this clip left after it", seconds(50. / fps)));
        assert_eq!(right.words, format!("Starts {} into its clip", seconds(40. / fps)));
        // At the ends of the film there is nothing beside the clip.
        assert!(trim(a, Edge::Start)[0].is_none() && trim(b, Edge::End)[1].is_none());
        assert_eq!([0.04, 1.5, 9.1, 12.4, 80.].map(seconds), ["0 s", "1.5 s", "9 s", "12 s", "1 min 20 s"]);
        drop(s);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_title_over_the_cut_does_not_hide_it() {
        let (s, dir, [a, _]) = film("title");
        let sequence = s.project().active_sequence;
        let top = s.apply("user", Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: Some(TrackRole::Title) }).unwrap().first();
        let solid = NewClip { duration: Some(100), ..NewClip::new(Content::Generator { kind: "solid".into() }, 0) };
        let over = s.apply("user", Command::AddClip { track: top, clip: Box::new(solid), placement: Placement::Overwrite }).unwrap().first();
        s.apply("user", Command::SetParam { clip: over, path: "content.color".into(), value: vv_core::Value::Text("#ffffff".into()) }).unwrap();
        let p = s.project();
        assert_eq!(source_frame(&s, &p, 29), 99, "the title covers the film");
        assert!((source_frame(&s, &alone(&p, a), 29) - 29).abs() <= 1);
        assert_eq!(source_frame(&s, &alone(&p, over), 29), 99, "a title that is trimmed itself is seen in the film");
        drop(s);
        std::fs::remove_dir_all(&dir).ok();
    }
}
