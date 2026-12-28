//! Commands for scripts, servers and agents.

mod ai;
mod bridge;
mod connect;
mod script;

use serde_json::{Map, Value, json};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use vv_connect::permissions::{Policy, Rule, Scope};
use vv_engine::Folders;
use vv_mcp::{CallContext, Content, HttpOptions, ToolResult};
use vv_connect::identity::{AgentCard, Identities, KEY_VARIABLE};
use vv_tools::{AgentHost, App, Door, Entry, Listed};

const HELP: &str = "\
Usage: {name} <command>

Agents
  connect [program]             Put this editor into the settings of an AI program: claude-code, claude-desktop, codex,
                                cursor, vscode, gemini-cli, zed or windsurf. Without a name it lists them.
                                The change is shown first, and the old file is kept beside the new one
      --yes                     Make the change without asking
      --text                    Print the settings to copy instead
      --home <folder>           Look in this home folder
  disconnect <program>          Take it out again. The key of that agent stops working
  mcp [options]                 Serve the editor over MCP. Works in the open window as long as there is one, and alone
                                until one opens. The person is then offered what the agent made alone.
                                With an agent's key in VOUY_VIDEO_AGENT_KEY the client is that agent.
                                Without one it is an unnamed agent that holds only what you hand to it.
      --headless                Always work without the window
      --http [address]          Serve over HTTP, by default on 127.0.0.1:7333. Every agent key is accepted
      --token <text>            Also accept this token, for one unnamed agent. Without it one is made and printed.
                                VOUY_VIDEO_TOKEN does the same and stays out of the process list
      --project <file>          Open this project first
      --folder <folder>         A folder agents may read and write. Can be repeated
      --allow <a,b>             Allow without asking: files, overwrite, outside, network, spend, run
      --tools <first|all>       List a small first set of tools (the default) or all of them
  config                        Print settings to add this server to other apps
  config agent add <name>       Make an agent with a key of its own. The key is shown once
  config agent list             The agents you made
  config agent key <name>       Give an agent a new key. The old one stops working
  config agent remove <name>    Remove an agent and its key
  control [action] [name=value ...]
                                Your side of the work with agents, in the open app: list, hand_over, not_now,
                                pause, resume, take_back, take_back_all, hand_back, yes, asks, answer,
                                changes, looked, keep, ask, undo, undo_all, notes, note, versions,
                                keep_version, restore, restore_part, remove_version

Work
  call <tool> [name=value ...]  Run one tool, such as: call media_view media=3
      --project <file> --save   Open a project first, and save it afterwards
      --open                    Work in the project that is open in the app, as yourself.
                                With VOUY_VIDEO_AGENT_KEY set, as that agent
      --json <text>             Arguments as JSON
  run <script.json> [name=value ...]
                                Run a list of tool calls
      --results                 Print the result of each step as a line of JSON
  export <project> <file> [--preset <id>] [--loudness <lufs>] [--overwrite]
  convert <timeline> <file> [--for <any|resolve|final_cut|premiere>]
                                Between vvproj, fcpxml, xml, otio and edl, as that program reads it
  probe <file>                  Show what is in a media file
  tools [name] [--markdown]     List tools, or show one
  doctor                        Check what works on this machine
";

