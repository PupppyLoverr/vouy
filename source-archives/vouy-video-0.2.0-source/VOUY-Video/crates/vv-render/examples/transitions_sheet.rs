//! Draws every transition at several points in time, to check them by eye. Needs `ffmpeg` on the path for reading and writing pictures.
//!
//! `cargo run --release -p vv-render --example transitions_sheet -- first.jpg second.jpg out-folder [kind,kind]`
//! `... -- --time first.jpg second.jpg [kind,kind]` measures speed at 1920x1080 instead.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;
use vv_core::ParamMap;
use vv_core::registry::{self, TRANSITIONS};
use vv_frame::Frame;
use vv_render::Params;
use vv_render::transitions::{self, TransitionContext};

const TIMES: [f32; 7] = [0.08, 0.22, 0.36, 0.5, 0.64, 0.78, 0.92];

fn load(path: &str, w: usize, h: usize) -> Frame {
    let scale = format!("scale={w}:{h}:force_original_aspect_ratio=increase:flags=area,crop={w}:{h}");
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i", path, "-frames:v", "1", "-vf", &scale, "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .expect("ffmpeg is needed");
    assert_eq!(out.stdout.len(), w * h * 4, "could not read {path}: {}", String::from_utf8_lossy(&out.stderr));
    Frame::from_rgba8(w, h, &out.stdout)
}

fn save(f: &Frame, path: &Path) {
    let size = format!("{}x{}", f.width(), f.height());
    let mut p = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", "-"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg is needed");
    p.stdin.take().unwrap().write_all(&f.to_rgba8()).unwrap();
    p.wait().unwrap();
}

fn paste(sheet: &mut Frame, f: &Frame, x: usize, y: usize) {
    let w = sheet.width();
    for (i, row) in f.pixels().chunks_exact(f.width()).enumerate() {
        for (o, p) in sheet.pixels_mut()[(y + i) * w + x..][..f.width()].iter_mut().zip(row) {
            let k = 1.0 - p[3];
            *o = [p[0] + o[0] * k, p[1] + o[1] * k, p[2] + o[2] * k, 1.0];
        }
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let timing = args.first().is_some_and(|a| a == "--time");
    if timing {
        args.remove(0);
    }
    let (w, h) = (1920, 1080);
    let (from, to) = (load(&args[0], w, h), load(&args[1], w, h));
    let rest = if timing { 2 } else { 3 };
    let pick: Vec<&str> = args.get(rest).map(|k| k.split(',').collect()).unwrap_or_default();
    let kinds: Vec<&str> =
        TRANSITIONS.iter().map(|d| d.kind).filter(|k| *k != "crossfade" && (pick.is_empty() || pick.iter().any(|p| k.starts_with(p)))).collect();
    // Extra settings as key=value after the kinds.
    let mut map = ParamMap::new();
    for a in args.iter().skip(rest + 1) {
        let (k, v) = a.split_once('=').expect("settings look like key=value");
        let value = serde_json::from_str(v).unwrap_or_else(|_| serde_json::Value::String(v.into()));
        map.insert(k.into(), vv_core::value::Param { value: serde_json::from_value(value).unwrap(), keys: vec![], expr: None, from: 0 });
    }
    let run = |kind: &str, t: f32, draft: bool| {
        let params = Params::new(registry::transition(kind).unwrap(), &map, 0.0, 30.0);
        let cx = TransitionContext { params, scale: h as f32 / 1080.0, fps: 30.0, duration: 15.0, seed: 7, draft };
        transitions::apply(kind, &from, &to, t, &cx)
    };
    if timing {
        for kind in kinds {
            let mut line = format!("{kind:20}");
            for draft in [false, true] {
                for t in [0.1, 0.3, 0.5, 0.75] {
                    let best = (0..4)
                        .map(|_| {
                            let s = Instant::now();
                            std::hint::black_box(run(kind, t, draft));
                            s.elapsed().as_secs_f64() * 1000.0
                        })
                        .fold(f64::MAX, f64::min);
                    line += &format!("{best:7.1}");
                }
                line += "  |";
            }
            println!("{line}");
        }
        return;
    }
    let out = Path::new(&args[2]);
    std::fs::create_dir_all(out).unwrap();
    let (tw, th, gap) = (384, 216, 6);
    for (page, group) in kinds.chunks(6).enumerate() {
        let mut sheet = Frame::filled(TIMES.len() * (tw + gap) + gap, group.len() * (th + gap) + gap, [0.35, 0.1, 0.35, 1.0]);
        for (row, kind) in group.iter().enumerate() {
            for (col, t) in TIMES.iter().enumerate() {
                let f = run(kind, *t, false).resized(tw, th);
                paste(&mut sheet, &f, gap + col * (tw + gap), gap + row * (th + gap));
            }
        }
        let path = out.join(format!("sheet-{}.png", page + 1));
        save(&sheet, &path);
        println!("{}: {}", path.display(), group.join(", "));
    }
    if kinds.len() == 1 {
        for t in TIMES {
            save(&run(kinds[0], t, false), &out.join(format!("{}-{:03}.png", kinds[0], (t * 100.0) as i32)));
        }
    }
}
