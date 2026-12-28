//! SRT, WebVTT, ASS and plain text subtitles.

use crate::look::{self, caption_text};
use crate::notes::{Notes, count};
use crate::{InterchangeError, Report, Result};
use std::collections::HashMap;
use vv_core::captions::{LineRules, fit_words, lines};
use vv_core::edit::CaptionLine;
use vv_core::*;

/// ASS measures type by line height, we measure it by the letter body.
const ASS_SIZE: f64 = 1.2;
/// Overlaps shorter than this are sloppy timing, not two people talking.
const SLOPPY: f64 = 0.12;
const LETTERS_PER_SECOND: f64 = 15.0;
const MAX_SECONDS: f64 = 48.0 * 3600.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Srt,
    Vtt,
    Ass,
    Text,
}

impl Kind {
    fn of(extension: &str) -> Result<Kind> {
        Ok(match extension.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "srt" | "sbv" => Kind::Srt,
            "vtt" | "webvtt" => Kind::Vtt,
            "ass" | "ssa" => Kind::Ass,
            "txt" | "text" | "md" | "lrc" => Kind::Text,
            other => {
                return Err(InterchangeError::Unsupported(format!(
                    "VOUY cannot use '{}' for captions. Use srt, vtt, ass or txt.",
                    other.chars().take(20).collect::<String>()
                )));
            }
        })
    }

    /// Files often carry the wrong extension.
    fn sniff(self, text: &str) -> Kind {
        let head = text.trim_start();
        if head.starts_with("WEBVTT") {
            Kind::Vtt
        } else if head.get(..13).is_some_and(|h| h.eq_ignore_ascii_case("[Script Info]")) || text.contains("\nDialogue:") && text.contains("[Events]") {
            Kind::Ass
        } else if self != Kind::Srt && text.lines().any(|l| span(l).is_some()) {
            if self == Kind::Vtt { Kind::Vtt } else { Kind::Srt }
        } else {
            self
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Srt => "SRT",
            Kind::Vtt => "WebVTT",
            Kind::Ass => "ASS",
            Kind::Text => "text",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Cue {
    start: f64,
    end: f64,
    text: String,
    /// Seconds from the start of the cue.
    words: Vec<Word>,
}

pub fn read(text: &str, extension: &str, rate: Rate) -> Result<Vec<CaptionLine>> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let kind = Kind::of(extension)?.sniff(&text);
    let cues = match kind {
        Kind::Srt => srt(&text),
        Kind::Vtt => vtt(&text),
        Kind::Ass => ass(&text),
        Kind::Text => plain(&text),
    };
    if cues.is_empty() {
        let reason = match kind {
            Kind::Text => "it has no text",
            Kind::Ass => "it has no Dialogue lines with a start, an end and text",
            _ => "it has no lines with a start, an end and text",
        };
        return Err(InterchangeError::Parse { format: kind.name(), reason: reason.into() });
    }
    Ok(separate(cues)
        .into_iter()
        .filter_map(|c| {
            let start = rate.frames(c.start);
            let duration = rate.frames(c.end) - start;
            (duration > 0).then(|| CaptionLine { start, duration, text: c.text, words: c.words })
        })
        .collect())
}

/// Turns cues that overlap into a plain row. Where two are up together their texts are stacked.
fn separate(mut cues: Vec<Cue>) -> Vec<Cue> {
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    for i in 1..cues.len() {
        let next = cues[i].start;
        let c = &mut cues[i - 1];
        if c.end > next && c.end - next <= SLOPPY && c.start < next {
            c.end = next;
        }
    }
    let mut out: Vec<Cue> = vec![];
    let mut i = 0;
    while i < cues.len() {
        // One group of cues that touch in time.
        let mut end = cues[i].end;
        let mut j = i + 1;
        while j < cues.len() && cues[j].start < end - 1e-6 {
            end = end.max(cues[j].end);
            j += 1;
        }
        let group = &cues[i..j];
        i = j;
        if group.len() == 1 {
            out.push(group[0].clone());
            continue;
        }
        let mut edges: Vec<f64> = group.iter().flat_map(|c| [c.start, c.end]).collect();
        edges.sort_by(f64::total_cmp);
        edges.dedup_by(|a, b| *a - *b < 0.02);
        let mut first = 0;
        for w in edges.windows(2) {
            let (a, b) = (w[0], w[1]);
            let mid = (a + b) / 2.0;
            while first < group.len() && group[first].end <= a {
                first += 1;
            }
            let up: Vec<&Cue> = group[first..].iter().take_while(|c| c.start < mid).filter(|c| c.end > mid).take(8).collect();
            let mut texts: Vec<&str> = vec![];
            up.iter().for_each(|c| {
                if !texts.contains(&c.text.as_str()) {
                    texts.push(&c.text)
                }
            });
            if texts.is_empty() {
                continue;
            }
            // The whole text stays up, so every word stays too, even those spoken before or after this stretch.
            let near = move |c: &Cue, t: f64| (t + c.start).clamp(a, b) - a;
            let words: Vec<Word> =
                up.iter().flat_map(|c| c.words.iter().map(move |w| Word { start: near(c, w.start), end: near(c, w.end), ..w.clone() })).collect();
            let text = texts.join("\n");
            let complete = words.len() == text.split_whitespace().count();
            out.push(Cue { start: a, end: b, text, words: if complete { words } else { vec![] } });
        }
    }
    out
}

/// `H:MM:SS,mmm`, `MM:SS.mmm` and looser forms, in seconds.
fn clock(t: &str) -> Option<f64> {
    let t = t.trim();
    let mut total = 0.0;
    let parts: Vec<&str> = t.split(':').collect();
    if parts.len() < 2 || parts.len() > 4 {
        return None;
    }
    for (i, p) in parts.iter().enumerate() {
        let p = p.trim().replace(',', ".");
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit() || b == b'.') || p.len() > 12 {
            return None;
        }
        if i == 3 {
            // Some tools write HH:MM:SS:mmm.
            total += p.parse::<f64>().ok()? / 10f64.powi(p.len() as i32);
        } else {
            total = total * 60.0 + p.parse::<f64>().ok()?;
        }
    }
    (total <= MAX_SECONDS).then_some(total)
}

