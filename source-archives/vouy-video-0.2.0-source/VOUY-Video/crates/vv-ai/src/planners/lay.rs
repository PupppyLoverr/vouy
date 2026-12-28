//! Puts a scene card on the timeline: its shots, the voice, what people say in the footage, and its music. A card that was laid
//! before keeps its clips. Only what is missing is added, so laying twice doubles nothing.

use super::board::{EMPTY, footage, stand_in, words_for};
use super::cards::{draw_shot, language_name, language_of};
use super::kit::{Draft, clock, plural};
use super::quotes::{alike, played, talks};
use super::rough::voice::{reading, speak};
use super::text::{shorten, words_of};
use crate::{AiError, Plan, Result, Toolbox};
use vv_core::edit::{ClipPatch, Edge, NewClip, ScenePatch, TrackPatch};
use vv_core::papers::*;
use vv_core::*;

#[derive(Clone, Debug)]
pub struct LayScene {
    /// A voice of this computer. Empty takes the usual one.
    pub voice: String,
    /// Speak the narration.
    pub speak: bool,
    /// Plan only: nothing is spoken, and lengths are estimates.
    pub sketch: bool,
}

impl Default for LayScene {
    fn default() -> Self {
        LayScene { voice: String::new(), speak: true, sketch: false }
    }
}

/// A plan that lays one scene, and what it comes to.
#[derive(Clone, Debug)]
pub struct Laid {
    pub plan: Plan,
    pub scene: Id,
    /// Frames.
    pub start: i64,
    pub end: i64,
    pub shots: usize,
    /// Shots that still wait for a picture.
    pub empty: Vec<String>,
    /// Shots that were there already.
    pub kept: usize,
    /// Lines of narration that are spoken now.
    pub spoken: usize,
}

const LEAD: f64 = 0.15;
const REST: f64 = 0.4;

struct Item {
    shot: ShotCard,
    /// The place in the footage whose picture and sound this shot plays.
    take: Option<Quote>,
    /// The words of somebody are heard over another picture.
    over: Option<Quote>,
    /// Lines of narration that begin with this shot.
    say: Vec<usize>,
    /// Holds its place, whatever is on the card.
    missing: bool,
    clip: Option<(i64, i64)>,
}

impl Item {
    fn new(shot: ShotCard) -> Item {
        Item { shot, take: None, over: None, say: vec![], missing: false, clip: None }
    }

    fn talks(&self) -> bool {
        self.take.is_some() || self.over.is_some()
    }

    fn quote(&self) -> Option<Quote> {
        self.take.or(self.over)
    }
}

struct Line {
    text: String,
    item: Option<MediaItem>,
    seconds: f64,
    there: bool,
}

