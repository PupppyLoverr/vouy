//! What is known about every file and the film, kept ready for a search and brought up to date piece by piece.

use super::looks::{self, SLOTS};
use super::page::Page;
use super::text;
use std::collections::HashMap;
use std::sync::Arc;
use vv_core::{Content, Id, MediaItem, Project, Rate, Sequence, Track};

/// All distinct words of the project, each with a number.
#[derive(Default)]
pub(super) struct Vocabulary {
    ids: HashMap<Box<str>, u32>,
    words: Vec<(Box<str>, u32)>,
}

impl Vocabulary {
    pub fn add(&mut self, stem: &str) -> u32 {
        if let Some(id) = self.ids.get(stem) {
            return *id;
        }
        let id = self.words.len() as u32;
        self.ids.insert(stem.into(), id);
        self.words.push((stem.into(), text::letters(stem)));
        id
    }

    pub fn id(&self, stem: &str) -> Option<u32> {
        self.ids.get(stem).copied()
    }

    /// Words that agree with a wanted one, each with a mark from 0 to 1, in the order of their numbers. The beginning of
    /// a word that is still being typed counts, and so do small faults, but only when nothing is written like it.
    pub fn like(&self, want: &str, open: bool) -> Vec<(u32, f32)> {
        let own = self.id(want);
        let mut out: Vec<(u32, f32)> =
            self.words.iter().enumerate().map(|(i, w)| (i as u32, if Some(i as u32) == own { 1.0 } else { text::form(want, &w.0) })).filter(|w| w.1 > 0.0).collect();
        // Two letters begin too many words to mean one, except where words are short.
        if own.is_none() && open && want.chars().count() >= if want.is_ascii() { 3 } else { 1 } {
            let begins = |i: usize, w: &str| w.starts_with(want) && !out.iter().any(|o| o.0 == i as u32);
            let more: Vec<(u32, f32)> = self.words.iter().enumerate().filter(|(i, w)| begins(*i, &w.0)).map(|(i, _)| (i as u32, 0.75)).collect();
            out.extend(more);
        }
        if out.is_empty() {
            let mask = text::letters(want);
            // Two wrong letters change at most four of the letters that occur.
            let near = self.words.iter().enumerate().filter(|(_, w)| (w.1 ^ mask).count_ones() <= 4);
            out = near.map(|(i, w)| (i as u32, text::misspelt(want, &w.0))).filter(|w| w.1 > 0.0).collect();
        }
        out.sort_unstable_by_key(|w| w.0);
        out
    }
}

/// The words of one file under the numbers of the whole project.
pub(super) struct Paged {
    pub page: Page,
    /// Number in the project and number in the page, sorted.
    terms: Vec<(u32, u32)>,
}

impl Paged {
    /// The words of a list that this file has, under its own numbers. The list is sorted.
    pub fn meet(&self, list: &[(u32, f32)]) -> Vec<(u32, f32)> {
        if list.len() * 12 < self.terms.len() {
            let own = |l: &(u32, f32)| self.terms.binary_search_by_key(&l.0, |t| t.0).ok().map(|i| (self.terms[i].1, l.1));
            return list.iter().filter_map(own).collect();
        }
        // Hundreds of words can begin like the one that is being typed.
        let (mut out, mut i) = (vec![], 0);
        for (id, term) in &self.terms {
            while list.get(i).is_some_and(|l| l.0 < *id) {
                i += 1;
            }
            match list.get(i) {
                None => break,
                Some(l) if l.0 == *id => out.push((*term, l.1)),
                _ => {}
            }
        }
        out
    }
}

pub(super) struct File {
    pub item: Arc<MediaItem>,
    pub names: Vec<u32>,
    pub tags: Vec<u32>,
    pub bin: Vec<u32>,
    bin_name: String,
    pub page: Option<Paged>,
    pub shots: Option<Vec<[u8; SLOTS]>>,
}

impl File {
    fn waits(&self) -> bool {
        self.page.is_none() && self.item.transcript.is_some() || self.shots.is_none() && self.item.analysis.is_some()
    }
}

