//! ElevenLabs: speech, sounds, music, lip sync, pictures and video, and speech written down. https://elevenlabs.io/docs

use super::desk::{Desk, Look, Pace, Run, Takes, base64_of};
use super::hearing::{Heard, HeardWord, Hears};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task, VoiceKind};
use crate::credentials::Store;
use crate::net::{self, Form, Request, mime_of};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct ElevenLabs(pub Desk);

const FORMAT: &str = "mp3_44100_128";
const HEARS: &str = "scribe_v3";
/// Pages of a hundred voices each.
const MOST_PAGES: usize = 20;

fn usual(task: Task) -> Option<&'static str> {
    Some(match task {
        Task::TextToSpeech => "eleven_multilingual_v2",
        Task::SoundEffect => "eleven_text_to_sound_v2",
        Task::Music => "music_v2_5",
        Task::LipSync => "eleven_lipsync_v1",
        Task::TextToVideo | Task::ImageToVideo => "veo-3.1-fast-generate-001",
        Task::TextToImage | Task::ImageToImage => "gemini-3.1-flash-image",
        _ => return None,
    })
}

/// The most pictures that a model draws from.
fn most_pictures(model: &str) -> usize {
    match model {
        "gemini-2.5-flash-image" | "gpt-image-1" | "gpt-image-1.5" => 5,
        "gemini-3.1-flash-image" | "gemini-3.1-flash-lite-image" => 14,
        _ => 10,
    }
}

fn takes(task: Task, model: &str) -> Takes {
    match task {
        Task::ImageToImage => Takes::pictures(1, most_pictures(model)),
        // The first frame, and the last one if there are two.
        Task::ImageToVideo => Takes::pictures(1, 2),
        Task::LipSync => Takes { sounds: (1, 1), ..Takes::videos(1, 1) },
        _ => Takes::NOTHING,
    }
}

impl ElevenLabs {
    pub fn new(store: Arc<Store>) -> Self {
        ElevenLabs(Desk {
            store,
            id: "elevenlabs",
            name: "ElevenLabs",
            base: "https://api.elevenlabs.io",
            key_url: "https://elevenlabs.io/app/settings/api-keys",
            pace: Pace::every(3),
            takes,
        })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        Ok(request.header("xi-api-key", self.0.key()?))
    }

    /// A voice of the account by id or name, with what the service says of it. An empty name takes a voice that the service offers
    /// to everybody, never simply the first one.
    fn voice(&self, wanted: &str, go: &dyn Fn() -> bool) -> Result<(VoiceKind, String, String)> {
        let wanted = wanted.trim();
        // The whole list, so that the name in question goes nowhere before the person has agreed.
        let (mut voices, mut next) = (vec![], String::new());
        for _ in 0..MOST_PAGES {
            let place = self.0.url(&format!("/v2/voices?page_size=100{next}"))?;
            let list = net::expect_json(self.0.name, self.signed(Request::get(place))?, go)?;
            voices.extend(list["voices"].as_array().cloned().unwrap_or_default());
            match list["next_page_token"].as_str().filter(|t| list["has_more"] == true && !t.is_empty()) {
                Some(token) => next = format!("&next_page_token={}", net::percent(token)),
                None => break,
            }
        }
        let id = |v: &Value| v["voice_id"].as_str().unwrap_or("").to_owned();
        let name = |v: &Value| v["name"].as_str().unwrap_or("").to_lowercase();
        let kind = |v: &Value| match v["category"].as_str().unwrap_or("") {
            "premade" => VoiceKind::Stock,
            "cloned" | "professional" | "famous" => VoiceKind::Copied,
            _ => VoiceKind::Unknown,
        };
        voices.retain(|v| !id(v).is_empty());
        if wanted.is_empty() {
            let stock = voices.iter().find(|v| kind(v) == VoiceKind::Stock);
            return stock.map(|v| (VoiceKind::Stock, id(v), v["name"].as_str().unwrap_or("").to_owned())).ok_or_else(|| {
                ConnectError::Invalid("Your ElevenLabs account lists no stock voice, and no voice was named. Nothing was sent.".into())
            });
        }
        let low = wanted.to_lowercase();
        let by = |f: &dyn Fn(&Value) -> bool| voices.iter().find(|v| f(v));
        let found = by(&|v| id(v) == wanted).or_else(|| by(&|v| name(v) == low)).or_else(|| by(&|v| name(v).starts_with(&low)));
        match found {
            Some(v) => Ok((kind(v), id(v), v["name"].as_str().unwrap_or(wanted).to_owned())),
            // Ids are 20 letters and digits. One that is not in the account may be anybody's.
            None if wanted.len() >= 18 && wanted.bytes().all(|b| b.is_ascii_alphanumeric()) => Ok((VoiceKind::Unknown, wanted.to_owned(), wanted.to_owned())),
            None => Err(ConnectError::Invalid(format!("Your ElevenLabs account has no voice called {wanted}."))),
        }
    }

