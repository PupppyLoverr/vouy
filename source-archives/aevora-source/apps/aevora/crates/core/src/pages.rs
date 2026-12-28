use crate::frontmatter::{self, FrontMatter};
use crate::fsx::{self, Stamp};
use crate::history::{Author, Edit, History, Version};
use crate::projects::{Tint, split_icon};
use crate::store::{Job, Notice, Outcome, Seen, Writer};
use crate::trash::{Payload, Trash};
use crate::{Id, RefKind, markdown};
use jiff::Timestamp;
use jiff::civil::Date;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shelf {
    Notes,
    Documents,
}

impl Shelf {
    pub const ALL: [Shelf; 2] = [Shelf::Notes, Shelf::Documents];

    pub fn folder(self) -> &'static str {
        match self {
            Shelf::Notes => "notes",
            Shelf::Documents => "documents",
        }
    }

    pub fn kind(self) -> RefKind {
        match self {
            Shelf::Notes => RefKind::Note,
            Shelf::Documents => RefKind::Document,
        }
    }

    pub fn of(kind: RefKind) -> Option<Self> {
        match kind {
            RefKind::Note => Some(Shelf::Notes),
            RefKind::Document => Some(Shelf::Documents),
            _ => None,
        }
    }
}

/// A Markdown file: a quick note or a longer document.
#[derive(Clone, Debug)]
pub struct Page {
    pub id: Id,
    pub shelf: Shelf,
    /// The folder below the shelf, with `/` between parts. Empty at the top.
    pub folder: String,
    pub title: String,
    pub tags: Vec<String>,
    pub project: Option<Id>,
    pub pinned: bool,
    /// The name of a drawn icon and its tint, as in "tag teal".
    pub icon: Option<String>,
    /// The day this page is the journal of.
    pub journal: Option<Date>,
    pub created: Timestamp,
    pub updated: Timestamp,
    /// Goes up with every change, from here or from outside.
    pub rev: u64,
    pub excerpt: String,
    pub words: usize,
    /// Tags from the front matter and hashtags in the text.
    pub all_tags: Vec<String>,
    links: Vec<String>,
    front: FrontMatter,
    crlf: bool,
    path: PathBuf,
    stamp: Option<Stamp>,
    seen: Option<Seen>,
    body: Option<Arc<str>>,
    dirty: bool,
    /// Its text is on the way to the disk.
    saving: bool,
}

impl Page {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The name of its icon, which may be one that this version cannot draw.
    pub fn icon(&self) -> Option<(&str, Option<Tint>)> {
        self.icon.as_deref().map(split_icon)
    }

    fn describe(&mut self, body: &str) {
        self.excerpt = markdown::excerpt(skip_title(body, &self.title), 160);
        self.words = markdown::word_count(body);
        self.links = markdown::wiki_links(body).into_iter().map(|l| l.target.to_lowercase()).collect();
        self.links.sort();
        self.links.dedup();
        self.all_tags = self.tags.clone();
        for tag in markdown::hashtags(body) {
            if !self.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                self.all_tags.push(tag);
            }
        }
    }

    /// The page as it is written to its file.
    pub(crate) fn to_text(&self, body: &str) -> String {
        let mut front = self.front.clone();
        front.set("id", Some(self.id.as_str()));
        let stem = self.path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        front.set("title", (stem != self.title).then_some(self.title.as_str()));
        front.set_list("tags", &self.tags);
        front.set("project", self.project.as_ref().map(Id::as_str));
        front.set("pinned", self.pinned.then_some("true"));
        front.set("icon", self.icon.as_deref());
        if journal_of(&front) != self.journal {
            front.set("journal", self.journal.map(|day| day.to_string()).as_deref());
        }
        front.set("created", Some(&self.created.to_string()));
        front.set("updated", Some(&self.updated.to_string()));
        let text = front.join(body);
        if self.crlf { text.replace('\n', "\r\n") } else { text }
    }
}

/// A day that cannot be read is no day, and its line stays.
fn journal_of(front: &FrontMatter) -> Option<Date> {
    front.get("journal")?.parse().ok()
}

fn skip_title<'a>(body: &'a str, title: &str) -> &'a str {
    let trimmed = body.trim_start();
    let first = trimmed.lines().next().unwrap_or("");
    match markdown::heading_level(first) {
        Some(level) if markdown::same_title(&first[level as usize..], title) => &trimmed[first.len()..],
        _ => body,
    }
}

/// What a change on disk did to the pages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rescan {
    pub added: Vec<Id>,
    pub changed: Vec<Id>,
    pub removed: Vec<Id>,
    /// Tasks, projects or events were read again.
    pub lists: bool,
    pub canvases: bool,
}

/// One file found by a scan, read off the main thread.
#[derive(Clone, Debug)]
pub struct Found {
    shelf: Shelf,
    pub(crate) path: PathBuf,
    seen: Seen,
}

/// The folder of the notes that belong to a day.
pub const JOURNAL: &str = "Journal";

