//! The link between vo.uy Design and vo.uy: how each finds the other, what a
//! handoff looks like and how exports go back to a project.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file::{self, FileError};
use crate::paths;

pub const APP_ID: &str = "uy.vo.design";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PROTOCOL: Protocols = Protocols { min: 1, max: 1 };
pub const INSTALL_FILE: &str = "install.json";
pub const ASSET_FOLDER: &str = "design";

const FORMATS: [&str; 2] = ["vouydesign/1", "svg"];
const OPENS: [&str; 6] = ["svg", "png", "jpg", "jpeg", "webp", "gif"];
const RETURNS: [&str; 6] = ["svg", "png", "jpg", "jpeg", "pdf", "vouydesign"];
const MAX_WORD: usize = 64;
const MAX_NAME: usize = 200;

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("{}", protocol_message(*asked, *max))]
    Protocol { asked: u32, min: u32, max: u32 },
    #[error("{0}")]
    Arguments(String),
    #[error("{} is not a folder that can be opened.", .0.display())]
    NoProject(PathBuf),
    #[error("{} does not exist.", .0.display())]
    NoFile(PathBuf),
    #[error("vo.uy Design cannot open {}.", .0.display())]
    Unsupported(PathBuf),
    #[error("\"{0}\" is not a file name that can be used here.")]
    Name(String),
    #[error("Only SVG, PNG, JPG, PDF and vo.uy Design files can go into a project.")]
    Kind,
    #[error("{} is outside the project.", .0.display())]
    Outside(PathBuf),
    #[error("{0}")]
    File(#[from] FileError),
    #[error("{0}")]
    Io(#[from] io::Error),
}

fn protocol_message(asked: u32, max: u32) -> &'static str {
    if asked > max {
        "vo.uy Design is too old to work with this vo.uy. Update vo.uy Design."
    } else {
        "vo.uy is too old to work with this vo.uy Design. Update vo.uy."
    }
}

fn wrong(message: impl Into<String>) -> BridgeError {
    BridgeError::Arguments(message.into())
}

/// The protocol versions one app speaks, both ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Protocols {
    pub min: u32,
    pub max: u32,
}

/// What `install.json` says about this installation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Install {
    pub app: String,
    pub version: String,
    pub protocol: Protocols,
    pub formats: Vec<String>,
    pub exec: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<PathBuf>,
}

impl Install {
    pub fn current() -> Result<Self, BridgeError> {
        let exe = std::env::current_exe()?;
        let exec = launcher(exe, std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR"));
        Ok(Self::at(exec, cfg!(target_os = "macos")))
    }

    fn at(exec: PathBuf, mac: bool) -> Self {
        let bundle = if mac { exec.ancestors().find(|p| p.extension() == Some(OsStr::new("app"))).map(Path::to_path_buf) } else { None };
        Self { app: APP_ID.into(), version: VERSION.into(), protocol: PROTOCOL, formats: FORMATS.map(String::from).into(), exec, bundle }
    }

    pub fn to_json(&self) -> Result<String, BridgeError> {
        serde_json::to_string(self).map_err(|e| BridgeError::Io(e.into()))
    }
}

/// The AppImage when this program runs from inside it. An AppImage that
/// starts another program hands its own variables down, so `APPIMAGE` counts
/// only when the program lies in the folder that `APPDIR` names.
fn launcher(exe: PathBuf, appimage: Option<OsString>, appdir: Option<OsString>) -> PathBuf {
    let inside = appdir.map(PathBuf::from).is_some_and(|dir| dir.is_absolute() && exe.starts_with(dir.canonicalize().unwrap_or(dir)));
    match appimage.map(PathBuf::from) {
        Some(image) if inside && image.is_absolute() => image,
        _ => exe,
    }
}

pub fn install_path() -> PathBuf {
    paths::data_dir().join(INSTALL_FILE)
}

/// Tells vo.uy where this program is. Returns whether the file had to be written.
pub fn publish_install() -> Result<bool, BridgeError> {
    publish_in(&paths::data_dir(), &Install::current()?)
}

fn publish_in(dir: &Path, install: &Install) -> Result<bool, BridgeError> {
    let path = dir.join(INSTALL_FILE);
    let mut text = install.to_json()?;
    text.push('\n');
    if std::fs::read(&path).is_ok_and(|now| now == text.as_bytes()) {
        return Ok(false);
    }
    std::fs::create_dir_all(dir)?;
    file::write_atomic(&path, text.as_bytes(), true)?;
    Ok(true)
}

/// What `vouy-design handshake` prints.
pub fn handshake() -> Result<String, BridgeError> {
    Install::current()?.to_json()
}

/// What `vouy-design --version` prints.
pub fn version_line() -> String {
    format!("vouy-design {VERSION}")
}

/// What one start of the app was asked to open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenRequest {
    pub path: Option<PathBuf>,
    pub project: Option<PathBuf>,
    pub task: Option<String>,
    pub from: Option<String>,
}

