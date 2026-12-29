//! Glide on a real desktop: the live screen, the hands and the reflexes, with
//! `scripts/glide_stage.py` as the other program. These need a desktop nobody
//! uses, so they only run when asked for:
//! `cargo test --release glide_native -- --ignored --test-threads=1 --nocapture`
//! Numbers go to the folder in `VOUY_MEASURES`, with every single sample.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::desktop::call;
use crate::glide_eyes::Frame;
use crate::glide_hands::{self as hands, Reflex, Watch};
use crate::preview::{eyes_start, eyes_stop, eyes_text};

const RED: [u8; 3] = [230, 30, 40];

struct Stage {
    child: Child,
    tell: ChildStdin,
    hear: Receiver<Value>,
}

impl Stage {
    fn open() -> Self {
        let python = std::env::var("VOUY_PYTHON").unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.into());
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/glide_stage.py");
        let mut child = Command::new(python).arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (tell, out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (say, hear) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = say.send(serde_json::from_str(&line).unwrap_or(Value::Null));
            }
        });
        let stage = Self { child, tell, hear };
        stage.wait("ready", 20);
        let _ = call(json!({"title": "Glide stage", "window_op": "focus"}), "focus_window");
        sleep(300);
        stage
    }

    fn ask(&mut self, what: &str) {
        writeln!(self.tell, "{what}").unwrap();
    }

    fn wait(&self, key: &str, secs: u64) -> Value {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.hear.recv_timeout(left) {
                Ok(v) if !v[key].is_null() => return v,
                Ok(_) => {}
                Err(_) => panic!("the stage did not say {key}"),
            }
        }
    }

    /// All it said so far.
    fn said(&self, ms: u64) -> Vec<Value> {
        sleep(ms);
        self.hear.try_iter().collect()
    }

    fn clear(&mut self) {
        self.ask("clear");
        self.wait("clear", 5);
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        hands::release_all();
        eyes_stop();
        let _ = writeln!(self.tell, "end");
        sleep(200);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn at(sorted: &[f64], share: f64) -> f64 {
    if sorted.is_empty() { f64::NAN } else { sorted[((sorted.len() as f64 * share).ceil() as usize).clamp(1, sorted.len()) - 1] }
}

fn note(name: &str, mut samples: Vec<f64>, more: Value) -> (f64, f64) {
    let raw = samples.clone();
    samples.sort_by(f64::total_cmp);
    let (half, high) = (at(&samples, 0.5), at(&samples, 0.95));
    let all = json!({"name": name, "system": std::env::consts::OS, "count": raw.len(), "median_ms": half, "p95_ms": high, "more": more, "samples_ms": raw});
    println!("{name}: {} samples, median {half:.2} ms, p95 {high:.2} ms, {more}", raw.len());
    if let Some(dir) = std::env::var_os("VOUY_MEASURES") {
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.json")), serde_json::to_vec_pretty(&all).unwrap()).unwrap();
    }
    (half, high)
}

fn eyes() -> Frame {
    assert!(eyes_start(), "the screen feed did not start");
    let mut frame = Frame::default();
    frame.renew(5000);
    assert!(frame.ready(), "no picture of the screen");
    frame
}

/// The red of the stage as it is in pictures of this screen: a Mac turns it
/// into the colors of the display.
fn red(stage: &mut Stage) -> [u8; 3] {
    stage.ask("swatch");
    let at = stage.wait("swatch", 5);
    eyes();
    sleep(700);
    let mut frame = Frame::default();
    frame.renew(2000);
    let spot = |key: &str, size: usize| ((at[key].as_f64().unwrap() * size as f64) as usize).min(size - 1);
    let i = (spot("y", frame.h) * frame.w + spot("x", frame.w)) * 4;
    let rgb = [frame.px[i + 2], frame.px[i + 1], frame.px[i]];
    println!("red is {rgb:?}");
    assert!(rgb[0] > 150 && rgb[1] < 110 && rgb[2] < 110, "the stage is not in front: {rgb:?}");
    stage.clear();
    sleep(300);
    rgb
}

fn react(stage: &mut Stage, name: &str, rounds: usize, speed: u32, shown: usize) -> Value {
    stage.clear();
    let rgb = red(stage);
    let stop = AtomicBool::new(false);
    let watch = Watch { rgb, act: Reflex::Click, secs: 100.0, area: [0.0, 0.0, 1.0, 1.0] };
    let said = std::thread::scope(|s| {
        let work = s.spawn(|| hands::watch(&watch, &stop));
        sleep(300);
        stage.ask(&format!("targets {rounds} {speed} {shown}"));
        let said = stage.wait("targets", 95);
        stop.store(true, Ordering::Release);
        println!("{:?}", work.join().unwrap());
        said
    });
    let ms = said["ms"].as_array().unwrap().iter().filter_map(Value::as_f64).collect();
    note(name, ms, json!({"missed": said["missed"], "extra": said["extra"], "speed": speed, "shown": shown}));
    said
}

#[test]
#[ignore = "needs a free desktop"]
fn a_target_is_pressed_soon_and_once() {
    let mut stage = Stage::open();
    let said = react(&mut stage, "reaction", 60, 0, 1);
    assert_eq!((said["ms"].as_array().unwrap().len(), &said["missed"]), (60, &json!(0)));
    let said = react(&mut stage, "reaction-moving", 40, 300, 1);
    assert!(said["ms"].as_array().unwrap().len() >= 38, "{said}");
    let said = react(&mut stage, "reaction-two-alike", 30, 0, 2);
    assert_eq!((said["ms"].as_array().unwrap().len(), &said["missed"]), (60, &json!(0)));
}

/// The next target comes where the last one was, and then nothing moves.
#[test]
#[ignore = "needs a free desktop"]
fn a_target_that_comes_back_is_pressed_again() {
    let mut stage = Stage::open();
    let said = react(&mut stage, "reaction-same-place", 30, 0, 0);
    assert_eq!((said["ms"].as_array().unwrap().len(), &said["missed"]), (30, &json!(0)));
}

#[test]
#[ignore = "needs a free desktop"]
fn no_target_gets_no_press() {
    let mut stage = Stage::open();
    stage.clear();
    eyes();
    let stop = AtomicBool::new(false);
    let watch = Watch { rgb: RED, act: Reflex::Click, secs: 2.0, area: [0.0, 0.0, 1.0, 1.0] };
    assert_eq!(hands::watch(&watch, &stop).as_deref(), Ok("that color was not on the screen"));
    assert!(stage.said(200).iter().all(|v| v["down"].is_null()));
}

#[test]
#[ignore = "needs a free desktop"]
fn moving_pictures_are_followed() {
    let mut stage = Stage::open();
    stage.clear();
    let mut frame = eyes();
    stage.ask("move 6");
    let (begin, first) = (Instant::now(), frame.number);
    let mut gaps = vec![];
    let mut last = Instant::now();
    while begin.elapsed() < Duration::from_secs(5) {
        if frame.renew(100) {
            gaps.push(last.elapsed().as_secs_f64() * 1000.0);
            last = Instant::now();
        }
    }
    let secs = begin.elapsed().as_secs_f64();
    let drawn = stage.wait("moved", 10);
    #[cfg(windows)]
    let (fast, lags) = crate::windows_eyes::measured();
    #[cfg(not(windows))]
    let (fast, lags): (bool, Vec<(f64, f64)>) = (true, vec![]);
    let seen = gaps.len() as f64 / secs;
    let shown = drawn["moved"].as_f64().unwrap() / drawn["secs"].as_f64().unwrap();
    note("capture", gaps, json!({"seen_per_second": seen, "drawn_per_second": shown, "given": frame.number - first, "w": frame.w, "h": frame.h, "duplication": fast}));
    if !lags.is_empty() {
        let (lags, copying): (Vec<f64>, Vec<f64>) = lags.into_iter().unzip();
        note("capture-copying", copying, json!({"from": "Windows handed the picture over, to a copy that can be read"}));
        note("capture-age", lags, json!({"from": "the time Windows presented it, to a copy that can be read"}));
    }
    assert!(seen > 15.0, "{seen}");
}

#[test]
#[ignore = "needs a free desktop"]
fn a_step_is_sent_at_once() {
    let mut stage = Stage::open();
    stage.clear();
    let mut samples = vec![];
    for i in 0..300 {
        let t = Instant::now();
        call(json!({"x": 300 + i, "y": 400}), "move").unwrap();
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
        sleep(2);
    }
    let (_, high) = note("dispatch", samples, Value::Null);
    assert!(high < 25.0, "{high}");
}

#[test]
#[ignore = "needs a free desktop"]
fn whatever_goes_down_comes_up() {
    let mut stage = Stage::open();
    stage.clear();
    call(json!({"x": 500, "y": 400}), "move").unwrap();
    stage.said(100);
    let pairs = |said: &[Value]| {
        let mut open: Vec<String> = vec![];
        let mut done = 0;
        for v in said {
            if let Some(k) = v["down"].as_str() {
                open.push(k.to_lowercase());
            } else if let Some(k) = v["up"].as_str() {
                let k = k.to_lowercase();
                if let Some(i) = open.iter().position(|o| *o == k) {
                    open.remove(i);
                    done += 1;
                }
            }
        }
        (done, open)
    };
    // By time.
    hands::hold("w", Some(0.3)).unwrap();
    assert_eq!(pairs(&stage.said(700)), (1, vec![]));
    // All together, by hand, and again when nothing is held.
    hands::hold("w", None).unwrap();
    hands::hold("a", None).unwrap();
    hands::hold("mouse", None).unwrap();
    sleep(150);
    hands::release_all();
    hands::release_all();
    assert_eq!(pairs(&stage.said(300)), (3, vec![]));
    for _ in 0..20 {
        hands::hold("d", None).unwrap();
        hands::release_all();
    }
    let (done, open) = pairs(&stage.said(500));
    assert!(done >= 1 && open.is_empty(), "{done} {open:?}");
    // Shift by itself, as games use it.
    hands::hold("shift", Some(0.2)).unwrap();
    assert_eq!(pairs(&stage.said(600)), (1, vec![]));
    // One stroke is one press.
    hands::draw(&[(300.0, 300.0), (600.0, 300.0), (600.0, 500.0)], &AtomicBool::new(false), |_, _| {}).unwrap();
    let said = stage.said(300);
    assert_eq!(pairs(&said), (1, vec![]));
    assert!(said.iter().any(|v| v["points"].as_u64().is_some_and(|n| n > 20)), "{said:?}");
    // Stopped in the middle.
    let stop = AtomicBool::new(false);
    hands::draw(&[(300.0, 300.0), (600.0, 300.0), (600.0, 500.0)], &stop, |_, _| stop.store(true, Ordering::Release)).unwrap();
    assert_eq!(pairs(&stage.said(300)), (1, vec![]));
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        let is_down = |vk: i32| unsafe { GetAsyncKeyState(vk) } < 0;
        // Another window comes to the front.
        hands::hold("w", None).unwrap();
        sleep(100);
        assert!(is_down(0x57));
        stage.ask("cover");
        stage.wait("cover", 5);
        sleep(400);
        let front = is_down(0x57);
        hands::release_all();
        assert!(!front, "still held in another window");
        stage.ask("uncover");
        stage.wait("uncover", 5);
        assert!(![0x57, 0x41, 0x44, 0x10, 0x11, 0x12, 1, 2].into_iter().any(is_down));
    }
}

