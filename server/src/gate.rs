//! Who may come in. A link holds a code that works once. The app trades it for
//! a key of its own. Only the SHA-256 of codes and keys is kept, one file each,
//! so using a code is one atomic delete.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const CODE_SECS: u64 = 60 * 60;

pub struct Gate {
    dir: PathBuf,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn secret<const N: usize>() -> Result<String, String> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(B64.encode(b))
}

pub fn hash(text: &[u8]) -> String {
    B64.encode(Sha256::digest(text))
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(path).and_then(|mut f| f.write_all(text.as_bytes())).map_err(|e| format!("{}: {e}", path.display()))
}

/// Keeps names to one plain line, for the list of devices.
fn plain(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
    if name.trim().is_empty() { "Vouy app".into() } else { name.trim().into() }
}

impl Gate {
    pub fn open(data: &Path) -> Result<Self, String> {
        let dir = data.join("gate");
        for d in [&dir, &dir.join("codes"), &dir.join("devices")] {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            #[cfg(unix)]
            std::fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700)).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        Ok(Self { dir })
    }

    /// The certificate and key as PEM. Made once, then kept.
    pub fn certificate(&self) -> Result<(String, String), String> {
        let (cert, key) = (self.dir.join("cert.pem"), self.dir.join("key.pem"));
        if let (Ok(c), Ok(k)) = (std::fs::read_to_string(&cert), std::fs::read_to_string(&key)) {
            return Ok((c, k));
        }
        let made = rcgen::generate_simple_self_signed(vec!["vouy.server".to_string()]).map_err(|e| e.to_string())?;
        let (c, k) = (made.cert.pem(), made.signing_key.serialize_pem());
        write_private(&key, &k)?;
        write_private(&cert, &c)?;
        Ok((c, k))
    }

    pub fn new_code(&self) -> Result<String, String> {
        self.code_for("")
    }

    pub fn code_for(&self, member: &str) -> Result<String, String> {
        for old in std::fs::read_dir(self.dir.join("codes")).into_iter().flatten().flatten() {
            if !self.fresh(&old.path()) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        let code = secret::<16>()?;
        write_private(&self.dir.join("codes").join(hash(code.as_bytes())), &format!("{} {member}", now() + CODE_SECS))?;
        Ok(code)
    }

    fn fresh(&self, path: &Path) -> bool {
        std::fs::read_to_string(path).ok().and_then(|t| t.split_whitespace().next()?.parse::<u64>().ok()).is_some_and(|until| now() < until)
    }

    pub fn pair(&self, code: &str, name: &str) -> Result<String, String> {
        let path = self.dir.join("codes").join(hash(code.as_bytes()));
        let fresh = self.fresh(&path);
        let member = std::fs::read_to_string(&path).ok().and_then(|t| t.split_whitespace().nth(1).map(str::to_string));
        // Of two who come with the same code, only one deletes the file.
        if std::fs::remove_file(&path).is_err() || !fresh {
            return Err("This link was used already or is too old. Make a new one on the server: vouy-server link".into());
        }
        let key = secret::<32>()?;
        let mut device = json!({"name": plain(name), "since": now()});
        if let Some(member) = member {
            device["member"] = json!(member);
        }
        write_private(&self.device(&key), &device.to_string())?;
        Ok(key)
    }

    fn device(&self, key: &str) -> PathBuf {
        self.dir.join("devices").join(hash(key.as_bytes()))
    }

    pub fn knows(&self, key: &str) -> bool {
        self.device(key).is_file()
    }

    pub fn knows_hash(&self, h: &str) -> bool {
        h.len() == 43 && h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') && self.dir.join("devices").join(h).is_file()
    }

    pub fn device_name(&self, key: &str) -> Option<String> {
        let text = std::fs::read_to_string(self.device(key)).ok()?;
        let v: Value = serde_json::from_str(&text).ok()?;
        v["name"].as_str().map(ToString::to_string)
    }

    pub fn device_member(&self, key: &str) -> Result<Option<String>, String> {
        let lost = || "This device can't be read. Connect it again with a new link.".to_string();
        let text = std::fs::read_to_string(self.device(key)).map_err(|_| lost())?;
        let v: Value = serde_json::from_str(&text).map_err(|_| lost())?;
        match &v["member"] {
            Value::Null => Ok(None),
            Value::String(id) if !id.is_empty() => Ok(Some(id.clone())),
            _ => Err(lost()),
        }
    }

    pub fn devices(&self) -> Vec<(PathBuf, String)> {
        let mut all: Vec<_> = std::fs::read_dir(self.dir.join("devices")).into_iter().flatten().flatten()
            .filter_map(|e| {
                let v: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
                Some((e.path(), v["name"].as_str()?.to_string(), v["since"].as_u64().unwrap_or(0)))
            })
            .collect();
        all.sort_by_key(|d| d.2);
        all.into_iter().map(|(p, n, _)| (p, n)).collect()
    }

    pub fn leave(&self, key: &str) -> bool {
        !key.is_empty() && std::fs::remove_file(self.device(key)).is_ok()
    }

    pub fn remove(&self, name: &str) -> usize {
        self.devices().into_iter().filter(|(p, n)| n == name && std::fs::remove_file(p).is_ok()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate(name: &str) -> Gate {
        let dir = std::env::temp_dir().join(format!("vouy-gate-{name}-{}", secret::<8>().unwrap()));
        Gate::open(&dir).unwrap()
    }

    #[test]
    fn a_code_works_once() {
        let g = gate("once");
        let code = g.new_code().unwrap();
        let key = g.pair(&code, "Laptop\n").unwrap();
        assert!(g.knows(&key) && !g.knows("other") && !g.knows(""));
        assert!(g.knows_hash(&hash(key.as_bytes())) && !g.knows_hash("../codes") && !g.knows_hash(""));
        assert!(g.pair(&code, "Thief").is_err());
        assert_eq!(g.devices().len(), 1);
        assert_eq!(g.devices()[0].1, "Laptop");
        assert_eq!(g.remove("Laptop"), 1);
        assert!(!g.knows(&key) && !g.knows_hash(&hash(key.as_bytes())));
        let other = g.pair(&g.new_code().unwrap(), "Phone").unwrap();
        assert!(!g.leave("") && !g.leave("nope"));
        assert!(g.leave(&other) && !g.knows(&other));
        std::fs::remove_dir_all(g.dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_old_code_is_refused_and_nothing_secret_is_saved() {
        let g = gate("old");
        let code = g.new_code().unwrap();
        let file = g.dir.join("codes").join(hash(code.as_bytes()));
        assert!(!file.to_string_lossy().contains(&code));
        std::fs::write(&file, (now() - 1).to_string()).unwrap();
        assert!(g.pair(&code, "Late").is_err());
        assert!(g.pair("../devices", "Path").is_err());
        std::fs::remove_dir_all(g.dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_certificate_stays_the_same() {
        let g = gate("cert");
        assert_eq!(g.certificate().unwrap(), g.certificate().unwrap());
        std::fs::remove_dir_all(g.dir.parent().unwrap()).unwrap();
    }
}
