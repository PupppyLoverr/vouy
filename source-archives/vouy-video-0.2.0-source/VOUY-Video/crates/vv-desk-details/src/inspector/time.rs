//! In, Out and Length of clips, as frames of the film. Out is the last frame that is shown, so Length is Out less In
//! plus one.

use vv_core::edit::Edge;
use vv_core::model::{Clip, Sequence};
use vv_core::{Command, Id};

use super::near::find_clip;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Moment {
    In,
    Out,
    Length,
}

impl Moment {
    pub fn of(self, c: &Clip) -> i64 {
        match self {
            Moment::In => c.start,
            Moment::Out => c.end() - 1,
            Moment::Length => c.duration,
        }
    }

    /// The step in the history.
    pub fn label(self) -> &'static str {
        match self {
            Moment::In => "Change the in point",
            Moment::Out => "Change the out point",
            Moment::Length => "Change the length",
        }
    }
}

/// Trims clips so that this moment of each is `to`. Nothing else in the film moves, and a clip stops at its neighbour
/// and at the end of its footage. Picture and sound that belong together go together.
pub fn trims(s: &Sequence, clips: &[Id], moment: Moment, to: i64) -> Vec<Command> {
    let mut seen = std::collections::HashSet::new();
    clips
        .iter()
        .filter_map(|id| Some(find_clip(s, *id)?.1))
        .filter(|c| c.link.is_none_or(|l| seen.insert(l)))
        .map(|c| {
            let (edge, to) = match moment {
                // At least one frame stays.
                Moment::In => (Edge::Start, to.clamp(0, c.end() - 1)),
                Moment::Out => (Edge::End, to.max(c.start) + 1),
                Moment::Length => (Edge::End, c.start + to.max(1)),
            };
            Command::Trim { id: c.id, edge, to, ripple: false, linked: true }
        })
        .collect()
}

/// The moment of the last clip, and whether the others differ.
pub fn seen(s: &Sequence, clips: &[Id], moment: Moment) -> Option<(i64, bool)> {
    let mut all = clips.iter().filter_map(|id| find_clip(s, *id)).map(|(_, c)| moment.of(c));
    let last = all.next_back()?;
    Some((last, all.any(|m| m != last)))
}

/// What is wrong with a typed In or Out that leaves nothing of a clip: it is a slip of the hand and changes nothing. A
/// drag stops one frame before.
pub fn crossed(s: &Sequence, clips: &[Id], moment: Moment, to: i64) -> Option<&'static str> {
    let mut all = clips.iter().filter_map(|id| find_clip(s, *id)).map(|(_, c)| c);
    match moment {
        Moment::In => all.any(|c| to >= c.end()).then_some("In would lie after Out. Nothing was changed."),
        Moment::Out => all.any(|c| to < c.start).then_some("Out would lie before In. Nothing was changed."),
        Moment::Length => None,
    }
}

/// Whether two of the clips lie on one track.
pub fn one_after_another(s: &Sequence, clips: &[Id]) -> bool {
    let mut seen = std::collections::HashSet::new();
    clips.iter().filter_map(|id| find_clip(s, *id)).any(|(t, _)| !seen.insert(t.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::{NewClip, Placement};
    use vv_core::{Content, Editor, Project, Rate, SequenceSettings, TrackKind};

    /// The clip of picture 01: 00:12:35:12 to 00:12:42:08 at 24 frames a second, 6 seconds and 21 frames long.
    fn sample() -> (Editor, Id, Id) {
        let settings = SequenceSettings { rate: Rate::new(24, 1), ..Default::default() };
        let mut e = Editor::new(Project::with_settings("Test", settings));
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let mut add = |start: i64, long: i64| {
            let mut c = NewClip::new(Content::Generator { kind: "solid".into() }, start);
            c.duration = Some(long);
            e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0]
        };
        let start = (12 * 60 + 35) * 24 + 12;
        let (a, b) = (add(start, 6 * 24 + 21), add(start + 300, 50));
        (e, a, b)
    }

    #[test]
    fn a_typed_out_before_in_is_a_slip() {
        let (e, a, _) = sample();
        let s = e.project().active();
        let c = find_clip(s, a).unwrap().1;
        assert!(crossed(s, &[a], Moment::Out, 10).is_some() && crossed(s, &[a], Moment::Out, c.start - 1).is_some());
        assert!(crossed(s, &[a], Moment::Out, c.start).is_none(), "one frame is left");
        assert!(crossed(s, &[a], Moment::In, c.end()).is_some() && crossed(s, &[a], Moment::In, c.end() - 1).is_none());
        assert!(crossed(s, &[a], Moment::Length, 1).is_none());
    }

    fn read(e: &Editor, id: Id) -> [String; 3] {
        let s = e.project().active();
        [Moment::In, Moment::Out, Moment::Length].map(|m| s.settings.rate.timecode(seen(s, &[id], m).unwrap().0))
    }

    fn set(e: &mut Editor, clips: &[Id], m: Moment, to: i64) {
        let list = trims(e.project().active(), clips, m, to);
        super::super::all_at_once(e, list);
    }

    #[test]
    fn length_is_out_less_in_plus_one() {
        let (e, a, _) = sample();
        assert_eq!(read(&e, a), ["00:12:35:12", "00:12:42:08", "00:00:06:21"]);
        let s = e.project().active();
        let at = |m| seen(s, &[a], m).unwrap().0;
        assert_eq!(at(Moment::Length), at(Moment::Out) - at(Moment::In) + 1);
    }

    #[test]
    fn typed_times_trim_the_clip_and_leave_the_rest() {
        let (mut e, a, b) = sample();
        let first = Moment::In.of(e.project().active().find_clip(a).unwrap().1);
        let next = read(&e, b);
        set(&mut e, &[a], Moment::Out, first + 9);
        assert_eq!(read(&e, a), ["00:12:35:12", "00:12:35:21", "00:00:00:10"]);
        set(&mut e, &[a], Moment::Length, 24);
        assert_eq!(read(&e, a), ["00:12:35:12", "00:12:36:11", "00:00:01:00"]);
        set(&mut e, &[a], Moment::In, first + 12);
        assert_eq!(read(&e, a), ["00:12:36:00", "00:12:36:11", "00:00:00:12"], "the out point stays");
        assert_eq!(read(&e, b), next, "nothing else moves");
        // Past the other end one frame stays.
        set(&mut e, &[a], Moment::In, first + 9999);
        assert_eq!(read(&e, a)[2], "00:00:00:01");
        for _ in 0..4 {
            e.undo();
        }
        assert_eq!(read(&e, a), ["00:12:35:12", "00:12:42:08", "00:00:06:21"], "each was one step");
    }

    #[test]
    fn several_clips_are_mixed_until_one_value_is_set_for_all() {
        let (mut e, a, b) = sample();
        let s = e.project().active().clone();
        assert_eq!(seen(&s, &[a, b], Moment::Length), Some((50, true)));
        assert!(one_after_another(&s, &[a, b]) && !one_after_another(&s, &[a]));
        set(&mut e, &[a, b], Moment::Length, 30);
        let s = e.project().active().clone();
        assert_eq!(seen(&s, &[a, b], Moment::Length), Some((30, false)));
        assert_eq!(seen(&s, &[], Moment::Length), None);
    }
}