    fn sound(&self, run: &Run) -> Result<Vec<Output>> {
        let job = run.job;
        let (path, body) = match run.task {
            Task::TextToSpeech => {
                let text = run.prompt()?;
                let mut body = json!({"text": text, "model_id": run.model});
                if let Some(seed) = job.seed {
                    body["seed"] = (seed & 0xffff_ffff).into();
                }
                (format!("/v1/text-to-speech/{}", net::percent(&self.voice(&job.voice, &|| run.go())?.1)), body)
            }
            Task::SoundEffect => {
                let mut body = json!({"text": run.prompt()?, "model_id": run.model});
                if job.seconds.is_some() {
                    body["duration_seconds"] = run.seconds(5.0, 0.5, 30.0)?.into();
                }
                ("/v1/sound-generation".to_owned(), body)
            }
            _ => {
                let mut body = json!({"prompt": run.prompt()?, "model_id": run.model});
                if job.seconds.is_some() {
                    body["music_length_ms"] = ((run.seconds(30.0, 3.0, 600.0)? * 1000.0).round() as u64).into();
                }
                ("/v1/music".to_owned(), body)
            }
        };
        let request = Request::post(self.0.url(&format!("{path}?output_format={FORMAT}"))?).json(&run.with_extra(body));
        let reply = run.direct(self.signed(request)?)?;
        let id = ["request-id", "song-id", "history-item-id"].iter().find_map(|h| reply.head.header(h)).unwrap_or("").to_owned();
        Ok(vec![run.save_bytes(&reply.body, &reply.head.content_type(), &id)?])
    }

    fn lip_sync(&self, run: &Run) -> Result<Vec<Output>> {
        let form = Form::new().text("model_id", &run.model).file("video_file", run.input("video")?).file("audio_file", run.input("audio")?);
        let form = super::desk::extra_fields(form, &run.job.extra);
        let made = run.create(self.signed(Request::post(self.0.url("/v1/lipsync")?).form(form))?)?;
        let id = made["lipsync_id"].as_str().ok_or_else(|| self.0.strange())?;
        let done = self.follow(run, id, &format!("/v1/lipsync/{}", net::percent(id)))?;
        let place = super::desk::addresses(&done["outputs"]["synced_video"]);
        place.iter().take(1).map(|url| run.save_url(url, &[], id)).collect()
    }

    fn video(&self, run: &Run) -> Result<Vec<Output>> {
        let veo = run.model.starts_with("veo");
        let newest = run.model == "bytedance-seedance-v2.5";
        let seconds = if veo { run.step_of(8, &[4, 6, 8])? } else { run.seconds(5.0, 4.0, if newest { 30.0 } else { 15.0 })?.ceil() as u32 };
        let resolution = match run.model.as_str() {
            _ if veo => run.resolution("1080p", &[("720p", 720), ("1080p", 1080), ("4K", 2160)]),
            "bytedance-seedance-v2-fast" | "bytedance-seedance-v2-mini" => run.resolution("720p", &[("480p", 480), ("720p", 720)]),
            _ => run.resolution("1080p", &[("480p", 480), ("720p", 720), ("1080p", 1080), ("4k", 2160)]),
        };
        let shape = if veo {
            run.ratio(&["16:9", "9:16"])
        } else if newest && run.task == Task::ImageToVideo {
            "auto"
        } else {
            run.ratio(&["21:9", "16:9", "4:3", "1:1", "3:4", "9:16"])
        };
        let mut body = json!({
            "model_id": run.model,
            "prompt": run.prompt()?,
            "aspect_ratio": shape,
            "resolution": resolution,
            "duration_secs": seconds,
        });
        if let Some(seed) = run.job.seed.filter(|_| !newest) {
            body["seed"] = (seed & 0xffff_ffff).into();
        }
        if run.task == Task::ImageToVideo {
            for (image, frame) in run.inputs("image").into_iter().zip(["start_frame", "end_frame"]) {
                body[frame] = inline(image)?;
            }
        }
        self.flow(run, "video", body)
    }

