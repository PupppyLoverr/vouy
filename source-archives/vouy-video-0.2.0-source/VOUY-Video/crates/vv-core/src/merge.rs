//! Takes one step back, or brings it back, while later steps stay. A step is the difference between the film before and
//! after it. That difference is undone on the film as it is now, part by part. Where the film changed in the same part
//! since, nothing is guessed: the answer names the part and the caller refuses.

use crate::model::*;
use crate::ops;
use crate::papers::{Cast, Finding, Footage, Papers, SceneCard};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Names what stands in the way, for the end of a sentence: "the clip 'Rain', which was changed since".
pub type Clash = String;

fn leaf<T: PartialEq + Clone>(cur: &mut T, base: &T, theirs: &T, what: &str) -> Result<(), Clash> {
    if base == theirs || cur == theirs {
        return Ok(());
    }
    if cur == base {
        *cur = theirs.clone();
        Ok(())
    } else {
        Err(format!("{what}, which was changed since"))
    }
}

macro_rules! leaves {
    ($cur:expr, $base:expr, $theirs:expr, $what:expr; $($field:ident),+) => {
        $(leaf(&mut $cur.$field, &$base.$field, &$theirs.$field, $what)?;)+
    };
}

trait Item: PartialEq + Clone {
    const KIND: &'static str;
    fn id(&self) -> Id;
    fn name(&self) -> String;
    fn merge(cur: &mut Self, base: &Self, theirs: &Self) -> Result<(), Clash> {
        leaf(cur, base, theirs, &format!("{} '{}'", Self::KIND, base.name()))
    }
}

macro_rules! item {
    ($t:ty, $kind:expr, $name:expr) => {
        impl Item for $t {
            const KIND: &'static str = $kind;
            fn id(&self) -> Id {
                self.id
            }
            fn name(&self) -> String {
                $name(self)
            }
        }
    };
}

item!(Arc<Clip>, "the clip", |c: &Arc<Clip>| c.name.clone());
item!(Arc<MediaItem>, "the media item", |m: &Arc<MediaItem>| m.name.clone());
item!(Arc<Multicam>, "the camera set", |m: &Arc<Multicam>| m.name.clone());
item!(Marker, "the marker", |m: &Marker| m.name.clone());
item!(Note, "the note", |n: &Note| n.text.chars().take(24).collect());
item!(Transition, "the transition", |t: &Transition| t.kind.clone());

item!(Arc<Cast>, "the cast card", |c: &Arc<Cast>| c.name.clone());
item!(Arc<Finding>, "the finding", |f: &Arc<Finding>| f.text.chars().take(24).collect());

impl Item for Arc<Footage> {
    const KIND: &'static str = "the footage card";
    fn id(&self) -> Id {
        self.media
    }
    fn name(&self) -> String {
        self.about.chars().take(24).collect()
    }
}

/// A card without its links to the timeline. Those go by themselves when a clip or a scene goes.
fn unlinked(c: &SceneCard) -> SceneCard {
    let mut c = c.clone();
    (c.scene, c.state, c.version) = (None, Default::default(), None);
    c.shots.iter_mut().for_each(|s| s.clip = None);
    c
}

impl Item for Arc<SceneCard> {
    const KIND: &'static str = "the card";
    fn id(&self) -> Id {
        self.id
    }
    fn name(&self) -> String {
        self.name.clone()
    }
    fn merge(cur: &mut Self, base: &Self, theirs: &Self) -> Result<(), Clash> {
        if base == theirs || cur == theirs {
            return Ok(());
        }
        if cur == base {
            *cur = theirs.clone();
            return Ok(());
        }
        let now = cur.clone();
        if unlinked(base) != unlinked(theirs) {
            if unlinked(cur) != unlinked(base) {
                return Err(format!("the card '{}', which was changed since", base.name));
            }
            *cur = theirs.clone();
        }
        // Each link by itself: what differs from the step stays as it is now.
        let c = Arc::make_mut(cur);
        let pick = |now, base, theirs| if now == base { theirs } else { now };
        if (now.scene, now.state) == (base.scene, base.state) {
            (c.scene, c.state) = (theirs.scene, theirs.state);
        } else {
            (c.scene, c.state) = (now.scene, now.state);
        }
        c.version = pick(now.version, base.version, theirs.version);
        let clip = |of: &SceneCard, id: Id| of.shots.iter().find(|s| s.id == id).and_then(|s| s.clip);
        for s in &mut c.shots {
            s.clip = pick(clip(&now, s.id), clip(base, s.id), clip(theirs, s.id));
        }
        Ok(())
    }
}

