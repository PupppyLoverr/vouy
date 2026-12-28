//! Checks with real models and footage. Set `VOUY_MODELS` to a folder with downloaded models and `VOUY_SAMPLES` to a folder
//! with sound and picture samples to run the heavy ones. Everything else works offline from the files in `assets`.

use std::path::{Path, PathBuf};
use std::time::Instant;
use vv_ai::speech;

fn folder(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_dir())
}

/// "And so my fellow Americans, ask not what", 16 kHz.
fn words() -> Vec<f32> {
    let wide = |b: u8| {
        let b = !b;
        let v = ((((b & 15) as i32) << 3) + 132) << ((b >> 4) & 7);
        (if b & 128 != 0 { 132 - v } else { v - 132 }) as f32 / 32768.0
    };
    include_bytes!("../assets/test/speech.ulaw").iter().map(|b| wide(*b)).collect()
}

fn two_faces() -> vv_frame::Frame {
    let mut r = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/test/two-faces.png"))).read_info().unwrap();
    let mut data = vec![0; r.output_buffer_size().unwrap()];
    let i = r.next_frame(&mut data).unwrap();
    let data: Vec<u8> = data.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect();
    vv_frame::Frame::from_rgba8(i.width as usize, i.height as usize, &data)
}

#[test]
fn hears_speech_and_ignores_the_rest() {
    let s = words();
    let found = speech::detect(&s);
    assert!((2..=3).contains(&found.len()), "{found:?}");
    assert!((0.1..0.6).contains(&found[0][0]) && (1.8..2.8).contains(&found[0][1]), "{found:?}");
    let hum: Vec<f32> = (0..32000).map(|i| (i as f32 * 0.04).sin() * 0.2).collect();
    assert!(speech::detect(&hum).is_empty() && speech::detect(&vec![0.0; 32000]).is_empty());
}

#[test]
fn cleans_a_noisy_voice() {
    let clean = words();
    let mut n = 1u32;
    let noisy: Vec<f32> = clean
        .iter()
        .map(|v| {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            v + (n >> 8) as f32 / 16777216.0 * 0.06 - 0.03
        })
        .collect();
    let out = speech::denoise(&noisy, 16000);
    assert_eq!(out.len(), noisy.len());
    // The pause between the two parts of the sentence holds only noise.
    let loud = |s: &[f32]| (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt();
    let pause = 39000..50000;
    assert!(loud(&out[pause.clone()]) < loud(&noisy[pause]) * 0.25);
    assert!(loud(&out[8000..32000]) > loud(&clean[8000..32000]) * 0.6);

    // The same at three times the rate, as films have it.
    let more = |s: &[f32]| -> Vec<f32> { (0..s.len() * 3).map(|i| s[i / 3] + (s[(i / 3 + 1).min(s.len() - 1)] - s[i / 3]) * (i % 3) as f32 / 3.0).collect() };
    let (clean, noisy) = (more(&clean), more(&noisy));
    let out = speech::denoise(&noisy, 48000);
    assert_eq!(out.len(), noisy.len());
    let pause = 117000..150000;
    assert!(loud(&out[pause.clone()]) < loud(&noisy[pause]) * 0.25);
    assert!(loud(&out[24000..96000]) > loud(&clean[24000..96000]) * 0.6);
}

#[test]
fn sees_two_people() {
    let f = two_faces();
    let faces = vv_ai::faces::find(&f);
    assert_eq!(faces.len(), 2, "{faces:?}");
    let s = vv_ai::shots::still(&std::sync::Arc::new(f.clone()));
    assert!(s.faces.len() == 2 && s.tags.iter().any(|t| t == "group") && s.descriptor.len() == 60, "{:?}", s.tags);
    let cut = vv_ai::matte::subject(&f, f.size()).unwrap();
    let alpha = |x: f32, y: f32| cut.at((x * f.width() as f32) as usize, (y * f.height() as f32) as usize)[3];
    assert!(alpha(0.25, 0.85) > 0.8 && alpha(0.74, 0.85) > 0.8 && alpha(0.5, 0.15) < 0.1 && alpha(0.03, 0.1) < 0.1);
}

/// Two scenes with a hard cut, the second one with a slow pan.
#[test]
fn tells_scenes_apart() {
    let scene = |i: usize| {
        let t = i as f32 * 0.6;
        std::sync::Arc::new(vv_frame::Frame::from_fn(320, 180, |x, y| {
            let (x, y) = (x as f32, y as f32);
            if i < 60 {
                let v = 0.12 + 0.05 * (x * 0.21).sin() * (y * 0.17).cos();
                [v * 0.5, v * 0.7, v * 1.6, 1.0]
            } else {
                let u = x + t * 2.0;
                let v = 0.5 + 0.12 * (u * 0.063).sin() * (y * 0.081).cos() + 0.1 * (u * 0.137 + y * 0.071).sin() + 0.08 * (y * 0.19 - u * 0.049).cos();
                [v, v * 0.85, v * 0.5, 1.0]
            }
        }))
    };
    let shots = vv_ai::shots::analyse_pictures(150, 25.0, 6.0, &|_, _| true, |i| Ok(Some(scene(i)))).unwrap();
    assert_eq!(shots.len(), 2, "{shots:?}");
    assert!((shots[0].end - 2.4).abs() < 1e-6 && shots[1].end == 6.0);
    assert!(shots[0].tags.iter().any(|t| t == "dark") && shots[1].tags.iter().any(|t| t == "warm"));
    assert_eq!((shots[0].camera.as_str(), shots[1].camera.as_str()), ("static", "pan right"));
    assert!(shots[0].motion < 0.05 && shots[1].motion > 0.1);
}

/// Mono samples at 16 kHz from any file the system ffmpeg can read.
fn sound(path: &Path) -> Vec<f32> {
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "f32le", "-ac", "1", "-ar", "16000", "-"])
        .output()
        .expect("ffmpeg is needed for this test");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

