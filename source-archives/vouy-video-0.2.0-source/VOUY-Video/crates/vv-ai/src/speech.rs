//! Speech to text and speech detection.

mod align;
mod clean;
mod mel;
mod names;
mod tongue;
mod vad;
mod whisper;

pub use names::Fixed;

use crate::{AiError, Progress, Result, models};
use serde::Serialize;
use std::path::Path;
use tongue::{Span, Survey, place};
use vv_core::{Transcript, Word};
use whisper::Whisper;

const RATE: f64 = 16000.0;

/// Parts with speech, as start and end seconds. Uses a small built-in model. Mono 16 kHz.
pub fn detect(mono: &[f32]) -> Vec<[f64; 2]> {
    vad::segments(&vad::chances(mono), mono.len() as f64 / RATE)
}

/// Chance of speech from 0 to 1 for every 32 ms. Mono 16 kHz.
pub fn chances(mono: &[f32]) -> Vec<f32> {
    vad::chances(mono)
}

/// Removes noise and keeps speech, with a small built-in model. Works at any sample rate and keeps the length.
pub fn denoise(mono: &[f32], rate: u32) -> Vec<f32> {
    clean::denoise(mono, rate)
}

/// Language codes Whisper knows, with English names.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("zh", "Chinese"),
    ("de", "German"),
    ("es", "Spanish"),
    ("ru", "Russian"),
    ("ko", "Korean"),
    ("fr", "French"),
    ("ja", "Japanese"),
    ("pt", "Portuguese"),
    ("tr", "Turkish"),
    ("pl", "Polish"),
    ("ca", "Catalan"),
    ("nl", "Dutch"),
    ("ar", "Arabic"),
    ("sv", "Swedish"),
    ("it", "Italian"),
    ("id", "Indonesian"),
    ("hi", "Hindi"),
    ("fi", "Finnish"),
    ("vi", "Vietnamese"),
    ("he", "Hebrew"),
    ("uk", "Ukrainian"),
    ("el", "Greek"),
    ("ms", "Malay"),
    ("cs", "Czech"),
    ("ro", "Romanian"),
    ("da", "Danish"),
    ("hu", "Hungarian"),
    ("ta", "Tamil"),
    ("no", "Norwegian"),
    ("th", "Thai"),
    ("ur", "Urdu"),
    ("hr", "Croatian"),
    ("bg", "Bulgarian"),
    ("lt", "Lithuanian"),
    ("la", "Latin"),
    ("mi", "Maori"),
    ("ml", "Malayalam"),
    ("cy", "Welsh"),
    ("sk", "Slovak"),
    ("te", "Telugu"),
    ("fa", "Persian"),
    ("lv", "Latvian"),
    ("bn", "Bengali"),
    ("sr", "Serbian"),
    ("az", "Azerbaijani"),
    ("sl", "Slovenian"),
    ("kn", "Kannada"),
    ("et", "Estonian"),
    ("mk", "Macedonian"),
    ("br", "Breton"),
    ("eu", "Basque"),
    ("is", "Icelandic"),
    ("hy", "Armenian"),
    ("ne", "Nepali"),
    ("mn", "Mongolian"),
    ("bs", "Bosnian"),
    ("kk", "Kazakh"),
    ("sq", "Albanian"),
    ("sw", "Swahili"),
    ("gl", "Galician"),
    ("mr", "Marathi"),
    ("pa", "Punjabi"),
    ("si", "Sinhala"),
    ("km", "Khmer"),
    ("sn", "Shona"),
    ("yo", "Yoruba"),
    ("so", "Somali"),
    ("af", "Afrikaans"),
    ("oc", "Occitan"),
    ("ka", "Georgian"),
    ("be", "Belarusian"),
    ("tg", "Tajik"),
    ("sd", "Sindhi"),
    ("gu", "Gujarati"),
    ("am", "Amharic"),
    ("yi", "Yiddish"),
    ("lo", "Lao"),
    ("uz", "Uzbek"),
    ("fo", "Faroese"),
    ("ht", "Haitian Creole"),
    ("ps", "Pashto"),
    ("tk", "Turkmen"),
    ("nn", "Nynorsk"),
    ("mt", "Maltese"),
    ("sa", "Sanskrit"),
    ("lb", "Luxembourgish"),
    ("my", "Burmese"),
    ("bo", "Tibetan"),
    ("tl", "Tagalog"),
    ("mg", "Malagasy"),
    ("as", "Assamese"),
    ("tt", "Tatar"),
    ("haw", "Hawaiian"),
    ("ln", "Lingala"),
    ("ha", "Hausa"),
    ("ba", "Bashkir"),
    ("jw", "Javanese"),
    ("su", "Sundanese"),
];