impl Item for Arc<Track> {
    const KIND: &'static str = "the track";
    fn id(&self) -> Id {
        self.id
    }
    fn name(&self) -> String {
        self.name.clone()
    }
    fn merge(cur: &mut Self, base: &Self, theirs: &Self) -> Result<(), Clash> {
        if Arc::ptr_eq(base, theirs) {
            return Ok(());
        }
        if Arc::ptr_eq(cur, base) {
            *cur = theirs.clone();
            return Ok(());
        }
        let c = Arc::make_mut(cur);
        let Track { id: _, kind: _, name: _, role: _, clips: _, transitions: _, locked: _, locked_by: _, muted: _, solo: _, hidden: _, sync: _, height: _, channel: _, style: _ } = &**base;
        let what = format!("the settings of track '{}'", base.name);
        leaves!(c, base, theirs, &what; kind, name, role, locked, locked_by, muted, solo, hidden, sync, height, channel, style);
        list(&mut c.clips, &base.clips, &theirs.clips, false)?;
        c.clips.sort_by_key(|x| x.start);
        if let Some(w) = c.clips.windows(2).find(|w| w[0].end() > w[1].start) {
            return Err(format!("the space on track '{}' around '{}', which is taken now", c.name, w[1].name));
        }
        list(&mut c.transitions, &base.transitions, &theirs.transitions, false)
    }
}

impl Item for Arc<Sequence> {
    const KIND: &'static str = "the sequence";
    fn id(&self) -> Id {
        self.id
    }
    fn name(&self) -> String {
        self.name.clone()
    }
    fn merge(cur: &mut Self, base: &Self, theirs: &Self) -> Result<(), Clash> {
        if Arc::ptr_eq(base, theirs) {
            return Ok(());
        }
        if Arc::ptr_eq(cur, base) {
            *cur = theirs.clone();
            return Ok(());
        }
        let c = Arc::make_mut(cur);
        leaf(&mut c.name, &base.name, &theirs.name, "the name of the sequence")?;
        leaf(&mut c.settings, &base.settings, &theirs.settings, "the settings of the film")?;
        let Sequence { id: _, name: _, settings: _, tracks: _, markers: _, mark_in: _, mark_out: _, master: _, chapters: _, scenes: _, title: _, notes: _, main } = &**base;
        leaf(&mut c.main, main, &theirs.main, "which film this one was made from")?;
        leaf(&mut c.title, &base.title, &theirs.title, "the settings of the film")?;
        leaf(&mut c.mark_in, &base.mark_in, &theirs.mark_in, "the marked range")?;
        leaf(&mut c.mark_out, &base.mark_out, &theirs.mark_out, "the marked range")?;
        leaf(&mut c.master, &base.master, &theirs.master, "the master sound")?;
        leaf(&mut c.chapters, &base.chapters, &theirs.chapters, "the list of chapters")?;
        leaf(&mut c.scenes, &base.scenes, &theirs.scenes, "the list of scenes")?;
        list(&mut c.tracks, &base.tracks, &theirs.tracks, true)?;
        list(&mut c.markers, &base.markers, &theirs.markers, false)?;
        c.markers.sort_by_key(|m| m.frame);
        list(&mut c.notes, &base.notes, &theirs.notes, false)?;
        c.notes.sort_by_key(|n| n.frame);
        Ok(())
    }
}

