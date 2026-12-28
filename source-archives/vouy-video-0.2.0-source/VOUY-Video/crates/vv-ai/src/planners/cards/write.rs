//! Cuts a script into scenes and cards. It only takes apart what somebody wrote, and never adds a fact.

use super::super::text::{capital, ends_sentence, is_stop, norm, shorten, words_of};
use vv_core::papers::*;
use vv_core::{MediaKind, Project};

/// The most words that are read at a glance.
pub(crate) const MOST_WORDS: usize = 14;

pub(crate) struct Script {
    pub scenes: Vec<SceneCard>,
    /// Sentences that were too long for one card.
    pub split: usize,
    /// Pictures that are named and not in the project.
    pub missing: usize,
}

/// A line of a script and what it is.
enum Block {
    Head(String),
    Text(String),
    Items(Vec<String>),
    Steps(Vec<String>),
    Quote(String),
    Picture(String),
    Map(Vec<String>),
    Gap,
}

fn blocks(script: &str) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    let mut before = 0;
    for raw in script.replace("\r\n", "\n").lines() {
        let l = raw.trim();
        let low = l.to_lowercase();
        let after = |names: &[&str]| names.iter().find(|n| low.starts_with(*n)).map(|n| l[n.len()..].trim().to_string()).filter(|r| !r.is_empty());
        let short = l.split_whitespace().count() <= 9 && !ends_sentence(l);
        if l.is_empty() {
            out.push(Block::Gap);
        } else if l.starts_with('#') {
            out.push(Block::Head(l.trim_start_matches('#').trim().into()));
        } else if let Some(r) = after(&["chapter ", "scene ", "part "]).filter(|_| short) {
            // "Chapter 2: The river" is named "The river".
            out.push(Block::Head(r.split_once(':').map_or(l.to_string(), |(_, n)| n.trim().to_string())));
        } else if let Some(r) = after(&["picture:", "image:", "photo:"]) {
            out.push(Block::Picture(r));
        } else if let Some(r) = after(&["map:", "route:"]) {
            out.push(Block::Map(r.split([',', ';', '>']).map(|p| p.trim().trim_end_matches('.').to_string()).filter(|p| !p.is_empty()).collect()));
        } else if let Some(r) = l.strip_prefix(['-', '*', '•']).filter(|r| r.starts_with(char::is_whitespace)) {
            match out.last_mut() {
                Some(Block::Items(v)) => v.push(r.trim().into()),
                _ => out.push(Block::Items(vec![r.trim().into()])),
            }
        } else if let Some(r) = numbered(l) {
            match out.last_mut() {
                Some(Block::Steps(v)) => v.push(r),
                _ => out.push(Block::Steps(vec![r])),
            }
        } else if let Some(r) = l.strip_prefix('>') {
            out.push(Block::Quote(r.trim().into()));
        } else if l.starts_with(['"', '“']) && l.chars().skip(1).any(|c| matches!(c, '"' | '”')) {
            out.push(Block::Quote(l.into()));
        } else {
            match out.last_mut() {
                Some(Block::Text(t)) => {
                    // A short line that ends without a full stop was ended on purpose.
                    let new = before < 60 && l.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit()) && !t.ends_with([',', ';', ':']);
                    t.push(if new { '\n' } else { ' ' });
                    t.push_str(l);
                }
                _ => out.push(Block::Text(l.into())),
            }
        }
        before = l.chars().count();
    }
    out
}

/// "2. Grind the beans" without its number.
fn numbered(l: &str) -> Option<String> {
    let digits = l.chars().take_while(char::is_ascii_digit).count();
    let r = l[digits..].strip_prefix(['.', ')'])?;
    (1..=2).contains(&digits).then_some(r).filter(|r| r.starts_with(char::is_whitespace) && !r.trim().is_empty()).map(|r| r.trim().to_string())
}

