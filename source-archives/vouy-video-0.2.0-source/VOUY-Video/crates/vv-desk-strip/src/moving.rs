//! Moving a scene with everything on it: picture, sound, titles, captions, marks and notes.
//!
//! Two neighbouring stretches of the film change places: the scene, and all that lies between it and the place where it
//! goes. What is linked stays together: a sound that runs on under the next picture goes with its own picture. A music or a
//! look that lies over a border stays where it is in time. A clip is cut at a border only when it would otherwise land on
//! another one.

use std::collections::HashMap;

use vv_core::edit::Placement;
use vv_core::model::{Clip, Scene, TrackKind, TrackRole};
use vv_core::{Command, Id, Project, ops};

/// What a move does, ready for one step of the history.
#[derive(Debug, Default)]
pub struct Move {
    pub commands: Vec<Command>,
    /// How many clips were cut at a border.
    pub cut: usize,
    /// Transitions between clips that are no neighbours any more.
    pub parted: usize,
}

/// Where a clip goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Home {
    First,
    Second,
    Stays,
}

/// The two stretches that change places: from `a` to `b` and from `b` to `c`.
#[derive(Clone, Copy, Debug)]
struct Swap {
    a: i64,
    b: i64,
    c: i64,
}

impl Swap {
    fn by(&self, home: Home) -> i64 {
        match home {
            Home::First => self.c - self.b,
            Home::Second => self.a - self.b,
            Home::Stays => 0,
        }
    }

    /// The stretch a frame is in.
    fn home(&self, frame: i64) -> Home {
        match frame {
            f if f < self.a || f >= self.c => Home::Stays,
            f if f < self.b => Home::First,
            _ => Home::Second,
        }
    }

    /// The border that a clip lies over, if any.
    fn over(&self, c: &Clip) -> Option<i64> {
        [self.b, self.a, self.c].into_iter().find(|at| c.start < *at && *at < c.end())
    }

    /// The stretch with the most of a clip.
    fn most(&self, c: &Clip) -> Home {
        let part = |from: i64, to: i64| (c.end().min(to) - c.start.max(from)).max(0);
        let (first, second) = (part(self.a, self.b), part(self.b, self.c));
        let rest = c.duration - first - second;
        if rest >= first.max(second) {
            Home::Stays
        } else if first >= second {
            Home::First
        } else {
            Home::Second
        }
    }
}

struct Item<'a> {
    track: usize,
    clip: &'a Clip,
    home: Home,
}

/// Where every clip that a border touches or that lies in a stretch goes, track by track in the order of time.
fn homes<'a>(p: &'a Project, sequence: Id, swap: &Swap) -> Vec<Item<'a>> {
    let Some(s) = p.sequence(sequence) else { return vec![] };
    let mut out = vec![];
    // The picture says where its sound goes.
    let mut linked: HashMap<Id, (bool, Home)> = HashMap::new();
    for (i, t) in s.tracks.iter().enumerate() {
        let from = t.clips.partition_point(|c| c.end() <= swap.a);
        for c in t.clips[from..].iter().take_while(|c| c.start < swap.c) {
            let lies_over = swap.over(c).is_some();
            let bed = lies_over && matches!(p.clip_role(t, c), TrackRole::Music | TrackRole::Look);
            let home = if bed { Home::Stays } else { swap.most(c) };
            if let Some(l) = c.link.filter(|_| !bed) {
                let picture = t.kind == TrackKind::Video;
                let known = linked.entry(l).or_insert((picture, home));
                if picture && !known.0 {
                    *known = (true, home);
                }
            }
            out.push(Item { track: i, clip: c, home });
        }
    }
    for x in &mut out {
        // A linked clip that is wholly in another stretch would be torn from its place, so only what lies over goes along.
        if let Some((_, home)) = x.clip.link.and_then(|l| linked.get(&l))
            && swap.over(x.clip).is_some()
            && x.home != *home
            && swap.touches(x.clip, *home)
        {
            x.home = *home;
        }
    }
    out
}