/// Runs a command. None when the first word is not one, so the caller can open a window.
pub fn run(args: &[String], name: &str) -> Option<ExitCode> {
    const COMMANDS: [&str; 19] = ["mcp", "connect", "disconnect", "config", "control", "ai", "call", "run", "export", "convert", "probe", "tools", "doctor", "help", "--help", "-h", "version", "--version", "-V"];
    let rest = args.get(1..).unwrap_or(&[]);
    if !COMMANDS.contains(&args.first()?.as_str()) {
        return None;
    }
    // A program with a window prints nothing on Windows until it joins the terminal.
    vv_launch::attach_console();
    if args.first().is_some_and(|a| a != "mcp") {
        quiet_pipes();
    }
    let done = match args.first().map(String::as_str)? {
        "mcp" => mcp(rest),
        "connect" => connect::connect(rest),
        "disconnect" => connect::disconnect(rest),
        "config" => config(rest),
        "control" => control(rest),
        "ai" => ai::run(rest),
        "call" => call(rest),
        "run" => script::run(rest),
        "export" => export(rest),
        "convert" => convert(rest),
        "probe" => probe(rest),
        "tools" => tools(rest),
        "doctor" => doctor(),
        "help" | "--help" | "-h" => {
            print!("{}\n{}", HELP.replace("{name}", name), ai::HELP);
            Ok(())
        }
        "version" | "--version" | "-V" => {
            println!("V-O-U-Y VIDEO {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => return None,
    };
    Some(match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    })
}

type Done = Result<(), String>;

/// Lets the program end without a message when the reader of its output is gone, as with `tools | head`.
fn quiet_pipes() {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn signal(number: i32, handler: usize) -> usize;
        }
        // SAFETY: 13 is SIGPIPE and 0 the default action. No handler of ours is involved.
        unsafe { signal(13, 0) };
    }
}

/// Options that take a value, flags, and the rest in order.
struct Options {
    values: Vec<(String, String)>,
    flags: Vec<String>,
    words: Vec<String>,
}

fn options(args: &[String], with_value: &[&str], flags: &[&str], maybe: &[&str]) -> Result<Options, String> {
    let mut o = Options { values: vec![], flags: vec![], words: vec![] };
    let mut i = 0;
    while i < args.len() {
        let Some(key) = args[i].strip_prefix("--") else {
            o.words.push(args[i].clone());
            i += 1;
            continue;
        };
        let (key, inline) = key.split_once('=').map_or((key, None), |(k, v)| (k, Some(v.to_string())));
        if with_value.contains(&key) || maybe.contains(&key) {
            let next = args.get(i + 1).filter(|n| !n.starts_with("--")).cloned();
            match inline.clone().or(next) {
                Some(v) => {
                    i += usize::from(inline.is_none());
                    o.values.push((key.into(), v));
                }
                None if maybe.contains(&key) => o.flags.push(key.into()),
                None => return Err(format!("--{key} needs a value.")),
            }
        } else if flags.contains(&key) {
            o.flags.push(key.into());
        } else {
            return Err(format!("There is no option --{key}. Use help to see them all."));
        }
        i += 1;
    }
    Ok(o)
}

impl Options {
    fn value(&self, key: &str) -> Option<&str> {
        self.values.iter().rev().find(|v| v.0 == key).map(|v| v.1.as_str())
    }
    fn all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> {
        self.values.iter().filter(move |v| v.0 == key).map(|v| v.1.as_str())
    }
    fn is(&self, key: &str) -> bool {
        self.flags.iter().any(|f| f == key)
    }
}

/// The agent whose key the program was started with. A key that belongs to no agent is an error, not an unnamed agent:
/// whoever set it meant to be someone.
fn agent_of_key(folders: &Folders) -> Result<Option<(AgentCard, String)>, String> {
    let Some(key) = std::env::var(KEY_VARIABLE).ok().map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()) else { return Ok(None) };
    let store = vv_connect::credentials::Store::open(folders.config.clone());
    match Identities::open(&store).check(&key) {
        Some(card) => Ok(Some((card, key))),
        None => Err(format!("The key in {KEY_VARIABLE} belongs to no agent. Make one with: config agent add \"Name\"")),
    }
}

