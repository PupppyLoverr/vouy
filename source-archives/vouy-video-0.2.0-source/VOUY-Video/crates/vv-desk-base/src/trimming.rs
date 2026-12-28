//! What a hand trims on the timeline now. While there is a value here, the picture shows the two frames of the cut
//! (`docs/design.md`, 3.2 and 5.7).
//!
//! A trim, roll, slip or slide that goes through [`AppState::slide`] sets the value by itself and takes it away when
//! the drag ends. What trims in another way says so with [`set`], and a key that trims with [`for_a_moment`].

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Global, SharedString};
use vv_core::edit::Edge;
use vv_core::model::{Sequence, TrackKind};
use vv_core::{Command, Id};

use crate::state::app;

/// So long the two frames stay after the last key that trimmed.
pub const HOLD: Duration = Duration::from_millis(800);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Trim { edge: Edge, ripple: bool },
    Roll,
    Slip,
    Slide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trimming {
    pub kind: Kind,
    /// The clip in the hand, always one on a picture track. Of a roll it is the clip before the cut.
    pub clip: Id,
    /// How far it went, in frames of the sequence. Later is positive; of a slip, later in the source.
    pub by: i64,
    /// Edits that the film does not hold yet. Empty while a drag runs on the film itself.
    pub edits: Vec<Command>,
}

impl Trimming {
    /// What these edits trim, or nothing when they are no trim or touch only sound or captions. `before` is the
    /// sequence as it was when the hand took the clip, `after` the one with the edits in it.
    pub fn of(edits: &[Command], before: &Sequence, after: &Sequence) -> Option<Self> {
        let (kind, id, linked) = edits.iter().find_map(|c| match c {
            Command::Trim { id, edge, ripple, linked, .. } => Some((Kind::Trim { edge: *edge, ripple: *ripple }, *id, *linked)),
            Command::Roll { left, linked, .. } => Some((Kind::Roll, *left, *linked)),
            Command::Slip { id, linked, .. } => Some((Kind::Slip, *id, *linked)),
            Command::Slide { id, linked, .. } => Some((Kind::Slide, *id, *linked)),
            _ => None,
        })?;
        let clip = picture_of(after, id, linked)?;
        let (was, is) = (before.find_clip(clip)?.1, after.find_clip(clip)?.1);
        let by = match kind {
            Kind::Trim { edge: Edge::Start, .. } => was.duration - is.duration,
            Kind::Trim { edge: Edge::End, .. } | Kind::Roll => is.duration - was.duration,
            Kind::Slip => after.settings.rate.frames(is.src_in - was.src_in),
            Kind::Slide => is.start - was.start,
        };
        Some(Self { kind, clip, by, edits: vec![] })
    }

    /// The frame of the cut in the hand. A slip moves no cut.
    pub fn cut(&self, sequence: &Sequence) -> Option<i64> {
        let c = sequence.find_clip(self.clip)?.1;
        match self.kind {
            Kind::Trim { edge: Edge::Start, .. } | Kind::Slide => Some(c.start),
            Kind::Trim { edge: Edge::End, .. } | Kind::Roll => Some(c.end()),
            Kind::Slip => None,
        }
    }
}

/// The clip itself when it is a picture, or the picture that goes with a sound.
fn picture_of(sequence: &Sequence, id: Id, linked: bool) -> Option<Id> {
    let (track, clip) = sequence.find_clip(id)?;
    if track.kind == TrackKind::Video {
        return Some(id);
    }
    let link = clip.link.filter(|_| linked && track.kind == TrackKind::Audio)?;
    sequence.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).find(|c| c.link == Some(link)).map(|c| c.id)
}

#[derive(Default)]
struct Hand {
    now: Option<Trimming>,
    before: Option<Arc<Sequence>>,
    /// Counts the values, so that the end of one never takes a later one away.
    turn: u64,
    /// The end of a clip that was clicked. The keys that move a clip trim it.
    end: Option<(Id, Edge)>,
}

impl Global for Hand {}

impl Hand {
    fn put(&mut self, value: Option<Trimming>) {
        self.now = value;
        self.turn += 1;
    }

    /// Follows the drag that runs on `film`, or its end.
    fn follow(&mut self, edits: Option<&[Command]>, film: &Sequence) {
        self.put(edits.zip(self.before.as_deref()).and_then(|(e, before)| Trimming::of(e, before, film)));
        if edits.is_none() {
            self.before = None;
        }
    }
}

/// What is trimmed now.
pub fn now(cx: &App) -> Option<&Trimming> {
    cx.try_global::<Hand>()?.now.as_ref()
}

/// Says what is trimmed, or that nothing is any more. Not from inside an update of the state.
pub fn set(value: Option<Trimming>, cx: &mut App) {
    let two = value.is_some();
    cx.default_global::<Hand>().put(value);
    app(cx).update(cx, |s, cx| {
        s.set_two(two, cx);
        cx.notify();
    });
}

