//! The user's server list and the live connections to it.

use super::{Ask, Browser, Client, Options, RemoteResult, http, import, oauth};
use crate::credentials::{Store, write_private};
use crate::permissions::{Approvals, Scope};
use crate::redact::redact;
use crate::{ConnectError, Endpoint, Result, Server, ServerState, Status};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

type Listener = Arc<dyn Fn() + Send + Sync>;

/// What the user must see before a program is started for the first time.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    pub server: String,
    /// The whole command line, not shortened.
    pub command_line: String,
    /// Names of the settings the program gets. Values are not shown.
    pub settings: Vec<String>,
    /// Things that deserve a second look.
    pub warnings: Vec<String>,
    /// Stands for exactly this command. Give it back to `approve`.
    pub fingerprint: String,
}

/// Keeps the user's server list, connects in the background and saves changes.
#[derive(Clone)]
pub struct Manager {
    inner: Arc<Inner>,
}

struct Inner {
    file: PathBuf,
    credentials: Arc<Store>,
    entries: Mutex<Vec<Entry>>,
    listeners: Mutex<Vec<Listener>>,
    browser: Mutex<Option<Browser>>,
    ask: Mutex<Option<Ask>>,
    approvals: Mutex<Option<Arc<Approvals>>>,
    /// Programs known to stop when asked for the newest revision, by fingerprint.
    legacy: Mutex<std::collections::HashSet<String>>,
}

struct Entry {
    server: Server,
    /// The entry as it was in the file, with settings of other programs.
    raw: Map<String, Value>,
    state: ServerState,
    client: Option<Arc<Client>>,
    /// What the server asked for when it refused a call. The next sign-in needs it.
    challenge: Option<String>,
    /// Goes up with every connect and disconnect, so that a late result of an older try is dropped.
    turn: u64,
}

impl Entry {
    fn new(server: Server, raw: Map<String, Value>) -> Self {
        let state = ServerState { name: server.name.clone(), ..Default::default() };
        Entry { server, raw, state, client: None, challenge: None, turn: 0 }
    }

    fn set(&mut self, status: Status, message: impl Into<String>) {
        self.state.status = status;
        self.state.message = message.into();
        if status != Status::Connected {
            self.state.server = None;
            self.state.protocol = None;
            self.state.tools.clear();
        }
    }

    /// Takes note when a connection ended by itself.
    fn look(&mut self) {
        if let Some(why) = self.client.as_ref().and_then(|c| c.ended()) {
            self.client = None;
            let text =
                if why.is_empty() { "The connection ended. Connect again.".to_owned() } else { format!("The connection ended. The last message was: {why}") };
            self.set(Status::Failed, text);
        }
    }
}

impl Manager {
    /// `file` uses the common `mcpServers` format, so entries can be pasted from other tools.
    pub fn open(file: PathBuf, credentials: Arc<Store>) -> Result<Manager> {
        let list = match std::fs::read_to_string(&file) {
            Ok(text) if text.trim().is_empty() => vec![],
            Ok(text) => import::read_own(&text)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(ConnectError::Invalid(format!("Could not read {}: {e}.", file.display()))),
        };
        let inner = Inner {
            file,
            credentials,
            entries: Mutex::new(list.into_iter().map(|(server, raw)| Entry::new(server, raw)).collect()),
            listeners: Default::default(),
            browser: Default::default(),
            ask: Default::default(),
            approvals: Default::default(),
            legacy: Default::default(),
        };
        Ok(Manager { inner: Arc::new(inner) })
    }

    pub fn servers(&self) -> Vec<Server> {
        self.inner.entries.lock().iter().map(|e| e.server.clone()).collect()
    }

    pub fn states(&self) -> Vec<ServerState> {
        self.inner
            .entries
            .lock()
            .iter_mut()
            .map(|e| {
                e.look();
                e.state.clone()
            })
            .collect()
    }

