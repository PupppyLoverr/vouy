//! The command line. Everything here works without a window.

use crate::connect::{Server, VouyStatus, check_vouy, connect_vouy, status_vouy};
use crate::grants::{Access, Canvases, Grant, Grants, Level, keys_dir};
use crate::{endpoint, mcp};
use core_model::config::{Config, config_dir};
use core_model::{Id, brand, time};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

const USAGE: i32 = 2;

/// Carries out a command and returns the exit code. None means that the window
/// should start. `args` comes without the name of the program.
pub fn run(args: impl IntoIterator<Item = OsString>) -> Option<i32> {
    let mut desk = Desk {
        config_dir: config_dir(),
        out: Box::new(std::io::stdout()),
        problems: Box::new(std::io::stderr()),
        connect: connect_vouy,
        check: check_vouy,
        vouy: status_vouy,
    };
    desk.run(args.into_iter().collect())
}

/// The workspace that these arguments ask for with `--workspace`, or the usual
/// one.
pub fn workspace(args: impl IntoIterator<Item = OsString>) -> PathBuf {
    let mut args = Args(args.into_iter().collect());
    let asked = args.option("--workspace").ok().flatten();
    asked.map(PathBuf::from).unwrap_or_else(|| Config::load(&config_dir().join("config.json")).workspace_dir())
}

struct Args(Vec<OsString>);

impl Args {
    /// Takes out `--name value` or `--name=value`.
    fn option(&mut self, name: &str) -> Result<Option<OsString>, String> {
        let joined = format!("{name}=");
        let Some(at) = self.0.iter().position(|a| a == name || a.to_string_lossy().starts_with(&joined)) else {
            return Ok(None);
        };
        let found = self.0.remove(at);
        if found != *name {
            let text = found.to_str().ok_or_else(|| format!("Write {name} and its value as two words."))?;
            return Ok(Some(text[joined.len()..].into()));
        }
        let has_value = self.0.get(at).is_some_and(|v| !v.to_string_lossy().starts_with("--"));
        if has_value { Ok(Some(self.0.remove(at))) } else { Err(format!("{name} needs a value.")) }
    }

    fn text(&mut self, name: &str) -> Result<Option<String>, String> {
        let text = |v: OsString| v.into_string().map_err(|_| format!("The value of {name} is not readable text."));
        self.option(name)?.map(text).transpose()
    }

    fn level(&mut self, name: &str, usual: Level, least: Level) -> Result<Level, String> {
        let Some(text) = self.text(name)? else { return Ok(usual) };
        let level = Level::parse(&text).filter(|l| *l >= least);
        let choice = if least == Level::None { "none, view or edit" } else { "view or edit" };
        level.ok_or_else(|| format!("{name} can be {choice}, not \"{text}\"."))
    }

    fn flag(&mut self, name: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|a| a != name);
        self.0.len() < before
    }

    fn word(&mut self) -> Option<String> {
        let at = self.0.iter().position(|a| !a.to_string_lossy().starts_with('-'))?;
        Some(self.0.remove(at).to_string_lossy().into_owned())
    }

    fn end(self) -> Result<(), String> {
        match self.0.first() {
            Some(extra) => Err(format!("\"{}\" is not known here.", extra.to_string_lossy())),
            None => Ok(()),
        }
    }
}

enum Trouble {
    /// The command was not written as it should be.
    Usage(String),
    Failed(String),
}

impl From<String> for Trouble {
    fn from(problem: String) -> Self {
        Trouble::Failed(problem)
    }
}

struct Desk {
    config_dir: PathBuf,
    out: Box<dyn Write>,
    problems: Box<dyn Write>,
    connect: fn(&Server) -> Result<(), String>,
    check: fn() -> Result<(), String>,
    vouy: fn() -> VouyStatus,
}

