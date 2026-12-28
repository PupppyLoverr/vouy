//! How the process an agent starts reaches the running app, because only one
//! process can have the workspace open.
//!
//! The app writes an address and a fresh key to a private file. Both sides
//! prove that they know the key before the agent's secret is sent, so nothing
//! leaks to a stranger who got the same address later. Each call has its own
//! connection, and a caller that no longer waits just closes it.

use crate::api::{self, Reply, Session};
use crate::error::{ApiError, Code};
#[cfg(any(unix, test))]
use crate::grants::agents_dir;
use crate::grants::{hash, hex, same};
use core_model::{brand, fsx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const MAX_CONNECTIONS: usize = 8;
/// So that one agent with many questions for a person leaves room for others.
const MAX_FOR_ONE: usize = 5;
/// For one message, on this connection and on standard input.
pub const MAX_MESSAGE: usize = 4 * 1024 * 1024;
const MAX_GREETING: usize = 4 * 1024;
const TIME_TO_ASK: Duration = Duration::from_secs(10);
const TIME_TO_CONNECT: Duration = Duration::from_secs(3);
const LOOK_AGAIN: Duration = Duration::from_millis(200);
/// macOS allows 104 bytes with the end mark, Linux 108.
#[cfg(unix)]
const SOCKET_PATH: usize = 103;
#[cfg(unix)]
const SOCKET_END: &str = "-app.sock";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Address {
    Socket(PathBuf),
    Tcp(SocketAddr),
}

#[derive(Clone, Serialize, Deserialize)]
struct Card {
    api: Versions,
    pid: u32,
    address: Address,
    key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Versions {
    version: u64,
    oldest: u64,
}

const OURS: Versions = Versions { version: api::VERSION, oldest: api::OLDEST };

impl Versions {
    fn fits(self) -> bool {
        self.oldest <= OURS.version && OURS.oldest <= self.version
    }
}

fn card_path(workspace: &Path) -> PathBuf {
    workspace.join(format!(".{}", brand::SLUG)).join("endpoint.json")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    #[cfg(unix)]
    Socket,
    Tcp,
}

enum Listener {
    #[cfg(unix)]
    Socket(UnixListener),
    Tcp(TcpListener),
}

enum Stream {
    #[cfg(unix)]
    Socket(UnixStream),
    Tcp(TcpStream),
}

impl Listener {
    fn accept(&self) -> io::Result<Stream> {
        match self {
            #[cfg(unix)]
            Listener::Socket(listener) => listener.accept().map(|(s, _)| Stream::Socket(s)),
            Listener::Tcp(listener) => listener.accept().map(|(s, _)| Stream::Tcp(s)),
        }
    }
}

impl Address {
    fn connect(&self) -> io::Result<Stream> {
        match self {
            #[cfg(unix)]
            Address::Socket(path) => UnixStream::connect(path).map(Stream::Socket),
            #[cfg(not(unix))]
            Address::Socket(_) => Err(ErrorKind::Unsupported.into()),
            Address::Tcp(address) if address.ip().is_loopback() => {
                let stream = TcpStream::connect_timeout(address, TIME_TO_CONNECT)?;
                let _ = stream.set_nodelay(true);
                Ok(Stream::Tcp(stream))
            }
            Address::Tcp(_) => Err(ErrorKind::PermissionDenied.into()),
        }
    }
}

macro_rules! either {
    ($stream:expr, $s:ident => $do:expr) => {
        match $stream {
            #[cfg(unix)]
            Stream::Socket($s) => $do,
            Stream::Tcp($s) => $do,
        }
    };
}

#[derive(Debug, PartialEq, Eq)]
enum Broken {
    Closed,
    TooLong,
    TooSlow,
    NotJson,
}

fn only_waited(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted)
}

/// A connection that carries one JSON value on each line.
struct Wire {
    stream: Stream,
    /// What came in and was not asked for yet.
    kept: Vec<u8>,
}

impl Wire {
    fn new(stream: Stream) -> Self {
        Self { stream, kept: Vec::new() }
    }

    /// Adds what comes in within `time`. False when nothing came.
    fn fill(&mut self, time: Duration) -> Result<bool, Broken> {
        let time = Some(time.max(Duration::from_millis(1)));
        let mut buffer = [0u8; 16 * 1024];
        let read = either!(&mut self.stream, s => s.set_read_timeout(time).and_then(|()| s.read(&mut buffer)));
        match read {
            Ok(0) => Err(Broken::Closed),
            Ok(n) => {
                self.kept.extend_from_slice(&buffer[..n]);
                Ok(true)
            }
            Err(error) if only_waited(&error) => Ok(false),
            Err(_) => Err(Broken::Closed),
        }
    }

    fn send(&mut self, value: &Value) -> Result<(), Broken> {
        let line = format!("{value}\n");
        let sent = either!(&mut self.stream, s => {
            s.set_write_timeout(Some(TIME_TO_ASK)).and_then(|()| s.write_all(line.as_bytes()))
        });
        sent.map_err(|_| Broken::Closed)
    }

    fn receive(&mut self, limit: usize, until: Instant) -> Result<Value, Broken> {
        let mut looked = 0;
        loop {
            if let Some(at) = self.kept[looked..].iter().position(|b| *b == b'\n') {
                let rest = self.kept.split_off(looked + at + 1);
                let line = std::mem::replace(&mut self.kept, rest);
                return serde_json::from_slice(&line).map_err(|_| Broken::NotJson);
            }
            looked = self.kept.len();
            if looked > limit {
                return Err(Broken::TooLong);
            }
            self.fill(until.checked_duration_since(Instant::now()).ok_or(Broken::TooSlow)?)?;
        }
    }

    /// True when the other side closed the connection, or said something when
    /// it had nothing to say.
    fn is_done(&mut self) -> bool {
        !self.kept.is_empty() || self.fill(Duration::from_millis(1)) != Ok(false)
    }
}

fn random() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(hex(&bytes))
}

