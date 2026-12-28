//! Decoded pictures and sound, shared by preview, export and analysis.

use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use vv_audio::SoundSource;
use vv_core::{ColorMode, Id, MediaItem, MediaKind, Project, Sequence};
use vv_frame::Frame;
use vv_media::{AudioReader, ReadOptions, VideoReader};
use vv_render::track::CameraPath;
use vv_render::{ClipBox, Lut, Options, Renderer, Sources};

/// Keeps the most recently used items up to a number of bytes.
pub struct Lru<K, V> {
    map: HashMap<K, (V, usize, u64)>,
    bytes: usize,
    limit: usize,
    tick: u64,
}

impl<K: Hash + Eq + Clone, V: Clone> Lru<K, V> {
    pub fn new(limit: usize) -> Self {
        Lru { map: HashMap::new(), bytes: 0, limit, tick: 0 }
    }

    pub fn get(&mut self, k: &K) -> Option<V> {
        self.tick += 1;
        let t = self.tick;
        self.map.get_mut(k).map(|e| {
            e.2 = t;
            e.0.clone()
        })
    }

    pub fn put(&mut self, k: K, v: V, bytes: usize) {
        self.tick += 1;
        if let Some(old) = self.map.insert(k, (v, bytes, self.tick)) {
            self.bytes -= old.1;
        }
        self.bytes += bytes;
        if self.bytes > self.limit {
            self.shrink(self.limit * 3 / 4);
        }
    }

    /// Forgets the oldest items until this many bytes are left.
    pub fn shrink(&mut self, to: usize) {
        let mut ages: Vec<(u64, K)> = self.map.iter().map(|(k, e)| (e.2, k.clone())).collect();
        ages.sort_by_key(|a| a.0);
        for (_, k) in ages {
            if self.bytes <= to {
                break;
            }
            if let Some(e) = self.map.remove(&k) {
                self.bytes -= e.1;
            }
        }
    }

