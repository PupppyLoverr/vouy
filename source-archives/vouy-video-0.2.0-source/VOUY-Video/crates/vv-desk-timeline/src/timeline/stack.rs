//! Which lanes the timeline has and how high each is (`docs/design.md`, 5.2 to 5.5 and 5.8). Pure sums: nothing here
//! knows the window, and nothing changes unless what goes in changes.
//!
//! Heights are pixels from the lower edge of the ruler.

use std::collections::HashSet;

use vv_core::Id;
use vv_core::model::{Sequence, TrackKind, TrackRole};

use crate::theme::Sizes;

/// A group with more tracks than this opens with the tracks that are used at that place.
pub const MANY: usize = 12;
/// Between any two lanes as soon as a group is open.
const NARROW: f32 = 4.;
/// So many tracks of a group are seen after it was opened.
const SEEN: usize = 3;

/// A group of tracks, from the top of the timeline to the bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub role: TrackRole,
    /// The tracks from top to bottom, and whether each has a clip.
    pub tracks: Vec<(Id, bool)>,
}

impl Group {
    pub fn of(s: &Sequence) -> Vec<Group> {
        s.groups()
            .into_iter()
            .map(|(role, own)| Group { role, tracks: own.into_iter().map(|i| (s.tracks[i].id, !s.tracks[i].clips.is_empty())).collect() })
            .collect()
    }

    /// The groups while something is dragged: every track stays in the group and the state it had before, so that no
    /// lane jumps under the pointer. A track that is new since then comes in at its own place.
    pub fn during(s: &Sequence, before: &[Group]) -> Vec<Group> {
        let was = |id: Id| before.iter().find_map(|g| Some((g.role, g.tracks.iter().find(|t| t.0 == id)?.1)));
        let now: Vec<(TrackRole, Id, bool)> = s
            .tracks
            .iter()
            .map(|t| match was(t.id) {
                Some((role, used)) => (role, t.id, used),
                None => (t.group(), t.id, true),
            })
            .collect();
        let own = |role: TrackRole| {
            let mut tracks: Vec<(Id, bool)> = now.iter().filter(|t| t.0 == role).map(|t| (t.1, t.2)).collect();
            if role.kind() != TrackKind::Audio {
                tracks.reverse();
            }
            Group { role, tracks }
        };
        TrackRole::ORDER.into_iter().map(own).filter(|g| !g.tracks.is_empty()).collect()
    }

    pub fn has(&self, track: Id) -> bool {
        self.tracks.iter().any(|t| t.0 == track)
    }
}

/// How the tracks of an open group are drawn. "Taller tracks" and "Lower tracks" move it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tall {
    Rows,
    /// The first is large, the others are rows.
    #[default]
    First,
    All,
}

impl Tall {
    /// From the number that is kept with the film.
    pub fn from_kept(step: i8) -> Self {
        match step {
            ..0 => Tall::Rows,
            0 => Tall::First,
            _ => Tall::All,
        }
    }

    pub fn kept(self) -> i8 {
        self as i8 - 1
    }

    pub fn moved(self, taller: bool) -> Self {
        match (self, taller) {
            (Tall::Rows, true) | (Tall::All, false) => Tall::First,
            (_, true) => Tall::All,
            (_, false) => Tall::Rows,
        }
    }
}

/// What the person decided, and the room there is.
pub struct Wish<'a> {
    pub open: &'a dyn Fn(TrackRole) -> bool,
    pub tall: &'a dyn Fn(TrackRole) -> Tall,
    /// Tracks of open groups that are not drawn, because they are not used at the place where the group was opened.
    pub left_out: &'a HashSet<Id>,
    /// An empty track something is dragged over.
    pub over: Option<Id>,
    /// The height of the whole timeline with its ruler.
    pub height: f32,
    pub sizes: &'a Sizes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// All tracks of a folded group in one lane. A `line` is the low form.
    Folded { role: TrackRole, line: bool },
    /// The name of an open group.
    Head { role: TrackRole },
    Track { role: TrackRole, track: Id, large: bool },
    /// Neighbours without a clip, drawn as one lane. `track` is the first of them.
    Empty { role: TrackRole, track: Id, count: usize },
    /// The last row of an open group that leaves some tracks out.
    More { role: TrackRole, count: usize },
}

