//! Answers requests, whatever transport they came by.

use crate::ask::{Connection, Interrupt, Link, log_level};
use crate::hub::{Change, Hub, Notifier};
use crate::legacy::Session;
use crate::pool::Pool;
use crate::rpc::*;
use crate::state::{Signer, call_digest};
use crate::tasks::Tasks;
use crate::{CallContext, Content, Features, Host, Tool, ToolResult, schema, wire};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const PAGE: usize = 200;
const MAX_COMPLETIONS: usize = 100;
const TOOLS_FRESH: Duration = Duration::from_secs(1);

/// Takes the messages of one request. The flag marks the last one.
pub type Outlet = Box<dyn Fn(Value, bool) + Send + Sync>;

/// What the transport needs when a request ends early.
#[derive(Clone, Copy, PartialEq)]
pub enum Ending {
    /// A shared pipe: the end of a subscription is announced before its response, and a cancelled request stays silent.
    Announced,
    /// The client cancels by hanging up, so nobody is left to hear about it.
    Silent,
    /// Something waits until the request has an answer, even a cancelled one: the HTTP response of an older client, or a batch.
    Answered,
}

/// How long a client may be away from its answer before it counts as gone.
pub const LEFT: Duration = Duration::from_secs(10);

type Unheard = Box<dyn Fn() -> Option<Duration> + Send + Sync>;

/// A request that has not been answered yet.
pub struct Flight {
    pub id: Value,
    pub cancelled: Arc<AtomicBool>,
    ending: Ending,
    closed: Mutex<bool>,
    outlet: Outlet,
    unheard: Mutex<Option<Unheard>>,
}

impl Flight {
    pub fn new(id: Value, ending: Ending, outlet: Outlet) -> Arc<Self> {
        Arc::new(Flight { id, cancelled: Arc::default(), ending, closed: Mutex::new(false), outlet, unheard: Mutex::new(None) })
    }

    /// For a transport whose client can leave without a word and come back for the answer: `unheard` tells how long nobody
    /// has been listening.
    pub fn watch(&self, unheard: impl Fn() -> Option<Duration> + Send + Sync + 'static) {
        *self.unheard.lock() = Some(Box::new(unheard));
    }

    /// True when the client left and has not come back for a while. The work may go on, but nobody should be asked on its behalf.
    pub fn abandoned(&self) -> bool {
        self.unheard.lock().as_ref().and_then(|f| f()).is_some_and(|t| t >= LEFT)
    }

    /// Sends a message that belongs to this request. False when the request is over.
    pub fn interim(&self, message: Value) -> bool {
        let closed = self.closed.lock();
        if !*closed {
            (self.outlet)(message, false);
        }
        !*closed
    }

    /// Sends the answer. Nothing goes out after it.
    pub fn finish(&self, message: Value) {
        let mut closed = self.closed.lock();
        if !std::mem::replace(&mut *closed, true) {
            (self.outlet)(message, true);
        }
    }

    pub fn fail(&self, fault: &Fault) {
        self.finish(fault.message(Some(&self.id)));
    }

    /// Ends a subscription from this side.
    pub fn end(&self, message: Value) {
        if self.ending == Ending::Announced {
            self.interim(notification("notifications/cancelled", Some(json!({"requestId": self.id, "reason": "The server is stopping"}))));
        }
        self.finish(message);
    }

    /// Stops the work. Nothing more comes from it.
    pub fn cancel(&self) {
        if self.ending == Ending::Answered {
            self.fail(&Fault::new(INTERNAL, "The request was cancelled"));
        } else {
            *self.closed.lock() = true;
        }
        // Last, or the tool that stops answers first.
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_closed(&self) -> bool {
        *self.closed.lock()
    }
}

/// The open requests of one connection, by id.
#[derive(Default)]
pub struct Flights(Mutex<HashMap<String, Arc<Flight>>>);

impl Flights {
    /// False when the id is in use.
    pub fn insert(&self, flight: &Arc<Flight>) -> bool {
        let mut open = self.0.lock();
        let key = id_key(&flight.id);
        if open.contains_key(&key) {
            return false;
        }
        open.insert(key, flight.clone());
        true
    }

