//! Turns written text into words that can be said: numbers, money, times, units, short forms and symbols.

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Part {
    /// Lower case word.
    Word(String),
    /// Said letter by letter.
    Letters(String),
    /// One of `. ! ? , ; : …` or a dash. Paragraph ends are `\n`.
    Stop(char),
}

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];

/// A whole number in words.
pub(super) fn number(n: u64) -> String {
    match n {
        0..=19 => ONES[n as usize].into(),
        20..=99 => {
            let t = TENS[n as usize / 10];
            if n % 10 == 0 { t.into() } else { format!("{t} {}", ONES[n as usize % 10]) }
        }
        100..=999 => {
            let head = format!("{} hundred", ONES[n as usize / 100]);
            if n % 100 == 0 { head } else { format!("{head} and {}", number(n % 100)) }
        }
        _ => {
            let (size, name) = [(1_000_000_000_000, "trillion"), (1_000_000_000, "billion"), (1_000_000, "million"), (1000, "thousand")]
                .into_iter()
                .find(|s| n >= s.0)
                .unwrap_or((1000, "thousand"));
            let head = format!("{} {name}", number(n / size));
            match n % size {
                0 => head,
                r if r < 100 => format!("{head} and {}", number(r)),
                r => format!("{head} {}", number(r)),
            }
        }
    }
}

fn year(n: u64) -> String {
    match (n / 100, n % 100) {
        (20, r) if r < 10 => number(n),
        (h, 0) if h % 10 == 0 => number(h * 100),
        (h, 0) => format!("{} hundred", number(h)),
        (h, r) if r < 10 => format!("{} oh {}", number(h), number(r)),
        (h, r) => format!("{} {}", number(h), number(r)),
    }
}

fn ordinal(n: u64) -> String {
    let text = number(n);
    let (head, last) = text.rsplit_once(' ').map_or((String::new(), text.as_str()), |(a, b)| (format!("{a} "), b));
    let last = match last {
        "one" => "first".into(),
        "two" => "second".into(),
        "three" => "third".into(),
        "five" => "fifth".into(),
        "eight" => "eighth".into(),
        "nine" => "ninth".into(),
        "twelve" => "twelfth".into(),
        l if l.ends_with('y') => format!("{}ieth", &l[..l.len() - 1]),
        l => format!("{l}th"),
    };
    head + &last
}

fn digits(t: &str) -> String {
    t.chars().filter_map(|c| c.to_digit(10)).map(|d| ONES[d as usize]).collect::<Vec<_>>().join(" ")
}

