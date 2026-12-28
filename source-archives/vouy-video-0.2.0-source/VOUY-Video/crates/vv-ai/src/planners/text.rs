//! Words: comparing, matching meaning by small groups, and finding sentences.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// Lower case letters and digits only.
pub(crate) fn norm(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub(crate) fn words_of(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '’')).map(norm).filter(|w| !w.is_empty()).collect()
}

/// Cuts common endings so that "mountains" and "mountain" match.
pub(crate) fn stem(word: &str) -> String {
    let w = word;
    let n = w.chars().count();
    for (end, put, min) in [("ies", "y", 5), ("sses", "ss", 6), ("ches", "ch", 6), ("shes", "sh", 6), ("ing", "", 6), ("ers", "er", 6), ("ed", "", 5), ("ly", "", 6)] {
        if n >= min && w.ends_with(end) {
            let mut s = format!("{}{put}", &w[..w.len() - end.len()]);
            let c: Vec<char> = s.chars().rev().take(2).collect();
            if put.is_empty() && c.len() == 2 && c[0] == c[1] && !matches!(c[0], 'l' | 's' | 'e') {
                s.pop();
            }
            return s;
        }
    }
    if n >= 4 && w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") { w[..w.len() - 1].into() } else { w.into() }
}

static STOP: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    "a an the and or but so if then than that this these those there here it its i me my mine we us our you your he him his she her they them their who whom which what when where why how \
     is am are was were be been being do does did done have has had having will would shall should can could may might must not no nor yes of in on at to from by for with without into onto over under \
     about as up down out off again more most some any all each every both few other such only own same too very just also now ever never really like get got go goes going went come came make made \
     take took one two three thing things way lot because while during before after between through back dont cant wont im ive youre thats theres didnt doesnt isnt wasnt lets let well okay ok oh yeah um uh"
        .split_whitespace()
        .collect()
});

pub(crate) fn is_stop(word: &str) -> bool {
    STOP.contains(word) || word.chars().count() < 3 && word.is_ascii()
}

/// Words that often mean the same picture.
const GROUPS: &[&str] = &[
    "sea ocean beach coast shore water wave waves surf island harbour harbor boat ship sail bay lagoon",
    "mountain hill peak summit cliff valley alps ridge canyon climb",
    "city street urban building town downtown skyline skyscraper architecture road avenue bridge",
    "car drive driving vehicle traffic truck bus motorway highway motorbike bike bicycle",
    "person people man woman portrait face human crowd guy girl boy someone talking interview speaker",
    "night dark evening midnight moon star stars neon",
    "sun sunset sunrise golden dawn dusk sunlight sunny morning",
    "tree forest wood woods nature green jungle park garden plant leaf leaves flower grass field meadow",
    "snow ice winter cold frost ski glacier",
    "food kitchen cook cooking meal eat eating restaurant chef coffee drink recipe bread plate",
    "computer laptop screen office work desk keyboard typing code software phone app technology monitor",
    "child kid kids children baby family mother father parent son daughter",
    "animal dog cat bird horse fish wildlife pet rabbit cow sheep",
    "sky cloud clouds aerial drone above flying plane airplane fly airport",
    "rain storm thunder wet fog mist",
    "music guitar concert piano song band stage dance dancing singer drums microphone",
    "sport run running ball football soccer basketball game gym fitness training swim swimming race athlete",
    "river lake stream waterfall pond water",
    "money business meeting team company customer market shop store sale",
    "school class classroom student teacher learn study book library",
    "factory machine worker industry engineer tool workshop build building construction",
    "love wedding couple kiss heart together",
    "fire flame smoke burn explosion",
    "science lab laboratory research doctor hospital medicine health",
    "history old ancient castle church temple ruin monument museum",
    "desert sand dune dry heat",
    "space planet earth rocket galaxy satellite",
    "hand hands finger holding",
    "travel trip journey adventure explore tourist train station",
    "hike hiking hiker trail climb path dune",
];

static GROUP_OF: LazyLock<HashMap<String, Vec<u8>>> = LazyLock::new(|| {
    let mut m: HashMap<String, Vec<u8>> = HashMap::new();
    for (i, g) in GROUPS.iter().enumerate() {
        for w in g.split_whitespace() {
            m.entry(stem(w)).or_default().push(i as u8);
        }
    }
    m
});

/// Groups of a stem.
pub(crate) fn group_of(stem: &str) -> &'static [u8] {
    GROUP_OF.get(stem).map_or(&[], |v| v)
}

/// 1 for the same word, 0.55 for related words, 0 otherwise. Give it stems.
pub(crate) fn related(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    if group_of(a).iter().any(|g| group_of(b).contains(g)) { 0.55 } else { 0.0 }
}

/// Edits needed to turn one text into the other. Swapped neighbours count as one.
pub(crate) fn distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let (n, m) = (a.len(), b.len());
    let mut two = vec![0; m + 1];
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut cur = vec![0; m + 1];
    for i in 1..=n {
        cur[0] = i;
        for j in 1..=m {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cur[j] = cur[j].min(two[j - 2] + 1);
            }
        }
        std::mem::swap(&mut two, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[m]
}

pub(crate) fn letters_apart(a: &str, b: &str) -> usize {
    distance(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>())
}

/// 1 for the same words in the same order, 0 for nothing in common.
pub(crate) fn similarity(a: &[String], b: &[String]) -> f64 {
    let n = a.len().max(b.len());
    if n == 0 { 0.0 } else { 1.0 - distance(a, b) as f64 / n as f64 }
}

pub(crate) fn ends_sentence(text: &str) -> bool {
    text.trim_end_matches(['"', '\'', '”', '’', ')', ' ', '」', '』', '）', '»']).ends_with(['.', '!', '?', '…', '。', '！', '？', '؟', '۔', '।', '॥'])
}

/// Splits words into sentences by punctuation, long pauses and speaker changes. Items are start, end, text and speaker.
pub(crate) fn sentences(words: &[(f64, f64, &str, &str)], pause: f64) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let mut from = 0;
    for i in 0..words.len() {
        let stop = match words.get(i + 1) {
            None => true,
            Some(n) => ends_sentence(words[i].2) || n.0 - words[i].1 >= pause || n.3 != words[i].3,
        };
        if stop {
            out.push(from..i + 1);
            from = i + 1;
        }
    }
    out
}

/// First letter in upper case.
pub(crate) fn capital(text: &str) -> String {
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// At most `max` letters, cut at a word.
pub(crate) fn shorten(text: &str, max: usize) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= max {
        return t;
    }
    let mut out = String::new();
    for w in t.split(' ') {
        if out.chars().count() + w.chars().count() + 2 > max {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    if out.is_empty() {
        out = t.chars().take(max.saturating_sub(1)).collect();
    }
    out.trim_end_matches([',', ';', ':', '.']).to_string() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_and_meaning() {
        assert_eq!(["mountains", "running", "stories", "glass", "beaches"].map(stem), ["mountain", "run", "story", "glass", "beach"]);
        assert!(related("beach", "ocean") > 0.3);
        assert_eq!(related("profit", "dog"), 0.0);
    }

    #[test]
    fn distances() {
        assert_eq!((letters_apart("teh", "the"), letters_apart("transiton", "transition"), letters_apart("", "ab")), (1, 1, 2));
        let v = |t: &str| words_of(t);
        assert!(similarity(&v("we started the company in march"), &v("we started this company in march")) > 0.8);
    }

    #[test]
    fn shortens_at_words() {
        assert_eq!(shorten("The quick brown fox jumps", 12), "The quick…");
        assert_eq!(shorten("Short", 12), "Short");
    }
}
