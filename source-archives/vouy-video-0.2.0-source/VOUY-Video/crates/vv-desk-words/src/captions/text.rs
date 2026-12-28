//! Work on spoken words and caption text that needs no window: finding and replacing, reading speed.

use std::ops::Range;

use vv_core::model::{Clip, Content, Word};
use vv_core::query::SpokenWord;
use vv_core::{Id, Param, Rate};

/// A silence between two words that is worth showing, in seconds.
pub const PAUSE: f64 = 0.6;
/// Letters a second that most people can read.
pub const READABLE: f64 = 17.;
/// From here on hardly anybody keeps up.
pub const TOO_FAST: f64 = 24.;

/// Sounds without a meaning. The planner that cuts them knows the same list.
const FILLERS: &[&str] = &[
    "um", "umm", "ummm", "uh", "uhh", "uhhh", "uhm", "erm", "er", "err", "hmm", "hm", "mm", "mmm", "mhm", "eh", "ehm", "euh", "heu", "\u{e4}h", "\u{e4}hm",
    "\u{f6}h", "\u{f6}hm", "hum",
];

pub fn norm(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub fn is_filler(word: &str) -> bool {
    FILLERS.contains(&norm(word).as_str())
}

/// Finds a phrase in a row of words. The last word of the phrase may be the start of a longer one, unless only `whole`
/// words count, as where they are replaced.
pub fn find<'a>(words: impl Iterator<Item = &'a str>, phrase: &str, whole: bool) -> Vec<Range<usize>> {
    let want: Vec<String> = phrase.split_whitespace().map(norm).filter(|w| !w.is_empty()).collect();
    if want.is_empty() {
        return vec![];
    }
    let all: Vec<String> = words.map(norm).collect();
    let mut out = vec![];
    let mut i = 0;
    while i + want.len() <= all.len() {
        let hit = want.iter().enumerate().all(|(k, w)| if !whole && k + 1 == want.len() { all[i + k].starts_with(w.as_str()) } else { all[i + k] == *w });
        if hit {
            out.push(i..i + want.len());
            i += want.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Puts new text in the place of some words. The new words share the time of the old ones.
pub fn replace_words(words: &[Word], range: Range<usize>, text: &str) -> Vec<Word> {
    let mut out = words.to_vec();
    let Some(old) = words.get(range.clone()).filter(|o| !o.is_empty()) else { return out };
    let new: Vec<&str> = text.split_whitespace().collect();
    let (a, b) = (old[0].start, old[old.len() - 1].end);
    let fresh: Vec<Word> = if new.len() == old.len() {
        old.iter().zip(&new).map(|(o, n)| Word { text: n.to_string(), confidence: 1., ..o.clone() }).collect()
    } else {
        let total: usize = new.iter().map(|w| w.chars().count() + 1).sum();
        let mut t = a;
        new.iter()
            .map(|w| {
                let d = (b - a) * (w.chars().count() + 1) as f64 / total as f64;
                t += d;
                Word { text: w.to_string(), start: t - d, end: t, confidence: 1., speaker: old[0].speaker.clone() }
            })
            .collect()
    };
    out.splice(range, fresh);
    out
}

/// New words in the clothes of the old ones: the signs around them stay, and so do a capital at the start and words all
/// in capitals. "Hello," with "hi" gives "Hi,". Capitals and signs that are typed count more.
pub fn dress(old: &str, new: &str) -> String {
    let sign = |c: &char| !c.is_alphanumeric();
    let new = new.trim();
    let (Some(first), Some(end)) = (old.chars().find(|c| !sign(c)), new.chars().last()) else { return new.into() };
    let mut upper = old.chars().filter(|c| c.is_alphabetic());
    let mut out = if old.chars().filter(|c| c.is_alphabetic()).count() > 1 && upper.all(char::is_uppercase) {
        new.to_uppercase()
    } else if first.is_uppercase() && !new.chars().any(char::is_uppercase) {
        let at = new.find(char::is_alphanumeric).unwrap_or(0);
        let mut rest = new[at..].chars();
        new[..at].chars().chain(rest.next().into_iter().flat_map(char::to_uppercase)).chain(rest).collect()
    } else {
        new.to_string()
    };
    if new.chars().next().is_some_and(|c| !sign(&c)) {
        out.insert_str(0, &old.chars().take_while(sign).collect::<String>());
    }
    if !sign(&end) {
        out.extend(old.chars().rev().take_while(sign).collect::<Vec<_>>().into_iter().rev());
    }
    out
}

/// Puts other words in the place of a phrase, as whole words and dressed as those were. `only` is the one place that is
/// meant, counted from the first. The lines stay broken where they are. Nothing when the phrase is not there.
pub fn replace_text(text: &str, phrase: &str, with: &str, only: Option<usize>) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let at = |i: usize| words[i].as_ptr() as usize - text.as_ptr() as usize;
    let mut places = find(words.iter().copied(), phrase, true);
    if let Some(n) = only {
        places = places.get(n).cloned().into_iter().collect();
    }
    let (mut out, mut done) = (String::new(), 0);
    for r in &places {
        let (from, to) = (at(r.start), at(r.end - 1) + words[r.end - 1].len());
        out.push_str(&text[done..from]);
        out.push_str(&dress(&text[from..to], with));
        done = to;
        if with.trim().is_empty() {
            // Of the two spaces around words that go one is left.
            let next = text[to..].chars().next().filter(|c| c.is_whitespace());
            done += next.map_or(0, char::len_utf8);
        }
    }
    out.push_str(&text[done..]);
    (!places.is_empty()).then(|| if with.trim().is_empty() { out.trim().to_string() } else { out })
}

pub fn letters_a_second(text: &str, seconds: f64) -> f64 {
    text.chars().filter(|c| !c.is_whitespace()).count() as f64 / seconds.max(0.04)
}

/// The text of a caption clip.
pub fn caption_text(c: &Clip) -> String {
    c.params.get("text").map(|p| p.at(0., 1.).text()).unwrap_or_default()
}

/// The frame inside a caption nearest to `want` at which a cut leaves words on both sides.
pub fn cut_frame(words: &[Word], want: i64, rate: Rate) -> Option<i64> {
    words
        .windows(2)
        .filter_map(|w| {
            let f = rate.frames(w[1].start);
            let f = if rate.seconds(f) > w[1].start { f - 1 } else { f };
            (rate.seconds(f) > w[0].start).then_some(f)
        })
        .min_by_key(|f| (f - want).abs())
}

/// One caption made of two that follow each other. The words keep their times.
pub fn join(a: &Clip, b: &Clip, seconds: impl Fn(i64) -> f64) -> Option<vv_core::edit::NewClip> {
    let (Content::Caption { words: x }, Content::Caption { words: y }) = (&a.content, &b.content) else { return None };
    let shift = seconds(b.start - a.start);
    let words = x.iter().cloned().chain(y.iter().map(|w| Word { start: w.start + shift, end: w.end + shift, ..w.clone() })).collect();
    let mut new = vv_core::edit::NewClip::new(Content::Caption { words }, a.start);
    new.duration = Some(b.end() - a.start);
    new.params = a.params.clone();
    new.params.insert("text".into(), Param::from(format!("{} {}", caption_text(a).trim(), caption_text(b).trim())));
    Some(new)
}

/// The words of each media item that a selection of spoken words covers, as indexes in its transcript.
pub fn by_media(words: &[SpokenWord], range: Range<usize>) -> Vec<(Id, Vec<usize>)> {
    let mut out: Vec<(Id, Vec<usize>)> = vec![];
    for w in &words[range] {
        match out.iter_mut().find(|m| m.0 == w.media) {
            Some(m) => m.1.push(w.index),
            None => out.push((w.media, vec![w.index])),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word { text: text.into(), start, end, confidence: 1., speaker: String::new() }
    }

    #[test]
    fn fillers_are_known() {
        assert!(is_filler("Um,") && !is_filler("umbrella"));
    }

    #[test]
    fn phrases_are_found() {
        let w = ["The", "old", "harbour,", "the", "OLD", "harb"];
        assert_eq!(find(w.iter().copied(), "old harb", false), [1..3, 4..6]);
        assert_eq!(find(w.iter().copied(), "the", true), [0..1, 3..4]);
        assert!(find(w.iter().copied(), " ", false).is_empty());
    }

    #[test]
    fn corrected_words_keep_the_time() {
        let w = [word("I", 0., 0.1), word("sea,", 0.2, 0.6), word("it", 0.7, 0.8)];
        let one = replace_words(&w, 1..2, &dress("sea,", "see"));
        assert_eq!((one[1].text.as_str(), one[1].start, one[1].end), ("see,", 0.2, 0.6));
        let two = replace_words(&w, 1..2, "can see");
        assert_eq!(two.len(), 4);
        assert!((two[1].start - 0.2).abs() < 1e-9 && (two[2].end - 0.6).abs() < 1e-9);
        assert_eq!(replace_words(&w, 0..1, "").len(), 2);
        assert_eq!(dress("Hello!", "goodbye"), "Goodbye!");
    }

    #[test]
    fn only_whole_words_are_replaced() {
        let put = |text, find, with| replace_text(text, find, with, None);
        assert_eq!(put("Colour and colours, colour.", "colour", "hue").as_deref(), Some("Hue and colours, hue."));
        assert_eq!(put("A dune\nand THE DUNE!", "dune", "hill").as_deref(), Some("A hill\nand THE HILL!"));
        assert_eq!(put("so the old harbour, then", "old harbour", "new port").as_deref(), Some("so the new port, then"));
        assert_eq!(put("Old\nharbour now", "old harbour", "quay").as_deref(), Some("Quay now"));
        assert_eq!(put("so um we go", "um", "").as_deref(), Some("so we go"));
        assert_eq!((put("the sand", "san", "x"), put("abc", "", "x")), (None, None));
        assert_eq!(replace_text("sea and sea", "sea", "sky", Some(1)).as_deref(), Some("sea and sky"), "only the place that is meant");
    }

    #[test]
    fn new_words_are_dressed_as_the_old() {
        let d = |old, new, want: &str| assert_eq!(dress(old, new), want, "{old} with {new}");
        d("\"Hello,", "goodbye", "\"Goodbye,");
        d("Hello,", "goodbye!", "Goodbye!");
        d("HARBOUR", "old port", "OLD PORT");
        d("harbour", "NASA", "NASA");
        d("Phone", "iPad", "iPad");
        d("I", "we", "We");
        d("\u{fc}ber", "\u{f6}l", "\u{f6}l");
        d("\u{dc}ber", "\u{f6}l", "\u{d6}l");
    }

    #[test]
    fn a_cut_leaves_words_on_both_sides() {
        let w = [word("one", 0., 0.4), word("two", 0.5, 0.9), word("three", 1.01, 1.4)];
        let r = Rate::new(24, 1);
        assert_eq!(cut_frame(&w, 200, r), Some(24));
        assert_eq!(cut_frame(&w, 0, r), Some(12));
        for f in [12, 24] {
            assert!(w.iter().any(|w| w.start < r.seconds(f)) && w.iter().any(|w| w.start >= r.seconds(f)));
        }
        assert_eq!(cut_frame(&w[..1], 5, r), None);
    }

    #[test]
    fn two_captions_become_one() {
        let clip = |start, duration, text: &str, words| {
            let mut c = Clip::new(start as u64 + 1, "x".to_string(), Content::Caption { words }, start, duration);
            c.params.insert("text".into(), Param::from(text));
            c
        };
        let (a, b) = (clip(0, 25, "One", vec![word("One", 0., 1.)]), clip(50, 25, "two", vec![word("two", 0.2, 1.)]));
        let j = join(&a, &b, |f| f as f64 / 25.).unwrap();
        assert_eq!((j.start, j.duration, j.params["text"].at(0., 1.).text()), (0, Some(75), "One two".to_string()));
        let Content::Caption { words } = j.content else { panic!() };
        assert!((words[1].start - 2.2).abs() < 1e-9);
    }

    #[test]
    fn reading_speed_counts_letters() {
        assert_eq!(letters_a_second("ab cd", 2.), 2.);
    }
}
