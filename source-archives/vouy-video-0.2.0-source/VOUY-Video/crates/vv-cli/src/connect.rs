//! Puts this editor into the settings of an AI program, and takes it out again. The change is shown first.

use crate::{Done, Options, agent_program, options};
use std::io::{BufRead, IsTerminal, Write};
use vv_connect::credentials::Store;
use vv_connect::identity::Identities;
use vv_connect::programs::{self, Change, Home, Link, Mark, Start};
use vv_engine::Folders;

pub fn connect(args: &[String]) -> Done {
    let o = options(args, &["home"], &["yes", "text"], &[])?;
    let (home, start, who) = (home(&o)?, start()?, who());
    let [id] = &o.words[..] else {
        if o.words.is_empty() {
            return list(&home, &start, &who);
        }
        return Err("Name one program. Use connect alone to see them all.".into());
    };
    if o.is("text") {
        let (text, place) = programs::text(id, &start, None).map_err(|e| e.to_string())?;
        println!("{text}");
        eprintln!("\n{place}\nThe client is then an unnamed agent. To give it a name and a key of its own: config agent add \"Name\"");
        return Ok(());
    }
    make(programs::plan(&home, id, &start, &who).map_err(|e| e.to_string())?, &o, &who)
}

pub fn disconnect(args: &[String]) -> Done {
    let o = options(args, &["home"], &["yes"], &[])?;
    let [id] = &o.words[..] else { return Err("Name one program. Use connect alone to see them all.".into()) };
    let who = who();
    make(programs::plan_undo(&home(&o)?, id, &who).map_err(|e| e.to_string())?, &o, &who)
}

fn who() -> Identities {
    Identities::open(&Store::open(Folders::standard().config))
}

fn home(o: &Options) -> Result<Home, String> {
    match o.value("home") {
        Some(dir) => Ok(Home::at(std::path::absolute(dir).map_err(|e| e.to_string())?)),
        None => Home::of_this_computer().map_err(|e| e.to_string()),
    }
}

/// How the other program starts this one. It gets the same folder for its settings, or its key would be unknown.
fn start() -> Result<Start, String> {
    let mut start = Start::of(agent_program().map_err(|e| e.to_string())?);
    const HOME: &str = "VOUY_VIDEO_HOME";
    start.env.extend(std::env::var(HOME).ok().filter(|v| !v.is_empty()).map(|v| (HOME.to_owned(), v)));
    Ok(start)
}

fn list(home: &Home, start: &Start, who: &Identities) -> Done {
    for p in programs::list(home, start, who) {
        let state = match &p.link {
            Link::Yes { agent } => format!("connected as {}", agent.name),
            Link::Stale { why } => format!("connected, but: {why}"),
            Link::Blocked { why } => why.clone(),
            Link::No if p.file.is_none() => format!("settings to copy: connect {} --text", p.id),
            Link::No if p.found => "found".into(),
            Link::No => "not found".into(),
        };
        println!("{:<16} {:<16} {state}", p.id, p.name);
    }
    println!("\nConnect one with: connect <program>. Undo it with: disconnect <program>.");
    Ok(())
}

fn make(change: Change, o: &Options, who: &Identities) -> Done {
    println!("{}: {}", change.name, change.file.display());
    for line in &change.lines {
        let mark = if line.mark == Mark::Added { '+' } else { '-' };
        println!("  {mark} {:>4}  {}", line.number, line.text);
    }
    if change.lines.is_empty() {
        println!("  Nothing changes in the file.");
    }
    change.notes.iter().for_each(|note| println!("{note}"));
    if !o.is("yes") {
        if !std::io::stdin().is_terminal() {
            println!("Nothing was written. Add --yes to make this change.");
            return Ok(());
        }
        print!("Make this change? (y/n) ");
        let _ = std::io::stdout().flush();
        let mut said = String::new();
        std::io::stdin().lock().read_line(&mut said).map_err(|e| e.to_string())?;
        if !["y", "yes"].contains(&said.trim().to_lowercase().as_str()) {
            println!("Nothing was written.");
            return Ok(());
        }
    }
    let done = programs::apply(&change, who).map_err(|e| e.to_string())?;
    println!("Done.");
    if let Some(kept) = &done.kept {
        println!("The old file is {}", kept.display());
    }
    println!("{}", done.after);
    Ok(())
}
