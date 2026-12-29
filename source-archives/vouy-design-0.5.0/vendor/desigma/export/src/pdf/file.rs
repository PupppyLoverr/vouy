//! The objects of a PDF file.

use flate2::{write::ZlibEncoder, Compression};
use std::collections::BTreeSet;
use std::io::Write;

const MAX_OUTPUT: usize = 256 * 1024 * 1024;

pub struct File {
    bytes: Vec<u8>,
    /// Where each object starts. Zero until it is written.
    offsets: Vec<usize>,
    /// Set when the file got too large. Later objects are dropped.
    pub full: bool,
}

impl File {
    pub fn new() -> Self {
        Self { bytes: b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec(), offsets: vec![0], full: false }
    }

    /// The number of an object that is written later.
    pub fn alloc(&mut self) -> usize {
        self.offsets.push(0);
        self.offsets.len() - 1
    }

    pub fn put(&mut self, number: usize, body: &[u8]) {
        if self.full || self.bytes.len() + body.len() > MAX_OUTPUT {
            self.full = true;
            return;
        }
        self.offsets[number] = self.bytes.len();
        self.bytes.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        self.bytes.extend_from_slice(body);
        self.bytes.extend_from_slice(b"\nendobj\n");
    }

    pub fn add(&mut self, body: &str) -> usize {
        let number = self.alloc();
        self.put(number, body.as_bytes());
        number
    }

    /// A stream that has the filters its dictionary names already.
    pub fn stream(&mut self, dictionary: &str, content: &[u8]) -> usize {
        let number = self.alloc();
        if self.full || content.len() > MAX_OUTPUT {
            self.full = true;
            return number;
        }
        let mut body = format!("<< {dictionary} /Length {} >>\nstream\n", content.len()).into_bytes();
        body.extend_from_slice(content);
        body.extend_from_slice(b"\nendstream");
        self.put(number, &body);
        number
    }

    pub fn packed(&mut self, dictionary: &str, content: &[u8]) -> usize {
        self.stream(&format!("{dictionary} /Filter /FlateDecode"), &pack(content))
    }

    pub fn finish(mut self, catalog: usize, info: usize) -> Result<Vec<u8>, String> {
        if self.full {
            return Err("The PDF would be larger than 256 MB. Export fewer frames at a time.".into());
        }
        let xref = self.bytes.len();
        let mut end = format!("xref\n0 {}\n0000000000 65535 f \n", self.offsets.len());
        for offset in &self.offsets[1..] {
            end += &format!("{offset:010} 00000 n \n");
        }
        end += &format!("trailer\n<< /Size {} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n", self.offsets.len());
        self.bytes.extend_from_slice(end.as_bytes());
        Ok(self.bytes)
    }
}

pub fn pack(content: &[u8]) -> Vec<u8> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    // Writing to memory does not fail.
    let _ = z.write_all(content);
    z.finish().unwrap_or_default()
}

/// Text for the title and other places outside of a page.
pub fn text(s: &str) -> String {
    let units: String = s.encode_utf16().map(|u| format!("{u:04X}")).collect();
    format!("<FEFF{units}>")
}

/// A number without an exponent and without zeros at its end.
pub fn num(v: f32, digits: usize) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let s = format!("{v:.digits$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s.is_empty() || s == "-0" { "0".into() } else { s.into() }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Font,
    State,
    Shading,
    XObject,
}

/// Drawing commands and the objects they name. The name of an object is its number.
#[derive(Default)]
pub struct Content {
    pub code: String,
    used: BTreeSet<(Kind, usize)>,
}

impl Content {
    pub fn name(&mut self, kind: Kind, number: usize) -> String {
        self.used.insert((kind, number));
        let letter = match kind {
            Kind::Font => 'F',
            Kind::State => 'G',
            Kind::Shading => 'S',
            Kind::XObject => 'X',
        };
        format!("/{letter}{number}")
    }

    pub fn push(&mut self, s: &str) {
        self.code.push_str(s);
        self.code.push('\n');
    }

    pub fn append(&mut self, other: Content) {
        self.code.push_str(&other.code);
        self.used.extend(other.used);
    }

    pub fn resources(&self) -> String {
        let mut out = String::from("<<");
        for (kind, key, letter) in [(Kind::Font, "Font", 'F'), (Kind::State, "ExtGState", 'G'), (Kind::Shading, "Shading", 'S'), (Kind::XObject, "XObject", 'X')] {
            let mut names = self.used.iter().filter(|(k, _)| *k == kind).peekable();
            if names.peek().is_some() {
                let list: String = names.map(|(_, n)| format!(" /{letter}{n} {n} 0 R")).collect();
                out += &format!(" /{key} <<{list} >>");
            }
        }
        out + " >>"
    }
}
