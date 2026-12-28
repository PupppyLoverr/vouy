//! How English is said: a word list from CMUdict, rules for other words, and the phonetic letters the voices were trained on.

use super::text::Part;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

/// CMUdict's phones, one character each from '#' in the data files.
const PHONES: [&str; 69] = [
    "AA0", "AA1", "AA2", "AE0", "AE1", "AE2", "AH0", "AH1", "AH2", "AO0", "AO1", "AO2", "AW0", "AW1", "AW2", "AY0", "AY1", "AY2", "B", "CH", "D", "DH", "EH0",
    "EH1", "EH2", "ER0", "ER1", "ER2", "EY0", "EY1", "EY2", "F", "G", "HH", "IH0", "IH1", "IH2", "IY0", "IY1", "IY2", "JH", "K", "L", "M", "N", "NG", "OW0",
    "OW1", "OW2", "OY0", "OY1", "OY2", "P", "R", "S", "SH", "T", "TH", "UH0", "UH1", "UH2", "UW0", "UW1", "UW2", "V", "W", "Y", "Z", "ZH",
];

type Phones = Vec<&'static str>;

struct Book {
    words: HashMap<Box<str>, Box<[u8]>>,
    /// Phones of a letter between its neighbours.
    rules: HashMap<Box<str>, Box<[u8]>>,
}

fn unpack(data: &[u8]) -> String {
    let mut t = String::new();
    bzip2::read::BzDecoder::new(data).read_to_string(&mut t).expect("a built-in word list is damaged");
    t
}

fn book() -> &'static Book {
    static BOOK: OnceLock<Book> = OnceLock::new();
    BOOK.get_or_init(|| {
        let mut words = HashMap::with_capacity(130_000);
        let mut last = String::new();
        for line in unpack(include_bytes!("../../assets/words.bz2")).lines() {
            let (w, p) = line.split_once(' ').unwrap_or((line, ""));
            let Some(same) = w.bytes().next() else { continue };
            last.truncate((same - b'A') as usize);
            last.push_str(&w[1..]);
            words.insert(last.as_str().into(), p.as_bytes().into());
        }
        let rules = unpack(include_bytes!("../../assets/letters.bz2"))
            .lines()
            .filter_map(|l| l.split_once(' '))
            .map(|(c, p)| (c.into(), p.as_bytes().into()))
            .collect();
        Book { words, rules }
    })
}

fn phones(code: &[u8]) -> Phones {
    code.iter().filter_map(|c| PHONES.get((c - b'#') as usize).copied()).collect()
}

fn is_vowel(p: &str) -> bool {
    p.ends_with(['0', '1', '2'])
}

fn known(w: &str) -> Option<Phones> {
    let mut p = book().words.get(w).map(|p| phones(p))?;
    // Some entries have two main accents, as in "engineer". Speakers put the weight on the last one.
    let last = p.iter().rposition(|x| x.ends_with('1'));
    if let Some(tail) = last.map(|l| p.split_off(l)) {
        p = soften(p);
        p.extend(tail);
    }
    Some(p)
}

/// The ending "s" after a word.
fn plural(mut p: Phones) -> Phones {
    match p.last().copied().unwrap_or("") {
        "S" | "Z" | "SH" | "ZH" | "CH" | "JH" => p.extend(["IH0", "Z"]),
        "P" | "T" | "K" | "F" | "TH" => p.push("S"),
        _ => p.push("Z"),
    }
    p
}

fn past(mut p: Phones) -> Phones {
    match p.last().copied().unwrap_or("") {
        "T" | "D" => p.extend(["IH0", "D"]),
        "P" | "K" | "F" | "TH" | "S" | "SH" | "CH" => p.push("T"),
        _ => p.push("D"),
    }
    p
}