const BODY_BUDGET: usize = 24 * 1024 * 1024;
const MAX_PAGE_BYTES: u64 = 32 * 1024 * 1024;

pub struct Pages {
    root: PathBuf,
    pages: HashMap<Id, Page>,
    by_path: HashMap<PathBuf, Id>,
    cached: usize,
    generation: u64,
    pub history: History,
}

impl Pages {
    pub fn load(root: &Path, writer: &Writer, notices: &mut Vec<Notice>) -> Self {
        let mut this = Self {
            root: root.into(),
            pages: HashMap::new(),
            by_path: HashMap::new(),
            cached: 0,
            generation: 0,
            history: History::load(&root.join(crate::workspace::hidden_dir()).join("history"), writer),
        };
        let mut unreadable = 0;
        let mut files = scan(root);
        // A copy has the same id inside and mostly a longer name, such as
        // "Plan (1).md". The id belongs to the first one.
        files.sort_by_cached_key(|f| (f.path.as_os_str().len(), f.path.clone()));
        for found in files {
            if this.read_file(&found, writer).is_none() {
                unreadable += 1;
            }
        }
        if unreadable > 0 {
            notices.push(Notice::warning(format!(
                "{unreadable} file(s) are not UTF-8 text or are too large, so they are not shown. They are left as they are."
            )));
        }
        this
    }

    /// Goes up when any page is added, removed or changed.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn get(&self, id: &Id) -> Option<&Page> {
        self.pages.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Page> {
        self.pages.values()
    }

    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// Pages of a shelf, pinned ones first, then the newest.
    pub fn shelf(&self, shelf: Shelf) -> Vec<&Page> {
        let mut out: Vec<&Page> = self.pages.values().filter(|p| p.shelf == shelf).collect();
        out.sort_by(|a, b| (b.pinned, b.updated).cmp(&(a.pinned, a.updated)).then_with(|| a.id.cmp(&b.id)));
        out
    }

    /// Folders of a shelf, including empty ones, in name order.
    pub fn folders(&self, shelf: Shelf) -> Vec<String> {
        let base = self.root.join(shelf.folder());
        let mut out = Vec::new();
        walk(&base, &mut |path, is_dir| {
            if is_dir && let Some(name) = relative(&base, path) {
                out.push(name);
            }
        });
        out.sort_by_key(|f| f.to_lowercase());
        out
    }

    pub fn body(&mut self, id: &Id) -> Option<Arc<str>> {
        let page = self.pages.get_mut(id)?;
        if let Some(body) = &page.body {
            return Some(body.clone());
        }
        let bytes = fs::read(&page.path).ok()?;
        let text = String::from_utf8(bytes).ok()?.replace("\r\n", "\n");
        let body: Arc<str> = frontmatter::split(strip_bom(&text)).1.into();
        self.cached += body.len();
        page.body = Some(body.clone());
        self.shrink(Some(id));
        Some(body)
    }

