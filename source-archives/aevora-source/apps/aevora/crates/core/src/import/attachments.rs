//! The attachments folder.
//!
//! A page refers to an attachment as `attachments/<name>`, seen from the top
//! of the workspace and not from the folder of the page. [`attachment_link`]
//! writes such a link and [`attachment_name`] reads it. A canvas keeps only
//! the name.

use super::links::{percent_bytes, percent_decode, percent_encode};
use crate::pages::Shelf;
use crate::search::fold;
use crate::{Workspace, fsx};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub(super) const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;

pub(super) const FOLDER: &str = "attachments/";

/// How a page refers to an attachment.
pub fn attachment_link(name: &str) -> String {
    format!("{FOLDER}{}", percent_encode(name))
}

/// The attachment that an address in a page means, when it is one.
pub fn attachment_name(link: &str) -> Option<String> {
    let name = link.trim_start_matches("./").strip_prefix(FOLDER)?;
    let name = percent_decode(name.split(['#', '?']).next()?).into_owned();
    let ok = !name.is_empty() && !name.contains(['/', '\\']) && !name.starts_with('.');
    (ok && fsx::join_inside(Path::new(""), &name).is_some()).then_some(name)
}

/// Copies a file into the attachments folder and returns its name there. The
/// same content is stored once.
pub fn attachment(ws: &mut Workspace, from: &Path) -> Result<String, String> {
    let name = file_name(from);
    let bytes = read_limited(from, MAX_FILE_BYTES).map_err(|e| format!("Could not add {name}: {e}"))?;
    attachment_bytes(ws, &bytes, &name)
}

pub fn attachment_bytes(ws: &mut Workspace, bytes: &[u8], name: &str) -> Result<String, String> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("Could not add {name}: it is larger than {} MB", MAX_FILE_BYTES / (1024 * 1024)));
    }
    Store::open(&ws.attachments()).put(bytes, name).map_err(|e| format!("Could not add {name}: {e}"))
}

/// A folder of files with different content and safe names.
pub(super) struct Store {
    dir: PathBuf,
    by_size: HashMap<u64, Vec<String>>,
    names: HashSet<String>,
    pub(super) added: Vec<String>,
}

impl Store {
    pub(super) fn open(dir: &Path) -> Self {
        let mut this = Self { dir: dir.into(), by_size: HashMap::new(), names: HashSet::new(), added: Vec::new() };
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let (Ok(info), Ok(name)) = (entry.metadata(), entry.file_name().into_string()) else { continue };
            if info.is_file() && !name.starts_with('.') {
                this.by_size.entry(info.len()).or_default().push(name.clone());
            }
            this.names.insert(name.to_lowercase());
        }
        this
    }

    pub(super) fn put(&mut self, bytes: &[u8], name: &str) -> Result<String, String> {
        let size = bytes.len() as u64;
        let same = self.by_size.get(&size).into_iter().flatten();
        if let Some(known) = same.into_iter().find(|n| fs::read(self.dir.join(n)).is_ok_and(|b| b == bytes)) {
            return Ok(known.clone());
        }
        let (stem, ext) = safe_name(name);
        let ext = if ext.is_empty() { ext } else { format!(".{ext}") };
        let is_free = |name: &String| {
            !self.names.contains(&name.to_lowercase()) && self.dir.join(name).symlink_metadata().is_err()
        };
        let mut names = std::iter::once(format!("{stem}{ext}")).chain((2..).map(|n| format!("{stem}-{n}{ext}")));
        let name = names.find(is_free).ok_or("there is no free name for it")?;
        fsx::write_atomic(&self.dir.join(&name), bytes).map_err(|e| e.to_string())?;
        self.names.insert(name.to_lowercase());
        self.by_size.entry(size).or_default().push(name.clone());
        self.added.push(name.clone());
        Ok(name)
    }

    pub(super) fn undo(&self) {
        for name in &self.added {
            let _ = fs::remove_file(self.dir.join(name));
        }
    }
}

