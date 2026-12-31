use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};

use base64::Engine as _;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::time::{Duration, Instant, timeout};

use super::{Answer, Live, unknown};

const SLOW: Duration = Duration::from_secs(30);
const BOOT: Duration = Duration::from_secs(120);
const WATCH_MOST: u64 = 60;
const PICTURE: usize = 8 << 20;
const NO_MAC: &str = "iPhone simulators need a Mac with Xcode.";
const NO_ANDROID: &str = "Android emulators need the Android tools on this computer.";

static WATCHES: OnceLock<Mutex<HashMap<(String, String), tokio::task::AbortHandle>>> = OnceLock::new();
static POINTS: OnceLock<Mutex<HashMap<String, (f64, f64)>>> = OnceLock::new();
static PLACES: OnceLock<Mutex<HashMap<(String, String), PathBuf>>> = OnceLock::new();
type Kept = (Vec<u8>, &'static str, Instant);
static LAST: OnceLock<Mutex<HashMap<String, Kept>>> = OnceLock::new();
const FRESH: Duration = Duration::from_millis(1500);
const NO_TURN: &str = "iPhone simulators can only be turned in the Simulator app on the Mac.";

#[derive(Clone, Debug, PartialEq)]
pub enum Sim {
    Ios(String),
    Android(String),
    Avd(String),
}

pub fn parse_id(id: &str) -> Result<Sim, String> {
    let (kind, name) = id.split_once(':').ok_or("That simulator is not known.")?;
    let ok = !name.is_empty() && !name.starts_with('-') && name.len() <= 128 && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'));
    if !ok {
        return Err("That simulator is not known.".into());
    }
    match kind {
        "ios" if name.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') => Ok(Sim::Ios(name.into())),
        "android" => Ok(Sim::Android(name.into())),
        "avd" => Ok(Sim::Avd(name.into())),
        _ => Err("That simulator is not known.".into()),
    }
}

fn sdk_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join("Library/Android/sdk"));
        dirs.push(home.join("Android/Sdk"));
    }
    dirs
}

fn tool(name: &str, sub: &str) -> Option<PathBuf> {
    let mut places: Vec<PathBuf> = sdk_dirs().into_iter().map(|d| d.join(sub)).collect();
    places.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path));
    }
    places.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

fn adb() -> Result<PathBuf, String> {
    tool("adb", "platform-tools").ok_or_else(|| NO_ANDROID.to_string())
}

fn xcrun() -> Result<PathBuf, String> {
    if !cfg!(target_os = "macos") {
        return Err(NO_MAC.into());
    }
    tool("xcrun", "").ok_or_else(|| NO_MAC.to_string())
}

async fn run(program: &PathBuf, args: &[&str], wait: Duration) -> Result<Vec<u8>, String> {
    let mut c = Command::new(program);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let out = timeout(wait, c.output()).await.map_err(|_| "The simulator took too long.".to_string())?.map_err(|_| "The simulator tools didn't start.".to_string())?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let said = String::from_utf8_lossy(&out.stderr).lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default().trim().chars().take(200).collect::<String>();
    Err(if said.is_empty() { "The simulator said no.".into() } else { said })
}

pub fn parse_simctl(raw: &str) -> Vec<Value> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else { return vec![] };
    let mut out: Vec<(bool, String, Value)> = vec![];
    for (runtime, list) in v["devices"].as_object().into_iter().flatten() {
        if !runtime.contains("iOS") {
            continue;
        }
        let os = runtime.rsplit('.').next().unwrap_or("iOS").replacen("iOS-", "iOS ", 1).replace('-', ".");
        for d in list.as_array().into_iter().flatten().filter(|d| d["isAvailable"].as_bool().unwrap_or(false)) {
            let (Some(udid), Some(name)) = (d["udid"].as_str(), d["name"].as_str()) else { continue };
            let on = d["state"] == "Booted";
            out.push((on, name.to_string(), json!({"id": format!("ios:{udid}"), "kind": "ios", "name": name, "os": os, "on": on})));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.starts_with("iPhone").cmp(&a.1.starts_with("iPhone"))).then_with(|| b.2["os"].as_str().cmp(&a.2["os"].as_str())).then_with(|| a.1.cmp(&b.1)));
    out.into_iter().map(|o| o.2).collect()
}

