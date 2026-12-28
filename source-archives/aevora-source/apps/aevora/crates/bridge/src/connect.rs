//! Tells an agent host how to start the MCP server. Vouy is told through its
//! own command, never by touching its files. Only a person starts this, and
//! because it runs another program it must not run on the thread of the window.

use crate::ops::{clean_line, cut};
use core_model::{Id, brand, config, fsx};
use serde_json::{Value, json};
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const COMMAND: &str = "vouy";
const PATIENCE: Duration = Duration::from_secs(20);
/// For output that is still on its way when the command has ended.
const LAST_WORDS: Duration = Duration::from_millis(300);
const MAX_OUTPUT: u64 = 1024 * 1024;
/// Of what another program said, for a person to read.
const SAID_CHARS: usize = 200;
const NOT_FOUND: &str = "Vouy was not found on this computer.";
const NOT_UNDERSTOOD: &str = "Vouy gave an answer that cannot be read. Update it, then try again.";

/// What an agent host has to start. The secret is not part of it: the server
/// reads it from its private file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub exe: PathBuf,
    pub workspace: PathBuf,
    pub grant: Id,
}

impl Server {
    pub fn new(workspace: &Path, grant: &Id) -> io::Result<Self> {
        let workspace = fsx::plain_path(&std::path::absolute(workspace)?);
        Ok(Self { exe: own_exe()?, workspace, grant: grant.clone() })
    }

    fn args(&self) -> [OsString; 5] {
        let workspace = self.workspace.clone().into_os_string();
        ["mcp".into(), "--workspace".into(), workspace, "--grant".into(), self.grant.as_str().into()]
    }

    /// The entry that most agent hosts take in their settings file.
    pub fn snippet(&self) -> Value {
        let args: Vec<_> = self.args().iter().map(|a| a.to_string_lossy().into_owned()).collect();
        let mut entry = json!({"command": self.exe.to_string_lossy(), "args": args});
        if let Some((name, value)) = settings_folder() {
            entry["env"] = json!({name: value});
        }
        json!({"mcpServers": {brand::SLUG: entry}})
    }
}

/// An AppImage runs from a folder that is gone when it ends, so its own file is
/// the one to start.
fn own_exe() -> io::Result<PathBuf> {
    let image = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file());
    image.map_or_else(std::env::current_exe, Ok)
}

/// An agent host starts the server with few variables, so a settings folder
/// that was chosen with one has to be passed on.
fn settings_folder() -> Option<(String, String)> {
    brand::env("CONFIG_DIR").map(|dir| (format!("{}_CONFIG_DIR", brand::ENV_PREFIX), dir))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VouyStatus {
    Missing,
    /// It is there but could not be asked, with a sentence for the person.
    Failed {
        problem: String,
    },
    /// It cannot manage MCP servers from the command line yet.
    TooOld {
        version: String,
    },
    Found {
        version: String,
        connected: bool,
    },
}

pub fn status_vouy() -> VouyStatus {
    Vouy::find().map_or(VouyStatus::Missing, |v| v.status())
}

/// What Vouy has written down about this app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// The grant that Vouy starts it with. It may belong to another workspace.
    pub grant: Option<Id>,
    /// Why Vouy could not start it, as a sentence for the person.
    pub problem: Option<String>,
}

/// Lets Vouy start this app once and reads the entry it has. An error means
/// that Vouy could not be asked.
pub fn vouy_entry() -> Result<Entry, String> {
    Vouy::find().ok_or(NOT_FOUND)?.entry()
}

/// Adds this app to Vouy, in place of an older entry. An error is a sentence
/// for the person.
pub fn connect_vouy(server: &Server) -> Result<(), String> {
    let missing = "Vouy was not found on this computer. Install it, or use the settings for other agents.";
    Vouy::find().ok_or(missing)?.connect(server)
}

/// Lets Vouy start this app once and ask for its tools.
pub fn check_vouy() -> Result<(), String> {
    Vouy::find().ok_or(NOT_FOUND)?.check()
}

