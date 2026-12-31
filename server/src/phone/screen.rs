use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use base64::Engine as _;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::time::{Duration, Instant, timeout};

use super::{Answer, Live, Place, unknown};

const MOST_WATCH: u64 = 60;
const CLICK_FOR: u64 = 40;
const LONGEST: u32 = 1280;
const PICTURE: u64 = 8 << 20;
const MOST_TEXT: usize = 2_000;
const WAIT: Duration = Duration::from_secs(15);
const EVERY: Duration = Duration::from_millis(1000);
const KNOWN: Duration = Duration::from_secs(5);
const STATE: &str = "screen.json";
pub const NOT_OWNER: &str = "Only the owner can look at this computer's screen.";
pub const OFF: &str = "Using the mouse and keyboard is off on this server. Turn it on in Settings, How Vouy works, Use the mouse and keyboard.";
pub const NO_SCREEN: &str = "This server has no screen to look at.";
pub const ONLY_LOOKING: &str = "Only looking. Ask the person to let you click.";
const NOT_WATCHING: &str = "Show the screen first, then let it click.";
const NO_PICTURE: &str = "Couldn't take a picture of the screen. On a Mac, allow Screen Recording for the program that runs the server.";
const NO_HANDS: &str = "This server can't click or type: it needs xdotool or ydotool.";
const USE: &str = "Use: screen look <file.jpg> | click <x> <y> | double <x> <y> | type <text> | key <name> | scroll <up|down>. x and y go from 0 to 1 across the picture.";

pub struct Env {
    pub path: Vec<PathBuf>,
    pub display: Option<String>,
    pub wayland: Option<String>,
    pub mac: bool,
    pub data: PathBuf,
}

impl Env {
    pub fn here(data: PathBuf) -> Self {
        let var = |n: &str| std::env::var(n).ok().filter(|v| !v.trim().is_empty());
        let mut path: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        path.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin"].map(PathBuf::from));
        Self { path, display: var("DISPLAY"), wayland: var("WAYLAND_DISPLAY"), mac: cfg!(target_os = "macos"), data }
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        self.path.iter().map(|d| d.join(name)).find(|p| p.is_file())
    }

    fn screen(&self) -> bool {
        self.mac || self.display.is_some() || self.wayland.is_some()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
    pub full: (u32, u32),
}

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn private_dir() -> Result<Tmp, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut seed = [0u8; 6];
    let _ = getrandom::fill(&mut seed);
    let name = format!("vouy-screen-{}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed), seed.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let dir = std::env::temp_dir().join(name);
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(&dir).map_err(|_| NO_PICTURE.to_string())?;
    Ok(Tmp(dir))
}

async fn run(env: &Env, program: &Path, args: &[String]) -> Result<Vec<u8>, String> {
    let name = program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut c = Command::new(program);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    c.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    if let Some(d) = &env.display {
        c.env("DISPLAY", d);
    }
    if let Some(w) = &env.wayland {
        c.env("WAYLAND_DISPLAY", w);
    }
    let out = timeout(WAIT, c.output()).await.map_err(|_| format!("{name} took too long."))?.map_err(|_| format!("{name} didn't start."))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let said: String = String::from_utf8_lossy(&out.stderr).lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default().trim().chars().take(200).collect();
    Err(if said.is_empty() { format!("{name} said no.") } else { said })
}

fn arg(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn read_picture(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|_| NO_PICTURE.to_string())?.len();
    if size > PICTURE {
        return Err("The screen picture is too big to send.".into());
    }
    std::fs::read(path).map_err(|_| NO_PICTURE.to_string())
}

fn mime_of(b: &[u8]) -> &'static str {
    if b.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" }
}

pub fn shrink_filter() -> String {
    format!("scale=min({LONGEST}\\,iw):min({LONGEST}\\,ih):force_original_aspect_ratio=decrease")
}

pub async fn picture(env: &Env) -> Result<Shot, String> {
    let tool = env.mac || linux_tools(Path::new("x"), env.wayland.is_some()).iter().any(|(n, _)| env.find(n).is_some());
    if !env.screen() || !tool {
        return Err(NO_SCREEN.into());
    }
    let dir = private_dir()?;
    let raw = if env.mac { mac_raw(env, &dir.0).await? } else { linux_raw(env, &dir.0).await? };
    let first = read_picture(&raw)?;
    let full = super::sims::size_of(&first).ok_or(NO_PICTURE)?;
    let small = dir.0.join("small.jpg");
    let shrunk = if env.mac {
        let big = full.0.max(full.1) > LONGEST;
        match env.find("sips") {
            Some(sips) if big => run(env, &sips, &["-Z".into(), LONGEST.to_string(), "-s".into(), "format".into(), "jpeg".into(), arg(&raw), "--out".into(), arg(&small)]).await.is_ok(),
            _ => false,
        }
    } else {
        match env.find("ffmpeg") {
            Some(ff) => {
                let args = ["-loglevel", "error", "-y", "-i"].map(String::from).into_iter().chain([arg(&raw), "-vf".into(), shrink_filter(), "-frames:v".into(), "1".into(), "-q:v".into(), "5".into(), arg(&small)]);
                run(env, &ff, &args.collect::<Vec<_>>()).await.is_ok()
            }
            None => false,
        }
    };
    let bytes = if shrunk { read_picture(&small).unwrap_or(first) } else { first };
    let (width, height) = super::sims::size_of(&bytes).ok_or(NO_PICTURE)?;
    Ok(Shot { mime: mime_of(&bytes), bytes, width, height, full })
}

