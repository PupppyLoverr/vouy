//! Colours, boxes and connected groups of pixels.

use image::RgbaImage;

/// Pixels of a picture on white, as 0xRRGGBB.
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// Whole pixels, without `x1` and `y1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bounds {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Bounds {
    pub fn w(&self) -> i32 {
        self.x1 - self.x0
    }
    pub fn h(&self) -> i32 {
        self.y1 - self.y0
    }
    pub fn size(&self) -> i64 {
        i64::from(self.w()) * i64::from(self.h())
    }
    pub fn min(&self) -> i32 {
        self.w().min(self.h())
    }
    pub fn max(&self) -> i32 {
        self.w().max(self.h())
    }
    pub fn holds(&self, b: &Bounds) -> bool {
        self.x0 <= b.x0 && self.y0 <= b.y0 && self.x1 >= b.x1 && self.y1 >= b.y1
    }
    pub fn grown(&self, by: i32) -> Bounds {
        Bounds { x0: self.x0 - by, y0: self.y0 - by, x1: self.x1 + by, y1: self.y1 + by }
    }
    pub fn touches(&self, b: &Bounds) -> bool {
        self.x0 < b.x1 && b.x0 < self.x1 && self.y0 < b.y1 && b.y0 < self.y1
    }
    pub fn join(&self, b: &Bounds) -> Bounds {
        Bounds { x0: self.x0.min(b.x0), y0: self.y0.min(b.y0), x1: self.x1.max(b.x1), y1: self.y1.max(b.y1) }
    }
    pub fn array(&self) -> [i32; 4] {
        [self.x0, self.y0, self.w(), self.h()]
    }
}

pub fn parts(c: u32) -> [i32; 3] {
    [(c >> 16 & 255) as i32, (c >> 8 & 255) as i32, (c & 255) as i32]
}

pub fn pack(c: [f32; 3]) -> u32 {
    let one = |v: f32| v.round().clamp(0., 255.) as u32;
    one(c[0]) << 16 | one(c[1]) << 8 | one(c[2])
}

/// The largest difference of a channel.
pub fn diff(a: u32, b: u32) -> i32 {
    let (a, b) = (parts(a), parts(b));
    (0..3).map(|i| (a[i] - b[i]).abs()).max().unwrap_or(0)
}

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let (a, b) = (parts(a), parts(b));
    pack(std::array::from_fn(|i| a[i] as f32 + (b[i] - a[i]) as f32 * t))
}

/// How much of `front` is in `c` when it lies between `back` and `front`.
pub fn share(c: u32, back: u32, front: u32) -> f32 {
    let (c, back, front) = (parts(c), parts(back), parts(front));
    let (mut dot, mut len) = (0, 0);
    for i in 0..3 {
        dot += (c[i] - back[i]) * (front[i] - back[i]);
        len += (front[i] - back[i]) * (front[i] - back[i]);
    }
    if len == 0 { 1. } else { (dot as f32 / len as f32).clamp(0., 1.) }
}

pub fn hex(c: u32) -> String {
    format!("#{c:06X}")
}

impl Pixels {
    pub fn new(image: &RgbaImage) -> Self {
        let px = image.pixels().map(|p| {
            let a = u32::from(p[3]);
            let over = |c: u8| (u32::from(c) * a + 255 * (255 - a) + 127) / 255;
            over(p[0]) << 16 | over(p[1]) << 8 | over(p[2])
        });
        Self { w: image.width() as usize, h: image.height() as usize, px: px.collect() }
    }

    pub fn at(&self, x: i32, y: i32) -> Option<u32> {
        (x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h).then(|| self.px[y as usize * self.w + x as usize])
    }

    pub fn index(&self, x: i32, y: i32) -> usize {
        y as usize * self.w + x as usize
    }

    pub fn bounds(&self) -> Bounds {
        Bounds { x0: 0, y0: 0, x1: self.w as i32, y1: self.h as i32 }
    }
}

pub const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub bounds: Bounds,
    pub count: u32,
    /// The index of one of its pixels.
    pub first: u32,
}

pub struct Groups {
    /// The group of each pixel, or [`NONE`].
    pub of: Vec<u32>,
    pub all: Vec<Group>,
}

/// Groups of pixels that are `inside` and joined by `same` with a neighbour. `corners` also joins across corners.
pub fn groups(w: usize, h: usize, corners: bool, inside: impl Fn(usize) -> bool, same: impl Fn(usize, usize) -> bool) -> Groups {
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    let mut up = vec![NONE; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !inside(i) {
                continue;
            }
            up[i] = i as u32;
            let mut join = |j: usize| {
                if up[j] != NONE && same(i, j) {
                    let (a, b) = (root(&mut up, i as u32), root(&mut up, j as u32));
                    let (low, high) = (a.min(b), a.max(b));
                    up[high as usize] = low;
                }
            };
            if x > 0 {
                join(i - 1);
            }
            if y > 0 {
                join(i - w);
                if corners && x > 0 {
                    join(i - w - 1);
                }
                if corners && x + 1 < w {
                    join(i - w + 1);
                }
            }
        }
    }
    // A root is the lowest index of its group, so its number exists before the others ask for it.
    let mut all: Vec<Group> = Vec::new();
    for i in 0..up.len() {
        if up[i] == NONE {
            continue;
        }
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let number = if up[i] == i as u32 {
            all.push(Group { bounds: Bounds { x0: x, y0: y, x1: x + 1, y1: y + 1 }, count: 0, first: i as u32 });
            all.len() as u32 - 1
        } else {
            up[up[i] as usize]
        };
        up[i] = number;
        let g = &mut all[number as usize];
        g.count += 1;
        g.bounds = g.bounds.join(&Bounds { x0: x, y0: y, x1: x + 1, y1: y + 1 });
    }
    Groups { of: up, all }
}
