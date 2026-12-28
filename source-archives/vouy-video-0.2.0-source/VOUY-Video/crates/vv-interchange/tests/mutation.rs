//! Damaged files must give an error or a valid project, and never a panic.

mod common;
use common::*;
use std::path::Path;
use vv_core::*;
use vv_interchange::{Format, export, import, import_edl, read_caption_style, read_captions};

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// VOUY_ROUNDS=20 tries twenty times as many, for a longer search by hand.
fn rounds(n: usize) -> usize {
    n * std::env::var("VOUY_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1)
}

const NUMBERS: [&str; 16] = [
    "0",
    "-1",
    "1",
    "99999999999999999999",
    "-9223372036854775808",
    "1/0",
    "0/0",
    "1e308",
    "NaN",
    "inf",
    "2147483647",
    "0.0000001",
    "",
    "-0.5",
    "1001/30000s",
    "3000000000",
];

/// Swaps numbers, cuts, repeats and moves pieces, and flips bytes.
fn damage(text: &str, dice: &mut Dice) -> String {
    let mut b = text.as_bytes().to_vec();
    for _ in 0..1 + dice.roll(4) {
        if b.is_empty() {
            break;
        }
        let at = dice.roll(b.len());
        match dice.roll(9) {
            0..=3 => {
                let Some(from) = b[at..].iter().position(u8::is_ascii_digit).map(|i| i + at) else { continue };
                let to = b[from..].iter().position(|c| !c.is_ascii_digit()).map_or(b.len(), |i| i + from);
                b.splice(from..to, NUMBERS[dice.roll(NUMBERS.len())].bytes());
            }
            4 => {
                let end = (at + 1 + dice.roll(200)).min(b.len());
                b.drain(at..end);
            }
            5 => {
                let piece = b[at..(at + 1 + dice.roll(400)).min(b.len())].to_vec();
                let to = dice.roll(b.len());
                b.splice(to..to, piece);
            }
            // A whole line goes or comes twice, which keeps the file well formed more often.
            6 | 7 => {
                let from = b[..at].iter().rposition(|c| *c == b'\n').map_or(0, |i| i + 1);
                let to = b[at..].iter().position(|c| *c == b'\n').map_or(b.len(), |i| i + at + 1);
                if dice.roll(2) == 0 {
                    b.drain(from..to);
                } else {
                    let line = b[from..to].to_vec();
                    b.splice(from..from, line);
                }
            }
            _ => b[at] = [b'<', b'>', b'"', b'&', b'/', b'}', b'0', b' ', 0xff][dice.roll(9)],
        }
    }
    String::from_utf8_lossy(&b).into_owned()
}

fn fixtures() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect();
    v.sort();
    v
}

#[test]
fn damaged_timelines_never_panic() {
    let mut files = fixtures();
    for f in Format::ALL {
        for (name, p) in [("simple", simple(Rate::new(30000, 1001))), ("rich", rich(Rate::new(24000, 1001)))] {
            files.push((format!("{name} {f:?}"), export(f, &p, p.active_sequence).unwrap().0));
        }
    }
    let mut read = 0;
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    for (name, text) in &files {
        for round in 0..rounds(200) {
            let bad = damage(text, &mut dice);
            let r = if name.ends_with("edl") && round % 2 == 0 {
                import_edl(&bad, Path::new("/x/y.edl"), Some(RATES[round % 6]))
            } else {
                import(&bad, Path::new("/x/y"))
            };
            match r {
                Ok((p, _)) => {
                    let faults = query::problems(&p);
                    assert!(faults.is_empty(), "{name}, round {round}: {faults:?}\n{bad}");
                    read += 1;
                }
                Err(e) => assert!(e.to_string().ends_with(['.', '>']) || e.to_string().len() > 20, "{e}"),
            }
        }
    }
    assert!(read > files.len() * 20, "only {read} damaged files were still readable");
}

#[test]
fn damaged_captions_never_panic() {
    let srt = "1\n00:00:01,000 --> 00:00:02,500\nHello <i>there</i>\n\n2\n00:00:02,500 --> 00:00:04,000 X1:40 X2:600\n{\\an8}Two\nlines\n";
    let vtt = "WEBVTT - Title\n\nSTYLE\n::cue { color: red }\n\nid\n00:01.000 --> 00:02.500 line:10% align:start\n<v Ana>Hello <00:01.500>there</v>\n\nNOTE x\n\n00:00:02.500 --> 00:00:04.000\nTwo &amp; three\n";
    let ass = "[Script Info]\nPlayResX: 1920\nPlayResY: 1080\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,60,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,3,1,2,10,10,40,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.50,Default,,0,0,0,,{\\k50}Hello {\\k100}there\\NAgain, and more\n";
    let mut dice = Dice(42);
    for (ext, text) in [("srt", srt), ("vtt", vtt), ("ass", ass), ("txt", srt)] {
        for round in 0..rounds(1500) {
            let bad = damage(text, &mut dice);
            let rate = RATES[round % 6];
            if let Ok(lines) = read_captions(&bad, ext, rate) {
                assert!(lines.iter().all(|l| l.start >= 0 && l.duration > 0), "{ext}: {bad}");
            }
            let _ = read_caption_style(&bad, ext, 1080);
        }
    }
}