#[cfg(windows)]
#[test]
#[ignore = "needs a free desktop"]
fn words_on_the_screen_are_read_where_they_are() {
    let mut stage = Stage::open();
    stage.clear();
    for line in ["words 200 Harbor lantern", "words 500 Harbor window", "small 700 Quiet morning letters"] {
        stage.ask(line);
        stage.wait("words", 5);
    }
    let frame = eyes();
    sleep(300);
    let t = Instant::now();
    let first = eyes_text();
    let whole = t.elapsed().as_secs_f64() * 1000.0;
    if first.is_null() {
        // Without a language it must stay quiet, and that is what it did.
        println!("no language to read here");
        note("reading", vec![], json!({"language": false}));
        return;
    }
    let find = |list: &Value, word: &str| -> Vec<(f64, f64)> {
        list.as_array().unwrap().iter().filter(|w| w["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(word))).map(|w| (w["x"].as_f64().unwrap() * frame.w as f64, w["y"].as_f64().unwrap() * frame.h as f64)).collect()
    };
    let harbors = find(&first, "Harbor");
    assert_eq!(harbors.len(), 2, "{first}");
    for ((x, y), top) in harbors.iter().zip([200.0, 500.0]) {
        assert!((120.0..240.0).contains(x) && (top..top + 45.0).contains(y), "{x} {y}");
    }
    assert_eq!(find(&first, "morning").len(), 1, "{first}");
    let t = Instant::now();
    let again = eyes_text();
    let same = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(again, first);
    stage.ask("words 350 Copper kettle");
    stage.wait("words", 5);
    sleep(300);
    let t = Instant::now();
    let more = eyes_text();
    let part = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!((find(&more, "Copper").len(), find(&more, "Harbor").len(), find(&more, "morning").len()), (1, 2, 1), "{more}");
    stage.clear();
    sleep(300);
    assert!(find(&eyes_text(), "Harbor").is_empty());
    note("reading", vec![whole], json!({"unchanged_ms": same, "one_new_line_ms": part, "language": true}));
}

#[cfg(windows)]
#[test]
#[ignore = "changes the screen size"]
fn a_new_screen_size_is_followed() {
    use windows::Win32::Graphics::Gdi::{CDS_TYPE, ChangeDisplaySettingsW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW};
    let mut before = eyes();
    let mut other = None;
    for i in 0.. {
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        if !unsafe { EnumDisplaySettingsW(None, ENUM_DISPLAY_SETTINGS_MODE(i), &mut mode) }.as_bool() {
            break;
        }
        if mode.dmBitsPerPel == 32 && (mode.dmPelsWidth as usize, mode.dmPelsHeight as usize) != (before.w, before.h) && mode.dmPelsWidth >= 800 {
            other = Some(mode);
        }
    }
    let Some(mode) = other else {
        println!("this screen has one size only");
        note("screen-change", vec![], json!({"sizes": 1}));
        eyes_stop();
        return;
    };
    let want = (mode.dmPelsWidth as usize, mode.dmPelsHeight as usize);
    let was = (before.w, before.h);
    let follow = |frame: &mut Frame, want: (usize, usize)| {
        let t = Instant::now();
        while (frame.w, frame.h) != want && t.elapsed() < Duration::from_secs(10) {
            frame.renew(200);
        }
        assert_eq!((frame.w, frame.h, frame.px.len()), (want.0, want.1, want.0 * want.1 * 4));
        t.elapsed().as_secs_f64() * 1000.0
    };
    let mut took = vec![];
    if unsafe { ChangeDisplaySettingsW(Some(&mode), CDS_TYPE(0)) } == DISP_CHANGE_SUCCESSFUL {
        took.push(follow(&mut before, want));
        unsafe { ChangeDisplaySettingsW(None, CDS_TYPE(0)) };
        took.push(follow(&mut before, was));
    }
    sleep(1500);
    before.renew(1000);
    let (fast, _) = crate::windows_eyes::measured();
    note("screen-change", took, json!({"from": was, "to": want, "duplication_after": fast}));
    eyes_stop();
}

/// The other way Windows offers, to compare with. The app does not use it.
#[cfg(windows)]
fn graphics_capture(secs: u64) -> windows::core::Result<(Vec<f64>, f64)> {
    use windows::Graphics::{Capture::*, DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat}};
    use windows::Win32::Foundation::{HMODULE, POINT};
    use windows::Win32::Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice, Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint}};
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    use windows::Win32::System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop};
    use windows::core::{Interface, factory};
    let (mut device, mut context) = (None, None);
    unsafe { D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))? };
    let (device, context) = (device.unwrap(), context.unwrap());
    let wrapped: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)? }.cast()?;
    let item: GraphicsCaptureItem = unsafe { factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForMonitor(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY))? };
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&wrapped, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, item.Size()?)?;
    let session = pool.CreateCaptureSession(&item)?;
    session.StartCapture()?;
    let (begin, mut ages, mut staging) = (Instant::now(), vec![], None);
    while begin.elapsed() < Duration::from_secs(secs) {
        let Ok(frame) = pool.TryGetNextFrame() else {
            sleep(1);
            continue;
        };
        // A copy that can be read, as the app needs it.
        let source: ID3D11Texture2D = unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
        unsafe {
            if staging.is_none() {
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                source.GetDesc(&mut desc);
                (desc.Usage, desc.BindFlags, desc.MiscFlags, desc.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, 0, D3D11_CPU_ACCESS_READ.0 as u32);
                device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            }
            let to = staging.as_ref().unwrap();
            context.CopyResource(to, &source);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(to, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            context.Unmap(to, 0);
        }
        let (mut now, mut each) = (0, 1);
        unsafe {
            QueryPerformanceCounter(&mut now)?;
            QueryPerformanceFrequency(&mut each)?;
        }
        ages.push(now as f64 * 1000.0 / each as f64 - frame.SystemRelativeTime()?.Duration as f64 / 10_000.0);
    }
    let rate = ages.len() as f64 / begin.elapsed().as_secs_f64();
    session.Close()?;
    pool.Close()?;
    Ok((ages, rate))
}