    pub fn retain(&mut self, f: impl Fn(&K) -> bool) {
        let gone: Vec<K> = self.map.keys().filter(|k| !f(k)).cloned().collect();
        for k in gone {
            if let Some(e) = self.map.remove(&k) {
                self.bytes -= e.1;
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct PictureKey {
    path: PathBuf,
    /// Step on the grid of the file: the number of the source frame in most of them.
    index: i64,
    max: (usize, usize),
    mode: ColorMode,
}

struct Slot {
    reader: VideoReader,
    at: f64,
    used: Instant,
}

impl Slot {
    /// About what it holds: the pictures it keeps for stepping back and those of its decoder.
    fn bytes(&self) -> usize {
        let i = self.reader.info();
        (i.width as usize * i.height as usize * 3 / 2 * 24).min(200 << 20)
    }
}

/// Several readers per file, so two parts of one file can play at once.
#[derive(Default)]
struct Pool {
    idle: HashMap<PathBuf, Vec<Slot>>,
    /// Where readers in use are heading.
    busy: HashMap<PathBuf, Vec<f64>>,
}

/// Several readers per file and rate, so that the parts of a long mix can be read side by side.
#[derive(Default)]
struct SoundPool {
    /// With the block that each would read next without a jump.
    idle: HashMap<(PathBuf, u32), Vec<(i64, AudioReader)>>,
    busy: HashMap<(PathBuf, u32), usize>,
    /// Grows when files are forgotten, so that readers in use are not kept after it.
    age: u64,
}

const READERS_PER_FILE: usize = 4;
const READERS: usize = 24;
/// So many stay open whatever they hold, or a film of large pictures would open its files at every cut.
const READERS_KEPT: usize = 6;

/// Work for a reader at `at` to reach `to`: a little forward is cheap, everything else is a jump.
fn reach(at: f64, to: f64) -> f64 {
    if to >= at - 0.15 && to - at < 3.0 { (to - at).abs() } else { 100.0 }
}

/// A small, quick file that stands for a heavy one while somebody edits.
#[derive(Clone, Debug, PartialEq)]
pub struct LightCopy {
    pub file: PathBuf,
    /// The original gives a single picture quickly, so the standing picture comes from it and is sharp.
    pub sharp: bool,
}

/// What a picture is for, which says whether a light copy will do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// The finished film. Always the original.
    Film,
    /// Playing and scrubbing.
    Quick,
    /// The picture that stands still in the preview.
    Still,
}

type SoundKey = (PathBuf, u32, i64);
const SOUND_BLOCK: i64 = 1 << 15;

pub struct MediaCache {
    pictures: Mutex<Lru<PictureKey, Arc<Frame>>>,
    pool: Mutex<Pool>,
    /// Steps per second that tell the pictures of a file apart.
    grids: Mutex<HashMap<PathBuf, f64>>,
    returned: Condvar,
    sound: Mutex<Lru<SoundKey, Arc<Vec<f32>>>>,
    sound_readers: Mutex<SoundPool>,
    sound_returned: Condvar,
    luts: Mutex<HashMap<String, Arc<Lut>>>,
    mattes: Mutex<Lru<PictureKey, Arc<Frame>>>,
    matte_queue: Mutex<(VecDeque<(MediaItem, f64, (usize, usize))>, HashSet<PictureKey>)>,
    matte_asked: Condvar,
    paths: Mutex<HashMap<PathBuf, (bool, Instant)>>,
    light: Mutex<HashMap<PathBuf, LightCopy>>,
    /// Light copies that could not be read.
    broken: Mutex<HashSet<PathBuf>>,
    camera: Mutex<HashMap<PathBuf, Option<Arc<CameraPath>>>>,
    camera_dir: PathBuf,
    /// Bytes that readers at rest may hold.
    readers: usize,
    /// Threads of each decoder of pictures. 0 is as many as there are cores.
    threads: u32,
    /// A reader that rested this long is closed.
    idle: Duration,
    /// The sequence is kept with its values, so that its address stays its own.
    spectra: Mutex<Lru<(usize, i64, usize), (Vec<f32>, Arc<Sequence>)>>,
    pub decoded: AtomicU64,
    on_matte: Mutex<Option<Arc<dyn Fn(Id) + Send + Sync>>>,
}

/// Memory for decoded pictures: a twelfth of what the computer has, or a sixth of what is free if that is less.
/// Mattes, layers and buffers come on top and take about as much again.
pub(crate) fn memory() -> usize {
    let (total, free) = installed();
    (total / 12).min(free / 6).clamp(320 << 20, 4 << 30)
}

/// Bytes of memory in the computer, and how many are free.
#[cfg(target_os = "linux")]
fn installed() -> (usize, usize) {
    let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let read = |key: &str| info.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)?.parse::<usize>().ok()).map(|k| k * 1024);
    let total = read("MemTotal").unwrap_or(8 << 30);
    (total, read("MemAvailable").unwrap_or(total))
}

#[cfg(windows)]
fn installed() -> (usize, usize) {
    /// MEMORYSTATUSEX
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        size: u32,
        load: u32,
        total: u64,
        free: u64,
        rest: [u64; 5],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }
    let mut s = Status { size: size_of::<Status>() as u32, ..Default::default() };
    // SAFETY: the struct has the layout Windows documents and carries its own size.
    if unsafe { GlobalMemoryStatusEx(&mut s) } == 0 { (8 << 30, 8 << 30) } else { (s.total as usize, s.free as usize) }
}

#[cfg(target_os = "macos")]
fn installed() -> (usize, usize) {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn sysctlbyname(name: *const c_char, old: *mut c_void, old_size: *mut usize, new: *mut c_void, new_size: usize) -> c_int;
    }
    let (mut total, mut size) = (0u64, size_of::<u64>());
    // SAFETY: `hw.memsize` is a 64-bit number, and the size says so.
    let failed = unsafe { sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut total).cast(), &mut size, std::ptr::null_mut(), 0) } != 0;
    let total = if failed { 8 << 30 } else { total as usize };
    // macOS keeps files in memory it could free at once, so what it calls free says little.
    (total, total)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn installed() -> (usize, usize) {
    (8 << 30, 8 << 30)
}

/// Gives pictures back to the system as soon as they are freed. The C library would keep them for the thread that made them,
/// and with some two hundred threads of decoders that doubled the memory of a long film.
fn give_memory_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        use std::ffi::c_int;
        unsafe extern "C" {
            fn mallopt(param: c_int, value: c_int) -> c_int;
        }
        const M_MMAP_THRESHOLD: c_int = -3;
        static ONCE: std::sync::Once = std::sync::Once::new();
        // SAFETY: it only sets from which size on memory is asked from the system. It takes the lock of the allocator.
        ONCE.call_once(|| {
            unsafe { mallopt(M_MMAP_THRESHOLD, 256 << 10) };
        });
    }
}

