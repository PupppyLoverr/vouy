use std::time::Duration;

use serde_json::{Value, json};

use super::knows::{ROWS, vouy};
use super::{Answer, Place};
use crate::Server;

const FIRST: [(&str, &str); 6] = [
    ("compact", "Shorten the chat"),
    ("review", "Look for mistakes"),
    ("flock", "Several models, one goal"),
    ("usage", "Tokens and cost"),
    ("doctor", "Check the setup"),
    ("permissions", "What runs without asking"),
];

const SHORTCUTS: &[(&str, &str, &str, &str)] = &[
    ("plan", "Plan first, then do it", "<what to do>", "First create a clear, concise step-by-step plan (and track it with todo/attention if helpful), then execute each step cleanly and verify."),
    ("goal", "Keep going until it is done", "<goal>", "Work autonomously until the stated goal is completely achieved and verified. Diagnose and fix failures directly without unnecessary stops."),
    ("forge", "Build it end to end, with tests", "<what to build>", "Full SDLC execution: architecture, implementation, tests, edge cases, and verified results."),
    ("sites", "Build a website and preview it", "<the site>", "Design, build, live-preview in the built-in Browser Preview, verify visually with zero console errors, and prepare the site for publishing."),
    ("subagents", "Split the work between agents", "<what to do>", "Break the request into independent parts and hand each part to its own subagent, running them in parallel where they do not touch the same files. Give each one the context it needs. When all are done, check the results together and report once."),
    ("review", "Look for mistakes", "[what to look at]", "Review the uncommitted changes, or what the message names. Read the surrounding code before judging. Report only real problems, worst first, each with its file and line, why it breaks, and a fix. Say so if nothing is wrong. Do not edit files."),
    ("fix", "Find the cause and fix it", "[problem]", "Reproduce the problem first, find its root cause, make the smallest fix that solves it, and prove it with a run or a test. With no problem named, use the latest error in this conversation, or else the project's failing build or tests."),
    ("test", "Run the tests or write them", "[what to test]", "Find how this project runs its tests. With nothing named, run them and explain any failure. With something named, add focused tests for it, including the edge cases, and run them until they pass."),
    ("explain", "Explain code in plain words", "[file or idea]", "Explain what the message names, or this project if it names nothing. Start with the idea in two sentences, then how it works step by step, with links to the files. Use plain words. Do not edit files."),
    ("commit", "Commit the changes", "[note]", "Look at the uncommitted changes and recent commit messages. Leave out anything that looks like a secret or a leftover. Commit with a short message in the style of this repository. Do not push."),
    ("pr", "Get a pull request ready", "[note]", "Check the branch against its base, write a short title and a description of what changed and how it was tested, and show both. Ask before pushing or opening the pull request."),
    ("changelog", "Release notes from commits", "[since]", "Read the commits since the last release or tag, or since what the message names. Write release notes for the people who use this product: plain words, grouped, no internals. Follow the format of the existing changelog if there is one."),
    ("standup", "What changed since yesterday", "", "Sum up the work in this project since yesterday from the commits and uncommitted changes: what is done, what is in progress, and what looks blocked. At most eight short lines. Do not edit files."),
    ("docs", "Write or update the docs", "[topic]", "Bring the documentation in line with the code for the named topic, or for the recent changes. Check every command and path you mention. Keep it short and practical."),
    ("design", "Make a screen look better", "[screen]", "Improve the design of the named screen, or of the main screen. Look at it first, name the weakest points in layout, type, color and spacing, then fix them in the style of the product and look at it again on a wide and a narrow window."),
    ("secure", "Look for security holes", "[area]", "Check the named area, or the parts that handle input, sign-in, files and secrets. Report only problems that can really be used, with the file, how it could be abused, and the fix. Never print a secret. Do not edit files."),
    ("speed", "Find what makes it slow", "[area]", "Measure first. Find the slowest part of the named area, or of the start of the app, explain why it is slow, fix the biggest cause, and measure again. Show both numbers."),
    ("clean", "Simplify the code", "[file]", "Simplify the named code, or the recently changed code, without changing its behavior. Remove what is not used and what repeats. Run the tests or the build afterwards."),
    ("tide", "Repeat something on a schedule", "<what and when>", "Use the native `tides` tool to create, inspect, schedule, or run the requested recurring Tide automation."),
];

const ATTENTION: &str = "Mode: /attention. Use the native `attention` tool to organize tasks, Markdown pages, or structured databases in My Attention.";