/// Reads the arguments after the program name: either a handoff that starts
/// with `open`, or at most one file as a file manager gives it.
pub fn parse_open(args: &[OsString]) -> Result<OpenRequest, BridgeError> {
    match args.split_first() {
        Some((first, rest)) if first == "open" => parse_handoff(rest),
        _ => parse_plain(args, &std::env::current_dir().unwrap_or_default()),
    }
}

fn parse_plain(args: &[OsString], cwd: &Path) -> Result<OpenRequest, BridgeError> {
    let mut request = OpenRequest::default();
    let mut flags = true;
    for arg in args {
        if flags && arg == "--" {
            flags = false;
        } else if flags && is_flag(arg) {
            return Err(unknown(arg));
        } else if request.path.is_some() {
            return Err(wrong("Open one file at a time."));
        } else {
            request.path = Some(document(cwd.join(checked(arg)?))?);
        }
    }
    Ok(request)
}

fn parse_handoff(args: &[OsString]) -> Result<OpenRequest, BridgeError> {
    let mut request = OpenRequest::default();
    let mut protocol = None;
    let mut file = None;
    let mut flags = true;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if !flags || !is_flag(arg) {
            if file.replace(checked(arg)?).is_some() {
                return Err(wrong("Open one file at a time."));
            }
            continue;
        }
        let name = arg.to_str().ok_or_else(|| unknown(arg))?;
        if name == "--" {
            flags = false;
            continue;
        }
        if !matches!(name, "--protocol" | "--project" | "--task" | "--from") {
            return Err(unknown(arg));
        }
        let value = args.next().ok_or_else(|| wrong(format!("{name} needs a value.")))?;
        let twice = match name {
            "--protocol" => protocol.replace(number(value)?).is_some(),
            "--project" => request.project.replace(checked(value)?).is_some(),
            "--task" => request.task.replace(word(name, value)?).is_some(),
            _ => request.from.replace(word(name, value)?).is_some(),
        };
        if twice {
            return Err(wrong(format!("{name} is given twice.")));
        }
    }
    let asked = protocol.ok_or_else(|| wrong("--protocol is missing."))?;
    if !(PROTOCOL.min..=PROTOCOL.max).contains(&asked) {
        return Err(BridgeError::Protocol { asked, min: PROTOCOL.min, max: PROTOCOL.max });
    }
    if let Some(project) = &request.project {
        absolute(project)?;
        if !project.is_dir() {
            return Err(BridgeError::NoProject(project.clone()));
        }
    }
    let file = file.ok_or_else(|| wrong("The file to open is missing."))?;
    absolute(&file)?;
    request.path = Some(document(file)?);
    Ok(request)
}

fn is_flag(arg: &OsStr) -> bool {
    arg.as_encoded_bytes().starts_with(b"-")
}

fn unknown(arg: &OsStr) -> BridgeError {
    wrong(format!("{} is not an option of vo.uy Design.", arg.display()))
}

fn checked(arg: &OsStr) -> Result<PathBuf, BridgeError> {
    if arg.is_empty() || arg.as_encoded_bytes().contains(&0) {
        return Err(wrong("That is not a path."));
    }
    Ok(PathBuf::from(arg))
}

fn absolute(path: &Path) -> Result<(), BridgeError> {
    if path.is_absolute() { Ok(()) } else { Err(wrong(format!("{} is not a full path.", path.display()))) }
}

fn number(value: &OsStr) -> Result<u32, BridgeError> {
    value.to_str().and_then(|v| v.parse().ok()).ok_or_else(|| wrong("--protocol needs a number."))
}

fn word(name: &str, value: &OsStr) -> Result<String, BridgeError> {
    let fits = |v: &&str| (1..=MAX_WORD).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    value.to_str().filter(fits).map(String::from).ok_or_else(|| wrong(format!("{name} takes up to {MAX_WORD} letters, digits, dots, dashes and underscores.")))
}

