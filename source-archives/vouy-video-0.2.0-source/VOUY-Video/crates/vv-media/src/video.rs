//! Finds and decodes the picture for a moment in time.

use crate::convert::{Converter, Picture};
use crate::probe::{Input, Want, even_rate, media_info, read_error};
use crate::{ReadOptions, Result, ffi};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vv_core::{ColorMode, MediaInfo};
use vv_frame::Frame;

/// Decoded pictures kept for stepping back and for repeats.
const RING: usize = 14;
/// Kept while somebody moves backwards, so that not every step decodes from the keyframe again.
const RING_BACK: usize = 60;
const RING_BYTES: usize = 160 << 20;
/// Without an index, a jump this far ahead (seconds) looks for a keyframe instead of decoding everything between.
const FAR: f64 = 3.0;

/// Decodes pictures. Going forward is fast; jumping seeks to the nearest keyframe first.
pub struct VideoReader {
    path: PathBuf,
    input: Input,
    info: MediaInfo,
    converter: Converter,
    /// In showing order, without gaps.
    ring: VecDeque<Picture>,
    /// The last picture in the ring is the last one in the file.
    ended: bool,
    /// Time of the last picture, once it has been seen.
    last: Option<i64>,
    /// Pictures before this one may be missing because the decoder was told to skip.
    skipping: Option<i64>,
    zero: i64,
    /// Seconds per tick.
    tick: f64,
    /// Ticks per picture, from the frame rate.
    step: i64,
    /// How many pictures the ring may hold.
    room: usize,
    backwards: bool,
    /// No picture is expected after this time.
    limit: i64,
    ready: VecDeque<(Key, Arc<Frame>)>,
}

type Key = (i64, (usize, usize), ColorMode);