async fn mac_raw(env: &Env, dir: &Path) -> Result<PathBuf, String> {
    let raw = dir.join("raw.jpg");
    let tool = env.find("screencapture").ok_or(NO_SCREEN)?;
    run(env, &tool, &["-x".into(), "-C".into(), "-t".into(), "jpg".into(), arg(&raw)]).await.map_err(|_| NO_PICTURE.to_string())?;
    if raw.is_file() { Ok(raw) } else { Err(NO_PICTURE.into()) }
}

pub fn linux_tools(raw: &Path, wayland: bool) -> Vec<(&'static str, Vec<String>)> {
    let p = arg(raw);
    let mut all = vec![];
    if wayland {
        all.push(("grim", vec!["-c".into(), "--".into(), p.clone()]));
    }
    all.push(("spectacle", vec!["-b".into(), "-n".into(), "-f".into(), "-p".into(), "-o".into(), p.clone()]));
    all.push(("gnome-screenshot", vec!["-p".into(), "-f".into(), p.clone()]));
    all.push(("scrot", vec!["-p".into(), "--".into(), p.clone()]));
    all.push(("import", vec!["-window".into(), "root".into(), p]));
    all
}

async fn linux_raw(env: &Env, dir: &Path) -> Result<PathBuf, String> {
    let raw = dir.join("raw.png");
    let mut tried = false;
    for (name, args) in linux_tools(&raw, env.wayland.is_some()) {
        let Some(tool) = env.find(name) else { continue };
        tried = true;
        if run(env, &tool, &args).await.is_ok() && raw.is_file() {
            return Ok(raw);
        }
        let _ = std::fs::remove_file(&raw);
    }
    Err(if tried { NO_PICTURE.into() } else { NO_SCREEN.into() })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Look(PathBuf),
    Click(f64, f64),
    Double(f64, f64),
    Type(String),
    Key(Vec<&'static str>, String),
    Scroll(bool),
}

const KEYS: [&str; 15] = ["enter", "return", "tab", "space", "backspace", "delete", "escape", "up", "down", "left", "right", "home", "end", "pageup", "pagedown"];
const MODS: [&str; 4] = ["ctrl", "alt", "shift", "cmd"];

fn share(raw: &str) -> Result<f64, String> {
    raw.parse::<f64>().ok().filter(|n| n.is_finite() && (0.0..=1.0).contains(n)).ok_or_else(|| "x and y go from 0 to 1 across the picture.".to_string())
}

pub fn key_of(raw: &str) -> Result<(Vec<&'static str>, String), String> {
    let low = raw.to_lowercase();
    let mut parts: Vec<&str> = low.split('+').collect();
    let last = parts.pop().unwrap_or_default();
    let mut mods = vec![];
    for p in parts {
        let m = MODS.iter().find(|m| **m == p).ok_or_else(|| format!("{p} is not a key Vouy knows. Use ctrl, alt, shift or cmd before a letter."))?;
        if !mods.contains(m) {
            mods.push(*m);
        }
    }
    let one = last.chars().count() == 1 && last.chars().all(|c| c.is_ascii_alphanumeric());
    if !one && !KEYS.contains(&last) {
        return Err(format!("Use one letter or number, or one of: {}.", KEYS.join(", ")));
    }
    Ok((mods, last.to_string()))
}

pub fn parse(args: &[&str]) -> Result<Act, String> {
    let at = |i: usize| args.get(i).copied().ok_or_else(|| USE.to_string());
    let act = match args.first().copied() {
        Some("look") => {
            let p = at(1)?;
            let low = p.to_lowercase();
            if p.contains('\0') || !(low.ends_with(".jpg") || low.ends_with(".jpeg")) {
                return Err("Save the picture to a file that ends in .jpg.".into());
            }
            Act::Look(PathBuf::from(p))
        }
        Some(v @ ("click" | "double")) => {
            let (x, y) = (share(at(1)?)?, share(at(2)?)?);
            if v == "click" { Act::Click(x, y) } else { Act::Double(x, y) }
        }
        Some("type") => {
            let t = at(1)?;
            if t.is_empty() || t.chars().count() > MOST_TEXT || t.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
                return Err("Type 1 to 2,000 letters.".into());
            }
            Act::Type(t.to_string())
        }
        Some("key") => {
            let (mods, key) = key_of(at(1)?)?;
            Act::Key(mods, key)
        }
        Some("scroll") => match at(1)? {
            "up" => Act::Scroll(true),
            "down" => Act::Scroll(false),
            _ => return Err("Scroll up or down.".into()),
        },
        _ => return Err(USE.into()),
    };
    let want = match act {
        Act::Click(..) | Act::Double(..) => 3,
        _ => 2,
    };
    if args.len() != want {
        return Err(USE.into());
    }
    Ok(act)
}

