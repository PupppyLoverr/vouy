//! Whose voice or face a request would use, as far as that can be seen before it is sent. What cannot be seen counts as copied.

use super::desk::Desk;
use super::{Heard, Hears, Job, Output, Provider, ProviderInfo, Task};
use crate::net::mime_of;
use crate::{ConnectError, Result};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceKind {
    /// Offered by the service to everybody.
    Stock,
    /// Made from a person.
    Copied,
    /// The service does not say. Treated like a copied one.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Voice,
    /// A file that shows somebody. Its `id` is the path.
    Face,
    /// A model, a setting or a file that may copy a voice or a face.
    Other,
}

/// Something in a request that needs a person's recorded yes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    pub of: Of,
    pub kind: VoiceKind,
    /// The id of the service.
    pub service: String,
    pub id: String,
    /// For the person to read.
    pub name: String,
}

const NO_YES: &str = "need a recorded yes. This version cannot record one yet, so nothing was sent.";

impl Copied {
    pub fn other(service: &str, name: String) -> Copied {
        Copied { of: Of::Other, kind: VoiceKind::Unknown, service: service.into(), id: name.clone(), name }
    }

    pub fn face(service: &str, file: &Path, kind: VoiceKind) -> Copied {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Copied { of: Of::Face, kind, service: service.into(), id: file.to_string_lossy().into_owned(), name }
    }

    /// Why the request is not sent, when nobody has allowed it.
    pub fn refusal(&self) -> String {
        let name = crate::permissions::visible(&crate::net::shorten(&self.name, 120));
        match (self.of, self.kind) {
            (Of::Voice, VoiceKind::Copied) => format!("'{name}' is a copied voice. Copied voices {NO_YES}"),
            (Of::Voice, _) => {
                format!("V-O-U-Y VIDEO does not know '{name}' as a stock voice, so it counts as a copied voice. Copied voices {NO_YES} Leave 'voice' out for a stock voice.")
            }
            (Of::Face, VoiceKind::Copied) => format!("'{name}' shows a real person. Real people {NO_YES}"),
            (Of::Face, _) => format!("V-O-U-Y VIDEO cannot see whether '{name}' shows a real person, so it counts as one. Real people {NO_YES}"),
            (Of::Other, _) => format!("V-O-U-Y VIDEO cannot see whose voice or face {name} would copy. Copied voices and faces {NO_YES}"),
        }
    }
}

/// What was found in a request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copies {
    pub needs: Vec<Copied>,
    /// The request holds something this app cannot judge. The person is told so in the question.
    pub unseen: bool,
    /// The voice that was looked at, as the service calls it. This one is sent, and no other of the same name.
    pub voice: Option<String>,
}

/// Parts of a word that speak of a voice or a face wherever they stand.
const ANYWHERE: &[&str] = &[
    "voice", "speech", "vocal", "narrat", "avatar", "deepfake", "likeness", "lipsync", "syncso", "talk", "tts", "liveportrait", "aniportrait", "omnihuman", "heygen",
    "chatterbox", "kokoro", "echomimic", "instantid", "photomaker", "pulid", "ipadapter", "infiniteyou", "customreference", "referenceid", "elementlist",
];
/// Whole words that do.
const WORDS: &[&str] = &[
    "lip", "lips", "face", "faces", "faceid", "faceswap", "clone", "cloned", "cloning", "dub", "dubbed", "dubbing", "speak", "speaks", "speaker", "speakers", "sing",
    "singer", "singing", "actor", "character", "persona", "rvc", "bark", "tortoise", "hallo", "reactor", "human",
];
/// Settings that say nothing about a person, without their signs. `restore_faces` repairs faces that a picture model drew.
const PLAIN: &[&str] = &[
    "seed", "quality", "style", "stylepreset", "negativeprompt", "negative", "resolution", "aspectratio", "ratio", "duration", "strength", "outputformat", "format", "size",
    "background", "contentmoderation", "publicfigurethreshold", "restorefaces", "samplername", "scheduler", "persongeneration", "imagesize", "moderation",
];
/// The same for speech, where every other setting counts as a voice.
const PLAIN_SPEECH: &[&str] =
    &["seed", "speed", "languagecode", "applytextnormalization", "previoustext", "nexttext", "instructions", "outputformat", "responseformat", "stability", "language", "latency", "temperature", "topp", "normalize"];

