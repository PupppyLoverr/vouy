//! Runway's developer API. https://docs.dev.runwayml.com/api

use super::desk::{Desk, Look, Pace, Run, Takes};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task};
use super::likeness::listed;
use crate::credentials::Store;
use crate::net::{self, Form, Request, mime_of};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct Runway(pub Desk);

/// What a video model takes: sizes for text, sizes with a first picture, lengths.
struct Video {
    id: &'static str,
    text: &'static [&'static str],
    image: &'static [&'static str],
    lengths: &'static [u32],
}

const WIDE: &[&str] = &["1280:720", "720:1280"];
const VEO: &[&str] = &["1280:720", "720:1280", "1080:1920", "1920:1080"];
const VIDEO: &[Video] = &[
    Video { id: "gen4.5", text: WIDE, image: &["1280:720", "720:1280", "1104:832", "960:960", "832:1104", "1584:672"], lengths: &[2, 3, 4, 5, 6, 7, 8, 9, 10] },
    Video {
        id: "gen4_turbo",
        text: &[],
        image: &["1280:720", "720:1280", "1104:832", "960:960", "832:1104", "1584:672"],
        lengths: &[2, 3, 4, 5, 6, 7, 8, 9, 10],
    },
    Video { id: "veo3.1", text: VEO, image: VEO, lengths: &[4, 6, 8] },
    Video { id: "veo3.1_fast", text: VEO, image: VEO, lengths: &[4, 6, 8] },
];
const IMAGE: &[&str] = &[
    "1024:1024",
    "1080:1080",
    "1168:880",
    "1360:768",
    "1440:1080",
    "1080:1440",
    "1808:768",
    "1920:1080",
    "1080:1920",
    "2112:912",
    "1280:720",
    "720:1280",
    "720:720",
    "960:720",
    "720:960",
    "1680:720",
];

/// The voices that Runway offers to everybody.
const VOICES: &[&str] = &[
    "Maya", "Arjun", "Serene", "Bernard", "Billy", "Mark", "Clint", "Mabel", "Chad", "Leslie", "Eleanor", "Elias", "Elliot", "Grungle", "Brodie", "Sandra", "Kirk",
    "Kylie", "Lara", "Lisa", "Malachi", "Marlene", "Martin", "Miriam", "Monster", "Paula", "Pip", "Rusty", "Ragnar", "Xylar", "Maggie", "Jack", "Katie", "Noah",
    "James", "Rina", "Ella", "Mariah", "Frank", "Claudia", "Niki", "Vincent", "Kendrick", "Myrna", "Tom", "Wanda", "Benjamin", "Kiana", "Rachel",
];

/// The voices of Runway have names. Everything else is the id of a voice of the user.
fn is_own(voice: &str) -> bool {
    voice.len() > 20 || voice.contains(|c: char| c.is_ascii_digit() || c == '-')
}

fn usual(task: Task) -> Option<&'static str> {
    Some(match task {
        Task::TextToVideo | Task::ImageToVideo => "gen4.5",
        Task::VideoToVideo => "aleph2",
        Task::TextToImage | Task::ImageToImage => "gen4_image",
        Task::TextToSpeech => "eleven_multilingual_v2",
        Task::SoundEffect => "eleven_text_to_sound_v2",
        Task::Music => "eleven_music_v2_5",
        Task::Upscale => "magnific_video_upscaler_creative",
        _ => return None,
    })
}

fn takes(task: Task, _: &str) -> Takes {
    match task {
        Task::ImageToVideo => Takes::pictures(1, 1),
        Task::VideoToVideo | Task::Upscale => Takes::videos(1, 1),
        Task::TextToImage => Takes::pictures(0, 3),
        Task::ImageToImage => Takes::pictures(1, 3),
        _ => Takes::NOTHING,
    }
}

impl Runway {
    pub fn new(store: Arc<Store>) -> Self {
        Runway(Desk {
            store,
            id: "runway",
            name: "Runway",
            base: "https://api.dev.runwayml.com",
            key_url: "https://dev.runwayml.com",
            // The documentation asks for at least 5 seconds between two looks.
            pace: Pace::every(5),
            takes,
        })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        let (name, value) = self.0.bearer()?;
        Ok(request.header(&name, value).header("X-Runway-Version", "2024-11-06"))
    }

    /// Sends a file to Runway's short-term storage and returns its address there.
    fn upload(&self, run: &Run, file: &Path) -> Result<String> {
        run.say(0.01, "Uploading")?;
        let who = self.0.name;
        let ending = net::extension_of(mime_of(file)).unwrap_or("bin");
        // The real name of the file may say something private.
        let ask = self.signed(Request::post(self.0.url("/v1/uploads")?).json(&json!({"filename": format!("input.{ending}"), "type": "ephemeral"})))?;
        let place = net::expect_json(who, ask, &|| run.go())?;
        let (Some(target), Some(uri)) = (place["uploadUrl"].as_str(), place["runwayUri"].as_str()) else { return Err(self.0.strange()) };
        let mut form = Form::new();
        for (name, value) in place["fields"].as_object().into_iter().flatten() {
            form = form.text(name, value.as_str().unwrap_or(""));
        }
        // No key here: this goes to a storage service.
        net::expect(who, Request::post(target).form(form.file("file", file)), &|| run.go())?;
        Ok(uri.to_owned())
    }

