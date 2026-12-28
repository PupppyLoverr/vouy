//! Where things lie in the timeline, for the timeline and for those who need it without it: the rows and their
//! heights, and the range between In and Out.

use vv_core::Id;
use vv_core::model::{Sequence, TrackKind};

/// Room above the first lane, where a drop makes a new track.
pub const HEAD_ROOM: f32 = 26.;
/// Room under the last lane.
pub const FOOT_ROOM: f32 = 40.;
pub const LANE_GAP: f32 = 2.;
/// The gap between pictures and sound.
pub const KIND_GAP: f32 = 8.;
pub const MIN_LANE: f32 = 24.;
pub const MAX_LANE: f32 = 260.;

/// One track on screen, in pixels from the top of all lanes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    pub track: Id,
    pub kind: TrackKind,
    pub top: f32,
    pub height: f32,
}

/// The lanes from top to bottom: captions, pictures with the highest track first, then sound. The second value is the
/// height of everything.
pub fn lanes(s: &Sequence) -> (Vec<Lane>, f32) {
    let mut y = HEAD_ROOM;
    let mut out: Vec<Lane> = Vec::with_capacity(s.tracks.len());
    let upper = s.tracks_of(TrackKind::Caption).rev().chain(s.tracks_of(TrackKind::Video).rev());
    for t in upper.chain(s.tracks_of(TrackKind::Audio)) {
        if t.kind == TrackKind::Audio && out.last().is_some_and(|l| l.kind != TrackKind::Audio) {
            y += KIND_GAP;
        }
        let height = t.height.clamp(MIN_LANE, MAX_LANE);
        out.push(Lane { track: t.id, kind: t.kind, top: y, height });
        y += height + LANE_GAP;
    }
    (out, y + FOOT_ROOM)
}

/// The first and the last lane whose track has a clip.
fn used(s: &Sequence, lanes: &[Lane]) -> Option<(usize, usize)> {
    let has = |l: &Lane| s.track(l.track).is_some_and(|t| !t.clips.is_empty());
    Some((lanes.iter().position(has)?, lanes.iter().rposition(has)?))
}

/// How far to scroll down so that the tracks with clips are seen: the first of them comes right under the head room.
pub fn rows_top(s: &Sequence) -> f32 {
    let (l, _) = lanes(s);
    used(s, &l).map_or(0., |(first, _)| l[first].top - HEAD_ROOM)
}

/// Track heights with which every track that has a clip can be seen in `room` pixels. Only tracks that change are
/// listed. Empty tracks between them become as low as a track can be.
pub fn fit_rows(s: &Sequence, room: f32) -> Vec<(Id, f32)> {
    let (l, _) = lanes(s);
    let Some((first, last)) = used(s, &l) else { return vec![] };
    let span = &l[first..=last];
    let need = l[last].top + l[last].height - l[first].top;
    let free = room - HEAD_ROOM - LANE_GAP;
    if need <= free {
        return vec![];
    }
    let has = |l: &Lane| s.track(l.track).is_some_and(|t| !t.clips.is_empty());
    let gaps = need - span.iter().map(|l| l.height).sum::<f32>();
    let empty = span.iter().filter(|l| !has(l)).count();
    let each = ((free - gaps - empty as f32 * MIN_LANE) / (span.len() - empty) as f32).floor().max(MIN_LANE);
    span.iter().map(|l| (l.track, if has(l) { l.height.min(each) } else { MIN_LANE }, l.height)).filter(|(_, to, from)| to != from).map(|(id, to, _)| (id, to)).collect()
}

/// The range between in and out, open sides reaching to the ends.
pub fn marks(s: &Sequence) -> Option<(i64, i64)> {
    if s.mark_in.is_none() && s.mark_out.is_none() {
        return None;
    }
    Some((s.mark_in.unwrap_or(0), s.mark_out.unwrap_or(s.duration()))).filter(|(a, b)| b > a)
}
