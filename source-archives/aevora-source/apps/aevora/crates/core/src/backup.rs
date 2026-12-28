//! The whole workspace in one zip file, and back.
//!
//! The first entry, `backup.json`, says what the file is. The others have the
//! same paths as in the workspace. The trash, the lock and everything that
//! belongs to agents stay out, and a file that has them is refused.

use crate::pages::relative;
use crate::store::Notice;
use crate::{Workspace, brand, fsx, time};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use zip::write::{FullFileOptions, SimpleFileOptions};
use zip::{CompressionMethod, DateTime, ExtraField, ZipArchive, ZipWriter};

const FORMAT: &str = "aevora-backup";
const VERSION: u32 = 1;
const MARKER: &str = "backup.json";
const FOLDERS: [&str; 4] = ["notes", "documents", "canvases", "attachments"];
const STATE: &str = "state.json";

const MAX_ENTRIES: usize = 300_000;
const MAX_BYTES: u64 = 256 * 1024 * 1024 * 1024;
const MAX_NAME: usize = 1024;
/// Small backups may shrink as much as they like. Above this size the content
/// may be at most `MAX_RATIO` times as large as the file.
const ANY_RATIO_BYTES: u64 = 64 * 1024 * 1024;
const MAX_RATIO: u64 = 100;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub files: usize,
    pub bytes: u64,
}

#[derive(Serialize, Deserialize)]
struct Marker {
    format: String,
    version: u32,
    #[serde(default)]
    app: String,
    created: Timestamp,
    files: usize,
}

/// Writes the whole workspace to one zip file, without the trash and caches.
/// An older file at `to` is replaced when the new one is complete and checked.
pub fn export(ws: &mut Workspace, to: &Path) -> Result<Contents, String> {
    ws.save_and_wait().map_err(|e| format!("The last changes could not be saved, so there is no backup: {e}"))?;
    let (dir, name) = place(to)?;
    if dir.starts_with(ws.root()) {
        return Err("Choose a place outside the workspace folder.".into());
    }
    if to.is_dir() {
        return Err("There is a folder with this name.".into());
    }
    let found = Found::in_workspace(ws)?;
    let temp = temporary(&dir, &name);
    let result = write_zip(&found, &temp).and_then(|written| {
        let read = check(&temp)?;
        if read != written {
            return Err("The backup is not complete.".into());
        }
        fs::rename(&temp, dir.join(&name)).map_err(|e| format!("Could not write the backup: {e}"))?;
        fsx::sync_dir(&dir);
        Ok(read)
    });
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    if result.is_ok() && !found.left_out.is_empty() {
        let list = found.left_out.join(", ");
        ws.notices.push(Notice::warning(format!("These files are not in the backup: {list}.")));
    }
    result
}

/// Reads a backup and checks it without writing anything.
pub fn check(from: &Path) -> Result<Contents, String> {
    let mut zip = open(from)?;
    read_all(&mut zip, None)
}

