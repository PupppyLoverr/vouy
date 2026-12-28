//! Finds moments by words that are said, by how a shot looks, by names, and by what is written in the film.
//!
//! [`Index`] keeps what is known about a project ready, so that a search over a hundred hours of transcript takes a few
//! milliseconds. `vv_engine` keeps one up to date for the open project. [`search`] makes one for a single question.

mod ask;
mod find;
mod index;
mod looks;
mod page;
mod text;

pub use index::{Index, Reading};
pub use page::{Page, print};

use serde::Serialize;
use std::sync::Arc;
use vv_core::{Id, MediaItem, Project, Shot};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hit {
    pub media: Id,
    pub start: f64,
    pub end: f64,
    pub score: f32,
    /// Why it matched, in plain words.
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentKind {
    /// Words that are spoken in the footage.
    Said,
    /// A shot that looks like it.
    Seen,
    /// A file with that name, tag, folder or kind.
    Named,
    /// Something written in the film: a title, a caption, a marker, a note, a scene, or the name or note of a clip.
    Film,
}

/// Where the film shows a moment, in frames of a sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Place {
    pub sequence: Id,
    pub clip: Option<Id>,
    pub start: i64,
    pub end: i64,
}

/// A stretch of footage, or a place in the film, that answers a query.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Moment {
    pub kind: MomentKind,
    /// The file. None for what is only in the film, such as a title.
    pub media: Option<Id>,
    /// Seconds in the file, ready to be put into the film as they are. Without a file, seconds in the sequence of `place`.
    pub from: f64,
    pub to: f64,
    /// 0 to 1.
    pub score: f32,
    /// Why it was found, in plain words, such as "Says \"harbour\", looks like night".
    pub why: String,
    /// The sentence that is spoken or written, or the name of the file. Empty for a shot.
    pub text: String,
    /// The found words in `text`, as start and end in bytes, in order.
    pub found: Vec<[usize; 2]>,
    /// Seconds in the file for a small picture. For spoken words the picture at which the first found word is said.
    pub still: f64,
    /// Where the film shows it already, or where the words stand in the film.
    pub place: Option<Place>,
}

/// How many moments of each kind there are, whatever the limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub said: usize,
    pub seen: usize,
    pub named: usize,
    pub film: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Found {
    /// Best first, all kinds together.
    pub moments: Vec<Moment>,
    pub counts: Counts,
}

/// Searches names, tags, transcripts, shot tags, colours, light, motion, faces and camera moves.
///
/// It reads the whole project for one question. Where many are asked, keep an [`Index`].
pub fn search(project: &Project, query: &str, limit: usize) -> Vec<Hit> {
    use rayon::prelude::*;
    if limit == 0 || query.trim().is_empty() {
        return vec![];
    }
    let mut index = Index::default();
    let todo: Vec<Arc<MediaItem>> = index.follow(&Arc::new(project.clone()));
    let read: Vec<Reading> = todo.par_iter().map(|m| Reading::of(m, None)).collect();
    read.into_iter().for_each(|r| index.put(r));
    let hit = |m: Moment| Some(Hit { media: m.media.filter(|_| m.kind != MomentKind::Film)?, start: m.from, end: m.to, score: m.score, reason: m.why });
    let mut hits: Vec<Hit> = index.find(query, limit).moments.into_iter().filter_map(hit).collect();
    hits.truncate(limit);
    hits
}

/// The words as one text, and where each stands in it. Scripts without spaces get none.
fn join<'a>(words: impl Iterator<Item = &'a str>) -> (String, Vec<[usize; 2]>) {
    let mut out = String::new();
    let mut at = vec![];
    for w in words {
        let w = w.trim();
        let close = out.chars().next_back().is_none_or(|c| text::unspaced(c) || matches!(c, '。' | '、' | '，' | '？' | '！'))
            && w.starts_with(|c: char| text::unspaced(c) || !c.is_alphanumeric());
        if !out.is_empty() && !close && !w.is_empty() {
            out.push(' ');
        }
        at.push([out.len(), out.len() + w.len()]);
        out.push_str(w);
    }
    (out, at)
}

fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// How alike two lists of numbers are, from 0 to 1. 0 when one is missing.
pub(crate) fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(p, q)| p * q).sum::<f32>();
    (dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(1e-6)).clamp(0.0, 1.0)
}

