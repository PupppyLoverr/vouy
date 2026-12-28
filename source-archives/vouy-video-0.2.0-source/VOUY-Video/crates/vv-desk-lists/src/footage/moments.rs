//! What is said in the footage and what is seen in it, for the words in the search field (item 10). The engine finds
//! it; here is how it is written.

use std::collections::HashSet;
use std::ops::Range;

use vv_core::Id;
use vv_core::model::{Content, MediaItem, MediaKind, Project, TrackKind, TrackRole};
use vv_engine::Session;
pub use vv_engine::moments::{Coming, Moment, MomentKind, Moments};

/// The most that is listed of each kind.
pub const MOST: usize = 60;

/// The groups of moments. The names of files stand between those of the footage and those of the film.
pub const GROUPS: [(MomentKind, &str); 3] = [(MomentKind::Said, "Said"), (MomentKind::Seen, "Seen"), (MomentKind::Film, "In the film")];

/// The stretch that goes into the film, in seconds of the file. A photo has none.
pub fn stretch(m: &Moment) -> Option<(f64, f64)> {
    (m.to > m.from).then_some((m.from, m.to))
}

/// The words of a moment, and which of them were looked for. A shot has none of its own, so it says why it was found.
pub fn line(m: &Moment) -> (String, Vec<Range<usize>>) {
    if m.text.is_empty() {
        return (m.why.clone(), vec![]);
    }
    let only_letters = |f: &[usize; 2]| {
        let word = m.text.get(f[0]..f[1])?;
        let no = |c: char| !c.is_alphanumeric();
        let from = f[0] + (word.len() - word.trim_start_matches(no).len());
        let to = from + word.trim_matches(no).len();
        (to > from).then_some(from..to)
    };
    (m.text.clone(), m.found.iter().filter_map(only_letters).collect())
}

/// The same in at most so many letters, with the first found word in sight and dots where words were left out.
pub fn short(m: &Moment, most: usize) -> (String, Vec<Range<usize>>) {
    let (text, found) = line(m);
    if text.chars().count() <= most {
        return (text, found);
    }
    let first = found.first().map_or(0, |r| r.start);
    let starts: Vec<usize> = text.char_indices().map(|c| c.0).collect();
    let at = starts.partition_point(|s| *s < first);
    // A third of the room stands before the found word.
    let word = |s: usize| s == 0 || text[..s].ends_with(char::is_whitespace);
    let from = if at < most * 2 / 3 { 0 } else { starts[at - most / 3..=at].iter().copied().find(|s| word(*s)).unwrap_or(first) };
    let last = starts.get(starts.partition_point(|s| *s < from) + most.saturating_sub(4)).copied().unwrap_or(text.len());
    let to = if last == text.len() { last } else { text[from..last].rfind(char::is_whitespace).map_or(last, |s| from + s) };
    let (before, after) = (if from > 0 { "\u{2026} " } else { "" }, if to < text.len() { "\u{2026}" } else { "" });
    let kept = text[from..to].trim_end_matches(|c: char| !c.is_alphanumeric());
    let kept = if to < text.len() { kept } else { &text[from..to] };
    let end = from + kept.len();
    let found = found.into_iter().filter(|r| r.start >= from && r.end <= end).map(|r| r.start - from + before.len()..r.end - from + before.len()).collect();
    (format!("{before}{kept}{after}"), found)
}

/// Where a moment is, in seconds: in its file, or in the film for what was found there.
pub fn second(m: &Moment, rate: f64) -> f64 {
    match &m.place {
        Some(p) if m.kind == MomentKind::Film => p.start as f64 / rate.max(1.),
        _ => m.from,
    }
}

/// Files with sound in which somebody may speak and whose words are not written down. A file that the film uses only as
/// music or as a sound has none.
pub fn unheard(p: &Project) -> Vec<Id> {
    let (mut quiet, mut spoken) = (HashSet::new(), HashSet::new());
    for t in p.sequences.iter().flat_map(|s| &s.tracks).filter(|t| t.kind == TrackKind::Audio) {
        let set = if matches!(t.group(), TrackRole::Music | TrackRole::Sound) { &mut quiet } else { &mut spoken };
        set.extend(t.clips.iter().filter_map(|c| if let Content::Media { media } = c.content { Some(media) } else { None }));
    }
    let speaks = |m: &MediaItem| m.kind != MediaKind::Audio || !quiet.contains(&m.id) || spoken.contains(&m.id);
    p.media.iter().filter(|m| m.info.has_audio && m.transcript.is_none() && speaks(m)).map(|m| m.id).collect()
}

