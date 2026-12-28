//! Packs a network of small whole weights tighter than bzip2: every byte is guessed from the size of the ones beside it and above it.

/// Weights that stand above each other are this far apart, or a part of it.
const ROW: usize = 1536;
const NEAR: usize = 12;
const ABOVE: usize = 12;

/// How likely each bit of a byte is, for every size of the neighbours.
struct Guess {
    odds: Vec<[u16; 256]>,
    near: u32,
    above: Vec<u16>,
}

impl Guess {
    fn new() -> Self {
        Guess { odds: vec![[1 << 15; 256]; NEAR * ABOVE], near: 0, above: vec![0; ROW] }
    }

    fn place(size: u32, of: usize) -> usize {
        // Half steps of powers of two, from sizes in 64ths.
        let v = size + 32;
        let top = 31 - v.leading_zeros();
        ((top - 5) as usize * 2 + (v >> (top - 1) & 1) as usize).min(of - 1)
    }

    fn row(&mut self, at: usize) -> &mut [u16; 256] {
        &mut self.odds[Self::place(self.near >> 2, NEAR) * ABOVE + Self::place(self.above[at % ROW] as u32, ABOVE)]
    }

    fn learn(&mut self, at: usize, byte: u8) {
        let size = (byte as i8).unsigned_abs() as i32;
        self.near = (self.near as i32 + (size * 256 - self.near as i32) / 16) as u32;
        let a = &mut self.above[at % ROW];
        *a = (*a as i32 + (size * 64 - *a as i32) / 8) as u16;
    }
}

fn nudge(p: &mut u16, one: bool) {
    if one { *p += (65535 - *p) >> 7 } else { *p -= *p >> 7 }
}

pub(super) fn unpack(packed: &[u8]) -> Vec<u8> {
    let size = u32::from_le_bytes(packed[..4].try_into().unwrap()) as usize;
    let mut rest = packed[4..].iter().copied().chain(std::iter::repeat(0));
    let (mut low, mut high) = (0u32, u32::MAX);
    let mut x = (0..4).fold(0u32, |x, _| x << 8 | rest.next().unwrap_or(0) as u32);
    let mut out = Vec::with_capacity(size);
    let mut g = Guess::new();
    for at in 0..size {
        let odds = g.row(at);
        let mut node = 1usize;
        while node < 256 {
            let mid = low + ((high - low) as u64 * odds[node] as u64 >> 16) as u32;
            let one = x <= mid;
            if one { high = mid } else { low = mid + 1 }
            nudge(&mut odds[node], one);
            node = node << 1 | one as usize;
            while (low ^ high) >> 24 == 0 {
                low <<= 8;
                high = high << 8 | 255;
                x = x << 8 | rest.next().unwrap_or(0) as u32;
            }
        }
        g.learn(at, node as u8);
        out.push(node as u8);
    }
    out
}

#[cfg(test)]
fn pack(data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_le_bytes().to_vec();
    let (mut low, mut high) = (0u32, u32::MAX);
    let mut g = Guess::new();
    for (at, byte) in data.iter().enumerate() {
        let odds = g.row(at);
        let mut node = 1usize;
        for k in (0..8).rev() {
            let one = byte >> k & 1 == 1;
            let mid = low + ((high - low) as u64 * odds[node] as u64 >> 16) as u32;
            if one { high = mid } else { low = mid + 1 }
            nudge(&mut odds[node], one);
            node = node << 1 | one as usize;
            while (low ^ high) >> 24 == 0 {
                out.push((high >> 24) as u8);
                low <<= 8;
                high = high << 8 | 255;
            }
        }
        g.learn(at, *byte);
    }
    out.extend(low.wrapping_add(1).max(low).to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_packed_comes_back() {
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 24
        };
        let small: Vec<u8> = (0..40_000).map(|_| ((next() % 9) as i8 - 4) as u8).collect();
        let any: Vec<u8> = (0..5_000).map(|_| next() as u8).collect();
        for data in [vec![], vec![0; 100_000], vec![255; 3_000], any, small.clone()] {
            assert!(unpack(&pack(&data)) == data, "{} bytes", data.len());
        }
        assert!(pack(&small).len() < small.len() / 2);
    }

    /// Packs a file for `assets`: VOUY_PACK=<file>,<packed file> cargo test -p vv-ai --lib packs_a_file -- --ignored
    #[test]
    #[ignore]
    fn packs_a_file() {
        let ask = std::env::var("VOUY_PACK").expect("VOUY_PACK=<file>,<packed file>");
        let (from, to) = ask.split_once(',').expect("two names");
        std::fs::write(to, pack(&std::fs::read(from).unwrap())).unwrap();
    }
}
