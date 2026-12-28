//! Google's Gemini API: video with Omni, pictures and speech, all through the interactions endpoint.
//! https://ai.google.dev/gemini-api/docs/omni

use super::desk::{ANY, Desk, Look, Pace, Run, Takes, base64_of, size_of};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task};
use super::likeness::listed;
use crate::credentials::Store;
use crate::net::{self, Request, mime_of};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) struct Google(pub Desk);

/// Files over this size are uploaded first.
const INLINE: u64 = 10 << 20;
const SHAPES: &[&str] = &["1:1", "3:2", "2:3", "4:3", "3:4", "4:5", "5:4", "16:9", "9:16", "21:9"];

/// The voices that Google offers to everybody.
const VOICES: &[&str] = &[
    "Zephyr", "Puck", "Charon", "Kore", "Fenrir", "Leda", "Orus", "Aoede", "Callirrhoe", "Autonoe", "Enceladus", "Iapetus", "Umbriel", "Algieba", "Despina",
    "Erinome", "Algenib", "Rasalgethi", "Laomedeia", "Achernar", "Alnilam", "Schedar", "Gacrux", "Pulcherrima", "Achird", "Zubenelgenubi", "Vindemiatrix",
    "Sadachbia", "Sadaltager", "Sulafat",
];

fn usual(task: Task) -> Option<&'static str> {
    Some(match task {
        Task::TextToVideo | Task::ImageToVideo | Task::VideoToVideo => "gemini-omni-1.2-flash",
        Task::TextToImage | Task::ImageToImage => "gemini-3.1-flash-image",
        Task::TextToSpeech => "gemini-3.8-flash-tts",
        _ => return None,
    })
}

fn takes(task: Task, _: &str) -> Takes {
    match task {
        Task::ImageToVideo | Task::ImageToImage => Takes::pictures(1, ANY),
        // Pictures go along as an example of what to change.
        Task::VideoToVideo => Takes { pictures: (0, ANY), ..Takes::videos(1, 1) },
        Task::TextToImage => Takes::pictures(0, ANY),
        _ => Takes::NOTHING,
    }
}

impl Google {
    pub fn new(store: Arc<Store>) -> Self {
        Google(Desk {
            store,
            id: "google",
            name: "Google",
            base: "https://generativelanguage.googleapis.com",
            key_url: "https://aistudio.google.com/apikey",
            pace: Pace::every(4),
            takes,
        })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        Ok(request.header("x-goog-api-key", self.0.key()?))
    }

    /// One input as part of the request: small files inside it, large ones through the files service.
    fn part(&self, run: &Run, file: &Path) -> Result<Value> {
        let mime = mime_of(file);
        let kind = mime.split('/').next().unwrap_or("");
        if size_of(file)? <= INLINE {
            return Ok(json!({"type": kind, "mime_type": mime, "data": base64_of(file)?}));
        }
        Ok(json!({"type": kind, "mime_type": mime, "uri": self.upload(run, file, mime)?}))
    }

    fn upload(&self, run: &Run, file: &Path, mime: &str) -> Result<String> {
        run.say(0.01, "Uploading")?;
        let who = self.0.name;
        let size = size_of(file)?.to_string();
        let start = self
            .signed(Request::post(self.0.url("/upload/v1beta/files")?).json(&json!({"file": {"display_name": "input"}})))?
            .header("X-Goog-Upload-Protocol", "resumable")
            .header("X-Goog-Upload-Command", "start")
            .header("X-Goog-Upload-Header-Content-Length", size)
            .header("X-Goog-Upload-Header-Content-Type", mime);
        let reply = net::expect(who, start, &|| run.go())?;
        let target = reply.head.header("x-goog-upload-url").ok_or_else(|| self.0.strange())?.to_owned();
        let send = Request::post(target).file(file).header("X-Goog-Upload-Command", "upload, finalize").header("X-Goog-Upload-Offset", "0");
        let made = net::expect_json(who, send, &|| run.go())?;
        let (Some(name), Some(uri)) = (made["file"]["name"].as_str(), made["file"]["uri"].as_str()) else { return Err(self.0.strange()) };
        self.ready(run, name, 0.02, "Uploading")?;
        Ok(uri.to_owned())
    }

