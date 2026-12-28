//! Which files of the film are missing. The disk is asked in the background, because a drive that sleeps or a share that is
//! gone answers late.

use crate::session::{Event, Session};
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use vv_core::{Id, MediaItem};

/// How often the film is looked at, and how often the disk is asked when the film has the same files as before.
const LOOK: Duration = Duration::from_millis(250);
const ASK: Duration = Duration::from_secs(5);

impl Session {
    /// The media items whose file was not there when the disk was asked last, which is every few seconds. It never waits
    /// for the disk. `Event::Missing` tells when it changes. Empty in the first moment after a film was opened.
    pub fn missing(&self) -> Vec<Id> {
        let m = self.core().missing.lock();
        if m.0 == self.project_id() { m.1.clone() } else { vec![] }
    }
}

pub(crate) fn watch(session: Weak<Session>) {
    let mut last: Option<(u64, Vec<Arc<MediaItem>>, Instant)> = None;
    loop {
        std::thread::sleep(LOOK);
        let Some(s) = session.upgrade() else { return };
        let (film, media) = (s.project_id(), s.project().media.clone());
        let same = |x: &(u64, Vec<Arc<MediaItem>>, Instant)| x.0 == film && x.1.len() == media.len() && x.1.iter().zip(&media).all(|(a, b)| Arc::ptr_eq(a, b));
        if last.as_ref().is_some_and(|x| same(x) && x.2.elapsed() < ASK) {
            continue;
        }
        drop(s);
        let gone: Vec<Id> = media.iter().filter(|m| !Path::new(&m.path).exists()).map(|m| m.id).collect();
        let Some(s) = session.upgrade() else { return };
        last = Some((film, media, Instant::now()));
        let mut known = s.core().missing.lock();
        let first = known.0 != film;
        if s.project_id() != film || !first && known.1 == gone {
            continue;
        }
        let news = !first || !gone.is_empty();
        *known = (film, gone.clone());
        drop(known);
        if !first {
            s.player().refresh();
        }
        if news {
            s.send(Event::Missing { media: gone });
        }
    }
}
