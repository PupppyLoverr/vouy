//! Putting library items into the film, and the credits of what is in it.

use gpui::App;
use vv_core::edit::{ClipPatch, MaskPatch, NewClip, Placement, TitleLayer};
use vv_core::model::{Content, Credit, MaskShape, MediaItem, Project, Sequence, TrackKind, TrackRole};
use vv_core::{Command, Id, Param, ParamMap, Value, query};
use vv_engine::ai::AssetRequest;
use vv_engine::{Session, library};

use crate::commands::complain;
pub use crate::placing::{coming_sound, free, lead_in};
use crate::state::app;

/// The commands that place a media item with sound only on a free sound track at `at`.
pub fn sound_commands(p: &Project, item: MediaItem, role: TrackRole, at: i64, hit: f64) -> Vec<Command> {
    let s = p.active();
    let rate = s.settings.rate;
    let mut out = vec![];
    let mut next = p.next_id;
    // The same file is not added twice.
    let (media, seconds) = match p.media.iter().find(|m| m.path == item.path) {
        Some(m) => (m.id, m.info.duration),
        None => {
            let seconds = item.info.duration;
            out.push(Command::AddMedia { item: Box::new(item) });
            next += 1;
            (next - 1, seconds)
        }
    };
    let (start, src_in) = lead_in(at, hit, rate);
    let long = rate.frames(seconds - src_in).max(1);
    let track = sound_track(s, role, start, start + long).unwrap_or_else(|| {
        out.push(Command::AddTrack { sequence: s.id, kind: TrackKind::Audio, name: None, index: None, role: Some(role) });
        next
    });
    out.push(Command::AddClip {
        track,
        clip: Box::new(NewClip { src_in, duration: Some(long), ..NewClip::new(Content::Media { media }, start) }),
        placement: Default::default(),
    });
    out
}

/// A track of the same group with room for a sound, or an empty one that has no group yet.
fn sound_track(s: &Sequence, role: TrackRole, from: i64, to: i64) -> Option<Id> {
    let open = || s.tracks_of(TrackKind::Audio).filter(|t| !t.locked && t.is_free(from, to, &[]));
    open().find(|t| t.group() == role && !t.clips.is_empty()).or_else(|| open().find(|t| t.clips.is_empty() && t.role.is_none_or(|r| r == role))).map(|t| t.id)
}

/// The group of tracks a sound of the library belongs to.
pub fn role_of(id: &str) -> TrackRole {
    if library::asset(id).is_some_and(|a| a.kind == library::Kind::Music) { TrackRole::Music } else { TrackRole::Sound }
}

/// Where a title goes: a free track with nothing over it in that time, best one of the group Titles. `None` asks for a
/// new track on top. The lowest track stays for the pictures.
fn title_track(p: &Project, from: i64, to: i64) -> Option<Id> {
    let s = p.active();
    let above: Vec<_> = s.tracks_of(TrackKind::Video).rev().take_while(|t| t.locked || t.is_free(from, to, &[])).filter(|t| !t.locked && !t.hidden).collect();
    let titles = above.iter().rev().find(|t| t.group() == TrackRole::Title);
    let empty = || above.iter().rev().find(|t| t.role.is_none() && t.clips.is_empty() && s.tracks_of(TrackKind::Video).next().is_some_and(|low| low.id != t.id));
    titles.or_else(empty).map(|t| t.id)
}

/// A title of the library as one clip at `at`, on a track of the group Titles above everything that is there.
pub fn title_commands(p: &Project, id: &str, at: i64, values: &[(String, String)]) -> Option<Vec<Command>> {
    let s = p.active();
    let a = library::asset(id)?;
    let long = s.settings.rate.frames(a.seconds.unwrap_or(4.)).max(1);
    let layers: Vec<TitleLayer> = library::title(id, p, s.id, long, values)?.into_iter().map(|l| TitleLayer { track: l.track, clip: l.clip }).collect();
    if layers.is_empty() {
        return None;
    }
    if !layers.iter().all(TitleLayer::keeps_look) {
        // A layer that mixes with the film below it would look different inside a title.
        return Some(loose_layers(p, layers, at, long));
    }
    let mut out = vec![];
    let track = title_track(p, at, at + long).unwrap_or_else(|| {
        out.push(new_title_track(s.id));
        p.next_id
    });
    out.push(Command::AddTitle { track, start: at, name: String::new(), layers, placement: Placement::Overwrite });
    Some(out)
}

