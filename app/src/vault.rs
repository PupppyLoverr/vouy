//! Authenticated AES-256-GCM encryption at rest for Vouy secrets.
//!
//! Format: `"enc:v1:<base64url_nopad(12-byte nonce || ciphertext || 16-byte GCM tag)>"`
//!
//! Each call to [`seal`] derives a domain-separated 256-bit subkey via
//! `SHA-256("vouy-vault-v1:" || master_key || aad)`, generates a fresh 96-bit
//! CSPRNG nonce via `getrandom`, and binds `aad` via AES-256-GCM AEAD
//! additional authenticated data so ciphertext cannot be tampered with or
//! transplanted across fields or contexts.

use std::path::Path;
#[cfg(not(test))]
use std::path::PathBuf;
#[cfg(not(test))]
use std::sync::Mutex;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

pub const PREFIX: &str = "enc:v1:";

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const DOMAIN_SEP: &[u8] = b"vouy-vault-v1:";

#[cfg(all(unix, not(test)))]
const KEYCHAIN_SERVICE: &str = "uy.vo.vouy.vault";
#[cfg(all(unix, not(test)))]
const KEYCHAIN_ACCOUNT: &str = "master-key";

/// Overwrites `buf` with zeroes using volatile writes and a compiler fence so
/// the optimizer cannot elide the scrub of sensitive key or plaintext material.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for byte in buf.iter_mut() {
        // SAFETY: `byte` is a valid, aligned, exclusively borrowed `&mut u8`.
        unsafe {
            std::ptr::write_volatile(byte, 0);
        }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

struct SecretKey([u8; KEY_LEN]);

impl Drop for SecretKey {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.0);
    }
}

struct SecretBuf(Vec<u8>);

impl Drop for SecretBuf {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.0);
    }
}

/// Returns `true` if `s` carries the vault v1 envelope prefix.
pub fn is_sealed(s: &str) -> bool {
    s.starts_with(PREFIX)
}

fn derive_subkey(master: &[u8; KEY_LEN], aad: &str) -> SecretKey {
    let mut hasher = Sha256::new();
    hasher.update(DOMAIN_SEP);
    hasher.update(master);
    hasher.update(aad.as_bytes());
    let digest = hasher.finalize();
    let mut subkey = [0u8; KEY_LEN];
    subkey.copy_from_slice(digest.as_ref());
    SecretKey(subkey)
}

fn seal_with_key(master: &[u8; KEY_LEN], aad: &str, plaintext: &str) -> Result<String, String> {
    let subkey = derive_subkey(master, aad);
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|e| format!("vault CSPRNG failed: {e}"))?;

    let cipher = Aes256Gcm::new_from_slice(&subkey.0).map_err(|_| "vault cipher init failed".to_string())?;
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext.as_bytes(),
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| "vault encryption failed".to_string())?;

    let mut blob = SecretBuf(Vec::with_capacity(NONCE_LEN + ct.len()));
    blob.0.extend_from_slice(&nonce);
    blob.0.extend_from_slice(&ct);
    zeroize_bytes(&mut nonce);

    let encoded = URL_SAFE_NO_PAD.encode(&blob.0);
    Ok(format!("{PREFIX}{encoded}"))
}