/// Shows the two frames until [`HOLD`] after the last call, for the keys that trim.
pub fn for_a_moment(value: Trimming, cx: &mut App) {
    set(Some(value), cx);
    let turn = cx.global::<Hand>().turn;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(HOLD).await;
        cx.update(|cx| {
            if cx.global::<Hand>().turn == turn {
                set(None, cx);
            }
        });
    })
    .detach();
}

/// Says in the bottom line for a moment why a key or a press did nothing.
pub fn holds_it(why: impl Into<SharedString>, cx: &mut App) {
    let why = why.into();
    crate::hand::stop(Some(why.clone()), cx);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(HOLD * 3).await;
        cx.update(|cx| {
            if crate::hand::stopped(cx).is_some_and(|w| *w == why) {
                crate::hand::stop(None, cx);
            }
        });
    })
    .detach();
}

/// The end of a clip that is selected.
pub fn end(cx: &App) -> Option<(Id, Edge)> {
    cx.try_global::<Hand>()?.end
}

/// Selects an end of a clip, or none.
pub fn set_end(end: Option<(Id, Edge)>, cx: &mut App) {
    if self::end(cx) != end {
        cx.default_global::<Hand>().end = end;
        cx.refresh_windows();
    }
}

/// A drag begins on this film. For [`crate::state::AppState::slide`].
pub(crate) fn begin(film: Arc<Sequence>, cx: &mut App) {
    cx.default_global::<Hand>().before = Some(film);
}

/// Follows the drag that runs, or its end. Tells whether there are two frames to show.
pub(crate) fn follow(edits: Option<&[Command]>, film: &Sequence, cx: &mut App) -> bool {
    if edits.is_none() && !cx.has_global::<Hand>() {
        return false;
    }
    let hand = cx.default_global::<Hand>();
    hand.follow(edits, film);
    hand.now.is_some()
}

#[cfg(test)]
mod tests {
    use vv_core::edit::{NewClip, Placement};
    use vv_core::model::Content;
    use vv_engine::{Folders, Session};

    use super::*;

    #[test]
    fn a_trim_is_told_with_its_clip_and_how_far_it_went() {
        let dir = std::env::temp_dir().join(format!("vv-trimming-{}", std::process::id()));
        let s = Session::new(Folders::inside(&dir));
        let track = |kind| s.project().active().tracks_of(kind).next().unwrap().id;
        let (film, sound) = (track(TrackKind::Video), track(TrackKind::Audio));
        let add = |track, start| {
            let clip = NewClip { duration: Some(50), ..NewClip::new(Content::Generator { kind: "solid".into() }, start) };
            s.apply("user", Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap().first()
        };
        let (a, b) = (add(film, 0), add(film, 50));
        let before = s.project().active().clone();
        let try_it = |edits: Vec<Command>| {
            let (after, _) = s.preview(&edits).unwrap();
            let t = Trimming::of(&edits, &before, after.active());
            t.map(|t| (t.kind, t.clip, t.by, t.cut(after.active())))
        };
        let trim = |id, edge, to| vec![Command::Trim { id, edge, to, ripple: false, linked: true }];
        assert_eq!(try_it(trim(a, Edge::End, 42)), Some((Kind::Trim { edge: Edge::End, ripple: false }, a, -8, Some(42))));
        assert_eq!(try_it(trim(b, Edge::Start, 61)), Some((Kind::Trim { edge: Edge::Start, ripple: false }, b, 11, Some(61))));
        // With the rest following, the cut stands still and still moved in the clip.
        let follows = vec![Command::Trim { id: b, edge: Edge::Start, to: 61, ripple: true, linked: true }];
        assert_eq!(try_it(follows).map(|t| t.2), Some(11));
        assert_eq!(try_it(vec![Command::Roll { left: a, to: 57, linked: true }]), Some((Kind::Roll, a, 7, Some(57))));
        assert_eq!(try_it(vec![Command::RemoveClips { ids: vec![a], ripple: false, linked: true }]), None, "no trim");
        // Sound on its own has no frames to show.
        if let Ok(o) = s.apply("user", Command::AddClip {
            track: sound,
            clip: Box::new(NewClip { duration: Some(50), ..NewClip::new(Content::Generator { kind: "tone".into() }, 0) }),
            placement: Placement::Overwrite,
        }) {
            let film = s.project().active().clone();
            assert_eq!(Trimming::of(&trim(o.first(), Edge::End, 40), &film, &film), None);
        }
        // A drag on the film itself: the value follows it and goes with it.
        let mut hand = Hand { before: Some(s.project().active().clone()), ..Default::default() };
        s.begin_gesture("Trim");
        for to in [45, 40] {
            let edits = trim(a, Edge::End, to);
            s.gesture(&edits).unwrap();
            hand.follow(Some(&edits), s.project().active());
            assert_eq!(hand.now.as_ref().map(|t| (t.clip, t.by)), Some((a, to - 50)));
        }
        s.end_gesture();
        hand.follow(None, s.project().active());
        assert_eq!(hand.now, None);
        std::fs::remove_dir_all(&dir).ok();
    }
}
