//! What all adapters share: the key and address from the store, careful polling, uploads, and saving results.

use super::{Job, Output, ProviderInfo, Task};
use crate::credentials::Store;
use crate::net::{self, Form, Reply, Request, mime_of};
use crate::redact::redact;
use crate::{ConnectError, Result};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often to look at a running job, and for how long.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pace {
    pub first: Duration,
    pub longest: Duration,
    pub limit: Duration,
}

impl Pace {
    pub const fn every(seconds: u64) -> Pace {
        Pace { first: Duration::from_secs(seconds), longest: Duration::from_secs(15), limit: Duration::from_secs(3 * 3600) }
    }
}

/// How many files of each kind an adapter uses for one task: at least and at most.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Takes {
    pub pictures: (usize, usize),
    pub videos: (usize, usize),
    pub sounds: (usize, usize),
}

/// As many as the person gives.
pub(crate) const ANY: usize = usize::MAX;

impl Takes {
    pub const NOTHING: Takes = Takes { pictures: (0, 0), videos: (0, 0), sounds: (0, 0) };

    pub const fn pictures(least: usize, most: usize) -> Takes {
        Takes { pictures: (least, most), ..Takes::NOTHING }
    }

    pub const fn videos(least: usize, most: usize) -> Takes {
        Takes { videos: (least, most), ..Takes::NOTHING }
    }

    fn kinds(&self) -> [(&'static str, (usize, usize)); 3] {
        [("image", self.pictures), ("video", self.videos), ("audio", self.sounds)]
    }

    /// Such as "up to 3 pictures and one sound file".
    fn words(&self) -> String {
        let parts: Vec<String> = self
            .kinds()
            .into_iter()
            .filter(|(_, (_, most))| *most > 0)
            .map(|(kind, (least, most))| match most {
                ANY => format!("any number of {}", many(kind)),
                1 if least == 0 => format!("at most {}", counted(kind, 1)),
                1 => counted(kind, 1),
                most if least == most => counted(kind, most),
                most => format!("up to {}", counted(kind, most)),
            })
            .collect();
        if parts.is_empty() { "no files".into() } else { list(&parts) }
    }

    fn fits(&self, given: &Given) -> bool {
        given.other.is_empty() && self.kinds().into_iter().zip(given.counts()).all(|((_, (_, most)), n)| n <= most)
    }
}

/// The files of a job, by kind.
struct Given<'a> {
    counts: [usize; 3],
    other: Vec<&'a Path>,
}

impl<'a> Given<'a> {
    fn of(job: &'a Job) -> Self {
        let mut given = Given { counts: [0; 3], other: vec![] };
        for file in &job.inputs {
            match ["image/", "video/", "audio/"].iter().position(|k| mime_of(file).starts_with(k)) {
                Some(kind) => given.counts[kind] += 1,
                None => given.other.push(file),
            }
        }
        given
    }

    fn counts(&self) -> [usize; 3] {
        self.counts
    }

    fn words(&self) -> String {
        list(&["image", "video", "audio"].into_iter().zip(self.counts).filter(|(_, n)| *n > 0).map(|(kind, n)| counted(kind, n)).collect::<Vec<_>>())
    }
}

/// For services that take only text.
pub(crate) fn no_files(_: Task, _: &str) -> Takes {
    Takes::NOTHING
}

fn many(kind: &str) -> &'static str {
    match kind {
        "image" => "pictures",
        "video" => "videos",
        _ => "sound files",
    }
}

fn counted(kind: &str, n: usize) -> String {
    let one = many(kind).trim_end_matches('s');
    if n == 1 { format!("one {one}") } else { format!("{n} {}", many(kind)) }
}

fn list(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// What a person calls a task.
fn called(task: Task) -> &'static str {
    match task {
        Task::TextToVideo => "video from text",
        Task::ImageToVideo => "video from a picture",
        Task::VideoToVideo => "video from a video",
        Task::TextToImage => "a picture from text",
        Task::ImageToImage => "a picture from a picture",
        Task::TextToSpeech => "speech",
        Task::SoundEffect => "a sound effect",
        Task::Music => "music",
        Task::LipSync => "lip sync",
        Task::Upscale => "a larger video",
        Task::RemoveBackground => "removing a background",
        Task::Chat => "text",
    }
}