impl Desk {
    fn run(&mut self, mut args: Vec<OsString>) -> Option<i32> {
        // A command can also stand behind the folder.
        let folder = match args.first()?.to_string_lossy() {
            option if option == "--workspace" => 2,
            option if option.starts_with("--workspace=") => 1,
            _ => 0,
        };
        if args.len() > folder {
            args.rotate_left(folder);
        }
        let first = args.first()?.to_string_lossy().into_owned();
        let rest = Args(args.into_iter().skip(1).collect());
        let done = match first.as_str() {
            "--help" | "-h" | "help" => {
                self.say(&help());
                Ok(())
            }
            "--version" | "-V" | "version" => {
                self.say(&format!("{} {}", brand::NAME, brand::VERSION));
                Ok(())
            }
            "mcp" => match self.mcp(rest) {
                Ok(options) => return Some(mcp::run(options)),
                Err(problem) => Err(Trouble::Usage(problem)),
            },
            "agents" => self.agents(rest),
            "status" => self.status(rest),
            _ if starts_the_window(&first) => return None,
            _ if Path::new(&first).is_dir() => {
                Err(Trouble::Usage("To open a folder, write --workspace before it.".into()))
            }
            _ => Err(Trouble::Usage(format!("\"{first}\" is not a command."))),
        };
        Some(match done {
            Ok(()) => 0,
            Err(Trouble::Usage(problem)) => {
                let hint = format!("Try \"{} --help\".", brand::SLUG);
                let _ = writeln!(self.problems, "{}: {problem} {hint}", brand::SLUG);
                USAGE
            }
            Err(Trouble::Failed(problem)) => {
                let _ = writeln!(self.problems, "{}: {problem}", brand::SLUG);
                1
            }
        })
    }

    /// A closed pipe is no reason to fail.
    fn say(&mut self, line: &str) {
        let _ = writeln!(self.out, "{line}");
    }

    fn config_path(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }

    fn folder(&self, args: &mut Args) -> Result<PathBuf, String> {
        let folder = args.option("--workspace")?.map(PathBuf::from);
        let folder = folder.unwrap_or_else(|| Config::load(&self.config_path()).workspace_dir());
        std::path::absolute(&folder).map_err(|e| format!("{} cannot be used: {e}.", folder.display()))
    }

    fn mcp(&self, mut args: Args) -> Result<mcp::Options, String> {
        let workspace = self.folder(&mut args)?;
        let grant = args.text("--grant")?;
        args.end()?;
        let grant = grant.map(|g| Id::parse(&g).ok_or(format!("\"{g}\" is not the id of an agent."))).transpose()?;
        Ok(mcp::Options { workspace, config_dir: self.config_dir.clone(), grant })
    }

    fn agents(&mut self, mut args: Args) -> Result<(), Trouble> {
        let workspace = self.folder(&mut args).map_err(Trouble::Usage)?;
        match args.word().as_deref() {
            Some("list") | None => self.list(&workspace, args),
            Some("add") => self.add(&workspace, args),
            Some("revoke") => self.revoke(&workspace, args),
            Some(other) => Err(Trouble::Usage(format!("agents has no \"{other}\"."))),
        }
    }

    fn list(&mut self, workspace: &Path, args: Args) -> Result<(), Trouble> {
        args.end().map_err(Trouble::Usage)?;
        let grants = Grants::of(workspace);
        if let Some(problem) = grants.problem() {
            return Err(Trouble::Failed(problem));
        }
        let active: Vec<Grant> = grants.list().into_iter().filter(Grant::is_active).collect();
        if active.is_empty() {
            self.say("No agent has access.");
        }
        for grant in active {
            let used = grant.last_used.map(|at| time::local(at).strftime("%Y-%m-%d %H:%M").to_string());
            let used = used.map_or("never used".into(), |at| format!("last used {at}"));
            self.say(&format!("{}  {}  {}, {used}", grant.id, grant.name, may(&grant.access)));
        }
        Ok(())
    }

    fn add(&mut self, workspace: &Path, mut args: Args) -> Result<(), Trouble> {
        let mut read = || -> Result<_, String> {
            let access = Access {
                canvases: canvases(args.text("--canvases")?)?,
                level: args.level("--level", Level::View, Level::View)?,
                may_delete: args.flag("--may-delete"),
                tasks: args.level("--tasks", Level::None, Level::None)?,
                notes: args.level("--notes", Level::None, Level::None)?,
            };
            let connect = match args.text("--connect")? {
                None => false,
                Some(host) if host == "vouy" => true,
                Some(host) => return Err(format!("--connect can be vouy, not \"{host}\".")),
            };
            let name = args.word().ok_or("Give the agent a name, for example \"Vouy\".")?;
            Ok((access, connect, name))
        };
        let (access, connect, name) = read().map_err(Trouble::Usage)?;
        args.end().map_err(Trouble::Usage)?;
        if access.may_delete && access.level < Level::Edit {
            return Err(Trouble::Usage("--may-delete needs --level edit.".into()));
        }
        if !workspace.join("workspace.json").is_file() {
            let text = format!("There is no workspace in {}. Open {} once first.", workspace.display(), brand::NAME);
            return Err(Trouble::Failed(text));
        }
        if let Canvases::Only(list) = &access.canvases
            && let Some(id) = list.iter().find(|id| !workspace.join("canvases").join(id.as_str()).is_dir())
        {
            return Err(Trouble::Failed(format!("There is no canvas {id} in {}.", workspace.display())));
        }

        let keys = keys_dir(&self.config_dir);
        let grants = Grants::of(workspace);
        let grant = grants.add(&name, access, &keys)?;
        let server = Server::new(workspace, &grant.id).map_err(|e| e.to_string());
        let connected = match &server {
            Ok(server) if connect => (self.connect)(server),
            Ok(_) => Ok(()),
            Err(problem) => Err(problem.clone()),
        };
        let done = connected.and_then(|()| self.turn_on());
        if let Err(problem) = done {
            grants.revoke(&grant.id, &keys)?;
            return Err(Trouble::Failed(problem));
        }
        self.say(&format!("{} has access: {}.", grant.name, may(&grant.access)));
        self.say(&format!(
            "Its id is {}. To take the access away: {} agents revoke {}",
            grant.id,
            brand::SLUG,
            grant.id
        ));
        match server {
            Ok(_) if connect => match (self.check)() {
                Ok(()) => self.say("Vouy knows how to start it. Open a new Vouy session to use it."),
                Err(problem) => return Err(Trouble::Failed(problem)),
            },
            Ok(server) => {
                self.say("Add this to the settings of the agent:");
                self.say(&serde_json::to_string_pretty(&server.snippet()).unwrap_or_default());
            }
            Err(_) => {}
        }
        Ok(())
    }

