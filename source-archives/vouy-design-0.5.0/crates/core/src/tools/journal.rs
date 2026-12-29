//! Earlier states of the files that tools changed, so that a change can be taken back.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use crate::file::{self, FileError};

const MAX_STATES: usize = 20;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Holds one folder per design file, and in it the state before each change,
/// named by the digest of the file that the change made.
#[derive(Clone, Debug)]
pub struct Journal {
    dir: PathBuf,
}

struct State {
    number: u64,
    made: String,
    path: PathBuf,
}

/// Why there is nothing to take back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    Empty,
    ChangedSince,
}

impl Journal {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn folder(&self, file: &Path) -> PathBuf {
        self.dir.join(&hex(&Sha256::digest(file.as_os_str().as_encoded_bytes()))[..32])
    }

    /// The states of a file, oldest first.
    fn states(&self, file: &Path) -> Vec<State> {
        let entries = fs::read_dir(self.folder(file)).into_iter().flatten().flatten();
        let read = |path: PathBuf| {
            let (number, made) = path.file_name()?.to_str()?.split_once('-')?;
            Some(State { number: number.parse().ok()?, made: made.to_string(), path: path.clone() })
        };
        let mut states: Vec<State> = entries.filter_map(|e| read(e.path())).filter(|s| s.made.len() == 64).collect();
        states.sort_by_key(|s| s.number);
        states
    }

    /// Notes that `after` is about to take the place of `before`. Returns where, to forget it when that fails.
    pub fn record(&self, file: &Path, before: &[u8], after: &[u8]) -> Result<PathBuf, FileError> {
        let folder = self.folder(file);
        make_private(&folder).map_err(FileError::write)?;
        self.drop_old();
        let mut states = self.states(file);
        let number = states.last().map_or(1, |s| s.number.saturating_add(1));
        let path = folder.join(format!("{number}-{}", hex(&Sha256::digest(after))));
        file::write_private(&path, before)?;
        let mut room = MAX_BYTES.saturating_sub(before.len() as u64);
        let mut kept = 1;
        while let Some(s) = states.pop() {
            let size = fs::metadata(&s.path).map_or(0, |m| m.len());
            kept += 1;
            if kept > MAX_STATES || size > room {
                room = 0;
                let _ = fs::remove_file(&s.path);
            } else {
                room -= size;
            }
        }
        Ok(path)
    }

    /// The state before the change that made the file with this digest, and where it is kept.
    pub fn before(&self, file: &Path, digest: &[u8; 32]) -> Result<(PathBuf, Vec<u8>), Gone> {
        let mut states = self.states(file);
        if states.is_empty() {
            return Err(Gone::Empty);
        }
        let now = hex(digest);
        states.retain(|s| s.made == now);
        let path = states.pop().ok_or(Gone::ChangedSince)?.path;
        let bytes = fs::read(&path).map_err(|_| Gone::Empty)?;
        Ok((path, bytes))
    }

    /// Removes the states of files that no tool has changed for a month.
    fn drop_old(&self) {
        for folder in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let old = folder.metadata().and_then(|m| m.modified()).is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age > KEEP));
            if old {
                let _ = fs::remove_dir_all(folder.path());
            }
        }
    }
}

fn make_private(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::TempDir;

    fn digest(bytes: &[u8]) -> [u8; 32] {
        Sha256::digest(bytes).into()
    }

    #[test]
    fn states_go_back_one_by_one() {
        let dir = TempDir::new();
        let (j, file) = (Journal::new(dir.join("undo")), Path::new("/x/a.vouydesign"));
        assert_eq!(j.before(file, &digest(b"0")).unwrap_err(), Gone::Empty);
        for i in 0..30u8 {
            j.record(file, &[i], &[i + 1]).unwrap();
        }
        let mut now = vec![30u8];
        let mut steps = 0;
        while let Ok((path, bytes)) = j.before(file, &digest(&now)) {
            fs::remove_file(path).unwrap();
            assert_eq!(bytes, [now[0] - 1]);
            now = bytes;
            steps += 1;
        }
        assert_eq!(steps, MAX_STATES);
    }

    #[test]
    fn other_changes_and_other_files_are_told_apart() {
        let dir = TempDir::new();
        let j = Journal::new(dir.join("undo"));
        let (a, b) = (Path::new("/x/a.vouydesign"), Path::new("/x/b.vouydesign"));
        j.record(a, b"1", b"2").unwrap();
        assert_eq!(j.before(a, &digest(b"3")).unwrap_err(), Gone::ChangedSince);
        assert_eq!(j.before(b, &digest(b"2")).unwrap_err(), Gone::Empty);
        // The same content twice: the later change is the one to take back.
        j.record(a, b"2", b"1").unwrap();
        j.record(a, b"1x", b"2").unwrap();
        assert_eq!(j.before(a, &digest(b"2")).unwrap().1, b"1x");
    }

    #[cfg(unix)]
    #[test]
    fn states_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new();
        let j = Journal::new(dir.join("undo"));
        let path = j.record(Path::new("/x/a.vouydesign"), b"1", b"2").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
        assert_eq!(fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o077, 0);
    }
}
