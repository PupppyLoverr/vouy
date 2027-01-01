use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{self, DigitallySignedStruct, SignatureScheme};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

const WAIT: Duration = Duration::from_secs(12);
const MESSAGE: usize = 64 << 20;

pub type Line = WebSocketStream<TlsStream<TcpStream>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    Away(String),
    No(String),
}

impl Refused {
    pub fn text(self) -> String {
        match self {
            Self::Away(s) | Self::No(s) => s,
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Address {
    pub host: String,
    pub port: u16,
    pub pin: Option<String>,
    pub code: Option<String>,
    pub token: Option<String>,
}

impl std::fmt::Debug for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hidden = |v: &Option<String>| v.as_ref().map(|_| "hidden");
        f.debug_struct("Address").field("host", &self.host).field("port", &self.port).field("pin", &self.pin).field("code", &hidden(&self.code)).field("token", &hidden(&self.token)).finish()
    }
}

const BAD: &str = "This is not a link from a Vouy server.";

impl Address {
    pub fn read(link: &str) -> Result<Self, String> {
        let link = link.trim();
        let (rest, ours) = match (link.strip_prefix("vouy://"), link.strip_prefix("https://")) {
            (Some(r), _) => (r, true),
            (_, Some(r)) => (r, false),
            _ => return Err(BAD.into()),
        };
        let at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (place, tail) = rest.split_at(at);
        let (mut pin, mut code, mut token) = (None, None, None);
        for (k, v) in tail.split(['?', '#', '&', '/']).filter_map(|p| p.split_once('=')).filter(|p| !p.1.is_empty()) {
            match k {
                "pin" => pin = Some(v.to_string()),
                "code" => code = Some(v.to_string()),
                "token" => token = Some(v.to_string()),
                _ => {}
            }
        }
        if !ours && token.is_none() {
            return Err(BAD.into());
        }
        let (host, port) = match place.rsplit_once(':').filter(|(h, _)| !h.contains(':') || h.ends_with(']')) {
            Some((h, p)) => (h, p.parse().map_err(|_| BAD)?),
            None => (place, if pin.is_some() { 7332 } else { 443 }),
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if host == "pair" {
            return Err("This code is from an older Vouy. Update Vouy on your computer, then open Settings, Your servers.".into());
        }
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':');
        if host.is_empty() || host.len() > 253 || !host.chars().all(plain) {
            return Err(BAD.into());
        }
        if host == "YOUR-SERVER" {
            return Err("Put your server's address in the link first, in place of YOUR-SERVER.".into());
        }
        Ok(Self { host: host.into(), port, pin, code, token })
    }

    fn bracketed(&self) -> String {
        if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() }
    }

    pub fn place(&self) -> String {
        format!("{}:{}", self.bracketed(), self.port)
    }

    pub fn url(&self) -> String {
        format!("vouy://{}/{}", self.place(), self.pin.as_ref().map(|p| format!("?pin={p}")).unwrap_or_default())
    }
}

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
pub fn tls(pin: Option<&str>) -> Result<tokio_rustls::TlsConnector, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().map_err(|e| e.to_string())?;
    let config = match pin {
        Some(pin) => config.dangerous().with_custom_certificate_verifier(Arc::new(Pinned { pin: pin.into(), provider })).with_no_client_auth(),
        None => config.with_root_certificates(rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())).with_no_client_auth(),
    };
    Ok(tokio_rustls::TlsConnector::from(Arc::new(config)))
}

fn untrusted(pinned: bool) -> &'static str {
    if pinned {
        "This server shows another certificate than before, so Vouy did not connect. If you set the server up again, connect with a new link."
    } else {
        "This server's certificate is not one Vouy can trust, so Vouy did not connect. Use the link your server shows: vouy-server link"
    }
}

pub async fn open(to: &Address, ask: Value) -> Result<(Line, Value), Refused> {
    let gone = || Refused::Away(format!("{} can't be reached.", to.host));
    let work = async {
        let tcp = TcpStream::connect((to.host.as_str(), to.port)).await.map_err(|_| gone())?;
        let _ = tcp.set_nodelay(true);
        let name = ServerName::try_from(to.host.clone()).map_err(|_| Refused::No(BAD.into()))?;
        let stream = tls(to.pin.as_deref()).map_err(Refused::No)?.connect(name, tcp).await.map_err(|e| {
            if e.to_string().contains("certificate") {
                Refused::No(untrusted(to.pin.is_some()).into())
            } else {
                gone()
            }
        })?;
        let limits = WebSocketConfig::default().max_message_size(Some(MESSAGE)).max_frame_size(Some(MESSAGE));
        let (mut ws, _) = tokio_tungstenite::client_async_with_config(format!("wss://{}/", to.place()), stream, Some(limits)).await.map_err(|_| gone())?;
        ws.send(Message::text(ask.to_string())).await.map_err(|_| gone())?;
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap_or_default();
                    return if v["ok"] == true { Ok((ws, v)) } else { Err(v["error"].as_str().map_or_else(gone, |e| Refused::No(e.into()))) };
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                _ => return Err(gone()),
            }
        }
    };
    timeout(WAIT, work).await.unwrap_or_else(|_| Err(gone()))
}

