//! MCP servers the editor uses: adding them, looking at them before they start, their tools, and what they reported.

use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui::{AnyElement, App, ClipboardItem, Context, IntoElement, Render, Window, div, prelude::*, px};
use vv_connect::registry::suggestions;
use vv_connect::{Endpoint, Server, ServerState, Status};

use super::super::assistant::desk::{desk, now};
use super::{Sign, intro, note, opened, opens, state, status_name, text_box};
use crate::agents;
use crate::commands::complain;
use crate::names::ago;
use crate::file_dialog::Want;
use crate::files;
use crate::forms::{self, Fields};
use crate::kit::{self, says};
use crate::theme::Theme;
use crate::ui::{Item, Look, Place, Tone, answer, button, choice, dialog, h, icon_button, item, nth, open_menu, scroll_area, segmented, spacer, submenu, toast, toggle, v};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Side {
    #[default]
    Tools,
    Log,
}

pub struct Servers {
    open: Option<String>,
    side: Side,
    /// Servers that were listed before, to open a new one.
    known: Vec<String>,
}

/// Splits a command as a shell does: spaces part the words, and quotes hold them together.
pub fn split(line: &str) -> Result<Vec<String>, &'static str> {
    let mut out = vec![];
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in line.trim().chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => out.extend(word.take()),
            (None, c) => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err("A quotation mark is missing at the end.");
    }
    out.extend(word);
    Ok(out)
}

/// Reads `NAME=value` lines, or `Name: value` for headers.
pub fn settings(text: &str, sign: char) -> Result<BTreeMap<String, String>, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            l.split_once(sign)
                .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                .filter(|(k, _)| !k.is_empty())
                .ok_or_else(|| format!("\"{l}\" should look like Name{sign}value."))
        })
        .collect()
}

/// A name for a server, from its command or address.
pub fn name_for(endpoint: &Endpoint, taken: &[String]) -> String {
    let base = match endpoint {
        Endpoint::Http { url, .. } => {
            let host = url.split("://").nth(1).unwrap_or(url).split(['/', ':']).next().unwrap_or_default();
            let parts: Vec<&str> = host.split('.').filter(|p| !matches!(*p, "www" | "mcp" | "api")).collect();
            if host.chars().all(|c| c.is_ascii_digit() || c == '.') { "server".to_owned() } else { parts.first().copied().unwrap_or("server").to_owned() }
        }
        Endpoint::Stdio { command, args, .. } => {
            let runner = matches!(command.as_str(), "npx" | "uvx" | "bunx" | "node" | "python" | "python3" | "pipx" | "docker");
            let from = args.iter().filter(|a| runner && !a.starts_with('-') && !matches!(a.as_str(), "run" | "exec")).next_back().unwrap_or(command);
            let last = from.rsplit(['/', '\\']).next().unwrap_or(from);
            let last = last.split_once('@').filter(|x| !x.0.is_empty()).map_or(last, |x| x.0);
            [".py", ".js", ".mjs", ".ts", ".exe"].iter().fold(last, |n, e| n.trim_end_matches(e)).to_owned()
        }
    };
    let base = if base.is_empty() { "server".to_owned() } else { base };
    if !taken.contains(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|n| !taken.contains(n)).unwrap_or(base)
}

/// The files of other programs that list MCP servers, as far as they are on this computer.
fn known_files() -> Vec<(&'static str, PathBuf)> {
    let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) else { return vec![] };
    let mut list = vec![
        ("Vouy", home.join(".vouy/mcp.json")),
        ("Claude Code", home.join(".claude.json")),
        ("Cursor", home.join(".cursor/mcp.json")),
        ("Windsurf", home.join(".codeium/windsurf/mcp_config.json")),
        ("Claude Desktop", home.join("Library/Application Support/Claude/claude_desktop_config.json")),
        ("Claude Desktop", home.join(".config/Claude/claude_desktop_config.json")),
    ];
    if let Some(data) = std::env::var_os("APPDATA").map(PathBuf::from) {
        list.push(("Claude Desktop", data.join("Claude/claude_desktop_config.json")));
    }
    list.retain(|f| f.1.is_file());
    list
}

fn names(cx: &App) -> Vec<String> {
    agents::app(cx).servers.servers().into_iter().map(|s| s.name).collect()
}

