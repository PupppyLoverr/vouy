//! Lets the user hear a sound that is not in the film yet.

use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use gpui::{App, AppContext, Context, Entity, Global, SharedString};
use parking_lot::Mutex;

use crate::state::transport;
use crate::ui::{Tone, toast};

/// Every sound here is stereo at this rate.
pub const RATE: u32 = 48000;

/// What the sound card is fed from.
#[derive(Default)]
struct Reel {
    samples: Arc<Vec<f32>>,
    at: f64,
    volume: f32,
    on: bool,
}

impl Reel {
    /// The next sample, `step` frames of the sound further.
    fn next(&mut self, step: f64) -> [f32; 2] {
        let count = self.samples.len() / 2;
        let i = self.at as usize;
        if !self.on || i >= count {
            self.on = false;
            return [0.; 2];
        }
        let k = (self.at - i as f64) as f32;
        let j = (i + 1).min(count - 1);
        self.at += step;
        [0, 1].map(|c| (self.samples[i * 2 + c] * (1. - k) + self.samples[j * 2 + c] * k) * self.volume)
    }
}

/// The sound that is being listened to. One at a time.
pub struct Audition {
    reel: Arc<Mutex<Reel>>,
    /// Ends the output thread when it is dropped.
    output: Option<Sender<()>>,
    /// What is heard or being made now.
    key: Option<SharedString>,
    making: bool,
    /// Counts requests, so that a late one is dropped.
    turn: usize,
    /// The sound that was made last, so that hearing it again is instant.
    last: Option<(SharedString, Arc<Vec<f32>>)>,
}

struct Shared(Entity<Audition>);

impl Global for Shared {}

pub fn audition(cx: &mut App) -> Entity<Audition> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let made = cx.new(|cx| {
        // The film and a sound on its own are never heard at the same time.
        cx.observe(&transport(cx), |a: &mut Audition, t, cx| {
            if t.read(cx).playing && a.key.is_some() {
                a.stop(cx);
            }
        })
        .detach();
        Audition { reel: Arc::default(), output: None, key: None, making: false, turn: 0, last: None }
    });
    cx.set_global(Shared(made.clone()));
    made
}

/// How a sound stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hearing {
    No,
    Making,
    /// How much of it has been heard, from 0 to 1.
    Yes(f32),
}

pub fn hearing(key: &str, cx: &App) -> Hearing {
    let Some(a) = cx.try_global::<Shared>().map(|s| s.0.read(cx)).filter(|a| a.key.as_deref() == Some(key)) else { return Hearing::No };
    if a.making {
        return Hearing::Making;
    }
    let r = a.reel.lock();
    Hearing::Yes((r.at / (r.samples.len() as f64 / 2.).max(1.)) as f32)
}

