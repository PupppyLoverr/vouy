//! What a request talks about: which clips, which part of the timeline, which moment.

use super::words::{Kind, Phrase, Tok, length, raw};
use crate::planners::footage::name_words;
use crate::planners::kit::{Draft, plural, sequence};
use crate::planners::listen::{Role, role};
use crate::planners::music::main_track;
use crate::planners::text::{is_stop, stem, words_of};
use crate::{Focus, Result, Toolbox};
use std::collections::HashSet;
use std::sync::Arc;
use vv_core::*;

/// The work on one request.
pub(super) struct Talk<'a> {
    pub d: Draft,
    pub focus: Focus,
    pub tools: &'a dyn Toolbox,
    /// Clips of the clause before, for "it" and for lists.
    pub last: Vec<Id>,
    /// A film is planned without making its music.
    pub sketch: bool,
}

pub(super) enum Did {
    Edit,
    Say(String),
    Ask(String, Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Want {
    Picture,
    Sound,
    Any,
    Text,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Found {
    pub ids: Vec<Id>,
    /// The words named these clips, so nothing was guessed.
    pub named: bool,
    /// Chosen in the timeline.
    pub selected: bool,
    /// Said, but not there. A sentence for the user.
    pub missing: Option<String>,
}

const CLIP_NOUNS: &str = "clip|shot|scene|video|part|take|footage|segment|photo|picture|image|still|one";
pub(super) const BESIDE: &str = "clip after|clip before|shot after|shot before|scene after|scene before|video after|video before";
const PIECE: &str = "first half|second half|first part|second part|left half|right half|left part|right part|other half|other part|first piece|second piece|left piece|right piece";
/// Words that never name a clip.
const STRUCTURE: &str = "clip shot scene video part take footage segment photo picture image still one title text caption subtitle music song audio sound voice voiceover narration film movie timeline track frame second minute start beginning end first last \
    next previous middle speed volume color transition effect zoom fade blur look animation whole entire marker playhead time length size position corner side top bottom left right center screen background everything selected cut style big small word";

pub(super) fn is_text(c: &Clip) -> bool {
    matches!(&c.content, Content::Generator { kind } if kind == "title" || kind == "counter")
}

pub(super) fn is_still(p: &Project, c: &Clip) -> bool {
    matches!(&c.content, Content::Media { media } if p.media(*media).is_some_and(|m| m.kind == MediaKind::Image))
}

impl Talk<'_> {
    pub fn seq(&self) -> Result<Arc<Sequence>> {
        if self.focus.sequence != 0 && self.d.project.sequence(self.focus.sequence).is_some() { sequence(&self.d.project, self.focus.sequence) } else { sequence(&self.d.project, 0) }
    }

    pub fn rate(&self) -> Rate {
        self.seq().map(|s| s.settings.rate).unwrap_or(Rate::new(30, 1))
    }

    pub fn fps(&self) -> f64 {
        self.rate().fps()
    }

    /// Clips a word such as "titles" or "music" stands for, in time order. None when no such word is there.
    fn kind_named(&self, p: &Phrase, s: &Sequence) -> Option<(Vec<Id>, &'static str)> {
        let pick = |f: &dyn Fn(&Track, &Clip) -> bool| {
            let mut v: Vec<(i64, Id)> = s.clips().filter(|(t, c)| f(t, c)).map(|(_, c)| (c.start, c.id)).collect();
            v.sort_unstable();
            v.into_iter().map(|v| v.1).collect::<Vec<_>>()
        };
        let of = |r: Role| pick(&|t, c| t.kind == TrackKind::Audio && role(&self.d.project, t, c) == r);
        Some(if p.has("caption|captions|subtitle|subtitles") {
            (pick(&|t, _| t.kind == TrackKind::Caption), "captions")
        } else if p.has("title|titles|text|texts|lower third|lower thirds|credit|credits|heading|headline") {
            (pick(&|t, c| t.kind == TrackKind::Video && is_text(c)), "titles")
        } else if p.has("music|song|background music|tune|melody|soundtrack") {
            (of(Role::Music), "music")
        } else if p.has("voice|voiceover|narration|dialogue|dialog|speech|vocals|talking|speaker|voices|interview audio") {
            let v = of(Role::Voice);
            (if v.is_empty() { pick(&|t, c| t.kind == TrackKind::Audio && !matches!(role(&self.d.project, t, c), Role::Music)) } else { v }, "voice")
        } else if p.has("sound effect|sound effects|effects sounds") {
            (of(Role::Effect), "sound effects")
        } else if p.has("photos|pictures|images|stills|all photo|all picture|every photo|every picture|photo|still image|still") {
            (pick(&|_, c| is_still(&self.d.project, c)), "photos")
        } else if p.has("adjustment|adjustment layer|adjustment clip") {
            (pick(&|_, c| c.content == Content::Adjustment), "adjustment clips")
        } else {
            return None;
        })
    }

    /// Clips of the main picture track, which is what "the second clip" counts.
    pub fn main(&self) -> Vec<Arc<Clip>> {
        self.seq().ok().and_then(|s| main_track(&s)).map(|t| t.clips.to_vec()).unwrap_or_default()
    }

    pub fn main_ids(&self) -> Vec<Id> {
        self.main().iter().map(|c| c.id).collect()
    }

    /// The step before only cut, so "the second half" is one of its pieces.
    fn just_split(&self) -> bool {
        !self.last.is_empty() && self.d.plan.steps.last().is_some_and(|s| !s.commands.is_empty() && s.commands.iter().all(|c| matches!(c, Command::Split { .. })))
    }

    pub fn clip(&self, id: Id) -> Option<Arc<Clip>> {
        self.d.project.find_clip(id).map(|f| f.2.clone())
    }

    /// Topmost picture under the playhead, or the nearest one.
    pub fn here(&self) -> Option<Id> {
        let s = self.seq().ok()?;
        let f = self.focus.playhead;
        let shows = |c: &&Arc<Clip>| c.enabled && !matches!(c.content, Content::Adjustment);
        s.tracks_of(TrackKind::Video)
            .rev()
            .filter(|t| !t.hidden)
            .find_map(|t| t.clip_at(f).filter(shows).map(|c| c.id))
            .or_else(|| main_track(&s)?.clips.iter().min_by_key(|c| (c.start - f).abs().min((c.end() - 1 - f).abs())).map(|c| c.id))
    }

    pub fn clips(&self, p: &Phrase, want: Want) -> Found {
        let Ok(s) = self.seq() else { return Found::default() };
        let named = self.kind_named(p, &s);
        let own: Vec<Id> = self.focus.clips.iter().copied().filter(|c| s.find_clip(*c).is_some()).collect();
        let base: Vec<Id> = match &named {
            Some((v, _)) => v.clone(),
            None if want == Want::Sound && p.has("audio|sound") => {
                let mut v: Vec<(i64, Id)> = s.clips().filter(|(t, _)| t.kind == TrackKind::Audio).map(|(_, c)| (c.start, c.id)).collect();
                v.sort_unstable();
                if p.has(CLIP_NOUNS) { self.main_ids() } else { v.into_iter().map(|v| v.1).collect() }
            }
            None => self.main_ids(),
        };
        let what = named.as_ref().map_or("clips", |n| n.1);
        let done = |ids: Vec<Id>| Found { ids, named: true, ..Default::default() };
        let none = |n: usize| {
            let have = plural(base.len(), &what.trim_end_matches('s').to_string(), what);
            Found { named: true, missing: Some(if base.is_empty() { format!("There are no {what} on the timeline.") } else { format!("There is no {what_one} {n}. The timeline has {have}.", what_one = what.trim_end_matches('s')) }), ..Default::default() }
        };
        let nouns = format!("{CLIP_NOUNS}|title|text|caption|subtitle|song|lower third|sound effect|sound");
        let noun = |t: Option<&Tok>| t.is_some_and(|t| t.is(&nouns));

        // Quoted names and words in the names of clips.
        if let Some(q) = p.quotes().first()
            && !p.has("add|insert|say|saying|says|called|named|to")
        {
            let q = words_of(q);
            let hit: Vec<Id> = s.clips().filter(|(_, c)| has_all(&self.names(c), &q) || c.params.get("text").is_some_and(|t| has_all(&words_of(&t.value.text()), &q))).map(|(_, c)| c.id).collect();
            if !hit.is_empty() {
                return done(hit);
            }
        }

        if self.just_split() && p.has(PIECE) {
            let v: Vec<Id> = if p.has("first half|first part|first piece|left half|left part|left piece") {
                let cuts: HashSet<i64> = self.last.iter().filter_map(|i| self.clip(*i)).map(|c| c.start).collect();
                s.clips().filter(|(t, c)| cuts.contains(&c.end()) && self.last.iter().any(|l| t.clips.iter().any(|x| x.id == *l))).map(|(_, c)| c.id).collect()
            } else {
                self.last.clone()
            };
            if !v.is_empty() {
                return done(v);
            }
        }

        // "The clip after the interview" is another clip than the interview.
        if let Some(r) = p.find(BESIDE).filter(|r| r.start > 0 && p.toks[r.start - 1].is("the|that|a") && r.end < p.toks.len()) {
            let of = self.clips(&Phrase { toks: p.toks[r.end..].to_vec(), inherited: false }, Want::Picture);
            let main = self.main_ids();
            if of.named && let Some(i) = self.picture_of(&of.ids).iter().chain(&of.ids).find_map(|c| main.iter().position(|m| m == c)) {
                let other = if p.toks[r.end - 1].low == "after" { i + 1 } else { i.wrapping_sub(1) };
                return match main.get(other) {
                    Some(id) => done(vec![*id]),
                    None => Found { named: true, missing: Some("There is no clip there.".into()), ..Default::default() },
                };
            }
        }

        // "All clips", "every other shot", "both".
        if p.has("every other|every second") {
            return done(base.iter().copied().skip(1).step_by(2).collect());
        }
        let toks = &p.toks;
        let all = p.has("all|every|each|both|everything|whole|entire|everywhere|throughout");
        // Counted from the start or the end.
        let mut picked: Vec<Id> = vec![];
        let mut counted = false;
        let mut wrong = None;
        let get = |n: usize, picked: &mut Vec<Id>, wrong: &mut Option<usize>| match base.get(n.wrapping_sub(1)) {
            Some(id) => picked.push(*id),
            None => *wrong = Some(n),
        };
        for (i, t) in toks.iter().enumerate() {
            let next = toks.get(i + 1);
            let after = toks.get(i + 2);
            let ordinal = match t.kind {
                Kind::Ordinal(n) => Some(n),
                _ if t.low == "last" => Some(usize::MAX),
                _ => None,
            };
            if let Some(n) = ordinal {
                // "the first three clips"
                if let Some(Kind::Num(k)) = next.map(|n| n.kind)
                    && noun(after)
                {
                    let k = (k.max(1.0) as usize).min(base.len());
                    counted = true;
                    picked.extend(if n == usize::MAX { &base[base.len() - k..] } else { &base[..k] });
                    continue;
                }
                let listed = next.is_some_and(|x| matches!(x.low.as_str(), "and" | "to")) && toks[i + 1..].iter().take(5).any(|t| t.is(&nouns)) || i > 0 && toks[..i].iter().rev().take(3).any(|t| t.is(&nouns));
                let last_but = n == usize::MAX && i >= 2 && toks[i - 1].low == "to" && matches!(toks[i - 2].kind, Kind::Ordinal(_));
                if last_but {
                    // "second to last"
                    if let Kind::Ordinal(k) = toks[i - 2].kind {
                        counted = true;
                        picked.clear();
                        get((base.len() + 1).saturating_sub(k), &mut picked, &mut wrong);
                    }
                    continue;
                }
                if noun(next) || listed || next.is_none() && i > 0 {
                    counted = true;
                    if n == usize::MAX { get(base.len(), &mut picked, &mut wrong) } else { get(n, &mut picked, &mut wrong) }
                }
            }
            // "clip 3", "clips 2 to 5", "clips 1, 2 and 4"
            if t.is(&nouns) && !matches!(t.low.as_str(), "one" | "part") {
                let mut j = i + 1;
                while toks.get(j).is_some_and(|t| matches!(t.low.as_str(), "number" | "no" | "nr")) {
                    j += 1;
                }
                let num = |k: usize| toks.get(k).and_then(|t| if let Kind::Num(n) = t.kind { (n.fract() == 0.0 && n >= 1.0).then_some(n as usize) } else { None });
                let Some(a) = num(j) else { continue };
                counted = true;
                if toks.get(j + 1).is_some_and(|t| matches!(t.low.as_str(), "to" | "through" | "until")) && num(j + 2).is_some() {
                    for n in a..=num(j + 2).unwrap().min(base.len().max(a)) {
                        get(n, &mut picked, &mut wrong);
                    }
                    continue;
                }
                get(a, &mut picked, &mut wrong);
                let mut k = j + 1;
                while let Some(t) = toks.get(k) {
                    if t.low == "and" || matches!(t.kind, Kind::Sep(',')) {
                        k += 1;
                    } else if let Some(n) = num(k) {
                        get(n, &mut picked, &mut wrong);
                        k += 1;
                    } else {
                        break;
                    }
                }
            }
        }
        if counted {
            if let Some(n) = wrong {
                return none(if n == usize::MAX { 1 } else { n });
            }
            let mut seen = HashSet::new();
            picked.retain(|i| seen.insert(*i));
            return done(picked);
        }
        if p.has("next clip|next shot|following clip|next scene|next one") || p.has("previous clip|previous shot|clip before|previous one") {
            let now = own.first().copied().or_else(|| self.here());
            let at = base.iter().position(|b| Some(*b) == now);
            let other = if p.has("next|following") { at.map(|a| a + 1) } else { at.and_then(|a| a.checked_sub(1)) };
            return match other.and_then(|o| base.get(o)) {
                Some(id) => done(vec![*id]),
                None => Found { named: true, missing: Some("There is no clip there.".into()), ..Default::default() },
            };
        }

        // Names: "the interview", "the drone shots".
        let hits = self.by_name(p, &s, want);
        if !hits.is_empty() {
            return done(hits);
        }
        let mine: Vec<Id> = own.iter().copied().filter(|c| named.is_none() || base.contains(c)).collect();
        if let Some((v, w)) = &named {
            if v.is_empty() {
                return Found { named: true, missing: Some(format!("There {} no {w} on the timeline.", if matches!(*w, "music" | "voice") { "is" } else { "are" })), ..Default::default() };
            }
            if !mine.is_empty() && !all {
                return Found { ids: mine, selected: true, ..Default::default() };
            }
            // One of several titles: the one on screen, or all of them when the word is plural.
            let one = p.has("this|that|the title|the text|the caption|the photo|the picture|the image|the lower third") && !p.toks.iter().any(|t| matches!(t.low.as_str(), "titles" | "texts" | "captions" | "subtitles" | "photos" | "pictures" | "images" | "stills" | "credits"));
            if one && !all && v.len() > 1 && !matches!(*w, "music" | "voice" | "captions") {
                return done(self.nearest(v, p.has("lower third|lower thirds")));
            }
            return done(v.clone());
        }
        if all && (p.has(CLIP_NOUNS) || p.has("all of them|all of it|everything|everywhere")) {
            return done(base);
        }
        if p.has("it|them|they|this|that|these|those|its|the copy|the copies|the duplicate|the duplicates") || p.inherited {
            let last: Vec<Id> = self.last.iter().copied().filter(|c| s.find_clip(*c).is_some()).collect();
            if !last.is_empty() {
                return done(last);
            }
        }
        if !own.is_empty() {
            return Found { ids: own, selected: true, ..Default::default() };
        }
        if p.has("this clip|this shot|this scene|that clip|this one|selected|current clip|current shot|clip here|this photo|this picture|this image|this video clip|the clip|the shot|this take|clip under the playhead") {
            return Found { ids: self.here().into_iter().collect(), named: true, ..Default::default() };
        }
        Found::default()
    }

    /// The one of several texts or photos that is on screen. Otherwise the largest text, or the smallest for a lower third.
    pub fn nearest(&self, ids: &[Id], small: bool) -> Vec<Id> {
        let f = self.focus.playhead;
        let key = |id: &Id| {
            let c = self.clip(*id)?;
            let size = c.params.get("size").map_or(120.0, |v| v.value.num()).round() as i64;
            Some(if c.contains(f) { (0, 0, 0) } else { (1, if small { size } else { -size }, (c.start - f).abs().min((c.end() - f).abs())) })
        };
        ids.iter().copied().min_by_key(|id| key(id).unwrap_or((2, 0, 0))).into_iter().collect()
    }

    /// Words from the name of a clip, its file and its tags.
    fn names(&self, c: &Clip) -> Vec<String> {
        let mut v = name_words(&c.name);
        if let Content::Media { media } = &c.content
            && let Some(m) = self.d.project.media(*media)
        {
            v.extend(name_words(&m.name));
            v.extend(m.tags.iter().flat_map(|t| words_of(t)));
            if let Some(shot) = crate::planners::look::shot_at(m, c.src_in + 0.1) {
                v.extend(shot.tags.iter().flat_map(|t| words_of(t)));
            }
        }
        v.iter().map(|w| stem(w)).collect()
    }

    fn by_name(&self, p: &Phrase, s: &Sequence, want: Want) -> Vec<Id> {
        let plain: HashSet<String> = STRUCTURE.split_whitespace().map(stem).collect();
        let words: Vec<String> = p
            .toks
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                let before = i.checked_sub(1).map(|k| p.toks[k].low.as_str()).unwrap_or("");
                let led = matches!(before, "the" | "my" | "all" | "every" | "of" | "on" | "to" | "from" | "in" | "with" | "her" | "his" | "their" | "our") || p.toks.get(i + 1).is_some_and(|t| t.is(CLIP_NOUNS));
                let compared = p.find("like|as").is_some_and(|r| r.start < *i);
                t.kind == Kind::Word && led && !compared && !is_stop(&t.low) && !plain.contains(&t.w)
            })
            .flat_map(|(_, t)| name_words(&t.low).into_iter().map(|w| stem(&w)))
            .collect();
        if words.is_empty() {
            return vec![];
        }
        let mut best = 1;
        let mut out: Vec<(i64, Id)> = vec![];
        for (t, c) in s.clips() {
            if t.kind == TrackKind::Caption || want == Want::Picture && t.kind == TrackKind::Audio || want == Want::Sound && t.kind == TrackKind::Video && c.link.is_some() {
                continue;
            }
            let names = self.names(c);
            let n = words.iter().filter(|w| names.contains(w)).count();
            if n > best {
                out.clear();
                best = n;
            }
            if n == best {
                out.push((c.start, c.id));
            }
        }
        out.sort_unstable();
        out.into_iter().map(|o| o.1).collect()
    }

