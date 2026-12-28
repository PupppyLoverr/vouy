//! Brings an older reading of a film up to date from the account of an edit alone, as a program that edits has to do it.

#![allow(dead_code)]

use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use vv_core::touch::{Account, InSequence, List, Run};
use vv_core::*;

fn renew<T: Clone>(v: &mut Vec<T>, l: &List<T>, id: impl Fn(&T) -> Id) {
    v.retain(|x| !l.gone.iter().chain(&l.changed).any(|g| id(g) == id(x)));
    v.extend(l.changed.iter().chain(&l.made).cloned());
}

fn by(runs: &[Run], start: i64, of: impl Fn(&Run) -> bool) -> i64 {
    runs.iter().filter(|r| of(r) && r.holds(start)).map(|r| r.by).sum()
}

fn sequence(b: &Sequence, c: &InSequence) -> Sequence {
    let mut s = b.clone();
    for t in &mut s.tracks {
        let t = Arc::make_mut(t);
        t.clips.retain(|x| !c.cleared.iter().any(|r| r.tracks.contains(&t.id) && r.holds(x.start)));
        for x in &mut t.clips {
            let d = by(&c.moved, x.start, |r| r.tracks.contains(&t.id));
            Arc::make_mut(x).start += d;
        }
    }
    s.tracks.retain(|t| !c.tracks.gone.iter().any(|g| g.id == t.id));
    for n in &c.tracks.changed {
        let t = s.tracks.iter_mut().find(|t| t.id == n.id).expect("a changed track was there before");
        *t = Arc::new(Track { clips: t.clips.clone(), transitions: t.transitions.clone(), ..(*n.track).clone() });
    }
    for n in &c.tracks.made {
        s.tracks.insert(n.index, Arc::new(Track { clips: vec![], transitions: vec![], ..(*n.track).clone() }));
    }
    if let Some(o) = &c.order {
        s.tracks.sort_by_key(|t| o.iter().position(|x| *x == t.id));
    }
    let listed: Vec<Id> = c.clips.gone.iter().chain(&c.clips.changed).map(|x| x.id).collect();
    for t in &mut s.tracks {
        let t = Arc::make_mut(t);
        t.clips.retain(|x| !listed.contains(&x.id));
        t.transitions.retain(|x| !c.transitions.gone.iter().chain(&c.transitions.changed).any(|j| j.transition.id == x.id));
        t.clips.extend(c.clips.changed.iter().chain(&c.clips.made).filter(|x| x.track == t.id).map(|x| x.clip.clone()));
        t.transitions.extend(c.transitions.changed.iter().chain(&c.transitions.made).filter(|x| x.track == t.id).map(|x| x.transition.clone()));
    }
    for m in &mut s.markers {
        m.frame += by(&c.moved, m.frame, |r| r.markers > 0);
    }
    for n in &mut s.notes {
        n.frame += by(&c.moved, n.frame, |r| r.notes > 0);
    }
    for x in &mut s.scenes {
        x.start += by(&c.moved, x.start, |r| r.scenes > 0);
    }
    renew(&mut s.markers, &c.markers, |x| x.id);
    renew(&mut s.notes, &c.notes, |x| x.id);
    renew(&mut s.scenes, &c.scenes, |x| x.id);
    renew(&mut s.chapters, &c.chapters, |x| x.id);
    s.name = c.name.clone();
    if !c.what.is_empty() {
        let n = &c.now;
        (s.settings, s.title, s.mark_in, s.mark_out, s.master) = (n.settings.clone(), n.title, n.mark_in, n.mark_out, n.master.clone());
    }
    s
}

/// The same sequence with its lists in an order that does not depend on how they were written.
fn sorted(mut s: Sequence) -> Sequence {
    for t in &mut s.tracks {
        let t = Arc::make_mut(t);
        t.clips.sort_by_key(|c| c.start);
        t.transitions.sort_by_key(|x| x.id);
    }
    s.markers.sort_by_key(|x| x.id);
    s.notes.sort_by_key(|x| x.id);
    s.scenes.sort_by_key(|x| x.start);
    s.chapters.sort_by_key(|x| x.id);
    s
}

