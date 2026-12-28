//! A clip by its kind (`docs/design.md`, 5.6).

use std::sync::Arc;

use gpui::{App, Corners, PaintQuad, RenderImage, SharedString, Window, fill, px};
use vv_core::{Id, Project, Rate};
use vv_core::edit::Edge;
use vv_core::model::{Clip, Content, MediaKind, TrackKind, TrackRole};
use vv_engine::media;

use super::pen::{Area, Figures, area, corners, edited, quad, selected, write_in};
use super::{Scene, Store, cuts, kind_edge, waves};
use crate::edits::sounds_from;
use crate::names::time_name;
use crate::theme::{ClipPaint, O_OFF, R_CLIP, R_SEL};
use crate::timeline::geometry::{Clips, GRIP, NAMED, SOUND_NAME, Seen, apart_place, handles, is_large_picture, wave_area};
use crate::timeline::shown::{Film, silent};
use crate::timeline::stack::{Lane, Row};

/// A clip narrower than this has no name.
const LEAST_NAME: f32 = 24.;
/// A picture clip wider than this says how long it is.
const LEAST_LENGTH: f32 = 150.;
/// And one wider than this, how many lie under it. In a narrower one its name needs the room.
const LEAST_COUNT: f32 = 100.;
/// From the end of a clip to its words.
const PAD: f32 = 8.;
/// The same where the handle of a fade stands on the line of the words.
const PAD_HANDLE: f32 = 18.;
/// From the corner of a clip to the mark of an AI.
const MARK_IN: f32 = 5.;

/// How strong a clip in the hand is.
const O_HAND: f32 = 0.9;

/// What a lane draws of its clips.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    /// Small pictures over a line with the name.
    Pictures,
    /// The words of a title at their large size.
    Title,
    /// A wave, with the name above it when there is room.
    Sound,
    /// One line of words.
    Line,
}

fn form(l: &Lane) -> Form {
    let large = matches!(l.row, Row::Folded { line: false, .. } | Row::Track { large: true, .. });
    match l.row.role() {
        role if role.kind() == TrackKind::Audio => Form::Sound,
        _ if is_large_picture(l) => Form::Pictures,
        TrackRole::Title if large => Form::Title,
        _ => Form::Line,
    }
}

/// What lies over the clips of a lane. The clips of all lanes are drawn first, in one layer, and this after them.
#[derive(Default)]
pub struct Over {
    quads: Vec<PaintQuad>,
    /// The clips with an outline.
    rings: Vec<(Id, Area)>,
}

pub fn lane(sc: &Scene, l: &Lane, place: Area, store: &mut Store, window: &mut Window, cx: &mut App) -> Over {
    let clips = Clips::of(&sc.film, l.row);
    let form = form(l);
    let (from, to) = sc.view.range();
    let (left, y): (f32, f32) = (place.left().into(), place.top().into());
    // Clips narrower than a pixel share one, so that a far zoom of a long film stays quick.
    let mut full = f32::MIN;
    let mut i = clips.first_after(from);
    let mut over = Over::default();
    while let Some(s) = clips.get(i).filter(|s| s.start < to) {
        let (xa, xb) = (sc.view.at(s.start as f64), sc.view.at(s.end as f64));
        i += 1;
        if xb - xa < 3. {
            if xb.ceil() > full {
                full = xb.ceil().max(xa + 1.);
                let on = sc.chosen.contains(&s.clip.id);
                let p = paint_of(sc, &s);
                // The end of a clip that looks out from under another one has no edge of its own.
                let color = if s.ends().0 { p.edge.unwrap_or(p.fill) } else { p.fill };
                quad(area(left + xa, y, (xb - xa).max(1.), l.height), if on { sc.t.hand } else { color }, window);
                // Everything that ends before the next pixel would be drawn over this one.
                i = i.max(clips.first_after(sc.view.frame(full - 1.).floor() as i64));
            }
            continue;
        }
        full = xb;
        let (xa, xb) = (xa.round(), xb.round());
        let b = area(left + xa, y, xb - xa - if xb - xa > 6. { 1. } else { 0. }, l.height);
        clip(sc, &s, l, form, b, store, &mut over.quads, window, cx);
        if sc.chosen.contains(&s.clip.id) || sc.lifted.contains(&s.clip.id) || sc.ai.edited.contains(&s.clip.id) {
            over.rings.push((s.clip.id, b));
        }
    }
    if form == Form::Sound && matches!(l.row, Row::Folded { .. }) {
        store.waves.paint_sum(sc, l, place, window);
    }
    over
}

