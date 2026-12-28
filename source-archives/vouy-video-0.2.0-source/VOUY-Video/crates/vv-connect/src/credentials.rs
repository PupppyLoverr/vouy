//! Keys and tokens. They live in an encrypted file only the user can read, locked with a key from the system keychain when there is one,
//! otherwise with a key file next to it. They never go into projects, logs, activity records or error messages.

use crate::redact;
use base64::{Engine, prelude::BASE64_STANDARD};
use parking_lot::Mutex;
use ring::aead;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};

const BOUND_TO: &[u8] = b"vouy-video credentials v1";
const NONCE: usize = 12;

/// A secret nobody can guess, for a server that only trusted programs should reach.
pub fn token() -> String {
    crate::net::random_hex(24)
}

pub struct Store {
    dir: PathBuf,
    lock: LockPlace,
    settings: Mutex<Option<serde_json::Map<String, serde_json::Value>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LockPlace {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    Keychain,
    File,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("dir", &self.dir).field("backend", &self.backend()).finish_non_exhaustive()
    }
}

/// What is on disk. The names are readable so that the settings page can list them without unlocking anything.
#[derive(Default, Serialize, Deserialize)]
struct OnDisk {
    names: Vec<String>,
    /// Nonce and sealed JSON, in base64.
    sealed: String,
}

impl Store {
    pub fn open(dir: PathBuf) -> Self {
        let lock = choose_lock(&dir);
        Self::with(dir, lock)
    }

    /// Never uses the system keychain. For portable installs and tests.
    pub fn open_with_key_file(dir: PathBuf) -> Self {
        Self::with(dir, LockPlace::File)
    }

    fn with(dir: PathBuf, lock: LockPlace) -> Self {
        let store = Store { dir, lock, settings: Mutex::new(None) };
        // Every known value is remembered at once, so that it can be removed from any later text.
        store.read().unwrap_or_default().values().for_each(|v| redact::remember_stored(v));
        store
    }

