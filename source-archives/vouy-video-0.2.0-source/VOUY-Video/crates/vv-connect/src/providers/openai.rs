//! OpenAI: pictures, and speech as long as it lasts. https://developers.openai.com/api/docs

use super::desk::{Desk, Pace, Run, Takes, extra_fields};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task};
use super::likeness::listed;
use crate::credentials::Store;
use crate::net::{Form, Request};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct OpenAi(pub Desk);

/// The voices that OpenAI offers to everybody.
const VOICES: &[&str] = &["alloy", "ash", "ballad", "cedar", "coral", "echo", "fable", "marin", "nova", "onyx", "sage", "shimmer", "verse"];

fn usual(task: Task) -> Option<&'static str> {
    Some(match task {
        Task::TextToImage | Task::ImageToImage => "gpt-image-2.6-flare",
        Task::TextToSpeech => "gpt-4o-mini-tts",
        // The user chooses the model for this.
        Task::Chat => "",
        _ => return None,
    })
}

/// A size the image models accept: both edges a multiple of 16 and at most 3840.
fn size(job: &Job) -> String {
    let Some((w, h)) = job.width.zip(job.height).filter(|(w, h)| *w > 0 && *h > 0) else { return "auto".into() };
    let shrink = (3840.0 / f64::from(w.max(h))).min(1.0);
    let edge = |n: u32| ((f64::from(n) * shrink / 16.0).round() as u32).max(16) * 16;
    format!("{}x{}", edge(w).min(3840), edge(h).min(3840))
}

/// What the edit call of the image models documents.
const MOST_PICTURES: usize = 16;

fn takes(task: Task, _: &str) -> Takes {
    match task {
        Task::ImageToImage => Takes::pictures(1, MOST_PICTURES),
        Task::TextToImage => Takes::pictures(0, MOST_PICTURES),
        _ => Takes::NOTHING,
    }
}

impl OpenAi {
    pub fn new(store: Arc<Store>) -> Self {
        OpenAi(Desk {
            store,
            id: "openai",
            name: "OpenAI",
            base: "https://api.openai.com/v1",
            key_url: "https://platform.openai.com/api-keys",
            pace: Pace::every(2),
            takes,
        })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        let (name, value) = self.0.bearer()?;
        Ok(request.header(&name, value))
    }

    fn pictures(&self, run: &Run) -> Result<Vec<Output>> {
        let size = size(run.job);
        let request = if run.task == Task::ImageToImage || !run.inputs("image").is_empty() {
            let mut form = Form::new().text("model", &run.model).text("prompt", run.prompt()?).text("size", &size).text("output_format", "png");
            for image in run.inputs("image") {
                form = form.file("image[]", image);
            }
            Request::post(self.0.url("/images/edits")?).form(extra_fields(form, &run.job.extra))
        } else {
            let body = json!({"model": run.model, "prompt": run.prompt()?, "size": size, "output_format": "png", "n": 1});
            Request::post(self.0.url("/images/generations")?).json(&run.with_extra(body))
        };
        let reply = run.direct(self.signed(request)?)?;
        let made = reply.json().ok_or_else(|| self.0.strange())?;
        let id = reply.head.header("x-request-id").unwrap_or("").to_owned();
        let mime = format!("image/{}", made["output_format"].as_str().unwrap_or("png"));
        made["data"].as_array().into_iter().flatten().filter_map(|d| d["b64_json"].as_str()).map(|d| run.save_base64(d, &mime, &id)).collect()
    }

    fn speech(&self, run: &Run) -> Result<Vec<Output>> {
        let text = run.prompt()?;
        if text.chars().count() > 4096 {
            return Err(ConnectError::Invalid("OpenAI speaks up to 4096 characters in one go. Split the text.".into()));
        }
        let voice = if run.job.voice.trim().is_empty() { "marin" } else { run.job.voice.trim() };
        let voice = if voice.starts_with("voice_") { json!({"id": voice}) } else { Value::from(voice) };
        let body = json!({"model": run.model, "input": text, "voice": voice, "response_format": "wav"});
        let reply = run.direct(self.signed(Request::post(self.0.url("/audio/speech")?).json(&run.with_extra(body)))?)?;
        let id = reply.head.header("x-request-id").unwrap_or("").to_owned();
        Ok(vec![run.save_bytes(&reply.body, &reply.head.content_type(), &id)?])
    }
}

impl Provider for OpenAi {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Pictures from text or from other pictures, speech, and models for the assistant. OpenAI ends its speech models on 6 January 2027, so choose another service for speech. It no longer offers video.",
            &["gpt-image-2.6-flare", "gpt-image-2.6-sunburst", "gpt-4o-mini-tts"],
            "OpenAI charges the API account for each picture and for text that is read, written or spoken. Prices are listed at openai.com/api/pricing.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        self.0.look(self.signed(Request::get(self.0.url("/models")?))?)?;
        Ok("The key works.".into())
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &usual).map(|_| ())
    }

    fn copies(&self, job: &Job) -> Result<Copies> {
        self.0.copies(job, &self.info(), &usual, false, Some(&|v| Ok(listed(v, "marin", VOICES, |v| v.to_lowercase().starts_with("voice_")))))
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        if job.task == Some(Task::Chat) {
            return super::chat::openai(&self.0.store).run(job, dir, progress);
        }
        let run = Run::new(&self.0, job, dir, progress, &usual)?;
        self.0.key()?;
        let outputs = if run.task == Task::TextToSpeech { self.speech(&run) } else { self.pictures(&run) };
        let outputs = outputs.map_err(|e| match e {
            // The usual text would be about a wrong model name.
            ConnectError::Remote { who, reason } if run.task == Task::TextToSpeech && reason.contains("not found") => {
                ConnectError::Remote { who, reason: format!("{reason} OpenAI planned to end its speech models on 6 January 2027.") }
            }
            other => other,
        })?;
        run.done(outputs, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        let job = |w, h| Job { width: Some(w), height: Some(h), ..Default::default() };
        assert_eq!(size(&job(1920, 1080)), "1920x1088");
        assert_eq!(size(&job(7680, 4320)), "3840x2160");
        assert_eq!(size(&job(100, 3)), "256x256");
        assert_eq!(size(&Job::default()), "auto");
    }
}
