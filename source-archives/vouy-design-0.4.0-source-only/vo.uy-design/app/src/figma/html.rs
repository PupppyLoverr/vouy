//! The HTML on the clipboard, which gpui does not hand out. Each system is asked directly,
//! through libraries that the app is linked to anyway.

use vouy_design_core::figma::MAX_HTML_BYTES;

const MAX: usize = MAX_HTML_BYTES as usize;

#[cfg(test)]
thread_local! {
    pub static FAKE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// `None` when there is no HTML, when it is too large, or when the system does not give it.
#[cfg(test)]
pub fn read() -> Option<String> {
    FAKE.with(|f| f.borrow().clone())
}

#[cfg(not(test))]
pub fn read() -> Option<String> {
    system::read().and_then(|bytes| String::from_utf8(bytes).ok())
}

/// Wayland gives the clipboard only to the window that has the keyboard, and gpui keeps that to itself.
/// The bridge to X11 programs has a copy on some desktops.
pub fn may_be_hidden() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty())
}

#[cfg(target_os = "windows")]
#[cfg_attr(test, allow(dead_code))]
mod system {
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(window: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(memory: *mut c_void) -> *const c_void;
        fn GlobalUnlock(memory: *mut c_void) -> i32;
        fn GlobalSize(memory: *mut c_void) -> usize;
    }

    struct Closing;

    impl Drop for Closing {
        fn drop(&mut self) {
            // SAFETY: only made after the clipboard was opened on this thread.
            unsafe { CloseClipboard() };
        }
    }

    pub fn read() -> Option<Vec<u8>> {
        let name: Vec<u16> = "HTML Format\0".encode_utf16().collect();
        // SAFETY: the name ends in a zero. The memory belongs to the clipboard, is locked while it is
        // copied, has the size that the system reports, and is let go before the clipboard is closed.
        unsafe {
            let format = RegisterClipboardFormatW(name.as_ptr());
            if format == 0 || OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let _closing = Closing;
            let memory = GetClipboardData(format);
            if memory.is_null() {
                return None;
            }
            let at = GlobalLock(memory);
            if at.is_null() {
                return None;
            }
            let size = GlobalSize(memory);
            let mut bytes = if size <= super::MAX { std::slice::from_raw_parts(at.cast::<u8>(), size).to_vec() } else { Vec::new() };
            GlobalUnlock(memory);
            bytes.truncate(bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len()));
            Some(bytes).filter(|b| !b.is_empty())
        }
    }
}

#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(dead_code))]
mod system {
    use std::ffi::{CStr, c_char, c_void};