fn proof(key: &str, side: &str, nonces: (&str, &str)) -> String {
    hash(&format!("{key}\n{side}\n{}\n{}", nonces.0, nonces.1))
}

// The side of the app

/// One call of an agent, waiting for its answer. Dropping it without one tells
/// the agent that the app could not answer.
pub struct Request {
    pub session: Session,
    pub tool: String,
    pub args: Value,
    answer: Sender<Reply>,
    gone: Arc<AtomicBool>,
}

impl Request {
    /// A question for a person has to be settled first with
    /// [`crate::api::approve`] or [`crate::api::decline`].
    pub fn reply(self, reply: Reply) {
        let _ = self.answer.send(reply.without_person());
    }

    /// The agent no longer waits, so a question to the person can be taken
    /// away.
    pub fn is_cancelled(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
}

/// Lets agents reach the workspace while the app has it open.
pub struct Endpoint {
    card: PathBuf,
    key: String,
    address: Address,
    /// A folder made just for the socket.
    folder: Option<PathBuf>,
    stop: Arc<AtomicBool>,
    requests: Receiver<Request>,
    accepting: Option<std::thread::JoinHandle<()>>,
}

impl Endpoint {
    /// Call it while the workspace is open. `wake` runs on another thread when
    /// a request has come in.
    pub fn start(workspace: &Path, wake: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        #[cfg(unix)]
        let wanted = [Transport::Socket, Transport::Tcp];
        #[cfg(not(unix))]
        let wanted = [Transport::Tcp];
        Self::start_on(workspace, &wanted, TIME_TO_ASK, Arc::new(wake))
    }