/// The shots of a card with the words that belong to them. Words without a shot get one.
fn items(p: &Project, card: &SceneCard, warnings: &mut Vec<String>) -> (Vec<Item>, Vec<Line>) {
    let mut out: Vec<Item> = card.shots.iter().cloned().map(Item::new).collect();
    let mut lines = vec![];
    let mut at = 0;
    let mut unsaid = 0;
    let same = |s: &ShotCard, text: &str| !s.text.trim().is_empty() && (alike(&s.text, text) >= 0.9);
    let within = |s: &ShotCard, text: &str| {
        let (a, b) = (words_of(&s.text), words_of(text));
        a.len().min(b.len()) >= 3 && (b.windows(a.len().max(1)).any(|w| w == &a[..]) || a.windows(b.len().max(1)).any(|w| w == &b[..]))
    };
    for w in card.words.iter().filter(|w| !w.text.trim().is_empty()) {
        let text = w.text.trim();
        let hit = (at..out.len()).chain(0..at.min(out.len())).find(|i| same(&out[*i].shot, text)).or_else(|| (at..out.len()).find(|i| within(&out[*i].shot, text)));
        match w.how {
            How::OnScreen => {
                if let Some(i) = hit {
                    at = i + 1;
                } else {
                    out.insert(at, Item::new(ShotCard { text: text.into(), body: Some(Body::Statement), ..Default::default() }));
                    at += 1;
                }
            }
            How::Dialogue => {
                let take = w.takes.first().copied().filter(|q| q.to > q.from && p.media(q.media).is_some());
                let i = hit.filter(|i| !out[*i].talks()).unwrap_or_else(|| {
                    out.insert(at, Item::new(ShotCard { text: text.into(), ..Default::default() }));
                    at
                });
                at = i + 1;
                let x = &mut out[i];
                match take {
                    None => {
                        unsaid += 1;
                        // A drawn card would show the words as if somebody had said them.
                        x.missing = x.shot.from.is_none();
                    }
                    Some(q) => {
                        let picture = p.media(q.media).is_some_and(|m| m.kind == MediaKind::Video);
                        let own = x.shot.body.is_none() && x.shot.from.is_none_or(|t| t.media == q.media && (q.from - 1.0..=q.to).contains(&t.at));
                        if own && picture {
                            x.take = Some(q);
                        } else {
                            x.over = Some(q);
                            if own {
                                let who = w.who.and_then(|id| p.papers.as_ref()?.cast.iter().find(|c| c.id == id).map(|c| c.name.clone())).unwrap_or_default();
                                (x.shot.body, x.shot.from) = (Some(Body::Quote { who }), None);
                            }
                        }
                    }
                }
            }
            How::Narration => {
                let i = hit.filter(|i| !out[*i].talks() && !out[*i].missing).or_else(|| {
                    let before = (0..at.min(out.len())).rev().find(|i| !out[*i].say.is_empty());
                    let free = |i: &usize| !out[*i].talks() && !out[*i].missing;
                    (at..out.len()).find(free).filter(|_| before.is_none()).or(before)
                });
                let i = i.unwrap_or_else(|| {
                    out.insert(at, Item::new(ShotCard { text: text.into(), ..Default::default() }));
                    at
                });
                out[i].say.push(lines.len());
                at = at.max(i + 1);
                lines.push(Line { text: text.into(), item: None, seconds: reading(text), there: false });
            }
        }
    }
    if unsaid > 0 {
        warnings.push(format!("{} not said anywhere in the footage. No voice says {}, and an empty card holds the place.", plural(unsaid, "line is", "lines are"), if unsaid == 1 { "it" } else { "them" }));
    }
    (out, lines)
}

/// Shots `i` and after it that the narration of `i` runs over.
fn stretch(items: &[Item], i: usize) -> std::ops::Range<usize> {
    let n = items[i + 1..].iter().take_while(|x| x.say.is_empty() && !x.talks() && !x.missing).count();
    i..i + 1 + n
}

/// Frames of a take, counted as `AddMediaClip` counts them.
fn take_frames(p: &Project, q: &Quote, rate: Rate) -> i64 {
    let Some(m) = p.media(q.media) else { return 1 };
    let (a, b) = played(m, q);
    (rate.frames(b) - rate.frames(a)).max(1)
}

/// Seconds for every shot, long enough for the words over it.
fn lengths(p: &Project, card: &SceneCard, items: &[Item], lines: &[Line], rate: Rate) -> Vec<f64> {
    let quote = |x: &Item| x.quote().map(|q| rate.seconds(take_frames(p, &q, rate)));
    let mut v: Vec<f64> = items.iter().map(|x| quote(x).unwrap_or(if x.shot.seconds > 0.0 { x.shot.seconds } else { reading(&x.shot.text).clamp(2.0, 8.0) })).collect();
    if card.seconds > 0.0 && items.iter().all(|x| x.shot.seconds <= 0.0) {
        let fixed: f64 = items.iter().zip(&v).filter(|(x, _)| x.talks()).map(|x| x.1).sum();
        let free: f64 = v.iter().sum::<f64>() - fixed;
        if free > 0.0 && card.seconds > fixed {
            let k = ((card.seconds - fixed) / free).clamp(0.5, 4.0);
            items.iter().zip(&mut v).filter(|(x, _)| !x.talks()).for_each(|(_, s)| *s *= k);
        }
    }
    for i in (0..items.len()).filter(|i| !items[*i].say.is_empty()) {
        let over = stretch(items, i);
        let need = LEAD + REST + items[i].say.iter().map(|l| lines[*l].seconds + LEAD).sum::<f64>();
        let have: f64 = v[over.clone()].iter().sum();
        if have < need {
            v[over].iter_mut().for_each(|s| *s *= need / have);
        }
    }
    v
}