/// The line under the results that says what is still being looked at, or which work would add more.
pub fn coming_line(c: &Coming) -> Option<(String, Option<Work>)> {
    let files = |n: usize| if n == 1 { "1 file".to_string() } else { format!("{n} files") };
    if c.measuring > 0 {
        return Some((format!("Still looking at {}", files(c.measuring)), None));
    }
    if c.unheard > 0 {
        return Some((format!("{} without a transcript", files(c.unheard)), Some(Work::Hear)));
    }
    (c.unseen > 0).then(|| (format!("{} not looked at yet", files(c.unseen)), Some(Work::Look)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Look,
    Hear,
}

impl Work {
    pub fn name(self) -> &'static str {
        match self {
            Work::Look => "Look now",
            Work::Hear => "Write it down",
        }
    }

    /// Starts it for every file that lacks it.
    pub fn start(self, session: &Session) {
        let p = session.project();
        match self {
            Work::Look => p.media.iter().filter(|m| m.kind != MediaKind::Audio && m.analysis.is_none()).for_each(|m| _ = session.analyse(m.id)),
            Work::Hear => unheard(&p).into_iter().for_each(|id| _ = session.transcribe(id, None)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str, word: &str) -> Moment {
        let at = text.find(word).unwrap();
        Moment { kind: MomentKind::Said, media: Some(1), from: 0., to: 4., score: 1., why: String::new(), text: text.into(), found: vec![[at, at + word.len()]], still: 0., place: None }
    }

    #[test]
    fn the_found_word_is_marked_alone_and_always_in_sight() {
        let m = said("Shore. (Birds,) and wind", "(Birds,)");
        let (t, f) = line(&m);
        assert_eq!(&t[f[0].clone()], "Birds");
        assert_eq!(short(&m, 60).0, m.text, "a short sentence stays as it is");
        let long = "We walked for an hour along the wall of the old harbour, past the boats and the \u{e9}quipage, until the light went over the water and we stopped to listen to it";
        let (t, f) = short(&said(long, "light"), 60);
        assert!(t.starts_with('\u{2026}') && t.ends_with('\u{2026}') && t.chars().count() <= 62, "{t}");
        assert_eq!(&t[f[0].clone()], "light");
        let (t, f) = short(&said(long, "walked"), 60);
        assert!(t.starts_with("We walked") && t.ends_with('\u{2026}'), "{t}");
        assert_eq!(&t[f[0].clone()], "walked");
        let (t, _) = short(&said(long, "listen"), 60);
        assert!(t.ends_with("listen to it"), "{t}");
    }

    #[test]
    fn what_was_found_in_the_film_says_where_in_the_film() {
        let place = vv_engine::moments::Place { sequence: 1, clip: None, start: 250, end: 400 };
        let there = Moment { place: Some(place), from: 7., ..said("Dust", "Dust") };
        assert_eq!(second(&there, 25.), 7.);
        assert_eq!(second(&Moment { kind: MomentKind::Film, ..there }, 25.), 10.);
    }

    #[test]
    fn what_is_missing_is_said_in_one_line() {
        let line = |c: Coming| coming_line(&c).map(|l| (l.0, l.1));
        assert_eq!(line(Coming { measuring: 5, unheard: 3, ..Default::default() }), Some(("Still looking at 5 files".into(), None)));
        assert_eq!(line(Coming { unheard: 1, unseen: 4, ..Default::default() }), Some(("1 file without a transcript".into(), Some(Work::Hear))));
        assert_eq!(line(Coming { unseen: 2, ..Default::default() }), Some(("2 files not looked at yet".into(), Some(Work::Look))));
        assert_eq!(line(Coming::default()), None);
    }

    #[test]
    fn music_is_not_written_down() {
        let mut p = Project::new("Film");
        for (id, kind) in [(1, MediaKind::Audio), (2, MediaKind::Audio), (3, MediaKind::Video)] {
            let info = vv_core::model::MediaInfo { has_audio: true, ..Default::default() };
            let m = MediaItem { id, name: String::new(), path: Default::default(), kind, info, bin: None, tags: vec![], rating: 0, label: 0, proxy: None, transcript: None, analysis: None, credit: None, waiting: None, input: None, offset: 0.0, rights: None };
            p.media.push(m.into());
        }
        assert_eq!(unheard(&p), [1, 2, 3], "nobody knows yet what a file is that the film does not use");
        let s = std::sync::Arc::make_mut(&mut p.sequences[0]);
        let track = s.tracks.iter_mut().find(|t| t.kind == TrackKind::Audio).unwrap();
        let track = std::sync::Arc::make_mut(track);
        track.role = Some(TrackRole::Music);
        for (id, media) in [(71, 1), (72, 3)] {
            track.clips.push(vv_core::model::Clip::new(id, "", Content::Media { media }, id as i64 * 100, 50).into());
        }
        assert_eq!(unheard(&p), [2, 3], "a film with a picture may have speech, wherever its sound lies");
    }
}
