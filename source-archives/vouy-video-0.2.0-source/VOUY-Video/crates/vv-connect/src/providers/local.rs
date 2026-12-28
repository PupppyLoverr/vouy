//! Image and video programs on the user's own computer or network: ComfyUI, and servers with the Automatic1111 API.

use super::desk::{Desk, Look, Pace, Run, Takes, base64_of};
use super::{Copied, Copies, Job, Output, Provider, ProviderInfo, Task};
use crate::credentials::Store;
use crate::net::{self, Form, Request};
use crate::{ConnectError, Result};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const FREE: &str = "Free. It runs on your own computer.";

fn whole(run: &Run, usual: u32) -> (u32, u32) {
    // These programs want multiples of 8.
    let edge = |n: Option<u32>| (n.filter(|n| *n > 0).unwrap_or(usual).div_ceil(8) * 8).min(8192);
    (edge(run.job.width), edge(run.job.height))
}

fn seed(job: &Job) -> u64 {
    job.seed.unwrap_or_else(|| u64::from(u32::from_le_bytes(net::random::<4>())))
}

fn signed(desk: &Desk, request: Request) -> Request {
    // Most have no key. One behind a gate can get one.
    match desk.store.get(desk.id) {
        Some(key) if !key.trim().is_empty() => request.header("Authorization", format!("Bearer {}", key.trim())),
        _ => request,
    }
}

fn local_info(desk: &Desk, about: &str, usual: &dyn Fn(Task) -> Option<&'static str>) -> ProviderInfo {
    ProviderInfo { local: true, key_url: String::new(), ..desk.info(about, &[], FREE, usual) }
}

/// ComfyUI runs workflows. The user can give their own, saved with "Export (API)", with marks such as {{prompt}} in it.
pub(crate) struct Comfy(pub Desk);

/// One of each kind at most. Which ones is up to the workflow, so `run` looks again when it has read that.
fn comfy_takes(_: Task, _: &str) -> Takes {
    Takes { pictures: (0, 1), videos: (0, 1), sounds: (0, 1) }
}

fn comfy_usual(task: Task) -> Option<&'static str> {
    (task != Task::Chat).then_some("workflow")
}

/// The plain text-to-picture workflow that ships with ComfyUI, for people without one of their own.
fn plain_workflow() -> Value {
    json!({
        "1": {"class_type": "CheckpointLoaderSimple", "inputs": {"ckpt_name": "{{model}}"}},
        "2": {"class_type": "CLIPTextEncode", "inputs": {"text": "{{prompt}}", "clip": ["1", 1]}},
        "3": {"class_type": "CLIPTextEncode", "inputs": {"text": "{{negative}}", "clip": ["1", 1]}},
        "4": {"class_type": "EmptyLatentImage", "inputs": {"width": "{{width}}", "height": "{{height}}", "batch_size": 1}},
        "5": {"class_type": "KSampler", "inputs": {"seed": "{{seed}}", "steps": 25, "cfg": 6.5, "sampler_name": "euler", "scheduler": "normal", "denoise": 1.0,
            "model": ["1", 0], "positive": ["2", 0], "negative": ["3", 0], "latent_image": ["4", 0]}},
        "6": {"class_type": "VAEDecode", "inputs": {"samples": ["5", 0], "vae": ["1", 2]}},
        "7": {"class_type": "SaveImage", "inputs": {"filename_prefix": "vouy", "images": ["6", 0]}}
    })
}

