#![allow(dead_code)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use vv_frame::Frame;

/// A fresh folder for one test, removed when it goes out of scope.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("vv-media-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Folder(p)
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if std::env::var_os("VV_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Runs the system FFmpeg inside the folder. `args` are split at spaces.
pub fn ffmpeg(folder: &Folder, args: &str) {
    ffmpeg_fed(folder, args, &[]);
}

pub fn ffmpeg_fed(folder: &Folder, args: &str, input: &[u8]) {
    let mut c = Command::new("ffmpeg")
        .args(["-y", "-v", "error"])
        .args(args.split_whitespace())
        .current_dir(&folder.0)
        .stdin(Stdio::piped())
        .spawn()
        .expect("these tests need the ffmpeg program");
    c.stdin.take().unwrap().write_all(input).unwrap();
    assert!(c.wait().unwrap().success(), "ffmpeg {args}");
}

/// One value from ffprobe. `what` is such as "stream=codec_name".
pub fn ffprobe(folder: &Folder, args: &str, file: &str) -> String {
    let o =
        Command::new("ffprobe").args(["-v", "error", "-of", "default=nw=1"]).args(args.split_whitespace()).arg(file).current_dir(&folder.0).output().unwrap();
    assert!(o.status.success(), "ffprobe {args} {file}: {}", String::from_utf8_lossy(&o.stderr));
    assert!(o.stderr.is_empty(), "ffprobe {args} {file}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

pub const BITS: usize = 10;

/// Frame number as ten black or white bars.
pub fn bars(n: usize, w: usize, h: usize) -> Vec<u8> {
    let row: Vec<u8> = (0..w).flat_map(|x| [if n >> (x * BITS / w) & 1 == 1 { 235u8 } else { 20 }; 3]).collect();
    row.repeat(h)
}

pub fn bars_frame(n: usize, w: usize, h: usize) -> Frame {
    Frame::from_fn(w, h, |x, _| {
        let v = if n >> (x * BITS / w) & 1 == 1 { 0.92 } else { 0.08 };
        [v, v, v, 1.0]
    })
}

pub fn number(f: &Frame) -> usize {
    (0..BITS).filter(|b| f.at((2 * b + 1) * f.width() / (2 * BITS), f.height() / 2)[0] > 0.5).map(|b| 1 << b).sum()
}

pub fn numbered(folder: &Folder, count: usize, rate: &str, args: &str) {
    let (w, h) = (160, 96);
    let data: Vec<u8> = (0..count).flat_map(|n| bars(n, w, h)).collect();
    ffmpeg_fed(folder, &format!("-f rawvideo -pix_fmt rgb24 -s {w}x{h} -r {rate} -i - {args}"), &data);
}

pub fn close(a: [f32; 4], b: [f32; 4], by: f32) -> bool {
    a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= by)
}

/// Stereo samples with single clicks at the given places.
pub fn clicks(at: &[usize], len: usize) -> Vec<u8> {
    let mut s = vec![0i16; len * 2];
    for a in at {
        s[a * 2] = 28000;
        s[a * 2 + 1] = 28000;
    }
    s.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Place of the largest left sample in a range.
pub fn loudest(s: &[f32], from: usize, to: usize) -> usize {
    (from..to.min(s.len() / 2)).max_by(|a, b| s[a * 2].abs().total_cmp(&s[b * 2].abs())).unwrap()
}
