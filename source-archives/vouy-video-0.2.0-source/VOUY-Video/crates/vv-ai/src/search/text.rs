//! Words made comparable: without case, accents and endings, in any script.

/// Letters of scripts that put no spaces between words.
pub(super) fn unspaced(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x3ffff | 0x3040..=0x30ff | 0x31f0..=0x31ff
        | 0x0e01..=0x0e4e | 0x0e81..=0x0ece | 0x1000..=0x103f | 0x1780..=0x17d3)
}

/// Marks that belong to the letter before them and say nothing of their own when words are compared.
fn mark(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036f | 0x0483..=0x0487 | 0x0591..=0x05bd | 0x05bf | 0x05c1..=0x05c2 | 0x05c4..=0x05c5 | 0x05c7
        | 0x0610..=0x061a | 0x0640 | 0x064b..=0x065f | 0x0670 | 0x06d6..=0x06dc | 0x06df..=0x06e8 | 0x06ea..=0x06ed
        | 0x200b..=0x200f | 0x202a..=0x202e | 0x2066..=0x2069 | 0xfe00..=0xfe0f | 0xfeff)
}

fn part_of_word(c: char) -> bool {
    // Vowel signs of the Indic scripts, but not their full stops.
    c.is_alphanumeric() || matches!(c, '\'' | '’') || mark(c) || matches!(c as u32, 0x0900..=0x0963 | 0x0966..=0x0dff) || unspaced(c)
}

/// The words of a text. Where a script has no spaces, every letter is a word.
pub(super) fn split(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let start = rest.find(|c: char| part_of_word(c) && !mark(c) && !matches!(c, '\'' | '’'))?;
        rest = &rest[start..];
        let first = rest.chars().next()?;
        let end = if unspaced(first) { first.len_utf8() } else { rest.find(|c: char| !part_of_word(c) || unspaced(c)).unwrap_or(rest.len()) };
        let (word, after) = rest.split_at(end);
        rest = after;
        Some(word)
    })
}

/// The parts of a name such as "InterviewAnna_02": words and numbers on their own.
pub(super) fn name_parts(word: &str) -> Vec<&str> {
    let mut out = vec![];
    let (mut from, mut last) = (0, ' ');
    for (i, c) in word.char_indices() {
        let turns = i > from && (c.is_numeric() != last.is_numeric() || c.is_uppercase() && last.is_lowercase());
        if turns {
            out.push(&word[from..i]);
            from = i;
        }
        last = c;
    }
    out.push(&word[from..]);
    out
}

/// The plain letter behind one with an accent, or another way to write the same letter.
fn plain(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' | '\u{1ea0}'..='\u{1eb7}' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' | 'ð' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | '\u{1eb8}'..='\u{1ec7}' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' | 'ħ' => 'h',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | '\u{1ec8}'..='\u{1ecb}' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ơ' | '\u{1ecc}'..='\u{1ee3}' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ŧ' | 'ț' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ư' | '\u{1ee4}'..='\u{1ef1}' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' | '\u{1ef2}'..='\u{1ef9}' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'ё' => 'е',
        'ά' => 'α',
        'έ' => 'ε',
        'ή' => 'η',
        'ί' | 'ϊ' | 'ΐ' => 'ι',
        'ό' => 'ο',
        'ύ' | 'ϋ' | 'ΰ' => 'υ',
        'ώ' => 'ω',
        'ς' => 'σ',
        'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
        'ى' | 'ئ' | 'ی' => 'ي',
        'ؤ' => 'و',
        'ة' => 'ه',
        'ک' => 'ك',
        'ך' => 'כ',
        'ם' => 'מ',
        'ן' => 'נ',
        'ף' => 'פ',
        'ץ' => 'צ',
        '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
        '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
        '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c).to_ascii_lowercase(),
        c => c,
    }
}

fn fold(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        if mark(c) {
            continue;
        }
        for c in c.to_lowercase().filter(|c| !mark(*c)) {
            match c {
                'ß' => out.push_str("ss"),
                'æ' => out.push_str("ae"),
                'œ' => out.push_str("oe"),
                '’' => out.push('\''),
                c => out.push(plain(c)),
            }
        }
    }
    out
}

pub(super) fn arabic(c: char) -> bool {
    matches!(c as u32, 0x0600..=0x06ff | 0x0750..=0x077f)
}

