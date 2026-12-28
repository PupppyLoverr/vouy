//! Names and words that a project spells its own way. What the model wrote is only changed when it sounds almost the same.

use serde::Serialize;
use vv_core::Word;

/// A name that was put right.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fixed {
    pub was: String,
    pub now: String,
    /// Seconds.
    pub at: f64,
}

/// A small letter without its accent, or a letter that is used in its place. Marks give None.
fn base(c: char) -> Option<char> {
    Some(match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' | 'ð' => 'd',
        'è'..='ë' | 'ē'..='ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ł' | 'ľ' | 'ĺ' | 'ļ' => 'l',
        'ñ' | 'ń' | 'ň' | 'ņ' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' | 'ß' => 's',
        'ť' | 'ţ' | 'ț' | 'þ' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        // Arabic letters that are often written for each other, and the ones Persian and Urdu have of their own.
        'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
        'ى' | 'ی' | 'ئ' => 'ي',
        'ؤ' => 'و',
        'ة' | 'ہ' | 'ھ' | 'ۃ' => 'ه',
        'ک' => 'ك',
        'ё' => 'е',
        // Hebrew letters at the end of a word.
        'ך' => 'כ',
        'ם' => 'מ',
        'ן' => 'נ',
        'ף' => 'פ',
        'ץ' => 'צ',
        // Vowel signs of Indian scripts are letters here.
        '\u{900}'..='\u{963}' => c,
        '\u{591}'..='\u{5c7}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{640}' => return None,
        c if c.is_alphanumeric() => c,
        _ => return None,
    })
}

/// Letters that count, small and without accents.
fn letters(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).filter_map(base).collect()
}

/// About how a word sounds: one sign for letters that are said alike.
fn sound(l: &[char]) -> Vec<char> {
    let mut out: Vec<char> = vec![];
    let mut i = 0;
    let next = |i: usize, k: usize| l.get(i + k).copied().unwrap_or(' ');
    while i < l.len() {
        let (said, used): (&str, usize) = match (l[i], next(i, 1), next(i, 2)) {
            ('p', 'h', _) => ("f", 2),
            ('s', 'c', 'h') => ("S", 3),
            ('s' | 'c', 'h', _) => ("S", 2),
            ('t', 'c', 'h') => ("S", 3),
            ('t', 'h', _) => ("t", 2),
            ('c', 'k', _) => ("k", 2),
            ('q', 'u', _) => ("kw", 2),
            ('w', 'r', _) if i == 0 => ("r", 2),
            ('k' | 'g', 'n', _) if i == 0 => ("n", 2),
            ('g', 'h', _) if i > 0 => ("", 2),
            ('g', 'h', _) => ("g", 2),
            ('c', 'e' | 'i' | 'y', _) => ("s", 1),
            ('c' | 'q', ..) => ("k", 1),
            ('x', ..) => ("ks", 1),
            ('z', ..) => ("s", 1),
            ('v', ..) => ("v", 1),
            ('j', ..) => ("j", 1),
            ('e', 'e' | 'a' | 'i' | 'y', _) | ('i', 'e' | 'i', _) => ("i", 2),
            ('o', 'o' | 'u' | 'e', _) => ("u", 2),
            ('a', 'i' | 'y' | 'e', _) => ("e", 2),
            ('a', 'u' | 'w', _) | ('o', 'a' | 'w', _) => ("o", 2),
            ('y', ..) => ("i", 1),
            // A last e after a consonant is not said.
            ('e', ' ', _) if i > 2 && !is_vowel(l[i - 1]) => ("", 1),
            ('h', ..) if i > 0 => ("", 1),
            (c, ..) => {
                if out.last() != Some(&c) {
                    out.push(c);
                }
                i += 1;
                continue;
            }
        };
        for c in said.chars() {
            if out.last() != Some(&c) {
                out.push(c);
            }
        }
        i += used;
    }
    out
}

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'ا' | 'و' | 'ي' | 'а' | 'е' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я')
}