fn at(v: f64, size: f64) -> String {
    ((v * size).round().max(0.0) as i64).to_string()
}

fn xdo_key(mods: &[&str], key: &str) -> String {
    let name = match key {
        "enter" | "return" => "Return",
        "tab" => "Tab",
        "space" => "space",
        "backspace" => "BackSpace",
        "delete" => "Delete",
        "escape" => "Escape",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "home" => "Home",
        "end" => "End",
        "pageup" => "Prior",
        "pagedown" => "Next",
        other => other,
    };
    mods.iter().map(|m| if *m == "cmd" { "super" } else { m }).chain([name]).collect::<Vec<_>>().join("+")
}

pub fn xdo(act: &Act, w: f64, h: f64) -> Vec<Vec<String>> {
    let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<String>>();
    match act {
        Act::Click(x, y) => vec![s(&["mousemove", &at(*x, w), &at(*y, h)]), s(&["click", "1"])],
        Act::Double(x, y) => vec![s(&["mousemove", &at(*x, w), &at(*y, h)]), s(&["click", "--repeat", "2", "1"])],
        Act::Type(t) => vec![s(&["type", "--delay", "12", "--", t])],
        Act::Key(mods, key) => vec![s(&["key", "--", &xdo_key(mods, key)])],
        Act::Scroll(up) => vec![s(&["click", "--repeat", "3", if *up { "4" } else { "5" }])],
        Act::Look(_) => vec![],
    }
}

fn evdev(key: &str) -> Option<u32> {
    let rows: [(&str, u32); 3] = [("qwertyuiop", 16), ("asdfghjkl", 30), ("zxcvbnm", 44)];
    for (row, first) in rows {
        if let Some(i) = row.find(key).filter(|_| key.len() == 1) {
            return Some(first + i as u32);
        }
    }
    let fixed = [
        ("1", 2), ("2", 3), ("3", 4), ("4", 5), ("5", 6), ("6", 7), ("7", 8), ("8", 9), ("9", 10), ("0", 11),
        ("enter", 28), ("return", 28), ("tab", 15), ("space", 57), ("backspace", 14), ("delete", 111), ("escape", 1),
        ("up", 103), ("down", 108), ("left", 105), ("right", 106), ("home", 102), ("end", 107), ("pageup", 104), ("pagedown", 109),
        ("ctrl", 29), ("alt", 56), ("shift", 42), ("cmd", 125),
    ];
    fixed.iter().find(|(n, _)| *n == key).map(|(_, c)| *c)
}

pub fn ydo(act: &Act, w: f64, h: f64) -> Vec<Vec<String>> {
    let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<String>>();
    match act {
        Act::Click(x, y) => vec![s(&["mousemove", "--absolute", "-x", &at(*x, w), "-y", &at(*y, h)]), s(&["click", "0xC0"])],
        Act::Double(x, y) => vec![s(&["mousemove", "--absolute", "-x", &at(*x, w), "-y", &at(*y, h)]), s(&["click", "--repeat", "2", "--next-delay", "80", "0xC0"])],
        Act::Type(t) => vec![s(&["type", "--", t])],
        Act::Key(mods, key) => {
            let codes: Vec<u32> = mods.iter().filter_map(|m| evdev(m)).chain(evdev(key)).collect();
            let mut all: Vec<String> = vec!["key".into()];
            all.extend(codes.iter().map(|c| format!("{c}:1")));
            all.extend(codes.iter().rev().map(|c| format!("{c}:0")));
            vec![all]
        }
        Act::Scroll(up) => vec![s(&["mousemove", "--wheel", "-x", "0", "-y", if *up { "3" } else { "-3" }])],
        Act::Look(_) => vec![],
    }
}

const JXA: &str = r"ObjC.import('AppKit');ObjC.import('CoreGraphics');
function run(argv){
var verb=argv[0];
if(verb==='type'){Application('System Events').keystroke(argv[1]);return 'ok';}
if(verb==='keychar'||verb==='keycode'){var mods=argv.slice(2).map(function(m){return m+' down';});var se=Application('System Events');if(verb==='keychar'){se.keystroke(argv[1],{using:mods});}else{se.keyCode(parseInt(argv[1],10),{using:mods});}return 'ok';}
if(verb==='scroll'){var e=$.CGEventCreateScrollWheelEvent2(null,1,1,parseInt(argv[1],10),0,0);$.CGEventPost(0,e);return 'ok';}
var f=$.NSScreen.mainScreen.frame;var p=$.CGPointMake(parseFloat(argv[1])*f.size.width,parseFloat(argv[2])*f.size.height);
$.CGEventPost(0,$.CGEventCreateMouseEvent(null,5,p,0));
var n=verb==='double'?2:1;
for(var i=1;i<=n;i++){var d=$.CGEventCreateMouseEvent(null,1,p,0);$.CGEventSetIntegerValueField(d,1,i);$.CGEventPost(0,d);var u=$.CGEventCreateMouseEvent(null,2,p,0);$.CGEventSetIntegerValueField(u,1,i);$.CGEventPost(0,u);}
return 'ok';}";

