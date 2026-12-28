//! A Model Context Protocol server over standard input and output and Streamable HTTP. It serves the 2026-07-28 revision and the
//! older revisions that start with `initialize`. It knows nothing about video: a [`Host`] supplies the tools.

mod ask;
mod core;
mod http;
mod hub;
mod legacy;
mod pool;
mod rpc;
mod schema;
mod state;
mod stdio;
mod tasks;
mod wire;

pub use ask::{Answer, InputRequest, Link, Pause};
pub use hub::Notifier;
pub use schema::{check_tools, validate};
pub use stdio::serve_streams;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub name: String,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    pub annotations: Annotations,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Annotations {
    pub read_only_hint: bool,
    pub destructive_hint: bool,
    pub idempotent_hint: bool,
    pub open_world_hint: bool,
}

/// Only what differs from what the protocol takes for granted is written: a tool list is read by every agent, each time.
/// The protocol's defaults are: not read only, destructive, not idempotent, open world. For a tool that only reads, the
/// destructive and idempotent hints mean nothing.
impl Serialize for Annotations {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = to.serialize_map(None)?;
        if self.read_only_hint {
            m.serialize_entry("readOnlyHint", &true)?;
        } else {
            if !self.destructive_hint {
                m.serialize_entry("destructiveHint", &false)?;
            }
            if self.idempotent_hint {
                m.serialize_entry("idempotentHint", &true)?;
            }
        }
        if !self.open_world_hint {
            m.serialize_entry("openWorldHint", &false)?;
        }
        m.end()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text(String),
    /// Raw bytes and MIME type.
    Image(Vec<u8>, String),
    Audio(Vec<u8>, String),
    ResourceLink {
        uri: String,
        name: String,
        mime: String,
    },
    /// A resource with its content inside the message.
    Embedded {
        uri: String,
        mime: String,
        body: ResourceBody,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolResult {
    pub content: Vec<Content>,
    pub structured: Option<Value>,
    pub is_error: bool,
    /// What the server tells the model beside the answer. It goes out after the content, and is no part of what was asked for.
    pub news: Vec<String>,
}

impl ToolResult {
    pub fn text(text: impl Into<String>) -> Self {
        ToolResult { content: vec![Content::Text(text.into())], structured: None, ..Default::default() }
    }

    /// Say what was wrong and what to do next. The model reads it.
    pub fn error(text: impl Into<String>) -> Self {
        ToolResult { is_error: true, ..ToolResult::text(text) }
    }

    /// The JSON goes out once, as text. A tool with an output schema gets it as structured content as well.
    pub fn structured(value: Value) -> Self {
        ToolResult { content: vec![], structured: Some(value), ..Default::default() }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resource {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceTemplate {
    pub uri_template: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ResourceBody {
    Text(String),
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug, Serialize)]
pub struct Prompt {
    pub name: String,
    pub title: String,
    pub description: String,
    pub arguments: Vec<PromptArgument>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PromptArgument {
    pub name: String,
    pub description: String,
    pub required: bool,
}

/// Handed to a running call for progress, cancellation and questions to the user.
#[derive(Clone)]
pub struct CallContext {
    pub cancelled: Arc<AtomicBool>,
    pub progress: Arc<dyn Fn(f64, Option<f64>, &str) + Send + Sync>,
    /// Name and version the client gave.
    pub client: Option<(String, String)>,
    /// What the transport proved about the caller: the answer of [`HttpOptions::keys`] to its bearer token. None when it
    /// proved nothing, as over standard input and output.
    pub key: Option<String>,
    /// The connection behind [`CallContext::ask`] and the other methods. Take it from [`CallContext::detached`] in tests.
    pub link: Link,
}

impl CallContext {
    /// A context without a client: progress goes nowhere and questions come back as [`Answer::Unavailable`].
    pub fn detached() -> Self {
        CallContext { cancelled: Arc::default(), progress: Arc::new(|_, _, _| {}), client: None, key: None, link: Link::default() }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// True when the call was cancelled, or its client hung up and did not come back. Then nobody waits for the result, and no
    /// person should be asked to allow something for it.
    pub fn client_gone(&self) -> bool {
        self.is_cancelled() || self.link.abandoned()
    }

    /// Asks the user. On `Err`, return the pause at once with `pause.into()`: the client gets the question and the call runs again
    /// from the start with the answer, so ask before you change anything. After [`CallContext::long_running`], and with older
    /// clients, this waits for the answer instead.
    pub fn ask(&self, question: &InputRequest) -> Result<Answer, Pause> {
        self.ask_all(std::slice::from_ref(question)).map(|mut answers| answers.pop().unwrap_or(Answer::Unavailable))
    }

    /// Asks several questions at once. The answers have the same order.
    pub fn ask_all(&self, questions: &[InputRequest]) -> Result<Vec<Answer>, Pause> {
        self.link.ask(questions)
    }

    /// Call this when the work is about to take long and all questions are asked. A client that understands tasks gets a task and
    /// can go on, and progress becomes its status text. For other clients nothing changes. True when it became a task.
    pub fn long_running(&self, message: &str) -> bool {
        self.link.long_running(message)
    }

    /// Refuses the call with a protocol error when the client lacks a capability, for example `{"sampling": {}}`. Prefer an
    /// ordinary error result that names another way.
    pub fn require(&self, capabilities: Value) -> Result<(), Pause> {
        self.link.require(capabilities)
    }

    /// Whether the client declared these capabilities, for example `{"elicitation": {"form": {}}}`.
    pub fn client_supports(&self, capabilities: &Value) -> bool {
        self.link.supports(capabilities)
    }

    /// Sends a log message to a client that asked for them. Needs [`Features::logging`].
    pub fn log(&self, level: &str, data: Value) {
        self.link.log(level, data);
    }
}

/// The parts of the protocol that a [`Host`] offers. A method of a part that is off does not exist for clients.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Features {
    pub tools: bool,
    pub resources: bool,
    pub prompts: bool,
    pub completions: bool,
    /// Deprecated in the protocol, so off unless wanted.
    pub logging: bool,
}

impl Default for Features {
    fn default() -> Self {
        Features { tools: true, resources: true, prompts: true, completions: true, logging: false }
    }
}

/// Supplies tools, resources and prompts. Calls may arrive on several threads.
pub trait Host: Send + Sync + 'static {
    /// Name, title and version of the server.
    fn name(&self) -> (String, String, String);
    fn instructions(&self) -> String;
    /// Report a change with [`Notifier::tools_changed`]. Without it, calls may use the old definitions for a second.
    fn tools(&self) -> Vec<Tool>;
    /// The tools that one caller gets to see in `tools/list`. Every tool of [`Host::tools`] can still be called by name.
    fn tools_for(&self, client: Option<&(String, String)>, key: Option<&str>) -> Vec<Tool> {
        let _ = (client, key);
        self.tools()
    }
    /// Problems with the arguments or the edit come back as a result with `is_error`, so the model can fix them. The arguments
    /// already fit the tool's input schema.
    fn call(&self, name: &str, arguments: Value, cx: &CallContext) -> ToolResult;
    fn resources(&self) -> Vec<Resource>;
    fn resource_templates(&self) -> Vec<ResourceTemplate>;
    fn read(&self, uri: &str) -> Option<(String, ResourceBody)>;
    /// Like [`Host::read`], with the name and version of the client, for hosts that do not show everything to everyone.
    fn read_as(&self, client: Option<&(String, String)>, uri: &str) -> Option<(String, ResourceBody)> {
        let _ = client;
        self.read(uri)
    }
    /// Like [`Host::read_as`], with what the transport proved about the caller.
    fn read_for(&self, client: Option<&(String, String)>, key: Option<&str>, uri: &str) -> Option<(String, ResourceBody)> {
        let _ = key;
        self.read_as(client, uri)
    }
    fn prompts(&self) -> Vec<Prompt>;
    /// Messages as role and text.
    fn prompt(&self, name: &str, arguments: &Value) -> Result<Vec<(String, String)>, String>;
    /// Suggestions for a prompt argument or resource template variable.
    fn complete(&self, reference: &str, argument: &str, prefix: &str) -> Vec<String> {
        let _ = (reference, argument, prefix);
        vec![]
    }

    /// Like [`Host::prompt`], for prompts that hold images or resources or that ask the user something.
    fn prompt_content(&self, name: &str, arguments: &Value, cx: &CallContext) -> Result<Vec<(String, Content)>, String> {
        let _ = cx;
        Ok(self.prompt(name, arguments)?.into_iter().map(|(role, text)| (role, Content::Text(text))).collect())
    }

    /// Like [`Host::complete`], with the values already chosen for the other arguments.
    fn complete_in(&self, reference: &str, argument: &str, prefix: &str, chosen: &Value) -> Vec<String> {
        let _ = chosen;
        self.complete(reference, argument, prefix)
    }

    fn features(&self) -> Features {
        Features::default()
    }

    /// A client is here from now on: it opened a session or sent its first request. `client` and `key` are what its calls carry too.
    /// Two connections may give the same ones, so count: every `arrived` is followed by exactly one [`Host::left`].
    fn arrived(&self, client: Option<&(String, String)>, key: Option<&str>) {
        let _ = (client, key);
    }

    /// A client that came is gone: its input ended, it closed its session, nothing was heard of it for a while, or the server stops.
    fn left(&self, client: Option<&(String, String)>, key: Option<&str>) {
        let _ = (client, key);
    }

    /// Called once when a server starts. Keep the notifier to report changes; it does nothing after the server has stopped.
    fn attach(&self, notifier: Notifier) {
        let _ = notifier;
    }
}

/// Takes standard output for the protocol, for a program that writes it itself. From here to its end, anything else in this
/// process that prints to standard output lands on standard error.
pub fn take_stdout() -> std::io::Result<std::fs::File> {
    stdio::take()
}

/// Serves until standard input closes. Logs go to standard error. While it runs, anything else in this process that prints to
/// standard output lands on standard error, so it cannot break the protocol.
pub fn serve_stdio(host: Arc<dyn Host>) -> std::io::Result<()> {
    stdio::serve(host)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct HttpOptions {
    /// "127.0.0.1:0" picks a free port.
    pub address: String,
    pub path: String,
    /// Required as a bearer token when set. Always set outside this machine.
    pub token: Option<String>,
    /// Origins allowed besides localhost, against DNS rebinding.
    pub allowed_origins: Vec<String>,
    /// Tells callers apart by their bearer token. When set, every request needs a token that it knows.
    #[serde(skip)]
    pub keys: Option<Keys>,
}

impl Default for HttpOptions {
    fn default() -> Self {
        HttpOptions { address: "127.0.0.1:0".into(), path: "/mcp".into(), token: None, allowed_origins: vec![], keys: None }
    }
}

/// Answers a bearer token with a name for its holder, or None for a token that it does not know. The name reaches the host
/// as [`CallContext::key`]. Compare secrets in constant time.
#[derive(Clone)]
pub struct Keys(pub Arc<dyn Fn(&str) -> Option<String> + Send + Sync>);

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys")
    }
}

/// Limits of the HTTP server. The defaults suit one person's machine.
#[derive(Clone, Debug)]
pub struct HttpLimits {
    pub max_body: usize,
    pub max_connections: usize,
    pub max_sessions: usize,
    /// Time to receive the head of a request, and then again its body.
    pub read_timeout: Duration,
    /// Time a client may take to accept a piece of the answer.
    pub write_timeout: Duration,
    /// Time an unused connection stays open.
    pub idle_timeout: Duration,
    /// Time after which an unused session of an older client is forgotten.
    pub session_timeout: Duration,
    /// Time after which a client that is silent counts as gone. It can still come back. One that listened for changes and stopped
    /// counts as gone sooner.
    pub quiet_timeout: Duration,
    /// Interval of the comments that keep a quiet stream open.
    pub keep_alive: Duration,
}

impl Default for HttpLimits {
    fn default() -> Self {
        HttpLimits {
            max_body: 32 << 20,
            max_connections: 128,
            max_sessions: 256,
            read_timeout: Duration::from_secs(20),
            write_timeout: Duration::from_secs(30),
            idle_timeout: Duration::from_secs(60),
            session_timeout: Duration::from_secs(3600),
            quiet_timeout: Duration::from_secs(600),
            keep_alive: Duration::from_secs(15),
        }
    }
}

/// A running HTTP server. Stops when dropped.
pub struct HttpServer {
    pub address: std::net::SocketAddr,
    inner: http::Running,
}

/// Starts a server. An address outside this machine needs a token.
pub fn serve_http(host: Arc<dyn Host>, options: HttpOptions) -> std::io::Result<HttpServer> {
    serve_http_with(host, options, HttpLimits::default())
}

/// [`serve_http`] with other limits.
pub fn serve_http_with(host: Arc<dyn Host>, options: HttpOptions, limits: HttpLimits) -> std::io::Result<HttpServer> {
    let inner = http::start(host, options, limits)?;
    Ok(HttpServer { address: inner.address(), inner })
}

/// Tells connected clients that something changed.
impl HttpServer {
    pub fn notify_tools_changed(&self) {
        self.notifier().tools_changed();
    }

    pub fn notify_prompts_changed(&self) {
        self.notifier().prompts_changed();
    }

    pub fn notify_resources_changed(&self) {
        self.notifier().resources_changed();
    }

    pub fn notify_resource_updated(&self, uri: &str) {
        self.notifier().resource_updated(uri);
    }

    pub fn notifier(&self) -> Notifier {
        self.inner.notifier()
    }

    /// Cancels running calls, closes the connections and waits a moment for the threads.
    pub fn stop(self) {}
}