    /// The sound that belongs to some clips.
    pub fn sound_of(&self, ids: &[Id]) -> Vec<Id> {
        let Ok(s) = self.seq() else { return vec![] };
        let links: HashSet<Id> = ids.iter().filter_map(|i| s.find_clip(*i).and_then(|c| c.1.link)).collect();
        let mut out: Vec<Id> = vec![];
        for (t, c) in s.clips() {
            if t.kind == TrackKind::Audio && (ids.contains(&c.id) || c.link.is_some_and(|l| links.contains(&l))) {
                out.push(c.id);
            }
        }
        // Sound inside a picture clip without a partner.
        out.extend(ids.iter().copied().filter(|i| s.find_clip(*i).is_some_and(|(t, c)| t.kind == TrackKind::Video && c.link.is_none() && self.d.project.source_duration(&c.content).is_some() && !is_still(&self.d.project, c))));
        out
    }

    pub fn picture_of(&self, ids: &[Id]) -> Vec<Id> {
        let Ok(s) = self.seq() else { return vec![] };
        let links: HashSet<Id> = ids.iter().filter_map(|i| s.find_clip(*i).and_then(|c| c.1.link)).collect();
        s.clips().filter(|(t, c)| t.kind == TrackKind::Video && (ids.contains(&c.id) || c.link.is_some_and(|l| links.contains(&l)))).map(|(_, c)| c.id).collect()
    }

