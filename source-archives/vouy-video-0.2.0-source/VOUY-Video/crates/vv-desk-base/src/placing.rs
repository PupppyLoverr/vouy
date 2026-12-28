//! Where a sound lands on the timeline.

use vv_core::model::{Project, Sequence, TrackKind};
use vv_core::{Id, Rate};

use crate::state::Coming;

/// Where a sound begins so that its loud moment is at `at`. Returns the start and how much of the beginning is left out.
pub fn lead_in(at: i64, hit: f64, rate: Rate) -> (i64, f64) {
    let lead = rate.frames(hit);
    if at >= lead { (at - lead, 0.) } else { (0, rate.seconds(lead - at)) }
}

/// The first unlocked track of a kind with nothing in the way.
pub fn free(s: &Sequence, kind: TrackKind, from: i64, to: i64) -> Option<Id> {
    s.tracks_of(kind).find(|t| !t.locked && !t.clips.iter().any(|c| c.start < to && c.end() > from)).map(|t| t.id)
}

/// Where a sound of `seconds` lands, to show it while it is fetched or composed. `first` is the track that is tried
/// before the others.
pub fn coming_sound(p: &Project, label: String, seconds: f64, at: i64, hit: f64, first: Option<Id>) -> Coming {
    let s = p.active();
    let rate = s.settings.rate;
    let (start, src_in) = lead_in(at, hit, rate);
    let frames = rate.frames(seconds - src_in).max(1);
    let wanted = first.filter(|id| s.track(*id).is_some_and(|t| t.kind == TrackKind::Audio && !t.locked && t.is_free(start, start + frames, &[])));
    Coming { label, kind: TrackKind::Audio, track: wanted.or_else(|| free(s, TrackKind::Audio, start, start + frames)), start, frames }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loud_moment_lands_on_the_playhead() {
        let r = Rate::new(25, 1);
        assert_eq!(lead_in(100, 0.4, r), (90, 0.));
        let (start, cut) = lead_in(4, 0.4, r);
        assert_eq!(start, 0);
        assert!((cut - 0.24).abs() < 1e-9);
    }
}