fn plain(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == '-')
        .map(|w| w.chars().filter(|c| c.is_alphanumeric() || *c == '\'').flat_map(char::to_lowercase).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Share of words that are wrong, missing or extra.
fn word_errors(want: &str, got: &str) -> f64 {
    let (a, b) = (plain(want), plain(got));
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (last + usize::from(x != y)).min(here + 1).min(row[j] + 1);
            last = here;
        }
    }
    row[b.len()] as f64 / a.len().max(1) as f64
}

const JFK: &str = "And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country.";

#[test]
fn transcribes_speech() {
    let (Some(models), Some(samples)) = (folder("VOUY_MODELS"), folder("VOUY_SAMPLES")) else { return };
    let mut texts = vec![("jfk".to_owned(), JFK.to_owned(), samples.join("jfk.wav"))];
    if let Ok(t) = std::fs::read_to_string(samples.join("trans.txt")) {
        for line in t.lines() {
            let mut p = line.splitn(2, ' ');
            if let (Some(f), Some(text)) = (p.next(), p.next()) {
                texts.push((f.into(), text.trim().into(), samples.join(f)));
            }
        }
    }
    for id in ["whisper-tiny.en", "whisper-base.en", "whisper-base"] {
        if !vv_ai::models::installed(&models, id) {
            continue;
        }
        for (name, want, file) in &texts {
            let s = sound(file);
            let (t, c) = (Instant::now(), busy());
            let r = speech::transcribe_with(&s, &models, id, None, &|_, _| true).unwrap();
            let (took, c) = (t.elapsed().as_secs_f64(), busy() - c);
            let got = r.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let e = word_errors(want, &got);
            println!(
                "{id} {name}: {:.1} % errors, {:.1} s of sound in {took:.2} s, {c:.2} s of processor time, {:.1} times real time, {}",
                e * 100.0,
                s.len() as f64 / 16000.0,
                s.len() as f64 / 16000.0 / took,
                r.language
            );
            println!("  {got}");
            println!("  {}", r.words.iter().map(|w| format!("{} {:.2}-{:.2}", w.text, w.start, w.end)).collect::<Vec<_>>().join(" | "));
            assert!(e < 0.25, "{name}: {got}");
            assert!(r.words.windows(2).all(|w| w[0].end <= w[1].start + 1e-9 && w[0].start < w[0].end));
            // The same words lined up from their text alone.
            let script = speech::align(&s, &got);
            assert_eq!(script.words.len(), r.words.len());
            let mut off: Vec<f64> = script.words.iter().zip(&r.words).map(|(a, b)| (a.start - b.start).abs()).collect();
            off.sort_by(f64::total_cmp);
            println!("  script: word starts differ by {:.2} s in the middle case, {:.2} s at most", off[off.len() / 2], off[off.len() - 1]);
        }
    }
}

