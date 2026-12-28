//! Four floats at a time. SSE2 is part of every x86-64 processor; other machines use plain arrays, which compilers turn into vector code.

use std::ops::{Add, AddAssign, Mul, Sub};

#[cfg(target_arch = "x86_64")]
mod lanes {
    use std::arch::x86_64::*;
    use vv_frame::Px;

    #[derive(Clone, Copy)]
    pub struct V(__m128);

    impl V {
        #[inline(always)]
        pub fn new(p: &Px) -> V {
            // SAFETY: `p` points at four floats and the load has no alignment need.
            V(unsafe { _mm_loadu_ps(p.as_ptr()) })
        }
        #[inline(always)]
        pub fn px(self) -> Px {
            let mut o = [0.0; 4];
            // SAFETY: `o` holds four floats.
            unsafe { _mm_storeu_ps(o.as_mut_ptr(), self.0) };
            o
        }
        #[inline(always)]
        pub fn splat(k: f32) -> V {
            unsafe { V(_mm_set1_ps(k)) }
        }
        #[inline(always)]
        pub fn alpha(self) -> V {
            unsafe { V(_mm_shuffle_ps::<0xff>(self.0, self.0)) }
        }
        #[inline(always)]
        pub fn plus(self, o: V) -> V {
            unsafe { V(_mm_add_ps(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn minus(self, o: V) -> V {
            unsafe { V(_mm_sub_ps(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn times(self, o: V) -> V {
            unsafe { V(_mm_mul_ps(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn over(self, o: V) -> V {
            unsafe { V(_mm_div_ps(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn max(self, o: V) -> V {
            unsafe { V(_mm_max_ps(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn min(self, o: V) -> V {
            unsafe { V(_mm_min_ps(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn sqrt(self) -> V {
            unsafe { V(_mm_sqrt_ps(self.0)) }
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
        pub fn new(p: &Px) -> V {
            V(*p)
        }
        #[inline(always)]
        pub fn px(self) -> Px {
            self.0
        }
        #[inline(always)]
        pub fn splat(k: f32) -> V {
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
        pub fn over(self, o: V) -> V {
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
        pub fn sqrt(self) -> V {
            V([self.0[0].sqrt(), self.0[1].sqrt(), self.0[2].sqrt(), self.0[3].sqrt()])
        }
    }
}

pub use lanes::V;

impl V {
    #[inline(always)]
    pub fn zero() -> V {
        V::splat(0.0)
    }

    #[inline(always)]
    pub fn lerp(self, o: V, k: f32) -> V {
        self + (o - self) * k
    }

    /// Multiplies the colour and keeps alpha.
    #[inline(always)]
    pub fn shade(self, k: f32) -> V {
        self * V::new(&[k, k, k, 1.0])
    }

    /// Premultiplied working value to squared light. Squares stand in for the 2.4 curve: close enough for blurs, and a square root brings them back.
    #[inline(always)]
    pub fn light(self) -> V {
        let v = self.max(V::zero());
        v.times(v).over(v.alpha().max(V::splat(1e-6)))
    }

    /// Squared light back to a premultiplied working value.
    #[inline(always)]
    pub fn unlight(self) -> V {
        let v = self.max(V::zero());
        v.times(v.alpha()).sqrt()
    }

    /// `self` over `under`, both premultiplied.
    #[inline(always)]
    pub fn cover(self, under: V) -> V {
        self + under.times(V::splat(1.0) - self.alpha())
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
        self.times(V::splat(k))
    }
}
