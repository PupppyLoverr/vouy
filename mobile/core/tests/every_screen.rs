use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vouy_mobile::app::{App, Cmd, Did, Event, Room, Route};
use vouy_mobile::core::{Connection, TaskState};
use vouy_mobile::ui::Kind;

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
    git(&a, &["config", "user.name", "Noor"]);
    git(&a, &["config", "user.email", "noor@example.com"]);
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
    good: Vec<String>,
    faults: Vec<String>,
}

impl Watch {
    fn new() -> Self {
        Self { seen: Vec::new(), good: Vec::new(), faults: Vec::new() }
    }

    fn take(&mut self, cmds: Vec<Cmd>) {
        for c in cmds {
            match c {
                Cmd::Toast { text, bad: true } => self.seen.push(format!("toast: {text}")),
                Cmd::Toast { text, bad: false } => self.good.push(text),
                _ => {}
            }
        }
    }

    fn check(&mut self, app: &mut App, ok: bool, what: &str) -> bool {
        if !ok {
            self.faults.push(format!("{what}, on {:?}:\n{}", app.top_route(), screen_words(app)));
        }
        for r in app.refused() {
            if !r.ends_with("Not connected to your server.") {
                self.faults.push(format!("{what}: refused {r}"));
            }
        }
        for f in app.faults() {
            self.faults.push(format!("{what}: can't read {f}"));
        }
        for s in self.seen.drain(..) {
            self.faults.push(format!("{what}: {s}"));
        }
        ok
    }

    fn see(&mut self, app: &mut App, words: &str, secs: u64) -> bool {
        let ok = self.wait(app, Duration::from_secs(secs), |a| screen_words(a).contains(words));
        self.check(app, ok, &format!("expected to see {words:?}"))
    }

    fn tap(&mut self, app: &mut App, words: &str) -> bool {
        let ok = app.press(words);
        let cmds = app.settle(Duration::from_millis(300));
        self.take(cmds);
        self.check(app, ok, &format!("nothing to press called {words:?}"))
    }

    fn typ(&mut self, app: &mut App, hint: &str, words: &str) -> bool {
        let field = |app: &App| {
            let surface = app.at_top()?;
            let c = app.top_canvas()?;
            c.list().iter().find(|i| matches!(&i.kind, Kind::Input { hint: h, .. } if h.contains(hint)) || (matches!(i.kind, Kind::Input { .. }) && i.label.contains(hint))).map(|i| (surface, i.id))
        };
        let mut found = field(app);
        if found.is_none() && app.press(hint) {
            let cmds = app.settle(Duration::from_millis(150));
            self.take(cmds);
            found = field(app);
        }
        if let Some((surface, item)) = found {
            let cmds = app.event(Event::Did { surface, item, what: Did::Text { text: words.into() } });
            self.take(cmds);
            let cmds = app.settle(Duration::from_millis(100));
            self.take(cmds);
        }
        self.check(app, found.is_some(), &format!("no field {hint:?} to type in"))
    }

