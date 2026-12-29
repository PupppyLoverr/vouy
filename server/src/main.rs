//! Vouy on your own server. It runs the engine and passes its messages to the
//! app over one encrypted connection. The engine and all it starts run as
//! another user, who can't read this program's keys.

mod gate;
mod setup;

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use gate::Gate;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::time::{Instant, timeout};
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::{TlsAcceptor, rustls};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode};
use tokio_tungstenite::tungstenite::{Bytes, Message};

const HELLO: Duration = Duration::from_secs(10);
const PING: Duration = Duration::from_secs(20);
/// Two missed pings and the app counts as gone.
const SILENT: Duration = Duration::from_secs(50);
/// Work goes on without the app, but not forever.
const ALONE: Duration = Duration::from_secs(12 * 60 * 60);
const CONNECTIONS: usize = 128;
const MESSAGE: usize = 64 << 20;

struct Config {
    listen: String,
    data: PathBuf,
    work: PathBuf,
    engine: PathBuf,
    /// The user the engine runs as, when this program started as root.
    user: Option<u32>,
    host: Option<String>,
    /// Another program in front does the encryption.
    proxied: bool,
}

struct Server {
    config: Config,
    gate: Gate,
    /// Tasks that go on after their app left.
    alone: Mutex<HashSet<String>>,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn is_root() -> bool {
    // The owner of a new process's own folder is who runs it.
    #[cfg(target_os = "linux")]
    return std::fs::metadata("/proc/self").is_ok_and(|m| std::os::unix::fs::MetadataExt::uid(&m) == 0);
    #[cfg(not(target_os = "linux"))]
    false
}

impl Config {
    fn read() -> Self {
        let data = PathBuf::from(env("VOUY_DATA").unwrap_or_else(|| "/data".into()));
        Self {
            listen: env("VOUY_LISTEN").unwrap_or_else(|| "0.0.0.0:7332".into()),
            work: PathBuf::from(env("VOUY_WORK").unwrap_or_else(|| "/work".into())),
            engine: PathBuf::from(env("VOUY_ENGINE").unwrap_or_else(|| "vouy".into())),
            user: is_root().then(|| env("VOUY_USER").and_then(|u| u.parse().ok()).unwrap_or(10001)),
            host: env("VOUY_HOST"),
            proxied: env("VOUY_PROXIED").is_some_and(|v| v == "1" || v == "true"),
            data,
        }
    }

    fn home(&self) -> PathBuf {
        self.data.join("home")
    }

    /// A program that runs as the engine's user, in the engine's home.
    fn command(&self, program: &Path) -> Command {
        let mut c = Command::new(program);
        c.env("HOME", self.home()).current_dir(&self.work).stdin(Stdio::null());
        if let Some(user) = self.user {
            c.uid(user).gid(user);
        }
        c
    }

    async fn as_engine_user(&self, args: &[&str]) -> Result<(), String> {
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut c = self.command(&me);
        let out = c.args(args).stdout(Stdio::inherit()).stderr(Stdio::piped()).output().await.map_err(|e| e.to_string())?;
        let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if !out.status.success() {
            return Err(said);
        }
        if !said.is_empty() {
            println!("{said}");
        }
        Ok(())
    }