/// The second part of a lane: marks and veils, transitions, and the outlines of what is selected or edited.
pub fn over(sc: &Scene, l: &Lane, place: Area, over: Over, window: &mut Window) {
    over.quads.into_iter().for_each(|q| window.paint_quad(q));
    cuts(sc, l, place, window);
    let pictures = form(l) == Form::Pictures;
    for (id, b) in over.rings {
        // The outline goes around the small pictures; the line with the name lies under it.
        let tall = if pictures { l.height - f32::from(sc.z.h_t_name) } else { l.height };
        let ring = area(b.left().into(), b.top().into(), b.size.width.into(), tall);
        if sc.ai.edited.contains(&id) {
            edited(ring, &sc.t, pictures, window);
        }
        if sc.lifted.contains(&id) {
            // The whole clip, as far as it will lie there.
            selected(b, &sc.t, window);
        } else if sc.chosen.contains(&id) {
            let end = sc.end.filter(|e| e.0 == id).map(|e| e.1);
            if pictures {
                grips(sc, ring, end, window);
            } else if let Some(e) = end {
                let x = if e == Edge::Start { ring.left() } else { ring.right() - px(4.) };
                quad(area(x.into(), ring.top().into(), 4., tall), sc.t.hand, window);
            }
            selected(ring, &sc.t, window);
        }
    }
}

/// The two ends of a selected picture, to grab them. When one of them is selected the other steps back.
fn grips(sc: &Scene, b: Area, end: Option<Edge>, window: &mut Window) {
    let (left, top, w, tall): (f32, f32, f32, f32) = (b.left().into(), b.top().into(), b.size.width.into(), b.size.height.into());
    if w <= GRIP * 3. {
        return;
    }
    for (x, start) in [(left, true), (left + w - GRIP, false)] {
        let r = if start { Corners { top_left: R_SEL, bottom_left: R_SEL, ..Default::default() } } else { Corners { top_right: R_SEL, bottom_right: R_SEL, ..Default::default() } };
        let rests = end.is_some_and(|e| (e == Edge::Start) != start);
        window.paint_quad(fill(area(x, top, GRIP, tall), if rests { sc.t.hand.opacity(O_OFF) } else { sc.t.hand }).corner_radii(r));
        let line = (tall / 5.).round();
        quad(area(x + 4., top + ((tall - line) / 2.).round(), 1., line), sc.t.faint, window);
    }
}

fn paint_of(sc: &Scene, s: &Seen) -> ClipPaint {
    let plain = matches!(s.clip.content, Content::Null | Content::Camera);
    sc.t.clip_paint((!plain).then(|| sc.film.kind(s.track, s.clip)), sc.look)
}

/// The name a clip goes by: what a title or a caption says, and the name of everything else.
pub fn name_of(film: &Film, c: &Clip) -> SharedString {
    if let Some(w) = film.title(c) {
        let words = w.replace('\n', " ");
        return if words.trim().is_empty() { c.name.clone().into() } else { words.into() };
    }
    let says = matches!(c.content, Content::Caption { .. } | Content::Generator { .. });
    let words = c.params.get("text").filter(|_| says).map(|p| p.value.text().replace('\n', " "));
    words.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| crate::names::clip_name(&film.project, c)).into()
}

