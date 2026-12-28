//! Builds a sound project from what an importer found.

use crate::notes::{Notes, Tally, name_of};
use crate::path;
use crate::rat::Rat;
use crate::{InterchangeError, Report, Result};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vv_core::*;

/// Two days at 60 frames a second. Longer clips are damage, not editing.
pub const MAX_FRAMES: i64 = 48 * 3600 * 60;
pub const MAX_NESTING: usize = 24;
/// Marks the start timecode a timeline gives a media file. `MediaInfo::start` holds what the file itself says.
pub const TIMECODE_TAG: &str = "tc=";

/// Marks the name of the tape or card a media file came from.
pub const REEL_TAG: &str = "reel=";

pub fn media_reel(m: &MediaItem) -> Option<&str> {
    m.tags.iter().find_map(|t| t.strip_prefix(REEL_TAG)).or(m.info.reel.as_deref())
}

/// Frames of a written timecode and whether it drops numbers. At 29.97 and 59.94 a semicolon says that it does,
/// unless the format says it in another place.
pub fn read_timecode(text: &str, rate: Rate, drop: Option<bool>) -> Option<(i64, bool)> {
    let drop = rate.drop_frame() && drop.unwrap_or_else(|| text.contains(';'));
    let counted = if drop { rate } else { Rate::new(rate.nominal() as u32, 1) };
    // Lengths such as `12.5s` are no timecode, so the clock of the rate does not matter here.
    counted.parse_timecode(text).map(|f| (f, drop))
}

/// A frame as timecode, with or without dropped numbers.
pub fn write_timecode(frame: i64, rate: Rate, drop: bool) -> String {
    if drop || !rate.drop_frame() { rate.timecode(frame) } else { Rate::new(rate.nominal() as u32, 1).timecode(frame) }
}

fn clock(m: &MediaItem) -> Option<(Rat, bool)> {
    let rate = m.info.rate;
    // Tags are always counted the usual way for the rate. Only the file's own start says that it is written otherwise.
    let told = m.tags.iter().find_map(|t| t.strip_prefix(TIMECODE_TAG)).and_then(|t| rate.parse_timecode(t)).filter(|f| *f > 0);
    let told = told.map(|f| (Rat::frame(f, rate), rate.drop_frame()));
    let own = m.info.start.filter(|s| s.count > 0 && s.rate.num > 0 && s.rate.den > 0).map(|s| {
        // Sound counts in samples, so it takes the usual way of writing.
        (Rat::frame(s.count, s.rate), if s.rate.fps() > 1000.0 { rate.drop_frame() } else { s.drop })
    });
    match (told, own) {
        // A tag holds whole frames. The file may know its start more finely.
        (Some(t), Some(o)) if (t.0 - o.0).f64().abs() * rate.fps() < 1.0 => Some(o),
        (t, o) => t.or(o),
    }
}

/// Start of a file's own timecode: what a timeline said, else what the file says.
pub fn media_start(m: &MediaItem) -> Rat {
    clock(m).map_or(Rat::ZERO, |c| c.0)
}

/// Whether the timecode of a file drops numbers. A file without one is written the usual way for its rate.
pub fn media_drop(m: &MediaItem) -> bool {
    clock(m).map_or(m.info.rate.drop_frame(), |c| c.1)
}

/// A media file as a timeline describes it.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub name: String,
    /// Path or URL as written.
    pub path: String,
    pub kind: Option<MediaKind>,
    pub video: Option<bool>,
    pub audio: Option<bool>,
    pub info: MediaInfo,
    pub rate: Option<Rate>,
    /// Timecode of the first frame.
    pub start: Option<Rat>,
    /// Whether that timecode drops numbers, when the timeline says so.
    pub drop: Option<bool>,
}

