type Fe = [u64; 5];

const MASK: u64 = (1 << 51) - 1;

fn le64(b: &[u8]) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[..8]);
    u64::from_le_bytes(a)
}

fn load(b: &[u8; 32]) -> Fe {
    [
        le64(&b[0..]) & MASK,
        (le64(&b[6..]) >> 3) & MASK,
        (le64(&b[12..]) >> 6) & MASK,
        (le64(&b[19..]) >> 1) & MASK,
        (le64(&b[24..]) >> 12) & MASK,
    ]
}

fn carry(mut h: [u128; 5]) -> Fe {
    for i in 0..4 {
        h[i + 1] += h[i] >> 51;
        h[i] &= u128::from(MASK);
    }
    h[0] += (h[4] >> 51) * 19;
    h[4] &= u128::from(MASK);
    h[1] += h[0] >> 51;
    h[0] &= u128::from(MASK);
    h.map(|v| v as u64)
}

fn add(a: Fe, b: Fe) -> Fe {
    carry(std::array::from_fn(|i| u128::from(a[i] + b[i])))
}

fn sub(a: Fe, b: Fe) -> Fe {
    let two_p = [0xF_FFFF_FFFF_FFDA, 0xF_FFFF_FFFF_FFFE, 0xF_FFFF_FFFF_FFFE, 0xF_FFFF_FFFF_FFFE, 0xF_FFFF_FFFF_FFFE];
    carry(std::array::from_fn(|i| u128::from(a[i] + two_p[i] - b[i])))
}

fn mul(a: Fe, b: Fe) -> Fe {
    let m = |x: u64, y: u64| u128::from(x) * u128::from(y);
    let b19: [u64; 5] = std::array::from_fn(|i| b[i] * 19);
    carry([
        m(a[0], b[0]) + m(a[1], b19[4]) + m(a[2], b19[3]) + m(a[3], b19[2]) + m(a[4], b19[1]),
        m(a[0], b[1]) + m(a[1], b[0]) + m(a[2], b19[4]) + m(a[3], b19[3]) + m(a[4], b19[2]),
        m(a[0], b[2]) + m(a[1], b[1]) + m(a[2], b[0]) + m(a[3], b19[4]) + m(a[4], b19[3]),
        m(a[0], b[3]) + m(a[1], b[2]) + m(a[2], b[1]) + m(a[3], b[0]) + m(a[4], b19[4]),
        m(a[0], b[4]) + m(a[1], b[3]) + m(a[2], b[2]) + m(a[3], b[1]) + m(a[4], b[0]),
    ])
}

fn invert(z: Fe) -> Fe {
    let mut out = [1, 0, 0, 0, 0];
    for bit in (0..255).rev() {
        out = mul(out, out);
        let set = bit != 2 && bit != 4;
        if set {
            out = mul(out, z);
        }
    }
    out
}

fn store(h: Fe) -> [u8; 32] {
    let mut h = carry(h.map(u128::from));
    h = carry(h.map(u128::from));
    let mut q = (h[0] + 19) >> 51;
    for v in &h[1..] {
        q = (v + q) >> 51;
    }
    h[0] += 19 * q;
    for i in 0..4 {
        h[i + 1] += h[i] >> 51;
        h[i] &= MASK;
    }
    h[4] &= MASK;
    let mut out = [0u8; 32];
    let (mut acc, mut bits, mut at) = (0u128, 0, 0);
    for v in h {
        acc |= u128::from(v) << bits;
        bits += 51;
        while bits >= 8 && at < 32 {
            out[at] = acc as u8;
            acc >>= 8;
            bits -= 8;
            at += 1;
        }
    }
    if at < 32 {
        out[at] = acc as u8;
    }
    out
}

fn swap(on: u64, a: &mut Fe, b: &mut Fe) {
    let mask = 0u64.wrapping_sub(on);
    for i in 0..5 {
        let x = mask & (a[i] ^ b[i]);
        a[i] ^= x;
        b[i] ^= x;
    }
}

pub fn x25519(scalar: &[u8; 32], point: &[u8; 32]) -> [u8; 32] {
    let mut k = *scalar;
    k[0] &= 248;
    k[31] &= 127;
    k[31] |= 64;
    let x1 = load(point);
    let (mut x2, mut z2, mut x3, mut z3) = ([1, 0, 0, 0, 0], [0; 5], x1, [1, 0, 0, 0, 0]);
    let mut swapped = 0;
    for t in (0..255).rev() {
        let bit = u64::from((k[t / 8] >> (t % 8)) & 1);
        swapped ^= bit;
        swap(swapped, &mut x2, &mut x3);
        swap(swapped, &mut z2, &mut z3);
        swapped = bit;
        let a = add(x2, z2);
        let aa = mul(a, a);
        let b = sub(x2, z2);
        let bb = mul(b, b);
        let e = sub(aa, bb);
        let c = add(x3, z3);
        let d = sub(x3, z3);
        let da = mul(d, a);
        let cb = mul(c, b);
        let s = add(da, cb);
        x3 = mul(s, s);
        let dif = sub(da, cb);
        z3 = mul(x1, mul(dif, dif));
        x2 = mul(aa, bb);
        z2 = mul(e, add(aa, mul([121_665, 0, 0, 0, 0], e)));
    }
    swap(swapped, &mut x2, &mut x3);
    swap(swapped, &mut z2, &mut z3);
    store(mul(x2, invert(z2)))
}

pub fn public(secret: &[u8; 32]) -> [u8; 32] {
    let mut nine = [0u8; 32];
    nine[0] = 9;
    x25519(secret, &nine)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(s: &str) -> [u8; 32] {
        let mut out = [0u8; 32];
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap_or(0);
        }
        out
    }

    #[test]
    fn rfc_7748_vector() {
        let k = bytes("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4");
        let u = bytes("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c");
        assert_eq!(x25519(&k, &u), bytes("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552"));
    }

    #[test]
    fn public_keys_match_rfc() {
        let alice = bytes("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
        assert_eq!(public(&alice), bytes("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"));
        let bob = bytes("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
        assert_eq!(x25519(&alice, &public(&bob)), x25519(&bob, &public(&alice)));
    }
}
