use crate::model::Word;
use crate::value::{ParamMap, Value};

/// How transcript words are grouped into caption lines.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LineRules {
    pub max_chars: usize,
    pub max_words: usize,
    pub max_seconds: f64,
    pub min_seconds: f64,
    /// A pause this long starts a new line.
    pub gap: f64,
}

impl Default for LineRules {
    fn default() -> Self {
        LineRules { max_chars: 42, max_words: 12, max_seconds: 5.0, min_seconds: 0.7, gap: 0.6 }
    }
}

impl LineRules {
    /// A few large words at a time, for vertical video.
    pub fn social() -> Self {
        LineRules { max_chars: 18, max_words: 3, max_seconds: 1.6, min_seconds: 0.25, gap: 0.35 }
    }
}

/// Text settings that go with the rules: calm subtitles, or large words with the spoken one lit.
pub fn style(social: bool) -> ParamMap {
    let pairs: &[(&str, Value)] = if social {
        &[
            ("size", 92.0.into()), ("weight", 800.0.into()), ("case", "upper".into()), ("highlight", "word".into()), ("highlight_color", "#ffd60a".into()),
            ("stroke", 10.0.into()), ("stroke_color", "#000000".into()), ("shadow_blur", 24.0.into()), ("shadow_color", "#00000090".into()), ("place", [0.5, 0.7].into()),
        ]
    } else {
        &[("size", 50.0.into()), ("weight", 500.0.into()), ("shadow_blur", 10.0.into()), ("shadow_color", "#000000d0".into()), ("place", [0.5, 0.88].into())]
    };
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone().into())).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub start: f64,
    pub end: f64,
    /// Times are absolute, like the input.
    pub words: Vec<Word>,
}

impl Line {
    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.text.trim()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
    }
}

/// Whether a sentence ends with this word.
fn ends(w: &Word) -> bool {
    w.text.trim_end().ends_with(['.', '!', '?', '…', '。', '！', '？', '؟', '۔', '।', '॥'])
}

/// Breaks at pauses, speaker changes, sentence ends and length limits.
pub fn lines(words: &[Word], rules: &LineRules) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    let mut cur: Vec<Word> = vec![];
    let mut chars = 0;
    let flush = |cur: &mut Vec<Word>, out: &mut Vec<Line>| {
        if let (Some(a), Some(b)) = (cur.first(), cur.last()) {
            out.push(Line { start: a.start, end: b.end, words: std::mem::take(cur) });
        }
    };
    for w in words {
        let len = w.text.trim().chars().count();
        if len == 0 {
            continue;
        }
        if let (Some(first), Some(last)) = (cur.first(), cur.last()) {
            let sentence = ends(last);
            if w.start - last.end >= rules.gap
                || w.speaker != last.speaker
                || chars + 1 + len > rules.max_chars
                || cur.len() >= rules.max_words
                || w.end - first.start > rules.max_seconds
                || sentence && (chars * 3 >= rules.max_chars || rules.max_words <= 6)
            {
                flush(&mut cur, &mut out);
                chars = 0;
            }
        }
        chars += len + usize::from(!cur.is_empty());
        cur.push(w.clone());
    }
    flush(&mut cur, &mut out);
    // A word alone at the end of a sentence takes one from the line before it: 3 and 2 and 2, not 3 and 3 and 1.
    if (3..=6).contains(&rules.max_words) {
        for i in 1..out.len() {
            let (a, b) = out.split_at_mut(i);
            let (before, last) = (&mut a[i - 1], &mut b[0]);
            let [only] = &last.words[..] else { continue };
            let Some(moved) = before.words.last().filter(|_| before.words.len() >= 3) else { continue };
            let one_breath = only.start - moved.end < rules.gap && only.speaker == moved.speaker && !ends(moved);
            if one_breath && moved.text.trim().chars().count() + 1 + only.text.trim().chars().count() <= rules.max_chars {
                let moved = before.words.pop().unwrap();
                before.end = before.words.last().unwrap().end;
                last.start = moved.start;
                last.words.insert(0, moved);
            }
        }
    }
    for i in 0..out.len() {
        let limit = out.get(i + 1).map_or(f64::INFINITY, |n| n.start);
        let want = (out[i].start + rules.min_seconds).max(out[i].end);
        out[i].end = want.min(limit).max(out[i].end.min(limit));
        if limit - out[i].end < 0.12 {
            out[i].end = limit;
        }
    }
    out
}

