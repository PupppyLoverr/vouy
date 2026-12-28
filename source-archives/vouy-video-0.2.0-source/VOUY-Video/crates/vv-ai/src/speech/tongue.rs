//! Which language is spoken, and where in a file it changes. A small built-in model hears pieces of up to ten seconds.

use super::mel::{HOP, log_mel};
use super::{LANGUAGES, RATE, plan_chunks, speech_after};
use crate::models::net::{Net, flat};
use crate::{AiError, Result};
use rten_tensor::Tensor;
use std::sync::OnceLock;

/// Seconds the model hears at once.
const LOOK: f64 = 10.0;
/// Silence added after a piece, in mel frames.
const TAIL: usize = 200;
/// Width of the model.
const WIDTH: usize = 384;
/// Speech that gives a full vote. Less counts for less.
const FULL: f64 = 4.0;

struct Finder {
    net: Net,
    /// Place in [`LANGUAGES`] of each answer.
    order: Vec<Option<usize>>,
}

fn finder() -> &'static Finder {
    static NET: OnceLock<Finder> = OnceLock::new();
    NET.get_or_init(|| {
        let net = Net::packed(include_bytes!("../../assets/language.onnx.tight"));
        let order = net.meta("languages").unwrap_or_default().split(',').map(place).collect();
        Finder { net, order }
    })
}

/// Place of a code in [`LANGUAGES`].
pub(super) fn place(code: &str) -> Option<usize> {
    LANGUAGES.iter().position(|l| l.0 == code)
}

/// How likely each of [`LANGUAGES`] is. They add up to 1.
pub(super) type Chances = Vec<f32>;

/// Asks the small model about up to 30 seconds of sound.
fn listen(mono: &[f32]) -> Result<Chances> {
    let f = finder();
    let frames = (mono.len().div_ceil(HOP) + TAIL).min(3000).next_multiple_of(2);
    let mel = Tensor::from_data(&[1, 80, frames], log_mel(mono, frames, 80));
    // Waves of 192 lengths tell the model where in the sound it is.
    let half = WIDTH / 2;
    let places = (0..frames / 2).flat_map(|t| {
        let wave = move |i: usize| t as f64 * (-(1e4f64).ln() * i as f64 / (half - 1) as f64).exp();
        (0..half).map(move |i| wave(i).sin() as f32).chain((0..half).map(move |i| wave(i).cos() as f32))
    });
    let places = Tensor::from_data(&[frames / 2, WIDTH], places.collect::<Vec<f32>>());
    let out = f.net.run(vec![(f.net.input(0), mel.into()), (f.net.input(1), places.into())], f.net.outputs())?.pop();
    let p = flat(out.ok_or_else(|| AiError::Failed("The model that finds the language gave no answer.".into()))?)?;
    let mut all = vec![0.0; LANGUAGES.len()];
    f.order.iter().zip(p).filter_map(|(o, p)| Some((*o.as_ref()?, p))).for_each(|(o, p)| all[o] += p);
    Ok(all)
}

/// A stretch of a file in one language.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Span {
    pub from: f64,
    pub to: f64,
    /// Place in [`LANGUAGES`].
    pub language: usize,
}

pub(super) struct Survey {
    /// In order of time, without gaps. One for a file in one language.
    pub spans: Vec<Span>,
    /// How likely each language is, by how long it is spoken.
    pub overall: Chances,
    /// How sure the language of each span is.
    pub sure: Vec<f32>,
}

/// A piece that was heard, how much speech it holds, and what it sounds like.
struct Look {
    part: [f64; 2],
    weight: f64,
    chances: Chances,
}

fn top(c: &[f32]) -> usize {
    (0..c.len()).max_by(|a, b| c[*a].total_cmp(&c[*b])).unwrap_or(0)
}

