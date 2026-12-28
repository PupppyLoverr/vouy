//! Changes that agents propose for a file: a copy beside the app's other state, until somebody accepts or rejects it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use vds_doc::{Document, PEER_ID_BITS};

use crate::Editor;
use crate::file::{self, EXTENSION, FileError};
use crate::tools::folder_of;

pub const MAX_TITLE: usize = 100;
/// Proposals of one file that nobody has decided about.
pub const MAX_OPEN: usize = 20;
/// The app reads at most this much of a note.
const MAX_NOTE: u64 = 16 * 1024;
/// Numbers are part of the ids of new layers, which must fit into the numbers of JSON.
const MAX_NUMBER: u32 = 8000;
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const KEEP_CLOSED: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// The agent is still working on it.
    Open,
    /// Finished, and waiting for an answer.
    Ready,
    Accepted,
    Rejected,
    Withdrawn,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Open => "open",
            State::Ready => "ready",
            State::Accepted => "accepted",
            State::Rejected => "rejected",
            State::Withdrawn => "withdrawn",
        }
    }

    pub fn is_waiting(self) -> bool {
        matches!(self, State::Open | State::Ready)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub number: u32,
    pub title: String,
    pub state: State,
}

#[derive(Serialize, Deserialize)]
struct Note {
    title: String,
    state: State,
}

/// The proposals of one file.
#[derive(Clone, Debug)]
pub struct Proposals {
    dir: PathBuf,
}

impl Proposals {
    /// `state` is the data folder of the app. Proposals belong to the path of a file.
    pub fn of(state: &Path, file: &Path) -> Self {
        Self { dir: state.join("proposals").join(folder_of(file)) }
    }

    fn folder(&self, number: u32) -> PathBuf {
        self.dir.join(number.to_string())
    }

    /// The copy that the agent works on.
    pub fn copy(&self, number: u32) -> PathBuf {
        self.folder(number).join(format!("proposal.{EXTENSION}"))
    }

    fn base(&self, number: u32) -> PathBuf {
        self.folder(number).join(format!("base.{EXTENSION}"))
    }

    fn note(&self, number: u32) -> PathBuf {
        self.folder(number).join("note.json")
    }

    pub fn get(&self, number: u32) -> Option<Proposal> {
        let path = self.note(number);
        fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= MAX_NOTE)?;
        let note: Note = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        Some(Proposal { number, title: clean(&note.title), state: note.state })
    }

    fn numbers(&self) -> Vec<u32> {
        let mut out: Vec<u32> = fs::read_dir(&self.dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
        out.sort_unstable();
        out
    }

    /// The oldest first. One whose beginning was cut off by a crash is not listed.
    pub fn list(&self) -> Vec<Proposal> {
        self.numbers().into_iter().filter_map(|n| self.get(n)).collect()
    }

    /// Starts a proposal with a copy of the file content.
    pub fn begin(&self, title: &str, bytes: &[u8]) -> Result<Proposal, FileError> {
        let title = clean(title);
        if title.is_empty() {
            return Err(FileError::Invalid("A proposal needs a title.".into()));
        }
        self.drop_old();
        if self.list().iter().filter(|p| p.state.is_waiting()).count() >= MAX_OPEN {
            return Err(FileError::Invalid(format!("This file has {MAX_OPEN} proposals already. Withdraw one first.")));
        }
        let doc = file::decode(bytes)?;
        let used = doc.nodes.last_key_value().map_or(0, |(id, _)| id.0 >> PEER_ID_BITS);
        make_private(&self.dir).map_err(FileError::write)?;
        let mut number = self.numbers().last().copied().unwrap_or(0).max(u32::try_from(used).unwrap_or(u32::MAX));
        // Making the folder gives the number to one agent only.
        loop {
            number = number.saturating_add(1);
            if number > MAX_NUMBER {
                return Err(FileError::Invalid("This file had too many proposals.".into()));
            }
            match one_private(&self.folder(number)) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(FileError::write(e)),
            }
        }
        let made = file::write_private(&self.base(number), bytes)
            .and_then(|()| file::write_private(&self.copy(number), bytes))
            // The note comes last: without it there is no proposal.
            .and_then(|()| self.write_note(number, &title, State::Open));
        if let Err(e) = made {
            let _ = fs::remove_dir_all(self.folder(number));
            return Err(e);
        }
        Ok(Proposal { number, title, state: State::Open })
    }

    /// When the state changed last.
    pub fn turned_at(&self, number: u32) -> Option<SystemTime> {
        fs::metadata(self.note(number)).and_then(|m| m.modified()).ok()
    }

    fn write_note(&self, number: u32, title: &str, state: State) -> Result<(), FileError> {
        let note = Note { title: title.into(), state };
        file::write_private(&self.note(number), &serde_json::to_vec(&note).map_err(|e| FileError::Invalid(e.to_string()))?)
    }

    /// Moves a proposal on, unless somebody else did so first.
    pub fn turn(&self, number: u32, from: &[State], to: State) -> Result<(), FileError> {
        let now = self.get(number).ok_or_else(|| FileError::Invalid(format!("There is no proposal {number}.")))?;
        if !from.contains(&now.state) {
            return Err(FileError::Invalid(format!("Proposal {number} is {} by now.", now.state.name())));
        }
        self.write_note(number, &now.title, to)
    }

    /// The file as the agent found it, and what the agent made of it.
    pub fn load(&self, number: u32) -> Result<(Document, Document), FileError> {
        // Opened the way the window opens files, so that only real changes count.
        let open = |path: PathBuf| Ok::<_, FileError>(Editor::open(file::load(&path)?.doc).doc);
        Ok((open(self.base(number))?, open(self.copy(number))?))
    }

    /// Removes what was decided long ago, what nobody touched for a month and what never became a proposal.
    fn drop_old(&self) {
        let age = |path: &Path| fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|at| SystemTime::now().duration_since(at).ok());
        let closed: Vec<u32> = self.list().iter().filter(|p| !p.state.is_waiting()).map(|p| p.number).collect();
        let extra = &closed[..closed.len().saturating_sub(KEEP_CLOSED)];
        for number in self.numbers() {
            let folder = self.folder(number);
            let young = [&self.copy(number), &self.note(number), &folder].iter().filter_map(|p| age(p)).any(|a| a < KEEP);
            if extra.contains(&number) || !young {
                let _ = fs::remove_dir_all(&folder);
            }
        }
    }
}

fn clean(title: &str) -> String {
    let words: Vec<&str> = title.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(MAX_TITLE).collect()
}

pub(crate) fn make_private(dir: &Path) -> std::io::Result<()> {
    private(true).create(dir)
}

fn one_private(dir: &Path) -> std::io::Result<()> {
    private(false).create(dir)
}

fn private(parents: bool) -> fs::DirBuilder {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(parents);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}