impl Row {
    pub fn role(self) -> TrackRole {
        match self {
            Row::Folded { role, .. } | Row::Head { role } | Row::Track { role, .. } | Row::Empty { role, .. } | Row::More { role, .. } => role,
        }
    }

    /// The one track this lane belongs to.
    pub fn track(self) -> Option<Id> {
        match self {
            Row::Track { track, .. } | Row::Empty { track, .. } => Some(track),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    pub row: Row,
    pub top: f32,
    pub height: f32,
}

impl Lane {
    pub fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

/// All lanes from top to bottom.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stack {
    pub lanes: Vec<Lane>,
    /// From the ruler to the end of the last lane.
    pub height: f32,
}

/// The large height of a lane of this kind.
pub fn large(role: TrackRole, z: &Sizes) -> f32 {
    f32::from(match role {
        TrackRole::Caption => z.h_t_caption,
        TrackRole::Title => z.h_t_title,
        TrackRole::Look => z.h_t_look,
        TrackRole::Picture => z.h_t_picture,
        TrackRole::Voice => z.h_t_voice,
        TrackRole::Music => z.h_t_music,
        TrackRole::Sound => z.h_t_sound,
    })
}

/// The order in which folded groups become lines while there is not enough room.
const GIVES_WAY: [TrackRole; 7] =
    [TrackRole::Sound, TrackRole::Music, TrackRole::Look, TrackRole::Caption, TrackRole::Title, TrackRole::Voice, TrackRole::Picture];

/// Which of the folded groups are lines while none is open.
fn lines(roles: &[TrackRole], height: f32, z: &Sizes) -> Vec<TrackRole> {
    let (gap, line) = (f32::from(z.gap_track), f32::from(z.h_t_fold));
    let mut need = f32::from(z.h_ruler) + roles.iter().map(|r| gap + large(*r, z)).sum::<f32>();
    let mut out = vec![];
    for r in GIVES_WAY.into_iter().filter(|r| roles.contains(r)) {
        if need <= height {
            break;
        }
        need += line - large(r, z);
        out.push(r);
    }
    out
}

/// The lanes for these groups.
pub fn stack(groups: &[Group], wish: &Wish) -> Stack {
    let z = wish.sizes;
    let (line, row) = (f32::from(z.h_t_fold), f32::from(z.h_t_open));
    let mut out = Stack::default();
    let any_open = groups.iter().any(|g| (wish.open)(g.role));
    let gap = if any_open { NARROW } else { z.gap_track.into() };
    let lines = if any_open { vec![] } else { lines(&groups.iter().map(|g| g.role).collect::<Vec<_>>(), wish.height, z) };
    let mut put = |row: Row, height: f32, joined: bool| {
        let top = out.height + if joined { 0. } else { gap };
        out.lanes.push(Lane { row, top, height });
        out.height = top + height;
    };
    for g in groups {
        let role = g.role;
        if !(wish.open)(role) {
            let line_now = any_open || lines.contains(&role);
            put(Row::Folded { role, line: line_now }, if line_now { line } else { large(role, z) }, false);
            continue;
        }
        put(Row::Head { role }, row, false);
        let tall = (wish.tall)(role);
        let shown: Vec<(Id, bool)> = g.tracks.iter().copied().filter(|t| !wish.left_out.contains(&t.0)).collect();
        let (mut i, mut first) = (0, true);
        let mut joined = true;
        while let Some((track, used)) = shown.get(i).copied() {
            if !used && wish.over != Some(track) {
                let count = shown[i..].iter().take_while(|t| !t.1 && wish.over != Some(t.0)).count();
                put(Row::Empty { role, track, count }, z.h_t_empty.into(), joined);
                i += count;
            } else {
                let is_large = used && (tall == Tall::All || tall == Tall::First && first);
                put(Row::Track { role, track, large: is_large }, if is_large { large(role, z) } else { row }, joined);
                // An empty track that is only open for a drag does not take the large height away from the next one.
                first &= !used;
                i += 1;
            }
            joined = false;
        }
        let count = g.tracks.len() - shown.len();
        if count > 0 {
            put(Row::More { role, count }, row, joined);
        }
    }
    out
}

/// The timeline of a film with nothing in it: three open lanes that wait for footage (5.9).
pub fn blank(z: &Sizes) -> Stack {
    let mut out = Stack::default();
    for role in [TrackRole::Picture, TrackRole::Voice, TrackRole::Music] {
        let top = out.height + f32::from(z.gap_track);
        out.lanes.push(Lane { row: Row::Folded { role, line: false }, top, height: large(role, z) });
        out.height = top + large(role, z);
    }
    out
}

/// The tracks of this group that have no clip from `span.0` up to `span.1`, when the group has so many that only the
/// used ones are shown. `always` leaves them out of a small group as well.
pub fn unused(s: &Sequence, g: &Group, span: (i64, i64), always: bool) -> Vec<Id> {
    if g.tracks.len() <= MANY && !always {
        return vec![];
    }
    let used: HashSet<Id> = s.tracks_used(span.0, span.1).into_iter().map(|i| s.tracks[i].id).collect();
    g.tracks.iter().map(|t| t.0).filter(|t| !used.contains(t)).collect()
}

/// Which groups are open and which of their tracks are left out. It changes when the person opens or folds a group or
/// asks for the tracks that are used, and at no other time: not while the film plays, scrolls or is edited.
#[derive(Default)]
pub struct Opened {
    pub open: Vec<TrackRole>,
    pub left_out: HashSet<Id>,
}

impl Opened {
    /// Takes over what the person opened, and gives back the groups that changed. `here` tells the stretch of the film
    /// whose tracks a group with very many of them shows.
    pub fn take(&mut self, s: &Sequence, groups: &[Group], open: Vec<TrackRole>, here: impl Fn() -> (i64, i64)) -> Vec<TrackRole> {
        let turned: Vec<TrackRole> = TrackRole::ORDER.into_iter().filter(|r| open.contains(r) != self.open.contains(r)).collect();
        for g in groups.iter().filter(|g| turned.contains(&g.role)) {
            self.all(g);
            if open.contains(&g.role) {
                self.left_out.extend(unused(s, g, here(), false));
            }
        }
        self.open = open;
        turned
    }

    /// Of every open group only the tracks that are used in this stretch.
    pub fn used(&mut self, s: &Sequence, groups: &[Group], span: (i64, i64)) {
        self.left_out = groups.iter().filter(|g| self.open.contains(&g.role)).flat_map(|g| unused(s, g, span, true)).collect();
    }

    /// All tracks of a group again.
    pub fn all(&mut self, g: &Group) {
        g.tracks.iter().for_each(|t| _ = self.left_out.remove(&t.0));
    }
}

impl Stack {
    /// The lane at this height. The gap under a lane belongs to it.
    pub fn at(&self, y: f32) -> Option<&Lane> {
        if y < self.lanes.first()?.top || y >= self.height + NARROW {
            return None;
        }
        self.lanes.get(self.lanes.partition_point(|l| l.top <= y).checked_sub(1)?)
    }

    /// The lane in which the clips of this track are seen.
    pub fn of_track(&self, track: Id, groups: &[Group]) -> Option<&Lane> {
        self.lanes.iter().find(|l| matches!(l.row, Row::Track { track: t, .. } if t == track)).or_else(|| {
            let role = groups.iter().find(|g| g.has(track))?.role;
            self.lanes.iter().find(|l| matches!(l.row, Row::Folded { role: r, .. } if r == role))
        })
    }

    /// The first lane of a group and the end of its last one.
    pub fn block(&self, role: TrackRole) -> Option<(Lane, f32)> {
        let own = |l: &&Lane| l.row.role() == role;
        Some((*self.lanes.iter().find(own)?, self.lanes.iter().rev().find(own)?.bottom()))
    }

    /// How far it can scroll in a room of this height, without the ruler.
    pub fn most(&self, room: f32) -> f32 {
        (self.height - room).max(0.)
    }

    /// The heads of open groups with the place where each is drawn: it stays under the ruler while the tracks of its
    /// group pass.
    pub fn heads(&self, scroll: f32) -> impl Iterator<Item = (TrackRole, f32, f32)> + '_ {
        self.lanes.iter().filter(|l| matches!(l.row, Row::Head { .. })).map(move |l| {
            let role = l.row.role();
            let end = self.block(role).map_or(l.bottom(), |b| b.1);
            let at = l.top - scroll;
            (role, if at < 0. { 0_f32.min(end - scroll - l.height) } else { at }, l.height)
        })
    }

    /// The place of a lane after a change of the lanes: a group that was opened or folded keeps its head where it was.
    /// If the head of an opened group is in the lower third of the room, it goes up until three of its tracks are seen.
    pub fn scroll_after(&self, before: &Stack, role: TrackRole, scroll: f32, room: f32) -> f32 {
        let (Some((was, was_end)), Some((head, end))) = (before.block(role), self.block(role)) else { return scroll.min(self.most(room)) };
        // Where it is seen: at its own place, or under the ruler when it sticks there.
        let seen = if was.top < scroll && was_end > scroll { 0. } else { was.top - scroll };
        let mut to = head.top - seen;
        if matches!(head.row, Row::Head { .. }) && !matches!(was.row, Row::Head { .. }) && seen > room * 2. / 3. {
            let third = self.lanes.iter().filter(|l| l.row.role() == role && !matches!(l.row, Row::Head { .. })).nth(SEEN - 1).map_or(end, |l| l.bottom());
            to = to.max(third - room).min(head.top);
        }
        to.clamp(0., self.most(room))
    }

    /// The least scrolling that shows a lane whole, below the head that stays over it.
    pub fn show(&self, lane: &Lane, scroll: f32, room: f32) -> f32 {
        let cover = match lane.row {
            Row::Folded { .. } | Row::Head { .. } => 0.,
            _ => self.block(lane.row.role()).map_or(0., |b| b.0.height),
        };
        scroll.max(lane.bottom() - room).min(lane.top - cover).clamp(0., self.most(room))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TrackRole::*;

    /// The film of the table: Captions 2, Titles 5, Looks 3, Pictures 4 with clips and 2 empty, Voice 2, Music 3, Sound 9.
    fn film() -> Vec<Group> {
        let mut id = 0;
        let mut group = |role, used: usize, empty: usize| Group {
            role,
            tracks: (0..used + empty)
                .map(|i| {
                    id += 1;
                    (id, i < used)
                })
                .collect(),
        };
        vec![group(Caption, 2, 0), group(Title, 5, 0), group(Look, 3, 0), group(Picture, 4, 2), group(Voice, 2, 0), group(Music, 3, 0), group(Sound, 9, 0)]
    }

    fn lay(groups: &[Group], open: &[TrackRole], tall: Tall, height: f32, z: &Sizes) -> Stack {
        stack(groups, &Wish { open: &|r| open.contains(&r), tall: &|_| tall, left_out: &HashSet::new(), over: None, height, sizes: z })
    }

    /// The height with the ruler, as the table counts.
    fn whole(s: &Stack, z: &Sizes) -> f32 {
        f32::from(z.h_ruler) + s.height
    }

    fn is_line(s: &Stack, role: TrackRole) -> bool {
        s.lanes.iter().any(|l| l.row == Row::Folded { role, line: true })
    }

    const BOTH: [Sizes; 2] = [Sizes::NORMAL, Sizes::SMALL];

    #[test]
    fn seven_folded_groups_fit_the_timeline_at_rest() {
        for (z, height) in BOTH.iter().zip([362., 274.]) {
            let s = lay(&film(), &[], Tall::First, z.h_timeline.into(), z);
            assert_eq!(whole(&s, z), height);
            assert_eq!(s.lanes.len(), 7);
            assert_eq!(s.most(f32::from(z.h_timeline) - f32::from(z.h_ruler)), 0., "no scrolling");
            assert!(TrackRole::ORDER.iter().all(|r| !is_line(&s, *r)), "each is drawn large");
        }
    }

    #[test]
    fn in_the_large_picture_all_groups_are_lines() {
        for (z, height) in BOTH.iter().zip([222., 190.]) {
            let s = lay(&film(), &[], Tall::First, z.h_timeline_min.into(), z);
            assert!(TrackRole::ORDER.iter().all(|r| is_line(&s, *r)));
            assert_eq!(whole(&s, z), height);
        }
    }

    #[test]
    fn pictures_open_with_two_empty_tracks() {
        for (z, height, over) in [(&BOTH[0], 410., 38.), (&BOTH[1], 354., 62.)] {
            let s = lay(&film(), &[Picture], Tall::First, z.h_timeline.into(), z);
            assert_eq!(whole(&s, z), height);
            assert_eq!(s.most(f32::from(z.h_timeline - z.h_ruler)), over);
            assert_eq!(s.most(f32::from(z.h_timeline_tall - z.h_ruler)), 0., "it fits the tall height");
            assert!([Caption, Title, Look, Voice, Music, Sound].iter().all(|r| is_line(&s, *r)), "every folded group is a line");
            let empty: Vec<_> = s.lanes.iter().filter(|l| matches!(l.row, Row::Empty { .. })).collect();
            assert!(matches!(empty[..], [Lane { row: Row::Empty { count: 2, .. }, .. }]), "neighbours are one lane");
            let head = s.lanes.iter().position(|l| l.row == Row::Head { role: Picture }).unwrap();
            assert_eq!(s.lanes[head].bottom(), s.lanes[head + 1].top, "the head touches its first track");
            assert_eq!(s.lanes[head + 2].top - s.lanes[head + 1].bottom(), 4.);
        }
    }

    #[test]
    fn two_groups_open_scroll_and_none_folds() {
        for (z, height, rest, tall) in [(&BOTH[0], 490., 118., 70.), (&BOTH[1], 416., 124., 60.)] {
            let s = lay(&film(), &[Picture, Voice], Tall::First, z.h_timeline.into(), z);
            assert_eq!(whole(&s, z), height);
            assert_eq!(s.most(f32::from(z.h_timeline - z.h_ruler)), rest);
            assert_eq!(s.most(f32::from(z.h_timeline_tall - z.h_ruler)), tall);
            assert_eq!(s.lanes.iter().filter(|l| matches!(l.row, Row::Head { .. })).count(), 2);
        }
    }

    #[test]
    fn nine_open_tracks_of_sound() {
        for (z, height, low) in [(&BOTH[0], 488., 478.), (&BOTH[1], 426., 422.)] {
            let s = lay(&film(), &[Sound], Tall::First, z.h_timeline.into(), z);
            assert_eq!(whole(&s, z), height);
            assert_eq!(whole(&lay(&film(), &[Sound], Tall::Rows, 372., z), z), low);
            assert_eq!(s.lanes.iter().filter(|l| matches!(l.row, Row::Track { .. })).count(), 9);
        }
    }

    #[test]
    fn groups_give_way_one_at_a_time_in_their_order() {
        let order = [Sound, Music, Look, Caption, Title, Voice, Picture];
        let count = |height: f32, z: &Sizes| {
            let s = lay(&film(), &[], Tall::First, height, z);
            let n = order.iter().take_while(|r| is_line(&s, **r)).count();
            assert!(order[n..].iter().all(|r| !is_line(&s, *r)), "at {height} they are not the first {n} of the order");
            (n, whole(&s, z))
        };
        // The last height that is enough for so many lines, and the pixel less that takes the next one.
        let normal = [(362., 0), (361., 1), (348., 1), (347., 2), (328., 2), (327., 4), (326., 4), (325., 5), (320., 5), (319., 6), (296., 6), (295., 7), (222., 7)];
        for (height, n) in normal {
            assert_eq!(count(height, &BOTH[0]).0, n, "at {height}");
        }
        for (height, n) in [(274., 0), (273., 1), (268., 1), (267., 2), (258., 2), (257., 6), (244., 6), (243., 7), (190., 7)] {
            assert_eq!(count(height, &BOTH[1]).0, n, "at {height}, small");
        }
        for z in &BOTH {
            for height in 222..=400 {
                assert!(count(height as f32, z).1 <= height as f32, "the rest fits at {height}");
            }
        }
        // With fewer groups the others keep their large height longer.
        let few: Vec<Group> = film().into_iter().filter(|g| [Picture, Voice, Sound].contains(&g.role)).collect();
        assert!(!is_line(&lay(&few, &[], Tall::First, 260., &Sizes::NORMAL), Sound));
    }

    #[test]
    fn the_three_steps_of_track_heights() {
        let z = &Sizes::NORMAL;
        let larges = |tall| {
            let s = lay(&film(), &[Sound], tall, 372., z);
            s.lanes.iter().filter(|l| matches!(l.row, Row::Track { large: true, .. })).count()
        };
        assert_eq!([Tall::Rows, Tall::First, Tall::All].map(larges), [0, 1, 9]);
        assert_eq!(Tall::Rows.moved(true), Tall::First);
        assert_eq!(Tall::First.moved(true), Tall::All);
        assert_eq!(Tall::All.moved(true), Tall::All);
        assert_eq!(Tall::First.moved(false), Tall::Rows);
        for t in [Tall::Rows, Tall::First, Tall::All] {
            assert_eq!(Tall::from_kept(t.kept()), t);
        }
    }

    #[test]
    fn an_empty_track_opens_while_something_is_over_it() {
        let (z, g) = (&Sizes::NORMAL, film());
        let empty = g[3].tracks[4].0;
        let none = HashSet::new();
        let wish = |over| Wish { open: &|r| r == Picture, tall: &|_| Tall::First, left_out: &none, over, height: 372., sizes: z };
        let row = |s: &Stack| s.lanes.iter().find(|l| l.row.track() == Some(empty)).copied().unwrap();
        assert_eq!(row(&stack(&g, &wish(None))).height, 8.);
        let s = stack(&g, &wish(Some(empty)));
        assert_eq!(row(&s).row, Row::Track { role: Picture, track: empty, large: false });
        assert_eq!(row(&s).height, 26.);
        assert!(s.lanes.iter().any(|l| matches!(l.row, Row::Empty { count: 1, .. })), "its neighbour stays low");
    }

    #[test]
    fn many_tracks_open_with_those_used_here() {
        let z = &Sizes::NORMAL;
        let many = vec![Group { role: Picture, tracks: (1..=119).map(|i| (i, true)).collect() }];
        let left_out: HashSet<Id> = (13..=119).collect();
        let s = stack(&many, &Wish { open: &|_| true, tall: &|_| Tall::First, left_out: &left_out, over: None, height: 372., sizes: z });
        assert_eq!(s.lanes.len(), 14);
        assert_eq!(s.lanes.last().unwrap().row, Row::More { role: Picture, count: 107 });
    }

    #[test]
    fn the_head_of_an_open_group_stays_until_its_last_track_has_passed() {
        let z = &Sizes::NORMAL;
        let s = lay(&film(), &[Picture, Voice], Tall::First, 372., z);
        let (head, end) = s.block(Picture).unwrap();
        let at = |scroll: f32| s.heads(scroll).find(|h| h.0 == Picture).unwrap().1;
        assert_eq!(at(0.), head.top);
        assert_eq!(at(head.top + 40.), 0.);
        assert_eq!(at(end - head.height), 0., "the last track is just behind it");
        assert_eq!(at(end - 10.), 10. - head.height, "then it goes with it");
    }

    #[test]
    fn an_opened_group_keeps_its_head_in_place() {
        let z = &Sizes::NORMAL;
        let room = f32::from(z.h_timeline_min - z.h_ruler);
        let folded = lay(&film(), &[], Tall::First, z.h_timeline_min.into(), z);
        // In the upper part nothing moves but what is under it.
        let open = lay(&film(), &[Look], Tall::First, z.h_timeline_min.into(), z);
        let (was, now) = (folded.block(Look).unwrap().0.top, open.block(Look).unwrap().0.top);
        let to = open.scroll_after(&folded, Look, 0., room);
        assert!((now - to - was).abs() <= 6., "it moves by the narrower gaps at most: {was} {now} {to}");
        // In the lower third it goes up until three of its tracks are seen.
        let open = lay(&film(), &[Sound], Tall::First, z.h_timeline_min.into(), z);
        let to = open.scroll_after(&folded, Sound, 0., room);
        let tracks: Vec<_> = open.lanes.iter().filter(|l| matches!(l.row, Row::Track { role: Sound, .. })).collect();
        assert!(tracks[2].bottom() - to <= room && open.block(Sound).unwrap().0.top >= to);
        assert!(tracks[3].bottom() - to > room, "and no further");
        // Folding brings it back.
        assert_eq!(folded.scroll_after(&open, Sound, to, room), 0.);
    }

    #[test]
    fn a_lane_out_of_sight_comes_by_the_shortest_way() {
        let z = &Sizes::NORMAL;
        let room = f32::from(z.h_timeline - z.h_ruler);
        let s = lay(&film(), &[Picture, Voice], Tall::First, 372., z);
        let last = *s.lanes.last().unwrap();
        let first_track = *s.lanes.iter().find(|l| matches!(l.row, Row::Track { role: Picture, .. })).unwrap();
        let down = s.show(&last, 0., room);
        assert_eq!(down, last.bottom() - room);
        assert_eq!(s.show(&last, down, room), down, "it is seen already");
        assert_eq!(s.show(&first_track, down, room), first_track.top - 26., "below its head, which stays over it");
    }

    /// A film with `n` tracks of pictures. The first has a clip at 0..50, the second at 50..100, and so on.
    fn many(n: usize) -> Sequence {
        let mut s = crate::timeline::geometry::tests::sample();
        let (track, clip) = ((*s.tracks[0]).clone(), s.tracks[0].clips[0].clone());
        s.tracks.truncate(0);
        for i in 0..n as i64 {
            let mut c = (*clip).clone();
            (c.id, c.start, c.duration) = (5_000 + i as Id, i * 50, 50);
            let clips = vec![std::sync::Arc::new(c)];
            s.tracks.push(std::sync::Arc::new(vv_core::model::Track { id: 1_000 + i as Id, clips, ..track.clone() }));
        }
        s
    }

    #[test]
    fn a_group_with_very_many_tracks_opens_with_those_that_are_used_here() {
        let s = many(119);
        let groups = Group::of(&s);
        let mut o = Opened::default();
        assert_eq!(o.take(&s, &groups, vec![Picture], || (0, 600)), [Picture]);
        assert_eq!(o.left_out.len(), 107, "12 tracks have a clip in these 600 frames");
        let wish = Wish { open: &|r| r == Picture, tall: &|_| Tall::First, left_out: &o.left_out, over: None, height: 372., sizes: &Sizes::NORMAL };
        assert_eq!(stack(&groups, &wish).lanes.last().unwrap().row, Row::More { role: Picture, count: 107 });
        // Twelve tracks are shown as they are.
        let s = many(12);
        let mut o = Opened::default();
        o.take(&s, &Group::of(&s), vec![Picture], || (0, 50));
        assert!(o.left_out.is_empty());
        o.used(&s, &Group::of(&s), (0, 100));
        assert_eq!(o.left_out.len(), 10, "unless the person asks for the used ones");
    }

    #[test]
    fn nothing_opens_folds_or_changes_its_height_without_an_act() {
        let s = many(40);
        let mut o = Opened::default();
        let groups = Group::of(&s);
        let draw = |o: &Opened, groups: &[Group]| {
            let wish = Wish { open: &|r| o.open.contains(&r), tall: &|_| Tall::First, left_out: &o.left_out, over: None, height: 372., sizes: &Sizes::NORMAL };
            stack(groups, &wish)
        };
        o.take(&s, &groups, vec![Picture], || (0, 200));
        let before = draw(&o, &groups);
        // The film plays and scrolls into other scenes.
        for at in (0..2_000).step_by(100) {
            assert!(o.take(&s, &groups, vec![Picture], || (at, at + 200)).is_empty());
            assert_eq!(draw(&o, &groups), before);
        }
        // A clip is cut away, and another comes on a track that is not shown.
        let mut edited = s.clone();
        std::sync::Arc::make_mut(&mut edited.tracks[30]).clips[0] = {
            let mut c = (*s.tracks[30].clips[0]).clone();
            c.start = 0;
            std::sync::Arc::new(c)
        };
        assert!(o.take(&edited, &Group::of(&edited), vec![Picture], || (0, 200)).is_empty());
        assert_eq!(draw(&o, &Group::of(&edited)), before);
        // The last row is an act, and so is folding.
        o.all(&groups[0]);
        assert_eq!(draw(&o, &groups).lanes.len(), 41);
        assert_eq!(o.take(&s, &groups, vec![], || (0, 200)), [Picture]);
        assert_eq!(draw(&o, &groups).lanes.len(), 1);
    }

    #[test]
    fn an_empty_film_has_three_lanes_that_fit() {
        for z in &BOTH {
            let s = blank(z);
            assert_eq!(s.lanes.iter().map(|l| l.row.role()).collect::<Vec<_>>(), [Picture, Voice, Music]);
            assert!(whole(&s, z) <= f32::from(z.h_timeline_empty), "{} in {}", whole(&s, z), f32::from(z.h_timeline_empty));
        }
    }

    #[test]
    fn no_track_changes_its_lane_during_a_drag() {
        let mut s = crate::timeline::geometry::tests::sample();
        let before = Group::of(&s);
        // The clips of the upper pictures go, and with a title in their place the track would be a track of titles.
        let t = std::sync::Arc::make_mut(&mut s.tracks[1]);
        t.role = None;
        t.clips.clear();
        assert_eq!(Group::during(&s, &before), before);
        assert_ne!(Group::of(&s), before, "it is empty now");
        let mut new = (*s.tracks[1]).clone();
        new.id = 9_999;
        s.tracks.push(std::sync::Arc::new(new));
        assert_eq!(Group::during(&s, &before).iter().find(|g| g.role == Picture).unwrap().tracks[0], (9_999, true), "a new one comes in on top");
    }

    #[test]
    fn a_height_finds_its_lane() {
        let s = lay(&film(), &[Picture], Tall::First, 372., &Sizes::NORMAL);
        assert_eq!(s.at(1.), None, "the gap under the ruler");
        for l in &s.lanes {
            assert_eq!(s.at(l.top), Some(l));
            assert_eq!(s.at(l.bottom() - 0.5), Some(l));
        }
        assert_eq!(s.at(s.height + 20.), None);
        let g = film();
        assert_eq!(s.of_track(g[4].tracks[1].0, &g).unwrap().row.role(), Voice, "a track of a folded group is in its lane");
    }

    #[test]
    fn only_an_act_changes_the_lanes() {
        // The lanes are a sum of the groups, what is open, the steps, the tracks left out and the height. Time, scroll,
        // zoom and selection are no part of it: the same wish gives the same lanes, however often it is asked.
        let g = film();
        for z in &BOTH {
            for open in [vec![], vec![Picture], vec![Voice, Sound]] {
                let first = lay(&g, &open, Tall::First, 372., z);
                assert!((0..5).all(|_| lay(&g, &open, Tall::First, 372., z) == first));
                // More room never opens or folds a group, and with one open it changes no height at all.
                let roomy = lay(&g, &open, Tall::First, 652., z);
                assert_eq!(roomy.lanes.len(), first.lanes.len());
                assert!(open.is_empty() || roomy == first);
            }
        }
    }
}