    pub fn remove(&self, id: &Value) {
        self.0.lock().remove(&id_key(id));
    }

    /// Handles `notifications/cancelled`. Unknown ids are normal, because the answer may have crossed the notification.
    pub fn cancel(&self, params: &Map<String, Value>) {
        let flight = params.get("requestId").and_then(|id| self.0.lock().remove(&id_key(id)));
        if let Some(flight) = flight {
            flight.cancel();
        }
    }

    pub fn take(&self) -> Vec<Arc<Flight>> {
        self.0.lock().drain().map(|(_, flight)| flight).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.0.lock().is_empty()
    }
}

/// Who sent a request, and what they can do.
pub struct Caller {
    pub version: Version,
    pub capabilities: Value,
    pub client: Option<(String, String)>,
    /// What the transport proved about the caller.
    pub key: Option<String>,
    pub log_level: Option<usize>,
    /// Only for clients that started with `initialize`.
    pub session: Option<Arc<Session>>,
}

impl Caller {
    pub fn log_level(&self) -> Option<usize> {
        match &self.session {
            Some(session) => Some(session.level.load(Ordering::Relaxed)),
            None => self.log_level,
        }
    }

    pub fn supports(&self, required: &Value) -> bool {
        fn covers(declared: &Value, required: &Value) -> bool {
            required.as_object().into_iter().flatten().all(|(key, inner)| declared.get(key).is_some_and(|d| d.is_object() && covers(d, inner)))
        }
        let mut declared = self.capabilities.clone();
        if let Some(Value::Object(modes)) = declared.get_mut("elicitation") {
            // An empty object means forms. The first revision with elicitation had no modes, the ones before had none of it.
            if modes.is_empty() || self.version == Version::V2025_06 {
                *modes = Map::from_iter([("form".to_owned(), json!({}))]);
            }
            if self.version < Version::V2025_06 {
                declared["elicitation"] = Value::Null;
            }
        }
        covers(&declared, required)
    }
}

pub fn client_name(info: Option<&Value>) -> Option<(String, String)> {
    let info = info?;
    let text = |key: &str| info.get(key).and_then(Value::as_str).map(|t| clip(t, 200));
    Some((text("name")?, text("version").unwrap_or_default()))
}

/// The version that a request states for itself. Its presence makes the request a modern one.
pub fn stated_version(params: &Map<String, Value>) -> Option<&Value> {
    params.get("_meta")?.get(META_VERSION)
}

/// Reads the metadata of a modern request.
pub fn modern_caller(params: &Map<String, Value>) -> Result<Caller, Fault> {
    let meta = params.get("_meta").filter(|m| m.is_object()).ok_or_else(|| no_metadata(params))?;
    let version = meta.get(META_VERSION).ok_or_else(|| no_metadata(params))?;
    let version = version.as_str().ok_or_else(|| Fault::params(format!("_meta[\"{META_VERSION}\"] must be a string")))?;
    if version != MODERN {
        let data = json!({"supported": [MODERN], "requested": clip(version, 100)});
        return Err(Fault::new(UNSUPPORTED_VERSION, "Unsupported protocol version").with(data));
    }
    let capabilities = match meta.get(META_CAPABILITIES) {
        Some(value) if value.is_object() => value.clone(),
        Some(_) => return Err(Fault::params(format!("_meta[\"{META_CAPABILITIES}\"] must be an object"))),
        None => return Err(Fault::params(format!("_meta[\"{META_CAPABILITIES}\"] is missing. Send {{}} when the client has none"))),
    };
    let level = meta.get(META_LOG_LEVEL).and_then(Value::as_str).and_then(log_level);
    Ok(Caller { version: Version::V2026_07, capabilities, client: client_name(meta.get(META_CLIENT)), key: None, log_level: level, session: None })
}

/// The answer to a request that shows no protocol revision at all.
pub fn no_metadata(params: &Map<String, Value>) -> Fault {
    let meta = params.get("_meta");
    let missing: Vec<&str> = [META_VERSION, META_CAPABILITIES].into_iter().filter(|k| meta.and_then(|m| m.get(k)).is_none()).collect();
    let text = format!("params._meta needs {}. Clients of revision 2025-11-25 and older must send initialize first", missing.join(" and "));
    Fault::params(text)
}

pub struct Core {
    pub host: Arc<dyn Host>,
    pub features: Features,
    pub hub: Arc<Hub>,
    pub tasks: Tasks,
    signer: Signer,
    calls: Pool,
    quick: Pool,
    tools: Mutex<Option<(Instant, Arc<Vec<Tool>>)>>,
    identity: Value,
}

impl Core {
    pub fn start(host: Arc<dyn Host>) -> Arc<Self> {
        let (name, title, version) = host.name();
        let core = Arc::new(Core {
            features: host.features(),
            hub: Arc::default(),
            tasks: Tasks::default(),
            signer: Signer::new(),
            calls: Pool::new("vv-mcp-call", 64, 1024),
            quick: Pool::new("vv-mcp-read", 16, 1024),
            tools: Mutex::new(None),
            identity: json!({"name": name, "title": title, "version": version}),
            host,
        });
        if core.features.tools {
            for problem in schema::check_tools(&core.tools()) {
                eprintln!("vv-mcp: tool {problem}");
            }
        }
        core.host.attach(Notifier(Arc::downgrade(&core)));
        core
    }

