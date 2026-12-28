//! Sound as stereo floats at one rate, addressed by sample number.

use crate::probe::{Input, Want, c_path, media_info, read_error};
use crate::{Result, ffi, log};
use std::path::{Path, PathBuf};
use vv_core::MediaInfo;

/// Decoders of overlapped or bit-reservoir formats need this much run-up before their output is right.
const RUN_UP: f64 = 0.25;
/// Source samples fed to the resampler before the wanted ones, so that its filter is full.
const WARM: i64 = 1024;
/// Decoded sound kept behind the reading point, in seconds.
const KEEP: f64 = 2.0;
/// Files with float samples can hold anything. Nothing real comes near this, 60 dB over full scale.
const LOUDEST: f32 = 1000.0;

/// Decodes sound as stereo at one rate.
pub struct AudioReader {
    path: PathBuf,
    input: Input,
    info: MediaInfo,
    res: *mut ffi::Res,
    rate: i64,
    source_rate: i64,
    len: i64,
    /// Interleaved stereo that is ready, and the output sample it starts at.
    buf: Vec<f32>,
    start: i64,
    /// Source sample the next decoded frame should start at. None right after a seek.
    next: Option<i64>,
    /// Source sample of the first resampler input since its last reset.
    origin: Option<i64>,
    /// Output samples to drop because they belong to the warm-up.
    drop_until: i64,
    /// Output samples made since the last reset.
    made: i64,
    /// Start of the first sound, when there is no picture to line up with.
    shift: i64,
    grid: Grid,
    /// Decoded but not used yet.
    waiting: Option<Decoded>,
    done: bool,
}

// The pointers are owned, and every use needs `&mut`.
unsafe impl Send for AudioReader {}

impl Drop for AudioReader {
    fn drop(&mut self) {
        unsafe { ffi::vv_res_free(self.res) }
    }
}

/// Where packets start, for files whose clock is too coarse to name a sample (Matroska counts milliseconds).
#[derive(Default, Clone, Copy)]
struct Grid {
    at: i64,
    size: i64,
    /// Source samples per tick of the clock.
    tick: f64,
}

impl Grid {
    fn snap(&self, at: i64) -> i64 {
        if self.tick <= 1.5 || self.size <= 0 {
            return at;
        }
        let near = self.at + ((at - self.at) as f64 / self.size as f64).round() as i64 * self.size;
        if ((near - at).abs() as f64) <= self.tick * 1.1 + 1.0 { near } else { at }
    }
}

struct Decoded {
    ptr: *mut ffi::AvFrame,
    s: ffi::Sound,
}

