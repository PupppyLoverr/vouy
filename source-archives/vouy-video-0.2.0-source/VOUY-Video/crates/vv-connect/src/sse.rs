//! Reads server-sent events from chunks of bytes, in the WHATWG format.

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SseEvent {
    pub name: String,
    pub data: String,
}

#[derive(Default)]
pub(crate) struct Reader {
    line: Vec<u8>,
    after_cr: bool,
    started: bool,
    name: String,
    data: String,
    has_data: bool,
    /// Id of the last event, for resuming.
    pub last_id: Option<String>,
    /// How long the server wants the client to wait before it connects again.
    pub retry: Option<u64>,
}

impl Reader {
    /// A reader for the continued stream after a break.
    pub fn after_break(&self) -> Reader {
        Reader { last_id: self.last_id.clone(), retry: self.retry, ..Reader::default() }
    }

    /// How many bytes of an unfinished event are kept.
    pub fn held(&self) -> usize {
        self.line.len() + self.data.len()
    }

    /// Takes the next bytes and returns the events that are now complete. Events with empty data are left out.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        let mut events = vec![];
        for &b in bytes {
            match b {
                b'\n' if self.after_cr => self.after_cr = false,
                b'\n' | b'\r' => {
                    self.after_cr = b == b'\r';
                    let line = std::mem::take(&mut self.line);
                    self.end_line(&line, &mut events);
                }
                _ => {
                    self.after_cr = false;
                    self.line.push(b);
                }
            }
        }
        events
    }

    fn end_line(&mut self, line: &[u8], events: &mut Vec<SseEvent>) {
        let line = if self.started { line } else { line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line) };
        self.started = true;
        if line.is_empty() {
            let name = std::mem::take(&mut self.name);
            let data = std::mem::take(&mut self.data);
            if std::mem::take(&mut self.has_data) && !data.is_empty() {
                events.push(SseEvent { name: if name.is_empty() { "message".into() } else { name }, data });
            }
            return;
        }
        let text = String::from_utf8_lossy(line);
        let (field, value) = text.split_once(':').unwrap_or((&text, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "data" => {
                if self.has_data {
                    self.data.push('\n');
                }
                self.has_data = true;
                self.data.push_str(value);
            }
            "event" => self.name = value.to_owned(),
            "id" if !value.contains('\0') => self.last_id = (!value.is_empty()).then(|| value.to_owned()),
            "retry" => self.retry = value.parse().ok().or(self.retry),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_ending_and_split() {
        let text = "\u{feff}: hello\r\nid: 7\r\nretry: 20\r\ndata:\r\n\r\nevent: ping\ndata: a\ndata:  b\n\ndata: {\"x\":\"ü\"}\r\rdata: open";
        for size in 1..text.len() {
            let mut reader = Reader::default();
            let events: Vec<SseEvent> = text.as_bytes().chunks(size).flat_map(|c| reader.push(c)).collect();
            let ev = |name: &str, data: &str| SseEvent { name: name.into(), data: data.into() };
            assert_eq!(events, [ev("ping", "a\n b"), ev("message", "{\"x\":\"ü\"}")], "chunks of {size}");
            assert_eq!((reader.last_id.as_deref(), reader.retry), (Some("7"), Some(20)));
        }
    }
}
