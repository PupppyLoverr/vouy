//! Ctrl+C while the built-in AI works. The first one lets the running step end and leaves the job where it is, the
//! second ends the program at once. Either way the job can go on later, and the person is told how.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;
use vv_tools::assistant::Controls;

static PRESSED: AtomicU32 = AtomicU32::new(0);

#[cfg(unix)]
fn listen() {
    extern "C" fn pressed(_: i32) {
        PRESSED.fetch_add(1, Relaxed);
    }
    unsafe extern "C" {
        fn signal(number: i32, handler: usize) -> usize;
    }
    // SAFETY: 2 is Ctrl+C everywhere, and the function that answers it only counts.
    unsafe { signal(2, pressed as extern "C" fn(i32) as usize) };
}

#[cfg(windows)]
fn listen() {
    extern "system" fn pressed(what: u32) -> i32 {
        // 0 is Ctrl+C. Everything else ends the program as usual.
        i32::from(what == 0 && PRESSED.fetch_add(1, Relaxed) < u32::MAX)
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(act: extern "system" fn(u32) -> i32, add: i32) -> i32;
    }
    // SAFETY: the function that answers only counts.
    unsafe { SetConsoleCtrlHandler(pressed, 1) };
}

#[cfg(not(any(unix, windows)))]
fn listen() {}

/// Runs a job that Ctrl+C can leave. `on` is how it goes on later.
pub(super) fn watched<T>(controls: &Controls, on: &str, job: impl FnOnce() -> T) -> T {
    listen();
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut left = false;
            while !done.load(Relaxed) {
                match PRESSED.load(Relaxed) {
                    0 => {}
                    1 if left => {}
                    1 => {
                        left = true;
                        controls.leave();
                        eprintln!("\nThe job stops as soon as the step that runs now has ended. Press Ctrl+C again to end at once.");
                    }
                    _ => {
                        eprintln!("\nEnded. The job waits. Go on with: {on}");
                        std::process::exit(130);
                    }
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        });
        let out = job();
        done.store(true, Relaxed);
        out
    })
}