/// What it costs to hear one letter as the other, 0 to 1.
fn between(a: char, b: char) -> f64 {
    const NEAR: [&str; 24] = [
        "bp", "dt", "gk", "fv", "sz", "vw", "mn", "Ss", "Sj", "gj", "bv", "تط", "سصث", "دضت", "ذظز", "كق", "حهخ", "عا", "غق", "бп", "дт", "гк", "вф", "зс",
    ];
    if a == b {
        0.0
    } else if is_vowel(a) && is_vowel(b) || NEAR.iter().any(|n| n.contains(a) && n.contains(b)) {
        0.5
    } else {
        1.0
    }
}

/// The cheapest way from one row of letters to the other. A vowel that is missing costs less than a consonant.
fn apart(a: &[char], b: &[char]) -> f64 {
    let gone = |c: char| if is_vowel(c) { 0.6 } else { 1.0 };
    let mut row: Vec<f64> = std::iter::once(0.0)
        .chain(b.iter().scan(0.0, |s, c| {
            *s += gone(*c);
            Some(*s)
        }))
        .collect();
    for x in a {
        let mut last = row[0];
        row[0] += gone(*x);
        for (j, y) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (last + between(*x, *y)).min(here + gone(*x)).min(row[j] + gone(*y));
            last = here;
        }
    }
    row[b.len()]
}

struct Name<'a> {
    text: &'a str,
    words: usize,
    letters: Vec<char>,
    sound: Vec<char>,
}

/// How alike a piece of text and a name are. 1 is the same letters, 0 is too far apart to be the same word. `room` is how much may
/// differ, 1 for the usual.
fn alike(said: &[char], sound_of: &[char], room: f64, n: &Name) -> f64 {
    if said == n.letters {
        return 1.0;
    }
    let size = n.letters.len().max(said.len()) as f64;
    if size < 4.0 || said.is_empty() || sound_of.is_empty() || n.sound.is_empty() {
        return 0.0;
    }
    // The first sound is heard best of all.
    if between(sound_of[0], n.sound[0]) > 0.5 {
        return 0.0;
    }
    let heard = apart(sound_of, &n.sound) / n.sound.len().max(sound_of.len()) as f64;
    let written = apart(said, &n.letters) / size;
    // The same sound may be spelled in many ways. But an ordinary word can sound like a name.
    let same = room > 0.6;
    // A short word has little to be told by, so it has to fit better.
    let room = room * if size < 5.0 { 0.13 } else if size < 7.0 { 0.18 } else { 0.22 };
    let spelled = if same && heard < 0.01 { 0.4 } else { room * 1.8 };
    if heard <= room && written <= spelled { 1.0 - heard * 0.6 - written * 0.4 } else { 0.0 }
}

/// How many of the names a text holds, spelled right.
pub(super) fn count(text: &str, names: &[String]) -> usize {
    let whole = |n: &str| {
        text.match_indices(n).any(|(i, _)| {
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            edge(text[..i].chars().next_back()) && edge(text[i + n.len()..].chars().next())
        })
    };
    names.iter().map(|n| n.trim()).filter(|n| !n.is_empty() && whole(n)).count()
}

/// True when two texts of the same speech differ in little more than some names.
pub(super) fn near(a: &str, b: &str) -> bool {
    let (a, b) = (letters(a), letters(b));
    apart(&a, &b) <= 0.4 * a.len().max(b.len()) as f64
}

/// Splits a written word into marks before it, the word, and marks or an ending such as "'s" after it.
fn cut(text: &str) -> (&str, &str, &str) {
    let a = text.find(char::is_alphanumeric).unwrap_or(text.len());
    let (before, rest) = text.split_at(a);
    let b = rest.char_indices().rev().find(|(_, c)| c.is_alphanumeric() || base(*c).is_none() && !c.is_ascii_punctuation() && c.is_alphabetic()).map_or(0, |(i, c)| i + c.len_utf8());
    let (word, after) = rest.split_at(b);
    match word.char_indices().rev().find(|(_, c)| matches!(c, '\'' | '’')) {
        Some((i, _)) if word[i..].chars().count() <= 4 && word[..i].chars().count() > 2 => (before, &word[..i], &rest[i..]),
        _ => (before, word, after),
    }
}