/// Puts values in place of marks. A text that is only a mark becomes the value itself, so that numbers stay numbers.
fn fill(value: &mut Value, marks: &Map<String, Value>) {
    match value {
        Value::String(text) => {
            let alone = text.trim().strip_prefix("{{").and_then(|t| t.strip_suffix("}}")).and_then(|name| marks.get(name.trim()));
            if let Some(found) = alone {
                *value = found.clone();
                return;
            }
            for (name, with) in marks {
                let mark = format!("{{{{{name}}}}}");
                if text.contains(&mark) {
                    *text = text.replace(&mark, &with.as_str().map_or_else(|| with.to_string(), str::to_owned));
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|v| fill(v, marks)),
        Value::Object(map) => map.values_mut().for_each(|v| fill(v, marks)),
        _ => {}
    }
}

impl Comfy {
    pub fn new(store: Arc<Store>) -> Self {
        Comfy(Desk {
            store,
            id: "comfyui",
            name: "ComfyUI",
            base: "http://127.0.0.1:8188",
            key_url: "",
            pace: Pace { first: Duration::from_millis(500), longest: Duration::from_secs(2), limit: Duration::from_secs(24 * 3600) },
            takes: comfy_takes,
        })
    }

    fn get(&self, path: &str) -> Result<Request> {
        Ok(signed(&self.0, Request::get(self.0.url(path)?)))
    }

    fn post(&self, path: &str) -> Result<Request> {
        Ok(signed(&self.0, Request::post(self.0.url(path)?)))
    }

    /// The workflow: from the job, from the settings, or the plain one.
    fn workflow(&self, job: &Job) -> Result<Value> {
        let from = |text: &str| -> Result<Value> {
            let text = std::fs::read_to_string(text).map_err(|e| ConnectError::Invalid(format!("Could not read the workflow {text}: {e}.")))?;
            serde_json::from_str(&text).map_err(|_| ConnectError::Invalid("The workflow is not valid JSON. Save it in ComfyUI with Export (API).".into()))
        };
        let flow = match &job.extra["workflow"] {
            Value::String(path) => from(path)?,
            Value::Object(flow) => Value::Object(flow.clone()),
            _ => match self.0.store.setting(self.0.id, "workflow") {
                Some(path) => from(&path)?,
                None if job.task == Some(Task::TextToImage) => plain_workflow(),
                None => {
                    return Err(ConnectError::Invalid(
                        "For this, ComfyUI needs a workflow. Save one there with Export (API) and choose it in Connections.".into(),
                    ));
                }
            },
        };
        if flow.get("nodes").is_some() {
            return Err(ConnectError::Invalid("This workflow is in the format for editing. Save it in ComfyUI with Export (API) instead.".into()));
        }
        let is_flow = flow.as_object().is_some_and(|f| !f.is_empty() && f.values().all(|n| n["class_type"].is_string()));
        if is_flow { Ok(flow) } else { Err(ConnectError::Invalid("The workflow has no steps that ComfyUI could run.".into())) }
    }

    fn first_model(&self, run: &Run) -> Result<String> {
        let about = net::expect_json(self.0.name, self.get("/object_info/CheckpointLoaderSimple")?, &|| run.go())?;
        let names = &about["CheckpointLoaderSimple"]["input"]["required"]["ckpt_name"];
        // Newer versions describe the list as an object in the second place.
        let first = names[0][0].as_str().or_else(|| names[1]["options"][0].as_str());
        first.map(str::to_owned).ok_or_else(|| ConnectError::Invalid("ComfyUI has no model yet. Put one into its folder models/checkpoints first.".into()))
    }

    fn upload(&self, run: &Run, file: &Path) -> Result<Value> {
        run.say(0.01, "Uploading")?;
        // Its one upload address takes every kind of file.
        let form = Form::new().text("overwrite", "false").file("image", file);
        let made = net::expect_json(self.0.name, self.post("/upload/image")?.form(form), &|| run.go())?;
        let name = made["name"].as_str().ok_or_else(|| self.0.strange())?;
        Ok(match made["subfolder"].as_str().filter(|s| !s.is_empty()) {
            Some(folder) => format!("{folder}/{name}").into(),
            None => name.into(),
        })
    }
}

/// What ComfyUI says about a job in its history.
fn comfy_read(history: &Value, id: &str) -> Look {
    let entry = &history[id];
    if entry.is_null() {
        return Look::Waiting(None, "Making it".into());
    }
    if entry["status"]["status_str"] == "error" {
        let messages = entry["status"]["messages"].as_array().into_iter().flatten();
        let told = messages.filter(|m| m[0] == "execution_error").find_map(|m| {
            let node = m[1]["node_type"].as_str().unwrap_or("a step");
            m[1]["exception_message"].as_str().map(|t| format!("{node}: {}", t.trim()))
        });
        return Look::Failed(told.unwrap_or_else(|| "the workflow stopped. Look at the window of ComfyUI.".into()));
    }
    Look::Done(entry["outputs"].clone())
}

impl Provider for Comfy {
    fn info(&self) -> ProviderInfo {
        local_info(
            &self.0,
            "Runs your own ComfyUI workflows. Marks such as {{prompt}}, {{seed}}, {{width}}, {{height}}, {{frames}}, {{image}}, {{video}} and {{audio}} in the workflow are filled in.",
            &comfy_usual,
        )
    }

    fn check(&self) -> Result<String> {
        let about = net::expect_json(self.0.name, self.get("/system_stats")?.idle(Duration::from_secs(10)), &|| true)?;
        let version = about["system"]["comfyui_version"].as_str().ok_or_else(|| self.0.strange())?;
        let card = about["devices"][0]["name"].as_str().map_or(String::new(), |n| format!(" It uses {}.", net::shorten(n, 80)));
        Ok(format!("ComfyUI {version} answers.{card}"))
    }

    fn estimate(&self, _: &Job) -> Option<String> {
        Some(FREE.into())
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &comfy_usual).map(|_| ())
    }

    fn copies(&self, job: &Job) -> Result<Copies> {
        let mut out = self.0.copies(job, &self.info(), &comfy_usual, true, None)?;
        if job.task.is_some_and(|t| t != Task::Chat)
            && let (Some(step), _) = super::look_through(&self.workflow(job)?)
        {
            out.needs.push(Copied::other(self.0.id, format!("the step '{step}' of the workflow")));
        }
        Ok(out)
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        let run = Run::new(&self.0, job, dir, progress, &comfy_usual)?;
        let mut flow = self.workflow(job)?;
        let text = flow.to_string();
        let wants = |mark: &str| text.contains(&format!("{{{{{mark}}}}}"));
        let (width, height) = whole(&run, 1024);
        let rate = job.extra["fps"].as_f64().filter(|r| *r > 0.0).unwrap_or(24.0);
        let mut marks = Map::new();
        marks.insert("negative".into(), job.extra["negative"].as_str().unwrap_or("").into());
        marks.insert("seed".into(), seed(job).into());
        marks.insert("width".into(), width.into());
        marks.insert("height".into(), height.into());
        marks.insert("seconds".into(), json!(job.seconds.unwrap_or(5.0)));
        marks.insert("frames".into(), ((job.seconds.unwrap_or(5.0) * rate).round() as u64 + 1).into());
        if wants("model") {
            let model = if run.model == "workflow" { self.first_model(&run)? } else { run.model.clone() };
            marks.insert("model".into(), model.into());
        }
        for (kind, called) in [("image", "a picture"), ("video", "a video"), ("audio", "a sound file")] {
            if !wants(kind) && !run.inputs(kind).is_empty() {
                return Err(ConnectError::Invalid(format!(
                    "This ComfyUI workflow has no place for {called}. Nothing was sent. Put {{{{{kind}}}}} where it loads one, and save it again with Export (API)."
                )));
            }
        }
        for kind in ["image", "video", "audio"] {
            if wants(kind) {
                marks.insert(kind.into(), self.upload(&run, run.input(kind)?)?);
            }
        }
        if wants("prompt") {
            run.prompt()?;
        }
        // Last, so that a mark inside the text of the user stays as it is.
        fill(&mut flow, &marks);
        fill(&mut flow, &Map::from_iter([("prompt".to_owned(), job.prompt.trim().into())]));

        let made = run.create(self.post("/prompt")?.json(&json!({"prompt": flow, "client_id": format!("vouy-{}", net::random_hex(8))})))?;
        if let Some(why) = made["node_errors"].as_object().filter(|e| !e.is_empty()) {
            return Err(self.0.remote(format!("a step of the workflow does not fit: {}", net::shorten(&Value::Object(why.clone()).to_string(), 300))));
        }
        let id = made["prompt_id"].as_str().ok_or_else(|| self.0.strange())?;
        let history = self.get(&format!("/history/{}", net::percent(id)))?;
        let look = || Request { headers: history.headers.clone(), ..Request::get(history.url.clone()) };
        let outputs = match run.wait(id, &look, &|v| comfy_read(v, id), None) {
            Err(ConnectError::Cancelled) => {
                self.stop(id);
                return Err(ConnectError::Cancelled);
            }
            other => other?,
        };
        let mut found = vec![];
        for item in outputs.as_object().into_iter().flatten().flat_map(|(_, node)| ["images", "gifs", "videos", "video", "audio"].map(|k| node[k].clone())) {
            for file in item.as_array().into_iter().flatten().filter(|f| f["type"] != "temp") {
                let part = |k: &str| net::percent(file[k].as_str().unwrap_or(""));
                if !part("filename").is_empty() {
                    let url = self.0.url(&format!("/view?filename={}&subfolder={}&type={}", part("filename"), part("subfolder"), part("type")))?;
                    found.push(run.save_url(&url, &history.headers, id)?);
                }
            }
        }
        if found.is_empty() {
            return Err(self.0.remote("the workflow saved nothing. Add a step that saves its result."));
        }
        run.done(found, None)
    }
}

impl Comfy {
    /// Takes the job out of the queue, and stops it when it is the one that runs.
    fn stop(&self, id: &str) {
        let send = |request: Result<Request>| request.and_then(|r| net::fetch(self.0.name, r.idle(Duration::from_secs(5)), &|| true));
        let _ = send(self.post("/queue").map(|r| r.json(&json!({"delete": [id]}))));
        let running = send(self.get("/queue")).ok().and_then(|r| r.json()).unwrap_or_default();
        if running["queue_running"].as_array().into_iter().flatten().any(|job| job[1] == id) {
            let _ = send(self.post("/interrupt").map(|r| r.json(&json!({"prompt_id": id}))));
        }
    }
}

/// Servers with the API of the Stable Diffusion web UI by Automatic1111, such as Forge and SD.Next.
pub(crate) struct WebUi(pub Desk);

fn web_takes(task: Task, _: &str) -> Takes {
    if task == Task::ImageToImage { Takes::pictures(1, 1) } else { Takes::NOTHING }
}

fn web_usual(task: Task) -> Option<&'static str> {
    matches!(task, Task::TextToImage | Task::ImageToImage).then_some("")
}

