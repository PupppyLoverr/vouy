use crate::model::*;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

pub const EXTENSION: &str = "vvproj";

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("Could not read '{path}': {source}")]
    Read { path: String, source: io::Error },
    #[error("'{path}' is not a project this version can read: {reason}")]
    Format { path: String, reason: String },
    #[error("'{path}' was saved by a newer version (format {found}, this app reads up to {known}). Update the app to open it.")]
    Newer { path: String, found: u32, known: u32 },
}

#[derive(serde::Serialize)]
struct Saved<'a> {
    /// Where the project was saved, so that a copy in another folder still finds its media.
    folder: String,
    #[serde(flatten)]
    project: &'a Project,
}

/// The format a film is written with. Papers and consents need the newer one: an app that does not know them would open the
/// film and drop them at the next save. Every other film keeps the old one, so older apps open it. In memory it is always 1.
fn format_of(p: &Project) -> u32 {
    if p.papers.is_some() || !p.consents.is_empty() { PAPERS_FORMAT } else { p.version }
}

/// Writes to a temporary file first, so a crash never leaves half a project.
pub fn save(p: &Project, path: &Path) -> io::Result<()> {
    let mut copy = p.clone();
    let base = path.parent().unwrap_or(Path::new("."));
    for m in &mut copy.media {
        let rel = relative(Path::new(&m.path), base);
        if rel != m.path {
            Arc::make_mut(m).path = rel;
        }
    }
    copy.version = format_of(p);
    let folder = fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf()).display().to_string();
    let data = serde_json::to_vec_pretty(&Saved { folder, project: &copy }).map_err(io::Error::other)?;
    // A file that nobody can open must not take the place of a good one.
    serde_json::from_slice::<Project>(&data).map_err(|e| io::Error::other(format!("the project holds a value that cannot be written ({e}). Undo the last steps and save again")))?;
    write_atomic(path, &data)
}

/// Writes a whole file or nothing. The old file stays until the new one is safe on the disk.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    // A link keeps pointing at its file.
    let target = if path.is_symlink() { fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()) } else { path.to_path_buf() };
    let folder = target.parent().filter(|d| !d.as_os_str().is_empty());
    if let Some(d) = folder {
        fs::create_dir_all(d)?;
    }
    let rights = fs::metadata(&target).ok().map(|m| m.permissions());
    if rights.as_ref().is_some_and(|r| r.readonly()) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is read-only"));
    }
    let tmp = target.with_extension(format!("tmp{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let r = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(data)?;
        if let Some(r) = rights {
            f.set_permissions(r)?;
        }
        f.sync_all()?;
        fs::rename(&tmp, &target)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    } else if cfg!(unix)
        && let Some(d) = folder.and_then(|d| File::open(d).ok())
    {
        // Without this a power cut can still bring the old name back.
        let _ = d.sync_all();
    }
    r
}

#[derive(serde::Deserialize)]
struct Head {
    version: Option<u64>,
    #[serde(default)]
    folder: Option<serde_json::Value>,
}

/// Reads a file that should hold a project, and nothing that would never end or fill the memory.
fn read(path: &Path) -> Result<Vec<u8>, LoadError> {
    const LARGEST: u64 = 1 << 30;
    let show = path.display().to_string();
    let info = fs::metadata(path).map_err(|source| LoadError::Read { path: show.clone(), source })?;
    if !info.is_file() || info.len() > LARGEST {
        return Err(LoadError::Format { path: show, reason: if info.is_file() { "it is far too large".into() } else { "it is not a file".into() } });
    }
    fs::read(path).map_err(|source| LoadError::Read { path: show, source })
}

fn check_version(show: &str, head: &Head) -> Result<(), LoadError> {
    let found = head.version.ok_or_else(|| LoadError::Format { path: show.into(), reason: "it has no version".into() })?;
    if found > PAPERS_FORMAT as u64 {
        return Err(LoadError::Newer { path: show.into(), found: found.try_into().unwrap_or(u32::MAX), known: PAPERS_FORMAT });
    }
    Ok(())
}