impl Swap {
    fn touches(&self, c: &Clip, home: Home) -> bool {
        match home {
            Home::First => c.start < self.b && c.end() > self.a,
            Home::Second => c.start < self.c && c.end() > self.b,
            Home::Stays => c.start < self.a || c.end() > self.c,
        }
    }
}

/// A clip that has to be cut and where, because it would land on another one.
fn clash(items: &[Item], swap: &Swap) -> Option<(Id, i64)> {
    let mut places: Vec<(usize, i64, i64, usize)> =
        items.iter().enumerate().map(|(i, x)| (x.track, x.clip.start + swap.by(x.home), x.clip.end() + swap.by(x.home), i)).collect();
    places.sort_unstable();
    let cut = |i: usize| swap.over(items[i].clip).map(|at| (items[i].clip.id, at));
    if let Some(early) = places.iter().find(|x| x.1 < 0) {
        return cut(early.3);
    }
    let mut last: Option<(usize, i64, usize)> = None;
    for (track, from, to, i) in places {
        if let Some((_, _, j)) = last.filter(|l| l.0 == track && l.1 > from)
            && let Some(found) = cut(i).or_else(|| cut(j))
        {
            return Some(found);
        }
        if last.is_none_or(|l| l.0 != track || to > l.1) {
            last = Some((track, to, i));
        }
    }
    None
}

/// The commands that bring a scene to the border at `to`, into `chapter`. `Err` says why it cannot go. No commands when it
/// stands there already.
pub fn move_scene(project: &Project, sequence: Id, scene: Id, to: i64, chapter: Option<Id>) -> Result<Move, String> {
    let s = project.sequence(sequence).ok_or("This film is gone.")?;
    let x = s.scene(scene).ok_or("This scene is gone.")?.clone();
    let mut out = Move::default();
    // Inside its own stretch nothing moves in time, but the chapter can change at a border.
    let stays = (x.start..=x.end()).contains(&to);
    if stays && x.chapter == chapter {
        return Ok(out);
    }
    if s.scenes.iter().any(|o| o.start < to && to < o.end()) && !stays {
        return Err("A scene can go before or after another one, not into it.".into());
    }
    let swap = if stays {
        Swap { a: x.start, b: x.start, c: x.start }
    } else if to > x.start {
        Swap { a: x.start, b: x.end(), c: to }
    } else {
        Swap { a: to, b: x.start, c: x.end() }
    };
    if !stays {
        clips(project, sequence, &swap, &mut out)?;
        for m in &s.markers {
            let by = swap.by(swap.home(m.frame));
            if by != 0 {
                out.commands.push(Command::UpdateMarker { id: m.id, frame: Some(m.frame + by), name: None, note: None, color: None, duration: None });
            }
        }
        for n in &s.notes {
            let by = swap.by(swap.home(n.frame));
            if by != 0 {
                out.commands.push(Command::UpdateNote { id: n.id, frame: Some(n.frame + by), text: None });
            }
        }
    }
    let mut scenes: Vec<Scene> = s.scenes.clone();
    for o in &mut scenes {
        o.start += swap.by(swap.home(o.start));
        if o.id == scene {
            o.chapter = chapter;
        }
    }
    scenes.sort_by_key(|o| o.start);
    let chapters = s.chapters.iter().filter(|c| scenes.iter().any(|o| o.chapter == Some(c.id))).cloned().collect();
    out.commands.push(Command::SetScenes { sequence, chapters, scenes });
    Ok(out)
}