/// Place of a language in [`LANGUAGES`] from a code, a name or a tag such as "en-GB".
fn language_place(text: &str) -> Result<usize> {
    let t = text.trim().to_lowercase();
    let short = t.split(['-', '_']).next().unwrap_or_default();
    LANGUAGES
        .iter()
        .position(|(c, n)| *c == short || n.to_lowercase() == t)
        .ok_or_else(|| AiError::Invalid(format!("'{text}' is not a language the speech model knows. Use a code such as en, de or es.")))
}

/// What to write down, and how.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask<'a> {
    /// Code or name of the language. It wins over what is heard. None, "" and "auto" find it.
    pub language: Option<&'a str>,
    /// Names and words that are spelled this way, such as those of people and products.
    pub names: &'a [String],
    /// Model from the catalogue. None takes the best one that is installed.
    pub model: Option<&'a str>,
}

/// A language that was heard.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tongue {
    pub code: &'static str,
    pub name: &'static str,
    /// How sure that is, 0 to 1. It is 1 when the person named the language.
    pub sure: f32,
    /// Where it is spoken, as start and end seconds.
    pub parts: Vec<[f64; 2]>,
    /// False when no model on this computer can write it, so its parts have no words. [`find_language`] never writes.
    pub written: bool,
}

/// A model that can write what was left out. It is a download, so the person has to agree to it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Offer {
    pub id: &'static str,
    pub name: &'static str,
    pub megabytes: f64,
}

/// What was written down, and what was not.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Written {
    pub transcript: Transcript,
    /// The one with most speech first.
    pub languages: Vec<Tongue>,
    /// Models that would write the rest, or write it with far fewer mistakes. The advised one is first.
    pub offers: Vec<Offer>,
    /// Names from [`Ask::names`] that were put right.
    pub fixed: Vec<Fixed>,
    /// What the person should know, in plain words. Empty when all went well.
    pub note: String,
}

const NOTHING: &str = "No speech was found.";
const TINY_EN: &str = "whisper-tiny.en";
const BASE_EN: &str = "whisper-base.en";
const BASE: &str = "whisper-base";
const LARGE: &str = "whisper-turbo";

/// Languages in which the small model for 99 languages gets more than a third of the words wrong: how many of 100 that are, and how
/// many the large one gets wrong. Measured, see docs/speech.md.
const WEAK: &[(&str, u32, u32)] = &[("ar", 49, 5), ("fa", 89, 26), ("he", 70, 29), ("hi", 100, 42), ("nl", 38, 13), ("tr", 35, 9), ("ur", 63, 24)];

fn weak(language: usize) -> Option<(u32, u32)> {
    WEAK.iter().find(|w| w.0 == LANGUAGES[language].0).map(|w| (w.1, w.2))
}

/// Speech models for a language, best first. One that gets most words wrong is only used for a language the person named.
fn able(language: usize, named: bool) -> &'static [&'static str] {
    match language {
        ENGLISH => &[LARGE, BASE_EN, BASE, TINY_EN],
        l if !named && weak(l).is_some_and(|w| w.0 > 60) => &[LARGE],
        _ => &[LARGE, BASE],
    }
}

/// The best installed model for a language given as a code or a name, or the one to download for it.
pub fn model_for(models: &Path, language: &str) -> Result<&'static str> {
    let l = language_place(language)?;
    Ok(best(models, l, false).unwrap_or_else(|| advised(l)[0]))
}

fn best(models: &Path, language: usize, named: bool) -> Option<&'static str> {
    able(language, named).iter().find(|id| models::installed(models, id)).copied()
}

/// Downloads for a language, the advised one first.
fn advised(language: usize) -> &'static [&'static str] {
    match weak(language) {
        _ if language == ENGLISH => &[TINY_EN, BASE_EN],
        Some((60.., _)) => &[LARGE],
        Some(_) => &[LARGE, BASE],
        None => &[BASE, LARGE],
    }
}

