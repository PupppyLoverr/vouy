//! The two ends of a session. Sockets run on their own threads. The design is only touched in `poll`,
//! on the thread of the editor.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use vds_doc::Document;

use super::wire::{self, Wire};
use super::{MAX_SHARED, invite, is_local, pack, read_invite, unpack};
use crate::editor::Editor;
use crate::merge;

const MAX_GUESTS: usize = 8;
/// Connections that have not shown the invite code yet, at once.
const MAX_STRANGERS: usize = 16;
const HANDSHAKE: Duration = Duration::from_secs(5);
/// A guest asks several times a second. Silence this long means it is gone.
const SILENCE: Duration = Duration::from_secs(60);
const MAX_SHOWN_CONFLICTS: usize = 20;
/// The first byte of a message.
const SAME: u8 = 0;
const DESIGN: u8 = 1;
const HELLO: &[u8] = b"hello";

#[derive(Debug)]
pub enum Event {
    Joined,
    Left,
    /// The design was changed by the others.
    Changed,
    /// Changes that did not go together. The host's were kept. `mine` is this side's version before that.
    Conflicts {
        what: Vec<String>,
        mine: Option<Box<Document>>,
    },
    Ended(String),
}

fn close(streams: &Mutex<Vec<TcpStream>>) {
    for s in streams.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
        let _ = s.shutdown(Shutdown::Both);
    }
}

fn keep(streams: &Mutex<Vec<TcpStream>>, stream: &TcpStream) -> io::Result<()> {
    let mut all = streams.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|s| s.peer_addr().is_ok());
    all.push(stream.try_clone()?);
    Ok(())
}

fn times(stream: &TcpStream, wait: Duration) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(SILENCE))
}

enum ToHost {
    Joined(u64, SyncSender<Vec<u8>>),
    Sync(u64, Vec<u8>),
    Left(u64),
}

struct Guesting {
    reply: SyncSender<Vec<u8>>,
    /// What the guest last had, and the state of the editor that it stands for.
    base: Document,
    state: u64,
}

/// The side that started sharing.
pub struct Host {
    pub code: String,
    at: SocketAddr,
    stop: Arc<AtomicBool>,
    streams: Arc<Mutex<Vec<TcpStream>>>,
    inbox: Receiver<ToHost>,
    guests: BTreeMap<u64, Guesting>,
    waiting: BTreeMap<u64, SyncSender<Vec<u8>>>,
}

impl Host {
    /// Listens on `ip`, which must be an address of this computer on a local network.
    pub fn start(ip: IpAddr, editor: &mut Editor) -> Result<Self, String> {
        if !is_local(ip) {
            return Err("Sharing only works on a local network.".into());
        }
        pack(&editor.doc)?;
        let failed = |e: io::Error| format!("Sharing could not start. {e}");
        let listener = TcpListener::bind((ip, 0)).map_err(failed)?;
        let at = listener.local_addr().map_err(failed)?;
        let secret = wire::secret().map_err(failed)?;
        let (to_host, inbox) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let streams = Arc::new(Mutex::new(Vec::new()));
        editor.doc.set_id_peer(0);
        {
            let (stop, streams) = (stop.clone(), streams.clone());
            thread::Builder::new().name("live-host".into()).spawn(move || accept(listener, secret, to_host, stop, streams)).map_err(failed)?;
        }
        Ok(Self { code: invite(at, &secret), at, stop, streams, inbox, guests: BTreeMap::new(), waiting: BTreeMap::new() })
    }

    pub fn guests(&self) -> usize {
        self.guests.len()
    }

    /// Answers what the guests sent. Call it often, but not while something is being dragged or typed.
    pub fn poll(&mut self, editor: &mut Editor) -> Vec<Event> {
        let mut events = Vec::new();
        if editor.is_live() {
            return events;
        }
        while let Ok(message) = self.inbox.try_recv() {
            match message {
                ToHost::Joined(id, reply) => {
                    self.waiting.insert(id, reply);
                }
                ToHost::Left(id) => {
                    self.waiting.remove(&id);
                    if self.guests.remove(&id).is_some() {
                        events.push(Event::Left);
                    }
                }
                ToHost::Sync(id, data) => {
                    let done = self.answer(editor, id, &data, &mut events);
                    if done.is_err() {
                        // A guest that sends something that cannot be used is let go.
                        self.waiting.remove(&id);
                        if self.guests.remove(&id).is_some() {
                            events.push(Event::Left);
                        }
                    }
                }
            }
        }
        events
    }

