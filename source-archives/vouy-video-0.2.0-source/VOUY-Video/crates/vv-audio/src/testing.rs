//! Signals and checks shared by the tests.

use std::f64::consts::PI;
use std::io::Write;
use std::process::{Command, Stdio};

pub fn sine(freq: f64, gain: f64, seconds: f64, rate: u32) -> Vec<f32> {
    (0..(seconds * rate as f64) as usize).flat_map(|i| [(gain * (2.0 * PI * freq * i as f64 / rate as f64).sin()) as f32; 2]).collect()
}

pub fn left(v: &[f32]) -> Vec<f32> {
    v.chunks_exact(2).map(|f| f[0]).collect()
}

pub fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

pub fn rms_db(v: &[f32]) -> f64 {
    20.0 * rms(v).max(1e-12).log10()
}

/// Amplitude of one frequency in a mono signal.
pub fn tone(v: &[f32], freq: f64, rate: u32) -> f64 {
    let w = 2.0 * PI * freq / rate as f64;
    let n = v.len() as f64;
    let (mut a, mut b, mut s) = (0.0, 0.0, 0.0);
    for (i, x) in v.iter().enumerate() {
        let h = 0.5 - 0.5 * (2.0 * PI * i as f64 / n).cos();
        a += *x as f64 * h * (w * i as f64).cos();
        b += *x as f64 * h * (w * i as f64).sin();
        s += h;
    }
    2.0 * a.hypot(b) / s
}

fn raw(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// Runs system ffmpeg with stereo float sound on its input. None when ffmpeg is not installed.
pub fn ffmpeg(input: &[f32], rate: u32, args: &[&str]) -> Option<(Vec<u8>, String)> {
    let mut c = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-f", "f32le", "-ar", &rate.to_string(), "-ac", "2", "-i", "pipe:0"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdin = c.stdin.take()?;
    let data = raw(input);
    let feed = std::thread::spawn(move || stdin.write_all(&data));
    let out = c.wait_with_output().ok()?;
    feed.join().ok()?.ok();
    Some((out.stdout, String::from_utf8_lossy(&out.stderr).into_owned()))
}

/// Integrated loudness, range and true peak by ffmpeg.
pub fn ffmpeg_loudness(input: &[f32], rate: u32) -> Option<[f64; 3]> {
    let (_, log) = ffmpeg(input, rate, &["-af", "ebur128=peak=true", "-f", "null", "-"])?;
    let s = &log[log.rfind("Summary:")?..];
    let get = |k: &str| s[s.find(k)? + k.len()..].split_whitespace().next()?.parse().ok();
    Some([get("I:")?, get("LRA:")?, get("Peak:")?])
}

/// Decodes a file to stereo floats with ffmpeg.
pub fn decode(path: &str, rate: u32, start: f64, seconds: f64) -> Option<Vec<f32>> {
    if !std::path::Path::new(path).exists() {
        return None;
    }
    let o = Command::new("ffmpeg")
        .args(["-v", "error", "-ss", &start.to_string(), "-t", &seconds.to_string(), "-i", path, "-f", "f32le", "-ar", &rate.to_string(), "-ac", "2", "-"])
        .output()
        .ok()?;
    let v: Vec<f32> = o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    (!v.is_empty()).then_some(v)
}

/// Processor time of this thread, so that a busy machine does not spoil a measurement.
pub struct Watch(f64, std::time::Instant);

fn on_cpu() -> Option<f64> {
    let s = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    Some(s.split_whitespace().next()?.parse::<f64>().ok()? * 1e-9)
}

impl Watch {
    pub fn new() -> Self {
        Watch(on_cpu().unwrap_or(0.0), std::time::Instant::now())
    }

    pub fn seconds(&self) -> f64 {
        on_cpu().map_or_else(|| self.1.elapsed().as_secs_f64(), |t| t - self.0)
    }
}