    fn port(&self) -> &str {
        self.listen.rsplit(':').next().unwrap_or("7332")
    }
}

fn link(config: &Config, gate: &Gate) -> Result<String, String> {
    let code = gate.new_code()?;
    let host = config.host.clone().unwrap_or_else(|| "YOUR-SERVER".into());
    if config.proxied {
        return Ok(format!("vouy://{host}/?code={code}"));
    }
    let host = if host.starts_with('[') && host.ends_with(']') || !host.contains(':') { format!("{host}:{}", config.port()) } else { host };
    let (cert, _) = gate.certificate()?;
    let cert = CertificateDer::from_pem_slice(cert.as_bytes()).map_err(|e| format!("The certificate can't be read: {e}"))?;
    Ok(format!("vouy://{host}/?code={code}&pin={}", gate::hash(&cert)))
}

fn show_link(config: &Config, gate: &Gate) -> Result<(), String> {
    println!("\nConnect the Vouy app: Settings, General, Your servers. Paste this link. It works once, for one hour.\n\n  {}\n", link(config, gate)?);
    if config.host.is_none() {
        println!("Put your server's address in place of YOUR-SERVER, or set VOUY_HOST to it.\n");
    }
    Ok(())
}

async fn ready(config: &Config) -> Result<(), String> {
    for dir in [&config.work, &config.home()] {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        #[cfg(unix)]
        if let Some(user) = config.user
            && std::fs::metadata(dir).is_ok_and(|m| std::os::unix::fs::MetadataExt::uid(&m) != user)
        {
            std::os::unix::fs::chown(dir, Some(user), Some(user)).map_err(|e| format!("Can't hand {} to the engine: {e}", dir.display()))?;
        }
    }
    config.as_engine_user(&["setup"]).await
}

#[allow(deprecated)]
fn tls(gate: &Gate) -> Result<TlsAcceptor, String> {
    let (cert, key) = gate.certificate()?;
    let cert = CertificateDer::from_pem_slice(cert.as_bytes()).map_err(|e| e.to_string())?;
    let key = PrivateKeyDer::from_pem_slice(key.as_bytes()).map_err(|e| e.to_string())?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_no_client_auth().with_single_cert(vec![cert], key))
        .map_err(|e| e.to_string())?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

async fn serve(config: Config) -> Result<(), String> {
    let gate = Gate::open(&config.data)?;
    ready(&config).await?;
    let acceptor = if config.proxied { None } else { Some(tls(&gate)?) };
    let listener = TcpListener::bind(&config.listen).await.map_err(|e| format!("Can't listen on {}: {e}", config.listen))?;
    println!("Vouy server {} on {}", env!("CARGO_PKG_VERSION"), config.listen);
    if config.proxied {
        println!("VOUY_PROXIED is on: this port is not encrypted. Only your proxy may reach it.");
    }
    if gate.devices().is_empty() {
        show_link(&config, &gate)?;
    }
    let server = Arc::new(Server { config, gate, alone: Mutex::default() });
    let free = Arc::new(tokio::sync::Semaphore::new(CONNECTIONS));
    let mut stop = std::pin::pin!(stopped());
    loop {
        let (tcp, from) = tokio::select! {
            _ = &mut stop => return Ok(()),
            got = listener.accept() => match got {
                Ok(got) => got,
                Err(_) => { tokio::time::sleep(Duration::from_millis(100)).await; continue }
            },
        };
        let Ok(permit) = free.clone().try_acquire_owned() else { continue };
        let (server, acceptor) = (server.clone(), acceptor.clone());
        tokio::spawn(async move {
            let _permit = permit;
            let _ = tcp.set_nodelay(true);
            match acceptor {
                Some(tls) => {
                    if let Ok(Ok(stream)) = timeout(HELLO, tls.accept(tcp)).await {
                        welcome(server, stream, from).await;
                    }
                }
                None => welcome(server, tcp, from).await,
            }
        });
    }
}

async fn stopped() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

/// The first message says who it is and what it wants.
async fn welcome<S: AsyncRead + AsyncWrite + Unpin>(server: Arc<Server>, stream: S, from: SocketAddr) {
    let limits = WebSocketConfig::default().max_message_size(Some(MESSAGE)).max_frame_size(Some(MESSAGE));
    let Ok(Ok(mut ws)) = timeout(HELLO, tokio_tungstenite::accept_async_with_config(stream, Some(limits))).await else { return };
    let Ok(Some(Ok(Message::Text(first)))) = timeout(HELLO, ws.next()).await else { return };
    let ask: Value = serde_json::from_str(&first).unwrap_or_default();
    let word = |k: &str| ask[k].as_str().unwrap_or_default();
    let key = word("key").to_string();
    let answer = match word("do") {
        "pair" => server.gate.pair(word("code"), word("name")).map(|key| {
            println!("Connected: {}", word("name").chars().filter(|c| !c.is_control()).take(60).collect::<String>());
            json!({"key": key})
        }),
        _ if !server.gate.knows(&key) => {
            println!("Refused {}", from.ip());
            Err("This server doesn't know your app. Connect again with a new link.".into())
        }
        "folders" => Ok(folders(&server.config.work)),
        "new_folder" => new_folder(&server.config, word("name")).await,
        "engine" => {
            match engine(server.clone(), &mut ws, &key).await {
                Ok(()) => return,
                Err(e) => Err(e),
            }
        }
        _ => Err("This server is older or newer than your app. Update both.".into()),
    };
    let _ = ws.send(said(answer)).await;
    let _ = ws.close(None).await;
}

fn said(answer: Result<Value, String>) -> Message {
    let v = match answer {
        Ok(mut v) => { v["ok"] = json!(true); v }
        Err(e) => json!({"ok": false, "error": e}),
    };
    Message::text(v.to_string())
}

fn folders(work: &Path) -> Value {
    let mut names: Vec<String> = std::fs::read_dir(work).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && n != "lost+found")
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    json!({"work": work, "folders": names})
}

