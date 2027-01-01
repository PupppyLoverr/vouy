use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::{Bytes, Message};

use crate::demo;
use crate::link::{self, Address, Line, Refused};
use crate::session::{Kind, Sending, Session};
use crate::view::{self, AskView, FileChange, OptionView, PlanStep, Row};

const PING: Duration = Duration::from_secs(25);
const SILENT: Duration = Duration::from_secs(50);
const PATIENCE: Duration = Duration::from_secs(190);
const BUSY: &str = "Too many requests at once.";
const CACHED: usize = 100;
const LIST_PAGES: usize = 4;
const LIVE: usize = 24;
const RETRY: [u64; 6] = [500, 1000, 2000, 4000, 8000, 15_000];
const OFFLINE: &str = "Not connected to your server.";
const SLOW: &str = "Your server is taking too long to answer.";
const LIST_PATIENCE: Duration = Duration::from_secs(15);
const ANSWER_LINE: Duration = Duration::from_secs(12);
const ANSWER_WAIT: Duration = Duration::from_secs(6);
const WAITS: &str = "Waits for your server";

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("{reason}")]
    Failed { reason: String },
}

pub type CoreResult<T> = Result<T, CoreError>;

impl From<String> for CoreError {
    fn from(reason: String) -> Self {
        Self::Failed { reason }
    }
}

impl From<&str> for CoreError {
    fn from(reason: &str) -> Self {
        Self::Failed { reason: reason.into() }
    }
}

pub trait KeyVault: Send + Sync {
    fn get(&self, server: String) -> Option<String>;
    fn set(&self, server: String, key: String) -> bool;
    fn remove(&self, server: String);
}

pub trait CoreListener: Send + Sync {
    fn servers_changed(&self);
    fn tasks_changed(&self);
    fn task_changed(&self, task: String);
    fn news(&self, server: String, area: String);
}

