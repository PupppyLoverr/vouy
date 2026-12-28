//! Tells the bottom line what a drag has in hand, and which keys change it while it runs.

use gpui::App;
use vv_core::Id;
use vv_core::edit::Edge;
use vv_core::model::Sequence;

use super::drag::{Doing, Drag};
use crate::state::Dragged;
use crate::hand::{self, Hand, Take, key};
use crate::prefs;
use crate::timeline::tools::Act;
use crate::trimming;

const CTRL: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
pub(super) const KEYFRAME: &str = if cfg!(target_os = "macos") { "Cmd click for a keyframe" } else { "Ctrl click for a keyframe" };
const MOVE: &[Take] = &[key("Alt", "copy"), key(CTRL, "insert"), key("Shift", "only the track")];
/// Two linked clips: their keys with snapping on and with snapping off.
const LINKED: [&[Take]; 2] = [&[key("Alt", "only this clip"), key(CTRL, "without snapping")], &[key("Alt", "only this clip"), key(CTRL, "with snapping")]];
const ALONE: [&[Take]; 2] = [&[key(CTRL, "without snapping")], &[key(CTRL, "with snapping")]];
const POINT: [&[Take]; 2] = [&[key("Shift", "only the level"), key(CTRL, "without snapping")], &[key("Shift", "only the level"), key(CTRL, "with snapping")]];
const FOOTAGE: &[Take] = &[key(CTRL, "insert"), key("Alt", "swap the footage of a clip")];
const DRAWN: &[Take] = &[key(CTRL, "insert")];
const SLIP: &[Take] = &[key("Alt", "only this clip")];

/// The words and the keys of a drag, or nothing for one that takes nothing in hand. `linked` is true when a picture or
/// a sound goes with the clip.
fn words(doing: &Doing, clips: usize, linked: bool, snapping: bool) -> Option<(Hand, &'static [Take])> {
    let snap = usize::from(!snapping);
    let say = |s: &'static str, keys| Some((Hand::Other(s.into()), keys));
    let act = match doing {
        Doing::Act(act) => act,
        Doing::Marker { .. } => return say("Moving a marker", ALONE[snap]),
        Doing::Mark { out } => return say(if *out { "Moving Out" } else { "Moving In" }, ALONE[snap]),
        Doing::Scrub => return None,
    };
    // A trim of a picture has its own words in the bottom line. These are for a sound without one.
    let keys = if linked { LINKED } else { ALONE }[snap];
    match act {
        Act::Move { .. } => Some((Hand::Moving { clips }, MOVE)),
        Act::Trim { ripple: true, .. } => say("Trim, the rest follows", keys),
        Act::Trim { .. } => say("Trim, the rest stays", keys),
        Act::Roll { .. } => say("Roll, only this cut moves", keys),
        Act::Slide { .. } => say("Slide, the clip moves between its neighbours", keys),
        Act::Slip { .. } => say("Slip, the clip shows another part", if linked { SLIP } else { &[] }),
        Act::Fade { .. } => say("Changing a fade", ALONE[snap]),
        Act::Volume { .. } => say("Changing the level", &[]),
        Act::Point { .. } => say("Moving a keyframe of the level", POINT[snap]),
        Act::Transition { .. } => say("Changing how long a transition is", &[]),
        Act::Range => say("Marking a part", ALONE[snap]),
        _ => None,
    }
}

/// A drag has begun to move.
pub(super) fn begins(d: &Drag, cx: &mut App) {
    let clip = match &d.doing {
        Doing::Act(Act::Trim { clip, .. } | Act::Slip { clip } | Act::Slide { clip } | Act::Roll { left: clip }) => Some(*clip),
        _ => None,
    };
    let linked = clip.and_then(|id| d.base.find_clip(id)).is_some_and(|(_, c)| c.link.is_some());
    if let Some((hand, keys)) = words(&d.doing, d.ids.len().max(1), linked, prefs::get(cx).snapping) {
        hand::set(Some(hand), keys, cx);
    }
}

/// Something from another part of the window, or from outside, is over the lanes.
pub(super) fn holds(what: &Dragged, swaps: bool, cx: &mut App) {
    let (words, keys) = match what {
        _ if swaps => ("Swapping the footage of this clip", FOOTAGE),
        Dragged::Media(_) | Dragged::Part { .. } => ("Adding to the film", FOOTAGE),
        Dragged::Generator { .. } => ("Adding to the film", DRAWN),
        Dragged::Transition { .. } => ("Drop it on one half of a clip, for its start or its end", &[][..]),
        Dragged::Effect { .. } | Dragged::Other { on_clip: true, .. } => ("Drop it on a clip", &[][..]),
        Dragged::Other { .. } => ("Adding to the film", &[][..]),
    };
    hand::set(Some(Hand::Other(words.into())), keys, cx);
}

/// Why the drag can go no further, for the bottom line.
pub(super) fn stops(why: Option<String>, cx: &mut App) {
    hand::stop(why.map(Into::into), cx);
}

/// An end of a clip was clicked.
pub(super) fn end(s: &Sequence, clip: Id, edge: Edge, cx: &mut App) {
    let Some((_, c)) = s.find_clip(clip) else { return };
    trimming::set_end(Some((clip, edge)), cx);
    let name = crate::names::clip_name(&crate::state::app(cx).read(cx).project, c);
    hand::set(Some(Hand::End { clip: name.into(), start: edge == Edge::Start }), &[], cx);
}

/// No end is selected any more.
pub(super) fn no_end(cx: &mut App) {
    if trimming::end(cx).is_some() {
        trimming::set_end(None, cx);
        if matches!(hand::now(cx), Some(Hand::End { .. })) {
            hand::set(None, &[], cx);
        }
    }
}

/// It is over, or was given up.
pub(super) fn ends(cx: &mut App) {
    hand::set(None, &[], cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_names_only_keys_that_act() {
        let keys = |act: Act, linked, snapping| {
            let take = words(&Doing::Act(act), 2, linked, snapping).map(|w| w.1).unwrap_or_default();
            take.iter().map(|k| if let Take::Key(k, act) = k { format!("{k} {act}") } else { String::new() }).collect::<Vec<_>>().join(", ")
        };
        let trim = || Act::Trim { clip: 1, edge: Edge::End, ripple: false };
        assert_eq!(keys(trim(), true, true), format!("Alt only this clip, {CTRL} without snapping"));
        assert_eq!(keys(trim(), false, false), format!("{CTRL} with snapping"));
        assert_eq!(keys(Act::Slip { clip: 1 }, false, true), "", "a slip does not snap, and nothing goes with the clip");
        assert_eq!(keys(Act::Volume { clip: 1 }, true, true), "");
        assert_eq!(keys(Act::Point { clip: 1, at: 5, fresh: false }, false, true), format!("Shift only the level, {CTRL} without snapping"));
        assert_eq!(words(&Doing::Act(Act::Move { clip: 1 }), 2, false, true).unwrap().0, Hand::Moving { clips: 2 });
        assert_eq!(words(&Doing::Act(Act::Box), 0, false, true), None);
        assert_eq!(words(&Doing::Scrub, 0, false, true), None);
    }
}
