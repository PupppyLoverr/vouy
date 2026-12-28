//! Import, thumbnails, waveforms and analysis of media files.

use crate::cache::{Lru, file_key};
use crate::light::{tidy, touch};
use crate::session::{Core, Event};
use parking_lot::{Condvar, Mutex};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use vv_core::{Clip, ColorMode, Content, Id, MediaInfo, MediaItem, MediaKind, Project, Rate};
use vv_frame::Frame;
use vv_media::{KeyReader, Peaks, ReadOptions, VideoReader};

pub const PEAKS_PER_SECOND: u32 = 100;

const VIDEO: &[&str] = &["mp4", "mov", "m4v", "mkv", "webm", "avi", "mxf", "mts", "m2ts", "ts", "mpg", "mpeg", "wmv", "flv", "3gp", "ogv", "gif", "y4m"];
const AUDIO: &[&str] = &["wav", "mp3", "m4a", "aac", "flac", "ogg", "opus", "oga", "aif", "aiff", "wma", "caf"];
const IMAGE: &[&str] = &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "exr", "dpx", "tga", "avif", "heic"];

pub fn is_media(path: &Path) -> bool {
    let e = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    [VIDEO, AUDIO, IMAGE].iter().any(|l| l.contains(&e.as_str()))
}

/// Media files of a folder and its subfolders in name order. Follows no links and stops at 5,000 files.
pub fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&d).into_iter().flatten().flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        let mut dirs = vec![];
        for e in entries {
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => dirs.push(e.path()),
                Ok(t) if t.is_file() && is_media(&e.path()) => out.push(e.path()),
                _ => {}
            }
            if out.len() >= 5000 {
                return out;
            }
        }
        todo.extend(dirs.into_iter().rev());
    }
    out
}

/// Describes a file as a media item with id 0.
pub fn describe(path: &Path) -> Result<MediaItem, String> {
    if !path.exists() {
        return Err("The file does not exist.".into());
    }
    let (kind, info) = vv_media::probe(path).map_err(|e| e.to_string())?;
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    Ok(MediaItem {
        id: 0,
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        kind,
        info,
        bin: None,
        tags: vec![],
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
    })
}

/// Settings of a sequence that fits a clip: its size when common, and its rate.
pub fn fitting(info: &MediaInfo) -> (u32, u32, Rate) {
    let rate = if (10.0..=120.0).contains(&info.rate.fps()) { info.rate } else { Rate::new(30, 1) };
    (info.width.max(16) & !1, info.height.max(16) & !1, rate)
}

/// The media item whose picture a clip shows, and the seconds that a camera of a multicam is ahead of the clip's own time.
pub(crate) fn source(p: &Project, c: &Content) -> Option<(Id, f64)> {
    match c {
        Content::Media { media } => Some((*media, 0.0)),
        Content::Multicam { multicam, angle } => p.multicam(*multicam)?.angles.get(*angle).map(|a| (a.media, a.offset)),
        _ => None,
    }
}

/// What one small picture along a clip shows. Two small pictures with the same moment are the same picture, so it can serve
/// as a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Moment {
    pub media: Id,
    /// Number of a picture in the file, at the file's own rate.
    pub frame: i64,
    /// So many pictures of the file from `frame` on may stand for it. The nearest one that is quick to read is shown.
    pub step: i64,
}

impl Moment {
    /// For a picture of a file by itself: within a quarter of a second after `seconds`.
    pub fn near(m: &MediaItem, seconds: f64) -> Moment {
        if m.kind == MediaKind::Image {
            return Moment { media: m.id, frame: 0, step: 1 };
        }
        let step = 1i64 << (m.info.rate.fps() / 4.0).max(1.0).log2() as u32;
        let frame = ((seconds.max(0.0) * m.info.rate.fps() + 1e-3).floor() as i64).div_euclid(step) * step;
        let last = last_picture(&m.info);
        if frame + step - 1 > last { Moment { media: m.id, frame: frame.min(last), step: 1 } } else { Moment { media: m.id, frame, step } }
    }
}

fn last_picture(info: &MediaInfo) -> i64 {
    if info.duration > 0.0 { ((info.duration * info.rate.fps() - 1e-3).ceil() as i64 - 1).max(0) } else { i64::MAX }
}