fn offers(ids: &[&str]) -> Vec<Offer> {
    let all = models::catalog();
    ids.iter().filter_map(|id| all.iter().find(|m| m.id == *id)).map(|m| Offer { id: m.id, name: m.name, megabytes: m.megabytes }).collect()
}

/// Which languages are spoken, the one with most speech first. Needs no download. Empty when nobody speaks. Mono 16 kHz.
pub fn find_language(mono: &[f32], progress: Progress) -> Result<Vec<Tongue>> {
    let go = |f: f64| if progress(f, "Finding the language") { Ok(()) } else { Err(AiError::Cancelled) };
    let voice = vad::chances(mono);
    let parts = vad::segments(&voice, mono.len() as f64 / RATE);
    if parts.is_empty() {
        return Ok(vec![]);
    }
    let s = tongue::survey(mono, &parts, &voice, &go)?;
    let mut t = Tally::default();
    s.spans.iter().zip(&s.sure).for_each(|(p, sure)| t.add(p.language, [p.from, p.to], *sure, speech_after(&parts, p.from, p.to), false));
    Ok(t.done())
}

/// Seconds of speech, and how sure, for each language.
#[derive(Default)]
struct Tally(Vec<(f64, Tongue)>);

impl Tally {
    fn add(&mut self, language: usize, part: [f64; 2], sure: f32, speech: f64, written: bool) {
        let (code, name) = LANGUAGES[language];
        let i = self.0.iter().position(|t| t.1.code == code).unwrap_or_else(|| {
            self.0.push((0.0, Tongue { code, name, sure: 0.0, parts: vec![], written }));
            self.0.len() - 1
        });
        let latest = self.0.iter().flat_map(|t| &t.1.parts).map(|p| p[1]).fold(0.0, f64::max);
        let (seconds, t) = &mut self.0[i];
        let speech = speech.max(0.01);
        t.sure = ((t.sure as f64 * *seconds + sure as f64 * speech) / (*seconds + speech)) as f32;
        *seconds += speech;
        match t.parts.last_mut() {
            // Nothing in another language lies between them.
            Some(p) if p[1] >= latest - 1e-9 => p[1] = part[1],
            _ => t.parts.push(part),
        }
    }

    fn done(mut self) -> Vec<Tongue> {
        self.0.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.0.into_iter().map(|t| t.1).collect()
    }
}

/// Words with times. Needs a Whisper model that knows the language that is spoken. Mono 16 kHz.
///
/// Speech in a language no installed model knows is an error that says what was heard. [`write`] tells more.
pub fn transcribe(mono: &[f32], models: &Path, language: Option<&str>, progress: Progress) -> Result<Transcript> {
    transcribe_noted(mono, models, language, progress).map(|w| w.0)
}

/// Like [`transcribe`], with what the person should know, such as a part that no model here can write. Empty when all went well.
pub fn transcribe_noted(mono: &[f32], models: &Path, language: Option<&str>, progress: Progress) -> Result<(Transcript, String)> {
    written(models, &Ask { language, ..Default::default() }, mono, progress)
}

/// Like [`transcribe`] with a model from the catalogue. Mono 16 kHz.
pub fn transcribe_with(mono: &[f32], models: &Path, model: &str, language: Option<&str>, progress: Progress) -> Result<Transcript> {
    written(models, &Ask { language, model: Some(model), ..Default::default() }, mono, progress).map(|w| w.0)
}

fn written(models: &Path, ask: &Ask, mono: &[f32], progress: Progress) -> Result<(Transcript, String)> {
    let w = write(mono, models, ask, progress)?;
    if w.languages.is_empty() || w.languages.iter().any(|l| l.written) {
        return Ok((w.transcript, w.note));
    }
    match w.offers.first() {
        // Nothing has to be explained about a language the person named, or where there is no model at all.
        Some(o) if named(ask)?.is_some() || best(models, ENGLISH, false).is_none() => Err(AiError::ModelMissing { id: o.id.into(), name: o.name.into(), megabytes: o.megabytes }),
        _ => Err(AiError::Invalid(w.note)),
    }
}

/// The language the person named.
fn named(ask: &Ask) -> Result<Option<usize>> {
    ask.language.filter(|l| !l.trim().is_empty() && !l.trim().eq_ignore_ascii_case("auto")).map(language_place).transpose()
}

