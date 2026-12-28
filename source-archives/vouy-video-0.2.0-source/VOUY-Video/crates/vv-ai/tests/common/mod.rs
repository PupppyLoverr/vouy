//! A made-up library, and projects with footage that looks as if it had been analysed.
#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use vv_audio::synth::MusicSpec;
use vv_ai::{AiError, AssetRequest, Plan, Result, Toolbox};
use vv_core::edit::NewClip;
use vv_core::*;

pub const SOUNDS: &[(&str, &str, f64, f64)] = &[
    ("sound/whoosh-fast", "Fast whoosh", 0.5, 0.2),
    ("sound/whoosh-soft", "Soft whoosh", 0.9, 0.42),
    ("sound/whoosh-deep", "Deep whoosh", 1.5, 0.72),
    ("sound/swish-light", "Light swish", 0.28, 0.12),
    ("sound/impact-cinematic", "Cinematic impact", 3.6, 0.015),
    ("sound/impact-deep", "Deep impact", 2.6, 0.015),
    ("sound/boom-low", "Low boom", 2.2, 0.01),
    ("sound/riser-noise", "Noise riser", 4.0, 3.94),
    ("sound/riser-cymbal", "Reverse cymbal", 2.6, 2.54),
    ("sound/glitch-burst", "Glitch burst", 0.7, 0.02),
    ("sound/camera-shutter", "Camera shutter", 0.4, 0.01),
    ("sound/sea", "Sea waves", 16.0, 0.0),
    ("sound/wind", "Wind", 12.0, 0.0),
    ("sound/city", "City hum", 14.0, 0.0),
    ("sound/forest", "Forest", 14.0, 0.0),
];

/// Answers like the engine, without files.
pub struct Fake {
    pub voice: bool,
    pub library: bool,
    pub bpm: f64,
    /// How often music was composed, and how often music was listened to.
    pub composed: AtomicUsize,
    pub heard: AtomicUsize,
}

impl Default for Fake {
    fn default() -> Self {
        Fake { voice: true, library: true, bpm: 100.0, composed: AtomicUsize::new(0), heard: AtomicUsize::new(0) }
    }
}

impl Fake {
    fn music(&self, spec: &MusicSpec) -> MediaItem {
        let mut m = item(&format!("music-{:?}-{}-{}.wav", spec.mood, spec.seconds, spec.seed), MediaKind::Audio, spec.seconds);
        m.name = format!("Music, {:?}", spec.mood);
        m.tags = vec!["music".into()];
        m.analysis = Some(Arc::new(Analysis { beats: beats(self.bpm, spec.seconds), bpm: Some(self.bpm), ..Default::default() }));
        m
    }
}

pub fn item(name: &str, kind: MediaKind, seconds: f64) -> MediaItem {
    let picture = kind != MediaKind::Audio;
    MediaItem {
        id: 0,
        name: name.into(),
        path: format!("media/{name}"),
        kind,
        info: MediaInfo {
            duration: if kind == MediaKind::Image { 0.0 } else { seconds },
            width: if picture { 1920 } else { 0 },
            height: if picture { 1080 } else { 0 },
            rate: Rate::new(30, 1),
            has_video: picture,
            has_audio: kind != MediaKind::Image,
            channels: 2,
            sample_rate: 48000,
            ..Default::default()
        },
        bin: None,
        tags: vec![],
        rating: 0,
        label: 0,
        proxy: None,
        transcript: None,
        analysis: None,
        credit: None,
        waiting: None,
        input: None,
        offset: 0.0,
        rights: None,
    }
}

pub fn beats(bpm: f64, seconds: f64) -> Vec<f64> {
    (0..).map(|i| 0.1 + i as f64 * 60.0 / bpm).take_while(|t| *t < seconds).collect()
}

impl Toolbox for Fake {
    fn asset(&self, r: &AssetRequest) -> Result<MediaItem> {
        match r {
            AssetRequest::Library { id } | AssetRequest::Made { id, .. } => {
                let s = SOUNDS.iter().find(|s| s.0 == id && self.library).ok_or_else(|| AiError::Invalid(format!("There is no library item '{id}'.")))?;
                let mut m = item(&format!("{}.wav", s.0), MediaKind::Audio, s.2);
                m.name = s.1.into();
                m.tags = vec!["sound".into(), format!("hit:{}", s.3)];
                Ok(m)
            }
            AssetRequest::Music { spec } => {
                if !self.library {
                    return Err(AiError::Failed("The disk is full.".into()));
                }
                self.composed.fetch_add(1, Ordering::Relaxed);
                // The file that was made tells itself apart from its description.
                let mut m = self.music(spec);
                m.tags.push("made".into());
                Ok(m)
            }
            AssetRequest::Speech { text, .. } => {
                if !self.voice {
                    return Err(AiError::ModelMissing { id: "voice-en".into(), name: "English voice".into(), megabytes: 60.0 });
                }
                let words = say(text, 0.1, "");
                let end = words.last().map_or(0.5, |w| w.end) + 0.2;
                let mut m = item(&format!("speech-{}.wav", text.chars().take(24).filter(|c| c.is_alphanumeric()).collect::<String>()), MediaKind::Audio, end);
                m.transcript = Some(Arc::new(Transcript { language: "en".into(), words, engine: "test".into() }));
                Ok(m)
            }
        }
    }

