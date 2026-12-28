//! What an edit changed, in the words of timeline_get, so that an agent that read the film once can go on from the answers.

use crate::args::{Clock, round};
use crate::{App, Cx, Kind, PERSON, ToolDef, describe, same_cut};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use vv_core::touch::{self, ClipEntry, InSequence, List, Run, What};
use vv_core::{Id, MediaItem, Project, Sequence};
use vv_mcp::ToolResult;

/// The most lines that an answer has about its own change, and about what others did before.
const LINES: usize = 30;
const LINES_OF_OTHERS: usize = 15;
/// The most characters, unless a few lines alone are longer.
const ROOM: usize = 8_000;
/// Films that are remembered for each agent, to tell what changed since.
const KEPT: usize = 12;

#[derive(Default)]
struct Told {
    project: u64,
    /// Films by the revisions that answers named.
    films: VecDeque<(u64, Arc<Project>)>,
    /// The film as the agent knows it from its readings and from the answers to its edits, and the last step in it.
    known: Option<(Arc<Project>, u64)>,
}

/// What each agent was told about the open film.
#[derive(Default)]
pub(crate) struct Films(Mutex<BTreeMap<String, Told>>);

impl Films {
    /// Another project was opened.
    pub fn forget(&self) {
        self.0.lock().clear();
    }

    fn of<T>(&self, who: &str, project: u64, f: impl FnOnce(&mut Told) -> T) -> T {
        let mut all = self.0.lock();
        let told = all.entry(who.to_owned()).or_default();
        if told.project != project {
            *told = Told { project, ..Default::default() };
        }
        f(told)
    }

    fn name(&self, who: &str, project: u64, revision: u64, film: &Arc<Project>) {
        self.of(who, project, |t| {
            t.films.retain(|f| f.0 != revision);
            t.films.push_back((revision, film.clone()));
            if t.films.len() > KEPT {
                t.films.pop_front();
            }
        });
    }

    fn at(&self, who: &str, project: u64, revision: u64) -> Option<Arc<Project>> {
        self.of(who, project, |t| t.films.iter().find(|f| f.0 == revision).map(|f| f.1.clone()))
    }
}

/// Whether an agent that knows the one film also knows the other. What the app learns about media by itself does not count.
fn same_film(a: &Project, b: &Project) -> bool {
    std::ptr::eq(a, b) || same_cut(a, b) && a.active_sequence == b.active_sequence && a.name == b.name && a.media.len() == b.media.len() && a.media.iter().zip(&b.media).all(|(x, y)| x.id == y.id && x.name == y.name)
}

/// The same for what stands on paper. It makes no reading of the timeline old, but the agent is told.
fn same_papers(a: &Project, b: &Project) -> bool {
    a.papers == b.papers && a.brand == b.brand && a.consents == b.consents
}