/// Tasks that make the same kind of thing from other files.
fn kin(task: Task) -> &'static [Task] {
    match task {
        Task::TextToVideo | Task::ImageToVideo | Task::VideoToVideo => &[Task::ImageToVideo, Task::VideoToVideo],
        Task::TextToImage | Task::ImageToImage => &[Task::ImageToImage],
        _ => &[],
    }
}

/// The name of a task in calls, such as `image_to_video`.
fn id_of(task: Task) -> String {
    serde_json::to_value(task).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

/// One service as an adapter sees it.
#[derive(Clone)]
pub(crate) struct Desk {
    pub store: Arc<Store>,
    pub id: &'static str,
    pub name: &'static str,
    pub base: &'static str,
    pub key_url: &'static str,
    pub pace: Pace,
    /// The files that the adapter uses for a task with a model. Nothing else may be given, since it would be left out without a word.
    pub takes: fn(Task, &str) -> Takes,
}

/// Longest wait for services that answer only when the work is done.
pub(crate) const SLOW_ANSWER: Duration = Duration::from_secs(600);

impl Desk {
    pub fn key(&self) -> Result<String> {
        self.store
            .get(self.id)
            .map(|k| k.trim().to_owned())
            .filter(|k| !k.is_empty())
            .ok_or_else(|| ConnectError::Invalid(format!("{} needs a key. Get one at {} and enter it in Connections.", self.name, self.key_url)))
    }

    /// An address of the service. The user can point an adapter at another host.
    pub fn url(&self, path: &str) -> Result<String> {
        let base = self.store.setting(self.id, "base_url").unwrap_or_else(|| self.base.to_owned());
        let host = net::host_of(&base);
        if base.starts_with("http://") && !net::is_local(&host) {
            return Err(ConnectError::Invalid(format!("The address for {} uses http:// without encryption. Use an https:// address.", self.name)));
        }
        Ok(format!("{}{path}", base.trim_end_matches('/')))
    }

    /// The entry for the list of services. `usual` says which tasks it has.
    pub fn info(&self, about: &str, models: &[&str], pricing: &str, usual: &dyn Fn(Task) -> Option<&'static str>) -> ProviderInfo {
        ProviderInfo {
            id: self.id.into(),
            name: self.name.into(),
            about: about.into(),
            tasks: Task::ALL.into_iter().filter(|t| usual(*t).is_some()).collect(),
            models: models.iter().map(|m| (*m).to_owned()).collect(),
            key_url: self.key_url.into(),
            credential: self.id.into(),
            pricing: pricing.into(),
            local: false,
            tested_live: false,
        }
    }

    pub fn bearer(&self) -> Result<(String, String)> {
        Ok(("Authorization".into(), format!("Bearer {}", self.key()?)))
    }

    pub fn remote(&self, reason: impl AsRef<str>) -> ConnectError {
        ConnectError::Remote { who: self.name.into(), reason: redact(reason.as_ref()) }
    }

    pub fn strange(&self) -> ConnectError {
        self.remote("the answer could not be understood. The service may have changed.")
    }

    /// A cheap request that proves the key works.
    pub fn look(&self, request: Request) -> Result<Value> {
        net::expect_json(self.name, request.idle(Duration::from_secs(20)), &|| true)
    }

    /// The model of the job, else the one the user set for this kind of work (`text_to_video_model` and so on), else the usual one.
    pub fn model(&self, job: &Job, task: Task, usual: &str) -> String {
        let name = format!("{}_model", id_of(task));
        let chosen = Some(job.model.trim().to_owned()).filter(|m| !m.is_empty());
        chosen.or_else(|| self.store.setting(self.id, &name)).unwrap_or_else(|| usual.to_owned())
    }
}

impl Desk {
    /// Whether this service can do the job with these files. Sends nothing and gives the task and the model.
    pub fn fits(&self, job: &Job, usual: &dyn Fn(Task) -> Option<&'static str>) -> Result<(Task, String)> {
        let task = job.task.ok_or_else(|| ConnectError::Invalid("Choose what to make first.".into()))?;
        let own = usual(task).ok_or_else(|| ConnectError::Invalid(format!("{} does not offer this kind of job.", self.name)))?;
        for file in &job.inputs {
            if !file.is_file() {
                return Err(ConnectError::Invalid(format!("The file {} is missing.", file.display())));
            }
        }
        let model = self.model(job, task, own);
        let takes = (self.takes)(task, &model);
        let given = Given::of(job);
        if takes.fits(&given) {
            return match takes.kinds().into_iter().zip(given.counts()).find(|((_, (least, _)), n)| n < least) {
                Some(((kind, _), _)) => Err(missing(kind)),
                None => Ok((task, model)),
            };
        }
        let with = if model.is_empty() || model == "workflow" { String::new() } else { format!(" with {model}") };
        let has = match given.other.first() {
            Some(file) => format!("{} is not a picture, a video or a sound file", file.file_name().unwrap_or_default().to_string_lossy()),
            None => format!("This job has {}", given.words()),
        };
        let other = kin(task).iter().copied().filter(|t| *t != task).find(|t| {
            usual(*t).is_some_and(|own| {
                let takes = (self.takes)(*t, &self.model(job, *t, own));
                takes.fits(&given) && takes.kinds().into_iter().zip(given.counts()).all(|((_, (least, _)), n)| n >= least)
            })
        });
        let hint = other.map(|t| format!(" The task {} takes them.", id_of(t))).unwrap_or_default();
        Err(ConnectError::Invalid(format!("{} takes {} for {}{with}. {has}. Nothing was sent.{hint}", self.name, takes.words(), called(task))))
    }
}

fn missing(kind: &str) -> ConnectError {
    let what = match kind {
        "image" => "a picture (PNG, JPEG or WebP)",
        "video" => "a video (MP4, MOV or WebM)",
        _ => "a sound file (MP3, WAV or M4A)",
    };
    ConnectError::Invalid(format!("Add {what} first."))
}

/// What one look at a running job found.
pub(crate) enum Look {
    /// How far it is, if known, and what it does.
    Waiting(Option<f64>, String),
    Done(Value),
    Failed(String),
}

/// One job on its way.
pub(crate) struct Run<'a> {
    pub desk: &'a Desk,
    pub job: &'a Job,
    pub task: Task,
    pub model: String,
    dir: &'a Path,
    progress: &'a dyn Fn(f64, &str) -> bool,
    now: RefCell<(f64, String)>,
    /// The last answer while waiting, for services that end with the file itself.
    pub last: RefCell<Reply>,
}

