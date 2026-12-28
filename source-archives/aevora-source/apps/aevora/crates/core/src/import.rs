//! Files from other places, and pages to other places.

mod attachments;
mod canvas;
mod export;
mod links;

pub use attachments::{attachment, attachment_bytes, attachment_link, attachment_name, image_type, unused_attachments};
pub use canvas::canvas;
pub use export::{PageFormat, export_page};

use crate::frontmatter::{self, FrontMatter};
use crate::pages::{Shelf, relative};
use crate::search::fold;
use crate::{Id, Ref, Workspace, fsx, markdown};
use attachments::{MAX_FILE_BYTES, Store, ending, file_name, read_limited, stem_of};
use jiff::tz::TimeZone;
use jiff::{Timestamp, civil};
use links::{Edits, RawLink, apply, percent_decode, raw_links, scheme};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

const MAX_PAGE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PAGES: usize = 50_000;
const LISTED: usize = 50;
const WRITERS: usize = 8;
const PAGE_ENDINGS: [&str; 7] = ["md", "markdown", "mdown", "mkd", "mdx", "txt", "text"];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub added: Vec<Ref>,
    pub attachments: usize,
    /// Files that were left out and why, in plain words.
    pub skipped: Vec<String>,
}

/// Copies one Markdown or text file, or a folder of them (Quiet, Obsidian and
/// similar), into the workspace. The originals are only read.
///
/// A folder becomes a folder of the same name. Pictures and files that the
/// pages use become attachments when they are inside the chosen folder, or
/// for a single file inside the folder it is in. A page whose title is in use
/// gets a number, so that links go on leading to the same page.
pub fn markdown(ws: &mut Workspace, from: &Path, shelf: Shelf) -> Result<Report, String> {
    markdown_at(ws, from, shelf, crate::time::now(), &crate::time::local_zone())
}

fn markdown_at(
    ws: &mut Workspace,
    from: &Path,
    shelf: Shelf,
    now: Timestamp,
    zone: &TimeZone,
) -> Result<Report, String> {
    let from = from.canonicalize().map_err(|e| format!("Could not open {}: {e}", from.display()))?;
    if from.starts_with(ws.root()) {
        return Err("This is already part of the workspace.".into());
    }
    let mut source = Source::of(&from, ws.root())?;
    let mut pages = source.read_pages(now, zone);
    if from.is_file() && pages.is_empty() {
        return Err(source.skipped.pop().unwrap_or_else(|| "The file is empty.".into()));
    }
    let names = Names::of(&source.root, &pages, &source.others);
    let mut linked = BTreeSet::new();
    for page in &mut pages {
        page.links = raw_links(&page.body).into_iter().filter_map(|l| resolve(l, page, &names, &mut source)).collect();
        linked.extend(page.links.iter().filter_map(|l| if let Target::Page(at) = l.to { Some(at) } else { None }));
    }
    give_titles(ws, &mut pages, &linked);

    let mut store = Store::open(&ws.attachments());
    let texts = rewrite_all(&pages, &mut source, &mut store);
    let written = write_pages(ws, &from, shelf, &mut pages, texts);
    let paths = match written {
        Ok(paths) => paths,
        Err(problem) => {
            store.undo();
            return Err(problem);
        }
    };
    let mut report = Report { attachments: store.added.len(), ..Report::default() };
    for (page, path) in pages.iter().zip(paths) {
        match ws.pages.adopt(&path, &ws.writer) {
            Some(id) => report.added.push(Ref::new(shelf.kind(), id)),
            None => source.skip(&page.from, "it could not be read back after copying"),
        }
    }
    report.skipped = source.finish();
    Ok(report)
}

// Finding files

/// The files that one import may read.
struct Source {
    is_single: bool,
    /// Nothing outside this folder is read.
    root: PathBuf,
    /// The folder of the workspace, which may be inside `root`.
    own: PathBuf,
    pages: Vec<PathBuf>,
    others: Vec<PathBuf>,
    used: HashSet<PathBuf>,
    skipped: Vec<String>,
}

impl Source {
    fn of(from: &Path, own: &Path) -> Result<Self, String> {
        let is_single = from.is_file();
        let root = if is_single { from.parent().unwrap_or(from) } else { from };
        let mut this = Self {
            is_single,
            root: root.into(),
            own: own.into(),
            pages: Vec::new(),
            others: Vec::new(),
            used: HashSet::new(),
            skipped: Vec::new(),
        };
        if is_single && !has_page_ending(from) {
            return Err("This is not a Markdown or text file.".into());
        }
        this.walk(if is_single { 1 } else { usize::MAX })?;
        if is_single {
            this.pages = vec![from.into()];
            this.skipped.clear();
        }
        Ok(this)
    }