pub fn parse_adb(raw: &str) -> Vec<(String, String)> {
    raw.lines()
        .skip(1)
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let serial = w.next()?;
            (w.next()? == "device").then_some(())?;
            let model = w.find_map(|f| f.strip_prefix("model:")).unwrap_or(serial).replace('_', " ");
            Some((serial.to_string(), model))
        })
        .collect()
}

async fn ios_list() -> Vec<Value> {
    let Ok(x) = xcrun() else { return vec![] };
    run(&x, &["simctl", "list", "devices", "available", "-j"], SLOW).await.map(|o| parse_simctl(&String::from_utf8_lossy(&o))).unwrap_or_default()
}

async fn android_list() -> Vec<Value> {
    let Ok(a) = adb() else { return vec![] };
    let mut out = vec![];
    let running = run(&a, &["devices", "-l"], SLOW).await.map(|o| parse_adb(&String::from_utf8_lossy(&o))).unwrap_or_default();
    let mut names: Vec<String> = vec![];
    for (serial, model) in &running {
        let avd = if serial.starts_with("emulator-") {
            run(&a, &["-s", serial, "emu", "avd", "name"], Duration::from_secs(5)).await.ok().and_then(|o| String::from_utf8_lossy(&o).lines().next().map(|l| l.trim().to_string()))
        } else {
            None
        };
        names.extend(avd.clone());
        out.push(json!({"id": format!("android:{serial}"), "kind": "android", "name": avd.map(|n| n.replace('_', " ")).unwrap_or_else(|| model.clone()), "os": "Android", "on": true}));
    }
    if let Some(e) = tool("emulator", "emulator")
        && let Ok(o) = run(&e, &["-list-avds"], SLOW).await
    {
        for avd in String::from_utf8_lossy(&o).lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("INFO") && parse_id(&format!("avd:{l}")).is_ok()) {
            if !names.iter().any(|n| n == avd) {
                out.push(json!({"id": format!("avd:{avd}"), "kind": "android", "name": avd.replace('_', " "), "os": "Android", "on": false}));
            }
        }
    }
    out
}