    /// A place in words at token `i`: its frame and the token after it.
    fn place(&self, p: &Phrase, i: usize, base: (i64, i64), ahead: bool) -> Option<(i64, usize)> {
        let rate = self.rate();
        let mut i = i;
        while p.toks.get(i).is_some_and(|t| matches!(t.low.as_str(), "the" | "about" | "around" | "very" | "exactly" | "frame" | "time" | "of" | "minute" | "a")) {
            i += 1;
        }
        let t = p.toks.get(i)?;
        let next = |k: usize| p.toks.get(i + k).map_or("", |t| t.low.as_str());
        let f = match t.kind {
            Kind::Clock(s) => base.0.max(0) * i64::from(base.0 > 0 && rate.frames(s) < base.0) + rate.frames(s),
            Kind::Time(s) => base.0 + rate.frames(s),
            Kind::Frames(n) => base.0 + n as i64,
            Kind::Num(n) if matches!(next(1), "to" | "and" | "until") || i > 0 && matches!(p.toks[i - 1].low.as_str(), "to" | "and" | "until") => base.0 + rate.frames(n),
            _ if t.is("start|beginning") => base.0,
            _ if t.is("end|ending|finish") => base.1,
            _ if t.is("middle|halfway|half") => (base.0 + base.1) / 2,
            _ if t.is("here|playhead|now|cursor") || t.low == "current" => self.focus.playhead,
            _ if t.is("marker") => {
                let s = self.seq().ok()?;
                let name = p.toks.get(i + 1)?;
                let m = s.markers.iter().find(|m| words_of(&m.name) == words_of(&name.raw)).or_else(|| if let Kind::Num(n) = name.kind { s.markers.get((n as usize).wrapping_sub(1)) } else { None })?;
                return Some((m.frame, i + 2));
            }
            _ => {
                // "after the second clip"
                let end = (i + 1..=(i + 4).min(p.toks.len())).find(|k| p.toks[k - 1].is(CLIP_NOUNS) || p.toks[k - 1].is("title|music|song|intro|interview"))?;
                let end = if matches!(p.toks.get(end).map(|t| t.kind), Some(Kind::Num(_))) { end + 1 } else { end };
                let part = Phrase { toks: p.toks[i.saturating_sub(1)..end].to_vec(), inherited: false };
                let f = self.clips(&part, Want::Any);
                let spans: Vec<(i64, i64)> = f.ids.iter().filter_map(|c| self.clip(*c)).map(|c| (c.start, c.end())).collect();
                let at = if ahead { spans.iter().map(|s| s.1).max()? } else { spans.iter().map(|s| s.0).min()? };
                return Some((at, end));
            }
        };
        Some((f.clamp(0, i64::MAX / 4), i + 1))
    }

