//! Local text to speech with stock voices. No voice cloning.
//!
//! The models read phonetic letters, so the text is first turned into words and then into sounds. English only.

mod sounds;
mod text;

use crate::models::net::{Net, flat};
use crate::{AiError, Progress, Result, models};
use rten_tensor::Tensor;
use sounds::Accent;
use std::collections::HashMap;
use std::path::Path;
use text::Part;

/// Voice id, name and place in the model's list. Models in the order they are offered.
const VOICES: &[(&str, &str, usize)] = &[
    ("kokoro/af_sarah", "Sarah, American (Kokoro)", 3),
    ("kokoro/af_bella", "Bella, American (Kokoro)", 1),
    ("kokoro/af_nicole", "Nicole, American, soft (Kokoro)", 2),
    ("kokoro/af_sky", "Sky, American (Kokoro)", 4),
    ("kokoro/am_adam", "Adam, American (Kokoro)", 5),
    ("kokoro/am_michael", "Michael, American (Kokoro)", 6),
    ("kokoro/bf_emma", "Emma, British (Kokoro)", 7),
    ("kokoro/bf_isabella", "Isabella, British (Kokoro)", 8),
    ("kokoro/bm_george", "George, British (Kokoro)", 9),
    ("kokoro/bm_lewis", "Lewis, British (Kokoro)", 10),
    ("kitten-nano/2-f", "Woman 1 (Kitten)", 1),
    ("kitten-nano/2-m", "Man 1 (Kitten)", 0),
    ("kitten-nano/3-f", "Woman 2 (Kitten)", 3),
    ("kitten-nano/3-m", "Man 2 (Kitten)", 2),
    ("kitten-nano/4-f", "Woman 3 (Kitten)", 5),
    ("kitten-nano/4-m", "Man 3 (Kitten)", 4),
    ("kitten-nano/5-f", "Woman 4 (Kitten)", 7),
    ("kitten-nano/5-m", "Man 4 (Kitten)", 6),
    ("piper-ljspeech/linda", "Linda (Piper)", 0),
];

/// Voices whose model is installed, as id and name, best first.
pub fn voices(models: &Path) -> Vec<(String, String)> {
    let mut have: HashMap<&str, bool> = HashMap::new();
    VOICES
        .iter()
        .filter(|v| {
            let m = model_of(v.0);
            *have.entry(m).or_insert_with(|| models::installed(models, m))
        })
        .map(|v| (v.0.into(), v.1.into()))
        .collect()
}

fn model_of(voice: &str) -> &str {
    voice.split('/').next().unwrap_or(voice)
}

/// Most phonetic letters in one go. Longer ones make the voices lose their way.
const LONGEST: usize = 260;

/// Mono sound and its sample rate. An empty `voice` picks the best installed one. `speed` is 0.5 to 2.
pub fn speak(text: &str, voice: &str, speed: f64, models: &Path, progress: Progress) -> Result<(Vec<f32>, u32)> {
    if text.trim().is_empty() {
        return Err(AiError::Invalid("There is no text to read out.".into()));
    }
    let known = voices(models);
    let id = match voice {
        "" => known.first().map_or("kitten-nano/2-f", |v| v.0.as_str()),
        v => v,
    };
    let Some((id, _, place)) = VOICES.iter().find(|v| v.0 == id) else {
        return Err(AiError::Invalid(format!(
            "There is no voice '{voice}'. Installed voices: {}.",
            known.iter().map(|v| v.0.as_str()).collect::<Vec<_>>().join(", ")
        )));
    };
    let dir = models::need(models, model_of(id))?;
    if !progress(0.0, "Loading the voice") {
        return Err(AiError::Cancelled);
    }
    let mut speaker = Speaker::open(&dir, id, *place)?;
    let speed = if speed.is_finite() { speed.clamp(0.5, 2.0) } else { 1.0 };
    let phrases = phrases(text, speaker.accent);
    if phrases.is_empty() {
        return Err(AiError::Invalid("The text has no words that can be read out.".into()));
    }
    let total: usize = phrases.iter().map(|p| p.0.len()).sum();
    let mut done = 0;
    let mut out: Vec<f32> = vec![];
    for (letters, pause) in &phrases {
        if !progress(done as f64 / total as f64, "Reading out") {
            return Err(AiError::Cancelled);
        }
        let mut sound = speaker.say(letters, speed as f32)?;
        trim(&mut sound, speaker.rate);
        out.extend(sound);
        out.resize(out.len() + (pause / speed * speaker.rate as f64) as usize, 0.0);
        done += letters.len();
    }
    let end = phrases.last().map_or(0.0, |p| p.1);
    out.truncate(out.len() - ((end / speed - 0.12).max(0.0) * speaker.rate as f64) as usize);
    level(&mut out);
    progress(1.0, "Done");
    Ok((out, speaker.rate))
}

