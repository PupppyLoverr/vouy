//! The live feed of the screen on Windows, and the words on it. One thread
//! keeps the newest picture of all screens together, so whoever looks never
//! waits for a copy of the screen.
//!
//! - Desktop Duplication when every screen can be duplicated, else a plain copy.
//!   After an error the plain copy takes over at once, and duplication is tried
//!   again a little later: Windows takes it away for a moment whenever it locks,
//!   asks for permission or changes a screen.
//! - When nobody looked for a while it slows down, so it can stay on between two
//!   tasks. The next look wakes it.
//! - A picture gets a number only when something on it changed.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{HMODULE, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
            SM_YVIRTUALSCREEN,
        },
    },
    core::Interface,
};

use crate::screen_parts::{self, Part, Turned};

/// Nobody looked for this long: slow down.
const QUIET: Duration = Duration::from_millis(700);
/// How often it looks then, and how often the plain copy looks.
const SLOW: Duration = Duration::from_millis(250);
const PLAIN: Duration = Duration::from_millis(33);
/// Faster screens gain nothing.
const FASTEST: Duration = Duration::from_millis(8);
/// The most pixels of all screens together.
const MOST: i64 = 80_000_000;

#[derive(Default)]
struct Feed {
    generation: u64,
    active: bool,
    number: u64,
    w: usize,
    h: usize,
    px: Vec<u8>,
    /// When the newest picture was taken.
    at: Option<Instant>,
    looked: Option<Instant>,
    /// Whether duplication feeds it now.
    fast: bool,
    text: Option<Text>,
}

/// What was read, and the picture it was read from.
struct Text {
    number: u64,
    w: usize,
    h: usize,
    px: Vec<u8>,
    language: String,
    lines: Vec<Line>,
}

#[derive(Clone)]
struct Line {
    part: Part,
    words: Vec<(String, [f32; 4])>,
}

static FEED: std::sync::LazyLock<Mutex<Feed>> = std::sync::LazyLock::new(Default::default);
/// A new picture is there, or the feed ended.
static READY: Condvar = Condvar::new();
/// Someone looks, or the feed has to end.
static WANTED: Condvar = Condvar::new();

fn lock() -> std::sync::MutexGuard<'static, Feed> {
    FEED.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn eyes_start() -> bool {
    if !crate::config::computer_use_enabled() {
        eyes_stop();
        return false;
    }
    let mut f = lock();
    f.looked = Some(Instant::now());
    WANTED.notify_all();
    if f.active {
        return true;
    }
    f.generation += 1;
    let generation = f.generation;
    f.active = std::thread::Builder::new().name("glide-screen".into()).spawn(move || run(generation)).is_ok();
    f.active
}

/// Ends the feed and forgets the picture.
fn end(f: &mut Feed) {
    f.active = false;
    f.fast = false;
    f.text = None;
    f.at = None;
    f.px = Vec::new();
    READY.notify_all();
    WANTED.notify_all();
}

pub fn eyes_stop() {
    let mut f = lock();
    f.generation += 1;
    end(&mut f);
}

pub fn eyes_copy(after: u64, ms: i32, out: &mut Vec<u8>) -> Option<(u64, usize, usize)> {
    let mut f = lock();
    let asleep = f.looked.is_none_or(|t| t.elapsed() > QUIET);
    f.looked = Some(Instant::now());
    if asleep {
        WANTED.notify_all();
    }
    let generation = f.generation;
    if asleep && ms > 0 && f.at.is_some_and(|t| t.elapsed() > PLAIN) {
        // It slept, so its picture can be a little old. Give it a moment.
        let since = f.number;
        f = READY.wait_timeout_while(f, PLAIN, |f| f.active && f.generation == generation && f.number == since).unwrap_or_else(|e| e.into_inner()).0;
    }
    let (f, _) = READY
        .wait_timeout_while(f, Duration::from_millis(ms.max(0) as u64), |f| {
            f.active && f.generation == generation && (f.px.is_empty() || f.number == after)
        })
        .unwrap_or_else(|e| e.into_inner());
    if !f.active || f.generation != generation || f.px.is_empty() {
        out.clear();
        return None;
    }
    if f.number == after {
        return None;
    }
    out.clone_from(&f.px);
    Some((f.number, f.w, f.h))
}

