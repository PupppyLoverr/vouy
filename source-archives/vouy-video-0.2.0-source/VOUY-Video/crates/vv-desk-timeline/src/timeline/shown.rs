//! What the one lane of a folded group shows (`docs/design.md`, 5.2): at each time the upper clip, and how many clips
//! lie under it.

use std::cell::OnceCell;
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use vv_core::Id;
use vv_core::model::{Align, Clip, Project, Sequence, Track, TrackKind, TrackRole};
use vv_core::query::OutOfStep;

use super::stack::Group;
use super::step;

/// A stretch in which one clip is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub start: i64,
    pub end: i64,
    /// Places in the tracks of the sequence and in the clips of the track.
    pub track: usize,
    pub clip: usize,
    /// How many other clips there are in this stretch.
    pub under: usize,
}

/// What is seen of these tracks, which are given from top to bottom. A clip that is not seen in the film, because it or
/// its track is switched off, shows only where nothing else is.
pub fn blocks(s: &Sequence, tracks: &[usize]) -> Vec<Block> {
    let mut starts: Vec<(i64, (bool, usize, usize), i64)> = vec![];
    for (rank, at) in tracks.iter().enumerate() {
        let t = &s.tracks[*at];
        let off = silent(s, t);
        starts.extend(t.clips.iter().enumerate().filter(|(_, c)| c.duration > 0).map(|(i, c)| (c.start, (off || !c.enabled, rank, i), c.end())));
    }
    starts.sort_unstable();
    let mut out: Vec<Block> = vec![];
    let mut there: BTreeSet<(bool, usize, usize)> = BTreeSet::new();
    let mut ends: BinaryHeap<Reverse<(i64, (bool, usize, usize))>> = BinaryHeap::new();
    let mut open: Option<((bool, usize, usize), Block)> = None;
    let mut next = 0;
    loop {
        let start = starts.get(next).map(|s| s.0);
        let end = ends.peek().map(|e| e.0.0);
        let Some(at) = start.into_iter().chain(end).min() else { break };
        while let Some(Reverse((t, who))) = ends.peek().copied()
            && t <= at
        {
            ends.pop();
            there.remove(&who);
        }
        let mut came = 0;
        while let Some((_, who, end)) = starts.get(next).copied().filter(|s| s.0 == at) {
            there.insert(who);
            ends.push(Reverse((end, who)));
            came += 1;
            next += 1;
        }
        let top = there.first().copied();
        match &mut open {
            Some((who, b)) if Some(*who) == top => b.under += came,
            _ => {
                if let Some((_, mut b)) = open.take() {
                    b.end = at;
                    out.push(b);
                }
                open = top.map(|who| (who, Block { start: at, end: at, track: tracks[who.1], clip: who.2, under: there.len() - 1 }));
            }
        }
    }
    out
}

/// True for a track that is not seen or heard in the film.
pub fn silent(s: &Sequence, track: &Track) -> bool {
    let solo = !track.solo && track.kind != TrackKind::Caption && s.tracks_of(track.kind).any(|o| o.solo);
    solo || if track.kind == TrackKind::Audio { track.muted } else { track.hidden }
}

/// Where each transition of a track lies, in the order of time.
pub fn spans(t: &Track) -> Vec<(i64, i64, Id)> {
    let places: HashMap<Id, &Clip> = t.clips.iter().map(|c| (c.id, &**c)).collect();
    let mut out: Vec<(i64, i64, Id)> = t
        .transitions
        .iter()
        .filter_map(|x| {
            let find = |id: Option<Id>| id.and_then(|id| places.get(&id)).copied();
            let (a, b) = match (find(x.left), find(x.right)) {
                (Some(l), Some(_)) => {
                    let cut = l.end();
                    let from = match x.align {
                        Align::Center => cut - x.duration / 2,
                        Align::Start => cut,
                        Align::End => cut - x.duration,
                    };
                    (from, from + x.duration)
                }
                (Some(l), None) => (l.end() - x.duration, l.end()),
                (None, Some(r)) => (r.start, r.start + x.duration),
                _ => return None,
            };
            Some((a, b, x.id))
        })
        .collect();
    out.sort_unstable();
    out
}

