//! Projects on the person's own Vouy server. A folder there is written
//! `vouy:/<server>/<path>`, so nothing on this computer opens it by mistake. The
//! engine runs on the server and its messages come over one encrypted connection.
//! See `server/` for the other end.

use std::io::Write;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{self, DigitallySignedStruct, SignatureScheme};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Bytes, Message};

use crate::i18n::tr;
use crate::remote_server::RemoteInstance;

const MARK: &str = "vouy:/";
const WAIT: Duration = Duration::from_secs(12);
const PING: Duration = Duration::from_secs(15);
const SILENT: Duration = Duration::from_secs(50);
const MESSAGE: usize = 64 << 20;

type Line = WebSocketStream<TlsStream<TcpStream>>;

/// The server and the folder on it, for a project that is not on this computer.
pub fn split(cwd: &str) -> Option<(&str, &str)> {
    let rest = cwd.strip_prefix(MARK)?;
    let at = rest.find('/')?;
    (at > 0).then(|| rest.split_at(at))
}

pub fn is_remote(cwd: &str) -> bool {
    split(cwd).is_some()
}

pub fn folder(server: &str, path: &str) -> String {
    format!("{MARK}{server}{path}")
}

pub fn servers() -> Vec<RemoteInstance> {
    crate::remote_server::instances().into_iter().filter(|i| i.url.starts_with("vouy://")).collect()
}

pub fn server(id: &str) -> Option<RemoteInstance> {
    servers().into_iter().find(|i| i.id == id)
}

/// Where a server is, and the certificate it must show. Without a pin it needs
/// a certificate the web trusts, as any website does.
#[derive(Clone, Debug, PartialEq)]
struct Address {
    host: String,
    port: u16,
    pin: Option<String>,
    code: Option<String>,
}

fn read_link(link: &str) -> Result<Address, String> {
    let bad = || tr("This is not a link from a Vouy server.");
    let rest = link.trim().strip_prefix("vouy://").ok_or_else(bad)?;
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let place = place.trim_end_matches('/');
    let (mut pin, mut code) = (None, None);
    for (k, v) in query.split('&').filter_map(|p| p.split_once('=')) {
        match k {
            "pin" => pin = Some(v.to_string()),
            "code" => code = Some(v.to_string()),
            _ => {}
        }
    }
    let (host, port) = match place.rsplit_once(':').filter(|(h, _)| !h.contains(':') || h.ends_with(']')) {
        Some((h, p)) => (h, p.parse().map_err(|_| bad())?),
        None => (place, if pin.is_some() { 7332 } else { 443 }),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(['/', '@', ' ']) || host == "pair" {
        return Err(bad());
    }
    if host == "YOUR-SERVER" {
        return Err(tr("Put your server's address in the link first, in place of YOUR-SERVER."));
    }
    Ok(Address { host: host.into(), port, pin, code })
}

impl Address {
    fn url(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        format!("vouy://{host}:{}/{}", self.port, self.pin.as_ref().map(|p| format!("?pin={p}")).unwrap_or_default())
    }
}

/// Trusts one certificate and no other, whoever signed it.
#[derive(Debug)]
struct Pinned {
    pin: String,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(&self, cert: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        if URL_SAFE_NO_PAD.encode(Sha256::digest(cert.as_ref())) == self.pin {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[allow(deprecated)]
fn tls(pin: Option<&str>) -> Result<tokio_rustls::TlsConnector, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().map_err(|e| e.to_string())?;
    let config = match pin {
        Some(pin) => config.dangerous().with_custom_certificate_verifier(Arc::new(Pinned { pin: pin.into(), provider })).with_no_client_auth(),
        None => config.with_root_certificates(rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())).with_no_client_auth(),
    };
    Ok(tokio_rustls::TlsConnector::from(Arc::new(config)))
}

/// Opens a connection, asks one thing and waits for its answer.
async fn open(to: &Address, ask: Value) -> Result<(Line, Value), String> {
    let gone = || crate::tf!("{server} can't be reached. Is your server running?", server = to.host);
    let work = async {
        let tcp = TcpStream::connect((to.host.as_str(), to.port)).await.map_err(|_| gone())?;
        let _ = tcp.set_nodelay(true);
        let name = ServerName::try_from(to.host.clone()).map_err(|_| gone())?;
        let stream = tls(to.pin.as_deref())?.connect(name, tcp).await.map_err(|e| {
            if e.to_string().contains("certificate") { tr("This server shows another certificate than before, so Vouy did not connect. If you set the server up again, connect with a new link.") } else { gone() }
        })?;
        let limits = WebSocketConfig::default().max_message_size(Some(MESSAGE)).max_frame_size(Some(MESSAGE));
        let host = if to.host.contains(':') { format!("[{}]", to.host) } else { to.host.clone() };
        let (mut ws, _) = tokio_tungstenite::client_async_with_config(format!("wss://{host}:{}/", to.port), stream, Some(limits)).await.map_err(|_| gone())?;
        ws.send(Message::text(ask.to_string())).await.map_err(|_| gone())?;
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap_or_default();
                    return if v["ok"] == true { Ok((ws, v)) } else { Err(v["error"].as_str().map_or_else(gone, str::to_string)) };
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                _ => return Err(gone()),
            }
        }
    };
    timeout(WAIT, work).await.unwrap_or_else(|_| Err(gone()))
}