    /// Where keys are kept, in plain words, for the settings page.
    pub fn backend(&self) -> &'static str {
        match self.lock {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            LockPlace::Keychain => {
                "Your keys are in an encrypted file on this computer. The key that opens it is in the system keychain. This protects against copying the file, not against harmful software that runs as you."
            }
            LockPlace::File => {
                "Your keys are in an encrypted file on this computer, and the key that opens it is in a second file that only your account can read. This protects against casual reading, not against harmful software that runs as you."
            }
        }
    }

    /// Whether saved keys exist that can no longer be opened, for example after the key file was deleted.
    pub fn problem(&self) -> Option<String> {
        self.read().err().map(|e| e.to_string())
    }

    pub fn set(&self, name: &str, secret: &str) -> std::io::Result<()> {
        let secret = secret.trim();
        if name.trim().is_empty() || secret.is_empty() {
            return Err(Error::new(ErrorKind::InvalidInput, "Enter a key first."));
        }
        redact::remember_stored(secret);
        self.change(|all| {
            all.insert(name.to_owned(), secret.to_owned());
        })
    }

    pub fn get(&self, name: &str) -> Option<String> {
        let value = self.read().ok()?.remove(name)?;
        redact::remember_stored(&value);
        Some(value)
    }

    pub fn remove(&self, name: &str) -> std::io::Result<()> {
        if !self.names().iter().any(|n| n == name) {
            return Ok(());
        }
        self.change(|all| {
            all.remove(name);
        })
    }

    /// Names only.
    pub fn names(&self) -> Vec<String> {
        self.on_disk().ok().flatten().map(|d| d.names).unwrap_or_default()
    }

    /// A second handle on the same keys. Every read looks at the file, so both always agree.
    pub(crate) fn same(&self) -> Store {
        Store { dir: self.dir.clone(), lock: self.lock, settings: Mutex::new(None) }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    pub(crate) fn settings_cell(&self) -> &Mutex<Option<serde_json::Map<String, serde_json::Value>>> {
        &self.settings
    }

    fn file(&self) -> PathBuf {
        self.dir.join("credentials.json")
    }

    fn on_disk(&self) -> std::io::Result<Option<OnDisk>> {
        match std::fs::read(self.file()) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|_| Error::new(ErrorKind::InvalidData, "The file with your saved keys is damaged. Enter the keys again.")),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn read(&self) -> std::io::Result<BTreeMap<String, String>> {
        let Some(disk) = self.on_disk()? else { return Ok(BTreeMap::new()) };
        if disk.sealed.is_empty() {
            return Ok(BTreeMap::new());
        }
        let lost = || {
            Error::new(
                ErrorKind::InvalidData,
                "Your saved keys can no longer be opened, because the key that locks them is missing or was changed. Enter the keys again.",
            )
        };
        let key = self.key(false)?.ok_or_else(lost)?;
        let mut sealed = BASE64_STANDARD.decode(&disk.sealed).map_err(|_| lost())?;
        if sealed.len() < NONCE {
            return Err(lost());
        }
        let mut body = sealed.split_off(NONCE);
        let nonce = aead::Nonce::try_assume_unique_for_key(&sealed).map_err(|_| lost())?;
        let plain = cipher(&key)?.open_in_place(nonce, aead::Aad::from(BOUND_TO), &mut body).map_err(|_| lost())?;
        serde_json::from_slice(plain).map_err(|_| lost())
    }

    fn change(&self, edit: impl FnOnce(&mut BTreeMap<String, String>)) -> std::io::Result<()> {
        make_private_dir(&self.dir)?;
        // Two running copies of the program must not lose each other's keys.
        let guard = private_file(&self.dir.join("credentials.lock"), false)?;
        guard.lock()?;
        let mut all = match self.read() {
            Ok(all) => all,
            Err(e) if e.kind() == ErrorKind::InvalidData => {
                let _ = std::fs::rename(self.file(), self.dir.join("credentials.unreadable.json"));
                BTreeMap::new()
            }
            Err(e) => return Err(e),
        };
        edit(&mut all);
        let key = self.key(true)?.ok_or_else(|| Error::other("The key that locks the file could not be made."))?;
        let nonce = crate::net::random::<NONCE>();
        let mut body = serde_json::to_vec(&all).map_err(Error::other)?;
        cipher(&key)?
            .seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(BOUND_TO), &mut body)
            .map_err(|_| Error::other("The keys could not be encrypted."))?;
        let mut sealed = nonce.to_vec();
        sealed.extend_from_slice(&body);
        let disk = OnDisk { names: all.keys().cloned().collect(), sealed: BASE64_STANDARD.encode(sealed) };
        write_private(&self.file(), &serde_json::to_vec_pretty(&disk).map_err(Error::other)?)
    }

    fn key(&self, create: bool) -> std::io::Result<Option<[u8; 32]>> {
        match self.lock {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            LockPlace::Keychain => keychain::key(&self.dir, create),
            LockPlace::File => {
                let file = key_file(&self.dir);
                match std::fs::read(&file) {
                    Ok(bytes) => match <[u8; 32]>::try_from(bytes) {
                        Ok(key) => Ok(Some(key)),
                        Err(_) if create => new_key(&file).map(Some),
                        Err(_) => Ok(None),
                    },
                    Err(e) if e.kind() == ErrorKind::NotFound && create => new_key(&file).map(Some),
                    Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(e),
                }
            }
        }
    }
}

fn key_file(dir: &Path) -> PathBuf {
    dir.join("credentials.key")
}

fn new_key(file: &Path) -> std::io::Result<[u8; 32]> {
    let key = crate::net::random::<32>();
    write_private(file, &key)?;
    Ok(key)
}

fn cipher(key: &[u8; 32]) -> std::io::Result<aead::LessSafeKey> {
    aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key).map(aead::LessSafeKey::new).map_err(|_| Error::other("The key could not be used."))
}