fn new_title_track(sequence: Id) -> Command {
    Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: Some(TrackRole::Title) }
}

/// The layers of a title as clips on tracks above everything that is there, grouped so that they move together.
fn loose_layers(p: &Project, layers: Vec<TitleLayer>, at: i64, long: i64) -> Vec<Command> {
    let s = p.active();
    let depth = layers.iter().map(|l| l.track + 1).max().unwrap_or(1);
    let all: Vec<_> = s.tracks_of(TrackKind::Video).collect();
    // The lowest track stays for the pictures, unless the film is empty.
    let first = all.iter().rposition(|t| t.locked || !t.is_free(at, at + long, &[])).map_or(usize::from(s.duration() > 0).min(all.len()), |i| i + 1);
    let mut out = vec![];
    let mut next = p.next_id;
    let mut tracks: Vec<Id> = all[first..].iter().take(depth).map(|t| t.id).collect();
    while tracks.len() < depth {
        out.push(new_title_track(s.id));
        tracks.push(next);
        next += 1;
    }
    let mut made = vec![];
    for l in layers {
        let mut clip = l.clip;
        clip.start += at;
        out.push(Command::AddClip { track: tracks[l.track], clip: Box::new(clip), placement: Default::default() });
        made.push(next);
        next += 1;
    }
    if made.len() > 1 {
        out.push(Command::Group { ids: made });
    }
    out
}

/// Fills letters with a clip of the film: big words over it, for as long as it lasts, that cut the picture. The words are
/// not drawn by themselves any more, as nothing would be seen inside them.
pub fn letters_commands(p: &Project, clip: Id, words: &str) -> Result<Vec<Command>, &'static str> {
    let s = p.active();
    let (track, c) = s.find_clip(clip).filter(|(t, _)| t.kind == TrackKind::Video).ok_or("Put the playhead over a clip with a picture.")?;
    if track.locked {
        return Err("The track of this clip is locked.");
    }
    let mut out = vec![];
    let mut next = p.next_id;
    let to = title_track(p, c.start, c.end()).unwrap_or_else(|| {
        out.push(new_title_track(s.id));
        next += 1;
        next - 1
    });
    // As wide as the frame, whatever its shape: a capital of this font is about 0.47 of its size wide.
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let size = (w * 0.94 / (words.chars().count().max(1) as f64 * 0.47)).min(h * 0.95).round();
    let mut title = NewClip::new(Content::Generator { kind: "title".into() }, c.start);
    title.duration = Some(c.duration);
    title.name = words.into();
    for (key, value) in [("text", Value::from(words)), ("font", Value::from("Anton")), ("case", Value::from("upper")), ("size", Value::from(size))] {
        title.params.insert(key.into(), Param::from(value));
    }
    out.push(Command::AddClip { track: to, clip: Box::new(title), placement: Placement::Overwrite });
    out.push(Command::UpdateClips { ids: vec![next], patch: Box::new(ClipPatch { enabled: Some(false), ..Default::default() }) });
    let matte = MaskShape::Matte { clip: next, luma: false };
    out.push(Command::AddMask { clip, shape: matte, params: ParamMap::new(), patch: MaskPatch { name: Some("Letters".into()), ..Default::default() } });
    Ok(out)
}

/// The library item a file came from. Its name in the library folder is the last part of its id.
pub fn origin(m: &MediaItem, folder: &str) -> Option<&'static library::Asset> {
    let stem = std::path::Path::new(&m.path).strip_prefix(folder).ok()?.file_stem()?.to_str()?;
    ["sound", "music"].iter().find_map(|k| library::asset(&format!("{k}/{stem}")))
}

fn credit_of(m: &MediaItem, folder: &str) -> Option<(String, Credit)> {
    if let Some(c) = m.credit.clone().filter(|c| *c != Credit::default()) {
        return Some((m.name.clone(), c));
    }
    origin(m, folder).map(|a| (a.name.clone(), a.credit.clone()))
}