fn hebrew(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x05ff)
}

/// The word without its ending, so that "walking" finds "walked", and in one spelling: "harbour" finds "harbor".
pub(super) fn stem(word: &str) -> String {
    let w = fold(word);
    let w = w.strip_suffix("'s").unwrap_or(&w).replace('\'', "");
    if w.bytes().all(|b| b.is_ascii_digit()) {
        let short = w.trim_start_matches('0');
        return if short.is_empty() { w } else { short.to_owned() };
    }
    if w.starts_with(arabic) {
        let long = |s: &&str| s.chars().count() >= 3;
        // "the", also after "and" or "with".
        return ["وال", "بال", "فال", "كال", "ال", "لل"].iter().find_map(|a| w.strip_prefix(a).filter(long)).unwrap_or(&w).to_owned();
    }
    if !w.is_ascii() || w.len() < 4 {
        return w;
    }
    let short = |s: &str| -> Option<String> {
        // What stays needs a vowel and three letters, so "sing" and "red" are kept.
        (s.len() >= 3 && s.contains(['a', 'e', 'i', 'o', 'u', 'y'])).then(|| s.to_owned())
    };
    let undouble = |s: String| {
        let b = s.as_bytes();
        let n = b.len();
        if n > 3 && b[n - 1] == b[n - 2] && !matches!(b[n - 1], b'l' | b's' | b'z') { s[..n - 1].to_owned() } else { s }
    };
    let mut base = if let Some(s) = w.strip_suffix("ies").and_then(short) {
        s + "y"
    } else if let Some(s) = w.strip_suffix("sses").and_then(short) {
        s + "ss"
    } else if let Some(s) = w.strip_suffix("ingly").or_else(|| w.strip_suffix("edly")).and_then(short) {
        undouble(s)
    } else if let Some(s) = w.strip_suffix("ings").or_else(|| w.strip_suffix("ing")).and_then(short) {
        undouble(s)
    } else if let Some(s) = w.strip_suffix("ied").and_then(short) {
        s + "y"
    } else if let Some(s) = w.strip_suffix("ed").and_then(short) {
        undouble(s)
    } else if let Some(s) = w.strip_suffix("es").filter(|s| s.ends_with(['s', 'x', 'z']) || s.ends_with("ch") || s.ends_with("sh")).and_then(short) {
        s
    } else if let Some(s) = w.strip_suffix("ly").and_then(short) {
        s
    } else if w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") {
        w[..w.len() - 1].to_owned()
    } else {
        w
    };
    let b = base.as_bytes();
    let n = b.len();
    if n >= 5 && base.ends_with("re") && !matches!(b[n - 3], b'a' | b'e' | b'i' | b'o' | b'u' | b'y') {
        base.replace_range(n - 2.., "er");
    } else if n > 3 && base.ends_with('e') && !base.ends_with("ee") {
        // "moved" and "move" meet without the last letter.
        base.pop();
    }
    if base.len() >= 6 && base.ends_with("our") {
        base.replace_range(base.len() - 2.., "r");
    } else if base.len() >= 6 && base.ends_with("is") {
        base.replace_range(base.len() - 1.., "z");
    }
    base
}

/// How well a word of the text agrees with a wanted one, from 0 to 1, when they are not the same: another form of it.
pub(super) fn form(want: &str, have: &str) -> f32 {
    let (short, long) = if want.len() < have.len() { (want, have) } else { (have, want) };
    let Some(first) = short.chars().next() else { return 0.0 };
    if first.is_numeric() {
        return 0.0;
    }
    let (least, front) = match first {
        c if matches!(c as u32, 0xac00..=0xd7a3) => (2, false),
        c if arabic(c) || hebrew(c) => (3, true),
        c if unspaced(c) => return 0.0,
        _ => (4, false),
    };
    // Every other letter is at most four bytes, which rules most pairs out before letters are counted.
    if long.len() - short.len() > 12 || short.chars().count() < least {
        return 0.0;
    }
    if long.starts_with(short) && long[short.len()..].chars().count() <= 3 {
        return 0.75;
    }
    // Arabic and Hebrew write "and", "in" and "the" onto the word.
    if front && long.ends_with(short) && long[..long.len() - short.len()].chars().count() <= 2 { 0.7 } else { 0.0 }
}

