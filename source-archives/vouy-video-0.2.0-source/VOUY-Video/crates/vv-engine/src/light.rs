//! Light copies: small, quick files that stand for heavy ones while somebody edits. They are made by themselves, and the
//! finished film never reads them. Work that nobody waits for is also held back from here.

use crate::cache::{LIGHT_HEIGHT, LightCopy, file_key};
use crate::jobs::Ask;
use crate::session::{Event, Session};
use crate::{ExportState, JobHandle, JobId};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};
use vv_core::edit::MediaPatch;
use vv_core::{ColorMode, Content, Id, MediaItem, MediaKind};
use vv_media::{KeyReader, ReadOptions, VideoReader};

/// Bytes that light copies may take when nobody says otherwise.
pub const LIGHT_LIMIT: u64 = 20 << 30;
/// No copy starts by itself on a disk with less room than this.
const LEAVE_FREE: u64 = if cfg!(test) { 1 << 20 } else { 2 << 30 };
/// Another window may be using a copy that was touched this lately.
const FRESH: Duration = Duration::from_secs(20 * 60);

const WHY: &str = "Heavy to play, so a light copy is made. The finished film still uses the original.";
const FOR_EXPORT: &str = "Waits until the export is done";
const FOR_PLAYBACK: &str = "Waits until playback runs smoothly";

/// Whether copies are made by themselves.
#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
enum Auto {
    Off,
    /// As soon as a person is there or the film is played. A server that runs alone makes none.
    WhenWatched,
    On,
}

pub(crate) struct Light {
    auto: AtomicU8,
    played: AtomicBool,
    limit: AtomicU64,
}

impl Default for Light {
    fn default() -> Self {
        Light { auto: (Auto::WhenWatched as u8).into(), played: false.into(), limit: LIGHT_LIMIT.into() }
    }
}

/// How hard a file is to read.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Weight {
    /// Pictures per second in its quickest stretch, at the size of a preview.
    speed: f64,
    /// Pictures per second that playback needs.
    rate: f64,
    /// Seconds from asking for a random place to its picture.
    reach: f64,
}

impl Weight {
    /// `strict` is for a file that played while pictures were dropped.
    fn heavy(&self, strict: bool) -> bool {
        // Playback also draws, and often shows two films at once.
        let (spare, wait) = if strict { (5.0, 0.1) } else { (2.0, 0.2) };
        self.speed < self.rate * spare || self.reach > wait
    }

    /// Whether the original can give the standing picture.
    fn sharp(&self) -> bool {
        self.reach < 0.3
    }
}

/// Reads a little of a film and measures. Other programs make a computer look slow, so only the quickest stretch counts.
fn weigh(path: &Path, h: &JobHandle) -> Result<Weight, String> {
    let fault = |e: vv_media::MediaError| e.to_string();
    let mut r = VideoReader::open(path, ReadOptions::default()).map_err(fault)?;
    let (long, rate) = (r.info().duration, r.info().rate.fps().max(1.0));
    let keys = KeyReader::open(path).map_err(fault)?;
    let mut read = |at: f64| r.frame(at, Some((960, 540)), ColorMode::Rec709).map(|_| ()).map_err(fault);
    let begin = keys.before(long * 0.3).unwrap_or(0.0);
    read(begin + 0.5 / rate)?;
    let (mut speed, mut n, began) = (0.0f64, 1, Instant::now());
    for _ in 0..4 {
        const STRETCH: u32 = 12;
        let t = Instant::now();
        for _ in 0..STRETCH {
            read(begin + (n as f64 + 0.5) / rate)?;
            n += 1;
        }
        speed = speed.max(STRETCH as f64 / t.elapsed().as_secs_f64());
        if !h.progress(0.5, "") {
            return Err("Cancelled".into());
        }
        if began.elapsed() > Duration::from_secs(3) || begin + n as f64 / rate > long {
            break;
        }
    }
    // How far a random place lies behind the full picture before it.
    const PLACES: usize = 48;
    let behind: Option<Vec<f64>> = (0..PLACES).map(|i| (i as f64 + 0.5) / PLACES as f64 * long).map(|t| Some((t - keys.before(t)?).max(0.0))).collect();
    let reach = match behind {
        Some(b) => (b.iter().sum::<f64>() / PLACES as f64 * rate).max(1.0) / speed,
        // Without an index only a try tells.
        None => {
            let mut quickest = f64::MAX;
            for part in [0.35, 0.72, 0.51] {
                let t = Instant::now();
                read(long * part)?;
                quickest = quickest.min(t.elapsed().as_secs_f64());
            }
            quickest
        }
    };
    Ok(Weight { speed, rate, reach })
}

