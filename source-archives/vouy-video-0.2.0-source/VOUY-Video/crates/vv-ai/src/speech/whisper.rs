//! Whisper speech recognition: encoder once per chunk, decoder with a key and value cache, word times from cross attention.

use super::LANGUAGES;
use super::mel::{HOP, log_mel};
use crate::models::net::{Net, flat, floats};
use crate::{AiError, Result};
use rten::{NodeId, Value};
use rten_tensor::Tensor;
use rten_tensor::prelude::*;
use std::collections::HashMap;
use std::path::Path;
use vv_core::Word;

/// Seconds that one position of the encoder covers.
const TICK: f64 = 0.02;
/// Silence added after a chunk, in mel frames. With one second or less the model often repeats the end.
const TAIL: usize = 400;
const MAX_FRAMES: usize = 3000;

/// Layers and heads whose attention follows the sound, from OpenAI's `whisper/__init__.py`.
fn heads(layers: usize, state: usize, english: bool) -> &'static [(usize, usize)] {
    match (layers, english) {
        // Turbo has as many layers as Tiny and is much wider.
        (4, false) if state > 1000 => &[(2, 4), (2, 11), (3, 3), (3, 6), (3, 11), (3, 14)],
        (12, false) => &[(5, 3), (5, 9), (8, 0), (8, 4), (8, 7), (8, 8), (9, 0), (9, 7), (9, 9), (10, 5)],
        (4, true) => &[(1, 0), (2, 0), (2, 5), (3, 0), (3, 1), (3, 2), (3, 3), (3, 4)],
        (4, false) => &[(2, 2), (3, 0), (3, 2), (3, 3), (3, 4), (3, 5)],
        (6, true) => &[(3, 3), (4, 7), (5, 1), (5, 5), (5, 7)],
        (6, false) => &[(3, 1), (4, 2), (4, 3), (4, 7), (5, 1), (5, 2), (5, 4), (5, 6)],
        _ => &[],
    }
}

pub(crate) struct Whisper {
    encoder: Net,
    decoder: Net,
    mel_in: NodeId,
    cross: [NodeId; 2],
    /// tokens, self keys, self values, cross keys, cross values, offset.
    inputs: [NodeId; 6],
    /// logits, self keys, self values.
    outputs: [NodeId; 3],
    /// Cross attention of each layer.
    attention: Vec<NodeId>,
    vocab: Vec<Vec<u8>>,
    /// Number of each token, for writing text as tokens.
    rank: HashMap<Vec<u8>, i32>,
    layers: usize,
    state: usize,
    context: usize,
    mels: usize,
    sot: i32,
    sot_prev: i32,
    eot: i32,
    blank: i32,
    no_speech: i32,
    no_timestamps: i32,
    transcribe: i32,
    suppressed: Vec<i32>,
    /// Place in [`LANGUAGES`] and token.
    languages: Vec<(usize, i32)>,
    pub multilingual: bool,
}

/// What the encoder heard in a chunk.
pub(crate) struct Heard {
    cross: [Value; 2],
    /// Encoder positions that hold sound, without the added tail.
    used: usize,
}

pub(crate) struct Decoded {
    /// Text tokens, without times.
    pub tokens: Vec<i32>,
    /// The last time the model wrote, in seconds from the start of the chunk.
    pub end: Option<f64>,
    pub mean_log: f32,
    pub no_speech: f32,
    pub looped: bool,
}

type Cache = [Value; 2];

/// The file says that the cache has 448 places, which makes every step copy all of them. The graph itself takes any number, so the
/// fixed size (`dim_value: 448`) is replaced by a name (`dim_param: "c"`), which takes as many bytes. Shapes are at the end of the file.
fn free_cache(data: &mut [u8]) {
    let from = data.len().saturating_sub(400_000);
    let tail = &mut data[from..];
    for i in 0..tail.len().saturating_sub(4) {
        if tail[i..i + 5] == [0x0a, 3, 0x08, 0xc0, 3] {
            tail[i..i + 5].copy_from_slice(&[0x0a, 3, 0x12, 1, b'c']);
        }
    }
}

