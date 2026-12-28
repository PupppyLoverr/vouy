//! Writes the piece: form, harmony, tunes, patterns and who plays what. The sound is made in `mix`.

use super::dsp::{Rng, lerp, smooth};
use super::instruments::{Inst, Note};
use super::mix;
use super::{Mood, Music, MusicSpec};
use Inst::*;

/// How a part turns harmony into notes.
#[derive(Clone, Copy, Debug)]
pub enum Play {
    /// Held chords that move as little as possible.
    Held,
    /// Chords in a rhythm of 16 steps. `_` holds.
    Comp(&'static str),
    /// Chord notes by number, upward from a fixed height. The second value is the step in beats.
    Arp(&'static [&'static str], f64),
    /// Like `Arp`, but counted from the root in open spacing.
    Broken(&'static [&'static str], f64),
    /// Bass line of 16 steps: r root, f fifth, o octave, t third, a approach to the next chord, `_` holds.
    Bass(&'static [&'static str]),
    Drone,
    Tune,
    /// A second voice under the tune.
    Answer,
    /// Drum steps for low, middle and high energy, and the last bar of a phrase.
    Beat([&'static str; 3], &'static str),
    /// One hit where a section arrives.
    Mark,
}

#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub inst: Inst,
    pub play: Play,
    /// Range of energy in which it plays.
    pub lo: f64,
    pub hi: f64,
    /// Loudness against the tune, in dB. For drums, the peak.
    pub level: f64,
    /// Lowest and highest pitch.
    pub range: (i32, i32),
    pub pan: f64,
    pub wide: f64,
    pub cut: (f64, f64),
    pub hall: f64,
    pub room: f64,
    pub echo: f64,
    pub duck: f64,
    /// Low-pass opens with the energy.
    pub open: bool,
}

pub struct Track {
    pub part: Part,
    /// In seconds.
    pub notes: Vec<Note>,
}

/// An effect from the sound library laid over the music.
pub struct Extra {
    pub sound: &'static str,
    /// Where its hit lands.
    pub at: f64,
    pub seconds: f64,
    /// Peak in dB.
    pub level: f64,
}

pub struct Score {
    pub mood: Mood,
    pub seconds: f64,
    pub spb: f64,
    pub tracks: Vec<Track>,
    pub extras: Vec<Extra>,
    pub kicks: Vec<f64>,
    /// Time and energy, for filters.
    pub energy: Vec<(f64, f64)>,
    pub last_chord: f64,
    pub seed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Intro,
    Theme,
    Build,
    Peak,
    Break,
}

#[derive(Clone, Debug)]
struct Block {
    bar: usize,
    bars: usize,
    energy: f64,
    role: Role,
    /// How often this role has come before.
    turn: usize,
}

/// Pitches count from the tonic.
#[derive(Clone, Debug)]
struct Chord {
    at: f64,
    len: f64,
    root: i32,
    tones: Vec<i32>,
    bass: i32,
    scale: [i32; 7],
}

const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];

/// Reads a numeral such as `bVImaj7/3`. Capitals are major. The slash names the chord note in the bass.
fn numeral(s: &str, scale: &[i32; 7]) -> Chord {
    let (body, slash) = s.split_once('/').unwrap_or((s, "1"));
    let flat = body.starts_with('b');
    let body = body.trim_start_matches('b');
    let end = body.find(|c: char| !"IViv".contains(c)).unwrap_or(body.len());
    let (num, kind) = body.split_at(end);
    let step = ["I", "II", "III", "IV", "V", "VI", "VII"].iter().position(|n| n.eq_ignore_ascii_case(num)).unwrap_or(0);
    let root = MAJOR[step] - flat as i32;
    let third = if num.starts_with(|c: char| c.is_lowercase()) { 3 } else { 4 };
    let shape: Vec<i32> = match kind {
        "7" => vec![0, third, 7, 10],
        "maj7" => vec![0, third, 7, 11],
        "9" => vec![0, third, 7, 10, 14],
        "maj9" => vec![0, third, 7, 11, 14],
        "add9" => vec![0, third, 7, 14],
        "sus4" => vec![0, 5, 7],
        "sus2" => vec![0, 2, 7],
        "6" => vec![0, third, 7, 9],
        "dim" => vec![0, 3, 6],
        "5" => vec![0, 7],
        _ => vec![0, third, 7],
    };
    let bass = match slash {
        "3" => shape[1],
        "5" => 7,
        "7" => shape.get(3).copied().unwrap_or(0),
        _ => 0,
    };
    let tones: Vec<i32> = shape.iter().map(|t| (root + t).rem_euclid(12)).collect();
    // Bend the key's scale so that it holds every chord note.
    let mut s = *scale;
    for t in &tones {
        if !s.contains(t) {
            let near = (0..7).filter(|i| !tones.contains(&s[*i])).min_by_key(|i| (s[*i] - t).abs().min(12 - (s[*i] - t).abs()));
            if let Some(i) = near {
                s[i] = *t;
            }
        }
    }
    s.sort();
    Chord { at: 0.0, len: 0.0, root, tones, bass: (root + bass).rem_euclid(12), scale: s }
}

struct Style {
    bpm: (f64, f64),
    minor: bool,
    /// Theme, peak and quiet progressions of four bars. A comma splits a bar.
    theme: &'static [&'static str],
    peak: &'static [&'static str],
    quiet: &'static [&'static str],
    /// Chord that leads home, and home.
    lead: &'static str,
    home: &'static str,
    /// Share of a step by which every second one is late, and the step in beats.
    swing: (f64, f64),
    waltz: f64,
    cells: &'static [&'static [(f64, f64)]],
    slow_end: f64,
    curve: &'static [(f64, f64)],
}

type Cells = &'static [&'static [(f64, f64)]];

const SONG: Cells = &[
    &[(0.0, 3.0), (3.0, 1.0)],
    &[(0.0, 2.0), (2.0, 1.0), (3.0, 1.0)],
    &[(0.0, 1.5), (1.5, 0.5), (2.0, 2.0)],
    &[(0.0, 1.0), (1.0, 1.0), (2.0, 2.0)],
    &[(0.0, 2.5), (2.5, 0.5), (3.0, 1.0)],
    &[(0.5, 0.5), (1.0, 1.0), (2.0, 1.5), (3.5, 0.5)],
];
const POP: Cells = &[
    &[(0.0, 0.5), (0.5, 0.5), (1.0, 1.0), (2.0, 0.5), (2.5, 1.0), (3.5, 0.5)],
    &[(0.0, 0.75), (0.75, 0.75), (1.5, 0.5), (2.0, 1.0), (3.0, 1.0)],
    &[(0.5, 0.5), (1.0, 0.5), (1.5, 0.5), (2.0, 1.5), (3.5, 0.5)],
    &[(0.0, 1.5), (1.5, 1.0), (2.5, 1.5)],
    &[(0.0, 1.0), (1.5, 0.5), (2.0, 0.75), (2.75, 0.75), (3.5, 0.5)],
];
const TOY: Cells = &[
    &[(0.0, 0.5), (0.5, 0.5), (1.0, 0.5), (1.5, 0.5), (2.0, 1.0), (3.0, 0.5), (3.5, 0.5)],
    &[(0.0, 1.0), (1.0, 0.5), (1.5, 0.5), (2.0, 0.5), (2.5, 0.5), (3.0, 1.0)],
    &[(0.0, 0.5), (1.0, 0.5), (1.5, 0.5), (2.0, 0.5), (3.0, 0.5)],
    &[(0.0, 0.75), (0.75, 0.25), (1.0, 1.0), (2.0, 0.75), (2.75, 0.25), (3.0, 1.0)],
];
const LAZY: Cells = &[
    &[(0.5, 0.5), (1.0, 0.75), (1.75, 0.75), (3.0, 0.75)],
    &[(0.0, 0.75), (0.75, 0.5), (1.5, 1.0), (3.0, 0.5), (3.5, 0.5)],
    &[(1.0, 0.5), (1.5, 0.5), (2.0, 1.25)],
    &[(0.0, 1.5), (1.75, 0.5), (2.5, 1.25)],
];
const SPARSE: Cells = &[&[(0.0, 3.5)], &[(0.0, 0.5), (0.5, 3.0)], &[(2.0, 0.5), (2.5, 1.5)], &[(0.0, 1.5), (1.5, 2.0)]];
const WALTZ: Cells = &[
    &[(0.0, 2.0), (2.0, 1.0)],
    &[(0.0, 1.0), (1.0, 1.0), (2.0, 1.0)],
    &[(0.0, 1.5), (1.5, 0.5), (2.0, 1.0)],
    &[(0.0, 1.0), (1.0, 0.5), (1.5, 0.5), (2.0, 1.0)],
];

