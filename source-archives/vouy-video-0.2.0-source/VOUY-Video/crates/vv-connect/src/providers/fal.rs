//! fal: many models behind one queue. https://fal.ai/docs

use super::desk::{Desk, Look, Pace, Run, Takes, addresses};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task};
use crate::credentials::Store;
use crate::net::{self, Request, mime_of};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub(crate) struct Fal(pub Desk);

/// Only one model is known from the documentation. For the others the user copies the name from fal's page.
fn usual(task: Task) -> Option<&'static str> {
    match task {
        Task::Chat => None,
        Task::TextToVideo => Some("bytedance/seedance-2.5/us/text-to-video"),
        _ => Some(""),
    }
}

/// Every model names its files in its own way. The adapter fills in one of each kind; more go into the extra settings as addresses.
fn takes(_: Task, _: &str) -> Takes {
    Takes { pictures: (0, 1), videos: (0, 1), sounds: (0, 1) }
}

impl Fal {
    pub fn new(store: Arc<Store>) -> Self {
        Fal(Desk { store, id: "fal", name: "fal", base: "https://queue.fal.run", key_url: "https://fal.ai/dashboard/keys", pace: Pace::every(2), takes })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        Ok(request.header("Authorization", format!("Key {}", self.0.key()?)))
    }

    /// Where files go. A changed main address, as in tests, moves this one along.
    fn storage(&self) -> Result<String> {
        let path = "/storage/upload/initiate?storage_type=gcs";
        Ok(match self.0.store.setting(self.0.id, "base_url") {
            Some(_) => self.0.url(path)?,
            None => format!("https://rest.fal.ai{path}"),
        })
    }

    fn ask_for_upload(&self, mime: &str) -> Result<Request> {
        let name = format!("input.{}", net::extension_of(mime).unwrap_or("bin"));
        self.signed(Request::post(self.storage()?).json(&json!({"file_name": name, "content_type": mime})))
    }

    fn upload(&self, run: &Run, file: &Path) -> Result<String> {
        run.say(0.01, "Uploading")?;
        let mime = mime_of(file);
        let place = net::expect_json(self.0.name, self.ask_for_upload(mime)?, &|| run.go())?;
        let (Some(target), Some(url)) = (place["upload_url"].as_str(), place["file_url"].as_str()) else { return Err(self.0.strange()) };
        net::expect(self.0.name, Request::new("PUT", target).file(file).header("Content-Type", mime), &|| run.go())?;
        Ok(url.to_owned())
    }

    /// Addresses in an answer get the key, so they must belong to the host the request went to.
    fn own(&self, answer: &Value, name: &str) -> Result<String> {
        let url = answer[name].as_str().ok_or_else(|| self.0.strange())?;
        let ours = net::origin(&self.0.url("/")?).map(|o| o.0);
        if net::origin(url).map(|o| o.0) != ours {
            return Err(self.0.remote("the answer points to another host. It was stopped to protect your key."));
        }
        Ok(url.to_owned())
    }
}

fn read(status: &Value) -> Look {
    let error = net::message_of(&status["error"]).or_else(|| net::message_of(&status["error_type"]));
    match (status["status"].as_str().unwrap_or(""), error) {
        // Failed and cancelled jobs end as COMPLETED too.
        ("COMPLETED", Some(error)) => Look::Failed(error),
        ("COMPLETED", None) => Look::Done(status.clone()),
        ("IN_QUEUE", _) => Look::Waiting(
            Some(0.0),
            match status["queue_position"].as_u64() {
                Some(n) if n > 0 => format!("{n} jobs are ahead in the queue"),
                _ => "In the queue".into(),
            },
        ),
        _ => Look::Waiting(None, "Making it".into()),
    }
}

impl Provider for Fal {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Hundreds of models for video, pictures and sound. Copy the name of a model from fal.ai/models. The fields differ from model to model, so some need extra settings.",
            &["bytedance/seedance-2.5/us/text-to-video"],
            "fal charges each job by the model that runs. The price is on the page of the model at fal.ai/models.",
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
        self.0.key()?;
        let path = net::percent_path(&run.model);
        if !path.contains('/') {
            return Err(ConnectError::Invalid("Enter the name of a model from fal.ai/models, such as owner/model/version.".into()));
        }
        let mut body = json!({});
        if !job.prompt.trim().is_empty() {
            body[if run.task == Task::TextToSpeech { "text" } else { "prompt" }] = job.prompt.trim().into();
        }
        for (kind, field) in [("image", "image_url"), ("video", "video_url"), ("audio", "audio_url")] {
            if let Some(file) = run.inputs(kind).first() {
                body[field] = self.upload(&run, file)?.into();
            }
        }
        if let Some(seconds) = job.seconds {
            body["duration"] = format!("{}", seconds.ceil() as u64).into();
        }
        if job.width.is_some() && matches!(run.task, Task::TextToVideo | Task::ImageToVideo | Task::TextToImage) {
            body["aspect_ratio"] = run.ratio(&["16:9", "9:16", "1:1", "4:3", "3:4", "21:9"]).into();
        }
        if let Some(seed) = job.seed {
            body["seed"] = (seed & 0x7fff_ffff).into();
        }
        let body = run.with_extra(body);
        let made = run.create(self.signed(Request::post(self.0.url(&format!("/{path}"))?).json(&body))?)?;
        let id = made["request_id"].as_str().ok_or_else(|| self.0.strange())?;
        let (status, result, cancel) = (self.own(&made, "status_url")?, self.own(&made, "response_url")?, self.own(&made, "cancel_url")?);
        let headers = self.signed(Request::get(""))?.headers;
        let signed = |method, url: &str| Request { headers: headers.clone(), ..Request::new(method, url) };
        run.wait(id, &|| signed("GET", &status), &read, Some(&|| signed("PUT", &cancel)))?;
        // The result has an error status when the model itself failed.
        let done = net::expect_json(self.0.name, signed("GET", &result).idle(Duration::from_secs(60)), &|| run.go())?;
        let outputs = addresses(&done).iter().map(|url| run.save_url(url, &[], id)).collect::<Result<Vec<_>>>()?;
        run.done(outputs, None)
    }
}