impl Whisper {
    pub fn open(dir: &Path) -> Result<Whisper> {
        let encoder = Net::open(&dir.join("encoder.onnx"))?;
        let decoder = Net::open_with(&dir.join("decoder.onnx"), free_cache)?;
        let bad = |what: &str| AiError::Failed(format!("The speech model has no '{what}' setting. Remove the model and download it again."));
        let num = |k: &str| encoder.meta(k).and_then(|v| v.trim().parse::<i32>().ok()).ok_or_else(|| bad(k));
        let list = |k: &str| encoder.meta(k).map(|v| v.split(',').filter_map(|t| t.trim().parse::<i32>().ok()).collect::<Vec<_>>()).ok_or_else(|| bad(k));
        let text =
            std::fs::read_to_string(dir.join("tokens.txt")).map_err(|e| AiError::Failed(format!("The speech model's word list could not be read: {e}")))?;
        let mut vocab = vec![];
        for line in text.lines() {
            // The empty token is written as a bare number.
            let (word, id) = line.rsplit_once(' ').unwrap_or(("", line));
            let id: usize = id.trim().parse().map_err(|_| bad("tokens"))?;
            if vocab.len() <= id {
                vocab.resize(id + 1, vec![]);
            }
            vocab[id] = base64(word);
        }
        let layers = num("n_text_layer")? as usize;
        let eot = num("eot")?;
        // Joins of letters are numbered by how common they are, and so is this list. Numbers above it are signs, not text.
        let rank = vocab.iter().take(eot as usize).enumerate().filter(|(_, w)| !w.is_empty()).map(|(i, w)| (w.clone(), i as i32)).collect();
        let mut suppressed = list("non_speech_tokens")?;
        for k in ["transcribe", "translate", "sot", "sot_prev", "sot_lm", "no_speech", "no_timestamps"] {
            suppressed.push(num(k)?);
        }
        let codes = encoder.meta("all_language_codes").ok_or_else(|| bad("all_language_codes"))?;
        let all = list("all_language_tokens")?;
        suppressed.extend(&all);
        let languages = codes.split(',').zip(all).filter_map(|(c, t)| Some((super::tongue::place(c.trim())?, t))).collect();
        // Softmax nodes come in pairs per layer: attention to the text so far, then to the sound.
        let attention = (0..layers).map(|l| decoder.id(&format!("/Softmax_{}_output_0", l * 2 + 1))).collect::<Result<_>>()?;
        Ok(Whisper {
            mel_in: encoder.id("mel")?,
            cross: [encoder.id("n_layer_cross_k")?, encoder.id("n_layer_cross_v")?],
            inputs: [
                decoder.id("tokens")?,
                decoder.id("in_n_layer_self_k_cache")?,
                decoder.id("in_n_layer_self_v_cache")?,
                decoder.id("n_layer_cross_k")?,
                decoder.id("n_layer_cross_v")?,
                decoder.id("offset")?,
            ],
            outputs: [decoder.id("logits")?, decoder.id("out_n_layer_self_k_cache")?, decoder.id("out_n_layer_self_v_cache")?],
            attention,
            vocab,
            rank,
            layers,
            state: num("n_text_state")? as usize,
            context: num("n_text_ctx")? as usize,
            mels: encoder.meta("n_mels").and_then(|v| v.trim().parse().ok()).unwrap_or(80),
            sot: num("sot")?,
            sot_prev: num("sot_prev")?,
            eot,
            blank: num("blank_id")?,
            no_speech: num("no_speech")?,
            no_timestamps: num("no_timestamps")?,
            transcribe: num("transcribe")?,
            suppressed,
            languages,
            multilingual: num("is_multilingual")? != 0,
            encoder,
            decoder,
        })
    }

    /// The sign of one of [`LANGUAGES`].
    pub fn language_token(&self, language: usize) -> Option<i32> {
        self.languages.iter().find(|(l, _)| *l == language).map(|(_, t)| *t)
    }