/// The start of a file in its own frames, or in samples when it falls between two frames, as sound files may.
fn start_time(t: Rat, info: &MediaInfo, drop: bool) -> StartTime {
    let frame = t.frames(info.rate);
    if info.sample_rate > 0 && !(Rat::frame(frame, info.rate) - t).is_zero() {
        let rate = Rate::new(info.sample_rate, 1);
        return StartTime { count: t.frames(rate), rate, drop: false };
    }
    StartTime { count: frame, rate: info.rate, drop: drop && info.rate.drop_frame() }
}

pub struct Builder {
    pub p: Project,
    pub notes: Notes,
    pub tally: Tally,
    base: PathBuf,
    by_path: HashMap<String, Id>,
    /// URLs as they stood in the file, for media whose path was changed on the way in.
    pub written: HashMap<Id, String>,
    /// Remove links that hold a single clip.
    pub tidy_links: bool,
}

impl Builder {
    /// `file` is the timeline file. Relative media paths start from its folder.
    pub fn new(file: &Path) -> Self {
        let dir = file.parent().filter(|d| !d.as_os_str().is_empty()).map(Path::to_path_buf).unwrap_or_default();
        let base = if dir.as_os_str().is_empty() { dir } else { std::path::absolute(&dir).unwrap_or(dir) };
        let name = path::stem(&file.to_string_lossy()).to_string();
        Builder {
            p: Project {
                version: vv_core::model::FORMAT_VERSION,
                name: if name.is_empty() { "Imported".into() } else { name },
                next_id: 1,
                media: vec![],
                bins: vec![],
                sequences: vec![],
                multicams: vec![],
                active_sequence: 0,
                notes: String::new(),
                uid: String::new(),
                papers: None,
                consents: vec![],
                brand: None,
            },
            notes: Notes::default(),
            tally: Tally::default(),
            base,
            by_path: HashMap::new(),
            written: HashMap::new(),
            tidy_links: true,
        }
    }

    /// Takes a media item that already has its id. Its path only changes when the file is found elsewhere.
    pub fn adopt(&mut self, mut m: MediaItem) {
        let r = path::resolve(&m.path, &self.base);
        if r.path != m.path && !m.path.is_empty() && Path::new(&r.path).exists() {
            self.written.insert(m.id, path::to_url(&m.path, "file://"));
            if r.moved {
                self.notes.changed.about("Found beside the timeline instead of at the path it names", &m.name);
            }
            m.path = r.path;
        }
        self.missing(&m.path, &m.name);
        self.by_path.entry(m.path.clone()).or_insert(m.id);
        self.p.media.push(Arc::new(m));
    }

    fn missing(&mut self, path: &str, name: &str) {
        let remote = path.contains("://") || path.starts_with("//") || path.starts_with("\\\\");
        if path.is_empty() || !remote && !Path::new(path).exists() {
            self.notes.changed.about("Not found on this computer, so it is offline until you relink it", name);
        }
    }

    pub fn id(&mut self) -> Id {
        self.p.new_id()
    }

    pub fn locate(&mut self, written: &str, name: &str) -> String {
        let r = path::resolve(&path::from_url(written), &self.base);
        if r.moved {
            self.notes.changed.about("Found beside the timeline instead of at the path it names", name);
        }
        r.path
    }