#[derive(Clone, Debug, PartialEq)]
pub enum Connection {
    Connecting,
    Online,
    Offline,
    Refused { reason: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkView {
    pub place: String,
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServerView {
    pub id: String,
    pub name: String,
    pub place: String,
    pub provider: Option<String>,
    pub line: Connection,
    pub folders: Vec<String>,
    pub demo: bool,
    pub agreed: bool,
    pub listed: bool,
    pub trouble: Option<String>,
}

pub type Stamp = (u64, usize, TaskState, Vec<String>, Option<String>);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum TaskState {
    Idle,
    Working,
    Waiting,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskRow {
    pub id: String,
    pub server: String,
    pub title: String,
    pub cwd: String,
    pub project: String,
    pub state: TaskState,
    pub detail: Option<String>,
    pub updated: Option<i64>,
    pub more: RowMore,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RowMore {
    pub pinned: bool,
    pub archived: bool,
    pub question: bool,
    pub started: Option<i64>,
    pub files: Option<u32>,
    pub added: Option<u32>,
    pub removed: Option<u32>,
    pub why: Option<String>,
    pub doing: Option<String>,
    pub from: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandView {
    pub name: String,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct TaskView {
    pub id: String,
    pub title: String,
    pub project: String,
    pub server: String,
    pub state: TaskState,
    pub rev: u64,
    pub order: Vec<i64>,
    pub changed: Vec<Row>,
    pub asks: Vec<AskView>,
    pub options: Vec<OptionView>,
    pub commands: Vec<CommandView>,
    pub plan: Vec<PlanStep>,
    pub context: Option<u8>,
    pub added: u32,
    pub removed: u32,
    pub older: bool,
    pub opening: bool,
    pub online: bool,
    pub note: Option<String>,
}

#[derive(Clone)]
pub struct Picture {
    pub mime: String,
    pub data: Vec<u8>,
}

#[derive(Clone)]
pub struct Pick {
    pub option: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answered {
    Sent,
    Late(Option<String>),
}

#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    id: String,
    url: String,
    name: String,
    provider: Option<String>,
    #[serde(default)]
    agreed: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Listed {
    session: String,
    title: Option<String>,
    cwd: String,
    state: TaskState,
    detail: Option<String>,
    updated: Option<i64>,
    #[serde(default)]
    more: RowMore,
}

#[derive(Default, Serialize, Deserialize)]
struct Shelf {
    rows: Vec<Listed>,
    folders: Vec<String>,
    work: String,
    options: Value,
    #[serde(default)]
    queued: Vec<Listed>,
    #[serde(skip)]
    listed: bool,
    #[serde(skip)]
    trouble: Option<String>,
}

enum Waits {
    Reply(oneshot::Sender<Result<Value, String>>),
    Open(Arc<Task>),
    Prompt(Arc<Task>, String),
}

pub(crate) struct Server {
    saved: Mutex<Saved>,
    line: Mutex<Connection>,
    to: Mutex<Option<mpsc::UnboundedSender<String>>>,
    waits: Mutex<HashMap<u64, Waits>>,
    next: Mutex<u64>,
    shelf: Mutex<Shelf>,
    wake: Notify,
    hang_up: Notify,
    gone: Mutex<bool>,
    told: Mutex<(u64, HashMap<String, u64>)>,
    errands: Mutex<u32>,
}

struct Errand {
    server: Arc<Server>,
    inner: Weak<Inner>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Out {
    key: String,
    blocks: Value,
    tried: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Data {
    cwd: String,
    sid: Option<String>,
    run: Option<String>,
    seq: u64,
    cursor: Value,
    state: TaskState,
    session: Session,
    #[serde(skip)]
    fresh: Option<(Session, u64)>,
    #[serde(skip)]
    asks: BTreeMap<String, Value>,
    #[serde(default)]
    outbox: Vec<Out>,
    #[serde(default)]
    failed: Vec<Out>,
    #[serde(default)]
    picks: Vec<(String, String)>,
    #[serde(skip)]
    attached: bool,
    #[serde(skip)]
    opening: bool,
    #[serde(skip)]
    watched: u32,
    #[serde(skip)]
    counts: HashMap<i64, (u64, u32, u32)>,
    #[serde(skip)]
    note: Option<String>,
    #[serde(skip)]
    grown: Option<(i64, crate::markdown::Grown)>,
}

pub struct Task {
    id: String,
    server: Arc<Server>,
    inner: Weak<Inner>,
    data: Mutex<Data>,
}

struct Inner {
    dir: PathBuf,
    vault: Arc<dyn KeyVault>,
    listener: Arc<dyn CoreListener>,
    servers: Mutex<Vec<Arc<Server>>>,
    tasks: Mutex<HashMap<String, Arc<Task>>>,
    away: Mutex<bool>,
    rt: tokio::runtime::Handle,
    calls: Mutex<Vec<String>>,
    doors: Mutex<crate::door::Doors>,
}

pub struct Core {
    inner: Arc<Inner>,
    _rt: tokio::runtime::Runtime,
    told: Arc<Told>,
    rows: Mutex<(u64, Arc<[TaskRow]>)>,
}

struct Told {
    ears: Arc<dyn CoreListener>,
    rev: AtomicU64,
}

impl CoreListener for Told {
    fn servers_changed(&self) {
        self.rev.fetch_add(1, Ordering::AcqRel);
        self.ears.servers_changed();
    }

    fn tasks_changed(&self) {
        self.rev.fetch_add(1, Ordering::AcqRel);
        self.ears.tasks_changed();
    }

    fn task_changed(&self, task: String) {
        self.ears.task_changed(task);
    }

    fn news(&self, server: String, area: String) {
        self.ears.news(server, area);
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

static SHIFT: AtomicI64 = AtomicI64::new(0);
static STILL: AtomicI64 = AtomicI64::new(0);

fn real_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn now() -> i64 {
    match STILL.load(Ordering::Relaxed) {
        0 => real_now() + SHIFT.load(Ordering::Relaxed),
        still => still,
    }
}

pub fn day_stands_still() -> bool {
    STILL.load(Ordering::Relaxed) != 0
}

pub fn play_day(at: Option<i64>, still: bool) {
    SHIFT.store(at.map_or(0, |at| at - real_now()), Ordering::Relaxed);
    STILL.store(at.filter(|_| still).unwrap_or(0), Ordering::Relaxed);
}

fn epoch(iso: &str) -> Option<i64> {
    let n = |a: usize, b: usize| iso.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}

fn random() -> String {
    let mut raw = [0u8; 16];
    let _ = getrandom::fill(&mut raw);
    URL_SAFE_NO_PAD.encode(raw)
}

fn state_of(v: &Value) -> TaskState {
    match v.as_str() {
        Some("working") => TaskState::Working,
        Some("waiting") => TaskState::Waiting,
        Some("failed") => TaskState::Failed,
        _ => TaskState::Idle,
    }
}

fn write(path: &Path, value: &impl Serialize) {
    let Ok(bytes) = serde_json::to_vec(value) else { return };
    let new = path.with_extension("new");
    if std::fs::write(&new, bytes).is_ok() {
        let _ = std::fs::rename(&new, path);
    }
}

fn read<T: for<'a> Deserialize<'a>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

impl Server {
    fn new(saved: Saved, shelf: Shelf) -> Arc<Self> {
        Arc::new(Self {
            saved: Mutex::new(saved),
            line: Mutex::new(Connection::Connecting),
            to: Mutex::default(),
            waits: Mutex::default(),
            next: Mutex::new(0),
            shelf: Mutex::new(shelf),
            wake: Notify::new(),
            hang_up: Notify::new(),
            gone: Mutex::new(false),
            told: Mutex::default(),
            errands: Mutex::new(0),
        })
    }

    fn busy(&self) -> bool {
        *lock(&self.errands) > 0
    }

    fn id(&self) -> String {
        lock(&self.saved).id.clone()
    }

    fn online(&self) -> bool {
        *lock(&self.line) == Connection::Online
    }

    fn send(&self, mut ask: Value, waits: Waits) -> Result<(), String> {
        let id = {
            let mut n = lock(&self.next);
            *n += 1;
            *n
        };
        ask["id"] = json!(id);
        lock(&self.waits).insert(id, waits);
        let sent = lock(&self.to).as_ref().is_some_and(|t| t.send(ask.to_string()).is_ok());
        if !sent {
            lock(&self.waits).remove(&id);
            return Err(OFFLINE.into());
        }
        Ok(())
    }

    async fn call(&self, ask: Value) -> Result<Value, String> {
        let (tx, rx) = oneshot::channel();
        self.send(ask, Waits::Reply(tx))?;
        rx.await.unwrap_or_else(|_| Err(OFFLINE.into()))
    }

    fn view(&self) -> ServerView {
        let (saved, shelf) = (lock(&self.saved), lock(&self.shelf));
        ServerView {
            id: saved.id.clone(),
            name: saved.name.clone(),
            place: Address::read(&saved.url).map(|a| a.place()).unwrap_or_default(),
            provider: saved.provider.clone(),
            line: lock(&self.line).clone(),
            folders: shelf.folders.iter().map(|f| format!("{}/{f}", shelf.work.trim_end_matches('/'))).collect(),
            demo: saved.id == demo::ID,
            agreed: saved.agreed,
            listed: shelf.listed || !shelf.rows.is_empty(),
            trouble: shelf.trouble.clone(),
        }
    }
}

impl Errand {
    fn new(inner: &Arc<Inner>, server: Arc<Server>) -> Self {
        *lock(&server.errands) += 1;
        server.wake.notify_one();
        Self { server, inner: Arc::downgrade(inner) }
    }

    async fn line(&self) -> bool {
        let end = Instant::now() + ANSWER_LINE;
        while !self.server.online() {
            if Instant::now() > end || *lock(&self.server.gone) {
                return false;
            }
            sleep(Duration::from_millis(100)).await;
        }
        true
    }
}

impl Drop for Errand {
    fn drop(&mut self) {
        let left = {
            let mut n = lock(&self.server.errands);
            *n = n.saturating_sub(1);
            *n
        };
        let away = self.inner.upgrade().is_some_and(|i| *lock(&i.away));
        if left == 0 && away && self.server.online() && self.server.id() != demo::ID {
            self.server.hang_up.notify_one();
        }
    }
}

impl RowMore {
    fn keep(&mut self, said: &Value, old: &RowMore) {
        let new = |k: &str| said.get(k).is_some();
        if !new("pinned") {
            self.pinned = old.pinned;
        }
        if !new("archived") {
            self.archived = old.archived;
        }
        if !new("files") {
            (self.files, self.added, self.removed) = (old.files, old.added, old.removed);
        }
        if !new("from") {
            self.from = old.from.clone();
        }
        self.started = self.started.or(old.started);
    }
}

fn small(v: &Value) -> Option<u32> {
    v.as_u64().and_then(|n| n.try_into().ok())
}

fn words(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn newest(paged: Vec<Listed>, kept: &[Listed], told: &HashMap<String, u64>, since: u64) -> Vec<Listed> {
    let fresh: Vec<&Listed> = kept.iter().filter(|r| told.get(&r.session).is_some_and(|at| *at > since)).collect();
    let mut rows: Vec<Listed> = fresh.iter().map(|r| (*r).clone()).collect();
    rows.extend(paged.into_iter().filter(|r| !fresh.iter().any(|f| f.session == r.session)));
    rows
}

fn listed(v: &Value) -> Option<Listed> {
    let ask = (!v["ask"].is_null()).then(|| view::ask("", &json!({"toolCall": v["ask"], "options": []})));
    let why = words(&v["why"]);
    let changed = small(&v["added"]).unwrap_or(0) + small(&v["removed"]).unwrap_or(0) > 0;
    let state = match state_of(&v["state"]) {
        TaskState::Idle if why.is_some() => TaskState::Failed,
        s => s,
    };
    Some(Listed {
        session: v["session"].as_str()?.into(),
        title: v["title"].as_str().map(crate::session::visible).filter(|t| !t.is_empty()).map(str::to_string),
        cwd: v["cwd"].as_str().unwrap_or_default().into(),
        state,
        detail: ask.map(|a| a.detail),
        updated: v["epoch"].as_i64().or_else(|| epoch(v["updated"].as_str()?)),
        more: RowMore {
            pinned: v["pinned"] == true,
            archived: v["archived"] == true,
            question: v["question"] == true || v["ask"]["kind"] == "question",
            started: v["started"].as_i64(),
            files: small(&v["files"]),
            added: small(&v["added"]).filter(|_| changed),
            removed: small(&v["removed"]).filter(|_| changed),
            why,
            doing: words(&v["doing"]),
            from: words(&v["from"]),
        },
    })
}

impl Inner {
    fn server(&self, id: &str) -> Option<Arc<Server>> {
        lock(&self.servers).iter().find(|s| s.id() == id).cloned()
    }

    fn save_servers(&self) {
        let all: Vec<Saved> = lock(&self.servers).iter().map(|s| lock(&s.saved).clone()).filter(|s| s.id != demo::ID).collect();
        write(&self.dir.join("servers.json"), &all);
    }

    fn save_shelf(&self, server: &Server) {
        let id = server.id();
        let gone = lock(&server.gone);
        if id != demo::ID && !*gone {
            write(&self.dir.join(format!("shelf-{id}.json")), &*lock(&server.shelf));
        }
    }

    fn tasks_of(&self, server: &Arc<Server>) -> Vec<Arc<Task>> {
        lock(&self.tasks).values().filter(|t| Arc::ptr_eq(&t.server, server)).cloned().collect()
    }

    fn task_file(&self, server: &str, session: &str) -> PathBuf {
        self.dir.join("tasks").join(format!("{}.json", URL_SAFE_NO_PAD.encode(Sha256::digest(format!("{server}/{session}")))))
    }

    fn start(self: &Arc<Self>, server: Arc<Server>) {
        let inner = Arc::downgrade(self);
        self.rt.spawn(async move { keep(inner, server).await });
    }

    fn set_line(&self, server: &Server, line: Connection) {
        *lock(&server.line) = line;
        self.listener.servers_changed();
    }

    async fn refresh(&self, server: &Arc<Server>) {
        let got = timeout(LIST_PATIENCE, self.gather(server)).await.unwrap_or_else(|_| Err(SLOW.into()));
        {
            let mut shelf = lock(&server.shelf);
            shelf.listed |= got.is_ok();
            shelf.trouble = got.err();
        }
        self.listener.tasks_changed();
        self.listener.servers_changed();
    }

    async fn gather(&self, server: &Arc<Server>) -> Result<(), String> {
        let since = lock(&server.told).0;
        let (folders, first) = tokio::join!(server.call(json!({"op": "folders"})), server.call(json!({"op": "list", "cursor": null})));
        let folders = folders?;
        {
            let mut shelf = lock(&server.shelf);
            shelf.work = folders["work"].as_str().unwrap_or_default().into();
            shelf.folders = folders["folders"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_string)).collect();
        }
        let (mut rows, mut cursor, mut first) = (Vec::<Listed>::new(), Value::Null, Some(first));
        for _ in 0..LIST_PAGES {
            let page = match first.take() {
                Some(got) => got?,
                None => server.call(json!({"op": "list", "cursor": cursor})).await?,
            };
            for row in page["sessions"].as_array().into_iter().flatten().filter_map(listed) {
                if !rows.iter().any(|r| r.session == row.session) {
                    rows.push(row);
                }
            }
            cursor = page["next"].clone();
            if cursor.is_null() {
                break;
            }
        }
        {
            let mut shelf = lock(&server.shelf);
            let mut told = lock(&server.told);
            shelf.rows = newest(rows, &shelf.rows, &told.1, since);
            told.1.retain(|_, at| *at > since);
        }
        self.save_shelf(server);
        Ok(())
    }

    fn heard(self: &Arc<Self>, server: &Arc<Server>, v: Value) {
        if let Some(id) = v["id"].as_u64() {
            let waits = lock(&server.waits).remove(&id);
            let answer = match v["error"].as_str() {
                Some(e) => Err(e.to_string()),
                None => Ok(v["ok"].clone()),
            };
            return match waits {
                Some(Waits::Reply(tx)) => {
                    let _ = tx.send(answer);
                }
                Some(Waits::Open(task)) => task.opened(answer),
                Some(Waits::Prompt(task, key)) => task.prompted(&key, answer),
                None => {}
            };
        }
        if let Some(area) = v["news"].as_str() {
            return self.listener.news(server.id(), area.into());
        }
        if !v["list"].is_null() {
            if let Some(mut row) = listed(&v["list"]) {
                let mut shelf = lock(&server.shelf);
                row.updated = row.updated.or(Some(now()));
                if let Some(old) = shelf.rows.iter().find(|r| r.session == row.session) {
                    row.more.keep(&v["list"], &old.more);
                }
                let mut told = lock(&server.told);
                told.0 += 1;
                let at = told.0;
                told.1.insert(row.session.clone(), at);
                drop(told);
                shelf.rows.retain(|r| r.session != row.session);
                shelf.rows.insert(0, row);
            }
            return self.listener.tasks_changed();
        }
        if let Some(run) = v["run"].as_str() {
            let task = self.tasks_of(server).into_iter().find(|t| lock(&t.data).run.as_deref() == Some(run));
            if let Some(task) = task {
                task.heard(&v);
            }
        }
    }

    fn lost(&self, server: &Arc<Server>) {
        lock(&server.to).take();
        let waits: Vec<Waits> = lock(&server.waits).drain().map(|w| w.1).collect();
        drop(waits);
        for task in self.tasks_of(server) {
            let mut d = lock(&task.data);
            d.attached = false;
            d.opening = false;
            d.asks.clear();
            drop(d);
            self.listener.task_changed(task.id.clone());
        }
    }

    fn task(self: &Arc<Self>, server: &Arc<Server>, session: &str, cwd: &str) -> Arc<Task> {
        let same = |t: &&Arc<Task>| Arc::ptr_eq(&t.server, server) && lock(&t.data).sid.as_deref() == Some(session);
        let mut tasks = lock(&self.tasks);
        if let Some(t) = tasks.values().find(same) {
            return t.clone();
        }
        let id = format!("{}/{session}", server.id());
        let data = read::<Data>(&self.task_file(&server.id(), session)).map(Data::loaded).unwrap_or_else(|| Data::new(cwd, Some(session.into())));
        let task = Arc::new(Task { id: id.clone(), server: server.clone(), inner: Arc::downgrade(self), data: Mutex::new(data) });
        if tasks.len() >= LIVE {
            let idle: Vec<String> = tasks.iter().filter(|(_, t)| Arc::strong_count(t) == 1 && t.idle()).map(|(k, _)| k.clone()).collect();
            for k in idle.into_iter().take(tasks.len() + 1 - LIVE) {
                tasks.remove(&k);
            }
        }
        tasks.insert(id, task.clone());
        task
    }

    fn attach_all(&self, server: &Arc<Server>) {
        let away = *lock(&self.away);
        for task in self.tasks_of(server) {
            if !(away && task.unborn()) {
                task.attach();
            }
        }
    }

    fn requeue(self: &Arc<Self>, server: &Arc<Server>) {
        let id = server.id();
        let rows = std::mem::take(&mut lock(&server.shelf).queued);
        let mut kept = Vec::new();
        for row in rows {
            let Some(data) = read::<Data>(&self.task_file(&id, &row.session)).map(Data::loaded) else { continue };
            let key = format!("{id}/{}", row.session);
            let task = Arc::new(Task { id: key.clone(), server: server.clone(), inner: Arc::downgrade(self), data: Mutex::new(data) });
            lock(&self.tasks).insert(key, task);
            kept.push(row);
        }
        lock(&server.shelf).queued = kept;
    }

    fn unqueue(&self, server: &Arc<Server>, session: &str) {
        let id = server.id();
        lock(&server.shelf).queued.retain(|r| r.session != session);
        if let Some(task) = lock(&self.tasks).remove(&format!("{id}/{session}")) {
            let mut d = lock(&task.data);
            d.outbox.clear();
            d.failed.clear();
        }
        let _ = std::fs::remove_file(self.task_file(&id, session));
        self.save_shelf(server);
        self.listener.tasks_changed();
    }

    fn became(&self, server: &Arc<Server>, session: &str, sid: &str) {
        let id = server.id();
        {
            let mut shelf = lock(&server.shelf);
            let Some(at) = shelf.queued.iter().position(|r| r.session == session) else { return };
            let mut row = shelf.queued.remove(at);
            row.session = sid.into();
            row.more.doing = None;
            if !shelf.rows.iter().any(|r| r.session == sid) {
                shelf.rows.insert(0, row);
            }
            let mut told = lock(&server.told);
            told.0 += 1;
            let at = told.0;
            told.1.insert(sid.into(), at);
        }
        self.save_shelf(server);
        let _ = std::fs::remove_file(self.task_file(&id, session));
        self.listener.tasks_changed();
    }

    fn trim(&self) {
        let queued: Vec<PathBuf> = lock(&self.servers).iter().flat_map(|s| lock(&s.shelf).queued.iter().map(|r| self.task_file(&s.id(), &r.session)).collect::<Vec<_>>()).collect();
        let mut files: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(self.dir.join("tasks")).into_iter().flatten().flatten()
            .filter(|e| !queued.contains(&e.path()))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        files.sort();
        let extra = files.len().saturating_sub(CACHED);
        for (_, path) in files.into_iter().take(extra) {
            let _ = std::fs::remove_file(path);
        }
    }
}

type Wire = (mpsc::UnboundedSender<String>, mpsc::UnboundedReceiver<Value>);

fn pump(ws: Line) -> Wire {
    let (to, mut out) = mpsc::unbounded_channel::<String>();
    let (into, from) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        let (mut sink, mut stream) = ws.split();
        let mut heard = Instant::now();
        let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + PING, PING);
        loop {
            tokio::select! {
                line = out.recv() => match line {
                    Some(line) => if !matches!(timeout(SILENT, sink.send(Message::text(line))).await, Ok(Ok(()))) { break },
                    None => {
                        let _ = timeout(Duration::from_secs(1), sink.close()).await;
                        break;
                    }
                },
                got = stream.next() => match got {
                    Some(Ok(Message::Text(t))) => {
                        heard = Instant::now();
                        if let Ok(v) = serde_json::from_str(&t) && into.send(v).is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => heard = Instant::now(),
                },
                _ = ping.tick() => if heard.elapsed() > SILENT || sink.send(Message::Ping(Bytes::new())).await.is_err() { break },
            }
        }
    });
    (to, from)
}

async fn dial(inner: &Weak<Inner>, server: &Arc<Server>) -> Result<(Wire, Value), Refused> {
    let saved = lock(&server.saved).clone();
    if saved.id == demo::ID {
        let ((to, out), (into, from)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
        tokio::spawn(demo::serve(out, into));
        return Ok(((to, from), json!({"name": saved.name, "provider": null})));
    }
    let key = inner.upgrade().and_then(|i| i.vault.get(saved.id.clone())).ok_or_else(|| Refused::No("The key for this server is not on this phone. Connect with a new link.".into()))?;
    let to = Address::read(&saved.url).map_err(Refused::No)?;
    let (ws, hello) = link::open(&to, json!({"do": "hub", "v": 1, "key": key})).await?;
    Ok((pump(ws), hello))
}

async fn keep(inner: Weak<Inner>, server: Arc<Server>) {
    let mut tries = 0;
    loop {
        let Some(core) = inner.upgrade() else { return };
        if *lock(&server.gone) {
            return;
        }
        if *lock(&core.away) && !server.busy() {
            drop(core);
            server.wake.notified().await;
            continue;
        }
        core.set_line(&server, Connection::Connecting);
        drop(core);
        let got = dial(&inner, &server).await;
        let Some(mut core) = inner.upgrade() else { return };
        if *lock(&server.gone) {
            return;
        }
        let mut wait = RETRY[tries.min(RETRY.len() - 1)];
        match got {
            Ok(_) if *lock(&core.away) && !server.busy() && server.id() != demo::ID => {
                core.set_line(&server, Connection::Offline);
                continue;
            }
            Ok(((to, mut from), hello)) => {
                tries = 0;
                {
                    let mut saved = lock(&server.saved);
                    let name = crate::safe::name(hello["name"].as_str().unwrap_or_default(), "");
                    if !name.is_empty() {
                        saved.name = name;
                    }
                    saved.provider = hello["provider"].as_str().map(|p| crate::safe::name(p, "")).filter(|p| !p.is_empty());
                }
                core.save_servers();
                *lock(&server.to) = Some(to);
                core.set_line(&server, Connection::Online);
                let (c, s) = (core.clone(), server.clone());
                tokio::spawn(async move { c.refresh(&s).await });
                core.attach_all(&server);
                drop(core);
                let mut cut = None;
                loop {
                    tokio::select! {
                        v = from.recv() => match v {
                            Some(v) => {
                                let Some(core) = inner.upgrade() else { return };
                                if let Some(why) = v["cut"].as_str() {
                                    cut = Some(why.to_string());
                                    break;
                                }
                                core.heard(&server, v);
                            }
                            None => break,
                        },
                        _ = server.hang_up.notified() => break,
                    }
                }
                let Some(again) = inner.upgrade() else { return };
                core = again;
                core.lost(&server);
                core.set_line(&server, cut.map_or(Connection::Offline, |reason| Connection::Refused { reason }));
                wait = 300;
            }
            Err(Refused::Away(_)) => {
                tries += 1;
                core.set_line(&server, Connection::Offline);
            }
            Err(Refused::No(reason)) => {
                tries += 1;
                wait = 60_000;
                core.set_line(&server, Connection::Refused { reason });
            }
        }
        drop(core);
        tokio::select! { _ = sleep(Duration::from_millis(wait)) => {}, _ = server.wake.notified() => tries = 0 }
    }
}

impl Data {
    fn new(cwd: &str, sid: Option<String>) -> Self {
        Self {
            cwd: cwd.into(),
            sid,
            run: None,
            seq: 0,
            cursor: Value::Null,
            state: TaskState::Idle,
            session: Session::default(),
            fresh: None,
            asks: BTreeMap::new(),
            outbox: Vec::new(),
            failed: Vec::new(),
            picks: Vec::new(),
            attached: false,
            opening: false,
            watched: 0,
            counts: HashMap::new(),
            note: None,
            grown: None,
        }
    }

    fn loaded(mut self) -> Self {
        let stuck: Vec<String> = self.session.items.iter().filter_map(|i| match &i.kind {
            Kind::User { key: Some(k), sending: Sending::Waiting, .. } if !self.outbox.iter().any(|o| o.key == *k) => Some(k.clone()),
            _ => None,
        }).collect();
        stuck.iter().for_each(|k| self.session.mark(k, Sending::Failed));
        self
    }

    fn fail(&mut self, out: Out, why: Option<String>) {
        self.session.mark(&out.key, Sending::Failed);
        if let Some((fresh, _)) = &mut self.fresh {
            fresh.mark(&out.key, Sending::Failed);
        }
        self.failed.retain(|o| o.key != out.key);
        self.failed.push(out);
        if self.failed.len() > 20 {
            self.failed.remove(0);
        }
        if why.is_some() {
            self.note = why;
        }
    }

    fn forget(&mut self, key: &str) {
        self.outbox.retain(|o| o.key != key);
        self.failed.retain(|o| o.key != key);
        self.session.forget(key);
        if let Some((fresh, _)) = &mut self.fresh {
            fresh.forget(key);
        }
    }

    fn now(&mut self) -> &mut Session {
        match &mut self.fresh {
            Some((s, _)) => s,
            None => &mut self.session,
        }
    }

    fn caught_up(&mut self) {
        if self.fresh.as_ref().is_some_and(|f| self.seq >= f.1)
            && let Some((s, _)) = self.fresh.take()
        {
            self.session = s;
            self.counts.clear();
        }
    }
}

async fn patient<F: Future<Output = Result<Value, String>>>(mut ask: impl FnMut() -> F) -> Result<Value, String> {
    for wait in [250, 500, 1000, 2000, 4000] {
        match ask().await {
            Err(why) if why.starts_with(BUSY) => tokio::time::sleep(Duration::from_millis(wait)).await,
            got => return got,
        }
    }
    ask().await
}

impl Task {
    fn tell(&self) {
        if let Some(inner) = self.inner.upgrade() {
            inner.listener.task_changed(self.id.clone());
        }
    }

    fn attach(self: &Arc<Self>) {
        let ask = {
            let mut d = lock(&self.data);
            let busy = !d.outbox.is_empty() || d.session.items.iter().any(|i| i.waits());
            if d.attached || d.opening || (d.watched == 0 && !busy) || !self.server.online() {
                return;
            }
            d.opening = true;
            match &d.sid {
                Some(sid) => json!({"op": "open", "session": sid, "cwd": d.cwd, "run": d.run, "after": d.seq}),
                None => json!({"op": "new", "cwd": d.cwd}),
            }
        };
        if self.server.send(ask, Waits::Open(self.clone())).is_err() {
            lock(&self.data).opening = false;
        }
        self.tell();
    }

    fn opened(self: &Arc<Self>, answer: Result<Value, String>) {
        let mut d = lock(&self.data);
        d.opening = false;
        let v = match answer {
            Ok(v) => v,
            Err(e) => {
                for out in std::mem::take(&mut d.outbox) {
                    d.fail(out, None);
                }
                d.note = Some(e.clone());
                drop(d);
                self.waits(Some(e));
                return self.tell();
            }
        };
        d.note = None;
        d.attached = true;
        d.sid = v["session"].as_str().map(str::to_string);
        d.run = v["run"].as_str().map(str::to_string);
        d.cursor = v["cursor"].clone();
        d.state = state_of(&v["state"]);
        if v["reset"] == true {
            d.seq = 0;
            let fresh = d.session.fresh();
            d.fresh = Some((fresh, v["upto"].as_u64().unwrap_or(0)));
        }
        let busy = matches!(d.state, TaskState::Working | TaskState::Waiting);
        let s = d.now();
        s.running = busy;
        if let Some(t) = v["title"].as_str().map(crate::session::visible).filter(|t| !t.is_empty()) {
            s.title = Some(t.into());
        }
        s.set_options(&v["options"]);
        s.commands(&v["commands"]);
        d.caught_up();
        let picks = std::mem::take(&mut d.picks);
        let run = d.run.clone();
        drop(d);
        if v["options"].is_array() {
            lock(&self.server.shelf).options = v["options"].clone();
        }
        if let (Some(session), Some(sid), Some(inner)) = (self.queued(), v["session"].as_str(), self.inner.upgrade()) {
            self.save();
            inner.became(&self.server, session, sid);
        }
        for (config, value) in picks {
            let (tx, _) = oneshot::channel();
            let _ = self.server.send(json!({"op": "option", "run": run, "config": config, "value": value}), Waits::Reply(tx));
        }
        self.flush();
        self.tell();
    }

    fn flush(self: &Arc<Self>) {
        let ready: Vec<Value> = {
            let mut d = lock(&self.data);
            if !d.attached {
                return;
            }
            let run = d.run.clone();
            let (go, lost): (Vec<Out>, Vec<Out>) = std::mem::take(&mut d.outbox).into_iter().partition(|o| o.tried.is_none() || o.tried == run);
            for o in lost {
                d.fail(o, None);
            }
            d.outbox = go;
            d.outbox.iter_mut().for_each(|o| o.tried = run.clone());
            d.outbox.iter().map(|o| json!({"op": "prompt", "run": run, "key": o.key, "prompt": o.blocks})).collect()
        };
        if !ready.is_empty() {
            self.save();
        }
        for ask in ready {
            let key = ask["key"].as_str().unwrap_or_default().to_string();
            let _ = self.server.send(ask, Waits::Prompt(self.clone(), key));
        }
    }

    fn prompted(&self, key: &str, answer: Result<Value, String>) {
        let mut d = lock(&self.data);
        let out = d.outbox.iter().position(|o| o.key == key).map(|at| d.outbox.remove(at));
        match answer {
            Ok(_) => {
                d.failed.retain(|o| o.key != key);
                d.session.mark(key, Sending::Sent);
                d.now().mark(key, Sending::Sent);
            }
            Err(e) => {
                let blocks = out.map_or_else(|| Value::Array(vec![]), |o| o.blocks);
                d.fail(Out { key: key.into(), blocks, tried: None }, Some(e));
            }
        }
        drop(d);
        self.save();
        self.tell();
    }

    fn heard(&self, v: &Value) {
        let mut d = lock(&self.data);
        let mut keep = false;
        if let Some(seq) = v["seq"].as_u64() {
            if seq <= d.seq {
                return;
            }
            d.seq = seq;
            d.now().apply(&v["msg"]["update"]);
            d.caught_up();
        } else if let Some(turn) = v["turn"].as_str() {
            let start = turn == "start";
            let failed = v["error"].as_str().map(str::to_string);
            d.state = if start { TaskState::Working } else if failed.is_some() { TaskState::Failed } else { TaskState::Idle };
            let s = d.now();
            if start {
                s.start_turn();
            } else {
                s.end_turn();
                keep = true;
            }
            if let Some(e) = failed {
                s.error(&e);
            }
        } else if let Some(ask) = v["ask"].as_str() {
            if v["open"] == true {
                d.asks.insert(ask.into(), v["msg"].clone());
                d.state = TaskState::Waiting;
            } else {
                d.asks.remove(ask);
                if d.asks.is_empty() && d.state == TaskState::Waiting {
                    d.state = TaskState::Working;
                }
            }
        } else if v["options"].is_array() {
            d.now().set_options(&v["options"]);
            lock(&self.server.shelf).options = v["options"].clone();
        } else if v["over"] == true {
            d.attached = false;
            d.asks.clear();
            if d.now().running {
                let why = v["error"].as_str().filter(|e| !e.is_empty()).unwrap_or("The engine stopped.").to_string();
                d.now().end_turn();
                d.now().error(&why);
                d.state = TaskState::Failed;
            }
        } else if let Some(key) = v["dropped"].as_str() {
            d.fail(Out { key: key.into(), blocks: Value::Array(vec![]), tried: None }, None);
            keep = true;
        } else if let Some(e) = v["error"].as_str() {
            d.note = Some(e.into());
        }
        drop(d);
        if keep {
            self.save();
        }
        self.tell();
    }

    fn save(&self) {
        let Some(inner) = self.inner.upgrade() else { return };
        let gone = lock(&self.server.gone);
        if self.server.id() == demo::ID || *gone {
            return;
        }
        let kept = self.queued().filter(|s| lock(&self.server.shelf).queued.iter().any(|r| r.session == *s));
        let mut d = lock(&self.data);
        let Some(sid) = d.sid.as_deref().or(kept) else { return };
        let file = inner.task_file(&self.server.id(), sid);
        if d.fresh.is_none() {
            return write(&file, &*d);
        }
        let at = (d.run.take(), std::mem::take(&mut d.seq), d.cursor.take());
        write(&file, &*d);
        (d.run, d.seq, d.cursor) = at;
    }

    fn queued(&self) -> Option<&str> {
        self.id.split_once('/').map(|(_, s)| s).filter(|s| s.starts_with("new-"))
    }

    fn unborn(&self) -> bool {
        self.queued().is_some() && lock(&self.data).sid.is_none()
    }

    fn waits(&self, failed: Option<String>) {
        let (Some(session), Some(inner)) = (self.queued(), self.inner.upgrade()) else { return };
        if lock(&self.data).sid.is_some() {
            return;
        }
        {
            let mut shelf = lock(&self.server.shelf);
            let Some(row) = shelf.queued.iter_mut().find(|r| r.session == session) else { return };
            row.state = if failed.is_some() { TaskState::Failed } else { TaskState::Working };
            row.more.doing = failed.is_none().then(|| WAITS.into());
            row.more.why = failed;
        }
        self.save();
        inner.save_shelf(&self.server);
        inner.listener.tasks_changed();
    }

    fn sent(&self, key: &str) -> Option<Result<(), String>> {
        let d = lock(&self.data);
        if d.failed.iter().any(|o| o.key == key) {
            return Some(Err(d.note.clone().unwrap_or_else(|| OFFLINE.into())));
        }
        (!d.outbox.iter().any(|o| o.key == key)).then_some(Ok(()))
    }

    fn run(&self) -> Result<String, String> {
        let d = lock(&self.data);
        d.run.clone().filter(|_| d.attached).ok_or_else(|| OFFLINE.to_string())
    }

    async fn ask(self: &Arc<Self>, ask: Value) -> CoreResult<Value> {
        let (tx, rx) = oneshot::channel();
        self.server.send(ask, Waits::Reply(tx))?;
        Ok(rx.await.unwrap_or_else(|_| Err("The connection dropped. Try again.".into()))?)
    }
}

fn blocks(text: &str, pictures: &[Picture]) -> Value {
    let mut all: Vec<Value> = pictures.iter().map(|p| json!({"type": "image", "mimeType": p.mime, "data": STANDARD.encode(&p.data)})).collect();
    if !text.trim().is_empty() {
        all.push(json!({"type": "text", "text": text}));
    }
    Value::Array(all)
}

impl Task {
    pub fn id(&self) -> String {
        self.id.clone()
    }

    fn idle(&self) -> bool {
        let d = lock(&self.data);
        self.server.id() != demo::ID && d.watched == 0 && !d.attached && !d.opening && d.outbox.is_empty() && d.fresh.is_none() && !d.session.running && d.sid.as_deref().is_some_and(|sid| self.id.ends_with(&format!("/{sid}")))
    }

    #[cfg(test)]
    pub fn watchers(&self) -> u32 {
        lock(&self.data).watched
    }

    pub fn watch(self: Arc<Self>) {
        lock(&self.data).watched += 1;
        self.attach();
    }

    pub fn unwatch(self: Arc<Self>) {
        self.save();
        let run = {
            let mut d = lock(&self.data);
            d.watched = d.watched.saturating_sub(1);
            if d.watched > 0 || !d.attached || !d.outbox.is_empty() {
                return;
            }
            d.attached = false;
            d.run.clone()
        };
        let (tx, _) = oneshot::channel();
        let _ = self.server.send(json!({"op": "leave", "run": run}), Waits::Reply(tx));
    }

    pub fn stamp(&self) -> Stamp {
        let d = lock(&self.data);
        (d.session.rev, d.session.items.len(), d.state, d.asks.keys().cloned().collect(), d.session.recovery.clone().or_else(|| d.note.clone()))
    }

    pub fn view(&self, since: u64) -> TaskView {
        let mut guard = lock(&self.data);
        let d = &mut *guard;
        let rows = view::rows_with(&d.session, since, &mut d.grown);
        let (mut added, mut removed) = (0, 0);
        for item in &d.session.items {
            let Kind::Tool(c) = &item.kind else { continue };
            if c.kind != "edit" || c.status != "completed" {
                continue;
            }
            let entry = d.counts.entry(item.id).or_insert((0, 0, 0));
            if entry.0 != item.rev {
                let all: Vec<FileChange> = c.diffs.iter().map(view::file_change).collect();
                *entry = (item.rev, all.iter().map(|f| f.added).sum(), all.iter().map(|f| f.removed).sum());
            }
            added += entry.1;
            removed += entry.2;
        }
        let first = d.session.items.iter().find_map(|i| if let Kind::User { text, .. } = &i.kind { text.lines().next() } else { None });
        TaskView {
            id: self.id.clone(),
            title: d.session.title.clone().or_else(|| first.map(|t| t.chars().take(60).collect())).unwrap_or_else(|| "New task".into()),
            project: view::base(&d.cwd).into(),
            server: lock(&self.server.saved).name.clone(),
            state: d.state,
            rev: d.session.rev,
            order: rows.order,
            changed: rows.changed,
            asks: view::asks(&d.asks),
            options: d.session.options.iter().map(view::option_view).collect(),
            commands: d.session.commands.iter().map(|c| CommandView { name: c.0.clone(), detail: c.1.clone() }).collect(),
            plan: view::plan(&d.session),
            context: d.session.usage.filter(|u| u.1 > 0).map(|u| (u128::from(u.0.min(u.1)) * 100 / u128::from(u.1)) as u8),
            added,
            removed,
            older: !d.cursor.is_null(),
            opening: d.opening || d.fresh.is_some(),
            online: self.server.online(),
            note: d.session.recovery.clone().or_else(|| d.note.clone()),
        }
    }

    pub fn run_id(&self) -> Option<String> {
        self.run().ok()
    }

    pub fn session_id(&self) -> Option<String> {
        lock(&self.data).sid.clone()
    }

    pub fn cwd(&self) -> String {
        lock(&self.data).cwd.clone()
    }

    pub fn changes(&self) -> Vec<FileChange> {
        view::changes(&lock(&self.data).session)
    }

    pub fn send(self: Arc<Self>, text: String, pictures: Vec<Picture>) {
        let n = pictures.len() as u32;
        let _ = self.put(blocks(&text, &pictures), &text, n);
    }

    fn put(self: Arc<Self>, blocks: Value, text: &str, n: u32) -> Option<String> {
        self.put_as(random(), blocks, text, n)
    }

    fn put_as(self: Arc<Self>, key: String, blocks: Value, text: &str, n: u32) -> Option<String> {
        if blocks.as_array().is_none_or(Vec::is_empty) {
            return None;
        }
        {
            let mut d = lock(&self.data);
            d.note = None;
            if let Some((fresh, _)) = &mut d.fresh {
                fresh.queue(text, n, &key);
            }
            d.session.queue(text, n, &key);
            d.outbox.push(Out { key: key.clone(), blocks, tried: None });
        }
        self.waits(None);
        self.attach();
        self.flush();
        self.tell();
        Some(key)
    }

    pub fn reply(self: Arc<Self>, text: String) -> impl Future<Output = Result<(), String>> + Send + use<> {
        let key = self.clone().put(blocks(&text, &[]), &text, 0);
        self.save();
        let errand = self.inner.upgrade().map(|inner| Errand::new(&inner, self.server.clone()));
        async move {
            let (Some(key), Some(errand)) = (key, errand) else { return Err(OFFLINE.into()) };
            if !errand.line().await {
                self.held_back(&key);
                return Err(OFFLINE.into());
            }
            let end = Instant::now() + ANSWER_WAIT;
            loop {
                if let Some(got) = self.sent(&key) {
                    return got;
                }
                if Instant::now() > end {
                    self.held_back(&key);
                    return Err(SLOW.into());
                }
                sleep(Duration::from_millis(100)).await;
            }
        }
    }

    pub fn retry(self: Arc<Self>, key: String) {
        let again = {
            let mut d = lock(&self.data);
            let shown = d.session.items.iter().find_map(|i| match &i.kind {
                Kind::User { key: Some(k), text, pictures, sending: Sending::Failed } if *k == key => Some((text.clone(), *pictures)),
                _ => None,
            });
            let out = d.failed.iter().find(|o| o.key == key).cloned();
            d.forget(&key);
            let again = out.as_ref().is_some_and(|o| o.tried.is_some());
            let kept = out.map(|o| o.blocks).filter(|b| b.as_array().is_some_and(|b| !b.is_empty()));
            shown.map(|(text, n)| match kept {
                Some(blocks) => (blocks, text, n, again),
                None => (blocks(&text, &[]), text, 0, again),
            })
        };
        if let Some((blocks, text, n, again)) = again {
            let _ = self.put_as(if again { key } else { random() }, blocks, &text, n);
        }
    }

    fn held_back(&self, key: &str) {
        let mut d = lock(&self.data);
        if let Some(at) = d.outbox.iter().position(|o| o.key == key) {
            let out = d.outbox.remove(at);
            d.fail(out, None);
        }
        drop(d);
        self.save();
        self.tell();
    }

    pub fn discard(&self, key: String) {
        let mut d = lock(&self.data);
        d.forget(&key);
        drop(d);
        self.tell();
    }

    pub fn dismiss_note(&self) {
        lock(&self.data).note = None;
        self.tell();
    }

    pub async fn stop(self: Arc<Self>) -> CoreResult<()> {
        let run = self.run()?;
        self.ask(json!({"op": "stop", "run": run})).await.map(drop)
    }

    pub async fn answer(self: Arc<Self>, ask: String, choice: String) -> CoreResult<Answered> {
        let run = self.run()?;
        let v = self.ask(json!({"op": "answer", "run": run, "ask": ask, "option": choice})).await?;
        lock(&self.data).asks.remove(&ask);
        self.tell();
        Ok(if v["gone"] == true { Answered::Late(v["by"].as_str().map(|b| crate::safe::name(b, "")).filter(|b| !b.is_empty())) } else { Answered::Sent })
    }

    pub async fn set_option(self: Arc<Self>, option: String, value: String) -> CoreResult<()> {
        let run = self.run()?;
        self.ask(json!({"op": "option", "run": run, "config": option, "value": value})).await.map(drop)
    }

    pub async fn rename(self: Arc<Self>, title: String) -> CoreResult<()> {
        let ask = match (self.run(), self.session_id()) {
            (Ok(run), _) => json!({"op": "rename", "run": run, "title": title}),
            (Err(_), Some(sid)) => json!({"op": "rename", "session": sid, "title": title}),
            (Err(e), None) => return Err(e.into()),
        };
        self.ask(ask).await?;
        let mut d = lock(&self.data);
        d.session.title = Some(title);
        d.session.touch();
        drop(d);
        self.tell();
        Ok(())
    }

    pub async fn load_older(self: Arc<Self>) -> CoreResult<bool> {
        let (run, cursor) = (self.run()?, lock(&self.data).cursor.clone());
        if cursor.is_null() {
            return Ok(false);
        }
        let v = self.ask(json!({"op": "history", "run": run, "cursor": cursor})).await?;
        let mut d = lock(&self.data);
        if d.cursor != cursor {
            return Ok(true);
        }
        d.cursor = v["cursor"].clone();
        if let Some(updates) = v["updates"].as_array() {
            d.session.older(updates);
        }
        let more = !d.cursor.is_null();
        drop(d);
        self.tell();
        Ok(more)
    }
}

impl Core {
    pub fn door(&self, server: &str, port: u16) -> Result<u16, String> {
        self.door_at(server, port, port)
    }

    pub fn door_at(&self, server: &str, port: u16, at: u16) -> Result<u16, String> {
        let mut doors = lock(&self.inner.doors);
        let name = (server.to_string(), port);
        if let Some(d) = doors.get(&name) {
            return Ok(d.at);
        }
        doors.retain(|(s, p), _| s == server || *p != port);
        let (inner, id) = (Arc::downgrade(&self.inner), server.to_string());
        let ask = move || {
            let inner = inner.upgrade()?;
            let saved = lock(&inner.server(&id)?.saved).clone();
            Some((Address::read(&saved.url).ok()?, inner.vault.get(saved.id)?))
        };
        let door = crate::door::open(&self.inner.rt, port, at, Arc::new(ask))?;
        let at = door.at;
        doors.insert(name, door);
        Ok(at)
    }

    pub fn shut_doors(&self) {
        lock(&self.inner.doors).clear();
    }

    pub fn new(dir: String, vault: Arc<dyn KeyVault>, listener: Arc<dyn CoreListener>) -> CoreResult<Arc<Self>> {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(dir.join("tasks")).map_err(|e| e.to_string())?;
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().thread_name("vouy").build().map_err(|e| e.to_string())?;
        let told = Arc::new(Told { ears: listener, rev: AtomicU64::new(1) });
        let inner = Arc::new(Inner { dir, vault, listener: told.clone(), servers: Mutex::default(), tasks: Mutex::default(), away: Mutex::new(false), rt: rt.handle().clone(), calls: Mutex::default(), doors: Mutex::default() });
        for saved in read::<Vec<Saved>>(&inner.dir.join("servers.json")).unwrap_or_default() {
            let shelf = read(&inner.dir.join(format!("shelf-{}.json", saved.id))).unwrap_or_default();
            let server = Server::new(saved, shelf);
            lock(&inner.servers).push(server.clone());
            inner.requeue(&server);
            inner.start(server);
        }
        inner.trim();
        Ok(Arc::new(Self { inner, _rt: rt, told, rows: Mutex::new((0, Arc::from([]))) }))
    }

    pub fn handle(&self) -> tokio::runtime::Handle {
        self.inner.rt.clone()
    }

    pub fn call(&self, server: &str, mut ask: Value) -> impl Future<Output = Result<Value, String>> + Send + use<> {
        let mut calls = lock(&self.inner.calls);
        if calls.len() >= 50 {
            calls.remove(0);
        }
        calls.push(ask["op"].as_str().unwrap_or_default().to_string());
        drop(calls);
        let server = self.inner.server(server);
        let mut gone = None;
        if let Some(s) = server.as_ref().filter(|_| ask["op"] == "sessions.delete") {
            let all: Vec<String> = ask["sessions"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
            let (mine, rest): (Vec<String>, Vec<String>) = all.into_iter().partition(|id| lock(&s.shelf).queued.iter().any(|r| r.session == *id));
            mine.iter().for_each(|id| self.inner.unqueue(s, id));
            if !mine.is_empty() && rest.is_empty() {
                gone = Some(json!({"deleted": mine.len()}));
            }
            ask["sessions"] = json!(rest);
        }
        async move {
            match (server, gone) {
                (_, Some(v)) => Ok(v),
                (Some(s), None) => timeout(PATIENCE, patient(|| s.call(ask.clone()))).await.unwrap_or_else(|_| Err(SLOW.into())),
                (None, _) => Err("That server was removed.".into()),
            }
        }
    }

    pub fn errand(&self, server: &str, asks: Vec<Value>) -> impl Future<Output = Result<Value, String>> + Send + use<> {
        let errand = self.inner.server(server).map(|s| Errand::new(&self.inner, s));
        async move {
            let errand = errand.ok_or("That server was removed.")?;
            if !errand.line().await {
                return Err(OFFLINE.into());
            }
            let mut last = Value::Null;
            for ask in asks {
                last = timeout(ANSWER_WAIT, patient(|| errand.server.call(ask.clone()))).await.unwrap_or_else(|_| Err(SLOW.into()))?;
            }
            Ok(last)
        }
    }

    pub fn calls(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.inner.calls))
    }

    pub fn start_demo(&self) {
        if self.inner.server(demo::ID).is_some() {
            return;
        }
        play_day(Some(demo::NOW), false);
        let server = Server::new(Saved { id: demo::ID.into(), url: String::new(), name: "Office Mac mini".into(), provider: Some("claude".into()), agreed: true }, Shelf::default());
        lock(&self.inner.servers).push(server.clone());
        self.told.rev.fetch_add(1, Ordering::AcqRel);
        self.inner.start(server);
    }

    pub fn read_link(&self, link: String) -> CoreResult<LinkView> {
        let a = Address::read(&link)?;
        Ok(LinkView { place: a.place(), pinned: a.pin.is_some() })
    }

    pub async fn connect(&self, link: String, device: String) -> CoreResult<ServerView> {
        let to = Address::read(&link)?;
        let inner = self.inner.clone();
        let (tx, rx) = oneshot::channel();
        self.inner.rt.spawn(async move {
            let work = async {
                let key = link::pair(&to, &device).await.map_err(Refused::text)?;
                let (_, hello) = link::open(&to, json!({"do": "hub", "v": 1, "key": key})).await.map_err(Refused::text)?;
                let id = random();
                if !inner.vault.set(id.clone(), key) {
                    return Err("This phone could not save the key.".to_string());
                }
                let name = crate::safe::name(hello["name"].as_str().unwrap_or_default(), &to.host);
                let provider = hello["provider"].as_str().map(|p| crate::safe::name(p, "")).filter(|p| !p.is_empty());
                let saved = Saved { id, url: to.url(), name, provider, agreed: false };
                let server = Server::new(saved, Shelf::default());
                lock(&inner.servers).push(server.clone());
                inner.start(server.clone());
                inner.save_servers();
                inner.listener.servers_changed();
                Ok(server.view())
            };
            let _ = tx.send(work.await);
        });
        Ok(rx.await.unwrap_or_else(|_| Err("Connecting stopped.".into()))?)
    }

    pub fn agree(&self, server: String) {
        let Some(s) = self.inner.server(&server) else { return };
        let place = {
            let mut saved = lock(&s.saved);
            saved.agreed = true;
            Address::read(&saved.url).map(|a| a.place()).ok()
        };
        let older: Vec<String> = lock(&self.inner.servers)
            .iter()
            .filter(|o| !Arc::ptr_eq(o, &s) && place.is_some() && Address::read(&lock(&o.saved).url).ok().map(|a| a.place()) == place)
            .map(|o| o.id())
            .collect();
        for id in older {
            self.remove_server(id);
        }
        self.inner.save_servers();
        self.inner.listener.servers_changed();
    }

    pub fn rename_server(&self, id: String, name: String) {
        let Some(s) = self.inner.server(&id) else { return };
        lock(&s.saved).name = name;
        self.inner.save_servers();
        self.inner.listener.servers_changed();
    }

    pub fn servers(&self) -> Vec<ServerView> {
        lock(&self.inner.servers).iter().map(|s| s.view()).collect()
    }

    pub fn remove_server(&self, id: String) {
        let Some(server) = self.inner.server(&id) else { return };
        if id == demo::ID {
            play_day(None, false);
        }
        *lock(&server.gone) = true;
        lock(&self.inner.doors).retain(|(s, _), _| *s != id);
        server.hang_up.notify_one();
        server.wake.notify_one();
        lock(&self.inner.servers).retain(|s| !Arc::ptr_eq(s, &server));
        self.inner.vault.remove(id.clone());
        let sessions: Vec<String> = {
            let shelf = lock(&server.shelf);
            shelf.queued.iter().chain(&shelf.rows).map(|r| r.session.clone()).collect()
        };
        for session in sessions {
            let _ = std::fs::remove_file(self.inner.task_file(&id, &session));
        }
        let _ = std::fs::remove_file(self.inner.dir.join(format!("shelf-{id}.json")));
        lock(&self.inner.tasks).retain(|_, t| !Arc::ptr_eq(&t.server, &server));
        self.inner.save_servers();
        self.inner.listener.servers_changed();
        self.inner.listener.tasks_changed();
    }

    pub fn tasks(&self) -> Vec<TaskRow> {
        self.rows().to_vec()
    }

    pub fn rows(&self) -> Arc<[TaskRow]> {
        let rev = self.told.rev.load(Ordering::Acquire);
        let mut kept = lock(&self.rows);
        if kept.0 != rev {
            *kept = (rev, self.all_tasks().into());
        }
        kept.1.clone()
    }

    fn all_tasks(&self) -> Vec<TaskRow> {
        let mut all: Vec<TaskRow> = Vec::new();
        for server in lock(&self.inner.servers).iter() {
            let id = server.id();
            let shelf = lock(&server.shelf);
            for r in shelf.queued.iter().chain(&shelf.rows) {
                all.push(TaskRow {
                    id: format!("{id}/{}", r.session),
                    server: id.clone(),
                    title: r.title.clone().unwrap_or_else(|| "New task".into()),
                    project: view::base(&r.cwd).into(),
                    cwd: r.cwd.clone(),
                    state: r.state,
                    detail: r.detail.clone(),
                    updated: r.updated,
                    more: r.more.clone(),
                });
            }
        }
        all.sort_by_key(|r| std::cmp::Reverse(r.updated));
        all
    }

    pub async fn refresh(&self) {
        let (tx, rx) = oneshot::channel();
        let inner = self.inner.clone();
        self.inner.rt.spawn(async move {
            let all = lock(&inner.servers).clone();
            for server in all {
                if server.online() {
                    let _ = timeout(Duration::from_secs(10), inner.refresh(&server)).await;
                } else {
                    server.wake.notify_one();
                }
            }
            let _ = tx.send(());
        });
        let _ = rx.await;
    }

    pub async fn new_folder(&self, server: String, name: String) -> CoreResult<String> {
        let server = self.inner.server(&server).ok_or("That server was removed.")?;
        let v = server.call(json!({"op": "new_folder", "name": name})).await?;
        let path = v["path"].as_str().unwrap_or_default().to_string();
        let name = view::base(&path).to_string();
        let mut shelf = lock(&server.shelf);
        if !shelf.folders.contains(&name) {
            shelf.folders.push(name);
            shelf.folders.sort_by_key(|f| f.to_lowercase());
        }
        drop(shelf);
        self.inner.listener.servers_changed();
        Ok(path)
    }

    pub fn start_options(&self, server: String) -> Vec<OptionView> {
        self.inner.server(&server).map(|s| crate::session::options_of(&lock(&s.shelf).options).iter().map(view::option_view).collect()).unwrap_or_default()
    }

    pub fn new_task(&self, server: String, cwd: String, text: String, pictures: Vec<Picture>, picks: Vec<Pick>) -> CoreResult<Arc<Task>> {
        let server = self.inner.server(&server).ok_or("That server was removed.")?;
        let session = format!("new-{}", random());
        let id = format!("{}/{session}", server.id());
        let mut data = Data::new(&cwd, None);
        data.picks = picks.into_iter().map(|p| (p.option, p.value)).collect();
        let task = Arc::new(Task { id: id.clone(), server: server.clone(), inner: Arc::downgrade(&self.inner), data: Mutex::new(data) });
        lock(&self.inner.tasks).insert(id, task.clone());
        let title = text.lines().next().map(|t| t.chars().take(60).collect::<String>()).filter(|t| !t.trim().is_empty());
        let more = RowMore { doing: Some(WAITS.into()), ..RowMore::default() };
        let row = Listed { session, title, cwd, state: TaskState::Working, detail: None, updated: Some(now()), more };
        lock(&server.shelf).queued.insert(0, row);
        task.clone().send(text, pictures);
        task.save();
        self.inner.save_shelf(&server);
        self.inner.listener.tasks_changed();
        Ok(task)
    }

    pub fn loaded(&self, id: &str) -> Option<Arc<Task>> {
        lock(&self.inner.tasks).get(id).cloned()
    }

    pub fn open_task(&self, id: String) -> CoreResult<Arc<Task>> {
        if let Some(t) = lock(&self.inner.tasks).get(&id) {
            return Ok(t.clone());
        }
        let (server, session) = id.split_once('/').ok_or("That task is not here.")?;
        let server = self.inner.server(server).ok_or("That server was removed.")?;
        let row = lock(&server.shelf).rows.iter().find(|r| r.session == session).cloned();
        let row = row.ok_or("That task is not here anymore.")?;
        let task = self.inner.task(&server, session, &row.cwd);
        let mut d = lock(&task.data);
        if d.session.title.is_none() {
            d.session.title = row.title;
        }
        drop(d);
        Ok(task)
    }

    pub fn noted_task(&self, id: String, cwd: &str) -> CoreResult<Arc<Task>> {
        if let Ok(task) = self.open_task(id.clone()) {
            return Ok(task);
        }
        let (server, session) = id.split_once('/').ok_or("That task is not here.")?;
        let server = self.inner.server(server).ok_or("That server was removed.")?;
        if session.is_empty() || session.starts_with("new-") || cwd.is_empty() {
            return Err("That task is not here anymore.".into());
        }
        Ok(self.inner.task(&server, session, cwd))
    }

    pub fn hold(&self) {
        *lock(&self.inner.away) = true;
    }

    pub fn on_foreground(&self) {
        *lock(&self.inner.away) = false;
        let servers = lock(&self.inner.servers).clone();
        for s in servers {
            s.wake.notify_one();
            if s.online() {
                self.inner.attach_all(&s);
            }
        }
    }

    pub fn on_background(&self, stay: bool) {
        *lock(&self.inner.away) = !stay;
        self.shut_doors();
        let tasks: Vec<Arc<Task>> = lock(&self.inner.tasks).values().cloned().collect();
        for t in tasks.iter().filter(|t| lock(&t.data).watched > 0) {
            t.save();
        }
        let servers = lock(&self.inner.servers).clone();
        for s in servers {
            self.inner.save_shelf(&s);
            if !stay && s.id() != demo::ID && s.online() && !s.busy() {
                s.hang_up.notify_one();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read() {
        assert_eq!(epoch("1970-01-02T00:00:01.000Z"), Some(86_401));
        assert_eq!(epoch("2026-12-31T05:04:44Z"), Some(1_798_693_484));
        assert_eq!(epoch("soon"), None);
    }

    #[test]
    fn a_row_with_why_failed() {
        let state = |v: Value| listed(&v).map(|r| r.state);
        assert_eq!(state(json!({"session": "s", "state": "idle", "why": "Invalid request"})), Some(TaskState::Failed));
        assert_eq!(state(json!({"session": "s", "state": "idle", "why": null})), Some(TaskState::Idle));
        assert_eq!(state(json!({"session": "s", "state": "working"})), Some(TaskState::Working));
    }

    #[test]
    fn a_live_update_keeps_what_the_list_knew() {
        let old = listed(&json!({"session": "s", "pinned": true, "files": 3, "added": 28, "removed": 3, "from": "tide", "started": 5})).unwrap().more;
        let said = json!({"session": "s", "state": "working", "started": 9, "doing": "Editing card.rs"});
        let mut row = listed(&said).unwrap();
        row.more.keep(&said, &old);
        assert_eq!(row.more, RowMore { pinned: true, files: Some(3), added: Some(28), removed: Some(3), from: Some("tide".into()), started: Some(9), doing: Some("Editing card.rs".into()), ..RowMore::default() });
        let said = json!({"session": "s", "pinned": false, "files": null, "from": null});
        let mut row = listed(&said).unwrap();
        row.more.keep(&said, &old);
        assert_eq!(row.more, RowMore { started: Some(5), ..RowMore::default() });
    }

    #[test]
    fn a_change_heard_while_the_list_loads_is_not_lost() {
        let row = |s: &str, state: &str| listed(&json!({"session": s, "state": state})).unwrap();
        let paged = vec![row("a", "working"), row("b", "idle")];
        let kept = vec![row("a", "idle"), row("c", "working"), row("b", "idle")];
        let told = HashMap::from([("a".to_string(), 3), ("c".to_string(), 4), ("b".to_string(), 1)]);
        let got = newest(paged, &kept, &told, 2);
        let seen: Vec<(&str, TaskState)> = got.iter().map(|r| (r.session.as_str(), r.state)).collect();
        assert_eq!(seen, vec![("a", TaskState::Idle), ("c", TaskState::Working), ("b", TaskState::Idle)]);
        let got = newest(vec![row("a", "working")], &kept, &told, 9);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].state, TaskState::Working);
    }

    struct Nobody;

    impl KeyVault for Nobody {
        fn get(&self, _: String) -> Option<String> {
            None
        }
        fn set(&self, _: String, _: String) -> bool {
            true
        }
        fn remove(&self, _: String) {}
    }

    impl CoreListener for Nobody {
        fn servers_changed(&self) {}
        fn tasks_changed(&self) {}
        fn task_changed(&self, _: String) {}
        fn news(&self, _: String, _: String) {}
    }

    #[test]
    fn a_busy_server_is_asked_again_and_other_refusals_are_not() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let (mut busy, mut no) = (0, 0);
        let got = rt.block_on(patient(|| {
            busy += 1;
            let n = busy;
            async move { if n < 4 { Err(format!("{BUSY} Wait a moment and try again.")) } else { Ok(json!(n)) } }
        }));
        assert_eq!(got, Ok(json!(4)));
        let got = rt.block_on(patient(|| {
            no += 1;
            async { Err("That task is gone.".into()) }
        }));
        assert_eq!((got, no), (Err("That task is gone.".into()), 1));
        assert!(include_str!("../../../server/src/hub.rs").contains(BUSY));
    }

    #[test]
    fn a_removed_server_leaves_nothing_behind_on_the_phone() {
        let dir = std::env::temp_dir().join(format!("vouy-gone-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let saved = Saved { id: "far".into(), url: "vouy://127.0.0.1:1/?pin=p".into(), name: "Mac".into(), provider: None, agreed: true };
        let server = Server::new(saved, Shelf::default());
        lock(&core.inner.servers).push(server.clone());
        lock(&server.shelf).rows.push(listed(&json!({"session": "s1", "cwd": "/w"})).unwrap());
        let task = core.open_task("far/s1".into()).unwrap();
        task.clone().watch();
        lock(&task.data).session.queue("private words", 0, "k");
        core.remove_server("far".into());
        task.clone().unwatch();
        core.on_background(false);
        core.inner.save_shelf(&server);
        let left: Vec<_> = walk(&dir).into_iter().filter(|f| std::fs::read_to_string(f).unwrap_or_default().contains("private words") || f.to_string_lossy().contains("shelf-far")).collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn closed_tasks_do_not_pile_up() {
        let dir = std::env::temp_dir().join(format!("vouy-pile-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let saved = Saved { id: "far".into(), url: "vouy://127.0.0.1:1/?pin=p".into(), name: "Mac".into(), provider: None, agreed: true };
        let server = Server::new(saved, Shelf::default());
        lock(&core.inner.servers).push(server.clone());
        for n in 0..200 {
            lock(&server.shelf).rows.push(listed(&json!({"session": format!("s{n}"), "cwd": "/w"})).unwrap());
        }
        let kept = core.open_task("far/s0".into()).unwrap();
        kept.clone().watch();
        for n in 1..200 {
            core.open_task(format!("far/s{n}")).unwrap();
        }
        let live = lock(&core.inner.tasks).len();
        assert!(live <= LIVE, "{live} tasks kept");
        assert!(lock(&core.inner.tasks).contains_key("far/s0"), "the open task stays");
        kept.unwatch();
        let held = core.open_task("far/s1".into()).unwrap();
        for n in 2..200 {
            core.open_task(format!("far/s{n}")).unwrap();
        }
        assert!(Arc::ptr_eq(&held, &core.open_task("far/s1".into()).unwrap()), "a task someone still holds is not made twice");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
        let mut all = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.path().is_dir() {
                all.extend(walk(&e.path()));
            } else {
                all.push(e.path());
            }
        }
        all
    }

    fn lone(sid: Option<&str>) -> Arc<Task> {
        let saved = Saved { id: "s".into(), url: String::new(), name: "Mac".into(), provider: None, agreed: true };
        Arc::new(Task { id: "s/t".into(), server: Server::new(saved, Shelf::default()), inner: Weak::new(), data: Mutex::new(Data::new("/w", sid.map(str::to_string))) })
    }

    fn mine(task: &Task) -> Vec<(String, Sending)> {
        lock(&task.data).session.items.iter().filter_map(|i| match &i.kind {
            Kind::User { key: Some(k), sending, .. } => Some((k.clone(), *sending)),
            _ => None,
        }).collect()
    }

    #[test]
    fn a_huge_context_count_still_reads() {
        let task = lone(Some("a"));
        lock(&task.data).session.usage = Some((1 << 60, 1 << 61));
        assert_eq!(task.view(0).context, Some(50));
    }

    #[test]
    fn a_failed_picture_is_sent_again_with_its_picture() {
        let task = lone(None);
        task.clone().send(String::new(), vec![Picture { mime: "image/png".into(), data: vec![1, 2, 3] }]);
        task.opened(Err("No room".into()));
        let all = mine(&task);
        let [(key, Sending::Failed)] = &all[..] else { panic!("{all:?}") };
        task.clone().retry(key.clone());
        let d = lock(&task.data);
        assert_eq!(d.outbox.len(), 1, "the picture was lost");
        assert_eq!(d.outbox[0].blocks[0]["type"], "image");
        assert!(matches!(&d.session.items[..], [i] if matches!(&i.kind, Kind::User { pictures: 1, sending: Sending::Waiting, .. })));
    }

    #[test]
    fn a_task_that_will_not_open_lets_its_message_be_sent_again() {
        let task = lone(Some("a"));
        task.clone().send("hello".into(), vec![]);
        task.opened(Err("This task is not there anymore.".into()));
        assert!(matches!(&mine(&task)[..], [(_, Sending::Failed)]), "{:?}", mine(&task));
    }

    #[test]
    fn a_message_the_stop_dropped_can_be_sent_again() {
        let task = lone(Some("a"));
        task.clone().send("and add a test".into(), vec![]);
        let key = mine(&task)[0].0.clone();
        task.heard(&json!({"run": "r", "dropped": key}));
        assert!(matches!(&mine(&task)[..], [(_, Sending::Failed)]), "{:?}", mine(&task));
    }

    #[test]
    fn a_message_waiting_when_the_app_closed_is_not_stuck() {
        let task = lone(Some("a"));
        task.clone().send("hello".into(), vec![]);
        let saved = serde_json::to_string(&*lock(&task.data)).unwrap();
        let back: Data = serde_json::from_str::<Data>(&saved).unwrap().loaded();
        let waits = back.session.items.iter().any(|i| matches!(i.kind, Kind::User { sending: Sending::Waiting, .. }));
        assert!(!waits || back.outbox.len() == 1);
        let old = r#"{"cwd":"/w","sid":"a","run":null,"seq":0,"cursor":null,"state":"Idle","session":{"items":[{"id":1,"rev":2,"mid":null,"kind":{"User":{"text":"hi","pictures":0,"key":"k","sending":"Waiting"}}}],"rev":2,"next":2,"first":0,"title":null,"options":[],"commands":[],"usage":null,"recovery":null,"running":false}}"#;
        let old: Data = serde_json::from_str::<Data>(old).unwrap().loaded();
        assert!(matches!(&old.session.items[0].kind, Kind::User { sending: Sending::Failed, .. }));
    }

    fn until(ok: impl Fn() -> bool) -> bool {
        for _ in 0..200 {
            if ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        ok()
    }

    fn away_from_demo(core: &Core) -> Arc<Server> {
        let saved = Saved { id: demo::ID.into(), url: String::new(), name: "Office Mac mini".into(), provider: None, agreed: true };
        let demo = Server::new(saved, Shelf::default());
        lock(&core.inner.servers).push(demo.clone());
        core.inner.start(demo.clone());
        assert!(until(|| demo.online() && !lock(&demo.shelf).rows.is_empty()), "the demo did not connect");
        *lock(&core.inner.away) = true;
        demo.hang_up.notify_one();
        assert!(until(|| !demo.online()), "the demo stayed connected");
        demo
    }

    #[test]
    fn an_answer_from_a_notification_goes_out_while_the_app_is_away() {
        let dir = std::env::temp_dir().join(format!("vouy-errand-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let demo = away_from_demo(&core);
        let rt = core.handle();
        assert_eq!(rt.block_on(core.call(demo::ID, json!({"op": "folders"}))), Err(OFFLINE.into()));
        let got = rt.block_on(core.errand(demo::ID, vec![json!({"op": "open", "session": "release", "cwd": "/work/aurora", "run": "release"}), json!({"op": "folders"})]));
        assert_eq!(got.map(|v| v["work"].clone()), Ok(json!("/work")));
        assert_eq!(*lock(&demo.errands), 0);
        let task = core.open_task("demo/login".into()).unwrap();
        *lock(&core.inner.away) = true;
        demo.hang_up.notify_one();
        assert!(until(|| !demo.online()));
        assert_eq!(rt.block_on(task.clone().reply("Thanks, ship it".into())), Ok(()));
        let d = lock(&task.data);
        assert!(d.outbox.is_empty() && d.failed.is_empty(), "the reply was only kept on the phone");
        drop(d);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_reply_that_cannot_leave_stays_on_the_task_to_try_again() {
        let dir = std::env::temp_dir().join(format!("vouy-heldback-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let saved = Saved { id: "far".into(), url: "vouy://127.0.0.1:1/?pin=p".into(), name: "Mac".into(), provider: None, agreed: true };
        lock(&core.inner.servers).push(Server::new(saved, Shelf::default()));
        let task = core.noted_task("far/s9".into(), "/w/aurora").unwrap();
        assert_eq!(core.handle().block_on(task.clone().reply("Ship it".into())), Err(OFFLINE.into()));
        let d = lock(&task.data);
        assert!(d.outbox.is_empty(), "it would go out later without being asked");
        assert_eq!(d.failed.len(), 1, "the words were lost");
        assert_eq!(d.failed[0].blocks[0]["text"], "Ship it");
        drop(d);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_message_the_server_has_is_not_kept_to_be_sent_again() {
        let dir = std::env::temp_dir().join(format!("vouy-once-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let saved = Saved { id: "far".into(), url: "vouy://127.0.0.1:1/?pin=p".into(), name: "Mac".into(), provider: None, agreed: true };
        lock(&core.inner.servers).push(Server::new(saved, Shelf::default()));
        let task = core.noted_task("far/s9".into(), "/w/aurora").unwrap();
        let key = task.clone().put(blocks("Ship it", &[]), "Ship it", 0).unwrap();
        task.save();
        let file = core.inner.task_file("far", "s9");
        assert_eq!(read::<Data>(&file).unwrap().outbox.len(), 1);
        task.prompted(&key, Ok(json!({})));
        assert!(read::<Data>(&file).unwrap().outbox.is_empty(), "it would be sent twice");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_message_sent_while_the_history_loads_is_not_kept_either() {
        let dir = std::env::temp_dir().join(format!("vouy-replay-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let saved = Saved { id: "far".into(), url: "vouy://127.0.0.1:1/?pin=p".into(), name: "Mac".into(), provider: None, agreed: true };
        lock(&core.inner.servers).push(Server::new(saved, Shelf::default()));
        let task = core.noted_task("far/s9".into(), "/w/aurora").unwrap();
        let key = task.clone().put(blocks("Ship it", &[]), "Ship it", 0).unwrap();
        {
            let mut d = lock(&task.data);
            let fresh = d.session.fresh();
            (d.run, d.seq, d.fresh) = (Some("r1".into()), 4, Some((fresh, 9)));
            d.outbox[0].tried = Some("r1".into());
        }
        task.save();
        let file = core.inner.task_file("far", "s9");
        let kept = read::<Data>(&file).unwrap();
        assert_eq!((kept.outbox.len(), kept.outbox[0].tried.as_deref(), kept.run, kept.seq), (1, Some("r1"), None, 0));
        task.prompted(&key, Ok(json!({})));
        let kept = read::<Data>(&file).unwrap().loaded();
        assert!(kept.outbox.is_empty() && kept.failed.is_empty(), "it would be sent twice");
        assert!(kept.session.items.iter().all(|i| !i.waits()));
        assert!(!kept.session.items.iter().any(|i| matches!(i.kind, Kind::User { sending: Sending::Failed, .. })), "a sent message looks unsent");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn trying_again_keeps_the_key_when_nobody_knows_if_it_arrived() {
        let dir = std::env::temp_dir().join(format!("vouy-again-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let saved = Saved { id: "far".into(), url: "vouy://127.0.0.1:1/?pin=p".into(), name: "Mac".into(), provider: None, agreed: true };
        lock(&core.inner.servers).push(Server::new(saved, Shelf::default()));
        let task = core.noted_task("far/s9".into(), "/w/aurora").unwrap();
        let key = task.clone().put(blocks("Ship it", &[]), "Ship it", 0).unwrap();
        lock(&task.data).outbox[0].tried = Some("r1".into());
        task.held_back(&key);
        task.clone().retry(key.clone());
        assert_eq!(lock(&task.data).outbox[0].key, key, "the server could not tell it is the same message");
        task.prompted(&key, Err("Refused.".into()));
        task.clone().retry(key.clone());
        assert_ne!(lock(&task.data).outbox[0].key, key, "the server would only repeat its refusal");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_answer_from_a_notification_does_not_start_the_waiting_tasks() {
        let dir = std::env::temp_dir().join(format!("vouy-unborn-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let demo = away_from_demo(&core);
        let task = core.new_task(demo::ID.into(), "/work/aurora".into(), "Make the footer blue".into(), vec![], vec![]).unwrap();
        let rt = core.handle();
        let errand = Errand::new(&core.inner, demo.clone());
        assert!(rt.block_on(errand.line()));
        std::thread::sleep(Duration::from_millis(300));
        assert!(task.unborn() && !lock(&task.data).opening, "the waiting task was started on a line that is about to close");
        core.on_foreground();
        assert!(until(|| task.session_id().is_some() && lock(&task.data).outbox.is_empty()), "it never went out");
        drop(errand);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_task_named_by_a_notification_opens_before_the_list_has_it() {
        let dir = std::env::temp_dir().join(format!("vouy-noted-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let saved = Saved { id: "far".into(), url: "vouy://127.0.0.1:1/?pin=p".into(), name: "Mac".into(), provider: None, agreed: true };
        lock(&core.inner.servers).push(Server::new(saved, Shelf::default()));
        assert!(core.open_task("far/s9".into()).is_err());
        let task = core.noted_task("far/s9".into(), "/w/aurora").unwrap();
        assert_eq!((task.cwd(), task.session_id()), ("/w/aurora".to_string(), Some("s9".to_string())));
        assert!(Arc::ptr_eq(&task, &core.open_task("far/s9".into()).unwrap()));
        assert!(core.noted_task("far/s8".into(), "").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_task_written_while_the_server_is_off_is_kept_listed_and_can_be_deleted() {
        let dir = std::env::temp_dir().join(format!("vouy-queued-{}", random()));
        let at: String = dir.to_string_lossy().into();
        let core = Core::new(at.clone(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let saved = Saved { id: "far".into(), url: "vouy://127.0.0.1:1/?pin=p".into(), name: "Mac".into(), provider: None, agreed: true };
        lock(&core.inner.servers).push(Server::new(saved, Shelf::default()));
        core.inner.save_servers();
        let task = core.new_task("far".into(), "/w/aurora".into(), "Fix the login page\nand keep the place".into(), vec![], vec![]).unwrap();
        let id = task.id();
        let rows = core.tasks();
        assert!(matches!(&rows[..], [r] if r.id == id && r.state == TaskState::Working && r.title == "Fix the login page" && r.more.doing.as_deref() == Some(WAITS)), "{rows:?}");
        drop((task, core));
        let again = Core::new(at, Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        assert!(again.tasks().iter().any(|r| r.id == id), "the task was lost when the app closed");
        let task = again.open_task(id.clone()).unwrap();
        assert_eq!(lock(&task.data).outbox.len(), 1, "the words were lost");
        assert_eq!(task.view(0).title, "Fix the login page");
        let session = id.split_once('/').unwrap().1.to_string();
        let got = again.handle().block_on(again.call("far", json!({"op": "sessions.delete", "sessions": [session]})));
        assert!(got.is_ok(), "{got:?}");
        assert!(again.tasks().is_empty());
        assert!(again.open_task(id).is_err());
        task.unwatch();
        assert!(walk(&dir.join("tasks")).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_task_written_while_away_is_sent_once_when_the_line_is_back() {
        let dir = std::env::temp_dir().join(format!("vouy-sent-{}", random()));
        let core = Core::new(dir.to_string_lossy().into(), Arc::new(Nobody), Arc::new(Nobody)).unwrap();
        let demo = away_from_demo(&core);
        let task = core.new_task(demo::ID.into(), "/work/aurora".into(), "Make the footer blue".into(), vec![], vec![]).unwrap();
        assert!(core.tasks().iter().any(|r| r.id == task.id()));
        core.on_foreground();
        assert!(until(|| task.session_id().is_some() && lock(&task.data).outbox.is_empty()), "the task was not sent");
        let sid = task.session_id().unwrap();
        assert!(until(|| core.tasks().iter().filter(|r| r.id == format!("demo/{sid}")).count() == 1));
        assert!(!core.tasks().iter().any(|r| r.id.contains("/new-")), "a double row");
        assert!(Arc::ptr_eq(&task, &core.open_task(format!("demo/{sid}")).unwrap()));
        assert_eq!(mine(&task).len(), 1);
        assert!(lock(&demo.shelf).queued.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    mod speed {
        use std::collections::HashMap;
        use std::time::{Duration, Instant};

        use super::*;
        use crate::app::{App, Event, Host, Room};
        use crate::markdown::Block;
        use crate::ui::layout::base_font;
        use crate::ui::text::Shaper;
        use crate::ui::{Canvas, Kind as Shown, Node, col, div, hex, one, rich, scroll, span, stack, text};
        use crate::view::{Row, RowKind};

        struct Quiet;

        impl Host for Quiet {
            fn wake(&self) {}

            fn measure(&self, text: String, _: bool, size: f32) -> f32 {
                text.chars().count() as f32 * size
            }

            fn key_get(&self, _: String) -> Option<String> {
                None
            }

            fn key_set(&self, _: String, _: String) -> bool {
                true
            }

            fn key_remove(&self, _: String) {}
        }

        const ANSWER: &str = "Here is what changed in **card.rs**:\n\n- the button shrinks when you press it\n- it springs back with `ease_out`\n\n```rust\nfn press(&mut self) {\n    self.scale = 0.96;\n}\n```\n\n| file | lines |\n|---|---|\n| card.rs | 12 |\n\nTell me if you want the same on the list.";

        fn feed(task: &Task, seq: &mut u64, u: Value) {
            *seq += 1;
            task.heard(&json!({"seq": *seq, "msg": {"update": u}}));
        }

        fn long_task(rows: usize) -> (Arc<Task>, u64) {
            let task = lone(Some("a"));
            let mut seq = 0;
            for turn in 0..rows / 3 {
                feed(&task, &mut seq, json!({"sessionUpdate": "user_message_chunk", "messageId": format!("u{turn}"), "content": {"type": "text", "text": format!("Make the button nicer, step {turn}")}}));
                feed(&task, &mut seq, json!({"sessionUpdate": "tool_call", "toolCallId": format!("r{turn}"), "kind": "read", "title": "Read", "status": "completed", "rawInput": {"path": "/w/src/card.rs"}}));
                feed(&task, &mut seq, json!({"sessionUpdate": "tool_call", "toolCallId": format!("e{turn}"), "kind": "edit", "title": "Edit", "status": "completed", "rawInput": {"path": "/w/src/card.rs", "old_string": "a\nb\n", "new_string": "a\nc\nd\n"}}));
                feed(&task, &mut seq, json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("a{turn}"), "content": {"type": "text", "text": ANSWER.replace("card.rs", &format!("card{turn}.rs")).replace("list.", &format!("list number {turn}."))}}));
            }
            (task, seq)
        }

        fn spans(s: &[crate::markdown::Span]) -> Node {
            rich(s.iter().map(|s| {
                let mut p = span(s.text.clone());
                if s.bold {
                    p = p.weight(600);
                }
                if s.code {
                    p = p.mono();
                }
                p
            }))
        }

        fn draw_row(row: &Row) -> Node {
            match &row.kind {
                RowKind::User { text: t, .. } => div().py(6.).child(div().px(14.).py(9.).round(18.).bg(hex(0x2a2a2a)).child(text(t.clone()))),
                RowKind::Answer { blocks, .. } => col().gap(8.).kids(blocks.iter().map(|b| match b {
                    Block::Text { spans: s, .. } | Block::Heading { spans: s, .. } | Block::Item { spans: s, .. } => spans(s),
                    Block::Code { text: t, .. } => div().p(12.).round(12.).bg(hex(0x111111)).child(text(t.clone()).mono().nowrap()),
                    Block::Table { rows } => col().kids(rows.iter().map(|r| crate::ui::row().gap(12.).kids(r.cells.iter().map(|c| spans(c))))),
                    Block::Rule => div().h(1.),
                    Block::Image { alt, .. } => text(alt.clone()),
                })),
                RowKind::Steps { summary, .. } => div().py(4.).child(text(summary.clone())),
                RowKind::Notice { title, .. } => text(title.clone()),
                RowKind::Error { text: t } => text(t.clone()),
                RowKind::Media { path, .. } => text(path.clone()),
            }
        }

        #[derive(Default)]
        struct Seen {
            rows: HashMap<i64, (u64, Arc<Row>)>,
            order: Vec<i64>,
            seen: u64,
        }

        impl Seen {
            fn take(&mut self, v: TaskView) {
                for row in v.changed {
                    self.rows.insert(row.id, (v.rev, Arc::new(row)));
                }
                self.order = v.order;
                self.seen = v.rev;
            }

            fn tree(&self) -> Node {
                let rows = self.order.iter().filter_map(|id| self.rows.get(id)).map(|(rev, row)| {
                    let row = row.clone();
                    one(row.id, *rev, move || draw_row(&row))
                });
                div().child(scroll().inset(0.).key("list").starts_at_end().child(div().px(20.).child(stack(12., rows))))
            }
        }

        fn ms(d: Duration) -> f64 {
            d.as_secs_f64() * 1000.
        }

        fn rss() -> f64 {
            let all = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            all.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<f64>().ok()).unwrap_or(0.) / 1024.
        }

        fn list_of(canvas: &Canvas) -> (u64, f32, f32) {
            canvas.list().iter().find_map(|i| if let Shown::Scroll { ch, .. } = i.kind { Some((i.id, i.h, ch)) } else { None }).unwrap_or_default()
        }

        #[test]
        #[ignore]
        fn speed() {
            let dir = std::env::temp_dir().join(format!("vouy-speed-{}", std::process::id()));
            let at = dir.display().to_string();
            let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
            for screen in [None, Some("XHome".to_string())] {
                let began = Instant::now();
                let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
                let made = began.elapsed();
                let cmds = app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: screen.clone() });
                let drew = cmds.iter().any(|c| matches!(c, crate::app::Cmd::Draw { .. }));
                println!("start {:?}: app {:.2} ms, start to first patch {:.2} ms (drew {drew})", screen, ms(made), ms(began.elapsed()));
            }
            let font = base_font(hex(0xffffff));
            let began = Instant::now();
            let (task, mut seq) = long_task(2000);
            println!("feeding 2000 rows: {:.1} ms", ms(began.elapsed()));
            let mut opens = Vec::new();
            for _ in 0..7 {
                let task = lone(Some("a"));
                lock(&task.data).session = std::mem::take(&mut lock(&long_task(2000).0.data).session);
                let mut shown = Seen::default();
                let (mut canvas, mut shaper) = (Canvas::default(), Shaper::default());
                let began = Instant::now();
                shown.take(task.view(0));
                canvas.draw(&shown.tree(), 390., 844., &font, 0, &mut shaper);
                opens.push(ms(began.elapsed()));
            }
            opens.sort_by(f64::total_cmp);
            println!("open 2000 rows, fresh each time: median {:.2} ms, best {:.2} ms", opens[3], opens[0]);
            let mut shown = Seen::default();
            let (mut canvas, mut shaper) = (Canvas::default(), Shaper::default());
            let began = Instant::now();
            let v = task.view(0);
            let viewed = began.elapsed();
            let rows = v.order.len();
            shown.take(v);
            let tree = shown.tree();
            let built = began.elapsed();
            let patch = canvas.draw(&tree, 390., 844., &font, 0, &mut shaper);
            println!("open {rows} rows: {:.2} ms (view {:.2} ms, tree {:.2} ms, layout {:.2} ms), {} items sent", ms(began.elapsed()), ms(viewed), ms(built - viewed), ms(began.elapsed() - built), patch.put.len());
            let mut each = Vec::new();
            let mut parts = (Duration::ZERO, Duration::ZERO, Duration::ZERO, Duration::ZERO);
            for n in 0..200 {
                let began = Instant::now();
                feed(&task, &mut seq, json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("a{}", 2000 / 3 - 1), "content": {"type": "text", "text": format!(" more {n}")}}));
                let a = began.elapsed();
                let v = task.view(shown.seen);
                let b = began.elapsed();
                shown.take(v);
                let tree = shown.tree();
                let t = began.elapsed();
                canvas.draw(&tree, 390., 844., &font, 0, &mut shaper);
                let c = began.elapsed();
                drop(tree);
                parts = (parts.0 + a, parts.1 + b - a, parts.2 + c - t, parts.3 + t - b);
                each.push(ms(c));
            }
            each.sort_by(f64::total_cmp);
            println!("streamed update: median {:.3} ms, worst {:.3} ms (apply {:.3}, view {:.3}, screen tree {:.3}, layout {:.3} ms each)", each[100], each[199], ms(parts.0) / 200., ms(parts.1) / 200., ms(parts.3) / 200., ms(parts.2) / 200.);
            let long = "A longer part of the answer with **bold** words and `code` in it, going on for a while.\n\n".repeat(330);
            feed(&task, &mut seq, json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("a{}", 2000 / 3 - 1), "content": {"type": "text", "text": long}}));
            shown.take(task.view(shown.seen));
            canvas.draw(&shown.tree(), 390., 844., &font, 0, &mut shaper);
            let mut each = Vec::new();
            let mut viewing = Duration::ZERO;
            for n in 0..100 {
                let began = Instant::now();
                feed(&task, &mut seq, json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("a{}", 2000 / 3 - 1), "content": {"type": "text", "text": format!(" more {n}")}}));
                let v = task.view(shown.seen);
                viewing += began.elapsed();
                shown.take(v);
                canvas.draw(&shown.tree(), 390., 844., &font, 0, &mut shaper);
                each.push(ms(began.elapsed()));
            }
            each.sort_by(f64::total_cmp);
            println!("streamed update into a 30 KB answer: median {:.3} ms, worst {:.3} ms, view {:.3} ms", each[50], each[99], ms(viewing) / 100.);
            let (id, h, ch) = list_of(&canvas);
            let began = Instant::now();
            let mut steps = 0;
            let mut at = ch - h;
            while at > 0. {
                at = (at - 300.).max(0.);
                canvas.rolled(id, at, true);
                canvas.draw(&shown.tree(), 390., 844., &font, 0, &mut shaper);
                steps += 1;
            }
            println!("scroll top to bottom: {steps} steps, {:.3} ms a step", ms(began.elapsed()) / steps as f64);
            let before = rss();
            let mut keep = Vec::new();
            for _ in 0..10 {
                let (task, _) = long_task(2000);
                let mut shown = Seen::default();
                shown.take(task.view(0));
                let mut canvas = Canvas::default();
                canvas.draw(&shown.tree(), 390., 844., &font, 0, &mut shaper);
                keep.push((task, shown, canvas));
            }
            println!("memory: {:.1} MB before, {:.1} MB after ten long tasks", before, rss());
            let _ = std::fs::remove_dir_all(dir);
        }

        #[test]
        #[ignore]
        fn speed_open() {
            let font = base_font(hex(0xffffff));
            let (task, _) = long_task(2000);
            let mut shown = Seen::default();
            let (mut canvas, mut shaper) = (Canvas::default(), Shaper::default());
            shown.take(task.view(0));
            canvas.draw(&shown.tree(), 390., 844., &font, 0, &mut shaper);
        }

        #[test]
        #[ignore]
        fn speed_stream() {
            let font = base_font(hex(0xffffff));
            let (task, mut seq) = long_task(2000);
            let mut shown = Seen::default();
            let (mut canvas, mut shaper) = (Canvas::default(), Shaper::default());
            shown.take(task.view(0));
            canvas.draw(&shown.tree(), 390., 844., &font, 0, &mut shaper);
            for n in 0..100 {
                feed(&task, &mut seq, json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("a{}", 2000 / 3 - 1), "content": {"type": "text", "text": format!(" more {n}")}}));
                shown.take(task.view(shown.seen));
                canvas.draw(&shown.tree(), 390., 844., &font, 0, &mut shaper);
            }
        }
    }
}
