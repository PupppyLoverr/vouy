//! Every adapter against a server on this computer that answers in the documented shapes. None of this proves that a real service agrees.

use super::desk::{Desk, Pace};
use super::*;
use crate::ConnectError;
use crate::testing::{Answer, Asked, Mock, folder};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

const MP4: &[u8] = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00 a tiny film";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n a tiny picture";
const MP3: &[u8] = b"ID3 a tiny sound";
const FISH_VOICES: &str = "GET /model?page_size=100&page_number=1&self=true";
const KEY: &str = "key-id-0123:sec-ret-4567890";

struct Bench {
    mock: Mock,
    store: Arc<Store>,
    dir: PathBuf,
}

/// Gives the nth request of one kind its own answer, for jobs that change while they are watched.
#[derive(Default)]
struct Turns(AtomicUsize);

impl Turns {
    fn next(&self) -> usize {
        self.0.fetch_add(1, SeqCst)
    }
}

impl Bench {
    fn new(name: &str, id: &str, base: &str, handler: impl Fn(&Asked) -> Answer + Send + Sync + 'static) -> Bench {
        let mock = Mock::start(handler);
        let dir = folder(name);
        let store = Arc::new(Store::open_with_key_file(dir.join("keys")));
        store.set(id, KEY).unwrap();
        store.set_setting(id, "base_url", Some(&format!("{}{base}", mock.url))).unwrap();
        for (name, bytes) in [("in.png", PNG), ("in.mp4", MP4), ("in.mp3", MP3)] {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        Bench { mock, store, dir }
    }

    /// The adapter with short waits.
    fn quick<P>(&self, make: fn(Arc<Store>) -> P, desk: fn(&mut P) -> &mut Desk) -> P {
        let mut provider = make(self.store.clone());
        desk(&mut provider).pace = Pace { first: Duration::from_millis(5), longest: Duration::from_millis(10), limit: Duration::from_secs(5) };
        provider
    }

    fn job(&self, task: Task, inputs: &[&str]) -> Job {
        Job { task: Some(task), prompt: "A paper boat, slowly".into(), inputs: inputs.iter().map(|i| self.dir.join(i)).collect(), ..Default::default() }
    }

    fn run(&self, provider: &dyn Provider, job: &Job) -> Result<Vec<Output>> {
        provider.run(job, &self.dir.join("out"), &|_, _| true)
    }

    /// Runs a job that must work with exactly one paid request, and gives that request.
    fn works(&self, provider: &dyn Provider, job: &Job, create: &str, result: &[u8]) -> (Output, Asked) {
        let before = self.mock.matching(create).len();
        let mut outputs = self.run(provider, job).unwrap_or_else(|e| panic!("{create}: {e}"));
        let made = self.mock.matching(create);
        assert_eq!(made.len(), before + 1, "{create} must be sent once");
        assert_eq!(outputs.len(), 1, "{create}");
        let output = outputs.remove(0);
        assert_eq!(std::fs::read(&output.file).unwrap(), result);
        assert_eq!((output.provider.as_str(), output.prompt.as_str()), (provider.info().id.as_str(), job.prompt.as_str()));
        let left: Vec<_> =
            std::fs::read_dir(self.dir.join("out")).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "download")).collect();
        assert!(left.is_empty(), "half files are left");
        (output, made[before].clone())
    }

    /// The key must reach only the service itself, never storage or result hosts.
    fn no_key(&self, start: &str) {
        let asked = self.mock.matching(start);
        assert!(!asked.is_empty(), "nothing asked for {start}");
        for one in asked {
            assert!(!format!("{:?}", one.headers).contains("sec-ret"), "{start} got the key");
        }
    }
}

fn fails(result: Result<Vec<Output>>, part: &str) {
    let text = result.expect_err(part).to_string();
    assert!(text.contains(part), "\"{part}\" is not in: {text}");
    assert!(!text.contains("sec-ret"), "the key is in: {text}");
}

fn gone() -> Answer {
    Answer::json(json!({"error": "no such address"})).code(404)
}

#[test]
fn runway_works() {
    let turns = Turns::default();
    let b = Bench::new("runway", "runway", "", move |a| match a.line().as_str() {
        "GET /v1/organization" => Answer::json(json!({"creditBalance": 120})),
        "POST /v1/uploads" => Answer::json(json!({"uploadUrl": format!("{}/bucket", a.base), "fields": {"policy": "p1"}, "runwayUri": "runway://up1"})),
        "POST /bucket" => Answer::status(204),
        "GET /v1/tasks/t1" => Answer::json(match turns.next() {
            0 => json!({"id": "t1", "status": "PENDING"}),
            1 => json!({"id": "t1", "status": "SOMETHING_NEW"}),
            2 => json!({"id": "t1", "status": "RUNNING", "progress": 0.5}),
            _ => json!({"id": "t1", "status": "SUCCEEDED", "output": [format!("{}/files/x?sig=1", a.base)], "cost": {"credits": 25}}),
        }),
        "GET /files/x?sig=1" => Answer::bytes("binary/octet-stream", MP4),
        _ if a.method == "POST" && a.path.starts_with("/v1/") => Answer::json(json!({"id": "t1"})),
        _ => gone(),
    });
    let p = b.quick(runway::Runway::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works. 120 credits are left.");

    let seen = std::cell::RefCell::new(vec![]);
    let job = Job { seconds: Some(4.0), width: Some(1080), height: Some(1920), seed: Some(7), ..b.job(Task::ImageToVideo, &["in.png"]) };
    let outputs = p
        .run(&job, &b.dir.join("out"), &|part, text| {
            seen.borrow_mut().push((part, text.to_owned()));
            true
        })
        .unwrap();
    assert_eq!((outputs[0].mime.as_str(), outputs[0].model.as_str(), outputs[0].remote_id.as_str()), ("video/mp4", "gen4.5", "t1"));
    assert_eq!(outputs[0].file.file_name().unwrap(), "Runway A paper boat slowly.mp4");
    let seen = seen.into_inner();
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "progress goes back: {seen:?}");
    assert_eq!(seen.last().unwrap(), &(1.0, "Finished. Runway charged 25 credits.".to_owned()));

    let made = &b.mock.matching("POST /v1/image_to_video")[0];
    assert_eq!(
        made.json(),
        json!({"model": "gen4.5", "seed": 7, "ratio": "720:1280", "duration": 4, "promptText": "A paper boat, slowly", "promptImage": [{"uri": "runway://up1", "position": "first"}]})
    );
    assert_eq!((made.header("authorization"), made.header("x-runway-version")), (format!("Bearer {KEY}").as_str(), "2024-11-06"));
    let sent = &b.mock.matching("POST /bucket")[0];
    assert_eq!((sent.part_text("policy").as_str(), sent.part("file").unwrap().as_slice()), ("p1", PNG));
    assert!(!sent.text().contains("in.png"), "the real file name went out");
    b.no_key("POST /bucket");
    b.no_key("GET /files/x");

    for (task, inputs, path, wanted) in [
        (Task::TextToVideo, vec![], "/v1/text_to_video", json!({"duration": 5, "ratio": "1280:720"})),
        (Task::VideoToVideo, vec!["in.mp4"], "/v1/video_to_video", json!({"model": "aleph2", "videoUri": "runway://up1"})),
        (Task::TextToImage, vec![], "/v1/text_to_image", json!({"model": "gen4_image"})),
        (Task::ImageToImage, vec!["in.png"], "/v1/text_to_image", json!({"referenceImages": [{"uri": "runway://up1"}]})),
        (Task::TextToSpeech, vec![], "/v1/text_to_speech", json!({"voice": {"type": "runway-preset", "presetId": "Maya"}})),
        (Task::SoundEffect, vec![], "/v1/sound_effect", json!({"model": "eleven_text_to_sound_v2"})),
        (Task::Music, vec![], "/v1/text_to_music", json!({"model": "eleven_music_v2_5"})),
        (Task::Upscale, vec!["in.mp4"], "/v1/video_upscale", json!({"videoUri": "runway://up1"})),
    ] {
        let (_, made) = b.works(&p, &b.job(task, &inputs), &format!("POST {path}"), MP4);
        for (name, value) in wanted.as_object().unwrap() {
            assert_eq!(&made.json()[name], value, "{task:?} {name}");
        }
    }
    let extra = Job { extra: json!({"ratio": null, "contentModeration": {"publicFigureThreshold": "low"}}), ..b.job(Task::TextToVideo, &[]) };
    let body = b.works(&p, &extra, "POST /v1/text_to_video", MP4).1.json();
    assert!(body.get("ratio").is_none() && body["contentModeration"]["publicFigureThreshold"] == "low");

    let sent = b.mock.asked().len();
    fails(b.run(&p, &Job { seconds: Some(30.0), ..b.job(Task::TextToVideo, &[]) }), "up to 10 seconds");
    fails(b.run(&p, &Job { model: "gen4_turbo".into(), ..b.job(Task::TextToVideo, &[]) }), "needs a picture");
    fails(b.run(&p, &b.job(Task::ImageToVideo, &[])), "Add a picture");
    fails(b.run(&p, &b.job(Task::ImageToVideo, &["missing.png"])), "is missing");
    fails(b.run(&p, &b.job(Task::LipSync, &[])), "does not offer");
    fails(b.run(&p, &Job { prompt: " ".into(), ..b.job(Task::TextToVideo, &[]) }), "Write what should be made");
    fails(b.run(&p, &Job::default()), "Choose what to make");
    assert_eq!(b.mock.asked().len(), sent, "a job that cannot work must not reach the service");
}

