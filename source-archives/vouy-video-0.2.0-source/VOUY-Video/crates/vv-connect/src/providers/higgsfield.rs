//! Higgsfield's API for developers. Its plans for creators work through its MCP server instead. https://docs.higgsfield.ai

use super::desk::{Desk, Look, Pace, Run, Takes, addresses};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task};
use crate::credentials::Store;
use crate::net::{self, Request, mime_of};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct Higgsfield(pub Desk);

const FROM_IMAGE: &str = "kling-video/v3.0/std/image-to-video";
const SOUL: &str = "higgsfield-ai/soul/v2/standard";

fn usual(task: Task) -> Option<&'static str> {
    Some(match task {
        Task::ImageToVideo => FROM_IMAGE,
        Task::TextToVideo => "bytedance/seedance-2.0/text-to-video",
        Task::TextToImage => "bytedance/seedream/v4/text-to-image",
        _ => return None,
    })
}

/// What the models that are documented call a last frame.
fn last_frame(model: &str) -> Option<&'static str> {
    match model {
        "bytedance/seedance-2.0/image-to-video" => Some("end_image_url"),
        m if m.starts_with("kling-video/v3.0/") && m.ends_with("/image-to-video") => Some("last_image_url"),
        _ => None,
    }
}

fn takes(task: Task, model: &str) -> Takes {
    match task {
        Task::ImageToVideo => Takes::pictures(1, if last_frame(model).is_some() { 2 } else { 1 }),
        _ => Takes::NOTHING,
    }
}

/// The length, shape and size in the words of the model. Any other model gets only the length that was asked for.
fn settings(run: &Run, body: &mut Value) -> Result<()> {
    let model = run.model.as_str();
    let kling = model.starts_with("kling-video/v3.0/");
    if kling || model.starts_with("bytedance/seedance-2.0/") {
        body["duration"] = (run.seconds(5.0, if kling { 3.0 } else { 4.0 }, 15.0)?.ceil() as u32).into();
    } else if let Some(seconds) = run.job.seconds.filter(|_| run.task != Task::TextToImage) {
        body["duration"] = (seconds.ceil() as u32).into();
    }
    match model {
        _ if kling && model.ends_with("/text-to-video") => body["aspect_ratio"] = run.ratio(&["16:9", "9:16", "1:1"]).into(),
        "bytedance/seedance-2.0/text-to-video" | "bytedance/seedance-2.0/image-to-video" => {
            body["resolution"] = run.resolution("720p", &[("480p", 480), ("720p", 720), ("1080p", 1080), ("4k", 2160)]).into();
            if run.task == Task::TextToVideo {
                body["aspect_ratio"] = run.ratio(&["16:9", "9:16", "4:3", "3:4", "1:1", "21:9"]).into();
            }
        }
        SOUL => {
            body["aspect_ratio"] = run.ratio(&["1:1", "4:3", "3:4", "16:9", "9:16"]).into();
            body["resolution"] = run.resolution("1080p", &[("720p", 720), ("1080p", 1080)]).into();
            // It makes one picture or four.
            body["batch_size"] = 1.into();
        }
        "bytedance/seedream/v4/text-to-image" => {
            body["aspect_ratio"] = run.ratio(&["1:1", "4:3", "3:4", "16:9", "9:16"]).into();
            body["resolution"] = "2K".into();
        }
        _ => {}
    }
    Ok(())
}

impl Higgsfield {
    pub fn new(store: Arc<Store>) -> Self {
        Higgsfield(Desk {
            store,
            id: "higgsfield",
            name: "Higgsfield",
            base: "https://api.higgsfield.ai",
            key_url: "https://cloud.higgsfield.ai",
            pace: Pace::every(3),
            takes,
        })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        let key = self.0.key()?;
        if !key.contains(':') {
            return Err(ConnectError::Invalid("A Higgsfield key has two parts. Enter them as ID:SECRET in Connections.".into()));
        }
        Ok(request.header("Authorization", format!("Key {}", key.trim_start_matches("Key "))))
    }