#[cfg(windows)]
#[test]
#[ignore = "needs a free desktop"]
fn the_other_capture_is_compared() {
    let mut stage = Stage::open();
    stage.clear();
    stage.ask("move 6");
    match graphics_capture(5) {
        Ok((ages, rate)) => {
            note("graphics-capture-age", ages, json!({"seen_per_second": rate}));
        }
        Err(e) => {
            note("graphics-capture-age", vec![], json!({"not_available": e.message()}));
        }
    }
    stage.wait("moved", 10);
}

/// Known commands go to the hands without a model.
#[test]
#[ignore = "needs a free desktop"]
fn a_known_command_runs_at_once() {
    use crate::glide::{Computer, Mind, Run};
    struct Nobody;
    impl Mind for Nobody {
        fn plan(&mut self, _: &str, _: &str, _: Option<&str>, _: &mut dyn FnMut(&str) -> bool) -> Result<(u64, u64), String> {
            panic!("a known command asked the model");
        }
    }
    let mut stage = Stage::open();
    stage.clear();
    let mut ms = vec![];
    for _ in 0..35 {
        let _ = stage.said(60);
        let (stop, begin) = (AtomicBool::new(false), Instant::now());
        let mut desk = Computer::default();
        let end = Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| false).go("Press Escape.", "", &mut Nobody);
        assert!(end.error.is_none(), "{:?}", end.error);
        assert_eq!(stage.wait("down", 3)["down"], "Escape");
        ms.push(begin.elapsed().as_secs_f64() * 1000.0);
    }
    // The first few load what is needed.
    note("known-command", ms.split_off(5), json!({"from": "the command as text, to the other program getting it"}));
}

