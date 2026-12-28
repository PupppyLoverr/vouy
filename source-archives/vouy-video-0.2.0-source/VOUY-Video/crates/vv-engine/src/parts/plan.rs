//! Where a film is cut into parts, and what each part is named after.

use super::sha::Sha;
use crate::export::ExportRequest;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use vv_core::registry::{self, Def};
use vv_core::{Clip, Content, Id, MaskShape, MediaKind, Param, ParamMap, Project, Rate, Sequence, Speed, Track, TrackKind};
use vv_render::track::CameraPath;

/// Raised by hand when pictures come out differently although nothing in the film changed.
const VERSION: u32 = 1;

/// Seconds of the shortest and the longest part, and how far apart parts lie in a shot without a cut.
const SHORT: f64 = 5.0;
const LONG: f64 = 20.0;
const STEP: f64 = 10.0;

/// The name of everything that shows in a part.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Print(pub [u8; 32]);

impl std::fmt::Display for Print {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl std::fmt::Debug for Print {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", &self.to_string()[..12])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// Pictures of the finished film, the end not included.
    pub frames: [i64; 2],
    pub print: Print,
    /// Media that is read for it.
    pub media: BTreeSet<Id>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub parts: Vec<Part>,
    /// Why the film is made in one piece.
    pub whole: Option<&'static str>,
}

/// Size and time of a file. None when it is not there.
type Stamp = Option<(u64, u128)>;

pub struct Planner<'a> {
    pub project: &'a Project,
    pub request: &'a ExportRequest,
    /// Size and rate of the film.
    pub size: (u32, u32),
    pub rate: Rate,
    pub frames: i64,
    /// Where the stabiliser wrote how the camera moved.
    pub camera: &'a (dyn Fn(&Path) -> Option<std::sync::Arc<CameraPath>> + Sync),
    /// Every file that was looked at. A file is looked at once.
    pub stamps: Mutex<BTreeMap<PathBuf, Stamp>>,
    /// The print of all sound.
    pub heard: std::sync::OnceLock<[u8; 32]>,
}

