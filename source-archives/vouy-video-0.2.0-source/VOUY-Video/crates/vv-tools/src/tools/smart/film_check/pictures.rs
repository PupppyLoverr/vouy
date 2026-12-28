//! Two faults that need more than small frames of the film: black bars inside the files, and words that do not stand out.

use std::collections::BTreeMap;
use std::sync::Arc;
use vv_core::{Clip, Content, Id, MediaKind, Project, Rate, Sequence, Track, TrackKind, Value};
use vv_engine::Session;
use vv_frame::Frame;
use vv_render::watch::{self, Stands};

/// Frame, kind, message and whether it is serious.
pub type Found = (i64, &'static str, String, bool);

/// Draws a frame of a project: sequence, frame, scale, and whether empty places stay transparent.
type Render<'a> = &'a (dyn Fn(&Project, Id, i64, f32, bool) -> Frame + Sync);

/// Most files, and most titles and captions, that are looked at.
const FILES: usize = 60;
const WORDS: usize = 80;

/// Bars that are part of a file and that the film shows.
pub fn burnt_bars(session: &Session, p: &Project, s: &Sequence, seen: &watch::Report, render: Render) -> Vec<Found> {
    let mut files: BTreeMap<Id, Vec<(i64, f64, [f32; 2])>> = BTreeMap::new();
    let lit: Vec<(i64, [f32; 2])> = seen.bars.iter().filter_map(|(f, b)| b.map(|b| (*f, b))).collect();
    for (f, b) in &lit {
        for (m, at) in watch::files_at(p, s, *f) {
            files.entry(m).or_default().push((*f, at, *b));
        }
    }
    // Footage without a single frame with bars has none to show.
    files.retain(|m, v| p.media(*m).is_some_and(|m| m.kind != MediaKind::Audio && !m.info.has_alpha) && v.iter().filter(|x| x.2 != [0.0; 2]).count() * 2 > v.len());
    let files: Vec<_> = files.into_iter().take(FILES).collect();
    let whole = lit.iter().filter(|(_, b)| b.iter().any(|v| *v > 0.0)).count() * 10 > lit.len() * 9;
    session.spread(files.len(), &|i| {
        let (id, frames) = &files[i];
        let m = p.media(*id)?;
        // The file alone, in a frame of its own shape. What is black there comes from the file.
        let mut alone = p.clone();
        let mut own = s.clone();
        let k = 320.0 / m.info.width.max(m.info.height).max(1) as f64;
        (own.settings.width, own.settings.height) = (((m.info.width as f64 * k).round() as u32).max(16), ((m.info.height as f64 * k).round() as u32).max(16));
        own.settings.background = "#ff00ff".into();
        let looks = 6.min(frames.len());
        let mut found: Vec<[f32; 2]> = vec![];
        for n in 0..looks {
            let mut c = Clip::new(1, m.name.clone(), Content::Media { media: *id }, 0, 1);
            c.src_in = frames[n * frames.len() / looks].1.max(0.0);
            let mut t = Track::new(2, TrackKind::Video, "V");
            t.clips = vec![Arc::new(c)];
            own.tracks = vec![Arc::new(t)];
            alone.sequences = vec![Arc::new(own.clone())];
            let l = watch::Look::of(&render(&alone, own.id, 0, 1.0, false));
            if !l.black() {
                found.push(watch::pairs(l.bars));
            }
        }
        let first = *found.first()?;
        let same = |b: &[f32; 2]| (b[0] - first[0]).abs() < 0.015 && (b[1] - first[1]).abs() < 0.015;
        if first == [0.0; 2] || !found.iter().all(same) {
            return None;
        }
        let at = frames.iter().find(|x| x.2 != [0.0; 2])?;
        let sides = match (first[0] > 0.0, first[1] > 0.0) {
            (true, true) => "on all four sides",
            (true, false) => "above and below",
            _ => "left and right",
        };
        let part = 1.0 - (1.0 - 2.0 * at.2[0]) * (1.0 - 2.0 * at.2[1]);
        let zoom = (100.0 / (1.0 - 2.0 * first[0].max(first[1]))).ceil();
        let serious = !whole && (part >= 0.2 || first.iter().all(|v| *v > 0.0));
        let more = if whole { " The whole film has bars, so it may be meant." } else { "" };
        let message = format!("The file '{}' has black bars of its own {sides}. They cover {:.0}% of the frame at {}. Enlarge the clip by {:.0}% to push them out.{more}", m.name, part * 100.0, watch::place(s.settings.rate, at.0), zoom - 100.0);
        Some((at.0, "bars", message, serious))
    })
}

struct Text {
    /// The clip, and before it the clips that show the sequences it lies in.
    path: Vec<(Id, Id)>,
    /// When it is on screen.
    from: i64,
    to: i64,
    words: String,
    /// At a frame of the clip.
    color: Box<dyn Fn(i64) -> [f32; 3] + Send + Sync>,
}

/// All titles and captions, also in sequences that play at normal speed. `map` gives the frame of the film for a frame of `s`.
fn texts(p: &Project, s: &Sequence, path: &[(Id, Id)], shift: i64, span: (i64, i64), rate: Rate, out: &mut Vec<Text>) {
    for t in s.tracks.iter().filter(|t| !t.hidden && t.kind != TrackKind::Audio) {
        for c in t.clips.iter().filter(|c| c.enabled) {
            let (from, to) = ((c.start + shift).max(span.0), (c.end() + shift).min(span.1));
            if to <= from {
                continue;
            }
            let path: Vec<_> = path.iter().copied().chain([(s.id, c.id)]).collect();
            match &c.content {
                Content::Sequence { sequence } if path.len() < 4 && c.speed.is_normal() => {
                    if let Some(n) = p.sequence(*sequence).filter(|n| n.settings.rate == rate) {
                        texts(p, n, &path, c.start + shift - rate.frames(c.src_in), (from, to), rate, out);
                    }
                }
                Content::Generator { kind } if kind == "title" => {
                    let is = |key: &str, v: &str| c.params.get(key).is_some_and(|q| q.value.text() == v);
                    let hollow = c.params.get("stroke_only").is_some_and(|q| q.value == Value::Bool(true));
                    let words = c.text().unwrap_or_default();
                    // Letters of two colours, or without a filling, are drawn things and not only read.
                    if words.trim().is_empty() || is("fill", "gradient") || hollow {
                        continue;
                    }
                    let (color, fps) = (c.params.get("color").cloned(), rate.fps());
                    let color = move |f: i64| color.as_ref().map_or([1.0; 3], |q| rgb(&q.at(f as f64, fps)));
                    out.push(Text { path, from, to, words, color: Box::new(color) });
                }
                Content::Caption { .. } => {
                    let color = c.params.get("color").or_else(|| t.style.get("color")).map_or([1.0; 3], |q| rgb(&q.value));
                    out.push(Text { path, from, to, words: c.text().unwrap_or_else(|| c.name.clone()), color: Box::new(move |_| color) });
                }
                _ => {}
            }
        }
    }
}

fn rgb(v: &Value) -> [f32; 3] {
    let c = v.color();
    [c[0], c[1], c[2]]
}

/// The film with nothing but one clip in it. The others stay as they are for the clips that hang on them.
fn only(p: &Project, path: &[(Id, Id)]) -> Project {
    let mut p = p.clone();
    for (s, clip) in path {
        let Some(s) = p.sequences.iter_mut().find(|x| x.id == *s) else { continue };
        let s = Arc::make_mut(s);
        for t in &mut s.tracks {
            let t = Arc::make_mut(t);
            for c in t.clips.iter_mut().filter(|c| c.id != *clip && c.enabled && !matches!(c.content, Content::Null | Content::Camera)) {
                Arc::make_mut(c).enabled = false;
            }
        }
    }
    p
}

/// The film with one clip of words in the opposite of its colour.
fn painted(p: &Project, path: &[(Id, Id)], color: [f32; 3]) -> Project {
    let mut p = p.clone();
    if let Some((s, clip)) = path.last()
        && let Some(s) = p.sequences.iter_mut().find(|x| x.id == *s)
    {
        for t in &mut Arc::make_mut(s).tracks {
            for c in Arc::make_mut(t).clips.iter_mut().filter(|c| c.id == *clip) {
                Arc::make_mut(c).params.insert("color".into(), if color.iter().sum::<f32>() > 1.5 { "#000000" } else { "#ffffff" }.into());
            }
        }
    }
    p
}

/// Titles and captions that hardly stand out from the picture. Also how many were judged, and how many there are. None when
/// `go_on` said stop.
pub fn faint_words(session: &Session, p: &Project, s: &Sequence, render: Render, go_on: &(dyn Fn() -> bool + Sync)) -> Option<(Vec<Found>, usize, usize)> {
    let mut all = vec![];
    texts(p, s, &[], 0, (0, s.duration()), s.settings.rate, &mut all);
    let count = all.len();
    let chosen: Vec<&Text> = if count <= WORDS { all.iter().collect() } else { (0..WORDS).map(|i| &all[i * count / WORDS]).collect() };
    let scale = (960.0 / s.settings.width.max(s.settings.height).max(1) as f32).min(1.0);
    let judged = session.spread(chosen.len(), &|i| {
        if !go_on() {
            return None;
        }
        let t = chosen[i];
        let alone = only(p, &t.path);
        let look = |part: f64, sure: bool| -> Option<Stands> {
            let f = t.from + ((t.to - t.from - 1) as f64 * part) as i64;
            let words = render(&alone, s.id, f, scale, true);
            // Before the first letter has come there is nothing to judge.
            words.pixels().iter().any(|p| p[3] > 0.8).then(|| ())?;
            let color = (t.color)(f - t.from);
            let film = render(p, s.id, f, scale, false);
            let v = watch::stands_out(&film, &words, None, color)?;
            if !sure || v.lost < 0.4 {
                return Some(v);
            }
            let other = render(&painted(p, &t.path, color), s.id, f, scale, false);
            watch::stands_out(&film, &words, Some(&other), color)
        };
        let faint = |v: &Option<Stands>| v.is_some_and(|v| v.lost >= 0.4);
        let mid = look(0.5, true);
        // Only words that are faint for most of their time are named.
        let (found, seen) = if faint(&mid) { ([0.3, 0.75].iter().filter(|x| faint(&look(**x, false))).count() > 0, mid) } else { (false, mid) };
        Some((found, seen, i))
    });
    if judged.len() < chosen.len() {
        return None;
    }
    // Copies of the same words behind a readable one give it depth. Copies that are all faint are named once.
    let (mut judged, mut told) = (judged, vec![]);
    let same = |a: &Text, b: &Text| a.words == b.words && a.from < b.to && b.from < a.to;
    let clear: Vec<usize> = judged.iter().filter(|j| !j.0 && j.1.is_some()).map(|j| j.2).collect();
    for j in judged.iter_mut().filter(|j| j.0) {
        j.0 = !clear.iter().chain(&told).any(|k| same(chosen[*k], chosen[j.2]));
        if j.0 {
            told.push(j.2);
        }
    }
    let found = judged.into_iter().filter(|j| j.0).filter_map(|(_, seen, i)| {
        let (t, v) = (chosen[i], seen?);
        let words: String = t.words.split_whitespace().collect::<Vec<_>>().join(" ");
        let short: String = if words.chars().count() > 30 { words.chars().take(29).chain(['…']).collect() } else { words };
        let what = if v.pale { "pale words on a bright picture" } else { "dark words on a dark picture" };
        let message = format!("'{short}' is hard to read at {}: {what}, with a contrast of {:.1} to 1. Give the words a shadow or a box, or change their colour.", watch::place(s.settings.rate, t.from), v.contrast);
        Some((t.from, "words_faint", message, v.contrast < 1.4 && v.lost > 0.6))
    });
    Some((found.collect(), chosen.len(), count))
}
