//! Local models: what they are, where they live and how to get them.

pub(crate) mod net;
mod tight;

use crate::{AiError, Progress, Result};
use parking_lot::Mutex;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub megabytes: f64,
    /// Built into the app, or fetched once when the user agrees.
    pub bundled: bool,
    pub url: &'static str,
    pub license: &'static str,
    pub source: &'static str,
    /// Of the downloaded archive.
    pub sha256: &'static str,
    /// speech_to_text, voice, vision or sound.
    pub kind: &'static str,
}

const RELEASES: &str = "https://github.com/k2-fsa/sherpa-onnx";

/// File at the end of an archive path, and its name in the model folder.
type Files = &'static [(&'static str, &'static str)];

struct Package {
    model: Model,
    files: Files,
}

const fn bundled(
    id: &'static str,
    name: &'static str,
    about: &'static str,
    megabytes: f64,
    license: &'static str,
    source: &'static str,
    kind: &'static str,
) -> Package {
    Package { model: Model { id, name, about, megabytes, bundled: true, url: "", license, source, sha256: "", kind }, files: &[] }
}

static PACKAGES: &[Package] = &[
    Package {
        model: Model {
            id: "whisper-tiny.en",
            name: "Whisper Tiny (English)",
            about: "Turns English speech into text. Fast, and good enough for clear speech.",
            megabytes: 118.1,
            bundled: false,
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-tiny.en.tar.bz2",
            license: "MIT",
            source: "https://github.com/openai/whisper",
            sha256: "2bd6cf965c8bb3e068ef9fa2191387ee63a9dfa2a4e37582a8109641c20005dd",
            kind: "speech_to_text",
        },
        files: &[("tiny.en-encoder.int8.onnx", "encoder.onnx"), ("tiny.en-decoder.int8.onnx", "decoder.onnx"), ("tiny.en-tokens.txt", "tokens.txt")],
    },
    Package {
        model: Model {
            id: "whisper-base.en",
            name: "Whisper Base (English)",
            about: "Turns English speech into text. Fewer mistakes than Tiny and about half as fast.",
            megabytes: 208.6,
            bundled: false,
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-base.en.tar.bz2",
            license: "MIT",
            source: "https://github.com/openai/whisper",
            sha256: "475bc7052ce299c007f6d5d5407ba8601f819a2867f6eecee510ed17df581542",
            kind: "speech_to_text",
        },
        files: &[("base.en-encoder.int8.onnx", "encoder.onnx"), ("base.en-decoder.int8.onnx", "decoder.onnx"), ("base.en-tokens.txt", "tokens.txt")],
    },
    Package {
        model: Model {
            id: "whisper-base",
            name: "Whisper Base (99 languages)",
            about: "Turns speech in many languages into text. It can find the language by itself.",
            megabytes: 207.6,
            bundled: false,
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-base.tar.bz2",
            license: "MIT",
            source: "https://github.com/openai/whisper",
            sha256: "911b2083efd7c0dca2ac3b358b75222660dc09fb716d64fbfc417ba6c99ff3de",
            kind: "speech_to_text",
        },
        files: &[("base-encoder.int8.onnx", "encoder.onnx"), ("base-decoder.int8.onnx", "decoder.onnx"), ("base-tokens.txt", "tokens.txt")],
    },
    Package {
        model: Model {
            id: "whisper-turbo",
            name: "Whisper Turbo (99 languages)",
            about: "Turns speech in many languages into text with the fewest mistakes. It is slow and needs about 2 GB of memory.",
            megabytes: 563.8,
            bundled: false,
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-turbo.tar.bz2",
            license: "MIT",
            source: "https://github.com/openai/whisper",
            sha256: "b11acbbcd660b44a8e0df33724feb5aaa709cf65668f2823d59f656312544f22",
            kind: "speech_to_text",
        },
        files: &[("turbo-encoder.int8.onnx", "encoder.onnx"), ("turbo-decoder.int8.onnx", "decoder.onnx"), ("turbo-tokens.txt", "tokens.txt")],
    },
    Package {
        model: Model {
            id: "kokoro",
            name: "Kokoro voices",
            about: "Ten American and British English voices. The best sounding choice, and the slowest.",
            megabytes: 103.2,
            bundled: false,
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-int8-en-v0_19.tar.bz2",
            license: "Apache-2.0",
            source: "https://github.com/hexgrad/kokoro",
            sha256: "c9f0dd393615805b0bab050c340834d5e684e732aec91c0e860cd30e982c08bd",
            kind: "voice",
        },
        files: &[("model.int8.onnx", "model.onnx"), ("voices.bin", "voices.bin"), ("tokens.txt", "tokens.txt"), ("LICENSE", "LICENSE")],
    },
    Package {
        model: Model {
            id: "kitten-nano",
            name: "Kitten voices",
            about: "Eight English voices in a small file. Quicker than Kokoro and less clear.",
            megabytes: 26.9,
            bundled: false,
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kitten-nano-en-v0_1-fp16.tar.bz2",
            license: "Apache-2.0",
            source: "https://github.com/KittenML/KittenTTS",
            sha256: "f35dac93754fe2ac97c66e1f468311d0d2130f7f0f5a89bfa1197e09a0cbdec5",
            kind: "voice",
        },
        files: &[("model.fp16.onnx", "model.onnx"), ("voices.bin", "voices.bin"), ("tokens.txt", "tokens.txt"), ("LICENSE", "LICENSE")],
    },
    Package {
        model: Model {
            id: "piper-ljspeech",
            name: "Piper LJSpeech voice",
            about: "One American English reading voice. The fastest choice.",
            megabytes: 21.1,
            bundled: false,
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-ljspeech-medium-int8.tar.bz2",
            license: "MIT, trained on public domain recordings",
            source: "https://github.com/rhasspy/piper",
            sha256: "24dc3bd77dd48c291e52c297878d3437c9492f245d823d7f6a06c4bbb67f4b6b",
            kind: "voice",
        },
        files: &[("en_US-ljspeech-medium.onnx", "model.onnx"), ("tokens.txt", "tokens.txt"), ("MODEL_CARD", "MODEL_CARD")],
    },
    bundled("silero-vad", "Silero VAD", "Finds the parts of a sound that are speech.", 0.6, "MIT", "https://github.com/snakers4/silero-vad", "sound"),
    bundled("whisper-language", "Whisper Tiny, languages only", "Finds which language is spoken.", 10.5, "MIT", "https://github.com/openai/whisper", "sound"),
    bundled("gtcrn", "GTCRN", "Removes noise from speech.", 0.4, "MIT", "https://github.com/Xiaobin-Rong/gtcrn", "sound"),
    bundled("yunet", "YuNet", "Finds faces.", 0.1, "MIT", "https://github.com/ShiqiYu/libfacedetection", "vision"),
    bundled("u2netp", "U2-Net small", "Cuts the main subject out of a picture.", 2.3, "Apache-2.0", "https://github.com/xuebinqin/U-2-Net", "vision"),
];

