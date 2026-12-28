//! What the small pictures of the library show.

use vv_core::edit::NewClip;
use vv_core::model::{Content, SequenceSettings, TrackKind};
use vv_core::{Command, Id, Param, Project, Rate};
use vv_engine::library;

use super::place::title_commands;
use crate::stills::{Scene, View};

/// Pictures of a preview that moves.
pub const STEPS: usize = 18;

/// The width and height of the film, so that a title has the place in its card that it will have in the film.
pub type Shape = (u32, u32);

fn film(back: bool, shape: Shape) -> Option<(Project, i64)> {
    let mut p = Project::with_settings("Preview", SequenceSettings { width: shape.0, height: shape.1, rate: Rate::new(24, 1), ..Default::default() });
    let long = 24 * 12;
    if back {
        let track = p.active().tracks_of(TrackKind::Video).next()?.id;
        let mut c = NewClip::new(Content::Generator { kind: "gradient".into() }, 0);
        c.duration = Some(long);
        for (k, v) in [("color", "#3b4653"), ("color2", "#171b21")] {
            c.params.insert(k.into(), Param::from(v));
        }
        run(&mut p, vec![Command::AddClip { track, clip: Box::new(c), placement: Default::default() }])?;
    }
    Some((p, long))
}

fn run(p: &mut Project, list: Vec<Command>) -> Option<()> {
    list.iter().try_for_each(|c| vv_core::ops::apply(p, c).ok().map(|_| ()))
}

/// The frame for step `k` of a moving preview, or the one that shows an item best.
fn moment(long: i64, k: Option<usize>, best: f64) -> i64 {
    match k {
        Some(k) => (long - 1).min(24 * 5) * k as i64 / STEPS as i64,
        None => (long as f64 * best) as i64,
    }
}

/// The scale that makes a picture about this wide.
pub fn scale(shape: Shape, wide: f32) -> f32 {
    wide / shape.0.max(1) as f32
}

/// A title alone, seen from near, to be laid over a picture of the film.
pub fn title(id: &str, values: &[(String, String)], k: Option<usize>, shape: Shape, scale: f32) -> Option<Scene> {
    let (mut p, _) = film(false, shape)?;
    let c = title_commands(&p, id, 0, values)?;
    run(&mut p, c)?;
    let long = (library::asset(id)?.seconds.unwrap_or(4.) * 24.) as i64;
    let sequence = p.active_sequence;
    Some(Scene { project: p, sequence, frame: moment(long, k, 0.55), scale, view: View::Clear })
}

/// A template at step `k` of its preview, where the words `near` can be read, or at its best moment.
pub fn template(id: &str, values: &[(String, String)], k: Option<usize>, near: Option<&str>, shape: Shape, scale: f32) -> Option<Scene> {
    let (mut p, _) = film(false, shape)?;
    let c = library::template(id, &p, &[], values)?;
    run(&mut p, c)?;
    let (sequence, long) = (p.active_sequence, p.active().duration());
    let frame = match k {
        // Templates are long, so their preview jumps through the whole of it.
        Some(k) => (long - 1).max(0) * (k as i64 * 2 + 1) / (STEPS as i64 * 2),
        None => long / 3,
    };
    let word = near.and_then(|n| {
        let shows = |c: &vv_core::model::Clip| c.params.get("text").is_some_and(|t| t.value.text().to_lowercase().contains(&n.to_lowercase()));
        p.active().clips().find(|(_, c)| shows(c)).map(|(_, c)| c.start + c.duration * 6 / 10)
    });
    if let Some(frame) = word {
        return Some(Scene { project: p, sequence, frame, scale, view: View::Whole });
    }
    let view = if k.is_none() { View::Best((1..6).map(|i| long * i / 6).collect()) } else { View::Whole };
    Some(Scene { project: p, sequence, frame, scale, view })
}

/// A drawn thing alone.
pub fn graphic(kind: &str, k: Option<usize>, shape: Shape, scale: f32) -> Option<Scene> {
    let (mut p, _) = film(false, shape)?;
    let track = add_track(&mut p)?;
    let mut c = NewClip::new(Content::Generator { kind: kind.into() }, 0);
    c.duration = Some(120);
    run(&mut p, vec![Command::AddClip { track, clip: Box::new(c), placement: Default::default() }])?;
    let sequence = p.active_sequence;
    Some(Scene { project: p, sequence, frame: moment(120, k, 0.4), scale, view: View::Clear })
}

/// Letters that are filled with a picture.
pub fn letters(picture: &std::path::Path, k: Option<usize>, shape: Shape, scale: f32) -> Option<Scene> {
    let (mut p, _) = film(false, shape)?;
    let track = p.active().tracks_of(TrackKind::Video).next()?.id;
    let item = serde_json::json!({ "id": 0, "name": "Sample", "path": picture, "kind": "image", "info": { "width": 640, "height": 360, "has_video": true } });
    let media = p.next_id;
    run(&mut p, vec![Command::AddMedia { item: Box::new(serde_json::from_value(item).ok()?) }])?;
    let mut c = NewClip::new(Content::Media { media }, 0);
    c.duration = Some(120);
    // The picture moves behind the letters, and is larger than them so that no edge comes into sight.
    let mut at = Param::from(vv_core::Value::from([-(shape.0 as f64) * 0.06, 0.]));
    at.set_key(0, [-(shape.0 as f64) * 0.06, 0.].into(), None);
    at.set_key(119, [shape.0 as f64 * 0.06, 0.].into(), None);
    c.transform.insert("position".into(), at);
    c.transform.insert("scale".into(), Param::from(vv_core::Value::from([116., 116.])));
    c.transform.insert("fit".into(), Param::from("fill"));
    let clip = p.next_id;
    run(&mut p, vec![Command::AddClip { track, clip: Box::new(c), placement: Default::default() }])?;
    let list = super::place::letters_commands(&p, clip, "Film").ok()?;
    run(&mut p, list)?;
    let sequence = p.active_sequence;
    Some(Scene { project: p, sequence, frame: moment(120, k, 0.4), scale, view: View::Clear })
}

fn add_track(p: &mut Project) -> Option<Id> {
    let (sequence, id) = (p.active_sequence, p.next_id);
    run(p, vec![Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: None }])?;
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: Shape = (1920, 804);

    #[test]
    fn everything_in_the_library_has_a_picture() {
        for a in library::assets() {
            let s = match a.kind {
                library::Kind::Title => title(&a.id, &[], None, SHAPE, 0.1),
                library::Kind::Template => template(&a.id, &[], Some(3), None, SHAPE, 0.1),
                _ => continue,
            };
            assert!(s.is_some(), "{}", a.id);
        }
        assert!(vv_core::registry::GENERATORS.iter().all(|g| graphic(g.kind, None, SHAPE, 0.1).is_some()));
        assert!(letters(std::path::Path::new("/none/lake.jpg"), Some(2), SHAPE, 0.1).is_some());
    }
}