fn run<T>(work: impl Future<Output = T>) -> Result<T, String> {
    Ok(tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?.block_on(work))
}

fn ask(id: &str, mut what: Value) -> Result<Value, String> {
    let s = server(id).ok_or_else(|| tr("This project's server was removed. Connect to it again in Settings."))?;
    what["key"] = json!(s.token);
    run(open(&read_link(&s.url)?, what))?.map(|r| r.1)
}

/// Trades the code in a link for a key of this app's own and keeps the server.
pub fn pair(link: &str) -> Result<RemoteInstance, String> {
    let to = read_link(link)?;
    let code = to.code.clone().ok_or_else(|| tr("This is not a link from a Vouy server."))?;
    let (_, v) = run(open(&to, json!({"do": "pair", "code": code, "name": this_computer()})))??;
    let key = v["key"].as_str().filter(|k| !k.is_empty()).ok_or_else(|| tr("This is not a link from a Vouy server."))?;
    let url = to.url();
    // The same server again keeps its place, so its projects still open.
    let id = servers().into_iter().find(|s| read_link(&s.url).is_ok_and(|a| a.host == to.host && a.port == to.port)).map(|s| s.id);
    let id = match id {
        Some(id) => id,
        None => {
            let mut b = [0u8; 6];
            getrandom::fill(&mut b).map_err(|e| e.to_string())?;
            b.iter().map(|b| format!("{b:02x}")).collect()
        }
    };
    let made = RemoteInstance { id, name: to.host.clone(), url, token: key.into(), active: false };
    crate::remote_server::save_instance(made.clone())?;
    Ok(made)
}

fn this_computer() -> String {
    let name = crate::engine::silent_cmd("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_end_matches(".local").to_string()).unwrap_or_default();
    if name.is_empty() { "Vouy app".into() } else { name }
}

/// The projects on a server, as folders this app can open.
pub fn folders(id: &str) -> Result<Vec<String>, String> {
    let v = ask(id, json!({"do": "folders"}))?;
    let work = v["work"].as_str().unwrap_or("/work").trim_end_matches('/');
    Ok(v["folders"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|n| folder(id, &format!("{work}/{n}"))).collect())
}

pub fn new_folder(id: &str, name: &str) -> Result<String, String> {
    let v = ask(id, json!({"do": "new_folder", "name": name}))?;
    v["path"].as_str().map(|p| folder(id, p)).ok_or_else(|| tr("This server is older or newer than your app. Update both."))
}

/// Starts an engine on the server. What it says can be read from `out`.
pub fn start(id: &str, lines: Receiver<Vec<u8>>, mut out: std::io::PipeWriter, last: Arc<std::sync::Mutex<String>>) -> Result<(), String> {
    let s = server(id).ok_or_else(|| tr("This project's server was removed. Connect to it again in Settings."))?;
    let to = read_link(&s.url)?;
    let (ready, opened) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("vouy-server-line".into()).spawn(move || {
        let _ = run(async move {
            let mut ws = match open(&to, json!({"do": "engine", "key": s.token})).await {
                Ok((ws, _)) => ws,
                Err(e) => { let _ = ready.send(Err(e)); return }
            };
            let _ = ready.send(Ok(()));
            if let Some(why) = carry(&mut ws, forward(lines), &mut out).await {
                *last.lock().unwrap_or_else(|e| e.into_inner()) = why;
            }
            let _ = timeout(Duration::from_secs(1), ws.close(None)).await;
        });
    }).map_err(|e| e.to_string())?;
    opened.recv().unwrap_or_else(|_| Err(tr("Session disconnected")))
}

/// The app sends from any thread, without an async runtime.
fn forward(lines: Receiver<Vec<u8>>) -> tokio::sync::mpsc::UnboundedReceiver<Vec<u8>> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in lines {
            if tx.send(line).is_err() { break }
        }
    });
    rx
}

