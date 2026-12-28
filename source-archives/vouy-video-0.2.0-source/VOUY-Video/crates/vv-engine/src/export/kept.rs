//! The queue on disk. Each export has a folder with what was asked for, and a film is written once for all exports of it. A lock
//! on the folder tells other running programs that the export is taken; it goes with the program, however that ends.

use super::{ExportRequest, ExportState};
use crate::parts::{Parts, sha_name};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vv_core::Project;
use vv_core::persist::write_atomic;

/// How long finished exports stay in the list.
const LIST_FOR: u64 = 30 * 24 * 3600;
/// A film nobody needs may belong to an export that another program writes down right now.
const YOUNG: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub id: String,
    pub request: ExportRequest,
    pub state: ExportState,
    /// Seconds since 1970.
    pub added: u64,
    /// The agent that asked, or empty for the person.
    #[serde(default)]
    pub asked_by: String,
    /// Make every part again.
    #[serde(default)]
    pub fresh: bool,
    /// It was only put on the list and never let go.
    #[serde(default)]
    pub held: bool,
    /// Files that may be written over. No others may.
    #[serde(default)]
    pub replaces: Vec<PathBuf>,
    /// It has written files beside the film already.
    #[serde(default)]
    pub begun: bool,
    /// Size and time of the film when it had just been written. The program can end before the export is over.
    #[serde(default)]
    pub written: Option<(u64, u64)>,
    /// Names the film in the folder of films. Empty when it is not needed any more.
    #[serde(default)]
    pub film: String,
    #[serde(default)]
    pub frame: i64,
    #[serde(default)]
    pub frames: i64,
    #[serde(default)]
    pub parts: Parts,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub took: f64,
}

/// Size and time of a file in milliseconds, to know it again.
pub fn stamp(file: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(file).ok()?;
    Some((m.len(), m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// An export that another program left behind.
pub struct Found {
    pub kept: Kept,
    pub lock: File,
    pub project: Option<Arc<Project>>,
}

/// What another program left.
#[derive(Default)]
pub struct Restored {
    pub found: Vec<Found>,
    /// Exports that could not be read.
    pub broken: usize,
}

fn films(dir: &Path) -> PathBuf {
    dir.join("films")
}

fn film_file(dir: &Path, name: &str) -> PathBuf {
    films(dir).join(format!("{name}.vvproj"))
}

/// Takes a new folder. None when nothing can be written there, and the export then lives as long as the program.
pub fn take(dir: &Path) -> Option<(String, File)> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let id = format!("{time}-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    std::fs::create_dir_all(dir.join(&id)).ok()?;
    let lock = File::create(dir.join(&id).join("lock")).ok()?;
    lock.try_lock().ok()?;
    Some((id, lock))
}

fn jobs(dir: &Path) -> Vec<PathBuf> {
    let list = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|d| d.path());
    let mut all: Vec<_> = list.filter(|p| p.is_dir() && p.extension().is_none() && p.file_name().is_some_and(|n| n != "films")).collect();
    all.sort();
    all
}

fn read(dir: &Path) -> Option<Kept> {
    serde_json::from_slice(&std::fs::read(dir.join("job.json")).ok()?).ok()
}

/// Takes over the exports that no running program holds.
pub fn restore(dir: &Path) -> Restored {
    let mut out = Restored::default();
    let mut known: HashMap<String, Arc<Project>> = HashMap::new();
    for d in jobs(dir) {
        let Ok(lock) = File::options().read(true).write(true).create(true).truncate(false).open(d.join("lock")) else { continue };
        if lock.try_lock().is_err() {
            continue;
        }
        let kept = read(&d);
        let written = d.join("job.json").exists();
        let mut film = |name: &str| {
            if !known.contains_key(name) {
                let p: Project = serde_json::from_slice(&std::fs::read(film_file(dir, name)).ok()?).ok()?;
                known.insert(name.into(), Arc::new(p));
            }
            known.get(name).cloned()
        };
        match kept {
            Some(k) if k.state == ExportState::Done || k.film.is_empty() => {
                if k.state == ExportState::Cancelled || now().saturating_sub(k.added) > LIST_FOR {
                    drop(lock);
                    let _ = std::fs::remove_dir_all(&d);
                } else {
                    out.found.push(Found { kept: k, lock, project: None });
                }
            }
            Some(k) if film(&k.film).is_some_and(|p| p.sequence(k.request.sequence).is_some()) => {
                let project = film(&k.film);
                out.found.push(Found { kept: k, lock, project });
            }
            // The program ended before it wrote anything down.
            None if !written => {
                drop(lock);
                let _ = std::fs::remove_dir_all(&d);
            }
            _ => {
                out.broken += 1;
                drop(lock);
                let _ = std::fs::rename(&d, d.with_extension("broken"));
            }
        }
    }
    sweep(dir, YOUNG);
    out.found.sort_by_key(|f| f.kept.added);
    out
}

/// Removes films that no export needs.
fn sweep(dir: &Path, young: Duration) {
    let broken = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|d| d.path()).filter(|p| p.extension().is_some_and(|e| e == "broken"));
    let needed: BTreeSet<String> = jobs(dir).into_iter().chain(broken).filter_map(|d| read(&d)).map(|k| k.film).collect();
    for f in std::fs::read_dir(films(dir)).into_iter().flatten().flatten() {
        let path = f.path();
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let old = f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t >= young));
        if old && !needed.contains(&name) {
            let _ = std::fs::remove_file(path);
        }
    }
}