    /// A part of the timeline, or of `within`.
    pub fn range(&self, p: &Phrase, within: Option<(i64, i64)>) -> Option<(i64, i64)> {
        let s = self.seq().ok()?;
        let base = within.unwrap_or((0, s.duration()));
        let rate = s.settings.rate;
        let fps = rate.fps();
        let ok = |a: i64, b: i64| {
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            let (a, b) = (a.max(base.0), b.min(base.1.max(a + 1)));
            (b > a).then_some((a, b))
        };
        if p.has("marked range|marked part|in and out|selected range|in to out|marked section|selected part|marked area|range") {
            return self.focus.range.map(|r| (r[0], r[1])).or_else(|| s.mark_in.zip(s.mark_out)).filter(|r| r.1 > r.0);
        }
        // "The second half", "the last third"
        for (i, t) in p.toks.iter().enumerate().filter(|_| !self.just_split()) {
            let n = match p.toks.get(i + 1).map_or("", |t| t.low.as_str()) {
                "half" => 2,
                "third" => 3,
                "quarter" => 4,
                _ => continue,
            };
            let k = match t.kind {
                Kind::Ordinal(k) if k <= n => k as i64,
                _ if t.low == "last" || t.low == "latter" => n as i64,
                _ => continue,
            };
            let (d, n) = (base.1 - base.0, n as i64);
            return ok(base.0 + d * (k - 1) / n, base.0 + d * k / n);
        }
        // "from 0:10 to 0:20", "between 5 and 8 seconds"
        for (i, t) in p.toks.iter().enumerate() {
            if !matches!(t.low.as_str(), "from" | "between") || t.kind != Kind::Word {
                continue;
            }
            let Some((a, j)) = self.place(p, i + 1, base, t.low == "between") else { continue };
            let Some(link) = p.toks.get(j) else {
                // "from 0:30" alone means from there on.
                return if matches!(p.toks[i + 1..].first().map(|t| t.kind), Some(Kind::Clock(_))) || p.toks[i + 1..].iter().any(|t| t.is("here|playhead")) { ok(a, base.1) } else { None };
            };
            if matches!(link.low.as_str(), "to" | "and" | "until" | "through") {
                if let Some((b, _)) = self.place(p, j + 1, base, false) {
                    // "between 5 and 8 seconds" has its unit at the end.
                    return ok(a, b);
                }
            } else if matches!(link.low.as_str(), "on" | "onward" | "onwards" | "forward") {
                return ok(a, base.1);
            } else if link.low == "for"
                && let Some(len) = p.toks.get(j + 1).and_then(|t| length(t.kind, fps))
            {
                return ok(a, a + rate.frames(len));
            }
        }
        // "0:10 to 0:20" without "from"
        for (i, t) in p.toks.iter().enumerate() {
            if let (Kind::Clock(a), Some(link), Some(Kind::Clock(b))) = (t.kind, p.toks.get(i + 1), p.toks.get(i + 2).map(|t| t.kind))
                && matches!(link.low.as_str(), "to" | "until" | "through")
            {
                return ok(rate.frames(a), rate.frames(b));
            }
        }
        // "the first 5 seconds", "the last half minute"
        for (i, t) in p.toks.iter().enumerate() {
            let len = p.toks.get(i + 1).and_then(|t| length(t.kind, fps)).map(|s| rate.frames(s).max(1));
            match (t.kind, len) {
                (Kind::Ordinal(1), Some(n)) => return ok(base.0, base.0 + n),
                _ if t.low == "last" || t.low == "final" => {
                    if let Some(n) = len {
                        return ok(base.1 - n, base.1);
                    }
                }
                _ => {}
            }
        }
        for (i, t) in p.toks.iter().enumerate() {
            if t.kind != Kind::Word {
                continue;
            }
            // "The 3 seconds after 0:10" is only that much.
            let some = i.checked_sub(1).and_then(|k| length(p.toks[k].kind, fps)).map(|s| rate.frames(s).max(1));
            match t.low.as_str() {
                "after" | "past" => {
                    if let Some((a, _)) = self.place(p, i + 1, base, true) {
                        return ok(a, some.map_or(base.1, |n| a + n));
                    }
                }
                "before" | "until" => {
                    if let Some((b, _)) = self.place(p, i + 1, base, false) {
                        return ok(some.map_or(base.0, |n| b - n), b);
                    }
                }
                _ => {}
            }
        }
        // "at 0:05 for 2 seconds"
        let at = p.find("at|from|starting at").and_then(|r| self.place(p, r.end, base, false));
        let len = p.find("for").and_then(|r| p.toks.get(r.end)).and_then(|t| length(t.kind, fps));
        if let (Some((a, _)), Some(n)) = (at, len) {
            return ok(a, a + rate.frames(n));
        }
        if p.has("this part|this section|the selection|this range|this bit") {
            return self.focus.range.map(|r| (r[0], r[1])).filter(|r| r.1 > r.0);
        }
        None
    }

