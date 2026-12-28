//! Four floats at a time. SSE2 is part of every x86-64 processor. Other machines use plain arrays, which compile to vector code there.

use std::ops::{Add, AddAssign, Div, Mul, Sub};

#[cfg(target_arch = "x86_64")]
#[allow(unused_unsafe)]
mod lanes {
    use std::arch::x86_64::*;
    use vv_frame::Px;

    #[derive(Clone, Copy)]
    pub struct V(__m128);

    // SAFETY for every block here: SSE2 is always present on x86-64, and loads and stores go through references to four floats.
    impl V {
        #[inline(always)]
        pub fn of(p: &Px) -> V {
            V(unsafe { _mm_loadu_ps(p.as_ptr()) })
        }
        #[inline(always)]
        pub fn px(self) -> Px {
            let mut o = [0.0; 4];
            unsafe { _mm_storeu_ps(o.as_mut_ptr(), self.0) };
            o
        }
        #[inline(always)]
        pub fn n(k: f32) -> V {
            V(unsafe { _mm_set1_ps(k) })
        }
        #[inline(always)]
        pub fn alpha(self) -> V {
            V(unsafe { _mm_shuffle_ps::<0xff>(self.0, self.0) })
        }
        #[inline(always)]
        pub fn plus(self, o: V) -> V {
            V(unsafe { _mm_add_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn minus(self, o: V) -> V {
            V(unsafe { _mm_sub_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn times(self, o: V) -> V {
            V(unsafe { _mm_mul_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn per(self, o: V) -> V {
            V(unsafe { _mm_div_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn max(self, o: V) -> V {
            V(unsafe { _mm_max_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn min(self, o: V) -> V {
            V(unsafe { _mm_min_ps(self.0, o.0) })
        }

        /// Takes colour from `self` and alpha from `o`.
        #[inline(always)]
        pub fn with_alpha(self, o: V) -> V {
            unsafe {
                let m = _mm_castsi128_ps(_mm_set_epi32(-1, 0, 0, 0));
                V(_mm_or_ps(_mm_andnot_ps(m, self.0), _mm_and_ps(m, o.0)))
            }
        }

        /// `self` to a power, for values from 0 up. Within about 1e-6 of the true value.
        #[inline(always)]
        pub fn pow(self, e: f32) -> V {
            unsafe {
                let k = |v: f32| _mm_set1_ps(v);
                let bits = _mm_castps_si128(_mm_max_ps(self.0, _mm_setzero_ps()));
                let mut ex = _mm_sub_epi32(_mm_srli_epi32::<23>(bits), _mm_set1_epi32(127));
                let mut m = _mm_castsi128_ps(_mm_or_si128(_mm_and_si128(bits, _mm_set1_epi32(0x7f_ffff)), _mm_set1_epi32(0x3f80_0000)));
                let big = _mm_cmpgt_ps(m, k(std::f32::consts::SQRT_2));
                m = _mm_mul_ps(m, _mm_sub_ps(k(1.0), _mm_and_ps(big, k(0.5))));
                ex = _mm_sub_epi32(ex, _mm_castps_si128(big));
                let s = _mm_div_ps(_mm_sub_ps(m, k(1.0)), _mm_add_ps(m, k(1.0)));
                let s2 = _mm_mul_ps(s, s);
                let mut p = _mm_add_ps(_mm_mul_ps(s2, k(0.412_198_6)), k(0.577_078));
                p = _mm_add_ps(_mm_mul_ps(p, s2), k(0.961_796_7));
                p = _mm_add_ps(_mm_mul_ps(p, s2), k(2.885_39));
                V(_mm_mul_ps(_mm_add_ps(_mm_cvtepi32_ps(ex), _mm_mul_ps(p, s)), k(e))).exp2()
            }
        }

        /// Two to the power of `self`.
        #[inline(always)]
        pub fn exp2(self) -> V {
            unsafe {
                let k = |v: f32| _mm_set1_ps(v);
                let y = _mm_min_ps(_mm_max_ps(self.0, k(-126.0)), k(127.0));
                let i = _mm_cvtps_epi32(y);
                let f = _mm_sub_ps(y, _mm_cvtepi32_ps(i));
                let mut q = _mm_add_ps(_mm_mul_ps(f, k(0.000_154_035)), k(0.001_333_36));
                for c in [0.009_618_13, 0.055_504_11, 0.240_226_5, std::f32::consts::LN_2, 1.0] {
                    q = _mm_add_ps(_mm_mul_ps(q, f), k(c));
                }
                V(_mm_mul_ps(q, _mm_castsi128_ps(_mm_slli_epi32::<23>(_mm_add_epi32(i, _mm_set1_epi32(127))))))
            }
        }

        /// The part after the point, 0 up to 1.
        #[inline(always)]
        pub fn fract(self) -> V {
            unsafe {
                let f = _mm_sub_ps(self.0, _mm_cvtepi32_ps(_mm_cvttps_epi32(self.0)));
                V(_mm_add_ps(f, _mm_and_ps(_mm_cmplt_ps(f, _mm_setzero_ps()), _mm_set1_ps(1.0))))
            }
        }
    }
}

#[cfg(not(target_arch = "x86_64"))]
mod lanes {
    use vv_frame::Px;

    #[derive(Clone, Copy)]
    pub struct V(Px);

    #[inline(always)]
    fn zip(a: Px, b: Px, f: impl Fn(f32, f32) -> f32) -> V {
        V([f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2]), f(a[3], b[3])])
    }

    impl V {
        #[inline(always)]
        pub fn of(p: &Px) -> V {
            V(*p)
        }
        #[inline(always)]
        pub fn px(self) -> Px {
            self.0
        }
        #[inline(always)]
        pub fn n(k: f32) -> V {
            V([k; 4])
        }
        #[inline(always)]
        pub fn alpha(self) -> V {
            V([self.0[3]; 4])
        }
        #[inline(always)]
        pub fn plus(self, o: V) -> V {
            zip(self.0, o.0, |a, b| a + b)
        }
        #[inline(always)]
        pub fn minus(self, o: V) -> V {
            zip(self.0, o.0, |a, b| a - b)
        }
        #[inline(always)]
        pub fn times(self, o: V) -> V {
            zip(self.0, o.0, |a, b| a * b)
        }
        #[inline(always)]
        pub fn per(self, o: V) -> V {
            zip(self.0, o.0, |a, b| a / b)
        }
        #[inline(always)]
        pub fn max(self, o: V) -> V {
            zip(self.0, o.0, |a, b| if a > b { a } else { b })
        }
        #[inline(always)]
        pub fn min(self, o: V) -> V {
            zip(self.0, o.0, |a, b| if a < b { a } else { b })
        }
        #[inline(always)]
        pub fn with_alpha(self, o: V) -> V {
            V([self.0[0], self.0[1], self.0[2], o.0[3]])
        }
        #[inline(always)]
        pub fn pow(self, e: f32) -> V {
            V(self.0.map(|v| if v > 0.0 { v.powf(e).min(1e38) } else { 0.0 }))
        }
        #[inline(always)]
        pub fn exp2(self) -> V {
            V(self.0.map(|v| v.clamp(-126.0, 127.0).exp2()))
        }
        #[inline(always)]
        pub fn fract(self) -> V {
            V(self.0.map(|v| v - v.floor()))
        }
    }
}

pub use lanes::V;

impl V {
    #[inline(always)]
    pub fn mix(self, o: V, t: f32) -> V {
        self + (o - self) * t
    }

    /// Cosine of a number of turns.
    #[inline(always)]
    pub fn cos_turns(self) -> V {
        let f = self.fract() - V::n(0.5);
        let x = (f.max(V::n(0.0) - f) - V::n(0.25)) * std::f32::consts::TAU;
        let x2 = x * x;
        x * (V::n(1.0) + x2 * (V::n(-0.166_666_55) + x2 * (V::n(0.008_332_9) + x2 * -0.000_195_2)))
    }

    /// Premultiplied working values to premultiplied linear light.
    #[inline(always)]
    pub fn linear(self) -> V {
        let a = self.alpha();
        let a1 = a.px()[0];
        if a1 >= 1.0 {
            return self.pow(2.4).with_alpha(self);
        }
        if a1 <= 1e-6 {
            return V::n(0.0);
        }
        (self.per(a).pow(2.4) * a).with_alpha(self)
    }

    /// Premultiplied linear light to premultiplied working values.
    #[inline(always)]
    pub fn encoded(self) -> V {
        let a = self.alpha();
        let a1 = a.px()[0];
        if a1 >= 1.0 {
            return self.pow(1.0 / 2.4).with_alpha(self);
        }
        if a1 <= 1e-6 {
            return V::n(0.0);
        }
        (self.per(a).pow(1.0 / 2.4) * a).with_alpha(self)
    }
}

impl Add for V {
    type Output = V;
    #[inline(always)]
    fn add(self, o: V) -> V {
        self.plus(o)
    }
}
impl AddAssign for V {
    #[inline(always)]
    fn add_assign(&mut self, o: V) {
        *self = self.plus(o);
    }
}
impl Sub for V {
    type Output = V;
    #[inline(always)]
    fn sub(self, o: V) -> V {
        self.minus(o)
    }
}
impl Mul for V {
    type Output = V;
    #[inline(always)]
    fn mul(self, o: V) -> V {
        self.times(o)
    }
}
impl Mul<f32> for V {
    type Output = V;
    #[inline(always)]
    fn mul(self, k: f32) -> V {
        self.times(V::n(k))
    }
}
impl Div for V {
    type Output = V;
    #[inline(always)]
    fn div(self, o: V) -> V {
        self.per(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_is_close() {
        for e in [2.4f32, 1.0 / 2.4, 0.5, 3.0] {
            for i in 1..4000 {
                let x = i as f32 / 500.0;
                let (a, b) = (V::n(x).pow(e).px()[0], x.powf(e));
                assert!((a - b).abs() <= 4e-6 * b.max(0.01), "{x}^{e}: {a} {b}");
            }
        }
        assert!(V::n(0.0).pow(2.4).px()[0] < 1e-30);
        assert!(V::n(-1.0).pow(2.4).px()[0].is_finite());
    }
}
