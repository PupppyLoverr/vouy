//! The server that an agent host starts and talks to over standard input and
//! output, one JSON-RPC message on each line (Model Context Protocol).

use crate::api::{self, Context, Reply, Session};
use crate::endpoint::{self, MAX_MESSAGE, Pending, Unheard};
use crate::error::{ApiError, Code};
use crate::fields::short;
use crate::grants::{keys_dir, read_key};
use crate::tools;
use core_model::config::Config;
use core_model::store::Writer;
use core_model::workspace::OpenError;
use core_model::{Id, Workspace, brand};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The newest one first.
const PROTOCOLS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const MAX_WAITING: usize = 64;
const LOCK_LOOK: Duration = Duration::from_millis(25);
const LAST_ANSWERS: Duration = Duration::from_millis(1200);
const LAST_WORK: Duration = Duration::from_secs(10);

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const NO_METHOD: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

#[derive(Clone, Debug)]
pub struct Options {
    pub workspace: PathBuf,
    /// The folder with the settings and the secrets of the agents.
    pub config_dir: PathBuf,
    /// Without one, only the status can be read.
    pub grant: Option<Id>,
}

struct Pace {
    /// For another process to let go of the workspace.
    lock: Duration,
    /// Between two signs of life while a person decides.
    progress: Duration,
    person: Duration,
}

/// A host gives up after ten minutes, and it should hear a reason before that.
const PACE: Pace =
    Pace { lock: Duration::from_secs(5), progress: Duration::from_secs(15), person: Duration::from_secs(9 * 60) };

/// Serves until standard input ends. Returns the exit code.
pub fn run(options: Options) -> i32 {
    serve(options, PACE, std::io::stdin(), std::io::stdout())
}

enum Event {
    Line(Vec<u8>),
    TooLong,
}

struct Call {
    id: Value,
    tool: String,
    args: Value,
    progress: Option<Value>,
    cancelled: Arc<AtomicBool>,
}

struct Running {
    cancelled: Arc<AtomicBool>,
    /// The app has it, so the answer may depend on a person.
    with_app: bool,
}

