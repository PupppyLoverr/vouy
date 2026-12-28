//! Lets agents reach the open project of a running app.

use crate::host::KEY_OF_PERSON;
use crate::{AgentHost, App, Entry};
use serde::{Deserialize, Serialize};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use vv_engine::Folders;
use vv_mcp::{HttpOptions, HttpServer, Keys};

/// Where a running app can be reached. Written to a file that only this user can read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Door {
    pub address: SocketAddr,
    pub path: String,
    pub token: String,
    /// For agents without a key of their own, with a session part after a dot. It never stands for the person.
    #[serde(default)]
    pub guest: String,
    pub process: u32,
}

impl Door {
    fn file(folders: &Folders) -> PathBuf {
        folders.config.join("agent.json")
    }

    /// The door that is written down, whether the app behind it still runs or not.
    pub fn noted(folders: &Folders) -> Option<Door> {
        let d: Door = serde_json::from_slice(&std::fs::read(Door::file(folders)).ok()?).ok()?;
        d.address.ip().is_loopback().then_some(d)
    }

    /// The door of an app that is running now and accepts agents.
    pub fn find(folders: &Folders) -> Option<Door> {
        let d = Door::noted(folders)?;
        TcpStream::connect_timeout(&d.address, Duration::from_millis(400)).ok()?;
        Some(d)
    }

    pub fn url(&self) -> String {
        format!("http://{}{}", self.address, self.path)
    }

    fn write(&self, folders: &Folders) -> std::io::Result<()> {
        use std::io::Write;
        let file = Door::file(folders);
        let part = file.with_extension("part");
        let _ = std::fs::remove_file(&part);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&part)?.write_all(&serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&part, &file)
    }
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// Tells the callers of a door apart by the bearer token they send. An agent's key gives "agent:<number>". The secret for
/// guests with a session part after a dot gives "session:<part>": an unnamed agent, one for each part. With a secret for
/// guests (the open app, whose file only the person's programs can read) the token is the person and nothing else, so no key
/// of a guest holds it. Without one (a server that runs alone, whose token the person gave to a client) the token is one
/// unnamed agent, and serves for guests too.
pub fn door_keys(app: &Arc<App>, token: &str, guest: Option<&str>) -> Keys {
    let (identities, token, guest) = (app.identities.clone(), token.to_owned(), guest.map(str::to_owned));
    Keys(Arc::new(move |given: &str| {
        if let Some(card) = identities.check(given) {
            return Some(format!("agent:{}", card.id));
        }
        let Some((head, part)) = given.split_once('.') else {
            return same(given.as_bytes(), token.as_bytes()).then(|| if guest.is_some() { KEY_OF_PERSON.into() } else { "session:shared".into() });
        };
        let plain = !part.is_empty() && part.len() <= 64 && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        (plain && same(head.as_bytes(), guest.as_ref().unwrap_or(&token).as_bytes())).then(|| format!("session:{part}"))
    }))
}

/// The agent server inside the app. Agents are turned away once it is dropped.
pub struct Reception {
    pub door: Door,
    folders: Folders,
    _server: HttpServer,
}

impl Reception {
    /// Starts on a free port of this machine with a fresh token. The door tells its callers apart: an agent's own key names
    /// that agent, the token of the door is the person's own programs, and the secret for guests with a session part after
    /// a dot is an unnamed session agent.
    pub fn open(app: &Arc<App>) -> std::io::Result<Reception> {
        let (token, guest) = (vv_connect::credentials::token(), vv_connect::credentials::token());
        let options = HttpOptions { keys: Some(door_keys(app, &token, Some(&guest))), ..Default::default() };
        let path = options.path.clone();
        let server = vv_mcp::serve_http(AgentHost::with(app.clone(), Entry::Door), options)?;
        let door = Door { address: server.address, path, token, guest, process: std::process::id() };
        let folders = app.session.folders().clone();
        door.write(&folders)?;
        Ok(Reception { door, folders, _server: server })
    }
}

impl Drop for Reception {
    fn drop(&mut self) {
        let file = Door::file(&self.folders);
        let ours = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Door>(&b).ok()).is_some_and(|d| d.token == self.door.token);
        if ours {
            let _ = std::fs::remove_file(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_part_of_a_guests_key_is_the_person() {
        let dir = std::env::temp_dir().join(format!("vv-door-{}", std::process::id()));
        let app = crate::App::start(Folders::inside(&dir), true).unwrap();
        let Keys(who) = door_keys(&app, "owner", Some("guest"));
        assert_eq!(who("owner").as_deref(), Some(KEY_OF_PERSON));
        assert_eq!(who("guest.a-1").as_deref(), Some("session:a-1"));
        for other in ["guest", "owner.a-1", "guest.", "guest.a.b", ".a", "", "a-1"] {
            assert_eq!(who(other), None, "{other}");
        }
        let Keys(who) = door_keys(&app, "given", None);
        assert_eq!(who("given").as_deref(), Some("session:shared"));
        assert_eq!(who("given.x").as_deref(), Some("session:x"));
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }
}
