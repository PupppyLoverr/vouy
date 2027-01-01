use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vouy_mobile::app::{App, Cmd, Did, Event, Room, Route};
use vouy_mobile::core::{Connection, TaskState};
use vouy_mobile::ui::{Drag, Kind, Phase, act};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct Phone {
    keys: Mutex<HashMap<String, String>>,
}

impl vouy_mobile::app::Host for Phone {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.5
    }

    fn key_get(&self, name: String) -> Option<String> {
        self.keys.lock().ok()?.get(&name).cloned()
    }

    fn key_set(&self, name: String, value: String) -> bool {
        self.keys.lock().map(|mut k| k.insert(name, value)).is_ok()
    }

    fn key_remove(&self, name: String) {
        if let Ok(mut k) = self.keys.lock() {
            k.remove(&name);
        }
    }
}

struct Net {
    up: Arc<AtomicBool>,
    open: Arc<Mutex<Vec<TcpStream>>>,
    port: u16,
}

impl Net {
    fn new(to: u16) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port for the network");
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let up = Arc::new(AtomicBool::new(true));
        let open = Arc::new(Mutex::new(Vec::new()));
        let (u, o) = (up.clone(), open.clone());
        std::thread::spawn(move || {
            for phone in listener.incoming().flatten() {
                if !u.load(Ordering::SeqCst) {
                    let _ = phone.shutdown(Shutdown::Both);
                    continue;
                }
                let Ok(server) = TcpStream::connect(("127.0.0.1", to)) else {
                    let _ = phone.shutdown(Shutdown::Both);
                    continue;
                };
                if let Ok(mut all) = o.lock() {
                    all.extend(phone.try_clone().ok());
                    all.extend(server.try_clone().ok());
                }
                pump(phone.try_clone(), server.try_clone());
                pump(server.try_clone(), phone.try_clone());
            }
        });
        Self { up, open, port }
    }

    fn down(&self) {
        self.up.store(false, Ordering::SeqCst);
        if let Ok(mut all) = self.open.lock() {
            for s in all.drain(..) {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
    }

    fn back(&self) {
        self.up.store(true, Ordering::SeqCst);
    }
}

fn pump(from: std::io::Result<TcpStream>, to: std::io::Result<TcpStream>) {
    let (Ok(mut from), Ok(mut to)) = (from, to) else { return };
    std::thread::spawn(move || {
        let mut buf = [0u8; 16384];
        loop {
            match from.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if to.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = to.shutdown(Shutdown::Both);
    });
}

struct Rig {
    top: PathBuf,
    work: PathBuf,
    name: String,
    server_bin: PathBuf,
    engine: PathBuf,
    port: u16,
    model_port: u16,
    server: Option<Child>,
    model: Option<Child>,
    net: Net,
    relay: u16,
    pushes: Arc<Mutex<Vec<String>>>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.net.down();
        for child in [self.server.take(), self.model.take()].into_iter().flatten() {
            stop(child);
        }
        if std::env::var_os("JOURNEY_KEEP").is_none() {
            let _ = fs::remove_dir_all(&self.top);
        }
    }
}

fn catch_pushes() -> (u16, Arc<Mutex<Vec<String>>>) {
    let door = TcpListener::bind("127.0.0.1:0").expect("a port for the relay");
    let port = door.local_addr().map(|a| a.port()).unwrap_or(0);
    let all = Arc::new(Mutex::new(Vec::new()));
    let kept = all.clone();
    std::thread::spawn(move || {
        for mut s in door.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            let (mut got, mut buf) = (Vec::new(), [0u8; 8192]);
            loop {
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let want = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|n| n.trim().parse::<usize>().ok())).unwrap_or(0);
                    if body.len() >= want {
                        if let Ok(mut k) = kept.lock() {
                            k.push(body.to_string());
                        }
                        break;
                    }
                }
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got.extend_from_slice(&buf[..n]),
                }
            }
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        }
    });
    (port, all)
}

fn stop(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(0)
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|all| std::env::split_paths(&all).map(|d| d.join(name)).find(|p| p.is_file()))
}

fn found() -> Option<(PathBuf, PathBuf, PathBuf)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let server_dir = here.join("../../server");
    let server = std::env::var_os("VOUY_SERVER").map(PathBuf::from).unwrap_or_else(|| server_dir.join("target/debug/vouy-server"));
    let engine = std::env::var_os("VOUY_ENGINE").map(PathBuf::from).or_else(|| on_path("vouy"))?;
    let model = server_dir.join("smoke_model.py");
    (server.is_file() && engine.is_file() && model.is_file() && on_path("python3").is_some() && on_path("git").is_some()).then_some((server, engine, model))
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=Noor", "-c", "user.email=noor@example.com", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "git {args:?}");
}

fn git_out(dir: &Path, args: &[&str]) -> String {
    Command::new("git").args(args).current_dir(dir).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
}

fn put(path: PathBuf, body: impl AsRef<[u8]>) {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).expect("a folder");
    }
    fs::write(path, body).expect("a file");
}

fn prepare(work: &Path) {
    let a = work.join("aurora");
    put(a.join("README.md"), "# Aurora\n\nA small app.\n");
    put(a.join("src/ui/card.rs"), "pub fn card() -> u32 {\n    1\n}\n");
    put(a.join("src/main.rs"), "fn main() {\n    println!(\"hi\");\n}\n");
    put(a.join("notes.txt"), "Buy milk\n");
    git(&a, &["init", "-q"]);
    git(&a, &["config", "user.name", "Noor"]);
    git(&a, &["config", "user.email", "noor@example.com"]);
    git(&a, &["add", "-A"]);
    git(&a, &["commit", "-q", "-m", "First version"]);
    let site = work.join("site");
    put(site.join("index.html"), "<!doctype html><title>Site</title><h1>Hello</h1>\n");
    git(&site, &["init", "-q"]);
    git(&site, &["add", "-A"]);
    git(&site, &["commit", "-q", "-m", "Site"]);
}

impl Rig {
    fn named(name: &str, mode: &str) -> Option<Self> {
        let Some((server_bin, engine, model)) = found() else {
            eprintln!("skipped: the journeys need server/target/debug/vouy-server (or VOUY_SERVER), the engine (VOUY_ENGINE or vouy on PATH), python3 and git");
            return None;
        };
        let top = std::env::temp_dir().join(format!("vouy-journey-{}-{}", std::process::id(), free_port()));
        let _ = fs::remove_dir_all(&top);
        let work = top.join("work");
        put(top.join("data/home/.vouy/settings.json"), format!("{{\"permission_mode\": \"{mode}\"}}\n"));
        fs::create_dir_all(&work).expect("a work folder");
        prepare(&work);
        let model_port = free_port();
        let log = fs::File::create(top.join("model.err")).expect("a model log");
        let model = Command::new("python3")
            .arg(&model)
            .arg(model_port.to_string())
            .arg(top.join("model.log"))
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("the fake model starts");
        let port = free_port();
        let net = Net::new(port);
        let (relay, pushes) = catch_pushes();
        let mut rig = Rig { top, work, name: name.into(), server_bin, engine, port, model_port, server: None, model: Some(model), net, relay, pushes };
        rig.start();
        Some(rig)
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.server_bin);
        cmd.current_dir(&self.top)
            .env("VOUY_DATA", self.top.join("data"))
            .env("VOUY_WORK", &self.work)
            .env("VOUY_LISTEN", format!("127.0.0.1:{}", self.port))
            .env("VOUY_HOST", "127.0.0.1")
            .env("VOUY_NO_WIZARD", "1")
            .env("VOUY_NAME", &self.name)
            .env("VOUY_ENGINE", &self.engine)
            .env("VOUY_PROVIDER_URL", format!("http://127.0.0.1:{}/v1", self.model_port))
            .env("VOUY_PROVIDER_KEY", "test")
            .env("VOUY_MODEL", "fake-1");
        if Command::new("id").arg("-u").output().is_ok_and(|o| o.stdout.starts_with(b"0\n")) {
            cmd.env("VOUY_USER", "0");
        }
        cmd
    }

    fn new_link(&self) -> String {
        let out = self.command().arg("link").output().map(|o| format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))).unwrap_or_default();
        let at = out.find("vouy://").unwrap_or_else(|| panic!("no link from the server: {out}"));
        out[at..].split_whitespace().next().unwrap_or_default().replacen(&format!(":{}", self.port), &format!(":{}", self.net.port), 1)
    }

    fn start(&mut self) {
        let log_path = self.top.join("server.log");
        let log = fs::OpenOptions::new().create(true).append(true).open(&log_path).expect("a server log");
        let err = log.try_clone().expect("a server log");
        let mut cmd = Command::new(&self.server_bin);
        cmd.current_dir(&self.top)
            .env("VOUY_DATA", self.top.join("data"))
            .env("VOUY_WORK", &self.work)
            .env("VOUY_LISTEN", format!("127.0.0.1:{}", self.port))
            .env("VOUY_HOST", "127.0.0.1")
            .env("VOUY_NO_WIZARD", "1")
            .env("VOUY_NAME", &self.name)
            .env("VOUY_ENGINE", &self.engine)
            .env("VOUY_PROVIDER_URL", format!("http://127.0.0.1:{}/v1", self.model_port))
            .env("VOUY_PROVIDER_KEY", "test")
            .env("VOUY_MODEL", "fake-1")
            .env("VOUY_TELEGRAM_API", format!("http://127.0.0.1:{}", free_port()))
            .env("VOUY_PUSH_RELAY", format!("http://127.0.0.1:{}", self.relay))
            .stdout(log)
            .stderr(err);
        if Command::new("id").arg("-u").output().is_ok_and(|o| o.stdout.starts_with(b"0\n")) {
            cmd.env("VOUY_USER", "0");
        }
        self.server = Some(cmd.spawn().expect("the server starts"));
    }

    fn first_link(&self) -> String {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            let log = fs::read_to_string(self.top.join("server.log")).unwrap_or_default();
            if let Some(at) = log.find("vouy://") {
                let link = log[at..].split_whitespace().next().unwrap_or_default().to_string();
                return link.replacen(&format!(":{}", self.port), &format!(":{}", self.net.port), 1);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the server printed no link:\n{}", fs::read_to_string(self.top.join("server.log")).unwrap_or_default());
    }

    fn kill_server(&mut self) {
        if let Some(child) = self.server.take() {
            stop(child);
        }
    }

    fn aurora(&self) -> PathBuf {
        self.work.join("aurora")
    }

    fn home(&self) -> PathBuf {
        self.top.join("data/home")
    }

    fn model_log(&self) -> String {
        fs::read_to_string(self.top.join("model.log")).unwrap_or_default()
    }
}

