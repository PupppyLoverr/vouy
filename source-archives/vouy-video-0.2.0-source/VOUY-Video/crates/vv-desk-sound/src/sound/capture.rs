//! Records from a microphone.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;

use super::audition::{RATE, read_file};

pub const NO_INPUT: &str = "No microphone was found. Connect one, then look again.";

/// What the microphone hears.
#[derive(Default)]
struct Hearing {
    /// Interleaved, with one or two channels.
    samples: Vec<f32>,
    recording: bool,
    /// The loudest sample of each side since somebody last asked.
    peak: [f32; 2],
    /// Seconds between the moment a sound reaches the microphone and the moment it arrives here.
    delay: f64,
    error: Option<String>,
}

impl Hearing {
    fn take(&mut self, data: impl Iterator<Item = f32>, channels: usize, used: usize) {
        for (i, v) in data.enumerate() {
            let c = i % channels;
            if c >= used {
                continue;
            }
            self.peak[c] = self.peak[c].max(v.abs());
            if self.recording {
                self.samples.push(v);
            }
        }
        if used == 1 {
            self.peak[1] = self.peak[0];
        }
    }
}

/// A microphone that is switched on. It goes off when this is dropped.
pub struct Capture {
    hearing: Arc<Mutex<Hearing>>,
    pub rate: u32,
    pub channels: u16,
    _on: Sender<()>,
}

/// Names of the microphones, the usual one first. Slow, so not for the window thread.
pub fn devices() -> Vec<String> {
    let host = cpal::default_host();
    let name = |d: &cpal::Device| d.description().map(|d| d.name().to_string()).ok();
    // Linux also lists a device that only ever gives silence.
    let real = |d: &cpal::Device| d.id().is_ok_and(|id| !id.to_string().ends_with(":null")) && d.default_input_config().is_ok();
    let mut out: Vec<String> = vec![];
    for d in host.default_input_device().into_iter().chain(host.input_devices().into_iter().flatten()).filter(real) {
        out.extend(name(&d).filter(|n| !out.contains(n)));
    }
    out
}

fn find(name: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    let is = |d: &cpal::Device| d.description().is_ok_and(|x| Some(x.name()) == name);
    let usual = host.default_input_device();
    match (name, usual) {
        (None, d) => d,
        (Some(_), Some(d)) if is(&d) => Some(d),
        _ => host.input_devices().ok()?.find(is),
    }
}

impl Capture {
    /// Switches a microphone on, or the usual one. Waits for the device, so not for the window thread.
    pub fn open(name: Option<String>) -> Result<Capture, String> {
        let hearing = Arc::<Mutex<Hearing>>::default();
        let (on, off) = channel::<()>();
        let (tell, told) = channel::<Result<(u32, u16), String>>();
        let h = hearing.clone();
        // A stream may not move between threads, so it lives and ends on this one.
        std::thread::Builder::new()
            .name("microphone".into())
            .spawn(move || match start(name.as_deref(), h) {
                Ok((_stream, rate, channels)) => {
                    tell.send(Ok((rate, channels))).ok();
                    off.recv().ok();
                }
                Err(e) => _ = tell.send(Err(e)),
            })
            .map_err(|e| e.to_string())?;
        let (rate, channels) = told.recv_timeout(Duration::from_secs(5)).map_err(|_| "The microphone does not answer.".to_string())??;
        Ok(Capture { hearing, rate, channels, _on: on })
    }

    /// The loudest sample of each side since the last call.
    pub fn peak(&self) -> [f32; 2] {
        std::mem::take(&mut self.hearing.lock().peak)
    }

    pub fn error(&self) -> Option<String> {
        self.hearing.lock().error.clone()
    }

    pub fn begin(&self) {
        let mut h = self.hearing.lock();
        h.samples.clear();
        h.recording = true;
    }

    /// Seconds recorded so far.
    pub fn seconds(&self) -> f64 {
        self.hearing.lock().samples.len() as f64 / self.channels as f64 / self.rate as f64
    }

    /// Seconds between a sound and its arrival here.
    pub fn delay(&self) -> f64 {
        self.hearing.lock().delay
    }

    pub fn finish(&self) -> Vec<f32> {
        let mut h = self.hearing.lock();
        h.recording = false;
        std::mem::take(&mut h.samples)
    }
}

