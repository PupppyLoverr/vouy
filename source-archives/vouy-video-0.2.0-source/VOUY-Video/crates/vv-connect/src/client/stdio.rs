//! An MCP server as a child process, one JSON message per line.

use super::link::{Fault, Hub, Incoming, Link, Other, Responder, Wait, notification, outcome};
use crate::net::shorten;
use crate::redact::redact;
use crate::{ConnectError, Result};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

/// Longest accepted line. Pictures arrive as base64 inside one line.
const MAX_LINE: u64 = 64 << 20;
const STDERR_LINES: usize = 40;
const GRACE: Duration = Duration::from_secs(2);

pub(crate) struct Process {
    hub: Arc<Hub>,
    /// Taken on close, which closes the input of the child.
    writer: Arc<Mutex<Option<Sender<String>>>>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Process {
    pub fn start(command: &str, args: &[String], env: &BTreeMap<String, String>, respond: Responder, tools_changed: Arc<AtomicBool>) -> Result<Process> {
        Self::launch(command, args, env, Hub::new(respond, tools_changed))
    }

    /// For programs that speak JSON-RPC but not MCP.
    pub fn start_other(command: &str, args: &[String], other: Other) -> Result<Process> {
        let mut hub = Hub::new(Arc::new(|_, _| Err((-32601, "Method not found".into()))), Default::default());
        hub.other = Some(other);
        Self::launch(command, args, &BTreeMap::new(), hub)
    }

    fn launch(command: &str, args: &[String], env: &BTreeMap<String, String>, hub: Hub) -> Result<Process> {
        let environment = environment(env);
        let path = environment.get(&OsString::from("PATH")).cloned().unwrap_or_default();
        let program = find(command, &path).ok_or_else(|| ConnectError::Invalid(missing(command)))?;
        let mut build = Command::new(&program);
        build.args(args).env_clear().envs(&environment).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut build, 0);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut build, 0x0800_0000);
        let mut child = build.spawn().map_err(|e| ConnectError::Invalid(format!("Could not start {}: {e}.", program.display())))?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            return Err(ConnectError::Invalid(format!("Could not start {}.", program.display())));
        };

        let (sender, lines) = channel::<String>();
        std::thread::spawn(move || write_lines(stdin, lines));
        let said = Arc::new(Mutex::new(VecDeque::new()));
        let errors = said.clone();
        let (drained, stderr_done) = channel::<()>();
        std::thread::spawn(move || {
            keep_last(stderr, &errors);
            drop(drained);
        });

        let hub = Arc::new(hub);
        let writer = Arc::new(Mutex::new(Some(sender)));
        let (reader_hub, reader_writer) = (hub.clone(), writer.clone());
        std::thread::spawn(move || {
            let reply: Arc<dyn Fn(Value) + Send + Sync> = Arc::new(move |v| {
                if let Some(w) = reader_writer.lock().as_ref() {
                    let _ = w.send(v.to_string());
                }
            });
            read_lines(stdout, |line| {
                // Some servers print a greeting first. Only JSON counts.
                if let Ok(message) = serde_json::from_slice(line) {
                    reader_hub.take(message, &reply);
                }
            });
            // The last words often come after the output closed.
            let _ = stderr_done.recv_timeout(Duration::from_millis(300));
            let words = said.lock().iter().cloned().collect::<Vec<String>>().join(" ");
            reader_hub.end(shorten(&redact(&words), 600));
        });
        Ok(Process { hub, writer, child: Arc::new(Mutex::new(Some(child))) })
    }

    pub fn send(&self, message: &Value) -> std::result::Result<(), Fault> {
        let sent = self.writer.lock().as_ref().is_some_and(|w| w.send(message.to_string()).is_ok());
        if sent { Ok(()) } else { Err(Fault::Exited(self.hub.ended().unwrap_or_default())) }
    }

    /// Sends a request and gives a look at whether its answer is there.
    pub fn begin(&self, id: u64, message: &Value) -> std::result::Result<impl Fn() -> Option<std::result::Result<Value, Fault>> + use<>, Fault> {
        let receiver = self.hub.expect(id);
        self.send(message)?;
        let hub = self.hub.clone();
        Ok(move || match receiver.try_recv() {
            Ok(Incoming::Answer(message)) => Some(outcome(&message, 0)),
            Ok(Incoming::Progress(_)) | Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Fault::Exited(hub.ended().unwrap_or_default()))),
        })
    }

    pub fn hub(&self) -> &Hub {
        &self.hub
    }

    #[cfg(test)]
    pub fn pid(&self) -> Option<u32> {
        self.child.lock().as_ref().map(Child::id)
    }
}

impl Link for Process {
    fn request(&self, id: u64, _method: &str, message: &Value, wait: &Wait) -> std::result::Result<Value, Fault> {
        let receiver = self.hub.expect(id);
        if let Err(e) = self.send(message) {
            self.hub.forget(id);
            return Err(e);
        }
        let result = self.hub.wait(id, &receiver, wait);
        if matches!(result, Err(Fault::Timeout | Fault::Other(ConnectError::Cancelled))) {
            let reason = if matches!(result, Err(Fault::Timeout)) { "Timed out" } else { "Cancelled by the user" };
            let _ = self.send(&notification("notifications/cancelled", json!({"requestId": id, "reason": reason})));
        }
        result
    }