/// Opens time at `at`. The scene before it stays as long as it was, and `mine` gets the time.
fn open(d: &mut Draft, seq: Id, at: i64, frames: i64, mine: Option<Id>) -> Result<()> {
    let before = d.sequence(seq)?;
    d.run(Command::InsertSpace { sequence: seq, at, frames })?;
    for x in before.scenes.iter().filter(|x| Some(x.id) != mine && x.end() == at) {
        d.run(Command::UpdateScene { id: x.id, patch: ScenePatch { duration: Some(x.duration), ..Default::default() } })?;
    }
    if let Some(x) = before.scenes.iter().find(|x| Some(x.id) == mine && (x.start..=x.end()).contains(&at)) {
        d.run(Command::UpdateScene { id: x.id, patch: ScenePatch { start: Some(x.start), duration: Some(x.duration + frames), ..Default::default() } })?;
    }
    Ok(())
}

/// A track of this group that is free there: one of its own, then an empty one without a group, then a new one.
fn track(d: &mut Draft, seq: Id, role: TrackRole, from: i64, to: i64) -> Result<Id> {
    let s = d.sequence(seq)?;
    let free = |t: &Track| !t.locked && !t.hidden && !t.muted && t.is_free(from, to, &[]);
    let own = s.tracks_of(role.kind()).find(|t| free(t) && t.group() == role && (t.role.is_some() || !t.clips.is_empty()));
    if let Some(t) = own.or_else(|| s.tracks_of(role.kind()).find(|t| role == TrackRole::Picture && free(t) && t.group() == role)) {
        return Ok(t.id);
    }
    if let Some(t) = s.tracks_of(role.kind()).find(|t| free(t) && t.clips.is_empty() && t.role.is_none()) {
        let id = t.id;
        d.run(Command::UpdateTrack { id, patch: TrackPatch { role: Some(Some(role)), ..Default::default() } })?;
        return Ok(id);
    }
    Ok(d.run(Command::AddTrack { sequence: seq, kind: role.kind(), name: Some(role.name().into()), index: None, role: Some(role) })?.first())
}

fn sound(d: &mut Draft, seq: Id, role: TrackRole, media: Id, at: i64, frames: i64, src_in: f64, name: &str, note: &str) -> Result<Id> {
    let track = track(d, seq, role, at, at + frames)?;
    let clip = NewClip { name: name.into(), src_in, duration: Some(frames), note: note.into(), ..NewClip::new(Content::Media { media }, at) };
    Ok(d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first())
}

fn fades(d: &mut Draft, clip: Id, frames: i64) -> Result<()> {
    for path in ["audio.fade_in", "audio.fade_out"] {
        d.run(Command::SetParam { clip, path: path.into(), value: Value::Num(frames as f64) })?;
    }
    Ok(())
}

struct Place<'a> {
    seq: Id,
    settings: &'a SequenceSettings,
    /// Which scene of the film this is, for the look of the cards.
    turn: usize,
}