/// Repairs what earlier versions left behind and refuses what cannot be used.
fn check_project(show: &str, p: &mut Project) -> Result<(), LoadError> {
    let bad = |reason: String| Err(LoadError::Format { path: show.into(), reason });
    if p.sequences.is_empty() {
        return bad("it has no sequences".into());
    }
    p.version = p.version.min(FORMAT_VERSION);
    if p.next_id < 1 << 53 {
        crate::ops::mend(p);
    }
    let faults = crate::query::faults(p);
    match faults.first() {
        Some(f) => bad(format!("{f}{}", if faults.len() > 1 { format!(" and {} more problems", faults.len() - 1) } else { String::new() })),
        None => Ok(()),
    }
}

/// Reads a project and turns media paths into absolute ones.
pub fn load(path: &Path) -> Result<Project, LoadError> {
    let show = path.display().to_string();
    let data = read(path)?;
    let bad = |e: serde_json::Error| LoadError::Format { path: show.clone(), reason: e.to_string() };
    let head: Head = serde_json::from_slice(&data).map_err(bad)?;
    check_version(&show, &head)?;
    let mut p: Project = serde_json::from_slice(&data).map_err(bad)?;
    let before = head.folder.as_ref().and_then(|f| f.as_str()).map(Path::new).filter(|f| f.is_absolute());
    let base = path.parent().map(|b| if b.as_os_str().is_empty() { PathBuf::from(".") } else { b.to_path_buf() }).unwrap_or_default();
    let base = fs::canonicalize(&base).unwrap_or(base);
    for m in &mut p.media {
        if !m.path.is_empty() && !Path::new(&m.path).has_root() && Path::new(&m.path).components().all(|part| !matches!(part, Component::Prefix(_))) {
            let here = normal(&base.join(&m.path));
            let there = before.map(|b| normal(&b.join(&m.path))).filter(|t| !here.exists() && t.exists());
            Arc::make_mut(m).path = there.unwrap_or(here).display().to_string();
        }
    }
    check_project(&show, &mut p)?;
    Ok(p)
}

