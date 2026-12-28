//! Keeps FFmpeg quiet and turns its error codes into short sentences.

use crate::ffi;
use parking_lot::Mutex;
use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_int};
use std::sync::Once;

thread_local!(static HERE: RefCell<Option<String>> = const { RefCell::new(None) });
/// The last line from FFmpeg's own worker threads.
static ANYWHERE: Mutex<Option<String>> = Mutex::new(None);

extern "C" fn sink(_level: c_int, line: *const c_char) {
    if line.is_null() {
        return;
    }
    let text = unsafe { CStr::from_ptr(line) }.to_string_lossy();
    let text = clean(&text);
    if text.is_empty() {
        return;
    }
    *ANYWHERE.lock() = Some(text.clone());
    let _ = HERE.try_with(|h| {
        if let Ok(mut h) = h.try_borrow_mut() {
            *h = Some(text);
        }
    });
}

/// Drops the "[h264 @ 0x55d0]" part.
fn clean(line: &str) -> String {
    let mut s = line.trim();
    while let Some(rest) = s.strip_prefix('[').and_then(|r| r.split_once(']')).filter(|(a, _)| a.contains(" @ ")).map(|(_, b)| b) {
        s = rest.trim_start();
    }
    s.trim_end_matches(['.', '\n']).to_string()
}

pub fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe { ffi::vv_init(sink) });
    HERE.with_borrow_mut(|h| *h = None);
    *ANYWHERE.lock() = None;
}

pub fn last() -> Option<String> {
    HERE.with_borrow_mut(|h| h.take()).or_else(|| ANYWHERE.lock().take())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Code {
    Eof = 0,
    BadData = 1,
    NoDecoder = 2,
    NoStream = 3,
    NoMemory = 5,
    NoSpace = 6,
    NoEncoder = 8,
}

pub fn is(code: c_int, which: Code) -> bool {
    code == unsafe { ffi::vv_error_code(which as c_int) }
}

const FULL: &str = "The disk is full. Free some space and try again.";

/// A plain reason why a file could not be written.
pub fn io(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::StorageFull { FULL.into() } else { format!("{e}.") }
}

/// A plain reason for a failed call, with FFmpeg's own words when they add something.
pub fn reason(code: c_int) -> String {
    let detail = last();
    let known = [
        (Code::NoMemory, "There is not enough memory for this."),
        (Code::NoSpace, FULL),
        (Code::NoDecoder, "This version cannot decode the format inside the file."),
        (Code::NoEncoder, "This version does not include that encoder."),
        (Code::NoStream, "The file has no picture or sound of the kind asked for."),
        (Code::Eof, "The file ends before any picture or sound."),
    ];
    if let Some((_, text)) = known.iter().find(|(c, _)| is(code, *c)) {
        return text.to_string();
    }
    let plain = if is(code, Code::BadData) {
        "The file is damaged, or it is not a media file.".to_string()
    } else {
        let mut buf = [0 as c_char; 128];
        unsafe { ffi::vv_error_text(code, buf.as_mut_ptr(), buf.len() as c_int) };
        let mut t = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().trim().to_string();
        if !t.ends_with('.') {
            t.push('.');
        }
        t
    };
    match detail {
        Some(d) => format!("{plain} Detail: {d}."),
        None => plain,
    }
}

pub fn text(p: &[c_char]) -> String {
    let bytes: Vec<u8> = p.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_full_disk_is_said_plainly() {
        assert!(super::io(&std::io::ErrorKind::StorageFull.into()).starts_with("The disk is full."));
    }

    #[test]
    fn strips_addresses() {
        assert_eq!(super::clean("[mov,mp4 @ 0x55aa] moov atom not found\n"), "moov atom not found");
        assert_eq!(super::clean("[a @ 0x1] [b @ 0x2] text."), "text");
        assert_eq!(super::clean("[keep] this"), "[keep] this");
    }
}
