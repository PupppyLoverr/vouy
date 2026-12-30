//! Runs one request with a program that is installed here and prints what happens:
//! `cargo run -p vouy-design-agents --example probe -- codex "Draw a card" [model]`.
//! Leave out the request to list the models. `tests/lock.py` uses it with a stand-in for the model.

use std::collections::BTreeSet;

use futures::StreamExt;
use vouy_design_agents::{AgentId, Agents, Note, Order, Saved, link};
use vouy_design_core::{Editor, adopt};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some(link::COMMAND) {
        return drop(link::pump());
    }
    let agent = args.first().and_then(|a| AgentId::from_slug(a)).expect("the name of an agent");
    let dir = std::env::temp_dir().join(format!("vouy-probe-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("folder")).unwrap();
    let dir = dir.canonicalize().unwrap();
    let design = dir.join("folder/Probe.vouydesign");
    let (agents, mut notes) = Agents::new(dir.join("home"), std::env::current_exe().unwrap(), vec![]);
    let mut ed = Editor::blank("Probe");
    match args.get(1) {
        None => agents.models(agent),
        Some(text) => agents.start(Order {
            run: 1,
            chat: "probe".into(),
            agent,
            model: args.get(2).cloned(),
            level: None,
            options: Default::default(),
            text: text.clone(),
            files: vec![],
            design: design.clone(),
            folder: dir.join("folder"),
            selection: vec![],
            resume: None,
            team: 1,
        }),
    }
    futures::executor::block_on(async {
        while let Some(note) = notes.next().await {
            match note {
                Note::Open { path, reply } => drop(reply.send((path == design).then(|| (ed.doc.clone(), ed.rev())))),
                Note::Save { run, base, doc, reply, .. } => {
                    let merged = adopt::merge(&base, &ed.doc, &doc, &BTreeSet::new()).unwrap();
                    ed.take_help(merged.doc, run).unwrap();
                    let _ = reply.send(Ok(Saved { state: ed.rev(), kept: vec![] }));
                }
                Note::Said { what, .. } => println!("{what:?}"),
                Note::Title { title, .. } => println!("Title {title:?}"),
                Note::Models { models, .. } => {
                    println!("{models:#?}");
                    break;
                }
                Note::Ended { end, .. } => {
                    println!("{end:?}, {} layers", ed.doc.nodes.len() - 1);
                    break;
                }
                _ => {}
            }
        }
    });
    let _ = std::fs::remove_dir_all(dir);
}