async fn carry(ws: &mut Line, mut lines: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>, out: &mut std::io::PipeWriter) -> Option<String> {
    let mut heard = Instant::now();
    let mut ping = tokio::time::interval(PING);
    let lost = || Some(tr("The connection to your server was lost. It finishes what it was doing. Open the task again to see it."));
    loop {
        tokio::select! {
            line = lines.recv() => {
                let line = line?;
                if ws.send(Message::text(String::from_utf8_lossy(&line).trim_end().to_string())).await.is_err() { return lost() }
            }
            got = ws.next() => match got {
                Some(Ok(Message::Text(t))) => {
                    heard = Instant::now();
                    if out.write_all(t.as_bytes()).and_then(|()| out.write_all(b"\n")).is_err() { return None }
                }
                Some(Ok(Message::Close(why))) => return why.map(|w| w.reason.to_string()).filter(|w| !w.is_empty()).or_else(lost),
                Some(Ok(_)) => heard = Instant::now(),
                Some(Err(_)) | None => return lost(),
            },
            _ = ping.tick() => {
                if heard.elapsed() > SILENT || ws.send(Message::Ping(Bytes::new())).await.is_err() { return lost() }
            }
        }
    }
}

/// Kept for the thread that hands lines to a server.
pub fn line() -> (Sender<Vec<u8>>, Receiver<Vec<u8>>) {
    std::sync::mpsc::channel()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_names_its_server() {
        let f = folder("a1b2", "/work/site");
        assert_eq!(split(&f), Some(("a1b2", "/work/site")));
        assert_eq!(split(&crate::threads::norm_path(&f)), Some(("a1b2", "/work/site")));
        for local in ["/work/site", "C:\\vouy", "vouy:", "vouy://x", "vouy:/a", ""] {
            assert!(!is_remote(local), "{local}");
        }
        assert!(!std::path::Path::new(&f).exists());
    }

    #[test]
    fn links_are_read_and_others_refused() {
        let a = read_link(" vouy://box.example:7332/?code=c1&pin=p1\n").unwrap();
        assert_eq!((a.host.as_str(), a.port, a.pin.as_deref(), a.code.as_deref()), ("box.example", 7332, Some("p1"), Some("c1")));
        assert_eq!(read_link(&a.url()).unwrap(), Address { code: None, ..a });
        let six = read_link("vouy://[::1]:9/?pin=p").unwrap();
        assert_eq!((six.host.as_str(), six.port, six.url().as_str()), ("::1", 9, "vouy://[::1]:9/?pin=p"));
        assert_eq!(read_link("vouy://vouy.example.com/?code=c").unwrap().port, 443);
        for bad in ["https://x.y", "vouy://", "vouy://pair?url=http://1.2.3.4&token=t", "vouy://a@b/", "vouy://YOUR-SERVER:7332/?code=c&pin=p"] {
            assert!(read_link(bad).is_err(), "{bad}");
        }
    }
}

/// Against a real server: `HOME=<empty folder> VOUY_LINK=<its link> cargo test live_server -- --ignored`
#[cfg(test)]
mod live {
    use super::*;
    use crate::engine::{Engine, Incoming};

