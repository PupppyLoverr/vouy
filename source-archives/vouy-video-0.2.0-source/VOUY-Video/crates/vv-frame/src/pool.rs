use crate::Px;
use parking_lot::Mutex;

const LIMIT: usize = 384 << 20;

static POOL: Mutex<(Vec<Vec<Px>>, usize)> = Mutex::new((Vec::new(), 0));

pub fn take(len: usize) -> Vec<Px> {
    if len >= 4096 {
        let mut p = POOL.lock();
        if let Some(i) = p.0.iter().position(|v| v.capacity() >= len && v.capacity() <= len * 2) {
            let mut v = p.0.swap_remove(i);
            p.1 -= v.capacity() * 16;
            drop(p);
            v.resize(len, [0.0; 4]);
            return v;
        }
    }
    vec![[0.0; 4]; len]
}

pub fn give(v: Vec<Px>) {
    let bytes = v.capacity() * 16;
    if v.capacity() < 4096 || bytes > LIMIT {
        return;
    }
    let mut dropped = vec![];
    let mut p = POOL.lock();
    while p.1 + bytes > LIMIT && !p.0.is_empty() {
        let old = p.0.remove(0);
        p.1 -= old.capacity() * 16;
        dropped.push(old);
    }
    p.1 += bytes;
    p.0.push(v);
}

/// Gives the buffers that nobody uses back to the system.
pub fn free_buffers() {
    let old = std::mem::take(&mut *POOL.lock());
    drop(old);
}
