use std::process::Output;

use vds_doc::{Node, NodeId, Paint, Rect};

use super::*;
use crate::editor::Editor;
use crate::file::tests::TempDir;

/// Without ffmpeg these tests say so and check nothing.
fn tools() -> Option<(PathBuf, PathBuf)> {
    let ffmpeg = find_ffmpeg();
    let probe = ffmpeg.as_ref().map(|p| p.with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" })).filter(|p| p.is_file());
    if probe.is_none() {
        println!("skipped: ffmpeg and ffprobe are not installed");
    }
    ffmpeg.zip(probe)
}

/// A red box that fades in for half a second.
fn film(w: f32, h: f32) -> Film {
    let mut e = Editor::blank("t");
    let mut n = Node::rectangle(NodeId(0), Rect::new(10., 20., w, h));
    n.fills = vec![Paint::solid(Color::rgb(255, 0, 0))];
    let page = e.page();
    let id = e.insert(n, page, None).unwrap();
    e.add_preset(&[id], "Opacity", 0).unwrap();
    e.set_timeline(1000, 60, true).unwrap();
    Film::new(&e.doc, id).unwrap()
}

fn options(kind: Kind) -> Options {
    Options { kind, fps: 12, scale: 1., paper: Some(Color::WHITE) }
}

fn ran(out: Output) -> Vec<u8> {
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

fn probe(program: &Path, file: &Path) -> String {
    let show = "stream=codec_name,width,height,nb_read_frames,avg_frame_rate,color_space:stream_tags:format=duration";
    let args = ["-v", "error", "-count_frames", "-show_entries", show, "-of", "default=nw=1"];
    String::from_utf8(ran(Command::new(program).args(args).arg(file).output().unwrap())).unwrap()
}

/// The last picture of a file as RGBA.
fn last(program: &Path, file: &Path, decoder: &[&str], side: usize) -> Vec<u8> {
    let out = Command::new(program).args(["-v", "error"]).args(decoder).arg("-i").arg(file).args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"]).output();
    let all = ran(out.unwrap());
    all[all.len() - side..].to_vec()
}

fn near(a: &[u8], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 6)
}

#[test]
fn mp4_and_webm_files_play() {
    let Some((ffmpeg, ffprobe)) = tools() else { return };
    let dir = TempDir::new();
    for (kind, codec) in [(Kind::Mp4, "h264"), (Kind::Webm, "vp9")] {
        let to = dir.join(&format!("a %03d.{}", kind.ending()));
        let watch = Arc::new(Watch::default());
        let made = write(&mut film(81., 41.), &options(kind), &to, false, &watch).unwrap();
        assert_eq!((made.frames, made.width, made.height, made.bytes), (12, 82, 42, std::fs::metadata(&to).unwrap().len()));
        assert_eq!(watch.percent(), 99);
        let seen = probe(&ffprobe, &to);
        for line in [&format!("codec_name={codec}"), "width=82", "height=42", "nb_read_frames=12", "avg_frame_rate=12/1", "color_space=bt709", "duration=1.0"] {
            assert!(seen.contains(line), "{line} in {seen}");
        }
        let end = last(&ffmpeg, &to, &[], 82 * 42 * 4);
        assert!(near(&end[..4], [255, 0, 0, 255]), "{:?}", &end[..4]);
        assert!(near(&end[end.len() - 4..], [255, 0, 0, 255]), "the added edge {:?}", &end[end.len() - 4..]);
        let before = std::fs::read(&to).unwrap();
        assert!(matches!(write(&mut film(80., 40.), &options(kind), &to, false, &watch), Err(VideoError::File(FileError::Exists))));
        assert_eq!(std::fs::read(&to).unwrap(), before);
        write(&mut film(60., 40.), &options(kind), &to, true, &watch).unwrap();
        assert!(probe(&ffprobe, &to).contains("width=60"));
    }
    assert_eq!(std::fs::read_dir(&dir.path).unwrap().count(), 2, "nothing else is left");
}

#[test]
fn a_webm_file_can_be_clear() {
    let Some((ffmpeg, _)) = tools() else { return };
    let dir = TempDir::new();
    let to = dir.join("a.webm");
    let mut e = Editor::blank("t");
    let mut n = Node::ellipse(NodeId(0), Rect::new(0., 0., 80., 80.));
    n.fills = vec![Paint::solid(Color::rgb(255, 0, 0))];
    let page = e.page();
    let id = e.insert(n, page, None).unwrap();
    e.add_preset(&[id], "Opacity", 0).unwrap();
    e.set_timeline(1000, 60, true).unwrap();
    let clear = Options { paper: None, ..options(Kind::Webm) };
    write(&mut Film::new(&e.doc, id).unwrap(), &clear, &to, false, &Arc::default()).unwrap();
    let end = last(&ffmpeg, &to, &["-c:v", "libvpx-vp9"], 80 * 80 * 4);
    assert!(end[3] < 6, "the corner {:?}", &end[..4]);
    assert!(near(&end[(40 * 80 + 40) * 4..][..4], [255, 0, 0, 255]));
    let mp4 = write(&mut film(80., 40.), &Options { paper: None, ..options(Kind::Mp4) }, &dir.join("a.mp4"), false, &Arc::default());
    assert!(mp4.unwrap_err().to_string().contains("transparent"));
}

#[test]
fn too_much_is_refused_before_anything_starts() {
    let dir = TempDir::new();
    let to = dir.join("a.mp4");
    let say = |o: Options| write(&mut film(100., 40.), &o, &to, false, &Arc::default()).unwrap_err().to_string();
    let o = options(Kind::Mp4);
    assert!(say(Options { fps: 0, ..o }).contains("1 and 60") && say(Options { fps: 61, ..o }).contains("1 and 60"));
    for scale in [0., -1., f32::NAN, f32::INFINITY, 100.] {
        assert!(say(Options { scale, ..o }).contains("too large"));
    }
    let mut e = Editor::blank("t");
    let page = e.page();
    let id = e.insert(Node::rectangle(NodeId(0), Rect::new(0., 0., 1000., 10.)), page, None).unwrap();
    e.add_preset(&[id], "Opacity", 0).unwrap();
    let mut wide = Film::new(&e.doc, id).unwrap();
    assert!(write(&mut wide, &Options { scale: 5., ..o }, &to, false, &Arc::default()).unwrap_err().to_string().contains("too large"));
    e.set_timeline(120_000, 60, false).unwrap();
    let mut long = Film::new(&e.doc, id).unwrap();
    assert!(write(&mut long, &Options { fps: 60, ..o }, &to, false, &Arc::default()).unwrap_err().to_string().contains("too large"));
    assert_eq!(std::fs::read_dir(&dir.path).unwrap().count(), 0);
}

#[test]
fn an_odd_picture_repeats_its_edge() {
    let mut p = Pixmap::new(1, 1).unwrap();
    p.fill(vds_render::tiny_skia::Color::from_rgba8(255, 0, 0, 128));
    let mut out = Vec::new();
    raw(&p, None, &mut out);
    assert_eq!((out.len(), &out[..4], &out[12..]), (16, &[255, 0, 0, 128][..], &[255, 0, 0, 128][..]));
    raw(&p, Some(Color::WHITE), &mut out);
    assert_eq!((out.len(), &out[..4]), (16, &[255, 127, 127, 255][..]));
}

#[test]
fn only_whole_paths_are_searched() {
    let dir = TempDir::new();
    assert_eq!(find_in([PathBuf::from("."), PathBuf::new(), dir.path.clone()].into_iter()), None);
    let program = dir.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });
    std::fs::write(&program, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(find_in([dir.path.clone()].into_iter()), None, "it can not be run");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(find_in([PathBuf::from("relative"), dir.path.clone()].into_iter()), Some(program));
}