    /// Waits until the files service has a file ready. `name` looks like `files/abc`.
    fn ready(&self, run: &Run, name: &str, at: f64, text: &str) -> Result<()> {
        let until = Instant::now() + Duration::from_secs(600);
        loop {
            let state = net::expect_json(self.0.name, self.signed(Request::get(self.0.url(&format!("/v1beta/{name}"))?))?, &|| run.go())?;
            match state["state"].as_str().unwrap_or("ACTIVE") {
                "ACTIVE" => return Ok(()),
                "FAILED" => return Err(self.0.remote("it could not process the file.")),
                _ if Instant::now() > until => return Err(self.0.remote("the file is not ready after 10 minutes. Try again later.")),
                _ => {}
            }
            let next = Instant::now() + self.0.pace.first;
            while Instant::now() < next {
                std::thread::sleep(net::TICK.min(self.0.pace.first));
                run.say(at, text)?;
            }
        }
    }

    fn body(&self, run: &Run) -> Result<Value> {
        let job = run.job;
        let mut input = vec![];
        for file in &job.inputs {
            input.push(self.part(run, file)?);
        }
        input.push(json!({"type": "text", "text": run.prompt()?}));
        let mut body = json!({"model": run.model, "input": input});
        match run.task {
            Task::TextToVideo | Task::ImageToVideo | Task::VideoToVideo => {
                let seconds = run.seconds(5.0, 3.0, 15.0)?.ceil() as u32;
                body["response_format"] = json!({
                    "type": "video",
                    "aspect_ratio": run.ratio(&["16:9", "9:16"]),
                    "resolution": run.resolution("720p", &[("360p", 360), ("720p", 720), ("1080p", 1080), ("4k", 2160)]),
                    "duration": format!("{seconds}s"),
                    "delivery": "uri",
                });
                let kind = match run.task {
                    Task::TextToVideo => "text_to_video",
                    Task::ImageToVideo => "image_to_video",
                    _ => "edit",
                };
                body["generation_config"] = json!({"video_config": {"task": kind}});
            }
            Task::TextToSpeech => {
                let voice = if job.voice.trim().is_empty() { "Kore" } else { job.voice.trim() };
                body["response_format"] = json!({"type": "audio", "mime_type": "audio/wav", "delivery": "inline"});
                body["generation_config"] = json!({"speech_config": {"voice": voice}});
            }
            _ => {
                body["response_format"] = json!({
                    "type": "image",
                    "aspect_ratio": run.ratio(SHAPES),
                    "image_size": run.resolution("1K", &[("512", 512), ("1K", 1024), ("2K", 2048), ("4K", 4096)]),
                    "mime_type": "image/png",
                    "delivery": "inline",
                });
            }
        }
        if let Some(seed) = job.seed {
            super::desk::merge(&mut body, &json!({"generation_config": {"seed": seed & 0x7fff_ffff}}));
        }
        Ok(run.with_extra(body))
    }