    fn start_on(
        workspace: &Path,
        wanted: &[Transport],
        patience: Duration,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> io::Result<Self> {
        let mut listening = Err(io::Error::other("there is no way to listen"));
        for transport in wanted {
            if listening.is_err() {
                listening = listen(workspace, *transport);
            }
        }
        let (listener, address, folder) = listening?;
        let key = random()?;
        let stop = Arc::new(AtomicBool::new(false));
        let (out, requests) = channel();
        let desk = Desk {
            key: key.clone(),
            out,
            wake,
            stop: stop.clone(),
            open: Arc::default(),
            asking: Arc::default(),
            patience,
        };
        let accepting =
            std::thread::Builder::new().name("agents".into()).spawn(move || desk.accept(&listener)).map(Some)?;
        let card = card_path(workspace);
        let this = Self { card, key: key.clone(), address: address.clone(), folder, stop, requests, accepting };
        // Written last, when someone listens. If it fails, dropping `this` cleans up.
        let bytes = serde_json::to_vec_pretty(&Card { api: OURS, pid: std::process::id(), address, key })?;
        fsx::write_secret(&this.card, &bytes)?;
        Ok(this)
    }

    /// The calls that came in since the last time. Answer them on the thread
    /// that has the workspace.
    pub fn requests(&self) -> impl Iterator<Item = Request> + '_ {
        self.requests.try_iter().filter(|r| !r.is_cancelled())
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if read_card(&self.card).is_some_and(|c| c.key == self.key) {
            let _ = std::fs::remove_file(&self.card);
        }
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the thread that waits for connections.
        if self.address.connect().is_ok()
            && let Some(thread) = self.accepting.take()
        {
            let _ = thread.join();
        }
        if let Address::Socket(path) = &self.address {
            let _ = std::fs::remove_file(path);
        }
        if let Some(folder) = &self.folder {
            let _ = std::fs::remove_dir(folder);
        }
    }
}

type Listening = (Listener, Address, Option<PathBuf>);

fn listen(workspace: &Path, transport: Transport) -> io::Result<Listening> {
    let _ = workspace;
    match transport {
        #[cfg(unix)]
        Transport::Socket => {
            let usual = agents_dir(workspace);
            fsx::create_private_dir(&usual)?;
            // A folder deep down or on a network drive cannot hold a socket.
            listen_in(&usual).map(|(l, a)| (l, a, None)).or_else(|_| {
                let folder = std::env::temp_dir().join(format!("{}-{}", brand::SLUG, &random()?[..16]));
                fsx::create_private_dir(&folder)?;
                let done = listen_in(&folder).map(|(l, a)| (l, a, Some(folder.clone())));
                done.inspect_err(|_| drop(std::fs::remove_dir(&folder)))
            })
        }
        Transport::Tcp => {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            let address = listener.local_addr()?;
            Ok((Listener::Tcp(listener), Address::Tcp(address), None))
        }
    }
}

#[cfg(unix)]
fn listen_in(folder: &Path) -> io::Result<(Listener, Address)> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    let path = folder.join(format!("{}{SOCKET_END}", &random()?[..8]));
    if path.as_os_str().as_bytes().len() > SOCKET_PATH {
        return Err(io::Error::new(ErrorKind::InvalidInput, "the path is too long for a socket"));
    }
    remove_dead_sockets(folder);
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok((Listener::Socket(listener), Address::Socket(path)))
}