#[test]
fn ffmpeg_reads_the_pipe_and_nothing_else() {
    let all = arguments(&options(Kind::Mp4), "libx264", (2, 2), Path::new("/x/-y.tmp"));
    let all: Vec<&str> = all.iter().map(|a| a.to_str().unwrap()).collect();
    let input = all.iter().position(|a| *a == "-i").unwrap();
    assert_eq!(all[input + 1], "pipe:0");
    assert_eq!(all.iter().filter(|a| **a == "-i").count(), 1);
    let whitelist = all.iter().position(|a| *a == "-protocol_whitelist").unwrap();
    assert!(whitelist < input && all[whitelist + 1] == "pipe");
    assert!(all.last().unwrap().starts_with("file:"));
}

/// Stand-ins for ffmpeg that go wrong. `$rest` runs when it should make a video.
#[cfg(unix)]
fn stand_in(dir: &TempDir, encoders: &str, rest: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let program = dir.join(&format!("program {}", NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&program, format!("#!/bin/sh\nif [ \"$2\" = -encoders ]; then echo ' V....D {encoders} x'; exit 0; fi\n{rest}\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    program
}

#[cfg(unix)]
#[test]
fn what_goes_wrong_leaves_no_file() {
    let (dir, out) = (TempDir::new(), TempDir::new());
    let to = out.join("a.mp4");
    let go = |program: &Path, watch: &Arc<Watch>| write_with(program, &mut film(400., 400.), &options(Kind::Mp4), &to, true, watch);
    let watch = Arc::new(Watch::default());
    let e = go(&stand_in(&dir, "libvpx-vp9", ""), &watch).unwrap_err().to_string();
    assert!(e.contains("can not make mp4") && e.contains("nstall"), "{e}");
    std::fs::write(&to, "old").unwrap();
    let e = go(&stand_in(&dir, "libx264", "echo first >&2; echo 'no room' >&2; exit 1"), &watch).unwrap_err().to_string();
    assert_eq!(e, "ffmpeg could not make the video. no room");
    let e = go(&stand_in(&dir, "libx264", "cat > /dev/null"), &watch).unwrap_err().to_string();
    assert!(e.contains("no reason"), "{e}");
    assert!(go(&dir.join("none"), &watch).unwrap_err().to_string().contains("started"));
    // It reads nothing, so the pipe is full when the export is cancelled.
    let stop = watch.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        stop.cancel();
    });
    let began = Instant::now();
    assert!(matches!(go(&stand_in(&dir, "libx264", "exec sleep 60"), &watch), Err(VideoError::Cancelled)));
    assert!(began.elapsed() < Duration::from_secs(20));
    thread.join().unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"old");
    assert_eq!(std::fs::read_dir(&out.path).unwrap().count(), 1);
}