/// Something written in the film.
pub(super) struct Line {
    pub what: What,
    pub clip: Option<Id>,
    /// Frames of the sequence.
    pub start: i64,
    pub end: i64,
    pub ids: Vec<u32>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    Clip,
    ClipNote,
    Title,
    Caption,
    Marker,
    Note,
    Scene,
    Chapter,
}

/// A stretch of a file that the film shows.
#[derive(Clone, Copy, Debug)]
pub(super) struct Use {
    pub media: Id,
    pub clip: Id,
    /// Seconds of the file.
    pub from: f64,
    pub to: f64,
    pub start: i64,
    pub end: i64,
    pub backwards: bool,
}

struct Strip {
    track: Arc<Track>,
    /// It shows other sequences, whose words can change while the track stays as it is.
    nested: bool,
    lines: Vec<Line>,
    /// Sorted by file.
    uses: Vec<Use>,
}

pub(super) struct Reel {
    pub sequence: Arc<Sequence>,
    strips: Vec<Strip>,
    own: Vec<Line>,
}

impl Reel {
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.strips.iter().flat_map(|s| &s.lines).chain(&self.own)
    }

    /// The stretch of a file that a clip shows.
    pub fn used(&self, clip: Id) -> Option<&Use> {
        self.strips.iter().flat_map(|s| &s.uses).find(|u| u.clip == clip)
    }

    /// The first place that shows a good part of a stretch of a file, as clip, first frame and end.
    pub fn shows(&self, media: Id, from: f64, to: f64) -> Option<(Id, i64, i64)> {
        self.strips
            .iter()
            .flat_map(|s| {
                let i = s.uses.partition_point(|u| u.media < media);
                s.uses[i..].iter().take_while(move |u| u.media == media)
            })
            .filter_map(|u| {
                let (a, b) = (from.max(u.from), to.min(u.to));
                let still = u.to - u.from < 1e-6;
                if still {
                    return (from <= u.from && u.from <= to || from >= to).then_some((u.clip, u.start, u.end));
                }
                if b - a < 0.5 * (to - from).min(u.to - u.from).min(4.0) || b <= a {
                    return None;
                }
                let (mut x, mut y) = ((a - u.from) / (u.to - u.from), (b - u.from) / (u.to - u.from));
                if u.backwards {
                    (x, y) = (1.0 - y, 1.0 - x);
                }
                let long = (u.end - u.start) as f64;
                let first = u.start + (x * long).round() as i64;
                Some((u.clip, first.min(u.end - 1), (u.start + (y * long).round() as i64).clamp(first + 1, u.end.max(first + 1))))
            })
            .min_by_key(|p| p.1)
    }
}

/// Names, tags, spoken words, looks and the film, ready to be searched with [`Index::find`].
///
/// It is told of every state of the project with [`Index::follow`], takes over at once what is small, and names the files
/// whose words or shots are still to be read. Those are read with [`Reading::of`], on any thread, and handed in with
/// [`Index::put`]. A search works all the time with what is there.
#[derive(Default)]
pub struct Index {
    pub(super) words: Vocabulary,
    pub(super) files: Vec<File>,
    pub(super) film: Vec<Reel>,
    pub(super) project: Option<Arc<Project>>,
}

/// The words and shots of one file, read for the index.
pub struct Reading {
    item: Arc<MediaItem>,
    page: Option<Page>,
    shots: Option<Vec<[u8; SLOTS]>>,
}

impl Reading {
    /// `known` is the page of the transcript when it was kept.
    pub fn of(item: &Arc<MediaItem>, known: Option<Page>) -> Reading {
        let page = item.transcript.as_ref().map(|t| known.filter(|p| p.len() == t.words.len()).unwrap_or_else(|| Page::read(t)));
        Reading { item: item.clone(), page, shots: item.analysis.as_ref().map(|a| a.shots.iter().map(looks::table).collect()) }
    }

    pub fn page(&self) -> Option<&Page> {
        self.page.as_ref()
    }
}

/// Numbers for the words of a name, also for its parts: "InterviewAnna_02" is found by "anna" and by "2".
fn name_ids(words: &mut Vocabulary, name: &str) -> Vec<u32> {
    let mut out = vec![];
    for part in name.split(['_', '-', '.', ':']).flat_map(text::split) {
        out.push(words.add(&text::stem(part)));
    }
    for part in name.split(['_', '-', '.', ':']).flat_map(text::split) {
        let small = text::name_parts(part);
        if small.len() > 1 {
            out.extend(small.iter().map(|p| words.add(&text::stem(p))));
        }
    }
    out
}