impl Session {
    /// Light copies of heavy films are made by themselves, in the background. A window calls this with the person's setting.
    /// Without a call they are made once a person is present or the film is played.
    pub fn set_auto_light(&self, on: bool) {
        self.light.auto.store(if on { Auto::On } else { Auto::Off } as u8, Ordering::Relaxed);
        if on {
            self.lighten(None, false);
            return;
        }
        for j in self.jobs.list().iter().filter(|j| j.automatic && j.kind == "proxy" && !j.state.is_over()) {
            self.jobs.cancel_unwanted(j.id);
        }
    }

    pub fn auto_light(&self) -> bool {
        self.light.auto.load(Ordering::Relaxed) != Auto::Off as u8
    }

    fn lightens(&self) -> bool {
        let auto = self.light.auto.load(Ordering::Relaxed);
        auto == Auto::On as u8 || auto == Auto::WhenWatched as u8 && (self.light.played.load(Ordering::Relaxed) || self.person_present())
    }

    /// The most bytes that light copies may take. Above it the ones that nobody used for the longest time go first, never one
    /// of the open project.
    pub fn set_light_limit(&self, bytes: u64) {
        self.light.limit.store(bytes, Ordering::Relaxed);
        self.tidy_light();
    }

    pub fn light_limit(&self) -> u64 {
        self.light.limit.load(Ordering::Relaxed)
    }

    /// How many light copies there are and how many bytes they take, those of other projects included.
    pub fn light_space(&self) -> (usize, u64) {
        let list = entries(&self.light_dir());
        (list.len(), list.iter().map(|e| e.bytes).sum())
    }

    /// The light copy that stands for a media item in the preview now.
    pub fn light_copy(&self, media: Id) -> Option<PathBuf> {
        self.cache().light(self.project().media(media)?).map(|c| c.file)
    }

    fn light_dir(&self) -> PathBuf {
        self.folders().cache.join("proxies")
    }

    fn weight_file(&self, key: &str) -> PathBuf {
        self.folders().cache.join("weights").join(format!("{key}.json"))
    }

    fn known_weight(&self, key: &str) -> Option<Weight> {
        serde_json::from_slice(&std::fs::read(self.weight_file(key)).ok()?).ok()
    }

    /// Makes a small, quick copy of a film for editing. The finished film always comes from the original.
    pub fn make_proxy(&self, media: Id) -> JobId {
        self.join("proxy", media).unwrap_or_else(|| self.start_light(media, false))
    }