#[allow(clippy::too_many_arguments)]
fn clip(sc: &Scene, s: &Seen, l: &Lane, form: Form, b: Area, store: &mut Store, over: &mut Vec<PaintQuad>, window: &mut Window, cx: &mut App) {
    let (t, z) = (&sc.t, &sc.z);
    let c = s.clip;
    let paint = paint_of(sc, s);
    let (left, y, w): (f32, f32, f32) = (b.left().into(), b.top().into(), b.size.width.into());
    let radius = if w > 8. { R_CLIP } else { px(1.) };
    let media = match c.content {
        Content::Media { media } => Some(media),
        _ => None,
    };
    let missing = media.is_some_and(|m| store.thumbs.offline(&sc.session, m));
    let (starts, _) = s.ends();
    let open = matches!(l.row, Row::Track { .. });
    let off = silent(&sc.film.sequence, s.track) || !c.enabled;
    let held = sc.over == Some(c.id) || sc.chosen.contains(&c.id);
    let lifted = sc.lifted.contains(&c.id);
    if lifted {
        window.paint_drop_shadows(b, radius.into(), &t.shadow_float.boxes());
    }
    window.paint_quad(fill(b, paint.fill).corner_radii(radius));

    // The band with the words, and what lies above or under it.
    let name_tall = f32::from(z.h_t_name);
    let (band, words) = match form {
        Form::Pictures => {
            let room = area(left, y, w, l.height - name_tall);
            if missing {
                window.paint_quad(fill(room, t.blk).corner_radii(corners(radius, px(0.))));
            } else if sc.thumbnails && w > 4. {
                tiles(sc, s, room, store, window);
            }
            ((y + l.height - name_tall, name_tall), true)
        }
        Form::Sound => {
            let (top, tall) = wave_area(l.height);
            let room = area(left, y + top, w, tall);
            // The wave starts where the clip does, also when a part of the clip lies under another.
            let whole = area(left - ((s.start - c.start) as f64 * sc.view.ppf) as f32, y + top, (c.duration as f64 * sc.view.ppf) as f32, tall);
            if missing {
                quad(room, t.blk, window);
            } else if let (true, Some(m)) = (sc.waveforms, sounds_from(&sc.film.project, c))
                && (open || off)
            {
                // What is switched off is no part of the sum of a folded group and is drawn alone.
                store.waves.paint(sc, c, m, whole, paint.wave, window);
            }
            // In a folded group the line stands where a clip sounds alone.
            if (open || s.under == 0 && s.ends() == (true, true)) && l.height >= NAMED {
                let keys: Vec<i64> = sc.selection.keys.iter().filter(|k| k.0 == c.id && k.1 == "audio.volume").map(|k| k.2).collect();
                waves::volume_line(sc, c, whole, room.intersect(&window.content_mask().bounds), &paint, held, &keys, over);
            }
            // In a lane too low for a name the tip says it. In a folded group a name stands where a clip sounds alone.
            ((y, if l.height >= NAMED { SOUND_NAME } else { l.height }), l.height >= NAMED && s.under == 0)
        }
        _ => ((y, l.height), true),
    };
    if let (Some(edge), true) = (paint.edge, starts && w > 3.) {
        let (b, r) = if form == Form::Pictures { (area(left, band.0, w, band.1), px(0.)) } else { (b, radius) };
        kind_edge(b, r, edge, window);
    }
    label(sc, s, l, form, b, band, words, missing, &paint, over, window, cx);

    if off {
        // The same as drawing all of it at that strength on its lane.
        over.push(fill(b, t.lane.opacity(1. - O_OFF)));
    }
    if lifted {
        // In the hand a clip lets a little of the lane through.
        over.push(fill(b, t.lane.opacity(1. - O_HAND)));
    }
    if sc.over == Some(c.id) && !sc.chosen.contains(&c.id) {
        over.push(fill(b, t.text.opacity(0.05)).corner_radii(radius));
    }
    if let (true, Some((ends, top))) = (held && !s.track.locked, handles(&sc.view, l, s)) {
        for x in ends.into_iter().flatten() {
            waves::dot((f32::from(b.left()) - sc.view.at(s.start as f64).round() + x, y + top), 6., sc, over);
        }
    }
}