/// Saves a server. One that starts a program waits for the user to look at it; the others connect at once.
fn add(server: Server, cx: &mut App) -> bool {
    let servers = agents::app(cx).servers.clone();
    let name = server.name.clone();
    if let Err(e) = servers.save(server) {
        complain(e.to_string(), cx);
        return false;
    }
    if servers.review(&name).is_none() {
        servers.connect_in_background(&name);
    }
    true
}

fn import_text(text: &str, window: &mut Window, cx: &mut App) {
    let servers = agents::app(cx).servers.clone();
    let (found, notes) = match servers.import_with_notes(text) {
        Ok(x) => x,
        Err(e) => return complain(e.to_string(), cx),
    };
    let have = names(cx);
    let new: Vec<Server> = found.iter().filter(|s| !have.contains(&s.name)).cloned().collect();
    if new.is_empty() {
        let text = if found.is_empty() { "No MCP servers are listed there.".to_owned() } else { "All servers listed there are here already.".into() };
        return toast(Tone::Info, [vec![text], notes].concat().join(" "), cx);
    }
    let list = new.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
    let mut text = format!("{list}. Programs only start after you looked at them.");
    for n in notes {
        text.push('\n');
        text.push_str(&n);
    }
    let title = if new.len() == 1 { "Add this server?".to_owned() } else { format!("Add {} servers?", new.len()) };
    let answers = vec![
        answer("Cancel", Look::Ghost, |_, _| {}),
        answer("Add", Look::Primary, move |_, cx| {
            for s in &new {
                add(s.clone(), cx);
            }
        }),
    ];
    dialog(title, text, answers, window, cx);
}

fn import_file(path: &std::path::Path, window: &mut Window, cx: &mut App) {
    match std::fs::read_to_string(path) {
        Ok(text) => import_text(&text, window, cx),
        Err(e) => complain(format!("{} could not be read: {e}", path.display()), cx),
    }
}

fn add_command(window: &mut Window, cx: &mut App) {
    let fields = Fields::new().text("Command", "").text("Name, if you want another than the command", "").lines("Settings, one NAME=value on each line", "");
    forms::open(
        "Add a server by command",
        "The command starts a program on this computer. You see it once more before it runs.",
        fields,
        "Add",
        window,
        cx,
        |v, _, cx| {
            let made = split(&v.text(0)).map_err(str::to_owned).and_then(|words| {
                let mut words = words.into_iter();
                let command = words.next().ok_or("Enter the command that starts the server.")?;
                Ok(Endpoint::Stdio { command, args: words.collect(), env: settings(&v.text(2), '=')? })
            });
            finish(made, v.text(1), cx);
        },
    );
}

fn add_address(window: &mut Window, cx: &mut App) {
    let fields = Fields::new()
        .text("Address", "")
        .text("Name, if you want another than the address", "")
        .toggle("Sign in through the browser", true)
        .lines("Headers, one Name: value on each line", "");
    forms::open("Add a server by address", "", fields, "Add", window, cx, |v, _, cx| {
        let url = v.text(0);
        let made = if url.starts_with("https://") || url.starts_with("http://") {
            settings(&v.text(3), ':').map(|headers| Endpoint::Http { url, headers, oauth: v.on(2) })
        } else {
            Err("An address starts with https:// or, on this computer, with http://.".to_owned())
        };
        finish(made, v.text(1), cx);
    });
}

fn finish(made: Result<Endpoint, String>, name: String, cx: &mut App) {
    match made {
        Ok(endpoint) => {
            let name = if name.is_empty() { name_for(&endpoint, &names(cx)) } else { name };
            if names(cx).contains(&name) {
                return complain(format!("There is a server called {name} already. Choose another name."), cx);
            }
            add(Server { name, endpoint, enabled: true, allowed_tools: vec![] }, cx);
        }
        Err(e) => complain(e, cx),
    }
}

fn paste(window: &mut Window, cx: &mut App) {
    let text = cx.read_from_clipboard().and_then(|c| c.text()).filter(|t| t.trim_start().starts_with('{')).unwrap_or_default();
    forms::open(
        "Add servers from JSON",
        "Paste the text that a server gives for its setup, or a whole mcp.json.",
        Fields::new().lines("JSON", &text),
        "Look at it",
        window,
        cx,
        |v, window, cx| import_text(&v.text(0), window, cx),
    );
}