/// What a client keeps of a film: only what it was told in JSON.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// By sequence and clip: track, start, end, name, words.
    clips: BTreeMap<(Id, Id), (Id, i64, i64, String, Option<String>)>,
    /// By sequence and track: name, group.
    tracks: BTreeMap<(Id, Id), (String, String)>,
    /// By kind, sequence and id: start, end, name.
    things: BTreeMap<(&'static str, Id, Id), (i64, i64, String)>,
}

impl Reading {
    pub fn of(p: &Project) -> Reading {
        let mut r = Reading::default();
        for s in &p.sequences {
            for t in &s.tracks {
                r.tracks.insert((s.id, t.id), (t.name.clone(), t.group().key().into()));
            }
            for (t, c) in s.clips() {
                let words = c.params.get("text").map(|t| t.value.text()).or_else(|| p.title_of(c).and_then(|_| p.title_text(c)));
                r.clips.insert((s.id, c.id), (t.id, c.start, c.end(), c.name.clone(), words));
            }
            r.things.extend(s.markers.iter().map(|m| (("markers", s.id, m.id), (m.frame, m.frame + m.duration, m.name.clone()))));
            r.things.extend(s.notes.iter().map(|m| (("notes", s.id, m.id), (m.frame, m.frame, m.text.clone()))));
            r.things.extend(s.scenes.iter().map(|m| (("scenes", s.id, m.id), (m.start, m.end(), m.name.clone()))));
        }
        r
    }

    /// Uses nothing but the JSON of an account. A new sequence has to be read, so it is taken from `now`.
    pub fn follow(&mut self, account: &Value, now: &Reading) {
        let int = |v: &Value, k: &str| v[k].as_i64().unwrap_or(0);
        let id = |v: &Value| v["id"].as_u64().unwrap();
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        let list = |v: &Value, k: &str, how: &str| v[k][how].as_array().cloned().unwrap_or_default();
        for g in account["gone"].as_array().into_iter().flatten() {
            self.forget(id(g));
        }
        for s in account["sequences"].as_array().into_iter().flatten() {
            let q = s["sequence"].as_u64().unwrap();
            if s["made"].as_bool() == Some(true) {
                self.clips.extend(now.clips.range((q, 0)..(q + 1, 0)).map(|(k, v)| (*k, v.clone())));
                self.tracks.extend(now.tracks.range((q, 0)..(q + 1, 0)).map(|(k, v)| (*k, v.clone())));
                self.things.extend(now.things.iter().filter(|(k, _)| k.1 == q).map(|(k, v)| (*k, v.clone())));
                continue;
            }
            let runs = |k: &str| s[k].as_array().cloned().unwrap_or_default();
            let holds = |r: &Value, start: i64| start >= int(r, "from") && r["to"].as_i64().is_none_or(|t| start < t);
            let on = |r: &Value, t: Id| r["tracks"].as_array().unwrap().iter().any(|x| x.as_u64() == Some(t));
            let gone: Vec<Id> = list(s, "tracks", "gone").iter().map(id).collect();
            self.tracks.retain(|k, _| k.0 != q || !gone.contains(&k.1));
            for t in list(s, "tracks", "made").iter().chain(&list(s, "tracks", "changed")) {
                self.tracks.insert((q, id(t)), (text(t, "name"), text(t, "group")));
            }
            self.clips.retain(|k, c| k.0 != q || !gone.contains(&c.0) && !runs("cleared").iter().any(|r| on(r, c.0) && holds(r, c.1)));
            for (_, c) in self.clips.iter_mut().filter(|(k, _)| k.0 == q) {
                let d: i64 = runs("moved").iter().filter(|r| on(r, c.0) && holds(r, c.1)).map(|r| int(r, "by")).sum();
                (c.1, c.2) = (c.1 + d, c.2 + d);
            }
            for c in list(s, "clips", "gone") {
                self.clips.remove(&(q, id(&c)));
            }
            for c in list(s, "clips", "changed").iter().chain(&list(s, "clips", "made")) {
                self.clips.insert((q, id(c)), (c["track"].as_u64().unwrap(), int(c, "start"), int(c, "end"), text(c, "name"), c["words"].as_str().map(String::from)));
            }
            for (kind, start, name) in [("markers", "frame", "name"), ("notes", "frame", "text"), ("scenes", "start", "name")] {
                for (_, x) in self.things.iter_mut().filter(|(k, _)| k.0 == kind && k.1 == q) {
                    let d: i64 = runs("moved").iter().filter(|r| int(r, kind) > 0 && holds(r, x.0)).map(|r| int(r, "by")).sum();
                    (x.0, x.1) = (x.0 + d, x.1 + d);
                }
                for x in list(s, kind, "gone") {
                    self.things.remove(&(kind, q, id(&x)));
                }
                for x in list(s, kind, "changed").iter().chain(&list(s, kind, "made")) {
                    self.things.insert((kind, q, id(x)), (int(x, start), int(x, start) + int(x, "duration"), text(x, name)));
                }
            }
        }
    }