fn style(m: Mood) -> Style {
    let s = Style {
        bpm: (70.0, 96.0),
        minor: true,
        theme: &["i bVI bIII bVII", "i bVII bVI bVII", "i iv bVI V", "i bIII bVII iv", "i v bVI iv"],
        peak: &["bVI bVII i bIII", "bVI bIII bVII i", "i bVI bIII bVII/3", "iv bVI i bVII"],
        quiet: &["bVImaj7 bVII i7 v", "iv7 i bVImaj7 V", "bVI bIII/3 iv i"],
        lead: "bVII",
        home: "i",
        swing: (0.0, 0.25),
        waltz: 0.0,
        cells: SONG,
        slow_end: 0.0,
        curve: &[(0.0, 0.16), (0.25, 0.42), (0.5, 0.62), (0.76, 1.0), (0.92, 0.95), (1.0, 0.4)],
    };
    match m {
        Mood::Cinematic => Style { slow_end: 0.05, ..s },
        Mood::Emotional => Style {
            bpm: (62.0, 78.0),
            minor: false,
            theme: &["Iadd9 V/3 vi7 IVmaj7", "vi7 IVmaj7 I/3 Vsus4,V", "I iii7 vi7 IVmaj7", "IVmaj7 I/3 ii7 V", "I I/3 IVadd9 V"],
            peak: &["IV V vi7 I/3", "I V/3 vi IV", "IVadd9 I/3 ii7 Vsus4,V", "vi IV I V/3"],
            quiet: &["IVmaj7 I/3 IV iv", "vi7 iii7 IVmaj7 I", "ii7 I/3 IVmaj7 V"],
            lead: "V",
            home: "Iadd9",
            waltz: 0.25,
            slow_end: 0.12,
            curve: &[(0.0, 0.2), (0.35, 0.5), (0.7, 0.95), (0.88, 0.62), (1.0, 0.22)],
            ..s
        },
        Mood::Uplifting => Style {
            bpm: (110.0, 126.0),
            minor: false,
            theme: &["I V vi IV", "vi IV I V", "Iadd9 Vsus4,V vi7 IVadd9", "IV I V vi"],
            peak: &["IV I V vi", "I V vi IV", "IV V vi I/3", "I I/3 IV V"],
            quiet: &["vi7 IVadd9 I V", "IVadd9 I/3 vi7 V", "ii7 IV vi V"],
            lead: "V",
            home: "I",
            cells: POP,
            curve: &[(0.0, 0.32), (0.22, 0.58), (0.42, 0.88), (0.58, 0.48), (0.84, 1.0), (1.0, 0.85)],
            ..s
        },
        Mood::Tense => Style {
            bpm: (92.0, 118.0),
            theme: &["i i bII i", "i i bVI bVI", "i iv i bII", "i5 i5 bVI v"],
            peak: &["i bVI bII V", "i bII bVI V", "bVI bVI bII V"],
            quiet: &["i5 i5 bII bII", "i bVI i bVI"],
            lead: "V",
            home: "i5",
            cells: SPARSE,
            curve: &[(0.0, 0.2), (0.4, 0.46), (0.7, 0.72), (0.94, 1.0), (1.0, 0.95)],
            ..s
        },
        Mood::Calm => Style {
            bpm: (60.0, 76.0),
            minor: false,
            theme: &["Imaj7 IVmaj7 Imaj7 IVmaj7", "Iadd9 vi7 IVmaj7 Vsus4", "Imaj7 iii7 IVmaj7 IVadd9", "IVmaj7 Iadd9/3 ii7 Iadd9"],
            peak: &["IVmaj7 V/3 vi7 Iadd9/3", "vi7 IVmaj7 Iadd9 Vsus4", "IVmaj7 iii7 vi7 Vsus4"],
            quiet: &["IVmaj7 IVmaj7 Iadd9 Iadd9", "ii7 IVmaj7 Imaj7 Imaj7"],
            lead: "Vsus4",
            home: "Iadd9",
            waltz: 0.25,
            slow_end: 0.12,
            curve: &[(0.0, 0.2), (0.4, 0.46), (0.7, 0.64), (1.0, 0.24)],
            ..s
        },
        Mood::Electronic => Style {
            bpm: (118.0, 128.0),
            theme: &["i bVI bIII bVII", "i bVII bVI iv", "i7 bVImaj7 bIII bVII", "bVI bVII i i"],
            peak: &["bVI bVII i bIII", "i bVI bIII bVII", "bVI bIII bVII iv", "iv bVI i bVII"],
            quiet: &["bVImaj7 bVII i7 i7", "iv7 bVImaj7 i7 bVII"],
            cells: POP,
            curve: &[(0.0, 0.3), (0.2, 0.56), (0.34, 0.92), (0.5, 0.92), (0.6, 0.38), (0.72, 0.66), (0.8, 1.0), (0.95, 1.0), (1.0, 0.55)],
            ..s
        },
        Mood::LoFi => Style {
            bpm: (72.0, 86.0),
            minor: false,
            theme: &["ii9 V9 Imaj9 vi9", "IVmaj7 iii7 vi9 vi9", "Imaj9 vi7 ii9 V9", "IVmaj9 V7 iii7 vi7", "vi9 ii9 V9 Imaj7"],
            peak: &["IVmaj9 iii7 ii9 Imaj9", "ii9 iii7 IVmaj9 V9", "IVmaj9 V9 iii7 vi9"],
            quiet: &["IVmaj9 IVmaj9 iii7 vi9", "ii9 ii9 Imaj9 Imaj9"],
            lead: "V9",
            home: "Imaj9",
            swing: (0.2, 0.25),
            cells: LAZY,
            curve: &[(0.0, 0.3), (0.15, 0.6), (0.5, 0.72), (0.65, 0.42), (0.8, 0.8), (1.0, 0.4)],
            ..s
        },
        Mood::Trailer => Style {
            bpm: (80.0, 98.0),
            theme: &["i i bVI bVI", "i bVI bIII bVII", "i i bVII bVI", "i bVI iv V"],
            peak: &["i bVI bIII bVII", "i bVII bVI V", "bVI bVII i i", "i bIII bVI V"],
            quiet: &["i5 i5 bVI bVI", "bVI bVI i i"],
            lead: "V",
            home: "i5",
            curve: &[(0.0, 0.2), (0.3, 0.52), (0.5, 0.72), (0.58, 0.32), (0.7, 0.82), (0.8, 1.0), (1.0, 1.0)],
            ..s
        },
        Mood::Corporate => Style {
            bpm: (100.0, 116.0),
            minor: false,
            theme: &["Iadd9 V vi7 IVadd9", "I IV vi V", "IVadd9 vi7 I V", "I I/3 IVadd9 Vsus4"],
            peak: &["IV V vi I/3", "I V vi IV", "vi IV I V"],
            quiet: &["vi7 IVadd9 Iadd9 Vsus4", "IVadd9 Iadd9 IVadd9 Vsus4"],
            lead: "V",
            home: "Iadd9",
            cells: POP,
            curve: &[(0.0, 0.32), (0.25, 0.6), (0.5, 0.8), (0.62, 0.48), (0.82, 0.92), (1.0, 0.7)],
            ..s
        },
        Mood::Playful => Style {
            bpm: (102.0, 130.0),
            minor: false,
            theme: &["I vi ii V", "I IV I V", "I I/3 IV V", "I VI7 ii V7", "I V/3 vi IV,V"],
            peak: &["IV V iii vi", "IV I V I", "I V/3 IV,V I", "IV I/3 ii V7"],
            quiet: &["vi ii V I", "IV iv I V", "ii V I vi"],
            lead: "V7",
            home: "I6",
            swing: (0.12, 0.5),
            waltz: 0.15,
            cells: TOY,
            curve: &[(0.0, 0.42), (0.25, 0.66), (0.5, 0.88), (0.66, 0.5), (0.86, 0.96), (1.0, 0.8)],
            ..s
        },
    }
}

fn part(inst: Inst, play: Play, lo: f64, hi: f64, level: f64) -> Part {
    let p = Part {
        inst,
        play,
        lo,
        hi,
        level,
        range: (55, 79),
        pan: 0.0,
        wide: 1.0,
        cut: (150.0, 16000.0),
        hall: 0.25,
        room: 0.1,
        echo: 0.0,
        duck: 0.0,
        open: false,
    };
    match inst {
        Piano => Part { range: (62, 86), cut: (60.0, 16000.0), wide: 1.1, hall: 0.28, ..p },
        Felt => Part { range: (62, 84), cut: (60.0, 9000.0), hall: 0.34, ..p },
        EPiano => Part { range: (55, 80), cut: (120.0, 7500.0), hall: 0.12, room: 0.2, ..p },
        Nylon => Part { range: (55, 79), cut: (110.0, 14000.0), hall: 0.2, room: 0.2, pan: -0.2, ..p },
        Muted => Part { range: (52, 76), cut: (140.0, 12000.0), hall: 0.16, echo: 0.2, pan: 0.25, ..p },
        Harp => Part { range: (58, 88), hall: 0.42, pan: 0.3, ..p },
        Pizz => Part { range: (50, 79), hall: 0.3, room: 0.25, ..p },
        Marimba => Part { range: (55, 84), hall: 0.18, room: 0.25, pan: -0.22, ..p },
        Kalimba => Part { range: (62, 86), hall: 0.26, pan: 0.2, ..p },
        Glock => Part { range: (79, 98), cut: (500.0, 16000.0), hall: 0.35, pan: 0.25, ..p },
        Celesta => Part { range: (72, 94), cut: (300.0, 16000.0), hall: 0.38, pan: 0.2, ..p },
        Vibes => Part { range: (60, 84), hall: 0.26, pan: 0.15, ..p },
        Pluck => Part { range: (57, 84), cut: (180.0, 15000.0), hall: 0.18, echo: 0.3, duck: 0.35, open: true, ..p },
        Pulse => Part { range: (45, 72), cut: (110.0, 12000.0), hall: 0.1, echo: 0.16, duck: 0.35, open: true, ..p },
        Spiccato => Part { range: (48, 76), cut: (110.0, 14000.0), hall: 0.34, room: 0.2, pan: -0.15, ..p },
        Strings => Part { range: (50, 76), cut: (130.0, 14000.0), hall: 0.45, ..p },
        HighStrings => Part { range: (67, 88), cut: (200.0, 14000.0), hall: 0.45, ..p },
        LowStrings => Part { range: (36, 52), cut: (40.0, 8000.0), hall: 0.3, pan: 0.2, wide: 0.7, ..p },
        Tremolo => Part { range: (57, 82), cut: (180.0, 12000.0), hall: 0.45, ..p },
        Solo => Part { range: (52, 74), cut: (90.0, 11000.0), hall: 0.4, pan: 0.12, ..p },
        Choir => Part { range: (53, 77), cut: (160.0, 11000.0), hall: 0.6, ..p },
        Brass => Part { range: (50, 72), cut: (120.0, 11000.0), hall: 0.42, pan: -0.15, ..p },
        LowBrass => Part { range: (34, 53), cut: (45.0, 8000.0), hall: 0.38, pan: 0.1, ..p },
        Flute => Part { range: (69, 91), cut: (300.0, 14000.0), hall: 0.4, pan: -0.12, ..p },
        Whistle => Part { range: (72, 93), cut: (400.0, 14000.0), hall: 0.3, ..p },
        Pad => Part { range: (50, 76), cut: (150.0, 12000.0), hall: 0.34, duck: 0.3, open: true, ..p },
        Glass => Part { range: (57, 84), cut: (180.0, 12000.0), hall: 0.5, ..p },
        Lead => Part { range: (62, 83), cut: (200.0, 13000.0), hall: 0.16, echo: 0.3, duck: 0.15, ..p },
        Super => Part { range: (52, 80), cut: (180.0, 15000.0), hall: 0.2, echo: 0.08, duck: 0.6, open: true, ..p },
        Upright | SynthBass | Sub => Part {
            range: (28, 43),
            cut: (32.0, 6000.0),
            hall: 0.0,
            room: if inst == Upright { 0.12 } else { 0.0 },
            wide: 0.0,
            duck: if inst == Upright { 0.1 } else { 0.4 },
            ..p
        },
        Kick | KickSoft | KickDusty | Thump => Part { cut: (28.0, 12000.0), hall: 0.0, room: 0.06, wide: 0.0, ..p },
        Taiko => Part { cut: (32.0, 12000.0), hall: 0.3, room: 0.3, ..p },
        Timpani => Part { range: (40, 52), cut: (45.0, 9000.0), hall: 0.35, ..p },
        Snare | SnareDusty | SnareBig => Part { cut: (110.0, 15000.0), hall: 0.06, room: 0.22, wide: 0.7, ..p },
        Clap | Snap | Rim => Part { cut: (300.0, 15000.0), hall: 0.1, room: 0.3, ..p },
        Tom => Part { cut: (60.0, 12000.0), hall: 0.14, room: 0.3, ..p },
        Crash => Part { cut: (280.0, 15000.0), hall: 0.15, pan: 0.2, ..p },
        Hat | HatOpen => Part { cut: (2500.0, 16000.0), hall: 0.02, room: 0.12, pan: 0.22, ..p },
        Shaker | Tambourine | Brush => Part { cut: (1500.0, 16000.0), hall: 0.05, room: 0.18, pan: -0.32, ..p },
        Woodblock => Part { cut: (300.0, 15000.0), hall: 0.12, room: 0.3, pan: 0.35, ..p },
    }
}