/// A picture file as a frame.
fn picture(path: &Path, seconds: f64, width: usize) -> vv_frame::Frame {
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error"])
        .args(if seconds > 0.0 { vec!["-ss".to_owned(), seconds.to_string()] } else { vec![] })
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("scale={width}:-2"), "-f", "image2pipe", "-c:v", "png", "-pix_fmt", "rgba", "-"])
        .output()
        .expect("ffmpeg is needed for this test");
    let mut r = png::Decoder::new(std::io::Cursor::new(out.stdout)).read_info().unwrap();
    let mut data = vec![0; r.output_buffer_size().unwrap()];
    let i = r.next_frame(&mut data).unwrap();
    vv_frame::Frame::from_rgba8(i.width as usize, i.height as usize, &data)
}

/// Writes a picture into `VOUY_OUT` for a look by eye.
fn show(name: &str, frame: &vv_frame::Frame) {
    let Some(dir) = folder("VOUY_OUT") else { return };
    let mut e = png::Encoder::new(std::fs::File::create(dir.join(name)).unwrap(), frame.width() as u32, frame.height() as u32);
    e.set_color(png::ColorType::Rgba);
    e.write_header().unwrap().write_image_data(&frame.to_rgba8()).unwrap();
}

fn outline(f: &mut vv_frame::Frame, b: [f32; 4], color: [f32; 4]) {
    let (w, h) = f.size();
    let (x0, y0) = ((b[0] * w as f32) as usize, (b[1] * h as f32) as usize);
    let (x1, y1) = ((((b[0] + b[2]) * w as f32) as usize).min(w - 1), (((b[1] + b[3]) * h as f32) as usize).min(h - 1));
    for (i, p) in f.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        if (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (x < x0 + 3 || x + 3 > x1 || y < y0 + 3 || y + 3 > y1) {
            *p = color;
        }
    }
}

#[test]
fn finds_faces() {
    let Some(footage) = folder("VOUY_FOOTAGE") else { return };
    let clips = footage.join("clips");
    for (name, at, count) in [
        ("intel-head-pose-face-detection-female-and-male", 3.0, 2),
        ("intel-head-pose-face-detection-female", 3.0, 1),
        ("intel-head-pose-face-detection-male", 9.0, 1),
        ("intel-classroom", 3.0, 4),
        ("intel-store-aisle-detection", 3.0, 0),
        ("intel-fruit-and-vegetable-detection", 9.0, 0),
    ] {
        let mut f = picture(&clips.join(format!("{name}.mp4")), at, 960);
        let t = Instant::now();
        let found = vv_ai::faces::find(&f);
        println!("{name}: {} faces in {:.0} ms", found.len(), t.elapsed().as_secs_f64() * 1000.0);
        for (b, _) in &found {
            outline(&mut f, *b, [0.0, 1.0, 0.2, 1.0]);
        }
        show(&format!("faces-{name}.png"), &f);
        assert_eq!(found.len(), count, "{name}");
    }
}