impl MediaCache {
    pub fn new(camera_dir: PathBuf) -> Arc<Self> {
        give_memory_back();
        Self::with(camera_dir, memory(), 0, Duration::from_secs(60))
    }

    /// One for long work beside this one, which goes through its files once and in order. It has readers of its own, so
    /// that nobody waits for the others' files.
    pub fn beside(&self, limit: usize, threads: u32) -> Arc<Self> {
        let c = Self::with(self.camera_dir.clone(), limit, threads, Duration::from_secs(8));
        *c.light.lock() = self.light.lock().clone();
        c
    }

    fn with(camera_dir: PathBuf, limit: usize, threads: u32, idle: Duration) -> Arc<Self> {
        Arc::new(MediaCache {
            pictures: Mutex::new(Lru::new(limit)),
            pool: Mutex::default(),
            grids: Mutex::default(),
            returned: Condvar::new(),
            sound: Mutex::new(Lru::new(192 << 20)),
            sound_readers: Mutex::default(),
            sound_returned: Condvar::new(),
            luts: Mutex::default(),
            mattes: Mutex::new(Lru::new(limit / 4)),
            matte_queue: Mutex::default(),
            matte_asked: Condvar::new(),
            paths: Mutex::default(),
            light: Mutex::default(),
            broken: Mutex::default(),
            camera: Mutex::default(),
            camera_dir,
            readers: limit,
            threads,
            idle,
            spectra: Mutex::new(Lru::new(8 << 20)),
            decoded: AtomicU64::new(0),
            on_matte: Mutex::new(None),
        })
    }

    /// A folder for what was found out about files, next to the one for camera paths.
    pub fn notes(&self, kind: &str) -> PathBuf {
        self.camera_dir.with_file_name(kind)
    }

    pub fn on_matte(&self, f: Arc<dyn Fn(Id) + Send + Sync>) {
        *self.on_matte.lock() = Some(f);
    }

    /// Checked at most once every two seconds, because this is asked for every clip that is drawn.
    pub fn exists(&self, path: &Path) -> bool {
        let mut p = self.paths.lock();
        if let Some((ok, at)) = p.get(path)
            && at.elapsed() < Duration::from_secs(2)
        {
            return *ok;
        }
        let ok = path.is_file() || vv_media::is_pattern(path);
        p.insert(path.to_path_buf(), (ok, Instant::now()));
        ok
    }

    /// Gives nearly all of the memory back when nobody has worked for a while. What is needed again is read again.
    pub fn sleep(&self) {
        self.pictures.lock().shrink(48 << 20);
        self.mattes.lock().shrink(8 << 20);
        self.sound.lock().shrink(16 << 20);
        vv_frame::free_buffers();
    }

    /// Gives most of the memory back after an export, which reads far more pictures than anybody looks at.
    pub fn rest(&self) {
        let keep = self.pictures.lock().limit / 6;
        self.pictures.lock().shrink(keep);
        self.mattes.lock().shrink(keep / 4);
        vv_frame::free_buffers();
    }

    /// Forgets everything about a file that changed.
    pub fn forget(&self, path: &Path) {
        self.pictures.lock().retain(|k| k.path != path);
        self.mattes.lock().retain(|k| k.path != path);
        self.sound.lock().retain(|k| k.0 != path);
        self.pool.lock().idle.remove(path);
        self.grids.lock().remove(path);
        {
            let mut r = self.sound_readers.lock();
            r.idle.retain(|k, _| k.0 != path);
            r.age += 1;
        }
        self.paths.lock().remove(path);
        self.light.lock().remove(path);
        self.camera.lock().remove(path);
    }

    pub fn clear(&self) {
        self.pictures.lock().retain(|_| false);
        self.mattes.lock().retain(|_| false);
        self.sound.lock().retain(|_| false);
        self.pool.lock().idle.clear();
        self.grids.lock().clear();
        {
            let mut r = self.sound_readers.lock();
            r.idle.clear();
            r.age += 1;
        }
        self.luts.lock().clear();
        self.light.lock().clear();
    }

    pub fn set_light(&self, original: &Path, copy: LightCopy) {
        self.paths.lock().remove(&copy.file);
        self.broken.lock().remove(&copy.file);
        self.light.lock().insert(original.to_path_buf(), copy);
    }