/// False when Vouy did not know this app.
pub fn disconnect_vouy() -> Result<bool, String> {
    Vouy::find().map_or(Ok(false), |v| v.disconnect())
}

/// The `vouy` command of this computer.
struct Vouy(PathBuf);

struct Output {
    ok: bool,
    out: String,
    problem: String,
}

impl Vouy {
    fn find() -> Option<Self> {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        let path = var("PATH").unwrap_or_default();
        let mut usual: Vec<PathBuf> = var("VOUY_BIN").map(PathBuf::from).into_iter().collect();
        if cfg!(windows) {
            usual.extend(var("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("Programs/vouy/bin")));
        } else {
            let home = config::home();
            usual.extend([home.join(".local/bin"), "/usr/local/bin".into(), "/opt/homebrew/bin".into()]);
        }
        Self::find_in(&path, usual)
    }

    fn find_in(path: &OsStr, usual: Vec<PathBuf>) -> Option<Self> {
        let name = format!("{COMMAND}{}", std::env::consts::EXE_SUFFIX);
        let folders = std::env::split_paths(path).chain(usual);
        folders.filter(|d| d.is_absolute()).map(|d| d.join(&name)).find(|p| is_program(p)).map(Self)
    }

    fn run(&self, args: &[OsString]) -> Result<Output, String> {
        let mut command = Command::new(&self.0);
        // Away from any project, which could add servers of its own.
        command.args(args).current_dir(config::home()).env("VOUY_AUTO_UPGRADE", "0").env("NO_COLOR", "1");
        run(&mut command, PATIENCE).map_err(|e| format!("Vouy could not be asked: {e}."))
    }

    fn mcp(&self, args: &[&str]) -> Result<Output, String> {
        let args: Vec<OsString> = std::iter::once("mcp").chain(args.iter().copied()).map(Into::into).collect();
        self.run(&args)
    }

    /// Nothing when what it says cannot be a version.
    fn version(&self) -> Option<String> {
        let said = self.run(&["--version".into()]).ok()?.out;
        let version = said.split_whitespace().last()?;
        let digits = version.split('.').next()?;
        let fits = version.len() <= 40 && version.contains('.') && digits.parse::<u32>().is_ok();
        fits.then(|| version.chars().filter(char::is_ascii_graphic).collect())
    }

    /// Whether this app is an entry of the person's own list. None when this
    /// Vouy has no such list.
    fn knows_us(&self) -> Result<Option<bool>, String> {
        let list = self.mcp(&["list", "--json"])?;
        let list: Value = serde_json::from_str(&list.out).unwrap_or_default();
        let ours = |s: &Value| s["name"] == brand::SLUG && s["source"] == "profile";
        Ok(list["servers"].as_array().map(|servers| servers.iter().any(ours)))
    }

    fn status(&self) -> VouyStatus {
        let known = match self.knows_us() {
            Ok(known) => known,
            Err(problem) => return VouyStatus::Failed { problem },
        };
        match (known, self.version()) {
            (_, None) => VouyStatus::Failed { problem: NOT_UNDERSTOOD.into() },
            (Some(connected), Some(version)) => VouyStatus::Found { version, connected },
            (None, Some(version)) => VouyStatus::TooOld { version },
        }
    }

    fn connect(&self, server: &Server) -> Result<(), String> {
        let Some(known) = self.knows_us()? else {
            return Err(self.version().map_or(NOT_UNDERSTOOD.into(), |version| {
                format!("This Vouy ({version}) is too old to be connected. Update it, then try again.")
            }));
        };
        if known {
            self.remove()?;
        }
        let mut args: Vec<OsString> = ["mcp", "add", "--global"].map(Into::into).into();
        if let Some((name, value)) = settings_folder() {
            args.extend(["--env".into(), literal(format!("{name}={value}").into())]);
        }
        args.extend([brand::SLUG.into(), "--".into(), literal(server.exe.clone().into_os_string())]);
        args.extend(server.args().map(literal));
        let added = self.run(&args)?;
        if added.ok { Ok(()) } else { Err(format!("Vouy did not add {}: {}", brand::NAME, added.problem)) }
    }

    fn check(&self) -> Result<(), String> {
        self.entry()?.problem.map_or(Ok(()), Err)
    }

    fn entry(&self) -> Result<Entry, String> {
        let shown = self.mcp(&["show", brand::SLUG, "--json"])?;
        let entry: Value = serde_json::from_str(&shown.out).unwrap_or_default();
        let why = entry["error"].as_str().or(entry["status"].as_str()).unwrap_or(&shown.problem);
        let problem =
            (entry["status"] != "ready").then(|| format!("Vouy could not start {}: {}", brand::NAME, said(why)));
        let mut words = entry["command"].as_str().unwrap_or("").split_whitespace().rev();
        let last = words.next().and_then(Id::parse);
        Ok(Entry { grant: last.filter(|_| words.next() == Some("--grant")), problem })
    }

    fn disconnect(&self) -> Result<bool, String> {
        match self.knows_us()? {
            Some(true) => self.remove().map(|()| true),
            _ => Ok(false),
        }
    }

    fn remove(&self) -> Result<(), String> {
        let removed = self.mcp(&["remove", "--global", brand::SLUG])?;
        if removed.ok { Ok(()) } else { Err(format!("Vouy did not remove {}: {}", brand::NAME, removed.problem)) }
    }
}

/// Vouy puts variables in place of `${NAME}`, also in the name of a folder.
fn literal(argument: OsString) -> OsString {
    match argument.to_str() {
        Some(text) if text.contains("${") => text.replace("${", "$${").into(),
        _ => argument,
    }
}

fn is_program(path: &Path) -> bool {
    let Ok(about) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    let runs = std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let runs = true;
    about.is_file() && runs
}

fn run(command: &mut Command, patience: Duration) -> io::Result<Output> {
    #[cfg(windows)]
    {
        const NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, NO_WINDOW);
    }
    let until = Instant::now() + patience;
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let out = child.stdout.take().map(collect);
    let problem = child.stderr.take().map(collect);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "it did not answer in time"));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let read = |parts: Option<Receiver<Vec<u8>>>| {
        let parts = parts.into_iter().flat_map(|p| std::iter::from_fn(move || p.recv_timeout(LAST_WORDS).ok()));
        String::from_utf8_lossy(&parts.flatten().collect::<Vec<u8>>()).trim().to_string()
    };
    let (out, problem) = (read(out), read(problem));
    let problem = said(if problem.is_empty() { &out } else { &problem });
    Ok(Output { ok: status.success(), out, problem })
}

