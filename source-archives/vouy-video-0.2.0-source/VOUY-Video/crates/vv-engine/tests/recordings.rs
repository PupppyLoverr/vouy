//! Films made before the timecode of a recording was read, and files written for one other editor.

mod common;

use common::{Film, Room, film, square, until};
use std::path::Path;
use std::process::Command as Program;
use std::sync::Arc;
use vv_core::{Project, persist};
use vv_engine::interchange::{Format, Target};

fn card(path: &Path) {
    let done = Program::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=320x180:d=0.4:r=25", "-c:v", "mjpeg"])
        .args(["-metadata", "creation_time=2026-03-14T09:26:53Z", "-metadata:s:v", "reel_name=A001C002", "-timecode", "10:11:12:13"])
        .arg(path)
        .status()
        .expect("this test needs the ffmpeg program");
    assert!(done.success());
}

/// A project file as an older version wrote it: nobody had read the timecode.
fn old_project(room: &Room, name: &str, files: &[&Path]) -> std::path::PathBuf {
    room.create(320, 180, 25);
    for f in files {
        let m = room.import(f);
        room.place(m, 0, 0.0, 0.3);
    }
    let mut p: Project = (*room.session.project()).clone();
    for m in &mut p.media {
        let m = Arc::make_mut(m);
        (m.info.start, m.info.recorded, m.info.reel) = (None, None, None);
    }
    let to = room.dir.join(name);
    persist::save(&p, &to).unwrap();
    to
}

#[test]
fn an_older_film_learns_the_timecode_of_its_files() {
    let room = Room::new();
    let (with, without) = (room.dir.join("card.mov"), room.dir.join("plain.mp4"));
    card(&with);
    film(&without, &Film { width: 160, height: 90, fps: 25, frames: 10, keys: 1.0, sound: false }, 0.0, |_| square(160, 90, [40.0, 40.0], [0.0; 2]));
    let old = old_project(&room, "old.vvproj", &[&with, &without]);
    room.session.open(&old).unwrap();
    until("the timecode", 10, || room.session.project().media[0].info.start.is_some());
    let info = room.session.project().media[0].info.clone();
    assert_eq!(info.start.unwrap().text(info.rate), "10:11:12:13");
    assert_eq!((info.recorded.as_deref(), info.reel.as_deref()), (Some("2026-03-14T09:26:53Z"), Some("A001C002")));
    assert_eq!(room.session.history(), (vec![], vec![]), "nothing to undo");
    assert!(room.session.is_dirty(), "something new was learnt, so it wants to be saved");
    room.session.save(None).unwrap();

    // Opened again there is nothing new.
    room.session.open(&old).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(!room.session.is_dirty());
    assert!(room.session.project().media[0].info.start.is_some());

    // A film whose files say nothing stays as it was saved, and so does one whose files are not there.
    let plain = old_project(&room, "plain.vvproj", &[&without]);
    room.session.open(&plain).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(!room.session.is_dirty());
    let gone = old_project(&room, "gone.vvproj", &[&with]);
    std::fs::remove_file(&with).unwrap();
    room.session.open(&gone).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(!room.session.is_dirty() && room.session.project().media[0].info.start.is_none());
}

#[test]
fn a_timeline_is_written_for_one_program() {
    let room = Room::new();
    let with = room.dir.join("card.mov");
    card(&with);
    room.create(320, 180, 24);
    let m = room.import(&with);
    room.place(m, 0, 0.0, 0.3);
    let s = room.session.project().active_sequence;
    let write = |target: Option<Target>| {
        let to = room.dir.join("cut.fcpxml");
        let r = match target {
            Some(t) => room.session.export_timeline_for(Format::Fcpxml, t, s, &to),
            None => room.session.export_timeline(Format::Fcpxml, s, &to),
        };
        (std::fs::read_to_string(&to).unwrap(), r.unwrap())
    };
    let (plain, any) = (write(None), write(Some(Target::Any)));
    assert_eq!(plain.0, any.0);
    let premiere = write(Some(Target::Premiere)).1;
    assert!(premiere.changed.iter().any(|c| c.contains("Premiere Pro may not read")), "{premiere:?}");
    assert!(room.session.export_timeline_for(Format::Fcpxml, Target::Resolve, 999, &room.dir.join("no.fcpxml")).is_err());
}
