use vv_core::Rate;

/// An exact time or ratio. Never panics: values that do not fit lose precision instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rat {
    n: i64,
    d: i64,
}

const LIMIT: i128 = 1 << 61;

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

impl Rat {
    pub const ZERO: Rat = Rat { n: 0, d: 1 };
    pub const ONE: Rat = Rat { n: 1, d: 1 };

    pub fn new(n: i128, d: i128) -> Rat {
        if d == 0 {
            return Rat::ZERO;
        }
        let g = gcd(n, d) * d.signum();
        let (mut n, mut d) = (n / g, d / g);
        while n.abs() > LIMIT || d > LIMIT {
            if d == 1 {
                n = n.clamp(-LIMIT, LIMIT);
                break;
            }
            n /= 2;
            d = (d / 2).max(1);
        }
        Rat { n: n as i64, d: d as i64 }
    }

    pub fn int(n: i64) -> Rat {
        Rat::new(n as i128, 1)
    }

    /// Start of a frame in seconds.
    pub fn frame(frame: i64, rate: Rate) -> Rat {
        Rat::new(frame as i128 * rate.den as i128, rate.num.max(1) as i128)
    }

    pub fn rate(rate: Rate) -> Rat {
        Rat::new(rate.num as i128, rate.den.max(1) as i128)
    }

    /// The simplest close fraction, by continued fractions.
    pub fn approx(v: f64, max_den: i64) -> Rat {
        if !v.is_finite() {
            return Rat::ZERO;
        }
        let neg = v < 0.0;
        let v = v.abs().min(1e15);
        let (mut p0, mut q0, mut p1, mut q1) = (0i128, 1i128, 1i128, 0i128);
        let mut x = v;
        for _ in 0..40 {
            let a = x.floor();
            let (p2, q2) = (a as i128 * p1 + p0, a as i128 * q1 + q0);
            if q2 > max_den as i128 {
                break;
            }
            (p0, q0, p1, q1) = (p1, q1, p2, q2);
            let f = x - a;
            if f < 1e-11 || (p1 as f64 / q1 as f64 - v).abs() <= v * 1e-15 {
                break;
            }
            x = 1.0 / f;
        }
        let r = Rat::new(p1, q1.max(1));
        if neg { r.neg() } else { r }
    }

    /// Seconds stored as a float, put back on the frame or sample they came from when there is one.
    pub fn seconds(v: f64, rates: &[Rate], sample_rate: u32) -> Rat {
        for r in rates {
            let k = (v * r.fps()).round();
            if k.abs() < 1e12 && (r.seconds(k as i64) - v).abs() < 1e-7 {
                return Rat::frame(k as i64, *r);
            }
        }
        let k = (v * sample_rate as f64).round();
        if k.abs() < 1e15 && (k / sample_rate as f64 - v).abs() < 1e-7 {
            return Rat::new(k as i128, sample_rate.max(1) as i128);
        }
        Rat::new((v * 7_200_000.0).round().clamp(-1e17, 1e17) as i128, 7_200_000)
    }

    pub fn f64(self) -> f64 {
        self.n as f64 / self.d as f64
    }

    pub fn neg(self) -> Rat {
        Rat { n: -self.n, d: self.d }
    }

    pub fn is_zero(self) -> bool {
        self.n == 0
    }

    pub fn is_positive(self) -> bool {
        self.n > 0
    }

    pub fn inverse(self) -> Rat {
        Rat::new(self.d as i128, self.n as i128)
    }

    /// Nearest whole number, halves up.
    pub fn round(self) -> i64 {
        ((self.n as i128 * 2 + self.d as i128).div_euclid(self.d as i128 * 2)) as i64
    }

    /// Nearest frame.
    pub fn frames(self, rate: Rate) -> i64 {
        (self * Rat::rate(rate)).round()
    }

    pub fn min(self, o: Rat) -> Rat {
        if o < self { o } else { self }
    }

    pub fn max(self, o: Rat) -> Rat {
        if o > self { o } else { self }
    }

    /// Reads `1001/30000s`, `5s`, `2.5s` and the same without the `s`.
    pub fn parse(text: &str) -> Option<Rat> {
        let t = text.trim();
        let t = t.strip_suffix('s').unwrap_or(t).trim();
        if let Some((a, b)) = t.split_once('/') {
            let (a, b) = (a.trim().parse::<i64>().ok()?, b.trim().parse::<i64>().ok()?);
            return (b != 0).then(|| Rat::new(a as i128, b as i128));
        }
        Self::decimal(t)
    }