/// A number as written, with commas, a point or a sign.
fn amount(t: &str) -> Option<String> {
    let (minus, t) = match t.strip_prefix(['-', '−']) {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let t = t.replace(',', "");
    let (whole, part) = t.split_once('.').map_or((t.as_str(), None), |(a, b)| (a, Some(b)));
    if whole.is_empty() && part.is_none()
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !part.is_none_or(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    // Long runs of digits and leading zeros are codes, not amounts.
    let mut out = if whole.len() > 15 || whole.len() > 1 && whole.starts_with('0') { digits(whole) } else { number(whole.parse().unwrap_or(0)) };
    if let Some(p) = part {
        out = format!("{out} point {}", digits(p));
    }
    Some(if minus { format!("minus {out}") } else { out })
}

const UNITS: &[(&str, &str, &str)] = &[
    ("km", "kilometre", "kilometres"),
    ("cm", "centimetre", "centimetres"),
    ("mm", "millimetre", "millimetres"),
    ("m", "metre", "metres"),
    ("kg", "kilogram", "kilograms"),
    ("g", "gram", "grams"),
    ("mg", "milligram", "milligrams"),
    ("lb", "pound", "pounds"),
    ("lbs", "pound", "pounds"),
    ("oz", "ounce", "ounces"),
    ("ft", "foot", "feet"),
    ("mi", "mile", "miles"),
    ("mph", "mile per hour", "miles per hour"),
    ("km/h", "kilometre per hour", "kilometres per hour"),
    ("l", "litre", "litres"),
    ("ml", "millilitre", "millilitres"),
    ("s", "second", "seconds"),
    ("sec", "second", "seconds"),
    ("ms", "millisecond", "milliseconds"),
    ("min", "minute", "minutes"),
    ("h", "hour", "hours"),
    ("hr", "hour", "hours"),
    ("hrs", "hour", "hours"),
    ("kb", "kilobyte", "kilobytes"),
    ("mb", "megabyte", "megabytes"),
    ("gb", "gigabyte", "gigabytes"),
    ("tb", "terabyte", "terabytes"),
    ("hz", "hertz", "hertz"),
    ("khz", "kilohertz", "kilohertz"),
    ("mhz", "megahertz", "megahertz"),
    ("ghz", "gigahertz", "gigahertz"),
    ("db", "decibel", "decibels"),
    ("fps", "frame per second", "frames per second"),
    ("px", "pixel", "pixels"),
    ("w", "watt", "watts"),
    ("kw", "kilowatt", "kilowatts"),
    ("v", "volt", "volts"),
    ("%", "percent", "percent"),
    ("°", "degree", "degrees"),
    ("°c", "degree celsius", "degrees celsius"),
    ("°f", "degree fahrenheit", "degrees fahrenheit"),
    ("k", "thousand", "thousand"),
    ("x", "times", "times"),
];

const SHORT: &[(&str, &str)] = &[
    ("mr", "mister"),
    ("mrs", "missus"),
    ("ms", "miz"),
    ("dr", "doctor"),
    ("prof", "professor"),
    ("st", "saint"),
    ("vs", "versus"),
    ("etc", "et cetera"),
    ("jr", "junior"),
    ("sr", "senior"),
    ("dept", "department"),
    ("approx", "approximately"),
    ("inc", "incorporated"),
    ("ltd", "limited"),
    ("no", "number"),
    ("fig", "figure"),
    ("vol", "volume"),
    ("jan", "january"),
    ("feb", "february"),
    ("aug", "august"),
    ("sept", "september"),
    ("oct", "october"),
    ("nov", "november"),
    ("dec", "december"),
];

/// Splits text into words and stops.
pub(super) fn parts(text: &str) -> Vec<Part> {
    let mut out = vec![];
    let caps =
        text.chars().filter(|c| c.is_uppercase()).count() * 2 > text.chars().filter(|c| c.is_alphabetic()).count() && text.split_whitespace().count() > 2;
    for (i, block) in text.split("\n").enumerate() {
        if i > 0 && !out.is_empty() && !matches!(out.last(), Some(Part::Stop('\n'))) {
            out.push(Part::Stop('\n'));
        }
        let tokens: Vec<&str> = block.split_whitespace().collect();
        let mut k = 0;
        while k < tokens.len() {
            // "5 km" is read like "5km".
            let unit = |n: &str| ["MB", "GB", "KB", "TB", "Hz", "kHz", "dB", "%"].contains(&n) || n.len() > 1 && n == n.to_lowercase();
            if tokens[k].ends_with(|c: char| c.is_ascii_digit()) && tokens.get(k + 1).is_some_and(|n| unit(cut_end(n).0)) {
                let (core, tail) = cut_end(tokens[k + 1]);
                if let Some(u) = UNITS.iter().find(|u| u.0 == core.to_lowercase() && u.0 != "min")
                    && let Some(a) = amount(cut_start(tokens[k]).1)
                {
                    say(&mut out, &a);
                    say(&mut out, if a == "one" { u.1 } else { u.2 });
                    stops(&mut out, tail);
                    k += 2;
                    continue;
                }
            }
            token(&mut out, tokens[k], tokens.get(k + 1).copied(), caps);
            k += 1;
        }
    }
    while matches!(out.last(), Some(Part::Stop('\n'))) {
        out.pop();
    }
    out
}

fn say(out: &mut Vec<Part>, words: &str) {
    out.extend(words.split_whitespace().map(|w| Part::Word(w.into())));
}

fn is_stop(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '…' | '—' | '–')
}

/// Opening marks and the rest.
fn cut_start(t: &str) -> (&str, &str) {
    let at = t.find(|c: char| c.is_alphanumeric() || "$£€#@&+-−%°.".contains(c)).unwrap_or(t.len());
    t.split_at(at)
}

/// The text and closing marks.
fn cut_end(t: &str) -> (&str, &str) {
    let at = t.char_indices().rev().find(|(_, c)| c.is_alphanumeric() || "%°$£€+#&=@".contains(*c)).map_or(0, |(i, c)| i + c.len_utf8());
    t.split_at(at)
}

fn stops(out: &mut Vec<Part>, marks: &str) {
    for c in marks.chars() {
        let c = match c {
            '–' | '—' => '—',
            '(' | ')' | '[' | ']' => ',',
            c if is_stop(c) => c,
            _ => continue,
        };
        match out.last_mut() {
            // The strongest of several marks counts.
            Some(Part::Stop(last)) if *last != '\n' => {
                if matches!(c, '.' | '!' | '?') && !matches!(last, '!' | '?') {
                    *last = c;
                }
            }
            Some(_) => out.push(Part::Stop(c)),
            None => {}
        }
    }
}

fn token(out: &mut Vec<Part>, t: &str, next: Option<&str>, caps: bool) {
    let (open, rest) = cut_start(t);
    let (core, tail) = cut_end(rest);
    if open.contains(['(', '[', '—']) || rest.is_empty() && t.chars().any(is_stop) || t == "-" {
        let mark = match t {
            "-" => "—",
            _ if rest.is_empty() => t,
            _ => ",",
        };
        stops(out, mark);
    }
    if core.is_empty() {
        if !rest.is_empty() {
            stops(out, rest);
        }
        return;
    }
    let lower = core.to_lowercase().replace(['’', '‘'], "'");
    // "Dr." is a short form, and its point does not end the sentence.
    if tail.starts_with('.')
        && let Some((s, long)) = SHORT.iter().find(|s| s.0 == lower)
        && (*s != "no" || next.is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit())))
        && (next.is_some() || !matches!(*s, "no" | "ms" | "st"))
    {
        say(out, long);
        stops(out, if next.is_none() { "." } else { &tail[1..] });
        return;
    }
    if lower == "vs" {
        say(out, "versus");
    } else if core.contains("://") || is_address(&lower) {
        address(out, &lower);
    } else if core.chars().any(|c| c.is_ascii_digit()) {
        figures(out, core, next);
    } else {
        words(out, core, caps);
    }
    stops(out, tail);
}