    fn outline(&self, r: &AssetRequest) -> Option<MediaItem> {
        match r {
            AssetRequest::Music { spec } if self.library => Some(self.music(spec)),
            _ => None,
        }
    }

    fn find(&self, kind: &str, words: &str) -> Vec<(String, String)> {
        let want: Vec<String> = words.to_lowercase().split_whitespace().map(str::to_string).collect();
        match kind {
            "sound" if self.library => {
                let mut v: Vec<(usize, &(&str, &str, f64, f64))> = SOUNDS.iter().map(|s| (want.iter().filter(|w| s.1.to_lowercase().split(' ').any(|n| n == w.as_str())).count(), s)).filter(|v| v.0 > 0).collect();
                v.sort_by_key(|v| std::cmp::Reverse(v.0));
                v.into_iter().map(|v| (v.1.0.into(), v.1.1.into())).collect()
            }
            _ => vec![],
        }
    }

    /// Bursts where words are, clicks on beats, and a low hum otherwise.
    fn sound(&self, m: &MediaItem) -> Result<Vec<f32>> {
        if !m.info.has_audio {
            return Err(AiError::Invalid("No sound.".into()));
        }
        if m.tags.iter().any(|t| t == "music") {
            self.heard.fetch_add(1, Ordering::Relaxed);
        }
        let n = (m.info.duration.min(1300.0) * 16000.0) as usize;
        let mut v: Vec<f32> = (0..n).map(|i| ((i * 7919 % 1000) as f32 / 1000.0 - 0.5) * 0.002).collect();
        if let Some(t) = &m.transcript {
            for w in &t.words {
                for i in (w.start * 16000.0) as usize..((w.end * 16000.0) as usize).min(n) {
                    let x = i as f32 / 16000.0;
                    v[i] += 0.22 * (x * 900.0).sin() * (0.7 + 0.3 * (x * 31.0).sin());
                }
            }
        } else if let Some(a) = m.analysis.as_ref().filter(|a| !a.beats.is_empty()) {
            for (k, b) in a.beats.iter().enumerate() {
                let from = (b * 16000.0) as usize;
                for i in from..(from + 1600).min(n) {
                    let x = (i - from) as f32 / 16000.0;
                    v[i] += if k % 4 == 0 { 0.6 } else { 0.35 } * (x * 500.0).sin() * (-x * 40.0).exp();
                }
            }
        }
        Ok(v)
    }

    fn models(&self) -> std::path::PathBuf {
        "/nowhere".into()
    }
}

/// Words at a normal pace, with pauses after sentences.
pub fn say(text: &str, from: f64, speaker: &str) -> Vec<Word> {
    let mut at = from;
    text.split_whitespace()
        .map(|w| {
            let len = 0.12 + 0.05 * w.trim_matches(|c: char| !c.is_alphanumeric()).chars().count() as f64;
            let x = Word { text: w.into(), start: at, end: at + len, confidence: 0.9, speaker: speaker.into() };
            at += len + if w.ends_with(['.', '?', '!']) { 0.9 } else { 0.06 };
            x
        })
        .collect()
}

pub fn shot(start: f64, end: f64, k: usize, tags: &[&str]) -> Shot {
    let f = |a: usize, m: usize| ((k * a + 3) % m) as f32 / m as f32;
    let color = [0.25 + 0.4 * f(7, 11), 0.25 + 0.35 * f(5, 13), 0.2 + 0.4 * f(3, 7)];
    Shot {
        start,
        end,
        brightness: (color[0] + color[1] + color[2]) / 3.0,
        motion: f(11, 17),
        sharpness: 0.4 + 0.5 * f(13, 19),
        colorfulness: 0.1 + 0.3 * f(3, 5),
        color,
        focus: [0.3 + 0.4 * f(3, 11), 0.4],
        faces: if k % 4 == 1 { vec![[0.4, 0.2, 0.15, 0.25]] } else { vec![] },
        camera: ["static", "pan_left", "pan_right", "push_in", "tilt_up"][k % 5].into(),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        score: 0.3 + 0.6 * f(17, 23),
        descriptor: (0..16).map(|i| ((k * (i + 3) * 37 + i * 11) % 101) as f32 / 101.0 - 0.5).collect(),
    }
}