/// A word without its ending, also with a dropped "e", a doubled letter or a changed "y".
fn stem(w: &str) -> Option<Phones> {
    if w.len() < 3 {
        return None;
    }
    if let Some(p) = known(w) {
        return Some(p);
    }
    if let Some(p) = known(&format!("{w}e")) {
        return Some(p);
    }
    let b = w.as_bytes();
    if b[b.len() - 1] == b[b.len() - 2]
        && w.is_char_boundary(w.len() - 1)
        && let Some(p) = known(&w[..w.len() - 1])
    {
        return Some(p);
    }
    w.strip_suffix('i').and_then(|s| known(&format!("{s}y")))
}

fn soften(p: Phones) -> Phones {
    p.into_iter()
        .map(|p| match p {
            "AA1" => "AA2",
            "AE1" => "AE2",
            "AH1" => "AH2",
            "AO1" => "AO2",
            "AW1" => "AW2",
            "AY1" => "AY2",
            "EH1" => "EH2",
            "ER1" => "ER2",
            "EY1" => "EY2",
            "IH1" => "IH2",
            "IY1" => "IY2",
            "OW1" => "OW2",
            "OY1" => "OY2",
            "UH1" => "UH2",
            "UW1" => "UW2",
            p => p,
        })
        .collect()
}

