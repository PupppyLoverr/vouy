use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

const PREFIX: &str = "enc:v1:";
const SETTINGS_LIMIT: usize = 64 * 1024;
const BACKUPS: usize = 30;

pub fn vouy(home: &Path) -> PathBuf {
    home.join(".vouy")
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

pub fn save_json(path: &Path, value: &Value, private: bool) -> Result<(), String> {
    let dir = path.parent().ok_or("bad path")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut raw = [0u8; 6];
    getrandom::fill(&mut raw).map_err(|e| e.to_string())?;
    let tag: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let tmp = path.with_extension(format!("{}.{tag}.tmp", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, if private { 0o600 } else { 0o644 });
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())? + "\n";
    let wrote = opts.open(&tmp).and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| f.sync_all()));
    if let Err(e) = wrote.and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

pub fn settings(home: &Path) -> Result<Value, String> {
    let text = match std::fs::read_to_string(vouy(home).join("settings.json")) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    if text.trim().is_empty() {
        return Ok(json!({"models": {}, "providers": {}}));
    }
    serde_json::from_str(&text).ok().filter(Value::is_object).ok_or_else(|| "The file settings.json on the server has a mistake in it. Fix it, then try again.".into())
}

pub fn save_settings(home: &Path, s: &Value) -> Result<(), String> {
    if s.to_string().len() > SETTINGS_LIMIT {
        return Err("That is too much for the settings file. Remove some models and try again.".into());
    }
    let path = vouy(home).join("settings.json");
    if path.is_file() {
        let backups = vouy(home).join("backups");
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        if std::fs::create_dir_all(&backups).is_ok() {
            let _ = std::fs::copy(&path, backups.join(format!("settings.{stamp}.json")));
            prune(&backups);
        }
    }
    save_json(&path, s, false)
}

fn prune(backups: &Path) {
    let Ok(rd) = std::fs::read_dir(backups) else { return };
    let mut old: Vec<(u128, PathBuf)> = rd.flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let stamp = name.strip_prefix("settings.")?.strip_suffix(".json")?.parse().ok()?;
        Some((stamp, e.path()))
    }).collect();
    old.sort();
    let extra = old.len().saturating_sub(BACKUPS);
    for (_, p) in old.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
}

pub fn lock(home: &Path) -> Result<std::fs::File, String> {
    std::fs::create_dir_all(vouy(home)).map_err(|e| e.to_string())?;
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(vouy(home).join("phone-accounts.lock")).map_err(|e| e.to_string())?;
    f.lock().map_err(|e| e.to_string())?;
    Ok(f)
}

pub fn obj<'a>(v: &'a mut Value, key: &str) -> &'a mut Map<String, Value> {
    if !v.is_object() {
        *v = json!({});
    }
    if !v[key].is_object() {
        v[key] = json!({});
    }
    v[key].as_object_mut().expect("just made an object")
}

fn saved_master(path: &Path) -> Option<Result<[u8; 32], String>> {
    let text = std::fs::read_to_string(path).ok().filter(|t| !t.trim().is_empty())?;
    let bad = || "The saved keys can't be opened on this server.".to_string();
    Some(URL_SAFE_NO_PAD.decode(text.trim()).map_err(|_| bad()).and_then(|raw| raw.try_into().map_err(|_| bad())))
}

fn master(home: &Path) -> Result<[u8; 32], String> {
    let path = vouy(home).join("vault").join("master.key");
    if let Some(m) = saved_master(&path) {
        return m;
    }
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| e.to_string())?;
    let dir = path.parent().ok_or("bad path")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let _ = std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = match opts.open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            std::thread::sleep(std::time::Duration::from_millis(100));
            return saved_master(&path).unwrap_or_else(|| Err("The saved keys can't be opened on this server.".into()));
        }
        Err(e) => return Err(e.to_string()),
    };
    f.write_all(format!("{}\n", URL_SAFE_NO_PAD.encode(key)).as_bytes()).map_err(|e| e.to_string())?;
    Ok(key)
}

fn subkey(master: &[u8; 32], aad: &str) -> Result<LessSafeKey, String> {
    let mut h = Sha256::new();
    h.update(b"vouy-vault-v1:");
    h.update(master);
    h.update(aad.as_bytes());
    let unbound = UnboundKey::new(&AES_256_GCM, &h.finalize()).map_err(|_| "vault".to_string())?;
    Ok(LessSafeKey::new(unbound))
}

pub fn seal_with(master: &[u8; 32], aad: &str, plain: &str) -> Result<String, String> {
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let mut body = plain.as_bytes().to_vec();
    subkey(master, aad)?.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad.as_bytes()), &mut body).map_err(|_| "vault".to_string())?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&body);
    Ok(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(out)))
}

pub fn open_with(master: &[u8; 32], aad: &str, sealed: &str) -> Result<String, String> {
    let Some(b64) = sealed.strip_prefix(PREFIX) else { return Ok(sealed.to_string()) };
    let mut raw = URL_SAFE_NO_PAD.decode(b64).map_err(|_| "bad sealed value".to_string())?;
    if raw.len() < 28 {
        return Err("bad sealed value".into());
    }
    let nonce: [u8; 12] = raw[..12].try_into().map_err(|_| "bad sealed value".to_string())?;
    let body = &mut raw[12..];
    let plain = subkey(master, aad)?.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad.as_bytes()), body).map_err(|_| "bad sealed value".to_string())?;
    String::from_utf8(plain.to_vec()).map_err(|_| "bad sealed value".into())
}