    fn turn_on(&mut self) -> Result<(), String> {
        let path = self.config_path();
        let mut config = Config::load(&path);
        if config.agents_enabled {
            return Ok(());
        }
        config.agents_enabled = true;
        config.save(&path).map_err(|e| format!("The settings could not be saved: {e}."))?;
        self.say(&format!("Agents are turned on now. If {0} is open, go back to its window once.", brand::NAME));
        Ok(())
    }

    fn revoke(&mut self, workspace: &Path, mut args: Args) -> Result<(), Trouble> {
        let Some(who) = args.word() else {
            return Err(Trouble::Usage("Say which agent, by its id or name.".into()));
        };
        args.end().map_err(Trouble::Usage)?;
        let grants = Grants::of(workspace);
        if let Some(problem) = grants.problem() {
            return Err(Trouble::Failed(problem));
        }
        let active: Vec<Grant> = grants.list().into_iter().filter(Grant::is_active).collect();
        let found = active.iter().find(|g| g.id.as_str() == who).or_else(|| active.iter().find(|g| g.name == who));
        let Some(grant) = found else {
            return Err(Trouble::Failed(format!("No agent with the id or name \"{who}\" has access.")));
        };
        grants.revoke(&grant.id, &keys_dir(&self.config_dir))?;
        self.say(&format!("{} has no access any more.", grant.name));
        Ok(())
    }

    fn status(&mut self, mut args: Args) -> Result<(), Trouble> {
        let workspace = self.folder(&mut args).map_err(Trouble::Usage)?;
        args.end().map_err(Trouble::Usage)?;
        let there = if !workspace.join("workspace.json").is_file() {
            "not created yet".to_string()
        } else if endpoint::is_served(&workspace) {
            format!("open in {}", brand::NAME)
        } else {
            "ready".to_string()
        };
        self.say(&format!("{} {}", brand::NAME, brand::VERSION));
        self.say(&format!("Workspace: {} ({there})", workspace.display()));
        let on = Config::load(&self.config_path()).agents_enabled;
        self.say(if on { "Agents: turned on" } else { "Agents: turned off" });
        let grants = Grants::of(&workspace);
        let names: Vec<String> = grants.list().into_iter().filter(Grant::is_active).map(|g| g.name).collect();
        self.say(&match grants.problem() {
            Some(problem) => format!("With access: {problem}"),
            None if names.is_empty() => "With access: none".into(),
            None => format!("With access: {}", names.join(", ")),
        });
        self.say(&match (self.vouy)() {
            VouyStatus::Missing => "Vouy: not found".into(),
            VouyStatus::Failed { problem } => format!("Vouy: {problem}"),
            VouyStatus::TooOld { version } => format!("Vouy: {version}, too old to be connected"),
            VouyStatus::Found { version, connected: true } => format!("Vouy: {version}, connected"),
            VouyStatus::Found { version, connected: false } => format!("Vouy: {version}, not connected"),
        });
        Ok(())
    }
}

/// The option of the window, and what macOS adds by itself.
fn starts_the_window(first: &str) -> bool {
    first == "--workspace" || first.starts_with("--workspace=") || first.starts_with("-psn_")
}