    /// Whether a light copy could not be read. The original stands in for it then.
    pub fn is_broken(&self, copy: &Path) -> bool {
        self.broken.lock().contains(copy)
    }

    /// The light copy that stands for a media item now: one that was made by itself, or the one the project names.
    pub fn light(&self, media: &MediaItem) -> Option<LightCopy> {
        let made = self.light.lock().get(Path::new(&media.path)).cloned();
        made.or_else(|| Some(LightCopy { file: media.proxy.as_deref()?.into(), sharp: false })).filter(|c| self.exists(&c.file) && !self.is_broken(&c.file))
    }

    /// The file a picture comes from.
    fn source(&self, media: &MediaItem, need: Need, tall: usize) -> PathBuf {
        let original = PathBuf::from(&media.path);
        if need == Need::Film || media.kind != MediaKind::Video {
            return original;
        }
        let Some(c) = self.light(media) else { return original };
        let enough = tall <= LIGHT_HEIGHT as usize || !c.sharp || !self.exists(&original);
        if need == Need::Quick || enough { c.file } else { original }
    }

    pub fn picture(&self, media: &MediaItem, seconds: f64, max: (usize, usize), mode: ColorMode, need: Need) -> Option<Arc<Frame>> {
        if media.kind == MediaKind::Audio {
            return None;
        }
        let (path, original) = (self.source(media, need, max.1), Path::new(&media.path));
        let shown = self.read(media, &path, seconds, max, mode);
        if shown.is_some() || path == original || !self.exists(original) {
            return shown;
        }
        self.broken.lock().insert(path.clone());
        self.forget(&path);
        self.read(media, original, seconds, max, mode)
    }

    fn read(&self, media: &MediaItem, path: &Path, seconds: f64, max: (usize, usize), mode: ColorMode) -> Option<Arc<Frame>> {
        if !self.exists(path) {
            return None;
        }
        let (index, at) = self.place(media, path, seconds)?;
        let key = PictureKey { path: path.to_path_buf(), index, max, mode };
        if let Some(f) = self.pictures.lock().get(&key) {
            return Some(f);
        }
        let frame = if media.kind == MediaKind::Image {
            Arc::new(vv_media::read_image(path, Some(max), mode).ok()?)
        } else {
            let mut slot = self.take_reader(path, at)?;
            // Another thread may have decoded it while this one waited for a reader.
            if let Some(f) = self.pictures.lock().get(&key) {
                self.give_reader(path.to_path_buf(), at, slot);
                return Some(f);
            }
            let r = slot.reader.frame(at, Some(max), mode).ok();
            self.decoded.fetch_add(1, Ordering::Relaxed);
            slot.at = at;
            slot.used = Instant::now();
            self.give_reader(path.to_path_buf(), at, slot);
            r?
        };
        self.pictures.lock().put(key, frame.clone(), frame.width() * frame.height() * 16);
        Some(frame)
    }

    /// The step on the grid of a file that covers a moment, and the middle of that step in seconds.
    fn place(&self, media: &MediaItem, path: &Path, seconds: f64) -> Option<(i64, f64)> {
        if media.kind == MediaKind::Image {
            return Some((0, 0.0));
        }
        let known = self.grids.lock().get(path).copied();
        let grid = match known {
            Some(g) => g,
            None => {
                let slot = self.take_reader(path, seconds)?;
                let g = slot.reader.grid();
                self.give_reader(path.to_path_buf(), seconds, slot);
                self.grids.lock().insert(path.to_path_buf(), g);
                g
            }
        };
        // A hair after the frame boundary, so rounding never lands on the frame before.
        let index = (seconds.max(0.0) * grid + 1e-3).floor();
        Some((index as i64, (index + 0.5) / grid))
    }