/// The moment for one small picture along a clip. `from` and `to` are the frames of the clip, counted from its start, that lie
/// under the left and the right edge of the small picture.
///
/// The rule: it shows what the film shows at its left edge, or a moment from the first half of its stretch when that is
/// quicker to read. Never one that the clip leaves out. `rate` is the rate of the sequence. None when the clip shows no file.
pub fn moment(p: &Project, rate: Rate, clip: &Clip, from: f64, to: f64) -> Option<Moment> {
    let (media, offset) = source(p, &clip.content)?;
    let m = p.media(media).filter(|m| m.kind != MediaKind::Audio)?;
    if m.kind == MediaKind::Image {
        return Some(Moment { media, frame: 0, step: 1 });
    }
    let fps = m.info.rate.fps().max(0.01);
    let end = clip.duration.max(1) as f64;
    let (from, to) = (from.clamp(0.0, end - 1e-6), to.clamp(0.0, end));
    let map = clip.time_map(rate);
    let last = last_picture(&m.info);
    // A hair later, so that rounding never lands on the picture before.
    let number = |at: f64| (((map.at(at) + offset) * fps + 1e-3).floor() as i64).clamp(0, last);
    // Each frame of the film shows one picture, the one at its beginning.
    let (first, final_) = (number(0.0), number(end - 1.0));
    let (low, high) = (first.min(final_), first.max(final_));
    let at = number(from.floor()).clamp(low, high);
    let exact = Moment { media, frame: at, step: 1 };
    let stretch = ((map.at(to) - map.at(from)) * fps).abs();
    let step = if stretch >= 8.0 { 1i64 << (stretch / 4.0).log2().floor() as u32 } else { return Some(exact) };
    // On a grid that all zooms share, so that a small picture is not read again for every zoom.
    let frame = if first <= final_ { (at + step - 1).div_euclid(step) * step } else { (at + 1).div_euclid(step) * step - step };
    Some(if frame < low || frame + step - 1 > high { exact } else { Moment { media, frame, step } })
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ThumbKey {
    path: PathBuf,
    frame: i64,
    step: i64,
    height: usize,
}

struct Wanted {
    key: ThumbKey,
    item: MediaItem,
}

#[derive(Default)]
struct Desk {
    /// Newest last.
    list: Vec<Wanted>,
    known: HashSet<ThumbKey>,
    closing: bool,
}

/// Bytes that small pictures may take on the disk. One of them takes about 4 KB on the timeline.
const STILLS_LIMIT: u64 = 400 << 20;

/// Makes small pictures on its own threads and keeps them on disk.
pub struct Thumbs {
    ready: Mutex<Lru<ThumbKey, Arc<Frame>>>,
    failed: Mutex<HashSet<ThumbKey>>,
    desk: Mutex<Desk>,
    wake: Condvar,
    dir: PathBuf,
    /// Folders in use since the start.
    used: Mutex<HashSet<PathBuf>>,
}

/// The file that one thread reads from.
struct Open {
    path: PathBuf,
    /// The file or its light copy.
    source: PathBuf,
    /// The picture that was read last.
    at: i64,
    exact: Option<VideoReader>,
    keys: Option<KeyReader>,
}

impl Thumbs {
    pub(crate) fn start(core: &Arc<Core>, dir: PathBuf) -> Arc<Thumbs> {
        let t = Arc::new(Thumbs {
            ready: Mutex::new(Lru::new(160 << 20)),
            failed: Mutex::default(),
            desk: Mutex::default(),
            wake: Condvar::new(),
            dir,
            used: Mutex::default(),
        });
        for i in 0..2 {
            let (t, core) = (t.clone(), Arc::downgrade(core));
            std::thread::Builder::new()
                .name(format!("thumbs-{i}"))
                .spawn(move || {
                    if i == 0 {
                        tidy(&t.dir, STILLS_LIMIT, Duration::from_secs(3600), |d| t.used.lock().contains(d));
                    }
                    let mut open: Option<Open> = None;
                    while let Some(w) = t.next(open.as_ref()) {
                        let light = core.upgrade().and_then(|c| c.cache.light(&w.item)).map(|c| c.file);
                        let made = match t.make(&w, light.clone(), &mut open) {
                            None if light.is_some() => t.make(&w, None, &mut open),
                            made => made,
                        };
                        t.desk.lock().known.remove(&w.key);
                        match made {
                            Some(f) => {
                                let bytes = f.width() * f.height() * 16;
                                t.ready.lock().put(w.key, Arc::new(f), bytes);
                                let Some(core) = core.upgrade() else { return };
                                core.bus.send(&Event::Media { media: w.item.id });
                            }
                            None => {
                                t.failed.lock().insert(w.key);
                            }
                        }
                    }
                })
                .expect("starting the thumbnail thread");
        }
        t
    }

    /// Goes on in the open file while something just ahead is wanted from it. Otherwise it takes the file that was asked for
    /// last, because that one is on screen, and begins at its first picture.
    fn next(&self, open: Option<&Open>) -> Option<Wanted> {
        let mut d = self.desk.lock();
        loop {
            if d.closing {
                return None;
            }
            let ahead = |w: &Wanted, o: &Open| w.key.path == o.path && w.key.frame > o.at && (w.key.frame - o.at) as f64 <= 3.0 * w.item.info.rate.fps();
            let recent = d.list.len().saturating_sub(120);
            let first = |of: &dyn Fn(&Wanted) -> bool| (recent..d.list.len()).filter(|i| of(&d.list[*i])).min_by_key(|i| d.list[*i].key.frame);
            let i = open.and_then(|o| first(&|w| ahead(w, o))).or_else(|| first(&|w| d.list.last().is_some_and(|l| l.key.path == w.key.path)));
            if let Some(i) = i {
                return Some(d.list.remove(i));
            }
            self.wake.wait(&mut d);
        }
    }

    pub fn close(&self) {
        self.desk.lock().closing = true;
        self.wake.notify_all();
    }

    fn make(&self, w: &Wanted, light: Option<PathBuf>, open: &mut Option<Open>) -> Option<Frame> {
        let k = &w.key;
        let folder = self.dir.join(file_key(&k.path));
        if self.used.lock().insert(folder.clone()) {
            touch(&folder);
        }
        let file = folder.join(format!("{}-{}-{}.jpg", k.height, k.step, k.frame));
        if let Ok(f) = vv_media::read_image(&file, None, ColorMode::Rec709) {
            return Some(f);
        }
        let max = (k.height * 4, k.height);
        let f = if w.item.kind == MediaKind::Image {
            vv_media::read_image(&k.path, Some(max), ColorMode::Rec709).ok()?
        } else {
            let source = light.unwrap_or_else(|| k.path.clone());
            if open.as_ref().is_none_or(|o| o.path != k.path || o.source != source) {
                *open = Some(Open { path: k.path.clone(), at: 0, exact: None, keys: KeyReader::open(&source).ok(), source });
            }
            open.as_mut()?.read(k, w.item.info.rate.fps().max(0.01), max)?
        };
        if std::fs::create_dir_all(&folder).is_ok()
            && let Ok(data) = vv_media::encode_image(&f, "jpg", 82)
        {
            let _ = vv_core::persist::write_atomic(&file, &data);
        }
        Some(f)
    }

    pub fn get(&self, media: &MediaItem, m: &Moment, height: usize) -> Option<Arc<Frame>> {
        if media.kind == MediaKind::Audio {
            return None;
        }
        let height = [48, 96, 180, 360].into_iter().find(|h| *h >= height).unwrap_or(360);
        let key = ThumbKey { path: PathBuf::from(&media.path), frame: m.frame, step: m.step.max(1), height };
        if let Some(f) = self.ready.lock().get(&key) {
            return Some(f);
        }
        if self.failed.lock().contains(&key) {
            return None;
        }
        let mut d = self.desk.lock();
        if d.known.insert(key.clone()) {
            d.list.push(Wanted { key, item: MediaItem { transcript: None, analysis: None, ..media.clone() } });
            if d.list.len() > 400 {
                let old = d.list.remove(0);
                d.known.remove(&old.key);
            }
            self.wake.notify_one();
        }
        None
    }

    /// Forgets most small pictures in memory. They stay on the disk.
    pub fn sleep(&self) {
        self.ready.lock().shrink(16 << 20);
    }

    /// Tries files again that could not be read before, for example after a relink.
    pub fn retry(&self) {
        self.failed.lock().clear();
    }
}

impl Open {
    fn read(&mut self, k: &ThumbKey, fps: f64, max: (usize, usize)) -> Option<Frame> {
        self.at = k.frame;
        // The last moment that may stand for it. A full picture before that is read alone, however long the file is.
        let latest = (k.frame + k.step) as f64 / fps - 0.25 / fps;
        if k.step > 1
            && let Some(r) = &mut self.keys
            // The index can be a few pictures early.
            && r.before(latest).is_none_or(|t| t * fps > k.frame as f64 - 4.0)
            && let Ok(Some((f, t))) = r.picture(latest, max)
            && (k.frame..k.frame + k.step).contains(&((t * fps + 0.25).floor() as i64))
        {
            return Some(f);
        }
        if self.exact.is_none() {
            self.exact = VideoReader::open(&self.source, ReadOptions { threads: 1 }).ok();
        }
        Some((*self.exact.as_mut()?.frame((k.frame as f64 + 0.5) / fps, Some(max), ColorMode::Rec709).ok()?).clone())
    }
}

const PEAKS_MAGIC: &[u8; 8] = b"VVPEAKS1";

/// Peaks from the cache folder, or read from the file and stored there.
pub fn peaks(path: &Path, dir: &Path, progress: &dyn Fn(f64) -> bool) -> Result<Peaks, String> {
    let file = dir.join(format!("{}.peaks", file_key(path)));
    if let Some(p) = std::fs::read(&file).ok().and_then(|d| decode_peaks(&d)) {
        return Ok(p);
    }
    let p = vv_media::read_peaks(path, PEAKS_PER_SECOND, progress).map_err(|e| e.to_string())?;
    let _ = std::fs::create_dir_all(dir);
    let _ = vv_core::persist::write_atomic(&file, &encode_peaks(&p));
    Ok(p)
}

fn encode_peaks(p: &Peaks) -> Vec<u8> {
    let mut d = PEAKS_MAGIC.to_vec();
    d.extend(p.per_second.to_le_bytes());
    for v in &p.values {
        d.extend(((v[0].clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        d.extend(((v[1].clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    d
}

fn decode_peaks(d: &[u8]) -> Option<Peaks> {
    let d = d.strip_prefix(PEAKS_MAGIC)?;
    let (rate, d) = d.split_first_chunk::<4>()?;
    let at = |b: &[u8]| i16::from_le_bytes([b[0], b[1]]) as f32 / 32767.0;
    Some(Peaks { per_second: u32::from_le_bytes(*rate), values: d.chunks_exact(4).map(|c| [at(&c[..2]), at(&c[2..])]).collect() })
}

/// Reads the whole sound of a file as mono at a rate.
pub fn mono(path: &Path, rate: u32, progress: &dyn Fn(f64) -> bool) -> Result<Vec<f32>, String> {
    let mut r = vv_media::AudioReader::open(path, rate).map_err(|e| e.to_string())?;
    let len = r.len().max(0) as usize;
    let mut out = Vec::with_capacity(len);
    let mut buf = vec![0.0; rate as usize * 2 * 10];
    while out.len() < len {
        r.read(out.len() as i64, &mut buf).map_err(|e| e.to_string())?;
        let n = (len - out.len()).min(buf.len() / 2);
        out.extend(buf[..n * 2].chunks_exact(2).map(|s| (s[0] + s[1]) * 0.5));
        if !progress(out.len() as f64 / len as f64) {
            return Err("Cancelled".into());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_round_trip() {
        let p = Peaks { per_second: 100, values: vec![[-0.5, 0.25], [0.0, 1.0]] };
        let q = decode_peaks(&encode_peaks(&p)).unwrap();
        assert_eq!(q.per_second, 100);
        assert!(q.values.iter().zip(&p.values).all(|(a, b)| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4));
        assert!(decode_peaks(b"nonsense").is_none());
    }

    #[test]
    fn upright_phone_films_get_an_upright_sequence() {
        let info = MediaInfo { width: 1080, height: 1920, rotation: 90, ..Default::default() };
        let (w, h, _) = fitting(&info);
        assert_eq!((w, h), (1080, 1920));
    }

    fn clip_of(p: &mut Project, info: MediaInfo, kind: MediaKind, duration: i64, src_in: f64) -> Clip {
        let item = MediaItem { id: 7, name: "a".into(), path: "/a".into(), kind, info, bin: None, tags: vec![], rating: 0, label: 0, proxy: None, transcript: None, analysis: None, credit: None, waiting: None, input: None, offset: 0.0, rights: None };
        p.media = vec![Arc::new(item)];
        Clip { src_in, ..Clip::new(9, "a", Content::Media { media: 7 }, 1000, duration) }
    }

    #[test]
    fn small_pictures_stay_in_the_first_half_of_their_stretch_and_in_the_used_part() {
        let mut p = Project::new("t");
        let rate = Rate::new(30, 1);
        let info = MediaInfo { duration: 400.0, rate: Rate::new(25, 1), has_video: true, ..Default::default() };
        for (speed, reverse) in [(1.0, false), (1.0, true), (2.5, false), (0.4, true)] {
            let mut c = clip_of(&mut p, info.clone(), MediaKind::Video, 3000, 101.3);
            (c.speed.rate, c.speed.reverse) = (speed, reverse);
            let map = c.time_map(rate);
            let shown = |f: i64| (map.at(f as f64) * 25.0 + 1e-3).floor() as i64;
            let used = [shown(0), shown(2999)];
            for wide in [0.3, 4.0, 17.0, 90.0, 700.0, 5000.0] {
                let mut i = 0.0;
                while i * wide < 3000.0 {
                    let (from, to) = (i * wide, (i + 1.0) * wide);
                    let m = moment(&p, rate, &c, from, to).unwrap();
                    let (a, b) = (shown(from.floor() as i64), shown((from.floor() + (to.min(3000.0) - from) / 2.0).ceil() as i64));
                    let all = m.frame..m.frame + m.step;
                    assert!(all.start >= a.min(b) && all.end - 1 <= a.max(b), "{speed} {reverse} {wide} {i}: {m:?} not in {a}..{b}");
                    assert!(all.start >= used[0].min(used[1]) && all.end - 1 <= used[0].max(used[1]), "{m:?} outside {used:?}");
                    i += 1.0;
                }
            }
        }
    }

    #[test]
    fn a_still_a_photo_and_a_camera_of_a_multicam_have_their_moment() {
        let mut p = Project::new("t");
        let rate = Rate::new(25, 1);
        let info = MediaInfo { duration: 10.0, rate, has_video: true, ..Default::default() };
        let mut c = clip_of(&mut p, info.clone(), MediaKind::Video, 100, 2.0);
        c.speed.freeze = true;
        assert_eq!(moment(&p, rate, &c, 0.0, 100.0), Some(Moment { media: 7, frame: 50, step: 1 }));
        c.speed.freeze = false;
        p.multicams = vec![Arc::new(vv_core::Multicam { id: 3, name: "m".into(), angles: vec![vv_core::Angle { name: "a".into(), media: 7, offset: 1.0, sure: None }], audio_angle: None })];
        c.content = Content::Multicam { multicam: 3, angle: 0 };
        assert_eq!(moment(&p, rate, &c, 0.0, 4.0), Some(Moment { media: 7, frame: 75, step: 1 }));
        c.content = Content::Generator { kind: "title".into() };
        assert_eq!(moment(&p, rate, &c, 0.0, 4.0), None);
        let c = clip_of(&mut p, info, MediaKind::Image, 100, 0.0);
        assert_eq!(moment(&p, rate, &c, 50.0, 90.0), Some(Moment { media: 7, frame: 0, step: 1 }));
    }

    #[test]
    fn folders_list_only_media() {
        let d = std::env::temp_dir().join(format!("vv-walk-{}", std::process::id()));
        std::fs::create_dir_all(d.join("b")).unwrap();
        for f in ["2.mp4", "1.PNG", "notes.txt", ".hidden.mp4", "b/3.wav"] {
            std::fs::write(d.join(f), b"").unwrap();
        }
        let names: Vec<String> = walk(&d).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(names, ["1.PNG", "2.mp4", "3.wav"]);
    }
}