fn open_with_key(master: &[u8; KEY_LEN], aad: &str, encoded: &str) -> Result<String, String> {
    let b64 = encoded
        .strip_prefix(PREFIX)
        .ok_or_else(|| "invalid vault envelope prefix".to_string())?;
    let blob = SecretBuf(
        URL_SAFE_NO_PAD
            .decode(b64)
            .map_err(|_| "invalid vault base64 payload".to_string())?,
    );
    if blob.0.len() < NONCE_LEN + TAG_LEN {
        return Err("truncated vault payload".into());
    }
    let (nonce_bytes, ct) = blob.0.split_at(NONCE_LEN);
    let subkey = derive_subkey(master, aad);
    let cipher = Aes256Gcm::new_from_slice(&subkey.0).map_err(|_| "vault cipher init failed".to_string())?;
    let plain = cipher
        .decrypt(
            Nonce::from_slice(nonce_bytes),
            Payload {
                msg: ct,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| "vault decryption failed: invalid key, AAD, or tampered data".to_string())?;

    match String::from_utf8(plain) {
        Ok(s) => Ok(s),
        Err(e) => {
            let mut bad = e.into_bytes();
            zeroize_bytes(&mut bad);
            Err("vault plaintext is not valid UTF-8".into())
        }
    }
}

/// Encrypts `plaintext` with AES-256-GCM bound to `aad`.
pub fn seal(aad: &str, plaintext: &str) -> Result<String, String> {
    let master = master_key()?;
    seal_with_key(&master.0, aad, plaintext)
}

/// Decrypts an `"enc:v1:..."` envelope bound to `aad`.
pub fn open(aad: &str, encoded: &str) -> Result<String, String> {
    let master = master_key()?;
    open_with_key(&master.0, aad, encoded)
}

/// Transparently decrypts `"enc:v1:..."` values while passing legacy plaintext
/// strings through unchanged so existing configs migrate seamlessly on save.
pub fn open_or_plain(aad: &str, value: &str) -> Result<String, String> {
    if is_sealed(value) {
        open(aad, value)
    } else {
        Ok(value.to_string())
    }
}

#[cfg(test)]
fn master_key() -> Result<SecretKey, String> {
    // Deterministic in-memory key for tests so unit tests never touch the host
    // OS Keychain or ~/.vouy.
    let digest = Sha256::digest(b"vouy-vault-deterministic-test-master-key-v1");
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(digest.as_ref());
    Ok(SecretKey(key))
}

#[cfg(not(test))]
static MASTER_KEY: Mutex<Option<[u8; KEY_LEN]>> = Mutex::new(None);

#[cfg(not(test))]
fn master_key() -> Result<SecretKey, String> {
    let mut guard = MASTER_KEY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = *guard {
        return Ok(SecretKey(cached));
    }
    let loaded = load_or_create_master_key()?;
    *guard = Some(loaded.0);
    Ok(loaded)
}

#[cfg(not(test))]
fn vault_key_path() -> PathBuf {
    crate::config::dir().join("vault").join("master.key")
}

fn decode_key_text(text: &str) -> Result<SecretKey, String> {
    let raw = SecretBuf(
        URL_SAFE_NO_PAD
            .decode(text.trim())
            .map_err(|_| "corrupted vault master key encoding".to_string())?,
    );
    if raw.0.len() != KEY_LEN {
        return Err("invalid vault master key length".into());
    }
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&raw.0);
    Ok(SecretKey(key))
}

fn read_key_file(path: &Path) -> Result<Option<SecretKey>, String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => SecretBuf(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("could not read vault key file: {e}")),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path)
            && (meta.permissions().mode() & 0o077) != 0
        {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    let text = std::str::from_utf8(&bytes.0).map_err(|_| "invalid UTF-8 in vault key file".to_string())?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    #[cfg(all(windows, not(test)))]
    if let Some(dpapi_b64) = text.trim().strip_prefix("dpapi:") {
        let protected = URL_SAFE_NO_PAD
            .decode(dpapi_b64)
            .map_err(|_| "corrupted DPAPI vault blob".to_string())?;
        let plain = win_dpapi::unprotect(&protected)?;
        if plain.0.len() != KEY_LEN {
            return Err("invalid DPAPI vault master key length".into());
        }
        let mut key = [0u8; KEY_LEN];
        key.copy_from_slice(&plain.0);
        return Ok(Some(SecretKey(key)));
    }
    decode_key_text(text).map(Some)
}