    fn shrink(&mut self, keep: Option<&Id>) {
        if self.cached <= BODY_BUDGET {
            return;
        }
        let mut old: Vec<(Timestamp, Id)> = self
            .pages
            .values()
            .filter(|p| p.body.is_some() && !p.dirty && !p.saving && Some(&p.id) != keep)
            .map(|p| (p.updated, p.id.clone()))
            .collect();
        old.sort();
        for (_, id) in old {
            if self.cached <= BODY_BUDGET / 2 {
                break;
            }
            if let Some(body) = self.pages.get_mut(&id).and_then(|p| p.body.take()) {
                self.cached -= body.len();
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn drop_bodies(&mut self) {
        self.pages.values_mut().for_each(|page| page.body = None);
        self.cached = 0;
    }

    pub fn create(&mut self, shelf: Shelf, folder: &str, title: &str, body: &str) -> Id {
        let now = crate::time::now();
        let title = clean_title(title);
        let dir = self.dir(shelf, folder);
        let path = fsx::free_path(&dir, &fsx::file_stem(&title), "md", |p| self.is_taken(p, None));
        let folder = relative(&self.root.join(shelf.folder()), &dir).unwrap_or_default();
        let mut page = Page {
            id: Id::new(if shelf == Shelf::Notes { "n" } else { "d" }),
            shelf,
            folder,
            title,
            tags: Vec::new(),
            project: None,
            pinned: false,
            icon: None,
            journal: None,
            created: now,
            updated: now,
            rev: 1,
            excerpt: String::new(),
            words: 0,
            all_tags: Vec::new(),
            links: Vec::new(),
            front: FrontMatter::default(),
            crlf: false,
            path: path.clone(),
            stamp: None,
            seen: None,
            body: Some(body.into()),
            dirty: true,
            saving: false,
        };
        page.describe(body);
        self.cached += body.len();
        let id = page.id.clone();
        self.by_path.insert(path, id.clone());
        self.pages.insert(id.clone(), page);
        self.generation += 1;
        id
    }

    fn dir(&self, shelf: Shelf, folder: &str) -> PathBuf {
        let base = self.root.join(shelf.folder());
        fsx::join_inside(&base, folder).unwrap_or(base)
    }

    fn is_taken(&self, path: &Path, except: Option<&Id>) -> bool {
        let lower = path.to_string_lossy().to_lowercase();
        let known =
            self.by_path.iter().any(|(p, id)| Some(id) != except && p.to_string_lossy().to_lowercase() == lower);
        let own = except.and_then(|id| self.pages.get(id)).is_some_and(|p| p.path == path);
        known || (!own && path.exists())
    }

    /// Changes a page and marks it for saving. Text is set with `set_body`.
    pub fn edit(&mut self, id: &Id, change: impl FnOnce(&mut Page)) -> bool {
        let Some(body) = self.body(id) else { return false };
        let Some(page) = self.pages.get_mut(id) else { return false };
        change(page);
        page.updated = crate::time::now();
        page.rev += 1;
        page.dirty = true;
        page.describe(&body);
        self.generation += 1;
        true
    }

    /// Changes the text of a page. It goes into the history under the name of
    /// `by`.
    pub fn set_body(&mut self, id: &Id, body: &str, by: Author) -> bool {
        let before = self.body(id);
        let Some(since) = self.pages.get(id).map(|p| p.updated) else { return false };
        let Some(after) = self.replace_body(id, body) else { return false };
        let title = &self.pages[id].title;
        self.history.record(Edit { id, title, before, since, after, by }, crate::time::now());
        true
    }

    fn replace_body(&mut self, id: &Id, body: &str) -> Option<Arc<str>> {
        let page = self.pages.get_mut(id)?;
        if page.body.as_deref() == Some(body) {
            return None;
        }
        let text: Arc<str> = body.into();
        self.cached -= page.body.as_ref().map_or(0, |b| b.len());
        self.cached += text.len();
        page.body = Some(text.clone());
        page.updated = crate::time::now();
        page.rev += 1;
        page.dirty = true;
        page.describe(body);
        self.generation += 1;
        Some(text)
    }

    /// Says who wrote the text of a page that was just made.
    pub fn made_by(&mut self, id: &Id, by: Author) {
        let Some(page) = self.pages.get(id) else { return };
        if let Some(after) = page.body.clone().filter(|body| !body.is_empty()) {
            let before = Some("".into());
            let edit = Edit { id, title: &page.title, before, since: page.created, after, by };
            self.history.record(edit, crate::time::now());
        }
    }

    // Versions and the journal

    /// Every version of the text of a page, the newest first.
    pub fn versions(&self, id: &Id, writer: &Writer) -> Vec<Version> {
        self.history.versions(id, writer)
    }

    /// Closes the open version of a page. Call it when the page is left.
    pub fn close_version(&mut self, id: &Id, writer: &Writer) {
        self.history.close(id);
        self.history.send(writer);
    }

    /// The journal of a day: the older one when two pages have the same day.
    pub fn journal(&self, day: Date) -> Option<&Page> {
        let of_day = self.pages.values().filter(|p| p.journal == Some(day));
        of_day.min_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)))
    }

    pub fn journal_days(&self) -> BTreeSet<Date> {
        self.pages.values().filter_map(|p| p.journal).collect()
    }

    /// Makes the journal of a day, or returns the one there is. Call it when
    /// something is written, not when a day is looked at.
    pub fn create_journal(&mut self, day: Date, body: &str) -> Id {
        if let Some(page) = self.journal(day) {
            return page.id.clone();
        }
        let id = self.create(Shelf::Notes, JOURNAL, &day.to_string(), body);
        self.edit(&id, |page| page.journal = Some(day));
        id
    }

    /// Renames the page, its file, and every `[[link]]` that pointed to it.
    /// Returns the pages whose links were rewritten.
    pub fn rename(&mut self, id: &Id, title: &str, writer: &Writer) -> Vec<Id> {
        let title = clean_title(title);
        let Some(page) = self.pages.get(id) else { return Vec::new() };
        let old = page.title.clone();
        if old == title {
            return Vec::new();
        }
        let shared = self.pages.values().any(|p| p.id != *id && markdown::same_title(&p.title, &old));
        let dir = page.path.parent().unwrap_or(&self.root).to_path_buf();
        let to = fsx::free_path(&dir, &fsx::file_stem(&title), "md", |p| self.is_taken(p, Some(id)));
        self.move_file(id, to, writer);
        self.edit(id, |p| p.title = title.clone());
        if shared {
            return Vec::new();
        }
        let key = old.to_lowercase();
        let linking: Vec<Id> = self.pages.values().filter(|p| p.links.contains(&key)).map(|p| p.id.clone()).collect();
        linking
            .into_iter()
            .filter(|from| {
                let Some(body) = self.body(from) else { return false };
                let text = markdown::retarget_links(&body, &old, &title);
                let Some(text) = text.and_then(|text| self.replace_body(from, &text)) else { return false };
                self.history.follow(from, &text);
                true
            })
            .collect()
    }