/// Phonetic letters of a text, as the voices read them. British for the voices trained that way.
pub fn phonetic(text: &str, british: bool) -> String {
    phrases(text, if british { Accent::British } else { Accent::American }).into_iter().map(|p| p.0).collect::<Vec<_>>().join(" ")
}

/// Phonetic letters for each breath, with the pause after it in seconds.
fn phrases(text: &str, accent: Accent) -> Vec<(String, f64)> {
    let mut parts = text::parts(text);
    text::reorder(&mut parts);
    let mut sentences: Vec<(Vec<Part>, f64)> = vec![];
    let mut now: Vec<Part> = vec![];
    let flush = |now: &mut Vec<Part>, sentences: &mut Vec<(Vec<Part>, f64)>, pause: f64| {
        if now.iter().any(|p| !matches!(p, Part::Stop(_))) {
            sentences.push((std::mem::take(now), pause));
        }
        now.clear();
    };
    for p in parts {
        match p {
            Part::Stop('\n') => {
                // A line without a stop still ends there.
                if matches!(now.last(), Some(Part::Word(_) | Part::Letters(_))) {
                    now.push(Part::Stop('.'));
                }
                flush(&mut now, &mut sentences, 0.6);
                if let Some(s) = sentences.last_mut() {
                    s.1 = 0.6;
                }
            }
            Part::Stop(c @ ('.' | '!' | '?' | '…')) => {
                now.push(Part::Stop(c));
                flush(&mut now, &mut sentences, 0.32);
            }
            p => now.push(p),
        }
    }
    if matches!(now.last(), Some(Part::Word(_) | Part::Letters(_))) {
        now.push(Part::Stop('.'));
    }
    flush(&mut now, &mut sentences, 0.32);

    let mut out = vec![];
    for (s, pause) in sentences {
        let whole = sounds::phonetic(&s, accent);
        if whole.chars().count() <= LONGEST {
            out.push((whole, pause));
            continue;
        }
        // A long sentence is cut at commas, or between words when there are none.
        let mut start = 0;
        while start < s.len() {
            let (mut end, mut best, mut size) = (start, None, 0);
            while end < s.len() && size < LONGEST {
                size += match &s[end] {
                    Part::Word(w) => w.len() + 2,
                    Part::Letters(l) => l.len() * 4,
                    Part::Stop(_) => 1,
                };
                end += 1;
                if size > LONGEST / 4 && matches!(s[end - 1], Part::Stop(_)) {
                    best = Some(end);
                }
            }
            let cut = if end >= s.len() { s.len() } else { best.unwrap_or(end) };
            let last = cut == s.len();
            out.push((
                sounds::phonetic(&s[start..cut], accent),
                if last {
                    pause
                } else if best.is_some() {
                    0.14
                } else {
                    0.03
                },
            ));
            start = cut;
        }
    }
    out.retain(|p| !p.0.is_empty());
    out
}

#[derive(PartialEq)]
enum Kind {
    Kokoro,
    Kitten,
    Piper,
}

struct Speaker {
    net: Net,
    kind: Kind,
    accent: Accent,
    rate: u32,
    symbols: HashMap<char, i32>,
    /// One row of 256 numbers, or one per length of text.
    style: Vec<f32>,
}

/// Numbers that describe a voice.
const STYLE: usize = 256;

impl Speaker {
    fn open(dir: &Path, id: &str, place: usize) -> Result<Speaker> {
        let kind = match model_of(id) {
            "kokoro" => Kind::Kokoro,
            "kitten-nano" => Kind::Kitten,
            _ => Kind::Piper,
        };
        let broken = |what: &str| AiError::Failed(format!("The voice's {what} could not be read. Remove the voice and download it again."));
        let mut symbols = HashMap::new();
        for line in std::fs::read_to_string(dir.join("tokens.txt")).map_err(|_| broken("list of sounds"))?.lines() {
            // The space itself is one of the symbols.
            let mut c = line.chars();
            if let (Some(s), Ok(n)) = (c.next(), c.as_str().trim().parse()) {
                symbols.insert(s, n);
            }
        }
        let rows = if kind == Kind::Kokoro { 511 } else { 1 };
        let style = if kind == Kind::Piper {
            vec![]
        } else {
            let data = std::fs::read(dir.join("voices.bin")).map_err(|_| broken("list of voices"))?;
            let size = rows * STYLE * 4;
            data.get(place * size..(place + 1) * size)
                .ok_or_else(|| broken("list of voices"))?
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect()
        };
        let british = kind == Kind::Piper || id.starts_with("kokoro/b");
        let file = dir.join("model.onnx");
        Ok(Speaker {
            net: if kind == Kind::Kitten { Net::open_unsized(&file)? } else { Net::open(&file)? },
            accent: if british { Accent::British } else { Accent::American },
            rate: if kind == Kind::Piper { 22050 } else { 24000 },
            kind,
            symbols,
            style,
        })
    }