    type Id = *mut c_void;

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}

    struct Pool(*mut c_void);

    impl Drop for Pool {
        fn drop(&mut self) {
            // SAFETY: pushed on this thread by `read`, which makes only one.
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }

    // SAFETY for the three: the caller names a method with exactly these arguments and this result.
    // A message to nil gives nil or 0.
    unsafe fn get<T>(to: Id, name: &CStr) -> T {
        unsafe {
            let send: unsafe extern "C" fn(Id, *const c_void) -> T = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            send(to, sel_registerName(name.as_ptr()))
        }
    }

    unsafe fn with<A>(to: Id, name: &CStr, argument: A) -> Id {
        unsafe {
            let send: unsafe extern "C" fn(Id, *const c_void, A) -> Id = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            send(to, sel_registerName(name.as_ptr()), argument)
        }
    }

    pub fn read() -> Option<Vec<u8>> {
        // SAFETY: the methods are those of NSPasteboard, NSString and NSData, with their documented types.
        // What they return lives until the pool ends, and the bytes are copied before.
        unsafe {
            let _pool = Pool(objc_autoreleasePoolPush());
            let board: Id = get(objc_getClass(c"NSPasteboard".as_ptr()), c"generalPasteboard");
            let kind = with(objc_getClass(c"NSString".as_ptr()), c"stringWithUTF8String:", c"public.html".as_ptr());
            if board.is_null() || kind.is_null() {
                return None;
            }
            let data = with(board, c"dataForType:", kind);
            let size: usize = get(data, c"length");
            let at: *const u8 = get(data, c"bytes");
            if at.is_null() || size == 0 || size > super::MAX {
                return None;
            }
            Some(std::slice::from_raw_parts(at, size).to_vec())
        }
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::ffi::{c_char, c_int, c_void};
    use std::time::{Duration, Instant};

    /// For the program that owns the clipboard to begin its answer.
    const FIRST: Duration = Duration::from_millis(700);
    /// Between two parts of a large answer.
    const NEXT: Duration = Duration::from_millis(1500);
    /// For all parts together.
    const ALL: Duration = Duration::from_secs(15);
    /// In units of four bytes.
    const PART: u32 = 1 << 20;
    const INPUT_ONLY: u16 = 2;
    const EVENT_MASK: u32 = 1 << 11;
    const PROPERTY_CHANGE: u32 = 1 << 22;
    const PROPERTY_NOTIFY: u8 = 28;
    const SELECTION_NOTIFY: u8 = 31;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Cookie(u32);

    #[repr(C)]
    struct Screens {
        /// Begins with the id of the root window.
        data: *const u32,
        rem: c_int,
        index: c_int,
    }

    #[repr(C)]
    struct AtomReply {
        head: [u32; 2],
        atom: u32,
    }

    #[repr(C)]
    struct PropertyReply {
        response_type: u8,
        format: u8,
        sequence: u16,
        length: u32,
        kind: u32,
        bytes_after: u32,
        value_len: u32,
        pad: [u8; 12],
    }

    #[link(name = "xcb")]
    unsafe extern "C" {
        fn xcb_connect(display: *const c_char, screen: *mut c_int) -> *mut c_void;
        fn xcb_connection_has_error(c: *mut c_void) -> c_int;
        fn xcb_disconnect(c: *mut c_void);
        fn xcb_flush(c: *mut c_void) -> c_int;
        fn xcb_generate_id(c: *mut c_void) -> u32;
        fn xcb_get_setup(c: *mut c_void) -> *const c_void;
        fn xcb_setup_roots_iterator(setup: *const c_void) -> Screens;
        #[allow(clippy::too_many_arguments)]
        fn xcb_create_window(
            c: *mut c_void,
            depth: u8,
            id: u32,
            parent: u32,
            x: i16,
            y: i16,
            w: u16,
            h: u16,
            border: u16,
            class: u16,
            visual: u32,
            mask: u32,
            values: *const c_void,
        ) -> Cookie;
        fn xcb_intern_atom(c: *mut c_void, only_if_exists: u8, len: u16, name: *const c_char) -> Cookie;
        fn xcb_intern_atom_reply(c: *mut c_void, cookie: Cookie, error: *mut *mut c_void) -> *mut AtomReply;
        fn xcb_convert_selection(c: *mut c_void, window: u32, selection: u32, target: u32, property: u32, time: u32) -> Cookie;
        fn xcb_get_property(c: *mut c_void, delete: u8, window: u32, property: u32, kind: u32, offset: u32, length: u32) -> Cookie;
        fn xcb_get_property_reply(c: *mut c_void, cookie: Cookie, error: *mut *mut c_void) -> *mut PropertyReply;
        fn xcb_get_property_value(reply: *const PropertyReply) -> *const c_void;
        fn xcb_get_property_value_length(reply: *const PropertyReply) -> c_int;
        fn xcb_delete_property(c: *mut c_void, window: u32, property: u32) -> Cookie;
        fn xcb_poll_for_event(c: *mut c_void) -> *mut c_void;
    }
    unsafe extern "C" {
        fn free(memory: *mut c_void);
    }

    /// Memory that xcb gave away.
    struct Owned<T>(*mut T);

    impl<T> Drop for Owned<T> {
        fn drop(&mut self) {
            // SAFETY: xcb allocates replies, events and errors with malloc, and `free` takes null.
            unsafe { free(self.0.cast()) };
        }
    }

    impl<T> Owned<T> {
        fn get(&self) -> Option<&T> {
            // SAFETY: null, or a reply of at least the size of `T` that lives as long as `self`.
            unsafe { self.0.as_ref() }
        }
    }

    struct Connection {
        c: *mut c_void,
        window: u32,
    }

    impl Drop for Connection {
        fn drop(&mut self) {
            // SAFETY: made by `xcb_connect`, also when it failed, and used nowhere else.
            unsafe { xcb_disconnect(self.c) };
        }
    }

    impl Connection {
        fn open() -> Option<Self> {
            std::env::var_os("DISPLAY").filter(|d| !d.is_empty())?;
            // SAFETY: the pointers may be null, and the setup lives as long as the connection.
            unsafe {
                let mut own = Self { c: xcb_connect(std::ptr::null(), std::ptr::null_mut()), window: 0 };
                if xcb_connection_has_error(own.c) != 0 {
                    return None;
                }
                let screens = xcb_setup_roots_iterator(xcb_get_setup(own.c));
                if screens.rem < 1 || screens.data.is_null() {
                    return None;
                }
                own.window = xcb_generate_id(own.c);
                let values = [PROPERTY_CHANGE];
                xcb_create_window(own.c, 0, own.window, *screens.data, 0, 0, 1, 1, 0, INPUT_ONLY, 0, EVENT_MASK, values.as_ptr().cast());
                Some(own)
            }
        }

        fn atom(&self, name: &str) -> Option<u32> {
            // SAFETY: the name has the length that is given.
            let reply = unsafe {
                let cookie = xcb_intern_atom(self.c, 0, name.len() as u16, name.as_ptr().cast());
                Owned(xcb_intern_atom_reply(self.c, cookie, std::ptr::null_mut()))
            };
            reply.get().map(|r| r.atom).filter(|a| *a != 0)
        }

        /// The kind and bytes of a property, which is deleted. `None` when it is larger than `room`.
        fn take(&self, property: u32, room: usize) -> Option<(u32, Vec<u8>)> {
            let mut out = Vec::new();
            loop {
                // SAFETY: the value has the length that xcb reports and is copied while the reply lives.
                let (kind, more) = unsafe {
                    let cookie = xcb_get_property(self.c, 0, self.window, property, 0, (out.len() / 4) as u32, PART);
                    let reply = Owned(xcb_get_property_reply(self.c, cookie, std::ptr::null_mut()));
                    let head = reply.get()?;
                    let len = usize::try_from(xcb_get_property_value_length(reply.0)).ok()?;
                    if len > 0 {
                        out.extend_from_slice(std::slice::from_raw_parts(xcb_get_property_value(reply.0).cast::<u8>(), len));
                    }
                    (head.kind, head.bytes_after as usize)
                };
                if out.len().saturating_add(more) > room {
                    return None;
                }
                if more == 0 || !out.len().is_multiple_of(4) {
                    // SAFETY: a plain request.
                    unsafe { xcb_delete_property(self.c, self.window, property) };
                    return Some((kind, out));
                }
            }
        }

        /// The next event as its 32 bytes, until `end`.
        fn event(&self, end: Instant) -> Option<[u8; 32]> {
            loop {
                // SAFETY: an event has at least 32 bytes.
                let event = unsafe {
                    xcb_flush(self.c);
                    Owned(xcb_poll_for_event(self.c).cast::<[u8; 32]>())
                };
                if let Some(event) = event.get() {
                    return Some(*event);
                }
                // SAFETY: a plain question about the connection.
                if Instant::now() >= end || unsafe { xcb_connection_has_error(self.c) } != 0 {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn wait(&self, end: Instant, wanted: impl Fn(&[u8; 32]) -> bool) -> Option<[u8; 32]> {
            loop {
                let event = self.event(end)?;
                if wanted(&event) {
                    return Some(event);
                }
            }
        }
    }

    fn word(event: &[u8; 32], at: usize) -> u32 {
        u32::from_ne_bytes([event[at], event[at + 1], event[at + 2], event[at + 3]])
    }

    pub fn read() -> Option<Vec<u8>> {
        let x = Connection::open()?;
        let (clipboard, html, parts, property) = (x.atom("CLIPBOARD")?, x.atom("text/html")?, x.atom("INCR")?, x.atom("VOUY_DESIGN_HTML")?);
        // SAFETY: a plain request.
        unsafe { xcb_convert_selection(x.c, x.window, clipboard, html, property, 0) };
        let answer = x.wait(Instant::now() + FIRST, |e| e[0] & 0x7f == SELECTION_NOTIFY)?;
        if word(&answer, 20) != property {
            return None;
        }
        let is_part = |e: &[u8; 32]| e[0] & 0x7f == PROPERTY_NOTIFY && word(e, 8) == property && e[16] == 0;
        let (kind, first) = x.take(property, super::MAX)?;
        if kind != parts {
            return Some(first).filter(|b| !b.is_empty());
        }
        let (mut out, end) = (Vec::new(), Instant::now() + ALL);
        loop {
            x.wait(end.min(Instant::now() + NEXT), is_part)?;
            // The notice of the announcement itself may come late, when the property is gone already.
            let (kind, part) = x.take(property, super::MAX - out.len())?;
            match (kind, part.is_empty()) {
                (0, _) => continue,
                (_, true) => return Some(out).filter(|b| !b.is_empty()),
                _ => out.extend(part),
            }
        }
    }

    /// Needs an X server and a program that offers HTML: `VOUY_DESIGN_CLIP` is the length it has.
    #[cfg(test)]
    #[test]
    #[ignore = "reads the real clipboard"]
    fn html_of_another_program_arrives() {
        let wanted: usize = std::env::var("VOUY_DESIGN_CLIP").unwrap().parse().unwrap();
        let start = Instant::now();
        let got = read().map(|b| b.len()).unwrap_or_default();
        println!("{got} bytes in {:?}", start.elapsed());
        assert_eq!(got, wanted);
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
mod system {
    pub fn read() -> Option<Vec<u8>> {
        None
    }
}
