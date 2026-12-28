//! Replicate: runs any public model by its name. https://replicate.com/docs/reference/http

use super::desk::{ANY, Desk, Look, Pace, Run, Takes, addresses};
use super::{Copies, Job, Output, Provider, ProviderInfo, Task};
use crate::credentials::Store;
use crate::net::{self, Form, Request};
use crate::{ConnectError, Result};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::sync::Arc;

pub(crate) struct Replicate(pub Desk);

fn usual(task: Task) -> Option<&'static str> {
    (task != Task::Chat).then_some("")
}

/// The model says itself what it takes, so `input` looks again before it sends a file.
fn takes(_: Task, _: &str) -> Takes {
    Takes { pictures: (0, ANY), videos: (0, ANY), sounds: (0, ANY) }
}

impl Replicate {
    pub fn new(store: Arc<Store>) -> Self {
        Replicate(Desk {
            store,
            id: "replicate",
            name: "Replicate",
            base: "https://api.replicate.com",
            key_url: "https://replicate.com/account/api-tokens",
            pace: Pace::every(2),
            takes,
        })
    }

    fn signed(&self, request: Request) -> Result<Request> {
        let (name, value) = self.0.bearer()?;
        Ok(request.header(&name, value))
    }

    fn upload(&self, run: &Run, file: &Path) -> Result<Value> {
        run.say(0.01, "Uploading")?;
        let made = net::expect_json(self.0.name, self.signed(Request::post(self.0.url("/v1/files")?).form(Form::new().file("content", file)))?, &|| run.go())?;
        made["urls"]["get"].as_str().map(Value::from).ok_or_else(|| self.0.strange())
    }

    /// Fills in the fields that this model has, as its own description names them.
    fn input(&self, run: &Run, schema: &Value) -> Result<Value> {
        let job = run.job;
        let known = schema["components"]["schemas"]["Input"]["properties"].as_object().cloned().unwrap_or_default();
        let mut input = Map::new();
        let field = |names: &[&str]| -> Option<String> {
            if known.is_empty() { Some(names[0].to_owned()) } else { names.iter().find(|n| known.contains_key(**n)).map(|n| (*n).to_owned()) }
        };
        if !job.prompt.trim().is_empty() {
            let name = field(&["prompt", "text", "input_text", "caption"]).ok_or_else(|| ConnectError::Invalid(format!("{} takes no text.", run.model)))?;
            input.insert(name, job.prompt.trim().into());
        }
        let files: [(&str, &[&str]); 3] = [
            ("image", &["image", "first_frame_image", "start_image", "input_image", "image_input", "images", "input_images", "img", "image_prompt", "face"]),
            ("video", &["video", "input_video", "video_input", "reference_video", "face"]),
            ("audio", &["audio", "input_audio", "audio_input", "audio_file", "song_input"]),
        ];
        // Every file must have its place before the first one is sent.
        let mut places = vec![];
        for (kind, names) in files {
            let given = run.inputs(kind);
            if given.is_empty() {
                continue;
            }
            let name = field(names).ok_or_else(|| {
                ConnectError::Invalid(format!("{} takes no {kind} file, or gives it an unusual name. Put it in the extra settings.", run.model))
            })?;
            let many = known.get(&name).is_some_and(|p| p["type"] == "array");
            if places.iter().any(|(taken, _, _)| *taken == name) {
                return Err(ConnectError::Invalid(format!("{} takes one file as {name}. This job has two kinds. Nothing was sent.", run.model)));
            }
            if !many && given.len() > 1 {
                return Err(ConnectError::Invalid(format!("{} takes one {kind} file. This job has {}. Nothing was sent.", run.model, given.len())));
            }
            places.push((name, many, given));
        }
        for (name, many, given) in places {
            let value = if many { given.iter().map(|f| self.upload(run, f)).collect::<Result<Vec<_>>>()?.into() } else { self.upload(run, given[0])? };
            input.insert(name, value);
        }
        // These go along only when the model is known to have them.
        if let Some(name) = field(&["duration", "seconds", "video_length"]).filter(|n| known.contains_key(n))
            && let Some(seconds) = job.seconds
        {
            let choices = choices(schema, &known[&name]);
            let nearest = choices
                .iter()
                .filter(|c| c.as_f64().is_some_and(|c| c >= seconds))
                .min_by(|a, b| a.as_f64().unwrap_or(0.0).total_cmp(&b.as_f64().unwrap_or(0.0)));
            let whole = known[&name]["type"] == "integer" || !choices.is_empty();
            input.insert(name, nearest.cloned().unwrap_or_else(|| if whole { json!(seconds.ceil() as u64) } else { json!(seconds) }));
        }
        if known.contains_key("aspect_ratio") && job.width.is_some() {
            let choices = choices(schema, &known["aspect_ratio"]);
            let list: Vec<&str> = choices.iter().filter_map(Value::as_str).filter(|c| c.contains(':')).collect();
            input.insert("aspect_ratio".into(), run.ratio(if list.is_empty() { &["16:9", "9:16", "1:1"] } else { &list }).into());
        }
        if known.contains_key("seed")
            && let Some(seed) = job.seed
        {
            input.insert("seed".into(), (seed & 0x7fff_ffff).into());
        }
        Ok(run.with_extra(Value::Object(input)))
    }
}

