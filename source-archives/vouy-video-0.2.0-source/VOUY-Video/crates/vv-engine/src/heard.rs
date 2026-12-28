//! What was heard in files is kept in the cache folder, so that the next session need not listen again. A file that was
//! changed is another file. What cannot be read there is listened to anew.

use crate::cache::file_key;
use crate::jobs::{Ask, JobHandle};
use crate::session::{Core, Session};
use crate::{JobId, media};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use vv_ai::models::{self, installed};
use vv_ai::{AiError, speech};
use vv_core::edit::MediaPatch;
use vv_core::papers::CastKind;
use vv_core::{Analysis, Id, MediaItem, Project, Transcript};

/// Another number whenever the listening itself gets better, so that old findings are not used any more.
const HOW: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Words {
    transcript: Transcript,
    /// The answer of the job, without the media item.
    said: Json,
}

#[derive(Serialize)]
struct Kept<'a, T> {
    how: u32,
    found: &'a T,
}

#[derive(Deserialize)]
struct Read<T> {
    how: u32,
    found: T,
}

impl Core {
    fn heard_file(&self, media: &MediaItem, what: &str) -> PathBuf {
        self.cache.notes("heard").join(format!("{}-{what}.json", file_key(Path::new(&media.path))))
    }

    pub(crate) fn recall<T: DeserializeOwned>(&self, media: &MediaItem, what: &str) -> Option<T> {
        let r: Read<T> = serde_json::from_slice(&std::fs::read(self.heard_file(media, what)).ok()?).ok()?;
        (r.how == HOW).then_some(r.found)
    }

    /// It only saves time, so a full disk is no reason to stop.
    pub(crate) fn retain<T: Serialize>(&self, media: &MediaItem, what: &str, found: &T) {
        let file = self.heard_file(media, what);
        let Ok(data) = serde_json::to_vec(&Kept { how: HOW, found }) else { return };
        let _ = file.parent().map(std::fs::create_dir_all);
        let _ = vv_core::persist::write_atomic(&file, &data);
    }

    /// Fills in the loudness, the pauses and the beats of a file.
    pub(crate) fn hear_file(&self, media: &MediaItem, a: &mut Analysis, progress: &dyn Fn(f64) -> bool) -> Result<(), String> {
        let found = match self.recall::<Analysis>(media, "sound") {
            Some(found) => found,
            None => {
                let mut found = Analysis::default();
                crate::session::listen(Path::new(&media.path), &mut found, progress)?;
                self.retain(media, "sound", &found);
                found
            }
        };
        *a = Analysis { shots: std::mem::take(&mut a.shots), ..found };
        Ok(())
    }
}

/// Names that this film spells in its own way: people, places and things of its cast, and its brand.
pub fn names(p: &Project) -> Vec<String> {
    let cast = p.papers.iter().flat_map(|x| &x.cast).filter(|c| c.what != CastKind::Look);
    let mut out: Vec<String> = vec![];
    for n in cast.flat_map(|c| std::iter::once(&c.name).chain(&c.also)).chain(p.brand.iter().map(|b| &b.name)).map(|n| n.trim()) {
        if !n.is_empty() && !out.iter().any(|o| o == n) {
            out.push(n.into());
        }
    }
    out
}

/// What else the words follow from: the language that was asked for, the names, and the models that are there.
fn asked(language: Option<&str>, names: &[String], folder: &Path) -> String {
    use sha2::{Digest, Sha256};
    let models: Vec<&str> = models::catalog().iter().filter(|m| m.kind == "speech_to_text").map(|m| m.id).filter(|id| installed(folder, id)).collect();
    let all = json!([language.map(|l| l.trim().to_lowercase()), names, models]).to_string();
    Sha256::digest(all).iter().take(8).fold("words-".to_string(), |s, b| s + &format!("{b:02x}"))
}