    fn take_reader(&self, path: &Path, at: f64) -> Option<Slot> {
        let mut p = self.pool.lock();
        let deadline = Instant::now() + Duration::from_millis(400);
        loop {
            let list = p.idle.entry(path.to_path_buf()).or_default();
            let best = (0..list.len()).min_by(|a, b| reach(list[*a].at, at).total_cmp(&reach(list[*b].at, at)).then(list[*a].used.cmp(&list[*b].used)));
            let idle = best.map_or(1000.0, |i| reach(list[i].at, at));
            let count = list.len();
            let working = p.busy.get(path).map_or(&[][..], |b| b);
            let busy = working.iter().map(|b| reach(*b, at)).fold(1000.0, f64::min);
            // Waiting for a reader that is just before the wanted picture beats a jump.
            if busy < 50.0 && busy + 0.05 < idle && Instant::now() < deadline {
                self.returned.wait_for(&mut p, Duration::from_millis(50));
                continue;
            }
            let full = count + working.len() >= READERS_PER_FILE;
            if let Some(i) = best.filter(|_| idle < 50.0 || full) {
                let s = p.idle.get_mut(path).unwrap().swap_remove(i);
                p.busy.entry(path.to_path_buf()).or_default().push(at);
                return Some(s);
            }
            break;
        }
        p.busy.entry(path.to_path_buf()).or_default().push(at);
        drop(p);
        match VideoReader::open(path, ReadOptions { threads: self.threads }) {
            Ok(reader) => Some(Slot { reader, at, used: Instant::now() }),
            Err(_) => {
                self.release(&mut self.pool.lock(), path, at);
                None
            }
        }
    }

    fn release(&self, p: &mut Pool, path: &Path, at: f64) {
        if let Some(b) = p.busy.get_mut(path) {
            if let Some(i) = b.iter().position(|x| *x == at) {
                b.swap_remove(i);
            }
            if b.is_empty() {
                p.busy.remove(path);
            }
        }
        self.returned.notify_all();
    }

    fn give_reader(&self, path: PathBuf, at: f64, slot: Slot) {
        let mut dropped = vec![];
        let mut p = self.pool.lock();
        self.release(&mut p, &path, at);
        let list = p.idle.entry(path).or_default();
        list.push(slot);
        if list.len() > READERS_PER_FILE {
            let i = (0..list.len()).min_by_key(|i| list[*i].used).unwrap();
            dropped.push(list.swap_remove(i));
        }
        let full = |p: &Pool| {
            let all = || p.idle.values().flatten();
            let n = all().count();
            n > READERS || n > READERS_KEPT && all().map(Slot::bytes).sum::<usize>() > self.readers
        };
        while full(&p) {
            let oldest = p.idle.iter().flat_map(|(k, l)| l.iter().enumerate().map(move |(i, s)| (s.used, k, i))).min_by_key(|x| x.0).map(|(_, k, i)| (k.clone(), i));
            let Some((path, i)) = oldest else { break };
            dropped.push(p.idle.get_mut(&path).unwrap().swap_remove(i));
        }
        dropped.extend(self.rested(&mut p));
        drop(p);
        drop(dropped);
    }

    /// Readers that nobody needed for a while. Each holds decoded pictures and up to nine threads.
    fn rested(&self, p: &mut Pool) -> Vec<Slot> {
        let mut out = vec![];
        for list in p.idle.values_mut() {
            out.extend(list.extract_if(.., |s| s.used.elapsed() > self.idle));
        }
        p.idle.retain(|_, l| !l.is_empty());
        out
    }

    /// Closes readers that rested for long. For moments in which nothing is read, so that a window at rest gives them back.
    pub fn tidy(&self) {
        let old = self.rested(&mut self.pool.lock());
        drop(old);
    }

    pub fn sound(&self, path: &Path, start: i64, rate: u32, out: &mut [f32]) {
        out.fill(0.0);
        if !self.exists(path) {
            return;
        }
        let end = start + out.len() as i64 / 2;
        let mut block = start.div_euclid(SOUND_BLOCK);
        while block * SOUND_BLOCK < end {
            if let Some(data) = self.sound_block(path, rate, block) {
                let base = block * SOUND_BLOCK;
                let (a, b) = (start.max(base), end.min(base + SOUND_BLOCK));
                let (from, to, len) = (((a - base) * 2) as usize, ((a - start) * 2) as usize, ((b - a) * 2) as usize);
                out[to..to + len].copy_from_slice(&data[from..from + len]);
            }
            block += 1;
        }
    }

