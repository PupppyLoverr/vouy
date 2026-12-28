//! Gives planners sounds, music, speech and library items as real files.

use crate::session::Core;
use std::path::{Path, PathBuf};
use std::sync::Weak;
use vv_ai::{AiError, AssetRequest, Toolbox};
use vv_core::{Analysis, Credit, Id, MediaItem, Project};
use vv_library::Kind;

pub struct Tools {
    pub(crate) core: Weak<Core>,
    pub(crate) library: PathBuf,
    pub(crate) models: PathBuf,
}

fn failed(e: impl std::fmt::Display) -> AiError {
    AiError::Failed(e.to_string())
}

/// 16-bit WAV.
pub fn write_wav(path: &Path, samples: &[f32], channels: u16, rate: u32) -> std::io::Result<()> {
    let mut d = Vec::with_capacity(44 + samples.len() * 2);
    let bytes = samples.len() as u32 * 2;
    d.extend(b"RIFF");
    d.extend((36 + bytes).to_le_bytes());
    d.extend(b"WAVEfmt ");
    d.extend(16u32.to_le_bytes());
    d.extend(1u16.to_le_bytes());
    d.extend(channels.to_le_bytes());
    d.extend(rate.to_le_bytes());
    d.extend((rate * channels as u32 * 2).to_le_bytes());
    d.extend((channels * 2).to_le_bytes());
    d.extend(16u16.to_le_bytes());
    d.extend(b"data");
    d.extend(bytes.to_le_bytes());
    d.extend(samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()));
    vv_core::persist::write_atomic(path, &d)
}

fn name_of(seed: &impl serde::Serialize) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(seed).unwrap_or_default().hash(&mut h);
    format!("{:016x}", h.finish())
}

pub fn kind_of(word: &str) -> Option<Kind> {
    Some(match word {
        "sound" => Kind::Sound,
        "music" => Kind::Music,
        "title" => Kind::Title,
        "look" => Kind::Look,
        "motion" => Kind::Motion,
        "transition" => Kind::Transition,
        "lut" => Kind::Lut,
        "template" => Kind::Template,
        _ => return None,
    })
}

fn own(what: &str) -> Credit {
    Credit { author: "V-O-U-Y VIDEO".into(), license: "CC0-1.0".into(), source: what.into() }
}

impl Tools {
    /// Where the sights of a file are kept. A changed file gets a new place.
    fn sights(&self, media: &MediaItem) -> Option<PathBuf> {
        Some(self.core.upgrade()?.cache.notes("sights").join(format!("{}.json", crate::cache::file_key(Path::new(&media.path)))))
    }

    fn describe(&self, file: &Path, name: String, credit: Credit) -> vv_ai::Result<MediaItem> {
        let mut m = crate::media::describe(file).map_err(AiError::Failed)?;
        m.name = name;
        m.credit = Some(credit);
        Ok(m)
    }
}

impl Toolbox for Tools {
    fn asset(&self, request: &AssetRequest) -> vv_ai::Result<MediaItem> {
        match request {
            AssetRequest::Library { id } => {
                let a = vv_library::asset(id).ok_or_else(|| AiError::Invalid(format!("There is no library item '{id}'.")))?;
                let file = vv_library::write(id, &self.library).map_err(failed)?;
                let mut m = self.describe(&file, a.name.clone(), a.credit.clone())?;
                m.tags = a.tags.clone();
                Ok(m)
            }
            AssetRequest::Made { id, seconds } => {
                let a = vv_library::asset(id).ok_or_else(|| AiError::Invalid(format!("There is no library item '{id}'.")))?;
                let recipe = vv_library::recipe(id).ok_or_else(|| AiError::Invalid(format!("'{}' is a recording, so it cannot be made at another length.", a.name)))?;
                let file = self.library.join("sounds").join(format!("{}.wav", name_of(&(id, seconds))));
                if !file.exists() {
                    std::fs::create_dir_all(self.library.join("sounds")).map_err(failed)?;
                    let made = vv_audio::synth::make_sound(recipe.id, Some(*seconds), 48000, 1).ok_or_else(|| AiError::Failed(format!("'{}' could not be made.", a.name)))?;
                    write_wav(&file, &made, 2, 48000).map_err(failed)?;
                }
                let mut m = self.describe(&file, a.name.clone(), a.credit.clone())?;
                m.tags = a.tags.clone();
                Ok(m)
            }
            AssetRequest::Music { spec } => {
                let key = name_of(spec);
                let (file, notes) = (self.library.join("music").join(format!("{key}.wav")), self.library.join("music").join(format!("{key}.json")));
                let mood = serde_json::to_value(spec.mood).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default().replace('_', " ");
                if !file.exists() || !notes.exists() {
                    std::fs::create_dir_all(self.library.join("music")).map_err(failed)?;
                    let made = vv_audio::synth::make_music(spec, 48000);
                    let a = Analysis { beats: made.beats, downbeats: made.downbeats, beat_confidence: Some(1.0), bpm: Some(made.bpm), loudness: Some(vv_audio::loudness::measure(&made.samples, 48000).integrated), ..Default::default() };
                    write_wav(&file, &made.samples, 2, 48000).map_err(failed)?;
                    vv_core::persist::write_atomic(&notes, &serde_json::to_vec(&a).map_err(failed)?).map_err(failed)?;
                }
                let mut m = self.describe(&file, format!("Music, {mood}"), own("Composed by the app"))?;
                m.analysis = std::fs::read(&notes).ok().and_then(|d| serde_json::from_slice::<Analysis>(&d).ok()).map(Into::into);
                m.tags = vec!["music".into(), mood];
                Ok(m)
            }
            AssetRequest::Speech { text, voice, speed } => {
                let file = self.library.join("speech").join(format!("{}.wav", speed.map_or_else(|| name_of(&(text, voice)), |s| name_of(&(text, voice, s)))));
                if !file.exists() {
                    std::fs::create_dir_all(self.library.join("speech")).map_err(failed)?;
                    let (samples, rate) = vv_ai::voice::speak(text, voice, speed.unwrap_or(1.0), &self.models, &|_, _| true)?;
                    write_wav(&file, &samples, 1, rate).map_err(failed)?;
                }
                let short: String = text.chars().take(32).collect();
                let mut m = self.describe(&file, format!("Voice, {short}"), Credit { author: "Local voice".into(), license: "Made on this machine".into(), source: voice.clone() })?;
                let mono = self.sound(&m)?;
                m.transcript = Some(vv_ai::speech::align(&mono, text).into());
                Ok(m)
            }
        }
    }