/// What another program said, as one line that fits into a sentence.
fn said(text: &str) -> String {
    let start: String = text.chars().take(SAID_CHARS * 4).collect();
    match clean_line(&start) {
        line if line.is_empty() => "it did not say why".into(),
        line => cut(&line, SAID_CHARS),
    }
}

/// Sends what comes in piece by piece, because a program that was started by
/// the command may keep the pipe open after its end.
fn collect(pipe: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (out, parts) = channel();
    std::thread::spawn(move || {
        let mut pipe = pipe.take(MAX_OUTPUT);
        let mut buffer = [0u8; 8 * 1024];
        while let Ok(n @ 1..) = pipe.read(&mut buffer) {
            if out.send(buffer[..n].to_vec()).is_err() {
                return;
            }
        }
    });
    parts
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::scratch;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Mutex, MutexGuard};

    /// A file cannot be started while another test, which starts a program at
    /// this moment, still has it open for writing.
    static ONE: Mutex<()> = Mutex::new(());

    /// Behaves like the MCP commands of Vouy and writes down how it was called.
    const FAKE: &str = r#"#!/bin/sh
cd "$(dirname "$0")" || exit 9
for a in "$@"; do printf '[%s]' "$a" >> calls; done; echo >> calls
case "$1 $2" in
"--version ") echo "vouy 0.0.20" ;;
"mcp list")
  if [ -f entry ]; then source=profile; else source=project; fi
  echo '{"servers":[{"name":"other","source":"profile"},{"name":"aevora","source":"'$source'"}]}' ;;