/// How likely English must be before a model that knows nothing else may write.
const ENGLISH_ENOUGH: f32 = 0.3;

/// Writes down what is said, in the language it is said in. Speech that no installed model knows is left out and named in the answer.
/// Mono 16 kHz.
pub fn write(mono: &[f32], models: &Path, ask: &Ask, progress: Progress) -> Result<Written> {
    let named = named(ask)?;
    if let Some(id) = ask.model {
        models::need(models, id)?;
    }
    let go = |f: f64, note: &str| if progress(f, note) { Ok(()) } else { Err(AiError::Cancelled) };
    go(0.0, "Finding speech")?;
    let voice = vad::chances(mono);
    let parts = vad::segments(&voice, mono.len() as f64 / RATE);
    if parts.is_empty() {
        let language = named.map(|l| LANGUAGES[l].0.to_owned()).unwrap_or_default();
        return Ok(Written { transcript: Transcript { language, ..Default::default() }, note: NOTHING.into(), ..Default::default() });
    }
    let end = mono.len() as f64 / RATE;
    let survey = match named {
        Some(language) => {
            let mut overall = vec![0.0; LANGUAGES.len()];
            overall[language] = 1.0;
            Survey { spans: vec![Span { from: 0.0, to: end, language }], sure: vec![1.0], overall }
        }
        None => tongue::survey(mono, &parts, &voice, &|f| go(0.02 + f * 0.08, "Finding the language"))?,
    };
    // Each stretch gets the best model that knows its language.
    let english = |id: &str| matches!(id, TINY_EN | BASE_EN);
    let pick = |s: &Span| match ask.model {
        Some(id) => (!english(id) || s.language == ENGLISH).then_some(id),
        None => best(models, s.language, named.is_some()),
    };
    let mut spans = survey.spans.clone();
    if named.is_none() && spans.len() == 1 && spans[0].language != ENGLISH && pick(&spans[0]).is_none() && survey.overall[ENGLISH] >= ENGLISH_ENOUGH {
        spans[0].language = ENGLISH;
    }
    if let (Some(l), Some(id)) = (named, ask.model)
        && l != ENGLISH
        && english(id)
    {
        return Err(AiError::Invalid(format!("{id} only knows English, not {}. Use the model for 99 languages.", LANGUAGES[l].1)));
    }
    let mut tally = Tally::default();
    let mut words: Vec<Word> = vec![];
    // Goes away after the model.
    let _tidy = models::net::Tidy;
    let mut open: Option<(&str, Whisper)> = None;
    let mut used = vec![];
    let total: f64 = parts.iter().map(|p| p[1] - p[0]).sum();
    let mut done = 0.0;
    for (s, sure) in spans.iter().zip(&survey.sure) {
        let inside: Vec<[f64; 2]> = parts.iter().map(|p| [p[0].max(s.from), p[1].min(s.to)]).filter(|p| p[1] - p[0] > 0.05).collect();
        let speech: f64 = inside.iter().map(|p| p[1] - p[0]).sum();
        let Some(id) = pick(s) else {
            tally.add(s.language, [s.from, s.to], *sure, speech, false);
            done += speech;
            continue;
        };
        if open.as_ref().is_none_or(|o| o.0 != id) {
            go(0.1 + 0.9 * done / total, "Loading the speech model")?;
            // The old one goes first, because two of them need much memory.
            drop(open.take());
            open = Some((id, Whisper::open(&models::need(models, id)?)?));
            used.push(id);
        }
        let Some((_, w)) = &open else { continue };
        let guide = Guide { voice: &voice, parts: &parts, prior: named.is_none().then_some(&survey.overall), names: ask.names };
        let (mut at, mut language, mut p) = (s.from, s.language, *sure);
        for c in plan_chunks(&inside, &voice, longest(s.language), PAUSE) {
            let step = speech_after(&inside, c[0], c[1]);
            go(0.1 + 0.9 * (done / total).min(1.0), "Writing down speech")?;
            let (l, sure) = guide.piece(w, mono, c, s.language, *sure, &mut words, &|f| go(0.1 + 0.9 * ((done + f * step) / total).min(1.0), "Writing down speech"))?;
            (language, p) = (l, sure);
            tally.add(l, [at, c[1]], sure, step, true);
            at = c[1];
            done += step;
        }
        tally.add(language, [at, s.to], p, 0.0, true);
    }
    let level = align::Level::of(mono);
    align::settle(&mut words, &level, &parts);
    let fixed = names::correct(&mut words, ask.names);
    let languages = tally.done();
    let main = languages.iter().find(|l| l.written).or(languages.first()).map_or("", |l| l.code);
    let mut engine = if used.is_empty() { String::new() } else { format!("{} on this computer", used.join(" and ")) };
    if let (Some(left), false) = (left_out(&languages), used.is_empty()) {
        engine.push_str(&format!(", without {left}"));
    }
    let (offers, mut note) = advice(models, &languages, named.is_some(), &survey.overall, ask.model);
    // Music can pass for a voice until it is written down.
    if words.is_empty() && note.is_empty() {
        note = NOTHING.into();
    }
    progress(1.0, "Done");
    Ok(Written { transcript: Transcript { language: main.into(), words, engine }, languages, offers, fixed, note })
}

