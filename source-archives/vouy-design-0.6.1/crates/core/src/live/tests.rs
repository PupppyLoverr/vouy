use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use super::*;
use crate::editor::Editor;
use crate::plugins::script::{Limits, Program};

const HERE: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn run(e: &mut Editor, source: &str) {
    e.run_plugin(&Program::parse(source).unwrap(), None, Limits::default()).unwrap();
}

/// Joins while the host is being polled.
fn join(host: &mut Host, shared: &mut Editor) -> (Guest, Editor) {
    let code = host.code.clone();
    let joining = thread::spawn(move || Guest::join(&code));
    let start = Instant::now();
    while !joining.is_finished() {
        host.poll(shared);
        assert!(start.elapsed() < Duration::from_secs(30));
        thread::sleep(Duration::from_millis(10));
    }
    let (guest, doc) = joining.join().unwrap().unwrap();
    (guest, Editor::open(doc))
}

fn exchange(host: &mut Host, a: &mut Editor, guest: &mut Guest, b: &mut Editor, done: impl Fn(&Editor, &Editor) -> bool) -> Vec<Event> {
    let start = Instant::now();
    let mut events = Vec::new();
    while !done(a, b) {
        host.poll(a);
        events.extend(guest.poll(b));
        assert!(start.elapsed() < Duration::from_secs(30), "{events:?}");
        thread::sleep(Duration::from_millis(10));
    }
    events
}

fn names(e: &Editor) -> Vec<String> {
    let mut out: Vec<String> = e.page_node().children.iter().map(|id| e.doc.nodes[id].name.clone()).collect();
    out.sort();
    out
}

#[test]
fn two_instances_edit_one_design() {
    let mut a = Editor::blank("Shared");
    run(&mut a, "add({kind: 'rectangle', name: 'first'});");
    let mut host = Host::start(HERE, &mut a).unwrap();
    let (mut guest, mut b) = join(&mut host, &mut a);
    assert_eq!(names(&b), ["first"]);

    // Both add at once. Both stay, with ids that do not clash.
    run(&mut a, "add({kind: 'ellipse', name: 'host adds'});");
    run(&mut b, "add({kind: 'ellipse', name: 'guest adds'});");
    let all = ["first", "guest adds", "host adds"];
    let events = exchange(&mut host, &mut a, &mut guest, &mut b, |a, b| names(a) == all && names(b) == all);
    assert!(!events.iter().any(|e| matches!(e, Event::Conflicts { .. })), "{events:?}");
    assert!(!a.can_undo(), "undo does not reach past what others did");

    // Both change the same value. The host's stays and the guest is told and keeps its own.
    run(&mut a, "update({ids: [layers()[0]], name: 'by host'});");
    run(&mut b, "update({ids: [layers()[0]], name: 'by guest'});");
    let same = |a: &Editor, b: &Editor| Editor::same_shared(&a.doc, &b.doc);
    let events = exchange(&mut host, &mut a, &mut guest, &mut b, same);
    assert!(names(&a).contains(&"by host".to_string()));
    let kept = events.iter().find_map(|e| match e {
        Event::Conflicts { mine: Some(d), .. } => Some(d),
        _ => None,
    });
    assert!(kept.expect("the guest is told").nodes.values().any(|n| n.name == "by guest"));

    // A removal travels too.
    run(&mut b, "arrange({action: 'delete', ids: [layers()[0]]});");
    exchange(&mut host, &mut a, &mut guest, &mut b, |a, _| a.page_node().children.len() == 2);

    drop(host);
    let start = Instant::now();
    while !guest.poll(&mut b).iter().any(|e| matches!(e, Event::Ended(_))) {
        assert!(start.elapsed() < Duration::from_secs(30));
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_wrong_code_gets_nothing_and_stopping_closes_the_port() {
    let mut a = Editor::blank("Shared");
    let mut host = Host::start(HERE, &mut a).unwrap();
    let (at, secret) = read_invite(&host.code).unwrap();
    let mut other = secret;
    other[0] ^= 1;
    let code = invite(at, &other);
    let joining = thread::spawn(move || Guest::join(&code).map(|_| ()));
    while !joining.is_finished() {
        assert!(host.poll(&mut a).is_empty());
        thread::sleep(Duration::from_millis(10));
    }
    assert!(joining.join().unwrap().is_err());
    assert_eq!(host.guests(), 0);
    drop(host);
    thread::sleep(Duration::from_millis(300));
    assert!(TcpStream::connect_timeout(&at, Duration::from_millis(500)).is_err(), "nothing listens any more");
}

#[test]
fn invite_codes_are_read_back_and_stay_local() {
    let secret = wire::secret().unwrap();
    assert_ne!(secret, wire::secret().unwrap());
    let at = "192.168.1.7:4000".parse().unwrap();
    let code = invite(at, &secret);
    assert_eq!(read_invite(&format!(" {} ", code)).unwrap(), (at, secret));
    for bad in ["", "vouy-live:1.2.3.4:5:AAAAAAAAAAAAAAAAAAAAAAAAAA", "vouy-live:192.168.1.7:4000:SHORT", "http://x"] {
        assert!(read_invite(bad).is_err(), "{bad}");
    }
    assert!(Host::start("8.8.8.8".parse().unwrap(), &mut Editor::blank("x")).is_err());
}