const RUN8: &[&str] = &["01232123", "02132312", "01230123", "03213212"];
const RUN16: &[&str] = &["0123212301232123", "0213021302130213", "0123432101234321"];
const OPEN8: &[&str] = &["01234321", "01232123", "02134231", "01243212"];
const OPEN4: &[&str] = &["0123", "0132", "0213"];
const DRIVE: &[&str] = &["0010020100100201", "0012001200120012", "0000100020001000"];
const POPBASS: &[&str] = &["r_____r_r___r_a_", "r___r_r_r___f_a_", "r_______r_r_r_a_"];
const LONGBASS: &[&str] = &["r_______________", "r___________f___", "r_______r_______"];

fn band(m: Mood, rng: &mut Rng) -> Vec<Part> {
    use Play::*;
    let alt = |rng: &mut Rng, v: &[Inst]| *rng.pick(v);
    match m {
        Mood::Cinematic => vec![
            part(alt(rng, &[Felt, Piano, Piano]), Broken(OPEN8, 0.5), 0.0, 0.7, -3.5),
            part(alt(rng, &[Harp, Celesta]), Arp(RUN8, 0.5), 0.36, 0.9, -11.0),
            part(Strings, Held, 0.1, 1.0, -5.5),
            part(LowStrings, Bass(LONGBASS), 0.18, 1.0, -5.0),
            part(Sub, Drone, 0.0, 1.0, -11.0),
            part(Spiccato, Arp(DRIVE, 0.25), 0.52, 1.0, -6.0),
            part(alt(rng, &[Piano, Flute]), Tune, 0.22, 0.52, -1.0),
            part(Solo, Tune, 0.4, 0.74, 0.0),
            part(HighStrings, Tune, 0.66, 1.0, 0.0),
            part(Brass, Answer, 0.7, 1.0, -4.0),
            part(Choir, Held, 0.84, 1.0, -8.0),
            part(LowBrass, Comp("X_______x_______"), 0.84, 1.0, -7.0),
            Part { wide: 1.1, ..part(Taiko, Beat(["X...............", "X.......x..x....", "X..x..x.X..x..xx"], "X..x..x.X.xxXxXX"), 0.55, 1.0, -7.0) },
            part(Timpani, Beat(["", "", "X..............."], "........oooxxxXX"), 0.72, 1.0, -11.0),
            part(Crash, Mark, 0.6, 1.0, -17.0),
        ],
        Mood::Emotional => vec![
            part(alt(rng, &[Piano, Felt]), Broken(OPEN8, 0.5), 0.0, 1.0, -4.0),
            part(Strings, Held, 0.32, 1.0, -7.0),
            part(alt(rng, &[Glass, Pad]), Held, 0.0, 0.5, -11.0),
            part(LowStrings, Bass(LONGBASS), 0.42, 1.0, -7.0),
            part(Piano, Tune, 0.12, 1.0, 0.0),
            part(alt(rng, &[Solo, Flute]), Answer, 0.45, 0.86, -5.0),
            part(HighStrings, Tune, 0.72, 1.0, -3.0),
            part(Sub, Drone, 0.5, 1.0, -12.0),
            part(alt(rng, &[Harp, Celesta]), Arp(RUN8, 0.5), 0.6, 1.0, -13.0),
            part(KickSoft, Beat(["X.......x.......", "X.......x.......", "X.......x..x...."], "X.......x......."), 0.6, 1.0, -13.0),
            part(Brush, Beat(["....x.......x...", "....x.......x...", "..o.x.o...o.x.o."], "....x...x...x..."), 0.6, 1.0, -21.0),
            part(Crash, Mark, 0.8, 1.0, -22.0),
        ],
        Mood::Uplifting => {
            let lead = alt(rng, &[Piano, Lead, Piano]);
            vec![
                part(alt(rng, &[Muted, Nylon]), Arp(RUN8, 0.5), 0.0, 1.0, -6.0),
                part(Piano, Comp("X_____x___x_____"), 0.4, 1.0, -5.0),
                part(Pad, Held, 0.0, 1.0, -9.0),
                part(Strings, Held, 0.55, 1.0, -7.0),
                part(SynthBass, Bass(POPBASS), 0.38, 1.0, -4.0),
                part(lead, Tune, 0.3, 1.0, 0.0),
                part(alt(rng, &[Glock, Celesta]), Tune, 0.8, 1.0, -8.0),
                part(HighStrings, Answer, 0.78, 1.0, -5.0),
                part(Kick, Beat(["X...............", "X.......x.x.....", "X...X...X...X..."], "X...X...X.x.X..."), 0.45, 1.0, -6.0),
                part(Clap, Beat(["....x.......x...", "....X.......X...", "....X.......X..."], "....X...x..xX.xx"), 0.5, 1.0, -13.0),
                part(Snare, Beat(["", "", "....X.......X..o"], "....X..oo.xxXxXX"), 0.74, 1.0, -11.0),
                part(Hat, Beat(["", "x.o.x.o.x.o.x.o.", "xoxoxoxoxoxoxoxo"], "x.x.x.x.x.x.x..."), 0.55, 1.0, -22.0),
                part(Shaker, Beat(["x.o.x.o.x.o.x.o.", "xoXoxoXoxoXoxoXo", "xoXoxoXoxoXoxoXo"], "xoXoxoXoxoXoxoXo"), 0.38, 1.0, -23.0),
                part(Tambourine, Beat(["", "", "....x.......x..."], "....x.......x.x."), 0.8, 1.0, -21.0),
                part(Tom, Beat(["", "", ""], "........x.x.xxX."), 0.6, 1.0, -13.0),
                part(Crash, Mark, 0.6, 1.0, -17.0),
            ]
        }
        Mood::Tense => vec![
            part(Pulse, Arp(DRIVE, 0.25), 0.3, 1.0, -4.0),
            part(Sub, Drone, 0.0, 1.0, -7.0),
            part(alt(rng, &[Tremolo, Glass]), Held, 0.0, 1.0, -6.5),
            part(LowStrings, Bass(&["r_______________", "r_____r_________", "r_______a_______"]), 0.25, 1.0, -4.0),
            part(Spiccato, Arp(&["0.0.1.0.0.0.2.1.", "0010001000100012"], 0.25), 0.55, 1.0, -5.0),
            part(alt(rng, &[Felt, Celesta]), Tune, 0.0, 0.62, -1.0),
            part(Solo, Tune, 0.48, 1.0, -1.0),
            part(LowBrass, Comp("X_____________x_"), 0.76, 1.0, -5.0),
            part(Thump, Beat(["X..x............", "X..x....X..x....", "X..x..x.X..x..x."], "X..x..x.X..x..xx"), 0.0, 1.0, -8.0),
            part(alt(rng, &[Woodblock, Rim]), Beat(["x...x...x...x...", "x...x...x...x...", "x.o.x.o.x.o.x.o."], "x.x.x.x.x.x.xxxx"), 0.2, 1.0, -21.0),
            part(Hat, Beat(["", "oooooooooooooooo", "xoooxoooxoooxooo"], "xoxoxoxoxxxxxxxx"), 0.5, 1.0, -25.0),
            part(Taiko, Beat(["", "X...............", "X..x..x.X......."], "X..x..x.xxxxXXXX"), 0.64, 1.0, -8.0),
            part(Crash, Mark, 0.7, 1.0, -20.0),
        ],
        Mood::Calm => vec![
            part(
                alt(rng, &[Nylon, Felt, Kalimba, Harp]),
                Broken(if rng.chance(0.5) { OPEN8 } else { OPEN4 }, if rng.chance(0.5) { 0.5 } else { 1.0 }),
                0.0,
                1.0,
                -3.5,
            ),
            part(alt(rng, &[Pad, Glass]), Held, 0.0, 1.0, -8.0),
            part(Strings, Held, 0.42, 1.0, -9.0),
            part(alt(rng, &[Felt, Vibes, Flute]), Tune, 0.18, 1.0, 0.0),
            part(alt(rng, &[Vibes, Celesta]), Answer, 0.46, 1.0, -8.0),
            part(Sub, Bass(LONGBASS), 0.3, 1.0, -8.0),
            part(Shaker, Beat(["", "x...o...x...o...", "x.o.x.o.x.o.x.o."], "x...o...x...o..."), 0.5, 1.0, -27.0),
            part(KickSoft, Beat(["", "X...............", "X.......x......."], "X..............."), 0.52, 1.0, -15.0),
        ],
        Mood::Electronic => vec![
            part(Pluck, Arp(RUN16, 0.25), 0.0, 1.0, -4.0),
            part(Pad, Held, 0.0, 0.8, -7.0),
            part(Super, Comp(if rng.chance(0.5) { "X__X__X__X__X_X_" } else { "X_____X_____X___" }), 0.7, 1.0, -3.0),
            part(SynthBass, Bass(&["..r_..r_..r_..r_", "..rr..rr..rr..ro", "r..r..r.r..r..a."]), 0.42, 1.0, -3.0),
            part(Sub, Drone, 0.0, 0.42, -10.0),
            part(alt(rng, &[Lead, Pluck]), Tune, 0.42, 1.0, 0.0),
            part(Glass, Held, 0.0, 0.45, -11.0),
            part(Kick, Beat(["X...X...X...X...", "X...X...X...X...", "X...X...X...X..."], "X...X...X...X.x."), 0.5, 1.0, -4.0),
            part(Clap, Beat(["....X.......X...", "....X.......X...", "....X.......X..o"], "....X...X...XxXX"), 0.54, 1.0, -11.0),
            part(HatOpen, Beat(["", "..x...x...x...x.", "..X...X...X...X."], "..x...x...x....."), 0.6, 1.0, -21.0),
            part(Hat, Beat(["x.o.x.o.x.o.x.o.", "xoxoxoxoxoxoxoxo", "xoxoxoxoxoxoxoxo"], "xoxoxoxoxxxxxxxx"), 0.4, 1.0, -24.0),
            part(Shaker, Beat(["", "", "xoXoxoXoxoXoxoXo"], "xoXoxoXoxoXoxoXo"), 0.8, 1.0, -26.0),
            part(Snare, Beat(["", "", ""], "o.o.o.o.xxxxXXXX"), 0.5, 1.0, -14.0),
            part(Crash, Mark, 0.6, 1.0, -17.0),
        ],
        Mood::LoFi => vec![
            part(EPiano, Comp(if rng.chance(0.5) { "X_____x_________" } else { "X_________x__x__" }), 0.0, 1.0, -2.5),
            part(alt(rng, &[Nylon, Vibes]), Arp(&["0.2.1.3.", "..1.2.3.", "0..2..1."], 0.5), 0.5, 1.0, -10.0),
            part(Pad, Held, 0.0, 1.0, -14.0),
            part(Upright, Bass(&["r_____r___f___a_", "r_______r_f___a_", "r_____f_o_____a_"]), 0.35, 1.0, -4.0),
            part(alt(rng, &[Vibes, Felt, Nylon]), Tune, 0.38, 1.0, -1.0),
            part(alt(rng, &[Flute, Kalimba]), Answer, 0.7, 1.0, -9.0),
            part(KickDusty, Beat(["X.........x.....", "X.....x...x.....", "X..x......x..x.."], "X.....x...x....."), 0.4, 1.0, -7.0),
            part(SnareDusty, Beat(["....x.......x...", "....X..-....X...", "....X..-.-..X..-"], "....X..-....X.-x"), 0.4, 1.0, -11.0),
            part(Hat, Beat(["x.o.x.o.x.o.x.o.", "x.o.x.oox.o.x.o.", "x.oox.o.x.oox.oo"], "x.o.x.o.x.o....."), 0.4, 1.0, -23.0),
            part(Rim, Beat(["", "", "..........-....."], "..............x."), 0.6, 1.0, -21.0),
        ],
        Mood::Trailer => vec![
            part(Spiccato, Arp(DRIVE, 0.25), 0.4, 1.0, -4.0),
            part(Felt, Broken(OPEN4, 1.0), 0.0, 0.46, -2.0),
            part(Sub, Drone, 0.0, 1.0, -8.0),
            part(Strings, Held, 0.12, 1.0, -6.0),
            part(Tremolo, Held, 0.6, 0.88, -9.0),
            part(LowStrings, Bass(&["r___r_r_r___r_r_", "r_______r_______"]), 0.32, 1.0, -4.0),
            part(Brass, Tune, 0.62, 1.0, 0.0),
            part(HighStrings, Tune, 0.7, 1.0, -2.0),
            part(Solo, Tune, 0.2, 0.64, 0.0),
            part(LowBrass, Comp("X_____X_____X___"), 0.7, 1.0, -3.0),
            part(Choir, Held, 0.76, 1.0, -5.0),
            Part { wide: 1.2, ..part(Taiko, Beat(["X.......x.......", "X..x..x.X..x..x.", "X.xxX.xxX.xxXxXx"], "X.xxX.xxXxxxXXXX"), 0.42, 1.0, -4.0) },
            part(SnareBig, Beat(["", "....X.......X...", "....X.......X..x"], "....X...xxxxXXXX"), 0.72, 1.0, -9.0),
            part(Timpani, Beat(["X...............", "X.......x.......", "X.......x......."], "X.......xxxxXXXX"), 0.6, 1.0, -11.0),
            part(Hat, Beat(["", "", "xoooxoooxoooxooo"], "xoooxoooxxxxxxxx"), 0.7, 1.0, -26.0),
            part(Crash, Mark, 0.55, 1.0, -15.0),
        ],
        Mood::Corporate => vec![
            part(alt(rng, &[Muted, Marimba]), Arp(RUN8, 0.5), 0.0, 1.0, -4.0),
            part(Piano, Comp("X_______x_____x_"), 0.3, 1.0, -5.0),
            part(alt(rng, &[Nylon, Pluck]), Arp(&["0.2.1.2.0.2.1.3.", "0..2..1.0..2..3."], 0.25), 0.5, 1.0, -10.0),
            part(Pad, Held, 0.0, 1.0, -9.0),
            part(Strings, Held, 0.6, 1.0, -9.0),
            part(SynthBass, Bass(POPBASS), 0.42, 1.0, -5.0),
            part(alt(rng, &[Piano, Glock, Kalimba]), Tune, 0.34, 1.0, -1.0),
            part(HighStrings, Answer, 0.76, 1.0, -7.0),
            part(Kick, Beat(["X.......X.......", "X.......X.x.....", "X...X...X...X..."], "X.......X.x.x..."), 0.46, 1.0, -8.0),
            part(Snap, Beat(["....X.......X...", "....X.......X...", "....x.......x..."], "....X.......X.x."), 0.42, 0.86, -16.0),
            part(Clap, Beat(["", "....x.......x...", "....X.......X..."], "....X.......X.xx"), 0.62, 1.0, -14.0),
            part(Shaker, Beat(["x.o.x.o.x.o.x.o.", "xoXoxoXoxoXoxoXo", "xoXoxoXoxoXoxoXo"], "xoXoxoXoxoXoxoXo"), 0.4, 1.0, -24.0),
            part(Hat, Beat(["", "..x...x...x...x.", "x.x.x.x.x.x.x.x."], "..x...x...x...x."), 0.62, 1.0, -24.0),
            part(Crash, Mark, 0.7, 1.0, -20.0),
        ],
        Mood::Playful => vec![
            part(Pizz, Comp("..x...x...x...x."), 0.2, 1.0, -4.0),
            part(alt(rng, &[Marimba, Kalimba]), Arp(&["0.1.2.1.", "0121.121", "2.1.0.1."], 0.5), 0.0, 1.0, -5.0),
            part(Upright, Bass(&["r___f___r___f_a_", "r___f___o___f___"]), 0.3, 1.0, -4.0),
            part(alt(rng, &[Whistle, Glock, Marimba]), Tune, 0.36, 1.0, 0.0),
            part(alt(rng, &[Celesta, Glock]), Tune, 0.8, 1.0, -8.0),
            part(alt(rng, &[Flute, Pizz]), Answer, 0.66, 1.0, -6.0),
            part(Strings, Held, 0.72, 1.0, -11.0),
            part(KickSoft, Beat(["X.......X.......", "X.......X.......", "X.....x.X......."], "X.......X...X..."), 0.4, 1.0, -9.0),
            part(alt(rng, &[Snap, Clap]), Beat(["....X.......X...", "....X.......X...", "....X.......X.x."], "....X.......XX.."), 0.45, 1.0, -14.0),
            part(Shaker, Beat(["x.o.x.o.x.o.x.o.", "x.o.x.o.x.o.x.o.", "x.oox.oox.oox.oo"], "x.o.x.o.x.o.x.o."), 0.4, 1.0, -24.0),
            part(Woodblock, Beat(["", "......x.......x.", "..x..x....x..x.."], "........x.x.x.x."), 0.6, 1.0, -20.0),
            part(Tambourine, Beat(["", "", "....x.......x..."], "x.x.x.x.x.x.x..."), 0.8, 1.0, -22.0),
            part(Crash, Mark, 0.8, 1.0, -22.0),
        ],
    }
}

