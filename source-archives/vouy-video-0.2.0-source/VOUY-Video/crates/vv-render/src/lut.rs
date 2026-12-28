//! Colour lookup tables.

use std::fmt::Write;

/// Largest 3D table read from a file. 129 steps is already more than cameras and grading tools write.
const MAX_3D: usize = 256;
const MAX_1D: usize = 65536;

/// A 3D or 1D table. Values are stored red first.
#[derive(Clone, Debug, PartialEq)]
pub struct Lut {
    pub title: String,
    pub size: usize,
    pub three_d: bool,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub data: Vec<[f32; 3]>,
}

impl Lut {
    /// Reads the .cube format.
    ///
    /// Comments, blank lines, tabs, a byte order mark, values split over several lines and the input range lines of Resolve are all fine.
    /// Files with a 1D table in front of a 3D one are joined into a single 3D table.
    pub fn parse_cube(text: &str) -> Result<Lut, String> {
        let mut title = String::new();
        let (mut min, mut max) = ([0.0f32; 3], [1.0f32; 3]);
        let (mut one, mut three) = (None::<usize>, None::<usize>);
        let (mut range_1d, mut range_3d) = (None, None);
        let mut values: Vec<f32> = vec![];
        for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let bad = |what: &str| format!("Line {} of the LUT {what}: \"{}\".", i + 1, line.chars().take(60).collect::<String>());
            let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            // A hash inside a title belongs to the title.
            let plain = rest.split('#').next().unwrap_or("").trim();
            let numbers = |n: usize| -> Result<Vec<f32>, String> {
                let v: Vec<f32> = plain
                    .split_whitespace()
                    .map(|s| s.parse::<f32>().ok().filter(|v| v.is_finite()))
                    .collect::<Option<_>>()
                    .ok_or_else(|| bad("has a number that cannot be read"))?;
                if v.len() == n { Ok(v) } else { Err(bad(&format!("needs {n} numbers"))) }
            };
            let count = |most: usize| -> Result<Option<usize>, String> {
                match plain.parse::<usize>() {
                    Ok(n) if (2..=most).contains(&n) => Ok(Some(n)),
                    Ok(_) => Err(bad(&format!("has a size outside 2 to {most}"))),
                    Err(_) => Err(bad("has a size that cannot be read")),
                }
            };
            match word.to_ascii_uppercase().as_str() {
                "TITLE" => title = rest.trim().trim_matches('"').to_string(),
                "DOMAIN_MIN" => min.copy_from_slice(&numbers(3)?),
                "DOMAIN_MAX" => max.copy_from_slice(&numbers(3)?),
                "LUT_1D_INPUT_RANGE" => range_1d = Some(numbers(2)?),
                "LUT_3D_INPUT_RANGE" => range_3d = Some(numbers(2)?),
                "LUT_1D_SIZE" => one = count(MAX_1D)?,
                "LUT_3D_SIZE" => three = count(MAX_3D)?,
                _ if word.starts_with(|c: char| c.is_ascii_digit() || "+-.".contains(c)) => {
                    for s in line.split('#').next().unwrap_or("").split([' ', '\t', ',', ';']).filter(|s| !s.is_empty()) {
                        values.push(s.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(|| bad("has a number that cannot be read"))?);
                    }
                }
                // Other programs add their own keywords, which carry no colour data.
                _ if word.starts_with(|c: char| c.is_ascii_alphabetic()) => {}
                _ => return Err(bad("cannot be read")),
            }
        }
        if one.is_none() && three.is_none() {
            return Err("This file has no LUT_1D_SIZE or LUT_3D_SIZE line, so it is not a .cube LUT.".into());
        }
        let want = one.unwrap_or(0) + three.map_or(0, |n| n * n * n);
        if values.len() != want * 3 {
            return Err(format!("The LUT should have {want} colours but has {}. The file may be cut short.", values.len() / 3));
        }
        let domain = |range: &Option<Vec<f32>>| match range {
            Some(r) => ([r[0]; 3], [r[1]; 3]),
            None => (min, max),
        };
        let (d1, d3) = (domain(&range_1d), domain(&range_3d));
        for (lo, hi) in [d1, d3] {
            if (0..3).any(|c| hi[c] <= lo[c]) {
                return Err("The LUT's input range is empty: its lowest value is not below its highest.".into());
            }
        }
        let data: Vec<[f32; 3]> = values.as_chunks::<3>().0.to_vec();
        let shaper = one.map(|size| Lut { title: title.clone(), size, three_d: false, min: d1.0, max: d1.1, data: data[..size].to_vec() });
        let cube = three.map(|size| Lut { title: title.clone(), size, three_d: true, min: d3.0, max: d3.1, data: data[one.unwrap_or(0)..].to_vec() });
        Ok(match (shaper, cube) {
            (Some(s), Some(c)) => {
                let mut joined = Lut::bake_range(&title, 65.max(c.size), s.min, s.max, |v| c.apply(s.apply(v)));
                joined.title = title;
                joined
            }
            (Some(l), None) | (None, Some(l)) => l,
            (None, None) => unreachable!(),
        })
    }

    pub fn to_cube(&self) -> String {
        let mut s = String::with_capacity(self.data.len() * 28 + 200);
        let title: String = self.title.chars().filter(|c| *c != '"' && !c.is_control()).collect();
        let _ = writeln!(s, "TITLE \"{title}\"");
        let _ = writeln!(s, "{} {}", if self.three_d { "LUT_3D_SIZE" } else { "LUT_1D_SIZE" }, self.size);
        let _ = writeln!(s, "DOMAIN_MIN {} {} {}", self.min[0], self.min[1], self.min[2]);
        let _ = writeln!(s, "DOMAIN_MAX {} {} {}", self.max[0], self.max[1], self.max[2]);
        for c in &self.data {
            let _ = writeln!(s, "{:.7} {:.7} {:.7}", c[0], c[1], c[2]);
        }
        s
    }

    /// Tetrahedral lookup of a straight colour. Colours outside the table's range take the value at its edge.
    #[inline]
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.size;
        let expected = if self.three_d { n * n * n } else { n };
        if n < 2 || self.data.len() != expected {
            return c;
        }
        let last = (n - 1) as f32;
        let mut i = [0usize; 3];
        let mut f = [0.0f32; 3];
        for k in 0..3 {
            // `max` first, so that a broken number lands on 0.
            let v = ((c[k] - self.min[k]) / (self.max[k] - self.min[k]) * last).max(0.0).min(last);
            i[k] = (v as usize).min(n - 2);
            f[k] = v - i[k] as f32;
        }
        if !self.three_d {
            return [0, 1, 2].map(|k| {
                let (a, b) = (self.data[i[k]][k], self.data[i[k] + 1][k]);
                a + (b - a) * f[k]
            });
        }
        let base = i[0] + n * (i[1] + n * i[2]);
        let [r, g, b] = f;
        let steps = [1, n, n * n];
        // Walk from the low corner to the high corner of the cell, along the axis with the largest remainder first.
        let order: [usize; 3] = if r >= g {
            if g >= b {
                [0, 1, 2]
            } else if r >= b {
                [0, 2, 1]
            } else {
                [2, 0, 1]
            }
        } else if b >= g {
            [2, 1, 0]
        } else if b >= r {
            [1, 2, 0]
        } else {
            [1, 0, 2]
        };
        let w = [f[order[0]], f[order[1]], f[order[2]]];
        let p0 = self.data[base];
        let p1 = self.data[base + steps[order[0]]];
        let p2 = self.data[base + steps[order[0]] + steps[order[1]]];
        let p3 = self.data[base + 1 + n + n * n];
        let k = [1.0 - w[0], w[0] - w[1], w[1] - w[2], w[2]];
        [0, 1, 2].map(|c| p0[c] * k[0] + p1[c] * k[1] + p2[c] * k[2] + p3[c] * k[3])
    }

    /// Bakes a function into a table.
    pub fn bake(title: &str, size: usize, f: impl Fn([f32; 3]) -> [f32; 3]) -> Lut {
        Lut::bake_range(title, size, [0.0; 3], [1.0; 3], f)
    }

    /// Bakes a function over an input range other than 0 to 1, for highlights above white.
    pub fn bake_range(title: &str, size: usize, min: [f32; 3], max: [f32; 3], f: impl Fn([f32; 3]) -> [f32; 3]) -> Lut {
        let size = size.clamp(2, MAX_3D);
        let at = |i: usize, c: usize| min[c] + (max[c] - min[c]) * i as f32 / (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    data.push(f([at(r, 0), at(g, 1), at(b, 2)]));
                }
            }
        }
        Lut { title: title.to_string(), size, three_d: true, min, max, data }
    }
}
