//! Ready arrangements for several pictures at once: side by side, one above the other, small in a corner, a grid and thirds.
//! The table says where each picture goes in a wide, a square and a tall film. [`apply`] turns a choice into commands.

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use vv_core::edit::{Edge, Placement};
use vv_core::{Clip, Command, Content, Editor, Id, MediaKind, Param, Project, Sequence, TrackKind, Value};

/// Where one picture goes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    /// Left, top, right and bottom as parts of the frame. The picture fills it, and what is too much is cut off.
    Fill([f64; 4]),
    /// A small whole picture in a corner, above the others.
    Corner,
}

use Spot::{Corner as Small, Fill};

/// The places for one number of pictures, in the order in which the clips are given.
#[derive(Debug, Serialize)]
pub struct Set {
    pub wide: &'static [Spot],
    pub square: &'static [Spot],
    pub tall: &'static [Spot],
}

#[derive(Debug, Serialize)]
pub struct Arrangement {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// One for each number of pictures that it can hold.
    pub sets: &'static [Set],
}

const A: f64 = 1.0 / 3.0;
const B: f64 = 2.0 / 3.0;
const WHOLE: &[Spot] = &[Fill([0.0, 0.0, 1.0, 1.0])];
const COLUMNS_2: &[Spot] = &[Fill([0.0, 0.0, 0.5, 1.0]), Fill([0.5, 0.0, 1.0, 1.0])];
const ROWS_2: &[Spot] = &[Fill([0.0, 0.0, 1.0, 0.5]), Fill([0.0, 0.5, 1.0, 1.0])];
const COLUMNS_3: &[Spot] = &[Fill([0.0, 0.0, A, 1.0]), Fill([A, 0.0, B, 1.0]), Fill([B, 0.0, 1.0, 1.0])];
const ROWS_3: &[Spot] = &[Fill([0.0, 0.0, 1.0, A]), Fill([0.0, A, 1.0, B]), Fill([0.0, B, 1.0, 1.0])];
const OVER: &[Spot] = &[Fill([0.0, 0.0, 1.0, 1.0]), Small];
const LARGE_LEFT: &[Spot] = &[Fill([0.0, 0.0, B, 1.0]), Fill([B, 0.0, 1.0, 0.5]), Fill([B, 0.5, 1.0, 1.0])];
const LARGE_TOP: &[Spot] = &[Fill([0.0, 0.0, 1.0, 0.5]), Fill([0.0, 0.5, 0.5, 1.0]), Fill([0.5, 0.5, 1.0, 1.0])];
const GRID_4: &[Spot] = &[Fill([0.0, 0.0, 0.5, 0.5]), Fill([0.5, 0.0, 1.0, 0.5]), Fill([0.0, 0.5, 0.5, 1.0]), Fill([0.5, 0.5, 1.0, 1.0])];
const GRID_3_BY_2: &[Spot] =
    &[Fill([0.0, 0.0, A, 0.5]), Fill([A, 0.0, B, 0.5]), Fill([B, 0.0, 1.0, 0.5]), Fill([0.0, 0.5, A, 1.0]), Fill([A, 0.5, B, 1.0]), Fill([B, 0.5, 1.0, 1.0])];
const GRID_2_BY_3: &[Spot] =
    &[Fill([0.0, 0.0, 0.5, A]), Fill([0.5, 0.0, 1.0, A]), Fill([0.0, A, 0.5, B]), Fill([0.5, A, 1.0, B]), Fill([0.0, B, 0.5, 1.0]), Fill([0.5, B, 1.0, 1.0])];
const GRID_9: &[Spot] = &[
    Fill([0.0, 0.0, A, A]),
    Fill([A, 0.0, B, A]),
    Fill([B, 0.0, 1.0, A]),
    Fill([0.0, A, A, B]),
    Fill([A, A, B, B]),
    Fill([B, A, 1.0, B]),
    Fill([0.0, B, A, 1.0]),
    Fill([A, B, B, 1.0]),
    Fill([B, B, 1.0, 1.0]),
];

/// Every arrangement, in the order in which a list shows them.
pub const ALL: &[Arrangement] = &[
    Arrangement {
        id: "side_by_side",
        name: "Side by side",
        about: "Two pictures of the same size next to each other. In a tall film they stand one above the other, because halves would be too narrow.",
        sets: &[Set { wide: COLUMNS_2, square: COLUMNS_2, tall: ROWS_2 }],
    },
    Arrangement { id: "stacked", name: "One above the other", about: "Two pictures of the same size, the first one on top.", sets: &[Set { wide: ROWS_2, square: ROWS_2, tall: ROWS_2 }] },
    Arrangement { id: "corner", name: "Small in a corner", about: "The first picture fills the frame, the second one is small in a corner over it.", sets: &[Set { wide: OVER, square: OVER, tall: OVER }] },
    Arrangement {
        id: "thirds",
        name: "Thirds",
        about: "Three pictures of the same size: next to each other in a wide film, one above the other in a square or tall one.",
        sets: &[Set { wide: COLUMNS_3, square: ROWS_3, tall: ROWS_3 }],
    },
    Arrangement { id: "large_and_two", name: "One large, two small", about: "The first picture is large, the two others share the rest.", sets: &[Set { wide: LARGE_LEFT, square: LARGE_TOP, tall: LARGE_TOP }] },
    Arrangement {
        id: "grid",
        name: "Grid",
        about: "Four, six or nine pictures of the same size, row by row.",
        sets: &[
            Set { wide: GRID_4, square: GRID_4, tall: GRID_4 },
            Set { wide: GRID_3_BY_2, square: GRID_2_BY_3, tall: GRID_2_BY_3 },
            Set { wide: GRID_9, square: GRID_9, tall: GRID_9 },
        ],
    },
    Arrangement { id: "full", name: "Fill the frame", about: "One picture fills the frame again, after another arrangement.", sets: &[Set { wide: WHOLE, square: WHOLE, tall: WHOLE }] },
];

