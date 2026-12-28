//! Titles that are drawn again, and charts that keep their figures.

use std::sync::Arc;
use vv_core::edit::{ClipPatch, Command, TitleLayer};
use vv_core::{Clip, Content, Editor, Id, Made, Project, TrackKind};
use vv_library::{Kind, assets, made, redraw, remember, title};

const LONG: i64 = 150;

fn film(w: u32, h: u32) -> Editor {
    let mut s = Project::new("Test").active().settings.clone();
    (s.width, s.height) = (w, h);
    Editor::new(Project::with_settings("Test", s))
}

fn shape(e: &mut Editor, w: u32, h: u32) {
    let q = e.project().active();
    let (id, mut settings) = (q.id, q.settings.clone());
    (settings.width, settings.height) = (w, h);
    e.apply(Command::SetSequenceSettings { id, settings }).unwrap();
}

/// Places a title the way title_add does. Returns its clips, one or a group.
fn place(e: &mut Editor, id: &str, start: i64, fields: &[(&str, &str)]) -> Vec<Id> {
    let s = e.project().active().id;
    let fields: Vec<(String, String)> = fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut layers = title(id, e.project(), s, LONG, &fields).unwrap();
    let from = made(id, e.project(), s, LONG, &fields).unwrap();
    let list: Vec<TitleLayer> = layers.iter().map(|l| TitleLayer { track: l.track, clip: l.clip.clone() }).collect();
    let mut tracks: Vec<Id> = e.project().active().tracks_of(TrackKind::Video).map(|t| t.id).collect();
    if list.iter().all(|l| l.keeps_look()) {
        let clip = e.apply(Command::AddTitle { track: tracks[0], start, name: String::new(), layers: list, placement: Default::default() }).unwrap().created[0];
        e.apply(Command::UpdateClips { ids: vec![clip], patch: Box::new(ClipPatch { made: Some(Some(Arc::new(from))), ..Default::default() }) }).unwrap();
        return vec![clip];
    }
    remember(&mut layers, &from);
    while tracks.len() <= layers.iter().map(|l| l.track).max().unwrap() {
        tracks.extend(e.apply(Command::AddTrack { sequence: s, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap().created);
    }
    let mut ids = vec![];
    for l in layers {
        let mut c = l.clip;
        c.start += start;
        ids.extend(e.apply(Command::AddClip { track: tracks[l.track], clip: Box::new(c), placement: Default::default() }).unwrap().created);
    }
    e.apply(Command::Group { ids: ids.clone() }).unwrap();
    ids
}

fn again(e: &mut Editor, clip: Id, fields: &[(&str, &str)]) -> Result<Vec<Id>, String> {
    let fields: Vec<(String, String)> = fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let r = redraw(e.project(), clip, &fields, None)?;
    e.transact("Draw again", |t| r.commands.iter().try_for_each(|c| t.apply(c.clone()).map(|_| ()))).unwrap();
    assert!(vv_core::query::problems(e.project()).is_empty(), "{:?}", vv_core::query::problems(e.project()));
    Ok(r.clips)
}

fn clip(e: &Editor, id: Id) -> Clip {
    (**e.project().find_clip(id).unwrap().2).clone()
}

/// Everything a title is, without the numbers it got: track, and the clip.
fn looks(e: &Editor, ids: &[Id]) -> Vec<(usize, String)> {
    let p = e.project();
    let bare = |at: usize, c: &Clip| {
        let mut c = c.clone();
        (c.id, c.group) = (0, None);
        if let Content::Sequence { sequence } = &mut c.content {
            *sequence = 0;
        }
        (at, format!("{c:?}"))
    };
    let mut out = vec![];
    for id in ids {
        let (s, t, c) = p.find_clip(*id).unwrap();
        out.push(bare(s.tracks_of(TrackKind::Video).position(|o| o.id == t.id).unwrap(), c));
        if let Content::Sequence { sequence } = c.content {
            let q = p.sequence(sequence).unwrap();
            assert!(q.title);
            out.push((0, format!("{} {:?}", q.name, q.settings)));
            for (i, t) in q.tracks.iter().enumerate() {
                out.push((i, format!("{} {:?}", t.name, t.kind)));
                out.extend(t.clips.iter().map(|c| bare(i, c)));
            }
        }
    }
    out
}

fn layers(e: &Editor, id: Id) -> Vec<Clip> {
    let Content::Sequence { sequence } = clip(e, id).content else { panic!("no title of one clip") };
    e.project().sequence(sequence).unwrap().clips().map(|(_, c)| (**c).clone()).collect()
}

fn words(e: &Editor, id: Id) -> Vec<String> {
    layers(e, id).iter().filter_map(|c| c.params.get("text")).map(|p| p.value.text()).collect()
}

fn set(e: &mut Editor, clip: Id, path: &str, v: &str) {
    e.apply(Command::SetParam { clip, path: path.into(), value: v.into() }).unwrap();
}

#[test]
fn every_title_drawn_again_in_another_shape_equals_one_made_there() {
    let (mut one, mut grouped) = (0, vec![]);
    for a in assets().iter().filter(|a| a.kind == Kind::Title) {
        let mut moved = film(1920, 1080);
        let ids = place(&mut moved, &a.id, 40, &[]);
        let before = looks(&moved, &ids);
        shape(&mut moved, 1080, 1920);
        let now = again(&mut moved, ids[0], &[]).unwrap_or_else(|e| panic!("{}: {e}", a.id));
        let mut fresh = film(1080, 1920);
        let there = place(&mut fresh, &a.id, 40, &[]);
        assert_eq!(looks(&moved, &now), looks(&fresh, &there), "{}", a.id);
        assert_eq!(clip(&moved, now[0]).made.unwrap().size, [1080, 1920]);
        if ids.len() == 1 && matches!(clip(&moved, now[0]).content, Content::Sequence { .. }) {
            assert_eq!(now, ids, "{} is still the same clip", a.id);
            one += 1;
        } else {
            grouped.push(a.id.clone());
        }
        // One step takes it back.
        moved.undo();
        moved.undo();
        assert_eq!(looks(&moved, &ids), before, "{}", a.id);
    }
    assert_eq!((one, grouped.len()), (67, 3), "{grouped:?}");
}

#[test]
fn what_was_set_on_the_clip_stays() {
    let mut e = film(1920, 1080);
    let id = place(&mut e, "title/lower-third-clean", 10, &[])[0];
    e.apply(Command::SetParam { clip: id, path: "transform.opacity".into(), value: 40.0.into() }).unwrap();
    e.apply(Command::AddEffect { target: vv_core::edit::Target::Clip { id }, kind: "lens_blur".into(), params: Default::default(), index: None }).unwrap();
    e.apply(Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { name: Some("Name of the guest".into()), ..Default::default() }) }).unwrap();
    let sequence = e.project().active().id;
    let part = e.apply(Command::Split { sequence, ids: vec![id], frame: 80 }).unwrap().created;
    let before = clip(&e, id);
    shape(&mut e, 1080, 1920);
    again(&mut e, id, &[]).unwrap();
    let after = clip(&e, id);
    assert_eq!((&after.name, &after.effects, after.start, after.duration), (&before.name, &before.effects, before.start, before.duration));
    assert_eq!(after.transform, before.transform);
    // A cut gave the other half layers of its own. It is drawn again by itself, and keeps where it begins in them.
    let half = clip(&e, part[0]);
    assert_eq!(half.made.as_ref().unwrap().size, [1920, 1080]);
    again(&mut e, part[0], &[]).unwrap();
    let now = clip(&e, part[0]);
    assert_eq!((&now.made, now.start, now.duration, now.src_in), (&after.made, half.start, half.duration, half.src_in));
    assert_eq!(words(&e, part[0]), words(&e, id));
}

