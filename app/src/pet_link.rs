use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use tokio::sync::mpsc::UnboundedSender as Teller;

const LOOK: Duration = Duration::from_secs(30);
const SOON: Duration = Duration::from_secs(2);
const LONGEST: Duration = Duration::from_secs(300);
const STEADY: Duration = Duration::from_secs(60);

static START: Once = Once::new();
static LINKS: OnceLock<Mutex<HashMap<String, Teller<bool>>>> = OnceLock::new();
static HEARD: OnceLock<Mutex<Option<UnboundedSender<bool>>>> = OnceLock::new();

fn lock<T>(m: &'static OnceLock<Mutex<T>>) -> MutexGuard<'static, T>
where
    T: Default,
{
    m.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

pub fn follow() -> UnboundedReceiver<bool> {
    let (tx, rx) = unbounded();
    *lock(&HEARD) = Some(tx);
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("vouy-pet-look".into()).spawn(|| loop {
            for s in crate::remote_engine::servers() {
                if !lock(&LINKS).contains_key(&s.id) {
                    start(s.id);
                }
            }
            std::thread::sleep(LOOK);
        });
    });
    rx
}

pub fn tell(on: bool) {
    for t in lock(&LINKS).values() {
        let _ = t.send(on);
    }
}

fn heard(on: bool) {
    if let Some(tx) = lock(&HEARD).as_ref() {
        let _ = tx.unbounded_send(on);
    }
}

fn start(id: String) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    lock(&LINKS).insert(id.clone(), tx);
    let gone = id.clone();
    let made = std::thread::Builder::new().name("vouy-pet-line".into()).spawn(move || {
        let mut wait = SOON;
        while crate::remote_engine::server(&id).is_some() {
            let began = Instant::now();
            let _ = crate::remote_engine::pet_line(&id, || crate::pet::Den::load().on, heard, &mut rx);
            wait = next_wait(wait, began.elapsed());
            std::thread::sleep(wait);
        }
        lock(&LINKS).remove(&id);
    });
    if made.is_err() {
        lock(&LINKS).remove(&gone);
    }
}

fn next_wait(was: Duration, lasted: Duration) -> Duration {
    if lasted >= STEADY { SOON } else { (was * 2).min(LONGEST) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_server_is_tried_again_less_and_less() {
        let mut w = SOON;
        for want in [4, 8, 16, 32, 64, 128, 256, 300, 300] {
            w = next_wait(w, Duration::from_secs(1));
            assert_eq!(w, Duration::from_secs(want));
        }
        assert_eq!(next_wait(w, Duration::from_secs(600)), SOON);
    }

    #[test]
    fn what_the_desktop_turns_reaches_every_server() {
        let (a, mut ra) = tokio::sync::mpsc::unbounded_channel();
        let (b, mut rb) = tokio::sync::mpsc::unbounded_channel();
        lock(&LINKS).insert("test-a".into(), a);
        lock(&LINKS).insert("test-b".into(), b);
        tell(true);
        assert_eq!((ra.try_recv().ok(), rb.try_recv().ok()), (Some(true), Some(true)));
        lock(&LINKS).retain(|k, _| !k.starts_with("test-"));
        let (tx, mut rx) = unbounded();
        *lock(&HEARD) = Some(tx);
        heard(false);
        assert_eq!(rx.try_recv().ok(), Some(false));
    }
}
