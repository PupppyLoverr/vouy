//! What is dragged here from elsewhere stands in the film before it is let go: in a copy of the film, made with the
//! edits that the drop will run.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Modifiers, Pixels, Point};
use vv_core::edit::{NewClip, Placement};
use vv_core::model::{Content, MediaItem, Project, TrackKind, TrackRole};
use vv_core::{Command, Id};
use vv_engine::{Session, media};

use super::drops::Landing;
use crate::edits::{Place, free_above, part_placements};
use crate::state::Dragged;
use crate::timeline::shown::Film;
use crate::timeline::snaps::{Caught, Points};
use crate::timeline::stack::Stack;
use crate::timeline::swap::swap;

/// Files from outside the program.
#[derive(Clone, Default)]
pub(super) struct Files {
    pub paths: Vec<PathBuf>,
    /// The project with them in the footage, and their ids there. `None` until they have been read.
    pub read: Option<(Arc<Project>, Vec<Command>, Vec<Id>)>,
    /// Nothing in them is a film, a picture or a sound.
    pub unreadable: bool,
    /// They have to be read anew.
    pub stale: bool,
}

/// Something over the timeline that is not in the film.
pub(super) struct Hold {
    /// The film without it, its lanes, and where it can catch.
    pub film: Rc<Film>,
    pub stack: Rc<Stack>,
    pub points: Points,
    pub what: Dragged,
    pub files: Option<Files>,
    pub at: Point<Pixels>,
    pub modifiers: Modifiers,
    pub caught: Option<Caught>,
    /// The empty track it is over, which opens to a row for as long.
    pub over: Option<Id>,
    /// Where it was when the copy was made, and the same with the words that came of it.
    pub drawn_at: Option<(Landing, Landing)>,
    /// The copy of the film with it, and its clips there.
    pub drawn: Option<(Arc<Project>, Vec<Id>)>,
    /// It was let go, and the files are on their way into the project.
    pub dropped: bool,
}

/// The files that these paths stand for: a folder is all that is in it.
fn all_files(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().flat_map(|p| if p.is_dir() { media::walk(p) } else { vec![p.clone()] }).collect()
}

/// The same file, whichever way it is written.
fn same(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Reads files, and what the project is with them. Slow, so not for the thread of the window.
pub(super) fn read(session: &Session, paths: &[PathBuf]) -> Option<(Arc<Project>, Vec<Command>, Vec<Id>)> {
    let now = session.project();
    let known = |f: &Path| now.media.iter().any(|m| same(Path::new(&m.path)) == same(f));
    let files = all_files(paths);
    let items: Vec<MediaItem> = files.iter().filter(|f| !known(f)).filter_map(|f| media::describe(f).ok()).collect();
    let list: Vec<Command> = items.into_iter().map(|m| Command::AddMedia { item: Box::new(m) }).collect();
    let with = if list.is_empty() { now } else { Arc::new(session.preview(&list).ok()?.0) };
    let ids = in_order(&with, paths);
    (!ids.is_empty()).then_some((with, list, ids))
}

/// The ids of files in the order in which they were given.
pub(super) fn in_order(p: &Project, paths: &[PathBuf]) -> Vec<Id> {
    let there: Vec<(PathBuf, Id)> = p.media.iter().map(|m| (same(Path::new(&m.path)), m.id)).collect();
    all_files(paths).iter().filter_map(|f| there.iter().find(|t| t.0 == same(f)).map(|t| t.1)).collect()
}

/// The edits that bring something into the film at this place. `still` is the length of a photo in seconds, `sound` the
/// track that sounds go to, and `video` the one for pictures when the landing names none.
pub(super) fn edits(p: &Project, what: &Dragged, l: &Landing, still: f64, sound: Option<Id>) -> Result<Vec<Command>, String> {
    let s = p.active();
    let parts: Vec<(Id, Option<(f64, f64)>)> = match what {
        Dragged::Media(ids) => ids.iter().map(|id| (*id, None)).collect(),
        Dragged::Part { media, from, to } => vec![(*media, Some((*from, *to)))],
        Dragged::Generator { kind, params } => {
            let mut c = NewClip::new(Content::Generator { kind: kind.clone() }, l.frame);
            c.duration = Some(l.frames);
            c.params = params.clone();
            let mut out = vec![];
            let track = l.track.or_else(|| free_above(s, l.frame, l.frame + l.frames)).unwrap_or_else(|| {
                out.push(Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: None, index: None, role: None });
                p.next_id
            });
            let placement = if l.insert { Placement::Insert } else { Placement::Overwrite };
            out.push(Command::AddClip { track, clip: Box::new(c), placement });
            return Ok(out);
        }
        _ => return Ok(vec![]),
    };
    if l.swap {
        let (Some(clip), Some((media, _))) = (l.clip, parts.last()) else { return Ok(vec![]) };
        return swap(p, clip, *media);
    }
    let kind = l.track.and_then(|t| s.track(t)).map(|t| t.kind);
    let video = l.track.filter(|_| kind == Some(TrackKind::Video));
    let audio = l.track.filter(|_| kind == Some(TrackKind::Audio)).or(sound);
    let mut out = part_placements(p, &parts, l.place(), l.frame, still, video, audio).0;
    // A new track comes to the group that is shown.
    for c in &mut out {
        if let Command::AddTrack { kind, role, .. } = c {
            *role = l.role.filter(|r| r.kind() == *kind);
        }
    }
    Ok(out)
}