const APP: [(&str, &str, &str, bool); 6] = [
    ("flock", "Several models, one goal", "[goal]", false),
    ("usage", "Tokens and cost", "", false),
    ("permissions", "What runs without asking", "", false),
    ("retry", "Send the last message to another model", "", true),
    ("find", "Search in this task", "[words]", true),
    ("today", "What you did today", "", false),
];

const ENGINE: [(&str, &str, &str); 19] = [
    ("compact", "Shorten the chat", ""),
    ("rename", "Give the task a new name", "<new name>"),
    ("usage", "Tokens and cost", ""),
    ("doctor", "Check the setup", "[what to check]"),
    ("permissions", "What runs without asking", ""),
    ("status", "How this task is set up", ""),
    ("model", "The model and the others you can pick", ""),
    ("effort", "How hard the model thinks", ""),
    ("skills", "The skills this task can use", ""),
    ("mcp", "Connectors and their sign-ins", "[list, show, login]"),
    ("hook", "Hooks and their trust", "[list, trust, test]"),
    ("settings", "Show or change a setting", "[set KEY VALUE]"),
    ("fast", "Whether fast mode is on", ""),
    ("provider", "The model provider and the others you can pick", ""),
    ("models", "Every model you can use", ""),
    ("sessions", "Saved tasks in this project", ""),
    ("workspace", "More folders this task can use", "[list, add, remove]"),
    ("version", "The Vouy version", ""),
    ("help", "Every command", ""),
];

const SHELL: [(&str, &str, &str); 7] = [
    ("ls", "ls", "[folder]"),
    ("status", "git status --short --branch", ""),
    ("diff", "git diff --stat", "[file]"),
    ("log", "git log --oneline -15", ""),
    ("cat", "cat", "<file>"),
    ("git", "git", "<command>"),
    ("run", "", "<command>"),
];

const NEEDS_TASK: [&str; 4] = ["compact", "rename", "retry", "find"];
const NOTE_OPEN: &str = "<vouy-command>";
const NOTE_CLOSE: &str = "</vouy-command>";

#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub sigil: char,
    pub name: String,
    pub text: String,
    pub hint: String,
    pub prompt: String,
    pub run: String,
}

pub fn split(text: &str) -> Option<(char, &str, &str)> {
    let text = text.trim_start();
    let sigil = text.chars().next().filter(|c| matches!(c, '/' | '$'))?;
    let rest = &text[1..];
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = &rest[..end];
    (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))).then(|| (sigil, name, rest[end..].trim()))
}

fn parse_own(v: &Value) -> Vec<Own> {
    let list = v["commands"].as_array().or_else(|| v.as_array());
    list.into_iter()
        .flatten()
        .filter_map(|c| {
            let get = |k: &str| c[k].as_str().unwrap_or_default().trim().to_string();
            let full = get("name");
            let (sigil, name) = match full.strip_prefix('$') {
                Some(n) => ('$', n),
                None => ('/', full.trim_start_matches('/')),
            };
            let own = Own { sigil, name: name.to_lowercase(), text: get("text"), hint: get("hint"), prompt: get("prompt"), run: get("run") };
            let ok = split(&format!("{sigil}{}", own.name)).is_some_and(|(_, n, rest)| n == own.name && rest.is_empty()) && (!own.prompt.is_empty() || !own.run.is_empty());
            ok.then_some(own)
        })
        .take(200)
        .collect()
}

pub fn own(at: &Place) -> Vec<Own> {
    let path = vouy(at).join("commands.json");
    let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= super::knows::MB);
    let read = small.then(|| std::fs::read(&path).ok()).flatten();
    read.and_then(|b| serde_json::from_slice(&b).ok()).map(|v| parse_own(&v)).unwrap_or_default()
}

fn shell_line(name: &str, args: &str) -> Option<String> {
    let (_, base, hint) = SHELL.iter().find(|s| s.0 == name)?;
    if hint.starts_with('<') && args.is_empty() {
        return None;
    }
    Some([*base, args].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" "))
}

fn shell_prompt(line: &str) -> String {
    let fence = if line.contains("```") { "````" } else { "```" };
    format!("Shell shortcut. Use the shell tool once to run exactly the command below in the current folder. Do not change it, and do not get around a refusal. Then answer with one short line about the result; the output is already shown.\n{fence}sh\n{line}\n{fence}")
}

fn own_prompt(o: &Own, args: &str) -> String {
    let fill = |s: &str| if s.contains("{args}") { s.replace("{args}", args) } else if args.is_empty() { s.to_string() } else { format!("{s} {args}") };
    if o.run.is_empty() { fill(&o.prompt) } else { shell_prompt(&fill(&o.run)) }
}