async fn new_folder(config: &Config, name: &str) -> Result<Value, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 100 || name.starts_with(['.', '-']) || name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return Err("Pick a name without slashes.".into());
    }
    let path = config.work.join(name);
    config.as_engine_user(&["mkdir", &path.to_string_lossy()]).await?;
    Ok(json!({"path": path}))
}

/// What is known about the messages that went by.
#[derive(Default)]
struct Seen {
    /// Turns the engine still works on: the request's id and its task.
    turns: HashMap<String, String>,
}

impl Seen {
    /// What to answer at once instead of asking the engine.
    fn heard_app(&mut self, line: &str, alone: &Mutex<HashSet<String>>) -> Option<Value> {
        let v: Value = serde_json::from_str(line).ok()?;
        let task = v["params"]["sessionId"].as_str().unwrap_or_default();
        match v["method"].as_str()? {
            "session/prompt" => {
                self.turns.insert(v["id"].to_string(), task.to_string());
                None
            }
            "session/load" | "session/resume" if alone.lock().unwrap().contains(task) => Some(json!({
                "jsonrpc": "2.0", "id": v["id"],
                "error": {"code": -32000, "message": "Your server is still working on this task. Open it again in a moment"}
            })),
            _ => None,
        }
    }

    /// The answer for an engine that asks something while no app is there.
    fn heard_engine(&mut self, line: &str) -> Option<Value> {
        let v: Value = serde_json::from_str(line).ok()?;
        let id = v.get("id").filter(|i| !i.is_null())?;
        match v["method"].as_str() {
            None => { self.turns.remove(&id.to_string()); None }
            Some("session/request_permission") => Some(json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": {"outcome": "cancelled"}}})),
            Some(_) => Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "No app is connected"}})),
        }
    }
}

