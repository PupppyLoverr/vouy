//! What the tool works on: the selected clips, and under a title its layers, all on the time of the film.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::App;
use vv_core::model::{Clip, Content, Project, Sequence, Track, TrackKind};
use vv_core::{Id, registry};

use super::keys;
use crate::state::app;

/// More selected clips than this are counted and not listed.
const MOST: usize = 40;

/// A small film of its own. Commands name a clip by its id, so what is worked out here counts for the real one, and
/// nothing that is drawn grows with the length of the film.
pub struct Work {
    pub seq: Arc<Sequence>,
    /// The clips as they are listed: a title before its layers, the topmost layer first.
    pub clips: Vec<Id>,
    /// Those that are layers of a title.
    pub layers: Vec<Id>,
    /// Selected clips that are not listed.
    pub more: usize,
}

impl Work {
    pub fn find(&self, id: Id) -> Option<&Arc<Clip>> {
        self.seq.find_clip(id).map(|f| f.1)
    }

    /// The title a layer belongs to, or the clip itself.
    pub fn outer(&self, id: Id) -> Option<&Arc<Clip>> {
        let at = self.clips.iter().position(|c| *c == id)?;
        self.clips[..=at].iter().rev().find(|c| !self.layers.contains(c)).and_then(|c| self.find(*c))
    }
}

fn add(q: &mut Sequence, t: &Track, c: Arc<Clip>) {
    let mut own = Track::new(t.id, t.kind, t.name.clone());
    (own.locked, own.hidden, own.role) = (t.locked, t.hidden, t.role);
    own.clips = vec![c];
    q.tracks.push(Arc::new(own));
}

/// These clips of the open film with the layers of the titles among them.
pub fn gather(p: &Project, clips: &[Id]) -> Work {
    let film = p.active();
    let mut seq = Sequence { tracks: vec![], ..(**film).clone() };
    let (mut listed, mut layers) = (vec![], vec![]);
    let found: Vec<_> = if clips.len() < 8 {
        clips.iter().filter_map(|id| film.find_clip(*id)).collect()
    } else {
        let mut all: Vec<_> = film.clips().filter_map(|(t, c)| Some((clips.iter().position(|id| *id == c.id)?, (t, c)))).collect();
        all.sort_by_key(|a| a.0);
        all.into_iter().map(|a| a.1).collect()
    };
    for (t, c) in found {
        add(&mut seq, t, c.clone());
        listed.push(c.id);
        let Some(inner) = p.title_of(c) else { continue };
        let by = c.start - inner.settings.rate.frames(c.src_in);
        for t in inner.tracks.iter().rev() {
            for l in &t.clips {
                add(&mut seq, t, Arc::new(Clip { start: l.start + by, ..(**l).clone() }));
                listed.push(l.id);
                layers.push(l.id);
            }
        }
    }
    Work { seq: Arc::new(seq), clips: listed, layers, more: 0 }
}

/// Which of the selected clips are listed: those that move, or else the one that would be animated.
fn shown(p: &Project, selected: &[(&Arc<Track>, &Arc<Clip>)]) -> (Vec<Id>, usize) {
    let moves = |c: &Clip| !keys::animated(c).is_empty() || p.title_of(c).is_some_and(|q| q.clips().any(|(_, l)| !keys::animated(l).is_empty()));
    let mut out: Vec<Id> = selected.iter().rev().filter(|(_, c)| moves(c)).map(|(_, c)| c.id).collect();
    if out.is_empty() {
        let picture = selected.iter().rev().find(|(t, _)| t.kind != TrackKind::Audio);
        out.extend(picture.or(selected.last()).map(|(_, c)| c.id));
    }
    let more = out.len().saturating_sub(MOST);
    out.truncate(MOST);
    (out, more)
}

type Kept = (Arc<Project>, Vec<Id>, Arc<Work>);