fn mcp(args: &[String]) -> Done {
    let o = options(args, &["token", "project", "folder", "allow", "tools"], &["headless"], &["http"])?;
    let folders = Folders::standard();
    let listed = match o.value("tools") {
        None | Some("first") => Listed::First,
        Some("all") => Listed::All,
        Some(other) => return Err(format!("--tools does not know '{other}'. Use first or all.")),
    };
    let agent = agent_of_key(&folders)?;
    let http = o.is("http").then(|| "127.0.0.1:7333".to_string()).or(o.value("http").map(String::from));
    allowed(&o)?;
    if http.is_none() && !o.is("headless") && o.value("project").is_none() {
        match &agent {
            Some((card, _)) => eprintln!("This client is {}.", card.name),
            None => eprintln!("This client is an unnamed agent. In an open window it holds only what the person hands to it."),
        }
        waits_for_client();
        return bridge::run(bridge::Start { folders, agent, listed, permit: Box::new(move |app| permit(app, &o)) });
    }
    // SAFETY: nothing else runs yet that could read the environment.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let app = App::start(folders, false)?;
    app.set_listed(listed);
    permit(&app, &o)?;
    if let Some(p) = o.value("project") {
        app.session.open(Path::new(p)).map_err(|e| e.to_string())?;
    }
    app.servers.set_approvals(app.approvals.clone());
    app.servers.connect_all();
    let Some(address) = http else {
        let host = AgentHost::with(app.clone(), Entry::One(agent.map(|(card, _)| card)));
        waits_for_client();
        let done = vv_mcp::serve_stdio(host).map_err(|e| e.to_string());
        // The agent is gone. What it did not save is kept for the next time.
        if let Err(e) = app.session.keep_unsaved() {
            eprintln!("Unsaved work could not be kept: {e}");
        }
        app.servers.close();
        return done;
    };
    let address = if address.parse::<u16>().is_ok() { format!("127.0.0.1:{address}") } else { address };
    let token = o.value("token").map(String::from).or_else(|| std::env::var("VOUY_VIDEO_TOKEN").ok()).unwrap_or_else(vv_connect::credentials::token);
    // Each agent key is its agent. The token is one unnamed agent, for clients that have no key.
    let options = HttpOptions { address, keys: Some(vv_tools::door_keys(&app, &token, None)), ..Default::default() };
    let path = options.path.clone();
    let server = vv_mcp::serve_http(AgentHost::with(app.clone(), Entry::Door), options).map_err(|e| format!("The server could not start: {e}"))?;
    println!("http://{}{path}", server.address);
    println!("Authorization: Bearer {token}");
    let _ = std::io::stdout().flush();
    loop {
        std::thread::park();
    }
}

fn waits_for_client() {
    if std::io::stdin().is_terminal() {
        eprintln!("Waiting for an MCP client on standard input. Use help to see the options.");
    }
}

/// What --allow names.
fn allowed(o: &Options) -> Result<Vec<Scope>, String> {
    let words = o.all("allow").flat_map(|v| v.split(',')).map(str::trim).filter(|w| !w.is_empty());
    words.map(|word| vv_tools::parse_scope(word).ok_or_else(|| format!("--allow does not know '{word}'. Use files, overwrite, outside, network, spend or run."))).collect()
}

fn permit(app: &App, o: &Options) -> Done {
    let mut policy = Policy { folders: o.all("folder").map(PathBuf::from).collect(), ..app.approvals.policy() };
    for f in &policy.folders {
        std::fs::create_dir_all(f).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    policy.rules.extend(allowed(o)?.into_iter().map(|scope| (scope, Rule::Allow)));
    app.approvals.set_policy(policy);
    Ok(())
}

/// The program that agents have to start.
pub fn agent_program() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    // A program with a window cannot talk to a terminal on Windows. The small one next to it can.
    let console = exe.with_file_name("vouy-video-mcp.exe");
    Ok(if cfg!(windows) && console.is_file() { console } else { exe })
}

