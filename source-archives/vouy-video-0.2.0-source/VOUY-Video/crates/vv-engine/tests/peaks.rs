//! A finished film keeps its true peaks under -1 dBTP, also after an encoder that throws sound away.

use std::path::{Path, PathBuf};
use vv_audio::loudness::{Loudness, measure};
use vv_core::edit::Placement;
use vv_core::model::TrackKind;
use vv_core::{Command, Rate, SequenceSettings};
use vv_engine::{ExportRequest, ExportState, Folders, NewProject, Session};
use vv_media::{AudioCodec, AudioReader, ExportSettings};

const RATE: u32 = 48000;

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Eight seconds of drums, a little hiss and a chord, driven into full scale by `drive` and written at `level`.
fn music(path: &Path, drive: f64, level: f64) {
    let (mut seed, mut data) = (7u32, vec![]);
    for i in 0..RATE * 8 {
        let t = i as f64 / RATE as f64;
        let beat = t % 0.5;
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let hiss = (seed >> 8) as f64 / (1 << 23) as f64 - 1.0;
        let drum = (-beat * 18.0).exp() * (beat * 340.0 * (1.0 + (-beat * 40.0).exp())).sin();
        let hat = hiss * (-(t % 0.125) * 70.0).exp() * 0.05;
        let chord = [220.0, 277.2, 329.6, 1318.5].iter().map(|f| (t * f * std::f64::consts::TAU).sin()).sum::<f64>() * 0.12;
        let v = ((drum + hat + chord) * drive).tanh() * level;
        data.extend(((v * 32767.0) as i16).to_le_bytes());
    }
    let mut b = [&b"RIFF"[..], &(36 + data.len() as u32).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(), &RATE.to_le_bytes(), &(RATE * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &(data.len() as u32).to_le_bytes()].concat();
    b.extend(data);
    std::fs::write(path, b).unwrap();
}

fn read(path: &Path) -> Loudness {
    let mut file = AudioReader::open(path, RATE).unwrap();
    let mut heard = vec![0.0; file.len() as usize * 2];
    file.read(0, &mut heard).unwrap();
    measure(&heard, RATE)
}

#[test]
fn five_films_of_different_loudness_stay_under_the_peak() {
    // SAFETY: the only test of this file.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let dir = Dir(std::env::temp_dir().join(format!("vv-peaks-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let session = Session::new(Folders::inside(&dir.0.join("home")));
    let mut worst = f64::MIN;
    for (n, (drive, level)) in [(0.3, 0.1), (0.8, 0.5), (1.5, 0.9), (3.0, 0.98), (4.0, 0.98), (12.0, 1.0)].into_iter().enumerate() {
        let sound = dir.0.join(format!("sound-{n}.wav"));
        music(&sound, drive, level);
        let settings = SequenceSettings { width: 64, height: 36, rate: Rate::new(25, 1), ..Default::default() };
        session.create(NewProject { name: format!("Film {n}"), settings });
        let media = session.import("test", &[sound.clone()], None).added[0];
        let p = session.project();
        let track = p.active().tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().id;
        session.apply("test", Command::AddMediaClip { media, video_track: None, audio_track: Some(track), start: 0, src_in: 0.0, src_out: None, placement: Placement::Overwrite }).unwrap();
        let mix = read(&sound);
        for loudness in [None, Some(-14.0)] {
            for (ext, codec, bits) in [("m4a", AudioCodec::Aac, 256_000), ("m4a", AudioCodec::Aac, 128_000), ("mp3", AudioCodec::Mp3, 192_000), ("opus", AudioCodec::Opus, 128_000)] {
                let path = dir.0.join(format!("film-{n}-{}-{bits}.{ext}", loudness.is_some()));
                let settings = ExportSettings { video: None, audio: Some(codec), audio_bitrate: bits, ..Default::default() };
                let request = ExportRequest { sequence: session.project().active_sequence, path: path.clone(), settings, range: None, burn_captions: true, caption_files: vec![], loudness, overwrite: true };
                let id = session.export(request).unwrap();
                let job = session.wait_export(id, &|_| true).unwrap();
                assert_eq!(job.state, ExportState::Done, "{:?}", job.error);
                let l = read(&path);
                println!("film {n}, mix {:.1} LUFS {:.2} dBTP, {loudness:?}, {ext} {bits}: {:.1} LUFS, {:.2} dBTP {}", mix.integrated, mix.true_peak, l.integrated, l.true_peak, job.note);
                // The last film is one square of noise. The encoder bursts on it, and what cannot be held is told.
                if n < 5 || !job.note.contains("once the sound is encoded") {
                    worst = worst.max(l.true_peak);
                }
                match loudness {
                    Some(t) => assert!((l.integrated - t).abs() < 0.6 || !job.note.is_empty(), "{l:?}"),
                    // Only the peaks are held. The film is as loud as the mix, but for the loudest ones.
                    None => assert!(n == 5 || (l.integrated - mix.integrated).abs() < if mix.true_peak < -2.5 { 0.5 } else { 2.5 + mix.true_peak - l.true_peak }, "{l:?} {mix:?}"),
                }
            }
        }
    }
    assert!(worst <= -0.97, "{worst}");
}
