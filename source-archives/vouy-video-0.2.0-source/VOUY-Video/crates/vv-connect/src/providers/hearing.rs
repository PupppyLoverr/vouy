//! Speech written down by a service, in one shape for all of them.

use super::desk::{Desk, SLOW_ANSWER};
use crate::net::{self, Request};
use crate::{ConnectError, Result};
use serde::Serialize;
use serde_json::Value;

/// That a service writes down speech, and how.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hears {
    pub model: String,
    /// The longest recording in seconds, where the service names one.
    pub longest: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct HeardWord {
    pub text: String,
    /// Seconds from the start of the recording.
    pub start: f64,
    pub end: f64,
    /// "Speaker 1", or empty.
    pub speaker: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Heard {
    /// Such as "en".
    pub language: String,
    pub words: Vec<HeardWord>,
    pub model: String,
}

/// ISO 639-3 codes that a service may answer with, and the short ones that the app uses.
const SHORT: &[(&str, &str)] = &[
    ("eng", "en"), ("deu", "de"), ("ger", "de"), ("fra", "fr"), ("fre", "fr"), ("spa", "es"), ("ita", "it"), ("por", "pt"), ("nld", "nl"), ("dut", "nl"), ("pol", "pl"),
    ("rus", "ru"), ("ukr", "uk"), ("tur", "tr"), ("ara", "ar"), ("heb", "he"), ("hin", "hi"), ("ben", "bn"), ("tam", "ta"), ("tel", "te"), ("urd", "ur"), ("fas", "fa"),
    ("zho", "zh"), ("cmn", "zh"), ("chi", "zh"), ("jpn", "ja"), ("kor", "ko"), ("vie", "vi"), ("tha", "th"), ("ind", "id"), ("msa", "ms"), ("fil", "tl"), ("tgl", "tl"),
    ("swe", "sv"), ("dan", "da"), ("nor", "no"), ("nob", "no"), ("fin", "fi"), ("isl", "is"), ("ell", "el"), ("ces", "cs"), ("slk", "sk"), ("hun", "hu"), ("ron", "ro"),
    ("bul", "bg"), ("hrv", "hr"), ("srp", "sr"), ("slv", "sl"), ("lit", "lt"), ("lav", "lv"), ("est", "et"), ("cat", "ca"), ("eus", "eu"), ("glg", "gl"), ("swa", "sw"),
];

impl Heard {
    /// Puts the words in order and counts the speakers from 1 as they come.
    pub(crate) fn new(language: &str, mut words: Vec<HeardWord>, model: &str) -> Heard {
        words.retain(|w| !w.text.trim().is_empty() && w.start.is_finite() && w.end.is_finite());
        words.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut names: Vec<String> = vec![];
        for w in &mut words {
            w.start = w.start.max(0.0);
            w.end = w.end.max(w.start + 0.02);
            if !w.speaker.is_empty() {
                let n = names.iter().position(|n| *n == w.speaker).unwrap_or_else(|| {
                    names.push(w.speaker.clone());
                    names.len() - 1
                });
                w.speaker = format!("Speaker {}", n + 1);
            }
        }
        // One voice needs no name.
        if names.len() < 2 {
            words.iter_mut().for_each(|w| w.speaker.clear());
        }
        let low = language.trim().to_lowercase();
        let language = SHORT.iter().find(|(long, _)| *long == low).map_or(low.as_str(), |(_, short)| short).to_owned();
        Heard { language, words, model: model.into() }
    }
}

/// The words of a stretch of speech. Between them the time goes by their length.
pub(crate) fn spread(text: &str, start: f64, end: f64, speaker: &str) -> Vec<HeardWord> {
    let all: usize = text.split_whitespace().map(|w| w.chars().count()).sum();
    let (mut before, long) = (0, (end - start).max(0.0));
    let at = |n: usize| start + long * n as f64 / all.max(1) as f64;
    text.split_whitespace()
        .map(|w| {
            let from = before;
            before += w.chars().count();
            HeardWord { text: w.into(), start: at(from), end: at(before), speaker: speaker.into() }
        })
        .collect()
}

/// Without marks such as `<|speaker:0|>`.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("<|") {
        out.push_str(before);
        match after.split_once("|>") {
            Some((_, next)) => {
                out.push(' ');
                rest = next;
            }
            None => return out + "<|" + after,
        }
    }
    out + rest
}

impl Desk {
    /// Sends a recording once and waits for the words.
    pub fn listen(&self, request: Request, progress: &dyn Fn(f64, &str) -> bool) -> Result<Value> {
        let go = || progress(0.3, "Listening");
        if !go() {
            return Err(ConnectError::Cancelled);
        }
        let reply = net::create(self.name, request.idle(SLOW_ANSWER), &go)?;
        if !reply.head.is_ok() {
            return Err(net::refused(self.name, &reply));
        }
        reply.json().ok_or_else(|| self.strange())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_a_stretch() {
        let w = spread(&plain("<|speaker:0|>Hello  my friend<|x"), 1.0, 3.0, "a");
        let texts: Vec<&str> = w.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["Hello", "my", "friend<|x"]);
        assert!((w[0].start - 1.0).abs() < 1e-9 && (w[2].end - 3.0).abs() < 1e-9 && w.windows(2).all(|p| p[0].end <= p[1].start + 1e-9));
        assert!(spread(" ", 0.0, 1.0, "").is_empty());
    }

    #[test]
    fn speakers_and_languages() {
        let word = |t: &str, start: f64, s: &str| HeardWord { text: t.into(), start, end: start, speaker: s.into() };
        let h = Heard::new("ENG", vec![word("b", 2.0, "speaker_4"), word("a", 1.0, "speaker_9"), word(" ", 0.0, "x")], "m");
        assert_eq!(h.language, "en");
        assert_eq!(h.words.iter().map(|w| (w.text.as_str(), w.speaker.as_str())).collect::<Vec<_>>(), [("a", "Speaker 1"), ("b", "Speaker 2")]);
        assert!(h.words.iter().all(|w| w.end > w.start));
        assert_eq!(Heard::new("xx-YY", vec![word("a", 0.0, "one")], "m").words[0].speaker, "");
    }
}
