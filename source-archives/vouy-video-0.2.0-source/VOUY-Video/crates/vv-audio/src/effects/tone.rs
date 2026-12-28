use super::Dsp;
use crate::dsp::*;

pub struct Eq {
    rate: f64,
    bands: [Biquad; 8],
}

impl Eq {
    pub fn new(rate: u32) -> Self {
        Eq { rate: rate as f64, bands: Default::default() }
    }
}

/// The two halves of a 24 dB per octave cut. The ends of the range switch it off.
fn low_cut(freq: f64, rate: f64) -> [Coefs; 2] {
    if freq <= 20.01 { [FLAT; 2] } else { BUTTER4.map(|q| Coefs::highpass(freq, q, rate)) }
}

fn high_cut(freq: f64, rate: f64) -> [Coefs; 2] {
    if freq >= 19_990.0 || freq >= rate * 0.49 { [FLAT; 2] } else { BUTTER4.map(|q| Coefs::lowpass(freq, q, rate)) }
}

impl Dsp for Eq {
    fn set(&mut self, v: &[f64]) {
        let r = self.rate;
        let (lo, hi) = (low_cut(v[0], r), high_cut(v[11], r));
        let c = [
            lo[0],
            lo[1],
            Coefs::low_shelf(v[1], v[2], r),
            Coefs::bell(v[3], v[5], v[4], r),
            Coefs::bell(v[6], v[8], v[7], r),
            Coefs::high_shelf(v[9], v[10], r),
            hi[0],
            hi[1],
        ];
        for (b, c) in self.bands.iter_mut().zip(c) {
            b.set(c);
        }
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        for b in &mut self.bands {
            b.run(block);
        }
    }

    fn reset(&mut self, _: i64) {
        self.bands.iter_mut().for_each(Biquad::reset);
    }

    fn settle(&self) -> usize {
        (self.rate * 0.1) as usize
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Tape,
    Tube,
    Hard,
    Bits,
}

/// Quick tanh that reaches exactly 1.
#[inline(always)]
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

const TUBE_BIAS: f32 = 0.35;

#[inline(always)]
fn shape(style: Style, x: f32) -> f32 {
    match style {
        Style::Tape => soft(x),
        Style::Tube => soft(x + TUBE_BIAS) - soft(TUBE_BIAS),
        Style::Hard => {
            // Straight up to 0.8, then a short knee.
            let a = x.abs();
            if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * soft((a - 0.8) * 5.0)) }
        }
        Style::Bits => x,
    }
}

/// Gain that keeps a sine at -12 dB as loud as it was.
fn make_up(style: Style, drive: f32) -> f32 {
    let r = 0.25f32;
    let mut e = 0.0;
    let mut mean = 0.0;
    let v: [f32; 64] = std::array::from_fn(|i| shape(style, r * drive * (i as f32 / 64.0 * std::f32::consts::TAU).sin()));
    for y in v {
        mean += y / 64.0;
    }
    for y in v {
        e += (y - mean).powi(2) / 64.0;
    }
    r * std::f32::consts::FRAC_1_SQRT_2 / e.sqrt().max(1e-6)
}

pub struct Distortion {
    rate: f64,
    style: Style,
    over: Oversampler,
    dry: Delay,
    drive: Glide,
    level: Glide,
    mix: Glide,
    tone: Biquad,
    dc: Biquad,
    levels: f32,
    hold: u32,
    count: u32,
    held: [f32; 2],
}

impl Distortion {
    pub fn new(rate: u32) -> Self {
        Distortion {
            rate: rate as f64,
            style: Style::Tape,
            over: Oversampler::new(),
            dry: Delay::new(Oversampler::LATENCY),
            drive: Glide::new(1.0),
            level: Glide::new(1.0),
            mix: Glide::new(1.0),
            tone: Biquad::default(),
            dc: Biquad::with(Coefs::highpass(8.0, std::f64::consts::FRAC_1_SQRT_2, rate as f64)),
            levels: 32768.0,
            hold: 1,
            count: 0,
            held: [0.0; 2],
        }
    }
}