    fn picture(&self, run: &Run) -> Result<Vec<Output>> {
        let shapes: &[&str] = match run.model.as_str() {
            "gpt-image-1" | "gpt-image-1.5" => &["1:1", "3:2", "2:3"],
            m if m.starts_with("bytedance") => &["1:1", "3:4", "4:3", "9:16", "16:9"],
            _ => &["1:1", "2:3", "3:2", "3:4", "4:3", "4:5", "5:4", "9:16", "16:9", "21:9"],
        };
        let mut body = json!({"model_id": run.model, "prompt": run.prompt()?});
        // An edit keeps the shape of its picture, unless the job names one.
        if run.job.width.is_some() || run.task == Task::TextToImage {
            body["aspect_ratio"] = run.ratio(shapes).into();
        }
        let sizes: &[(&str, u32)] = match run.model.as_str() {
            "gemini-2.5-flash-image" | "gpt-image-1" | "gpt-image-1.5" => &[],
            "gemini-3.1-flash-lite-image" => &[("1K", 1024)],
            "bytedance-seedream-5-pro" => &[("1K", 1024), ("2K", 2048)],
            "bytedance-seedream-5-lite" => &[("2K", 2048), ("3K", 3072)],
            _ => &[("1K", 1024), ("2K", 2048), ("4K", 4096)],
        };
        if !sizes.is_empty() {
            let long = run.job.width.zip(run.job.height).map(|(w, h)| w.max(h));
            // 1920 is close enough to the 2K of these models, and 1280 to 1K.
            let size = long.map_or(Some(&sizes[0]), |l| sizes.iter().find(|(_, s)| f64::from(l) <= f64::from(*s) * 1.3).or(sizes.last()));
            body["resolution"] = size.map_or("1K", |(name, _)| name).into();
        }
        if let Some(seed) = run.job.seed.filter(|_| run.model.starts_with("bytedance")) {
            body["seed"] = (seed & 0x7fff_ffff).into();
        }
        if run.task == Task::ImageToImage {
            body["images"] = run.inputs("image").into_iter().map(inline).collect::<Result<Vec<_>>>()?.into();
        }
        self.flow(run, "image", body)
    }

    /// Pictures and video go the same way.
    fn flow(&self, run: &Run, kind: &str, body: Value) -> Result<Vec<Output>> {
        let made = run.create(self.signed(Request::post(self.0.url(&format!("/v1/flows/{kind}"))?).json(&run.with_extra(body)))?)?;
        let id = made["id"].as_str().ok_or_else(|| self.0.strange())?;
        let done = self.follow(run, id, &format!("/v1/flows/{kind}/{}", net::percent(id)))?;
        Ok(vec![run.save_url(done["content_url"].as_str().ok_or_else(|| self.0.strange())?, &[], id)?])
    }

    fn follow(&self, run: &Run, id: &str, path: &str) -> Result<Value> {
        let place = self.0.url(path)?;
        let headers = self.signed(Request::get(place.clone()))?.headers;
        // No way to stop these jobs is documented, so a cancel only stops the waiting.
        run.wait(id, &|| Request { headers: headers.clone(), ..Request::get(place.clone()) }, &read, None)
    }
}

fn inline(image: &Path) -> Result<Value> {
    Ok(json!({"type": "inline_base64", "content_base64": base64_of(image)?, "mime_type": mime_of(image)}))
}