static CATALOG: LazyLock<Vec<Model>> = LazyLock::new(|| PACKAGES.iter().map(|p| p.model).collect());

/// Models of one kind come best choice first, except that speech to text starts with the smallest.
pub fn catalog() -> &'static [Model] {
    &CATALOG
}

/// Where the ready-made files come from.
pub fn exporter() -> &'static str {
    RELEASES
}

fn package(id: &str) -> Result<&'static Package> {
    PACKAGES.iter().find(|p| p.model.id == id).ok_or_else(|| AiError::Invalid(format!("There is no model called '{id}'.")))
}

/// The folder of a model, or an error the app can turn into a download offer.
pub fn need(dir: &Path, id: &str) -> Result<PathBuf> {
    let p = package(id)?;
    if installed(dir, id) { Ok(dir.join(id)) } else { Err(AiError::ModelMissing { id: id.into(), name: p.model.name.into(), megabytes: p.model.megabytes }) }
}

pub fn installed(dir: &Path, id: &str) -> bool {
    match package(id) {
        Ok(p) if p.model.bundled => true,
        Ok(p) => p.files.iter().all(|(_, name)| fs::metadata(dir.join(id).join(name)).is_ok_and(|m| m.is_file() && m.len() > 0)),
        Err(_) => false,
    }
}