const TAGS: &[&[&str]] = &[&["wide", "sea", "sunset"], &["person", "medium"], &["city", "street", "wide"], &["mountain", "aerial"], &["hand", "detail"], &["forest", "tree"], &["night", "city"], &["food", "detail"], &["dog", "medium"], &["car", "street"]];

/// Footage with `shots` shots of about four seconds.
pub fn footage(name: &str, shots: usize, k: usize) -> MediaItem {
    let mut at = 0.0;
    let list: Vec<Shot> = (0..shots)
        .map(|i| {
            let len = 2.6 + ((i * 5 + k * 3) % 7) as f64 * 0.7;
            at += len;
            shot(at - len, at, i * 3 + k * 31, TAGS[(i + k) % TAGS.len()])
        })
        .collect();
    let mut m = item(name, MediaKind::Video, at);
    m.info.rate = [Rate::new(30, 1), Rate::new(24000, 1001), Rate::new(60, 1)][k % 3];
    m.analysis = Some(Arc::new(Analysis { shots: list, ..Default::default() }));
    m
}

pub fn photo(name: &str, tags: &[&str], w: u32, h: u32) -> MediaItem {
    let mut m = item(name, MediaKind::Image, 0.0);
    (m.info.width, m.info.height) = (w, h);
    m.tags = tags.iter().map(|t| t.to_string()).collect();
    m
}

pub const SPEECH: &str = "Hello everybody and welcome. Um today we talk about the sea and why it matters. We we went to the coast last summer. \
    The waves were huge and the boat was tiny. Have you ever seen a storm from a small boat? It changed my life in 3 minutes. \
    The city was loud when we came back. So uh I moved to the mountains. The mountains are quiet and the air is clean. \
    The mountains are quiet and the air is very clean. My dog loves the forest there. That is the whole story and I never went back.";

pub fn interview(name: &str, text: &str, speaker: &str) -> MediaItem {
    let words = say(text, 0.8, speaker);
    let end = words.last().map_or(5.0, |w| w.end) + 1.5;
    let mut m = item(name, MediaKind::Video, end);
    m.analysis = Some(Arc::new(Analysis { shots: vec![Shot { camera: "static".into(), motion: 0.05, ..shot(0.0, end, 1, &["person", "medium"]) }], ..Default::default() }));
    m.transcript = Some(Arc::new(Transcript { language: "en".into(), words, engine: "test".into() }));
    m
}

pub fn song(name: &str, bpm: f64, seconds: f64) -> MediaItem {
    let mut m = item(name, MediaKind::Audio, seconds);
    m.tags = vec!["music".into()];
    m.analysis = Some(Arc::new(Analysis { beats: beats(bpm, seconds), bpm: Some(bpm), ..Default::default() }));
    m
}

pub fn settings(w: u32, h: u32, rate: Rate) -> SequenceSettings {
    SequenceSettings { width: w, height: h, rate, ..Default::default() }
}

/// Frame shapes and rates that every planner has to work with.
pub fn shapes() -> Vec<SequenceSettings> {
    vec![
        settings(1920, 1080, Rate::new(30, 1)),
        settings(1080, 1920, Rate::new(30000, 1001)),
        settings(1920, 1080, Rate::new(24000, 1001)),
        settings(3840, 2160, Rate::new(25, 1)),
        settings(1080, 1080, Rate::new(60, 1)),
    ]
}

pub struct Build {
    pub e: Editor,
}

impl Build {
    pub fn new(s: SequenceSettings) -> Self {
        Build { e: Editor::new(Project::with_settings("Coast trip", s)) }
    }

    pub fn run(&mut self, c: Command) -> Id {
        let o = self.e.apply(c.clone()).unwrap_or_else(|e| panic!("{c:?}: {e}"));
        o.created.last().copied().unwrap_or(0)
    }

    pub fn media(&mut self, m: MediaItem) -> Id {
        self.e.apply(Command::AddMedia { item: Box::new(m) }).unwrap().first()
    }

    pub fn project(&self) -> Project {
        (**self.e.project()).clone()
    }

