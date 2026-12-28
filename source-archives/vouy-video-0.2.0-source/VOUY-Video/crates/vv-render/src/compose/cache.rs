//! Finished layers that do not change from frame to frame.

use parking_lot::Mutex;
use std::any::Any;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use vv_core::Value;

/// Memory for finished layers when nobody sets another amount.
pub const LIMIT: usize = 256 << 20;

/// 128 bits, so two different layers never share a key in practice.
#[derive(Clone)]
pub struct Key(DefaultHasher, DefaultHasher);

impl Key {
    pub fn new(kind: &str) -> Key {
        let mut k = Key(DefaultHasher::new(), DefaultHasher::new());
        1u8.hash(&mut k.1);
        k.add(kind);
        k
    }

    pub fn add(&mut self, v: impl Hash) -> &mut Key {
        v.hash(&mut self.0);
        v.hash(&mut self.1);
        self
    }

    pub fn num(&mut self, v: f64) -> &mut Key {
        self.add(v.to_bits())
    }

    pub fn nums(&mut self, v: &[f64]) -> &mut Key {
        self.add(v.len());
        v.iter().for_each(|v| _ = self.num(*v));
        self
    }

    pub fn value(&mut self, v: &Value) -> &mut Key {
        match v {
            Value::Bool(b) => self.add((0u8, *b)),
            Value::Num(n) => self.add(1u8).num(*n),
            Value::Vec(l) => self.add(2u8).nums(l),
            Value::Text(t) => self.add((3u8, t.as_str())),
        }
    }

    pub fn done(&self) -> (u64, u64) {
        (self.0.finish(), self.1.finish())
    }
}

struct Entry {
    item: Arc<dyn Any + Send + Sync>,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
struct Store {
    map: HashMap<(u64, u64), Entry>,
    bytes: usize,
    clock: u64,
}

/// Keeps the layers used most recently, up to a fixed amount of memory.
pub struct Cache(Mutex<Store>, usize);

impl Cache {
    pub fn new(limit: usize) -> Cache {
        Cache(Mutex::default(), limit)
    }

    pub fn get<T: Any + Send + Sync>(&self, key: (u64, u64)) -> Option<Arc<T>> {
        let mut s = self.0.lock();
        s.clock += 1;
        let now = s.clock;
        let e = s.map.get_mut(&key)?;
        e.used = now;
        e.item.clone().downcast().ok()
    }

    pub fn put<T: Any + Send + Sync>(&self, key: (u64, u64), item: Arc<T>, bytes: usize) {
        if bytes > self.1 {
            return;
        }
        let mut dropped = vec![];
        let mut s = self.0.lock();
        while s.bytes + bytes > self.1 {
            let Some(old) = s.map.iter().min_by_key(|(_, e)| e.used).map(|(k, _)| *k) else { break };
            let e = s.map.remove(&old).unwrap();
            s.bytes -= e.bytes;
            dropped.push(e);
        }
        s.clock += 1;
        let used = s.clock;
        s.bytes += bytes;
        if let Some(e) = s.map.insert(key, Entry { item, bytes, used }) {
            s.bytes -= e.bytes;
            dropped.push(e);
        }
        drop(s);
    }

    pub fn clear(&self) {
        let old = std::mem::take(&mut *self.0.lock());
        drop(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_inside_its_limit() {
        let c = Cache::new(LIMIT);
        for i in 0..20u64 {
            c.put((i, 0), Arc::new(i), LIMIT / 8);
            c.get::<u64>((0, 0));
        }
        assert_eq!(c.get::<u64>((0, 0)).as_deref(), Some(&0), "a layer in use stays");
        assert!(c.get::<u64>((3, 0)).is_none());
        assert_eq!(c.get::<u64>((19, 0)).as_deref(), Some(&19));
        assert!(c.0.lock().bytes <= LIMIT);
        c.clear();
        assert!(c.get::<u64>((19, 0)).is_none());
    }
}
