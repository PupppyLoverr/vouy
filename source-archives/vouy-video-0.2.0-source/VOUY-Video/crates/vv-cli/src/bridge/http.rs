//! The few parts of HTTP that a client of our own server needs.

use serde_json::Value;
use std::io::{self, BufRead, Read};

/// Header values are plain ASCII. Others travel as Base64 in the form the protocol sets out.
pub fn header_text(v: &str) -> String {
    let plain = v.bytes().all(|b| (0x20..0x7f).contains(&b)) && v.trim() == v && !v.starts_with("=?base64?");
    if plain { v.into() } else { format!("=?base64?{}?=", base64(v.as_bytes())) }
}

fn base64(data: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        for i in 0..4 {
            out.push(if i <= c.len() { SET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

pub struct Head {
    pub status: u16,
    fields: Vec<(String, String)>,
}

impl Head {
    pub fn get(&self, key: &str) -> Option<String> {
        self.fields.iter().find(|f| f.0 == key).map(|f| f.1.clone())
    }
}

pub fn read_head(r: &mut impl BufRead) -> io::Result<Head> {
    let mut line = String::new();
    r.read_line(&mut line)?;
    let status = line.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| io::Error::other("no answer"))?;
    let mut fields = vec![];
    loop {
        line.clear();
        if r.read_line(&mut line)? == 0 || line.trim().is_empty() {
            return Ok(Head { status, fields });
        }
        if let Some((k, v)) = line.split_once(':') {
            fields.push((k.trim().to_lowercase(), v.trim().into()));
        }
    }
}

/// The body of an answer, with a length, in chunks, or until the connection closes.
pub struct Body<R> {
    inner: R,
    chunked: bool,
    left: u64,
    done: bool,
}

impl<R: BufRead> Body<R> {
    pub fn new(inner: R, head: &Head) -> Self {
        let chunked = head.get("transfer-encoding").is_some_and(|t| t.to_lowercase().contains("chunked"));
        let left = if chunked { 0 } else { head.get("content-length").and_then(|n| n.parse().ok()).unwrap_or(u64::MAX) };
        Body { inner, chunked, left, done: false }
    }
}

impl<R: BufRead> Read for Body<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        if self.chunked && self.left == 0 {
            let mut line = String::new();
            self.inner.read_line(&mut line)?;
            if line.trim().is_empty() {
                line.clear();
                self.inner.read_line(&mut line)?;
            }
            self.left = u64::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        }
        if self.left == 0 {
            self.done = true;
            return Ok(0);
        }
        let most = (buf.len() as u64).min(self.left) as usize;
        let n = self.inner.read(&mut buf[..most])?;
        self.left -= n as u64;
        self.done = n == 0;
        Ok(n)
    }
}

/// Reads server-sent events and hands on their data as JSON.
pub fn events(r: impl BufRead, each: &mut dyn FnMut(Value) -> io::Result<()>) -> io::Result<()> {
    let mut data = String::new();
    for line in r.lines() {
        let line = line?;
        if line.is_empty() {
            if let Ok(v) = serde_json::from_str(&data) {
                each(v)?;
            }
            data.clear();
        } else if let Some(d) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(d.strip_prefix(' ').unwrap_or(d));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::BufReader;

    #[test]
    fn chunked_events_are_read_across_borders() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n10\r\ndata: {\"a\":1}\n\nd\r\n8\r\nata: {}\n\r\n1\r\n\n\r\n0\r\n\r\n";
        let mut r = BufReader::new(&raw[..]);
        let head = read_head(&mut r).unwrap();
        let mut got = vec![];
        events(BufReader::new(Body::new(r, &head)), &mut |v| {
            got.push(v);
            Ok(())
        })
        .unwrap();
        assert_eq!(got, [json!({ "a": 1 }), json!({})]);
    }

    #[test]
    fn header_values_stay_ascii() {
        assert_eq!(header_text("clip_add"), "clip_add");
        assert_eq!(header_text("é"), "=?base64?w6k=?=");
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"M"), "TQ==");
    }
}
