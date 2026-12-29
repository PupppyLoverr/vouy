//! Earlier versions of pages, in one file of lines for each page. The newest
//! version stays open and changes with the text until it is closed.

mod diff;

pub use diff::{Change, Piece, diff};

use crate::fsx::Stamp;
use crate::store::{Job, Writer};
use crate::{Id, markdown};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const KEEP_DAYS: u32 = 90;
const KEEP_COUNT: usize = 200;
const KEEP_BYTES: usize = 4 * 1024 * 1024;
/// A version is closed this long after its first change.
const OPEN_SECONDS: i64 = 600;
const RETRY_AFTER: Duration = Duration::from_secs(8);

/// Who wrote a version.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Author {
    You,
    Agent(String),
    /// Another program.
    Outside,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub at: Timestamp,
    pub by: Author,
    /// How many words were added, or taken out when that is more.
    #[serde(default)]
    pub words: usize,
    #[serde(default)]
    pub title: String,
    pub text: Arc<str>,
    /// The text before this one is not known.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gap: bool,
}

/// How much of a history stays. The newest version always does, and `days` counts
/// from when a version was replaced: the text of an old page is not old yet when
/// its first change comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub days: u32,
    pub count: usize,
    pub bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { days: KEEP_DAYS, count: KEEP_COUNT, bytes: KEEP_BYTES }
    }
}

/// When a line was written and how long it is, with its end.
type Line = (Timestamp, usize);

/// What happens to the text of a page.
pub(crate) struct Edit<'a> {
    pub id: &'a Id,
    pub title: &'a str,
    /// The text as it was, when it is known, and since when.
    pub before: Option<Arc<str>>,
    pub since: Timestamp,
    pub after: Arc<str>,
    pub by: Author,
}

struct Open {
    version: Version,
    before: Option<Arc<str>>,
    first: Timestamp,
}

#[derive(Default)]
struct Track {
    lines: Vec<Line>,
    /// The text of the last line.
    last: Option<Stamp>,
    queued: Vec<Vec<u8>>,
    /// Lines that the writer has, until they are seen on the disk.
    sent: Vec<Vec<u8>>,
    open: Option<Open>,
    /// There is a file for a crash.
    has_open_file: bool,
    /// The file for a crash is older than this.
    changed: bool,
    /// The lines could not be written, and it is not tried again before this.
    again: Option<Instant>,
}

impl Track {
    fn add(&mut self, version: &Version) {
        let Ok(line) = serde_json::to_vec(version) else { return };
        self.lines.push((version.at, line.len() + 1));
        self.last = Some(Stamp::of(version.text.as_bytes()));
        self.queued.push(line);
    }

    fn close(&mut self) {
        let Some(open) = self.open.take() else { return };
        if open.before.as_ref() != Some(&open.version.text) {
            self.add(&open.counted());
        }
    }
}

impl Open {
    fn counted(&self) -> Version {
        let words = self.before.as_ref().map_or(0, |before| diff::changed_words(before, &self.version.text));
        Version { words, ..self.version.clone() }
    }
}

pub struct History {
    dir: PathBuf,
    pub limits: Limits,
    tracks: HashMap<Id, Track>,
}