    /// Ends subscriptions, cancels tasks and stops taking calls.
    pub fn stop(&self) {
        self.hub.close();
        self.tasks.cancel_all();
        self.quick.close();
        self.calls.close();
    }

    /// Gives cancelled calls a moment to clean up.
    pub fn wait_idle(&self, limit: Duration) -> bool {
        let start = Instant::now();
        self.calls.wait_idle(limit) & self.quick.wait_idle(limit.saturating_sub(start.elapsed()))
    }

    pub fn forget_tools(&self) {
        *self.tools.lock() = None;
    }

    fn tools(&self) -> Arc<Vec<Tool>> {
        let tools = Arc::new(self.host.tools());
        *self.tools.lock() = Some((Instant::now(), tools.clone()));
        tools
    }

    fn tool(&self, name: &str) -> Result<Tool, Fault> {
        let find = |tools: &[Tool]| tools.iter().find(|t| t.name == name).cloned();
        let cached = self.tools.lock().clone().filter(|(at, _)| at.elapsed() < TOOLS_FRESH);
        if let Some(tool) = cached.and_then(|(_, tools)| find(&tools)) {
            return Ok(tool);
        }
        let tools = self.tools();
        find(&tools).ok_or_else(|| {
            let hint = schema::closest(name, tools.iter().map(|t| t.name.as_str())).map(|n| format!(". Did you mean {n}?")).unwrap_or_default();
            Fault::params(format!("Unknown tool: {}{hint}", clip(name, 128)))
        })
    }

    /// The arguments of a tool that HTTP clients repeat in headers.
    pub fn header_params(&self, tool: &str) -> Vec<schema::HeaderParam> {
        self.tool(tool).map(|t| schema::header_params(&t.input_schema)).unwrap_or_default()
    }

    pub fn exists(&self, version: Version, method: &str) -> bool {
        let (modern, has) = (version.is_modern(), self.features);
        match method {
            "server/discover" | "subscriptions/listen" => modern,
            "tasks/get" | "tasks/update" | "tasks/cancel" => modern && has.tools,
            "ping" => !modern,
            "logging/setLevel" => !modern && has.logging,
            "tools/list" | "tools/call" => has.tools,
            "resources/list" | "resources/templates/list" | "resources/read" => has.resources,
            "resources/subscribe" | "resources/unsubscribe" => !modern && has.resources,
            "prompts/list" | "prompts/get" => has.prompts,
            "completion/complete" => has.completions,
            _ => false,
        }
    }