    /// Music is known by its score before it is rendered: where its file will be, how long it is and where its beats fall.
    fn outline(&self, request: &AssetRequest) -> Option<MediaItem> {
        let AssetRequest::Music { spec } = request else { return None };
        let file = self.library.join("music").join(format!("{}.wav", name_of(spec)));
        if file.exists() {
            return self.asset(request).ok();
        }
        let (seconds, made) = vv_audio::synth::outline_music(spec);
        let mood = serde_json::to_value(spec.mood).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default().replace('_', " ");
        let path = std::path::absolute(&file).unwrap_or(file);
        Some(MediaItem {
            id: 0,
            name: format!("Music, {mood}"),
            path: path.to_string_lossy().into_owned(),
            kind: vv_core::MediaKind::Audio,
            info: vv_core::MediaInfo { duration: seconds, has_audio: true, channels: 2, sample_rate: 48000, ..Default::default() },
            bin: None,
            tags: vec!["music".into(), mood],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis: Some(Analysis { beats: made.beats, downbeats: made.downbeats, beat_confidence: Some(1.0), bpm: Some(made.bpm), ..Default::default() }.into()),
            credit: Some(own("Composed by the app")),
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        })
    }

    fn hear(&self, project: &Project, sequence: Id, each: &mut dyn FnMut(&[f32])) -> bool {
        let (Some(core), Some(s)) = (self.core.upgrade(), project.sequence(sequence)) else { return false };
        let end = s.settings.rate.sample(s.duration(), s.settings.sample_rate);
        core.hear(project, sequence, 0..end, &mut |b| {
            each(b);
            true
        })
    }

    fn seen(&self, media: &MediaItem) -> Option<vv_ai::reframe::Seen> {
        serde_json::from_slice(&std::fs::read(self.sights(media)?).ok()?).ok()
    }

    fn keep_seen(&self, media: &MediaItem, seen: &vv_ai::reframe::Seen) {
        // It only saves time, so a full disk is no reason to stop.
        let Some(file) = self.sights(media) else { return };
        let Ok(data) = serde_json::to_vec(seen) else { return };
        let _ = file.parent().map(std::fs::create_dir_all);
        let _ = vv_core::persist::write_atomic(&file, &data);
    }

    fn heard(&self, media: &MediaItem, what: &str) -> Option<Vec<[f64; 2]>> {
        self.core.upgrade()?.recall(media, &format!("spans-{}", what.replace(|c: char| !c.is_ascii_alphanumeric(), "-")))
    }

    fn keep_heard(&self, media: &MediaItem, what: &str, found: &[[f64; 2]]) {
        if let Some(c) = self.core.upgrade() {
            c.retain(media, &format!("spans-{}", what.replace(|c: char| !c.is_ascii_alphanumeric(), "-")), &found);
        }
    }

    fn quick(&self, media: &MediaItem) -> PathBuf {
        self.core.upgrade().and_then(|c| c.cache.light(media)).map_or_else(|| PathBuf::from(&media.path), |l| l.file)
    }

    fn step_back(&self) {
        crate::jobs::step_back();
    }

    fn hands(&self) -> usize {
        self.core.upgrade().map_or(1, |c| c.hands())
    }

    fn find(&self, kind: &str, words: &str) -> Vec<(String, String)> {
        vv_library::search(kind_of(kind), words).into_iter().map(|a| (a.id.clone(), a.name.clone())).collect()
    }

    fn sound(&self, media: &MediaItem) -> vv_ai::Result<Vec<f32>> {
        if !media.info.has_audio {
            return Err(AiError::Invalid(format!("'{}' has no sound.", media.name)));
        }
        let _hold = self.core.upgrade().ok_or(AiError::Cancelled)?;
        crate::media::mono(Path::new(&media.path), 16000, &|_| true).map_err(AiError::Failed)
    }

    fn models(&self) -> PathBuf {
        self.models.clone()
    }
}