#[test]
fn words_and_colours_changed_since_are_kept() {
    let mut e = film(1920, 1080);
    let id = place(&mut e, "title/lower-third-clean", 0, &[("name", "Ida Berg"), ("role", "Harbour master")])[0];
    e.apply(Command::SetTitleText { clip: id, text: "Ida Lund".into(), layer: None }).unwrap();
    let old = clip(&e, id).made.unwrap();
    let color = old.fields.iter().find(|(k, _)| k.starts_with("color")).map(|(_, v)| v.clone()).unwrap();
    for c in layers(&e, id) {
        for (k, _) in c.params.iter().filter(|(k, p)| k.contains("color") && p.value.text() == color) {
            set(&mut e, c.id, &format!("params.{k}"), "#12ab34");
        }
    }
    shape(&mut e, 1080, 1920);
    again(&mut e, id, &[]).unwrap();
    assert_eq!(words(&e, id), ["Ida Lund", "Harbour master"]);
    let made = clip(&e, id).made.unwrap();
    assert_eq!(made.fields["name"], "Ida Lund");
    assert!(made.fields.iter().any(|(k, v)| k.starts_with("color") && v == "#12ab34"), "{made:?}");
    assert!(layers(&e, id).iter().any(|c| c.params.iter().any(|(_, p)| p.value.text() == "#12ab34")));
    // New words and a new colour are fields too, and unknown ones are named.
    again(&mut e, id, &[("role", "Captain"), ("color", "#ff0000")]).unwrap();
    assert_eq!(words(&e, id), ["Ida Lund", "Captain"]);
    let said = again(&mut e, id, &[("rolle", "Captain")]).unwrap_err();
    assert!(said.contains("no field 'rolle'") && said.contains("role"), "{said}");
    assert!(again(&mut e, id, &[("color", "blueish")]).unwrap_err().contains("no colour"));
}