/// Letters, digits, `-` and `_`, and a short ending.
pub(super) fn safe_name(name: &str) -> (String, String) {
    let is_ending = |e: &str| (1..=10).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric());
    let (stem, ext) = name.rsplit_once('.').filter(|(_, e)| is_ending(e)).unwrap_or((name, ""));
    let mut out = String::new();
    for c in stem.chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)) {
        if c.is_alphanumeric() || c == '_' {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() > 80 {
            break;
        }
    }
    let stem = fsx::file_stem(out.trim_end_matches('-')).replace(' ', "-");
    (if stem == "Untitled" { "file".into() } else { stem }, ext.to_lowercase())
}

/// Attachments that nothing refers to any more. Text in the trash counts, so
/// that what comes back from it is whole. When something cannot be read the
/// answer is that all are in use. Names with marks that a text can write in
/// more than one way are never in the answer.
pub fn unused_attachments(ws: &mut Workspace) -> Vec<String> {
    if ws.save_and_wait().is_err() {
        return Vec::new();
    }
    let mut unused: BTreeSet<String> = fs::read_dir(ws.attachments())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.') && !name.contains(['"', '\'', '&', '<', '>', '\\']))
        .collect();
    let hidden = ws.hidden();
    let mut open = vec![ws.boards.dir().to_path_buf(), hidden.join("trash"), hidden.join("state.json")];
    open.extend(Shelf::ALL.map(|shelf| ws.root().join(shelf.folder())));
    let beside = fs::read_dir(ws.root()).into_iter().flatten().flatten().map(|e| e.path());
    open.extend(beside.filter(|p| ending(p) == "json"));
    while let Some(path) = open.pop().filter(|_| !unused.is_empty()) {
        let Ok(info) = path.symlink_metadata() else { continue };
        if info.is_dir() {
            let Ok(entries) = fs::read_dir(&path) else { return Vec::new() };
            open.extend(entries.flatten().map(|e| e.path()));
        } else if info.is_file() {
            let Ok(bytes) = fs::read(&path) else { return Vec::new() };
            let text = String::from_utf8_lossy(&bytes);
            drop_used(&mut unused, &text);
            if text.contains(['%', '\\']) {
                let decoded = String::from_utf8_lossy(&percent_bytes(&text)).into_owned();
                drop_used(&mut unused, &decoded);
                drop_used(&mut unused, &decoded.replace('\\', ""));
            }
        }
    }
    unused.into_iter().collect()
}

fn drop_used(unused: &mut BTreeSet<String>, text: &str) {
    let is_plain = |c: char| c.is_alphanumeric() || "-_.".contains(c);
    let text = fold(text);
    let words: HashSet<&str> = text.split(|c| !is_plain(c)).map(|w| w.trim_matches('.')).collect();
    unused.retain(|name| {
        let name = fold(name);
        let is_used =
            if name.chars().all(is_plain) { words.contains(name.trim_matches('.')) } else { text.contains(&name) };
        !is_used
    });
}

/// The media type of a picture that browsers show, from its first bytes.
pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    let starts = |with: &[u8]| bytes.starts_with(with);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if starts(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some("image/gif")
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if starts(b"BM") && bytes.len() > 26 {
        Some("image/bmp")
    } else if bytes.get(4..12) == Some(b"ftypavif") {
        Some("image/avif")
    } else {
        let head = String::from_utf8_lossy(bytes.get(..1024).unwrap_or(bytes)).to_ascii_lowercase();
        let is_svg =
            head.trim_start_matches(['\u{feff}', ' ', '\n', '\r', '\t']).starts_with('<') && head.contains("<svg");
        is_svg.then_some("image/svg+xml")
    }
}