/// How well a word agrees when one or two letters are wrong.
pub(super) fn misspelt(want: &str, have: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (want.chars().collect(), have.chars().collect());
    let n = a.len().min(b.len());
    if n < 4 || a.iter().chain(&b).any(|c| c.is_numeric() || unspaced(*c)) {
        return 0.0;
    }
    // Few people get the first letter wrong, but many words differ in nothing else: night, light, fight.
    if a[0] != b[0] && !(a[0] == b[1] && a[1] == b[0]) && n < 7 {
        return 0.0;
    }
    // Short words have many neighbours, so only two letters in the wrong order are taken for a fault: "lsot".
    let swapped = || (0..3).any(|i| a[i] == b[i + 1] && a[i + 1] == b[i] && (0..4).all(|j| j == i || j == i + 1 || a[j] == b[j]));
    if a.len().max(b.len()) < 5 && !swapped() {
        return 0.0;
    }
    match steps(&a, &b, if n >= 8 { 2 } else { 1 }) {
        Some(1) => 0.7,
        Some(2) => 0.6,
        _ => 0.0,
    }
}

/// How many letters must be changed, added, left out or swapped to get from one word to the other, up to `most`.
fn steps(a: &[char], b: &[char], most: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    let mut before: Vec<usize> = vec![];
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut next = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let same = a[i - 1] == b[j - 1];
            next[j] = (row[j - 1] + usize::from(!same)).min(row[j] + 1).min(next[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                next[j] = next[j].min(before[j - 2] + 1);
            }
        }
        if next.iter().min().is_some_and(|m| *m > most) {
            return None;
        }
        before = std::mem::replace(&mut row, next);
    }
    Some(row[b.len()]).filter(|n| *n <= most)
}

/// One bit for each letter, so that words that cannot be alike are passed over quickly.
pub(super) fn letters(word: &str) -> u32 {
    word.chars().fold(0, |m, c| m | 1 << (c as u32 % 31))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_meet_whatever_their_ending_or_spelling() {
        for (a, b) in [
            ("walking", "walked"),
            ("stories", "story"),
            ("moved", "moving"),
            ("boxes", "box"),
            ("running", "runs"),
            ("houses", "house"),
            ("harbours", "harbor"),
            ("Colour", "colors"),
            ("theatre", "theaters"),
            ("organised", "organize"),
            ("Anna’s", "anna"),
            ("Café", "cafe"),
            ("Straße", "strasse"),
            ("لِلميناء", "الميناء"),
            ("إلى", "الي"),
            ("Гавань", "гавань"),
            ("Λιμάνι", "λιμανι"),
            ("007", "7"),
        ] {
            assert_eq!(stem(a), stem(b), "{a} {b}");
        }
        assert_ne!(stem("sing"), stem("s"));
        assert_ne!(stem("hour"), stem("hor"));
    }

    #[test]
    fn texts_split_into_words_in_any_script() {
        let words = |t: &'static str| split(t).collect::<Vec<_>>();
        assert_eq!(words("We've lost the harbour, twice."), ["We've", "lost", "the", "harbour", "twice"]);
        assert_eq!(words("港口 lost"), ["港", "口", "lost"]);
        assert_eq!(words("فقدنا الميناء؟"), ["فقدنا", "الميناء"]);
        assert_eq!(words("हिन्दी में।"), ["हिन्दी", "में"]);
        assert_eq!(words("'quoted'"), ["quoted'"]);
        assert_eq!(name_parts("InterviewAnna02"), ["Interview", "Anna", "02"]);
        assert_eq!(name_parts("harbour"), ["harbour"]);
    }

    #[test]
    fn small_faults_are_forgiven_but_not_other_words() {
        for (a, b) in [("harbro", "harbor"), ("lighthuose", "lighthouse"), ("intervew", "interview"), ("nigth", "night"), ("submarnie", "submarine")] {
            assert!(misspelt(a, b) > 0.0, "{a} {b}");
        }
        for (a, b) in [("night", "light"), ("lost", "last"), ("storm", "scarf"), ("1998", "1999")] {
            assert_eq!(misspelt(a, b), 0.0, "{a} {b}");
        }
        assert!(form("interview", "interviewer") > 0.0 && form("ميناء", "وميناء") > 0.0 && form("항구", "항구를") > 0.0);
        assert!(form("port", "portrait") == 0.0 && form("sea", "season") == 0.0);
    }
}