/// Spreads words over a length of time, by the number of letters.
pub fn fit_words(text: &str, seconds: f64) -> Vec<Word> {
    let list: Vec<&str> = text.split_whitespace().collect();
    let total: usize = list.iter().map(|w| w.chars().count() + 1).sum();
    let mut t = 0.0;
    list.iter()
        .map(|w| {
            let d = seconds * (w.chars().count() + 1) as f64 / total.max(1) as f64;
            let word = Word { text: w.to_string(), start: t, end: t + d, confidence: 1.0, speaker: String::new() };
            t += d;
            word
        })
        .collect()
}

/// New text on old timing. Words that did not change keep their times.
pub fn refit(old: &[Word], text: &str, seconds: f64) -> Vec<Word> {
    let new: Vec<&str> = text.split_whitespace().collect();
    if old.len() == new.len() {
        return old.iter().zip(new).map(|(o, n)| Word { text: n.into(), ..o.clone() }).collect();
    }
    let (Some(a), Some(b)) = (old.first(), old.last()) else { return fit_words(text, seconds) };
    let start = a.start;
    let mut words = fit_words(text, (b.end - start).max(0.05));
    for w in &mut words {
        w.start += start;
        w.end += start;
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str, a: f64, b: f64) -> Word {
        Word { text: t.into(), start: a, end: b, confidence: 1.0, speaker: String::new() }
    }

    #[test]
    fn a_sentence_ends_in_every_script() {
        for t in ["है।", "ہے۔", "です。", "吗？", "نعم؟", "Well…"] {
            assert!(ends(&w(t, 0.0, 1.0)), "{t}");
        }
        assert!(!ends(&w("word,", 0.0, 1.0)));
    }

    #[test]
    fn breaks_at_pauses_and_length() {
        let words = [w("Hello", 0.0, 0.4), w("there.", 0.45, 0.9), w("After", 2.0, 2.3), w("a", 2.3, 2.4), w("pause", 2.4, 2.9)];
        let l = lines(&words, &LineRules::default());
        assert_eq!(l.iter().map(|l| l.text()).collect::<Vec<_>>(), ["Hello there.", "After a pause"]);
        let s = lines(&words, &LineRules { max_words: 1, ..Default::default() });
        assert_eq!(s.len(), 5);
        assert!(s.windows(2).all(|p| p[0].end <= p[1].start + 1e-9));
    }

    #[test]
    fn short_lines_follow_sentences_and_leave_no_word_alone() {
        let say = |text: &str| text.split(' ').enumerate().map(|(i, t)| w(t, i as f64 * 0.3, i as f64 * 0.3 + 0.25)).collect::<Vec<_>>();
        let got = |text: &str| lines(&say(text), &LineRules::social()).iter().map(|l| l.text()).collect::<Vec<_>>();
        assert_eq!(got("Light is also fast. In one second"), ["Light is", "also fast.", "In one second"]);
        assert_eq!(got("it goes round and round for you."), ["it goes round", "and round", "for you."]);
        assert_eq!(got("Yes. We did"), ["Yes.", "We did"]);
    }

    #[test]
    fn refit_keeps_timing() {
        let old = [w("teh", 0.1, 0.3), w("cat", 0.3, 0.9)];
        let same = refit(&old, "the cat", 1.0);
        assert_eq!((same[0].text.as_str(), same[0].start), ("the", 0.1));
        let more = refit(&old, "the big cat", 1.0);
        assert_eq!(more.len(), 3);
        assert!((more[2].end - 0.9).abs() < 1e-9);
    }
}