pub async fn tunnel(tls: &tokio_rustls::TlsConnector, to: &Address, key: &str, port: u16) -> Option<TlsStream<TcpStream>> {
    let work = async {
        let tcp = TcpStream::connect((to.host.as_str(), to.port)).await.ok()?;
        let _ = tcp.set_nodelay(true);
        let mut far = tls.connect(ServerName::try_from(to.host.clone()).ok()?, tcp).await.ok()?;
        let who = STANDARD.encode(format!("vouy:{key}"));
        far.write_all(format!("CONNECT localhost:{port} HTTP/1.1\r\nHost: localhost:{port}\r\nProxy-Authorization: Basic {who}\r\n\r\n").as_bytes()).await.ok()?;
        far.flush().await.ok()?;
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 8192 {
                return None;
            }
            head.push(far.read_u8().await.ok()?);
        }
        head.starts_with(b"HTTP/1.1 200").then_some(far)
    };
    timeout(WAIT, work).await.ok().flatten()
}

pub async fn pair(to: &Address, name: &str) -> Result<String, Refused> {
    if let Some(token) = &to.token {
        return Ok(token.clone());
    }
    let Some(code) = &to.code else { return Err(Refused::No("This link has no code. Make a new one on the server: vouy-server link".into())) };
    let (_, v) = open(to, json!({"do": "pair", "code": code, "name": name})).await?;
    v["key"].as_str().map(str::to_string).ok_or_else(|| Refused::No(BAD.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_cannot_hide_where_it_goes() {
        for bad in ["vouy://office.local\u{202e}evil/?code=c&pin=p", "vouy://off\nice.local/?code=c&pin=p", "vouy://\u{43e}ffice.local/?code=c&pin=p", "vouy://office.local\u{200b}/?code=c&pin=p", "vouy://a%2fb/?code=c&pin=p"] {
            assert!(Address::read(bad).is_err(), "{bad:?}");
        }
        let long = format!("vouy://{}.local/?code=c&pin=p", "a".repeat(300));
        assert!(Address::read(&long).is_err());
        for good in ["vouy://Mac-mini.local/?code=c&pin=p", "vouy://192.168.1.4:7332/?code=c&pin=p", "vouy://[fe80::1]:9/?code=c&pin=p", "vouy://my_box.ts.net/?code=c"] {
            assert!(Address::read(good).is_ok(), "{good}");
        }
    }

    #[test]
    fn links_are_read_as_the_desktop_reads_them() {
        let a = Address::read(" vouy://studio.local/?code=c&pin=p ").unwrap();
        assert_eq!((a.host.as_str(), a.port, a.code.as_deref(), a.pin.as_deref()), ("studio.local", 7332, Some("c"), Some("p")));
        assert_eq!(a.url(), "vouy://studio.local:7332/?pin=p");
        assert_eq!(Address::read("vouy://a.example/?code=c").unwrap().port, 443);
        assert_eq!(Address::read("vouy://[::1]:9/?code=c&pin=p").unwrap().place(), "[::1]:9");
        let g = Address::read("https://a.example/#token=t").unwrap();
        assert_eq!((g.port, g.token.as_deref()), (443, Some("t")));
        for bad in ["", "vouy://", "vouy://pair?code=1", "https://a.example/", "http://a.example/#token=t", "vouy://u@h/?code=1", "vouy://YOUR-SERVER:7332/?code=c&pin=p"] {
            assert!(Address::read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_code_an_older_desktop_shows_is_explained() {
        assert!(Address::read("vouy://pair?url=http://192.168.1.9:4096&token=t").unwrap_err().contains("older Vouy"));
    }

    #[test]
    fn keys_in_a_link_never_show_in_debug_output() {
        let a = Address::read("https://a.example/#token=sekret-token&code=sekret-code").unwrap();
        let shown = format!("{a:?}");
        assert!(!shown.contains("sekret") && shown.contains("a.example"), "{shown}");
    }

    #[test]
    fn a_link_without_a_pin_is_not_told_the_certificate_changed() {
        assert!(untrusted(true).contains("than before"));
        assert!(!untrusted(false).contains("before"));
    }
}