struct Person {
    app: App,
    faults: Vec<String>,
    toasts: Vec<String>,
    sorry: Vec<String>,
    said: Vec<String>,
    announced: Vec<String>,
    shared: Vec<String>,
    cmds: Vec<Cmd>,
    step: String,
}

fn room() -> Room {
    Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() }
}

fn open_app(dir: &Path, phone: &Arc<Phone>, device: &str) -> App {
    let at = dir.display().to_string();
    let host: Arc<dyn vouy_mobile::app::Host> = phone.clone();
    let mut app = App::new(host, &at, &format!("{at}/cache"), device).expect("the app opens");
    app.event(Event::Start { room: room(), dark: true, still: true, tablet: false, zone: 0, screen: None });
    app
}

impl Person {
    fn new(dir: &Path, phone: &Arc<Phone>) -> Self {
        Self::named(dir, phone, "Test phone")
    }

    fn named(dir: &Path, phone: &Arc<Phone>, device: &str) -> Self {
        let app = open_app(dir, phone, device);
        let mut p = Self { app, faults: Vec::new(), toasts: Vec::new(), sorry: Vec::new(), said: Vec::new(), announced: Vec::new(), shared: Vec::new(), cmds: Vec::new(), step: String::new() };
        p.settle(300);
        p
    }

    fn take(&mut self, cmds: Vec<Cmd>) {
        for c in cmds {
            match &c {
                Cmd::Toast { text, bad: true } => self.sorry.push(text.clone()),
                Cmd::Toast { text, bad: false } => self.toasts.push(text.clone()),
                Cmd::Speak { text, .. } => self.said.push(text.clone()),
                Cmd::Announce { text } => self.announced.push(text.clone()),
                Cmd::Share { path: Some(path), .. } => self.shared.push(path.clone()),
                _ => {}
            }
            self.cmds.push(c);
        }
    }

    fn settle(&mut self, ms: u64) {
        let cmds = self.app.settle(Duration::from_millis(ms));
        self.take(cmds);
        let cmds = self.app.event(Event::Woke);
        self.take(cmds);
    }

    fn send(&mut self, e: Event) {
        let cmds = self.app.event(e);
        self.take(cmds);
    }

    fn words(&self) -> String {
        let typed: Vec<String> = self.app.top_canvas().into_iter().flat_map(|c| c.list()).filter_map(|i| if let Kind::Input { text, .. } = &i.kind { Some(text.clone()) } else { None }).collect();
        format!("{}{}", self.app.top_canvas().map(|c| c.words()).unwrap_or_default(), typed.join("\n"))
    }

    fn labels(&self) -> Vec<String> {
        self.app
            .top_canvas()
            .into_iter()
            .flat_map(|c| c.list())
            .filter(|i| i.acts & (act::TAP | act::HOLD) != 0 || matches!(i.kind, Kind::Toggle { .. } | Kind::Input { .. }))
            .map(|i| match &i.kind {
                Kind::Input { hint, .. } if i.label.is_empty() => format!("[{hint}]"),
                _ => i.label.clone(),
            })
            .filter(|l| !l.is_empty())
            .collect()
    }

    fn print(&self) -> String {
        format!("on {:?}\n  words: {}\n  buttons: {:?}", self.app.top_route(), self.words().replace('\n', " | "), self.labels())
    }

    fn fault(&mut self, what: impl Into<String>) {
        let what = what.into();
        let at = self.print();
        self.faults.push(format!("[{}] {what}\n  {at}", self.step));
    }

    fn check(&mut self, ok: bool, what: &str) -> bool {
        if !ok {
            self.fault(what);
        }
        for r in self.app.refused() {
            if !r.ends_with("Not connected to your server.") {
                self.fault(format!("{what}: refused {r}"));
            }
        }
        for f in self.app.faults() {
            self.fault(format!("{what}: can't read {f}"));
        }
        for s in std::mem::take(&mut self.sorry) {
            self.fault(format!("{what}: said sorry: {s}"));
        }
        ok
    }

    fn show(&self, tag: &str) {
        if std::env::var_os("JOURNEY_SHOW").is_some() {
            eprintln!("--- {tag}: {}", self.print());
        }
    }

    fn step(&mut self, name: &str) {
        self.step = name.into();
        eprintln!("  {name}");
    }

    fn print_mark(&self) -> u64 {
        let mut h = DefaultHasher::new();
        format!("{:?}", self.app.top_route()).hash(&mut h);
        self.app.depth().hash(&mut h);
        for i in self.app.top_canvas().into_iter().flat_map(|c| c.list()) {
            format!("{:?}{:?}{}{}{}", i.kind, i.look, i.label, i.value, i.on).hash(&mut h);
        }
        h.finish()
    }

