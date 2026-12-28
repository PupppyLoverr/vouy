//! The clips under the playhead as layers, and the commands that change their order. Nothing here needs a window.

use vv_core::edit::Placement;
use vv_core::model::{Clip, Content, MaskShape, Sequence, TrackKind};
use vv_core::{Command, Id};

/// Track and clip of every layer at a frame, the topmost first. Captions lie above all pictures.
pub fn layers(s: &Sequence, frame: i64) -> Vec<(Id, Id)> {
    let of = |kind| s.tracks_of(kind).filter_map(|t| t.clip_at(frame).map(|c| (t.id, c.id))).collect::<Vec<_>>();
    let mut out = of(TrackKind::Caption);
    out.reverse();
    out.extend(of(TrackKind::Video).into_iter().rev());
    out
}

/// The commands that put layer `from` into the gap before layer `to`, both counted from the top. A track that holds nothing
/// else moves as it is. Otherwise the clip gets a track of its own there, so that nothing else in the film changes.
pub fn reorder(s: &Sequence, list: &[(Id, Id)], from: usize, to: usize) -> Vec<Command> {
    let tracks: Vec<Id> = s.tracks_of(TrackKind::Video).map(|t| t.id).collect();
    let slot = |id: Id| tracks.iter().position(|t| *t == id);
    let Some(&(track, clip)) = list.get(from) else { return vec![] };
    let Some(own) = slot(track) else { return vec![] };
    // Among the pictures, counted from the bottom: the new place is right above the layer that is below the gap.
    let new = match list.get(to).and_then(|l| slot(l.0)) {
        Some(below) => below + 1,
        None if to >= list.len() => list.iter().rev().find_map(|l| slot(l.0)).unwrap_or(0),
        None => tracks.len(),
    };
    if to == from || to == from + 1 {
        return vec![];
    }
    if s.track(track).is_some_and(|t| t.clips.len() == 1) {
        let index = if own < new { new - 1 } else { new };
        return if index == own { vec![] } else { vec![Command::MoveTrack { id: track, index }] };
    }
    let own = if own >= new { own + 1 } else { own };
    vec![
        Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: None, index: Some(new), role: None },
        Command::MoveClips { ids: vec![clip], delta: 0, track_delta: new as i32 - own as i32, placement: Placement::Overwrite, linked: false },
    ]
}

/// Whether a clip hangs on another one, directly or through others.
pub fn follows(s: &Sequence, clip: Id, on: Id) -> bool {
    let mut at = Some(clip);
    for _ in 0..64 {
        let Some(id) = at else { return false };
        if id == on {
            return true;
        }
        at = s.find_clip(id).and_then(|(_, c)| c.parent);
    }
    false
}

/// The clips another one may follow: pictures that share time with it and do not hang on it already.
pub fn parents(s: &Sequence, clip: Id) -> Vec<(Id, String)> {
    let Some((_, c)) = s.find_clip(clip) else { return vec![] };
    s.tracks_of(TrackKind::Video)
        .rev()
        .flat_map(|t| t.clips.iter())
        .filter(|o| o.start < c.end() && c.start < o.end() && !matches!(o.content, Content::Camera | Content::Adjustment) && !follows(s, o.id, clip))
        .map(|o| (o.id, o.name.clone()))
        .collect()
}