impl History {
    /// Takes in the versions that were open when the app went away.
    pub(crate) fn load(dir: &Path, writer: &Writer) -> Self {
        // Only who knows the setting may take out what is old.
        let limits = Limits { days: u32::MAX, ..Limits::default() };
        let mut this = Self { dir: dir.into(), limits, tracks: HashMap::new() };
        for path in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let Some(id) = name.strip_suffix(OPEN_FILE).and_then(Id::parse) else { continue };
            let bytes = fs::read(&path).unwrap_or_default();
            let found: Vec<Version> = bytes.split(|b| *b == b'\n').filter_map(read_line).collect();
            if found.is_empty() {
                continue;
            }
            let there = this.read(&id);
            let track = this.track(&id);
            track.has_open_file = true;
            for version in found.iter().filter(|version| !there.contains(version)) {
                if track.last != Some(Stamp::of(version.text.as_bytes())) {
                    track.add(version);
                }
            }
        }
        this.send(writer);
        this
    }

    fn path(&self, id: &Id) -> PathBuf {
        self.dir.join(format!("{id}.jsonl"))
    }

    fn open_path(&self, id: &Id) -> PathBuf {
        self.dir.join(format!("{id}{OPEN_FILE}"))
    }

    fn track(&mut self, id: &Id) -> &mut Track {
        let path = self.path(id);
        self.tracks.entry(id.clone()).or_insert_with(|| {
            let bytes = fs::read(path).unwrap_or_default();
            let last = bytes.split(|b| *b == b'\n').rev().find_map(read_line);
            let last = last.map(|version| Stamp::of(version.text.as_bytes()));
            Track { lines: lines_of(&bytes), last, ..Track::default() }
        })
    }

    /// The closed versions on the disk, the oldest first.
    fn read(&self, id: &Id) -> Vec<Version> {
        let bytes = fs::read(self.path(id)).unwrap_or_default();
        bytes.split(|b| *b == b'\n').filter_map(read_line).collect()
    }

    /// The text of the newest closed version.
    pub(crate) fn last_text(&self, id: &Id) -> Option<Arc<str>> {
        let bytes = fs::read(self.path(id)).ok()?;
        bytes.split(|b| *b == b'\n').rev().find_map(read_line).map(|version| version.text)
    }

    /// Changes the open version, or begins one. It touches no file.
    pub(crate) fn record(&mut self, edit: Edit<'_>, now: Timestamp) {
        let Edit { id, title, before, since, after, by } = edit;
        let track = self.track(id);
        if track.open.as_ref().is_some_and(|open| open.version.by != by || is_over(open, now)) {
            track.close();
        }
        if let Some(open) = &mut track.open {
            (open.version.at, open.version.title, open.version.text) = (now, title.into(), after);
            track.changed = true;
            return;
        }
        // What was there first is a version too.
        if let Some(text) = before.as_ref().filter(|b| !b.is_empty())
            && track.last != Some(Stamp::of(text.as_bytes()))
        {
            let words = markdown::word_count(text);
            let (title, text) = (title.into(), text.clone());
            track.add(&Version { at: since.min(now), by: Author::You, words, title, text, gap: false });
        }
        let version = Version { at: now, by, words: 0, title: title.into(), text: after, gap: before.is_none() };
        track.open = Some(Open { version, before, first: now });
        track.changed = true;
    }

    /// Links in a page follow a new title. That is no version of its own.
    pub(crate) fn follow(&mut self, id: &Id, text: &Arc<str>) {
        let Some(track) = self.tracks.get_mut(id) else { return };
        if let Some(open) = &mut track.open {
            open.version.text = text.clone();
            track.changed = true;
        }
    }

    pub(crate) fn close(&mut self, id: &Id) {
        if let Some(track) = self.tracks.get_mut(id) {
            track.close();
        }
    }

    /// Closes the versions that are open for long. Until the page is saved the
    /// others stay in memory, so this touches no file for them.
    pub(crate) fn close_old(&mut self, now: Timestamp, writer: &Writer) {
        let is_old = |t: &&mut Track| t.open.as_ref().is_some_and(|open| is_over(open, now));
        let old: Vec<&mut Track> = self.tracks.values_mut().filter(is_old).collect();
        if !old.is_empty() {
            old.into_iter().for_each(Track::close);
            self.send(writer);
        }
    }

    /// Hands what is new to the writer.
    pub(crate) fn send(&mut self, writer: &Writer) {
        let now = crate::time::now();
        let ids: Vec<Id> = self.tracks.iter().filter(|(_, t)| t.is_waiting()).map(|(id, _)| id.clone()).collect();
        for id in ids {
            let (path, open_path, limits) = (self.path(&id), self.open_path(&id), self.limits);
            let track = self.track(&id);
            if !track.sent.is_empty() && !writer.is_pending(&path) {
                let mut sent = std::mem::take(&mut track.sent);
                if !ends_with(&path, &sent) {
                    sent.append(&mut track.queued);
                    (track.queued, track.changed) = (sent, true);
                    track.again = Some(Instant::now() + RETRY_AFTER);
                }
            }
            let may_try = track.again.is_none_or(|again| Instant::now() >= again);
            if may_try && track.sent.is_empty() && !track.queued.is_empty() {
                track.again = None;
                track.sent = std::mem::take(&mut track.queued);
                // The file for a crash goes only when the lines are written.
                let is_closed = track.open.is_none();
                track.changed &= !is_closed;
                let done = (is_closed && std::mem::take(&mut track.has_open_file)).then(|| open_path.clone());
                writer.send(Job::AppendLine { path: path.clone(), bytes: track.sent.join(&b'\n'), done });
                let first = first_kept(&track.lines, now, limits);
                if first > 0 {
                    track.lines.drain(..first);
                    let Limits { days, count, bytes } = limits;
                    writer.send(Job::TrimHistory { path, days, count, bytes });
                }
            }
            if std::mem::take(&mut track.changed) {
                let open = track.open.as_ref().and_then(|open| serde_json::to_vec(&open.counted()).ok());
                let lines: Vec<Vec<u8>> = track.sent.iter().chain(&track.queued).cloned().chain(open).collect();
                writer.write(&open_path, lines.join(&b'\n'));
                track.has_open_file = true;
            } else if track.is_written() && std::mem::take(&mut track.has_open_file) {
                writer.send(Job::Remove { path: open_path });
            }
        }
    }

    /// Writes everything before the workspace goes. What cannot be written
    /// stays in the file for a crash.
    pub(crate) fn finish(&mut self, writer: &Writer) {
        for track in self.tracks.values_mut() {
            track.close();
            track.again = None;
        }
        for _ in 0..3 {
            self.send(writer);
            writer.flush();
        }
    }

    /// Every version of a page, the newest first. The open one is among them.
    pub fn versions(&self, id: &Id, writer: &Writer) -> Vec<Version> {
        if writer.is_pending(&self.path(id)) {
            writer.flush();
        }
        let mut out = self.read(id);
        if let Some(track) = self.tracks.get(id) {
            let sent = track.sent.iter().filter(|_| !ends_with(&self.path(id), &track.sent));
            out.extend(sent.chain(&track.queued).filter_map(|line| read_line(line)));
            out.extend(track.open.as_ref().map(Open::counted));
        }
        out.reverse();
        out
    }

    /// Bytes on the disk.
    pub fn size(&self) -> u64 {
        let files = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        files.filter_map(|e| Some(e.metadata().ok()?.len())).sum()
    }

    /// Removes the versions of a page that is gone for good.
    pub(crate) fn forget(&mut self, id: &Id, writer: &Writer) {
        self.tracks.remove(id);
        for path in [self.path(id), self.open_path(id)] {
            if path.exists() || writer.is_pending(&path) {
                writer.send(Job::Remove { path });
            }
        }
    }

    /// Removes every version of every page.
    pub(crate) fn clear(&mut self, writer: &Writer) {
        self.tracks.clear();
        writer.send(Job::Remove { path: self.dir.clone() });
        writer.flush();
    }

    pub(crate) fn is_file(&self, path: &Path) -> bool {
        path.starts_with(&self.dir)
    }
}

