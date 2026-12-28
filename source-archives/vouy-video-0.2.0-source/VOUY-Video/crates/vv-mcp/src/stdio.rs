//! One JSON message per line, over standard input and output or any other pair of streams.

use crate::Host;
use crate::core::{Caller, Core, Ending, Flight, Flights, modern_caller, no_metadata, stated_version};
use crate::legacy::Session;
use crate::rpc::*;
use parking_lot::{Condvar, Mutex};
use serde_json::{Map, Value, json};
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Room for a large picture in base64.
const MAX_LINE: usize = 64 << 20;
/// Above this much unread output, the server stops reading requests until the client catches up.
const MAX_BACKLOG: usize = 64 << 20;

pub fn serve(host: Arc<dyn Host>) -> io::Result<()> {
    let output = divert::Diverted::new()?;
    serve_streams(host, io::stdin(), output.file()?)
}

pub fn take() -> io::Result<std::fs::File> {
    let output = divert::Diverted::new()?;
    let file = output.file();
    // It would put standard output back.
    std::mem::forget(output);
    file
}

/// Serves one client over any pair of streams, for example a private socket. Returns when the input ends.
pub fn serve_streams(host: Arc<dyn Host>, input: impl Read, output: impl Write + Send + 'static) -> io::Result<()> {
    let core = Core::start(host);
    let writer = Arc::new(Writer::default());
    let thread = {
        let writer = writer.clone();
        std::thread::Builder::new().name("vv-mcp-write".into()).spawn(move || writer.run(output))?
    };
    let pipe = Pipe { core: core.clone(), writer: writer.clone(), flights: Arc::default(), session: Mutex::new(None), here: Mutex::new(None) };
    let result = pipe.read(BufReader::with_capacity(1 << 16, input));
    pipe.finish();
    let end = Instant::now() + Duration::from_secs(3);
    while !thread.is_finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    result
}

#[derive(Default)]
struct Writer {
    state: Mutex<Queue>,
    wake: Condvar,
    drained: Condvar,
}

#[derive(Default)]
struct Queue {
    lines: VecDeque<String>,
    bytes: usize,
    closed: bool,
    broken: bool,
}

impl Writer {
    fn push(&self, message: &Value, essential: bool) {
        let mut line = message.to_string();
        line.push('\n');
        let mut queue = self.state.lock();
        if queue.broken || queue.closed || !essential && queue.lines.len() > 2000 {
            return;
        }
        queue.bytes += line.len();
        queue.lines.push_back(line);
        self.wake.notify_one();
    }

    fn run(&self, mut output: impl Write) {
        let mut queue = self.state.lock();
        loop {
            if let Some(line) = queue.lines.pop_front() {
                drop(queue);
                let sent = output.write_all(line.as_bytes()).and_then(|()| output.flush());
                queue = self.state.lock();
                queue.bytes -= line.len();
                if sent.is_err() {
                    queue.broken = true;
                    queue.lines.clear();
                    queue.bytes = 0;
                }
                self.drained.notify_all();
            } else if queue.closed || queue.broken {
                return;
            } else {
                self.wake.wait(&mut queue);
            }
        }
    }

    fn close(&self) {
        self.state.lock().closed = true;
        self.wake.notify_all();
    }
}

struct Pipe {
    core: Arc<Core>,
    writer: Arc<Writer>,
    flights: Arc<Flights>,
    session: Mutex<Option<Arc<Session>>>,
    /// The client that the host was told of. A pipe has one at a time.
    here: Mutex<Option<Option<(String, String)>>>,
}

impl Pipe {
    /// Tells the host who is at the other end. None when the pipe has ended.
    fn arrive(&self, client: Option<Option<(String, String)>>) {
        let mut here = self.here.lock();
        if *here == client {
            return;
        }
        if let Some(old) = here.take() {
            self.core.host.left(old.as_ref(), None);
        }
        if let Some(new) = &client {
            self.core.host.arrived(new.as_ref(), None);
        }
        *here = client;
    }

    fn read(&self, mut input: impl BufRead) -> io::Result<()> {
        let mut line = Vec::new();
        loop {
            {
                let mut queue = self.writer.state.lock();
                while queue.bytes > MAX_BACKLOG && !queue.broken {
                    self.writer.drained.wait(&mut queue);
                }
                if queue.broken {
                    return Ok(());
                }
            }
            match read_line(&mut input, &mut line, MAX_LINE)? {
                Line::End => return Ok(()),
                Line::TooLong => {
                    let text = format!("The message is longer than {} MB. Send less at once", MAX_LINE >> 20);
                    self.writer.push(&Fault::new(INVALID_REQUEST, text).message(None), true);
                }
                Line::Whole => self.line(&line),
            }
            if line.capacity() > 1 << 20 {
                line = Vec::new();
            }
        }
    }

