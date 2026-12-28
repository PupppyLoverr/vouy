//! The program is killed at chance moments while an agent works. Whatever film is opened afterwards, the copy of the
//! unsaved work or the saved file, "Since" lists every change of the agent that is in it.

use std::path::{Path, PathBuf};
use std::process::{Command as Program, Stdio};
use std::sync::Arc;
use std::time::Duration;
use vv_core::control::{Asks, Part, Verdict};
use vv_core::{Command, Id, MediaInfo, Placement, Project};
use vv_engine::{Folders, NewProject, Session};

const SCOUT: &str = "Scout";
/// The agent puts its clips from here on, one for each change.
const FROM: i64 = 1000;

fn session(home: &Path) -> Arc<Session> {
    // SAFETY: every test of this program sets the same value.
    unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
    let s = Session::new(Folders::inside(home));
    s.set_auto_analyse(false);
    s
}

fn place(media: Id, start: i64) -> Command {
    Command::AddMediaClip { media, video_track: None, audio_track: None, start, src_in: 0.0, src_out: Some(1.0), placement: Placement::Overwrite }
}

fn chance(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

/// Not a test of its own: the program that gets killed.
#[test]
fn the_program_that_is_killed() {
    let Some(dir) = std::env::var_os("VV_KILLED").map(PathBuf::from) else { return };
    let mut seed: u64 = std::env::var("VV_SEED").unwrap().parse().unwrap();
    let s = session(&dir.join("home"));
    s.set_person_present(true);
    s.create(NewProject { name: "Film".into(), ..Default::default() });
    let info = MediaInfo { duration: 60.0, width: 1920, height: 1080, has_video: true, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": "a.mp4", "path": "/media/a.mp4", "kind": "video", "info": info });
    let m = s.apply("user", Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
    s.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    s.save(Some(&dir.join("film.vvproj"))).unwrap();
    std::fs::write(dir.join("ready"), "").unwrap();
    for i in 0.. {
        s.apply(SCOUT, place(m, FROM + i * 40)).unwrap();
        match chance(&mut seed) % 6 {
            0 => drop(s.save(None).unwrap()),
            1..=3 => s.keep_unsaved().unwrap(),
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(chance(&mut seed) % 4));
    }
}

fn made(p: &Project) -> Vec<(i64, i64)> {
    p.active().tracks.iter().flat_map(|t| &t.clips).filter(|c| c.start >= FROM).map(|c| (c.start, c.end())).collect()
}

/// Every clip of the agent is in the list, and nothing is listed that is not in the film.
fn told(s: &Session, what: &str) -> usize {
    let film = made(&s.project());
    let since: Vec<_> = s.control_view().since.and_then(|j| s.since(j)).into_iter().collect();
    let listed: Vec<(i64, i64)> = since.iter().flat_map(|x| &x.changes).filter(|c| c.verdict != Verdict::Undone).flat_map(|c| c.ranges.clone()).collect();
    let covered = |a: i64, b: i64| listed.iter().any(|r| r.0 <= a && b <= r.1);
    let missing = film.iter().filter(|(a, b)| !covered(*a, *b)).count();
    assert_eq!(missing, 0, "{what}: {missing} of {} clips of the agent are not in Since", film.len());
    let changes = since.iter().map(|x| x.changes.len()).sum::<usize>();
    assert_eq!(changes, film.len(), "{what}: Since lists changes that this film does not have");
    film.len()
}

#[test]
fn since_lists_what_the_ai_did_after_the_program_was_killed_at_any_moment() {
    let rounds: u64 = std::env::var("VV_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(24);
    let (mut from_copy, mut from_file) = (0, 0);
    let mut faults = vec![];
    for round in 0..rounds {
        let mut seed = 0x9e37_79b9_7f4a_7c15 ^ (round + 1).wrapping_mul(0x2545_f491_4f6c_dd1d);
        let dir = std::env::temp_dir().join(format!("vv-killed-{}-{round}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = Program::new(std::env::current_exe().unwrap())
            .args(["--exact", "the_program_that_is_killed"])
            .env("VV_KILLED", &dir)
            .env("VV_SEED", chance(&mut seed).to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let began = std::time::Instant::now();
        while !dir.join("ready").exists() {
            assert!(began.elapsed() < Duration::from_secs(60) && child.try_wait().unwrap().is_none(), "the program did not begin");
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_micros(chance(&mut seed) % 600_000));
        child.kill().unwrap();
        child.wait().unwrap();
        let check = std::panic::catch_unwind(|| {
            // The person may open the saved file, and later the newer copy.
            let s = session(&dir.join("home"));
            s.set_person_present(true);
            let copies = s.leftovers();
            s.open(&dir.join("film.vvproj")).unwrap();
            let file = told(&s, "the saved file");
            let copy = copies.first().map_or(0, |c| {
                s.recover(&c.file).unwrap();
                let n = told(&s, "the copy of the unsaved work");
                // It lasts: saved and opened once more, and one of the changes goes back.
                s.save(None).or_else(|_| s.save(Some(&dir.join("mine.vvproj")))).unwrap();
                let path = s.path().unwrap();
                s.create(NewProject::default());
                s.open(&path).unwrap();
                assert_eq!(told(&s, "the copy, saved"), n);
                if let Some(c) = s.control_view().since.and_then(|j| s.since(j)).and_then(|x| x.changes.last().map(|c| c.id)) {
                    s.undo_change(c).unwrap();
                    assert_eq!(made(&s.project()).len(), n - 1);
                }
                n
            });
            (file, copy)
        });
        match check {
            Ok((file, copy)) => {
                from_file += file;
                from_copy += copy;
            }
            Err(e) => faults.push(format!("round {round}: {}", e.downcast_ref::<String>().cloned().unwrap_or_default())),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    println!("{rounds} kills, {from_file} changes in saved files, {from_copy} in copies, {} faults", faults.len());
    assert!(faults.is_empty(), "{} of {rounds}:\n{}", faults.len(), faults.join("\n"));
    assert!(from_file > 0 && from_copy > 0, "the program was always killed too early");
}