const OPEN_FILE: &str = ".open.json";

impl Track {
    fn is_waiting(&self) -> bool {
        !self.queued.is_empty() || !self.sent.is_empty() || self.changed || (self.is_written() && self.has_open_file)
    }

    fn is_written(&self) -> bool {
        self.open.is_none() && self.queued.is_empty() && self.sent.is_empty()
    }
}

fn is_over(open: &Open, now: Timestamp) -> bool {
    now.as_second() - open.first.as_second() >= OPEN_SECONDS
}

/// Whether these lines are the last ones of a file.
fn ends_with(path: &Path, lines: &[Vec<u8>]) -> bool {
    let end = [&lines.join(&b'\n')[..], b"\n"].concat();
    fs::read(path).is_ok_and(|bytes| bytes.ends_with(&end))
}

fn read_line(line: &[u8]) -> Option<Version> {
    serde_json::from_slice(line).ok()
}

/// A line that cannot be read counts as old as the one before it.
fn lines_of(bytes: &[u8]) -> Vec<Line> {
    #[derive(Deserialize)]
    struct Time {
        at: Timestamp,
    }
    let mut last = Timestamp::UNIX_EPOCH;
    let mut out = Vec::new();
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        last = serde_json::from_slice::<Time>(line).map_or(last, |time| time.at);
        out.push((last, line.len()));
    }
    out
}