impl WebUi {
    pub fn new(store: Arc<Store>) -> Self {
        WebUi(Desk { store, id: "webui", name: "Stable Diffusion web UI", base: "http://127.0.0.1:7860", key_url: "", pace: Pace::every(1), takes: web_takes })
    }
}

impl Provider for WebUi {
    fn info(&self) -> ProviderInfo {
        local_info(&self.0, "Pictures from a program with the Automatic1111 API. Start it with --api.", &web_usual)
    }

    fn check(&self) -> Result<String> {
        let models = net::expect_json(self.0.name, signed(&self.0, Request::get(self.0.url("/sdapi/v1/sd-models")?)).idle(Duration::from_secs(10)), &|| true)?;
        let count = models.as_array().ok_or_else(|| self.0.strange())?.len();
        Ok(format!("It answers. It has {count} {}.", if count == 1 { "model" } else { "models" }))
    }

    fn estimate(&self, _: &Job) -> Option<String> {
        Some(FREE.into())
    }

    fn fits(&self, job: &Job) -> Result<()> {
        self.0.fits(job, &web_usual).map(|_| ())
    }

    fn copies(&self, job: &Job) -> Result<Copies> {
        self.0.copies(job, &self.info(), &web_usual, false, None)
    }

    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        let run = Run::new(&self.0, job, dir, progress, &web_usual)?;
        let (width, height) = whole(&run, 1024);
        let mut body = json!({"prompt": run.prompt()?, "width": width, "height": height, "seed": seed(job), "steps": 25});
        let path = if run.task == Task::ImageToImage {
            body["init_images"] = json!([base64_of(run.input("image")?)?]);
            body["denoising_strength"] = 0.6.into();
            "/sdapi/v1/img2img"
        } else {
            "/sdapi/v1/txt2img"
        };
        if !run.model.is_empty() {
            body["override_settings"] = json!({"sd_model_checkpoint": run.model});
        }
        // The answer comes only at the end, so a second address tells how far it is.
        let asked = RefCell::new(Instant::now());
        let place = self.0.url("/sdapi/v1/progress?skip_current_image=true")?;
        let look = || {
            if asked.borrow().elapsed() > self.0.pace.first {
                let state =
                    net::fetch(self.0.name, signed(&self.0, Request::get(place.clone())).idle(Duration::from_secs(2)), &|| true).ok().and_then(|r| r.json());
                if let Some(part) = state.and_then(|s| s["progress"].as_f64()) {
                    let _ = run.say(0.05 + part.clamp(0.0, 1.0) * 0.85, "Making it");
                }
                *asked.borrow_mut() = Instant::now();
            }
            run.go()
        };
        run.say(0.05, "Making it")?;
        let request = signed(&self.0, Request::post(self.0.url(path)?).json(&run.with_extra(body))).idle(Duration::from_secs(3600));
        let reply = net::fetch(self.0.name, request, &look);
        if matches!(reply, Err(ConnectError::Cancelled)) {
            let _ = net::fetch(
                self.0.name,
                signed(&self.0, Request::post(self.0.url("/sdapi/v1/interrupt")?).json(&json!({}))).idle(Duration::from_secs(5)),
                &|| true,
            );
        }
        let reply = reply?;
        if !reply.head.is_ok() {
            return Err(net::refused(self.0.name, &reply));
        }
        let made = reply.json().ok_or_else(|| self.0.strange())?;
        let outputs = made["images"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|d| run.save_base64(d, "image/png", ""))
            .collect::<Result<Vec<_>>>()?;
        run.done(outputs, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks() {
        let mut flow = json!({"a": "{{seed}}", "b": "size {{width}} of {{ seed }}", "c": ["{{prompt}}"], "d": 1});
        fill(&mut flow, &Map::from_iter([("seed".to_owned(), json!(7)), ("width".to_owned(), json!(64)), ("prompt".to_owned(), json!("a \"b\""))]));
        assert_eq!(flow, json!({"a": 7, "b": "size 64 of {{ seed }}", "c": ["a \"b\""], "d": 1}));
    }
}