    fn save(&self, run: &Run, done: &Value, id: &str) -> Result<Vec<Output>> {
        let mut outputs = vec![];
        let steps = done["steps"].as_array().into_iter().flatten().filter(|s| s["type"] == "model_output");
        for part in steps.flat_map(|s| s["content"].as_array().into_iter().flatten()) {
            let mime = part["mime_type"].as_str().unwrap_or("");
            if let Some(data) = part["data"].as_str().filter(|d| !d.is_empty()) {
                outputs.push(run.save_base64(data, mime, id)?);
            } else if let Some(uri) = part["uri"].as_str() {
                outputs.push(match file_name(uri) {
                    Some(name) => {
                        run.say(0.9, "Waiting for the file")?;
                        self.ready(run, &name, 0.9, "Waiting for the file")?;
                        let auth = ("x-goog-api-key".to_owned(), self.0.key()?);
                        run.save_url(&self.0.url(&format!("/v1beta/{name}:download?alt=media"))?, &[auth], id)?
                    }
                    None => run.save_url(uri, &[], id)?,
                });
            }
        }
        if outputs.is_empty() {
            let said: Vec<&str> = done["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|s| s["content"].as_array().into_iter().flatten())
                .filter_map(|c| c["text"].as_str())
                .collect();
            if !said.is_empty() {
                return Err(self.0.remote(format!("it made nothing and said: {}", net::shorten(&said.join(" "), 400))));
            }
        }
        Ok(outputs)
    }
}

/// `files/abc` from an address of the files service.
fn file_name(uri: &str) -> Option<String> {
    let rest = &uri[uri.find("/files/")? + 7..];
    let id = rest.split([':', '?', '/']).next().filter(|i| !i.is_empty())?;
    Some(format!("files/{}", net::percent(id)))
}

fn read(made: &Value) -> Look {
    match made["status"].as_str().unwrap_or("") {
        "completed" => Look::Done(made.clone()),
        "failed" | "incomplete" => Look::Failed(net::message_of(&made["errors"]).or_else(|| net::message_of(&made["error"])).unwrap_or_default()),
        "cancelled" => Look::Failed("the job was cancelled there.".into()),
        "budget_exceeded" => Look::Failed("the limit for this job is used up.".into()),
        "requires_action" | "requires_continuation" => Look::Failed("it wants an answer that this app cannot give.".into()),
        "queued" => Look::Waiting(Some(0.0), "In the queue".into()),
        _ => Look::Waiting(None, "Making it".into()),
    }
}

impl Provider for Google {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Video with Gemini Omni Flash, pictures and speech, from the Gemini API.",
            &["gemini-omni-1.2-flash", "gemini-3.1-flash-image", "gemini-3-pro-image", "gemini-3.1-flash-lite-image", "gemini-3.8-flash-tts"],
            "Google charges the billing account behind the key. Prices are listed at ai.google.dev/gemini-api/docs/pricing.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        let found = self.0.look(self.signed(Request::get(self.0.url("/v1beta/models?pageSize=1")?))?);
        // Google answers a wrong key with 400, not 401.
        match found {
            Err(ConnectError::Remote { reason, .. }) if reason.to_ascii_lowercase().contains("api key not valid") => {
                Err(ConnectError::Unauthorized { who: self.0.name.into() })
            }
            other => other.map(|_| "The key works.".to_owned()),
        }
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &usual).map(|_| ())
    }

    fn copies(&self, job: &Job) -> Result<Copies> {
        self.0.copies(job, &self.info(), &usual, false, Some(&|v| Ok(listed(v, "Kore", VOICES, |_| false))))
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        let run = Run::new(&self.0, job, dir, progress, &usual)?;
        self.0.key()?;
        let body = self.body(&run)?;
        // This call can take minutes, since the answer usually comes with the finished work.
        let reply = run.direct(self.signed(Request::post(self.0.url("/v1beta/interactions")?).json(&body))?)?;
        let made = reply.json().ok_or_else(|| self.0.strange())?;
        let id = made["id"].as_str().unwrap_or("").to_owned();
        let done = match read(&made) {
            Look::Done(done) => done,
            Look::Failed(why) => return Err(self.0.remote(if why.is_empty() { "the job failed without a reason.".into() } else { why })),
            Look::Waiting(..) if id.is_empty() => return Err(self.0.strange()),
            Look::Waiting(..) => {
                let place = self.0.url(&format!("/v1beta/interactions/{}", net::percent(&id)))?;
                let headers = self.signed(Request::get(place.clone()))?.headers;
                let look = || Request { headers: headers.clone(), ..Request::get(place.clone()) };
                let cancel = || Request { headers: headers.clone(), ..Request::post(format!("{place}/cancel")) };
                run.wait(&id, &look, &read, Some(&cancel))?
            }
        };
        let outputs = self.save(&run, &done, &id)?;
        run.done(outputs, None)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_of_files() {
        for uri in ["https://x.test/v1beta/files/abc-1", "https://x.test/v1beta/files/abc-1:download?alt=media", "https://x.test/download/v1beta/files/abc-1?x"]
        {
            assert_eq!(super::file_name(uri).as_deref(), Some("files/abc-1"));
        }
        assert_eq!(super::file_name("https://x.test/video.mp4"), None);
    }
}