/// Bars, tempo and the time of the last chord.
struct Clock {
    meter: usize,
    bars: usize,
    spb: f64,
    /// Beats over which the end slows, and by how much.
    slow: (f64, f64),
    swing: (f64, f64),
}

impl Clock {
    fn plan(spec: &MusicSpec, seconds: f64, st: &Style, rng: &mut Rng) -> Clock {
        let meter = if rng.chance(st.waltz) { 3 } else { 4 };
        let mut clock = Clock { meter, bars: 0, spb: 0.5, slow: (0.0, 0.0), swing: if meter == 3 && st.swing.1 == 0.5 { (0.0, 0.5) } else { st.swing } };
        let m = meter as f64;
        if let Some(bpm) = spec.bpm.filter(|b| b.is_finite()) {
            // A given tempo is kept exactly, so the last chord rings for what is left.
            clock.spb = 60.0 / bpm.clamp(30.0, 300.0);
            let bar = clock.spb * m;
            let least = (seconds * 0.3).min(1.8);
            clock.bars = ((seconds - least) / bar).floor().max(0.0) as usize;
            return clock;
        }
        let want = lerp(st.bpm.0, st.bpm.1, rng.f());
        let mut best = (f64::MAX, 0, 60.0 / want);
        let stretch = if seconds > 25.0 { st.slow_end * m / 2.0 } else { 0.0 };
        for bars in 1..=2000 {
            let beats = bars as f64 * m + stretch;
            for tail in [0.9, 1.15, 1.45, 1.8] {
                // The tail is a share of a bar at the wanted tempo.
                let tail = (tail * m * 60.0 / want).min(seconds * 0.45).clamp(0.4, 6.5);
                let bpm = beats * 60.0 / (seconds - tail);
                let odd = match bars % 8 {
                    0 => 0.0,
                    4 => 0.012,
                    2 | 6 => 0.035,
                    _ => 0.06,
                };
                let out = (st.bpm.0 * 0.97 - bpm).max(bpm - st.bpm.1 * 1.03).max(0.0) / want;
                let cost = (bpm / want).ln().abs() * 0.35 + odd + out * 6.0 + if tail < 2.0 { 0.03 } else { 0.0 };
                if cost < best.0 {
                    best = (cost, bars, 60.0 / bpm);
                }
            }
            if bars as f64 * m * 60.0 / want > seconds * 1.3 {
                break;
            }
        }
        // Too short for even one bar at a sane tempo: only the last chord is left.
        if best.2 < 60.0 / (st.bpm.1 * 1.35) {
            clock.spb = 60.0 / want;
            return clock;
        }
        clock.bars = best.1;
        clock.spb = best.2;
        clock.slow = if stretch > 0.0 { (m, st.slow_end) } else { (0.0, 0.0) };
        clock
    }