/// The mask that takes its shape from another clip, and that clip.
pub fn matte(c: &Clip) -> Option<(Id, Id, bool, bool)> {
    c.masks.iter().find_map(|m| match m.shape {
        MaskShape::Matte { clip, luma } => Some((m.id, clip, luma, m.invert)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use vv_core::edit::{ClipPatch, NewClip};
    use vv_core::{Editor, Project};

    use super::*;

    /// Three tracks with a clip each at frame 0, and one more clip on the lowest.
    fn sample() -> (Editor, Vec<Id>) {
        let mut e = Editor::new(Project::new("test"));
        let sequence = e.project().active_sequence;
        while e.project().active().tracks_of(TrackKind::Video).count() < 3 {
            e.apply(Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap();
        }
        let tracks: Vec<Id> = e.project().active().tracks_of(TrackKind::Video).map(|t| t.id).collect();
        let mut add = |track, at| {
            let mut c = NewClip::new(Content::Generator { kind: "solid".into() }, at);
            c.duration = Some(50);
            e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().first()
        };
        let ids = vec![add(tracks[0], 0), add(tracks[1], 0), add(tracks[2], 0), add(tracks[0], 100)];
        (e, ids)
    }

    fn order(e: &Editor) -> Vec<Id> {
        layers(e.project().active(), 10).into_iter().map(|l| l.1).collect()
    }

    fn drag(e: &mut Editor, from: usize, to: usize) -> usize {
        let p = e.project().clone();
        let list = reorder(p.active(), &layers(p.active(), 10), from, to);
        for c in &list {
            e.apply(c.clone()).unwrap();
        }
        list.len()
    }

    #[test]
    fn the_topmost_layer_comes_first() {
        let (e, c) = sample();
        assert_eq!(order(&e), [c[2], c[1], c[0]]);
        assert_eq!(layers(e.project().active(), 120).len(), 1);
    }

    #[test]
    fn a_track_with_one_clip_moves_as_a_whole() {
        let (mut e, c) = sample();
        assert_eq!(drag(&mut e, 0, 2), 1);
        assert_eq!(order(&e), [c[1], c[2], c[0]]);
        assert_eq!(drag(&mut e, 0, 3), 1);
        assert_eq!(order(&e), [c[2], c[0], c[1]]);
        assert_eq!(drag(&mut e, 2, 0), 1);
        assert_eq!(order(&e), [c[1], c[2], c[0]]);
        assert_eq!(drag(&mut e, 1, 1) + drag(&mut e, 1, 2), 0);
    }

    #[test]
    fn a_clip_that_shares_its_track_gets_a_new_one() {
        let (mut e, c) = sample();
        assert_eq!(drag(&mut e, 2, 0), 2);
        assert_eq!(order(&e), [c[0], c[2], c[1]]);
        let s = e.project().active();
        assert_eq!(s.tracks_of(TrackKind::Video).count(), 4);
        assert_eq!(s.find_clip(c[3]).unwrap().0.id, s.tracks_of(TrackKind::Video).next().unwrap().id, "the other clip stays where it was");
        // To the very bottom, from a shared track.
        let (mut e, c) = sample();
        let track = e.project().active().tracks_of(TrackKind::Video).nth(2).unwrap().id;
        let mut n = NewClip::new(Content::Null, 100);
        n.duration = Some(10);
        e.apply(Command::AddClip { track, clip: Box::new(n), placement: Placement::Overwrite }).unwrap();
        assert_eq!(drag(&mut e, 0, 3), 2);
        assert_eq!(order(&e), [c[1], c[0], c[2]]);
    }

    #[test]
    fn nobody_follows_himself() {
        let (mut e, c) = sample();
        e.apply(Command::UpdateClips { ids: vec![c[0]], patch: Box::new(ClipPatch { parent: Some(c[1]), ..Default::default() }) }).unwrap();
        let s = e.project().active();
        assert!(follows(s, c[0], c[1]) && !follows(s, c[1], c[0]));
        let names = |id| parents(s, id).into_iter().map(|p| p.0).collect::<Vec<_>>();
        assert_eq!(names(c[1]), [c[2]]);
        assert_eq!(names(c[0]), [c[2], c[1]]);
    }

    #[test]
    fn mattes_are_found() {
        let (mut e, c) = sample();
        let shape = MaskShape::Matte { clip: c[2], luma: true };
        let id = e.apply(Command::AddMask { clip: c[0], shape, params: Default::default(), patch: Default::default() }).unwrap().first();
        assert_eq!(matte(e.project().active().find_clip(c[0]).unwrap().1), Some((id, c[2], true, false)));
        assert_eq!(matte(e.project().active().find_clip(c[1]).unwrap().1), None);
    }
}