thread_local! {
    static LAST: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

/// What is worked on now. It is worked out once for every change of the film or of the selection.
pub fn work(cx: &App) -> Arc<Work> {
    let state = app(cx);
    let s = state.read(cx);
    let kept = LAST.with_borrow(|l| l.as_ref().filter(|l| Arc::ptr_eq(&l.0, &s.project) && l.1 == s.selection.clips).map(|l| l.2.clone()));
    if let Some(w) = kept {
        return w;
    }
    let (ids, more) = shown(&s.project, &s.selected_clips());
    let w = Arc::new(Work { more, ..gather(&s.project, &ids) });
    LAST.set(Some((s.project.clone(), s.selection.clips.clone(), w.clone())));
    w
}

/// What a clip is, in a word.
pub fn kind(t: TrackKind, c: &Clip, title: bool) -> &'static str {
    match &c.content {
        _ if title => "title",
        Content::Media { .. } | Content::Multicam { .. } if t == TrackKind::Audio => "sound",
        Content::Media { .. } | Content::Multicam { .. } => "picture",
        Content::Generator { kind } => match registry::generator(kind).map(|d| d.category) {
            Some("Text") => "text",
            Some("Shapes") => "shape",
            Some("Particles") => "particles",
            _ => "background",
        },
        Content::Sequence { .. } => "nested film",
        Content::Adjustment => "look",
        Content::Camera => "camera",
        Content::Null => "holder",
        Content::Caption { .. } => "caption",
    }
}

#[cfg(test)]
pub mod tests {
    use vv_core::edit::{NewClip, Placement, TitleLayer};
    use vv_core::{Command, Editor, Value};

    use super::*;

    /// A film with one title that begins at frame 100, of two layers. The upper one moves from its frame 5 to 15.
    pub fn title() -> (Editor, Id, Vec<Id>) {
        let mut e = Editor::new(Project::new("test"));
        let sequence = e.project().active_sequence;
        let track = e.apply(Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap().first();
        let layer = |track, kind: &str| TitleLayer { track, clip: NewClip { duration: Some(80), ..NewClip::new(Content::Generator { kind: kind.into() }, 0) } };
        let layers = vec![layer(0, "rectangle"), layer(1, "title")];
        e.apply(Command::AddTitle { track, start: 100, name: "Wing".into(), layers, placement: Placement::Overwrite }).unwrap();
        let clip = e.project().active().clips().find(|(_, c)| c.start == 100).unwrap().1.clone();
        let ids: Vec<Id> = e.project().title_of(&clip).unwrap().tracks.iter().rev().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
        for (frame, v) in [(5, 0.), (15, 100.)] {
            e.apply(Command::SetKey { clip: ids[0], path: "transform.opacity".into(), frame, value: Value::Num(v), ease: None }).unwrap();
        }
        (e, clip.id, ids)
    }

    #[test]
    fn the_layers_of_a_title_stand_under_it_on_the_time_of_the_film() {
        let (e, clip, ids) = title();
        let w = gather(e.project(), &[clip]);
        assert_eq!(w.clips, [clip, ids[0], ids[1]], "the title, then the text, then the shape below it");
        assert_eq!(w.layers, ids);
        assert_eq!([clip, ids[0], ids[1]].map(|id| w.outer(id).unwrap().id), [clip; 3]);
        let c = w.find(ids[0]).unwrap();
        assert_eq!((c.start, keys::keys_of(c, "transform.opacity")[1].t), (100, 15), "a keyframe at frame 15 stands at 115 of the film");
        assert_eq!(keys::neighbour(&w.seq, &w.clips, 100, true), Some(105));
        let said = |id: Id| kind(TrackKind::Video, w.find(id).unwrap(), id == clip);
        assert_eq!([clip, ids[0], ids[1]].map(said), ["title", "text", "shape"]);
    }

    #[test]
    fn a_still_title_is_listed_for_its_layers() {
        let (e, clip, _) = title();
        let s = e.project().active();
        let (ids, more) = shown(e.project(), &[s.find_clip(clip).unwrap()]);
        assert_eq!((ids, more), (vec![clip], 0));
    }
}