pub fn get(id: &str) -> Option<&'static Arrangement> {
    ALL.iter().find(|a| a.id == id)
}

impl Arrangement {
    /// The numbers of pictures that it can hold.
    pub fn pictures(&self) -> Vec<usize> {
        self.sets.iter().map(|s| s.wide.len()).collect()
    }

    /// The places for this many pictures in a film of this size.
    pub fn spots(&self, pictures: usize, width: f64, height: f64) -> Option<&'static [Spot]> {
        let s = self.sets.iter().find(|s| s.wide.len() == pictures)?;
        let shape = width / height.max(1.0);
        Some(if shape > 1.2 { s.wide } else if shape < 0.84 { s.tall } else { s.square })
    }

    /// Left, top, right and bottom of each picture as parts of the frame, to draw a small sign of the arrangement.
    pub fn sketch(&self, pictures: usize, width: f64, height: f64, corner: Corner) -> Option<Vec<[f64; 4]>> {
        let one = |s: &Spot| match s {
            Fill(b) => *b,
            Small => {
                let [l, t, r, b] = in_corner(width, height, [width, height], None, corner);
                [l / width, t / height, r / width, b / height]
            }
        };
        Some(self.spots(pictures, width, height)?.iter().map(one).collect())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl Corner {
    /// -1 is left or up, 1 is right or down.
    pub fn side(self) -> [f64; 2] {
        match self {
            Corner::TopLeft => [-1.0, -1.0],
            Corner::TopRight => [1.0, -1.0],
            Corner::BottomLeft => [-1.0, 1.0],
            Corner::BottomRight => [1.0, 1.0],
        }
    }
}

/// How large a picture in a corner is when nobody says otherwise, as a part of the frame. Narrow films need larger ones.
pub fn small_size(width: f64, height: f64) -> f64 {
    let shape = width / height.max(1.0);
    if shape > 1.2 { 0.32 } else if shape < 0.84 { 0.42 } else { 0.36 }
}

/// The middle of something in a corner or at a side, in pixels from the middle of the frame. `size` is what it covers in
/// pixels, `side` says where it goes: -1, 0 or 1 across and down. The margin is the same on both edges.
pub fn beside(width: f64, height: f64, size: [f64; 2], side: [f64; 2]) -> [f64; 2] {
    let margin = 0.04 * width.min(height);
    let at = |full: f64, own: f64, side: f64| (side * ((full - own) / 2.0 - margin).max(0.0)).round();
    [at(width, size[0], side[0]), at(height, size[1], side[1])]
}

/// The size of a picture in its own pixels. None for what is drawn at the size of the frame.
pub fn natural(project: &Project, content: &Content) -> Option<[f64; 2]> {
    let of = |id: Id| project.media(id).filter(|m| m.kind != MediaKind::Audio && m.info.width > 0 && m.info.height > 0).map(|m| [m.info.width as f64, m.info.height as f64]);
    match content {
        Content::Media { media } => of(*media),
        Content::Sequence { sequence } => project.sequence(*sequence).map(|s| [s.settings.width as f64, s.settings.height as f64]),
        Content::Multicam { multicam, angle } => project.multicam(*multicam).and_then(|m| m.angles.get(*angle)).and_then(|a| of(a.media)),
        _ => None,
    }
}

/// What a whole picture covers of a frame before it is scaled, in pixels.
pub fn covers(project: &Project, content: &Content, width: f64, height: f64) -> [f64; 2] {
    let n = natural(project, content).unwrap_or([width, height]);
    let k = (width / n[0]).min(height / n[1]);
    n.map(|v| v * k)
}

/// What to do.
#[derive(Clone, Debug, Default)]
pub struct Ask {
    /// The id of an arrangement.
    pub arrangement: String,
    /// The first clip gets the first place, and the others are shown while it is seen.
    pub clips: Vec<Id>,
    /// Pixels between the pictures.
    pub gap: f64,
    pub corner: Corner,
    /// Size of a picture in a corner, as a part of the frame.
    pub size: Option<f64>,
    /// Every picture keeps its sound. Otherwise only the first one that has sound is heard.
    pub all_sound: bool,
}

/// The commands for an arrangement, and what is worth knowing about it.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub commands: Vec<Command>,
    /// Where each clip goes: left, top, right and bottom in pixels of the frame.
    pub places: Vec<[f64; 4]>,
    pub notes: Vec<String>,
}