    pub fn media(&mut self, s: Source) -> Id {
        let path = self.locate(&s.path, &s.name);
        let key = if path.is_empty() { format!("\0{}", s.name) } else { path.clone() };
        let mut info = s.info;
        if let Some(r) = s.rate.filter(|r| r.num > 0 && r.den > 0) {
            info.rate = r;
        }
        info.duration = if info.duration.is_finite() { info.duration.clamp(0.0, 1e7) } else { 0.0 };
        if let Some(id) = self.by_path.get(&key).copied() {
            let m = Arc::make_mut(self.p.media.iter_mut().find(|m| m.id == id).unwrap());
            m.info.duration = m.info.duration.max(info.duration);
            m.info.has_video |= s.video == Some(true);
            m.info.has_audio |= s.audio == Some(true);
            if m.info.width == 0 {
                (m.info.width, m.info.height) = (info.width, info.height);
            }
            if m.info.channels == 0 {
                (m.info.channels, m.info.sample_rate) = (info.channels, info.sample_rate);
            }
            return id;
        }
        let by_name = path::kind(&path).or_else(|| path::kind(&s.name));
        let kind = s.kind.or(by_name).unwrap_or(match (s.video, s.audio) {
            (Some(false), Some(true)) => MediaKind::Audio,
            _ => MediaKind::Video,
        });
        info.has_video = s.video.unwrap_or(kind != MediaKind::Audio);
        info.has_audio = s.audio.unwrap_or(kind == MediaKind::Audio);
        let id = self.id();
        let mut tags = vec![];
        if let Some(t) = s.start.filter(|t| t.is_positive()) {
            let drop = s.drop.unwrap_or(info.rate.drop_frame());
            tags.push(format!("{TIMECODE_TAG}{}", info.rate.timecode(t.frames(info.rate))));
            info.start = Some(start_time(t, &info, drop));
        }
        let name = if s.name.trim().is_empty() { path::file_name(&path).to_string() } else { s.name.trim().to_string() };
        let name = if name.is_empty() { "Unnamed media".into() } else { name };
        self.missing(&path, &name);
        self.p.media.push(Arc::new(MediaItem {
            id,
            name,
            path,
            kind,
            info,
            bin: None,
            tags,
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis: None,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        }));
        self.by_path.insert(key, id);
        id
    }

    pub fn media_mut(&mut self, id: Id) -> Option<&mut MediaItem> {
        self.p.media.iter_mut().find(|m| m.id == id).map(Arc::make_mut)
    }

    pub fn set_reel(&mut self, id: Id, reel: &str) {
        let reel: String = reel.trim().chars().take(64).collect();
        if let Some(m) = self.media_mut(id).filter(|m| !reel.is_empty() && media_reel(m).is_none()) {
            m.tags.push(format!("{REEL_TAG}{reel}"));
            m.info.reel = Some(reel);
        }
    }

    /// Adds a finished sequence. Clips may come in any order; ids of tracks and clips must be set.
    pub fn sequence(&mut self, id: Id, name: &str, settings: SequenceSettings, tracks: Vec<Track>, markers: Vec<Marker>) {
        let settings = SequenceSettings {
            width: if (16..=16384).contains(&settings.width) { settings.width } else { 1920 },
            height: if (16..=16384).contains(&settings.height) { settings.height } else { 1080 },
            rate: if settings.rate.den > 0 && (1.0..=240.0).contains(&settings.rate.fps()) { settings.rate } else { Rate::default() },
            sample_rate: if (8000..=192_000).contains(&settings.sample_rate) { settings.sample_rate } else { 48000 },
            ..settings
        };
        let name = if name.trim().is_empty() { "Imported".to_string() } else { name.trim().to_string() };
        self.p.sequences.push(Arc::new(Sequence {
            id,
            name,
            settings,
            tracks: tracks.into_iter().map(Arc::new).collect(),
            markers,
            mark_in: None,
            mark_out: None,
            master: ChannelStrip::default(),
            chapters: vec![],
            scenes: vec![],
            title: false,
            notes: vec![],
            main: None,
        }));
    }

    pub fn marker(&mut self, frame: i64, duration: i64, name: &str, note: &str, color: u8) -> Marker {
        let id = self.id();
        Marker { id, frame: frame.clamp(0, MAX_FRAMES), duration: duration.clamp(0, MAX_FRAMES), name: name.trim().into(), note: note.trim().into(), color }
    }

    /// Repairs what the source file left inconsistent and checks the result.
    pub fn finish(mut self, format: &'static str, active: Id) -> Result<(Project, Report)> {
        if self.p.sequences.is_empty() {
            return Err(InterchangeError::Parse { format, reason: "it holds no timeline".into() });
        }
        self.p.active_sequence = if self.p.sequence(active).is_some() { active } else { self.p.sequences[0].id };
        let order = self.nesting_order();
        for id in order {
            self.settle(id);
        }
        self.fit_media();
        let faults = query::problems(&self.p);
        if let Some(f) = faults.first() {
            return Err(InterchangeError::Parse { format, reason: format!("its timeline does not add up ({f})") });
        }
        Ok((self.p, self.notes.report()))
    }