    fn ask_for_upload(&self, mime: &str) -> Result<Request> {
        self.signed(Request::post(self.0.url("/files/generate-upload-url")?).json(&json!({"content_type": mime})))
    }

    fn upload(&self, run: &Run, file: &Path) -> Result<String> {
        run.say(0.01, "Uploading")?;
        let mime = mime_of(file);
        let place = net::expect_json(self.0.name, self.ask_for_upload(mime)?, &|| run.go())?;
        let (Some(target), Some(url)) = (place["upload_url"].as_str(), place["public_url"].as_str()) else { return Err(self.0.strange()) };
        let mut put = Request::new("PUT", target).file(file);
        for (name, value) in place["upload_headers"].as_object().into_iter().flatten() {
            put = put.header(name, value.as_str().unwrap_or(""));
        }
        if !put.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")) {
            put = put.header("Content-Type", mime);
        }
        net::expect(self.0.name, put, &|| run.go())?;
        Ok(url.to_owned())
    }
}

fn read(made: &Value) -> Look {
    match made["status"].as_str().unwrap_or("") {
        "completed" => Look::Done(made.clone()),
        "failed" => Look::Failed(net::message_of(&made["error"]).or_else(|| net::message_of(&made["detail"])).unwrap_or_default()),
        "nsfw" => Look::Failed("the content filter stopped it.".into()),
        "canceled" | "cancelled" => Look::Failed("the job was cancelled there.".into()),
        "queued" => Look::Waiting(Some(0.0), "In the queue".into()),
        _ => Look::Waiting(None, "Making it".into()),
    }
}

impl Provider for Higgsfield {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Video and pictures through the API for developers. If you have a Higgsfield plan, connect its MCP server instead. That uses the credits of the plan.",
            &[
                FROM_IMAGE,
                "kling-video/v3.0/pro/image-to-video",
                "bytedance/seedance-2.0/image-to-video",
                "bytedance/seedance-2.0/text-to-video",
                "kling-video/v3.0/std/text-to-video",
                "kling-video/v3.0/pro/text-to-video",
                "bytedance/seedream/v4/text-to-image",
                SOUL,
            ],
            "Higgsfield charges the API account, which is separate from a Higgsfield plan.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        // Asks for a place to upload to and never uses it. That needs the key and costs nothing.
        self.0.look(self.ask_for_upload("image/png")?)?;
        Ok("The key works.".into())
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &usual).map(|_| ())
    }

    fn copies(&self, job: &Job) -> Result<Copies> {
        self.0.copies(job, &self.info(), &usual, true, None)
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        let run = Run::new(&self.0, job, dir, progress, &usual)?;
        self.signed(Request::get(""))?;
        let mut body = json!({"prompt": run.prompt()?});
        settings(&run, &mut body)?;
        if run.task == Task::ImageToVideo {
            let frames = ["image_url"].into_iter().chain(last_frame(&run.model));
            for (image, frame) in run.inputs("image").into_iter().zip(frames) {
                body[frame] = self.upload(&run, image)?.into();
            }
        }
        let body = run.with_extra(body);
        let made = run.create(self.signed(Request::post(self.0.url(&format!("/{}", net::percent_path(&run.model)))?).json(&body))?)?;
        let id = made["request_id"].as_str().ok_or_else(|| self.0.strange())?;
        let place = self.0.url(&format!("/requests/{}", net::percent(id)))?;
        let headers = self.signed(Request::get(""))?.headers;
        let look = || Request { headers: headers.clone(), ..Request::get(format!("{place}/status")) };
        let cancel = || Request { headers: headers.clone(), ..Request::post(format!("{place}/cancel")) };
        let done = run.wait(id, &look, &read, Some(&cancel))?;
        let found = addresses(&json!([done["video"], done["videos"], done["images"], done["audio"]]));
        let outputs = found.iter().map(|url| run.save_url(url, &[], id)).collect::<Result<Vec<_>>>()?;
        run.done(outputs, None)
    }
}
