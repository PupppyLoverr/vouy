//! Luma's agents API. https://docs.agents.lumalabs.ai

use super::desk::{ANY, Desk, Look, Pace, Run, Takes, size_of};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task};
use crate::Result;
use crate::credentials::Store;
use crate::net::{self, Request, mime_of};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) struct Luma(pub Desk);

const SHAPES: &[&str] = &["3:1", "2:1", "21:9", "16:9", "4:3", "3:2", "1:1", "3:4", "2:3", "9:16", "1:2", "1:3"];

fn usual(task: Task) -> Option<&'static str> {
    Some(match task {
        Task::TextToVideo | Task::ImageToVideo | Task::VideoToVideo => "ray-3.2",
        Task::TextToImage | Task::ImageToImage => "uni-1",
        _ => return None,
    })
}

fn takes(task: Task, _: &str) -> Takes {
    match task {
        // The first and the last frame.
        Task::ImageToVideo => Takes::pictures(1, 2),
        Task::VideoToVideo => Takes::videos(1, 1),
        Task::ImageToImage => Takes::pictures(1, 1),
        Task::TextToImage => Takes::pictures(0, ANY),
        _ => Takes::NOTHING,
    }
}

impl Luma {
    pub fn new(store: Arc<Store>) -> Self {
        Luma(Desk { store, id: "luma", name: "Luma", base: "https://agents.lumalabs.ai/v1", key_url: "https://agents.lumalabs.ai", pace: Pace::every(3), takes })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        let (name, value) = self.0.bearer()?;
        Ok(request.header(&name, value))
    }

    fn upload(&self, run: &Run, file: &Path) -> Result<Value> {
        run.say(0.01, "Uploading")?;
        let who = self.0.name;
        let mime = mime_of(file);
        let body = json!({"mime_type": mime, "size_bytes": size_of(file)?, "filename": format!("input.{}", net::extension_of(mime).unwrap_or("bin")), "purpose": "input"});
        let made = net::expect_json(who, self.signed(Request::post(self.0.url("/files")?).json(&body))?, &|| run.go())?;
        let (Some(id), Some(target)) = (made["id"].as_str(), made["upload"]["url"].as_str()) else { return Err(self.0.strange()) };
        let method = if made["upload"]["method"].as_str() == Some("POST") { "POST" } else { "PUT" };
        let mut put = Request::new(method, target).file(file);
        for (name, value) in made["upload"]["headers"].as_object().into_iter().flatten() {
            put = put.header(name, value.as_str().unwrap_or(""));
        }
        if !put.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")) {
            put = put.header("Content-Type", mime);
        }
        net::expect(who, put, &|| run.go())?;
        let place = format!("/files/{}", net::percent(id));
        let mut state = net::expect_json(who, self.signed(Request::post(self.0.url(&format!("{place}/complete"))?).json(&json!({})))?, &|| run.go())?;
        let until = Instant::now() + Duration::from_secs(300);
        while state["state"] != "ready" {
            if state["state"] == "failed" || Instant::now() > until {
                return Err(self.0.remote("it could not use the uploaded file."));
            }
            std::thread::sleep(self.0.pace.first.min(Duration::from_secs(1)));
            run.say(0.01, "Uploading")?;
            state = net::expect_json(who, self.signed(Request::get(self.0.url(&place)?))?, &|| run.go())?;
        }
        Ok(json!({"file_id": id}))
    }

    fn body(&self, run: &Run) -> Result<Value> {
        let mut body = json!({"model": run.model, "prompt": run.prompt()?, "aspect_ratio": run.ratio(SHAPES)});
        let video = || -> Result<Value> {
            let seconds = run.step_of(5, &[5, 10])?;
            Ok(
                json!({"resolution": run.resolution("720p", &[("360p", 360), ("540p", 540), ("720p", 720), ("1080p", 1080)]), "duration": format!("{seconds}s")}),
            )
        };
        match run.task {
            Task::TextToVideo => {
                body["type"] = "video".into();
                body["video"] = video()?;
            }
            Task::ImageToVideo => {
                body["type"] = "video".into();
                body["video"] = video()?;
                body["video"]["start_frame"] = self.upload(run, run.input("image")?)?;
                if let Some(last) = run.inputs("image").get(1) {
                    body["video"]["end_frame"] = self.upload(run, last)?;
                }
            }
            Task::VideoToVideo => {
                body["type"] = "video_edit".into();
                body["source"] = self.upload(run, run.input("video")?)?;
                // The result keeps the shape of the clip.
                super::desk::merge(&mut body, &json!({"aspect_ratio": null}));
            }
            Task::ImageToImage => {
                body["type"] = "image_edit".into();
                body["source"] = self.upload(run, run.input("image")?)?;
                if run.job.width.is_none() {
                    super::desk::merge(&mut body, &json!({"aspect_ratio": null}));
                }
            }
            _ => {
                body["type"] = "image".into();
                let more = run.inputs("image");
                if !more.is_empty() {
                    body["image_ref"] = more.iter().map(|i| self.upload(run, i)).collect::<Result<Vec<_>>>()?.into();
                }
            }
        }
        Ok(run.with_extra(body))
    }
}

fn read(made: &Value) -> Look {
    match made["state"].as_str().unwrap_or("") {
        "completed" => Look::Done(made.clone()),
        "failed" => {
            let code = made["failure_code"].as_str().unwrap_or("");
            let text = made["failure_reason"].as_str().unwrap_or("");
            Look::Failed(match code {
                "content_moderated" => format!("the content filter stopped it. {text}"),
                "budget_exhausted" => "the credit of the account is used up.".into(),
                _ if text.is_empty() => code.to_owned(),
                _ => text.to_owned(),
            })
        }
        "processing" => Look::Waiting(None, "Making it".into()),
        _ => Look::Waiting(Some(0.0), "In the queue".into()),
    }
}

impl Provider for Luma {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Video with Ray and pictures with Uni, including changes to an existing clip of up to 18 seconds.",
            &["ray-3.2", "uni-1", "uni-1-max"],
            "Luma charges the credit of your API account for each job.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        self.0.look(self.signed(Request::get(self.0.url("/files?limit=1")?))?)?;
        Ok("The key works.".into())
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
        let body = self.body(&run)?;
        let made = run.create(self.signed(Request::post(self.0.url("/generations")?).json(&body))?)?;
        let id = made["id"].as_str().ok_or_else(|| self.0.strange())?;
        let place = self.0.url(&format!("/generations/{}", net::percent(id)))?;
        let headers = self.signed(Request::get(place.clone()))?.headers;
        let look = || Request { headers: headers.clone(), ..Request::get(place.clone()) };
        // The documentation has no way to stop a job, so a cancel here only stops the waiting.
        let done = run.wait(id, &look, &read, None)?;
        let outputs = done["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| o["url"].as_str())
            .map(|url| run.save_url(url, &[], id))
            .collect::<Result<Vec<_>>>()?;
        run.done(outputs, None)
    }
}
