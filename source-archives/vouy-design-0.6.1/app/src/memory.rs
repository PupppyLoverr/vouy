//! Gives memory back while nobody works in the window.

use std::time::{Duration, Instant};

use gpui::{Context, Window};
use vouy_design_core::render;

use crate::workspace::Workspace;

/// So long nothing has to be drawn before memory is freed.
const QUIET: Duration = Duration::from_secs(6);
/// The same for a window that is not the one in use.
const QUIET_BEHIND: Duration = Duration::from_secs(1);
/// Decoded pictures that stay while nothing happens.
const KEEP_PICTURES: usize = 8 << 20;

/// When the canvas was drawn last, and whether memory was freed since.
pub struct Rest {
    drawn: Instant,
    done: bool,
}

impl Default for Rest {
    fn default() -> Self {
        Self { drawn: Instant::now(), done: false }
    }
}

impl Rest {
    pub fn drawn(&mut self) {
        *self = Self::default();
    }

    #[cfg(test)]
    pub fn long_ago(&mut self) {
        self.drawn = self.drawn.checked_sub(QUIET).unwrap_or(self.drawn);
    }

    fn is_due(&self, active: bool) -> bool {
        !self.done && self.drawn.elapsed() >= if active { QUIET } else { QUIET_BEHIND }
    }
}

impl Workspace {
    /// Frees what can be made again quickly. Called every few seconds.
    pub fn rest(&mut self, window: &mut Window, _: &mut Context<Self>) {
        if !self.rest.is_due(window.is_window_active()) || self.gesture.is_some() || self.preview {
            return;
        }
        self.rest.done = true;
        self.tiles.trim(window);
        render::rest(KEEP_PICTURES);
        give_back();
    }
}

/// glibc keeps freed memory for each thread. Few arenas and a fixed limit for large blocks,
/// which go back to the system at once, keep that small.
pub fn prepare() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: both calls only set limits of the allocator, before other threads start.
        unsafe {
            mallopt(M_ARENA_MAX, 3);
            mallopt(M_MMAP_THRESHOLD, 192 << 10);
        }
    }
}

/// Returns free memory to the system.
pub fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: glibc allows this call from any thread at any time.
        unsafe { malloc_trim(0) };
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
const M_MMAP_THRESHOLD: i32 = -3;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const M_ARENA_MAX: i32 = -8;

#[cfg(all(target_os = "linux", target_env = "gnu"))]
unsafe extern "C" {
    fn mallopt(what: i32, value: i32) -> i32;
    fn malloc_trim(pad: usize) -> i32;
}