fn round(v: f64, k: f64) -> f64 {
    (v * k).round() / k
}

/// Where the main thing of a clip is, 0 to 1 across the picture.
fn focus(project: &Project, clip: &Clip) -> [f64; 2] {
    let shots = match clip.content {
        Content::Media { media } => project.media(media).and_then(|m| m.analysis.as_ref()).map(|a| &a.shots),
        _ => None,
    };
    let Some(s) = shots.and_then(|s| s.iter().find(|s| s.end > clip.src_in + 0.05)) else { return [0.5; 2] };
    let n = s.faces.len() as f64;
    if s.faces.is_empty() {
        return s.focus.map(f64::from);
    }
    // Room above a head matters less than the face itself.
    [s.faces.iter().map(|f| (f[0] + f[2] / 2.0) as f64).sum::<f64>() / n, s.faces.iter().map(|f| (f[1] + f[3] / 2.0) as f64).sum::<f64>() / n]
}

/// The place of a small picture that covers `full` pixels before it is made smaller.
fn in_corner(w: f64, h: f64, full: [f64; 2], size: Option<f64>, corner: Corner) -> [f64; 4] {
    // Pictures of any shape look equally large when they cover as much of the frame.
    let size = size.unwrap_or_else(|| small_size(w, h)).clamp(0.05, 0.9);
    let most = size.max(0.6);
    let k = (size * (w * h / (full[0] * full[1])).sqrt()).min(most * w / full[0]).min(most * h / full[1]);
    let own = full.map(|v| v * k);
    let at = beside(w, h, own, corner.side());
    let (x, y) = (w / 2.0 + at[0], h / 2.0 + at[1]);
    [x - own[0] / 2.0, y - own[1] / 2.0, x + own[0] / 2.0, y + own[1] / 2.0]
}

/// The place of each picture in pixels of the frame, with `gap` between those that meet.
fn boxes(project: &Project, s: &Sequence, spots: &[Spot], clips: &[Arc<Clip>], ask: &Ask) -> Vec<[f64; 4]> {
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let gap = ask.gap.clamp(0.0, w.min(h) / 8.0).round();
    let one = |spot: &Spot, c: &Arc<Clip>| match spot {
        Fill([l, t, r, b]) => {
            // Whole pixels, so that no line of the background shows between two pictures. The gap makes each as much smaller.
            let edge = |v: f64, full: f64| (v * (full + gap)).round();
            [edge(*l, w), edge(*t, h), edge(*r, w) - gap, edge(*b, h) - gap]
        }
        Small => {
            let full = covers(project, &c.content, w, h);
            in_corner(w, h, if quarters(c) % 2 == 1 { [full[1], full[0]] } else { full }, ask.size, ask.corner)
        }
    };
    spots.iter().zip(clips).map(|(s, c)| one(s, c)).collect()
}

/// The settings that bring a clip to a place, in pixels of the frame.
fn settings(project: &Project, s: &Sequence, c: &Clip, at: [f64; 4]) -> Vec<Command> {
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let n = natural(project, &c.content).unwrap_or([w, h]);
    let k = (w / n[0]).max(h / n[1]);
    let full = n.map(|v| v * k);
    let turn = quarters(c);
    // The place as the clip sees it before it is turned.
    let own = if turn % 2 == 1 { [at[3] - at[1], at[2] - at[0]] } else { [at[2] - at[0], at[3] - at[1]] };
    let scale = (own[0] / full[0]).max(own[1] / full[1]);
    let to = focus(project, c);
    // The part that shows, and where it begins, across and down.
    let part = [0, 1].map(|i| {
        let shown = (own[i] / (full[i] * scale)).min(1.0);
        (shown, if shown > 0.9999 { 0.0 } else { (to[i] - shown / 2.0).clamp(0.0, 1.0 - shown) })
    });
    let middle = [(at[0] + at[2] - w) / 2.0, (at[1] + at[3] - h) / 2.0];
    let off = [0, 1].map(|i| (part[i].1 + part[i].0 / 2.0 - 0.5) * full[i] * scale);
    let off = match turn {
        1 => [-off[1], off[0]],
        2 => [-off[0], -off[1]],
        3 => [off[1], -off[0]],
        _ => off,
    };
    let position = [0, 1].map(|i| round(middle[i] - off[i], 100.0));
    let crop = |v: f64| Value::from(round(v.max(0.0) * 100.0, 1e4));
    let list: [(&str, Value); 7] = [
        ("fit", "fill".into()),
        ("scale", [round(scale * 100.0, 1e4); 2].into()),
        ("position", position.into()),
        ("crop_left", crop(part[0].1)),
        ("crop_right", crop(1.0 - part[0].0 - part[0].1)),
        ("crop_top", crop(part[1].1)),
        ("crop_bottom", crop(1.0 - part[1].0 - part[1].1)),
    ];
    let mut out = vec![];
    for (key, value) in list {
        let path = format!("transform.{key}");
        let now: Option<&Param> = c.transform.get(key);
        if now.is_some_and(|p| p.expr.is_some()) {
            out.push(Command::SetExpression { clip: c.id, path: path.clone(), expression: None });
        }
        // A crop that is not there need not be set.
        if now.is_some() || !key.starts_with("crop") || value.num() > 0.0 {
            out.push(Command::SetParam { clip: c.id, path, value });
        }
    }
    // The place counts from the middle, and a turn that goes on would carry the picture out of it.
    for (key, value) in [("anchor", Value::from([0.0; 2])), ("rotation", 0.0.into()), ("rotation_x", 0.0.into()), ("rotation_y", 0.0.into())] {
        let Some(now) = c.transform.get(key).filter(|p| key == "anchor" || p.expr.is_some() || !p.keys.is_empty()) else { continue };
        let path = format!("transform.{key}");
        if now.expr.is_some() {
            out.push(Command::SetExpression { clip: c.id, path: path.clone(), expression: None });
        }
        out.push(Command::SetParam { clip: c.id, path, value });
    }
    out
}