    /// Called when a server or its state changes.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.inner.listeners.lock().push(Arc::new(f));
    }

    /// How to open an address in the user's browser, for the sign-in.
    pub fn set_browser(&self, open: impl Fn(&str) -> bool + Send + Sync + 'static) {
        *self.inner.browser.lock() = Some(Arc::new(open));
    }

    /// How to show a question of a server. Without this, servers are told that no questions are possible.
    pub fn set_ask(&self, ask: impl Fn(super::Question) -> super::Answer + Send + Sync + 'static) {
        *self.inner.ask.lock() = Some(Arc::new(ask));
    }

    /// Who decides about tools that are not on the allowed list. Without this, `call` answers `NeedsApproval` for them.
    pub fn set_approvals(&self, approvals: Arc<Approvals>) {
        *self.inner.approvals.lock() = Some(approvals);
    }

    /// Adds or replaces a server. Keys in it move to the credential store. A changed connection is closed first.
    pub fn save(&self, server: Server) -> Result<()> {
        let mut server = server;
        server.name = server.name.trim().to_owned();
        if server.name.is_empty() || server.name.chars().count() > 64 || server.name.chars().any(char::is_control) {
            return Err(ConnectError::Invalid("Give the server a name of up to 64 characters.".into()));
        }
        match &server.endpoint {
            Endpoint::Stdio { command, .. } if command.trim().is_empty() => {
                return Err(ConnectError::Invalid("Enter the command that starts the server.".into()));
            }
            Endpoint::Http { url, .. } => http::check_address(url)?,
            _ => {}
        }
        import::hide_keys(&mut server, &self.inner.credentials)?;
        let closed = {
            let mut entries = self.inner.entries.lock();
            let mut closed = None;
            match entries.iter_mut().find(|e| e.server.name == server.name) {
                Some(entry) => {
                    if entry.server.endpoint != server.endpoint || !server.enabled {
                        entry.turn += 1;
                        closed = entry.client.take();
                        entry.set(Status::Off, "");
                    }
                    entry.server = server;
                }
                None => entries.push(Entry::new(server, Map::new())),
            }
            self.inner.write(&entries)?;
            closed
        };
        if let Some(client) = closed {
            client.close();
        }
        self.inner.tell();
        Ok(())
    }

    /// Removes a server with its connection, its keys, its sign-in and its approval.
    pub fn remove(&self, name: &str) -> Result<()> {
        let entry = {
            let mut entries = self.inner.entries.lock();
            let Some(at) = entries.iter().position(|e| e.server.name == name) else { return Ok(()) };
            let entry = entries.remove(at);
            self.inner.write(&entries)?;
            entry
        };
        if let Some(client) = entry.client {
            client.close();
        }
        let store = &self.inner.credentials;
        let own = format!("mcp.{name}.");
        for key in store.names().into_iter().filter(|n| n.starts_with(&own)) {
            let _ = store.remove(&key);
        }
        if let Endpoint::Http { url, .. } = &entry.server.endpoint {
            oauth::forget(store, url);
        }
        let _ = self.inner.set_approval(name, None);
        self.inner.tell();
        Ok(())
    }

    /// Reads servers from pasted JSON without connecting. Nothing is saved. Give each wanted server to `save`.
    pub fn import(&self, json: &str) -> Result<Vec<Server>> {
        self.import_with_notes(json).map(|(servers, _)| servers)
    }

    /// Like `import`, with plain sentences about everything that could not be taken over.
    pub fn import_with_notes(&self, json: &str) -> Result<(Vec<Server>, Vec<String>)> {
        import::read(json)
    }

    /// What to show before a program is started, or None when it is already approved or no program is involved.
    pub fn review(&self, name: &str) -> Option<Review> {
        let server = self.inner.server(name)?;
        let review = review(&server)?;
        (!self.inner.is_approved(&review)).then_some(review)
    }

    /// Records that the user saw this exact command and allows it. Changing the command makes it ask again.
    pub fn approve(&self, name: &str, fingerprint: &str) -> Result<()> {
        let now =
            self.inner.server(name).as_ref().and_then(review).ok_or_else(|| ConnectError::Invalid(format!("There is no program to approve for {name}.")))?;
        if now.fingerprint != fingerprint {
            return Err(ConnectError::Invalid("The command changed in the meantime. Look at it again.".into()));
        }
        self.inner.set_approval(name, Some(fingerprint))?;
        self.inner.update(name, |e| {
            if e.state.status == Status::NeedsApproval {
                e.set(Status::Off, "");
            }
        });
        Ok(())
    }

    /// Connects and lists tools. Blocks; call it from a worker thread.
    /// The result is also in `states`, with `NeedsApproval` or `NeedsSignIn` when the user has to act first.
    pub fn connect(&self, name: &str) -> Result<ServerState> {
        self.inner.connect(name, None)
    }

    /// Connects, and opens the browser when the server wants a sign-in. Blocks until the user is done there.
    pub fn sign_in(&self, name: &str) -> Result<ServerState> {
        let browser = self.inner.browser.lock().clone().ok_or_else(|| ConnectError::Invalid("A sign-in needs the app window.".into()))?;
        self.inner.connect(name, Some(browser))
    }

    /// Forgets the sign-in for a server and ends the connection.
    pub fn sign_out(&self, name: &str) {
        if let Some(Server { endpoint: Endpoint::Http { url, .. }, .. }) = self.inner.server(name) {
            oauth::forget(&self.inner.credentials, &url);
        }
        self.disconnect(name);
    }

    /// Uses a client ID that the user got from the sign-in service, for services that do not accept new apps by themselves.
    /// `issuer` is the address of the sign-in service.
    pub fn set_sign_in_app(&self, issuer: &str, client_id: &str, client_secret: Option<&str>) -> Result<()> {
        let host = super::host_of(issuer);
        if host.is_empty() || client_id.trim().is_empty() {
            return Err(ConnectError::Invalid("Enter the address of the sign-in service and the client ID.".into()));
        }
        oauth::set_app(&self.inner.credentials, &host, client_id, client_secret)
    }

    /// Connects every enabled server, each on its own thread, and returns at once.
    pub fn connect_all(&self) {
        for server in self.servers().into_iter().filter(|s| s.enabled) {
            self.connect_in_background(&server.name);
        }
    }

    pub fn connect_in_background(&self, name: &str) {
        // Said at once, so that a caller who looks now waits for this connection instead of starting another one.
        self.inner.update(name, |e| {
            if e.state.status == Status::Off {
                e.set(Status::Connecting, "Connecting");
            }
        });
        let (inner, name) = (self.inner.clone(), name.to_owned());
        // The outcome is in the state.
        std::thread::spawn(move || drop(inner.connect(&name, None)));
    }

    pub fn disconnect(&self, name: &str) {
        let mut client = None;
        self.inner.update(name, |e| {
            e.turn += 1;
            client = e.client.take();
            e.set(Status::Off, "");
        });
        if let Some(client) = client {
            client.close();
        }
    }

    /// Ends all connections and waits for programs to stop. For the end of the app.
    pub fn close(&self) {
        let clients: Vec<Arc<Client>> = self
            .inner
            .entries
            .lock()
            .iter_mut()
            .filter_map(|e| {
                e.turn += 1;
                e.set(Status::Off, "");
                e.client.take()
            })
            .collect();
        std::thread::scope(|s| clients.iter().for_each(|c| drop(s.spawn(|| c.close()))));
        self.inner.tell();
    }

    /// Adds a tool to the list that runs without asking, or takes it off.
    pub fn allow_tool(&self, server: &str, tool: &str, allow: bool) -> Result<()> {
        {
            let mut entries = self.inner.entries.lock();
            let entry = entries.iter_mut().find(|e| e.server.name == server).ok_or_else(|| unknown(server))?;
            entry.server.allowed_tools.retain(|t| t != tool);
            if allow {
                entry.server.allowed_tools.push(tool.to_owned());
            }
            self.inner.write(&entries)?;
        }
        self.inner.tell();
        Ok(())
    }

    /// Calls a tool. A tool that is not on the allowed list asks the approvals first, and answers `NeedsApproval` without them.
    pub fn call(&self, server: &str, tool: &str, arguments: Value, progress: &dyn Fn(f64, &str) -> bool) -> Result<RemoteResult> {
        self.call_as("The assistant", server, tool, arguments, progress)
    }

    /// Like `call`, with the name of the agent that wants it, for the question and the rules.
    pub fn call_as(&self, who: &str, server: &str, tool: &str, arguments: Value, progress: &dyn Fn(f64, &str) -> bool) -> Result<RemoteResult> {
        let entry = self.inner.server(server).ok_or_else(|| unknown(server))?;
        if !entry.allowed_tools.iter().any(|t| t == tool) {
            let approvals = self.inner.approvals.lock().clone().ok_or(ConnectError::NeedsApproval)?;
            let (scope, cost) = self.inner.scope(&entry, tool);
            let detail = crate::net::shorten(&arguments.to_string(), 1500);
            approvals.check(who, scope, &format!("Use {tool} from {server}"), &detail, cost, &|| !progress(0.0, "Waiting for your answer"))?;
        }
        self.call_approved(server, tool, arguments, progress)
    }

    /// Calls a tool without asking, for callers that have already asked the user. Connects again when the connection was lost.
    pub fn call_approved(&self, server: &str, tool: &str, arguments: Value, progress: &dyn Fn(f64, &str) -> bool) -> Result<RemoteResult> {
        let live = |name: &str| {
            let mut entries = self.inner.entries.lock();
            let entry = entries.iter_mut().find(|e| e.server.name == name)?;
            entry.look();
            entry.client.clone()
        };
        let client = match live(server) {
            Some(client) => client,
            None => {
                if self.states().iter().any(|s| s.name == server && s.status == Status::NeedsSignIn) {
                    return Err(ConnectError::Refused(format!("Sign in to {server} in Connections first.")));
                }
                self.connect(server)?;
                live(server).ok_or_else(|| ConnectError::Unreachable { who: server.to_owned(), reason: "the connection ended.".into() })?
            }
        };
        let known = self.inner.entries.lock().iter().find(|e| e.server.name == server).is_some_and(|e| e.state.tools.iter().any(|t| t.name == tool));
        if !known {
            return Err(ConnectError::Invalid(format!("{server} has no tool called {tool}.")));
        }
        let result = client.call(tool, arguments, progress);
        match &result {
            Err(e @ ConnectError::Unreachable { .. }) => self.inner.failed(server, &client, Status::Failed, e.to_string()),
            Err(ConnectError::Unauthorized { .. }) => {
                let (status, text) = self.inner.locked(server);
                self.inner.failed(server, &client, status, text);
            }
            _ => {}
        }
        if client.tools_changed() {
            let (inner, name) = (self.inner.clone(), server.to_owned());
            std::thread::spawn(move || {
                if let Ok(tools) = client.tools() {
                    inner.update(&name, |e| {
                        if e.client.as_ref().is_some_and(|c| Arc::ptr_eq(c, &client)) {
                            e.state.tools = tools;
                        }
                    });
                }
            });
        }
        result
    }

    /// The live connection of a server, for reading resources.
    pub fn client(&self, name: &str) -> Option<Arc<Client>> {
        self.inner.entries.lock().iter().find(|e| e.server.name == name)?.client.clone()
    }
}