fn document(path: PathBuf) -> Result<PathBuf, BridgeError> {
    if !has_extension(&path, &OPENS)
        && !has_extension(&path, &[crate::file::EXTENSION])
        && !crate::figma::is_figma(&path)
        && !crate::html_import::is_html(&path)
    {
        return Err(BridgeError::Unsupported(path));
    }
    if !path.is_file() {
        return Err(BridgeError::NoFile(path));
    }
    Ok(path)
}

fn has_extension(path: &Path, allowed: &[&str]) -> bool {
    path.extension().is_some_and(|e| allowed.iter().any(|a| e.eq_ignore_ascii_case(a)))
}

/// A vo.uy project that exports can go back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    root: PathBuf,
}

impl Project {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, BridgeError> {
        let root = root.into();
        absolute(&root)?;
        if !root.is_dir() {
            return Err(BridgeError::NoProject(root));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn name(&self) -> String {
        self.root.file_name().unwrap_or(self.root.as_os_str()).to_string_lossy().into_owned()
    }

    pub fn asset_dir(&self) -> PathBuf {
        self.root.join(ASSET_FOLDER)
    }

    /// Whether an existing path lies in the project once every link is followed.
    pub fn contains(&self, path: &Path) -> bool {
        matches!((self.root.canonicalize(), path.canonicalize()), (Ok(root), Ok(path)) if path.starts_with(&root))
    }

    /// Where an export goes unless the user picks a place: next to the opened
    /// file when that is in the project, else the asset folder.
    pub fn default_dir(&self, opened: Option<&Path>) -> PathBuf {
        opened.filter(|p| self.contains(p)).and_then(Path::parent).map_or_else(|| self.asset_dir(), Path::to_path_buf)
    }

    /// Writes an export into the asset folder. `name` may hold folders, as in `icons/add.svg`.
    pub fn return_asset(&self, name: &str, bytes: &[u8], overwrite: bool) -> Result<PathBuf, BridgeError> {
        self.return_to(&self.asset_dir(), name, bytes, overwrite)
    }

    /// Writes an export into `dir`, which must be in the project. Missing
    /// folders are made. A file that exists is replaced only with `overwrite`.
    pub fn return_to(&self, dir: &Path, name: &str, bytes: &[u8], overwrite: bool) -> Result<PathBuf, BridgeError> {
        let parts = name_parts(name)?;
        if !has_extension(Path::new(name), &RETURNS) {
            return Err(BridgeError::Kind);
        }
        let shown = parts.iter().fold(dir.to_path_buf(), |at, part| at.join(part));
        let real_root = self.root.canonicalize()?;
        let below = dir.strip_prefix(&self.root).or_else(|_| dir.strip_prefix(&real_root)).map_err(|_| BridgeError::Outside(dir.to_path_buf()))?;
        let mut folders: Vec<&OsStr> = Vec::new();
        for part in below.components() {
            match part {
                Component::Normal(part) => folders.push(part),
                Component::CurDir => {}
                _ => return Err(BridgeError::Outside(dir.to_path_buf())),
            }
        }
        let (file_name, inner) = parts.split_last().ok_or_else(|| BridgeError::Name(name.into()))?;
        folders.extend(inner.iter().map(|part| OsStr::new(*part)));
        let mut at = real_root.clone();
        for folder in folders {
            let next = at.join(folder);
            match std::fs::create_dir(&next) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
                _ => {}
            }
            at = next.canonicalize()?;
            if !at.starts_with(&real_root) {
                return Err(BridgeError::Outside(shown));
            }
        }
        let target = at.join(file_name);
        if target.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
            return Err(BridgeError::Outside(shown));
        }
        file::write_atomic(&target, bytes, overwrite)?;
        Ok(shown)
    }
}

/// Splits a relative name into parts that are safe file names on every system.
fn name_parts(name: &str) -> Result<Vec<&str>, BridgeError> {
    let parts: Vec<&str> = name.split(['/', '\\']).collect();
    if parts.iter().all(|part| is_safe_name(part)) { Ok(parts) } else { Err(BridgeError::Name(name.into())) }
}

fn is_safe_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let port = |s: &str| s.strip_prefix("COM").or(s.strip_prefix("LPT")).is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']));
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || port(&stem);
    (1..=MAX_NAME).contains(&part.len())
        && !device
        && !part.starts_with(['.', ' '])
        && !part.ends_with(['.', ' '])
        && !part.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
}

/// Whether vo.uy is there, for the status line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Vouy {
    /// This window was opened from vo.uy with a project.
    Connected {
        project: PathBuf,
    },
    Installed(PathBuf),
    Missing,
}