/// Puts one shot on the picture track. Returns its clip, and whether it only holds the place.
fn place(d: &mut Draft, x: &Item, n: usize, narrated: bool, at: i64, frames: i64, on: &Place) -> Result<(Id, bool)> {
    let rate = on.settings.rate;
    let picture = track(d, on.seq, TrackRole::Picture, at, at + frames)?;
    let shot = &x.shot;
    let film = d.project.clone();
    if let Some((q, m)) = x.take.and_then(|q| film.media(q.media).map(|m| (q, m))) {
        let (a, b) = played(m, &q);
        let voice = if m.info.has_audio { Some(track(d, on.seq, TrackRole::Voice, at, at + frames)?) } else { None };
        let made = d.run(Command::AddMediaClip { media: q.media, video_track: Some(picture), audio_track: voice, start: at, src_in: a, src_out: Some(b), placement: Placement::Overwrite })?;
        d.run(Command::UpdateClips { ids: made.created.clone(), patch: Box::new(ClipPatch { note: Some(shot.text.clone()), ..Default::default() }) })?;
        if let Some(c) = made.created.get(1) {
            fades(d, *c, rate.frames(0.02).max(1))?;
        }
        return Ok((made.first(), false));
    }
    let label = [words_for(super::board::SIZE_WORDS, &shot.size), "Shot"].into_iter().find(|l| !l.is_empty()).unwrap();
    let label = format!("{}. {label}", n + 1);
    let mut done = None;
    if let Some((t, m)) = shot.from.and_then(|t| film.media(t.media).map(|m| (t, m))).filter(|(_, m)| !x.missing && m.kind != MediaKind::Audio) {
        if let Some(clip) = footage(m, t.at, on.settings, at, frames, &shot.movement, &shot.text) {
            let (src_in, slowed) = (clip.src_in, clip.speed.is_some());
            let to = src_in + rate.seconds(frames);
            let id = d.run(Command::AddClip { track: picture, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
            // The place is heard when nobody speaks over it and nobody in it begins a sentence.
            if m.info.has_audio && !narrated && !x.talks() && !slowed && !talks(m, src_in, to) {
                let c = sound(d, on.seq, TrackRole::Sound, m.id, at, frames, src_in, &m.name, "")?;
                fades(d, c, rate.frames(0.1).max(1))?;
            }
            done = Some((id, false));
        } else {
            d.warn(format!("'{}' is too short for the shot '{}', so an empty card holds the place.", shorten(&m.name, 40), shorten(&shot.text, 40)));
        }
    } else if shot.body.is_some() && !x.missing {
        let layers = draw_shot(&film, shot, on.settings, frames, 1, on.turn + n);
        let name = if shot.text.trim().is_empty() { label.clone() } else { shorten(&shot.text, 40) };
        let id = d.run(Command::AddTitle { track: picture, start: at, name, layers, placement: Placement::Overwrite })?.first();
        done = Some((id, matches!(shot.body, Some(Body::Picture { media: None, .. }))));
    }
    let done = match done {
        Some(x) => x,
        None => (d.run(Command::AddClip { track: picture, clip: Box::new(stand_in(&label, &shot.text, &shot.prompt, on.turn, at, frames)), placement: Placement::Overwrite })?.first(), true),
    };
    if let Some((q, m)) = x.over.and_then(|q| film.media(q.media).map(|m| (q, m))).filter(|(_, m)| m.info.has_audio) {
        let c = sound(d, on.seq, TrackRole::Voice, q.media, at, frames, played(m, &q).0, &m.name, &shot.text)?;
        fades(d, c, rate.frames(0.02).max(1))?;
    }
    Ok(done)
}

fn holds_place(c: &Clip) -> bool {
    matches!(c.content, Content::Generator { .. }) && c.name.ends_with(EMPTY)
}

/// Where a new scene begins: after the scenes of the cards before it.
fn place_for(papers: &Papers, s: &Sequence, card: Id) -> i64 {
    let i = papers.scenes.iter().position(|c| c.id == card).unwrap_or(0);
    let of = |c: &std::sync::Arc<SceneCard>| c.scene.and_then(|id| s.scene(id));
    if let Some(x) = papers.scenes[..i].iter().rev().find_map(of) {
        return x.end();
    }
    papers.scenes[i..].iter().skip(1).find_map(of).map_or(s.duration().max(s.scenes.last().map_or(0, |x| x.end())), |x| x.start)
}

/// Lays a scene card on the timeline of its film, or adds what is missing to a scene that was laid before.
pub fn lay_scene(project: &Project, card: Id, how: &LayScene, tools: &dyn Toolbox) -> Result<Laid> {
    let papers = project.papers.as_ref().ok_or_else(|| AiError::Invalid("There are no scene cards yet. Write them with paper_edit.".into()))?;
    let card = papers.scene(card).ok_or_else(|| AiError::Invalid(format!("There is no scene card {card}. paper_get shows them.")))?;
    let seq = papers.sequence;
    let s = super::kit::sequence(project, seq)?;
    let settings = s.settings.clone();
    let rate = settings.rate;
    let mut d = Draft::new(project, format!("Lay the scene '{}'", shorten(&card.name, 50)));
    d.step("Lay the scene", "", 1.0).required = true;
    let mut warnings = vec![];
    let (mut items, mut lines) = items(project, card, &mut warnings);
    warnings.into_iter().for_each(|w| d.warn(w));
    if items.is_empty() {
        return Err(AiError::Invalid(format!("The card '{}' has no shots and no words yet. Write them with paper_edit.", card.name)));
    }
    if items.len() > MOST_SHOTS {
        return Err(AiError::Invalid(format!("With a shot for each line, '{}' has {} shots, and a card holds {MOST_SHOTS}. Split the scene.", card.name, items.len())));
    }

    // What is there already.
    let old = card.scene.and_then(|id| s.scene(id)).cloned();
    for x in &mut items {
        x.clip = x.shot.clip.and_then(|c| s.find_clip(c)).map(|(_, c)| (c.start, c.end()));
        if x.clip.is_none() {
            x.shot.clip = None;
        }
    }
    let inside = |c: &Clip| old.as_ref().is_some_and(|o| c.start < o.end() && c.end() > o.start);
    for l in &mut lines {
        l.there = s.clips().any(|(t, c)| t.kind == TrackKind::Audio && inside(c) && c.note.trim() == l.text);
    }

    // The voice.
    let open_lines: Vec<usize> = (0..lines.len()).filter(|i| !lines[*i].there).collect();
    if !open_lines.is_empty() && how.speak && !how.sketch {
        let texts: Vec<String> = open_lines.iter().map(|i| lines[*i].text.clone()).collect();
        let all = texts.join(" ");
        let named = papers.treatment.language.trim();
        let language = if named.is_empty() { language_of(&all).unwrap_or("English").to_string() } else { language_name(named) };
        if language != "English" {
            d.warn(format!("There is no voice for {language} on this computer, so the narration is not spoken."));
        } else {
            let (made, note) = speak(&texts, &how.voice, "on the scene card only", tools);
            d.warn(note.unwrap_or_default());
            for (i, m) in open_lines.iter().zip(made) {
                if let Some(m) = &m {
                    lines[*i].seconds = m.info.duration;
                }
                lines[*i].item = m;
            }
        }
    }

    let on = Place { seq, settings: &settings, turn: papers.scenes.iter().position(|c| c.id == card.id).unwrap_or(0) };
    let long = lengths(project, card, &items, &lines, rate);
    let narrated: Vec<bool> = (0..items.len()).map(|i| (0..=i).rev().find(|k| !items[*k].say.is_empty()).is_some_and(|k| stretch(&items, k).contains(&i))).collect();
    let (mut kept, mut empty) = (0, vec![]);
    let start;
    let scene;
    match &old {
        None => {
            start = place_for(papers, &s, card.id);
            let mut exact = 0.0;
            let mut at = start;
            let mut frames = vec![];
            for (x, l) in items.iter().zip(&long) {
                exact += l;
                let n = match x.quote() {
                    Some(q) => take_frames(project, &q, rate),
                    None => (start + rate.frames(exact) - at).max(1),
                };
                at += n;
                exact = exact.max(rate.seconds(at - start));
                frames.push(n);
            }
            let after = s.clips().any(|(_, c)| c.end() > start) || s.scenes.iter().any(|x| x.end() > start);
            if after {
                open(&mut d, seq, start, at - start, None)?;
            }
            at = start;
            for (n, x) in items.iter_mut().enumerate() {
                let (id, hollow) = place(&mut d, x, n, narrated[n], at, frames[n], &on)?;
                x.shot.clip = Some(id);
                x.clip = Some((at, at + frames[n]));
                if hollow {
                    empty.push(x.shot.text.clone());
                }
                at += frames[n];
            }
            let chapter = card.chapter.trim();
            let now = d.sequence(seq)?;
            let beside = now.scenes.iter().rev().find(|x| x.end() <= start).into_iter().chain(now.scenes.iter().find(|x| x.start >= at));
            let same = beside.filter_map(|x| x.chapter).find(|c| now.chapter(*c).is_some_and(|c| !chapter.is_empty() && c.name.trim().eq_ignore_ascii_case(chapter)));
            scene = d.run(Command::AddScene { sequence: seq, start, duration: at - start, name: card.name.clone(), chapter: same })?.first();
            if !chapter.is_empty() && same.is_none() && d.attempt(Command::AddChapter { sequence: seq, name: chapter.into(), first_scene: scene }).is_none() {
                d.warn(format!("The scene could not go into the chapter '{}'.", shorten(chapter, 40)));
            }
        }
        Some(o) => {
            scene = o.id;
            let mut at = o.start;
            for n in 0..items.len() {
                let x = &items[n];
                let now = d.sequence(seq)?;
                let clip = x.shot.clip.and_then(|c| now.find_clip(c)).map(|(_, c)| c.clone());
                let better = !x.missing && (x.take.is_some() || x.shot.from.is_some() || x.shot.body.is_some());
                let own = match x.quote() {
                    Some(q) => take_frames(project, &q, rate),
                    None => rate.frames(long[n]).max(1),
                };
                let (from, frames) = match &clip {
                    Some(c) if !(holds_place(c) && better) => {
                        kept += 1;
                        if holds_place(c) {
                            empty.push(x.shot.text.clone());
                        }
                        at = c.end();
                        items[n].clip = Some((c.start, c.end()));
                        continue;
                    }
                    Some(c) => {
                        let frames = if x.talks() { own } else { c.duration };
                        d.run(Command::RemoveClips { ids: vec![c.id], ripple: false, linked: true })?;
                        if frames > c.duration {
                            open(&mut d, seq, c.end(), frames - c.duration, Some(scene))?;
                        } else if frames < c.duration {
                            d.run(Command::Extract { sequence: seq, from: c.start + frames, to: c.end() })?;
                        }
                        (c.start, frames)
                    }
                    None => {
                        let end = now.scene(scene).map_or(at, |x| x.end());
                        let next = now.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).filter(|c| c.end() > at).map(|c| c.start.max(at)).min().map_or(end, |s| s.min(end));
                        let gap = (next - at).max(0);
                        // Sound that runs on is not torn apart: the shot before shares its time.
                        let runs = |t: &Track, c: &Clip| t.kind == TrackKind::Audio && c.start < at && c.end() > at;
                        let before = n.checked_sub(1).filter(|b| !items[*b].talks()).and_then(|b| items[b].shot.clip).and_then(|c| now.find_clip(c)).map(|(_, c)| c.clone()).filter(|c| c.end() == at && c.duration >= 24);
                        let torn = now.clips().any(|(t, c)| runs(t, c));
                        if gap > 0 && !x.talks() {
                            (at, gap)
                        } else if let Some(c) = before.filter(|_| torn && !x.talks()) {
                            let to = at - c.duration / 2;
                            d.run(Command::Trim { id: c.id, edge: Edge::End, to, ripple: false, linked: true })?;
                            (to, at - to)
                        } else {
                            if own > gap {
                                open(&mut d, seq, at + gap, own - gap, Some(scene))?;
                                if torn {
                                    d.warn(format!("The sound under '{}' was cut to make room for it. Listen there.", shorten(&x.shot.text, 40)));
                                }
                            }
                            (at, own)
                        }
                    }
                };
                let (id, hollow) = place(&mut d, &items[n], n, narrated[n], from, frames, &on)?;
                if hollow {
                    empty.push(items[n].shot.text.clone());
                }
                items[n].shot.clip = Some(id);
                items[n].clip = Some((from, from + frames));
                at = from + frames;
            }
            // What was put in later may have moved what was read before.
            let now = d.sequence(seq)?;
            for x in &mut items {
                x.clip = x.shot.clip.and_then(|c| now.find_clip(c)).map(|(_, c)| (c.start, c.end()));
            }
        }
    }

    let mut spoken = 0;
    for i in 0..items.len() {
        let over = stretch(&items, i);
        let (Some(a), Some(b)) = (items[i].clip.map(|c| c.0), items[over].iter().filter_map(|x| x.clip).map(|c| c.1).max()) else { continue };
        let mut at = a + rate.frames(LEAD);
        for k in items[i].say.clone() {
            let l = &lines[k];
            let Some(m) = &l.item else {
                if l.there {
                    let now = d.sequence(seq)?;
                    at = now.clips().filter(|(t, c)| t.kind == TrackKind::Audio && c.note.trim() == l.text && c.start >= a && c.start < b).map(|(_, c)| c.end()).fold(at, i64::max) + rate.frames(LEAD);
                }
                continue;
            };
            let frames = rate.frames_floor(m.info.duration).max(1);
            let taken = d.sequence(seq)?.tracks_of(TrackKind::Audio).any(|t| t.group() == TrackRole::Voice && !t.is_free(at, at + frames, &[]));
            if at + frames > b || taken {
                d.warn(format!("'{}' does not fit over its shots, so it is not spoken. Make them longer and lay the scene again.", shorten(&l.text, 50)));
                continue;
            }
            let media = d.add_media(m, None)?;
            let c = sound(&mut d, seq, TrackRole::Voice, media, at, frames, 0.0, "Narration", &l.text)?;
            fades(&mut d, c, rate.frames(0.03).max(1))?;
            spoken += 1;
            at += frames + rate.frames(LEAD);
        }
    }

    // Music and room sound.
    let now = d.sequence(seq)?.scene(scene).cloned().ok_or_else(|| AiError::Failed("The scene was not made.".into()))?;
    let (start, end) = (now.start, now.end());
    let talk = !lines.is_empty() || items.iter().any(Item::talks);
    let mut unmade = vec![];
    for c in &card.sound {
        let Some(m) = c.media.and_then(|id| project.media(id)).filter(|m| m.info.has_audio) else {
            unmade.push(if c.theme.trim().is_empty() { c.mood.trim().to_string() } else { c.theme.trim().to_string() });
            continue;
        };
        let from = start + rate.frames(c.from);
        let to = if c.to > c.from { start + rate.frames(c.to) } else { end }.min(end).min(from + rate.frames_floor(m.info.duration));
        let there = d.sequence(seq)?.clips().any(|(t, x)| t.kind == TrackKind::Audio && x.start < to && x.end() > from && x.content == Content::Media { media: m.id });
        if there || to - from < 1 {
            continue;
        }
        let id = sound(&mut d, seq, TrackRole::Music, m.id, from, to - from, 0.0, &m.name, "")?;
        d.run(Command::SetParam { clip: id, path: "audio.volume".into(), value: Value::Num(if talk { -18.0 } else { -6.0 }) })?;
        d.run(Command::SetParam { clip: id, path: "audio.fade_out".into(), value: Value::Num(rate.frames(1.0).min((to - from) / 3).max(1) as f64) })?;
    }
    unmade.retain(|u| !u.is_empty());
    if !unmade.is_empty() {
        d.warn(format!("The card asks for {} without a file. Make it with music_make and put its media id on the card.", super::talk::list(&unmade)));
    }

    // The card names what stands on the timeline.
    let state = if old.is_some() && card.state > SceneState::Laid { card.state } else { SceneState::Laid };
    let seconds = (rate.seconds(end - start) * 1000.0).round() / 1000.0;
    let shots: Vec<ShotCard> = items
        .iter()
        .map(|x| ShotCard {
            seconds: x.clip.map_or(x.shot.seconds, |c| (rate.seconds(c.1 - c.0) * 1000.0).round() / 1000.0),
            ..x.shot.clone()
        })
        .collect();
    let same = card.scene == Some(scene) && card.state == state && card.shots == shots && (card.seconds - seconds).abs() < 1e-3;
    if !same {
        let patch = SceneCardPatch { id: card.id, scene: Some(Some(scene)), state: Some(state), seconds: Some(seconds), shots: Some(shots), ..Default::default() };
        d.run(Command::card(CardPatch::Scene(patch), card.mark.rev))?;
    }
    if how.sketch && !open_lines.is_empty() && how.speak {
        d.warn("Nothing is spoken in a dry run, so the lengths are estimates.");
    }
    let mut parts = vec![plural(items.len(), "shot", "shots")];
    if kept > 0 {
        parts.push(format!("{kept} there before"));
    }
    if !empty.is_empty() {
        parts.push(format!("{} empty", empty.len()));
    }
    if spoken > 0 {
        parts.push(format!("{} spoken", plural(spoken, "line", "lines")));
    }
    let count = items.len();
    let plan = d.finish(format!("'{}' is {} long: {}.", shorten(&card.name, 50), clock(seconds), parts.join(", ")));
    Ok(Laid { plan, scene, start, end, shots: count, empty, kept, spoken })
}