/// What a piece is heard with.
struct Guide<'a> {
    voice: &'a [f32],
    parts: &'a [[f64; 2]],
    /// How likely each language is in the whole file. None when the person named one.
    prior: Option<&'a Vec<f32>>,
    names: &'a [String],
}

impl Guide<'_> {
    /// The last moment in a piece with enough speech after it for another sentence.
    fn latest(&self, c: [f64; 2]) -> f64 {
        let mut left = 0.4;
        for p in self.parts.iter().rev().filter(|p| p[0] < c[1] && p[1] > c[0]) {
            let (a, b) = (p[0].max(c[0]), p[1].min(c[1]));
            if b - a >= left {
                return b - left;
            }
            left -= b - a;
        }
        c[0]
    }

    /// Adds the words of one piece. Gives the language it was written in and how sure that is.
    #[allow(clippy::too_many_arguments)]
    fn piece(&self, w: &Whisper, mono: &[f32], c: [f64; 2], language: usize, sure: f32, words: &mut Vec<Word>, go: &dyn Fn(f64) -> Result<()>) -> Result<(usize, f32)> {
        let (mut from, mut language, mut sure) = (c[0], language, sure);
        // The model may stop before the end of a piece. Then the rest is heard again as its own piece.
        for round in 0..4 {
            go((from - c[0]) / (c[1] - c[0]).max(0.1))?;
            let sound = &mono[(from * RATE) as usize..((c[1] * RATE) as usize).min(mono.len())];
            let heard = w.hear(sound)?;
            if round == 0
                && w.multilingual
                && let Some(prior) = self.prior
            {
                let p = w.chances(&heard)?;
                // The model that writes hears better than the small one, and the rest of the file helps where it is not sure.
                if speech_after(self.parts, c[0], c[1]) > 2.5 {
                    let score = |l: usize| (p[l] + 1e-4).ln() + (prior[l] + 0.01).ln();
                    language = (0..p.len()).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(language);
                }
                sure = p[language];
            }
            let token = w.language_token(language);
            let spaced = !matches!(LANGUAGES[language].0, "zh" | "ja" | "th" | "lo" | "my" | "km" | "bo");
            let latest = self.latest([from, c[1]]) - from;
            let mut d = w.decode(&heard, token, latest)?;
            let start = w.start(self.names);
            if !start.is_empty() {
                // With the names as the text before, the model spells them right. But that can spoil other words, and sometimes it goes on
                // with the list instead of listening. So this answer only counts where it has more of the names and is otherwise alike.
                let other = w.attempt(&heard, token, latest, 0.0, &start)?;
                let (was, now) = (w.text(&d.tokens), w.text(&other.tokens));
                let better = names::count(&now, self.names) > names::count(&was, self.names) && names::near(&was, &now);
                if better && !other.looped && other.mean_log > -1.0 && !recited(&now, self.names) {
                    d = other;
                }
            }
            let guess = d.no_speech > 0.6 && d.mean_log < -1.0;
            let mut found = if guess { vec![] } else { w.words(&heard, &d.tokens, token, spaced)? };
            if (imagined(&found) || recited(&joined(&found), self.names)) && (d.mean_log < -0.5 || clearness(self.voice, c) < 0.8) {
                found.clear();
            }
            for x in &mut found {
                x.start += from;
                x.end += from;
            }
            let end = d.end.map(|e| from + e).filter(|e| c[1] - e > 0.8 && speech_after(self.parts, *e, c[1]) > 0.6 && *e > from + 0.5);
            if let Some(e) = end {
                found.retain(|x| x.start < e);
            }
            words.extend(found);
            match end {
                Some(e) if !d.looped || e > from + 2.0 => from = e,
                _ => break,
            }
        }
        Ok((language, sure))
    }
}

