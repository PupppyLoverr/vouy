use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
            SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        },
    },
    core::Interface,
};

#[derive(Default)]
struct Feed {
    generation: u64,
    active: bool,
    number: u64,
    w: usize,
    h: usize,
    px: Vec<u8>,
    text: Option<(u64, serde_json::Value)>,
}

static FEED: std::sync::LazyLock<Mutex<Feed>> = std::sync::LazyLock::new(Default::default);
static READY: Condvar = Condvar::new();

fn lock() -> std::sync::MutexGuard<'static, Feed> {
    FEED.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn eyes_start() -> bool {
    if !crate::config::computer_use_enabled() {
        eyes_stop();
        return false;
    }
    let mut f = lock();
    if f.active {
        return true;
    }
    f.generation += 1;
    let generation = f.generation;
    f.active = std::thread::Builder::new()
        .name("glide-screen".into())
        .spawn(move || run(generation))
        .is_ok();
    f.active
}

pub fn eyes_stop() {
    let mut f = lock();
    f.generation += 1;
    f.active = false;
    f.text = None;
    f.px = Vec::new();
    READY.notify_all();
}

pub fn eyes_copy(after: u64, ms: i32, out: &mut Vec<u8>) -> Option<(u64, usize, usize)> {
    let f = lock();
    let generation = f.generation;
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

pub fn current(number: u64) -> bool {
    let f = lock();
    f.active && !f.px.is_empty() && f.number == number
}

fn run(generation: u64) {
    use windows::Win32::UI::HiDpi::*;
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut dx = Dup::open();
    let mut previous = None;
    let mut buf = Vec::new();
    let mut check = Instant::now();
    loop {
        let start = Instant::now();
        if lock().generation != generation {
            break;
        }
        if start >= check {
            check = start + Duration::from_millis(300);
            if !crate::config::computer_use_enabled() {
                break;
            }
        }
        let geometry = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        let (x, y, w, h) = geometry;
        if previous.is_some_and(|old| old != geometry) {
            break;
        }
        previous = Some(geometry);
        if geometry
            != unsafe {
                (
                    0,
                    0,
                    GetSystemMetrics(SM_CXSCREEN),
                    GetSystemMetrics(SM_CYSCREEN),
                )
            }
        {
            dx = None;
        }
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 40_000_000 {
            break;
        }
        let frame = if let Some(d) = dx.as_mut() {
            match d.read(w, h, &mut buf) {
                Some(changed) => changed,
                None => {
                    dx = None;
                    buf.clear();
                    false
                }
            }
        } else if fallback(x, y, w, h, &mut buf) {
            true
        } else {
            break;
        };
        let mut f = lock();
        if f.generation != generation {
            break;
        }
        if frame {
            f.w = w as usize;
            f.h = h as usize;
            f.number += 1;
            std::mem::swap(&mut f.px, &mut buf);
            READY.notify_all();
        } else if dx.is_none() {
            f.px.clear();
        }
        drop(f);
        let period = if dx.is_some() { 16_667 } else { 33_333 };
        std::thread::sleep(Duration::from_micros(period).saturating_sub(start.elapsed()));
    }
    let mut f = lock();
    if f.generation == generation {
        f.active = false;
        f.text = None;
        f.px = Vec::new();
        READY.notify_all();
    }
}

struct Dup {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    output: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
}

impl Dup {
    fn open() -> Option<Self> {
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .ok()?;
            let device = device?;
            let adapter = device.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?;
            for index in 0..32 {
                let output = adapter
                    .EnumOutputs(index)
                    .ok()?
                    .cast::<IDXGIOutput1>()
                    .ok()?;
                let desc = output.GetDesc().ok()?;
                if desc.DesktopCoordinates.left != 0
                    || desc.DesktopCoordinates.top != 0
                    || !desc.AttachedToDesktop.as_bool()
                {
                    continue;
                }
                if desc.Rotation != DXGI_MODE_ROTATION_IDENTITY {
                    return None;
                }
                let output = output.DuplicateOutput(&device).ok()?;
                return Some(Self {
                    device,
                    context: context?,
                    output,
                    staging: None,
                });
            }
            None
        }
    }

    fn read(&mut self, w: i32, h: i32, buf: &mut Vec<u8>) -> Option<bool> {
        unsafe {
            let mut resource = None;
            match self
                .output
                .AcquireNextFrame(12, &mut Default::default(), &mut resource)
            {
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Some(false),
                Err(_) => return None,
                _ => {}
            }
            let result = (|| {
                let src = resource?.cast::<ID3D11Texture2D>().ok()?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                src.GetDesc(&mut desc);
                if (desc.Width, desc.Height) != (w as u32, h as u32)
                    || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
                {
                    return None;
                }
                if self.staging.is_none() {
                    desc.Usage = D3D11_USAGE_STAGING;
                    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                    desc.BindFlags = 0;
                    desc.MiscFlags = 0;
                    self.device
                        .CreateTexture2D(&desc, None, Some(&mut self.staging))
                        .ok()?;
                }
                let dst = self.staging.as_ref()?;
                self.context.CopyResource(dst, &src);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.context
                    .Map(dst, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .ok()?;
                let pitch = mapped.RowPitch as usize;
                let stride = w as usize * 4;
                let valid = pitch >= stride && !mapped.pData.is_null();
                if valid {
                    buf.resize(stride * h as usize, 0);
                    for (y, row) in buf.chunks_exact_mut(stride).enumerate() {
                        row.copy_from_slice(std::slice::from_raw_parts(
                            mapped.pData.cast::<u8>().add(y * pitch),
                            stride,
                        ));
                    }
                }
                self.context.Unmap(dst, 0);
                valid.then_some(true)
            })();
            self.output.ReleaseFrame().ok()?;
            result
        }
    }
}

fn fallback(x: i32, y: i32, w: i32, h: i32, buf: &mut Vec<u8>) -> bool {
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

pub fn eyes_text() -> serde_json::Value {
    recognize().unwrap_or_default()
}

fn recognize() -> Option<serde_json::Value> {
    use windows::{
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
    };
    let generation = {
        let f = lock();
        if !f.active {
            return None;
        }
        if let Some((number, text)) = &f.text {
            if *number == f.number && !f.px.is_empty() {
                return Some(text.clone());
            }
        }
        f.generation
    };
    let mut pixels = Vec::new();
    let (number, w, h) = eyes_copy(0, 100, &mut pixels)?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let max = OcrEngine::MaxImageDimension().ok()? as usize;
    if w.max(h) > max {
        return None;
    }
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(&pixels).ok()?;
    let data = writer.DetachBuffer().ok()?;
    let image =
        SoftwareBitmap::CreateCopyFromBuffer(&data, BitmapPixelFormat::Bgra8, w as i32, h as i32)
            .ok()?;
    let result = engine.RecognizeAsync(&image).ok()?.join().ok()?;
    let mut words = Vec::new();
    for line in result.Lines().ok()? {
        for word in line.Words().ok()? {
            let b = word.BoundingRect().ok()?;
            words.push(serde_json::json!({"name":word.Text().ok()?.to_string(),"x":(b.X+b.Width/2.)/w as f32,"y":(b.Y+b.Height/2.)/h as f32,"w":b.Width/w as f32,"h":b.Height/h as f32}));
        }
    }
    let mut f = lock();
    if generation != f.generation || !f.active || (f.w, f.h) != (w, h) {
        return None;
    }
    let result = serde_json::Value::Array(words);
    f.text = Some((number, result.clone()));
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_and_pitch() {
        let mut fake = Feed::default();
        fake.active = true;
        fake.w = 2;
        fake.h = 1;
        fake.number = 3;
        fake.px = vec![0, 0, 0, 255, 0, 0, 255, 255];
        *lock() = fake;
        let mut buf = vec![];
        assert_eq!(eyes_copy(0, 0, &mut buf), Some((3, 2, 1)));
        assert_eq!(buf.len(), 8);
        assert!(eyes_copy(3, 0, &mut buf).is_none());
        eyes_stop();
        assert!(eyes_copy(0, 0, &mut buf).is_none());
        assert!(buf.is_empty());
    }

    #[test]
    #[ignore = "requires an interactive Windows display"]
    fn capture_lifecycle() {
        assert!(eyes_start());
        let mut pixels = vec![];
        let got = eyes_copy(0, 3000, &mut pixels);
        eyes_stop();
        let (_, w, h) = got.expect("no frame received");
        assert!(w > 0 && h > 0);
        assert_eq!(pixels.len(), 4 * w * h);
        assert!(eyes_copy(0, 0, &mut pixels).is_none());
    }
}
