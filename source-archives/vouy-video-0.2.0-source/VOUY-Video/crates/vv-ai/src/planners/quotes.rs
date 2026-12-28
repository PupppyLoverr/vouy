//! Finds what people say in the footage, with its place. The words are always those of the transcript.

use super::listen::has_words;
use super::moments::{Passage, choose, heard, passages};
use super::text::{norm, similarity, words_of};
use crate::Toolbox;
use std::sync::Arc;
use vv_core::papers::Quote;
use vv_core::*;

/// A line that somebody says, with every place where they say it, the chosen one first.
#[derive(Clone, Debug)]
pub struct Line {
    /// The words of the chosen take.
    pub text: String,
    pub speaker: String,
    pub takes: Vec<Quote>,
    pub why: String,
}

fn files<'a>(p: &'a Project, media: &[Id]) -> Vec<&'a Arc<MediaItem>> {
    p.media.iter().filter(|m| has_words(m) && (media.is_empty() || media.contains(&m.id))).collect()
}

fn run_at(m: &MediaItem, from: f64, to: f64) -> &[Word] {
    let w = m.transcript.as_ref().map_or(&[][..], |t| &t.words);
    let mid = |w: &Word| (w.start + w.end) / 2.0;
    let a = w.partition_point(|w| mid(w) < from);
    let b = w.partition_point(|w| mid(w) <= to);
    &w[a.min(b)..b]
}

/// The words that the transcript has between two seconds of a file.
pub fn said_at(m: &MediaItem, from: f64, to: f64) -> String {
    run_at(m, from, to).iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ")
}

/// How alike two texts are, word by word, from 0 to 1.
pub fn alike(a: &str, b: &str) -> f64 {
    similarity(&words_of(a), &words_of(b))
}

/// Every place where nearly these words are said, the nearest first.
pub(super) fn places(p: &Project, media: &[Id], text: &str) -> Vec<Quote> {
    let want = words_of(text);
    if want.is_empty() {
        return vec![];
    }
    // One word off in ten, and in a very short line none.
    let least = if want.len() < 4 { 0.99 } else { 0.8 };
    let mut out: Vec<(f64, Quote)> = vec![];
    for m in files(p, media) {
        let words = &m.transcript.as_ref().unwrap().words;
        let (at, plain): (Vec<usize>, Vec<String>) = words.iter().enumerate().flat_map(|(i, w)| words_of(&w.text).into_iter().map(move |t| (i, t))).unzip();
        let mut found: Vec<(f64, usize, usize)> = vec![];
        for i in 0..plain.len() {
            if !want.iter().take(3).any(|w| *w == plain[i]) {
                continue;
            }
            for n in [want.len(), want.len().saturating_sub(1), want.len() + 1, want.len() + 2] {
                let Some(run) = plain.get(i..i + n).filter(|r| !r.is_empty()) else { continue };
                let v = similarity(&want, run);
                if v >= least {
                    found.push((v, i, i + n));
                }
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut kept: Vec<(usize, usize)> = vec![];
        for (v, a, b) in found {
            if kept.iter().all(|k| b <= k.0 || a >= k.1) {
                kept.push((a, b));
                out.push((v, Quote { media: m.id, from: words[at[a]].start, to: words[at[b - 1]].end }));
            }
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|x| x.1).take(20).collect()
}

/// A line by its words, with all its takes. None when nobody says it.
pub fn find_line(p: &Project, media: &[Id], text: &str) -> Option<Line> {
    let takes = places(p, media, text);
    let first = takes.first()?;
    let run = run_at(p.media(first.media)?, first.from, first.to);
    let why = if takes.len() > 1 { format!("The nearest to these words of {} takes.", takes.len()) } else { "The only take.".into() };
    Some(Line { text: run.iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" "), speaker: run.first().map(|w| w.speaker.clone()).unwrap_or_default(), takes, why })
}

/// The strongest lines of the talk in some files, or in all, in the order they were said.
pub fn best_quotes(p: &Project, media: &[Id], count: usize, tools: &dyn Toolbox) -> Vec<Line> {
    let mut all: Vec<(Id, Passage)> = vec![];
    let files = files(p, media);
    for m in &files {
        let mut own = passages(&heard(m, tools), 2.0, 16.0);
        own.truncate(400);
        all.extend(own.into_iter().map(|x| (m.id, x)));
    }
    all.sort_by(|a, b| b.1.score.total_cmp(&a.1.score));
    // Times of different files do not touch each other.
    let mut offset = 0.0;
    let far: Vec<(Id, f64)> = files.iter().map(|m| { let at = offset; offset += m.info.duration.max(0.0) + 3600.0; (m.id, at) }).collect();
    let shift = |id: Id| far.iter().find(|f| f.0 == id).map_or(0.0, |f| f.1);
    let moved = all.into_iter().map(|(id, mut x)| {
        x.start += shift(id);
        x.end += shift(id);
        x
    });
    let mut best = choose(moved.collect(), count);
    best.sort_by(|a, b| a.start.total_cmp(&b.start));
    let lines = best.into_iter().filter_map(|x| {
        let (media, at) = *far.iter().rev().find(|f| f.1 <= x.start + 1e-6)?;
        let own = Quote { media, from: x.start - at, to: x.end - at };
        let apart = |q: &Quote| q.media != media || q.to <= own.from + 0.05 || q.from >= own.to - 0.05;
        let mut takes = vec![own];
        takes.extend(places(p, &[], &x.text).into_iter().filter(apart));
        let mut why = if takes.len() > 1 { format!("The strongest of {} takes", takes.len()) } else { "One of the strongest lines".into() };
        if !x.reasons.is_empty() {
            why.push_str(&format!(": {}", x.reasons.join(", ")));
        }
        why.push('.');
        Some(Line { text: said_at(p.media(media)?, own.from, own.to), speaker: x.speaker, takes, why })
    });
    lines.collect()
}

/// Where a take is played from and to: a breath more than the words, and never into the words beside them.
pub(super) fn played(m: &MediaItem, q: &Quote) -> (f64, f64) {
    let words = m.transcript.as_ref().map_or(&[][..], |t| &t.words);
    let before = words.iter().map(|w| w.end).filter(|e| *e <= q.from + 0.01).fold(0.0, f64::max);
    let after = words.iter().map(|w| w.start).filter(|s| *s >= q.to - 0.01).fold(m.info.duration, f64::min);
    ((q.from - ((q.from - before) / 2.0).clamp(0.0, 0.12)).max(0.0), (q.to + ((after - q.to) / 2.0).clamp(0.0, 0.2)).min(m.info.duration.max(q.to)))
}

/// True when some word is said between two seconds of a file.
pub(super) fn talks(m: &MediaItem, from: f64, to: f64) -> bool {
    m.transcript.as_ref().is_some_and(|t| t.words.iter().any(|w| w.start < to && w.end > from && !norm(&w.text).is_empty()))
}