/// Place of English in [`LANGUAGES`].
const ENGLISH: usize = 0;

/// Longest piece for a language. Some scripts need so many tokens for a word that half a minute does not fit into one answer.
fn longest(language: usize) -> f64 {
    const DENSE: &[&str] = &["hi", "bn", "ta", "te", "ml", "kn", "mr", "gu", "pa", "ne", "si", "sa", "as", "my", "km", "lo", "th", "ka", "hy", "am", "bo"];
    if DENSE.contains(&LANGUAGES[language].0) { 13.0 } else { LONGEST }
}

fn clock(t: f64) -> String {
    let t = t.round() as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

/// "a", "a and b" or "a, b and c".
fn listed(of: &[String]) -> String {
    match of {
        [] => String::new(),
        [a] => a.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// "German (0:13 to 0:47)": what has no words, and where it is.
fn left_out(languages: &[Tongue]) -> Option<String> {
    let all: Vec<String> = languages
        .iter()
        .filter(|l| !l.written)
        .map(|l| {
            let mut at: Vec<String> = l.parts.iter().take(3).map(|p| format!("{} to {}", clock(p[0]), clock(p[1]))).collect();
            if l.parts.len() > 3 {
                at.push(format!("{} more", l.parts.len() - 3));
            }
            format!("{} ({})", l.name, listed(&at))
        })
        .collect();
    (!all.is_empty()).then(|| listed(&all))
}

/// "Whisper Base (208 MB)", for a sentence about what to download.
fn sized(o: &Offer) -> String {
    format!("{} ({:.0} MB)", short(o.name), o.megabytes)
}

/// "Whisper Base" from "Whisper Base (99 languages)".
fn short(name: &'static str) -> &'static str {
    name.split(" (").next().unwrap_or(name)
}

/// What to download, and what to tell the person.
fn advice(models: &Path, languages: &[Tongue], named: bool, overall: &[f32], asked: Option<&str>) -> (Vec<Offer>, String) {
    let at = |t: &Tongue| place(t.code).unwrap_or(ENGLISH);
    let Some(first) = languages.iter().find(|l| !l.written) else {
        // All is written. In some languages with many mistakes, and then a better model may be worth its size.
        let poor = languages.iter().find_map(|l| Some((l, weak(at(l))?))).filter(|_| asked.is_none());
        let Some((l, (small, large))) = poor else { return (vec![], String::new()) };
        return match (best(models, at(l), true), offers(&[LARGE])) {
            (Some(BASE), o) if !o.is_empty() => {
                let note = format!("Whisper Base gets about {small} of 100 words wrong in {}. {} gets about {large} wrong. It is a download you have to agree to.", l.name, sized(&o[0]));
                (o, note)
            }
            (Some(LARGE), _) if large > 33 => (vec![], format!("Whisper Turbo gets about {large} of 100 words wrong in {}. Read the text before you use it.", l.name)),
            _ => (vec![], String::new()),
        };
    };
    let l = at(first);
    // Only when the person picked a model can another one that knows the language be here already.
    let here = best(models, l, named).map(|id| offers(&[id]));
    let o = here.clone().unwrap_or_else(|| offers(advised(l)));
    let poor = asked.is_none() && models::installed(models, BASE);
    let who = match asked {
        Some(id) => format!("{} only knows English", offers(&[id]).first().map_or("This model", |o| short(o.name))),
        None if poor => format!("Whisper Base gets most words wrong in {}", first.name),
        None => "The speech model on this computer only knows English".into(),
    };
    let mut note = vec![];
    let whole = languages.iter().all(|l| !l.written);
    // Without any model there is nothing to explain.
    let some = poor || asked.is_some() || best(models, ENGLISH, false).is_some();
    if named {
        note.push(format!("No speech model on this computer knows {}.", first.name));
    } else if !whole {
        note.push(format!("Part of this sounds like {}. {who}, so that part was left out.", left_out(languages).unwrap_or_default()));
    } else {
        if first.sure >= 0.5 {
            note.push(format!("This sounds like {} ({:.0} % sure).", first.name, (first.sure * 100.0).min(99.0)));
        } else {
            let mut by: Vec<usize> = (0..overall.len()).collect();
            by.sort_by(|a, b| overall[*b].total_cmp(&overall[*a]));
            note.push(format!("It is not clear which language this is. It may be {} or {}.", LANGUAGES[by[0]].1, LANGUAGES[by[1]].1));
        }
        if some {
            note.push(format!("{who}, so nothing was written down."));
        }
    }
    match (o.first(), here.is_some()) {
        (Some(o), true) => note.push(format!("{} can write it and is on this computer.", short(o.name))),
        (Some(o), false) => note.push(format!("{} can write it, once you agree to the download.", sized(o))),
        _ => {}
    }
    if whole && !named && some {
        note.push(if poor { format!("To have it written down all the same, set the language to {}.", first.name) } else { "If it is English after all, set the language to English.".into() });
    }
    (if here.is_some() { vec![] } else { o }, note.join(" "))
}

/// True for what the model likes to write when it hears music or noise. It learned from subtitles, so thanks and credits come up.
fn imagined(words: &[Word]) -> bool {
    const LIKELY: [&str; 17] = [
        "the end", "thank you", "thanks for watching", "thank you for watching", "thank you very much", "you", "bye", "music", "applause",
        "vielen dank", "merci", "gracias", "продолжение следует", "ご視聴ありがとうございました", "اشتركوا في القناة", "altyazı mk", "شكرا",
    ];
    const CREDITS: [&str; 6] = ["amaraorg", "untertitelung", "untertitel von", "soustitres", "subtítulos por", "ترجمة نانسي"];
    let text: Vec<String> = words.iter().map(|w| w.text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()).collect();
    let text = text.join(" ");
    LIKELY.contains(&text.trim()) || words.len() < 12 && CREDITS.iter().any(|c| text.contains(c))
}

fn joined(words: &[Word]) -> String {
    words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
}

/// True when a text is nothing but a name from the list, or goes through the list in its order.
fn recited(text: &str, names: &[String]) -> bool {
    let text = text.trim().trim_end_matches('.');
    names.iter().any(|n| n.trim() == text) || names.windows(2).any(|n| text.contains(&format!("{}, {}", n[0].trim(), n[1].trim())))
}

/// How sure the voice detector is where it is most sure, 0 to 1: the mean of the best half second.
fn clearness(chances: &[f32], part: [f64; 2]) -> f32 {
    let at = |s: f64| ((s * RATE) as usize / vad::STEP).min(chances.len());
    let mut best = chances[at(part[0])..at(part[1]).max(at(part[0]))].to_vec();
    best.sort_unstable_by(|a, b| b.total_cmp(a));
    best.truncate((RATE * 0.5) as usize / vad::STEP);
    best.iter().sum::<f32>() / best.len().max(1) as f32
}

/// Seconds of speech between two times.
fn speech_after(parts: &[[f64; 2]], a: f64, b: f64) -> f64 {
    parts.iter().map(|p| (p[1].min(b) - p[0].max(a)).max(0.0)).sum()
}

/// Longest piece the model hears at once. It can take 30 seconds.
const LONGEST: f64 = 28.0;
/// Silence that always starts a new piece.
const PAUSE: f64 = 3.0;

/// Groups speech into pieces that start and end in pauses. No piece is longer than `longest`, and a silence of `pause` ends one.
fn plan_chunks(parts: &[[f64; 2]], chances: &[f32], longest: f64, pause: f64) -> Vec<[f64; 2]> {
    const EDGE: f64 = 0.12;
    let mut small: Vec<[f64; 2]> = vec![];
    for p in parts {
        let mut a = p[0];
        // Speech without a pause is cut where it is least like speech.
        while p[1] - a > longest {
            let step = vad::STEP as f64 / RATE;
            let (i, j) = (((a + longest * 0.6) / step) as usize, ((a + longest - 0.5) / step) as usize);
            let at = (i..j.min(chances.len())).min_by(|x, y| chances[*x].total_cmp(&chances[*y])).map_or(a + longest - 1.0, |k| (k as f64 + 0.5) * step);
            small.push([a, at]);
            a = at;
        }
        small.push([a, p[1]]);
    }
    let mut out: Vec<[f64; 2]> = vec![];
    let mut i = 0;
    while i < small.len() {
        let mut j = i;
        while j + 1 < small.len() && small[j + 1][1] - small[i][0] <= longest && small[j + 1][0] - small[j][1] < pause {
            j += 1;
        }
        // When more speech follows closely, the widest pause in the second half is the best place to stop.
        if j + 1 < small.len() && small[j + 1][0] - small[j][1] < pause {
            let half = small[i][0] + longest * 0.5;
            let gap = |k: usize| small[k + 1][0] - small[k][1];
            if let Some(k) = (i..=j).filter(|k| small[*k][1] > half).max_by(|a, b| gap(*a).total_cmp(&gap(*b))) {
                j = k;
            }
        }
        out.push([small[i][0], small[j][1]]);
        i = j + 1;
    }
    let n = out.len();
    for k in 0..n {
        let before = if k > 0 { out[k - 1][1] } else { 0.0 };
        let after = if k + 1 < n { out[k + 1][0] } else { chances.len() as f64 * vad::STEP as f64 / RATE };
        out[k][0] = (out[k][0] - EDGE).max(before);
        out[k][1] = (out[k][1] + EDGE).min(after);
    }
    out
}

/// Lines up a known script with sound, for captions of a voiceover. Mono 16 kHz.
pub fn align(mono: &[f32], text: &str) -> Transcript {
    align::script(mono, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_end_in_pauses() {
        let parts: Vec<[f64; 2]> = (0..20).map(|i| [i as f64 * 5.0, i as f64 * 5.0 + 4.0 + (i % 3) as f64 * 0.4]).collect();
        let c = plan_chunks(&parts, &vec![1.0; 3200], LONGEST, PAUSE);
        assert!(c.iter().all(|c| c[1] - c[0] <= LONGEST + 0.3 && c[1] > c[0]));
        assert!(c.windows(2).all(|w| w[0][1] <= w[1][0] + 1e-9));
        let total: f64 = parts.iter().map(|p| speech_after(&c, p[0], p[1])).sum();
        assert!((total - parts.iter().map(|p| p[1] - p[0]).sum::<f64>()).abs() < 1e-6);
        let mut chances = vec![1.0; 2000];
        chances[700] = 0.1;
        let long = plan_chunks(&[[0.0, 60.0]], &chances, LONGEST, PAUSE);
        assert!(long.len() == 3 && (long[0][1] - 700.5 * 0.032).abs() < 0.01, "{long:?}");
        let apart = plan_chunks(&[[1.0, 2.0], [9.0, 10.0]], &chances, LONGEST, PAUSE);
        assert_eq!(apart.len(), 2);
    }

    #[test]
    fn reads_language_names() {
        let code = |t: &str| LANGUAGES[language_place(t).unwrap()].0;
        assert_eq!((code("German"), code("pt-BR"), code("en")), ("de", "pt", LANGUAGES[ENGLISH].0));
        assert!(language_place("klingon").is_err());
        assert_eq!(LANGUAGES.len(), 99);
    }

    #[test]
    fn stock_phrases_need_a_clear_voice() {
        let words = |t: &str| t.split(' ').map(|w| Word { text: w.into(), ..Default::default() }).collect::<Vec<_>>();
        assert!(imagined(&words("The end.")) && imagined(&words("Thanks for watching!")) && !imagined(&words("This is the end.")));
        assert!(imagined(&words("Untertitel der Amara.org-Community")) && imagined(&words("Продолжение следует...")) && !imagined(&words("Gracias por venir.")));
        let quiet = vec![0.3; 200];
        let mut clear = quiet.clone();
        clear[100..140].fill(0.95);
        assert!(clearness(&quiet, [0.0, 6.0]) < 0.8 && clearness(&clear, [0.0, 6.0]) > 0.9);
        assert_eq!(clearness(&[], [0.0, 6.0]), 0.0);
        let names = ["Vouy", "Ana Lima", "Kiel"].map(String::from);
        assert!(recited(" Vouy.", &names) && recited("Ana Lima, Kiel, Vouy", &names) && !recited("Ana Lima went to Kiel.", &names) && !recited("Hello.", &[]));
    }
}
