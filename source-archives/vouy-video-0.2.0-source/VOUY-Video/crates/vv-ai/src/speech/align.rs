//! Word edges from loudness, and lining up a known text with its recording.

use super::vad;
use vv_core::{Transcript, Word};

/// Loudness steps per second.
const PER_SECOND: f64 = 100.0;

/// Loudness over time in dB, and the line between speech and background.
pub(super) struct Level {
    db: Vec<f32>,
    line: f32,
}

impl Level {
    pub fn of(mono: &[f32]) -> Level {
        const HOP: usize = 160;
        let mut db: Vec<f32> = (0..mono.len().div_ceil(HOP))
            .map(|i| {
                let w = &mono[(i * HOP).saturating_sub(HOP / 2)..((i + 1) * HOP + HOP / 2).min(mono.len())];
                10.0 * (w.iter().map(|s| s * s).sum::<f32>() / w.len().max(1) as f32 + 1e-10).log10()
            })
            .collect();
        if db.is_empty() {
            db.push(-100.0);
        }
        let mut sorted = db.clone();
        sorted.sort_unstable_by(f32::total_cmp);
        let at = |p: f32| sorted[((sorted.len() - 1) as f32 * p) as usize];
        let (floor, top) = (at(0.05), at(0.92));
        Level { line: (floor + (top - floor) * 0.3).max(top - 32.0).max(floor + 3.0).min(top - 6.0), db }
    }

    fn step(t: f64) -> usize {
        (t * PER_SECOND).max(0.0) as usize
    }

    fn loud(&self, i: usize) -> bool {
        self.db.get(i).is_some_and(|v| *v > self.line)
    }

    /// The longest silence with sound on both sides, when it is longer than those that belong to consonants.
    fn hole(&self, from: f64, to: f64) -> Option<(f64, f64)> {
        const LEAST: usize = 18;
        let (mut last, mut best) = (None, None);
        for k in (Level::step(from)..Level::step(to)).filter(|k| self.loud(*k)) {
            if let Some(l) = last
                && k - l > LEAST.max(best.map_or(0, |(a, b)| b - a))
            {
                best = Some((l, k));
            }
            last = Some(k);
        }
        best.map(|(a, b): (usize, usize)| ((a + 1) as f64 / PER_SECOND, b as f64 / PER_SECOND))
    }
}

/// Moves word edges off silence and out to the start and end of the sound, and removes overlaps.
pub(super) fn settle(words: &mut [Word], level: &Level, parts: &[[f64; 2]]) {
    const SHORT: f64 = 0.04;
    let n = words.len();
    for i in 0..n {
        let floor = if i > 0 { words[i - 1].end } else { 0.0 };
        let next = words.get(i + 1).map_or(f64::INFINITY, |w| w.start);
        let w = &mut words[i];
        w.start = w.start.max(floor);
        w.end = w.end.max(w.start + SHORT);
        let (a, b) = (Level::step(w.start), Level::step(w.end));
        // Silence before the word belongs to the pause.
        if !level.loud(a)
            && let Some(k) = (a..b).find(|k| level.loud(*k) && level.loud(k + 1))
        {
            w.start = (k as f64 / PER_SECOND - 0.02).max(w.start);
        } else if level.loud(a) {
            let limit = Level::step((w.start - 0.18).max(floor));
            let k = (limit..a).rev().take_while(|k| level.loud(*k)).last().unwrap_or(a);
            // Only when the sound clearly starts there. Otherwise it is the end of the word before.
            if k > limit || floor + 0.2 < w.start {
                w.start = (k as f64 / PER_SECOND).max(floor);
            }
        }
        let (a, b) = (Level::step(w.start), Level::step(w.end));
        if !level.loud(b) {
            let k = (a + 3..b).rev().find(|k| level.loud(*k)).unwrap_or(b);
            w.end = ((k + 2) as f64 / PER_SECOND).min(w.end);
        } else if next - w.end > 0.03 {
            let limit = Level::step((w.end + 0.25).min(next));
            let k = (b..limit).take_while(|k| level.loud(*k)).last().unwrap_or(b);
            w.end = ((k + 1) as f64 / PER_SECOND).min(next);
        }
        if w.end - w.start < SHORT {
            w.end = w.start + SHORT;
        }
        if i + 1 < n && words[i + 1].start < words[i].end {
            let middle = words[i].end;
            words[i + 1].start = middle;
        }
    }
    // A pause inside a word belongs between two words.
    for i in 0..n {
        let Some((a, b)) = level.hole(words[i].start, words[i].end) else { continue };
        if a - words[i].start >= words[i].end - b {
            if i + 1 < n && words[i + 1].start - words[i].end < 0.03 {
                words[i + 1].start = b;
            }
            words[i].end = a;
        } else {
            if i > 0 && words[i].start - words[i - 1].end < 0.03 {
                words[i - 1].end = a;
            }
            words[i].start = b;
        }
    }
    // A word cannot last much longer than the speech it lies in.
    for w in words {
        if w.end - w.start > 1.2
            && let Some(p) = parts.iter().find(|p| p[0] < w.end && p[1] > w.start)
        {
            w.start = w.start.max(p[0].min(w.end - SHORT));
            w.end = w.end.min(p[1].max(w.start + SHORT));
        }
    }
}