/// Shots that look like a given one.
pub fn similar(project: &Project, media: Id, seconds: f64, limit: usize) -> Vec<Hit> {
    let shots = |m: &MediaItem| m.analysis.as_ref().map_or(vec![], |a| a.shots.clone());
    let Some(item) = project.media(media) else { return vec![] };
    let own = shots(item);
    let Some(at) = own
        .iter()
        .position(|s| seconds >= s.start && seconds < s.end)
        .or_else(|| (0..own.len()).min_by(|a, b| (own[*a].start - seconds).abs().total_cmp(&(own[*b].start - seconds).abs())))
    else {
        return vec![];
    };
    let want = &own[at];
    let mut hits = vec![];
    for m in &project.media {
        for (i, s) in shots(m).iter().enumerate() {
            if m.id == media && i == at {
                continue;
            }
            let score = closeness(want, s);
            if score > 0.0 {
                hits.push(Hit { media: m.id, start: s.start, end: s.end, score, reason: common(want, s) });
            }
        }
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(limit);
    hits
}

/// Likeness of two shots, 0 to 1.
fn closeness(a: &Shot, b: &Shot) -> f32 {
    let look = cosine(&a.descriptor, &b.descriptor);
    if look == 0.0 {
        return 0.0;
    }
    let people = 1.0 - ((a.faces.len().min(4) as f32 - b.faces.len().min(4) as f32).abs() / 4.0);
    let light = 1.0 - (a.brightness - b.brightness).abs();
    let pace = 1.0 - (a.motion - b.motion).abs();
    // Unrelated pictures still reach about 0.5, so the scale starts there.
    (((look - 0.5) / 0.5).clamp(0.0, 1.0) * 0.82 + 0.06 * people + 0.06 * light + 0.06 * pace).clamp(0.0, 1.0)
}

fn common(a: &Shot, b: &Shot) -> String {
    let mut out: Vec<String> = a.tags.iter().filter(|t| b.tags.contains(t)).take(4).cloned().collect();
    if !a.camera.is_empty() && a.camera == b.camera && a.camera != "static" {
        out.push(a.camera.clone());
    }
    if out.is_empty() { "Similar colours and layout".into() } else { format!("Similar colours and layout, both {}", out.join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::{Analysis, MediaInfo, MediaKind, Transcript, Word};

    fn shot(start: f64, end: f64, tags: &[&str], camera: &str, faces: usize) -> Shot {
        Shot {
            start,
            end,
            brightness: if tags.contains(&"dark") { 0.12 } else { 0.5 },
            motion: 0.2,
            sharpness: 0.8,
            color: if tags.contains(&"green") { [0.2, 0.5, 0.2] } else { [0.4, 0.4, 0.42] },
            faces: vec![[0.4, 0.3, 0.1, 0.2]; faces],
            camera: camera.into(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            score: 0.6,
            descriptor: if tags.contains(&"green") { vec![0.1, 0.9, 0.2] } else { vec![0.9, 0.1, 0.3] },
            ..Default::default()
        }
    }

    fn project() -> Project {
        let mut p = Project::new("Test");
        let words = |t: &str| -> Vec<Word> {
            t.split(' ')
                .enumerate()
                .map(|(i, w)| Word { text: w.into(), start: i as f64 * 0.5, end: i as f64 * 0.5 + 0.4, confidence: 1.0, speaker: String::new() })
                .collect()
        };
        let mut add = |name: &str, kind: MediaKind, text: &str, shots: Vec<Shot>| {
            let id = p.new_id();
            p.media.push(Arc::new(MediaItem {
                id,
                name: name.into(),
                path: String::new(),
                kind,
                bin: None,
                tags: vec![],
                rating: 0,
                label: 0,
                proxy: None,
                credit: None,
                info: MediaInfo { duration: 30.0, ..Default::default() },
                transcript: (!text.is_empty()).then(|| Arc::new(Transcript { language: "en".into(), words: words(text), engine: String::new() })),
                analysis: (!shots.is_empty()).then(|| Arc::new(Analysis { shots, ..Default::default() })),
                waiting: None,
                input: None,
                offset: 0.0,
                rights: None,
            }));
            id
        };
        add(
            "interview.mp4",
            MediaKind::Video,
            "We walked along the coast. Then the storm arrived and everybody ran back to the old lighthouse.",
            vec![shot(0.0, 12.0, &["warm"], "static", 1), shot(12.0, 30.0, &["dark", "night"], "pan left", 0)],
        );
        add("forest_walk.mov", MediaKind::Video, "", vec![shot(0.0, 9.0, &["green", "day"], "push in", 0), shot(9.0, 30.0, &["green", "wide"], "static", 0)]);
        add("rain.wav", MediaKind::Audio, "", vec![]);
        p
    }

    #[test]
    fn finds_words_that_are_said() {
        let p = project();
        let h = search(&p, "walking on the coast", 5);
        assert_eq!((h[0].media, h[0].start), (p.media[0].id, 0.0));
        assert!(h[0].reason.contains("walked") && h[0].reason.starts_with("Says"), "{}", h[0].reason);
        assert!(h[0].end < 4.0);
        let h = search(&p, "\"the old lighthouse\"", 5);
        assert!(h.len() == 1 && h[0].reason.contains("the old lighthouse"));
        assert!(search(&p, "\"old the lighthouse\"", 5).is_empty());
        // One wrong letter.
        assert!(!search(&p, "lighthuose", 5).is_empty());
    }

    #[test]
    fn finds_looks() {
        let p = project();
        let h = search(&p, "dark shots panning left", 5);
        assert!(h[0].start == 12.0 && h[0].reason == "Dark, the camera pans left", "{h:?}");
        let h = search(&p, "green", 5);
        assert!(h.len() == 2 && h.iter().all(|h| h.media == p.media[1].id));
        let h = search(&p, "a face", 5);
        assert!(h.len() == 1 && h[0].reason == "A face");
        let h = search(&p, "wide green", 5);
        assert_eq!(h[0].start, 9.0);
    }

    #[test]
    fn finds_names_once() {
        let p = project();
        let h = search(&p, "rain", 5);
        assert!(h.len() == 1 && h[0].media == p.media[2].id && h[0].reason == "Named \"rain.wav\"", "{h:?}");
        assert_eq!(search(&p, "walk forest", 5)[0].media, p.media[1].id);
        assert!(search(&p, "submarine", 5).is_empty() && search(&p, "", 5).is_empty());
    }

    #[test]
    fn finds_shots_that_look_alike() {
        let p = project();
        let h = similar(&p, p.media[1].id, 2.0, 3);
        assert_eq!((h[0].media, h[0].start), (p.media[1].id, 9.0));
        assert!(h[0].score > h[1].score && h[0].reason.contains("green"));
    }
}