    /// Text as tokens: the most common pair is joined first, until no pair is known.
    fn tokens(&self, text: &str) -> Vec<i32> {
        let mut out = vec![];
        for word in text.split_whitespace() {
            let word: Vec<char> = format!(" {word}").chars().collect();
            // Letters and marks are never joined. The space belongs to what follows it.
            for run in word.chunk_by(|a, b| a.is_whitespace() || a.is_alphanumeric() == b.is_alphanumeric()) {
                let mut parts: Vec<Vec<u8>> = run.iter().collect::<String>().bytes().map(|b| vec![b]).collect();
                loop {
                    let pair = |i: usize| self.rank.get(&[&parts[i][..], &parts[i + 1][..]].concat()).map(|r| (*r, i));
                    let Some((_, i)) = (0..parts.len() - 1).filter_map(pair).min() else { break };
                    let next = parts.remove(i + 1);
                    parts[i].extend(next);
                }
                out.extend(parts.iter().filter_map(|p| self.rank.get(p)));
            }
        }
        out
    }

    /// Names as the text that came before. The model then spells them the same way. A long list is cut, because it takes room from the text.
    pub fn start(&self, names: &[String]) -> Vec<i32> {
        const MOST: usize = 160;
        let mut out = vec![];
        for n in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
            let next = self.tokens(&format!("{n},"));
            if out.len() + next.len() > MOST {
                break;
            }
            out.extend(next);
        }
        // The last comma.
        out.pop();
        out
    }

    pub fn hear(&self, mono: &[f32]) -> Result<Heard> {
        let frames = mono.len().div_ceil(HOP).min(MAX_FRAMES);
        let total = (frames + TAIL).min(MAX_FRAMES).next_multiple_of(2);
        let mel = Tensor::from_data(&[1, self.mels, total], log_mel(mono, total, self.mels));
        let mut out = self.encoder.run(vec![(self.mel_in, mel.into())], &self.cross)?;
        let v = out.pop().ok_or_else(lost)?;
        let k = out.pop().ok_or_else(lost)?;
        Ok(Heard { cross: [k, v], used: frames.div_ceil(2).max(1) })
    }

    /// Room for `len` tokens. The decoder copies it at every step, so it is no larger than needed.
    fn cache(&self, len: usize) -> Cache {
        let zero = || Tensor::<f32>::zeros(&[self.layers, 1, len.min(self.context), self.state]).into();
        [zero(), zero()]
    }

    fn step(&self, heard: &Heard, tokens: &[i32], offset: usize, cache: Cache, extra: &[NodeId]) -> Result<(Vec<f32>, Cache, Vec<Value>)> {
        let [k, v] = cache;
        let [ti, ki, vi, cki, cvi, oi] = self.inputs;
        let t = Tensor::from_data(&[1, tokens.len()], tokens.to_vec());
        let o = Tensor::from_data(&[1], vec![offset as i32]);
        let inputs = vec![(ti, t.into()), (ki, k.into()), (vi, v.into()), (cki, (&heard.cross[0]).into()), (cvi, (&heard.cross[1]).into()), (oi, o.into())];
        let mut want = self.outputs.to_vec();
        want.extend(extra);
        let mut out = self.decoder.run(inputs, &want)?;
        let more = out.split_off(3);
        let v = out.pop().ok_or_else(lost)?;
        let k = out.pop().ok_or_else(lost)?;
        Ok((flat(out.pop().ok_or_else(lost)?)?, [k, v], more))
    }

    /// How likely each of [`LANGUAGES`] is.
    pub fn chances(&self, heard: &Heard) -> Result<Vec<f32>> {
        let (logits, _, _) = self.step(heard, &[self.sot], 0, self.cache(1), &[])?;
        let top = self.languages.iter().map(|(_, t)| logits[*t as usize]).fold(f32::MIN, f32::max);
        let sum: f32 = self.languages.iter().map(|(_, t)| (logits[*t as usize] - top).exp()).sum();
        let mut out = vec![0.0; LANGUAGES.len()];
        self.languages.iter().for_each(|(l, t)| out[*l] = (logits[*t as usize] - top).exp() / sum);
        Ok(out)
    }

    fn prompt(&self, language: Option<i32>) -> Vec<i32> {
        match language {
            Some(l) if self.multilingual => vec![self.sot, l, self.transcribe],
            _ => vec![self.sot],
        }
    }

    /// Writes down a chunk. Tries again with some randomness when the result looks like a loop or a guess. No sentence starts after
    /// `latest` seconds, where the speech is over: the model likes to fill the rest with the same words again.
    pub fn decode(&self, heard: &Heard, language: Option<i32>, latest: f64) -> Result<Decoded> {
        let mut best: Option<Decoded> = None;
        for heat in [0.0, 0.3, 0.7] {
            let d = self.attempt(heard, language, latest, heat, &[])?;
            let good = !d.looped && (d.mean_log > -1.0 || d.no_speech > 0.6);
            let better = best.as_ref().is_none_or(|b| (!d.looped, d.mean_log) > (!b.looped, b.mean_log));
            if better {
                best = Some(d);
            }
            if good {
                break;
            }
        }
        best.ok_or_else(lost)
    }

    /// One try. The model takes `start` for what was said before.
    pub fn attempt(&self, heard: &Heard, language: Option<i32>, latest: f64, heat: f32, start: &[i32]) -> Result<Decoded> {
        let times = self.no_timestamps + 1;
        let last_time = times + heard.used as i32;
        let latest = times + (latest / TICK) as i32;
        let mut prompt = vec![];
        if !start.is_empty() {
            prompt.push(self.sot_prev);
            prompt.extend(start);
        }
        let sot = prompt.len();
        prompt.extend(self.prompt(language));
        // Scripts with many tokens for a word need up to 16 for a second of speech.
        let limit = (self.context / 2).min(heard.used * 2 / 5 + 24);
        let mut cache = self.cache(prompt.len() + limit);
        let mut feed = prompt.clone();
        let mut offset = 0;
        let mut said: Vec<i32> = vec![];
        let mut logs = vec![];
        let mut no_speech = 0.0;
        let mut looped = false;
        let mut dice = 0x9e37_79b9_7f4a_7c15u64 ^ heard.used as u64;
        loop {
            let (all, next, _) = self.step(heard, &feed, offset, cache, &[])?;
            cache = next;
            let size = all.len() / feed.len();
            if said.is_empty() {
                no_speech = share(&all[sot * size..][..size], self.no_speech as usize);
            }
            offset += feed.len();
            let mut logits = all[all.len() - size..].to_vec();
            self.rules(&mut logits, &said, times, last_time, latest);
            let (token, log) = pick(&logits, heat, &mut dice);
            logs.push(log);
            if token == self.eot {
                break;
            }
            said.push(token);
            if let Some(cut) = crowded(&said, times, last_time) {
                said.truncate(cut);
                looped = cut == 0;
                break;
            }
            if said.len() >= limit || offset + 1 >= self.context {
                break;
            }
            // Times differ from round to round, so loops are looked for in the text alone.
            let text: Vec<usize> = (0..said.len()).filter(|i| said[*i] < times).collect();
            if token < times
                && let Some(cut) = repeats(&text.iter().map(|i| said[*i]).collect::<Vec<_>>())
            {
                said.truncate(text[cut]);
                looped = true;
                break;
            }
            feed = vec![token];
        }
        let end = said.iter().rev().find(|t| **t >= times).map(|t| (t - times) as f64 * TICK);
        logs.truncate(said.len() + 1);
        let mean_log = logs.iter().sum::<f32>() / logs.len() as f32;
        said.retain(|t| *t < self.eot);
        Ok(Decoded { tokens: said, end, mean_log, no_speech, looped })
    }

    /// Whisper's own rules: times come in pairs, never go back and start the text.
    fn rules(&self, logits: &mut [f32], said: &[i32], times: i32, last_time: i32, latest: i32) {
        const NO: f32 = f32::NEG_INFINITY;
        let times_at = times as usize;
        for t in &self.suppressed {
            logits[*t as usize] = NO;
        }
        if said.is_empty() {
            logits[self.blank as usize] = NO;
            logits[..times_at].fill(NO);
            let first = (times_at + 50).min(last_time as usize);
            logits[first + 1..].fill(NO);
            return;
        }
        let size = logits.len();
        logits[(last_time as usize + 1).min(size)..].fill(NO);
        let was = said.last().is_some_and(|t| *t >= times);
        let before = said.len() < 2 || said[said.len() - 2] >= times;
        if was {
            if before {
                logits[times_at..].fill(NO);
            } else {
                logits[..self.eot as usize].fill(NO);
                // Nothing can follow a sentence that ends where the speech ends.
                if said.last().is_some_and(|t| *t >= latest) {
                    logits[times_at..].fill(NO);
                }
            }
        }
        if let Some(t) = said.iter().rev().find(|t| **t >= times) {
            let from = if was && !before { *t } else { *t + 1 };
            logits[times_at..(from as usize).min(size)].fill(NO);
        }
        let top = logits.iter().copied().fold(f32::MIN, f32::max);
        let time: f32 = logits[times_at..].iter().map(|l| (l - top).exp()).sum();
        let word = logits[..times_at].iter().map(|l| (l - top).exp()).fold(0.0, f32::max);
        if time > word {
            logits[..times_at].fill(NO);
        }
    }

    /// Words with times in seconds from the start of the chunk.
    pub fn words(&self, heard: &Heard, tokens: &[i32], language: Option<i32>, spaced: bool) -> Result<Vec<Word>> {
        if tokens.is_empty() {
            return Ok(vec![]);
        }
        let mut all = self.prompt(language);
        let head = all.len();
        all.push(self.no_timestamps);
        all.extend(tokens);
        all.push(self.eot);
        all.truncate(self.context);
        let (logits, _, attention) = self.step(heard, &all, 0, self.cache(all.len()), &self.attention)?;
        let size = logits.len() / all.len();
        let n = all.len() - head - 1;
        let sure: Vec<f32> = (0..n - 1).map(|i| share(&logits[(head + i) * size..][..self.eot as usize], tokens[i] as usize)).collect();
        let sound = self.follow(attention, head, n, heard.used)?;
        let starts = path(&sound, n, heard.used);
        let at = |i: usize| starts[i.min(n - 1)] as f64 * TICK;
        Ok(self
            .split(&tokens[..n - 1], spaced)
            .into_iter()
            .map(|w| Word {
                text: w.text,
                start: at(w.from),
                end: at(w.core).max(at(w.from)),
                confidence: sure[w.from..w.to].iter().sum::<f32>() / (w.to - w.from).max(1) as f32,
                speaker: String::new(),
            })
            .collect())
    }

    /// Mean of the heads that follow the sound: `n` tokens by `used` positions. Row 0 belongs to the first text token.
    fn follow(&self, attention: Vec<Value>, head: usize, n: usize, used: usize) -> Result<Vec<f32>> {
        let layers: Vec<Tensor<f32>> = attention.into_iter().map(floats).collect::<Result<_>>()?;
        let heads = heads(self.layers, self.state, !self.multilingual);
        let mut sum = vec![0f32; n * used];
        for (l, h) in heads {
            let t = &layers[*l];
            let (rows, cols) = (t.shape()[2], t.shape()[3]);
            let data = t.data().ok_or_else(lost)?;
            let of = &data[h * rows * cols..][..rows * cols];
            let used = used.min(cols);
            let mut norm = vec![0f32; rows * used];
            for c in 0..used {
                let col = |r: usize| of[r * cols + c];
                let mean = (0..rows).map(col).sum::<f32>() / rows as f32;
                let dev = ((0..rows).map(|r| (col(r) - mean).powi(2)).sum::<f32>() / rows as f32).sqrt().max(1e-9);
                for r in 0..rows {
                    norm[r * used + c] = (col(r) - mean) / dev;
                }
            }
            for i in 0..n {
                // The row of a token shows where the next one is, so the text starts at the "no times" token.
                let row = &norm[(head + i) * used..][..used];
                for (c, o) in sum[i * used..][..used].iter_mut().enumerate() {
                    let mut w: [f32; 7] = std::array::from_fn(|k| {
                        let j = c as i64 + k as i64 - 3;
                        let j = if j < 0 { -j } else { j };
                        let j = if j >= used as i64 { 2 * used as i64 - 2 - j } else { j };
                        row[j.clamp(0, used as i64 - 1) as usize]
                    });
                    w.sort_unstable_by(f32::total_cmp);
                    *o += w[3] / heads.len() as f32;
                }
            }
        }
        Ok(sum)
    }

    pub fn text(&self, tokens: &[i32]) -> String {
        let bytes: Vec<u8> = tokens.iter().flat_map(|t| self.vocab.get(*t as usize).cloned().unwrap_or_default()).collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn split(&self, tokens: &[i32], spaced: bool) -> Vec<Piece> {
        let mut out: Vec<Piece> = vec![];
        let mut i = 0;
        while i < tokens.len() {
            // A letter can be spread over several tokens.
            let mut j = i + 1;
            let mut text = self.text(&tokens[i..j]);
            while text.contains('\u{fffd}') && j < tokens.len() && j - i < 4 {
                j += 1;
                text = self.text(&tokens[i..j]);
            }
            let mark = !text.trim().is_empty() && text.trim().chars().all(|c| !c.is_alphanumeric());
            let new = out.is_empty() || if spaced { text.starts_with(char::is_whitespace) && !(mark && !is_opening(text.trim())) } else { !mark };
            match out.last_mut() {
                Some(w) if !new || w.text.chars().all(|c| !c.is_alphanumeric()) && is_opening(&w.text) => {
                    w.text.push_str(if new { text.trim_start() } else { &text });
                    if !mark {
                        w.core = j;
                    }
                    w.to = j;
                }
                _ => out.push(Piece { text: text.trim_start().into(), from: i, core: j, to: j }),
            }
            i = j;
        }
        out.iter_mut().for_each(|w| w.text = w.text.trim().into());
        out.retain(|w| !w.text.is_empty());
        out
    }
}