/// About how many syllables a written word has when it is read out.
fn syllables(word: &str) -> f64 {
    let mut n = 0;
    let mut was = false;
    let mut digits = 0.0;
    let letters: Vec<char> = word.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    for c in &letters {
        if c.is_numeric() {
            digits += if *c == '0' { 1.6 } else { 1.4 };
        }
        let vowel = matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'à'..='æ' | 'è'..='ï' | 'ò'..='ö' | 'ø' | 'ù'..='ý' | 'ÿ');
        n += (vowel && !was) as usize;
        was = vowel;
    }
    let text: String = letters.iter().collect();
    if n > 1 && text.ends_with('e') && !text.ends_with("le") && !text.ends_with("ee")
        || n > 1 && text.ends_with("ed") && !text.ends_with("ted") && !text.ends_with("ded")
    {
        n -= 1;
    }
    // Other scripts have about one syllable per letter.
    let other = letters.iter().filter(|c| !c.is_numeric() && !matches!(c, '\0'..='\u{24f}')).count();
    (n.max(other) as f64 + digits).max(if letters.is_empty() { 0.0 } else { 1.0 })
}

/// How long a word takes to say, compared with others. Consonants take time too.
fn weight(word: &str) -> f64 {
    let letters = word.chars().filter(|c| c.is_alphanumeric()).count() as f64;
    syllables(word) * 0.7 + letters * 0.12
}

/// How likely a pause is after a word.
fn stop(word: &str) -> f64 {
    let t = word.trim_end_matches(['"', '\'', '”', '’', ')', ']']);
    if t.ends_with(['.', '!', '?', '…', '。', '！', '？', '؟', '۔', '।']) {
        1.0
    } else if t.ends_with([',', ';', ':', '—', '–', '、', '，', '،', '؛']) {
        0.6
    } else {
        0.0
    }
}

struct Pause {
    /// Seconds of speech before it.
    at: f64,
    length: f64,
}

/// Runs of sound with short holes closed.
fn sounding(mono: &[f32]) -> Vec<[f64; 2]> {
    let level = Level::of(mono);
    let chances = vad::chances(mono);
    let speech = |i: usize| chances.get(i * 160 / vad::STEP).is_some_and(|c| *c > 0.15);
    let mut runs: Vec<[f64; 2]> = vec![];
    for i in 0..level.db.len() {
        if !(level.loud(i) && speech(i)) {
            continue;
        }
        let (a, b) = (i as f64 / PER_SECOND, (i + 1) as f64 / PER_SECOND);
        match runs.last_mut() {
            Some(r) if a - r[1] < 0.11 => r[1] = b,
            _ => runs.push([a, b]),
        }
    }
    runs.retain(|r| r[1] - r[0] >= 0.06);
    runs
}

