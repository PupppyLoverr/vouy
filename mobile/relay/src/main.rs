mod apns;
mod check;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use apns::{Hosts, Signer};
use check::Limit;

const HELP: &str = "vouy-push-relay

Signs Vouy's encrypted phone notifications with your Apple push key and sends them to Apple.
It keeps nothing on disk and never sees what a notification says.

Settings (environment):
  APNS_KEY_FILE   the .p8 key file from Apple (required)
  APNS_KEY_ID     its key id (required)
  APNS_TEAM_ID    your team id (required)
  RELAY_TOPICS    app bundle ids that may be used, comma separated (default uy.vo.mobile)
  RELAY_LISTEN    address to listen on (default 127.0.0.1:8740)
  RELAY_PER_TOKEN messages a minute for one phone (default 30)
  RELAY_PER_ADDR  messages a minute from one address (default 600)
  RELAY_PROXIED   set to 1 when an HTTPS proxy in front adds X-Forwarded-For
  APNS_HOST, APNS_SANDBOX_HOST  Apple's addresses, for tests

Put it behind HTTPS and set VOUY_PUSH_RELAY to its address on each Vouy server.";

const MAX_HEAD: usize = 8 * 1024;
const MAX_BODY: usize = 16 * 1024;
const BUSY: usize = 64;

pub struct Relay {
    pub signer: Signer,
    pub hosts: Hosts,
    pub topics: Vec<String>,
    pub per_token: Mutex<Limit>,
    pub per_addr: Mutex<Limit>,
    pub open: AtomicUsize,
    pub proxied: bool,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn number(name: &str, default: usize) -> usize {
    env(name).and_then(|v| v.parse().ok()).filter(|n| *n > 0).unwrap_or(default)
}

fn setup() -> Result<(Relay, String), String> {
    let file = env("APNS_KEY_FILE").ok_or("Set APNS_KEY_FILE to your .p8 key from Apple.")?;
    let pem = std::fs::read_to_string(&file).map_err(|_| format!("Can't read {file}."))?;
    let signer = Signer::new(&pem, &env("APNS_KEY_ID").unwrap_or_default(), &env("APNS_TEAM_ID").unwrap_or_default())?;
    let hosts = Hosts {
        production: env("APNS_HOST").unwrap_or_else(|| "https://api.push.apple.com".into()).trim_end_matches('/').into(),
        sandbox: env("APNS_SANDBOX_HOST").unwrap_or_else(|| "https://api.sandbox.push.apple.com".into()).trim_end_matches('/').into(),
    };
    let topics = env("RELAY_TOPICS").unwrap_or_else(|| "uy.vo.mobile".into()).split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect();
    let relay = Relay {
        signer,
        hosts,
        topics,
        per_token: Mutex::new(Limit::new(number("RELAY_PER_TOKEN", 30), Duration::from_secs(60))),
        per_addr: Mutex::new(Limit::new(number("RELAY_PER_ADDR", 600), Duration::from_secs(60))),
        open: AtomicUsize::new(0),
        proxied: env("RELAY_PROXIED").is_some_and(|v| v == "1"),
    };
    Ok((relay, env("RELAY_LISTEN").unwrap_or_else(|| "127.0.0.1:8740".into())))
}

fn main() {
    if std::env::args().nth(1).is_some_and(|a| a == "-h" || a == "--help") {
        println!("{HELP}");
        return;
    }
    let (relay, listen) = match setup() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    let listener = match TcpListener::bind(&listen) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Can't listen on {listen}: {e}");
            std::process::exit(2);
        }
    };
    println!("Relay listening on {listen}");
    serve(listener, Arc::new(relay));
}

