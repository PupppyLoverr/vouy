//! An animation as an MP4 or WebM file, made by the ffmpeg that is installed. The pictures go through a pipe, one at a time.

use std::ffi::OsString;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use vds_doc::Color;
use vds_render::tiny_skia::Pixmap;

use crate::file::{self, FileError};
use crate::ops::Film;
use crate::tools::plain;

pub const MAX_FRAMES: usize = 3600;
/// Larger ones are more than many players and encoders take.
pub const MAX_VIDEO_SIDE: f32 = 4096.;
const MAX_VIDEO_PIXELS: f64 = 6e9;
/// How long ffmpeg may take for one picture, and for the end of the file.
const ONE: Duration = Duration::from_secs(120);
const LAST: Duration = Duration::from_secs(600);
const ASK: Duration = Duration::from_secs(20);
const MAX_LIST: u64 = 1 << 20;
const MAX_WORDS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mp4,
    Webm,
}

impl Kind {
    pub fn of(path: &Path) -> Option<Self> {
        let ending = path.extension()?;
        [Self::Mp4, Self::Webm].into_iter().find(|k| ending.eq_ignore_ascii_case(k.ending()))
    }

    pub fn ending(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Webm => "webm",
        }
    }

    fn encoders(self) -> &'static [&'static str] {
        match self {
            Self::Mp4 => &["libx264", "h264_videotoolbox", "h264_mf", "libopenh264"],
            Self::Webm => &["libvpx-vp9"],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub kind: Kind,
    pub fps: u32,
    pub scale: f32,
    /// What lies behind the animation. Without a color it stays transparent, which only WebM can do.
    pub paper: Option<Color>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Made {
    pub frames: usize,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

/// What another thread may see and say while a video is made.
#[derive(Default)]
pub struct Watch {
    stop: AtomicBool,
    percent: std::sync::atomic::AtomicU32,
}

impl Watch {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn percent(&self) -> u32 {
        self.percent.load(Ordering::Relaxed)
    }

    pub fn is_cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum VideoError {
    #[error("MP4 and WebM files are made with ffmpeg, which was not found. {}", how_to_install())]
    NoFfmpeg,
    #[error("The ffmpeg at {0} can not make {1} files. Install a full version. {how}", how = how_to_install())]
    NoEncoder(String, &'static str),
    #[error("The export was cancelled.")]
    Cancelled,
    #[error("{0}")]
    Invalid(String),
    #[error("ffmpeg could not make the video. {0}")]
    Failed(String),
    #[error(transparent)]
    File(#[from] FileError),
}

fn how_to_install() -> &'static str {
    if cfg!(target_os = "macos") {
        "With Homebrew: brew install ffmpeg."
    } else if cfg!(windows) {
        "In a terminal: winget install ffmpeg. Then start the app again."
    } else {
        "Install the package ffmpeg of your system."
    }
}

/// The ffmpeg in `PATH`, or in one of the places where it usually is. An app that is started from the desktop often has a short `PATH`.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let listed: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    find_in(listed.into_iter().chain(usual_places()))
}

fn usual_places() -> Vec<PathBuf> {
    if cfg!(windows) {
        let below = |name: &str, rest: &str| std::env::var_os(name).map(|dir| Path::new(&dir).join(rest));
        return [
            below("LOCALAPPDATA", r"Microsoft\WinGet\Links"),
            below("ProgramFiles", r"WinGet\Links"),
            below("ProgramFiles", r"ffmpeg\bin"),
            below("ProgramData", r"chocolatey\bin"),
            below("USERPROFILE", r"scoop\shims"),
            below("SystemDrive", r"\ffmpeg\bin"),
        ]
        .into_iter()
        .flatten()
        .collect();
    }
    ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/usr/bin", "/home/linuxbrew/.linuxbrew/bin"].map(PathBuf::from).into()
}

/// Folders that are not absolute are left out, so that no program next to a design is ever started.
fn find_in(folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    folders.filter(|f| f.is_absolute()).map(|f| f.join(name)).find(|p| runs(p))
}

fn runs(path: &Path) -> bool {
    let Ok(info) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&info.permissions()) & 0o111 == 0 {
        return false;
    }
    info.is_file()
}

fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    // It would make ffmpeg write a log file.
    c.env_remove("FFREPORT").arg("-hide_banner");
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut c, CREATE_NO_WINDOW);
    }
    c
}