    fn walk(&mut self, depth: usize) -> Result<(), String> {
        let mut open = vec![(self.root.clone(), 0, false)];
        while let Some((dir, level, only_files)) = open.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(error) => {
                    self.skip(&dir, &error.to_string());
                    continue;
                }
            };
            for entry in entries.flatten() {
                let (path, name) = (entry.path(), entry.file_name());
                let name = name.to_string_lossy();
                if name.starts_with('.') || name == "node_modules" || path == self.own {
                    continue;
                }
                match entry.file_type() {
                    Ok(kind) if kind.is_symlink() => self.skip(&path, "it is a link to another place"),
                    Ok(kind) if kind.is_dir() && level < depth => {
                        open.push((path, level + 1, only_files || name.ends_with(".assets")));
                    }
                    Ok(kind) if kind.is_file() && !only_files && has_page_ending(&path) => self.pages.push(path),
                    Ok(kind) if kind.is_file() => self.others.push(path),
                    _ => {}
                }
            }
            if self.pages.len() > MAX_PAGES && depth > 1 {
                return Err(format!("There are more than {MAX_PAGES} pages in this folder. Choose a smaller one."));
            }
        }
        self.pages.sort();
        self.others.sort();
        Ok(())
    }

    fn name(&self, path: &Path) -> String {
        relative(&self.root, path).unwrap_or_else(|| path.display().to_string())
    }

    fn skip(&mut self, path: &Path, reason: &str) {
        let line = format!("{}: {reason}", self.name(path));
        self.skip_line(line);
    }

    fn skip_line(&mut self, line: String) {
        if !self.skipped.contains(&line) {
            self.skipped.push(line);
        }
    }

    fn read_pages(&mut self, now: Timestamp, zone: &TimeZone) -> Vec<Incoming> {
        let mut out = Vec::new();
        for path in self.pages.clone() {
            match read_text(&path) {
                Ok(text) => out.push(Incoming::new(path, &self.root, &text, now, zone)),
                Err(problem) => self.skip(&path, &problem),
            }
        }
        out
    }

    /// Where a link in a page of the folder `dir` leads.
    fn find(&self, dir: &Path, link: &str) -> Place {
        if link.is_empty() || link.starts_with(['#', '?']) || link.starts_with("//") {
            return Place::Elsewhere;
        }
        match scheme(link) {
            Some("file") => return Place::Outside,
            Some(_) => return Place::Elsewhere,
            None => {}
        }
        let plain = percent_decode(link);
        let cut = plain.split(['#', '?']).next().unwrap_or("");
        let mut last = Place::Missing;
        for text in [plain.to_string(), cut.to_string(), cut.replace('\\', "/"), format!("{cut}.md")] {
            let base = if text.starts_with('/') { &self.root } else { dir };
            match self.open(base, &text) {
                Place::Missing => {}
                Place::Outside => last = Place::Outside,
                found => return found,
            }
        }
        last
    }

    fn open(&self, base: &Path, link: &str) -> Place {
        let mut path = base.to_path_buf();
        for part in link.split('/').filter(|p| !p.is_empty()) {
            if part == ".." && path != self.root {
                path.pop();
                continue;
            }
            match fsx::join_inside(&path, part) {
                Some(next) => path = next,
                None => return Place::Outside,
            }
        }
        match path.canonicalize() {
            Err(_) => Place::Missing,
            Ok(real) if !real.starts_with(&self.root) || real.starts_with(&self.own) => Place::Outside,
            Ok(real) if real.is_file() => Place::File(real),
            Ok(_) => Place::Elsewhere,
        }
    }

    /// Whether a file that is not imported is a page all the same, which the
    /// person may bring in later.
    fn is_other_page(&self, path: &Path) -> bool {
        self.is_single
            && has_page_ending(path)
            && !matches!(ending(path).as_str(), "txt" | "text")
            && !self.others.iter().any(|other| other == path)
    }

    fn is_hidden(&self, path: &Path) -> bool {
        let inside = path.strip_prefix(&self.root).unwrap_or(path);
        inside.components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')))
    }

    /// The list for the report, with what no page uses at the end.
    fn finish(mut self) -> Vec<String> {
        let unused: Vec<PathBuf> = self.others.iter().filter(|p| !self.used.contains(*p)).cloned().collect();
        if !self.is_single {
            for path in unused.iter().take(LISTED) {
                self.skip(path, "it is not a Markdown or text file, and no page uses it");
            }
            if unused.len() > LISTED {
                self.skip_line(format!("{} more files that no page uses", unused.len() - LISTED));
            }
        }
        self.skipped
    }
}

#[derive(Debug, PartialEq)]
enum Place {
    /// A web address, a heading, a folder and so on.
    Elsewhere,
    File(PathBuf),
    Missing,
    Outside,
}

fn has_page_ending(path: &Path) -> bool {
    PAGE_ENDINGS.contains(&ending(path).as_str())
}

fn read_text(path: &Path) -> Result<String, String> {
    let bytes = read_limited(path, MAX_PAGE_BYTES)?;
    if bytes.contains(&0) {
        return Err("it is not a text file".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "it is not UTF-8 text")?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).replace("\r\n", "\n"))
}

// Pages on their way in

struct Incoming {
    from: PathBuf,
    /// The path below the chosen folder, without the ending.
    place: String,
    stem: String,
    title: String,
    front: FrontMatter,
    body: String,
    created: Timestamp,
    updated: Timestamp,
    links: Vec<Link>,
}

impl Incoming {
    fn new(from: PathBuf, root: &Path, text: &str, now: Timestamp, zone: &TimeZone) -> Self {
        let (mut front, body) = frontmatter::split(text);
        let stem = stem_of(&from);
        let title = front.get("title").map(|t| clean_title(&t)).filter(|t| !t.is_empty());
        let (created, updated) = times(&front, &from, now, zone);
        for (key, used) in [("created", created), ("updated", updated)] {
            let other = front.get(key).filter(|old| !old.trim().is_empty() && parse_time(old, zone) != Some(used));
            if let Some(old) = other {
                front.set(&format!("original-{key}"), Some(&old));
            }
        }
        Self {
            place: relative(root, &from.with_extension("")).unwrap_or_else(|| stem.clone()),
            title: title.unwrap_or_else(|| clean_title(&stem)),
            body: body.to_string(),
            links: Vec::new(),
            from,
            stem,
            front,
            created,
            updated,
        }
    }

    fn dir(&self) -> &Path {
        self.from.parent().unwrap_or(&self.from)
    }
}

fn clean_title(title: &str) -> String {
    let title: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    title.trim().to_string()
}

/// When a page was made and last changed: from its front matter, else from
/// the file.
fn times(front: &FrontMatter, path: &Path, now: Timestamp, zone: &TimeZone) -> (Timestamp, Timestamp) {
    const CREATED: [&str; 6] = ["created", "created_at", "createdAt", "creation_date", "date created", "date"];
    const UPDATED: [&str; 7] =
        ["updated", "updated_at", "updatedAt", "modified", "last_modified", "lastmod", "date modified"];
    let find = |keys: &[&str]| keys.iter().find_map(|k| parse_time(&front.get(k)?, zone)).filter(|t| *t <= now);
    let info = fs::metadata(path).ok();
    let on_disk = |time: Option<std::time::SystemTime>| time.and_then(|t| Timestamp::try_from(t).ok());
    let changed = on_disk(info.as_ref().and_then(|i| i.modified().ok())).unwrap_or(now).min(now);
    let born = on_disk(info.and_then(|i| i.created().ok())).unwrap_or(changed).min(changed);
    let created = find(&CREATED);
    let updated = find(&UPDATED).unwrap_or(changed);
    (created.unwrap_or(born.min(updated)), updated.max(created.unwrap_or(updated)))
}

fn parse_time(text: &str, zone: &TimeZone) -> Option<Timestamp> {
    text.parse::<Timestamp>()
        .ok()
        .or_else(|| Some(text.parse::<civil::DateTime>().ok()?.to_zoned_datetime(zone.clone()).ok()?.timestamp()))
}