fn squashed(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// "wav2lip" gives wav and lip, "FaceSwap" gives face and swap.
fn words(text: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut low = false;
    for c in text.chars() {
        if !c.is_alphabetic() || (c.is_uppercase() && low) {
            all.push(String::new());
        }
        if c.is_alphabetic() {
            all.last_mut().expect("never empty").extend(c.to_lowercase());
        }
        low = c.is_lowercase();
    }
    all
}

/// Whether a name speaks of a voice or a face.
pub fn speaks_of(name: &str) -> bool {
    let flat = squashed(name);
    ANYWHERE.iter().any(|w| flat.contains(w)) || words(name).iter().any(|w| WORDS.contains(&w.as_str()))
}

fn sound_file(text: &str) -> bool {
    let low = text.to_lowercase();
    let end = low.split(['?', '#']).next().unwrap_or("");
    low.starts_with("data:audio") || [".wav", ".mp3", ".m4a", ".flac", ".ogg", ".opus", ".aac", ".aiff"].iter().any(|e| end.ends_with(e))
}

fn address(text: &str) -> bool {
    text.contains("://") || text.starts_with("data:") || (text.len() > 200 && !text.contains(char::is_whitespace))
}

/// Looks through settings of any shape. Gives the first name that speaks of a voice or a face, or None, and whether something else
/// in them cannot be judged.
pub fn look_through(value: &Value) -> (Option<String>, bool) {
    fn text(key: &str, s: &str, found: &mut Option<String>, unseen: &mut bool) {
        let s = s.trim();
        // JSON inside a text.
        if s.starts_with(['{', '[']) {
            match serde_json::from_str::<Value>(s) {
                Ok(inner) => return walk(key, &inner, found, unseen),
                Err(_) if s.contains('"') && speaks_of(s) => return note(found, key),
                Err(_) => *unseen = true,
            }
        }
        let about_sound = words(key).iter().any(|w| ["audio", "sound", "song"].contains(&w.as_str()));
        // A sentence is a prompt. A single word is a name.
        if (!s.contains(char::is_whitespace) && !address(s) && speaks_of(s)) || sound_file(s) || (about_sound && address(s)) {
            note(found, if key.is_empty() { s } else { key });
        }
        *unseen |= address(s);
    }
    fn note(found: &mut Option<String>, name: &str) {
        found.get_or_insert_with(|| name.to_owned());
    }
    fn walk(key: &str, value: &Value, found: &mut Option<String>, unseen: &mut bool) {
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    let plain = PLAIN.contains(&squashed(k).as_str());
                    if !plain && speaks_of(k) {
                        note(found, k);
                    }
                    // A number or a switch cannot carry a voice.
                    *unseen |= !plain && !matches!(v, Value::Null | Value::Bool(_) | Value::Number(_));
                    walk(k, v, found, unseen);
                }
            }
            Value::Array(list) => list.iter().for_each(|v| walk(key, v, found, unseen)),
            Value::String(s) => text(key, s, found, unseen),
            _ => {}
        }
    }
    let (mut found, mut unseen) = (None, false);
    walk("", value, &mut found, &mut unseen);
    (found, unseen)
}

fn setting(service: &str, key: &str) -> Copied {
    Copied::other(service, format!("the setting '{key}'"))
}

/// How an adapter tells the voice of a job.
pub(crate) type Voice<'a> = &'a dyn Fn(&str) -> Result<(VoiceKind, String, String)>;

/// A voice among the names that a service publishes. An empty name takes `usual`.
pub(crate) fn listed(wanted: &str, usual: &str, stock: &[&str], copied: impl Fn(&str) -> bool) -> (VoiceKind, String, String) {
    let wanted = wanted.trim();
    let name = if wanted.is_empty() { usual } else { wanted };
    match stock.iter().find(|s| s.eq_ignore_ascii_case(name)) {
        Some(s) => (VoiceKind::Stock, (*s).to_owned(), (*s).to_owned()),
        None => (if copied(name) { VoiceKind::Copied } else { VoiceKind::Unknown }, name.to_owned(), name.to_owned()),
    }
}

impl Desk {
    /// Looks at a job. `open` is true for services that run any model by its name. Without `voice`, all speech counts as copied.
    pub fn copies(&self, job: &Job, info: &ProviderInfo, usual: &dyn Fn(Task) -> Option<&'static str>, open: bool, voice: Option<Voice>) -> Result<Copies> {
        let mut out = Copies::default();
        let Some(task) = job.task.filter(|t| *t != Task::Chat) else { return Ok(out) };
        let model = self.model(job, task, usual(task).unwrap_or(""));
        let known = info.models.contains(&model);
        let named = |m: &str| if m.is_empty() { format!("the model of {}", self.name) } else { format!("the model '{m}'") };
        if task == Task::TextToSpeech && let Some(voice) = voice {
            let (kind, id, name) = voice(&job.voice)?;
            if kind != VoiceKind::Stock {
                out.needs.push(Copied { of: Of::Voice, kind, service: self.id.into(), id: id.clone(), name });
            }
            out.voice = Some(id);
            for (key, value) in job.extra.as_object().into_iter().flatten() {
                let flat = squashed(key);
                let numbers = |v: &Value| v.as_object().is_some_and(|o| o.values().all(|v| v.is_number() || v.is_boolean()));
                let plain = PLAIN_SPEECH.contains(&flat.as_str()) && !value.is_object() && !value.is_array() || (["voicesettings", "prosody"].contains(&flat.as_str()) && numbers(value));
                if !plain {
                    out.needs.push(setting(self.id, key));
                }
            }
            return Ok(out);
        }
        if task == Task::LipSync || task == Task::TextToSpeech {
            let films: Vec<_> = job.inputs.iter().filter(|f| ["video/", "image/"].iter().any(|k| mime_of(f).starts_with(k))).collect();
            out.needs.extend(films.iter().map(|f| Copied::face(self.id, f, VoiceKind::Unknown)));
            if films.is_empty() || open || !known {
                out.needs.push(Copied::other(self.id, named(&model)));
            }
        } else if !known && speaks_of(&model) {
            out.needs.push(Copied::other(self.id, named(&model)));
        }
        if open {
            let sound = job.inputs.iter().find(|f| mime_of(f).starts_with("audio/"));
            out.needs.extend(sound.map(|f| Copied::other(self.id, format!("the sound file '{}'", f.file_name().unwrap_or_default().to_string_lossy()))));
            out.unseen |= !known;
        }
        let (found, unseen) = look_through(&job.extra);
        out.needs.extend(found.map(|key| setting(self.id, &key)));
        out.unseen |= unseen;
        Ok(out)
    }
}