/// Gives every word of a script its time. Sentences are pinned to pauses, words share the sound between two pins.
pub(super) fn script(mono: &[f32], text: &str) -> Transcript {
    let list: Vec<&str> = text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).collect();
    let engine = "script".to_owned();
    if list.is_empty() || mono.is_empty() {
        return Transcript { language: String::new(), words: vec![], engine };
    }
    let mut runs = sounding(mono);
    if runs.is_empty() {
        runs.push([0.0, mono.len() as f64 / 16000.0]);
    }
    let speech: f64 = runs.iter().map(|r| r[1] - r[0]).sum();
    let mut pauses = vec![Pause { at: 0.0, length: 1.0 }];
    let mut at = 0.0;
    for (i, r) in runs.iter().enumerate() {
        at += r[1] - r[0];
        pauses.push(Pause { at, length: runs.get(i + 1).map_or(1.0, |n| n[0] - r[1]) });
    }
    let mut sums = vec![0.0];
    for w in &list {
        sums.push(sums[sums.len() - 1] + weight(w));
    }
    let k = speech / sums[list.len()].max(1e-6);
    sums.iter_mut().for_each(|s| *s *= k);
    let pins = pin(&list, &sums, &pauses);

    // Seconds of speech to real seconds. At a pause `late` picks the far side.
    let real = |s: f64, late: bool| -> f64 {
        let mut left = s;
        for (i, r) in runs.iter().enumerate() {
            let d = r[1] - r[0];
            if left < d - 1e-9 || left <= d + 1e-9 && (!late || i + 1 == runs.len()) {
                return r[0] + left.clamp(0.0, d);
            }
            left -= d;
        }
        runs[runs.len() - 1][1]
    };
    let level = Level::of(mono);
    let mut words = vec![];
    for p in pins.windows(2) {
        let ((i, a), (j, b)) = (p[0], p[1]);
        let (from, to) = (pauses[a].at, pauses[b].at);
        let (w0, w1) = (sums[i], sums[j]);
        let expected = (w1 - w0).max(1e-6);
        let scale = (to - from) / expected;
        let sure = (1.0 - (scale.max(1e-3).ln().abs() * 0.9)).clamp(0.2, 0.95) as f32;
        let mut edges: Vec<f64> = (i..=j).map(|w| from + (sums[w] - w0) * scale).collect();
        // Words meet where the sound dips.
        for e in 1..edges.len() - 1 {
            let t = real(edges[e], false);
            let room = ((edges[e + 1] - edges[e]).min(edges[e] - edges[e - 1]) * 0.35).min(0.09);
            let (lo, hi) = (Level::step(t - room), Level::step(t + room));
            let here = level.db.get(Level::step(t)).copied().unwrap_or(-100.0);
            if let Some(q) = (lo..=hi).filter(|q| *q < level.db.len()).min_by(|x, y| level.db[*x].total_cmp(&level.db[*y]))
                && level.db[q] < here - 3.0
            {
                edges[e] += q as f64 / PER_SECOND - t;
            }
        }
        for (n, w) in (i..j).enumerate() {
            let (start, end) = (real(edges[n], true), real(edges[n + 1], false));
            words.push(Word { text: list[w].into(), start, end: end.max(start + 0.02), confidence: sure, speaker: String::new() });
        }
    }
    for i in 1..words.len() {
        if words[i].start < words[i - 1].end {
            let t = words[i].start.max(words[i - 1].start + 0.01);
            words[i - 1].end = t;
            words[i].start = t;
            words[i].end = words[i].end.max(t + 0.01);
        }
    }
    Transcript { language: String::new(), words, engine }
}