/// Unpacks a backup into `to`, which must be new or empty. The folder appears
/// when everything in it is complete.
pub fn restore(from: &Path, to: &Path) -> Result<Contents, String> {
    let (dir, name) = place(to)?;
    let target = dir.join(&name);
    if !is_free(&target) {
        return Err("Choose a new or empty folder. Nothing is ever put over existing files.".into());
    }
    let mut zip = open(from)?;
    let temp = temporary(&dir, &name);
    let failed = |e: io::Error| format!("Could not write to {}: {e}", target.display());
    let result = fsx::create_private_dir(&temp).map_err(failed).and_then(|()| {
        let contents = read_all(&mut zip, Some(&temp))?;
        if target.is_dir() {
            fs::remove_dir(&target).map_err(failed)?;
        }
        fs::rename(&temp, &target).map_err(failed)?;
        fsx::sync_dir(&dir);
        Ok(contents)
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    result
}

/// The real folder that `path` is in, and its name there.
fn place(path: &Path) -> Result<(PathBuf, String), String> {
    let name = path.file_name().and_then(|n| n.to_str()).ok_or("Choose a name that can be read as text.")?;
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let dir = dir.canonicalize().map_err(|e| format!("Could not open {}: {e}", dir.display()))?;
    Ok((dir, name.to_string()))
}

fn temporary(dir: &Path, name: &str) -> PathBuf {
    let short: String = name.chars().take(40).collect();
    dir.join(format!(".{short}.{}.tmp", crate::Id::new("b")))
}

fn is_free(path: &Path) -> bool {
    match path.symlink_metadata() {
        Ok(info) => info.is_dir() && fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none()),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

// Writing

/// What goes into a backup, with the paths as they are written there.
#[derive(Default)]
struct Found {
    files: Vec<(String, PathBuf)>,
    empty_folders: Vec<String>,
    left_out: Vec<String>,
}

impl Found {
    fn in_workspace(ws: &Workspace) -> Result<Self, String> {
        let mut this = Self::default();
        let root = ws.root();
        for path in entries(root)? {
            if path.extension().is_some_and(|e| e == "json") && path.is_file() && !path.ends_with(MARKER) {
                this.add(root, &path)?;
            }
        }
        for name in FOLDERS {
            let path = root.join(name);
            // It may itself be a link to another place, which the app follows.
            if path.is_dir() {
                this.add_folder(root, &path, name.into())?;
            } else {
                this.add(root, &path)?;
            }
        }
        let state = ws.hidden().join(STATE);
        if state.is_file() {
            this.add(root, &state)?;
        }
        Ok(this)
    }

    fn add(&mut self, root: &Path, path: &Path) -> Result<(), String> {
        let name = relative(root, path).filter(|n| !n.contains('\\') && !n.contains(char::is_control));
        let kind = match path.symlink_metadata() {
            Ok(info) => info.file_type(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("Could not read {}: {error}", path.display())),
        };
        let Some(name) = name.filter(|n| n.len() <= MAX_NAME && !kind.is_symlink()) else {
            self.left_out.push(path.strip_prefix(root).unwrap_or(path).display().to_string());
            return Ok(());
        };
        if path.file_name().and_then(|n| n.to_str()).is_some_and(fsx::is_leftover) {
            return Ok(());
        }
        if kind.is_file() {
            self.files.push((name, path.into()));
        } else if kind.is_dir() {
            self.add_folder(root, path, name)?;
        }
        Ok(())
    }

    fn add_folder(&mut self, root: &Path, path: &Path, name: String) -> Result<(), String> {
        let inside = entries(path)?;
        if inside.is_empty() {
            self.empty_folders.push(name);
        }
        inside.iter().try_for_each(|path| self.add(root, path))
    }
}

fn entries(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let read = || fs::read_dir(dir)?.map(|entry| entry.map(|e| e.path())).collect::<io::Result<Vec<_>>>();
    let mut out = read().map_err(|e| format!("Could not read {}: {e}", dir.display()))?;
    out.sort();
    Ok(out)
}

fn write_zip(found: &Found, to: &Path) -> Result<Contents, String> {
    let failed = |e: &dyn std::fmt::Display| format!("Could not write the backup: {e}");
    let file = fsx::create_private(to).map_err(|e| failed(&e))?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let mut contents = Contents { files: found.files.len(), bytes: 0 };
    let marker = Marker {
        format: FORMAT.into(),
        version: VERSION,
        app: format!("{} {}", brand::NAME, brand::VERSION),
        created: time::now(),
        files: found.files.len(),
    };
    let marker = serde_json::to_vec_pretty(&marker).map_err(|e| failed(&e))?;
    let options = SimpleFileOptions::default().unix_permissions(0o600);
    zip.start_file(MARKER, options).map_err(|e| failed(&e))?;
    zip.write_all(&marker).map_err(|e| failed(&e))?;
    for name in &found.empty_folders {
        zip.add_directory(name.as_str(), SimpleFileOptions::default().unix_permissions(0o700))
            .map_err(|e| failed(&e))?;
    }
    for (name, path) in &found.files {
        contents.bytes += write_file(&mut zip, name, path).map_err(|e| format!("Could not back up {name}: {e}"))?;
    }
    let file = zip.finish().map_err(|e| failed(&e))?.into_inner().map_err(|e| failed(&e))?;
    file.sync_all().map_err(|e| failed(&e))?;
    Ok(contents)
}

fn write_file(zip: &mut ZipWriter<BufWriter<File>>, name: &str, path: &Path) -> io::Result<u64> {
    let mut file = File::open(path)?;
    let info = file.metadata()?;
    // Pictures and documents are compressed already.
    let stored = name.starts_with("attachments/");
    let mut options = FullFileOptions::default()
        .compression_method(if stored { CompressionMethod::Stored } else { CompressionMethod::Deflated })
        .large_file(info.len() >= u64::from(u32::MAX) / 2)
        .unix_permissions(0o600);
    if let Ok(changed) = info.modified() {
        let ticks = to_ticks(changed);
        options = options.last_modified_time(clock_time(changed)).with_ntfs_times(ticks, ticks, ticks)?;
    }
    zip.start_file(name, options)?;
    io::copy(&mut file, zip)
}

/// Seconds from 1601 to 1970. Zip files count from the first one, in steps
/// of 100 ns, when a time has to be exact.
const TO_1970: u64 = 11_644_473_600;
const TICKS: u64 = 10_000_000;

fn to_ticks(time: SystemTime) -> u64 {
    let since = time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    (since.as_secs().saturating_add(TO_1970)).saturating_mul(TICKS) + u64::from(since.subsec_nanos() / 100)
}

fn from_ticks(ticks: u64) -> Option<SystemTime> {
    let seconds = (ticks / TICKS).checked_sub(TO_1970)?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::new(seconds, (ticks % TICKS) as u32 * 100))
}

/// The local time that other programs show for a file in the zip.
fn clock_time(time: SystemTime) -> DateTime {
    let shown = Timestamp::try_from(time).ok().and_then(|t| {
        let t = time::local(t);
        let part = |n: i8| n.unsigned_abs();
        let (date, clock) = (t.date(), t.time());
        DateTime::from_date_and_time(
            date.year().unsigned_abs(),
            part(date.month()),
            part(date.day()),
            part(clock.hour()),
            part(clock.minute()),
            part(clock.second()),
        )
        .ok()
    });
    shown.unwrap_or(DateTime::DEFAULT)
}

// Reading

type Zip = ZipArchive<BufReader<File>>;

struct Listed {
    name: String,
    size: u64,
    is_dir: bool,
}

fn damaged(problem: impl std::fmt::Display) -> String {
    format!("The backup is damaged: {problem}")
}

fn open(from: &Path) -> Result<Zip, String> {
    let file = File::open(from).map_err(|e| format!("Could not open {}: {e}", from.display()))?;
    if !file.metadata().is_ok_and(|info| info.is_file()) {
        return Err(format!("{} is not a file.", from.display()));
    }
    ZipArchive::new(BufReader::new(file)).map_err(|_| "This is not a complete zip file.".to_string())
}

/// Reads every entry to its end and writes it below `to` when that is given.
/// Names, sizes and checksums are all checked on the way.
fn read_all(zip: &mut Zip, to: Option<&Path>) -> Result<Contents, String> {
    let marker = read_marker(zip)?;
    let list = list(zip)?;
    let mut contents = Contents::default();
    let mut written = Vec::new();
    let mut buffer = vec![0; 128 * 1024];
    for (at, listed) in list.iter().enumerate().filter(|(_, l)| l.name != MARKER) {
        let path = match to {
            Some(root) => Some(fsx::join_inside(root, &listed.name).ok_or_else(|| damaged(&listed.name))?),
            None => None,
        };
        if listed.is_dir {
            if let Some(path) = &path {
                fsx::create_private_dir(path).map_err(|e| format!("Could not write {}: {e}", listed.name))?;
            }
            continue;
        }
        read_entry(zip, at, listed, path.as_deref(), &mut buffer)?;
        contents.files += 1;
        contents.bytes += listed.size;
        written.extend(path);
    }
    if contents.files != marker.files {
        return Err(damaged(format!("it has {} files and should have {}", contents.files, marker.files)));
    }
    if !list.iter().any(|l| l.name == "workspace.json") {
        return Err(damaged("workspace.json is missing"));
    }
    sync_all(&written).map_err(|e| format!("Could not write the files: {e}"))?;
    Ok(contents)
}

fn read_marker(zip: &mut Zip) -> Result<Marker, String> {
    let not_ours = || format!("This is not a backup of {}.", brand::NAME);
    let entry = zip.by_name(MARKER).map_err(|_| not_ours())?;
    let mut bytes = Vec::new();
    entry.take(64 * 1024).read_to_end(&mut bytes).map_err(damaged)?;
    let marker: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| not_ours())?;
    if marker["format"] != FORMAT {
        return Err(not_ours());
    }
    match marker["version"].as_u64() {
        Some(version) if version > u64::from(VERSION) => {
            Err(format!("This backup was made by a newer version of {} (format {version}).", brand::NAME))
        }
        Some(1..) => serde_json::from_value(marker).map_err(damaged),
        _ => Err(damaged("it has no version")),
    }
}

/// All entries, after a check of everything that can be known without
/// unpacking them.
fn list(zip: &mut Zip) -> Result<Vec<Listed>, String> {
    if zip.len() > MAX_ENTRIES {
        return Err(format!("The backup has more than {MAX_ENTRIES} files."));
    }
    if zip.has_overlapping_entries().map_err(damaged)? {
        return Err(damaged("two files share the same place in it"));
    }
    let (mut out, mut names) = (Vec::with_capacity(zip.len()), HashSet::new());
    let (mut size, mut packed) = (0u64, 0u64);
    for at in 0..zip.len() {
        let entry = zip.by_index_raw(at).map_err(damaged)?;
        let name = entry.name().map_err(|_| damaged("a file name is not readable"))?.into_owned();
        let is_dir = entry.is_dir();
        if entry.encrypted() || entry.is_symlink() || !(is_dir || entry.is_file()) || !belongs(&name, is_dir) {
            return Err(damaged(format!("\"{}\" does not belong in a backup", name.escape_debug())));
        }
        size = size.saturating_add(entry.size());
        packed = packed.saturating_add(entry.compressed_size());
        if !names.insert(name.trim_end_matches('/').to_string()) {
            return Err(damaged(format!("{name} is in it twice")));
        }
        out.push(Listed { name, size: entry.size(), is_dir });
    }
    if size > MAX_BYTES || (size > ANY_RATIO_BYTES && size / MAX_RATIO > packed) {
        return Err("The backup would unpack to far more than it should hold.".into());
    }
    Ok(out)
}

/// Whether a path is one that `export` writes. That also rules out absolute
/// paths, `..` and anything for agents.
fn belongs(name: &str, is_dir: bool) -> bool {
    let path = if is_dir { name.strip_suffix('/').unwrap_or(name) } else { name };
    let is_plain = |part: &str| !part.is_empty() && part != "." && part != "..";
    if name.len() > MAX_NAME + 1 || path.contains('\\') || path.contains(char::is_control) {
        return false;
    }
    if !path.split('/').all(is_plain) {
        return false;
    }
    match path.split_once('/') {
        None => (is_dir && FOLDERS.contains(&path)) || (!is_dir && path.ends_with(".json")),
        Some((top, STATE)) if top.strip_prefix('.') == Some(brand::SLUG) => !is_dir,
        Some((top, _)) => FOLDERS.contains(&top),
    }
}

fn read_entry(zip: &mut Zip, at: usize, listed: &Listed, to: Option<&Path>, buffer: &mut [u8]) -> Result<(), String> {
    let name = &listed.name;
    let entry = zip.by_index(at).map_err(|e| damaged(format!("{name}: {e}")))?;
    let changed = entry.extra_data_fields().find_map(|field| match field {
        ExtraField::Ntfs(times) => from_ticks(times.mtime()),
        _ => None,
    });
    let mut entry = entry.take(listed.size.saturating_add(1));
    let mut out: Box<dyn Write> = match to {
        Some(path) => {
            let parent = path.parent().unwrap_or(path);
            let file = fsx::create_private_dir(parent).and_then(|()| fsx::create_private(path));
            Box::new(file.map_err(|e| format!("Could not write {name}: {e}"))?)
        }
        None => Box::new(io::sink()),
    };
    let read = copy(&mut entry, &mut out, name, buffer)?;
    if read != listed.size {
        return Err(damaged(format!("{name} has another size than it says")));
    }
    drop(out);
    if let (Some(path), Some(changed)) = (to, changed) {
        let set = File::options().write(true).open(path).and_then(|file| file.set_modified(changed));
        set.map_err(|e| format!("Could not write {name}: {e}"))?;
    }
    Ok(())
}

/// Like `io::copy`, but tells a damaged backup from a full disk.
fn copy(from: &mut impl Read, to: &mut dyn Write, name: &str, buffer: &mut [u8]) -> Result<u64, String> {
    let mut total = 0;
    loop {
        let n = from.read(buffer).map_err(|e| damaged(format!("{name}: {e}")))?;
        if n == 0 {
            return Ok(total);
        }
        to.write_all(&buffer[..n]).map_err(|e| format!("Could not write {name}: {e}"))?;
        total += n as u64;
    }
}

/// Makes sure that new files are on the disk, several at once.
fn sync_all(paths: &[PathBuf]) -> io::Result<()> {
    let sync = |part: &[PathBuf]| {
        part.iter().try_for_each(|path| File::options().write(true).open(path).and_then(|file| file.sync_all()))
    };
    std::thread::scope(|scope| {
        let running: Vec<_> =
            paths.chunks(paths.len().div_ceil(8).max(1)).map(|part| scope.spawn(move || sync(part))).collect();
        let failed = |_| Err(io::Error::other("a writer stopped"));
        running.into_iter().try_for_each(|thread| thread.join().unwrap_or_else(failed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::{Event, When};
    use crate::canvas::{Edge, End, Info, Kind, Node};
    use crate::fsx::scratch;
    use crate::pages::Shelf;
    use crate::projects::{Project, Tint};
    use crate::store::Writer;
    use crate::tasks::Task;
    use crate::{Actor, Id, Ref, RefKind};

    fn workspace(name: &str) -> Workspace {
        Workspace::open(&scratch(name), Writer::inline()).unwrap()
    }

    fn full(name: &str) -> (Workspace, Id) {
        let dir = scratch(name);
        fs::create_dir_all(dir.join("notes/Plain/Empty")).unwrap();
        fs::write(dir.join("notes/Plain/by hand.md"), "No front matter, caf\u{e9}.").unwrap();
        let past = SystemTime::UNIX_EPOCH + Duration::new(1_600_000_000, 123_456_700);
        File::options().write(true).open(dir.join("notes/Plain/by hand.md")).unwrap().set_modified(past).unwrap();
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        let project = ws.put("Add", Project::new("House", Tint::Blue));
        ws.put("Add", Task { project: Some(project), tags: vec!["t".into()], ..Task::new("Call") });
        let day = jiff::civil::date(2027, 1, 5);
        ws.put("Add", Event::new("Dinner", When::Day { first: day, last: day }));
        ws.pages.create(Shelf::Documents, "Work/\u{65e5}\u{672c}", "Plan", "# Plan\n\n![](attachments/a.png)");
        crate::import::attachment_bytes(&mut ws, b"\x89PNG\r\n\x1a\nx", "a.png").unwrap();
        let canvas = ws.boards.create(Info::new("Board"));
        ws.save();
        let mut draft = ws.boards.get_mut(&canvas).unwrap().edit(Actor::Agent("Helper".into()), "Add");
        let a = draft.put(Node::new(Kind::Sticky { text: "One".into() }, 1.5, 2.5));
        let b = draft.put(Node::new(Kind::Card { title: "Two".into(), text: "2".into() }, 9.0, 9.0));
        draft.put_edge(Edge { label: "to".into(), ..Edge::new(End::on(a), End::on(b)) });
        draft.commit().unwrap();
        ws.set_state("view", serde_json::json!({"page": 1}));
        let gone = ws.put("Add", Task::new("Gone"));
        ws.remove(&[Ref::new(RefKind::Task, gone)]);
        fs::create_dir_all(ws.hidden().join("agents")).unwrap();
        fs::write(ws.hidden().join("agents/grants.json"), "secret").unwrap();
        (ws, canvas)
    }

    type Shown = (Vec<String>, Vec<Node>, Vec<Edge>, String);

    /// Everything that a person can see, in a fixed order.
    fn everything(ws: &mut Workspace, canvas: &Id) -> Shown {
        let ids: Vec<Id> = ws.pages.iter().map(|p| p.id.clone()).collect();
        let mut pages: Vec<String> = ids
            .iter()
            .map(|id| {
                let body = ws.pages.body(id).unwrap();
                let p = ws.pages.get(id).unwrap();
                format!("{id} {} {} {:?} {} {} {body}", p.folder, p.title, p.all_tags, p.created, p.updated)
            })
            .collect();
        pages.sort();
        let folders = ws.pages.folders(Shelf::Notes).join(",");
        let records = format!(
            "{:?} {:?} {:?} {folders} {:?}",
            ws.tasks.items(),
            ws.projects.items(),
            ws.events.items(),
            ws.state("view")
        );
        let board = ws.boards.open(canvas, &mut Vec::new()).unwrap();
        let mut edges: Vec<Edge> = board.edges().cloned().collect();
        edges.sort_by(|a, b| a.id.cmp(&b.id));
        let shown = format!("{records} {:?} {:?}", board.info(), board.log());
        let nodes = board.nodes().cloned().collect();
        (pages, nodes, edges, shown)
    }

    #[test]
    fn a_full_workspace_comes_back_equal() {
        let (mut ws, canvas) = full("backup-full");
        ws.pages.create(Shelf::Notes, "", "Not saved yet", "new");
        let out = scratch("backup-full-to");
        let file = out.join("My backup.zip");
        let contents = export(&mut ws, &file).unwrap();
        assert!(contents.files > 10 && contents.bytes > 1000, "{contents:?}");
        assert_eq!(check(&file).unwrap(), contents);
        fs::create_dir(out.join("back")).unwrap();
        assert_eq!(restore(&file, &out.join("back")).unwrap(), contents);
        assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
        let back = out.join("back");
        assert!(!back.join(MARKER).exists());
        assert_eq!(fs::read_dir(back.join(".aevora")).unwrap().count(), 1);
        assert!(back.join("notes/Plain/Empty").is_dir());
        let mut again = Workspace::open(&back, Writer::inline()).unwrap();
        assert_eq!(everything(&mut again, &canvas), everything(&mut ws, &canvas));
        assert_eq!(fs::read(again.attachments().join("a.png")).unwrap(), b"\x89PNG\r\n\x1a\nx");
        assert!(again.notices.is_empty() && again.trash.entries().is_empty());
    }

    #[test]
    fn a_new_backup_replaces_the_old_one_only_when_it_is_complete() {
        let mut ws = workspace("backup-replace");
        let out = scratch("backup-replace-to");
        let file = out.join("a.zip");
        fs::write(&file, "old").unwrap();
        assert!(check(&file).is_err());
        export(&mut ws, &file).unwrap();
        assert!(check(&file).is_ok());
        fs::create_dir(out.join("folder.zip")).unwrap();
        assert!(export(&mut ws, &out.join("folder.zip")).is_err());
        assert!(export(&mut ws, &out.join("nowhere/a.zip")).is_err());
        let inside = ws.root().join("notes/a.zip");
        assert!(export(&mut ws, &inside).is_err());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
        assert_eq!(fs::read_dir(ws.root().join("notes")).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed_and_are_mentioned() {
        use std::os::unix::fs::PermissionsExt;
        let mut ws = workspace("backup-links");
        let out = scratch("backup-links-to");
        fs::write(out.join("secret"), "secret").unwrap();
        std::os::unix::fs::symlink(out.join("secret"), ws.root().join("attachments/link.txt")).unwrap();
        std::os::unix::fs::symlink(&out, ws.root().join("notes/folder")).unwrap();
        let file = out.join("a.zip");
        export(&mut ws, &file).unwrap();
        assert!(ws.notices.iter().any(|n| n.text.contains("attachments/link.txt") && n.text.contains("notes/folder")));
        restore(&file, &out.join("back")).unwrap();
        assert_eq!(fs::read_dir(out.join("back/attachments")).map_or(0, |d| d.count()), 0);
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        std::os::unix::fs::symlink(out.join("other"), out.join("link")).unwrap();
        assert!(restore(&file, &out.join("link")).is_err());
    }

    #[test]
    fn restore_never_writes_over_anything() {
        let mut ws = workspace("backup-over");
        let out = scratch("backup-over-to");
        let file = out.join("a.zip");
        export(&mut ws, &file).unwrap();
        fs::create_dir(out.join("used")).unwrap();
        fs::write(out.join("used/mine.txt"), "mine").unwrap();
        assert!(restore(&file, &out.join("used")).is_err());
        assert!(restore(&file, &file).is_err());
        assert!(restore(&file, &out.join("no/such/parent")).is_err());
        assert_eq!(fs::read_to_string(out.join("used/mine.txt")).unwrap(), "mine");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
    }

    #[test]
    fn a_changed_or_cut_off_file_is_noticed() {
        let mut ws = workspace("backup-damage");
        ws.pages.create(Shelf::Notes, "", "Long", &"some text to pack ".repeat(500));
        crate::import::attachment_bytes(&mut ws, &[7; 5000], "a.bin").unwrap();
        let out = scratch("backup-damage-to");
        let file = out.join("a.zip");
        export(&mut ws, &file).unwrap();
        let good = fs::read(&file).unwrap();
        let bad = out.join("bad.zip");
        for at in (40..good.len()).step_by(good.len() / 60) {
            let mut bytes = good.clone();
            bytes[at] ^= 0x55;
            fs::write(&bad, &bytes).unwrap();
            if let Ok(contents) = restore(&bad, &out.join("back")) {
                assert_eq!(contents, check(&file).unwrap());
                let text = fs::read(out.join("back/attachments/a.bin")).unwrap();
                assert_eq!(text, [7; 5000]);
                fs::remove_dir_all(out.join("back")).unwrap();
            }
        }
        for len in [0, 10, good.len() / 2, good.len() - 1] {
            fs::write(&bad, &good[..len]).unwrap();
            assert!(check(&bad).is_err() && restore(&bad, &out.join("back")).is_err());
        }
        let at = good.windows(100).position(|w| w == [7; 100]).unwrap();
        let mut bytes = good.clone();
        bytes[at] = 8;
        fs::write(&bad, &bytes).unwrap();
        assert!(check(&bad).unwrap_err().contains("attachments/a.bin"));
        assert!(restore(&bad, &out.join("back")).is_err());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
    }

    enum Put<'a> {
        File(&'a str, &'a [u8]),
        Link(&'a str, &'a str),
        Zeros(&'a str, u64),
    }

    fn crafted(name: &str, marker: &str, entries: &[Put]) -> PathBuf {
        let path = scratch(name).join("crafted.zip");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        let options = SimpleFileOptions::default();
        zip.start_file(MARKER, options).unwrap();
        zip.write_all(marker.as_bytes()).unwrap();
        for entry in entries {
            match entry {
                Put::File(name, bytes) => {
                    zip.start_file(*name, options).unwrap();
                    zip.write_all(bytes).unwrap();
                }
                Put::Link(name, to) => zip.add_symlink(*name, *to, options).unwrap(),
                Put::Zeros(name, size) => {
                    zip.start_file(*name, options).unwrap();
                    io::copy(&mut io::repeat(0).take(*size), &mut zip).unwrap();
                }
            }
        }
        zip.finish().unwrap();
        path
    }

    fn marker(version: u32, files: usize) -> String {
        format!(
            "{{\"format\":\"{FORMAT}\",\"version\":{version},\"created\":\"2026-01-01T00:00:00Z\",\"files\":{files}}}"
        )
    }

    #[test]
    fn names_that_leave_the_folder_or_belong_to_agents_are_refused() {
        let one = |put| [Put::File("workspace.json", b"{}"), put];
        let good = crafted("backup-good", &marker(1, 2), &one(Put::File("notes/a.md", b"a")));
        assert_eq!(check(&good).unwrap(), Contents { files: 2, bytes: 3 });
        for (i, bad) in [
            "../evil.md",
            "/etc/evil.md",
            "notes/../../evil.md",
            "notes//evil.md",
            "notes/./evil.md",
            "notes\\..\\evil.md",
            "C:/evil.md",
            "evil.sh",
            ".aevora/agents/grants.json",
            ".aevora/lock",
            ".aevora/trash/x.json",
            "notes/a\nb.md",
        ]
        .iter()
        .enumerate()
        {
            let file = crafted(&format!("backup-bad-{i}"), &marker(1, 2), &one(Put::File(bad, b"evil")));
            let to = file.with_file_name("back");
            assert!(check(&file).is_err(), "{bad}");
            assert!(restore(&file, &to).is_err(), "{bad}");
            assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1, "{bad}");
        }
        let link = crafted("backup-link", &marker(1, 2), &one(Put::Link("notes/a", "/etc")));
        assert!(restore(&link, &link.with_file_name("back")).unwrap_err().contains("does not belong"));
        assert!(!belongs(&format!("notes/{}", "a".repeat(2000)), false));
    }

    #[test]
    fn a_file_that_unpacks_to_far_too_much_is_refused_early() {
        let entries = [Put::File("workspace.json", b"{}"), Put::Zeros("notes/a.md", ANY_RATIO_BYTES + 1)];
        let bomb = crafted("backup-bomb", &marker(1, 2), &entries);
        assert!(fs::metadata(&bomb).unwrap().len() < 1024 * 1024);
        let start = std::time::Instant::now();
        assert!(check(&bomb).unwrap_err().contains("far more"));
        assert!(start.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn other_and_newer_files_are_told_apart() {
        let files = [Put::File("workspace.json", b"{}")];
        let problem = |name: &str, marker: &str, files: &[Put]| check(&crafted(name, marker, files)).unwrap_err();
        assert!(problem("backup-newer", &marker(2, 1), &files).contains("newer version"));
        assert!(problem("backup-other", "{\"format\":\"x\"}", &files).contains("not a backup"));
        assert!(problem("backup-text", "hello", &files).contains("not a backup"));
        assert!(problem("backup-count", &marker(1, 5), &files).contains("should have 5"));
        assert!(problem("backup-none", &marker(1, 0), &[]).contains("workspace.json is missing"));
        assert!(check(&scratch("backup-dir")).is_err());
        assert!(check(Path::new("/no/such/file.zip")).is_err());
    }

    #[test]
    fn exact_times_survive_the_zip() {
        for (seconds, nanos) in [(0, 0), (1_600_000_000, 123_456_700), (9_999_999_999, 999_999_900)] {
            let time = SystemTime::UNIX_EPOCH + Duration::new(seconds, nanos);
            assert_eq!(from_ticks(to_ticks(time)), Some(time));
        }
        assert_eq!(from_ticks(0), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_of_the_workspace_may_be_a_link() {
        let (dir, notes) = (scratch("backup-linked"), scratch("backup-linked-notes"));
        fs::write(notes.join("a.md"), "text").unwrap();
        std::os::unix::fs::symlink(&notes, dir.join("notes")).unwrap();
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        assert_eq!(ws.pages.len(), 1);
        let to = scratch("backup-linked-to");
        export(&mut ws, &to.join("a.zip")).unwrap();
        assert!(ws.notices.is_empty(), "{:?}", ws.notices);
        restore(&to.join("a.zip"), &to.join("back")).unwrap();
        assert_eq!(fs::read_to_string(to.join("back/notes/a.md")).unwrap(), "text");
        assert!(to.join("back/documents").is_dir());
    }
}
