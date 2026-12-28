//! Fonts, text layout and vector drawing.

pub(crate) mod anim;
mod color;
pub(crate) mod draw;
mod fonts;
pub(crate) mod layout;
pub(crate) mod raster;

use parking_lot::Mutex;
use std::collections::HashMap;
use std::hash::Hash;

/// Every font family the app can use: the built-in ones first, then the system's.
pub fn families() -> Vec<String> {
    fonts::families()
}

/// Loads a font file so it can be used by family name. Returns the family.
pub fn add_font(data: Vec<u8>) -> Option<String> {
    fonts::add(data)
}

/// Finds the system fonts ahead of time, so the first title and the font list open without a wait. Call it on a background thread.
pub fn warm() {
    fonts::warm();
}

/// How wide one line of the built-in font is, in pixels. Digits all have the same width.
pub fn line_width(text: &str, size: f32, weight: f32) -> f32 {
    layout::label(text, size, weight, layout::Align::Left).lines.first().map_or(0.0, |l| l.x1 - l.x0)
}

/// Writes one line on a picture in the built-in font, and in a font of the system for letters it does not have.
/// `at` is the left end, at half the height of the capitals.
pub fn write_line(f: &mut vv_frame::Frame, text: &str, at: [f32; 2], size: f32, weight: f32, color: [f32; 4]) {
    let l = layout::label(text, size, weight, layout::Align::Left);
    if let Some(line) = l.lines.first() {
        draw::stamp(f, &l, &draw::Style::plain(color), [at[0] - line.x0, at[1]], 1.0);
    }
}

/// Remembers results and drops the ones that were not used for longest.
pub(crate) struct Cache<K, V> {
    max: usize,
    /// Bytes that all results may take.
    room: usize,
    cost: fn(&V) -> usize,
    items: Mutex<(u64, HashMap<K, (u64, V)>)>,
}

impl<K: Hash + Eq + Clone, V: Clone> Cache<K, V> {
    pub fn new(max: usize) -> Self {
        Self::within(max, usize::MAX, |_| 0)
    }

    pub fn within(max: usize, room: usize, cost: fn(&V) -> usize) -> Self {
        Cache { max, room, cost, items: Mutex::new((0, HashMap::new())) }
    }

    pub fn get(&self, key: K, make: impl FnOnce() -> V) -> V {
        {
            let mut g = self.items.lock();
            g.0 += 1;
            let now = g.0;
            if let Some(v) = g.1.get_mut(&key) {
                v.0 = now;
                return v.1.clone();
            }
        }
        let v = make();
        let new = (self.cost)(&v);
        if new > self.room {
            return v;
        }
        let mut g = self.items.lock();
        let now = g.0;
        let used: usize = g.1.values().map(|v| (self.cost)(&v.1)).sum();
        if g.1.len() >= self.max || used > self.room - new {
            // A quarter goes at once, so a full store does not sort every time.
            let mut ages: Vec<(u64, usize)> = g.1.values().map(|v| (v.0, (self.cost)(&v.1))).collect();
            ages.sort_unstable();
            let (mut left, mut cut) = (used, 0);
            for (i, (age, cost)) in ages.iter().enumerate() {
                if i > ages.len() / 4 && left <= self.room - new {
                    break;
                }
                left -= cost;
                cut = *age;
            }
            g.1.retain(|_, v| v.0 > cut);
        }
        g.1.insert(key, (now, v.clone()));
        v
    }
}

/// Compiles a function twice, for any processor and for AVX2, and picks one when it runs.
macro_rules! fast {
    ($(#[$m:meta])* $v:vis fn $name:ident($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $body:block) => {
        $(#[$m])* $v fn $name($($a: $t),*) $(-> $r)? {
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2")]
                fn fast($($a: $t),*) $(-> $r)? $body
                if std::arch::is_x86_feature_detected!("avx2") {
                    // SAFETY: the processor was just asked whether it has AVX2.
                    return unsafe { fast($($a),*) };
                }
            }
            $body
        }
    };
}
pub(crate) use fast;

/// Rounds down without a library call. For values that fit an i32.
#[inline(always)]
pub(crate) fn low(x: f32) -> i32 {
    // SAFETY: callers pass values far inside the range of an i32. The clamp also turns NaN into a number.
    let i = unsafe { x.clamp(-2e9, 2e9).max(-2e9).to_int_unchecked::<i32>() };
    // Checks for overflow would stop loops from being made wide.
    i.wrapping_sub((x < i as f32) as i32)
}

/// A repeatable random number from 0 to 1.
#[inline]
pub(crate) fn rnd(a: u32, b: u32, c: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77).rotate_left(13) ^ c.wrapping_mul(0xC2B2_AE3D).rotate_left(21);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

#[inline]
pub(crate) fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_keep_what_was_used_last() {
        let c: Cache<u32, u32> = Cache::within(8, 100, |v| *v as usize);
        for i in 0..8 {
            assert_eq!(c.get(i, || 10), 10);
        }
        c.get(0, || panic!("dropped too early"));
        c.get(8, || 60);
        let kept: usize = c.items.lock().1.values().map(|v| v.1 as usize).sum();
        assert!(kept <= 100, "{kept}");
        c.get(0, || panic!("dropped although it was just used"));
        // Too big to keep.
        c.get(9, || 101);
        assert_eq!(c.get(9, || 5), 5);
    }
}
