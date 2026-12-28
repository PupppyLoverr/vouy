use crate::canvas::{Board, Kind};
use crate::pages::Page;
use crate::projects::Project;
use crate::tasks::State;
use crate::{Id, Ref, RefKind, Workspace, markdown};
use jiff::Timestamp;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};
use std::ops::Range;
use std::time::{Duration, Instant};

/// One result.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub target: Ref,
    /// The object on the canvas, when the match is inside one.
    pub node: Option<Id>,
    /// The title of `target`, also when the match is on an object.
    pub title: String,
    /// Matching bytes of `title`.
    pub title_marks: Vec<Range<usize>>,
    /// A line of context, empty when only the title matched.
    pub snippet: String,
    pub snippet_marks: Vec<Range<usize>>,
    pub score: i32,
}

/// Points for a word that is missing, inside a word, at the start of one, or a
/// whole word. A place in the text never beats one in the title or a tag, so
/// the text is only looked at for words that are in neither.
type Points = [i32; 4];
const IN_TITLE: Points = [0, 40, 80, 100];
const IN_TAGS: Points = [0, 30, 50, 60];
const ON_OBJECT: Points = [0, 12, 32, 40];
const IN_TEXT: Points = [0, 8, 20, 24];
const SAME_TITLE: i32 = 60;
const TITLE_STARTS: i32 = 15;
const TITLE_HOLDS: i32 = 8;
const PUT_AWAY: i32 = 45;

const OBJECTS_PER_CANVAS: usize = 8;
const MAX_WORDS: usize = 24;
const MAX_QUERY: usize = 1000;
const LEARN_WHILE_SEARCHING: Duration = Duration::from_millis(8);

/// Searches everything: notes, documents, tasks, events, projects, canvases
/// and the text on them. Understands `type:task`, `tag:idea` or `#idea`,
/// `project:name`, `is:done` and quoted phrases next to plain words. `is:`
/// also takes `open`, `doing`, `waiting`, `someday`, `pinned` and `archived`. All words must match, in any
/// order, and those with a `-` in front must not. One canvas gives at most
/// eight of its objects.
pub fn search(ws: &mut Workspace, query: &str, limit: usize) -> Vec<Hit> {
    search_at(ws, query, limit, crate::time::now(), LEARN_WHILE_SEARCHING)
}

/// Reads texts that search has not seen yet, for about `budget`, and returns
/// true when none are left. Call it while the app is idle. Without it the
/// first searches in a large workspace take longer.
pub fn prepare(ws: &mut Workspace, budget: Duration) -> bool {
    let until = Instant::now() + budget;
    let mut index = std::mem::take(&mut ws.index);
    let done = index.learn_boards(ws, Some(until)) && index.learn_pages(ws, until);
    ws.index = index;
    done
}

fn search_at(ws: &mut Workspace, query: &str, limit: usize, now: Timestamp, learn: Duration) -> Vec<Hit> {
    let query = Query::parse(query, ws.projects.items());
    if limit == 0 || query.is_empty() {
        return Vec::new();
    }
    let mut index = std::mem::take(&mut ws.index);
    index.learn_boards(ws, None);
    index.learn_pages(ws, Instant::now() + learn);
    let mut found = Vec::new();
    find_pages(ws, &index, &query, now, &mut found);
    find_records(ws, &query, now, &mut found);
    find_on_boards(ws, &index, &query, now, &mut found);

    let mut found = BinaryHeap::from(found);
    let mut hits = Vec::new();
    let mut shown: HashMap<Id, usize> = HashMap::new();
    while hits.len() < limit
        && let Some(mut best) = found.pop()
    {
        if best.unsure {
            if let Some(score) = rate_with_text(ws, &best.target.0.id, &query, now) {
                (best.score, best.unsure) = (score, false);
                found.push(best);
            }
            continue;
        }
        if best.node.0.is_some() {
            let count = shown.entry(best.target.0.id.clone()).or_default();
            *count += 1;
            if *count > OBJECTS_PER_CANVAS {
                continue;
            }
        }
        hits.push(describe(ws, &index, &query, best));
    }
    ws.index = index;
    hits
}

/// Something that matches, ordered from worst to best. The score of an unsure
/// one is the most it can get, and its text decides.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Candidate {
    score: i32,
    updated: Timestamp,
    target: Reverse<Ref>,
    /// The place of the object in the list of its canvas.
    node: Reverse<Option<usize>>,
    unsure: bool,
}

impl Candidate {
    fn new(score: i32, updated: Timestamp, target: Ref) -> Self {
        Self { score, updated, target: Reverse(target), node: Reverse(None), unsure: false }
    }
}

fn find_pages(ws: &Workspace, index: &Index, query: &Query, now: Timestamp, out: &mut Vec<Candidate>) {
    let [lookups, without] =
        [&query.words, &query.without].map(|w| w.iter().map(|w| Lookup::new(w, &index.words)).collect::<Vec<_>>());
    let (mut title, mut tags) = (String::new(), String::new());
    for page in ws.pages.iter() {
        let kind = page.shelf.kind();
        let project = page.project.as_ref();
        if !query.allows(&About { tags: &page.all_tags, project, pinned: page.pinned, ..About::new(kind) }) {
            continue;
        }
        fold_into(&page.title, &mut title);
        fold_into(&page.all_tags.join(" "), &mut tags);
        let known = index.pages.get(&page.id).filter(|p| p.version == (page.rev, page.updated));
        let mut unsure = false;
        let has = |lookup: &Lookup| {
            let by_name = fit(&title, &lookup.word.text).max(fit(&tags, &lookup.word.text)) >= Fit::Start;
            if by_name { Some(true) } else { lookup.is_in(known?) }
        };
        let unwanted: Vec<Option<bool>> = without.iter().map(has).collect();
        if unwanted.contains(&Some(true)) {
            continue;
        }
        unsure |= unwanted.contains(&None);
        let points = lookups.iter().try_fold(0, |sum, lookup| {
            let word = &lookup.word.text;
            let points = IN_TITLE[fit(&title, word) as usize].max(IN_TAGS[fit(&tags, word) as usize]);
            if points > 0 {
                return Some(sum + points);
            }
            let (place, sure) = known.map_or((Fit::Whole, false), |k| lookup.find(k));
            unsure |= !sure;
            (place > Fit::Missing).then(|| sum + IN_TEXT[place as usize])
        });
        if let Some(points) = points {
            let score = points + query.title_bonus(&title) + freshness(page.updated, now);
            let target = Ref::new(kind, page.id.clone());
            out.push(Candidate { unsure, ..Candidate::new(score, page.updated, target) });
        }
    }
}

fn rate_with_text(ws: &mut Workspace, id: &Id, query: &Query, now: Timestamp) -> Option<i32> {
    let body = fold(&ws.pages.body(id)?);
    let page = ws.pages.get(id)?;
    let (title, tags) = (fold(&page.title), fold(&page.all_tags.join(" ")));
    let points = query.rate(&[(&title, IN_TITLE), (&tags, IN_TAGS), (&body, IN_TEXT)])?;
    Some(points + query.title_bonus(&title) + freshness(page.updated, now))
}

fn find_records(ws: &Workspace, query: &Query, now: Timestamp, out: &mut Vec<Candidate>) {
    let mut add = |about: About, title: &str, text: &str, id: &Id, updated: Timestamp| {
        if !query.allows(&about) {
            return;
        }
        let (title, tags, text) = (fold(title), fold(&about.tags.join(" ")), fold(text));
        if let Some(points) = query.rate(&[(&title, IN_TITLE), (&tags, IN_TAGS), (&text, IN_TEXT)]) {
            let away = if about.done == Some(true) || about.archived { PUT_AWAY } else { 0 };
            let score = points + query.title_bonus(&title) + freshness(updated, now) - away;
            out.push(Candidate::new(score, updated, Ref::new(about.kind, id.clone())));
        }
    };
    for task in ws.tasks.items() {
        let (project, done) = (task.project.as_ref(), Some(task.is_done()));
        let (state, someday) = (Some(task.state()), task.is_someday());
        let about = About { tags: &task.tags, project, done, state, someday, ..About::new(RefKind::Task) };
        add(about, &task.title, &task_text(task), &task.id, task.updated);
    }
    for event in ws.events.items() {
        let about = About { project: event.project.as_ref(), ..About::new(RefKind::Event) };
        add(about, &event.title, &event_text(event), &event.id, event.updated);
    }
    for project in ws.projects.items() {
        let about = About { project: Some(&project.id), archived: project.archived, ..About::new(RefKind::Project) };
        add(about, &project.name, &project.description, &project.id, project.updated);
    }
}

