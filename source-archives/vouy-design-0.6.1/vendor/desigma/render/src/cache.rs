//! Decoded pictures, shared by all threads. What was not used for the longest time goes first.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia as sk;

/// Decoded pictures are kept until they take this many bytes together.
pub(crate) const KEEP: usize = 128 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    /// Names the encoded picture.
    pub id: u64,
    /// The size it was reduced to, or zeros for the size it has.
    size: (u32, u32),
    /// Colour changes.
    adjust: [u32; 7],
}

impl Key {
    pub fn plain(id: u64, size: Option<(u32, u32)>) -> Self {
        Self { id, size: size.unwrap_or_default(), adjust: [0; 7] }
    }

    pub fn adjusted(id: u64, size: (u32, u32), adjust: [u32; 7]) -> Self {
        Self { id, size, adjust }
    }
}

type Picture = Option<Arc<sk::Pixmap>>;

#[derive(Default)]
struct Pictures {
    items: HashMap<Key, (u64, Picture)>,
    dims: HashMap<u64, Option<(u32, u32)>>,
    bytes: usize,
    clock: u64,
}

fn size_of(p: &Picture) -> usize {
    p.as_ref().map_or(64, |p| p.data().len())
}

impl Pictures {
    fn get(&mut self, key: &Key) -> Option<Picture> {
        self.clock += 1;
        let (used, picture) = self.items.get_mut(key)?;
        *used = self.clock;
        Some(picture.clone())
    }

    fn insert(&mut self, key: Key, picture: Picture) {
        self.clock += 1;
        self.bytes += size_of(&picture);
        if let Some((_, old)) = self.items.insert(key, (self.clock, picture)) {
            self.bytes -= size_of(&old);
        }
        self.shrink(KEEP, 1);
    }

    /// Drops the oldest until `keep` bytes are left, but never the last `least`.
    fn shrink(&mut self, keep: usize, least: usize) {
        if self.bytes <= keep {
            return;
        }
        let mut order: Vec<(u64, Key)> = self.items.iter().map(|(k, (used, _))| (*used, *k)).collect();
        order.sort_unstable_by_key(|(used, _)| *used);
        let most = order.len().saturating_sub(least);
        for (_, key) in order.into_iter().take(most) {
            if self.bytes <= keep {
                break;
            }
            if let Some((_, old)) = self.items.remove(&key) {
                self.bytes -= size_of(&old);
            }
        }
    }
}

fn pictures() -> std::sync::MutexGuard<'static, Pictures> {
    static ALL: OnceLock<Mutex<Pictures>> = OnceLock::new();
    ALL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The kept picture for `key`, or the one that `make` gives. `make` runs without the lock, so two
/// threads may both make a picture, and one is kept.
pub(crate) fn picture(key: Key, make: impl FnOnce() -> Picture) -> Picture {
    if let Some(hit) = pictures().get(&key) {
        return hit;
    }
    let made = make();
    let mut all = pictures();
    if let Some(hit) = all.get(&key) {
        return hit;
    }
    all.insert(key, made.clone());
    made
}

pub(crate) fn dims(id: u64, read: impl FnOnce() -> Option<(u32, u32)>) -> Option<(u32, u32)> {
    if let Some(hit) = pictures().dims.get(&id) {
        return *hit;
    }
    let found = read();
    let mut all = pictures();
    if all.dims.len() > 4096 {
        all.dims.clear();
    }
    all.dims.insert(id, found);
    found
}

/// Frees decoded pictures until they take at most `keep` bytes. They are decoded again when needed.
pub fn trim_pictures(keep: usize) {
    pictures().shrink(keep, 0);
}

/// Bytes of the decoded pictures that are kept now.
pub fn picture_bytes() -> usize {
    pictures().bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(edge: u32) -> Picture {
        sk::Pixmap::new(edge, edge).map(Arc::new)
    }

    #[test]
    fn the_oldest_pictures_go_first() {
        let mut all = Pictures::default();
        for i in 0..5 {
            all.insert(Key::plain(i, None), pixels(10));
        }
        assert_eq!(all.bytes, 2000);
        assert!(all.get(&Key::plain(0, None)).is_some());
        all.shrink(800, 0);
        let mut left: Vec<u64> = all.items.keys().map(|k| k.id).collect();
        left.sort();
        assert_eq!((left, all.bytes), (vec![0, 4], 800));
        all.insert(Key::plain(4, None), pixels(20));
        assert_eq!(all.bytes, 2000);
        all.shrink(0, 1);
        assert_eq!((all.items.len(), all.bytes), (1, 1600));
        all.shrink(0, 0);
        assert_eq!((all.items.len(), all.bytes), (0, 0));
    }

    #[test]
    fn a_large_picture_is_kept_until_the_next() {
        let mut all = Pictures::default();
        all.insert(Key::plain(1, None), pixels(6000));
        assert_eq!(all.items.len(), 1);
        all.insert(Key::plain(2, None), pixels(10));
        assert_eq!(all.items.len(), 1);
        assert!(all.get(&Key::plain(2, None)).is_some());
    }
}