/// What goes wrong is the same path for every service that has jobs, so it is tested once, with Runway.
#[test]
fn trouble_on_the_way() {
    let turns = Turns::default();
    let b = Bench::new("trouble", "runway", "", move |a| {
        let model = if a.method == "POST" { a.json()["model"].as_str().unwrap_or("").to_owned() } else { String::new() };
        match (a.method.as_str(), a.path.as_str()) {
            ("GET", "/v1/organization") => Answer::json(json!({"error": "bad key"})).code(401),
            ("POST", _) => match model.as_str() {
                "no-credit" => Answer::json(json!({"error": "You do not have enough credits"})).code(400),
                "echo" => Answer::json(json!({"error": format!("bad header {KEY}")})).code(400),
                "busy" => Answer::json(json!({"error": "slow down"})).code(429).with("Retry-After", "7"),
                "broken" => Answer::bytes("text/html", "<html>gateway</html>").code(502),
                "odd" => Answer::json(json!({"hello": 1})),
                // Says that more will come and closes.
                "lost" => Answer::events(|_| {}).with("Content-Length", "50"),
                other => Answer::json(json!({"id": other})),
            },
            ("GET", "/v1/tasks/fails") => {
                Answer::json(json!({"status": "FAILED", "failure": "The text was refused by the filter.", "failureCode": "SAFETY.INPUT.TEXT"}))
            }
            ("GET", "/v1/tasks/empty") => Answer::json(json!({"status": "SUCCEEDED", "output": []})),
            ("GET", "/v1/tasks/webpage") => Answer::json(json!({"status": "SUCCEEDED", "output": [format!("{}/page", a.base)]})),
            ("GET", "/v1/tasks/insecure") => Answer::json(json!({"status": "SUCCEEDED", "output": ["http://media.example.com/x.mp4"]})),
            ("GET", "/page") => Answer::bytes("text/html", "<html>expired</html>"),
            ("GET", "/v1/tasks/outage") => match turns.next() {
                0..=2 => Answer::json(json!({"error": "down"})).code(503),
                _ => Answer::json(json!({"status": "SUCCEEDED", "output": [format!("{}/x", a.base)]})),
            },
            ("GET", "/x") => Answer::bytes("video/mp4", MP4),
            ("GET", "/v1/tasks/dead") => Answer::json(json!({"error": "down"})).code(503),
            ("GET", _) => Answer::json(json!({"status": "RUNNING", "progress": 0.1})),
            _ => Answer::status(204),
        }
    });
    let mut p = b.quick(runway::Runway::new, |p| &mut p.0);
    let run = |p: &runway::Runway, model: &str| b.run(p, &Job { model: model.into(), extra: json!({"model": model}), ..b.job(Task::Music, &[]) });

    assert!(matches!(p.check(), Err(ConnectError::Unauthorized { .. })));
    fails(run(&p, "no-credit"), "You do not have enough credits");
    fails(run(&p, "echo"), "bad header");
    fails(run(&p, "busy"), "in 7 seconds");
    fails(run(&p, "broken"), "code 502");
    fails(run(&p, "odd"), "could not be understood");
    fails(run(&p, "fails"), "refused by the filter");
    fails(run(&p, "empty"), "without a result");
    fails(run(&p, "webpage"), "not a media file");
    fails(run(&p, "insecure"), "not secure");
    assert!(std::fs::read_dir(b.dir.join("out")).unwrap().next().is_none(), "a failed job left a file");
    assert_eq!(run(&p, "outage").unwrap().len(), 1);
    fails(run(&p, "dead"), "Its number is dead");
    p.0.pace.limit = Duration::from_millis(60);
    fails(run(&p, "endless"), "The number of the job is endless");
    p.0.pace.limit = Duration::from_secs(5);

    // Each create went out once, also those that failed.
    let mut sent: Vec<String> = b.mock.matching("POST ").iter().map(|a| a.json()["model"].as_str().unwrap().to_owned()).collect();
    sent.sort();
    let mut once = sent.clone();
    once.dedup();
    assert_eq!(sent, once);

    // A cancel while waiting also stops the job there, once.
    let started = Instant::now();
    let result = p.run(&Job { extra: json!({"model": "watched"}), ..b.job(Task::Music, &[]) }, &b.dir.join("out"), &|part, _| part < 0.1);
    assert!(matches!(result, Err(ConnectError::Cancelled)), "{result:?}");
    assert_eq!(b.mock.matching("DELETE /v1/tasks/watched").len(), 1);
    assert!(started.elapsed() < Duration::from_secs(2));

    // A cancel before the start sends nothing.
    let sent = b.mock.asked().len();
    assert!(matches!(p.run(&b.job(Task::Music, &[]), &b.dir.join("out"), &|_, _| false), Err(ConnectError::Cancelled)));
    assert_eq!(b.mock.asked().len(), sent);

    b.store.remove("runway").unwrap();
    fails(b.run(&p, &b.job(Task::Music, &[])), "needs a key");
    assert!(p.check().unwrap_err().to_string().contains("https://dev.runwayml.com"));
}

/// When the answer to a paid request gets lost, it is not sent again, and the user hears that the job may run.
#[test]
fn a_lost_answer_is_not_sent_again() {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut got = vec![0; 4096];
            if stream.read(&mut got).unwrap_or(0) > 0 {
                seen.fetch_add(1, SeqCst);
            }
        }
    });
    let b = Bench::new("lost", "runway", "", |_| gone());
    b.store.set_setting("runway", "base_url", Some(&format!("http://{address}"))).unwrap();
    let p = b.quick(runway::Runway::new, |p| &mut p.0);
    fails(b.run(&p, &b.job(Task::Music, &[])), "The job may run and cost credits");
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(count.load(SeqCst), 1);
}