    fn body(&self, run: &Run) -> Result<(&'static str, Value)> {
        let job = run.job;
        let mut body = json!({"model": run.model});
        if let Some(seed) = job.seed.filter(|_| !matches!(run.task, Task::TextToSpeech | Task::SoundEffect | Task::Music | Task::Upscale)) {
            body["seed"] = (seed & 0xffff_ffff).into();
        }
        let path = match run.task {
            Task::TextToVideo | Task::ImageToVideo => {
                let model = VIDEO.iter().find(|v| v.id == run.model).unwrap_or(&VIDEO[0]);
                let from_image = run.task == Task::ImageToVideo;
                let sizes = if from_image { model.image } else { model.text };
                if sizes.is_empty() {
                    return Err(ConnectError::Invalid(format!("{} needs a picture to start from. Add one, or choose gen4.5.", run.model)));
                }
                body["ratio"] = run.ratio(sizes).into();
                body["duration"] = run.step_of(if model.lengths.contains(&5) { 5 } else { 8 }, model.lengths)?.into();
                if from_image {
                    let image = self.upload(run, run.input("image")?)?;
                    body["promptImage"] = json!([{"uri": image, "position": "first"}]);
                    if !job.prompt.trim().is_empty() || run.model != "gen4_turbo" {
                        body["promptText"] = run.prompt()?.into();
                    }
                    "/v1/image_to_video"
                } else {
                    body["promptText"] = run.prompt()?.into();
                    "/v1/text_to_video"
                }
            }
            Task::VideoToVideo => {
                body["promptText"] = run.prompt()?.into();
                body["videoUri"] = self.upload(run, run.input("video")?)?.into();
                "/v1/video_to_video"
            }
            Task::TextToImage | Task::ImageToImage => {
                body["promptText"] = run.prompt()?.into();
                body["ratio"] = run.ratio(IMAGE).into();
                let images = run.inputs("image");
                if !images.is_empty() {
                    body["referenceImages"] = images.iter().map(|i| Ok(json!({"uri": self.upload(run, i)?}))).collect::<Result<Vec<_>>>()?.into();
                }
                "/v1/text_to_image"
            }
            Task::TextToSpeech => {
                body["promptText"] = run.prompt()?.into();
                let voice = job.voice.trim();
                body["voice"] = if is_own(voice) {
                    json!({"type": "custom", "id": voice})
                } else {
                    json!({"type": "runway-preset", "presetId": if voice.is_empty() { "Maya" } else { voice }})
                };
                "/v1/text_to_speech"
            }
            Task::SoundEffect => {
                body["promptText"] = run.prompt()?.into();
                if job.seconds.is_some() {
                    body["duration"] = run.seconds(5.0, 0.5, 30.0)?.into();
                }
                "/v1/sound_effect"
            }
            Task::Music => {
                body["promptText"] = run.prompt()?.into();
                if let Some(seconds) = job.seconds {
                    body["duration"] = (seconds.ceil() as u64).into();
                }
                "/v1/text_to_music"
            }
            _ => {
                body["videoUri"] = self.upload(run, run.input("video")?)?.into();
                body["resolution"] = run.resolution("2k", &[("720p", 720), ("1k", 1080), ("2k", 1440), ("4k", 2160)]).into();
                "/v1/video_upscale"
            }
        };
        Ok((path, run.with_extra(body)))
    }
}

fn credits(cost: &Value) -> Option<String> {
    cost["credits"].as_f64().map(|c| format!("{c} credits"))
}

fn read(task: &Value) -> Look {
    match task["status"].as_str().unwrap_or("") {
        "SUCCEEDED" => Look::Done(task.clone()),
        "FAILED" => Look::Failed(task["failure"].as_str().or(task["failureCode"].as_str()).unwrap_or("").to_owned()),
        "CANCELLED" => Look::Failed("the job was cancelled there.".into()),
        "RUNNING" => Look::Waiting(task["progress"].as_f64(), "Making it".into()),
        "THROTTLED" => Look::Waiting(Some(0.0), "Waiting for other jobs of your account".into()),
        _ => Look::Waiting(Some(0.0), "In the queue".into()),
    }
}

impl Provider for Runway {
    fn info(&self) -> ProviderInfo {
        let mut models: Vec<&str> = VIDEO.iter().map(|v| v.id).collect();
        models.extend([
            "aleph2",
            "gen4_image",
            "eleven_multilingual_v2",
            "eleven_v4",
            "eleven_text_to_sound_v2",
            "eleven_music_v2_5",
            "magnific_video_upscaler_creative",
        ]);
        self.0.info(
            "Video, pictures, speech, sounds and music from the developer API of Runway. Powered by Runway (runwayml.com).",
            &models,
            "Runway charges credits of your developer account for each job. The longer and larger the video, the more it charges.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        let account = self.0.look(self.signed(Request::get(self.0.url("/v1/organization")?))?)?;
        Ok(match account["creditBalance"].as_f64() {
            Some(credits) => format!("The key works. {credits} credits are left."),
            None => "The key works.".into(),
        })
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &usual).map(|_| ())
    }

    fn copies(&self, job: &Job) -> Result<Copies> {
        self.0.copies(job, &self.info(), &usual, false, Some(&|v| Ok(listed(v, "Maya", VOICES, is_own))))
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        let run = Run::new(&self.0, job, dir, progress, &usual)?;
        self.0.key()?;
        let (path, body) = self.body(&run)?;
        let made = run.create(self.signed(Request::post(self.0.url(path)?).json(&body))?)?;
        let id = made["id"].as_str().ok_or_else(|| self.0.strange())?;
        let place = self.0.url(&format!("/v1/tasks/{}", net::percent(id)))?;
        let look = self.signed(Request::get(place.clone()))?.headers;
        let ask = |method| {
            let mut request = Request::new(method, place.clone());
            request.headers = look.clone();
            request
        };
        let task = run.wait(id, &|| ask("GET"), &read, Some(&|| ask("DELETE")))?;
        let outputs =
            task["output"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|url| run.save_url(url, &[], id)).collect::<Result<Vec<_>>>()?;
        run.done(outputs, credits(&task["cost"]))
    }
}
