//! Limits for one import. A small file can describe far more than it holds
//! (a component used by many instances, a path shared by many layers, one long
//! list per character), so everything that is copied or searched repeatedly is
//! charged here. The counters are per thread: an import runs on one thread.

use std::cell::Cell;

/// Most layers a document may get, counting copies made for instances.
pub const MAX_NODES: usize = 200_000;
/// Bytes of copied content (instance copies, shared paths and styles).
const MAX_COPIED: u64 = 768 << 20;
/// Steps of repeated searching.
const MAX_WORK: u64 = 200_000_000;

/// What an import had to leave out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    /// Some layers, outlines or instance contents are missing because of a limit.
    pub cut: bool,
    /// Images that are too large, or did not fit with the others.
    pub images_left_out: usize,
    pub misses: Misses,
}

/// Things in the file that the document model has no place for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Misses {
    pub videos: usize,
    /// Pattern and other paints of an unknown kind.
    pub paints: usize,
    /// Lines with an end mark that the model does not have, or with other marks on some of their ends.
    pub line_ends: usize,
    /// Pictures that were turned freely or mirrored inside of their layer.
    pub picture_places: usize,
    /// Effects of an unknown kind.
    pub effects: usize,
}

thread_local! {
    static MISSES: Cell<Misses> = const { Cell::new(Misses { videos: 0, paints: 0, line_ends: 0, picture_places: 0, effects: 0 }) };
    static COPIED: Cell<u64> = const { Cell::new(0) };
    static WORK: Cell<u64> = const { Cell::new(0) };
    static CUT: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn start() {
    COPIED.set(MAX_COPIED);
    WORK.set(MAX_WORK);
    CUT.set(false);
    MISSES.set(Misses::default());
}

fn charge(cell: &'static std::thread::LocalKey<Cell<u64>>, n: u64) -> bool {
    match cell.get().checked_sub(n) {
        Some(left) => {
            cell.set(left);
            true
        }
        None => {
            cell.set(0);
            CUT.set(true);
            false
        }
    }
}

/// Room for `bytes` more of copied content?
pub(crate) fn copied(bytes: usize) -> bool {
    charge(&COPIED, bytes as u64)
}

/// Room for `steps` more of searching?
pub(crate) fn work(steps: usize) -> bool {
    charge(&WORK, steps as u64)
}

pub(crate) fn miss(f: impl FnOnce(&mut Misses)) {
    let mut m = MISSES.get();
    f(&mut m);
    MISSES.set(m);
}

pub(crate) fn miss_paint(kind: &str) {
    miss(|m| if kind == "VIDEO" { m.videos += 1 } else { m.paints += 1 });
}

pub(crate) fn report(images_left_out: usize) -> Report {
    Report { cut: CUT.get(), images_left_out, misses: MISSES.get() }
}

pub(crate) fn mark_cut() {
    CUT.set(true);
}

/// Rough size in memory of a JSON value.
pub(crate) fn weight(v: &serde_json::Value) -> usize {
    use serde_json::Value;
    64 + match v {
        Value::String(s) => s.len(),
        Value::Array(a) => a.iter().map(weight).sum(),
        Value::Object(o) => o.iter().map(|(k, v)| 32 + k.len() + weight(v)).sum(),
        _ => 0,
    }
}