    fn beats(&self) -> f64 {
        (self.bars * self.meter) as f64
    }

    /// Seconds of an even beat position.
    fn even(&self, beat: f64) -> f64 {
        let (len, k) = self.slow;
        let x = (beat - (self.beats() - len)).max(0.0);
        let more = if len == 0.0 {
            0.0
        } else if x <= len {
            k * x * x / (2.0 * len)
        } else {
            k * len / 2.0 + k * (x - len)
        };
        (beat + more) * self.spb
    }

    /// Seconds of a position with swing.
    fn time(&self, beat: f64) -> f64 {
        let (late, step) = self.swing;
        if late == 0.0 {
            return self.even(beat);
        }
        let pair = step * 2.0;
        let (n, x) = ((beat / pair).floor(), beat.rem_euclid(pair) / step);
        let y = if x < 1.0 { x * (1.0 + late) } else { 1.0 + late + (x - 1.0) * (1.0 - late) };
        self.even((n + y / 2.0) * pair)
    }
}

fn sample(curve: &[(f64, f64)], x: f64) -> f64 {
    let i = curve.partition_point(|p| p.0 <= x);
    if i == 0 {
        return curve[0].1;
    }
    if i == curve.len() {
        return curve[i - 1].1;
    }
    let (a, b) = (curve[i - 1], curve[i]);
    lerp(a.1, b.1, (x - a.0) / (b.0 - a.0))
}

/// Mean energy between two points of the piece.
fn energy(spec: &MusicSpec, st: &Style, x0: f64, x1: f64, rounds: usize) -> f64 {
    let at = |x: f64| {
        if !spec.energy.is_empty() {
            let i = ((x * spec.energy.len() as f64) as usize).min(spec.energy.len() - 1);
            let v = spec.energy[i] as f64;
            return if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
        }
        // Long pieces go round more than once, each time a little higher.
        let r = (x * rounds as f64).min(rounds as f64 - 1e-9);
        let (n, inner) = (r.floor(), r.fract());
        let last = n as usize + 1 == rounds;
        let e = sample(st.curve, if last { inner } else { inner * 0.9 });
        let e = if n > 0.0 { e.max(sample(st.curve, 0.0) + 0.14) } else { e };
        if last { e } else { e * lerp(0.84, 0.95, n / rounds as f64) }
    };
    (0..16).map(|i| at(lerp(x0, x1, (i as f64 + 0.5) / 16.0))).sum::<f64>() / 16.0
}

/// Bars at which the wanted energy jumps, with both ends of the piece. Empty when it never does.
fn steps(energy: &[f32], bars: usize) -> Vec<usize> {
    if energy.is_empty() || bars < 4 {
        return vec![];
    }
    let n = energy.len() as f64;
    let at = |x: f64| energy[((x * n) as usize).min(energy.len() - 1)].clamp(0.0, 1.0) as f64;
    let level: Vec<f64> = (0..bars).map(|b| (0..8).map(|i| at((b as f64 + (i as f64 + 0.5) / 8.0) / bars as f64)).sum::<f64>() / 8.0).collect();
    let mut jumps: Vec<(f64, usize)> =
        (2..bars - 1).map(|b| ((level[b] + level[b + 1] - level[b - 1] - level[b - 2]).abs() / 2.0, b)).filter(|j| j.0 > 0.15).collect();
    jumps.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out = vec![0, bars];
    for (_, b) in jumps {
        if out.iter().all(|o| o.abs_diff(b) >= 2) {
            out.push(b);
        }
    }
    out.sort();
    if out.len() == 2 { vec![] } else { out }
}

fn form(spec: &MusicSpec, st: &Style, clock: &Clock) -> Vec<Block> {
    let bars = clock.bars;
    let unit = if bars >= 40 {
        8
    } else if bars >= 8 {
        4
    } else {
        bars.max(1)
    };
    let mut cuts = vec![];
    let mut bar = 0;
    // A given energy curve decides where parts change.
    let steps = steps(&spec.energy, bars);
    for to in steps.iter().skip(1) {
        while to - bar > unit + unit / 2 {
            cuts.push((bar, unit));
            bar += unit;
        }
        cuts.push((bar, to - bar));
        bar = *to;
    }
    let odd = (bars - bar) % unit;
    // Odd bars go to the start, where they pass for an introduction. A single one joins its neighbour.
    if odd > 0 {
        let first = if odd == 1 { odd + unit } else { odd };
        cuts.push((0, first));
        bar = first;
    }
    while bar < bars {
        cuts.push((bar, unit.min(bars - bar)));
        bar += unit;
    }
    let rounds = (bars as f64 * clock.meter as f64 * clock.spb / 95.0).round().max(1.0) as usize;
    let mut out: Vec<Block> = cuts
        .iter()
        .map(|(b, n)| Block {
            bar: *b,
            bars: *n,
            energy: energy(spec, st, *b as f64 / bars as f64, (b + n) as f64 / bars as f64, rounds),
            role: Role::Theme,
            turn: 0,
        })
        .collect();
    let count = out.len();
    let round = |b: &Block| if spec.energy.is_empty() { ((b.bar as f64 + b.bars as f64 / 2.0) / bars as f64 * rounds as f64) as usize } else { 0 };
    let tops: Vec<f64> = (0..=rounds).map(|r| out.iter().filter(|b| round(b) == r).map(|b| b.energy).fold(0.0, f64::max)).collect();
    // Every round has its own high point, also in quiet music. A given energy curve has to reach one on its own.
    let peaks: Vec<bool> = out
        .iter()
        .map(|b| {
            let top = tops[round(b)];
            count > 1 && if b.energy >= 0.66 { b.energy >= top - 0.13 } else { spec.energy.is_empty() && b.energy >= 0.48 && b.energy >= top - 0.07 }
        })
        .collect();
    for i in 0..count {
        let e = out[i].energy;
        let role = if count > 1 && i == 0 && e < 0.8 {
            Role::Intro
        } else if peaks[i] {
            Role::Peak
        } else if i > 0 && out[i - 1].role == Role::Peak && e < out[i - 1].energy * 0.78 {
            Role::Break
        } else if i > 0 && peaks.get(i + 1) == Some(&true) {
            Role::Build
        } else {
            Role::Theme
        };
        out[i].turn = out[..i].iter().filter(|b| b.role == role).count();
        out[i].role = role;
    }
    out
}

/// Chords for the whole piece, ending with home.
fn harmony(blocks: &[Block], st: &Style, clock: &Clock, rng: &mut Rng) -> Vec<Chord> {
    let scale = if st.minor { &MINOR } else { &MAJOR };
    let m = clock.meter as f64;
    let (a, a2, b, c) = (rng.below(st.theme.len()), rng.below(st.theme.len()), rng.below(st.peak.len()), rng.below(st.quiet.len()));
    let mut out: Vec<Chord> = vec![];
    for (i, k) in blocks.iter().enumerate() {
        let last = i + 1 == blocks.len();
        for bar in 0..k.bars {
            let half = bar / 4;
            // From the third time round, the second half of a theme takes another road.
            let line = match k.role {
                Role::Intro | Role::Build => st.theme[a],
                Role::Theme if k.turn % 3 == 2 || (k.turn > 0 && half == 1) => st.theme[a2],
                Role::Theme => st.theme[a],
                Role::Peak => st.peak[if half == 1 && k.turn % 2 == 1 { (b + 1) % st.peak.len() } else { b }],
                Role::Break => st.quiet[(c + k.turn) % st.quiet.len()],
            };
            let words: Vec<&str> = line.split(' ').collect();
            // Short odd blocks take the end of the line, so they still lead onward.
            let short = k.bars < 4;
            let mut word = words[if short { (4 - k.bars + bar) % 4 } else { bar % 4 }];
            if last && bar + 1 == k.bars {
                word = st.lead;
            }
            let split: Vec<&str> = word.split(',').collect();
            let start = (k.bar + bar) as f64 * m;
            // A split bar changes on the third beat, also in three.
            let first = if split.len() > 1 { 2.0 } else { m };
            for (j, w) in split.iter().enumerate() {
                let mut ch = numeral(w, scale);
                (ch.at, ch.len) = if j == 0 { (start, first) } else { (start + first, m - first) };
                out.push(ch);
            }
        }
    }
    let mut home = numeral(st.home, scale);
    (home.at, home.len) = (clock.beats(), 1000.0);
    out.push(home);
    out
}

fn chord_at(chords: &[Chord], beat: f64) -> &Chord {
    &chords[chords.partition_point(|c| c.at <= beat + 1e-6).max(1) - 1]
}

/// The closest good spacing of a chord to the one before it.
fn voicing(c: &Chord, key: i32, before: &[i32], range: (i32, i32), voices: usize) -> Vec<i32> {
    if range.0 < 45 {
        // Low down only open fifths and octaves stay clear.
        let root = fit(key + c.bass + 24, range);
        let fifth = if c.tones.contains(&(root + 7 - key).rem_euclid(12)) { root + 7 } else { root + 12 };
        let mut v = vec![root, fifth, root + 12];
        v.dedup();
        return v;
    }
    let all: Vec<i32> = (range.0..=range.1).filter(|p| c.tones.contains(&(p - key).rem_euclid(12))).collect();
    let centre = (range.0 + range.1) as f64 / 2.0;
    let n = voices.min(all.len());
    let mut best = (f64::MAX, vec![]);
    let mut pick: Vec<usize> = (0..n).collect();
    while n > 0 {
        let v: Vec<i32> = pick.iter().map(|i| all[*i]).collect();
        let mut cost = (v.iter().sum::<i32>() as f64 / n as f64 - centre).abs() * 0.25;
        for (i, t) in c.tones.iter().enumerate() {
            if !v.iter().any(|p| (p - key).rem_euclid(12) == *t) {
                // The bass has the root, and the fifth is hardly missed.
                cost += [1.5, 9.0, if c.tones.len() > 3 { 1.0 } else { 3.0 }, 6.0, 3.0][i.min(4)];
            }
        }
        for w in v.windows(2) {
            let gap = w[1] - w[0];
            cost += if gap == 1 {
                4.0
            } else if gap < 3 && w[0] < 58 {
                3.0
            } else if gap > 9 {
                2.0
            } else {
                0.0
            };
        }
        if before.len() == n {
            cost += v.iter().zip(before).map(|(a, b)| (a - b).abs() as f64).sum::<f64>() * 0.8;
            cost += ((v[n - 1] - before[n - 1]).abs() as f64 - 4.0).max(0.0);
        }
        if cost < best.0 {
            best = (cost, v);
        }
        // Next combination.
        let Some(i) = (0..n).rev().find(|i| pick[*i] < all.len() - n + i) else { break };
        pick[i] += 1;
        for j in i + 1..n {
            pick[j] = pick[j - 1] + 1;
        }
    }
    best.1
}

