use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vouy_mobile::app::{App, Cmd, Event, Room, Route};
use vouy_mobile::ui::Kind;

const LATER: [&str; 12] = [
    "sims.swipe",
    "sims.rotate",
    "sessions.ideas",
    "files.upload",
    "crew.away",
    "machine.programs",
    "machine.program_stop",
    "machine.logs",
    "usage.limits",
    "knows.hook_add",
    "knows.catalogue",
    "pet.",
];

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

struct Rig {
    top: PathBuf,
    work: PathBuf,
    server_bin: PathBuf,
    engine: PathBuf,
    port: u16,
    model_port: u16,
    server: Option<Child>,
    model: Option<Child>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        for child in [self.server.take(), self.model.take()].into_iter().flatten() {
            stop(child);
        }
        let _ = fs::remove_dir_all(&self.top);
    }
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
    put(a.join("data.json"), "{\"name\": \"aurora\", \"size\": 3}\n");
    put(a.join("notes.txt"), "Buy milk\n");
    put(a.join("budget-2027.csv"), "Item,Q1,Q2\r\nHosting,420,440\r\n\"Tools, misc\",310,310\r\nTotal,=SUM(B2:B3),=SUM(C2:C3)\r\n");
    put(a.join("release-notes.md"), "# Aurora 0.4.2\n\nThis version fixes signing in.\n\n## Before we send it\n- [x] Tests pass\n- [ ] Noor has read it\n");
    put(
        a.join("poster.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 800 1120\"><rect width=\"800\" height=\"1120\" fill=\"#ff5a36\"/><text x=\"60\" y=\"300\" fill=\"#ffe6d5\">Open all night</text></svg>",
    );
    let mut stl = vec![0u8; 134];
    stl[80] = 1;
    for (i, v) in [[0f32, 0., 0.], [120., 0., 0.], [0., 80., 30.]].iter().enumerate() {
        for (j, n) in v.iter().enumerate() {
            let at = 96 + i * 12 + j * 4;
            stl[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
    }
    put(a.join("shelf_bracket.stl"), stl);
    put(
        a.join("logo.png"),
        [
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0,
            0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0x0f, 0x04, 0, 0x09, 0xfb, 0x03, 0xfd, 0xe3, 0x55, 0xf2, 0x9c, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae,
            0x42, 0x60, 0x82,
        ],
    );
    git(&a, &["init", "-q"]);
    git(&a, &["add", "-A"]);
    git(&a, &["commit", "-q", "-m", "First version"]);
    put(a.join("src/ui/card.rs"), "pub fn card() -> u32 {\n    2\n}\n");
    put(a.join("src/ui/spring.rs"), "pub fn spring() {}\n");
    let site = work.join("site");
    put(site.join("index.html"), "<!doctype html><title>Site</title><h1>Hello</h1>\n");
    git(&site, &["init", "-q"]);
    git(&site, &["add", "-A"]);
    git(&site, &["commit", "-q", "-m", "Site"]);
}

impl Rig {
    fn new() -> Option<Self> {
        let Some((server_bin, engine, model)) = found() else {
            eprintln!("skipped: the live walk needs server/target/debug/vouy-server (or VOUY_SERVER), the engine (VOUY_ENGINE or vouy on PATH), python3 and git");
            return None;
        };
        let top = std::env::temp_dir().join(format!("vouy-live-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let work = top.join("work");
        put(top.join("data/home/.vouy/settings.json"), "{\"permission_mode\": \"auto\"}\n");
        fs::create_dir_all(&work).expect("a work folder");
        prepare(&work);
        let model_port = free_port();
        let log = fs::File::create(top.join("model.log")).expect("a model log");
        let model = Command::new("python3")
            .arg(&model)
            .arg(model_port.to_string())
            .arg(top.join("model.log"))
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("the fake model starts");
        let mut rig = Rig { top, work, server_bin, engine, port: free_port(), model_port, server: None, model: Some(model) };
        rig.start();
        Some(rig)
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
            .env("VOUY_NAME", "Office Mac mini")
            .env("VOUY_ENGINE", &self.engine)
            .env("VOUY_PROVIDER_URL", format!("http://127.0.0.1:{}/v1", self.model_port))
            .env("VOUY_PROVIDER_KEY", "test")
            .env("VOUY_MODEL", "fake-1")
            .env("VOUY_TELEGRAM_API", format!("http://127.0.0.1:{}", free_port()))
            .env("VOUY_PUSH_RELAY", format!("http://127.0.0.1:{}", free_port()))
            .stdout(log)
            .stderr(err);
        if Command::new("id").arg("-u").output().is_ok_and(|o| o.stdout.starts_with(b"0\n")) {
            cmd.env("VOUY_USER", "0");
        }
        self.server = Some(cmd.spawn().expect("the server starts"));
    }

    fn link(&self) -> String {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            let log = fs::read_to_string(self.top.join("server.log")).unwrap_or_default();
            if let Some(at) = log.find("vouy://") {
                return log[at..].split_whitespace().next().unwrap_or_default().to_string();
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

    fn aurora(&self) -> String {
        self.work.join("aurora").display().to_string()
    }
}

fn open_app(dir: &Path, phone: &Arc<Phone>) -> App {
    let at = dir.display().to_string();
    let host: Arc<dyn vouy_mobile::app::Host> = phone.clone();
    let mut app = App::new(host, &at, &format!("{at}/cache"), "Test phone").expect("the app opens");
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: None });
    app.settle(Duration::from_millis(300));
    app
}

struct Watch {
    seen: Vec<String>,
}

impl Watch {
    fn new() -> Self {
        Self { seen: Vec::new() }
    }

    fn take(&mut self, cmds: Vec<Cmd>) {
        for c in cmds {
            if let Cmd::Toast { text, bad: true } = c {
                self.seen.push(format!("toast: {text}"));
            }
        }
    }

    fn wait(&mut self, app: &mut App, most: Duration, done: impl Fn(&mut App) -> bool) -> bool {
        let end = Instant::now() + most;
        loop {
            let cmds = app.settle(Duration::from_millis(120));
            self.take(cmds);
            if done(app) {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn press(&mut self, app: &mut App, words: &str) {
        assert!(app.press(words), "nothing to press called {words:?} on {:?}:\n{}", app.top_route(), screen_words(app));
        let cmds = app.settle(Duration::from_millis(200));
        self.take(cmds);
    }
}

fn screen_words(app: &App) -> String {
    app.top_canvas().map(|c| c.words()).unwrap_or_default()
}

fn spinning(app: &App) -> bool {
    app.top_canvas().is_some_and(|c| c.list().iter().any(|i| matches!(i.kind, Kind::Spinner { .. })))
}

fn later(line: &str) -> bool {
    let op = line.split(' ').nth(1).unwrap_or_default();
    LATER.iter().any(|l| if l.ends_with('.') { op.starts_with(l) } else { op == *l })
}

fn call(app: &App, server: &str, op: &str, args: Value) -> Result<Value, String> {
    let mut ask = args;
    ask["op"] = json!(op);
    app.core.handle().block_on(app.core.call(server, ask))
}

fn routes(server: &str, aurora: &str, tasks: &HashMap<&str, String>, extra: &Extra) -> Vec<Route> {
    let task = |k: &str| tasks.get(k).cloned().unwrap_or_default();
    let p = |f: &str| format!("{aurora}/{f}");
    let mut all = vec![
        Route::Welcome,
        Route::Scan,
        Route::Home,
        Route::Tasks,
        Route::Crew,
        Route::More,
        Route::Side,
        Route::Write,
        Route::Who,
        Route::Attach("new".into()),
        Route::Model("new".into()),
        Route::Commands("new".into()),
    ];
    for k in ["done", "failed", "asks", "running"] {
        all.extend([Route::Task(task(k)), Route::TaskMenu(task(k)), Route::Plan(task(k)), Route::SideChat(task(k)), Route::Steps(task(k), 0)]);
    }
    all.extend([
        Route::Search,
        Route::Needs,
        Route::History,
        Route::Pages,
        Route::Voice(None),
        Route::VoicePick,
        Route::Tides,
        Route::Tide(None),
        Route::Flock(None),
        Route::Projects,
        Route::Project(aurora.into()),
        Route::Worktrees(aurora.into()),
        Route::Changes(aurora.into()),
        Route::Commit(aurora.into()),
        Route::Undo(aurora.into()),
        Route::Files(aurora.into(), String::new()),
        Route::Files(aurora.into(), "src".into()),
        Route::File(aurora.into(), "src/ui/card.rs".into()),
        Route::File(aurora.into(), "logo.png".into()),
        Route::File(aurora.into(), "data.json".into()),
        Route::Browser(None),
        Route::Sim,
        Route::Studio,
        Route::Sheet(p("budget-2027.csv")),
        Route::Doc(p("release-notes.md")),
        Route::Design(p("poster.svg")),
        Route::Model3(p("shelf_bracket.stl")),
        Route::Chat("crew:scout".into()),
        Route::Everyone,
        Route::Mate("crew:scout".into()),
        Route::NewMate,
        Route::NewTeam,
        Route::Extensions,
        Route::Skills,
        Route::Helpers,
        Route::Hooks,
        Route::Connectors,
        Route::Memory,
        Route::Usage,
        Route::Pet,
        Route::Archive,
        Route::Runtime,
        Route::Import,
        Route::Settings,
        Route::CrewLook,
        Route::Backdrop,
        Route::Adjust,
        Route::Colour,
        Route::Photo,
        Route::General,
        Route::Texts,
        Route::Alerts,
        Route::Servers,
        Route::Server(server.into()),
        Route::Providers,
        Route::Own(None),
        Route::Security,
        Route::About,
        Route::Profile,
        Route::TeamAdmin,
    ]);
    all.extend(extra.board.iter().map(|b| Route::Board(b.clone())));
    all.extend(extra.page.iter().map(|b| Route::Page(b.clone())));
    all.extend(extra.team.iter().map(|b| Route::Team(b.clone())));
    all
}

#[derive(Default)]
struct Extra {
    board: Option<String>,
    page: Option<String>,
    team: Option<String>,
}

fn all_routes_named() -> usize {
    let text = include_str!("../src/app/route.rs");
    let body = text.split("pub enum Route {").nth(1).and_then(|b| b.split('}').next()).unwrap_or_default();
    body.lines().filter(|l| !l.trim().is_empty()).count()
}

fn variant(r: &Route) -> String {
    format!("{r:?}").split(['(', ' ']).next().unwrap_or_default().to_string()
}

#[test]
fn every_screen_works_against_a_real_server() {
    let Some(mut rig) = Rig::new() else { return };
    let started = Instant::now();
    let phone = Arc::new(Phone::default());
    let dir = rig.top.join("phone");
    let mut app = open_app(&dir, &phone);
    let mut w = Watch::new();
    assert_eq!(app.top_route(), Some(Route::Welcome), "a fresh app starts on the welcome screen");

    let link = rig.link();
    let cmds = app.event(Event::Url { url: link });
    w.take(cmds);
    assert!(w.wait(&mut app, Duration::from_secs(15), |a| screen_words(a).contains("Agree and connect")), "the app pairs:\n{}", screen_words(&app));
    w.press(&mut app, "Agree and connect");
    assert!(w.wait(&mut app, Duration::from_secs(10), |a| a.top_route() == Some(Route::Home)), "home opens after pairing");
    let server = app.here();
    assert!(!app.demo(), "no demo data");
    assert!(w.wait(&mut app, Duration::from_secs(10), |a| a.servers().iter().any(|s| s.line == vouy_mobile::core::Connection::Online)), "online");

    let aurora = rig.aurora();
    let mut tasks = HashMap::new();
    let q = json!({"questions": [{"question": "Keep the yearly toggle?", "options": [{"label": "Keep it"}, {"label": "Drop it"}]}]});
    for (k, words) in [("done", format!("TOOL:write_file:{}:END", json!({"path": "notes/decided.md", "content": "# What we decided\n\nShip it\n"}))), ("failed", "FAIL-NOW please".into()), ("asks", format!("TOOL:ask_user_question:{q}:END")), ("running", "HOLD on a bit".into())] {
        let t = app.core.new_task(server.clone(), aurora.clone(), words, vec![], vec![]).expect("a task starts");
        t.clone().watch();
        tasks.insert(k, t);
    }
    let ready = w.wait(&mut app, Duration::from_secs(40), |_| {
        tasks.values().all(|t| t.session_id().is_some())
            && tasks["done"].view(0).state == vouy_mobile::core::TaskState::Idle
            && tasks["failed"].view(0).state != vouy_mobile::core::TaskState::Working
            && tasks["asks"].view(0).state == vouy_mobile::core::TaskState::Waiting
            && tasks["running"].view(0).state == vouy_mobile::core::TaskState::Working
    });
    let states: Vec<String> = tasks.iter().map(|(k, t)| format!("{k}: {:?} {:?}", t.view(0).state, t.view(0).changed)).collect();
    assert!(ready, "the four tasks reach their states: {states:?}");
    let ids: HashMap<&str, String> = tasks.iter().map(|(k, t)| (*k, format!("{server}/{}", t.session_id().unwrap_or_default()))).collect();
    app.core.handle().block_on(app.core.refresh());

    let mut extra = Extra::default();
    if let Ok(v) = call(&app, &server, "studio.new", json!({"cwd": aurora, "kind": "board", "name": "Pricing page"})) {
        extra.board = v["path"].as_str().map(str::to_string);
    }
    if let Ok(v) = call(&app, &server, "crew.task_new", json!({"goal": "Say hello", "title": "", "people": ["crew:scout"], "project": "aurora", "from": null})) {
        extra.team = v["id"].as_str().map(str::to_string);
    }
    if let Ok(v) = call(&app, &server, "sessions.pages", json!({})) {
        extra.page = v["docs"][0]["path"].as_str().map(str::to_string);
    }

    let list = routes(&server, &aurora, &ids, &extra);
    let named: BTreeSet<String> = list.iter().map(variant).collect();
    let mut faults = Vec::new();
    for route in &list {
        app.open(Route::Home);
        w.take(app.settle(Duration::from_millis(50)));
        app.open(route.clone());
        let settled = w.wait(&mut app, Duration::from_secs(6), |a| a.asking().is_empty());
        if !settled {
            faults.push(format!("{route:?} still loading: {:?}", app.asking()));
        }
        for f in app.faults() {
            let mut parts = f.splitn(3, ' ');
            let (_, op, rest) = (parts.next(), parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            let args = rest.find("}: ").map_or(rest, |at| &rest[..=at]);
            let raw = call(&app, &server, op, serde_json::from_str(args).unwrap_or(json!({}))).map(|v| v.to_string()).unwrap_or_else(|e| e);
            faults.push(format!("{route:?} can't read the answer to {f}\n    it was {}", raw.chars().take(600).collect::<String>()));
        }
        let mut skipped = false;
        for r in app.refused() {
            if later(&r) {
                eprintln!("not checked yet, the op is still being added: {r}");
                skipped = true;
            } else {
                faults.push(format!("{route:?} was refused {r}"));
            }
        }
        for s in w.seen.drain(..) {
            faults.push(format!("{route:?} showed {s}"));
        }
        let words = screen_words(&app);
        let unknown = words.contains("older or newer") && !skipped;
        if words.contains("Not built yet") || words.contains("can't read") || unknown {
            faults.push(format!("{route:?} shows an error:\n{words}"));
        }
        if app.top_canvas().is_none_or(|c| c.list().is_empty()) {
            faults.push(format!("{route:?} draws nothing"));
        }
    }
    eprintln!("walked {} screens of {} kinds in {:?}", list.len(), named.len(), started.elapsed());
    if all_routes_named() != named.len() + 1 {
        faults.push(format!("not every kind of route was walked, only {named:?}"));
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
    drop(app);
    rig.kill_server();
    let _ = std::io::stderr().flush();
}
