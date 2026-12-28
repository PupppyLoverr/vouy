//! Reads HTTP/1.1 requests with limits on size and time.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 64 << 10;
const MAX_HEADERS: usize = 100;
/// Request bodies in memory at one time, over all connections.
const MAX_BODIES: usize = 256 << 20;

pub struct Head {
    pub method: String,
    pub path: String,
    pub http11: bool,
    headers: Vec<(String, String)>,
}

impl Head {
    /// The value of a header. Repeated headers are joined as HTTP defines it.
    pub fn get(&self, name: &str) -> Option<String> {
        let mut values = self.headers.iter().filter(|(n, _)| n == name).map(|(_, v)| v.as_str());
        let first = values.next()?.to_owned();
        Some(values.fold(first, |all, next| format!("{all}, {next}")))
    }

    pub fn wants_close(&self) -> bool {
        let connection = self.get("connection").unwrap_or_default().to_ascii_lowercase();
        connection.split(',').any(|t| t.trim() == "close") || !self.http11
    }
}

/// Why a request could not be read.
#[derive(Debug)]
pub enum Trouble {
    /// The client went away, or an unused connection ran out of time. No answer is due.
    Gone,
    Status(u16, &'static str),
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Trouble::Status(408, "The request took too long to arrive"),
            _ => Trouble::Gone,
        }
    }
}

/// A connection with the bytes that were read ahead.
pub struct Reader {
    pub socket: TcpStream,
    buffer: Vec<u8>,
}

/// Counts request bodies in memory. Gives the space back when dropped.
pub struct Share {
    total: Arc<AtomicUsize>,
    mine: usize,
}

impl Share {
    pub fn new(total: Arc<AtomicUsize>) -> Self {
        Share { total, mine: 0 }
    }

    fn grow(&mut self, bytes: usize) -> Result<(), Trouble> {
        self.mine += bytes;
        if self.total.fetch_add(bytes, Ordering::Relaxed) + bytes > MAX_BODIES {
            return Err(Trouble::Status(503, "The server is busy with other large requests. Try again in a moment"));
        }
        Ok(())
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.total.fetch_sub(self.mine, Ordering::Relaxed);
    }
}

impl Reader {
    pub fn new(socket: TcpStream) -> Self {
        Reader { socket, buffer: Vec::new() }
    }

    fn fill(&mut self, end: Instant) -> Result<usize, Trouble> {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Trouble::Status(408, "The request took too long to arrive"));
        }
        self.socket.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        let mut chunk = [0; 16 << 10];
        loop {
            match self.socket.read(&mut chunk) {
                Ok(count) => {
                    self.buffer.extend_from_slice(&chunk[..count]);
                    return Ok(count);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// Waits up to `idle` for a request to begin, then up to `limit` for its head. `begun` runs in between.
    pub fn head(&mut self, idle: Duration, limit: Duration, begun: impl FnOnce()) -> Result<Head, Trouble> {
        if self.buffer.is_empty() {
            match self.fill(Instant::now() + idle) {
                Ok(0) | Err(_) => return Err(Trouble::Gone),
                Ok(_) => {}
            }
        }
        begun();
        let end = Instant::now() + limit;
        loop {
            if let Some((head, used)) = parse_head(&self.buffer)? {
                self.buffer.drain(..used);
                return Ok(head);
            }
            if self.buffer.len() >= MAX_HEAD {
                return Err(Trouble::Status(431, "The headers are too large"));
            }
            if self.fill(end)? == 0 {
                return Err(Trouble::Gone);
            }
        }
    }

    /// Reads the body that belongs to a head.
    pub fn body(&mut self, head: &Head, max: usize, limit: Duration, share: &mut Share) -> Result<Vec<u8>, Trouble> {
        let too_large = Trouble::Status(413, "The request is too large");
        let coding = head.get("transfer-encoding");
        let length = match (head.get("content-length"), &coding) {
            (Some(_), Some(_)) => return Err(Trouble::Status(400, "A request has either Content-Length or Transfer-Encoding, not both")),
            (Some(text), None) => {
                if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Trouble::Status(400, "Content-Length is not a number"));
                }
                match text.parse::<usize>() {
                    Ok(length) if length <= max => Some(length),
                    _ => return Err(too_large),
                }
            }
            (None, None) => Some(0),
            (None, Some(coding)) if coding.eq_ignore_ascii_case("chunked") && head.http11 => None,
            _ => return Err(Trouble::Status(501, "This Transfer-Encoding is not supported")),
        };
        if head.get("expect").is_some_and(|e| e.eq_ignore_ascii_case("100-continue")) && self.buffer.is_empty() && length != Some(0) {
            self.socket.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").map_err(|_| Trouble::Gone)?;
        }
        let end = Instant::now() + limit;
        let mut body = Vec::new();
        if let Some(length) = length {
            self.take(length, &mut body, end, share)?;
            return Ok(body);
        }
        loop {
            let line = self.line(end)?;
            let size = line.split(';').next().unwrap_or("").trim();
            let bad = Trouble::Status(400, "The chunked body is not valid");
            if size.is_empty() || size.len() > 8 || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad);
            }
            let size = usize::from_str_radix(size, 16).unwrap_or(usize::MAX);
            if size == 0 {
                let mut trailers = 0;
                while !self.line(end)?.is_empty() {
                    trailers += 1;
                    if trailers > MAX_HEADERS {
                        return Err(Trouble::Status(431, "The trailers are too large"));
                    }
                }
                return Ok(body);
            }
            if size > max - body.len() {
                return Err(too_large);
            }
            self.take(size, &mut body, end, share)?;
            if !self.line(end)?.is_empty() {
                return Err(bad);
            }
        }
    }

    fn take(&mut self, mut count: usize, body: &mut Vec<u8>, end: Instant, share: &mut Share) -> Result<(), Trouble> {
        while count > 0 {
            if self.buffer.is_empty() && self.fill(end)? == 0 {
                return Err(Trouble::Gone);
            }
            let part = count.min(self.buffer.len());
            share.grow(part)?;
            body.extend(self.buffer.drain(..part));
            count -= part;
        }
        Ok(())
    }

    fn line(&mut self, end: Instant) -> Result<String, Trouble> {
        loop {
            if let Some(at) = self.buffer.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.buffer.drain(..=at).collect();
                return Ok(String::from_utf8_lossy(line.trim_ascii_end()).into_owned());
            }
            if self.buffer.len() > 4096 {
                return Err(Trouble::Status(400, "The chunked body is not valid"));
            }
            if self.fill(end)? == 0 {
                return Err(Trouble::Gone);
            }
        }
    }

    /// True when the client has closed its side.
    pub fn is_gone(&self) -> bool {
        if self.socket.set_nonblocking(true).is_err() {
            return true;
        }
        let peeked = self.socket.peek(&mut [0]);
        let restored = self.socket.set_nonblocking(false);
        match peeked {
            Ok(count) => count == 0 || restored.is_err(),
            Err(error) => !matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted),
        }
    }

    /// Reads and drops a little of what is still arriving, so that closing does not destroy an answer on its way.
    pub fn drain(&mut self) {
        let _ = self.socket.shutdown(std::net::Shutdown::Write);
        let end = Instant::now() + Duration::from_millis(500);
        let mut total = 0;
        while total < 4 << 20 {
            self.buffer.clear();
            match self.fill(end) {
                Ok(count) if count > 0 => total += count,
                _ => return,
            }
        }
    }
}