/// The words of a clip, with everything small that stands beside them. They stay in sight while the start of the clip
/// is scrolled away.
#[allow(clippy::too_many_arguments)]
fn label(sc: &Scene, s: &Seen, l: &Lane, form: Form, b: Area, band: (f32, f32), words: bool, missing: bool, paint: &ClipPaint, over: &mut Vec<PaintQuad>, window: &mut Window, cx: &mut App) {
    let (t, z, c) = (&sc.t, &sc.z, s.clip);
    let (left, w): (f32, f32) = (b.left().into(), b.size.width.into());
    let seen = f32::from(window.content_mask().bounds.left());
    let handle = matches!(form, Form::Title | Form::Line) && handles(&sc.view, l, s).is_some_and(|h| h.0[0].is_some());
    let mut x = left.max(seen) + if handle { PAD_HANDLE } else { PAD };
    let mut right = (left + w).min(f32::from(window.content_mask().bounds.right())) - PAD;
    let line = band.0 + (band.1 - 16.) / 2.;
    let mono = z.label.number();

    let marked = sc.ai.made.contains(&c.id) && w > f32::from(z.mark) + MARK_IN * 2.;
    if marked {
        let on_pictures = form == Form::Pictures;
        // Clear of the grip and of the handle of the fade.
        let aside = if on_pictures && sc.chosen.contains(&c.id) { (GRIP, GRIP) } else { (0., 0.) };
        let at = (if on_pictures { left + aside.0 } else { left.max(seen) } + MARK_IN, f32::from(b.top()) + aside.1 + MARK_IN);
        let mark = area(at.0, at.1, z.mark.into(), z.mark.into());
        if on_pictures || !t.dark {
            over.push(fill(super::pen::grown(mark, 1.), t.ai_edge));
        }
        over.push(fill(mark, t.ai_bg));
        if !on_pictures {
            x = at.0 + f32::from(z.mark) + MARK_IN;
        }
    }
    // How far it is out of step with its picture. A click brings the two together.
    if let Some((bx, top, wide, tall)) = apart_place(&sc.film, &sc.view, l, s) {
        let words = Figures::new(&crate::timeline::step::word(sc.film.apart(c.id).map_or(0, |a| a.frames)), mono, window);
        let place = area(left - sc.view.at(s.start as f64).round() + bx, f32::from(b.top()) + top, wide, tall);
        window.paint_quad(fill(place, t.peak).corner_radii(R_CLIP));
        let at = (f32::from(place.left()) + (wide - words.wide) / 2., f32::from(place.top()) + (tall - 16.) / 2.);
        words.write(t.blk, at, 16., window, cx);
        right = right.min(f32::from(place.left()) - 6.);
    }
    // A low lane of sound has room for the wave only.
    if w < LEAST_NAME || (form == Form::Sound && band.1 > SOUND_NAME) {
        sc.cut.borrow_mut().insert(c.id);
        return;
    }
    // At the right end: how many clips lie under this one, and how long a picture is.
    let mut aside = |words: &str, gap: f32, window: &mut Window, cx: &mut App| {
        let words = Figures::new(words, mono, window);
        // Of a clip at the edge of the view only a few pixels can be seen.
        if right - words.wide - PAD <= x {
            return;
        }
        right -= words.wide;
        words.write(paint.faint, (right, line), 16., window, cx);
        right -= gap;
    };
    let long = form == Form::Pictures && w > LEAST_LENGTH;
    if s.under > 0 && w > LEAST_COUNT {
        aside(&format!("+{}", s.under), if long { 12. } else { 6. }, window, cx);
    }
    if long {
        aside(&time_name(sc.film.sequence.settings.rate.seconds(c.duration)), 8., window, cx);
    }
    if missing && right - x > 8. {
        let dot = 8.;
        over.push(fill(area(x, band.0 + ((band.1 - dot) / 2.).round(), dot, dot), t.peak).corner_radii(px(dot / 2.)));
        x += dot + 6.;
    }
    if !words {
        sc.cut.borrow_mut().insert(c.id);
        return;
    }
    let speed = speed_words(c).map(|s| Figures::new(&s, mono, window));
    let wide = speed.as_ref().map_or(0., |s| s.wide + 6.);
    // The speed is worth more than the end of a long name.
    let beside = if right - x - wide > 32. { wide } else { 0. };
    let on = sc.chosen.contains(&c.id);
    let (ty, color) = match form {
        Form::Title => (z.cliptitle, paint.text),
        _ if sc.film.kind(s.track, c) == TrackRole::Title => (z.label, paint.text),
        _ => (z.label, if on { paint.text } else { paint.dim }),
    };
    let tall = f32::from(ty.line);
    let name = name_of(&sc.film, c);
    let (long, whole) = write_in(name, ty, color, (x, band.0 + (band.1 - tall) / 2.), right - x - beside, tall, window, cx);
    if whole { &sc.whole } else { &sc.cut }.borrow_mut().insert(c.id);
    if let (Some(speed), true) = (speed, beside > 0.) {
        speed.write(paint.faint, (x + long + 6., line), 16., window, cx);
    }
}