/// Whether nothing on the screen changed since this picture.
pub fn current(number: u64) -> bool {
    let f = lock();
    f.active && !f.px.is_empty() && f.number == number
}

/// Whether duplication feeds it now, how old its pictures were when they could
/// be read, and how much of that was copying, in milliseconds.
#[cfg(test)]
pub fn measured() -> (bool, Vec<(f64, f64)>) {
    (lock().fast, std::mem::take(&mut *AGES.lock().unwrap()))
}

#[cfg(test)]
static AGES: Mutex<Vec<(f64, f64)>> = Mutex::new(Vec::new());

#[cfg(test)]
fn aged(presented: i64, copying: Duration) {
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut now, mut each) = (0, 1);
    unsafe {
        let _ = QueryPerformanceCounter(&mut now);
        let _ = QueryPerformanceFrequency(&mut each);
    }
    let mut ages = AGES.lock().unwrap();
    if ages.len() < 5000 {
        ages.push(((now - presented) as f64 * 1000. / each as f64, copying.as_secs_f64() * 1000.));
    }
}

/// Where all screens together lie: x, y, w, h.
fn everything() -> (i32, i32, i32, i32) {
    unsafe {
        (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
    }
}

/// Vouy's own floating windows, such as a pet, which Glide must not see. They
/// can be photographed again once the feed ends.
#[derive(Default)]
struct LeftOut(Vec<isize>);

impl LeftOut {
    fn renew(&mut self) {
        use windows::Win32::{Foundation::{HWND, LPARAM}, UI::WindowsAndMessaging::*};
        use windows::core::BOOL;
        unsafe extern "system" fn each(w: HWND, out: LPARAM) -> BOOL {
            unsafe {
                let mut pid = 0;
                GetWindowThreadProcessId(w, Some(&mut pid));
                let floats = GetWindowLongPtrW(w, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0;
                let mut now = 0;
                if pid == std::process::id() && floats && IsWindowVisible(w).as_bool() && GetWindowDisplayAffinity(w, &mut now).is_ok() && now == 0 && SetWindowDisplayAffinity(w, WDA_EXCLUDEFROMCAPTURE).is_ok() {
                    // SAFETY: `renew` waits for this call and lends its list.
                    (*(out.0 as *mut Vec<isize>)).push(w.0 as isize);
                }
            }
            true.into()
        }
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut self.0 as *mut Vec<isize> as isize));
        }
    }
}

impl Drop for LeftOut {
    fn drop(&mut self) {
        use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_NONE}};
        for w in &self.0 {
            unsafe {
                let _ = SetWindowDisplayAffinity(HWND(*w as _), WDA_NONE);
            }
        }
    }
}

/// When to try duplication again. Each failure doubles the wait.
struct Again {
    at: Instant,
    wait: Duration,
}

impl Again {
    const FIRST: Duration = Duration::from_millis(500);
    const LAST: Duration = Duration::from_secs(16);

    fn new() -> Self {
        Self { at: Instant::now(), wait: Self::FIRST }
    }

    fn due(&self) -> bool {
        Instant::now() >= self.at
    }

    fn failed(&mut self) {
        self.at = Instant::now() + self.wait;
        self.wait = (self.wait * 2).min(Self::LAST);
    }
}