/// One line for each thing in the film that somebody else made or that says where it is from.
pub fn credits(p: &Project, folder: &str) -> String {
    let unused = query::unused_media(p);
    let mut lines: Vec<String> = vec![];
    for m in p.media.iter().filter(|m| !unused.contains(&m.id)) {
        let Some((name, c)) = credit_of(m, folder) else { continue };
        let mut line = name;
        if !c.author.is_empty() {
            line = format!("{line} by {}", c.author);
        }
        for more in [&c.license, &c.source] {
            if !more.is_empty() {
                line = format!("{line}, {more}");
            }
        }
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// The media item of a sound or a piece of music, with its name, credit and tempo.
fn fetch(session: &Session, id: &str) -> Result<MediaItem, String> {
    let a = library::asset(id).ok_or("It is not in the library any more.")?;
    match library::music_spec(id) {
        Some(spec) => {
            let mut m = session.toolbox().asset(&AssetRequest::Music { spec }).map_err(|e| e.to_string())?;
            (m.name, m.credit, m.tags) = (a.name.clone(), Some(a.credit.clone()), a.tags.clone());
            Ok(m)
        }
        None => session.toolbox().asset(&AssetRequest::Library { id: id.into() }).map_err(|e| e.to_string()),
    }
}

/// Adds a sound or music. Its loud moment lands on `at`.
pub fn add_sound(id: &str, at: i64, cx: &mut App) {
    let (id, role, hit) = (id.to_string(), role_of(id), library::asset(id).map_or(0., |a| a.hit));
    app(cx).update(cx, |s, cx| {
        let (name, seconds) = library::asset(&id).map_or((String::new(), 2.), |a| (a.name.clone(), a.seconds.unwrap_or(2.)));
        let label = if library::music_spec(&id).is_some() { format!("Composing {name}") } else { format!("Adding {name}") };
        s.run_for(
            {
                let q = s.sequence();
                let long = q.settings.rate.frames(seconds).max(1);
                coming_sound(&s.project, label, seconds, at, hit, sound_track(q, role_of(&id), at, at + long))
            },
            move |session| fetch(session, &id),
            move |s, r, cx| match r {
                Ok(item) => {
                    let commands = sound_commands(&s.project, item, role, at, hit);
                    select_new(s.edit_all("Add sound", commands, cx), cx, s);
                }
                Err(e) => complain(e, cx),
            },
            cx,
        )
    });
}

fn select_new(out: Option<vv_core::editor::Outcome>, cx: &mut gpui::Context<crate::state::AppState>, s: &mut crate::state::AppState) {
    if let Some(o) = out {
        let q = s.sequence().clone();
        let ids: Vec<Id> = o.created.into_iter().filter(|id| q.find_clip(*id).is_some()).collect();
        s.set_clips(ids, cx);
    }
}

pub fn add_title(id: &str, at: i64, values: &[(String, String)], cx: &mut App) {
    app(cx).update(cx, |s, cx| match title_commands(&s.project, id, at, values) {
        Some(c) => {
            select_new(s.edit_all("Add title", c, cx), cx, s);
            // Most titles come in by a movement, so at its first frame a new one is not to be seen yet.
            let middle = s.primary().filter(|(_, c)| c.start == at).map(|(_, c)| c.start + c.duration / 2);
            if let Some(to) = middle.filter(|_| s.playhead() == at && !s.session.player().state().playing) {
                crate::state::transport(cx).update(cx, |t, cx| t.seek(to, cx));
            }
            // Its words are only samples: what is typed next replaces them.
            if let Some(id) = s.primary().map(|(_, c)| c.id) {
                cx.defer(move |cx| crate::asks::inspector::type_over(id, cx));
            }
        }
        None => complain("This title could not be made.", cx),
    });
}

/// Builds a template. In a film that has clips already it is placed at `at` as one clip that opens with a double click;
/// `alone` opens it as a sequence of its own.
pub fn add_template(id: &str, at: i64, values: Vec<(String, String)>, alone: bool, cx: &mut App) {
    let id = id.to_string();
    let media = app(cx).read(cx).selection.media.clone();
    app(cx).update(cx, |s, cx| {
        s.run(
            move |session| build_template(session, &id, &media, &values, at, alone),
            |s, r, cx| match r {
                Ok(clips) => {
                    s.set_area("timeline", cx);
                    s.set_clips(clips, cx);
                }
                Err(e) => complain(e, cx),
            },
            cx,
        )
    });
}

fn build_template(session: &Session, id: &str, media: &[Id], values: &[(String, String)], at: i64, alone: bool) -> Result<Vec<Id>, String> {
    let (commands, placed) = template_commands(session, id, media, values, at, alone)?;
    session.apply_all("user", "Add template", commands).map(|_| placed).map_err(|e| e.to_string())
}

/// A template as a film of its own, and as one clip at `at` unless it is `alone` or the open film is empty. Gives the
/// ids of that clip and its sound. Its sounds are fetched, so this is work for another thread.
pub fn template_commands(session: &Session, id: &str, media: &[Id], values: &[(String, String)], at: i64, alone: bool) -> Result<(Vec<Command>, Vec<Id>), String> {
    let p = session.project();
    let was = p.active_sequence;
    let filled = p.active().duration() > 0;
    let mut commands = library::template(id, &p, media, values).ok_or("This template could not be made.")?;
    let mut copy = Project::clone(&p);
    for c in &commands {
        vv_core::ops::apply(&mut copy, c).map_err(|e| e.to_string())?;
    }
    let new = copy.active_sequence;
    // The template marks where its sounds belong. They are fetched from the library and put there.
    let cues: Vec<(Id, i64, String)> =
        copy.active().markers.iter().filter(|m| m.name.starts_with("Sound: ")).map(|m| (m.id, m.frame, m.note.clone())).collect();
    for (marker, frame, sound) in cues {
        let Some(a) = library::asset(&sound) else { continue };
        let Ok(item) = fetch(session, &sound) else { continue };
        for c in sound_commands(&copy, item, role_of(&sound), frame, a.hit).into_iter().chain([Command::RemoveMarker { id: marker }]) {
            vv_core::ops::apply(&mut copy, &c).map_err(|e| e.to_string())?;
            commands.push(c);
        }
    }
    let mut placed = vec![];
    if filled && !alone {
        let long = copy.active().duration().max(1);
        commands.push(Command::SetActiveSequence { id: was });
        vv_core::ops::apply(&mut copy, &Command::SetActiveSequence { id: was }).map_err(|e| e.to_string())?;
        let s = copy.active();
        let has_sound = copy.sequence(new).is_some_and(|q| q.tracks_of(TrackKind::Audio).any(|t| !t.clips.is_empty()));
        let mut next = copy.next_id;
        let mut put = |kind: TrackKind| {
            let track = match kind {
                TrackKind::Video => crate::edits::free_above(s, at, at + long),
                k => free(s, k, at, at + long),
            };
            let track = track.unwrap_or_else(|| {
                commands.push(Command::AddTrack { sequence: s.id, kind, name: None, index: None, role: None });
                next += 1;
                next - 1
            });
            commands.push(Command::AddClip {
                track,
                clip: Box::new(NewClip { duration: Some(long), ..NewClip::new(Content::Sequence { sequence: new }, at) }),
                placement: Default::default(),
            });
            next += 1;
            next - 1
        };
        placed.push(put(TrackKind::Video));
        if has_sound {
            placed.push(put(TrackKind::Audio));
            commands.push(Command::Link { ids: placed.clone() });
        }
    }
    Ok((commands, placed))
}

/// Own files go into the project first, then on top at the playhead.
pub fn add_file(path: &std::path::Path, at: i64, cx: &mut App) {
    let path = path.to_path_buf();
    app(cx).update(cx, |s, cx| s.import(vec![path], None, move |s, ids, cx| s.place_media(&ids, crate::edits::Place::OnTop, Some(at), cx), cx));
}

#[cfg(test)]
mod tests {
    use vv_core::Rate;
    use vv_core::model::{MediaInfo, MediaKind, SequenceSettings};
    use vv_core::ops::apply;

    use super::*;

    fn film() -> Project {
        Project::with_settings("Film", SequenceSettings { rate: Rate::new(25, 1), ..Default::default() })
    }

    fn sound(name: &str, seconds: f64) -> MediaItem {
        MediaItem {
            name: name.into(),
            path: format!("/library/{name}.opus"),
            kind: MediaKind::Audio,
            info: MediaInfo { duration: seconds, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() },
            id: 0,
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis: None,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        }
    }

    fn run(p: &mut Project, list: Vec<Command>) {
        for c in list {
            apply(p, &c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
        }
    }

    #[test]
    fn sounds_find_a_free_track_and_share_a_file() {
        let mut p = film();
        for _ in 0..2 {
            let c = sound_commands(&p, sound("boom", 2.), TrackRole::Sound, 50, 1.);
            run(&mut p, c);
        }
        assert_eq!(p.media.len(), 1);
        let clips: Vec<(Id, i64, i64)> = p.active().tracks_of(TrackKind::Audio).flat_map(|t| t.clips.iter().map(|c| (t.id, c.start, c.duration))).collect();
        assert_eq!(clips.len(), 2);
        assert_ne!(clips[0].0, clips[1].0);
        assert!(clips.iter().all(|c| (c.1, c.2) == (25, 50)));
    }

    fn titles() -> impl Iterator<Item = &'static library::Asset> {
        library::assets().iter().filter(|a| a.kind == library::Kind::Title)
    }

    /// A film with a picture on its lowest track.
    fn shown() -> Project {
        let mut p = film();
        let track = p.active().tracks_of(TrackKind::Video).next().unwrap().id;
        let mut c = NewClip::new(Content::Generator { kind: "gradient".into() }, 0);
        c.duration = Some(500);
        run(&mut p, vec![Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }]);
        p
    }

    /// These light up the film below them or move with its sound, which a title of its own cannot.
    const LOOSE: [&str; 3] = ["title/opener-particles", "title/cinema-glow", "title/now-playing"];

    #[test]
    fn a_title_is_one_clip_on_a_track_of_titles() {
        for a in titles() {
            let mut p = shown();
            for n in 1..3 {
                let c = title_commands(&p, &a.id, 10, &[]).unwrap_or_else(|| panic!("{}", a.id));
                run(&mut p, c);
                let q = p.active();
                let made: Vec<_> = q.clips().filter(|(_, c)| c.duration != 500).collect();
                assert!(made.iter().all(|(_, c)| c.start >= 10), "{}", a.id);
                assert!(q.clips().any(|(_, c)| c.duration == 500), "{} cut the picture below", a.id);
                if LOOSE.contains(&a.id.as_str()) {
                    assert!(made.iter().all(|(_, c)| c.group.is_some()), "the layers of {} move together", a.id);
                } else {
                    assert!(made.iter().all(|(t, _)| t.group() == TrackRole::Title), "{}", a.id);
                    assert_eq!((made.len(), made.iter().filter(|(_, c)| p.title_of(c).is_some()).count()), (n, n), "{} is not one clip", a.id);
                }
            }
        }
    }

    #[test]
    fn titles_share_a_track_when_there_is_room() {
        let mut p = shown();
        let id = &titles().next().unwrap().id;
        for at in [0, 250] {
            let c = title_commands(&p, id, at, &[]).unwrap();
            run(&mut p, c);
        }
        assert_eq!(p.active().tracks_of(TrackKind::Video).filter(|t| t.group() == TrackRole::Title).count(), 1);
    }

    /// The picture of a title as one clip is the picture that its layers gave on tracks of their own.
    #[test]
    fn a_title_looks_as_it_did_on_many_tracks() {
        let dir = std::env::temp_dir().join(format!("vv-lists-titles-{}", std::process::id()));
        let session = Session::new(vv_engine::Folders::inside(&dir));
        let draw = |p: &Project, at: i64| session.render_project(p, p.active_sequence, at, vv_engine::render::Options { scale: 0.2, ..Default::default() });
        let apart = |x: &Project, y: &Project, at: i64| {
            let (x, y) = (draw(x, at), draw(y, at));
            assert_eq!(x.size(), y.size());
            x.pixels().iter().zip(y.pixels()).flat_map(|(a, b)| a.iter().zip(b)).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max)
        };
        let old_way = |burnt: Id, id: &str, long: i64| {
            let mut p = shown();
            p.next_id += burnt;
            let layers = library::title(id, &p, p.active_sequence, long, &[]).unwrap();
            let c = loose_layers(&p, layers.into_iter().map(|l| TitleLayer { track: l.track, clip: l.clip }).collect(), 0, long);
            run(&mut p, c);
            p
        };
        let mut equal = 0;
        for a in titles().filter(|a| !LOOSE.contains(&a.id.as_str())) {
            let mut one = shown();
            let c = title_commands(&one, &a.id, 0, &[]).unwrap();
            run(&mut one, c);
            let long = one.active().settings.rate.frames(a.seconds.unwrap_or(4.));
            let (many, again) = (old_way(0, &a.id, long), old_way(3, &a.id, long));
            let moments = [long / 12, long / 2, long - 4];
            // Dust and sparks fall by the ids of their clips, so two placings of these never were the same.
            if moments.iter().any(|at| apart(&many, &again, *at) > 0.) {
                continue;
            }
            for at in moments {
                let most = apart(&one, &many, at);
                assert!(most < 1e-4, "{} at {at} differs by {most}", a.id);
            }
            equal += 1;
        }
        assert!(equal >= 55, "only {equal} titles were compared");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn letters_are_filled_with_the_clip_below() {
        let mut p = shown();
        let clip = p.active().clips().next().unwrap().1.id;
        let c = letters_commands(&p, clip, "Light").unwrap();
        run(&mut p, c);
        let q = p.active();
        let (_, under) = q.find_clip(clip).unwrap();
        let MaskShape::Matte { clip: words, luma: false } = under.masks[0].shape else { panic!("no letters") };
        let (track, words) = q.find_clip(words).unwrap();
        assert_eq!((track.group(), words.start, words.duration, words.enabled), (TrackRole::Title, 0, 500, false));
        let dir = std::env::temp_dir().join(format!("vv-lists-letters-{}", std::process::id()));
        let session = Session::new(vv_engine::Folders::inside(&dir));
        let draw = |p: &Project| session.render_project(p, p.active_sequence, 20, vv_engine::render::Options { scale: 0.2, ..Default::default() });
        let (now, was) = (draw(&p), draw(&shown()));
        let lit = |f: &vv_engine::frame::Frame| f.pixels().iter().filter(|p| p[0] + p[1] + p[2] > 0.05).count() as f64 / (f.width() * f.height()) as f64;
        assert!(lit(&was) > 0.9 && (0.15..0.7).contains(&lit(&now)), "letters fill {} of the frame", lit(&now));
        let edge = |f: &vv_engine::frame::Frame| (0..f.height()).any(|y| f.pixels()[y * f.width()][1] > 0.05);
        assert!(!edge(&now), "the words fit in the frame");
        assert!(letters_commands(&p, 9999, "x").is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn credits_name_what_is_used() {
        let mut p = film();
        let id = library::assets().iter().find(|a| a.kind == library::Kind::Sound).unwrap();
        let mut m = sound(id.id.trim_start_matches("sound/"), 1.);
        let c = sound_commands(&p, m.clone(), TrackRole::Sound, 0, 0.);
        run(&mut p, c);
        (m.path, m.name) = ("/elsewhere/mine.wav".into(), "Mine".into());
        let c = sound_commands(&p, m, TrackRole::Sound, 50, 0.);
        run(&mut p, c);
        let text = credits(&p, "/library");
        assert!(text.contains(&id.name) && text.contains(&id.credit.license), "{text}");
        assert!(!text.contains("Mine"));
    }

    /// Every template gives a film in each shape, and its sounds exist.
    #[test]
    fn every_template_fills_an_empty_film() {
        let all = library::search(Some(library::Kind::Template), "");
        assert!(all.len() > 5);
        for a in all {
            for (width, height) in [(1920, 1080), (1080, 1920), (1080, 1080)] {
                let mut p = Project::with_settings("Film", SequenceSettings { width, height, ..Default::default() });
                let commands = library::template(&a.id, &p, &[], &[]).unwrap_or_else(|| panic!("{}", a.name));
                run(&mut p, commands);
                assert!(p.active().duration() > 30, "{} {width}", a.name);
                let sounds = p.active().markers.iter().filter(|m| m.name.starts_with("Sound: "));
                assert!(sounds.into_iter().all(|m| library::asset(&m.note).is_some()), "{}: its sounds exist", a.name);
            }
        }
    }
}