    /// Inner sequences before the ones that use them. Cuts loops.
    fn nesting_order(&mut self) -> Vec<Id> {
        struct Walk<'a> {
            p: &'a Project,
            open: Vec<Id>,
            done: HashSet<Id>,
            order: Vec<Id>,
            cut: HashSet<(Id, Id)>,
        }
        fn visit(w: &mut Walk, id: Id) {
            if w.done.contains(&id) {
                return;
            }
            w.open.push(id);
            if let Some(s) = w.p.sequence(id) {
                let inner: BTreeSet<Id> =
                    s.clips().filter_map(|(_, c)| if let Content::Sequence { sequence } = c.content { Some(sequence) } else { None }).collect();
                for i in inner {
                    if w.open.contains(&i) || w.open.len() > MAX_NESTING {
                        w.cut.insert((id, i));
                    } else {
                        visit(w, i);
                    }
                }
            }
            w.open.pop();
            w.done.insert(id);
            w.order.push(id);
        }
        let mut w = Walk { p: &self.p, open: vec![], done: HashSet::new(), order: vec![], cut: HashSet::new() };
        for s in &self.p.sequences {
            visit(&mut w, s.id);
        }
        let (order, cut) = (w.order, w.cut);
        if !cut.is_empty() {
            self.notes.lost.say("Nested sequences that contain themselves or are nested too deeply");
            for s in &mut self.p.sequences {
                let id = s.id;
                for t in &mut Arc::make_mut(s).tracks {
                    Arc::make_mut(t).clips.retain(|c| !matches!(c.content, Content::Sequence { sequence } if cut.contains(&(id, sequence))));
                }
            }
        }
        order
    }

    fn settle(&mut self, id: Id) {
        let Some(i) = self.p.sequences.iter().position(|s| s.id == id) else { return };
        let mut s = (*self.p.sequences[i]).clone();
        let rate = s.settings.rate;
        let notes = &mut self.notes;
        for t in &mut s.tracks {
            let t = Arc::make_mut(t);
            let mut clips: Vec<Clip> = std::mem::take(&mut t.clips).into_iter().map(Arc::unwrap_or_clone).collect();
            clips.retain(|c| {
                let ok = c.duration >= 1 && c.duration <= MAX_FRAMES && c.start < MAX_FRAMES && c.end() > 0;
                if !ok {
                    notes.lost.about("Clips with no length or an impossible place", &name_of(&self.p, c));
                }
                ok
            });
            clips.sort_by_key(|c| c.start);
            for c in &mut clips {
                if c.start < 0 {
                    notes.changed.about("Started before the timeline, so its beginning was cut off", &name_of(&self.p, c));
                    trim_head(c, rate, -c.start);
                }
                if !c.speed.rate.is_finite() || c.speed.rate <= 0.0 {
                    c.speed.rate = 1.0;
                }
                c.speed.rate = c.speed.rate.clamp(1e-4, 100.0);
                if !c.src_in.is_finite() || c.src_in < 0.0 {
                    if c.src_in < -0.5 / rate.fps() {
                        notes.changed.about("Reads before the start of its source, so it now starts at the first frame", &name_of(&self.p, c));
                    }
                    c.src_in = 0.0;
                }
                c.src_in = c.src_in.min(1e7);
            }
            for i in 1..clips.len() {
                let next = clips[i].start;
                let (a, b) = clips.split_at_mut(i);
                let (a, b) = (&mut a[i - 1], &mut b[0]);
                if a.end() > next {
                    notes.changed.about("Overlapped the next clip on its track and was shortened", &name_of(&self.p, a));
                    if a.start < next {
                        trim_tail(a, rate, a.end() - next);
                    } else {
                        // Both start together. The shorter one stays whole and the other keeps what is left after it.
                        if a.duration > b.duration {
                            std::mem::swap(a, b);
                        }
                        let cut = a.end() - b.start;
                        if cut < b.duration {
                            trim_head(b, rate, cut);
                        } else {
                            b.duration = 0;
                        }
                    }
                }
            }
            clips.retain(|c| c.duration > 0);
            clips.sort_by_key(|c| c.start);
            clips.retain_mut(|c| {
                self.p.source_duration(&c.content).is_none_or(|total| fit(c, rate, total, matches!(c.content, Content::Sequence { .. }), &mut notes.changed))
            });
            t.clips = clips.into_iter().map(Arc::new).collect();
            settle_transitions(t);
        }
        if self.tidy_links {
            settle_links(&mut s);
        }
        self.p.sequences[i] = Arc::new(s);
    }

    /// Offline media must be at least as long as what the timeline reads from it.
    fn fit_media(&mut self) {
        let mut need: HashMap<Id, f64> = HashMap::new();
        let mut heard: HashSet<Id> = HashSet::new();
        for s in &self.p.sequences {
            for (t, c) in s.clips() {
                let end = c.src_in + c.source_span(s.settings.rate);
                let (media, offset) = match &c.content {
                    Content::Media { media } => (*media, 0.0),
                    Content::Multicam { multicam, angle } => match self.p.multicam(*multicam).and_then(|m| m.angles.get(*angle)) {
                        Some(a) => (a.media, a.offset),
                        None => continue,
                    },
                    _ => continue,
                };
                let n = need.entry(media).or_default();
                *n = n.max(end + offset);
                if t.kind == TrackKind::Audio {
                    heard.insert(media);
                }
            }
        }
        for m in &mut self.p.media {
            let want = need.get(&m.id).copied().unwrap_or(0.0);
            let short = m.kind != MediaKind::Image && want > m.info.duration;
            if short && m.info.duration > 0.0 && want > m.info.duration + 0.1 {
                self.notes.changed.about("The timeline reads past the end it gives for this file", &m.name);
            }
            if short || heard.contains(&m.id) && !m.info.has_audio {
                let m = Arc::make_mut(m);
                if short {
                    m.info.duration = want;
                }
                m.info.has_audio |= heard.contains(&m.id);
            }
        }
    }
}