fn run(generation: u64) {
    use windows::Win32::UI::HiDpi::*;
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut dx: Option<Screens> = None;
    let mut again = Again::new();
    let mut area = everything();
    let mut buf = Vec::new();
    let mut check = Instant::now();
    let mut left_out = LeftOut::default();
    loop {
        let start = Instant::now();
        let quiet = {
            let f = lock();
            if f.generation != generation {
                return;
            }
            f.looked.is_none_or(|t| t.elapsed() > QUIET)
        };
        if start >= check {
            check = start + Duration::from_millis(300);
            if !crate::config::computer_use_enabled() {
                break;
            }
            left_out.renew();
        }
        // A screen came, went, moved or changed its size: the old picture and
        // every place on it mean nothing now.
        let now = everything();
        if now != area {
            area = now;
            dx = None;
            again = Again::new();
            buf.clear();
            let mut f = lock();
            if f.generation != generation {
                return;
            }
            f.px.clear();
            f.text = None;
        }
        let (x, y, w, h) = area;
        let sane = w > 0 && h > 0 && i64::from(w) * i64::from(h) <= MOST;
        let mut fresh = false;
        if sane && dx.is_none() && again.due() {
            dx = Screens::open(area);
            // Duplication only tells what changes from here on.
            if dx.is_some() && plain(x, y, w, h, &mut buf) {
                fresh = true;
            } else {
                dx = None;
                again.failed();
            }
        }
        let fast = dx.is_some();
        let seen = if !sane {
            false
        } else if fresh {
            true
        } else if let Some(d) = dx.as_mut() {
            match d.read(w as usize, &mut buf) {
                Some(new) => {
                    // It works, so the next failure is a new one.
                    again.wait = Again::FIRST;
                    if !new && start.elapsed() < FASTEST { std::thread::sleep(Duration::from_millis(1)); }
                    fresh = new;
                    true
                }
                None => {
                    dx = None;
                    again.failed();
                    continue;
                }
            }
        } else {
            fresh = plain(x, y, w, h, &mut buf);
            fresh
        };
        let mut f = lock();
        if f.generation != generation {
            return;
        }
        f.fast = fast;
        if !seen {
            // Locked, or a question of Windows covers it. What was there before
            // must not be acted on.
            f.px.clear();
            f.text = None;
        } else if fresh {
            f.at = Some(Instant::now());
            // The plain copy can't tell, and a pointer isn't part of a picture.
            if fast || f.px != buf {
                (f.w, f.h) = (w as usize, h as usize);
                f.number += 1;
                f.px.clone_from(&buf);
                READY.notify_all();
            }
        }
        let pause = if quiet || !seen { SLOW } else if fast { FASTEST } else { PLAIN };
        let left = pause.saturating_sub(start.elapsed());
        if quiet || !seen {
            let looked = f.looked;
            drop(WANTED.wait_timeout_while(f, left, |f| f.generation == generation && f.looked == looked));
        } else {
            drop(f);
            std::thread::sleep(left);
        }
    }
    let mut f = lock();
    if f.generation == generation {
        end(&mut f);
    }
}

/// Every screen, duplicated.
struct Screens {
    all: Vec<Dup>,
}

struct Dup {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    output: IDXGIOutputDuplication,
    /// Where it goes in the picture.
    at: Part,
    turned: Turned,
    /// Copies that can be read. The second is made while the first is not done.
    copies: [Option<ID3D11Texture2D>; 2],
    /// Copies on their way, the oldest first.
    coming: std::collections::VecDeque<Coming>,
    next: usize,
}

struct Coming {
    into: usize,
    tall: usize,
    #[cfg(test)]
    presented: i64,
    #[cfg(test)]
    got: Instant,
}