impl Session {
    /// Writes down what is said, with a time for every word. The names of this film are put right. Needs a downloaded speech
    /// model. Beside `words`, the answer names the `languages` that were heard, the names that were `fixed`, `offers` of
    /// models that would do better, and a `note` for the person.
    pub fn transcribe(&self, media: Id, language: Option<String>) -> JobId {
        self.transcribe_with(media, language, vec![])
    }

    /// Like `transcribe`, with more names and words that are spelled this way.
    pub fn transcribe_with(&self, media: Id, language: Option<String>, more: Vec<String>) -> JobId {
        let folder = self.folders().models();
        let mut names = names(&self.project());
        names.extend(more.into_iter().filter(|n| !n.trim().is_empty()));
        self.media_job(Ask { title: "Listening to".into(), kind: "transcribe", media: Some(media), ..Default::default() }, move |core, m, epoch, h| {
            if !m.info.has_audio {
                return Err(format!("'{}' has no sound.", m.name));
            }
            let what = asked(language.as_deref(), &names, &folder);
            let w = match core.recall::<Words>(m, &what) {
                Some(w) => w,
                None => {
                    let w = write_down(m, language.as_deref(), &names, &folder, h)?;
                    core.retain(m, &what, &w);
                    w
                }
            };
            core.learn(epoch, media, &m.path, MediaPatch { transcript: Some(w.transcript.into()), ..Default::default() });
            let mut said = w.said;
            if let Some(note) = said["note"].as_str() {
                h.progress(1.0, note);
            }
            said["media"] = media.into();
            Ok(said)
        })
    }
}

