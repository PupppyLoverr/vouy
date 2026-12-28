//! A client for MCP servers, over standard input and output or Streamable HTTP, for the 2026-07-28 revision and older ones.

mod http;
mod import;
mod link;
mod manager;
mod oauth;
mod stdio;

pub(crate) use link::Reply;
pub use manager::{Manager, Review};
pub(crate) use stdio::{Process, find_program};

use crate::credentials::Store;
use crate::net::{host_of, shorten};
use crate::{ConnectError, Endpoint, RemoteTool, Result};
use base64::{Engine, prelude::BASE64_STANDARD};
use http::{HeaderPaths, OldStream, Place, Streamable, header_arguments, parameter_headers};
use link::{Fault, Incoming, Link, Responder, Wait, notification, outcome, request, token};
use oauth::Login;
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

const MODERN: &str = "2026-07-28";
/// Older revisions, newest first.
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const TASKS: &str = "io.modelcontextprotocol/tasks";
pub(crate) const APP_TITLE: &str = "V-O-U-Y VIDEO";
const MAX_ROUNDS: usize = 10;
const MAX_PAGES: usize = 1000;
/// Longest list of tools or resources, in bytes of all its pages together.
const MAX_LIST: usize = 16 << 20;
const MAX_NAME: usize = 256;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteResult {
    pub text: Vec<String>,
    /// Bytes and MIME type.
    pub media: Vec<(Vec<u8>, String)>,
    pub links: Vec<String>,
    pub structured: Option<Value>,
    pub is_error: bool,
}

/// Something a server wants to know from the user, or a page it wants the user to open.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub server: String,
    pub message: String,
    /// A page to open after the user agreed. Show the whole address.
    pub url: Option<String>,
    /// A flat JSON Schema of the fields to fill in, when there is no page.
    pub fields: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The filled in fields, or null for a page.
    Accept(Value),
    Decline,
    /// The user closed the question.
    Cancel,
}

type Browser = Arc<dyn Fn(&str) -> bool + Send + Sync>;
type Ask = Arc<dyn Fn(Question) -> Answer + Send + Sync>;

/// How a client behaves. The defaults suit a background connection that asks nothing.
#[derive(Clone)]
pub struct Options {
    /// Name of the server in messages.
    pub name: String,
    /// Opens an address in the browser and says whether that worked. With it a server that needs a sign-in gets one.
    pub browser: Option<Browser>,
    /// Shows a question of the server. Without it, questions are not offered to the server at all.
    pub ask: Option<Ask>,
    /// Skips the check for the newest revision. For programs known to stop when asked.
    pub legacy: bool,
    /// How long a program may stay silent before the older handshake is tried as well.
    pub probe: Duration,
    /// How long the handshake may take. The first start of `npx` downloads the program.
    pub start: Duration,
    /// Longest silence during a call.
    pub idle: Duration,
    /// Longest call.
    pub hard: Duration,
    /// Looked at while connecting. True stops it.
    pub cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            name: String::new(),
            browser: None,
            ask: None,
            legacy: false,
            probe: Duration::from_secs(5),
            start: Duration::from_secs(120),
            idle: Duration::from_secs(300),
            hard: Duration::from_secs(4 * 3600),
            cancelled: Arc::new(|| false),
        }
    }
}

/// What the handshake found out.
struct Hello {
    modern: bool,
    version: String,
    capabilities: Value,
    server: Option<(String, String)>,
    instructions: Option<String>,
}

/// One live connection.
pub struct Client {
    who: String,
    link: Arc<dyn Link>,
    /// Set for Streamable HTTP, which needs headers per call.
    streamable: Option<Arc<Streamable>>,
    challenge: Arc<Mutex<Option<String>>>,
    hello: Mutex<Hello>,
    ids: AtomicU64,
    options: Options,
    tools_changed: Arc<AtomicBool>,
    /// By tool.
    header_arguments: Mutex<HashMap<String, HeaderPaths>>,
    notes: Mutex<Vec<String>>,
    probe_ended_it: bool,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("server", &self.who).finish_non_exhaustive()
    }
}

impl Client {
    pub fn connect(endpoint: &Endpoint, credentials: &Store) -> Result<Client> {
        Self::connect_with(endpoint, credentials, Options::default())
    }

    /// Connects with callbacks for sign-in and questions, and with other time limits.
    pub fn connect_with(endpoint: &Endpoint, credentials: &Store, options: Options) -> Result<Client> {
        Self::connect_after(endpoint, credentials, options, None)
    }