fn start(name: Option<&str>, hearing: Arc<Mutex<Hearing>>) -> Result<(cpal::Stream, u32, u16), String> {
    let device = find(name).ok_or(NO_INPUT)?;
    let usual = device.default_input_config().map_err(|_| NO_INPUT)?;
    // The rate of films when the device has it, so that nothing has to be converted.
    let config = (device.supported_input_configs().into_iter().flatten())
        .filter(|c| c.channels() == usual.channels() && c.sample_format() == usual.sample_format())
        .find_map(|c| c.try_with_sample_rate(RATE))
        .unwrap_or(usual);
    let (rate, channels) = (config.sample_rate(), config.channels().max(1));
    let used = channels.min(2);
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let made = match format {
        cpal::SampleFormat::F32 => listen::<f32>(&device, config, used, hearing),
        cpal::SampleFormat::I16 => listen::<i16>(&device, config, used, hearing),
        cpal::SampleFormat::I24 => listen::<cpal::I24>(&device, config, used, hearing),
        cpal::SampleFormat::I32 => listen::<i32>(&device, config, used, hearing),
        cpal::SampleFormat::U16 => listen::<u16>(&device, config, used, hearing),
        cpal::SampleFormat::U8 => listen::<u8>(&device, config, used, hearing),
        f => return Err(format!("This microphone uses the format {f}, which the app cannot read.")),
    };
    let s = made.map_err(|e| format!("The microphone could not be opened. {e}"))?;
    s.play().map_err(|e| format!("The microphone could not be started. {e}"))?;
    Ok((s, rate, used))
}

fn listen<T>(device: &cpal::Device, config: cpal::StreamConfig, used: u16, hearing: Arc<Mutex<Hearing>>) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = config.channels as usize;
    let bad = hearing.clone();
    device.build_input_stream(
        config,
        move |data: &[T], info: &cpal::InputCallbackInfo| {
            let t = info.timestamp();
            let mut h = hearing.lock();
            h.delay = t.callback.duration_since(t.capture).as_secs_f64().min(0.5);
            h.take(data.iter().map(|v| <f32 as cpal::FromSample<T>>::from_sample_(*v)), channels, used as usize);
        },
        move |e| bad.lock().error = Some(e.to_string()),
        None,
    )
}

/// Some boxes give a single microphone as one side of a stereo pair. Then both sides get it.
pub fn even_out(samples: &mut [f32]) {
    let peak = |c: usize| samples.iter().skip(c).step_by(2).fold(0f32, |a, v| a.max(v.abs()));
    let (l, r) = (peak(0), peak(1));
    let from = match () {
        _ if l > 0.001 && r < l * 0.01 => 0,
        _ if r > 0.001 && l < r * 0.01 => 1,
        _ => return,
    };
    for f in samples.chunks_exact_mut(2) {
        f[1 - from] = f[from];
    }
}

/// Writes a recording as a WAV file at 48 kHz.
pub fn save(path: &Path, mut samples: Vec<f32>, channels: u16, rate: u32) -> Result<(), String> {
    if channels == 2 {
        even_out(&mut samples);
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("The folder for recordings could not be made. {e}"))?;
    }
    let write = |p: &Path, s: &[f32], c: u16, r: u32| vv_engine::write_wav(p, s, c, r).map_err(|e| format!("The recording could not be saved. {e}"));
    if rate == RATE {
        return write(path, &samples, channels, rate);
    }
    // The reader of media files converts with a good filter.
    let raw = path.with_extension("raw.wav");
    write(&raw, &samples, channels, rate)?;
    let done = read_file(&raw).and_then(|s| write(path, &s, 2, RATE));
    std::fs::remove_file(&raw).ok();
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_two_channels_are_kept() {
        let mut h = Hearing { recording: true, ..Default::default() };
        h.take((0..8).map(|i| i as f32 / 10.), 4, 2);
        assert_eq!(h.samples, [0., 0.1, 0.4, 0.5]);
        assert_eq!(h.peak, [0.4, 0.5]);
    }

    #[test]
    fn a_microphone_on_one_side_is_heard_on_both() {
        let mut one = vec![0.5, 0., -0.25, 0.];
        even_out(&mut one);
        assert_eq!(one, [0.5, 0.5, -0.25, -0.25]);
        let mut both = vec![0.5, 0.2, -0.25, 0.1];
        even_out(&mut both);
        assert_eq!(both, [0.5, 0.2, -0.25, 0.1]);
    }

    #[test]
    fn other_rates_become_48_kilohertz() {
        let dir = std::env::temp_dir().join(format!("vouy-capture-{}", std::process::id()));
        let path = dir.join("take.wav");
        let tone: Vec<f32> = (0..44100).map(|i| (i as f32 / 44100. * 440. * std::f32::consts::TAU).sin() * 0.5).collect();
        save(&path, tone, 1, 44100).unwrap();
        let back = read_file(&path).unwrap();
        assert!((back.len() as i64 / 2 - 48000).abs() < 200, "{}", back.len());
        assert!(back.iter().fold(0f32, |a, v| a.max(v.abs())) > 0.45);
        assert!(!path.with_extension("raw.wav").exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