pub(super) fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let too_large = || format!("it is larger than {} MB", limit / (1024 * 1024));
    let info = fs::metadata(path).map_err(|e| e.to_string())?;
    if !info.is_file() {
        return Err("it is not a file".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if info.len() > limit {
        return Err(too_large());
    }
    let mut bytes = Vec::with_capacity(info.len() as usize);
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit { Err(too_large()) } else { Ok(bytes) }
}

/// Reads a file of a folder, but not one that a link leads to elsewhere.
pub(super) fn read_inside(dir: &Path, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let real = |path: &Path| path.canonicalize().map_err(|e| e.to_string());
    let path = real(&fsx::join_inside(dir, name).ok_or("it is outside the folder")?)?;
    if !path.starts_with(real(dir)?) {
        return Err("it is a link to another place".into());
    }
    read_limited(&path, limit)
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub(super) fn stem_of(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

pub(super) fn ending(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{PNG, files, workspace};
    use super::*;
    use crate::canvas::{Info, Kind, Node};
    use crate::tasks::Task;
    use crate::{Actor, Ref, RefKind};

    #[test]
    fn the_same_content_is_stored_once_under_a_safe_name() {
        let mut ws = workspace("attach");
        let from = files("attach-from", &[("Mein Foto (1).PNG", PNG), ("empty.txt", b"")]);
        let first = attachment(&mut ws, &from.join("Mein Foto (1).PNG")).unwrap();
        assert_eq!(first, "Mein-Foto-1.png");
        assert_eq!(attachment_bytes(&mut ws, PNG, "other.png").unwrap(), first);
        assert_eq!(attachment_bytes(&mut ws, b"else", "mein foto 1.png").unwrap(), "mein-foto-1-2.png");
        assert_eq!(attachment_bytes(&mut ws, b"more", "mein foto 1.png").unwrap(), "mein-foto-1-3.png");
        assert_eq!(attachment(&mut ws, &from.join("empty.txt")).unwrap(), "empty.txt");
        assert_eq!(fs::read(ws.attachments().join(&first)).unwrap(), PNG);
        assert!(attachment(&mut ws, &from).is_err());
        assert!(attachment(&mut ws, &from.join("missing.png")).is_err());
    }

    #[test]
    fn names_are_safe_on_every_system() {
        let name = |text: &str| {
            let (stem, ext) = safe_name(text);
            format!("{stem}|{ext}")
        };
        assert_eq!(name("../../etc/passwd"), "etc-passwd|");
        assert_eq!(name("日本 語.webp"), "日本-語|webp");
        assert_eq!(name("CON.png"), "CON-note|png");
        assert_eq!(name("Cafe\u{301}.tar.gz"), "Cafe-tar|gz");
        assert_eq!(name("....."), "file|");
        assert_eq!(name(".png"), "file|png");
        assert_eq!(name("a.not an ending"), "a-not-an-ending|");
        assert!(safe_name(&"é".repeat(400)).0.len() <= 82);
    }

    #[test]
    fn links_to_attachments_can_be_read_back() {
        for name in ["a-b.png", "with space (1).png", "é.pdf"] {
            assert_eq!(attachment_name(&attachment_link(name)).as_deref(), Some(name));
        }
        assert_eq!(attachment_name("./attachments/a.pdf#page=2").as_deref(), Some("a.pdf"));
        for link in [
            "attachments/",
            "attachments/../tasks.json",
            "attachments/%2e%2e%2fx",
            "a.png",
            "/attachments/a",
            "attachments/.x",
        ] {
            assert_eq!(attachment_name(link), None, "{link}");
        }
    }

    #[test]
    fn a_file_that_is_too_large_is_refused() {
        let dir = fsx::scratch("attach-large");
        fs::write(dir.join("a"), b"12345").unwrap();
        assert_eq!(read_limited(&dir.join("a"), 5).unwrap(), b"12345");
        assert!(read_limited(&dir.join("a"), 4).unwrap_err().starts_with("it is larger than"));
        assert!(read_limited(&dir, 4).is_err());
    }

    #[test]
    fn only_attachments_without_any_use_are_listed() {
        let mut ws = workspace("attach-unused");
        let put = |ws: &mut Workspace, name: &str| attachment_bytes(ws, name.as_bytes(), name).unwrap();
        for name in
            ["note.png", "canvas.png", "task.pdf", "front.png", "trash.png", "none.png", "note.png.txt", "été.png"]
        {
            put(&mut ws, name);
        }
        fs::write(ws.attachments().join("by hand (1).png"), b"h").unwrap();
        fs::write(ws.attachments().join("also by hand.png"), b"a").unwrap();
        ws.pages.create(
            Shelf::Notes,
            "",
            "A",
            "![](attachments/Note.png) ![](attachments/by%20hand%20%281%29.png) ![](attachments/%C3%A9t%C3%A9.png)",
        );
        fs::write(ws.root().join("documents/b.md"), "---\ncover: attachments/front.png\n---\n").unwrap();
        ws.put("Add", Task { description: "see attachments/task.pdf.".into(), ..Task::new("T") });
        let canvas = ws.boards.create(Info::new("C"));
        let mut draft = ws.boards.get_mut(&canvas).unwrap().edit(Actor::Human, "Add");
        draft.put(Node::new(Kind::Image { file: "canvas.png".into(), alt: String::new() }, 0.0, 0.0));
        draft.commit().unwrap();
        let gone = ws.pages.create(Shelf::Notes, "", "Gone", "![](attachments/trash.png)");
        ws.save();
        ws.remove(&[Ref::new(RefKind::Note, gone)]);
        assert_eq!(unused_attachments(&mut ws), ["also by hand.png", "none.png", "note-png.txt"]);
    }

    #[test]
    fn pictures_are_known_by_their_content() {
        assert_eq!(image_type(PNG), Some("image/png"));
        assert_eq!(image_type(b"\xff\xd8\xff\xe0"), Some("image/jpeg"));
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_type(b"<?xml version='1.0'?>\n<svg xmlns='x'>"), Some("image/svg+xml"));
        assert_eq!(image_type(b"text about <svg"), None);
        assert_eq!(image_type(b""), None);
    }

    #[test]
    fn unused_ones_are_only_listed_when_that_is_certain() {
        let mut ws = workspace("unused-certain");
        for name in ["by hand.png", "a(1).png", "Cafe\u{301}.png", "a&b.png", "a\"b.png", "free one.png"] {
            fs::write(ws.attachments().join(name), name).unwrap();
        }
        let text = "50%ff ![](attachments/by%20hand.png) ![](attachments/a\\(1\\).png) ![](attachments/Café.png)";
        ws.pages.create(Shelf::Notes, "", "a", text);
        assert_eq!(unused_attachments(&mut ws), ["free one.png"]);
    }

    #[cfg(unix)]
    #[test]
    fn only_files_inside_a_folder_are_read() {
        let dir = files("read-inside", &[("in/a.txt", b"a"), ("secret", b"s")]);
        let inside = dir.join("in");
        std::os::unix::fs::symlink(dir.join("secret"), inside.join("out.txt")).unwrap();
        std::os::unix::fs::symlink(inside.join("a.txt"), inside.join("near.txt")).unwrap();
        let read = |name: &str| read_inside(&inside, name, 10);
        assert_eq!((read("a.txt"), read("near.txt")), (Ok(b"a".to_vec()), Ok(b"a".to_vec())));
        assert_eq!(read("out.txt"), Err("it is a link to another place".into()));
        assert!(read("../secret").is_err() && read("none").is_err());
        // A pipe or socket would never come to an end. Its path has to be short when it is made.
        let short = std::env::temp_dir().join(crate::Id::new("s").as_str());
        let _socket = std::os::unix::net::UnixListener::bind(&short).unwrap();
        std::fs::rename(&short, inside.join("s")).unwrap();
        assert_eq!(read("s"), Err("it is not a file".into()));
    }
}