pub fn trim_head(c: &mut Clip, rate: Rate, by: i64) {
    if !c.speed.reverse {
        let m = c.time_map(rate);
        c.src_in += m.at(by as f64) - m.at(0.0);
    }
    c.start += by;
    c.duration -= by;
    c.shift_keys(-by);
}

pub fn trim_tail(c: &mut Clip, rate: Rate, by: i64) {
    let span = c.source_span(rate);
    c.duration -= by;
    if c.speed.reverse && !c.speed.freeze {
        c.src_in += span - c.source_span(rate);
    }
}

/// Shortens a clip that reads past the end of a nested sequence. Media is stretched instead, later.
fn fit(c: &mut Clip, rate: Rate, total: f64, fixed: bool, changed: &mut crate::notes::Group) -> bool {
    if !fixed || c.speed.freeze || c.src_in + c.source_span(rate) <= total + 0.09 {
        return true;
    }
    let left = total - c.src_in;
    let span = c.source_span(rate);
    if left <= 0.0 || span <= 0.0 {
        changed.about("Reads past the end of its nested sequence and was removed", &c.name);
        return false;
    }
    let mut short = c.clone();
    let mut d = ((c.duration as f64 * left / span).floor() as i64).clamp(1, c.duration);
    loop {
        short.duration = d;
        if d <= 1 || short.src_in + short.source_span(rate) <= total + 0.09 {
            break;
        }
        d = (d - (d / 8).max(1)).max(1);
    }
    changed.about("Read past the end of its nested sequence and was shortened", &c.name);
    let ok = short.src_in + short.source_span(rate) <= total + 0.09;
    *c = short;
    ok
}

