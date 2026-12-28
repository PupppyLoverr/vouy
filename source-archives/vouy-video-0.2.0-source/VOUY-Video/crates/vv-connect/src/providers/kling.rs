//! Kling's own API. https://kling.ai/document-api

use super::desk::{Desk, Look, Pace, Run, addresses, no_files};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task};
use crate::credentials::Store;
use crate::net::{self, Request};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct Kling(pub Desk);

fn usual(task: Task) -> Option<&'static str> {
    // Pictures must already be on the web for this API, and it documents no upload, so only text is offered.
    (task == Task::TextToVideo).then_some("kling-4.0")
}

impl Kling {
    pub fn new(store: Arc<Store>) -> Self {
        Kling(Desk { store, id: "kling", name: "Kling", base: "https://api-singapore.klingai.com", key_url: "https://kling.ai/dev", pace: Pace::every(5), takes: no_files })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        let (name, value) = self.0.bearer()?;
        Ok(request.header(&name, value))
    }

    /// Kling says inside the answer whether a request worked.
    fn data(&self, answer: &Value) -> Result<Value> {
        match answer["code"].as_i64() {
            None | Some(0) => Ok(answer["data"].clone()),
            Some(code) => {
                Err(self.0.remote(format!("{} (code {code}).", answer["message"].as_str().unwrap_or("it refused the request").trim_end_matches('.'))))
            }
        }
    }
}

/// The task in an answer. The documentation is not clear on how deep it lies.
fn task(answer: &Value, id: &str) -> Value {
    let data = &answer["data"];
    let lists = [data, &data["result"], &data["tasks"]];
    let listed = lists.iter().filter_map(|l| l.as_array()).flatten().find(|t| t["id"] == id);
    listed.or_else(|| [&data["result"], data].into_iter().find(|t| t["status"].is_string())).cloned().unwrap_or(Value::Null)
}

fn read(answer: &Value, id: &str) -> Look {
    if let Some(code) = answer["code"].as_i64().filter(|c| *c != 0) {
        return Look::Failed(format!("{} (code {code}).", answer["message"].as_str().unwrap_or("it refused the request").trim_end_matches('.')));
    }
    let task = task(answer, id);
    match task["status"].as_str().unwrap_or("") {
        "succeeded" | "succeed" => Look::Done(task),
        "failed" => Look::Failed(["status_message", "message", "error"].iter().find_map(|k| net::message_of(&task[*k])).unwrap_or_default()),
        "processing" => Look::Waiting(None, "Making it".into()),
        _ => Look::Waiting(Some(0.0), "In the queue".into()),
    }
}

impl Provider for Kling {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Video from text through Kling's own API. For video from a picture, use Kling's MCP server or a Kling model at Higgsfield.",
            &["kling-4.0", "kling-4.0-flash", "kling-3.0"],
            "Kling charges the API account for each video.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        // Looks for a job that does not exist. Only a clear yes counts.
        let answer = self.0.look(self.signed(Request::get(self.0.url("/tasks?task_ids=0")?))?)?;
        self.data(&answer).map(|_| "The key works.".into()).map_err(|e| match e {
            ConnectError::Remote { who, reason } => ConnectError::Remote { who, reason: format!("it did not confirm the key. It said: {reason}") },
            other => other,
        })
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
        let body = run.with_extra(json!({
            "prompt": run.prompt()?,
            "settings": {
                "duration": run.seconds(5.0, 3.0, 15.0)?.ceil() as u32,
                "resolution": run.resolution("1080p", &[("720p", 720), ("1080p", 1080)]),
                "aspect_ratio": run.ratio(&["16:9", "9:16", "1:1"]),
            },
            "options": {"external_task_id": format!("vouy-{}", net::random_hex(8))},
        }));
        let made = run.create(self.signed(Request::post(self.0.url(&format!("/text-to-video/{}", net::percent(&run.model)))?).json(&body))?)?;
        let data = self.data(&made)?;
        let id = data["id"].as_str().ok_or_else(|| self.0.strange())?;
        let place = self.0.url(&format!("/tasks?task_ids={}", net::percent(id)))?;
        let headers = self.signed(Request::get(""))?.headers;
        // No way to stop a job is documented, so a cancel only stops the waiting.
        let done = run.wait(id, &|| Request { headers: headers.clone(), ..Request::get(place.clone()) }, &|v| read(v, id), None)?;
        let outputs = done["outputs"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|o| addresses(&o["url"]))
            .map(|url| run.save_url(&url, &[], id))
            .collect::<Result<Vec<_>>>()?;
        run.done(outputs, None)
    }
}