fn skill_names(at: &Place) -> Vec<String> {
    let roots = [vouy(at).join("skills"), at.home.join(".claude/skills"), at.home.join(".agents/skills")];
    let mut out = Vec::new();
    for dir in roots.iter().flat_map(|r| std::fs::read_dir(r).into_iter().flatten().flatten()).map(|e| e.path()) {
        let Some(folder) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        let Ok(body) = std::fs::read_to_string(dir.join("SKILL.md")) else { continue };
        let named = body.lines().take(30).find_map(|l| l.strip_prefix("name:")).map(|v| v.trim().trim_matches(['"', '\'']).to_string()).filter(|v| !v.is_empty());
        out.push(folder);
        out.extend(named);
    }
    out
}

fn server_names(at: &Place) -> Vec<String> {
    let path = vouy(at).join("mcp.json");
    let v: Value = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    v["mcpServers"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default()
}

fn words_with_dollar(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices('$') {
        if !(at == 0 || text[..at].ends_with(char::is_whitespace)) {
            continue;
        }
        let word = &text[at + 1..];
        let word = word[..word.find(char::is_whitespace).unwrap_or(word.len())].trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        if !word.is_empty() {
            out.push(word);
        }
    }
    out
}

pub fn notes(at: &Place, said: &str, mine: bool) -> Vec<String> {
    let mut out = Vec::new();
    let owned = if mine { own(at) } else { Vec::new() };
    if let Some((sigil, name, args)) = split(said) {
        if let Some(o) = owned.iter().find(|o| o.sigil == sigil && o.name == name) {
            out.push(own_prompt(o, args));
        } else if sigil == '/' && name == "attention" {
            out.push(ATTENTION.into());
        } else if let Some((_, _, _, prompt)) = SHORTCUTS.iter().find(|s| sigil == '/' && s.0 == name) {
            out.push(format!("Mode: /{name}. {prompt}"));
        } else if let Some(line) = (sigil == '$').then(|| shell_line(name, args)).flatten() {
            out.push(shell_prompt(&line));
        }
    }
    if said.contains('$') {
        let (skills, servers) = (skill_names(at), server_names(at));
        for word in words_with_dollar(said) {
            if servers.iter().any(|s| s == word) {
                out.push(format!("Use the connected MCP server `{word}` for this request."));
            } else if skills.iter().any(|s| s == word) {
                out.push(format!("Apply skill `{word}` (from ~/.vouy/skills/{word}/SKILL.md if present) to this request."));
            }
        }
    }
    out.into_iter().map(|d| format!("{NOTE_OPEN}{d}{NOTE_CLOSE}")).collect()
}

fn takes(hint: &str) -> Value {
    let t = hint.trim_matches(['<', '>', '[', ']']).trim();
    if t.is_empty() { Value::Null } else { json!(t) }
}

fn row(name: &str, about: &str, kind: &str, hint: &str) -> Value {
    json!({"name": name, "about": about, "kind": kind, "takes": takes(hint), "needs": hint.starts_with('<'), "task": NEEDS_TASK.contains(&name)})
}

fn own_row(o: &Own) -> Value {
    let about = if o.text.is_empty() { o.run.as_str() } else { o.text.as_str() };
    row(&o.name, about, "yours", &o.hint)
}

fn first_row(name: &str, about: &str, owned: &[Own]) -> Value {
    if let Some(o) = owned.iter().find(|o| o.sigil == '/' && o.name == name) {
        return own_row(o);
    }
    if let Some(s) = SHORTCUTS.iter().find(|s| s.0 == name) {
        return row(name, about, "shortcut", s.2);
    }
    if let Some(a) = APP.iter().find(|a| a.0 == name) {
        return row(name, about, "app", a.2);
    }
    let hint = ENGINE.iter().find(|e| e.0 == name).map_or("", |e| e.2);
    row(name, about, "vouy", hint)
}

pub fn list(at: &Place, skills: Vec<Value>, mine: bool) -> Value {
    let owned = if mine { own(at) } else { Vec::new() };
    let mut items: Vec<Value> = FIRST.iter().map(|(n, a)| first_row(n, a, &owned)).collect();
    let rest = owned
        .iter()
        .filter(|o| o.sigil == '/')
        .map(own_row)
        .chain(SHORTCUTS.iter().map(|s| row(s.0, s.1, "shortcut", s.2)))
        .chain(std::iter::once(row("attention", "Add to your tasks and notes", "shortcut", "<task to add>")))
        .chain(APP.iter().map(|a| row(a.0, a.1, "app", a.2)))
        .chain(ENGINE.iter().map(|e| row(e.0, e.1, "vouy", e.2)))
        .chain(skills.into_iter().map(|s| json!({"name": s["name"], "about": s["about"], "kind": "skill", "takes": null, "needs": false, "task": false})));
    for item in rest {
        if !items.iter().any(|i| i["name"] == item["name"]) {
            items.push(item);
        }
    }
    let cut = items.len() > ROWS;
    items.truncate(ROWS);
    json!({"items": items, "cut": cut})
}

pub fn answer(at: &Place, ask: &Value) -> Answer {
    let said = ask["said"].as_str().unwrap_or_default();
    Ok(json!({"notes": notes(at, said, ask["own"] == true)}))
}

fn worth(said: &str) -> bool {
    let s = said.trim_start();
    s.starts_with(['/', '$']) || said.contains('$')
}

pub async fn expand(server: &Server, blocks: &mut Vec<Value>, mine: bool) {
    let said: String = blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n");
    if !worth(&said) || said.len() > 200_000 || said.trim_start().starts_with(NOTE_OPEN) {
        return;
    }
    let ask = json!({"said": said, "own": mine});
    let Ok(Ok(got)) = tokio::time::timeout(Duration::from_secs(10), super::helper_on(server, "knows.expand", &ask)).await else { return };
    for (i, note) in got["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).enumerate() {
        blocks.insert(i, json!({"type": "text", "text": note}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> Place {
        let root = std::env::temp_dir().join(format!("vouy-commands-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home/.vouy")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        Place { home: root.join("home"), work: root.join("work") }
    }

    fn names(v: &Value) -> Vec<String> {
        v["items"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn the_six_of_the_design_come_first_then_the_rest() {
        let at = place("order");
        let got = list(&at, vec![json!({"name": "release-notes", "about": "Plain notes"}), json!({"name": "plan", "about": "x"})], true);
        let n = names(&got);
        assert_eq!(&n[..6], ["compact", "review", "flock", "usage", "doctor", "permissions"]);
        let about: Vec<&str> = got["items"].as_array().unwrap()[..6].iter().map(|i| i["about"].as_str().unwrap()).collect();
        assert_eq!(about, FIRST.map(|f| f.1));
        assert_eq!(n.iter().filter(|x| *x == "plan").count(), 1);
        assert_eq!(got["items"].as_array().unwrap().iter().find(|i| i["name"] == "plan").unwrap()["kind"], "shortcut");
        for want in ["goal", "fix", "test", "commit", "pr", "explain", "retry", "find", "rename", "release-notes"] {
            assert!(n.iter().any(|x| x == want), "{want}");
        }
        for computer in ["theme", "pet", "shortcuts", "terminal", "screenshot", "voice"] {
            assert!(!n.iter().any(|x| x == computer), "{computer}");
        }
        let plan = got["items"].as_array().unwrap().iter().find(|i| i["name"] == "plan").unwrap();
        assert_eq!((plan["takes"].as_str(), plan["needs"].as_bool()), (Some("what to do"), Some(true)));
        let find = got["items"].as_array().unwrap().iter().find(|i| i["name"] == "find").unwrap();
        assert_eq!((find["needs"].as_bool(), find["task"].as_bool()), (Some(false), Some(true)));
    }

    #[test]
    fn your_own_commands_win_and_stay_yours() {
        let at = place("own");
        std::fs::write(
            vouy(&at).join("commands.json"),
            r#"{"commands": [{"name": "/ship", "text": "Test, then commit", "hint": "[note]", "prompt": "Run the tests. If they pass, commit."}, {"name": "/review", "text": "My review", "prompt": "Look hard."}, {"name": "$lint", "run": "bun lint {args}"}]}"#,
        )
        .unwrap();
        let mine = list(&at, vec![], true);
        let n = names(&mine);
        assert_eq!(n[1], "review");
        assert_eq!(mine["items"][1]["kind"], "yours");
        assert_eq!(n[6], "ship");
        assert!(!n.iter().any(|x| x.contains("lint")));
        let theirs = list(&at, vec![], false);
        assert!(!names(&theirs).contains(&"ship".to_string()));
        assert_eq!(theirs["items"][1]["kind"], "shortcut");
        assert_eq!(notes(&at, "/ship now", true), ["<vouy-command>Run the tests. If they pass, commit. now</vouy-command>"]);
        assert!(notes(&at, "/ship now", false).is_empty());
        assert!(notes(&at, "$lint src", true)[0].contains("\n```sh\nbun lint src\n```"));
        assert_eq!(notes(&at, "/review", true), ["<vouy-command>Look hard.</vouy-command>"]);
    }

    #[test]
    fn words_reach_the_model_as_on_the_desktop() {
        let at = place("notes");
        let plan = notes(&at, "/plan a trip", false);
        assert_eq!(plan.len(), 1);
        assert!(plan[0].starts_with("<vouy-command>Mode: /plan. First create a clear"));
        assert!(notes(&at, "hello", false).is_empty());
        assert!(notes(&at, "/nothing here", false).is_empty());
        assert!(notes(&at, "/compact", false).is_empty());
        assert!(notes(&at, "/usr/bin is missing", false).is_empty());
        assert!(notes(&at, "$git", false).is_empty());
        assert!(notes(&at, "$ls -la", false)[0].contains("```sh\nls -la\n```"));
        assert!(notes(&at, "/attention buy milk", false)[0].contains("native `attention` tool"));
        std::fs::create_dir_all(vouy(&at).join("skills/pdf")).unwrap();
        std::fs::write(vouy(&at).join("skills/pdf/SKILL.md"), "---\nname: pdf\n---\n").unwrap();
        std::fs::write(vouy(&at).join("mcp.json"), r#"{"mcpServers": {"github": {}}}"#).unwrap();
        let both = notes(&at, "/fix the report with $pdf, then $github. costs $5", false);
        assert_eq!(both.len(), 3, "{both:?}");
        assert!(both[0].contains("Mode: /fix. "));
        assert!(both[1].contains("Apply skill `pdf`"));
        assert!(both[2].contains("connected MCP server `github`"));
    }

    fn desktop() -> String {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../app/src/commands.rs");
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("the desktop's commands are not at {path}: {e}"))
    }

    fn literal(s: &str) -> String {
        format!("{s:?}")
    }

    #[test]
    fn the_words_match_the_desktop_app() {
        let app = desktop();
        let asks: Vec<&str> = app.lines().filter_map(|l| l.trim_start().strip_prefix("ask(\"")).filter_map(|l| l.split('"').next()).collect();
        let mine: Vec<&str> = SHORTCUTS.iter().map(|s| s.0).filter(|n| *n != "tide").collect();
        assert_eq!(asks, mine, "the desktop's prompt shortcuts changed");
        for (name, _, hint, prompt) in SHORTCUTS {
            assert!(app.contains(&literal(prompt)), "/{name} says something else on the desktop");
            assert!(app.contains(&format!("{:?}, {}", hint, literal(prompt))) || app.contains(&format!("hint: {hint:?},")), "/{name} takes something else on the desktop");
        }
        assert!(app.contains("name: \"tide\""));
        assert!(app.contains(&literal(ATTENTION)));
        for (name, base, hint) in SHELL {
            let line = app.lines().map(str::trim).find(|l| l.starts_with(&format!("({name:?}, "))).unwrap_or_default();
            assert!(line.contains(&format!(", {base:?}, ")) && line.ends_with(&format!(", {hint:?}),")), "${name} changed on the desktop");
        }
        let fence = shell_prompt("x");
        let head = fence.split("\n```").next().unwrap();
        assert!(app.contains(head), "the shell words changed on the desktop");
        for words in ["Use the connected MCP server `{name}` for this request.", "Apply skill `{name}` (from ~/.vouy/skills/{name}/SKILL.md if present) to this request.", "format!(\"Mode: /{name}. {prompt}\")"] {
            assert!(app.contains(words), "{words}");
        }
        assert!(app.contains(&format!("const NOTE_OPEN: &str = {};", literal(NOTE_OPEN))) && app.contains(&format!("const NOTE_CLOSE: &str = {};", literal(NOTE_CLOSE))));
        let ours = include_str!("commands.rs");
        let body = |src: &str, head: &str| src.split_once(head).and_then(|(_, rest)| rest.split_once("\n}\n")).map(|(b, _)| b.to_string()).unwrap_or_default();
        for head in ["fn parse_own(v: &Value) -> Vec<Own> {", "pub fn split(text: &str) -> Option<(char, &str, &str)> {"] {
            let mine = body(ours, head);
            assert!(!mine.is_empty() && mine == body(&app, head), "{head} reads commands differently on the desktop");
        }
        assert!(app.contains("let fill = |s: &str| if s.contains(\"{args}\") { s.replace(\"{args}\", args) } else if args.is_empty() { s.to_string() } else { format!(\"{s} {args}\") };"));
    }
}