/// How often a clip that stands on its side or on its head is turned by 90 degrees, 0 to 3. Any other turn is 0.
fn quarters(c: &Clip) -> i64 {
    let turn = c.transform.get("rotation").filter(|p| p.expr.is_none() && p.keys.is_empty()).map_or(0.0, |p| p.value.num().rem_euclid(360.0));
    if turn % 90.0 == 0.0 { (turn / 90.0) as i64 % 4 } else { 0 }
}

/// Whether a clip stands at an angle after it was arranged.
fn turned(c: &Clip) -> bool {
    let at = |k: &str, whole: f64| c.transform.get(k).is_some_and(|p| p.expr.is_none() && p.keys.is_empty() && p.value.num() % whole != 0.0);
    at("rotation", 90.0) || at("rotation_x", 360.0) || at("rotation_y", 360.0)
}

/// Works out an arrangement without changing anything. The commands belong into one undo step.
///
/// Clips that are seen at the same time already keep their time. The others come to the start of the first one, on tracks
/// above it, and the film closes up where they were. Longer ones end with the first clip.
pub fn apply(project: &Arc<Project>, ask: &Ask) -> Result<Plan, String> {
    let a = get(&ask.arrangement).ok_or_else(|| format!("There is no arrangement '{}'. There are: {}.", ask.arrangement, ALL.iter().map(|a| a.id).collect::<Vec<_>>().join(", ")))?;
    let mut e = Editor::new((**project).clone());
    let mut plan = Plan::default();
    let mut seen: Vec<Id> = vec![];
    let mut sequence = None;
    for id in &ask.clips {
        let (s, t, c) = project.find_clip(*id).ok_or_else(|| format!("There is no clip {id}."))?;
        if t.kind != TrackKind::Video || matches!(c.content, Content::Camera | Content::Null | Content::Adjustment) {
            return Err(format!("Clip {id} has no picture of its own."));
        }
        if seen.contains(id) {
            return Err(format!("Clip {id} is named twice."));
        }
        if *sequence.get_or_insert(s.id) != s.id {
            return Err("These clips are in different sequences.".into());
        }
        seen.push(*id);
    }
    let takes = a.pictures();
    if !takes.contains(&seen.len()) {
        let list: Vec<String> = takes.iter().map(|n| n.to_string()).collect();
        let other: Vec<&str> = ALL.iter().filter(|o| o.pictures().contains(&seen.len())).map(|o| o.id).collect();
        let hint = if other.is_empty() { String::new() } else { format!(" For {} there is {}.", seen.len(), other.join(", ")) };
        return Err(format!("{} takes {} clips, not {}.{hint}", a.name, list.join(" or "), seen.len()));
    }
    let sequence = sequence.ok_or("Give at least one clip.")?;
    let mut run = |e: &mut Editor, c: Command| -> Result<Vec<Id>, String> {
        let out = e.apply(c.clone()).map_err(|e| e.to_string())?;
        plan.commands.push(c);
        Ok(out.created)
    };
    let clip = |e: &Editor, id: Id| e.project().find_clip(id).map(|(_, t, c)| (t.id, c.clone())).ok_or_else(|| format!("Clip {id} is gone."));
    let settings_of = |e: &Editor| e.project().sequence(sequence).map(|s| (s.settings.width as f64, s.settings.height as f64)).unwrap_or((1.0, 1.0));
    let (w, h) = settings_of(&e);
    let spots = a.spots(seen.len(), w, h).ok_or("That arrangement has no such place.")?;

    let mut heard = has_sound(&e, sequence, seen[0]);
    let mut silent = vec![];
    for (id, spot) in seen.iter().zip(spots).skip(1) {
        let (_, first) = clip(&e, seen[0])?;
        let (home, c) = clip(&e, *id)?;
        let height = |e: &Editor, track: Id| e.project().sequence(sequence).and_then(|s| s.tracks_of(TrackKind::Video).position(|t| t.id == track)).unwrap_or(0);
        let base = clip(&e, seen[0])?.0;
        let together = home != base && c.start < first.end() && c.end() > first.start;
        if together && (*spot != Small || height(&e, home) > height(&e, base)) {
            heard |= has_sound(&e, sequence, *id);
            continue;
        }
        let (from, to) = (c.start, c.end());
        // Only where the film would show a hole does it close up, and only when the clip stood between two others.
        let squeezed = !together && e.project().sequence(sequence).is_some_and(|s| {
            let Some(t) = s.track(home) else { return false };
            let before = from == 0 || t.clips.iter().any(|o| o.end() == from);
            let after = t.clips.iter().any(|o| o.start == to);
            before && after && s.visible_tracks().filter(|o| o.kind == TrackKind::Video && o.id != home).all(|o| o.is_free(from, to, &[]))
        });
        let long = c.duration.min(first.duration);
        if !together && long < c.duration {
            run(&mut e, Command::Trim { id: *id, edge: Edge::End, to: from + long, ripple: false, linked: true })?;
        }
        let start = if together { from } else { first.start };
        // What is heard already stays as it is.
        let sounds = if together { vec![] } else { partners(&e, sequence, *id) };
        if !sounds.is_empty() {
            if ask.all_sound || !heard {
                heard = true;
                for s in &sounds {
                    lift(&mut e, &mut run, sequence, *s, start - from, None)?;
                }
            } else {
                run(&mut e, Command::RemoveClips { ids: sounds.clone(), ripple: false, linked: false })?;
                silent.push(id.to_string());
            }
        }
        lift(&mut e, &mut run, sequence, *id, start - from, Some(a.name))?;
        if squeezed {
            run(&mut e, Command::CloseGap { track: home, frame: from })?;
        }
        // The film may have moved with the first clip in it.
        let (now, first) = (clip(&e, *id)?.1, clip(&e, seen[0])?.1);
        if !together && now.start != first.start {
            let all: Vec<Id> = std::iter::once(*id).chain(sounds.iter().copied().filter(|s| e.project().find_clip(*s).is_some())).collect();
            run(&mut e, Command::MoveClips { ids: all, delta: first.start - now.start, track_delta: 0, placement: Placement::Strict, linked: false })?;
        }
        let (now, first) = (clip(&e, *id)?.1, clip(&e, seen[0])?.1);
        if now.end() < first.end() {
            if e.project().source_duration(&now.content).is_none() {
                run(&mut e, Command::Trim { id: *id, edge: Edge::End, to: first.end(), ripple: false, linked: false })?;
            } else if *spot != Small {
                let rate = e.project().sequence(sequence).map(|s| s.settings.rate).unwrap_or_default();
                plan.notes.push(format!("Clip {id} ends {:.1} s before clip {}, and its place is empty from then on. Trim them to one length, or give it more if the file has more.", rate.seconds(first.end() - now.end()), seen[0]));
            }
        }
    }
    if let Some((last, others)) = silent.split_last() {
        let names = if others.is_empty() { format!("clip {last}") } else { format!("clips {} and {last}", others.join(", ")) };
        plan.notes.push(format!("One sound is heard. The sound of {names} was taken off."));
    }
    let clips: Vec<Arc<Clip>> = seen.iter().map(|id| clip(&e, *id).map(|c| c.1)).collect::<Result<_, _>>()?;
    let now = e.project().clone();
    let s = now.sequence(sequence).ok_or("That sequence is gone.")?;
    plan.places = boxes(&now, s, spots, &clips, ask);
    for (c, at) in clips.iter().zip(&plan.places) {
        if turned(c) {
            plan.notes.push(format!("Clip {} is turned, so it reaches out of its place or does not fill it. Look at the picture, and set transform.rotation to 0 if it should stand straight.", c.id));
        }
        for command in settings(&now, s, c, *at) {
            e.apply(command.clone()).map_err(|e| e.to_string())?;
            plan.commands.push(command);
        }
    }
    Ok(plan)
}

