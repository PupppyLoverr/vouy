//! The messages of one HTTP response, between the call that makes them and the connection that sends them.

use parking_lot::{Condvar, Mutex};
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_EVENTS: usize = 1000;
const MAX_KEPT_BYTES: usize = 8 << 20;

pub struct Event {
    pub text: String,
    /// The JSON-RPC error code when this is an error response.
    pub code: Option<i64>,
    pub last: bool,
}

pub struct Stream {
    pub id: String,
    /// Sent events stay for a client that comes back for them.
    keep: bool,
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    events: VecDeque<Arc<Event>>,
    /// The number of the first event in the queue. The first event of a stream has number 1.
    first: u64,
    bytes: usize,
    finished: bool,
    reader: u64,
    attached: bool,
    left: Option<Instant>,
}

pub enum Next {
    Event(u64, Arc<Event>),
    Waiting,
    /// No more events will come, or another connection reads the stream now.
    Over,
}

impl Stream {
    pub fn new(id: String, keep: bool) -> Self {
        Stream { id, keep, state: Mutex::new(State { first: 1, ..State::default() }), wake: Condvar::new() }
    }

    pub fn push(&self, message: &Value, last: bool) {
        let essential = last || message.get("id").is_some();
        let event = Event { text: message.to_string(), code: message.get("error").and_then(|e| e["code"].as_i64()), last };
        let mut state = self.state.lock();
        if state.finished || !essential && !self.keep && state.events.len() >= MAX_EVENTS {
            return;
        }
        state.bytes += event.text.len();
        state.events.push_back(Arc::new(event));
        state.finished = last;
        while self.keep && state.events.len() > 1 && (state.events.len() > MAX_EVENTS || state.bytes > MAX_KEPT_BYTES) {
            state.drop_first();
        }
        self.wake.notify_all();
    }

    /// Ends the stream without a last message.
    pub fn close(&self) {
        self.state.lock().finished = true;
        self.wake.notify_all();
    }

    /// Makes the caller the only reader and returns its number.
    pub fn attach(&self) -> u64 {
        let mut state = self.state.lock();
        state.reader += 1;
        state.attached = true;
        self.wake.notify_all();
        state.reader
    }

    pub fn detach(&self, reader: u64) {
        let mut state = self.state.lock();
        if state.reader == reader {
            state.attached = false;
            state.left = Some(Instant::now());
        }
    }

    pub fn is_attached(&self) -> bool {
        self.state.lock().attached
    }

    /// How long nobody has read the stream.
    pub fn unread(&self) -> Option<Duration> {
        let state = self.state.lock();
        if state.attached { None } else { Some(state.left.map_or(Duration::ZERO, |at| at.elapsed())) }
    }

    /// The event after number `seen`, waiting up to `limit` for one. A stream that is not kept drops the events up to `seen`.
    pub fn next(&self, reader: u64, seen: u64, limit: Duration) -> Next {
        let end = Instant::now() + limit;
        let mut state = self.state.lock();
        while !self.keep && state.first <= seen && !state.events.is_empty() {
            state.drop_first();
        }
        loop {
            if state.reader != reader {
                return Next::Over;
            }
            let number = state.first.max(seen + 1);
            if let Some(event) = state.events.get((number - state.first) as usize) {
                return Next::Event(number, event.clone());
            }
            if state.finished {
                return Next::Over;
            }
            if self.wake.wait_until(&mut state, end).timed_out() {
                return Next::Waiting;
            }
        }
    }
}

impl State {
    fn drop_first(&mut self) {
        if let Some(event) = self.events.pop_front() {
            self.bytes -= event.text.len();
            self.first += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(stream: &Stream, reader: u64, seen: u64) -> Option<(u64, String)> {
        match stream.next(reader, seen, Duration::from_millis(1)) {
            Next::Event(number, event) => Some((number, event.text.clone())),
            _ => None,
        }
    }

    #[test]
    fn replays_what_a_reader_missed() {
        let stream = Stream::new("s".into(), true);
        (1..=3).for_each(|n| stream.push(&json!(n), false));
        let first = stream.attach();
        assert_eq!(read(&stream, first, 0), Some((1, "1".into())));
        let second = stream.attach();
        assert!(matches!(stream.next(first, 1, Duration::ZERO), Next::Over), "the old connection stops");
        assert_eq!(read(&stream, second, 1), Some((2, "2".into())));
        stream.push(&json!({"result": 4}), true);
        stream.push(&json!(5), false);
        assert_eq!(read(&stream, second, 3), Some((4, r#"{"result":4}"#.into())));
        assert!(matches!(stream.next(second, 4, Duration::ZERO), Next::Over));
    }

    #[test]
    fn drops_what_was_sent() {
        let stream = Stream::new("s".into(), false);
        (1..=3).for_each(|n| stream.push(&json!(n), false));
        let reader = stream.attach();
        assert_eq!(read(&stream, reader, 0), Some((1, "1".into())));
        assert_eq!(read(&stream, reader, 0), Some((1, "1".into())), "still there until the reader goes on");
        assert_eq!(read(&stream, reader, 1), Some((2, "2".into())));
        assert_eq!(stream.state.lock().events.len(), 2);
        assert_eq!(read(&stream, reader, 3), None);
        stream.push(&json!(4), false);
        assert_eq!(read(&stream, reader, 3), Some((4, "4".into())));
    }

    #[test]
    fn a_reader_that_never_comes_does_not_fill_memory() {
        for keep in [true, false] {
            let stream = Stream::new("s".into(), keep);
            (0..5000).for_each(|n| stream.push(&json!({"method": "x", "n": n}), false));
            stream.push(&json!({"id": 1, "result": {}}), true);
            assert!(stream.state.lock().events.len() <= MAX_EVENTS + 1);
            assert!(stream.state.lock().events.back().unwrap().last);
        }
    }
}