fn unknown(name: &str) -> ConnectError {
    ConnectError::Invalid(format!("There is no server called {name}."))
}

impl Inner {
    fn server(&self, name: &str) -> Option<Server> {
        self.entries.lock().iter().find(|e| e.server.name == name).map(|e| e.server.clone())
    }

    fn update(&self, name: &str, change: impl FnOnce(&mut Entry)) {
        if let Some(entry) = self.entries.lock().iter_mut().find(|e| e.server.name == name) {
            change(entry);
        }
        self.tell();
    }

    fn tell(&self) {
        let listeners = self.listeners.lock().clone();
        listeners.iter().for_each(|f| f());
    }

    fn write(&self, entries: &[Entry]) -> Result<()> {
        // Other settings in the same file stay as they are.
        let mut all: Map<String, Value> = std::fs::read(&self.file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let servers: Map<String, Value> = entries.iter().map(|e| (e.server.name.clone(), Value::Object(import::entry(&e.server, &e.raw)))).collect();
        all.insert("mcpServers".into(), Value::Object(servers));
        write_private(&self.file, &serde_json::to_vec_pretty(&all).unwrap_or_default()).map_err(|e| crate::net::unwritable(&self.file, &e))
    }

    /// Approvals live in a file of their own, so that a pasted or synced server list can never bring them along.
    fn approval_file(&self) -> PathBuf {
        self.file.with_extension("approved.json")
    }

    fn approvals_saved(&self) -> BTreeMap<String, String> {
        std::fs::read(self.approval_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn is_approved(&self, review: &Review) -> bool {
        self.approvals_saved().get(&review.server) == Some(&review.fingerprint)
    }

    fn set_approval(&self, name: &str, fingerprint: Option<&str>) -> Result<()> {
        let mut all = self.approvals_saved();
        match fingerprint {
            Some(f) => all.insert(name.to_owned(), f.to_owned()),
            None => all.remove(name),
        };
        let file = self.approval_file();
        if fingerprint.is_none() && !file.exists() {
            return Ok(());
        }
        write_private(&file, &serde_json::to_vec_pretty(&all).unwrap_or_default()).map_err(|e| crate::net::unwritable(&file, &e))
    }

    /// The state for a server that refused the caller: a sign-in, or a wrong key.
    fn locked(&self, name: &str) -> (Status, String) {
        let has_key = self.server(name).is_some_and(|s| matches!(s.endpoint, Endpoint::Http { oauth: false, headers, .. } if headers.keys().any(|k| k.eq_ignore_ascii_case("authorization") || crate::redact::names_a_secret(k))));
        if has_key {
            (Status::Failed, format!("{name} refused the key. Enter it again."))
        } else {
            (Status::NeedsSignIn, format!("Sign in to {name} to use it."))
        }
    }

    fn failed(&self, name: &str, client: &Arc<Client>, status: Status, message: String) {
        self.update(name, |e| {
            if e.client.as_ref().is_some_and(|c| Arc::ptr_eq(c, client)) {
                e.client = None;
                e.challenge = client.challenge.lock().clone();
                e.set(status, message);
            }
        });
    }

    /// What a tool may do at worst, as far as anyone can tell, and what is known about the cost.
    fn scope(&self, server: &Server, tool: &str) -> (Scope, Option<&'static str>) {
        const UNKNOWN: &str = "The server does not say what this costs. It may use credits of your account there.";
        let read_only =
            self.entries.lock().iter().find(|e| e.server.name == server.name).is_some_and(|e| e.state.tools.iter().any(|t| t.name == tool && t.read_only));
        let has_account = match &server.endpoint {
            Endpoint::Http { .. } => true,
            Endpoint::Stdio { env, args, .. } => env.values().chain(args).any(|v| v.contains("credential:")),
        };
        if has_account && !read_only { (Scope::Spend, Some(UNKNOWN)) } else { (Scope::Network, None) }
    }

    fn connect(&self, name: &str, browser: Option<Browser>) -> Result<ServerState> {
        let server = self.server(name).ok_or_else(|| unknown(name))?;
        let program = review(&server);
        if let Some(review) = &program
            && !self.is_approved(review)
        {
            self.update(name, |e| e.set(Status::NeedsApproval, format!("This starts a program on your computer: {}", review.command_line)));
            return Err(ConnectError::NeedsApproval);
        }
        let mut turn = 0;
        let mut old = None;
        let mut challenge = None;
        let waiting = if browser.is_some() { "Finish the sign-in in your browser." } else { "Connecting" };
        self.update(name, |e| {
            e.turn += 1;
            turn = e.turn;
            old = e.client.take();
            challenge = e.challenge.clone().filter(|_| browser.is_some());
            e.set(Status::Connecting, waiting);
        });
        if let Some(old) = old {
            old.close();
        }
        let fingerprint = program.map(|r| r.fingerprint).unwrap_or_default();
        let wanted = |inner: &Inner| inner.entries.lock().iter().any(|e| e.server.name == name && e.turn == turn);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let options = Options {
            name: name.to_owned(),
            browser,
            ask: self.ask.lock().clone(),
            legacy: self.legacy.lock().contains(&fingerprint),
            cancelled: Arc::new(move || flag.load(SeqCst)),
            ..Default::default()
        };
        let result = self.watched(&stop, &wanted, || {
            let client = Client::connect_after(&server.endpoint, &self.credentials, options, challenge)?;
            let tools = client.tools()?;
            Ok((client, tools))
        });
        if let Ok((client, _)) = &result
            && client.stopped_on_probe()
        {
            self.legacy.lock().insert(fingerprint);
        }
        let mut entries = self.entries.lock();
        let Some(entry) = entries.iter_mut().find(|e| e.server.name == name && e.turn == turn) else { return Err(ConnectError::Cancelled) };
        let answer = match result {
            Ok((client, tools)) => {
                entry.set(Status::Connected, client.notes().join(" "));
                entry.state.server = client.server();
                entry.state.protocol = Some(client.protocol());
                entry.state.tools = tools;
                entry.client = Some(Arc::new(client));
                entry.challenge = None;
                Ok(entry.state.clone())
            }
            Err(e) => {
                let (status, text) = match &e {
                    ConnectError::Unauthorized { .. } => {
                        drop(entries);
                        let locked = self.locked(name);
                        entries = self.entries.lock();
                        locked
                    }
                    ConnectError::Cancelled => (Status::Off, String::new()),
                    other => (Status::Failed, redact(&other.to_string())),
                };
                if let Some(entry) = entries.iter_mut().find(|e| e.server.name == name && e.turn == turn) {
                    entry.set(status, text);
                }
                Err(e)
            }
        };
        drop(entries);
        self.tell();
        answer
    }

    /// Runs `work` and raises the stop flag once nobody wants the result any more.
    fn watched<T>(&self, stop: &AtomicBool, wanted: &(dyn Fn(&Inner) -> bool + Sync), work: impl FnOnce() -> Result<T>) -> Result<T> {
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(SeqCst) {
                    if !wanted(self) {
                        stop.store(true, SeqCst);
                        return;
                    }
                    std::thread::park_timeout(crate::net::TICK);
                }
            });
            let result = work();
            done.store(true, SeqCst);
            result
        })
    }
}

