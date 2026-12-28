//! The words of one transcript in a form that is quick to search, and the places where it can be cut.

use super::text;
use std::collections::HashMap;
use vv_core::{Transcript, Word};

const MAGIC: &[u8; 8] = b"VVWORDS1";
/// Longest part that is left whole, in seconds. Longer ones are cut at their best pause.
pub(super) const LONGEST: f64 = 15.0;

/// Every word of a transcript with the places where it is said. It is kept in the cache folder, because reading a hundred
/// hours of words anew takes longer than reading this.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    /// Distinct words without their endings.
    pub(super) terms: Vec<Box<str>>,
    /// End of the places of each term in `places`.
    ends: Vec<u32>,
    places: Vec<u32>,
    /// The word each place belongs to. Empty when every word is one place, which only scripts without spaces and joined words break.
    words: Vec<u32>,
    /// First word of every part that can stand alone: a sentence, or a stretch between two pauses.
    parts: Vec<u32>,
    count: u32,
}

impl Page {
    pub fn read(t: &Transcript) -> Page {
        let mut ids: HashMap<String, u32> = HashMap::new();
        // The same word comes again and again, so its form is worked out once.
        let mut known: HashMap<&str, Vec<u32>> = HashMap::new();
        let (mut terms, mut at): (Vec<Box<str>>, Vec<Vec<u32>>) = (vec![], vec![]);
        let (mut words, mut place, mut even) = (Vec::with_capacity(t.words.len()), 0u32, true);
        for (i, w) in t.words.iter().enumerate() {
            let own = known.entry(&w.text).or_insert_with(|| {
                text::split(&w.text)
                    .map(|p| {
                        let s = text::stem(p);
                        *ids.entry(s).or_insert_with_key(|s| {
                            terms.push(s.as_str().into());
                            at.push(vec![]);
                            terms.len() as u32 - 1
                        })
                    })
                    .collect()
            });
            even &= own.len() == 1;
            for id in own {
                at[*id as usize].push(place);
                words.push(i as u32);
                place += 1;
            }
        }
        let mut ends = Vec::with_capacity(at.len());
        let mut places = Vec::with_capacity(place as usize);
        for p in at {
            places.extend(p);
            ends.push(places.len() as u32);
        }
        if even {
            words = vec![];
        }
        Page { terms, ends, places, words, parts: parts(&t.words), count: t.words.len() as u32 }
    }

    /// The places of a term, in order.
    pub(super) fn places(&self, term: u32) -> &[u32] {
        let i = term as usize;
        let from = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.places[from as usize..self.ends[i] as usize]
    }

    /// The word at a place.
    pub(super) fn word(&self, place: u32) -> u32 {
        self.words.get(place as usize).copied().unwrap_or(place)
    }

    pub(super) fn part_of(&self, word: u32) -> u32 {
        (self.parts.partition_point(|p| *p <= word).max(1) - 1) as u32
    }

    /// First and last word of a part.
    pub(super) fn span(&self, part: u32) -> (usize, usize) {
        let i = part as usize;
        (self.parts[i] as usize, self.parts.get(i + 1).copied().unwrap_or(self.count).max(1) as usize - 1)
    }

    /// Number of words.
    pub fn len(&self) -> usize {
        self.count as usize
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut d = MAGIC.to_vec();
        let mut num = |v: usize| d.extend((v as u32).to_le_bytes());
        for n in [self.count as usize, self.terms.len(), self.places.len(), self.words.len(), self.parts.len()] {
            num(n);
        }
        self.terms.iter().for_each(|t| num(t.len()));
        [&self.ends, &self.places, &self.words, &self.parts].into_iter().flatten().for_each(|v| num(*v as usize));
        self.terms.iter().for_each(|t| d.extend(t.as_bytes()));
        d
    }