struct Piece {
    text: String,
    from: usize,
    /// End without closing punctuation, which covers the pause after a word.
    core: usize,
    to: usize,
}

fn is_opening(t: &str) -> bool {
    !t.is_empty() && t.chars().all(|c| matches!(c, '"' | '\'' | '“' | '‘' | '¿' | '¡' | '(' | '[' | '{' | '-' | '$' | '£' | '€' | '«' | '#'))
}

fn lost() -> AiError {
    AiError::Failed("The speech model gave no answer.".into())
}

fn share(logits: &[f32], index: usize) -> f32 {
    let top = logits.iter().copied().fold(f32::MIN, f32::max);
    let sum: f32 = logits.iter().map(|l| (l - top).exp()).sum();
    (logits[index] - top).exp() / sum
}

fn pick(logits: &[f32], heat: f32, dice: &mut u64) -> (i32, f32) {
    let (mut best, mut top) = (0, f32::MIN);
    for (i, l) in logits.iter().enumerate() {
        if *l > top {
            (best, top) = (i, *l);
        }
    }
    let sum: f32 = logits.iter().map(|l| (l - top).exp()).sum();
    if heat > 0.0 {
        let total: f32 = logits.iter().map(|l| ((l - top) / heat).exp()).sum();
        *dice ^= *dice << 13;
        *dice ^= *dice >> 7;
        *dice ^= *dice << 17;
        let mut left = (*dice >> 40) as f32 / (1u64 << 24) as f32 * total;
        for (i, l) in logits.iter().enumerate() {
            left -= ((l - top) / heat).exp();
            if left <= 0.0 && *l > f32::NEG_INFINITY {
                best = i;
                break;
            }
        }
    }
    (best as i32, logits[best] - top - sum.ln())
}

