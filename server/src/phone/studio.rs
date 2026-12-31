use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Answer, Place, unknown};

mod board;
mod doc;
mod formula;
mod model;
mod sheet;
mod svg;

pub const MOST_ROWS: usize = 500;
const PICTURE: u64 = 8 << 20;
const TEXT: u64 = 1 << 20;
const SHEET: u64 = 8 << 20;
const SKIP: [&str; 10] = ["node_modules", "target", "dist", "build", "zig-out", "vendor", "venv", "__pycache__", "Library", "Pods"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Sheet,
    Doc,
    Board,
    Design,
    Model,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Sheet => "sheet",
            Kind::Doc => "doc",
            Kind::Board => "board",
            Kind::Design => "design",
            Kind::Model => "model",
        }
    }

    fn named(w: &str) -> Option<Kind> {
        [Kind::Sheet, Kind::Doc, Kind::Board, Kind::Design, Kind::Model].into_iter().find(|k| k.word() == w)
    }
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    match verb {
        "list" => list(at, ask),
        "read" => read(at, ask),
        "edit" => edit(at, ask),
        "export" => export(at, ask),
        "new" => make(at, ask),
        _ => Err(unknown()),
    }
}

pub fn ext(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn kind_of(path: &Path) -> Option<Kind> {
    if board::is_board(path) {
        return Some(Kind::Board);
    }
    Some(match ext(path).as_str() {
        "csv" | "tsv" => Kind::Sheet,
        "md" | "markdown" => Kind::Doc,
        "svg" | "html" | "htm" => Kind::Design,
        "stl" | "obj" | "glb" | "gltf" => Kind::Model,
        _ => return None,
    })
}

pub fn inside(work: &Path, path: &str) -> Result<PathBuf, String> {
    if path.trim().is_empty() {
        return Err("Say which file.".into());
    }
    let raw = Path::new(path);
    let raw = if raw.is_absolute() { raw.to_path_buf() } else { work.join(raw) };
    let real = raw.canonicalize().map_err(|_| "That file is not there anymore.".to_string())?;
    let root = work.canonicalize().map_err(|_| "The work folder is missing.".to_string())?;
    if real.starts_with(&root) { Ok(real) } else { Err("Only files in your projects can be opened.".into()) }
}

pub fn unix(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

pub fn stamp(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().take(12).map(|b| format!("{b:02x}")).collect()
}

pub fn pretty(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let stem = match name.to_lowercase().find(".vouyboard") {
        Some(i) if name.is_char_boundary(i) => name[..i].to_string(),
        _ => path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(name),
    };
    let words = stem.replace(['-', '_'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let mut c = words.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => "Untitled".into(),
    }
}

fn place(work: &Path, path: &Path) -> String {
    let root = work.canonicalize().unwrap_or_else(|_| work.to_path_buf());
    path.strip_prefix(&root).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| path.to_string_lossy().to_string())
}

fn project(work: &Path, path: &Path) -> String {
    place(work, path).split('/').next().unwrap_or_default().to_string()
}

pub fn read_bytes(path: &Path, most: u64) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > most {
        return Err(format!("This file is too big to open on the phone ({} MB at most).", most >> 20));
    }
    std::fs::read(path).map_err(|_| "This file can't be read.".to_string())
}

pub fn write_atomic(path: &Path, bytes: &[u8], was: Option<&str>) -> Result<(), String> {
    let was = was.filter(|s| !s.is_empty());
    let _one = was.and(path.parent()).and_then(|d| std::fs::File::open(d).ok()).filter(|f| f.lock().is_ok());
    if let Some(was) = was {
        let now = std::fs::read(path).map(|b| stamp(&b)).unwrap_or_default();
        if now != was {
            return Err("This changed on the computer. Open it again.".into());
        }
    }
    let dir = path.parent().ok_or("This file has no folder.")?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.vouy-{}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|_| "The file could not be saved.".to_string())?;
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    std::fs::rename(&tmp, path).map_err(|_| {
        let _ = std::fs::remove_file(&tmp);
        "The file could not be saved.".to_string()
    })
}

fn walk(root: &Path, mut each: impl FnMut(&Path, &std::fs::Metadata)) {
    let mut todo = std::collections::VecDeque::from([(root.to_path_buf(), 0)]);
    let mut seen = 0;
    while let Some((dir, depth)) = todo.pop_front() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > 30_000 {
                return;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || SKIP.contains(&name.as_str()) {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() && depth < 5 {
                todo.push_back((e.path(), depth + 1));
            } else if ft.is_file()
                && let Ok(meta) = e.metadata()
            {
                each(&e.path(), &meta);
            }
        }
    }
}

fn worth(path: &Path) -> bool {
    !matches!(ext(path).as_str(), "html" | "htm") || !path.components().any(|c| ["public", "static", "templates", "docs", "coverage"].contains(&c.as_os_str().to_string_lossy().as_ref()))
}