impl Planner<'_> {
    fn seq(&self) -> &Sequence {
        self.project.sequence(self.request.sequence).expect("checked when the export was asked for")
    }

    /// The frame of the sequence that a picture of the film shows.
    pub fn shows(&self, i: i64) -> i64 {
        shows(self.request, self.seq().settings.rate, self.rate, i)
    }

    /// `encoder` is the name of the encoder that will write it. None when it cannot write parts.
    pub fn plan(&self, encoder: Option<&str>) -> Plan {
        let set = &self.request.settings;
        let whole = if set.video.is_none() {
            Some("Only sound is written.")
        } else if set.video_bitrate.is_some() {
            Some("Written in one piece, because its bit rate is an average over the whole film.")
        } else if encoder.is_none() {
            Some("Written in one piece, because this format cannot be joined.")
        } else if encoder.is_some_and(|e| ["nvenc", "_mf", "videotoolbox"].iter().any(|h| e.ends_with(h))) {
            Some("Written in one piece, because the graphics card writes it.")
        } else if self.rate.seconds(self.frames) <= LONG {
            Some("Written in one piece, because it is short.")
        } else {
            None
        };
        if whole.is_some() {
            return Plan { parts: vec![], whole };
        }
        let base = self.base();
        let places = self.places();
        use rayon::prelude::*;
        let parts = places.par_windows(2).map(|w| self.part(&base, [w[0], w[1]])).collect();
        Plan { parts, whole }
    }

    /// Where parts begin, with the end of the film as the last one. The places hang on the clips, not on a count from the
    /// start: when a shot becomes shorter, the places behind it move along with their clips.
    fn places(&self) -> Vec<i64> {
        let s = self.seq();
        let rate = s.settings.rate;
        let first = self.request.range.unwrap_or_default()[0];
        let short = self.rate.frames(SHORT).max(1);
        let long = self.rate.frames(LONG).max(2 * short + 1);
        let step = rate.frames(STEP).max(1);
        // The first picture that shows this frame or a later one.
        let picture = |frame: i64| {
            if self.rate == rate {
                return frame - first;
            }
            let mut i = ((frame - first) as f64 / rate.fps() * self.rate.fps()).ceil() as i64 - 1;
            while self.shows(i) < frame {
                i += 1;
            }
            i
        };
        let track = s.visible_tracks().filter(|t| t.kind == TrackKind::Video).find(|t| t.clips.iter().any(|c| c.enabled));
        let mut cuts: Vec<(i64, u64)> = vec![];
        let mut inside: Vec<i64> = vec![];
        for c in track.iter().flat_map(|t| &t.clips) {
            let name = (c.id ^ 0x5bd1_e995).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            cuts.push((picture(c.start), name ^ name >> 29));
            let from = c.start - c.before();
            inside.extend((1..=c.duration / step + c.before() / step + 1).map(|k| from + k * step).filter(|f| c.contains(*f)).map(&picture));
        }
        let mut out = vec![0];
        let mut at = 0;
        while self.frames - at > long {
            let near = at + short..=(at + long).min(self.frames - short);
            let cut = cuts.iter().filter(|c| near.contains(&c.0)).min_by_key(|c| c.1).map(|c| c.0);
            at = cut.or_else(|| inside.iter().copied().filter(|i| near.contains(i)).max()).unwrap_or(*near.end());
            out.push(at);
        }
        out.push(self.frames);
        out
    }

    /// What all parts have in common.
    fn base(&self) -> Sha {
        let mut h = Sha::new();
        let mut set = self.request.settings.clone();
        set.audio = None;
        set.audio_bitrate = 0;
        set.metadata.clear();
        set.chapters.clear();
        let ending = self.request.path.extension().map(|e| e.to_string_lossy().to_lowercase());
        // The encoder cuts its work by the number of cores, which changes the picture a little.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        add(&mut h, &(VERSION, env!("CARGO_PKG_VERSION"), std::env::consts::ARCH, abilities(), cores));
        add(&mut h, &(&set, ending, self.size, self.rate));
        h
    }

    fn part(&self, base: &Sha, frames: [i64; 2]) -> Part {
        let mut look = Look { planner: self, sha: base.clone(), media: BTreeSet::new(), stack: vec![], seen: BTreeSet::new() };
        let s = self.seq();
        let shown = [self.shows(frames[0]), self.shows(frames[1] - 1) + 1];
        add(&mut look.sha, &(frames[1] - frames[0], shown[1] - shown[0]));
        if self.rate != s.settings.rate {
            (frames[0]..frames[1]).for_each(|i| look.sha.update(&(self.shows(i) - shown[0]).to_le_bytes()));
        }
        look.sequence(s, shown);
        Part { frames, print: Print(look.sha.finish()), media: look.media }
    }

    fn stamp(&self, path: &Path) -> Stamp {
        if let Some(s) = self.stamps.lock().get(path) {
            return *s;
        }
        let s = std::fs::metadata(path).ok().map(|m| {
            let time = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
            (m.len(), time)
        });
        self.stamps.lock().insert(path.to_path_buf(), s);
        s
    }

    /// Clips with a look that is another one on each picture over at least half of the film. Any change before them makes all
    /// parts under them new, because they count from their own start.
    pub fn moving_look(&self) -> Option<String> {
        let s = self.seq();
        let [a, b] = self.request.range.unwrap_or_default();
        let clips = s.visible_tracks().flat_map(|t| t.clips.iter());
        let long = clips.filter(|c| c.enabled && matches!(c.content, Content::Adjustment) && !still(c, None, s.settings.rate));
        long.map(|c| ((c.end().min(b) - c.start.max(a)) * 2, c)).filter(|x| x.0 >= b - a).max_by_key(|x| x.0).map(|x| x.1.name.clone())
    }
}

/// The frame of the sequence that picture `i` of the film shows.
pub fn shows(r: &ExportRequest, sequence: Rate, film: Rate, i: i64) -> i64 {
    let first = r.range.unwrap_or_default()[0];
    if film == sequence { first + i } else { first + (film.seconds(i) * sequence.fps() + 1e-6).floor() as i64 }
}

fn abilities() -> [bool; 3] {
    #[cfg(target_arch = "x86_64")]
    return [is_x86_feature_detected!("avx2"), is_x86_feature_detected!("fma"), is_x86_feature_detected!("avx512f")];
    #[cfg(not(target_arch = "x86_64"))]
    [false; 3]
}

fn add(h: &mut Sha, v: &impl Serialize) {
    let data = serde_json::to_vec(v).unwrap_or_default();
    h.update(&(data.len() as u64).to_le_bytes());
    h.update(&data);
}

/// Goes through everything that is drawn for a part.
struct Look<'a> {
    planner: &'a Planner<'a>,
    sha: Sha,
    media: BTreeSet<Id>,
    /// Sequences this one is nested in.
    stack: Vec<Id>,
    /// Clips that were added because another one hangs on them.
    seen: BTreeSet<Id>,
}