    fn sound_block(&self, path: &Path, rate: u32, block: i64) -> Option<Arc<Vec<f32>>> {
        if block < 0 {
            return None;
        }
        let key = (path.to_path_buf(), rate, block);
        if let Some(d) = self.sound.lock().get(&key) {
            return Some(d);
        }
        let file = (path.to_path_buf(), rate);
        let (found, age) = {
            let mut r = self.sound_readers.lock();
            loop {
                // Reading on is cheap. For a jump the one that rested longest is taken, which stands first.
                let way = |x: &(i64, AudioReader)| if (0..4).contains(&(block - x.0)) { block - x.0 } else { 100 };
                if let Some(x) = r.idle.get_mut(&file).and_then(|l| (0..l.len()).min_by_key(|i| way(&l[*i])).map(|i| l.remove(i))) {
                    *r.busy.entry(file.clone()).or_default() += 1;
                    break (Some(x.1), r.age);
                }
                if r.busy.get(&file).is_none_or(|n| *n < READERS_PER_FILE) {
                    *r.busy.entry(file.clone()).or_default() += 1;
                    break (None, r.age);
                }
                self.sound_returned.wait(&mut r);
            }
        };
        let reader = found.or_else(|| AudioReader::open(path, rate).ok());
        let read = reader.and_then(|mut reader| {
            // Another thread may have read it meanwhile.
            let known = self.sound.lock().get(&key);
            let data = known.or_else(|| {
                let mut data = vec![0.0; SOUND_BLOCK as usize * 2];
                reader.read(block * SOUND_BLOCK, &mut data).ok()?;
                let data = Arc::new(data);
                self.sound.lock().put(key, data.clone(), data.len() * 4);
                Some(data)
            });
            Some((reader, data))
        });
        let mut r = self.sound_readers.lock();
        if let Some(n) = r.busy.get_mut(&file) {
            *n -= 1;
            if *n == 0 {
                r.busy.remove(&file);
            }
        }
        let mut gone = None;
        let data = read.and_then(|(reader, data)| {
            if r.age == age {
                if r.idle.values().map(Vec::len).sum::<usize>() > 48 {
                    gone = Some(std::mem::take(&mut r.idle));
                }
                r.idle.entry(file).or_default().push((block + 1, reader));
            }
            data
        });
        drop(r);
        self.sound_returned.notify_all();
        drop(gone);
        data
    }

    fn matte_key(&self, media: &MediaItem, seconds: f64, max: (usize, usize)) -> Option<PictureKey> {
        let path = PathBuf::from(&media.path);
        let (index, _) = self.place(media, &path, seconds)?;
        Some(PictureKey { path, index, max, mode: ColorMode::Rec709 })
    }

    fn matte(&self, media: &MediaItem, seconds: f64, max: (usize, usize), wait: bool) -> Option<Arc<Frame>> {
        let key = self.matte_key(media, seconds, max)?;
        let index = key.index;
        if let Some(m) = self.mattes.lock().get(&key) {
            return Some(m);
        }
        if wait {
            return self.make_matte(media, seconds, max, key);
        }
        {
            let mut q = self.matte_queue.lock();
            if q.1.insert(key.clone()) {
                q.0.push_back((media.clone(), seconds, max));
                if q.0.len() > 8
                    && let Some((m, s, x)) = q.0.pop_front()
                {
                    if let Some(k) = self.matte_key(&m, s, x) {
                        q.1.remove(&k);
                    }
                }
                self.matte_asked.notify_one();
            }
        }
        let mut m = self.mattes.lock();
        (1..=12).flat_map(|d| [index - d, index + d]).find_map(|i| m.get(&PictureKey { index: i, ..key.clone() }))
    }

    fn make_matte(&self, media: &MediaItem, seconds: f64, max: (usize, usize), key: PictureKey) -> Option<Arc<Frame>> {
        let f = self.picture(media, seconds, max, ColorMode::Rec709, Need::Film)?;
        let m = Arc::new(vv_ai::matte::subject(&f, f.size())?);
        self.mattes.lock().put(key, m.clone(), m.width() * m.height() * 16);
        Some(m)
    }

    /// Waits until a background removal is asked for, and no longer than `most`.
    pub fn wait_matte(&self, most: Duration) {
        let mut q = self.matte_queue.lock();
        if q.0.is_empty() {
            self.matte_asked.wait_for(&mut q, most);
        }
    }

    /// Runs one waiting background removal. Returns false when there was none.
    pub fn work_matte(&self) -> bool {
        let Some((media, seconds, max)) = self.matte_queue.lock().0.pop_back() else { return false };
        let Some(key) = self.matte_key(&media, seconds, max) else { return true };
        self.make_matte(&media, seconds, max, key.clone());
        self.matte_queue.lock().1.remove(&key);
        let f = self.on_matte.lock().clone();
        if let Some(f) = f {
            f(media.id);
        }
        true
    }