pub fn vouy_status(project: Option<&Project>) -> Vouy {
    match project {
        Some(p) => Vouy::Connected { project: p.root.clone() },
        None => find_vouy(&vouy_places()).map_or(Vouy::Missing, Vouy::Installed),
    }
}

/// Whether vo.uy is there, when no project is open.
pub fn vouy() -> Vouy {
    vouy_status(None)
}

fn find_vouy(places: &[PathBuf]) -> Option<PathBuf> {
    places.iter().find(|p| p.is_absolute() && p.exists()).cloned()
}

fn vouy_places() -> Vec<PathBuf> {
    let home = std::env::home_dir().filter(|h| h.is_absolute());
    let mut places = Vec::new();
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            let programs = local.join("Programs");
            places.push(programs.join("Vouy").join("Vouy.exe"));
            places.push(programs.join("vouy").join("bin").join("vouy.exe"));
        }
    } else if cfg!(target_os = "macos") {
        places.push("/Applications/Vouy.app".into());
        places.extend(home.iter().map(|h| h.join("Applications/Vouy.app")));
    } else {
        for rel in ["Applications/Vouy.AppImage", ".local/bin/Vouy.AppImage", ".local/bin/vouy.AppImage"] {
            places.extend(home.iter().map(|h| h.join(rel)));
        }
    }
    let name = if cfg!(windows) { "vouy.exe" } else { "vouy" };
    places.extend(home.iter().map(|h| h.join(".local").join("bin").join(name)));
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|dir| dir.join(name)));
    }
    places
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("vouy-bridge-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "x").unwrap();
            path
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn handoff(args: &[&OsStr]) -> Result<OpenRequest, BridgeError> {
        let args: Vec<OsString> = std::iter::once(OsStr::new("open")).chain(args.iter().copied()).map(OsString::from).collect();
        parse_open(&args)
    }

    fn s(text: &str) -> &OsStr {
        OsStr::new(text)
    }

    #[test]
    fn a_full_handoff_is_read() {
        let d = Dir::new();
        let file = d.file("my logo.SVG");
        let got =
            handoff(&[s("--protocol"), s("1"), s("--project"), d.0.as_os_str(), s("--task"), s("a1_b.c-2"), s("--from"), s("vouy"), s("--"), file.as_os_str()])
                .unwrap();
        assert_eq!(got, OpenRequest { path: Some(file.clone()), project: Some(d.0.clone()), task: Some("a1_b.c-2".into()), from: Some("vouy".into()) });
        let short = handoff(&[file.as_os_str(), s("--protocol"), s("1")]).unwrap();
        assert_eq!(short, OpenRequest { path: Some(file), ..Default::default() });
    }

    #[test]
    fn another_protocol_names_the_app_to_update() {
        let d = Dir::new();
        let file = d.file("a.svg");
        let ask = |n: &str| handoff(&[s("--protocol"), s(n), file.as_os_str()]).unwrap_err();
        let newer = ask("2");
        assert!(matches!(newer, BridgeError::Protocol { asked: 2, min: 1, max: 1 }));
        assert!(newer.to_string().ends_with("Update vo.uy Design."));
        assert!(ask("0").to_string().ends_with("Update vo.uy."));
        assert!(matches!(ask("one"), BridgeError::Arguments(_)));
        assert!(matches!(ask("-1"), BridgeError::Arguments(_)));
        assert!(matches!(handoff(&[file.as_os_str()]), Err(BridgeError::Arguments(_))));
    }

    #[test]
    fn bad_handoffs_are_refused() {
        let d = Dir::new();
        let file = d.file("a.svg");
        let text = d.file("a.txt");
        let f = file.as_os_str();
        let long = "a".repeat(65);
        let gone = d.0.join("gone");
        let base = [s("--protocol"), s("1")];
        let refused = |more: &[&OsStr]| handoff(&[&base, more].concat()).unwrap_err();
        for more in [
            vec![],
            vec![s("a.svg")],
            vec![f, f],
            vec![s("--exec"), s("x"), f],
            vec![s("--project=x"), f],
            vec![f, s("--project")],
            vec![s("--project"), s("relative"), f],
            vec![s("--protocol"), s("1"), f],
            vec![s("--task"), s("a/b"), f],
            vec![s("--task"), s(""), f],
            vec![s("--task"), s(&long), f],
            vec![s("--from"), s("a b"), f],
            vec![s("--"), s("--protocol")],
            vec![s("/tmp/a\0.svg")],
            vec![s("")],
        ] {
            assert!(matches!(refused(&more), BridgeError::Arguments(_)), "{more:?}");
        }
        assert!(matches!(refused(&[s("--project"), gone.as_os_str(), f]), BridgeError::NoProject(_)));
        assert!(matches!(refused(&[s("--project"), f, f]), BridgeError::NoProject(_)));
        assert!(matches!(refused(&[text.as_os_str()]), BridgeError::Unsupported(_)));
        assert!(matches!(refused(&[d.0.join("b.svg").as_os_str()]), BridgeError::NoFile(_)));
    }

    #[test]
    fn a_file_manager_may_give_a_relative_path() {
        let d = Dir::new();
        let file = d.file("sub/-a.vouydesign");
        let plain = |args: &[&str]| parse_plain(&args.iter().map(OsString::from).collect::<Vec<_>>(), &d.0);
        assert_eq!(plain(&[]).unwrap(), OpenRequest::default());
        assert_eq!(plain(&["sub/-a.vouydesign"]).unwrap().path, Some(file.clone()));
        assert_eq!(plain(&["--", file.to_str().unwrap()]).unwrap().path, Some(file));
        assert!(matches!(plain(&["--wat"]), Err(BridgeError::Arguments(_))));
        assert!(matches!(plain(&["sub/-a.vouydesign", "sub/-a.vouydesign"]), Err(BridgeError::Arguments(_))));
        assert!(matches!(plain(&["none.png"]), Err(BridgeError::NoFile(_))));
        assert!(matches!(plain(&["sub"]), Err(BridgeError::Unsupported(_))));
        d.file("figma.JSON");
        assert!(plain(&["figma.JSON"]).is_ok());
    }

    #[test]
    fn install_json_is_written_only_when_it_differs() {
        let d = Dir::new();
        let dir = d.0.join("data");
        let mut install = Install::at("/opt/vouy-design".into(), false);
        assert!(publish_in(&dir, &install).unwrap());
        assert!(!publish_in(&dir, &install).unwrap());
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join(INSTALL_FILE)).unwrap()).unwrap();
        let expected = serde_json::json!({
            "app": "uy.vo.design", "version": VERSION, "protocol": { "min": 1, "max": 1 },
            "formats": ["vouydesign/1", "svg"], "exec": "/opt/vouy-design"
        });
        assert_eq!(json, expected);
        install.exec = "/usr/bin/vouy-design".into();
        assert!(publish_in(&dir, &install).unwrap());
        std::fs::write(dir.join(INSTALL_FILE), "{").unwrap();
        assert!(publish_in(&dir, &install).unwrap());
        assert_eq!(serde_json::from_slice::<Install>(&std::fs::read(dir.join(INSTALL_FILE)).unwrap()).unwrap(), install);
    }

    #[test]
    fn the_bundle_is_named_on_macos() {
        let exec = "/Applications/vo.uy Design.app/Contents/MacOS/vouy-design";
        assert_eq!(Install::at(exec.into(), true).bundle, Some("/Applications/vo.uy Design.app".into()));
        assert_eq!(Install::at("/usr/local/bin/vouy-design".into(), true).bundle, None);
        assert_eq!(serde_json::from_str::<Install>(&handshake().unwrap()).unwrap(), Install::current().unwrap());
        assert_eq!(version_line(), format!("vouy-design {VERSION}"));
    }

    #[cfg(unix)]
    #[test]
    fn an_inherited_appimage_variable_does_not_count() {
        let exe = || PathBuf::from("/tmp/.mount_design/usr/bin/vouy-design");
        let image = Some(OsString::from("/home/me/Design.AppImage"));
        assert_eq!(launcher(exe(), image.clone(), Some("/tmp/.mount_design".into())), PathBuf::from("/home/me/Design.AppImage"));
        assert_eq!(launcher(exe(), image.clone(), Some("/tmp/.mount_vouy".into())), exe());
        assert_eq!(launcher(exe(), image, None), exe());
        assert_eq!(launcher(exe(), None, None), exe());
        assert_eq!(launcher(exe(), Some("relative".into()), Some("/tmp/.mount_design".into())), exe());
    }

    #[test]
    fn assets_land_in_the_project() {
        let d = Dir::new();
        let p = Project::new(&d.0).unwrap();
        let path = p.return_asset("icons/add.svg", b"one", false).unwrap();
        assert_eq!(path, d.0.join("design").join("icons").join("add.svg"));
        assert!(matches!(p.return_asset("icons/add.svg", b"two", false), Err(BridgeError::File(_))));
        assert_eq!(std::fs::read(&path).unwrap(), b"one");
        p.return_asset("icons/add.svg", b"two", true).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        for name in ["a.png", "a.jpg", "a.JPEG", "a.pdf", "a.vouydesign", "Übersicht 2.svg"] {
            p.return_asset(name, b"x", false).unwrap();
        }
        let near = p.return_to(&d.0.join("assets"), "b.svg", b"x", false).unwrap();
        assert_eq!(near, d.0.join("assets").join("b.svg"));
    }

    #[test]
    fn odd_names_and_kinds_are_refused() {
        let d = Dir::new();
        let p = Project::new(&d.0).unwrap();
        let long = format!("{}.svg", "a".repeat(200));
        for name in [
            "",
            "/a.svg",
            "../a.svg",
            "a/../../b.svg",
            "a\\..\\b.svg",
            "C:\\a.svg",
            "a//b.svg",
            ".svg",
            "a.svg.",
            "a\0.svg",
            "a\n.svg",
            "nul.svg",
            "com1.png",
            ".git/a.svg",
            &long,
        ] {
            assert!(matches!(p.return_asset(name, b"x", true), Err(BridgeError::Name(_))), "{name:?}");
        }
        for name in ["a", "a.sh", "a.svg.exe", "a.html"] {
            assert!(matches!(p.return_asset(name, b"x", true), Err(BridgeError::Kind)), "{name:?}");
        }
        assert!(!p.asset_dir().exists());
        assert!(matches!(p.return_to(&d.0.join("..").join("x"), "a.svg", b"x", false), Err(BridgeError::Outside(_))));
        assert!(matches!(p.return_to(&std::env::temp_dir().join("else"), "a.svg", b"x", false), Err(BridgeError::Outside(_))));
        assert!(matches!(Project::new(d.0.join("none")), Err(BridgeError::NoProject(_))));
        assert!(Project::new("relative").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_do_not_lead_out_of_the_project() {
        use std::os::unix::fs::symlink;
        let d = Dir::new();
        let secret = d.file("outside/secret.svg");
        let root = d.0.join("root");
        std::fs::create_dir(&root).unwrap();
        let p = Project::new(&root).unwrap();
        symlink(d.0.join("outside"), p.asset_dir()).unwrap();
        assert!(matches!(p.return_asset("a.svg", b"x", true), Err(BridgeError::Outside(_))));
        assert!(matches!(p.return_asset("deep/a.svg", b"x", true), Err(BridgeError::Outside(_))));
        assert!(!d.0.join("outside/deep").exists());
        std::fs::remove_file(p.asset_dir()).unwrap();
        std::fs::create_dir(p.asset_dir()).unwrap();
        symlink(&secret, p.asset_dir().join("a.svg")).unwrap();
        assert!(matches!(p.return_asset("a.svg", b"new", true), Err(BridgeError::Outside(_))));
        assert_eq!(std::fs::read(&secret).unwrap(), b"x");
        assert!(!p.contains(&p.asset_dir().join("a.svg")));

        let link = d.0.join("link");
        symlink(&root, &link).unwrap();
        let through = Project::new(&link).unwrap();
        assert_eq!(through.return_asset("b.svg", b"x", false).unwrap(), link.join("design/b.svg"));
        assert!(root.join("design/b.svg").is_file());
        assert!(through.return_to(&root.join("design"), "c.svg", b"x", false).is_ok());
    }

    #[test]
    fn exports_default_to_the_folder_of_a_project_file() {
        let d = Dir::new();
        let inside = d.file("root/art/logo.svg");
        let outside = d.file("other/logo.svg");
        let p = Project::new(d.0.join("root")).unwrap();
        assert_eq!(p.name(), "root");
        assert_eq!(p.default_dir(Some(&inside)), d.0.join("root").join("art"));
        assert_eq!(p.default_dir(Some(&outside)), p.asset_dir());
        assert_eq!(p.default_dir(None), p.asset_dir());
    }

    #[test]
    fn status_prefers_the_project_and_finds_an_install() {
        let d = Dir::new();
        let p = Project::new(&d.0).unwrap();
        assert_eq!(vouy_status(Some(&p)), Vouy::Connected { project: d.0.clone() });
        let app = d.file("Vouy.AppImage");
        assert_eq!(find_vouy(&["vouy".into(), d.0.join("none"), app.clone()]), Some(app));
        assert_eq!(find_vouy(&[d.0.join("none")]), None);
        assert!(vouy_places().len() > 1);
    }
}