impl Look<'_> {
    fn sequence(&mut self, s: &Sequence, [a, b]: [i64; 2]) {
        add(&mut self.sha, &s.settings);
        // An effect that looks at other moments on an adjustment clip sees everything below it over its whole length.
        let looks = |c: &Clip| c.enabled && matches!(c.content, Content::Adjustment) && c.start < b && c.end() > a && c.effects.iter().any(|e| e.enabled && needs_time(&e.kind));
        let wide = s.visible_tracks().flat_map(|t| &t.clips).filter(|c| looks(c)).fold([a, b], |[x, y], c| [x.min(c.start), y.max(c.end())]);
        if wide != [a, b] {
            add(&mut self.sha, &("wide", wide[0] - a, wide[1] - a));
        }
        let [from, to] = wide;
        let (pictures, captions): (Vec<_>, Vec<_>) = s.visible_tracks().partition(|t| t.kind == TrackKind::Video);
        for t in pictures.into_iter().chain(captions) {
            let mut begun = false;
            let mut begin = |sha: &mut Sha| {
                if !std::mem::replace(&mut begun, true) {
                    add(sha, &("track", t.kind, &t.style));
                }
            };
            for x in &t.transitions {
                let Some((x0, x1)) = t.transition_span(x).filter(|(x0, x1)| *x0 < to && *x1 > from) else { continue };
                begin(&mut self.sha);
                add(&mut self.sha, &(x, x0 - a, x1 - a));
                for c in [x.left, x.right].into_iter().flatten().filter_map(|id| t.clips.iter().find(|c| c.id == id)) {
                    self.clip(s, t, c, [from, to], a, true);
                }
            }
            for c in t.clips.iter().filter(|c| c.enabled && c.start < to && c.end() > from) {
                let sound = matches!(&c.content, Content::Media { media } if self.planner.project.media(*media).is_some_and(|m| m.kind == MediaKind::Audio));
                if !sound {
                    begin(&mut self.sha);
                    self.clip(s, t, c, [from, to], a, false);
                }
            }
        }
    }

    /// `zero` is the frame that places count from. `whole` takes the clip as it is over its whole length.
    fn clip(&mut self, s: &Sequence, t: &Track, c: &Clip, [a, b]: [i64; 2], zero: i64, whole: bool) {
        let p = self.planner;
        let rate = s.settings.rate;
        let mut v = c.clone();
        // What nobody sees in the film.
        v.name.clear();
        v.label = 0;
        v.link = None;
        v.group = None;
        v.note.clear();
        v.audio = Default::default();
        v.made = None;
        v.start = 0;
        let still = !whole && still(c, (t.kind == TrackKind::Caption).then_some(&t.style), rate);
        let shown = [c.start.max(a), c.end().min(b)];
        if still {
            (v.duration, v.src_in) = (0, 0.0);
            add(&mut self.sha, &(shown[0] - zero, shown[1] - zero));
        } else {
            add(&mut self.sha, &("moves", c.start - zero));
        }
        add(&mut self.sha, &v);
        let over = if whole { [a, b] } else { shown };
        match &c.content {
            Content::Media { media } => self.source(c, *media, 0.0, still, over, rate),
            Content::Multicam { multicam, angle } => {
                let angle = p.project.multicams.iter().find(|m| m.id == *multicam).and_then(|m| m.angles.get(*angle));
                match angle {
                    Some(x) => {
                        add(&mut self.sha, &x.offset);
                        self.source(c, x.media, x.offset, still, over, rate);
                    }
                    None => add(&mut self.sha, &("missing", &c.name)),
                }
            }
            Content::Sequence { sequence } => match p.project.sequence(*sequence).filter(|x| x.id != s.id && !self.stack.contains(&x.id)) {
                Some(inner) => {
                    let map = c.time_map(rate);
                    let back = c.effects.iter().any(|e| e.enabled && needs_time(&e.kind)) || c.graph.is_some();
                    let over = if back { [c.start, c.end()] } else { over };
                    // A speed other than 1 can mix a frame with the one beside it.
                    let at: Vec<f64> = (over[0]..over[1]).map(|f| map.at((f - c.start) as f64) * inner.settings.rate.fps()).collect();
                    let from = at.iter().copied().fold(f64::MAX, f64::min).floor() as i64 - 2;
                    let to = at.iter().copied().fold(f64::MIN, f64::max).ceil() as i64 + 3;
                    if !at.is_empty() {
                        at.iter().for_each(|x| self.sha.update(&(((x - from as f64) * 1e4).round() as i64).to_le_bytes()));
                        self.stack.push(s.id);
                        let seen = std::mem::take(&mut self.seen);
                        self.sequence(inner, [from, to]);
                        self.seen = seen;
                        self.stack.pop();
                    }
                }
                None => add(&mut self.sha, &("missing", &c.name)),
            },
            Content::Generator { kind } => {
                if kind == "waveform" {
                    // It follows the sound of the whole mix at its place in the film.
                    self.everything_heard(s, zero);
                }
                self.fonts(kind, &c.params, &[], None);
            }
            Content::Caption { words } => self.fonts("caption", &c.params, words, Some(&t.style)),
            Content::Adjustment | Content::Camera | Content::Null => {}
        }
        for e in c.effects.iter().filter(|e| e.enabled) {
            self.files(&e.params);
            match e.kind.as_str() {
                "stabilize" => {
                    let path = self.item(&c.content).map(|m| m.path.clone());
                    add(&mut self.sha, &path.and_then(|path| (p.camera)(Path::new(&path))).as_deref());
                }
                "lut" => {
                    let name = e.params.get("file").map(|f| f.value.text()).unwrap_or_default();
                    add(&mut self.sha, &vv_library::cube(&name));
                }
                _ => {}
            }
        }
        self.files(&c.params);
        c.graph.iter().flat_map(|g| &g.nodes).for_each(|n| self.files(&n.params));
        let mattes = c.masks.iter().filter_map(|m| match &m.shape {
            MaskShape::Matte { clip, .. } => Some(*clip),
            _ => None,
        });
        // Those may lie on hidden tracks, and a parent moves its children wherever it lies.
        for id in mattes.collect::<Vec<_>>().into_iter().chain(c.parent) {
            if self.seen.insert(id)
                && let Some((t, other)) = s.find_clip(id)
            {
                add(&mut self.sha, &("hangs on", id));
                self.clip(s, t, other, [a, b], zero, true);
            }
        }
    }

    fn item(&self, content: &Content) -> Option<&std::sync::Arc<vv_core::MediaItem>> {
        let p = self.planner.project;
        let id = match content {
            Content::Media { media } => *media,
            Content::Multicam { multicam, angle } => p.multicams.iter().find(|m| m.id == *multicam)?.angles.get(*angle)?.media,
            _ => return None,
        };
        p.media(id)
    }

    fn source(&mut self, c: &Clip, media: Id, offset: f64, still: bool, [a, b]: [i64; 2], rate: Rate) {
        let Some(m) = self.planner.project.media(media) else { return add(&mut self.sha, &("missing", &c.name)) };
        self.media.insert(media);
        let stamp = self.planner.stamp(Path::new(&m.path));
        let mut v = (**m).clone();
        if stamp.is_some() {
            v.name.clear();
        } else {
            add(&mut self.sha, &("missing", &c.name));
        }
        v.bin = None;
        v.tags.clear();
        v.rating = 0;
        v.label = 0;
        v.proxy = None;
        v.transcript = None;
        v.analysis = None;
        v.credit = None;
        v.rights = None;
        add(&mut self.sha, &(&v, stamp.map(|(size, time)| (size, time.to_string()))));
        if still && m.kind != MediaKind::Image {
            // The moments of the source that are seen, and not where the clip happens to begin.
            let map = c.time_map(rate);
            for f in a..b {
                self.sha.update(&(((offset + map.at((f - c.start) as f64)) * 1e7).round() as i64).to_le_bytes());
            }
        }
    }

    /// Files named in settings, such as a look or a picture to compare with.
    fn files(&mut self, params: &ParamMap) {
        for text in params.values().filter_map(|p| if let vv_core::Value::Text(t) = &p.value { Some(t) } else { None }) {
            let path = Path::new(text.as_str());
            if text.len() < 4096 && path.is_absolute() {
                let stamp = self.planner.stamp(path);
                add(&mut self.sha, &stamp.map(|(size, time)| (size, time.to_string())));
            }
        }
    }

    fn everything_heard(&mut self, s: &Sequence, zero: i64) {
        add(&mut self.sha, &("heard", zero, s.id));
        let all = self.planner.heard.get_or_init(|| {
            let mut sha = Sha::new();
            for s in &self.planner.project.sequences {
                add(&mut sha, &(s.id, &s.settings, &s.master));
                for t in &s.tracks {
                    add(&mut sha, &(t.id, t.kind, t.role, t.muted, t.solo, t.hidden, &t.channel, &t.transitions));
                    let silent = |c: &Content| matches!(c, Content::Generator { .. } | Content::Caption { .. } | Content::Adjustment | Content::Camera | Content::Null);
                    for c in t.clips.iter().filter(|c| !silent(&c.content)) {
                        let mut c = (**c).clone();
                        c.effects.clear();
                        c.transform.clear();
                        c.masks.clear();
                        c.name.clear();
                        c.label = 0;
                        c.group = None;
                        c.note.clear();
                        c.made = None;
                        add(&mut sha, &c);
                    }
                }
            }
            for m in &self.planner.project.media {
                let stamp = self.planner.stamp(Path::new(&m.path));
                add(&mut sha, &(m.id, &m.path, stamp.map(|(size, time)| (size, time.to_string()))));
            }
            sha.finish()
        });
        self.sha.update(all);
    }

    /// Fonts that come with the program change only with its version. The others are named by all fonts of this computer.
    fn fonts(&mut self, kind: &str, params: &ParamMap, words: &[vv_core::Word], style: Option<&ParamMap>) {
        let Some(def) = registry::generator(kind) else { return };
        let font = params.get("font").or_else(|| style.and_then(|s| s.get("font")));
        let name = font.map_or_else(|| def.param("font").map(|p| p.default_value().text()).unwrap_or_else(|| "Geist".into()), |p| p.value.text());
        // Letters that a font lacks come from a font of the system.
        let plain = |t: &str| t.chars().all(|c| c.is_ascii() || ('\u{a0}'..'\u{180}').contains(&c) || ('\u{2010}'..='\u{2026}').contains(&c));
        let texts = params.values().filter_map(|p| if let vv_core::Value::Text(t) = &p.value { Some(t.as_str()) } else { None });
        if registry::FONTS.contains(&name.as_str()) && texts.chain(words.iter().map(|w| w.text.as_str())).all(plain) {
            return;
        }
        let of_home = |d: &str| std::env::home_dir().map(|h| h.join(d));
        let folders = ["/usr/share/fonts", "/usr/local/share/fonts", "/Library/Fonts", "/System/Library/Fonts", "C:\\Windows\\Fonts"].into_iter().map(PathBuf::from);
        for f in folders.chain([of_home(".fonts"), of_home(".local/share/fonts"), of_home("Library/Fonts")].into_iter().flatten()) {
            add(&mut self.sha, &self.planner.stamp(&f).map(|s| s.1.to_string()));
        }
        add(&mut self.sha, &vv_render::text::families());
    }
}