    /// `challenge` is what a server asked for when it refused a call, so that the sign-in comes first.
    fn connect_after(endpoint: &Endpoint, credentials: &Store, options: Options, challenge: Option<String>) -> Result<Client> {
        let mut options = options;
        if options.name.is_empty() {
            options.name = match endpoint {
                Endpoint::Stdio { command, .. } => Path::new(command).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                Endpoint::Http { url, .. } => host_of(url),
            };
        }
        match endpoint {
            Endpoint::Stdio { command, args, env } => {
                let args = args.iter().map(|a| fill(a, credentials)).collect::<Result<Vec<_>>>()?;
                let env = env.iter().map(|(k, v)| Ok((k.clone(), fill(v, credentials)?))).collect::<Result<BTreeMap<_, _>>>()?;
                let who = options.name.clone();
                Self::over_stdio(&fill(command, credentials)?, &args, &env, options).map_err(|f| f.into_error(&who))
            }
            Endpoint::Http { url, headers, oauth } => {
                let url = fill(url, credentials)?;
                http::check_address(&url)?;
                let headers = headers.iter().map(|(k, v)| Ok((k.clone(), fill(v, credentials)?))).collect::<Result<Vec<_>>>()?;
                let own_key = headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("authorization"));
                let store = Arc::new(credentials.same());
                let login = (*oauth || !own_key).then(|| Login::new(store.clone(), &url));
                let who = options.name.clone();
                let place = Arc::new(Place { who: who.clone(), url: url.clone(), headers, login, challenge: Default::default() });
                let browser = options.browser.clone().filter(|_| place.login.is_some());
                let sign_in = |browser: Browser, header: &str| oauth::sign_in(&who, &url, header, &store, &*browser, &|| !(options.cancelled)());
                if let (Some(browser), Some(header)) = (&browser, &challenge) {
                    sign_in(browser.clone(), header)?;
                }
                let result = match (Self::over_http(place.clone(), options.clone()), browser) {
                    (Err(Fault::Auth { header }), Some(browser)) if challenge.is_none() => {
                        sign_in(browser, &header)?;
                        Self::over_http(place, options.clone())
                    }
                    (other, _) => other,
                };
                result.map_err(|f| f.into_error(&who))
            }
        }
    }

    /// Name and version, as the server gives them. For display only.
    pub fn server(&self) -> Option<(String, String)> {
        self.hello.lock().server.clone()
    }

    /// The protocol revision in use.
    pub fn protocol(&self) -> String {
        self.hello.lock().version.clone()
    }

    /// The server's own hints on how to use it. Written by the server, so not to be trusted.
    pub fn instructions(&self) -> Option<String> {
        self.hello.lock().instructions.clone()
    }

    /// Why the connection ended, or None while it is up.
    pub fn ended(&self) -> Option<String> {
        self.link.ended()
    }

    /// Whether the server said that its tools changed since the last call to `tools`.
    pub fn tools_changed(&self) -> bool {
        self.tools_changed.load(Ordering::SeqCst)
    }

    /// Tools that were left out, and why.
    pub fn notes(&self) -> Vec<String> {
        self.notes.lock().clone()
    }

    /// Whether this program stopped when it was asked for the newest revision, so that the question can be skipped next time.
    pub fn stopped_on_probe(&self) -> bool {
        self.probe_ended_it
    }

    /// Ends the connection and waits until a program has stopped, which takes up to a few seconds.
    pub fn close(&self) {
        self.link.close();
    }

    pub fn tools(&self) -> Result<Vec<RemoteTool>> {
        self.tools_changed.store(false, Ordering::SeqCst);
        if self.lacks("tools") {
            return Ok(vec![]);
        }
        let mut tools: Vec<RemoteTool> = vec![];
        let mut arguments = HashMap::new();
        let mut notes = vec![];
        for tool in self.list("tools/list", "tools")? {
            let Some(name) = tool["name"].as_str().filter(|n| !n.is_empty() && n.len() <= MAX_NAME) else { continue };
            if tools.iter().any(|t| t.name == name) {
                continue;
            }
            if self.streamable.is_some() && self.hello.lock().modern {
                match header_arguments(&tool["inputSchema"]) {
                    Ok(wanted) if wanted.is_empty() => {}
                    Ok(wanted) => {
                        arguments.insert(name.to_owned(), wanted);
                    }
                    Err(why) => {
                        notes.push(format!("The tool {name} was left out, because {why}."));
                        continue;
                    }
                }
            }
            let hints = &tool["annotations"];
            let read_only = hints["readOnlyHint"].as_bool().unwrap_or(false);
            tools.push(RemoteTool {
                name: name.to_owned(),
                description: tool["description"].as_str().or(tool["title"].as_str()).unwrap_or("").to_owned(),
                input_schema: if tool["inputSchema"].is_object() { tool["inputSchema"].clone() } else { json!({"type": "object"}) },
                read_only,
                destructive: !read_only && hints["destructiveHint"].as_bool().unwrap_or(true),
            });
        }
        *self.header_arguments.lock() = arguments;
        *self.notes.lock() = notes;
        Ok(tools)
    }

    /// Calls a tool. `progress` gets a fraction from 0 to 1 and a message several times a second, and returns false to cancel.
    /// The fraction stays 0 while the server does not say how much there is to do.
    pub fn call(&self, tool: &str, arguments: Value, progress: &dyn Fn(f64, &str) -> bool) -> Result<RemoteResult> {
        let mut params = json!({"name": tool});
        if !arguments.is_null() {
            params["arguments"] = arguments;
        }
        let result = self.converse("tools/call", params, progress).map_err(|f| f.into_error(&self.who))?;
        Ok(read_result(&result))
    }

    pub fn resources(&self) -> Result<Vec<Value>> {
        if self.lacks("resources") { Ok(vec![]) } else { self.list("resources/list", "resources") }
    }

    pub fn read(&self, uri: &str) -> Result<RemoteResult> {
        let result = self.converse("resources/read", json!({"uri": uri}), &|_, _| true).map_err(|fault| match fault {
            Fault::Rpc { code: -32002 | -32602, .. } => ConnectError::Remote { who: self.who.clone(), reason: format!("it has nothing at {uri}.") },
            other => other.into_error(&self.who),
        })?;
        let mut out = RemoteResult::default();
        for part in result["contents"].as_array().into_iter().flatten() {
            read_resource(part, &mut out);
        }
        Ok(out)
    }

    fn lacks(&self, capability: &str) -> bool {
        self.hello.lock().capabilities.get(capability).is_none()
    }

    fn list(&self, method: &str, key: &str) -> Result<Vec<Value>> {
        let mut all = vec![];
        let mut size = 0;
        let mut seen = HashSet::new();
        let mut params = json!({});
        for _ in 0..MAX_PAGES {
            let wait = Wait { progress: &|_, _| !(self.options.cancelled)(), idle: Duration::from_secs(60), hard: Duration::from_secs(120) };
            let page = self.ask(method, params, &wait, vec![]).map_err(|f| f.into_error(&self.who))?;
            size += page[key].to_string().len();
            if size > MAX_LIST {
                return Err(ConnectError::Remote { who: self.who.clone(), reason: format!("its list of {key} is too long.") });
            }
            all.extend(page[key].as_array().into_iter().flatten().cloned());
            // Any string counts as a cursor, the empty one too. A repeated one would never end.
            match page["nextCursor"].as_str() {
                Some(next) if seen.insert(next.to_owned()) => params = json!({"cursor": next}),
                _ => break,
            }
        }
        Ok(all)
    }

    /// Sends a request and goes through questions and tasks until the final result.
    fn converse(&self, method: &str, params: Value, progress: &dyn Fn(f64, &str) -> bool) -> std::result::Result<Value, Fault> {
        let wait = Wait { progress, idle: self.options.idle, hard: self.options.hard };
        let mut fresh_headers = false;
        let mut now = params.clone();
        for _ in 0..MAX_ROUNDS {
            let mut headers = vec![];
            if let Some(wanted) = now["name"].as_str().and_then(|n| self.header_arguments.lock().get(n).cloned()) {
                headers = parameter_headers(&wanted, &now["arguments"]);
            }
            let result = match self.ask(method, now.clone(), &wait, headers) {
                // The tool changed its headers since it was listed.
                Err(Fault::Rpc { code: -32020, .. }) if !fresh_headers && self.streamable.is_some() => {
                    fresh_headers = true;
                    self.tools()?;
                    continue;
                }
                Err(Fault::Rpc { code: -32042, data, .. }) => return Err(self.open_pages(&data)),
                other => other?,
            };
            match result["resultType"].as_str() {
                None | Some("complete") => return Ok(result),
                Some("input_required") => {
                    now = params.clone();
                    if let Some(answers) = self.answers(&result["inputRequests"])? {
                        now["inputResponses"] = answers;
                    }
                    if let Some(state) = result.get("requestState") {
                        now["requestState"] = state.clone();
                    } else if now.get("inputResponses").is_none() {
                        break;
                    }
                }
                Some("task") => return self.follow_task(result, progress),
                Some(_) => {
                    return Err(Fault::Other(ConnectError::Remote { who: self.who.clone(), reason: "it answered in a way this app does not know.".into() }));
                }
            }
        }
        Err(Fault::Other(ConnectError::Remote { who: self.who.clone(), reason: "it kept asking questions without an end.".into() }))
    }

    /// Asks the user everything the server wants to know. None when there was nothing to ask.
    fn answers(&self, requests: &Value) -> std::result::Result<Option<Value>, Fault> {
        let Some(requests) = requests.as_object().filter(|r| !r.is_empty()) else { return Ok(None) };
        let respond = responder(&self.who, &self.options);
        let mut answers = Map::new();
        for (key, wanted) in requests.iter().take(16) {
            let method = wanted["method"].as_str().unwrap_or("");
            let answer = respond(method, &wanted["params"]).map_err(|_| {
                Fault::Other(ConnectError::Remote { who: self.who.clone(), reason: format!("it asked for something this app does not offer ({method}).") })
            })?;
            answers.insert(key.clone(), answer);
        }
        Ok(Some(Value::Object(answers)))
    }

    fn open_pages(&self, data: &Value) -> Fault {
        let respond = responder(&self.who, &self.options);
        let mut opened = false;
        for page in data["elicitations"].as_array().into_iter().flatten().take(4) {
            opened |= respond("elicitation/create", page).is_ok_and(|a| a["action"] == "accept");
        }
        let text = if opened { "Finish the page in the browser, then try again." } else { "It needs you to open a page first, and that was not allowed." };
        Fault::Other(ConnectError::Refused(format!("{}: {text}", self.who)))
    }

    fn follow_task(&self, start: Value, progress: &dyn Fn(f64, &str) -> bool) -> std::result::Result<Value, Fault> {
        let strange = |why: &str| Fault::Other(ConnectError::Remote { who: self.who.clone(), reason: why.to_owned() });
        let id =
            start["taskId"].as_str().filter(|t| !t.is_empty() && t.len() <= 1024).ok_or_else(|| strange("it started a task without a number."))?.to_owned();
        let brief = Wait { progress: &|_, _| true, idle: Duration::from_secs(60), hard: Duration::from_secs(60) };
        let until = Instant::now() + self.options.hard;
        let mut answered = HashSet::new();
        let mut failures = 0;
        let mut task = start;
        loop {
            match task["status"].as_str().unwrap_or("") {
                "completed" => return Ok(task["result"].clone()),
                "failed" => return outcome(&json!({"error": task["error"]}), 0),
                "cancelled" => return Err(Fault::Other(ConnectError::Remote { who: self.who.clone(), reason: "it stopped the task.".into() })),
                "input_required" => {
                    let open: Map<String, Value> = task["inputRequests"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter(|(k, _)| !answered.contains(*k))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    answered.extend(open.keys().cloned());
                    if let Some(answers) = self.answers(&Value::Object(open))? {
                        self.ask("tasks/update", json!({"taskId": id, "inputResponses": answers}), &brief, vec![])?;
                    }
                }
                _ => {}
            }
            let message = crate::redact(&shorten(task["statusMessage"].as_str().unwrap_or(""), 300));
            let pause = Duration::from_millis(task["pollIntervalMs"].as_u64().unwrap_or(2000).clamp(50, 60_000));
            let next = Instant::now() + pause;
            while Instant::now() < next {
                if !progress(0.0, &message) {
                    let _ = self.ask("tasks/cancel", json!({"taskId": id}), &brief, vec![]);
                    return Err(Fault::Other(ConnectError::Cancelled));
                }
                std::thread::sleep(crate::net::TICK.min(next.saturating_duration_since(Instant::now())));
            }
            if Instant::now() > until {
                let _ = self.ask("tasks/cancel", json!({"taskId": id}), &brief, vec![]);
                return Err(Fault::Timeout);
            }
            match self.ask("tasks/get", json!({"taskId": id}), &brief, vec![]) {
                Ok(next) => {
                    failures = 0;
                    task = next;
                }
                // Looking again does no harm, so a short outage is waited out.
                Err(Fault::Broken | Fault::Timeout | Fault::Status { status: 429 | 500.., .. } | Fault::Other(ConnectError::Unreachable { .. }))
                    if failures < 5 =>
                {
                    failures += 1
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Sends one request in the form of the revision in use.
    fn ask(&self, method: &str, mut params: Value, wait: &Wait, headers: Vec<(String, String)>) -> std::result::Result<Value, Fault> {
        for attempt in 0..2 {
            let id = self.ids.fetch_add(1, Ordering::SeqCst);
            let modern = self.hello.lock().modern;
            let mut meta = if modern { modern_meta(&self.options) } else { json!({}) };
            if method == "tools/call" {
                meta["progressToken"] = token(id).into();
            }
            if meta.as_object().is_some_and(|m| !m.is_empty()) {
                params["_meta"] = meta;
            }
            let message = request(id, method, params.clone());
            let result = match &self.streamable {
                Some(link) if !headers.is_empty() => link.with_headers(headers.clone()).request(id, method, &message, wait),
                _ => self.link.request(id, method, &message, wait),
            };
            match (result, &self.streamable) {
                // 404 says that the server did not take the request, so repeating it is safe.
                (Err(Fault::SessionGone), Some(link)) if attempt == 0 => {
                    let mut hello = self.hello.lock();
                    link.session().lock().id = None;
                    *hello = initialize(&**link, &self.ids, &self.options)?;
                    link.session().lock().version = Some(hello.version.clone());
                    link.notify(&notification("notifications/initialized", json!({})))?;
                    link.revive();
                }
                (result, _) => return result,
            }
        }
        Err(Fault::SessionGone)
    }

    fn over_stdio(command: &str, args: &[String], env: &BTreeMap<String, String>, options: Options) -> std::result::Result<Client, Fault> {
        let tools_changed = Arc::new(AtomicBool::new(false));
        let ids = AtomicU64::new(1);
        let start = || Process::start(command, args, env, responder(&options.name, &options), tools_changed.clone());
        let mut process = Arc::new(start()?);
        let mut probe_ended_it = false;
        let hello = if options.legacy {
            initialize(&*process, &ids, &options)?
        } else {
            match greet_program(&process, &ids, &options) {
                // Some older servers stop on any question before `initialize`.
                Err(Fault::Exited(_)) => {
                    process = Arc::new(start()?);
                    probe_ended_it = true;
                    initialize(&*process, &ids, &options)?
                }
                other => other?,
            }
        };
        if !hello.modern {
            process.notify(&notification("notifications/initialized", json!({})))?;
        }
        Ok(Client {
            who: options.name.clone(),
            link: process,
            streamable: None,
            challenge: Default::default(),
            hello: Mutex::new(hello),
            ids,
            options,
            tools_changed,
            header_arguments: Default::default(),
            notes: Default::default(),
            probe_ended_it,
        })
    }

    fn over_http(place: Arc<Place>, options: Options) -> std::result::Result<Client, Fault> {
        let tools_changed = Arc::new(AtomicBool::new(false));
        let ids = AtomicU64::new(1);
        let challenge = place.challenge.clone();
        let respond = responder(&options.name, &options);
        let link = Arc::new(Streamable::new(place.clone(), respond.clone(), tools_changed.clone()));
        let done = |link: Arc<dyn Link>, streamable: Option<Arc<Streamable>>, hello: Hello, ids: AtomicU64, tools_changed: Arc<AtomicBool>| Client {
            who: options.name.clone(),
            link,
            streamable,
            challenge: challenge.clone(),
            hello: Mutex::new(hello),
            ids,
            options: options.clone(),
            tools_changed,
            header_arguments: Default::default(),
            notes: Default::default(),
            probe_ended_it: false,
        };
        if !options.legacy {
            match discover(&*link, &ids, &options) {
                Ok(hello) => {
                    *link.session().lock() = http::Session { modern: true, version: Some(hello.version.clone()), id: None };
                    return Ok(done(link.clone(), Some(link), hello, ids, tools_changed));
                }
                Err(fault) if points_to_legacy(&fault) => {}
                Err(fault) => return Err(fault),
            }
        }
        match initialize(&*link, &ids, &options) {
            Ok(hello) => {
                link.session().lock().version = Some(hello.version.clone());
                link.notify(&notification("notifications/initialized", json!({})))?;
                Ok(done(link.clone(), Some(link), hello, ids, tools_changed))
            }
            Err(fault @ (Fault::Status { status: 400 | 404 | 405, .. } | Fault::Rpc { status: 400 | 404 | 405, .. })) => {
                let wait = Wait { progress: &|_, _| !(options.cancelled)(), idle: Duration::from_secs(20), hard: Duration::from_secs(20) };
                let old = match OldStream::open(place, respond, tools_changed.clone(), &wait) {
                    Ok(old) => Arc::new(old),
                    Err(e @ (Fault::Auth { .. } | Fault::Other(_))) => return Err(e),
                    Err(_) => return Err(fault),
                };
                let hello = initialize(&*old, &ids, &options)?;
                old.notify(&notification("notifications/initialized", json!({})))?;
                Ok(done(old, None, hello, ids, tools_changed))
            }
            Err(fault) => Err(fault),
        }
    }
}

/// Whether the answer to the modern question means that the server is an older one.
fn points_to_legacy(fault: &Fault) -> bool {
    match fault {
        Fault::Rpc { code: -32022, data, .. } => {
            let offered: Vec<&str> = data["supported"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            offered.is_empty() || offered.iter().any(|v| LEGACY.contains(v))
        }
        Fault::Rpc { code: -32020 | -32021, status: 400, .. } => false,
        Fault::Rpc { status, .. } => *status < 500,
        Fault::Status { status, .. } => (400..500).contains(status) && *status != 429,
        _ => false,
    }
}

fn app_info() -> Value {
    json!({"name": "vouy-video", "title": APP_TITLE, "version": env!("CARGO_PKG_VERSION")})
}

fn questions(options: &Options) -> Value {
    if options.ask.is_some() { json!({"elicitation": {"form": {}, "url": {}}}) } else { json!({}) }
}

fn modern_meta(options: &Options) -> Value {
    let mut can = questions(options);
    can["extensions"] = json!({TASKS: {}});
    json!({
        "io.modelcontextprotocol/protocolVersion": MODERN,
        "io.modelcontextprotocol/clientInfo": app_info(),
        "io.modelcontextprotocol/clientCapabilities": can,
    })
}

fn discover_message(id: u64, options: &Options) -> Value {
    request(id, "server/discover", json!({"_meta": modern_meta(options)}))
}

fn initialize_message(id: u64, options: &Options) -> Value {
    request(id, "initialize", json!({"protocolVersion": LEGACY[0], "capabilities": questions(options), "clientInfo": app_info()}))
}

fn name_and_version(info: &Value) -> Option<(String, String)> {
    let name = info["title"].as_str().or(info["name"].as_str())?;
    Some((shorten(name, 100), shorten(info["version"].as_str().unwrap_or(""), 40)))
}

fn read_discover(result: &Value) -> std::result::Result<Hello, Fault> {
    let versions: Vec<&str> = result["supportedVersions"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !versions.contains(&MODERN) {
        let list = versions.join(", ");
        // The same shape as the error for an unknown version, so that one place decides what follows.
        return Err(Fault::Rpc {
            code: -32022,
            message: format!("it speaks other versions of MCP ({list}). Update this app."),
            data: json!({"supported": versions}),
            status: 400,
        });
    }
    Ok(Hello {
        modern: true,
        version: MODERN.into(),
        capabilities: result["capabilities"].clone(),
        server: name_and_version(&result["_meta"]["io.modelcontextprotocol/serverInfo"]),
        instructions: result["instructions"].as_str().map(str::to_owned),
    })
}

fn read_initialize(result: &Value) -> std::result::Result<Hello, Fault> {
    let version = result["protocolVersion"].as_str().unwrap_or("");
    if !LEGACY.contains(&version) {
        return Err(Fault::Rpc {
            code: -32022,
            message: format!("it speaks a version of MCP that this app does not know (\"{}\").", shorten(version, 40)),
            data: Value::Null,
            status: 0,
        });
    }
    Ok(Hello {
        modern: false,
        version: version.to_owned(),
        capabilities: result["capabilities"].clone(),
        server: name_and_version(&result["serverInfo"]),
        instructions: result["instructions"].as_str().map(str::to_owned),
    })
}

fn discover(link: &dyn Link, ids: &AtomicU64, options: &Options) -> std::result::Result<Hello, Fault> {
    let id = ids.fetch_add(1, Ordering::SeqCst);
    let wait = Wait { progress: &|_, _| !(options.cancelled)(), idle: Duration::from_secs(30), hard: Duration::from_secs(30) };
    read_discover(&link.request(id, "server/discover", &discover_message(id, options), &wait)?)
}

fn initialize(link: &dyn Link, ids: &AtomicU64, options: &Options) -> std::result::Result<Hello, Fault> {
    let id = ids.fetch_add(1, Ordering::SeqCst);
    let wait = Wait { progress: &|_, _| !(options.cancelled)(), idle: options.start, hard: options.start };
    read_initialize(&link.request(id, "initialize", &initialize_message(id, options), &wait)?)
}

/// The handshake with a program. A silent program gets the older question too, and the first useful answer decides. That way a
/// slow start, such as a download by `npx`, does not make a modern server look like an old one.
fn greet_program(process: &Process, ids: &AtomicU64, options: &Options) -> std::result::Result<Hello, Fault> {
    let hub = process.hub();
    let first = ids.fetch_add(1, Ordering::SeqCst);
    let modern = hub.expect(first);
    process.send(&discover_message(first, options))?;
    let mut legacy = None;
    let started = Instant::now();
    let mut refused = false;
    loop {
        if (options.cancelled)() {
            return Err(Fault::Other(ConnectError::Cancelled));
        }
        if started.elapsed() > options.start {
            return Err(Fault::Timeout);
        }
        if !refused {
            match modern.try_recv() {
                Ok(Incoming::Answer(answer)) => match outcome(&answer, 0).and_then(|r| read_discover(&r)) {
                    Ok(hello) => return Ok(hello),
                    Err(fault) if points_to_legacy(&fault) => refused = true,
                    Err(fault) => return Err(fault),
                },
                Err(TryRecvError::Disconnected) => return Err(Fault::Exited(hub.ended().unwrap_or_default())),
                _ => {}
            }
        }
        match &legacy {
            None if refused || started.elapsed() > options.probe => {
                let id = ids.fetch_add(1, Ordering::SeqCst);
                legacy = Some(hub.expect(id));
                process.send(&initialize_message(id, options))?;
            }
            None => {}
            Some(answer) => match answer.try_recv() {
                Ok(Incoming::Answer(answer)) => return outcome(&answer, 0).and_then(|r| read_initialize(&r)),
                Err(TryRecvError::Disconnected) if hub.ended().is_some() => return Err(Fault::Exited(hub.ended().unwrap_or_default())),
                _ => {}
            },
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Answers requests of a server: questions go to the user, everything this app does not offer is refused.
fn responder(who: &str, options: &Options) -> Responder {
    let (who, ask) = (who.to_owned(), options.ask.clone());
    Arc::new(move |method, params| match (method, &ask) {
        ("ping", _) => Ok(json!({})),
        ("elicitation/create", Some(ask)) => {
            let url = params["url"].as_str().map(str::to_owned);
            if url.as_ref().is_some_and(|u| http::check_address(u).is_err()) {
                return Ok(json!({"action": "decline"}));
            }
            let question = Question {
                server: who.clone(),
                message: shorten(params["message"].as_str().unwrap_or(""), 2000),
                fields: if url.is_some() { Value::Null } else { params["requestedSchema"].clone() },
                url,
            };
            let is_page = question.url.is_some();
            Ok(match ask(question) {
                Answer::Accept(_) if is_page => json!({"action": "accept"}),
                Answer::Accept(content) => json!({"action": "accept", "content": content}),
                Answer::Decline => json!({"action": "decline"}),
                Answer::Cancel => json!({"action": "cancel"}),
            })
        }
        _ => Err((-32601, "Method not found".to_owned())),
    })
}

fn read_resource(part: &Value, out: &mut RemoteResult) {
    if let Some(text) = part["text"].as_str() {
        out.text.push(text.to_owned());
    } else if let Some(blob) = part["blob"].as_str() {
        read_media(blob, part["mimeType"].as_str().unwrap_or("application/octet-stream"), out);
    } else if let Some(uri) = part["uri"].as_str() {
        out.links.push(uri.to_owned());
    }
}

fn read_media(data: &str, mime: &str, out: &mut RemoteResult) {
    let clean: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    match BASE64_STANDARD.decode(clean) {
        Ok(bytes) => out.media.push((bytes, mime.to_owned())),
        Err(_) => out.text.push(format!("[The server sent {mime} that could not be read.]")),
    }
}

fn read_result(result: &Value) -> RemoteResult {
    let mut out =
        RemoteResult { structured: result.get("structuredContent").cloned(), is_error: result["isError"].as_bool().unwrap_or(false), ..Default::default() };
    for block in result["content"].as_array().into_iter().flatten() {
        match block["type"].as_str().unwrap_or("") {
            "text" => out.text.extend(block["text"].as_str().map(str::to_owned)),
            "image" | "audio" => read_media(block["data"].as_str().unwrap_or(""), block["mimeType"].as_str().unwrap_or("application/octet-stream"), &mut out),
            "resource_link" => out.links.extend(block["uri"].as_str().map(str::to_owned)),
            "resource" => read_resource(&block["resource"], &mut out),
            _ => {}
        }
    }
    out
}

/// Puts in saved keys (`credential:<name>` or `${credential:<name>}`) and settings of this computer (`${NAME}`, `${NAME:-default}`,
/// `${env:NAME}`), which are the forms other MCP clients use.
fn fill(text: &str, credentials: &Store) -> Result<String> {
    let key = |name: &str| {
        credentials.get(name).ok_or_else(|| ConnectError::Invalid(format!("The key \"{name}\" is not saved on this computer. Enter it in Connections.")))
    };
    if let Some(name) = text.strip_prefix("credential:") {
        return key(name.trim());
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("${") {
        out.push_str(&rest[..at]);
        let Some(end) = rest[at..].find('}') else {
            rest = &rest[at..];
            break;
        };
        let inner = &rest[at + 2..at + end];
        rest = &rest[at + end + 1..];
        if let Some(name) = inner.strip_prefix("credential:").or_else(|| inner.strip_prefix("input:")) {
            out.push_str(&key(name)?);
            continue;
        }
        let (name, default) = match inner.split_once(":-") {
            Some((name, default)) => (name, Some(default)),
            None => (inner.strip_prefix("env:").unwrap_or(inner), None),
        };
        match std::env::var(name).ok().filter(|v| !v.is_empty()).or_else(|| default.map(str::to_owned)) {
            Some(value) => {
                if crate::redact::names_a_secret(name) {
                    crate::redact::remember(&value);
                }
                out.push_str(&value);
            }
            None => return Err(ConnectError::Invalid(format!("The setting {name} is not set on this computer. Enter the value itself in Connections."))),
        }
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_keys_and_settings() {
        let store = Store::open_with_key_file(crate::testing::folder("fill"));
        store.set("fal", "fal-secret-1").unwrap();
        let ok = |t: &str| fill(t, &store).unwrap();
        assert_eq!(ok("plain $5 ${"), "plain $5 ${");
        assert_eq!(ok("credential:fal"), "fal-secret-1");
        assert_eq!(ok("Key ${credential:fal}!"), "Key fal-secret-1!");
        assert_eq!(ok("${input:fal}"), "fal-secret-1");
        assert_eq!(ok("a${NO_SUCH_THING_HERE:-b}c"), "abc");
        assert_eq!(ok("${env:CARGO_MANIFEST_DIR}"), env!("CARGO_MANIFEST_DIR"));
        for bad in ["credential:runway", "${credential:x}", "${NO_SUCH_THING_HERE}"] {
            let e = fill(bad, &store).unwrap_err().to_string();
            assert!(e.contains("Connections"), "{e}");
        }
    }

    #[test]
    fn reads_every_block() {
        let r = read_result(&json!({"isError": true, "structuredContent": null, "content": [
            {"type": "text", "text": "a"}, {"type": "image", "data": "aGk=", "mimeType": "image/png"}, {"type": "audio", "data": "!", "mimeType": "audio/wav"},
            {"type": "resource_link", "uri": "file:///x"}, {"type": "resource", "resource": {"uri": "u", "text": "b"}},
            {"type": "resource", "resource": {"uri": "u", "blob": "aGk="}}, {"type": "new kind"}
        ]}));
        assert_eq!(r.text, ["a", "[The server sent audio/wav that could not be read.]", "b"]);
        assert_eq!(r.media, [(b"hi".to_vec(), "image/png".into()), (b"hi".to_vec(), "application/octet-stream".into())]);
        assert_eq!(r.links, ["file:///x"]);
        assert_eq!((r.structured, r.is_error), (Some(Value::Null), true));
    }

    #[test]
    fn which_answers_mean_an_older_server() {
        let rpc = |code, status, data| Fault::Rpc { code, status, data, message: String::new() };
        assert!(points_to_legacy(&rpc(-32601, 200, Value::Null)));
        assert!(points_to_legacy(&rpc(-32602, 400, Value::Null)));
        assert!(points_to_legacy(&rpc(-32022, 400, json!({"supported": ["2025-06-18"]}))));
        assert!(!points_to_legacy(&rpc(-32022, 400, json!({"supported": ["2099-01-01"]}))));
        assert!(!points_to_legacy(&rpc(-32021, 400, Value::Null)));
        assert!(points_to_legacy(&Fault::Status { status: 405, message: String::new() }));
        assert!(!points_to_legacy(&Fault::Status { status: 503, message: String::new() }));
        assert!(!points_to_legacy(&Fault::Auth { header: String::new() }));
        assert!(!points_to_legacy(&Fault::Timeout));
    }
}