fn mean<'a>(looks: impl Iterator<Item = &'a Look>) -> Chances {
    let mut sum = vec![0.0; LANGUAGES.len()];
    let mut all = 0.0;
    for l in looks {
        sum.iter_mut().zip(&l.chances).for_each(|(s, c)| *s += c * l.weight as f32);
        all += l.weight as f32;
    }
    sum.iter_mut().for_each(|s| *s /= all.max(1e-6));
    sum
}

/// The part of a piece that is heard: all of it, or the ten seconds with most speech at its start, middle or end.
fn window(c: [f64; 2], parts: &[[f64; 2]]) -> [f64; 2] {
    let room = c[1] - c[0] - LOOK;
    if room <= 0.0 {
        return c;
    }
    let at = |k: f64| [c[0] + room * k, c[0] + room * k + LOOK];
    let speech = |w: &[f64; 2]| speech_after(parts, w[0], w[1]);
    [at(0.5), at(0.0), at(1.0)].into_iter().reduce(|a, b| if speech(&b) > speech(&a) + 1.0 { b } else { a }).unwrap_or(c)
}

fn look(mono: &[f32], part: [f64; 2], parts: &[[f64; 2]]) -> Result<Look> {
    let w = window(part, parts);
    let sound = &mono[((w[0] * RATE) as usize).min(mono.len())..((w[1] * RATE) as usize).min(mono.len())];
    Ok(Look { part, weight: (speech_after(parts, w[0], w[1]) / FULL).clamp(0.02, 1.0), chances: listen(sound)? })
}

/// Listens to every piece of the file, and closer where more than one language is heard. `go` is told how far it is, 0 to 1.
pub(super) fn survey(mono: &[f32], parts: &[[f64; 2]], voice: &[f32], go: &dyn Fn(f64) -> Result<()>) -> Result<Survey> {
    let chunks = plan_chunks(parts, voice, super::LONGEST, super::PAUSE);
    let count = chunks.len() as f64;
    let looks = chunks
        .iter()
        .enumerate()
        .map(|(i, c)| {
            go(i as f64 / count)?;
            look(mono, *c, parts)
        })
        .collect::<Result<Vec<_>>>()?;
    let overall = mean(looks.iter());
    let main = top(&overall);
    let mut heard = vec![main];
    for l in &looks {
        let t = top(&l.chances);
        if l.chances[t] > 0.7 && l.weight > 0.6 && !heard.iter().any(|h| *h == t || alike(*h, t)) {
            heard.push(t);
        }
    }
    let end = mono.len() as f64 / RATE;
    if heard.len() == 1 {
        return Ok(Survey { spans: vec![Span { from: 0.0, to: end, language: main }], sure: vec![overall[main]], overall });
    }
    let small = plan_chunks(parts, voice, 8.0, 0.6);
    let count = small.len() as f64;
    let looks = small
        .iter()
        .enumerate()
        .map(|(i, c)| {
            go(i as f64 / count)?;
            look(mono, *c, parts)
        })
        .collect::<Result<Vec<_>>>()?;
    let mut picked = follow(&looks, &heard);
    // Another language has to be heard clearly, or it is a mistake about the main one.
    let clear = |k: &[Look], l: usize| mean(k.iter()).iter().enumerate().filter(|(i, _)| *i == l || alike(*i, l)).map(|(_, c)| c).sum::<f32>() >= 0.5;
    let mut at = 0;
    for run in picked.clone().chunk_by(|a, b| a == b) {
        if run[0] != main && !clear(&looks[at..at + run.len()], run[0]) {
            picked[at..at + run.len()].fill(main);
        }
        at += run.len();
    }
    let mut spans: Vec<Span> = vec![];
    let mut sure = vec![];
    at = 0;
    for run in picked.chunk_by(|a, b| a == b) {
        let here = &looks[at..at + run.len()];
        at += run.len();
        // The change lies in the middle of the pause between them.
        let from = spans.last().map_or(0.0, |s| s.to);
        let last = here[here.len() - 1].part[1];
        let to = looks.get(at).map_or(end, |next| (last + next.part[0]) / 2.0);
        spans.push(Span { from, to, language: run[0] });
        sure.push(mean(here.iter())[run[0]]);
    }
    Ok(Survey { spans, sure, overall: mean(looks.iter()) })
}