#[test]
fn a_title_changed_by_hand_is_named_and_not_drawn_over() {
    let change: [(&str, fn(&mut Editor, Id)); 5] = [
        ("a moved layer", |e, id| {
            let l = layers(e, id)[0].id;
            e.apply(Command::SetParam { clip: l, path: "transform.scale".into(), value: vv_core::Value::Vec(vec![120.0, 120.0]) }).unwrap();
        }),
        ("another typeface", |e, id| {
            let l = layers(e, id).into_iter().find(|c| c.params.contains_key("font")).unwrap().id;
            set(e, l, "params.font", "Lora");
        }),
        ("a layer less", |e, id| {
            let l = layers(e, id)[0].id;
            e.apply(Command::RemoveClips { ids: vec![l], ripple: false, linked: false }).unwrap();
        }),
        ("an effect on a layer", |e, id| {
            let l = layers(e, id)[0].id;
            e.apply(Command::AddEffect { target: vv_core::edit::Target::Clip { id: l }, kind: "lens_blur".into(), params: Default::default(), index: None }).unwrap();
        }),
        ("a later layer", |e, id| {
            let l = layers(e, id)[0].id;
            e.apply(Command::Trim { id: l, edge: vv_core::edit::Edge::End, to: 100, ripple: false, linked: false }).unwrap();
        }),
    ];
    for (what, by_hand) in change {
        let mut e = film(1920, 1080);
        let id = place(&mut e, "title/lower-third-clean", 0, &[("name", "Ida Berg")])[0];
        by_hand(&mut e, id);
        shape(&mut e, 1080, 1920);
        let before = looks(&e, &[id]);
        let said = again(&mut e, id, &[]).expect_err(what);
        assert!(said.contains("Ida Berg") && said.contains("changed by hand"), "{what}: {said}");
        assert_eq!(looks(&e, &[id]), before, "{what}");
    }
    // The same for a title that lies as a group.
    let mut e = film(1920, 1080);
    let ids = place(&mut e, "title/now-playing", 0, &[]);
    e.apply(Command::RemoveClips { ids: vec![ids[1]], ripple: false, linked: false }).unwrap();
    assert!(again(&mut e, ids[0], &[]).unwrap_err().contains("changed by hand"));
}

#[test]
fn a_title_without_memory_or_design_is_named() {
    let mut e = film(1920, 1080);
    let id = place(&mut e, "title/lower-third-clean", 0, &[])[0];
    let patch = |m: Option<Arc<Made>>| Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { made: Some(m), ..Default::default() }) };
    let from = clip(&e, id).made.unwrap();
    e.apply(patch(Some(Arc::new(Made { asset: "title/of-another-version".into(), ..(*from).clone() })))).unwrap();
    assert!(again(&mut e, id, &[]).unwrap_err().contains("title/of-another-version"));
    e.apply(patch(None)).unwrap();
    assert!(again(&mut e, id, &[]).unwrap_err().contains("Nobody noted"));
}