/// The two times of a cue line.
fn span(line: &str) -> Option<(f64, f64)> {
    let l = line.trim();
    let first = l.bytes().next()?;
    if !first.is_ascii_digit() {
        return None;
    }
    let (a, b) = match l.split_once("-->").or_else(|| l.split_once("->")) {
        Some((a, b)) => (a, b.split_whitespace().next()?),
        None => {
            // SBV: 0:00:01.000,0:00:03.000
            let i = l.find(',').filter(|i| l[..*i].matches(':').count() >= 2 && l[i + 1..].matches(':').count() >= 2)?;
            (&l[..i], &l[i + 1..])
        }
    };
    Some((clock(a)?, clock(b)?))
}

fn entities(t: &str) -> String {
    if !t.contains('&') {
        return t.into();
    }
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let c = end.and_then(|e| {
            let name = &rest[1..e];
            Some(match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "lrm" | "rlm" => '\u{200e}',
                n => {
                    let n = n.strip_prefix('#')?;
                    let code = n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?;
                    char::from_u32(code)?
                }
            })
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn tidy(t: &str) -> String {
    t.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Removes markup. `all` treats every `<...>` as a tag, as WebVTT does.
fn untag(t: &str, all: bool) -> String {
    const TAGS: [&str; 13] = ["i", "b", "u", "s", "em", "strong", "font", "span", "c", "v", "ruby", "rt", "br"];
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find(['<', '{']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let brace = rest.starts_with('{');
        let close = rest.find(if brace { '}' } else { '>' });
        let Some(e) = close else { break };
        let inner = &rest[1..e];
        let name: String = inner.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        let tag = if brace { !all && inner.starts_with('\\') } else { all || TAGS.contains(&name.as_str()) };
        if tag {
            if name == "br" {
                out.push('\n');
            }
            rest = &rest[e + 1..];
        } else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn srt(text: &str) -> Vec<Cue> {
    let all: Vec<&str> = text.lines().collect();
    let at: Vec<(usize, (f64, f64))> = all.iter().enumerate().filter_map(|(i, l)| span(l).map(|s| (i, s))).collect();
    let number = |l: &str| !l.trim().is_empty() && l.trim().bytes().all(|b| b.is_ascii_digit());
    let numbered = at.iter().filter(|(i, _)| *i > 0 && number(all[*i - 1])).count() * 2 >= at.len();
    at.iter()
        .enumerate()
        .filter_map(|(k, (i, (start, end)))| {
            let mut stop = at.get(k + 1).map_or(all.len(), |n| n.0);
            let alone = stop < i + 3 || all[stop - 2].trim().is_empty();
            if (numbered || alone) && k + 1 < at.len() && stop > i + 1 && number(all[stop - 1]) {
                stop -= 1;
            }
            let text = tidy(&entities(&untag(&all[i + 1..stop].join("\n"), false)));
            (end > start && !text.is_empty()).then_some(Cue { start: *start, end: *end, text, words: vec![] })
        })
        .collect()
}

fn speaker(line: &str) -> Option<String> {
    let i = line.find("<v")?;
    let rest = &line[i + 2..];
    let inner = &rest[..rest.find('>')?];
    let name = inner.split_once([' ', '\t'])?.1.trim();
    (!name.is_empty()).then(|| entities(name))
}

fn vtt(text: &str) -> Vec<Cue> {
    let all: Vec<&str> = text.lines().collect();
    let mut cues = vec![];
    let mut i = 0;
    while i < all.len() {
        let Some((start, end)) = span(all[i]) else {
            i += 1;
            continue;
        };
        let from = i + 1;
        i = from;
        while i < all.len() && !all[i].is_empty() && span(all[i]).is_none() {
            i += 1;
        }
        if end < start {
            continue;
        }
        let mut body: Vec<&str> = all[from..i].to_vec();
        // Separators that hold a stray space, followed by the name of the next cue.
        if i < all.len() && !all[i].is_empty() && body.len() > 1 && body[body.len() - 2].trim().is_empty() {
            body.pop();
        }
        // Rolling captions repeat the line before. Only the line with word times is new.
        let timed = |l: &str| l.match_indices('<').any(|(k, _)| l[k + 1..].starts_with(|c: char| c.is_ascii_digit()) && l[k + 1..].contains('>'));
        if body.len() > 1
            && body.iter().any(|l| timed(l))
            && !timed(body[0])
            && cues.last().is_some_and(|c: &Cue| c.text.lines().last() == Some(tidy(&entities(&untag(body[0], true))).as_str()))
        {
            body.retain(|l| timed(l));
        }
        let raw = body.join("\n");
        if end - start < 0.02 && cues.last().is_some_and(|c: &Cue| c.text == tidy(&entities(&untag(&raw, true)))) {
            continue;
        }
        let who = speaker(&raw);
        let mut words: Vec<Word> = vec![];
        let mut t = start;
        let mut plain = String::new();
        let mut rest = raw.as_str();
        let mut inline = false;
        let push = |piece: &str, a: f64, words: &mut Vec<Word>, plain: &mut String| {
            let p = entities(&untag(piece, true));
            let joins = plain.ends_with(|c: char| !c.is_whitespace()) && p.starts_with(|c: char| !c.is_whitespace());
            for (n, w) in p.split_whitespace().enumerate() {
                match words.last_mut() {
                    Some(last) if n == 0 && joins => last.text.push_str(w),
                    _ => words.push(Word { text: w.into(), start: a - start, end: a - start, confidence: 1.0, speaker: who.clone().unwrap_or_default() }),
                }
            }
            plain.push_str(&p);
        };
        while let Some(k) = rest.match_indices('<').find(|(k, _)| rest[k + 1..].starts_with(|c: char| c.is_ascii_digit())).map(|m| m.0) {
            let Some(e) = rest[k..].find('>') else { break };
            let Some(next) = clock(&rest[k + 1..k + e]) else { break };
            push(&rest[..k], t, &mut words, &mut plain);
            t = next.clamp(start, end);
            inline = true;
            rest = &rest[k + e + 1..];
        }
        push(rest, t, &mut words, &mut plain);
        let text = tidy(&plain);
        if text.is_empty() {
            continue;
        }
        if inline {
            spread(&mut words, end - start);
        } else if who.is_some() {
            words = fit_words(&text, end - start).into_iter().map(|w| Word { speaker: who.clone().unwrap_or_default(), ..w }).collect();
        } else {
            words.clear();
        }
        cues.push(Cue { start, end, text, words });
    }
    cues
}

/// Ends each word where the next begins and shares the time of words that start together.
fn spread(words: &mut [Word], length: f64) {
    let mut i = 0;
    while i < words.len() {
        let a = words[i].start;
        let n = words[i..].iter().take_while(|w| w.start == a).count();
        let b = words.get(i + n).map_or(length, |w| w.start).max(a);
        for (k, w) in words[i..i + n].iter_mut().enumerate() {
            w.start = a + (b - a) * k as f64 / n as f64;
            w.end = a + (b - a) * (k + 1) as f64 / n as f64;
        }
        i += n;
    }
}

/// Column names of a `Format:` line.
fn columns(line: &str) -> Vec<String> {
    line.split(',').map(|c| c.trim().to_ascii_lowercase()).collect()
}

struct AssFile<'a> {
    info: HashMap<String, &'a str>,
    styles: Vec<HashMap<String, &'a str>>,
    events: Vec<HashMap<String, &'a str>>,
}

fn ass_file(text: &str) -> AssFile<'_> {
    let mut f = AssFile { info: HashMap::new(), styles: vec![], events: vec![] };
    let mut section = String::new();
    let v4: &str = "name, fontname, fontsize, primarycolour, secondarycolour, outlinecolour, backcolour, bold, italic, underline, strikeout, scalex, scaley, spacing, angle, borderstyle, outline, shadow, alignment, marginl, marginr, marginv, encoding";
    let mut style_cols = columns(v4);
    let mut event_cols = columns("layer, start, end, style, name, marginl, marginr, marginv, effect, text");
    for line in text.lines() {
        let l = line.trim_start();
        if l.starts_with('[') {
            section = l.trim().to_ascii_lowercase();
            continue;
        }
        let Some((key, value)) = l.split_once(':') else { continue };
        let row = |cols: &[String]| -> HashMap<String, &str> { cols.iter().cloned().zip(value.trim_start().splitn(cols.len(), ',')).collect() };
        match (key.trim().to_ascii_lowercase().as_str(), section.as_str()) {
            ("format", s) if s.contains("styles") => style_cols = columns(value),
            ("format", "[events]") => event_cols = columns(value),
            ("style", _) => f.styles.push(row(&style_cols)),
            ("dialogue", _) => f.events.push(row(&event_cols)),
            (k, "[script info]") => {
                f.info.insert(k.into(), value.trim());
            }
            _ => {}
        }
    }
    f
}

fn ass(text: &str) -> Vec<Cue> {
    let f = ass_file(text);
    f.events
        .iter()
        .filter_map(|e| {
            let (start, end) = (clock(e.get("start")?)?, clock(e.get("end")?)?);
            let raw = *e.get("text")?;
            // Drawn shapes are not words.
            if end <= start || raw.contains("\\p1") || raw.contains("\\p2") || raw.contains("\\p4") {
                return None;
            }
            let who = e.get("name").or(e.get("actor")).map(|n| n.trim()).unwrap_or("").to_string();
            let raw = raw.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ");
            let (mut plain, mut words, mut t, mut hold, mut timed) = (String::new(), Vec::<Word>::new(), 0.0, 0.0, false);
            let mut rest = raw.as_str();
            loop {
                let open = rest.find('{').filter(|i| rest[*i..].contains('}'));
                let piece = &rest[..open.unwrap_or(rest.len())];
                let joins = plain.ends_with(|c: char| !c.is_whitespace()) && piece.starts_with(|c: char| !c.is_whitespace());
                for (n, w) in piece.split_whitespace().enumerate() {
                    match words.last_mut() {
                        Some(last) if n == 0 && joins => {
                            last.text.push_str(w);
                            last.end = t + hold;
                        }
                        _ => words.push(Word { text: w.into(), start: t, end: t + hold, confidence: 1.0, speaker: who.clone() }),
                    }
                }
                plain.push_str(piece);
                let Some(o) = open else { break };
                let close = o + rest[o..].find('}').unwrap();
                for tag in rest[o + 1..close].split('\\').skip(1) {
                    let digits = tag.trim_start_matches(['k', 'K', 'f', 'o']);
                    let name = &tag[..tag.len() - digits.len()];
                    if matches!(name, "k" | "K" | "kf" | "ko")
                        && let Ok(cs) = digits.trim().parse::<f64>()
                    {
                        t += hold;
                        hold = (cs / 100.0).clamp(0.0, MAX_SECONDS);
                        timed = true;
                    }
                }
                rest = &rest[close + 1..];
            }
            let text = tidy(&plain);
            if text.is_empty() {
                return None;
            }
            let length = end - start;
            if timed {
                words.iter_mut().for_each(|w| (w.start, w.end) = (w.start.min(length), w.end.min(length)));
            } else if who.is_empty() {
                words.clear();
            } else {
                words = fit_words(&text, length).into_iter().map(|w| Word { speaker: who.clone(), ..w }).collect();
            }
            Some(Cue { start, end, text, words })
        })
        .collect()
}

fn reading_time(text: &str) -> f64 {
    (text.chars().count() as f64 / LETTERS_PER_SECOND).clamp(1.0, 7.0)
}

fn plain(text: &str) -> Vec<Cue> {
    let rows: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    // Transcripts and lyrics with a time in front of every line.
    let stamped = |l: &str| -> Option<(f64, String)> {
        let l = l.trim_start_matches(['[', '(']);
        let end = l.find(|c: char| !c.is_ascii_digit() && !matches!(c, ':' | '.' | ',')).unwrap_or(l.len());
        let t = clock(&l[..end])?;
        Some((t, l[end..].trim_start_matches([']', ')', ' ', '-', '\t', ':']).trim().to_string()))
    };
    let stamps: Vec<(f64, String)> = rows.iter().filter_map(|l| stamped(l)).collect();
    if stamps.len() >= 2 && stamps.len() * 10 >= rows.len() * 8 && stamps.windows(2).all(|w| w[0].0 <= w[1].0) {
        return stamps
            .iter()
            .enumerate()
            .filter(|(_, (_, t))| !t.is_empty())
            .map(|(i, (start, t))| {
                let end = stamps.get(i + 1).map_or(start + reading_time(t), |n| n.0.min(start + reading_time(t).max(4.0) * 1.5));
                Cue { start: *start, end: end.max(start + 0.02), text: t.clone(), words: vec![] }
            })
            .collect();
    }
    let rules = LineRules { max_chars: 84, max_words: 40, max_seconds: 7.0, min_seconds: 1.0, gap: 100.0 };
    let mut t = 0.0;
    let mut out = vec![];
    for row in rows {
        let row = row.split_whitespace().collect::<Vec<_>>().join(" ");
        if row.chars().count() <= rules.max_chars {
            let d = reading_time(&row);
            out.push(Cue { start: t, end: t + d, text: row, words: vec![] });
            t += d;
        } else {
            let d = row.chars().count() as f64 / LETTERS_PER_SECOND;
            for l in lines(&fit_words(&row, d), &rules) {
                out.push(Cue { start: t + l.start, end: t + l.end, text: l.text(), words: vec![] });
            }
            t += d;
        }
        if t > MAX_SECONDS {
            break;
        }
    }
    out
}

fn stamp(seconds: f64, sep: char) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as i64;
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

fn ass_stamp(seconds: f64) -> String {
    let cs = (seconds.max(0.0) * 100.0).round() as i64;
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

fn ass_color(c: [f32; 4]) -> String {
    let b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("&H{:02X}{:02X}{:02X}{:02X}", 255 - b[3], b[2], b[1], b[0])
}

fn read_ass_color(t: &str) -> Option<[f32; 4]> {
    let t = t.trim().trim_end_matches('&');
    let n = match t.strip_prefix("&H").or(t.strip_prefix("&h")) {
        Some(h) => u32::from_str_radix(h.get(h.len().saturating_sub(8)..)?, 16).ok()?,
        None => t.parse::<i64>().ok()? as u32,
    };
    let f = |s: u32| (n >> s & 255) as f32 / 255.0;
    Some([f(0), f(8), f(16), 1.0 - f(24)])
}

/// Every caption setting that applies to a clip: its own, then the track's, then the default.
struct Style<'a> {
    clip: &'a Clip,
    track: &'a Track,
}

impl Style<'_> {
    fn get(&self, key: &str) -> Value {
        let map = if self.clip.params.contains_key(key) { &self.clip.params } else { &self.track.style };
        look::fixed(map, registry::generator("caption").unwrap(), key)
    }

    fn num(&self, key: &str) -> f64 {
        self.get(key).num()
    }

    fn ass(&self, w: f64, h: f64, karaoke: bool) -> String {
        let size = self.num("size");
        let place = self.get("place").point();
        let row = if place[1] < 0.34 {
            2
        } else if place[1] < 0.66 {
            1
        } else {
            0
        };
        let col = match self.get("align").text().as_str() {
            "left" => 1,
            "right" => 3,
            _ => 2,
        };
        let half = size * ASS_SIZE / 2.0;
        let vertical = match row {
            0 => (1.0 - place[1]) * h - half,
            2 => place[1] * h - half,
            _ => 0.0,
        };
        let shift = (place[0] - 0.5) * 2.0 * w;
        let base = w * 0.05;
        let boxed = self.get("box_color").color()[3] > 0.0;
        let shadow = self.get("shadow_offset").point();
        let (main, second) = if karaoke { ("highlight_color", "color") } else { ("color", "highlight_color") };
        let back = if boxed { "box_color" } else { "shadow_color" };
        let flag = |on: bool| if on { -1 } else { 0 };
        format!(
            "{},{},{},{},{},{},{},{},0,0,100,100,{},0,{},{},{},{},{},{},{},1",
            self.get("font").text().replace(',', " "),
            look::short((size * ASS_SIZE * 100.0).round() / 100.0),
            ass_color(self.get(main).color()),
            ass_color(self.get(second).color()),
            ass_color(self.get(if boxed { "box_color" } else { "stroke_color" }).color()),
            ass_color(self.get(back).color()),
            flag(self.num("weight") >= 600.0),
            flag(self.get("italic").bool()),
            look::short(self.num("tracking") * size / 1000.0),
            if boxed { 3 } else { 1 },
            look::short(self.num(if boxed { "box_padding" } else { "stroke" })),
            look::short(((shadow[0].abs() + shadow[1].abs()) / 2.0 * 10.0).round() / 10.0),
            row * 3 + col,
            (base + shift.max(0.0)).round() as i64,
            (base + (-shift).max(0.0)).round() as i64,
            vertical.max(0.0).round() as i64,
        )
    }
}

/// The look an ASS file asks for, as settings of a caption track. Empty for formats without styles.
/// `height` is the height of the sequence the captions go into.
pub fn read_caption_style(text: &str, extension: &str, height: u32) -> ParamMap {
    let mut m = ParamMap::new();
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    if Kind::of(extension).map(|k| k.sniff(&text)).ok() != Some(Kind::Ass) {
        return m;
    }
    let f = ass_file(&text);
    let mut uses: HashMap<&str, usize> = HashMap::new();
    f.events.iter().filter_map(|e| e.get("style")).for_each(|s| *uses.entry(s.trim().trim_start_matches('*')).or_default() += 1);
    let name = |s: &HashMap<String, &str>| s.get("name").map(|n| n.trim().trim_start_matches('*').to_string()).unwrap_or_default();
    // The style most lines use. The first one in the file wins a tie.
    let Some(style) = f.styles.iter().rev().max_by_key(|s| uses.get(name(s).as_str()).copied().unwrap_or(0)) else { return m };
    let text_of = |k: &str| style.get(k).map(|v| v.trim());
    let num = |k: &str| text_of(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
    let res = |k: &str| f.info.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v >= 1.0);
    let tall = res("playresy").or_else(|| res("playresx").map(|x| if x == 1280.0 { 1024.0 } else { x * 0.75 })).unwrap_or(288.0);
    let wide = res("playresx").unwrap_or(if tall == 1024.0 { 1280.0 } else { tall * 4.0 / 3.0 });
    let k = height.max(16) as f64 / tall;
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let mut put = |key: &str, v: Value| {
        if let Some(v) = registry::generator("caption").and_then(|d| d.param(key)).and_then(|d| d.check(v).ok()) {
            m.insert(key.to_string(), Param::from(v));
        }
    };
    if let Some(n) = text_of("fontname").filter(|n| !n.is_empty()) {
        put("font", n.trim_start_matches('@').into());
    }
    let size = num("fontsize").filter(|s| *s > 0.0).unwrap_or(18.0) * k / ASS_SIZE;
    put("size", tenth(size).into());
    let karaoke = f.events.iter().filter_map(|e| e.get("text")).any(|t| t.contains("\\k") || t.contains("\\K"));
    let color = |k: &str| text_of(k).and_then(read_ass_color).map(look::hex);
    let (main, second) = if karaoke { ("secondarycolour", "primarycolour") } else { ("primarycolour", "secondarycolour") };
    color(main).into_iter().for_each(|c| put("color", c.into()));
    if karaoke {
        put("highlight", "karaoke".into());
        color(second).into_iter().for_each(|c| put("highlight_color", c.into()));
    }
    put("weight", (if num("bold").unwrap_or(0.0) != 0.0 { 700.0 } else { 400.0 }).into());
    put("italic", (num("italic").unwrap_or(0.0) != 0.0).into());
    num("spacing").filter(|s| *s != 0.0 && size > 0.0).into_iter().for_each(|s| put("tracking", tenth(s * k * 1000.0 / size).into()));
    let outline = tenth(num("outline").unwrap_or(0.0).max(0.0) * k);
    if num("borderstyle") == Some(3.0) {
        color("outlinecolour").into_iter().for_each(|c| put("box_color", c.into()));
        put("box_padding", outline.into());
    } else {
        put("stroke", outline.into());
        color("outlinecolour").into_iter().for_each(|c| put("stroke_color", c.into()));
        let shadow = tenth(num("shadow").unwrap_or(0.0).max(0.0) * k);
        if shadow > 0.0 {
            put("shadow_offset", [shadow, shadow].into());
            color("backcolour").into_iter().for_each(|c| put("shadow_color", c.into()));
        }
    }
    // SSA numbers the rows in another order.
    let ssa = !text.to_ascii_lowercase().contains("[v4+ styles]");
    let a = num("alignment").unwrap_or(2.0).clamp(1.0, 11.0) as i64;
    let (col, row) =
        if ssa { ((a & 3).max(1), [0, 2, 1][(a >> 2 & 3).min(2) as usize]) } else { ((a - 1).rem_euclid(3) + 1, (a - 1).div_euclid(3).clamp(0, 2)) };
    put("align", ["left", "center", "right"][col as usize - 1].into());
    let margin = |k: &str| num(k).unwrap_or(0.0);
    let half = size * ASS_SIZE / 2.0;
    let v = (margin("marginv") * k + half) / height.max(16) as f64;
    let y = [1.0 - v, 0.5, v][row as usize].clamp(0.0, 1.0);
    let x = (0.5 + (margin("marginl") - margin("marginr")) / 2.0 / wide).clamp(0.0, 1.0);
    let fine = |v: f64| (v * 1000.0).round() / 1000.0;
    put("place", [fine(x), fine(y)].into());
    m
}

/// Writes a caption track and says what the format could not hold.
pub fn write_captions_with(p: &Project, sequence: Id, track: Id, extension: &str) -> Result<(String, Report)> {
    let kind = Kind::of(extension)?;
    let missing = || InterchangeError::Unsupported("That caption track is not in this project.".into());
    let s = p.sequence(sequence).ok_or_else(missing)?;
    let t = s.track(track).ok_or_else(missing)?;
    if t.kind != TrackKind::Caption {
        return Err(InterchangeError::Unsupported(format!("'{}' is not a caption track.", t.name)));
    }
    let rate = s.settings.rate;
    let mut n = Notes::default();
    let mut out = String::new();
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let clips: Vec<(&Clip, Style, String)> = t
        .clips
        .iter()
        .filter_map(|c| {
            let text = tidy(&caption_text(c));
            if !c.enabled || text.is_empty() {
                n.lost.say(if c.enabled { "Captions without text" } else { "Captions that are switched off" });
                return None;
            }
            let style = Style { clip: c, track: t };
            let text = look::apply_case(&text, &style.get("case").text());
            Some((&**c, style, text))
        })
        .collect();
    let highlighted = |st: &Style| st.get("highlight").text() != "none";
    let words = |c: &Clip, text: &str| -> Vec<Word> {
        let Content::Caption { words } = &c.content else { return vec![] };
        let list: Vec<&str> = text.split_whitespace().collect();
        let words: Vec<Word> = words.iter().filter(|w| !w.text.trim().is_empty()).cloned().collect();
        if words.len() == list.len() {
            words.into_iter().zip(list).map(|(w, t)| Word { text: t.into(), ..w }).collect()
        } else {
            fit_words(text, rate.seconds(c.duration))
        }
    };
    match kind {
        Kind::Srt => {
            for (i, (c, _, text)) in clips.iter().enumerate() {
                out.push_str(&format!("{}\n{} --> {}\n{text}\n\n", i + 1, stamp(rate.seconds(c.start), ','), stamp(rate.seconds(c.end()), ',')));
            }
        }
        Kind::Vtt => {
            out.push_str("WEBVTT\n\n");
            let escape = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            if let Some((_, st, _)) = clips.first() {
                let c = |k: &str| look::hex(st.get(k).color());
                let mut css = format!("color: {};", c("color"));
                if st.get("box_color").color()[3] > 0.0 {
                    css.push_str(&format!(" background-color: {};", c("box_color")));
                }
                out.push_str(&format!("STYLE\n::cue {{ {css} }}\n"));
                if clips.iter().any(|c| highlighted(&c.1)) {
                    out.push_str(&format!("::cue(:past) {{ color: {}; }}\n", c("highlight_color")));
                }
                out.push('\n');
            }
            for (c, st, text) in &clips {
                let mut settings = String::new();
                let place = st.get("place").point();
                if place[1] < 0.75 {
                    settings.push_str(&format!(" line:{}%", (place[1] * 100.0).round()));
                }
                if (place[0] - 0.5).abs() > 0.02 {
                    settings.push_str(&format!(" position:{}%", (place[0] * 100.0).round()));
                }
                match st.get("align").text().as_str() {
                    "left" => settings.push_str(" align:start"),
                    "right" => settings.push_str(" align:end"),
                    _ => {}
                }
                let start = rate.seconds(c.start);
                out.push_str(&format!("{} --> {}{settings}\n", stamp(start, '.'), stamp(rate.seconds(c.end()), '.')));
                let list = words(c, text);
                let who = list.first().map(|w| w.speaker.as_str()).filter(|s| !s.is_empty() && list.iter().all(|w| w.speaker == *s));
                if let Some(who) = who {
                    out.push_str(&format!("<v {}>", escape(who).replace('\n', " ")));
                }
                if highlighted(st) {
                    let mut i = 0;
                    for (l, line) in text.lines().enumerate() {
                        if l > 0 {
                            out.push('\n');
                        }
                        for (k, word) in line.split_whitespace().enumerate() {
                            if k > 0 {
                                out.push(' ');
                            }
                            let at = list.get(i).map_or(0.0, |w| w.start);
                            if at > 0.0005 && start + at < rate.seconds(c.end()) {
                                out.push_str(&format!("<{}>", stamp(start + at, '.')));
                            }
                            out.push_str(&escape(word));
                            i += 1;
                        }
                    }
                } else {
                    out.push_str(&escape(text));
                }
                out.push_str("\n\n");
            }
        }
        Kind::Ass => {
            let mut styles: Vec<String> = vec![];
            let mut events = String::new();
            for (c, st, text) in &clips {
                let karaoke = highlighted(st);
                let line = st.ass(w, h, karaoke);
                let i = styles.iter().position(|s| *s == line).unwrap_or_else(|| {
                    styles.push(line);
                    styles.len() - 1
                });
                let name = if i == 0 { "Default".to_string() } else { format!("Style {}", i + 1) };
                let safe = |t: &str| t.replace('{', "(").replace('}', ")").replace('\\', "/");
                let list = words(c, text);
                let body = if karaoke {
                    let mut b = String::new();
                    let mut at = 0i64;
                    let mut i = 0;
                    for (l, line) in text.lines().enumerate() {
                        if l > 0 {
                            b.push_str("\\N");
                        }
                        for (k, word) in line.split_whitespace().enumerate() {
                            let (start, end) = list.get(i).map_or((0.0, 0.0), |w| (w.start, w.end));
                            let (start, end) = ((start * 100.0).round() as i64, (end * 100.0).round() as i64);
                            let next = list.get(i + 1).map_or(end, |w| (w.start * 100.0).round() as i64);
                            if start > at {
                                b.push_str(&format!("{{\\k{}}}", start - at));
                                at = start;
                            }
                            let stop = if next < end { next } else { end }.max(at);
                            b.push_str(&format!("{{\\k{}}}{}{}", stop - at, if k > 0 { " " } else { "" }, safe(word)));
                            at = stop;
                            i += 1;
                        }
                    }
                    b
                } else {
                    safe(text).replace('\n', "\\N")
                };
                let who = list.first().map(|w| w.speaker.replace([',', '\n'], " ")).unwrap_or_default();
                events.push_str(&format!("Dialogue: 0,{},{},{name},{who},0,0,0,,{body}\n", ass_stamp(rate.seconds(c.start)), ass_stamp(rate.seconds(c.end()))));
            }
            out.push_str(&format!(
                "[Script Info]\nTitle: {}\nScriptType: v4.00+\nWrapStyle: 0\nScaledBorderAndShadow: yes\nPlayResX: {w}\nPlayResY: {h}\n\n[V4+ Styles]\n",
                s.name.replace('\n', " ")
            ));
            out.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
            for (i, l) in styles.iter().enumerate() {
                out.push_str(&if i == 0 { format!("Style: Default,{l}\n") } else { format!("Style: Style {},{l}\n", i + 1) });
            }
            out.push_str("\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
            out.push_str(&events);
        }
        Kind::Text => clips.iter().for_each(|(_, _, text)| {
            out.push_str(&text.replace('\n', " "));
            out.push('\n');
        }),
    }
    describe(&mut n, kind, &clips, rate, highlighted);
    Ok((out, n.report()))
}

fn describe(n: &mut Notes, kind: Kind, clips: &[(&Clip, Style, String)], rate: Rate, highlighted: impl Fn(&Style) -> bool) {
    let timing = if kind == Kind::Text { "" } else { " with their times" };
    n.kept.say(format!("{}{timing}", count(clips.len(), "caption")));
    let speakers = clips.iter().any(|(c, ..)| matches!(&c.content, Content::Caption { words } if words.iter().any(|w| !w.speaker.is_empty())));
    let any = |f: &dyn Fn(&Style) -> bool| clips.iter().any(|(_, st, _)| f(st));
    match kind {
        Kind::Text => n.lost.say("All times. Plain text holds only the words"),
        Kind::Ass => {
            n.kept.say("Font, size, colours, outline, alignment and place");
            if rate.fps() > 99.0 {
                n.changed.say("Times are in hundredths of a second, so a caption can move by one frame");
            }
            if any(&|s| ![400.0, 700.0].contains(&s.num("weight"))) {
                n.changed.say("Font weight becomes regular or bold");
            }
            if any(&|s| !["none", "karaoke"].contains(&s.get("highlight").text().as_str())) {
                n.changed.say("Word highlights become karaoke, where spoken words stay coloured");
            }
        }
        Kind::Vtt => {
            n.kept.say("Text colour, box colour, alignment and place");
            n.lost.say("Font, size, outline and shadow");
            if any(&highlighted) {
                n.changed.say("Word highlights become timed words. Players without that feature show plain text");
            }
        }
        Kind::Srt => {
            n.lost.say("Font, colours, alignment and place. SRT holds only text and times");
            if any(&highlighted) {
                n.lost.say("Word highlights and word times");
            }
        }
    }
    if speakers && matches!(kind, Kind::Srt | Kind::Text) {
        n.lost.say("Names of speakers");
    }
    if any(&|s| s.get("anim_in").text() != "none" || s.get("anim_out").text() != "none") {
        n.lost.say("Caption animation");
    }
    if any(&|s| s.num("max_words") > 0.0) {
        n.changed.say("Captions that show a few words at a time are written as whole lines");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rate = Rate::new(30000, 1001);

    fn times(l: &[CaptionLine]) -> Vec<(i64, i64, &str)> {
        l.iter().map(|c| (c.start, c.duration, c.text.as_str())).collect()
    }

    #[test]
    fn clocks() {
        for (t, want) in
            [("00:00:01,500", Some(1.5)), ("01:02.250", Some(62.25)), ("1:00:00.5", Some(3600.5)), ("0:0:1", Some(1.0)), ("00:00:01:500", Some(1.5))]
        {
            assert_eq!(clock(t), want, "{t}");
        }
        for t in ["", "1", "a:b", "::", "00:00:-1", "1:2:3:4:5", "99999999999:00:00"] {
            assert_eq!(clock(t), None, "{t}");
        }
    }

    #[test]
    fn overlaps_are_stacked() {
        let c = |a: f64, b: f64, t: &str| Cue { start: a, end: b, text: t.into(), words: vec![] };
        let v = separate(vec![c(0.0, 4.0, "A"), c(2.0, 6.0, "B"), c(6.0, 8.05, "C"), c(8.0, 9.0, "D"), c(10.0, 12.0, "E"), c(10.0, 12.0, "E")]);
        let got: Vec<_> = v.iter().map(|c| (c.start, c.end, c.text.as_str())).collect();
        assert_eq!(got, [(0.0, 2.0, "A"), (2.0, 4.0, "A\nB"), (4.0, 6.0, "B"), (6.0, 8.0, "C"), (8.0, 9.0, "D"), (10.0, 12.0, "E")]);
    }

    #[test]
    fn many_overlaps_stay_quick() {
        let cues: Vec<Cue> = (0..20_000).map(|i| Cue { start: i as f64 * 0.5, end: i as f64 * 0.5 + 3.0, text: format!("line {i}"), words: vec![] }).collect();
        let t = std::time::Instant::now();
        assert!(separate(cues).len() > 19_000);
        assert!(t.elapsed().as_secs() < 5);
    }

    #[test]
    fn colors_go_both_ways() {
        assert_eq!(ass_color([1.0, 0.0, 0.0, 1.0]), "&H000000FF");
        assert_eq!(read_ass_color("&H000000FF"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(read_ass_color("&HFF00&"), Some([0.0, 1.0, 0.0, 1.0]));
        assert_eq!(read_ass_color("65535"), Some([1.0, 1.0, 0.0, 1.0]));
        assert_eq!(read_ass_color("&Hxyz"), None);
    }

    #[test]
    fn plain_text_gets_reading_time() {
        let l = read("Hello there.\n\nA second line that is a little longer than the first.\n", "txt", R).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].start, 0);
        assert_eq!(l[0].start + l[0].duration, l[1].start);
        assert!(l[1].duration > l[0].duration);
        let l = read("[00:01.00] One\n[00:03.00] Two\n[00:06.00]\n", "lrc", Rate::new(25, 1)).unwrap();
        assert_eq!(times(&l), [(25, 50, "One"), (75, 75, "Two")]);
        assert!(read("\n \n", "txt", R).is_err());
        assert!(read("x", "docx", R).unwrap_err().to_string().contains("srt, vtt, ass or txt"));
    }
}