/// Finds pages and files by name, as `[[links]]` do.
struct Names {
    by_path: HashMap<PathBuf, usize>,
    /// Pages by file name and by title.
    pages: ByName<usize>,
    files: ByName<PathBuf>,
}

/// The keys are folded names.
type ByName<T> = HashMap<String, Vec<Named<T>>>;

/// The name and the place are in small letters.
struct Named<T> {
    name: String,
    place: String,
    what: T,
}

impl Names {
    fn of(root: &Path, pages: &[Incoming], others: &[PathBuf]) -> Self {
        let mut this = Self { by_path: HashMap::new(), pages: HashMap::new(), files: HashMap::new() };
        for (at, page) in pages.iter().enumerate() {
            this.by_path.insert(page.from.clone(), at);
            let place = page.place.to_lowercase();
            let (stem, title) = (page.stem.to_lowercase(), page.title.to_lowercase());
            if title != stem {
                add(&mut this.pages, title, &place, at);
            }
            add(&mut this.pages, stem, &place, at);
        }
        for path in others {
            let place = relative(root, path).unwrap_or_default().to_lowercase();
            add(&mut this.files, last_part(&place).to_string(), &place, path.clone());
        }
        this
    }
}

fn add<T>(to: &mut ByName<T>, name: String, place: &str, what: T) {
    to.entry(fold(&name)).or_default().push(Named { name, place: place.into(), what });
}

/// Files from a Mac may have the accents of their names as characters of
/// their own.
fn is_same_name(a: &str, b: &str) -> bool {
    let is_apart = |name: &str| name.contains(|c| ('\u{300}'..='\u{36f}').contains(&c));
    a == b || (!a.is_ascii() && !b.is_ascii() && is_apart(a) != is_apart(b) && fold(a) == fold(b))
}

fn last_part(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The one that a name means: next to the page that uses it, else the one
/// least deep in folders.
fn nearest<'a, T>(all: &'a ByName<T>, name: &str, dir: &str) -> Option<&'a T> {
    let name = name.trim_matches('/').to_lowercase();
    let (last, near) = (last_part(&name), format!("{}{name}", dir.to_lowercase()));
    let suffix = format!("/{}", fold(&name));
    all.get(&fold(last))?
        .iter()
        .filter(|n| is_same_name(&n.name, last))
        .filter(|n| !name.contains('/') || format!("/{}", fold(&n.place)).ends_with(&suffix))
        .min_by_key(|n| (n.name != last, n.place != near, n.place != name, n.place.matches('/').count(), &n.place))
        .map(|n| &n.what)
}

/// Gives every page a title that its links can use. Pages that nothing links
/// to may share a title among themselves, like the `README` of each folder.
fn give_titles(ws: &Workspace, pages: &mut [Incoming], linked: &BTreeSet<usize>) {
    let mut taken = HashSet::new();
    for page in ws.pages.iter() {
        taken.insert(page.title.to_lowercase());
        taken.extend(page.path().file_stem().map(|s| s.to_string_lossy().to_lowercase()));
    }
    // Where the search for a free number goes on, for titles that many share.
    let mut last: HashMap<String, usize> = HashMap::new();
    let mut free = |title: &str, taken: &HashSet<String>| {
        let last = last.entry(title.to_lowercase()).or_insert(1);
        loop {
            let name = if *last == 1 { title.to_string() } else { format!("{title} {last}") };
            if !taken.contains(&name.to_lowercase()) {
                return name;
            }
            *last += 1;
        }
    };
    let mut give = |page: &mut Incoming, keep: bool| {
        if taken.contains(&page.stem.to_lowercase()) {
            page.stem = page.title.clone();
        }
        let title = free(if page.title.is_empty() { "Untitled" } else { &page.title }, &taken);
        if title != page.title {
            (page.stem, page.title) = (title.clone(), title);
        }
        if keep {
            taken.insert(page.title.to_lowercase());
        }
    };
    for at in linked {
        if let Some(page) = pages.get_mut(*at) {
            give(page, true);
        }
    }
    for (at, page) in pages.iter_mut().enumerate() {
        if !linked.contains(&at) {
            give(page, false);
        }
    }
}

/// A link that needs a change.
struct Link {
    raw: RawLink,
    to: Target,
}

enum Target {
    Page(usize),
    /// The title of a page that is not part of the import.
    Title(String),
    File(PathBuf),
}

fn resolve(raw: RawLink, page: &Incoming, names: &Names, source: &mut Source) -> Option<Link> {
    let place = source.find(page.dir(), &raw.dest);
    let to = match place {
        Place::File(path) => match names.by_path.get(&path) {
            Some(at) => Target::Page(*at),
            None if !raw.is_image && source.is_other_page(&path) => {
                Target::Title(path.file_stem()?.to_string_lossy().into_owned())
            }
            None => Target::File(path),
        },
        Place::Outside => {
            source.skip_line(format!("{}: it is outside the folder, used in {}", raw.dest, source.name(&page.from)));
            return None;
        }
        Place::Elsewhere if !raw.is_wiki || scheme(&raw.dest).is_some() => return None,
        Place::Elsewhere | Place::Missing => return find_by_name(raw, page, names, source),
    };
    Some(Link { raw, to })
}

/// For a file that is not where the link says. Other apps find it anywhere
/// in the folder, and do not mind small and capital letters.
fn find_by_name(raw: RawLink, page: &Incoming, names: &Names, source: &mut Source) -> Option<Link> {
    let name = percent_decode(raw.dest.split('#').next().unwrap_or(""));
    let name = name.trim().trim_start_matches(['.', '/']).to_string();
    if name.is_empty() {
        return None;
    }
    let dir = page.place[..page.place.len() - last_part(&page.place).len()].to_string();
    let bare = if has_page_ending(Path::new(&name)) { name.rsplit_once('.').map_or("", |(n, _)| n) } else { &name };
    if let Some(at) = nearest(&names.pages, bare, &dir) {
        return Some(Link { raw, to: Target::Page(*at) });
    }
    if let Some(path) = nearest(&names.files, &name, &dir) {
        return Some(Link { raw, to: Target::File(path.clone()) });
    }
    if raw.is_image && (!raw.is_wiki || !ending(Path::new(&name)).is_empty()) {
        source.skip_line(format!("{}: there is no such file, used in {}", raw.dest, source.name(&page.from)));
    }
    None
}