    fn notify(&self, message: &Value) -> std::result::Result<(), Fault> {
        self.send(message)
    }

    fn ended(&self) -> Option<String> {
        self.hub.ended()
    }

    fn close(&self) {
        self.writer.lock().take();
        let child = self.child.lock().take();
        if let Some(child) = child {
            end(child);
        }
        self.hub.end(String::new());
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.writer.lock().take();
        if let Some(child) = self.child.lock().take() {
            // Waiting here could freeze the window.
            std::thread::spawn(move || end(child));
        }
    }
}

fn write_lines(mut stdin: impl Write, lines: Receiver<String>) {
    while let Ok(mut line) = lines.recv() {
        line.push('\n');
        if stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()).is_err() {
            return;
        }
    }
}

/// Calls `take` for every line. A line over the limit is skipped, not kept in memory.
pub(crate) fn read_lines(stdout: impl Read, mut take: impl FnMut(&[u8])) {
    let mut reader = BufReader::with_capacity(64 << 10, stdout);
    let mut line = Vec::new();
    let mut skipping = false;
    loop {
        line.clear();
        match reader.by_ref().take(MAX_LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let whole = line.ends_with(b"\n") || (line.len() as u64) < MAX_LINE;
        if whole && !skipping && !line.trim_ascii().is_empty() {
            take(line.trim_ascii());
        }
        skipping = !whole;
        if line.capacity() > 4 << 20 {
            line = Vec::new();
        }
    }
}

fn keep_last(stderr: impl Read, said: &Mutex<VecDeque<String>>) {
    read_lines(stderr, |line| {
        let mut said = said.lock();
        said.push_back(String::from_utf8_lossy(&line[..line.len().min(500)]).into_owned());
        if said.len() > STDERR_LINES {
            said.pop_front();
        }
    });
}

/// Ends a child whose input is already closed: wait, ask, then force. Its own children go with it.
fn end(mut child: Child) {
    if gone(&mut child, GRACE) {
        signal(&child, false);
        let _ = child.wait();
        return;
    }
    signal(&child, false);
    if !gone(&mut child, GRACE) {
        signal(&child, true);
        let _ = child.kill();
    }
    let _ = child.wait();
}

#[cfg(unix)]
fn gone(child: &mut Child, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    loop {
        // WNOWAIT leaves the ended child in place, so that its group number still belongs to it when the rest of the group is ended.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let flags = libc::WEXITED | libc::WNOWAIT | libc::WNOHANG;
        let answer = unsafe { libc::waitid(libc::P_PID, child.id() as libc::id_t, &mut info, flags) };
        if answer != 0 || unsafe { info.si_pid() } != 0 {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn signal(child: &Child, force: bool) {
    unsafe { libc::kill(-(child.id() as libc::pid_t), if force { libc::SIGKILL } else { libc::SIGTERM }) };
}

#[cfg(windows)]
fn gone(child: &mut Child, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if !matches!(child.try_wait(), Ok(None)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// Windows has no polite signal for programs without a window, so the whole tree is ended at once.
#[cfg(windows)]
fn signal(child: &Child, _force: bool) {
    let mut kill = Command::new("taskkill");
    kill.args(["/T", "/F", "/PID", &child.id().to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    std::os::windows::process::CommandExt::creation_flags(&mut kill, 0x0800_0000);
    let _ = kill.status();
}

/// Settings every program needs. Everything else stays out, since it may hold keys of other programs.
const PASSED_ON: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TERM",
    "LANG",
    "LANGUAGE",
    "TMPDIR",
    "TZ",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "XDG_STATE_HOME",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    "NVM_DIR",
    "VOLTA_HOME",
    "FNM_DIR",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "USERNAME",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROCESSOR_ARCHITECTURE",
    "NUMBER_OF_PROCESSORS",
    "NO_PROXY",
    "no_proxy",
];
const PROXIES: &[&str] = &["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"];

/// The environment for a child: a short list of harmless settings, plus what the user set for this server.
fn environment(own: &BTreeMap<String, String>) -> BTreeMap<OsString, OsString> {
    let mut all = BTreeMap::new();
    for (name, value) in std::env::vars_os() {
        let Some(text) = name.to_str() else { continue };
        let known = PASSED_ON.iter().any(|p| if cfg!(windows) { p.eq_ignore_ascii_case(text) } else { *p == text });
        // A proxy address with a password in it is a secret too.
        let proxy = PROXIES.contains(&text) && !value.to_string_lossy().contains('@');
        if known || proxy || text.starts_with("LC_") {
            all.insert(name, value);
        }
    }
    all.insert("PATH".into(), search_path());
    for (name, value) in own {
        if cfg!(windows) {
            all.retain(|k, _| !k.eq_ignore_ascii_case(name));
        }
        all.insert(name.into(), value.into());
    }
    all
}

/// PATH with the places where Node, Python and Homebrew put programs. An app started from the desktop often gets a very short PATH.
fn search_path() -> OsString {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut more: Vec<PathBuf> = vec![];
    if cfg!(unix) {
        more.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    }
    if let Some(home) = &home {
        more.extend([".local/bin", ".bun/bin", ".deno/bin", ".cargo/bin", ".volta/bin", ".npm-global/bin"].map(|d| home.join(d)));
        // Node installed with nvm sits in a folder per version. The newest one is used.
        let mut versions: Vec<PathBuf> =
            std::fs::read_dir(home.join(".nvm/versions/node")).into_iter().flatten().flatten().map(|e| e.path().join("bin")).collect();
        versions.sort_by_key(|p| version_in(p));
        more.extend(versions.pop());
    }
    for dir in more {
        if dir.is_dir() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

fn version_in(path: &Path) -> Vec<u32> {
    let name = path.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    name.trim_start_matches('v').split('.').filter_map(|n| n.parse().ok()).collect()
}

/// Finds a program the way a shell would, with the endings Windows uses.
pub(crate) fn find(command: &str, path: &OsString) -> Option<PathBuf> {
    let endings: Vec<String> = if cfg!(windows) && Path::new(command).extension().is_none() {
        vec![".exe".into(), ".cmd".into(), ".bat".into(), ".com".into()]
    } else {
        vec![String::new()]
    };
    let usable = |p: PathBuf| endings.iter().map(|e| PathBuf::from(format!("{}{e}", p.display()))).find(|p| runs(p));
    if command.contains('/') || (cfg!(windows) && command.contains('\\')) {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        let full = match (command.strip_prefix("~/"), home) {
            (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
            _ => PathBuf::from(command),
        };
        return usable(full);
    }
    std::env::split_paths(path).filter(|d| d.is_absolute()).find_map(|d| usable(d.join(command)))
}

pub(crate) fn find_program(command: &str) -> Option<PathBuf> {
    find(command, &search_path())
}

fn runs(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.is_file()
}

fn missing(command: &str) -> String {
    let name = Path::new(command).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    match name.as_str() {
        "npx" | "npm" | "node" => format!("{name} was not found. Install Node.js 20 or newer from nodejs.org, then connect again."),
        "uvx" | "uv" => format!("{name} was not found. Install uv from docs.astral.sh/uv, then connect again."),
        "docker" => "docker was not found. Install Docker and start it, then connect again.".into(),
        "python" | "python3" | "pip" | "pipx" => format!("{name} was not found. Install Python 3 from python.org, then connect again."),
        "bunx" | "bun" => format!("{name} was not found. Install Bun from bun.sh, then connect again."),
        _ => format!("The program \"{command}\" was not found. Check the command, or give its full path."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_harmless_settings_go_to_a_child() {
        // Setting a variable in a test with threads is unsafe, so this looks at what the test runner has anyway.
        let env = environment(&[("OWN_KEY".to_owned(), "given".to_owned())].into());
        assert_eq!(env.get(&OsString::from("OWN_KEY")).unwrap(), "given");
        for name in env.keys() {
            let name = name.to_string_lossy();
            let expected = PASSED_ON.contains(&&*name) || PROXIES.contains(&&*name) || name.starts_with("LC_") || name == "PATH" || name == "OWN_KEY";
            assert!(expected, "{name} went to the child");
        }
        assert!(!env.contains_key(&OsString::from("CARGO_MANIFEST_DIR")));
    }

    #[test]
    fn finds_programs() {
        assert!(find_program(if cfg!(windows) { "cmd" } else { "sh" }).is_some());
        assert!(find_program("no-such-program-here").is_none());
        assert!(find_program("/etc/hostname").is_none());
        assert!(missing("npx").contains("Install Node.js"));
    }

    #[test]
    fn long_lines_are_skipped() {
        let mut text = vec![b'x'; MAX_LINE as usize + 10];
        text.extend_from_slice(b"\nshort\r\n\n  \nlast");
        let mut lines = vec![];
        read_lines(&text[..], |l| lines.push(String::from_utf8_lossy(l).into_owned()));
        assert_eq!(lines, ["short", "last"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_child_and_its_children_end() {
        let respond: Responder = Arc::new(|_, _| Err((-32601, String::new())));
        // This one ignores the closed input and the polite signal, and starts a child of its own.
        let script = "trap '' TERM; sleep 60 & echo child $! >&2; while true; do sleep 1; done";
        let process = Process::start("sh", &["-c".into(), script.into()], &BTreeMap::new(), respond, Default::default()).unwrap();
        let pid = process.pid().unwrap() as libc::pid_t;
        std::thread::sleep(Duration::from_millis(100));
        let at = Instant::now();
        process.close();
        assert!(at.elapsed() < GRACE * 2 + Duration::from_secs(1));
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "the program still runs");
        let until = Instant::now() + Duration::from_secs(2);
        while unsafe { libc::kill(-pid, 0) } == 0 {
            assert!(Instant::now() < until, "a child of the program still runs");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