/// Atomically writes `key` to `path` inside a `0o700` directory with `0o600`
/// file permissions before any key bytes hit disk.
fn write_key_file(path: &Path, key: &[u8; KEY_LEN]) -> Result<SecretKey, String> {
    use std::io::Write;

    let parent = path.parent().ok_or_else(|| "invalid vault key path".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("could not create vault dir: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }

    let mut payload = {
        #[cfg(all(windows, not(test)))]
        {
            match win_dpapi::protect(key) {
                Ok(protected) => SecretBuf(format!("dpapi:{}\n", URL_SAFE_NO_PAD.encode(&protected)).into_bytes()),
                Err(_) => SecretBuf(format!("{}\n", URL_SAFE_NO_PAD.encode(key)).into_bytes()),
            }
        }
        #[cfg(not(all(windows, not(test))))]
        {
            SecretBuf(format!("{}\n", URL_SAFE_NO_PAD.encode(key)).into_bytes())
        }
    };

    let mut rand_suffix = [0u8; 8];
    let _ = getrandom::fill(&mut rand_suffix);
    let suffix: String = rand_suffix.iter().map(|b| format!("{b:02x}")).collect();
    let tmp = parent.join(format!(".master.key.{}.{suffix}.tmp", std::process::id()));

    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let mut file = opts.open(&tmp).map_err(|e| format!("could not create vault key temp file: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = file.set_permissions(std::fs::Permissions::from_mode(0o600)) {
            drop(file);
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("could not tighten vault key permissions: {e}"));
        }
    }
    if let Err(e) = file.write_all(&payload.0).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not write vault key file: {e}"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        unsafe extern "C" {
            fn vouy_set_private_acl(handle: *mut std::ffi::c_void) -> i32;
        }
        let _ = unsafe { vouy_set_private_acl(file.as_raw_handle()) };
    }
    drop(file);
    zeroize_bytes(&mut payload.0);

    // Avoid overwriting a key created concurrently by another Vouy process.
    #[cfg(unix)]
    {
        match std::fs::hard_link(&tmp, path) {
            Ok(()) => {
                let _ = std::fs::remove_file(&tmp);
                return Ok(SecretKey(*key));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let _ = std::fs::remove_file(&tmp);
                if let Some(existing) = read_key_file(path)? {
                    return Ok(existing);
                }
            }
            Err(_) => {
                // Filesystems without hard links fall back to atomic rename.
            }
        }
    }

    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not install vault key file: {e}"));
    }
    Ok(SecretKey(*key))
}

#[cfg(all(target_os = "macos", not(test)))]
fn mac_keychain_load() -> Option<SecretKey> {
    use std::process::{Command, Stdio};

    let out = Command::new("security")
        .args(["find-generic-password", "-s", KEYCHAIN_SERVICE, "-a", KEYCHAIN_ACCOUNT, "-w"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut stdout = SecretBuf(out.stdout);
    let key = std::str::from_utf8(&stdout.0).ok().and_then(|s| decode_key_text(s).ok());
    zeroize_bytes(&mut stdout.0);
    key
}

#[cfg(all(target_os = "macos", not(test)))]
fn mac_keychain_store(key: &[u8; KEY_LEN]) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};

    // Pipe via `security -i` stdin so the master key never appears in process argv.
    let mut cmd_bytes = SecretBuf(
        format!(
            "add-generic-password -U -s {KEYCHAIN_SERVICE} -a {KEYCHAIN_ACCOUNT} -w {}\n",
            URL_SAFE_NO_PAD.encode(key)
        )
        .into_bytes(),
    );
    let Ok(mut child) = Command::new("security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let wrote = child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(&cmd_bytes.0).is_ok());
    zeroize_bytes(&mut cmd_bytes.0);
    if !wrote {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    }
    child.wait().is_ok_and(|s| s.success())
}

#[cfg(all(unix, not(target_os = "macos"), not(test)))]
fn wait_child_bounded(child: &mut std::process::Child, timeout: std::time::Duration) -> Option<std::process::ExitStatus> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    }
}

#[cfg(all(unix, not(target_os = "macos"), not(test)))]
fn linux_secret_tool_load() -> Option<SecretKey> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return None;
    }
    let mut child = Command::new("secret-tool")
        .args(["lookup", "service", KEYCHAIN_SERVICE, "account", KEYCHAIN_ACCOUNT])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let status = wait_child_bounded(&mut child, std::time::Duration::from_secs(2))?;
    if !status.success() {
        return None;
    }
    let mut raw = SecretBuf(Vec::new());
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_end(&mut raw.0);
    }
    std::str::from_utf8(&raw.0).ok().and_then(|s| decode_key_text(s).ok())
}

#[cfg(all(unix, not(target_os = "macos"), not(test)))]
fn linux_secret_tool_store(key: &[u8; KEY_LEN]) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};

    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return false;
    }
    let mut encoded = SecretBuf(URL_SAFE_NO_PAD.encode(key).into_bytes());
    let Ok(mut child) = Command::new("secret-tool")
        .args([
            "store",
            "--label=Vouy Vault Master Key",
            "service",
            KEYCHAIN_SERVICE,
            "account",
            KEYCHAIN_ACCOUNT,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let wrote = child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(&encoded.0).is_ok());
    zeroize_bytes(&mut encoded.0);
    if !wrote {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    }
    wait_child_bounded(&mut child, std::time::Duration::from_secs(2)).is_some_and(|s| s.success())
}

