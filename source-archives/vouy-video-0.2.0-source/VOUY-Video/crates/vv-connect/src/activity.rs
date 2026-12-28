//! A visible record of what agents, the assistant and providers did.

use crate::redact::redact;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const KEPT: usize = 1000;
const MAX_FILE: u64 = 2 << 20;
const OLD_FILES: usize = 3;
const MAX_TEXT: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    pub id: u64,
    /// Seconds since 1970.
    pub time: u64,
    pub who: String,
    pub what: String,
    /// running, done, failed, waiting, refused.
    pub state: &'static str,
    pub detail: String,
    /// The undo label, when it changed the project.
    pub undo: Option<String>,
}

type Listener = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct Log {
    inner: Mutex<Inner>,
    listeners: Mutex<Vec<Listener>>,
}

#[derive(Default)]
struct Inner {
    last: u64,
    entries: VecDeque<Entry>,
    file: Option<PathBuf>,
    problem: Option<String>,
}

impl Log {
    /// Writes every start and finish as one JSON line to this file too. At 2 MB it is renamed, and three old files are kept.
    pub fn set_file(&self, file: Option<PathBuf>) {
        let mut inner = self.inner.lock();
        inner.file = file;
        inner.problem = None;
    }

    /// Why the file could not be written, if that happened.
    pub fn problem(&self) -> Option<String> {
        self.inner.lock().problem.clone()
    }

    /// Also appends to a file when one is set. Secrets are removed first.
    pub fn start(&self, who: &str, what: &str) -> u64 {
        let id = {
            let mut inner = self.inner.lock();
            inner.last += 1;
            let entry = Entry { id: inner.last, time: now(), who: clean(who), what: clean(what), state: "running", detail: String::new(), undo: None };
            inner.append(&entry);
            inner.entries.push_back(entry);
            if inner.entries.len() > KEPT {
                inner.entries.pop_front();
            }
            inner.last
        };
        self.tell();
        id
    }

    pub fn finish(&self, id: u64, state: &'static str, detail: &str, undo: Option<String>) {
        {
            let mut inner = self.inner.lock();
            let Some(entry) = inner.entries.iter_mut().rev().find(|e| e.id == id) else { return };
            entry.state = state;
            entry.detail = clean(detail);
            entry.undo = undo.map(|u| clean(&u));
            let entry = entry.clone();
            inner.append(&entry);
        }
        self.tell();
    }

    /// Newest first.
    pub fn recent(&self, limit: usize) -> Vec<Entry> {
        self.inner.lock().entries.iter().rev().take(limit).cloned().collect()
    }

    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.listeners.lock().push(Arc::new(f));
    }

    fn tell(&self) {
        let listeners = self.listeners.lock().clone();
        listeners.iter().for_each(|f| f());
    }
}

impl Inner {
    fn append(&mut self, entry: &Entry) {
        let Some(file) = self.file.clone() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = file.parent() {
                crate::credentials::make_private_dir(dir)?;
            }
            if std::fs::metadata(&file).is_ok_and(|m| m.len() >= MAX_FILE) {
                let old = |n: usize| file.with_extension(format!("{n}.jsonl"));
                for n in (1..OLD_FILES).rev() {
                    let _ = std::fs::rename(old(n), old(n + 1));
                }
                std::fs::rename(&file, old(1))?;
            }
            let mut options = std::fs::OpenOptions::new();
            options.append(true).create(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut line = serde_json::to_string(entry)?;
            line.push('\n');
            options.open(&file)?.write_all(line.as_bytes())
        };
        self.problem = write().err().map(|e| format!("The activity file could not be written: {e}."));
    }
}

fn clean(text: &str) -> String {
    let text = redact(text);
    match text.char_indices().nth(MAX_TEXT) {
        Some((at, _)) => format!("{}...", &text[..at]),
        None => text,
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn records_and_tells() {
        let log = Log::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        log.on_change(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        });
        let a = log.start("Claude", "Add a title");
        let b = log.start("Runway", "Make a clip");
        log.finish(a, "done", "1 clip added", Some("Add title".into()));
        log.finish(b, "failed", "refused: Bearer abcdefghijklmnop", None);
        log.finish(999, "done", "", None);
        assert_eq!(calls.load(Ordering::SeqCst), 4);
        let recent = log.recent(10);
        assert_eq!(recent.iter().map(|e| (e.id, e.state)).collect::<Vec<_>>(), [(b, "failed"), (a, "done")]);
        assert_eq!(recent[0].detail, "refused: Bearer [hidden]");
        assert_eq!(recent[1].undo.as_deref(), Some("Add title"));
        assert_eq!(log.recent(1).len(), 1);
        for _ in 0..KEPT + 5 {
            log.start("x", "y");
        }
        assert_eq!(log.recent(usize::MAX).len(), KEPT);
    }

    #[test]
    fn file_rotates_and_holds_no_secret() {
        let dir = crate::testing::folder("activity");
        let file = dir.join("activity.jsonl");
        let log = Log::default();
        log.set_file(Some(file.clone()));
        crate::redact::remember("very-private-value-1");
        let id = log.start("Agent", "Use very-private-value-1");
        log.finish(id, "done", "ok", None);
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.lines().all(|l| serde_json::from_str::<serde_json::Value>(l).is_ok()));
        assert!(text.contains("[hidden]") && !text.contains("very-private"));
        for round in 0..5 {
            std::fs::write(&file, vec![b'\n'; MAX_FILE as usize]).unwrap();
            log.start("Agent", &format!("round {round}"));
        }
        assert!(std::fs::metadata(&file).unwrap().len() < 1000);
        let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["activity.1.jsonl", "activity.2.jsonl", "activity.3.jsonl", "activity.jsonl"]);
        assert_eq!(log.problem(), None);
        log.set_file(Some(file.join("not a folder/x.jsonl")));
        log.start("a", "b");
        assert!(log.problem().is_some());
    }
}
