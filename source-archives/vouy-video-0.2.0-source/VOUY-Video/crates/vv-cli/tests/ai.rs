//! The built-in AI from the command line, with the real program and the stand-in model. Nothing leaves this computer.

#[path = "../../vv-connect/tests/standin/mod.rs"]
mod standin;

use serde_json::json;
use standin::StandIn;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const PROGRAM: &str = env!("CARGO_BIN_EXE_vouy-video-mcp");

struct Room(PathBuf);

impl Room {
    fn new(name: &str) -> Room {
        let dir = std::env::temp_dir().join(format!("vv-cli-ai-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("films")).unwrap();
        Room(dir)
    }

    fn program(&self, args: &[&str]) -> Command {
        let mut c = Command::new(PROGRAM);
        c.args(args).env("VOUY_VIDEO_HOME", self.0.join("home")).env("VOUY_VIDEO_NO_SOUND", "1").current_dir(&self.0);
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }

    /// Everything the program left on disk, as text, to look for a key in.
    fn left_behind(&self) -> String {
        fn read(dir: &std::path::Path, out: &mut String) {
            for f in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()) {
                if f.is_dir() { read(&f, out) } else { out.push_str(&String::from_utf8_lossy(&std::fs::read(&f).unwrap())) }
            }
        }
        let mut out = String::new();
        read(&self.0, &mut out);
        out
    }

    fn run(&self, args: &[&str], input: &str) -> (bool, String, String) {
        let mut child = self.program(args).spawn().unwrap();
        // A program that needs no input may be gone before it is written.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let Output { status, stdout, stderr } = child.wait_with_output().unwrap();
        (status.success(), String::from_utf8_lossy(&stdout).into_owned(), String::from_utf8_lossy(&stderr).into_owned())
    }

    fn ok(&self, args: &[&str]) -> String {
        let (ok, out, err) = self.run(args, "");
        assert!(ok, "{args:?}\n{out}\n{err}");
        out + &err
    }

    /// A saved film with two shots of four seconds.
    fn film(&self) -> String {
        let file = self.0.join("films/harbour.vvproj").to_string_lossy().into_owned();
        let shot = |name: &str, start: &str, color: &str| json!({ "generator": "gradient", "name": name, "start": start, "duration": "96f", "params": { "color": color, "color2": "#202020" } });
        let script = json!({ "steps": [
            { "tool": "project_create", "args": { "name": "Harbour", "width": 320, "height": 180, "fps": 24 } },
            { "tool": "clip_add", "args": { "clips": [shot("First shot", "0f", "#d01010")] } },
            { "tool": "clip_add", "args": { "clips": [shot("Second shot", "96f", "#1030d0")] } },
            { "tool": "project_save", "args": { "path": file } },
        ]});
        std::fs::write(self.0.join("film.json"), script.to_string()).unwrap();
        self.ok(&["run", "film.json"]);
        file
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_link_is_tried_and_then_edits_a_film_from_the_command_line() {
    let room = Room::new("talk");
    let film = room.film();
    let server = StandIn::start(json!({"key": "sk-standin", "turns": [
        {"text": "Hi", "usage": {"input": 8, "output": 1}},
        {"calls": [{"tool": "timeline_get", "input": {}}], "usage": {"input": 6000, "output": 12}},
        {"calls": [{"tool": "clip_trim", "input": {"clip": "$result:/tracks/1/clips/0/id", "edge": "end", "to": 2, "mode": "ripple"}}], "usage": {"input": 400, "output": 30, "cached": 6000}},
        {"text": "The first shot now ends at 2 seconds.", "usage": {"input": 100, "output": 12, "cached": 6400}},
    ]}));

    // A key that is wrong is told as a refused key, and the connection is not shown as working.
    let (ok, out, _) = room.run(&["ai", "link", server.address(), "--name", "Stand-in", "--protocol", "chat_completions", "--model", "standin", "--key-stdin"], "sk-wrong\n");
    assert!(ok && out.contains("Not tried yet") && out.contains("Nothing was sent yet"), "{out}");
    assert_eq!(server.seen().len(), 0, "making a connection sends nothing");
    let (ok, out, err) = room.run(&["ai", "try", "Stand-in"], "");
    assert!(!ok && out.contains("Key refused") && err.contains("Give the key with: ai key \"Stand-in\""), "{out}{err}");
    let (ok, _, err) = room.run(&["ai", "ask", "Make the first shot shorter", "--project", &film, "--with", "Stand-in"], "");
    assert!(!ok && err.contains("cannot be used yet") && err.contains("does not accept this key"), "{err}");

    // A new key is kept and nothing is sent until the person tries it.
    let (ok, out, err) = room.run(&["ai", "set", "Stand-in", "--key-stdin"], "sk-standin\n");
    assert!(ok && out.contains("a new one waits to be tried"), "{out}{err}");
    let out = room.ok(&["ai", "try", "Stand-in"]);
    assert!(out.contains("Answers") && out.contains("Uses tools: yes") && out.contains("none needed, the address is on this computer"), "{out}");
    let out = room.ok(&["ai", "use", "Stand-in"]);
    assert!(out.contains("now works with Stand-in"), "{out}");
    assert!(!room.left_behind().contains("sk-standin"), "the key is only where secrets are kept, and not as plain text");

    let folder = room.0.join("films").to_string_lossy().into_owned();
    let (ok, out, err) = room.run(&["ai", "ask", "Make the first shot shorter", "--project", &film, "--folder", &folder, "--allow", "files,overwrite"], "");
    assert!(ok, "{out}\n{err}");
    assert!(out.contains("The first shot now ends at 2 seconds."), "{out}");
    assert!(err.contains("> Reading the timeline\n  Read the timeline.\n") && err.contains("> Trimming First shot, so that it ends at 0:02\n  Trimmed First shot, so that it ends at 0:02.\n"), "{err}");
    assert!(!err.contains(['{', '[']) && !err.contains("clip_trim"), "no raw data: {err}");
    assert!(err.contains("6500 tokens in, 54 out, 12400 read again") && err.contains("0 pictures, 3 requests") && err.contains("Cost: nothing"), "{err}");

    // The film on disk changed, and the talk is there for the next start of the program.
    let timeline = room.ok(&["call", "timeline_get", "--project", &film]);
    assert!(timeline.contains("\"end\": 2.0") || timeline.contains("\"end\":2.0"), "{timeline}");
    let talk = room.ok(&["ai", "talk", "--project", &film]);
    assert!(talk.contains("You: Make the first shot shorter") && talk.contains("> Trimmed First shot, so that it ends at 0:02.") && !talk.contains('{') && talk.contains("AI: The first shot now ends at 2 seconds."), "{talk}");
    assert!(talk.contains("in all 6500 tokens in"), "{talk}");
    assert!(room.ok(&["ai", "talk", "--raw", "--project", &film]).contains("    clip_trim {"));
    assert_eq!(server.seen().len(), 4, "one try that was answered and three requests of the talk. The wrong key was turned away before any chat");

    // The film as it was before the job can be brought back with the words that the program printed.
    let back = err.lines().find_map(|l| l.split_once("To go back: ")).expect(&err).1.replace('"', "");
    room.ok(&back.split(' ').collect::<Vec<_>>());
    let timeline = room.ok(&["call", "timeline_get", "--project", &film]);
    assert!(timeline.contains("\"end\": 4.0") || timeline.contains("\"end\":4.0"), "{timeline}");
}

#[test]
fn a_service_is_set_up_in_one_command() {
    let room = Room::new("connect");
    let models = json!([{"id": "sees", "pictures": true, "tools": true, "context": 64000}, {"id": "words", "tools": false}]);
    let server = StandIn::start(json!({"key": "sk-standin", "list": "mistral", "models": models, "strict_models": true, "turns": [{"text": "Hi", "repeat": 9}]}));
    let out = room.ok(&["ai", "services"]);
    assert!(out.contains("OpenAI") && out.contains("Key: https://") && out.contains("Nothing here was tried yet"), "{out}");
    let out = room.ok(&["ai"]);
    assert!(out.contains("no connection yet") && out.contains("Ready to set up with ai connect: Anthropic"), "{out}");

    // Nobody is asked when the input is not a terminal. Nothing hangs and nothing is sent.
    let (ok, out, err) = room.run(&["ai", "connect", "Groq"], "");
    assert!(!ok && out.contains("Paste your key for Groq. You make one at https://") && err.contains("ai key"), "{out}{err}");
    let (ok, _, err) = room.run(&["ai", "connect", "Azure OpenAI", "--key-stdin"], "k\n");
    assert!(!ok && err.contains("needs --address"), "{err}");

    let connect = |more: &[&str], key: &str| {
        let mut args = vec!["ai", "connect", server.address(), "--name", "Mine", "--protocol", "chat_completions", "--key-stdin"];
        args.extend(more);
        room.run(&args, key)
    };
    let (ok, out, err) = connect(&[], "sk-wrong\n");
    assert!(!ok && out.contains("does not accept this key") && err.contains("ai key \"Mine\"") && !out.contains("sk-wrong") && !err.contains("sk-wrong"), "{out}{err}");
    // Several models: they are listed with what the service says, and one has to be named.
    let (ok, out, err) = connect(&[], "  \"sk-standin\"  \n");
    assert!(!ok && out.contains("sees  Sees pictures. Uses tools. Reads 64,000 tokens.") && out.contains("words  No pictures. No tools, so it cannot edit.") && err.contains("--model"), "{out}{err}");
    let (ok, out, err) = connect(&["--model", "gone"], "sk-standin\n");
    assert!(!ok && out.contains("gone") && err.contains("Choose one with"), "{out}{err}");
    let (ok, out, err) = connect(&["--model", "words"], "sk-standin\n");
    assert!(!ok && out.contains("cannot use tools"), "{out}{err}");
    let (ok, out, err) = connect(&["--model", "sees", "--tokens", "300,000"], "sk-standin\n");
    assert!(ok && out.contains("Uses tools: yes. Sees pictures: yes. Reads 64,000 tokens at once.") && out.contains("budget 300,000 tokens") && out.contains("now works with Mine"), "{out}{err}");
    assert_eq!(server.looks().len(), 0, "the service said that it sees, so no picture was sent");

    // One half of a budget leaves the other as it is, and 0 takes it away.
    let out = room.ok(&["ai", "set", "Mine", "--money", "2.5", "--longest", "4000"]);
    assert!(out.contains("budget 300,000 tokens and 2.50 USD") && out.contains("4,000 tokens in one answer") && out.contains("Answers"), "{out}");
    let out = room.ok(&["ai", "set", "Mine", "--money", "0"]);
    assert!(out.contains("budget 300,000 tokens;"), "{out}");

    // What the person said of the context goes away with 0, and so do a limit on requests and one on an answer.
    let out = room.ok(&["ai", "set", "Mine", "--context", "9000", "--steps", "5"]);
    assert!(out.contains("Reads 9,000 tokens at once") && out.contains("at most 5 requests"), "{out}");
    let out = room.ok(&["ai", "set", "Mine", "--context", "0", "--steps", "0", "--longest", "0"]);
    assert!(!out.contains("tokens at once") && out.contains("at most 60 requests") && !out.contains("in one answer"), "{out}");
    assert!(room.ok(&["ai", "try", "Mine"]).contains("Reads 64,000 tokens at once"), "the service says it again");

    // Another address under the same name is another place, and the key does not go there by itself.
    let other = StandIn::start(json!({"key": "sk-other-place", "models": [{"id": "m"}], "turns": [{"text": "Hi", "repeat": 9}]}));
    let (ok, out, err) = room.run(&["ai", "connect", other.address(), "--name", "Mine", "--protocol", "chat_completions"], "");
    assert!(!ok && out.contains("a key goes only to the one it was given for"), "{out}{err}");
    let (ok, _, err) = room.run(&["ai", "set", "Mine", "--address", other.address()], "");
    assert!(!ok && err.contains("a key goes only to the one it was given for"), "{err}");
    assert!(!other.was_given("sk-standin") && room.ok(&["ai"]).contains(server.address()));
    let (ok, out, err) = room.run(&["ai", "connect", other.address(), "--name", "Other", "--protocol", "chat_completions", "--key-stdin"], "sk-other-place\n");
    assert!(ok && out.contains(other.address()), "{out}{err}");
    let (ok, out, err) = room.run(&["ai", "connect", server.address(), "--name", "Other", "--protocol", "chat_completions", "--key-stdin", "--model", "sees"], "sk-standin\n");
    assert!(ok && out.contains(server.address()) && !out.contains(other.address()), "a second address takes the place of the first: {out}{err}");
    room.ok(&["ai", "key", "Other", "--forget"]);

    // A refused new key leaves the old one in use.
    let (ok, out, err) = room.run(&["ai", "key", "Mine", "--key-stdin"], "sk-other\n");
    assert!(!ok && out.contains("The key you had before is still in use."), "{out}{err}");
    room.ok(&["ai", "try", "Mine"]);
    // A key that stays in a variable is written nowhere.
    let mut c = room.program(&["ai", "connect", server.address(), "--name", "By variable", "--protocol", "chat_completions", "--key-env", "MY_KEY", "--model", "sees"]);
    let done = c.env("MY_KEY", "sk-standin").output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stdout));
    let out = room.ok(&["ai", "key", "Mine", "--forget"]);
    assert!(out.contains("is removed"), "{out}");
    assert!(!room.left_behind().contains("sk-standin"), "no key is left on this computer");
    let (ok, _, err) = room.run(&["ai", "try", "By variable"], "");
    assert!(!ok && err.contains("MY_KEY"), "{err}");
    let out = room.ok(&["ai", "remove", "Mine"]);
    assert!(out.contains("Mine is removed"), "{out}");
}

#[test]
fn a_job_that_fails_says_what_to_do_about_it() {
    let room = Room::new("next");
    let film = room.film();
    for asked in [&["ai", "help"][..], &["ai", "--help"], &["ai", "connect", "-h"]] {
        assert!(room.ok(asked).contains("ai connect <service>"), "{asked:?}");
    }
    for asked in ["connect", "try", "key"] {
        let (ok, out, err) = room.run(&["ai", asked, "sk-typed-in-the-wrong-place-1234"], "");
        assert!(!ok && err.contains("looks like a key") && !format!("{out}{err}").contains("sk-typed"), "{out}{err}");
    }
    let server = StandIn::start(json!({"turns": [
        {"text": "Hi"},
        {"error": 404, "message": "The model standin does not exist"},
        {"error": 402, "message": "Pay first"},
        {"calls": [{"tool": "timeline_get", "input": {}}], "usage": {"input": 7000, "output": 20}},
        {"text": "Done now."},
        {"error": 402, "message": "Pay first"},
        {"text": "It is paid."},
    ]}));
    room.ok(&["ai", "connect", server.address(), "--name", "Stand-in", "--protocol", "chat_completions", "--model", "standin"]);
    let ask = |more: &[&str]| {
        let mut args = vec!["ai", "ask", "--project", &film];
        args.extend(more);
        let (ok, out, err) = room.run(&args, "");
        (ok, format!("{out}{err}"))
    };
    let (ok, said) = ask(&["Hello"]);
    assert!(!ok && said.contains("Choose one with: ai connect \"Stand-in\" --model <name>. Then go on with: ai ask --resume") && !said.contains("0 requests"), "{said}");
    let (ok, said) = ask(&["Hello"]);
    assert!(!ok && said.contains("It said: Pay first.]") && said.contains("settled at the service itself. Then go on with: ai ask --resume"), "{said}");

    // A limit given to one job stays with it when it goes on.
    let (ok, said) = ask(&["--tokens", "12000", "Hello"]);
    assert!(!ok && said.contains("of a budget of 12,000 tokens") && said.contains("ai ask --resume --tokens <more than "), "{said}");
    let (ok, said) = ask(&["--resume"]);
    assert!(!ok && said.contains("of a budget of 12,000 tokens"), "{said}");
    let (ok, said) = ask(&["--resume", "--tokens", "90000"]);
    assert!(ok && said.contains("Done now."), "{said}");

    // Credit that ran out while trying does not keep a job from asking the service again.
    let (ok, _, err) = room.run(&["ai", "try", "Stand-in"], "");
    assert!(!ok && err.contains("no credit left"), "{err}");
    let (ok, said) = ask(&["Hello"]);
    assert!(ok && said.contains("It is paid."), "{said}");
}

#[test]
fn a_step_called_done_is_in_the_film_when_the_program_is_killed() {
    let room = Room::new("kill");
    let film = room.film();
    let server = StandIn::start(json!({"turns": [
        {"text": "Hi"},
        {"calls": [{"tool": "timeline_get", "input": {}}]},
        {"calls": [{"tool": "clip_trim", "input": {"clip": "$result:/tracks/1/clips/0/id", "edge": "end", "to": 3, "mode": "ripple"}}]},
        // Whether the next request was still sent before the kill is up to chance.
        {"text": "It ends at 3 seconds.", "slow_ms": 1500, "repeat": 2},
    ]}));
    room.ok(&["ai", "connect", server.address(), "--name", "Stand-in", "--protocol", "anthropic_messages", "--model", "standin"]);
    let mut child = room.program(&["ai", "ask", "Make the first shot one second shorter", "--project", &film]).spawn().unwrap();
    // As soon as the program says that the trim is done, it is killed, without any chance to tidy up.
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(child.stderr.take().unwrap()));
    let mut told = vec![];
    while told.iter().filter(|l: &&String| l.starts_with("  Read ") || l.starts_with("  Trimmed ")).count() < 2 {
        told.push(lines.next().expect("the program went on").unwrap());
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let timeline = room.ok(&["call", "timeline_get", "--project", &film]);
    assert!(timeline.contains("\"end\": 3.0") || timeline.contains("\"end\":3.0"), "the film holds what was called done: {timeline}");
    let talk = room.ok(&["ai", "talk", "--project", &film]);
    assert!(talk.contains("> Trimmed First shot") && talk.contains("A job waits") && !talk.contains("not saved"), "{talk}");
    // The job goes on where it was, and the trim does not run twice.
    let (ok, out, err) = room.run(&["ai", "ask", "--resume", "--project", &film], "");
    assert!(ok && out.contains("It ends at 3 seconds."), "{out}{err}");
    assert_eq!(room.ok(&["call", "timeline_get", "--project", &film]), timeline);
}

/// Ctrl+C leaves a job so that it can go on, and says how.
#[cfg(unix)]
#[test]
fn a_job_that_is_interrupted_says_how_it_goes_on() {
    let room = Room::new("interrupt");
    let film = room.film();
    let server = StandIn::start(json!({"turns": [{"text": "Hi"}, {"text": "Slowly.", "slow_ms": 6000, "repeat": 2}, {"text": "Here I am."}]}));
    room.ok(&["ai", "connect", server.address(), "--name", "Stand-in", "--protocol", "chat_completions", "--model", "standin"]);
    let asked = server.seen().len();
    let press = |child: &std::process::Child| assert!(Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
    for presses in [1, 2] {
        let before = server.seen().len();
        let args: &[&str] = if presses == 1 { &["ai", "ask", "Say hello", "--project", &film] } else { &["ai", "ask", "--resume", "--project", &film] };
        let child = room.program(args).spawn().unwrap();
        while server.seen().len() == before {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let began = std::time::Instant::now();
        for _ in 0..presses {
            press(&child);
        }
        let done = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(!done.status.success() && began.elapsed().as_secs() < 5, "{err}");
        assert!(err.contains("The job waits. Go on with: ai ask --resume, and the same --project"), "{err}");
    }
    assert!(server.seen().len() > asked);
    assert!(room.ok(&["ai", "ask", "--resume", "--project", &film]).contains("Here I am."));
}