    fn until(&mut self, most: Duration, mut done: impl FnMut(&mut Self) -> bool) -> bool {
        let end = Instant::now() + most;
        loop {
            self.settle(100);
            if done(self) {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn read(&mut self) {
        self.until(Duration::from_millis(800), |_| false);
    }

    fn see(&mut self, words: &str, secs: u64) -> bool {
        let ok = self.until(Duration::from_secs(secs), |p| p.words().contains(words));
        self.check(ok, &format!("expected to see {words:?}"))
    }

    fn gone(&mut self, words: &str, secs: u64) -> bool {
        let ok = self.until(Duration::from_secs(secs), |p| !p.words().contains(words));
        self.check(ok, &format!("expected {words:?} to go away"))
    }

    fn find(&self, words: &str) -> Option<(u32, u64, bool)> {
        let surface = self.app.at_top()?;
        let c = self.app.top_canvas()?;
        let id = c.find(words)?;
        let item = c.list().into_iter().find(|i| i.id == id)?;
        Some((surface, id, item.acts & act::TAP != 0))
    }

    fn tap(&mut self, words: &str) -> bool {
        let Some((surface, item, taps)) = self.find(words) else {
            return self.check(false, &format!("nothing to press called {words:?}"));
        };
        let before = self.print_mark();
        let started = Instant::now();
        self.send(Event::Did { surface, item, what: if taps { Did::Tap } else { Did::Toggle { on: true } } });
        let alive = self.until(Duration::from_secs(1), |p| p.print_mark() != before || p.cmds.iter().any(|c| matches!(c, Cmd::Toast { .. } | Cmd::Haptic { .. })));
        self.cmds.clear();
        if !alive {
            self.fault(format!("no sign of life within a second of pressing {words:?}"));
        }
        let _ = started;
        self.settle(150);
        self.check(true, &format!("pressing {words:?}"))
    }

    fn tap_refused(&mut self, words: &str, why: &str) -> bool {
        let Some((surface, item, _)) = self.find(words) else {
            return self.check(false, &format!("nothing to press called {words:?}"));
        };
        self.check(true, &format!("before pressing {words:?}"));
        self.send(Event::Did { surface, item, what: Did::Tap });
        let said = self.until(Duration::from_secs(5), |p| p.sorry.iter().any(|s| s.contains(why)));
        self.sorry.retain(|s| !s.contains(why));
        self.cmds.clear();
        self.check(said, &format!("pressing {words:?} says {why:?}"))
    }

    fn hold(&mut self, words: &str) -> bool {
        let Some((surface, item, _)) = self.find(words) else {
            return self.check(false, &format!("nothing to hold called {words:?}"));
        };
        self.send(Event::Did { surface, item, what: Did::Hold });
        self.settle(200);
        self.check(true, &format!("holding {words:?}"))
    }

    fn slide(&mut self, words: &str, to: f32) -> bool {
        let found = self.app.at_top().zip(self.app.top_canvas()).and_then(|(surface, c)| c.list().into_iter().find(|i| i.label == words).map(|i| (surface, i.id)));
        let Some((surface, item)) = found else {
            return self.check(false, &format!("no slider called {words:?}"));
        };
        let before = self.print_mark();
        for phase in [Phase::Start, Phase::End] {
            let drag = Drag { phase, x: 14. + to * 272., y: 14., dx: 0., dy: 0., w: 300., h: 28., zoom: 1., turn: 0. };
            self.send(Event::Did { surface, item, what: Did::Drag { drag } });
        }
        let alive = self.until(Duration::from_secs(1), |p| p.print_mark() != before);
        self.check(alive, &format!("sliding {words:?} changes something"))
    }

    fn tap_if(&mut self, words: &str) -> bool {
        self.find(words).is_some() && self.tap(words)
    }

    fn field(&self, hint: &str) -> Option<(u32, u64)> {
        let surface = self.app.at_top()?;
        let c = self.app.top_canvas()?;
        c.list().iter().find(|i| matches!(&i.kind, Kind::Input { hint: h, .. } if h.contains(hint)) || (matches!(i.kind, Kind::Input { .. }) && i.label.contains(hint))).map(|i| (surface, i.id))
    }

    fn typ(&mut self, hint: &str, words: &str) -> bool {
        let mut found = self.field(hint);
        if found.is_none() && self.find(hint).is_some() {
            self.tap(hint);
            found = self.field(hint);
        }
        if let Some((surface, item)) = found {
            self.send(Event::Did { surface, item, what: Did::Focus { on: true } });
            self.send(Event::Did { surface, item, what: Did::Text { text: words.into() } });
            self.settle(100);
        }
        self.check(found.is_some(), &format!("no field {hint:?} to type in"))
    }

    fn submit(&mut self, hint: &str) -> bool {
        let found = self.field(hint);
        if let Some((surface, item)) = found {
            self.send(Event::Did { surface, item, what: Did::Submit });
            self.settle(150);
        }
        self.check(found.is_some(), &format!("no field {hint:?} to submit"))
    }

    fn swipe_away(&mut self) {
        if matches!(self.app.top_route(), Some(Route::Home | Route::Tasks | Route::Crew | Route::More | Route::Welcome)) {
            return self.fault("there is nothing to swipe away");
        }
        if let Some(surface) = self.app.at_top() {
            self.send(Event::Gone { surface });
            self.settle(150);
        }
    }

    fn home(&mut self) {
        for _ in 0..8 {
            if matches!(self.app.top_route(), Some(Route::Home | Route::Tasks | Route::Crew | Route::More)) {
                break;
            }
            self.swipe_away();
        }
        if self.app.top_route() != Some(Route::Home) {
            self.tap("Home");
        }
        self.check(self.app.top_route() == Some(Route::Home), "back on Home");
    }

    fn toggle(&self, label: &str) -> Option<bool> {
        self.app.top_canvas()?.list().iter().find_map(|i| match i.kind {
            Kind::Toggle { on, .. } if i.label.contains(label) => Some(on),
            _ => None,
        })
    }

    fn flip(&mut self, label: &str) -> bool {
        let found = self.app.at_top().and_then(|surface| {
            let all = self.app.top_canvas()?.list();
            let by: HashMap<u64, u64> = all.iter().map(|i| (i.id, i.parent)).collect();
            let up = |mut id: u64| {
                let mut out = vec![id];
                while let Some(p) = by.get(&id).copied().filter(|p| *p != id && out.len() < 12) {
                    out.push(p);
                    id = p;
                }
                out
            };
            if let Some((id, on)) = all.iter().find_map(|i| match i.kind {
                Kind::Toggle { on, .. } if !i.label.is_empty() && i.label.contains(label) => Some((i.id, on)),
                _ => None,
            }) {
                return Some((surface, id, on));
            }
            let words = all.iter().find(|i| matches!(&i.kind, Kind::Text { runs, .. } if runs.iter().map(|r| r.text.as_str()).collect::<String>().contains(label)))?;
            let near = up(words.id);
            all.iter()
                .filter_map(|i| match i.kind {
                    Kind::Toggle { on, .. } => up(i.id).iter().position(|a| near.contains(a)).map(|d| (d, i.id, on)),
                    _ => None,
                })
                .min()
                .map(|(_, id, on)| (surface, id, on))
        });
        if let Some((surface, item, on)) = found {
            self.send(Event::Did { surface, item, what: Did::Toggle { on: !on } });
            self.settle(200);
        }
        self.check(found.is_some(), &format!("no switch for {label:?}"))
    }

    fn online(&mut self, secs: u64) -> bool {
        let ok = self.until(Duration::from_secs(secs), |p| p.app.servers().iter().any(|s| s.line == Connection::Online));
        self.check(ok, "the server is online")
    }

    fn pair(&mut self, link: &str) {
        self.step("pair");
        self.send(Event::Url { url: link.into() });
        self.see("Continue", 5);
        self.check(self.app.servers().is_empty(), "nothing is paired before a yes");
        self.tap("Continue");
        self.see("Agree and connect", 15);
        self.tap("Agree and connect");
        let home = self.until(Duration::from_secs(10), |p| p.app.top_route() == Some(Route::Home));
        self.check(home, "home opens after pairing");
        self.online(10);
    }

    fn done(self, name: &str) -> App {
        assert!(self.faults.is_empty(), "{name}: {} faults:\n{}", self.faults.len(), self.faults.join("\n\n"));
        self.app
    }
}

fn begin(name: &str) -> Option<(std::sync::MutexGuard<'static, ()>, Rig, Arc<Phone>, PathBuf)> {
    begin_in(name, "auto")
}

fn begin_in(name: &str, mode: &str) -> Option<(std::sync::MutexGuard<'static, ()>, Rig, Arc<Phone>, PathBuf)> {
    let lock = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let rig = Rig::named("Office Mac mini", mode)?;
    eprintln!("journey: {name}");
    let dir = rig.top.join("phone");
    Some((lock, rig, Arc::new(Phone::default()), dir))
}

fn paired(rig: &Rig, phone: &Arc<Phone>, dir: &Path) -> Person {
    let mut p = Person::new(dir, phone);
    let link = rig.first_link();
    p.pair(&link);
    p
}

#[test]
fn j01_first_open_pair_and_land_on_home() {
    let Some((_l, rig, phone, dir)) = begin("first open") else { return };
    let mut p = Person::new(&dir, &phone);
    p.step("welcome");
    p.check(p.app.top_route() == Some(Route::Welcome), "a fresh app starts on the welcome screen");
    let link = rig.first_link();
    p.send(Event::Url { url: link });
    p.step("read who it is");
    p.see("Continue", 5);
    p.see("127.0.0.1", 2);
    p.tap("Continue");
    p.see("Agree and connect", 15);
    p.see("Office Mac mini", 2);
    p.tap("Agree and connect");
    let home = p.until(Duration::from_secs(10), |p| p.app.top_route() == Some(Route::Home));
    p.check(home, "home opens after pairing");
    p.online(10);
    p.check(!p.app.demo(), "no demo data");
    p.see("Tell Vouy", 5);
    p.done("first open");
}

#[test]
fn j02_a_task_from_start_to_commit() {
    let Some((_l, rig, phone, dir)) = begin_in("a task from start to commit", "ask") else { return };
    let mut p = paired(&rig, &phone, &dir);
    let aurora = rig.aurora();
    p.step("write in a chosen folder with a chosen model");
    p.tap("Tell Vouy");
    p.tap("Project");
    p.see("site", 5);
    p.tap("aurora");
    p.see("aurora", 2);
    p.tap("Model");
    p.see("Fake 1", 5);
    p.flip("Fast mode");
    p.swipe_away();
    let fast = p.app.draft("new").picks.iter().any(|(k, v)| k == "fast" && v == "true");
    p.check(fast, "fast mode is picked");
    p.typ("Tell Vouy", &write_file("one.txt", "one"));
    p.tap("Send");
    p.step("watch it work and get asked");
    let opened = p.until(Duration::from_secs(5), |p| matches!(p.app.top_route(), Some(Route::Task(_))));
    p.check(opened, "sending opens the task");
    p.see("Edit this file?", 20);
    p.see("one.txt", 1);
    p.read();
    p.tap("Allow");
    p.step("see the answer and the changed file");
    p.see("wrote one.txt", 20);
    p.see("1 file changed", 5);
    let id = match p.app.top_route() {
        Some(Route::Task(id)) => id,
        _ => String::new(),
    };
    let options = p.app.task(&id).map(|t| t.view(0).options).unwrap_or_default();
    let fast = options.iter().find(|o| o.id.contains("fast")).map(|o| o.current.clone());
    p.check(fast.as_deref().is_none_or(|v| v == "true" || v == "on"), &format!("the task runs in fast mode, not {fast:?}"));
    p.check(fs::read_to_string(aurora.join("one.txt")).is_ok_and(|t| t.contains("one")), "the file is written on the server");
    p.typ("Tell Vouy more", &write_file("two.txt", "two"));
    p.tap("Send");
    p.see("Edit this file?", 20);
    p.read();
    p.tap("Allow");
    p.see("wrote two.txt", 20);
    p.step("see its steps");
    p.tap("Edited two.txt");
    p.see("two", 2);
    p.tap("Edited two.txt");
    p.step("open the change and comment on a line");
    p.tap("1 file changed, review");
    p.see("2 files", 10);
    p.tap("two.txt");
    p.hold("Line 1, two");
    let writing = p.until(Duration::from_secs(2), |p| p.app.top_route() == Some(Route::Write));
    p.check(writing, "holding a line starts a message about it");
    p.see("two.txt, line 1:", 2);
    p.typ("Tell Vouy", "two.txt, line 1: say three here");
    p.tap("Send");
    let sent = p.until(Duration::from_secs(10), |p| matches!(p.app.top_route(), Some(Route::Task(_))));
    p.check(sent, "the comment goes to Vouy");
    p.see("say three here", 5);
    p.until(Duration::from_secs(10), |p| p.app.tasks().iter().all(|t| !t.title.is_empty()));
    p.swipe_away();
    p.step("undo one file");
    p.check(p.app.top_route() == Some(Route::Changes(aurora.display().to_string())), "back on the changes");
    p.tap("Undo");
    p.see("2 files changed in this task", 10);
    p.tap("Go back");
    p.see("Later turns are undone too", 3);
    p.tap("Go back");
    if p.words().contains("Replace them") {
        p.tap("Replace them");
    }
    let undone = p.until(Duration::from_secs(10), |_| !aurora.join("two.txt").exists());
    p.check(undone, "undo puts two.txt back");
    p.check(aurora.join("one.txt").exists(), "undo leaves one.txt alone");
    p.swipe_away();
    p.step("commit");
    p.gone("two.txt", 10);
    p.tap("Commit");
    p.gone("Writing a message", 15);
    p.tap("Edit the message");
    p.typ("Title", "Add one");
    p.tap("Commit");
    let committed = p.until(Duration::from_secs(15), |_| git_out(&aurora, &["log", "--oneline", "-3"]).contains("Add one"));
    p.check(committed, "commit makes a git commit");
    let files = git_out(&aurora, &["show", "--name-only", "--format=", "HEAD"]);
    p.check(files.trim() == "one.txt", &format!("the commit holds only one.txt, not {files:?}"));
    p.see("Nothing changed", 10);
    p.done("a task from start to commit");
}

fn write_file(path: &str, body: &str) -> String {
    format!("TOOL:write_file:{{\"path\": \"{path}\", \"content\": \"{body}\"}}:END")
}

fn task_id(p: &Person) -> String {
    match p.app.top_route() {
        Some(Route::Task(id)) => id,
        _ => String::new(),
    }
}

fn start_task(p: &mut Person, words: &str) -> String {
    p.home();
    p.tap("Tell Vouy");
    if p.words().contains("Project") {
        p.tap("Project");
        p.tap("aurora");
    }
    p.typ("Tell Vouy", words);
    p.tap("Send");
    let opened = p.until(Duration::from_secs(10), |p| matches!(p.app.top_route(), Some(Route::Task(_))));
    p.check(opened, "sending opens the task");
    task_id(p)
}

fn state(p: &Person, id: &str) -> Option<TaskState> {
    p.app.task(id).map(|t| t.view(0).state)
}

#[test]
fn j03_a_second_message_while_it_works_then_stop_and_send_again() {
    let Some((_l, rig, phone, dir)) = begin("second message, stop, send again") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("start a long task");
    let id = start_task(&mut p, "HOLD on, take your time");
    let working = p.until(Duration::from_secs(10), |p| state(p, &id) == Some(TaskState::Working));
    p.check(working, "the task works");
    p.step("a second message while it works");
    p.typ("Tell Vouy more", "And add a test too");
    p.tap("Send");
    p.see("And add a test too", 3);
    p.step("stop it");
    p.tap("Stop");
    let stopped = p.until(Duration::from_secs(15), |p| state(p, &id) != Some(TaskState::Working));
    p.check(stopped, "stop ends the turn");
    let seen = rig.model_log().contains("And add a test too");
    let kept = seen || p.until(Duration::from_secs(5), |p| p.words().contains("Not sent"));
    p.check(kept, "a message sent while it worked is either read by Vouy or shown as not sent after the stop");
    if p.words().contains("Not sent") {
        eprintln!("    the dropped message shows as not sent");
        p.tap("Try again");
        p.see("done: hello", 30);
    }
    p.step("send again");
    p.typ("Tell Vouy more", "Now just say hello");
    p.tap("Send");
    let replied = p.until(Duration::from_secs(30), |p| p.words().contains("done: hello") && state(p, &id) == Some(TaskState::Idle));
    p.check(replied, "the new message gets an answer");
    p.done("second message, stop, send again");
}

fn ask_words(q: &str, a: &str, b: &str) -> String {
    format!("TOOL:ask_user_question:{{\"questions\": [{{\"question\": \"{q}\", \"options\": [{{\"label\": \"{a}\"}}, {{\"label\": \"{b}\"}}]}}]}}:END")
}

#[test]
fn j04_answer_from_needs_and_from_two_phones_at_once() {
    let Some((_l, rig, phone, dir)) = begin("answer from Needs, two phones at once") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("a task asks");
    let id = start_task(&mut p, &ask_words("Keep the yearly toggle?", "Keep it", "Drop it"));
    p.see("Keep the yearly toggle?", 20);
    p.home();
    p.step("answer from the Needs list");
    p.see("1 task is waiting for you", 10);
    p.tap("1 task is waiting for you");
    p.see("Keep the yearly toggle?", 5);
    p.read();
    p.tap("Drop it");
    let answered = p.until(Duration::from_secs(15), |p| row_state(p, &id).is_some_and(|s| s != TaskState::Waiting) && !p.words().contains("Keep the yearly toggle?"));
    p.check(answered, "the answer from the list reaches the task");
    let said = p.until(Duration::from_secs(15), |_| rig.model_log().contains("Drop it"));
    p.check(said, "Vouy hears the answer");
    p.step("a second phone");
    let phone2 = Arc::new(Phone::default());
    let mut q = Person::named(&rig.top.join("phone2"), &phone2, "Noor's iPad");
    q.pair(&rig.new_link());
    p.step("both phones open the same question");
    let id2 = start_task(&mut p, &ask_words("Ship it today?", "Yes", "Not yet"));
    p.see("Ship it today?", 20);
    let times = p.announced.iter().filter(|a| *a == "Vouy asks: Ship it today?").count();
    p.check(times == 1, &format!("the question is announced once, it was {:?}", p.announced));
    q.see("1 task is waiting for you", 15);
    q.tap("1 task is waiting for you");
    q.see("Ship it today?", 10);
    p.read();
    q.read();
    p.step("both answer at once");
    let (pa, qa) = (p.find("Send"), q.find("Not yet"));
    if let (Some((ps, pi, _)), Some((qs, qi, _))) = (pa, qa) {
        p.send(Event::Did { surface: ps, item: pi, what: Did::Tap });
        q.send(Event::Did { surface: qs, item: qi, what: Did::Tap });
    } else {
        p.fault("both phones show the answers");
    }
    p.until(Duration::from_secs(3), |_| false);
    q.until(Duration::from_secs(3), |_| false);
    let log = rig.model_log();
    let (yes, not) = (log.contains("\\\"answer\\\":\\\"Yes\\\""), log.contains("\\\"answer\\\":\\\"Not yet\\\""));
    p.check(yes != not, &format!("exactly one answer wins (yes {yes}, not yet {not})"));
    let told: Vec<String> = p.toasts.iter().chain(q.toasts.iter()).cloned().collect();
    let why = if yes { "Test phone answered first" } else { "Noor's iPad answered first" };
    p.check(told.iter().any(|t| t == why), &format!("the other phone learns why, it was told {told:?}"));
    p.check(row_state(&p, &id2) != Some(TaskState::Waiting), "the task goes on");
    q.done("second phone");
    p.done("needs");
}

fn row_state(p: &Person, id: &str) -> Option<TaskState> {
    let session = p.app.task(id).and_then(|t| t.session_id()).unwrap_or_else(|| id.rsplit('/').next().unwrap_or_default().to_string());
    p.app.tasks().iter().find(|r| r.id.ends_with(&format!("/{session}"))).map(|r| r.state)
}

fn asked_model(rig: &Rig, words: &str) -> usize {
    rig.model_log().lines().filter(|l| serde_json::from_str::<serde_json::Value>(l).is_ok_and(|v| v["last"]["role"] == "user" && v["last"]["content"].to_string().contains(words))).count()
}

fn offline(p: &Person) -> bool {
    p.app.servers().iter().all(|s| s.line != Connection::Online)
}

#[test]
fn j05_the_network_goes_away_in_the_middle_of_an_answer() {
    let Some((_l, rig, phone, dir)) = begin("the network goes away") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("a slow answer");
    let id = start_task(&mut p, "SLOW one, please");
    let working = p.until(Duration::from_secs(10), |p| state(p, &id) == Some(TaskState::Working));
    p.check(working, "the task works");
    let first = asked_model(&rig, "SLOW one");
    p.step("the network goes away");
    rig.net.down();
    let away = p.until(Duration::from_secs(20), |p| offline(p));
    p.check(away, "the phone sees the network go");
    p.step("write while offline");
    p.typ("Tell Vouy more", "Written while away");
    p.tap("Send");
    p.see("Written while away", 2);
    p.until(Duration::from_secs(6), |_| false);
    p.step("the network comes back");
    rig.net.back();
    p.online(30);
    let answered = p.until(Duration::from_secs(30), |p| p.words().matches("done: hello").count() >= 2 && state(p, &id) == Some(TaskState::Idle));
    p.check(answered, "both answers are there");
    p.check(asked_model(&rig, "SLOW one") == first, "the first message is not sent twice");
    let n = asked_model(&rig, "Written while away");
    p.check(n == 1, &format!("the message written offline goes once, not {n} times"));
    p.check(p.words().matches("Written while away").count() == 1, "it shows once");
    p.check(!p.words().contains("Not sent"), "nothing is left unsent");
    p.done("the network goes away");
}

#[test]
fn j06_the_server_restarts_in_the_middle() {
    let Some((_l, mut rig, phone, dir)) = begin("the server restarts") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("a long answer");
    let id = start_task(&mut p, "HOLD this one");
    let working = p.until(Duration::from_secs(10), |p| state(p, &id) == Some(TaskState::Working));
    p.check(working, "the task works");
    p.step("the server goes down");
    rig.kill_server();
    let away = p.until(Duration::from_secs(20), |p| offline(p));
    p.check(away, "the phone sees the server go");
    p.typ("Tell Vouy more", "Half a thought");
    p.step("the server comes back");
    rig.start();
    p.online(30);
    let settled = p.until(Duration::from_secs(20), |p| state(p, &id).is_some_and(|s| s != TaskState::Working));
    p.check(settled, "the cut turn does not spin forever");
    p.see("HOLD this one", 5);
    p.see("Half a thought", 2);
    p.step("send again");
    p.typ("Tell Vouy more", "Say hello now");
    p.tap("Send");
    let replied = p.until(Duration::from_secs(30), |p| p.words().contains("done: hello") && state(p, &id) == Some(TaskState::Idle));
    p.check(replied, "the task works again after the restart");
    p.home();
    p.tap("Tasks");
    let listed = p.until(Duration::from_secs(10), |p| p.labels().iter().filter(|l| l.ends_with(", aurora")).count() == 1);
    p.check(listed, "the task is listed once after the restart");
    p.done("the server restarts");
}

#[test]
fn j07_the_crew() {
    let Some((_l, rig, phone, dir)) = begin("the crew") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("talk to one teammate");
    p.tap("Crew");
    p.show("crew");
    p.see("Scout", 10);
    p.tap("Scout");
    p.show("scout");
    p.typ("Message Scout", "Hi Scout, any news?");
    p.tap("Send");
    p.see("Hi Scout, any news?", 10);
    p.see("done:", 30);
    p.show("scout answered");
    p.swipe_away();
    p.step("talk to the whole crew");
    p.tap("Everyone");
    p.typ("Message everyone", "Standup in five");
    p.tap("Send");
    p.see("Standup in five", 10);
    p.until(Duration::from_secs(8), |_| false);
    p.show("everyone");
    p.step("a message without a connection comes back");
    let box_of = format!("{}/everyone", p.app.servers()[0].id);
    rig.net.down();
    let away = p.until(Duration::from_secs(20), |p| offline(p));
    p.check(away, "the phone sees the network go");
    p.typ("Message everyone", "Lunch is at one");
    p.tap_refused("Send", "Not connected");
    let back = p.until(Duration::from_secs(5), |p| p.app.draft(&box_of).text == "Lunch is at one");
    p.check(back, "the words are in the box again");
    rig.net.back();
    p.online(30);
    p.tap("Send");
    p.see("Lunch is at one", 10);
    let sent = p.until(Duration::from_secs(5), |p| p.app.draft(&box_of).text.is_empty());
    p.check(sent, "and go out when the line is back");
    p.swipe_away();
    p.step("make a new teammate");
    p.tap("New teammate");
    p.typ("Name", "Pixel");
    p.typ("Job", "Draws icons");
    p.step("give it a look");
    p.tap("Pink");
    p.tap("Beret");
    p.tap("Add to the crew");
    let made = p.until(Duration::from_secs(10), |p| p.app.top_route() == Some(Route::Chat("pixel".into())));
    p.check(made, "the new teammate opens");
    let saved = fs::read_dir(rig.home().join(".vouy")).ok().into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().contains("crew"));
    p.check(saved, "the teammate is kept on the server");
    p.step("let it work");
    p.tap("About Pixel");
    p.show("about");
    p.tap("Give a task");
    p.typ("What should the crew do?", "HOLD, then draw a new app icon");
    p.tap("Add Maker");
    p.tap("Project, Choose");
    p.tap("aurora");
    p.tap("Start");
    let opened = p.until(Duration::from_secs(10), |p| matches!(p.app.top_route(), Some(Route::Team(_))));
    p.check(opened, "the crew task opens");
    p.see("draw a new app icon", 5);
    let busy = p.until(Duration::from_secs(10), |p| p.words().contains("Pixel") && !p.words().contains("Done."));
    p.check(busy, "the crew is at work");
    p.step("stop the crew");
    p.tap("Stop");
    p.see("You stopped it.", 10);
    let calm = p.until(Duration::from_secs(5), |p| !p.labels().iter().any(|l| l.contains("Needs you")));
    p.check(calm, "nobody says it needs you after you stopped the crew");
    p.until(Duration::from_secs(3), |_| false);
    p.check(p.words().contains("You stopped it."), "the crew stays stopped");
    p.done("the crew");
}

#[test]
fn j08_a_tide_on_weekdays() {
    let Some((_l, rig, phone, dir)) = begin("a tide on weekdays") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("make a tide");
    p.tap("More");
    p.tap("Tides");
    p.tap("New Tide");
    p.typ("Check the open pull requests", "Say how many files are in the project");
    p.tap("Repeat, Every day");
    p.show("repeat");
    p.tap("Weekdays");
    p.show("weekdays");
    p.tap("Project, Home folder");
    p.tap("aurora");
    p.show("project");
    p.tap("Create Tide");
    p.show("created");
    p.see("Say how many files", 10);
    p.step("run it now");
    p.tap("Say how many files");
    p.tap("Run now");
    p.see("Last runs", 20);
    p.step("read its result");
    let done = p.until(Duration::from_secs(30), |p| p.labels().iter().any(|l| l.contains("Today at") && l.ends_with("Done")));
    p.check(done, "the run finishes");
    p.tap("Today at");
    p.show("result");
    p.see("done:", 10);
    p.swipe_away();
    p.step("switch it off");
    p.flip("on its schedule");
    p.show("off");
    let off = p.until(Duration::from_secs(5), |p| p.toggle("on its schedule") == Some(false));
    p.check(off, "the switch is off");
    p.swipe_away();
    p.tap("Tides");
    p.see("Say how many files", 10);
    let kept = p.until(Duration::from_secs(5), |p| p.toggle("on its schedule") == Some(false));
    p.check(kept, "the tide stays off after opening Tides again");
    let file = fs::read_to_string(rig.home().join(".vouy/monitors/tides.json")).unwrap_or_default();
    let saved: serde_json::Value = serde_json::from_str(&file).unwrap_or_default();
    p.check(saved["monitors"][0]["paused"] == true, &format!("the server keeps it off: {saved}"));
    p.check(saved["monitors"][0]["every"] == "weekdays 09:00", "it runs on weekdays");
    p.done("a tide on weekdays");
}

#[test]
fn j09_studio() {
    let Some((_l, rig, phone, dir)) = begin("studio") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("a sheet with a formula");
    p.tap("More");
    p.tap("Studio");
    p.hold("Search");
    p.tap("Sheet");
    let opened = p.until(Duration::from_secs(5), |p| matches!(p.app.top_route(), Some(Route::Sheet(_))));
    p.check(opened, "a new sheet opens");
    let sheet = match p.app.top_route() {
        Some(Route::Sheet(path)) => PathBuf::from(path),
        _ => PathBuf::new(),
    };
    for (cell, words) in [("A1", "5"), ("A2", "7"), ("A3", "=SUM(A1:A2)")] {
        if cell != "A1" {
            p.tap(cell);
        }
        p.tap(&format!(" {cell}  Empty "));
        p.typ("Text, a number or", words);
        p.submit("Text, a number or");
    }
    p.show("sheet filled");
    let summed = p.until(Duration::from_secs(5), |p| p.words().contains("12"));
    p.check(summed, "the formula adds up");
    let file = fs::read_to_string(&sheet).unwrap_or_default();
    p.check(file.contains("=SUM(A1:A2)"), &format!("the sheet is saved with its formula: {file:?}"));
    p.step("change it");
    p.tap("A1");
    p.tap(" A1  5 ");
    p.typ("Text, a number or", "8");
    p.submit("Text, a number or");
    p.see("15", 5);
    p.step("export it");
    p.tap("More");
    p.show("sheet more");
    p.tap("Export as CSV");
    let shared = p.until(Duration::from_secs(5), |p| !p.shared.is_empty());
    p.check(shared, "export hands a file to the share sheet");
    let csv = p.shared.first().map(|f| fs::read_to_string(f).unwrap_or_default()).unwrap_or_default();
    p.check(csv.starts_with("8\n7\n=SUM(A1:A2)"), &format!("the exported file holds the sheet: {csv:?}"));
    p.swipe_away();
    p.step("a page");
    p.hold("Search");
    p.tap("Document");
    let opened = p.until(Duration::from_secs(5), |p| matches!(p.app.top_route(), Some(Route::Doc(_))));
    p.check(opened, "a new page opens");
    let doc = match p.app.top_route() {
        Some(Route::Doc(path)) => PathBuf::from(path),
        _ => PathBuf::new(),
    };
    p.tap("Write more");
    p.typ("Write here", "Open all night");
    p.submit("Write here");
    p.see("Open all night", 5);
    let kept = p.until(Duration::from_secs(5), |_| fs::read_to_string(&doc).is_ok_and(|t| t.contains("Open all night")));
    p.check(kept, "the page is saved");
    p.step("change the page");
    p.tap("Open all night");
    p.show("doc edit");
    p.typ("Write here", "Open until two");
    p.submit("Write here");
    let changed = p.until(Duration::from_secs(5), |_| fs::read_to_string(&doc).is_ok_and(|t| t.contains("Open until two") && !t.contains("all night")));
    p.check(changed, "the change is saved");
    p.swipe_away();
    p.step("a board");
    p.hold("Search");
    p.tap("Whiteboard");
    let opened = p.until(Duration::from_secs(5), |p| matches!(p.app.top_route(), Some(Route::Board(_))));
    p.check(opened, "a new board opens");
    let board = match p.app.top_route() {
        Some(Route::Board(path)) => PathBuf::from(path),
        _ => PathBuf::new(),
    };
    p.tap("Note");
    p.typ("Write a note", "Ship on Friday");
    p.tap("Done");
    let noted = p.until(Duration::from_secs(5), |_| fs::read_to_string(&board).is_ok_and(|t| t.contains("Ship on Friday")));
    p.check(noted, "the note is saved on the board");
    p.step("change the board and undo");
    p.tap("Ship on Friday");
    let before = fs::read_to_string(&board).unwrap_or_default();
    p.tap("Colour");
    let coloured = p.until(Duration::from_secs(5), |_| fs::read_to_string(&board).is_ok_and(|t| t != before));
    p.check(coloured, "the new colour is saved");
    p.tap("Undo");
    let undone = p.until(Duration::from_secs(5), |_| fs::read_to_string(&board).is_ok_and(|t| t == before));
    p.check(undone, "undo puts the colour back");
    p.swipe_away();
    p.step("a design");
    p.hold("Search");
    p.tap("Design");
    let opened = p.until(Duration::from_secs(5), |p| matches!(p.app.top_route(), Some(Route::Design(_))));
    p.check(opened, "a new design opens");
    let design = match p.app.top_route() {
        Some(Route::Design(path)) => PathBuf::from(path),
        _ => PathBuf::new(),
    };
    p.tap("Type");
    p.typ("Words", "Night Market");
    p.tap("Save");
    let worded = p.until(Duration::from_secs(5), |_| fs::read_to_string(&design).is_ok_and(|t| t.contains("Night Market")));
    p.check(worded, "the new words are saved in the design");
    p.see("Night Market", 5);
    p.tap("Night Market");
    p.tap("Colours");
    p.tap("Blue");
    let painted = p.until(Duration::from_secs(5), |_| fs::read_to_string(&design).is_ok_and(|t| t.to_lowercase().contains("#2255ff")));
    p.check(painted, "the new colour is saved in the design");
    p.swipe_away();
    p.step("all four show in Studio");
    for word in ["Sheet", "Notes", "Sketch", "Night Market"] {
        let shown = p.until(Duration::from_secs(5), |p| p.words().contains(word));
        p.check(shown, &format!("{word} shows in Studio"));
    }
    p.done("studio");
}
#[test]
fn j10_save_over_a_change() {
    let Some((_l, rig, phone, dir)) = begin("save over a change") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("open a file");
    p.tap("More");
    p.tap("Projects");
    p.show("projects");
    p.tap("aurora");
    p.tap("Files");
    p.show("files");
    p.tap("notes.txt");
    p.show("file");
    p.tap("Edit");
    p.step("someone else changes it");
    p.typ("Text of notes.txt", "Buy milk\nBuy bread\n");
    let notes = rig.aurora().join("notes.txt");
    fs::write(&notes, "Buy milk\nCall Sam\n").unwrap();
    p.step("save it");
    p.tap("Save");
    p.see("This file changed", 5);
    p.check(fs::read_to_string(&notes).unwrap_or_default() == "Buy milk\nCall Sam\n", "nothing is lost before you choose");
    p.tap("Cancel");
    p.check(p.words().contains("Buy bread"), "your edit is still there");
    p.tap("Save");
    p.see("This file changed", 5);
    p.tap("Save mine");
    let saved = p.until(Duration::from_secs(5), |_| fs::read_to_string(&notes).is_ok_and(|t| t == "Buy milk\nBuy bread\n"));
    p.check(saved, "your version is saved after you chose it");
    p.check(p.toasts.iter().any(|t| t == "Saved"), "it says saved");
    p.check(p.labels().iter().any(|l| l == "Edit"), "the editor closes after saving");
    let shown = p.until(Duration::from_secs(3), |p| p.words().contains("Buy bread") && !p.words().contains("Call Sam"));
    p.check(shown, "the file shows what was saved, not the version it replaced");
    p.done("save over a change");
}

#[test]
fn j11_search_and_keep_tasks_tidy() {
    let Some((_l, rig, phone, dir)) = begin("search and tidy") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("two tasks");
    let one = start_task(&mut p, "Look at the lighthouse picture");
    p.see("done: hello", 15);
    let _two = start_task(&mut p, "Tidy the harbour notes");
    p.see("done: hello", 15);
    p.step("search tasks and files");
    p.home();
    p.tap("More");
    p.tap("Search");
    p.show("search");
    p.typ("Search", "lighthouse");
    let found = p.until(Duration::from_secs(5), |p| p.labels().iter().any(|l| l.starts_with("Look at the lighthouse picture")));
    p.check(found, "the task is found by its words");
    p.typ("Search", "card");
    let file = p.until(Duration::from_secs(5), |p| p.labels().iter().any(|l| l == "card.rs, aurora/src/ui"));
    p.check(file, "the file is found by its name");
    p.typ("Search", "lighthouse");
    p.until(Duration::from_secs(5), |p| p.labels().iter().any(|l| l.starts_with("Look at the lighthouse picture")));
    p.tap("Look at the lighthouse picture");
    let opened = p.until(Duration::from_secs(5), |p| matches!(p.app.top_route(), Some(Route::Task(_))));
    p.check(opened, "a found task opens");
    p.check(p.words().contains("Look at the lighthouse picture") && !p.words().contains("harbour"), "it is the right task");
    let _ = one;
    p.step("pin it");
    p.tap("More");
    p.tap("Pin");
    let pinned = p.until(Duration::from_secs(5), |p| p.app.tasks().iter().any(|r| r.more.pinned));
    p.check(pinned, "the task is pinned");
    p.step("rename it");
    p.tap("More");
    p.tap("Rename");
    p.typ("Task name", "Lighthouse photo");
    p.tap("Save");
    p.see("Lighthouse photo", 5);
    p.step("archive it");
    p.tap("More");
    p.tap("Archive");
    p.tap("Tasks");
    let hidden = p.until(Duration::from_secs(5), |p| !p.words().contains("Lighthouse photo"));
    p.check(hidden, "an archived task leaves the list");
    p.home();
    p.tap("More");
    p.tap("Archive");
    p.see("Lighthouse photo", 5);
    p.step("bring it back");
    p.tap("Restore");
    let gone = p.until(Duration::from_secs(5), |p| !p.words().contains("Lighthouse photo"));
    p.check(gone, "a restored task leaves the archive");
    p.tap("Tasks");
    p.see("Lighthouse photo", 5);
    p.step("delete it");
    p.tap("Lighthouse photo");
    p.tap("More");
    p.tap("Delete");
    p.see("Delete this task?", 3);
    p.tap("Delete");
    let left = p.until(Duration::from_secs(5), |p| !matches!(p.app.top_route(), Some(Route::Task(_) | Route::TaskMenu(_))));
    p.check(left, "a deleted task closes");
    p.tap_if("Tasks");
    let gone = p.until(Duration::from_secs(5), |p| !p.words().contains("Lighthouse photo") && p.app.tasks().len() == 1);
    p.check(gone, "the deleted task is gone from the list");
    p.home();
    p.tap("More");
    p.tap("Search");
    p.typ("Search", "lighthouse");
    p.until(Duration::from_secs(3), |_| false);
    p.check(!p.labels().iter().any(|l| l.contains("lighthouse")), "search no longer finds the deleted task");
    p.done("search and tidy");
}
#[test]
fn j12_a_memory_reaches_the_next_task() {
    let Some((_l, rig, phone, dir)) = begin("a memory") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("add a memory");
    p.tap("More");
    p.tap("Memory");
    p.tap("Add a memory");
    p.typ("Staging is at", "The staging box is called kestrel-seven");
    p.tap("Remember");
    p.see("The staging box is called kestrel", 5);
    p.step("the next task knows it");
    start_task(&mut p, "Where is staging?");
    p.see("done: hello", 15);
    let sys = fs::read_to_string(rig.top.join("model.log.sys")).unwrap_or_default();
    p.check(sys.lines().any(|l| l.contains("kestrel-seven")), "the memory is in what the model is told");
    p.done("a memory");
}

fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() {
            out.extend(walk_files(&path));
        } else {
            out.push(path);
        }
    }
    out
}