#[test]
fn cuts_out_subjects() {
    let Some(footage) = folder("VOUY_FOOTAGE") else { return };
    let paper = |w, h| vv_frame::Frame::from_fn(w, h, |x, y| if (x / 24 + y / 24) % 2 == 0 { [0.1, 0.5, 0.2, 1.0] } else { [0.15, 0.6, 0.25, 1.0] });
    for (name, at) in [
        ("clips/intel-head-pose-face-detection-female-and-male.mp4", 3.0),
        ("clips/intel-head-pose-face-detection-male.mp4", 9.0),
        ("review/sam2_01_dog.mp4", 9.0),
        ("review/sam2_05_default_juggle.mp4", 3.0),
        ("clips/intel-one-by-one-person-detection.mp4", 9.0),
        ("stills/budgie_perched-osprey.jpg", 0.0),
        ("stills/budgie_pondering-heron.jpg", 0.0),
    ] {
        let f = picture(&footage.join(name), at, 1280);
        let (t, c) = (Instant::now(), busy());
        let cut = vv_ai::matte::subject(&f, f.size()).unwrap();
        println!("{name}: {:.0} ms, {:.0} ms of processor time at {:?}", t.elapsed().as_secs_f64() * 1000.0, (busy() - c) * 1000.0, f.size());
        let mut out = paper(f.width(), f.height());
        out.over(&cut);
        show(&format!("matte-{}.png", Path::new(name).file_stem().unwrap().to_string_lossy()), &out);
    }
    // Neighbouring frames should give nearly the same mask.
    for (name, from) in [("review/sam2_01_dog.mp4", 3.0), ("review/sam2_05_default_juggle.mp4", 3.0), ("clips/intel-head-pose-face-detection-male.mp4", 9.0)] {
        let mut r = vv_media::VideoReader::open(&footage.join(name), Default::default()).unwrap();
        let fps = r.info().rate.fps();
        let masks: Vec<vv_frame::Frame> = (0..12)
            .map(|i| {
                let f = r.frame(from + i as f64 / fps, Some((640, 640)), vv_core::ColorMode::Rec709).unwrap();
                vv_ai::matte::subject(&f, f.size()).unwrap()
            })
            .collect();
        let part = |f: &vv_frame::Frame| f.pixels().iter().filter(|p| p[3] > 0.5).count() as f64 / f.pixels().len() as f64;
        let flips = |a: &vv_frame::Frame, b: &vv_frame::Frame| {
            a.pixels().iter().zip(b.pixels()).filter(|(a, b)| (a[3] - b[3]).abs() > 0.4).count() as f64 / a.pixels().len() as f64
        };
        // A pixel that goes away and comes back within two frames flickers. Movement does not do that.
        let back = |a: &vv_frame::Frame, b: &vv_frame::Frame, c: &vv_frame::Frame| {
            a.pixels()
                .iter()
                .zip(b.pixels())
                .zip(c.pixels())
                .filter(|((a, b), c)| (a[3] - b[3]).abs() > 0.4 && (c[3] - b[3]).abs() > 0.4 && (a[3] - c[3]).abs() < 0.2)
                .count() as f64
                / a.pixels().len() as f64
        };
        let change = masks.windows(2).map(|m| flips(&m[0], &m[1])).sum::<f64>() / 11.0;
        let flicker = masks.windows(3).map(|m| back(&m[0], &m[1], &m[2])).sum::<f64>() / 10.0;
        println!(
            "{name}: subject {:.1} to {:.1} % of the picture, {:.2} % changes per frame, {:.3} % flickers",
            masks.iter().map(part).fold(1.0, f64::min) * 100.0,
            masks.iter().map(part).fold(0.0, f64::max) * 100.0,
            change * 100.0,
            flicker * 100.0
        );
    }
}