    pub fn move_to(&mut self, id: &Id, shelf: Shelf, folder: &str, writer: &Writer) {
        let Some(page) = self.pages.get(id) else { return };
        let dir = self.dir(shelf, folder);
        if page.path.parent() == Some(&dir) {
            return;
        }
        let to = fsx::free_path(&dir, &fsx::file_stem(&page.title), "md", |p| self.is_taken(p, Some(id)));
        self.move_file(id, to, writer);
        let folder = relative(&self.root.join(shelf.folder()), &dir).unwrap_or_default();
        self.edit(id, |p| {
            p.shelf = shelf;
            p.folder = folder;
        });
    }

    fn move_file(&mut self, id: &Id, to: PathBuf, writer: &Writer) {
        let Some(page) = self.pages.get_mut(id) else { return };
        let from = std::mem::replace(&mut page.path, to.clone());
        self.by_path.remove(&from);
        self.by_path.insert(to.clone(), id.clone());
        if page.stamp.is_some() && from != to {
            writer.send(Job::Rename { from, to });
        }
    }

    pub fn create_folder(&mut self, shelf: Shelf, folder: &str) -> std::io::Result<String> {
        let base = self.root.join(shelf.folder());
        let clean: Vec<String> = folder.split('/').filter(|p| !p.trim().is_empty()).map(fsx::file_stem).collect();
        let path = clean.iter().fold(base, |p, part| p.join(part));
        fsx::create_private_dir(&path)?;
        self.generation += 1;
        Ok(clean.join("/"))
    }

    /// Removes a folder only when nothing is left in it.
    pub fn remove_empty_folder(&mut self, shelf: Shelf, folder: &str) -> std::io::Result<()> {
        let path = self.dir(shelf, folder);
        if path != self.root.join(shelf.folder()) {
            fs::remove_dir(path)?;
        }
        self.generation += 1;
        Ok(())
    }

    pub fn trash(&mut self, id: &Id, trash: &mut Trash, writer: &Writer) -> Option<Id> {
        self.save_one(id, writer);
        self.close_version(id, writer);
        let page = self.pages.remove(id)?;
        self.cached -= page.body.as_ref().map_or(0, |b| b.len());
        self.by_path.remove(&page.path);
        self.generation += 1;
        let relative = relative(&self.root, &page.path)?;
        Some(trash.put(page.shelf.kind(), page.id, &page.title, Payload::File { path: page.path, relative }))
    }