/// The keys of `now` that differ from `was`, with null for a key that is gone.
fn patch(was: &Value, now: &Value) -> Map<String, Value> {
    let empty = Map::new();
    let (was, now) = (was.as_object().unwrap_or(&empty), now.as_object().unwrap_or(&empty));
    let mut out: Map<String, Value> = now.iter().filter(|(k, v)| was.get(*k) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect();
    out.extend(was.keys().filter(|k| !now.contains_key(*k)).map(|k| (k.clone(), Value::Null)));
    out
}

fn clip(p: &Project, id: Id) -> Value {
    let Some((s, t, c)) = p.find_clip(id) else { return Value::Null };
    let mut v = describe::clip(p, s, t, c, false);
    v["track"] = t.id.into();
    v
}

/// The clips that an answer lists in full anyway, its own or those of the calls in a batch.
type Listed = BTreeMap<Id, Value>;

fn listed(answer: &Value) -> Listed {
    let results = answer["results"].as_array().into_iter().flatten().map(|r| &r["result"]);
    results.chain([answer]).filter_map(|r| r["clips"].as_array()).flatten().filter_map(|c| Some((c["id"].as_u64()?, c.clone()))).collect()
}

/// New clips in full, and by track the ids of those that the answer lists already.
fn new_clips(after: &Project, made: impl Iterator<Item = Id>, listed: &Listed) -> (Vec<Value>, Vec<Value>) {
    let mut there: Vec<(Id, Vec<Id>)> = vec![];
    let mut full = vec![];
    for id in made {
        let mut v = clip(after, id);
        let track = v["track"].as_u64().unwrap_or(0);
        let same = listed.get(&id).is_some_and(|l| {
            let mut l = l.clone();
            l["track"] = track.into();
            l == v
        });
        if !same {
            full.push(v.take());
        } else if let Some(t) = there.iter_mut().find(|t| t.0 == track) {
            t.1.push(id);
        } else {
            there.push((track, vec![id]));
        }
    }
    (full, there.into_iter().map(|(track, ids)| json!({ "track": track, "ids": ids })).collect())
}

/// What lies in a stretch that moved or went, and had something else happen to it. The lists tell what.
fn except(was: &Sequence, c: &InSequence, r: &Run) -> Vec<Id> {
    let clips = c.clips.changed.iter().map(|x| x.id).filter(|id| was.find_clip(*id).is_some_and(|(t, k)| r.tracks.contains(&t.id) && r.holds(k.start)));
    let scenes = c.scenes.changed.iter().filter(|x| r.scenes > 0 && was.scene(x.id).is_some_and(|x| r.holds(x.start))).map(|x| x.id);
    let markers = c.markers.changed.iter().filter(|x| r.markers > 0 && was.markers.iter().any(|m| m.id == x.id && r.holds(m.frame))).map(|x| x.id);
    let notes = c.notes.changed.iter().filter(|x| r.notes > 0 && was.note(x.id).is_some_and(|n| r.holds(n.frame))).map(|x| x.id);
    clips.chain(scenes).chain(markers).chain(notes).collect()
}

/// What timeline_get does not show of a change, by name.
fn unseen(c: &ClipEntry, m: &mut Map<String, Value>) {
    const MOST: usize = 8;
    if !c.settings.is_empty() {
        let mut names: Vec<Value> = c.settings.iter().take(MOST).map(|s| json!(s)).collect();
        if c.settings.len() > MOST {
            names.push(format!("and {} more", c.settings.len() - MOST).into());
        }
        m.insert("settings".into(), names.into());
    }
    let hidden = [What::Keyframes, What::Masks, What::Nodes, What::Layers, What::Links, What::Note, What::Label, What::Other];
    let what: Vec<&What> = c.what.iter().filter(|w| hidden.contains(w)).collect();
    if !what.is_empty() {
        m.insert("what".into(), json!(what));
    }
}

/// Puts things that changed in the same way on one line.
fn folded(list: Vec<(Id, Map<String, Value>)>) -> Vec<Value> {
    let mut lines: Vec<(Vec<Id>, Map<String, Value>)> = vec![];
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (id, m) in list {
        let i = *seen.entry(Value::Object(m.clone()).to_string()).or_insert(lines.len());
        if i == lines.len() {
            lines.push((vec![], m));
        }
        lines[i].0.push(id);
    }
    let mut out = vec![];
    for (ids, m) in lines {
        let mut v = json!({});
        match &ids[..] {
            [id] => v["id"] = json!(id),
            ids => v["ids"] = json!(ids),
        }
        for (k, x) in m {
            v[k] = x;
        }
        out.push(v);
    }
    out
}

fn group(o: &mut Value, key: &str, made: Vec<Value>, changed: Vec<Value>, gone: Vec<Id>) {
    let mut v = json!({});
    for (k, list) in [("new", made), ("changed", changed)] {
        if !list.is_empty() {
            v[k] = list.into();
        }
    }
    if !gone.is_empty() {
        v["gone"] = json!(gone);
    }
    if v.as_object().is_some_and(|m| !m.is_empty()) {
        o[key] = v;
    }
}

fn with_id(id: Id, m: Map<String, Value>) -> (Id, Map<String, Value>) {
    (id, m.into_iter().filter(|(k, _)| k != "id").collect())
}

/// One list of things that are shown by `show`, in the older film and in the newer one.
fn put<T>(o: &mut Value, key: &str, l: &List<T>, id: impl Fn(&T) -> Id, was: impl Fn(Id) -> Value, now: impl Fn(&T) -> Value) {
    let changed = l.changed.iter().map(|x| with_id(id(x), patch(&was(id(x)), &now(x)))).filter(|x| !x.1.is_empty()).collect();
    group(o, key, l.made.iter().map(&now).collect(), folded(changed), l.gone.iter().map(&id).collect());
}

fn track(p: &Project, id: Id) -> Value {
    let Some((s, t)) = p.sequences.iter().find_map(|s| s.track(id).map(|t| (s, t))) else { return Value::Null };
    let mut v = describe::track(p, s, t, Some((i64::MAX, i64::MAX)), false);
    if let Some(o) = v.as_object_mut() {
        o.remove("clips");
        o.remove("transitions");
    }
    v
}

fn head(s: &Sequence) -> Value {
    let at = Clock { rate: s.settings.rate, end: s.duration(), playhead: 0 };
    let marks = (s.mark_in.is_some() || s.mark_out.is_some()).then(|| json!([s.mark_in.map(|f| at.seconds(f)), s.mark_out.map(|f| at.seconds(f))]));
    json!({ "name": s.name, "settings": describe::settings(&s.settings), "marks": marks })
}

fn sequence(before: &Project, after: &Project, c: &InSequence, listed: &Listed) -> Option<Value> {
    let at = Clock { rate: c.now.settings.rate, end: c.end, playhead: 0 };
    let mut o = json!({ "id": c.sequence });
    if c.made {
        // The clip that shows a title has its layers.
        return (!c.title).then(|| {
            for (k, v) in [("name", json!(c.name)), ("new", true.into()), ("seconds", at.seconds(c.end).into()), ("clips", c.clips_now.into())] {
                o[k] = v;
            }
            o
        });
    }
    let was = before.sequence(c.sequence)?;
    if c.title {
        o["title"] = true.into();
        // Words and names of layers stand at the clip that shows the title.
        let changed = c.clips.changed.iter().map(|x| {
            let mut m = Map::new();
            unseen(x, &mut m);
            (x.id, m)
        });
        group(&mut o, "clips", vec![], folded(changed.filter(|x| !x.1.is_empty()).collect()), vec![]);
        return o.get("clips").is_some().then_some(o);
    }
    o["seconds"] = at.seconds(c.end).into();
    for (k, v) in patch(&head(was), &head(&c.now)) {
        o[k] = v;
    }
    if c.what.contains(&What::Sound) {
        o["what"] = json!(["sound"]);
    }
    let bare = |s: &Sequence| s.scenes.is_empty() && s.chapters.is_empty() && s.markers.is_empty() && s.notes.is_empty();
    if was.settings.rate != c.now.settings.rate && !(was.duration() == 0 && bare(was)) {
        // Every place is counted anew. An answer that lists all there is holds that already.
        let (full, there) = new_clips(after, c.now.clips().map(|x| x.1.id), listed);
        if full.is_empty() && !there.is_empty() && bare(&c.now) && c.now.tracks.iter().all(|t| t.transitions.is_empty()) && c.tracks.is_empty() && c.order.is_none() {
            o["clips"] = json!({ "listed": there });
            if !c.clips.gone.is_empty() {
                o["clips"]["gone"] = c.clips.gone.iter().map(|x| x.id).collect();
            }
            return Some(o);
        }
        o["left_out"] = json!({ "changes": c.clips_now, "clips": c.clips_now, "from": 0.0, "to": at.seconds(c.end) });
        return Some(o);
    }
    for (key, runs) in [("moved", &c.moved), ("cleared", &c.cleared)] {
        if runs.is_empty() {
            continue;
        }
        let lines: Vec<Value> = runs
            .iter()
            .map(|r| {
                let mut v = json!({ "from": at.seconds(r.from) });
                if key == "moved" {
                    v = json!({ "by": at.seconds(r.by), "by_frames": r.by, "from": at.seconds(r.from) });
                }
                if let Some(to) = r.to {
                    v["to"] = at.seconds(to).into();
                }
                if !r.tracks.is_empty() {
                    v["tracks"] = json!(r.tracks);
                }
                for (k, n) in [("clips", r.clips), ("scenes", r.scenes), ("markers", r.markers), ("notes", r.notes)] {
                    if n > 0 {
                        v[k] = n.into();
                    }
                }
                let others = except(was, c, r);
                if !others.is_empty() {
                    v["except"] = json!(others);
                }
                v
            })
            .collect();
        o[key] = lines.into();
    }
    let changed = c.clips.changed.iter().map(|x| {
        let mut m = patch(&clip(before, x.id), &clip(after, x.id));
        unseen(x, &mut m);
        with_id(x.id, m)
    });
    let (full, there) = new_clips(after, c.clips.made.iter().map(|x| x.id), listed);
    group(&mut o, "clips", full, folded(changed.filter(|x| !x.1.is_empty()).collect()), c.clips.gone.iter().map(|x| x.id).collect());
    if !there.is_empty() {
        o["clips"]["listed"] = there.into();
    }
    let now = |t: &touch::TrackEntry| {
        let mut v = track(after, t.id);
        v["index"] = t.index.into();
        v
    };
    let changed = c.tracks.changed.iter().map(|t| {
        let mut m = patch(&track(before, t.id), &track(after, t.id));
        let hidden: Vec<&What> = t.what.iter().filter(|w| [What::Sync, What::Style, What::Height].contains(w)).collect();
        if !hidden.is_empty() {
            m.insert("what".into(), json!(hidden));
        }
        with_id(t.id, m)
    });
    group(&mut o, "tracks", c.tracks.made.iter().map(now).collect(), folded(changed.filter(|x| !x.1.is_empty()).collect()), c.tracks.gone.iter().map(|t| t.id).collect());
    if let Some(order) = &c.order {
        o["track_order"] = json!(order);
    }
    let joint = |x: &touch::Joint| json!({ "id": x.transition.id, "track": x.track, "kind": x.transition.kind, "left": x.transition.left, "right": x.transition.right, "start": at.seconds(x.start), "end": at.seconds(x.end) });
    group(&mut o, "transitions", c.transitions.made.iter().map(joint).collect(), c.transitions.changed.iter().map(joint).collect(), c.transitions.gone.iter().map(|x| x.transition.id).collect());
    let scenes = |s: &Sequence, id: Id| {
        let mut v = describe::scenes(s, None).0.into_iter().find(|x| x["id"] == json!(id)).unwrap_or_default();
        // The number is the place among the scenes, so one new scene would change it for all that follow.
        v.as_object_mut().map(|o| o.remove("number"));
        v
    };
    put(&mut o, "scenes", &c.scenes, |x| x.id, |id| scenes(was, id), |x| scenes(&c.now, x.id));
    put(&mut o, "chapters", &c.chapters, |x| x.id, |_| Value::Null, |x| json!({ "id": x.id, "name": describe::clip_text(&x.name, 60) }));
    put(&mut o, "markers", &c.markers, |x| x.id, |id| was.markers.iter().find(|m| m.id == id).map_or(Value::Null, |m| describe::marker(m, &at)), |x| describe::marker(x, &at));
    let note = |x: &vv_core::Note| json!({ "id": x.id, "time": at.seconds(x.frame), "text": describe::clip_text(&x.text, 300), "by": x.by, "answers": x.answers.len() });
    put(&mut o, "notes", &c.notes, |x| x.id, |id| was.note(id).map_or(Value::Null, note), note);
    if let Some(r) = c.left_out {
        o["left_out"] = json!({ "changes": r.entries, "clips": r.clips, "from": at.seconds(r.from), "to": at.seconds(r.to) });
    }
    Some(o)
}

fn lines(v: &Value) -> usize {
    let of = |(k, x): (&String, &Value)| match x {
        Value::Array(a) if k == "sequences" => a.iter().map(lines).sum(),
        Value::Array(a) if a.iter().all(|x| x.is_object()) => a.len(),
        // Ids of what is gone stand on one line.
        Value::Array(a) => a.len().div_ceil(20),
        _ => lines(x),
    };
    v.as_object().map_or(0, |o| o.iter().map(of).sum())
}

/// What differs between two states of a film, in at most `most` lines.
fn between(before: &Project, after: &Project, most: usize, listed: &Listed) -> Value {
    let mut v = json!({});
    // Many small changes of one kind are one line, so more of them may fit than there are lines.
    for entries in [most * 12 + listed.len() * 2, most * 3, most, most / 3] {
        v = shown(before, after, entries.max(1), listed);
        if lines(&v) <= most && v.to_string().len() <= ROOM {
            break;
        }
    }
    v
}

fn shown(before: &Project, after: &Project, entries: usize, listed: &Listed) -> Value {
    let a = touch::account(before, after, entries);
    let mut v = json!({});
    let sequences: Vec<Value> = a.sequences.iter().filter_map(|s| sequence(before, after, s, listed)).collect();
    if !sequences.is_empty() {
        v["sequences"] = sequences.into();
    }
    let gone: Vec<Id> = a.gone.iter().filter(|g| before.sequence(g.id).is_some_and(|s| !s.title)).map(|g| g.id).collect();
    if !gone.is_empty() {
        v["gone_sequences"] = json!(gone);
    }
    let media = |p: &Project, id: Id| p.media(id).map_or(Value::Null, |m: &Arc<MediaItem>| describe::media(m, false));
    let file = |p: &Project, id: Id| p.media(id).map(|m| m.path.clone());
    let changed: Vec<_> = a
        .media
        .changed
        .iter()
        .map(|m| {
            let mut v = patch(&media(before, m.id), &media(after, m.id));
            if file(before, m.id) != file(after, m.id) {
                v.insert("what".into(), json!(["file"]));
            }
            with_id(m.id, v)
        })
        .filter(|x| !x.1.is_empty())
        .collect();
    group(&mut v, "media", a.media.made.iter().map(|m| json!({ "id": m.id, "name": m.name })).collect(), folded(changed), a.media.gone.iter().map(|m| m.id).collect());
    for (key, l) in [("bins", &a.bins), ("multicams", &a.cameras), ("cards", &a.papers)] {
        let named = |l: &[touch::Named]| l.iter().map(|m| json!({ "id": m.id, "name": m.name })).collect::<Vec<_>>();
        group(&mut v, key, named(&l.made), named(&l.changed), l.gone.iter().map(|m| m.id).collect());
    }
    let words = [(What::Brand, "brand"), (What::People, "who agreed to a copy of their voice or face"), (What::Treatment, "treatment"), (What::Cards, "order of the scene cards"), (What::Stage, "stage of the work")];
    let papers: Vec<&str> = words.iter().filter(|w| a.what.contains(&w.0)).map(|w| w.1).collect();
    if !papers.is_empty() {
        v["papers"] = json!(papers);
    }
    if a.what.contains(&What::Name) {
        v["project_name"] = after.name.clone().into();
    }
    if a.what.contains(&What::Note) {
        v["project_notes"] = describe::clip_text(&after.notes, 300).into();
    }
    if a.what.contains(&What::Open) {
        v["active_sequence"] = after.active_sequence.into();
    }
    let told: usize = a.sequences.iter().filter_map(|s| s.left_out).map(|r| r.entries).sum();
    if a.left_out > told {
        v["left_out"] = (a.left_out - told).into();
    }
    v
}

/// "Clips 3, 4 and 9 more between 12.4 and 20 s": where a film differs from an older state of it.
fn stretch(before: &Project, after: &Project) -> String {
    let a = touch::account(before, after, usize::MAX);
    let parts: Vec<String> = a
        .sequences
        .iter()
        .filter(|s| !s.title)
        .take(3)
        .map(|s| {
            let was = before.sequence(s.sequence);
            let at = |f: i64| round(s.now.settings.rate.seconds(f));
            let mut n = 0;
            let (mut from, mut to) = (i64::MAX, i64::MIN);
            let mut take = |a: i64, b: i64, clips: usize| {
                n += clips;
                (from, to) = (from.min(a), to.max(b));
            };
            s.clips.made.iter().chain(&s.clips.changed).chain(&s.clips.gone).for_each(|c| take(c.start, c.end, 1));
            s.clips.changed.iter().filter_map(|c| was.and_then(|s| s.find_clip(c.id))).for_each(|(_, c)| take(c.start, c.end(), 0));
            s.moved.iter().for_each(|r| take(r.from.min(r.from + r.by), r.to.unwrap_or(s.end).max(s.end), r.clips));
            s.cleared.iter().for_each(|r| take(r.from, r.to.unwrap_or(s.end), r.clips));
            let clips = if n == 1 { "1 clip".to_string() } else { format!("{n} clips") };
            match n {
                0 => format!("tracks, scenes, markers or settings of sequence {}", s.sequence),
                _ => format!("{clips} of sequence {} between {} and {} s", s.sequence, at(from.max(0)), at(to)),
            }
        })
        .collect();
    if parts.is_empty() { String::new() } else { format!(" Since then these changed: {}.", parts.join(", ")) }
}

impl App {
    /// The film and its revision, which belong together also while someone else edits.
    pub(crate) fn film(&self) -> (Arc<Project>, u64) {
        loop {
            let r = self.session.revision();
            let p = self.session.project();
            if self.session.revision() == r {
                return (p, r);
            }
        }
    }

    /// Adds to an answer what the call changed, and what others changed since the last answer about the film. `start` and
    /// `made` are the film and the latest step from before the call, and `was` is the project that was open then.
    pub(crate) fn tell_changes(&self, who: &str, def: &ToolDef, arguments: &Value, (start, made, was): (&Arc<Project>, u64, u64), result: &mut ToolResult) {
        let project = self.session.project_id();
        let (now, revision) = self.film();
        let last = self.last_step();
        let Some(v) = result.structured.as_mut().filter(|v| v.is_object()) else { return };
        if def.kind == Kind::Read {
            // An answer that names its revision can be edited from.
            if v["revision"].as_u64() == Some(revision) {
                let part = ["from", "to", "scene", "tracks"].iter().any(|k| !arguments[*k].is_null()) || arguments["detail"] == "outline";
                self.films.name(who, project, revision, &now);
                self.films.of(who, project, |t| {
                    if t.known.is_none() || def.name == "timeline_get" && !part {
                        t.known = Some((now, last));
                    }
                });
            }
            return;
        }
        if project != was {
            self.films.name(who, project, revision, &now);
            return;
        }
        let known = self.films.of(who, project, |t| t.known.clone());
        let steps = self.session.steps().0;
        // The first save of a film gives it the name of the file, without a step.
        let own = matches!(def.name, "undo" | "redo") || def.name == "project_save" && last == made || steps.iter().any(|s| s.id > made && s.who == who);
        let dry = v["dry_run"] == json!(true);
        // Without a step of its own, whatever is different was done by others, or by a job that the caller left alone.
        let until = if own { start } else { &now };
        if let Some((known, step)) = known.filter(|k| who != PERSON && !(same_film(&k.0, until) && same_papers(&k.0, until))) {
            let mine = !own && steps.iter().any(|s| s.id > step && s.who == who);
            v[if mine { "changed" } else { "others" }] = between(&known, until, LINES_OF_OTHERS, &Listed::new());
        }
        if !dry && (own || same_film(start, &now)) && v.get("changed").is_none() {
            let c = between(start, &now, LINES, &listed(v));
            if c.as_object().is_some_and(|c| !c.is_empty()) {
                v["changed"] = c;
            }
        }
        if ["revision", "changed", "others"].iter().any(|k| v.get(*k).is_some()) {
            v["revision"] = revision.into();
            self.films.name(who, project, revision, &now);
            self.films.of(who, project, |t| t.known = Some((now, last)));
        }
    }

    /// The step that was made last, to tell steps apart that come after it.
    pub(crate) fn last_step(&self) -> u64 {
        let (undo, redo) = self.session.steps();
        undo.iter().chain(&redo).map(|s| s.id).max().unwrap_or(0)
    }
}

impl Cx<'_> {
    /// Refuses when the film is another than the one the agent knows by its revision. What the app learned about media in
    /// between is no reason.
    pub(crate) fn known(&self, revision: u64) -> Result<(), crate::Stop> {
        let Some(want) = self.args.int("revision").map(|r| r as u64).filter(|r| *r != revision) else { return Ok(()) };
        let old = self.app.films.at(self.who, self.seen.project, want);
        let now = self.project();
        if old.as_ref().is_some_and(|old| same_film(old, &now)) {
            return Ok(());
        }
        let what = old.map(|old| stretch(&old, &now)).unwrap_or_default();
        let next = if what.is_empty() { "Read it again before you edit.".to_string() } else { format!("Read it again before you edit, then pass {revision}.") };
        Err(format!("The project is now at revision {revision}, not {want}, so nothing was changed.{what} {next}").into())
    }
}

/// Puts the account of a dry run into its answer. Nothing else can tell what it would have changed.
pub(crate) fn would_change(result: &mut Value, before: &Project, after: &Project) {
    let c = between(before, after, LINES, &listed(result));
    if c.as_object().is_some_and(|c| !c.is_empty()) {
        result["changed"] = c;
    }
}