    /// "Zoom in when she says storm": the same request with the times of these words in it.
    pub fn when_said(&self, p: &Phrase) -> Option<std::result::Result<Phrase, String>> {
        const SAY: &str = "say|says|said|saying|mention|mentions|talk about|talks about|talking about|speak about|speaks about|speak of|talk of";
        let w = p.find("when|while|whenever|as soon as|the moment|where|every time")?;
        // In "a title saying when he said yes" all of it is text.
        if p.find("saying|says|called|named|write|type|narrate|read|reading|script|storyboard|about").is_some_and(|r| r.start < w.start) {
            return None;
        }
        let v = p.find_from(SAY, w.end).filter(|v| v.start <= w.end + 4)?;
        if w.start == 0 && p.toks.len() <= v.end + 3 || p.has("remove|delete|take out|get rid of|erase|drop|bleep|censor|mute|keep|move|find|show me|where does|when does|when do|when did|search|locate|look for|the part|the parts|the bit|cut out") || p.has("cut") && !p.has("cut to|cut away") {
            return None;
        }
        let tail = &p.toks[v.end..];
        let quote = tail.iter().position(|k| k.kind == Kind::Quote);
        let stop = tail.iter().position(|k| matches!(k.kind, Kind::Sep(_) | Kind::Time(_) | Kind::Clock(_)) || matches!(k.low.as_str(), "for" | "with")).unwrap_or(tail.len());
        let (text, used) = match quote {
            Some(q) => (tail[q].raw.clone(), q + 1),
            None => (raw(&tail[..stop].iter().skip_while(|k| k.is("the|word|words|a|about|name")).cloned().collect::<Vec<_>>()), stop),
        };
        if words_of(&text).is_empty() {
            return None;
        }
        let s = self.seq().ok()?;
        let all = query::spoken_words(&self.d.project, &s);
        if all.is_empty() {
            return Some(Err("There are no words on this timeline yet. Transcribe the clips first, then ask again.".into()));
        }
        let about = p.toks[v.clone()].iter().any(|k| matches!(k.low.as_str(), "about" | "of"));
        let mut hits = super::film::said(&all, &text);
        if hits.is_empty() && about {
            let mut words: Vec<String> = words_of(&text).into_iter().filter(|w| !is_stop(w)).collect();
            words.sort_by_key(|w| std::cmp::Reverse(w.len()));
            hits = words.iter().map(|w| super::film::said(&all, w)).find(|h| !h.is_empty()).unwrap_or_default();
        }
        let Some(h) = hits.first().cloned() else { return Some(Err(format!("Nobody says '{}' on this timeline.", crate::planners::text::shorten(&text, 40)))) };
        let (mut a, mut b) = (all[h.start].start_seconds, all[h.end - 1].end_seconds);
        if about {
            // The whole sentence is about it.
            let lines = crate::planners::text::sentences(&all.iter().map(|w| (w.start_seconds, w.end_seconds, w.text.as_str(), w.speaker.as_str())).collect::<Vec<_>>(), 0.7);
            if let Some(l) = lines.into_iter().find(|l| l.contains(&h.start)) {
                (a, b) = (all[l.start].start_seconds, all[l.end - 1].end_seconds);
            }
        }
        let at = |s: f64| Tok { w: "clock".into(), low: "clock".into(), raw: String::new(), kind: Kind::Clock(s) };
        let word = |w: &str| Tok { w: stem(w), low: w.into(), raw: w.into(), kind: Kind::Word };
        let mut toks = p.toks[..w.start].to_vec();
        // A title for a word that is said shows that word.
        if p.quotes().len() <= 1 && quote.is_some() && p.find("title|text|caption card|headline").is_some_and(|r| r.start < w.start) {
            toks.extend([word("saying"), Tok { w: text.clone(), low: text.to_lowercase(), raw: crate::planners::text::capital(&text), kind: Kind::Quote }]);
        }
        toks.extend([word("from"), at(a), word("to"), at(b.max(a + 2.5))]);
        toks.extend_from_slice(&p.toks[(v.end + used).min(p.toks.len())..]);
        Some(Ok(Phrase { toks, inherited: p.inherited }))
    }