/// Real work in Notepad from the list alone, and what that costs in time.
#[cfg(windows)]
#[test]
#[ignore = "needs a free desktop"]
fn work_goes_on_without_pictures() {
    use crate::config::GlideSight;
    use crate::glide::{Computer, Mind, Run};
    struct Typist { left: usize, at: Vec<Instant>, asked: Vec<String>, pictures: usize }
    impl Mind for Typist {
        fn plan(&mut self, _: &str, prompt: &str, picture: Option<&str>, line: &mut dyn FnMut(&str) -> bool) -> Result<(u64, u64), String> {
            self.at.push(Instant::now());
            self.asked.push(prompt.to_string());
            self.pictures += picture.is_some() as usize;
            if self.left == 0 {
                line("say Written.");
                line("done");
            } else {
                self.left -= 1;
                line("type otter");
                line("look");
            }
            Ok((0, 0))
        }
    }
    eyes_stop();
    /// Closes it also when the test fails, or it stays in front of the next one.
    struct Pad(std::process::Child);
    impl Drop for Pad {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    use std::process::{Command, Stdio};
    let _pad = Pad(Command::new("notepad.exe").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    sleep(2500);
    let mut medians = vec![];
    for (name, sight) in [("round-with-live-view", GlideSight::Open), ("round-without-pictures", GlideSight::Never)] {
        if sight == GlideSight::Open {
            assert!(eyes_start());
            sleep(500);
        } else {
            eyes_stop();
        }
        let (stop, mut desk) = (AtomicBool::new(false), Computer::default());
        let mut mind = Typist { left: 12, at: vec![], asked: vec![], pictures: 0 };
        let end = Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| true).sight(sight).go("Write otter.", "", &mut mind);
        println!("{}", mind.asked.last().unwrap());
        assert!(end.error.is_none(), "{:?}", end.error);
        assert!(mind.asked.last().unwrap().contains("otterotter"), "the list does not show the text");
        if sight == GlideSight::Never {
            assert_eq!(mind.pictures, 0);
            assert!(crate::preview::eyes_copy(0, 0, &mut Vec::new()).is_none(), "the live view was started");
        }
        let ms: Vec<f64> = mind.at.windows(2).map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0).collect();
        let mut sorted = ms.clone();
        sorted.sort_by(f64::total_cmp);
        medians.push(sorted[sorted.len() / 2]);
        note(name, ms, json!({"from": "one step decided, to the screen read for the next one", "pictures": mind.pictures}));
    }
    assert!(medians[1] <= medians[0] * 1.5 + 60.0, "{medians:?}");
}