    fn line(&self, line: &[u8]) {
        let line = line.trim_ascii();
        if line.is_empty() {
            return;
        }
        match serde_json::from_slice(line) {
            Err(error) => self.writer.push(&Fault::new(PARSE, format!("The line is not valid JSON: {error}")).message(None), true),
            Ok(Value::Array(batch)) if self.session.lock().as_ref().is_some_and(|s| s.version == Version::V2025_03) => self.batch(batch),
            Ok(message) => match classify(message) {
                Err((id, fault)) => self.writer.push(&fault.message(id.as_ref()), true),
                Ok(incoming) => self.message(incoming, None),
            },
        }
    }

    /// Only revision 2025-03-26 has batches.
    fn batch(&self, messages: Vec<Value>) {
        let writer = self.writer.clone();
        run_batch(messages, move |answer| writer.push(&answer, true), |incoming, batch| self.message(incoming, Some(batch)));
    }

    fn message(&self, incoming: Incoming, batch: Option<Arc<Batch>>) {
        match incoming {
            Incoming::Request { id, method, params } => self.request(id, method, params, batch),
            Incoming::Notification { method, params } => {
                if method == "notifications/cancelled" {
                    self.flights.cancel(&params);
                }
            }
            Incoming::Response { id, result } => {
                if let Some(session) = self.session.lock().as_ref() {
                    session.reply(&id, result);
                }
            }
        }
    }

    fn request(&self, id: Value, method: String, params: Map<String, Value>, batch: Option<Arc<Batch>>) {
        let (writer, flights, own) = (self.writer.clone(), self.flights.clone(), id.clone());
        let answers = batch.clone();
        let flight = Flight::new(
            id,
            if batch.is_some() { Ending::Answered } else { Ending::Announced },
            Box::new(move |message, last| {
                if last {
                    flights.remove(&own);
                }
                match &answers {
                    Some(batch) if last => batch.answer(message),
                    // Progress may be dropped for a client that does not read. Questions carry an id and must arrive.
                    _ => writer.push(&message, last || message.get("id").is_some()),
                }
            }),
        );
        if stated_version(&params).is_some() {
            return match modern_caller(&params) {
                Ok(caller) => {
                    self.arrive(Some(caller.client.clone()));
                    self.start(flight, Arc::new(caller), method, params, batch)
                }
                Err(fault) => flight.fail(&fault),
            };
        }
        if method == "initialize" {
            let writer = self.writer.clone();
            let notify = Box::new(move |message: Value| writer.push(&message, false));
            return match Session::open(&self.core, &params, Version::V2024_11, None, notify) {
                Ok((session, result)) => {
                    // The response goes first, so no notification can overtake it.
                    flight.finish(response(&flight.id, result));
                    self.arrive(Some(session.client().cloned()));
                    *self.session.lock() = Some(session);
                }
                Err(fault) => flight.fail(&fault),
            };
        }
        let session = self.session.lock().clone();
        match session {
            Some(session) => self.start(flight, session.caller(), method, params, batch),
            None if method == "ping" => flight.finish(response(&flight.id, json!({}))),
            None => flight.fail(&no_metadata(&params)),
        }
    }

    fn start(&self, flight: Arc<Flight>, caller: Arc<Caller>, method: String, params: Map<String, Value>, batch: Option<Arc<Batch>>) {
        if self.flights.insert(&flight) {
            return self.core.dispatch(flight, caller, method, params);
        }
        match batch {
            Some(batch) => batch.answer(id_in_use().message(Some(&flight.id))),
            // With the id in it, the client would take this for the answer to the first request.
            None => self.writer.push(&id_in_use().message(None), true),
        }
    }