    pub fn capabilities(&self, version: Version) -> Value {
        let mut out = json!({});
        let mut add = |on: bool, name: &str, value: Value| {
            if on {
                out[name] = value;
            }
        };
        add(self.features.tools, "tools", json!({"listChanged": true}));
        add(self.features.resources, "resources", json!({"subscribe": true, "listChanged": true}));
        add(self.features.prompts, "prompts", json!({"listChanged": true}));
        add(self.features.completions && version >= Version::V2025_03, "completions", json!({}));
        add(self.features.logging, "logging", json!({}));
        add(self.features.tools && version.is_modern(), "extensions", json!({TASKS: {}}));
        out
    }

    pub fn initialize_result(&self, version: Version) -> Value {
        let mut out = json!({"protocolVersion": version.as_str(), "capabilities": self.capabilities(version), "serverInfo": self.identity});
        if version < Version::V2025_06
            && let Some(info) = out["serverInfo"].as_object_mut()
        {
            info.remove("title");
        }
        let instructions = self.host.instructions();
        if !instructions.is_empty() {
            out["instructions"] = instructions.into();
        }
        out
    }

    /// Wraps a result. Modern ones say what kind they are and who made them.
    pub fn answer(&self, id: &Value, mut result: Value, version: Version) -> Value {
        if version.is_modern() {
            if result.get("resultType").is_none() {
                result["resultType"] = "complete".into();
            }
            result["_meta"] = json!({META_SERVER: self.identity});
        }
        response(id, result)
    }

    /// Runs a request on another thread. The answer goes to the flight.
    pub fn dispatch(self: &Arc<Self>, flight: Arc<Flight>, caller: Arc<Caller>, method: String, params: Map<String, Value>) {
        if !self.exists(caller.version, &method) {
            return flight.fail(&method_not_found(&method));
        }
        if method == "ping" {
            return flight.finish(response(&flight.id, json!({})));
        }
        let pool = if method == "tools/call" { &self.calls } else { &self.quick };
        let (core, job) = (self.clone(), flight.clone());
        let taken = pool.run(move || {
            if job.is_closed() {
                return;
            }
            let run = catch_unwind(AssertUnwindSafe(|| core.handle(&job, &caller, &method, params)));
            match run.unwrap_or_else(|_| Err(broken(&method))) {
                Ok(Some(result)) => job.finish(core.answer(&job.id, result, caller.version)),
                Ok(None) => {}
                Err(fault) => job.fail(&fault),
            }
        });
        if !taken {
            flight.fail(&Fault::new(INTERNAL, "The server is busy with other calls. Try again in a moment"));
        }
    }

    /// Nothing is returned when the request stays open or was answered already.
    fn handle(self: &Arc<Self>, flight: &Arc<Flight>, caller: &Arc<Caller>, method: &str, params: Map<String, Value>) -> Result<Option<Value>, Fault> {
        let version = caller.version;
        let cached = |mut result: Value, ttl: u64, scope: &str| {
            if version.is_modern() {
                result["ttlMs"] = ttl.into();
                result["cacheScope"] = scope.into();
            }
            Ok(Some(result))
        };
        match method {
            "server/discover" => {
                let mut result = json!({"supportedVersions": [MODERN], "capabilities": self.capabilities(version)});
                let instructions = self.host.instructions();
                if !instructions.is_empty() {
                    result["instructions"] = instructions.into();
                }
                cached(result, 3_600_000, "public")
            }
            "tools/list" => {
                let tools = self.host.tools_for(caller.client.as_ref(), caller.key.as_deref()).iter().map(|t| wire::tool(t, version)).collect();
                cached(wire::page(tools, "tools", usize::MAX / 2, &params)?, 300_000, "private")
            }
            "tools/call" => self.call_tool(flight, caller, params),
            "resources/list" => {
                let items = self.host.resources().iter().map(wire::resource).collect();
                cached(wire::page(items, "resources", PAGE, &params)?, 0, "private")
            }
            "resources/templates/list" => {
                let items = self.host.resource_templates().iter().map(wire::template).collect();
                cached(wire::page(items, "resourceTemplates", PAGE, &params)?, 300_000, "private")
            }
            "resources/read" => {
                let uri = required(&params, "uri")?;
                let Some((mime, body)) = self.host.read_for(caller.client.as_ref(), caller.key.as_deref(), uri) else {
                    let code = if version.is_modern() { INVALID_PARAMS } else { LEGACY_RESOURCE_NOT_FOUND };
                    return Err(Fault::new(code, "Resource not found").with(json!({"uri": uri})));
                };
                cached(json!({"contents": [wire::contents(uri, &mime, &body)]}), 0, "private")
            }
            "resources/subscribe" | "resources/unsubscribe" => {
                let uri = required(&params, "uri")?;
                if let Some(session) = &caller.session {
                    let mut subscriptions = session.subscriptions.lock();
                    if method == "resources/unsubscribe" {
                        subscriptions.remove(uri);
                    } else if subscriptions.len() < 10_000 {
                        subscriptions.insert(uri.to_owned());
                    } else {
                        return Err(Fault::params("Too many subscriptions. Unsubscribe from some resources first"));
                    }
                }
                Ok(Some(json!({})))
            }
            "prompts/list" => {
                let items = self.host.prompts().iter().map(|p| wire::prompt(p, version)).collect();
                cached(wire::page(items, "prompts", PAGE, &params)?, 300_000, "private")
            }
            "prompts/get" => self.get_prompt(flight, caller, params),
            "completion/complete" => self.complete(&params).map(Some),
            "logging/setLevel" => {
                let level = required(&params, "level")?;
                let index = log_level(level).ok_or_else(|| Fault::params(format!("Unknown log level: {}", clip(level, 40))))?;
                if let Some(session) = &caller.session {
                    session.level.store(index, Ordering::Relaxed);
                }
                Ok(Some(json!({})))
            }
            "subscriptions/listen" => self.listen(flight, caller, &params).map(|()| None),
            "tasks/get" | "tasks/update" | "tasks/cancel" => self.task(caller, method, &params).map(Some),
            _ => Err(method_not_found(method)),
        }
    }