/// ffmpeg while it works. It ends with this value, also when a picture can not be drawn.
struct Running {
    child: Arc<Mutex<Child>>,
    until: Arc<Mutex<Instant>>,
    late: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    guard: Option<JoinHandle<()>>,
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Running {
    /// Another thread ends ffmpeg when it is told to stop or when time runs out. A full pipe would block this one.
    fn new(child: Child, time: Duration, watch: Arc<Watch>) -> Self {
        let child = Arc::new(Mutex::new(child));
        let until = Arc::new(Mutex::new(Instant::now() + time));
        let (late, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let guard = std::thread::spawn({
            let (child, until, late, done) = (child.clone(), until.clone(), late.clone(), done.clone());
            move || {
                while !done.load(Ordering::Relaxed) {
                    let over = Instant::now() > *held(&until);
                    if over || watch.is_cancelled() {
                        late.store(over, Ordering::Relaxed);
                        let _ = held(&child).kill();
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
        });
        Self { child, until, late, done, guard: Some(guard) }
    }

    fn give(&self, time: Duration) {
        *held(&self.until) = Instant::now() + time;
    }

    fn wait(&self) -> std::io::Result<ExitStatus> {
        loop {
            if let Some(status) = held(&self.child).try_wait()? {
                return Ok(status);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
        if let Some(guard) = self.guard.take() {
            let _ = guard.join();
        }
        let mut child = held(&self.child);
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// The first of the encoders for `kind` that this ffmpeg has.
fn encoder(program: &Path, kind: Kind, watch: &Arc<Watch>) -> Result<&'static str, VideoError> {
    let failed = |e: std::io::Error| VideoError::Failed(format!("It could not be started: {e}."));
    let mut child = command(program).arg("-encoders").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(failed)?;
    let out = child.stdout.take();
    let running = Running::new(child, ASK, watch.clone());
    let mut list = Vec::new();
    if let Some(out) = out {
        out.take(MAX_LIST).read_to_end(&mut list).map_err(failed)?;
    }
    if watch.is_cancelled() {
        return Err(VideoError::Cancelled);
    }
    if running.late.load(Ordering::Relaxed) {
        return Err(VideoError::Failed("It did not answer.".into()));
    }
    let list = String::from_utf8_lossy(&list);
    let has = |name: &str| list.lines().any(|l| l.split_whitespace().nth(1) == Some(name));
    kind.encoders().iter().copied().find(|e| has(e)).ok_or_else(|| VideoError::NoEncoder(program.display().to_string(), kind.ending()))
}

/// Everything ffmpeg is told. It may read the pipe only, and write `to` only.
fn arguments(o: &Options, encoder: &str, (w, h): (u32, u32), to: &Path) -> Vec<OsString> {
    let clear = o.paper.is_none();
    let pixels = if clear { "yuva420p" } else { "yuv420p" };
    let (size, fps) = (format!("{w}x{h}"), o.fps.to_string());
    let look = format!("scale=out_color_matrix=bt709:out_range=tv,format={pixels},setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709");
    let rate = ((f64::from(w) * f64::from(h) * f64::from(o.fps) * 0.15) as u64).clamp(1_000_000, 80_000_000).to_string();
    let mut all: Vec<&str> = vec!["-loglevel", "error", "-nostats", "-protocol_whitelist", "pipe", "-f", "rawvideo", "-pixel_format", "rgba"];
    all.extend(["-video_size", &size, "-framerate", &fps, "-i", "pipe:0", "-map", "0:v:0", "-map_metadata", "-1", "-vf", &look, "-c:v", encoder]);
    match encoder {
        "libx264" => all.extend(["-preset", "medium", "-crf", "18"]),
        "libvpx-vp9" => all.extend(["-crf", "24", "-b:v", "0", "-deadline", "good", "-cpu-used", "4", "-row-mt", "1"]),
        _ => all.extend(["-b:v", &rate]),
    }
    if clear {
        all.extend(["-auto-alt-ref", "0"]);
    }
    if o.kind == Kind::Mp4 {
        all.extend(["-movflags", "+faststart"]);
    }
    all.extend(["-y", "-f", o.kind.ending()]);
    let mut all: Vec<OsString> = all.into_iter().map(OsString::from).collect();
    let mut target = OsString::from("file:");
    target.push(plain(to));
    all.push(target);
    all
}

/// Straight RGBA with even sides, which the encoders need. An odd picture repeats its last column or row.
fn raw(picture: &Pixmap, paper: Option<Color>, out: &mut Vec<u8>) {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let back = paper.map(|c| [c.r, c.g, c.b].map(|v| v.clamp(0., 1.) * 255.));
    out.clear();
    for y in 0..h.next_multiple_of(2) {
        let y = y.min(h - 1);
        for x in 0..w.next_multiple_of(2) {
            let p = picture.pixels()[y * w + x.min(w - 1)];
            let a = p.alpha();
            out.extend(match back {
                _ if a == 255 => [p.red(), p.green(), p.blue(), 255],
                Some(b) => {
                    let rest = f32::from(255 - a) / 255.;
                    let on = |c: u8, b: f32| (f32::from(c) + b * rest).round().min(255.) as u8;
                    [on(p.red(), b[0]), on(p.green(), b[1]), on(p.blue(), b[2]), 255]
                }
                None => {
                    let c = p.demultiply();
                    [c.red(), c.green(), c.blue(), a]
                }
            });
        }
    }
}

/// The moments to draw, when the video is not too large.
fn moments(film: &Film, o: &Options) -> Result<Vec<f32>, VideoError> {
    let wrong = |s: &str| Err(VideoError::Invalid(s.into()));
    if !(1..=60).contains(&o.fps) {
        return wrong("Choose between 1 and 60 pictures a second.");
    }
    if o.kind == Kind::Mp4 && o.paper.is_none() {
        return wrong("Only WebM can have a transparent background.");
    }
    let moments = film.moments(o.fps);
    let (w, h) = film.size();
    let (w, h) = (w * o.scale, h * o.scale);
    let pixels = f64::from(w) * f64::from(h) * moments.len() as f64;
    if !(0.05..=8.).contains(&o.scale) || !(w <= MAX_VIDEO_SIDE && h <= MAX_VIDEO_SIDE && pixels <= MAX_VIDEO_PIXELS) || moments.len() > MAX_FRAMES {
        return wrong(
            "This video would be too large. It can have 4096 pixels on a side and 3600 pictures. Choose a smaller size, fewer pictures or a shorter timeline.",
        );
    }
    Ok(moments)
}

/// Makes the file with the ffmpeg that is installed. Until it is complete it has another name next to `to`.
pub fn write(film: &mut Film, o: &Options, to: &Path, overwrite: bool, watch: &Arc<Watch>) -> Result<Made, VideoError> {
    // The size is checked first, so that this answer does not depend on what is installed.
    moments(film, o)?;
    write_with(&find_ffmpeg().ok_or(VideoError::NoFfmpeg)?, film, o, to, overwrite, watch)
}

fn write_with(program: &Path, film: &mut Film, o: &Options, to: &Path, overwrite: bool, watch: &Arc<Watch>) -> Result<Made, VideoError> {
    let moments = moments(film, o)?;
    let paper = o.paper.map(|c| Color { r: 1. + (c.r - 1.) * c.a, g: 1. + (c.g - 1.) * c.a, b: 1. + (c.b - 1.) * c.a, a: 1. });
    let o = &Options { paper, ..*o };
    if let Some(paper) = paper {
        film.on(paper);
    }
    let to = std::path::absolute(to).map_err(FileError::write)?;
    let to = to.as_path();
    if !overwrite && to.symlink_metadata().is_ok() {
        return Err(FileError::Exists.into());
    }
    let encoder = encoder(program, o.kind, watch)?;
    file::write_with(to, overwrite, |temp| run(program, film, o, encoder, &moments, temp, watch))
}

fn run(program: &Path, film: &mut Film, o: &Options, encoder: &str, moments: &[f32], to: &Path, watch: &Arc<Watch>) -> Result<Made, VideoError> {
    let mut draw = |t: f32| film.picture(t, o.scale).ok_or_else(|| VideoError::Invalid("The pictures could not be drawn.".into()));
    let mut picture = draw(moments.first().copied().unwrap_or_default())?;
    let sides = (picture.width(), picture.height());
    let size = (sides.0.next_multiple_of(2), sides.1.next_multiple_of(2));
    let failed = |e: std::io::Error| VideoError::Failed(format!("It could not be started: {e}."));
    let mut child =
        command(program).args(arguments(o, encoder, size, to)).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(failed)?;
    let (mut pipe, words) = (child.stdin.take(), child.stderr.take());
    let running = Running::new(child, ONE, watch.clone());
    let words = std::thread::spawn(move || words.map(first_words).unwrap_or_default());
    let mut data = Vec::new();
    let mut broken = false;
    for (i, t) in moments.iter().enumerate() {
        if watch.is_cancelled() {
            return Err(VideoError::Cancelled);
        }
        if i > 0 {
            picture = draw(*t)?;
        }
        if (picture.width(), picture.height()) != sides {
            return Err(VideoError::Invalid("The pictures could not be drawn.".into()));
        }
        raw(&picture, o.paper, &mut data);
        running.give(ONE);
        if let Some(Err(_)) = pipe.as_mut().map(|p: &mut ChildStdin| p.write_all(&data)) {
            broken = true;
            break;
        }
        watch.percent.store(((i + 1) * 99 / moments.len()) as u32, Ordering::Relaxed);
    }
    drop(pipe);
    running.give(LAST);
    let status = running.wait().map_err(FileError::write)?;
    if watch.is_cancelled() {
        return Err(VideoError::Cancelled);
    }
    if running.late.load(Ordering::Relaxed) {
        return Err(VideoError::Failed("It took too long.".into()));
    }
    let bytes = std::fs::metadata(to).map_or(0, |m| m.len());
    if broken || !status.success() || bytes == 0 {
        return Err(VideoError::Failed(words.join().unwrap_or_default()));
    }
    Ok(Made { frames: moments.len(), width: size.0, height: size.1, bytes })
}

/// The last line of what ffmpeg says first. The rest is read too, or ffmpeg would wait.
fn first_words(mut from: impl Read) -> String {
    let (mut kept, mut part) = (Vec::new(), [0; 1024]);
    loop {
        match from.read(&mut part) {
            Ok(0) => break,
            Ok(n) => kept.extend_from_slice(&part[..n.min(MAX_WORDS - kept.len())]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let all = String::from_utf8_lossy(&kept);
    let line = all.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("It gave no reason.");
    line.chars().filter(|c| !c.is_control()).take(300).collect()
}

#[cfg(test)]
mod tests;