impl Drop for Decoded {
    fn drop(&mut self) {
        unsafe { ffi::vv_frame_free(self.ptr) }
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

impl AudioReader {
    pub fn open(path: &Path, sample_rate: u32) -> Result<Self> {
        let rate = sample_rate.clamp(1000, 768_000) as i64;
        let mut input = Input::open(path, Want::Audio, 1)?;
        let raw = input.raw_info(None);
        let info = media_info(&raw, path);
        let res = unsafe { ffi::vv_res_new(rate as i32) };
        let mut r = AudioReader {
            path: path.to_path_buf(),
            input,
            info,
            res,
            rate,
            source_rate: raw.sample_rate.max(1) as i64,
            len: 0,
            buf: vec![],
            start: 0,
            next: None,
            origin: None,
            drop_until: 0,
            made: 0,
            shift: 0,
            grid: Grid::default(),
            waiting: None,
            done: false,
        };
        r.learn(raw.has_video != 0)?;
        let mut seconds = raw.audio_duration - r.shift as f64 / r.source_rate as f64;
        // Compressed files without a table of contents only guess their length, so count the packets.
        if raw.has_video == 0
            && matches!(r.info.container.as_str(), "mp3" | "aac" | "ogg" | "opus" | "oga" | "matroska" | "webm" | "mka" | "ac3" | "eac3" | "amr")
        {
            let samples = c_path(path).map(|c| unsafe { ffi::vv_in_scan_samples(c.as_ptr()) }).unwrap_or(-1);
            if samples > 0 {
                seconds = samples as f64 / raw.sample_rate.max(1) as f64;
            }
        }
        r.len = (seconds * rate as f64).round().max(0.0) as i64;
        r.rewind()?;
        Ok(r)
    }

    pub fn info(&self) -> &MediaInfo {
        &self.info
    }

    /// Length in samples per channel.
    pub fn len(&self) -> i64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate as u32
    }

    /// Fills `out` with interleaved stereo from sample `start`. Silence outside the file.
    pub fn read(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        out.fill(0.0);
        let (mut at, mut out) = (start, out);
        if at < 0 {
            let skip = (at.unsigned_abs() as usize * 2).min(out.len());
            out = &mut out[skip..];
            at = 0;
        }
        let n = (out.len() / 2) as i64;
        if n == 0 || (self.len > 0 && at >= self.len + self.rate) {
            return Ok(());
        }
        let ready = self.start + self.buf.len() as i64 / 2;
        if at < self.start || at > ready + self.rate {
            self.seek(at)?;
        }
        let mut filled = 0;
        while filled < n {
            let (from, ready) = (at + filled, self.start + self.buf.len() as i64 / 2);
            if from < self.start {
                // The file starts later than expected here, so this part stays silent.
                filled = (self.start - at).min(n);
                continue;
            }
            if from < ready {
                let take = (ready - from).min(n - filled);
                let (a, b) = (((from - self.start) * 2) as usize, (filled * 2) as usize);
                out[b..b + take as usize * 2].copy_from_slice(&self.buf[a..a + take as usize * 2]);
                filled += take;
                continue;
            }
            if self.done {
                break;
            }
            self.trim(from);
            self.decode()?;
        }
        Ok(())
    }

    fn trim(&mut self, reading: i64) {
        let keep = (KEEP * self.rate as f64) as i64;
        let old = (reading - keep - self.start).min(self.buf.len() as i64 / 2);
        if old > keep {
            self.buf.drain(..old as usize * 2);
            self.start += old;
        }
    }

    fn next_frame(&mut self) -> Result<Option<Decoded>> {
        let mut f = std::ptr::null_mut();
        match unsafe { ffi::vv_in_next(self.input.ptr, &mut f) } {
            0 => Ok(None),
            r if r < 0 || f.is_null() => Err(read_error(&self.path, log::reason(r))),
            _ => {
                let mut s = ffi::Sound::default();
                unsafe { ffi::vv_frame_sound(self.input.ptr, f, &mut s) };
                Ok(Some(Decoded { ptr: f, s }))
            }
        }
    }

    /// Source sample a frame starts at according to the file's clock.
    fn stamp(&self, s: &ffi::Sound) -> Option<i64> {
        if s.pts == ffi::NO_PTS {
            return None;
        }
        let ticks = (s.pts - unsafe { ffi::vv_in_zero(self.input.ptr) }) as i128;
        let (n, d) = (ticks * s.tb_num as i128 * self.source_rate as i128, s.tb_den.max(1) as i128);
        Some((n + if n >= 0 { d / 2 } else { -d / 2 }).div_euclid(d) as i64)
    }

    /// Looks at the first frames to learn where sound starts and how long packets are.
    fn learn(&mut self, has_video: bool) -> Result<()> {
        let Some(first) = self.next_frame()? else { return Err(read_error(&self.path, "No sound in it could be decoded.".into())) };
        self.source_rate = first.s.rate.max(1) as i64;
        self.grid.tick = first.s.tb_num as f64 * self.source_rate as f64 / first.s.tb_den.max(1) as f64;
        let mut at = self.stamp(&first.s).unwrap_or(0);
        if (at as f64).abs() <= self.grid.tick * 1.1 {
            at = 0;
        }
        if !has_video {
            self.shift = at.max(0);
        }
        let (second, third) = (self.next_frame()?, self.next_frame()?);
        if let (Some(b), Some(c)) = (second, third)
            && b.s.samples == c.s.samples
        {
            self.grid.at = at + first.s.samples as i64;
            if at < 0 && self.grid.at.abs() as f64 <= self.grid.tick * 1.1 {
                self.grid.at = 0;
            }
            self.grid.size = b.s.samples as i64;
        }
        Ok(())
    }

    fn clear(&mut self, target: i64) {
        self.buf.clear();
        self.start = target;
        self.next = None;
        self.origin = None;
        self.made = 0;
        self.drop_until = target;
        self.waiting = None;
        self.done = false;
        unsafe { ffi::vv_res_reset(self.res) };
    }

    fn rewind(&mut self) -> Result<()> {
        unsafe { ffi::vv_in_seek(self.input.ptr, ffi::vv_in_zero(self.input.ptr).saturating_sub((self.source_rate as f64 / self.grid.tick.max(1e-9)) as i64)) };
        self.clear(0);
        Ok(())
    }

    fn seek(&mut self, target: i64) -> Result<()> {
        let source = self.to_source(target);
        let need = source - WARM;
        let mut back = RUN_UP;
        loop {
            let aim = source + self.shift - (back * self.source_rate as f64) as i64 - WARM;
            // Counting from the start is always exact, so it is the fallback too.
            if aim <= 0 || back > 100.0 {
                self.rewind()?;
                self.clear(target);
                return Ok(());
            }
            let ts = unsafe { ffi::vv_in_zero(self.input.ptr) } + (aim as f64 / self.grid.tick.max(1e-9)) as i64;
            unsafe { ffi::vv_in_seek(self.input.ptr, ts) };
            self.clear(target);
            let Some(f) = self.next_frame()? else {
                back *= 4.0;
                continue;
            };
            let after = self.stamp(&f.s).map(|v| self.grid.snap(v) - self.shift + f.s.samples as i64);
            match after {
                // The first frame after a jump may lack its history, so only its time is used.
                Some(after) if after <= need => {
                    self.next = Some(after);
                    return Ok(());
                }
                // Some formats land late.
                Some(_) => back *= 4.0,
                None => back = f64::MAX,
            }
        }
    }

    /// Decodes one frame and adds its sound to the buffer.
    fn decode(&mut self) -> Result<()> {
        let f = match self.waiting.take() {
            Some(f) => f,
            None => match self.next_frame()? {
                Some(f) => f,
                None => {
                    self.drain()?;
                    self.done = true;
                    return Ok(());
                }
            },
        };
        let samples = if f.s.rate as i64 == self.source_rate { f.s.samples as i64 } else { f.s.samples as i64 * self.source_rate / f.s.rate.max(1) as i64 };
        let stamp = self.stamp(&f.s).map(|v| self.grid.snap(v) - self.shift);
        // Time stamps between the pages of an Ogg file are guesses that can be a whole block off.
        let loose = if matches!(self.info.container.as_str(), "ogg" | "oga" | "opus") { 0.2 } else { 0.004 };
        let tolerance = (self.grid.tick * 1.5).max(self.source_rate as f64 * loose) as i64;
        let at = match (self.next, stamp) {
            // Trust the count while the clock agrees within its own rounding.
            (Some(n), Some(s)) if (s - n).abs() <= tolerance => n,
            (Some(n), None) => n,
            (None, Some(s)) if self.grid.tick > 1.5 && s.abs() as f64 <= self.grid.tick * 1.1 => 0,
            (_, Some(s)) => s,
            (None, None) => 0,
        };
        if self.origin.is_some() {
            let due = self.next.unwrap_or(at);
            let same = unsafe { ffi::vv_res_matches(self.res, f.ptr) } != 0;
            if !same || at - due > self.source_rate {
                // A new layout or a long gap: finish what is under way and start afresh at this frame.
                self.drain()?;
                self.drop_until = self.made_until();
                self.origin = None;
                unsafe { ffi::vv_res_reset(self.res) };
                self.waiting = Some(f);
                return Ok(());
            }
            if at > due {
                self.silence(&f, at - due)?;
            }
            let skip = (due - at).clamp(0, samples);
            self.next = Some(at + samples);
            return self.feed(&f, skip);
        }
        // Start where an input and an output sample fall on the same instant.
        let block = self.source_rate / gcd(self.source_rate, self.rate);
        let warm = ((self.to_source(self.drop_until) - WARM).max(0) / block) * block;
        self.next = Some(at + samples);
        if at + samples <= warm {
            return Ok(());
        }
        self.made = 0;
        if at <= warm {
            self.origin = Some(warm);
            return self.feed(&f, warm - at);
        }
        let begin = at.div_euclid(block) * block;
        self.origin = Some(begin);
        if at > begin {
            self.silence(&f, at - begin)?;
        }
        self.feed(&f, 0)
    }

    fn feed(&mut self, f: &Decoded, skip: i64) -> Result<()> {
        let room = unsafe { ffi::vv_res_room(self.res, f.ptr) }.max(0) as usize;
        self.push(room, |res, out, room| unsafe { ffi::vv_res_push(res, f.ptr, skip as i32, out, room) })
    }

    fn silence(&mut self, like: &Decoded, samples: i64) -> Result<()> {
        let mut left = samples;
        while left > 0 {
            let n = left.min(4096);
            let room = unsafe { ffi::vv_res_room(self.res, like.ptr) }.max(0) as usize + (n * self.rate / self.source_rate) as usize + 64;
            self.push(room, |res, out, room| unsafe { ffi::vv_res_silence(res, like.ptr, n as i32, out, room) })?;
            left -= n;
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<()> {
        if self.origin.is_none() {
            return Ok(());
        }
        let room = unsafe { ffi::vv_res_room(self.res, std::ptr::null()) }.max(0) as usize;
        self.push(room, |res, out, room| unsafe { ffi::vv_res_push(res, std::ptr::null(), 0, out, room) })
    }

    fn made_until(&self) -> i64 {
        self.origin.map_or(self.drop_until, |o| (o as i128 * self.rate as i128).div_euclid(self.source_rate as i128) as i64 + self.made)
    }

    fn to_source(&self, output: i64) -> i64 {
        (output as i128 * self.source_rate as i128 / self.rate as i128) as i64
    }

    /// Runs the resampler and files its output under the right sample numbers.
    fn push(&mut self, room: usize, call: impl FnOnce(*mut ffi::Res, *mut f32, i32) -> i32) -> Result<()> {
        let old = self.buf.len();
        self.buf.resize(old + room * 2, 0.0);
        let made = call(self.res, self.buf[old..].as_mut_ptr(), room as i32);
        self.buf.truncate(old + made.max(0) as usize * 2);
        if made < 0 {
            return Err(read_error(&self.path, log::reason(made)));
        }
        // One broken sample would stay in every filter that hears it.
        for x in &mut self.buf[old..] {
            *x = if x.is_finite() { x.clamp(-LOUDEST, LOUDEST) } else { 0.0 };
        }
        let first = self.made_until();
        self.made += made as i64;
        let ready = self.start + old as i64 / 2;
        if old == 0 || first > ready {
            // Everything before was already read, so it can go. The reader fills the gap with silence.
            self.buf.drain(..old);
            let cut = (self.drop_until - first).clamp(0, made as i64);
            self.buf.drain(..cut as usize * 2);
            self.start = first + cut;
        } else if first < ready {
            let cut = (ready - first).min(made as i64) as usize * 2;
            self.buf.drain(old..old + cut);
        }
        Ok(())
    }
}
