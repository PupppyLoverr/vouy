//! The part of the bearer by which a window knows an agent that has no key. An agent's app starts this program anew now and
//! then, and the agent then goes on with what it held. It is the same one only when the same running process, which the
//! system tells apart by its number and the moment it began, starts it in the same folder under the same name. The name
//! alone gives nothing.

use std::fs::{self, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Parts that nobody used for so long are forgotten.
const KEPT: Duration = Duration::from_secs(30 * 24 * 3600);

/// Programs that start anything for anybody, so they do not say who the client is.
#[cfg(unix)]
const ANYBODY: [&str; 15] = ["systemd", "init", "launchd", "sh", "bash", "dash", "zsh", "fish", "ksh", "tcsh", "csh", "nu", "login", "env", "xargs"];

/// Held as long as this program runs, so that a second one of the same app gets a part of its own.
pub struct Part {
    pub word: String,
    _held: Option<File>,
}

fn fresh() -> String {
    vv_connect::credentials::token()[..32].into()
}

impl Part {
    /// The part for a client that this process was started by.
    pub fn of(data: &Path, client: &str) -> Part {
        let known = parent().zip(std::env::current_dir().ok()).filter(|_| !client.trim().is_empty());
        known.and_then(|(parent, folder)| take(&data.join("connections"), client.trim(), &folder, &parent)).unwrap_or_else(|| Part { word: fresh(), _held: None })
    }
}

/// The process that started this one, with the moment it began. None when that cannot be told, or when it is a shell or the
/// system itself: then nothing says who is behind it.
fn parent() -> Option<String> {
    #[cfg(unix)]
    {
        let id = std::os::unix::process::parent_id();
        if id <= 1 {
            return None;
        }
        began(id).map(|began| format!("{id} {began}"))
    }
    #[cfg(not(unix))]
    None
}

#[cfg(target_os = "linux")]
fn began(process: u32) -> Option<String> {
    let stat = fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    // The name of the program stands in brackets and may hold anything.
    let (head, rest) = stat.rsplit_once(')')?;
    let name = head.split_once('(')?.1;
    if ANYBODY.contains(&name) {
        return None;
    }
    let ticks = rest.split_whitespace().nth(19)?;
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(format!("{ticks} {}", boot.trim()))
}

#[cfg(all(unix, not(target_os = "linux")))]
fn began(process: u32) -> Option<String> {
    let ask = |what: &str| {
        let out = std::process::Command::new("/bin/ps").args(["-o", what, "-p", &process.to_string()]).env("LC_ALL", "C").output().ok()?;
        let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
        (!text.is_empty()).then_some(text)
    };
    let name = ask("comm=")?;
    // A shell that somebody logged in to has a dash before its name.
    let name = name.rsplit('/').next().unwrap_or_default().trim_start_matches('-');
    if ANYBODY.contains(&name) { None } else { ask("lstart=") }
}

fn private(file: &Path) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(file)
}

fn take(dir: &Path, client: &str, folder: &Path, parent: &str) -> Option<Part> {
    fs::create_dir_all(dir).ok()?;
    #[cfg(unix)]
    let _ = fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    // One at a time chooses.
    let turn = private(&dir.join("lock")).ok()?;
    turn.lock().ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (client, folder, parent).hash(&mut h);
    let begin = format!("{:016x}-", h.finish());
    // The whole of it stands in the file, because a hash of this length can meet another one.
    let whose = format!("{client}\n{}\n{parent}", folder.display());
    let (mut free, mut last): (Vec<(PathBuf, File, String)>, u32) = (vec![], 0);
    for file in fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "part")) {
        let Ok(mut f) = private(&file) else { continue };
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mine = name.strip_prefix(&begin).and_then(|n| n.parse::<u32>().ok());
        last = last.max(mine.unwrap_or(0));
        if f.try_lock().is_err() {
            continue;
        }
        let old = f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > KEPT));
        if old {
            let _ = fs::remove_file(&file);
        } else if mine.is_some() {
            let mut text = String::new();
            let _ = f.read_to_string(&mut text);
            if let Some((word, who)) = text.split_once('\n')
                && who == whose
                && word.len() == 32
                && word.bytes().all(|b| b.is_ascii_hexdigit())
            {
                free.push((file, f, word.to_string()));
            }
        }
    }
    if free.len() > 1 {
        // This app ran several, and nothing says which of them comes back. So none of them does.
        free.drain(..).for_each(|x| drop(fs::remove_file(x.0)));
    }
    let (mut held, word) = match free.pop() {
        Some((_, f, word)) => (f, word),
        None => {
            let f = private(&dir.join(format!("{begin}{}.part", last + 1))).ok()?;
            f.try_lock().ok()?;
            (f, fresh())
        }
    };
    // Written anew also when it was there, so that its age counts from its last use.
    held.set_len(0).and_then(|()| held.seek(SeekFrom::Start(0))).ok()?;
    held.write_all(format!("{word}\n{whose}").as_bytes()).ok()?;
    Some(Part { word, _held: Some(held) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_process_in_the_same_folder_gets_a_part_again() {
        let dir = std::env::temp_dir().join(format!("vv-part-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (a, b) = (Path::new("/films/a"), Path::new("/films/b"));
        let first = take(&dir, "Claude Code", a, "100 5000").unwrap();
        let word = first.word.clone();
        // While it runs, another one of the same app is another agent.
        let second = take(&dir, "Claude Code", a, "100 5000").unwrap();
        assert_ne!(second.word, word);
        drop(first);
        assert_eq!(take(&dir, "Claude Code", a, "100 5000").unwrap().word, word, "the one that ended comes back");
        for (client, folder, parent) in [("Claude Code", a, "101 5000"), ("Claude Code", a, "100 5001"), ("Claude Code", b, "100 5000"), ("Codex", a, "100 5000")] {
            assert_ne!(take(&dir, client, folder, parent).unwrap().word, word, "{client} {folder:?} {parent}");
        }
        // Two are free, and nobody can say which one comes back.
        let other = second.word.clone();
        drop(second);
        let third = take(&dir, "Claude Code", a, "100 5000").unwrap().word;
        assert!(third != word && third != other);
        #[cfg(unix)]
        for f in fs::read_dir(&dir).unwrap().flatten() {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(f.metadata().unwrap().permissions().mode() & 0o077, 0, "{:?}", f.path());
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_process_is_known_by_the_moment_it_began() {
        let me = began(std::process::id()).unwrap();
        assert_eq!(began(std::process::id()), Some(me.clone()));
        std::thread::sleep(Duration::from_millis(30));
        let mut child = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        assert_ne!(began(child.id()).unwrap(), me);
        child.kill().unwrap();
        child.wait().unwrap();
        let mut shell = std::process::Command::new("sh").args(["-c", "sleep 5; true"]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(began(shell.id()), None, "a shell starts anything for anybody");
        shell.kill().unwrap();
        shell.wait().unwrap();
    }
}
