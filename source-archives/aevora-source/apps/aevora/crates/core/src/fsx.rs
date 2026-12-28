use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const PRIVATE_FILE: u32 = 0o600;
const PRIVATE_DIR: u32 = 0o700;

pub fn create_private_dir(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, PRIVATE_DIR);
    let _ = PRIVATE_DIR;
    builder.create(path)
}

#[cfg_attr(not(unix), allow(unused_mut))]
fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, PRIVATE_FILE);
    let _ = PRIVATE_FILE;
    options
}

pub fn open_append(path: &Path) -> io::Result<File> {
    private_options().create(true).append(true).open(path)
}

/// The end of a file, or nothing when it is empty or not there.
pub fn last_byte(path: &Path) -> io::Result<Option<u8>> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if file.metadata()?.len() == 0 {
        return Ok(None);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut byte = [0];
    file.read_exact(&mut byte)?;
    Ok(Some(byte[0]))
}

/// Makes a file that must not exist yet, for this person only.
pub fn create_private(path: &Path) -> io::Result<File> {
    private_options().create_new(true).read(true).write(true).open(path)
}

pub fn open_lock(path: &Path) -> io::Result<File> {
    private_options().create(true).truncate(false).read(true).write(true).open(path)
}

/// Replaces `path` in one step. A crash leaves the old content or the new
/// content, never a mix.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_as(path, bytes, false)
}

/// Like [`write_atomic`], for a file with a key in it. A folder on Windows can
/// let others read what is made in it, so there the file says who may.
pub fn write_secret(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_as(path, bytes, true)
}

fn write_as(path: &Path, bytes: &[u8], secret: bool) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent folder"))?;
    create_private_dir(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let temp = dir.join(format!(".{}.{}.tmp", short_name(name), crate::Id::new("w")));
    let result = (|| {
        let mut file = create_private(&temp)?;
        #[cfg(windows)]
        if secret {
            rights::only_the_owner(&temp);
        }
        let _ = secret;
        file.write_all(bytes)?;
        file.sync_all()?;
        #[cfg(unix)]
        if let Ok(old) = fs::metadata(path) {
            let _ = fs::set_permissions(&temp, old.permissions());
        }
        put_over(&temp, path)?;
        sync_dir(dir);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// On Windows a virus scanner or a sync program can hold a file for a moment.
fn put_over(temp: &Path, path: &Path) -> io::Result<()> {
    let mut wait = std::time::Duration::from_millis(if cfg!(windows) { 10 } else { 200 });
    loop {
        match fs::rename(temp, path) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && wait.as_millis() < 200 => {
                std::thread::sleep(wait);
                wait *= 2;
            }
            done => return done,
        }
    }
}

#[cfg(windows)]
mod rights {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::null_mut;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text: *const u16,
            revision: u32,
            out: *mut *mut c_void,
            size: *mut u32,
        ) -> i32;
        fn SetFileSecurityW(path: *const u16, what: u32, descriptor: *mut c_void) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    /// The owner, the system and administrators, and nothing from the folder.
    const OWNER: &str = "D:P(A;;FA;;;OW)(A;;FA;;;SY)(A;;FA;;;BA)";
    const REVISION: u32 = 1;
    const WHO_MAY: u32 = 4;

    /// A drive without rights, such as a memory stick, stays as it is.
    pub fn only_the_owner(path: &Path) {
        let text: Vec<u16> = OWNER.encode_utf16().chain([0]).collect();
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut descriptor = null_mut();
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                REVISION,
                &mut descriptor,
                null_mut(),
            ) != 0
            {
                SetFileSecurityW(path.as_ptr(), WHO_MAY, descriptor);
                LocalFree(descriptor);
            }
        }
    }
}

/// A path without the mark that Windows puts before a resolved one, which many
/// programs do not understand.
pub fn plain_path(path: &Path) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(rest) => rest.strip_prefix(r"UNC\").map_or_else(|| rest.into(), |share| format!(r"\\{share}").into()),
        None => path.into(),
    }
}

fn short_name(name: &str) -> String {
    name.chars().take(40).collect()
}

pub fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(handle) = File::open(dir) {
        let _ = handle.sync_all();
    }
    let _ = dir;
}

/// Temporary files that an interrupted write left behind.
pub fn is_leftover(name: &str) -> bool {
    name.starts_with('.') && name.ends_with(".tmp")
}