/// Everything that can be added, as a menu.
fn add_menu(cx: &App) -> Vec<Item> {
    let have = names(cx);
    let ready = suggestions().into_iter().filter(|s| !have.contains(&s.server.name)).map(|s| {
        let server = s.server.clone();
        let (needs, page, name) = (s.needs, s.homepage, s.server.name.clone());
        let about = s.about;
        item(name.clone(), move |window, cx| {
            let server = server.clone();
            let answers = vec![
                answer("Cancel", Look::Ghost, |_, _| {}),
                answer("Its page", Look::Soft, move |_, cx| cx.open_url(page)),
                answer("Add", Look::Primary, move |_, cx| _ = add(server.clone(), cx)),
            ];
            dialog(format!("Add {name}?"), format!("{about}\n\nIt needs: {needs}"), answers, window, cx);
        })
        .into()
    });
    let ready: Vec<Item> = ready.collect();
    let mut found: Vec<Item> = known_files()
        .into_iter()
        .map(|(name, path)| {
            let note = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            item(format!("From {name}"), move |window, cx| import_file(&path, window, cx)).icon("import").note(note).into()
        })
        .collect();
    found.push(
        item("Choose a file", |window, cx| {
            files::pick(Want::file("A file with MCP servers", vec!["json"]), window, cx, |paths, window, cx| {
                if let Some(p) = paths.first() {
                    import_file(p, window, cx);
                }
            })
        })
        .icon("folder-open")
        .into(),
    );
    found.push(item("Paste JSON", paste).icon("clipboard").into());
    let mut out: Vec<Item> = vec![
        item("By command", add_command).icon("terminal").into(),
        item("By address", add_address).icon("world").into(),
        Item::Line,
        submenu("From another program", Some("import"), found),
    ];
    if !ready.is_empty() {
        out.push(submenu("Known servers", Some("server"), ready));
    }
    out
}