/// The film as it is now with what is worked out from it once, when somebody asks for it.
pub struct Film {
    pub project: Arc<Project>,
    pub sequence: Arc<Sequence>,
    pub groups: Rc<Vec<Group>>,
    /// True while a drag runs and the groups are those from before it.
    pub held: bool,
    /// Places of the tracks by id.
    places: HashMap<Id, usize>,
    blocks: Vec<OnceCell<Vec<Block>>>,
    spans: Vec<OnceCell<Vec<(i64, i64, Id)>>>,
    titles: OnceCell<HashMap<Id, String>>,
    apart: OnceCell<HashMap<Id, OutOfStep>>,
}

impl Film {
    /// `before` are the groups from before a drag that runs.
    pub fn new(project: Arc<Project>, sequence: Arc<Sequence>, before: Option<&[Group]>) -> Self {
        let groups = Rc::new(before.map_or_else(|| Group::of(&sequence), |before| Group::during(&sequence, before)));
        Self {
            places: sequence.tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect(),
            blocks: vec![OnceCell::new(); groups.len()],
            spans: vec![OnceCell::new(); sequence.tracks.len()],
            titles: OnceCell::new(),
            apart: OnceCell::new(),
            held: before.is_some(),
            project,
            sequence,
            groups,
        }
    }

    /// Whether there is no clip in it at all.
    pub fn is_empty(&self) -> bool {
        self.sequence.tracks.iter().all(|t| t.clips.is_empty())
    }

    pub fn track(&self, id: Id) -> Option<&Arc<Track>> {
        self.sequence.tracks.get(*self.places.get(&id)?)
    }

    pub fn group(&self, role: TrackRole) -> Option<&Group> {
        self.groups.iter().find(|g| g.role == role)
    }

    pub fn group_of(&self, track: Id) -> Option<TrackRole> {
        self.groups.iter().find(|g| g.has(track)).map(|g| g.role)
    }

    /// The tracks of a group in the film as it is now, from top to bottom.
    pub fn tracks(&self, role: TrackRole) -> Vec<usize> {
        self.group(role).map_or(vec![], |g| g.tracks.iter().filter_map(|t| self.places.get(&t.0).copied()).collect())
    }

    /// What the lane of a folded group shows.
    pub fn blocks(&self, role: TrackRole) -> &[Block] {
        let Some(i) = self.groups.iter().position(|g| g.role == role) else { return &[] };
        self.blocks[i].get_or_init(|| blocks(&self.sequence, &self.tracks(role)))
    }

    pub fn clip(&self, b: &Block) -> (&Arc<Track>, &Arc<Clip>) {
        let t = &self.sequence.tracks[b.track];
        (t, &t.clips[b.clip])
    }

    /// Where the transitions of a track lie.
    pub fn spans(&self, track: Id) -> &[(i64, i64, Id)] {
        let Some(i) = self.places.get(&track) else { return &[] };
        self.spans[*i].get_or_init(|| spans(&self.sequence.tracks[*i]))
    }

    /// The words of a title that is one clip.
    pub fn title(&self, c: &Clip) -> Option<&str> {
        let vv_core::model::Content::Sequence { sequence } = c.content else { return None };
        let all = self.titles.get_or_init(|| {
            let titles = self.project.sequences.iter().filter(|s| s.title);
            titles.map(|s| (s.id, s.clips().find_map(|(_, c)| c.text()).unwrap_or_default())).collect()
        });
        all.get(&sequence).map(String::as_str)
    }

    /// How far a clip is out of step with what it is linked to.
    pub fn apart(&self, clip: Id) -> Option<&OutOfStep> {
        self.apart.get_or_init(|| step::out_of_step(&self.sequence)).get(&clip)
    }

    /// The kind of a clip.
    pub fn kind(&self, t: &Track, c: &Clip) -> TrackRole {
        if self.title(c).is_some() { TrackRole::Title } else { vv_core::model::clip_role(t, c) }
    }