    fn camera_file(&self, path: &Path) -> PathBuf {
        self.camera_dir.join(format!("{}.json", file_key(path)))
    }

    pub fn camera_path(&self, path: &Path) -> Option<Arc<CameraPath>> {
        let mut c = self.camera.lock();
        c.entry(path.to_path_buf())
            .or_insert_with(|| std::fs::read(self.camera_file(path)).ok().and_then(|d| serde_json::from_slice(&d).ok()).map(Arc::new))
            .clone()
    }

    pub fn set_camera_path(&self, path: &Path, c: CameraPath) -> std::io::Result<()> {
        vv_core::persist::write_atomic(&self.camera_file(path), &serde_json::to_vec(&c)?)?;
        self.camera.lock().insert(path.to_path_buf(), Some(Arc::new(c)));
        Ok(())
    }

    /// A .cube file, or a look of the library by its id.
    fn lut(&self, name: &str) -> Option<Arc<Lut>> {
        if let Some(l) = self.luts.lock().get(name) {
            return Some(l.clone());
        }
        let text = std::fs::read_to_string(name).ok().or_else(|| vv_library::cube(name))?;
        let lut = Arc::new(Lut::parse_cube(&text).ok()?);
        self.luts.lock().insert(name.to_string(), lut.clone());
        Some(lut)
    }
}