fn canvases(text: Option<String>) -> Result<Canvases, String> {
    let Some(text) = text.filter(|t| t != "all") else { return Ok(Canvases::All) };
    let ids = text.split(',').map(str::trim).filter(|id| !id.is_empty());
    let ids = ids.map(|id| Id::parse(id).ok_or(format!("\"{id}\" is not the id of a canvas.")));
    ids.collect::<Result<Vec<Id>, _>>().map(Canvases::Only)
}

fn may(access: &Access) -> String {
    let canvases = match &access.canvases {
        Canvases::All => "all canvases".to_string(),
        Canvases::Only(list) if list.len() == 1 => "1 canvas".into(),
        Canvases::Only(list) => format!("{} canvases", list.len()),
    };
    let mut parts = vec![format!("{canvases}: {}", access.level.label())];
    if access.may_delete {
        parts.push("may remove objects".into());
    }
    parts.push(format!("tasks: {}", access.tasks.label()));
    parts.push(format!("notes: {}", access.notes.label()));
    parts.join(", ")
}

fn help() -> String {
    let (name, slug) = (brand::NAME, brand::SLUG);
    format!(
        "{name}. {tagline}.

Usage: {slug} [--workspace FOLDER]     open the window
       {slug} status                   show the workspace and who has access
       {slug} agents list              show the agents with access
       {slug} agents add NAME          give an agent access
       {slug} agents revoke ID         take access away
       {slug} mcp --grant ID           serve an agent on standard input and output

Options of \"agents add\":
  --canvases all|ID,ID       which canvases it can use (all)
  --level view|edit          what it can do with them (view)
  --may-delete               let it remove objects without asking you
  --tasks none|view|edit     tasks, with projects and events to look at (none)
  --notes none|view|edit     notes and documents (none)
  --connect vouy             tell Vouy how to start {name}

Every command takes --workspace FOLDER.",
        tagline = brand::TAGLINE
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grants::read_key;
    use crate::testing::{open, scratch};
    use core_model::canvas::Info;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Page(Arc<Mutex<Vec<u8>>>);

    impl Write for Page {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    struct Room {
        dir: PathBuf,
        config_dir: PathBuf,
        connect: fn(&Server) -> Result<(), String>,
        check: fn() -> Result<(), String>,
    }

    impl Room {
        fn new() -> Self {
            Self { dir: scratch("cli"), config_dir: scratch("cli-config"), connect: |_| Ok(()), check: || Ok(()) }
        }

        /// The exit code, what was said and what was wrong.
        fn run(&self, args: &[&str]) -> (Option<i32>, String, String) {
            let (out, problems) = (Page::default(), Page::default());
            let mut desk = Desk {
                config_dir: self.config_dir.clone(),
                out: Box::new(out.clone()),
                problems: Box::new(problems.clone()),
                connect: self.connect,
                check: self.check,
                vouy: || VouyStatus::Found { version: "0.0.20".into(), connected: false },
            };
            let args = args.iter().map(OsString::from);
            let code = desk.run(args.collect());
            let text = |page: Page| String::from_utf8(page.0.lock().unwrap().clone()).unwrap();
            (code, text(out), text(problems))
        }

        fn here(&self, args: &[&str]) -> (Option<i32>, String, String) {
            let dir = self.dir.to_str().unwrap();
            self.run(&[args, &["--workspace", dir]].concat())
        }

        fn grants(&self) -> Vec<Grant> {
            Grants::of(&self.dir).list()
        }
    }

    #[test]
    fn the_window_starts_unless_a_command_is_given() {
        let room = Room::new();
        let dir = room.dir.to_str().unwrap();
        for args in [vec![], vec!["--workspace", dir], vec!["-psn_0_12"]] {
            assert_eq!(room.run(&args).0, None, "{args:?}");
        }
        assert!(room.run(&[dir]).2.contains("write --workspace before it"));
        let joined = format!("--workspace={dir}");
        for folder in [vec!["--workspace", dir], vec![joined.as_str()]] {
            let (code, out, _) = room.run(&[&folder[..], &["status"]].concat());
            assert!(code == Some(0) && out.contains(dir), "{out}");
        }
        for args in [vec!["--no-such"], vec!["agent"], vec!["agents", "steal"], vec!["status", "now"], vec![dir]] {
            let (code, out, problem) = room.run(&args);
            assert_eq!((code, out.as_str()), (Some(2), ""), "{args:?}");
            assert!(problem.starts_with("aevora: ") && problem.contains("--help"), "{problem}");
        }
        assert!(room.run(&["--help"]).1.contains("aevora agents add NAME"));
        assert_eq!(room.run(&["--version"]).1, format!("Aevora {}\n", brand::VERSION));
    }

    #[test]
    fn an_agent_is_added_listed_and_removed() {
        let room = Room::new();
        assert!(room.here(&["agents", "add", "Vouy"]).2.contains("no workspace"));
        let canvas = open(&room.dir).boards.create(Info::new("Plan"));
        let (code, out, _) = room.here(&["agents", "add", "Vouy"]);
        assert_eq!(code, Some(0));
        assert!(Config::load(&room.config_dir.join("config.json")).agents_enabled);
        let grant = &room.grants()[0];
        let secret = read_key(&keys_dir(&room.config_dir), &grant.id).unwrap();
        assert!(out.contains(grant.id.as_str()) && out.contains("mcpServers") && !out.contains(&secret), "{out}");
        assert_eq!(
            (grant.access.level, grant.access.tasks, grant.access.may_delete),
            (Level::View, Level::None, false)
        );

        let more =
            ["--level=edit", "--may-delete", "--tasks", "edit", "--notes", "view", "--canvases", canvas.as_str()];
        assert_eq!(room.here(&[&["agents", "add", "Vouy"], &more[..]].concat()).0, Some(0));
        let expected = Access {
            canvases: Canvases::Only(vec![canvas]),
            level: Level::Edit,
            may_delete: true,
            tasks: Level::Edit,
            notes: Level::View,
        };
        assert_eq!((&room.grants()[1].access, room.grants()[1].name.as_str()), (&expected, "Vouy 2"));
        let list = room.here(&["agents", "list"]).1;
        assert_eq!(list.lines().count(), 2);
        assert!(list.contains("1 canvas: edit, may remove objects, tasks: edit, notes: view, never used"), "{list}");

        assert!(room.here(&["status"]).1.contains("With access: Vouy, Vouy 2"));
        assert_eq!(room.here(&["agents", "revoke", grant.id.as_str()]).1, "Vouy has no access any more.\n");
        assert_eq!(room.here(&["agents", "revoke", "Vouy 2"]).0, Some(0));
        assert_eq!(room.here(&["agents", "revoke", "Vouy 2"]).0, Some(1));
        assert_eq!(room.here(&["agents"]).1, "No agent has access.\n");
        assert_eq!(read_key(&keys_dir(&room.config_dir), &grant.id), None);
    }

    #[test]
    fn an_agent_that_could_not_be_connected_gets_no_access() {
        let mut room = Room::new();
        drop(open(&room.dir));
        room.connect = |server| {
            assert!(server.workspace.is_absolute());
            Err("Vouy was not found.".into())
        };
        let (code, _, problem) = room.here(&["agents", "add", "Vouy", "--connect", "vouy"]);
        assert_eq!((code, problem.as_str()), (Some(1), "aevora: Vouy was not found.\n"));
        assert!(room.grants().iter().all(|g| !g.is_active()));
        assert!(!Config::load(&room.config_dir.join("config.json")).agents_enabled);
        room.connect = |_| Ok(());
        assert!(room.here(&["agents", "add", "Vouy", "--connect", "vouy"]).1.contains("new Vouy session"));
        room.check = || Err("Vouy could not start Aevora: no such file".into());
        let (code, out, problem) = room.here(&["agents", "add", "Vouy", "--connect", "vouy"]);
        assert!(code == Some(1) && out.contains("has access") && problem.contains("no such file"));
    }

    #[test]
    fn a_wrong_option_changes_nothing() {
        let room = Room::new();
        drop(open(&room.dir));
        for args in [
            vec!["--level", "none"],
            vec!["--level"],
            vec!["--tasks", "all"],
            vec!["--canvases", "../x"],
            vec!["--connect", "other"],
            vec!["--may-delete"],
            vec!["--admin"],
            vec!["Second"],
        ] {
            assert_eq!(room.here(&[&["agents", "add", "Vouy"], &args[..]].concat()).0, Some(2), "{args:?}");
        }
        assert_eq!(room.here(&["agents", "add", "Vouy", "--canvases", "c_none"]).0, Some(1));
        assert_eq!(room.here(&["agents", "add"]).0, Some(2));
        assert_eq!(room.here(&["mcp", "--grant", "a/b"]).0, Some(2));
        assert!(room.grants().is_empty());
    }

    #[test]
    fn the_status_tells_what_is_there() {
        let room = Room::new();
        let status = room.here(&["status"]).1;
        assert!(status.contains("(not created yet)") && status.contains("Agents: turned off"), "{status}");
        assert!(status.contains("With access: none") && status.contains("Vouy: 0.0.20, not connected"), "{status}");
        assert!(!room.dir.join("workspace.json").exists());
    }
}
