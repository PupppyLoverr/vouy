//! Stability AI: pictures and music. https://docs.stability.ai/api-reference

use super::desk::{Desk, Look, Pace, Run, Takes, extra_fields};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task};
use crate::credentials::Store;
use crate::net::{self, Form, Request};
use crate::{ConnectError, Result};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct Stability(pub Desk);

const SHAPES: &[&str] = &["16:9", "1:1", "21:9", "2:3", "3:2", "4:5", "5:4", "9:16", "9:21"];

fn usual(task: Task) -> Option<&'static str> {
    Some(match task {
        Task::TextToImage => "core",
        Task::ImageToImage => "ultra",
        Task::Music => "stable-audio",
        _ => return None,
    })
}

fn takes(task: Task, _: &str) -> Takes {
    if task == Task::ImageToImage { Takes::pictures(1, 1) } else { Takes::NOTHING }
}

impl Stability {
    pub fn new(store: Arc<Store>) -> Self {
        Stability(Desk {
            store,
            id: "stability",
            name: "Stability AI",
            base: "https://api.stability.ai",
            key_url: "https://platform.stability.ai/account/keys",
            pace: Pace::every(5),
            takes,
        })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        let (name, value) = self.0.bearer()?;
        Ok(request.header(&name, value))
    }

    fn picture(&self, run: &Run) -> Result<Vec<Output>> {
        let job = run.job;
        let model = run.model.as_str();
        if !["ultra", "core", "sd3"].contains(&model) {
            return Err(ConnectError::Invalid("Stability AI has the picture models ultra, core and sd3. Choose one of them.".into()));
        }
        let mut form = Form::new().text("prompt", run.prompt()?).text("output_format", "png");
        if let Some(seed) = job.seed {
            form = form.text("seed", &(seed % 4_294_967_295).to_string());
        }
        if run.task == Task::ImageToImage {
            if model == "core" {
                return Err(ConnectError::Invalid("The model core takes no picture. Choose ultra or sd3.".into()));
            }
            form = form.file("image", run.input("image")?);
            if job.extra["strength"].is_null() {
                form = form.text("strength", "0.6");
            }
            if model == "sd3" {
                form = form.text("mode", "image-to-image");
            }
        } else {
            form = form.text("aspect_ratio", run.ratio(SHAPES));
        }
        let request = Request::post(self.0.url(&format!("/v2beta/stable-image/generate/{model}"))?).form(extra_fields(form, &job.extra));
        let reply = run.direct(self.signed(request)?.header("Accept", "image/*"))?;
        if reply.head.header("finish-reason") == Some("CONTENT_FILTERED") {
            return Err(self.0.remote("the content filter stopped the picture. Change the text."));
        }
        let id = reply.head.header("x-request-id").unwrap_or("").to_owned();
        Ok(vec![run.save_bytes(&reply.body, &reply.head.content_type(), &id)?])
    }

    fn music(&self, run: &Run) -> Result<Vec<Output>> {
        // Only the prompt is certain from the documentation. A length and more can go into the extra settings.
        let form = extra_fields(Form::new().text("prompt", run.prompt()?), &run.job.extra);
        let path = format!("/v2beta/audio/{}/text-to-audio", net::percent(&run.model));
        let reply = run.direct(self.signed(Request::post(self.0.url(&path)?).form(form))?.header("Accept", "audio/*"))?;
        if reply.head.content_type().starts_with("audio/") {
            return Ok(vec![run.save_bytes(&reply.body, &reply.head.content_type(), "")?]);
        }
        let made = reply.json().ok_or_else(|| self.0.strange())?;
        let id = made["id"].as_str().ok_or_else(|| self.0.strange())?;
        let place = self.0.url(&format!("/v2beta/audio/results/{}", net::percent(id)))?;
        let headers = self.signed(Request::get(""))?.header("Accept", "audio/*").headers;
        let look = || Request { headers: headers.clone(), ..Request::get(place.clone()) };
        run.wait(id, &look, &|_| Look::Waiting(None, "Making it".into()), None)?;
        let done = run.last.borrow().clone();
        Ok(vec![run.save_bytes(&done.body, &done.head.content_type(), id)?])
    }
}

impl Provider for Stability {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Pictures with Stable Image and music with Stable Audio. Stability AI ended its video service in 2025.",
            &["core", "ultra", "sd3", "stable-audio"],
            "Stability AI charges credits of your account for each result.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        let account = self.0.look(self.signed(Request::get(self.0.url("/v1/user/balance")?))?)?;
        account["credits"].as_f64().map(|c| format!("The key works. {} credits are left.", (c * 10.0).round() / 10.0)).ok_or_else(|| self.0.strange())
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &usual).map(|_| ())
    }

    fn copies(&self, job: &Job) -> Result<Copies> {
        self.0.copies(job, &self.info(), &usual, false, None)
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        let run = Run::new(&self.0, job, dir, progress, &usual)?;
        self.0.key()?;
        let outputs = if run.task == Task::Music { self.music(&run)? } else { self.picture(&run)? };
        run.done(outputs, None)
    }
}