    fn call_tool(self: &Arc<Self>, flight: &Arc<Flight>, caller: &Arc<Caller>, params: Map<String, Value>) -> Result<Option<Value>, Fault> {
        let version = caller.version;
        let name = required(&params, "name")?;
        let tool = self.tool(name)?;
        let mut arguments = match params.get("arguments") {
            None | Some(Value::Null) => json!({}),
            Some(value) if value.is_object() => value.clone(),
            Some(_) => return Err(Fault::params("arguments must be an object")),
        };
        schema::settle_integers(&tool.input_schema, &mut arguments);
        let problems = schema::check(&tool.input_schema, &arguments, "the arguments object");
        if !problems.is_empty() {
            let text = match problems.as_slice() {
                [one] => format!("{name} was not run: {one}"),
                many => format!("{name} was not run:\n- {}", many.join("\n- ")),
            };
            return Ok(Some(wire::tool_result(&ToolResult::error(text), version, false)));
        }
        let (connection, cx) = self.connect(flight, caller, "tools/call", &params)?;
        let run = catch_unwind(AssertUnwindSafe(|| self.host.call(name, arguments, &cx)));
        let result = run.map_err(|_| broken(name));
        let interrupt = result.as_ref().ok().and_then(|r| match r.content.first() {
            Some(Content::Text(text)) => connection.take_interrupt(text),
            _ => None,
        });
        let outcome = match (result, interrupt) {
            (Err(fault), _) | (_, Some(Interrupt::Refuse(fault))) => Err(fault),
            (_, Some(Interrupt::Ask(questions))) => Ok(self.input_required(&connection, "tools/call", &params, &questions)),
            (Ok(result), None) => {
                if cfg!(debug_assertions) {
                    check_output(&tool, &result);
                }
                Ok(wire::tool_result(&result, version, tool.output_schema.is_some()))
            }
        };
        if let Some(task) = connection.task.get() {
            self.tasks.finish(task, outcome, &self.hub);
            return Ok(None);
        }
        outcome.map(Some)
    }