fn list(at: &Place, ask: &Value) -> Answer {
    let want = ask["kind"].as_str().and_then(Kind::named);
    let root = match ask["cwd"].as_str().filter(|c| !c.is_empty()) {
        Some(c) => inside(&at.work, c)?,
        None => at.work.clone(),
    };
    let mut found: Vec<(u64, PathBuf, Kind, u64)> = vec![];
    walk(&root, |p, meta| {
        if let Some(k) = kind_of(p).filter(|k| want.is_none_or(|w| w == *k))
            && worth(p)
        {
            found.push((unix(meta.modified()), p.to_path_buf(), k, meta.len()));
        }
    });
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let cut = found.len() > MOST_ROWS;
    let items: Vec<Value> = found
        .into_iter()
        .take(MOST_ROWS)
        .enumerate()
        .map(|(n, (t, p, k, size))| {
            let preview = if n < 60 { preview(&p, k) } else { Value::Null };
            json!({"path": p, "kind": k.word(), "name": name_of(&p, k), "project": project(&at.work, &p), "place": place(&at.work, &p), "at": t, "size": size, "preview": preview})
        })
        .collect();
    Ok(json!({"items": items, "cut": cut}))
}

fn name_of(path: &Path, k: Kind) -> String {
    if k == Kind::Board
        && let Some(t) = board::title_of(path)
    {
        return t;
    }
    pretty(path)
}

fn preview(path: &Path, k: Kind) -> Value {
    let small = |most| read_bytes(path, most).ok();
    match k {
        Kind::Sheet => small(SHEET).map_or(Value::Null, |b| sheet::preview(path, &b)),
        Kind::Doc => small(TEXT).map_or(Value::Null, |b| doc::preview(&String::from_utf8_lossy(&b))),
        Kind::Board => small(16 << 20).and_then(|b| board::preview(&b)).unwrap_or(Value::Null),
        Kind::Design if ext(path) == "svg" => small(64 << 10).map_or(json!({"svg": null}), |b| json!({"svg": String::from_utf8_lossy(&b)})),
        Kind::Design => small(TEXT).map_or(Value::Null, |b| doc::preview(&svg::page_words(&String::from_utf8_lossy(&b)))),
        Kind::Model => model::preview(path),
    }
}

fn opened(at: &Place, ask: &Value) -> Result<(PathBuf, Kind), String> {
    let path = inside(&at.work, ask["path"].as_str().unwrap_or_default())?;
    let k = kind_of(&path).ok_or("This kind of file opens in Files, not in Studio.")?;
    Ok((path, k))
}

fn read(at: &Place, ask: &Value) -> Answer {
    let (path, k) = opened(at, ask)?;
    show(at, &path, k)
}

fn show(at: &Place, path: &Path, k: Kind) -> Answer {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let most = match k {
        Kind::Sheet => SHEET,
        Kind::Model => 64 << 20,
        Kind::Board => 16 << 20,
        _ => TEXT,
    };
    let bytes = if k == Kind::Model { vec![] } else { read_bytes(path, most)? };
    let mut out = match k {
        Kind::Sheet => sheet::read(path, &bytes),
        Kind::Doc => doc::read(&String::from_utf8_lossy(&bytes)),
        Kind::Board => board::read(&bytes)?,
        Kind::Design => svg::read(path, &String::from_utf8_lossy(&bytes)),
        Kind::Model => model::read(path, PICTURE)?,
    };
    let stamp = if k == Kind::Model { format!("{}-{}", meta.len(), unix(meta.modified())) } else { stamp(&bytes) };
    for (key, v) in [
        ("path", json!(path)),
        ("kind", json!(k.word())),
        ("name", json!(name_of(path, k))),
        ("project", json!(project(&at.work, path))),
        ("place", json!(place(&at.work, path))),
        ("at", json!(unix(meta.modified()))),
        ("stamp", json!(stamp)),
    ] {
        out[key] = v;
    }
    Ok(out)
}

fn edit(at: &Place, ask: &Value) -> Answer {
    let (path, k) = opened(at, ask)?;
    let most = if k == Kind::Sheet { SHEET } else if k == Kind::Board { 16 << 20 } else { TEXT };
    let bytes = read_bytes(&path, most)?;
    let was = ask["stamp"].as_str().unwrap_or_default();
    if was.is_empty() {
        return Err("Open it again before you change it.".into());
    }
    if stamp(&bytes) != was {
        return Err("This changed on the computer. Open it again.".into());
    }
    let text = String::from_utf8(bytes.clone()).map_err(|_| "This file is not plain text, so it can't be changed here.".to_string())?;
    let next = match k {
        Kind::Sheet => sheet::edit(&path, &text, ask)?,
        Kind::Doc => doc::edit(&text, ask)?,
        Kind::Board => board::edit(&text, ask)?,
        Kind::Design if ext(&path) == "svg" => svg::edit(&text, ask)?,
        Kind::Design => return Err("Ask Vouy in the task to change this page.".into()),
        Kind::Model => return Err("Ask Vouy in the task to change this model.".into()),
    };
    if next.len() as u64 > most {
        return Err(format!("That would make the file too big to open on the phone ({} MB at most).", most >> 20));
    }
    if next != text {
        write_atomic(&path, next.as_bytes(), Some(&stamp(&bytes)))?;
    }
    show(at, &path, k)
}