/// The new text of every page, with its files stored as attachments.
fn rewrite_all(pages: &[Incoming], source: &mut Source, store: &mut Store) -> Vec<String> {
    let mut stored: HashMap<PathBuf, Option<String>> = HashMap::new();
    let mut texts = Vec::with_capacity(pages.len());
    for page in pages {
        let mut edits = Vec::new();
        for link in &page.links {
            match &link.to {
                Target::Page(at) => {
                    if let Some(to) = pages.get(*at) {
                        link_to_page(&page.body, &link.raw, &to.title, Some(&to.body), &mut edits);
                    }
                }
                Target::Title(title) => link_to_page(&page.body, &link.raw, title, None, &mut edits),
                Target::File(path) => {
                    let name = stored.entry(path.clone()).or_insert_with(|| source.store(path, store));
                    if let Some(name) = name {
                        link_to_file(&page.body, &link.raw, path, name, &mut edits);
                    }
                }
            }
        }
        texts.push(apply(&page.body, edits));
    }
    texts
}

impl Source {
    fn store(&mut self, path: &Path, store: &mut Store) -> Option<String> {
        self.used.insert(path.into());
        let name = file_name(path);
        let stored = read_limited(path, MAX_FILE_BYTES).and_then(|bytes| {
            if self.is_hidden(path) && image_type(&bytes).is_none() {
                return Err("it is a hidden file".into());
            }
            store.put(&bytes, &name)
        });
        stored.map_err(|problem| self.skip(path, &problem)).ok()
    }
}

fn link_to_page(body: &str, raw: &RawLink, title: &str, target: Option<&str>, edits: &mut Edits) {
    if title.contains(['[', ']', '|', '#']) || (!raw.is_wiki && raw.content.is_empty()) {
        return;
    }
    let (address, part) = raw.dest.split_once('#').unwrap_or((&raw.dest, ""));
    let part = percent_decode(part);
    let heading = target
        .and_then(|t| markdown::headings(t).into_iter().find(|h| markdown::slug(&h.text) == part.to_lowercase()))
        .map_or(part.to_string(), |h| h.text);
    let heading = if heading.is_empty() { heading } else { format!("#{heading}") };
    if raw.holds_image {
        edits.push((raw.span.start..raw.content.start, String::new()));
        edits.push((raw.content.end..raw.span.end, format!(" [[{title}{heading}]]")));
        return;
    }
    let text = if raw.is_wiki {
        let inner = body[raw.span.clone()].trim_start_matches('!').trim_start_matches('[').trim_end_matches(']');
        let name = last_part(address).trim();
        let name = if has_page_ending(Path::new(name)) { name.rsplit_once('.').map_or(name, |(n, _)| n) } else { name };
        inner.split_once('|').map_or(name, |(_, alias)| alias).to_string()
    } else {
        let bar = if raw.in_table { "/" } else { "|" };
        body[raw.content.clone()].replace('\n', " ").replace("\\|", "|").replace('|', bar).replace("]]", "] ]")
    };
    let text = text.trim();
    let is_size = raw.is_image && text.chars().all(|c| c.is_ascii_digit() || c == 'x');
    let bar = if raw.in_table { "\\|" } else { "|" };
    let alias = if text == title || is_size { String::new() } else { format!("{bar}{text}") };
    edits.push((raw.span.clone(), format!("[[{title}{heading}{alias}]]")));
}

fn link_to_file(body: &str, raw: &RawLink, path: &Path, name: &str, edits: &mut Edits) {
    let part = raw.dest.split_once('#').map(|(_, part)| format!("#{part}")).unwrap_or_default();
    let address = format!("{}{part}", attachment_link(name));
    if let Some(place) = &raw.address {
        edits.push((place.clone(), address));
    } else if raw.is_wiki {
        let file = file_name(path);
        let inner = body[raw.span.clone()].trim_end_matches(']');
        let alias = inner.split_once('|').map(|(_, alias)| alias.trim());
        let is_size = |a: &&str| a.is_empty() || a.chars().all(|c| c.is_ascii_digit() || c == 'x');
        let text = alias.filter(|a| !is_size(a)).unwrap_or(&file).replace(['[', ']'], "");
        let mark = if raw.is_image { "!" } else { "" };
        edits.push((raw.span.clone(), format!("{mark}[{text}]({address})")));
    }
}

// Writing pages

/// Writes all pages and returns where each one is. A folder is put together
/// out of sight and appears in one step.
fn write_pages(
    ws: &Workspace,
    from: &Path,
    shelf: Shelf,
    pages: &mut [Incoming],
    texts: Vec<String>,
) -> Result<Vec<PathBuf>, String> {
    let base = ws.root().join(shelf.folder());
    let mut ids: HashSet<Id> = ws.trash.entries().iter().map(|e| e.item.clone()).collect();
    let mut file = |page: &mut Incoming, stem: &str, body: &str| {
        prepare_front(ws, shelf, page, stem, &mut ids);
        page.front.join(body).into_bytes()
    };
    if from.is_file() {
        let (Some(page), Some(body)) = (pages.first_mut(), texts.first()) else { return Ok(Vec::new()) };
        let path = fsx::free_path(&base, &fsx::file_stem(&page.stem), "md", |p| !ws.pages.path_is_free(p));
        let bytes = file(page, &stem_of(&path), body);
        fsx::write_atomic(&path, &bytes).map_err(|e| format!("Could not write the page: {e}"))?;
        return Ok(vec![path]);
    }
    if pages.is_empty() {
        return Ok(Vec::new());
    }
    clean_up(&base);
    let staging = base.join(format!(".import-{}.tmp", Id::new("i")));
    let places = plan(pages);
    let files: Vec<(PathBuf, Vec<u8>)> = pages
        .iter_mut()
        .zip(&places)
        .zip(&texts)
        .map(|((page, place), body)| (staging.join(place), file(page, &stem_of(place), body)))
        .collect();
    let result = (|| {
        write_all(&files)?;
        let folders: HashSet<String> = ws.pages.folders(shelf).iter().map(|f| f.to_lowercase()).collect();
        let is_taken = |path: &Path| {
            path.exists() || relative(&base, path).is_none_or(|name| folders.contains(&name.to_lowercase()))
        };
        let name = file_name(from);
        let folder = fsx::free_path(&base, &folder_name(&name), "", is_taken);
        fs::rename(&staging, &folder)?;
        fsx::sync_dir(&base);
        Ok(places.iter().map(|place| folder.join(place)).collect())
    })();
    result.map_err(|error: std::io::Error| {
        let _ = fs::remove_dir_all(&staging);
        format!("Could not write the pages: {error}")
    })
}