    /// Prepares the context of a call, with the answers that a retry brought along.
    fn connect(
        self: &Arc<Self>,
        flight: &Arc<Flight>,
        caller: &Arc<Caller>,
        method: &str,
        params: &Map<String, Value>,
    ) -> Result<(Arc<Connection>, CallContext), Fault> {
        let mut given = Map::new();
        if caller.version.is_modern() {
            match params.get("requestState") {
                None | Some(Value::Null) => {}
                Some(Value::String(token)) => given = self.signer.open(token, &call_digest(method, params))?,
                Some(_) => return Err(Fault::params("requestState must be a string")),
            }
            match params.get("inputResponses") {
                None | Some(Value::Null) => {}
                Some(Value::Object(answers)) => given.extend(answers.clone()),
                Some(_) => return Err(Fault::params("inputResponses must be an object")),
            }
        }
        let token = params.get("_meta").and_then(|m| m.get("progressToken")).filter(|t| t.is_string() || t.is_number()).cloned();
        let connection = Arc::new(Connection {
            core: self.clone(),
            flight: flight.clone(),
            caller: caller.clone(),
            token,
            is_tool: method == "tools/call",
            given,
            used: Mutex::default(),
            interrupt: Mutex::default(),
            task: OnceLock::new(),
            steps: Mutex::default(),
        });
        let reporter = connection.clone();
        let cx = CallContext {
            cancelled: flight.cancelled.clone(),
            progress: Arc::new(move |value, total, message| reporter.progress(value, total, message)),
            client: caller.client.clone(),
            key: caller.key.clone(),
            link: Link(Some(connection.clone())),
        };
        Ok((connection, cx))
    }

    fn input_required(&self, connection: &Connection, method: &str, params: &Map<String, Value>, questions: &[crate::InputRequest]) -> Value {
        let requests: Map<String, Value> = questions.iter().map(|q| (q.key.clone(), q.message())).collect();
        let state = self.signer.seal(&call_digest(method, params), &connection.used.lock());
        json!({"resultType": "input_required", "inputRequests": requests, "requestState": state})
    }

    fn get_prompt(self: &Arc<Self>, flight: &Arc<Flight>, caller: &Arc<Caller>, params: Map<String, Value>) -> Result<Option<Value>, Fault> {
        let name = required(&params, "name")?;
        let prompts = self.host.prompts();
        let prompt = prompts.iter().find(|p| p.name == name).ok_or_else(|| Fault::params(format!("Unknown prompt: {}", clip(name, 128))))?;
        let mut arguments = match params.get("arguments") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => return Err(Fault::params("arguments must be an object")),
        };
        arguments.retain(|_, value| !value.is_null());
        if let Some((key, _)) = arguments.iter().find(|(_, value)| !value.is_string()) {
            return Err(Fault::params(format!("The prompt argument `{}` must be a string", clip(key, 100))));
        }
        if let Some(missing) = prompt.arguments.iter().find(|a| a.required && !arguments.contains_key(&a.name)) {
            return Err(Fault::params(format!("The prompt {name} needs the argument `{}`: {}", missing.name, missing.description)));
        }
        let (connection, cx) = self.connect(flight, caller, "prompts/get", &params)?;
        let messages = match self.host.prompt_content(name, &Value::Object(arguments), &cx) {
            Ok(messages) => messages,
            Err(text) => match connection.take_interrupt(&text) {
                Some(Interrupt::Ask(questions)) => return Ok(Some(self.input_required(&connection, "prompts/get", &params, &questions))),
                Some(Interrupt::Refuse(fault)) => return Err(fault),
                None => return Err(Fault::params(text)),
            },
        };
        let messages: Vec<Value> = messages.iter().map(|(role, content)| json!({"role": role, "content": wire::content(content, caller.version)})).collect();
        let mut result = json!({ "messages": messages });
        if !prompt.description.is_empty() {
            result["description"] = prompt.description.as_str().into();
        }
        Ok(Some(result))
    }