impl Servers {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let desk = desk(cx);
        cx.observe(&desk, |_, _, cx| cx.notify()).detach();
        Self { open: None, side: Side::Tools, known: names(cx) }
    }

    fn row(&self, server: &Server, s: Option<&ServerState>, cx: &mut Context<Self>) -> AnyElement {
        let name = server.name.clone();
        let open = self.open.as_ref() == Some(&name);
        let mut status = s.map_or(Status::Off, |s| s.status);
        if status == Status::Off && agents::app(cx).servers.review(&name).is_some() {
            status = Status::NeedsApproval;
        }
        let sign = match status {
            Status::Connected => Sign::Good,
            Status::Connecting | Status::Off => Sign::Quiet,
            Status::NeedsApproval | Status::NeedsSignIn | Status::Failed => Sign::Wrong,
        };
        let count = s.map_or(0, |s| s.tools.len());
        let about = match &server.endpoint {
            Endpoint::Stdio { command, args, .. } => format!("{command} {}", args.join(" ")),
            Endpoint::Http { url, .. } => url.clone(),
        };
        let tools = match count {
            0 => String::new(),
            1 => ", 1 tool".into(),
            n => format!(", {n} tools"),
        };
        let flip = name.clone();
        let head = opens(gpui::ElementId::Name(format!("server-{name}").into()), name, format!("{}{tools}", if about.is_empty() { "Server" } else { &about }), open, state(status_name(status), sign, cx), cx.listener(move |p, _, _, cx| {
            p.open = if p.open.as_ref() == Some(&flip) { None } else { Some(flip.clone()) };
            cx.notify();
        }), cx);
        v().child(head).when(open, |d| d.child(self.body(server, s, status, cx))).into_any_element()
    }

    /// The command of a program, shown before it runs for the first time.
    fn review(&self, name: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = agents::app(cx).servers.review(name)?;
        let (id, print) = (r.server.clone(), r.fingerprint.clone());
        Some(
            v().gap(px(8.))
                .child(div().child("This server starts a program on your computer:"))
                .child(text_box("command", r.command_line.clone(), "The command", cx))
                .when(!r.settings.is_empty(), |d| d.child(says(format!("It is given these settings: {}.", r.settings.join(", ")), cx)))
                .children(r.warnings.iter().map(|w| note(Sign::Wrong, w.clone(), cx)))
                .child(says("It runs with your rights, and can read and change your files. Only start it if you trust where it comes from. If the command changes, you are asked again.", cx))
                .child(h().child(button("approve", "Allow and start").primary().on_click(move |_, _, cx| {
                    let servers = agents::app(cx).servers.clone();
                    match servers.approve(&id, &print) {
                        Ok(()) => servers.connect_in_background(&id),
                        Err(e) => complain(e.to_string(), cx),
                    }
                })))
                .into_any_element(),
        )
    }

    fn body(&self, server: &Server, s: Option<&ServerState>, status: Status, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = *Theme::get(cx);
        let name = server.name.clone();
        let review = self.review(&name, cx);
        let looks = review.is_some();
        let message = s.map(|s| s.message.clone()).filter(|m| !m.is_empty() && !looks);
        let who = s
            .and_then(|s| s.server.clone().map(|(n, v)| format!("{n} {v}").trim().to_owned()).zip(s.protocol.clone()))
            .map(|(n, p)| format!("{n}, protocol {p}"));
        let tools = s.map(|s| s.tools.clone()).unwrap_or_default();
        let remote = matches!(server.endpoint, Endpoint::Http { .. });
        let me = cx.entity();
        let act = |id: &'static str, label: &'static str, f: fn(&vv_connect::client::Manager, &str)| {
            let name = name.clone();
            button(id, label).on_click(move |_, _, cx| f(&agents::app(cx).servers, &name))
        };
        let signed = remote && status == Status::Connected && matches!(&server.endpoint, Endpoint::Http { oauth: true, .. });
        let (away, sign) = (name.clone(), name.clone());
        let log: Vec<(u64, String)> = desk(cx).read(cx).server_log.iter().rev().filter(|l| l.1 == name).map(|l| (l.0, l.2.clone())).collect();
        let client = agents::app(cx).servers.client(&name);
        opened()
            .children(review)
            .when_some(message, |d, m| {
                d.child(if status == Status::Failed {
                    note(Sign::Wrong, m, cx).into_any_element()
                } else {
                    note(Sign::Quiet, m, cx).into_any_element()
                })
            })
            .when_some(who, |d, w| d.child(says(w, cx)))
            .child(
                h().flex_wrap()
                    .gap(px(6.))
                    .when(status == Status::NeedsSignIn, |d| {
                        d.child(
                            button("sign-in", "Sign in")
                                .primary()
                                .tip("Opens the page of this service in your browser")
                                .on_click(move |_, _, cx| {
                                    let (servers, name) = (agents::app(cx).servers.clone(), sign.clone());
                                    std::thread::spawn(move || _ = servers.sign_in(&name));
                                }),
                        )
                    })
                    .when(!looks && matches!(status, Status::Off | Status::Failed), |d| {
                        d.child(act("connect", "Connect", |m, n| m.connect_in_background(n)))
                    })
                    .when(matches!(status, Status::Connected | Status::Connecting), |d| {
                        d.child(act("disconnect", if status == Status::Connected { "Disconnect" } else { "Stop" }, |m, n| m.disconnect(n)))
                    })
                    .when(status == Status::Connected, |d| d.child(act("again", "Connect again", |m, n| m.connect_in_background(n))))
                    .when(signed, |d| d.child(act("sign-out", "Sign out", |m, n| m.sign_out(n))))
                    .child(spacer())
                    .child(button("remove", "Remove").ghost().on_click(move |_, window, cx| {
                        let name = away.clone();
                        let answers = vec![
                            answer("Cancel", Look::Ghost, |_, _| {}),
                            answer("Remove", Look::Danger, move |_, cx| {
                                if let Err(e) = agents::app(cx).servers.remove(&name) {
                                    complain(e.to_string(), cx);
                                }
                                cx.refresh_windows();
                            }),
                        ];
                        dialog(format!("Remove {away}?"), "Its settings and its sign-in are deleted from this computer.", answers, window, cx);
                    })),
            )
            .child(
                h().pt(px(4.))
                    .child(
                        segmented("side", vec![choice("Tools"), choice("Log")], (self.side == Side::Log) as usize, move |i, _, cx| {
                            me.update(cx, |p, cx| {
                                p.side = if i == 1 { Side::Log } else { Side::Tools };
                                cx.notify();
                            })
                        }),
                    )
                    .child(spacer())
                    .when(self.side == Side::Log && !log.is_empty(), |d| {
                        let text = log.iter().map(|(time, line)| format!("{}: {line}", ago(*time, now()))).collect::<Vec<_>>().join("\n");
                        d.child(
                            icon_button("copy-log", "copy")
                                .tip("Copy the log")
                                .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))),
                        )
                    }),
            )
            .child(match self.side {
                Side::Log => {
                    let notes = client.map(|c| c.notes()).unwrap_or_default();
                    div().max_h(px(240.)).flex().flex_col().child(
                        scroll_area("log").children(notes.into_iter().map(|n| div().pb(px(4.)).child(note(Sign::Quiet, n, cx)))).children(
                            log.into_iter().map(|(time, line)| {
                                h().items_start()
                                    .gap(px(10.))
                                    .py(px(3.))
                                    .child(div().flex_none().w(px(112.)).text_color(t.faint).child(ago(time, now())))
                                    .child(div().flex_1().min_w_0().text_color(t.dim).child(line))
                            }),
                        ),
                    )
                }
                Side::Tools if tools.is_empty() => {
                    says(if status == Status::Connected { "This server has no tools." } else { "The tools are listed once it is connected." }, cx)
                }
                Side::Tools => v().child(says("With the switch on, an AI may use a tool without asking you.", cx).pb(px(4.))).child(
                    div().max_h(px(300.)).flex().flex_col().child(scroll_area("tools").children(tools.iter().enumerate().map(|(i, tool)| {
                        let on = server.allowed_tools.contains(&tool.name);
                        let (server, id) = (name.clone(), tool.name.clone());
                        let about = tool.description.lines().next().unwrap_or_default().to_owned();
                        let kind = if tool.read_only { "Only reads" } else if tool.destructive { "Can delete" } else { "" };
                        let allow = toggle(nth("tool", i as u64), on).label(format!("Allow {}", tool.name)).on_change(move |on, _, cx| {
                            if let Err(e) = agents::app(cx).servers.allow_tool(&server, &id, on) {
                                complain(e.to_string(), cx);
                            }
                            cx.refresh_windows();
                        });
                        kit::line(tool.name.clone(), about, h().gap(px(12.)).pr(px(12.)).child(div().text_color(t.dim).child(kind)).child(allow), cx)
                    }))),
                ),
            })
    }
}