impl Audition {
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.turn += 1;
        self.key = None;
        self.reel.lock().on = false;
        cx.notify();
    }

    /// Plays the sound with this name, or stops it when it is playing. `make` runs on another thread when the sound is
    /// not the one that was made last.
    pub fn toggle(
        &mut self,
        key: impl Into<SharedString>,
        volume: f64,
        make: impl FnOnce() -> Result<Vec<f32>, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let key = key.into();
        if self.key.as_ref() == Some(&key) {
            return self.stop(cx);
        }
        transport(cx).update(cx, |t, cx| t.pause(cx));
        self.turn += 1;
        let (turn, volume) = (self.turn, 10f64.powf(volume / 20.) as f32);
        self.reel.lock().on = false;
        self.key = Some(key.clone());
        if let Some((_, have)) = self.last.clone().filter(|(k, _)| *k == key) {
            return self.play(have, volume, cx);
        }
        self.making = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let made = cx.background_executor().spawn(async move { make() }).await;
            this.update(cx, |a, cx| {
                if a.turn != turn {
                    return;
                }
                a.making = false;
                match made {
                    Ok(s) => {
                        let s = Arc::new(s);
                        a.last = Some((key, s.clone()));
                        a.play(s, volume, cx);
                    }
                    Err(e) => {
                        a.stop(cx);
                        toast(Tone::Bad, e, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn play(&mut self, samples: Arc<Vec<f32>>, volume: f32, cx: &mut Context<Self>) {
        self.making = false;
        if self.output.is_none() {
            match open(self.reel.clone()) {
                Ok(o) => self.output = Some(o),
                Err(e) => {
                    self.stop(cx);
                    return toast(Tone::Bad, e, cx);
                }
            }
        }
        *self.reel.lock() = Reel { samples, at: 0., volume, on: true };
        let turn = self.turn;
        cx.notify();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(60)).await;
                let more = this.update(cx, |a, cx| {
                    if a.turn != turn {
                        return false;
                    }
                    cx.notify();
                    if a.reel.lock().on {
                        return true;
                    }
                    a.key = None;
                    // The sound card is given back when nothing is heard.
                    a.output = None;
                    false
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }
}

/// Opens the sound card on a thread of its own, because a stream may not move between threads.
fn open(reel: Arc<Mutex<Reel>>) -> Result<Sender<()>, String> {
    const NONE: &str = "There is no sound output on this computer. Connect speakers or headphones and try again.";
    if std::env::var_os("VOUY_VIDEO_NO_SOUND").is_some() {
        return Err("Sound is switched off for this run of the app.".into());
    }
    let (stop, stopped) = channel::<()>();
    let (tell, told) = channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("audition".into())
        .spawn(move || {
            let made = (|| -> Result<cpal::Stream, String> {
                let device = cpal::default_host().default_output_device().ok_or(NONE)?;
                let config = device.default_output_config().map_err(|_| NONE)?;
                let step = RATE as f64 / config.sample_rate() as f64;
                let format = config.sample_format();
                let config: cpal::StreamConfig = config.into();
                let made = match format {
                    cpal::SampleFormat::F32 => feed::<f32>(&device, config, step, reel),
                    cpal::SampleFormat::I16 => feed::<i16>(&device, config, step, reel),
                    cpal::SampleFormat::I32 => feed::<i32>(&device, config, step, reel),
                    cpal::SampleFormat::U16 => feed::<u16>(&device, config, step, reel),
                    cpal::SampleFormat::U8 => feed::<u8>(&device, config, step, reel),
                    f => return Err(format!("The sound output uses the format {f}, which the app cannot write.")),
                };
                let s = made.map_err(|e| format!("The sound output could not be opened. {e}"))?;
                s.play().map_err(|e| format!("The sound output could not be started. {e}"))?;
                Ok(s)
            })();
            match made {
                Ok(_stream) => {
                    tell.send(Ok(())).ok();
                    stopped.recv().ok();
                }
                Err(e) => _ = tell.send(Err(e)),
            }
        })
        .map_err(|e| e.to_string())?;
    told.recv_timeout(Duration::from_secs(2)).map_err(|_| "The sound output does not answer.".to_string())??;
    Ok(stop)
}

fn feed<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    step: f64,
    reel: Arc<Mutex<Reel>>,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = config.channels as usize;
    device.build_output_stream(
        config,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
            let mut r = reel.lock();
            for f in out.chunks_exact_mut(channels) {
                let v = r.next(step);
                for (i, x) in f.iter_mut().enumerate() {
                    *x = T::from_sample(if channels == 1 {
                        (v[0] + v[1]) * 0.5
                    } else if i < 2 {
                        v[i]
                    } else {
                        0.
                    });
                }
            }
        },
        |_| {},
        None,
    )
}

/// The samples of a file, as stereo at [`RATE`].
pub fn read_file(path: &std::path::Path) -> Result<Vec<f32>, String> {
    let mut r = vv_engine::media_io::AudioReader::open(path, RATE).map_err(|e| e.to_string())?;
    let mut out = vec![0f32; r.len().max(0) as usize * 2];
    r.read(0, &mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reel_stops_at_its_end_and_fits_other_rates() {
        let mut r = Reel { samples: Arc::new((0..100).flat_map(|i| [i as f32, -(i as f32)]).collect()), at: 0., volume: 1., on: true };
        assert_eq!(r.next(0.5), [0., 0.]);
        assert_eq!(r.next(0.5), [0.5, -0.5]);
        let mut n = 2;
        while r.on {
            r.next(0.5);
            n += 1;
        }
        assert_eq!(n, 201);
        assert_eq!(r.next(0.5), [0.; 2]);
    }
}