    fn complete(&self, params: &Map<String, Value>) -> Result<Value, Fault> {
        let reference = params.get("ref").ok_or_else(|| Fault::params("ref is missing"))?;
        let field = |name: &str| reference.get(name).and_then(Value::as_str).ok_or_else(|| Fault::params(format!("ref.{name} must be a string")));
        let target = match reference.get("type").and_then(Value::as_str) {
            Some("ref/prompt") => {
                let name = field("name")?;
                if !self.host.prompts().iter().any(|p| p.name == name) {
                    return Err(Fault::params(format!("Unknown prompt: {}", clip(name, 128))));
                }
                name
            }
            Some("ref/resource") => {
                let uri = field("uri")?;
                if !self.host.resource_templates().iter().any(|t| t.uri_template == uri) && !self.host.resources().iter().any(|r| r.uri == uri) {
                    return Err(Fault::params("Unknown resource template").with(json!({"uri": uri})));
                }
                uri
            }
            _ => return Err(Fault::params("ref.type must be \"ref/prompt\" or \"ref/resource\"")),
        };
        let argument = |key: &str| {
            let value = params.get("argument").and_then(|a| a.get(key)).and_then(Value::as_str);
            value.ok_or_else(|| Fault::params(format!("argument.{key} must be a string")))
        };
        let chosen = params.get("context").and_then(|c| c.get("arguments")).filter(|a| a.is_object()).cloned().unwrap_or_else(|| json!({}));
        let mut values = self.host.complete_in(target, argument("name")?, argument("value")?, &chosen);
        let total = values.len();
        values.truncate(MAX_COMPLETIONS);
        Ok(json!({"completion": {"values": values, "total": total, "hasMore": total > MAX_COMPLETIONS}}))
    }

    fn listen(&self, flight: &Arc<Flight>, caller: &Caller, params: &Map<String, Value>) -> Result<(), Fault> {
        let Some(filter) = params.get("notifications").and_then(Value::as_object) else {
            return Err(Fault::params("notifications must be an object that names what to listen to"));
        };
        let texts = |key: &str| match filter.get(key) {
            None | Some(Value::Null) => Ok(vec![]),
            Some(Value::Array(items)) if items.iter().all(Value::is_string) => Ok(items.iter().filter_map(Value::as_str).map(str::to_owned).collect()),
            Some(_) => Err(Fault::params(format!("notifications.{key} must be a list of strings"))),
        };
        let mut changes = HashSet::new();
        let kinds = [
            ("toolsListChanged", self.features.tools, Change::Tools),
            ("promptsListChanged", self.features.prompts, Change::Prompts),
            ("resourcesListChanged", self.features.resources, Change::Resources),
        ];
        for (key, offered, change) in kinds {
            match filter.get(key) {
                Some(Value::Bool(true)) if offered => drop(changes.insert(change)),
                None | Some(Value::Bool(_) | Value::Null) => {}
                Some(_) => return Err(Fault::params(format!("notifications.{key} must be true or false"))),
            }
        }
        let uris = texts("resourceSubscriptions")?;
        if self.features.resources {
            changes.extend(uris.into_iter().map(Change::Updated));
        }
        let mut tasks: HashSet<String> = texts("taskIds")?.into_iter().collect();
        if filter.get("taskIds").is_some_and(|t| !t.is_null()) {
            self.require_tasks(caller)?;
        }
        tasks.retain(|id| self.tasks.knows(id));
        self.hub.listen(flight.clone(), changes, tasks);
        Ok(())
    }

    fn require_tasks(&self, caller: &Caller) -> Result<(), Fault> {
        let wanted = json!({"extensions": {TASKS: {}}});
        if caller.supports(&wanted) { Ok(()) } else { Err(Fault::missing_capability(wanted)) }
    }

    fn task(&self, caller: &Caller, method: &str, params: &Map<String, Value>) -> Result<Value, Fault> {
        self.require_tasks(caller)?;
        let task = self.tasks.find(params)?;
        match method {
            "tasks/get" => return Ok(Value::Object(task.describe())),
            "tasks/cancel" => self.tasks.cancel(&task),
            _ => match params.get("inputResponses") {
                Some(Value::Object(responses)) => self.tasks.update(&task, responses),
                _ => return Err(Fault::params("inputResponses must be an object")),
            },
        }
        Ok(json!({}))
    }
}

fn required<'a>(params: &'a Map<String, Value>, key: &str) -> Result<&'a str, Fault> {
    match params.get(key) {
        Some(Value::String(text)) => Ok(text),
        Some(_) => Err(Fault::params(format!("{key} must be a string"))),
        None => Err(Fault::params(format!("{key} is missing"))),
    }
}