/// Where to cut when the last sentence has more text than anyone can say in its time. The model then writes what it wrote before.
fn crowded(said: &[i32], times: i32, last_time: i32) -> Option<usize> {
    const MOST: f64 = 30.0;
    let (last, before) = said.split_last()?;
    let (text, until) = if *last >= times { (before, *last) } else { (said, last_time) };
    let start = text.iter().rposition(|t| *t >= times)?;
    let n = text.len() - start - 1;
    (n >= 8 && n as f64 > MOST * ((until - text[start]) as f64 * TICK + 0.2)).then_some(start)
}

/// Where to cut when the end of the text says the same thing again and again.
fn repeats(said: &[i32]) -> Option<usize> {
    let n = said.len();
    (1..=n / 3).find_map(|p| {
        let times = if p <= 2 { 8 / p + 2 } else { 3 };
        let span = p * times;
        (span <= n && span >= 9 && (n - span + p..n).all(|i| said[i] == said[i - p])).then(|| n - span + p)
    })
}

/// The cheapest walk through tokens and time. Gives the first position of every token.
fn path(gain: &[f32], n: usize, t: usize) -> Vec<usize> {
    let w = t + 1;
    let mut cost = vec![f32::INFINITY; (n + 1) * w];
    let mut from = vec![0u8; (n + 1) * w];
    cost[0] = 0.0;
    for i in 1..=n {
        for j in 1..=t {
            let (a, b, c) = (cost[(i - 1) * w + j - 1], cost[(i - 1) * w + j], cost[i * w + j - 1]);
            let (best, k) = if a < b && a < c {
                (a, 0)
            } else if b < a && b < c {
                (b, 1)
            } else {
                (c, 2)
            };
            cost[i * w + j] = best - gain[(i - 1) * t + j - 1];
            from[i * w + j] = k;
        }
    }
    let mut first = vec![0; n];
    let (mut i, mut j) = (n, t);
    while i > 0 && j > 0 {
        first[i - 1] = j - 1;
        match from[i * w + j] {
            0 => (i, j) = (i - 1, j - 1),
            1 => i -= 1,
            _ => j -= 1,
        }
    }
    first
}

