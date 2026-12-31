use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{Duration, timeout};

use super::{Answer, Live, unknown};
use crate::{Server, WsIdentity};

pub mod procs;

const TITLE: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub port: u16,
    pub pid: u32,
    pub cwd: PathBuf,
    pub project: String,
    pub command: String,
    pub since: u64,
}

pub async fn live(at: &Live, verb: &str, _ask: &Value) -> Answer {
    match verb {
        "list" => list(&at.server).await,
        _ => Err(unknown()),
    }
}

pub fn own_port(server: &Server) -> u16 {
    server.config.listen.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(7332)
}

pub fn found(work: &Path, skip: u16) -> Vec<Site> {
    let Ok(work) = work.canonicalize() else { return vec![] };
    let all = procs::all();
    let by_pid: HashMap<u32, &procs::Proc> = all.iter().map(|p| (p.pid, p)).collect();
    let mut seen: HashMap<u16, Site> = HashMap::new();
    for (port, pid) in procs::listening() {
        if port == skip || seen.contains_key(&port) {
            continue;
        }
        let Some(cwd) = procs::cwd(pid).and_then(|c| c.canonicalize().ok()) else { continue };
        let Ok(rest) = cwd.strip_prefix(&work) else { continue };
        let Some(project) = rest.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()) else { continue };
        let p = by_pid.get(&pid);
        seen.insert(port, Site {
            port,
            pid,
            cwd: work.join(&project),
            project,
            command: p.map(|p| procs::short(&p.command)).unwrap_or_default(),
            since: p.map_or(0, |p| p.since),
        });
    }
    let mut v: Vec<Site> = seen.into_values().collect();
    v.sort_by_key(|s| s.port);
    v.truncate(super::studio::MOST_ROWS);
    v
}

pub fn title_in(html: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    let start = low.find("<title")?;
    let open = low[start..].find('>')? + start + 1;
    let end = low[open..].find("</title>")? + open;
    let t = html.get(open..end)?.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&#39;", "'").replace("&quot;", "\"");
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
    (!t.is_empty()).then_some(t)
}

async fn title(port: u16) -> Option<String> {
    let go = async {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
        s.write_all(format!("GET / HTTP/1.1\r\nHost: localhost:{port}\r\nAccept: text/html\r\nConnection: close\r\n\r\n").as_bytes()).await.ok()?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        while buf.len() < 256 << 10 {
            match s.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
            if buf.windows(8).any(|w| w.eq_ignore_ascii_case(b"</title>")) {
                break;
            }
        }
        title_in(&String::from_utf8_lossy(&buf))
    };
    timeout(TITLE, go).await.ok().flatten()
}

async fn list(server: &Arc<Server>) -> Answer {
    let (work, skip) = (server.config.work.clone(), own_port(server));
    let sites = tokio::task::spawn_blocking(move || found(&work, skip)).await.map_err(|_| "The list could not be made.".to_string())?;
    let titles = futures_util::future::join_all(sites.iter().map(|s| title(s.port))).await;
    let rows: Vec<Value> = sites
        .iter()
        .zip(titles)
        .map(|(s, t)| json!({"port": s.port, "url": format!("localhost:{}", s.port), "project": s.project, "cwd": s.cwd, "title": t, "command": s.command, "pid": s.pid, "since": s.since}))
        .collect();
    Ok(json!({"sites": rows, "proxy": {"user": "vouy"}}))
}

pub fn target(raw: &str) -> Result<(&'static str, u16), String> {
    let (host, port) = raw.rsplit_once(':').ok_or("Say which port to open, like localhost:3000.")?;
    let port: u16 = port.parse().ok().filter(|p| *p > 0).ok_or("That is not a port number.")?;
    let host = match host.to_ascii_lowercase().as_str() {
        "localhost" | "127.0.0.1" => "127.0.0.1",
        "[::1]" => "::1",
        _ => return Err("Only sites on this computer can be opened, like localhost:3000.".into()),
    };
    Ok((host, port))
}

pub fn password(headers: &HashMap<String, String>) -> Option<String> {
    let v = headers.get("proxy-authorization")?;
    let (scheme, data) = v.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let raw = base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()?;
    let text = String::from_utf8(raw).ok()?;
    text.split_once(':').map(|(_, p)| p.to_string()).filter(|p| !p.is_empty())
}

fn may(server: &Server, who: &WsIdentity) -> bool {
    let f = server.org.snapshot().features;
    who.still_valid(server) && (matches!(who, WsIdentity::GateKey(_)) || (f.allow_mobile_app && f.allow_browser_preview))
}

async fn say<S: AsyncWrite + Unpin>(stream: &mut S, status: &str, extra: &str, words: &str) {
    let reply = format!("HTTP/1.1 {status}\r\n{extra}Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{words}", words.len());
    let _ = stream.write_all(reply.as_bytes()).await;
    let _ = stream.shutdown().await;
}