#[test]
fn a_film_from_a_template_can_get_another_shape() {
    let mut without = vec![];
    for a in assets().iter().filter(|a| a.kind == Kind::Template) {
        let mut e = film(1920, 1080);
        for c in vv_library::template(&a.id, &e.project().clone(), &[], &[]).unwrap() {
            e.apply(c).unwrap();
        }
        let ids: Vec<Id> = e.project().active().clips().filter(|(_, c)| c.made.is_some()).map(|(_, c)| c.id).collect();
        if ids.is_empty() {
            without.push(a.id.as_str());
            continue;
        }
        let (w, h) = (e.project().active().settings.width, e.project().active().settings.height);
        shape(&mut e, if w == 1080 { 1920 } else { 1080 }, if w == 1080 { 1080 } else { 1920 });
        assert!((w, h) != (e.project().active().settings.width, e.project().active().settings.height));
        let mut drawn = 0;
        for id in ids {
            if e.project().find_clip(id).is_none_or(|c| c.2.made.as_ref().is_some_and(|m| m.size != [w, h])) {
                continue;
            }
            match again(&mut e, id, &[]) {
                Ok(_) => drawn += 1,
                Err(said) => assert!(said.contains("changed by hand"), "{}: {said}", a.id),
            }
        }
        assert!(drawn > 0, "{}: nothing could be drawn again", a.id);
    }
    // These have no title of the library in them.
    assert!(without.len() < 4, "{without:?}");
}

#[test]
fn a_chart_holds_the_figures_it_was_given() {
    let data = (0..60).fold("Name | Boats | Cars".to_string(), |a, i| a + &format!("\nWeek {i}, North | {} | {}", i * 7 % 50, i as f64 * 1.5));
    let mut e = film(1920, 1080);
    let id = place(&mut e, "title/chart", 0, &[("data", &data), ("form", "line"), ("unit", "$"), ("highlight", ""), ("title", "Trade"), ("table", "kept beside it")])[0];
    let chart = |e: &Editor| layers(e, id).into_iter().find(|c| matches!(&c.content, Content::Generator { kind } if kind == "chart")).unwrap();
    let c = chart(&e);
    let rows = |c: &Clip| -> Vec<Vec<f64>> { c.params["values"].value.text().lines().filter_map(|l| l.strip_prefix("row: ").map(|r| r.split(' ').map(|v| v.parse().unwrap()).collect())).collect() };
    let want: Vec<Vec<f64>> = (0..60).map(|i| vec![(i * 7 % 50) as f64, i as f64 * 1.5]).collect();
    assert_eq!(rows(&c), want);
    assert_eq!(c.params["labels"].value.text().lines().nth(59), Some("Week 59, North"));
    assert!(c.params["values"].value.text().contains("before: $"));
    assert_eq!(clip(&e, id).made.unwrap().fields["table"], "kept beside it");
    // Another form and shape: the same figures.
    shape(&mut e, 1080, 1920);
    again(&mut e, id, &[("form", "bars")]).unwrap();
    assert_eq!(rows(&chart(&e)), want);
    assert_eq!(clip(&e, id).made.unwrap().fields["table"], "kept beside it");
}

#[test]
fn a_film_with_another_frame_rate_keeps_its_titles() {
    for id in ["title/lower-third-clean", "title/chart", "title/now-playing"] {
        let mut e = film(1920, 1080);
        let ids = place(&mut e, id, 60, &[]);
        let q = e.project().active();
        let (s, mut settings, from) = (q.id, q.settings.clone(), q.settings.rate);
        (settings.width, settings.height, settings.rate) = (1080, 1920, vv_core::Rate::new(50, 1));
        assert_ne!(from, settings.rate);
        e.apply(Command::SetSequenceSettings { id: s, settings }).unwrap();
        let before = clip(&e, ids[0]);
        let now = again(&mut e, ids[0], &[]).unwrap_or_else(|e| panic!("{id}: {e}"));
        let after = clip(&e, now[0]);
        assert_eq!((after.start, after.duration), (before.start, before.duration), "{id}");
        assert_eq!(after.made.unwrap().frames, vv_core::Rate::new(50, 1).frames(from.seconds(LONG)), "{id}");
        // From here on it is a title of the new rate.
        again(&mut e, now[0], &[]).unwrap();
    }
}