    /// The track of a folded group that something new lands on: the lowest of the pictures, which is the film itself, and
    /// of the others the first with room from `from` up to `to`.
    pub fn home(&self, role: TrackRole, from: i64, to: i64) -> Option<Id> {
        let own: Vec<&Arc<Track>> = self.tracks(role).into_iter().map(|i| &self.sequence.tracks[i]).filter(|t| !t.locked).collect();
        if role == TrackRole::Picture {
            return own.last().map(|t| t.id);
        }
        own.iter().find(|t| t.is_free(from, to, &[])).or(own.first()).map(|t| t.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::geometry::tests::sample;

    fn told(s: &Sequence, tracks: &[usize]) -> Vec<(i64, i64, usize, usize)> {
        blocks(s, tracks).iter().map(|b| (b.start, b.end, b.track, b.under)).collect()
    }

    #[test]
    fn a_film_has_its_groups_from_the_first_moment() {
        // The lanes ask for them once, when the window opens, and then only after a change.
        let (project, s) = (Arc::new(Project::new("Test")), Arc::new(sample()));
        let film = Film::new(project.clone(), s.clone(), None);
        assert_eq!(film.groups.iter().map(|g| g.tracks.len()).sum::<usize>(), s.tracks.len());
        assert!(!film.held);
        let during = Film::new(project, s, Some(film.groups.as_slice()));
        assert!(during.held && during.groups == film.groups);
    }

    #[test]
    fn a_folded_group_shows_the_upper_clip_and_counts_the_others() {
        // V2: 100..150 over V1: 0..50, 50..100, 120..200.
        let s = sample();
        assert_eq!(told(&s, &[1, 0]), [(0, 50, 0, 0), (50, 100, 0, 0), (100, 150, 1, 1), (150, 200, 0, 0)]);
        assert_eq!(told(&s, &[0, 1]), [(0, 50, 0, 0), (50, 100, 0, 0), (100, 120, 1, 0), (120, 200, 0, 1)], "the order counts");
        assert_eq!(told(&s, &[]), []);
        assert_eq!(told(&s, &[3]), []);
    }

    #[test]
    fn what_is_switched_off_shows_only_where_nothing_else_is() {
        let mut s = sample();
        Arc::make_mut(&mut s.tracks[1]).hidden = true;
        assert_eq!(told(&s, &[1, 0]), [(0, 50, 0, 0), (50, 100, 0, 0), (100, 120, 1, 0), (120, 200, 0, 1)]);
        Arc::make_mut(&mut s.tracks[1]).hidden = false;
        Arc::make_mut(&mut Arc::make_mut(&mut s.tracks[1]).clips[0]).enabled = false;
        assert_eq!(told(&s, &[1, 0])[2..], [(100, 120, 1, 0), (120, 200, 0, 1)]);
        // Solo of another track silences this one.
        let mut s = sample();
        Arc::make_mut(&mut s.tracks[0]).solo = true;
        assert!(silent(&s, &s.tracks[1]) && !silent(&s, &s.tracks[0]) && !silent(&s, &s.tracks[2]));
    }

    #[test]
    fn a_long_clip_over_many_counts_them_all() {
        let mut s = sample();
        let long = { let mut c = (*s.tracks[1].clips[0]).clone(); (c.start, c.duration) = (0, 200); Arc::new(c) };
        Arc::make_mut(&mut s.tracks[1]).clips = vec![long];
        assert_eq!(told(&s, &[1, 0]), [(0, 200, 1, 3)]);
    }

    #[test]
    fn five_thousand_clips_are_worked_out_at_once() {
        let mut s = sample();
        let one = (*s.tracks[0].clips[0]).clone();
        for t in 0..3 {
            let clips = (0..1700).map(|i| Arc::new(Clip { id: 10_000 * (t as u64 + 1) + i, start: i as i64 * 40 + t as i64 * 7, duration: 35, ..one.clone() })).collect();
            Arc::make_mut(&mut s.tracks[t]).clips = clips;
        }
        // The best of a few, because other programs may run at the same time.
        let once = || {
            let from = std::time::Instant::now();
            std::hint::black_box(blocks(&s, &[2, 1, 0]));
            from.elapsed()
        };
        let took = (0..5).map(|_| once()).min().unwrap_or_default();
        let b = blocks(&s, &[2, 1, 0]);
        assert!(b.windows(2).all(|w| w[0].end <= w[1].start && w[0].start < w[0].end));
        assert!(took.as_millis() < 60, "{took:?}");
    }
}
