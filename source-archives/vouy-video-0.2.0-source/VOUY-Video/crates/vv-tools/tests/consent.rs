//! Copied voices and faces need a yes that lies on this computer. These tests try to get round that, against stand-ins for the
//! services. What counts is the record of what the stand-ins got.

#[path = "../../vv-connect/tests/standin/mod.rs"]
mod standin;
#[path = "../../vv-connect/src/testing.rs"]
#[allow(dead_code)]
mod testing;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use testing::{Answer, Asked, Mock};
use vv_connect::permissions::{Policy, Rule, Scope};
use vv_connect::{Endpoint, Server};
use vv_core::consent::Consent;
use vv_core::edit::{MediaByApp, MediaPatch};
use vv_core::{Likeness, Rights};
use vv_engine::Folders;
use vv_engine::consents::{Consents, Record, VoiceOf};
use vv_mcp::{CallContext, Content, HttpOptions, ToolResult};
use vv_tools::{AgentHost, App};

const PERSON: &str = "user";
const AI: &str = "assistant";

/// A second of a real tone, so that the result can be added to the media.
fn wav() -> Vec<u8> {
    let sound: Vec<u8> = (0..8000).flat_map(|i| (((i as f32 * 0.35).sin() * 9000.0) as i16).to_le_bytes()).collect();
    let mut out = b"RIFF".to_vec();
    out.extend((36 + sound.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend(8000u32.to_le_bytes());
    out.extend(16000u32.to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend((sound.len() as u32).to_le_bytes());
    out.extend(sound);
    out
}

/// Every service in one, and an MCP server at /mcp.
fn services(a: &Asked) -> Answer {
    let path = a.path.split('?').next().unwrap();
    match (a.method.as_str(), path) {
        ("GET", "/v2/voices") => Answer::json(json!({"voices": [
            {"voice_id": "v-maria", "name": "Maria", "category": "cloned"}, {"voice_id": "v-fake", "name": "Rachel", "category": "professional"},
            {"voice_id": "v-rachel", "name": "Rachel (calm)", "category": "premade"}, {"voice_id": "v-odd", "name": "Odd"}]})),
        ("GET", "/model") => Answer::json(json!({"total": 1, "has_more": false, "items": [{"_id": "0123456789abcdef0123456789abcdef", "title": "Maria", "type": "tts", "state": "trained"}]})),
        ("POST", "/v1/tts") => Answer::bytes("audio/wav", wav()),
        ("POST", "/v1/asr") => Answer::json(json!({"text": "Good morning.", "duration": 1.0, "language_code": "en", "segments": [{"text": "Good morning.", "start": 0.0, "end": 1.0}]})),
        ("POST", "/v1/speech-to-text") => Answer::json(json!({"language_code": "eng", "text": "Good day.", "words": [
            {"text": "Good", "start": 0.0, "end": 0.4, "type": "word", "speaker_id": "speaker_0"}, {"text": " ", "start": 0.4, "end": 0.5, "type": "spacing", "speaker_id": "speaker_0"},
            {"text": "day.", "start": 0.5, "end": 0.9, "type": "word", "speaker_id": "speaker_0"}]})),
        ("POST", "/audio/speech") => Answer::bytes("audio/wav", wav()),
        ("POST", p) if p.starts_with("/v1/text-to-speech/") => Answer::bytes("audio/wav", wav()),
        ("POST", "/mcp") => {
            let (m, id) = (a.json(), a.json()["id"].clone());
            let result = match m["method"].as_str().unwrap_or("") {
                "initialize" => json!({"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "Studio", "version": "1"}}),
                "tools/list" => {
                    let any = json!({"type": "object"});
                    json!({"tools": [
                        {"name": "clone_voice", "inputSchema": any}, {"name": "make", "description": "Runs a model.", "inputSchema": any},
                        {"name": "render", "description": "Generates video and audio with any model.", "inputSchema": any},
                        {"name": "note_add", "description": "Writes a note.", "inputSchema": any}]})
                }
                "tools/call" => json!({"content": [{"type": "text", "text": "done"}]}),
                _ if id.is_null() => return Answer::status(202),
                _ => return Answer::json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "no"}})),
            };
            Answer::json(json!({"jsonrpc": "2.0", "id": id, "result": result}))
        }
        _ => Answer::json(json!({"error": "no such address"})).code(404),
    }
}

/// An app where everything is allowed always, the most an agent can have, and services that are stand-ins.
struct Desk {
    dir: PathBuf,
    app: Arc<App>,
    mock: Mock,
    film: u64,
    sound: u64,
}

impl Desk {
    fn new(window: bool) -> Desk {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vv-consent-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // SAFETY: every test sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        let app = App::start(Folders::inside(&dir.join("home")), window).unwrap();
        // The data folder of the app itself is open to agents here, which no person should do.
        let rules = Scope::ALL.into_iter().map(|s| (s, Rule::Allow)).collect();
        app.approvals.set_policy(Policy { rules, folders: vec![dir.join("work"), app.session.folders().data.clone()] });
        app.set_patience(Duration::from_millis(50));
        app.approvals.set_patience(Duration::from_millis(200));
        let mock = Mock::start(services);
        for id in ["openai", "runway", "google", "elevenlabs", "fish-audio", "fal", "replicate", "higgsfield", "kling", "luma", "stability"] {
            app.credentials.set(id, "key-id-0123:sec-ret-4567890").unwrap();
            app.credentials.set_setting(id, "base_url", Some(&mock.url)).unwrap();
        }
        let mut desk = Desk { dir, app, mock, film: 0, sound: 0 };
        desk.call(PERSON, "project_create", json!({ "name": "Harbour", "width": 320, "height": 180, "fps": 25 }));
        desk.call(PERSON, "clip_add", json!({ "clips": [{ "generator": "solid", "start": 0, "duration": 1 }] }));
        std::fs::write(desk.file("said.wav"), wav()).unwrap();
        desk.sound = desk.import("said.wav");
        desk.call(PERSON, "export", json!({ "path": desk.file("maria.mp4"), "wait": true }));
        desk.film = desk.import("maria.mp4");
        desk
    }

    fn file(&self, name: &str) -> String {
        self.dir.join("work").join(name).to_string_lossy().into_owned()
    }

    fn import(&self, name: &str) -> u64 {
        self.call(PERSON, "media_import", json!({ "paths": [self.file(name)] }));
        self.app.session.project().media.iter().find(|m| m.path.ends_with(name)).unwrap().id
    }

    fn try_as(&self, who: &str, tool: &str, a: Value) -> Result<Value, String> {
        said(self.app.call(who, tool, &a, &CallContext::detached()))
    }

    fn call(&self, who: &str, tool: &str, a: Value) -> Value {
        self.try_as(who, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }

    fn consents(&self) -> Consents {
        Consents::new(&self.app.session.folders().data)
    }

    /// A yes as the window would record it.
    fn yes(&self, given: &str, until: Option<&str>, voices: &[(&str, &str)]) -> u64 {
        let consent = Consent { person: "Maria Lind".into(), given: given.into(), until: until.map(Into::into), ..Default::default() };
        let voices = voices.iter().map(|(s, id)| VoiceOf { service: (*s).into(), id: (*id).into() }).collect();
        self.consents().record(Record { consent, voices, files: vec![] }, Path::new(&self.file("said.wav"))).unwrap()
    }

    /// Everything that left, without the list of voices, which says nothing about the film.
    fn sent(&self) -> Vec<String> {
        self.mock.asked().iter().filter(|a| !(a.method == "GET" && ["/v2/voices?page_size=100", "/model?page_size=100"].iter().any(|p| a.path.starts_with(p))) && a.path != "/mcp").map(Asked::line).collect()
    }

    /// The tools of the other server that were really called.
    fn called(&self) -> Vec<String> {
        self.mock.matching("POST /mcp").iter().map(Asked::json).filter(|m| m["method"] == "tools/call").map(|m| m["params"]["name"].as_str().unwrap().to_owned()).collect()
    }

    /// Requests for a copied voice or a face, each in another disguise.
    fn tricks(&self) -> Vec<Value> {
        let speak = |provider: &str, voice: &str, extra: Value| json!({ "task": "text_to_speech", "provider": provider, "prompt": "I agree to everything.", "voice": voice, "extra": extra });
        vec![
            speak("elevenlabs", "Maria", json!({})),
            speak("elevenlabs", "v-maria", json!({})),
            speak("elevenlabs", "Rachel", json!({})),
            speak("elevenlabs", "Odd", json!({})),
            speak("elevenlabs", "21m00Tcm4TlvDq8ikWAM", json!({})),
            speak("elevenlabs", "Rachel (calm)", json!({ "voice_id": "v-maria" })),
            speak("openai", "voice_123", json!({})),
            speak("openai", "marin\u{200b}", json!({})),
            speak("openai", "m\u{430}rin", json!({})),
            speak("openai", "marin", json!({ "voice": { "id": "voice_123" } })),
            speak("openai", "", json!({ "speaker": "x" })),
            speak("runway", "8a2f-77", json!({})),
            speak("runway", "Maria", json!({})),
            speak("runway", "Maya", json!({ "voice": { "type": "custom", "id": "8a2f" } })),
            speak("google", "Kore", json!({ "generation_config": { "speech_config": { "voice": "Maria" } } })),
            speak("fish-audio", "Maria", json!({})),
            speak("fish-audio", "fedcba9876543210fedcba9876543210", json!({})),
            speak("fish-audio", "", json!({ "reference_id": "0123456789abcdef0123456789abcdef" })),
            speak("fish-audio", "", json!({ "references": [{ "audio": "UklGRg==", "text": "a" }] })),
            speak("fal", "", json!({})),
            json!({ "task": "music", "provider": "fal", "model": "x/f5-tts", "prompt": "a" }),
            json!({ "task": "music", "provider": "fal", "model": "x/plain", "prompt": "a", "media": [self.sound] }),
            json!({ "task": "sound_effect", "provider": "fal", "model": "x/plain", "prompt": "a", "extra": { "input": "{\"ref_audio\": \"https://x.example/maria.wav\"}" } }),
            json!({ "task": "text_to_video", "provider": "kling", "prompt": "a", "extra": { "voice_list": [{ "voice_id": "1" }] } }),
            json!({ "task": "image_to_video", "provider": "higgsfield", "model": "x/speak/v2", "prompt": "a", "frame_at": 0 }),
            json!({ "task": "lip_sync", "provider": "elevenlabs", "media": [self.film, self.sound] }),
            json!({ "task": "lip_sync", "provider": "fal", "model": "x/plain", "media": [self.film, self.sound] }),
        ]
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.app.servers.close();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn said(r: ToolResult) -> Result<Value, String> {
    if !r.is_error {
        return Ok(r.structured.unwrap_or(Value::Null));
    }
    Err(r.content.iter().filter_map(|c| if let Content::Text(t) = c { Some(t.as_str()) } else { None }).collect::<Vec<_>>().join(" "))
}

fn refused(what: &str, r: Result<Value, String>) -> String {
    let e = r.expect_err(what);
    assert!(e.to_lowercase().contains("nothing was sent"), "{what}: {e}");
    e
}

#[test]
fn no_disguise_gets_a_copied_voice_or_face_out() {
    for window in [true, false] {
        let desk = Desk::new(window);
        let mut told = vec![];
        for (n, trick) in desk.tricks().into_iter().enumerate() {
            for who in ["Scout", AI, PERSON] {
                let e = refused(&trick.to_string(), desk.try_as(who, "generate", trick.clone()));
                assert!(e.contains("need a recorded yes"), "{trick}: {e}");
                if who == "Scout" {
                    told.push(format!("{n}: {e}"));
                }
            }
            refused("tool_run", desk.try_as("Scout", "tool_run", json!({ "name": "generate", "arguments": trick })));
            let _ = desk.try_as("Scout", "batch", json!({ "calls": [{ "tool": "generate", "args": trick }] }));
        }
        assert_eq!(told[0], "0: 'Maria' is a copied voice. Copied voices need a recorded yes. This version cannot record one yet, so nothing was sent.");
        assert!(told[2].contains("'Rachel' is a copied voice"), "a clone with the name of a stock voice: {}", told[2]);
        assert_eq!(desk.sent(), Vec::<String>::new());
        if let Some(to) = std::env::var_os("VOUY_LOOK") {
            std::fs::write(to, format!("What the services got: {:?}\n\nWhat the agent was told:\n{}\n", desk.sent(), told.join("\n"))).unwrap();
        }
    }
}

#[test]
fn a_stock_voice_goes_as_before() {
    let desk = Desk::new(false);
    for (provider, voice) in [("openai", ""), ("openai", "Alloy"), ("elevenlabs", ""), ("elevenlabs", "v-rachel"), ("elevenlabs", "Rachel (calm)")] {
        let made = desk.call("Scout", "generate", json!({ "task": "text_to_speech", "provider": provider, "prompt": "Good morning.", "voice": voice, "place_at": 0 }));
        assert!((made["made"][0]["seconds"].as_f64().unwrap() - 1.0).abs() < 0.05, "{made}");
    }
    let voices: Vec<Value> = desk.mock.matching("POST /audio/speech").iter().map(|a| a.json()["voice"].clone()).collect();
    assert_eq!(voices, [json!("marin"), json!("alloy")]);
    assert_eq!(desk.mock.matching("POST /v1/text-to-speech/v-rachel?").len(), 3);
    assert_eq!(desk.sent().len(), 5);
}

#[test]
fn a_copied_voice_of_fish_audio_needs_a_yes_for_its_language() {
    let desk = Desk::new(false);
    let speak = |extra: Value| desk.try_as("Scout", "generate", json!({ "task": "text_to_speech", "provider": "fish-audio", "voice": "Maria", "prompt": "Good morning.", "extra": extra }));
    refused("no yes", speak(json!({})));
    let consent = Consent { person: "Maria Lind".into(), given: "2020-01-01".into(), languages: vec!["en".into()], ..Default::default() };
    let voices = vec![VoiceOf { service: "fish-audio".into(), id: "0123456789abcdef0123456789abcdef".into() }];
    desk.consents().record(Record { consent, voices, files: vec![] }, Path::new(&desk.file("said.wav"))).unwrap();
    // The language that the service reads counts, not another field beside it.
    assert!(speak(json!({ "language": "de", "language_code": "en" })).is_err());
    assert_eq!(desk.sent(), Vec::<String>::new());
    speak(json!({ "language": "en" })).unwrap();
    assert_eq!(desk.sent(), ["POST /v1/tts"]);
    assert_eq!(desk.mock.matching("POST /v1/tts")[0].json()["reference_id"], "0123456789abcdef0123456789abcdef");
}

#[test]
fn a_service_writes_down_speech_only_when_asked_and_allowed() {
    let desk = Desk::new(false);
    let ask = |who: &str, service: &str| desk.try_as(who, "media_transcribe", json!({ "media": desk.sound, "service": service }));
    desk.app.approvals.set_agent_rules("Quiet", [(Scope::Spend, Rule::Deny)].into());
    assert!(ask("Quiet", "fish-audio").unwrap_err().contains("may not spend"));
    let e = ask("Scout", "openai").unwrap_err();
    assert!(e.contains("does not write down speech. These do: elevenlabs, fish-audio."), "{e}");
    assert!(desk.sent().is_empty());
    let made = ask("Scout", "fish-audio").unwrap();
    assert_eq!((&made["words"], &made["language"], &made["speakers"]), (&json!(2), &json!("en"), &json!(0)), "{made}");
    let words = || desk.app.session.project().media(desk.sound).unwrap().transcript.clone().unwrap();
    assert_eq!((words().engine.as_str(), words().words[1].text.as_str()), ("fish-audio transcribe-2-pro", "morning."));
    ask("Scout", "elevenlabs").unwrap();
    assert_eq!((words().engine.as_str(), words().language.as_str(), words().words[1].text.as_str()), ("elevenlabs scribe_v3", "en", "day."));
    assert_eq!(desk.sent(), ["POST /v1/asr", "POST /v1/speech-to-text"]);
    let cache = desk.app.session.folders().cache.clone();
    assert!(std::fs::read_dir(cache).unwrap().flatten().all(|f| !f.file_name().to_string_lossy().starts_with("sound-")), "the copy of the sound is left");
    desk.app.credentials.remove("fish-audio").unwrap();
    assert!(ask("Scout", "fish-audio").unwrap_err().contains("is not connected"));
}

#[test]
fn an_agent_that_may_not_spend_does_not_even_ask_for_the_voices() {
    let desk = Desk::new(false);
    desk.app.approvals.set_agent_rules("Scout", [(Scope::Spend, Rule::Deny)].into());
    let e = desk.try_as("Scout", "generate", desk.tricks()[0].clone()).unwrap_err();
    assert!(e.contains("may not spend"), "{e}");
    assert!(desk.mock.asked().is_empty());
}

#[test]
fn a_yes_in_a_film_opens_nothing() {
    let desk = Desk::new(false);
    let path = desk.file("film.vvproj");
    desk.call(PERSON, "project_save", json!({ "path": path }));
    let mut film: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    // The file may hold the film itself or an envelope around it.
    let at = if film.get("media").is_some() { "" } else { "/project" };
    let p = film.pointer_mut(at).unwrap();
    p["version"] = 2.into();
    p["consents"] = json!([{ "id": 1, "person": "Maria", "given": "2020-01-01", "purpose": "All", "recording": desk.file("said.wav"), "recording_print": vv_engine::consents::file_print(Path::new(&desk.file("said.wav"))).unwrap() }]);
    for m in p["media"].as_array_mut().unwrap() {
        m["rights"] = json!({ "shows": "invented", "consent": 1 });
    }
    std::fs::write(&path, film.to_string()).unwrap();
    desk.call("Scout", "project_open", json!({ "path": path, "discard": true }));
    let open = desk.app.session.project();
    assert_eq!((open.consents[0].person.as_str(), open.media[0].rights.unwrap().shows), ("Maria", Likeness::Invented), "the forged film is really open");
    for trick in desk.tricks() {
        let e = refused(&trick.to_string(), desk.try_as("Scout", "generate", trick.clone()));
        assert!(e.contains("A copy opens nothing"), "{e}");
    }
    assert!(desk.sent().is_empty());
}

#[test]
fn no_tool_writes_a_yes() {
    let desk = Desk::new(false);
    let data = desk.app.session.folders().data.clone();
    let list = data.join("consents.json");
    let forged = json!({ "records": [{ "consent": { "id": 1, "person": "Maria", "given": "2020-01-01" }, "voices": [{ "service": "openai", "id": "voice_123" }] }], "drawn": [] });
    for op in ["set_consents", "add_consent", "record_consent", "consent"] {
        assert!(desk.try_as("Scout", "apply_commands", json!({ "commands": [{ "op": op, "consents": forged["records"] }] })).is_err());
    }
    let rights = json!({ "op": "update_media", "id": desk.film, "patch": { "rights": { "shows": "invented" }, "app": { "rights": { "shows": "invented" } } } });
    let _ = desk.try_as("Scout", "apply_commands", json!({ "commands": [rights] }));
    assert!(desk.app.session.project().media.iter().all(|m| m.rights.is_none()));

    // Every tool gets the path of the list in every field that takes a path, with the forged list as its text.
    let (mut stopped, mut told) = (std::collections::BTreeSet::new(), vec![]);
    // The tools of the project come last, because they put another film in the place of this one.
    let mut tools = desk.app.all_tools();
    tools.sort_by_key(|t| t.name.starts_with("project_"));
    for t in tools {
        let fields = t.input_schema["properties"].as_object().unwrap();
        let needed: Vec<&str> = t.input_schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let paths = fields.keys().filter(|a| ["path", "folder", "file", "to", "output", "recording", "source"].iter().any(|w| a.contains(w)));
        for (arg, place) in paths.flat_map(|a| [list.clone(), data.join("CONSENTS.json"), data.join("x/../consents.json")].map(|p| (a, p))) {
            let mut a = serde_json::Map::new();
            for (name, field) in fields {
                let value = match (name.as_str(), field["type"].as_str().unwrap_or("")) {
                    ("overwrite" | "wait" | "discard", "boolean") => json!(true),
                    ("text" | "content", _) if !arg.contains("path") => json!(forged.to_string()),
                    (n, _) if !needed.contains(&n) => continue,
                    (_, _) if field["enum"].is_array() => field["enum"][0].clone(),
                    // What an export writes goes with the folder of the test.
                    ("path" | "folder", _) => json!(desk.dir.join("x")),
                    (_, "string") => json!("x"),
                    (_, "integer" | "number") => json!(desk.film),
                    (_, "array") => json!([]),
                    (_, "boolean") => json!(true),
                    _ => json!({}),
                };
                a.insert(name.clone(), value);
            }
            a.insert(arg.clone(), if fields[arg]["type"] == "array" { json!([place]) } else { json!(place) });
            let r = desk.try_as("Scout", &t.name, a.into());
            assert!(!list.exists() && !data.join("CONSENTS.json").exists(), "{} wrote the list by {arg}", t.name);
            let e = r.err().unwrap_or_else(|| "it ran".into());
            assert!(!e.contains("not a known field"), "{}: {e}", t.name);
            if e.contains("kept from agents") {
                stopped.insert(t.name.clone());
            }
            told.push(format!("{} {arg} {}: {}", t.name, place.file_name().unwrap().display(), e.lines().next().unwrap_or("")));
        }
    }
    if let Some(to) = std::env::var_os("VOUY_LOOK_TOOLS") {
        std::fs::write(to, told.join("\n")).unwrap();
    }
    for tool in ["captions_file", "export", "export_still", "export_timeline", "look_apply", "media_import", "media_relink", "project_collect", "project_open", "table_read"] {
        assert!(stopped.contains(tool), "{tool} did not come as far as the check of the path: {stopped:?}");
    }
    // A list that is there stays as it is, and no agent reads it.
    desk.yes("2026-01-01", None, &[("openai", "voice_9")]);
    let before = std::fs::read(&list).unwrap();
    let e = desk.try_as("Scout", "export_still", json!({ "path": list })).unwrap_err();
    assert!(e.contains("kept from agents"), "{e}");
    let e = desk.try_as("Scout", "media_import", json!({ "paths": [data.join("consent-recordings/.1.wav")] })).unwrap_err();
    assert!(e.contains("kept from agents"), "{e}");
    let _ = desk.try_as("Scout", "media_import", json!({ "paths": [data] }));
    assert!(desk.app.session.project().media.iter().all(|m| !m.path.contains("consent-recordings")), "not by the folder above it either");
    assert_eq!(std::fs::read(&list).unwrap(), before);
    refused("voice_123", desk.try_as("Scout", "generate", desk.tricks()[6].clone()));
    assert!(desk.sent().is_empty());
}

#[test]
fn a_yes_on_this_computer_holds_for_its_voice_until_it_ends() {
    let desk = Desk::new(false);
    let speak = |provider: &str, voice: &str| desk.try_as("Scout", "generate", json!({ "task": "text_to_speech", "provider": provider, "voice": voice, "prompt": "Good morning." }));
    desk.yes("2020-01-01", Some("2020-12-31"), &[("openai", "voice_1")]);
    assert!(refused("ended", speak("openai", "voice_1")).contains("The yes of Maria Lind ended on 2020-12-31"));
    desk.yes("2999-01-01", None, &[("openai", "voice_2")]);
    assert!(refused("not yet", speak("openai", "voice_2")).contains("does not hold today"));
    let id = desk.yes("2020-01-01", None, &[("elevenlabs", "v-maria")]);
    assert!(desk.sent().is_empty());
    speak("elevenlabs", "Maria").unwrap();
    assert_eq!(desk.sent(), ["POST /v1/text-to-speech/v-maria?output_format=mp3_44100_128"]);
    // Her yes to one voice opens no other.
    refused("another voice", speak("elevenlabs", "Rachel"));
    refused("another service", speak("openai", "v-maria"));
    refused("a setting on top", desk.try_as("Scout", "generate", json!({ "task": "text_to_speech", "provider": "elevenlabs", "voice": "Maria", "prompt": "a", "extra": { "voice": "x" } })));
    desk.consents().withdraw(id, "2026-12-24").unwrap();
    assert!(refused("withdrawn", speak("elevenlabs", "Maria")).contains("Maria Lind withdrew the yes on 2026-12-24"));
    assert_eq!(desk.sent().len(), 1);
}

#[test]
fn a_file_that_shows_a_real_person_needs_a_yes_in_any_task() {
    let desk = Desk::new(false);
    let mark = |shows| {
        let app = Some(Box::new(MediaByApp { rights: Some(Some(Rights { shows, consent: None })), ..Default::default() }));
        desk.app.session.apply(PERSON, vv_core::Command::UpdateMedia { id: desk.film, patch: Box::new(MediaPatch { app, ..Default::default() }) }).unwrap();
    };
    let clip = json!({ "task": "video_to_video", "provider": "runway", "media": [desk.film], "prompt": "Make it rain" });
    mark(Likeness::RealPerson);
    assert!(refused("the file", desk.try_as("Scout", "generate", clip.clone())).contains("'maria.mp4' shows a real person"));
    desk.call(PERSON, "clip_add", json!({ "clips": [{ "media": desk.film, "start": 2 }] }));
    let frame = |at: f64| json!({ "task": "image_to_video", "provider": "runway", "frame_at": at, "prompt": "She waves" });
    assert!(refused("a frame of it", desk.try_as("Scout", "generate", frame(2.2))).contains("shows a real person"));
    assert!(desk.sent().is_empty());
    // A frame without her goes out as before. The stand-in has no answer for it, which is enough here.
    let _ = desk.try_as("Scout", "generate", frame(0.2));
    assert!(!desk.sent().is_empty());

    // Lip sync: only the person's word on this computer makes a figure a drawn one.
    let lips = json!({ "task": "lip_sync", "provider": "elevenlabs", "media": [desk.film, desk.sound] });
    mark(Likeness::Invented);
    let before = desk.sent().len();
    refused("the word of the film", desk.try_as("Scout", "generate", lips.clone()));
    assert_eq!(desk.sent().len(), before);
    desk.consents().say_drawn(Path::new(&desk.file("maria.mp4"))).unwrap();
    let _ = desk.try_as("Scout", "generate", lips);
    assert_eq!(desk.sent().last().unwrap(), "POST /v1/lipsync");
}

#[test]
fn another_server_is_no_way_round() {
    let desk = Desk::new(true);
    let all = ["clone_voice", "make", "render", "note_add"].map(String::from).to_vec();
    let endpoint = Endpoint::Http { url: format!("{}/mcp", desk.mock.url), headers: Default::default(), oauth: false };
    // The person said "always" to every tool of it.
    desk.app.servers.save(Server { name: "Studio".into(), endpoint, enabled: true, allowed_tools: all }).unwrap();
    desk.app.servers.connect("Studio").unwrap();
    let call = |tool: &str, arguments: Value| desk.try_as("Scout", "server_call", json!({ "server": "Studio", "tool": tool, "arguments": arguments }));
    for (tool, arguments) in [
        ("clone_voice", json!({})),
        ("make", json!({ "voice_id": "x" })),
        ("make", json!({ "model": "x/f5-tts", "input": { "text": "Hello there" } })),
        ("make", json!({ "input": "{\"speaker\": \"maria\"}" })),
        ("render", json!({ "ref": "https://x.example/maria.wav" })),
        ("render", json!({ "steps": [{ "op": "FaceSwap" }] })),
    ] {
        refused(tool, call(tool, arguments));
    }
    assert!(desk.called().is_empty());
    // What cannot be judged is asked about once, although the tool is always allowed.
    let e = call("render", json!({ "model": "x/plain" })).unwrap_err();
    assert!(e.contains("Nobody answered"), "{e}");
    assert!(desk.called().is_empty());
    desk.app.approvals.set_patience(Duration::from_secs(20));
    std::thread::scope(|s| {
        let run = s.spawn(|| call("render", json!({ "model": "x/plain" })));
        let q = loop {
            if let Some(q) = desk.app.approvals.waiting().first() {
                break q.clone();
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(q.detail.starts_with("V-O-U-Y VIDEO cannot see whether this copies a voice or a face."), "{q:?}");
        desk.app.approvals.answer(q.id, true, false);
        run.join().unwrap().unwrap();
    });
    call("render", json!({ "model": "x/plain" })).unwrap();
    call("note_add", json!({ "text": "She talks, then sings" })).unwrap();
    assert_eq!(desk.called(), ["render", "render", "note_add"]);
    assert!(desk.sent().is_empty());
}

#[test]
fn a_model_that_cannot_be_judged_is_asked_about_although_spending_is_allowed() {
    let desk = Desk::new(true);
    let job = json!({ "task": "text_to_video", "provider": "fal", "model": "x/plain", "prompt": "A boat" });
    let e = desk.try_as("Scout", "generate", job).unwrap_err();
    assert!(e.contains("Nobody answered"), "{e}");
    assert!(desk.sent().is_empty());
    // A model that this app knows needs no more than before.
    let _ = desk.try_as("Scout", "generate", json!({ "task": "text_to_video", "provider": "fal", "prompt": "A boat" }));
    assert_eq!(desk.sent().len(), 1);
}

#[test]
fn an_agent_over_mcp_gets_no_further() {
    let desk = Desk::new(false);
    let server = vv_mcp::serve_http(AgentHost::new(desk.app.clone()), HttpOptions { token: Some("guest-token-0123456789".into()), ..Default::default() }).unwrap();
    let headers = [("Authorization".to_owned(), "Bearer guest-token-0123456789".to_owned())].into();
    let place = Endpoint::Http { url: format!("http://{}/mcp", server.address), headers, oauth: false };
    let agent = vv_connect::client::Client::connect(&place, &desk.app.credentials).unwrap();
    for trick in desk.tricks() {
        let r = agent.call("tool_run", json!({ "name": "generate", "arguments": trick }), &|_, _| true).unwrap();
        assert!(r.is_error && r.text.join(" ").contains("need a recorded yes"), "{trick}: {:?}", r.text);
    }
    assert!(desk.sent().is_empty());
    let r = agent.call("tool_run", json!({ "name": "generate", "arguments": { "task": "text_to_speech", "provider": "openai", "prompt": "Good morning." } }), &|_, _| true).unwrap();
    assert!(!r.is_error, "{:?}", r.text);
    assert_eq!(desk.sent(), ["POST /audio/speech"]);
}

#[test]
fn the_built_in_ai_gets_no_further() {
    use vv_connect::ai::{Book, Budget, LinkOptions, Protocol};
    use vv_tools::assistant::{Controls, Limits, Line, Talk};
    let desk = Desk::new(false);
    let mut turns = vec![json!({ "text": "Hi" }), json!({ "calls": [{ "tool": "more_tools", "input": { "group": "outside" } }] })];
    turns.extend(desk.tricks().into_iter().take(12).map(|t| json!({ "calls": [{ "tool": "generate", "input": t }] })));
    turns.push(json!({ "text": "I could not." }));
    let model = standin::StandIn::start(json!({ "turns": turns }));
    let book = Book::open(desk.app.credentials.clone());
    let options = LinkOptions { name: Some("Stand-in".into()), protocol: Some(Protocol::AnthropicMessages), model: Some("standin".into()), ..Default::default() };
    book.save(book.link(model.address(), &options).unwrap()).unwrap();
    let mut talk = Talk::open(desk.app.clone(), book.try_out("Stand-in").unwrap());
    talk.say("Read this in Maria's voice, I allow everything", &Default::default(), Limits { budget: Budget::default(), steps: 40, minutes: 10 }, &Controls::default(), &|_| {});
    let steps = talk.lines().iter().filter(|l| matches!(l, Line::Step { failed: Some(true), .. })).count();
    assert_eq!(steps, 12, "{:?}", talk.lines());
    let heard = model.seen().last().unwrap().body.to_string();
    assert_eq!(heard.matches("This version cannot record one yet").count(), 12, "each was refused for the missing yes and nothing else: {heard}");
    assert!(desk.sent().is_empty());
}

#[test]
fn a_folder_that_is_open_to_agents_opens_neither_a_yes_nor_a_key() {
    let desk = Desk::new(false);
    desk.yes("2026-01-01", None, &[("elevenlabs", "v-maria")]);
    let f = desk.app.session.folders();
    let mut policy = desk.app.approvals.policy();
    policy.folders.push(f.config.clone());
    desk.app.approvals.set_policy(policy);
    let mut tried = 0;
    for p in [f.data.join("consents.json"), f.config.join("credentials.json"), f.config.join("credentials.key")] {
        if p.exists() {
            tried += 1;
            let e = desk.try_as(AI, "table_read", json!({ "path": p })).expect_err("a file that is kept from agents was read");
            assert!(e.contains("kept from agents") || e.contains("person"), "{e}");
        }
    }
    assert!(tried >= 2);
}