/// "50 %", and a word where no one number says it. None at the normal speed.
fn speed_words(c: &Clip) -> Option<String> {
    let s = &c.speed;
    let share = || format!("{} %", crate::ui::show_number(s.rate * 100., 1));
    if s.freeze {
        Some("still".into())
    } else if s.ramp.as_ref().is_some_and(|r| !r.keys.is_empty()) {
        Some("ramp".into())
    } else if s.reverse {
        Some(if s.rate == 1. { "backwards".into() } else { format!("backwards {}", share()) })
    } else {
        ((s.rate - 1.).abs() > 1e-6).then(share)
    }
}

/// Pictures side by side, each showing the moment it stands at, with round corners at the top.
fn tiles(sc: &Scene, s: &Seen, room: Area, store: &mut Store, window: &mut Window) {
    let c = s.clip;
    let Content::Media { media: id } = c.content else { return inner_tiles(sc, s, room, store, window) };
    let Some(m) = sc.film.project.media(id).filter(|m| m.kind != MediaKind::Audio) else { return };
    let aspect = m.info.width.max(1) as f32 / m.info.height.max(1) as f32;
    let tall: f32 = room.size.height.into();
    let wide = (tall * aspect).clamp(14., 400.).round();
    let v = &sc.view;
    let rate = sc.film.sequence.settings.rate;
    let moment = |from: f64, to: f64| media::moment(&sc.film.project, rate, c, from, to);
    // The pictures stand still in their clip, also where a folded group shows only a part of it.
    let left = f32::from(room.left()) - ((s.start - c.start) as f64 * v.ppf) as f32;
    let mask = window.content_mask().bounds.intersect(&room);
    let mut i = ((f32::from(mask.left()) - left) / wide).floor().max(0.);
    while left + i * wide < f32::from(mask.right()) {
        let (from, to) = (i as f64 * wide as f64 / v.ppf, (i as f64 + 1.) * wide as f64 / v.ppf);
        // The first and the last frame of the file under this picture.
        let stretch = || {
            let at = |f: f64| moment(f, f).map_or(0, |m| m.frame);
            let (a, b) = (at(from), at(to));
            (a.min(b), a.max(b))
        };
        let guest = |f: f64| moment(f, f).and_then(|x| store.guests.picture(id, x.frame as f64 / m.info.rate.fps().max(1.)));
        if let Some(img) = guest(from).or_else(|| moment(from, to).and_then(|m| store.thumbs.get_at(&sc.session, m, stretch))) {
            tile(&img, area(left + i * wide, room.top().into(), wide, tall), room, window);
        }
        i += 1.;
    }
}

/// The same for a compound clip and for cameras, whose files change along the clip.
fn inner_tiles(sc: &Scene, s: &Seen, room: Area, store: &mut Store, window: &mut Window) {
    let (c, p, film) = (s.clip, &sc.film.project, &sc.film.sequence.settings);
    let tall: f32 = room.size.height.into();
    let wide = (tall * film.width.max(1) as f32 / film.height.max(1) as f32).clamp(14., 400.).round();
    let left = f32::from(room.left()) - ((s.start - c.start) as f64 * sc.view.ppf) as f32;
    let mask = window.content_mask().bounds.intersect(&room);
    let mut i = ((f32::from(mask.left()) - left) / wide).floor().max(0.);
    while left + i * wide < f32::from(mask.right()) {
        let (from, to) = (i as f64 * wide as f64 / sc.view.ppf, (i as f64 + 1.) * wide as f64 / sc.view.ppf);
        if let Some(m) = inside(p, film.rate, c, from, to, 4)
            && let Some(img) = store.thumbs.get_at(&sc.session, m, || (m.frame, m.frame + m.step))
        {
            tile(&img, area(left + i * wide, room.top().into(), wide, tall), room, window);
        }
        i += 1.;
    }
}