fn ids(words: &mut Vocabulary, text: &str) -> Vec<u32> {
    text::split(text).map(|w| words.add(&text::stem(w))).collect()
}

fn same<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

impl Index {
    /// Whether it already follows this state of the project.
    pub fn knows(&self, project: &Arc<Project>) -> bool {
        self.project.as_ref().is_some_and(|p| Arc::ptr_eq(p, project))
    }

    /// Takes over the project as it is now. Returns the files that are still to be read.
    pub fn follow(&mut self, project: &Arc<Project>) -> Vec<Arc<MediaItem>> {
        if !self.knows(project) {
            self.follow_files(project);
            self.follow_film(project);
            self.project = Some(project.clone());
        }
        self.waiting()
    }

    /// The files that are still to be read.
    pub fn waiting(&self) -> Vec<Arc<MediaItem>> {
        self.files.iter().filter(|f| f.waits()).map(|f| f.item.clone()).collect()
    }

    fn follow_files(&mut self, project: &Project) {
        let mut old: HashMap<Id, File> = std::mem::take(&mut self.files).into_iter().map(|f| (f.item.id, f)).collect();
        if !project.media.iter().any(|m| old.contains_key(&m.id)) {
            // Another project. Its words are other words.
            self.words = Vocabulary::default();
            self.film.clear();
        }
        let bins: HashMap<Id, &str> = project.bins.iter().map(|b| (b.id, b.name.as_str())).collect();
        self.files = Vec::with_capacity(project.media.len());
        for m in &project.media {
            let bin = m.bin.and_then(|b| bins.get(&b).copied()).unwrap_or("");
            let mut f = match old.remove(&m.id) {
                Some(f) if Arc::ptr_eq(&f.item, m) && f.bin_name == bin => {
                    self.files.push(f);
                    continue;
                }
                Some(mut f) => {
                    if !same(&f.item.transcript, &m.transcript) {
                        f.page = None;
                    }
                    if !same(&f.item.analysis, &m.analysis) {
                        f.shots = None;
                    }
                    f
                }
                None => File { item: m.clone(), names: vec![], tags: vec![], bin: vec![], bin_name: String::new(), page: None, shots: None },
            };
            f.names = name_ids(&mut self.words, &m.name);
            f.tags = m.tags.iter().flat_map(|t| name_ids(&mut self.words, t)).collect();
            f.bin = name_ids(&mut self.words, bin);
            f.bin_name = bin.to_owned();
            f.item = m.clone();
            self.files.push(f);
        }
    }

    fn follow_film(&mut self, project: &Project) {
        let same_sequences = self
            .project
            .as_ref()
            .is_some_and(|p| p.sequences.len() == project.sequences.len() && p.sequences.iter().zip(&project.sequences).all(|(a, b)| Arc::ptr_eq(a, b)));
        let same_name = |(a, b): (&Arc<MediaItem>, &Arc<MediaItem>)| Arc::ptr_eq(a, b) || a.name == b.name && a.id == b.id;
        let same_names = self
            .project
            .as_ref()
            .is_some_and(|p| p.media.len() == project.media.len() && p.media.iter().zip(&project.media).all(same_name) && p.multicams == project.multicams);
        if same_sequences && same_names && self.film.iter().map(|r| r.sequence.id).eq(film_order(project).map(|s| s.id)) {
            return;
        }
        let names: HashMap<Id, &str> = project.media.iter().map(|m| (m.id, m.name.as_str())).collect();
        let mut strips: HashMap<Id, Strip> = std::mem::take(&mut self.film).into_iter().flat_map(|r| r.strips).map(|s| (s.track.id, s)).collect();
        if !same_names {
            strips.clear();
        }
        for q in film_order(project) {
            let rate = q.settings.rate;
            let strips = q
                .tracks
                .iter()
                .map(|t| match strips.remove(&t.id) {
                    Some(s) if Arc::ptr_eq(&s.track, t) && (!s.nested || same_sequences) => s,
                    _ => strip(&mut self.words, project, &names, t, rate),
                })
                .collect();
            let mut own = vec![];
            let mut line = |what, start: i64, end: i64, text: &str| {
                if !text.trim().is_empty() {
                    own.push(Line { what, clip: None, start, end: end.max(start + 1), ids: ids(&mut self.words, text), text: text.trim().to_owned() });
                }
            };
            for m in &q.markers {
                line(What::Marker, m.frame, m.frame + m.duration, &format!("{} {}", m.name, m.note));
            }
            for n in &q.notes {
                let all = std::iter::once(n.text.as_str()).chain(n.answers.iter().map(|a| a.text.as_str())).collect::<Vec<_>>().join(" ");
                line(What::Note, n.frame, n.frame, &all);
            }
            for s in &q.scenes {
                line(What::Scene, s.start, s.end(), &format!("{} {}", s.name, s.note));
            }
            for c in &q.chapters {
                if let Some((a, b)) = q.chapter_range(c.id) {
                    line(What::Chapter, a, b, &c.name);
                }
            }
            self.film.push(Reel { sequence: q.clone(), strips, own });
        }
    }