fn machine() -> String {
    std::env::var("VOUY_NAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_string()))
        .or_else(|| std::process::Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "This computer".into())
}

async fn list(who: &str, work: &Path) -> Answer {
    let (mut sims, android) = tokio::join!(ios_list(), android_list());
    let has_android = adb().is_ok() || tool("emulator", "emulator").is_some();
    sims.extend(android);
    sims.truncate(super::studio::MOST_ROWS);
    for s in &mut sims {
        let id = s["id"].as_str().unwrap_or_default().to_string();
        let (project, cwd) = place_of(who, &id, work).map_or((Value::Null, Value::Null), |(p, c)| (json!(p), json!(c)));
        s["project"] = project;
        s["cwd"] = cwd;
    }
    let note = match (xcrun().is_ok(), has_android) {
        (true, true) => None,
        (true, false) => Some(NO_ANDROID.to_string()),
        (false, true) => Some(NO_MAC.to_string()),
        (false, false) => Some(format!("{NO_MAC} {NO_ANDROID}")),
    };
    Ok(json!({"machine": machine(), "sims": sims, "note": note}))
}

async fn start(sim: &Sim) -> Answer {
    match sim {
        Sim::Ios(udid) => {
            let x = xcrun()?;
            if let Err(e) = run(&x, &["simctl", "boot", udid], BOOT).await
                && !e.contains("Booted")
            {
                return Err(e);
            }
            run(&x, &["simctl", "bootstatus", udid, "-b"], BOOT).await?;
        }
        Sim::Android(serial) => {
            run(&adb()?, &["-s", serial, "wait-for-device"], BOOT).await?;
        }
        Sim::Avd(name) => {
            let e = tool("emulator", "emulator").ok_or(NO_ANDROID)?;
            let a = adb()?;
            let before: Vec<String> = run(&a, &["devices"], SLOW).await.map(|o| parse_adb(&String::from_utf8_lossy(&o)).into_iter().map(|d| d.0).collect()).unwrap_or_default();
            let mut c = Command::new(&e);
            c.args(["-avd", name, "-no-snapshot-save"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            #[cfg(unix)]
            c.process_group(0);
            c.spawn().map_err(|_| "The emulator didn't start.".to_string())?;
            let until = Instant::now() + BOOT;
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let now: Vec<String> = run(&a, &["devices"], SLOW).await.map(|o| parse_adb(&String::from_utf8_lossy(&o)).into_iter().map(|d| d.0).collect()).unwrap_or_default();
                if let Some(serial) = now.iter().find(|s| !before.contains(s)) {
                    let booted = run(&a, &["-s", serial, "shell", "getprop", "sys.boot_completed"], SLOW).await.unwrap_or_default();
                    if String::from_utf8_lossy(&booted).trim() == "1" {
                        return Ok(json!({"on": true, "id": format!("android:{serial}")}));
                    }
                }
                if Instant::now() > until {
                    return Err("The emulator did not finish starting in two minutes.".into());
                }
            }
        }
    }
    Ok(json!({"on": true}))
}

async fn stop(sim: &Sim) -> Answer {
    match sim {
        Sim::Ios(udid) => run(&xcrun()?, &["simctl", "shutdown", udid], SLOW).await.map(drop)?,
        Sim::Android(serial) => run(&adb()?, &["-s", serial, "emu", "kill"], SLOW).await.map(drop)?,
        Sim::Avd(_) => {}
    }
    Ok(json!({"on": false}))
}

pub fn size_of(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() > 24 && &b[..8] == b"\x89PNG\r\n\x1a\n" {
        return Some((u32::from_be_bytes([b[16], b[17], b[18], b[19]]), u32::from_be_bytes([b[20], b[21], b[22], b[23]])));
    }
    let mut i = 2;
    while i + 9 < b.len() && b[0] == 0xff && b[1] == 0xd8 {
        if b[i] != 0xff {
            return None;
        }
        let marker = b[i + 1];
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            return Some((u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32, u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32));
        }
        i += 2 + len;
    }
    None
}

async fn picture(sim: &Sim) -> Result<(Vec<u8>, &'static str), String> {
    let (bytes, mime) = match sim {
        Sim::Ios(udid) => {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let file = std::env::temp_dir().join(format!("vouy-sim-{}-{}.jpg", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            let path = file.to_string_lossy().into_owned();
            let got = run(&xcrun()?, &["simctl", "io", udid, "screenshot", "--type=jpeg", "--mask=ignored", &path], SLOW).await;
            let bytes = got.and_then(|_| std::fs::read(&file).map_err(|_| "The simulator sent no picture.".to_string()));
            let _ = std::fs::remove_file(&file);
            (bytes?, "image/jpeg")
        }
        Sim::Android(serial) => (run(&adb()?, &["-s", serial, "exec-out", "screencap", "-p"], SLOW).await?, "image/png"),
        Sim::Avd(_) => return Err("Start this emulator first.".into()),
    };
    if bytes.len() > PICTURE {
        return Err("The screen picture is too big to send.".into());
    }
    if size_of(&bytes).is_none() {
        return Err("The simulator sent no picture.".into());
    }
    Ok((bytes, mime))
}

fn kept(id: &str) -> Option<(Vec<u8>, &'static str)> {
    let all = LAST.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner());
    all.get(id).filter(|(_, _, at)| at.elapsed() < FRESH).map(|(b, m, _)| (b.clone(), *m))
}

fn keep(id: &str, bytes: Vec<u8>, mime: &'static str) {
    let mut all = LAST.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|_, (_, _, at)| at.elapsed() < FRESH);
    all.insert(id.to_string(), (bytes, mime, Instant::now()));
}

async fn shot(id: &str, sim: &Sim) -> Answer {
    let (bytes, mime) = match kept(id) {
        Some(p) => p,
        None => picture(sim).await?,
    };
    let (w, h) = size_of(&bytes).unwrap_or_default();
    Ok(json!({"image": base64::engine::general_purpose::STANDARD.encode(&bytes), "mime": mime, "width": w, "height": h}))
}

fn idb() -> Result<PathBuf, String> {
    tool("idb", "").ok_or_else(|| "Tapping and typing on an iPhone simulator needs idb (fb-idb) on the Mac.".to_string())
}

async fn ios_points(udid: &str) -> (f64, f64) {
    let cache = POINTS.get_or_init(Mutex::default);
    if let Some(p) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(udid) {
        return *p;
    }
    let mut size = (393.0, 852.0);
    if let Ok(i) = idb()
        && let Ok(o) = run(&i, &["describe", "--udid", udid, "--json"], SLOW).await
        && let Ok(v) = serde_json::from_slice::<Value>(&o)
    {
        let d = &v["screen_dimensions"];
        if let (Some(w), Some(h)) = (d["width_points"].as_f64(), d["height_points"].as_f64()) {
            size = (w, h);
        }
    }
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(udid.to_string(), size);
    size
}

pub fn ratio(v: &Value) -> Result<f64, String> {
    v.as_f64().filter(|n| n.is_finite()).map(|n| n.clamp(0.0, 1.0)).ok_or_else(|| "Say where to tap.".to_string())
}

pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

pub fn android_text(text: &str) -> Result<String, String> {
    if text.is_empty() || text.len() > 2_000 {
        return Err("Type 1 to 2,000 letters.".into());
    }
    if !text.chars().all(|c| c.is_ascii_graphic() || c == ' ') {
        return Err("Android can only type plain letters, numbers and signs this way.".into());
    }
    Ok(quote(&text.replace('%', "\\%").replace(' ', "%s")))
}

pub fn android_size(raw: &str) -> Option<(f64, f64)> {
    let line = raw.lines().rfind(|l| l.contains("size:"))?;
    let (w, h) = line.rsplit(' ').next()?.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

async fn tap(sim: &Sim, ask: &Value) -> Answer {
    let (x, y) = (ratio(&ask["x"])?, ratio(&ask["y"])?);
    match sim {
        Sim::Ios(udid) => {
            let i = idb()?;
            let (w, h) = ios_points(udid).await;
            run(&i, &["ui", "tap", "--udid", udid, &((x * w).round() as i64).to_string(), &((y * h).round() as i64).to_string()], SLOW).await?;
        }
        Sim::Android(serial) => {
            let a = adb()?;
            let raw = run(&a, &["-s", serial, "shell", "wm", "size"], SLOW).await?;
            let (w, h) = android_size(&String::from_utf8_lossy(&raw)).ok_or("The emulator did not say its screen size.")?;
            run(&a, &["-s", serial, "shell", "input", "tap", &((x * w).round() as i64).to_string(), &((y * h).round() as i64).to_string()], SLOW).await?;
        }
        Sim::Avd(_) => return Err("Start this emulator first.".into()),
    }
    Ok(json!({}))
}

async fn typed(sim: &Sim, text: &str) -> Answer {
    match sim {
        Sim::Ios(udid) => {
            if text.is_empty() || text.len() > 2_000 {
                return Err("Type 1 to 2,000 letters.".into());
            }
            run(&idb()?, &["ui", "text", "--udid", udid, "--", text], SLOW).await?;
        }
        Sim::Android(serial) => {
            run(&adb()?, &["-s", serial, "shell", "input", "text", &android_text(text)?], SLOW).await?;
        }
        Sim::Avd(_) => return Err("Start this emulator first.".into()),
    }
    Ok(json!({}))
}

async fn home(sim: &Sim) -> Answer {
    match sim {
        Sim::Ios(udid) => run(&idb()?, &["ui", "button", "--udid", udid, "HOME"], SLOW).await.map(drop)?,
        Sim::Android(serial) => run(&adb()?, &["-s", serial, "shell", "input", "keyevent", "KEYCODE_HOME"], SLOW).await.map(drop)?,
        Sim::Avd(_) => return Err("Start this emulator first.".into()),
    }
    Ok(json!({}))
}

async fn swipe(sim: &Sim, ask: &Value) -> Answer {
    let (x, y, x2, y2) = (ratio(&ask["x"])?, ratio(&ask["y"])?, ratio(&ask["x2"])?, ratio(&ask["y2"])?);
    let at = |v: f64, size: f64| ((v * size).round() as i64).to_string();
    match sim {
        Sim::Ios(udid) => {
            let i = idb()?;
            let (w, h) = ios_points(udid).await;
            run(&i, &["ui", "swipe", "--udid", udid, &at(x, w), &at(y, h), &at(x2, w), &at(y2, h)], SLOW).await?;
        }
        Sim::Android(serial) => {
            let a = adb()?;
            let raw = run(&a, &["-s", serial, "shell", "wm", "size"], SLOW).await?;
            let (w, h) = android_size(&String::from_utf8_lossy(&raw)).ok_or("The emulator did not say its screen size.")?;
            run(&a, &["-s", serial, "shell", "input", "swipe", &at(x, w), &at(y, h), &at(x2, w), &at(y2, h), "300"], SLOW).await?;
        }
        Sim::Avd(_) => return Err("Start this emulator first.".into()),
    }
    Ok(json!({}))
}

pub fn turn_of(turn: &str) -> Result<u8, String> {
    match turn {
        "up" => Ok(0),
        "left" => Ok(1),
        "down" => Ok(2),
        "right" => Ok(3),
        _ => Err("Turn it up, left, right or down.".into()),
    }
}

async fn rotate(sim: &Sim, turn: &str) -> Answer {
    let n = turn_of(turn)?;
    match sim {
        Sim::Ios(_) => {
            xcrun()?;
            return Err(NO_TURN.into());
        }
        Sim::Android(serial) => {
            let a = adb()?;
            run(&a, &["-s", serial, "shell", "settings", "put", "system", "accelerometer_rotation", "0"], SLOW).await?;
            run(&a, &["-s", serial, "shell", "settings", "put", "system", "user_rotation", &n.to_string()], SLOW).await?;
        }
        Sim::Avd(_) => return Err("Start this emulator first.".into()),
    }
    Ok(json!({"turn": turn}))
}

pub fn good_url(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://")) && url.len() <= 2_000 && url.chars().all(|c| c.is_ascii_graphic())
}

async fn open(sim: &Sim, url: &str) -> Answer {
    if !good_url(url) {
        return Err("Open a web address that starts with http:// or https://.".into());
    }
    match sim {
        Sim::Ios(udid) => run(&xcrun()?, &["simctl", "openurl", udid, url], SLOW).await.map(drop)?,
        Sim::Android(serial) => run(&adb()?, &["-s", serial, "shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", &quote(url)], SLOW).await.map(drop)?,
        Sim::Avd(_) => return Err("Start this emulator first.".into()),
    }
    Ok(json!({}))
}

fn who(at: &Live) -> String {
    match &at.who {
        crate::WsIdentity::GateKey(k) => format!("k:{}", super::studio::stamp(k.as_bytes())),
        crate::WsIdentity::OrgUser(u) => format!("u:{}", u.id),
    }
}

pub fn project_root(work: &Path, cwd: &str) -> Result<PathBuf, String> {
    let root = work.canonicalize().map_err(|_| "Only folders in your projects can be used.".to_string())?;
    let real = root.join(cwd).canonicalize().map_err(|_| "That project is not there anymore.".to_string())?;
    let first = real.strip_prefix(&root).ok().and_then(|r| r.components().next()).ok_or("Only folders in your projects can be used.")?;
    Ok(root.join(first))
}

fn remember(who: &str, id: &str, work: &Path, ask: &Value) -> Result<(), String> {
    let Some(cwd) = ask["cwd"].as_str().filter(|c| !c.is_empty() && !c.contains('\0')) else { return Ok(()) };
    if work.join(cwd).symlink_metadata().is_err() {
        return Ok(());
    }
    let root = project_root(work, cwd)?;
    let all = PLACES.get_or_init(Mutex::default);
    let mut g = all.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() > 1_000 {
        g.clear();
    }
    g.insert((who.to_string(), id.to_string()), root);
    Ok(())
}

fn place_of(who: &str, id: &str, work: &Path) -> Option<(String, String)> {
    let root = PLACES.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()).get(&(who.to_string(), id.to_string())).cloned()?;
    let real = project_root(work, &root.to_string_lossy()).ok().filter(|r| *r == root && r.is_dir())?;
    Some((real.file_name()?.to_string_lossy().into_owned(), real.to_string_lossy().into_owned()))
}

fn watch(at: &Live, id: &str, sim: Sim, seconds: u64) -> Answer {
    let key = (who(at), id.to_string());
    let all = WATCHES.get_or_init(Mutex::default);
    if let Some(old) = all.lock().unwrap_or_else(|e| e.into_inner()).remove(&key) {
        old.abort();
    }
    let seconds = seconds.min(WATCH_MOST);
    if seconds == 0 {
        return Ok(json!({"watching": 0}));
    }
    let (hub, me, name) = (at.hub.clone(), at.who.clone(), id.to_string());
    let task = tokio::spawn(async move {
        let until = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < until {
            let began = Instant::now();
            match picture(&sim).await {
                Ok((bytes, mime)) => {
                    keep(&name, bytes, mime);
                    hub.tell(&me, json!({"news": "sims", "sim": name, "at": super::studio::unix(Ok(std::time::SystemTime::now()))}));
                }
                Err(e) => {
                    hub.tell(&me, json!({"news": "sims", "sim": name, "error": e}));
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(500).saturating_sub(began.elapsed())).await;
        }
    });
    all.lock().unwrap_or_else(|e| e.into_inner()).insert(key, task.abort_handle());
    Ok(json!({"watching": seconds}))
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    let work = at.server.config.work.clone();
    if verb == "list" {
        return list(&who(at), &work).await;
    }
    let id = ask["sim"].as_str().unwrap_or_default();
    let sim = parse_id(id)?;
    if matches!(verb, "start" | "watch" | "open") {
        remember(&who(at), id, &work, ask)?;
    }
    match verb {
        "start" => {
            let got = start(&sim).await?;
            if let Some(new) = got["id"].as_str() {
                let _ = remember(&who(at), new, &work, ask);
            }
            Ok(got)
        }
        "stop" => stop(&sim).await,
        "shot" => shot(id, &sim).await,
        "watch" => watch(at, id, sim, ask["seconds"].as_u64().unwrap_or(30)),
        "tap" => tap(&sim, ask).await,
        "swipe" => swipe(&sim, ask).await,
        "rotate" => rotate(&sim, ask["turn"].as_str().unwrap_or_default()).await,
        "type" => typed(&sim, ask["text"].as_str().unwrap_or_default()).await,
        "home" => home(&sim).await,
        "open" => open(&sim, ask["url"].as_str().unwrap_or_default()).await,
        _ => Err(unknown()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_names_and_inputs_are_checked() {
        assert_eq!(parse_id("ios:6F1C-AB12"), Ok(Sim::Ios("6F1C-AB12".into())));
        assert_eq!(parse_id("android:emulator-5554"), Ok(Sim::Android("emulator-5554".into())));
        assert_eq!(parse_id("avd:Pixel_8"), Ok(Sim::Avd("Pixel_8".into())));
        for bad in ["ios:--help", "android:-s", "avd:a b", "ios:zz;rm", "mac:1", "android:", "x"] {
            assert!(parse_id(bad).is_err(), "{bad}");
        }
        assert_eq!(android_text("hi there 100%").unwrap(), "'hi%sthere%s100\\%'");
        assert_eq!(android_text("it's").unwrap(), "'it'\\''s'");
        assert!(android_text("héllo").is_err());
        assert!(android_text("a\nb").is_err());
        assert!(good_url("http://localhost:3000/a?b=1") && !good_url("javascript:alert(1)") && !good_url("http://a b"));
        assert_eq!(ratio(&json!(1.7)), Ok(1.0));
        assert!(ratio(&json!("x")).is_err());
    }

    #[test]
    fn tool_output_reads_right() {
        let simctl = r#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-26-0":[{"udid":"AAA","name":"iPad Air","state":"Shutdown","isAvailable":true},{"udid":"BBB","name":"iPhone 17","state":"Booted","isAvailable":true},{"udid":"CCC","name":"Old","state":"Shutdown","isAvailable":false}],"com.apple.CoreSimulator.SimRuntime.watchOS-12-0":[{"udid":"DDD","name":"Watch","state":"Shutdown","isAvailable":true}]}}"#;
        let l = parse_simctl(simctl);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0], json!({"id": "ios:BBB", "kind": "ios", "name": "iPhone 17", "os": "iOS 26.0", "on": true}));
        assert_eq!(parse_adb("List of devices attached\nemulator-5554 device product:sdk model:Pixel_8 device:x\nR58 unauthorized usb:1\n\n"), vec![("emulator-5554".to_string(), "Pixel 8".to_string())]);
        assert_eq!(android_size("Physical size: 1080x2400\nOverride size: 720x1600\n"), Some((720.0, 1600.0)));
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(1080u32.to_be_bytes());
        png.extend(2400u32.to_be_bytes());
        png.push(8);
        assert_eq!(size_of(&png), Some((1080, 2400)));
        let jpg = [0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0x06, 0xa8, 0x03, 0x12, 3, 0, 0, 0];
        assert_eq!(size_of(&jpg), Some((786, 1704)));
        assert_eq!(size_of(b"nope"), None);
    }

    #[tokio::test]
    async fn on_linux_the_list_says_a_mac_is_needed() {
        let got = list("k:x", Path::new("/nowhere")).await.unwrap();
        if !cfg!(target_os = "macos") {
            assert!(got["note"].as_str().unwrap().starts_with(NO_MAC));
            assert!(got["sims"].as_array().unwrap().iter().all(|s| s["kind"] == "android"));
        }
        assert!(start(&Sim::Avd("x".into())).await.is_err() || cfg!(target_os = "macos"));
        assert!(rotate(&Sim::Ios("AB".into()), "left").await.is_err());
        assert!(swipe(&Sim::Avd("x".into()), &json!({"x": 0.1, "y": 0.1, "x2": 0.9, "y2": 0.9})).await.is_err());
        assert_eq!(swipe(&Sim::Android("e".into()), &json!({"x": 0.1})).await, Err("Say where to tap.".into()));
    }

    #[test]
    fn turns_and_places_are_checked() {
        assert_eq!(turn_of("left"), Ok(1));
        assert_eq!(turn_of("up"), Ok(0));
        assert!(turn_of("sideways").is_err());
        let work = std::env::temp_dir().join(format!("vouy-sims-{}", std::process::id()));
        std::fs::create_dir_all(work.join("umbrella/ios")).unwrap();
        let real = work.canonicalize().unwrap();
        remember("u:1", "ios:AB", &work, &json!({"cwd": work.join("umbrella/ios").to_string_lossy()})).unwrap();
        assert_eq!(place_of("u:1", "ios:AB", &work), Some(("umbrella".into(), real.join("umbrella").to_string_lossy().into_owned())));
        assert_eq!(place_of("u:2", "ios:AB", &work), None);
        assert!(remember("u:1", "ios:AB", &work, &json!({"cwd": "/etc"})).is_err());
        assert!(remember("u:1", "ios:AB", &work, &json!({})).is_ok());
        assert!(remember("u:1", "ios:CD", &work, &json!({"cwd": work.join("gone/ios").to_string_lossy()})).is_ok());
        assert_eq!(place_of("u:1", "ios:CD", &work), None);
        remember("u:1", "ios:CD", &work, &json!({"cwd": "umbrella"})).unwrap();
        assert_eq!(place_of("u:1", "ios:CD", &work).map(|p| p.0), Some("umbrella".into()));
        std::fs::remove_dir_all(&work).unwrap();
        assert_eq!(place_of("u:1", "ios:AB", &work), None);
    }
}