fn read(made: &Value) -> Look {
    let why = || ["failure_reason", "error_message", "error", "rejection_reason"].iter().find_map(|k| net::message_of(&made[*k])).unwrap_or_default();
    match made["status"].as_str().or(made["state"].as_str()).unwrap_or("") {
        "completed" => Look::Done(made.clone()),
        "failed" => Look::Failed(why()),
        "rejected" => Look::Failed(format!("the job was rejected. {}", why())),
        "generating" | "processing" => Look::Waiting(None, "Making it".into()),
        _ => Look::Waiting(Some(0.0), "In the queue".into()),
    }
}

impl Provider for ElevenLabs {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Speech, sound effects, music, lip sync, pictures and video from other makers, and speech written down. Pictures and video need the Pro plan or a larger one.",
            &[
                "eleven_multilingual_v2",
                "eleven_v4",
                "eleven_v4_turbo",
                "eleven_v3",
                "eleven_flash_v2_5",
                "eleven_text_to_sound_v2",
                "eleven_text_to_sound_v3",
                "music_v2_5",
                "eleven_lipsync_v1",
                "veo-3.1-generate-001",
                "veo-3.1-fast-generate-001",
                "bytedance-seedance-v2.5",
                "gemini-3.1-flash-image",
                "gemini-3-pro-image",
                "gpt-image-2.6-flare",
                "gpt-image-2.6-sunburst",
                "bytedance-seedream-5-pro",
            ],
            "ElevenLabs charges credits of your plan. Speech is charged by the length of the text.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        let plan = self.0.look(self.signed(Request::get(self.0.url("/v1/user/subscription")?))?)?;
        let left = plan["character_limit"].as_i64().zip(plan["character_count"].as_i64()).map(|(all, used)| (all - used).max(0));
        Ok(match left {
            Some(left) => format!("The key works. {left} credits are left in this period."),
            None => "The key works.".into(),
        })
    }

    fn estimate(&self, job: &Job) -> Option<String> {
        let count = job.prompt.trim().chars().count();
        (job.task == Some(Task::TextToSpeech) && count > 0)
            .then(|| format!("{count} characters of text. How many credits that takes depends on the model and your plan."))
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &usual).map(|_| ())
    }

    fn copies(&self, job: &Job) -> Result<Copies> {
        self.0.copies(job, &self.info(), &usual, false, Some(&|v| self.voice(v, &|| true)))
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        let run = Run::new(&self.0, job, dir, progress, &usual)?;
        self.0.key()?;
        let outputs = match run.task {
            Task::LipSync => self.lip_sync(&run)?,
            Task::TextToVideo | Task::ImageToVideo => self.video(&run)?,
            Task::TextToImage | Task::ImageToImage => self.picture(&run)?,
            _ => self.sound(&run)?,
        };
        run.done(outputs, None)
    }

    fn hears(&self) -> Option<Hears> {
        Some(Hears { model: HEARS.into(), longest: None })
    }

    fn hear(&self, sound: &Path, language: &str, progress: &dyn Fn(f64, &str) -> bool) -> Result<Heard> {
        let mut form = Form::new().text("model_id", HEARS).text("timestamps_granularity", "word").text("diarize", "true").text("tag_audio_events", "false");
        if !language.is_empty() {
            form = form.text("language_code", language);
        }
        let said = self.0.listen(self.signed(Request::post(self.0.url("/v1/speech-to-text")?).form(form.file("file", sound)))?, progress)?;
        let words = said["words"].as_array().ok_or_else(|| self.0.strange())?.iter().filter(|w| w["type"].as_str().is_none_or(|t| t == "word"));
        let words = words.filter_map(|w| {
            let (start, end) = (w["start"].as_f64()?, w["end"].as_f64()?);
            Some(HeardWord { text: w["text"].as_str()?.trim().into(), start, end, speaker: w["speaker_id"].as_str().unwrap_or("").into() })
        });
        Ok(Heard::new(said["language_code"].as_str().unwrap_or(language), words.collect(), HEARS))
    }
}