fn mac_code(key: &str) -> Option<u32> {
    let all = [
        ("enter", 36), ("return", 36), ("tab", 48), ("space", 49), ("backspace", 51), ("delete", 117), ("escape", 53), ("left", 123), ("right", 124),
        ("down", 125), ("up", 126), ("home", 115), ("end", 119), ("pageup", 116), ("pagedown", 121),
    ];
    all.iter().find(|(n, _)| *n == key).map(|(_, c)| *c)
}

pub fn jxa(act: &Act) -> Vec<String> {
    let mac_mod = |m: &&str| match *m {
        "ctrl" => "control",
        "alt" => "option",
        "cmd" => "command",
        _ => "shift",
    };
    match act {
        Act::Click(x, y) => vec!["click".into(), x.to_string(), y.to_string()],
        Act::Double(x, y) => vec!["double".into(), x.to_string(), y.to_string()],
        Act::Type(t) => vec!["type".into(), t.clone()],
        Act::Key(mods, key) => {
            let mut v = match mac_code(key) {
                Some(c) => vec!["keycode".into(), c.to_string()],
                None => vec!["keychar".into(), key.clone()],
            };
            v.extend(mods.iter().map(|m| mac_mod(m).to_string()));
            v
        }
        Act::Scroll(up) => vec!["scroll".into(), if *up { "3" } else { "-3" }.into()],
        Act::Look(_) => vec![],
    }
}

fn now() -> u64 {
    super::studio::unix(Ok(std::time::SystemTime::now()))
}

pub fn clicking(data: &Path, now: u64) -> Option<(u32, u32)> {
    let raw = std::fs::read_to_string(data.join(STATE)).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let on = v["click"] == true && v["until"].as_u64().is_some_and(|u| u > now);
    on.then(|| (v["width"].as_u64().unwrap_or(0) as u32, v["height"].as_u64().unwrap_or(0) as u32))
}

pub fn write_state(data: &Path, state: Option<Value>, group: Option<u32>) -> Result<(), String> {
    let path = data.join(STATE);
    let Some(state) = state else {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err("Couldn't stop the clicking.".into()),
            _ => Ok(()),
        };
    };
    let tmp = data.join(format!(".{STATE}.{}", std::process::id()));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let done = (|| {
        use std::io::Write;
        let mut f = open.open(&tmp)?;
        f.write_all(state.to_string().as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = if group.is_some() { 0o640 } else { 0o600 };
            f.set_permissions(std::fs::Permissions::from_mode(mode))?;
            if let Some(g) = group {
                std::os::unix::fs::fchown(&f, None, Some(g))?;
            }
        }
        f.sync_all()?;
        std::fs::rename(&tmp, &path)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err("Couldn't let it click.".into());
    }
    Ok(())
}

pub fn forget(data: &Path) {
    let _ = write_state(data, None, None);
}

pub fn may(admin: bool, computer: bool) -> Result<(), String> {
    if !admin {
        return Err(NOT_OWNER.into());
    }
    if !computer {
        return Err(OFF.into());
    }
    Ok(())
}

pub fn exe() -> String {
    std::env::current_exe().map(|p| arg(&p)).unwrap_or_else(|_| "vouy-server".into())
}

pub fn how(exe: &str) -> String {
    let c = format!("{exe} screen");
    format!(
        "The person is watching this computer's screen on their phone and lets you use the mouse and keyboard for now. \
Run these commands as they are, one step at a time. x and y go from 0 to 1 across the picture.\n\
{c} look /tmp/vouy-screen.jpg    saves a picture of the screen; open it to see\n\
{c} click 0.5 0.5\n\
{c} double 0.5 0.5\n\
{c} type 'words to type'\n\
{c} key enter    (or tab, escape, backspace, up, down, left, right, ctrl+c, cmd+v)\n\
{c} scroll down    (or up)\n\
Look again after each step. When the person stops it, the commands say so; then only look."
    )
}

struct Watch {
    stop: tokio::task::AbortHandle,
    until: u64,
    click_until: u64,
}

type Kept = Result<(Shot, u64), String>;

fn watches() -> std::sync::MutexGuard<'static, HashMap<String, Watch>> {
    static ALL: OnceLock<Mutex<HashMap<String, Watch>>> = OnceLock::new();
    ALL.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn kept() -> std::sync::MutexGuard<'static, HashMap<String, Kept>> {
    static ALL: OnceLock<Mutex<HashMap<String, Kept>>> = OnceLock::new();
    ALL.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn clicker() -> std::sync::MutexGuard<'static, Option<String>> {
    static ONE: Mutex<Option<String>> = Mutex::new(None);
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