fn mime(path: &Path) -> &'static str {
    match ext(path).as_str() {
        "csv" => "text/csv",
        "tsv" => "text/tab-separated-values",
        "md" | "markdown" => "text/markdown",
        "svg" => "image/svg+xml",
        "html" | "htm" => "text/html",
        "stl" => "model/stl",
        "obj" => "model/obj",
        "glb" => "model/gltf-binary",
        "gltf" => "model/gltf+json",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

fn export(at: &Place, ask: &Value) -> Answer {
    use base64::Engine as _;
    let (path, k) = opened(at, ask)?;
    let bytes = read_bytes(&path, PICTURE)?;
    let base = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let (name, mime, data) = match (k, ask["as"].as_str().unwrap_or_default()) {
        (Kind::Board, "svg") => {
            let art = board::svg(&bytes)?;
            (format!("{}.svg", base.trim_end_matches(".json").trim_end_matches(".vouyboard")), "image/svg+xml", art.into_bytes())
        }
        (Kind::Sheet, "csv") if ext(&path) == "tsv" => (format!("{}.csv", base.trim_end_matches(".tsv")), "text/csv", sheet::as_csv(&path, &bytes).into_bytes()),
        (_, "" | "file") => (base, mime(&path), bytes),
        (_, other) if ext(&path) == other => (base, mime(&path), bytes),
        _ => return Err("That kind of export is not there for this file.".into()),
    };
    Ok(json!({"name": name, "mime": mime, "data": base64::engine::general_purpose::STANDARD.encode(data)}))
}

const NEW_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 800 500\">\n  <rect x=\"40\" y=\"40\" width=\"720\" height=\"420\" rx=\"24\" fill=\"#e8eefc\"/>\n  <text x=\"400\" y=\"262\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"36\" fill=\"#1b2b4b\">Design</text>\n</svg>\n";

fn slug(name: &str, fallback: &str) -> String {
    let s: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-").chars().take(40).collect::<String>();
    if s.is_empty() { fallback.into() } else { s }
}

fn make(at: &Place, ask: &Value) -> Answer {
    let dir = inside(&at.work, ask["cwd"].as_str().unwrap_or_default())?;
    if !dir.is_dir() {
        return Err("Pick a project folder for it.".into());
    }
    let kind = ask["kind"].as_str().and_then(Kind::named).ok_or("Say what to make: a sheet, document, whiteboard or design.")?;
    let name = ask["name"].as_str().unwrap_or_default().trim().chars().take(80).collect::<String>();
    let (stem, end, body) = match kind {
        Kind::Sheet => (slug(&name, "sheet"), "csv", "\n".to_string()),
        Kind::Doc => (slug(&name, "notes"), "md", if name.is_empty() { String::new() } else { format!("# {name}\n") }),
        Kind::Board => (slug(&name, "sketch"), "vouyboard.json", board::fresh(&name)),
        Kind::Design => (slug(&name, "design"), "svg", NEW_SVG.to_string()),
        Kind::Model => return Err("Ask Vouy in a task to make a 3D model.".into()),
    };
    for n in 1..1000 {
        let path = dir.join(if n == 1 { format!("{stem}.{end}") } else { format!("{stem}-{n}.{end}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                std::io::Write::write_all(&mut f, body.as_bytes()).map_err(|e| e.to_string())?;
                if matches!(kind, Kind::Sheet | Kind::Doc) {
                    mine(&at.home, &path);
                }
                return Ok(json!({"path": path}));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("The file could not be made there.".into()),
        }
    }
    Err("Could not find a free name.".into())
}

pub fn made_here(home: &Path) -> Value {
    std::fs::read_to_string(home.join(".vouy/pages.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn mine(home: &Path, path: &Path) {
    let mut all = made_here(home);
    all[path.to_string_lossy().as_ref()] = json!({"by": "you", "at": unix(Ok(std::time::SystemTime::now()))});
    let file = home.join(".vouy/pages.json");
    let _ = std::fs::create_dir_all(home.join(".vouy"));
    let _ = write_atomic(&file, all.to_string().as_bytes(), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_saves_of_the_same_version_do_not_both_win() {
        let dir = temp("race");
        let file = dir.join("plan.md");
        for round in 0..20 {
            std::fs::write(&file, format!("- [ ] step {round}")).unwrap();
            let was = stamp(format!("- [ ] step {round}").as_bytes());
            let all: Vec<_> = (0..4).map(|n| {
                let (file, was) = (file.clone(), was.clone());
                std::thread::spawn(move || write_atomic(&file, format!("phone {n}").as_bytes(), Some(&was)).is_ok())
            }).collect();
            let won = all.into_iter().filter_map(|t| t.join().ok()).filter(|ok| *ok).count();
            assert_eq!(won, 1, "round {round}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    pub fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vouy-studio-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }

    #[test]
    fn only_files_inside_the_work_folder_open() {
        let d = temp("inside");
        let work = d.join("work");
        std::fs::create_dir_all(work.join("aurora")).unwrap();
        std::fs::write(work.join("aurora/a.csv"), "a\n").unwrap();
        std::fs::write(d.join("secret.csv"), "x\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(d.join("secret.csv"), work.join("aurora/link.csv")).unwrap();
        assert!(inside(&work, "aurora/a.csv").is_ok());
        assert!(inside(&work, &work.join("aurora/../../secret.csv").to_string_lossy()).is_err());
        #[cfg(unix)]
        assert!(inside(&work, "aurora/link.csv").is_err());
        assert!(inside(&work, "").is_err());
    }

    #[test]
    fn a_new_file_gets_a_free_name_and_lists_with_its_kind() {
        let d = temp("new");
        let work = d.join("work");
        std::fs::create_dir_all(work.join("aurora")).unwrap();
        let at = Place { home: d.join("home"), work: work.clone() };
        let cwd = work.join("aurora").to_string_lossy().to_string();
        let a = make(&at, &json!({"cwd": cwd, "kind": "sheet", "name": "Budget 2027"})).unwrap();
        let b = make(&at, &json!({"cwd": cwd, "kind": "sheet", "name": "Budget 2027"})).unwrap();
        assert!(a["path"].as_str().unwrap().ends_with("budget-2027.csv"));
        assert!(b["path"].as_str().unwrap().ends_with("budget-2027-2.csv"));
        make(&at, &json!({"cwd": cwd, "kind": "board", "name": "Pricing page"})).unwrap();
        let all = list(&at, &json!({})).unwrap();
        let names: Vec<&str> = all["items"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"Pricing page") && names.contains(&"Budget 2027"), "{names:?}");
        assert!(made_here(&at.home)[a["path"].as_str().unwrap()]["by"] == "you");
        assert!(make(&at, &json!({"cwd": cwd, "kind": "model"})).is_err());
    }

    #[test]
    fn an_edit_never_overwrites_a_change_it_has_not_seen() {
        let d = temp("stamp");
        let work = d.join("work");
        std::fs::create_dir_all(work.join("p")).unwrap();
        std::fs::write(work.join("p/n.md"), "- [ ] one\n").unwrap();
        let at = Place { home: d.join("home"), work: work.clone() };
        let path = work.join("p/n.md").to_string_lossy().to_string();
        let first = read(&at, &json!({"path": path})).unwrap();
        std::fs::write(work.join("p/n.md"), "- [ ] one\n- [ ] two\n").unwrap();
        assert!(edit(&at, &json!({"path": path, "stamp": first["stamp"], "line": 0, "done": true})).unwrap_err().contains("changed"));
        let now = read(&at, &json!({"path": path})).unwrap();
        let after = edit(&at, &json!({"path": path, "stamp": now["stamp"], "line": 1, "done": true})).unwrap();
        assert_eq!(std::fs::read_to_string(work.join("p/n.md")).unwrap(), "- [ ] one\n- [x] two\n");
        assert_eq!(after["blocks"][1]["done"], true);
    }

    #[test]
    fn an_edit_never_makes_a_file_too_big_to_open() {
        let d = temp("grow");
        let work = d.join("work");
        std::fs::create_dir_all(work.join("p")).unwrap();
        std::fs::write(work.join("p/s.csv"), "a,b\n").unwrap();
        let at = Place { home: d.join("home"), work: work.clone() };
        let path = work.join("p/s.csv").to_string_lossy().to_string();
        let first = read(&at, &json!({"path": path})).unwrap();
        let big = "x".repeat(30 << 10);
        let cells: Vec<Value> = (0..300).map(|r| json!({"row": r, "col": 0, "text": big})).collect();
        assert!(edit(&at, &json!({"path": path, "stamp": first["stamp"], "cells": cells})).unwrap_err().contains("too big"));
        assert_eq!(std::fs::read_to_string(work.join("p/s.csv")).unwrap(), "a,b\n");
        assert!(read(&at, &json!({"path": path})).is_ok());
    }
}