fn clips(project: &Project, sequence: Id, swap: &Swap, out: &mut Move) -> Result<(), String> {
    // The cuts give new clips, whose numbers are only known once the cuts are made.
    let mut p = project.clone();
    while let Some((id, at)) = clash(&homes(&p, sequence, swap), swap) {
        let cut = Command::Split { sequence, frame: at, ids: vec![id] };
        let made = ops::apply(&mut p, &cut).map_err(|_| locked(&p, id))?;
        if made.created.is_empty() {
            return Err(locked(&p, id));
        }
        out.cut += made.created.len();
        out.commands.push(cut);
    }
    let items = homes(&p, sequence, swap);
    let s = p.sequence(sequence).ok_or("This film is gone.")?;
    if let Some(x) = items.iter().find(|x| x.home != Home::Stays && s.tracks[x.track].locked) {
        return Err(locked(&p, x.clip.id));
    }
    let of = |home: Home| items.iter().filter(|x| x.home == home).map(|x| x.clip.id).collect::<Vec<Id>>();
    let (first, second) = (of(Home::First), of(Home::Second));
    let home: HashMap<Id, Home> = items.iter().map(|x| (x.clip.id, x.home)).collect();
    let where_to = |c: &Option<Id>| c.and_then(|id| home.get(&id)).copied().unwrap_or(Home::Stays);
    out.parted = s.tracks.iter().flat_map(|t| &t.transitions).filter(|t| t.left.is_some() && t.right.is_some() && where_to(&t.left) != where_to(&t.right)).count();
    // The first stretch waits behind the film while the second takes its place.
    let away = s.duration().max(swap.c) + swap.c - swap.a;
    let step = |ids: &[Id], delta: i64| Command::MoveClips { ids: ids.to_vec(), delta, track_delta: 0, placement: Placement::Strict, linked: false };
    match (first.is_empty(), second.is_empty()) {
        (true, true) => {}
        (false, true) => out.commands.push(step(&first, swap.by(Home::First))),
        (true, false) => out.commands.push(step(&second, swap.by(Home::Second))),
        (false, false) => out.commands.extend([step(&first, away), step(&second, swap.by(Home::Second)), step(&first, swap.by(Home::First) - away)]),
    }
    Ok(())
}

fn locked(p: &Project, clip: Id) -> String {
    match p.find_clip(clip) {
        Some((_, t, _)) if t.locked => format!("The track {} is locked. Unlock it to move the scene.", t.name),
        _ => "The clips at the border of this scene cannot be cut.".into(),
    }
}

/// Where a scene goes one place earlier or later: the border and the chapter. Into the chapter beside it first, when it
/// stands at the edge of its own. `None` at the ends of the film.
pub fn beside(scenes: &[Scene], scene: Id, later: bool) -> Option<(i64, Option<Id>)> {
    let i = scenes.iter().position(|x| x.id == scene)?;
    let x = &scenes[i];
    let next = scenes.get(if later { i + 1 } else { i.checked_sub(1)? })?;
    if next.chapter != x.chapter {
        return Some((if later { x.end() } else { x.start }, next.chapter));
    }
    Some((if later { next.end() } else { next.start }, next.chapter))
}