/// Looks and acts for `VOUY_SOAK_SECS`, and what the process holds must not grow.
#[cfg(windows)]
#[test]
#[ignore = "takes as long as asked"]
fn it_goes_on_for_long() {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    let secs = std::env::var("VOUY_SOAK_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
    let memory = || {
        #[repr(C)]
        #[derive(Default)]
        struct Counters { size: u32, faults: u32, peak: usize, now: usize, rest: [usize; 6] }
        #[link(name = "kernel32")]
        unsafe extern "system" { fn K32GetProcessMemoryInfo(p: *mut std::ffi::c_void, c: *mut Counters, size: u32) -> i32; }
        let mut c = Counters { size: size_of::<Counters>() as u32, ..Default::default() };
        assert!(unsafe { K32GetProcessMemoryInfo(GetCurrentProcess().0, &mut c, c.size) } != 0);
        // Private bytes.
        c.rest[4] as f64 / 1048576.0
    };
    let handles = || {
        let mut n = 0;
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) }.unwrap();
        n
    };
    let mut stage = Stage::open();
    let (begin, mut rows, mut rounds) = (Instant::now(), vec![], 0u32);
    let (mut pressed, mut missed) = (0, 0);
    while begin.elapsed() < Duration::from_secs(secs) {
        let said = react(&mut stage, "soak-reaction", 20, 0, 1);
        pressed += said["ms"].as_array().unwrap().len();
        missed += said["missed"].as_u64().unwrap();
        hands::hold("w", Some(0.05)).unwrap();
        sleep(120);
        eyes_text();
        if rounds % 4 == 3 { eyes_stop(); }
        rounds += 1;
        rows.push(json!({"at": begin.elapsed().as_secs(), "mb": memory(), "handles": handles()}));
        println!("{}", rows.last().unwrap());
    }
    note("soak", vec![], json!({"rounds": rounds, "pressed": pressed, "missed": missed, "rows": rows}));
    // The first rounds fill what is kept.
    let settled = &rows[(rows.len() / 4).min(rows.len() - 1)];
    let last = rows.last().unwrap();
    assert!(last["handles"].as_u64().unwrap() <= settled["handles"].as_u64().unwrap() + 60, "{settled} {last}");
    assert!(last["mb"].as_f64().unwrap() <= settled["mb"].as_f64().unwrap() + 80.0, "{settled} {last}");
    assert!(missed * 50 <= pressed as u64, "{missed} of {pressed}");
}