impl<'a> Run<'a> {
    /// Checks the job. `usual` gives the usual model for a task, or None for a task the service does not have.
    pub fn new(
        desk: &'a Desk,
        job: &'a Job,
        dir: &'a Path,
        progress: &'a dyn Fn(f64, &str) -> bool,
        usual: &dyn Fn(Task) -> Option<&'static str>,
    ) -> Result<Run<'a>> {
        let (task, model) = desk.fits(job, usual)?;
        if !dir.is_dir() {
            std::fs::create_dir_all(dir).map_err(|e| net::unwritable(dir, &e))?;
        }
        Ok(Run { desk, job, task, model, dir, progress, now: RefCell::new((0.0, "Sending".into())), last: Default::default() })
    }

    pub fn go(&self) -> bool {
        let now = self.now.borrow().clone();
        (self.progress)(now.0, &now.1)
    }

    pub fn say(&self, fraction: f64, text: &str) -> Result<()> {
        let fraction = fraction.clamp(self.now.borrow().0, 1.0);
        *self.now.borrow_mut() = (fraction, text.to_owned());
        if self.go() { Ok(()) } else { Err(ConnectError::Cancelled) }
    }

    pub fn prompt(&self) -> Result<&str> {
        let prompt = self.job.prompt.trim();
        if prompt.is_empty() { Err(ConnectError::Invalid("Write what should be made first.".into())) } else { Ok(prompt) }
    }

    /// The inputs of one kind, such as "image".
    pub fn inputs(&self, kind: &str) -> Vec<&'a Path> {
        self.job.inputs.iter().map(PathBuf::as_path).filter(|p| mime_of(p).starts_with(kind)).collect()
    }

    pub fn input(&self, kind: &str) -> Result<&'a Path> {
        self.inputs(kind).first().copied().ok_or_else(|| missing(kind))
    }

    /// The length in seconds, checked against what the model can do.
    pub fn seconds(&self, usual: f64, shortest: f64, longest: f64) -> Result<f64> {
        let wanted = self.job.seconds.unwrap_or(usual);
        if !wanted.is_finite() || wanted < shortest || wanted > longest {
            return Err(ConnectError::Invalid(format!("{} makes {shortest} to {longest} seconds in one go. Choose a length in between.", self.model)));
        }
        Ok(wanted)
    }

    /// Like `seconds`, for models that know only a few lengths. The next longer one is taken, so nothing is missing.
    pub fn step_of(&self, usual: u32, steps: &[u32]) -> Result<u32> {
        let longest = steps.iter().copied().max().unwrap_or(usual);
        let wanted = self.job.seconds.unwrap_or(f64::from(usual));
        let fits = steps.iter().copied().filter(|s| f64::from(*s) >= wanted - 0.001).min();
        fits.ok_or_else(|| ConnectError::Invalid(format!("{} makes up to {longest} seconds in one go. Choose a shorter length.", self.model)))
    }

    /// Width divided by height, 16:9 when the job does not say.
    pub fn shape(&self) -> f64 {
        match (self.job.width, self.job.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => f64::from(w) / f64::from(h),
            _ => 16.0 / 9.0,
        }
    }

    /// The entry of a list such as "16:9" or "1280:720" that is closest in shape, and among equals in size.
    pub fn ratio<'r>(&self, all: &[&'r str]) -> &'r str {
        let shape = self.shape().ln();
        let size = self.job.width.zip(self.job.height).map_or(1280.0 * 720.0, |(w, h)| f64::from(w) * f64::from(h));
        let parts = |r: &str| r.split_once([':', 'x']).and_then(|(w, h)| Some((w.parse::<f64>().ok()?, h.parse::<f64>().ok()?))).unwrap_or((1.0, 1.0));
        let far = |r: &str| {
            let (w, h) = parts(r);
            ((w / h).ln() - shape).abs() * 1000.0 + ((w * h).ln() - size.ln()).abs()
        };
        all.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or("16:9")
    }

    /// The smallest resolution that is not smaller than the job asks for. `all` holds names and their short edge, in rising order.
    pub fn resolution<'r>(&self, usual: &'r str, all: &[(&'r str, u32)]) -> &'r str {
        let Some(short) = self.job.width.zip(self.job.height).map(|(w, h)| w.min(h)) else { return usual };
        all.iter().find(|(_, s)| *s >= short).or(all.last()).map_or(usual, |(name, _)| name)
    }

    /// The body with the extra settings of the job on top.
    pub fn with_extra(&self, mut body: Value) -> Value {
        merge(&mut body, &self.job.extra);
        body
    }

    /// Starts the job. While this runs, a cancel waits, so that a job that started can be stopped by its number.
    pub fn create(&self, request: Request) -> Result<Value> {
        self.say(0.02, "Sending")?;
        let keep = || {
            self.go();
            true
        };
        let reply = net::create(self.desk.name, request.idle(Duration::from_secs(120)), &keep)?;
        self.accepted(&reply)?.json().ok_or_else(|| self.desk.strange())
    }

    /// For services that answer with the finished work. A cancel closes the connection.
    pub fn direct(&self, request: Request) -> Result<Reply> {
        self.say(0.05, "Working")?;
        let reply = net::create(self.desk.name, request.idle(SLOW_ANSWER), &|| self.go())?;
        self.accepted(&reply).cloned()
    }

    fn accepted<'r>(&self, reply: &'r Reply) -> Result<&'r Reply> {
        if reply.head.is_ok() { Ok(reply) } else { Err(net::refused(self.desk.name, reply)) }
    }

    /// Looks at the job until it is done. Looking is repeated through short outages, since it costs nothing.
    /// On cancel, `cancel` is sent once.
    pub fn wait(&self, id: &str, look: &dyn Fn() -> Request, read: &dyn Fn(&Value) -> Look, cancel: Option<&dyn Fn() -> Request>) -> Result<Value> {
        let pace = self.desk.pace;
        let started = Instant::now();
        let mut pause = pace.first;
        let mut lost = 0;
        let stop = || {
            if let Some(cancel) = cancel {
                let _ = net::fetch(self.desk.name, cancel().idle(Duration::from_secs(10)), &|| true);
            }
            ConnectError::Cancelled
        };
        self.say(0.05, "Waiting for the service").map_err(|_| stop())?;
        loop {
            let next = Instant::now() + pause;
            while Instant::now() < next {
                std::thread::sleep(net::TICK.min(next.saturating_duration_since(Instant::now())));
                if !self.go() {
                    return Err(stop());
                }
            }
            pause = pause.mul_f64(1.2).min(pace.longest).max(pace.first);
            if started.elapsed() > pace.limit {
                return Err(self.desk.remote(format!(
                    "it is not done after {} minutes. Look at your account there. The number of the job is {id}.",
                    pace.limit.as_secs() / 60
                )));
            }
            let reply = match net::fetch(self.desk.name, look(), &|| self.go()) {
                Err(ConnectError::Cancelled) => return Err(stop()),
                other => other,
            };
            let failed = match reply {
                Ok(reply) if reply.head.is_ok() => match self.read_with(reply, read)? {
                    Look::Done(value) => return Ok(value),
                    Look::Failed(why) => {
                        return Err(self.desk.remote(if why.is_empty() { "the job failed without a reason.".into() } else { net::shorten(&why, 500) }));
                    }
                    Look::Waiting(part, text) => {
                        lost = 0;
                        // Without a number the bar creeps on, but never to the end.
                        let part = part.unwrap_or_else(|| 1.0 - 60.0 / (60.0 + started.elapsed().as_secs_f64()));
                        self.say(0.05 + part.clamp(0.0, 1.0) * 0.85, &text).map_err(|_| stop())?;
                        continue;
                    }
                },
                Ok(reply) if !matches!(reply.head.status, 408 | 429 | 500..) => return Err(net::refused(self.desk.name, &reply)),
                Ok(reply) => {
                    if let Some(s) = reply.head.header("retry-after").and_then(|v| v.trim().parse::<u64>().ok()) {
                        pause = pause.max(Duration::from_secs(s.min(120)));
                    }
                    net::refused(self.desk.name, &reply)
                }
                Err(e) => e,
            };
            lost += 1;
            if lost > 8 {
                let text = failed.to_string();
                return Err(self.desk.remote(format!("the job was sent, but looking at it fails. Its number is {id}. {text}")));
            }
        }
    }

    fn read_with(&self, reply: Reply, read: &dyn Fn(&Value) -> Look) -> Result<Look> {
        let is_media = ["audio/", "video/", "image/"].iter().any(|k| reply.head.content_type().starts_with(k));
        let value = match reply.json() {
            Some(value) => value,
            None if reply.head.status == 202 => return Ok(Look::Waiting(None, "Making it".into())),
            None if is_media => Value::Null,
            None => return Err(self.desk.strange()),
        };
        *self.last.borrow_mut() = reply;
        Ok(if is_media { Look::Done(value) } else { read(&value) })
    }

    /// Downloads a result and gives it a name that says what it is.
    pub fn save_url(&self, url: &str, auth: &[(String, String)], id: &str) -> Result<Output> {
        self.say(0.92, "Downloading")?;
        let secure = url.starts_with("https://") || (url.starts_with("http://") && net::is_local(&net::host_of(url)));
        if !secure {
            return Err(self.desk.remote("the result is at an address that is not secure."));
        }
        let partial = self.dir.join(format!("vouy-{}.download", net::random_hex(6)));
        let mime = net::download(self.desk.name, url, auth, &partial, &|part| {
            let part = 0.92 + 0.07 * part.unwrap_or(0.0);
            self.now.borrow_mut().0 = part;
            self.go()
        })?;
        let mut head = [0; 64];
        let read = std::fs::File::open(&partial).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
        self.keep(&partial, sniff(&head[..read]).unwrap_or(&mime), id)
    }

    pub fn save_bytes(&self, bytes: &[u8], mime: &str, id: &str) -> Result<Output> {
        if bytes.is_empty() {
            return Err(self.desk.remote("the result is empty."));
        }
        let partial = self.dir.join(format!("vouy-{}.download", net::random_hex(6)));
        std::fs::write(&partial, bytes).map_err(|e| net::unwritable(&partial, &e))?;
        self.keep(&partial, sniff(bytes).unwrap_or(mime), id)
    }

    pub fn save_base64(&self, text: &str, mime: &str, id: &str) -> Result<Output> {
        let text = text.split_once("base64,").map_or(text, |(_, data)| data);
        self.save_bytes(&BASE64_STANDARD.decode(text.trim()).map_err(|_| self.desk.strange())?, mime, id)
    }

    fn keep(&self, partial: &Path, mime: &str, id: &str) -> Result<Output> {
        let Some(ending) = net::extension_of(mime).filter(|e| *e != "txt" || self.task == Task::Chat) else {
            let _ = std::fs::remove_file(partial);
            return Err(self.desk.remote(format!("the result is not a media file ({}).", if mime.is_empty() { "unknown kind" } else { mime })));
        };
        let words: String = self.job.prompt.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).take(60).collect();
        let words = words.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
        let name = if words.is_empty() { self.desk.name.to_owned() } else { format!("{} {words}", self.desk.name) };
        for n in 1..10_000 {
            let file = self.dir.join(if n == 1 { format!("{name}.{ending}") } else { format!("{name} {n}.{ending}") });
            // Makes the name its own, so that two jobs at once never write over each other.
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&file) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(net::unwritable(&file, &e)),
            }
            std::fs::rename(partial, &file).map_err(|e| net::unwritable(&file, &e))?;
            return Ok(Output {
                file,
                mime: mime.split(';').next().unwrap_or(mime).trim().to_owned(),
                provider: self.desk.id.into(),
                model: self.model.clone(),
                prompt: self.job.prompt.clone(),
                remote_id: id.into(),
            });
        }
        Err(ConnectError::Invalid(format!("There are too many files called {name}.")))
    }

    /// The end of a run. `cost` is what the service says it charged.
    pub fn done(&self, outputs: Vec<Output>, cost: Option<String>) -> Result<Vec<Output>> {
        if outputs.is_empty() {
            return Err(self.desk.remote("the job ended without a result."));
        }
        let _ = self.say(1.0, &cost.map_or("Finished".to_owned(), |c| format!("Finished. {} charged {c}.", self.desk.name)));
        Ok(outputs)
    }
}