/// Stands in front of every adapter: nothing that needs a yes goes out without one, whoever calls.
pub(crate) struct Guarded(pub Arc<dyn Provider>);

impl Provider for Guarded {
    fn info(&self) -> ProviderInfo {
        self.0.info()
    }

    fn check(&self) -> Result<String> {
        self.0.check()
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job)
    }

    fn estimate(&self, job: &Job) -> Option<String> {
        self.0.estimate(job)
    }

    fn copies(&self, job: &Job) -> Result<Copies> {
        self.0.copies(job)
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        self.run_allowed(job, &[], dir, progress)
    }

    fn run_allowed(&self, job: &Job, allowed: &[Copied], dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        self.0.fits(job)?;
        let copies = self.0.copies(job)?;
        let same = |a: &Copied, b: &Copied| (a.of, &a.service, &a.id) == (b.of, &b.service, &b.id);
        if let Some(open) = copies.needs.iter().find(|n| !allowed.iter().any(|a| same(a, n))) {
            return Err(ConnectError::Refused(open.refusal()));
        }
        let job = Job { voice: copies.voice.unwrap_or_else(|| job.voice.clone()), ..job.clone() };
        self.0.run(&job, dir, progress)
    }

    fn hears(&self) -> Option<Hears> {
        self.0.hears()
    }

    fn hear(&self, sound: &Path, language: &str, progress: &dyn Fn(f64, &str) -> bool) -> Result<Heard> {
        self.0.hear(sound, language, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_that_speak_of_a_person() {
        for name in [
            "voice", "ref_Voice-ID", "f5-tts", "xtts_v2", "wav2lip", "FaceSwap", "fal-ai/sadtalker", "lip sync", "LipSync", "clone", "speaker_wav", "omni-human", "vo\u{200b}ice",
            "ReActorFaceSwap", "bytedance/omnihuman/v1.5",
        ] {
            assert!(speaks_of(name), "{name}");
        }
        for name in [
            "clip", "flip", "surface", "CLIPTextEncode", "settings", "huggingface", "cyclone", "processing", "singapore", "double", "seedance", "bytedance/seedream/v4/text-to-image",
            "portrait", "KSampler", "interface",
        ] {
            assert!(!speaks_of(name), "{name}");
        }
    }

    #[test]
    fn settings_of_any_shape() {
        let found = |v: Value| look_through(&v).0;
        for v in [
            json!({"a": {"b": [{"voice_id": "x"}]}}),
            json!({"input": "{\"voice\": \"x\"}"}),
            json!({"model": "a/voice-clone"}),
            json!({"ref": "https://files.example/maria.wav?x=1"}),
            json!({"reference_audio": "https://files.example/1"}),
            json!({"x": "data:audio/wav;base64,AAAA"}),
            json!(["faceswap"]),
        ] {
            assert!(found(v.clone()).is_some(), "{v}");
        }
        assert_eq!(look_through(&json!({"negative_prompt": "a face, a voice", "seed": 3, "generate_audio": true, "quality": "high"})), (None, false));
        assert_eq!(look_through(&json!({"text": "She sings with a soft voice"})), (None, true));
        assert_eq!(look_through(&json!({"image_urls": ["https://files.example/a.png"]})), (None, true));
        assert_eq!(look_through(&Value::Null), (None, false));
    }

    #[test]
    fn a_name_that_only_looks_like_a_stock_voice() {
        let kind = |n: &str| listed(n, "marin", &["marin", "alloy"], |v| v.starts_with("voice_"));
        assert_eq!((kind("").1.as_str(), kind(" ALLOY ").1.as_str()), ("marin", "alloy"));
        for n in ["marin ", "Marin"] {
            assert_eq!(kind(n).0, VoiceKind::Stock);
        }
        for n in ["marin\u{200b}", "m\u{430}rin", "marin2", "alloy/voice_1", "marin\0"] {
            assert_eq!(kind(n).0, VoiceKind::Unknown, "{n:?}");
        }
        assert_eq!(kind("voice_12").0, VoiceKind::Copied);
    }
}