/// Merges a list of things with ids. With `ordered`, a changed order is taken back too.
fn list<T: Item>(cur: &mut Vec<T>, base: &[T], theirs: &[T], ordered: bool) -> Result<(), Clash> {
    if base == theirs {
        return Ok(());
    }
    let b: HashMap<Id, &T> = base.iter().map(|x| (x.id(), x)).collect();
    let t: HashMap<Id, &T> = theirs.iter().map(|x| (x.id(), x)).collect();
    let mut out: Vec<T> = Vec::with_capacity(cur.len());
    let mut seen = HashSet::new();
    for mut c in cur.drain(..) {
        seen.insert(c.id());
        match (b.get(&c.id()), t.get(&c.id())) {
            (Some(bb), Some(tt)) => {
                T::merge(&mut c, bb, tt)?;
                out.push(c);
            }
            (Some(bb), None) if c == **bb => {}
            (Some(bb), None) => return Err(format!("{} '{}', which was changed since", T::KIND, bb.name())),
            (None, Some(tt)) => return Err(format!("{} '{}', which is there again in another form", T::KIND, tt.name())),
            (None, None) => out.push(c),
        }
    }
    for bb in base.iter().filter(|x| !seen.contains(&x.id())) {
        if t.get(&bb.id()).is_some_and(|tt| *tt != bb) {
            return Err(format!("{} '{}', which was removed since", T::KIND, bb.name()));
        }
    }
    for (k, tt) in theirs.iter().enumerate().filter(|(_, x)| !b.contains_key(&x.id())) {
        let at = theirs[..k].iter().rev().find_map(|n| out.iter().position(|o| o.id() == n.id())).map_or(0, |i| i + 1);
        out.insert(at, tt.clone());
    }
    if ordered {
        let both = |of: &[T], other: &HashMap<Id, &T>| of.iter().map(|x| x.id()).filter(|id| other.contains_key(id)).collect::<Vec<Id>>();
        let (was, want) = (both(base, &t), both(theirs, &b));
        if was != want {
            let slots: Vec<usize> = out.iter().enumerate().filter(|(_, o)| was.contains(&o.id())).map(|(i, _)| i).collect();
            if slots.iter().map(|i| out[*i].id()).collect::<Vec<_>>() != was {
                return Err(format!("the order of {}s, which was changed since", T::KIND.trim_start_matches("the ")));
            }
            let moved: Vec<T> = want.iter().filter_map(|id| out.iter().find(|o| o.id() == *id).cloned()).collect();
            for (slot, item) in slots.into_iter().zip(moved) {
                out[slot] = item;
            }
        }
    }
    *cur = out;
    Ok(())
}

fn papers(cur: Option<&Papers>, base: Option<&Papers>, theirs: Option<&Papers>) -> Result<Option<Papers>, Clash> {
    if base == theirs {
        return Ok(cur.cloned());
    }
    let none = Papers::default();
    let (mut c, b, t) = (cur.cloned().unwrap_or_default(), base.unwrap_or(&none), theirs.unwrap_or(&none));
    let Papers { sequence, treatment, footage, scenes, cast, findings, run: _ } = b;
    if c.sequence == 0 || c.sequence == *sequence && t.sequence != 0 {
        c.sequence = t.sequence;
    }
    leaf(&mut c.treatment, treatment, &t.treatment, "the treatment")?;
    list(&mut c.footage, footage, &t.footage, false)?;
    list(&mut c.scenes, scenes, &t.scenes, true)?;
    list(&mut c.cast, cast, &t.cast, false)?;
    list(&mut c.findings, findings, &t.findings, false)?;
    Ok(Some(c).filter(|c| !c.is_empty()))
}

/// The film as it is now, with the change from `base` to `theirs` made to it. To take a step back, `base` is the film after
/// the step and `theirs` the film before it. To bring it back, the other way round.
pub fn carry(cur: &Project, base: &Project, theirs: &Project) -> Result<Project, Clash> {
    let mut p = cur.clone();
    // The state of the run and the consents are the same in every step, so what the film has now stays.
    let Project { version: _, name: _, notes: _, media: _, bins: _, multicams: _, sequences: _, active_sequence: _, next_id: _, uid: _, papers: _, consents: _, brand } = base;
    leaf(&mut p.name, &base.name, &theirs.name, "the name of the film")?;
    leaf(&mut p.brand, brand, &theirs.brand, "the brand of the film")?;
    p.papers = papers(p.papers.as_deref(), base.papers.as_deref(), theirs.papers.as_deref())?.map(Arc::new);
    leaf(&mut p.notes, &base.notes, &theirs.notes, "the notes of the film")?;
    leaf(&mut p.bins, &base.bins, &theirs.bins, "the list of bins")?;
    list(&mut p.media, &base.media, &theirs.media, false)?;
    list(&mut p.multicams, &base.multicams, &theirs.multicams, false)?;
    list(&mut p.sequences, &base.sequences, &theirs.sequences, true)?;
    if base.active_sequence != theirs.active_sequence && p.active_sequence == base.active_sequence {
        p.active_sequence = theirs.active_sequence;
    }
    if p.sequence(p.active_sequence).is_none() {
        p.active_sequence = if p.sequence(cur.active_sequence).is_some() { cur.active_sequence } else { p.sequences.iter().find(|s| !s.title).or(p.sequences.first()).map_or(0, |s| s.id) };
    }
    if p.sequences.is_empty() {
        return Err("the last sequence of the film, which cannot go".into());
    }
    p.next_id = p.next_id.max(theirs.next_id).max(base.next_id);
    ops::tidy(&mut p);
    let known = crate::query::faults(cur);
    match crate::query::faults(&p).into_iter().find(|f| !known.contains(f)) {
        Some(f) => Err(format!("something that the film needs now ({})", f.trim_end_matches('.'))),
        None => Ok(p),
    }
}