impl VideoReader {
    pub fn open(path: &Path, options: ReadOptions) -> Result<Self> {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get() as u32);
        let threads = if options.threads == 0 { cores.clamp(1, 12) } else { options.threads };
        let mut input = Input::open(path, Want::Video, threads)?;
        let info = media_info(&input.raw_info(None), path);
        let (mut num, mut den) = (0, 1);
        let zero = unsafe {
            ffi::vv_in_time_base(input.ptr, &mut num, &mut den);
            ffi::vv_in_zero(input.ptr)
        };
        let tick = if num > 0 && den > 0 { num as f64 / den as f64 } else { 1e-3 };
        let step = ((1.0 / info.rate.fps().max(0.01)) / tick).round().max(1.0) as i64;
        let converter = Converter::new(cores.min(4) as i32);
        let path = path.to_path_buf();
        let mut r = VideoReader {
            path,
            input,
            info,
            converter,
            ring: VecDeque::new(),
            ended: false,
            last: None,
            skipping: None,
            zero,
            tick,
            step,
            room: RING,
            backwards: false,
            limit: i64::MAX,
            ready: VecDeque::new(),
        };
        // Decoding one picture now finds broken files early and gives stills their real size.
        r.more()?;
        let Some(first) = r.ring.front() else {
            return Err(read_error(&r.path, "No picture in it could be decoded.".into()));
        };
        let (w, h) = first.upright();
        let first_pts = first.pic.pts;
        r.info = media_info(&r.input.raw_info(r.ring.front()), &r.path);
        (r.info.width, r.info.height) = (w as u32, h as u32);
        r.info.rate = even_rate(&r.path, &r.info).unwrap_or(r.info.rate);
        // Some files count time from the first packet although its picture cannot be shown.
        if first_pts > r.zero && (first_pts - r.zero) <= r.step {
            r.zero = first_pts;
        }
        if r.info.duration > 0.0 {
            r.limit = r.zero + (r.info.duration / tick) as i64 + r.step;
        }
        Ok(r)
    }

    pub fn info(&self) -> &MediaInfo {
        &self.info
    }

    /// Steps per second that tell all pictures apart: the frame rate, or the file's own clock when pictures have different lengths.
    pub fn grid(&self) -> f64 {
        if unsafe { ffi::vv_in_uneven(self.input.ptr) } != 0 { 1.0 / self.tick } else { self.info.rate.fps().max(1.0) }
    }

    /// The picture shown at `seconds`, upright, in working colour for `mode`, no larger than `max`.
    /// Past the end it repeats the last picture.
    pub fn frame(&mut self, seconds: f64, max: Option<(usize, usize)>, mode: ColorMode) -> Result<Arc<Frame>> {
        let i = self.locate(seconds)?;
        self.finish(i, max, mode)
    }

    /// The nearest keyframe at or before `seconds`. Much faster than `frame` for strips of thumbnails.
    pub fn keyframe(&mut self, seconds: f64, max: Option<(usize, usize)>, mode: ColorMode) -> Result<Arc<Frame>> {
        let t = self.ticks(seconds);
        if self.covering(t).is_some() || unsafe { ffi::vv_in_rewind_only(self.input.ptr) } != 0 {
            return self.frame(seconds, max, mode);
        }
        self.room = 4;
        self.land(t, None)?;
        if self.ring.is_empty() { self.frame(seconds, max, mode) } else { self.finish(0, max, mode) }
    }

    /// Start of the picture shown at `seconds`, in seconds, and how long it stays.
    pub fn timing(&mut self, seconds: f64) -> Result<(f64, f64)> {
        let i = self.locate(seconds)?;
        let p = &self.ring[i].pic;
        let next = self.ring.get(i + 1).map_or(p.pts + p.duration.max(1), |n| n.pic.pts);
        Ok(((p.pts - self.zero) as f64 * self.tick, (next - p.pts) as f64 * self.tick))
    }

    pub(crate) fn picture(&mut self, seconds: f64) -> Result<(&Picture, i64)> {
        let i = self.locate(seconds)?;
        Ok((&self.ring[i], self.zero))
    }

    fn finish(&mut self, i: usize, max: Option<(usize, usize)>, mode: ColorMode) -> Result<Arc<Frame>> {
        let p = &self.ring[i];
        let (w, h) = p.upright();
        let size = max.map_or((w, h), |m| Frame::fit_size(w, h, (m.0.max(1), m.1.max(1))));
        let key = (p.pic.pts, size, mode);
        if let Some((_, f)) = self.ready.iter().find(|(k, _)| *k == key) {
            return Ok(f.clone());
        }
        let f = Arc::new(self.converter.frame(p, max, mode).map_err(|r| read_error(&self.path, r))?);
        if self.ready.len() >= 2 {
            self.ready.pop_front();
        }
        self.ready.push_back((key, f.clone()));
        Ok(f)
    }

    /// Time stamps are rounded to the file's clock, so a request may be up to one tick early.
    fn ticks(&self, seconds: f64) -> i64 {
        let seconds = if seconds.is_finite() { seconds.clamp(0.0, 1e7) } else { 0.0 };
        let slack = self.tick.min(self.step as f64 * self.tick * 0.25).max(2e-5);
        (self.zero + ((seconds + slack) / self.tick).floor() as i64).min(self.limit).min(self.last.unwrap_or(i64::MAX))
    }

    /// Decodes one more picture into the ring.
    fn more(&mut self) -> Result<()> {
        if self.ended {
            return Ok(());
        }
        match self.input.next_picture().map_err(|r| read_error(&self.path, r))? {
            None => {
                self.ended = true;
                if let Some(p) = self.ring.back() {
                    self.last = Some(p.pic.pts);
                }
            }
            Some(p) => {
                if self.ring.back().is_some_and(|b| p.pic.pts <= b.pic.pts) {
                    // A clock that jumps back marks a join in a recording. Keep the newer part.
                    if p.pic.pts < self.ring.front().map_or(i64::MIN, |f| f.pic.pts) {
                        self.ring.clear();
                    } else {
                        return Ok(());
                    }
                }
                self.ring.push_back(p);
                let bytes = self.ring.back().map_or(0, |p| p.pic.bytes_total.max(1) as usize);
                self.room = (RING_BYTES / bytes).clamp(4, if self.backwards { RING_BACK } else { RING });
                while self.ring.len() > self.room {
                    self.ring.pop_front();
                }
            }
        }
        Ok(())
    }

    fn seek(&mut self, t: i64) -> Result<()> {
        self.ring.clear();
        self.ended = false;
        self.skip(None);
        unsafe { ffi::vv_in_seek(self.input.ptr, t) };
        Ok(())
    }

    fn skip(&mut self, before: Option<i64>) {
        self.skipping = before;
        unsafe { ffi::vv_in_skip_before(self.input.ptr, before.unwrap_or(ffi::NO_SKIP)) };
    }

    /// Index in the ring of the picture that covers `t`.
    fn covering(&self, t: i64) -> Option<usize> {
        let i = self.ring.iter().rposition(|p| p.pic.pts <= t)?;
        (i + 1 < self.ring.len() || self.ended).then_some(i)
    }

    fn locate(&mut self, seconds: f64) -> Result<usize> {
        let t = self.ticks(seconds);
        if let Some(i) = self.covering(t) {
            return Ok(i);
        }
        let first = self.ring.front().map(|p| p.pic.pts);
        let newest = self.ring.back().map(|p| p.pic.pts);
        let jump = match (first, newest) {
            (Some(f), Some(n)) if t >= f => self.worth_seeking(t, n),
            (Some(f), _) if f <= self.zero => return Ok(0),
            _ => true,
        };
        if !jump {
            self.backwards = false;
            return self.forward(t, None);
        }
        let back = first.is_some_and(|f| t < f && f - t <= self.step * RING_BACK as i64 / 2);
        for exact in [false, true] {
            if let Some(i) = self.jump(t, back, exact)? {
                return Ok(i);
            }
        }
        Err(read_error(&self.path, format!("No picture could be decoded near {seconds:.2} s.")))
    }

    fn worth_seeking(&mut self, t: i64, newest: i64) -> bool {
        let ahead = t - newest;
        if ahead <= self.step * 10 || unsafe { ffi::vv_in_rewind_only(self.input.ptr) } != 0 {
            return false;
        }
        match unsafe { ffi::vv_in_keyframe(self.input.ptr, t) } {
            // Decoders hold a few pictures, so a keyframe just past the newest one is already on its way.
            k if k != ffi::NO_PTS => k > newest + self.step * 8,
            _ => ahead as f64 * self.tick > FAR,
        }
    }

    /// Seeks and decodes one picture that is not later than `t`. False when nothing that early exists.
    fn land(&mut self, t: i64, skip: Option<i64>) -> Result<bool> {
        let mut aim = t;
        let mut pull = (0.5 / self.tick) as i64 + self.step;
        loop {
            // Some formats look for the decoding time, which is earlier than the showing time of the first picture.
            self.seek(if aim <= self.zero { self.zero - (2.0 / self.tick) as i64 } else { aim })?;
            if skip.is_some() {
                self.skip(skip);
            }
            self.more()?;
            match self.ring.front().map(|p| p.pic.pts) {
                Some(p) if p <= t => return Ok(true),
                _ if aim <= self.zero => return Ok(false),
                _ => {
                    aim = (aim - pull).max(self.zero);
                    pull *= 4;
                }
            }
        }
    }

    /// Seeks, then decodes up to `t`. None when skipping made the result uncertain or nothing was found.
    fn jump(&mut self, t: i64, back: bool, exact: bool) -> Result<Option<usize>> {
        self.backwards = back;
        let most = if back { RING_BACK } else { RING };
        self.room = self.ring.back().map_or(4, |p| (RING_BYTES / p.pic.bytes_total.max(1) as usize).clamp(4, most));
        let keep = if back { self.room as i64 - 3 } else { 2 };
        if !self.land(t, (!exact).then(|| t - self.step * keep))? {
            return Ok(self.ring.front().map(|_| 0));
        }
        let skipped = self.skipping;
        let mut i = self.forward(t, skipped)?;
        while i > 0 && skipped.is_some_and(|s| self.ring[0].pic.pts < s) {
            self.ring.pop_front();
            i -= 1;
        }
        // A picture from the skipped part may not be the right one when pictures are far apart.
        if let (Some(s), Some(p)) = (skipped, self.ring.get(i))
            && p.pic.pts < s
        {
            let lone = self.ring.get(i + 1).map_or(p.pic.pts + self.step * 2, |n| n.pic.pts);
            let certain = lone - p.pic.pts <= self.step + self.step / 2;
            if !certain {
                return Ok(None);
            }
        }
        Ok(Some(i))
    }

    fn forward(&mut self, t: i64, skipped: Option<i64>) -> Result<usize> {
        loop {
            if let Some(i) = self.covering(t) {
                if skipped.is_some() {
                    self.skip(None);
                }
                return Ok(i);
            }
            if self.ended {
                // Every picture is later than `t`.
                return if self.ring.is_empty() { Err(read_error(&self.path, "No picture could be decoded there.".into())) } else { Ok(0) };
            }
            // Pictures decoded while skipping have gaps between them, so only the newest is of use.
            if skipped.is_some_and(|s| self.ring.back().is_some_and(|p| p.pic.pts < s)) {
                while self.ring.len() > 1 {
                    self.ring.pop_front();
                }
            }
            self.more()?;
        }
    }
}