    /// None when the bytes are damaged or were written by another version.
    pub fn from_bytes(d: &[u8]) -> Option<Page> {
        let mut d = d.strip_prefix(MAGIC)?;
        let mut list = |n: usize| -> Option<Vec<u32>> {
            let (a, b) = d.split_at_checked(n.checked_mul(4)?)?;
            d = b;
            Some(a.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
        };
        let head = list(5)?;
        let [count, terms, places, words, parts] = head[..] else { return None };
        let sizes = list(terms as usize)?;
        let (ends, places, words, parts) = (list(terms as usize)?, list(places as usize)?, list(words as usize)?, list(parts as usize)?);
        let mut left = std::str::from_utf8(d).ok()?;
        let mut names = Vec::with_capacity(sizes.len());
        for n in sizes {
            let (a, b) = left.split_at_checked(n as usize)?;
            names.push(a.into());
            left = b;
        }
        let rising = |v: &[u32]| v.windows(2).all(|w| w[0] <= w[1]);
        let whole = ends.last().map_or(places.is_empty(), |e| *e as usize == places.len());
        let most = if words.is_empty() { count } else { words.len() as u32 };
        let sound = left.is_empty()
            && whole
            && rising(&ends)
            && parts.windows(2).all(|w| w[0] < w[1])
            && (count == 0 || parts.first() == Some(&0))
            && parts.iter().chain(&words).all(|w| *w < count)
            && places.iter().all(|p| *p < most);
        sound.then_some(Page { terms: names, ends, places, words, parts, count })
    }
}

/// A number for the words and times of a transcript, to know a kept [`Page`] by.
pub fn print(t: &Transcript) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ t.words.len() as u64;
    let mut mix = |v: u64| h = (h ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    for w in &t.words {
        let mut chunks = w.text.as_bytes().chunks_exact(8);
        for c in &mut chunks {
            mix(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let mut last = [0u8; 8];
        last[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
        mix(u64::from_le_bytes(last) ^ (w.text.len() as u64) << 56);
        mix(w.start.to_bits());
        mix(w.end.to_bits());
        mix(w.speaker.len() as u64 ^ w.speaker.bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64)));
    }
    h
}

/// Short forms that end with a full stop without ending a sentence.
const SHORT: &[&str] = &["mr.", "mrs.", "ms.", "dr.", "prof.", "st.", "vs.", "no.", "e.g.", "i.e.", "etc.", "sr.", "jr.", "z.b.", "bzw.", "sra.", "m.", "mme."];

/// Whether a sentence ends with this word.
fn ends(w: &Word, next: &Word) -> bool {
    let t = w.text.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '”' | '’' | '»' | ')' | ']' | '」' | '』'));
    let small = next.text.trim_start().starts_with(char::is_lowercase);
    match t.chars().next_back() {
        Some('。' | '！' | '？' | '؟' | '۔' | '।' | '॥' | '։') => true,
        Some('!' | '?') => !small,
        Some('.' | '…') => {
            let low = t.to_lowercase();
            // One letter and a full stop is a name such as "J. Smith".
            !small && !SHORT.contains(&low.as_str()) && !(low.chars().count() == 2 && low.starts_with(char::is_alphabetic))
        }
        _ => false,
    }
}

/// First word of every part that can be played alone.
fn parts(words: &[Word]) -> Vec<u32> {
    if words.is_empty() {
        return vec![];
    }
    let gap = |i: usize| words[i].start - words[i - 1].end;
    let stops: Vec<bool> = (0..words.len()).map(|i| i > 0 && ends(&words[i - 1], &words[i])).collect();
    // With full stops a pause inside a sentence is only a breath. Without any, pauses are all there is.
    let dotted = stops.iter().filter(|s| **s).count() * 40 > words.len();
    let pause = if dotted { 1.6 } else { 0.5 };
    let mut out = vec![0];
    let mut from = 0;
    for i in 1..=words.len() {
        let turn = i < words.len() && (stops[i] || gap(i) >= pause || words[i].speaker != words[i - 1].speaker);
        if turn || i == words.len() {
            halve(words, from, i, &mut out);
            if i < words.len() {
                out.push(i as u32);
            }
            from = i;
        }
    }
    out
}