    fn answer(&mut self, editor: &mut Editor, id: u64, data: &[u8], events: &mut Vec<Event>) -> Result<(), String> {
        if let Some(reply) = self.waiting.remove(&id) {
            if data != HELLO {
                return Err("No greeting.".into());
            }
            let mut out = vec![DESIGN];
            // Guest numbers name the range of their new ids.
            out.extend_from_slice(&(u32::try_from(id).map_err(|_| "Too many guests.")?).to_be_bytes());
            out.extend(pack(&editor.doc)?);
            reply.try_send(out).map_err(|_| "The guest is gone.")?;
            self.guests.insert(id, Guesting { reply, base: editor.doc.clone(), state: editor.state() });
            events.push(Event::Joined);
            return Ok(());
        }
        let guest = self.guests.get_mut(&id).ok_or("Unknown guest.")?;
        let mut conflicts = Vec::new();
        let mut theirs = None;
        match data.split_first() {
            Some((&SAME, _)) => {}
            Some((&DESIGN, packed)) => {
                let doc = unpack(packed)?;
                if !merge::related(&editor.doc, &doc) {
                    return Err("Another design.".into());
                }
                let made = merge::merge(&guest.base, &editor.doc, &doc, &BTreeSet::new());
                conflicts = made.conflicts.iter().take(MAX_SHOWN_CONFLICTS).map(|c| c.sentence()).collect();
                if !conflicts.is_empty() {
                    events.push(Event::Conflicts { what: conflicts.clone(), mine: None });
                }
                if editor.take_shared(made.doc).map_err(|e| e.to_string())? {
                    events.push(Event::Changed);
                }
                theirs = Some(doc);
            }
            _ => return Err("An unknown message.".into()),
        }
        // The guest gets the design when the host's differs from what the guest has.
        let has = theirs.as_ref().unwrap_or(&guest.base);
        let send = (theirs.is_some() || guest.state != editor.state()) && !Editor::same_shared(has, &editor.doc);
        let mut out = vec![if send { DESIGN } else { SAME }];
        let notes = serde_json::to_vec(&conflicts).map_err(|e| e.to_string())?;
        out.extend_from_slice(&(notes.len() as u32).to_be_bytes());
        out.extend(notes);
        if send {
            out.extend(pack(&editor.doc)?);
            guest.base = editor.doc.clone();
        } else if let Some(doc) = theirs {
            guest.base = doc;
        }
        guest.state = editor.state();
        guest.reply.try_send(out).map_err(|_| "The guest is gone.".into())
    }

    pub fn stop(self) {}
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        close(&self.streams);
        // Wakes the thread that waits for connections, so that it closes the port.
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(500));
    }
}