    fn start_light(&self, media: Id, automatic: bool) -> JobId {
        let (dir, me) = (self.light_dir(), self.me());
        self.media_job(Ask { title: "Make a light copy of".into(), kind: "proxy", media: Some(media), automatic, ..Default::default() }, move |core, m, epoch, h| {
            if m.kind != MediaKind::Video {
                return Err("Only video needs a light copy.".into());
            }
            let source = Path::new(&m.path);
            let key = file_key(source);
            let target = dir.join(format!("{key}-2.mp4"));
            if !whole(&target) || core.cache.is_broken(&target) {
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                static N: AtomicU64 = AtomicU64::new(0);
                // Two windows may make the same copy at once.
                let part = dir.join(format!("{key}.{}-{}.part.mp4", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
                let note = if automatic { WHY } else { "" };
                if let Err(e) = vv_media::make_proxy(source, &part, LIGHT_HEIGHT, &|p| h.progress(p, note)) {
                    let _ = std::fs::remove_file(&part);
                    return Err(e.to_string());
                }
                // Its name says that it is whole, also after the computer lost its power.
                let _ = std::fs::OpenOptions::new().write(true).open(&part).and_then(|f| f.sync_all());
                std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
            }
            touch(&target);
            if core.epoch() == epoch {
                let sharp = me.upgrade().and_then(|s| s.known_weight(&key)).is_some_and(|w| w.sharp());
                core.cache.set_light(source, LightCopy { file: target.clone(), sharp });
            }
            // A copy that came by itself is no change of the film, so the project is not marked as changed for it.
            if h.asked() {
                core.learn(epoch, media, &m.path, MediaPatch { proxy: Some(target.to_string_lossy().into_owned()), ..Default::default() });
            } else {
                core.bus.send(&Event::Media { media });
            }
            if let Some(s) = me.upgrade() {
                s.player().refresh();
                s.tidy_light();
            }
            Ok(json!({ "media": media, "proxy": target }))
        })
    }

    /// Looks up the copies that are there already, and makes missing ones for heavy films when that is wanted. None is every
    /// film of the project.
    pub(crate) fn lighten(&self, media: Option<Vec<Id>>, strict: bool) {
        let me = self.me();
        self.quiet.start(Ask { title: "Light copies".into(), kind: "copies", ..Default::default() }, move |_| {
            let s = me.upgrade().ok_or("closed")?;
            let (p, epoch) = (s.project(), s.project_id());
            // What is on the timeline comes first.
            let used: HashSet<Id> = p.active().tracks.iter().flat_map(|t| &t.clips).filter_map(|c| shown(&p, &c.content)).collect();
            let mut films: Vec<MediaItem> = p.media.iter().filter(|m| m.kind == MediaKind::Video && !m.info.has_alpha && media.as_ref().is_none_or(|l| l.contains(&m.id))).map(|m| (**m).clone()).collect();
            films.sort_by_key(|m| !used.contains(&m.id));
            let mut found = false;
            films.retain(|m| {
                let path = Path::new(&m.path);
                if !path.is_file() || s.cache().light(m).is_some_and(|c| whole(&c.file)) {
                    return false;
                }
                let key = file_key(path);
                let file = s.light_dir().join(format!("{key}-2.mp4"));
                if !whole(&file) {
                    return true;
                }
                touch(&file);
                if s.project_id() == epoch {
                    s.cache().set_light(path, LightCopy { file, sharp: s.known_weight(&key).is_some_and(|w| w.sharp()) });
                    found = true;
                }
                false
            });
            if found {
                s.player().refresh();
            }
            if films.is_empty() || !s.lightens() {
                return Ok(Json::Null);
            }
            let me = s.me();
            s.quiet.start(Ask { title: "Weigh".into(), kind: "weigh", automatic: true, ..Default::default() }, move |h| {
                for m in &films {
                    if !h.progress(0.0, "") {
                        break;
                    }
                    let s = me.upgrade().ok_or("closed")?;
                    if s.project_id() != epoch {
                        break;
                    }
                    s.weigh(m, strict, h);
                }
                Ok(Json::Null)
            });
            Ok(Json::Null)
        });
    }

    fn weigh(&self, m: &MediaItem, strict: bool, h: &JobHandle) {
        let path = Path::new(&m.path);
        let key = file_key(path);
        let weight = self.known_weight(&key).or_else(|| {
            let w = weigh(path, h).ok()?;
            let file = self.weight_file(&key);
            let _ = std::fs::create_dir_all(file.parent()?);
            let _ = vv_core::persist::write_atomic(&file, &serde_json::to_vec(&w).ok()?);
            Some(w)
        });
        if weight.is_some_and(|w| w.heavy(strict)) && self.lightens() && self.room_for_light() && self.jobs.under_way("proxy", m.id).is_none() {
            self.start_light(m.id, true);
        }
    }

    /// Whether another copy may start by itself: the ones in use leave some of the limit, and the disk has room.
    fn room_for_light(&self) -> bool {
        let dir = self.light_dir();
        let _ = std::fs::create_dir_all(&dir);
        let used: u64 = entries(&dir).iter().filter(|e| self.light_in_use(&e.path)).map(|e| e.bytes).sum();
        used < self.light_limit() && free_space(&dir).is_none_or(|f| f > LEAVE_FREE)
    }

    fn light_in_use(&self, file: &Path) -> bool {
        self.project().media.iter().any(|m| m.proxy.as_deref().map(Path::new) == Some(file) || self.cache().light(m).is_some_and(|c| c.file == file))
    }

    fn tidy_light(&self) {
        tidy(&self.light_dir(), self.light_limit(), FRESH, |f| self.light_in_use(f));
        tidy(&self.folders().cache.join("weights"), 4 << 20, FRESH, |_| false);
    }

    /// Tells other windows that the copies of this project are in use.
    fn hold_light(&self) {
        for c in self.project().media.iter().filter_map(|m| self.cache().light(m)) {
            touch(&c.file);
        }
    }

    fn exporting(&self) -> bool {
        let list = self.exports();
        let any = |s: ExportState| list.iter().any(|j| j.state == s);
        any(ExportState::Running) || any(ExportState::Waiting) && !any(ExportState::Paused)
    }

    /// The films under the playhead.
    fn on_screen(&self) -> Vec<Id> {
        let (p, frame) = (self.project(), self.player().state().frame);
        p.active().tracks.iter().flat_map(|t| &t.clips).filter(|c| c.contains(frame)).filter_map(|c| shown(&p, &c.content)).collect()
    }
}

/// Whether a light copy is there and can be opened.
fn whole(copy: &Path) -> bool {
    copy.is_file() && VideoReader::open(copy, ReadOptions { threads: 1 }).is_ok()
}

/// The media item whose picture a clip shows.
fn shown(p: &vv_core::Project, c: &Content) -> Option<Id> {
    crate::media::source(p, c).map(|s| s.0)
}

/// Says how long work stands still after playback dropped a picture. Work that makes it drop pictures again and again waits
/// longer each time.
struct Drops {
    seen: u64,
    until: Option<Instant>,
    wait: Duration,
}

const CALM: Duration = Duration::from_secs(4);

impl Drops {
    fn new() -> Drops {
        Drops { seen: 0, until: None, wait: CALM }
    }

    /// True while work stands still. `now` is the time of `dropped`.
    fn hold(&mut self, playing: bool, dropped: u64, now: Instant) -> bool {
        if !playing {
            *self = Drops::new();
            return false;
        }
        let more = dropped > self.seen;
        self.seen = dropped;
        if more {
            if self.until.is_some_and(|u| u <= now) {
                self.wait = (self.wait * 2).min(CALM * 16);
            }
            self.until = Some(now + self.wait);
        }
        self.until.is_some_and(|u| u > now)
    }
}

/// How long nobody plays, moves the playhead, edits or has pictures read before the memory for them is given back.
const SLEEP: Duration = Duration::from_secs(60);

/// Finds the moment when nothing has happened for [`SLEEP`]. It comes once, and again after the next bit of work.
struct Rest<K> {
    last: K,
    since: Instant,
    told: bool,
}

impl<K: PartialEq> Rest<K> {
    fn due(&mut self, seen: K, busy: bool, now: Instant) -> bool {
        if busy || seen != self.last {
            (self.last, self.since, self.told) = (seen, now, false);
        }
        !self.told && now.saturating_duration_since(self.since) >= SLEEP && {
            self.told = true;
            true
        }
    }
}

/// Holds back what nobody waits for while a film is exported or playback drops pictures, and looks after the light copies.
/// Every message wakes it.
pub(crate) fn watch(me: Weak<Session>, wake: Receiver<()>) {
    let (mut drops, mut told, mut held) = (Drops::new(), HashSet::new(), Instant::now());
    let mut pause = Duration::from_secs(1);
    let mut rest = Rest { last: Default::default(), since: Instant::now(), told: false };
    loop {
        if wake.recv_timeout(pause) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
        while wake.try_recv().is_ok() {}
        let Some(s) = me.upgrade() else { return };
        let state = s.player().state();
        if state.playing && !s.light.played.swap(true, Ordering::Relaxed) {
            s.lighten(None, false);
        }
        let exporting = s.exporting();
        let slow = drops.hold(state.playing, state.dropped, Instant::now());
        s.hold_back(if exporting { Some(FOR_EXPORT) } else { slow.then_some(FOR_PLAYBACK) });
        if slow && s.lightens() {
            let new: Vec<Id> = s.on_screen().into_iter().filter(|m| told.insert((s.project_id(), *m))).collect();
            if !new.is_empty() {
                s.lighten(Some(new), true);
            }
        }
        if held.elapsed() > FRESH / 4 {
            s.hold_light();
            held = Instant::now();
        }
        s.cache().tidy();
        let seen = (s.seen(), state.frame, s.cache().decoded.load(Ordering::Relaxed));
        if rest.due(Some(seen), state.playing || exporting, Instant::now()) {
            s.sleep();
        }
        pause = Duration::from_millis(if state.playing || exporting { 150 } else { 1000 });
    }
}

struct Entry {
    path: PathBuf,
    bytes: u64,
    used: SystemTime,
}

/// What lies in a folder. A folder in it counts with everything directly inside.
fn entries(dir: &Path) -> Vec<Entry> {
    let list = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|e| Some((e.path(), e.metadata().ok()?)));
    list(dir)
        .map(|(path, m)| {
            let bytes = if m.is_dir() { list(&path).map(|(_, m)| m.len()).sum() } else { m.len() };
            Entry { path, bytes, used: m.modified().unwrap_or(SystemTime::UNIX_EPOCH) }
        })
        .collect()
}

/// Removes what nobody used for the longest time until the folder holds no more than `limit` bytes. What was used within
/// `fresh`, and what `keep` names, stays. Unfinished files that nobody writes any more always go.
pub(crate) fn tidy(dir: &Path, limit: u64, fresh: Duration, keep: impl Fn(&Path) -> bool) {
    let mut list = entries(dir);
    let part = |e: &Entry| e.path.file_name().is_some_and(|n| n.to_string_lossy().contains(".part"));
    let mut total: u64 = list.iter().map(|e| e.bytes).sum();
    list.sort_by_key(|e| (!part(e), e.used));
    for e in list {
        let age = e.used.elapsed().unwrap_or_default();
        let goes = if part(&e) { age > FRESH } else { total > limit && age >= fresh && !keep(&e.path) };
        if goes {
            let gone = if e.path.is_dir() { std::fs::remove_dir_all(&e.path) } else { std::fs::remove_file(&e.path) };
            total -= if gone.is_ok() { e.bytes } else { 0 };
        }
    }
}

/// Marks a file or folder as used now.
pub(crate) fn touch(path: &Path) {
    // A folder opens for reading only.
    let open = if path.is_dir() { std::fs::File::open(path) } else { std::fs::File::options().append(true).open(path) };
    if let Ok(f) = open {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Bytes that are free for this program where `dir` is. None when the system does not say.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn free_space(dir: &Path) -> Option<u64> {
    use std::ffi::{CString, c_char, c_int, c_ulong};
    use std::os::unix::ffi::OsStrExt;
    /// The beginning of `struct statvfs`. Counts of blocks have 64 bits on Linux and 32 on macOS.
    #[repr(C)]
    struct Stat {
        block: c_ulong,
        fragment: c_ulong,
        blocks: Count,
        free: Count,
        available: Count,
        rest: [u64; 16],
    }
    #[cfg(target_os = "linux")]
    type Count = u64;
    #[cfg(target_os = "macos")]
    type Count = u32;
    unsafe extern "C" {
        fn statvfs(path: *const c_char, out: *mut Stat) -> c_int;
    }
    let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut s = std::mem::MaybeUninit::<Stat>::zeroed();
    // SAFETY: the path ends with a zero byte, and the buffer is larger than what the system writes.
    let s = unsafe { if statvfs(path.as_ptr(), s.as_mut_ptr()) != 0 { return None } else { s.assume_init() } };
    let _ = (s.block, s.blocks, s.free, s.rest);
    Some(s.available as u64 * s.fragment as u64)
}

#[cfg(windows)]
fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(path: *const u16, available: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // SAFETY: the path ends with a zero, and the two numbers that are not wanted may be null.
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut available, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(available)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn free_space(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
pub(crate) mod common;

#[cfg(test)]
mod tests {
    use super::common::{Film, Room, film, until};
    use super::*;
    use crate::{ExportRequest, JobInfo, JobState};
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use vv_core::edit::{NewClip, Placement};
    use vv_core::{Command, ParamMap, TrackKind, Value};
    use vv_media::ExportSettings;
    use vv_render::Options;

    const HEAVY: Weight = Weight { speed: 20.0, rate: 25.0, reach: 0.1 };
    const EASY: Weight = Weight { speed: 900.0, rate: 25.0, reach: 0.02 };

    /// A film of one colour whose weight is already known, so that the speed of this computer does not matter.
    fn weighed(room: &Room, name: &str, color: [f32; 3], frames: i64, w: Weight) -> PathBuf {
        let path = room.dir.join(name);
        plain(&path, color, frames);
        let file = room.session.weight_file(&file_key(&path));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, serde_json::to_vec(&w).unwrap()).unwrap();
        path
    }

    fn plain(path: &Path, c: [f32; 3], frames: i64) {
        film(path, &Film { width: 320, height: 180, fps: 25, frames, keys: 1.0, sound: false }, 0.0, |_| vv_frame::Frame::filled(320, 180, [c[0], c[1], c[2], 1.0]));
    }

    fn copies(s: &Session) -> Vec<JobInfo> {
        s.jobs().into_iter().filter(|j| j.kind == "proxy").collect()
    }

    fn settled(s: &Session) {
        until("the small work", 20, || s.quiet.list().iter().all(|j| j.state.is_over()));
    }

    const RED: [f32; 3] = [0.7, 0.02, 0.02];
    const GREEN: [f32; 3] = [0.02, 0.5, 0.02];

    fn is_red(f: &vv_frame::Frame) -> bool {
        let p = f.at(f.width() / 2, f.height() / 2);
        assert!(p[0].max(p[1]) > 0.2, "neither colour: {p:?}");
        p[0] > p[1]
    }

    #[test]
    fn a_heavy_film_gets_a_copy_by_itself_and_the_finished_film_never_uses_it() {
        let room = Room::new();
        let s = &room.session;
        room.create(320, 180, 25);
        s.set_auto_light(true);
        let (heavy, easy) = (weighed(&room, "heavy.mp4", GREEN, 50, HEAVY), weighed(&room, "easy.mp4", GREEN, 50, EASY));
        let (m, light) = (room.import(&heavy), room.import(&easy));
        let clip = room.place(m, 0, 0.0, 2.0);
        s.save(Some(&room.dir.join("film.vvproj"))).unwrap();
        until("the light copy", 20, || s.light_copy(m).is_some() && copies(s).iter().all(|j| j.state.is_over()));
        settled(s);
        let list = copies(s);
        assert_eq!((list.len(), list[0].title.as_str(), list[0].media, list[0].automatic, list[0].state), (1, "Make a light copy of heavy.mp4", Some(m), true, JobState::Done));
        assert_eq!(list[0].note, WHY);
        assert_eq!(s.light_copy(light), None);
        assert!(!s.is_dirty() && s.project().media(m).unwrap().proxy.is_none(), "a copy that came by itself is no change of the film");

        // A red mark in place of the copy shows where a picture came from.
        let copy = s.light_copy(m).unwrap();
        plain(&copy, RED, 50);
        s.cache().forget(&copy);
        s.core_preview().clear();
        let q = s.project().active_sequence;
        assert!(is_red(&s.render_frame(q, 10, Options { draft: true, ..Default::default() })));
        assert!(!is_red(&s.render_frame(q, 10, Options::default())));
        assert!(s.project().find_clip(clip).is_some());
        let out = room.dir.join("out.mp4");
        let settings = ExportSettings { audio: None, speed: "ultrafast".into(), ..Default::default() };
        let id = s.export(ExportRequest { sequence: q, path: out.clone(), settings, range: None, burn_captions: true, caption_files: vec![], loudness: None, overwrite: true }).unwrap();
        assert_eq!(s.wait_export(id, &|_| true).unwrap().state, ExportState::Done);
        let mut r = VideoReader::open(&out, ReadOptions::default()).unwrap();
        for at in [0.1, 1.0, 1.9] {
            assert!(!is_red(&r.frame(at, None, ColorMode::Rec709).unwrap()));
        }

        // Another session of the same computer finds the copy without making it again.
        let other = Session::new(s.folders().clone());
        other.open(&room.dir.join("film.vvproj")).unwrap();
        until("the copy that is there", 20, || other.light_copy(m).is_some());
        assert!(copies(&other).is_empty());
    }

    #[test]
    fn copies_start_by_themselves_only_when_wanted_and_when_somebody_looks() {
        let room = Room::new();
        let s = &room.session;
        room.create(320, 180, 25);
        // A server that runs alone.
        let m = room.import(&weighed(&room, "a.mp4", GREEN, 25, HEAVY));
        room.place(m, 0, 0.0, 1.0);
        settled(s);
        assert!(copies(s).is_empty() && s.auto_light());
        // Turned off by the person.
        s.set_auto_light(false);
        s.set_person_present(true);
        room.import(&weighed(&room, "b.mp4", GREEN, 25, HEAVY));
        s.player().play();
        std::thread::sleep(Duration::from_millis(300));
        s.player().pause();
        settled(s);
        assert!(copies(s).is_empty() && !s.auto_light());
        // One that is asked for is made all the same, and the project names it.
        let j = s.wait_job(s.make_proxy(m), &|_| true).unwrap();
        assert_eq!((j.state, j.automatic), (JobState::Done, false));
        assert_eq!(s.project().media(m).unwrap().proxy.as_deref().map(PathBuf::from), s.light_copy(m));
        s.set_auto_light(true);
        until("the other copy", 20, || copies(s).len() == 2 && copies(s).iter().all(|j| j.state == JobState::Done));
    }

    #[test]
    fn what_is_asked_for_takes_over_the_job_that_waits() {
        let room = Room::new();
        let s = &room.session;
        room.create(320, 180, 25);
        s.set_auto_light(true);
        let m = room.import(&weighed(&room, "a.mp4", GREEN, 25, HEAVY));
        let first = || copies(s).first().map(|j| j.id);
        // The film is short, so the brake goes on before the copy is asked for.
        s.jobs.brake(Some("Waits"));
        until("the automatic job", 20, || first().is_some());
        let id = s.make_proxy(m);
        assert_eq!(Some(id), first());
        assert_eq!(s.jobs.wait(id, &|_| true).unwrap().state, JobState::Done);
        assert_eq!(copies(s).len(), 1);
    }

    #[test]
    fn copies_in_use_fill_the_limit_and_stay() {
        let room = Room::new();
        let s = &room.session;
        room.create(320, 180, 25);
        s.set_light_limit(1);
        s.set_auto_light(true);
        let a = room.import(&weighed(&room, "a.mp4", GREEN, 25, HEAVY));
        until("the first copy", 20, || s.light_copy(a).is_some() && copies(s).iter().all(|j| j.state.is_over()));
        let b = room.import(&weighed(&room, "b.mp4", RED, 25, HEAVY));
        settled(s);
        assert_eq!((copies(s).len(), s.light_copy(b)), (1, None));
        assert!(s.light_copy(a).unwrap().is_file() && s.light_space().0 == 1);
    }

    #[test]
    fn a_damaged_copy_is_never_shown_and_is_made_again() {
        let room = Room::new();
        let s = &room.session;
        room.create(320, 180, 25);
        let m = room.import(&weighed(&room, "a.mp4", GREEN, 50, HEAVY));
        let make = || s.wait_job(s.make_proxy(m), &|_| true).unwrap().state;
        assert_eq!(make(), JobState::Done);
        let copy = s.light_copy(m).unwrap();
        let good = std::fs::read(&copy).unwrap();
        let item = s.project().media(m).unwrap().clone();
        let shown = |at: f64| s.cache().picture(&item, at, (320, 180), ColorMode::Rec709, crate::cache::Need::Quick);
        // What a computer leaves behind when it loses its power, or a disk that goes bad.
        for (n, bad) in [vec![], good[..200].to_vec(), vec![0; good.len()]].into_iter().enumerate() {
            std::fs::write(&copy, &bad).unwrap();
            s.cache().clear();
            s.cache().forget(&copy);
            assert!(!is_red(&shown(1.0).expect("the original stands in for it")), "{n}");
            assert_eq!(s.light_copy(m), None);
            // The small pictures of a clip come from the copy too.
            until("a small picture", 20, || s.thumbnail(m, 0.2 * n as f64 + 0.1, 48).is_some());
            assert_eq!(make(), JobState::Done);
            assert_eq!(s.light_copy(m).as_ref(), Some(&copy));
            assert!(std::fs::read(&copy).unwrap().len() > good.len() / 2 && shown(1.0).is_some(), "it is whole again");
        }
        // A session that finds a damaged copy makes a new one by itself.
        s.save(Some(&room.dir.join("film.vvproj"))).unwrap();
        std::fs::write(&copy, b"").unwrap();
        let other = Session::new(s.folders().clone());
        other.set_auto_light(true);
        other.open(&room.dir.join("film.vvproj")).unwrap();
        until("the new copy", 20, || whole(&copy) && copies(&other).iter().any(|j| j.state == JobState::Done));
    }

    /// Counts for as long as it may, a step each millisecond.
    fn steady(s: &Session) -> (JobId, Arc<AtomicUsize>, Arc<AtomicBool>) {
        let (n, end) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (m, e) = (n.clone(), end.clone());
        let id = s.run_spare_job("Read for the search", "search", None, move |h| {
            while !e.load(Ordering::Relaxed) && h.progress(0.5, "") {
                m.fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(Json::Null)
        });
        (id, n, end)
    }

    fn solid(s: &Session, frames: i64) -> Id {
        let track = s.project().active().tracks.iter().find(|t| t.kind == TrackKind::Video).unwrap().id;
        let params: ParamMap = [("color".to_string(), Value::Text("#204060".into()).into())].into_iter().collect();
        let clip = NewClip { duration: Some(frames), params, ..NewClip::new(Content::Generator { kind: "solid".into() }, 0) };
        s.apply("user", Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap().first()
    }

    #[test]
    fn work_that_nobody_waits_for_stands_still_during_an_export_and_goes_on_afterwards() {
        let room = Room::new();
        let s = &room.session;
        room.create(640, 360, 25);
        solid(s, 1500);
        let state = |id: JobId| s.jobs().into_iter().find(|j| j.id == id).unwrap();
        let (id, n, end) = steady(s);
        until("the work", 10, || n.load(Ordering::Relaxed) > 10);
        let settings = ExportSettings { speed: "slower".into(), ..Default::default() };
        let film = s.export(ExportRequest { sequence: s.project().active_sequence, path: room.dir.join("o.mp4"), settings, range: None, burn_captions: true, caption_files: vec![], loudness: None, overwrite: true }).unwrap();
        until("standing still", 10, || state(id).state == JobState::Waiting);
        let (at, note) = (n.load(Ordering::Relaxed), state(id).note);
        // What the person asks for in the meantime is not held back.
        let asked = s.run_job("Asked for", "generate", |h| (0..20).all(|_| h.progress(0.5, "")).then_some(Json::Null).ok_or("stopped".into()));
        assert_eq!(s.wait_job(asked, &|_| true).unwrap().state, JobState::Done);
        let exporting = s.exporting();
        assert!(!exporting || (n.load(Ordering::Relaxed), note.as_str()) == (at, FOR_EXPORT));
        // While the export is paused the work goes on.
        s.pause_export(film, true);
        until("going on", 10, || n.load(Ordering::Relaxed) > at + 5);
        s.pause_export(film, false);
        until("standing still again", 10, || state(id).state == JobState::Waiting || !s.exporting());
        s.cancel_export(film);
        let at = n.load(Ordering::Relaxed);
        until("the work after the export", 10, || n.load(Ordering::Relaxed) > at + 5 && state(id).state == JobState::Running);
        end.store(true, Ordering::Relaxed);
        until("the end", 10, || state(id).state == JobState::Done);
    }

    #[test]
    fn work_that_nobody_waits_for_stands_still_while_playback_drops_pictures() {
        let room = Room::new();
        let s = &room.session;
        // Far more to draw than any computer can in time.
        room.create(3840, 2160, 60);
        let clip = solid(s, 6000);
        for _ in 0..12 {
            s.apply("user", Command::AddEffect { target: vv_core::edit::Target::Clip { id: clip }, kind: "fog".into(), params: Default::default(), index: None }).unwrap();
        }
        s.player().set_quality(1.0);
        let state = |id: JobId| s.jobs().into_iter().find(|j| j.id == id).unwrap();
        let (id, n, end) = steady(s);
        until("the work", 10, || n.load(Ordering::Relaxed) > 10);
        s.player().play();
        until("standing still", 30, || state(id).state == JobState::Waiting);
        assert!(s.player().state().dropped > 0 && state(id).note == FOR_PLAYBACK);
        s.player().pause();
        until("going on", 10, || state(id).state == JobState::Running);
        end.store(true, Ordering::Relaxed);
        until("the end", 10, || state(id).state == JobState::Done);
    }

    #[test]
    fn far_full_pictures_make_a_film_slow_to_reach() {
        let room = Room::new();
        let measure = |name: &str, keys: f64| {
            let path = room.dir.join(name);
            film(&path, &Film { width: 640, height: 360, fps: 50, frames: 1000, keys, sound: false }, 0.0, |n| super::common::square(640, 360, [n as f64 % 600.0, 90.0], [n as f64, 0.0]));
            let out = Arc::new(parking_lot::Mutex::new(None));
            let o = out.clone();
            let id = room.session.run_job("w", "weigh", move |h| {
                *o.lock() = Some(weigh(&path, h)?);
                Ok(Json::Null)
            });
            assert_eq!(room.session.wait_job(id, &|_| true).unwrap().state, JobState::Done);
            let w = out.lock().unwrap();
            println!("{name}: {w:?}");
            w
        };
        let (near, far) = (measure("near.mp4", 0.2), measure("far.mp4", 1000.0));
        assert!(far.reach > near.reach * 20.0, "{far:?} {near:?}");
        assert!(near.rate == 50.0 && near.speed > 50.0);
        assert!(!EASY.heavy(false) && HEAVY.heavy(false));
        let edge = Weight { speed: 100.0, rate: 25.0, reach: 0.05 };
        assert!(!edge.heavy(false) && edge.heavy(true));
    }

    #[test]
    fn memory_is_given_back_once_after_a_rest() {
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let mut r = Rest { last: 0, since: t, told: false };
        let due: Vec<u64> = (0..400).filter(|s| r.due(if *s < 200 { 1 } else { 2 }, (90..100).contains(s), at(*s))).collect();
        assert_eq!(due, [60, 159, 260]);
    }

    #[test]
    fn a_film_looks_and_sounds_the_same_after_its_memory_was_given_back() {
        let room = Room::new();
        let s = &room.session;
        room.create(320, 180, 25);
        let path = room.dir.join("a.mp4");
        film(&path, &Film { width: 320, height: 180, fps: 25, frames: 50, keys: 1.0, sound: true }, 0.0, |i| {
            super::common::square(320, 180, [30.0 + 4.0 * i as f64, 60.0], [0.0; 2])
        });
        let m = room.import(&path);
        room.place(m, 0, 0.0, 2.0);
        let q = s.project().active_sequence;
        let look = |f: i64| s.render_frame(q, f, Options::default());
        let hear = || {
            let mut out = vec![0.0; 48_000];
            s.cache().sound(&path, 5_000, 48_000, &mut out);
            out
        };
        let (pictures, sound) = ([0, 7, 31, 49].map(&look), hear());
        s.sleep();
        for (f, was) in [0, 7, 31, 49].into_iter().zip(&pictures) {
            assert!(look(f).pixels() == was.pixels(), "frame {f} looks different");
        }
        assert!(hear() == sound && sound.iter().any(|v| *v != 0.0));
    }

    #[test]
    fn work_waits_after_a_dropped_picture_and_longer_when_it_happens_again() {
        let (mut d, t) = (Drops::new(), Instant::now());
        let at = |s: f64| t + Duration::from_secs_f64(s);
        assert!(!d.hold(true, 0, at(0.0)));
        assert!(d.hold(true, 2, at(1.0)) && d.hold(true, 2, at(4.9)));
        assert!(!d.hold(true, 2, at(5.1)), "four quiet seconds are enough the first time");
        assert!(d.hold(true, 3, at(6.0)) && d.hold(true, 3, at(13.0)) && !d.hold(true, 3, at(14.1)));
        assert!(!d.hold(false, 3, at(15.0)));
        assert!(!d.hold(true, 0, at(16.0)), "playing again counts from nothing");
        assert!(d.hold(true, 1, at(16.5)) && !d.hold(true, 1, at(20.6)));
    }

    #[test]
    fn the_oldest_goes_first_and_what_is_in_use_stays() {
        let dir = std::env::temp_dir().join(format!("vv-tidy-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        let old = |name: &str, hours: u64, bytes: usize| {
            std::fs::write(dir.join(name), vec![0; bytes]).unwrap();
            let f = std::fs::File::options().append(true).open(dir.join(name)).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(hours * 3600)).unwrap();
        };
        old("used.mp4", 90, 100);
        old("oldest.mp4", 80, 100);
        old("older.mp4", 70, 100);
        old("old.mp4", 60, 100);
        old("new.mp4", 0, 100);
        old("left.1-2.part.mp4", 5, 100);
        old("now.1-3.part.mp4", 0, 100);
        tidy(&dir, 450, FRESH, |p| p.ends_with("used.mp4"));
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["folder", "new.mp4", "now.1-3.part.mp4", "old.mp4", "used.mp4"]);
        // Nothing but what is in use or fresh is left, although it is still too much.
        tidy(&dir, 0, FRESH, |p| p.ends_with("used.mp4"));
        assert!(dir.join("used.mp4").is_file() && dir.join("new.mp4").is_file() && !dir.join("old.mp4").exists());
        assert!(free_space(&dir).is_none_or(|f| f > 0));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