/// Puts the names right that were almost heard. Words must be in order of time.
pub(super) fn correct(words: &mut Vec<Word>, names: &[String]) -> Vec<Fixed> {
    let list: Vec<Name> = names
        .iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty())
        .map(|text| {
            let letters = letters(text);
            Name { text, words: text.split_whitespace().count(), sound: sound(&letters), letters }
        })
        .filter(|n| !n.letters.is_empty())
        .collect();
    let mut fixed = vec![];
    if list.is_empty() {
        return fixed;
    }
    let most = list.iter().map(|n| n.words + 1).max().unwrap_or(1);
    let mut i = 0;
    while i < words.len() {
        let mut best: Option<(f64, usize, usize)> = None;
        for span in 1..=most.min(words.len() - i) {
            let part = &words[i..i + span];
            // A name does not run over a pause or the end of a sentence.
            if part.windows(2).any(|w| w[1].start - w[0].end > 0.4 || w[0].text.ends_with(['.', '!', '?', '…', '。', '！', '？', '؟', '۔', '।', '॥', ',', ':', ';', '،', '、', '，', '；'])) {
                break;
            }
            let said: Vec<char> = part.iter().enumerate().flat_map(|(k, w)| letters(if k + 1 == span { cut(&w.text).1 } else { &w.text })).collect();
            let heard = sound(&said);
            for (k, n) in list.iter().enumerate() {
                if span > n.words + 1 || span + 1 < n.words {
                    continue;
                }
                let fit = alike(&said, &heard, room(part, n), n);
                // Fewer words win when both fit as well.
                if fit > 0.0 && best.is_none_or(|b| fit > b.0 + 1e-9) {
                    best = Some((fit, span, k));
                }
            }
        }
        let Some((_, span, k)) = best else {
            i += 1;
            continue;
        };
        let (before, after) = (cut(&words[i].text).0.to_owned(), cut(&words[i + span - 1].text).2.to_owned());
        let was = words[i..i + span].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
        let now = format!("{before}{}{after}", list[k].text);
        let n = list[k].words;
        if was != now && !plain_word(&words[i..i + span], &list[k]) {
            fixed.push(Fixed { was, now: now.clone(), at: words[i].start });
            spell(words, i, span, &now, n);
            i += n;
        } else {
            i += span;
        }
    }
    fixed
}

/// How far apart a piece of text and a name may be. Little where the model was sure of what it wrote, wrote an ordinary word in small
/// letters, or where a word would be cut in two or joined to another.
fn room(part: &[Word], n: &Name) -> f64 {
    let cased = n.text.chars().any(char::is_uppercase);
    let small = cased && part.iter().all(|w| cut(&w.text).1.chars().next().is_some_and(char::is_lowercase));
    let sure = part.iter().map(|w| w.confidence).fold(1.0, f32::min);
    let doubt = if sure > 0.9 {
        0.5
    } else if sure > 0.7 {
        0.8
    } else {
        1.0
    };
    doubt * if small { 0.7 } else { 1.0 } * if part.len() == n.words { 1.0 } else { 0.7 }
}

/// True for the same letters in small ones, where the name is also an ordinary word: "will" and "Will".
fn plain_word(part: &[Word], n: &Name) -> bool {
    let [w] = part else { return false };
    let word = cut(&w.text).1;
    let mut rest = n.text.chars();
    rest.next().is_some_and(char::is_uppercase) && rest.all(|c| !c.is_uppercase()) && word == n.text.to_lowercase()
}