fn config(args: &[String]) -> Done {
    let exe = agent_program().map_err(|e| e.to_string())?;
    let settings = |key: Option<&str>| {
        let mut server = json!({ "command": exe, "args": ["mcp"] });
        if let Some(key) = key {
            server["env"] = json!({ KEY_VARIABLE: key });
        }
        serde_json::to_string_pretty(&json!({ "mcpServers": { "vouy-video": server } })).unwrap_or_default()
    };
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let agents = || Identities::open(&vv_connect::credentials::Store::open(Folders::standard().config));
    let shown = |card: &AgentCard, key: &str, what: &str| {
        println!("{what}\n\n  {key}\n\nThis key is shown once and kept nowhere. It is what makes a client this agent, so give it only to the app of this agent.\n");
        println!("For an app that starts the server as a program, add this to its MCP settings:\n{}\n", settings(Some(key)));
        println!("Over HTTP the key is the token:  Authorization: Bearer {key}");
        let _ = card;
    };
    match words.as_slice() {
        [] => {
            println!("{}", settings(None));
            eprintln!("\nAdd this to the MCP settings of your app. In Vouy that is ~/.vouy/mcp.json, in Claude Code .mcp.json.\nThe client is then an unnamed agent. To give it a name and a key of its own: config agent add \"Name\"");
            Ok(())
        }
        ["agent", "add", name] => {
            let (card, key) = agents().add(name).map_err(|e| e.to_string())?;
            shown(&card, &key, &format!("Agent {} \"{}\" was made (colour {}). Its key:", card.id, card.name, card.colour));
            Ok(())
        }
        ["agent", "key", name] => {
            let (card, key) = agents().renew(name).map_err(|e| e.to_string())?;
            shown(&card, &key, &format!("Agent {} \"{}\" has a new key. The old one stopped working:", card.id, card.name));
            Ok(())
        }
        ["agent", "remove", name] => {
            let card = agents().remove(name).map_err(|e| e.to_string())?;
            println!("Agent {} \"{}\" was removed. Its key stopped working.", card.id, card.name);
            Ok(())
        }
        ["agent"] | ["agent", "list"] => {
            let all = agents().list();
            for card in &all {
                println!("{:<4} {:<40} colour {}", card.id, card.name, card.colour);
            }
            if all.is_empty() {
                println!("No agents yet. Make one with: config agent add \"Name\"");
            }
            Ok(())
        }
        _ => Err("Use: config, config agent add <name>, config agent list, config agent key <name> or config agent remove <name>.".into()),
    }
}

/// The person's side of the work with agents, in the open app. Each action is one of the tools that only the person may use.
fn control(args: &[String]) -> Done {
    let o = options(args, &["json"], &[], &[])?;
    let (action, words) = match o.words.split_first() {
        Some((a, rest)) => (a.as_str(), rest),
        None => ("list", &[][..]),
    };
    let mut a = match o.value("json") {
        Some(t) => serde_json::from_str::<Map<String, Value>>(t).map_err(|e| format!("--json is not right: {e}"))?,
        None => Map::new(),
    };
    a.extend(pairs(words)?);
    let (tool, act) = match action {
        "list" | "hand_over" | "not_now" | "pause" | "resume" | "take_back" | "take_back_all" | "hand_back" | "yes" | "asks" | "answer" => ("person_hand", Some(action)),
        "looked" | "keep" | "ask" | "undo" | "undo_all" => ("person_review", Some(action)),
        "keep_version" => ("version_edit", Some("keep")),
        "remove_version" => ("version_edit", Some("remove")),
        "restore" | "restore_part" => ("version_edit", Some(action)),
        "note" if a.contains_key("action") => ("note_edit", None),
        "note" if a.contains_key("note") => ("note_edit", Some("answer")),
        "note" => ("note_edit", Some("add")),
        "changes" | "versions" | "notes" => (action, None),
        "status" => ("work_status", None),
        other => return Err(format!("control does not know '{other}'. Use help to see the actions.")),
    };
    if let Some(act) = act {
        a.insert("action".into(), act.into());
    }
    call_open(tool, a, false)
}

/// `name=value`, where the value may be JSON, or one JSON object with all of them.
pub(crate) fn pairs(words: &[String]) -> Result<Map<String, Value>, String> {
    if let [one] = words
        && let Ok(Value::Object(all)) = serde_json::from_str(one)
    {
        return Ok(all);
    }
    words
        .iter()
        .map(|w| {
            let (k, v) = w.split_once('=').ok_or_else(|| format!("'{w}' should look like name=value."))?;
            Ok((k.to_string(), serde_json::from_str(v).unwrap_or_else(|_| v.into())))
        })
        .collect()
}