    /// "From 0:10 to 0:20, make it black and white": a part that only says where the next one happens goes into it.
    pub fn lead_into(&mut self, p: &Phrase, next: &mut Phrase) -> bool {
        if !p.starts("from|between|at|in|on|for|during|after|before|until|within|take|select|grab|pick|choose|go from|go to|use|with") || p.toks.len() > 10 || !p.quotes().is_empty() || p.has("out|away|off|only|music|song") {
            return false;
        }
        let verb = p.starts("take|select|grab|pick|choose|go from|go to|use");
        let timed = p.toks.iter().any(|k| matches!(k.kind, Kind::Clock(_))) || self.range(p, None).is_some();
        if timed {
            let from = if p.starts("go from|go to") { 1 } else { usize::from(verb) };
            // Words after "saying" are a text, so the place goes before them.
            let i = next.find("saying|says|that says|reading|called|named|titled").map(|r| r.start).or_else(|| next.toks.iter().position(|k| k.kind == Kind::Quote)).unwrap_or(next.toks.len());
            next.toks.splice(i..i, p.toks[from..].iter().cloned());
            return true;
        }
        let f = self.clips(p, Want::Any);
        if f.named && f.missing.is_none() && !f.ids.is_empty() {
            self.last = f.ids;
            next.inherited = true;
            return true;
        }
        false
    }