fn find_on_boards(ws: &Workspace, index: &Index, query: &Query, now: Timestamp, out: &mut Vec<Candidate>) {
    for summary in ws.boards.list() {
        let info = ws.boards.get(&summary.info.id).map_or(&summary.info, Board::info);
        let about = About { tags: &info.tags, project: info.project.as_ref(), ..About::new(RefKind::Canvas) };
        if !query.allows(&about) {
            continue;
        }
        let texts = index.boards.get(&info.id);
        let labels = texts.map_or("", |t| t.labels.as_str());
        let (title, tags) = (fold(&info.title), fold(&info.tags.join(" ")));
        let text = fold(&format!("{}\n{labels}", info.description));
        let fresh = freshness(info.updated, now);
        let target = Ref::new(RefKind::Canvas, info.id.clone());
        let unwanted = texts.map_or(Vec::new(), |t| query.unwanted_in(&t.folded));
        if let Some(points) = query.rate(&[(&title, IN_TITLE), (&tags, IN_TAGS), (&text, IN_TEXT)])
            && !unwanted.contains(&true)
        {
            out.push(Candidate::new(points + query.title_bonus(&title) + fresh, info.updated, target.clone()));
        }
        let Some(texts) = texts.filter(|_| !query.words.is_empty()) else { continue };
        let around = [(title.as_str(), IN_TEXT), (tags.as_str(), IN_TEXT)];
        if around.iter().any(|(text, _)| query.is_unwanted(text)) {
            continue;
        }
        let mut sums = vec![(Some(0), false); texts.ids.len()];
        for word in &query.words {
            let context = word.rate(&around);
            for (sum, place) in sums.iter_mut().zip(texts.folded.fits(&word.text)) {
                let points = ON_OBJECT[place as usize].max(context);
                sum.0 = sum.0.filter(|_| points > 0).map(|s| s + points);
                sum.1 |= place > Fit::Missing;
            }
        }
        for (at, ((sum, on_object), unwanted)) in sums.into_iter().zip(unwanted).enumerate() {
            if let Some(points) = sum.filter(|_| on_object && !unwanted) {
                let found = Candidate::new(points + fresh, info.updated, target.clone());
                out.push(Candidate { node: Reverse(Some(at)), ..found });
            }
        }
    }
}

fn describe(ws: &mut Workspace, index: &Index, query: &Query, found: Candidate) -> Hit {
    let Candidate { score, target: Reverse(target), node: Reverse(node), .. } = found;
    let title = ws.title_of(&target).unwrap_or_default();
    let title_marks = marks(&title, &query.words);
    let texts = index.boards.get(&target.id);
    let (mut text, mut tags) = (String::new(), Vec::new());
    match target.kind {
        RefKind::Note | RefKind::Document => {
            text = ws.pages.body(&target.id).map(|b| b.to_string()).unwrap_or_default();
            tags = ws.pages.get(&target.id).map(|p| p.all_tags.clone()).unwrap_or_default();
        }
        RefKind::Task => {
            if let Some(task) = ws.tasks.get(&target.id) {
                (text, tags) = (task_text(task), task.tags.clone());
            }
        }
        RefKind::Event => text = ws.events.get(&target.id).map(event_text).unwrap_or_default(),
        RefKind::Project => text = ws.projects.get(&target.id).map(|p| p.description.clone()).unwrap_or_default(),
        RefKind::Canvas => {
            if let Some(at) = node {
                text = texts.and_then(|t| t.texts.get(at)).cloned().unwrap_or_default();
            } else if let Some(summary) = ws.boards.summary(&target.id) {
                let info = ws.boards.get(&target.id).map_or(&summary.info, Board::info);
                text = format!("{}\n{}", info.description, texts.map_or("", |t| &t.labels));
                tags = info.tags.clone();
            }
        }
    }
    let mut snippet = snippet(&text, if node.is_some() { "" } else { &title }, &query.words);
    if snippet.is_empty() {
        let line = tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ");
        let missing = query.words.iter().any(|w| fit(&fold(&title), &w.text) == Fit::Missing);
        snippet = if missing { line } else { String::new() };
    }
    let snippet_marks = marks(&snippet, &query.words);
    let node = node.and_then(|at| texts?.ids.get(at).cloned());
    Hit { target, node, title, title_marks, snippet, snippet_marks, score }
}

fn task_text(task: &crate::tasks::Task) -> String {
    let mut out = task.description.clone();
    for step in &task.subtasks {
        out.push('\n');
        out.push_str(&step.title);
    }
    out
}

fn event_text(event: &crate::calendar::Event) -> String {
    let mut out = format!("{}\n{}", event.location, event.description);
    for change in event.changes.values() {
        if let crate::calendar::Change::Edit { title, description, location, .. } = change {
            for text in [title, description, location].into_iter().flatten() {
                out.push('\n');
                out.push_str(text);
            }
        }
    }
    out
}

/// A few points for what was changed lately, one less with each doubling of
/// its age in days.
fn freshness(updated: Timestamp, now: Timestamp) -> i32 {
    let days = (now.as_second() - updated.as_second()).max(0) / 86_400;
    12 - (i64::BITS - days.leading_zeros()).min(12) as i32
}

// The query

struct Word {
    text: String,
    /// What a page needs to have for this word to be in it.
    marks: Marks,
    pieces: Vec<(String, Fit)>,
    /// It is one piece or mark, so having that is all it takes.
    is_single: bool,
}

impl Word {
    fn new(text: &str) -> Option<Self> {
        let text = fold(text).trim().to_string();
        let last = pieces(&text).count().checked_sub(1)?;
        let (mut marks, mut kept) = (Marks::default(), Vec::new());
        for (at, piece) in pieces(&text).enumerate() {
            // Between two others a piece is a whole word.
            let needed = match at {
                0 => Fit::Inside,
                _ if at == last => Fit::Start,
                _ => Fit::Whole,
            };
            if !marks.take(piece) {
                kept.push((piece.to_string(), needed));
            }
        }
        Some(Self { marks, pieces: kept, is_single: last == 0, text })
    }

    /// Something like the `-` in `plan - budget`.
    fn is_mark(&self) -> bool {
        self.text.chars().all(|c| c.is_ascii_punctuation())
    }

    fn rate(&self, fields: &[(&str, Points)]) -> i32 {
        fields.iter().map(|(text, points)| points[fit(text, &self.text) as usize]).max().unwrap_or(0)
    }
}

#[derive(Default)]
struct Query {
    words: Vec<Word>,
    without: Vec<Word>,
    /// All words as one text, for titles that are just that.
    text: String,
    kinds: Vec<RefKind>,
    tags: Vec<String>,
    /// The projects that `project:` names, when it was used.
    projects: Option<Vec<Id>>,
    done: Option<bool>,
    state: Option<State>,
    someday: bool,
    pinned: bool,
    archived: bool,
}

/// What the operators of a query are compared with.
struct About<'a> {
    kind: RefKind,
    tags: &'a [String],
    project: Option<&'a Id>,
    done: Option<bool>,
    state: Option<State>,
    someday: bool,
    pinned: bool,
    archived: bool,
}

impl About<'_> {
    fn new(kind: RefKind) -> Self {
        Self { kind, tags: &[], project: None, done: None, state: None, someday: false, pinned: false, archived: false }
    }
}

const KINDS: [(&str, RefKind); 8] = [
    ("notes", RefKind::Note),
    ("documents", RefKind::Document),
    ("tasks", RefKind::Task),
    ("todos", RefKind::Task),
    ("events", RefKind::Event),
    ("projects", RefKind::Project),
    ("canvases", RefKind::Canvas),
    ("boards", RefKind::Canvas),
];

impl Query {
    fn parse(text: &str, projects: &[Project]) -> Self {
        let mut out = Self::default();
        let mut typed = Vec::new();
        for (token, quoted) in tokens(&text.chars().take(MAX_QUERY).collect::<String>()) {
            if let Some(word) = unwanted(&token).filter(|_| !quoted) {
                out.without.extend(Word::new(word).filter(|_| out.without.len() < MAX_WORDS));
                continue;
            }
            if !quoted && out.take_operator(&token, projects) {
                continue;
            }
            let text = if quoted { token.as_str() } else { bare(&token) };
            if let Some(word) = Word::new(text)
                && typed.len() < MAX_WORDS
            {
                typed.push(word.text.clone());
                if !out.words.iter().any(|w| w.text == word.text) {
                    out.words.push(word);
                }
            }
        }
        out.text = typed.join(" ");
        if out.words.iter().any(|w| !w.is_mark()) {
            out.words.retain(|w| !w.is_mark());
        }
        out
    }