/// A context that shows progress on the terminal and stops on Ctrl+C.
pub(crate) fn watch() -> CallContext {
    let mut cx = CallContext::detached();
    if std::io::stderr().is_terminal() {
        cx.progress = Arc::new(|at, of, note| {
            eprint!("\r\x1b[K{:>3.0}% {note}", at / of.unwrap_or(1.0) * 100.0);
        });
    } else {
        // In a log: one line now and then.
        let last = std::sync::Mutex::new(std::time::Instant::now());
        cx.progress = Arc::new(move |at, of, note| {
            let mut last = last.lock().unwrap();
            if last.elapsed().as_secs() >= 10 {
                *last = std::time::Instant::now();
                eprintln!("{:>3.0}% {note}", at / of.unwrap_or(1.0) * 100.0);
            }
        });
    }
    cx
}

pub(crate) fn clear() {
    if std::io::stderr().is_terminal() {
        eprint!("\r\x1b[K");
    }
}

pub(crate) fn start(project: Option<&str>) -> Result<Arc<App>, String> {
    // SAFETY: nothing else runs yet that could read the environment.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let app = App::start(Folders::standard(), false)?;
    if let Some(p) = project {
        app.session.open(Path::new(p)).map_err(|e| e.to_string())?;
    }
    Ok(app)
}

/// Prints text and saves pictures next to where the command runs.
pub(crate) fn show(name: &str, r: &ToolResult) -> Done {
    let mut pictures = 0;
    for c in &r.content {
        match c {
            Content::Text(t) if r.is_error => return Err(t.clone()),
            Content::Text(t) => println!("{t}"),
            Content::Image(data, _) => {
                pictures += 1;
                let file = format!("{name}-{pictures}.jpg");
                std::fs::write(&file, data).map_err(|e| e.to_string())?;
                println!("Saved {file}");
            }
            _ => {}
        }
    }
    if let Some(v) = r.structured.as_ref().filter(|_| !r.content.iter().any(|c| matches!(c, Content::Text(_)))) {
        println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
    }
    if r.is_error { Err("It did not work.".into()) } else { Ok(()) }
}

fn call(args: &[String]) -> Done {
    let o = options(args, &["project", "json"], &["save", "open"], &[])?;
    let (tool, words) = o.words.split_first().ok_or("Name a tool. Use tools to see them.")?;
    let mut a = match o.value("json") {
        Some(t) => serde_json::from_str::<Map<String, Value>>(t).map_err(|e| format!("--json is not right: {e}"))?,
        None => Map::new(),
    };
    a.extend(pairs(words)?);
    if o.is("open") {
        return call_open(tool, a, o.is("save"));
    }
    let app = start(o.value("project"))?;
    let cx = watch();
    let r = app.call("user", tool, &Value::Object(a), &cx);
    clear();
    show(tool, &r)?;
    if o.is("save") {
        app.session.save(None)?;
    }
    Ok(())
}