    /// A moment: "at 0:10", "here", "at the end", "after the second clip".
    pub fn point(&self, p: &Phrase) -> Option<i64> {
        let s = self.seq().ok()?;
        let base = (0, s.duration());
        for (i, t) in p.toks.iter().enumerate() {
            if t.kind != Kind::Word {
                continue;
            }
            let ahead = matches!(t.low.as_str(), "after" | "between");
            if matches!(t.low.as_str(), "at" | "to" | "after" | "before" | "from" | "on" | "around" | "in" | "near" | "between")
                && let Some((f, j)) = self.place(p, i + 1, base, ahead)
            {
                // "in 2 seconds" is a length, and "to 5 seconds" too.
                if matches!(t.low.as_str(), "in" | "to" | "from") && !matches!(p.toks[j - 1].kind, Kind::Clock(_) | Kind::Word | Kind::Ordinal(_)) {
                    continue;
                }
                // "2 seconds before the end"
                let timed = i.checked_sub(1).filter(|k| *k == 0 || p.toks[k - 1].low != "for");
                let by = timed.and_then(|k| length(p.toks[k].kind, self.fps())).map_or(0, |s| self.rate().frames(s));
                return Some(match t.low.as_str() {
                    "after" => f + by,
                    "before" => (f - by).max(0),
                    _ => f,
                });
            }
        }
        if p.has("here|at the playhead|playhead|right now|at this point|at the cursor|now") {
            return Some(self.focus.playhead);
        }
        p.first(|k| if let Kind::Clock(c) = k { Some(self.rate().frames(c)) } else { None })
    }
}

fn has_all(have: &[String], want: &[String]) -> bool {
    !want.is_empty() && want.iter().all(|w| have.contains(w) || have.contains(&stem(w)))
}
