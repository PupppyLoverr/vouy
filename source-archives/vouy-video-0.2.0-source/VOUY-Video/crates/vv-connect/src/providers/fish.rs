//! Fish Audio: speech from text, and speech written down. Shapes from its own package `fish-audio-sdk`. https://docs.fish.audio

use super::desk::{Desk, Pace, Run, no_files};
use super::hearing::{self, Heard, Hears};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task, VoiceKind};
use crate::credentials::Store;
use crate::net::{self, Form, Request};
use crate::{ConnectError, Result};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct Fish(pub Desk);

const HEARS: &str = "transcribe-2-pro";
/// Pages of a hundred voices each.
const MOST_PAGES: usize = 20;

fn usual(task: Task) -> Option<&'static str> {
    (task == Task::TextToSpeech).then_some("s3-pro")
}

impl Fish {
    pub fn new(store: Arc<Store>) -> Self {
        Fish(Desk {
            store,
            id: "fish-audio",
            name: "Fish Audio",
            base: "https://api.fish.audio",
            key_url: "https://fish.audio/app/api-keys",
            pace: Pace::every(3),
            takes: no_files,
        })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        let (name, value) = self.0.bearer()?;
        Ok(request.header(&name, value))
    }

    /// The voices of the account.
    fn own(&self, go: &dyn Fn() -> bool) -> Result<Vec<Value>> {
        let mut voices = vec![];
        for page in 1..=MOST_PAGES {
            let place = self.0.url(&format!("/model?page_size=100&page_number={page}&self=true"))?;
            let list = net::expect_json(self.0.name, self.signed(Request::get(place))?, go)?;
            let items = list["items"].as_array().cloned().unwrap_or_default();
            let more = list["has_more"].as_bool().unwrap_or(items.len() == 100) && !items.is_empty();
            voices.extend(items);
            if !more {
                break;
            }
        }
        voices.retain(|v| v["type"] != "svc" && v["_id"].as_str().is_some_and(|id| !id.is_empty()));
        Ok(voices)
    }

    /// The service has no list of voices that belong to nobody. Voices of its library are made by its users, so only speech without
    /// a named voice, where the service takes its own, counts as stock.
    fn voice(&self, wanted: &str, go: &dyn Fn() -> bool) -> Result<(VoiceKind, String, String)> {
        let wanted = wanted.trim();
        if wanted.is_empty() {
            return Ok((VoiceKind::Stock, String::new(), "the voice of the service".into()));
        }
        // The whole list, so that the name in question goes nowhere before the person has agreed.
        let voices = self.own(go)?;
        let id = |v: &Value| v["_id"].as_str().unwrap_or("").to_owned();
        let title = |v: &Value| v["title"].as_str().unwrap_or("").trim().to_lowercase();
        let low = wanted.to_lowercase();
        let by = |f: &dyn Fn(&Value) -> bool| voices.iter().find(|v| f(v));
        let found = by(&|v| id(v) == wanted).or_else(|| by(&|v| title(v) == low)).or_else(|| by(&|v| title(v).starts_with(&low)));
        match found {
            Some(v) => Ok((VoiceKind::Copied, id(v), v["title"].as_str().unwrap_or(wanted).to_owned())),
            // Ids are 32 hexadecimal digits. One from the library may be anybody's.
            None if wanted.len() == 32 && wanted.bytes().all(|b| b.is_ascii_hexdigit()) => Ok((VoiceKind::Unknown, wanted.to_owned(), wanted.to_owned())),
            None => Err(ConnectError::Invalid(format!(
                "Your Fish Audio account has no voice called {wanted}. For a voice of its library, give the id at the end of its address."
            ))),
        }
    }
}

impl Provider for Fish {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Speech in many languages, and speech written down. Its pictures and video have no documented API. Its MCP server offers them.",
            &["s3-pro", "s3-pro-free", "s2.1-pro", "s2-pro"],
            "Fish Audio charges the API credit of your account. Speech is charged by the length of the text in bytes.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        let wallet = self.0.look(self.signed(Request::get(self.0.url("/wallet/self/api-credit")?))?)?;
        let credit = wallet["credit"].as_str().map(str::to_owned).or_else(|| wallet["credit"].as_number().map(ToString::to_string));
        Ok(credit.map_or("The key works.".into(), |c| format!("The key works. The API credit is {}.", net::shorten(&c, 20))))
    }

    fn estimate(&self, job: &Job) -> Option<String> {
        let count = job.prompt.trim().len();
        (job.task == Some(Task::TextToSpeech) && count > 0).then(|| format!("{count} bytes of text. The price of a byte depends on the model."))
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
        let mut body = json!({"text": run.prompt()?, "format": "mp3", "mp3_bitrate": 192, "latency": "normal"});
        let voice = self.voice(&job.voice, &|| run.go())?.1;
        if !voice.is_empty() {
            body["reference_id"] = voice.into();
        }
        let request = Request::post(self.0.url("/v1/tts")?).header("model", run.model.as_str()).json(&run.with_extra(body));
        let reply = run.direct(self.signed(request)?)?;
        let id = reply.head.header("x-fish-trace-id").unwrap_or("").to_owned();
        run.done(vec![run.save_bytes(&reply.body, &reply.head.content_type(), &id)?], None)
    }

    fn hears(&self) -> Option<Hears> {
        Some(Hears { model: HEARS.into(), longest: Some(3600.0) })
    }

    fn hear(&self, sound: &Path, language: &str, progress: &dyn Fn(f64, &str) -> bool) -> Result<Heard> {
        // Laughs stay out of the text. Who speaks comes in a list of its own, and the marks in the text are taken out.
        let mut form = Form::new().file("audio", sound).text("ignore_timestamps", "false").text("diarize", "true").text("tag_audio_events", "false");
        if !language.is_empty() {
            form = form.text("language", language);
        }
        let request = Request::post(self.0.url("/v1/asr")?).header("model", HEARS).form(form);
        let said = self.0.listen(self.signed(request)?, progress)?;
        let segments = said["segments"].as_array().ok_or_else(|| self.0.strange())?;
        let turns = said["speaker_turns"].as_array().cloned().unwrap_or_default();
        let speaker = |at: f64| {
            let turn = turns.iter().find(|t| t["start"].as_f64().unwrap_or(0.0) <= at && at < t["end"].as_f64().unwrap_or(0.0));
            turn.and_then(|t| t["speaker"].as_str()).unwrap_or("").to_owned()
        };
        let mut words = vec![];
        for s in segments {
            let (start, end) = (s["start"].as_f64().unwrap_or(0.0), s["end"].as_f64().unwrap_or(0.0));
            words.extend(hearing::spread(&hearing::plain(s["text"].as_str().unwrap_or("")), start, end, &speaker((start + end) / 2.0)));
        }
        if words.is_empty() && !said["text"].as_str().unwrap_or("").trim().is_empty() {
            return Err(self.0.remote("the answer has words but no times."));
        }
        let heard = said["language_code"].as_str().unwrap_or(language);
        Ok(Heard::new(heard, words, HEARS))
    }
}
