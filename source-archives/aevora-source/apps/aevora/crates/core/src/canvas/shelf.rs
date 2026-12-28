use super::board::{Board, Change, Logged, Tx};
use super::model::{Edge, Info, Node, SCHEMA};
use crate::fsx::{self, Stamp};
use crate::store::{Job, Notice, Pair, Seen, Writer, previous, seen_pair};
use crate::trash::{Payload, Trash};
use crate::{Actor, Id, RefKind};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const FORMAT: &str = "aevora-canvas";
const JOURNAL_LIMIT: usize = 1024 * 1024;
/// The size of a journal that does not go with the canvas in memory.
const NO_JOURNAL: usize = usize::MAX;

/// One step for each older version of the file, in order.
pub const MIGRATIONS: [fn(&mut Value); SCHEMA as usize - 1] = [];

/// What lists show about a canvas without opening it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub format: String,
    pub version: u32,
    #[serde(flatten)]
    pub info: Info,
    #[serde(default)]
    pub objects: usize,
    /// Objects with agent changes that nobody has looked at.
    #[serde(default)]
    pub marked: usize,
}

impl Summary {
    fn of(board: &Board) -> Self {
        Self {
            format: FORMAT.into(),
            version: SCHEMA,
            info: board.info().clone(),
            objects: board.len(),
            marked: board.marked().count(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Entry {
    seq: u64,
    at: Timestamp,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    nodes: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gone: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    edges: Vec<Edge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gone_edges: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    info: Option<Info>,
}

struct Files {
    board: PathBuf,
    journal: PathBuf,
    summary: PathBuf,
    log: PathBuf,
}

impl Files {
    fn of(dir: &Path, id: &Id) -> Self {
        let dir = dir.join(id.as_str());
        Self {
            board: dir.join("canvas.json"),
            journal: dir.join("journal.log"),
            summary: dir.join("summary.json"),
            log: dir.join("agent-history.json"),
        }
    }
}

struct Open {
    board: Board,
    journal_bytes: usize,
    /// The files as they were read, until the writer knows.
    read: Option<Pair>,
    /// When the files were changed last, once nothing is on its way to them.
    seen: Option<[Option<Seen>; 2]>,
}

impl Open {
    fn is_saved(&self) -> bool {
        self.board.unsaved.is_empty() && !self.board.log_dirty && self.journal_bytes <= JOURNAL_LIMIT
    }
}

/// All canvases of a workspace. Only the ones in use are in memory.
pub struct Boards {
    dir: PathBuf,
    summaries: HashMap<Id, Summary>,
    open: HashMap<Id, Open>,
    /// Closed canvases whose last save is not on disk yet.
    closing: HashMap<Id, Open>,
}

impl Boards {
    pub fn load(dir: &Path, notices: &mut Vec<Notice>) -> Self {
        let (summaries, open, closing) = (HashMap::new(), HashMap::new(), HashMap::new());
        let mut this = Self { dir: dir.into(), summaries, open, closing };
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let Some(id) = entry.file_name().to_str().and_then(Id::parse) else { continue };
            let files = Files::of(dir, &id);
            if let Some(summary) = read_summary(&files, &id, notices) {
                this.summaries.insert(id, summary);
            }
        }
        this
    }

    /// Takes in what another program did to the canvases. One with changes
    /// that are not saved yet stays; saving it keeps both versions.
    pub(crate) fn refresh(&mut self, trash: &Trash, notices: &mut Vec<Notice>) -> bool {
        let Ok(entries) = fs::read_dir(&self.dir) else { return false };
        let folders = entries.flatten().filter(|e| !trash.is_leaving(&e.path()));
        let there: HashSet<Id> = folders.filter_map(|e| e.file_name().to_str().and_then(Id::parse)).collect();
        let is_free = |open: Option<&Open>| open.is_none_or(|o| o.is_saved() && o.seen.is_some());
        let known = self.summaries.len();
        self.summaries
            .retain(|id, _| there.contains(id) || self.closing.contains_key(id) || !is_free(self.open.get(id)));
        let mut changed = self.summaries.len() < known;
        self.open.retain(|id, _| self.summaries.contains_key(id));
        for id in there.into_iter().filter(|id| !self.closing.contains_key(id)) {
            let files = Files::of(&self.dir, &id);
            let Some(open) = self.open.get_mut(&id) else {
                let summary = read_summary(&files, &id, notices);
                if summary.is_some() && summary.as_ref() != self.summaries.get(&id) {
                    self.summaries.extend(summary.map(|s| (id, s)));
                    changed = true;
                }
                continue;
            };
            let seen = seen_pair(&files.board, &files.journal);
            if !is_free(Some(open)) || open.seen == Some(seen) {
                continue;
            }
            // Half of a file is no reason to lose the good one here.
            let whole = fs::read(&files.board).is_ok_and(|bytes| parse(&bytes, &MIGRATIONS).is_ok());
            if let Some(Ok((mut board, read))) = whole.then(|| read_board(&files, &id, notices)) {
                open.seen = Some(seen_pair(&files.board, &files.journal));
                (open.journal_bytes, open.read) = (read.journal.len as usize, Some(read));
                if open.board.seq() < board.seq() || !is_same(&board, &open.board) {
                    board.raise_seq(open.board.seq());
                    open.board = board;
                    self.summaries.insert(id, Summary::of(&open.board));
                    changed = true;
                }
            }
        }
        changed
    }

    /// Takes in the version of a canvas that another program wrote and that
    /// was kept in a folder of its own. Returns its title.
    pub(crate) fn adopt_foreign(&mut self, id: &Id, notices: &mut Vec<Notice>, writer: &Writer) -> Option<String> {
        if !self.adopt(id, notices) {
            return None;
        }
        let board = self.open(id, notices).ok()?;
        let title = match board.info().title.trim() {
            "" => "Untitled (changed elsewhere)".to_string(),
            title => format!("{title} (changed elsewhere)"),
        };
        let mut draft = board.edit(Actor::Human, "Rename");
        draft.info(|i| i.title = title.clone());
        draft.commit().ok()?;
        self.close(id, writer);
        Some(title)
    }

    /// Canvases, the newest first.
    pub fn list(&self) -> Vec<&Summary> {
        let mut out: Vec<&Summary> = self.summaries.values().collect();
        out.sort_by(|a, b| b.info.updated.cmp(&a.info.updated).then_with(|| a.info.id.cmp(&b.info.id)));
        out
    }

    pub fn summary(&self, id: &Id) -> Option<&Summary> {
        self.summaries.get(id)
    }

    pub fn create(&mut self, info: Info) -> Id {
        let id = info.id.clone();
        let board = Board::new(info);
        self.summaries.insert(id.clone(), Summary::of(&board));
        self.open.insert(id.clone(), Open { board, journal_bytes: NO_JOURNAL, read: None, seen: None });
        id
    }

    /// Reads a canvas from disk when it is not open yet.
    pub fn open(&mut self, id: &Id, notices: &mut Vec<Notice>) -> Result<&mut Board, String> {
        if let Some(open) = self.closing.remove(id) {
            self.open.insert(id.clone(), open);
        }
        if !self.open.contains_key(id) {
            if !self.summaries.contains_key(id) {
                return Err("There is no such canvas.".into());
            }
            let files = Files::of(&self.dir, id);
            let (board, read) = read_board(&files, id, notices)?;
            let journal_bytes = read.journal.len as usize;
            self.open.insert(id.clone(), Open { board, journal_bytes, read: Some(read), seen: None });
        }
        Ok(&mut self.open.get_mut(id).ok_or("There is no such canvas.")?.board)
    }

    /// Looks at a canvas without opening it, so that it does not stay in
    /// memory. Unlike `open` this repairs and writes nothing.
    pub fn peek<T>(&self, id: &Id, look: impl FnOnce(&Board) -> T) -> Result<T, String> {
        if let Some(open) = self.open.get(id).or_else(|| self.closing.get(id)) {
            return Ok(look(&open.board));
        }
        let files = Files::of(&self.dir, id);
        let read = |path: &Path| fs::read(path).unwrap_or_default();
        let journal = read(&files.journal);
        let (board, _) = parse_with_journal(&read(&files.board), &journal).or_else(|_| {
            let journals = [read(&previous(&files.journal)), journal].concat();
            parse_with_journal(&read(&previous(&files.board)), &journals)
        })?;
        Ok(look(&board))
    }

    /// A canvas that is already open.
    pub fn get(&self, id: &Id) -> Option<&Board> {
        self.open.get(id).map(|o| &o.board)
    }

    pub fn get_mut(&mut self, id: &Id) -> Option<&mut Board> {
        self.open.get_mut(id).map(|o| &mut o.board)
    }

    pub fn open_boards(&self) -> impl Iterator<Item = &Board> {
        self.open.values().map(|o| &o.board)
    }

    pub fn has_unsaved(&self) -> bool {
        !self.open.values().all(Open::is_saved)
    }

    pub fn save(&mut self, writer: &Writer) {
        for (id, open) in &mut self.open {
            save_board(&Files::of(&self.dir, id), open, false, writer);
            self.summaries.insert(id.clone(), Summary::of(&open.board));
        }
    }

    /// Writes a full snapshot and frees the memory.
    pub fn close(&mut self, id: &Id, writer: &Writer) {
        if let Some(mut open) = self.open.remove(id) {
            let changed = open.journal_bytes > 0 || !open.board.unsaved.is_empty();
            save_board(&Files::of(&self.dir, id), &mut open, changed, writer);
            self.summaries.insert(id.clone(), Summary::of(&open.board));
            self.closing.insert(id.clone(), open);
        }
    }

    /// Call when all file work is done. Frees canvases that were closed.
    pub fn settle(&mut self) {
        self.closing.clear();
        for (id, open) in self.open.iter_mut().filter(|(_, o)| o.seen.is_none() && o.is_saved()) {
            let files = Files::of(&self.dir, id);
            open.seen = Some(seen_pair(&files.board, &files.journal));
        }
    }

    /// A save below the canvas folder failed. The canvas is written whole
    /// again with the next save.
    pub fn note_failure(&mut self, path: &Path) -> Option<Id> {
        let id = path
            .strip_prefix(&self.dir)
            .ok()
            .and_then(|p| p.iter().next())
            .and_then(|p| p.to_str())
            .and_then(Id::parse);
        let id = id?;
        if let Some(open) = self.closing.remove(&id) {
            self.open.insert(id.clone(), open);
        }
        if let Some(open) = self.open.get_mut(&id) {
            open.journal_bytes = NO_JOURNAL;
            open.board.log_dirty = true;
        }
        Some(id)
    }

    pub fn close_all(&mut self, writer: &Writer) {
        let ids: Vec<Id> = self.open.keys().cloned().collect();
        for id in ids {
            self.close(&id, writer);
        }
    }

    pub fn trash(&mut self, id: &Id, trash: &mut Trash, writer: &Writer) -> Option<Id> {
        self.close(id, writer);
        self.closing.remove(id);
        let summary = self.summaries.remove(id)?;
        let relative = format!("canvases/{id}");
        let payload = Payload::File { path: self.dir.join(id.as_str()), relative };
        Some(trash.put(RefKind::Canvas, id.clone(), &summary.info.title, payload))
    }

    /// Takes in a canvas folder that was put back.
    pub fn adopt(&mut self, id: &Id, notices: &mut Vec<Notice>) -> bool {
        match read_board(&Files::of(&self.dir, id), id, notices) {
            Ok((board, _)) => {
                self.summaries.insert(id.clone(), Summary::of(&board));
                true
            }
            Err(_) => false,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn save_board(files: &Files, open: &mut Open, snapshot: bool, writer: &Writer) {
    let board = &mut open.board;
    let snapshot = snapshot || open.journal_bytes > JOURNAL_LIMIT;
    if board.unsaved.is_empty() && !board.log_dirty && !snapshot {
        return;
    }
    let unsaved = std::mem::take(&mut board.unsaved);
    open.seen = None;
    // Even before a snapshot, because the one before and the journal have to
    // make up for it when it gets damaged.
    if !unsaved.is_empty() && open.journal_bytes != NO_JOURNAL {
        let mut bytes = Vec::new();
        for tx in &unsaved {
            push_entry(&mut bytes, tx);
        }
        open.journal_bytes += bytes.len();
        let (path, board) = (files.journal.clone(), files.board.clone());
        writer.send(Job::Append { path, bytes, board, read: open.read.take() });
    }
    if snapshot {
        writer.send(Job::Snapshot {
            path: files.board.clone(),
            bytes: snapshot_bytes(board),
            journal: files.journal.clone(),
            read: open.read.take(),
        });
        open.journal_bytes = 0;
    }
    if board.log_dirty {
        board.log_dirty = false;
        let log = json!({"format": "aevora-canvas-history", "version": 1, "steps": board.log()});
        writer.write(&files.log, serde_json::to_vec(&log).unwrap_or_default());
    }
    writer.write(&files.summary, serde_json::to_vec_pretty(&Summary::of(board)).unwrap_or_default());
}

fn push_entry(out: &mut Vec<u8>, tx: &Tx) {
    let (nodes, gone, edges, gone_edges) = (vec![], vec![], vec![], vec![]);
    let mut entry = Entry { seq: tx.seq, at: tx.at, nodes, gone, edges, gone_edges, info: None };
    for change in &tx.changes {
        match change {
            Change::Node { after: Some(n), .. } => entry.nodes.push((**n).clone()),
            Change::Node { id, after: None, .. } => entry.gone.push(id.clone()),
            Change::Edge { after: Some(e), .. } => entry.edges.push((**e).clone()),
            Change::Edge { id, after: None, .. } => entry.gone_edges.push(id.clone()),
            Change::Info { after, .. } => entry.info = Some((**after).clone()),
        }
    }
    let line = serde_json::to_vec(&entry).unwrap_or_default();
    out.extend_from_slice(format!("{:08x} ", fsx::crc32(&line)).as_bytes());
    out.extend_from_slice(&line);
    out.push(b'\n');
}

/// The whole canvas with one object on each line, so that it can be read and
/// compared by people and other tools.
pub fn snapshot_bytes(board: &Board) -> Vec<u8> {
    let mut out = Vec::with_capacity(board.len() * 320 + 512);
    let info = serde_json::to_string(board.info()).unwrap_or_default();
    out.extend_from_slice(
        format!(
            "{{\n\"format\": \"{FORMAT}\",\n\"version\": {SCHEMA},\n\"seq\": {},\n\"info\": {info},\n",
            board.seq()
        )
        .as_bytes(),
    );
    list(&mut out, "nodes", board.nodes());
    out.extend_from_slice(b",\n");
    let mut edges: Vec<&Edge> = board.edges().collect();
    edges.sort_by(|a, b| a.id.cmp(&b.id));
    list(&mut out, "edges", edges.into_iter());
    out.extend_from_slice(b"\n}\n");
    out
}

fn list<'a, T: Serialize + 'a>(out: &mut Vec<u8>, name: &str, items: impl Iterator<Item = &'a T>) {
    out.extend_from_slice(format!("\"{name}\": [").as_bytes());
    for (i, item) in items.enumerate() {
        out.extend_from_slice(if i == 0 { b"\n" } else { b",\n" });
        let _ = serde_json::to_writer(&mut *out, item);
    }
    out.extend_from_slice(b"\n]");
}

struct Parts {
    info: Info,
    seq: u64,
    nodes: HashMap<Id, Node>,
    edges: HashMap<Id, Edge>,
    skipped: usize,
}

/// Reads a canvas file of any known version and the changes that were saved after it, up to the
/// first damaged one. Also returns how many objects could not be read.
pub fn parse_with_journal(bytes: &[u8], journal: &[u8]) -> Result<(Board, usize), String> {
    let mut parts = parse(bytes, &MIGRATIONS)?;
    replay(&mut parts, journal);
    let (nodes, edges) = (parts.nodes.into_values().collect(), parts.edges.into_values().collect());
    let (board, dropped) = Board::restore(parts.info, parts.seq, nodes, edges, Vec::new());
    Ok((board, parts.skipped + dropped))
}

fn parse(bytes: &[u8], migrations: &[fn(&mut Value)]) -> Result<Parts, String> {
    let mut root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if root["format"] != FORMAT {
        return Err("this is not a canvas file".into());
    }
    let version = root["version"].as_u64().filter(|v| *v >= 1).ok_or("the canvas has no version")?;
    let newest = migrations.len() as u64 + 1;
    if version > newest {
        return Err(format!(
            "it was saved by a newer version of {} (format {version}, this one reads up to {newest})",
            crate::brand::NAME
        ));
    }
    for step in &migrations[version as usize - 1..] {
        step(&mut root);
    }
    let info: Info =
        serde_json::from_value(root["info"].take()).map_err(|e| format!("its details are damaged: {e}"))?;
    let mut parts = Parts {
        info,
        seq: root["seq"].as_u64().unwrap_or(1),
        nodes: HashMap::new(),
        edges: HashMap::new(),
        skipped: 0,
    };
    for value in root["nodes"].as_array().ok_or("it has no objects list")? {
        match Node::deserialize(value) {
            Ok(node) => {
                parts.nodes.insert(node.id.clone(), node);
            }
            Err(_) => parts.skipped += 1,
        }
    }
    for value in root["edges"].as_array().ok_or("it has no connectors list")? {
        match Edge::deserialize(value) {
            Ok(edge) => {
                parts.edges.insert(edge.id.clone(), edge);
            }
            Err(_) => parts.skipped += 1,
        }
    }
    Ok(parts)
}

/// Applies the journal and returns how many bytes of it were good.
fn replay(parts: &mut Parts, journal: &[u8]) -> usize {
    let mut good = 0;
    for line in journal.split_inclusive(|b| *b == b'\n') {
        let whole = line.ends_with(b"\n");
        let entry = line
            .strip_suffix(b"\n")
            .filter(|_| whole)
            .and_then(|l| Some((l.get(..8)?, l.get(9..)?)))
            .filter(|(crc, body)| {
                std::str::from_utf8(crc).ok().and_then(|c| u32::from_str_radix(c, 16).ok()) == Some(fsx::crc32(body))
            })
            .and_then(|(_, body)| serde_json::from_slice::<Entry>(body).ok());
        let Some(entry) = entry else { break };
        good += line.len();
        if entry.seq <= parts.seq {
            continue;
        }
        parts.seq = entry.seq;
        parts.nodes.extend(entry.nodes.into_iter().map(|n| (n.id.clone(), n)));
        parts.edges.extend(entry.edges.into_iter().map(|e| (e.id.clone(), e)));
        for id in entry.gone {
            parts.nodes.remove(&id);
        }
        for id in entry.gone_edges {
            parts.edges.remove(&id);
        }
        let rev = parts.info.rev + 1;
        parts.info = Info { rev, updated: entry.at, ..entry.info.unwrap_or_else(|| parts.info.clone()) };
    }
    good
}

fn is_same(a: &Board, b: &Board) -> bool {
    a.info() == b.info() && a.nodes().eq(b.nodes()) && a.edges().eq(b.edges())
}

fn read_summary(files: &Files, id: &Id, notices: &mut Vec<Notice>) -> Option<Summary> {
    let known = fs::read(&files.summary).ok().and_then(|b| serde_json::from_slice::<Summary>(&b).ok());
    if let Some(summary) = known.filter(|s| s.info.id == *id) {
        return Some(summary);
    }
    if !files.board.is_file() && !files.journal.is_file() && !previous(&files.board).is_file() {
        return None;
    }
    match read_board(files, id, notices) {
        Ok((board, _)) => Some(Summary::of(&board)),
        Err(problem) => {
            notices.push(Notice::error(format!("Could not open the canvas {id}: {problem}")));
            None
        }
    }
}

fn read_board(files: &Files, id: &Id, notices: &mut Vec<Notice>) -> Result<(Board, Pair), String> {
    let read = |path: &Path| fs::read(path).unwrap_or_default();
    let mut bytes = read(&files.board);
    let mut journal = read(&files.journal);
    let mut parts = match parse(&bytes, &MIGRATIONS) {
        Ok(parts) => parts,
        Err(problem) if problem.contains("newer version") => return Err(problem),
        Err(problem) => {
            let older = read(&previous(&files.board));
            let Ok(mut parts) = parse(&older, &MIGRATIONS) else { return Err(problem) };
            if files.board.is_file() {
                set_aside(&files.board, &bytes, notices);
            }
            notices.push(Notice::warning(format!(
                "The canvas \"{}\" was damaged and has been rebuilt from its backup.",
                parts.info.title
            )));
            let mut changes = read(&previous(&files.journal));
            let good = replay(&mut parts, &changes);
            changes.truncate(good);
            changes.extend_from_slice(&journal);
            // The next save makes a backup of what is there, so that has to be good again.
            fsx::write_atomic(&files.journal, &changes).map_err(|e| e.to_string())?;
            fsx::write_atomic(&files.board, &older).map_err(|e| e.to_string())?;
            (bytes, journal) = (older, changes);
            parts
        }
    };
    let good = replay(&mut parts, &journal);
    // The folder may be a copy of another one.
    parts.info.id = id.clone();
    if good < journal.len() {
        set_aside(&files.journal, &journal[good..], notices);
        journal.truncate(good);
        fsx::write_atomic(&files.journal, &journal).map_err(|e| e.to_string())?;
        notices.push(Notice::warning(format!(
            "The last change to \"{}\" was cut off while saving. Everything before it is there.",
            parts.info.title
        )));
    }
    let pair = Pair { board: Stamp::of(&bytes), journal: Stamp::of(&journal) };
    let log = serde_json::from_slice::<Value>(&read(&files.log))
        .ok()
        .and_then(|v| Vec::<Logged>::deserialize(&v["steps"]).ok())
        .unwrap_or_default();
    let title = parts.info.title.clone();
    let (nodes, edges) = (parts.nodes.into_values().collect(), parts.edges.into_values().collect());
    let (board, dropped) = Board::restore(parts.info, parts.seq, nodes, edges, log);
    if parts.skipped + dropped > 0 {
        set_aside(&files.board, &read(&files.board), notices);
        notices.push(Notice::warning(format!(
            "{} object(s) in \"{title}\" could not be read. The original file is kept beside it.",
            parts.skipped + dropped
        )));
    }
    Ok((board, pair))
}

fn set_aside(path: &Path, bytes: &[u8], notices: &mut Vec<Notice>) {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".damaged-{}", crate::time::now().strftime("%Y%m%d-%H%M%S")));
    if let Err(error) = fsx::write_atomic(&path.with_file_name(name), bytes) {
        notices.push(Notice::error(format!("Could not keep a copy of a damaged file: {error}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Actor;
    use crate::canvas::model::{End, Kind};
    use crate::fsx::scratch;
    use crate::store::Outcome;

    fn sticky(text: &str) -> Node {
        Node::new(Kind::Sticky { text: text.into() }, 1.5, -2.25)
    }

    fn add(boards: &mut Boards, id: &Id, by: Actor, text: &str) -> Id {
        let mut d = boards.get_mut(id).unwrap().edit(by, "Add");
        let node = d.put(sticky(text));
        d.commit().unwrap();
        node
    }

    fn texts(board: &Board) -> Vec<String> {
        board.nodes().map(|n| n.kind.text().unwrap().to_string()).collect()
    }

    fn setup(name: &str) -> (PathBuf, Writer, Boards, Id) {
        let dir = scratch(name);
        let writer = Writer::inline();
        let mut boards = Boards::load(&dir, &mut Vec::new());
        let id = boards.create(Info::new("Plan"));
        boards.save(&writer);
        (dir, writer, boards, id)
    }

    fn reopen(dir: &Path, id: &Id) -> (Boards, Vec<Notice>) {
        let mut notices = Vec::new();
        let mut boards = Boards::load(dir, &mut notices);
        boards.open(id, &mut notices).unwrap();
        (boards, notices)
    }

    #[test]
    fn saves_small_steps_and_reopens_the_same_canvas() {
        let (dir, writer, mut boards, id) = setup("board-save");
        let one = add(&mut boards, &id, Actor::Human, "one");
        boards.save(&writer);
        let two = add(&mut boards, &id, Actor::Agent("Vouy".into()), "two");
        let mut d = boards.get_mut(&id).unwrap().edit(Actor::Human, "Connect");
        let edge = d.put_edge(Edge::new(End::on(one.clone()), End::on(two.clone())));
        d.info(|i| i.title = "Plan B".into());
        d.commit().unwrap();
        boards.save(&writer);
        let files = Files::of(&dir, &id);
        assert_eq!(fs::read_to_string(&files.journal).unwrap().lines().count(), 3);
        let (again, notices) = reopen(&dir, &id);
        assert!(notices.is_empty(), "{notices:?}");
        let (old, new) = (boards.get(&id).unwrap(), again.get(&id).unwrap());
        assert_eq!(old.nodes().collect::<Vec<_>>(), new.nodes().collect::<Vec<_>>());
        assert_eq!(old.edge(&edge), new.edge(&edge));
        assert_eq!(new.info().title, "Plan B");
        assert_eq!(new.log().len(), 1);
        assert_eq!(again.summary(&id).unwrap().marked, 1);
    }

    #[test]
    fn closing_writes_a_snapshot_and_empties_the_journal() {
        let (dir, writer, mut boards, id) = setup("board-close");
        add(&mut boards, &id, Actor::Human, "one");
        boards.save(&writer);
        boards.close(&id, &writer);
        assert_eq!(fs::read(Files::of(&dir, &id).journal).unwrap(), b"");
        let (again, _) = reopen(&dir, &id);
        assert_eq!(texts(again.get(&id).unwrap()), ["one"]);
    }

    #[test]
    fn a_cut_off_save_loses_only_the_last_step() {
        let (dir, writer, mut boards, id) = setup("board-cut");
        add(&mut boards, &id, Actor::Human, "one");
        add(&mut boards, &id, Actor::Human, "two");
        boards.save(&writer);
        let files = Files::of(&dir, &id);
        let bytes = fs::read(&files.journal).unwrap();
        let first = bytes.iter().position(|b| *b == b'\n').unwrap() + 1;
        for cut in [first + 1, first + 20, bytes.len() - 1] {
            fs::write(&files.journal, &bytes[..cut]).unwrap();
            let (mut again, notices) = reopen(&dir, &id);
            assert_eq!(texts(again.get(&id).unwrap()), ["one"]);
            assert_eq!(notices.len(), 1);
            add(&mut again, &id, Actor::Human, "three");
            again.save(&writer);
            let (again, notices) = reopen(&dir, &id);
            assert_eq!(texts(again.get(&id).unwrap()), ["one", "three"]);
            assert!(notices.is_empty());
        }
    }

    #[test]
    fn a_crash_between_snapshot_and_journal_does_not_repeat_steps() {
        let (dir, writer, mut boards, id) = setup("board-crash");
        let one = add(&mut boards, &id, Actor::Human, "one");
        boards.save(&writer);
        let files = Files::of(&dir, &id);
        let journal = fs::read(&files.journal).unwrap();
        let mut d = boards.get_mut(&id).unwrap().edit(Actor::Human, "Delete");
        d.remove(&one);
        d.commit().unwrap();
        boards.close(&id, &writer);
        fs::write(&files.journal, journal).unwrap();
        let (again, _) = reopen(&dir, &id);
        assert!(again.get(&id).unwrap().is_empty());
    }

    #[test]
    fn a_damaged_snapshot_is_rebuilt() {
        let (dir, writer, mut boards, id) = setup("board-damaged");
        add(&mut boards, &id, Actor::Human, "one");
        boards.save(&writer);
        boards.close(&id, &writer);
        boards.open(&id, &mut Vec::new()).unwrap();
        add(&mut boards, &id, Actor::Human, "two");
        boards.save(&writer);
        fs::write(Files::of(&dir, &id).board, b"{ broken").unwrap();
        let (again, notices) = reopen(&dir, &id);
        assert_eq!(texts(again.get(&id).unwrap()), ["one", "two"]);
        assert_eq!(notices.len(), 1);
    }

    #[test]
    fn older_files_are_migrated_and_newer_ones_refused() {
        let board = {
            let mut b = Board::new(Info::new("Old"));
            let mut d = b.edit(Actor::Human, "x");
            d.put(sticky("kept"));
            d.commit().unwrap();
            b
        };
        let mut root: Value = serde_json::from_slice(&snapshot_bytes(&board)).unwrap();
        let text = root["nodes"][0]["kind"]["text"].take();
        root["nodes"][0]["kind"] = json!({"type": "postit", "text": text});
        let old = serde_json::to_vec(&root).unwrap();
        let steps: [fn(&mut Value); 1] = [|root| {
            for node in root["nodes"].as_array_mut().unwrap() {
                if node["kind"]["type"] == "postit" {
                    node["kind"]["type"] = json!("sticky");
                }
            }
        }];
        let parts = parse(&old, &steps).unwrap();
        assert_eq!((parts.nodes.len(), parts.skipped), (1, 0));
        root["version"] = json!(99);
        assert!(parse(&serde_json::to_vec(&root).unwrap(), &steps).err().unwrap().contains("newer version"));
    }

    #[test]
    fn broken_references_are_repaired_and_reported() {
        let (dir, _, boards, id) = setup("board-refs");
        drop(boards);
        let files = Files::of(&dir, &id);
        let mut root: Value = serde_json::from_slice(&fs::read(&files.board).unwrap()).unwrap();
        let mut node = sticky("a");
        node.group = Some(Id::new("k"));
        node.z = 1.0;
        root["nodes"] = json!([node, {"id": "k_2", "nonsense": true}]);
        root["edges"] = json!([Edge::new(End::on(node.id.clone()), End::on(Id::new("k")))]);
        fs::write(&files.board, serde_json::to_vec(&root).unwrap()).unwrap();
        let (again, notices) = reopen(&dir, &id);
        let board = again.get(&id).unwrap();
        assert_eq!((board.len(), board.edges().count()), (1, 0));
        assert!(board.node(&node.id).unwrap().group.is_none());
        assert_eq!(notices.len(), 1);
    }

    #[test]
    fn agent_steps_can_be_taken_back_after_a_restart() {
        let (dir, writer, mut boards, id) = setup("board-log");
        add(&mut boards, &id, Actor::Agent("Vouy".into()), "theirs");
        boards.save(&writer);
        boards.close(&id, &writer);
        let (mut again, _) = reopen(&dir, &id);
        let board = again.get_mut(&id).unwrap();
        let tx = board.log()[0].tx.id.clone();
        assert_eq!(board.revert(&tx).unwrap().undone, 1);
        assert!(board.is_empty());
    }

    #[test]
    fn a_rebuilt_canvas_is_good_on_the_disk_at_once() {
        let (dir, writer, mut boards, id) = setup("board-rebuilt");
        add(&mut boards, &id, Actor::Human, "one");
        boards.close(&id, &writer);
        boards.open(&id, &mut Vec::new()).unwrap();
        add(&mut boards, &id, Actor::Human, "two");
        boards.save(&writer);
        let files = Files::of(&dir, &id);
        fs::write(&files.board, b"").unwrap();
        reopen(&dir, &id);
        let (again, notices) = reopen(&dir, &id);
        assert_eq!(texts(again.get(&id).unwrap()), ["one", "two"]);
        assert!(notices.is_empty(), "{notices:?}");
    }

    #[test]
    fn a_copied_folder_is_a_canvas_of_its_own() {
        let (dir, writer, mut boards, id) = setup("board-copied");
        boards.save(&writer);
        let mut draft = boards.get_mut(&id).unwrap().edit(Actor::Human, "Rename");
        draft.info(|i| i.title = "Renamed".into());
        draft.commit().unwrap();
        boards.save(&writer);
        let copy = Id::new("c");
        fs::create_dir(dir.join(copy.as_str())).unwrap();
        for name in ["canvas.json", "journal.log"] {
            fs::copy(dir.join(id.as_str()).join(name), dir.join(copy.as_str()).join(name)).unwrap();
        }
        let (again, _) = reopen(&dir, &copy);
        let info = &again.summary(&copy).unwrap().info;
        assert_eq!((&info.id, info.title.as_str(), &again.get(&copy).unwrap().info().id), (&copy, "Renamed", &copy));
    }

    #[test]
    fn a_canvas_changed_elsewhere_is_kept_beside_ours() {
        for close in [false, true] {
            let (dir, writer, mut boards, id) = setup("board-both");
            add(&mut boards, &id, Actor::Human, "one");
            boards.save(&writer);
            let (mut other, _) = reopen(&dir, &id);
            add(&mut other, &id, Actor::Human, "theirs");
            other.save(&Writer::inline());
            add(&mut boards, &id, Actor::Human, "ours");
            if close {
                boards.close(&id, &writer);
            } else {
                boards.save(&writer);
            }
            let outcomes = writer.outcomes();
            let kept = outcomes.iter().find_map(|o| match o {
                Outcome::Conflict { kept, .. } => Id::parse(kept.file_name()?.to_str()?),
                _ => None,
            });
            let kept = kept.unwrap();
            assert_eq!(boards.adopt_foreign(&kept, &mut Vec::new(), &writer).unwrap(), "Plan (changed elsewhere)");
            boards.note_failure(&dir.join(id.as_str()));
            boards.save(&writer);
            let (again, _) = reopen(&dir, &id);
            assert_eq!(texts(again.get(&id).unwrap()), ["one", "ours"]);
            let (again, _) = reopen(&dir, &kept);
            assert_eq!(texts(again.get(&kept).unwrap()), ["one", "theirs"]);
        }
    }

    #[test]
    fn a_canvas_changed_elsewhere_is_read_again() {
        let (dir, writer, mut boards, id) = setup("board-again");
        add(&mut boards, &id, Actor::Human, "one");
        boards.save(&writer);
        boards.settle();
        let trash = Trash::load(&dir.join("trash"), &mut Vec::new());
        assert!(!boards.refresh(&trash, &mut Vec::new()));
        let (mut other, _) = reopen(&dir, &id);
        add(&mut other, &id, Actor::Human, "theirs");
        let more = other.create(Info::new("More"));
        other.save(&writer);
        assert!(boards.refresh(&trash, &mut Vec::new()));
        assert_eq!(texts(boards.get(&id).unwrap()), ["one", "theirs"]);
        assert!(boards.summary(&more).is_some());
        add(&mut boards, &id, Actor::Human, "ours");
        boards.save(&writer);
        assert!(!writer.outcomes().iter().any(|o| matches!(o, Outcome::Conflict { .. })));
        let (again, _) = reopen(&dir, &id);
        assert_eq!(texts(again.get(&id).unwrap()), ["one", "theirs", "ours"]);
    }
}