struct Desk {
    options: Options,
    pace: Pace,
    out: Mutex<Box<dyn Write + Send>>,
    out_is_closed: AtomicBool,
    running: Mutex<HashMap<String, Running>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn serve(options: Options, pace: Pace, input: impl Read + Send + 'static, output: impl Write + Send + 'static) -> i32 {
    let desk = Arc::new(Desk {
        options,
        pace,
        out: Mutex::new(Box::new(output)),
        out_is_closed: AtomicBool::new(false),
        running: Mutex::default(),
    });
    let (lines, events) = sync_channel(MAX_WAITING);
    let (calls, queue) = channel();
    let worker = desk.clone();
    let started = std::thread::Builder::new()
        .name("input".into())
        .spawn(move || {
            read_lines(BufReader::new(input), |event| lines.send(event).is_ok());
        })
        .and_then(|_| std::thread::Builder::new().name("calls".into()).spawn(move || worker.work(&queue)));
    if let Err(error) = started {
        let _ = writeln!(std::io::stderr(), "{}: could not start: {error}", brand::SLUG);
        return 1;
    }
    for event in events {
        match event {
            Event::Line(line) => desk.hear(&line, &calls),
            Event::TooLong => {
                let text = format!("A message can have at most {} MiB.", MAX_MESSAGE / 1024 / 1024);
                desk.refuse(&Value::Null, INVALID_REQUEST, &text);
            }
        }
        if desk.out_is_closed.load(Ordering::Relaxed) {
            return 1;
        }
    }
    drop(calls);
    desk.finish();
    0
}

fn read_lines(mut input: impl BufRead, mut tell: impl FnMut(Event) -> bool) {
    let mut line: Vec<u8> = Vec::new();
    let mut skipping = false;
    loop {
        let (used, ended) = match input.fill_buf() {
            Ok([]) => break,
            Ok(bytes) => {
                let end = bytes.iter().position(|b| *b == b'\n');
                if !skipping {
                    line.extend_from_slice(&bytes[..end.unwrap_or(bytes.len())]);
                }
                (end.map_or(bytes.len(), |at| at + 1), end.is_some())
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        input.consume(used);
        if line.len() > MAX_MESSAGE {
            (line, skipping) = (Vec::new(), true);
            if !tell(Event::TooLong) {
                return;
            }
        }
        if ended {
            if !skipping && !tell(Event::Line(std::mem::take(&mut line))) {
                return;
            }
            skipping = false;
        }
    }
    if !line.is_empty() {
        tell(Event::Line(line));
    }
}

impl Desk {
    fn write(&self, message: &Value) {
        let line = format!("{message}\n");
        let mut out = lock(&self.out);
        if out.write_all(line.as_bytes()).and_then(|()| out.flush()).is_err() {
            self.out_is_closed.store(true, Ordering::Relaxed);
        }
    }

    fn respond(&self, id: &Value, result: Value) {
        self.write(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn refuse(&self, id: &Value, code: i64, message: &str) {
        self.write(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
    }

    fn hear(&self, line: &[u8], calls: &Sender<Call>) {
        if line.iter().all(u8::is_ascii_whitespace) {
            return;
        }
        let Ok(message) = serde_json::from_slice::<Value>(line) else {
            return self.refuse(&Value::Null, PARSE_ERROR, "This line is not JSON.");
        };
        let id = &message["id"];
        let Some(method) = message["method"].as_str() else {
            let is_answer = message["result"].is_object() || message["error"].is_object();
            if !is_answer {
                self.refuse(&Value::Null, INVALID_REQUEST, "This is not a request.");
            }
            return;
        };
        if message.get("id").is_none() {
            if method == "notifications/cancelled" {
                self.cancel(&message["params"]["requestId"]);
            }
            return;
        }
        if !id.is_string() && !id.is_number() {
            return self.refuse(&Value::Null, INVALID_REQUEST, "The id of a request must be a text or a number.");
        }
        match method {
            "initialize" => self.respond(id, introduction(message["params"]["protocolVersion"].as_str())),
            "ping" => self.respond(id, json!({})),
            "tools/list" => self.respond(id, json!({"tools": tools::definitions()})),
            "tools/call" => self.queue(id, &message["params"], calls),
            _ => self.refuse(id, NO_METHOD, &format!("There is no method {} here.", short(method))),
        }
    }

    fn queue(&self, id: &Value, params: &Value, calls: &Sender<Call>) {
        let tool = params["name"].as_str().unwrap_or("");
        if tools::find(tool).is_none() {
            return self.refuse(id, INVALID_PARAMS, &format!("Unknown tool: {}", short(tool)));
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let progress = Some(params["_meta"]["progressToken"].clone()).filter(|t| t.is_string() || t.is_number());
        let (tool, args) = (tool.to_string(), params["arguments"].clone());
        let call = Call { id: id.clone(), tool, args, progress, cancelled: cancelled.clone() };
        let mut running = lock(&self.running);
        if running.contains_key(&id.to_string()) {
            drop(running);
            // Without the id, because the answer would look like that of the first call.
            return self.refuse(&Value::Null, INVALID_REQUEST, "A call with the same id has no answer yet.");
        }
        if running.len() >= MAX_WAITING {
            drop(running);
            let text = "Too many calls are waiting already. Wait for their answers first.";
            return self.respond(id, result(Reply::Failed(ApiError::new(Code::Busy, text))));
        }
        running.insert(id.to_string(), Running { cancelled, with_app: false });
        drop(running);
        let _ = calls.send(call);
    }

    fn cancel(&self, id: &Value) {
        if let Some(call) = lock(&self.running).get(&id.to_string()) {
            call.cancelled.store(true, Ordering::Relaxed);
        }
    }

    /// A call that was cancelled gets no answer.
    fn answer(&self, call: &Call, reply: Reply) {
        let known = lock(&self.running).remove(&call.id.to_string()).is_some();
        if known && !call.cancelled.load(Ordering::Relaxed) {
            self.respond(&call.id, result(reply));
        }
    }

    /// The host is gone. Work that has begun is finished, and nobody is asked
    /// any more.
    fn finish(&self) {
        let since = Instant::now();
        loop {
            {
                let running = lock(&self.running);
                let work = running.values().any(|c| !c.with_app);
                let patience = if work { LAST_WORK } else { LAST_ANSWERS };
                if running.is_empty() || since.elapsed() > patience {
                    running.values().for_each(|c| c.cancelled.store(true, Ordering::Relaxed));
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    // Tools

    /// Runs the calls in the order they came. The workspace is open only while
    /// there is work, so that the app and other agents get their turn.
    fn work(self: Arc<Self>, calls: &Receiver<Call>) {
        let mut open: Option<Workspace> = None;
        loop {
            let call = match calls.try_recv() {
                Ok(call) => call,
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => {
                    open = None;
                    match calls.recv() {
                        Ok(call) => call,
                        Err(_) => return,
                    }
                }
            };
            if call.cancelled.load(Ordering::Relaxed) {
                self.answer(&call, Reply::Done(Value::Null));
                continue;
            }
            match self.carry_out(&call, &mut open) {
                Way::Answered(reply) => self.answer(&call, reply),
                Way::WithApp(pending) => self.clone().wait_for_app(call, pending),
            }
        }
    }

    fn session(&self) -> Session {
        let grant = self.options.grant.as_ref();
        let secret = grant.and_then(|id| read_key(&keys_dir(&self.options.config_dir), id)).unwrap_or_default();
        Session { grant: grant.map(Id::to_string).unwrap_or_default(), secret }
    }

    fn carry_out(&self, call: &Call, open: &mut Option<Workspace>) -> Way {
        let failed = |error| Way::Answered(Reply::Failed(error));
        let root = &self.options.workspace;
        let args = match api::prepare(&call.tool, call.args.clone()) {
            Ok(_) if call.args.is_null() => json!({}),
            Ok(_) => call.args.clone(),
            Err(error) => return failed(error),
        };
        let asks_status = call.tool == "get_status";
        if !Config::load(&self.options.config_dir.join("config.json")).agents_enabled {
            let text = format!("Agents are turned off in the settings of {}. A person can turn them on.", brand::NAME);
            if !asks_status {
                return failed(ApiError::unavailable(text));
            }
            let Reply::Done(mut status) = api::status(root, &Session::default(), false) else {
                return failed(ApiError::unavailable(text));
            };
            status["hint"] = json!(text);
            return Way::Answered(Reply::Done(status));
        }
        let session = self.session();
        let until = Instant::now() + self.pace.lock;
        while open.is_none() {
            let may_wait = Instant::now() < until && !call.cancelled.load(Ordering::Relaxed);
            match endpoint::ask(root, &session, &call.tool, &args) {
                Ok(pending) => return Way::WithApp(pending),
                Err(Unheard::Refused(error)) if error.code == Code::Busy && may_wait => {
                    std::thread::sleep(LOCK_LOOK);
                    continue;
                }
                Err(Unheard::Refused(error)) => return failed(error),
                Err(Unheard::Dead | Unheard::Silent) => {}
            }
            if !root.join("workspace.json").is_file() {
                let text = format!(
                    "There is no {} workspace in {}. Open {} once, then try again.",
                    brand::NAME,
                    root.display(),
                    brand::NAME
                );
                return failed(ApiError::unavailable(text));
            }
            if asks_status {
                return Way::Answered(api::status(root, &session, false));
            }
            match Workspace::open(root, Writer::inline()) {
                Ok(ws) => *open = Some(ws),
                Err(OpenError::Busy) if may_wait => std::thread::sleep(LOCK_LOOK),
                Err(OpenError::Busy) => {
                    let text = format!(
                        "{} has this workspace open but does not answer agents. Turn agents on in its settings or \
                         close it, then try again.",
                        brand::NAME
                    );
                    return failed(ApiError::unavailable(text));
                }
                Err(problem) => return failed(ApiError::unavailable(problem.to_string())),
            }
        }
        match open {
            Some(ws) => Way::Answered(api::call(ws, &session, &Context::default(), &call.tool, args).without_person()),
            None => failed(ApiError::unavailable("The workspace could not be opened.")),
        }
    }

    fn wait_for_app(self: Arc<Self>, call: Call, pending: Pending) {
        if let Some(running) = lock(&self.running).get_mut(&call.id.to_string()) {
            running.with_app = true;
        }
        let desk = self.clone();
        let wait = move || {
            let since = Instant::now();
            let mut told = 0;
            let reply = pending.wait(|| {
                if call.cancelled.load(Ordering::Relaxed) {
                    return false;
                }
                if since.elapsed() >= self.pace.progress * (told + 1) {
                    told += 1;
                    self.tell_progress(&call, told);
                }
                since.elapsed() < self.pace.person
            });
            let nobody = || {
                let text = format!("Nobody answered in {} for a long time, so nothing was changed.", brand::NAME);
                Reply::Failed(ApiError::unavailable(text))
            };
            self.answer(&call, reply.unwrap_or_else(nobody));
        };
        if std::thread::Builder::new().name("waiting".into()).spawn(wait).is_err() {
            // The call went with the thread that could not start, and with it the connection.
            desk.out_is_closed.store(true, Ordering::Relaxed);
        }
    }

    fn tell_progress(&self, call: &Call, step: u32) {
        if let Some(token) = &call.progress {
            let message = format!("Waiting for an answer in {}.", brand::NAME);
            let params = json!({"progressToken": token, "progress": step, "message": message});
            self.write(&json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": params}));
        }
    }
}

enum Way {
    Answered(Reply),
    WithApp(Pending),
}

fn introduction(wanted: Option<&str>) -> Value {
    let protocol = PROTOCOLS.into_iter().find(|p| Some(*p) == wanted).unwrap_or(PROTOCOLS[0]);
    let instructions = format!(
        "{} is a workspace on this computer with canvases, mind maps, notes, documents, tasks and a calendar. Call \
         get_status first to see what you may do. Read a canvas before you change it, and put changes that belong \
         together into one call.",
        brand::NAME
    );
    json!({
        "protocolVersion": protocol,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": brand::SLUG, "title": brand::NAME, "version": brand::VERSION},
        "instructions": instructions,
    })
}

fn result(reply: Reply) -> Value {
    let (value, failed) = match reply.without_person() {
        Reply::Done(value) => (value, false),
        Reply::Failed(error) => (json!({"error": error}), true),
        Reply::Ask(_) => (json!({}), true),
    };
    json!({
        "content": [{"type": "text", "text": value.to_string()}],
        "structuredContent": value,
        "isError": failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grants::{Access, Canvases, Grants, Level};
    use crate::testing::{App, Person, everything, open, scratch};
    use core_model::canvas::Info;
    use std::io::{PipeReader, PipeWriter, pipe};
    use std::path::Path;
    use std::thread::JoinHandle;

    const QUICK: Pace = Pace {
        lock: Duration::from_millis(400),
        progress: Duration::from_millis(250),
        person: Duration::from_secs(20),
    };
    const SLOW_LOCK: Pace = Pace { lock: Duration::from_secs(20), ..QUICK };

    /// An agent host that has started the server.
    struct Host {
        input: Option<PipeWriter>,
        output: BufReader<PipeReader>,
        server: Option<JoinHandle<i32>>,
        next: u64,
    }

    impl Host {
        fn start(options: Options, pace: Pace) -> Self {
            let (theirs, input) = pipe().unwrap();
            let (output, ours) = pipe().unwrap();
            let server = std::thread::spawn(move || serve(options, pace, theirs, ours));
            Self { input: Some(input), output: BufReader::new(output), server: Some(server), next: 0 }
        }

        fn raw(&mut self, bytes: &[u8]) {
            self.input.as_mut().unwrap().write_all(bytes).unwrap();
        }

        fn send(&mut self, message: &Value) {
            self.raw(format!("{message}\n").as_bytes());
        }

        fn hear(&mut self) -> Value {
            let mut line = String::new();
            self.output.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        }

        fn request(&mut self, method: &str, params: Value) -> u64 {
            self.next += 1;
            self.send(&json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}));
            self.next
        }

        fn ask(&mut self, method: &str, params: Value) -> Value {
            let id = self.request(method, params);
            let answer = self.hear();
            assert_eq!((&answer["jsonrpc"], &answer["id"]), (&json!("2.0"), &json!(id)), "{answer}");
            answer
        }

        fn begin(&mut self, tool: &str, args: Value) -> u64 {
            self.request("tools/call", json!({"name": tool, "arguments": args}))
        }

        fn call(&mut self, tool: &str, args: Value) -> (bool, Value) {
            let answer = self.ask("tools/call", json!({"name": tool, "arguments": args}));
            content(&answer)
        }

        fn ok(&mut self, tool: &str, args: Value) -> Value {
            let (failed, value) = self.call(tool, args);
            assert!(!failed, "{value}");
            value
        }

        fn fails(&mut self, tool: &str, args: Value) -> Value {
            let (failed, value) = self.call(tool, args);
            assert!(failed, "{value}");
            value["error"].clone()
        }

        fn end(mut self) -> i32 {
            drop(self.input.take());
            let code = self.server.take().unwrap().join().unwrap();
            let mut rest = String::new();
            self.output.read_to_string(&mut rest).unwrap();
            assert_eq!(rest, "");
            code
        }
    }

    fn content(answer: &Value) -> (bool, Value) {
        let result = &answer["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{answer}"));
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), result["structuredContent"]);
        (result["isError"].as_bool().unwrap(), result["structuredContent"].clone())
    }

    /// A workspace with one canvas, and an agent that may use it.
    fn room(name: &str, access: Access) -> (Options, Id) {
        let dir = scratch(name);
        let canvas = open(&dir).boards.create(Info::new("Plan"));
        let config_dir = scratch("config");
        Config { agents_enabled: true, ..Config::default() }.save(&config_dir.join("config.json")).unwrap();
        let grant = Grants::of(&dir).add("Vouy", access, &keys_dir(&config_dir)).unwrap();
        (Options { workspace: dir, config_dir, grant: Some(grant.id) }, canvas)
    }

    fn sticky(canvas: &Id, text: &str) -> Value {
        json!({"canvas": canvas, "ops": [{"op": "add", "type": "sticky", "id": "$a", "text": text}]})
    }

    fn texts(dir: &Path, canvas: &Id) -> Vec<String> {
        let mut ws = open(dir);
        let mut texts: Vec<_> = ws.boards.open(canvas, &mut Vec::new()).unwrap().nodes().map(|n| n.title()).collect();
        texts.sort();
        texts
    }

    #[test]
    fn the_handshake_of_vouy_works() {
        let (options, canvas) = room("mcp-handshake", everything());
        let mut host = Host::start(options, QUICK);
        let answer = host.ask("server/discover", json!({"protocolVersion": "2026-07-28"}));
        assert_eq!(answer["error"]["code"], NO_METHOD);
        let info = json!({"name": "vouy", "version": "0.0.20"});
        let hello = json!({"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": info});
        let answer = host.ask("initialize", hello);
        assert_eq!(answer["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(answer["result"]["capabilities"], json!({"tools": {"listChanged": false}}));
        assert_eq!(answer["result"]["serverInfo"]["name"], "aevora");
        host.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        let answer = host.ask("tools/list", json!({}));
        assert_eq!(answer["result"]["tools"].as_array().unwrap().len(), 10);
        let params = json!({"name": "list_canvases", "arguments": {}, "_meta": {"progressToken": 7}});
        let answer = host.ask("tools/call", params);
        assert_eq!(content(&answer).1["canvases"][0]["id"], json!(canvas));
        assert_eq!(host.end(), 0);
    }

    #[test]
    fn every_known_protocol_is_echoed_and_an_unknown_one_gets_the_newest() {
        let mut host = Host::start(room("mcp-protocol", everything()).0, QUICK);
        for (asked, given) in [
            ("2025-11-25", "2025-11-25"),
            ("2025-06-18", "2025-06-18"),
            ("2025-03-26", "2025-03-26"),
            ("2024-11-05", "2025-11-25"),
            ("2031-01-01", "2025-11-25"),
        ] {
            assert_eq!(host.ask("initialize", json!({"protocolVersion": asked}))["result"]["protocolVersion"], given);
        }
        assert_eq!(host.ask("initialize", json!(null))["result"]["protocolVersion"], "2025-11-25");
        host.end();
    }

    #[test]
    fn a_change_is_made_and_kept_while_the_app_is_closed() {
        let (options, canvas) = room("mcp-headless", everything());
        let dir = options.workspace.clone();
        let mut host = Host::start(options, QUICK);
        assert_eq!(host.ok("get_status", json!({}))["app_open"], false);
        let done = host.ok("apply_canvas_changes", sticky(&canvas, "Milk"));
        // Nothing stays locked between two calls.
        assert_eq!(texts(&dir, &canvas), ["Milk"]);
        let read = host.ok("get_canvas", json!({"canvas": canvas}));
        assert_eq!(read["objects"][0]["id"], done["ids"]["$a"]);
        host.ok("undo_canvas_changes", json!({"canvas": canvas, "tx": done["tx"]}));
        assert!(texts(&dir, &canvas).is_empty());
        assert_eq!(host.end(), 0);
    }

    #[test]
    fn mistakes_come_back_as_plain_errors() {
        let (options, canvas) = room("mcp-mistakes", Access { may_delete: false, ..everything() });
        let mut host = Host::start(options, QUICK);
        let unknown = json!({"canvas": canvas, "ops": [{"op": "add", "type": "card", "colour": "red"}]});
        let error = host.fails("apply_canvas_changes", unknown);
        assert_eq!((&error["code"], &error["operation"]), (&json!("invalid"), &json!(0)));
        assert!(error["message"].as_str().unwrap().contains("colour"), "{error}");
        assert_eq!(host.fails("get_canvas", json!({"canvas": "c_none"}))["code"], "not_found");
        assert_eq!(host.fails("get_status", json!({"api_version": 9}))["code"], "unsupported_version");
        assert_eq!(host.fails("get_status", json!([1]))["code"], "invalid");
        let id = host.ok("apply_canvas_changes", sticky(&canvas, "Milk"))["ids"]["$a"].clone();
        let error = host.fails("delete_canvas_objects", json!({"canvas": canvas, "ids": [id]}));
        assert_eq!(error["code"], "approval_required");
        let answer = host.ask("tools/call", json!({"name": "run_command", "arguments": {}}));
        assert_eq!(answer["error"]["code"], INVALID_PARAMS);
        let answer = host.ask("tools/call", json!(null));
        assert_eq!(answer["error"]["code"], INVALID_PARAMS);
        assert_eq!(host.end(), 0);
    }

    #[test]
    fn garbage_half_lines_and_huge_ones_do_no_harm() {
        let (options, _) = room("mcp-garbage", everything());
        let mut host = Host::start(options, QUICK);
        let bad: [(&[u8], i64); 7] = [
            (b"{\n", PARSE_ERROR),
            (b"\xff\xfe\x00\n", PARSE_ERROR),
            (b"hello there\n", PARSE_ERROR),
            (b"[]\n", INVALID_REQUEST),
            (b"5\n", INVALID_REQUEST),
            (b"{\"id\": 1}\n", INVALID_REQUEST),
            (b"{\"id\": {\"a\": 1}, \"method\": \"ping\"}\n", INVALID_REQUEST),
        ];
        for (bytes, code) in bad {
            host.raw(bytes);
            let answer = host.hear();
            assert_eq!((&answer["id"], &answer["error"]["code"]), (&Value::Null, &json!(code)), "{answer}");
        }
        let deep = format!("{}{}\n", "[".repeat(100_000), "]".repeat(100_000));
        host.raw(deep.as_bytes());
        assert_eq!(host.hear()["error"]["code"], PARSE_ERROR);
        // Neither blank lines, answers nor unknown notifications get an answer.
        host.raw(b"\n  \r\n{\"id\": 9, \"result\": {}}\n{\"method\": \"notifications/new\"}\n");
        host.raw(&vec![b'x'; 2 * MAX_MESSAGE + 5]);
        assert_eq!(host.hear()["error"]["code"], INVALID_REQUEST);
        host.raw(b"the end of the long line\n{\"id\": \"half\", ");
        host.raw(b"\"method\": \"ping\"}\r\n");
        assert_eq!(host.hear(), json!({"jsonrpc": "2.0", "id": "half", "result": {}}));
        assert_eq!(host.end(), 0);
    }

    #[test]
    fn a_host_that_leaves_ends_the_server_after_the_work_is_done() {
        let (options, canvas) = room("mcp-leaves", everything());
        let dir = options.workspace.clone();
        let mut host = Host::start(options.clone(), QUICK);
        host.begin("apply_canvas_changes", sticky(&canvas, "Last"));
        drop(host.input.take());
        assert_eq!(host.server.take().unwrap().join().unwrap(), 0);
        assert!(!content(&host.hear()).0);
        assert_eq!(texts(&dir, &canvas), ["Last"]);

        // Nobody reads the answers any more.
        let (theirs, mut input) = pipe().unwrap();
        let (output, ours) = pipe().unwrap();
        drop(output);
        let server = std::thread::spawn(move || serve(options, QUICK, theirs, ours));
        input.write_all(b"{\"id\": 1, \"method\": \"ping\"}\n").unwrap();
        assert_eq!(server.join().unwrap(), 1);
    }

    #[test]
    fn calls_go_to_the_open_app_and_go_on_after_it_closed() {
        let (options, canvas) = room("mcp-app", Access { may_delete: false, ..everything() });
        let dir = options.workspace.clone();
        let app = App::start(&dir, Person::Allows, Context { selected: vec![], ..Context::default() });
        let mut host = Host::start(options, QUICK);
        assert_eq!(host.ok("get_status", json!({}))["app_open"], true);
        let id = host.ok("apply_canvas_changes", sticky(&canvas, "Milk"))["ids"]["$a"].clone();
        host.ok("delete_canvas_objects", json!({"canvas": canvas, "ids": [id]}));
        assert!(host.ok("get_canvas", json!({"canvas": canvas}))["objects"].as_array().unwrap().is_empty());
        app.close();
        assert_eq!(host.ok("get_status", json!({}))["app_open"], false);
        host.ok("apply_canvas_changes", sticky(&canvas, "Bread"));
        assert_eq!(texts(&dir, &canvas), ["Bread"]);
        let app = App::start(&dir, Person::Declines, Context::default());
        let read = host.ok("get_canvas", json!({"canvas": canvas}));
        let error = host.fails("delete_canvas_objects", json!({"canvas": canvas, "ids": [read["objects"][0]["id"]]}));
        assert_eq!(error["code"], "declined");
        app.close();
        assert_eq!(host.end(), 0);
    }

    #[test]
    fn a_question_that_waits_blocks_nothing_and_can_be_cancelled() {
        let (options, canvas) = room("mcp-waits", Access { may_delete: false, ..everything() });
        let app = App::start(&options.workspace, Person::Away, Context::default());
        let mut host = Host::start(options, QUICK);
        let id = host.ok("apply_canvas_changes", sticky(&canvas, "Milk"))["ids"]["$a"].clone();
        let delete = json!({"name": "delete_canvas_objects", "arguments": {"canvas": canvas, "ids": [id]},
            "_meta": {"progressToken": "p"}});
        let waiting = host.request("tools/call", delete);
        for step in 1..=2 {
            let note = host.hear();
            assert_eq!(note["method"], "notifications/progress");
            assert_eq!((&note["params"]["progressToken"], &note["params"]["progress"]), (&json!("p"), &json!(step)));
        }
        host.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": waiting}}));
        // The next answers are those of the next requests, so the cancelled call got none.
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(host.ask("ping", json!({}))["result"], json!({}));
        assert_eq!(host.ok("get_canvas", json!({"canvas": canvas}))["objects"].as_array().unwrap().len(), 1);
        let since = Instant::now();
        host.begin("delete_canvas_objects", json!({"canvas": canvas, "ids": [id]}));
        assert_eq!(host.end(), 0);
        assert!(since.elapsed() < Duration::from_secs(4), "{:?}", since.elapsed());
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!(app.close(), 2);
    }

    #[test]
    fn many_calls_at_once_all_get_an_answer() {
        let (options, canvas) = room("mcp-many", everything());
        let dir = options.workspace.clone();
        let app = App::start(&dir, Person::Allows, Context::default());
        let mut host = Host::start(options, SLOW_LOCK);
        let mut asked: Vec<u64> =
            (0..40).map(|i| host.begin("apply_canvas_changes", sticky(&canvas, &i.to_string()))).collect();
        while !asked.is_empty() {
            let answer = host.hear();
            assert!(!content(&answer).0, "{answer}");
            asked.retain(|id| answer["id"] != *id);
        }
        app.close();
        assert_eq!(texts(&dir, &canvas).len(), 40);
        host.end();
    }

    #[test]
    fn two_servers_share_one_closed_workspace() {
        let (options, canvas) = room("mcp-two", everything());
        let dir = options.workspace.clone();
        let threads: Vec<_> = (0..2)
            .map(|n| {
                let (options, canvas) = (options.clone(), canvas.clone());
                std::thread::spawn(move || {
                    let mut host = Host::start(options, SLOW_LOCK);
                    for i in 0..10 {
                        host.ok("apply_canvas_changes", sticky(&canvas, &format!("{n}-{i}")));
                    }
                    host.end()
                })
            })
            .collect();
        for thread in threads {
            assert_eq!(thread.join().unwrap(), 0);
        }
        assert_eq!(texts(&dir, &canvas).len(), 20);
    }

    #[test]
    fn it_says_plainly_why_the_workspace_cannot_be_used() {
        let (options, _) = room("mcp-unavailable", everything());
        let dir = options.workspace.clone();
        let mut host = Host::start(options.clone(), QUICK);
        let held = open(&dir);
        let error = host.fails("list_canvases", json!({}));
        assert_eq!(error["code"], "unavailable");
        assert!(error["message"].as_str().unwrap().contains("has this workspace open"), "{error}");
        assert_eq!(host.ok("get_status", json!({}))["authorized"], true);
        drop(held);
        host.ok("list_canvases", json!({}));

        let missing = Options { workspace: dir.join("missing"), ..options.clone() };
        let mut elsewhere = Host::start(missing.clone(), QUICK);
        assert_eq!(elsewhere.fails("list_canvases", json!({}))["code"], "unavailable");
        assert!(!missing.workspace.exists());
        elsewhere.end();

        Config::default().save(&options.config_dir.join("config.json")).unwrap();
        let error = host.fails("list_canvases", json!({}));
        assert!(error["message"].as_str().unwrap().contains("turned off"), "{error}");
        let status = host.ok("get_status", json!({}));
        assert!(status["hint"].as_str().unwrap().contains("turned off"), "{status}");
        assert_eq!(status["authorized"], false);
        host.end();
    }

    #[test]
    fn without_a_grant_only_the_status_can_be_read() {
        let (options, _) = room("mcp-stranger", everything());
        let mut host = Host::start(Options { grant: None, ..options.clone() }, QUICK);
        assert_eq!(host.ok("get_status", json!({}))["authorized"], false);
        assert_eq!(host.fails("list_canvases", json!({}))["code"], "unauthorized");
        host.end();

        let grant = options.grant.clone().unwrap();
        let mut host = Host::start(options.clone(), QUICK);
        host.ok("list_canvases", json!({}));
        Grants::of(&options.workspace).revoke(&grant, &keys_dir(&options.config_dir)).unwrap();
        assert_eq!(host.fails("list_canvases", json!({}))["code"], "unauthorized");
        host.end();
    }

    #[test]
    fn a_view_only_agent_changes_nothing_and_other_canvases_stay_unknown() {
        let (options, canvas) = room("mcp-view", everything());
        let other = open(&options.workspace).boards.create(Info::new("Secret plan"));
        let access = Access {
            canvases: Canvases::Only(vec![canvas.clone()]),
            level: Level::View,
            may_delete: false,
            tasks: Level::None,
            notes: Level::None,
        };
        let grant = Grants::of(&options.workspace).add("Reader", access, &keys_dir(&options.config_dir)).unwrap();
        let mut host = Host::start(Options { grant: Some(grant.id), ..options }, QUICK);
        assert_eq!(host.fails("apply_canvas_changes", sticky(&canvas, "No"))["code"], "forbidden");
        assert_eq!(host.fails("get_canvas", json!({"canvas": other}))["code"], "not_found");
        assert!(!host.ok("list_canvases", json!({})).to_string().contains("Secret"));
        host.end();
    }

    #[test]
    fn an_id_that_is_used_twice_does_not_lose_the_first_call() {
        let (options, canvas) = room("mcp-same-id", everything());
        let blocker = open(&options.workspace);
        let mut host = Host::start(options, SLOW_LOCK);
        let params = json!({"name": "get_canvas", "arguments": {"canvas": canvas}});
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
        host.send(&call);
        host.send(&call);
        let refused = host.hear();
        assert_eq!((&refused["id"], &refused["error"]["code"]), (&Value::Null, &json!(INVALID_REQUEST)));
        drop(blocker);
        let answer = host.hear();
        assert_eq!((&answer["id"], content(&answer).0), (&json!(1), false));
        host.send(&call);
        assert_eq!(host.hear()["id"], 1);
        assert_eq!(host.end(), 0);
    }
}