/// Writes many files. Most of the time goes to waiting for the disk, which
/// takes several at once.
fn write_all(files: &[(PathBuf, Vec<u8>)]) -> io::Result<()> {
    let write = |part: &[(PathBuf, Vec<u8>)]| part.iter().try_for_each(|(path, bytes)| fsx::write_atomic(path, bytes));
    std::thread::scope(|scope| {
        let parts = files.chunks(files.len().div_ceil(WRITERS).max(1));
        let running: Vec<_> = parts.map(|part| scope.spawn(move || write(part))).collect();
        let failed = |_| Err(io::Error::other("a writer stopped"));
        running.into_iter().try_for_each(|thread| thread.join().unwrap_or_else(failed))
    })
}

/// A folder name that is shown as a folder of pages.
fn folder_name(name: &str) -> String {
    let name = fsx::file_stem(name);
    name.strip_suffix(".assets").map_or(name.clone(), String::from)
}

/// The path below the new folder for each page, in small letters all different.
fn plan(pages: &[Incoming]) -> Vec<PathBuf> {
    let mut taken = HashSet::new();
    let mut out = Vec::with_capacity(pages.len());
    for page in pages {
        let mut dir = PathBuf::new();
        let mut parts: Vec<&str> = page.place.split('/').collect();
        parts.pop();
        dir.extend(parts.into_iter().map(folder_name));
        let lower = |p: &Path| p.to_string_lossy().to_lowercase();
        let path = fsx::free_path(&dir, &fsx::file_stem(&page.stem), "md", |p| taken.contains(&lower(p)));
        taken.insert(lower(&path));
        out.push(path);
    }
    out
}