async fn engine<S: AsyncRead + AsyncWrite + Unpin>(server: Arc<Server>, ws: &mut WebSocketStream<S>, key: &str) -> Result<(), String> {
    let mut command = server.config.command(&server.config.engine);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.arg("acp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("The engine didn't start: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let mut lines = BufReader::new(child.stdout.take().ok_or("no stdout")?).split(b'\n');
    let mut stderr = child.stderr.take().ok_or("no stderr")?;
    let last_words = Arc::new(Mutex::new(Vec::<u8>::new()));
    let words = last_words.clone();
    tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = stderr.read(&mut buf).await {
            let mut w = words.lock().unwrap();
            w.extend_from_slice(&buf[..n]);
            let extra = w.len().saturating_sub(4000);
            w.drain(..extra);
        }
    });
    let mut seen = Seen::default();
    let mut here = ws.send(said(Ok(json!({})))).await.is_ok();
    let mut heard = Instant::now();
    let mut ping = tokio::time::interval(PING);
    let mut ended = false;
    while here {
        tokio::select! {
            got = ws.next() => match got {
                Some(Ok(Message::Text(line))) => {
                    heard = Instant::now();
                    if let Some(answer) = seen.heard_app(&line, &server.alone) {
                        here = ws.send(Message::text(answer.to_string())).await.is_ok();
                    } else if stdin.write_all(line.trim_end().as_bytes()).await.is_err() || stdin.write_all(b"\n").await.is_err() {
                        ended = true;
                        break;
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => here = false,
                Some(Ok(_)) => heard = Instant::now(),
            },
            line = lines.next_segment() => match line {
                Ok(Some(line)) => {
                    let text = String::from_utf8_lossy(&line);
                    seen.heard_engine(&text);
                    here = matches!(timeout(SILENT, ws.send(Message::text(text.into_owned()))).await, Ok(Ok(())));
                }
                _ => { ended = true; break }
            },
            _ = ping.tick() => {
                // A device that was removed is cut off, also in the middle of a task.
                if !server.gate.knows(key) {
                    seen.turns.clear();
                    break;
                }
                here = heard.elapsed() < SILENT && ws.send(Message::Ping(Bytes::new())).await.is_ok();
            }
        }
    }
    if ended {
        let text = last_words.lock().unwrap().clone();
        let tail = String::from_utf8_lossy(&text).lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default().chars().take(40).collect::<String>();
        let _ = ws.close(Some(CloseFrame { code: CloseCode::Normal, reason: tail.into() })).await;
    } else if !here && !seen.turns.is_empty() {
        let tasks: Vec<String> = seen.turns.values().cloned().collect();
        server.alone.lock().unwrap().extend(tasks.iter().cloned());
        let _ = timeout(ALONE, async {
            while !seen.turns.is_empty() {
                let Ok(Some(line)) = lines.next_segment().await else { break };
                if let Some(answer) = seen.heard_engine(&String::from_utf8_lossy(&line))
                    && stdin.write_all(format!("{answer}\n").as_bytes()).await.is_err()
                {
                    break;
                }
            }
        })
        .await;
        close(child, stdin, lines).await;
        server.alone.lock().unwrap().retain(|t| !tasks.contains(t));
        return Ok(());
    } else {
        let _ = timeout(Duration::from_secs(2), ws.close(None)).await;
    }
    close(child, stdin, lines).await;
    Ok(())
}

/// Closing its input lets the engine save first.
async fn close(mut child: tokio::process::Child, stdin: tokio::process::ChildStdin, mut lines: tokio::io::Split<BufReader<tokio::process::ChildStdout>>) {
    drop(stdin);
    let saved = timeout(Duration::from_secs(10), async {
        while let Ok(Some(_)) = lines.next_segment().await {}
        child.wait().await
    })
    .await;
    if saved.is_err() {
        let _ = child.kill().await;
    }
}

const HELP: &str = "vouy-server          Run the server
vouy-server link     Make a new link for the Vouy app
vouy-server devices  List the apps that can connect
vouy-server remove NAME
                     Cut an app off";

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let config = Config::read();
    let done = match args[..] {
        [] | ["serve"] => serve(config).await,
        ["link"] => Gate::open(&config.data).and_then(|g| show_link(&config, &g)),
        ["devices"] => Gate::open(&config.data).map(|g| g.devices().iter().for_each(|(_, name)| println!("{name}"))),
        ["remove", name] => Gate::open(&config.data).and_then(|g| match g.remove(name) {
            0 => Err(format!("No app is called {name}.")),
            n => { println!("Removed {n}. It is cut off within {} seconds.", PING.as_secs()); Ok(()) }
        }),
        ["health"] => TcpStream::connect(format!("127.0.0.1:{}", config.port())).await.map(drop).map_err(|e| e.to_string()),
        ["setup"] => setup::run(&config.home()),
        ["mkdir", path] => std::fs::create_dir(path).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { "There is a project with this name already.".into() } else { e.to_string() }),
        _ => { println!("{HELP}"); Ok(()) }
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