impl Screens {
    /// Nothing when one of them can't be duplicated: half a picture is worse
    /// than a slow one.
    fn open((x, y, w, h): (i32, i32, i32, i32)) -> Option<Self> {
        let mut all = Vec::new();
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            for a in 0..16 {
                let Ok(adapter) = factory.EnumAdapters1(a) else { break };
                let mut made: Option<(ID3D11Device, ID3D11DeviceContext)> = None;
                for o in 0..32 {
                    let Ok(output) = adapter.EnumOutputs(o) else { break };
                    let desc = output.GetDesc().ok()?;
                    if !desc.AttachedToDesktop.as_bool() {
                        continue;
                    }
                    if made.is_none() {
                        let (mut device, mut context) = (None, None);
                        D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context)).ok()?;
                        made = Some((device?, context?));
                    }
                    let (device, context) = made.clone()?;
                    let RECT { left, top, right, bottom } = desc.DesktopCoordinates;
                    let inside = left >= x && top >= y && right > left && bottom > top && right <= x + w && bottom <= y + h;
                    if !inside {
                        return None;
                    }
                    let output = output.cast::<IDXGIOutput1>().ok()?.DuplicateOutput(&device).ok()?;
                    let turned = match desc.Rotation {
                        DXGI_MODE_ROTATION_ROTATE90 => Turned::Quarter,
                        DXGI_MODE_ROTATION_ROTATE180 => Turned::Half,
                        DXGI_MODE_ROTATION_ROTATE270 => Turned::ThreeQuarters,
                        _ => Turned::No,
                    };
                    let at = Part { x: (left - x) as usize, y: (top - y) as usize, w: (right - left) as usize, h: (bottom - top) as usize };
                    all.push(Dup { device, context, output, at, turned, copies: [None, None], coming: Default::default(), next: 0 });
                }
            }
        }
        (!all.is_empty()).then_some(Self { all })
    }

    /// Puts what changed into `buf`. False when nothing did.
    fn read(&mut self, wide: usize, buf: &mut [u8]) -> Option<bool> {
        let mut any = false;
        for (i, d) in self.all.iter_mut().enumerate() {
            // The first one sets the pace. More than that would hold up the rest.
            any |= d.read(if i == 0 { 12 } else { 0 }, wide, buf)?;
        }
        Some(any)
    }
}

impl Dup {
    /// Waits up to `ms` for a new picture. Reading a copy can take until the
    /// screen is drawn again, so the next picture is fetched in the meantime.
    fn read(&mut self, ms: u32, wide: usize, buf: &mut [u8]) -> Option<bool> {
        let start = Instant::now();
        loop {
            if !self.coming.is_empty() && self.take(self.coming.len() == self.copies.len(), wide, buf)? {
                return Some(true);
            }
            if !self.fetch()? {
                if start.elapsed() >= Duration::from_millis(ms as u64) && (ms == 0 || self.coming.is_empty()) {
                    return Some(false);
                }
                std::thread::sleep(Duration::from_micros(400));
            }
        }
    }

    /// Starts a copy of a new picture. False when there is none.
    fn fetch(&mut self) -> Option<bool> {
        unsafe {
            let mut resource = None;
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            match self.output.AcquireNextFrame(0, &mut info, &mut resource) {
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Some(false),
                Err(_) => return None,
                _ => {}
            }
            // Zero: only the pointer moved, and that isn't in the picture.
            let new = info.LastPresentTime != 0;
            #[cfg(test)]
            let got = Instant::now();
            let tall = if new { self.copy(resource) } else { Some(0) };
            // Windows brings no newer picture before this one is given back.
            self.output.ReleaseFrame().ok()?;
            let tall = tall?;
            if new {
                self.coming.push_back(Coming {
                    into: self.next,
                    tall,
                    #[cfg(test)]
                    presented: info.LastPresentTime,
                    #[cfg(test)]
                    got,
                });
                self.next = (self.next + 1) % self.copies.len();
            }
            Some(new)
        }
    }