fn base64(text: &str) -> Vec<u8> {
    let mut out = vec![];
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_loops() {
        assert_eq!(repeats(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]), None);
        assert_eq!(repeats(&[9, 1, 2, 3, 1, 2, 3, 1, 2, 3]), Some(4));
        assert_eq!(repeats(&[1, 2, 3, 1, 2, 3, 5]), None);
        assert!(repeats(&[7; 12]).is_some());
    }

    #[test]
    fn finds_text_without_time() {
        let (times, end) = (1000, 1000 + 600);
        // Forty tokens in ten seconds, and the same ones again in the last half second.
        let mut said = vec![1000];
        said.extend(1..=40);
        assert_eq!(crowded(&said, times, end), None);
        said.extend([1500, 1575]);
        assert_eq!(crowded(&said, times, end), None);
        said.extend(1..=20);
        assert_eq!(crowded(&said, times, end), None);
        said.extend(21..=22);
        assert_eq!(crowded(&said, times, end), Some(42));
        assert_eq!(crowded(&[1000, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1005], times, end), Some(0));
    }

    #[test]
    fn walks_the_diagonal() {
        let gain: Vec<f32> = (0..3).flat_map(|i| (0..9).map(move |j| if j / 3 == i { 1.0 } else { -1.0 })).collect();
        assert_eq!(path(&gain, 3, 9), [0, 3, 6]);
    }

    #[test]
    fn reads_base64() {
        assert_eq!(base64("IHRoZQ=="), b" the");
        assert_eq!(base64(""), b"");
    }
}