    /// Takes over what was read, unless the file has changed since.
    pub fn put(&mut self, r: Reading) {
        let Some(f) = self.files.iter_mut().find(|f| f.item.id == r.item.id) else { return };
        if let Some(page) = r.page.filter(|_| same(&f.item.transcript, &r.item.transcript)) {
            let mut terms: Vec<(u32, u32)> = page.terms.iter().enumerate().map(|(i, t)| (self.words.add(t), i as u32)).collect();
            terms.sort_unstable();
            f.page = Some(Paged { page, terms });
        }
        if r.shots.is_some() && same(&f.item.analysis, &r.item.analysis) {
            f.shots = r.shots;
        }
    }
}

/// The open sequence first. A title is part of the film that shows it, not a film of its own.
fn film_order(project: &Project) -> impl Iterator<Item = &Arc<Sequence>> {
    let own = project.active_sequence;
    let films = move || project.sequences.iter().filter(|s| !s.title);
    films().filter(move |s| s.id == own).chain(films().filter(move |s| s.id != own))
}

fn strip(words: &mut Vocabulary, project: &Project, names: &HashMap<Id, &str>, track: &Arc<Track>, rate: Rate) -> Strip {
    let (mut lines, mut uses, mut nested) = (vec![], vec![], false);
    for c in &track.clips {
        let mut line = |what, text: &str| {
            if !text.trim().is_empty() {
                lines.push(Line { what, clip: Some(c.id), start: c.start, end: c.end(), ids: ids(words, text), text: text.trim().to_owned() });
            }
        };
        // The file it shows and how far that is shifted against the clip.
        let used = match &c.content {
            Content::Media { media } => Some((*media, 0.0)),
            Content::Multicam { multicam, angle } => project.multicam(*multicam).and_then(|m| m.angles.get(*angle)).map(|a| (a.media, a.offset)),
            _ => None,
        };
        if let Some((media, shift)) = used {
            let from = c.src_in + shift;
            uses.push(Use { media, clip: c.id, from, to: from + c.source_span(rate), start: c.start, end: c.end(), backwards: c.speed.reverse });
        }
        if let Content::Caption { words } = &c.content {
            line(What::Caption, &super::join(words.iter().map(|w| w.text.as_str())).0);
        }
        nested |= matches!(c.content, Content::Sequence { .. });
        let shown = used.and_then(|u| names.get(&u.0).copied()).unwrap_or("");
        let title = project.title_text(c);
        if let Some(t) = &title {
            line(What::Title, t);
        }
        line(What::ClipNote, &c.note);
        // A clip has the name of its file until someone gives it another.
        let bare = |n: &str| n.rsplit_once('.').map_or(n, |(a, _)| a).to_lowercase();
        let own = bare(&c.name) != bare(shown) && title.is_none_or(|t| t.trim() != c.name.trim()) && !matches!(c.content, Content::Caption { .. });
        if own {
            line(What::Clip, &c.name);
        }
    }
    uses.sort_by_key(|u| u.media);
    Strip { track: track.clone(), nested, lines, uses }
}