/// The moment of a file that a clip shows between two of its frames, also through films inside films.
fn inside(p: &Project, rate: Rate, c: &Clip, from: f64, to: f64, deep: u8) -> Option<media::Moment> {
    let Content::Sequence { sequence } = c.content else { return media::moment(p, rate, c, from, to) };
    let inner = p.sequence(sequence).filter(|x| deep > 0 && !x.title)?;
    let (map, inner_rate) = (c.time_map(rate), inner.settings.rate);
    let (a, b) = (map.at(from).max(0.) * inner_rate.fps(), map.at(to).max(0.) * inner_rate.fps());
    let tracks: Vec<_> = inner.visible_tracks().filter(|t| t.kind == TrackKind::Video).collect();
    tracks.iter().rev().filter_map(|t| t.clip_at(a as i64).filter(|x| x.enabled)).find_map(|x| {
        let start = x.start as f64;
        inside(p, inner_rate, x, a - start, b.max(a) - start, deep - 1)
    })
}

/// One small picture in its place, as far as its clip goes.
fn tile(img: &Arc<RenderImage>, place: Area, room: Area, window: &mut Window) {
    let part = place.intersect(&room);
    if part.size.width <= px(0.) {
        return;
    }
    let s = img.size(0);
    let shape = (s.width.0 as f32, s.height.0 as f32);
    let scale = (f32::from(place.size.width) / shape.0).max(f32::from(place.size.height) / shape.1);
    let whole = gpui::Bounds::centered_at(place.center(), gpui::size(px(shape.0 * scale), px(shape.1 * scale)));
    let at = |edge: bool| if edge { R_CLIP } else { px(0.) };
    let radii = Corners { top_left: at(part.left() == room.left()), top_right: at(part.right() == room.right()), ..Default::default() };
    window.paint_image(part, whole, radii, img.clone(), 0, false).ok();
}

#[cfg(test)]
mod tests {
    use vv_core::edit::{NewClip, Placement};
    use vv_core::model::MediaItem;
    use vv_core::{Command, ops};

    use super::*;

    #[test]
    fn a_compound_clip_shows_what_is_inside_it() {
        let mut p = Project::new("Test");
        let mut file = MediaItem { id: 900, name: "Bird".into(), path: "/none".into(), kind: MediaKind::Video, ..blank() };
        file.info.duration = 20.;
        file.info.has_video = true;
        file.info.rate = p.active().settings.rate;
        p.media = vec![Arc::new(file)];
        p.next_id = 1000;
        let track = p.active().tracks_of(TrackKind::Video).next().unwrap().id;
        let clip = NewClip { duration: Some(48), src_in: 2., ..NewClip::new(Content::Media { media: 900 }, 0) };
        let id = ops::apply(&mut p, &Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap().created[0];
        let plain = inside(&p, p.active().settings.rate, p.active().find_clip(id).unwrap().1, 24., 25., 4).unwrap();
        ops::apply(&mut p, &Command::Nest { ids: vec![id], name: "Nest".into(), title: false }).unwrap();
        let s = p.active();
        let (_, nest) = s.tracks.iter().flat_map(|t| t.clips.iter().map(move |c| (t, c))).next().unwrap();
        assert!(matches!(nest.content, Content::Sequence { .. }));
        let seen = inside(&p, s.settings.rate, nest, 24., 25., 4).unwrap();
        assert_eq!((seen.media, seen.frame), (900, plain.frame), "the same picture as before it was nested");
        assert!(inside(&p, s.settings.rate, nest, 24., 25., 0).is_none(), "films inside films end somewhere");
    }

    fn blank() -> MediaItem {
        MediaItem {
            id: 0,
            name: String::new(),
            path: Default::default(),
            kind: MediaKind::Video,
            info: Default::default(),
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
}
