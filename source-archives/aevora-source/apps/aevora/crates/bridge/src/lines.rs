//! Small append-only files with one JSON value on each line.

use core_model::fsx;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Adds a line and waits until it is on disk.
pub fn append(path: &Path, value: &impl Serialize) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fsx::create_private_dir(dir)?;
    }
    let mut bytes = if ends_open(path) { b"\n".to_vec() } else { Vec::new() };
    serde_json::to_writer(&mut bytes, value)?;
    bytes.push(b'\n');
    let mut file = fsx::open_append(path)?;
    file.write_all(&bytes)?;
    file.sync_data()
}

/// True when a crash cut off the last line.
fn ends_open(path: &Path) -> bool {
    let last = || -> io::Result<u8> {
        let mut file = std::fs::File::open(path)?;
        file.seek(SeekFrom::End(-1))?;
        let mut byte = [0];
        file.read_exact(&mut byte)?;
        Ok(byte[0])
    };
    last().is_ok_and(|b| b != b'\n')
}

/// Every line that can be read, the oldest first.
pub fn read<T: DeserializeOwned>(path: &Path) -> Vec<T> {
    let bytes = std::fs::read(path).unwrap_or_default();
    bytes.split(|b| *b == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect()
}

/// The newest line that can be read.
pub fn last<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    bytes.rsplit(|b| *b == b'\n').find_map(|line| serde_json::from_slice(line).ok())
}

pub fn replace<T: Serialize>(path: &Path, items: &[T]) -> io::Result<()> {
    let mut bytes = Vec::new();
    for item in items {
        serde_json::to_writer(&mut bytes, item)?;
        bytes.push(b'\n');
    }
    fsx::write_atomic(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::scratch;

    #[test]
    fn a_cut_off_line_does_not_spoil_the_next_one() {
        let path = scratch("lines").join("a.jsonl");
        append(&path, &1).unwrap();
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"half\":").unwrap();
        assert_eq!(last::<u32>(&path), Some(1));
        append(&path, &2).unwrap();
        assert_eq!((read::<u32>(&path), last::<u32>(&path)), (vec![1, 2], Some(2)));
        replace(&path, &[2, 3]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "2\n3\n");
    }

    #[test]
    fn a_missing_file_is_empty() {
        assert!(read::<u32>(&scratch("lines-none").join("a.jsonl")).is_empty());
    }
}