/// Names cache files by path, size and time, so a changed file gets new ones.
pub fn file_key(path: &Path) -> String {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    if let Ok(m) = std::fs::metadata(path) {
        m.len().hash(&mut h);
        m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis()).hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

/// Short side of a light copy in pixels.
pub const LIGHT_HEIGHT: u32 = 540;

/// What the renderer sees. Preview uses light copies and shows subject cut-outs when they are ready. Export waits for exact ones.
pub struct View {
    pub cache: Arc<MediaCache>,
    pub exact: bool,
}

impl Sources for View {
    fn picture(&self, media: &MediaItem, seconds: f64, max: (usize, usize), mode: ColorMode) -> Option<Arc<Frame>> {
        self.cache.picture(media, seconds, max, mode, if self.exact { Need::Film } else { Need::Quick })
    }

    fn lut(&self, path: &str) -> Option<Arc<Lut>> {
        self.cache.lut(path)
    }

    fn subject(&self, media: &MediaItem, seconds: f64, max: (usize, usize)) -> Option<Arc<Frame>> {
        self.cache.matte(media, seconds, max, self.exact)
    }

    fn spectrum(&self, project: &Project, sequence: Id, seconds: f64, bands: usize) -> Vec<f32> {
        let Some(s) = project.sequence(sequence) else { return vec![0.0; bands] };
        let rate = s.settings.sample_rate;
        let key = (Arc::as_ptr(s) as usize, (seconds * 1000.0) as i64, bands);
        if let Some((v, _)) = self.cache.spectra.lock().get(&key) {
            return v;
        }
        const N: usize = 4096;
        let mut mixer = vv_audio::Mixer::new(Arc::new(Sound(self.cache.clone())));
        let mut out = vec![0.0; N * 2];
        mixer.render(project, sequence, (seconds * rate as f64) as i64 - N as i64 / 2, &mut out);
        let v = vv_audio::analysis::spectrum(&vv_audio::analysis::to_mono(&out), rate, bands);
        self.cache.spectra.lock().put(key, (v.clone(), s.clone()), bands * 4 + 64);
        v
    }

    fn stabilization(&self, media: &MediaItem) -> Option<Arc<CameraPath>> {
        self.cache.camera_path(Path::new(&media.path))
    }
}

/// Like the preview's view, for the picture that stands still.
struct Still(View);

impl Sources for Still {
    fn picture(&self, media: &MediaItem, seconds: f64, max: (usize, usize), mode: ColorMode) -> Option<Arc<Frame>> {
        self.0.cache.picture(media, seconds, max, mode, Need::Still)
    }

    fn lut(&self, path: &str) -> Option<Arc<Lut>> {
        self.0.lut(path)
    }

    fn subject(&self, media: &MediaItem, seconds: f64, max: (usize, usize)) -> Option<Arc<Frame>> {
        self.0.subject(media, seconds, max)
    }

    fn spectrum(&self, project: &Project, sequence: Id, seconds: f64, bands: usize) -> Vec<f32> {
        self.0.spectrum(project, sequence, seconds, bands)
    }

    fn stabilization(&self, media: &MediaItem) -> Option<Arc<CameraPath>> {
        self.0.stabilization(media)
    }
}

/// Draws what the preview shows. Drafts, which play and follow the hand, take light copies. The fine picture that stands
/// still is as sharp as it can be without a long wait.
pub(crate) struct Preview {
    quick: Renderer,
    still: Renderer,
}

impl Preview {
    pub fn new(cache: &Arc<MediaCache>) -> Preview {
        let view = || View { cache: cache.clone(), exact: false };
        Preview { quick: Renderer::with_memory(Arc::new(view()), memory() / 6), still: Renderer::with_memory(Arc::new(Still(view())), memory() / 12) }
    }

    pub fn render(&self, project: &Project, sequence: Id, frame: i64, options: Options) -> Frame {
        if options.draft { &self.quick } else { &self.still }.render(project, sequence, frame, options)
    }

    pub fn clip_box(&self, project: &Project, clip: Id, frame: i64) -> Option<ClipBox> {
        self.quick.clip_box(project, clip, frame)
    }

    pub fn on_layer(&self, project: &Project, clip: Id, frame: i64, point: [f64; 2]) -> Option<[f64; 2]> {
        self.quick.on_layer(project, clip, frame, point)
    }

    pub fn clip_at(&self, project: &Project, sequence: Id, frame: i64, point: [f64; 2]) -> Option<Id> {
        self.quick.clip_at(project, sequence, frame, point)
    }

    pub fn clear(&self) {
        self.quick.clear();
        self.still.clear();
    }
}

pub struct Sound(pub Arc<MediaCache>);

impl SoundSource for Sound {
    fn read(&self, media: &MediaItem, start: i64, rate: u32, out: &mut [f32]) {
        if media.info.has_audio { self.0.sound(Path::new(&media.path), start, rate, out) } else { out.fill(0.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::common;

    #[test]
    fn a_lost_file_with_a_percent_sign_is_lost() {
        let c = MediaCache::new(std::env::temp_dir());
        assert!(!c.exists(Path::new("/nowhere/100% done.mp4")));
        assert!(c.exists(Path::new("/nowhere/shot_%05d.png")));
    }

    /// Every reader holds pictures and threads, so a film of many files must not keep them all.
    #[test]
    fn readers_at_rest_are_closed() {
        let dir = std::env::temp_dir().join(format!("vv-readers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("0.mp4");
        let f = common::Film { width: 64, height: 36, fps: 25, frames: 10, keys: 1.0, sound: true };
        common::film(&first, &f, 0.0, |_| Frame::filled(64, 36, [0.5, 0.5, 0.5, 1.0]));
        let files: Vec<PathBuf> = (0..10).map(|i| dir.join(format!("{i}.mp4"))).collect();
        for p in &files[1..] {
            std::fs::copy(&first, p).unwrap();
        }
        let look = |c: &MediaCache| {
            for p in &files {
                let m = crate::media::describe(p).unwrap();
                assert!(c.picture(&m, 0.1, (64, 36), ColorMode::Rec709, Need::Film).is_some());
            }
            c.pool.lock().idle.values().map(Vec::len).sum::<usize>()
        };
        // Ten small readers fit. When there is no room for them, a few stay.
        let c = MediaCache::with(dir.clone(), 64 << 20, 1, Duration::from_millis(500));
        assert_eq!(look(&c), 10);
        c.tidy();
        assert_eq!(c.pool.lock().idle.len(), 10);
        std::thread::sleep(Duration::from_millis(600));
        c.tidy();
        assert_eq!(c.pool.lock().idle.len(), 0);
        assert_eq!(look(&MediaCache::with(dir.clone(), 1000, 1, Duration::from_secs(60))), READERS_KEPT);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn least_recent_goes_first() {
        let mut l = Lru::new(100);
        for i in 0..10 {
            l.put(i, i, 10);
        }
        l.get(&0);
        l.put(10, 10, 10);
        assert_eq!((l.get(&0), l.get(&1), l.get(&10)), (Some(0), None, Some(10)));
        assert!(l.bytes <= 100);
        l.put(10, 11, 50);
        assert_eq!(l.bytes, l.map.values().map(|e| e.1).sum::<usize>());
    }
}