static BUSY: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);

struct Claim(PathBuf);

impl Claim {
    fn new(path: PathBuf) -> Option<Claim> {
        let mut b = BUSY.lock();
        if b.contains(&path) {
            return None;
        }
        b.push(path.clone());
        Some(Claim(path))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        BUSY.lock().retain(|p| *p != self.0);
    }
}

/// Downloads and unpacks a model, checking its SHA-256. A stopped download goes on where it was.
pub fn install(dir: &Path, id: &str, progress: Progress) -> Result<()> {
    let p = package(id)?;
    if installed(dir, id) {
        return Ok(());
    }
    let target = dir.join(id);
    let Some(_claim) = Claim::new(target.clone()) else {
        return Err(AiError::Invalid(format!("{} is already being downloaded.", p.model.name)));
    };
    fs::create_dir_all(dir).map_err(|e| disk(e, dir))?;
    let part = dir.join(format!("{id}.part"));
    fetch(p.model.url, p.model.sha256, &part, &|done, note| progress(done * 0.85, note))?;
    unpack(&part, p.files, &target, &|done, note| progress(0.85 + done * 0.15, note))?;
    let _ = fs::remove_file(&part);
    progress(1.0, "Ready");
    Ok(())
}

/// Deletes a downloaded model and anything left of an unfinished download.
pub fn remove(dir: &Path, id: &str) -> std::io::Result<()> {
    let Ok(p) = package(id) else { return Ok(()) };
    if p.model.bundled {
        return Ok(());
    }
    for path in [dir.join(id), dir.join(format!("{id}.new"))] {
        if path.exists() {
            fs::remove_dir_all(path)?;
        }
    }
    let part = dir.join(format!("{id}.part"));
    if part.exists() { fs::remove_file(part) } else { Ok(()) }
}

fn disk(e: io::Error, path: &Path) -> AiError {
    AiError::Failed(match e.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => "The disk is full. Free some space and try again.".into(),
        io::ErrorKind::PermissionDenied => format!("The app may not write to '{}'. Check the folder permissions.", path.display()),
        _ => format!("Could not write '{}': {e}", path.display()),
    })
}

enum Chunk {
    /// Whether the server goes on from where we were, and how many bytes will come.
    Start(bool, Option<u64>),
    Data(Vec<u8>),
    End,
    Failed(String, bool),
}

/// How long a download may stay silent.
const PATIENCE: Duration = Duration::from_secs(45);
const TRIES: usize = 4;