pub(crate) fn base64_of(path: &Path) -> Result<String> {
    std::fs::read(path).map(|b| BASE64_STANDARD.encode(b)).map_err(|e| unreadable(path, &e))
}

pub(crate) fn size_of(path: &Path) -> Result<u64> {
    std::fs::metadata(path).map(|m| m.len()).map_err(|e| unreadable(path, &e))
}

fn unreadable(path: &Path, error: &std::io::Error) -> ConnectError {
    ConnectError::Invalid(format!("Could not read {}: {error}.", path.display()))
}

/// Puts one JSON object over another. Null removes a field.
pub(crate) fn merge(body: &mut Value, extra: &Value) {
    let Value::Object(extra) = extra else { return };
    if !body.is_object() {
        *body = json!({});
    }
    let Some(body) = body.as_object_mut() else { return };
    for (key, value) in extra {
        match (body.get_mut(key), value) {
            (_, Value::Null) => {
                body.remove(key);
            }
            (Some(old @ Value::Object(_)), Value::Object(_)) => merge(old, value),
            _ => {
                body.insert(key.clone(), value.clone());
            }
        }
    }
}

/// The extra settings as fields of a multipart form.
pub(crate) fn extra_fields(mut form: Form, extra: &Value) -> Form {
    for (key, value) in extra.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
        form = match value {
            Value::String(s) => form.text(key, s),
            other => form.text(key, &other.to_string()),
        };
    }
    form
}