fn who(at: &Live) -> String {
    match &at.who {
        crate::WsIdentity::GateKey(k) => format!("k:{}", super::studio::stamp(k.as_bytes())),
        crate::WsIdentity::OrgUser(u) => format!("u:{}", u.id),
    }
}

fn group(at: &Live) -> Option<u32> {
    at.server.config.user.filter(|u| *u != 0)
}

fn fingerprint(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

async fn computer_on(at: &Live) -> Result<bool, String> {
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    if let Some((when, on)) = *LAST.lock().unwrap_or_else(|e| e.into_inner())
        && when.elapsed() < KNOWN
    {
        return Ok(on);
    }
    let got = super::helper(at, "prefs.get", &json!({})).await?;
    let on = got["computer"].as_bool().unwrap_or(true);
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), on));
    Ok(on)
}

async fn check(at: &Live) -> Result<(), String> {
    if !at.admin() {
        return Err(NOT_OWNER.into());
    }
    may(true, computer_on(at).await?)
}

fn click_state(until: u64, full: (u32, u32)) -> Value {
    json!({"click": true, "until": until, "width": full.0, "height": full.1})
}

fn last_full(me: &str) -> (u32, u32) {
    kept().get(me).and_then(|k| k.as_ref().ok()).map_or((0, 0), |(s, _)| s.full)
}

fn mine(me: &str) -> bool {
    clicker().as_deref() == Some(me)
}

fn stop_clicking(at: &Live, me: &str) {
    let mut c = clicker();
    if c.as_deref() == Some(me) {
        *c = None;
        forget(&at.server.config.data);
    }
}

fn watch(at: &Live, seconds: u64) -> Answer {
    let me = who(at);
    let seconds = seconds.min(MOST_WATCH);
    let old = watches().remove(&me);
    let still = old.as_ref().is_some_and(|w| w.click_until > now());
    if let Some(old) = old {
        old.stop.abort();
    }
    if !still {
        stop_clicking(at, &me);
    }
    if seconds == 0 {
        stop_clicking(at, &me);
        kept().remove(&me);
        return Ok(json!({"watching": 0, "machine": super::accounts::machine(), "click": false}));
    }
    let (hub, ident, key) = (at.hub.clone(), at.who.clone(), me.clone());
    let env = Env::here(at.server.config.data.clone());
    let task = tokio::spawn(async move {
        let until = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < until {
            let began = Instant::now();
            match picture(&env).await {
                Ok(shot) => {
                    let print = fingerprint(&shot.bytes);
                    let same = kept().get(&key).and_then(|k| k.as_ref().ok()).is_some_and(|(_, p)| *p == print);
                    if !same {
                        kept().insert(key.clone(), Ok((shot, print)));
                        hub.tell(&ident, json!({"news": "screen"}));
                    }
                }
                Err(e) => {
                    kept().insert(key.clone(), Err(e.clone()));
                    hub.tell(&ident, json!({"news": "screen", "error": e}));
                    break;
                }
            }
            tokio::time::sleep(EVERY.saturating_sub(began.elapsed())).await;
        }
    });
    let t = now();
    let click_until = t + seconds.min(CLICK_FOR);
    watches().insert(me.clone(), Watch { stop: task.abort_handle(), until: t + seconds, click_until });
    let click = mine(&me);
    if click {
        write_state(&at.server.config.data, Some(click_state(click_until, last_full(&me))), group(at))?;
    }
    Ok(json!({"watching": seconds, "machine": super::accounts::machine(), "click": click}))
}

fn encode(s: &Shot) -> Value {
    json!({"image": base64::engine::general_purpose::STANDARD.encode(&s.bytes), "mime": s.mime, "width": s.width, "height": s.height})
}

async fn shot(at: &Live) -> Answer {
    let me = who(at);
    let have = kept().get(&me).cloned();
    match have {
        Some(Ok((s, _))) => Ok(encode(&s)),
        Some(Err(e)) => Err(e),
        None => picture(&Env::here(at.server.config.data.clone())).await.map(|s| encode(&s)),
    }
}

fn let_click(at: &Live, click: bool) -> Answer {
    let me = who(at);
    let exe = exe();
    if click {
        let until = watches().get(&me).filter(|w| w.until > now()).map(|w| w.click_until).ok_or(NOT_WATCHING)?;
        write_state(&at.server.config.data, Some(click_state(until, last_full(&me))), group(at))?;
        *clicker() = Some(me);
    } else {
        stop_clicking(at, &me);
    }
    Ok(json!({"click": click, "how": how(&exe), "command": format!("{exe} screen")}))
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    if !matches!(verb, "watch" | "shot" | "let") {
        return Err(unknown());
    }
    let stopping = (verb == "watch" && ask["seconds"].as_u64() == Some(0)) || (verb == "let" && ask["click"] == false);
    if !stopping {
        check(at).await?;
    }
    match verb {
        "watch" => watch(at, ask["seconds"].as_u64().unwrap_or(30)),
        "shot" => shot(at).await,
        _ => match ask["click"].as_bool() {
            Some(c) => let_click(at, c),
            None => Err("Say true or false.".into()),
        },
    }
}