    type Heard = futures::channel::mpsc::UnboundedReceiver<(u64, Incoming)>;

    async fn turn(e: &Arc<Engine>, rx: &mut Heard, sid: &str, text: &str) -> (Result<Value, String>, String, usize) {
        let (mut said, mut asked) = (String::new(), 0);
        let work = e.request("session/prompt", json!({"sessionId": sid, "prompt": [{"type": "text", "text": text}]}));
        futures::pin_mut!(work);
        loop {
            match futures::future::select(&mut work, rx.next()).await {
                futures::future::Either::Left((r, _)) => return (r, said, asked),
                futures::future::Either::Right((Some((_, Incoming::Request { id, method, params })), _)) => {
                    assert_eq!(method, "session/request_permission", "a server may ask for nothing else");
                    asked += 1;
                    let yes = params["options"].as_array().unwrap().iter().find(|o| o["kind"] == "allow_once").unwrap()["optionId"].clone();
                    e.respond(id, json!({"outcome": {"outcome": "selected", "optionId": yes}}));
                }
                futures::future::Either::Right((Some((_, Incoming::Notification { params, .. })), _)) => said.push_str(params["update"]["content"]["text"].as_str().unwrap_or_default()),
                futures::future::Either::Right((Some((_, Incoming::Exited(why))), _)) => return (Err(why), said, asked),
                futures::future::Either::Right((None, _)) => return (Err("gone".into()), said, asked),
            }
        }
    }

    #[test]
    #[ignore]
    fn live_server() {
        let link = std::env::var("VOUY_LINK").unwrap();
        let wrong = link.split("&pin=").next().unwrap().to_string() + "&pin=AAAA";
        assert!(pair(&wrong).unwrap_err().contains("another certificate"));
        let s = pair(&link).unwrap();
        assert!(pair(&link).is_err(), "a link works once");
        assert!(run(open(&read_link(&s.url).unwrap(), json!({"do": "folders", "key": "guess"}))).unwrap().is_err());
        let name = format!("site {}", std::process::id());
        let cwd = new_folder(&s.id, &name).unwrap();
        assert!(new_folder(&s.id, &name).is_err() && new_folder(&s.id, "../x").is_err());
        assert!(folders(&s.id).unwrap().contains(&cwd));
        futures::executor::block_on(async {
            let (tx, mut rx) = futures::channel::mpsc::unbounded();
            let e = Engine::spawn_for(&cwd, tx).unwrap();
            assert!(e.remote());
            e.initialize(&cwd).await.unwrap();
            let v = e.request("session/new", json!({"cwd": cwd, "mcpServers": []})).await.unwrap();
            let sid = v["sessionId"].as_str().unwrap().to_string();
            let (r, said, asked) = turn(&e, &mut rx, &sid, "RUN:touch made.txt; pwd; id -u; echo $HOME; cat /data/gate/key.pem 2>&1 | head -c 60:END").await;
            println!("TURN {r:?} asked={asked}\n{said}");
            r.unwrap();
            // The app goes away in the middle of a turn. The server finishes it.
            let slow = e.call("session/prompt", json!({"sessionId": sid, "prompt": [{"type": "text", "text": "SLOW"}]}));
            std::thread::sleep(Duration::from_secs(1));
            e.stop();
            drop(slow);
            let (tx, mut rx) = futures::channel::mpsc::unbounded();
            let e = Engine::spawn_for(&cwd, tx).unwrap();
            e.initialize(&cwd).await.unwrap();
            let load = || e.request("session/load", json!({"sessionId": sid, "cwd": cwd, "mcpServers": []}));
            assert!(load().await.unwrap_err().contains("still working"));
            std::thread::sleep(Duration::from_secs(8));
            load().await.unwrap();
            let mut replay = String::new();
            while let Ok(m) = rx.try_recv() {
                if let (_, Incoming::Notification { params, .. }) = m { replay.push_str(params["update"]["content"]["text"].as_str().unwrap_or_default()); }
            }
            println!("REPLAY {replay}");
            assert!(replay.contains("SLOW") && replay.contains("hello"), "the finished turn is there");
        });
    }
}