impl Landing {
    pub(super) fn place(&self) -> Place {
        match (self.track, self.insert) {
            (None, _) => Place::OnTop,
            (_, true) => Place::Insert,
            _ => Place::Overwrite,
        }
    }
}

/// The clips that these edits make, in the film after them.
pub(super) fn made(created: &[Id], after: &Project) -> Vec<Id> {
    crate::edits::made_clips(created.to_vec(), after.active())
}

/// Whether the group of a landing gets a new track by these edits.
pub(super) fn new_track(list: &[Command]) -> Option<TrackRole> {
    list.iter().find_map(|c| if let Command::AddTrack { role, kind, .. } = c { Some(role.unwrap_or(if *kind == TrackKind::Audio { TrackRole::Sound } else { TrackRole::Picture })) } else { None })
}

#[cfg(test)]
mod tests {
    use vv_core::model::MediaKind;
    use vv_engine::Folders;

    use super::*;
    use crate::timeline::geometry::tests::file;

    /// Place, length and track of what is there, without the numbers of the clips.
    fn told(p: &Project, ids: &[Id]) -> Vec<(i64, i64, String, TrackRole, Content)> {
        let s = p.active();
        ids.iter().filter_map(|id| s.find_clip(*id)).map(|(t, c)| (c.start, c.duration, t.name.clone(), t.group(), c.content.clone())).collect()
    }

    fn all(p: &Project) -> Vec<(i64, i64, String, TrackRole, Content)> {
        let ids: Vec<Id> = p.active().clips().map(|(_, c)| c.id).collect();
        told(p, &ids)
    }

    fn session(name: &str) -> (Arc<Session>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vv-hold-{name}-{}", std::process::id()));
        (Session::new(Folders::inside(&dir)), dir)
    }

    fn landings(s: &vv_core::model::Sequence) -> [Landing; 5] {
        let track = |k| s.tracks_of(k).next().unwrap().id;
        let (film, sound) = (track(TrackKind::Video), track(TrackKind::Audio));
        let at = |track, frame, insert, role| Landing { track, frame, frames: 60, insert, role: Some(role), ..Default::default() };
        [
            at(Some(film), 400, false, TrackRole::Picture),
            at(Some(film), 30, false, TrackRole::Picture),
            at(Some(film), 50, true, TrackRole::Picture),
            at(None, 30, false, TrackRole::Picture),
            at(Some(sound), 45, false, TrackRole::Sound),
        ]
    }