fn needs_time(kind: &str) -> bool {
    matches!(kind, "echo" | "denoise" | "deflicker" | "posterize_time")
}

/// Effects whose picture depends only on their settings and the picture they get. The same list as in `compose/still.rs`
/// of the renderer; a test draws each of them at two moments.
pub(super) const STEADY: &[&str] = &[
    "color", "wheels", "curves", "hue_curves", "qualifier", "lut", "tint", "mono", "invert", "posterize", "threshold", "match", "tonemap", "gaussian_blur",
    "directional_blur", "radial_blur", "lens_blur", "tilt_shift", "sharpen", "lens_correct", "glow", "vignette", "spotlight", "drop_shadow", "outline",
    "halftone", "pixelate", "edges", "cartoon", "emboss", "repeat", "reflection", "chromatic", "bulge", "twirl", "fisheye", "kaleidoscope", "mirror",
    "corner_pin", "chroma_key", "luma_key", "matte_choke",
];

/// Whether a clip shows the same however far it is from its start, apart from the source it plays. Its start and length
/// then say nothing about a part.
fn still(c: &Clip, style: Option<&ParamMap>, rate: Rate) -> bool {
    let rests = |m: &ParamMap| !m.values().any(Param::animated);
    let effects = c.effects.iter().filter(|e| e.enabled).all(|e| STEADY.contains(&e.kind.as_str()) && rests(&e.params));
    if !effects || c.graph.is_some() || c.speed != Speed::default() || !rests(&c.transform) || !rests(&c.params) || !c.masks.iter().all(|m| rests(&m.params)) {
        return false;
    }
    let calm = |def: &Def, params: &ParamMap| {
        let get = |k: &str| def.value(params, k, 0.0, rate.fps());
        ["anim_in", "anim_out"].iter().all(|k| get(k).text() == "none")
    };
    match &c.content {
        Content::Generator { kind } => {
            let Some(def) = registry::generator(kind) else { return false };
            let zero = |k: &str| def.value(&c.params, k, 0.0, rate.fps()).num() == 0.0;
            match kind.as_str() {
                "solid" | "gradient" | "rectangle" | "ellipse" | "polygon" | "line" | "path" | "chart" | "progress" | "frame" => true,
                "grid" | "mesh" | "noise" | "starfield" => zero("speed"),
                "rays" => zero("flicker") && zero("spin"),
                "title" | "counter" => calm(def, &c.params),
                _ => false,
            }
        }
        Content::Caption { .. } => {
            let Some(def) = registry::generator("caption") else { return false };
            let mut all = style.cloned().unwrap_or_default();
            all.extend(c.params.iter().map(|(k, v)| (k.clone(), v.clone())));
            rests(&all) && calm(def, &all) && def.value(&all, "highlight", 0.0, rate.fps()).text() == "none" && def.value(&all, "max_words", 0.0, rate.fps()).num() == 0.0
        }
        _ => true,
    }
}

