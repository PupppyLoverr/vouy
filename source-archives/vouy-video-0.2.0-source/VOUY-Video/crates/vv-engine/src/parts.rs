//! Exports in parts that are kept. A film is cut at its cuts into pieces of 5 to 20 seconds. Each piece is named after everything
//! that shows in it, so a piece whose name is still there need not be made again.

pub(crate) mod plan;
mod sha;
pub(crate) mod store;

pub(crate) use plan::{Part, Plan, Planner, Print};
pub(crate) use store::{Broken, PartFile, Store};

use serde::{Deserialize, Serialize};

/// A name for some data that no other data has.
pub(crate) fn sha_name(data: &[u8]) -> String {
    let mut s = sha::Sha::new();
    s.update(data);
    Print(s.finish()).to_string()
}

/// How many parts a film has, and how many of them were there already.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parts {
    pub all: usize,
    /// From an earlier export, or from this one before it was stopped.
    pub kept: usize,
    pub made: usize,
    /// Why the film is written in one piece instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<String>,
    /// Why so many parts had to be made again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub because: Option<String>,
}

/// Free on the drive of the parts when they are kept.
const LEAVE: u64 = if cfg!(test) { 1 << 20 } else { 5 << 30 };
/// All kept parts together.
pub(crate) const LIMIT: u64 = 20 << 30;
/// What writing a film needs beyond its parts.
const SPARE: u64 = if cfg!(test) { 1 << 20 } else { 256 << 20 };

/// What the drives have room for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Room {
    /// The parts stay after the film is written.
    Keep,
    /// Each part goes when it lies in the film.
    Lean,
    /// The drive of the parts is too full for them. The film has a drive of its own.
    Whole,
    /// Bytes that are needed and that are free.
    None(u64, u64),
}

/// `film` is the size the film will have, `there` the parts that are finished, `biggest` the largest of them. The free
/// bytes are those of the drive of the parts and of the film, None when the system does not say.
pub(crate) fn room(film: u64, there: u64, biggest: u64, parts: Option<u64>, target: Option<u64>, same: bool) -> Room {
    let rest = film.saturating_sub(there);
    // Parts that are small beside the room that is left harm nobody.
    let leave = LEAVE.min(film.saturating_mul(20));
    let (parts, target) = (parts.unwrap_or(u64::MAX), target.unwrap_or(u64::MAX));
    if same {
        if film <= LIMIT && parts >= (rest + film).saturating_add(leave) {
            return Room::Keep;
        }
        // While the film grows by a part, that part is there twice.
        let need = rest + biggest + SPARE;
        return if parts >= need { Room::Lean } else { Room::None(need, parts) };
    }
    if target < film + SPARE {
        return Room::None(film + SPARE, target);
    }
    if parts < rest + SPARE {
        return Room::Whole;
    }
    if film <= LIMIT && parts >= rest.saturating_add(leave) { Room::Keep } else { Room::Lean }
}

/// "6.7 GB"
pub(crate) fn size(bytes: u64) -> String {
    match bytes as f64 / 1e9 {
        g if g >= 10.0 => format!("{g:.0} GB"),
        g if g >= 1.0 => format!("{g:.1} GB"),
        g => format!("{:.0} MB", (g * 1000.0).max(1.0)),
    }
}

pub(crate) fn too_small(need: u64, free: u64) -> String {
    format!("This needs {}. {} are free.", size(need), size(free))
}

/// Whether two places are on one drive. True when nobody knows, which asks for more room rather than less.
pub(crate) fn same_drive(a: &std::path::Path, b: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev(),
            _ => true,
        }
    }
    #[cfg(not(unix))]
    {
        let drive = |p: &std::path::Path| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase());
        drive(a) == drive(b)
    }
}

/// Bytes that are free for this program where `dir` is. None when the system does not say.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn free_space(dir: &std::path::Path) -> Option<u64> {
    use std::ffi::{CString, c_char, c_int, c_ulong};
    use std::os::unix::ffi::OsStrExt;
    /// The beginning of `struct statvfs`. Counts of blocks have 64 bits on Linux and 32 on macOS.
    #[repr(C)]
    struct Stat {
        block: c_ulong,
        fragment: c_ulong,
        blocks: Count,
        free: Count,
        available: Count,
        rest: [u64; 16],
    }
    #[cfg(target_os = "linux")]
    type Count = u64;
    #[cfg(target_os = "macos")]
    type Count = u32;
    unsafe extern "C" {
        fn statvfs(path: *const c_char, out: *mut Stat) -> c_int;
    }
    let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut s = std::mem::MaybeUninit::<Stat>::zeroed();
    // SAFETY: the path ends with a zero byte, and the buffer is larger than what the system writes.
    let s = unsafe { if statvfs(path.as_ptr(), s.as_mut_ptr()) != 0 { return None } else { s.assume_init() } };
    let _ = (s.block, s.blocks, s.free, s.rest);
    Some(s.available as u64 * s.fragment as u64)
}

#[cfg(windows)]
pub(crate) fn free_space(dir: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(path: *const u16, available: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // SAFETY: the path ends with a zero, and the two numbers that are not wanted may be null.
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut available, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(available)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(crate) fn free_space(_: &std::path::Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_drive_is_seen_early() {
        let (mb, big) = (1 << 20, 1u64 << 40);
        assert_eq!(room(100 * mb, 0, 0, Some(big), Some(big), true), Room::Keep);
        assert_eq!(room(100 * mb, 0, 5 * mb, Some(150 * mb), Some(150 * mb), true), Room::Lean);
        assert_eq!(room(100 * mb, 90 * mb, 5 * mb, Some(20 * mb), Some(20 * mb), true), Room::Lean, "what is there needs no room");
        assert_eq!(room(100 * mb, 0, 5 * mb, Some(50 * mb), Some(50 * mb), true), Room::None(106 * mb, 50 * mb));
        assert_eq!(room(100 * mb, 0, 5 * mb, Some(50 * mb), Some(big), false), Room::Whole);
        assert_eq!(room(100 * mb, 0, 5 * mb, Some(big), Some(50 * mb), false), Room::None(101 * mb, 50 * mb));
        assert_eq!(room(LIMIT + 1, 0, 5 * mb, None, None, true), Room::Lean, "more than all kept parts may take");
        assert_eq!(too_small(12_000_000_000, 6_700_000_000), "This needs 12 GB. 6.7 GB are free.");
    }
}