/// A short musical idea: when notes fall, and how they move by scale steps.
#[derive(Clone, Debug)]
struct Cell {
    rhythm: Vec<(f64, f64)>,
    steps: Vec<i32>,
}

fn cell(cells: Cells, not: Option<&Cell>, rng: &mut Rng) -> Cell {
    let mut rhythm = rng.pick(cells).to_vec();
    for _ in 0..4 {
        if not.is_some_and(|c| c.rhythm == rhythm) {
            rhythm = rng.pick(cells).to_vec();
        }
    }
    let mut at: i32 = 0;
    let mut steps = vec![0];
    for _ in 1..rhythm.len() {
        let size = match rng.below(20) {
            0..=10 => 1,
            11..=14 => 2,
            15 | 16 => 0,
            17 | 18 => 3,
            _ => 4,
        };
        // Lean back toward the first note, the further the more.
        let up = rng.chance(0.55 - 0.13 * at as f64);
        at += if up { size } else { -size };
        steps.push(at);
    }
    Cell { rhythm, steps }
}

struct Themes {
    a: [Cell; 3],
    b: [Cell; 3],
    rise: f64,
}

/// Pitch of a scale step under a chord. Step 0 is the tonic.
fn step_pitch(c: &Chord, key: i32, step: i32) -> i32 {
    key + c.scale[step.rem_euclid(7) as usize] + 12 * step.div_euclid(7)
}

fn is_chord_step(c: &Chord, step: i32) -> bool {
    c.tones.contains(&c.scale[step.rem_euclid(7) as usize])
}

fn snap_step(c: &Chord, step: i32, up: bool) -> i32 {
    for d in 0..5 {
        for s in if up { [step + d, step - d] } else { [step - d, step + d] } {
            if is_chord_step(c, s) {
                return s;
            }
        }
    }
    step
}

/// One tune over a block, in steps from a tonic near the middle of the range.
fn tune(k: &Block, chords: &[Chord], th: &Themes, clock: &Clock, last: bool, rng: &mut Rng) -> Vec<(f64, f64, i32, f64)> {
    let m = clock.meter as f64;
    let cells = if k.role == Role::Peak { &th.b } else { &th.a };
    let mut out: Vec<(f64, f64, i32, f64)> = vec![];
    let mut before: i32 = if k.role == Role::Peak { 4 } else { 2 };
    for bar in 0..k.bars {
        let start = (k.bar + bar) as f64 * m;
        let in_phrase = bar % 4;
        let closing = in_phrase == 3 || bar + 1 == k.bars;
        let c = chord_at(chords, start);
        let whole = (bar as f64 + 0.5) / k.bars as f64;
        // The line climbs to two thirds of the way and comes down.
        let arch = if whole < 0.66 { smooth(whole / 0.66) } else { smooth((1.0 - whole) / 0.34) };
        let want = (if k.role == Role::Peak { 4.0 } else { 1.0 }) + th.rise * arch;
        let first = (before - 5..=before + 5)
            .filter(|s| is_chord_step(c, *s))
            .min_by(|x, y| {
                let cost = |s: i32| (s as f64 - want).abs() * 0.6 + (s - before).abs() as f64 * 0.45 + if s == before { 0.7 } else { 0.0 };
                cost(*x).total_cmp(&cost(*y))
            })
            .unwrap_or(before);
        if closing {
            // Rest on a note of the chord: home at the end of a pair of phrases, open in the middle.
            let ends = bar % 8 == 7 || bar + 1 == k.bars;
            let goal = if ends && !last { [0, 2, 4] } else { [4, 1, 6] };
            let c2 = chord_at(chords, start + 1.0);
            let aim = (before - 4..=before + 4)
                .filter(|s| is_chord_step(c2, *s))
                .min_by_key(|s| (s - before).abs() * 2 + if goal.contains(&s.rem_euclid(7)) { 0 } else { 3 })
                .unwrap_or(first);
            let lead_in = if aim >= before { aim - 1 } else { aim + 1 };
            if m > 3.0 && rng.chance(0.6) {
                out.push((start, 0.5, before, 0.7));
                out.push((start + 0.5, 0.5, lead_in, 0.66));
                out.push((start + 1.0, m - 1.5, aim, 0.78));
            } else {
                out.push((start, 1.0, snap_step(c, lead_in, aim < before), 0.72));
                out.push((start + 1.0, m - 1.25, aim, 0.76));
            }
            before = aim;
            continue;
        }
        let idea = match (k.role, in_phrase) {
            (Role::Build, _) => &cells[0],
            (_, 0) => &cells[0],
            (_, 1) => &cells[1],
            _ if bar >= 4 => &cells[2],
            _ => &cells[0],
        };
        let mut prev = first;
        for (i, ((at, len), step)) in idea.rhythm.iter().zip(&idea.steps).enumerate() {
            let t = start + at;
            let c = chord_at(chords, t);
            let mut s = first + step;
            let strong = at.fract() == 0.0 && (*at as i32) % 2 == 0;
            if strong || *len >= 1.4 {
                s = snap_step(c, s, *step >= 0);
            }
            if i > 0 && (s - prev).abs() > 5 {
                s = prev + (s - prev).signum() * 3;
                s = snap_step(c, s, true);
            }
            let accent = if *at == 0.0 {
                0.86
            } else if strong {
                0.78
            } else {
                0.68
            };
            out.push((t, *len, s, accent + 0.08 * arch));
            prev = s;
        }
        before = prev;
    }
    if k.turn > 0 {
        vary(&mut out, chords, k.turn, rng);
    }
    out
}

/// Small changes when a tune comes back.
fn vary(t: &mut Vec<(f64, f64, i32, f64)>, chords: &[Chord], turn: usize, rng: &mut Rng) {
    let mut out = vec![];
    for (i, n) in t.iter().enumerate() {
        let next = t.get(i + 1).map(|x| x.2);
        if n.1 >= 1.5 && rng.chance(0.3 + 0.08 * turn.min(4) as f64) {
            // Turn a long note into a held one with a step on the way out.
            let step = if next.is_some_and(|x| x > n.2) { 1 } else { -1 };
            let tail = if n.1 >= 2.0 { 0.5 } else { 0.25 };
            out.push((n.0, n.1 - tail * 2.0, n.2, n.3));
            out.push((n.0 + n.1 - tail * 2.0, tail, n.2 + step, n.3 * 0.86));
            out.push((n.0 + n.1 - tail, tail, n.2, n.3 * 0.86));
        } else if n.1 == 1.0 && rng.chance(0.18) {
            let c = chord_at(chords, n.0 + 0.5);
            out.push((n.0, 0.5, n.2, n.3));
            out.push((n.0 + 0.5, 0.5, snap_step(c, n.2 + 2, true), n.3 * 0.88));
        } else if n.1 <= 0.5 && n.0.fract() != 0.0 && rng.chance(0.14) {
            // Leave it out and let the last note ring.
            if let Some(l) = out.last_mut() {
                let l: &mut (f64, f64, i32, f64) = l;
                l.1 = n.0 + n.1 - l.0;
            }
        } else {
            out.push(*n);
        }
    }
    *t = out;
}

fn level_of(c: char) -> Option<f64> {
    match c {
        'X' => Some(1.0),
        'x' => Some(0.82),
        'o' => Some(0.6),
        '-' => Some(0.36),
        _ => None,
    }
}

/// Which octave puts a line of steps best into a range.
fn octave_for(line: &[(f64, f64, i32, f64)], chords: &[Chord], key: i32, range: (i32, i32)) -> i32 {
    if line.is_empty() {
        return 0;
    }
    let mean = line.iter().map(|n| step_pitch(chord_at(chords, n.0), key, n.2)).sum::<i32>() as f64 / line.len() as f64;
    (((range.0 + range.1) as f64 / 2.0 - mean) / 12.0).round() as i32 * 12
}

fn fit(mut p: i32, range: (i32, i32)) -> i32 {
    while p < range.0 {
        p += 12;
    }
    while p > range.1 && p - 12 >= range.0 {
        p -= 12;
    }
    p
}

/// Keeps ringing instruments down until the harmony moves.
fn rings(i: Inst) -> bool {
    matches!(i, Piano | Felt | Harp | Kalimba | Vibes | Celesta | Glock | Nylon)
}

pub fn make(spec: &MusicSpec, rate: u32) -> Music {
    let seconds = if spec.seconds.is_finite() { spec.seconds.clamp(1.0, 1800.0) } else { 60.0 };
    let (score, music) = write(spec, seconds);
    let samples = mix::render(&score, rate);
    Music { samples: samples.into_flattened(), ..music }
}