fn review(server: &Server) -> Option<Review> {
    let Endpoint::Stdio { command, args, env } = &server.endpoint else { return None };
    let command_line = std::iter::once(command).chain(args).map(|a| quote(a)).collect::<Vec<_>>().join(" ");
    let all = format!("{} {command_line} {}", command.to_ascii_lowercase(), env.values().cloned().collect::<Vec<_>>().join(" "));
    let program = Path::new(command).file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut warnings = vec![];
    if matches!(program.as_str(), "sudo" | "doas" | "su" | "runas" | "pkexec") || all.contains("sudo ") {
        warnings.push("It asks for administrator rights.".to_owned());
    }
    if all.contains("rm -r") || all.contains("rm -f") || all.contains("rmdir") || all.contains("del /") || all.contains("mkfs") {
        warnings.push("It can delete files.".to_owned());
    }
    if [".ssh", ".aws", ".gnupg", "keychain", "id_rsa", ".netrc"].iter().any(|p| all.contains(p)) {
        warnings.push("It points at a folder with keys or passwords.".to_owned());
    }
    if matches!(program.as_str(), "sh" | "bash" | "zsh" | "fish" | "cmd" | "powershell" | "pwsh") {
        warnings.push("It runs a shell, which can start anything.".to_owned());
    }
    if all.contains("curl ") || all.contains("wget ") || all.contains("| sh") {
        warnings.push("It downloads and may run something from the internet.".to_owned());
    }
    if matches!(program.as_str(), "npx" | "bunx" | "uvx" | "pipx" | "pnpx") {
        warnings.push("It downloads the program from the internet, in its newest version unless one is named.".to_owned());
    }
    let home = std::env::home_dir().map(|h| h.to_string_lossy().into_owned()).filter(|h| h.len() > 1);
    let whole = |a: &str| {
        let a = a.trim_end_matches(['/', '\\']);
        a.is_empty() || a == "~" || a == "%USERPROFILE%" || a.len() == 2 && a.ends_with(':') || home.as_deref().is_some_and(|h| h.trim_end_matches(['/', '\\']) == a)
    };
    if args.iter().any(|a| !a.is_empty() && whole(a)) {
        warnings.push("It gets access to your whole home folder or disk.".to_owned());
    }
    if ["LD_PRELOAD", "DYLD_INSERT_LIBRARIES", "NODE_OPTIONS", "PYTHONSTARTUP", "PATH"].iter().any(|k| env.contains_key(*k)) {
        warnings.push("It changes how programs are loaded.".to_owned());
    }
    let exact = json!([server.name, command, args, env]).to_string();
    let digest = ring::digest::digest(&ring::digest::SHA256, exact.as_bytes());
    Some(Review {
        server: server.name.clone(),
        command_line,
        settings: env.keys().cloned().collect(),
        warnings,
        fingerprint: digest.as_ref().iter().map(|b| format!("{b:02x}")).collect(),
    })
}