#[cfg(all(windows, not(test)))]
mod win_dpapi {
    use super::{SecretBuf, zeroize_bytes};
    use std::ffi::c_void;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    pub(super) fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut input = plain.to_vec();
        let in_blob = DataBlob {
            cb_data: u32::try_from(input.len()).map_err(|_| "DPAPI input too large".to_string())?,
            pb_data: input.as_mut_ptr(),
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        zeroize_bytes(&mut input);
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err("CryptProtectData failed".into());
        }
        let slice = unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
        let result = slice.to_vec();
        unsafe {
            LocalFree(out_blob.pb_data as *mut c_void);
        }
        Ok(result)
    }

    pub(super) fn unprotect(protected: &[u8]) -> Result<SecretBuf, String> {
        let mut input = protected.to_vec();
        let in_blob = DataBlob {
            cb_data: u32::try_from(input.len()).map_err(|_| "DPAPI blob too large".to_string())?,
            pb_data: input.as_mut_ptr(),
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err("CryptUnprotectData failed".into());
        }
        let out_slice = unsafe { std::slice::from_raw_parts_mut(out_blob.pb_data, out_blob.cb_data as usize) };
        let result = SecretBuf(out_slice.to_vec());
        zeroize_bytes(out_slice);
        unsafe {
            LocalFree(out_blob.pb_data as *mut c_void);
        }
        Ok(result)
    }
}