    /// Takes `key:value` and `#tag`. What is not a known operator is a word.
    fn take_operator(&mut self, token: &str, projects: &[Project]) -> bool {
        if token == "#" {
            return true;
        }
        if let Some(tag) = bare(token).strip_prefix('#').filter(|t| crate::tasks::is_tag(t)) {
            self.tags.push(fold(tag));
            return true;
        }
        let Some((key, value)) = token.split_once(':') else { return false };
        let value = fold(value).trim().to_string();
        let key = key.to_lowercase();
        if value.is_empty() {
            return matches!(key.as_str(), "type" | "tag" | "project" | "is");
        }
        match key.as_str() {
            "type" => match KINDS.iter().find(|(name, _)| name.starts_with(&value)) {
                Some((_, kind)) => self.kinds.push(*kind),
                None => return false,
            },
            "tag" => self.tags.push(value.trim_start_matches('#').to_string()),
            "project" => {
                let named = projects.iter().filter(|p| fit(&fold(&p.name), &value) >= Fit::Start);
                self.projects.get_or_insert_default().extend(named.map(|p| p.id.clone()));
            }
            "is" => match value.as_str() {
                "done" | "completed" => self.done = Some(true),
                "open" => self.done = Some(false),
                // What is done is in no state.
                "doing" => (self.done, self.state) = (Some(false), Some(State::Doing)),
                "waiting" => (self.done, self.state) = (Some(false), Some(State::Waiting)),
                "someday" => (self.done, self.someday) = (Some(false), true),
                "pinned" => self.pinned = true,
                "archived" => self.archived = true,
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    fn is_empty(&self) -> bool {
        self.words.is_empty()
            && self.without.is_empty()
            && self.kinds.is_empty()
            && self.tags.is_empty()
            && self.projects.is_none()
            && self.done.is_none()
            && self.state.is_none()
            && !self.someday
            && !self.pinned
            && !self.archived
    }

    fn allows(&self, about: &About) -> bool {
        (self.kinds.is_empty() || self.kinds.contains(&about.kind))
            && self.done.is_none_or(|done| about.done == Some(done))
            && self.state.is_none_or(|state| about.state == Some(state))
            && (!self.someday || about.someday)
            && (!self.pinned || about.pinned)
            && (!self.archived || about.archived)
            && self.projects.as_ref().is_none_or(|p| about.project.is_some_and(|id| p.contains(id)))
            && self.tags.iter().all(|wanted| about.tags.iter().any(|tag| is_or_below(&fold(tag), wanted)))
    }

    /// The points for all words, or nothing when one of them is missing or an
    /// unwanted one is there.
    fn rate(&self, fields: &[(&str, Points)]) -> Option<i32> {
        if fields.iter().any(|(text, _)| self.is_unwanted(text)) {
            return None;
        }
        self.words.iter().try_fold(0, |sum, word| Some(word.rate(fields)).filter(|p| *p > 0).map(|p| sum + p))
    }

    fn is_unwanted(&self, text: &str) -> bool {
        self.without.iter().any(|word| fit(text, &word.text) >= Fit::Start)
    }

    fn unwanted_in(&self, lines: &Lines) -> Vec<bool> {
        let mut out = vec![false; lines.starts.len()];
        for word in &self.without {
            for (is_unwanted, place) in out.iter_mut().zip(lines.fits(&word.text)) {
                *is_unwanted |= place >= Fit::Start;
            }
        }
        out
    }

    fn title_bonus(&self, title: &str) -> i32 {
        match title.find(&self.text).filter(|_| !self.text.is_empty()) {
            Some(0) if title.len() == self.text.len() => SAME_TITLE,
            Some(0) => TITLE_STARTS,
            Some(_) if self.words.len() > 1 => TITLE_HOLDS,
            _ => 0,
        }
    }
}

/// `work/deep` is below `work`.
fn is_or_below(tag: &str, wanted: &str) -> bool {
    tag.strip_prefix(wanted).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Splits a query at white space, except inside quotes. A quote that is still
/// open, as while typing, goes to the end.
fn tokens(text: &str) -> Vec<(String, bool)> {
    let is_quote = |c: char| matches!(c, '"' | '\u{201c}' | '\u{201d}' | '\u{201e}');
    let mut out = Vec::new();
    let (mut token, mut quoted, mut inside) = (String::new(), false, false);
    for c in text.chars() {
        if inside {
            if is_quote(c) {
                inside = false;
                out.push((std::mem::take(&mut token), std::mem::take(&mut quoted)));
            } else {
                token.push(c);
            }
        } else if is_quote(c) && (token.is_empty() || token == "-" || token.ends_with(':')) {
            (quoted, inside) = (token.is_empty(), true);
        } else if c.is_whitespace() {
            out.push((std::mem::take(&mut token), false));
        } else {
            token.push(c);
        }
    }
    out.push((token, quoted));
    out.retain(|(token, _)| !token.trim().is_empty());
    out
}

/// The word that `-word` leaves out. In `--flag` the dash belongs to the word.
fn unwanted(token: &str) -> Option<&str> {
    let word = bare(token.strip_prefix('-')?.trim_start_matches('#'));
    word.starts_with(char::is_alphanumeric).then_some(word)
}

/// A word as typed in a sentence, without the punctuation around it.
fn bare(word: &str) -> &str {
    let inner = word.trim_start_matches('(').trim_end_matches([',', '.', ';', ':', '!', '?', ')']);
    if inner.is_empty() { word } else { inner }
}

// Comparing text

/// How well a word matches at one place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    #[default]
    Missing,
    Inside,
    Start,
    Whole,
}

fn fit(text: &str, word: &str) -> Fit {
    let mut best = Fit::Missing;
    for (at, _) in text.match_indices(word) {
        best = best.max(fit_at(text, word, at));
        if best == Fit::Whole {
            break;
        }
    }
    best
}

fn fit_at(text: &str, word: &str, at: usize) -> Fit {
    let joins = |outer: Option<char>, inner: Option<char>| {
        outer.is_some_and(char::is_alphanumeric) && inner.is_some_and(char::is_alphanumeric)
    };
    if joins(text[..at].chars().next_back(), word.chars().next()) {
        Fit::Inside
    } else if joins(text[at + word.len()..].chars().next(), word.chars().next_back()) {
        Fit::Start
    } else {
        Fit::Whole
    }
}

/// Plain letters for U+00C0 to U+024F and U+1E00 to U+1EFF, with `.` where
/// there is not just one.
const LATIN: &[u8; 400] = b"\
aaaaaa.ceeeeiiiidnooooo.ouuuuy..aaaaaa.ceeeeiiiidnooooo.ouuuuy.y\
aaaaaaccccccccddddeeeeeeeeeegggggggghhhhiiiiiiiiii..jjkkkllllllllllnnnnnnnnnoooooo..rrrrrrssssssssttttttuuuuuuuuuuuuwwyyyzzzzzzs\
bb.....ccdddd....ffg...ikkl..nn.oo..pp......tttuu.vyyzz......................aaiioouuuuuuuuuu.aaaa..ggggkkoooo..j...gg..nnaa..oo\
aaaaeeeeiiiioooorrrruuuusstt..hhnd..zzaaeeooooooooyylntj..accltsz..bu.eejj..rryy";
const LATIN_MORE: &[u8; 256] = b"\
aabbbbbbccddddddddddeeeeeeeeeeffgghhhhhhhhhhiiiikkkkkkllllllllmmmmmmnnnnnnnnoooooooopppprrrrrrrrssssssssssttttttttuuuuuuuuuuvvvv\
wwwwwwwwwwxxxxyyzzzzzzhtwy.s....aaaaaaaaaaaaaaaaaaaaaaaaeeeeeeeeeeeeeeeeiiiioooooooooooooooooooooooouuuuuuuuuuuuuuyyyyyyyy......";

fn plain_letter(c: char) -> Option<char> {
    let code = c as usize;
    let letter = match code {
        0xc0..0x250 => LATIN[code - 0xc0],
        0x1e00..0x1f00 => LATIN_MORE[code - 0x1e00],
        _ => return None,
    };
    (letter != b'.').then_some(letter as char)
}

/// Gives each character of `text` as it is compared, with the offset of the
/// one it came from: small letters, Latin ones without accents, one space for
/// any white space, plain dashes and quotes, and nothing for what is invisible.
fn fold_each(text: &str, mut push: impl FnMut(char, usize)) {
    let mut last = '\n';
    for (at, c) in text.char_indices() {
        let before = last;
        fold_char(c, before, |c| {
            if c != ' ' || last != ' ' {
                push(c, at);
            }
            last = c;
        });
    }
}

fn fold_char(c: char, before: char, mut put: impl FnMut(char)) {
    if c.is_ascii() {
        return put(fold_ascii(c as u8) as char);
    }
    if let Some(letter) = plain_letter(c) {
        return put(letter);
    }
    match c {
        '\u{300}'..='\u{36f}' if before.is_ascii_alphabetic() => {}
        'æ' | 'Æ' | 'ǽ' | 'Ǽ' => "ae".chars().for_each(put),
        'œ' | 'Œ' => "oe".chars().for_each(put),
        'ß' | 'ẞ' => "ss".chars().for_each(put),
        'þ' | 'Þ' => "th".chars().for_each(put),
        '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{feff}' => {}
        '\u{2010}'..='\u{2015}' | '\u{2212}' => put('-'),
        '\u{2018}' | '\u{2019}' => put('\''),
        '\u{201c}' | '\u{201d}' => put('"'),
        c if c.is_whitespace() => put(' '),
        c => c.to_lowercase().for_each(put),
    }
}

fn fold_ascii(byte: u8) -> u8 {
    if byte < b' ' || byte == 0x7f { b' ' } else { byte.to_ascii_lowercase() }
}

/// The same as `fold_each`, with a short way for plain bytes.
fn fold_into(text: &str, out: &mut String) {
    let mut bytes = std::mem::take(out).into_bytes();
    bytes.clear();
    bytes.reserve(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let plain = rest.bytes().position(|b| !b.is_ascii()).unwrap_or(rest.len());
        let start = bytes.len().saturating_sub(1);
        bytes.extend(rest.as_bytes()[..plain].iter().map(|b| fold_ascii(*b)));
        let is_gap = |pair: &[u8]| pair[0] == b' ' && pair[1] == b' ';
        if bytes[start..].windows(2).fold(false, |any, pair| any | is_gap(pair)) {
            let mut end = start + 1;
            for at in start + 1..bytes.len() {
                if bytes[at] != b' ' || bytes[end - 1] != b' ' {
                    bytes[end] = bytes[at];
                    end += 1;
                }
            }
            bytes.truncate(end);
        }
        rest = &rest[plain..];
        let Some(c) = rest.chars().next() else { break };
        let before = bytes.last().map_or('\n', |b| if b.is_ascii() { *b as char } else { '\n' });
        fold_char(c, before, |c| {
            if c != ' ' || bytes.last() != Some(&b' ') {
                bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
        });
        rest = &rest[c.len_utf8()..];
    }
    *out = String::from_utf8(bytes).unwrap_or_default();
}

pub(crate) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    fold_into(text, &mut out);
    out
}

/// The runs of letters and digits in folded text, and every other character
/// except spaces on its own.
fn pieces(text: &str) -> impl Iterator<Item = &str> {
    let is_other = |c: char| !c.is_alphanumeric();
    text.split_inclusive(is_other)
        .flat_map(move |run| {
            let end = run.trim_end_matches(is_other).len();
            [&run[..end], &run[end..]]
        })
        .filter(|piece| !piece.is_empty() && *piece != " ")
}

/// Which plain marks like `+` and `&` a text has.
#[derive(Clone, Copy, Default)]
struct Marks(u128);

impl Marks {
    /// Returns false for a piece that is something else.
    fn take(&mut self, piece: &str) -> bool {
        match piece.as_bytes() {
            [byte] if byte.is_ascii_punctuation() => {
                self.0 |= 1 << byte;
                true
            }
            _ => false,
        }
    }

    fn has(self, other: Marks) -> bool {
        other.0 & !self.0 == 0
    }
}

/// Folded text that knows where each part of it came from.
struct Traced<'a> {
    from: &'a str,
    text: String,
    /// For each byte of `text`, the offset of the character behind it.
    origin: Vec<usize>,
}

impl<'a> Traced<'a> {
    fn new(from: &'a str) -> Self {
        let mut this = Self { from, text: String::with_capacity(from.len()), origin: Vec::with_capacity(from.len()) };
        fold_each(from, |c, at| {
            this.text.push(c);
            this.origin.resize(this.text.len(), at);
        });
        this
    }

    fn source(&self, range: Range<usize>) -> Range<usize> {
        let start = self.origin.get(range.start).copied().unwrap_or(self.from.len());
        let last = self.origin.get(range.end.wrapping_sub(1)).copied().unwrap_or(start);
        let next = self.origin.get(range.end).copied().unwrap_or(self.from.len());
        let one = self.from[last..].chars().next().map_or(0, char::len_utf8);
        start..next.max(last + one)
    }
}

/// Where the words are in `text`. A word that starts a word somewhere is only
/// marked in such places.
fn marks(text: &str, words: &[Word]) -> Vec<Range<usize>> {
    let folded = Traced::new(text);
    let mut out = Vec::new();
    for word in words {
        let places: Vec<(usize, Fit)> =
            folded.text.match_indices(&word.text).map(|(at, _)| (at, fit_at(&folded.text, &word.text, at))).collect();
        let starts = places.iter().any(|(_, fit)| *fit >= Fit::Start);
        for (at, _) in places.into_iter().filter(|(_, fit)| !starts || *fit >= Fit::Start) {
            out.push(folded.source(at..at + word.text.len()));
        }
    }
    join_ranges(out)
}

fn join_ranges(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match out.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

const SNIPPET: usize = 120;
const BEFORE_MATCH: usize = 36;

/// One line around the place with the most words, or nothing when none of
/// them is in `text`. A heading that repeats the title is passed over.
fn snippet(text: &str, title: &str, words: &[Word]) -> String {
    let folded = fold(text);
    if !words.iter().any(|w| folded.contains(&w.text)) {
        return String::new();
    }
    let is_title = |line: &str| {
        let line = line.trim();
        markdown::heading_level(line).is_some_and(|n| markdown::same_title(&line[n as usize..], title))
    };
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty() && !is_title(l)).collect();
    let count = |text: &str| {
        let text = fold(text);
        words.iter().filter(|w| text.contains(&w.text)).count()
    };
    let mut best = (0, 0);
    for (i, line) in lines.iter().enumerate() {
        let seen = count(line);
        if seen > best.0 {
            best = (seen, i);
        }
        if seen == words.len() {
            break;
        }
    }
    if best.0 == 0 {
        let across = lines.windows(2).position(|pair| count(&pair.join(" ")) > 0);
        let Some(at) = across else { return String::new() };
        best = (1, at);
    }
    let whole = |clean: &dyn Fn(&str) -> String| {
        let mut out = String::new();
        for line in &lines[best.1..] {
            for word in clean(line).split_whitespace() {
                out.push_str(if out.is_empty() { "" } else { " " });
                out.push_str(word);
            }
            if let Some(mark) = marks(&out, words).first()
                && out[mark.start..].chars().count() > SNIPPET
            {
                break;
            }
            if out.len() > 8 * SNIPPET && marks(&out, words).is_empty() {
                break;
            }
        }
        out
    };
    let plain = whole(&markdown::plain_line);
    let line = if marks(&plain, words).is_empty() { whole(&|l| l.to_string()) } else { plain };
    cut_around(&line, marks(&line, words).first().map_or(0, |m| m.start))
}

fn cut_around(line: &str, at: usize) -> String {
    let before = line[..at].chars().count();
    let mut start = line[..at].char_indices().rev().nth(BEFORE_MATCH).map_or(0, |(i, _)| i);
    if before > BEFORE_MATCH
        && let Some(space) = line[start..at].find(' ')
    {
        start += space + 1;
    }
    let end = line[start..].char_indices().nth(SNIPPET).map_or(line.len(), |(i, _)| start + i);
    let mut inner = &line[start..end];
    if end < line.len()
        && let Some(space) = inner.rfind(' ').filter(|s| start + s > at)
    {
        inner = &inner[..space];
    }
    let (left, right) = (if start > 0 { "…" } else { "" }, if start + inner.len() < line.len() { "…" } else { "" });
    format!("{left}{inner}{right}")
}

// What is kept between searches

/// The words of each page and the text on each canvas, so that a search does
/// not read every file again.
#[derive(Default)]
pub struct Index {
    words: Words,
    pages: HashMap<Id, PageWords>,
    boards: HashMap<Id, BoardText>,
    /// Pages to read, as of this generation of the pages.
    missing: Vec<Id>,
    listed: Option<u64>,
}

struct PageWords {
    version: (u64, Timestamp),
    words: Box<[u32]>,
    marks: Marks,
    /// Some words were too long to keep.
    cut: bool,
}

struct BoardText {
    version: (u64, Timestamp),
    ids: Vec<Id>,
    texts: Vec<String>,
    folded: Lines,
    /// The text on connectors.
    labels: String,
}

impl Index {
    fn learn_pages(&mut self, ws: &mut Workspace, until: Instant) -> bool {
        if self.listed != Some(ws.pages.generation()) {
            self.listed = Some(ws.pages.generation());
            self.pages.retain(|id, _| ws.pages.get(id).is_some());
            let is_known = |p: &&Page| self.pages.get(&p.id).is_some_and(|known| known.version == (p.rev, p.updated));
            self.missing = ws.pages.iter().filter(|p| !is_known(p)).map(|p| p.id.clone()).collect();
        }
        while let Some(id) = self.missing.last() {
            if Instant::now() >= until {
                return false;
            }
            let body = ws.pages.body(id);
            if let Some(id) = self.missing.pop()
                && let Some(body) = body
                && let Some(page) = ws.pages.get(&id)
            {
                let words = self.words.of(&body, (page.rev, page.updated));
                self.pages.insert(id, words);
            }
        }
        true
    }

    fn learn_boards(&mut self, ws: &mut Workspace, until: Option<Instant>) -> bool {
        self.boards.retain(|id, _| ws.boards.summary(id).is_some());
        let versions: Vec<(Id, (u64, Timestamp))> = ws
            .boards
            .list()
            .into_iter()
            .map(|s| ws.boards.get(&s.info.id).map_or(&s.info, Board::info))
            .map(|info| (info.id.clone(), (info.rev, info.updated)))
            .collect();
        for (id, version) in versions {
            if self.boards.get(&id).is_some_and(|known| known.version == version) {
                continue;
            }
            if until.is_some_and(|until| Instant::now() >= until) {
                return false;
            }
            let read = ws.boards.peek(&id, |board| BoardText::of(board, version));
            let empty = || BoardText::of(&Board::new(crate::canvas::Info::new("")), version);
            self.boards.insert(id, read.unwrap_or_else(|_| empty()));
        }
        true
    }
}

impl BoardText {
    fn of(board: &Board, version: (u64, Timestamp)) -> Self {
        let mut this =
            Self { version, ids: Vec::new(), texts: Vec::new(), folded: Lines::default(), labels: String::new() };
        for node in board.nodes().filter(|n| !matches!(n.kind, Kind::Ink { .. })) {
            let text = node.all_text().trim().to_string();
            if !text.is_empty() && this.folded.push(&fold(&text)) {
                this.ids.push(node.id.clone());
                this.texts.push(text);
            }
        }
        let mut labels: Vec<_> = board.edges().filter(|e| !e.label.trim().is_empty()).collect();
        labels.sort_by(|a, b| a.id.cmp(&b.id));
        this.labels = labels.into_iter().map(|e| e.label.as_str()).collect::<Vec<_>>().join("\n");
        this
    }
}

/// Folded texts one after the other, so that one pass finds a word in all.
#[derive(Default)]
struct Lines {
    text: String,
    starts: Vec<u32>,
}

impl Lines {
    /// Returns false when it is full.
    fn push(&mut self, line: &str) -> bool {
        let Ok(start) = u32::try_from(self.text.len()) else { return false };
        self.starts.push(start);
        self.text.push_str(line);
        self.text.push('\n');
        true
    }

    fn line(&self, at: u32) -> Option<&str> {
        let start = *self.starts.get(at as usize)? as usize;
        let end = self.starts.get(at as usize + 1).map_or(self.text.len(), |e| *e as usize);
        Some(&self.text[start..end - 1])
    }

    /// How a word fits each line.
    fn fits(&self, word: &str) -> Vec<Fit> {
        let mut out = vec![Fit::Missing; self.starts.len()];
        let mut line = 0;
        for (at, _) in self.text.match_indices(word) {
            while self.starts.get(line + 1).is_some_and(|next| *next as usize <= at) {
                line += 1;
            }
            out[line] = out[line].max(fit_at(&self.text, word, at));
        }
        out
    }
}

/// Every different word of all pages, once.
#[derive(Default)]
struct Words {
    all: Lines,
    by_hash: HashMap<u64, u32, BuildHasherDefault<AsIs>>,
    /// The last page that had the word, to list it once per page.
    seen: Vec<u32>,
    page: u32,
    buffer: String,
}

const LONGEST_WORD: usize = 64;

impl Words {
    fn of(&mut self, body: &str, version: (u64, Timestamp)) -> PageWords {
        self.page = self.page.wrapping_add(1);
        let mut buffer = std::mem::take(&mut self.buffer);
        fold_into(body, &mut buffer);
        let (mut out, mut marks, mut cut) = (Vec::new(), Marks::default(), false);
        for mut word in pieces(&buffer) {
            if marks.take(word) {
                continue;
            }
            // Long runs of plain letters are codes, not words of a language
            // that is written without spaces.
            if word.len() > LONGEST_WORD && word.is_ascii() {
                word = &word[..LONGEST_WORD];
                cut = true;
            }
            match self.number(word) {
                Some(n) if self.seen[n as usize] != self.page => {
                    self.seen[n as usize] = self.page;
                    out.push(n);
                }
                Some(_) => {}
                None => cut = true,
            }
        }
        self.buffer = buffer;
        PageWords { version, words: out.into(), marks, cut }
    }

    fn number(&mut self, word: &str) -> Option<u32> {
        let mut hash = crate::fsx::fnv1a(word.as_bytes());
        while let Some(n) = self.by_hash.get(&hash) {
            if self.all.line(*n) == Some(word) {
                return Some(*n);
            }
            hash = hash.wrapping_add(1);
        }
        let n = u32::try_from(self.seen.len()).ok()?;
        if !self.all.push(word) {
            return None;
        }
        self.by_hash.insert(hash, n);
        self.seen.push(self.page.wrapping_sub(1));
        Some(n)
    }
}

/// The keys are hashes already.
#[derive(Default)]
struct AsIs(u64);

impl Hasher for AsIs {
    fn write(&mut self, bytes: &[u8]) {
        self.0 = crate::fsx::fnv1a(bytes);
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// One word of the query against the kept words.
struct Lookup<'a> {
    word: &'a Word,
    /// For each piece of it, how it fits each kept word.
    fits: Vec<Vec<Fit>>,
}

impl<'a> Lookup<'a> {
    fn new(word: &'a Word, words: &Words) -> Self {
        Self { word, fits: word.pieces.iter().map(|(piece, _)| words.all.fits(piece)).collect() }
    }

    /// The best place in a page and whether that is certain.
    fn find(&self, page: &PageWords) -> (Fit, bool) {
        if !page.marks.has(self.word.marks) {
            return (Fit::Missing, true);
        }
        let mut lowest = Fit::Whole;
        for (fits, (_, needed)) in self.fits.iter().zip(&self.word.pieces) {
            let mut best = Fit::Missing;
            for word in &page.words {
                best = best.max(fits.get(*word as usize).copied().unwrap_or_default());
                if best == Fit::Whole {
                    break;
                }
            }
            if best < *needed {
                return if page.cut { (Fit::Whole, false) } else { (Fit::Missing, true) };
            }
            lowest = lowest.min(best);
        }
        if self.word.is_single { (lowest, true) } else { (Fit::Whole, false) }
    }

    /// Whether a word of a page starts like this, or nothing when only its text can tell.
    fn is_in(&self, page: &PageWords) -> Option<bool> {
        match self.find(page) {
            (Fit::Inside, true) if page.cut => None,
            (place, true) => Some(place >= Fit::Start),
            (_, false) => None,
        }
    }
}

// Titles

/// Fast fuzzy match on titles only, for the command palette. Without a query
/// it gives what was changed last, except finished tasks and archived projects.
pub fn titles(ws: &Workspace, query: &str, limit: usize) -> Vec<Hit> {
    titles_at(ws, query, limit, crate::time::now())
}

fn titles_at(ws: &Workspace, query: &str, limit: usize, now: Timestamp) -> Vec<Hit> {
    let words: Vec<Pattern> = query.split_whitespace().map(Pattern::new).filter(|w| !w.0.is_empty()).collect();
    let whole = Pattern::new(query);
    let mut found: Vec<(Candidate, &str, Vec<Range<usize>>)> = Vec::new();
    let mut add = |kind: RefKind, id: &Id, title, updated: Timestamp, away: bool| {
        let (points, marks) = if whole.0.is_empty() {
            if away {
                return;
            }
            (0, Vec::new())
        } else {
            let Some(found) = whole.find(title).or_else(|| find_each(&words, title)) else { return };
            found
        };
        let score = points + freshness(updated, now) - if away { PUT_AWAY / 2 } else { 0 };
        found.push((Candidate::new(score, updated, Ref::new(kind, id.clone())), title, marks));
    };
    for page in ws.pages.iter() {
        add(page.shelf.kind(), &page.id, &page.title, page.updated, false);
    }
    for task in ws.tasks.items() {
        add(RefKind::Task, &task.id, &task.title, task.updated, task.is_done());
    }
    for event in ws.events.items() {
        add(RefKind::Event, &event.id, &event.title, event.updated, false);
    }
    for project in ws.projects.items() {
        add(RefKind::Project, &project.id, &project.name, project.updated, project.archived);
    }
    for summary in ws.boards.list() {
        let info = ws.boards.get(&summary.info.id).map_or(&summary.info, Board::info);
        add(RefKind::Canvas, &info.id, &info.title, info.updated, false);
    }
    found.sort_by(|a, b| {
        let by_age = || b.0.updated.cmp(&a.0.updated).then_with(|| b.0.target.cmp(&a.0.target));
        if whole.0.is_empty() { by_age() } else { b.0.score.cmp(&a.0.score).then_with(by_age) }
    });
    found.truncate(limit);
    found
        .into_iter()
        .map(|(found, title, title_marks)| Hit {
            target: found.target.0,
            node: None,
            title: title.into(),
            title_marks,
            snippet: String::new(),
            snippet_marks: Vec::new(),
            score: found.score,
        })
        .collect()
}

/// Scores `text` for typed letters in order, with the matched byte ranges.
/// Starts of words and runs of letters count more, gaps count less.
pub fn fuzzy(query: &str, text: &str) -> Option<(i32, Vec<Range<usize>>)> {
    Pattern::new(query).find(text)
}

/// Words in another order than in the title, which is worth less.
fn find_each(words: &[Pattern], title: &str) -> Option<(i32, Vec<Range<usize>>)> {
    let (mut points, mut marks) = (-(words.len() as i32) * LETTER, Vec::new());
    for word in words {
        let (more, place) = word.find(title)?;
        points += more;
        marks.extend(place);
    }
    Some((points, join_ranges(marks)))
}

/// Typed letters, folded and without spaces.
struct Pattern(Vec<char>);

const LETTER: i32 = 16;
const WORD_START: i32 = 12;
const RUN: i32 = 10;
const FIRST_LETTER: i32 = 6;
/// More than an old title loses against a new one.
const ALL_LETTERS: i32 = 14;
const LONGEST_TITLE: usize = 256;

impl Pattern {
    fn new(text: &str) -> Self {
        let mut letters = Vec::new();
        fold_each(text, |c, _| {
            if c != ' ' && letters.len() < 64 {
                letters.push(c);
            }
        });
        Self(letters)
    }

    fn is_in(&self, text: &str) -> bool {
        let mut rest = self.0.iter();
        let mut next = rest.next();
        fold_each(text, |c, _| {
            if next == Some(&c) {
                next = rest.next();
            }
        });
        next.is_none()
    }

    fn find(&self, text: &str) -> Option<(i32, Vec<Range<usize>>)> {
        if self.0.is_empty() || !self.is_in(text) {
            return None;
        }
        let mut letters: Vec<(char, usize)> = Vec::with_capacity(text.len());
        fold_each(text, |c, at| letters.push((c, at)));
        letters.truncate(LONGEST_TITLE);
        let width = letters.len();
        let bonus: Vec<i32> = (0..width)
            .map(|i| match i.checked_sub(1).map(|before| letters[before].0) {
                None => WORD_START + FIRST_LETTER,
                Some(before) if !before.is_alphanumeric() => WORD_START,
                Some(_) => 0,
            })
            .collect();
        // `best[i]` is the most that the letters so far can get when the last
        // of them is at `i`, and `from` tells where the one before it was.
        let mut best: Vec<Option<i32>> = Vec::new();
        let mut from: Vec<usize> = Vec::with_capacity(width * self.0.len());
        for (row, wanted) in self.0.iter().enumerate() {
            let mut next = vec![None; width];
            let mut far: Option<(i32, usize)> = None;
            for i in 0..width {
                let near = i.checked_sub(1).and_then(|b| Some((*best.get(b)?.as_ref()? + RUN, b)));
                let before = if row == 0 { Some((-(i.min(8) as i32), i)) } else { near.max(far) };
                if letters[i].0 == *wanted
                    && let Some((points, at)) = before
                {
                    next[i] = Some(points + LETTER + bonus[i]);
                    from.push(at);
                } else {
                    from.push(i);
                }
                far = far.map(|(points, at)| (points - 1, at));
                far = far.max(i.checked_sub(1).and_then(|b| Some((*best.get(b)?.as_ref()? - 3, b))));
            }
            best = next;
        }
        let (points, mut at) = best
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((*p.as_ref()?, Reverse(i))))
            .max()
            .map(|(p, i)| (p, i.0))?;
        let mut marks = Vec::with_capacity(self.0.len());
        for row in (0..self.0.len()).rev() {
            let start = letters[at].1;
            let next = letters.get(at + 1).map_or(text.len(), |l| l.1);
            let one = text[start..].chars().next().map_or(0, char::len_utf8);
            marks.push(start..next.min(text.len()).max(start + one));
            at = from[row * width + at];
        }
        let extra = (width - self.0.len().min(width)).min(64) as i32 / 8;
        let is_all = letters.iter().filter(|l| l.0 != ' ').count() == self.0.len();
        Some((points - extra + if is_all { ALL_LETTERS } else { 0 }, join_ranges(marks)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Actor;
    use crate::canvas::{Edge, End, Info, Node};
    use crate::fsx::scratch;
    use crate::pages::Shelf;
    use crate::projects::Tint;
    use crate::store::Writer;
    use crate::tasks::{Subtask, Task};

    fn open(name: &str) -> Workspace {
        Workspace::open(&scratch(name), Writer::inline()).unwrap()
    }

    fn note(ws: &mut Workspace, title: &str, body: &str) -> Id {
        ws.pages.create(Shelf::Notes, "", title, body)
    }

    fn titles_of(ws: &mut Workspace, query: &str) -> Vec<String> {
        search(ws, query, 50).into_iter().map(|h| h.title).collect()
    }

    fn marked<'a>(text: &'a str, marks: &[Range<usize>]) -> Vec<&'a str> {
        marks.iter().map(|r| &text[r.clone()]).collect()
    }

    fn board(ws: &mut Workspace, title: &str, texts: &[&str]) -> (Id, Vec<Id>) {
        let canvas = ws.boards.create(Info::new(title));
        let mut draft = ws.boards.get_mut(&canvas).unwrap().edit(Actor::Human, "Add");
        let nodes =
            texts.iter().map(|t| draft.put(Node::new(Kind::Sticky { text: t.to_string() }, 0.0, 0.0))).collect();
        draft.commit().unwrap();
        (canvas, nodes)
    }

    #[test]
    fn all_words_must_match_in_any_order_and_place() {
        let mut ws = open("search-words");
        note(&mut ws, "Shopping", "Milk and oat bread #home");
        note(&mut ws, "Trip", "Buy bread for the trip");
        assert_eq!(titles_of(&mut ws, "bread milk"), ["Shopping"]);
        assert_eq!(titles_of(&mut ws, "OATS"), [""; 0]);
        assert_eq!(titles_of(&mut ws, "home shop oat"), ["Shopping"]);
        assert_eq!(titles_of(&mut ws, "bread").len(), 2);
        assert_eq!(titles_of(&mut ws, "bread, (milk)!"), ["Shopping"]);
        assert!(titles_of(&mut ws, "  ").is_empty());
        assert!(search(&mut ws, "bread", 0).is_empty());
        assert_eq!(search(&mut ws, "bread", 1).len(), 1);
    }

    #[test]
    fn accents_and_case_do_not_matter_and_marks_fit_the_original() {
        let mut ws = open("search-accents");
        note(&mut ws, "Le CAFÉ", "Un cafe\u{301}! Straße, Ærø, Việt Nam, İzmir und 日本語テキスト 🎉 fin");
        for (query, in_text) in [
            ("cafe", "cafe\u{301}"),
            ("strasse", "Straße"),
            ("stras", "Straß"),
            ("aero", "Ærø"),
            ("viet", "Việt"),
            ("izmir", "İzmir"),
            ("本語", "本語"),
            ("🎉", "🎉"),
        ] {
            let hit = search(&mut ws, query, 5).pop().unwrap_or_else(|| panic!("{query}"));
            assert_eq!(marked(&hit.snippet, &hit.snippet_marks), [in_text], "{query}");
        }
        let hit = &search(&mut ws, "café", 5)[0];
        assert_eq!(marked(&hit.title, &hit.title_marks), ["CAFÉ"]);
        assert_eq!(marks("ÅÅ åb", &[Word::new("a").unwrap()]), [0..2, 5..7]);
    }

    #[test]
    fn marks_are_always_whole_characters() {
        let pieces = [
            "a", "É", "e\u{301}", "ß", "Æ", " ", "\n", "  b", "\u{a0}", "日", "İ", "ﬃ", "🎉", "Σ", "й", "-", "ə",
            "\u{301}", "ớ",
        ];
        let mut seed = 7u64;
        let mut pick = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..3000 {
            let text: String = (0..pick(12)).map(|_| pieces[pick(pieces.len())]).collect();
            let query: String = (0..1 + pick(3)).map(|_| pieces[pick(pieces.len())]).collect();
            let words: Vec<Word> = Word::new(&query).into_iter().collect();
            let found = marks(&text, &words);
            assert_eq!(
                found.is_empty(),
                words.is_empty() || !fold(&text).contains(&words[0].text),
                "{text:?} {query:?}"
            );
            let mut slow = String::new();
            fold_each(&text, |c, _| slow.push(c));
            assert_eq!(fold(&text), slow, "{text:?}");
            let fuzzy = fuzzy(&query, &text).map(|f| f.1).unwrap_or_default();
            for range in found.iter().chain(&fuzzy) {
                assert!(!text[range.clone()].is_empty(), "{text:?} {query:?}");
            }
            assert!(found.windows(2).chain(fuzzy.windows(2)).all(|w| w[0].end < w[1].start));
        }
    }

    #[test]
    fn better_places_come_first() {
        let mut ws = open("search-rank");
        note(&mut ws, "Inside text", "a replanting day");
        note(&mut ws, "Start in text", "planting day");
        note(&mut ws, "Word in text", "the plan is good");
        let tagged = note(&mut ws, "Tagged", "x");
        ws.pages.edit(&tagged, |p| p.tags = vec!["plan".into()]);
        note(&mut ws, "Replanted", "x");
        note(&mut ws, "Planting", "x");
        note(&mut ws, "The plan", "x");
        note(&mut ws, "Plan for May", "x");
        note(&mut ws, "Plan", "x");
        assert_eq!(
            titles_of(&mut ws, "plan"),
            [
                "Plan",
                "Plan for May",
                "The plan",
                "Planting",
                "Tagged",
                "Replanted",
                "Word in text",
                "Start in text",
                "Inside text"
            ]
        );
    }

    #[test]
    fn words_that_stand_together_in_a_title_come_first() {
        let mut ws = open("search-together");
        for title in ["A plan for the project", "My project plan", "The plan of a project"] {
            note(&mut ws, title, "");
        }
        assert_eq!(titles_of(&mut ws, "project plan")[0], "My project plan");
    }

    #[test]
    fn new_things_rise_and_finished_ones_sink() {
        let mut ws = open("search-age");
        let now = crate::time::now();
        let done = Task { done: Some(now), ..Task::new("Call Ada") };
        ws.put("Add", done);
        ws.put("Add", Task::new("Call Ada again"));
        ws.put("Add", Project { archived: true, ..Project::new("Call centre", Tint::Red) });
        ws.put("Add", Project::new("Call list", Tint::Red));
        let mut found = titles_of(&mut ws, "call").split_off(2);
        found.sort();
        assert_eq!(found, ["Call Ada", "Call centre"]);
        let ago = |days: i64| Timestamp::from_second(now.as_second() - days * 86_400).unwrap();
        let ages: Vec<i32> = [0, 1, 7, 30, 400, 100_000].map(|days| freshness(ago(days), now)).into();
        assert_eq!(ages, [12, 11, 9, 7, 3, 0]);
        assert_eq!(freshness(now, ago(5)), 12);
    }

    #[test]
    fn operators_narrow_and_list() {
        let mut ws = open("search-operators");
        let project = ws.put("Add", Project::new("Big Launch", Tint::Blue));
        let other = ws.put("Add", Project { archived: true, ..Project::new("Old", Tint::Blue) });
        let in_project = Some(project.clone());
        ws.put("Add", Task { project: in_project.clone(), tags: vec!["Idea".into()], ..Task::new("Write") });
        ws.put("Add", Task { done: Some(crate::time::now()), ..Task::new("Write more") });
        let a = note(&mut ws, "Write a letter", "about #work/deep");
        let b = note(&mut ws, "Letters", "#ideas");
        ws.pages.edit(&a, |p| p.project = Some(other));
        ws.pages.edit(&b, |p| p.pinned = true);
        ws.pages.create(Shelf::Documents, "", "Write a book", "");
        for (title, state) in [("Paint", State::Doing), ("Post", State::Waiting)] {
            let mut task = Task::new(title);
            task.set_state(state);
            ws.put("Add", task.clone());
            ws.put("Add", Task { id: Id::new("t"), done: Some(crate::time::now()), ..task });
        }
        let mut sail = Task::new("Sail");
        sail.set_someday(true);
        ws.put("Add", sail);
        let mut find = |query: &str| {
            let mut out = titles_of(&mut ws, query);
            out.sort();
            out
        };
        assert_eq!(find("type:task write"), ["Write", "Write more"]);
        assert_eq!(find("Type:doc"), ["Write a book"]);
        assert_eq!(find("type:note type:document write"), ["Write a book", "Write a letter"]);
        assert_eq!(find("is:done"), ["Paint", "Post", "Write more"]);
        assert_eq!(find("is:open"), ["Paint", "Post", "Sail", "Write"]);
        assert_eq!((find("is:doing"), find("is:waiting")), (vec!["Paint".into()], vec!["Post".into()]));
        assert_eq!(find("is:someday"), ["Sail"]);
        assert_eq!(find("is:pinned"), ["Letters"]);
        assert_eq!(find("is:archived"), ["Old"]);
        assert_eq!(find("#idea"), ["Write"]);
        assert_eq!(find("tag:IDEAS"), ["Letters"]);
        assert_eq!(find("#work"), ["Write a letter"]);
        assert_eq!(find("tag:work tag:idea"), [""; 0]);
        assert_eq!(find("project:launch"), ["Big Launch", "Write"]);
        assert_eq!(find("project:\"big l\" type:task"), ["Write"]);
        assert_eq!(find("project:nothing"), [""; 0]);
        assert_eq!(find("type:"), [""; 0]);
        assert_eq!(find("letter #"), ["Letters", "Write a letter"]);
        assert_eq!(find("is:strange"), [""; 0]);
    }

    #[test]
    fn a_word_with_a_dash_in_front_is_left_out() {
        let mut ws = open("search-without");
        let project = ws.put("Add", Project::new("Garden", Tint::Green));
        for title in ["Order seeds", "Water ferns", "Reseeding"] {
            ws.put("Add", Task { project: Some(project.clone()), ..Task::new(title) });
        }
        note(&mut ws, "Spring", "a big sale, water, --release");
        note(&mut ws, "Spring draft", "water");
        note(&mut ws, "Autumn", "spring sale #draft/old water");
        let mut find = |query: &str| {
            let mut out = titles_of(&mut ws, query);
            out.sort();
            out
        };
        assert_eq!(find("project:garden type:task -seed"), ["Reseeding", "Water ferns"]);
        assert_eq!(find("water -ferns -draft"), ["Spring"]);
        assert_eq!(find("water -#draft -ferns"), ["Spring"]);
        assert_eq!(find("spring -\"spring sale\""), ["Spring", "Spring draft"]);
        assert_eq!(find("-water -garden type:note"), [""; 0]);
        assert_eq!(find("-water type:task"), ["Order seeds", "Reseeding"]);
        assert_eq!(find("--release"), ["Spring"]);
        assert_eq!(find("water -"), ["Autumn", "Spring", "Spring draft", "Water ferns"]);
    }

    #[test]
    fn a_canvas_object_with_an_unwanted_word_is_left_out() {
        let mut ws = open("search-without-canvas");
        board(&mut ws, "Ideas", &["blue sky", "blue sea"]);
        board(&mut ws, "Colors", &["red"]);
        let found = |ws: &mut Workspace, query| search(ws, query, 9).into_iter().map(|h| h.snippet).collect::<Vec<_>>();
        assert_eq!(found(&mut ws, "blue -sea"), ["blue sky"]);
        assert_eq!(found(&mut ws, "blue -ideas"), [""; 0]);
        assert_eq!(titles_of(&mut ws, "type:canvas -sea"), ["Colors"]);
    }

    #[test]
    fn phrases_stay_together_also_over_a_line_end() {
        let mut ws = open("search-phrase");
        note(&mut ws, "One", "- the blue\n  house by the sea");
        note(&mut ws, "Two", "a house, blue");
        assert_eq!(titles_of(&mut ws, "\"blue house\""), ["One"]);
        assert_eq!(titles_of(&mut ws, "blue house").len(), 2);
        assert_eq!(titles_of(&mut ws, "\u{201c}BLUE house\u{201d} sea"), ["One"]);
        assert_eq!(titles_of(&mut ws, "\"blue hou"), ["One"]);
        let hit = &search(&mut ws, "\"blue house\"", 5)[0];
        assert_eq!(marked(&hit.snippet, &hit.snippet_marks), ["blue house"]);
        assert_eq!(titles_of(&mut ws, "\"type:task\""), [""; 0]);
    }

    #[test]
    fn symbols_and_numbers_are_found() {
        let mut ws = open("search-symbols");
        note(&mut ws, "Code", "Learn C++ and foo_bar at 10:30, see https://example.com/a-b?x=1 don\u{2019}t");
        for query in
            ["c++", "foo_bar", "bar", "10:30", "https://example.com/a-b", "a-b?x", "don't", "example.com", "=1"]
        {
            assert_eq!(titles_of(&mut ws, query), ["Code"], "{query}");
        }
        assert_eq!(titles_of(&mut ws, "c#"), [""; 0]);
    }

    #[test]
    fn dashes_and_what_is_invisible_do_not_hide_a_match() {
        let mut ws = open("search-dashes");
        note(&mut ws, "Q1 – plan", "Budget & team 2020–2021, co\u{ad}operate \u{200b}soon 🎉");
        for query in ["Q1 - plan", "q1 — plan", "budget / team", "2020-2021", "cooperate", "soon", "plan 🎉", "&"] {
            assert_eq!(titles_of(&mut ws, query), ["Q1 – plan"], "{query}");
        }
        assert_eq!(titles_of(&mut ws, "plan 🎈"), [""; 0]);
        let hit = &search(&mut ws, "cooperate", 5)[0];
        assert_eq!(marked(&hit.snippet, &hit.snippet_marks), ["co\u{ad}operate"]);
    }

    #[test]
    fn records_are_searched_with_all_their_text() {
        let mut ws = open("search-records");
        let steps = vec![Subtask::new("Order the marquee")];
        ws.put("Add", Task { description: "for *June*".into(), subtasks: steps, ..Task::new("Wedding") });
        let day = jiff::civil::date(2027, 1, 5);
        let mut event = crate::calendar::Event::new("Dinner", crate::calendar::When::Day { first: day, last: day });
        event.location = "Harbour".into();
        ws.put("Add", event);
        ws.put("Add", Project { description: "All of the harbour".into(), ..Project::new("Boats", Tint::Teal) });
        let hit = search(&mut ws, "marquee june", 5).remove(0);
        assert_eq!((hit.target.kind, hit.snippet.as_str()), (RefKind::Task, "for June Order the marquee"));
        let mut found = titles_of(&mut ws, "harbour");
        found.sort();
        assert_eq!(found, ["Boats", "Dinner"]);
    }

    #[test]
    fn text_on_canvases_is_found_without_opening_them() {
        let dir = scratch("search-canvas");
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        let (canvas, nodes) = board(&mut ws, "Launch", &["Call **Ada** about the venue", "Budget"]);
        ws.save();
        let mut draft = ws.boards.get_mut(&canvas).unwrap().edit(Actor::Human, "Connect");
        draft.put_edge(Edge {
            label: "depends on".into(),
            ..Edge::new(End::on(nodes[0].clone()), End::on(nodes[1].clone()))
        });
        draft.update(&nodes[1], |n| n.kind = Kind::Sticky { text: "Money".into() });
        draft.commit().unwrap();
        ws.save_and_wait().unwrap();
        std::fs::copy(dir.join("canvases").join(canvas.as_str()).join("journal.log"), dir.join("journal")).unwrap();
        assert!(std::fs::metadata(dir.join("journal")).unwrap().len() > 0);
        drop(ws);
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        let hit = search(&mut ws, "venue launch", 5).remove(0);
        assert_eq!((hit.target.id.clone(), hit.node.clone()), (canvas.clone(), Some(nodes[0].clone())));
        assert_eq!((hit.title.as_str(), hit.snippet.as_str()), ("Launch", "Call Ada about the venue"));
        assert_eq!(marked(&hit.snippet, &hit.snippet_marks), ["venue"]);
        assert_eq!(search(&mut ws, "money", 5)[0].node, Some(nodes[1].clone()));
        assert!(search(&mut ws, "budget", 5).is_empty());
        let label = search(&mut ws, "depends", 5).remove(0);
        assert_eq!((label.node, label.snippet.as_str()), (None, "depends on"));
        assert_eq!(search(&mut ws, "launch", 5).len(), 1);
        assert_eq!(ws.boards.open_boards().count(), 0);

        let board = ws.boards.open(&canvas, &mut Vec::new()).unwrap();
        let mut draft = board.edit(Actor::Human, "Edit");
        draft.update(&nodes[1], |n| n.kind = Kind::Sticky { text: "Funding".into() });
        draft.commit().unwrap();
        assert_eq!(search(&mut ws, "funding", 5)[0].node, Some(nodes[1].clone()));
        ws.boards.close(&canvas, &ws.writer);
        assert_eq!(search(&mut ws, "fund", 5).len(), 1);
        ws.remove(&[Ref::new(RefKind::Canvas, canvas)]);
        assert!(search(&mut ws, "fund", 5).is_empty());
    }

    #[test]
    fn searching_a_damaged_canvas_writes_nothing() {
        let dir = scratch("search-damaged");
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        let (canvas, _) = board(&mut ws, "Launch", &["venue", "budget"]);
        ws.save_and_wait().unwrap();
        drop(ws);
        let place = dir.join("canvases").join(canvas.as_str());
        let whole = std::fs::read_to_string(place.join("canvas.json")).unwrap();
        std::fs::write(place.join("journal.log"), "cut off").unwrap();
        let one_bad = whole.replacen("\"w\":", "\"w\":\"wide\",\"was\":", 1);
        for (text, found) in [(whole.as_str(), 2), (one_bad.as_str(), 1), ("", 0)] {
            std::fs::write(place.join("canvas.json"), text).unwrap();
            let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
            let count = search(&mut ws, "venue", 5).len() + search(&mut ws, "budget", 5).len();
            assert_eq!((count, ws.notices.len()), (found, 0), "{text}");
            assert_eq!(std::fs::read_dir(&place).unwrap().count(), 3);
        }
        std::fs::write(crate::store::previous(&place.join("canvas.json")), &whole).unwrap();
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        assert_eq!(search(&mut ws, "venue", 5).len(), 1);
    }

    #[test]
    fn one_busy_canvas_does_not_fill_the_results() {
        let mut ws = open("search-busy");
        board(&mut ws, "Ideas", &["an idea"; 40]);
        let old = note(&mut ws, "Other", "one more idea");
        let hits = search(&mut ws, "idea", 50);
        assert_eq!(hits.iter().filter(|h| h.node.is_some()).count(), OBJECTS_PER_CANVAS);
        assert!(hits.iter().any(|h| h.target.id == old));
    }

    #[test]
    fn results_do_not_depend_on_what_is_already_known() {
        let mut ws = open("search-index");
        let words = "alpha Beta gamma alphabet beta-max 日本語 x ganz groß abc C++ a+ +a R&D 🎉 x_y (x) — 10:30 co\u{ad}op हिन्दी";
        let words: Vec<&str> = words.split(' ').collect();
        let mut seed = 3usize;
        let mut pick = |n: usize| {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345) % 2147483648;
            (seed >> 8) % n
        };
        for i in 0..60 {
            let mut body: Vec<&str> = (0..pick(8)).map(|_| words[pick(words.len())]).collect();
            let code = "abc0123456789".repeat(9);
            if pick(6) == 0 {
                body.push(&code);
            }
            note(
                &mut ws,
                &format!("{} {i}", words[pick(words.len())]),
                &body.join(if pick(2) == 0 { " " } else { "\n" }),
            );
        }
        let now = crate::time::now();
        let more = "a|bet gam|\"alpha beta\"|本|gross|9abc0|zzz|lpha x|-|c+|+|++|&d|0:3";
        let mut queries: Vec<String> = words.iter().copied().chain(more.split('|')).map(String::from).collect();
        queries.extend((0..60).map(|_| format!("\"{} {}\"", words[pick(words.len())], words[pick(words.len())])));
        let unwanted = "alp|alpha|max|lpha|abc0|9abc0|\"beta gamma\"|gross|x_|10:30";
        queries.extend(unwanted.split('|').flat_map(|w| [format!("-{w}"), format!("a -{w}")]));
        let mut found = 0;
        for query in &queries {
            ws.index = Index::default();
            let cold = search_at(&mut ws, query, 100, now, Duration::ZERO);
            let short = search_at(&mut ws, query, 7, now, Duration::ZERO);
            assert!(prepare(&mut ws, Duration::from_secs(20)));
            assert_eq!(search_at(&mut ws, query, 100, now, Duration::ZERO), cold, "{query}");
            assert_eq!(short, cold[..cold.len().min(7)], "{query}");
            found += usize::from(!cold.is_empty());
        }
        assert!(found > 50, "{found}");
    }

    #[test]
    fn changes_are_found_at_once_and_deleted_pages_are_not() {
        let mut ws = open("search-changes");
        let id = note(&mut ws, "Note", "first");
        assert!(prepare(&mut ws, Duration::from_secs(20)));
        ws.pages.set_body(&id, "second", crate::history::Author::You);
        assert_eq!((titles_of(&mut ws, "first").len(), titles_of(&mut ws, "second").len()), (0, 1));
        ws.remove(&[Ref::new(RefKind::Note, id)]);
        assert!(titles_of(&mut ws, "second").is_empty());
        assert!(prepare(&mut ws, Duration::ZERO) && ws.index.pages.is_empty());
    }

    #[test]
    fn a_snippet_is_one_line_around_the_match() {
        let words = |q: &str| Query::parse(q, &[]).words;
        let long =
            format!("# Title\n\n{} the *needle* is [here](http://x.y) {}", "hay ".repeat(80), "straw ".repeat(80));
        let found = snippet(&long, "Title", &words("needle"));
        assert!(
            found.starts_with('…') && found.ends_with('…') && found.contains("the needle is here straw"),
            "{found}"
        );
        assert!((80..=SNIPPET + 2).contains(&found.chars().count()), "{found}");
        assert_eq!(snippet("# Title\n\ntext", "Title", &words("title")), "");
        assert_eq!(snippet("a\n\n- [ ] milk\n- eggs\n", "", &words("milk")), "milk eggs");
        assert_eq!(snippet("see [this](http://x.y/venue)", "", &words("venue")), "see [this](http://x.y/venue)");
        assert_eq!(snippet("one apple\ntwo pears and an apple", "", &words("apple pears")), "two pears and an apple");
        assert_eq!(snippet(&"é".repeat(400), "", &words("eee")).chars().count(), SNIPPET + 1);
    }

    #[test]
    fn a_whole_title_comes_before_a_newer_longer_one() {
        let dir = scratch("search-whole-title");
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        std::fs::write(dir.join("notes/Plan.md"), "---\nupdated: 2001-01-01T00:00:00Z\n---\n").unwrap();
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        note(&mut ws, "Plan B", "");
        note(&mut ws, "Planning", "");
        assert_eq!(titles(&ws, "plan", 1)[0].title, "Plan");
        assert_eq!(titles_of(&mut ws, "plan")[0], "Plan");
    }

    #[test]
    fn typed_letters_find_titles() {
        let find = |query: &str, text: &str| fuzzy(query, text).map(|(_, m)| marked(text, &m).join("|"));
        assert_eq!(find("wr", "Weekly report").as_deref(), Some("W|r"));
        assert_eq!(find("rep", "Weekly report").as_deref(), Some("rep"));
        assert_eq!(find("cafe", "Le Café").as_deref(), Some("Café"));
        assert_eq!(find("pln", "Plan").as_deref(), Some("Pl|n"));
        assert_eq!(find("week rep", "Weekly report").as_deref(), Some("Week|rep"));
        assert_eq!(find("nalp", "Plan"), None);
        assert_eq!(find("", "Plan"), None);
        assert_eq!(find("plan", ""), None);
        let points = |query: &str, text: &str| fuzzy(query, text).unwrap().0;
        assert!(points("plan", "Plan") > points("plan", "Plan for the year"));
        assert!(points("plan", "Plan for May") > points("plan", "The plan for M"));
        assert!(points("plan", "The plan") > points("plan", "Replant it"));
        assert!(points("mn", "Meeting notes") > points("mn", "Mundane"));
        assert!(fuzzy("a", &"日".repeat(5000)).is_none());
        assert!(fuzzy(&"a".repeat(500), &"a".repeat(500)).is_some());
    }

    #[test]
    fn the_palette_lists_what_is_new_and_matches_loosely() {
        let mut ws = open("search-titles");
        assert!(titles(&ws, "", 5).is_empty());
        note(&mut ws, "Project plan", "");
        ws.put("Add", Task::new("Plan the project"));
        ws.put("Add", Task { done: Some(crate::time::now()), ..Task::new("Plan project") });
        let (canvas, _) = board(&mut ws, "Prototype", &[]);
        assert_eq!(titles(&ws, "", 10).len(), 3);
        assert!(titles(&ws, " ", 10).iter().any(|h| h.target.id == canvas && h.title_marks.is_empty()));
        let found = titles(&ws, "proj plan", 10);
        assert_eq!(found[0].title, "Project plan");
        assert_eq!(found.len(), 3);
        assert_eq!(marked(&found[1].title, &found[1].title_marks), ["Plan", "proj"]);
        assert_eq!(titles(&ws, "prt", 1)[0].title, "Prototype");
        assert_eq!(titles(&ws, "plan", 10), titles(&ws, "plan", 10));
        assert!(titles(&ws, "xyz", 10).is_empty());
    }
}
