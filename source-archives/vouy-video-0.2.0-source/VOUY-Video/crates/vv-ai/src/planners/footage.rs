//! Shots of the project as raw material: what is in them and which words they fit.

use super::listen;
use super::text::{group_of, is_stop, stem, words_of};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use vv_core::*;

/// A shot of a media item, or a piece of one that has not been analysed.
#[derive(Clone, Debug)]
pub(crate) struct Take<'a> {
    pub media: Id,
    pub shot: Cow<'a, Shot>,
    pub still: bool,
    /// Stems of tags, names and what is said in it.
    pub words: Vec<String>,
    /// The shot was described, so light, motion and tags can be trusted.
    pub known: bool,
    /// Its name or its tags say what it shows. A name such as IMG_0012 does not.
    pub named: bool,
}

impl Take<'_> {
    pub fn seconds(&self) -> f64 {
        if self.still { f64::INFINITY } else { (self.shot.end - self.shot.start).max(0.0) }
    }
}

/// Names of cameras and editors that say nothing about a picture.
const DULL: &[&str] = &["img", "dsc", "mov", "mp4", "clip", "video", "untitled", "final", "copy", "gopro", "dji", "mvi", "gx", "gh", "pxl", "vid", "screen", "recording", "scene", "take", "shot", "footage", "raw", "edit", "export", "sequence", "jpg", "png", "jpeg", "webm", "mkv", "file", "new", "image", "photo", "picture"];

/// Stems of names that sort files and do not describe them.
const VAGUE: &[&str] = &["day", "part", "trip", "camera", "cam", "movie", "film", "test", "demo", "holiday", "project", "various", "stock", "material", "main", "side", "best", "good"];

pub(crate) fn name_words(name: &str) -> Vec<String> {
    let base = name.rsplit_once('.').filter(|(_, e)| e.len() <= 4).map_or(name, |(b, _)| b);
    words_of(&base.replace(['_', '-', '.'], " ")).into_iter().filter(|w| w.len() > 2 && !w.chars().any(|c| c.is_ascii_digit()) && !is_stop(w) && !DULL.contains(&w.as_str())).collect()
}

/// Every shot of some media, or of everything with a picture when the list is empty.
pub(crate) fn takes<'a>(p: &'a Project, media: &[Id]) -> Vec<Take<'a>> {
    let mut out = vec![];
    let wanted: HashSet<Id> = media.iter().copied().collect();
    for m in p.media.iter().filter(|m| m.kind != MediaKind::Audio && (wanted.is_empty() || wanted.contains(&m.id))) {
        let mut base: Vec<String> = name_words(&m.name).iter().chain(m.tags.iter().flat_map(|t| words_of(t)).collect::<Vec<_>>().iter()).map(|w| stem(w)).collect();
        base.dedup();
        let named = base.iter().any(|w| !VAGUE.contains(&w.as_str()));
        let shots = m.analysis.as_ref().map_or(&[][..], |a| &a.shots);
        let with = |s: &Shot| {
            let mut w = base.clone();
            for x in s.tags.iter().flat_map(|t| words_of(&t.replace('_', " "))).chain((!s.faces.is_empty()).then(|| "person".to_string())) {
                let x = stem(&x);
                if !w.contains(&x) {
                    w.push(x);
                }
            }
            w
        };
        if m.kind == MediaKind::Image {
            let shot = shots.first().map_or_else(|| Cow::Owned(Shot { score: 0.45, brightness: 0.5, sharpness: 0.5, ..Default::default() }), Cow::Borrowed);
            out.push(Take { media: m.id, words: with(&shot), shot, still: true, known: !shots.is_empty(), named });
            continue;
        }
        let total = m.info.duration;
        if total <= 0.0 {
            continue;
        }
        if shots.is_empty() {
            // Not analysed: take even pieces and trust them less.
            let n = (total / 8.0).ceil().clamp(1.0, 2000.0);
            for i in 0..n as usize {
                let shot = Shot { start: total * i as f64 / n, end: total * (i + 1) as f64 / n, score: 0.35, brightness: 0.4, motion: 0.2, sharpness: 0.4, ..Default::default() };
                out.push(Take { media: m.id, words: base.clone(), shot: Cow::Owned(shot), still: false, known: false, named });
            }
            continue;
        }
        for s in shots {
            let (a, b) = (s.start.max(0.0), s.end.min(total));
            if b - a < 0.15 {
                continue;
            }
            let shot = if a != s.start || b != s.end { Cow::Owned(Shot { start: a, end: b, ..s.clone() }) } else { Cow::Borrowed(s) };
            out.push(Take { media: m.id, words: with(&shot), shot, still: false, known: true, named });
        }
    }
    out
}