    fn say(&mut self, letters: &str, speed: f32) -> Result<Vec<f32>> {
        let mut ids: Vec<i32> = letters
            .chars()
            .filter_map(|c| {
                self.symbols
                    .get(&if c == '…' && self.kind == Kind::Piper {
                        '.'
                    } else if c == '—' && self.kind == Kind::Piper {
                        ','
                    } else {
                        c
                    })
                    .copied()
            })
            .collect();
        let count = ids.len();
        let net = &self.net;
        let out = if self.kind == Kind::Piper {
            let mark = |c: char| self.symbols.get(&c).copied().unwrap_or(0);
            let pad = mark('_');
            let mut all = vec![mark('^'), pad];
            all.extend(ids.iter().flat_map(|i| [*i, pad]));
            all.push(mark('$'));
            let n = all.len();
            let inputs = vec![
                (net.id("input")?, Tensor::from_data(&[1, n], all).into()),
                (net.id("input_lengths")?, Tensor::from_data(&[1], vec![n as i32]).into()),
                (net.id("scales")?, Tensor::from_data(&[3], vec![0.5f32, 1.0 / speed, 0.5]).into()),
            ];
            net.run(inputs, net.outputs())?
        } else {
            ids.insert(0, 0);
            ids.push(0);
            let row = if self.kind == Kind::Kokoro { count.min(510) } else { 0 };
            let style = self.style[row * STYLE..][..STYLE].to_vec();
            let name = if self.kind == Kind::Kokoro { "tokens" } else { "input_ids" };
            let inputs = vec![
                (net.id(name)?, Tensor::from_data(&[1, ids.len()], ids).into()),
                (net.id("style")?, Tensor::from_data(&[1, STYLE], style).into()),
                (net.id("speed")?, Tensor::from_data(&[1], vec![speed]).into()),
            ];
            net.run(inputs, net.outputs())?
        };
        let mut sound = flat(out.into_iter().next().ok_or_else(|| AiError::Failed("The voice gave no sound.".into()))?)?;
        if self.kind == Kind::Kitten {
            // This model ends every phrase with a short burst that is not speech. Its makers cut as much.
            sound.truncate(sound.len().saturating_sub(5000));
        }
        Ok(sound)
    }
}

/// Cuts silence at both ends and fades the edges, so pauses are ours to set.
fn trim(s: &mut Vec<f32>, rate: u32) {
    let hop = rate as usize / 100;
    let loud: Vec<f32> = s.chunks(hop).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let top = loud.iter().copied().fold(0.0, f32::max);
    let line = (top * 0.012).max(1e-4);
    let (Some(a), Some(b)) = (loud.iter().position(|v| *v > line), loud.iter().rposition(|v| *v > line)) else { return s.clear() };
    let end = ((b + 5) * hop).min(s.len());
    s.truncate(end);
    s.drain(..a.saturating_sub(2) * hop);
    let n = s.len();
    let fade = (hop / 2).min(n / 2).max(1);
    for i in 0..fade.min(n) {
        let k = i as f32 / fade as f32;
        s[i] *= k;
        s[n - 1 - i] *= k;
    }
}

/// Brings speech to a common loudness without clipping.
fn level(s: &mut [f32]) {
    let top = s.iter().fold(0f32, |m, v| m.max(v.abs()));
    let loud: Vec<f32> = s.iter().copied().filter(|v| v.abs() > top * 0.02).collect();
    if top < 1e-4 || loud.is_empty() {
        return;
    }
    let mean = (loud.iter().map(|v| v * v).sum::<f32>() / loud.len() as f32).sqrt();
    let k = (0.11 / mean).min(0.89 / top);
    s.iter_mut().for_each(|v| *v *= k);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_text_into_breaths() {
        let p = phrases("One sentence. And, well, another one!\n\nA heading\nThe end", Accent::American);
        assert_eq!(p.iter().map(|p| p.1).collect::<Vec<_>>(), [0.32, 0.6, 0.6, 0.32]);
        let long = "This is a rather long sentence that goes on, ".repeat(20);
        let p = phrases(&long, Accent::American);
        assert!(p.len() > 3 && p.iter().all(|p| p.0.chars().count() < 340), "{:?}", p.iter().map(|p| p.0.chars().count()).collect::<Vec<_>>());
    }

    #[test]
    fn missing_voices_are_named() {
        let dir = std::env::temp_dir().join("vouy-no-voices");
        assert!(voices(&dir).is_empty());
        assert!(matches!(speak("Hello", "", 1.0, &dir, &|_, _| true), Err(AiError::ModelMissing { .. })));
        assert!(matches!(speak("Hello", "nobody", 1.0, &dir, &|_, _| true), Err(AiError::Invalid(_))));
        assert!(matches!(speak("  ", "", 1.0, &dir, &|_, _| true), Err(AiError::Invalid(_))));
    }
}