    #[test]
    fn what_is_let_go_lies_where_it_was_drawn() {
        let (e, dir) = session("inside");
        let ids: Vec<Id> = (1..=5).map(|i| e.apply("user", Command::AddMedia { item: Box::new(file(i, MediaKind::Video, i as f64)) }).unwrap().first()).collect();
        let fill = Dragged::Media(ids[3..].to_vec());
        let first = Landing { track: e.project().active().tracks_of(TrackKind::Video).next().map(|t| t.id), ..Default::default() };
        e.apply_all("user", "Fill", edits(&e.project(), &fill, &first, 5., None).unwrap()).unwrap();
        let parts = [Dragged::Media(vec![ids[0]]), Dragged::Media(ids.clone()), Dragged::Part { media: ids[4], from: 1., to: 2.5 }, Dragged::Generator { kind: "title".into(), params: Default::default() }];
        for what in &parts {
            for l in landings(&e.project().active().clone()) {
                if matches!(what, Dragged::Generator { .. }) && l.role == Some(TrackRole::Sound) {
                    continue;
                }
                let list = edits(&e.project(), what, &l, 5., None).unwrap();
                let (drawn, o) = e.preview(&list).unwrap();
                let shown = told(&drawn, &made(&o.created, &drawn));
                assert!(!shown.is_empty() && shown[0].0 == l.frame, "{what:?} at {l:?}: {shown:?}");
                let before = all(&e.project());
                // The drop works out its edits once more, from the film as it is.
                let done = e.apply_all("user", "Drop", edits(&e.project(), what, &l, 5., None).unwrap()).unwrap();
                assert_eq!(told(&e.project(), &made(&done.created, &e.project())), shown);
                assert_eq!(all(&e.project()), all(&drawn), "the others lie where they were drawn as well");
                e.undo().unwrap();
                assert_eq!(all(&e.project()), before);
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn files_from_outside_lie_where_they_were_drawn() {
        let (e, dir) = session("outside");
        std::fs::create_dir_all(&dir).unwrap();
        // Names against the alphabet, because the order is the one of the hand.
        let paths: Vec<PathBuf> = [("c", 2.), ("a", 1.), ("b", 3.)]
            .map(|(n, seconds)| {
                let p = dir.join(format!("{n}.wav"));
                vv_engine::write_wav(&p, &vec![0.; (seconds * 48000.) as usize * 2], 2, 48000).unwrap();
                p
            })
            .to_vec();
        // One of them is in the project already.
        e.import("user", &paths[1..2], None);
        let track = e.project().active().tracks_of(TrackKind::Audio).next().unwrap().id;
        for l in [Landing { track: Some(track), frame: 33, ..Default::default() }, Landing { frame: 33, role: Some(TrackRole::Voice), ..Default::default() }] {
            let (with, list, ids) = read(&e, &paths).unwrap();
            let place = edits(&with, &Dragged::Media(ids), &l, 5., None).unwrap();
            let (drawn, o) = e.preview(&list.into_iter().chain(place).collect::<Vec<_>>()).unwrap();
            let shown = told(&drawn, &made(&o.created, &drawn));
            let rate = drawn.active().settings.rate;
            assert_eq!(shown.iter().map(|c| c.1).collect::<Vec<_>>(), [2., 1., 3.].map(|s| rate.frames(s)));
            e.import("user", &paths, None);
            let ids = in_order(&e.project(), &paths);
            let done = e.apply_all("user", "Drop", edits(&e.project(), &Dragged::Media(ids), &l, 5., None).unwrap()).unwrap();
            let after = told(&e.project(), &made(&done.created, &e.project()));
            let places = |v: &[(i64, i64, String, TrackRole, Content)]| v.iter().map(|c| (c.0, c.1, c.2.clone(), c.3)).collect::<Vec<_>>();
            assert_eq!(places(&after), places(&shown));
        }
        assert!(read(&e, &[dir.join("nothing.wav")]).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_picture_never_lands_on_sounds() {
        let (e, dir) = session("kinds");
        let id = e.apply("user", Command::AddMedia { item: Box::new(file(1, MediaKind::Video, 2.)) }).unwrap().first();
        let l = Landing { frame: 0, role: Some(TrackRole::Picture), ..Default::default() };
        // The first track of pictures is free, so there is no new one, and the words may not say so.
        let list = edits(&e.project(), &Dragged::Media(vec![id]), &l, 5., None).unwrap();
        assert_eq!(new_track(&list), None);
        // Once every track above is taken, there is one.
        let mut new = None;
        for _ in 0..4 {
            let list = edits(&e.project(), &Dragged::Media(vec![id]), &l, 5., None).unwrap();
            new = new.or(new_track(&list));
            e.apply_all("user", "Drop", list).unwrap();
        }
        assert_eq!(new, Some(TrackRole::Picture));
        assert!(e.project().active().clips().all(|(t, c)| matches!(t.group(), TrackRole::Picture) || t.kind == TrackKind::Audio && c.link.is_some()));
        std::fs::remove_dir_all(&dir).ok();
    }
}