impl Render for Servers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = agents::app(cx);
        let (list, states) = (tools.servers.servers(), tools.servers.states());
        if let Some(new) = list.iter().find(|s| !self.known.contains(&s.name)) {
            self.open = Some(new.name.clone());
            self.side = Side::Tools;
        }
        self.known = list.iter().map(|s| s.name.clone()).collect();
        let rows: Vec<AnyElement> = list.iter().map(|s| self.row(s, states.iter().find(|x| x.name == s.name), cx)).collect();
                v().child(intro("Servers give the AI more tools. Services make pictures, video and sound on your own account and charge you directly. You are asked before each use, unless you allow it.", cx))
            .child(h().py(px(8.)).child(button("add", "Add a server").icon("plus").on_open(|at, window, cx| _ = open_menu(Place::Below(at), add_menu(cx), window, cx))))
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_split_like_in_a_shell() {
        let words = |s: &str| split(s).unwrap();
        assert_eq!(words("npx -y some-server"), ["npx", "-y", "some-server"]);
        assert_eq!(words("  \"/My apps/run\"  --name='a b' '' "), ["/My apps/run", "--name=a b", ""]);
        assert!(words("  ").is_empty());
        assert!(split("run \"half").is_err());
    }

    #[test]
    fn settings_are_read_line_by_line() {
        let s = settings("KEY=a=b\n\n PATH = /tmp ", '=').unwrap();
        assert_eq!((s["KEY"].as_str(), s["PATH"].as_str()), ("a=b", "/tmp"));
        assert!(settings("oops", '=').unwrap_err().contains("Name=value"));
        assert_eq!(settings("Authorization: Bearer x:y", ':').unwrap()["Authorization"], "Bearer x:y");
    }

    #[test]
    fn a_server_gets_a_name_that_is_free() {
        let run = |c: &str, a: &[&str]| Endpoint::Stdio { command: c.into(), args: a.iter().map(|x| (*x).into()).collect(), env: Default::default() };
        let web = |u: &str| Endpoint::Http { url: u.into(), headers: Default::default(), oauth: false };
        assert_eq!(name_for(&run("npx", &["-y", "@acme/sound-tools@1.2"]), &[]), "sound-tools");
        assert_eq!(name_for(&run("python3", &["/tmp/fake server.py"]), &[]), "fake server");
        assert_eq!(name_for(&web("https://mcp.runwayml.com/mcp"), &["runwayml".into()]), "runwayml-2");
        assert_eq!(name_for(&web("http://127.0.0.1:9000/mcp"), &[]), "server");
    }
}
