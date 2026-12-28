//! A heavy film for measuring: 200 scenes in 20 chapters and 5,000 clips on 30 tracks.

use std::sync::Arc;

use vv_core::model::{Chapter, Clip, Content, Marker, MediaInfo, MediaItem, MediaKind, Project, Scene, Track, TrackKind, TrackRole};
use vv_core::Id;

pub fn film() -> (Project, Id) {
    let mut p = Project::new("Heavy");
    let sequence = p.active_sequence;
    let info = |video: bool| MediaInfo { duration: 60., has_video: video, has_audio: !video, width: 1920, height: 1080, ..Default::default() };
    for (id, kind) in [(1, MediaKind::Video), (2, MediaKind::Audio)] {
        p.media.push(Arc::new(MediaItem {
            id,
            name: format!("m{id}"),
            path: format!("/m{id}"),
            kind,
            info: info(id == 1),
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
        }));
    }
    let s = Arc::make_mut(p.sequences.iter_mut().find(|s| s.id == sequence).unwrap());
    let roles = [(TrackRole::Picture, 8), (TrackRole::Title, 2), (TrackRole::Look, 1), (TrackRole::Voice, 6), (TrackRole::Music, 3), (TrackRole::Sound, 10)];
    s.tracks.clear();
    let mut id = 100;
    let mut next = || {
        id += 1;
        id
    };
    for (role, count) in roles {
        for n in 0..count {
            let mut t = Track::new(next(), role.kind(), format!("{} {n}", role.name()));
            t.role = Some(role);
            for i in 0..167 {
                let content = match role {
                    TrackRole::Look => Content::Adjustment,
                    TrackRole::Title => Content::Generator { kind: "title".into() },
                    _ if role.kind() == TrackKind::Video => Content::Media { media: 1 },
                    _ => Content::Media { media: 2 },
                };
                // Clips lie over the borders of scenes here and there, as they do in a real film.
                let long = if matches!(role, TrackRole::Picture | TrackRole::Music) { 200 } else { 60 + (i * 7 + n) % 90 };
                t.clips.push(Arc::new(Clip::new(next(), format!("Clip {i}"), content, i * 200, long)));
            }
            s.tracks.push(Arc::new(t));
        }
    }
    s.chapters = (0..20).map(|i| Chapter { id: next(), name: format!("Chapter {}", i + 1) }).collect();
    s.scenes = (0..200)
        .map(|i| Scene { id: next(), name: format!("Scene {}", i + 1), start: i * 167, duration: 167, chapter: None, note: String::new() })
        .collect();
    let chapters: Vec<Id> = s.chapters.iter().map(|c| c.id).collect();
    s.scenes.iter_mut().enumerate().for_each(|(i, x)| x.chapter = Some(chapters[i / 10]));
    s.markers = (0..50).map(|i| Marker { id: next(), frame: i * 600, duration: 0, name: String::new(), note: String::new(), color: 0 }).collect();
    p.next_id = next();
    (p, sequence)
}