    /// The input has ended. Quick answers still go out; anything longer is cancelled.
    fn finish(&self) {
        self.core.hub.close();
        let grace = Instant::now() + Duration::from_millis(500);
        while !self.flights.is_empty() && !self.writer.state.lock().broken && Instant::now() < grace {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.flights.take().iter().for_each(|f| f.cancel());
        self.core.stop();
        if !self.core.wait_idle(Duration::from_secs(5)) {
            eprintln!("vv-mcp: a call did not stop in time");
        }
        self.arrive(None);
        self.writer.close();
    }
}

/// Collects the answers of a batch and sends them together.
pub struct Batch {
    open: Mutex<(usize, Vec<Value>)>,
    send: Box<dyn Fn(Value) + Send + Sync>,
}

impl Batch {
    pub fn answer(&self, message: Value) {
        let mut open = self.open.lock();
        open.0 -= 1;
        open.1.push(message);
        if open.0 == 0 {
            (self.send)(Value::Array(std::mem::take(&mut open.1)));
        }
    }
}

pub fn empty_batch() -> Fault {
    Fault::new(INVALID_REQUEST, "A batch must not be empty")
}

/// Starts every message of a batch. `send` gets one array when all requests are answered, and nothing when there were none.
pub fn run_batch(messages: Vec<Value>, send: impl Fn(Value) + Send + Sync + 'static, mut start: impl FnMut(Incoming, Arc<Batch>)) -> bool {
    if messages.is_empty() {
        send(empty_batch().message(None));
        return true;
    }
    let messages: Vec<_> = messages.into_iter().map(classify).collect();
    let answers = messages.iter().filter(|m| matches!(m, Err(_) | Ok(Incoming::Request { .. }))).count();
    let batch = Arc::new(Batch { open: Mutex::new((answers, vec![])), send: Box::new(send) });
    for message in messages {
        match message {
            Err((id, fault)) => batch.answer(fault.message(id.as_ref())),
            Ok(Incoming::Request { id, method, .. }) if method == "initialize" => {
                batch.answer(Fault::new(INVALID_REQUEST, "initialize must not be part of a batch").message(Some(&id)));
            }
            Ok(message) => start(message, batch.clone()),
        }
    }
    answers > 0
}

enum Line {
    Whole,
    TooLong,
    End,
}

/// Reads up to the next line feed. A line above `limit` is skipped without being kept.
fn read_line(input: &mut impl BufRead, line: &mut Vec<u8>, limit: usize) -> io::Result<Line> {
    line.clear();
    let mut too_long = false;
    loop {
        let chunk = match input.fill_buf() {
            Ok(chunk) => chunk,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if chunk.is_empty() {
            return Ok(match (too_long, line.is_empty()) {
                (true, _) => Line::TooLong,
                (_, true) => Line::End,
                _ => Line::Whole,
            });
        }
        let end = chunk.iter().position(|b| *b == b'\n');
        let part = &chunk[..end.unwrap_or(chunk.len())];
        too_long |= line.len() + part.len() > limit;
        if too_long {
            line.clear();
            line.shrink_to(1 << 16);
        } else {
            line.extend_from_slice(part);
        }
        let used = end.map_or(chunk.len(), |at| at + 1);
        input.consume(used);
        if end.is_some() {
            return Ok(if too_long { Line::TooLong } else { Line::Whole });
        }
    }
}

/// Keeps the real standard output for the protocol and sends everything else that prints there to standard error.
mod divert {
    use std::fs::File;
    use std::io;

    #[cfg(unix)]
    pub struct Diverted(std::os::fd::OwnedFd);

    #[cfg(unix)]
    impl Diverted {
        pub fn new() -> io::Result<Self> {
            use std::os::fd::AsFd;
            let real = io::stdout().as_fd().try_clone_to_owned()?;
            // SAFETY: both descriptors belong to this process, and dup2 replaces descriptor 1 in one step.
            if unsafe { libc::dup2(2, 1) } < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Diverted(real))
        }

        pub fn file(&self) -> io::Result<File> {
            Ok(File::from(self.0.try_clone()?))
        }
    }

    #[cfg(unix)]
    impl Drop for Diverted {
        fn drop(&mut self) {
            use std::os::fd::AsRawFd;
            // SAFETY: puts back the descriptor that `new` replaced.
            unsafe { libc::dup2(self.0.as_raw_fd(), 1) };
        }
    }

    #[cfg(windows)]
    pub struct Diverted(std::os::windows::io::OwnedHandle);

    #[cfg(windows)]
    unsafe extern "system" {
        fn SetStdHandle(which: u32, handle: *mut std::ffi::c_void) -> i32;
    }

    #[cfg(windows)]
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;

    #[cfg(windows)]
    impl Diverted {
        pub fn new() -> io::Result<Self> {
            use std::os::windows::io::{AsHandle, AsRawHandle};
            let real = io::stdout().as_handle().try_clone_to_owned()?;
            // SAFETY: standard error stays open for the life of the process. The second call does the same for C code.
            unsafe {
                if SetStdHandle(STD_OUTPUT_HANDLE, io::stderr().as_raw_handle().cast()) == 0 {
                    return Err(io::Error::last_os_error());
                }
                libc::dup2(2, 1);
            }
            Ok(Diverted(real))
        }

        pub fn file(&self) -> io::Result<File> {
            Ok(File::from(self.0.try_clone()?))
        }
    }

    #[cfg(windows)]
    impl Drop for Diverted {
        fn drop(&mut self) {
            use std::os::windows::io::{AsHandle, AsRawHandle, IntoRawHandle};
            if let Ok(copy) = self.0.as_handle().try_clone_to_owned() {
                let raw = copy.as_raw_handle();
                let _ = copy.into_raw_handle();
                // SAFETY: the copy is left open on purpose, so the handle stays valid.
                unsafe { SetStdHandle(STD_OUTPUT_HANDLE, raw.cast()) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_have_a_limit() {
        let text = format!("one\r\n\n{}\ntwo\nlast", "x".repeat(100));
        let mut input = BufReader::with_capacity(7, text.as_bytes());
        let mut line = Vec::new();
        let mut seen = Vec::new();
        loop {
            match read_line(&mut input, &mut line, 50).unwrap() {
                Line::End => break,
                Line::TooLong => seen.push("too long".to_owned()),
                Line::Whole => seen.push(String::from_utf8(line.trim_ascii().to_vec()).unwrap()),
            }
            assert!(line.len() <= 50);
        }
        assert_eq!(seen, ["one", "", "too long", "two", "last"]);
    }
}