/// The sound clips that belong to a picture.
fn partners(e: &Editor, sequence: Id, id: Id) -> Vec<Id> {
    let p = e.project();
    let Some(link) = p.find_clip(id).and_then(|c| c.2.link) else { return vec![] };
    p.sequence(sequence).map(|s| s.tracks_of(TrackKind::Audio).flat_map(|t| &t.clips).filter(|c| c.link == Some(link)).map(|c| c.id).collect()).unwrap_or_default()
}

fn has_sound(e: &Editor, sequence: Id, id: Id) -> bool {
    partners(e, sequence, id).iter().any(|s| e.project().find_clip(*s).is_some_and(|c| c.2.enabled))
}

type Run<'a> = dyn FnMut(&mut Editor, Command) -> Result<Vec<Id>, String> + 'a;

/// Moves one clip in time, onto a track of its kind that is free there. A picture goes above everything that is seen then.
fn lift(e: &mut Editor, run: &mut Run, sequence: Id, id: Id, delta: i64, name: Option<&str>) -> Result<(), String> {
    let find = |e: &Editor| -> Option<(i32, Option<i32>, TrackKind)> {
        let p = e.project();
        let (_, home, c) = p.find_clip(id)?;
        let (a, b) = (c.start + delta, c.end() + delta);
        let tracks: Vec<_> = p.sequence(sequence)?.tracks_of(home.kind).collect();
        let own = tracks.iter().position(|t| t.id == home.id)?;
        let above = if home.kind == TrackKind::Video { tracks.iter().rposition(|t| !t.is_free(a, b, &[id])).map_or(0, |i| i + 1) } else { 0 };
        let to = (above..tracks.len()).find(|i| !tracks[*i].locked && !tracks[*i].hidden && tracks[*i].is_free(a, b, &[id]));
        Some((own as i32, to.map(|i| i as i32), home.kind))
    };
    let lost = || format!("Clip {id} is gone.");
    let (mut own, mut to, kind) = find(e).ok_or_else(lost)?;
    if to.is_none() {
        run(e, Command::AddTrack { sequence, kind, name: name.map(String::from), index: None, role: None })?;
        (own, to, _) = find(e).ok_or_else(lost)?;
    }
    let to = to.ok_or("There is no free track.")?;
    run(e, Command::MoveClips { ids: vec![id], delta, track_delta: to - own, placement: Placement::Strict, linked: false }).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::NewClip;
    use vv_core::{MediaInfo, MediaItem, Rate, SequenceSettings};

    const SHAPES: [(u32, u32); 3] = [(1920, 1080), (1080, 1080), (1080, 1920)];

    fn film(width: u32, height: u32) -> Editor {
        Editor::new(Project::with_settings("Test", SequenceSettings { width, height, rate: Rate::new(25, 1), ..Default::default() }))
    }

    fn media(e: &mut Editor, size: (u32, u32), seconds: f64, sound: bool) -> Id {
        let info = MediaInfo { width: size.0, height: size.1, duration: seconds, rate: Rate::new(25, 1), has_video: true, has_audio: sound, ..Default::default() };
        let item = MediaItem { id: 0, name: "a".into(), path: format!("/a{seconds}.mp4"), kind: MediaKind::Video, info, bin: None, tags: vec![], rating: 0, label: 0, proxy: None, transcript: None, analysis: None, credit: None, waiting: None, input: None, offset: 0.0, rights: None };
        e.apply(Command::AddMedia { item: Box::new(item) }).unwrap().first()
    }

    /// Clips one after the other on the first track, with their sound.
    fn row(e: &mut Editor, sizes: &[(u32, u32)], seconds: &[f64]) -> Vec<Id> {
        let mut at = 0;
        let mut out = vec![];
        for (size, s) in sizes.iter().zip(seconds) {
            let m = media(e, *size, s + 0.001 * out.len() as f64, true);
            let c = Command::AddMediaClip { media: m, video_track: None, audio_track: None, start: at, src_in: 0.0, src_out: Some(*s), placement: Placement::Overwrite };
            out.push(e.apply(c).unwrap().first());
            at += (s * 25.0) as i64;
        }
        out
    }

    /// Where a clip shows, worked out from its settings the way the picture is drawn.
    fn shown(p: &Project, id: Id) -> [f64; 4] {
        let (s, _, c) = p.find_clip(id).unwrap();
        let (w, h) = (s.settings.width as f64, s.settings.height as f64);
        let n = natural(p, &c.content).unwrap_or([w, h]);
        let v = |k: &str, d: f64| c.transform.get(k).map_or(d, |p| p.value.num());
        let two = |k: &str, d: f64| c.transform.get(k).map_or([d; 2], |p| p.value.point());
        assert_eq!(c.transform["fit"].value, Value::from("fill"));
        let k = (w / n[0]).max(h / n[1]);
        let (size, scale, at) = (n.map(|v| v * k), two("scale", 100.0), two("position", 0.0));
        let edge = |i: usize, part: f64| (part - 0.5) * size[i] * scale[i] / 100.0;
        let crop = |k: &str| v(k, 0.0) / 100.0;
        let (sin, cos) = v("rotation", 0.0).to_radians().sin_cos();
        let place = |x: f64, y: f64| [w / 2.0 + at[0] + x * cos - y * sin, h / 2.0 + at[1] + x * sin + y * cos];
        let (a, b) = (place(edge(0, crop("crop_left")), edge(1, crop("crop_top"))), place(edge(0, 1.0 - crop("crop_right")), edge(1, 1.0 - crop("crop_bottom"))));
        [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
    }

    fn near(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.06)
    }

    #[test]
    fn the_table_is_whole() {
        for a in ALL {
            assert!(!a.name.is_empty() && a.about.ends_with('.'), "{}", a.id);
            for set in a.sets {
                assert!(set.wide.len() == set.square.len() && set.wide.len() == set.tall.len(), "{}", a.id);
                for spots in [set.wide, set.square, set.tall] {
                    let full: Vec<[f64; 4]> = spots.iter().filter_map(|s| if let Fill(b) = s { Some(*b) } else { None }).collect();
                    let area: f64 = full.iter().map(|b| (b[2] - b[0]) * (b[3] - b[1])).sum();
                    assert!((area - 1.0).abs() < 1e-9, "{} leaves a hole or covers something twice", a.id);
                    for (i, a) in full.iter().enumerate() {
                        for b in &full[i + 1..] {
                            assert!(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1], "{a:?} {b:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_picture_shows_exactly_in_its_place() {
        let kinds = [(1920, 1080), (1080, 1920), (1440, 1080), (4096, 1716), (800, 800)];
        for (w, h) in SHAPES {
            for a in ALL {
                for n in a.pictures() {
                    for gap in [0.0, 12.0] {
                        let mut e = film(w, h);
                        let sizes: Vec<(u32, u32)> = (0..n).map(|i| kinds[(i + n) % kinds.len()]).collect();
                        let clips = row(&mut e, &sizes, &vec![4.0; n]);
                        let plan = apply(e.project(), &Ask { arrangement: a.id.into(), clips: clips.clone(), gap, ..Default::default() }).unwrap();
                        e.apply(Command::Batch { label: "Arrange".into(), commands: plan.commands }).unwrap();
                        let p = e.project().clone();
                        let wide = |b: &[f64; 4]| b[2] - b[0];
                        assert!(!["thirds", "grid"].contains(&a.id) || plan.places.iter().all(|b| (wide(b) - wide(&plan.places[0])).abs() <= 1.0), "all are equally wide: {:?}", plan.places);
                        for (id, at) in clips.iter().zip(&plan.places) {
                            assert!(near(shown(&p, *id), *at), "{} {w}x{h}: {:?} is not {at:?}", a.id, shown(&p, *id));
                            assert!(at[0] >= -0.01 && at[1] >= -0.01 && at[2] <= w as f64 + 0.01 && at[3] <= h as f64 + 0.01, "{at:?}");
                            let c = p.find_clip(*id).unwrap().2;
                            assert_eq!((c.start, c.duration), (0, 100), "all are seen at the same time");
                        }
                        assert_eq!(p.active().duration(), 100, "no hole is left where the others stood");
                    }
                }
            }
        }
    }

    #[test]
    fn a_clip_on_its_side_fills_its_place() {
        for (w, h) in SHAPES {
            for (id, n) in [("side_by_side", 2), ("stacked", 2), ("corner", 2), ("thirds", 3), ("grid", 4)] {
                for turn in [90.0, -90.0, 180.0, 450.0, 270.0] {
                    let mut e = film(w, h);
                    let clips = row(&mut e, &[(1920, 1080), (1080, 1920), (800, 800), (4096, 1716)][..n], &vec![4.0; n]);
                    for c in &clips {
                        e.apply(Command::SetParam { clip: *c, path: "transform.rotation".into(), value: turn.into() }).unwrap();
                    }
                    // What matters stands at the side, so what is cut off is not the same on both sides.
                    let mut p = (**e.project()).clone();
                    for m in &mut p.media {
                        let mut a = vv_core::Analysis::default();
                        a.shots.push(vv_core::Shot { end: 10.0, focus: [0.2, 0.7], ..Default::default() });
                        Arc::make_mut(m).analysis = Some(a.into());
                    }
                    let mut e = Editor::new(p);
                    let plan = apply(e.project(), &Ask { arrangement: id.into(), clips: clips.clone(), ..Default::default() }).unwrap();
                    assert!(!plan.notes.iter().any(|n| n.contains("turned")), "{:?}", plan.notes);
                    e.apply(Command::Batch { label: "Arrange".into(), commands: plan.commands }).unwrap();
                    for (c, at) in clips.iter().zip(&plan.places) {
                        assert!(near(shown(e.project(), *c), *at), "{id} {w}x{h} turned by {turn}: {:?} is not {at:?}", shown(e.project(), *c));
                        assert_eq!(e.project().find_clip(*c).unwrap().2.transform["rotation"].value.num(), turn, "it stays turned");
                    }
                }
            }
        }
    }

    #[test]
    fn a_small_picture_looks_equally_large_whatever_its_shape() {
        for (w, h) in SHAPES {
            for size in [(1920, 1080), (1080, 1920), (1000, 1000)] {
                let mut e = film(w, h);
                let clips = row(&mut e, &[(w, h), size], &[4.0, 4.0]);
                let plan = apply(e.project(), &Ask { arrangement: "corner".into(), clips, corner: Corner::TopLeft, ..Default::default() }).unwrap();
                let [l, t, r, b] = plan.places[1];
                let margin = 0.04 * w.min(h) as f64;
                assert!((l - margin).abs() < 1.0 && (t - margin).abs() < 1.0, "{:?}", plan.places[1]);
                assert!(((r - l) / (b - t) - size.0 as f64 / size.1 as f64).abs() < 0.01, "it is not cut");
                assert!((r - l) < 0.61 * w as f64 && (b - t) < 0.61 * h as f64);
                if size == (1920, 1080) && w > h {
                    let sign = get("corner").unwrap().sketch(2, w as f64, h as f64, Corner::TopLeft).unwrap()[1];
                    assert!((sign[0] * w as f64 - l).abs() < 1.0 && (sign[3] * h as f64 - b).abs() < 1.0, "the sign shows what is made: {sign:?}");
                }
            }
        }
    }

    #[test]
    fn the_film_after_it_stays_whole_and_only_one_sound_is_heard() {
        let mut e = film(1920, 1080);
        let clips = row(&mut e, &[(1920, 1080); 4], &[4.0, 6.0, 2.0, 5.0]);
        let ask = |ids: &[usize]| Ask { arrangement: "side_by_side".into(), clips: ids.iter().map(|i| clips[*i]).collect(), ..Default::default() };
        let plan = apply(e.project(), &ask(&[0, 1])).unwrap();
        let mut after = Editor::new((**e.project()).clone());
        after.apply(Command::Batch { label: "Arrange".into(), commands: plan.commands.clone() }).unwrap();
        let p = after.project();
        let at = |id: Id| p.find_clip(id).map(|c| (c.2.start, c.2.end())).unwrap();
        assert_eq!((at(clips[0]), at(clips[1]), at(clips[2]), at(clips[3])), ((0, 100), (0, 100), (100, 150), (150, 275)));
        assert_eq!(p.active().tracks_of(TrackKind::Audio).flat_map(|t| &t.clips).count(), 3);
        assert!(plan.notes.iter().any(|n| n.contains("sound")), "{:?}", plan.notes);
        after.undo().unwrap();
        assert_eq!(after.project().active().duration(), e.project().active().duration(), "one step back and all is as it was");
        // A shorter one says where its place is empty. All sounds stay when they are wanted.
        let plan = apply(e.project(), &Ask { all_sound: true, ..ask(&[1, 2]) }).unwrap();
        assert!(plan.notes.iter().any(|n| n.contains("4.0 s before")), "{:?}", plan.notes);
        let mut after = Editor::new((**e.project()).clone());
        after.apply(Command::Batch { label: "Arrange".into(), commands: plan.commands }).unwrap();
        let sounds: Vec<(i64, i64)> = after.project().active().tracks_of(TrackKind::Audio).flat_map(|t| &t.clips).map(|c| (c.start, c.end())).collect();
        assert_eq!(sounds.len(), 4);
        assert!(sounds.contains(&(100, 250)) && sounds.contains(&(100, 150)), "{sounds:?}");
        // The first may stand after the second.
        let plan = apply(e.project(), &ask(&[2, 0])).unwrap();
        let mut after = Editor::new((**e.project()).clone());
        after.apply(Command::Batch { label: "Arrange".into(), commands: plan.commands }).unwrap();
        let p = after.project();
        let at = |id: Id| p.find_clip(id).map(|c| (c.2.start, c.2.end())).unwrap();
        assert_eq!((at(clips[1]), at(clips[2]), at(clips[0]), at(clips[3])), ((0, 150), (150, 200), (150, 200), (200, 325)));
    }

    #[test]
    fn clips_that_are_together_keep_their_time_and_what_moved_stands_still() {
        let mut e = film(1920, 1080);
        let clips = row(&mut e, &[(1920, 1080)], &[8.0]);
        let s = e.project().active().id;
        let up = e.apply(Command::AddTrack { sequence: s, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap().first();
        let title = NewClip { duration: Some(50), ..NewClip::new(Content::Generator { kind: "title".into() }, 60) };
        let title = e.apply(Command::AddClip { track: up, clip: Box::new(title), placement: Placement::Overwrite }).unwrap().first();
        for (frame, v) in [(0, 0.0), (20, 500.0)] {
            e.apply(Command::SetKey { clip: title, path: "transform.position".into(), frame, value: [v, 0.0].into(), ease: None }).unwrap();
        }
        let plan = apply(e.project(), &Ask { arrangement: "side_by_side".into(), clips: vec![clips[0], title], ..Default::default() }).unwrap();
        e.apply(Command::Batch { label: "Arrange".into(), commands: plan.commands }).unwrap();
        let c = e.project().find_clip(title).unwrap().2.clone();
        assert_eq!((c.start, c.duration), (60, 50));
        assert!(c.transform["position"].keys.is_empty());
        // A small picture under the large one would not be seen, so it goes above.
        let plan = apply(e.project(), &Ask { arrangement: "corner".into(), clips: vec![title, clips[0]], ..Default::default() }).unwrap();
        e.apply(Command::Batch { label: "Arrange".into(), commands: plan.commands }).unwrap();
        let p = e.project();
        let height = |id: Id| p.active().tracks.iter().position(|t| t.clips.iter().any(|c| c.id == id)).unwrap();
        assert!(height(clips[0]) > height(title));
    }

    #[test]
    fn it_says_what_does_not_fit() {
        let mut e = film(1920, 1080);
        let clips = row(&mut e, &[(1920, 1080); 3], &[2.0; 3]);
        let no = |a: &str, clips: Vec<Id>| apply(e.project(), &Ask { arrangement: a.into(), clips, ..Default::default() }).unwrap_err();
        assert!(no("grid", clips.clone()).contains("4 or 6 or 9") && no("grid", clips.clone()).contains("thirds"));
        assert!(no("diagonal", clips.clone()).contains("side_by_side"));
        assert!(no("stacked", vec![clips[0], clips[0]]).contains("twice"));
        assert!(no("stacked", vec![clips[0], 999]).contains("999"));
    }
}
