//! Another file in the place of a clip: it keeps its place, its length, its effects and its keyframes.

use gpui::{App, SharedString};
use vv_core::edit::ClipPatch;
use vv_core::model::{Clip, Content, MediaItem, MediaKind, Project, TrackKind};
use vv_core::{Command, Id};

use super::tools::frames_name;
use crate::state::{AppState, app};
use crate::ui::{Tone, toast};

/// The edits that put a file into a clip. The sound that belongs to a picture goes with it when the new file has one.
/// The error says why it cannot be done.
pub fn swap(p: &Project, clip: Id, media: Id) -> Result<Vec<Command>, String> {
    let s = p.active();
    let rate = s.settings.rate;
    let (Some((t, c)), Some(m)) = (s.find_clip(clip), p.media(media)) else { return Err("This clip or this file is gone".into()) };
    let Content::Media { media: old } = c.content else { return Err("Only a clip of a file can get another file".into()) };
    if old == media {
        return Err(format!("It already shows {}", m.name));
    }
    if t.locked {
        return Err(format!("The track {} is locked", t.name));
    }
    let fits = |sound: bool| if sound { m.info.has_audio } else { m.kind != MediaKind::Audio };
    if !fits(t.kind == TrackKind::Audio) {
        return Err(format!("{} has no {}", m.name, if t.kind == TrackKind::Audio { "sound" } else { "picture" }));
    }
    // What belongs to it from the same file.
    let with = s.clips().filter(|(t, o)| o.id != clip && c.link.is_some() && o.link == c.link && o.content == c.content && !t.locked && fits(t.kind == TrackKind::Audio));
    let all: Vec<&Clip> = std::iter::once(&**c).chain(with.map(|(_, o)| &**o)).collect();
    let missing = all.iter().map(|c| missing(c, m, rate)).max().unwrap_or(0);
    if missing > 0 {
        return Err(format!("{} is {} too short for this clip", m.name, frames_name(missing)));
    }
    let was = p.media(old).map(|m| m.name.clone());
    let mut out = vec![];
    for c in all {
        // The same moment of the new file, or as late as it can be.
        let late = c.src_in + c.source_span(rate) - m.info.duration;
        if m.kind != MediaKind::Image && m.info.duration > 0. && late > 0. {
            out.push(Command::Slip { id: c.id, seconds: -late.min(c.src_in), linked: false });
        }
        let name = (was.as_ref() == Some(&c.name)).then(|| m.name.clone());
        let patch = ClipPatch { name, content: Some(Content::Media { media }), ..Default::default() };
        out.push(Command::UpdateClips { ids: vec![c.id], patch: Box::new(patch) });
    }
    Ok(out)
}

/// How many frames of a clip a file is too short for.
fn missing(c: &Clip, m: &MediaItem, rate: vv_core::Rate) -> i64 {
    if m.kind == MediaKind::Image || m.info.duration <= 0. {
        return 0;
    }
    // Files are seldom whole frames long.
    let short = (c.source_span(rate) - m.info.duration) / c.speed.rate.max(0.01) * rate.fps();
    (short - 0.5).ceil().max(0.) as i64
}

/// The clip and the file that the command would bring together.
fn wanted(s: &AppState) -> Result<(Id, Id), SharedString> {
    let [.., clip] = s.selection.clips[..] else { return Err("Select a clip first".into()) };
    let Some(media) = s.selection.media.last().copied() else { return Err("Choose a file in the footage first".into()) };
    Ok((clip, media))
}

/// Why the command cannot run now.
pub fn why_not(cx: &App) -> Option<SharedString> {
    let s = app(cx).read(cx);
    match wanted(s) {
        Err(why) => Some(why),
        Ok((clip, media)) => swap(&s.project, clip, media).err().map(SharedString::from),
    }
}