/// Phones of a word in lower case.
pub(super) fn say(word: &str) -> Phones {
    let w = word.trim_matches('\'');
    if let Some(p) = known(w) {
        return p;
    }
    if let Some(s) = w.strip_suffix("'s") {
        return plural(say(s));
    }
    let plain: String = w.chars().filter(|c| *c != '\'').flat_map(fold).collect();
    if plain != w
        && let Some(p) = known(&plain)
    {
        return p;
    }
    let w = plain.as_str();
    if let Some(p) = w.strip_suffix('s').filter(|s| !s.ends_with('s')).and_then(known) {
        return plural(p);
    }
    if let Some(p) = w.strip_suffix("es").and_then(stem) {
        return plural(p);
    }
    if let Some(p) = w.strip_suffix("ed").and_then(stem) {
        return past(p);
    }
    type End = (&'static str, &'static [&'static str]);
    const ENDS: [End; 12] = [
        ("ing", &["IH0", "NG"]),
        ("ings", &["IH0", "NG", "Z"]),
        ("er", &["ER0"]),
        ("ers", &["ER0", "Z"]),
        ("est", &["AH0", "S", "T"]),
        ("ly", &["L", "IY0"]),
        ("ness", &["N", "AH0", "S"]),
        ("less", &["L", "AH0", "S"]),
        ("ful", &["F", "AH0", "L"]),
        ("ment", &["M", "AH0", "N", "T"]),
        ("able", &["AH0", "B", "AH0", "L"]),
        ("y", &["IY0"]),
    ];
    for (e, p) in ENDS {
        if let Some(mut s) = w.strip_suffix(e).filter(|s| s.len() > 2).and_then(stem) {
            s.extend(p);
            return s;
        }
    }
    const STARTS: [End; 9] = [
        ("un", &["AH2", "N"]),
        ("re", &["R", "IY2"]),
        ("non", &["N", "AA2", "N"]),
        ("pre", &["P", "R", "IY2"]),
        ("over", &["OW2", "V", "ER0"]),
        ("under", &["AH2", "N", "D", "ER0"]),
        ("mis", &["M", "IH2", "S"]),
        ("multi", &["M", "AH2", "L", "T", "IY0"]),
        ("super", &["S", "UW2", "P", "ER0"]),
    ];
    for (e, p) in STARTS {
        if let Some(s) = w.strip_prefix(e).filter(|s| s.len() > 2).and_then(known) {
            return p.iter().copied().chain(s).collect();
        }
    }
    // Two known words in one, such as "keyframe".
    for i in (3..w.len().saturating_sub(2)).rev() {
        if w.is_char_boundary(i)
            && let (Some(mut a), Some(b)) = (known(&w[..i]), known(&w[i..]).or_else(|| w[i..].strip_suffix('s').and_then(known).map(plural)))
        {
            a.extend(soften(b));
            return a;
        }
    }
    guess(w)
}

/// Letters of other alphabets to plain ones.
fn fold(c: char) -> impl Iterator<Item = char> {
    let t = match c {
        'à'..='å' => "a",
        'æ' => "ae",
        'ç' => "s",
        'è'..='ë' => "e",
        'ì'..='ï' => "i",
        'ñ' => "n",
        'ò'..='ö' | 'ø' => "o",
        'œ' => "oe",
        'ù'..='ü' => "u",
        'ý' | 'ÿ' => "y",
        'ß' => "ss",
        c if c.is_ascii_lowercase() => return c.to_string().into_bytes().into_iter().map(char::from).collect::<Vec<_>>().into_iter(),
        _ => "",
    };
    t.chars().collect::<Vec<_>>().into_iter()
}

/// Phones from spelling alone.
fn guess(w: &str) -> Phones {
    const SHAPES: [(usize, usize); 9] = [(4, 4), (3, 4), (3, 3), (2, 3), (2, 2), (1, 2), (1, 1), (0, 1), (0, 0)];
    let padded = format!("#####{w}#####");
    let mut out: Phones = vec![];
    for i in 5..5 + w.len() {
        if let Some(p) = SHAPES.iter().find_map(|(a, b)| book().rules.get(&padded[i - a..=i + b])) {
            out.extend(phones(p));
        }
    }
    // Exactly one syllable is the strongest.
    let strong: Vec<usize> = (0..out.len()).filter(|i| out[*i].ends_with('1')).collect();
    match strong.len() {
        1 => {}
        0 => {
            if let Some(i) = out.iter().position(|p| p.ends_with('2')).or_else(|| out.iter().position(|p| is_vowel(p))) {
                out[i] = strengthen(out[i]);
            }
        }
        _ => {
            for i in &strong[1..] {
                out[*i] = soften(vec![out[*i]])[0];
            }
        }
    }
    out
}

fn strengthen(p: &'static str) -> &'static str {
    PHONES.iter().find(|q| q.ends_with('1') && q[..2] == p[..2]).copied().unwrap_or(p)
}

const LETTERS: [&str; 26] = [
    "ˈeɪ",
    "bˈiː",
    "sˈiː",
    "dˈiː",
    "ˈiː",
    "ˈɛf",
    "dʒˈiː",
    "ˈeɪtʃ",
    "ˈaɪ",
    "dʒˈeɪ",
    "kˈeɪ",
    "ˈɛl",
    "ˈɛm",
    "ˈɛn",
    "ˈoʊ",
    "pˈiː",
    "kjˈuː",
    "ˈɑːɹ",
    "ˈɛs",
    "tˈiː",
    "jˈuː",
    "vˈiː",
    "dˈʌbəljˌuː",
    "ˈɛks",
    "wˈaɪ",
    "zˈiː",
];

/// Small words as they are said inside a sentence, for American and British voices.
const SMALL: &[(&str, &str, &str)] = &[
    ("a", "ɐ", "ɐ"),
    ("an", "ɐn", "ɐn"),
    ("the", "ðə", "ðə"),
    ("and", "ænd", "and"),
    ("or", "ɔːɹ", "ɔː"),
    ("of", "ʌv", "ɒv"),
    ("to", "tə", "tə"),
    ("in", "ɪn", "ɪn"),
    ("on", "ɔn", "ɒn"),
    ("at", "æt", "at"),
    ("as", "æz", "az"),
    ("by", "baɪ", "baɪ"),
    ("for", "fɔːɹ", "fɔː"),
    ("from", "fɹʌm", "fɹɒm"),
    ("with", "wɪð", "wɪð"),
    ("is", "ɪz", "ɪz"),
    ("are", "ɑːɹ", "ɑː"),
    ("was", "wʌz", "wɒz"),
    ("were", "wɜː", "wɜː"),
    ("be", "biː", "biː"),
    ("been", "bˌɪn", "bˌiːn"),
    ("am", "æm", "am"),
    ("has", "hɐz", "hɐz"),
    ("have", "hæv", "hav"),
    ("had", "hæd", "had"),
    ("do", "duː", "duː"),
    ("does", "dʌz", "dʌz"),
    ("can", "kæn", "kan"),
    ("could", "kʊd", "kʊd"),
    ("will", "wɪl", "wɪl"),
    ("would", "wʊd", "wʊd"),
    ("should", "ʃˌʊd", "ʃˌʊd"),
    ("may", "mˈeɪ", "mˈeɪ"),
    ("i", "aɪ", "aɪ"),
    ("you", "juː", "juː"),
    ("he", "hiː", "hiː"),
    ("she", "ʃiː", "ʃiː"),
    ("it", "ɪt", "ɪt"),
    ("we", "wiː", "wiː"),
    ("they", "ðeɪ", "ðeɪ"),
    ("me", "mˌiː", "mˌiː"),
    ("him", "hˌɪm", "hˌɪm"),
    ("her", "hɜː", "hɜː"),
    ("us", "ˌʌs", "ˌʌs"),
    ("them", "ðˌɛm", "ðˌɛm"),
    ("my", "maɪ", "maɪ"),
    ("your", "jʊɹ", "jɔː"),
    ("his", "hɪz", "hɪz"),
    ("its", "ɪts", "ɪts"),
    ("our", "ˌaʊɚ", "aʊə"),
    ("their", "ðɛɹ", "ðeə"),
    ("this", "ðɪs", "ðɪs"),
    ("that", "ðæt", "ðat"),
    ("these", "ðiːz", "ðiːz"),
    ("those", "ðoʊz", "ðəʊz"),
    ("there", "ðɛɹ", "ðeə"),
    ("if", "ɪf", "ɪf"),
    ("than", "ðɐn", "ðɐn"),
    ("but", "bˌʌt", "bˌʌt"),
    ("so", "sˌoʊ", "sˌəʊ"),
    ("not", "nˌɑːt", "nˌɒt"),
    ("who", "hˌuː", "hˌuː"),
    ("what", "wˌʌt", "wˌɒt"),
    ("when", "wˌɛn", "wˌɛn"),
    ("where", "wˌɛɹ", "wˌeə"),
    ("which", "wˌɪtʃ", "wˌɪtʃ"),
    ("while", "wˌaɪl", "wˌaɪl"),
    ("some", "sˌʌm", "sˌʌm"),
    ("over", "ˌoʊvɚ", "ˌəʊvə"),
    ("into", "ˌɪntʊ", "ˌɪntʊ"),
    ("about", "ɐbˌaʊt", "ɐbˌaʊt"),
    ("before", "bᵻfˌɔːɹ", "bɪfˌɔː"),
    ("because", "bɪkˈʌz", "bɪkˈɒz"),
    ("just", "dʒˈʌst", "dʒˈʌst"),
];

/// Words that are said one way as a thing and another as an act.
const TWICE: &[(&str, &[&str], &[&str])] = &[
    ("record", &["R", "EH1", "K", "ER0", "D"], &["R", "IH0", "K", "AO1", "R", "D"]),
    ("project", &["P", "R", "AA1", "JH", "EH0", "K", "T"], &["P", "R", "AH0", "JH", "EH1", "K", "T"]),
    ("object", &["AA1", "B", "JH", "EH0", "K", "T"], &["AH0", "B", "JH", "EH1", "K", "T"]),
    ("present", &["P", "R", "EH1", "Z", "AH0", "N", "T"], &["P", "R", "IH0", "Z", "EH1", "N", "T"]),
    ("contrast", &["K", "AA1", "N", "T", "R", "AE2", "S", "T"], &["K", "AH0", "N", "T", "R", "AE1", "S", "T"]),
    ("export", &["EH1", "K", "S", "P", "AO0", "R", "T"], &["EH0", "K", "S", "P", "AO1", "R", "T"]),
    ("import", &["IH1", "M", "P", "AO0", "R", "T"], &["IH0", "M", "P", "AO1", "R", "T"]),
    ("use", &["Y", "UW1", "S"], &["Y", "UW1", "Z"]),
    ("close", &["K", "L", "OW1", "S"], &["K", "L", "OW1", "Z"]),
    ("live", &["L", "AY1", "V"], &["L", "IH1", "V"]),
    ("lead", &["L", "IY1", "D"], &["L", "IY1", "D"]),
    ("content", &["K", "AA1", "N", "T", "EH0", "N", "T"], &["K", "AH0", "N", "T", "EH1", "N", "T"]),
    ("minute", &["M", "IH1", "N", "AH0", "T"], &["M", "IH1", "N", "AH0", "T"]),
    ("wind", &["W", "IH1", "N", "D"], &["W", "AY1", "N", "D"]),
    ("read", &["R", "IY1", "D"], &["R", "IY1", "D"]),
    ("animate", &["AE1", "N", "IH0", "M", "EY2", "T"], &["AE1", "N", "IH0", "M", "EY2", "T"]),
    ("perfect", &["P", "ER1", "F", "IH0", "K", "T"], &["P", "ER0", "F", "EH1", "K", "T"]),
    ("separate", &["S", "EH1", "P", "R", "AH0", "T"], &["S", "EH1", "P", "ER0", "EY2", "T"]),
];

/// Which of two ways fits after a word: an act follows "to", "will" and people.
fn acts(before: Option<&str>) -> bool {
    matches!(
        before,
        Some(
            "to" | "will"
                | "would"
                | "can"
                | "could"
                | "should"
                | "must"
                | "may"
                | "might"
                | "i"
                | "you"
                | "we"
                | "they"
                | "don't"
                | "didn't"
                | "please"
                | "not"
                | "and"
                | "let's"
                | "who"
        )
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Accent {
    American,
    British,
}

/// A phrase in phonetic letters, with its stops as written.
pub(super) fn phonetic(parts: &[Part], accent: Accent) -> String {
    let british = accent == Accent::British;
    let words: Vec<&str> = parts.iter().map(|p| if let Part::Word(w) = p { w.as_str() } else { "" }).collect();
    let mut out = String::new();
    // Whether the next word joins the last one without a gap.
    let mut join = false;
    for (i, part) in parts.iter().enumerate() {
        let next = parts.get(i + 1);
        let spoken = match part {
            Part::Stop(c) => {
                out.push(if *c == '\n' { ' ' } else { *c });
                join = false;
                continue;
            }
            Part::Letters(l) => {
                let list: Vec<&str> = l
                    .chars()
                    .filter_map(|c| c.to_ascii_lowercase().is_ascii_lowercase().then(|| LETTERS[(c.to_ascii_lowercase() as u8 - b'a') as usize]))
                    .collect();
                // The last letter carries the stress.
                let n = list.len();
                let mut t: String = list.iter().enumerate().map(|(i, s)| if i + 1 < n { s.replace('ˈ', "ˌ") } else { s.to_string() }).collect();
                if l.ends_with('s')
                    && l.len() > 2
                    && l.len() <= 5
                    && !matches!(l.as_str(), "gps" | "cms" | "dns" | "sms" | "css" | "ios" | "fps" | "rss" | "usps")
                {
                    t = list[..n - 1].concat() + "z";
                }
                if british { t.replace("oʊ", "əʊ").replace("ɑːɹ", "ɑː").replace("zˈiː", "zˈɛd") } else { t }
            }
            Part::Word(w) => {
                let alone = !matches!(next, Some(Part::Word(_) | Part::Letters(_))) && (i == 0 || matches!(parts[i - 1], Part::Stop(_)));
                let last = !matches!(next, Some(Part::Word(_) | Part::Letters(_)));
                let small = SMALL.iter().find(|s| s.0 == w);
                match small {
                    // At the end of a phrase small words get their full sound.
                    Some(s)
                        if !alone
                            && !(last
                                && matches!(
                                    w.as_str(),
                                    "to" | "of"
                                        | "at"
                                        | "for"
                                        | "from"
                                        | "with"
                                        | "are"
                                        | "was"
                                        | "is"
                                        | "do"
                                        | "have"
                                        | "can"
                                        | "could"
                                        | "it"
                                        | "you"
                                        | "there"
                                        | "that"
                                        | "this"
                                        | "on"
                                        | "in"
                                )) =>
                    {
                        if british {
                            s.2.to_owned()
                        } else {
                            s.1.to_owned()
                        }
                    }
                    _ => {
                        let before = i.checked_sub(1).map(|k| words[k]);
                        // Instructions begin with an act: "Export the film."
                        let starts = before.is_none_or(str::is_empty);
                        let p = match TWICE.iter().find(|t| t.0 == w) {
                            Some(t) => {
                                if acts(before) || starts && matches!(w.as_str(), "use" | "close" | "export" | "import" | "record") {
                                    t.2.to_vec()
                                } else {
                                    t.1.to_vec()
                                }
                            }
                            None if w == "read" && matches!(before, Some("have" | "has" | "had" | "was" | "were" | "been")) => vec!["R", "EH1", "D"],
                            None if w == "a" => vec!["EY1"],
                            None if w == "the" => vec!["DH", "AH0"],
                            None => say(w),
                        };
                        if british { british_letters(&p, w) } else { american_letters(&p, w) }
                    }
                }
            }
        };
        if spoken.is_empty() {
            continue;
        }
        let vowel =
            spoken.trim_start_matches(['ˈ', 'ˌ']).starts_with(['ɑ', 'æ', 'a', 'ʌ', 'ə', 'ɐ', 'ɔ', 'ɛ', 'ɜ', 'e', 'ɪ', 'i', 'o', 'ʊ', 'u', 'ɚ', 'ᵻ', 'ɒ']);
        if vowel {
            if i > 0 && words[i - 1] == "the" && out.ends_with("ðə") {
                out.truncate(out.len() - 'ə'.len_utf8());
                out.push('ɪ');
            }
            // A silent "r" is heard before a vowel.
            let links = i > 0 && (words[i - 1].ends_with('r') || words[i - 1].ends_with("re"));
            if links && (out.ends_with('ɚ') || out.ends_with('ː') || out.ends_with('ə')) {
                out.push('ɹ');
            }
        }
        if !out.is_empty() && !join {
            out.push(' ');
        }
        out.push_str(&spoken);
        // "of the" and the like are one sound.
        join = matches!(words[i], "of" | "in" | "from" | "on" | "with" | "for") && matches!(next, Some(Part::Word(w)) if w == "the");
        if join && matches!(words[i], "with" | "for") {
            join = false;
        }
    }
    out.trim().to_owned()
}

/// Whether phone `i` starts a syllable without stress, after a vowel or R.
fn light_after(p: &[&str], i: usize) -> bool {
    i > 0 && (is_vowel(p[i - 1]) || p[i - 1] == "R") && p.get(i + 1).is_some_and(|n| n.ends_with('0'))
}

/// Whether a weak "AH" is written with an "i" or sounds like one, as in "edit", "package" and "policy".
fn thin(p: &[&str], i: usize, word: &str) -> bool {
    let word = word.strip_suffix('s').unwrap_or(word);
    let rest = &p[i + 1..];
    let rest = if rest.len() > 1 && matches!(rest.last(), Some(&"S" | &"Z")) { &rest[..rest.len() - 1] } else { rest };
    match rest {
        ["JH"] | ["JH", "AH0"] => true,
        ["T"] => word.ends_with("it"),
        ["T", "IY0"] => word.ends_with("ity") || word.ends_with("itie"),
        ["S", "IY0"] => word.ends_with("icy") || word.ends_with("icie"),
        ["K", "AH0", "L"] => word.ends_with("ical"),
        ["F", "AH0", "L"] => word.ends_with("iful"),
        _ => false,
    }
}

fn american_letters(p: &[&str], word: &str) -> String {
    let mut out = String::new();
    let vowels = p.iter().filter(|x| is_vowel(x)).count();
    for (i, x) in p.iter().enumerate() {
        let next = p.get(i + 1).copied().unwrap_or("");
        let end = i + 1 == p.len();
        if is_vowel(x) {
            mark(&mut out, x, vowels);
        }
        let weak = x.ends_with('0');
        out.push_str(match &x[..x.len() - is_vowel(x) as usize] {
            "AA" => "ɑː",
            "AE" => "æ",
            "AH" if weak && i == 0 && word.starts_with('a') => "ɐ",
            "AH" if weak && thin(p, i, word) => {
                if next == "T" && !word.ends_with('t') {
                    "ᵻ"
                } else {
                    "ɪ"
                }
            }
            "AH" if weak => "ə",
            "AH" => "ʌ",
            "AO" if next == "R" => "ɔː",
            // American voices say "dog" with the vowel of "father", and "lost" short.
            "AO" if next == "G" => "ɑː",
            "AO" if matches!(next, "S" | "F" | "TH" | "NG") && !word.contains("au") => "ɔ",
            "AO" => "ɔː",
            "AW" => "aʊ",
            "AY" => "aɪ",
            "EH" => "ɛ",
            "ER" if weak => "ɚ",
            "ER" => "ɜː",
            "EY" => "eɪ",
            "IH" if next == "R" => "ɪ",
            "IH" if weak && reduced(p, i, word) => "ᵻ",
            "IH" => "ɪ",
            "IY" if next == "R" => "ɪ",
            "IY" if weak => "i",
            "IY" => "iː",
            "OW" => "oʊ",
            "OY" => "ɔɪ",
            "UH" => "ʊ",
            "UW" if weak && !end => "uː",
            "UW" => "uː",
            "T" if light_after(p, i) && next == "AH0" && p.get(i + 2) == Some(&"N") => "ʔ",
            "T" if light_after(p, i) => "ɾ",
            x => consonant(x),
        });
        // "written" ends in a held n.
        if *x == "AH0" && next == "N" && i > 0 && p[i - 1] == "T" && light_after(p, i - 1) {
            out.pop();
        }
        if *x == "N" && i > 1 && p[i - 1] == "AH0" && p[i - 2] == "T" && light_after(p, i - 2) {
            out.push('\u{329}');
        }
        // "her own" links, "bird" does not.
        if x.starts_with("ER") && is_vowel(next) {
            out.push('ɹ');
        }
    }
    out
}

/// Short "i" in endings and beginnings that hardly sounds.
fn reduced(p: &[&str], i: usize, word: &str) -> bool {
    let last = p[p.len() - 1];
    let ending = i + 2 == p.len() && (last == "Z" && word.ends_with("es") || last == "D" && word.ends_with("ed") || last == "Z" && word.ends_with("'s"));
    let start = i == 1 && ["be", "de", "re"].iter().any(|s| word.starts_with(s)) && p.len() > 3;
    ending || start || i == 0 && word.starts_with('e') && p.len() > 3
}

fn mark(out: &mut String, x: &str, vowels: usize) {
    if x.ends_with('1') {
        out.push('ˈ');
    } else if x.ends_with('2') && vowels > 1 {
        out.push('ˌ');
    }
}

fn consonant(x: &str) -> &'static str {
    match x {
        "B" => "b",
        "CH" => "tʃ",
        "D" => "d",
        "DH" => "ð",
        "F" => "f",
        "G" => "ɡ",
        "HH" => "h",
        "JH" => "dʒ",
        "K" => "k",
        "L" => "l",
        "M" => "m",
        "N" => "n",
        "NG" => "ŋ",
        "P" => "p",
        "R" => "ɹ",
        "S" => "s",
        "SH" => "ʃ",
        "T" => "t",
        "TH" => "θ",
        "V" => "v",
        "W" => "w",
        "Y" => "j",
        "Z" => "z",
        "ZH" => "ʒ",
        _ => "",
    }
}

/// Words with a long "a" in British English.
fn broad(word: &str) -> bool {
    const ROOTS: [&str; 34] = [
        "last", "past", "fast", "cast", "vast", "mast", "ask", "task", "mask", "class", "glass", "grass", "pass", "brass", "after", "craft", "draft", "shaft",
        "staff", "half", "calf", "laugh", "path", "bath", "rather", "answer", "chance", "dance", "france", "advance", "plant", "grant", "example", "sample",
    ];
    ROOTS.iter().any(|r| word.contains(r)) && !word.contains("passen") && !word.contains("plastic") && !word.contains("fantast")
        || word.starts_with("can't")
        || word.starts_with("command")
        || word.starts_with("demand")
}

fn british_letters(p: &[&str], word: &str) -> String {
    let mut out = String::new();
    let vowels = p.iter().filter(|x| is_vowel(x)).count();
    let mut skip = false;
    for (i, x) in p.iter().enumerate() {
        if std::mem::take(&mut skip) {
            continue;
        }
        let next = p.get(i + 1).copied().unwrap_or("");
        let after = p.get(i + 2).copied().unwrap_or("");
        // R is only said before a vowel.
        let silent = next == "R" && !is_vowel(after);
        if is_vowel(x) {
            mark(&mut out, x, vowels);
        }
        let weak = x.ends_with('0');
        let end = i + 1 == p.len();
        out.push_str(match &x[..x.len() - is_vowel(x) as usize] {
            "AA" if next == "R" => "ɑː",
            "AA" if word.contains("al") || word.contains("father") || word.ends_with('a') => "ɑː",
            "AA" => "ɒ",
            "AE" if x.ends_with('1') && broad(word) => "ɑː",
            "AE" => "a",
            "AH" if weak && i == 0 && word.starts_with('a') => "ɐ",
            "AH" if weak && thin(p, i, word) => "ɪ",
            "AH" if weak => "ə",
            "AH" => "ʌ",
            "AO" if next == "R" => "ɔː",
            "AO" if word.contains("au") || word.contains("aw") || word.contains("al") || word.contains("wa") || word.contains("ou") => "ɔː",
            "AO" => "ɒ",
            "AW" => "aʊ",
            "AY" => "aɪ",
            "EH" if next == "R" => "eə",
            "EH" => "ɛ",
            "ER" if weak => "ə",
            "ER" => "ɜː",
            "EY" => "eɪ",
            "IH" | "IY" if next == "R" => "iə",
            "IH" => "ɪ",
            "IY" if weak && end => "i",
            "IY" if weak => "i",
            "IY" => "iː",
            "OW" => "əʊ",
            "OY" => "ɔɪ",
            "UH" if next == "R" => "ʊə",
            "UH" => "ʊ",
            "UW" => "uː",
            x => consonant(x),
        });
        if x.starts_with("ER") && is_vowel(next) {
            out.push('ɹ');
        }
        skip = is_vowel(x) && silent;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::text;
    use super::*;

    fn read(t: &str, a: Accent) -> String {
        phonetic(&text::parts(t), a)
    }

    #[test]
    fn says_common_words() {
        assert_eq!(read("The quick brown fox jumps over the lazy dog.", Accent::American), "ðə kwˈɪk bɹˈaʊn fˈɑːks dʒˈʌmps ˌoʊvɚ ðə lˈeɪzi dˈɑːɡ.");
        assert_eq!(read("Is this the beginning?", Accent::American), "ɪz ðɪs ðə bɪɡˈɪnɪŋ?".replace("bɪ", "bᵻ"));
        assert_eq!(read("the engineers", Accent::American), "ðɪ ˌɛndʒənˈɪɹz");
        assert_eq!(read("The last water boat", Accent::British), "ðə lˈɑːst wˈɔːtə bˈəʊt");
    }

    #[test]
    fn says_words_that_are_not_in_the_list() {
        assert_eq!(say("keyframes"), ["K", "IY1", "F", "R", "EY2", "M", "Z"]);
        assert!(say("vouy").len() >= 2);
        let p = say("blorptastic");
        assert!(p.iter().filter(|x| x.ends_with('1')).count() == 1, "{p:?}");
    }
}