/// Pairs places between words with pauses, so that every stretch has about the length its words need.
fn pin(list: &[&str], sums: &[f64], pauses: &[Pause]) -> Vec<(usize, usize)> {
    let (n, m) = (list.len(), pauses.len() - 1);
    let stops: Vec<f64> = list.iter().map(|w| stop(w)).collect();
    // Cost of passing the end of a sentence without a pause, summed.
    let mut passed = vec![0.0; n + 1];
    for i in 0..n {
        passed[i + 1] = passed[i] + stops[i] * stops[i] * 1.6;
    }
    let mut skipped = vec![0.0; m + 2];
    for j in 0..=m {
        skipped[j + 1] = skipped[j] + 0.6 + (pauses[j].length * 6.0).min(12.0);
    }
    let reach = |i: usize, j: usize| (sums[i] - pauses[j].at).abs() < 4.0 + pauses[j].at.min(pauses[m].at - pauses[j].at) * 0.12;
    // By pause: places between words with their cost and where they came from.
    let mut best: Vec<Vec<(usize, f64, usize, usize)>> = vec![vec![(0, 0.0, 0, 0)]];
    for j in 1..=m {
        let mut row = vec![];
        for i in 1..=n {
            if (i == n) != (j == m) && !(i == n && j == m) || !reach(i, j) && j != m {
                continue;
            }
            let place = if i == n { 0.0 } else { (1.0 - stops[i - 1]) * 1.1 / (1.0 + pauses[j].length * 2.0) };
            let mut top: Option<(f64, usize, usize)> = None;
            for q in (j.saturating_sub(8)..j).rev() {
                let skip = skipped[j] - skipped[q + 1];
                for (h, cost, _, _) in &best[q] {
                    if *h >= i {
                        continue;
                    }
                    let want = sums[i] - sums[*h];
                    let have = pauses[j].at - pauses[q].at;
                    let wide = 0.10 + 0.16 * want.sqrt() + 0.06 * want;
                    let c = cost + skip + (passed[i - 1] - passed[*h]) + ((have - want) / wide).powi(2) * 0.5 + place;
                    if top.is_none_or(|t| c < t.0) {
                        top = Some((c, *h, q));
                    }
                }
            }
            if let Some((c, h, q)) = top {
                row.push((i, c, h, q));
            }
        }
        best.push(row);
    }
    let mut out = vec![];
    let (mut i, mut j) = (n, m);
    while j > 0 {
        out.push((i, j));
        let Some((_, _, h, q)) = best[j].iter().find(|r| r.0 == i) else {
            // Too far from the script for pins. The words then share all of the sound.
            return vec![(0, 0), (n, m)];
        };
        (i, j) = (*h, *q);
    }
    out.push((0, 0));
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_syllables() {
        for (w, n) in [("the", 1.0), ("country,", 2.0), ("made", 1.0), ("beautiful", 3.0), ("little", 2.0), ("walked", 1.0), ("wanted", 2.0)] {
            assert_eq!(syllables(w), n, "{w}");
        }
        assert!(syllables("1998") > 4.0);
    }

    #[test]
    fn puts_pauses_between_words() {
        // Sound at 0 to 0.5 and 1.0 to 1.5 seconds.
        let sound: Vec<f32> = (0..24000).map(|i| if (8000..16000).contains(&i) { 0.0 } else { (i as f32 * 0.3).sin() * 0.3 }).collect();
        let word = |t: &str, start, end| Word { text: t.into(), start, end, confidence: 1.0, speaker: String::new() };
        let mut words = [word("you", 0.0, 1.1), word("ask", 1.1, 1.5)];
        settle(&mut words, &Level::of(&sound), &[[0.0, 1.5]]);
        assert!((words[0].end - 0.5).abs() < 0.03 && (words[1].start - 1.0).abs() < 0.03, "{words:?}");
    }

    #[test]
    fn pins_sentences_to_pauses() {
        let list = ["One", "two", "three.", "Four", "five", "six", "seven.", "Eight."];
        let mut sums = vec![0.0];
        for i in 0..8 {
            sums.push((i + 1) as f64 * 0.5);
        }
        let pauses = [(0.0, 1.0), (1.6, 0.6), (2.3, 0.12), (3.4, 0.5), (4.0, 1.0)].map(|(at, length)| Pause { at, length });
        let p = pin(&list, &sums, &pauses);
        assert!(p.contains(&(3, 1)) && p.contains(&(7, 3)) && p.first() == Some(&(0, 0)) && p.last() == Some(&(8, 4)), "{p:?}");
    }
}