fn write_down(m: &MediaItem, language: Option<&str>, names: &[String], folder: &Path, h: &JobHandle) -> Result<Words, String> {
    let mono = media::mono(Path::new(&m.path), 16000, &|p| h.progress(p * 0.05, "Reading sound"))?;
    let ask = speech::Ask { language, names, model: None };
    let w = speech::write(&mono, folder, &ask, &|p, n| h.progress(0.05 + p * 0.95, n)).map_err(|e| e.to_string())?;
    if !w.languages.is_empty() && !w.languages.iter().any(|l| l.written) {
        let named = language.is_some_and(|l| !l.trim().is_empty() && !l.trim().eq_ignore_ascii_case("auto"));
        return Err(match w.offers.first() {
            // Nothing has to be explained about a language the person named, or where there is no model at all.
            Some(o) if named || speech::model_for(folder, "en").is_ok_and(|id| !installed(folder, id)) => AiError::ModelMissing { id: o.id.into(), name: o.name.into(), megabytes: o.megabytes }.to_string(),
            _ => w.note,
        });
    }
    let mut said = json!({ "words": w.transcript.words.len() });
    let mut tell = |key: &str, v: Json| {
        if !matches!(&v, Json::Array(a) if a.is_empty()) && v != "" {
            said[key] = v;
        }
    };
    tell("languages", json!(w.languages));
    tell("offers", json!(w.offers));
    tell("fixed", json!(w.fixed));
    tell("note", json!(w.note));
    Ok(Words { transcript: w.transcript, said })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Folders, JobState, NewProject, Session};
    use std::sync::Arc;
    use vv_core::papers::{Cast, Papers};
    use vv_core::{Brand, Word};

    fn start(dir: &Path) -> (Arc<Session>, Id) {
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let s = Session::new(Folders::inside(&dir.join("home")));
        s.set_auto_analyse(false);
        s.create(NewProject::default());
        let id = s.import("user", &[dir.join("talk.wav")], None).added[0];
        (s, id)
    }

    fn sound(path: &Path, seconds: usize, loud: f32) {
        // A tone of one second, then a pause of one second.
        let s: Vec<f32> = (0..48000 * seconds).map(|i| if i / 48000 % 2 == 0 { (i as f32 * 0.05).sin() * loud } else { 0. }).collect();
        crate::write_wav(path, &s, 1, 48000).unwrap();
    }

    fn done(s: &Session, job: JobId) -> crate::JobInfo {
        s.wait_job(job, &|_| true).unwrap()
    }

    fn quiet(s: &Session, m: Id) -> Analysis {
        assert_eq!(done(s, s.analyse(m)).state, JobState::Done);
        s.project().media(m).unwrap().analysis.as_deref().cloned().unwrap()
    }

    #[test]
    fn what_was_heard_is_kept_for_the_next_session_until_the_file_changes() {
        let dir = std::env::temp_dir().join(format!("vv-heard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        sound(&dir.join("talk.wav"), 8, 0.4);
        let (s, m) = start(&dir);
        let first = quiet(&s, m);
        assert!(first.silences.len() >= 3 && first.loudness.is_some(), "{first:?}");
        // The kept finding gets a mark, so that a second listening would show.
        let item = s.project().media(m).unwrap().clone();
        let file = s.core().heard_file(&item, "sound");
        s.core().retain(&item, "sound", &Analysis { bpm: Some(123.), ..first.clone() });
        drop(s);
        let (s, m) = start(&dir);
        assert_eq!(quiet(&s, m), Analysis { bpm: Some(123.), ..first.clone() }, "it was listened to again");
        // A damaged file and one of an older way are not used, and a good one takes their place.
        for bad in ["{", "{\"how\":0,\"found\":{}}"] {
            std::fs::write(&file, bad).unwrap();
            let (s, m) = start(&dir);
            assert_eq!(quiet(&s, m), first);
            assert!(std::fs::read(&file).unwrap().len() > 40);
        }
        sound(&dir.join("talk.wav"), 12, 0.1);
        let (s, m) = start(&dir);
        let other = quiet(&s, m);
        assert!(other.silences.len() > first.silences.len() && other.loudness < first.loudness, "{other:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn words_are_kept_for_their_language_and_names() {
        let dir = std::env::temp_dir().join(format!("vv-words-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        sound(&dir.join("talk.wav"), 4, 0.4);
        let (s, m) = start(&dir);
        let item = s.project().media(m).unwrap().clone();
        let words = vec![Word { text: "Hello".into(), end: 0.5, confidence: 1., ..Default::default() }];
        let w = Words { transcript: Transcript { language: "en".into(), words, engine: "stand-in".into() }, said: json!({ "words": 1, "note": "One word." }) };
        let key = |l: Option<&str>, n: &[String]| asked(l, n, &s.folders().models());
        s.core().retain(&item, &key(None, &[]), &w);
        let job = done(&s, s.transcribe(m, None));
        assert_eq!((job.state, job.title.as_str(), job.kind.as_str()), (JobState::Done, "Listening to talk.wav", "transcribe"), "{:?}", job.error);
        assert_eq!((job.result["words"].as_u64(), job.result["note"].as_str(), job.result["media"].as_u64()), (Some(1), Some("One word."), Some(m)));
        assert_eq!(s.project().media(m).unwrap().transcript.as_ref().unwrap().words[0].text, "Hello");
        // Another language or other names ask anew, and here is no model that could answer.
        for job in [s.transcribe(m, Some("de".into())), s.transcribe_with(m, None, vec!["Vouy".into()])] {
            let job = done(&s, job);
            assert!(job.state == JobState::Failed || job.result["words"] == 0, "the words of another question were taken: {}", job.result);
        }
        assert_eq!(key(Some("DE "), &[]), key(Some("de"), &[]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_film_brings_its_own_names() {
        let cast = |name: &str, also: &[&str], what: CastKind| Arc::new(Cast { name: name.into(), also: also.iter().map(|a| a.to_string()).collect(), what, ..Default::default() });
        let mut p = Project::new("Film");
        assert!(names(&p).is_empty());
        let list = vec![cast("Aylin Karahan", &["Aylin"], CastKind::Person), cast("warm evening", &[], CastKind::Look), cast("Izmir", &["Aylin"], CastKind::Place)];
        p.papers = Some(Arc::new(Papers { cast: list, ..Default::default() }));
        p.brand = Some(Arc::new(Brand { name: "Vouy".into(), ..Default::default() }));
        assert_eq!(names(&p), ["Aylin Karahan", "Aylin", "Izmir", "Vouy"]);
    }
}