/// Finds takes for lines of text without comparing every word with every shot.
pub(crate) struct Index {
    exact: HashMap<String, Vec<usize>>,
    group: HashMap<u8, Vec<usize>>,
    /// Words that most shots have say little.
    common: usize,
}

/// A take that fits a line: how well from 0 to 1, and the words that matched, first from the line.
#[derive(Clone, Debug)]
pub(crate) struct Fit {
    pub take: usize,
    pub score: f32,
    pub said: String,
    pub seen: String,
}

impl Index {
    pub fn new(takes: &[Take]) -> Self {
        let mut i = Index { exact: HashMap::new(), group: HashMap::new(), common: (takes.len() * 7 / 10).max(3) };
        for (n, t) in takes.iter().enumerate() {
            let mut groups: Vec<u8> = vec![];
            for w in &t.words {
                let e = i.exact.entry(w.clone()).or_default();
                if e.last() != Some(&n) {
                    e.push(n);
                }
                groups.extend(group_of(w));
            }
            groups.sort_unstable();
            groups.dedup();
            groups.into_iter().for_each(|g| i.group.entry(g).or_default().push(n));
        }
        i
    }

    /// Takes that fit the words, best first. Give it words as they are said.
    pub fn find(&self, takes: &[Take], line: &[String]) -> Vec<Fit> {
        let mut found: HashMap<usize, (f32, f32, String, String)> = HashMap::new();
        let mut done: HashSet<String> = HashSet::new();
        for w in line.iter().filter(|w| !is_stop(w)) {
            let s = stem(w);
            if !done.insert(s.clone()) {
                continue;
            }
            let mut add = |n: usize, v: f32, seen: &str| {
                let f = found.entry(n).or_insert((0.0, 0.0, String::new(), String::new()));
                f.0 += v;
                if v > f.1 {
                    (f.1, f.2, f.3) = (v, w.clone(), seen.to_string());
                }
            };
            let exact = self.exact.get(&s).filter(|e| e.len() <= self.common);
            exact.into_iter().flatten().for_each(|n| add(*n, 1.0, &s));
            let mut related: HashSet<usize> = HashSet::new();
            for g in group_of(&s) {
                for n in self.group.get(g).filter(|e| e.len() <= self.common).into_iter().flatten() {
                    if exact.is_none_or(|e| e.binary_search(n).is_err()) && related.insert(*n) {
                        let seen = takes[*n].words.iter().find(|x| group_of(x).contains(g)).map_or("", |x| x.as_str());
                        add(*n, 0.55, seen);
                    }
                }
            }
        }
        let mut v: Vec<Fit> = found.into_iter().map(|(take, (t, _, said, seen))| Fit { take, score: 1.0 - (-1.4 * t).exp(), said, seen }).collect();
        v.sort_by(|a, b| b.score.total_cmp(&a.score).then(takes[b.take].shot.score.total_cmp(&takes[a.take].shot.score)).then(a.take.cmp(&b.take)));
        v
    }
}

/// Media whose speech is heard on a timeline.
pub(crate) fn speaking(p: &Project, s: &Sequence) -> HashSet<Id> {
    let mut out = HashSet::new();
    for t in &s.tracks {
        for c in &t.clips {
            if let Some((m, _)) = listen::source(p, c, true).filter(|(m, _)| listen::has_words(m)) {
                out.insert(m.id);
            }
        }
    }
    out
}