fn broken(what: &str) -> Fault {
    Fault::new(INTERNAL, format!("The server failed while it handled {}. Its log has the details", clip(what, 128)))
}

/// A mistake in a host, so it only shows up in the log of a debug build.
fn check_output(tool: &Tool, result: &ToolResult) {
    let Some(schema) = tool.output_schema.as_ref().filter(|_| !result.is_error) else { return };
    let problem = match &result.structured {
        Some(value) => schema::validate(schema, value).err(),
        None => Some("the tool has an output schema but gave no structured result".into()),
    };
    if let Some(problem) = problem {
        eprintln!("vv-mcp: the result of {} does not fit its output schema: {problem}", tool.name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caller(version: Version, capabilities: Value) -> Caller {
        Caller { version, capabilities, client: None, key: None, log_level: None, session: None }
    }

    #[test]
    fn capabilities_by_revision_and_mode() {
        let (form, url) = (json!({"elicitation": {"form": {}}}), json!({"elicitation": {"url": {}}}));
        let can = |v, c: &Value, r: &Value| caller(v, c.clone()).supports(r);
        let plain = json!({"elicitation": {}});
        assert!(can(Version::V2026_07, &plain, &form) && !can(Version::V2026_07, &plain, &url));
        assert!(can(Version::V2026_07, &url, &url) && !can(Version::V2026_07, &url, &form));
        assert!(can(Version::V2025_06, &url, &form) && !can(Version::V2025_06, &url, &url));
        assert!(!can(Version::V2025_03, &plain, &form));
        assert!(!can(Version::V2026_07, &json!({}), &form) && can(Version::V2026_07, &json!({}), &json!({})));
        let tasks = json!({"extensions": {TASKS: {}}});
        assert!(can(Version::V2026_07, &tasks, &tasks) && !can(Version::V2026_07, &json!({"extensions": {}}), &tasks));
        assert!(!can(Version::V2026_07, &json!({"sampling": true}), &json!({"sampling": {}})));
    }

    #[test]
    fn a_finished_or_cancelled_flight_is_silent() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let make = || {
            let sent = sent.clone();
            Flight::new(json!(1), Ending::Silent, Box::new(move |message, last| sent.lock().push((message, last))))
        };
        let flight = make();
        assert!(flight.interim(json!("a")));
        flight.finish(json!("b"));
        flight.finish(json!("c"));
        assert!(!flight.interim(json!("d")));
        assert_eq!(*sent.lock(), [(json!("a"), false), (json!("b"), true)]);
        sent.lock().clear();
        let flight = make();
        flight.cancel();
        flight.finish(json!("e"));
        assert!(sent.lock().is_empty() && flight.cancelled.load(Ordering::Relaxed));
    }

    #[test]
    fn modern_metadata() {
        let read = |meta: Value| modern_caller(json!({ "_meta": meta }).as_object().unwrap());
        let caller = read(json!({META_VERSION: MODERN, META_CAPABILITIES: {}, META_CLIENT: {"name": "a", "version": "1"}, META_LOG_LEVEL: "info"}));
        let caller = caller.ok().unwrap();
        assert_eq!((caller.client, caller.log_level), (Some(("a".into(), "1".into())), Some(1)));
        assert!(read(json!({META_VERSION: MODERN, META_CAPABILITIES: {}})).is_ok(), "client info is optional");
        let fault = |meta: Value| read(meta).err().unwrap();
        assert_eq!(fault(json!({META_VERSION: MODERN})).code, INVALID_PARAMS);
        assert_eq!(fault(json!({META_VERSION: 3, META_CAPABILITIES: {}})).code, INVALID_PARAMS);
        let old = fault(json!({META_VERSION: "1900-01-01"}));
        assert_eq!((old.code, old.data), (UNSUPPORTED_VERSION, Some(json!({"supported": [MODERN], "requested": "1900-01-01"}))));
        let none = no_metadata(&Map::new()).message;
        assert!(none.contains(META_VERSION) && none.contains(META_CAPABILITIES) && none.contains("initialize"));
    }
}