/// Puts the file that is chosen in the footage into the selected clip.
pub fn run(cx: &mut App) {
    app(cx).update(cx, |s, cx| match wanted(s) {
        Ok((clip, media)) => match swap(&s.project, clip, media) {
            Ok(list) => _ = s.edit_all("Swap the footage", list, cx),
            Err(why) => toast(Tone::Info, format!("{why}."), cx),
        },
        Err(why) => toast(Tone::Info, format!("{why}."), cx),
    });
}

#[cfg(test)]
mod tests {
    use vv_core::edit::Placement;
    use vv_core::{Param, Value};
    use vv_engine::{Folders, Session};

    use super::*;
    use crate::timeline::geometry::tests::file;

    #[test]
    fn a_swapped_clip_keeps_everything_but_its_file() {
        let dir = std::env::temp_dir().join(format!("vv-swap-{}", std::process::id()));
        let e = Session::new(Folders::inside(&dir));
        let add = |id, kind, seconds| e.apply("user", Command::AddMedia { item: Box::new(file(id, kind, seconds)) }).unwrap().first();
        let (old, long, just, short, song) =
            (add(1, MediaKind::Video, 20.), add(2, MediaKind::Video, 60.), add(3, MediaKind::Video, 6.), add(4, MediaKind::Video, 4.5), add(5, MediaKind::Audio, 60.));
        let s = e.project().active().clone();
        let track = |k| s.tracks_of(k).next().unwrap().id;
        // Five seconds from the third one on.
        let place = Command::AddMediaClip { media: old, video_track: Some(track(TrackKind::Video)), audio_track: Some(track(TrackKind::Audio)), start: 40, src_in: 3., src_out: Some(8.), placement: Placement::Overwrite };
        e.apply("user", place).unwrap();
        let now = || e.project().active().clone();
        let id = now().tracks_of(TrackKind::Video).next().unwrap().clips[0].id;
        let path = "transform.opacity".to_string();
        for frame in [0, 30] {
            e.apply("user", Command::SetKey { clip: id, path: path.clone(), frame, value: Value::Num(frame as f64), ease: None }).unwrap();
        }
        e.apply("user", Command::AddEffect { target: vv_core::edit::Target::Clip { id }, kind: "gaussian_blur".into(), params: Default::default(), index: None }).unwrap();
        let before = now().find_clip(id).unwrap().1.clone();
        let sound = now().clips().find(|(_, o)| o.id != id && o.link == before.link).unwrap().1.id;
        let same = |src_in: f64, media: Id| {
            let s = now();
            let c = s.find_clip(id).unwrap().1;
            assert_eq!((c.start, c.duration, &c.effects, &c.transform), (before.start, before.duration, &before.effects, &before.transform));
            assert_eq!(c.content, Content::Media { media });
            assert!((c.src_in - src_in).abs() < 1e-6, "{}", c.src_in);
            let o = s.find_clip(sound).unwrap().1;
            assert_eq!((o.start, o.duration, &o.content), (c.start, c.duration, &c.content), "its sound goes with it");
        };
        e.apply_all("user", "Swap", swap(&e.project(), id, long).unwrap()).unwrap();
        same(3., long);
        assert_eq!(now().find_clip(id).unwrap().1.name, e.project().media(long).unwrap().name);
        // Six seconds hold five from the first one on, so it starts earlier.
        e.apply_all("user", "Swap", swap(&e.project(), id, just).unwrap()).unwrap();
        same(1., just);
        let half = now().settings.rate.frames(0.5);
        let why = swap(&e.project(), id, short).unwrap_err();
        assert!(why.contains(&frames_name(half)), "{why}");
        assert!(swap(&e.project(), id, song).unwrap_err().contains("no picture"));
        assert!(swap(&e.project(), id, just).unwrap_err().contains("already"));
        same(1., just);
        assert!(before.transform.get("opacity").is_some_and(Param::animated));
        std::fs::remove_dir_all(&dir).ok();
    }
}