fn is_address(t: &str) -> bool {
    let t = t.split('/').next().unwrap_or(t);
    t.contains('@') && t.contains('.')
        || t.starts_with("www.")
        || [".com", ".org", ".net", ".io", ".dev", ".co.uk", ".app"].iter().any(|e| t.ends_with(e) && t.len() > e.len() + 1)
}

fn address(out: &mut Vec<Part>, t: &str) {
    let t = t.split("://").last().unwrap_or(t).trim_end_matches('/');
    let mut word = String::new();
    for c in t.chars().chain([' ']) {
        if c.is_alphanumeric() {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            let w = std::mem::take(&mut word);
            if matches!(w.as_str(), "dev" | "app") {
                say(out, &w)
            } else if matches!(w.as_str(), "www" | "io" | "uk") {
                out.push(Part::Letters(w))
            } else {
                figures(out, &w, None)
            }
        }
        match c {
            '.' => say(out, "dot"),
            '@' => say(out, "at"),
            '/' => say(out, "slash"),
            '-' => say(out, "dash"),
            '_' => say(out, "underscore"),
            _ => {}
        }
    }
}

/// Words joined by signs, capital letters and names in mixed case.
fn words(out: &mut Vec<Part>, t: &str, caps: bool) {
    let mut word = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        let c = if matches!(c, '’' | '‘') { '\'' } else { c };
        let inside = c.is_alphabetic() || c == '\'';
        // "OpenAI" and "YouTube" are said in parts.
        let turn = c.is_uppercase() && word.chars().last().is_some_and(char::is_lowercase) && !word.starts_with("Mc") && !word.starts_with("Mac");
        if (!inside || turn) && !word.is_empty() {
            one(out, &std::mem::take(&mut word), caps);
        }
        if inside {
            word.push(c);
            continue;
        }
        match c {
            '&' => say(out, "and"),
            '@' => say(out, "at"),
            '%' => say(out, "percent"),
            '+' => say(out, "plus"),
            '=' => say(out, "equals"),
            '#' => say(out, "hash"),
            '°' => say(out, "degrees"),
            '/' if chars.peek().is_some() => say(out, "or"),
            '—' | '–' | '…' => stops(out, &c.to_string()),
            _ => {}
        }
    }
    if !word.is_empty() {
        one(out, &word, caps);
    }
}

