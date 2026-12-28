//! What the launcher and the app need to share one terminal on Windows. Does nothing on other systems.

use std::ffi::OsString;

/// Without a command the launcher is the MCP server, as its name says. The app itself would open its window.
pub fn arguments(mut given: Vec<OsString>) -> Vec<OsString> {
    let option = |a: &OsString| a.to_string_lossy().starts_with('-') && !["-h", "--help", "-V", "--version"].iter().any(|k| a == k);
    if given.first().is_none_or(option) {
        given.insert(0, "mcp".into());
    }
    given
}

#[cfg(not(windows))]
mod system {
    pub struct Job;

    impl Job {
        #[allow(clippy::new_without_default)]
        pub fn new() -> Self {
            Job
        }
        pub fn add(&self, _: &std::process::Child) {}
    }

    pub fn attach_console() {}
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::os::windows::io::{AsRawHandle, IntoRawHandle};
    use std::ptr::null;

    type Handle = *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(security: *const c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, class: i32, data: *const c_void, size: u32) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(which: u32) -> Handle;
        fn SetStdHandle(which: u32, handle: Handle) -> i32;
        fn GetFileType(file: Handle) -> u32;
    }

    /// JOBOBJECT_EXTENDED_LIMIT_INFORMATION
    #[repr(C)]
    #[derive(Default)]
    struct Limits {
        process_time: i64,
        job_time: i64,
        flags: u32,
        working_set: [usize; 2],
        processes: u32,
        affinity: usize,
        priority: u32,
        scheduling: u32,
        io: [u64; 6],
        memory: [usize; 4],
    }
    #[cfg(target_pointer_width = "64")]
    const _: () = assert!(size_of::<Limits>() == 144);
    const EXTENDED_LIMITS: i32 = 9;
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const SILENT_BREAKAWAY_OK: u32 = 0x1000;

    /// Ends the app when the launcher ends, however that happens.
    pub struct Job(Handle);

    impl Job {
        #[allow(clippy::new_without_default)]
        pub fn new() -> Self {
            // Programs that the app starts are not in the job: a browser opened to sign in has to stay.
            let limits = Limits { flags: KILL_ON_JOB_CLOSE | SILENT_BREAKAWAY_OK, ..Default::default() };
            // SAFETY: the struct matches the class and outlives the call. Windows closes the job when this process ends.
            unsafe {
                let job = CreateJobObjectW(null(), null());
                SetInformationJobObject(job, EXTENDED_LIMITS, (&raw const limits).cast(), size_of::<Limits>() as u32);
                Job(job)
            }
        }

        pub fn add(&self, child: &std::process::Child) {
            // SAFETY: both handles are open. Without a job the app still ends when its input does.
            unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle().cast()) };
        }
    }

    pub fn attach_console() {
        const PARENT: u32 = u32::MAX;
        const UNKNOWN: u32 = 0;
        let names = [(-10i32 as u32, "CONIN$"), (-11i32 as u32, "CONOUT$"), (-12i32 as u32, "CONOUT$")];
        // SAFETY: plain calls without memory of ours. A handle opened here stays open for the life of the process.
        unsafe {
            let given = names.map(|(which, _)| GetStdHandle(which));
            if AttachConsole(PARENT) == 0 {
                return;
            }
            for ((which, name), handle) in names.into_iter().zip(given) {
                if !handle.is_null() && GetFileType(handle) != UNKNOWN {
                    SetStdHandle(which, handle);
                } else if let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(name) {
                    SetStdHandle(which, f.into_raw_handle().cast());
                }
            }
        }
    }
}

pub use system::Job;

/// Connects a program with a window to the terminal it was started from, so that its commands can print there.
/// Input and output that already lead to a file, a pipe or a terminal stay as they are.
/// Only for commands: closing the terminal also ends a program that is connected to it.
pub fn attach_console() {
    system::attach_console();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_is_the_default() {
        let run = |line: &str| arguments(line.split_whitespace().map(OsString::from).collect()).join(" ".as_ref());
        for (given, wanted) in [("", "mcp"), ("--headless --http", "mcp --headless --http"), ("mcp --headless", "mcp --headless"), ("--version", "--version"), ("probe a.mp4", "probe a.mp4")] {
            assert_eq!(run(given), wanted);
        }
    }
}