/// Languages that are written for the same speech by turns, so hearing both in one file says nothing.
fn alike(a: usize, b: usize) -> bool {
    const GROUPS: [&[&str]; 9] = [
        &["hi", "ur"],
        &["id", "ms", "jw", "su"],
        &["no", "nn", "da"],
        &["hr", "sr", "bs", "sl", "mk"],
        &["es", "gl", "ca", "pt"],
        &["fa", "tg"],
        &["cs", "sk"],
        &["ru", "be", "uk"],
        &["de", "lb", "yi", "nl", "af"],
    ];
    GROUPS.iter().any(|g| g.contains(&LANGUAGES[a].0) && g.contains(&LANGUAGES[b].0))
}

/// The language of each look, out of those that were heard. A change needs clear evidence.
fn follow(looks: &[Look], heard: &[usize]) -> Vec<usize> {
    const CHANGE: f64 = 1.5;
    let n = heard.len();
    let mut cost = vec![0.0; n];
    let mut from: Vec<Vec<usize>> = vec![];
    for l in looks {
        let sum: f32 = heard.iter().map(|h| l.chances[*h] + 0.02).sum();
        let (cheap, best) = cost.iter().enumerate().fold((0, f64::INFINITY), |b, (i, c)| if *c < b.1 { (i, *c) } else { b });
        let mut row = vec![0; n];
        let next = (0..n)
            .map(|i| {
                let stay = cost[i] <= best + CHANGE;
                row[i] = if stay { i } else { cheap };
                (if stay { cost[i] } else { best + CHANGE }) - ((l.chances[heard[i]] + 0.02) / sum).ln() as f64 * l.weight
            })
            .collect();
        cost = next;
        from.push(row);
    }
    let mut at = (0..n).min_by(|a, b| cost[*a].total_cmp(&cost[*b])).unwrap_or(0);
    let mut out = vec![0; looks.len()];
    for k in (0..looks.len()).rev() {
        out[k] = heard[at];
        at = from[k][at];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look_at(from: f64, to: f64, says: &[(&str, f32)]) -> Look {
        let mut chances = vec![0.0; LANGUAGES.len()];
        says.iter().for_each(|(c, p)| chances[place(c).unwrap()] = *p);
        Look { part: [from, to], weight: ((to - from) / FULL).min(1.0), chances }
    }

    #[test]
    fn a_change_of_language_needs_evidence() {
        let (en, es) = (place("en").unwrap(), place("es").unwrap());
        let e = |t: f64| look_at(t, t + 6.0, &[("en", 0.95), ("es", 0.01)]);
        let s = |t: f64| look_at(t, t + 6.0, &[("es", 0.95), ("en", 0.01)]);
        assert_eq!(follow(&[e(0.0), e(6.0), s(12.0), s(18.0), e(24.0)], &[en, es]), [en, en, es, es, en]);
        // A short word and an unclear piece stay with what is around them.
        let word = look_at(12.0, 12.6, &[("es", 0.6), ("en", 0.1)]);
        let unclear = look_at(18.0, 24.0, &[("es", 0.3), ("en", 0.2)]);
        assert_eq!(follow(&[e(0.0), e(6.0), word, unclear, e(24.0)], &[en, es]), [en; 5]);
    }

    #[test]
    fn hears_where_the_speech_is() {
        let parts = [[0.0, 2.0], [18.0, 27.0]];
        assert_eq!(window([0.0, 27.0], &parts), [17.0, 27.0]);
        assert_eq!(window([0.0, 8.0], &parts), [0.0, 8.0]);
    }
}