enum Message {
    Save(Box<Kept>, Option<Arc<Project>>),
    Remove(String),
}

/// Writes the queue down on a thread of its own, so that nobody waits for the drive.
pub struct Keeper {
    tx: Sender<Message>,
    thread: JoinHandle<()>,
}

impl Keeper {
    pub fn start(dir: PathBuf) -> Option<Keeper> {
        let (tx, rx) = channel();
        let work = move || {
            let mut names: HashMap<String, String> = HashMap::new();
            let mut last: Option<(usize, String, Arc<Project>)> = None;
            for m in rx {
                match m {
                    Message::Save(mut k, project) => {
                        if let Some(p) = project {
                            // Several exports are often asked for at once.
                            let at = Arc::as_ptr(&p) as usize;
                            let name = match &last {
                                Some((x, name, _)) if *x == at && film_file(&dir, name).exists() => Some(name.clone()),
                                _ => film(&dir, &p),
                            };
                            // Without its film it cannot go on another time.
                            let Some(name) = name else { continue };
                            last = Some((at, name.clone(), p));
                            names.insert(k.id.clone(), name);
                        }
                        if k.state == ExportState::Done {
                            names.remove(&k.id);
                            k.film.clear();
                        } else if let Some(n) = names.get(&k.id) {
                            k.film = n.clone();
                        } else if k.film.is_empty() {
                            continue;
                        }
                        let _ = write_atomic(&dir.join(&k.id).join("job.json"), &serde_json::to_vec_pretty(&*k).unwrap_or_default());
                        if k.state == ExportState::Done {
                            sweep(&dir, YOUNG);
                        }
                    }
                    Message::Remove(id) => {
                        names.remove(&id);
                        let _ = std::fs::remove_dir_all(dir.join(id));
                        sweep(&dir, YOUNG);
                    }
                }
            }
        };
        let thread = std::thread::Builder::new().name("queue".into()).spawn(work).ok()?;
        Some(Keeper { tx, thread })
    }

    pub fn save(&self, k: Kept, project: Option<Arc<Project>>) {
        let _ = self.tx.send(Message::Save(Box::new(k), project));
    }

    pub fn remove(&self, id: String) {
        let _ = self.tx.send(Message::Remove(id));
    }

    /// Waits until everything is written.
    pub fn close(self) {
        drop(self.tx);
        let _ = self.thread.join();
    }
}

fn film(dir: &Path, p: &Project) -> Option<String> {
    let data = serde_json::to_vec(p).ok()?;
    let name = sha_name(&data);
    let file = film_file(dir, &name);
    if !file.exists() {
        write_atomic(&file, &data).ok()?;
    }
    Some(name)
}