/// Files that changed between two looks at them, by name.
pub fn changed(before: &BTreeMap<PathBuf, Stamp>, now: &BTreeMap<PathBuf, Stamp>) -> Vec<PathBuf> {
    now.iter().filter(|(p, s)| before.get(*p).is_some_and(|b| b != *s)).map(|(p, _)| p.clone()).collect()
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use vv_core::{Effect, SequenceSettings};
    use vv_render::{Options, Renderer};

    struct Nothing;
    impl vv_render::Sources for Nothing {
        fn picture(&self, _: &vv_core::MediaItem, _: f64, _: (usize, usize), _: vv_core::ColorMode) -> Option<Arc<vv_frame::Frame>> {
            None
        }
        fn lut(&self, _: &str) -> Option<Arc<vv_render::Lut>> {
            None
        }
    }

    fn film(clip: Clip) -> Project {
        let mut p = Project::new("Test");
        let s = Arc::make_mut(&mut p.sequences[0]);
        s.settings = SequenceSettings { width: 96, height: 54, ..Default::default() };
        s.tracks.clear();
        let mut t = Track::new(50, TrackKind::Video, "");
        t.clips.push(Arc::new(clip));
        s.tracks.push(Arc::new(t));
        p
    }

    fn clip(kind: &str) -> Clip {
        Clip::new(60, "", Content::Generator { kind: kind.into() }, 0, 200)
    }

    /// The largest difference between two moments of a clip that starts, ends or is drawn otherwise.
    fn moves(p: &Project) -> f32 {
        let r = Renderer::new(Arc::new(Nothing));
        let [a, b] = [31, 74].map(|f| r.render(p, p.sequences[0].id, f, Options { scale: 1.0, draft: false, transparent: false, sdr_preview: false }));
        a.pixels().iter().flatten().zip(b.pixels().iter().flatten()).fold(0.0, |m, (a, b)| m.max((a - b).abs()))
    }

    /// A part leaves out how far it is into a clip that is taken for still. So nothing in such a clip may look at the time.
    #[test]
    fn what_is_called_still_is_still() {
        let list = include_str!("../../../vv-render/src/compose/still.rs");
        let list = list.split("const STEADY").nth(1).unwrap().split("= &[").nth(1).unwrap().split("];").next().unwrap();
        let theirs: BTreeSet<&str> = list.split('"').skip(1).step_by(2).collect();
        assert_eq!(STEADY.iter().copied().collect::<BTreeSet<_>>(), theirs, "the renderer has another list");
        let rate = Rate::new(25, 1);
        let with = |kind: &str| {
            let mut c = clip("polygon");
            c.effects = vec![Effect { id: 61, kind: kind.into(), enabled: true, params: ParamMap::new(), masks: vec![] }];
            c
        };
        for kind in STEADY {
            let c = with(kind);
            assert!(still(&c, None, rate), "{kind}");
            assert_eq!(moves(&film(c)), 0.0, "{kind}");
        }
        for kind in ["film_grain", "echo"] {
            assert!(!still(&with(kind), None, rate), "{kind}");
        }
        assert!(moves(&film(with("film_grain"))) > 0.0, "the comparison sees what moves");
        let mut seen = 0;
        for g in registry::GENERATORS.iter() {
            let mut c = clip(g.kind);
            for k in ["anim_in", "anim_out", "highlight"] {
                if g.param(k).is_some() {
                    c.params.insert(k.into(), vv_core::Value::Text("none".into()).into());
                }
            }
            for k in ["speed", "flicker", "spin"] {
                if g.param(k).is_some() {
                    c.params.insert(k.into(), vv_core::Value::Num(0.0).into());
                }
            }
            if still(&c, None, rate) {
                seen += 1;
                assert_eq!(moves(&film(c)), 0.0, "{}", g.kind);
            }
        }
        assert!(seen > 12, "only {seen} kinds of drawing are still");
    }

    fn planned(p: &Project, seconds: f64) -> Vec<i64> {
        let request: ExportRequest = serde_json::from_value(serde_json::json!({ "sequence": p.sequences[0].id, "path": "/f.mp4", "settings": vv_media::ExportSettings::default(), "range": [0, p.sequences[0].duration()] })).unwrap();
        let rate = p.sequences[0].settings.rate;
        let l = Planner { project: p, request: &request, size: (96, 54), rate, frames: rate.frames(seconds).min(p.sequences[0].duration()), camera: &|_| None, stamps: Default::default(), heard: Default::default() };
        l.places()
    }

    #[test]
    fn parts_begin_at_cuts_and_find_their_places_again() {
        let mut p = film(clip("solid"));
        let shots = |lengths: &[i64]| {
            let mut at = 0;
            (lengths.iter().enumerate())
                .map(|(i, l)| {
                    let c = Clip::new(100 + i as Id, "", Content::Generator { kind: "solid".into() }, at, *l);
                    at += l;
                    Arc::new(c)
                })
                .collect::<Vec<_>>()
        };
        let lengths: Vec<i64> = (0..200).map(|i| 40 + (i * 7919) % 260).collect();
        let set = |p: &mut Project, l: &[i64]| Arc::make_mut(&mut Arc::make_mut(&mut p.sequences[0]).tracks[0]).clips = shots(l);
        set(&mut p, &lengths);
        let fps = p.sequences[0].settings.rate.fps();
        let places = planned(&p, 1e6);
        let cuts: BTreeSet<i64> = lengths.iter().scan(0, |a, l| Some(std::mem::replace(a, *a + l))).chain([lengths.iter().sum()]).collect();
        assert!(places.iter().all(|x| cuts.contains(x)), "a part begins in the middle of a shot although there are cuts");
        assert!(places.windows(2).all(|w| (w[1] - w[0]) as f64 >= 4.9 * fps && (w[1] - w[0]) as f64 <= 20.1 * fps), "{places:?}");
        // Eleven frames less in the third shot. A few parts later all places are the old ones, eleven frames earlier.
        let mut less = lengths.clone();
        less[2] -= 11;
        set(&mut p, &less);
        let moved: BTreeSet<i64> = planned(&p, 1e6).into_iter().map(|x| x + 11).collect();
        let other = places.iter().skip(1).filter(|x| !moved.contains(x)).count();
        assert!(other <= 4, "{other} of {} parts lie elsewhere", places.len());
        // One long shot is cut every ten to twenty seconds, counted from its start.
        set(&mut p, &[(300.0 * fps) as i64]);
        let places = planned(&p, 300.0);
        assert!(places.len() > 14 && places.windows(2).all(|w| w[1] > w[0]), "{places:?}");
    }

    /// Exports a film of 90 minutes at a small size, changes it and writes down which parts were kept. Run it with
    /// `VV_LOOK=<folder> cargo test -p vv-engine --lib the_long_film -- --ignored --nocapture`.
    #[test]
    #[ignore = "takes a quarter of an hour"]
    fn the_long_film() {
        use crate::light::common::{Film, Room, film, square};
        use crate::parts::Store;
        use std::fmt::Write;
        let Some(out) = std::env::var_os("VV_LOOK").map(PathBuf::from) else { return };
        let room = Room::new();
        room.create(320, 180, 25);
        let media: Vec<Id> = (0..6)
            .map(|i| {
                let path = room.dir.join(format!("{i}.mp4"));
                film(&path, &Film { width: 320, height: 180, fps: 25, frames: 1000, keys: 1.0, sound: true }, i as f64, |n| {
                    let mut f = square(320, 180, [30.0 + (n * (i + 1) % 260) as f64, 90.0], [n as f64 * 0.4, i as f64 * 50.0]);
                    f.pixels_mut().iter_mut().for_each(|p| p[(i % 3) as usize] += 0.15);
                    f
                });
                room.import(&path)
            })
            .collect();
        let mut p = (*room.session.project()).clone();
        let (mut at, mut shots, mut titles) = (0, vec![], vec![]);
        while at < 90 * 60 * 25 {
            let i = shots.len() as i64;
            let long = (75 + (i * 7919) % 300).min(90 * 60 * 25 - at);
            let mut c = Clip::new(1000 + i as Id, "", Content::Media { media: media[(i % 6) as usize] }, at, long);
            c.src_in = ((i * 31) % 24) as f64;
            shots.push(Arc::new(c));
            if i % 10 == 5 {
                let mut c = Clip::new(100_000 + i as Id, "", Content::Generator { kind: "title".into() }, at + 10, long.min(60));
                c.params.insert("text".into(), vv_core::Value::Text(format!("Scene {}", i / 10 + 1)).into());
                titles.push(Arc::new(c));
            }
            at += long;
        }
        let s = Arc::make_mut(&mut p.sequences[0]);
        s.tracks.clear();
        for (id, clips) in [(50, shots.clone()), (51, titles)] {
            let mut t = Track::new(id, TrackKind::Video, "");
            t.clips = clips;
            s.tracks.push(Arc::new(t));
        }
        let mut t = Track::new(52, TrackKind::Audio, "");
        t.clips = shots.iter().map(|c| Arc::new(Clip { id: c.id + 50_000, ..(**c).clone() })).collect();
        s.tracks.push(Arc::new(t));
        let store = Store::new(room.cache().join("parts"));
        let mut said = String::new();
        let mut run = |what: &str, p: &Project, average: Option<u64>| {
            let request: ExportRequest = serde_json::from_value(serde_json::json!({ "sequence": p.sequences[0].id, "path": room.dir.join("film.mp4"), "settings": vv_media::ExportSettings { quality: 26, speed: "veryfast".into(), video_bitrate: average, ..Default::default() }, "range": [0, p.sequences[0].duration()], "overwrite": true })).unwrap();
            let l = Planner { project: p, request: &request, size: (320, 180), rate: Rate::new(25, 1), frames: p.sequences[0].duration(), camera: &|_| None, stamps: Default::default(), heard: Default::default() };
            let began = std::time::Instant::now();
            let plan = l.plan(Some("libx264"));
            let planned = began.elapsed();
            let there: Vec<bool> = plan.parts.iter().map(|x| store.size(&x.print).is_some()).collect();
            let began = std::time::Instant::now();
            let id = room.session.export_project(Arc::new(p.clone()), request.clone()).unwrap();
            let j = room.session.wait_export(id, &|j| {
                if j.frame % 10 == 0 {
                    println!("{} {}", j.frame, j.note);
                }
                true
            });
            let j = j.unwrap();
            assert_eq!(j.state, crate::ExportState::Done, "{:?}", j.error);
            let parts = room.session.export_parts(id).unwrap();
            let took = began.elapsed().as_secs_f64();
            let bytes: u64 = plan.parts.iter().filter_map(|x| store.size(&x.print)).sum();
            writeln!(said, "\n{what}\n{} parts, {} kept, {} made. {:.1} s for {:.1} minutes of film. Planned in {} ms. Film {:.1} MB, parts {:.1} MB.", parts.all, parts.kept, parts.made, took, j.frames as f64 / 1500.0, planned.as_millis(), j.size_bytes as f64 / 1e6, bytes as f64 / 1e6).unwrap();
            assert_eq!(there.iter().filter(|t| **t).count(), parts.kept);
            for (i, (x, kept)) in plan.parts.iter().zip(&there).enumerate() {
                let rate = Rate::new(25, 1);
                writeln!(said, "{:4}  {}  {}  {:5.1} s  {:?}  {}", i + 1, rate.timecode(x.frames[0]), rate.timecode(x.frames[1]), (x.frames[1] - x.frames[0]) as f64 / 25.0, x.print, if *kept { "kept" } else { "made" }).unwrap();
            }
            (parts, j)
        };
        let (first, _) = run("The film for the first time", &p, None);
        let mut q = p.clone();
        let s = Arc::make_mut(&mut q.sequences[0]);
        Arc::make_mut(&mut Arc::make_mut(&mut s.tracks[1]).clips[20]).params.insert("text".into(), vv_core::Value::Text("Another title".into()).into());
        let (one, _) = run("One title has other words", &q, None);
        let s = Arc::make_mut(&mut q.sequences[0]);
        for t in &mut s.tracks {
            for c in &mut Arc::make_mut(t).clips {
                let c = Arc::make_mut(c);
                if c.id == 1003 || c.id == 51_003 {
                    c.duration -= 11;
                } else if c.start > shots[3].start {
                    c.start -= 11;
                }
            }
        }
        let (short, _) = run("The fourth shot is 11 pictures shorter", &q, None);
        let (none, job) = run("Nothing changed", &q, None);
        run("In one piece, with an average bit rate", &q, Some(600_000));
        std::fs::write(out.join("parts-90-minutes.txt"), said.trim_start()).unwrap();
        assert!(first.kept == 0 && first.made == first.all && (1..=2).contains(&one.made) && short.made <= 6 && none.made == 0, "{first:?} {one:?} {short:?} {none:?}");
        assert_eq!(job.frames, 135_000 - 11);
    }
}