fn data_dir() -> PathBuf {
    if let Some(d) = crate::env("VOUY_DATA") {
        return PathBuf::from(d);
    }
    let parent = std::env::var_os("HOME").map(PathBuf::from).and_then(|h| h.parent().map(Path::to_path_buf));
    parent.filter(|p| p.join(STATE).exists()).unwrap_or_else(|| PathBuf::from("/data"))
}

fn computer_here() -> bool {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if !home.join(".vouy/vouy.db").is_file() {
        return true;
    }
    let place = Place { home, work: PathBuf::new() };
    super::knows::memory::db(&place).ok().and_then(|c| super::knows::memory::pref(&c, "computer_use")).and_then(|v| v.as_bool()).unwrap_or(true)
}

pub fn save_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?.to_string_lossy();
    let mut seed = [0u8; 6];
    let _ = getrandom::fill(&mut seed);
    let tmp = path.with_file_name(format!(".{name}.{}.{}", std::process::id(), seed.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let done = open.open(&tmp).and_then(|mut f| std::io::Write::write_all(&mut f, bytes)).and_then(|_| std::fs::rename(&tmp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

pub async fn act(env: &Env, act: &Act, computer: bool) -> Result<String, String> {
    if !computer {
        return Err(OFF.into());
    }
    if let Act::Look(path) = act {
        let s = picture(env).await?;
        save_private(path, &s.bytes).map_err(|_| format!("Couldn't save the picture to {}.", path.display()))?;
        return Ok(format!("Saved a {} by {} picture of the screen to {}. Open it to see the screen.", s.width, s.height, path.display()));
    }
    let size = clicking(&env.data, now()).ok_or(ONLY_LOOKING)?;
    if env.mac {
        let osa = env.find("osascript").ok_or(NO_HANDS)?;
        let mut args: Vec<String> = ["-l", "JavaScript", "-e", JXA, "--"].map(String::from).to_vec();
        args.extend(jxa(act));
        run(env, &osa, &args).await.map_err(|e| format!("{e} On a Mac, allow Accessibility for the program that runs the server."))?;
        return Ok("Done.".into());
    }
    let (tool, steps) = if let Some(x) = env.find("xdotool") {
        let raw = run(env, &x, &["getdisplaygeometry".into()]).await.unwrap_or_default();
        let mut w = String::from_utf8_lossy(&raw).split_whitespace().filter_map(|n| n.parse::<f64>().ok()).collect::<Vec<_>>().into_iter();
        let (w, h) = match (w.next(), w.next()) {
            (Some(a), Some(b)) => (a, b),
            _ => (size.0 as f64, size.1 as f64),
        };
        (x, xdo(act, w, h))
    } else if let Some(y) = env.find("ydotool") {
        if matches!(act, Act::Click(..) | Act::Double(..)) && size.0 == 0 {
            return Err("Show the screen on the phone again, so Vouy knows its size.".into());
        }
        (y, ydo(act, size.0 as f64, size.1 as f64))
    } else {
        return Err(NO_HANDS.into());
    };
    for s in steps {
        run(env, &tool, &s).await?;
    }
    Ok("Done.".into())
}

pub async fn cli(args: &[&str]) -> Result<(), String> {
    let a = parse(args)?;
    let said = act(&Env::here(data_dir()), &a, computer_here()).await?;
    println!("{said}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vouy-screen-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn env(data: &Path, path: Vec<PathBuf>, display: Option<String>) -> Env {
        Env { path, display, wayland: None, mac: false, data: data.to_path_buf() }
    }

    #[test]
    fn only_the_owner_with_the_switch_on_may_look() {
        assert_eq!(may(false, true), Err(NOT_OWNER.into()));
        assert_eq!(may(false, false), Err(NOT_OWNER.into()));
        assert_eq!(may(true, false), Err(OFF.into()));
        assert!(OFF.contains("How Vouy works") && OFF.contains("Use the mouse and keyboard"));
        assert_eq!(may(true, true), Ok(()));
    }

    #[test]
    fn helper_words_are_checked() {
        assert_eq!(parse(&["click", "0.5", "0.25"]), Ok(Act::Click(0.5, 0.25)));
        assert_eq!(parse(&["double", "1", "0"]), Ok(Act::Double(1.0, 0.0)));
        assert_eq!(parse(&["type", "it's -rf; done"]), Ok(Act::Type("it's -rf; done".into())));
        assert_eq!(parse(&["key", "Ctrl+Shift+T"]), Ok(Act::Key(vec!["ctrl", "shift"], "t".into())));
        assert_eq!(parse(&["key", "enter"]), Ok(Act::Key(vec![], "enter".into())));
        assert_eq!(parse(&["scroll", "down"]), Ok(Act::Scroll(false)));
        assert_eq!(parse(&["look", "/tmp/a.JPG"]), Ok(Act::Look("/tmp/a.JPG".into())));
        for bad in [
            &["click", "1.5", "0"][..],
            &["click", "-0.1", "0"],
            &["click", "NaN", "0"],
            &["click", "inf", "0"],
            &["click", "0.5"],
            &["click", "0.5", "0.5", "0.5"],
            &["type"],
            &["type", ""],
            &["type", "a", "b"],
            &["type", "a\u{1b}[2J"],
            &["key", "f13"],
            &["key", "hyper+a"],
            &["key", "ctrl+"],
            &["scroll", "left"],
            &["look", "/home/me/.bashrc"],
            &["look"],
            &["open", "x"],
            &[],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert!(parse(&["type", &"a".repeat(2001)]).is_err());
        assert!(parse(&["type", &"a".repeat(2000)]).is_ok());
    }

    #[test]
    fn steps_for_each_tool() {
        assert_eq!(xdo(&Act::Click(0.5, 0.25), 1024.0, 768.0), vec![vec!["mousemove", "512", "192"], vec!["click", "1"]]);
        assert_eq!(xdo(&Act::Type("-x y".into()), 1.0, 1.0), vec![vec!["type", "--delay", "12", "--", "-x y"]]);
        assert_eq!(xdo(&Act::Key(vec!["cmd"], "v".into()), 1.0, 1.0), vec![vec!["key", "--", "super+v"]]);
        assert_eq!(xdo(&Act::Key(vec![], "pagedown".into()), 1.0, 1.0), vec![vec!["key", "--", "Next"]]);
        assert_eq!(xdo(&Act::Scroll(true), 1.0, 1.0), vec![vec!["click", "--repeat", "3", "4"]]);
        assert_eq!(ydo(&Act::Key(vec!["ctrl"], "c".into()), 1.0, 1.0), vec![vec!["key", "29:1", "46:1", "46:0", "29:0"]]);
        assert_eq!(ydo(&Act::Double(1.0, 1.0), 800.0, 600.0)[0], vec!["mousemove", "--absolute", "-x", "800", "-y", "600"]);
        assert_eq!(jxa(&Act::Key(vec!["cmd", "shift"], "enter".into())), vec!["keycode", "36", "command", "shift"]);
        assert_eq!(jxa(&Act::Key(vec!["ctrl"], "a".into())), vec!["keychar", "a", "control"]);
        assert_eq!(jxa(&Act::Type("say \"hi\"".into())), vec!["type", "say \"hi\""]);
        assert!(!JXA.contains("argv[3]") && JXA.contains("argv[1]"));
        assert!(linux_tools(Path::new("/tmp/x.png"), false).iter().all(|(n, _)| *n != "grim"));
        assert_eq!(shrink_filter(), "scale=min(1280\\,iw):min(1280\\,ih):force_original_aspect_ratio=decrease");
    }

    #[test]
    fn clicking_ends_and_the_file_is_private() {
        let d = tmp("state");
        assert_eq!(clicking(&d, 100), None);
        write_state(&d, Some(click_state(140, (1920, 1080))), None).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.join(STATE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(clicking(&d, 100), Some((1920, 1080)));
        assert_eq!(clicking(&d, 139), Some((1920, 1080)));
        assert_eq!(clicking(&d, 140), None);
        std::fs::write(d.join(STATE), r#"{"click":false,"until":999}"#).unwrap();
        assert_eq!(clicking(&d, 100), None);
        std::fs::write(d.join(STATE), "nonsense").unwrap();
        assert_eq!(clicking(&d, 100), None);
        write_state(&d, Some(click_state(140, (1, 1))), None).unwrap();
        forget(&d);
        assert!(!d.join(STATE).exists());
        forget(&d);
        assert!(std::fs::read_dir(&d).unwrap().next().is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_saved_picture_is_private_and_follows_no_link() {
        let d = tmp("save");
        let open = d.join("open.jpg");
        std::fs::write(&open, b"old").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o666)).unwrap();
            save_private(&open, b"new").unwrap();
            assert_eq!(std::fs::metadata(&open).unwrap().permissions().mode() & 0o777, 0o600);
            let other = d.join("other.txt");
            std::fs::write(&other, b"keep").unwrap();
            let link = d.join("link.jpg");
            std::os::unix::fs::symlink(&other, &link).unwrap();
            save_private(&link, b"new").unwrap();
            assert_eq!(std::fs::read(&other).unwrap(), b"keep");
            assert!(!std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        }
        assert_eq!(std::fs::read(&open).unwrap(), b"new");
        assert!(save_private(&d.join("none/a.jpg"), b"x").is_err());
        assert!(std::fs::read_dir(&d).unwrap().flatten().all(|f| !f.file_name().to_string_lossy().starts_with('.')));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn how_names_the_whole_command() {
        let h = how("/opt/vouy/vouy-server");
        for v in ["look", "click", "double", "type", "key", "scroll"] {
            assert!(h.contains(&format!("/opt/vouy/vouy-server screen {v} ")), "{v}");
        }
        assert!(!h.contains('\u{2014}') && !h.contains('!'));
    }

    #[tokio::test]
    async fn without_a_screen_or_a_switch_it_says_so() {
        let d = tmp("none");
        let e = env(&d, vec![d.clone()], None);
        assert_eq!(picture(&e).await, Err(NO_SCREEN.into()));
        let e = env(&d, vec![d.clone()], Some(":99".into()));
        assert_eq!(picture(&e).await, Err(NO_SCREEN.into()));
        assert_eq!(act(&e, &Act::Click(0.1, 0.1), true).await, Err(ONLY_LOOKING.into()));
        assert_eq!(act(&e, &Act::Type("x".into()), true).await, Err(ONLY_LOOKING.into()));
        assert_eq!(act(&e, &Act::Look(d.join("a.jpg")), false).await, Err(OFF.into()));
        write_state(&d, Some(click_state(now() + 30, (0, 0))), None).unwrap();
        assert_eq!(act(&e, &Act::Click(0.1, 0.1), true).await, Err(NO_HANDS.into()));
        write_state(&d, Some(click_state(now() - 1, (0, 0))), None).unwrap();
        assert_eq!(act(&e, &Act::Scroll(true), true).await, Err(ONLY_LOOKING.into()));
        std::fs::remove_dir_all(&d).unwrap();
    }

    struct Kill(std::process::Child);

    impl Drop for Kill {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[tokio::test]
    async fn a_real_screen_is_seen_and_clicked() {
        let xvfb = Path::new("/usr/bin/Xvfb");
        if !xvfb.is_file() {
            eprintln!("a_real_screen_is_seen_and_clicked needs Xvfb at /usr/bin/Xvfb, which is missing, so it did not run");
            return;
        }
        let d = tmp("live");
        let n = 300 + std::process::id() % 600;
        let _x = Kill(std::process::Command::new(xvfb).args([format!(":{n}"), "-screen".into(), "0".into(), "2000x1000x24".into(), "-nolisten".into(), "tcp".into()]).stderr(Stdio::null()).spawn().unwrap());
        for _ in 0..100 {
            if Path::new(&format!("/tmp/.X11-unix/X{n}")).exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let fake = d.join("bin");
        std::fs::create_dir_all(&fake).unwrap();
        let log = d.join("xdotool.log");
        std::fs::write(fake.join("xdotool"), format!("#!/bin/sh\nfor a in \"$@\"; do printf '[%s]' \"$a\" >> '{}'; done\necho >> '{}'\n[ \"$1\" = getdisplaygeometry ] && echo '2000 1000'\nexit 0\n", log.display(), log.display())).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(fake.join("xdotool"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let e = env(&d, vec![fake.clone(), "/usr/bin".into(), "/bin".into()], Some(format!(":{n}")));
        let s = picture(&e).await.unwrap();
        assert_eq!(s.full, (2000, 1000));
        if e.find("ffmpeg").is_some() {
            assert_eq!((s.mime, s.width, s.height), ("image/jpeg", 1280, 640));
        } else {
            eprintln!("ffmpeg is missing, so the picture was not made smaller");
        }
        assert!(s.bytes.len() < PICTURE as usize);
        assert!(!std::fs::read_dir(std::env::temp_dir()).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with(&format!("vouy-screen-{}-", std::process::id()))));
        let said = act(&e, &Act::Look(d.join("seen.jpg")), true).await.unwrap();
        assert!(said.contains("seen.jpg"));
        assert_eq!(super::super::sims::size_of(&std::fs::read(d.join("seen.jpg")).unwrap()), Some((s.width, s.height)));
        assert_eq!(act(&e, &Act::Click(0.5, 0.25), true).await, Err(ONLY_LOOKING.into()));
        assert!(!log.exists());
        write_state(&d, Some(click_state(now() + 40, s.full)), None).unwrap();
        act(&e, &Act::Click(0.5, 0.25), true).await.unwrap();
        act(&e, &Act::Type("hello; rm -rf ~ $(id)".into()), true).await.unwrap();
        act(&e, &Act::Key(vec!["ctrl"], "s".into()), true).await.unwrap();
        let seen = std::fs::read_to_string(&log).unwrap();
        assert_eq!(seen, "[getdisplaygeometry]\n[mousemove][1000][250]\n[click][1]\n[getdisplaygeometry]\n[type][--delay][12][--][hello; rm -rf ~ $(id)]\n[getdisplaygeometry]\n[key][--][ctrl+s]\n");
        forget(&d);
        assert_eq!(act(&e, &Act::Double(0.1, 0.1), true).await, Err(ONLY_LOOKING.into()));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