    /// Has the picture copied to where it can be read. Gives back its height.
    unsafe fn copy(&mut self, resource: Option<IDXGIResource>) -> Option<usize> {
        unsafe {
            let src = resource?.cast::<ID3D11Texture2D>().ok()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            src.GetDesc(&mut desc);
            if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                return None;
            }
            let tall = desc.Height as usize;
            let into = &mut self.copies[self.next];
            if into.is_none() {
                desc.Usage = D3D11_USAGE_STAGING;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                desc.BindFlags = 0;
                desc.MiscFlags = 0;
                self.device.CreateTexture2D(&desc, None, Some(&mut *into)).ok()?;
            }
            self.context.CopyResource(into.as_ref()?, &src);
            self.context.Flush();
            Some(tall)
        }
    }

    /// Reads the oldest copy. False when it is not done and `wait` is off.
    fn take(&mut self, wait: bool, wide: usize, buf: &mut [u8]) -> Option<bool> {
        let coming = self.coming.front()?;
        unsafe {
            let dst = self.copies[coming.into].as_ref()?;
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            let flags = if wait { 0 } else { D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32 };
            match self.context.Map(dst, 0, D3D11_MAP_READ, flags, Some(&mut mapped)) {
                Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Some(false),
                Err(_) => return None,
                Ok(()) => {}
            }
            let pitch = mapped.RowPitch as usize;
            // SAFETY: the texture stays mapped until the call below.
            let done = !mapped.pData.is_null() && screen_parts::put(buf, wide, self.at, std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * coming.tall), pitch, self.turned);
            self.context.Unmap(dst, 0);
            #[cfg(test)]
            aged(coming.presented, coming.got.elapsed());
            self.coming.pop_front();
            done.then_some(true)
        }
    }
}

/// A plain copy of the screens. False when Windows does not allow it now.
fn plain(x: i32, y: i32, w: i32, h: i32, buf: &mut Vec<u8>) -> bool {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return false;
        }
        let dc = CreateCompatibleDC(Some(screen));
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut ptr = std::ptr::null_mut();
        let mut ok = false;
        if let Ok(bitmap) = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut ptr, None, 0)
        {
            let prev = SelectObject(dc, bitmap.into());
            if !prev.is_invalid()
                && !ptr.is_null()
                && BitBlt(dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY).is_ok()
                && GdiFlush().as_bool()
            {
                let len = w as usize * h as usize * 4;
                buf.resize(len, 0);
                buf.copy_from_slice(std::slice::from_raw_parts(ptr.cast::<u8>(), len));
                ok = true;
            }
            SelectObject(dc, prev);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        ok
    }
}

/// The words on the screen, read on this computer. Null without a picture or a
/// language Windows can read.
pub fn eyes_text() -> serde_json::Value {
    recognize().unwrap_or_default()
}

fn words(lines: &[Line], w: usize, h: usize) -> serde_json::Value {
    let (w, h) = (w as f32, h as f32);
    lines
        .iter()
        .flat_map(|l| &l.words)
        .map(|(name, [x, y, ww, hh])| serde_json::json!({"name": name, "x": (x + ww / 2.) / w, "y": (y + hh / 2.) / h, "w": ww / w, "h": hh / h}))
        .collect()
}

/// The reader for the person's own languages, or for any other it has.
fn reader() -> Option<windows::Media::Ocr::OcrEngine> {
    use windows::Media::Ocr::OcrEngine;
    OcrEngine::TryCreateFromUserProfileLanguages().ok().or_else(|| {
        let any = OcrEngine::AvailableRecognizerLanguages().ok()?.GetAt(0).ok()?;
        OcrEngine::TryCreateFromLanguage(&any).ok()
    })
}

fn recognize() -> Option<serde_json::Value> {
    use windows::Media::Ocr::OcrEngine;
    let mut px = Vec::new();
    let (number, w, h) = eyes_copy(0, 100, &mut px)?;
    let engine = reader()?;
    let language = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()).map(|t| t.to_string()).unwrap_or_default();
    let (generation, before) = {
        let mut f = lock();
        (f.generation, f.text.take().filter(|t| (t.w, t.h) == (w, h) && t.language == language))
    };
    let mut lines = before.as_ref().map(|t| t.lines.clone()).unwrap_or_default();
    let part = match &before {
        Some(t) if t.number == number => None,
        Some(t) => screen_parts::changed(&t.px, &px, w, h).map(|c| screen_parts::to_read(c, &lines.iter().map(|l| l.part).collect::<Vec<_>>(), w, h)),
        None => Some(Part { x: 0, y: 0, w, h }),
    };
    if let Some(part) = part {
        lines.retain(|l| !l.part.meets(&part));
        let most = OcrEngine::MaxImageDimension().ok()? as usize;
        for piece in screen_parts::pieces(part, most) {
            for line in read_part(&engine, &px, w, piece)? {
                // Two pieces overlap, and both have the line on their seam.
                if !lines.iter().any(|l| l.part.meets(&line.part) && l.words.len() >= line.words.len()) {
                    lines.retain(|l| !l.part.meets(&line.part));
                    lines.push(line);
                }
            }
        }
        lines.sort_by_key(|l| (l.part.y, l.part.x));
    }
    let answer = words(&lines, w, h);
    let mut f = lock();
    if f.generation != generation || !f.active || f.px.is_empty() || (f.w, f.h) != (w, h) {
        return None;
    }
    f.text = Some(Text { number, w, h, px, language, lines });
    Some(answer)
}