fn one(out: &mut Vec<Part>, w: &str, caps: bool) {
    let w = w.trim_matches('\'');
    let n = w.chars().count();
    let upper = n > 1 && w.chars().all(|c| c.is_uppercase());
    let plural = n > 2 && w.ends_with('s') && w[..w.len() - 1].chars().all(|c| c.is_uppercase());
    let low = w.to_lowercase();
    if w.is_empty() {
        return;
    }
    if (upper && !caps && (n <= 3 || !low.contains(['a', 'e', 'i', 'o', 'u'])) || plural)
        && !matches!(low.as_str(), "ok" | "no" | "so" | "to" | "go" | "my" | "we" | "it's" | "the" | "and" | "not" | "you" | "all" | "new")
    {
        out.push(Part::Letters(low));
    } else {
        out.push(Part::Word(low));
    }
}

/// Anything with digits in it.
fn figures(out: &mut Vec<Part>, t: &str, next: Option<&str>) {
    let low = t.to_lowercase();
    if let Some((sign, rest)) = [('$', "dollar"), ('£', "pound"), ('€', "euro")].iter().find_map(|(c, n)| t.strip_prefix(*c).map(|r| (*n, r))) {
        return money(out, sign, rest, next);
    }
    // Times of day.
    if let Some((h, m)) = t.split_once(':')
        && let (Ok(h), Ok(minutes)) = (h.parse::<u64>(), m.get(..2).unwrap_or("x").parse::<u64>())
        && h < 25
        && minutes < 60
    {
        say(out, &number(h));
        match minutes {
            0 if next.is_some_and(|n| n.to_lowercase().starts_with(['a', 'p']) && n.to_lowercase().trim_matches('.').replace('.', "").ends_with('m'))
                || m.len() > 2 => {}
            0 => say(out, "o'clock"),
            1..=9 => say(out, &format!("oh {}", number(minutes))),
            _ => say(out, &number(minutes)),
        }
        if m.len() > 2 {
            out.push(Part::Letters(m[2..].trim_matches('.').into()));
        }
        return;
    }
    // Years. A count of things rarely has four digits without a comma.
    if t.len() == 4
        && let Ok(n @ (1100..=1999 | 2000..=2099)) = t.parse::<u64>()
    {
        return say(out, &year(n));
    }
    if let Some(d) = low.strip_suffix('s')
        && let Ok(n) = d.trim_end_matches('\'').parse::<u64>()
        && n % 10 == 0
        && n >= 20
    {
        let w = if d.len() == 4 { year(n) } else { number(n) };
        return say(out, &if let Some(h) = w.strip_suffix('y') { format!("{h}ies") } else { format!("{w}s") });
    }
    for e in ["st", "nd", "rd", "th"] {
        if let Some(Ok(n)) = low.strip_suffix(e).map(str::parse::<u64>) {
            return say(out, &ordinal(n));
        }
    }
    if let Some(a) = amount(t) {
        return say(out, &a);
    }
    let split = t.char_indices().find(|(i, c)| *i > 0 && !(c.is_ascii_digit() || ",.".contains(*c))).map_or(t.len(), |(i, _)| i);
    let (n, unit) = t.split_at(split);
    if let Some(a) = amount(n)
        && let Some(u) = UNITS.iter().find(|u| u.0 == unit.to_lowercase())
    {
        say(out, &a);
        return say(out, if a == "one" { u.1 } else { u.2 });
    }
    // Ranges such as 10-20 and shapes such as 16:9 or 1920x1080.
    for (sign, word) in [('-', "to"), ('–', "to"), (':', "by"), ('x', "by"), ('×', "by"), ('/', "over")] {
        if let Some((a, b)) = t.split_once(sign)
            && let (Some(x), Some(_)) = (amount(a), b.chars().next().filter(char::is_ascii_digit))
        {
            say(out, &x);
            say(out, word);
            return figures(out, b, next);
        }
    }
    // Mixed names such as H264 or MP4: letters one by one, digits as a number.
    let mut run = String::new();
    let mut was = None;
    for c in t.chars().chain([' ']) {
        let kind = if c.is_ascii_digit() || c == '.' && was == Some(1) {
            Some(1)
        } else if c.is_alphabetic() {
            Some(2)
        } else {
            None
        };
        if kind != was && !run.is_empty() {
            let r = std::mem::take(&mut run);
            match was {
                Some(1) => say(out, &amount(r.trim_matches('.')).unwrap_or_else(|| digits(&r))),
                _ if r.chars().count() <= 3 => out.push(Part::Letters(r.to_lowercase())),
                _ => words(out, &r, false),
            }
        }
        if kind.is_some() {
            run.push(c);
        }
        was = kind;
    }
}