/// Everything but the sound.
pub fn write(spec: &MusicSpec, seconds: f64) -> (Score, Music) {
    let st = style(spec.mood);
    let mut rng = Rng::new(spec.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ spec.mood as u64 * 7919);
    let clock = Clock::plan(spec, seconds, &st, &mut rng.fork(1));
    let blocks = form(spec, &st, &clock);
    let key = spec.key.map(|k| k as i32 % 12).unwrap_or_else(|| *rng.pick(&[0, 2, 3, 4, 5, 7, 9, 10]));
    let chords = harmony(&blocks, &st, &clock, &mut rng.fork(2));
    let m = clock.meter as f64;
    let end = clock.beats();

    let cells = if clock.meter == 3 { WALTZ } else { st.cells };
    let mut tr = rng.fork(3);
    let three = |rng: &mut Rng| {
        let a = cell(cells, None, rng);
        let b = cell(cells, Some(&a), rng);
        let mut c = a.clone();
        // The third idea starts like the first and ends another way.
        let n = c.steps.len();
        c.steps[n - 1] += if rng.chance(0.5) { 1 } else { -1 };
        [a, b, c]
    };
    let themes = Themes { a: three(&mut tr), b: three(&mut tr), rise: tr.range(2.2, 4.6) };
    let lines: Vec<_> =
        blocks.iter().enumerate().map(|(i, k)| tune(k, &chords, &themes, &clock, i + 1 == blocks.len(), &mut rng.fork(100 + i as u64))).collect();

    let glow = |k: &Block, beat: f64| {
        // Builds grow inside the block.
        let x = (beat - k.bar as f64 * m) / (k.bars as f64 * m);
        if k.role == Role::Build { (k.energy + 0.22 * x).min(1.0) } else { k.energy }
    };
    let parts = band(spec.mood, &mut rng.fork(4));
    let mut tracks = vec![];
    let mut kicks = vec![];
    for (pi, p) in parts.iter().enumerate() {
        let mut r = rng.fork(1000 + pi as u64);
        let mut notes: Vec<Note> = vec![];
        let mut hand: Vec<i32> = vec![];
        let choice = r.below(8);
        for (bi, k) in blocks.iter().enumerate() {
            let e = k.energy;
            let on = e >= p.lo && (e < p.hi || p.hi >= 1.0);
            let drum = p.inst.is_drum();
            if !on || (drum && k.role == Role::Break && e < 0.62) {
                // Keep a little pulse going into the next part.
                if !(drum && matches!(p.play, Play::Mark)) {
                    continue;
                }
            }
            // Parts join one after another through the introduction.
            let late = if k.role == Role::Intro && k.bars >= 4 && pi > 0 && !matches!(p.play, Play::Held | Play::Drone) { k.bars / 2 } else { 0 };
            let from = (k.bar + late) as f64 * m;
            let to = (k.bar + k.bars) as f64 * m;
            let arrives = bi == 0 || k.role == Role::Peak && blocks[bi - 1].role != Role::Peak || e > blocks[bi - 1].energy + 0.16;
            // The last bar before a peak empties out, so the arrival has room.
            let gap = k.role == Role::Build && blocks.get(bi + 1).is_some_and(|n| n.role == Role::Peak);
            let v = |beat: f64| 0.46 + 0.46 * glow(k, beat);
            match p.play {
                Play::Held => {
                    for c in chords.iter().filter(|c| c.at >= from - 1e-6 && c.at < to - 1e-6) {
                        hand = voicing(c, key, &hand, p.range, 4);
                        for (i, q) in hand.iter().enumerate() {
                            notes.push(Note { t: c.at, d: c.len.min(to - c.at), p: *q as f64, v: v(c.at) * if i + 1 == hand.len() { 1.0 } else { 0.92 } });
                        }
                    }
                }
                Play::Drone => {
                    let mut c = from;
                    while c < to - 1e-6 {
                        let ch = chord_at(&chords, c);
                        let d = (ch.at + ch.len - c).min(to - c);
                        notes.push(Note { t: c, d: d * 0.98, p: fit(key + ch.bass + 24, (26, 40)) as f64, v: 0.8 });
                        c = ch.at + ch.len;
                    }
                }
                Play::Comp(steps) => {
                    let steps: Vec<char> = steps.chars().collect();
                    for bar in 0..k.bars - late {
                        let start = from + bar as f64 * m;
                        let n = clock.meter * 4;
                        for s in 0..n {
                            let Some(g) = level_of(steps[s % steps.len()]) else { continue };
                            let hold = (s + 1..n).take_while(|j| steps[j % steps.len()] == '_').count() + 1;
                            let t = start + s as f64 * 0.25;
                            let c = chord_at(&chords, t);
                            let next = voicing(c, key, &hand, p.range, 4);
                            hand = next;
                            let d = (hold as f64 * 0.25).min(c.at + c.len - t);
                            let short = matches!(p.inst, Pizz | Muted);
                            for (i, q) in hand.iter().enumerate() {
                                // Fingers never land at quite the same time.
                                let roll = if matches!(p.inst, Piano | Felt | EPiano | Nylon) { i as f64 * 0.008 } else { 0.0 };
                                notes.push(Note { t: t + roll, d: if short { 0.3 } else { d * 0.96 }, p: *q as f64, v: v(t) * g * r.range(0.93, 1.0) });
                            }
                        }
                    }
                }
                Play::Arp(shapes, step) | Play::Broken(shapes, step) => {
                    let broken = matches!(p.play, Play::Broken(..));
                    let main: Vec<char> = shapes[choice % shapes.len()].chars().collect();
                    let other: Vec<char> = shapes[(choice + 1) % shapes.len()].chars().collect();
                    let per_bar = (m / step).round() as usize;
                    for bar in 0..k.bars - late {
                        let start = from + bar as f64 * m;
                        let shape = if (bar % 4 == 3) != (k.turn % 2 == 1 && bar % 2 == 1) { &other } else { &main };
                        for s in 0..per_bar {
                            let Some(i) = shape[s % shape.len()].to_digit(10) else { continue };
                            let t = start + s as f64 * step;
                            let c = chord_at(&chords, t);
                            let q = if broken {
                                // Root, fifth, octave, tenth, then up through the chord.
                                let root = fit(key + c.bass + 36, (40, 51));
                                let up: Vec<i32> = (root + 5..root + 40)
                                    .filter(|q| c.tones.contains(&(q - key).rem_euclid(12)) && (*q >= root + 12 || (q - root) == 7))
                                    .collect();
                                if i == 0 { root } else { up[(i as usize - 1).min(up.len() - 1)] }
                            } else {
                                let up: Vec<i32> = (p.range.0..p.range.0 + 40).filter(|q| c.tones.contains(&(q - key).rem_euclid(12))).collect();
                                up[(i as usize).min(up.len() - 1)]
                            };
                            let accent = if s == 0 {
                                1.0
                            } else if (s as f64 * step).fract() == 0.0 {
                                0.9
                            } else {
                                0.78
                            };
                            let mut d = step * 0.95;
                            if rings(p.inst) {
                                d = c.at + c.len - t;
                            }
                            if gap && bar + 1 == k.bars - late && s * 2 >= per_bar && p.inst != Pluck {
                                continue;
                            }
                            // The line swells and falls over each pair of bars.
                            let wave = 0.94 + 0.06 * (std::f64::consts::PI * ((bar % 2) as f64 + s as f64 / per_bar as f64)).sin();
                            notes.push(Note { t, d, p: q as f64, v: v(t) * accent * wave * r.range(0.92, 1.0) * if broken { 0.94 } else { 0.9 } });
                        }
                    }
                }
                Play::Bass(shapes) => {
                    let main = shapes[choice % shapes.len()];
                    let other = shapes[(choice + 1) % shapes.len()];
                    for bar in 0..k.bars - late {
                        let steps: Vec<char> = if bar % 4 == 3 { other } else { main }.chars().collect();
                        let n = clock.meter * 4;
                        let start = from + bar as f64 * m;
                        for s in 0..n {
                            let ch = steps[s % steps.len()];
                            if ch == '_' || ch == '.' {
                                continue;
                            }
                            let t = start + s as f64 * 0.25;
                            if gap && bar + 1 == k.bars - late && s >= n / 2 {
                                continue;
                            }
                            let c = chord_at(&chords, t);
                            let next = chord_at(&chords, c.at + c.len);
                            let root = fit(key + c.bass + 24, p.range);
                            let q = match ch {
                                'f' => root + 7,
                                'o' => root + 12,
                                't' => root + c.tones.get(1).map_or(4, |x| (x - c.root).rem_euclid(12)),
                                'a' => {
                                    // A step below or above the next root leads into it.
                                    let to = fit(key + next.bass + 24, p.range);
                                    if to == root {
                                        root + 12 * (root + 12 <= p.range.1 + 7) as i32
                                    } else if to > root {
                                        to - 2 + (c.scale.contains(&(to - 1 - key).rem_euclid(12))) as i32
                                    } else {
                                        to + 2 - (c.scale.contains(&(to + 1 - key).rem_euclid(12))) as i32
                                    }
                                }
                                _ => root,
                            };
                            let hold = (s + 1..n).take_while(|j| steps[j % steps.len()] == '_').count() + 1;
                            let d = (hold as f64 * 0.25 * 0.94).min(c.at + c.len - t);
                            notes.push(Note { t, d, p: q as f64, v: v(t) * if s == 0 { 1.0 } else { 0.88 } * r.range(0.95, 1.0) });
                            // Hold over a chord change with the new root.
                            let left = hold as f64 * 0.25 - (c.at + c.len - t);
                            if left > 0.2 {
                                let root = fit(key + next.bass + 24, p.range);
                                notes.push(Note { t: c.at + c.len, d: left * 0.94, p: root as f64, v: v(t) * 0.9 });
                            }
                        }
                    }
                }
                Play::Tune => {
                    // The introduction keeps the tune back unless there is hardly anything else.
                    if k.role == Role::Intro && blocks.len() > 2 || k.role == Role::Build && k.turn % 2 == 1 {
                        continue;
                    }
                    let line = &lines[bi];
                    let up = octave_for(line, &chords, key, p.range);
                    for (t, d, s, g) in line {
                        let q = fit(step_pitch(chord_at(&chords, *t), key, *s) + up, (p.range.0 - 5, p.range.1 + 4));
                        let d = if rings(p.inst) { d * 1.05 } else { d * 0.97 };
                        notes.push(Note { t: *t, d, p: q as f64, v: v(*t) * g * r.range(0.95, 1.03) * 1.12 });
                        // A sixth or third below fills out loud passages on the piano.
                        if p.inst == Piano && e > 0.8 && d >= 1.0 {
                            let c = chord_at(&chords, *t);
                            if let Some(s2) = (s - 5..=s - 2).rev().find(|x| is_chord_step(c, *x)) {
                                notes.push(Note { t: *t + 0.006, d, p: (step_pitch(c, key, s2) + up) as f64, v: v(*t) * g * 0.9 });
                            }
                        }
                    }
                }
                Play::Answer => {
                    // Slow notes that move by step against the tune.
                    let mut now = hand.first().copied().unwrap_or((p.range.0 + p.range.1) / 2);
                    let mut t = from;
                    while t < to - 1e-6 {
                        let c = chord_at(&chords, t);
                        let d = if clock.meter == 3 {
                            3.0
                        } else if e > 0.75 && r.chance(0.5) {
                            2.0
                        } else {
                            m
                        }
                        .min(c.at + c.len - t)
                        .max(1.0);
                        let above = lines[bi].iter().rev().find(|n| n.0 <= t + 1e-6).map_or(0, |n| c.scale[n.2.rem_euclid(7) as usize]);
                        let q = (p.range.0..=p.range.1)
                            .filter(|q| c.tones.contains(&(q - key).rem_euclid(12)))
                            .min_by_key(|q| {
                                ((q - now).abs() * 2 - 3).abs()
                                    + if (q - key).rem_euclid(12) == above { 5 } else { 0 }
                                    + ((q * 2 - p.range.0 - p.range.1).abs() / 6)
                            })
                            .unwrap_or(now);
                        notes.push(Note { t, d: d * 0.96, p: q as f64, v: v(t) * 0.94 });
                        now = q;
                        t += d;
                    }
                    hand = vec![now];
                }
                Play::Beat(tiers, fill) => {
                    let span = ((e - p.lo) / (p.hi - p.lo).max(0.01) * 3.0).floor().clamp(0.0, 2.0) as usize;
                    let n = clock.meter * 4;
                    for bar in 0..k.bars - late {
                        let closing = bar + 1 == k.bars - late && k.bars >= 4;
                        let text = if closing { fill } else { tiers[span] };
                        let steps: Vec<char> = text.chars().collect();
                        if steps.is_empty() {
                            continue;
                        }
                        let start = from + bar as f64 * m;
                        for s in 0..n {
                            // In three, a fill keeps its end and a groove its start.
                            let j = if closing && n < 16 { s + 16 - n } else { s };
                            let mut g = level_of(steps[j % steps.len()]);
                            // Now and then a light extra hit, or a light one left out.
                            if !closing && bar % 2 == 1 {
                                if g.is_none() && s % 4 != 0 && r.chance(0.035) {
                                    g = Some(0.42);
                                } else if g.is_some_and(|x| x < 0.7) && r.chance(0.07) {
                                    g = None;
                                }
                            }
                            let Some(g) = g else { continue };
                            let t = start + s as f64 * 0.25;
                            let grow = if closing { 0.8 + 0.2 * s as f64 / n as f64 } else { 1.0 };
                            let pitch = match p.inst {
                                Taiko => [41.0, 45.0, 38.0][if g >= 1.0 { 2 } else { r.below(2) }],
                                Tom => 52.0 - 9.0 * s as f64 / n as f64,
                                Timpani => fit(key + chord_at(&chords, t).bass + 36, p.range) as f64,
                                Woodblock => {
                                    if s % 8 < 4 {
                                        84.0
                                    } else {
                                        80.0
                                    }
                                }
                                _ => 60.0,
                            };
                            notes.push(Note { t, d: 0.2, p: pitch, v: (0.62 + 0.38 * glow(k, t)) * g * grow * r.range(0.93, 1.02) });
                        }
                    }
                }
                Play::Mark => {
                    if on && arrives && bi > 0 {
                        notes.push(Note { t: k.bar as f64 * m, d: 1.0, p: 60.0, v: 0.6 + 0.4 * e });
                    }
                }
            }
        }
        // Everyone who was playing meets on the last chord.
        let lately = notes.iter().any(|n| n.t > end - m * 2.5) || end == 0.0;
        let close = blocks.last().map_or(0.6, |b| b.energy);
        if lately {
            let c = &chords[chords.len() - 1];
            let hold = (seconds - clock.time(end)) / clock.spb;
            let g = 0.46 + 0.4 * close;
            let mut say = |p: f64, v: f64, delay: f64| notes.push(Note { t: end + delay, d: (hold * 0.8).max(1.0), p, v });
            match p.play {
                Play::Held | Play::Comp(_) => {
                    for (i, q) in voicing(c, key, &hand, p.range, 4).iter().enumerate() {
                        say(*q as f64, g, i as f64 * 0.02);
                    }
                }
                Play::Broken(..) | Play::Arp(..) if rings(p.inst) || end == 0.0 => {
                    let root = fit(key + c.bass + 36, (40, 51));
                    let up: Vec<i32> = (root + 7..root + 40).filter(|q| c.tones.contains(&(q - key).rem_euclid(12))).collect();
                    say(root as f64, g, 0.0);
                    for (i, q) in up.iter().take(5).enumerate() {
                        say(*q as f64, g * 0.92, 0.12 * (i + 1) as f64);
                    }
                }
                Play::Arp(..) => {
                    let q = (p.range.0..p.range.0 + 12).find(|q| (q - key).rem_euclid(12) == c.root).unwrap_or(p.range.0);
                    say(q as f64, g, 0.0);
                }
                Play::Bass(_) | Play::Drone => say(fit(key + c.bass + 24, if matches!(p.play, Play::Drone) { (26, 40) } else { p.range }) as f64, g, 0.0),
                Play::Tune => {
                    let line = lines.last();
                    let near = line.and_then(|l| l.last()).map_or(2, |n| n.2);
                    let up = line.map_or(60, |l| octave_for(l, &chords, key, p.range));
                    let s = [near.div_euclid(7) * 7, near.div_euclid(7) * 7 + 7, near.div_euclid(7) * 7 + 2]
                        .into_iter()
                        .min_by_key(|s| (s - near).abs())
                        .unwrap_or(0);
                    say(fit(step_pitch(c, key, s) + up, (p.range.0 - 5, p.range.1 + 4)) as f64, g * 1.05, 0.0);
                }
                Play::Answer => {
                    let now = hand.first().copied().unwrap_or(p.range.0);
                    if let Some(q) = (p.range.0..=p.range.1).filter(|q| c.tones.contains(&(q - key).rem_euclid(12))).min_by_key(|q| (q - now).abs()) {
                        say(q as f64, g, 0.0);
                    }
                }
                Play::Beat(..) if matches!(p.inst, Kick | KickSoft | KickDusty | Taiko | Timpani | Thump | Tom | Clap | Snare | SnareBig) => {
                    let q = if p.inst == Timpani {
                        fit(key + c.bass + 36, p.range) as f64
                    } else if p.inst == Taiko {
                        38.0
                    } else {
                        45.0
                    };
                    say(q, 0.6 + 0.4 * close, 0.0);
                }
                _ => {}
            }
        }
        if matches!(p.play, Play::Mark) && close > 0.6 {
            notes.push(Note { t: end, d: 1.0, p: 60.0, v: 0.6 + 0.4 * close });
        }
        if notes.is_empty() {
            continue;
        }
        notes.sort_by(|a, b| a.t.total_cmp(&b.t));
        // To seconds, with the small unevenness of hands.
        let (loose, lead) = (p.inst.looseness(), p.inst.lead());
        let mut sway = 0.0;
        for n in notes.iter_mut() {
            let (a, b) = (clock.time(n.t), clock.time(n.t + n.d));
            sway = sway * 0.7 + r.bell(loose * 0.7);
            let first = n.t < 1e-6;
            n.t = (a + if first { 0.0 } else { sway - lead }).max(0.0);
            n.d = (b - a).max(0.03);
        }
        if matches!(p.inst, Kick | KickDusty | Taiko) {
            kicks.extend(notes.iter().map(|n| n.t));
        }
        tracks.push(Track { part: *p, notes });
    }
    kicks.sort_by(f64::total_cmp);

    let mut extras = vec![];
    for (i, k) in blocks.iter().enumerate().skip(1) {
        if k.role != Role::Peak || blocks[i - 1].role == Role::Peak {
            continue;
        }
        let at = clock.time(k.bar as f64 * m);
        let len = (clock.spb * m * if blocks[i - 1].bars >= 8 { 4.0 } else { 2.0 }).min(at);
        let (rise, hit): (&[(&str, f64)], &[(&str, f64)]) = match spec.mood {
            Mood::Cinematic => (&[("riser-cymbal", -17.0)], &[("impact-deep", -9.0)]),
            Mood::Trailer => (&[("riser-tension", -15.0), ("riser-cymbal", -15.0)], &[("hit-trailer", -6.0)]),
            Mood::Tense => (&[("riser-tension", -18.0)], &[("boom-low", -9.0)]),
            Mood::Electronic => (&[("riser-noise", -17.0), ("riser-synth", -20.0)], &[("sub-drop", -13.0)]),
            Mood::Uplifting => (&[("riser-noise", -21.0)], &[]),
            Mood::Emotional | Mood::Corporate => (&[("riser-cymbal", -23.0)], &[]),
            _ => (&[], &[]),
        };
        if len > 1.0 {
            extras.extend(rise.iter().map(|(s, l)| Extra { sound: s, at, seconds: if *s == "riser-cymbal" { len.min(3.0) } else { len }, level: *l }));
        }
        extras.extend(hit.iter().map(|(s, l)| Extra { sound: s, at, seconds: 0.0, level: *l }));
    }
    if matches!(spec.mood, Mood::Trailer | Mood::Tense) && end > 0.0 {
        extras.push(Extra { sound: "hit-trailer", at: clock.time(end), seconds: 0.0, level: -7.0 });
    }
    if spec.mood == Mood::LoFi {
        extras.push(Extra { sound: "vinyl-crackle", at: 0.0, seconds, level: -25.0 });
    }

    let mut line = vec![];
    for k in &blocks {
        let (a, b) = (k.bar as f64 * m, (k.bar + k.bars) as f64 * m);
        line.push((clock.time(a), k.energy));
        line.push((clock.time(b) - 0.25, glow(k, b)));
    }
    line.push((clock.time(end), blocks.last().map_or(0.5, |b| b.energy)));

    let total = (seconds / clock.spb).ceil() as usize + 2;
    let beats: Vec<f64> = (0..total).map(|b| clock.even(b as f64)).take_while(|t| *t < seconds - 1e-6).collect();
    let downbeats = beats.iter().copied().step_by(clock.meter).collect();
    let mut sections: Vec<(f64, String)> = vec![];
    for (i, k) in blocks.iter().enumerate() {
        let closing = i + 1 == blocks.len() && blocks.len() > 2 && k.role != Role::Peak;
        let name = match k.role {
            _ if closing => "Ending",
            Role::Intro => "Intro",
            Role::Theme => {
                if matches!(spec.mood, Mood::Uplifting | Mood::Corporate | Mood::LoFi | Mood::Playful | Mood::Electronic) {
                    "Verse"
                } else {
                    "Theme"
                }
            }
            Role::Build if spec.mood == Mood::LoFi => "Verse",
            Role::Build => "Build",
            Role::Peak => match spec.mood {
                Mood::Electronic => "Drop",
                Mood::Cinematic | Mood::Trailer | Mood::Tense | Mood::Emotional => "Climax",
                _ => "Chorus",
            },
            Role::Break => "Breakdown",
        };
        if sections.last().is_none_or(|s| s.1 != name) {
            sections.push((clock.even(k.bar as f64 * m), name.into()));
        }
    }
    if sections.last().is_none_or(|s| s.1 != "Ending") {
        sections.push((clock.even(end), "Ending".into()));
    }
    let score = Score { mood: spec.mood, seconds, spb: clock.spb, tracks, extras, kicks, energy: line, last_chord: clock.time(end), seed: rng.next() };
    (score, Music { samples: vec![], bpm: 60.0 / clock.spb, beats, downbeats, sections })
}
