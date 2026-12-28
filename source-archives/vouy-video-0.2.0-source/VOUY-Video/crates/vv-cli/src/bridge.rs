//! Serves one MCP client on standard input and output. The calls go to the open window as long as there is one. Without one
//! they go to an editor of this program's own, whose film is offered to the person when a window opens.

mod alone;
mod http;
mod part;
mod window;

use alone::Alone;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{self, BufRead, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use vv_connect::identity::AgentCard;
use vv_engine::Folders;
use vv_tools::{App, Door, Listed};
use window::{Shut, Window};

/// How often this program looks for a window by itself, so that the agent is there before its next call.
const LOOK: Duration = Duration::from_secs(1);
/// A door behind which nothing useful was is tried again after this time.
const AGAIN: Duration = Duration::from_secs(5);
/// Requests of this program itself have ids that begin with this. The client never sees their answers.
const OWN: &str = "vouy-video-bridge/";
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT: &str = "io.modelcontextprotocol/clientInfo";

pub type Permit = Box<dyn Fn(&App) -> Result<(), String> + Send + Sync>;

pub struct Start {
    pub folders: Folders,
    /// The agent this program was started as, with its key.
    pub agent: Option<(AgentCard, String)>,
    pub listed: Listed,
    /// What the options of the command line allow, for the time without a window.
    pub permit: Permit,
}

/// What became of a message that was given to a way.
enum Sent {
    /// It was answered, it needs no answer, or the answer comes by itself.
    Done,
    /// The other side never had the whole of it.
    Not(String),
    /// The other side had it, and no answer came.
    Unknown(String),
}

#[derive(Clone)]
enum Way {
    Window(Arc<Window>),
    Alone(Arc<Alone>),
}

impl Way {
    fn number(&self) -> u64 {
        match self {
            Way::Window(w) => w.number,
            Way::Alone(a) => a.number,
        }
    }
}

/// What the client said about itself. A new way hears it again.
#[derive(Default)]
struct Client {
    /// The parameters of `initialize` with the revision that was agreed on. None for a client without a handshake.
    hello: Option<Value>,
    ready: bool,
    /// The `_meta` of a client without a handshake.
    meta: Option<Value>,
    follows: BTreeSet<String>,
    level: Option<Value>,
}

/// A request of the client without an answer yet.
struct Open {
    way: u64,
    /// The request itself, when it lasts as long as the client listens. It moves along to the next way.
    lasts: Option<Value>,
    socket: Option<TcpStream>,
    /// Goes to the agent with the answer.
    note: Option<String>,
}

struct Router {
    start: Start,
    /// The part of the bearer that only this client has, when it has no key. Chosen when the client has said its name.
    part: OnceLock<part::Part>,
    out: Mutex<File>,
    client: Mutex<Client>,
    way: Mutex<Option<Way>>,
    /// Own editors that are left but still have something to finish.
    before: Mutex<Vec<Arc<Alone>>>,
    /// Held while a way is chosen.
    turn: Mutex<()>,
    open: Mutex<HashMap<String, Open>>,
    ways: AtomicU64,
    /// The number of the way that the agent knows of.
    told: AtomicU64,
    /// The own film that was left behind when a window opened.
    film: Mutex<Option<String>>,
    /// A door that led nowhere, when it was tried, and why the window behind it turned this agent away.
    shut: Mutex<Option<(Door, Instant, Option<String>)>>,
    ended: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn run(start: Start) -> Result<(), String> {
    let out = vv_mcp::take_stdout().map_err(|e| e.to_string())?;
    // SAFETY: nothing else runs yet that could read the environment. The own editor makes no sound.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let router = Arc::new(Router {
        start,
        part: OnceLock::new(),
        out: Mutex::new(out),
        client: Mutex::default(),
        way: Mutex::default(),
        before: Mutex::default(),
        turn: Mutex::default(),
        open: Mutex::default(),
        ways: AtomicU64::new(0),
        told: AtomicU64::new(0),
        film: Mutex::default(),
        shut: Mutex::default(),
        ended: AtomicBool::new(false),
    });
    let r = router.clone();
    let watch = std::thread::spawn(move || r.watch());
    let mut running = vec![];
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(&line) {
            Ok(message) => running.extend(router.take(message)),
            Err(_) => router.say(&json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "This is not valid JSON." } })),
        }
        running.retain(|t: &std::thread::JoinHandle<()>| !t.is_finished());
    }
    // Quick answers still go out. Whatever takes longer has nobody left to wait for it.
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end && !lock(&router.open).is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    router.ended.store(true, SeqCst);
    let left: Vec<String> = lock(&router.open).keys().cloned().collect();
    left.iter().for_each(|id| router.hang_up(id));
    running.into_iter().for_each(|t| drop(t.join()));
    let _ = watch.join();
    let _turn = lock(&router.turn);
    let last = lock(&router.way).take().into_iter();
    let ways: Vec<Way> = lock(&router.before).drain(..).map(Way::Alone).chain(last).collect();
    for way in ways {
        match way {
            Way::Window(w) => w.leave(),
            Way::Alone(a) => a.end(),
        }
    }
    Ok(())
}