/// The allowed values of a field, which the description keeps in a second place.
fn choices(schema: &Value, field: &Value) -> Vec<Value> {
    let place = field["allOf"][0]["$ref"].as_str().or(field["$ref"].as_str()).and_then(|r| r.strip_prefix('#'));
    let source = place.and_then(|p| schema.pointer(p)).unwrap_or(field);
    source["enum"].as_array().cloned().unwrap_or_default()
}

fn read(made: &Value) -> Look {
    match made["status"].as_str().unwrap_or("") {
        "succeeded" => Look::Done(made.clone()),
        "failed" => Look::Failed(net::message_of(&made["error"]).unwrap_or_default()),
        "canceled" | "aborted" => Look::Failed("the job was cancelled there.".into()),
        "processing" => {
            // Many models print how far they are.
            let part = made["logs"].as_str().and_then(|l| l.rsplit_once('%')).and_then(|(before, _)| {
                let digits = before.rfind(|c: char| !c.is_ascii_digit()).map_or(before, |i| &before[i + 1..]);
                digits.parse::<f64>().ok().filter(|p| *p <= 100.0)
            });
            Look::Waiting(part.map(|p| p / 100.0), "Making it".into())
        }
        _ => Look::Waiting(Some(0.0), "Starting the model".into()),
    }
}

impl Provider for Replicate {
    fn info(&self) -> ProviderInfo {
        self.0.info(
            "Runs any public model by its name, such as owner/model. Copy the name from replicate.com/explore.",
            &[],
            "Replicate charges by the run time of the model or by its results. The price is on the page of the model.",
            &usual,
        )
    }

    fn check(&self) -> Result<String> {
        let account = self.0.look(self.signed(Request::get(self.0.url("/v1/account")?))?)?;
        Ok(account["username"].as_str().map_or("The key works.".into(), |name| format!("The key works. The account is {name}.")))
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
        let who = self.0.name;
        let (name, version) = run.model.split_once(':').map_or((run.model.as_str(), None), |(n, v)| (n, Some(v.to_owned())));
        if name.split('/').count() != 2 || name.split('/').any(str::is_empty) {
            return Err(ConnectError::Invalid("Enter the name of a model from replicate.com/explore, such as owner/model.".into()));
        }
        run.say(0.0, "Reading about the model")?;
        let place = self.0.url(&format!("/v1/models/{}", net::percent_path(name)))?;
        let about = match &version {
            None => net::expect_json(who, self.signed(Request::get(place.clone()))?, &|| run.go())?["latest_version"].clone(),
            Some(v) => net::expect_json(who, self.signed(Request::get(format!("{place}/versions/{}", net::percent(v))))?, &|| run.go())?,
        };
        let input = self.input(&run, &about["openapi_schema"])?;
        let by_version = |version: &str| -> Result<Request> {
            self.signed(Request::post(self.0.url("/v1/predictions")?).json(&json!({"version": version, "input": input})))
        };
        let made = match &version {
            Some(version) => run.create(by_version(version)?)?,
            None => match run.create(self.signed(Request::post(format!("{place}/predictions")).json(&json!({"input": input})))?) {
                // Only models that Replicate looks after run by name. For the rest nothing was started, and the version is needed.
                Err(ConnectError::Remote { reason, .. }) if reason.contains("not found") && about["id"].is_string() => {
                    run.create(by_version(about["id"].as_str().unwrap_or(""))?)?
                }
                other => other?,
            },
        };
        let id = made["id"].as_str().ok_or_else(|| self.0.strange())?;
        let place = self.0.url(&format!("/v1/predictions/{}", net::percent(id)))?;
        let headers = self.signed(Request::get(""))?.headers;
        let look = || Request { headers: headers.clone(), ..Request::get(place.clone()) };
        let cancel = || Request { headers: headers.clone(), ..Request::post(format!("{place}/cancel")) };
        let done = run.wait(id, &look, &read, Some(&cancel))?;
        let ours = net::origin(&place).map(|o| o.0);
        let save = |url: &String| {
            let auth = if net::origin(url).map(|o| o.0) == ours { headers.clone() } else { vec![] };
            run.save_url(url, &auth, id)
        };
        let outputs = addresses(&done["output"]).iter().map(save).collect::<Result<Vec<_>>>()?;
        run.done(outputs, None)
    }
}