    pub fn track(&self, kind: TrackKind, i: usize) -> Id {
        self.e.project().active().tracks_of(kind).nth(i).unwrap().id
    }

    pub fn rate(&self) -> Rate {
        self.e.project().active().settings.rate
    }

    /// Picture and sound of a file, end to end.
    pub fn append(&mut self, media: Id, from: f64, to: f64) {
        self.run(Command::AddMediaClip { media, video_track: None, audio_track: None, start: 0, src_in: from, src_out: Some(to), placement: Placement::Append });
    }

    pub fn clip(&mut self, track: Id, media: Id, start: i64, src_in: f64, frames: i64) -> Id {
        self.run(Command::AddClip { track, clip: Box::new(NewClip { src_in, duration: Some(frames), ..NewClip::new(Content::Media { media }, start) }), placement: Placement::Overwrite })
    }
}

/// An interview on the timeline with music under it, and spare footage in the browser.
pub fn talk(s: SequenceSettings) -> Build {
    let mut b = Build::new(s);
    let m = b.media(interview("interview.mp4", SPEECH, "Anna"));
    let end = b.e.project().media(m).unwrap().info.duration;
    b.append(m, 0.0, end);
    let song = b.media(song("calm song.wav", 96.0, 200.0));
    let t = b.track(TrackKind::Audio, 1);
    let n = b.e.project().active().duration();
    b.clip(t, song, 0, 0.0, n);
    b.media(footage("holiday.mp4", 12, 2));
    b.media(photo("mountain lake.jpg", &["mountain", "lake"], 4000, 3000));
    b
}

/// Applies a plan like the engine does, with some steps left out.
pub fn apply(project: &Project, plan: &Plan, keep: impl Fn(usize) -> bool) -> std::result::Result<Project, String> {
    let mut starts = vec![];
    let mut probe = Editor::new(project.clone());
    probe
        .transact("Try", |t| {
            for s in &plan.steps {
                starts.push(t.project().next_id);
                for c in &s.commands {
                    t.apply(c.clone())?;
                }
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    let mut e = Editor::new(project.clone());
    e.transact("Plan", |t| {
        for (i, s) in plan.steps.iter().enumerate().filter(|(i, s)| s.required || keep(*i)) {
            t.reserve_ids(starts[i]);
            for c in &s.commands {
                t.apply(c.clone())?;
            }
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    Ok((**e.project()).clone())
}

/// Everything a plan has to be: it runs, it leaves a sound project, its steps can be switched off, and its words are clean.
pub fn verify(project: &Project, plan: &Plan) -> Project {
    let done = vv_ai::check(project, plan).unwrap_or_else(|e| panic!("{}: {e}", plan.title));
    let bad = query::problems(&done);
    assert!(bad.is_empty(), "{}: {bad:?}", plan.title);
    let mut words: Vec<&str> = vec![&plan.title, &plan.summary];
    words.extend(plan.warnings.iter().map(String::as_str));
    assert!(!plan.title.is_empty() && !plan.summary.is_empty());
    for s in &plan.steps {
        assert!(!s.title.is_empty() && !s.commands.is_empty(), "{s:?}");
        assert!((0.0..=1.0).contains(&s.confidence), "{s:?}");
        assert!(s.at.is_none_or(|a| a[0] <= a[1] && a[1] >= 0), "{:?} {:?}", s.title, s.at);
        words.extend([s.title.as_str(), s.reason.as_str()]);
    }
    for w in words {
        assert!(!w.contains('\u{2014}') && !w.contains("NaN") && !w.contains("inf "), "{w}");
    }
    let optional: Vec<usize> = (0..plan.steps.len()).filter(|i| !plan.steps[*i].required).collect();
    // All of them for short plans, a sample for long ones.
    let hop = optional.len().div_ceil(24).max(1);
    for off in optional.iter().step_by(hop) {
        let p = apply(project, plan, |i| i != *off).unwrap_or_else(|e| panic!("{} without '{}': {e}", plan.title, plan.steps[*off].title));
        let bad = query::problems(&p);
        assert!(bad.is_empty(), "{} without '{}': {bad:?}", plan.title, plan.steps[*off].title);
    }
    for keep in [0usize, 1] {
        let p = apply(project, plan, |i| i % 2 == keep).unwrap_or_else(|e| panic!("{} with half of its steps: {e}", plan.title));
        assert!(query::problems(&p).is_empty());
    }
    let p = apply(project, plan, |_| false).unwrap_or_else(|e| panic!("{} with required steps only: {e}", plan.title));
    assert!(query::problems(&p).is_empty());
    done
}