/// The id of a request, written as text. None for notifications and answers.
fn request_id(message: &Value) -> Option<String> {
    message.get("id").filter(|_| message.get("method").is_some()).map(Value::to_string)
}

/// A request that has no answer as long as all is well.
fn listens(message: &Value) -> bool {
    message["method"] == "subscriptions/listen"
}

impl Router {
    fn say(&self, v: &Value) {
        let mut line = v.to_string();
        line.push('\n');
        let mut out = lock(&self.out);
        // A client that is gone also closes the input, which ends this program.
        let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
    }

    fn fail(&self, message: &Value, why: &str) {
        if request_id(message).is_some_and(|id| lock(&self.open).remove(&id).is_some()) {
            self.say(&json!({ "jsonrpc": "2.0", "id": message["id"], "error": { "code": -32603, "message": why } }));
        }
    }

    /// An answer that the agent reads instead of the result of its call.
    fn explain(&self, message: &Value, why: &str) {
        if message["method"] != "tools/call" {
            return self.fail(message, why);
        }
        if request_id(message).is_some_and(|id| lock(&self.open).remove(&id).is_some()) {
            let mut result = json!({ "content": [{ "type": "text", "text": why }], "isError": true });
            if message["params"]["_meta"][VERSION].is_string() {
                result["resultType"] = "complete".into();
            }
            self.say(&json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }));
        }
    }

    /// Ends a request that nobody waits for any more.
    fn hang_up(&self, id: &str) {
        if let Some(Open { socket: Some(s), .. }) = lock(&self.open).remove(id) {
            let _ = s.shutdown(Shutdown::Both);
        }
    }

    /// One message of the client. What takes time goes on in the thread that comes back.
    fn take(self: &Arc<Self>, message: Value) -> Option<std::thread::JoinHandle<()>> {
        if message.get("method").is_none() && !message.is_array() {
            self.answer(message);
            return None;
        }
        let params = &message["params"];
        if params["_meta"][VERSION].is_string() {
            lock(&self.client).meta = Some(params["_meta"].clone());
        }
        match message["method"].as_str().unwrap_or("") {
            "initialize" => {
                // Later messages need the session that this one makes.
                self.hello(&message);
                return None;
            }
            "notifications/initialized" => lock(&self.client).ready = true,
            "notifications/cancelled" => {
                self.cancel(&message);
                return None;
            }
            "resources/subscribe" => drop(params["uri"].as_str().map(|u| lock(&self.client).follows.insert(u.into()))),
            "resources/unsubscribe" => drop(params["uri"].as_str().map(|u| lock(&self.client).follows.remove(u))),
            "logging/setLevel" => lock(&self.client).level = Some(params["level"].clone()),
            _ => {}
        }
        if let Some(id) = request_id(&message) {
            let mut open = lock(&self.open);
            let taken = open.contains_key(&id);
            if !taken {
                open.insert(id, Open { way: 0, lasts: listens(&message).then(|| message.clone()), socket: None, note: None });
            }
            drop(open);
            if taken {
                self.say(&json!({ "jsonrpc": "2.0", "id": message["id"], "error": { "code": -32600, "message": "This id belongs to a request that still runs." } }));
                return None;
            }
        }
        let (router, told) = (self.clone(), self.told.load(SeqCst));
        Some(std::thread::spawn(move || router.carry(message, told)))
    }

    fn hello(self: &Arc<Self>, message: &Value) {
        lock(&self.client).hello = Some(message["params"].clone());
        let before = lock(&self.way).as_ref().map(Way::number);
        let mut answer = match self.way(true) {
            Ok(way) => {
                // A client that spoke before, and that begins anew.
                if before == Some(way.number()) {
                    match &way {
                        Way::Window(w) => drop(w.greet(self, &None)),
                        Way::Alone(a) => a.greet(self),
                    }
                }
                self.told.store(way.number(), SeqCst);
                match &way {
                    Way::Window(w) => lock(&w.hello).clone(),
                    Way::Alone(a) => lock(&a.hello).clone(),
                }
            }
            Err(why) => json!({ "error": { "code": -32603, "message": why } }),
        };
        let mut client = lock(&self.client);
        match answer["result"]["protocolVersion"].as_str() {
            Some(agreed) => client.hello.iter_mut().for_each(|h| h["protocolVersion"] = agreed.into()),
            None => client.hello = None,
        }
        drop(client);
        answer["jsonrpc"] = "2.0".into();
        answer["id"] = message.get("id").cloned().unwrap_or(Value::Null);
        self.say(&answer);
    }

    fn part(&self) -> &str {
        let name = {
            let client = lock(&self.client);
            let said = client.hello.as_ref().map(|h| &h["clientInfo"]["name"]).or(client.meta.as_ref().map(|m| &m[CLIENT]["name"]));
            said.and_then(Value::as_str).unwrap_or("").to_owned()
        };
        &self.part.get_or_init(|| part::Part::of(&self.start.folders.data, &name)).word
    }

    /// What a new way has to hear before the first call.
    fn greeting(&self) -> Vec<Value> {
        let client = lock(&self.client);
        let Some(hello) = &client.hello else { return vec![] };
        let mut all = vec![json!({ "jsonrpc": "2.0", "id": format!("{OWN}hello"), "method": "initialize", "params": hello })];
        if client.ready {
            all.push(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        }
        all.extend(client.follows.iter().enumerate().map(|(n, uri)| json!({ "jsonrpc": "2.0", "id": format!("{OWN}follow-{n}"), "method": "resources/subscribe", "params": { "uri": uri } })));
        all.extend(client.level.iter().map(|level| json!({ "jsonrpc": "2.0", "id": format!("{OWN}level"), "method": "logging/setLevel", "params": { "level": level } })));
        all
    }

    fn numbered(&self, number: u64) -> Option<Way> {
        let now = lock(&self.way).clone().filter(|w| w.number() == number);
        now.or_else(|| lock(&self.before).iter().find(|a| a.number == number).cloned().map(Way::Alone))
    }

    /// An answer of the client to a question that one of the ways asked.
    fn answer(&self, mut message: Value) {
        let Some((number, id)) = message["id"].as_str().and_then(|t| t.split_once('/')) else { return };
        let (Ok(number), Ok(id)) = (number.parse::<u64>(), serde_json::from_str::<Value>(id)) else { return };
        message["id"] = id;
        match self.numbered(number) {
            Some(Way::Window(w)) => drop(std::thread::spawn(move || w.tell(&message))),
            Some(Way::Alone(a)) => drop(a.write(&message)),
            None => {}
        }
    }

    fn cancel(&self, message: &Value) {
        let id = message["params"]["requestId"].to_string();
        let Some(number) = lock(&self.open).get(&id).map(|o| o.way) else { return };
        match self.numbered(number) {
            // With a session the server is told. Without one, hanging up is what cancels.
            Some(Way::Window(w)) if lock(&w.session).0.is_some() => w.tell(message),
            Some(Way::Alone(a)) => drop(a.write(message)),
            _ => {}
        }
        self.hang_up(&id);
    }

    /// Sends one message on the way that is right now, and once only.
    fn carry(self: &Arc<Self>, message: Value, told: u64) {
        let id = request_id(&message);
        let mut last = "it does not answer".to_owned();
        let mut tries = 0;
        while tries < 5 {
            if id.as_ref().is_some_and(|id| !lock(&self.open).contains_key(id)) {
                return;
            }
            let way = match self.way(false) {
                Ok(way) => way,
                Err(why) => return self.explain(&message, &why),
            };
            let call = message["method"] == "tools/call";
            // A client without a handshake hears where it is with its first call.
            let first = self.told.compare_exchange(0, way.number(), SeqCst, SeqCst).is_ok();
            let news = (call && !first && told != 0 && told != way.number()).then(|| self.news(&way));
            if let Some(news) = &news {
                self.told.store(way.number(), SeqCst);
                let params = &message["params"];
                if !vv_tools::only_reads(params["name"].as_str().unwrap_or(""), &params["arguments"]) {
                    return self.explain(&message, &format!("{news} This call was made for the film before, so it was not run. Look at the open film with project_state, then call again what is still wanted."));
                }
            }
            if let Some(id) = &id {
                match lock(&self.open).get_mut(id) {
                    Some(open) => (open.way, open.note) = (way.number(), news),
                    None => return,
                }
            }
            let began = Instant::now();
            let sent = match &way {
                Way::Window(w) => w.send(self, &message),
                Way::Alone(a) => a.write(&message),
            };
            // A call that the client gave up says nothing about the way.
            if id.as_ref().is_some_and(|id| !lock(&self.open).contains_key(id)) {
                return;
            }
            // One that listened for a while and lost its window has not failed.
            tries = if began.elapsed() > LOOK { 0 } else { tries + 1 };
            match sent {
                Sent::Done => return,
                Sent::Not(why) => {
                    last = why;
                    self.lost(&way);
                }
                Sent::Unknown(why) if call => {
                    self.lost(&way);
                    return self.explain(&message, &format!("The editor went away before it answered this call ({why}). It is not known whether the call was done, and it was not sent again. Look before you repeat it: project_state shows the film you work in now, history shows its latest steps, and project_recent lists saved films and unsaved work."));
                }
                // Everything else only asks, so it may be asked again.
                Sent::Unknown(_) => self.lost(&way),
            }
        }
        self.fail(&message, &format!("The editor could not be reached: {last}. Try again in a moment."));
    }

    /// What the agent has to know when it is on another way than before.
    fn news(&self, way: &Way) -> String {
        match way {
            Way::Window(_) => {
                let own = if lock(&self.film).is_some() { " The film you made alone was kept and is offered to the person." } else { "" };
                format!("A window of V-O-U-Y VIDEO is open now, and you work in the film that is open there.{own}")
            }
            Way::Alone(a) if a.resumed.load(SeqCst) => "The window of V-O-U-Y VIDEO closed. You work alone again, in the film you made before, and the person is asked about it when a window opens.".into(),
            Way::Alone(_) => "The window of V-O-U-Y VIDEO closed. You work alone now, in a new and empty film of your own, and the person is asked about it when a window opens. The film of the window is not open here.".into(),
        }
    }

    /// A way that failed. The next call chooses again.
    fn lost(&self, way: &Way) {
        match way {
            Way::Window(w) => w.close(),
            Way::Alone(a) => a.end(),
        }
        let mut now = lock(&self.way);
        if now.as_ref().is_some_and(|w| w.number() == way.number()) {
            *now = None;
        }
    }

    /// The way for the next call: the open window, or else the own editor. A program that starts does not wait for a window
    /// that is busy. It joins that one later.
    fn way(self: &Arc<Self>, starting: bool) -> Result<Way, String> {
        let _turn = lock(&self.turn);
        let now = lock(&self.way).clone();
        let door = Door::noted(&self.start.folders);
        if let Some(Way::Window(w)) = &now
            && w.is_there(door.as_ref())
        {
            return Ok(Way::Window(w.clone()));
        }
        let tried = |d: &Door| lock(&self.shut).as_ref().filter(|(shut, when, _)| shut == d && when.elapsed() < AGAIN).map(|t| t.2.clone());
        if let Some(why) = door.as_ref().and_then(tried) {
            if let Some(why) = why {
                return Err(why);
            }
        } else if let Some(door) = door {
            let number = self.ways.load(SeqCst) + 1;
            let bearer = match &self.start.agent {
                Some((_, key)) => key.clone(),
                None => format!("{}.{}", door.guest, self.part()),
            };
            match Window::enter(self, number, door.clone(), bearer) {
                Ok(window) => {
                    eprintln!("Connected to the open window.");
                    self.ways.store(number, SeqCst);
                    return Ok(self.change(now, Way::Window(window)));
                }
                Err(shut) => {
                    let why = match shut {
                        Shut::Nobody => None,
                        Shut::Silent if starting => None,
                        Shut::Silent => Some(window::SILENT.to_owned()),
                        Shut::Refused => Some(window::NOT_KNOWN.to_owned()),
                    };
                    *lock(&self.shut) = Some((door, Instant::now(), why.clone()));
                    if let Some(why) = why {
                        return Err(why);
                    }
                }
            }
        }
        if let Some(Way::Alone(a)) = now {
            return Ok(Way::Alone(a));
        }
        // The own editor may still have something to finish. Then the agent goes back to it.
        let old = lock(&self.before).pop();
        if let Some(old) = old {
            if old.back() {
                return Ok(self.change(now, Way::Alone(old)));
            }
            lock(&self.before).push(old);
        }
        let film = lock(&self.film).take();
        let number = self.ways.fetch_add(1, SeqCst) + 1;
        let alone = Alone::begin(self, number, film)?;
        alone.greet(self);
        eprintln!("No window is open. This program works alone.");
        Ok(self.change(now, Way::Alone(alone)))
    }

    /// Goes over to another way and takes leave of the one before.
    fn change(self: &Arc<Self>, before: Option<Way>, way: Way) -> Way {
        *lock(&self.way) = Some(way.clone());
        match before {
            Some(Way::Alone(alone)) => {
                *lock(&self.film) = alone.offer();
                lock(&self.before).push(alone.clone());
                let mut lasting = vec![];
                for open in lock(&self.open).values_mut().filter(|o| o.way == alone.number && o.lasts.is_some()) {
                    open.way = 0;
                    lasting.extend(open.lasts.clone());
                }
                for message in lasting {
                    alone.write(&json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": message["id"], "_meta": message["params"]["_meta"] } }));
                    let (router, told) = (self.clone(), self.told.load(SeqCst));
                    std::thread::spawn(move || router.carry(message, told));
                }
                let router = self.clone();
                std::thread::spawn(move || router.finish(&alone));
            }
            Some(Way::Window(w)) => w.close(),
            None => {}
        }
        if self.told.load(SeqCst) != 0 && lock(&self.client).ready {
            for list in ["tools", "resources"] {
                self.say(&json!({ "jsonrpc": "2.0", "method": format!("notifications/{list}/list_changed") }));
            }
        }
        way
    }

    /// Ends an own editor after its calls, jobs and exports came to their end.
    fn finish(&self, alone: &Arc<Alone>) {
        loop {
            std::thread::sleep(Duration::from_millis(200));
            if self.ended.load(SeqCst) {
                return;
            }
            let runs = alone.busy() || lock(&self.open).values().any(|o| o.way == alone.number && o.lasts.is_none());
            let _turn = lock(&self.turn);
            let mut before = lock(&self.before);
            let Some(at) = before.iter().position(|a| a.number == alone.number) else { return };
            if !runs {
                before.remove(at);
                drop(before);
                return alone.end();
            }
        }
    }

    /// Joins a window soon after it opens, and writes down how far the own film is.
    fn watch(self: &Arc<Self>) {
        let mut last = Instant::now();
        while !self.ended.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(50));
            if last.elapsed() < LOOK {
                continue;
            }
            last = Instant::now();
            let now = lock(&self.way).clone();
            if let Some(Way::Alone(a)) = &now {
                a.note();
            }
            let client = lock(&self.client);
            let known = client.hello.is_some() || client.meta.is_some();
            drop(client);
            let there = |d: &Door| matches!(&now, Some(Way::Window(w)) if w.is_there(Some(d)));
            if known && self.told.load(SeqCst) != 0 && Door::find(&self.start.folders).is_some_and(|d| !there(&d)) {
                let _ = self.way(false);
            }
        }
    }

    /// A message that came from the other side of a way.
    fn from(&self, number: u64, mut v: Value) {
        if v.is_array() {
            v.as_array().into_iter().flatten().filter_map(|v| v.get("id")).for_each(|id| drop(lock(&self.open).remove(&id.to_string())));
            return self.say(&v);
        }
        let own = |id: &Value| id.as_str().is_some_and(|id| id.starts_with(OWN));
        let mark = |id: &Value| Value::from(format!("{number}/{id}"));
        match (v.get("method").and_then(Value::as_str), v.get("id").is_some()) {
            (None, _) => {
                if own(&v["id"]) {
                    return;
                }
                let mut all = lock(&self.open);
                let id = v["id"].to_string();
                // What a way that was left still says about a request that moved on is of no use.
                if all.get(&id).is_none_or(|o| o.way != number) {
                    return;
                }
                let Some(open) = all.remove(&id) else { return };
                drop(all);
                if let (Some(note), Some(content)) = (open.note, v.pointer_mut("/result/content").and_then(Value::as_array_mut)) {
                    content.push(json!({ "type": "text", "text": note }));
                }
            }
            (Some(_), true) => v["id"] = mark(&v["id"]),
            (Some("notifications/cancelled"), _) => v["params"]["requestId"] = mark(&v["params"]["requestId"]),
            (Some("notifications/progress" | "notifications/message"), _) => {}
            _ => {
                let now = lock(&self.way).as_ref().map(Way::number);
                if now != Some(number) || own(&v["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"]) {
                    return;
                }
            }
        }
        self.say(&v);
    }
}