fn request(url: &str, from: u64) -> Receiver<Chunk> {
    let (tx, rx) = sync_channel(8);
    let url = url.to_owned();
    std::thread::spawn(move || {
        let local = url.starts_with("http://127.0.0.1");
        // Marked deprecated for having no post-quantum keys. The other choice needs a C library that is much larger.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).unversioned_rustls_crypto_provider(provider).build();
        let mut config =
            ureq::Agent::config_builder().tls_config(tls).http_status_as_error(false).user_agent("vouy-video").timeout_connect(Some(Duration::from_secs(20)));
        if local {
            config = config.proxy(None);
        }
        let agent = ureq::Agent::new_with_config(config.build());
        let mut r = agent.get(&url);
        if from > 0 {
            r = r.header("Range", format!("bytes={from}-"));
        }
        let mut answer = match r.call() {
            Ok(a) => a,
            Err(e) => {
                let _ = tx.send(Chunk::Failed(reason(&e), true));
                return;
            }
        };
        let status = answer.status().as_u16();
        if status == 416 {
            let _ = tx.send(Chunk::Start(false, None));
            return;
        }
        if !(200..300).contains(&status) {
            let again = status >= 500 || status == 429;
            let _ = tx.send(Chunk::Failed(format!("the server answered with error {status}"), again));
            return;
        }
        let length = answer.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
        if tx.send(Chunk::Start(status == 206, length)).is_err() {
            return;
        }
        let mut body = answer.body_mut().as_reader();
        loop {
            let mut buf = vec![0u8; 1 << 17];
            match body.read(&mut buf) {
                Ok(0) => {
                    let _ = tx.send(Chunk::End);
                    return;
                }
                Ok(n) => {
                    buf.truncate(n);
                    if tx.send(Chunk::Data(buf)).is_err() {
                        return;
                    }
                }
                Err(_) => {
                    let _ = tx.send(Chunk::Failed("the connection was closed".into(), true));
                    return;
                }
            }
        }
    });
    rx
}

fn reason(e: &ureq::Error) -> String {
    match e {
        ureq::Error::HostNotFound => "the server was not found. Check your internet connection".into(),
        ureq::Error::ConnectionFailed => "the server did not accept the connection".into(),
        ureq::Error::Timeout(_) => "it took too long to connect. Check your internet connection".into(),
        ureq::Error::Rustls(_) | ureq::Error::Tls(_) => "the secure connection failed. Check the clock and network settings of this computer".into(),
        ureq::Error::ConnectProxyFailed(_) => "the proxy refused the connection".into(),
        e => e.to_string(),
    }
}