/// Every address of a media file inside a result whose shape differs from model to model.
pub(crate) fn addresses(value: &Value) -> Vec<String> {
    fn walk(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::String(s) if (s.starts_with("https://") || s.starts_with("http://")) && !s.contains(char::is_whitespace) => {
                if !found.contains(s) {
                    found.push(s.clone());
                }
            }
            Value::Array(list) => list.iter().for_each(|v| walk(v, found)),
            Value::Object(map) => match map.get("url") {
                Some(url) => walk(url, found),
                None => map.values().for_each(|v| walk(v, found)),
            },
            _ => {}
        }
    }
    let mut found = vec![];
    walk(value, &mut found);
    found
}

/// The format by the first bytes, since services often give a wrong or empty type.
pub(crate) fn sniff(head: &[u8]) -> Option<&'static str> {
    let at = |n: usize, mark: &[u8]| head.get(n..n + mark.len()) == Some(mark);
    Some(match head {
        _ if at(0, b"\x89PNG") => "image/png",
        _ if at(0, b"\xff\xd8\xff") => "image/jpeg",
        _ if at(0, b"GIF8") => "image/gif",
        _ if at(0, b"RIFF") && at(8, b"WEBP") => "image/webp",
        _ if at(0, b"RIFF") && at(8, b"WAVE") => "audio/wav",
        _ if at(4, b"ftypqt") => "video/quicktime",
        _ if at(4, b"ftypM4A") => "audio/mp4",
        _ if at(4, b"ftypavif") => "image/avif",
        _ if at(4, b"ftyp") => "video/mp4",
        _ if at(0, b"\x1a\x45\xdf\xa3") => "video/webm",
        _ if at(0, b"ID3") => "audio/mpeg",
        _ if at(0, b"fLaC") => "audio/flac",
        _ if at(0, b"OggS") => "audio/ogg",
        _ if at(0, b"PK\x03\x04") => "application/zip",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_goes_over_the_body() {
        let mut body = json!({"a": 1, "b": {"c": 1, "d": 2}, "e": 3});
        merge(&mut body, &json!({"a": 2, "b": {"d": 3, "x": []}, "e": null}));
        assert_eq!(body, json!({"a": 2, "b": {"c": 1, "d": 3, "x": []}}));
        merge(&mut body, &Value::Null);
        assert_eq!(body["a"], 2);
    }

    #[test]
    fn finds_addresses_in_any_shape() {
        for (value, count) in [
            (json!("https://a/x.mp4"), 1),
            (json!(["https://a/1.png", "https://a/2.png", "https://a/1.png"]), 2),
            (json!({"video": {"url": "https://a/x.mp4", "content_type": "video/mp4"}, "seed": 1}), 1),
            (json!({"images": [{"url": "https://a/1.png"}], "prompt": "see https://b for more"}), 1),
            (json!({"text": "hello"}), 0),
        ] {
            assert_eq!(addresses(&value).len(), count, "{value}");
        }
    }

    #[test]
    fn knows_formats() {
        assert_eq!(sniff(b"\x00\x00\x00\x18ftypisom"), Some("video/mp4"));
        assert_eq!(sniff(b"RIFF1234WAVEfmt "), Some("audio/wav"));
        assert_eq!(sniff(b"<html>"), None);
    }
}