    fn forget(&mut self, q: Id) {
        self.clips.retain(|k, _| k.0 != q);
        self.tracks.retain(|k, _| k.0 != q);
        self.things.retain(|k, _| k.1 != q);
    }
}

fn entries(a: &Account) -> usize {
    let own = |s: &InSequence| (s.made || !s.what.is_empty() || s.order.is_some()) as usize;
    let of = |s: &InSequence| {
        own(s) + s.moved.len() + s.cleared.len() + s.clips.len() + s.tracks.len() + s.transitions.len() + s.scenes.len() + s.chapters.len() + s.markers.len() + s.notes.len()
    };
    !a.what.is_empty() as usize + a.sequences.iter().map(of).sum::<usize>() + a.media.len() + a.bins.len() + a.cameras.len() + a.gone.len()
}

/// What is wrong with the account of an edit, if anything.
pub fn check(before: &Project, after: &Project) -> Vec<String> {
    let mut v = vec![];
    let whole = touch::account(before, after, usize::MAX);
    if whole.left_out != 0 || whole.sequences.iter().any(|s| s.left_out.is_some()) {
        v.push("an account with room for everything left something out".into());
    }
    for a in &after.sequences {
        let now = match (before.sequence(a.id), whole.sequences.iter().find(|s| s.sequence == a.id)) {
            (Some(b), None) => (**b).clone(),
            (Some(b), Some(c)) => sequence(b, c),
            (None, Some(c)) => (*c.now).clone(),
            (None, None) => {
                v.push("a new sequence is not told".into());
                continue;
            }
        };
        if sorted(now) != sorted((**a).clone()) {
            v.push("the account does not lead to the film".into());
        }
    }
    let now = Reading::of(after);
    let mut r = Reading::of(before);
    r.follow(&serde_json::to_value(&whole).unwrap(), &now);
    if r != now {
        v.push("the account in JSON does not lead to the film".into());
    }
    let most = 12;
    let short = touch::account(before, after, most);
    if entries(&short) > most || short.lines().len() > most + 1 {
        v.push(format!("an account of {most} entries is too long"));
    }
    if entries(&short) + short.left_out != entries(&whole) {
        v.push("the count of what was left out is wrong".into());
    }
    if (*before == *after) != whole.is_empty() {
        // Ids that were used up are the only thing that may differ without a word.
        let mut same = before.clone();
        same.next_id = after.next_id;
        same.uid = after.uid.clone();
        if (same == *after) != whole.is_empty() {
            v.push("a change without a word, or words without a change".into());
        }
    }
    v
}
