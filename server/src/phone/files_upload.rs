use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use serde_json::{Value, json};

use super::super::{Answer, Live, Place};

pub const MOST: u64 = 64 << 20;
pub const CHUNK: usize = 1 << 20;
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const PART_KEEP: Duration = Duration::from_secs(24 * 60 * 60);
const OPEN: usize = 8;
const TOO_BIG: &str = "This file is over 64 MB, too big to send from the phone.";

pub async fn live(at: &Live, ask: &Value) -> Answer {
    let owner = super::super::crew::kit::owner(&at.who);
    super::super::crew::kit::child_as(&at.server, &owner, "files.upload", ask).await
}

pub fn folder(project: &Path) -> PathBuf {
    project.join(".vouy").join("uploads")
}

pub fn clean_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut name: String = base.chars().filter(|c| !c.is_control()).map(|c| if matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') { '-' } else { c }).collect();
    name = name.trim().trim_start_matches(['.', '-']).to_string();
    while name.len() > 120 {
        name.pop();
    }
    if name.is_empty() { "file".into() } else { name }
}

fn old(path: &Path, keep: Duration, now: SystemTime) -> bool {
    std::fs::symlink_metadata(path).and_then(|m| m.modified()).is_ok_and(|t| now.duration_since(t).is_ok_and(|d| d > keep))
}

pub fn sweep(dir: &Path, now: SystemTime) -> usize {
    let mut gone = 0;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name == ".gitignore" {
            continue;
        }
        let keep = if name.starts_with(".part-") { PART_KEEP } else { KEEP };
        let is_file = e.file_type().is_ok_and(|t| t.is_file() || t.is_symlink());
        if is_file && old(&e.path(), keep, now) && std::fs::remove_file(e.path()).is_ok() {
            gone += 1;
        }
    }
    gone
}

fn own_dir(project: &Path, dir: &Path) -> Result<(), String> {
    let broken = || "The server could not make the uploads folder.".to_string();
    if dir.symlink_metadata().is_err() {
        std::fs::create_dir(dir).map_err(|_| broken())?;
    }
    let real = dir.canonicalize().map_err(|_| broken())?;
    if real != project.join(dir.strip_prefix(project).map_err(|_| broken())?) || !real.is_dir() {
        return Err("Only folders in your projects can take files.".into());
    }
    Ok(())
}

fn ready(project: &Path) -> Result<PathBuf, String> {
    let dir = folder(project);
    own_dir(project, &project.join(".vouy"))?;
    own_dir(project, &dir)?;
    let ignore = dir.join(".gitignore");
    if ignore.symlink_metadata().is_err() {
        let made = std::fs::OpenOptions::new().write(true).create_new(true).open(&ignore).and_then(|mut f| f.write_all(b"*\n"));
        if made.is_err() && ignore.symlink_metadata().is_err() {
            return Err("The server could not make the uploads folder.".into());
        }
    }
    Ok(dir)
}

fn put(part: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for n in 1..10_000 {
        let to = if n == 1 { dir.join(name) } else { dir.join(format!("{stem} {n}{ext}")) };
        match std::fs::hard_link(part, &to) {
            Ok(()) => {
                let _ = std::fs::remove_file(part);
                return Ok(to);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) if to.symlink_metadata().is_err() => {
                std::fs::rename(part, &to).map_err(|_| "The server could not save the file.".to_string())?;
                return Ok(to);
            }
            Err(_) => continue,
        }
    }
    Err("The server could not save the file.".into())
}

pub fn sweep_all(work: &Path, now: SystemTime) -> usize {
    std::fs::read_dir(work).into_iter().flatten().flatten().take(500).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| sweep(&folder(&e.path()), now)).sum()
}

fn make_room(dir: &Path, me: &str) {
    let head = format!(".part-{me}-");
    let mut parts: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&head))
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), e.path()))
        .collect();
    parts.sort();
    let extra = (parts.len() + 1).saturating_sub(OPEN);
    for (_, p) in parts.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
}

fn good_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn new_id() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| "The server could not start the upload.".to_string())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