#[cfg(not(test))]
fn load_or_create_master_key() -> Result<SecretKey, String> {
    let key_path = vault_key_path();

    #[cfg(target_os = "macos")]
    {
        if let Some(key) = mac_keychain_load() {
            return Ok(key);
        }
        if let Some(key) = read_key_file(&key_path)? {
            // Opportunistically mirror into Keychain when unlocked.
            let _ = mac_keychain_store(&key.0);
            return Ok(key);
        }
        let mut fresh = SecretKey([0u8; KEY_LEN]);
        getrandom::fill(&mut fresh.0).map_err(|e| format!("vault CSPRNG failed: {e}"))?;
        if mac_keychain_store(&fresh.0) {
            return Ok(fresh);
        }
        return write_key_file(&key_path, &fresh.0);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(key) = read_key_file(&key_path)? {
            return Ok(key);
        }
        if let Some(key) = linux_secret_tool_load() {
            return Ok(key);
        }
        let mut fresh = SecretKey([0u8; KEY_LEN]);
        getrandom::fill(&mut fresh.0).map_err(|e| format!("vault CSPRNG failed: {e}"))?;
        let _ = linux_secret_tool_store(&fresh.0);
        return write_key_file(&key_path, &fresh.0);
    }

    #[cfg(windows)]
    {
        if let Some(key) = read_key_file(&key_path)? {
            return Ok(key);
        }
        let mut fresh = SecretKey([0u8; KEY_LEN]);
        getrandom::fill(&mut fresh.0).map_err(|e| format!("vault CSPRNG failed: {e}"))?;
        return write_key_file(&key_path, &fresh.0);
    }

    #[cfg(not(any(unix, windows)))]
    {
        if let Some(key) = read_key_file(&key_path)? {
            return Ok(key);
        }
        let mut fresh = SecretKey([0u8; KEY_LEN]);
        getrandom::fill(&mut fresh.0).map_err(|e| format!("vault CSPRNG failed: {e}"))?;
        write_key_file(&key_path, &fresh.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_seal_and_open() {
        let aad = "config:keys:openai";
        let secret = "sk-proj-test-secret-key-1234567890";
        let sealed = seal(aad, secret).unwrap();
        assert!(is_sealed(&sealed));
        assert!(!sealed.contains(secret));
        let opened = open(aad, &sealed).unwrap();
        assert_eq!(opened, secret);
    }

    #[test]
    fn unique_nonces_per_seal() {
        let aad = "config:keys:anthropic";
        let secret = "sk-ant-same-plaintext-every-time";
        let s1 = seal(aad, secret).unwrap();
        let s2 = seal(aad, secret).unwrap();
        assert_ne!(s1, s2);

        let b1 = URL_SAFE_NO_PAD.decode(s1.strip_prefix(PREFIX).unwrap()).unwrap();
        let b2 = URL_SAFE_NO_PAD.decode(s2.strip_prefix(PREFIX).unwrap()).unwrap();
        assert_ne!(&b1[..NONCE_LEN], &b2[..NONCE_LEN]);
        assert_eq!(open(aad, &s1).unwrap(), secret);
        assert_eq!(open(aad, &s2).unwrap(), secret);
    }

    #[test]
    fn tamper_detection_fails_for_nonce_ciphertext_and_tag() {
        let aad = "config:keys:deepseek";
        let sealed = seal(aad, "sk-deepseek-secret-payload").unwrap();
        let raw = URL_SAFE_NO_PAD.decode(sealed.strip_prefix(PREFIX).unwrap()).unwrap();

        for idx in [0, NONCE_LEN, raw.len() - 1] {
            let mut mutated = raw.clone();
            mutated[idx] ^= 0x01;
            let tampered = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(&mutated));
            assert!(open(aad, &tampered).is_err(), "bit flip at byte {idx} must fail");
        }
    }

    #[test]
    fn wrong_aad_and_wrong_key_rejected() {
        let sealed = seal("config:keys:openai", "sk-openai-only").unwrap();
        assert!(open("config:keys:anthropic", &sealed).is_err());
        assert!(open("", &sealed).is_err());

        let k1 = [0x11u8; KEY_LEN];
        let k2 = [0x22u8; KEY_LEN];
        let s = seal_with_key(&k1, "ctx", "secret").unwrap();
        assert_eq!(open_with_key(&k1, "ctx", &s).unwrap(), "secret");
        assert!(open_with_key(&k2, "ctx", &s).is_err());
    }

    #[test]
    fn legacy_plaintext_compatibility_via_open_or_plain() {
        let aad = "config:keys:legacy";
        let plain = "sk-legacy-plaintext-key";
        assert!(!is_sealed(plain));
        assert_eq!(open_or_plain(aad, plain).unwrap(), plain);

        let sealed = seal(aad, plain).unwrap();
        assert!(is_sealed(&sealed));
        assert_eq!(open_or_plain(aad, &sealed).unwrap(), plain);

        // Corrupted sealed envelope must NOT silently fall back to returning ciphertext.
        assert!(open_or_plain(aad, "enc:v1:not-valid-base64!!!").is_err());
        assert!(open_or_plain("config:keys:other", &sealed).is_err());
    }

    #[test]
    fn empty_string_and_unicode_roundtrip() {
        let aad = "config:keys:empty";
        let s_empty = seal(aad, "").unwrap();
        assert!(is_sealed(&s_empty));
        assert_eq!(open(aad, &s_empty).unwrap(), "");

        let unicode = "clé-secrète-🔐-日本語";
        let s_uni = seal(aad, unicode).unwrap();
        assert_eq!(open(aad, &s_uni).unwrap(), unicode);
    }

    #[test]
    fn malformed_and_truncated_envelopes_rejected() {
        assert!(open("aad", "plain-without-prefix").is_err());
        assert!(open("aad", "enc:v1:").is_err());
        let too_short = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode([0u8; NONCE_LEN + TAG_LEN - 1]));
        assert!(open("aad", &too_short).is_err());
    }

    #[test]
    fn zeroize_bytes_scrubs_buffer() {
        let mut buf = [0xAAu8; 64];
        zeroize_bytes(&mut buf);
        assert!(buf.iter().all(|&b| b == 0));
    }

    #[test]
    fn key_file_store_and_load_enforces_strict_permissions() {
        let mut nonce = [0u8; 6];
        getrandom::fill(&mut nonce).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "vouy-vault-test-{}-{}",
            std::process::id(),
            URL_SAFE_NO_PAD.encode(nonce)
        ));
        let key_path = dir.join("vault").join("master.key");
        let mut raw_key = [0u8; KEY_LEN];
        getrandom::fill(&mut raw_key).unwrap();

        let written = write_key_file(&key_path, &raw_key).unwrap();
        assert_eq!(written.0, raw_key);

        let loaded = read_key_file(&key_path).unwrap().unwrap();
        assert_eq!(loaded.0, raw_key);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file_mode = std::fs::metadata(&key_path).unwrap().permissions().mode() & 0o777;
            let dir_mode = std::fs::metadata(key_path.parent().unwrap()).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600);
            assert_eq!(dir_mode, 0o700);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