pub async fn tunnel<S: AsyncRead + AsyncWrite + Unpin>(server: Arc<Server>, mut stream: S, raw: &str, headers: &HashMap<String, String>, rest: Vec<u8>) {
    let who = match password(headers).map(|p| crate::authenticate_ws_credential(&server, &p)) {
        Some(Ok(who)) if may(&server, &who) => who,
        Some(Ok(_)) => return say(&mut stream, "403 Forbidden", "", "Opening sites from the phone is turned off for you.").await,
        _ => return say(&mut stream, "407 Proxy Authentication Required", "Proxy-Authenticate: Basic realm=\"Vouy\"\r\n", "Sign in with your app key.").await,
    };
    drop(who);
    let (host, port) = match target(raw) {
        Ok(t) => t,
        Err(e) => return say(&mut stream, "403 Forbidden", "", &e).await,
    };
    let (work, skip) = (server.config.work.clone(), own_port(&server));
    let open = tokio::task::spawn_blocking(move || found(&work, skip).iter().any(|s| s.port == port)).await.unwrap_or(false);
    if !open {
        return say(&mut stream, "403 Forbidden", "", "No project on this computer is serving that port.").await;
    }
    let mut up = match timeout(Duration::from_secs(5), TcpStream::connect((host, port))).await {
        Ok(Ok(up)) => up,
        _ => match timeout(Duration::from_secs(5), TcpStream::connect((if host == "::1" { "127.0.0.1" } else { "::1" }, port))).await {
            Ok(Ok(up)) => up,
            _ => return say(&mut stream, "502 Bad Gateway", "", "That site is not answering.").await,
        },
    };
    if stream.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await.is_err() {
        return;
    }
    if !rest.is_empty() && up.write_all(&rest).await.is_err() {
        return;
    }
    let _ = tokio::io::copy_bidirectional(&mut stream, &mut up).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_computer_is_reached() {
        assert_eq!(target("localhost:3000"), Ok(("127.0.0.1", 3000)));
        assert_eq!(target("127.0.0.1:5173"), Ok(("127.0.0.1", 5173)));
        assert_eq!(target("[::1]:8080"), Ok(("::1", 8080)));
        for bad in ["example.com:443", "localhost.evil.com:80", "10.0.0.2:22", "localhost", "localhost:0", "localhost:99999", "0.0.0.0:80", "[::]:80"] {
            assert!(target(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn the_accept_path_hands_connect_over_with_what_came_after() {
        let (mut a, mut b) = tokio::io::duplex(4096);
        a.write_all(b"CONNECT localhost:3000 HTTP/1.1\r\nHost: localhost:3000\r\nProxy-Authorization: Basic dm91eTprZXk=\r\n\r\nGET / HTTP/1.1\r\n").await.unwrap();
        match crate::read_incoming(&mut b).await {
            Ok(crate::Incoming::Connect(target, headers, rest)) => {
                assert_eq!(target, "localhost:3000");
                assert_eq!(password(&headers).as_deref(), Some("key"));
                assert_eq!(rest, b"GET / HTTP/1.1\r\n");
            }
            _ => panic!("CONNECT was not handed over"),
        }
        a.write_all(b"GET /health HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
        assert!(matches!(crate::read_incoming(&mut b).await, Ok(crate::Incoming::Http(_))));
    }

    #[test]
    fn the_key_comes_from_basic_proxy_auth() {
        let mut h = HashMap::new();
        assert_eq!(password(&h), None);
        h.insert("proxy-authorization".to_string(), format!("Basic {}", base64::engine::general_purpose::STANDARD.encode("vouy:k-123:x")));
        assert_eq!(password(&h).as_deref(), Some("k-123:x"));
        h.insert("proxy-authorization".to_string(), "Bearer abc".to_string());
        assert_eq!(password(&h), None);
        h.insert("proxy-authorization".to_string(), format!("basic {}", base64::engine::general_purpose::STANDARD.encode("vouy:")));
        assert_eq!(password(&h), None);
    }

    #[test]
    fn titles_and_projects_are_found() {
        assert_eq!(title_in("<html><head><TITLE> Aurora &amp; co\n</title>").as_deref(), Some("Aurora & co"));
        assert_eq!(title_in("<p>none</p>"), None);
        let dir = std::env::temp_dir().join(format!("vouy-sites-{}", std::process::id()));
        let project = dir.join("aurora");
        std::fs::create_dir_all(&project).unwrap();
        let mut child = std::process::Command::new("python3")
            .args(["-uc", "import socket,time\ns=socket.socket();s.bind(('127.0.0.1',0));s.listen();print(s.getsockname()[1]);time.sleep(30)"])
            .current_dir(&project)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line).unwrap();
        let port: u16 = line.trim().parse().unwrap();
        let mut got = vec![];
        for _ in 0..50 {
            got = found(&dir, 1);
            if !got.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!((got[0].port, got[0].project.as_str(), got[0].pid), (port, "aurora", child.id()));
    }
}