/// Removes what an import that was cut off left behind.
fn clean_up(base: &Path) {
    for entry in fs::read_dir(base).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if name.to_str().is_some_and(|n| n.starts_with(".import-") && fsx::is_leftover(n)) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn prepare_front(ws: &Workspace, shelf: Shelf, page: &mut Incoming, stem: &str, ids: &mut HashSet<Id>) {
    let front = &mut page.front;
    let old = front.get("id");
    let id = old.as_deref().and_then(Id::parse).filter(|id| ws.pages.get(id).is_none() && !ids.contains(id));
    if let Some(old) = old.filter(|o| Id::parse(o).is_none()) {
        front.set("original-id", Some(&old));
    }
    let id = id.unwrap_or_else(|| Id::new(if shelf == Shelf::Notes { "n" } else { "d" }));
    front.set("id", Some(id.as_str()));
    ids.insert(id);
    front.set("title", (stem != page.title).then_some(page.title.as_str()));
    let tags = tags(front);
    front.set("tag", None);
    front.set_list("tags", &tags);
    if let Some(name) = front.get("project") {
        let known = ws.projects.items().iter().find(|p| p.id.as_str() == name || markdown::same_title(&p.name, &name));
        front.set("project", known.map(|p| p.id.as_str()));
        if known.is_none() {
            front.set("original-project", Some(&name));
        }
    }
    front.set("created", Some(&page.created.to_string()));
    front.set("updated", Some(&page.updated.to_string()));
}

/// Tags from `tags` and `tag`, also when they are written with `#` or with
/// spaces between them.
fn tags(front: &FrontMatter) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in front.list("tags").into_iter().chain(front.list("tag")) {
        let parts: Vec<&str> = item.split_whitespace().map(|p| p.trim_start_matches('#')).collect();
        let found = if parts.iter().all(|p| crate::tasks::is_tag(p)) { parts } else { vec![item.trim()] };
        for tag in found {
            if !tag.is_empty() && !out.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                out.push(tag.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsx::scratch;
    use crate::projects::{Project, Tint};
    use crate::store::Writer;

    pub(super) const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

    pub(super) fn workspace(name: &str) -> Workspace {
        Workspace::open(&scratch(name), Writer::inline()).unwrap()
    }

    pub(super) fn files(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let dir = scratch(name).join("My notes");
        for (path, bytes) in files {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        dir.canonicalize().unwrap()
    }

    fn body(ws: &mut Workspace, title: &str) -> String {
        let id = ws.pages.find_title(title).unwrap_or_else(|| panic!("no page {title}")).id.clone();
        ws.pages.body(&id).unwrap().to_string()
    }

    fn everything_in(dir: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
        let mut out = Vec::new();
        let mut open = vec![dir.to_path_buf()];
        while let Some(dir) = open.pop() {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                if entry.path().is_dir() {
                    open.push(entry.path());
                } else {
                    let changed = entry.metadata().unwrap().modified().unwrap();
                    out.push((entry.path(), fs::read(entry.path()).unwrap(), changed));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn a_folder_keeps_its_folders_links_and_pictures() {
        let mut ws = workspace("import-folder");
        let from = files(
            "import-folder-from",
            &[
                (
                    "Index.md",
                    b"See [[Plan]], [[work/Plan|the plan]] and [this](work/Plan.md#next-steps).\n![a](img/a%20b.png)",
                ),
                (
                    "work/Plan.md",
                    b"# Plan\n\n## Next steps\n![[a b.png|300]] ![x](../img/a%20b.png \"t\") #deep/work\n[[Nowhere]]",
                ),
                ("work/deep/Third.txt", b"plain ![q][pic]\n\n[pic]: <../../img/a b.png> \"T\"\n"),
                ("img/a b.png", PNG),
            ],
        );
        let before = everything_in(&from);
        let report = markdown(&mut ws, &from, Shelf::Documents).unwrap();
        assert_eq!((report.added.len(), report.attachments, report.skipped.len()), (3, 1, 0), "{report:?}");
        assert_eq!(everything_in(&from), before);
        assert_eq!(ws.pages.folders(Shelf::Documents), ["My notes", "My notes/work", "My notes/work/deep"]);
        assert_eq!(
            body(&mut ws, "Index"),
            "See [[Plan]], [[Plan|the plan]] and [[Plan#Next steps|this]].\n![a](attachments/a-b.png)"
        );
        assert_eq!(
            body(&mut ws, "Plan"),
            "# Plan\n\n## Next steps\n![a b.png](attachments/a-b.png) ![x](attachments/a-b.png \"t\") #deep/work\n[[Nowhere]]"
        );
        assert_eq!(body(&mut ws, "Third"), "plain ![q][pic]\n\n[pic]: attachments/a-b.png \"T\"\n");
        assert_eq!(fs::read(ws.attachments().join("a-b.png")).unwrap(), PNG);
        let plan = ws.pages.find_title("Plan").unwrap();
        assert_eq!(plan.all_tags, ["deep/work"]);
        assert_eq!(ws.pages.backlinks(&plan.id).len(), 1);
        assert!(fs::read_dir(ws.root().join("documents")).unwrap().count() == 1);
    }

    #[test]
    fn front_matter_ids_and_times_are_taken_over() {
        let mut ws = workspace("import-front");
        let project = ws.put("Add", Project::new("House", Tint::Blue));
        let old = ws.pages.create(Shelf::Notes, "", "Old", "");
        let used = format!("---\nid: {old}\nproject: garden\n---\nb");
        let from = files(
            "import-front-from",
            &[
                (
                    "a.md",
                    b"\xef\xbb\xbf---\r\nid: n_mine\r\ntitle: \"A: title\"\r\naliases:\r\n  - x\r\ntags: [\"#one\", two]\r\ntag: three four\r\nproject: house\r\ncreated: 2021-03-04 10:00\r\nupdated: 2022-01-01T00:00:00Z\r\nrating: 5\r\n---\r\nText\r\n",
                ),
                ("b.md", used.as_bytes()),
                ("c.md", b"---\nid: My old id\ndate: 2020-02-02\n---\nc"),
                ("d.md", b"---\nnot: closed\nd"),
            ],
        );
        let now: Timestamp = "2026-05-01T12:00:00Z".parse().unwrap();
        let written = fs::metadata(from.join("b.md")).unwrap().modified().unwrap();
        let zone = TimeZone::get("Europe/Paris").unwrap();
        let report = markdown_at(&mut ws, &from, Shelf::Notes, crate::time::now(), &zone).unwrap();
        assert_eq!((report.added.len(), report.skipped.len()), (4, 0), "{report:?}");
        let a = ws.pages.find_title("A: title").unwrap();
        assert_eq!((a.id.as_str(), a.project.as_ref()), ("n_mine", Some(&project)));
        assert_eq!(a.tags, ["one", "two", "three", "four"]);
        assert_eq!(
            (a.created.to_string(), a.updated.to_string()),
            ("2021-03-04T09:00:00Z".into(), "2022-01-01T00:00:00Z".into())
        );
        let text = fs::read_to_string(a.path()).unwrap();
        assert!(
            text.contains("aliases:\n  - x\n") && text.contains("rating: 5\n") && text.ends_with("---\n\nText\n"),
            "{text}"
        );
        let b = ws.pages.find_title("b").unwrap();
        assert!(b.id != old && b.id.as_str().starts_with("n_") && b.project.is_none());
        assert_eq!(b.updated.as_second(), Timestamp::try_from(written).unwrap().as_second());
        assert!(fs::read_to_string(b.path()).unwrap().contains("original-project: garden"));
        let c = ws.pages.find_title("c").unwrap();
        assert_eq!(c.created.to_string(), "2020-02-01T23:00:00Z");
        assert!(fs::read_to_string(c.path()).unwrap().contains("original-id: My old id"));
        assert_eq!(body(&mut ws, "d"), "---\nnot: closed\nd");

        let front = |text: &str| frontmatter::split(text).0;
        let later = front("---\ncreated: 2030-01-01\n---\n");
        assert!(times(&later, &from.join("b.md"), now, &zone).0 <= now);
        let nothing = front("---\ncreated: soon\n---\n");
        assert_eq!(times(&nothing, Path::new("/nowhere"), now, &zone), (now, now));
    }

    #[cfg(unix)]
    #[test]
    fn nothing_outside_the_chosen_folder_is_read() {
        let mut ws = workspace("import-escape");
        let from = files(
            "import-escape-from",
            &[
                ("a.md", b"![](../secret.png) ![](sub/../../secret.png) ![](file:///etc/passwd) ![](link.png) ![](dir/secret.png) ![](/etc/passwd) [w](https://example.com/x.png) [m](mailto:a@b.c) ![](.keys/id) ![](.assets/ok.png)"),
                (".keys/id", b"private"),
                (".assets/ok.png", PNG),
            ],
        );
        let outside = from.parent().unwrap();
        fs::write(outside.join("secret.png"), b"secret").unwrap();
        fs::write(outside.join("secret.md"), b"secret").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.png"), from.join("link.png")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.md"), from.join("b.md")).unwrap();
        std::os::unix::fs::symlink(outside, from.join("dir")).unwrap();
        let report = markdown(&mut ws, &from, Shelf::Notes).unwrap();
        assert_eq!((report.added.len(), report.attachments), (1, 1), "{report:?}");
        assert_eq!(ws.pages.len(), 1);
        for part in [
            "../secret.png: it is outside",
            "link.png: it is a link",
            "link.png: it is outside",
            "b.md: it is a link",
            "dir: it is a link",
            "file:///etc/passwd: it is outside",
            ".keys/id: it is a hidden file",
            "/etc/passwd: there is no such file",
        ] {
            assert!(report.skipped.iter().any(|s| s.contains(part)), "{part} {:?}", report.skipped);
        }
        assert!(body(&mut ws, "a").starts_with("![](../secret.png) "));
        assert!(body(&mut ws, "a").ends_with("![](attachments/ok.png)"));
        assert_eq!(fs::read_dir(ws.attachments()).unwrap().count(), 1);
    }

    #[test]
    fn files_that_are_not_text_are_listed_with_a_reason() {
        let mut ws = workspace("import-binary");
        let from = files(
            "import-binary-from",
            &[
                ("ok.md", b"fine"),
                ("latin.md", b"caf\xe9"),
                ("zero.md", b"a\0b"),
                ("report.docx", b"x"),
                (".hidden.md", b"x"),
                ("x.assets/readme.md", b"x"),
            ],
        );
        let large = fs::File::create(from.join("large.md")).unwrap();
        large.set_len(MAX_PAGE_BYTES + 1).unwrap();
        let report = markdown(&mut ws, &from, Shelf::Notes).unwrap();
        assert_eq!(report.added.len(), 1);
        assert_eq!(
            report.skipped,
            [
                "large.md: it is larger than 32 MB",
                "latin.md: it is not UTF-8 text",
                "zero.md: it is not a text file",
                "report.docx: it is not a Markdown or text file, and no page uses it",
                "x.assets/readme.md: it is not a Markdown or text file, and no page uses it",
            ]
        );
        assert_eq!(
            markdown(&mut ws, &from.join("latin.md"), Shelf::Notes).unwrap_err(),
            "latin.md: it is not UTF-8 text"
        );
        assert!(markdown(&mut ws, &from.join("report.docx"), Shelf::Notes).is_err());
        assert!(markdown(&mut ws, &from.join("nothing.md"), Shelf::Notes).is_err());
        let own = ws.root().join("notes");
        assert!(markdown(&mut ws, &own, Shelf::Notes).is_err());
    }

    #[test]
    fn one_file_brings_the_files_next_to_it() {
        let mut ws = workspace("import-one");
        ws.pages.create(Shelf::Notes, "", "Trip", "older");
        let from = files(
            "import-one-from",
            &[
                (
                    "Trip.md",
                    b"![](Trip.assets/a.png) [doc](b.pdf#page=2) [o](Other.md) <img alt='x' src=\"Trip.assets/a.png\">",
                ),
                ("Other.md", b"not chosen"),
                ("Trip.assets/a.png", PNG),
                ("b.pdf", b"%PDF"),
            ],
        );
        let report = markdown(&mut ws, &from.join("Trip.md"), Shelf::Notes).unwrap();
        assert_eq!((report.added.len(), report.attachments, report.skipped.len()), (1, 2, 0), "{report:?}");
        assert_eq!(ws.pages.len(), 2);
        assert_eq!(
            body(&mut ws, "Trip 2"),
            "![](attachments/a.png) [doc](attachments/b.pdf#page=2) [[Other|o]] <img alt='x' src=\"attachments/a.png\">"
        );
        assert_eq!(body(&mut ws, "Trip"), "older");
    }

    #[test]
    fn links_lead_to_the_same_page_when_titles_repeat() {
        let mut ws = workspace("import-titles");
        let mine = ws.pages.create(Shelf::Documents, "", "Index", "mine");
        let from = files(
            "import-titles-from",
            &[
                ("Index.md", b"[[a/README]] and [[Index]] and `[[Index]]`"),
                ("a/README.md", b"a"),
                ("b/README.md", b"b, see [other](../a/README.md) and [[README]]"),
                ("c/README.md", b"c"),
                ("d/README.md", b"d"),
            ],
        );
        markdown(&mut ws, &from, Shelf::Documents).unwrap();
        assert_eq!(ws.pages.find_title("Index").unwrap().id, mine);
        assert_eq!(body(&mut ws, "Index 2"), "[[README]] and [[Index 2|Index]] and `[[Index]]`");
        assert_eq!(body(&mut ws, "README"), "a");
        assert_eq!(body(&mut ws, "README 2"), "b, see [[README|other]] and [[README 2|README]]");
        let mut titles: Vec<_> = ws.pages.iter().map(|p| p.title.clone()).collect();
        titles.sort();
        assert_eq!(titles, ["Index", "Index 2", "README", "README 2", "README 3", "README 3"]);

        markdown(&mut ws, &from, Shelf::Documents).unwrap();
        assert_eq!(body(&mut ws, "Index 2"), "[[README]] and [[Index 2|Index]] and `[[Index]]`");
        assert!(ws.pages.folders(Shelf::Documents).contains(&"My notes 2/a".to_string()));
        let ids: HashSet<Id> = ws.pages.iter().map(|p| p.id.clone()).collect();
        assert_eq!(ids.len(), 11);
    }

    #[test]
    fn a_file_in_another_folder_or_with_other_letters_is_found_by_its_name() {
        let mut ws = workspace("import-names");
        let from = files(
            "import-names-from",
            &[
                ("a/T.md", b"![1](One%201.PNG) ![2](../IMG/two.png) [p](plan.md) [q](x/none.md) ![3](three.png)"),
                ("a/b/Plan.md", b""),
                ("img/one 1.png", PNG),
                ("img/Two.png", b"two"),
            ],
        );
        let report = markdown(&mut ws, &from, Shelf::Notes).unwrap();
        assert_eq!(
            body(&mut ws, "T"),
            "![1](attachments/one-1.png) ![2](attachments/Two.png) [[Plan|p]] [q](x/none.md) ![3](three.png)"
        );
        assert_eq!(report.skipped, ["three.png: there is no such file, used in a/T.md"]);
    }

    #[test]
    fn links_in_a_table_keep_the_table_whole() {
        let mut ws = workspace("import-table");
        let table = "| a | b |\n|---|---|\n| [x](Plan.md) | [[Plan\\|y]] |\n| ![[a.png\\|300]] | ![z](a.png) |\n";
        let from = files("import-table-from", &[("T.md", table.as_bytes()), ("Plan.md", b""), ("a.png", PNG)]);
        markdown(&mut ws, &from, Shelf::Notes).unwrap();
        assert_eq!(
            body(&mut ws, "T"),
            "| a | b |\n|---|---|\n| [[Plan\\|x]] | [[Plan\\|y]] |\n| ![a.png](attachments/a.png) | ![z](attachments/a.png) |\n"
        );
        let plan = ws.pages.find_title("Plan").unwrap();
        assert_eq!(ws.pages.backlinks(&plan.id).len(), 1);
    }

    #[test]
    fn any_mix_of_links_can_be_imported() {
        let mut ws = workspace("import-any");
        let pieces = [
            "[",
            "]",
            "(",
            ")",
            "![",
            "[[",
            "]]",
            "|",
            "\\|",
            "a.png",
            "b.md",
            "P",
            "é",
            "\n",
            "\n\n",
            " ",
            "[r]: ",
            "[r]",
            "#x",
            "../",
            "| a |\n|---|\n| ",
            "`",
            "*",
            "%20",
            "](b.md)",
            "](a.png)",
            "[[P]]",
            "![[a.png]]",
        ];
        let mut seed = 5usize;
        let mut pick = |n: usize| {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345) % 2147483648;
            (seed >> 8) % n
        };
        let texts: Vec<(String, String)> = (0..600)
            .map(|i| (format!("t{i}.md"), (0..pick(20)).map(|_| pieces[pick(pieces.len())]).collect()))
            .collect();
        let mut all: Vec<(&str, &[u8])> = texts.iter().map(|(n, t)| (n.as_str(), t.as_bytes())).collect();
        all.extend([("a.png", PNG), ("b.md", b"# x"), ("sub/P.md", b"")]);
        let from = files("import-any-from", &all);
        let report = markdown(&mut ws, &from, Shelf::Notes).unwrap();
        assert_eq!((report.added.len(), report.attachments), (602, 1));
    }

    #[test]
    fn pages_are_there_after_opening_again() {
        let dir = scratch("import-reopen");
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        let (title, folder) = if cfg!(windows) { ("a+ b.md","x+y/c.md") } else { ("a: b.md","x:y/c.md") };
        let from = files("import-reopen-from", &[(title, b"[[c]]"), (folder, b"# c"), ("x y/C.md", b"")]);
        let report = markdown(&mut ws, &from, Shelf::Notes).unwrap();
        assert_eq!(report.added.len(), 3);
        let mut before: Vec<_> =
            ws.pages.iter().map(|p| (p.id.clone(), p.title.clone(), p.created, p.updated)).collect();
        drop(ws);
        let ws = Workspace::open(&dir, Writer::inline()).unwrap();
        let mut after: Vec<_> =
            ws.pages.iter().map(|p| (p.id.clone(), p.title.clone(), p.created, p.updated)).collect();
        before.sort();
        after.sort();
        assert_eq!(before, after);
        assert!(ws.notices.is_empty());
    }

    #[test]
    fn dates_that_cannot_be_used_are_kept_as_text() {
        let mut ws = workspace("import-dates");
        let from = files(
            "import-dates-from",
            &[
                ("a.md", b"---\ncreated: March 4, 2021\nupdated: 9999-01-01T00:00:00Z\n---\n"),
                ("b.md", b"---\ncreated: 2021-03-04T10:00:00Z\nupdated: 2022-01-01\n---\n"),
            ],
        );
        markdown(&mut ws, &from, Shelf::Notes).unwrap();
        let text = |title: &str| fs::read_to_string(ws.pages.find_title(title).unwrap().path()).unwrap();
        let (a, b) = (text("a"), text("b"));
        assert!(a.contains("original-created: \"March 4, 2021\"\n"), "{a}");
        assert!(a.contains("original-updated: 9999-01-01T00:00:00Z\n"), "{a}");
        assert!(b.contains("\ncreated: 2021-03-04T10:00:00Z\n") && !b.contains("original"), "{b}");
    }

    #[test]
    fn text_files_that_are_not_pages_come_as_attachments() {
        let mut ws = workspace("import-text-files");
        let text = b"[log](a.assets/log.txt) [data](data.txt) [m](a.assets/read%20me.md) [b](b.md)";
        let from = files(
            "import-text-files-from",
            &[
                ("a.md", text),
                ("a.assets/log.txt", b"log"),
                ("a.assets/read me.md", b"# x"),
                ("data.txt", b"caf\xe9"),
                ("b.md", b""),
            ],
        );
        let kept = "[log](attachments/log.txt) [data](attachments/data.txt) [m](attachments/read-me.md)";
        let report = markdown(&mut ws, &from, Shelf::Notes).unwrap();
        assert_eq!((report.added.len(), report.attachments), (2, 3), "{report:?}");
        assert_eq!(report.skipped, ["data.txt: it is not UTF-8 text"]);
        assert_eq!(body(&mut ws, "a"), format!("{kept} [[b]]"));
        let report = markdown(&mut ws, &from.join("a.md"), Shelf::Notes).unwrap();
        assert_eq!((report.attachments, report.skipped.len()), (0, 0), "{report:?}");
        assert_eq!(body(&mut ws, "a 2"), format!("{kept} [[b]]"));
    }

    #[test]
    fn names_from_a_mac_are_found() {
        let mut ws = workspace("import-mac");
        let text = "![](Café.png) [[Übung]] [u](%C3%9Cbung.md) ![](Cafe.png)";
        let from =
            files("import-mac-from", &[("a.md", text.as_bytes()), ("Cafe\u{301}.png", PNG), ("U\u{308}bung.md", b"")]);
        let report = markdown(&mut ws, &from, Shelf::Notes).unwrap();
        assert_eq!(report.skipped, ["Cafe.png: there is no such file, used in a.md"]);
        let title = "U\u{308}bung";
        assert_eq!(
            body(&mut ws, "a"),
            format!("![](attachments/Cafe.png) [[{title}|Übung]] [[{title}|u]] ![](Cafe.png)")
        );
        assert!(is_same_name("cafe\u{301}", "café") && !is_same_name("café", "cafe") && !is_same_name("é", "è"));
    }

    #[test]
    fn the_text_of_a_link_stays_as_it_is() {
        let mut ws = workspace("import-link-text");
        let text = "[a|b](P.md) [`x|y`](P.md) [<b>c</b>](P.md)\n\n<p>\n<img\n src=\"i.png\">\n</p>\n\n| [d\\|e](P.md) |\n|---|\n";
        let from = files("import-link-text-from", &[("a.md", text.as_bytes()), ("P.md", b""), ("i.png", PNG)]);
        assert_eq!(markdown(&mut ws, &from, Shelf::Notes).unwrap().attachments, 1);
        let new = "[[P|a|b]] [[P|`x|y`]] [[P|<b>c</b>]]\n\n<p>\n<img\n src=\"attachments/i.png\">\n</p>\n\n| [[P\\|d/e]] |\n|---|\n";
        assert_eq!(body(&mut ws, "a"), new);
        assert_eq!(markdown::wiki_links(new)[0].alias.as_deref(), Some("a|b"));
    }

    #[test]
    fn many_pages_with_one_title_get_their_numbers_in_order() {
        let ws = workspace("import-numbers");
        let root = Path::new("/none");
        let page = |i: usize| {
            Incoming::new(root.join(format!("{i}/README.md")), root, "", Timestamp::UNIX_EPOCH, &TimeZone::UTC)
        };
        let mut pages: Vec<Incoming> = (0..5000).map(page).collect();
        give_titles(&ws, &mut pages, &(0..4999).collect());
        let titles = [0, 1, 4998, 4999].map(|at| pages[at].title.as_str());
        assert_eq!(titles, ["README", "README 2", "README 4999", "README 5000"]);
    }
}