/// Removes the temporary files of [`write_atomic`] below `dir`, and leaves
/// those of other programs.
pub fn remove_leftovers(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let id = name.to_str().filter(|n| is_leftover(n)).and_then(|n| n.rsplit('.').nth(1));
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            remove_leftovers(&entry.path());
        } else if id.is_some_and(|id| id.starts_with("w_") && crate::Id::parse(id).is_some()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// What a file looked like when it was last read or written here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub len: u64,
    pub hash: u64,
}

impl Stamp {
    pub fn of(bytes: &[u8]) -> Self {
        Self { len: bytes.len() as u64, hash: fnv1a(bytes) }
    }

    /// The same file with `bytes` added at its end.
    pub fn and(self, bytes: &[u8]) -> Self {
        Self { len: self.len + bytes.len() as u64, hash: fnv1a_on(self.hash, bytes) }
    }
}

pub fn fnv1a(bytes: &[u8]) -> u64 {
    fnv1a_on(0xcbf2_9ce4_8422_2325, bytes)
}

fn fnv1a_on(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// A file name for a title that works on Linux, macOS and Windows.
pub fn file_stem(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for c in title.trim().chars() {
        let c = if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c };
        if c == ' ' && out.ends_with(' ') {
            continue;
        }
        if out.len() + c.len_utf8() > 120 {
            break;
        }
        out.push(c);
    }
    let out = out.trim_matches(|c| c == ' ' || c == '.').to_string();
    if out.is_empty() {
        "Untitled".into()
    } else if RESERVED.contains(&out.to_lowercase().as_str()) {
        format!("{out} note")
    } else {
        out
    }
}

/// `dir/stem.ext`, or `dir/stem 2.ext` and so on when that is taken.
pub fn free_path(dir: &Path, stem: &str, ext: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let make = |n: usize| {
        let name = if n == 1 { stem.to_string() } else { format!("{stem} {n}") };
        dir.join(if ext.is_empty() { name } else { format!("{name}.{ext}") })
    };
    (1..).map(make).find(|p| !taken(p)).expect("an unused name exists")
}

/// Joins a relative path from outside to `root`, refusing anything that leaves it.
pub fn join_inside(root: &Path, relative: &str) -> Option<PathBuf> {
    // On Windows `a/C:b` has the part `C:b`, which would replace all before it.
    let is_name = |p| matches!(Path::new(p).components().next(), Some(std::path::Component::Normal(_)));
    let mut out = root.to_path_buf();
    for part in Path::new(relative).components() {
        match part {
            std::path::Component::Normal(p) if is_name(p) => out.push(p),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

/// A new folder for a test.
#[doc(hidden)]
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aevora-test-{name}-{}", crate::Id::new("t")));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_and_leaves_nothing_behind() {
        let dir = scratch("atomic");
        let path = dir.join("a.json");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn new_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("mode");
        let path = dir.join("sub/a.json");
        write_atomic(&path, b"x").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(dir.join("sub")).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn a_resolved_windows_path_reads_like_a_typed_one() {
        let plain = |text: &str| plain_path(Path::new(text)).to_str().unwrap().to_string();
        assert_eq!(plain(r"\\?\C:\Users\Ada\Aevora"), r"C:\Users\Ada\Aevora");
        assert_eq!(plain(r"\\?\UNC\server\share"), r"\\server\share");
        assert_eq!(plain("/home/ada"), "/home/ada");
    }

    #[test]
    fn titles_become_portable_file_names() {
        assert_eq!(file_stem("Plan: Q1/Q2?"), "Plan Q1 Q2");
        assert_eq!(file_stem("  ...  "), "Untitled");
        assert_eq!(file_stem("CON"), "CON note");
        assert_eq!(file_stem("日本語 メモ"), "日本語 メモ");
        assert!(file_stem(&"é".repeat(500)).len() <= 120);
    }

    #[test]
    fn paths_from_outside_stay_inside() {
        let root = Path::new("/w");
        assert_eq!(join_inside(root, "a/./b"), Some(PathBuf::from("/w/a/b")));
        assert_eq!(join_inside(root, "../b"), None);
        assert_eq!(join_inside(root, "/etc/passwd"), None);
    }

    #[test]
    fn crc_matches_the_reference_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn only_our_own_temporary_files_are_removed() {
        let dir = scratch("leftovers");
        let ours = format!(".a.json.{}.tmp", crate::Id::new("w"));
        for name in [ours.as_str(), ".syncthing.a.json.tmp", "a.tmp", "a.json"] {
            fs::create_dir_all(dir.join("sub")).unwrap();
            fs::write(dir.join("sub").join(name), "x").unwrap();
        }
        remove_leftovers(&dir);
        assert_eq!(fs::read_dir(dir.join("sub")).unwrap().count(), 3);
        assert!(!dir.join("sub").join(ours).exists());
    }
}
