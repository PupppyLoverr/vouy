//! Helpers for tests: empty folders and a small HTTP server on this computer.
#![allow(dead_code)]

use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// An empty folder of its own for one test, inside the system's temporary folder.
pub fn folder(name: &str) -> PathBuf {
    static OLD: std::sync::Once = std::sync::Once::new();
    OLD.call_once(|| {
        // What earlier runs left. A run takes seconds, so nobody needs a folder this old.
        for entry in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
            let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > Duration::from_secs(600)));
            if old && entry.file_name().to_string_lossy().starts_with("vouy-connect-") {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    });
    let dir = std::env::temp_dir().join(format!("vouy-connect-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// One request as the server got it.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub method: String,
    /// With the query.
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Address of the server, for links in answers.
    pub base: String,
}

impl Asked {
    pub fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map_or("", |(_, v)| v)
    }

    pub fn has(&self, name: &str) -> bool {
        self.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| panic!("{} {} has no JSON body ({e}): {}", self.method, self.path, self.text()))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// "GET /path", for matching.
    pub fn line(&self) -> String {
        format!("{} {}", self.method, self.path)
    }

    /// One field of a multipart body.
    pub fn part(&self, name: &str) -> Option<Vec<u8>> {
        let mark = format!("--{}", self.header("content-type").split("boundary=").nth(1)?.trim_matches('"'));
        let find = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).position(|w| w == needle);
        let mut rest = &self.body[..];
        while let Some(at) = find(rest, mark.as_bytes()) {
            rest = &rest[at + mark.len()..];
            let end = find(rest, mark.as_bytes())?;
            let head = find(&rest[..end], b"\r\n\r\n")?;
            if String::from_utf8_lossy(&rest[..head]).contains(&format!("name=\"{name}\"")) {
                return Some(rest[head + 4..end - 2].to_vec());
            }
        }
        None
    }

    pub fn part_text(&self, name: &str) -> String {
        self.part(name).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
    }
}

type Script = Box<dyn FnOnce(&mut Chunks) + Send>;

pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    stream: Option<Script>,
}

/// Writes a chunked body piece by piece.
pub struct Chunks<'a>(&'a mut TcpStream);

impl Chunks<'_> {
    /// Returns false when the client has gone.
    pub fn send(&mut self, text: &str) -> bool {
        write!(self.0, "{:x}\r\n{text}\r\n", text.len()).and_then(|_| self.0.flush()).is_ok()
    }

    pub fn event(&mut self, value: &Value) -> bool {
        self.send(&format!("event: message\ndata: {value}\n\n"))
    }

    /// Waits until the client closes the connection. False when it is still open after the time.
    pub fn closed_within(&mut self, limit: Duration) -> bool {
        let _ = self.0.set_read_timeout(Some(limit));
        matches!(self.0.read(&mut [0; 16]), Ok(0)) || !self.send(": still there\n\n")
    }
}

impl Answer {
    pub fn status(status: u16) -> Answer {
        Answer { status, headers: vec![], body: vec![], stream: None }
    }

    pub fn json(value: Value) -> Answer {
        Self::bytes("application/json", value.to_string())
    }

    pub fn bytes(mime: &str, body: impl Into<Vec<u8>>) -> Answer {
        Answer { status: 200, headers: vec![("Content-Type".into(), mime.into())], body: body.into(), stream: None }
    }

    /// Server-sent events written by `script`, which may take its time.
    pub fn events(script: impl FnOnce(&mut Chunks) + Send + 'static) -> Answer {
        Answer { status: 200, headers: vec![("Content-Type".into(), "text/event-stream".into())], body: vec![], stream: Some(Box::new(script)) }
    }

    pub fn with(mut self, name: &str, value: &str) -> Answer {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn code(mut self, status: u16) -> Answer {
        self.status = status;
        self
    }
}

/// An HTTP server that keeps every request it got.
pub struct Mock {
    pub url: String,
    address: SocketAddr,
    asked: Arc<Mutex<Vec<Asked>>>,
    stop: Arc<AtomicBool>,
}

impl Mock {
    pub fn start(handler: impl Fn(&Asked) -> Answer + Send + Sync + 'static) -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let url = format!("http://{address}");
        let asked = Arc::new(Mutex::new(vec![]));
        let stop = Arc::new(AtomicBool::new(false));
        let (handler, log, end, base) = (Arc::new(handler), asked.clone(), stop.clone(), url.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if end.load(Ordering::SeqCst) {
                    return;
                }
                let (handler, log, base) = (handler.clone(), log.clone(), base.clone());
                std::thread::spawn(move || serve(stream, &*handler, &log, &base));
            }
        });
        Mock { url, address, asked, stop }
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    /// The requests whose "METHOD /path" starts with this.
    pub fn matching(&self, start: &str) -> Vec<Asked> {
        self.asked().into_iter().filter(|a| a.line().starts_with(start)).collect()
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.address);
    }
}

fn serve(mut stream: TcpStream, handler: &(dyn Fn(&Asked) -> Answer + Send + Sync), log: &Mutex<Vec<Asked>>, base: &str) {
    let _ = stream.set_nodelay(true);
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    while let Some(asked) = read_request(&mut reader, base) {
        log.lock().unwrap().push(asked.clone());
        let answer = handler(&asked);
        let mut head = format!("HTTP/1.1 {} Test\r\n", answer.status);
        for (name, value) in &answer.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        if let Some(script) = answer.stream {
            head.push_str("Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n");
            if stream.write_all(head.as_bytes()).is_ok() {
                script(&mut Chunks(&mut stream));
                let _ = stream.write_all(b"0\r\n\r\n");
            }
            return;
        }
        head.push_str(&format!("Content-Length: {}\r\n\r\n", answer.body.len()));
        let mut all = head.into_bytes();
        all.extend_from_slice(&answer.body);
        if stream.write_all(&all).is_err() {
            return;
        }
    }
}

fn read_request(reader: &mut BufReader<TcpStream>, base: &str) -> Option<Asked> {
    let mut line = String::new();
    reader.read_line(&mut line).ok().filter(|n| *n > 0)?;
    let mut words = line.split(' ');
    let mut asked = Asked { method: words.next()?.into(), path: words.next()?.into(), base: base.into(), ..Default::default() };
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim_end().split_once(':') else { break };
        asked.headers.push((name.into(), value.trim().into()));
    }
    assert!(!asked.has("transfer-encoding"), "requests must have a length");
    asked.body = vec![0; asked.header("content-length").parse().unwrap_or(0)];
    reader.read_exact(&mut asked.body).ok()?;
    Some(asked)
}
