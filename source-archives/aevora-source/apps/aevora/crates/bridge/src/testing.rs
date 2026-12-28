use crate::api::{Context, Reply, Session, approve, call, decline};
use crate::endpoint::{Endpoint, Request};
use crate::grants::{Access, Canvases, Grant, Grants, Level};
use core_model::store::Writer;
use core_model::workspace::OpenError;
use core_model::{Id, Workspace};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aevora-test-{name}-{}", Id::new("t")));
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// Waits a little for the lock, because a process that another test starts at
/// this moment holds a copy of it until it runs.
pub fn open(dir: &Path) -> Workspace {
    for _ in 0..200 {
        match Workspace::open(dir, Writer::inline()) {
            Err(OpenError::Busy) => std::thread::sleep(std::time::Duration::from_millis(10)),
            other => return other.unwrap(),
        }
    }
    panic!("the workspace stays locked");
}

pub fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let to = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

pub fn everything() -> Access {
    Access { canvases: Canvases::All, level: Level::Edit, may_delete: true, tasks: Level::Edit, notes: Level::Edit }
}

/// A grant in the workspace at `root`, with its secret.
pub fn grant(root: &Path, name: &str, access: Access) -> (Grant, Session) {
    let keys = scratch("keys");
    let grant = Grants::of(root).add(name, access, &keys).unwrap();
    let secret = crate::grants::read_key(&keys, &grant.id).unwrap();
    let session = Session { grant: grant.id.to_string(), secret };
    (grant, session)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Person {
    Allows,
    Declines,
    /// Never answers.
    Away,
}

enum Ring {
    Agent,
    Close,
}

/// Stands in for the app: a thread that has the workspace open and answers
/// agents.
pub struct App {
    bell: Sender<Ring>,
    thread: JoinHandle<usize>,
}

impl App {
    pub fn start(dir: &Path, person: Person, context: Context) -> Self {
        let (bell, rings) = channel();
        let (ready, started) = channel();
        let (dir, wake) = (dir.to_path_buf(), bell.clone());
        let thread = std::thread::spawn(move || {
            let mut ws = open(&dir);
            let context = Context { app_open: true, ..context };
            let endpoint = Endpoint::start(&dir, move || drop(wake.send(Ring::Agent))).unwrap();
            ready.send(()).unwrap();
            let mut waiting: Vec<Request> = Vec::new();
            let mut taken_away = 0;
            while let Ok(Ring::Agent) = rings.recv() {
                let before = waiting.len();
                waiting.retain(|r| !r.is_cancelled());
                taken_away += before - waiting.len();
                for request in endpoint.requests() {
                    match call(&mut ws, &request.session, &context, &request.tool, request.args.clone()) {
                        Reply::Ask(_) if person == Person::Away => waiting.push(request),
                        Reply::Ask(a) if person == Person::Declines => request.reply(decline(&mut ws, &a)),
                        Reply::Ask(a) => request.reply(approve(&mut ws, &context, &a)),
                        reply => request.reply(reply),
                    }
                }
            }
            taken_away
        });
        started.recv().unwrap();
        Self { bell, thread }
    }

    /// Returns how many questions were taken away because the agent stopped
    /// waiting.
    pub fn close(self) -> usize {
        self.bell.send(Ring::Close).unwrap();
        self.thread.join().unwrap()
    }
}