/// Calls a tool of the app that is running. The token of the door alone is the person: only programs of the person can
/// read it. With an agent's key in the environment the call is that agent's.
fn call_open(tool: &str, arguments: Map<String, Value>, save: bool) -> Done {
    let folders = Folders::standard();
    let door = Door::find(&folders).ok_or("The app is not open, or agents may not connect to it.")?;
    let bearer = agent_of_key(&folders)?.map_or(door.token.clone(), |(_, key)| key);
    let endpoint = vv_connect::Endpoint::Http {
        url: format!("http://{}{}", door.address, door.path),
        headers: [("Authorization".to_string(), format!("Bearer {bearer}"))].into(),
        oauth: false,
    };
    let keys = vv_connect::credentials::Store::open(folders.config.clone());
    let client = vv_connect::client::Client::connect(&endpoint, &keys).map_err(|e| e.to_string())?;
    let r = client.call(tool, Value::Object(arguments), &|_, _| true).map_err(|e| e.to_string())?;
    if r.is_error {
        return Err(r.text.join("\n"));
    }
    r.text.iter().for_each(|t| println!("{t}"));
    for (i, (data, _)) in r.media.iter().enumerate() {
        let file = format!("{tool}-{}.jpg", i + 1);
        std::fs::write(&file, data).map_err(|e| e.to_string())?;
        println!("Saved {file}");
    }
    if save {
        client.call("project_save", json!({}), &|_, _| true).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn export(args: &[String]) -> Done {
    let o = options(args, &["preset", "loudness", "sequence"], &["overwrite"], &[])?;
    let [project, file] = &o.words[..] else { return Err("Give a project and a file to write.".into()) };
    let app = start(Some(project))?;
    let mut a = json!({ "path": file, "overwrite": o.is("overwrite") });
    if let Some(p) = o.value("preset") {
        a["preset"] = p.into();
    }
    for k in ["loudness", "sequence"] {
        if let Some(v) = o.value(k) {
            a[k] = serde_json::from_str(v).map_err(|_| format!("--{k} needs a number."))?;
        }
    }
    let r = app.call("user", "export", &a, &watch());
    clear();
    show("export", &r)
}

fn convert(args: &[String]) -> Done {
    use vv_engine::interchange::{Format, Target};
    let o = options(args, &["for"], &[], &[])?;
    let target: Target = match o.value("for") {
        Some(t) => serde_json::from_value(t.replace('-', "_").into()).map_err(|_| format!("--for does not know '{t}'. Use any, resolve, final_cut or premiere."))?,
        None => Target::Any,
    };
    let [from, to] = &o.words[..] else { return Err("Give a timeline and a file to write.".into()) };
    let app = start(None)?;
    let from = Path::new(from);
    if from.extension().is_some_and(|e| e == vv_core::persist::EXTENSION) {
        app.session.open(from).map_err(|e| e.to_string())?;
    } else {
        let r = app.session.open_timeline(from).map_err(|e| e.to_string())?;
        println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
    }
    let to = Path::new(to);
    let ext = to.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext == vv_core::persist::EXTENSION {
        app.session.save(Some(to))?;
        return Ok(());
    }
    let f = Format::ALL.into_iter().find(|f| f.extension() == ext).ok_or_else(|| format!("'{ext}' is not a timeline format. Use vvproj, fcpxml, xml, otio or edl."))?;
    let r = app.session.export_timeline_for(f, target, app.session.project().active_sequence, to)?;
    println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
    Ok(())
}

fn probe(args: &[String]) -> Done {
    let file = args.first().ok_or("Give a file.")?;
    let m = vv_engine::media::describe(Path::new(file))?;
    println!("{}", serde_json::to_string_pretty(&m).unwrap_or_default());
    Ok(())
}

fn tools(args: &[String]) -> Done {
    let o = options(args, &[], &["markdown"], &[])?;
    let app = start(None)?;
    let all = app.all_tools();
    if o.is("markdown") {
        print!("{}", reference(&app, &all));
        return Ok(());
    }
    if let Some(name) = o.words.first() {
        let t = all.iter().find(|t| &t.name == name).ok_or_else(|| format!("There is no tool '{name}'."))?;
        println!("{}", serde_json::to_string_pretty(t).unwrap_or_default());
        return Ok(());
    }
    for t in &all {
        println!("{:<20} {}", t.name, t.description.split(". ").next().unwrap_or(""));
    }
    println!("\n{} tools", all.len());
    Ok(())
}

/// The tools as a Markdown page, group by group.
fn reference(app: &App, all: &[vv_mcp::Tool]) -> String {
    let first: Vec<String> = app.tools_for("an agent").into_iter().map(|t| t.name).collect();
    let mut out = format!(
        "# Tools\n\nMade with `vouy-video tools --markdown`. {} tools in {} groups.\n\nAn agent gets {} of them listed at first. The others are found with `tool_find` and run with `tool_run`, or listed after `tool_find` with `open`. `mcp --tools all` lists all of them.\n\nEvery tool that reads takes `skip` and `max_chars`. Every edit takes `dry_run` and `revision`. Times are seconds or timecode.\n",
        all.len(),
        vv_tools::groups().len(),
        first.len()
    );
    let mut group = "";
    for t in all {
        let of = vv_tools::group_of(&t.name);
        if of != group {
            group = of;
            let about = vv_tools::groups().iter().find(|g| g.0 == of).map_or("", |g| g.1);
            out.push_str(&format!("\n# Group: {of}\n\n{about}\n"));
        }
        let kind = if t.annotations.read_only_hint { "Reads only." } else { "Changes something." };
        let listed = if vv_tools::for_the_person(&t.name) {
            " For the person only: agents cannot run it."
        } else if first.contains(&t.name) {
            " In the first set."
        } else {
            ""
        };
        out.push_str(&format!("\n## {}\n\n{} {kind}{listed}\n", t.name, t.description));
        let needed = t.input_schema["required"].as_array().cloned().unwrap_or_default();
        let Some(p) = t.input_schema["properties"].as_object() else { continue };
        let own: Vec<(&String, &Value)> = p.iter().filter(|(name, _)| !["skip", "max_chars", "dry_run", "revision"].contains(&name.as_str())).collect();
        if own.is_empty() {
            continue;
        }
        out.push_str("\n| Argument | Type | About |\n| --- | --- | --- |\n");
        for (name, s) in own {
            let kind = match (&s["enum"], &s["type"]) {
                (Value::Array(e), _) => e.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
                (_, Value::String(t)) => t.clone(),
                (_, Value::Array(t)) => t.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" or "),
                _ => "any".into(),
            };
            let star = if needed.iter().any(|n| n == name) { ", required" } else { "" };
            let about = s["description"].as_str().unwrap_or("").replace('|', "\\|").replace('\n', " ");
            out.push_str(&format!("| `{name}` | {kind}{star} | {about} |\n"));
        }
    }
    out
}

fn doctor() -> Done {
    let folders = Folders::standard();
    println!("V-O-U-Y VIDEO {}", env!("CARGO_PKG_VERSION"));
    println!("Processors        {}", std::thread::available_parallelism().map_or(0, |n| n.get()));
    println!("Settings          {}", folders.config.display());
    println!("Data              {}", folders.data.display());
    for m in vv_ai::models::catalog() {
        let state = if m.bundled { "built in" } else if vv_ai::models::installed(&folders.models(), m.id) { "installed" } else { "not installed" };
        println!("Model             {:<28} {state}", m.id);
    }
    println!("Library           {} items", vv_library::assets().len());
    println!("Export presets    {}", vv_media::export_presets().len());
    println!("Open app          {}", if Door::find(&folders).is_some() { "running, agents can connect" } else { "not running" });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn options_are_split_from_words() {
        let o = options(&words("a.vvproj --http --allow files,spend out.mp4 --token=x=1"), &["allow", "token"], &[], &["http"]).unwrap();
        assert_eq!(o.words, ["a.vvproj", "out.mp4"]);
        assert!(o.is("http"));
        assert_eq!(o.value("allow"), Some("files,spend"));
        assert_eq!(o.value("token"), Some("x=1"));
        assert!(options(&words("--nope"), &[], &[], &[]).is_err());
        assert!(options(&words("--allow"), &["allow"], &[], &[]).is_err());
    }

    #[test]
    fn values_may_be_json() {
        assert_eq!(pairs(&[r#"{"name":"Two words"}"#.into()]).unwrap()["name"], "Two words");
        let p = pairs(&words(r#"clips=[1,2] name=Intro on=true"#)).unwrap();
        assert_eq!(Value::Object(p), json!({ "clips": [1, 2], "name": "Intro", "on": true }));
    }

    #[test]
    fn unknown_words_are_left_to_the_app() {
        assert!(run(&words("film.vvproj"), "x").is_none());
        assert!(run(&[], "x").is_none());
    }
}