impl Dsp for Distortion {
    fn set(&mut self, v: &[f64]) {
        self.style = [Style::Tape, Style::Tube, Style::Hard, Style::Bits][(v[1] as usize).min(3)];
        self.mix.target = (v[2] / 100.0) as f32;
        let d = db(v[0]) as f32;
        if self.style == Style::Bits {
            self.drive.target = 1.0;
            self.level.target = 1.0;
            // From 16 clean bits down to 3, and a sample rate down to about 2 kHz.
            self.levels = 2f32.powf(15.0 - 13.0 * v[0] as f32 / 48.0);
            self.hold = (1.0 + (v[0] / 48.0).powi(2) * self.rate / 2000.0) as u32;
        } else {
            self.drive.target = d;
            self.level.target = make_up(self.style, d);
        }
        // Tape loses a little treble when pushed.
        self.tone.set(if self.style == Style::Tape { Coefs::high_shelf(9000.0, -(v[0] / 5.0).min(5.0), self.rate) } else { FLAT });
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        let n = block.len() / 2;
        let (mut g, gs) = self.drive.ramp(n);
        let (mut l, ls) = self.level.ramp(n);
        let (mut m, ms) = self.mix.ramp(n);
        let mut dry = [[0f32; 2]; 128];
        for part in block.chunks_mut(256) {
            for (f, d) in part.chunks_exact_mut(2).zip(&mut dry) {
                g += gs;
                l += ls;
                let x = [f[0], f[1]];
                *d = self.dry.tick(x);
                let y = if self.style == Style::Bits {
                    // The delayed sound keeps this style in step with the others.
                    if self.count == 0 {
                        self.held = d.map(|v| (v * self.levels).round() / self.levels);
                    }
                    self.count = if self.count + 1 >= self.hold { 0 } else { self.count + 1 };
                    self.held
                } else {
                    let s = self.style;
                    self.over.tick(x, |v| [shape(s, v[0] * g), shape(s, v[1] * g)])
                };
                f[0] = y[0] * l;
                f[1] = y[1] * l;
            }
            self.tone.run(part);
            if self.style == Style::Tube {
                self.dc.run(part);
            }
            for (f, d) in part.chunks_exact_mut(2).zip(&dry) {
                m += ms;
                f[0] = d[0] + (f[0] - d[0]) * m;
                f[1] = d[1] + (f[1] - d[1]) * m;
            }
        }
    }

    fn reset(&mut self, at: i64) {
        self.over.reset();
        self.dry.reset();
        self.tone.reset();
        self.dc.reset();
        self.drive.reset();
        self.level.reset();
        self.mix.reset();
        self.count = at.rem_euclid(self.hold.max(1) as i64) as u32;
        self.held = [0.0; 2];
    }

    fn latency(&self) -> usize {
        Oversampler::LATENCY
    }

    fn settle(&self) -> usize {
        (self.rate * 0.1) as usize
    }
}

pub struct Telephone {
    rate: f64,
    before: [Biquad; 5],
    after: [Biquad; 2],
    over: Oversampler,
    drive: Glide,
    level: Glide,
}

impl Telephone {
    pub fn new(rate: u32) -> Self {
        Telephone {
            rate: rate as f64,
            before: Default::default(),
            after: Default::default(),
            over: Oversampler::new(),
            drive: Glide::new(1.0),
            level: Glide::new(1.0),
        }
    }
}

impl Dsp for Telephone {
    fn set(&mut self, v: &[f64]) {
        let (lo, hi) = (v[0], v[1].max(v[0] * 1.2).min(self.rate * 0.45));
        let (a, b) = (low_cut(lo.max(21.0), self.rate), BUTTER4.map(|q| Coefs::lowpass(hi, q, self.rate)));
        // The nasal ring of a small speaker.
        let ring = Coefs::bell((lo * hi).sqrt() * 1.3, 1.2, 5.0, self.rate);
        for (s, c) in self.before.iter_mut().zip([a[0], a[1], b[0], b[1], ring]) {
            s.set(c);
        }
        for (s, c) in self.after.iter_mut().zip(b) {
            s.set(c);
        }
        let d = db(v[2]) as f32;
        self.drive.target = d;
        self.level.target = make_up(Style::Tape, d);
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        for f in block.chunks_exact_mut(2) {
            let m = (f[0] + f[1]) * 0.5;
            f.fill(m);
        }
        for b in &mut self.before {
            b.run(block);
        }
        let n = block.len() / 2;
        let (mut g, gs) = self.drive.ramp(n);
        let (mut l, ls) = self.level.ramp(n);
        for f in block.chunks_exact_mut(2) {
            g += gs;
            l += ls;
            let y = self.over.tick([f[0], f[1]], |v| {
                let y = soft(v[0] * g);
                [y, y]
            });
            f.fill(y[0] * l);
        }
        for b in &mut self.after {
            b.run(block);
        }
    }

    fn reset(&mut self, _: i64) {
        self.before.iter_mut().chain(&mut self.after).for_each(Biquad::reset);
        self.over.reset();
        self.drive.reset();
        self.level.reset();
    }

    fn latency(&self) -> usize {
        Oversampler::LATENCY
    }

    fn settle(&self) -> usize {
        (self.rate * 0.05) as usize
    }
}
