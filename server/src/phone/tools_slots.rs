use std::collections::HashMap;
use std::sync::Mutex;

use tokio::sync::Notify;
use tokio::time::{Duration, timeout};

use super::super::Place;
use crate::Server;

static TAKEN: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);
static FREED: Notify = Notify::const_new();

fn taken<T>(f: impl FnOnce(&mut HashMap<String, usize>) -> T) -> T {
    let mut g = TAKEN.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub fn most(at: &Place) -> usize {
    let file = super::super::knows::vouy(at).join("vouy.db");
    let set = file.exists().then(|| super::super::knows::memory::db(at).ok()).flatten().and_then(|c| super::super::knows::memory::pref(&c, "max_concurrent_agents")).and_then(|v| v.as_u64());
    set.unwrap_or(8).clamp(1, 50) as usize
}

pub struct Slot {
    owner: String,
}

impl Drop for Slot {
    fn drop(&mut self) {
        taken(|t| {
            if let Some(n) = t.get_mut(&self.owner) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    t.remove(&self.owner);
                }
            }
        });
        FREED.notify_waiters();
    }
}

fn try_take(owner: &str, most: usize) -> Option<Slot> {
    taken(|t| {
        let n = t.entry(owner.to_string()).or_default();
        (*n < most).then(|| {
            *n += 1;
            Slot { owner: owner.to_string() }
        })
    })
}

pub async fn take(server: &Server, owner: &str) -> Slot {
    let at = Place { home: server.config.home(), work: server.config.work.clone() };
    loop {
        let wake = FREED.notified();
        if let Some(s) = try_take(owner, most(&at)) {
            return s;
        }
        let _ = timeout(Duration::from_secs(2), wake).await;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp;
    use super::*;

    #[test]
    fn helpers_at_once_limits_and_frees() {
        let a = try_take("t-limit", 2).unwrap();
        let b = try_take("t-limit", 2).unwrap();
        assert!(try_take("t-limit", 2).is_none());
        assert!(try_take("t-other", 2).is_some());
        drop(a);
        let c = try_take("t-limit", 2);
        assert!(c.is_some());
        drop((b, c));
        assert!(taken(|t| !t.contains_key("t-limit")));
    }

    #[test]
    fn the_limit_is_read_from_the_setting_each_time() {
        let (at, _) = temp("slots");
        assert_eq!(most(&at), 8);
        let conn = super::super::super::knows::memory::db(&at).unwrap();
        super::super::super::knows::memory::set_pref(&conn, "max_concurrent_agents", &serde_json::json!(4)).unwrap();
        assert_eq!(most(&at), 4);
        super::super::super::knows::memory::set_pref(&conn, "max_concurrent_agents", &serde_json::json!(500)).unwrap();
        assert_eq!(most(&at), 50);
    }

    #[tokio::test]
    async fn a_waiting_helper_starts_when_one_ends() {
        let first = try_take("t-wait", 1).unwrap();
        let waiter = tokio::spawn(async {
            loop {
                let wake = FREED.notified();
                if let Some(s) = try_take("t-wait", 1) {
                    return s;
                }
                wake.await;
            }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiter.is_finished());
        drop(first);
        let got = timeout(Duration::from_secs(2), waiter).await;
        assert!(got.is_ok());
    }
}
