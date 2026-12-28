//! SHA-256, for names that must never belong to two different pictures. FIPS 180-4.

const K: [u32; 64] = {
    // The first 32 bits of the fractional parts of the cube roots of the first 64 primes.
    let mut k = [0u32; 64];
    let (mut n, mut found) = (2u64, 0);
    while found < 64 {
        let mut d = 2;
        let mut prime = true;
        while d * d <= n {
            if n % d == 0 {
                prime = false;
            }
            d += 1;
        }
        if prime {
            k[found] = root(n, 3);
            found += 1;
        }
        n += 1;
    }
    k
};

/// The first 32 bits after the point of a root of `n`, by halving in whole numbers.
const fn root(n: u64, power: u32) -> u32 {
    // The largest x with (x / 2^32)^power <= n.
    let (mut low, mut high) = (0u128, 1u128 << 40);
    while high - low > 1 {
        let mid = (low + high) / 2;
        // (mid^2 / 2^32) loses too much, so the comparison is made in two halves of 256 bits.
        if at_most(mid, power, n as u128) { low = mid } else { high = mid }
    }
    low as u32
}

/// x^power <= n * 2^(32 * power), exactly.
const fn at_most(x: u128, power: u32, n: u128) -> bool {
    let square = x * x;
    if power == 2 {
        return square <= n << 64;
    }
    // square * x against n * 2^96, in limbs of 64 bits.
    let (a1, a0) = (square >> 64, square & u64::MAX as u128);
    let low = a0 * x;
    let high = a1 * x + (low >> 64);
    let low = low & u64::MAX as u128;
    // The number is high * 2^64 + low.
    let want = n << 32;
    high < want || high == want && low == 0
}

const START: [u32; 8] = {
    let p = [2, 3, 5, 7, 11, 13, 17, 19];
    let mut h = [0; 8];
    let mut i = 0;
    while i < 8 {
        h[i] = root(p[i], 2);
        i += 1;
    }
    h
};

#[derive(Clone)]
pub struct Sha {
    state: [u32; 8],
    rest: Vec<u8>,
    length: u64,
}

impl Sha {
    pub fn new() -> Sha {
        Sha { state: START, rest: Vec::with_capacity(64), length: 0 }
    }

    pub fn update(&mut self, data: &[u8]) {
        self.length += data.len() as u64;
        self.rest.extend_from_slice(data);
        let whole = self.rest.len() / 64 * 64;
        for block in self.rest[..whole].as_chunks::<64>().0 {
            turn(&mut self.state, block);
        }
        self.rest.drain(..whole);
    }

    pub fn finish(mut self) -> [u8; 32] {
        let bits = self.length * 8;
        self.rest.push(0x80);
        while self.rest.len() % 64 != 56 {
            self.rest.push(0);
        }
        self.rest.extend_from_slice(&bits.to_be_bytes());
        for block in self.rest.as_chunks::<64>().0 {
            turn(&mut self.state, block);
        }
        let mut out = [0; 32];
        out.as_chunks_mut::<4>().0.iter_mut().zip(self.state).for_each(|(o, s)| *o = s.to_be_bytes());
        out
    }
}

fn turn(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    w.iter_mut().zip(block.as_chunks::<4>().0).for_each(|(w, b)| *w = u32::from_be_bytes(*b));
    for i in 16..64 {
        let a = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ w[i - 15] >> 3;
        let b = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ w[i - 2] >> 10;
        w[i] = w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(b);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let t1 = h.wrapping_add(s1).wrapping_add(e & f ^ !e & g).wrapping_add(K[i]).wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let t2 = s0.wrapping_add(a & b ^ a & c ^ b & c);
        (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
    }
    for (s, x) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *s = s.wrapping_add(x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sums() {
        let hex = |t: &[u8]| {
            let mut s = Sha::new();
            t.chunks(7).for_each(|c| s.update(c));
            s.finish().iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        assert_eq!((K[0], K[63], START[0], START[7]), (0x428a2f98, 0xc67178f2, 0x6a09e667, 0x5be0cd19));
        assert_eq!(hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    }
}