/// `None` when more bytes are needed.
pub fn parse_head(bytes: &[u8]) -> Result<Option<(Head, usize)>, Trouble> {
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut request = httparse::Request::new(&mut headers);
    let used = match request.parse(bytes) {
        Ok(httparse::Status::Complete(used)) => used,
        Ok(httparse::Status::Partial) => return Ok(None),
        Err(httparse::Error::TooManyHeaders) => return Err(Trouble::Status(431, "There are too many headers")),
        Err(_) => return Err(Trouble::Status(400, "This is not a valid HTTP request")),
    };
    if used > MAX_HEAD {
        return Err(Trouble::Status(431, "The headers are too large"));
    }
    let target = request.path.unwrap_or("");
    // A full address is allowed as the target. Its path is what counts here.
    let target = target.split_once("://").map_or(target, |(_, rest)| rest.find('/').map_or("/", |at| &rest[at..]));
    let headers = request.headers.iter().map(|h| (h.name.to_ascii_lowercase(), String::from_utf8_lossy(h.value.trim_ascii()).into_owned())).collect();
    let head = Head {
        method: request.method.unwrap_or("").to_owned(),
        path: target.split(['?', '#']).next().unwrap_or("").to_owned(),
        http11: request.version == Some(1),
        headers,
    };
    Ok(Some((head, used)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heads() {
        let (head, used) = parse_head(b"POST /mcp?token=x HTTP/1.1\r\nHost: a\r\nX-A:  1 \r\nx-a: 2\r\n\r\nrest").unwrap().unwrap();
        assert_eq!((head.method.as_str(), head.path.as_str(), head.http11, used), ("POST", "/mcp", true, 57));
        assert_eq!(head.get("x-a").as_deref(), Some("1, 2"));
        assert_eq!(head.get("x-b"), None);
        assert!(!head.wants_close());
        let (head, _) = parse_head(b"GET http://localhost:1/mcp HTTP/1.0\r\n\r\n").unwrap().unwrap();
        assert_eq!((head.path.as_str(), head.wants_close()), ("/mcp", true));
        assert!(parse_head(b"POST /mcp HTTP/1.1\r\nHost").unwrap().is_none());
        assert!(matches!(parse_head(b"\x16\x03\x01\x02\x00"), Err(Trouble::Status(400, _))));
        let many = format!("GET / HTTP/1.1\r\n{}\r\n", "a: b\r\n".repeat(200));
        assert!(matches!(parse_head(many.as_bytes()), Err(Trouble::Status(431, _))));
    }
}