fn money(out: &mut Vec<Part>, name: &str, rest: &str, next: Option<&str>) {
    let split = rest.find(|c: char| !(c.is_ascii_digit() || ",.".contains(c))).unwrap_or(rest.len());
    let (n, tail) = rest.split_at(split);
    let size = match tail.to_lowercase().as_str() {
        "k" => Some("thousand"),
        "m" => Some("million"),
        "b" | "bn" => Some("billion"),
        _ => None,
    };
    // The name of the money comes after "million", which is the next word.
    let big = next.map(|w| cut_end(w).0.to_lowercase()).filter(|w| matches!(w.as_str(), "thousand" | "million" | "billion" | "trillion"));
    let Some(a) = amount(n) else { return words(out, rest, false) };
    if size.is_some() || big.is_some() {
        say(out, &a);
        size.iter().for_each(|s| say(out, s));
        if size.is_some() {
            say(out, &format!("{name}s"));
        } else {
            // Moved behind the next word by `reorder`.
            out.push(Part::Word(format!("\u{1}{name}s")));
        }
        return;
    }
    let (whole, cents) = n.split_once('.').filter(|c| c.1.len() == 2).unwrap_or((n, "0"));
    let whole_words = amount(whole).unwrap_or(a);
    say(out, &whole_words);
    say(out, &if whole_words == "one" { name.to_owned() } else { format!("{name}s") });
    if let Ok(c @ 1..) = cents.parse::<u64>() {
        say(out, &number(c));
    }
}

/// Puts the name of money behind "million".
pub(super) fn reorder(parts: &mut [Part]) {
    for i in 0..parts.len() {
        let Part::Word(w) = &parts[i] else { continue };
        let Some(w) = w.strip_prefix('\u{1}') else { continue };
        parts[i] = Part::Word(w.to_owned());
        if i + 1 < parts.len() && matches!(parts[i + 1], Part::Word(_)) {
            parts.swap(i, i + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(t: &str) -> String {
        let mut p = parts(t);
        reorder(&mut p);
        p.iter()
            .map(|p| match p {
                Part::Word(w) => w.clone(),
                Part::Letters(l) => format!("<{l}>"),
                Part::Stop('\n') => "/".into(),
                Part::Stop(c) => c.to_string(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn reads_numbers() {
        for (t, want) in [
            ("It cost $2.5 million in 1998.", "it cost two point five million dollars in nineteen ninety eight ."),
            ("$5.20, £1 and €30k", "five dollars twenty , one pound and thirty thousand euros"),
            ("The 21st of May 2005", "the twenty first of may two thousand and five"),
            ("At 10:30 or 9:05", "at ten thirty or nine oh five"),
            ("1,234 people", "one thousand two hundred and thirty four people"),
            ("5 km, 3kg and 40%", "five kilometres , three kilograms and forty percent"),
            ("1920x1080 at 60 fps", "one thousand nine hundred and twenty by one thousand and eighty at sixty frames per second"),
            ("the 1980s", "the nineteen eighties"),
            ("H264 in 4K", "<h> two hundred and sixty four in four thousand"),
            ("-3.05 degrees", "minus three point zero five degrees"),
        ] {
            assert_eq!(read(t), want, "{t}");
        }
    }

    #[test]
    fn reads_short_forms_and_marks() {
        for (t, want) in [
            ("Dr. Smith vs. Mr. Jones.", "doctor smith versus mister jones ."),
            ("The FBI and NASA (really)!", "the <fbi> and nasa , really !"),
            ("Wait... what?!", "wait . what ?"),
            ("Rock & roll - it's well-known", "rock and roll — it's well known"),
            ("See vouy.dev/video", "see vouy dot dev slash video"),
            ("One.\n\nTwo.", "one . / two ."),
            ("STOP THAT RIGHT NOW", "stop that right now"),
            ("YouTube", "you tube"),
        ] {
            assert_eq!(read(t), want, "{t}");
        }
    }
}