/// Shows an argument so that its borders are clear and nothing in it is hidden.
fn quote(text: &str) -> String {
    let plain = !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=@,+%~\\".contains(c));
    if plain { text.to_owned() } else { format!("{text:?}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(command: &str, args: &[&str]) -> Server {
        let args = args.iter().map(|a| (*a).to_owned()).collect();
        Server { name: "p".into(), endpoint: Endpoint::Stdio { command: command.into(), args, env: BTreeMap::new() }, enabled: true, allowed_tools: vec![] }
    }

    #[test]
    fn a_review_hides_nothing() {
        let r = review(&program("npx", &["-y", "a b", "\u{202e}x\n", ""])).unwrap();
        assert_eq!(r.command_line, "npx -y \"a b\" \"\\u{202e}x\\n\" \"\"");
        assert!(r.warnings[0].contains("downloads"));
        assert_ne!(r.fingerprint, review(&program("npx", &["-y a b"])).unwrap().fingerprint);
        for (command, args, part) in [
            ("sudo", &["x"][..], "administrator"),
            ("bash", &["-c", "rm -rf /tmp/x"][..], "delete"),
            ("x", &["/home/me/.ssh"][..], "keys"),
            ("x", &["/"][..], "whole"),
        ] {
            let all = review(&program(command, args)).unwrap().warnings.join(" ");
            assert!(all.contains(part), "{command}: {all}");
        }
        assert!(review(&program("/opt/tool/server", &["--stdio"])).unwrap().warnings.is_empty());
    }
}