fn first_kept(lines: &[Line], now: Timestamp, limits: Limits) -> usize {
    let Some(newest) = lines.len().checked_sub(1) else { return 0 };
    let oldest = now.as_second() - i64::from(limits.days) * 86_400;
    // A text was the present one until the next line came.
    let mut first = lines.len().saturating_sub(limits.count.max(1));
    let mut bytes: usize = lines[first..].iter().map(|line| line.1).sum();
    while first < newest && (bytes > limits.bytes || lines[first + 1].0.as_second() < oldest) {
        bytes -= lines[first].1;
        first += 1;
    }
    first
}

/// The file without what is over the limits, or nothing when it is within them.
pub(crate) fn trimmed(bytes: &[u8], now: Timestamp, limits: Limits) -> Option<Vec<u8>> {
    let lines = lines_of(bytes);
    let first = first_kept(&lines, now, limits);
    let cut: usize = lines[..first].iter().map(|line| line.1).sum();
    (first > 0).then(|| bytes[cut..].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workspace;
    use crate::fsx::scratch;
    use crate::pages::Shelf;

    const START: Timestamp = Timestamp::constant(1_800_000_000, 0);

    fn at(seconds: i64) -> Timestamp {
        START + Duration::from_secs(seconds as u64)
    }

    fn agent() -> Author {
        Author::Agent("Vouy".into())
    }

    struct Fixture {
        dir: PathBuf,
        writer: Writer,
        history: History,
        id: Id,
        text: Option<Arc<str>>,
    }

    fn fixture(name: &str) -> Fixture {
        let dir = scratch(name).join("history");
        let writer = Writer::inline();
        let mut history = History::load(&dir, &writer);
        assert!(!dir.exists(), "looking makes no folder");
        history.limits.days = 100_000;
        Fixture { dir, writer, history, id: Id::new("p"), text: Some("start".into()) }
    }

    impl Fixture {
        fn write(&mut self, seconds: i64, by: Author, text: &str) {
            let (before, after) = (self.text.clone(), Arc::<str>::from(text));
            let edit = Edit { id: &self.id, title: "Page", before, since: START, after: after.clone(), by };
            self.history.record(edit, at(seconds));
            self.history.send(&self.writer);
            self.text = Some(after);
        }
        fn lines(&self) -> Vec<String> {
            let text = fs::read_to_string(self.history.path(&self.id)).unwrap_or_default();
            text.lines().map(String::from).collect()
        }
        fn close(&mut self) {
            self.history.close(&self.id);
            self.history.send(&self.writer);
        }
        fn texts(&self) -> Vec<String> {
            self.history.versions(&self.id, &self.writer).iter().map(|v| v.text.to_string()).collect()
        }
    }

    #[test]
    fn ten_saves_in_a_minute_make_one_line() {
        let mut f = fixture("history-one");
        for n in 0..10 {
            f.write(60 + n * 6, Author::You, &format!("start and {n}"));
        }
        assert_eq!(f.lines().len(), 1, "the text as it was");
        f.history.close_old(at(600), &f.writer);
        f.history.send(&f.writer);
        assert_eq!(f.lines().len(), 1);
        f.history.close_old(at(660), &f.writer);
        f.history.send(&f.writer);
        assert_eq!(f.lines().len(), 2);
        assert!(!f.history.open_path(&f.id).exists());
        let all = f.history.versions(&f.id, &f.writer);
        assert_eq!((&*all[0].text, all[0].words, all[0].at), ("start and 9", 2, at(114)));
        assert_eq!((&*all[1].text, all[1].by.clone(), all[1].at), ("start", Author::You, START));
        f.write(1000, Author::You, "more");
        assert_eq!(f.lines().len(), 2, "the text before is the last line already");
        assert_eq!(f.texts(), ["more", "start and 9", "start"]);
    }

    #[test]
    fn an_agent_between_two_edits_makes_three() {
        let mut f = fixture("history-three");
        f.write(1, Author::You, "start a");
        f.write(2, agent(), "start a b");
        f.write(3, Author::You, "start a b c");
        f.close();
        let all = f.history.versions(&f.id, &f.writer);
        let by: Vec<Author> = all.iter().map(|v| v.by.clone()).collect();
        assert_eq!(by, [Author::You, agent(), Author::You, Author::You]);
        assert!(f.lines()[2].contains(r#""by":{"agent":"Vouy"}"#) && f.lines()[0].contains(r#""by":"you""#));
        f.write(4, Author::You, "x");
        f.write(5, Author::You, "start a b c");
        f.close();
        assert_eq!(f.lines().len(), 4, "what is the same again is no version");
    }

    #[test]
    fn a_crash_keeps_the_open_version() {
        let mut f = fixture("history-crash");
        f.write(1, Author::You, "start a");
        assert_eq!(f.lines().len(), 1);
        f.history = History::load(&f.dir, &f.writer);
        assert_eq!((f.lines().len(), f.texts()), (2, vec!["start a".to_string(), "start".into()]));
        assert!(!f.history.open_path(&f.id).exists());
        // It went away after the line and before the file was removed.
        fs::write(f.history.open_path(&f.id), &f.lines()[1]).unwrap();
        f.history = History::load(&f.dir, &f.writer);
        assert_eq!(f.lines().len(), 2);
        assert!(!f.history.open_path(&f.id).exists());
    }

    #[test]
    fn half_a_line_is_passed_over() {
        let mut f = fixture("history-half");
        f.write(1, Author::You, "one");
        f.close();
        let path = f.history.path(&f.id);
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() - 9]).unwrap();
        f.history = History::load(&f.dir, &f.writer);
        f.write(2, Author::You, "two");
        f.close();
        assert_eq!(f.texts(), ["two", "one", "start"]);
        assert_eq!(f.lines().len(), 4);
    }

    #[test]
    fn the_oldest_go_first_and_the_newest_never() {
        let line = |seconds: i64, length: usize| (at(seconds), length);
        let day = 86_400;
        let now = at(100 * day);
        let limits = Limits { days: 90, count: 3, bytes: 100 };
        for (lines, first) in [
            (vec![], 0),
            (vec![line(0, 10)], 0),
            (vec![line(0, 10), line(1, 10)], 1),
            (vec![line(8 * day, 10), line(9 * day, 10), line(11 * day, 10)], 1),
            (vec![line(9 * day, 10), line(99 * day, 10)], 0),
            (vec![line(9 * day, 10), line(11 * day, 10)], 0),
            (vec![line(99 * day, 10); 5], 2),
            (vec![line(99 * day, 60); 3], 2),
            (vec![line(99 * day, 600)], 0),
        ] {
            assert_eq!(first_kept(&lines, now, limits), first, "{lines:?}");
        }
    }

    #[test]
    fn the_text_of_an_old_page_is_there_after_its_first_change() {
        let dir = scratch("history-old-page");
        fs::create_dir_all(dir.join("notes")).unwrap();
        let text = "---\nid: n_old\nupdated: 2020-01-01T00:00:00Z\n---\n\nAs it was";
        fs::write(dir.join("notes/Old.md"), text).unwrap();
        let mut ws = open(&dir);
        let id = Id::parse("n_old").unwrap();
        ws.pages.set_body(&id, "New", Author::You);
        ws.save_and_wait().unwrap();
        drop(ws);
        let ws = open(&dir);
        let versions = ws.pages.versions(&id, &ws.writer);
        assert_eq!(versions.iter().map(|v| &*v.text).collect::<Vec<_>>(), ["New", "As it was"]);
    }

    #[test]
    fn typing_writes_no_version_before_the_page_is_saved() {
        let dir = scratch("history-typing");
        let mut ws = open(&dir);
        let id = ws.pages.create(crate::pages::Shelf::Notes, "", "Page", "First");
        ws.save_and_wait().unwrap();
        ws.pages.set_body(&id, "First words", Author::You);
        ws.tick(std::time::Instant::now());
        let open_file = ws.pages.history.open_path(&id);
        assert!(!open_file.exists());
        ws.save_and_wait().unwrap();
        assert!(open_file.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_only_written_again_over_the_limits() {
        let mut f = fixture("history-limits");
        f.history.limits.count = 3;
        let inode = |f: &Fixture| std::os::unix::fs::MetadataExt::ino(&fs::metadata(f.history.path(&f.id)).unwrap());
        f.write(1, Author::You, "1");
        let first = inode(&f);
        f.write(2, agent(), "2");
        f.write(3, Author::You, "3");
        assert_eq!((f.lines().len(), inode(&f)), (3, first));
        f.close();
        assert_ne!(inode(&f), first);
        assert_eq!(f.texts(), ["3", "2", "1"]);
        f.history.limits.bytes = 1;
        f.write(4, Author::You, "4");
        f.close();
        assert_eq!(f.texts(), ["4"]);
        assert!(f.history.size() > 0);
    }

    fn open(dir: &Path) -> Workspace {
        let ws = Workspace::open(dir, Writer::inline()).unwrap();
        assert!(ws.notices.is_empty(), "{:?}", ws.notices);
        ws
    }

    fn rescan(ws: &mut Workspace) {
        ws.start_rescan(|| {});
        while ws.finish_rescan().is_none() {
            std::thread::yield_now();
        }
    }

    fn change_outside(ws: &mut Workspace, id: &Id, from: &str, to: &str) {
        ws.save_and_wait().unwrap();
        let path = ws.pages.get(id).unwrap().path().to_path_buf();
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replacen(from, to, 1)).unwrap();
        rescan(ws);
    }

    #[test]
    fn a_change_from_outside_says_whether_the_text_before_is_known() {
        let dir = scratch("history-outside");
        fs::create_dir_all(dir.join("notes")).unwrap();
        fs::write(dir.join("notes/A.md"), "one two").unwrap();
        let mut ws = open(&dir);
        let id = ws.pages.create(Shelf::Notes, "", "Known", "one two");
        change_outside(&mut ws, &id, "two", "three");
        let all = ws.pages.versions(&id, &ws.writer);
        assert_eq!((all.len(), &all[0].by, &*all[0].text, all[0].gap), (2, &Author::Outside, "one three", false));
        assert_eq!((&*all[1].text, all[0].words), ("one two", 1));
        drop(ws);

        // Now no text is in memory, and one of the pages has a history.
        let mut ws = open(&dir);
        ws.pages.drop_bodies();
        change_outside(&mut ws, &id, "three", "four");
        let all = ws.pages.versions(&id, &ws.writer);
        assert_eq!((all.len(), all[0].gap), (3, false));
        let other = ws.pages.find_title("A").unwrap().id.clone();
        ws.pages.drop_bodies();
        change_outside(&mut ws, &other, "two", "three");
        let all = ws.pages.versions(&other, &ws.writer);
        assert_eq!((all.len(), all[0].gap, &*all[0].text), (1, true, "one three"));
        change_outside(&mut ws, &id, "---\n", "---\npinned: true\n");
        assert_eq!(ws.pages.versions(&id, &ws.writer).len(), 3);
    }

    #[test]
    fn links_that_follow_a_title_make_no_lines() {
        let dir = scratch("history-links");
        let mut ws = open(&dir);
        let target = ws.pages.create(Shelf::Notes, "", "Old", "x");
        let from: Vec<Id> =
            (0..50).map(|n| ws.pages.create(Shelf::Notes, "", &format!("From {n}"), "see [[Old]]")).collect();
        ws.pages.set_body(&from[0], "now see [[Old]]", Author::You);
        ws.save_and_wait().unwrap();
        assert_eq!(ws.pages.rename(&target, "New", &ws.writer).len(), 50);
        ws.save_and_wait().unwrap();
        let count = |ws: &Workspace, id: &Id| ws.pages.versions(id, &ws.writer).len();
        assert!(from[1..].iter().all(|id| count(&ws, id) == 0));
        let all = ws.pages.versions(&from[0], &ws.writer);
        assert_eq!((all.len(), &*all[0].text), (2, "now see [[New]]"));
        drop(ws);
        let ws = open(&dir);
        assert_eq!(count(&ws, &from[0]), 2, "closing the workspace closes the version");
        assert_eq!(fs::read_dir(dir.join(".aevora/history")).unwrap().count(), 1);
    }

    #[test]
    fn a_history_goes_when_its_page_is_erased() {
        let dir = scratch("history-erase");
        let mut ws = open(&dir);
        let id = ws.pages.create(Shelf::Notes, "", "Page", "one");
        ws.pages.made_by(&id, agent());
        ws.pages.set_body(&id, "two", Author::You);
        ws.remove(&[crate::Ref::new(crate::RefKind::Note, id.clone())]);
        ws.save_and_wait().unwrap();
        let file = dir.join(format!(".aevora/history/{id}.jsonl"));
        assert_eq!(fs::read_to_string(&file).unwrap().lines().count(), 2);
        let entry = ws.trash.entries()[0].id.clone();
        ws.erase(&entry);
        assert!(!file.exists());

        let id = ws.pages.create(Shelf::Notes, "", "Page", "one");
        ws.pages.set_body(&id, "two", Author::You);
        ws.pages.close_version(&id, &ws.writer);
        assert_eq!(ws.pages.versions(&id, &ws.writer).len(), 2);
        ws.empty_history();
        assert_eq!((ws.pages.versions(&id, &ws.writer).len(), ws.pages.history.size()), (0, 0));
        ws.empty_history();
        ws.pages.set_body(&id, "three", Author::You);
        let texts: Vec<_> = ws.pages.versions(&id, &ws.writer).iter().map(|v| v.text.to_string()).collect();
        assert_eq!(texts, ["three", "two"]);
        assert!(ws.notices.is_empty(), "{:?}", ws.notices);
    }

    fn days_ago(days: i64) -> Timestamp {
        Timestamp::from_second(crate::time::now().as_second() - days * 86_400).unwrap()
    }

    fn texts(ws: &Workspace, id: &Id) -> Vec<String> {
        ws.pages.versions(id, &ws.writer).iter().map(|v| v.text.to_string()).collect()
    }

    #[test]
    fn the_text_of_an_old_page_stays_after_a_change() {
        let dir = scratch("history-old-page");
        fs::create_dir_all(dir.join("notes")).unwrap();
        let original = days_ago(200);
        let head = format!("---\nid: n_old\ncreated: {0}\nupdated: {0}\n---\nthe old text", original);
        fs::write(dir.join("notes/A.md"), head).unwrap();
        let mut ws = open(&dir);
        ws.pages.history.limits.days = KEEP_DAYS;
        let id = ws.pages.find_title("A").unwrap().id.clone();
        ws.pages.set_body(&id, "gone wrong", Author::You);
        ws.pages.close_version(&id, &ws.writer);
        assert_eq!(texts(&ws, &id), ["gone wrong", "the old text"]);
        assert_eq!(ws.pages.versions(&id, &ws.writer)[1].at.as_second(), original.as_second());
    }

    #[test]
    fn a_crash_takes_out_nothing_before_the_setting_is_known() {
        let dir = scratch("history-crash-days");
        let mut ws = open(&dir);
        let id = ws.pages.create(Shelf::Notes, "", "Page", "now");
        drop(ws);
        let history = dir.join(".aevora/history");
        fs::create_dir_all(&history).unwrap();
        let line = |days: i64| {
            let version = Version {
                at: days_ago(days),
                by: Author::You,
                words: 1,
                title: "Page".into(),
                text: format!("{days} days").into(),
                gap: false,
            };
            serde_json::to_string(&version).unwrap()
        };
        let lines: String = [300, 200, 100, 5].map(|days| line(days) + "\n").concat();
        fs::write(history.join(format!("{id}.jsonl")), lines).unwrap();
        fs::write(history.join(format!("{id}.open.json")), line(1)).unwrap();
        ws = open(&dir);
        ws.pages.history.limits.days = 365;
        ws.save_and_wait().unwrap();
        assert_eq!(texts(&ws, &id), ["1 days", "5 days", "100 days", "200 days", "300 days"]);
    }

    #[test]
    fn a_version_that_cannot_be_written_waits_for_the_next_start() {
        let dir = scratch("history-kept");
        let mut ws = Workspace::open(&dir, Writer::threaded(Arc::new(|| {}))).unwrap();
        let id = ws.pages.create(Shelf::Notes, "", "Page", "one");
        let file = ws.pages.history.path(&id);
        fs::create_dir_all(&file).unwrap();
        for (text, by) in [("two", Author::You), ("three", agent()), ("four", Author::You)] {
            ws.pages.set_body(&id, text, by);
            ws.save_and_wait().unwrap();
        }
        ws.pages.close_version(&id, &ws.writer);
        assert_eq!(texts(&ws, &id), ["four", "three", "two", "one"]);
        drop(ws);
        fs::remove_dir(&file).unwrap();
        let ws = open(&dir);
        assert_eq!(texts(&ws, &id), ["four", "three", "two", "one"]);
        assert!(!ws.pages.history.open_path(&id).exists());
        drop(ws);
        assert_eq!(texts(&open(&dir), &id), ["four", "three", "two", "one"]);
    }

    #[test]
    fn a_version_that_could_not_be_written_is_tried_again() {
        let mut f = fixture("history-again");
        f.write(1, Author::You, "two");
        f.close();
        f.history.send(&f.writer);
        let path = f.history.path(&f.id);
        let before = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        f.write(2, Author::You, "three");
        f.close();
        f.write(3, Author::You, "four");
        fs::remove_dir(&path).unwrap();
        fs::write(&path, before).unwrap();
        f.history.tracks.get_mut(&f.id).unwrap().again = Some(Instant::now());
        f.close();
        f.history.send(&f.writer);
        assert_eq!(f.texts(), ["four", "three", "two", "start"]);
        assert_eq!(f.lines().len(), 4);
        assert!(!f.history.open_path(&f.id).exists());
    }

    #[test]
    fn a_history_that_cannot_be_written_never_stops_saving() {
        let dir = scratch("history-fails");
        let mut ws = open(&dir);
        let id = ws.pages.create(Shelf::Notes, "", "Page", "one");
        ws.save_and_wait().unwrap();
        fs::write(dir.join(".aevora/history"), "in the way").unwrap();
        for text in ["two", "three", "four"] {
            ws.pages.set_body(&id, text, Author::You);
            ws.pages.close_version(&id, &ws.writer);
            ws.save_and_wait().unwrap();
        }
        assert!(fs::read_to_string(ws.pages.get(&id).unwrap().path()).unwrap().ends_with("four"));
        assert_eq!((ws.notices.len(), ws.save_problem()), (1, None));
    }

    #[test]
    fn damaged_history_stops_no_page() {
        let root = scratch("history-damaged").join("workspace");
        let mut ws = Workspace::open(&root, Writer::inline()).unwrap();
        let ids: Vec<Id> = ["A", "B", "C", "D"].map(|title| ws.pages.create(Shelf::Notes, "", title, "one")).into();
        let paths: Vec<PathBuf> = ids.iter().map(|id| ws.pages.history.path(id)).collect();
        ws.save_and_wait().unwrap();
        drop(ws);
        let dir = paths[0].parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        fs::write(&paths[0], [0xff, 0, b'\n', b'{', b'}', b'\n', 0xfe]).unwrap();
        fs::create_dir_all(&paths[1]).unwrap();
        fs::write(&paths[2], "").unwrap();
        fs::write(dir.join(format!("{}{OPEN_FILE}", ids[3])), "{\"at\": 3").unwrap();
        fs::write(dir.join("strange"), "x").unwrap();
        let mut ws = Workspace::open(&root, Writer::inline()).unwrap();
        for id in &ids {
            assert!(ws.pages.versions(id, &Writer::inline()).is_empty());
            ws.pages.set_body(id, "two", Author::You);
        }
        _ = ws.save_and_wait();
        for id in &ids {
            assert_eq!(ws.pages.body(id).unwrap().trim(), "two");
            assert!(!ws.pages.versions(id, &Writer::inline()).is_empty());
        }
    }
}