fn aad(name: &str) -> String {
    format!("config:keys:{name}")
}

pub fn keys(home: &Path) -> Map<String, Value> {
    let raw = read_json(&vouy(home).join("keys.json")).as_object().cloned().unwrap_or_default();
    let Ok(m) = master(home) else { return Map::new() };
    raw.into_iter()
        .filter_map(|(name, v)| match v {
            Value::String(s) if !s.is_empty() => open_with(&m, &aad(&name), &s).ok().map(|p| (name, Value::String(p))),
            other => Some((name, other)),
        })
        .collect()
}

pub fn key(home: &Path, name: &str) -> Option<String> {
    keys(home).get(name).and_then(Value::as_str).map(str::to_string).filter(|k| !k.trim().is_empty())
}

fn save_keys(home: &Path, plain: Map<String, Value>) -> Result<(), String> {
    let m = master(home)?;
    let mut out = Map::new();
    for (name, v) in plain {
        let v = match v {
            Value::String(s) if !s.is_empty() && !s.starts_with(PREFIX) => Value::String(seal_with(&m, &aad(&name), &s)?),
            other => other,
        };
        out.insert(name, v);
    }
    save_json(&vouy(home).join("keys.json"), &Value::Object(out), true)
}

pub fn check_key(key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("The key is empty.".into());
    }
    if key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("The key has a space or special character in it. Copy it again.".into());
    }
    Ok(())
}

pub fn put_key(home: &Path, name: &str, key: Option<&str>) -> Result<(), String> {
    let raw = read_json(&vouy(home).join("keys.json")).as_object().cloned().unwrap_or_default();
    let m = master(home)?;
    let mut plain: Map<String, Value> = Map::new();
    for (n, v) in raw {
        let v = match v {
            Value::String(s) if !s.is_empty() => match open_with(&m, &aad(&n), &s) {
                Ok(p) => Value::String(p),
                Err(_) => Value::String(s),
            },
            other => other,
        };
        plain.insert(n, v);
    }
    match key {
        Some(k) => plain.insert(name.into(), json!(k.trim())),
        None => plain.remove(name),
    };
    save_keys(home, plain)
}

pub fn hint(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    let head: String = key.split_once('-').map(|(h, _)| h).filter(|h| h.len() <= 4 && key.len() > 12).map(|h| format!("{h}-")).unwrap_or_default();
    format!("{head}…{tail}")
}

pub fn print_key(name: &str) -> Result<(), String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    match key(&home, name).filter(|k| k != "signed-in") {
        Some(k) => {
            println!("{}", json!({"token": k}));
            Ok(())
        }
        None => Err(format!("No key saved for {name}. Add one in the Vouy app, AI accounts.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vouy-acct-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn sealed_keys_open_and_tampering_fails() {
        let m = [7u8; 32];
        let s = seal_with(&m, "config:keys:a", "sk-secret").unwrap();
        assert!(s.starts_with(PREFIX) && !s.contains("secret"));
        assert_eq!(open_with(&m, "config:keys:a", &s).unwrap(), "sk-secret");
        assert!(open_with(&m, "config:keys:b", &s).is_err());
        assert_eq!(open_with(&m, "x", "plain").unwrap(), "plain");
    }

    #[test]
    fn keys_round_trip_and_keep_others() {
        let home = temp("keys");
        std::fs::create_dir_all(vouy(&home)).unwrap();
        std::fs::write(vouy(&home).join("keys.json"), r#"{"legacy":"plain-key","flag":true}"#).unwrap();
        put_key(&home, "gemini", Some(" AIza-123456789 ")).unwrap();
        let raw = std::fs::read_to_string(vouy(&home).join("keys.json")).unwrap();
        assert!(!raw.contains("AIza") && !raw.contains("plain-key"));
        assert_eq!(key(&home, "gemini").as_deref(), Some("AIza-123456789"));
        assert_eq!(key(&home, "legacy").as_deref(), Some("plain-key"));
        assert_eq!(keys(&home)["flag"], json!(true));
        put_key(&home, "gemini", None).unwrap();
        assert!(key(&home, "gemini").is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(vouy(&home).join("keys.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn old_backups_are_pruned() {
        let home = temp("prune");
        std::fs::create_dir_all(vouy(&home).join("backups")).unwrap();
        for i in 0..40 {
            std::fs::write(vouy(&home).join("backups").join(format!("settings.{}.json", 1000 + i)), "{}").unwrap();
        }
        std::fs::write(vouy(&home).join("backups").join("notes.txt"), "keep").unwrap();
        std::fs::write(vouy(&home).join("settings.json"), "{}").unwrap();
        save_settings(&home, &json!({"providers": {}})).unwrap();
        let left: Vec<String> = std::fs::read_dir(vouy(&home).join("backups")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.len(), BACKUPS + 1);
        assert!(left.iter().any(|n| n == "notes.txt") && !left.iter().any(|n| n == "settings.1000.json"));
    }

    #[test]
    fn hints_show_only_the_tail() {
        assert_eq!(hint("sk-abcdefghijkl4f2a"), "sk-…4f2a");
        assert_eq!(hint("AIzaSyabcdef9c1d"), "…9c1d");
        assert!(check_key("a b").is_err() && check_key("").is_err() && check_key("sk-1").is_ok());
    }
}