/// Takes away what a crash left behind. A socket that someone listens on
/// stays, because the last endpoint may still be closing.
#[cfg(unix)]
fn remove_dead_sockets(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().ends_with(SOCKET_END);
        if ours && UnixStream::connect(entry.path()).is_err() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// What the threads that talk to agents share.
#[derive(Clone)]
struct Desk {
    key: String,
    out: Sender<Request>,
    wake: Arc<dyn Fn() + Send + Sync>,
    stop: Arc<AtomicBool>,
    open: Arc<AtomicUsize>,
    /// The connections of each agent that has a call here.
    asking: Arc<Mutex<Vec<String>>>,
    /// For a call to come in after its connection did.
    patience: Duration,
}

impl Desk {
    fn accept(self, listener: &Listener) {
        loop {
            let stream = listener.accept();
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            let Ok(stream) = stream else {
                std::thread::sleep(LOOK_AGAIN);
                continue;
            };
            let mut wire = Wire::new(stream);
            if self.open.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                self.open.fetch_sub(1, Ordering::Relaxed);
                let _ = wire.send(&json!({"error": too_many()}));
                continue;
            }
            let desk = self.clone();
            let started = std::thread::Builder::new().name("agent".into()).spawn(move || {
                desk.talk(&mut wire);
                desk.open.fetch_sub(1, Ordering::Relaxed);
            });
            if started.is_err() {
                self.open.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }

    fn talk(&self, wire: &mut Wire) {
        let until = Instant::now() + self.patience;
        if self.greet(wire, until).is_err() {
            return;
        }
        let request = match wire.receive(MAX_MESSAGE, until) {
            Ok(request) => request,
            Err(Broken::TooLong) => {
                let _ = wire.send(&json!({"error": too_large()}));
                return;
            }
            Err(_) => return,
        };
        let Ok(ask) = serde_json::from_value::<Ask>(request) else { return };
        let agent = ask.session.grant.clone();
        {
            let mut asking = self.asking();
            if asking.iter().filter(|a| **a == agent).count() >= MAX_FOR_ONE {
                drop(asking);
                let _ = wire.send(&json!({"error": too_many()}));
                return;
            }
            asking.push(agent.clone());
        }
        self.pass_on(wire, ask);
        let mut asking = self.asking();
        if let Some(at) = asking.iter().position(|a| *a == agent) {
            asking.swap_remove(at);
        }
    }

    fn asking(&self) -> MutexGuard<'_, Vec<String>> {
        self.asking.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn pass_on(&self, wire: &mut Wire, Ask { session, tool, args }: Ask) {
        let (answer, answers) = channel();
        let gone = Arc::new(AtomicBool::new(false));
        let request = Request { session, tool, args, answer, gone: gone.clone() };
        if self.out.send(request).is_err() || wire.send(&json!({"taken": true})).is_err() {
            gone.store(true, Ordering::Relaxed);
            return;
        }
        (self.wake)();
        let reply = loop {
            match answers.recv_timeout(LOOK_AGAIN) {
                Ok(reply) => break reply,
                Err(RecvTimeoutError::Timeout) if wire.is_done() => {
                    gone.store(true, Ordering::Relaxed);
                    (self.wake)();
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    let text = format!("{} was closed before it could answer.", brand::NAME);
                    break Reply::Failed(ApiError::unavailable(text));
                }
            }
        };
        let _ = wire.send(&json!({"reply": reply}));
    }

    fn greet(&self, wire: &mut Wire, until: Instant) -> Result<(), Broken> {
        let mine = random().map_err(|_| Broken::Closed)?;
        wire.send(&json!({"app": brand::SLUG, "api": OURS, "nonce": mine}))?;
        let hello = wire.receive(MAX_GREETING, until)?;
        let theirs = hello["nonce"].as_str().unwrap_or("");
        let nonces = (mine.as_str(), theirs);
        if !same(hello["proof"].as_str().unwrap_or(""), &proof(&self.key, "agent", nonces)) {
            return Err(Broken::Closed);
        }
        wire.send(&json!({"proof": proof(&self.key, "app", nonces)}))
    }
}

#[derive(Serialize, Deserialize)]
struct Ask {
    session: Session,
    tool: String,
    #[serde(default)]
    args: Value,
}

// The side of the agent

fn read_card(path: &Path) -> Option<Card> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Why the app could not be asked.
#[derive(Debug, PartialEq)]
pub(crate) enum Unheard {
    /// Nobody is there. The file is left over from an app that crashed.
    Dead,
    /// Someone is there but does not answer as the app would.
    Silent,
    Refused(ApiError),
}

/// A call that the app has taken.
pub(crate) struct Pending(Wire);

/// Passes a call to the app. The call has not been taken when this fails.
pub(crate) fn ask(workspace: &Path, session: &Session, tool: &str, args: &Value) -> Result<Pending, Unheard> {
    let ask = Ask { session: session.clone(), tool: tool.into(), args: args.clone() };
    let ask = serde_json::to_value(ask).unwrap_or_default();
    if ask.to_string().len() > MAX_MESSAGE {
        return Err(Unheard::Refused(too_large()));
    }
    let (mut wire, key) = reach(workspace)?;
    let silent = |_| Unheard::Silent;
    let until = Instant::now() + TIME_TO_CONNECT;
    let greeting = wire.receive(MAX_GREETING, until).map_err(silent)?;
    refusal(&greeting)?;
    let mine = random().map_err(|_| Unheard::Silent)?;
    let nonces = (greeting["nonce"].as_str().unwrap_or(""), mine.as_str());
    wire.send(&json!({"nonce": mine, "proof": proof(&key, "agent", nonces)})).map_err(silent)?;
    let answer = wire.receive(MAX_GREETING, until).map_err(silent)?;
    if !same(answer["proof"].as_str().unwrap_or(""), &proof(&key, "app", nonces)) {
        return Err(Unheard::Silent);
    }
    wire.send(&ask).map_err(silent)?;
    let taken = wire.receive(MAX_GREETING, Instant::now() + TIME_TO_ASK).map_err(silent)?;
    refusal(&taken)?;
    if taken["taken"] == true { Ok(Pending(wire)) } else { Err(Unheard::Silent) }
}

fn too_many() -> ApiError {
    let text = format!("{} is answering too many calls right now, so try again in a moment.", brand::NAME);
    ApiError::new(Code::Busy, text)
}

fn too_large() -> ApiError {
    ApiError::new(Code::TooLarge, format!("One call can have at most {} MiB.", MAX_MESSAGE / 1024 / 1024))
}

fn reach(workspace: &Path) -> Result<(Wire, String), Unheard> {
    let bytes = std::fs::read(card_path(workspace)).map_err(|_| Unheard::Dead)?;
    let card: Value = serde_json::from_slice(&bytes).map_err(|_| Unheard::Dead)?;
    let address: Address = serde_json::from_value(card["address"].clone()).map_err(|_| Unheard::Dead)?;
    let stream = address.connect().map_err(|_| Unheard::Dead)?;
    // A later version may write the rest in another way, but it says which one it is.
    if let Ok(api) = serde_json::from_value::<Versions>(card["api"].clone())
        && !api.fits()
    {
        let text = format!(
            "The {} that is open speaks version {} of the API and this command speaks version {}. Update the older one.",
            brand::NAME,
            api.version,
            OURS.version
        );
        return Err(Unheard::Refused(ApiError::new(Code::UnsupportedVersion, text).with("api", json!(api))));
    }
    let key = card["key"].as_str().ok_or(Unheard::Silent)?;
    Ok((Wire::new(stream), key.into()))
}

/// Whether an app has the workspace open and listens.
pub(crate) fn is_served(workspace: &Path) -> bool {
    !matches!(reach(workspace), Err(Unheard::Dead))
}

fn refusal(answer: &Value) -> Result<(), Unheard> {
    match serde_json::from_value(answer["error"].clone()) {
        Ok(error) => Err(Unheard::Refused(error)),
        Err(_) => Ok(()),
    }
}

impl Pending {
    /// Waits for the answer. `go_on` is asked a few times a second, and when it
    /// says no the call is given up.
    pub fn wait(mut self, mut go_on: impl FnMut() -> bool) -> Option<Reply> {
        loop {
            match self.0.receive(usize::MAX, Instant::now() + LOOK_AGAIN) {
                Ok(answer) => {
                    return Some(serde_json::from_value(answer["reply"].clone()).unwrap_or_else(|_| lost()));
                }
                Err(Broken::TooSlow) if go_on() => {}
                Err(Broken::TooSlow) => return None,
                Err(_) => return Some(lost()),
            }
        }
    }
}

fn lost() -> Reply {
    Reply::Failed(ApiError::unavailable(format!(
        "{} was closed before it answered, so this may be done or not. Send the same call with the same request_id \
         again, or read the canvas to see.",
        brand::NAME
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Context;
    use crate::testing::{App, Person, everything, grant, open, scratch};
    use core_model::canvas::Info;

    const SHORT: Duration = Duration::from_millis(400);

    #[cfg(unix)]
    const ALL: [Transport; 2] = [Transport::Socket, Transport::Tcp];
    #[cfg(not(unix))]
    const ALL: [Transport; 1] = [Transport::Tcp];

    /// An endpoint whose calls are answered with the name of the tool.
    fn echo(dir: &Path, transport: Transport) -> (Arc<AtomicBool>, std::thread::JoinHandle<Vec<String>>) {
        let stop = Arc::new(AtomicBool::new(false));
        let endpoint = Endpoint::start_on(dir, &[transport], SHORT, Arc::new(|| ())).unwrap();
        let theirs = stop.clone();
        let thread = std::thread::spawn(move || {
            let mut seen = Vec::new();
            while !theirs.load(Ordering::Relaxed) {
                for request in endpoint.requests() {
                    seen.push(request.tool.clone());
                    let reply = json!({"tool": request.tool, "grant": request.session.grant, "args": request.args});
                    request.reply(Reply::Done(reply));
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            seen
        });
        (stop, thread)
    }

    fn session() -> Session {
        Session { grant: "g_1".into(), secret: "the secret".into() }
    }

    fn ask_and_wait(dir: &Path, tool: &str, args: &Value) -> Result<Reply, Unheard> {
        ask(dir, &session(), tool, args).map(|p| p.wait(|| true).unwrap())
    }

    fn raw(dir: &Path) -> Wire {
        reach(dir).unwrap().0
    }

    #[test]
    fn a_call_goes_to_the_app_and_its_answer_comes_back() {
        for transport in ALL {
            let dir = scratch("endpoint-call");
            let (stop, thread) = echo(&dir, transport);
            let long = "ä".repeat(1_000_000);
            for (tool, args) in [("one", json!(null)), ("two", json!({"text": long}))] {
                let reply = ask_and_wait(&dir, tool, &args).unwrap();
                assert_eq!(reply, Reply::Done(json!({"tool": tool, "grant": "g_1", "args": args})));
            }
            stop.store(true, Ordering::Relaxed);
            assert_eq!(thread.join().unwrap(), ["one", "two"]);
            assert_eq!(ask_and_wait(&dir, "late", &json!({})), Err(Unheard::Dead));
            assert!(!card_path(&dir).exists());
        }
    }

    #[test]
    fn garbage_half_lines_and_huge_ones_do_no_harm() {
        for transport in ALL {
            let dir = scratch("endpoint-garbage");
            let (stop, thread) = echo(&dir, transport);
            for bytes in
                [&b"\n"[..], b"{\n", b"\xff\xfe\x00\n", b"[[[[\n", b"null\n", b"{\"nonce\": 5}\n", b"{\"proof\": \"no"]
            {
                let mut wire = raw(&dir);
                either!(&mut wire.stream, s => s.write_all(bytes)).unwrap();
            }
            let mut wire = raw(&dir);
            wire.receive(MAX_GREETING, Instant::now() + SHORT).unwrap();
            let _ = either!(&mut wire.stream, s => s.write_all(&vec![b'x'; 3 * MAX_GREETING]));
            assert_eq!(wire.receive(MAX_GREETING, Instant::now() + 2 * SHORT), Err(Broken::Closed));
            assert!(ask_and_wait(&dir, "fine", &json!({})).is_ok());

            // Knows the key and then says too much, or too little.
            let greeted = || {
                let (mut wire, key) = reach(&dir).unwrap();
                let greeting = wire.receive(MAX_GREETING, Instant::now() + SHORT).unwrap();
                let nonces = (greeting["nonce"].as_str().unwrap(), "mine");
                wire.send(&json!({"nonce": "mine", "proof": proof(&key, "agent", nonces)})).unwrap();
                let answer = wire.receive(MAX_GREETING, Instant::now() + SHORT).unwrap();
                assert_eq!(answer["proof"], proof(&key, "app", nonces));
                wire
            };
            let mut wire = greeted();
            let _ = either!(&mut wire.stream, s => s.write_all(&vec![b'x'; MAX_MESSAGE + 100_000]));
            let mut wire = greeted();
            wire.send(&json!({"tool": 5})).unwrap();
            assert_eq!(wire.receive(MAX_GREETING, Instant::now() + SHORT), Err(Broken::Closed));
            let mut wire = greeted();
            either!(&mut wire.stream, s => s.write_all(b"{\"session\": ")).unwrap();
            assert_eq!(wire.receive(MAX_GREETING, Instant::now() + 4 * SHORT), Err(Broken::Closed));

            assert!(ask_and_wait(&dir, "still fine", &json!({})).is_ok());
            let refused = ask_and_wait(&dir, "big", &json!("x".repeat(MAX_MESSAGE)));
            assert!(matches!(refused, Err(Unheard::Refused(e)) if e.code == Code::TooLarge));
            stop.store(true, Ordering::Relaxed);
            assert_eq!(thread.join().unwrap(), ["fine", "still fine"]);
        }
    }

    #[test]
    fn a_wrong_key_opens_nothing() {
        for transport in ALL {
            let dir = scratch("endpoint-key");
            let (stop, thread) = echo(&dir, transport);
            let good = std::fs::read(card_path(&dir)).unwrap();
            let mut card: Card = serde_json::from_slice(&good).unwrap();
            card.key = "0".repeat(64);
            std::fs::write(card_path(&dir), serde_json::to_vec(&card).unwrap()).unwrap();
            assert_eq!(ask_and_wait(&dir, "no", &json!({})), Err(Unheard::Silent));
            std::fs::write(card_path(&dir), good).unwrap();
            stop.store(true, Ordering::Relaxed);
            assert!(thread.join().unwrap().is_empty());
        }
    }

    #[test]
    fn a_stranger_at_the_address_never_sees_the_secret() {
        let dir = scratch("endpoint-stranger");
        std::fs::create_dir_all(card_path(&dir).parent().unwrap()).unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = Address::Tcp(listener.local_addr().unwrap());
        let card = Card { api: OURS, pid: 1, address, key: "k".into() };
        std::fs::write(card_path(&dir), serde_json::to_vec(&card).unwrap()).unwrap();
        let stranger = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"{\"nonce\": \"a\"}\n{\"proof\": \"a\"}\n{\"taken\": true}\n").unwrap();
            let mut all = String::new();
            let _ = stream.read_to_string(&mut all);
            all
        });
        assert_eq!(ask_and_wait(&dir, "tool", &json!({})), Err(Unheard::Silent));
        let heard = stranger.join().unwrap();
        assert!(heard.contains("proof") && !heard.contains("secret") && !heard.contains("g_1"), "{heard}");
    }

    #[test]
    fn a_file_left_by_a_crash_and_an_address_elsewhere_are_not_used() {
        let dir = scratch("endpoint-dead");
        assert_eq!(ask_and_wait(&dir, "tool", &json!({})), Err(Unheard::Dead));
        std::fs::create_dir_all(card_path(&dir).parent().unwrap()).unwrap();
        // Nobody listens there, and no other test can be given this port.
        let nobody = Address::Tcp((Ipv4Addr::LOCALHOST, 1).into());
        let addresses = [nobody, Address::Tcp(([192, 0, 2, 1], 80).into()), Address::Socket(dir.join("no.sock"))];
        for address in addresses {
            let card = Card { api: OURS, pid: 1, address, key: "k".into() };
            std::fs::write(card_path(&dir), serde_json::to_vec(&card).unwrap()).unwrap();
            assert_eq!(ask_and_wait(&dir, "tool", &json!({})), Err(Unheard::Dead));
        }
        std::fs::write(card_path(&dir), "{broken").unwrap();
        assert_eq!(ask_and_wait(&dir, "tool", &json!({})), Err(Unheard::Dead));
    }

    #[test]
    fn an_app_with_another_api_is_named_as_such() {
        let dir = scratch("endpoint-version");
        let (stop, thread) = echo(&dir, Transport::Tcp);
        let mut card: Value = serde_json::from_slice(&std::fs::read(card_path(&dir)).unwrap()).unwrap();
        card["api"] = json!({"version": 3, "oldest": 2});
        card["key"] = json!({"kind": "new"});
        std::fs::write(card_path(&dir), card.to_string()).unwrap();
        let Err(Unheard::Refused(error)) = ask_and_wait(&dir, "tool", &json!({})) else { panic!() };
        assert_eq!((error.code, &error.more["api"]["oldest"]), (Code::UnsupportedVersion, &json!(2)));
        stop.store(true, Ordering::Relaxed);
        thread.join().unwrap();
    }

    #[test]
    fn only_so_many_agents_are_served_at_once() {
        for transport in ALL {
            let dir = scratch("endpoint-many");
            let endpoint = Endpoint::start_on(&dir, &[transport], TIME_TO_ASK, Arc::new(|| ())).unwrap();
            let agent = |n: usize| Session { grant: format!("g_{n}"), ..session() };
            let held: Vec<Pending> =
                (0..MAX_CONNECTIONS).map(|n| ask(&dir, &agent(n), "wait", &json!({})).ok().unwrap()).collect();
            let Err(Unheard::Refused(error)) = ask(&dir, &session(), "more", &json!({})) else { panic!() };
            assert_eq!(error.code, Code::Busy);
            drop(held);
            let freed = (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(20));
                ask(&dir, &session(), "more", &json!({})).is_ok()
            });
            assert!(freed);
            std::thread::sleep(2 * LOOK_AGAIN);
            assert!(endpoint.requests().all(|r| r.tool == "more"), "a call nobody waits for is still there");
        }
    }

    #[test]
    fn an_app_that_closes_answers_the_calls_that_wait() {
        let dir = scratch("endpoint-close");
        let endpoint = Endpoint::start(&dir, || ()).unwrap();
        let waiting = ask(&dir, &session(), "wait", &json!({})).ok().unwrap();
        let taken: Vec<Request> = endpoint.requests().collect();
        drop(endpoint);
        drop(taken);
        let Some(Reply::Failed(error)) = waiting.wait(|| true) else { panic!() };
        assert_eq!(error.code, Code::Unavailable);
        let left: Vec<_> = std::fs::read_dir(agents_dir(&dir)).unwrap().collect();
        assert!(left.is_empty() && !card_path(&dir).exists(), "{left:?}");
    }

    #[test]
    fn a_question_is_taken_away_when_the_agent_stops_waiting() {
        let dir = scratch("endpoint-cancel");
        let canvas = open(&dir).boards.create(Info::new("Plan"));
        let access = crate::grants::Access { may_delete: false, ..everything() };
        let session = grant(&dir, "Vouy", access).1;
        let app = App::start(&dir, Person::Away, Context::default());
        let call = |tool: &str, args: Value, rounds: usize| {
            let mut left = rounds;
            let go_on = || {
                left = left.saturating_sub(1);
                left > 0
            };
            ask(&dir, &session, tool, &args).ok().unwrap().wait(go_on)
        };
        let add = json!({"canvas": canvas, "ops": [{"op": "add", "type": "card", "id": "$a"}]});
        let Some(Reply::Done(done)) = call("apply_canvas_changes", add, 100) else { panic!() };
        let delete = json!({"canvas": canvas, "ids": [done["ids"]["$a"]]});
        assert_eq!(call("delete_canvas_objects", delete, 2), None);
        // Another call is served meanwhile, and the ring for the lost one has time to come.
        assert!(matches!(call("list_canvases", json!({}), 100), Some(Reply::Done(_))));
        std::thread::sleep(3 * LOOK_AGAIN);
        assert_eq!(app.close(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_and_the_socket_are_private_and_a_deep_folder_works_too() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("endpoint-private").join("a".repeat(120));
        std::fs::create_dir_all(&dir).unwrap();
        for dir in [dir, scratch("endpoint-near")] {
            let endpoint = Endpoint::start(&dir, || ()).unwrap();
            let Address::Socket(path) = endpoint.address.clone() else { panic!("no socket") };
            for path in [&path, &card_path(&dir)] {
                assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
            }
            assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
            drop(endpoint);
            assert!(!path.exists());
        }
    }

    #[test]
    fn one_agent_with_many_questions_leaves_room_for_others() {
        let dir = scratch("endpoint-share");
        let endpoint = Endpoint::start(&dir, || ()).unwrap();
        let mut held: Vec<Pending> =
            (0..MAX_FOR_ONE).map(|_| ask(&dir, &session(), "wait", &json!({})).ok().unwrap()).collect();
        let Err(Unheard::Refused(error)) = ask(&dir, &session(), "more", &json!({})) else { panic!() };
        assert_eq!(error.code, Code::Busy);
        let other = Session { grant: "g_2".into(), ..session() };
        assert!(ask(&dir, &other, "other", &json!({})).is_ok());
        endpoint.requests().find(|r| r.tool == "wait").unwrap().reply(Reply::Done(json!(1)));
        assert!(held.remove(0).wait(|| false).is_some() || held.pop().is_some());
        let freed = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            ask(&dir, &session(), "more", &json!({})).is_ok()
        });
        assert!(freed);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_endpoint_can_start_before_the_old_one_is_closed() {
        let dir = scratch("endpoint-again");
        let left = agents_dir(&dir).join("1-app.sock");
        fsx::create_private_dir(&agents_dir(&dir)).unwrap();
        if left.as_os_str().len() <= SOCKET_PATH {
            drop(UnixListener::bind(&left).unwrap());
        }
        let old = Endpoint::start(&dir, || ()).unwrap();
        assert!(!left.exists(), "a socket of a crashed app is still there");
        let new = Endpoint::start(&dir, || ()).unwrap();
        let (done, closed) = channel();
        std::thread::spawn(move || {
            drop(old);
            let _ = done.send(());
        });
        assert_eq!(closed.recv_timeout(Duration::from_secs(10)), Ok(()));
        let waiting = ask(&dir, &session(), "hello", &json!({})).ok().unwrap();
        new.requests().next().unwrap().reply(Reply::Done(json!("new")));
        assert_eq!(waiting.wait(|| true), Some(Reply::Done(json!("new"))));
    }
}