/// What the person has to know after a move, if anything.
pub fn said(m: &Move) -> Option<String> {
    let clips = |n: usize| if n == 1 { "1 clip that ran over a border was cut".into() } else { format!("{n} clips that ran over a border were cut") };
    let gone = |n: usize| if n == 1 { "1 transition at a border is gone".into() } else { format!("{n} transitions at a border are gone") };
    let parts: Vec<String> = [(m.cut > 0).then(|| clips(m.cut)), (m.parted > 0).then(|| gone(m.parted))].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| format!("{}.", parts.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::editor::Editor;
    use vv_core::model::{Chapter, Content, Marker, Note, Sequence, Transition};
    use std::sync::Arc;

    /// A film of four scenes of 100 frames in two chapters. Every scene has a picture with its sound; the sound of the
    /// second runs 20 frames on under the third. A music lies under all of them, a title in the third.
    fn film() -> (Project, Id) {
        let mut p = Project::new("Test");
        let sequence = p.active_sequence;
        let s = Arc::make_mut(p.sequences.iter_mut().find(|s| s.id == sequence).unwrap());
        s.chapters = vec![Chapter { id: 901, name: "One".into() }, Chapter { id: 902, name: "Two".into() }];
        s.scenes = (0..4)
            .map(|i| Scene { id: 801 + i as Id, name: format!("S{}", i + 1), start: i * 100, duration: 100, chapter: Some(901 + i as Id / 2), note: String::new() })
            .collect();
        s.markers = vec![Marker { id: 701, frame: 110, duration: 0, name: String::new(), note: String::new(), color: 0 }];
        s.notes = vec![Note { id: 702, frame: 210, text: "Look".into(), by: "user".into(), answers: vec![] }];
        let clip = |id: Id, start: i64, length: i64, link: Option<Id>| {
            let mut c = Clip::new(id, format!("c{id}"), Content::Media { media: 1 }, start, length);
            c.link = link;
            Arc::new(c)
        };
        let video: Vec<usize> = s.tracks.iter().enumerate().filter(|t| t.1.kind == TrackKind::Video).map(|t| t.0).collect();
        let audio: Vec<usize> = s.tracks.iter().enumerate().filter(|t| t.1.kind == TrackKind::Audio).map(|t| t.0).collect();
        let on = |s: &mut Sequence, i: usize, clips: Vec<Arc<Clip>>| Arc::make_mut(&mut s.tracks[i]).clips = clips;
        on(s, video[0], (0..4).map(|i| clip(10 + i as Id, i * 100, 100, Some(500 + i as Id))).collect());
        on(s, video[1], vec![clip(30, 250, 30, None)]);
        on(s, audio[0], vec![clip(20, 0, 100, Some(500)), clip(21, 100, 120, Some(501)), clip(22, 220, 80, Some(502)), clip(23, 300, 100, Some(503))]);
        on(s, audio[1], vec![clip(40, 0, 400, None)]);
        let music = Arc::make_mut(&mut s.tracks[audio[1]]);
        music.role = Some(TrackRole::Music);
        p.next_id = 1_000;
        (p, sequence)
    }

    fn starts(p: &Project, sequence: Id) -> Vec<(Id, i64, i64)> {
        let mut all: Vec<_> = p.sequence(sequence).unwrap().clips().map(|(_, c)| (c.id, c.start, c.duration)).collect();
        all.sort_unstable();
        all
    }

    fn scenes(p: &Project, sequence: Id) -> Vec<(&str, i64, Option<Id>)> {
        p.sequence(sequence).unwrap().scenes.iter().map(|x| (x.name.as_str(), x.start, x.chapter)).collect()
    }

    fn run(p: &Project, m: &Move) -> Project {
        let mut p = p.clone();
        for c in &m.commands {
            ops::apply(&mut p, c).unwrap();
        }
        p
    }

    fn no_overlap(p: &Project, sequence: Id) {
        for t in &p.sequence(sequence).unwrap().tracks {
            assert!(t.clips.windows(2).all(|w| w[0].end() <= w[1].start), "{}", t.name);
        }
    }

    #[test]
    fn a_scene_moves_with_its_picture_its_sound_and_its_marks() {
        let (p, s) = film();
        // The first scene goes behind the third, into the second chapter.
        let m = move_scene(&p, s, 801, 300, Some(902)).unwrap();
        let q = run(&p, &m);
        no_overlap(&q, s);
        assert_eq!((m.cut, m.parted), (0, 0));
        assert_eq!(scenes(&q, s), [("S2", 0, Some(901)), ("S3", 100, Some(902)), ("S1", 200, Some(902)), ("S4", 300, Some(902))]);
        assert_eq!(starts(&q, s), [
            (10, 200, 100),
            (11, 0, 100),
            (12, 100, 100),
            (13, 300, 100),
            (20, 200, 100),
            (21, 0, 120),
            (22, 120, 80),
            (23, 300, 100),
            (30, 150, 30),
            (40, 0, 400)
        ]);
        let q = q.sequence(s).unwrap();
        assert_eq!((q.markers[0].frame, q.notes[0].frame), (10, 110));
    }

    #[test]
    fn one_undo_brings_everything_back() {
        let (p, s) = film();
        let before = (starts(&p, s), scenes(&p, s).len());
        let mut e = Editor::new(p.clone());
        let m = move_scene(&p, s, 802, 0, Some(901)).unwrap();
        e.transact("Move a scene", |t| m.commands.iter().try_for_each(|c| t.apply(c.clone()).map(|_| ()))).unwrap();
        assert_ne!(starts(&e.project(), s), before.0);
        e.undo().unwrap();
        assert_eq!((starts(&e.project(), s), scenes(&e.project(), s).len()), before);
        assert_eq!(e.project().sequence(s).unwrap().scenes, p.sequence(s).unwrap().scenes);
    }

    #[test]
    fn a_sound_under_the_next_picture_is_cut_only_when_it_is_in_the_way() {
        let (p, s) = film();
        // The second scene goes to the end. Its sound runs 20 frames over: there is room behind the film.
        let q = move_scene(&p, s, 802, 400, Some(902)).unwrap();
        assert_eq!(q.cut, 0);
        let q = run(&p, &q);
        no_overlap(&q, s);
        assert!(starts(&q, s).contains(&(21, 300, 120)));
        // To the front: the first sound would begin under it, so it is cut at the border and the rest stays in time.
        let m = move_scene(&p, s, 802, 0, Some(901)).unwrap();
        assert_eq!(m.cut, 1);
        assert_eq!(said(&m).unwrap(), "1 clip that ran over a border was cut.");
        let q = run(&p, &m);
        no_overlap(&q, s);
        let all = starts(&q, s);
        assert!(all.contains(&(21, 0, 100)) && all.contains(&(20, 100, 100)) && all.contains(&(22, 220, 80)));
        // The part that was cut off fills the 20 frames before the next sound, as before.
        assert_eq!(all.iter().filter(|c| c.1 == 200 && c.2 == 20).count(), 1);
    }

    #[test]
    fn music_that_lies_over_a_border_stays_and_music_of_one_scene_goes_along() {
        let (mut p, s) = film();
        let i = p.sequence(s).unwrap().tracks.iter().position(|t| t.role == Some(TrackRole::Music)).unwrap();
        let seq = Arc::make_mut(p.sequences.iter_mut().find(|x| x.id == s).unwrap());
        let music = |id: Id, start, long| Arc::new(Clip::new(id, format!("c{id}"), Content::Media { media: 1 }, start, long));
        Arc::make_mut(&mut seq.tracks[i]).clips = vec![music(41, 10, 20), music(40, 50, 150)];
        let m = move_scene(&p, s, 801, 400, Some(902)).unwrap();
        let q = run(&p, &m);
        no_overlap(&q, s);
        assert_eq!(m.cut, 0);
        assert!(starts(&q, s).contains(&(41, 310, 20)) && starts(&q, s).contains(&(40, 50, 150)));
        // Here the music of the scene would land on the one that stays.
        let m = move_scene(&p, s, 801, 200, Some(901)).unwrap();
        let q = run(&p, &m);
        no_overlap(&q, s);
        assert!(starts(&q, s).contains(&(41, 110, 20)));
        assert_eq!(starts(&q, s).iter().filter(|c| c.0 != 41).map(|c| c.2).sum::<i64>(), starts(&p, s).iter().filter(|c| c.0 != 41).map(|c| c.2).sum::<i64>());
    }

    #[test]
    fn a_locked_track_with_clips_of_the_scene_says_so() {
        let (mut p, s) = film();
        let seq = Arc::make_mut(p.sequences.iter_mut().find(|x| x.id == s).unwrap());
        for t in seq.tracks.iter_mut().filter(|t| t.role == Some(TrackRole::Music)) {
            Arc::make_mut(t).locked = true;
        }
        // The music lies over everything and stays: its lock does not matter.
        assert!(move_scene(&p, s, 801, 200, Some(901)).is_ok());
        let seq = Arc::make_mut(p.sequences.iter_mut().find(|x| x.id == s).unwrap());
        let i = seq.tracks.iter().position(|t| t.kind == TrackKind::Video).unwrap();
        Arc::make_mut(&mut seq.tracks[i]).locked = true;
        let why = move_scene(&p, s, 801, 200, Some(901)).unwrap_err();
        assert!(why.ends_with("is locked. Unlock it to move the scene."), "{why}");
    }

    #[test]
    fn a_transition_inside_the_scene_stays_and_one_at_the_border_goes() {
        let (mut p, s) = film();
        let seq = Arc::make_mut(p.sequences.iter_mut().find(|x| x.id == s).unwrap());
        let i = seq.tracks.iter().position(|t| t.kind == TrackKind::Video).unwrap();
        let t = Arc::make_mut(&mut seq.tracks[i]);
        let mut half = (*t.clips[1]).clone();
        (half.id, half.start, half.duration, half.link) = (14, 150, 50, None);
        Arc::make_mut(&mut t.clips[1]).duration = 50;
        t.clips.insert(2, Arc::new(half));
        let between = |id, left, right| Transition {
            id,
            kind: "cross_dissolve".into(),
            left: Some(left),
            right: Some(right),
            duration: 10,
            align: Default::default(),
            ease: Default::default(),
            params: Default::default(),
        };
        t.transitions = vec![between(601, 11, 14), between(602, 10, 11)];
        let m = move_scene(&p, s, 802, 400, Some(902)).unwrap();
        assert_eq!(m.parted, 1);
        assert_eq!(said(&m).unwrap(), "1 transition at a border is gone.");
        let q = run(&p, &m);
        let left: Vec<Id> = q.sequence(s).unwrap().tracks[i].transitions.iter().map(|t| t.id).collect();
        assert_eq!(left, [601]);
    }

    #[test]
    fn at_the_edge_of_a_chapter_a_scene_changes_the_chapter_first() {
        let (p, s) = film();
        let list = p.sequence(s).unwrap().scenes.clone();
        assert_eq!(beside(&list, 802, true), Some((200, Some(902))));
        assert_eq!(beside(&list, 802, false), Some((0, Some(901))));
        assert_eq!((beside(&list, 801, false), beside(&list, 804, true)), (None, None));
        let m = move_scene(&p, s, 802, 200, Some(902)).unwrap();
        assert_eq!(m.commands.len(), 1);
        let q = run(&p, &m);
        assert_eq!(scenes(&q, s)[1], ("S2", 100, Some(902)));
        assert_eq!(starts(&q, s), starts(&p, s));
        // Where it stands already nothing happens.
        assert!(move_scene(&p, s, 802, 150, Some(901)).unwrap().commands.is_empty());
        assert!(move_scene(&p, s, 801, 250, Some(902)).is_err());
    }

    /// 200 scenes and 5,000 clips on 30 tracks: the time to work out a move and to make it.
    #[test]
    fn a_move_in_a_heavy_film() {
        let (p, s) = crate::heavy::film();
        let list = &p.sequence(s).unwrap().scenes;
        let first = &list[0];
        for (name, after) in [("one place", &list[1]), ("across the film", &list[199])] {
            let t = std::time::Instant::now();
            let m = move_scene(&p, s, first.id, after.end(), after.chapter).unwrap();
            let worked = t.elapsed();
            let q = run(&p, &m);
            println!("Moving a scene {name}: worked out in {:.1} ms, made in {:.1} ms.", worked.as_secs_f64() * 1e3, (t.elapsed() - worked).as_secs_f64() * 1e3);
            no_overlap(&q, s);
            assert_eq!(q.sequence(s).unwrap().clips().count(), p.sequence(s).unwrap().clips().count() + m.cut);
        }
    }
}