fn org_setup(rig: &Rig) {
    let body = r#"{"hosting_mode":"reverse-proxy","org_name":"Harbour Team","admin_email":"sam@harbour.test","admin_name":"Sam"}"#;
    let out = Command::new("curl")
        .args(["-sk", "-X", "POST", "-H", "content-type: application/json", "--data", body, &format!("https://127.0.0.1:{}/api/setup", rig.port)])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    assert!(out.contains("token"), "the team was not set up: {out}");
}

fn signed_in(rig: &Rig, email: &str) -> String {
    let script = r#"
import base64, hashlib, hmac, json, os, sys, time
org = os.path.join(sys.argv[1], "org")
cfg = json.load(open(os.path.join(org, "org.json")))
key = base64.urlsafe_b64decode(open(os.path.join(org, "hmac.key")).read().strip() + "==")
m = next(m for m in cfg["members"] if m["email"] == sys.argv[2])
now = int(time.time())
body = json.dumps({"sub": m["id"], "email": m["email"], "role": m["role"], "iat": now, "exp": now + 3600, "jti": os.urandom(6).hex()})
enc = lambda b: base64.urlsafe_b64encode(b).decode().rstrip("=")
head = "vs1." + enc(body.encode())
print(head + "." + enc(hmac.new(key, head.encode(), hashlib.sha256).digest()))
"#;
    let out = Command::new("python3").args(["-c", script, &rig.top.join("data").to_string_lossy(), email]).output().expect("python");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn j13_a_teammate_joins_sees_only_theirs_and_leaves() {
    let Some((_l, rig, phone, dir)) = begin("a teammate") else { return };
    rig.first_link();
    org_setup(&rig);
    let mut p = paired(&rig, &phone, &dir);
    p.step("the owner has a task");
    start_task(&mut p, "Count the boats in the bay");
    p.see("done: hello", 15);
    p.step("invite a teammate");
    p.home();
    p.tap("More");
    p.tap("Settings");
    p.tap("Your profile");
    p.show("profile");
    p.tap("Harbour Team");
    p.show("team");
    p.tap("Invite someone");
    p.typ("Email", "noor@harbour.test");
    p.typ("Name, if you like", "Noor");
    p.tap("Invite");
    p.see("Noor", 5);
    p.check(p.toasts.iter().any(|t| t == "Invited noor@harbour.test"), "it says who was invited");
    p.show("invited");
    p.step("the teammate pairs");
    let pin = rig.first_link().split("pin=").nth(1).unwrap_or_default().split(['&', '#']).next().unwrap_or_default().to_string();
    let token = signed_in(&rig, "noor@harbour.test");
    let phone2 = Arc::new(Phone::default());
    let mut q = Person::named(&rig.top.join("phone2"), &phone2, "Noor's iPhone");
    q.pair(&format!("vouy://127.0.0.1:{}?pin={pin}#token={token}", rig.net.port));
    q.show("noor home");
    q.tap("Tasks");
    q.show("noor tasks");
    q.home();
    q.tap("More");
    q.tap("Memory");
    q.see("Only for admins", 5);
    q.check(q.find("Try again").is_none() && q.find("Add a memory").is_none(), "a teammate is not offered what they can't do");
    q.swipe_away();
    q.tap("Usage");
    q.see("Only for admins", 5);
    q.swipe_away();
    q.step("the teammate works");
    start_task(&mut q, "Paint the harbour sign");
    q.see("done: hello", 15);
    p.tap("Tasks");
    p.until(Duration::from_secs(3), |_| false);
    p.check(p.app.tasks().len() == 1 && !p.words().contains("harbour sign"), "the owner does not see the teammate's task");
    q.check(q.app.tasks().len() == 1, "the teammate sees only their own task");
    p.step("the teammate leaves");
    q.home();
    q.tap("More");
    q.tap("Settings");
    q.tap("Servers, 1");
    q.tap("Office Mac mini");
    q.tap("Remove");
    q.see("Remove Office Mac mini?", 3);
    q.tap("Remove");
    q.show("removed");
    q.check(!q.words().contains("This server was removed"), "leaving does not end on an empty page");
    let gone = q.until(Duration::from_secs(5), |q| q.app.servers().is_empty() && q.app.tasks().is_empty());
    q.check(gone, "after leaving, nothing of the server stays on the phone");
    p.step("the owner sees who is on the team");
    p.home();
    p.tap("More");
    p.tap("Settings");
    p.tap("Your profile");
    p.tap("Harbour Team");
    p.see("Noor", 5);
    p.done("a teammate");
    q.done("a teammate, Noor");
}

#[test]
fn j14_a_second_server_comes_and_goes() {
    let Some((_l, rig, phone, dir)) = begin("a second server") else { return };
    let Some(home) = Rig::named("Home iMac", "auto") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("a task on the office server");
    start_task(&mut p, "Check the office printer");
    p.see("done: hello", 15);
    let office_id = p.app.servers()[0].id.clone();
    p.step("add a second server");
    p.home();
    p.tap("More");
    p.tap("Settings");
    p.tap("Servers, 1");
    p.tap("Add a server");
    p.tap("Paste a link instead");
    p.typ("vouy://", &home.first_link());
    p.tap("Connect");
    p.see("Connect to Home iMac?", 10);
    p.tap("Agree and connect");
    let both = p.until(Duration::from_secs(15), |p| p.app.servers().len() == 2 && p.app.servers().iter().all(|s| s.line == Connection::Online));
    p.check(both, "both servers are connected");
    p.step("tasks from both show");
    start_task(&mut p, "Water the plants at home");
    p.see("aurora on Home", 10);
    p.see("done: hello", 15);
    let theirs = home.aurora().display().to_string();
    let cwds: Vec<String> = p.app.tasks().iter().filter(|t| t.server != office_id).map(|t| t.cwd.clone()).collect();
    p.check(cwds == [theirs.clone()], &format!("a task at home works in a folder at home: {cwds:?}, not {theirs}"));
    p.home();
    p.tap("Tasks");
    let both = p.until(Duration::from_secs(10), |p| {
        let servers: std::collections::HashSet<String> = p.app.tasks().iter().map(|t| t.server.clone()).collect();
        servers.len() == 2
    });
    p.check(both, "tasks from both servers show");
    p.step("a task's pages stay on its server");
    let id_of = |p: &Person, name: &str| p.app.servers().iter().find(|s| s.name.starts_with(name)).map(|s| s.id.clone()).unwrap_or_default();
    let (office, away) = (id_of(&p, "Office"), id_of(&p, "Home"));
    fs::write(home.aurora().join("only-at-home.txt"), "hi\n").unwrap();
    fs::write(rig.aurora().join("only-at-the-office.txt"), "hi\n").unwrap();
    for (picked, server, there, not) in [(&office, &away, "only-at-home.txt", "only-at-the-office.txt"), (&away, &office, "only-at-the-office.txt", "only-at-home.txt")] {
        p.app.go_to_server(picked);
        p.home();
        p.tap("Tasks");
        let task = p.app.tasks().into_iter().find(|t| t.server == *server).map(|t| t.id).unwrap_or_default();
        let rows: Vec<String> = p.labels().into_iter().filter(|l| l.starts_with("Done, done: hello, aurora")).collect();
        p.check(rows.len() == 2 && rows[0] != rows[1], &format!("the two rows can be told apart: {rows:?}"));
        let mine = if *server == away { "on Home" } else { "on Office" };
        let row = rows.iter().find(|l| l.contains(mine)).or_else(|| rows.iter().find(|l| !l.contains(" on "))).cloned().unwrap_or_default();
        p.tap(&row);
        p.check(p.app.top_route() == Some(Route::Task(task)), "the task opens");
        p.tap("More");
        p.tap("Files");
        p.see(there, 10);
        p.check(!p.words().contains(not), "Files shows the task's own server");
        p.swipe_away();
        p.tap("More");
        p.tap("Worktrees");
        p.see("No worktrees yet", 10);
        p.swipe_away();
        p.tap("More");
        p.tap("Undo changes");
        p.see("Before this task", 10);
        p.swipe_away();
    }
    p.step("a project's page stays on its server");
    p.home();
    p.tap("More");
    p.tap("Projects");
    p.see("aurora", 10);
    p.app.go_to_server(&office);
    let rows: Vec<String> = p.labels();
    p.check(rows.iter().filter(|r| r.contains("aurora")).count() >= 2, &format!("both servers list aurora: {rows:?}"));
    p.home();
    p.tap("Tasks");
    p.step("remove the second server");
    let gone_id = p.app.servers().iter().find(|s| s.name == "Home iMac").map(|s| s.id.clone()).unwrap_or_default();
    p.home();
    p.tap("More");
    p.tap("Settings");
    p.tap("Servers, 2");
    p.tap("Home iMac");
    p.tap("Remove");
    p.see("Remove Home iMac?", 3);
    p.tap("Remove");
    let left = p.until(Duration::from_secs(5), |p| p.app.servers().len() == 1 && p.app.tasks().iter().all(|t| t.server != gone_id));
    p.check(left, "the server and its tasks are gone");
    let kept: Vec<String> = phone.keys.lock().unwrap().keys().filter(|k| k.contains(&gone_id)).cloned().collect();
    p.check(kept.is_empty(), &format!("no key of the removed server stays: {kept:?}"));
    let files: Vec<String> = walk_files(&dir).into_iter().filter(|f| fs::read_to_string(f).is_ok_and(|t| t.contains(&gone_id) || t.contains("Home iMac") || t.contains("Water the plants"))).map(|f| f.display().to_string()).collect();
    p.check(files.is_empty(), &format!("nothing of the removed server stays in the app's files: {files:?}"));
    p.tap("Tasks");
    p.check(!p.words().contains("on Home"), "its tasks are not listed");
    p.done("a second server");
    drop(home);
}

#[test]
fn j15_the_look_is_kept() {
    let Some((_l, rig, phone, dir)) = begin("the look is kept") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("change the look");
    p.tap("More");
    p.tap("Settings");
    p.tap("Colours and text");
    p.tap("Pink");
    p.tap("Plum");
    p.slide("Text size", 1.);
    p.flip("Less glass");
    p.swipe_away();
    p.tap("Background, Plain");
    p.tap("Peaks");
    p.flip("Drifting letters");
    p.tap("critic");
    let before = p.app.style();
    p.check(before.accent.is_some() && before.bubble.is_some() && (before.scale - 1.2).abs() < 0.01 && before.solid && before.wall.name == "peaks" && before.letters && before.dots == "critic", &format!("every change took: {before:?}"));
    p.step("close and open the app");
    drop(p.done("the look is kept"));
    let mut q = Person::new(&dir, &phone);
    let after = q.app.style();
    q.check(after == before, &format!("the look is the same after opening again: {after:?}"));
    q.online(10);
    q.check(q.app.top_route() == Some(Route::Home), "it opens on Home");
    q.done("the look is kept, opened again");
}
#[test]
fn j16_a_call_runs_a_task_and_says_the_answer() {
    let Some((_l, rig, phone, dir)) = begin("a call") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("start a call");
    p.tap("Talk");
    p.see("I'm listening", 5);
    p.step("say something");
    p.said.clear();
    p.send(Event::Heard { text: "Tell me".into(), done: false });
    p.settle(300);
    p.send(Event::Heard { text: "Tell me about the lighthouse".into(), done: true });
    p.until(Duration::from_secs(4), |_| false);
    p.show("heard");
    let asked = p.until(Duration::from_secs(15), |_| asked_model(&rig, "Tell me about the lighthouse") >= 1);
    p.settle(1000);
    let turns = rig.model_log().lines().filter(|l| l.contains("Tell me about the lighthouse") && l.contains("\"shell\"")).count();
    p.check(turns == 1, &format!("the call asks Vouy once, not {turns} times"));
    p.check(asked, "the call asks Vouy once");
    let mut heard = 0;
    let spoke = p.until(Duration::from_secs(20), |p| {
        if p.said.len() > heard {
            heard = p.said.len();
            p.send(Event::Spoke);
        }
        p.said.join(" ").contains("done: hello")
    });
    p.check(spoke, &format!("the whole answer is said out loud: {:?}", p.said));
    p.check(p.words().contains("hello"), "the answer shows in the call too");
    p.step("end the call");
    p.tap("End the call");
    let ended = p.until(Duration::from_secs(5), |p| !matches!(p.app.top_route(), Some(Route::Voice(_))));
    p.check(ended, "the call ends");
    p.check(p.app.tasks().len() == 1, "the call left one task behind");
    p.done("a call");
}

#[test]
fn j17_the_lock_screen_card_follows_a_task_that_is_not_open() {
    let Some((_l, rig, phone, dir)) = begin("the lock screen card") else { return };
    let mut p = paired(&rig, &phone, &dir);
    p.step("turn on notifications");
    p.send(Event::Token { token: "ab".repeat(32), sandbox: true });
    p.step("start a long task and leave it");
    let id = start_task(&mut p, "HOLD on, take your time");
    let working = p.until(Duration::from_secs(10), |p| state(p, &id) == Some(TaskState::Working));
    p.check(working, "the task works");
    p.home();
    p.until(Duration::from_secs(2), |_| false);
    let listed = p.app.rows().iter().find(|r| r.state == TaskState::Working).map(|r| r.id.clone());
    p.check(listed.is_some(), "home lists the task");
    let card = "cd".repeat(40);
    p.send(Event::LiveToken { task: listed.unwrap_or_default(), token: card.clone() });
    p.until(Duration::from_secs(2), |_| false);
    p.step("the task ends while nobody looks at it");
    let sent = p.until(Duration::from_secs(70), |_| rig.pushes.lock().is_ok_and(|all| all.iter().any(|b| b.contains(&card) && b.contains("liveactivity") && b.contains("\"end\""))));
    p.check(sent, "the server ends the card");
    p.done("the lock screen card");
}

fn ask_page(at: u16, path: &str, stream: &mut Option<TcpStream>) -> String {
    let s = match stream {
        Some(s) => s,
        None => {
            let Ok(s) = TcpStream::connect(("127.0.0.1", at)) else { return "refused".into() };
            let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
            stream.insert(s)
        }
    };
    let _ = s.write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost:{at}\r\n\r\n").as_bytes());
    let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
    loop {
        let text = String::from_utf8_lossy(&got).to_string();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let want = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|n| n.trim().parse::<usize>().ok())).unwrap_or(0);
            if body.len() >= want {
                return body.to_string();
            }
        }
        match s.read(&mut buf) {
            Ok(0) | Err(_) => return text,
            Ok(n) => got.extend_from_slice(&buf[..n]),
        }
    }
}

