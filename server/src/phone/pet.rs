use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::broadcast;
use tokio::time::{Duration, Instant};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Bytes, Message};

use super::knows::{read_json, write_json};
use super::{Answer, Live, unknown};
use crate::{Server, WsIdentity};

const PING: Duration = Duration::from_secs(20);
const SILENT: Duration = Duration::from_secs(70);

static SAVE: Mutex<()> = Mutex::new(());
static HERE: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Mutex::default);
static NEWS: LazyLock<broadcast::Sender<(String, bool)>> = LazyLock::new(|| broadcast::channel(64).0);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn owner(who: &WsIdentity) -> String {
    match who {
        WsIdentity::GateKey(_) => "owner".into(),
        WsIdentity::OrgUser(u) => format!("member:{}", u.id),
    }
}

fn path(data: &Path) -> PathBuf {
    data.join("pets.json")
}

fn shown(data: &Path, me: &str) -> Option<bool> {
    read_json(&path(data))[me]["computer"].as_bool()
}

fn save(data: &Path, me: &str, on: bool) -> Result<bool, String> {
    let _held = lock(&SAVE);
    let file = path(data);
    let mut all = read_json(&file);
    if !all.is_object() {
        all = json!({});
    }
    if all[me]["computer"].as_bool() == Some(on) {
        return Ok(false);
    }
    all[me] = json!({"computer": on});
    write_json(&file, &all)?;
    Ok(true)
}

fn change(data: &Path, me: &str, on: bool) -> Result<bool, String> {
    let changed = save(data, me, on)?;
    if changed {
        let _ = NEWS.send((me.to_string(), on));
    }
    Ok(changed)
}

fn computers(me: &str) -> usize {
    lock(&HERE).get(me).copied().unwrap_or(0)
}

fn state(data: &Path, me: &str) -> Value {
    json!({"computer": shown(data, me).unwrap_or(false), "computers": computers(me)})
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    let me = owner(&at.who);
    let data = &at.server.config.data;
    match verb {
        "get" => {}
        "set" => {
            let on = ask["computer"].as_bool().ok_or("Say on or off.")?;
            if change(data, &me, on)? {
                at.tell("pet");
            }
        }
        _ => return Err(unknown()),
    }
    Ok(state(data, &me))
}

struct Here(String);

impl Here {
    fn new(me: &str) -> Self {
        *lock(&HERE).entry(me.to_string()).or_default() += 1;
        Self(me.to_string())
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        let mut all = lock(&HERE);
        if let Some(n) = all.get_mut(&self.0) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                all.remove(&self.0);
            }
        }
    }
}

pub async fn link<S: AsyncRead + AsyncWrite + Unpin>(server: Arc<Server>, ws: &mut WebSocketStream<S>, who: WsIdentity) {
    if matches!(who, WsIdentity::OrgUser(_)) && !server.org.snapshot().features.allow_desktop_app {
        let _ = ws.send(Message::text(json!({"error": "Desktop App access is disabled by your organization admin."}).to_string())).await;
        return;
    }
    let me = owner(&who);
    let data = server.config.data.clone();
    let mut news = NEWS.subscribe();
    let here = Here::new(&me);
    let tell = || server.hub.tell(&who, json!({"news": "pet"}));
    tell();
    let hello = json!({"ok": true, "computer": shown(&data, &me)});
    if ws.send(Message::text(hello.to_string())).await.is_ok() {
        follow(&server, ws, &who, &me, &data, &mut news).await;
    }
    drop(here);
    tell();
    let _ = ws.close(None).await;
}

async fn follow<S: AsyncRead + AsyncWrite + Unpin>(server: &Server, ws: &mut WebSocketStream<S>, who: &WsIdentity, me: &str, data: &Path, news: &mut broadcast::Receiver<(String, bool)>) {
    let mut heard = Instant::now();
    let mut ping = tokio::time::interval_at(Instant::now() + PING, PING);
    loop {
        tokio::select! {
            got = ws.next() => match got {
                Some(Ok(Message::Text(t))) => {
                    heard = Instant::now();
                    let v: Value = serde_json::from_str(&t).unwrap_or_default();
                    if let Some(on) = v["computer"].as_bool()
                        && change(data, me, on).unwrap_or(false)
                    {
                        server.hub.tell(who, json!({"news": "pet"}));
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => heard = Instant::now(),
            },
            got = news.recv() => {
                let on = match got {
                    Ok((o, on)) if o == me => Some(on),
                    Ok(_) => None,
                    Err(broadcast::error::RecvError::Lagged(_)) => shown(data, me),
                    Err(broadcast::error::RecvError::Closed) => return,
                };
                if let Some(on) = on
                    && ws.send(Message::text(json!({"computer": on}).to_string())).await.is_err()
                {
                    return;
                }
            },
            _ = ping.tick() => {
                if heard.elapsed() > SILENT || !who.still_valid(server) || ws.send(Message::Ping(Bytes::new())).await.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_person_keeps_their_own_switch() {
        let data = std::env::temp_dir().join(format!("vouy-pet-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(path(&data), "not json").unwrap();
        assert_eq!(shown(&data, "owner"), None);
        let mut news = NEWS.subscribe();
        assert!(change(&data, "owner", true).unwrap());
        assert!(!change(&data, "owner", true).unwrap());
        assert!(change(&data, "member:sam", false).unwrap());
        assert_eq!((shown(&data, "owner"), shown(&data, "member:sam"), shown(&data, "member:ann")), (Some(true), Some(false), None));
        assert_eq!(news.try_recv().unwrap(), ("owner".to_string(), true));
        assert_eq!(news.try_recv().unwrap(), ("member:sam".to_string(), false));
        assert!(news.try_recv().is_err());
        assert_eq!(state(&data, "member:ann"), json!({"computer": false, "computers": 0}));
        let (a, b) = (Here::new("owner"), Here::new("owner"));
        assert_eq!(computers("owner"), 2);
        drop(a);
        drop(b);
        assert_eq!(computers("owner"), 0);
        assert!(lock(&HERE).is_empty());
        std::fs::remove_dir_all(&data).unwrap();
    }
}