fn choose_lock(dir: &Path) -> LockPlace {
    // A key file from an earlier start stays in use, so that saved keys are never lost by a change of place.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if !key_file(dir).exists() && keychain::works(dir) {
        return LockPlace::Keychain;
    }
    let _ = dir;
    LockPlace::File
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod keychain {
    use std::io::Error;
    use std::path::Path;

    const SERVICE: &str = "V-O-U-Y VIDEO";

    /// Each folder has its own entry, so that a test or a second profile never touches the user's keys.
    fn account(dir: &Path) -> String {
        let full = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
        let digest = ring::digest::digest(&ring::digest::SHA256, full.to_string_lossy().as_bytes());
        format!("connections-{}", digest.as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect::<String>())
    }

    pub fn works(dir: &Path) -> bool {
        let _ = super::make_private_dir(dir);
        let trial = || -> keyring::Result<bool> {
            if keyring::Entry::new(SERVICE, &account(dir))?.get_secret().is_ok() {
                return Ok(true);
            }
            let entry = keyring::Entry::new(SERVICE, &format!("{}-trial", account(dir)))?;
            entry.set_secret(b"trial")?;
            let same = entry.get_secret()? == b"trial";
            entry.delete_credential()?;
            Ok(same)
        };
        trial().unwrap_or(false)
    }

    pub fn key(dir: &Path, create: bool) -> std::io::Result<Option<[u8; 32]>> {
        let failed = |_| Error::other("The system keychain did not answer. Unlock it and try again.");
        let entry = keyring::Entry::new(SERVICE, &account(dir)).map_err(failed)?;
        match entry.get_secret() {
            Ok(bytes) => Ok(<[u8; 32]>::try_from(bytes).ok()),
            Err(keyring::Error::NoEntry) if create => {
                let key = crate::net::random::<32>();
                entry.set_secret(&key).map_err(failed)?;
                Ok(Some(key))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }
}

pub(crate) fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

fn private_file(path: &Path, truncate: bool) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(truncate);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path)?;
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(file)
}

/// Replaces a file in one step. Only the user can read it.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        make_private_dir(dir)?;
    }
    let partial = path.with_extension(format!("{}.part", crate::net::random_hex(4)));
    let result = (|| {
        let mut file = private_file(&partial, true)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&partial, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;

    #[test]
    fn keeps_encrypts_and_forgets() {
        let dir = folder("credentials");
        let store = Store::open_with_key_file(dir.join("deep/keys"));
        assert_eq!(store.get("runway"), None);
        assert!(store.names().is_empty());
        store.set("runway", "  runway-secret-value  ").unwrap();
        store.set("fal", "fal-secret-value").unwrap();
        assert!(store.set("x", " ").is_err());
        assert_eq!(store.get("runway").as_deref(), Some("runway-secret-value"));
        assert_eq!(store.names(), ["fal", "runway"]);
        for entry in std::fs::read_dir(dir.join("deep/keys")).unwrap() {
            let path = entry.unwrap().path();
            let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
            assert!(!text.contains("secret-value"), "{} is readable", path.display());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600, "{}", path.display());
            }
        }
        assert!(!format!("{store:?}").contains("secret-value"));
        let again = Store::open_with_key_file(dir.join("deep/keys"));
        assert_eq!(again.get("fal").as_deref(), Some("fal-secret-value"));
        again.remove("fal").unwrap();
        again.remove("never there").unwrap();
        assert_eq!(store.names(), ["runway"]);
        assert_eq!(store.get("fal"), None);
        assert!(store.backend().contains("not against harmful software"));
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[test]
    fn says_when_keys_are_lost_and_starts_again() {
        let dir = folder("credentials-lost");
        let store = Store::open_with_key_file(dir.clone());
        store.set("a", "first-secret").unwrap();
        assert_eq!(store.problem(), None);
        std::fs::write(key_file(&dir), [7u8; 32]).unwrap();
        assert_eq!(store.get("a"), None);
        assert!(store.problem().unwrap().contains("Enter the keys again"));
        store.set("b", "second-secret").unwrap();
        assert_eq!(store.names(), ["b"]);
        assert!(dir.join("credentials.unreadable.json").exists());
        // A changed byte must be noticed, not decrypted to nonsense.
        let mut disk: OnDisk = serde_json::from_slice(&std::fs::read(store.file()).unwrap()).unwrap();
        let mut raw = BASE64_STANDARD.decode(&disk.sealed).unwrap();
        raw[NONCE + 1] ^= 1;
        disk.sealed = BASE64_STANDARD.encode(raw);
        std::fs::write(store.file(), serde_json::to_vec(&disk).unwrap()).unwrap();
        assert_eq!(store.get("b"), None);
    }

    #[test]
    fn two_writers_lose_nothing() {
        let dir = folder("credentials-two");
        std::thread::scope(|s| {
            for who in 0..4 {
                let dir = dir.clone();
                s.spawn(move || {
                    let store = Store::open_with_key_file(dir);
                    for n in 0..5 {
                        store.set(&format!("{who}-{n}"), "a-secret-value").unwrap();
                    }
                });
            }
        });
        assert_eq!(Store::open_with_key_file(dir).names().len(), 20);
    }
}