"mcp add")
  if [ -f entry ] || [ -f broken ]; then echo "Couldn't add aevora: that name is already in the file" >&2; exit 1; fi
  echo yes > entry ;;
"mcp remove") rm entry || exit 1 ;;
"mcp show")
  if [ -f entry ]; then echo '{"status":"ready","command":"/a mcp --workspace /b --grant g_1"}'; else echo '{"status":"failed","error":"no such file"}'; exit 1; fi ;;
*) echo "requires an interactive terminal" >&2; exit 1 ;;
esac
"#;

    struct Fake {
        dir: PathBuf,
        _alone: MutexGuard<'static, ()>,
    }

    impl Fake {
        fn new(script: &str) -> Self {
            let alone = ONE.lock().unwrap_or_else(|e| e.into_inner());
            let dir = scratch("fake vouy");
            std::fs::write(dir.join(COMMAND), script).unwrap();
            std::fs::set_permissions(dir.join(COMMAND), std::fs::Permissions::from_mode(0o755)).unwrap();
            Self { dir, _alone: alone }
        }

        fn vouy(&self) -> Vouy {
            Vouy::find_in(self.dir.as_os_str(), Vec::new()).unwrap()
        }

        fn calls(&self) -> Vec<String> {
            let calls = std::fs::read_to_string(self.dir.join("calls")).unwrap_or_default();
            let _ = std::fs::remove_file(self.dir.join("calls"));
            calls.lines().map(String::from).collect()
        }
    }

    fn server() -> Server {
        Server {
            exe: "/opt/My Apps/aevora".into(),
            workspace: "/home/a b/$(x)".into(),
            grant: Id::parse("g_1").unwrap(),
        }
    }

    #[test]
    fn connecting_passes_real_arguments_and_replaces_an_old_entry() {
        let fake = Fake::new(FAKE);
        let vouy = fake.vouy();
        let version = "0.0.20".to_string();
        assert_eq!(vouy.status(), VouyStatus::Found { version: version.clone(), connected: false });
        fake.calls();
        let add = "[mcp][add][--global][aevora][--][/opt/My Apps/aevora]\
                   [mcp][--workspace][/home/a b/$(x)][--grant][g_1]";
        assert_eq!(vouy.connect(&server()), Ok(()));
        assert_eq!(fake.calls(), ["[mcp][list][--json]", add]);
        assert_eq!(vouy.connect(&server()), Ok(()));
        assert_eq!(fake.calls(), ["[mcp][list][--json]", "[mcp][remove][--global][aevora]", add]);
        assert_eq!(vouy.status(), VouyStatus::Found { version, connected: true });
        assert_eq!(vouy.check(), Ok(()));
        assert_eq!(vouy.entry(), Ok(Entry { grant: Id::parse("g_1"), problem: None }));
        assert_eq!((vouy.disconnect(), vouy.disconnect()), (Ok(true), Ok(false)));
        assert_eq!(vouy.check(), Err("Vouy could not start Aevora: no such file".into()));
        std::fs::write(fake.dir.join("broken"), "").unwrap();
        let problem = vouy.connect(&server()).unwrap_err();
        assert!(problem.starts_with("Vouy did not add Aevora: Couldn't add"), "{problem}");
    }

    #[test]
    fn an_old_vouy_is_named_as_such() {
        let fake = Fake::new("#!/bin/sh\n[ \"$1\" = --version ] && echo 0.0.3 && exit\nexit 1\n");
        let vouy = fake.vouy();
        assert_eq!(vouy.status(), VouyStatus::TooOld { version: "0.0.3".into() });
        assert!(vouy.connect(&server()).unwrap_err().contains("(0.0.3) is too old"));
        assert_eq!(vouy.disconnect(), Ok(false));
    }

    #[test]
    fn a_vouy_that_fails_or_talks_nonsense_is_not_called_too_old() {
        let says = |script: &str| {
            let fake = Fake::new(script);
            let vouy = fake.vouy();
            (vouy.status(), vouy.connect(&server()))
        };
        let noise = "#!/bin/sh\ni=0; while [ $i -lt 3000 ]; do printf 'x%s' $i; i=$((i+1)); done\n";
        for script in [noise, "#!/bin/sh\nexit 7\n", "#!/bin/sh\nprintf '\\033[31m\\377\\000{\\n'\n"] {
            let (status, connected) = says(script);
            let VouyStatus::Failed { problem } = status else { panic!("{script}: {status:?}") };
            for text in [&problem, &connected.unwrap_err()] {
                assert!(text.starts_with("Vouy ") && text.chars().count() < 300, "{text}");
                assert!(!text.contains("too old") && !text.chars().any(char::is_control), "{text:?}");
            }
        }
        // What it complains about is cut to one line that can be read.
        let long = FAKE.replace(
            "echo \"Couldn't add aevora: that name is already in the file\" >&2",
            "yes 'a b' | head -n 90000 >&2",
        );
        assert_ne!(long, FAKE);
        let fake = Fake::new(&long);
        std::fs::write(fake.dir.join("broken"), "").unwrap();
        let problem = fake.vouy().connect(&server()).unwrap_err();
        assert!(problem.starts_with("Vouy did not add Aevora: a b a b") && problem.len() < 300, "{problem}");
    }

    #[test]
    fn a_command_that_hangs_is_stopped_and_one_left_behind_is_not_waited_for() {
        let fake = Fake::new("#!/bin/sh\n[ \"$1\" = hang ] && exec sleep 30\nsleep 5 &\necho done\n");
        let since = Instant::now();
        let hung = run(Command::new(fake.vouy().0).arg("hang"), Duration::from_millis(200));
        assert_eq!(hung.err().unwrap().kind(), io::ErrorKind::TimedOut);
        let left = run(&mut Command::new(fake.vouy().0), PATIENCE).unwrap();
        assert_eq!((left.ok, left.out.as_str()), (true, "done"));
        assert!(since.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn only_a_program_in_an_absolute_folder_counts() {
        let fake = Fake::new(FAKE);
        let plain = scratch("no program");
        std::fs::write(plain.join(COMMAND), "text").unwrap();
        std::fs::create_dir(scratch("folder").join(COMMAND)).unwrap();
        assert!(Vouy::find_in(plain.as_os_str(), vec!["relative".into()]).is_none());
        assert_eq!(Vouy::find_in(plain.as_os_str(), vec![fake.dir.clone()]).unwrap().0, fake.dir.join(COMMAND));
        assert!(Vouy::find_in(OsStr::new(""), Vec::new()).is_none());
    }

    #[test]
    fn the_entry_for_other_hosts_names_the_command_and_no_secret() {
        let entry = &server().snippet()["mcpServers"]["aevora"];
        assert_eq!(entry["command"], "/opt/My Apps/aevora");
        assert_eq!(entry["args"], json!(["mcp", "--workspace", "/home/a b/$(x)", "--grant", "g_1"]));
        let server = Server::new(Path::new("here"), &Id::new("g")).unwrap();
        assert!(server.exe.is_absolute() && server.workspace.is_absolute());
    }

    #[test]
    fn a_folder_that_looks_like_a_variable_stays_a_folder() {
        let fake = Fake::new(FAKE);
        let server = Server { workspace: "/home/${HOME}/$x/${".into(), ..server() };
        assert_eq!(fake.vouy().connect(&server), Ok(()));
        assert!(fake.calls()[1].contains("[--workspace][/home/$${HOME}/$x/$${]"));
    }
}