    fn flip(&mut self, app: &mut App, label: &str) -> bool {
        let found = app.at_top().and_then(|surface| {
            let all = app.top_canvas()?.list();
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
            let cmds = app.event(Event::Did { surface, item, what: Did::Toggle { on: !on } });
            self.take(cmds);
            let cmds = app.settle(Duration::from_millis(200));
            self.take(cmds);
        }
        self.check(app, found.is_some(), &format!("no switch for {label:?}"))
    }

    fn dismiss(&mut self, app: &mut App) {
        if let Some(surface) = app.at_top() {
            let cmds = app.event(Event::Gone { surface });
            self.take(cmds);
            let cmds = app.settle(Duration::from_millis(100));
            self.take(cmds);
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
    let typed: Vec<String> = app.top_canvas().into_iter().flat_map(|c| c.list()).filter_map(|i| if let Kind::Input { text, .. } = &i.kind { Some(text.clone()) } else { None }).collect();
    format!("{}{}", app.top_canvas().map(|c| c.words()).unwrap_or_default(), typed.join("\n"))
}

fn spinning(app: &App) -> bool {
    app.top_canvas().is_some_and(|c| c.list().iter().any(|i| matches!(i.kind, Kind::Spinner { .. })))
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
        Route::Tides,
        Route::Tide(None),
        Route::Flock(None),
        Route::Projects,
        Route::Project(aurora.into()),
        Route::Worktrees(aurora.into()),
        Route::Changes(aurora.into()),
        Route::Review(task("done")),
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
        Route::Today,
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
    all.extend([Route::VoicePick, Route::Voice(None)]);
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
    assert!(w.wait(&mut app, Duration::from_secs(5), |a| screen_words(a).contains("Continue")), "a link from outside asks first:\n{}", screen_words(&app));
    assert!(app.asking().is_empty() && app.servers().is_empty(), "nothing is paired before a yes");
    w.press(&mut app, "Continue");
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
    let mut wide: Vec<Route> = vec![Route::Tasks, Route::Changes(aurora.clone())];
    for k in ["done", "failed", "asks", "running"] {
        wide.extend([Route::Task(ids[k].clone()), Route::Review(ids[k].clone())]);
    }
    let phone_room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    let tablet_room = Room { w: 1194., h: 834., top: 24., bottom: 20., ..Default::default() };
    for (route, tablet) in list.iter().map(|r| (r, false)).chain(wide.iter().map(|r| (r, true))) {
        if tablet != app.wide() {
            w.take(app.event(Event::Room { room: if tablet { tablet_room } else { phone_room } }));
        }
        app.open(Route::Home);
        w.take(app.settle(Duration::from_millis(50)));
        app.open(route.clone());
        let live = matches!(route, Route::Task(id) | Route::Steps(id, _) | Route::Review(id) if *id == ids["asks"] || *id == ids["running"]);
        let settled = w.wait(&mut app, Duration::from_secs(6), |a| a.asking().is_empty());
        w.wait(&mut app, Duration::from_secs(6), |a| live || !spinning(a));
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
        for r in app.refused() {
            faults.push(format!("{route:?} was refused {r}"));
        }
        for s in w.seen.drain(..) {
            faults.push(format!("{route:?} showed {s}"));
        }
        let words = screen_words(&app);
        let unknown = words.contains("older or newer");
        if words.contains("Not built yet") || words.contains("can't read") || unknown {
            faults.push(format!("{route:?} shows an error:\n{words}"));
        }
        if spinning(&app) && !live {
            faults.push(format!("{route:?} still shows a spinner:\n{words}"));
        }
        if app.top_canvas().is_none_or(|c| c.list().is_empty()) {
            faults.push(format!("{route:?} draws nothing"));
        }
    }
    w.take(app.event(Event::Room { room: phone_room }));
    eprintln!("walked {} screens of {} kinds, and {} on a tablet, in {:?}", list.len(), named.len(), wide.len(), started.elapsed());
    if all_routes_named() != named.len() + 1 {
        faults.push(format!("not every kind of route was walked, only {named:?}"));
    }
    let walked = started.elapsed();
    app.open(Route::Tides);
    w.wait(&mut app, Duration::from_secs(2), |a| screen_words(a).contains("Tides"));
    if app.press("End the call") {
        w.take(app.settle(Duration::from_millis(200)));
    }
    let app = drive(app, &mut w, &mut rig, &phone, &dir, &ids);
    faults.append(&mut w.faults);
    let app = away(app, &mut w, &mut rig, &phone, &dir, &list, &mut faults);
    eprintln!("walked in {walked:?}, drove the main paths in {:?}", started.elapsed() - walked);
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
    drop(app);
    rig.kill_server();
    let _ = std::io::stderr().flush();
}

fn drive(mut app: App, w: &mut Watch, rig: &mut Rig, phone: &Arc<Phone>, dir: &Path, ids: &HashMap<&str, String>) -> App {
    let server = app.here();
    let aurora = rig.aurora();

    app.open(Route::Write);
    w.typ(&mut app, "Tell Vouy", "Say hello from the phone");
    if w.tap(&mut app, "Model") {
        w.see(&mut app, "Fast mode", 5);
        w.tap(&mut app, "Fake 1");
        w.see(&mut app, "Send your words to this provider?", 5);
        w.tap(&mut app, "Agree");
        w.tap(&mut app, "Fake 1");
        let asked = screen_words(&app).contains("Send your words to");
        w.check(&mut app, !asked, "a provider agreed to once is not asked about again");
        if screen_words(&app).contains("Effort") {
            w.tap(&mut app, "High");
        }
        w.flip(&mut app, "Fast mode");
        let fast = app.draft("new").picks.iter().any(|(k, v)| k == "fast" && v == "true");
        w.check(&mut app, fast, "fast mode is picked for the new task");
        if app.top_route() == Some(Route::Model("new".into())) {
            w.dismiss(&mut app);
        }
    }
    w.tap(&mut app, "Send");
    let opened = w.wait(&mut app, Duration::from_secs(10), |a| matches!(a.top_route(), Some(Route::Task(_))));
    w.check(&mut app, opened, "sending a new task opens it");
    w.see(&mut app, "Say hello from the phone", 5);
    w.see(&mut app, "done: hello", 30);
    let new = match app.top_route() {
        Some(Route::Task(id)) => id,
        _ => String::new(),
    };

    app.open(Route::Home);
    app.open(Route::Task(ids["asks"].clone()));
    w.see(&mut app, "Keep the yearly toggle?", 10);
    w.tap(&mut app, "Keep it");
    w.tap(&mut app, "Send");
    let asked = ids["asks"].clone();
    let answered = w.wait(&mut app, Duration::from_secs(20), |a| a.task(&asked).is_some_and(|t| t.view(0).asks.is_empty() && t.view(0).state != TaskState::Working));
    w.check(&mut app, answered, "an answered question lets the task go on");

    app.open(Route::Home);
    let running = ids["running"].clone();
    app.open(Route::Task(running.clone()));
    w.wait(&mut app, Duration::from_secs(5), |a| a.task(&running).is_some_and(|t| t.view(0).state == TaskState::Working));
    w.tap(&mut app, "Stop");
    let stopped = w.wait(&mut app, Duration::from_secs(15), |a| a.task(&running).is_some_and(|t| t.view(0).state != TaskState::Working));
    w.check(&mut app, stopped, "stop ends the turn");
    w.typ(&mut app, "Tell Vouy more", "Thanks, all good");
    w.tap(&mut app, "Send");
    w.see(&mut app, "Thanks, all good", 5);
    let replied = w.wait(&mut app, Duration::from_secs(30), |a| screen_words(a).matches("done: hello").count() >= 1 && a.task(&running).is_some_and(|t| t.view(0).state == TaskState::Idle));
    w.check(&mut app, replied, "a reply gets an answer");

    let target = app.task(&new).and_then(|t| t.session_id()).map_or_else(|| ids["done"].clone(), |s| format!("{server}/{s}"));
    app.open(Route::TaskMenu(target.clone()));
    w.tap(&mut app, "Rename");
    w.typ(&mut app, "Task name", "Phone hello");
    w.tap(&mut app, "Save");
    app.core.handle().block_on(app.core.refresh());
    let renamed = w.wait(&mut app, Duration::from_secs(10), |a| a.tasks().iter().any(|r| r.id == target && r.title == "Phone hello"));
    w.check(&mut app, renamed, "rename changes the title in the list");

    app.open(Route::Search);
    w.typ(&mut app, "Search", "Phone hello");
    w.see(&mut app, "Phone hello", 10);
    w.typ(&mut app, "Search", "card");
    if w.see(&mut app, "aurora/src/ui", 10) {
        w.tap(&mut app, "card");
        let shown = w.wait(&mut app, Duration::from_secs(5), |a| matches!(a.top_route(), Some(Route::File(..))) && screen_words(a).contains("fn"));
        w.check(&mut app, shown, "a file found in search opens with its text");
    }

    app.open(Route::Home);
    app.open(Route::Task(target.clone()));
    app.open(Route::TaskMenu(target.clone()));
    w.tap(&mut app, "Archive");
    let archived = w.wait(&mut app, Duration::from_secs(10), |a| a.tasks().iter().any(|r| r.id == target && r.more.archived));
    w.check(&mut app, archived, "archive marks the task");
    app.open(Route::Tasks);
    w.wait(&mut app, Duration::from_secs(2), |a| a.asking().is_empty());
    let hidden = !screen_words(&app).contains("Phone hello");
    w.check(&mut app, hidden, "an archived task leaves the task list");
    app.open(Route::Archive);
    w.see(&mut app, "Phone hello", 10);
    w.tap(&mut app, "Restore");
    app.core.handle().block_on(app.core.refresh());
    let back = w.wait(&mut app, Duration::from_secs(10), |a| a.tasks().iter().any(|r| r.id == target && !r.more.archived));
    w.check(&mut app, back, "restore brings the task back");
    app.open(Route::TaskMenu(target.clone()));
    w.tap(&mut app, "Delete");
    w.see(&mut app, "Delete this task?", 5);
    w.tap(&mut app, "Delete");
    app.core.handle().block_on(app.core.refresh());
    let gone = w.wait(&mut app, Duration::from_secs(10), |a| !a.tasks().iter().any(|r| r.id == target));
    w.check(&mut app, gone, "delete removes the task");

    app.open(Route::Home);
    app.open(Route::File(aurora.clone(), "notes.txt".into()));
    w.see(&mut app, "Buy milk", 10);
    w.tap(&mut app, "Edit");
    w.typ(&mut app, "", "Buy milk\nAnd bread\n");
    w.tap(&mut app, "Save");
    let saved = w.wait(&mut app, Duration::from_secs(10), |_| fs::read_to_string(format!("{aurora}/notes.txt")).is_ok_and(|t| t.contains("And bread")));
    w.check(&mut app, saved, "a saved file is written on the server");
    w.see(&mut app, "And bread", 5);
    app.open(Route::Changes(aurora.clone()));
    w.see(&mut app, "notes.txt", 10);
    app.open(Route::Commit(aurora.clone()));
    w.wait(&mut app, Duration::from_secs(15), |a| !screen_words(a).contains("Writing a message"));
    w.tap(&mut app, "Edit the message");
    w.typ(&mut app, "Title", "Add bread to the list");
    w.tap(&mut app, "Commit");
    let committed = w.wait(&mut app, Duration::from_secs(15), |_| git_log(&aurora).contains("Add bread to the list"));
    w.check(&mut app, committed, "commit makes a git commit");
    app.open(Route::Undo(ids["done"].clone()));
    if w.see(&mut app, "Go back", 10) {
        w.tap(&mut app, "Go back");
        w.tap(&mut app, "Go back");
        if screen_words(&app).contains("Replace them") {
            w.tap(&mut app, "Replace them");
        }
        let undone = w.wait(&mut app, Duration::from_secs(10), |_| !Path::new(&format!("{aurora}/notes/decided.md")).exists());
        w.check(&mut app, undone, "undo puts the files back");
    }

    app.open(Route::Home);
    app.open(Route::Chat("crew:scout".into()));
    w.typ(&mut app, "Message Scout", "Hi Scout, any news?");
    w.tap(&mut app, "Send");
    w.see(&mut app, "Hi Scout, any news?", 10);
    w.see(&mut app, "done:", 30);
    app.open(Route::Home);
    app.open(Route::Everyone);
    w.typ(&mut app, "Message everyone", "Standup in five");
    w.tap(&mut app, "Send");
    w.see(&mut app, "Standup in five", 10);

    app.open(Route::Home);
    app.open(Route::Tides);
    w.tap(&mut app, "Add");
    w.typ(&mut app, "Check the open pull requests", "Check the open pull requests");
    w.tap(&mut app, "Create Tide");
    app.open(Route::Home);
    app.open(Route::Tides);
    w.see(&mut app, "pull requests", 10);

    app.open(Route::Home);
    app.open(Route::Flock(None));
    w.tap(&mut app, "Give the Flock a goal");
    w.typ(&mut app, "Give the Flock a goal", "Make the card spring");
    w.tap(&mut app, "Start");
    w.see(&mut app, "Make the card spring", 15);

    app.open(Route::Home);
    app.open(Route::Colour);
    w.flip(&mut app, "Less motion");
    let less = app.style().less_motion;
    w.check(&mut app, less, "less motion turns on");
    app.open(Route::Home);
    app.open(Route::Runtime);
    w.see(&mut app, "Keep going", 10);
    let before = toggle(&app, "Keep going");
    w.flip(&mut app, "Keep going");
    let flipped = w.wait(&mut app, Duration::from_secs(5), |a| toggle(a, "Keep going") != before);
    let said = w.good.join(", ");
    w.check(&mut app, flipped, &format!("a server setting flips from {before:?} (toasts: {said})"));
    w.wait(&mut app, Duration::from_secs(5), |a| a.asking().is_empty());
    app.open(Route::Home);
    app.open(Route::Pet);
    w.see(&mut app, "is connected to this server", 10);
    w.flip(&mut app, "Show on your computer");
    let shown = w.wait(&mut app, Duration::from_secs(5), |a| toggle(a, "Show on your computer") == Some(true));
    w.check(&mut app, shown, "the pet switch is kept on the server");
    w.wait(&mut app, Duration::from_secs(5), |a| a.asking().is_empty());

    drop(app);
    let mut app = open_app(dir, phone);
    let less = app.style().less_motion;
    w.check(&mut app, less, "less motion is kept after the app starts again");
    let online = w.wait(&mut app, Duration::from_secs(15), |a| a.servers().iter().any(|s| s.line == Connection::Online));
    w.check(&mut app, online, "the app connects again after it starts");
    app.open(Route::Runtime);
    w.see(&mut app, "Keep going", 10);
    let kept = toggle(&app, "Keep going") != before;
    w.check(&mut app, kept, "the server setting is kept");

    app.open(Route::Home);
    app.open(Route::Write);
    w.typ(&mut app, "Tell Vouy", "Half a thought about");
    let typed = app.draft("new").text.clone();
    w.check(&mut app, typed == "Half a thought about", &format!("the draft holds what was typed, not {typed:?}"));
    rig.kill_server();
    let offline = w.wait(&mut app, Duration::from_secs(15), |a| a.servers().iter().all(|s| s.line != Connection::Online));
    w.check(&mut app, offline, "the app sees the server go away");
    app.open(Route::Home);
    w.wait(&mut app, Duration::from_secs(2), |_| false);
    let away = screen_words(&app);
    w.check(&mut app, away.contains("Reconnecting"), "home says it is reconnecting");
    rig.start();
    let again = w.wait(&mut app, Duration::from_secs(30), |a| a.servers().iter().any(|s| s.line == Connection::Online));
    w.check(&mut app, again, &format!("the app comes back when the server does (it showed {away:?})"));
    app.open(Route::Write);
    w.see(&mut app, "Half a thought about", 5);
    let _ = server;
    app
}

fn away(mut app: App, w: &mut Watch, rig: &mut Rig, phone: &Arc<Phone>, dir: &Path, list: &[Route], faults: &mut Vec<String>) -> App {
    let gone = |a: &mut App| a.servers().iter().all(|s| s.line != Connection::Online);
    rig.kill_server();
    for fresh in [false, true] {
        if fresh {
            drop(app);
            app = open_app(dir, phone);
        }
        if !w.wait(&mut app, Duration::from_secs(15), gone) {
            faults.push("the app does not see the server go away".into());
        }
        for route in list {
            app.open(Route::Home);
            w.take(app.settle(Duration::from_millis(20)));
            app.open(route.clone());
            w.wait(&mut app, Duration::from_secs(3), |a| a.asking().is_empty() && !spinning(a));
            let words = screen_words(&app);
            let what = if fresh { "opened with no server" } else { "after the server went away" };
            if spinning(&app) && !words.contains("Reconnecting") {
                faults.push(format!("{route:?} {what} still shows a spinner:\n{words}"));
            }
            let calm = words.contains("Nothing needs you right now") || words.contains("0 teammates") || words.contains("No tasks yet");
            if calm {
                faults.push(format!("{route:?} {what} says all is well when it can't know:\n{words}"));
            }
            if std::env::var("AWAY").is_ok() {
                eprintln!("== {what} {route:?} spin={}\n{}", spinning(&app), words.replace('\n', " | "));
            }
            app.refused();
            app.faults();
            w.seen.clear();
        }
    }
    app
}

fn toggle(app: &App, label: &str) -> Option<bool> {
    app.top_canvas()?.list().iter().find_map(|i| match i.kind {
        Kind::Toggle { on, .. } if i.label.contains(label) => Some(on),
        _ => None,
    })
}

fn git_log(dir: &str) -> String {
    Command::new("git").args(["log", "--oneline", "-5"]).current_dir(dir).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
}