    /// A plain decimal such as `-12.345`, exactly.
    pub fn decimal(t: &str) -> Option<Rat> {
        if let Ok(n) = t.parse::<i64>() {
            return Some(Rat::int(n));
        }
        let (neg, u) = match t.strip_prefix('-') {
            Some(u) => (true, u),
            None => (false, t.strip_prefix('+').unwrap_or(t)),
        };
        if let Some((a, b)) = u.split_once('.')
            && a.len() <= 12
            && b.len() <= 15
            && a.len() + b.len() > 0
            && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit())
        {
            let scale = 10i128.pow(b.len() as u32);
            let n = a.parse::<i128>().unwrap_or(0) * scale + b.parse::<i128>().unwrap_or(0);
            return Some(Rat::new(if neg { -n } else { n }, scale));
        }
        t.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| Rat::approx(v, 1 << 30))
    }

    /// The form FCPXML uses, which allows 32 bits below the line.
    pub fn text(self) -> String {
        if self.d > i32::MAX as i64 {
            const FINE: i64 = 705_600_000;
            return Rat::new((self * Rat::int(FINE)).round() as i128, FINE as i128).text();
        }
        if self.d == 1 { format!("{}s", self.n) } else { format!("{}/{}s", self.n, self.d) }
    }
}

impl std::ops::Add for Rat {
    type Output = Rat;
    fn add(self, o: Rat) -> Rat {
        Rat::new(self.n as i128 * o.d as i128 + o.n as i128 * self.d as i128, self.d as i128 * o.d as i128)
    }
}
impl std::ops::Sub for Rat {
    type Output = Rat;
    fn sub(self, o: Rat) -> Rat {
        self + o.neg()
    }
}
impl std::ops::Mul for Rat {
    type Output = Rat;
    fn mul(self, o: Rat) -> Rat {
        Rat::new(self.n as i128 * o.n as i128, self.d as i128 * o.d as i128)
    }
}
impl std::ops::Div for Rat {
    type Output = Rat;
    fn div(self, o: Rat) -> Rat {
        Rat::new(self.n as i128 * o.d as i128, self.d as i128 * o.n as i128)
    }
}
impl PartialOrd for Rat {
    fn partial_cmp(&self, o: &Rat) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Rat {
    fn cmp(&self, o: &Rat) -> std::cmp::Ordering {
        (self.n as i128 * o.d as i128).cmp(&(o.n as i128 * self.d as i128))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_times() {
        assert_eq!(Rat::parse("1001/30000s"), Some(Rat::new(1001, 30000)));
        assert_eq!(Rat::parse("5s").unwrap().text(), "5s");
        assert_eq!(Rat::parse(" 2.5 s"), Some(Rat::new(5, 2)));
        assert_eq!(Rat::parse("100100/30000s").unwrap().frames(Rate::new(30000, 1001)), 100);
        assert_eq!(Rat::parse("-0.25"), Some(Rat::new(-1, 4)));
        for bad in ["", "s", "a/bs", "1/0s", "1//2s", "nan", "inf"] {
            assert_eq!(Rat::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn frames_survive_seconds() {
        for rate in [Rate::new(24000, 1001), Rate::new(30000, 1001), Rate::new(60000, 1001), Rate::new(25, 1)] {
            for f in [0, 1, 7, 1799, 1800, 107_892, 5_000_001] {
                let r = Rat::seconds(rate.seconds(f), &[rate], 48000);
                assert_eq!(r, Rat::frame(f, rate));
                assert_eq!(r.frames(rate), f);
                assert_eq!(r.f64(), rate.seconds(f));
            }
        }
    }

    #[test]
    fn huge_values_do_not_panic() {
        let big = Rat::new(i64::MAX as i128, 1);
        let odd = Rat::new(i64::MAX as i128 - 1, i64::MAX as i128 - 58);
        let mut r = big * big + odd;
        for _ in 0..200 {
            r = r * odd - big / odd + r;
        }
        let _ = (r.round(), r.text(), r.cmp(&big), r.frames(Rate::new(60000, 1001)), (Rat::ONE / Rat::ZERO).round());
        assert_eq!(Rat::approx(1.0 / 3.0, 1000), Rat::new(1, 3));
        assert_eq!(Rat::approx(-0.5, 1000), Rat::new(-1, 2));
    }
}