pub(crate) fn sentences(text: &str) -> Vec<String> {
    const SHORT: &[&str] = &["mr.", "mrs.", "ms.", "dr.", "st.", "no.", "vs.", "e.g.", "i.e.", "etc.", "prof.", "approx."];
    let (mut out, mut cur) = (vec![], String::new());
    for line in text.lines() {
        for w in line.split_whitespace() {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(w);
            if ends_sentence(w) && !SHORT.contains(&w.to_lowercase().as_str()) {
                out.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    out
}

/// Cuts a long sentence where a speaker would breathe.
fn breathe(text: &str) -> Vec<String> {
    let w: Vec<&str> = text.split_whitespace().collect();
    if w.len() <= MOST_WORDS {
        return vec![text.to_string()];
    }
    const JOIN: &[&str] = &["and", "but", "so", "because", "which", "that", "when", "while", "until", "where", "then", "or", "if", "before", "after"];
    const LEAN: &[&str] = &["to", "for", "with", "from", "into", "in", "on", "at", "by", "without", "through"];
    let half = w.len() as f64 / 2.0;
    let cost = |i: usize| {
        let near = (i as f64 - half).abs() / half;
        let before = w[i - 1];
        let next = norm(w[i]);
        let kind = if before.ends_with([',', ';', ':']) {
            0.0
        } else if JOIN.contains(&next.as_str()) {
            0.25
        } else if LEAN.contains(&next.as_str()) {
            0.6
        } else {
            1.2
        };
        kind + near + if is_stop(&norm(before)) && !before.ends_with(',') { 0.8 } else { 0.0 }
    };
    let at = (3..w.len() - 2).min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(w.len() / 2);
    let mut out = breathe(&w[..at].join(" "));
    out.extend(breathe(&w[at..].join(" ")));
    out
}

/// The number that a sentence is about, and the words after it.
fn number(text: &str) -> Option<(String, String)> {
    let w: Vec<&str> = text.split_whitespace().collect();
    let found: Vec<usize> = (0..w.len()).filter(|i| w[*i].contains(|c: char| c.is_ascii_digit())).collect();
    let [i] = found[..] else { return None };
    let bare = w[i].trim_matches(|c: char| !(c.is_alphanumeric() || matches!(c, '%' | '$' | '€' | '£' | '°')));
    let digits: String = bare.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    let v: f64 = digits.trim_end_matches('.').parse().ok()?;
    let marked = bare.contains(['%', '$', '€', '£']);
    let letters = bare.chars().filter(|c| c.is_alphabetic()).count();
    let year = digits.len() == 4 && !bare.contains(',') && (1500.0..2200.0).contains(&v);
    if letters > 2 || year || v < 10.0 && !marked && !digits.contains('.') {
        return None;
    }
    let mut value = bare.to_string();
    let mut next = i + 1;
    if let Some(unit) = w.get(next).map(|u| u.trim_end_matches(['.', ',', '!', '?'])) {
        match unit.to_lowercase().as_str() {
            "percent" => (value, next) = (value + "%", next + 1),
            "thousand" | "million" | "billion" | "trillion" => (value, next) = (format!("{value} {unit}"), next + 1),
            _ => {}
        }
    }
    Some((value, w[next.min(w.len())..].join(" ").trim_end_matches(['.', ',', '!']).to_string()))
}

/// Two short things set against each other.
fn versus(text: &str) -> Option<(String, String)> {
    let t = text.trim().trim_end_matches('.');
    let (a, b) = [" vs. ", " vs ", " versus "].iter().find_map(|m| t.split_once(m))?;
    let ok = |s: &str| (1..=7).contains(&s.split_whitespace().count());
    (ok(a) && ok(b)).then(|| (capital(a.trim()), capital(b.trim())))
}

fn quote(text: &str) -> (String, String) {
    let t = text.trim();
    let (said, rest) = match t.strip_prefix(['"', '“']).and_then(|r| r.split_once(['"', '”'])) {
        Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
        None => match [" - ", " – ", " — "].iter().find_map(|m| t.rsplit_once(m)) {
            Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
            None => (t.to_string(), String::new()),
        },
    };
    let mut who = rest.trim_matches(|c: char| !c.is_alphanumeric() && c != ')').to_string();
    for verb in ["says ", "said ", "wrote "] {
        who = who.strip_prefix(verb).map_or(who.clone(), str::to_string);
    }
    (said.trim_end_matches(',').to_string(), who)
}

/// "Kenya: 12" for every item makes a chart.
fn chart(title: &str, items: &[String]) -> Option<Chart> {
    let rows: Vec<(String, f64, String)> = items
        .iter()
        .map(|i| {
            let (l, v) = i.rsplit_once([':', '='])?;
            let v = v.trim();
            let num: String = v.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect();
            let unit: String = v.chars().filter(|c| !(c.is_ascii_digit() || matches!(c, '.' | '-' | ',' | ' '))).collect();
            Some((l.trim().to_string(), num.parse().ok()?, unit))
        })
        .collect::<Option<_>>()?;
    if rows.len() < 3 || rows.iter().any(|r| r.2 != rows[0].2) {
        return None;
    }
    let years = rows.iter().all(|r| r.0.len() == 4 && r.0.parse::<u32>().is_ok());
    let whole = rows[0].2 == "%" && (rows.iter().map(|r| r.1).sum::<f64>() - 100.0).abs() < 1.5;
    Some(Chart {
        form: if years && rows.len() > 4 { ChartForm::Line } else if whole && rows.len() <= 5 { ChartForm::Ring } else { ChartForm::Bars },
        title: title.trim_end_matches([':', '.']).into(),
        labels: rows.iter().map(|r| r.0.clone()).collect(),
        series: vec![Series { name: String::new(), values: rows.iter().map(|r| r.1).collect() }],
        unit: rows[0].2.clone(),
        ..Default::default()
    })
}

const CALLS: &[&str] = &["visit", "try", "follow", "subscribe", "start", "join", "get", "book", "call", "write", "come", "download", "learn", "find", "see", "read", "buy", "order", "sign", "make"];

/// The call and the address at the end of a film.
fn ending(text: &str) -> Option<(String, String)> {
    let w: Vec<&str> = text.split_whitespace().collect();
    let site = |w: &str| {
        let t = w.trim_end_matches(['.', '!', ',']);
        t.starts_with('@') && t.len() > 2 || t.starts_with("http") || t.split_once('.').is_some_and(|(a, b)| a.len() > 1 && b.len() > 1 && b.starts_with(char::is_alphabetic) && t.is_ascii())
    };
    if let Some(i) = w.iter().position(|w| site(w)) {
        let handle = w[i].trim_end_matches(['.', '!', ',']).to_string();
        // Taken out only from the end, or the sentence would have a hole.
        return if i + 1 == w.len() {
            let mut call = w[..i].join(" ");
            for lean in [" at", " on", ":"] {
                call = call.strip_suffix(lean).unwrap_or(&call).to_string();
            }
            (call.split_whitespace().count() <= 10).then_some((call, handle))
        } else {
            None
        };
    }
    (w.len() <= 10 && w.first().is_some_and(|f| CALLS.contains(&norm(f).as_str()))).then(|| (text.to_string(), String::new()))
}

/// The picture in the project whose name or tags fit the words.
fn picture(p: &Project, words: &str) -> Option<vv_core::Id> {
    let want: Vec<String> = words_of(words).into_iter().filter(|w| !is_stop(w)).collect();
    p.media
        .iter()
        .filter(|m| m.kind == MediaKind::Image && m.waiting.is_none())
        .map(|m| {
            let has = words_of(&format!("{} {}", m.name.replace(['_', '-', '.'], " "), m.tags.join(" ")));
            (want.iter().filter(|w| has.contains(w)).count(), m.id)
        })
        .filter(|(n, _)| *n > 0 && *n * 2 >= want.len())
        .max_by_key(|(n, id)| (*n, std::cmp::Reverse(*id)))
        .map(|(_, id)| id)
}

struct Writer<'a> {
    project: &'a Project,
    out: Script,
    /// A picture, map or heading of a list that waits for the words that go with it.
    held: Option<(Body, String)>,
}

impl Writer<'_> {
    fn open(&mut self, name: &str) {
        self.settle();
        self.out.scenes.push(SceneCard { name: name.trim_end_matches(['.', ':']).to_string(), ..Default::default() });
    }

    fn shot(&mut self, text: String, say: String, body: Body, prompt: String) {
        if self.out.scenes.is_empty() {
            self.open("");
        }
        let s = self.out.scenes.last_mut().unwrap();
        if s.name.is_empty() {
            s.name = shorten(if text.is_empty() { &prompt } else { &text }, 40).trim_end_matches(['.', ',', ':']).to_string();
        }
        s.words.push(Said { text: say, ..Default::default() });
        s.shots.push(ShotCard { text, body: Some(body), prompt, ..Default::default() });
    }

    /// A picture without words still gets its card.
    fn settle(&mut self) {
        if let Some((body, prompt)) = self.held.take() {
            let text = match &body {
                Body::Map { places } => places.join(", "),
                _ => String::new(),
            };
            self.shot(text.clone(), text, body, prompt);
        }
    }

    fn sentence(&mut self, s: &str, last: bool) {
        if let Some((body, prompt)) = self.held.take() {
            let mut parts = breathe(s).into_iter();
            self.out.split += usize::from(parts.len() > 1);
            let first = parts.next().unwrap_or_default();
            self.shot(first.clone(), first, body, prompt);
            parts.for_each(|p| self.shot(p.clone(), p, Body::Statement, String::new()));
            return;
        }
        if last && let Some((call, handle)) = ending(s) {
            return self.shot(s.into(), s.into(), Body::End { call, handle }, String::new());
        }
        if let Some((left, right)) = versus(s) {
            return self.shot(s.into(), s.replace(" vs. ", " versus ").replace(" vs ", " versus "), Body::Compare { left, right }, String::new());
        }
        // A few words at the very end close the film.
        if last && self.out.scenes.iter().any(|s| !s.shots.is_empty()) && s.split_whitespace().count() <= 5 && !s.contains(|c: char| c.is_ascii_digit()) {
            return self.shot(s.into(), s.into(), Body::End { call: s.into(), handle: String::new() }, String::new());
        }
        let parts = breathe(s);
        self.out.split += usize::from(parts.len() > 1);
        for p in parts {
            let body = number(&p).map_or(Body::Statement, |(value, label)| Body::Number { value, label });
            self.shot(p.clone(), p, body, String::new());
        }
    }
}

/// Scene cards from a script: a heading or an empty line starts a scene, and every sentence gets a card.
pub(crate) fn write(project: &Project, script: &str) -> Script {
    let mut w = Writer { project, out: Script { scenes: vec![], split: 0, missing: 0 }, held: None };
    let list = blocks(script);
    let last_text = list.iter().rposition(|b| !matches!(b, Block::Gap | Block::Head(_)));
    let headed = list.iter().any(|b| matches!(b, Block::Head(_)));
    let mut fresh = true;
    let mut i = 0;
    while i < list.len() {
        match &list[i] {
            // With headings, empty lines are only air.
            Block::Gap => fresh |= !headed && !matches!(list.get(i + 1), Some(Block::Items(_) | Block::Steps(_))),
            Block::Head(h) => {
                w.open(h);
                fresh = false;
            }
            b => {
                if std::mem::take(&mut fresh) || w.out.scenes.is_empty() {
                    w.open("");
                }
                match b {
                    Block::Picture(words) => {
                        w.settle();
                        let media = picture(w.project, words);
                        w.out.missing += usize::from(media.is_none());
                        w.held = Some((Body::Picture { media, crop: None }, words.trim_end_matches('.').to_string()));
                    }
                    Block::Map(places) => {
                        w.settle();
                        w.held = Some((Body::Map { places: places.clone() }, String::new()));
                    }
                    Block::Quote(q) => {
                        w.settle();
                        let (text, who) = quote(q);
                        w.shot(text.clone(), text, Body::Quote { who }, String::new());
                    }
                    Block::Steps(steps) => {
                        w.settle();
                        for (n, s) in steps.iter().enumerate() {
                            w.shot(s.clone(), s.clone(), Body::Step { n: n as u32 + 1 }, String::new());
                        }
                    }
                    Block::Items(items) => {
                        w.settle();
                        list_card(&mut w, String::new(), items);
                    }
                    Block::Text(t) => {
                        let all = sentences(t);
                        let next = list[i + 1..].iter().find(|b| !matches!(b, Block::Gap));
                        for (k, s) in all.iter().enumerate() {
                            let end = k + 1 == all.len();
                            if end
                                && s.ends_with(':')
                                && let Some(Block::Items(items)) = next
                            {
                                w.settle();
                                list_card(&mut w, s.trim_end_matches(':').into(), items);
                                while !matches!(list[i], Block::Items(_)) {
                                    i += 1;
                                }
                                break;
                            }
                            w.sentence(s, end && last_text == Some(i));
                        }
                    }
                    Block::Head(_) | Block::Gap => {}
                }
            }
        }
        i += 1;
    }
    w.settle();
    w.out.scenes.retain(|s| !s.shots.is_empty());
    w.out
}

/// Up to five points on a card. More go on to the next.
fn list_card(w: &mut Writer, title: String, items: &[String]) {
    if let Some(c) = chart(&title, items) {
        return w.shot(title.clone(), title, Body::Chart { chart: c }, String::new());
    }
    let parts = items.len().div_ceil(5).max(1);
    for group in items.chunks(items.len().div_ceil(parts).max(1)) {
        let mut say: Vec<String> = vec![];
        if !title.is_empty() {
            say.push(format!("{title}:"));
        }
        say.extend(group.iter().map(|i| if ends_sentence(i) { i.clone() } else { format!("{}.", i.trim_end_matches([',', ';'])) }));
        w.shot(title.clone(), say.join(" "), Body::List { items: group.iter().map(|i| i.trim_end_matches(['.', ',', ';']).to_string()).collect() }, String::new());
    }
}

/// What a voice says over each shot of a card. No word of the narration is dropped.
pub(crate) fn lines(card: &SceneCard) -> Vec<String> {
    let n = card.shots.len();
    let said: Vec<&Said> = card.words.iter().filter(|w| w.how == How::Narration && !w.text.trim().is_empty()).collect();
    if n == 0 {
        return vec![];
    }
    if card.words.is_empty() {
        return card.shots.iter().map(shown).collect();
    }
    if card.words.len() == n {
        return card.words.iter().map(|w| if w.how == How::Narration { w.text.trim().to_string() } else { String::new() }).collect();
    }
    let has: Vec<Vec<String>> = card.shots.iter().map(|s| words_of(&shown(s))).collect();
    let mut out = vec![String::new(); n];
    let mut at = 0;
    for s in said.iter().flat_map(|w| sentences(&w.text)) {
        let want: Vec<String> = words_of(&s).into_iter().filter(|w| !is_stop(w)).collect();
        let score = |k: usize| want.iter().filter(|w| has[k].contains(w)).count();
        at = (at..n).max_by_key(|k| (score(*k), std::cmp::Reverse(*k))).unwrap_or(at);
        if !out[at].is_empty() {
            out[at].push(' ');
        }
        out[at].push_str(&s);
    }
    out
}

/// Every word that a card shows.
pub(crate) fn shown(s: &ShotCard) -> String {
    let t = s.text.trim();
    let with = |more: String| if t.is_empty() { more } else { format!("{t} {more}") };
    match &s.body {
        Some(Body::List { items }) => with(items.join(". ")),
        Some(Body::Number { value, label }) if t.is_empty() => format!("{value} {label}"),
        Some(Body::Quote { who }) => with(who.clone()),
        Some(Body::Compare { left, right }) if t.is_empty() => format!("{left}. {right}"),
        Some(Body::Chart { chart }) if t.is_empty() => chart.title.clone(),
        Some(Body::Map { places }) if t.is_empty() => places.join(", "),
        Some(Body::End { call, handle }) if t.is_empty() => format!("{call} {handle}"),
        _ => t.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_is_cut_up_and_nothing_is_lost() {
        let p = Project::new("x");
        let text = "# Why it matters\nBees visit two million flowers for one jar. \"They never stop,\" says Ana Ruiz\n\nPicture: a hive in spring\nThe hive wakes when the days get longer and the first flowers open near the river, which is early in March.\n\n# The numbers\nOne colony holds 50,000 bees.\nWhat they bring home:\n- Nectar\n- Pollen\n- Water\n\n1. Find a flower\n2. Drink\n\nWild vs kept\n\nVisit vo.uy";
        let s = write(&p, text);
        let shots: Vec<&ShotCard> = s.scenes.iter().flat_map(|s| &s.shots).collect();
        let kinds: Vec<String> = shots.iter().map(|s| serde_json::to_value(&s.body).unwrap()["is"].as_str().unwrap().to_string()).collect();
        assert_eq!(kinds, ["statement", "statement", "picture", "statement", "number", "list", "step", "step", "compare", "end"], "{shots:#?}");
        assert_eq!((s.split, s.missing, s.scenes.len()), (1, 1, 2));
        let all = words_of(&shots.iter().map(|s| format!("{} {}", s.text, shown(s))).collect::<Vec<_>>().join(" "));
        for w in words_of("Bees visit flowers jar never stop Ana Ruiz hive wakes March colony 50,000 Nectar Water Drink kept vo.uy") {
            assert!(all.contains(&w), "{w} is lost");
        }
    }

    #[test]
    fn numbers_and_ends_are_read_with_care() {
        assert_eq!(number("More than 12,400 people came."), Some(("12,400".into(), "people came".into())));
        assert_eq!(number("It grew by 40 percent in a year."), Some(("40%".into(), "in a year".into())));
        assert_eq!(number("It opened in 1962."), None);
        assert_eq!(number("From 10 to 20 people."), None);
        assert_eq!(ending("Try it at vo.uy."), Some(("Try it".into(), "vo.uy".into())));
        assert_eq!(ending("The river is quiet again."), None);
    }
}