pub fn answer(at: &Place, owner: &str, ask: &Value) -> Answer {
    let size = ask["size"].as_u64().ok_or("Say how big the file is.")?;
    if size > MOST {
        return Err(TOO_BIG.into());
    }
    let real = super::reach(at, ask["cwd"].as_str().unwrap_or_default())?;
    let (_, project) = super::project_of(at, &real);
    if project == at.work.canonicalize().unwrap_or_default() || !project.is_dir() {
        return Err("Pick a project first.".into());
    }
    let dir = ready(&project)?;
    let me = super::super::studio::stamp(format!("o:{owner}").as_bytes());
    let id = match ask["upload"].as_str() {
        Some(id) if good_id(id) => id.to_string(),
        Some(_) => return Err("That upload is not there anymore. Send the file again.".into()),
        None => {
            sweep(&dir, SystemTime::now());
            make_room(&dir, &me);
            new_id()?
        }
    };
    let part = dir.join(format!(".part-{me}-{id}"));
    if ask["upload"].is_string() && !part.is_file() {
        return Err("That upload is not there anymore. Send the file again.".into());
    }
    let raw = ask["data"].as_str().unwrap_or_default();
    if raw.len() > CHUNK.div_ceil(3) * 4 {
        return Err("Send the file in parts of at most 1 MB.".into());
    }
    let data = base64::engine::general_purpose::STANDARD.decode(raw).map_err(|_| "Part of the file came broken. Send it again.".to_string())?;
    if data.len() > CHUNK {
        return Err("Send the file in parts of at most 1 MB.".into());
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&part).map_err(|_| "The server could not save the file.".to_string())?;
    f.lock().map_err(|_| "The server could not save the file.".to_string())?;
    let have = f.metadata().map(|m| m.len()).unwrap_or(0);
    let from = ask["at"].as_u64().unwrap_or(0);
    if from != have {
        return Ok(json!({"upload": id, "got": have, "size": size, "done": false, "path": null}));
    }
    if have + data.len() as u64 > size {
        let _ = std::fs::remove_file(&part);
        return Err("The file is bigger than the phone said. Send it again.".into());
    }
    f.write_all(&data).map_err(|_| "The server could not save the file. Its disk may be full.".to_string())?;
    let got = have + data.len() as u64;
    if got < size {
        return Ok(json!({"upload": id, "got": got, "size": size, "done": false, "path": null}));
    }
    drop(f);
    let name = clean_name(ask["name"].as_str().unwrap_or_default());
    let to = put(&part, &dir, &name)?;
    sweep(&dir, SystemTime::now());
    sweep_all(&at.work, SystemTime::now());
    let shown = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name);
    Ok(json!({"upload": id, "got": got, "size": size, "done": true, "path": to.to_string_lossy(), "name": shown}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(at: &Place, ask: Value) -> Answer {
        answer(at, "u1", &ask)
    }

    #[test]
    fn a_file_comes_in_parts_into_a_hidden_ignored_folder() {
        let top = std::env::temp_dir().join(format!("vouy-upload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("work/aurora/src")).unwrap();
        let at = Place { home: top.join("home"), work: top.join("work") };
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let first = put(&at, json!({"cwd": top.join("work/aurora/src").to_string_lossy(), "name": "../photo.jpg", "size": 6, "at": 0, "data": b64(b"abc")})).unwrap();
        assert_eq!((first["got"].as_u64(), first["done"].as_bool()), (Some(3), Some(false)));
        let id = first["upload"].as_str().unwrap().to_string();
        let again = put(&at, json!({"cwd": "aurora", "upload": id, "size": 6, "at": 0, "data": b64(b"abc")})).unwrap();
        assert_eq!(again["got"], 3);
        assert!(answer(&at, "u2", &json!({"cwd": "aurora", "upload": id, "size": 6, "at": 3, "data": b64(b"def")})).is_err());
        let done = put(&at, json!({"cwd": "aurora", "upload": id, "name": "../photo.jpg", "size": 6, "at": 3, "data": b64(b"def")})).unwrap();
        assert_eq!(done["done"], true);
        assert_eq!(done["name"], "photo.jpg");
        let real = top.join("work/aurora").canonicalize().unwrap();
        assert_eq!(done["path"].as_str(), Some(real.join(".vouy/uploads/photo.jpg").to_string_lossy().as_ref()));
        assert_eq!(std::fs::read(real.join(".vouy/uploads/photo.jpg")).unwrap(), b"abcdef");
        assert_eq!(std::fs::read_to_string(real.join(".vouy/uploads/.gitignore")).unwrap(), "*\n");
        let second = put(&at, json!({"cwd": "aurora", "name": "photo.jpg", "size": 0, "at": 0, "data": ""})).unwrap();
        assert_eq!(second["name"], "photo 2.jpg");
        assert_eq!(put(&at, json!({"cwd": "aurora", "name": "big.mov", "size": MOST + 1, "at": 0, "data": ""})), Err(TOO_BIG.into()));
        assert!(put(&at, json!({"cwd": "/etc", "name": "x", "size": 1, "at": 0, "data": b64(b"x")})).is_err());
        assert!(put(&at, json!({"cwd": "", "name": "x", "size": 1, "at": 0, "data": b64(b"x")})).is_err());
        assert!(put(&at, json!({"cwd": "aurora", "name": "x", "size": 1, "at": 0, "data": b64(b"xy")})).is_err());
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn uploads_never_leave_the_project() {
        let top = std::env::temp_dir().join(format!("vouy-upload-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        for d in ["work/aurora", "work/site/.vouy", "outside"] {
            std::fs::create_dir_all(top.join(d)).unwrap();
        }
        std::os::unix::fs::symlink(top.join("outside"), top.join("work/aurora/.vouy")).unwrap();
        std::os::unix::fs::symlink(top.join("outside"), top.join("work/site/.vouy/uploads")).unwrap();
        let at = Place { home: top.join("home"), work: top.join("work") };
        for p in ["aurora", "site"] {
            assert_eq!(put(&at, json!({"cwd": p, "name": "a.png", "size": 1, "at": 0, "data": "eA=="})), Err("Only folders in your projects can take files.".into()));
        }
        assert_eq!(std::fs::read_dir(top.join("outside")).unwrap().count(), 0);
        let huge = "A".repeat(CHUNK.div_ceil(3) * 4 + 4);
        std::fs::create_dir_all(top.join("work/umbrella")).unwrap();
        assert_eq!(put(&at, json!({"cwd": "umbrella", "name": "a", "size": 2 * CHUNK as u64, "at": 0, "data": huge})), Err("Send the file in parts of at most 1 MB.".into()));
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn uploads_never_finished_do_not_pile_up() {
        let top = std::env::temp_dir().join(format!("vouy-upload-pile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("work/aurora")).unwrap();
        let at = Place { home: top.join("home"), work: top.join("work") };
        let mut ids = vec![];
        for _ in 0..OPEN + 4 {
            ids.push(put(&at, json!({"cwd": "aurora", "name": "a.bin", "size": MOST, "at": 0, "data": "YWJj"})).unwrap()["upload"].as_str().unwrap().to_string());
        }
        assert!(answer(&at, "u2", &json!({"cwd": "aurora", "name": "b.bin", "size": 6, "at": 0, "data": "YWJj"})).is_ok());
        let dir = top.join("work/aurora").canonicalize().unwrap().join(".vouy/uploads");
        let parts = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".part-")).count();
        assert_eq!(parts, OPEN + 1);
        let last = ids.last().unwrap();
        assert_eq!(put(&at, json!({"cwd": "aurora", "upload": last, "size": MOST, "at": 3, "data": "YWJj"})).unwrap()["got"], 6);
        assert!(put(&at, json!({"cwd": "aurora", "upload": ids[0], "size": MOST, "at": 3, "data": "YWJj"})).is_err());
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn the_same_part_sent_twice_at_once_lands_once() {
        let top = std::env::temp_dir().join(format!("vouy-upload-twice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("work/aurora")).unwrap();
        let at = std::sync::Arc::new(Place { home: top.join("home"), work: top.join("work") });
        let id = put(&at, json!({"cwd": "aurora", "name": "a.bin", "size": 6, "at": 0, "data": ""})).unwrap()["upload"].as_str().unwrap().to_string();
        let all: Vec<_> = (0..8)
            .map(|_| {
                let (at, id) = (at.clone(), id.clone());
                std::thread::spawn(move || put(&at, json!({"cwd": "aurora", "upload": id, "size": 6, "at": 0, "data": "YWJj"})))
            })
            .collect();
        for t in all {
            assert!(t.join().unwrap().is_ok());
        }
        let done = put(&at, json!({"cwd": "aurora", "upload": id, "name": "a.bin", "size": 6, "at": 3, "data": "ZGVm"})).unwrap();
        assert_eq!(std::fs::read(done["path"].as_str().unwrap()).unwrap(), b"abcdef");
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_finished_file_never_covers_another() {
        let dir = std::env::temp_dir().join(format!("vouy-upload-put-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("shot.png"), "first").unwrap();
        std::fs::write(dir.join(".part-a"), "second").unwrap();
        std::fs::write(dir.join(".part-b"), "third").unwrap();
        assert_eq!(super::put(&dir.join(".part-a"), &dir, "shot.png").unwrap(), dir.join("shot 2.png"));
        assert_eq!(super::put(&dir.join(".part-b"), &dir, "shot.png").unwrap(), dir.join("shot 3.png"));
        assert_eq!(std::fs::read_to_string(dir.join("shot.png")).unwrap(), "first");
        assert_eq!(std::fs::read_to_string(dir.join("shot 3.png")).unwrap(), "third");
        assert!(!dir.join(".part-a").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_uploads_are_cleaned() {
        let dir = std::env::temp_dir().join(format!("vouy-upload-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in [".gitignore", "a.png", ".part-x-y"] {
            std::fs::write(dir.join(n), "x").unwrap();
        }
        assert_eq!(sweep(&dir, SystemTime::now()), 0);
        assert_eq!(sweep(&dir, SystemTime::now() + Duration::from_secs(2 * 24 * 60 * 60)), 1);
        assert_eq!(sweep(&dir, SystemTime::now() + KEEP + Duration::from_secs(60)), 1);
        assert!(dir.join(".gitignore").is_file());
        assert_eq!(clean_name("a/b\\c:d.txt"), "c-d.txt");
        assert_eq!(clean_name("..."), "file");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