pub fn serve(listener: TcpListener, relay: Arc<Relay>) {
    for stream in listener.incoming().flatten() {
        if relay.open.load(Ordering::Relaxed) >= BUSY {
            let mut s = stream;
            let _ = reply(&mut s, 503, &json!({"ok": false, "error": "busy"}));
            continue;
        }
        relay.open.fetch_add(1, Ordering::Relaxed);
        let r = relay.clone();
        std::thread::spawn(move || {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
            let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
            handle(&r, &mut s);
            r.open.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

fn reply(s: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    let text = body.to_string();
    let word = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        410 => "Gone",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Bad Gateway",
    };
    write!(s, "HTTP/1.1 {status} {word}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len())
}

fn read_request(s: &mut TcpStream) -> Result<(String, String, Vec<u8>, Vec<String>), u16> {
    let mut r = BufReader::new(s.try_clone().map_err(|_| 400u16)?.take((MAX_HEAD + MAX_BODY + 2) as u64));
    let mut head = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        let n = r.read_line(&mut line).map_err(|_| 400u16)?;
        if n == 0 {
            return Err(400);
        }
        head.push(line.trim_end().to_string());
        if head.iter().map(String::len).sum::<usize>() > MAX_HEAD {
            return Err(413);
        }
        if line.trim_end().is_empty() {
            break;
        }
    }
    let mut first = head.first().map(String::as_str).unwrap_or_default().split_whitespace();
    let (method, path) = (first.next().unwrap_or_default().to_string(), first.next().unwrap_or_default().to_string());
    let length = head.iter().find_map(|h| h.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<usize>().ok())).unwrap_or(0);
    if length > MAX_BODY {
        return Err(413);
    }
    let mut body = vec![0u8; length];
    r.read_exact(&mut body).map_err(|_| 400u16)?;
    Ok((method, path, body, head))
}

pub fn sender(peer: IpAddr, head: &[String], proxied: bool) -> String {
    let forwarded = head.iter().filter_map(|h| h.split_once(':')).filter(|(k, _)| k.trim().eq_ignore_ascii_case("x-forwarded-for")).last();
    match forwarded.and_then(|(_, v)| v.rsplit(',').next()).map(str::trim).and_then(|v| v.parse::<IpAddr>().ok()) {
        Some(ip) if proxied => ip.to_string(),
        _ => peer.to_string(),
    }
}

fn handle(relay: &Relay, s: &mut TcpStream) {
    let peer = s.peer_addr().map(|a| a.ip()).unwrap_or(IpAddr::from([0, 0, 0, 0]));
    let (status, body) = match read_request(s) {
        Err(code) => (code, json!({"ok": false, "error": "bad request"})),
        Ok((m, p, _, _)) if m == "GET" && p == "/health" => (200, json!({"ok": true})),
        Ok((m, p, body, head)) if m == "POST" && p == "/push" => forward(relay, &sender(peer, &head, relay.proxied), &body),
        Ok(_) => (404, json!({"ok": false, "error": "not found"})),
    };
    let _ = reply(s, status, &body);
}

pub fn forward(relay: &Relay, addr: &str, body: &[u8]) -> (u16, Value) {
    let fail = |status: u16, e: &str| (status, json!({"ok": false, "error": e}));
    let Ok(push) = serde_json::from_slice::<Value>(body) else { return fail(400, "not JSON") };
    if let Err(e) = check::push(&push, &relay.topics) {
        return fail(400, e);
    }
    if !relay.per_addr.lock().unwrap_or_else(|e| e.into_inner()).allow(addr) {
        return fail(429, "too many from this address");
    }
    let token = push["token"].as_str().unwrap_or_default().to_ascii_lowercase();
    if !relay.per_token.lock().unwrap_or_else(|e| e.into_inner()).allow(&token) {
        return fail(429, "too many for this phone");
    }
    match apns::send(&relay.signer, &relay.hosts, &push) {
        Ok(sent) if (200..300).contains(&sent.status) => {
            println!("sent {}", push["type"].as_str().unwrap_or_default());
            (200, json!({"ok": true}))
        }
        Ok(sent) if sent.status == 410 || sent.reason == "BadDeviceToken" || sent.reason == "Unregistered" => {
            println!("phone gone");
            fail(410, "this phone no longer takes notifications")
        }
        Ok(sent) if sent.status == 429 => fail(429, "Apple asked to slow down"),
        Ok(sent) if sent.status == 400 || sent.status == 403 => {
            println!("refused {} {}", sent.status, sent.reason);
            fail(502, &format!("Apple refused it ({})", if sent.reason.is_empty() { sent.status.to_string() } else { sent.reason }))
        }
        Ok(sent) => fail(502, &format!("Apple answered {}", sent.status)),
        Err(e) => fail(502, &e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, UnparsedPublicKey};

    fn pem() -> String {
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new()).unwrap();
        format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", base64::engine::general_purpose::STANDARD.encode(doc.as_ref()))
    }

    struct Seen {
        head: String,
        body: String,
    }

    fn fake_apple(answers: Vec<(u16, &'static str)>) -> (String, std::sync::mpsc::Receiver<Seen>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", l.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for ((status, body), s) in answers.into_iter().zip(l.incoming()) {
                let mut s = s.unwrap();
                let (m, p, b, h) = read_request(&mut s).unwrap();
                let _ = tx.send(Seen { head: format!("{m} {p}\n{}", h.join("\n").to_lowercase()), body: String::from_utf8_lossy(&b).into() });
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (addr, rx)
    }

    fn relay(apple: &str, per_token: usize) -> Relay {
        Relay {
            signer: Signer::new(&pem(), "ABC123DEFG", "TEAM123456").unwrap(),
            hosts: Hosts { production: apple.into(), sandbox: apple.into() },
            topics: vec!["uy.vo.mobile".into()],
            per_token: Mutex::new(Limit::new(per_token, Duration::from_secs(60))),
            per_addr: Mutex::new(Limit::new(100, Duration::from_secs(60))),
            open: AtomicUsize::new(0),
            proxied: false,
        }
    }

    fn push() -> Value {
        json!({"token": "ab".repeat(32), "env": "production", "topic": "uy.vo.mobile", "type": "alert", "priority": 10,
            "payload": {"aps": {"alert": {"title": "Vouy", "body": "Vouy needs you"}, "mutable-content": 1}, "v": 1, "epk": "AAAA", "n": "BBBB", "box": "Q0NDQw=="}})
    }

    #[test]
    fn the_token_is_a_valid_es256_jwt() {
        let s = Signer::new(&pem(), "ABC123DEFG", "TEAM123456").unwrap();
        let t = s.token().unwrap();
        assert_eq!(t, s.token().unwrap());
        let parts: Vec<&str> = t.split('.').collect();
        let head: Value = serde_json::from_slice(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
        assert_eq!(head, json!({"alg": "ES256", "kid": "ABC123DEFG"}));
        let sig = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, s.public()).verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig).unwrap();
        assert!(Signer::new("nonsense", "A", "B").is_err());
    }

    #[test]
    fn forwards_to_apple_unchanged_and_maps_answers() {
        let (apple, seen) = fake_apple(vec![(200, ""), (410, r#"{"reason":"Unregistered"}"#), (400, r#"{"reason":"BadDeviceToken"}"#), (500, "")]);
        let r = relay(&apple, 100);
        let p = push();
        let (status, _) = forward(&r, "1.2.3.4", p.to_string().as_bytes());
        assert_eq!(status, 200);
        let got = seen.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(got.head.starts_with(&format!("POST /3/device/{}\n", "ab".repeat(32))));
        assert!(got.head.contains("authorization: bearer ey") && got.head.contains("apns-topic: uy.vo.mobile") && got.head.contains("apns-push-type: alert"));
        assert_eq!(serde_json::from_str::<Value>(&got.body).unwrap(), p["payload"]);
        assert_eq!(forward(&r, "1.2.3.4", p.to_string().as_bytes()).0, 410);
        assert_eq!(forward(&r, "1.2.3.4", p.to_string().as_bytes()).0, 410);
        assert_eq!(forward(&r, "1.2.3.4", p.to_string().as_bytes()).0, 502);
    }

    #[test]
    fn refuses_readable_text_and_floods_without_calling_apple() {
        let r = relay("http://127.0.0.1:9", 1);
        let mut readable = push();
        readable["payload"]["body"] = json!("Run git push?");
        assert_eq!(forward(&r, "1.2.3.4", readable.to_string().as_bytes()).0, 400);
        assert_eq!(forward(&r, "1.2.3.4", b"{").0, 400);
        let p = push();
        assert_eq!(forward(&r, "1.2.3.4", p.to_string().as_bytes()).0, 502);
        assert_eq!(forward(&r, "1.2.3.4", p.to_string().as_bytes()).0, 429);
    }

    #[test]
    fn the_sender_comes_from_the_proxy_only_when_trusted() {
        let peer: IpAddr = "10.0.0.2".parse().unwrap();
        let head = vec!["POST /push HTTP/1.1".to_string(), "X-Forwarded-For: 6.6.6.6, 1.2.3.4".to_string()];
        assert_eq!(sender(peer, &head, false), "10.0.0.2");
        assert_eq!(sender(peer, &head, true), "1.2.3.4");
        assert_eq!(sender(peer, &["X-Forwarded-For: nonsense".to_string()], true), "10.0.0.2");
    }

    #[test]
    fn a_huge_header_line_is_cut_off() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let r = Arc::new(relay("http://127.0.0.1:9", 100));
        std::thread::spawn(move || serve(l, r));
        let mut s = TcpStream::connect(addr).unwrap();
        let _ = s.write_all(format!("GET /{} HTTP/1.1\r\n", "a".repeat(200_000)).as_bytes());
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        assert!(out.starts_with("HTTP/1.1 4"), "{out}");
    }

    #[test]
    fn serves_http_end_to_end() {
        let (apple, seen) = fake_apple(vec![(200, "")]);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let r = Arc::new(relay(&apple, 100));
        std::thread::spawn(move || serve(l, r));
        let body = push().to_string();
        let mut s = TcpStream::connect(addr).unwrap();
        write!(s, "POST /push HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        assert!(out.ends_with(r#"{"ok":true}"#));
        assert!(seen.recv_timeout(Duration::from_secs(5)).is_ok());
        let mut h = TcpStream::connect(addr).unwrap();
        write!(h, "GET /health HTTP/1.1\r\n\r\n").unwrap();
        let mut out = String::new();
        h.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 200"));
    }
}