#[test]
fn j18_a_site_on_the_computer_opens_on_the_phone() {
    let Some((_l, rig, phone, dir)) = begin("a site on the computer") else { return };
    let mut p = paired(&rig, &phone, &dir);
    let port = free_port();
    put(rig.aurora().join("hello.txt"), "hello from the computer");
    put(rig.aurora().join("again.txt"), "and again");
    let code = format!("import http.server,functools\nclass H(http.server.SimpleHTTPRequestHandler):\n    protocol_version='HTTP/1.1'\nhttp.server.ThreadingHTTPServer(('127.0.0.1',{port}),H).serve_forever()");
    let site = Command::new("python3").args(["-c", &code]).current_dir(rig.aurora()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("a site");
    let up = p.until(Duration::from_secs(10), |_| TcpStream::connect(("127.0.0.1", port)).is_ok());
    p.check(up, "the site is up");
    let server = p.app.servers()[0].id.clone();
    p.step("a door to the site");
    let at = p.app.core.door_at(&server, port, 0).unwrap_or(0);
    let mut line = None;
    let first = ask_page(at, "/hello.txt", &mut line);
    p.check(first == "hello from the computer", &format!("the page came over the line: {first:?}"));
    let second = ask_page(at, "/again.txt", &mut line);
    p.check(second == "and again", &format!("the same line carries the next page: {second:?}"));
    let same = p.app.core.door_at(&server, port, 0) == Ok(at);
    p.check(same, "asking again keeps the door");
    p.step("a port no project serves");
    let none = p.app.core.door_at(&server, rig.port, 0).unwrap_or(0);
    let got = ask_page(none, "/", &mut None);
    p.check(got.is_empty(), &format!("the server's own port stays shut: {got:?}"));
    p.step("the app goes to the background");
    p.send(Event::Back);
    let gone = p.until(Duration::from_secs(5), |_| TcpStream::connect(("127.0.0.1", at)).is_err());
    p.check(gone, "the door is shut");
    p.send(Event::Front);
    p.step("the port is taken on this phone");
    p.app.open(Route::Browser(Some(format!("http://localhost:{port}/"))));
    p.see(&format!("is using port {port}"), 5);
    stop(site);
    if p.words().contains("Try again") {
        p.tap("Try again");
    }
    let page = p.until(Duration::from_secs(5), |p| p.app.top_canvas().is_some_and(|c| c.list().iter().any(|i| matches!(&i.kind, Kind::Web { url, .. } if url.contains(&port.to_string())))));
    p.check(page, "the page opens once the port is free");
    let app = p.done("a site on the computer");
    drop(app);
}
