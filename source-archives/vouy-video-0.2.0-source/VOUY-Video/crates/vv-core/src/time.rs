use serde::{Deserialize, Serialize};

/// A frame rate as an exact fraction, such as 30000/1001.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rate {
    pub num: u32,
    pub den: u32,
}

impl Default for Rate {
    fn default() -> Self {
        Rate::new(30, 1)
    }
}

impl Rate {
    pub const fn new(num: u32, den: u32) -> Self {
        Rate { num, den }
    }

    /// Snaps common decimal rates to their exact fractions.
    pub fn from_fps(fps: f64) -> Self {
        const KNOWN: [(f64, u32, u32); 6] = [
            (23.976, 24000, 1001),
            (29.97, 30000, 1001),
            (47.952, 48000, 1001),
            (59.94, 60000, 1001),
            (119.88, 120000, 1001),
            (14.985, 15000, 1001),
        ];
        if !fps.is_finite() || fps <= 0.0 {
            return Rate::default();
        }
        for (f, num, den) in KNOWN {
            if (fps - f).abs() < 0.005 {
                return Rate::new(num, den);
            }
        }
        if (fps - fps.round()).abs() < 1e-4 {
            return Rate::new(fps.round() as u32, 1);
        }
        Rate::new((fps * 1000.0).round() as u32, 1000)
    }

    pub fn fps(self) -> f64 {
        self.num as f64 / self.den.max(1) as f64
    }

    pub fn seconds(self, frames: i64) -> f64 {
        frames as f64 * self.den as f64 / self.num.max(1) as f64
    }

    pub fn frames(self, seconds: f64) -> i64 {
        (seconds * self.fps()).round() as i64
    }

    pub fn frames_floor(self, seconds: f64) -> i64 {
        (seconds * self.fps() + 1e-6).floor() as i64
    }

    /// First audio sample of a frame.
    pub fn sample(self, frame: i64, sample_rate: u32) -> i64 {
        (frame as i128 * self.den as i128 * sample_rate as i128 / self.num.max(1) as i128) as i64
    }

    pub fn nominal(self) -> i64 {
        self.fps().round().max(1.0) as i64
    }

    pub fn drop_frame(self) -> bool {
        self.den == 1001 && (self.num == 30000 || self.num == 60000)
    }

    /// The time of a frame as a person reads it: "0:06", "12:30" or "1:02:03". What is left of a second is cut off.
    pub fn clock(self, frame: i64) -> String {
        // Seconds that were worked out from frames may lie a hair under a whole one.
        let s = (self.seconds(frame.max(0)) + 1e-4) as i64;
        if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
    }

    pub fn timecode(self, frame: i64) -> String {
        let sign = if frame < 0 { "-" } else { "" };
        let mut f = frame.abs();
        let n = self.nominal();
        let drop = self.drop_frame();
        if drop {
            let d = if n == 60 { 4 } else { 2 };
            let per_min = n * 60 - d;
            let per_ten = per_min * 10 + d;
            let tens = f / per_ten;
            let rest = f % per_ten;
            f += d * 9 * tens;
            if rest >= d {
                f += d * ((rest - d) / per_min);
            }
        }
        let (ff, s, m, h) = (f % n, f / n % 60, f / (n * 60) % 60, f / (n * 3600));
        let sep = if drop { ';' } else { ':' };
        format!("{sign}{h:02}:{m:02}:{s:02}{sep}{ff:02}")
    }

    /// Reads `HH:MM:SS:FF`, shorter forms such as `SS:FF`, `12.5s` and plain frame counts.
    pub fn parse_timecode(self, text: &str) -> Option<i64> {
        let t = text.trim();
        let (neg, t) = match t.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, t),
        };
        let sign = if neg { -1 } else { 1 };
        if let Some(s) = t.strip_suffix('s') {
            return s.trim().parse::<f64>().ok().map(|v| sign * self.frames(v));
        }
        if !t.contains([':', ';']) {
            return if t.contains('.') {
                t.parse::<f64>().ok().map(|v| sign * self.frames(v))
            } else {
                t.parse::<i64>().ok().map(|v| sign * v)
            };
        }
        let parts: Vec<i64> = t.split([':', ';']).map(|p| p.parse::<i64>()).collect::<Result<_, _>>().ok()?;
        if parts.len() > 4 || parts.iter().any(|p| *p < 0) {
            return None;
        }
        let mut v = [0i64; 4];
        v[4 - parts.len()..].copy_from_slice(&parts);
        let [h, m, s, f] = v;
        let n = self.nominal();
        let mut total = (h * 3600 + m * 60 + s) * n + f;
        if self.drop_frame() {
            let d = if n == 60 { 4 } else { 2 };
            let minutes = h * 60 + m;
            total -= d * (minutes - minutes / 10);
        }
        Some(sign * total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_frame_round_trip() {
        let r = Rate::new(30000, 1001);
        assert_eq!(r.timecode(1800), "00:01:00;02");
        assert_eq!(r.timecode(17982), "00:10:00;00");
        for f in [0, 1, 29, 30, 1799, 1800, 1801, 17981, 17982, 107892, 215784] {
            assert_eq!(r.parse_timecode(&r.timecode(f)), Some(f), "frame {f}");
        }
    }

    #[test]
    fn plain_timecode() {
        let r = Rate::new(24, 1);
        assert_eq!(r.timecode(24 * 3661 + 5), "01:01:01:05");
        assert_eq!(r.parse_timecode("01:05"), Some(29));
        assert_eq!(r.parse_timecode("2.5s"), Some(60));
        assert_eq!(r.parse_timecode("1:2:3:4:5"), None);
    }

    #[test]
    fn exact_rates() {
        assert_eq!(Rate::from_fps(23.976023), Rate::new(24000, 1001));
        assert_eq!(Rate::from_fps(25.0), Rate::new(25, 1));
        assert_eq!(Rate::new(30000, 1001).sample(30000, 48000), 1001 * 48000);
    }
}
