//! Finds a clip again without looking through the film. A page of settings asks for the same clips some hundred times,
//! and a long film has thousands, which may all be selected.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use vv_core::Id;
use vv_core::model::{Clip, Sequence, Track};

thread_local! {
    /// Where a clip was found last: its track and its place there.
    static PLACES: RefCell<HashMap<(Id, Id), (usize, usize)>> = RefCell::default();
}

pub fn find_clip(s: &Sequence, id: Id) -> Option<(&Arc<Track>, &Arc<Clip>)> {
    let key = (s.id, id);
    let at = |(t, c): (usize, usize)| {
        let track = s.tracks.get(t)?;
        track.clips.get(c).filter(|c| c.id == id).map(|c| (track, c))
    };
    if let Some(found) = PLACES.with_borrow(|p| p.get(&key).copied()).and_then(at) {
        return Some(found);
    }
    // Who asks for one clip that has moved asks for its neighbours next, so all places are noted in one go.
    let places = || s.tracks.iter().enumerate().flat_map(|(t, track)| track.clips.iter().enumerate().map(move |(c, clip)| (clip.id, (t, c))));
    let place = places().find(|p| p.0 == id)?.1;
    PLACES.with_borrow_mut(|p| {
        if p.len() > 50_000 {
            p.clear();
        }
        p.extend(places().map(|(clip, place)| ((s.id, clip), place)));
    });
    at(place)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::{NewClip, Placement};
    use vv_core::{Command, Content, Editor, Project, TrackKind};

    #[test]
    fn a_clip_is_found_where_it_is_now() {
        let mut e = Editor::new(Project::new("Test"));
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let mut add = |start: i64| {
            let mut c = NewClip::new(Content::Null, start);
            c.duration = Some(10);
            e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0]
        };
        let (a, b) = (add(0), add(20));
        assert_eq!(find_clip(e.project().active(), b).unwrap().1.start, 20);
        e.apply(Command::RemoveClips { ids: vec![a], ripple: false, linked: true }).unwrap();
        assert_eq!(find_clip(e.project().active(), b).unwrap().1.start, 20, "it stands at another place of the track now");
        assert!(find_clip(e.project().active(), a).is_none());
    }
}