/// Processor seconds used by this process so far.
fn busy() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let v: Vec<f64> = stat.rsplit(") ").next().unwrap_or("").split(' ').filter_map(|x| x.parse().ok()).collect();
    if v.len() > 11 { (v[10] + v[11]) / 100.0 } else { 0.0 }
}

#[test]
fn describes_shots() {
    let Some(footage) = folder("VOUY_FOOTAGE") else { return };
    let only = std::env::var("VOUY_CLIP").unwrap_or_default();
    let mut files: Vec<PathBuf> = ["clips", "review"].iter().flat_map(|d| std::fs::read_dir(footage.join(d)).unwrap().map(|e| e.unwrap().path())).collect();
    files.retain(|p| p.extension().is_some_and(|e| e == "mp4") && p.to_string_lossy().contains(&only));
    files.sort();
    for p in files {
        let (t, c) = (Instant::now(), busy());
        let shots = vv_ai::shots::analyse(&p, &|_, _| true).unwrap();
        let (t, c) = (t.elapsed().as_secs_f64(), busy() - c);
        let end = shots.last().map_or(0.0, |s| s.end);
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        println!("## {name}: {} shots in {end:.1} s, {t:.1} s taken ({:.0} times real time), {c:.1} s of processor time", shots.len(), end / t);
        for s in &shots {
            println!(
                "{:7.2} {:7.2} light {:.2} motion {:.2} sharp {:.2} colour {:.2} focus {:.2},{:.2} faces {} {:10} score {:.2} {}",
                s.start,
                s.end,
                s.brightness,
                s.motion,
                s.sharpness,
                s.colorfulness,
                s.focus[0],
                s.focus[1],
                s.faces.len(),
                s.camera,
                s.score,
                s.tags.join(", ")
            );
        }
        assert!(shots.windows(2).all(|w| (w[0].end - w[1].start).abs() < 1e-6 && w[0].end > w[0].start));
        assert!(shots.iter().all(|s| s.descriptor.len() == 60 && (0.0..=1.0).contains(&s.score)));
        if let Some(dir) = folder("VOUY_OUT") {
            std::fs::write(dir.join(format!("shots-{name}.json")), serde_json::to_string(&shots).unwrap()).unwrap();
        }
    }
}

/// Where the time goes: reading alone against the whole analysis.
#[test]
fn reads_pictures() {
    let (Some(footage), Ok(only)) = (folder("VOUY_FOOTAGE"), std::env::var("VOUY_CLIP")) else { return };
    let p = footage.join(format!("clips/{only}.mp4"));
    for size in [None, Some((320, 320))] {
        let c = busy();
        let mut r = vv_media::VideoReader::open(&p, Default::default()).unwrap();
        let (fps, n) = (r.info().rate.fps(), (r.info().duration * r.info().rate.fps()) as usize);
        for i in 0..n.min(720) {
            let _ = r.frame((i as f64 + 0.25) / fps, size, vv_core::ColorMode::Rec709).unwrap();
        }
        println!("{only} read at {size:?}: {:.2} s of processor time for {} pictures", busy() - c, n.min(720));
    }
}

const LINES: [&str; 6] = [
    "Hello there, and welcome to the first test of the voice.",
    "We walked for three hours before the storm rolled in from the west.",
    "Every photograph tells a story, but some stories need more than one frame.",
    "Nobody wanted to leave the little island, although the last boat was waiting.",
    "The engineers measured the temperature of the water at forty different places.",
    "Move the keyframe to the left, then press the space bar to play the timeline.",
];

