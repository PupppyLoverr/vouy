//! Picture and sound in step (`docs/design.md`, 5.7): how far linked clips are apart, and what a ripple ran into. The
//! engine says both; here stand the words.

use std::collections::HashMap;

use vv_core::Id;
use vv_core::editor::{InTheWay, Why};
use vv_core::model::Sequence;
use vv_core::query::{self, OutOfStep};

/// "+3", as it stands on the clip.
pub fn word(frames: i64) -> String {
    format!("{}{}", if frames < 0 { "\u{2212}" } else { "+" }, frames.abs())
}

/// The clips that are not in step with what they are linked to.
pub fn out_of_step(s: &Sequence) -> HashMap<Id, OutOfStep> {
    query::out_of_step(s).into_iter().map(|o| (o.clip, o)).collect()
}

/// Why a drag that takes the rest with it goes no further.
pub fn sentence(w: &InTheWay, s: &Sequence) -> String {
    let track = s.track(w.track).map_or("", |t| t.name.as_str());
    match (w.clip, w.why) {
        (None, _) => format!("It stops here, because the start of the film is in the way on {track}"),
        (_, Why::NoRoom) => format!("It stops here, because {} on {track} is in the way", w.name),
        (_, Why::Locked) => format!("It stops here, because {} belongs to a clip that would move, and {track} is locked", w.name),
        (_, Why::Apart) => format!("It stops here, because {} belongs to a clip that would move, and {track} does not move with the others", w.name),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use vv_core::edit::Edge;
    use vv_core::model::{Clip, Content, Project};
    use vv_core::{Command, Editor};

    use super::*;
    use crate::timeline::geometry::tests::{file, sample};

    fn change(s: &mut Sequence, track: usize, clip: usize, f: impl FnOnce(&mut Clip)) {
        f(Arc::make_mut(&mut Arc::make_mut(&mut s.tracks[track]).clips[clip]));
    }

    fn open(s: Sequence) -> Editor {
        let mut p = Project::new("Test");
        let ids: std::collections::BTreeSet<Id> = s.clips().filter_map(|(_, c)| if let Content::Media { media } = c.content { Some(media) } else { None }).collect();
        p.media = ids.into_iter().map(|id| Arc::new(file(id, vv_core::model::MediaKind::Video, 500.))).collect();
        p.active_sequence = s.id;
        p.sequences = vec![Arc::new(s)];
        Editor::new(p)
    }

    /// The first picture and the voice are one shot.
    fn linked(late: i64) -> Sequence {
        let mut s = sample();
        let picture = (*s.tracks[0].clips[0]).clone();
        change(&mut s, 0, 0, |c| c.link = Some(77));
        change(&mut s, 2, 0, |c| (c.link, c.start, c.duration, c.content, c.src_in, c.speed) = (Some(77), late, 50, picture.content.clone(), picture.src_in, picture.speed.clone()));
        s
    }

    #[test]
    fn a_sound_that_slipped_says_by_how_much_and_goes_back() {
        assert!(out_of_step(&linked(0)).is_empty());
        let s = linked(3);
        let (picture, sound) = (s.tracks[0].clips[0].id, s.tracks[2].clips[0].id);
        let all = out_of_step(&s);
        assert_eq!(all.values().map(|o| (o.clip, o.other, o.frames)).collect::<Vec<_>>(), [(sound, picture, 3)]);
        assert_eq!([word(3), word(-2)], ["+3", "\u{2212}2"]);
        let mut e = open(s);
        e.apply(Command::PutInStep { ids: vec![sound] }).unwrap();
        let now = e.project().active();
        assert!(out_of_step(now).is_empty());
        assert_eq!((now.find_clip(sound).unwrap().1.start, now.find_clip(picture).unwrap().1.start), (0, 0), "the sound goes, not the picture");
    }

    #[test]
    fn a_ripple_stops_at_the_clip_in_the_way_and_names_it() {
        // V1: 0..50, 50..100, 120..200. The song under all of it goes from 10 to 45, and on from 60.
        let mut s = sample();
        let mut song = (*s.tracks[2].clips[0]).clone();
        (song.id, song.start, song.duration, song.name, song.link) = (900, 10, 35, "Song".into(), None);
        let mut on = song.clone();
        (on.id, on.start, on.duration) = (901, 60, 100);
        Arc::make_mut(&mut s.tracks[3]).clips = vec![Arc::new(song), Arc::new(on)];
        Arc::make_mut(&mut s.tracks[2]).clips.clear();
        let first = s.tracks[0].clips[0].id;
        let mut e = open(s);
        let out = e.apply(Command::Trim { id: first, edge: Edge::End, to: 20, ripple: true, linked: true }).unwrap();
        let w = &out.blocked[0].clips[0];
        assert_eq!((w.clip, w.stuck, w.room, e.project().active().find_clip(first).unwrap().1.duration), (Some(900), 901, 15, 35), "15 of 30 frames");
        assert!(sentence(w, e.project().active()).starts_with("It stops here, because Song on "));
    }
}
