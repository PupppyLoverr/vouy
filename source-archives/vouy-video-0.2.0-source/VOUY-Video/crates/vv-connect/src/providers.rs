//! Services that make video, pictures, speech, music or text. Each one is an adapter behind one trait.

mod chat;
mod desk;
mod elevenlabs;
mod fal;
mod fish;
mod google;
mod hearing;
mod higgsfield;
mod kling;
mod likeness;
mod local;
mod luma;
mod openai;
mod replicate;
mod runway;
mod stability;
#[cfg(test)]
mod tests;

pub use hearing::{Heard, HeardWord, Hears};
pub use likeness::{Copied, Copies, Of, VoiceKind, look_through, speaks_of};

use crate::Result;
use crate::credentials::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Task {
    TextToVideo,
    ImageToVideo,
    VideoToVideo,
    TextToImage,
    ImageToImage,
    TextToSpeech,
    SoundEffect,
    Music,
    LipSync,
    Upscale,
    RemoveBackground,
    /// Text in, text out. Used by the assistant.
    Chat,
}

impl Task {
    pub const ALL: [Task; 12] = [
        Task::TextToVideo,
        Task::ImageToVideo,
        Task::VideoToVideo,
        Task::TextToImage,
        Task::ImageToImage,
        Task::TextToSpeech,
        Task::SoundEffect,
        Task::Music,
        Task::LipSync,
        Task::Upscale,
        Task::RemoveBackground,
        Task::Chat,
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    pub about: String,
    pub tasks: Vec<Task>,
    pub models: Vec<String>,
    /// Where the user gets a key.
    pub key_url: String,
    /// Name in the credential store.
    pub credential: String,
    /// What the provider itself charges, in one sentence.
    pub pricing: String,
    /// Runs on this machine, such as a local server.
    pub local: bool,
    /// Checked against the real service, or only against its documentation and a mock.
    pub tested_live: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub task: Option<Task>,
    pub model: String,
    pub prompt: String,
    /// Local files to send.
    pub inputs: Vec<PathBuf>,
    pub seconds: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub seed: Option<u64>,
    pub voice: String,
    /// Extra settings passed on as they are.
    pub extra: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Output {
    pub file: PathBuf,
    pub mime: String,
    pub provider: String,
    pub model: String,
    pub prompt: String,
    /// The provider's id for the job.
    pub remote_id: String,
}

pub trait Provider: Send + Sync {
    fn info(&self) -> ProviderInfo;
    /// Makes one cheap real request that needs the key. Never reports success without it.
    fn check(&self) -> Result<String>;
    /// Whether the service can do a job with the files it has. Sends nothing, so it can be asked before the person is asked to pay.
    /// `run` looks at the same things first.
    fn fits(&self, job: &Job) -> Result<()> {
        let _ = job;
        Ok(())
    }
    /// What a job will cost, or None when the service does not say.
    fn estimate(&self, job: &Job) -> Option<String> {
        let _ = job;
        None
    }
    /// Whose voice or face a job would use. Sends nothing of the job. A service whose voices belong to an account is asked for the
    /// list of them.
    fn copies(&self, job: &Job) -> Result<Copies>;
    /// Like `run`, with what the person allowed. An adapter from `all` refuses the job when anything in `copies` is not among it.
    fn run_allowed(&self, job: &Job, allowed: &[Copied], dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>> {
        let _ = allowed;
        self.run(job, dir, progress)
    }
    /// Sends the job, waits and downloads into `dir`. A create call is never repeated after a timeout.
    fn run(&self, job: &Job, dir: &Path, progress: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Output>>;
    /// Whether the service writes down speech.
    fn hears(&self) -> Option<Hears> {
        None
    }
    /// Sends a recording and gives back its words. An empty `language` lets the service find it. Never repeated after a timeout.
    fn hear(&self, sound: &Path, language: &str, progress: &dyn Fn(f64, &str) -> bool) -> Result<Heard> {
        let _ = (sound, language, progress);
        Err(crate::ConnectError::Invalid(format!("{} does not write down speech.", self.info().name)))
    }
}

/// Every built-in adapter, connected or not.
///
/// The address and the usual model of each can be changed with `Store::set_setting(id, name, value)`, where the name is `base_url` or
/// a task with `_model` behind it, such as `text_to_video_model`. ComfyUI also has `workflow`, the path of a saved workflow.
pub fn all(credentials: Arc<Store>) -> Vec<Arc<dyn Provider>> {
    let c = || credentials.clone();
    let mut all: Vec<Arc<dyn Provider>> = vec![
        Arc::new(runway::Runway::new(c())),
        Arc::new(luma::Luma::new(c())),
        Arc::new(google::Google::new(c())),
        Arc::new(openai::OpenAi::new(c())),
        Arc::new(elevenlabs::ElevenLabs::new(c())),
        Arc::new(fish::Fish::new(c())),
        Arc::new(fal::Fal::new(c())),
        Arc::new(replicate::Replicate::new(c())),
        Arc::new(stability::Stability::new(c())),
        Arc::new(higgsfield::Higgsfield::new(c())),
        Arc::new(kling::Kling::new(c())),
        Arc::new(local::Comfy::new(c())),
        Arc::new(local::WebUi::new(c())),
    ];
    all.extend(chat::services(&credentials));
    all.into_iter().map(|p| Arc::new(likeness::Guarded(p)) as Arc<dyn Provider>).collect()
}

/// One turn of a chat with tools.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatTool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChatEvent {
    /// More words. Put together, they are what the conversation returns. While nothing arrives, an empty text comes a few times
    /// a second, only to ask whether to go on.
    Text(String),
    /// Id, tool name, arguments.
    ToolCall(String, String, Value),
    Done,
}

/// Language models for the assistant: Anthropic, any OpenAI-compatible server (also local ones), and Vouy over ACP.
pub trait ChatModel: Send + Sync {
    fn name(&self) -> String;
    /// Runs a conversation until the model stops calling tools. `messages` holds "user" or "assistant" and a text, and ends with the
    /// user. `call` runs a tool and returns its text, and true when it failed. When `on` returns false, the conversation is cancelled.
    fn converse(
        &self,
        system: &str,
        messages: &[(String, String)],
        tools: &[ChatTool],
        call: &dyn Fn(&str, &Value) -> (String, bool),
        on: &dyn Fn(ChatEvent) -> bool,
    ) -> Result<String>;
}

/// Chat models that have a key or answer on this machine. Asks Ollama and LM Studio on this computer, so it can take up to about a
/// second and does not belong on the thread of the window. The model of a service is its setting `chat_model`.
pub fn chat_models(credentials: Arc<Store>) -> Vec<Arc<dyn ChatModel>> {
    chat::found(credentials)
}

/// Names of the models that a chat service has now, for a list to choose from. `service` is the id of the provider.
pub fn chat_model_names(credentials: Arc<Store>, service: &str) -> Result<Vec<String>> {
    chat::choices(credentials, service)
}