/// Cuts words `from..to` where the longest breath is, until no part is longer than [`LONGEST`].
fn halve(words: &[Word], from: usize, to: usize, out: &mut Vec<u32>) {
    let mut todo = vec![(from, to)];
    let mut cuts = vec![];
    while let Some((a, b)) = todo.pop() {
        let (start, long) = (words[a].start, words[b - 1].end - words[a].start);
        if long <= LONGEST || b - a < 4 {
            continue;
        }
        let worth = |i: usize| {
            let comma = words[i - 1].text.trim_end().ends_with([',', ';', ':', '،', '、', '，', '–', '—']);
            let side = (words[i].start - start).min(words[b - 1].end - words[i].start);
            let gap = (words[i].start - words[i - 1].end).clamp(0.0, 1.5);
            gap + if comma { 0.35 } else { 0.0 } + 0.3 * (side / long) - if side < 2.0 { 2.0 } else { 0.0 }
        };
        let Some(cut) = (a + 1..b).max_by(|x, y| worth(*x).total_cmp(&worth(*y))) else { continue };
        cuts.push(cut as u32);
        todo.extend([(a, cut), (cut, b)]);
    }
    cuts.sort_unstable();
    out.extend(cuts);
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Words of 0.4 s, half a second apart. "|" adds a pause of a second.
    pub(in crate::search) fn said(text: &str) -> Transcript {
        let mut t = 0.0;
        let mut words = vec![];
        for w in text.split(' ') {
            if w == "|" {
                t += 1.0;
                continue;
            }
            words.push(Word { text: w.into(), start: t, end: t + 0.4, confidence: 1.0, speaker: String::new() });
            t += 0.5;
        }
        Transcript { language: "en".into(), words, engine: String::new() }
    }

    fn cut(text: &str) -> Vec<String> {
        let t = said(text);
        let p = Page::read(&t);
        (0..p.parts.len() as u32)
            .map(|i| {
                let (a, b) = p.span(i);
                t.words[a..=b].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
            })
            .collect()
    }

    #[test]
    fn parts_are_whole_sentences() {
        assert_eq!(cut("We lost the harbour. Dr. Bell knew it | too. Why? \"Go!\" she said."), ["We lost the harbour.", "Dr. Bell knew it too.", "Why?", "\"Go!\" she said."]);
        assert_eq!(cut("我们 失去了 港口。 为什么？ 走"), ["我们 失去了 港口。", "为什么？", "走"]);
        assert_eq!(cut("فقدنا الميناء. لماذا؟ نعم"), ["فقدنا الميناء.", "لماذا؟", "نعم"]);
    }

    #[test]
    fn without_full_stops_pauses_count() {
        assert_eq!(cut("so we lost it | and then they came | back"), ["so we lost it", "and then they came", "back"]);
        let long = vec!["word"; 90].join(" ") + " | " + &vec!["more"; 20].join(" ");
        let t = said(&long);
        let p = Page::read(&t);
        assert!((0..p.parts.len() as u32).all(|i| {
            let (a, b) = p.span(i);
            t.words[b].end - t.words[a].start <= LONGEST
        }));
    }

    #[test]
    fn pages_round_trip_and_damage_is_seen() {
        let t = said("We lost the harbour. The well-known harbour | 港口 lost.");
        let p = Page::read(&t);
        let d = p.to_bytes();
        assert_eq!(Page::from_bytes(&d), Some(p.clone()));
        assert_eq!(p.len(), t.words.len());
        for i in 0..d.len() {
            assert!(Page::from_bytes(&d[..i]).is_none());
            let mut x = d.clone();
            x[i] ^= 0x55;
            // Whatever is read must be safe to use.
            if let Some(q) = Page::from_bytes(&x) {
                for term in 0..q.terms.len() as u32 {
                    q.places(term).iter().for_each(|at| _ = q.span(q.part_of(q.word(*at))));
                }
            }
        }
        let mut u = t.clone();
        u.words[3].start += 0.1;
        assert!(print(&t) == print(&t.clone()) && print(&t) != print(&u));
    }
}
