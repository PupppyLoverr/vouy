//! Escape twice stops Glide, whatever window is in front. Only the person's own
//! keyboard counts: Glide presses Escape itself. The key still reaches the
//! window, and nothing listens while Glide rests.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::VK_ESCAPE,
        WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_QUIT,
        },
    },
};

const SOON: Duration = Duration::from_millis(600);

#[derive(Default)]
struct Twice {
    first: Option<Instant>,
    down: bool,
}

impl Twice {
    /// A key that stays down repeats, and that is still one press.
    fn key(&mut self, escape: bool, up: bool, now: Instant) -> bool {
        if !escape {
            if !up {
                self.first = None;
            }
            return false;
        }
        if up {
            self.down = false;
            return false;
        }
        if std::mem::replace(&mut self.down, true) {
            return false;
        }
        if self.first.take().is_some_and(|t| now.duration_since(t) < SOON) {
            return true;
        }
        self.first = Some(now);
        false
    }
}

struct Listening {
    twice: Twice,
    stop: Arc<AtomicBool>,
}

static ON: Mutex<Option<Listening>> = Mutex::new(None);
static ASKED: AtomicBool = AtomicBool::new(false);

/// Whether it was pressed since the last look.
pub fn asked() -> bool {
    ASKED.swap(false, Ordering::AcqRel)
}

/// Listens until it is dropped.
pub struct Escape(u32);

pub fn listen(stop: Arc<AtomicBool>) -> Option<Escape> {
    ASKED.store(false, Ordering::Release);
    *ON.lock().unwrap_or_else(|e| e.into_inner()) = Some(Listening { twice: Twice::default(), stop });
    let (tell, hear) = mpsc::channel();
    std::thread::Builder::new()
        .name("glide-escape".into())
        .spawn(move || unsafe {
            let mut msg = MSG::default();
            // Makes the queue that `drop` writes to.
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key), None, 0);
            let _ = tell.send(hook.is_ok().then(|| GetCurrentThreadId()));
            if let Ok(hook) = hook {
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(hook);
            }
        })
        .ok()?;
    hear.recv_timeout(Duration::from_secs(1)).ok().flatten().map(Escape)
}

impl Drop for Escape {
    fn drop(&mut self) {
        *ON.lock().unwrap_or_else(|e| e.into_inner()) = None;
        unsafe {
            let _ = PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn key(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: Windows gives this struct with every key.
        let k = unsafe { &*(about.0 as *const KBDLLHOOKSTRUCT) };
        if !k.flags.contains(LLKHF_INJECTED)
            && let Ok(mut on) = ON.try_lock()
            && let Some(l) = on.as_mut()
            && l.twice.key(k.vkCode == u32::from(VK_ESCAPE.0), k.flags.contains(LLKHF_UP), Instant::now())
        {
            l.stop.store(true, Ordering::Release);
            ASKED.store(true, Ordering::Release);
            // Windows drops a hook that takes long.
            std::thread::spawn(|| {
                crate::glide_hands::release_all();
                crate::view_glide::wake();
            });
        }
    }
    unsafe { CallNextHookEx(None, code, what, about) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_two_quick_presses_count() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut t = Twice::default();
        assert!(!t.key(true, false, at(0)));
        // Held down it repeats.
        assert!(!t.key(true, false, at(40)));
        assert!(!t.key(true, true, at(60)));
        assert!(t.key(true, false, at(300)));
        t.key(true, true, at(320));
        assert!(!t.key(true, false, at(400)));
        t.key(true, true, at(420));
        assert!(!t.key(true, false, at(1400)), "too late");
        t.key(true, true, at(1420));
        t.key(false, false, at(1440));
        assert!(!t.key(true, false, at(1500)), "another key came in between");
    }

    #[test]
    fn it_starts_and_ends() {
        for _ in 0..20 {
            let stop = Arc::new(AtomicBool::new(false));
            let e = listen(stop.clone());
            assert!(e.is_some());
            drop(e);
            assert!(!stop.load(Ordering::Acquire) && !asked());
        }
    }
}