fn accept(listener: TcpListener, secret: [u8; wire::SECRET], to_host: Sender<ToHost>, stop: Arc<AtomicBool>, streams: Arc<Mutex<Vec<TcpStream>>>) {
    let strangers = Arc::new(AtomicUsize::new(0));
    let guests = Arc::new(AtomicUsize::new(0));
    let mut next = 0u64;
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else { continue };
        if !stream.peer_addr().is_ok_and(|a| is_local(a.ip())) || strangers.load(Ordering::SeqCst) >= MAX_STRANGERS {
            continue;
        }
        if keep(&streams, &stream).is_err() {
            continue;
        }
        next += 1;
        strangers.fetch_add(1, Ordering::SeqCst);
        let (id, to_host, strangers, guests) = (next, to_host.clone(), strangers.clone(), guests.clone());
        let _ = thread::Builder::new().name("live-guest".into()).spawn(move || {
            let greeted = greet(stream, &secret);
            strangers.fetch_sub(1, Ordering::SeqCst);
            let Ok(wire) = greeted else { return };
            if guests.fetch_add(1, Ordering::SeqCst) < MAX_GUESTS {
                let _ = serve(wire, id, &to_host);
                let _ = to_host.send(ToHost::Left(id));
            }
            guests.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

/// Nothing is told to a connection before its first message opens with the key of the invite code.
fn greet(stream: TcpStream, secret: &[u8; wire::SECRET]) -> io::Result<Wire> {
    times(&stream, HANDSHAKE)?;
    let mut wire = Wire::new(stream, secret, true)?;
    if wire.receive(HELLO.len())? != HELLO {
        return Err(io::ErrorKind::InvalidData.into());
    }
    wire.stream.set_read_timeout(Some(SILENCE))?;
    Ok(wire)
}

fn serve(mut wire: Wire, id: u64, to_host: &Sender<ToHost>) -> io::Result<()> {
    let gone = || io::Error::from(io::ErrorKind::BrokenPipe);
    let (reply, replies) = mpsc::sync_channel(1);
    to_host.send(ToHost::Joined(id, reply)).map_err(|_| gone())?;
    let mut message = HELLO.to_vec();
    loop {
        to_host.send(ToHost::Sync(id, message)).map_err(|_| gone())?;
        wire.send(replies.recv().map_err(|_| gone())?)?;
        message = wire.receive(MAX_SHARED)?;
    }
}

/// The side that joined with an invite code.
pub struct Guest {
    stop: Arc<AtomicBool>,
    streams: Arc<Mutex<Vec<TcpStream>>>,
    out: SyncSender<Vec<u8>>,
    inbox: Receiver<Result<Vec<u8>, String>>,
    peer: u32,
    base: Document,
    /// The state of the editor that `base` stands for.
    state: Option<u64>,
    /// What is on its way, and the state of the editor then.
    sent: Option<(Option<Document>, u64)>,
    ended: bool,
}

impl Guest {
    /// Connects and returns the shared design, to be opened as a new one. Blocks for a few seconds at most
    /// for the connection, and until the host answers.
    pub fn join(code: &str) -> Result<(Self, Document), String> {
        let (at, secret) = read_invite(code)?;
        let failed = |e: io::Error| format!("The host cannot be reached. Check the code and that both are on the same network. {e}");
        let stream = TcpStream::connect_timeout(&at, HANDSHAKE).map_err(failed)?;
        times(&stream, HANDSHAKE).map_err(failed)?;
        let streams = Arc::new(Mutex::new(Vec::new()));
        keep(&streams, &stream).map_err(failed)?;
        let mut wire = Wire::new(stream, &secret, false).map_err(failed)?;
        wire.send(HELLO.to_vec()).map_err(failed)?;
        wire.stream.set_read_timeout(Some(Duration::from_secs(20))).map_err(failed)?;
        let first = wire.receive(MAX_SHARED).map_err(|_| "The host did not accept this code.".to_string())?;
        let (peer, packed) = match first.split_first() {
            Some((&DESIGN, rest)) if rest.len() > 4 => (u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]), &rest[4..]),
            _ => return Err("The host sent something that cannot be read.".into()),
        };
        // Ids above 2^53 would not be safe to pass around.
        if peer == 0 || peer > 4000 {
            return Err("The host sent something that cannot be read.".into());
        }
        let mut doc = unpack(packed)?;
        doc.set_id_peer(peer);
        let (out, outbox) = mpsc::sync_channel::<Vec<u8>>(1);
        let (to_guest, inbox) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        {
            let stop = stop.clone();
            thread::Builder::new().name("live-join".into()).spawn(move || talk(wire, outbox, to_guest, stop)).map_err(failed)?;
        }
        let guest = Self { stop, streams, out, inbox, peer, base: doc.clone(), state: None, sent: None, ended: false };
        Ok((guest, doc))
    }

    /// Takes in what arrived and sends what changed here. `editor` holds the design that `join` returned.
    pub fn poll(&mut self, editor: &mut Editor) -> Vec<Event> {
        let mut events = Vec::new();
        if self.ended || editor.is_live() {
            return events;
        }
        match self.inbox.try_recv() {
            Ok(Ok(message)) => {
                if let Err(why) = self.receive(editor, &message, &mut events) {
                    self.ended = true;
                    events.push(Event::Ended(why));
                }
            }
            Ok(Err(why)) => {
                self.ended = true;
                events.push(Event::Ended(why));
            }
            Err(_) => {}
        }
        if !self.ended && self.sent.is_none() {
            let now = editor.state();
            let changed = self.state != Some(now) && !Editor::same_shared(&self.base, &editor.doc);
            let mut out = vec![SAME];
            let mut doc = None;
            if changed {
                match pack(&editor.doc) {
                    Ok(packed) => {
                        out = vec![DESIGN];
                        out.extend(packed);
                        doc = Some(editor.doc.clone());
                    }
                    Err(why) => {
                        self.ended = true;
                        events.push(Event::Ended(why));
                        return events;
                    }
                }
            }
            if !changed {
                self.state = Some(now);
            }
            if self.out.try_send(out).is_ok() {
                self.sent = Some((doc, now));
            }
        }
        events
    }

    fn receive(&mut self, editor: &mut Editor, message: &[u8], events: &mut Vec<Event>) -> Result<(), String> {
        let wrong = || "The host sent something that cannot be read.".to_string();
        let (&kind, rest) = message.split_first().ok_or_else(wrong)?;
        let len = rest.get(..4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(wrong)?;
        let notes = rest.get(4..).and_then(|r| r.get(..len)).ok_or_else(wrong)?;
        let what: Vec<String> = serde_json::from_slice(notes).map_err(|_| wrong())?;
        let (sent, sent_state) = self.sent.take().ok_or_else(wrong)?;
        if !what.is_empty() {
            let mine = sent.clone().map(Box::new);
            events.push(Event::Conflicts { what, mine });
        }
        // What the host has seen of this side.
        let seen = sent.unwrap_or_else(|| self.base.clone());
        if kind == SAME {
            self.base = seen;
            self.state = Some(sent_state);
            return Ok(());
        }
        let mut theirs = unpack(&rest[4 + len..])?;
        theirs.set_id_peer(self.peer);
        let mut next = theirs.clone();
        let edited_since = editor.state() != sent_state && !Editor::same_shared(&seen, &editor.doc);
        if edited_since {
            // Changed here while the answer was on its way: put both together, the host's first.
            let made = merge::merge(&seen, &theirs, &editor.doc, &BTreeSet::new());
            if !made.conflicts.is_empty() {
                let what = made.conflicts.iter().take(MAX_SHOWN_CONFLICTS).map(|c| c.sentence()).collect();
                events.push(Event::Conflicts { what, mine: Some(Box::new(editor.doc.clone())) });
            }
            next = made.doc;
        }
        next.set_id_peer(self.peer);
        if editor.take_shared(next).map_err(|e| e.to_string())? {
            events.push(Event::Changed);
        }
        self.base = theirs;
        // What was merged in here still has to reach the host.
        self.state = if edited_since { None } else { Some(editor.state()) };
        Ok(())
    }

    pub fn stop(self) {}
}

impl Drop for Guest {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        close(&self.streams);
    }
}

/// One question and one answer at a time. Without something new it asks a few times a second.
fn talk(mut wire: Wire, outbox: Receiver<Vec<u8>>, inbox: Sender<Result<Vec<u8>, String>>, stop: Arc<AtomicBool>) {
    let why = loop {
        let message = match outbox.recv_timeout(Duration::from_millis(100)) {
            Ok(m) => m,
            Err(RecvTimeoutError::Timeout) if !stop.load(Ordering::SeqCst) => continue,
            Err(_) => return,
        };
        // Nothing new: wait a little, so that an idle session costs next to nothing.
        if message == [SAME] {
            thread::sleep(Duration::from_millis(200));
        }
        // The host answers when its window is free, which a long drag or typing delays.
        let answer = wire.stream.set_read_timeout(Some(SILENCE * 10)).and_then(|()| wire.send(message)).and_then(|()| wire.receive(MAX_SHARED + 64 * 1024));
        match answer {
            Ok(a) => {
                if inbox.send(Ok(a)).is_err() {
                    return;
                }
            }
            Err(e) => break e.to_string(),
        }
    };
    let _ = inbox.send(Err(format!("The host ended the session or the connection was lost. {why}")));
}