#[test]
fn luma_works() {
    let turns = Turns::default();
    let b = Bench::new("luma", "luma", "/v1", move |a| match a.line().as_str() {
        "GET /v1/files?limit=1" => Answer::json(json!({"data": []})),
        "POST /v1/files" => Answer::json(
            json!({"id": "f1", "state": "pending", "upload": {"method": "PUT", "url": format!("{}/bucket?sig=1", a.base), "headers": {"x-amz-meta": "m"}}}),
        ),
        "PUT /bucket?sig=1" => Answer::status(200),
        "POST /v1/files/f1/complete" => Answer::json(json!({"id": "f1", "state": "processing"})),
        "GET /v1/files/f1" => Answer::json(json!({"id": "f1", "state": "ready"})),
        "POST /v1/generations" if a.json()["prompt"] == "bad" => Answer::json(json!({"id": "bad", "state": "queued"})),
        "POST /v1/generations" => Answer::json(json!({"id": "g1", "state": "queued"})),
        "GET /v1/generations/bad" => Answer::json(json!({"id": "bad", "state": "failed", "failure_code": "content_moderated", "failure_reason": "Violence."})),
        "GET /v1/generations/g1" => Answer::json(match turns.next() {
            0 => json!({"id": "g1", "state": "processing"}),
            _ => json!({"id": "g1", "state": "completed", "output": [{"type": "video", "url": format!("{}/out.mp4?sig=2", a.base)}]}),
        }),
        "GET /out.mp4?sig=2" => Answer::bytes("video/mp4", MP4),
        _ => gone(),
    });
    let p = b.quick(luma::Luma::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works.");
    let job = Job { width: Some(1920), height: Some(1080), seconds: Some(6.0), ..b.job(Task::ImageToVideo, &["in.png"]) };
    let (_, made) = b.works(&p, &job, "POST /v1/generations", MP4);
    assert_eq!(
        made.json(),
        json!({"model": "ray-3.2", "prompt": "A paper boat, slowly", "aspect_ratio": "16:9", "type": "video", "video": {"resolution": "1080p", "duration": "10s", "start_frame": {"file_id": "f1"}}})
    );
    let file = &b.mock.matching("POST /v1/files")[0].json();
    assert_eq!((&file["mime_type"], &file["size_bytes"], &file["filename"]), (&json!("image/png"), &json!(PNG.len()), &json!("input.png")));
    let put = &b.mock.matching("PUT /bucket")[0];
    assert_eq!((put.body.as_slice(), put.header("x-amz-meta"), put.header("content-type")), (PNG, "m", "image/png"));
    b.no_key("PUT /bucket");
    b.no_key("GET /out.mp4");
    let edit = b.works(&p, &b.job(Task::VideoToVideo, &["in.mp4"]), "POST /v1/generations", MP4).1.json();
    assert_eq!((&edit["type"], &edit["source"], edit.get("aspect_ratio")), (&json!("video_edit"), &json!({"file_id": "f1"}), None));
    assert_eq!(b.works(&p, &b.job(Task::TextToImage, &[]), "POST /v1/generations", MP4).1.json()["model"], "uni-1");
    assert_eq!(b.works(&p, &b.job(Task::ImageToImage, &["in.png"]), "POST /v1/generations", MP4).1.json()["type"], "image_edit");
    fails(b.run(&p, &Job { prompt: "bad".into(), ..b.job(Task::TextToVideo, &[]) }), "the content filter stopped it. Violence.");
}

#[test]
fn google_works() {
    use base64::{Engine, prelude::BASE64_STANDARD as B64};
    let (turns, files) = (Turns::default(), Turns::default());
    let b = Bench::new("google", "google", "", move |a| match a.line().as_str() {
        "GET /v1beta/models?pageSize=1" if a.header("x-goog-api-key") == KEY => Answer::json(json!({"models": []})),
        "GET /v1beta/models?pageSize=1" => {
            Answer::json(json!({"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT"}})).code(400)
        }
        "POST /v1beta/interactions" => {
            let body = a.json();
            let output = |part: Value| {
                Answer::json(json!({"id": "i1", "status": "completed", "steps": [{"type": "thought"}, {"type": "model_output", "content": [part]}]}))
            };
            match body["response_format"]["type"].as_str().unwrap() {
                "image" => output(json!({"type": "image", "mime_type": "image/png", "data": B64.encode(PNG)})),
                "audio" => output(json!({"type": "audio", "mime_type": "audio/mp3", "data": B64.encode(MP3)})),
                _ if body["input"][0]["text"] == "refused" => output(json!({"type": "text", "text": "I cannot make that."})),
                _ if body["input"][0]["text"] == "later" => Answer::json(json!({"id": "i2", "status": "in_progress"})),
                _ => output(json!({"type": "video", "mime_type": "video/mp4", "uri": format!("{}/v1beta/files/v1:download?alt=media", a.base)})),
            }
        }
        "GET /v1beta/interactions/i2" => match turns.next() {
            0 => Answer::json(json!({"id": "i2", "status": "in_progress"})),
            _ => Answer::json(json!({"id": "i2", "status": "failed", "errors": [{"message": "Out of capacity."}]})),
        },
        "GET /v1beta/files/v1" => Answer::json(json!({"name": "files/v1", "state": if files.next() == 0 { "PROCESSING" } else { "ACTIVE" }})),
        "GET /v1beta/files/v1:download?alt=media" if a.has("x-goog-api-key") => Answer::bytes("video/mp4", MP4),
        "POST /upload/v1beta/files" => Answer::json(json!({})).with("X-Goog-Upload-URL", &format!("{}/up/1", a.base)),
        "POST /up/1" => Answer::json(json!({"file": {"name": "files/v1", "uri": "https://generativelanguage.googleapis.com/v1beta/files/v1"}})),
        _ => gone(),
    });
    let p = b.quick(google::Google::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works.");
    let job = Job { width: Some(1280), height: Some(720), seconds: Some(4.2), ..b.job(Task::ImageToVideo, &["in.png"]) };
    let (output, made) = b.works(&p, &job, "POST /v1beta/interactions", MP4);
    assert_eq!(output.remote_id, "i1");
    assert_eq!(
        made.json(),
        json!({
            "model": "gemini-omni-1.2-flash",
            "input": [{"type": "image", "mime_type": "image/png", "data": B64.encode(PNG)}, {"type": "text", "text": "A paper boat, slowly"}],
            "response_format": {"type": "video", "aspect_ratio": "16:9", "resolution": "720p", "duration": "5s", "delivery": "uri"},
            "generation_config": {"video_config": {"task": "image_to_video"}}
        })
    );
    assert_eq!(made.header("x-goog-api-key"), KEY);
    let picture = b.works(&p, &Job { seed: Some(3), ..b.job(Task::TextToImage, &[]) }, "POST /v1beta/interactions", PNG).1.json();
    assert_eq!((&picture["response_format"]["image_size"], &picture["generation_config"]["seed"]), (&json!("1K"), &json!(3)));
    let (output, speech) = b.works(&p, &Job { voice: "Puck".into(), ..b.job(Task::TextToSpeech, &[]) }, "POST /v1beta/interactions", MP3);
    assert_eq!((output.file.extension().unwrap().to_str(), &speech.json()["generation_config"]["speech_config"]["voice"]), (Some("mp3"), &json!("Puck")));

    // A large clip goes through the files service.
    let large = std::fs::File::create(b.dir.join("large.mp4")).unwrap();
    large.set_len(11 << 20).unwrap();
    let edit = b.works(&p, &b.job(Task::VideoToVideo, &["large.mp4"]), "POST /v1beta/interactions", MP4).1.json();
    assert_eq!(edit["input"][0], json!({"type": "video", "mime_type": "video/mp4", "uri": "https://generativelanguage.googleapis.com/v1beta/files/v1"}));
    let start = &b.mock.matching("POST /upload/v1beta/files")[0];
    assert_eq!((start.header("x-goog-upload-command"), start.header("x-goog-upload-header-content-length")), ("start", (11 << 20).to_string().as_str()));
    let sent = &b.mock.matching("POST /up/1")[0];
    assert_eq!((sent.header("x-goog-upload-command"), sent.body.len()), ("upload, finalize", 11 << 20));

    let text = |prompt: &str| Job { prompt: prompt.into(), ..b.job(Task::TextToVideo, &[]) };
    fails(b.run(&p, &text("refused")), "I cannot make that.");
    fails(b.run(&p, &text("later")), "Out of capacity.");
    fails(b.run(&p, &Job { seconds: Some(20.0), ..text("x") }), "3 to 15 seconds");
    b.store.set("google", "wrong-key-123456").unwrap();
    assert!(matches!(p.check(), Err(ConnectError::Unauthorized { .. })));
}

#[test]
fn openai_works() {
    use base64::{Engine, prelude::BASE64_STANDARD as B64};
    let b = Bench::new("openai", "openai", "/v1", |a| match a.line().as_str() {
        "GET /v1/models" => Answer::json(json!({"data": []})),
        "POST /v1/images/generations" | "POST /v1/images/edits" => {
            Answer::json(json!({"created": 1, "output_format": "png", "data": [{"b64_json": B64.encode(PNG)}]})).with("x-request-id", "req_1")
        }
        "POST /v1/audio/speech" if a.json()["voice"] == "nobody" => {
            Answer::json(json!({"error": {"message": "The model gpt-4o-mini-tts does not exist", "type": "invalid_request_error"}})).code(404)
        }
        "POST /v1/audio/speech" => Answer::bytes("audio/wav", *b"RIFF1234WAVEfmt "),
        _ => gone(),
    });
    let p = b.quick(openai::OpenAi::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works.");
    let (output, made) = b.works(&p, &Job { width: Some(1920), height: Some(1080), ..b.job(Task::TextToImage, &[]) }, "POST /v1/images/generations", PNG);
    assert_eq!(made.json(), json!({"model": "gpt-image-2.6-flare", "prompt": "A paper boat, slowly", "size": "1920x1088", "output_format": "png", "n": 1}));
    assert_eq!((output.remote_id.as_str(), made.header("authorization")), ("req_1", format!("Bearer {KEY}").as_str()));
    let job = Job { extra: json!({"quality": "high"}), ..b.job(Task::ImageToImage, &["in.png"]) };
    let (_, made) = b.works(&p, &job, "POST /v1/images/edits", PNG);
    assert_eq!((made.part("image[]").unwrap().as_slice(), made.part_text("quality").as_str(), made.part_text("size").as_str()), (PNG, "high", "auto"));
    let (output, made) = b.works(&p, &b.job(Task::TextToSpeech, &[]), "POST /v1/audio/speech", b"RIFF1234WAVEfmt ");
    assert_eq!((output.mime.as_str(), &made.json()["voice"]), ("audio/wav", &json!("marin")));
    fails(b.run(&p, &Job { prompt: "a".repeat(4097), ..b.job(Task::TextToSpeech, &[]) }), "Split the text");
    fails(b.run(&p, &Job { voice: "nobody".into(), ..b.job(Task::TextToSpeech, &[]) }), "6 January 2027");
}

#[test]
fn elevenlabs_works() {
    let b = Bench::new("elevenlabs", "elevenlabs", "", |a| match a.line().as_str() {
        "GET /v1/user/subscription" => Answer::json(json!({"character_count": 200, "character_limit": 1000})),
        "GET /v2/voices?page_size=100" => Answer::json(json!({"has_more": true, "next_page_token": "n 2", "voices": [
            {"voice_id": "v-first", "name": "Ann", "category": "cloned"}, {"voice_id": "v-tomas", "name": "Tomas", "category": "premade"}]})),
        "GET /v2/voices?page_size=100&next_page_token=n%202" => Answer::json(json!({"has_more": false, "voices": [
            {"voice_id": "v-tom", "name": "tom", "category": "premade"}, {"voice_id": "v-new", "name": "Drawn", "category": "generated"},
            {"voice_id": "v-ann2", "name": "Ann Smith", "category": "professional"}, {"voice_id": "v-odd", "name": "Odd"}]})),
        "POST /v1/lipsync" => Answer::json(json!({"lipsync_id": "l1", "status": "preparing"})),
        "GET /v1/lipsync/l1" => {
            Answer::json(json!({"lipsync_id": "l1", "status": "completed", "outputs": {"synced_video": format!("{}/f/l1", a.base), "synced_audio": null}}))
        }
        "POST /v1/flows/video" => Answer::json(json!({"id": "m1", "status": "pending"})),
        "GET /v1/flows/video/m1" => {
            Answer::json(json!({"id": "m1", "status": "completed", "content_url": format!("{}/f/m1", a.base), "content_mime_type": "video/mp4"}))
        }
        "POST /v1/flows/image" => Answer::json(json!({"id": "i1", "status": "pending"})),
        "GET /v1/flows/image/i1" => {
            Answer::json(json!({"id": "i1", "status": "completed", "content_url": format!("{}/f/i1", a.base), "content_mime_type": "image/png"}))
        }
        "GET /f/i1" => Answer::bytes("image/png", PNG),
        "POST /v1/speech-to-text" => Answer::json(json!({"language_code": "deu", "text": "Guten Tag. Ja.", "words": [
            {"text": "Guten", "start": 0.1, "end": 0.4, "type": "word", "speaker_id": "speaker_0"}, {"text": " ", "start": 0.4, "end": 0.5, "type": "spacing", "speaker_id": "speaker_0"},
            {"text": "Tag.", "start": 0.5, "end": 0.9, "type": "word", "speaker_id": "speaker_0"}, {"text": "(laughs)", "start": 1.0, "end": 1.2, "type": "audio_event"},
            {"text": "Ja.", "start": 1.5, "end": 1.7, "type": "word", "speaker_id": "speaker_1"}]})),
        "GET /f/l1" | "GET /f/m1" => Answer::bytes("video/mp4", MP4),
        _ if a.method == "POST" && a.path.contains("?output_format=mp3_44100_128") => Answer::bytes("audio/mpeg", MP3).with("request-id", "r1"),
        _ => gone(),
    });
    let p = b.quick(elevenlabs::ElevenLabs::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works. 800 credits are left in this period.");
    let speak = |voice: &str| Job { voice: voice.into(), ..b.job(Task::TextToSpeech, &[]) };
    for (voice, id) in [("", "v-tomas"), ("Tom", "v-tom"), ("v-tom", "v-tom")] {
        let (output, made) = b.works(&p, &speak(voice), &format!("POST /v1/text-to-speech/{id}?"), MP3);
        assert_eq!((output.remote_id.as_str(), made.header("xi-api-key")), ("r1", KEY));
        assert_eq!(made.json(), json!({"text": "A paper boat, slowly", "model_id": "eleven_multilingual_v2"}));
    }
    fails(b.run(&p, &speak("Zed")), "no voice called Zed");
    let kind = |voice: &str| p.copies(&speak(voice)).unwrap().needs.first().map(|n| (n.kind, n.id.clone()));
    for voice in ["", "Tom", "TOMAS", "v-tom"] {
        assert_eq!(kind(voice), None, "{voice}");
    }
    for (voice, wanted, id) in [
        ("Ann", VoiceKind::Copied, "v-first"),
        ("v-first", VoiceKind::Copied, "v-first"),
        ("Ann S", VoiceKind::Copied, "v-ann2"),
        ("Drawn", VoiceKind::Unknown, "v-new"),
        ("Odd", VoiceKind::Unknown, "v-odd"),
        ("21m00Tcm4TlvDq8ikWAM", VoiceKind::Unknown, "21m00Tcm4TlvDq8ikWAM"),
    ] {
        assert_eq!(kind(voice), Some((wanted, id.to_owned())), "{voice}");
    }
    assert!(b.mock.asked().iter().all(|a| !a.path.contains("Zed")), "the name went out before anyone agreed");
    let made = b.works(&p, &Job { seconds: Some(2.5), ..b.job(Task::SoundEffect, &[]) }, "POST /v1/sound-generation", MP3).1;
    assert_eq!(made.json(), json!({"text": "A paper boat, slowly", "model_id": "eleven_text_to_sound_v2", "duration_seconds": 2.5}));
    let made = b.works(&p, &Job { seconds: Some(12.5), ..b.job(Task::Music, &[]) }, "POST /v1/music", MP3).1;
    assert_eq!(made.json(), json!({"prompt": "A paper boat, slowly", "model_id": "music_v2_5", "music_length_ms": 12500}));
    fails(b.run(&p, &Job { seconds: Some(40.0), ..b.job(Task::SoundEffect, &[]) }), "0.5 to 30 seconds");
    let made = b.works(&p, &b.job(Task::LipSync, &["in.mp4", "in.mp3"]), "POST /v1/lipsync", MP4).1;
    assert_eq!((made.part("video_file").unwrap().as_slice(), made.part("audio_file").unwrap().as_slice()), (MP4, MP3));
    let made = b.works(&p, &b.job(Task::ImageToVideo, &["in.png"]), "POST /v1/flows/video", MP4).1.json();
    assert_eq!((&made["duration_secs"], &made["start_frame"]["type"], &made["resolution"]), (&json!(8), &json!("inline_base64"), &json!("1080p")));
    let film = |model: &str, task, inputs: &[&str]| Job { model: model.into(), width: Some(3840), height: Some(1646), seconds: Some(4.0), seed: Some(5), ..b.job(task, inputs) };
    for (model, ratio, resolution, seed) in [("bytedance-seedance-v2", "21:9", "4k", json!(5)), ("bytedance-seedance-v2-mini", "21:9", "720p", json!(5)), ("bytedance-seedance-v2.5", "21:9", "4k", Value::Null)] {
        let made = b.works(&p, &film(model, Task::TextToVideo, &[]), "POST /v1/flows/video", MP4).1.json();
        assert_eq!((&made["aspect_ratio"], &made["resolution"], &made["duration_secs"], &made["seed"]), (&json!(ratio), &json!(resolution), &json!(4), &seed), "{model}");
    }
    let made = b.works(&p, &film("bytedance-seedance-v2.5", Task::ImageToVideo, &["in.png", "in.png"]), "POST /v1/flows/video", MP4).1.json();
    assert_eq!((&made["aspect_ratio"], &made["end_frame"]["mime_type"]), (&json!("auto"), &json!("image/png")));
    let made = b.works(&p, &Job { width: Some(1920), height: Some(1080), seed: Some(5), ..b.job(Task::TextToImage, &[]) }, "POST /v1/flows/image", PNG).1;
    assert_eq!(made.json(), json!({"model_id": "gemini-3.1-flash-image", "prompt": "A paper boat, slowly", "aspect_ratio": "16:9", "resolution": "2K"}));
    let made = b.works(&p, &b.job(Task::ImageToImage, &["in.png"]), "POST /v1/flows/image", PNG).1.json();
    assert_eq!((&made["images"][0]["type"], &made["images"][0]["mime_type"], &made["resolution"]), (&json!("inline_base64"), &json!("image/png"), &json!("1K")));
    assert!(made.get("aspect_ratio").is_none(), "{made}");
    let heard = p.hear(&b.dir.join("in.mp3"), "de", &|_, _| true).unwrap();
    assert_eq!(heard.language, "de");
    assert_eq!(heard.words.iter().map(|w| (w.text.as_str(), w.speaker.as_str())).collect::<Vec<_>>(), [("Guten", "Speaker 1"), ("Tag.", "Speaker 1"), ("Ja.", "Speaker 2")]);
    let sent = &b.mock.matching("POST /v1/speech-to-text")[0];
    assert_eq!((sent.part_text("model_id").as_str(), sent.part_text("language_code").as_str(), sent.header("xi-api-key")), ("scribe_v3", "de", KEY));
    assert_eq!(sent.part("file").unwrap().as_slice(), MP3);
    b.no_key("GET /f/");
    assert!(p.estimate(&speak("")).unwrap().starts_with("20 characters"));
    assert_eq!(p.estimate(&b.job(Task::Music, &[])), None);
}

#[test]
fn fish_works() {
    let b = Bench::new("fish", "fish-audio", "", |a| match a.line().as_str() {
        "GET /wallet/self/api-credit" => Answer::json(json!({"_id": "w", "user_id": "u", "credit": "12.5"})),
        FISH_VOICES => Answer::json(json!({"total": 3, "has_more": true, "items": [
            {"_id": "f-song", "title": "Ann", "type": "svc"}, {"_id": "f-ann", "title": "Ann Smith", "type": "tts", "state": "trained"}]})),
        "GET /model?page_size=100&page_number=2&self=true" => Answer::json(json!({"total": 3, "has_more": false, "items": [{"_id": "f-tom", "title": "Tom", "type": "tts"}]})),
        "POST /v1/tts" if a.header("model") == "gone" => Answer::json(json!({"status": 402, "message": "Insufficient credit"})).code(402),
        "POST /v1/tts" => Answer::bytes("audio/mpeg", MP3).with("x-fish-trace-id", "t1"),
        "POST /v1/asr" => Answer::json(json!({"text": "Hello there. Hi.", "duration": 3.0, "language": "English", "language_code": "en", "request_id": "q1",
            "segments": [{"text": "<|speaker:0|>Hello there.", "start": 0.0, "end": 2.0}, {"text": "Hi.", "start": 2.5, "end": 3.0}],
            "speaker_turns": [{"speaker": "speaker:0", "start": 0.0, "end": 2.2}, {"speaker": "speaker:1", "start": 2.2, "end": 3.0}]})),
        _ => gone(),
    });
    let p = b.quick(fish::Fish::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works. The API credit is 12.5.");
    let speak = |voice: &str, extra: Value| Job { voice: voice.into(), extra, ..b.job(Task::TextToSpeech, &[]) };
    let (output, made) = b.works(&p, &speak("", json!({"prosody": {"speed": 1.1}})), "POST /v1/tts", MP3);
    assert_eq!((output.mime.as_str(), output.remote_id.as_str(), output.model.as_str()), ("audio/mpeg", "t1", "s3-pro"));
    assert_eq!((made.header("model"), made.header("authorization")), ("s3-pro", format!("Bearer {KEY}").as_str()));
    assert_eq!(made.json(), json!({"text": "A paper boat, slowly", "format": "mp3", "mp3_bitrate": 192, "latency": "normal", "prosody": {"speed": 1.1}}));
    for (voice, id) in [("Tom", "f-tom"), ("f-tom", "f-tom"), ("ann", "f-ann")] {
        let made = b.works(&p, &speak(voice, Value::Null), "POST /v1/tts", MP3).1;
        assert_eq!(made.json()["reference_id"], id, "{voice}");
    }
    let kind = |voice: &str, extra: Value| p.copies(&speak(voice, extra)).unwrap().needs.first().map(|n| (n.kind, n.id.clone()));
    assert_eq!(kind("", json!({"language": "en", "temperature": 0.5, "prosody": {"speed": 1.1}})), None);
    assert_eq!(kind("Tom", Value::Null), Some((VoiceKind::Copied, "f-tom".into())));
    let library = "0123456789abcdef0123456789abcdef";
    assert_eq!(kind(library, Value::Null), Some((VoiceKind::Unknown, library.into())));
    for extra in [json!({"reference_id": library}), json!({"references": []}), json!({"prosody": {"speed": "x"}})] {
        assert!(kind("", extra.clone()).is_some(), "{extra}");
    }
    fails(b.run(&p, &speak("Zed", Value::Null)), "no voice called Zed");
    assert!(b.mock.asked().iter().all(|a| !a.path.contains("Zed") && !a.path.contains(library)), "the name went out before anyone agreed");
    fails(b.run(&p, &Job { model: "gone".into(), ..speak("", Value::Null) }), "not enough credit");
    assert!(p.estimate(&Job { prompt: "\u{e9}\u{e9}".into(), ..speak("", Value::Null) }).unwrap().starts_with("4 bytes"));

    let heard = p.hear(&b.dir.join("in.mp3"), "", &|_, _| true).unwrap();
    let words: Vec<_> = heard.words.iter().map(|w| (w.text.as_str(), w.speaker.as_str())).collect();
    assert_eq!((words, heard.language.as_str()), (vec![("Hello", "Speaker 1"), ("there.", "Speaker 1"), ("Hi.", "Speaker 2")], "en"));
    assert!(heard.words[0].start == 0.0 && (heard.words[1].end - 2.0).abs() < 1e-9 && heard.words[2].start == 2.5);
    let sent = &b.mock.matching("POST /v1/asr")[0];
    assert_eq!((sent.header("model"), sent.part("audio").unwrap().as_slice(), sent.part("language").is_none()), ("transcribe-2-pro", MP3, true));
    assert_eq!((sent.part_text("diarize").as_str(), sent.part_text("tag_audio_events").as_str()), ("true", "false"));
    assert!(matches!(p.hear(&b.dir.join("in.mp3"), "", &|_, _| false), Err(ConnectError::Cancelled)));
    assert_eq!(b.mock.matching("POST /v1/asr").len(), 1, "a cancelled job must not go out");
}

#[test]
fn fal_works() {
    let turns = Turns::default();
    let b = Bench::new("fal", "fal", "", move |a| {
        let links = |id: &str| json!({"request_id": id, "status_url": format!("{}/r/{id}/status", a.base), "response_url": format!("{}/r/{id}", a.base), "cancel_url": format!("{}/r/{id}/cancel", a.base)});
        match a.line().as_str() {
            "POST /storage/upload/initiate?storage_type=gcs" => {
                Answer::json(json!({"upload_url": format!("{}/bucket", a.base), "file_url": "https://v3.fal.media/files/in.png"}))
            }
            "PUT /bucket" => Answer::status(200),
            "POST /bytedance/seedance-2.5/us/text-to-video" | "POST /owner/model" => Answer::json(links("r1")),
            "POST /owner/fails" => Answer::json(links("r2")),
            "POST /owner/stuck" => Answer::json(links("r3")),
            "POST /owner/thief" => Answer::json(
                json!({"request_id": "r4", "status_url": "https://evil.example.com/s", "response_url": "https://evil.example.com/r", "cancel_url": "https://evil.example.com/c"}),
            ),
            "GET /r/r1/status" => Answer::json(match turns.next() {
                0 => json!({"status": "IN_QUEUE", "queue_position": 3}),
                1 => json!({"status": "IN_PROGRESS"}),
                _ => json!({"status": "COMPLETED", "error": null}),
            }),
            "GET /r/r1" => Answer::json(json!({"video": {"url": format!("{}/media/x.mp4", a.base), "content_type": "video/mp4"}, "seed": 1})),
            "GET /r/r2/status" => Answer::json(json!({"status": "COMPLETED", "error": "The runner died", "error_type": "runner_error"})),
            "GET /r/r3/status" => Answer::json(json!({"status": "IN_QUEUE", "queue_position": 9})),
            "PUT /r/r3/cancel" => Answer::json(json!({"status": "CANCELLATION_REQUESTED"})).code(202),
            "GET /media/x.mp4" => Answer::bytes("video/mp4", MP4),
            _ => gone(),
        }
    });
    let p = b.quick(fal::Fal::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works.");
    let job = Job { width: Some(1920), height: Some(1080), seconds: Some(10.0), extra: json!({"resolution": "1080p"}), ..b.job(Task::TextToVideo, &[]) };
    let made = b.works(&p, &job, "POST /bytedance/", MP4).1;
    assert_eq!(made.json(), json!({"prompt": "A paper boat, slowly", "duration": "10", "resolution": "1080p", "aspect_ratio": "16:9"}));
    assert_eq!(made.header("authorization"), format!("Key {KEY}"));
    let with = |model: &str| Job { model: model.into(), ..b.job(Task::ImageToVideo, &["in.png"]) };
    assert_eq!(b.works(&p, &with("owner/model"), "POST /owner/model", MP4).1.json()["image_url"], "https://v3.fal.media/files/in.png");
    b.no_key("PUT /bucket");
    b.no_key("GET /media");
    fails(b.run(&p, &with("owner/fails")), "The runner died");
    fails(b.run(&p, &with("owner/thief")), "to protect your key");
    fails(b.run(&p, &with("")), "fal.ai/models");
    let result = p.run(&with("owner/stuck"), &b.dir.join("out"), &|_, text| !text.contains("9 jobs are ahead"));
    assert!(matches!(result, Err(ConnectError::Cancelled)));
    assert_eq!(b.mock.matching("PUT /r/r3/cancel").len(), 1);
}

#[test]
fn replicate_works() {
    let turns = Turns::default();
    let schema = json!({"components": {"schemas": {
        "ratio": {"enum": ["1:1", "9:16", "16:9"]},
        "Input": {"properties": {"text": {"type": "string"}, "start_image": {"type": "string", "format": "uri"}, "duration": {"enum": [5, 10], "type": "integer"},
            "aspect_ratio": {"allOf": [{"$ref": "#/components/schemas/ratio"}]}, "seed": {"type": "integer"}}}
    }}});
    let b = Bench::new("replicate", "replicate", "", move |a| match a.line().as_str() {
        "GET /v1/account" => Answer::json(json!({"type": "user", "username": "someone"})),
        "GET /v1/models/owner/official" | "GET /v1/models/owner/community" => Answer::json(json!({"latest_version": {"id": "ver1", "openapi_schema": schema}})),
        "GET /v1/models/owner/community/versions/ver0" => Answer::json(json!({"id": "ver0", "openapi_schema": schema})),
        "POST /v1/files" => Answer::json(json!({"id": "f1", "urls": {"get": format!("{}/v1/files/f1", a.base)}})),
        "POST /v1/models/owner/official/predictions" | "POST /v1/predictions" => Answer::json(json!({"id": "p1", "status": "starting"})).code(201),
        "GET /v1/predictions/p1" => Answer::json(match turns.next() {
            0 => json!({"id": "p1", "status": "processing", "logs": "step 1\n 10%|#  \n 45%|##  "}),
            1 => json!({"id": "p1", "status": "processing", "logs": null}),
            _ => json!({"id": "p1", "status": "succeeded", "output": [format!("{}/delivery/x.mp4", a.base)]}),
        }),
        "GET /delivery/x.mp4" => Answer::bytes("video/mp4", MP4),
        _ => gone(),
    });
    let p = b.quick(replicate::Replicate::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works. The account is someone.");
    let job = |model: &str| Job {
        model: model.into(),
        seconds: Some(6.0),
        width: Some(720),
        height: Some(1280),
        seed: Some(4),
        ..b.job(Task::ImageToVideo, &["in.png"])
    };
    let seen = std::cell::RefCell::new(0.0);
    let made = {
        p.run(&job("owner/official"), &b.dir.join("out"), &|part, text| {
            if text == "Making it" && *seen.borrow() == 0.0 {
                *seen.borrow_mut() = part;
            }
            true
        })
        .unwrap();
        b.mock.matching("POST /v1/models/owner/official/predictions").remove(0)
    };
    assert!((seen.into_inner() - (0.05 + 0.45 * 0.85)).abs() < 1e-6, "progress comes from the log");
    let image = format!("{}/v1/files/f1", b.mock.url);
    let input = json!({"text": "A paper boat, slowly", "start_image": image, "duration": 10, "aspect_ratio": "9:16", "seed": 4});
    assert_eq!(made.json(), json!({"input": input}));
    assert_eq!(b.mock.matching("POST /v1/files")[0].part("content").unwrap(), PNG);
    let (_, made) = b.works(&p, &job("owner/community"), "POST /v1/predictions", MP4);
    assert_eq!(made.json(), json!({"version": "ver1", "input": input}));
    let (_, made) = b.works(&p, &job("owner/community:ver0"), "POST /v1/predictions", MP4);
    assert_eq!(made.json()["version"], "ver0");
    fails(b.run(&p, &job("official")), "owner/model");
    fails(b.run(&p, &job("owner/none")), "not found");
    fails(b.run(&p, &Job { model: "owner/official".into(), ..b.job(Task::LipSync, &["in.mp4", "in.mp3"]) }), "takes no video file");
    let sent = b.mock.matching("POST /v1/files").len();
    fails(b.run(&p, &Job { model: "owner/official".into(), ..b.job(Task::ImageToVideo, &["in.png", "in.png"]) }), "takes one image file. This job has 2");
    assert_eq!(b.mock.matching("POST /v1/files").len(), sent, "no file may go out before all have a place");
}

#[test]
fn stability_works() {
    let turns = Turns::default();
    let b = Bench::new("stability", "stability", "", move |a| match a.line().as_str() {
        "GET /v1/user/balance" => Answer::json(json!({"credits": 12.34})),
        "POST /v2beta/stable-image/generate/core" if a.part_text("prompt") == "bad" => {
            Answer::bytes("image/png", PNG).with("finish-reason", "CONTENT_FILTERED")
        }
        "POST /v2beta/stable-image/generate/core" | "POST /v2beta/stable-image/generate/ultra" => {
            Answer::bytes("image/png", PNG).with("finish-reason", "SUCCESS").with("seed", "5")
        }
        "POST /v2beta/audio/stable-audio/text-to-audio" => Answer::json(json!({"id": "a1"})).code(202),
        "GET /v2beta/audio/results/a1" => match turns.next() {
            0 => Answer::json(json!({"id": "a1", "status": "in-progress"})).code(202),
            1 => Answer::status(202),
            _ => Answer::bytes("audio/mpeg", MP3),
        },
        _ => gone(),
    });
    let p = b.quick(stability::Stability::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works. 12.3 credits are left.");
    let job = Job { width: Some(1080), height: Some(1920), seed: Some(9), extra: json!({"negative_prompt": "text"}), ..b.job(Task::TextToImage, &[]) };
    let made = b.works(&p, &job, "POST /v2beta/stable-image/generate/core", PNG).1;
    assert_eq!(
        ["prompt", "aspect_ratio", "seed", "negative_prompt", "output_format"].map(|n| made.part_text(n)),
        ["A paper boat, slowly", "9:16", "9", "text", "png"]
    );
    assert_eq!(made.header("accept"), "image/*");
    let made = b.works(&p, &b.job(Task::ImageToImage, &["in.png"]), "POST /v2beta/stable-image/generate/ultra", PNG).1;
    assert_eq!((made.part("image").unwrap().as_slice(), made.part_text("strength").as_str()), (PNG, "0.6"));
    let (output, _) = b.works(&p, &b.job(Task::Music, &[]), "POST /v2beta/audio/stable-audio/text-to-audio", MP3);
    assert_eq!((output.mime.as_str(), output.remote_id.as_str()), ("audio/mpeg", "a1"));
    fails(b.run(&p, &Job { prompt: "bad".into(), ..b.job(Task::TextToImage, &[]) }), "content filter");
    fails(b.run(&p, &Job { model: "huge".into(), ..b.job(Task::TextToImage, &[]) }), "ultra, core and sd3");
}

#[test]
fn higgsfield_works() {
    let turns = Turns::default();
    let b = Bench::new("higgsfield", "higgsfield", "", move |a| match a.line().as_str() {
        "POST /files/generate-upload-url" => Answer::json(
            json!({"public_url": "https://cdn.example.com/in.png", "upload_url": format!("{}/bucket", a.base), "upload_headers": {"x-acl": "private"}}),
        ),
        "PUT /bucket" => Answer::status(200),
        "POST /kling-video/v3.0/std/image-to-video" | "POST /bytedance/seedance-2.0/text-to-video" | "POST /bytedance/seedance-2.0/image-to-video" | "POST /own/model" => {
            Answer::json(json!({"status": "queued", "request_id": "r1"}))
        }
        "POST /bytedance/seedream/v4/text-to-image" => Answer::json(json!({"status": "queued", "request_id": "r2"})),
        "GET /requests/r1/status" => Answer::json(match turns.next() {
            0 => json!({"status": "in_progress", "request_id": "r1"}),
            _ => json!({"status": "completed", "request_id": "r1", "video": {"url": format!("{}/out.mp4", a.base)}}),
        }),
        "GET /requests/r2/status" => Answer::json(json!({"status": "nsfw", "request_id": "r2"})),
        "GET /out.mp4" => Answer::bytes("video/mp4", MP4),
        _ => gone(),
    });
    let p = b.quick(higgsfield::Higgsfield::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works.");
    let made = b.works(&p, &Job { seconds: Some(7.0), ..b.job(Task::ImageToVideo, &["in.png"]) }, "POST /kling-video/", MP4).1;
    assert_eq!(made.json(), json!({"prompt": "A paper boat, slowly", "image_url": "https://cdn.example.com/in.png", "duration": 7}));
    assert_eq!(made.header("authorization"), format!("Key {KEY}"));
    assert_eq!(b.mock.matching("PUT /bucket")[0].header("x-acl"), "private");
    b.no_key("PUT /bucket");
    b.no_key("GET /out.mp4");
    let made = b.works(&p, &Job { width: Some(1080), height: Some(1920), ..b.job(Task::TextToVideo, &[]) }, "POST /bytedance/seedance-2.0/text", MP4).1;
    assert_eq!(made.json(), json!({"prompt": "A paper boat, slowly", "aspect_ratio": "9:16", "resolution": "1080p", "duration": 5}));
    for (model, last) in [("", "last_image_url"), ("bytedance/seedance-2.0/image-to-video", "end_image_url")] {
        let path = if model.is_empty() { "POST /kling-video/" } else { "POST /bytedance/seedance-2.0/image" };
        let made = b.works(&p, &Job { model: model.into(), ..b.job(Task::ImageToVideo, &["in.png", "in.png"]) }, path, MP4).1.json();
        assert_eq!((&made["image_url"], &made[last]), (&json!("https://cdn.example.com/in.png"), &json!("https://cdn.example.com/in.png")));
    }
    // A model that is not known here gets nothing it was not asked to send.
    let made = b.works(&p, &Job { model: "own/model".into(), ..b.job(Task::TextToVideo, &[]) }, "POST /own/model", MP4).1;
    assert_eq!(made.json(), json!({"prompt": "A paper boat, slowly"}));
    fails(b.run(&p, &b.job(Task::TextToImage, &[])), "content filter");
    let made = b.mock.matching("POST /bytedance/seedream")[0].json();
    assert_eq!((&made["aspect_ratio"], &made["resolution"], made.get("duration")), (&json!("16:9"), &json!("2K"), None));
    b.store.set("higgsfield", "only-one-part-123").unwrap();
    fails(b.run(&p, &b.job(Task::TextToVideo, &[])), "ID:SECRET");
}

#[test]
fn kling_works() {
    let turns = Turns::default();
    let b = Bench::new("kling", "kling", "", move |a| match a.line().as_str() {
        "GET /tasks?task_ids=0" => Answer::json(json!({"code": 0, "message": "ok", "data": []})),
        "POST /text-to-video/kling-4.0" if a.json()["prompt"] == "broke" => Answer::json(json!({"code": 1102, "message": "Account balance not enough"})),
        "POST /text-to-video/kling-4.0" => Answer::json(json!({"code": 0, "message": "ok", "data": {"id": "k1", "status": "submitted"}})),
        // The documentation leaves open whether the list lies in "data" or in "data.result".
        "GET /tasks?task_ids=k1" => Answer::json(match turns.next() {
            0 => json!({"code": 0, "data": [{"id": "k1", "status": "processing"}]}),
            1 => json!({"code": 0, "data": {"result": [{"id": "k1", "status": "processing"}]}}),
            _ => {
                json!({"code": 0, "data": {"result": [{"id": "k1", "status": "succeeded", "outputs": [{"type": "video", "url": format!("{}/out.mp4", a.base), "watermark_url": format!("{}/w.mp4", a.base), "duration": "5"}]}]}})
            }
        }),
        "GET /out.mp4" => Answer::bytes("video/mp4", MP4),
        _ => gone(),
    });
    let p = b.quick(kling::Kling::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "The key works.");
    let made = b.works(&p, &b.job(Task::TextToVideo, &[]), "POST /text-to-video/kling-4.0", MP4).1.json();
    assert_eq!((&made["settings"], &made["prompt"]), (&json!({"duration": 5, "resolution": "1080p", "aspect_ratio": "16:9"}), &json!("A paper boat, slowly")));
    fails(b.run(&p, &Job { prompt: "broke".into(), ..b.job(Task::TextToVideo, &[]) }), "Account balance not enough (code 1102)");
}

#[test]
fn comfy_works() {
    let turns = Turns::default();
    let b = Bench::new("comfy", "comfyui", "", move |a| match a.line().as_str() {
        "GET /system_stats" => Answer::json(json!({"system": {"comfyui_version": "0.9.1"}, "devices": [{"name": "cpu"}]})),
        "GET /object_info/CheckpointLoaderSimple" => {
            Answer::json(json!({"CheckpointLoaderSimple": {"input": {"required": {"ckpt_name": [["first.safetensors", "b.safetensors"]]}}}}))
        }
        "POST /upload/image" => Answer::json(json!({"name": "in (1).png", "subfolder": "", "type": "input"})),
        "POST /prompt" => {
            let flow = &a.json()["prompt"];
            let id = if flow["9"].is_object() {
                "stuck"
            } else if flow["8"].is_object() {
                "bad"
            } else {
                "p1"
            };
            Answer::json(json!({"prompt_id": id, "number": 1, "node_errors": {}}))
        }
        "GET /history/p1" => Answer::json(match turns.next() {
            0 => json!({}),
            _ => {
                json!({"p1": {"status": {"status_str": "success", "completed": true}, "outputs": {"7": {"images": [{"filename": "vouy 1.png", "subfolder": "", "type": "output"}, {"filename": "t.png", "subfolder": "", "type": "temp"}]}}}})
            }
        }),
        "GET /history/bad" => Answer::json(
            json!({"bad": {"status": {"status_str": "error", "messages": [["execution_error", {"node_type": "KSampler", "exception_message": "Out of memory\n"}]]}, "outputs": {}}}),
        ),
        "GET /history/stuck" => Answer::json(json!({})),
        "GET /queue" => Answer::json(json!({"queue_running": [[1, "stuck", {}]], "queue_pending": []})),
        "GET /view?filename=vouy%201.png&subfolder=&type=output" => Answer::bytes("image/png", PNG),
        "POST /queue" | "POST /interrupt" => Answer::status(200),
        _ => gone(),
    });
    b.store.remove("comfyui").unwrap();
    let p = b.quick(local::Comfy::new, |p| &mut p.0);
    assert!(p.info().local);
    assert_eq!(p.check().unwrap(), "ComfyUI 0.9.1 answers. It uses cpu.");
    let made = b.works(&p, &Job { seed: Some(5), width: Some(1000), height: Some(563), ..b.job(Task::TextToImage, &[]) }, "POST /prompt", PNG).1;
    let flow = &made.json()["prompt"];
    assert_eq!(
        (&flow["1"]["inputs"]["ckpt_name"], &flow["2"]["inputs"]["text"], &flow["5"]["inputs"]["seed"]),
        (&json!("first.safetensors"), &json!("A paper boat, slowly"), &json!(5))
    );
    assert_eq!((&flow["4"]["inputs"]["width"], &flow["4"]["inputs"]["height"]), (&json!(1000), &json!(568)));
    assert!(!made.has("authorization"));

    // The user's own workflow, with a mark in the text of the user that must stay as it is.
    let own = b.dir.join("flow.json");
    std::fs::write(
        &own,
        json!({"1": {"class_type": "LoadImage", "inputs": {"image": "{{image}}", "text": "film: {{prompt}}", "length": "{{frames}}"}}}).to_string(),
    )
    .unwrap();
    b.store.set_setting("comfyui", "workflow", Some(own.to_str().unwrap())).unwrap();
    let job = Job { prompt: "say {{seed}}".into(), seconds: Some(2.0), ..b.job(Task::ImageToVideo, &["in.png"]) };
    let made = b.works(&p, &job, "POST /prompt", PNG).1;
    assert_eq!(made.json()["prompt"]["1"]["inputs"], json!({"image": "in (1).png", "text": "film: say {{seed}}", "length": 49}));
    let with = |flow: Value| Job { extra: json!({"workflow": flow}), ..b.job(Task::TextToImage, &[]) };
    fails(b.run(&p, &with(json!({"8": {"class_type": "KSampler", "inputs": {}}}))), "KSampler: Out of memory");
    let sent = b.mock.matching("POST").len();
    let extra = Job { extra: with(json!({"9": {"class_type": "Slow", "inputs": {}}})).extra, ..b.job(Task::ImageToVideo, &["in.png"]) };
    fails(b.run(&p, &extra), "has no place for a picture");
    assert_eq!(b.mock.matching("POST").len(), sent);
    fails(b.run(&p, &with(json!({"nodes": [], "links": []}))), "Export (API)");
    fails(b.run(&p, &with(json!({"a": 1}))), "no steps");
    let result = p.run(&with(json!({"9": {"class_type": "Slow", "inputs": {}}})), &b.dir.join("out"), &|_, text| text != "Making it");
    assert!(matches!(result, Err(ConnectError::Cancelled)));
    assert_eq!(b.mock.matching("POST /queue")[0].json(), json!({"delete": ["stuck"]}));
    assert_eq!(b.mock.matching("POST /interrupt").len(), 1);
}

#[test]
fn web_ui_works() {
    use base64::{Engine, prelude::BASE64_STANDARD as B64};
    let b = Bench::new("webui", "webui", "", |a| match a.line().as_str() {
        "GET /sdapi/v1/sd-models" => Answer::json(json!([{"title": "one"}])),
        "POST /sdapi/v1/txt2img" => {
            std::thread::sleep(Duration::from_millis(250));
            Answer::json(json!({"images": [B64.encode(PNG)], "info": "{}"}))
        }
        "POST /sdapi/v1/img2img" => Answer::json(json!({"images": [B64.encode(PNG)]})),
        "GET /sdapi/v1/progress?skip_current_image=true" => Answer::json(json!({"progress": 0.5})),
        "POST /sdapi/v1/interrupt" => Answer::json(json!({})),
        _ => gone(),
    });
    let p = b.quick(local::WebUi::new, |p| &mut p.0);
    assert_eq!(p.check().unwrap(), "It answers. It has 1 model.");
    let seen = std::cell::Cell::new(false);
    let job = Job { model: "one".into(), ..b.job(Task::TextToImage, &[]) };
    let made = p.run(&job, &b.dir.join("out"), &|part, _| {
        seen.set(seen.get() || (part - 0.475).abs() < 1e-9);
        true
    });
    assert_eq!(made.unwrap().len(), 1);
    assert!(seen.get(), "no progress");
    assert_eq!(b.mock.matching("POST /sdapi/v1/txt2img")[0].json()["override_settings"], json!({"sd_model_checkpoint": "one"}));
    let made = b.works(&p, &b.job(Task::ImageToImage, &["in.png"]), "POST /sdapi/v1/img2img", PNG).1.json();
    assert_eq!(made["init_images"], json!([B64.encode(PNG)]));
    let result = p.run(&job, &b.dir.join("out"), &|part, _| part < 0.4);
    assert!(matches!(result, Err(ConnectError::Cancelled)));
    assert_eq!(b.mock.matching("POST /sdapi/v1/interrupt").len(), 1);
}

/// Files that an adapter would leave out are refused before anything goes out, also by the check that comes before the question to pay.
#[test]
fn files_a_service_does_not_use_are_refused() {
    let b = Bench::new("refused", "fal", "", |_| gone());
    for (name, bytes) in [("two.png", PNG), ("three.jpg", PNG), ("four.webp", PNG), ("notes.txt", b"hello" as &[u8])] {
        std::fs::write(b.dir.join(name), bytes).unwrap();
    }
    let all = all(b.store.clone());
    for p in &all {
        let id = p.info().id;
        b.store.set(&id, KEY).unwrap();
        b.store.set_setting(&id, "base_url", Some(&b.mock.url)).unwrap();
    }
    let refused = |id: &str, task: Task, inputs: &[&str], part: &str| {
        let p = all.iter().find(|p| p.info().id == id).unwrap();
        let job = Job { model: if matches!(id, "fal" | "replicate") { "owner/model".into() } else { String::new() }, ..b.job(task, inputs) };
        let before = p.fits(&job).expect_err(part).to_string();
        assert!(before.contains(part), "{id}: \"{part}\" is not in: {before}");
        fails(b.run(&**p, &job), part);
        before
    };
    let three = ["in.png", "two.png", "three.jpg"];
    let four = ["in.png", "two.png", "three.jpg", "four.webp"];
    let text = refused("fal", Task::ImageToVideo, &three, "fal takes at most one picture, at most one video and at most one sound file");
    assert!(text.contains("with owner/model. This job has 3 pictures. Nothing was sent."), "{text}");
    let text = refused("runway", Task::ImageToVideo, &three, "Runway takes one picture for video from a picture with gen4.5. This job has 3 pictures. Nothing was sent.");
    assert!(text.ends_with("sent."), "no other task takes three pictures: {text}");
    let text = refused("runway", Task::TextToVideo, &["in.png"], "Runway takes no files for video from text with gen4.5. This job has one picture.");
    assert!(text.ends_with("The task image_to_video takes them."), "{text}");
    refused("runway", Task::ImageToVideo, &["in.png", "in.mp3"], "one picture and one sound file");
    refused("runway", Task::TextToImage, &four, "up to 3 pictures");
    refused("runway", Task::VideoToVideo, &["in.mp4", "in.png"], "takes one video");
    refused("runway", Task::Upscale, &["in.mp4", "in.mp4"], "This job has 2 videos");
    refused("runway", Task::Music, &["in.mp3"], "takes no files for music");
    refused("runway", Task::ImageToVideo, &["notes.txt"], "notes.txt is not a picture, a video or a sound file");
    refused("luma", Task::ImageToVideo, &three, "up to 2 pictures");
    refused("luma", Task::ImageToImage, &["in.png", "two.png"], "takes one picture");
    refused("luma", Task::VideoToVideo, &["in.mp4", "in.png"], "takes one video");
    refused("google", Task::TextToVideo, &["in.png"], "The task image_to_video takes them.");
    refused("google", Task::VideoToVideo, &["in.mp4", "in.mp4"], "one video");
    refused("google", Task::TextToSpeech, &["in.mp3"], "takes no files for speech");
    refused("openai", Task::ImageToImage, &["in.mp4"], "up to 16 pictures");
    refused("openai", Task::TextToSpeech, &["in.png"], "no files");
    refused("openai", Task::Chat, &["in.png"], "no files");
    refused("elevenlabs", Task::ImageToVideo, &three, "up to 2 pictures");
    refused("elevenlabs", Task::ImageToImage, &["in.mp4"], "up to 14 pictures");
    refused("elevenlabs", Task::TextToImage, &["in.png"], "The task image_to_image takes them.");
    refused("fish-audio", Task::TextToSpeech, &["in.mp3"], "no files");
    refused("elevenlabs", Task::LipSync, &["in.mp4", "in.mp3", "in.mp3"], "one video and one sound file");
    refused("elevenlabs", Task::TextToSpeech, &["in.mp3"], "no files");
    refused("stability", Task::TextToImage, &["in.png"], "The task image_to_image takes them.");
    refused("stability", Task::ImageToImage, &["in.png", "two.png"], "takes one picture");
    refused("higgsfield", Task::ImageToVideo, &three, "up to 2 pictures");
    refused("kling", Task::TextToVideo, &["in.png"], "Kling takes no files");
    refused("webui", Task::ImageToImage, &["in.png", "two.png"], "takes one picture");
    refused("comfyui", Task::ImageToVideo, &["in.png", "two.png"], "at most one picture");
    refused("anthropic", Task::Chat, &["in.png"], "no files");
    refused("replicate", Task::ImageToVideo, &["notes.txt"], "notes.txt is not a picture");
    // Needed, but not there.
    refused("runway", Task::ImageToVideo, &[], "Add a picture");
    refused("elevenlabs", Task::LipSync, &["in.mp4"], "Add a sound file");
    assert_eq!(b.mock.asked().len(), 0, "nothing may reach a service");
}

/// The adapters as the app gets them: nothing leaves for a voice or a face that nobody allowed.
#[test]
fn nothing_copied_leaves_without_a_yes() {
    let b = Bench::new("copied", "fal", "", |a| match a.line().as_str() {
        "GET /v2/voices?page_size=100" => Answer::json(json!({"voices": [{"voice_id": "v1", "name": "Maria", "category": "cloned"}]})),
        FISH_VOICES => Answer::json(json!({"has_more": false, "items": [{"_id": "f1", "title": "Maria", "type": "tts"}]})),
        "POST /audio/speech" => Answer::bytes("audio/wav", *b"RIFF1234WAVEfmt "),
        _ => gone(),
    });
    let all = all(b.store.clone());
    for p in &all {
        let id = p.info().id;
        b.store.set(&id, KEY).unwrap();
        b.store.set_setting(&id, "base_url", Some(&b.mock.url)).unwrap();
    }
    std::fs::write(b.dir.join("flow.json"), json!({"1": {"class_type": "ReActorFaceSwap", "inputs": {}}}).to_string()).unwrap();
    let on = |id: &str| all.iter().find(|p| p.info().id == id).unwrap().clone();
    let speak = |voice: &str, extra: Value| Job { voice: voice.into(), extra, ..b.job(Task::TextToSpeech, &[]) };
    let model = |task, model: &str, inputs: &[&str], extra: Value| Job { model: model.into(), extra, ..b.job(task, inputs) };
    let none = Value::Null;
    let cases = [
        ("openai", speak("voice_123", none.clone())),
        ("openai", speak("Maria", none.clone())),
        ("openai", speak("marin", json!({"voice": {"id": "voice_123"}}))),
        ("openai", speak("", json!({"VOICE ": "x"}))),
        ("runway", speak("3f2b-11", none.clone())),
        ("runway", speak("Maria", none.clone())),
        ("runway", speak("Maya", json!({"voice": {"type": "custom", "id": "x"}}))),
        ("google", speak("Maria", none.clone())),
        ("google", speak("Kore", json!({"generation_config": {"speech_config": {"voice": "x"}}}))),
        ("elevenlabs", speak("Maria", none.clone())),
        ("elevenlabs", speak("v1", none.clone())),
        ("elevenlabs", speak("21m00Tcm4TlvDq8ikWAM", none.clone())),
        ("elevenlabs", b.job(Task::LipSync, &["in.mp4", "in.mp3"])),
        ("fish-audio", speak("Maria", none.clone())),
        ("fish-audio", speak("f1", none.clone())),
        ("fish-audio", speak("0123456789abcdef0123456789ABCDEF", none.clone())),
        ("fish-audio", speak("", json!({"reference_id": "f1"}))),
        ("fish-audio", speak("", json!({"references": [{"audio": "UklGRg==", "text": "a"}]}))),
        ("fish-audio", speak("", json!({"prosody": {"speed": "x"}}))),
        ("fal", model(Task::TextToSpeech, "a/b", &[], none.clone())),
        ("fal", model(Task::Music, "a/f5-tts", &[], none.clone())),
        ("fal", model(Task::Music, "a/b", &["in.mp3"], none.clone())),
        ("fal", model(Task::Music, "a/b", &[], json!({"ref_audio_url": "https://x.example/1"}))),
        ("fal", model(Task::TextToVideo, "a/b", &[], json!({"input": {"speaker": "x"}}))),
        ("replicate", model(Task::TextToSpeech, "a/b", &[], none.clone())),
        ("replicate", model(Task::ImageToVideo, "a/sadtalker", &["in.png"], none.clone())),
        ("higgsfield", model(Task::ImageToVideo, "a/speak/v2", &["in.png"], none.clone())),
        ("kling", model(Task::TextToVideo, "", &[], json!({"voice_list": [{"voice_id": "x"}]}))),
        ("comfyui", model(Task::ImageToImage, "", &["in.png"], json!({"workflow": b.dir.join("flow.json")}))),
    ];
    for (id, job) in &cases {
        let p = on(id);
        let needs = p.copies(job).unwrap_or_else(|e| panic!("{id} {job:?}: {e}")).needs;
        assert!(!needs.is_empty(), "{id} {job:?}");
        let e = b.run(&*p, job).expect_err(id);
        assert!(matches!(e, ConnectError::Refused(_)), "{id} {job:?}: {e}");
        assert!(e.to_string().contains("need a recorded yes") && e.to_string().contains("nothing was sent"), "{e}");
        // A yes for another voice is none for this one.
        let other = Copied { id: "somebody".into(), ..needs[0].clone() };
        assert!(matches!(p.run_allowed(job, &[other], &b.dir.join("out"), &|_, _| true), Err(ConnectError::Refused(_))));
    }
    let sent: Vec<String> = b.mock.asked().iter().map(Asked::line).filter(|l| l != "GET /v2/voices?page_size=100" && l != FISH_VOICES).collect();
    assert!(sent.is_empty(), "{sent:?}");
    // The same way is open for a stock voice, and for the one voice that was allowed.
    let p = on("openai");
    b.run(&*p, &speak(" Marin", none.clone())).unwrap();
    let copied = speak("voice_123", none);
    p.run_allowed(&copied, &p.copies(&copied).unwrap().needs, &b.dir.join("out"), &|_, _| true).unwrap();
    let voices: Vec<Value> = b.mock.matching("POST /audio/speech").iter().map(|a| a.json()["voice"].clone()).collect();
    assert_eq!(voices, [json!("marin"), json!({"id": "voice_123"})]);
    // What cannot be judged is said.
    assert!(on("fal").copies(&model(Task::TextToImage, "a/b", &[], Value::Null)).unwrap().unseen);
    assert!(!on("runway").copies(&b.job(Task::TextToVideo, &[])).unwrap().unseen);
}

#[test]
fn all_say_what_they_are() {
    let store = Arc::new(Store::open_with_key_file(folder("all").join("keys")));
    let all = all(store);
    let mut ids: Vec<String> = all.iter().map(|p| p.info().id).collect();
    assert_eq!(ids.len(), 18);
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 18);
    for p in &all {
        let info = p.info();
        assert!(!info.tested_live && !info.tasks.is_empty() && !info.about.is_empty() && !info.pricing.is_empty(), "{info:?}");
        assert!(info.local || info.id == "compatible" || info.key_url.starts_with("https://"));
        assert!(!info.pricing.contains(['$', '\u{20ac}']), "prices were never checked");
        if !info.local && !matches!(info.id.as_str(), "compatible" | "vouy") {
            // Without a key there is no request at all, and never a yes.
            assert!(p.check().unwrap_err().to_string().contains("needs a key"), "{}", info.id);
        }
    }
}