    /// Reads a file that was put back in place.
    pub fn adopt(&mut self, path: &Path, writer: &Writer) -> Option<Id> {
        let shelf = Shelf::ALL.into_iter().find(|s| path.starts_with(self.root.join(s.folder())))?;
        let found = Found { shelf, path: path.into(), seen: Seen::of(path)? };
        self.read_file(&found, writer)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path_is_free(&self, path: &Path) -> bool {
        !self.is_taken(path, None)
    }

    // Links

    pub fn find_title(&self, title: &str) -> Option<&Page> {
        let mut best: Option<&Page> = None;
        for page in self.pages.values() {
            let stem = page.path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if (markdown::same_title(&page.title, title) || markdown::same_title(stem, title))
                && best.is_none_or(|b| (page.shelf as u8, page.created, &page.id) < (b.shelf as u8, b.created, &b.id))
            {
                best = Some(page);
            }
        }
        best
    }

    pub fn backlinks(&self, id: &Id) -> Vec<&Page> {
        let Some(page) = self.pages.get(id) else { return Vec::new() };
        let title = page.title.to_lowercase();
        let mut out: Vec<&Page> =
            self.pages.values().filter(|p| p.id != *id && p.links.binary_search(&title).is_ok()).collect();
        out.sort_by_key(|p| std::cmp::Reverse(p.updated));
        out
    }

    /// Pages this one links to, and the titles that have no page yet.
    pub fn outgoing(&self, id: &Id) -> (Vec<&Page>, Vec<String>) {
        let (mut found, mut missing) = (Vec::new(), Vec::new());
        for title in self.pages.get(id).map(|p| p.links.as_slice()).unwrap_or_default() {
            match self.find_title(title) {
                Some(page) if page.id != *id => found.push(page),
                Some(_) => {}
                None => missing.push(title.clone()),
            }
        }
        (found, missing)
    }

    /// Tags with how many pages use them, the most used first.
    pub fn tags(&self, shelf: Option<Shelf>) -> Vec<(String, usize)> {
        let mut counts: HashMap<String, (String, usize)> = HashMap::new();
        for page in self.pages.values().filter(|p| shelf.is_none_or(|s| s == p.shelf)) {
            for tag in &page.all_tags {
                counts.entry(tag.to_lowercase()).or_insert_with(|| (tag.clone(), 0)).1 += 1;
            }
        }
        let mut out: Vec<_> = counts.into_values().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        out
    }

    // Saving and outside changes

    pub fn has_unsaved(&self) -> bool {
        self.pages.values().any(|p| p.dirty)
    }

    pub fn save(&mut self, writer: &Writer) {
        let dirty: Vec<Id> = self.pages.values().filter(|p| p.dirty).map(|p| p.id.clone()).collect();
        for id in dirty {
            self.save_one(&id, writer);
        }
        self.history.send(writer);
    }

    fn save_one(&mut self, id: &Id, writer: &Writer) {
        let Some(page) = self.pages.get_mut(id).filter(|p| p.dirty) else { return };
        let Some(body) = page.body.clone() else { return };
        let bytes = page.to_text(&body).into_bytes();
        page.stamp = Some(Stamp::of(&bytes));
        (page.dirty, page.saving) = (false, true);
        writer.send(Job::Write { path: page.path.clone(), bytes, guard: true, backup: None });
    }

    pub fn note_outcome(&mut self, outcome: &Outcome, writer: &Writer) -> Option<Id> {
        match outcome {
            Outcome::Saved { path, stamp, seen } => {
                let id = self.by_path.get(path)?.clone();
                let page = self.pages.get_mut(&id)?;
                if page.stamp == Some(*stamp) {
                    (page.seen, page.saving) = (*seen, false);
                }
                None
            }
            Outcome::Conflict { kept, .. } => self.adopt(kept, writer),
            Outcome::NotMoved { from, .. } => self.adopt(from, writer),
            Outcome::Failed { path, .. } => {
                let page = self.pages.get_mut(self.by_path.get(path)?)?;
                (page.dirty, page.saving) = (page.body.is_some(), false);
                None
            }
        }
    }

    /// Takes in what changed on disk. Pages with unsaved text are left alone;
    /// saving them keeps both versions.
    pub fn absorb(&mut self, found: &[Found], writer: &Writer) -> Rescan {
        let mut out = Rescan::default();
        let present: HashSet<&Path> = found.iter().map(|f| f.path.as_path()).collect();
        let gone: Vec<Page> = self
            .pages
            .values()
            .filter(|p| !p.dirty && p.stamp.is_some() && !present.contains(p.path.as_path()))
            .filter(|p| !writer.is_pending(&p.path) && !p.path.exists())
            .cloned()
            .collect();
        // They go first, so that a file with another name now keeps its id.
        for page in &gone {
            if let Some(page) = self.pages.remove(&page.id) {
                self.cached -= page.body.as_ref().map_or(0, |b| b.len());
                self.by_path.remove(&page.path);
                writer.send(Job::Forget { path: page.path });
            }
        }
        for file in found {
            if writer.is_pending(&file.path) {
                continue;
            }
            let Some(id) = self.by_path.get(&file.path).cloned() else {
                out.added.extend(self.read_file(file, writer));
                continue;
            };
            let Some(page) = self.pages.get_mut(&id) else { continue };
            if page.dirty || page.seen == Some(file.seen) {
                continue;
            }
            let Ok(bytes) = fs::read(&file.path) else { continue };
            if page.stamp == Some(Stamp::of(&bytes)) {
                page.seen = Some(file.seen);
                continue;
            }
            let old = page.clone();
            if self.read_file(file, writer).is_some() {
                self.changed_outside(&old);
                out.changed.push(id);
            }
        }
        for old in gone {
            if self.changed_outside(&old) {
                out.added.retain(|added| *added != old.id);
                out.changed.push(old.id);
            } else {
                out.removed.push(old.id);
            }
        }
        self.history.send(writer);
        if out != Rescan::default() {
            self.generation += 1;
        }
        out
    }

    /// Compares a page that was read again with what it was. Returns false when
    /// it is not there any more.
    fn changed_outside(&mut self, old: &Page) -> bool {
        let Some(page) = self.pages.get_mut(&old.id) else { return false };
        page.rev = old.rev + 1;
        let title = page.title.clone();
        let Some(after) = page.body.clone() else { return true };
        // Without the text in memory, the last version may still be that text.
        let is_old = |text: &Arc<str>| Some(Stamp::of(old.to_text(text).as_bytes())) == old.stamp;
        let before = old.body.clone().or_else(|| self.history.last_text(&old.id).filter(is_old));
        if before.as_ref() != Some(&after) {
            let edit = Edit { id: &old.id, title: &title, before, since: old.updated, after, by: Author::Outside };
            self.history.record(edit, crate::time::now());
        }
        true
    }

    fn read_file(&mut self, found: &Found, writer: &Writer) -> Option<Id> {
        if found.seen.len > MAX_PAGE_BYTES {
            return None;
        }
        let bytes = fs::read(&found.path).ok()?;
        let stamp = Stamp::of(&bytes);
        let raw = String::from_utf8(bytes).ok()?;
        let crlf = raw.contains("\r\n");
        let text = if crlf { raw.replace("\r\n", "\n") } else { raw };
        let (front, body) = frontmatter::split(strip_bom(&text));
        let base = self.root.join(found.shelf.folder());
        let relative_path = relative(&self.root, &found.path)?;
        let folder = found.path.parent().and_then(|p| relative(&base, p)).unwrap_or_default();
        let stem = found.path.file_stem()?.to_str()?.to_string();
        let existing = self.by_path.get(&found.path).cloned();
        let id = front
            .get("id")
            .and_then(|id| Id::parse(&id))
            .filter(|id| self.pages.get(id).is_none_or(|p| p.path == found.path))
            .or(existing)
            .or_else(|| Id::parse(&format!("f_{:016x}", fsx::fnv1a(relative_path.as_bytes()))))?;
        let modified = found.seen.modified.and_then(|m| Timestamp::try_from(m).ok()).unwrap_or_else(crate::time::now);
        let time = |key: &str| front.get(key).and_then(|v| v.parse::<Timestamp>().ok());
        let updated = time("updated").filter(|t| *t <= crate::time::now()).unwrap_or(modified);
        let mut page = Page {
            id: id.clone(),
            shelf: found.shelf,
            folder,
            title: front.get("title").unwrap_or(stem),
            tags: front.list("tags"),
            project: front.get("project").and_then(|p| Id::parse(&p)),
            pinned: front.get("pinned").as_deref() == Some("true"),
            icon: front.get("icon"),
            journal: journal_of(&front),
            created: time("created").unwrap_or(updated),
            updated,
            rev: 1,
            excerpt: String::new(),
            words: 0,
            all_tags: Vec::new(),
            links: Vec::new(),
            crlf,
            path: found.path.clone(),
            stamp: Some(stamp),
            seen: Some(found.seen),
            body: None,
            dirty: false,
            saving: false,
            front,
        };
        page.describe(body);
        page.body = Some(body.into());
        self.cached += body.len();
        writer.send(Job::Know { path: found.path.clone(), stamp });
        if let Some(old) = self.by_path.insert(found.path.clone(), id.clone())
            && old != id
            && let Some(page) = self.pages.remove(&old)
        {
            self.cached -= page.body.as_ref().map_or(0, |b| b.len());
        }
        if let Some(old) = self.pages.insert(id.clone(), page) {
            self.cached -= old.body.as_ref().map_or(0, |b| b.len());
        }
        self.generation += 1;
        self.shrink(Some(&id));
        Some(id)
    }
}

fn clean_title(title: &str) -> String {
    let title: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    let title = title.trim();
    if title.is_empty() { "Untitled".into() } else { title.into() }
}

fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

pub fn relative(base: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(base).ok()?;
    let parts: Option<Vec<&str>> = rest.components().map(|c| c.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

fn walk(dir: &Path, visit: &mut dyn FnMut(&Path, bool)) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with('.') || name.ends_with(".assets") {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            visit(&path, true);
            walk(&path, visit);
        } else if kind.is_file() {
            visit(&path, false);
        }
    }
}

/// Lists every page file. It only reads folder entries, so it can run often
/// on another thread.
pub fn scan(root: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    for shelf in Shelf::ALL {
        walk(&root.join(shelf.folder()), &mut |path, is_dir| {
            let is_page = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| ["md", "markdown", "txt"].iter().any(|known| e.eq_ignore_ascii_case(known)));
            if !is_dir
                && is_page
                && let Some(seen) = Seen::of(path)
            {
                out.push(Found { shelf, path: path.into(), seen });
            }
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsx::scratch;

    struct Fixture {
        dir: PathBuf,
        writer: Writer,
        pages: Pages,
    }

    fn fixture(name: &str, files: &[(&str, &str)]) -> Fixture {
        let dir = scratch(name);
        for (path, text) in files {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let writer = Writer::inline();
        let pages = Pages::load(&dir, &writer, &mut Vec::new());
        Fixture { dir, writer, pages }
    }

    impl Fixture {
        fn save(&mut self) {
            self.pages.save(&self.writer);
            for outcome in self.writer.outcomes() {
                self.pages.note_outcome(&outcome, &self.writer);
            }
        }
        fn reopen(&mut self) {
            self.save();
            self.pages = Pages::load(&self.dir, &self.writer, &mut Vec::new());
        }
        fn id(&self, title: &str) -> Id {
            self.pages.find_title(title).unwrap_or_else(|| panic!("no page {title}")).id.clone()
        }
        fn rescan(&mut self) -> Rescan {
            self.pages.absorb(&scan(&self.dir), &self.writer)
        }
    }

    #[test]
    fn creates_edits_saves_and_reopens() {
        let mut f = fixture("pages", &[]);
        let id = f.pages.create(Shelf::Notes, "", "Shopping: list", "# Shopping: list\n\n- [ ] milk #home");
        f.pages.edit(&id, |p| p.tags = vec!["errands".into()]);
        f.reopen();
        let body = f.pages.body(&id).unwrap();
        let page = f.pages.get(&id).unwrap();
        assert_eq!(page.title, "Shopping: list");
        assert_eq!(page.all_tags, ["errands", "home"]);
        assert_eq!(page.excerpt, "milk #home");
        assert!(body.starts_with("# Shopping"));
        assert!(f.dir.join("notes/Shopping list.md").is_file());
    }

    #[test]
    fn plain_files_are_not_touched_until_edited() {
        let text = "Just text, no header\r\nline two\r\n";
        let mut f = fixture("plain", &[("notes/Plain.md", text)]);
        let id = f.id("Plain");
        f.reopen();
        assert_eq!(fs::read_to_string(f.dir.join("notes/Plain.md")).unwrap(), text);
        assert_eq!(f.id("Plain"), id);
        let body = f.pages.body(&id).unwrap();
        f.pages.set_body(&id, &body.replace("two", "2"), Author::You);
        f.reopen();
        assert_eq!(f.id("Plain"), id);
        let saved = fs::read_to_string(f.dir.join("notes/Plain.md")).unwrap();
        assert!(saved.ends_with("Just text, no header\r\nline 2\r\n") && saved.starts_with("---\r\nid:"));
    }

    #[test]
    fn rename_moves_the_file_and_updates_links() {
        let mut f = fixture("rename", &[("notes/A.md", "x"), ("documents/B.md", "see [[a|here]] and [[C]]")]);
        let (a, b) = (f.id("A"), f.id("B"));
        assert_eq!(f.pages.backlinks(&a).len(), 1);
        assert_eq!(f.pages.rename(&a, "Alpha", &f.writer), std::slice::from_ref(&b));
        f.reopen();
        assert!(!f.dir.join("notes/A.md").exists() && f.dir.join("notes/Alpha.md").exists());
        assert_eq!(&*f.pages.body(&b).unwrap(), "see [[Alpha|here]] and [[C]]");
        assert_eq!(f.pages.backlinks(&a)[0].id, b);
        let (found, missing) = f.pages.outgoing(&b);
        assert_eq!((found[0].id.clone(), missing), (a, vec!["c".to_string()]));
    }

    #[test]
    fn same_titles_get_their_own_files() {
        let mut f = fixture("same", &[]);
        let one = f.pages.create(Shelf::Notes, "", "Idea", "1");
        let two = f.pages.create(Shelf::Notes, "", "idea", "2");
        f.reopen();
        assert_eq!(&*f.pages.body(&one).unwrap(), "1");
        assert_eq!(&*f.pages.body(&two).unwrap(), "2");
        assert_eq!(f.pages.get(&two).unwrap().title, "idea");
    }

    #[test]
    fn delete_goes_to_the_trash_and_comes_back() {
        let mut f = fixture("trash", &[("documents/Work/Plan.md", "plan")]);
        let mut trash = Trash::load(&f.dir.join(".trash"), &mut Vec::new());
        let id = f.id("Plan");
        let entry = f.pages.trash(&id, &mut trash, &f.writer).unwrap();
        trash.send(&f.writer);
        assert!(f.pages.is_empty() && !f.dir.join("documents/Work/Plan.md").exists());
        let mut trash = Trash::load(&f.dir.join(".trash"), &mut Vec::new());
        let info = trash.entries()[0].clone();
        let to = crate::trash::restore_path(&f.dir, &info, |p| !f.pages.path_is_free(p)).unwrap();
        fs::rename(trash.payload_path(&entry), &to).unwrap();
        trash.take(&entry).unwrap();
        trash.thin(&f.writer);
        assert_eq!(f.pages.adopt(&to, &f.writer), Some(id));
        assert_eq!(fs::read_dir(f.dir.join(".trash")).unwrap().count(), 0);
    }

    #[test]
    fn changes_from_outside_are_taken_in() {
        let mut f = fixture("outside", &[("notes/A.md", "one"), ("notes/B.md", "b")]);
        let (a, b) = (f.id("A"), f.id("B"));
        assert_eq!(f.rescan(), Rescan::default());
        fs::write(f.dir.join("notes/A.md"), "changed text").unwrap();
        fs::remove_file(f.dir.join("notes/B.md")).unwrap();
        fs::write(f.dir.join("notes/C.md"), "c").unwrap();
        let found = f.rescan();
        assert_eq!((found.changed, found.removed, found.added), (vec![a.clone()], vec![b], vec![f.id("C")]));
        assert_eq!(&*f.pages.body(&a).unwrap(), "changed text");
        assert_eq!(f.pages.get(&a).unwrap().rev, 2);
    }

    #[test]
    fn unsaved_text_and_an_outside_change_are_both_kept() {
        let mut f = fixture("both", &[("notes/A.md", "one")]);
        let a = f.id("A");
        f.pages.set_body(&a, "mine", Author::You);
        fs::write(f.dir.join("notes/A.md"), "theirs").unwrap();
        assert_eq!(f.rescan(), Rescan::default());
        f.save();
        assert_eq!(&*f.pages.body(&a).unwrap(), "mine");
        let kept = f.id("A (changed elsewhere)");
        assert_eq!(&*f.pages.body(&kept).unwrap(), "theirs");
    }

    #[test]
    fn a_copied_file_gets_its_own_id() {
        let text = "---\nid: n_1\n---\n\nhello";
        let mut f = fixture("copied", &[("notes/A.md", text), ("notes/A copy.md", text)]);
        assert_eq!(f.pages.len(), 2);
        let ids: HashSet<_> = f.pages.iter().map(|p| p.id.clone()).collect();
        assert!(ids.contains("n_1"));
        assert_eq!(f.rescan(), Rescan::default());
    }

    #[test]
    fn binary_files_are_reported_and_left_alone() {
        let dir = scratch("binary");
        fs::create_dir_all(dir.join("notes")).unwrap();
        fs::write(dir.join("notes/bad.md"), [0xff, 0xfe, 0x00]).unwrap();
        let mut notices = Vec::new();
        let pages = Pages::load(&dir, &Writer::inline(), &mut notices);
        assert!(pages.is_empty());
        assert_eq!(notices.len(), 1);
        assert_eq!(fs::read(dir.join("notes/bad.md")).unwrap(), [0xff, 0xfe, 0x00]);
    }

    #[test]
    fn a_move_changes_shelf_and_folder() {
        let mut f = fixture("move", &[("notes/A.md", "x")]);
        let a = f.id("A");
        let folder = f.pages.create_folder(Shelf::Documents, "Work/2027").unwrap();
        f.pages.move_to(&a, Shelf::Documents, &folder, &f.writer);
        f.reopen();
        let page = f.pages.get(&a).unwrap();
        assert_eq!((page.shelf, page.folder.as_str()), (Shelf::Documents, "Work/2027"));
        assert_eq!(f.pages.folders(Shelf::Documents), ["Work", "Work/2027"]);
        assert!(f.pages.remove_empty_folder(Shelf::Documents, "Work").is_err());
    }

    #[test]
    fn a_file_renamed_outside_is_still_the_same_page() {
        let mut f = fixture("outside-name", &[("notes/A.md", "one")]);
        let a = f.id("A");
        f.pages.edit(&a, |p| p.pinned = true);
        f.save();
        fs::rename(f.dir.join("notes/A.md"), f.dir.join("notes/B.md")).unwrap();
        assert_eq!(f.rescan(), Rescan { changed: vec![a.clone()], ..Rescan::default() });
        assert_eq!(f.pages.get(&a).unwrap().title, "B");
    }

    #[test]
    fn a_copy_does_not_take_the_id_of_the_original() {
        for copy in ["A (changed elsewhere)", "A (1)", "A (conflicted copy 2026-01-02)", "A copy"] {
            let mut f = fixture("copies", &[("notes/A.md", "one")]);
            let a = f.id("A");
            f.pages.edit(&a, |p| p.pinned = true);
            f.save();
            fs::copy(f.dir.join("notes/A.md"), f.dir.join(format!("notes/{copy}.md"))).unwrap();
            f.reopen();
            assert_eq!((f.id("A"), f.pages.iter().count()), (a.clone(), 2));
        }
    }

    #[test]
    fn an_icon_and_a_day_are_kept_as_they_were_written() {
        let text = "---\nid: p_old\nicon: rocket  mauve\njournal: someday soon\n---\n\none";
        let mut f = fixture("icons", &[("notes/A.md", text), ("notes/B.md", "two")]);
        let (a, b) = (f.id("A"), f.id("B"));
        let page = f.pages.get(&a).unwrap();
        assert_eq!((page.journal, page.icon().map(|i| i.1)), (None, Some(None)));
        f.pages.edit(&a, |p| p.pinned = true);
        f.pages.edit(&b, |p| p.icon = Some("tag teal".into()));
        f.reopen();
        let read = |name: &str| fs::read_to_string(f.dir.join(name)).unwrap();
        assert!(read("notes/A.md").contains("icon: rocket  mauve\njournal: someday soon\n"));
        assert!(read("notes/B.md").contains("icon: tag teal\n") && !read("notes/B.md").contains("journal"));
        assert_eq!(f.pages.get(&b).unwrap().icon(), Some(("tag", Some(Tint::Teal))));
        let day = jiff::civil::date(2026, 11, 18);
        f.pages.edit(&a, |p| (p.journal, p.icon) = (Some(day), None));
        f.reopen();
        let text = fs::read_to_string(f.dir.join("notes/A.md")).unwrap();
        assert!(text.contains("journal: 2026-11-18") && !text.contains("icon"), "{text}");
    }

    #[test]
    fn a_day_has_one_journal_and_keeps_every_file() {
        let mut f = fixture("journal", &[]);
        let day = jiff::civil::date(2026, 11, 18);
        assert!(f.pages.journal(day).is_none() && f.pages.is_empty());
        let id = f.pages.create_journal(day, "Rain");
        assert_eq!(f.pages.create_journal(day, "Sun"), id);
        f.reopen();
        assert!(f.dir.join("notes/Journal/2026-11-18.md").exists());
        assert_eq!(f.pages.get(&id).unwrap().title, "2026-11-18");
        let copy = "---\nid: p_other\njournal: 2026-11-18\ncreated: 2020-01-01T00:00:00Z\n---\n\nx";
        fs::write(f.dir.join("notes/Older.md"), copy).unwrap();
        f.rescan();
        assert_eq!(f.pages.journal(day).unwrap().title, "Older");
        assert_eq!((f.pages.iter().count(), f.pages.journal_days().len()), (2, 1));
    }
}