/// Writes `text` in place of `span` words, as `n` words that share their time.
fn spell(words: &mut Vec<Word>, i: usize, span: usize, text: &str, n: usize) {
    let old: Vec<Word> = words[i..i + span].to_vec();
    let (start, end) = (old[0].start, old[span - 1].end);
    let sure = old.iter().map(|w| w.confidence).sum::<f32>() / span as f32;
    let all = text.chars().count().max(1) as f64;
    let mut done = 0.0;
    let new: Vec<Word> = text
        .split_whitespace()
        .enumerate()
        .map(|(k, t)| {
            let share = |c: f64| start + (end - start) * (c / all).min(1.0);
            let (a, b) = if n == span { (old[k].start, old[k].end) } else { (share(done), share(done + t.chars().count() as f64)) };
            done += t.chars().count() as f64 + 1.0;
            Word { text: t.into(), start: a, end: if k + 1 == n { end } else { b }, confidence: sure, speaker: old[0].speaker.clone() }
        })
        .collect();
    words.splice(i..i + span, new);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str, confidence: f32) -> Vec<Word> {
        text.split(' ').enumerate().map(|(i, t)| Word { text: t.into(), start: i as f64 * 0.4, end: i as f64 * 0.4 + 0.35, confidence, speaker: String::new() }).collect()
    }

    fn after(text: &str, names: &[&str], confidence: f32) -> String {
        let mut w = words(text, confidence);
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        correct(&mut w, &names);
        assert!(w.windows(2).all(|w| w[0].end <= w[1].start + 1e-9) && w.iter().all(|w| w.start <= w.end));
        w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn puts_names_right() {
        let names = ["Vouy", "Kamala Krishnan", "Woozlit", "Siobhan", "Rosalind Okafor"];
        assert_eq!(after("Welcome to Vui, the editor.", &names, 0.6), "Welcome to Vouy, the editor.");
        assert_eq!(after("I asked Camala Krischnan about it.", &names, 0.7), "I asked Kamala Krishnan about it.");
        assert_eq!(after("Made with Wooz lit.", &names, 0.7), "Made with Woozlit.");
        assert_eq!(after("That is Vooy's idea", &names, 0.9), "That is Vouy's idea");
    }

    #[test]
    fn leaves_other_words_alone() {
        let names = ["Vouy", "Will", "Marta", "Lisbon", "Anna Stein", "Kiel"];
        for t in ["You will find the way.", "A vow is a promise.", "The market in London", "Annie and Einstein", "We keel over", "Martin sees a cat", "Void and vote"] {
            assert_eq!(after(t, &names, 0.95), t);
        }
    }

    #[test]
    fn knows_other_scripts() {
        assert_eq!(after("قالت فاطمه إن", &["فاطمة"], 0.6), "قالت فاطمة إن");
        assert_eq!(after("Она живёт в Каменагорске.", &["Каменогорске"], 0.6), "Она живёт в Каменогорске.");
        assert_eq!(after("قال الرجل", &["جمال"], 0.6), "قال الرجل");
    }

    #[test]
    fn counts_names() {
        let names = ["Ana Lima", "Ring", "", "Kiel"].map(String::from);
        assert_eq!(count("Ringo met Ana Lima, in Kiel.", &names), 2);
        assert_eq!(count("ana lima", &names), 0);
    }

    #[test]
    fn tells_another_text() {
        assert!(near("he said johndrow will speak in the morning", "He said Johndroe will speak, in the morning."));
        assert!(near("ملائب بولو في لسكنيطالس", "ملاعب بولو في لاس كانيتاس"));
        assert!(!near("لا أعلم إن كنت تدرك الأمر أم لا", "Toref, Albeira, Manta, Muna"));
        assert!(!near("he said it will rain", "he said it will rain, Rosalind Okafor, Siobhan, Kiel, Manta"));
    }

    #[test]
    fn keeps_marks_and_endings() {
        assert_eq!(cut("(Vouy's),"), ("(", "Vouy", "'s),"));
        assert_eq!(cut("Ankara'da"), ("", "Ankara", "'da"));
        assert_eq!(cut("..."), ("...", "", ""));
    }
}
