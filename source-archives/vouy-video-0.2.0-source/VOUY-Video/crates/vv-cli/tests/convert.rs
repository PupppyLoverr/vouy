//! Turning one kind of timeline into another at the command line.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROGRAM: &str = env!("CARGO_BIN_EXE_vouy-video-mcp");

struct Room(PathBuf);

impl Room {
    fn run(&self, args: &[&str]) -> Output {
        Command::new(PROGRAM).args(args).env("VOUY_VIDEO_HOME", self.0.join("home")).env("VOUY_VIDEO_NO_SOUND", "1").current_dir(&self.0).output().unwrap()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

const CUT: &str = "TITLE: Cut\nFCM: NON-DROP FRAME\n\n001  A001     V     C        01:00:00:00 01:00:02:00 00:00:00:00 00:00:02:00\n* FROM CLIP NAME: A001.mov\n";

#[test]
fn a_timeline_is_converted_for_one_program() {
    let room = Room(std::env::temp_dir().join(format!("vv-cli-convert-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&room.0);
    std::fs::create_dir_all(&room.0).unwrap();
    std::fs::write(room.0.join("cut.edl"), CUT).unwrap();
    let ok = |args: &[&str]| {
        let o = room.run(args);
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    ok(&["convert", "cut.edl", "plain.fcpxml"]);
    ok(&["convert", "cut.edl", "any.fcpxml", "--for", "any"]);
    let same = |a: &str, b: &str| text(&room.0.join(a)) == text(&room.0.join(b));
    assert!(same("plain.fcpxml", "any.fcpxml"));
    let told = ok(&["convert", "cut.edl", "premiere.fcpxml", "--for", "premiere"]);
    assert!(told.contains("Premiere Pro may not read"), "{told}");
    ok(&["convert", "cut.edl", "final.fcpxml", "--for", "final-cut"]);
    let no = room.run(&["convert", "cut.edl", "x.fcpxml", "--for", "avid"]);
    let why = String::from_utf8_lossy(&no.stderr).into_owned();
    assert!(!no.status.success() && why.contains("resolve, final_cut or premiere"), "{why}");
    assert!(!room.0.join("x.fcpxml").exists());
}