fn normal(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// `path` as seen from `base`, when both are on the same drive and close together.
fn relative(path: &Path, base: &Path) -> String {
    let keep = path.display().to_string();
    if !path.is_absolute() {
        return keep;
    }
    let Ok(base) = fs::canonicalize(base) else { return keep };
    let (a, b): (Vec<_>, Vec<_>) = (path.components().collect(), base.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if same < 2 || b.len() - same > 3 {
        return keep;
    }
    let mut parts: Vec<String> = vec!["..".into(); b.len() - same];
    parts.extend(a[same..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    parts.join("/")
}

/// Rolling copies of unsaved work.
pub struct Autosave {
    dir: PathBuf,
    keep: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recovered {
    pub file: PathBuf,
    pub project_name: String,
    /// The saved project it belongs to, when there is one.
    pub original: Option<PathBuf>,
    pub modified: SystemTime,
}

/// A session that is open. The system gives the lock free when the program ends, also after a crash.
pub struct Running(PathBuf, #[allow(dead_code)] File);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Envelope {
    original: Option<PathBuf>,
    /// What the saved project was like when this work began on it.
    #[serde(default)]
    base: Option<u64>,
    session: String,
    project: Project,
}

impl Autosave {
    pub fn new(dir: impl Into<PathBuf>, keep: usize) -> Self {
        Autosave { dir: dir.into(), keep: keep.max(1) }
    }

    pub fn write(&self, session: &str, p: &Project, original: Option<&Path>) -> io::Result<PathBuf> {
        self.write_on(session, p, original, None)
    }

    /// Like `write`, with a number that tells whether the saved project has changed since.
    pub fn write_on(&self, session: &str, p: &Project, original: Option<&Path>, base: Option<u64>) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let safe: String = session.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        let mut files = self.files(&safe);
        let next = files.last().and_then(|f| f.file_stem()?.to_str()?.rsplit('_').next()?.parse::<u64>().ok()).unwrap_or(0) + 1;
        let path = self.dir.join(format!("{safe}_{next:06}.autosave"));
        // JSON cannot hold a path that is not text. The copy matters more than where it came from.
        let e = Envelope { original: original.filter(|p| p.to_str().is_some()).map(Path::to_path_buf), base, session: safe, project: Project { version: format_of(p), ..p.clone() } };
        write_atomic(&path, &serde_json::to_vec(&e).map_err(io::Error::other)?)?;
        files.push(path.clone());
        while files.len() > self.keep {
            let _ = fs::remove_file(files.remove(0));
        }
        Ok(path)
    }

    fn files(&self, session: &str) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "autosave") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{session}_"))))
            .collect();
        v.sort();
        v
    }

    fn mark(&self, session: &str) -> PathBuf {
        self.dir.join(format!("{session}.running"))
    }

    /// Marks a session as open until the result is dropped or the program ends in any other way.
    pub fn begin(&self, session: &str) -> Option<Running> {
        fs::create_dir_all(&self.dir).ok()?;
        let path = self.mark(session);
        let lock = File::create(&path).ok()?;
        lock.try_lock().ok()?;
        Some(Running(path, lock))
    }

    /// Whether the program of a session still runs.
    pub fn is_running(&self, session: &str) -> bool {
        File::open(self.mark(session)).is_ok_and(|f| matches!(f.try_lock(), Err(fs::TryLockError::WouldBlock)))
    }

    /// Called after a clean save or close.
    pub fn clear(&self, session: &str) {
        for f in self.files(session) {
            let _ = fs::remove_file(f);
        }
    }

    /// The newest copy of each session left behind by a crash. Leaves out sessions that are still open.
    pub fn leftovers(&self) -> Vec<Recovered> {
        let mut best: std::collections::BTreeMap<String, Recovered> = Default::default();
        let mut files: Vec<PathBuf> = fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "autosave")).collect();
        files.sort();
        // The newest first. Older copies of the same session are read only when it cannot be.
        for file in files.into_iter().rev() {
            let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let session = name.rsplit_once('_').map_or(name.as_str(), |n| n.0);
            if best.contains_key(session) || self.is_running(session) {
                continue;
            }
            let Ok(e) = read_label(&file) else { continue };
            if best.contains_key(&e.session) || self.is_running(&e.session) {
                continue;
            }
            let modified = fs::metadata(&file).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            best.insert(e.session, Recovered { file, project_name: e.project.name, original: e.original, modified });
        }
        best.into_values().collect()
    }

    pub fn recover(file: &Path) -> Result<(Project, Option<PathBuf>), LoadError> {
        Self::recover_on(file).map(|(p, original, _)| (p, original))
    }

    /// Like `recover`, with the number that `write_on` was given.
    pub fn recover_on(file: &Path) -> Result<(Project, Option<PathBuf>, Option<u64>), LoadError> {
        let mut e = read_envelope(file)?;
        check_project(&file.display().to_string(), &mut e.project)?;
        Ok((e.project, e.original, e.base))
    }
}

/// Whose copy this is, without building the project, which takes a while for a long film.
#[derive(serde::Deserialize)]
struct Label {
    original: Option<PathBuf>,
    session: String,
    project: Named,
}

#[derive(serde::Deserialize)]
struct Named {
    #[serde(default)]
    name: String,
    version: Option<u64>,
}

fn read_label(file: &Path) -> Result<Label, LoadError> {
    let show = file.display().to_string();
    let l: Label = serde_json::from_slice(&read(file)?).map_err(|e| LoadError::Format { path: show.clone(), reason: e.to_string() })?;
    check_version(&show, &Head { version: l.project.version, folder: None })?;
    Ok(l)
}

fn read_envelope(file: &Path) -> Result<Envelope, LoadError> {
    #[derive(serde::Deserialize)]
    struct Outer {
        project: Head,
    }
    let show = file.display().to_string();
    let data = read(file)?;
    let bad = |e: serde_json::Error| LoadError::Format { path: show.clone(), reason: e.to_string() };
    check_version(&show, &serde_json::from_slice::<Outer>(&data).map_err(bad)?.project)?;
    serde_json::from_slice(&data).map_err(bad)
}