fn save(name: &str, sound: &[f32], rate: u32) {
    let Some(dir) = folder("VOUY_OUT") else { return };
    let mut d = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    d.extend(rate.to_le_bytes());
    d.extend((rate * 2).to_le_bytes());
    d.extend([2, 0, 16, 0]);
    d.extend(b"data");
    d.extend((sound.len() as u32 * 2).to_le_bytes());
    d.extend(sound.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    let size = d.len() as u32 - 8;
    d[4..8].copy_from_slice(&size.to_le_bytes());
    std::fs::write(dir.join(name), d).unwrap();
}

/// Reads lines out and lets the speech model write them down again.
#[test]
fn reads_out_text() {
    let (Some(models), Some(_)) = (folder("VOUY_MODELS"), folder("VOUY_SAMPLES")) else { return };
    let text = std::env::var("VOUY_TEXT").ok().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_else(|| LINES.join(" "));
    let only = std::env::var("VOUY_VOICE").unwrap_or_default();
    for (id, name) in vv_ai::voice::voices(&models).iter().filter(|v| v.0.contains(&only)) {
        let (t, c) = (Instant::now(), busy());
        let (sound, rate) = vv_ai::voice::speak(&text, id, 1.0, &models, &|_, _| true).unwrap();
        let (t, c) = (t.elapsed().as_secs_f64(), busy() - c);
        let long = sound.len() as f64 / rate as f64;
        let file = format!("voice-{}.wav", id.replace('/', "-"));
        save(&file, &sound, rate);
        let heard = sound16(&sound, rate);
        let r = speech::transcribe_with(&heard, &models, "whisper-base.en", None, &|_, _| true).unwrap();
        let got = r.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
        println!("{id} ({name}): {:.1} % errors, {long:.1} s of speech in {t:.1} s ({c:.1} s of processor time)\n  {got}", word_errors(&text, &got) * 100.0);
    }
}

/// Plain resampling to 16 kHz, good enough for listening tests.
fn sound16(s: &[f32], rate: u32) -> Vec<f32> {
    let k = rate as f64 / 16000.0;
    (0..(s.len() as f64 / k) as usize)
        .map(|i| {
            let (a, b) = ((i as f64 * k) as usize, (((i + 1) as f64 * k).ceil() as usize).min(s.len()));
            s[a..b].iter().sum::<f32>() / (b - a).max(1) as f32
        })
        .collect()
}

#[test]
fn describes_photos() {
    let Some(footage) = folder("VOUY_FOOTAGE") else { return };
    let mut files: Vec<PathBuf> = std::fs::read_dir(footage.join("stills")).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    for p in files {
        let s = vv_ai::shots::still(&std::sync::Arc::new(picture(&p, 0.0, 640)));
        println!(
            "{:38} light {:.2} sharp {:.2} colour {:.2} focus {:.2},{:.2} score {:.2} {}",
            p.file_stem().unwrap().to_string_lossy(),
            s.brightness,
            s.sharpness,
            s.colorfulness,
            s.focus[0],
            s.focus[1],
            s.score,
            s.tags.join(", ")
        );
    }
}

/// Plans a vertical copy of a clip and saves what it would show, next to the whole picture.
#[test]
fn reframes_films() {
    use vv_core::*;
    let Some(footage) = folder("VOUY_FOOTAGE") else { return };
    let only = std::env::var("VOUY_CLIP").unwrap_or_default();
    for (file, from, seconds) in [
        ("clips/intel-head-pose-face-detection-female-and-male.mp4", 0.0, 40.0),
        ("clips/intel-one-by-one-person-detection.mp4", 5.0, 30.0),
        ("clips/tears-of-steel-battle-800x332.mp4", 0.0, 30.0),
        ("clips/sintel-short-720x306.mp4", 20.0, 40.0),
        ("clips/big-buck-bunny-1080p24-30s.mp4", 0.0, 30.0),
        ("review/sam2_05_default_juggle.mp4", 0.0, 10.0),
        ("review/sam2_01_dog.mp4", 0.0, 10.0),
    ] {
        let path = footage.join(file);
        if !path.exists() || !file.contains(&only) {
            continue;
        }
        let info = vv_media::VideoReader::open(&path, Default::default()).unwrap().info().clone();
        let mut p = Project::new("Test");
        let seq = p.active_sequence;
        let shots = vv_ai::shots::analyse(&path, &|_, _| true).unwrap();
        let analysis = Some(std::sync::Arc::new(Analysis { shots, ..Default::default() }));
        let item = MediaItem {
            id: 0,
            name: "film".into(),
            path: path.to_string_lossy().into(),
            kind: MediaKind::Video,
            info: info.clone(),
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        };
        let media = ops::apply(&mut p, &Command::AddMedia { item: Box::new(item) }).unwrap().first();
        let track = p.sequence(seq).unwrap().tracks_of(TrackKind::Video).next().unwrap().id;
        let rate = p.sequence(seq).unwrap().settings.rate;
        let mut c = edit::NewClip::new(Content::Media { media }, 0);
        (c.src_in, c.duration) = (from, Some(rate.frames(f64::min(seconds, info.duration - from))));
        ops::apply(&mut p, &Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap();
        let (t, cpu) = (std::time::Instant::now(), busy());
        let plan = vv_ai::reframe::plan(&p, seq, 1080, 1920).unwrap();
        println!("{file}: {:.1} s, {:.1} s processor time. {}", t.elapsed().as_secs_f64(), busy() - cpu, plan.summary);
        plan.warnings.iter().for_each(|w| println!("   {w}"));
        plan.steps.iter().skip(1).for_each(|s| println!("   {} ({:.2}): {}", s.title, s.confidence, s.reason));
        let after = vv_ai::check(&p, &plan).unwrap();
        let s = after.sequence(after.active_sequence).unwrap();
        let clip = s.clips().map(|c| c.1.clone()).last().unwrap();
        println!("   {} position keys", clip.transform["position"].keys.len());
        // Rows of pictures, with the part that is shown marked.
        let mut reader = vv_media::VideoReader::open(&path, Default::default()).unwrap();
        let (cols, count) = (8, 40);
        let (tw, th) = (240, (240.0 * info.height as f64 / info.width as f64) as usize);
        let mut sheet = vv_frame::Frame::new(cols * (tw + 4), count / cols * (th + 4));
        for i in 0..count {
            let f = i as i64 * clip.duration / count as i64;
            let seconds = clip.src_in + rate.seconds(f);
            let mut pic = (*reader.frame(seconds, Some((tw, th)), ColorMode::Rec709).unwrap()).clone();
            let get = |k: &str| registry::TRANSFORM.value(&clip.transform, k, f as f64, rate.fps()).point();
            let k = get("scale")[0] / 100.0 * (1080.0 / info.width as f64).max(1920.0 / info.height as f64);
            let (w, h) = (info.width as f64 * k, info.height as f64 * k);
            let (x, y) = (0.5 - (get("position")[0] + 540.0) / w, 0.5 - (get("position")[1] + 960.0) / h);
            let [x, y, w, h] = [x, y.max(0.0), 1080.0 / w, (1920.0 / h).min(1.0)].map(|v| v as f32);
            outline(&mut pic, [x, y, w, h], [1.0, 0.9, 0.0, 1.0]);
            let (ox, oy) = (i % cols * (tw + 4), i / cols * (th + 4));
            for r in 0..pic.height().min(th) {
                let n = pic.width().min(tw);
                let at = (oy + r) * cols * (tw + 4) + ox;
                sheet.pixels_mut()[at..at + n].copy_from_slice(&pic.row(r)[..n]);
            }
        }
        show(&format!("reframe-{}.png", path.file_stem().unwrap().to_string_lossy()), &sheet);
    }
}

/// Prints phonetic letters for the lines of a file, to compare with other tools.
#[test]
fn spells_sentences() {
    let Some(file) = std::env::var_os("VOUY_LINES") else { return };
    for line in std::fs::read_to_string(file).unwrap().lines().filter(|l| !l.trim().is_empty()) {
        println!("US\t{line}\t{}", vv_ai::voice::phonetic(line, false));
        println!("GB\t{line}\t{}", vv_ai::voice::phonetic(line, true));
    }
}