/// Removes transitions that are no longer on a cut and shortens those that do not fit.
pub fn settle_transitions(t: &mut Track) {
    let clips = std::mem::take(&mut t.clips);
    let find = |id: Option<Id>| id.and_then(|id| clips.iter().find(|c| c.id == id));
    t.transitions.retain_mut(|x| {
        let (l, r) = (find(x.left), find(x.right));
        (x.left, x.right) = (l.map(|c| c.id), r.map(|c| c.id));
        let room = match (l, r) {
            (Some(l), Some(r)) if l.end() != r.start => return false,
            (Some(l), Some(r)) => l.duration.min(r.duration) * if x.align == Align::Center { 2 } else { 1 },
            (Some(c), None) | (None, Some(c)) => c.duration,
            _ => return false,
        };
        x.duration = x.duration.clamp(1, room.max(1));
        true
    });
    let mut seen = HashSet::new();
    t.transitions.retain(|x| x.left.is_none_or(|l| seen.insert((l, 0))) && x.right.is_none_or(|r| seen.insert((r, 1))));
    t.clips = clips;
}

/// A link needs two clips.
fn settle_links(s: &mut Sequence) {
    let mut n: HashMap<Id, usize> = HashMap::new();
    s.clips().filter_map(|(_, c)| c.link).for_each(|l| *n.entry(l).or_default() += 1);
    for t in &mut s.tracks {
        if t.clips.iter().any(|c| c.link.is_some_and(|l| n[&l] < 2)) {
            for c in &mut Arc::make_mut(t).clips {
                if c.link.is_some_and(|l| n[&l] < 2) {
                    Arc::make_mut(c).link = None;
                }
            }
        }
    }
}

/// Links picture and sound of the same source that play the same range, when the file has no links of its own.
pub fn link_pairs(b: &mut Builder, tracks: &mut [Track]) {
    let key = |c: &Clip| match c.content {
        Content::Media { media } if c.link.is_none() => Some((media, c.start, c.duration, (c.src_in * 1000.0).round() as i64)),
        _ => None,
    };
    let mut pictures: HashMap<(Id, i64, i64, i64), (usize, usize)> = HashMap::new();
    for (i, t) in tracks.iter().enumerate().filter(|(_, t)| t.kind == TrackKind::Video) {
        for (j, c) in t.clips.iter().enumerate() {
            if let Some(k) = key(c) {
                pictures.entry(k).or_insert((i, j));
            }
        }
    }
    for i in 0..tracks.len() {
        if tracks[i].kind != TrackKind::Audio {
            continue;
        }
        for j in 0..tracks[i].clips.len() {
            let Some((vi, vj)) = key(&tracks[i].clips[j]).and_then(|k| pictures.get(&k).copied()) else { continue };
            let link = match tracks[vi].clips[vj].link {
                Some(l) => l,
                None => b.id(),
            };
            Arc::make_mut(&mut tracks[vi].clips[vj]).link = Some(link);
            Arc::make_mut(&mut tracks[i].clips[j]).link = Some(link);
        }
    }
}

/// Drops clips onto numbered tracks and opens another one when the space is taken.
pub struct Lanes<K> {
    pub tracks: Vec<(K, usize, Track)>,
}

impl<K: PartialEq + Clone> Lanes<K> {
    pub fn new() -> Self {
        Lanes { tracks: vec![] }
    }

    /// Index of a track for `key` that is free over the clip.
    pub fn find(&mut self, b: &mut Builder, key: &K, kind: TrackKind, name: &str, start: i64, end: i64) -> usize {
        let mut copies = 0;
        for (i, (k, _, t)) in self.tracks.iter().enumerate() {
            if k == key && t.kind == kind {
                if !t.clips.iter().rev().any(|c| c.start < end && c.end() > start) {
                    return i;
                }
                copies += 1;
            }
        }
        let id = b.id();
        let name = if copies == 0 { name.to_string() } else { format!("{name} {}", copies + 1) };
        self.tracks.push((key.clone(), copies, Track::new(id, kind, name)));
        self.tracks.len() - 1
    }
}
