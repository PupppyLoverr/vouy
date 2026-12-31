use std::io::Write as _;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use serde_json::{Value, json};

const FRESH: Duration = Duration::from_secs(40 * 60);

pub struct Signer {
    key: EcdsaKeyPair,
    key_id: String,
    team: String,
    made: Mutex<Option<(Instant, String)>>,
}

pub fn pem_der(pem: &str) -> Result<Vec<u8>, String> {
    let body: String = pem.lines().map(str::trim).filter(|l| !l.starts_with("-----")).collect();
    STANDARD.decode(body).map_err(|_| "The key file is not a PEM file.".to_string())
}

impl Signer {
    pub fn new(pem: &str, key_id: &str, team: &str) -> Result<Self, String> {
        let plain = |s: &str| !s.is_empty() && s.len() <= 20 && s.chars().all(|c| c.is_ascii_alphanumeric());
        if !plain(key_id) || !plain(team) {
            return Err("APNS_KEY_ID and APNS_TEAM_ID must be the short ids from Apple.".into());
        }
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pem_der(pem)?, &SystemRandom::new()).map_err(|_| "The key file is not an Apple push key (P-256, PKCS#8).".to_string())?;
        Ok(Self { key, key_id: key_id.into(), team: team.into(), made: Mutex::new(None) })
    }

    #[cfg(test)]
    pub fn public(&self) -> Vec<u8> {
        ring::signature::KeyPair::public_key(&self.key).as_ref().to_vec()
    }

    pub fn token(&self) -> Result<String, String> {
        let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, t)) = made.as_ref().filter(|(at, _)| at.elapsed() < FRESH) {
            return Ok(t.clone());
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let head = URL_SAFE_NO_PAD.encode(json!({"alg": "ES256", "kid": self.key_id}).to_string());
        let claims = URL_SAFE_NO_PAD.encode(json!({"iss": self.team, "iat": now}).to_string());
        let signed = format!("{head}.{claims}");
        let sig = self.key.sign(&SystemRandom::new(), signed.as_bytes()).map_err(|_| "signing failed".to_string())?;
        let t = format!("{signed}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref()));
        *made = Some((Instant::now(), t.clone()));
        Ok(t)
    }
}

pub struct Hosts {
    pub production: String,
    pub sandbox: String,
}

pub struct Sent {
    pub status: u16,
    pub reason: String,
}

fn quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

pub fn send(signer: &Signer, hosts: &Hosts, push: &Value) -> Result<Sent, String> {
    let token = push["token"].as_str().unwrap_or_default();
    let base = if push["env"] == "sandbox" { &hosts.sandbox } else { &hosts.production };
    let live = push["type"] == "liveactivity";
    let topic = push["topic"].as_str().unwrap_or_default();
    let topic = if live { format!("{topic}.push-type.liveactivity") } else { topic.to_string() };
    let mut config = format!("url = {}\n", quote(&format!("{base}/3/device/{token}")));
    for h in [
        format!("authorization: bearer {}", signer.token()?),
        format!("apns-topic: {topic}"),
        format!("apns-push-type: {}", if live { "liveactivity" } else { "alert" }),
        format!("apns-priority: {}", push["priority"].as_u64().filter(|p| [5, 10].contains(p)).unwrap_or(10)),
        "content-type: application/json".to_string(),
    ] {
        config.push_str(&format!("header = {}\n", quote(&h)));
    }
    config.push_str(&format!("data = {}\n", quote(&push["payload"].to_string())));
    let mut args = vec!["-q", "-sS", "--max-time", "15", "-X", "POST", "-w", "\n%{http_code}", "-K", "-"];
    if base.starts_with("https://") {
        args.insert(0, "--http2");
    }
    let mut child = Command::new("curl").args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| "curl is missing".to_string())?;
    child.stdin.take().ok_or("no stdin")?.write_all(config.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", "0"));
    let status = code.trim().parse().unwrap_or(0);
    if status == 0 {
        return Err("Apple did not answer".into());
    }
    let reason = serde_json::from_str::<Value>(body).ok().and_then(|v| v["reason"].as_str().map(str::to_string)).unwrap_or_default();
    Ok(Sent { status, reason })
}