fn read_part(engine: &windows::Media::Ocr::OcrEngine, px: &[u8], wide: usize, part: Part) -> Option<Vec<Line>> {
    use windows::{
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Storage::Streams::DataWriter,
    };
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(&screen_parts::crop(px, wide, part)).ok()?;
    let data = writer.DetachBuffer().ok()?;
    let image = SoftwareBitmap::CreateCopyFromBuffer(&data, BitmapPixelFormat::Bgra8, part.w as i32, part.h as i32).ok()?;
    let result = engine.RecognizeAsync(&image).ok()?.join().ok()?;
    let mut lines = Vec::new();
    for line in result.Lines().ok()? {
        let mut words = Vec::new();
        for word in line.Words().ok()? {
            let b = word.BoundingRect().ok()?;
            words.push((word.Text().ok()?.to_string(), [b.X + part.x as f32, b.Y + part.y as f32, b.Width, b.Height]));
        }
        if words.is_empty() {
            continue;
        }
        let edge = |pick: fn(&[f32; 4]) -> f32, most: bool| words.iter().map(|(_, r)| pick(r)).reduce(if most { f32::max } else { f32::min }).unwrap_or_default().max(0.);
        let (x, y) = (edge(|r| r[0], false) as usize, edge(|r| r[1], false) as usize);
        let (right, low) = (edge(|r| r[0] + r[2], true).ceil() as usize, edge(|r| r[1] + r[3], true).ceil() as usize);
        lines.push(Line { part: Part { x, y, w: right - x, h: low - y }, words });
    }
    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// There is one feed, so its tests take turns.
    static ONE: Mutex<()> = Mutex::new(());

    #[test]
    fn a_picture_is_given_once_and_gone_after_the_end() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut f = lock();
            *f = Feed { active: true, w: 2, h: 1, number: 3, px: vec![0, 0, 0, 255, 0, 0, 255, 255], generation: f.generation + 1, ..Default::default() };
        }
        let mut buf = vec![];
        assert_eq!(eyes_copy(0, 0, &mut buf), Some((3, 2, 1)));
        assert_eq!(buf.len(), 8);
        assert!(current(3) && !current(2));
        assert!(eyes_copy(3, 0, &mut buf).is_none());
        eyes_stop();
        assert!(eyes_copy(0, 0, &mut buf).is_none());
        assert!(buf.is_empty() && !current(3));
    }

    #[test]
    fn duplication_is_tried_again_less_and_less_often() {
        let mut again = Again::new();
        assert!(again.due());
        let mut waits = vec![];
        for _ in 0..8 {
            waits.push(again.wait);
            again.failed();
            assert!(!again.due());
        }
        assert_eq!((waits[0], waits[1], waits[7]), (Again::FIRST, Again::FIRST * 2, Again::LAST));
    }

    #[test]
    #[ignore = "requires an interactive Windows display"]
    fn capture_starts_and_stops_a_hundred_times() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut pixels = vec![];
        for n in 0..100 {
            assert!(eyes_start(), "{n}");
            let (_, w, h) = eyes_copy(0, 5000, &mut pixels).unwrap_or_else(|| panic!("no picture in round {n}"));
            assert_eq!(pixels.len(), 4 * w * h);
            eyes_stop();
            assert!(eyes_copy(0, 0, &mut pixels).is_none());
        }
    }
}
