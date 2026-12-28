//! Windows gives a program with a window no terminal. A command borrows the
//! one it was typed in, and pipes and files that were given to it stay.

use std::ffi::c_void;
use std::fs::File;
use std::os::windows::io::IntoRawHandle;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn AttachConsole(process: u32) -> i32;
    fn FreeConsole() -> i32;
    fn GetStdHandle(which: u32) -> *mut c_void;
    fn SetStdHandle(which: u32, handle: *mut c_void) -> i32;
    fn GetFileType(handle: *mut c_void) -> u32;
}

const PARENT: u32 = u32::MAX;
const INPUT: u32 = -10i32 as u32;
const OUTPUT: u32 = -11i32 as u32;
const PROBLEMS: u32 = -12i32 as u32;

pub fn attach() -> bool {
    if std::env::args_os().len() < 2 {
        return false;
    }
    let given = [INPUT, OUTPUT, PROBLEMS].map(|which| {
        let handle = unsafe { GetStdHandle(which) };
        (which, handle, unsafe { GetFileType(handle) } != 0)
    });
    if given.iter().all(|(_, _, usable)| *usable) || unsafe { AttachConsole(PARENT) } == 0 {
        return false;
    }
    for (which, handle, usable) in given {
        let name = if which == INPUT { "CONIN$" } else { "CONOUT$" };
        let open = || File::options().read(true).write(true).open(name).ok().map(IntoRawHandle::into_raw_handle);
        if let Some(handle) = if usable { Some(handle) } else { open() } {
            unsafe { SetStdHandle(which, handle) };
        }
    }
    true
}

/// Closing the terminal must not close the window.
pub fn leave(attached: bool) {
    if attached {
        unsafe { FreeConsole() };
    }
}