/// Downloads into `part` and checks it. An unfinished file is kept, so the next call goes on from there.
fn fetch(url: &str, sha256: &str, part: &Path, progress: Progress) -> Result<()> {
    let failed = |why: &str| AiError::Failed(format!("The download did not finish: {}.", why.trim_end_matches('.')));
    let note = |have: u64, total: u64| {
        if total > 0 {
            format!("Downloading {:.0} of {:.0} MB", have as f64 / 1e6, total as f64 / 1e6)
        } else {
            format!("Downloading {:.0} MB", have as f64 / 1e6)
        }
    };
    let mut tries = 0;
    'again: loop {
        let mut file = File::options().create(true).append(true).read(true).open(part).map_err(|e| disk(e, part))?;
        let mut have = file.metadata().map_err(|e| disk(e, part))?.len();
        // A file that is already complete has nothing left to ask for.
        if have > 0 && tries == 0 && digest(part, &|_| progress(0.98, "Checking"))? == sha256 {
            return Ok(());
        }
        let rx = request(url, have);
        let mut total = 0;
        let mut heard = Instant::now();
        let retry = |why: String, tries: &mut usize| -> Result<()> {
            *tries += 1;
            if *tries >= TRIES {
                return Err(failed(&why));
            }
            for _ in 0..(5 << *tries) {
                if !progress(0.0, "The connection was lost. Trying again") {
                    return Err(AiError::Cancelled);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(())
        };
        loop {
            match rx.recv_timeout(Duration::from_millis(150)) {
                Ok(Chunk::Start(resumed, length)) => {
                    heard = Instant::now();
                    if !resumed && have > 0 {
                        file.set_len(0).and_then(|_| file.seek(SeekFrom::Start(0)).map(|_| ())).map_err(|e| disk(e, part))?;
                        have = 0;
                        if length.is_none() {
                            tries += 1;
                            if tries >= TRIES {
                                return Err(failed("the server sent nothing"));
                            }
                            continue 'again;
                        }
                    }
                    total = length.map_or(0, |l| l + have);
                }
                Ok(Chunk::Data(d)) => {
                    heard = Instant::now();
                    file.write_all(&d).map_err(|e| disk(e, part))?;
                    have += d.len() as u64;
                }
                Ok(Chunk::End) => {
                    if total > 0 && have < total {
                        retry("the connection was closed".into(), &mut tries)?;
                        continue 'again;
                    }
                    break;
                }
                Ok(Chunk::Failed(why, true)) => {
                    retry(why, &mut tries)?;
                    continue 'again;
                }
                Ok(Chunk::Failed(why, false)) => return Err(failed(&why)),
                Err(RecvTimeoutError::Timeout) if heard.elapsed() < PATIENCE => {}
                Err(_) => {
                    retry("the server stopped answering".into(), &mut tries)?;
                    continue 'again;
                }
            }
            if !progress(if total > 0 { have as f64 / total as f64 * 0.97 } else { 0.0 }, &note(have, total)) {
                return Err(AiError::Cancelled);
            }
        }
        file.sync_all().map_err(|e| disk(e, part))?;
        drop(file);
        if digest(part, &|_| progress(0.98, "Checking"))? == sha256 {
            return Ok(());
        }
        let _ = fs::remove_file(part);
        tries += 1;
        if tries >= 2 {
            return Err(AiError::Failed("The downloaded file is not the one we expected, so it was deleted. Try again later.".into()));
        }
    }
}

fn digest(path: &Path, go: &dyn Fn(u64) -> bool) -> Result<String> {
    let mut f = File::open(path).map_err(|e| disk(e, path))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0;
    loop {
        let n = f.read(&mut buf).map_err(|e| disk(e, path))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        done += n as u64;
        if !go(done) {
            return Err(AiError::Cancelled);
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

struct Watched<'a> {
    file: File,
    done: u64,
    total: u64,
    progress: Progress<'a>,
}

const STOPPED: &str = "stopped by the user";

impl Read for Watched<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !(self.progress)(self.done as f64 / self.total.max(1) as f64, "Unpacking") {
            return Err(io::Error::other(STOPPED));
        }
        let n = self.file.read(buf)?;
        self.done += n as u64;
        Ok(n)
    }
}

/// Takes the named files out of a tar.bz2 into a new folder. The folder appears only when all of them are there.
fn unpack(archive: &Path, files: Files, target: &Path, progress: Progress) -> Result<()> {
    let bad = |e: io::Error| {
        if e.to_string().contains(STOPPED) { AiError::Cancelled } else { AiError::Failed(format!("The downloaded file could not be unpacked: {e}")) }
    };
    let fresh = target.with_file_name(format!("{}.new", target.file_name().unwrap_or_default().to_string_lossy()));
    let _ = fs::remove_dir_all(&fresh);
    fs::create_dir_all(&fresh).map_err(|e| disk(e, &fresh))?;
    let file = File::open(archive).map_err(|e| disk(e, archive))?;
    let total = file.metadata().map_or(0, |m| m.len());
    let reader = io::BufReader::with_capacity(1 << 18, Watched { file, done: 0, total, progress });
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(reader));
    let mut left: Vec<_> = files.to_vec();
    let mut result = Ok(());
    for entry in tar.entries().map_err(bad)? {
        let mut entry = match entry {
            Ok(e) => e,
            Err(e) => {
                result = Err(bad(e));
                break;
            }
        };
        let name = entry.path().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        let Some(i) = left.iter().position(|(from, _)| *from == name).filter(|_| entry.header().entry_type().is_file()) else { continue };
        let to = fresh.join(left[i].1);
        let copied = File::create(&to).map_err(|e| disk(e, &to)).and_then(|mut out| {
            io::copy(&mut entry, &mut out).map_err(bad)?;
            out.sync_all().map_err(|e| disk(e, &to))
        });
        if copied.is_err() {
            result = copied;
            break;
        }
        left.swap_remove(i);
        if left.is_empty() {
            break;
        }
    }
    if result.is_ok() && !left.is_empty() {
        result = Err(AiError::Failed("The downloaded file does not hold the model. Try again later.".into()));
    }
    if result.is_ok() {
        let _ = fs::remove_dir_all(target);
        result = fs::rename(&fresh, target).map_err(|e| disk(e, target));
    }
    if result.is_err() {
        let _ = fs::remove_dir_all(&fresh);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vv-ai-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn archive() -> Vec<u8> {
        let mut tar = tar::Builder::new(bzip2::write::BzEncoder::new(vec![], bzip2::Compression::fast()));
        for (name, data) in [
            ("pack/readme", b"skip me".to_vec()),
            ("pack/sub/m.onnx", (0..300_000u32).map(|i| (i * 7919 >> 3) as u8).collect()),
            ("pack/tokens.txt", b"a 1".to_vec()),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            tar.append_data(&mut h, name, &data[..]).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    fn sum(d: &[u8]) -> String {
        Sha256::digest(d).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Serves `data` with ranges. The first answer stops half way.
    fn serve(data: Vec<u8>, calls: Arc<AtomicUsize>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/m.tar.bz2", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut from = 0;
                let mut lines = BufReader::new(s.try_clone().unwrap()).lines();
                while let Some(Ok(line)) = lines.next() {
                    if let Some(r) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = r.trim_end_matches('-').parse().unwrap();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                let first = calls.fetch_add(1, Ordering::SeqCst) == 0;
                let body = &data[from..];
                let _ = write!(
                    s,
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    if from > 0 { "206 Partial Content" } else { "200 OK" },
                    body.len()
                );
                let _ = s.write_all(if first { &body[..body.len() / 2] } else { body });
            }
        });
        url
    }

    #[test]
    fn resumes_checks_and_unpacks() {
        let dir = folder("install");
        let data = archive();
        let calls = Arc::new(AtomicUsize::new(0));
        let url = serve(data.clone(), calls.clone());
        let part = dir.join("m.part");
        fetch(&url, &sum(&data), &part, &|_, _| true).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(fs::read(&part).unwrap(), data);
        const FILES: Files = &[("m.onnx", "model.onnx"), ("tokens.txt", "tokens.txt")];
        unpack(&part, FILES, &dir.join("m"), &|_, _| true).unwrap();
        assert_eq!(fs::metadata(dir.join("m/model.onnx")).unwrap().len(), 300_000);
        assert!(!dir.join("m/readme").exists() && !dir.join("m.new").exists());
        assert!(matches!(unpack(&part, FILES, &dir.join("n"), &|_, _| false), Err(AiError::Cancelled)));
        assert!(matches!(unpack(&part, &[("none", "none")], &dir.join("n"), &|_, _| true), Err(AiError::Failed(_))));
        assert!(!dir.join("n").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_a_wrong_file_and_stops_on_request() {
        let dir = folder("wrong");
        let data = archive();
        let url = serve(data.clone(), Arc::new(AtomicUsize::new(1)));
        let part = dir.join("m.part");
        assert!(fetch(&url, &sum(b"other"), &part, &|_, _| true).unwrap_err().to_string().contains("not the one we expected"));
        assert!(!part.exists());
        assert!(matches!(fetch(&url, &sum(&data), &part, &|_, _| false), Err(AiError::Cancelled)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn catalogue_is_complete() {
        for p in PACKAGES {
            let m = &p.model;
            assert!(!m.license.is_empty() && m.source.starts_with("https://") && m.megabytes > 0.0, "{}", m.id);
            assert_eq!(m.bundled, m.url.is_empty());
            assert!(m.bundled || m.sha256.len() == 64 && m.url.starts_with(RELEASES) && !p.files.is_empty());
        }
        assert!(installed(Path::new("/nowhere"), "silero-vad") && !installed(Path::new("/nowhere"), "kokoro"));
        assert!(matches!(need(Path::new("/nowhere"), "kokoro"), Err(AiError::ModelMissing { .. })));
        assert!(matches!(need(Path::new("/nowhere"), "x"), Err(AiError::Invalid(_))));
    }
}
